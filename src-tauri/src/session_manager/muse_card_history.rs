//! Read the selected Muse conversation and allow a single short reply to the
//! same turn. Only an explicit prewarm request may create a background webview.
use super::*;
use serde_json::{json, Value};

const MAX_MESSAGES: usize = 240;
const CARD_WEB: &str = concat!(include_str!("muse_card_web.js"), "\n(false)");
#[cfg(target_os = "macos")]
const WIDGET_WEB: &str = concat!(include_str!("muse_card_web.js"), "\n(true)");

fn empty(uuid: &str, source: &str) -> Value {
  json!({ "uuid": uuid, "source": source, "topic": null, "topicId": null,
    "messages": [], "truncated": false })
}

fn role(raw: &str) -> &str {
  match raw {
    "user" | "assistant" => raw,
    _ => "unknown",
  }
}

fn authenticated<'a>(store: &'a AccountsStoreFile, key: &AccountKey) -> Option<&'a AccountRecord> {
  if !key.provider_id.is_muse() || store.profile_cleanup_pending(key) {
    return None;
  }
  store.accounts.iter().find(|acc| acc.provider_id == key.provider_id
    && acc.uuid == key.uuid && acc.auth_state == AuthState::Authenticated)
}

fn verified_account<'a>(locked: &'a InnerState, key: &AccountKey) -> Option<&'a AccountRecord> {
  if locked.conflicts.iter().any(|conflict| conflict.uuid == key.uuid) { return None; }
  authenticated(&locked.store, key)
}

fn card_web_account<'a>(store: &'a AccountsStoreFile, key: &AccountKey) -> Option<&'a AccountRecord> {
  authenticated(store, key).filter(|a| !a.lightweight_chat)
}

impl SessionManager {
  pub(crate) async fn prewarm_muse_card(
    self: &Arc<Self>, app: &tauri::AppHandle, uuid: &str,
  ) -> Result<(), String> {
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: normalize_uuid(uuid).ok_or("invalid")?,
    };
    let account = {
      let locked = self.inner.lock().await;
      if locked.warm_pool.contains_key(&key)
        || locked.active_slot.as_ref().is_some_and(|slot| slot.account_key == key)
      {
        return Ok(());
      }
      card_web_account(&locked.store, &key).ok_or("unavailable")?.clone()
    };
    // prewarm_account also opens a protocol channel. Only request a single webview.
    self.prewarm_desktop_account_with_mode(app, account, PrewarmMode::MuseCard)
      .await.map_err(|_| "unavailable")?;
    // Background prewarming can legitimately yield its slot to a foreground load.
    if self.inner.lock().await.warm_pool.contains_key(&key) { Ok(()) } else { Err("unavailable".into()) }
  }

  // Re-evaluate on both sides of the unlocked profile setup, before taking a slot.
  pub(super) fn can_prewarm_muse_card_locked(
    &self, locked: &InnerState, key: &AccountKey, requested: &AccountRecord,
  ) -> bool {
    let Some(account) = card_web_account(&locked.store, key) else { return false };
    if !locked.conflicts.is_empty() || account.auth_updated_at_ms != requested.auth_updated_at_ms
      || account.created_at_ms != requested.created_at_ms || locked.active_group_id.is_some()
      || locked.pending_open_urls.contains_key(key) || locked.prewarm_failed.contains(key)
      || locked.active_slot.as_ref().is_some_and(|s| !s.committed || &s.account_key == key)
      || !resolve_provider(&key.provider_id).is_some_and(|spec| spec.info.enabled)
      || Self::has_active_work(locked, key)
      || (Self::account_uses_singbox_routing(&locked.store, account)
        && !self.singbox_ready.load(Ordering::Acquire))
      || (!account.keep_ready && (Self::recently_reclaimed(&locked.reclaimed_at, key, now_ms())
        || crate::memory_pressure::current() != crate::memory_pressure::MemoryPressure::Normal))
    {
      return false;
    }

    // Leave room for queued keep-ready accounts during startup.
    let cap = Self::runtime_warm_pool_cap(&locked.store.settings);
    let reserved = if account.keep_ready { 0 } else {
      locked.store.accounts.iter().filter(|a| {
        if !a.keep_ready || Self::uses_native_direct_stage(a) { return false; }
        let other = AccountKey { provider_id: a.provider_id.clone(), uuid: a.uuid.clone() };
        !locked.warm_pool.contains_key(&other) && !locked.store.profile_cleanup_pending(&other)
          && !locked.prewarm_failed.contains(&other) && !locked.keep_ready_errors.contains_key(&other)
      }).count()
    };
    locked.warm_pool.len() + reserved < cap
      && (!locked.store.settings.isolate_same_proxy_keep_alive || !Self::has_warm_proxy_conflict(locked, key))
  }
}

