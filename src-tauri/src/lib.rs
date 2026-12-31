mod runtime_log;
mod batch_queue;
#[cfg(desktop)]
mod browser_bridge;
mod builtin_browser;
mod chrome_cdp;
mod cookie_vault;
mod desktop_capture;
mod group_orchestrator;
mod group_transport;
#[cfg(desktop)]
mod im_channel;
mod local_kb;
mod mcp_client;
#[cfg(desktop)]
mod memory_pressure;
#[cfg(desktop)]
mod muse_native_bridge;
mod muse_superpowers;
mod note_agent;
mod platform;
mod protocol_client;
mod protocol_cue;
mod protocol_dot;
mod protocol_hark;
mod protocol_muse;
mod protocol_xiaodou;
mod providers;
mod proxy_bridge;
mod self_hosted_sync;
mod session_manager;
mod singbox_sidecar;
mod site_adapters;
mod storage;
mod sync_bundle;
mod updater;

use mcp_client::McpToolInfo;
use platform::ProxyTestResult;
use session_manager::{
  AccountHealthCheckReport, CachedMediaPayload, DesktopMemorySummary, ImportSyncBundleResponse,
  ManagerSnapshot, McpToolApprovalItem, MuseApprovalStateResponse, NoteExportResponse,
  ScanQrResult, SessionManager, APP_TITLE,
};
use singbox_sidecar::{LocalClashControllerInfo, LocalClashDiscoveryResult};
use site_adapters::SiteAdaptersSnapshot;
use storage::{
  AccountKey, BrowserBridgeStatus, ExternalAgentKind, GroupMemberRole, GroupSharedSkill,
  GroupWorkflowMode, ImChannelConfig, ImChannelRuntimeStatus, ImWechatQrPollResult,
  ImWechatQrStartResult, McpClientServerRecord, SubscriptionNode,
};
use sync_bundle::{
  CloudSyncConfigQrResult, CloudSyncPushResult, CloudSyncRequestConfig, CloudSyncTestResult,
  ExportSyncBundleResponse, LanSyncShareInfo, WebDavPushResult, WebDavTestResult,
};
#[cfg(desktop)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(desktop)]
use tauri::Emitter;
use tauri::{AppHandle, Manager, State};
use updater::{InstallUpdateOutcome, InstallUpdateRequest, UpdateCheckResult};

#[cfg(desktop)]
static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

#[cfg(desktop)]
pub(crate) fn mark_quit_requested() {
  QUIT_REQUESTED.store(true, Ordering::SeqCst);
}

#[cfg(desktop)]
pub(crate) fn cleanup_tray_before_exit(app: &AppHandle) {
  if let Some(mgr) = app.try_state::<Arc<SessionManager>>() {
    mgr.stop_local_controls();
  }
  if let Some(tray) = app.tray_by_id("main-tray") {
    let _ = tray.set_visible(false);
  }
  let _ = app.remove_tray_by_id("main-tray");
  if let Some(guard) = app.try_state::<SingleInstanceGuard>() {
    guard.release();
  }
}

#[cfg(desktop)]
pub(crate) struct SingleInstanceGuard {
  port: u16,
  wake_path: std::path::PathBuf,
  wake_payload: String,
  stop_flag: Arc<AtomicBool>,
  released: AtomicBool,
  lock_file: std::sync::Mutex<Option<std::fs::File>>,
}

#[cfg(unix)]
fn try_acquire_unix_exclusive_flock(file: &std::fs::File) -> Result<(), std::io::Error> {
  use std::os::unix::io::AsRawFd;
  const LOCK_EX: std::ffi::c_int = 2;
  const LOCK_NB: std::ffi::c_int = 4;
  extern "C" {
    fn flock(fd: std::ffi::c_int, operation: std::ffi::c_int) -> std::ffi::c_int;
  }
  let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
  if rc == 0 {
    Ok(())
  } else {
    Err(std::io::Error::last_os_error())
  }
}

#[cfg(desktop)]
impl SingleInstanceGuard {
  pub(crate) fn release(&self) {
    if self.released.swap(true, Ordering::AcqRel) {
      return;
    }
    self.stop_flag.store(true, Ordering::Release);
    let owned_wake = std::fs::read_to_string(&self.wake_path)
      .ok()
      .is_some_and(|raw| raw.trim() == self.wake_payload);
    if owned_wake {
      let _ = std::fs::remove_file(&self.wake_path);
    }
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
    let _ = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(80));
    if let Ok(mut guard) = self.lock_file.lock() {
      drop(guard.take());
    }
  }
}

#[cfg(desktop)]
impl Drop for SingleInstanceGuard {
  fn drop(&mut self) {
    self.release();
  }
}

#[cfg(desktop)]
fn try_wake_existing_instance(wake_path: &std::path::Path) -> bool {
  use std::io::{BufRead, BufReader, Write};
  let Ok(raw) = std::fs::read_to_string(wake_path) else {
    return false;
  };
  let Some((port_str, token)) = raw.trim().split_once(':') else {
    return false;
  };
  let Ok(port) = port_str.parse::<u16>() else {
    return false;
  };
  let clean_token = token.trim();
  if clean_token.is_empty() {
    return false;
  }
  let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
  let Ok(mut stream) =
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500))
  else {
    return false;
  };
  let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
  let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(500)));
  if writeln!(stream, "SHOW {clean_token}").is_err() {
    return false;
  }
  let _ = stream.flush();
  let mut line = String::new();
  let mut reader = BufReader::new(stream);
  matches!(reader.read_line(&mut line), Ok(n) if n > 0 && line.trim() == "OK")
}

#[cfg(desktop)]
pub(crate) fn try_acquire_single_instance(
  app_data_dir: &std::path::Path,
  on_wake: impl Fn() + Send + 'static,
) -> Option<SingleInstanceGuard> {
  use std::io::{BufRead, BufReader, Write};

  let _ = std::fs::create_dir_all(app_data_dir);
  let wake_path = app_data_dir.join("single_instance.wake");
  let lock_path = app_data_dir.join("single_instance.lock");
  let mut acquired_lock: Option<std::fs::File> = None;

  for attempt in 0..6 {
    if try_wake_existing_instance(&wake_path) {
      return None;
    }

    #[cfg(windows)]
    {
      use std::os::windows::fs::OpenOptionsExt;
      match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .share_mode(0)
        .open(&lock_path)
      {
        Ok(file) => {
          acquired_lock = Some(file);
        }
        Err(_) => {
          if attempt < 5 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            continue;
          }
          let _ = try_wake_existing_instance(&wake_path);
          return None;
        }
      }
    }

    #[cfg(unix)]
    {
      match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(&lock_path)
      {
        Ok(file) => {
          if try_acquire_unix_exclusive_flock(&file).is_ok() {
            acquired_lock = Some(file);
          } else {
            if attempt < 5 {
              std::thread::sleep(std::time::Duration::from_millis(80));
              continue;
            }
            let _ = try_wake_existing_instance(&wake_path);
            return None;
          }
        }
        Err(_) => {
          if attempt < 5 {
            std::thread::sleep(std::time::Duration::from_millis(80));
            continue;
          }
          return None;
        }
      }
    }
    break;
  }
  #[cfg(any(windows, unix))]
  if acquired_lock.is_none() {
    return None;
  }

  let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
    return None;
  };
  let Ok(addr) = listener.local_addr() else {
    return None;
  };
  let port = addr.port();
  let token = uuid::Uuid::new_v4().simple().to_string();
  let payload = format!("{port}:{token}");
  if std::fs::write(&wake_path, payload.as_bytes()).is_err() {
    return None;
  }

  let stop_flag = Arc::new(AtomicBool::new(false));
  let stop_thread = Arc::clone(&stop_flag);
  std::thread::spawn(move || {
    for stream in listener.incoming().flatten() {
      if stop_thread.load(Ordering::Acquire) || QUIT_REQUESTED.load(Ordering::Acquire) {
        break;
      }
      let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
      let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(500)));
      let mut reader = BufReader::new(stream);
      let mut line = String::new();
      if reader.read_line(&mut line).is_ok() {
        if stop_thread.load(Ordering::Acquire) || QUIT_REQUESTED.load(Ordering::Acquire) {
          break;
        }
        if let Some(recv_tok) = line.trim().strip_prefix("SHOW ") {
          if recv_tok.trim() == token {
            let mut stream = reader.into_inner();
            let _ = writeln!(stream, "OK");
            let _ = stream.flush();
            on_wake();
          }
        }
      }
    }
  });

  Some(SingleInstanceGuard {
    port,
    wake_path,
    wake_payload: payload,
    stop_flag,
    released: AtomicBool::new(false),
    lock_file: std::sync::Mutex::new(acquired_lock),
  })
}

#[cfg(desktop)]
pub(crate) struct TrayMenuState {
  pub english: AtomicBool,
  pub last_signature: std::sync::Mutex<u64>,
}

#[cfg(desktop)]
fn show_and_focus_main_window(app: &AppHandle) {
  platform::restore_and_focus_main_window(app);
}

#[cfg(desktop)]
fn clamp_window_bounds_to_monitors(
  saved: &storage::MainWindowBounds,
  monitors: &[(i32, i32, u32, u32)],
) -> Option<(i32, i32, u32, u32)> {
  if saved.width == 0 || saved.height == 0 || monitors.is_empty() {
    return None;
  }
  let sx1 = saved.x as i64;
  let sy1 = saved.y as i64;
  let sx2 = sx1 + saved.width as i64;
  let sy2 = sy1 + saved.height as i64;

  let mut best: Option<(i64, (i32, i32, u32, u32))> = None;
  for &(mx, my, mw, mh) in monitors {
    if mw == 0 || mh == 0 {
      continue;
    }
    let mx1 = mx as i64;
    let my1 = my as i64;
    let mx2 = mx1 + mw as i64;
    let my2 = my1 + mh as i64;
    let overlap_w = (sx2.min(mx2) - sx1.max(mx1)).max(0);
    let overlap_h = (sy2.min(my2) - sy1.max(my1)).max(0);
    if overlap_w >= 200 && overlap_h >= 120 {
      let area = overlap_w.saturating_mul(overlap_h);
      if best.is_none_or(|(best_area, _)| area > best_area) {
        best = Some((area, (mx, my, mw, mh)));
      }
    }
  }

  let (_, (mx, my, mw, mh)) = best?;
  let min_w = 760u32.min(mw);
  let min_h = 520u32.min(mh);
  let w = saved.width.clamp(min_w, mw);
  let h = saved.height.clamp(min_h, mh);
  let max_x = mx.saturating_add(mw.saturating_sub(w) as i32);
  let max_y = my.saturating_add(mh.saturating_sub(h) as i32);
  let x = saved.x.clamp(mx, max_x);
  let y = saved.y.clamp(my, max_y);
  Some((x, y, w, h))
}

#[cfg(desktop)]
fn build_tray_menu(
  app: &AppHandle,
  snap: Option<&ManagerSnapshot>,
  english: bool,
) -> Result<(tauri::menu::Menu<tauri::Wry>, u64), String> {
  use std::hash::{Hash, Hasher};
  use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};

  let mut hasher = std::collections::hash_map::DefaultHasher::new();
  english.hash(&mut hasher);

  let (toggle_lbl, palette_lbl, refresh_lbl, quit_lbl) = if english {
    (
      "Show / Hide Window",
      "Command Palette (Cmd/Ctrl+K)",
      "Refresh All Quotas",
      "Quit AgentMe",
    )
  } else {
    (
      "显示 / 隐藏窗口",
      "打开命令面板 (⌘K)",
      "一键刷新全部额度",
      "退出 AgentMe",
    )
  };

  let mut picked: Vec<(String, String, String, bool)> = Vec::new();
  let mut low_quota_count = 0usize;
  let mut sound_enabled = true;

  if let Some(s) = snap {
    sound_enabled = s.settings.reply_sound_enabled;
    let threshold = s.settings.low_quota_alert_threshold_pct;
    for acc in &s.accounts {
      if acc.auth_state == storage::AuthState::Authenticated
        && threshold > 0
        && acc.quota_percent.is_some_and(|pct| pct <= threshold)
      {
        low_quota_count += 1;
      }
    }

    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut push_acc = |acc: &storage::AccountRecord, is_active: bool, is_warm: bool| {
      if picked.len() >= 5 {
        return;
      }
      let pair = (acc.provider_id.as_str().to_string(), acc.uuid.clone());
      if !seen.insert(pair.clone()) {
        return;
      }
      let prov_name = s
        .providers
        .iter()
        .find(|p| p.id == acc.provider_id)
        .map(|p| p.short_name.as_str())
        .unwrap_or(acc.provider_id.as_str());
      let prefix = if is_active {
        "● "
      } else if is_warm {
        "○ "
      } else {
        ""
      };
      let quota_suffix = acc
        .quota_percent
        .map(|pct| format!(" · {pct}%"))
        .unwrap_or_default();
      let display = crate::session_manager::SessionManager::account_display_name(acc);
      let label = format!("{prefix}[{prov_name}] {display}{quota_suffix}");
      let id = format!("tray_acc::{}::{}", pair.0, pair.1);
      picked.push((id, label, display.to_string(), is_active));
    };

    if let Some(active) = &s.active_account {
      if let Some(acc) = s
        .accounts
        .iter()
        .find(|a| a.provider_id == active.provider_id && a.uuid == active.uuid)
      {
        push_acc(acc, true, true);
      }
    }
    for warm in &s.warm_accounts {
      if let Some(acc) = s
        .accounts
        .iter()
        .find(|a| a.provider_id == warm.provider_id && a.uuid == warm.uuid)
      {
        push_acc(acc, false, true);
      }
    }
    for acc in s
      .accounts
      .iter()
      .filter(|a| a.auth_state == storage::AuthState::Authenticated)
    {
      push_acc(acc, false, false);
    }
    for acc in &s.accounts {
      push_acc(acc, false, false);
    }
  }

  low_quota_count.hash(&mut hasher);
  sound_enabled.hash(&mut hasher);
  picked.hash(&mut hasher);
  let signature = hasher.finish();

  let toggle_item =
    MenuItem::with_id(app, "tray_toggle", toggle_lbl, true, None::<&str>).map_err(|e| e.to_string())?;
  let palette_item = MenuItem::with_id(app, "tray_cmd_palette", palette_lbl, true, None::<&str>)
    .map_err(|e| e.to_string())?;
  let sep1 = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;

  let mut acc_items: Vec<MenuItem<tauri::Wry>> = Vec::with_capacity(picked.len());
  for (id, label, _, _) in &picked {
    acc_items.push(
      MenuItem::with_id(app, id.as_str(), label.as_str(), true, None::<&str>)
        .map_err(|e| e.to_string())?,
    );
  }
  let sep2 = if acc_items.is_empty() {
    None
  } else {
    Some(PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?)
  };

  let low_quota_item = if low_quota_count > 0 {
    let txt = if english {
      format!("⚠ {low_quota_count} low-quota account(s)")
    } else {
      format!("⚠ {low_quota_count} 个账号低额预警")
    };
    Some(
      MenuItem::with_id(app, "tray_low_quota_info", txt, false, None::<&str>)
        .map_err(|e| e.to_string())?,
    )
  } else {
    None
  };

  let refresh_item = MenuItem::with_id(app, "tray_refresh_quotas", refresh_lbl, true, None::<&str>)
    .map_err(|e| e.to_string())?;
  let sound_lbl = if english {
    if sound_enabled {
      "Notification Sound: On"
    } else {
      "Notification Sound: Muted"
    }
  } else if sound_enabled {
    "提示音：开启"
  } else {
    "提示音：静音"
  };
  let sound_item = MenuItem::with_id(app, "tray_toggle_sound", sound_lbl, true, None::<&str>)
    .map_err(|e| e.to_string())?;
  let sep3 = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
  let quit_item =
    MenuItem::with_id(app, "tray_quit", quit_lbl, true, None::<&str>).map_err(|e| e.to_string())?;

  let mut refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = Vec::new();
  refs.push(&toggle_item);
  refs.push(&palette_item);
  refs.push(&sep1);
  for item in &acc_items {
    refs.push(item);
  }
  if let Some(ref s2) = sep2 {
    refs.push(s2);
  }
  if let Some(ref lq) = low_quota_item {
    refs.push(lq);
  }
  refs.push(&refresh_item);
  refs.push(&sound_item);
  #[cfg(any(target_os = "macos", windows))]
  let stop = MenuItem::with_id(app, "tray_stop_desktop",
    if english { "Stop desktop control" } else { "紧急停止整机控制" }, true, None::<&str>)
    .map_err(|e| e.to_string())?;
  #[cfg(any(target_os = "macos", windows))]
  refs.push(&stop);
  refs.push(&sep3);
  refs.push(&quit_item);

  let menu = Menu::with_items(app, &refs).map_err(|e| e.to_string())?;
  Ok((menu, signature))
}

