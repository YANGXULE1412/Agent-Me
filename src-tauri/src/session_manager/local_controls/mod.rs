//! Runtime-only capabilities. Neither switch, account grants, pending decisions nor drafts
//! are part of AppSettings, snapshots, sync records or the browser relay.
use super::{
  base_account_key, now_ms, redact_proxy_credentials_in_text, AccountKey, AccountsStoreFile,
  AuthState, GroupChatMessage, GroupReplyStatus, SessionManager,
};
use crate::protocol_client::ProtocolOutcome;
use crate::storage::ExternalAgentKind;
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
    if key.provider_id.is_external() {
      let ext = store
        .external_agents
        .iter()
        .find(|e| e.account_key() == *key)?;
      let valid_ext = match ext.kind {
        ExternalAgentKind::OpenaiApi => {
          !ext.base_url.trim().is_empty() && !ext.model.trim().is_empty()
        }
        ExternalAgentKind::LocalCli => !ext.command.trim().is_empty(),
      };
      if !valid_ext {
        return None;
      }
      return Some(Self {
        key: key.clone(),
        created: ext.created_at_ms,
        authenticated: ext.created_at_ms,
      });
    }
    let base = base_account_key(key);
    let mut records = store.accounts.iter().filter(|a| a.uuid == base.uuid);
    let account = records.next()?;
    if account.provider_id != base.provider_id
      || records.next().is_some()
      || account.auth_state != AuthState::Authenticated
      || store.profile_cleanup_pending(&base)
      || account
        .cookie_expires_at_ms
        .is_some_and(|at| at > 0 && at <= now_ms())
    {
      return None;
    }
    Some(Self {
      key: key.clone(),
      created: account.created_at_ms,
      authenticated: account.auth_updated_at_ms,
    })
  }

  fn valid(&self, store: &AccountsStoreFile) -> bool {
    let Some(cur) = Self::current(store, &self.key) else {
      return false;
    };
    if self.key.provider_id.is_external() {
      self.key == cur.key
        && self.created == cur.created
        && (self.authenticated == cur.authenticated || self.authenticated == 0)
    } else {
      &cur == self
    }
  }

  fn display_label(&self, store: &AccountsStoreFile) -> String {
    if self.key.provider_id.is_external() {
      if let Some(ext) = store
        .external_agents
        .iter()
        .find(|e| e.account_key() == self.key)
      {
        return format!("{} · {}", self.key.provider_id.as_str(), ext.name);
      }
    }
    let base = base_account_key(&self.key);
    if let Some(acc) = store
      .accounts
      .iter()
      .find(|a| a.provider_id == base.provider_id && a.uuid == base.uuid)
    {
      return format!("{} · {}", acc.provider_id.as_str(), acc.alias);
    }
    let short_id: String = self.key.uuid.chars().take(8).collect();
    format!("{} · {short_id}", self.key.provider_id.as_str())
  }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Request {
  Status,
  SetMcp {
    enabled: bool,
  },
  Grant {
    id: String,
    account: Account,
    #[serde(default)]
    scopes: Option<mcp::McpGrantScopes>,
    #[serde(default, rename = "durationMins", alias = "duration_mins")]
    duration_mins: Option<u64>,
    #[serde(default, rename = "groupId", alias = "group_id")]
    group_id: Option<String>,
  },
  Revoke {
    id: String,
  },
  SetDesktop {
    enabled: bool,
  },
  Decide {
    id: String,
    approve: bool,
    confirmation: Option<String>,
  },
  Stop,
}

fn local_origin(url: &url::Url) -> bool {
  url.username().is_empty()
    && url.password().is_none()
    && (matches!(
      (url.scheme(), url.host_str(), url.port()),
      ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None)
    ) || (cfg!(dev) && url.origin().ascii_serialization() == "http://localhost:1420"))
}

fn manager_origin(label: &str, url: &url::Url) -> bool {
  label == "manager" && matches!(url.path(), "" | "/" | "/index.html") && local_origin(url)
}