fn current_chat<'a>(store: &'a AccountsStoreFile, key: &AccountKey) -> Option<&'a CueDirectChatRecord> {
  store.cue_direct_chats.iter().find(|chat| {
    chat.provider_id.as_ref() == Some(&key.provider_id) && chat.account_uuid == key.uuid
  })
}

#[cfg(target_os = "macos")]
use crate::muse_card::widget::WidgetAccount;

#[cfg(target_os = "macos")]
fn widget_account<'a>(locked: &'a InnerState, key: &AccountKey) -> Option<&'a AccountRecord> {
  let account = verified_account(locked, key)?;
  if !resolve_provider(&key.provider_id).is_some_and(|p| p.info.enabled)
    || account.cookie_expires_at_ms.is_some_and(|v| v > 0 && v <= now_ms()) { return None; }
  Some(account)
}

#[cfg(target_os = "macos")]
fn widget_target(locked: &InnerState, key: &AccountKey, account: &AccountRecord) -> Option<WebTarget> {
  if locked.pending_open_urls.contains_key(key) { return None; }
  // On macOS __maamSetSuspended pauses media and animations; the loaded
  // transcript is still readable. Do not resume or focus the WebView.
  web_target(locked, key, account)
}

#[cfg(any(target_os = "macos", test))]
fn widget_direct_reply(store: &AccountsStoreFile, key: &AccountKey) -> Option<String> {
  let msg = current_chat(store, key)?.messages.last()?;
  if msg.role != "assistant" || msg.status != GroupReplyStatus::Done || msg.pending_approval.is_some()
    || msg.sender.as_ref().is_some_and(|sender| sender != key) || msg.content.trim().is_empty() {
    return None;
  }
  Some(msg.content.chars().take(512).collect())
}

#[cfg(any(target_os = "macos", test))]
fn widget_web_reply(raw: &Value) -> Option<String> {
  // The preview probe returns only its explicit assistant attribution and
  // bounded text. Never accept a transcript or trust a page-supplied route.
  if raw.as_object()?.len() != 2 || raw["role"] != "assistant" { return None; }
  let body = raw["content"].as_str()?;
  if body.len() > 2048 || body.trim().is_empty() || body.chars().count() > 512 { return None; }
  Some(body.to_owned())
}

// This observation never warms a WebView or reads a draft. Use the same identity
// checks as the floating card, additionally excluding signed-out / expired slots.
#[cfg(target_os = "macos")]
impl SessionManager {
  pub(crate) async fn widget_accounts(&self) -> Vec<WidgetAccount> {
    let provider = ProviderId::muse();
    if !resolve_provider(&provider).is_some_and(|p| p.info.enabled) { return vec![]; }
    let locked = self.inner.lock().await;
    let now = now_ms();
    locked.store.accounts.iter().filter_map(|a| {
      if a.provider_id != provider || a.cookie_expires_at_ms.is_some_and(|v| v > 0 && v <= now) {
        return None;
      }
      let key = AccountKey { provider_id: provider.clone(), uuid: a.uuid.clone() };
      if a.auth_state != AuthState::Authenticated || locked.store.profile_cleanup_pending(&key)
        || locked.conflicts.iter().any(|c| c.uuid == a.uuid) { return None; }
      Some(WidgetAccount {
        uuid: a.uuid.clone(), created: a.created_at_ms,
        auth: a.auth_updated_at_ms, expires: a.cookie_expires_at_ms,
      })
    }).collect()
  }