#[cfg(desktop)]
pub(crate) fn refresh_tray_menu(app: &AppHandle, snap: &ManagerSnapshot) {
  let Some(tray) = app.tray_by_id("main-tray") else {
    return;
  };
  let Some(state) = app.try_state::<TrayMenuState>() else {
    return;
  };
  let english = state.english.load(Ordering::Acquire);
  let Ok((menu, sig)) = build_tray_menu(app, Some(snap), english) else {
    return;
  };
  {
    let mut last = state
      .last_signature
      .lock()
      .unwrap_or_else(|e| e.into_inner());
    if *last == sig {
      return;
    }
    *last = sig;
  }
  let _ = tray.set_menu(Some(menu));
}

#[cfg(desktop)]
fn handle_menu_action(app_handle: &AppHandle, raw_id: &str) {
  match raw_id {
    "tray_toggle" => SessionManager::toggle_main_window(app_handle),
    "tray_stop_desktop" => session_manager::local_controls::emergency_stop(app_handle),
    "tray_cmd_palette" | "menu_cmd_palette" => {
      show_and_focus_main_window(app_handle);
      let _ = app_handle.emit_to("manager", "open-command-palette", ());
    }
    "tray_refresh_quotas" | "menu_refresh_quotas" => {
      let _ = app_handle.emit_to("manager", "trigger-refresh-quotas", ());
    }
    "tray_toggle_sound" => {
      let _ = app_handle.emit_to("manager", "toggle-notification-sound", ());
    }
    "menu_toggle_builtin_browser" => {
      show_and_focus_main_window(app_handle);
      let _ = app_handle.emit_to("manager", "toggle-builtin-browser", ());
    }
    "tray_quit" => {
      if let Some(mgr) = app_handle.try_state::<Arc<SessionManager>>() {
        #[cfg(desktop)]
        mgr.shutdown_muse_browser_plugin_sync();
        if let Err(err) = mgr.flush_pending_store_save_blocking() {
          crate::applog!("[tray_quit] 退出保存配置失败: {err}");
        }
      }
      mark_quit_requested();
      cleanup_tray_before_exit(app_handle);
      app_handle.exit(0);
    }
    other => {
      if let Some(rest) = other.strip_prefix("tray_acc::") {
        if let Some((provider_id, uuid)) = rest.split_once("::") {
          show_and_focus_main_window(app_handle);
          let _ = app_handle.emit_to(
            "manager",
            "tray-switch-account",
            serde_json::json!({ "providerId": provider_id, "uuid": uuid }),
          );
        }
      }
    }
  }
}

#[tauri::command]
async fn local_control(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  request: serde_json::Value,
) -> Result<serde_json::Value, String> {
  #[cfg(desktop)]
  return mgr.local_control(&app, &webview, request).await;
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, webview, request);
    Err("仅支持 Windows 和 macOS".into())
  }
}

#[tauri::command]
async fn get_manager_state(mgr: State<'_, Arc<SessionManager>>) -> Result<ManagerSnapshot, String> {
  Ok(mgr.get_snapshot().await)
}

#[tauri::command]
async fn select_provider(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  provider_id: String,
) -> Result<ManagerSnapshot, String> {
  mgr.select_provider(&app, &provider_id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn add_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  provider_id: String,
  alias: String,
  proxy_url: Option<String>,
  timezone: Option<String>,
  raw_cookies: Option<String>,
  proxy_pool_id: Option<String>,
  proxy_pool_node_id: Option<String>,
  proxy_via_relay: Option<bool>,
) -> Result<ManagerSnapshot, String> {
  mgr
    .add_account(
      &app,
      &provider_id,
      &alias,
      proxy_url.as_deref(),
      timezone.as_deref(),
      raw_cookies.as_deref(),
      proxy_pool_id.as_deref(),
      proxy_pool_node_id.as_deref(),
      proxy_via_relay,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn rename_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  provider_id: String,
  uuid: String,
  alias: String,
  remark: Option<String>,
  account_email: Option<String>,
  proxy_url: Option<String>,
  timezone: Option<String>,
  proxy_pool_id: Option<String>,
  proxy_pool_node_id: Option<String>,
  proxy_via_relay: Option<bool>,
  lightweight_chat: Option<bool>,
  keep_ready: Option<bool>,
) -> Result<ManagerSnapshot, String> {
  mgr
    .update_account_settings(
      &app,
      &provider_id,
      &uuid,
      &alias,
      remark.as_deref(),
      account_email.as_deref(),
      proxy_url.as_deref(),
      timezone.as_deref(),
      proxy_pool_id.as_deref(),
      proxy_pool_node_id.as_deref(),
      proxy_via_relay,
      lightweight_chat,
      keep_ready,
    )
    .await
}

#[tauri::command]
async fn copy_account_cookie(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以复制 Cookie".to_string());
  }
  mgr.copy_account_cookie(&app, &provider_id, &uuid).await
}

#[tauri::command]
async fn import_account_cookies(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  raw_cookies: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入 Cookie".to_string());
  }
  mgr
    .import_account_cookies(&app, &provider_id, &uuid, &raw_cookies)
    .await
}

#[tauri::command]
async fn start_cue_browser_login(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发起 Cue 登录".to_string());
  }
  mgr.start_cue_browser_login(&app, &uuid).await
}

#[tauri::command]
async fn import_cue_token_or_cookies(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  raw_input: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入 Cue 凭据".to_string());
  }
  mgr.import_cue_token_or_cookies(&app, &uuid, &raw_input).await
}

#[tauri::command]
async fn refresh_cue_account_status(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  mgr.refresh_cue_account_status(&app, &uuid).await
}

#[tauri::command]
async fn sync_cue_agents(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  mgr.sync_cue_agents(&app, &uuid).await
}

#[tauri::command]
async fn select_cue_agent(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  uuid: String,
  agent_uid: String,
) -> Result<ManagerSnapshot, String> {
  mgr.select_cue_agent(&app, &uuid, &agent_uid).await
}

#[tauri::command]
async fn save_cue_custom_role(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  uuid: String,
  role_id: Option<String>,
  name: String,
  session_uid: Option<String>,
  role_prompt: Option<String>,
) -> Result<ManagerSnapshot, String> {
  mgr
    .save_cue_custom_role(
      &app,
      &uuid,
      role_id.as_deref(),
      &name,
      session_uid.as_deref(),
      role_prompt.as_deref(),
    )
    .await
}

#[tauri::command]
async fn delete_cue_custom_role(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  uuid: String,
  role_id: String,
) -> Result<ManagerSnapshot, String> {
  mgr.delete_cue_custom_role(&app, &uuid, &role_id).await
}

#[tauri::command]
async fn logout_cue_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  mgr.logout_cue_account(&app, &uuid).await
}

#[tauri::command]
async fn start_xiaodou_qr_login(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<session_manager::XiaodouQrStartResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发起小豆扫码登录".to_string());
  }
  mgr.start_xiaodou_qr_login(&uuid).await
}

#[tauri::command]
async fn poll_xiaodou_qr_login(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  token: String,
) -> Result<session_manager::XiaodouQrPollResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以轮询小豆扫码状态".to_string());
  }
  mgr.poll_xiaodou_qr_login(&app, &uuid, &token).await
}

#[tauri::command]
async fn logout_xiaodou_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以退出小豆账号".to_string());
  }
  mgr.logout_xiaodou_account(&app, &uuid).await
}

#[tauri::command]
async fn start_dot_browser_login(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发起 ChatGPT Dot 授权登录".to_string());
  }
  mgr.start_dot_browser_login(&app, &uuid).await
}

#[tauri::command]
async fn cancel_dot_browser_login(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以取消 ChatGPT Dot 登录等待".to_string());
  }
  mgr.cancel_dot_browser_login(&app, &uuid).await
}

#[tauri::command]
async fn complete_dot_oauth_callback(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  input: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入 ChatGPT Dot 授权凭据".to_string());
  }
  mgr.complete_dot_oauth_callback(&app, &uuid, &input).await
}

#[tauri::command]
async fn logout_dot_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以退出 ChatGPT Dot 账号".to_string());
  }
  mgr.logout_dot_account(&app, &uuid).await
}

#[tauri::command]
async fn send_xiaodou_sms_code(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  mobile: String,
) -> Result<session_manager::XiaodouSmsSendResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发送小豆短信验证码".to_string());
  }
  mgr.send_xiaodou_sms_code(&uuid, &mobile).await
}

#[tauri::command]
async fn login_xiaodou_sms_code(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  mobile: String,
  code: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以登录小豆账号".to_string());
  }
  mgr.login_xiaodou_sms_code(&app, &uuid, &mobile, &code).await
}

#[tauri::command]
async fn open_xiaodou_sso_login(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以打开小豆认证窗口".to_string());
  }
  mgr.open_xiaodou_sso_login(&app, &uuid).await
}

#[tauri::command]
async fn check_xiaodou_login_status(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以同步小豆登录态".to_string());
  }
  mgr.check_xiaodou_login_status(&app, &uuid).await
}

#[tauri::command]
async fn cancel_cue_browser_waiting(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以取消浏览器等待".to_string());
  }
  mgr.cancel_cue_browser_waiting(&app, &uuid).await
}

#[tauri::command]
async fn reopen_hark_browser_login(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以拉起 Hark 登录".to_string());
  }
  mgr.reopen_hark_browser_login(&app, &uuid).await
}

#[tauri::command]
async fn cancel_hark_browser_waiting(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以取消浏览器等待".to_string());
  }
  mgr.cancel_hark_browser_waiting(&app, &uuid).await
}

#[tauri::command]
async fn send_cue_direct_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  content: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发送 Cue 单聊消息".to_string());
  }
  mgr.send_cue_direct_message(&app, &uuid, &content).await
}

#[tauri::command]
async fn clear_cue_direct_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以开启 Cue 新对话".to_string());
  }
  mgr.clear_cue_direct_chat(&app, &uuid).await
}

#[tauri::command]
async fn set_account_lightweight_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换轻量单聊模式".to_string());
  }
  mgr
    .set_account_lightweight_chat(&app, &provider_id, &uuid, enabled)
    .await
}

#[tauri::command]
async fn set_account_keep_ready(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以设置保持就绪".to_string());
  }
  mgr
    .set_account_keep_ready(&app, &provider_id, &uuid, enabled)
    .await
}

#[tauri::command]
async fn prewarm_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以预热账号".to_string());
  }
  mgr.prewarm_account(&app, &provider_id, &uuid).await
}

#[tauri::command]
async fn batch_set_lightweight_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以批量切换轻量模式".to_string());
  }
  mgr.batch_set_lightweight_chat(&app, enabled).await
}

#[tauri::command]
async fn recommend_team(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  origin: storage::TeamOrigin,
  goal: String,
  candidates: Vec<AccountKey>,
) -> Result<Vec<session_manager::teamwork::Assignment>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以请求组队建议".into());
  }
  mgr.recommend_team(&app, origin, goal, candidates).await
}

#[tauri::command]
async fn dispatch_confirmed_work(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  request: session_manager::teamwork::ConfirmedWork,
) -> Result<String, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以派发任务".into());
  }
  mgr.dispatch_confirmed_work(&app, request).await
}