fn in_foreground(window: &tauri::Window) -> bool {
  window.is_focused().unwrap_or(false)
    && window.is_visible().unwrap_or(false)
    && !window.is_minimized().unwrap_or(true)
}

pub(super) fn is_stop_shortcut(value: &str) -> bool {
  use tauri_plugin_global_shortcut::Shortcut;
  value.parse::<Shortcut>().is_ok_and(|s| {
    STOP_KEY
      .parse::<Shortcut>()
      .is_ok_and(|stop| s.id() == stop.id())
  })
}

fn remaining_quota_percent(acc: &crate::storage::AccountRecord) -> Option<u8> {
  if let Some(detail) = &acc.quota_detail {
    let mut rem: Option<u8> = detail.plan_used_percent.map(|used| 100u8.saturating_sub(used));
    if let Some(extra_used) = detail.extra_used_percent {
      let extra_rem = 100u8.saturating_sub(extra_used);
      rem = Some(rem.map_or(extra_rem, |r| r.min(extra_rem)));
    }
    if rem.is_some() {
      return rem;
    }
  }
  acc.quota_percent
}

impl SessionManager {
  pub(super) fn invalidate_desktop_focus(&self) {
    // A window operation itself can synchronously cause a focus notification on the UI thread.
    self
      .local_controls
      .focus_generation
      .fetch_add(1, Ordering::SeqCst);
  }

  fn refresh_review_context(&self, desktop: &mut desktop::Desktop) {
    desktop.update_context(
      self.current_seq.load(Ordering::SeqCst),
      self.local_controls.focus_generation.load(Ordering::SeqCst),
    );
  }

  pub(crate) async fn local_control(
    self: &Arc<Self>,
    app: &AppHandle,
    webview: &tauri::Webview,
    raw: Value,
  ) -> Result<Value, String> {
    if !cfg!(any(target_os = "macos", windows))
      || !manager_origin(webview.label(), &webview.url().map_err(|_| "无法核验来源")?)
    {
      return Err("仅本机管理页可以操作".into());
    }
    let request: Request = serde_json::from_value(raw).map_err(|_| "无效的控制请求")?;
    if matches!(
      request,
      Request::Grant { .. }
        | Request::Decide { approve: true, .. }
        | Request::SetDesktop { enabled: true }
        | Request::SetMcp { enabled: true }
    ) && !in_foreground(&webview.window())
    {
      return Err("请在可见的管理窗口中亲自确认".into());
    }
    let controls = &self.local_controls;
    match request {
      Request::Status => {}
      Request::SetMcp { enabled } => {
        let _guard = controls.mcp_switch.lock().await;
        if enabled {
          let endpoint_dir = {
            let state = self.inner.lock().await;
            Some(state.app_data_dir.clone())
          };
          let mgr = Arc::downgrade(self);
          let app = app.clone();
          mcp::start(controls.mcp.clone(), endpoint_dir, move |call| {
            let mgr = mgr.upgrade();
            let app = app.clone();
            async move { mgr.ok_or(())?.mcp_dispatch(&app, call).await }
          })
          .await?;
        } else {
          controls.mcp.lock().unwrap().stop();
        }
      }
      Request::Grant {
        id,
        account,
        scopes,
        duration_mins,
        group_id,
      } => {
        let state = self.inner.lock().await;
        if !account.valid(&state.store)
          || (!account.key.provider_id.is_external()
            && account.key != base_account_key(&account.key))
        {
          return Err("账号已变化或登录失效，请重新选择".into());
        }
        let clean_group_id = group_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(str::to_string);
        if let Some(gid) = &clean_group_id {
          if !state.store.group_chats.iter().any(|g| g.id == *gid) {
            return Err("所选群聊不存在，请重新选择".into());
          }
        }
        let label = account.display_label(&state.store);
        let mut mcp = controls.mcp.lock().unwrap();
        mcp.prune(|a| a.valid(&state.store));
        mcp.grant(
          id.trim().to_ascii_uppercase().as_str(),
          account,
          label,
          scopes.unwrap_or_default(),
          duration_mins,
          clean_group_id,
        )?;
      }
      Request::Revoke { id } => controls.mcp.lock().unwrap().revoke(&id),
      Request::SetDesktop { enabled: true } => {
        if let Err(error) = self.enable_desktop(app).await {
          emergency_stop(app);
          return Err(error);
        }
      }
      Request::SetDesktop { enabled: false } | Request::Stop => emergency_stop(app),
      Request::Decide {
        id,
        approve,
        confirmation,
      } => {
        if approve
          && !confirmation.as_ref().is_some_and(|c| {
            c.len() == 4 && c.is_ascii() && id.ends_with(&c.to_ascii_lowercase())
          })
        {
          return Err("确认码不匹配，请核对本次操作".into());
        }
        let mut desktop = controls.desktop.lock().unwrap();
        self.refresh_review_context(&mut desktop);
        desktop.decide(&id, approve)?;
      }
    }
    let state = self.inner.lock().await;
    let mut mcp = controls.mcp.lock().unwrap();
    mcp.prune(|a| a.valid(&state.store));
    let desktop = controls.desktop.lock().unwrap();
    Ok(json!({"mcp": mcp.status(), "desktop": desktop.status()}))
  }

