//! Only a completed on-device transcription may leave the native speech session.
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::{
  atomic::{AtomicBool, Ordering},
  Arc,
};
use tokio::sync::oneshot;

struct Listener {
  cancelled: Arc<AtomicBool>,
  reply: oneshot::Sender<Result<String, String>>,
  started: Option<oneshot::Sender<()>>,
}

unsafe extern "C" {
  fn muse_card_speech_recognize(
    english: c_int,
    context: *mut c_void,
    is_cancelled: unsafe extern "C" fn(*mut c_void) -> c_int,
    did_start: unsafe extern "C" fn(*mut c_void),
    finish: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char),
  );
}

unsafe extern "C" fn is_cancelled(context: *mut c_void) -> c_int {
  // SAFETY: the native main queue serializes polls and stops polling before finish.
  let listener = unsafe { &*context.cast::<Listener>() };
  (listener.cancelled.load(Ordering::Acquire) || listener.reply.is_closed()).into()
}

unsafe extern "C" fn did_start(context: *mut c_void) {
  // SAFETY: the native main queue calls this before finish, serially with polls.
  let listener = unsafe { &mut *context.cast::<Listener>() };
  if let Some(tx) = listener.started.take() {
    let _ = tx.send(());
  }
}

unsafe extern "C" fn finish(context: *mut c_void, error: *const c_char, text: *const c_char) {
  // SAFETY: finish takes back the box exactly once. Native strings live through this call.
  let listener = unsafe { Box::from_raw(context.cast::<Listener>()) };
  let result = if listener.cancelled.load(Ordering::Acquire) {
    Err("cancelled".into())
  } else if !error.is_null() {
    let reason = unsafe { CStr::from_ptr(error) }.to_str().unwrap_or("failed");
    Err(match reason {
      "denied" | "unavailable" | "empty" | "cancelled" | "timeout" => reason,
      _ => "failed",
    }.into())
  } else if text.is_null() {
    Err("empty".into())
  } else {
    match unsafe { CStr::from_ptr(text) }.to_str().map(str::trim) {
      Ok("") => Err("empty".into()),
      Ok(text) => Ok(text.to_owned()),
      Err(_) => Err("failed".into()),
    }
  };
  let _ = listener.reply.send(result);
}

pub(super) async fn recognize(
  english: bool, cancelled: Arc<AtomicBool>, started: oneshot::Sender<()>,
) -> Result<String, String> {
  if cancelled.load(Ordering::Acquire) {
    return Err("cancelled".into());
  }
  let (reply, rx) = oneshot::channel();
  let listener = Box::new(Listener { cancelled: cancelled.clone(), reply, started: Some(started) });
  // SAFETY: transfer ownership until finish, even if this future is dropped. The native
  // timer also checks for a closed receiver during permission dialogs and recording.
  unsafe {
    muse_card_speech_recognize(english.into(), Box::into_raw(listener).cast(), is_cancelled, did_start, finish);
  }
  let result = rx.await.map_err(|_| "failed".to_string())?;
  if cancelled.load(Ordering::Acquire) { Err("cancelled".into()) } else { result }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::ptr::null;

  fn listener() -> (*mut c_void, Arc<AtomicBool>, oneshot::Receiver<Result<String, String>>) {
    let cancelled = Arc::new(AtomicBool::new(false));
    let (reply, rx) = oneshot::channel();
    let listener = Box::new(Listener { cancelled: cancelled.clone(), reply, started: None });
    (Box::into_raw(listener).cast(), cancelled, rx)
  }

  #[test]
  fn ready_signal_is_separate_from_the_final_transcript() {
    let (context, _, mut reply) = listener();
    let (tx, mut ready) = oneshot::channel();
    // SAFETY: simulate the same main-queue callback order as the native code.
    unsafe {
      (*context.cast::<Listener>()).started = Some(tx);
      did_start(context);
      assert_eq!(ready.try_recv(), Ok(()));
      assert!(reply.try_recv().is_err());
      finish(context, null(), c"done".as_ptr());
    }
    assert_eq!(reply.try_recv().unwrap().unwrap(), "done");
  }

  // Exercise the callback boundary without requesting permission or opening the mic.
  #[test]
  fn only_returns_nonempty_text_on_success() {
    for (error, text, expected) in [
      (null(), c"  一句话 \n", Ok("一句话")),
      (null(), c" \t", Err("empty")),
      (c"timeout".as_ptr(), c"partial", Err("timeout")),
      (c"denied".as_ptr(), c"partial", Err("denied")),
      (c"unexpected".as_ptr(), c"partial", Err("failed")),
    ] {
      let (context, _, mut rx) = listener();
      // SAFETY: these literals outlive finish, which consumes the box exactly once.
      unsafe { finish(context, error, text.as_ptr()) };
      assert_eq!(rx.try_recv().unwrap().as_deref().map_err(String::as_str), expected);
    }
  }

  #[test]
  fn cancellation_wins_over_a_final_result_and_dropping_the_future_stops_capture() {
    let (context, flag, mut rx) = listener();
    // SAFETY: each context is polled before its single completion.
    unsafe {
      assert_eq!(is_cancelled(context), 0);
      flag.store(true, Ordering::Release);
      assert_eq!(is_cancelled(context), 1);
      finish(context, null(), c"late result".as_ptr());
    }
    assert_eq!(rx.try_recv().unwrap(), Err("cancelled".into()));

    let (context, _, rx) = listener();
    drop(rx);
    unsafe {
      assert_eq!(is_cancelled(context), 1);
      finish(context, c"cancelled".as_ptr(), null());
    }
  }
}