#[tauri::command]
async fn list_local_team_tasks(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  origin: storage::TeamOrigin,
) -> Result<Vec<storage::LocalTeamTask>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以读取本机任务".into());
  }
  Ok(mgr.list_local_team_tasks(origin).await)
}

#[tauri::command]
async fn retain_team_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: String,
) -> Result<String, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保留群聊".into());
  }
  mgr.retain_team_chat(&app, id).await
}

#[tauri::command]
async fn cancel_team_task(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: String,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以停止任务".into());
  }
  mgr.cancel_team_task(&app, id).await
}

#[tauri::command]
async fn send_direct_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  content: String,
  attachments: Option<Vec<crate::protocol_client::DirectUploadAttachment>>,
) -> Result<ManagerSnapshot, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以发送单聊消息".to_string());
  }
  mgr
    .send_direct_message(&app, &provider_id, &uuid, &content, attachments)
    .await
}

#[tauri::command]
async fn resolve_direct_approval(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  msg_id: String,
  decision: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以处理单聊授权".to_string());
  }
  mgr
    .resolve_direct_approval(&app, &provider_id, &uuid, &msg_id, &decision)
    .await
}

#[tauri::command]
async fn clear_direct_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以开启新对话".to_string());
  }
  mgr.clear_direct_chat(&app, &provider_id, &uuid).await
}

#[tauri::command]
async fn cancel_direct_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  msg_id: Option<String>,
  message_id: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以停止单聊回复".to_string());
  }
  let target_msg_id = msg_id
    .or(message_id)
    .ok_or_else(|| "缺少待取消的消息 ID".to_string())?;
  mgr
    .cancel_direct_message(&app, &provider_id, &uuid, &target_msg_id)
    .await
}

#[tauri::command]
async fn retry_direct_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  msg_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以重试单聊回复".to_string());
  }
  mgr
    .retry_direct_message(&app, &provider_id, &uuid, &msg_id)
    .await
}

#[tauri::command]
async fn export_chat_markdown(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  filename: String,
  content: String,
) -> Result<session_manager::ExportChatMarkdownResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出对话记录".to_string());
  }
  mgr.export_chat_markdown(&app, &filename, &content).await
}

#[tauri::command]
async fn export_active_webview_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<session_manager::ExportChatMarkdownResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出当前对话记录".to_string());
  }
  mgr
    .export_active_webview_chat(&app, &provider_id, &uuid)
    .await
}

#[tauri::command]
async fn set_protocol_capture_enabled(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换协议抓包诊断".to_string());
  }
  mgr.set_protocol_capture_enabled(&app, enabled).await
}

#[tauri::command]
async fn export_protocol_capture(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<session_manager::ExportProtocolCaptureResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出协议抓包日志".to_string());
  }
  mgr.export_protocol_capture(&app).await
}

#[tauri::command]
async fn remove_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  mgr.remove_account(&app, &provider_id, &uuid).await
}

#[tauri::command]
async fn reorder_accounts(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  ordered_uuids: Vec<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以调整账号顺序".to_string());
  }
  #[cfg(not(desktop))]
  let _ = &app;
  let snap = mgr.reorder_accounts(&provider_id, ordered_uuids).await?;
  #[cfg(desktop)]
  crate::refresh_tray_menu(&app, &snap);
  Ok(snap)
}

#[tauri::command]
async fn reveal_downloaded_file(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  download_id: u64,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以打开下载文件夹".to_string());
  }
  mgr.reveal_downloaded_file(download_id).await
}

#[tauri::command]
async fn open_muse_network(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  uuid: String,
  link: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以打开 Muse 共享空间".into());
  }
  mgr.open_muse_network(&app, &uuid, &link).await
}

#[tauri::command]
async fn switch_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  provider_id: String,
  uuid: String,
  group_chats_version: Option<String>,
  cue_direct_chats_version: Option<String>,
) -> Result<ManagerSnapshot, String> {
  let snap = mgr.switch_account(&app, &provider_id, &uuid).await?;
  Ok(snap.for_account_switch(group_chats_version.as_deref(), cue_direct_chats_version.as_deref()))
}

#[tauri::command]
async fn set_modal_active(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  active: bool,
  group_chats_version: Option<String>,
  cue_direct_chats_version: Option<String>,
) -> Result<ManagerSnapshot, String> {
  let snap = mgr.set_modal_active(&app, active).await?;
  Ok(snap.for_account_switch(group_chats_version.as_deref(), cue_direct_chats_version.as_deref()))
}

#[tauri::command]
async fn set_ui_zoom(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  zoom_percent: u16,
  persist: Option<bool>,
  preview_only: Option<bool>,
) -> Result<Option<ManagerSnapshot>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以修改缩放比例".to_string());
  }
  mgr
    .set_ui_zoom(&app, zoom_percent, persist.unwrap_or(true), preview_only.unwrap_or(false))
    .await
}

#[tauri::command]
async fn set_desktop_drawer_open(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  open: bool,
) -> Result<(), String> {
  mgr.set_desktop_drawer_open(&app, open).await
}

#[tauri::command]
async fn set_desktop_left_pane_width(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  width: f64,
  top_offset: Option<f64>,
  viewport_width: Option<f64>,
  viewport_height: Option<f64>,
) -> Result<(), String> {
  mgr
    .set_desktop_left_pane_width(&app, width, top_offset, viewport_width, viewport_height)
    .await
}

#[tauri::command]
async fn set_app_theme(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  mode: String,
  effective_dark: bool,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换应用主题".to_string());
  }
  mgr.set_app_theme(&app, &mode, effective_dark).await
}

#[tauri::command]
async fn set_app_language(
  app: AppHandle,
  webview: tauri::Webview,
  language: String,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("Only the account manager can change the app language".to_string());
  }
  let english = match language.as_str() {
    "en" => true,
    "zh-CN" => false,
    _ => return Err("Unsupported app language".to_string()),
  };

  #[cfg(desktop)]
  {
    let tooltip = if english {
      "AgentMe · AI Account Cockpit"
    } else {
      "AgentMe · AI 助手多账号工作台"
    };
    if let Some(state) = app.try_state::<TrayMenuState>() {
      state.english.store(english, Ordering::Release);
      if let Ok(mut last) = state.last_signature.lock() {
        *last = 0;
      }
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
      tray.set_tooltip(Some(tooltip)).map_err(|err| err.to_string())?;
    }
    if let Some(mgr) = app.try_state::<Arc<SessionManager>>() {
      let snap = mgr.get_snapshot().await;
      refresh_tray_menu(&app, &snap);
    }
  }

  #[cfg(mobile)]
  platform::mobile::set_ui_language(&app, english).await?;

  Ok(())
}

#[tauri::command]
async fn open_official_site(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  provider_id: String,
) -> Result<ManagerSnapshot, String> {
  mgr.open_official_site(&app, &provider_id).await
}

#[tauri::command]
async fn resolve_uuid_conflict(
  mgr: State<'_, Arc<SessionManager>>,
  keep_provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  mgr.resolve_uuid_conflict(&keep_provider_id, &uuid).await
}

#[tauri::command]
async fn dismiss_notice(mgr: State<'_, Arc<SessionManager>>) -> Result<ManagerSnapshot, String> {
  Ok(mgr.dismiss_notice().await)
}

#[tauri::command]
async fn trigger_quota_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
) -> Result<ManagerSnapshot, String> {
  mgr.trigger_silent_sync(&app, true).await;
  Ok(mgr.get_snapshot().await)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn test_account_proxy(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  proxy_url: String,
  account_uuid: Option<String>,
  proxy_pool_id: Option<String>,
  proxy_pool_node_id: Option<String>,
  proxy_via_relay: Option<bool>,
) -> Result<ProxyTestResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以测试代理连接".to_string());
  }
  mgr
    .test_account_proxy(
      &app,
      &provider_id,
      &proxy_url,
      account_uuid.as_deref(),
      proxy_pool_id.as_deref(),
      proxy_pool_node_id.as_deref(),
      proxy_via_relay,
    )
    .await
}

#[tauri::command]
async fn update_relay_proxy_settings(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
  pool_id: Option<String>,
  node_id: Option<String>,
  manual_url: Option<String>,
  bypass_tun: Option<bool>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以配置全局前置线路代理".to_string());
  }
  mgr
    .update_relay_proxy_settings(
      &app,
      enabled,
      pool_id.as_deref(),
      node_id.as_deref(),
      manual_url.as_deref(),
      bypass_tun,
    )
    .await
}

#[tauri::command]
async fn fetch_subscription_nodes(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  source: String,
) -> Result<Vec<SubscriptionNode>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以拉取订阅节点".to_string());
  }
  mgr.fetch_subscription_nodes(&source).await
}

#[tauri::command]
async fn discover_local_clash_sources(
  webview: tauri::Webview,
  controller_url: Option<String>,
  secret: Option<String>,
) -> Result<LocalClashDiscoveryResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以扫描本地 Clash".to_string());
  }
  Ok(singbox_sidecar::discover_local_clash_sources(controller_url.as_deref(), secret.as_deref()).await)
}

#[tauri::command]
async fn import_local_clash_file(
  webview: tauri::Webview,
  path: String,
) -> Result<Vec<SubscriptionNode>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入本地 Clash 配置".to_string());
  }
  singbox_sidecar::import_local_clash_file(&path).await
}

#[tauri::command]
async fn select_clash_controller_proxy(
  webview: tauri::Webview,
  controller_url: String,
  secret: Option<String>,
  group_name: String,
  proxy_name: String,
) -> Result<LocalClashControllerInfo, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换 Clash 节点".to_string());
  }
  singbox_sidecar::select_clash_controller_proxy(
    &controller_url,
    secret.as_deref(),
    &group_name,
    &proxy_name,
  )
  .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn save_proxy_pool(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: Option<String>,
  name: String,
  raw_proxies: Vec<String>,
  timezone: Option<String>,
  account_keys: Vec<AccountKey>,
  subscription_url: Option<String>,
  node_filter: Option<String>,
  subscription_nodes: Option<Vec<SubscriptionNode>>,
  bypass_tun: Option<bool>,
  dynamic_rotating: Option<bool>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以配置代理池".to_string());
  }
  mgr
    .save_proxy_pool(
      &app,
      id.as_deref(),
      &name,
      &raw_proxies,
      timezone.as_deref(),
      &account_keys,
      subscription_url.as_deref(),
      node_filter.as_deref(),
      subscription_nodes,
      bypass_tun.unwrap_or(true),
      dynamic_rotating.unwrap_or(false),
    )
    .await
}

#[tauri::command]
async fn rotate_account_proxy_session(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以刷新代理会话".to_string());
  }
  mgr
    .rotate_account_proxy_session(&app, &provider_id, &uuid)
    .await
}

#[tauri::command]
async fn delete_proxy_pool(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  pool_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除代理池".to_string());
  }
  mgr.delete_proxy_pool(&app, &pool_id).await
}

#[tauri::command]
async fn test_proxy_pool(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  raw_proxies: Vec<String>,
  subscription_nodes: Option<Vec<SubscriptionNode>>,
  bypass_tun: Option<bool>,
  on_progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<Vec<session_manager::ProxyPoolNodeTestResult>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以测速代理池".to_string());
  }
  mgr
    .test_proxy_pool(
      &app,
      &provider_id,
      &raw_proxies,
      subscription_nodes,
      bypass_tun.unwrap_or(true),
      on_progress.map(|id| id.channel_on(webview)),
    )
    .await
}

#[tauri::command]
async fn check_accounts_proxy_health(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  account_uuid: Option<String>,
  verify_direct: Option<bool>,
) -> Result<Vec<session_manager::AccountProxyHealthResult>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以检测代理延迟".to_string());
  }
  mgr.check_accounts_proxy_health(&provider_id, account_uuid.as_deref(), verify_direct.unwrap_or(false)).await
}

#[tauri::command]
async fn reload_account(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以刷新账号".to_string());
  }
  mgr.reload_account(&app, &provider_id, &uuid).await
}

#[tauri::command]
async fn clear_account_data(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以清理账号缓存".to_string());
  }
  mgr.clear_account_data(&app, &provider_id, &uuid).await
}

#[tauri::command]
async fn cancel_group_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  message_id: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以停止群聊生成".to_string());
  }
  mgr
    .cancel_group_turn(&app, &group_id, message_id.as_deref())
    .await
}

#[tauri::command]
async fn run_account_health_check(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<AccountHealthCheckReport, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以执行账号体检".to_string());
  }
  mgr
    .run_account_health_check(&app, &provider_id, &uuid)
    .await
}

#[tauri::command]
async fn get_desktop_memory_summary(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<DesktopMemorySummary, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看内存状态".to_string());
  }
  Ok(mgr.get_desktop_memory_summary().await)
}

#[tauri::command]
async fn release_idle_desktop_webviews(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<DesktopMemorySummary, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以释放空闲页面".to_string());
  }
  Ok(mgr.release_idle_desktop_webviews(&app).await)
}