  async fn mcp_dispatch(self: &Arc<Self>, app: &AppHandle, call: mcp::ToolCall) -> Result<String, ()> {
    match call {
      mcp::ToolCall::Ask { account, prompt } => self.mcp_turn(app, &account, &prompt).await,
      mcp::ToolCall::QuotaSummary => Ok(self.mcp_quota_summary().await),
      mcp::ToolCall::SearchNotes { query, limit } => Ok(self.mcp_search_notes(&query, limit).await),
      mcp::ToolCall::SaveNote {
        title,
        content,
        tags,
      } => self.mcp_save_note(app, &title, &content, tags).await,
      mcp::ToolCall::AskGroup { group_id, prompt } => {
        self.mcp_ask_group(app, &group_id, &prompt).await
      }
    }
  }

  async fn mcp_turn(&self, app: &AppHandle, account: &Account, prompt: &str) -> Result<String, ()> {
    if !mcp::eligible(&account.key) {
      return Err(());
    }
    if account.key.provider_id.is_external() {
      let ext = {
        let state = self.inner.lock().await;
        if !account.valid(&state.store) {
          return Err(());
        }
        state
          .store
          .external_agents
          .iter()
          .find(|e| e.account_key() == account.key)
          .cloned()
          .ok_or(())?
      };
      let text = match ext.kind {
        ExternalAgentKind::OpenaiApi => {
          crate::group_transport::execute_openai_api_turn(&ext, "", prompt, |_| {})
            .await
            .map_err(|_| ())?
        }
        ExternalAgentKind::LocalCli => {
          crate::group_transport::execute_local_cli_turn(&ext, prompt, |_| {})
            .await
            .map_err(|_| ())?
        }
      };
      if !account.valid(&self.inner.lock().await.store) {
        return Err(());
      }
      return Ok(text);
    }

    if !account.valid(&self.inner.lock().await.store) {
      return Err(());
    }
    let cookie = self
      .read_protocol_cookie_header_for_key(app, &account.key)
      .await
      .map_err(|_| ())?;
    let (proxy, timezone) = {
      let state = self.inner.lock().await;
      if !account.valid(&state.store) {
        return Err(());
      }
      let record = state
        .store
        .accounts
        .iter()
        .find(|a| a.uuid == account.key.uuid && a.provider_id == account.key.provider_id)
        .ok_or(())?;
      (
        Self::resolve_account_effective_proxy(&state.store, record).map_err(|_| ())?,
        record.timezone.clone(),
      )
    };
    // No automatic approvals, retries, browser fallback, shared note or desktop processing.
    let pid = &account.key.provider_id;
    let reply = if pid.is_hark() {
      crate::protocol_hark::send_and_poll_scoped(
        proxy.as_ref(),
        &cookie,
        timezone.as_deref(),
        prompt,
        &[],
        None,
        None,
        true,
      )
      .await
    } else if pid.is_xiaodou() {
      crate::protocol_xiaodou::send_and_stream_scoped(
        proxy.as_ref(),
        &cookie,
        prompt,
        true,
        None,
        true,
      )
      .await
    } else if pid.is_muse() {
      crate::protocol_muse::send_and_stream_reply(proxy.as_ref(), &cookie, prompt, &[], None).await
    } else if pid.is_dot() {
      crate::protocol_dot::send_and_stream_reply(proxy.as_ref(), &cookie, prompt, None, None).await
    } else if pid.is_cue() {
      crate::protocol_cue::send_and_stream_scoped(
        proxy.as_ref(),
        &cookie,
        timezone.as_deref(),
        prompt,
        None,
        None,
        true,
      )
      .await
    } else {
      return Err(());
    };
    if !account.valid(&self.inner.lock().await.store) {
      return Err(());
    }
    match reply {
      ProtocolOutcome::Ok(r) => Ok(r.text),
      _ => Err(()), // never forward transport errors, credentials, raw server bodies or approval details
    }
  }