  pub(crate) async fn widget_last_reply(
    &self, app: &tauri::AppHandle, uuid: &str,
  ) -> Option<String> {
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: normalize_uuid(uuid)? };
    let target = {
      let locked = self.inner.lock().await;
      let account = widget_account(&locked, &key)?;
      if Self::uses_native_direct_stage(account) {
        return widget_direct_reply(&locked.store, &key);
      }
      widget_target(&locked, &key, account)?
    };
    let raw = target.read(app, WIDGET_WEB).await?;
    let locked = self.inner.lock().await;
    let account = widget_account(&locked, &key)?;
    if widget_target(&locked, &key, account)? != target { return None; }
    widget_web_reply(&raw)
  }

  pub(crate) async fn widget_pending_reply(&self, uuid: &str) -> bool {
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: uuid.to_owned() };
    let locked = self.inner.lock().await;
    let Some(account) = widget_account(&locked, &key) else { return false };
    if Self::uses_native_direct_stage(account) {
      current_chat(&locked.store, &key).and_then(|c| c.messages.last()).is_some_and(|m|
        matches!(m.status, GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming))
    } else {
      locked.warm_pool.get(&key).is_some_and(|entry| entry.reply_pending_until_ms > now_ms())
    }
  }
}

// Process-local change detector, not an authorization token. Include only this Muse
// and its current topic so activity on a different account cannot cancel a reply.
fn direct_revision(store: &AccountsStoreFile, key: &AccountKey) -> Option<String> {
  use std::collections::hash_map::RandomState;
  use std::hash::{BuildHasher, Hash, Hasher};
  use std::sync::OnceLock;
  static HASHER: OnceLock<RandomState> = OnceLock::new();
  let acc = authenticated(store, key)?;
  if !acc.lightweight_chat { return None; }
  let mut hash = HASHER.get_or_init(RandomState::new).build_hasher();
  (acc.provider_id.as_str(), &acc.uuid, acc.created_at_ms, acc.auth_updated_at_ms).hash(&mut hash);
  if let Some(chat) = current_chat(store, key) {
    // The account badge may still say authenticated after a protocol auth failure.
    if chat.messages.last().is_some_and(|msg|
      msg.status == GroupReplyStatus::NeedsAuth && acc.auth_updated_at_ms <= msg.created_at_ms
    ) { return None; }
    (&chat.active_topic_id, &chat.active_topic_title, &chat.thread_url, chat.messages.len()).hash(&mut hash);
    for msg in &chat.messages {
      if msg.pending_approval.is_some() || matches!(msg.status,
        GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
          | GroupReplyStatus::WaitingApproval)
      {
        return None;
      }
      (&msg.id, &msg.role, &msg.content, msg.created_at_ms, std::mem::discriminant(&msg.status))
        .hash(&mut hash);
    }
  }
  Some(format!("d{:016x}", hash.finish()))
}

fn direct_history(store: &AccountsStoreFile, key: &AccountKey, limit: usize, revision: Option<String>) -> Value {
  // The active topic lives in messages. Never substitute an archive or a different provider.
  let chat = current_chat(store, key);
  let rows = chat.map(|c| c.messages.as_slice()).unwrap_or_default();
  let start = rows.len().saturating_sub(limit);
  let messages: Vec<_> = rows[start..].iter().map(|msg| {
    let kinds: Vec<_> = msg.media.iter().map(|media| media.kind.as_str()).collect();
    json!({ "id": msg.id, "role": role(&msg.role), "content": msg.content,
      "createdAtMs": msg.created_at_ms, "status": msg.status, "attachments": kinds })
  }).collect();
  json!({ "uuid": key.uuid, "source": "direct", "revision": revision,
    "topic": chat.and_then(|c| c.active_topic_title.as_deref()),
    "topicId": chat.and_then(|c| c.active_topic_id.as_deref()), "messages": messages, "truncated": start > 0 })
}