#[tauri::command]
async fn get_custom_reply_sound_data_url(
  mgr: State<'_, Arc<SessionManager>>,
) -> Result<Option<String>, String> {
  Ok(mgr.get_custom_reply_sound_data_url().await)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn update_app_settings(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  minimize_to_tray: bool,
  global_shortcut: String,
  auto_approve: Option<bool>,
  isolate_same_proxy_keep_alive: Option<bool>,
  max_warm_desktop_views: Option<u8>,
  idle_reclaim_mins: Option<u16>,
  silent_sync_interval_mins: Option<u16>,
  enable_protocol_transport: Option<bool>,
  ui_zoom_percent: Option<u16>,
  reply_notification_enabled: Option<bool>,
  reply_sound_enabled: Option<bool>,
  reply_sound_preset: Option<String>,
  reply_sound_volume: Option<u8>,
  reply_sound_custom_name: Option<String>,
  reply_sound_custom_data_url: Option<String>,
  clear_reply_sound_custom: Option<bool>,
  notify_only_when_background: Option<bool>,
  persistent_keep_alive_enabled: Option<bool>,
  mask_account_email: Option<bool>,
  auto_quota_relay_enabled: Option<bool>,
  quick_ask_shortcut: Option<String>,
  floating_ball_enabled: Option<bool>,
  muse_approval_mode: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以修改应用设置".to_string());
  }
  mgr
    .update_app_settings(
      &app,
      minimize_to_tray,
      &global_shortcut,
      auto_approve,
      isolate_same_proxy_keep_alive,
      max_warm_desktop_views,
      idle_reclaim_mins,
      silent_sync_interval_mins,
      enable_protocol_transport,
      ui_zoom_percent,
      reply_notification_enabled,
      reply_sound_enabled,
      reply_sound_preset,
      reply_sound_volume,
      reply_sound_custom_name,
      reply_sound_custom_data_url,
      clear_reply_sound_custom,
      notify_only_when_background,
      persistent_keep_alive_enabled,
      mask_account_email,
      auto_quota_relay_enabled,
      quick_ask_shortcut,
      floating_ball_enabled,
      muse_approval_mode,
    )
    .await
}

#[tauri::command]
async fn test_reply_notification(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enable_popup: bool,
  enable_sound: bool,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以测试通知".to_string());
  }
  mgr.test_reply_notification(&app, enable_popup, enable_sound).await
}

#[tauri::command]
async fn switch_direct_chat_topic(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  topic_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换对话话题".to_string());
  }
  mgr
    .switch_direct_chat_topic(&app, &provider_id, &uuid, &topic_id)
    .await
}

#[tauri::command]
async fn delete_direct_chat_topic(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  topic_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除历史话题".to_string());
  }
  mgr
    .delete_direct_chat_topic(&app, &provider_id, &uuid, &topic_id)
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn save_prompt_template(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: Option<String>,
  shortcut: String,
  title: String,
  content: String,
  tags: Option<Vec<String>>,
  persona_prompt: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存提示词模板".to_string());
  }
  mgr
    .save_prompt_template(
      &app,
      id.as_deref(),
      &shortcut,
      &title,
      &content,
      tags,
      persona_prompt,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn upsert_prompt_template(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: Option<String>,
  shortcut: String,
  title: String,
  content: String,
  tags: Option<Vec<String>>,
  persona_prompt: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存提示词模板".to_string());
  }
  mgr
    .save_prompt_template(
      &app,
      id.as_deref(),
      &shortcut,
      &title,
      &content,
      tags,
      persona_prompt,
    )
    .await
}

#[tauri::command]
async fn delete_prompt_template(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除提示词模板".to_string());
  }
  mgr.delete_prompt_template(&app, &id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn upsert_note(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: Option<String>,
  title: String,
  content: String,
  tags: Vec<String>,
  pinned: bool,
  source_label: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以保存笔记".to_string());
  }
  mgr
    .upsert_note(
      &app,
      id.as_deref(),
      &title,
      &content,
      tags,
      pinned,
      source_label.as_deref(),
    )
    .await
}

#[tauri::command]
async fn delete_note(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  note_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除笔记".to_string());
  }
  mgr.delete_note(&app, &note_id).await
}

#[tauri::command]
async fn set_ai_note_access(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换 AI 笔记本权限".to_string());
  }
  mgr.set_ai_note_access(&app, enabled).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn resolve_ai_note_action(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  scope: String,
  target_id: String,
  msg_id: String,
  action_id: String,
  approve: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以处理 AI 笔记请求".to_string());
  }
  mgr
    .resolve_ai_note_action(&app, &scope, &target_id, &msg_id, &action_id, approve)
    .await
}

#[tauri::command]
async fn undo_ai_note_action(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  scope: String,
  target_id: String,
  msg_id: String,
  action_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以撤销 AI 笔记操作".to_string());
  }
  mgr
    .undo_ai_note_action(&app, &scope, &target_id, &msg_id, &action_id)
    .await
}

#[tauri::command]
async fn export_note_markdown(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  note_id: String,
) -> Result<session_manager::ExportChatMarkdownResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出笔记".to_string());
  }
  mgr.export_note_markdown(&app, &note_id).await
}

#[tauri::command]
async fn add_custom_provider(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  name: String,
  short_name: Option<String>,
  entry_url: String,
  allowed_hosts: Option<Vec<String>>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以添加自定义站点".to_string());
  }
  mgr
    .add_custom_provider(
      &app,
      &name,
      short_name.as_deref(),
      &entry_url,
      allowed_hosts.unwrap_or_default(),
    )
    .await
}

#[tauri::command]
async fn delete_custom_provider(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除自定义站点".to_string());
  }
  mgr.delete_custom_provider(&app, &provider_id).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct BrowserBridgeUpdateResponse {
  snapshot: ManagerSnapshot,
  status: BrowserBridgeStatus,
}

#[tauri::command]
async fn get_browser_bridge_status(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<BrowserBridgeStatus, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看浏览器伴侣状态".to_string());
  }
  #[cfg(desktop)]
  {
    Ok(mgr.get_browser_bridge_status().await)
  }
  #[cfg(not(desktop))]
  {
    let _ = mgr;
    Ok(BrowserBridgeStatus {
      supported: false,
      enabled: false,
      running: false,
      port: storage::DEFAULT_BROWSER_BRIDGE_PORT,
      connected_clients: 0,
      last_error: None,
      extension_dir: None,
    })
  }
}

#[tauri::command]
async fn update_browser_bridge_config(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
  port: u16,
  max_agent_steps: u8,
  require_approval_for_sensitive: bool,
  regenerate_token: Option<bool>,
) -> Result<BrowserBridgeUpdateResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以配置浏览器伴侣".to_string());
  }
  #[cfg(desktop)]
  {
    let (snapshot, status) = mgr
      .update_browser_bridge_config(
        &app,
        enabled,
        port,
        max_agent_steps,
        require_approval_for_sensitive,
        regenerate_token.unwrap_or(false),
      )
      .await?;
    Ok(BrowserBridgeUpdateResponse { snapshot, status })
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, enabled, port, max_agent_steps, require_approval_for_sensitive, regenerate_token);
    Err("浏览器伴侣仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn open_browser_extension_dir(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<String, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以打开浏览器扩展目录".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.open_browser_extension_dir().await
  }
  #[cfg(not(desktop))]
  {
    let _ = mgr;
    Err("浏览器伴侣仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn launch_local_chrome_companion(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以启动本机 Chrome".to_string());
  }
  #[cfg(desktop)]
  {
    let (snap, status, message) = mgr.launch_local_chrome_companion(&app).await?;
    Ok(serde_json::json!({
      "snapshot": snap,
      "status": status,
      "message": message,
    }))
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr);
    Err("浏览器伴侣仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn set_builtin_browser_layout(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  visible: bool,
  x: f64,
  y: f64,
  width: f64,
  height: f64,
  url: Option<String>,
  direct_control: Option<bool>,
  auto_control: Option<bool>,
  preview_only: Option<bool>,
) -> Result<Option<builtin_browser::BuiltinBrowserState>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以控制内置浏览器布局".to_string());
  }
  #[cfg(desktop)]
  {
    mgr
      .set_builtin_browser_layout(
        &app, visible, x, y, width, height, url, direct_control, auto_control, preview_only.unwrap_or(false),
      )
      .await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, visible, x, y, width, height, url, direct_control, auto_control, preview_only);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_navigate(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  url: String,
) -> Result<builtin_browser::BuiltinBrowserState, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以跳转内置浏览器网址".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.builtin_browser_navigate(&app, url).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, url);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_control(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  action: String,
  tab_id: Option<String>,
  translation_id: Option<String>,
  page_url: Option<String>,
) -> Result<Option<&'static str>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以操作内置浏览器导航".to_string());
  }
  #[cfg(desktop)]
  {
    if matches!(action.as_str(), "translate_start" | "translate_next" | "translate_restore") {
      let (Some(tab), Some(id)) = (tab_id, translation_id) else {
        return Err("缺少翻译页面信息".into());
      };
      return mgr.translate_builtin_page(&app, &action, &tab, &id, page_url.as_deref()).await.map(Some);
    }
    mgr.builtin_browser_control(&app, action).await.map(|_| None)
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, action, tab_id, translation_id, page_url);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn set_muse_browser_share(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  request: builtin_browser::MuseShareRequest,
) -> Result<builtin_browser::BuiltinBrowserState, String> {
  if webview.label() != "manager" {
    return Err("仅本地管理页可以共享浏览器标签页".into());
  }
  #[cfg(desktop)]
  { mgr.set_muse_browser_share(&app, request).await }
  #[cfg(not(desktop))]
  { let _ = (app, mgr, request); Err("共享浏览器仅支持桌面端".into()) }
}

#[tauri::command]
async fn get_muse_browser_plugin_status(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<builtin_browser::MuseBrowserPluginStatus, String> {
  if webview.label() != "manager" {
    return Err("仅本地管理页可以读取插件状态".to_string());
  }
  #[cfg(desktop)]
  {
    Ok(mgr.get_muse_browser_plugin_status().await)
  }
  #[cfg(not(desktop))]
  {
    let _ = mgr;
    Err("内置浏览器插件仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn update_muse_browser_plugin_config(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config: storage::MuseBrowserPluginConfig,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅本地管理页可以修改插件设置".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.update_muse_browser_plugin_config(&app, config).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, config);
    Err("内置浏览器插件仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn reconnect_muse_browser_plugin(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  account_uuid: Option<String>,
) -> Result<builtin_browser::MuseBrowserPluginStatus, String> {
  if webview.label() != "manager" {
    return Err("仅本地管理页可以重连 Muse 插件".to_string());
  }
  #[cfg(desktop)]
  {
    Ok(mgr.reconnect_muse_browser_plugin(&app, account_uuid.as_deref()).await)
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, account_uuid);
    Err("内置浏览器插件仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_get_state(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<builtin_browser::BuiltinBrowserState, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以读取内置浏览器状态".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.builtin_browser_get_state(&app).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn run_builtin_browser_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  account_uuid: String,
  message: String,
  history: Vec<builtin_browser::BuiltinBrowserChatTurn>,
) -> Result<String, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以启动内置浏览器对话控制".to_string());
  }
  #[cfg(desktop)]
  {
    mgr
      .run_builtin_browser_chat(&app, provider_id, account_uuid, message, history)
      .await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, provider_id, account_uuid, message, history);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn stop_builtin_browser_task(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以停止内置浏览器任务".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.stop_builtin_browser_task().await
  }
  #[cfg(not(desktop))]
  {
    let _ = mgr;
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_set_paused(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  paused: bool,
) -> Result<bool, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以控制内置浏览器暂停状态".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.set_builtin_browser_paused(paused).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (mgr, paused);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_tabs_action(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  action: String,
  tab_id: Option<String>,
  url: Option<String>,
) -> Result<builtin_browser::BuiltinBrowserState, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以管理内置浏览器标签页".to_string());
  }
  #[cfg(desktop)]
  {
    mgr
      .builtin_browser_tabs_action(&app, action, tab_id, url)
      .await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, action, tab_id, url);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_set_proxy(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  proxy_mode: String,
) -> Result<session_manager::ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以设置内置浏览器代理".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.builtin_browser_set_proxy(&app, proxy_mode).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, proxy_mode);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_toggle_bookmark(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  title: Option<String>,
  url: Option<String>,
) -> Result<session_manager::ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以管理内置浏览器书签".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.builtin_browser_toggle_bookmark(&app, title, url).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, title, url);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_quick_action(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  action: String,
  group_id: Option<String>,
  selection_text: Option<String>,
) -> Result<session_manager::ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可执行内置浏览器快捷操作".to_string());
  }
  #[cfg(desktop)]
  {
    mgr
      .builtin_browser_quick_action(&app, action, group_id, selection_text)
      .await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, action, group_id, selection_text);
    Err("内置分屏浏览器仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn builtin_browser_add_monitor(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  title: Option<String>,
  url: Option<String>,
  every_mins: u32,
  notify_im: bool,
  monitor_condition: Option<String>,
) -> Result<session_manager::ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以添加网页巡检任务".to_string());
  }
  mgr
    .builtin_browser_add_monitor(&app, title, url, every_mins, notify_im, monitor_condition)
    .await
}

#[tauri::command]
async fn run_persistent_keep_alive_now(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以触发保活".to_string());
  }
  let report = mgr.run_persistent_keep_alive_now(&app).await?;
  serde_json::to_value(report).map_err(|e| format!("序列化保活结果失败: {e}"))
}

#[tauri::command]
async fn sync_account_cookies_from_chrome(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入 Chrome Cookie".to_string());
  }
  #[cfg(desktop)]
  {
    mgr.sync_account_cookies_from_chrome(&app, &provider_id, &uuid).await
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, provider_id, uuid);
    Err("Chrome 伴侣同步仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn update_failover_rules(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  low_quota_alert_threshold_pct: u8,
  auto_failover_enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以修改故障转移规则".to_string());
  }
  mgr
    .update_failover_rules(&app, low_quota_alert_threshold_pct, auto_failover_enabled)
    .await
}

#[tauri::command]
async fn upsert_scheduled_task(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  task: crate::storage::ScheduledTaskRecord,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以管理定时任务".to_string());
  }
  mgr.upsert_scheduled_task(&app, task).await
}

#[tauri::command]
async fn delete_scheduled_task(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  task_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除定时任务".to_string());
  }
  mgr.delete_scheduled_task(&app, &task_id).await
}

#[tauri::command]
async fn run_scheduled_task_now(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  task_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以运行定时任务".to_string());
  }
  mgr.run_scheduled_task_now(&app, &task_id).await
}

#[tauri::command]
async fn get_account_usage_metrics(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  days: Option<u32>,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看统计排行".to_string());
  }
  let summary = mgr.get_account_usage_metrics(days).await;
  serde_json::to_value(summary).map_err(|e| format!("序列化统计数据失败: {e}"))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ImChannelSaveResponse {
  snapshot: ManagerSnapshot,
  statuses: Vec<ImChannelRuntimeStatus>,
}