  async fn mcp_quota_summary(&self) -> String {
    let locked = self.inner.lock().await;
    let items: Vec<Value> = locked
      .store
      .accounts
      .iter()
      .map(|acc| {
        let short_id: String = acc.uuid.chars().take(8).collect();
        let auth = match acc.auth_state {
          AuthState::Authenticated => "authenticated",
          AuthState::LoggedOut => "logged_out",
          AuthState::Unknown => "unknown",
        };
        let reset_text = acc
          .quota_detail
          .as_ref()
          .and_then(|d| d.plan_subtext.as_deref())
          .or(acc.quota_text.as_deref())
          .map(redact_proxy_credentials_in_text);
        let plan_value = acc
          .quota_detail
          .as_ref()
          .map(|d| redact_proxy_credentials_in_text(&d.plan_value))
          .filter(|s| !s.is_empty());
        json!({
          "id": short_id,
          "provider": acc.provider_id.as_str(),
          "alias": acc.alias,
          "authState": auth,
          "remainingPercent": remaining_quota_percent(acc),
          "planValue": plan_value,
          "resetOrQuotaText": reset_text,
          "observedAtMs": acc.quota_detail.as_ref().and_then(|d| d.observed_at_ms)
        })
      })
      .collect();
    json!({
      "count": items.len(),
      "accounts": items
    })
    .to_string()
  }

  async fn mcp_search_notes(&self, query: &str, limit: usize) -> String {
    let locked = self.inner.lock().await;
    let capped_limit = limit.clamp(1, 20);
    let terms: Vec<String> = query
      .split_whitespace()
      .map(|s| s.to_lowercase())
      .filter(|s| !s.is_empty())
      .collect();

    let mut ranked: Vec<(u8, bool, u64, &crate::storage::NoteRecord)> = locked
      .store
      .notes
      .iter()
      .filter_map(|note| {
        if terms.is_empty() {
          return Some((1, note.pinned, note.updated_at_ms, note));
        }
        let title_l = note.title.to_lowercase();
        let content_l = note.content.to_lowercase();
        let tags_l: Vec<String> = note.tags.iter().map(|t| t.to_lowercase()).collect();
        let matched = terms.iter().all(|term| {
          title_l.contains(term)
            || content_l.contains(term)
            || tags_l.iter().any(|t| t.contains(term))
        });
        if !matched {
          return None;
        }
        let score = if terms.iter().any(|t| title_l.contains(t)) {
          3
        } else if terms
          .iter()
          .any(|t| tags_l.iter().any(|tag| tag.contains(t)))
        {
          2
        } else {
          1
        };
        Some((score, note.pinned, note.updated_at_ms, note))
      })
      .collect();

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    let hits: Vec<Value> = ranked
      .into_iter()
      .take(capped_limit)
      .map(|(_, _, _, note)| {
        let raw_snippet: String = note.content.trim().chars().take(300).collect();
        json!({
          "id": note.id,
          "title": note.title,
          "tags": note.tags,
          "pinned": note.pinned,
          "updatedAtMs": note.updated_at_ms,
          "snippet": redact_proxy_credentials_in_text(&raw_snippet)
        })
      })
      .collect();

    json!({
      "query": query,
      "total": hits.len(),
      "notes": hits
    })
    .to_string()
  }

