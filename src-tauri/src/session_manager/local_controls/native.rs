use super::desktop::{Driver, Target};
use tauri::{AppHandle, Manager};

const DRAFT: &str = "desktop-draft";
pub(super) struct Machine<'a>(pub &'a AppHandle);

pub(super) async fn prepare_draft(app: &AppHandle) -> Result<(), String> {
  if app.get_webview_window(DRAFT).is_some() { return Ok(()); }
  let (tx, rx) = tokio::sync::oneshot::channel();
  let ready = std::sync::Mutex::new(Some(tx));
  // No IPC capability is assigned to this local, read-only window.
  let window = tauri::WebviewWindowBuilder::new(app, DRAFT, tauri::WebviewUrl::App("desktop-draft.html".into()))
    .title("AgentMe · 临时草稿")
    .visible(false)
    .focused(false)
    .inner_size(540., 420.)
    .on_navigation(|url| url.path() == "/desktop-draft.html" && super::local_origin(url))
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .disable_drag_drop_handler()
    .on_page_load(move |_, page| {
      if page.event() == tauri::webview::PageLoadEvent::Finished {
        if let Some(tx) = ready.lock().unwrap().take() { let _ = tx.send(()); }
      }
    })
    .build().map_err(|_| "本机草稿窗口初始化失败")?;
  let handle = app.clone();
  window.on_window_event(move |event| {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
      api.prevent_close();
      if let Some(w) = handle.get_webview_window(DRAFT) { let _ = w.hide(); }
    }
  });
  if !matches!(tokio::time::timeout(std::time::Duration::from_secs(5), rx).await, Ok(Ok(()))) {
    let _ = window.destroy();
    return Err("本机草稿窗口加载超时".into());
  }
  Ok(())
}

pub(super) fn close_draft(app: &AppHandle) {
  if let Some(w) = app.get_webview_window(DRAFT) { let _ = w.destroy(); }
}

#[cfg(target_os = "macos")]
fn order_front_macos(window: &tauri::WebviewWindow) -> bool {
  let Ok(raw) = window.ns_window() else { return false };
  if raw.is_null() {
    return false;
  }
  let ns_win = raw.cast::<objc2::runtime::AnyObject>();
  let _: () = unsafe {
    objc2::msg_send![ns_win, orderFront: std::ptr::null::<objc2::runtime::AnyObject>()]
  };
  true
}

fn show_draft_without_activating(
  app: &AppHandle,
  window: &tauri::WebviewWindow,
) -> Result<(), &'static str> {
  #[cfg(target_os = "macos")]
  {
    if objc2::MainThreadMarker::new().is_some() {
      if order_front_macos(window) {
        return Ok(());
      }
      return window.show().map_err(|_| "无法显示草稿");
    }
    let app_h = app.clone();
    if app
      .run_on_main_thread(move || {
        if let Some(w) = app_h.get_webview_window(DRAFT) {
          if !order_front_macos(&w) {
            let _ = w.show();
          }
        }
      })
      .is_ok()
    {
      return Ok(());
    }
    return window.show().map_err(|_| "无法显示草稿");
  }
  #[cfg(windows)]
  {
    let _ = app;
    if let Ok(raw_hwnd) = window.hwnd() {
      if !raw_hwnd.0.is_null() {
        let hwnd = windows::Win32::Foundation::HWND(raw_hwnd.0);
        unsafe {
          let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
          );
        }
        return Ok(());
      }
    }
    return window.show().map_err(|_| "无法显示草稿");
  }
  #[cfg(not(any(target_os = "macos", windows)))]
  {
    let _ = app;
    window.show().map_err(|_| "无法显示草稿")
  }
}