#[tauri::command]
async fn get_im_channel_statuses(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<Vec<ImChannelRuntimeStatus>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看消息通道状态".to_string());
  }
  #[cfg(desktop)]
  {
    Ok(mgr.get_im_channel_statuses().await)
  }
  #[cfg(not(desktop))]
  {
    let _ = mgr;
    Ok(Vec::new())
  }
}

#[tauri::command]
async fn save_im_channel(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  channel: ImChannelConfig,
) -> Result<ImChannelSaveResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存消息通道配置".to_string());
  }
  #[cfg(desktop)]
  {
    let (snapshot, statuses) = mgr.save_im_channel(&app, channel).await?;
    Ok(ImChannelSaveResponse { snapshot, statuses })
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, channel);
    Err("外部消息通道仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn delete_im_channel(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  channel_id: String,
) -> Result<ImChannelSaveResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除消息通道".to_string());
  }
  #[cfg(desktop)]
  {
    let (snapshot, statuses) = mgr.delete_im_channel(&app, channel_id).await?;
    Ok(ImChannelSaveResponse { snapshot, statuses })
  }
  #[cfg(not(desktop))]
  {
    let _ = (app, mgr, channel_id);
    Err("外部消息通道仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn start_wechat_ilink_qr_login(
  webview: tauri::Webview,
  base_url: Option<String>,
) -> Result<ImWechatQrStartResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发起微信扫码绑定".to_string());
  }
  #[cfg(desktop)]
  {
    crate::im_channel::start_wechat_qr_login(
      base_url
        .as_deref()
        .unwrap_or(storage::DEFAULT_WECHAT_ILINK_BASE_URL),
    )
    .await
  }
  #[cfg(not(desktop))]
  {
    let _ = base_url;
    Err("微信 iLink 通道仅支持桌面端".to_string())
  }
}

#[tauri::command]
async fn poll_wechat_ilink_qr_login(
  webview: tauri::Webview,
  base_url: Option<String>,
  qrcode: String,
) -> Result<ImWechatQrPollResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以轮询微信扫码状态".to_string());
  }
  #[cfg(desktop)]
  {
    crate::im_channel::poll_wechat_qr_login(
      base_url
        .as_deref()
        .unwrap_or(storage::DEFAULT_WECHAT_ILINK_BASE_URL),
      &qrcode,
    )
    .await
  }
  #[cfg(not(desktop))]
  {
    let _ = (base_url, qrcode);
    Err("微信 iLink 通道仅支持桌面端".to_string())
  }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn update_cloud_sync_config(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config: CloudSyncRequestConfig,
  sync_passphrase: String,
  auto_sync_enabled: bool,
  auto_pull_on_startup: bool,
  auto_push_on_auth: bool,
  auto_pull_on_resume: bool,
  auto_push_interval_mins: u16,
  auto_include_proxy: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以配置云端自动同步".to_string());
  }
  mgr
    .update_cloud_sync_config(
      &app,
      config,
      &sync_passphrase,
      auto_sync_enabled,
      auto_pull_on_startup,
      auto_push_on_auth,
      auto_pull_on_resume,
      auto_push_interval_mins,
      auto_include_proxy,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn export_cloud_sync_config_qr(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config: CloudSyncRequestConfig,
  sync_passphrase: String,
  auto_sync_enabled: bool,
  auto_pull_on_startup: bool,
  auto_push_on_auth: bool,
  auto_pull_on_resume: bool,
  auto_push_interval_mins: u16,
  auto_include_proxy: bool,
) -> Result<CloudSyncConfigQrResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以生成云同步配置码".to_string());
  }
  mgr
    .export_cloud_sync_config_qr(
      config,
      sync_passphrase,
      auto_sync_enabled,
      auto_pull_on_startup,
      auto_push_on_auth,
      auto_pull_on_resume,
      auto_push_interval_mins,
      auto_include_proxy,
    )
    .await
}

#[tauri::command]
async fn import_cloud_sync_config_uri(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config_uri: String,
  sync_passphrase: String,
  pull_now: Option<bool>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入云同步配置码".to_string());
  }
  mgr
    .import_cloud_sync_config_uri(
      &app,
      config_uri,
      sync_passphrase,
      pull_now.unwrap_or(true),
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn update_webdav_auto_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  url: String,
  username: String,
  password: String,
  filename: Option<String>,
  sync_passphrase: String,
  auto_sync_enabled: bool,
  auto_pull_on_startup: bool,
  auto_push_interval_mins: u16,
  auto_include_proxy: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以配置 WebDAV 自动同步".to_string());
  }
  mgr
    .update_webdav_auto_sync(
      &app,
      &url,
      &username,
      &password,
      filename.as_deref(),
      &sync_passphrase,
      auto_sync_enabled,
      auto_pull_on_startup,
      auto_push_interval_mins,
      auto_include_proxy,
    )
    .await
}

#[tauri::command]
async fn export_sync_bundle(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  passphrase: String,
  include_proxy: Option<bool>,
  account_keys: Option<Vec<String>>,
) -> Result<ExportSyncBundleResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出同步备份".to_string());
  }
  mgr
    .export_sync_bundle(
      &app,
      passphrase,
      include_proxy.unwrap_or(false),
      account_keys,
    )
    .await
}

#[tauri::command]
async fn import_sync_bundle(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  bundle_json: String,
  passphrase: String,
  include_proxy: Option<bool>,
) -> Result<ImportSyncBundleResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入同步备份".to_string());
  }
  mgr
    .import_sync_bundle(&app, bundle_json, passphrase, include_proxy.unwrap_or(false))
    .await
}

#[tauri::command]
async fn start_lan_sync_share(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  passphrase: Option<String>,
  include_proxy: Option<bool>,
  account_keys: Option<Vec<String>>,
) -> Result<LanSyncShareInfo, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以开启局域网同步".to_string());
  }
  mgr
    .start_lan_sync_share(
      &app,
      passphrase,
      include_proxy.unwrap_or(false),
      account_keys,
    )
    .await
}

#[tauri::command]
async fn start_relay_sync_share(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  relay_url: Option<String>,
  include_proxy: Option<bool>,
  account_keys: Option<Vec<String>>,
) -> Result<LanSyncShareInfo, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以开启加密中转同步".to_string());
  }
  mgr
    .start_relay_sync_share(
      &app,
      relay_url,
      include_proxy.unwrap_or(false),
      account_keys,
    )
    .await
}

#[tauri::command]
async fn stop_lan_sync_share(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以停止同步共享".to_string());
  }
  mgr.stop_lan_sync_share(&app).await
}

#[tauri::command]
async fn pull_lan_sync_share(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  address: String,
  passphrase: String,
  include_proxy: Option<bool>,
) -> Result<ImportSyncBundleResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以拉取局域网同步".to_string());
  }
  mgr
    .pull_lan_sync_share(&app, address, passphrase, include_proxy.unwrap_or(false))
    .await
}

#[tauri::command]
async fn scan_sync_qr_code(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<ScanQrResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以调用扫码同步".to_string());
  }
  mgr.scan_sync_qr_code(&app).await
}

#[tauri::command]
async fn test_cloud_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config: CloudSyncRequestConfig,
) -> Result<CloudSyncTestResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以测试云端同步".to_string());
  }
  mgr.test_cloud_sync(&app, config).await
}

#[tauri::command]
async fn push_cloud_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config: CloudSyncRequestConfig,
  passphrase: String,
  include_proxy: Option<bool>,
  account_keys: Option<Vec<String>>,
) -> Result<CloudSyncPushResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以上传云端同步".to_string());
  }
  mgr
    .push_cloud_sync(
      &app,
      config,
      passphrase,
      include_proxy.unwrap_or(false),
      account_keys,
    )
    .await
}

#[tauri::command]
async fn pull_cloud_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  config: CloudSyncRequestConfig,
  passphrase: String,
  include_proxy: Option<bool>,
) -> Result<ImportSyncBundleResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以拉取云端同步".to_string());
  }
  mgr
    .pull_cloud_sync(&app, config, passphrase, include_proxy.unwrap_or(false))
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn self_hosted_sync_auth(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  url: String,
  username: String,
  password: String,
  invite_code: Option<String>,
  sync_passphrase: String,
  is_register: bool,
  sync_realtime_enabled: Option<bool>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以登录自建同步服务".to_string());
  }
  mgr
    .self_hosted_sync_auth(
      &app,
      url,
      username,
      password,
      invite_code,
      sync_passphrase,
      is_register,
      sync_realtime_enabled.unwrap_or(true),
    )
    .await
}

#[tauri::command]
async fn self_hosted_sync_list_devices(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<Vec<self_hosted_sync::SelfHostedDeviceInfo>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看已登录设备".to_string());
  }
  mgr.self_hosted_sync_list_devices(&app).await
}

#[tauri::command]
async fn self_hosted_sync_revoke_device(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  device_id: String,
) -> Result<Vec<self_hosted_sync::SelfHostedDeviceInfo>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以踢出同步设备".to_string());
  }
  mgr.self_hosted_sync_revoke_device(&app, &device_id).await
}

#[tauri::command]
async fn self_hosted_sync_logout(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以退出自建同步登录".to_string());
  }
  mgr.self_hosted_sync_logout(&app).await
}

#[tauri::command]
async fn self_hosted_sync_pull_events_now(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以拉取实时消息".to_string());
  }
  mgr.self_hosted_sync_pull_events_now(&app).await
}

#[tauri::command]
async fn test_webdav_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  url: String,
  username: String,
  password: String,
  filename: Option<String>,
) -> Result<WebDavTestResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以测试 WebDAV 同步".to_string());
  }
  mgr
    .test_webdav_sync(&app, url, username, password, filename)
    .await
}

#[tauri::command]
async fn push_webdav_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  url: String,
  username: String,
  password: String,
  filename: Option<String>,
  passphrase: String,
  include_proxy: Option<bool>,
  account_keys: Option<Vec<String>>,
) -> Result<WebDavPushResult, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以上传 WebDAV 同步".to_string());
  }
  mgr
    .push_webdav_sync(
      &app,
      url,
      username,
      password,
      filename,
      passphrase,
      include_proxy.unwrap_or(false),
      account_keys,
    )
    .await
}

#[tauri::command]
async fn pull_webdav_sync(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  url: String,
  username: String,
  password: String,
  filename: Option<String>,
  passphrase: String,
  include_proxy: Option<bool>,
) -> Result<ImportSyncBundleResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以拉取 WebDAV 同步".to_string());
  }
  mgr
    .pull_webdav_sync(
      &app,
      url,
      username,
      password,
      filename,
      passphrase,
      include_proxy.unwrap_or(false),
    )
    .await
}

#[tauri::command]
async fn select_group_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换群聊".to_string());
  }
  mgr.select_group_chat(&app, group_id).await
}

#[tauri::command]
async fn create_group_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  name: String,
  members: Vec<AccountKey>,
  mcp_server_ids: Option<Vec<String>>,
  mcp_allowed_tools: Option<Vec<String>>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以创建群聊".to_string());
  }
  mgr
    .create_group_chat(&app, name, members, mcp_server_ids, mcp_allowed_tools)
    .await
}

#[tauri::command]
async fn update_group_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  name: String,
  members: Vec<AccountKey>,
  mcp_server_ids: Option<Vec<String>>,
  mcp_allowed_tools: Option<Vec<String>>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以编辑群聊".to_string());
  }
  mgr
    .update_group_chat(
      &app,
      group_id,
      name,
      members,
      mcp_server_ids,
      mcp_allowed_tools,
    )
    .await
}

#[tauri::command]
async fn delete_group_chat(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除群聊".to_string());
  }
  mgr.delete_group_chat(&app, group_id).await
}

#[tauri::command]
async fn send_group_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  content: String,
  target_members: Option<Vec<AccountKey>>,
  auto_channels: Option<Vec<String>>,
  attachments: Option<Vec<crate::protocol_client::DirectUploadAttachment>>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以发送群聊消息".to_string());
  }
  mgr
    .send_group_message(&app, group_id, content, target_members, auto_channels, attachments)
    .await
}

#[tauri::command]
async fn retry_group_message(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  msg_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以重试群聊消息".to_string());
  }
  mgr.retry_group_message(&app, group_id, msg_id).await
}

#[tauri::command]
async fn resolve_group_approval(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  msg_id: String,
  decision: String,
  input_text: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以处理群聊授权".to_string());
  }
  mgr
    .resolve_group_approval(&app, group_id, msg_id, decision, input_text)
    .await
}

#[tauri::command]
async fn load_cached_media(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  cache_file: String,
) -> Result<CachedMediaPayload, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以读取媒体缓存".to_string());
  }
  mgr.load_cached_media(&app, cache_file).await
}

#[tauri::command]
async fn save_cached_media_to_album(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  cache_file: String,
) -> Result<bool, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存到相册".into());
  }
  #[cfg(mobile)]
  {
    mgr.save_cached_media_to_album(&app, &cache_file).await
  }
  #[cfg(not(mobile))]
  {
    let _ = (app, mgr, cache_file);
    Err("仅手机端支持保存到相册".into())
  }
}

#[tauri::command]
async fn save_cached_media_to_downloads(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  cache_file: String,
  suggested_name: Option<String>,
) -> Result<String, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存附件".to_string());
  }
  mgr
    .save_cached_media_to_downloads(&app, cache_file, suggested_name)
    .await
}

#[tauri::command]
async fn sync_group_message_reply(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  msg_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以同步群聊回复".to_string());
  }
  mgr.sync_group_message_reply(&app, group_id, msg_id).await
}

#[tauri::command]
async fn clear_group_messages(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以清空群聊记录".to_string());
  }
  mgr.clear_group_messages(group_id).await
}

#[tauri::command]
async fn start_group_new_topic(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  keep_shared_context: bool,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以开启新话题".to_string());
  }
  mgr.start_group_new_topic(group_id, keep_shared_context).await
}

