//! Runtime-only capabilities. Neither switch, account grants, pending decisions nor drafts
//! are part of AppSettings, snapshots, sync records or the browser relay.
use super::{base_account_key, now_ms, AccountKey, AccountsStoreFile, AuthState, SessionManager};
use crate::protocol_client::ProtocolOutcome;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

mod desktop;
mod mcp;
mod native;
#[cfg(test)]
mod tests;

#[cfg(any(target_os = "macos", windows))]
pub(crate) use mcp::try_mcp_stdio;

const STOP_KEY: &str = "CommandOrControl+Alt+Shift+F12";

#[derive(Default)]
pub(super) struct Controls {
  mcp: Arc<Mutex<mcp::Server>>,
  desktop: Mutex<desktop::Desktop>,
  pub(super) bindings: tokio::sync::Mutex<bool>,
  focus_generation: AtomicU64,
  mcp_switch: tokio::sync::Mutex<()>,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
  key: AccountKey,
  created: u64,
  authenticated: u64,
}

impl Account {
  fn current(store: &AccountsStoreFile, key: &AccountKey) -> Option<Self> {
    let base = base_account_key(key);
    let mut records = store.accounts.iter().filter(|a| a.uuid == base.uuid);
    let account = records.next()?;
    if account.provider_id != base.provider_id || records.next().is_some()
      || account.auth_state != AuthState::Authenticated || store.profile_cleanup_pending(&base)
      || account.cookie_expires_at_ms.is_some_and(|at| at > 0 && at <= now_ms())
    {
      return None;
    }
    Some(Self { key:key.clone(), created:account.created_at_ms, authenticated:account.auth_updated_at_ms })
  }

  fn valid(&self, store: &AccountsStoreFile) -> bool {
    Self::current(store, &self.key).as_ref() == Some(self)
  }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
  Status,
  SetMcp { enabled: bool },
  Grant { id: String, account: Account },
  Revoke { id: String },
  SetDesktop { enabled: bool },
  Decide { id: String, approve: bool, confirmation: Option<String> },
  Stop,
}

fn local_origin(url: &url::Url) -> bool {
  url.username().is_empty() && url.password().is_none() &&
    (matches!((url.scheme(), url.host_str(), url.port()),
      ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None))
      || (cfg!(dev) && url.origin().ascii_serialization() == "http://localhost:1420"))
}

fn manager_origin(label: &str, url: &url::Url) -> bool {
  label == "manager" && matches!(url.path(), "" | "/" | "/index.html") && local_origin(url)
}

fn in_foreground(window: &tauri::Window) -> bool {
  window.is_focused().unwrap_or(false) && window.is_visible().unwrap_or(false)
    && !window.is_minimized().unwrap_or(true)
}

pub(super) fn is_stop_shortcut(value: &str) -> bool {
  use tauri_plugin_global_shortcut::Shortcut;
  value.parse::<Shortcut>().is_ok_and(|s| STOP_KEY.parse::<Shortcut>().is_ok_and(|stop| s.id() == stop.id()))
}

impl SessionManager {
  pub(super) fn invalidate_desktop_focus(&self) {
    // A window operation itself can synchronously cause a focus notification on the UI thread.
    self.local_controls.focus_generation.fetch_add(1, Ordering::SeqCst);
  }

  fn refresh_review_context(&self, desktop: &mut desktop::Desktop) {
    desktop.update_context(self.current_seq.load(Ordering::SeqCst),
      self.local_controls.focus_generation.load(Ordering::SeqCst));
  }