impl Driver for Machine<'_> {
  fn show_draft(&mut self, text: &str) -> Result<(), &'static str> {
    let window = self.0.get_webview_window(DRAFT).ok_or("本机草稿窗口不可用")?;
    // The only interpreter input is a JSON-encoded string assigned to textContent.
    let literal = serde_json::to_string(text).map_err(|_| "无法编码草稿")?;
    window
      .eval(format!("document.getElementById('draft').textContent = {literal}"))
      .map_err(|_| "无法显示草稿")?;
    if !window.is_visible().unwrap_or(false) {
      show_draft_without_activating(self.0, &window)?;
    }
    Ok(())
  }

  fn resolve(&mut self, name: &str) -> Option<Target> {
    #[cfg(target_os = "macos")]
    return mac::find(name).map(|(target, _)| target);
    #[cfg(windows)]
    return win::find(name);
    #[cfg(not(any(target_os = "macos", windows)))]
    { let _ = name; None }
  }

  fn apply(&mut self, target: &Target, action: &str) -> Result<(), &'static str> {
    #[cfg(target_os = "macos")]
    let ok = mac::apply(target, action);
    #[cfg(windows)]
    let ok = win::apply(target, action);
    #[cfg(not(any(target_os = "macos", windows)))]
    let ok = { let _ = (target, action); false };
    ok.then_some(()).ok_or("系统未接受操作或目标已变化，已终止")
  }
}

#[cfg(target_os = "macos")]
mod mac {
  use super::Target;
  use objc2::{msg_send, rc::Retained, runtime::{AnyClass, AnyObject}};
  use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication};
  use objc2_foundation::NSArray;

  // Layout of proc_bsdshortinfo from the system SDK's sys/proc_info.h.
  #[repr(C)]
  #[derive(Default)]
  struct ProcessInfo {
    pid: u32,
    _parent_group_status: [u32; 3],
    _name: [u8; 16],
    flags: u32,
    uid: u32,
    _gid: u32,
    real_uid: u32,
    _real_gid: u32,
    saved_uid: u32,
    _rest: [u32; 2],
  }

  #[link(name = "proc")]
  extern "C" {
    fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, info: *mut ProcessInfo, size: i32) -> i32;
    fn getuid() -> u32;
  }

  fn same_user(pid: i32) -> bool {
    let mut info = ProcessInfo::default();
    let size = std::mem::size_of::<ProcessInfo>() as i32;
    let uid = unsafe { getuid() };
    uid != 0 && unsafe { proc_pidinfo(pid, 13 /* PROC_PIDT_SHORTBSDINFO */, 0, &mut info, size) } == size
      && info.pid == pid as u32 && info.flags & 1 == 0
      && [info.uid, info.real_uid, info.saved_uid].iter().all(|id| *id == uid)
  }

  pub(super) fn find(name: &str) -> Option<(Target, Retained<NSRunningApplication>)> {
    let _main = objc2::MainThreadMarker::new()?;
    // NSWorkspace and processIdentifier are not enabled as typed features in this build.
    let apps: Retained<NSArray<NSRunningApplication>> = unsafe {
      let cls = AnyClass::get(c"NSWorkspace")?;
      let workspace: Retained<AnyObject> = msg_send![cls, sharedWorkspace];
      msg_send![&*workspace, runningApplications]
    };
    let mut found = None;
    for app in apps.iter() {
      if app.activationPolicy() != NSApplicationActivationPolicy::Regular || app.isTerminated() { continue; }
      let Some(label) = app.localizedName() else { continue };
      if !label.to_string().eq_ignore_ascii_case(name) { continue; }
      let pid: i32 = unsafe { msg_send![&*app, processIdentifier] };
      if pid <= 0 || pid as u32 == std::process::id() || found.is_some() || !same_user(pid) { return None; }
      let started = app.launchDate()?.timeIntervalSince1970().to_bits();
      let target = Target { pid: pid as u32, started, window:0, name:name.into() };
      found = Some((target, app));
    }
    found
  }

  pub(super) fn apply(target: &Target, action: &str) -> bool {
    let Some((current, app)) = find(&target.name) else { return false };
    if current != *target { return false; }
    match action {
      "focus" => app.activateWithOptions(NSApplicationActivationOptions::empty()),
      "minimize" => app.hide(),
      "restore" => app.unhide(),
      _ => false,
    }
  }
}