#[tauri::command]
async fn update_group_knowledge(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  shared_context: String,
  shared_skills: Vec<GroupSharedSkill>,
  member_roles: Vec<GroupMemberRole>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存群聊知识配置".to_string());
  }
  let snap = mgr
    .update_group_knowledge(group_id.clone(), shared_context, shared_skills, member_roles)
    .await?;
  mgr.enqueue_group_upsert_by_id(&app, &group_id).await;
  Ok(snap)
}

#[tauri::command]
async fn append_group_shared_context(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  snippet: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以沉淀群聊上下文".to_string());
  }
  let snap = mgr
    .append_group_shared_context(group_id.clone(), snippet)
    .await?;
  mgr.enqueue_group_upsert_by_id(&app, &group_id).await;
  Ok(snap)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn upsert_external_agent(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: Option<String>,
  kind: ExternalAgentKind,
  name: String,
  base_url: String,
  api_key: String,
  model: String,
  command: String,
  args: Vec<String>,
  workdir: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以管理 API / CLI 成员".to_string());
  }
  mgr
    .upsert_external_agent(id, kind, name, base_url, api_key, model, command, args, workdir)
    .await
}

#[tauri::command]
async fn delete_external_agent(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除 API / CLI 成员".to_string());
  }
  mgr.delete_external_agent(id).await
}

#[tauri::command]
async fn update_group_workflow(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  workflow_mode: GroupWorkflowMode,
  max_relay_hops: u8,
  commander: Option<AccountKey>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以修改协作模式".to_string());
  }
  let snap = mgr
    .update_group_workflow(group_id.clone(), workflow_mode, max_relay_hops, commander)
    .await?;
  mgr.enqueue_group_upsert_by_id(&app, &group_id).await;
  Ok(snap)
}

#[tauri::command]
async fn reset_group_thread_binding(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  group_id: String,
  member: AccountKey,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以重置成员绑定会话".to_string());
  }
  mgr.reset_group_thread_binding(group_id, member).await
}

#[tauri::command]
async fn get_site_adapters(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<SiteAdaptersSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看站点适配规则".to_string());
  }
  Ok(mgr.get_site_adapters().await)
}

#[tauri::command]
async fn save_site_adapter_overrides(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  raw_json: String,
) -> Result<SiteAdaptersSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以保存站点适配规则".to_string());
  }
  mgr.save_site_adapter_overrides(raw_json).await
}

#[tauri::command]
async fn reset_site_adapter_overrides(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<SiteAdaptersSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以重置站点适配规则".to_string());
  }
  mgr.reset_site_adapter_overrides().await
}

#[tauri::command]
async fn check_for_updates(app: AppHandle) -> Result<UpdateCheckResult, String> {
  updater::check_for_updates(&app).await
}

#[tauri::command]
async fn download_and_install_update(
  app: AppHandle,
  request: InstallUpdateRequest,
) -> Result<InstallUpdateOutcome, String> {
  updater::download_and_install_update(&app, request).await
}

#[tauri::command]
async fn open_external_url(app: AppHandle, url: String) -> Result<(), String> {
  updater::open_external_url(&app, &url).await
}

#[tauri::command]
async fn window_control(
  app: AppHandle,
  webview: tauri::Webview,
  action: String,
) -> Result<(), String> {
  let label = webview.label();
  if !matches!(label, "manager" | "quick-ask" | "floating-ball") {
    return Err("仅受信任的应用窗口可以执行窗口控制".to_string());
  }
  #[cfg(desktop)]
  {
    if action == "show" {
      platform::restore_and_focus_main_window(&app);
      return Ok(());
    }
    if label != "manager" {
      if let Some(sub_win) = app.get_webview_window(label) {
        match action.as_str() {
          "start_dragging" => {
            sub_win
              .start_dragging()
              .map_err(|e| format!("窗口拖拽失败: {e}"))?;
          }
          "close" => {
            sub_win
              .close()
              .map_err(|e| format!("关闭窗口失败: {e}"))?;
          }
          "hide" => {
            sub_win
              .hide()
              .map_err(|e| format!("隐藏窗口失败: {e}"))?;
          }
          _ => {}
        }
      }
      return Ok(());
    }
    let Some(win) = app.get_window("main") else {
      return Ok(());
    };
    match action.as_str() {
      "start_dragging" => {
        win.start_dragging().map_err(|e| format!("窗口拖拽失败: {e}"))?;
      }
      "minimize" => {
        win.minimize().map_err(|e| format!("最小化失败: {e}"))?;
      }
      "toggle_maximize" => {
        let max = win.is_maximized().unwrap_or(false);
        if max {
          win.unmaximize().map_err(|e| format!("还原窗口失败: {e}"))?;
        } else {
          win.maximize().map_err(|e| format!("最大化失败: {e}"))?;
        }
      }
      "close" => {
        win.close().map_err(|e| format!("关闭窗口失败: {e}"))?;
      }
      _ => {}
    }
  }
  #[cfg(not(desktop))]
  let _ = (app, action);
  Ok(())
}

#[tauri::command]
async fn save_mcp_client_server(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  server: McpClientServerRecord,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以管理 MCP 服务器".to_string());
  }
  mgr.save_mcp_client_server(&app, server).await
}

#[tauri::command]
async fn delete_mcp_client_server(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  server_id: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以删除 MCP 服务器".to_string());
  }
  mgr.delete_mcp_client_server(&app, &server_id).await
}

#[tauri::command]
async fn import_mcp_client_servers(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  raw_json: String,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导入 MCP 服务器配置".to_string());
  }
  mgr.import_mcp_client_servers(&app, &raw_json).await
}

#[tauri::command]
async fn test_mcp_client_server(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  server_id: String,
) -> Result<Vec<McpToolInfo>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以测试 MCP 服务器".to_string());
  }
  mgr.test_mcp_client_server(&server_id).await
}

#[tauri::command]
async fn list_mcp_pending_approvals(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<Vec<McpToolApprovalItem>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看 MCP 审批列表".to_string());
  }
  Ok(mgr.list_mcp_pending_approvals())
}

#[tauri::command]
async fn resolve_mcp_tool_approval(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  approval_id: String,
  approve: bool,
) -> Result<Vec<McpToolApprovalItem>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以审批 MCP 工具调用".to_string());
  }
  mgr.resolve_mcp_tool_approval(&app, &approval_id, approve)
}

#[tauri::command]
async fn route_account_by_tag(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  tag: String,
  provider_id: Option<String>,
) -> Result<Option<AccountKey>, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以按标签路由账号".to_string());
  }
  Ok(mgr.route_account_by_tag(&tag, provider_id.as_deref()).await)
}

#[tauri::command]
async fn clip_active_webview_to_note(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: Option<String>,
  uuid: Option<String>,
  title: Option<String>,
) -> Result<ManagerSnapshot, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以执行网页一键剪藏".to_string());
  }
  mgr
    .clip_active_webview_to_note(
      &app,
      provider_id.as_deref(),
      uuid.as_deref(),
      title.as_deref(),
    )
    .await
}

#[tauri::command]
async fn export_note_bundle(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  note_id: String,
  format: String,
) -> Result<NoteExportResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出笔记".to_string());
  }
  mgr.export_note_bundle(&note_id, &format).await
}

#[tauri::command]
async fn set_main_window_always_on_top(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
) -> Result<bool, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以切换窗口置顶".to_string());
  }
  mgr.set_main_window_always_on_top(&app, enabled).await
}

#[tauri::command]
async fn open_quick_ask_window(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  initial_prompt: Option<String>,
  auto_read_clipboard: Option<bool>,
) -> Result<(), String> {
  if !matches!(webview.label(), "manager" | "quick-ask" | "floating-ball") {
    return Err("仅受信任的应用窗口可以呼出全局快问".to_string());
  }
  mgr
    .open_quick_ask_window(&app, initial_prompt, auto_read_clipboard.unwrap_or(false))
    .await
}

#[tauri::command]
async fn set_floating_ball_enabled(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  enabled: bool,
) -> Result<ManagerSnapshot, String> {
  if !matches!(webview.label(), "manager" | "quick-ask" | "floating-ball") {
    return Err("仅受信任的应用窗口可以切换悬浮球状态".to_string());
  }
  mgr.set_floating_ball_enabled(&app, enabled).await
}

#[tauri::command]
async fn read_local_clipboard_text(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<String, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以读取本机剪贴板".to_string());
  }
  Ok(mgr.read_local_clipboard_text().await)
}

#[tauri::command]
async fn get_muse_approval_state(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<MuseApprovalStateResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看 Muse 审批状态".to_string());
  }
  Ok(mgr.get_muse_approval_state())
}

#[tauri::command]
async fn set_muse_approval_mode(
  app: AppHandle,
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  mode: String,
) -> Result<MuseApprovalStateResponse, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以切换 Muse 审批模式".to_string());
  }
  mgr.set_muse_approval_mode(&app, &mode).await
}

#[tauri::command]
async fn pause_muse_takeover(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  account_uuid: String,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以暂停接管 Muse 浏览器".to_string());
  }
  Ok(mgr.pause_muse_takeover(&account_uuid))
}

#[tauri::command]
async fn resume_muse_takeover(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  account_uuid: String,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以交还 Muse 浏览器控制权".to_string());
  }
  Ok(mgr.resume_muse_takeover(&account_uuid))
}

#[tauri::command]
async fn get_muse_takeover_state(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  account_uuid: String,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看 Muse 接管状态".to_string());
  }
  Ok(mgr.get_muse_takeover_state(&account_uuid))
}

#[tauri::command]
async fn discover_chrome_binaries(
  webview: tauri::Webview,
) -> Result<Vec<chrome_cdp::ChromeBinaryInfo>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以扫描本机浏览器".to_string());
  }
  tokio::task::spawn_blocking(chrome_cdp::discover_chrome_binaries)
    .await
    .map_err(|e| format!("扫描本机 Chrome 失败: {e}"))
}

#[tauri::command]
async fn list_account_chrome_profiles(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<Vec<chrome_cdp::AccountChromeProfileSummary>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看独立 Chrome 配置".to_string());
  }
  Ok(mgr.list_account_chrome_profiles().await)
}

#[tauri::command]
async fn open_account_chrome_profile(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  provider_id: String,
  uuid: String,
  start_url: Option<String>,
) -> Result<serde_json::Value, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以启动独立真 Chrome".to_string());
  }
  mgr
    .open_account_chrome_profile(&provider_id, &uuid, start_url.as_deref())
    .await
}

#[tauri::command]
async fn sync_muse_extension_to_profile(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  source_uuid: String,
  target_uuid: String,
) -> Result<chrome_cdp::InstalledExtensionInfo, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以同步官方 Muse 扩展".to_string());
  }
  mgr
    .sync_muse_extension_to_profile(&source_uuid, &target_uuid)
    .await
}

#[tauri::command]
async fn get_chrome_cdp_traces(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<Vec<chrome_cdp::ChromeActionTraceEntry>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以查看 Chrome 动作轨迹".to_string());
  }
  Ok(mgr.get_chrome_cdp_traces())
}

#[tauri::command]
async fn search_local_kb(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
  query: String,
  top_k: Option<usize>,
  max_chars: Option<usize>,
) -> Result<String, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以检索本地知识库".to_string());
  }
  Ok(mgr.search_local_kb(&query, top_k, max_chars).await)
}

#[tauri::command]
async fn scan_muse_workspace(
  webview: tauri::Webview,
  root_dir: String,
) -> Result<Vec<muse_superpowers::WorkspaceFileSummary>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以扫描本地工作区".to_string());
  }
  let root = std::path::PathBuf::from(root_dir.trim());
  tokio::task::spawn_blocking(move || {
    muse_superpowers::scan_workspace_dir_summary(
      &root,
      muse_superpowers::DEFAULT_WORKSPACE_MAX_FILES,
      muse_superpowers::DEFAULT_WORKSPACE_MAX_CHARS,
    )
    .map(|summary| summary.files)
  })
  .await
  .map_err(|e| format!("扫描工作区任务异常: {e}"))?
}

#[tauri::command]
async fn extract_muse_artifacts(
  webview: tauri::Webview,
  markdown: String,
) -> Result<Vec<muse_superpowers::ExtractedArtifactFile>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以提取对话产物".to_string());
  }
  Ok(muse_superpowers::extract_artifacts_from_markdown(&markdown))
}

#[tauri::command]
async fn preview_muse_artifact_write(
  webview: tauri::Webview,
  root_dir: String,
  rel_path: String,
  content: String,
) -> Result<muse_superpowers::FileWriteDiffPreview, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以预览工作区写入差异".to_string());
  }
  let root = std::path::PathBuf::from(root_dir.trim());
  tokio::task::spawn_blocking(move || {
    muse_superpowers::preview_artifact_write(&root, &rel_path, &content)
  })
  .await
  .map_err(|e| format!("生成写入预览任务异常: {e}"))?
}

#[tauri::command]
async fn apply_muse_artifact_write(
  webview: tauri::Webview,
  root_dir: String,
  rel_path: String,
  content: String,
) -> Result<(), String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以写入工作区文件".to_string());
  }
  let root = std::path::PathBuf::from(root_dir.trim());
  tokio::task::spawn_blocking(move || {
    muse_superpowers::apply_artifact_write(&root, &rel_path, &content).map(|_| ())
  })
  .await
  .map_err(|e| format!("写入工作区文件任务异常: {e}"))?
}

#[tauri::command]
async fn build_muse_handoff_pack(
  webview: tauri::Webview,
  goal: String,
  recent_messages: Vec<String>,
  active_url: Option<String>,
  artifacts: Vec<String>,
) -> Result<muse_superpowers::MuseHandoffPack, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以生成任务交接包".to_string());
  }
  Ok(muse_superpowers::build_muse_handoff_pack(
    &goal,
    &recent_messages,
    active_url.as_deref(),
    &artifacts,
  ))
}