  pub(crate) async fn local_control(self: &Arc<Self>, app: &AppHandle, webview: &tauri::Webview, raw: Value)
    -> Result<Value, String> {
    if !cfg!(any(target_os = "macos", windows))
      || !manager_origin(webview.label(), &webview.url().map_err(|_| "无法核验来源")?) {
      return Err("仅本机管理页可以操作".into());
    }
    let request: Request = serde_json::from_value(raw).map_err(|_| "无效的控制请求")?;
    if matches!(request, Request::Grant { .. } | Request::Decide { approve:true,.. }
        | Request::SetDesktop { enabled:true } | Request::SetMcp { enabled:true })
      && !in_foreground(&webview.window()) {
      return Err("请在可见的管理窗口中亲自确认".into());
    }
    let controls = &self.local_controls;
    match request {
      Request::Status => {},
      Request::SetMcp { enabled } => {
        let _guard = controls.mcp_switch.lock().await;
        if enabled {
          let mgr = Arc::downgrade(self);
          let app = app.clone();
          mcp::start(controls.mcp.clone(), move |account, prompt| {
            let mgr = mgr.upgrade();
            let app = app.clone();
            async move { mgr.ok_or(())?.mcp_turn(&app, &account, &prompt).await }
          }).await?;
        } else {
          controls.mcp.lock().unwrap().stop();
        }
      }
      Request::Grant { id, account } => {
        let state = self.inner.lock().await;
        if !account.valid(&state.store) || account.key != base_account_key(&account.key) {
          return Err("账号已变化或登录失效，请重新选择".into());
        }
        let mut mcp = controls.mcp.lock().unwrap();
        mcp.prune(|a| a.valid(&state.store));
        mcp.grant(id.trim().to_ascii_uppercase().as_str(), account)?;
      }
      Request::Revoke { id } => controls.mcp.lock().unwrap().revoke(&id),
      Request::SetDesktop { enabled:true } => {
        if let Err(error) = self.enable_desktop(app).await {
          emergency_stop(app);
          return Err(error);
        }
      }
      Request::SetDesktop { enabled:false } | Request::Stop => emergency_stop(app),
      Request::Decide { id, approve, confirmation } => {
        if approve && !confirmation.as_ref().is_some_and(|c| {
          c.len() == 4 && c.is_ascii() && id.ends_with(&c.to_ascii_lowercase())
        }) { return Err("确认码不匹配，请核对本次操作".into()); }
        let mut desktop = controls.desktop.lock().unwrap();
        self.refresh_review_context(&mut desktop);
        desktop.decide(&id, approve)?;
      }
    }
    let state = self.inner.lock().await;
    let mut mcp = controls.mcp.lock().unwrap();
    mcp.prune(|a| a.valid(&state.store));
    let desktop = controls.desktop.lock().unwrap();
    Ok(json!({"mcp":mcp.status(), "desktop":desktop.status()}))
  }

  async fn mcp_turn(&self, app: &AppHandle, account: &Account, prompt: &str) -> Result<String, ()> {
    if !mcp::eligible(&account.key) || !account.valid(&self.inner.lock().await.store) { return Err(()); }
    let cookie = self.read_protocol_cookie_header_for_key(app, &account.key).await.map_err(|_| ())?;
    let (proxy, timezone) = {
      let state = self.inner.lock().await;
      if !account.valid(&state.store) { return Err(()); }
      let record = state.store.accounts.iter().find(|a| a.uuid == account.key.uuid
        && a.provider_id == account.key.provider_id).ok_or(())?;
      (Self::resolve_account_effective_proxy(&state.store, record).map_err(|_| ())?, record.timezone.clone())
    };
    // No automatic approvals, retries, history, browser fallback, shared note or desktop processing.
    let reply = if account.key.provider_id.is_hark() {
      crate::protocol_hark::send_and_poll_scoped(proxy.as_ref(), &cookie, timezone.as_deref(),
        prompt, &[], None, None, true).await
    } else {
      crate::protocol_xiaodou::send_and_stream_scoped(proxy.as_ref(), &cookie, prompt, true, None, true).await
    };
    if !account.valid(&self.inner.lock().await.store) { return Err(()); }
    match reply {
      ProtocolOutcome::Ok(r) => Ok(r.text),
      _ => Err(()), // never forward transport errors, credentials, raw server bodies or approval details
    }
  }

  async fn enable_desktop(&self, app: &AppHandle) -> Result<(), String> {
    let controls = &self.local_controls;
    let mut bound = controls.bindings.lock().await;
    let generation = controls.desktop.lock().unwrap().generation;
    if !*bound {
      let handle = app.clone();
      tokio::task::spawn_blocking(move || {
        let gs = handle.global_shortcut();
        if gs.is_registered(STOP_KEY) { return false; }
        gs.on_shortcut(STOP_KEY, |app, _, event| {
          if event.state == ShortcutState::Pressed { emergency_stop(app); }
        }).is_ok()
      }).await.map_err(|_| "注册急停键中断")?.then_some(()).ok_or("全局急停键冲突或不可用，整机控制保持关闭")?;
      *bound = true;
    }
    native::prepare_draft(app).await?;
    let mut desktop = controls.desktop.lock().unwrap();
    if desktop.generation != generation { return Err("开启已被急停取消".into()); }
    desktop.enabled = true;
    Ok(())
  }

