//! Capture one local SAPI utterance. The card decides whether to send or show a review.
use std::time::{Duration, Instant};

type Speech<T> = Result<T, &'static str>;

#[cfg(windows)]
pub(super) async fn recognize(
  english: bool,
  cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
  started: tokio::sync::oneshot::Sender<()>,
) -> Result<String, String> {
  use std::sync::atomic::Ordering;
  let deadline = Instant::now() + Duration::from_secs(30);
  let check = move || {
    if cancelled.load(Ordering::Acquire) {
      Err("cancelled")
    } else if Instant::now() >= deadline {
      Err("timeout")
    } else {
      Ok(())
    }
  };
  check()?;
  // A dropped request closes the receiver, even if its blocking task is already running.
  let worker_check = check.clone();
  let (reply, rx) = tokio::sync::oneshot::channel();
  tokio::task::spawn_blocking(move || {
    let result = sapi::record(english, started, &|| {
      if reply.is_closed() { Err("cancelled") } else { worker_check() }
    });
    let _ = reply.send(result);
  });
  // Bound the caller's wait even if the blocking pool or a device driver stalls.
  let result = tokio::time::timeout_at(deadline.into(), rx).await;
  check()?;
  result.map_err(|_| "timeout")?.map_err(|_| "failed")?.map_err(str::to_owned)
}

enum Event {
  Waiting,
  Started,
  Final(String),
}

fn listen(
  check: &impl Fn() -> Speech<()>,
  mut poll: impl FnMut() -> Speech<Event>,
  initial_deadline: Instant,
) -> Speech<String> {
  let mut started = false;
  loop {
    check()?;
    if !started && Instant::now() >= initial_deadline {
      return Err("empty");
    }
    let event = poll()?;
    check()?;
    match event {
      Event::Waiting => {}
      Event::Started => started = true,
      Event::Final(text) => {
        let text = text.trim();
        return if text.is_empty() { Err("empty") } else { Ok(text.to_owned()) };
      }
    }
  }
}

#[cfg(windows)]
mod sapi {
  use super::*;
  use windows::{
    core::{w, Error, Interface, IUnknown, PCWSTR, PWSTR},
    Win32::{Foundation::E_ACCESSDENIED, Media::Speech::*, System::Com::*},
  };

  // SAPI's SPFEI macro includes both reserved bits in every interest mask.
  const INTEREST: u64 = (1 << SPEI_RESERVED1.0)
    | (1 << SPEI_RESERVED2.0)
    | (1 << SPEI_PHRASE_START.0)
    | (1 << SPEI_RECOGNITION.0)
    | (1 << SPEI_FALSE_RECOGNITION.0)
    | (1 << SPEI_END_SR_STREAM.0);

  struct Apartment;

  impl Drop for Apartment {
    fn drop(&mut self) {
      // SAFETY: created only after CoInitializeEx succeeds, scoped to this worker.
      unsafe { CoUninitialize() }
    }
  }