#[tauri::command]
async fn capture_region_screenshot(
  webview: tauri::Webview,
) -> Result<Option<String>, String> {
  if !matches!(webview.label(), "manager" | "quick-ask") {
    return Err("仅账号管理页或全局快问可以触发框选截图".to_string());
  }
  tokio::task::spawn_blocking(desktop_capture::capture_region_screenshot_base64)
    .await
    .map_err(|e| format!("框选截图任务异常: {e}"))?
}

#[tauri::command]
async fn collect_muse_gallery(
  mgr: State<'_, Arc<SessionManager>>,
  webview: tauri::Webview,
) -> Result<Vec<muse_superpowers::MuseGalleryItem>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以加载 Muse 灵感画廊".to_string());
  }
  Ok(mgr.collect_muse_gallery().await)
}

#[tauri::command]
async fn parse_batch_tasks(
  webview: tauri::Webview,
  raw: String,
) -> Result<Vec<batch_queue::BatchTaskItem>, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以解析批量任务".to_string());
  }
  batch_queue::parse_batch_input(&raw, batch_queue::BatchInputFormat::Auto, 2)
}

#[tauri::command]
async fn export_batch_results(
  webview: tauri::Webview,
  items: Vec<batch_queue::BatchTaskItem>,
  format: String,
) -> Result<String, String> {
  if webview.label() != "manager" {
    return Err("仅账号管理页可以导出批量任务结果".to_string());
  }
  match format.trim().to_ascii_lowercase().as_str() {
    "md" | "markdown" => Ok(batch_queue::export_results_markdown(&items)),
    "csv" | "" => Ok(batch_queue::export_results_csv(&items, true)),
    other => Err(format!("不支持的导出格式：{other}（支持 csv / md）")),
  }
}

#[cfg(desktop)]
fn resolve_default_app_data_dir() -> Option<std::path::PathBuf> {
  #[cfg(target_os = "macos")]
  {
    return std::env::var_os("HOME").map(|home| {
      std::path::PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("com.yangxule1707.accountmanager")
    });
  }
  #[cfg(windows)]
  {
    return std::env::var_os("APPDATA")
      .map(|appdata| std::path::PathBuf::from(appdata).join("com.yangxule1707.accountmanager"));
  }
  #[cfg(all(not(target_os = "macos"), not(windows)))]
  {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
      return Some(std::path::PathBuf::from(xdg).join("com.yangxule1707.accountmanager"));
    }
    std::env::var_os("HOME").map(|home| {
      std::path::PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("com.yangxule1707.accountmanager")
    })
  }
}

#[cfg(desktop)]
fn try_forward_cue_callback_from_cli() -> bool {
  use std::io::Write;

  let mut args = std::env::args().skip(1);
  let mut callback_url: Option<String> = None;
  while let Some(arg) = args.next() {
    if arg == "--cue-callback" {
      callback_url = args.next();
      break;
    }
  }
  let Some(raw_url) = callback_url else {
    return false;
  };
  let Some(app_data_dir) = resolve_default_app_data_dir() else {
    return true;
  };
  let Ok(port_raw) = std::fs::read_to_string(app_data_dir.join("cue-callback-port")) else {
    return true;
  };
  let Ok(port) = port_raw.trim().parse::<u16>() else {
    return true;
  };
  let query = url::form_urlencoded::Serializer::new(String::new())
    .append_pair("url", &raw_url)
    .finish();
  if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) {
    let req = format!(
      "GET /cue-callback?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(req.as_bytes());
    let _ = stream.flush();
  }
  true
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  #[cfg(any(target_os = "macos", windows))]
  if session_manager::local_controls::try_mcp_stdio() {
    return;
  }
  #[cfg(desktop)]
  if try_forward_cue_callback_from_cli() {
    return;
  }

  let builder = tauri::Builder::default()
    .plugin(tauri_plugin_notification::init());

  #[cfg(desktop)]
  let builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());

  #[cfg(mobile)]
  let builder = builder.plugin(platform::mobile::init());

  builder
    .setup(|app| {
      let app_data_dir = app.path().app_data_dir()?;
      #[cfg(desktop)]
      {
        let wake_handle = app.handle().clone();
        match try_acquire_single_instance(&app_data_dir, move || {
          show_and_focus_main_window(&wake_handle);
        }) {
          Some(guard) => {
            app.manage(guard);
          }
          None => {
            std::process::exit(0);
          }
        }
      }
      runtime_log::init(&app_data_dir);
      {
        let previous_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
          runtime_log::append(&format!("[panic] {info}"));
          #[cfg(desktop)]
          muse_native_bridge::try_flush_native_trace();
          previous_hook(info);
        }));
      }
      crate::applog!(
        "[startup] AgentMe {} ({}) 启动",
        app.package_info().version,
        platform::current_platform_name()
      );
      let session_mgr = Arc::new(SessionManager::new(app_data_dir));
      app.manage(Arc::clone(&session_mgr));

      #[cfg(desktop)]
      {
        use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let (tray_menu, init_sig) = build_tray_menu(app.handle(), None, false)
          .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        let tray_icon = match app.default_window_icon().cloned() {
          Some(icon) => icon,
          None => tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?,
        };
        let _tray = TrayIconBuilder::with_id("main-tray")
          .icon(tray_icon)
          .menu(&tray_menu)
          .tooltip("AgentMe · AI 助手多账号工作台")
          .show_menu_on_left_click(false)
          .on_menu_event(|app_handle, event| {
            let id = event.id().as_ref();
            if id.starts_with("tray_") {
              handle_menu_action(app_handle, id);
            }
          })
          .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
              button: MouseButton::Left,
              button_state: MouseButtonState::Up,
              ..
            } = event
            {
              SessionManager::toggle_main_window(tray.app_handle());
            }
          })
          .build(app)?;
        app.manage(TrayMenuState {
          english: AtomicBool::new(false),
          last_signature: std::sync::Mutex::new(init_sig),
        });

        #[cfg(target_os = "macos")]
        {
          use tauri::menu::{Menu, MenuItem, Submenu};
          let app_menu = Menu::default(app.handle())?;
          let cmd_palette_item = MenuItem::with_id(
            app,
            "menu_cmd_palette",
            "打开命令面板",
            true,
            Some("CmdOrCtrl+K"),
          )?;
          let refresh_item = MenuItem::with_id(
            app,
            "menu_refresh_quotas",
            "一键刷新全部额度",
            true,
            Some("CmdOrCtrl+Shift+R"),
          )?;
          let toggle_bb_item = MenuItem::with_id(
            app,
            "menu_toggle_builtin_browser",
            "开关内置浏览器",
            true,
            Some("CmdOrCtrl+\\"),
          )?;
          let quick_sub = Submenu::with_items(
            app,
            "快捷导航",
            true,
            &[&cmd_palette_item, &refresh_item, &toggle_bb_item],
          )?;
          app_menu.append(&quick_sub)?;
          app.set_menu(app_menu)?;
          app.on_menu_event(|app_handle, event| {
            let id = event.id().as_ref();
            if id.starts_with("menu_") {
              handle_menu_action(app_handle, id);
            }
          });
        }

        let main_window_builder = tauri::window::WindowBuilder::new(app, "main")
          .title(APP_TITLE)
          .inner_size(1240.0, 800.0)
          .min_inner_size(760.0, 520.0);
        #[cfg(target_os = "macos")]
        let main_window_builder = main_window_builder
          .title_bar_style(tauri::TitleBarStyle::Overlay)
          .hidden_title(true);
        #[cfg(windows)]
        let main_window_builder = main_window_builder.decorations(false);
        let main_window = main_window_builder.build()?;

        if let Some(saved_bounds) = session_mgr.saved_main_window_bounds() {
          let monitors: Vec<(i32, i32, u32, u32)> = main_window
            .available_monitors()
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
              let wa = m.work_area();
              (wa.position.x, wa.position.y, wa.size.width, wa.size.height)
            })
            .collect();
          if let Some((x, y, w, h)) = clamp_window_bounds_to_monitors(&saved_bounds, &monitors) {
            let _ = main_window.set_size(tauri::PhysicalSize::new(w, h));
            let _ = main_window.set_position(tauri::PhysicalPosition::new(x, y));
            if saved_bounds.maximized {
              let _ = main_window.maximize();
            }
          } else {
            let _ = main_window.center();
            if saved_bounds.maximized {
              let _ = main_window.maximize();
            }
          }
        }

        let manager_builder =
          tauri::webview::WebviewBuilder::new("manager", tauri::WebviewUrl::App("index.html".into()))
            .disable_drag_drop_handler()
            .on_navigation(|url| {
              url.scheme() == "tauri"
                || url.domain() == Some("tauri.localhost")
                || (cfg!(dev) && url.host_str() == Some("localhost"))
            });
        #[cfg(windows)]
        let manager_builder =
          manager_builder.additional_browser_args(platform::WINDOWS_WEBVIEW2_PERF_ARGS);

        let manager_init_size = main_window
          .inner_size()
          .ok()
          .filter(|sz| sz.width > 0 && sz.height > 0)
          .map(tauri::Size::Physical)
          .unwrap_or_else(|| tauri::Size::Logical(tauri::LogicalSize::new(1240.0, 800.0)));
        let _manager_wv = main_window.add_child(
          manager_builder,
          tauri::LogicalPosition::new(0.0, 0.0),
          manager_init_size,
        )?;
        let initial_zoom = session_mgr.ui_zoom_factor();
        #[cfg(windows)]
        platform::lock_windows_manager_webview_zoom(&_manager_wv, initial_zoom);
        #[cfg(not(windows))]
        let _ = _manager_wv.set_zoom(initial_zoom);

        let app_for_resize = app.handle().clone();
        let mgr_for_resize = Arc::clone(&session_mgr);
        let resize_layout_queued = Arc::new(AtomicBool::new(false));
        let bounds_record_queued = Arc::new(AtomicBool::new(false));
        main_window.on_window_event(move |event| match event {
          tauri::WindowEvent::Resized(size) => {
            if size.width == 0 || size.height == 0 {
              return;
            }
            if !resize_layout_queued.swap(true, Ordering::AcqRel) {
              let app_inner = app_for_resize.clone();
              let mgr_inner = Arc::clone(&mgr_for_resize);
              let queued = Arc::clone(&resize_layout_queued);
              tauri::async_runtime::spawn(async move {
                queued.store(false, Ordering::Release);
                mgr_inner.recompute_desktop_bounds(&app_inner).await;
              });
            }
            if !bounds_record_queued.swap(true, Ordering::AcqRel) {
              let app_inner = app_for_resize.clone();
              let mgr_inner = Arc::clone(&mgr_for_resize);
              let queued = Arc::clone(&bounds_record_queued);
              tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                queued.store(false, Ordering::Release);
                mgr_inner.record_main_window_bounds(&app_inner).await;
              });
            }
          }
          tauri::WindowEvent::Moved(_) => {
            if !bounds_record_queued.swap(true, Ordering::AcqRel) {
              let app_inner = app_for_resize.clone();
              let mgr_inner = Arc::clone(&mgr_for_resize);
              let queued = Arc::clone(&bounds_record_queued);
              tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                queued.store(false, Ordering::Release);
                mgr_inner.record_main_window_bounds(&app_inner).await;
              });
            }
          }
          tauri::WindowEvent::ScaleFactorChanged { .. } => {
            if !resize_layout_queued.swap(true, Ordering::AcqRel) {
              let app_inner = app_for_resize.clone();
              let mgr_inner = Arc::clone(&mgr_for_resize);
              let queued = Arc::clone(&resize_layout_queued);
              tauri::async_runtime::spawn(async move {
                queued.store(false, Ordering::Release);
                mgr_inner.recompute_desktop_bounds(&app_inner).await;
              });
            }
          }
          tauri::WindowEvent::Focused(focused) => {
            mgr_for_resize.set_main_window_focused(*focused);
            if *focused {
              mgr_for_resize.mark_main_window_in_sight();
              let _ = app_for_resize.emit_to("manager", "main-window-focused", ());
              let app_inner = app_for_resize.clone();
              let mgr_inner = Arc::clone(&mgr_for_resize);
              tauri::async_runtime::spawn(async move {
                #[cfg(windows)]
                mgr_inner.reapply_desktop_layout_on_focus(&app_inner).await;
                #[cfg(not(windows))]
                mgr_inner.recompute_desktop_bounds(&app_inner).await;
                mgr_inner.trigger_silent_sync(&app_inner, false).await;
                mgr_inner.trigger_cloud_pull_on_resume(&app_inner, 60_000);
              });
            }
          }
          tauri::WindowEvent::CloseRequested { api, .. } => {
            if mgr_for_resize.persistent_keep_alive_enabled() {
              let app_backup = app_for_resize.clone();
              let mgr_backup = Arc::clone(&mgr_for_resize);
              tauri::async_runtime::spawn(async move {
                mgr_backup.backup_all_authenticated_cookies_to_vault(&app_backup).await;
              });
            }
            if !QUIT_REQUESTED.load(Ordering::SeqCst) && mgr_for_resize.minimize_to_tray_enabled() {
              api.prevent_close();
              mgr_for_resize.set_main_window_focused(false);
              if let Some(win) = app_for_resize.get_window("main") {
                let _ = win.hide();
              }
              let mgr_hide = Arc::clone(&mgr_for_resize);
              let app_hide = app_for_resize.clone();
              tauri::async_runtime::spawn(async move {
                mgr_hide.suspend_all_desktop_webviews_for_tray_hide(&app_hide).await;
              });
            } else {
              mark_quit_requested();
              cleanup_tray_before_exit(&app_for_resize);
            }
          }
          _ => {}
        });
      }

      #[cfg(mobile)]
      {
        let _ = APP_TITLE;
        let mobile_wv = tauri::WebviewWindowBuilder::new(
          app,
          "manager",
          tauri::WebviewUrl::App("index.html".into()),
        )
        .build()?;
        #[cfg(target_os = "ios")]
        let _ = mobile_wv.set_zoom(session_mgr.ui_zoom_factor());
        let app_for_mobile = app.handle().clone();
        let mgr_for_mobile = Arc::clone(&session_mgr);
        mobile_wv.on_window_event(move |event| {
          if let tauri::WindowEvent::Focused(true) = event {
            mgr_for_mobile.trigger_cloud_pull_on_resume(&app_for_mobile, 60_000);
          }
        });
      }

      // On macOS, registering `tauri-plugin-notification` `on_action` forces `notify-rust` into
      // `show_tracked` (`wait_for_click(true)` on `mac-notification-sys`), parking one permanent
      // `"notification"` OS thread in `_pthread_cond_wait` per unclicked notification.
      #[cfg(target_os = "macos")]
      let _ = SessionManager::take_notification_target;
      #[cfg(not(target_os = "macos"))]
      {
        use tauri::Emitter;
        use tauri_plugin_notification::NotificationExt;
        let app_notif = app.handle().clone();
        let mgr_notif = Arc::clone(&session_mgr);
        let _ = app.notification().on_action(move |performed| {
          if performed.action_id() == "dismiss" {
            return;
          }
          #[cfg(desktop)]
          if let Some(win) = app_notif.get_window("main") {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
          }
          if let Some(notif_id) = performed.notification().map(|n| n.id()) {
            if let Some(target) = mgr_notif.take_notification_target(notif_id) {
              let _ = app_notif.emit("notification-open-target", &target);
            }
          }
        });
      }

      let app_for_boot = app.handle().clone();
      let mgr_for_boot = Arc::clone(&session_mgr);
      #[cfg(desktop)]
      if matches!(
        std::env::var("MAAM_PROTOCOL_SMOKE_TEST").as_deref(),
        Ok("1") | Ok("cue")
      ) {
        let app_smoke = app.handle().clone();
        let mgr_smoke = Arc::clone(&session_mgr);
        tauri::async_runtime::spawn(async move {
          mgr_smoke.run_protocol_smoke_test(&app_smoke).await;
        });
      }
      tauri::async_runtime::spawn(async move {
        mgr_for_boot.start_debounced_store_writer(app_for_boot.clone());
        mgr_for_boot.run_startup_tasks(&app_for_boot).await;
        #[cfg(desktop)]
        {
          let snap = mgr_for_boot.get_snapshot().await;
          refresh_tray_menu(&app_for_boot, &snap);
        }
      });

      Ok(())
    })
    .invoke_handler(tauri::generate_handler![
      get_manager_state,
      select_provider,
      add_account,
      rename_account,
      test_account_proxy,
      update_relay_proxy_settings,
      fetch_subscription_nodes,
      discover_local_clash_sources,
      import_local_clash_file,
      select_clash_controller_proxy,
      save_proxy_pool,
      rotate_account_proxy_session,
      delete_proxy_pool,
      test_proxy_pool,
      check_accounts_proxy_health,
      copy_account_cookie,
      import_account_cookies,
      start_cue_browser_login,
      import_cue_token_or_cookies,
      refresh_cue_account_status,
      sync_cue_agents,
      select_cue_agent,
      save_cue_custom_role,
      delete_cue_custom_role,
      logout_cue_account,
      start_xiaodou_qr_login,
      poll_xiaodou_qr_login,
      logout_xiaodou_account,
      start_dot_browser_login,
      cancel_dot_browser_login,
      complete_dot_oauth_callback,
      logout_dot_account,
      send_xiaodou_sms_code,
      login_xiaodou_sms_code,
      open_xiaodou_sso_login,
      check_xiaodou_login_status,
      cancel_cue_browser_waiting,
      reopen_hark_browser_login,
      cancel_hark_browser_waiting,
      send_cue_direct_message,
      clear_cue_direct_chat,
      set_account_lightweight_chat,
      set_account_keep_ready,
      prewarm_account,
      batch_set_lightweight_chat,
      send_direct_message,
      recommend_team,
      dispatch_confirmed_work,
      list_local_team_tasks,
      retain_team_chat,
      cancel_team_task,
      resolve_direct_approval,
      clear_direct_chat,
      cancel_direct_message,
      retry_direct_message,
      export_chat_markdown,
      export_active_webview_chat,
      set_protocol_capture_enabled,
      export_protocol_capture,
      remove_account,
      reorder_accounts,
      reload_account,
      clear_account_data,
      reveal_downloaded_file,
      switch_account,
      open_muse_network,
      set_modal_active,
      set_ui_zoom,
      set_desktop_drawer_open,
      set_desktop_left_pane_width,
      set_app_theme,
      set_app_language,
      open_official_site,
      resolve_uuid_conflict,
      dismiss_notice,
      trigger_quota_sync,
      update_app_settings,
      get_custom_reply_sound_data_url,
      cancel_group_message,
      run_account_health_check,
      get_desktop_memory_summary,
      release_idle_desktop_webviews,
      test_reply_notification,
      switch_direct_chat_topic,
      delete_direct_chat_topic,
      save_prompt_template,
      delete_prompt_template,
      upsert_note,
      delete_note,
      export_note_markdown,
      set_ai_note_access,
      resolve_ai_note_action,
      undo_ai_note_action,
      add_custom_provider,
      delete_custom_provider,
      update_webdav_auto_sync,
      update_cloud_sync_config,
      export_cloud_sync_config_qr,
      import_cloud_sync_config_uri,
      select_group_chat,
      create_group_chat,
      update_group_chat,
      delete_group_chat,
      send_group_message,
      retry_group_message,
      resolve_group_approval,
      load_cached_media,
      save_cached_media_to_downloads,
      save_cached_media_to_album,
      sync_group_message_reply,
      clear_group_messages,
      start_group_new_topic,
      update_group_knowledge,
      append_group_shared_context,
      upsert_external_agent,
      delete_external_agent,
      update_group_workflow,
      reset_group_thread_binding,
      get_site_adapters,
      save_site_adapter_overrides,
      reset_site_adapter_overrides,
      check_for_updates,
      download_and_install_update,
      window_control,
      open_external_url,
      export_sync_bundle,
      import_sync_bundle,
      start_lan_sync_share,
      start_relay_sync_share,
      stop_lan_sync_share,
      pull_lan_sync_share,
      scan_sync_qr_code,
      test_webdav_sync,
      push_webdav_sync,
      pull_webdav_sync,
      test_cloud_sync,
      push_cloud_sync,
      pull_cloud_sync,
      self_hosted_sync_auth,
      self_hosted_sync_list_devices,
      self_hosted_sync_revoke_device,
      self_hosted_sync_logout,
      self_hosted_sync_pull_events_now,
      get_browser_bridge_status,
      local_control,
      update_browser_bridge_config,
      open_browser_extension_dir,
      launch_local_chrome_companion,
      set_builtin_browser_layout,
      builtin_browser_navigate,
      builtin_browser_control,
      builtin_browser_get_state,
      set_muse_browser_share,
      get_muse_browser_plugin_status,
      update_muse_browser_plugin_config,
      reconnect_muse_browser_plugin,
      run_builtin_browser_chat,
      stop_builtin_browser_task,
      builtin_browser_set_paused,
      builtin_browser_tabs_action,
      builtin_browser_set_proxy,
      builtin_browser_toggle_bookmark,
      builtin_browser_quick_action,
      builtin_browser_add_monitor,
      run_persistent_keep_alive_now,
      sync_account_cookies_from_chrome,
      update_failover_rules,
      upsert_scheduled_task,
      delete_scheduled_task,
      run_scheduled_task_now,
      get_account_usage_metrics,
      get_im_channel_statuses,
      save_im_channel,
      delete_im_channel,
      start_wechat_ilink_qr_login,
      poll_wechat_ilink_qr_login,
      save_mcp_client_server,
      delete_mcp_client_server,
      import_mcp_client_servers,
      test_mcp_client_server,
      list_mcp_pending_approvals,
      resolve_mcp_tool_approval,
      upsert_prompt_template,
      route_account_by_tag,
      clip_active_webview_to_note,
      export_note_bundle,
      set_main_window_always_on_top,
      open_quick_ask_window,
      set_floating_ball_enabled,
      read_local_clipboard_text,
      get_muse_approval_state,
      set_muse_approval_mode,
      pause_muse_takeover,
      resume_muse_takeover,
      get_muse_takeover_state,
      discover_chrome_binaries,
      list_account_chrome_profiles,
      open_account_chrome_profile,
      sync_muse_extension_to_profile,
      get_chrome_cdp_traces,
      search_local_kb,
      scan_muse_workspace,
      extract_muse_artifacts,
      preview_muse_artifact_write,
      apply_muse_artifact_write,
      build_muse_handoff_pack,
      capture_region_screenshot,
      collect_muse_gallery,
      parse_batch_tasks,
      export_batch_results,
    ])
    .build(tauri::generate_context!())
    .expect("error while building tauri application")
    .run(|app_handle, event| {
      if matches!(event, tauri::RunEvent::Exit) {
        if let Some(mgr) = app_handle.try_state::<Arc<SessionManager>>() {
          #[cfg(desktop)]
          mgr.shutdown_muse_browser_plugin_sync();
          if let Err(err) = mgr.flush_pending_store_save_blocking() {
            crate::applog!("[RunEvent::Exit] 退出保存配置失败: {err}");
          }
        }
        #[cfg(desktop)]
        muse_native_bridge::flush_native_trace();
        #[cfg(desktop)]
        cleanup_tray_before_exit(app_handle);
        singbox_sidecar::shutdown_all();
      }
      #[cfg(target_os = "macos")]
      if let tauri::RunEvent::Reopen {
        has_visible_windows,
        ..
      } = event
      {
        let needs_restore = !has_visible_windows
          || app_handle.get_window("main").is_some_and(|win| {
            win.is_minimized().unwrap_or(false) || !win.is_visible().unwrap_or(false)
          });
        if needs_restore {
          show_and_focus_main_window(app_handle);
        }
      }
      #[cfg(mobile)]
      if let tauri::RunEvent::Resumed = event {
        if let Some(mgr) = app_handle.try_state::<Arc<SessionManager>>() {
          mgr.trigger_cloud_pull_on_resume(app_handle, 60_000);
        }
      }
      #[cfg(all(not(target_os = "macos"), not(mobile)))]
      let _ = app_handle;
    });
}