#[cfg(windows)]
mod win {
  use super::Target;
  use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM};
  use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
    ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE, SW_RESTORE, SW_SHOW, WS_EX_TOOLWINDOW,
  };

  #[link(name = "kernel32")]
  extern "system" {
    fn GetCurrentProcess() -> HANDLE;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
    fn QueryFullProcessImageNameW(process: HANDLE, flags: u32, name: *mut u16, len: *mut u32) -> i32;
    fn GetProcessTimes(process: HANDLE, created: *mut FILETIME, end: *mut FILETIME,
      kernel: *mut FILETIME, user: *mut FILETIME) -> i32;
  }

  #[link(name = "advapi32")]
  extern "system" {
    fn OpenProcessToken(process: HANDLE, access: u32, token: *mut HANDLE) -> i32;
    fn GetTokenInformation(token: HANDLE, class: i32, out: *mut std::ffi::c_void, size: u32, len: *mut u32) -> i32;
    fn EqualSid(left: *const std::ffi::c_void, right: *const std::ffi::c_void) -> i32;
  }

  unsafe fn same_user(process: HANDLE) -> bool {
    // TOKEN_USER starts with a SID pointer into the supplied, pointer-aligned buffer.
    // Compare before either buffer moves. Higher-integrity windows are never eligible.
    let mut users = [[0usize; 32]; 2];
    for (buffer, handle) in users.iter_mut().zip([GetCurrentProcess(), process]) {
      let mut token = HANDLE::default();
      if OpenProcessToken(handle, 8 /* TOKEN_QUERY */, &mut token) == 0 { return false; }
      let mut elevated = 1u32;
      let mut len = 0;
      let ok = GetTokenInformation(token, 20 /* TokenElevation */, (&mut elevated as *mut u32).cast(), 4, &mut len) != 0
        && elevated == 0 && GetTokenInformation(token, 1 /* TokenUser */, buffer.as_mut_ptr().cast(),
          std::mem::size_of_val(buffer) as u32, &mut len) != 0 && buffer[0] != 0;
      let _ = CloseHandle(token);
      if !ok { return false; }
    }
    EqualSid(users[0][0] as *const _, users[1][0] as *const _) != 0
  }

  unsafe fn inspect(hwnd: HWND, wanted: &str) -> Option<Target> {
    if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok()
      || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 { return None; }
    let mut pid = 0;
    if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == std::process::id() { return None; }
    let process = OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, 0, pid);
    if process.is_invalid() { return None; }
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    let [mut created, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    let name = (QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0)
      .then(|| String::from_utf16(path.get(..len as usize)?).ok()).flatten()
      .and_then(|s| std::path::Path::new(&s).file_stem()?.to_str().map(str::to_owned))
      .filter(|n| n.eq_ignore_ascii_case(wanted));
    let ok = name.is_some() && same_user(process)
      && GetProcessTimes(process, &mut created, &mut end, &mut kernel, &mut user) != 0;
    let _ = CloseHandle(process);
    if !ok { return None; }
    let started = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
    Some(Target { window:hwnd.0 as usize, name:name?, started, pid })
  }

  struct Query<'a> { name: &'a str, matches: Vec<Target> }

  unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> windows::core::BOOL {
    let query = &mut *(data.0 as *mut Query<'_>);
    if let Some(t) = inspect(hwnd, query.name) { query.matches.push(t); }
    true.into()
  }

  pub(super) fn find(name: &str) -> Option<Target> {
    let mut query = Query { name, matches: Vec::new() };
    unsafe { EnumWindows(Some(collect), LPARAM(&mut query as *mut _ as isize)).ok()?; }
    let first = query.matches.first()?;
    if query.matches.iter().all(|t| t.pid == first.pid && t.started == first.started) {
      Some(query.matches.swap_remove(0))
    } else {
      None
    }
  }

  pub(super) fn apply(target: &Target, action: &str) -> bool {
    let hwnd = HWND(target.window as *mut _);
    unsafe {
      if inspect(hwnd, &target.name).as_ref() != Some(target) { return false; }
      match action {
        "focus" => {
          let _ = AllowSetForegroundWindow(target.pid);
          if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
          }
          if SetForegroundWindow(hwnd).as_bool() {
            true
          } else {
            let _ = BringWindowToTop(hwnd);
            ShowWindowAsync(hwnd, SW_SHOW).as_bool() || SetForegroundWindow(hwnd).as_bool()
          }
        }
        "minimize" => ShowWindowAsync(hwnd, SW_MINIMIZE).as_bool(),
        "restore" => ShowWindowAsync(hwnd, SW_RESTORE).as_bool(),
        _ => false,
      }
    }
  }
}