  fn setup_error(error: Error) -> &'static str {
    if error.code() == E_ACCESSDENIED { "denied" } else { "unavailable" }
  }

  fn engine(english: bool) -> Speech<ISpObjectToken> {
    // Do not fall back to the shared recognizer, an arbitrary vendor or another language.
    let filters: &[PCWSTR] = if english {
      &[w!("Vendor=Microsoft;Language=409"), w!("Vendor=Microsoft;Language=809")]
    } else {
      &[w!("Vendor=Microsoft;Language=804")]
    };
    // SAFETY: category and tokens are owned by this thread's COM apartment.
    unsafe {
      let category: ISpObjectTokenCategory =
        CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_INPROC_SERVER).map_err(setup_error)?;
      category.SetId(SPCAT_RECOGNIZERS, false).map_err(setup_error)?;
      for filter in filters {
        let tokens = category.EnumTokens(*filter, PCWSTR::null()).map_err(setup_error)?;
        let mut count = 0;
        tokens.GetCount(&mut count).map_err(setup_error)?;
        if count > 0 {
          return tokens.Item(0).map_err(setup_error);
        }
      }
    }
    Err("unavailable")
  }

  pub(super) fn record(
    english: bool, started: tokio::sync::oneshot::Sender<()>, check: &impl Fn() -> Speech<()>,
  ) -> Speech<String> {
    check()?;
    // SAFETY: all SAPI objects stay on one blocking thread and drop before the apartment.
    unsafe {
      CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(setup_error)?;
      let _apartment = Apartment;
      let token = engine(english)?;
      let recognizer: ISpRecognizer =
        CoCreateInstance(&SpInprocRecognizer, None, CLSCTX_INPROC_SERVER).map_err(setup_error)?;
      recognizer.SetRecognizer(&token).map_err(setup_error)?;
      let context = recognizer.CreateRecoContext().map_err(setup_error)?;
      context.SetNotifyWin32Event().map_err(setup_error)?;
      context.SetInterest(INTEREST, INTEREST).map_err(setup_error)?;
      let grammar = context.CreateGrammar(1).map_err(setup_error)?;
      grammar.LoadDictation(PCWSTR::null(), SPLO_STATIC).map_err(setup_error)?;
      check()?;
      let input: ISpMMSysAudio =
        CoCreateInstance(&SpMMAudioIn, None, CLSCTX_INPROC_SERVER).map_err(setup_error)?;
      input.SetDeviceId(u32::MAX).map_err(setup_error)?; // WAVE_MAPPER, default microphone.
      recognizer.SetInput(&input, true).map_err(setup_error)?;
      check()?;
      grammar.SetDictationState(SPRS_ACTIVE_WITH_AUTO_PAUSE).map_err(setup_error)?;
      let _ = started.send(());
      let result = listen(check, || poll(&context), Instant::now() + Duration::from_secs(8));
      recognizer.SetRecoState(SPRST_INACTIVE_WITH_PURGE).map_err(|_| "failed")?;
      result
    }
  }

  fn poll(context: &ISpRecoContext) -> Speech<Event> {
    // SAFETY: GetEvents writes at most one event. A timeout is S_FALSE with no event.
    unsafe {
      context.WaitForNotifyEvent(50).map_err(|_| "failed")?;
      let mut event = SPEVENT::default();
      let mut fetched = 0;
      context.GetEvents(1, &mut event, &mut fetched).map_err(|_| "failed")?;
      if fetched == 0 {
        return Ok(Event::Waiting);
      }
      // SPEVENT packs eEventId and elParamType in two 16-bit fields. GetEvents
      // transfers a COM reference even on false recognition. Drop it on every path.
      let object = (event._bitfield >> 16 == SPET_LPARAM_IS_OBJECT.0 && event.lParam.0 != 0)
        .then(|| IUnknown::from_raw(event.lParam.0 as *mut _));
      match SPEVENTENUM(event._bitfield & 0xffff) {
        SPEI_PHRASE_START => Ok(Event::Started),
        SPEI_END_SR_STREAM if event.lParam.0 as i32 == E_ACCESSDENIED.0 => Err("denied"),
        SPEI_END_SR_STREAM => Err("failed"),
        SPEI_FALSE_RECOGNITION => Err("empty"),
        // No hypothesis subscription. Reject flagged partial, emulated or re-sent results.
        SPEI_RECOGNITION if event.wParam.0 & !(SPREF_AutoPause.0 as usize) == 0 => {
          let result: ISpRecoResult = object.ok_or("failed")?.cast().map_err(|_| "failed")?;
          let mut text = PWSTR::null();
          result.GetText(0, SPPR_ALL_ELEMENTS.0 as u32, true, &mut text, None).map_err(|_| "failed")?;
          if text.is_null() {
            return Err("empty");
          }
          let owned = text.to_string();
          CoTaskMemFree(Some(text.0.cast()));
          owned.map(Event::Final).map_err(|_| "failed")
        }
        _ => Err("failed"),
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::cell::Cell;

  #[test]
  fn stops_at_first_final() {
    let mut events = [Event::Waiting, Event::Started, Event::Final(" 你好 ".into())].into_iter();
    let result = listen(&|| Ok(()), || Ok(events.next().unwrap()), Instant::now() + Duration::from_secs(8));
    assert_eq!(result.as_deref(), Ok("你好"));
  }

  #[test]
  fn never_sends_after_cancellation_or_timeout_during_poll() {
    for error in ["cancelled", "timeout"] {
      let expired = Cell::new(false);
      let result = listen(
        &|| if expired.get() { Err(error) } else { Ok(()) },
        || {
          expired.set(true);
          Ok(Event::Final("discard".into()))
        },
        Instant::now() + Duration::from_secs(8),
      );
      assert_eq!(result, Err(error));
    }
  }

  #[test]
  fn silence_failure_and_blank_text_do_not_send() {
    let later = Instant::now() + Duration::from_secs(8);
    assert_eq!(listen(&|| Ok(()), || unreachable!(), Instant::now()), Err("empty"));
    assert_eq!(listen(&|| Ok(()), || Err("denied"), later), Err("denied"));
    assert_eq!(listen(&|| Ok(()), || Ok(Event::Final("  ".into())), later), Err("empty"));
  }
}