impl SessionManager {
  pub(super) fn muse_card_revision_locked(&self, locked: &InnerState, key: &AccountKey) -> Option<String> {
    if locked.conflicts.iter().any(|conflict| conflict.uuid == key.uuid)
      || Self::has_active_work(locked, key)
      || self.direct_inflight_cancels.lock().ok()?.keys()
        .any(|(provider, uuid, _)| provider == &key.provider_id && uuid == &key.uuid)
    {
      return None;
    }
    direct_revision(&locked.store, key)
  }
}

fn web_history(uuid: &str, raw: &Value, limit: usize) -> Option<Value> {
  // A remote document is not a trusted source of IPC fields.
  let rows = raw.get("messages")?.as_array()?;
  if rows.len() > 80 { return None; }
  let start = rows.len().saturating_sub(limit);
  let mut messages = Vec::with_capacity(rows.len() - start);
  for row in &rows[start..] {
    let speaker = role(row.get("role")?.as_str()?);
    let content = row.get("content")?.as_str()?;
    if content.len() > 64_000 { return None; }
    messages.push(json!({ "role": speaker, "content": content }));
  }
  let truncated = raw.get("truncated")?.as_bool()? || start > 0;
  Some(json!({ "uuid": uuid, "source": "web", "topic": null, "topicId": null,
    "messages": messages, "truncated": truncated }))
}

fn verified_page(url: &Url) -> bool {
  url.username().is_empty() && url.password().is_none()
    && resolve_provider(&ProviderId::muse()).is_some_and(|spec| is_verified_callback_origin(&spec, url))
}

#[derive(PartialEq, Eq, Hash)]
struct WebTarget {
  label: String,
  instance: u64,
  generation: u64,
  authenticated_at: u64,
}

fn web_target(locked: &InnerState, key: &AccountKey, account: &AccountRecord) -> Option<WebTarget> {
  let view = locked.warm_pool.get(key)?;
  if account.lightweight_chat || &view.account_key != key || !view.profile_verified || !view.paint_ready
    || !view.alive_flag.load(Ordering::Acquire) || locked.account_page_errors.contains_key(key)
    || locked.in_flight_group_members.get(key).copied().unwrap_or(0) > 0
    || locked.in_flight_protocol_muse.get(key).copied().unwrap_or(0) > 0
    || locked.group_member_locks.get(key).is_some_and(|lock| lock.try_lock().is_err())
    || locked.store.local_team_tasks.iter().any(|task| {
      let owner = task.origin.owner() == Some(key) || task.commander.as_ref() == Some(key);
      task.members.iter().any(|member| (owner || &member.key == key) && matches!(member.status,
        GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
          | GroupReplyStatus::WaitingApproval))
    })
  {
    return None;
  }
  Some(WebTarget {
    label: view.webview_label.clone(),
    instance: view.view_instance_id,
    generation: view.load_gen.load(Ordering::Acquire),
    authenticated_at: account.auth_updated_at_ms,
  })
}

impl WebTarget {
  // The manager lock must be released during the callback. Callers also
  // recheck the login, WebView instance and navigation under that lock.
  async fn read(&self, app: &tauri::AppHandle, script: &'static str) -> Option<Value> {
    let view = app.get_webview(&self.label)?;
    let url = view.url().ok().filter(verified_page)?;
    if view.window().label() != "main" { return None; }
    let raw = SessionManager::eval_json_callback(&view, script).await?;
    if view.window().label() != "main" || view.url().ok().as_ref() != Some(&url) { return None; }
    Some(raw)
  }

  // Bind the editor index and change detector to the account, WebView,
  // navigation and login before offering a reply.
  fn revision(&self, uuid: &str, raw: &Value) -> Option<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if !raw.get("canSend")?.as_bool()? { return None; }
    let page = raw.get("revision")?.as_str()?;
    if !page.starts_with('e') || page.len() > 48 || !page.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') {
      return None;
    }
    let mut hash = DefaultHasher::new();
    (uuid, self, page).hash(&mut hash);
    Some(format!("w{:016x}", hash.finish()))
  }
}