#[cfg(all(test, desktop))]
mod single_instance_tests {
  use super::*;
  use std::sync::atomic::AtomicUsize;

  #[test]
  fn single_instance_wakes_first_and_releases_on_drop() {
    let dir = std::env::temp_dir().join(format!(
      "maam-single-inst-{}",
      uuid::Uuid::new_v4().simple()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = Arc::clone(&wakes);

    let first = try_acquire_single_instance(&dir, move || {
      wakes_cb.fetch_add(1, Ordering::SeqCst);
    })
    .expect("first instance should acquire lock");

    let second = try_acquire_single_instance(&dir, || {});
    assert!(second.is_none(), "second instance must defer to first");
    assert_eq!(wakes.load(Ordering::SeqCst), 1, "first instance should receive wake");

    first.release();

    let third = try_acquire_single_instance(&dir, || {}).expect("third instance must acquire after release");
    let third_wake = std::fs::read_to_string(dir.join("single_instance.wake")).unwrap();
    drop(first);
    assert!(dir.join("single_instance.wake").exists(), "dropping released predecessor must not delete successor wake file");
    assert_eq!(
      std::fs::read_to_string(dir.join("single_instance.wake")).unwrap(),
      third_wake
    );
    drop(third);
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[cfg(unix)]
  #[test]
  fn concurrent_single_instance_acquire_yields_exactly_one_primary() {
    let dir = std::env::temp_dir().join(format!(
      "maam-single-conc-{}",
      uuid::Uuid::new_v4().simple()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let barrier = Arc::new(std::sync::Barrier::new(8));
    let mut handles = Vec::new();
    for _ in 0..8 {
      let b = Arc::clone(&barrier);
      let d = dir.clone();
      handles.push(std::thread::spawn(move || {
        b.wait();
        let g = try_acquire_single_instance(&d, || {});
        let won = g.is_some();
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(g);
        won
      }));
    }
    let winners = handles
      .into_iter()
      .filter_map(|h| h.join().ok())
      .filter(|&won| won)
      .count();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(winners, 1, "exactly one thread should become primary under concurrent startup");
  }

  #[test]
  fn clamp_window_bounds_handles_multimonitor_unplugged_and_oversized() {
    let monitors = vec![(0, 0, 1920, 1080), (1920, 0, 2560, 1440)];

    // Valid placement on secondary monitor is preserved verbatim.
    let secondary = storage::MainWindowBounds {
      x: 2100,
      y: 120,
      width: 1400,
      height: 900,
      maximized: false,
    };
    assert_eq!(
      clamp_window_bounds_to_monitors(&secondary, &monitors),
      Some((2100, 120, 1400, 900))
    );

    // Unplugged secondary monitor falls back to None (center on primary).
    let primary_only = vec![(0, 0, 1920, 1080)];
    assert_eq!(clamp_window_bounds_to_monitors(&secondary, &primary_only), None);

    // Barely peeking (<200px visible) also falls back to None.
    let barely_visible = storage::MainWindowBounds {
      x: 1800,
      y: 100,
      width: 1200,
      height: 800,
      maximized: false,
    };
    assert_eq!(clamp_window_bounds_to_monitors(&barely_visible, &primary_only), None);

    // Oversized window is clamped to monitor work area and shifted in-bounds.
    let small_mon = vec![(0, 0, 1280, 720)];
    let oversized = storage::MainWindowBounds {
      x: 100,
      y: 80,
      width: 2000,
      height: 1200,
      maximized: false,
    };
    assert_eq!(
      clamp_window_bounds_to_monitors(&oversized, &small_mon),
      Some((0, 0, 1280, 720))
    );

    // Undersized window is clamped up to 760x520 minimum.
    let undersized = storage::MainWindowBounds {
      x: 50,
      y: 50,
      width: 400,
      height: 300,
      maximized: false,
    };
    assert_eq!(
      clamp_window_bounds_to_monitors(&undersized, &small_mon),
      Some((50, 50, 760, 520))
    );
  }
}