  pub(crate) fn stop_local_controls(&self) {
    self.local_controls.mcp.lock().unwrap().stop();
    self.local_controls.desktop.lock().unwrap().stop();
  }

  pub(super) fn register_desktop_turn(&self, store: &AccountsStoreFile, key: &AccountKey, msg: &str, group: Option<&str>) {
    let mut desktop = self.local_controls.desktop.lock().unwrap();
    if desktop.enabled {
      if let Some(account) = Account::current(store, key) {
        desktop.register(account, msg, group);
      }
    }
  }

  pub(super) fn desktop_prompt(&self, key: &AccountKey, msg: &str) -> Option<String> {
    self.local_controls.desktop.lock().unwrap().prompt(key, msg)
  }

  pub(super) async fn desktop_reply(self: &Arc<Self>, app: &AppHandle, key: &AccountKey, msg: &str,
    reply: &str, from_web: bool) {
    let epoch = {
      let mut desktop = self.local_controls.desktop.lock().unwrap();
      if !desktop.accept(key, msg, reply, from_web) { return; }
      if desktop.running { return; }
      desktop.running = true;
      desktop.generation
    };
    let app = app.clone();
    let mgr = self.clone();
    tauri::async_runtime::spawn(async move {
      let mut waiting = None;
      loop {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = app.clone();
        let manager = mgr.clone();
        if app.run_on_main_thread(move || {
          let Ok(state) = manager.inner.try_lock() else {
            let confirm = manager.local_controls.desktop.lock().unwrap().waiting_id();
            let _ = tx.send((true, confirm));
            return;
          };
          let mut d = manager.local_controls.desktop.lock().unwrap();
          if d.has_approved_step() && !handle.get_window("main").as_ref().is_some_and(in_foreground) {
            manager.invalidate_desktop_focus();
          }
          manager.refresh_review_context(&mut d);
          let pending = d.tick(epoch, &state.store, &mut native::Machine(&handle));
          let _ = tx.send((pending, d.waiting_id()));
        }).is_err() { emergency_stop(&app); break; }
        let Ok((more, confirm)) = rx.await else { emergency_stop(&app); break; };
        if confirm != waiting || !more {
          let _ = app.emit_to("manager", "local-control-updated", confirm.is_some());
          waiting = confirm;
        }
        if !more { break; }
        tokio::time::sleep(Duration::from_millis(200)).await;
      }
    });
  }
}

pub(crate) fn emergency_stop(app: &AppHandle) {
  let Some(mgr) = app.try_state::<Arc<SessionManager>>() else { return; };
  let mgr = mgr.inner().clone();
  mgr.local_controls.desktop.lock().unwrap().stop();
  native::close_draft(app);
  let _ = app.emit_to("manager", "local-control-updated", false);
  let handle = app.clone();
  tauri::async_runtime::spawn(async move {
    let mut bound = mgr.local_controls.bindings.lock().await;
    if *bound && !mgr.local_controls.desktop.lock().unwrap().enabled {
      if tokio::task::spawn_blocking(move || handle.global_shortcut().unregister(STOP_KEY).is_ok())
        .await.unwrap_or(false) {
        *bound = false;
      }
    }
  });
}

#[cfg(test)]
mod origin_tests {
  use super::*;

  #[test]
  fn manager_origin_accepts_packaged_macos_empty_path_and_rejects_invalid_sources() {
    let url = |raw| url::Url::parse(raw).unwrap();
    assert_eq!(url("tauri://localhost").path(), "");
    for valid in [
      "tauri://localhost",
      "tauri://localhost/",
      "tauri://localhost/index.html",
      "http://tauri.localhost/",
    ] {
      let parsed = url(valid);
      assert!(manager_origin("manager", &parsed), "expected valid for {valid}");
      assert!(!manager_origin("main", &parsed), "expected wrong label rejected for {valid}");
      assert!(!manager_origin("desktop-draft", &parsed), "expected draft label rejected for {valid}");
      assert!(!manager_origin("webview", &parsed), "expected webview label rejected for {valid}");
    }
    for invalid in [
      "tauri://localhost/desktop-draft.html",
      "tauri://localhost/other",
      "tauri://localhost/index.html/extra",
      "http://tauri.localhost/desktop-draft.html",
      "http://tauri.localhost/sub/index.html",
      "https://app.hark.com/",
      "https://tauri.localhost.invalid/",
      "tauri://user@localhost/",
    ] {
      assert!(!manager_origin("manager", &url(invalid)), "expected rejected for {invalid}");
    }
  }
}