fn reply_script(page_revision: &str, text: &str) -> Result<String, String> {
  let encoded = |s: &str| serde_json::to_string(s).map_err(|_| "invalid".to_string());
  Ok(format!("{}(() => (\n{}\n), {}, {})",
    include_str!("muse_card_web_send.js"), CARD_WEB,
    encoded(page_revision)?, encoded(text)?))
}

impl SessionManager {
  pub(crate) async fn muse_card_history(
    &self, app: &tauri::AppHandle, uuid: &str, limit: usize,
  ) -> Result<Value, String> {
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: normalize_uuid(uuid).ok_or("无效的 Muse 账号")?,
    };
    let limit = limit.min(MAX_MESSAGES);
    let unavailable = || empty(&key.uuid, "unloaded");
    let target = {
      let locked = self.inner.lock().await;
      let Some(acc) = verified_account(&locked, &key) else {
        return Ok(empty(&key.uuid, "offline"));
      };
      if Self::uses_native_direct_stage(acc) {
        let revision = self.muse_card_revision_locked(&locked, &key);
        return Ok(direct_history(&locked.store, &key, limit, revision));
      }
      let Some(target) = web_target(&locked, &key, acc) else { return Ok(unavailable()) };
      target
    };

    let result = target.read(app, CARD_WEB).await;
    {
      let locked = self.inner.lock().await;
      let Some(acc) = verified_account(&locked, &key) else {
        return Ok(empty(&key.uuid, "offline"));
      };
      if web_target(&locked, &key, acc).as_ref() != Some(&target) {
        return Ok(unavailable());
      }
    }
    let Some(raw) = result else { return Ok(unavailable()) };
    let Some(mut history) = web_history(&key.uuid, &raw, limit) else { return Ok(unavailable()) };
    history["revision"] = json!(target.revision(&key.uuid, &raw));
    history["allowChoices"] = json!(raw["allowChoices"].as_bool().unwrap_or(false));
    Ok(history)
  }

  pub(crate) async fn send_muse_card_web(
    &self, app: &tauri::AppHandle, uuid: &str, revision: &str, text: &str,
  ) -> Result<(), String> {
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: normalize_uuid(uuid).ok_or("invalid")?,
    };
    let target = {
      let locked = self.inner.lock().await;
      let account = verified_account(&locked, &key).ok_or("unavailable")?;
      web_target(&locked, &key, account).ok_or("unavailable")?
    };
    let view = app.get_webview(&target.label).ok_or("unavailable")?;
    let url = view.url().ok().filter(verified_page).ok_or("unavailable")?;
    if view.window().label() != "main" { return Err("unavailable".into()); }
    let raw = Self::eval_json_callback(&view, CARD_WEB).await.ok_or("stale")?;
    if target.revision(&key.uuid, &raw).as_deref() != Some(revision) { return Err("stale".into()); }
    let script = reply_script(raw["revision"].as_str().ok_or("stale")?, text)?;
    // Prevent another desktop/group operation from competing for this composer.
    let _guard = {
      let mut locked = self.inner.lock().await;
      let account = verified_account(&locked, &key).ok_or("unavailable")?;
      if web_target(&locked, &key, account).as_ref() != Some(&target) || Self::has_active_work(&locked, &key) {
        return Err("stale".into());
      }
      locked.group_member_locks.entry(key).or_default().clone().try_lock_owned().map_err(|_| "busy")?
    };
    if view.window().label() != "main" || view.url().ok().as_ref() != Some(&url) {
      return Err("stale".into());
    }
    // The synchronous script checks the document, visible turn, draft and exact
    // controls again. A missing callback after a click must never trigger retries.
    let result = Self::eval_json_callback(&view, &script).await;
    match result.as_ref().and_then(|v| v["sent"].as_bool()) {
      Some(true) => Ok(()),
      Some(false) if result.is_some_and(|v| v["draft"] == true) => Err("draft".into()),
      Some(false) => Err("stale".into()),
      None => Err("uncertain".into()),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn key() -> AccountKey {
    AccountKey { provider_id: ProviderId::muse(), uuid: "a".into() }
  }

  fn direct_store() -> AccountsStoreFile {
    let mut store = AccountsStoreFile::default();
    store.accounts.push(serde_json::from_value(json!({
      "providerId":"muse","uuid":"a","alias":"Muse","createdAtMs":1,
      "authState":"authenticated","authUpdatedAtMs":2,"lightweightChat":true
    })).unwrap());
    store
  }

  #[tokio::test]
  async fn card_prewarm_rechecks_web_mode_identity_and_foreground_slot() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-card-{}", Uuid::new_v4())));
    let mut state = mgr.inner.lock().await;
    let key = key();
    state.store = direct_store();
    let allowed = |state: &InnerState, requested: &AccountRecord| {
      mgr.can_prewarm_muse_card_locked(state, &key, requested)
    };
    assert!(!allowed(&state, &state.store.accounts[0]));
    state.store.accounts[0].lightweight_chat = false;
    state.store.accounts[0].keep_ready = true;
    let requested = state.store.accounts[0].clone();
    assert!(allowed(&state, &requested));
    state.store.accounts[0].auth_updated_at_ms += 1;
    assert!(!allowed(&state, &requested));
    state.store.accounts[0] = requested.clone();
    state.store.pending_login_clear.push(key.clone());
    assert!(!allowed(&state, &requested));
    state.store.pending_login_clear.clear();
    let other = AccountKey { provider_id: ProviderId::muse(), uuid: "b".into() };
    state.active_slot = Some(ActiveSessionSlot {
      account_key: other.clone(), view_instance_id: 2, switch_seq: 2, committed: false,
    });
    assert!(!allowed(&state, &requested));
    state.active_slot.as_mut().unwrap().committed = true;
    state.store.settings.isolate_same_proxy_keep_alive = true;
    assert!(!allowed(&state, &requested));
    assert_eq!(state.active_slot.as_ref().unwrap().account_key, other);
    assert!(state.warm_pool.is_empty());
  }

  #[test]
  fn direct_revision_accepts_empty_chat_and_invalidates_duplicate_sends() {
    let mut store = direct_store();
    let key = key();
    let first = direct_revision(&store, &key).unwrap();
    let history = direct_history(&store, &key, 60, Some(first.clone()));
    assert_eq!(history["revision"], first);
    assert_eq!(history["messages"], json!([]));
    // Model the two rows appended under the send lock, before dispatch starts.
    store.cue_direct_chats.push(serde_json::from_value(json!({
      "providerId":"muse","accountUuid":"a","messages":[
        {"id":"q","role":"user","content":"hello"},
        {"id":"r","role":"assistant","status":"sending"}
      ]
    })).unwrap());
    for status in [GroupReplyStatus::Sending, GroupReplyStatus::Queued,
        GroupReplyStatus::Streaming, GroupReplyStatus::WaitingApproval] {
      store.cue_direct_chats[0].messages[1].status = status;
      assert_eq!(direct_revision(&store, &key), None);
    }
    store.cue_direct_chats[0].messages[1].status = GroupReplyStatus::NeedsAuth;
    store.cue_direct_chats[0].messages[1].created_at_ms = 4;
    assert_eq!(direct_revision(&store, &key), None);
    store.accounts[0].auth_updated_at_ms = 5;
    assert!(direct_revision(&store, &key).is_some());
    store.cue_direct_chats[0].messages[1].status = GroupReplyStatus::Done;
    assert_ne!(direct_revision(&store, &key).unwrap(), first);
    store.cue_direct_chats[0].messages[1].pending_approval = Some(serde_json::from_value(json!({
      "provider":"muse","approvalId":"a1","summary":"pending"
    })).unwrap());
    assert_eq!(direct_revision(&store, &key), None);
  }

  #[test]
  fn direct_revision_binds_login_account_topic_and_latest_reply() {
    let mut store = direct_store();
    let key = key();
    store.cue_direct_chats = serde_json::from_value(json!([
      {"providerId":"muse","accountUuid":"a","activeTopicId":"t1",
        "messages":[{"id":"r","role":"assistant","content":"one"}]},
      {"providerId":"muse","accountUuid":"b"}
    ])).unwrap();
    let revision = |s: &AccountsStoreFile| direct_revision(s, &key).unwrap();
    let original = revision(&store);
    store.cue_direct_chats[1].active_topic_id = Some("unrelated".into());
    assert_eq!(revision(&store), original);
    store.cue_direct_chats[0].messages[0].content = "two".into();
    let edited = revision(&store);
    assert_ne!(edited, original);
    store.cue_direct_chats[0].messages[0].status = GroupReplyStatus::Error;
    let failed = revision(&store);
    assert_ne!(failed, edited);
    store.cue_direct_chats[0].active_topic_id = Some("t2".into());
    let switched = revision(&store);
    assert_ne!(switched, failed);
    store.accounts[0].auth_updated_at_ms += 1;
    assert_ne!(revision(&store), switched);
    store.accounts[0].lightweight_chat = false;
    assert_eq!(direct_revision(&store, &key), None);
    store.accounts[0].lightweight_chat = true;
    store.pending_login_clear.push(key.clone());
    assert_eq!(direct_revision(&store, &key), None);
    store.pending_login_clear.clear();
    store.accounts[0].auth_state = AuthState::LoggedOut;
    assert_eq!(direct_revision(&store, &key), None);
  }

  #[test]
  fn logged_out_unknown_and_pending_profiles_are_not_readable() {
    let mut store = AccountsStoreFile::default();
    let key = key();
    store.accounts.push(serde_json::from_value(json!({
      "providerId":"muse", "uuid":"a", "alias":"Muse", "createdAtMs":1
    })).unwrap());
    assert!(authenticated(&store, &key).is_none());
    store.accounts[0].auth_state = AuthState::LoggedOut;
    assert!(authenticated(&store, &key).is_none());
    store.accounts[0].auth_state = AuthState::Authenticated;
    assert!(authenticated(&store, &key).is_some());
    store.pending_login_clear.push(key.clone());
    assert!(authenticated(&store, &key).is_none());
    store.pending_login_clear.clear();
    store.pending_cleanup.push(key.clone());
    assert!(authenticated(&store, &key).is_none());
  }

  #[test]
  fn direct_uses_only_the_selected_muse_and_current_topic() {
    let mut store = AccountsStoreFile::default();
    store.cue_direct_chats = serde_json::from_value(json!([
      {"accountUuid":"a", "messages":[{"id":"legacy", "role":"user"}]},
      {"providerId":"hark", "accountUuid":"a", "messages":[{"id":"other", "role":"user"}]},
      {"providerId":"muse", "accountUuid":"b", "messages":[{"id":"b", "role":"user"}]},
      {"providerId":"muse", "accountUuid":"a", "activeTopicTitle":"Current", "activeTopicId":"t",
        "archivedTopics":[{"id":"previous","title":"Previous","messages":[{"id":"old","role":"user"}]}],
        "messages":[
          {"id":"first", "role":"user", "content":"older"},
          {"id":"last", "role":"assistant", "content":"answer", "createdAtMs":7, "status":"waiting_approval",
           "error":"not for the card", "media":[{"kind":"image","url":"private","localPath":"private"}]}
        ]}
    ])).unwrap();
    assert_eq!(direct_history(&store, &key(), 1, None), json!({
      "uuid":"a", "source":"direct", "topic":"Current", "topicId":"t", "truncated":true, "revision":null,
      "messages":[{"id":"last","role":"assistant","content":"answer","createdAtMs":7,
        "status":"waiting_approval","attachments":["image"]}]
    }));
    store.cue_direct_chats[3].messages.clear();
    assert_eq!(direct_history(&store, &key(), 60, None)["messages"], json!([]));
  }

  #[test]
  fn widget_accepts_only_an_attributed_preview_not_a_transcript() {
    let valid = json!({"role":"assistant","content":"普通回复"});
    assert_eq!(widget_web_reply(&valid).as_deref(), Some("普通回复"));
    for bad in [
      Value::Null, json!({"role":"user","content":"问题"}),
      json!({"role":"assistant","content":"  "}),
      json!({"role":"assistant","content":"好".repeat(513)}),
      json!({"messages":[valid], "allowChoices":true}),
      json!({"role":"assistant","content":"答","status":"streaming"}),
      json!({"role":"assistant","content":"答","uuid":"b"}),
    ] {
      assert_eq!(widget_web_reply(&bad), None);
    }
  }

  #[test]
  fn widget_direct_only_reads_the_selected_current_completed_tail() {
    let mut store = direct_store();
    let key = key();
    let reply = json!({"id":"last","role":"assistant","status":"done","sender":key,"content":"新回复"});
    store.cue_direct_chats = serde_json::from_value(json!([
      {"providerId":"muse","accountUuid":"b","messages":[{"id":"b","role":"assistant","content":"其他账号"}]},
      {"providerId":"hark","accountUuid":"a","messages":[{"id":"c","role":"assistant","content":"其他服务"}]},
      {"providerId":"muse","accountUuid":"a","activeTopicId":"current",
       "archivedTopics":[{"id":"before","title":"Previous","messages":[{"id":"d","role":"assistant","content":"已归档"}]}],
       "messages":[{"id":"first","role":"assistant","content":"旧回复"}, reply]}
    ])).unwrap();
    assert_eq!(widget_direct_reply(&store, &key).as_deref(), Some("新回复"));
    for (name, value) in [
      ("role", json!("user")), ("content", json!("")), ("status", json!("sending")),
      ("status", json!("streaming")), ("status", json!("waiting_approval")), ("status", json!("error")),
      ("pendingApproval", json!({"provider":"muse","approvalId":"pending","summary":"待确认"})),
      ("sender", json!({"providerId":"muse","uuid":"b"})),
    ] {
      let mut changed = reply.clone();
      changed[name] = value;
      store.cue_direct_chats[2].messages[1] = serde_json::from_value(changed).unwrap();
      assert_eq!(widget_direct_reply(&store, &key), None);
    }
    store.cue_direct_chats[2].messages.clear();
    assert_eq!(widget_direct_reply(&store, &key), None);
  }

  #[test]
  fn web_reply_is_bound_to_the_login_and_webview_instance() {
    let mut target = WebTarget { label: "a".into(), instance: 7, generation: 8, authenticated_at: 9 };
    let raw = json!({"canSend":true,"revision":"e0.3.12ab"});
    let id = target.revision("a", &raw).unwrap();
    assert_ne!(target.revision("b", &raw).unwrap(), id);
    target.generation += 1;
    assert_ne!(target.revision("a", &raw).unwrap(), id);
    target.generation -= 1;
    target.authenticated_at += 1;
    assert_ne!(target.revision("a", &raw).unwrap(), id);
    assert_eq!(target.revision("a", &json!({"canSend":false,"revision":"e0.3.12ab"})), None);
    assert_eq!(target.revision("a", &json!({"canSend":true,"revision":"e()" })), None);
    assert!(reply_script("e0.3.12ab", "test \" ;").unwrap().ends_with(r#""e0.3.12ab", "test \" ;")"#));
  }

  #[test]
  fn web_projection_fails_closed_and_never_forwards_other_fields() {
    assert!(verified_page(&Url::parse("https://muse.ai/chat/1").unwrap()));
    assert!(verified_page(&Url::parse("https://www.muse.ai/").unwrap()));
    for raw in ["http://muse.ai/", "https://muse.ai.invalid/", "https://user@muse.ai/",
        "https://muse.ai:3000/", "https://www.facebook.com/"] {
      assert!(!verified_page(&Url::parse(raw).unwrap()));
    }
    let raw = json!({"messages":[
      {"role":"user","content":"first"},
      {"role":"other","content":"last","href":"private"}
    ],"truncated":false,"url":"private"});
    assert_eq!(web_history("a", &raw, 1), Some(json!({
      "uuid":"a","source":"web","topic":null,"topicId":null,"truncated":true,
      "messages":[{"role":"unknown","content":"last"}]
    })));
    assert!(web_history("a", &json!({"messages":[{"role":"user","content":{}}],"truncated":false}), 1).is_none());
  }
}