  async fn mcp_save_note(
    &self,
    app: &AppHandle,
    title: &str,
    content: &str,
    mut tags: Vec<String>,
  ) -> Result<String, ()> {
    if !tags.iter().any(|t| t.eq_ignore_ascii_case("mcp")) {
      tags.push("mcp".to_string());
    }
    // Strictly create-only (`raw_id: None`), never overwrites or deletes existing notes.
    self
      .upsert_note(app, None, title, content, tags, false, Some("MCP"))
      .await
      .map_err(|_| ())?;
    Ok(format!("已创建笔记「{title}」（来源：MCP）。"))
  }

  async fn mcp_ask_group(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    prompt: &str,
  ) -> Result<String, ()> {
    {
      let locked = self.inner.lock().await;
      if !locked.store.group_chats.iter().any(|g| g.id == group_id) {
        return Err(());
      }
    }
    let (_, user_msg_id) = self
      .send_group_message_inner(
        app,
        group_id.to_string(),
        prompt.to_string(),
        None,
        None,
        Some("MCP".to_string()),
        None,
        false,
      )
      .await
      .map_err(|_| ())?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(150);
    let mut idle_ticks = 0u8;

    loop {
      tokio::time::sleep(Duration::from_millis(400)).await;
      let (has_active, any_replies, finished_replies) = {
        let locked = self.inner.lock().await;
        let Some(grp) = locked.store.group_chats.iter().find(|g| g.id == group_id) else {
          return Err(());
        };
        let Some(u_pos) = grp.messages.iter().position(|m| m.id == user_msg_id) else {
          return Err(());
        };
        let tail = &grp.messages[u_pos + 1..];
        let end_idx = tail
          .iter()
          .position(|m| m.role == "user")
          .unwrap_or(tail.len());
        let round_msgs: Vec<&GroupChatMessage> = tail[..end_idx]
          .iter()
          .filter(|m| m.role == "assistant")
          .collect();

        let active = round_msgs.iter().any(|m| {
          matches!(
            m.status,
            GroupReplyStatus::Queued
              | GroupReplyStatus::Sending
              | GroupReplyStatus::Streaming
              | GroupReplyStatus::WaitingApproval
          )
        });
        let done_list: Vec<(String, Option<String>, String)> = round_msgs
          .iter()
          .filter(|m| m.status == GroupReplyStatus::Done && !m.content.trim().is_empty())
          .map(|m| {
            (
              m.sender_name.clone(),
              m.stage_label.clone(),
              redact_proxy_credentials_in_text(m.content.trim()),
            )
          })
          .collect();
        (active, !round_msgs.is_empty(), done_list)
      };

      if !has_active && any_replies {
        idle_ticks = idle_ticks.saturating_add(1);
      } else {
        idle_ticks = 0;
      }

      if idle_ticks >= 3 || tokio::time::Instant::now() >= deadline {
        if finished_replies.is_empty() {
          return Err(());
        }
        let mut out = String::new();
        for (idx, (speaker, stage, body)) in finished_replies.iter().enumerate() {
          if idx > 0 {
            out.push_str("\n\n---\n\n");
          }
          if let Some(st) = stage.as_deref().filter(|s| !s.trim().is_empty()) {
            out.push_str(&format!("[{speaker} · {st}]\n{body}"));
          } else {
            out.push_str(&format!("[{speaker}]\n{body}"));
          }
        }
        let capped: String = out.chars().take(120_000).collect();
        return Ok(capped);
      }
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
        if gs.is_registered(STOP_KEY) {
          return false;
        }
        gs.on_shortcut(STOP_KEY, |app, _, event| {
          if event.state == ShortcutState::Pressed {
            emergency_stop(app);
          }
        })
        .is_ok()
      })
      .await
      .map_err(|_| "注册急停键中断")?
      .then_some(())
      .ok_or("全局急停键冲突或不可用，整机控制保持关闭")?;
      *bound = true;
    }
    native::prepare_draft(app).await?;
    let mut desktop = controls.desktop.lock().unwrap();
    if desktop.generation != generation {
      return Err("开启已被急停取消".into());
    }
    desktop.enabled = true;
    Ok(())
  }

  pub(crate) fn stop_local_controls(&self) {
    self.local_controls.mcp.lock().unwrap().stop();
    self.local_controls.desktop.lock().unwrap().stop();
  }

  pub(super) fn register_desktop_turn(
    &self,
    store: &AccountsStoreFile,
    key: &AccountKey,
    msg: &str,
    group: Option<&str>,
  ) {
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

  pub(super) async fn desktop_reply(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    msg: &str,
    reply: &str,
    from_web: bool,
  ) {
    let epoch = {
      let mut desktop = self.local_controls.desktop.lock().unwrap();
      if !desktop.accept(key, msg, reply, from_web) {
        return;
      }
      if desktop.running {
        return;
      }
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
        if app
          .run_on_main_thread(move || {
            let Ok(state) = manager.inner.try_lock() else {
              let confirm = manager.local_controls.desktop.lock().unwrap().waiting_id();
              let _ = tx.send((true, confirm));
              return;
            };
            let mut d = manager.local_controls.desktop.lock().unwrap();
            if d.has_approved_step() && !handle.get_window("main").as_ref().is_some_and(in_foreground)
            {
              manager.invalidate_desktop_focus();
            }
            manager.refresh_review_context(&mut d);
            let pending = d.tick(epoch, &state.store, &mut native::Machine(&handle));
            let _ = tx.send((pending, d.waiting_id()));
          })
          .is_err()
        {
          emergency_stop(&app);
          break;
        }
        let Ok((more, confirm)) = rx.await else {
          emergency_stop(&app);
          break;
        };
        if confirm != waiting || !more {
          let _ = app.emit_to("manager", "local-control-updated", confirm.is_some());
          waiting = confirm;
        }
        if !more {
          break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
      }
    });
  }
}

pub(crate) fn emergency_stop(app: &AppHandle) {
  let Some(mgr) = app.try_state::<Arc<SessionManager>>() else {
    return;
  };
  let mgr = mgr.inner().clone();
  mgr.local_controls.desktop.lock().unwrap().stop();
  native::close_draft(app);
  let _ = app.emit_to("manager", "local-control-updated", false);
  let handle = app.clone();
  tauri::async_runtime::spawn(async move {
    let mut bound = mgr.local_controls.bindings.lock().await;
    if *bound && !mgr.local_controls.desktop.lock().unwrap().enabled {
      if tokio::task::spawn_blocking(move || handle.global_shortcut().unregister(STOP_KEY).is_ok())
        .await
        .unwrap_or(false)
      {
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
      assert!(
        !manager_origin("main", &parsed),
        "expected wrong label rejected for {valid}"
      );
      assert!(
        !manager_origin("desktop-draft", &parsed),
        "expected draft label rejected for {valid}"
      );
      assert!(
        !manager_origin("webview", &parsed),
        "expected webview label rejected for {valid}"
      );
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
      assert!(
        !manager_origin("manager", &url(invalid)),
        "expected rejected for {invalid}"
      );
    }
  }
}
