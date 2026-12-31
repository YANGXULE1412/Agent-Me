use super::{AppHandle, Arc, AuthState, InnerState, Manager, SessionManager, Url, Uuid};
use crate::builtin_browser::{
  eval_webview_json, wait_for_webview_ready, BuiltinBrowserState, MuseBrowserPluginStatus,
  MuseShareRequest, MuseTabActivity, MuseTabPhase,
};
use crate::storage::{
  is_valid_muse_plugin_secret, normalize_muse_plugin_relay_mode, MuseBrowserPluginConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::Instant;

pub const MAX_TAKEOVER_RECENT_STEPS: usize = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuseTakeoverState {
  pub takeover_paused: bool,
  pub needs_fresh_observe: bool,
  pub recent_steps: Vec<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_diagnostic: Option<crate::protocol_muse::MuseConnectDiagnostic>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub active_proxy_label: Option<String>,
}

static MUSE_TAKEOVER_STATES: OnceLock<StdMutex<HashMap<String, MuseTakeoverState>>> =
  OnceLock::new();

fn sanitize_takeover_step(raw: &str) -> String {
  let redacted = super::redact_proxy_credentials_in_text(raw);
  let collapsed = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
  let mut out = collapsed;
  for marker in ["Bearer ", "cookie=", "Cookie:", "token="] {
    if let Some(pos) = out.find(marker) {
      out.truncate(pos);
      out.push_str("[REDACTED]");
    }
  }
  out.trim().chars().take(180).collect()
}

fn push_takeover_step_locked(state: &mut MuseTakeoverState, raw: &str) {
  let clean = sanitize_takeover_step(raw);
  if clean.is_empty() {
    return;
  }
  if state.recent_steps.len() >= MAX_TAKEOVER_RECENT_STEPS {
    let overflow = state.recent_steps.len() + 1 - MAX_TAKEOVER_RECENT_STEPS;
    state.recent_steps.drain(0..overflow);
  }
  state.recent_steps.push(clean);
}

#[allow(dead_code)]
pub fn pause_muse_browser_for_takeover(account_uuid: &str) {
  let key = account_uuid.trim();
  if key.is_empty() {
    return;
  }
  let map = MUSE_TAKEOVER_STATES.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(mut guard) = map.lock() {
    let entry = guard.entry(key.to_string()).or_default();
    entry.takeover_paused = true;
    push_takeover_step_locked(entry, "用户接管：已暂停 Muse 自动操作");
  }
}

#[allow(dead_code)]
pub fn resume_muse_browser_after_takeover(account_uuid: &str) {
  let key = account_uuid.trim();
  if key.is_empty() {
    return;
  }
  let map = MUSE_TAKEOVER_STATES.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(mut guard) = map.lock() {
    let entry = guard.entry(key.to_string()).or_default();
    entry.takeover_paused = false;
    entry.needs_fresh_observe = true;
    push_takeover_step_locked(entry, "用户交还控制权：恢复前将重新截图核验页面");
  }
}

#[allow(dead_code)]
pub fn is_muse_browser_takeover_paused(account_uuid: &str) -> bool {
  let key = account_uuid.trim();
  if key.is_empty() {
    return false;
  }
  let Some(map) = MUSE_TAKEOVER_STATES.get() else {
    return false;
  };
  map
    .lock()
    .ok()
    .and_then(|g| g.get(key).map(|s| s.takeover_paused))
    .unwrap_or(false)
}

#[allow(dead_code)]
pub fn muse_browser_needs_fresh_observe(account_uuid: &str) -> bool {
  let key = account_uuid.trim();
  if key.is_empty() {
    return false;
  }
  let Some(map) = MUSE_TAKEOVER_STATES.get() else {
    return false;
  };
  map
    .lock()
    .ok()
    .and_then(|g| g.get(key).map(|s| s.needs_fresh_observe))
    .unwrap_or(false)
}

#[allow(dead_code)]
pub fn mark_muse_browser_fresh_observe_done(account_uuid: &str) {
  let key = account_uuid.trim();
  if key.is_empty() {
    return;
  }
  if let Some(map) = MUSE_TAKEOVER_STATES.get() {
    if let Ok(mut guard) = map.lock() {
      if let Some(entry) = guard.get_mut(key) {
        entry.needs_fresh_observe = false;
      }
    }
  }
}

#[allow(dead_code)]
pub fn record_muse_browser_step(account_uuid: &str, raw_step: &str) {
  let key = account_uuid.trim();
  if key.is_empty() {
    return;
  }
  let map = MUSE_TAKEOVER_STATES.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(mut guard) = map.lock() {
    let entry = guard.entry(key.to_string()).or_default();
    push_takeover_step_locked(entry, raw_step);
  }
}

#[allow(dead_code)]
pub fn record_muse_connect_diagnostic(
  account_uuid: &str,
  diag: Option<crate::protocol_muse::MuseConnectDiagnostic>,
  active_proxy_label: Option<String>,
) {
  let key = account_uuid.trim();
  if key.is_empty() {
    return;
  }
  let map = MUSE_TAKEOVER_STATES.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(mut guard) = map.lock() {
    let entry = guard.entry(key.to_string()).or_default();
    entry.last_diagnostic = diag;
    if let Some(lbl) = active_proxy_label {
      entry.active_proxy_label = Some(lbl);
    }
  }
}

#[allow(dead_code)]
pub fn get_muse_takeover_state(account_uuid: &str) -> MuseTakeoverState {
  let key = account_uuid.trim();
  if key.is_empty() {
    return MuseTakeoverState::default();
  }
  let Some(map) = MUSE_TAKEOVER_STATES.get() else {
    return MuseTakeoverState::default();
  };
  map
    .lock()
    .ok()
    .and_then(|g| g.get(key).cloned())
    .unwrap_or_default()
}

#[cfg(test)]
fn clear_muse_takeover_state(account_uuid: &str) {
  if let Some(map) = MUSE_TAKEOVER_STATES.get() {
    if let Ok(mut guard) = map.lock() {
      guard.remove(account_uuid.trim());
    }
  }
}

impl SessionManager {
  #[allow(dead_code)]
  pub fn pause_muse_browser_for_takeover(account_uuid: &str) {
    pause_muse_browser_for_takeover(account_uuid);
  }

  #[allow(dead_code)]
  pub fn resume_muse_browser_after_takeover(account_uuid: &str) {
    resume_muse_browser_after_takeover(account_uuid);
  }

  pub fn is_muse_browser_takeover_paused(account_uuid: &str) -> bool {
    is_muse_browser_takeover_paused(account_uuid)
  }

  pub fn muse_browser_needs_fresh_observe(account_uuid: &str) -> bool {
    muse_browser_needs_fresh_observe(account_uuid)
  }

  pub fn mark_muse_browser_fresh_observe_done(account_uuid: &str) {
    mark_muse_browser_fresh_observe_done(account_uuid);
  }

  pub fn record_muse_browser_step(account_uuid: &str, raw_step: &str) {
    record_muse_browser_step(account_uuid, raw_step);
  }

  pub fn record_muse_connect_diagnostic(
    account_uuid: &str,
    diag: Option<crate::protocol_muse::MuseConnectDiagnostic>,
    active_proxy_label: Option<String>,
  ) {
    record_muse_connect_diagnostic(account_uuid, diag, active_proxy_label);
  }

  #[allow(dead_code)]
  pub fn get_muse_takeover_state_json(account_uuid: &str) -> Value {
    serde_json::to_value(get_muse_takeover_state(account_uuid)).unwrap_or_else(|_| json!({}))
  }
}

const PAGE: &str = include_str!("../muse_browser_page.js");
const ENDED: &str = "当前标签页的共享已结束";

#[derive(Default)]
pub(super) struct MusePluginRuntimeStatusState {
  pub last_activity: Option<String>,
  native_errors: BTreeMap<String, String>,
  pub caller_tabs: HashMap<String, Vec<String>>,
  pub caller_active_tab: HashMap<String, String>,
  pub tab_last_used_ms: HashMap<String, u64>,
  pub tab_activities: BTreeMap<String, MuseTabActivity>,
  activity_seq: u64,
  pub observations: HashMap<String, (String, String)>,
  pub native_bridges: HashMap<String, watch::Sender<bool>>,
  pub native_connected_uuids: HashSet<String>,
}

impl MusePluginRuntimeStatusState {
  pub(super) fn track_tab(&mut self, caller: &str, tab: &str, action: &str, phase: MuseTabPhase) -> Option<u64> {
    let account = caller.strip_prefix("muse:")?;
    if !self.native_bridges.contains_key(account)
      || !self.caller_tabs.get(caller).is_some_and(|tabs| tabs.iter().any(|id| id == tab))
    {
      return None;
    }
    self.activity_seq = self.activity_seq.wrapping_add(1);
    let now = super::now_ms();
    self.tab_last_used_ms.insert(tab.to_owned(), now);
    self.tab_activities.insert(tab.to_owned(), MuseTabActivity {
      account_uuid: account.to_owned(),
      tab_id: tab.to_owned(),
      action: action.to_owned(),
      phase,
      sequence: self.activity_seq,
      updated_at_ms: now,
    });
    Some(self.activity_seq)
  }

  fn finish_tab(&mut self, tab: &str, seq: u64, phase: MuseTabPhase) -> bool {
    let Some(activity) = self.tab_activities.get_mut(tab) else { return false };
    if activity.sequence != seq || activity.phase != MuseTabPhase::Running {
      return false;
    }
    activity.phase = phase;
    activity.updated_at_ms = super::now_ms();
    true
  }

  pub(super) fn account_running(&self, uuid: &str, now: u64) -> bool {
    self.tab_activities.values().any(|a| a.account_uuid == uuid && a.phase == MuseTabPhase::Running
      && now.saturating_sub(a.updated_at_ms) < 30_000)
  }

  fn is_current_bridge(&self, account: &str, receiver: &watch::Receiver<bool>) -> bool {
    self.native_bridges.get(account).is_some_and(|tx| receiver.same_channel(&tx.subscribe()))
  }

  fn update_connection(
    &mut self,
    account: &str,
    receiver: &watch::Receiver<bool>,
    connected: bool,
    error: Option<&str>,
  ) -> bool {
    if !self.is_current_bridge(account, receiver) {
      return false;
    }
    let issue = error.filter(|s| !connected && !s.trim().is_empty()).map(native_connection_issue);
    if connected == self.native_connected_uuids.contains(account)
      && issue == self.native_errors.get(account).map(String::as_str)
    {
      return false;
    }
    if connected {
      self.native_connected_uuids.insert(account.to_owned());
    } else {
      self.native_connected_uuids.remove(account);
      for activity in self.tab_activities.values_mut() {
        if activity.account_uuid == account && activity.phase == MuseTabPhase::Running {
          activity.phase = MuseTabPhase::Unconfirmed;
          activity.updated_at_ms = super::now_ms();
        }
      }
    }
    if let Some(reason) = issue {
      self.native_errors.insert(account.to_owned(), reason.to_owned());
    } else {
      self.native_errors.remove(account);
    }
    true
  }

  pub(super) fn stop_bridge(&mut self, account: &str) {
    self.tab_activities.retain(|_, a| a.account_uuid != account);
    if let Some(tx) = self.native_bridges.remove(account) {
      let _ = tx.send(true);
    }
    self.native_connected_uuids.remove(account);
    self.native_errors.remove(account);
  }

  fn stop_all(&mut self) {
    self.tab_activities.clear();
    for (_, tx) in self.native_bridges.drain() {
      let _ = tx.send(true);
    }
    self.native_connected_uuids.clear();
    self.native_errors.clear();
  }

  fn restart_existing(&mut self, account: &str, route_changed: bool) -> Option<watch::Receiver<bool>> {
    if !self.native_bridges.contains_key(account) || (!route_changed && !self.native_errors.contains_key(account)) {
      return None;
    }
    self.stop_bridge(account);
    let (tx, rx) = watch::channel(false);
    self.native_bridges.insert(account.to_owned(), tx);
    Some(rx)
  }
}

// Only send a fixed reason to the UI. Transport errors may include full request URLs.
fn native_connection_issue(error: &str) -> &'static str {
  let lower = error.to_ascii_lowercase();
  if lower.contains("代理认证") || lower.contains("proxy authentication") || lower.contains("http 407") {
    "代理认证失败"
  } else if lower.contains("tunnel") || lower.contains("代理隧道") {
    "代理隧道不可用"
  } else if lower.contains("unexpected eof") || lower.contains("handshake") || lower.contains("握手") {
    "节点握手断连"
  } else if lower.contains("超时") || lower.contains("timeout") || lower.contains("timed out") {
    "连接超时"
  } else if lower.contains("页面确认") {
    "需要页面确认"
  } else if lower.contains("登录") {
    "请检查登录状态"
  } else if lower.contains("代理") || lower.contains("节点") {
    "代理连接异常"
  } else {
    "连接失败"
  }
}

pub(super) struct BrowserShare {
  pub(super) id: String,
  account: String,
  instance: u64,
  switch_seq: u64,
  tabs: HashMap<String, String>,
  members: HashSet<String>,
  background: bool,
  allow_all_muse: bool,
  persistent_background: bool,
  muse_active_tab_id: Option<String>,
  deadline: Option<Instant>,
  cancel: watch::Sender<bool>,
  connected: bool,
}

impl BrowserShare {
  fn foreground(&self, state: &InnerState) -> bool {
    state.selected_provider_id.is_muse()
      && state.active_slot.as_ref().is_some_and(|slot| {
        slot.committed
          && slot.account_key.provider_id.is_muse()
          && slot.account_key.uuid == self.account
          && slot.view_instance_id == self.instance
          && slot.switch_seq == self.switch_seq
      })
  }

  fn current_label<'a>(&'a self, state: &InnerState) -> Option<&'a String> {
    if self.persistent_background {
      if let Some(ref muse_tid) = self.muse_active_tab_id {
        if let Some(lbl) = self.tabs.get(muse_tid) {
          if state
            .builtin_browser_tabs
            .iter()
            .any(|tab| &tab.id == muse_tid && &tab.label == lbl)
          {
            return Some(lbl);
          }
        }
      }
      if let Some(active_id) = state.builtin_browser_active_tab_id.as_ref() {
        if let Some(lbl) = self.tabs.get(active_id) {
          if state
            .builtin_browser_tabs
            .iter()
            .any(|tab| &tab.id == active_id && &tab.label == lbl)
          {
            return Some(lbl);
          }
        }
      }
      return self.tabs.iter().find_map(|(tid, lbl)| {
        state
          .builtin_browser_tabs
          .iter()
          .any(|tab| &tab.id == tid && &tab.label == lbl)
          .then_some(lbl)
      });
    }
    let id = state.builtin_browser_active_tab_id.as_ref()?;
    let label = self.tabs.get(id)?;
    state
      .builtin_browser_tabs
      .iter()
      .any(|tab| &tab.id == id && &tab.label == label)
      .then_some(label)
  }

  fn active(&self, state: &InnerState) -> bool {
    if *self.cancel.borrow()
      || self.deadline.is_some_and(|d| Instant::now() >= d)
      || state.builtin_browser_proxy_blocked_error.is_some()
    {
      return false;
    }
    if self.persistent_background {
      return any_muse_authenticated(state)
        && (self.allow_all_muse || authenticated(state, &self.account));
    }
    state.builtin_browser_visible
      && state.builtin_browser_rect.is_some()
      && !state.modal_active
      && authenticated(state, &self.account)
      && (self.background || self.foreground(state))
      && self.current_label(state).is_some()
  }

  fn caller<'a>(&'a self, state: &InnerState, actor: Option<&'a str>) -> Result<&'a str, String> {
    if self.allow_all_muse {
      if !any_muse_authenticated(state) {
        return Err("请先登录至少一个 Muse 账号".into());
      }
      return match actor.map(str::trim).filter(|s| !s.is_empty()) {
        Some(uuid_actor) => {
          if authenticated(state, uuid_actor) || uuid_actor == "builtin_muse" {
            Ok(uuid_actor)
          } else {
            Err("该 Muse 账号未登录或已下线".into())
          }
        }
        None => Ok("builtin_muse"),
      };
    }
    let actor = match (actor, self.background) {
      (Some(actor), _) => actor,
      (None, false) => &self.account,
      (None, true) => return Err("请求缺少已配对的 Muse 账号".into()),
    };
    if self.members.contains(actor) && authenticated(state, actor) {
      Ok(actor)
    } else {
      Err("此 Muse 账号未获当前浏览器的授权".into())
    }
  }
}

fn authenticated(state: &InnerState, account: &str) -> bool {
  state.store.accounts.iter().any(|a| {
    a.provider_id.is_muse() && a.uuid == account && a.auth_state == AuthState::Authenticated
  })
}

fn any_muse_authenticated(state: &InnerState) -> bool {
  state
    .store
    .accounts
    .iter()
    .any(|a| a.provider_id.is_muse() && a.auth_state == AuthState::Authenticated)
}

fn count_authenticated_muse(state: &InnerState) -> usize {
  state
    .store
    .accounts
    .iter()
    .filter(|a| a.provider_id.is_muse() && a.auth_state == AuthState::Authenticated)
    .count()
}

pub(crate) fn build_search_url(query: &str, engine: Option<&str>) -> Result<String, String> {
  let clean_q = query.trim();
  if clean_q.is_empty() {
    return Err("搜索关键词不能为空".to_string());
  }
  let encoded: String = url::form_urlencoded::byte_serialize(clean_q.as_bytes()).collect();
  let url = match engine
    .unwrap_or("bing")
    .trim()
    .to_ascii_lowercase()
    .as_str()
  {
    "google" => format!("https://www.google.com/search?q={encoded}"),
    "baidu" => format!("https://www.baidu.com/s?wd={encoded}"),
    "duckduckgo" => format!("https://duckduckgo.com/?q={encoded}"),
    _ => format!("https://www.bing.com/search?q={encoded}"),
  };
  Ok(url)
}

#[derive(Clone)]
struct Relay {
  root: Url,
  key: String,
  client: reqwest::Client,
}

impl Relay {
  fn new(address: &str, key: String) -> Result<Self, String> {
    let mut root = Url::parse(address.trim()).map_err(|_| "中转地址无效")?;
    let loopback = matches!(root.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if root.host().is_none()
      || !(root.scheme() == "https" || (root.scheme() == "http" && loopback))
      || !root.username().is_empty()
      || root.password().is_some()
      || root.query().is_some()
      || root.fragment().is_some()
    {
      return Err("请使用 HTTPS 中转地址，本机测试可使用 HTTP 回环地址".into());
    }
    if !is_valid_muse_plugin_secret(&key) {
      return Err("设备配对密钥格式无效".into());
    }
    root
      .path_segments_mut()
      .map_err(|_| "中转地址无效")?
      .pop_if_empty()
      .push("");
    let client = reqwest::Client::builder()
      .redirect(reqwest::redirect::Policy::none())
      .timeout(Duration::from_secs(15))
      .build()
      .map_err(|_| "无法初始化中转连接")?;
    Ok(Self { root, key, client })
  }

  async fn post(&self, path: &str, body: Value) -> Result<Value, String> {
    let url = self.root.join(path).map_err(|_| "中转地址无效")?;
    let mut response = self
      .client
      .post(url)
      .bearer_auth(&self.key)
      .json(&body)
      .send()
      .await
      .map_err(|_| "中转连接失败，请检查服务地址和网络")?;
    if !response.status().is_success() {
      return Err(
        match response.status().as_u16() {
          401 | 403 => "配对失败，请核对账号和设备配对密钥",
          409 => "中转服务上的共享状态已变化，请稍后重新共享",
          410 => ENDED,
          _ => "中转服务未接受请求",
        }
        .into(),
      );
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "中转响应中断")? {
      if bytes.len() + chunk.len() > 32 * 1024 {
        return Err("中转响应过大".into());
      }
      bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "中转响应格式无效".into())
  }
}

#[derive(Deserialize)]
struct Job {
  id: String,
  action: String,
  args: Value,
  #[serde(default)]
  account: Option<String>,
}

fn extract_poll_jobs(reply: &Value) -> Result<Vec<&Value>, String> {
  if let Some(arr) = reply.get("jobs").and_then(Value::as_array) {
    return Ok(arr.iter().filter(|v| !v.is_null()).collect());
  }
  match reply.get("job") {
    Some(j) if j.is_null() => Ok(Vec::new()),
    Some(j) => Ok(vec![j]),
    None => Err("中转响应缺少指令".into()),
  }
}

fn valid_job_for_mode(job: &Job, read_only: bool) -> bool {
  let Some(args) = job.args.as_object() else {
    return false;
  };
  let arg = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or("");
  if Uuid::parse_str(&job.id).is_err() {
    return false;
  }
  if read_only {
    return match job.action.as_str() {
      "read" | "back" | "list_tabs" => args.is_empty(),
      "navigate" | "open_tab" => {
        args.len() == 1 && !arg("url").is_empty() && shareable_raw(arg("url"))
      }
      "search" => {
        let query_ok = args.get("query").and_then(Value::as_str).is_some_and(|q| {
          let t = q.trim();
          !t.is_empty() && t.chars().count() <= 500
        });
        let engine_ok = args
          .get("engine")
          .is_none_or(|e| matches!(e.as_str(), Some("bing" | "google" | "baidu" | "duckduckgo")));
        let only_allowed_keys = args.keys().all(|k| k == "query" || k == "engine");
        query_ok && engine_ok && only_allowed_keys
      }
      "scroll" => args.len() == 1 && matches!(arg("direction"), "up" | "down"),
      "switch_tab" => {
        args.len() == 1 && valid_tab_id(arg("tab"))
      }
      _ => false,
    };
  }
  if job.action == "read" || job.action == "list_tabs" {
    return args.is_empty();
  }
  if job.action == "open_tab" {
    return args.len() == 1 && !arg("url").is_empty() && shareable_raw(arg("url"));
  }
  if job.action == "switch_tab" {
    return args.len() == 1 && valid_tab_id(arg("tab"));
  }
  if Uuid::parse_str(arg("observation")).is_err() {
    return false;
  }
  let valid_el = |value: &str| {
    value
      .strip_prefix('e')
      .filter(|n| (1..=3).contains(&n.len()) && !n.starts_with('0'))
      .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
  };
  match job.action.as_str() {
    "back" => args.len() == 1,
    "navigate" => args.len() == 2 && !arg("url").is_empty() && shareable_raw(arg("url")),
    "scroll" => args.len() == 2 && matches!(arg("direction"), "up" | "down"),
    "click" | "search" => args.len() == 2 && valid_el(arg("element")),
    "type" => args.len() == 3 && valid_el(arg("element")) && !arg("text").is_empty() && arg("text").chars().count() <= 2000,
    "select" => args.len() == 3 && valid_el(arg("element")) && !arg("option").is_empty() && arg("option").chars().count() <= 160,
    _ => false,
  }
}

#[cfg(test)]
fn valid_job(job: &Job) -> bool {
  valid_job_for_mode(job, false)
}

fn valid_tab_id(raw: &str) -> bool {
  raw
    .strip_prefix("tab_")
    .filter(|n| !n.is_empty() && n.len() <= 20)
    .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
}

fn shareable_raw(raw: &str) -> bool {
  Url::parse(raw).is_ok_and(|url| shareable(&url))
}

fn shareable(url: &Url) -> bool {
  matches!(url.scheme(), "http" | "https")
    && url.username().is_empty()
    && url.password().is_none()
    && url.host_str().is_some_and(|host| {
      !host.starts_with("__maam_") && host != "tauri.localhost" && !host.ends_with(".localhost")
    })
}

impl SessionManager {
  pub(super) fn muse_grant<'a>(
    state: &'a InnerState,
    id: &str,
  ) -> Result<&'a BrowserShare, String> {
    state
      .muse_browser_share
      .as_ref()
      .filter(|share| share.id == id && share.active(state))
      .ok_or_else(|| ENDED.to_string())
  }

  pub(super) fn muse_sharing(state: &InnerState) -> bool {
    state
      .muse_browser_share
      .as_ref()
      .is_some_and(|share| share.active(state))
  }

  pub(super) fn muse_share_connected(state: &InnerState) -> bool {
    state
      .muse_browser_share
      .as_ref()
      .is_some_and(|share| share.active(state) && share.connected)
  }

  pub(super) fn muse_share_connected_for_active_tab(state: &InnerState) -> bool {
    state.muse_browser_share.as_ref().is_some_and(|share| {
      share.active(state)
        && share.connected
        && state
          .builtin_browser_active_tab_id
          .as_deref()
          .is_some_and(|tid| share.tabs.contains_key(tid))
    })
  }

  pub(super) fn muse_persistent_background_sharing(state: &InnerState) -> bool {
    state
      .muse_browser_share
      .as_ref()
      .is_some_and(|share| share.persistent_background && share.active(state))
  }

  pub(super) fn muse_plugin_status_from_locked(locked: &InnerState) -> MuseBrowserPluginStatus {
    let cfg = &locked.store.settings.muse_browser_plugin;
    let rt = &locked.muse_plugin_state;
    let active_muse_tabs = rt
      .caller_tabs
      .values()
      .flat_map(|list| list.iter())
      .filter(|tid| locked.builtin_browser_tabs.iter().any(|t| &t.id == *tid))
      .collect::<HashSet<_>>()
      .len();
    let mut native_connected_uuids: Vec<String> = rt.native_connected_uuids.iter().cloned().collect();
    native_connected_uuids.sort();
    let native_active = cfg.enabled && !rt.native_bridges.is_empty();
    MuseBrowserPluginStatus {
      enabled: cfg.enabled,
      running: native_active || Self::muse_persistent_background_sharing(locked),
      connected: (native_active && !native_connected_uuids.is_empty()) || Self::muse_share_connected(locked),
      read_only: cfg.read_only,
      allow_all_muse_background: cfg.allow_all_muse_background,
      relay_mode: "native_muse".to_string(),
      enrolled_muse_count: count_authenticated_muse(locked),
      active_muse_tabs,
      tab_activities: rt.tab_activities.values().cloned().collect(),
      native_connected_uuids,
      native_errors: rt.native_errors.clone(),
      last_activity: rt.last_activity.clone(),
      last_error: rt.native_errors.values().next().cloned(),
    }
  }

  pub(super) fn revoke_invalid_muse_share(state: &InnerState) {
    if let Some(share) = &state.muse_browser_share {
      if !share.active(state) {
        let _ = share.cancel.send(true);
      }
    }
  }

  #[cfg(desktop)]
  #[cfg_attr(not(windows), allow(dead_code))]
  pub(super) fn migrate_muse_tab_labels_locked(
    state: &mut InnerState,
    migrations: &[(String, String)],
  ) {
    state.muse_plugin_state.observations.retain(|_, (id, _)| {
      !migrations.iter().any(|(migrated_id, _)| migrated_id == id)
    });
    // A replacement webview keeps its tab ID but has a different document.
    for (tab_id, _) in migrations {
      state.muse_plugin_state.tab_activities.remove(tab_id);
    }
    if let Some(share) = state.muse_browser_share.as_mut() {
      for (tab_id, new_label) in migrations {
        if share.tabs.contains_key(tab_id) {
          share.tabs.insert(tab_id.clone(), new_label.clone());
        }
      }
    }
  }

  #[cfg(desktop)]
  pub(super) fn muse_share_active_lease_for_tab_locked(
    state: &InnerState,
    tab_id: &str,
  ) -> Option<(String, bool)> {
    let share = state.muse_browser_share.as_ref()?;
    if !share.active(state) || !share.tabs.contains_key(tab_id) {
      return None;
    }
    Some((share.id.clone(), share.persistent_background))
  }

  pub(super) fn validate_muse_tab_change(
    state: &InnerState,
    id: &str,
    actor: &str,
    tab: Option<&str>,
  ) -> Result<(), String> {
    let grant = Self::muse_grant(state, id)?;
    grant.caller(state, Some(actor))?;
    if !grant.background && !grant.persistent_background {
      return Err("此标签页未授权给 Muse".into());
    }
    if let Some(t) = tab {
      let Some(expected_label) = grant.tabs.get(t) else {
        return Err("此标签页未授权给 Muse".into());
      };
      if !state
        .builtin_browser_tabs
        .iter()
        .any(|bt| bt.id == t && &bt.label == expected_label)
      {
        return Err("目标标签页不存在".into());
      }
    }
    Ok(())
  }

  pub(super) fn add_muse_tab(state: &mut InnerState, id: &str, tab: &str, label: &str) {
    if let Some(grant) = state.muse_browser_share.as_mut().filter(|s| s.id == id) {
      grant.tabs.insert(tab.into(), label.into());
      if grant.persistent_background {
        grant.muse_active_tab_id = Some(tab.to_string());
      }
    }
  }

  pub(super) fn set_muse_active_tab(state: &mut InnerState, id: &str, tab: &str) {
    if let Some(grant) = state.muse_browser_share.as_mut().filter(|s| s.id == id) {
      if let Some(entry) = state.builtin_browser_tabs.iter().find(|t| t.id == tab) {
        if grant.tabs.get(tab) == Some(&entry.label) {
          grant.muse_active_tab_id = Some(entry.id.clone());
        }
      }
    }
  }

  pub(super) fn forget_muse_tab(state: &mut InnerState, tab: &str) {
    if let Some(grant) = state.muse_browser_share.as_mut() {
      grant.tabs.remove(tab);
      if grant.muse_active_tab_id.as_deref() == Some(tab) {
        grant.muse_active_tab_id = grant.tabs.keys().next().cloned();
      }
    }
  }

  fn shared_view(state: &InnerState, app: &AppHandle, id: &str) -> Result<(tauri::Webview, String), String> {
    let grant = Self::muse_grant(state, id)?;
    let lbl = grant.current_label(state).ok_or(ENDED)?.clone();
    let tid = if grant.persistent_background {
      grant
        .muse_active_tab_id
        .as_ref()
        .filter(|t| grant.tabs.get(*t) == Some(&lbl))
        .or_else(|| {
          state
            .builtin_browser_tabs
            .iter()
            .find(|bt| bt.label == lbl)
            .map(|bt| &bt.id)
        })
        .cloned()
        .unwrap_or_else(|| "tab_1".to_string())
    } else {
      state
        .builtin_browser_active_tab_id
        .clone()
        .ok_or(ENDED)?
    };
    let view = app.get_webview(&lbl).ok_or(ENDED)?;
    if !view.url().is_ok_and(|u| shareable(&u)) {
      return Err("此页面无法共享".into());
    }
    Ok((view, tid))
  }

  pub(super) fn select_lru_evictable_muse_tab_locked(
    locked: &InnerState,
    requester_caller: &str,
  ) -> Option<String> {
    let rt = &locked.muse_plugin_state;
    let active_tab_id = locked.builtin_browser_active_tab_id.as_deref();
    let req_tabs: HashSet<&str> = rt
      .caller_tabs
      .get(requester_caller)
      .map(|list| list.iter().map(String::as_str).collect())
      .unwrap_or_default();

    let mut oldest: Option<(u64, &str)> = None;
    for tab in &locked.builtin_browser_tabs {
      if Some(tab.id.as_str()) == active_tab_id || req_tabs.contains(tab.id.as_str()) ||
        rt.tab_activities.get(&tab.id).is_some_and(|a| a.phase == MuseTabPhase::Running
          && super::now_ms().saturating_sub(a.updated_at_ms) < 30_000)
      {
        continue;
      }
      let owned_by_other = rt
        .caller_tabs
        .iter()
        .any(|(caller, list)| caller != requester_caller && list.iter().any(|id| id == &tab.id));
      if owned_by_other {
        let last_used = rt.tab_last_used_ms.get(&tab.id).copied().unwrap_or(0);
        if oldest.is_none_or(|(ts, _)| last_used < ts) {
          oldest = Some((last_used, &tab.id));
        }
      }
    }
    oldest.map(|(_, id)| id.to_owned())
  }

  async fn read_tab_for_muse_plugin(
    self: &Arc<Self>,
    app: &AppHandle,
    actor: &str,
    read_only: bool,
    view: &tauri::Webview,
    tab_id: &str,
  ) -> Result<String, String> {
    if !view.url().is_ok_and(|u| shareable(&u)) {
      return Err("当前标签页不是可读取的 HTTP/HTTPS 网页".to_string());
    }
    let next = Uuid::new_v4().to_string();
    let previous = {
      let locked = self.inner.lock().await;
      locked
        .muse_plugin_state
        .observations
        .get(actor)
        .map(|(_, seen)| seen.clone())
    };
    let command = json!({
      "action": "read",
      "readOnly": read_only,
      "next": next,
      "previous": previous,
    });
    let result = eval_webview_json(view, &format!("({PAGE})({command})"), 2600)
      .await
      .map_err(|_| "Could not read the shared tab. Read it again.")?;
    if result["observation"].as_str() != Some(next.as_str()) || !result["elements"].is_array() {
      return Err("Page not ready. Read the tab again.".into());
    }
    let mut result = result;
    result["tab"] = json!(tab_id);
    if let Some(title) = result["title"].as_str() {
      if let Ok(u) = view.url() {
        self.update_builtin_browser_tab_meta(app, tab_id, view.label(), u.as_str(), title);
      }
    }
    let text = result.to_string();
    if text.chars().count() > 22000 {
      return Err("Page response too large. Scroll to a smaller section.".into());
    }
    {
      let mut locked = self.inner.lock().await;
      if !locked.builtin_browser_tabs.iter().any(|t| t.id == tab_id && t.label == view.label()) {
        return Err(ENDED.to_string());
      }
      locked
        .muse_plugin_state
        .observations
        .insert(actor.to_owned(), (tab_id.to_string(), next));
      locked
        .muse_plugin_state
        .tab_last_used_ms
        .insert(tab_id.to_string(), super::now_ms());
    }
    Ok(text)
  }

  pub async fn get_muse_browser_plugin_status(&self) -> MuseBrowserPluginStatus {
    let locked = self.inner.lock().await;
    Self::muse_plugin_status_from_locked(&locked)
  }

  pub async fn update_muse_browser_plugin_config(
    self: &Arc<Self>,
    app: &AppHandle,
    mut config: MuseBrowserPluginConfig,
  ) -> Result<super::ManagerSnapshot, String> {
    config.relay_mode = "native_muse".to_string();
    config.read_only = false;
    config.allow_all_muse_background = true;
    config.user_configured = true;
    {
      let mut locked = self.inner.lock().await;
      let existing = locked.store.settings.muse_browser_plugin.clone();
      config.device_key = existing.device_key;
      config.muse_key = existing.muse_key;
      config.bound_muse_uuids = existing.bound_muse_uuids;
      locked.store.settings.muse_browser_plugin = config;
      self.bump_store_disk_revision();
    }
    self.flush_pending_store_save().await?;
    self.sync_muse_browser_plugin_runtime(app).await;
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
    let bb = {
      let locked = self.inner.lock().await;
      Self::builtin_browser_state_from_locked(&locked)
    };
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
    Ok(snap)
  }

  pub fn shutdown_muse_browser_plugin_sync(&self) {
    if let Ok(mut locked) = self.inner.try_lock() {
      locked.muse_plugin_state.stop_all();
    }
  }

  pub(crate) async fn set_native_muse_connected(
    &self,
    app: &AppHandle,
    account_uuid: &str,
    receiver: &watch::Receiver<bool>,
    connected: bool,
    err: Option<String>,
  ) {
    let bb = {
      let mut locked = self.inner.lock().await;
      if !locked.muse_plugin_state.update_connection(account_uuid, receiver, connected, err.as_deref()) {
        return;
      }
      Self::builtin_browser_state_from_locked(&locked)
    };
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
  }

  pub(crate) async fn begin_muse_tab_action(
    &self, app: &AppHandle, caller: &str, tab: &str, label: &str, action: &str,
  ) -> Option<u64> {
    let mut locked = self.inner.lock().await;
    if !locked.builtin_browser_tabs.iter().any(|t| t.id == tab && t.label == label) {
      return None;
    }
    let seq = locked.muse_plugin_state.track_tab(caller, tab, action, MuseTabPhase::Running)?;
    let bb = Self::builtin_browser_state_from_locked(&locked);
    drop(locked);
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
    Some(seq)
  }

  pub(crate) async fn finish_muse_tab_action(
    &self, app: &AppHandle, tab: &str, seq: Option<u64>, phase: MuseTabPhase,
  ) {
    let Some(seq) = seq else { return };
    let mut locked = self.inner.lock().await;
    if !locked.muse_plugin_state.finish_tab(tab, seq, phase) {
      return;
    }
    let bb = Self::builtin_browser_state_from_locked(&locked);
    drop(locked);
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
  }

  pub(crate) async fn record_native_muse_activity(&self, app: &AppHandle, text: String) {
    let bb = {
      let mut locked = self.inner.lock().await;
      if locked.muse_plugin_state.last_activity.as_deref() == Some(text.as_str()) {
        return;
      }
      locked.muse_plugin_state.last_activity = Some(text);
      Self::builtin_browser_state_from_locked(&locked)
    };
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
  }

  pub(crate) async fn is_muse_account_authenticated(&self, account_uuid: &str) -> bool {
    let Some(clean_uuid) = super::normalize_uuid(account_uuid) else {
      return false;
    };
    let locked = self.inner.lock().await;
    locked.store.accounts.iter().any(|a| {
      a.provider_id.is_muse() && a.uuid == clean_uuid && a.auth_state == AuthState::Authenticated
    })
  }

  pub(crate) async fn cleanup_closed_native_bridge(
    &self,
    app: &AppHandle,
    account_uuid: &str,
    receiver: &watch::Receiver<bool>,
  ) {
    let bb = {
      let mut locked = self.inner.lock().await;
      if !locked.muse_plugin_state.is_current_bridge(account_uuid, receiver) {
        return;
      }
      locked.muse_plugin_state.stop_bridge(account_uuid);
      Self::builtin_browser_state_from_locked(&locked)
    };
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
  }

  pub(crate) async fn wait_for_muse_route_startup(&self, account_uuid: &str) {
    use std::sync::atomic::Ordering;
    // The startup subset may contain only the foreground account's route.
    let ready = self.singbox_ready_notify.notified();
    if self.singbox_ready.load(Ordering::Acquire) {
      return;
    }
    let needs_route = {
      let locked = self.inner.lock().await;
      locked.store.accounts.iter().any(|a| {
        a.uuid == account_uuid && a.provider_id.is_muse() && Self::account_uses_singbox_routing(&locked.store, a)
      })
    };
    if needs_route {
      let _ = tokio::time::timeout(Duration::from_millis(4500), ready).await;
    }
  }

  pub(crate) async fn native_muse_account_creds(
    self: &Arc<Self>,
    app: &AppHandle,
    account_uuid: &str,
  ) -> Result<Option<(String, Option<Url>, String)>, String> {
    let clean_uuid = match super::normalize_uuid(account_uuid) {
      Some(u) => u,
      None => return Ok(None),
    };
    let (key, alias, proxy_url, app_data_dir) = {
      let locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_muse() && a.uuid == clean_uuid)
      else {
        return Ok(None);
      };
      if acc.auth_state != AuthState::Authenticated {
        return Ok(None);
      }
      let proxy_url = Self::resolve_account_effective_proxy_strict(&locked.store, acc)?;
      (
        crate::storage::AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        },
        acc.alias.clone(),
        proxy_url,
        locked.app_data_dir.clone(),
      )
    };

    let Some(spec) = crate::providers::resolve_provider(&key.provider_id) else {
      return Ok(None);
    };
    let Ok(entry_url) = Url::parse(&spec.info.entry_url) else {
      return Ok(None);
    };
    let mut base_specs = self
      .read_cookie_specs_for_vault(app, &key, &spec.allowed_hosts, &entry_url)
      .await
      .unwrap_or_default();
    if base_specs.is_empty() {
      if let Some(entry) = crate::cookie_vault::load_account_cookies(&app_data_dir, &key) {
        base_specs = entry.cookies;
      }
    }
    let cookie_header = crate::cookie_vault::cookie_specs_to_header(&base_specs, "muse.ai");
    if cookie_header.trim().is_empty() {
      return Ok(None);
    }
    Ok(Some((cookie_header, proxy_url, alias)))
  }

  fn prepare_muse_restarts<'a>(
    locked: &mut InnerState,
    ids: impl IntoIterator<Item = &'a str>,
    route_changed: bool,
  ) -> Vec<(String, watch::Receiver<bool>)> {
    let mut pending = Vec::new();
    if !locked.store.settings.muse_browser_plugin.enabled || locked.muse_plugin_state.native_bridges.is_empty() {
      return pending;
    }
    let ids: HashSet<_> = ids.into_iter().collect();
    for account in &locked.store.accounts {
      if account.provider_id.is_muse() && account.auth_state == AuthState::Authenticated
        && ids.contains(account.uuid.as_str())
      {
        if let Some(rx) = locked.muse_plugin_state.restart_existing(&account.uuid, route_changed) {
          pending.push((account.uuid.clone(), rx));
        }
      }
    }
    pending
  }

  pub(super) fn restart_muse_bridges_locked<'a>(
    self: &Arc<Self>,
    app: &AppHandle,
    locked: &mut InnerState,
    ids: impl IntoIterator<Item = &'a str>,
    route_changed: bool,
  ) {
    let pending = Self::prepare_muse_restarts(locked, ids, route_changed);
    if pending.is_empty() {
      return;
    }
    Self::emit_to_shell(app, "builtin-browser-state", &Self::builtin_browser_state_from_locked(locked));
    for (id, rx) in pending {
      crate::muse_native_bridge::spawn_native_muse_bridge_for_account(
        Arc::clone(self), app.clone(), id, rx,
      );
    }
  }

  pub async fn reconnect_muse_browser_plugin(
    self: &Arc<Self>,
    app: &AppHandle,
    account_uuid: Option<&str>,
  ) -> MuseBrowserPluginStatus {
    if let Some(id) = account_uuid {
      let mut locked = self.inner.lock().await;
      self.restart_muse_bridges_locked(app, &mut locked, [id], false);
      return Self::muse_plugin_status_from_locked(&locked);
    }
    {
      let mut locked = self.inner.lock().await;
      locked.muse_plugin_state.stop_all();
      locked.muse_plugin_state.last_activity = Some("正在重连全部 Muse 原生浏览器通道…".to_string());
    }
    self.sync_muse_browser_plugin_runtime(app).await;
    self.get_muse_browser_plugin_status().await
  }

  pub(crate) async fn sync_muse_browser_plugin_runtime(self: &Arc<Self>, app: &AppHandle) {
    let _op = self.muse_plugin_op_lock.lock().await;

    let enabled = {
      let mut locked = self.inner.lock().await;
      let mut dirty = false;
      if !locked.store.settings.muse_browser_plugin.user_configured
        && !locked.store.settings.muse_browser_plugin.enabled
      {
        locked.store.settings.muse_browser_plugin.enabled = true;
        dirty = true;
      }
      let norm_mode = normalize_muse_plugin_relay_mode(&locked.store.settings.muse_browser_plugin.relay_mode);
      if locked.store.settings.muse_browser_plugin.relay_mode != norm_mode {
        locked.store.settings.muse_browser_plugin.relay_mode = norm_mode;
        dirty = true;
      }
      if !locked.store.settings.muse_browser_plugin.allow_all_muse_background {
        locked.store.settings.muse_browser_plugin.allow_all_muse_background = true;
        dirty = true;
      }
      if locked.store.settings.muse_browser_plugin.read_only {
        locked.store.settings.muse_browser_plugin.read_only = false;
        dirty = true;
      }
      if dirty {
        self.bump_store_disk_revision();
        self.schedule_debounced_store_save();
      }
      locked.store.settings.muse_browser_plugin.enabled
    };

    let to_spawn: Vec<(String, watch::Receiver<bool>)> = {
      let mut locked = self.inner.lock().await;
      let desired: HashSet<String> = if enabled {
        locked
          .store
          .accounts
          .iter()
          .filter(|a| a.provider_id.is_muse() && a.auth_state == AuthState::Authenticated)
          .map(|a| a.uuid.clone())
          .collect()
      } else {
        HashSet::new()
      };

      let existing_keys: Vec<String> = locked
        .muse_plugin_state
        .native_bridges
        .keys()
        .cloned()
        .collect();
      for u in existing_keys {
        let is_closed = locked
          .muse_plugin_state
          .native_bridges
          .get(&u)
          .is_some_and(|tx| tx.is_closed());
        if !desired.contains(&u) || is_closed {
          locked.muse_plugin_state.stop_bridge(&u);
        }
      }

      let mut spawn_list = Vec::new();
      for u in desired {
        if !locked.muse_plugin_state.native_bridges.contains_key(&u) {
          let (tx, rx) = watch::channel(false);
          locked.muse_plugin_state.native_bridges.insert(u.clone(), tx);
          spawn_list.push((u, rx));
        }
      }
      if enabled {
        if locked.muse_plugin_state.native_bridges.is_empty() {
          locked.muse_plugin_state.last_activity = Some("请先登录至少一个 Muse 账号，登录后将自动直连浏览器通道".to_string());
        } else if locked.muse_plugin_state.last_activity.is_none() {
          locked.muse_plugin_state.last_activity = Some("已开启官方原生直连通道".to_string());
        }
      } else {
        locked.muse_plugin_state.last_activity = None;
      }
      spawn_list
    };

    for (acc_uuid, rx) in to_spawn {
      crate::muse_native_bridge::spawn_native_muse_bridge_for_account(
        Arc::clone(self),
        app.clone(),
        acc_uuid,
        rx,
      );
    }

    let bb = {
      let locked = self.inner.lock().await;
      Self::builtin_browser_state_from_locked(&locked)
    };
    Self::emit_to_shell(app, "builtin-browser-state", &bb);
  }

  pub async fn set_muse_browser_share(
    self: &Arc<Self>,
    app: &AppHandle,
    request: MuseShareRequest,
  ) -> Result<BuiltinBrowserState, String> {
    let MuseShareRequest::Start {
      account_uuid,
      tab_id,
      relay_url,
      device_key,
      background,
      read_only,
      allow_all_muse,
    } = request
    else {
      let mut state = self.inner.lock().await;
      if let Some(grant) = state.muse_browser_share.take() {
        let _ = grant.cancel.send(true);
      }
      Self::apply_desktop_layout_locked(app, &state);
      let snapshot = Self::builtin_browser_state_from_locked(&state);
      Self::emit_to_shell(app, "builtin-browser-state", &snapshot);
      return Ok(snapshot);
    };
    let relay = Relay::new(&relay_url, device_key)?;
    let ownership = self
      .builtin_browser_ownership
      .clone()
      .try_write_owned()
      .map_err(|_| "浏览器任务正在运行，请等任务结束后再共享")?;
    let id = Uuid::new_v4().to_string();
    let persistent_bg = background && (read_only || allow_all_muse);
    let deadline = (!background).then(|| Instant::now() + Duration::from_secs(15 * 60));
    let (cancel, mut stopped) = watch::channel(false);
    {
      let mut state = self.inner.lock().await;
      if Self::muse_sharing(&state) {
        return Err("已有标签页正在共享".into());
      }
      let slot = state.active_slot.as_ref().ok_or("请先打开已登录的 Muse 账号")?;
      let tab = state
        .builtin_browser_tabs
        .iter()
        .find(|t| t.id == tab_id)
        .ok_or("请先打开右侧标签页")?;
      let grant = BrowserShare {
        instance: slot.view_instance_id,
        switch_seq: slot.switch_seq,
        tabs: HashMap::from([(tab_id.clone(), tab.label.clone())]),
        members: HashSet::from([account_uuid.clone()]),
        background,
        allow_all_muse,
        persistent_background: persistent_bg,
        muse_active_tab_id: Some(tab_id),
        id: id.clone(),
        account: account_uuid.clone(),
        cancel,
        deadline,
        connected: false,
      };
      if !grant.foreground(&state) || !grant.active(&state) {
        return Err("请在已登录的 Muse 账号中共享当前可见标签页".into());
      }
      if !app
        .get_webview(&tab.label)
        .and_then(|v| v.url().ok())
        .is_some_and(|u| shareable(&u))
      {
        return Err("请先在右栏打开 HTTP 或 HTTPS 网页".into());
      }
      state.muse_browser_share = Some(grant);
      Self::apply_desktop_layout_locked(app, &state);
    }
    let start = tokio::select! {
      biased;
      _ = stopped.changed() => Err(ENDED.into()),
      result = relay.post(
        "device/start",
        json!({
          "lease": id,
          "account": account_uuid,
          "background": background,
          "readOnly": read_only,
        }),
      ) => result,
    };
    let enrollment = start.and_then(|reply| {
      if !background || allow_all_muse {
        return Ok(vec![account_uuid.clone()]);
      }
      let members: Vec<String> = serde_json::from_value(reply["members"].clone())
        .map_err(|_| "中转服务需要支持多账号共享")?;
      if members.len() > 64
        || !members.contains(&account_uuid)
        || members.iter().any(|a| Uuid::parse_str(a).is_err())
      {
        return Err("中转服务返回的配对名单无效".into());
      }
      Ok(members)
    });
    let members = match enrollment {
      Ok(members) => members,
      Err(err) => {
        self.finish_muse_share(app, &id).await;
        tauri::async_runtime::spawn(async move {
          let _ = relay.post("device/stop", json!({"lease": id})).await;
        });
        return Err(err);
      }
    };
    let manager = self.clone();
    let handle = app.clone();
    let mut state = self.inner.lock().await;
    let ready = Self::shared_view(&state, app, &id).is_ok();
    if ready {
      let allowed = members
        .into_iter()
        .filter(|a| authenticated(&state, a))
        .collect();
      if let Some(grant) = state.muse_browser_share.as_mut() {
        grant.members = allowed;
        grant.connected = true;
      }
    }
    let snapshot = Self::builtin_browser_state_from_locked(&state);
    Self::emit_to_shell(app, "builtin-browser-state", &snapshot);
    drop(state);
    tauri::async_runtime::spawn(async move {
      let result = tokio::select! {
        biased;
        _ = stopped.wait_for(|done| *done) => Ok(()),
        _ = async {
          match deadline {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending().await,
          }
        } => Err("共享的 15 分钟已结束".into()),
        result = manager.serve_muse_share(&handle, &id, read_only, &relay), if ready => result,
        _ = std::future::ready(()), if !ready => Ok(()),
      };
      let current = manager.finish_muse_share(&handle, &id).await;
      drop(ownership);
      if let Err(message) = result {
        if current {
          Self::emit_to_shell(&handle, "muse-browser-share-notice", message);
        }
      }
      let _ = relay.post("device/stop", json!({"lease": id})).await;
    });
    if ready {
      Ok(snapshot)
    } else {
      Err(ENDED.into())
    }
  }

  async fn finish_muse_share(&self, app: &AppHandle, id: &str) -> bool {
    let mut state = self.inner.lock().await;
    if !state.muse_browser_share.as_ref().is_some_and(|s| s.id == id) {
      return false;
    }
    state.muse_browser_share = None;
    Self::apply_desktop_layout_locked(app, &state);
    Self::emit_to_shell(
      app,
      "builtin-browser-state",
      Self::builtin_browser_state_from_locked(&state),
    );
    true
  }

  async fn serve_muse_share(
    self: &Arc<Self>,
    app: &AppHandle,
    id: &str,
    read_only: bool,
    relay: &Relay,
  ) -> Result<(), String> {
    let mut observations = HashMap::new();
    loop {
      let reply = relay.post("device/poll", json!({"lease": id, "jobsOnly": true})).await?;
      let raw_jobs = extract_poll_jobs(&reply)?;
      if raw_jobs.is_empty() {
        continue;
      }
      for raw_job in raw_jobs {
        let Ok(job) = Job::deserialize(raw_job) else {
          if let Some(job_id) = raw_job.get("id").and_then(Value::as_str) {
            let _ = relay
              .post(
                "device/result",
                json!({"lease": id, "id": job_id, "isError": true, "text": "中转指令无效"}),
              )
              .await;
          }
          continue;
        };
        if !valid_job_for_mode(&job, read_only) {
          relay
            .post(
              "device/result",
              json!({"lease": id, "id": job.id, "isError": true, "text": "中转指令超出允许的操作范围"}),
            )
            .await?;
          continue;
        }
        let caller = {
          let state = self.inner.lock().await;
          Self::muse_grant(&state, id)?
            .caller(&state, job.account.as_deref())
            .map(str::to_owned)
        };
        let result = match caller {
          Ok(actor) => {
            let result = self
              .perform_muse_action(app, id, &actor, read_only, &job, &mut observations)
              .await;
            let state = self.inner.lock().await;
            Self::muse_grant(&state, id)?
              .caller(&state, Some(&actor))
              .map(|_| ())
              .and(result)
          }
          Err(message) => Err(message),
        };
        let failed = result.is_err();
        let text = result.unwrap_or_else(|message| message);
        relay
          .post(
            "device/result",
            json!({"lease": id, "id": job.id, "isError": failed, "text": text}),
          )
          .await?;
      }
    }
  }

  async fn perform_muse_action(
    self: &Arc<Self>,
    app: &AppHandle,
    id: &str,
    actor: &str,
    read_only: bool,
    job: &Job,
    observations: &mut HashMap<String, (String, String)>,
  ) -> Result<String, String> {
    if matches!(job.action.as_str(), "open_tab" | "switch_tab" | "list_tabs") {
      if job.action != "list_tabs" {
        let action = if job.action == "open_tab" {
          "new"
        } else {
          "switch"
        };
        self
          .builtin_browser_tabs_action_scoped(
            app,
            action.into(),
            job.args["tab"].as_str().map(str::to_owned),
            job.args["url"].as_str().map(str::to_owned),
            Some((id, actor)),
          )
          .await?;
        observations.clear();
      }
      let state = self.inner.lock().await;
      Self::validate_muse_tab_change(&state, id, actor, None)?;
      let grant = Self::muse_grant(&state, id)?;
      let tabs: Vec<_> = state
        .builtin_browser_tabs
        .iter()
        .filter(|t| grant.tabs.get(&t.id) == Some(&t.label))
        .map(|t| &t.id)
        .collect();
      let active_t = if grant.persistent_background {
        grant.muse_active_tab_id.as_ref().or(state.builtin_browser_active_tab_id.as_ref())
      } else {
        state.builtin_browser_active_tab_id.as_ref()
      };
      if read_only && job.action != "list_tabs" {
        let (view, tid) = Self::shared_view(&state, app, id)?;
        drop(state);
        wait_for_webview_ready(&view, 200, 1800).await;
        return self
          .read_tab_for_muse_plugin(app, actor, true, &view, &tid)
          .await;
      }
      return Ok(json!({"tabs": tabs, "activeTab": active_t}).to_string());
    }
    let state = self.inner.lock().await;
    Self::muse_grant(&state, id)?.caller(&state, Some(actor))?;
    let (view, tab) = Self::shared_view(&state, app, id)?;
    if job.action == "search" && read_only {
      drop(state);
      let query = job.args["query"].as_str().unwrap_or("");
      let engine = job.args.get("engine").and_then(Value::as_str);
      let search_url = build_search_url(query, engine)?;
      let parsed: Url = search_url.parse().map_err(|_| "搜索地址无效".to_string())?;
      view.navigate(parsed).map_err(|e| format!("触发搜索失败: {e}"))?;
      tokio::time::sleep(Duration::from_millis(200)).await;
      wait_for_webview_ready(&view, 250, 2400).await;
      return self
        .read_tab_for_muse_plugin(app, actor, true, &view, &tab)
        .await;
    }
    if job.action != "read" {
      if !read_only {
        if !observations.get(actor).is_some_and(|(page, seen)| {
          page == &tab && Some(seen.as_str()) == job.args["observation"].as_str()
        }) {
          return Err("Page changed. Read the shared tab again.".into());
        }
        observations.clear();
      }
      let command = json!({"action": job.action, "readOnly": read_only, "args": job.args});
      let reply = eval_webview_json(&view, &format!("({PAGE})({command})"), 2000);
      drop(state);
      let result = reply
        .await
        .map_err(|_| "Action outcome unknown. Read the shared tab before continuing.")?;
      if result["acted"] != true {
        return Err(
          result["error"]
            .as_str()
            .unwrap_or("Page changed. Read the shared tab again.")
            .chars()
            .take(160)
            .collect(),
        );
      }
      wait_for_webview_ready(&view, 120, 900).await;
    } else {
      drop(state);
    }
    let state = self.inner.lock().await;
    Self::muse_grant(&state, id)?.caller(&state, Some(actor))?;
    let (view, current_tab) = Self::shared_view(&state, app, id)?;
    if current_tab != tab {
      return Err("Active tab changed. Read the shared tab again.".into());
    }
    let next = Uuid::new_v4().to_string();
    let previous = observations.get(actor).map(|(_, seen)| seen);
    let command = json!({
      "action": "read",
      "readOnly": read_only,
      "next": next,
      "previous": previous,
    });
    let reply = eval_webview_json(&view, &format!("({PAGE})({command})"), 2500);
    drop(state);
    let result = reply
      .await
      .map_err(|_| "Could not read the shared tab. Read it again.")?;
    if result["observation"].as_str() != Some(next.as_str()) || !result["elements"].is_array() {
      return Err("Page not ready. Read the tab again.".into());
    }
    let mut result = result;
    result["tab"] = json!(&tab);
    let text = result.to_string();
    if text.chars().count() > 22000 {
      return Err("Page response too large. Scroll to a smaller section.".into());
    }
    observations.insert(actor.to_owned(), (tab, next));
    Ok(text)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::session_manager::{AccountKey, ActiveSessionSlot, BuiltinBrowserTabEntry, ProviderId};

  #[test]
  fn validates_relay_address_and_keeps_pairing_out_of_urls() {
    let relay = |url: &str| Relay::new(url, Uuid::new_v4().simple().to_string());
    assert_eq!(
      relay("https://relay.invalid/bridge")
        .unwrap()
        .root
        .join("device/poll")
        .unwrap()
        .path(),
      "/bridge/device/poll"
    );
    assert!(relay("http://127.0.0.1:8787/").is_ok());
    for url in [
      "http://remote.invalid",
      "https://user@relay.invalid",
      "https://relay.invalid/?pair=mock",
      "https://relay.invalid/#pair",
      "file:///example",
      "http://localhost.invalid",
    ] {
      assert!(relay(url).is_err());
    }
    assert!(Relay::new("https://relay.invalid", String::new()).is_err());
  }

  #[test]
  fn only_observed_supported_commands_reach_the_webview() {
    let id = Uuid::new_v4().to_string();
    let job = |action: &str, args| Job {
      id: id.clone(),
      action: action.into(),
      args,
      account: None,
    };
    assert!(valid_job(&job("read", json!({}))));
    assert!(valid_job(&job(
      "type",
      json!({"observation":id,"element":"e2","text":"example"})
    )));
    assert!(!valid_job(&job("click", json!({"element":"e2"}))));
    assert!(!valid_job(&job(
      "click",
      json!({"observation":id,"element":"e2","tab":"other"})
    )));
    assert!(!valid_job(&job(
      "script",
      json!({"observation":id,"element":"e2"})
    )));
    for url in [
      "file:///example",
      "tauri://localhost",
      "https://tauri.localhost/x",
      "https://__maam_browser_cmd.local/x",
    ] {
      assert!(!valid_job(&job(
        "navigate",
        json!({"observation":id,"url":url})
      )));
    }
  }

  #[test]
  fn read_only_mode_allows_direct_query_and_search_and_blocks_writes() {
    let id = Uuid::new_v4().to_string();
    let job = |action: &str, args| Job {
      id: id.clone(),
      action: action.into(),
      args,
      account: None,
    };
    assert!(valid_job_for_mode(&job("read", json!({})), true));
    assert!(valid_job_for_mode(
      &job("search", json!({"query":"rust tauri"})),
      true
    ));
    assert!(valid_job_for_mode(
      &job("navigate", json!({"url":"https://example.com"})),
      true
    ));
    assert!(valid_job_for_mode(
      &job("scroll", json!({"direction":"down"})),
      true
    ));
    assert!(!valid_job_for_mode(
      &job("click", json!({"observation":id,"element":"e1"})),
      true
    ));
    assert!(!valid_job_for_mode(
      &job("type", json!({"observation":id,"element":"e1","text":"abc"})),
      true
    ));
    assert!(!valid_job_for_mode(
      &job("select", json!({"observation":id,"element":"e1","option":"a"})),
      true
    ));
  }

  async fn fixture_with_opts(
    background: bool,
    _read_only: bool,
    allow_all_muse: bool,
    persistent_background: bool,
  ) -> (SessionManager, String, watch::Receiver<bool>) {
    let account = Uuid::new_v4().to_string();
    let manager =
      SessionManager::new(std::env::temp_dir().join(format!("muse-share-test-{account}")));
    let mut state = manager.inner.lock().await;
    state.store.accounts.push(
      serde_json::from_value(json!({
        "providerId":"muse", "uuid":account, "alias":"Fixture", "createdAtMs":1, "authState":"authenticated"
      }))
      .unwrap(),
    );
    state.selected_provider_id = ProviderId::muse();
    state.active_slot = Some(ActiveSessionSlot {
      account_key: AccountKey {
        provider_id: ProviderId::muse(),
        uuid: account.clone(),
      },
      view_instance_id: 1,
      switch_seq: 1,
      committed: true,
    });
    state.builtin_browser_visible = true;
    state.builtin_browser_rect = Some((0., 0., 640., 480.));
    state.builtin_browser_active_tab_id = Some("tab_1".into());
    state.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
      id: "tab_1".into(),
      label: "fixture".into(),
      url: "http://localhost/".into(),
      title: "Fixture".into(),
    });
    let (cancel, stopped) = watch::channel(false);
    state.muse_browser_share = Some(BrowserShare {
      account: account.clone(),
      members: HashSet::from([account]),
      background,
      allow_all_muse,
      persistent_background,
      muse_active_tab_id: Some("tab_1".into()),
      instance: 1,
      switch_seq: 1,
      tabs: HashMap::from([("tab_1".into(), "fixture".into())]),
      id: Uuid::new_v4().to_string(),
      deadline: (!persistent_background).then(|| Instant::now() + Duration::from_secs(60)),
      cancel,
      connected: false,
    });
    let id = state.muse_browser_share.as_ref().unwrap().id.clone();
    drop(state);
    (manager, id, stopped)
  }

  async fn fixture(background: bool) -> (SessionManager, String, watch::Receiver<bool>) {
    fixture_with_opts(background, false, false, false).await
  }

  #[tokio::test]
  async fn switching_away_permanently_revokes_a_visible_authenticated_tab() {
    let (manager, _, stopped) = fixture(false).await;
    let mut state = manager.inner.lock().await;
    assert!(SessionManager::muse_sharing(&state));
    assert!(!SessionManager::muse_share_connected(&state));
    state.muse_browser_share.as_mut().unwrap().connected = true;
    assert!(SessionManager::muse_share_connected(&state));
    state.active_slot.as_mut().unwrap().committed = false;
    assert!(!SessionManager::muse_sharing(&state));
    state.active_slot.as_mut().unwrap().committed = true;
    state.builtin_browser_active_tab_id = Some("tab_2".into());
    SessionManager::revoke_invalid_muse_share(&state);
    state.builtin_browser_active_tab_id = Some("tab_1".into());
    assert!(*stopped.borrow());
    assert!(!SessionManager::muse_sharing(&state));
  }

  #[tokio::test]
  async fn background_accounts_share_only_the_enrolled_tabs_after_the_foreground_changes() {
    let (manager, id, stopped) = fixture(true).await;
    let mut state = manager.inner.lock().await;
    let peer = Uuid::new_v4().to_string();
    state
      .store
      .accounts
      .push(serde_json::from_value(json!({
        "providerId":"muse", "uuid":peer, "alias":"Fixture B", "createdAtMs":1, "authState":"authenticated"
      }))
      .unwrap());
    state.active_slot = None;
    assert!(SessionManager::muse_sharing(&state));
    assert!(SessionManager::validate_muse_tab_change(&state, &id, &peer, None).is_err());
    state
      .muse_browser_share
      .as_mut()
      .unwrap()
      .members
      .insert(peer.clone());
    assert!(SessionManager::validate_muse_tab_change(&state, &id, &peer, None).is_ok());
    assert!(SessionManager::validate_muse_tab_change(&state, &id, &peer, Some("tab_9")).is_err());
    assert!(SessionManager::validate_muse_tab_change(&state, "old-lease", &peer, None).is_err());
    SessionManager::add_muse_tab(&mut state, &id, "tab_2", "fixture2");
    state.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
      id: "tab_2".into(),
      label: "fixture2".into(),
      url: "https://example.org/".into(),
      title: "Fixture 2".into(),
    });
    state.builtin_browser_active_tab_id = Some("tab_2".into());
    assert!(SessionManager::validate_muse_tab_change(&state, &id, &peer, Some("tab_1")).is_ok());
    state.store.accounts.retain(|a| a.uuid != peer);
    assert!(SessionManager::validate_muse_tab_change(&state, &id, &peer, None).is_err());
    state.builtin_browser_active_tab_id = Some("unshared".into());
    SessionManager::revoke_invalid_muse_share(&state);
    state.builtin_browser_active_tab_id = Some("tab_1".into());
    assert!(*stopped.borrow());
    assert!(!SessionManager::muse_sharing(&state));
  }

  #[tokio::test]
  async fn persistent_read_only_background_survives_modal_collapse_and_allows_any_muse() {
    let (manager, id, stopped) = fixture_with_opts(true, true, true, true).await;
    let mut state = manager.inner.lock().await;
    let peer = Uuid::new_v4().to_string();
    state
      .store
      .accounts
      .push(serde_json::from_value(json!({
        "providerId":"muse", "uuid":peer, "alias":"Muse B", "createdAtMs":1, "authState":"authenticated"
      }))
      .unwrap());

    // Simulate user opening settings modal, collapsing right pane, switching left sidebar account & active tab.
    state.modal_active = true;
    state.builtin_browser_visible = false;
    state.builtin_browser_rect = None;
    state.active_slot = None;
    state.builtin_browser_active_tab_id = Some("manual_other_tab".into());

    SessionManager::revoke_invalid_muse_share(&state);
    assert!(!*stopped.borrow());
    assert!(SessionManager::muse_sharing(&state));
    // Any authenticated Muse account (or shared builtin_muse key) is automatically authorized.
    assert!(SessionManager::validate_muse_tab_change(&state, &id, &peer, None).is_ok());
    assert!(SessionManager::validate_muse_tab_change(&state, &id, "builtin_muse", None).is_ok());
  }

  #[test]
  fn muse_browser_plugin_defaults_to_enabled_without_user_config() {
    let cfg = MuseBrowserPluginConfig::default();
    assert!(cfg.enabled);
    assert!(!cfg.user_configured);
    assert!(!cfg.read_only);
    assert!(cfg.allow_all_muse_background);
    assert!(cfg.bound_muse_uuids.is_empty());
  }

  #[tokio::test]
  async fn lru_eviction_prefers_oldest_other_caller_tab_and_never_evicts_user_or_self_tab() {
    let (manager, _, _) = fixture_with_opts(true, true, true, true).await;
    let mut state = manager.inner.lock().await;
    state.builtin_browser_active_tab_id = Some("tab_1".into());
    for (idx, ts) in [(2u64, 200u64), (3, 100), (4, 50)] {
      let tid = format!("tab_{idx}");
      state.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
        id: tid.clone(),
        label: format!("lbl_{idx}"),
        url: "https://example.com".into(),
        title: "Ex".into(),
      });
      state.muse_plugin_state.tab_last_used_ms.insert(tid, ts);
    }
    state
      .muse_plugin_state
      .caller_tabs
      .insert("muse_a".into(), vec!["tab_2".into()]);
    state
      .muse_plugin_state
      .caller_tabs
      .insert("muse_b".into(), vec!["tab_3".into()]);
    // tab_4 is owned by muse_c (oldest ts=50)
    state
      .muse_plugin_state
      .caller_tabs
      .insert("muse_c".into(), vec!["tab_4".into()]);

    assert_eq!(
      SessionManager::select_lru_evictable_muse_tab_locked(&state, "muse_a").as_deref(),
      Some("tab_4")
    );
    // Asking for muse_c should not evict tab_4 (its own tab), so it picks tab_3 (ts=100)
    assert_eq!(
      SessionManager::select_lru_evictable_muse_tab_locked(&state, "muse_c").as_deref(),
      Some("tab_3")
    );
    let rt = &mut state.muse_plugin_state;
    rt.tab_activities.insert("tab_4".into(), MuseTabActivity {
      account_uuid: "c".into(), tab_id: "tab_4".into(), action: "read".into(),
      phase: MuseTabPhase::Running, sequence: 1, updated_at_ms: super::super::now_ms(),
    });
    assert_eq!(
      SessionManager::select_lru_evictable_muse_tab_locked(&state, "muse_a").as_deref(),
      Some("tab_3")
    );
  }

  #[tokio::test]
  async fn tab_rebuild_and_removal_clear_observations_and_usage_records() {
    let (manager, _, _rx) = fixture(true).await;
    let mut state = manager.inner.lock().await;
    let tab = "tab_1".to_owned();
    state.muse_plugin_state.observations.insert("caller".into(), (tab.clone(), "old".into()));
    state.muse_plugin_state.tab_activities.insert(tab.clone(), MuseTabActivity {
      account_uuid: "a".into(), tab_id: tab.clone(), action: "read".into(),
      phase: MuseTabPhase::Running, sequence: 42, updated_at_ms: super::super::now_ms(),
    });
    SessionManager::migrate_muse_tab_labels_locked(&mut state, &[(tab.clone(), "new".into())]);
    assert!(!state.muse_plugin_state.finish_tab(&tab, 42, MuseTabPhase::Confirmed));
    assert!(state.muse_plugin_state.tab_activities.is_empty());
    assert!(state.muse_plugin_state.observations.is_empty());
    assert_eq!(state.muse_browser_share.as_ref().unwrap().tabs[&tab], "new");
    state.builtin_browser_tab_last_active_ms.insert(tab.clone(), 1);
    state.builtin_browser_discarded_tabs.insert(tab.clone(), super::super::DiscardedTab::Failed);
    assert!(!SessionManager::builtin_browser_state_from_locked(&state).ready);
    state.muse_plugin_state.caller_tabs.insert("caller".into(), vec![tab.clone()]);
    state.muse_plugin_state.caller_active_tab.insert("caller".into(), tab.clone());
    state.muse_plugin_state.observations.insert("caller".into(), (tab.clone(), "updated".into()));
    SessionManager::forget_plugin_tab_locked(&mut state, &tab);
    assert!(state.muse_plugin_state.caller_tabs.is_empty());
    assert!(state.muse_plugin_state.caller_active_tab.is_empty());
    assert!(state.muse_plugin_state.observations.is_empty());
    assert!(state.builtin_browser_discarded_tabs.is_empty());
    assert!(state.builtin_browser_tab_last_active_ms.is_empty());
  }

  #[tokio::test]
  async fn persistent_muse_tab_selection_does_not_follow_or_replace_the_user_selection() {
    let (manager, id, _) = fixture_with_opts(true, true, true, true).await;
    let mut state = manager.inner.lock().await;
    state.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
      id: "tab_2".into(), label: "fixture2".into(),
      url: "https://example.test/".into(), title: "Fixture 2".into(),
    });
    SessionManager::add_muse_tab(&mut state, &id, "tab_2", "fixture2");
    SessionManager::select_builtin_browser_tab_locked(&mut state, "tab_2", Some(&id));
    assert_eq!(state.builtin_browser_active_tab_id.as_deref(), Some("tab_1"));
    assert_eq!(state.muse_browser_share.as_ref().unwrap().current_label(&state).unwrap(), "fixture2");
    SessionManager::select_builtin_browser_tab_locked(&mut state, "tab_2", None);
    SessionManager::select_builtin_browser_tab_locked(&mut state, "tab_1", Some(&id));
    assert_eq!(state.builtin_browser_active_tab_id.as_deref(), Some("tab_2"));
    assert_eq!(state.muse_browser_share.as_ref().unwrap().current_label(&state).unwrap(), "fixture");
  }

  #[tokio::test]
  async fn persistent_background_never_enrolls_private_user_tab_and_active_tab_sharing_is_scoped() {
    let (manager, id, _) = fixture_with_opts(true, true, true, true).await;
    let mut state = manager.inner.lock().await;
    state.muse_browser_share.as_mut().unwrap().connected = true;
    state.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
      id: "private_tab".into(),
      label: "private_lbl".into(),
      url: "https://private.example.com".into(),
      title: "Private".into(),
    });
    assert!(SessionManager::muse_share_connected_for_active_tab(&state));
    state.builtin_browser_active_tab_id = Some("private_tab".into());
    assert!(!SessionManager::muse_share_connected_for_active_tab(&state));
    assert!(SessionManager::validate_muse_tab_change(&state, &id, "builtin_muse", Some("private_tab")).is_err());
    SessionManager::set_muse_active_tab(&mut state, &id, "private_tab");
    assert!(!state.muse_browser_share.as_ref().unwrap().tabs.contains_key("private_tab"));
  }

  #[test]
  fn tab_activity_ignores_late_receipts_and_clears_after_reconnect() {
    let mut state = MusePluginRuntimeStatusState::default();
    let (tx, rx) = watch::channel(false);
    state.native_bridges.insert("a".into(), tx);
    state.update_connection("a", &rx, true, None);
    state.caller_tabs.insert("muse:a".into(), vec!["one".into(), "two".into()]);
    assert!(state.track_tab("muse:a", "private", "read", MuseTabPhase::Running).is_none());
    let first = state.track_tab("muse:a", "one", "read", MuseTabPhase::Running).unwrap();
    let next = state.track_tab("muse:a", "one", "navigate", MuseTabPhase::Running).unwrap();
    let other = state.track_tab("muse:a", "two", "click", MuseTabPhase::Running).unwrap();
    assert!(!state.finish_tab("one", first, MuseTabPhase::Confirmed));
    assert!(state.finish_tab("one", next, MuseTabPhase::Blank));
    assert!(state.account_running("a", super::super::now_ms()));
    assert!(!state.account_running("b", super::super::now_ms()));
    state.update_connection("a", &rx, false, None);
    assert!(!state.finish_tab("two", other, MuseTabPhase::Confirmed));
    assert_eq!(state.tab_activities["two"].phase, MuseTabPhase::Unconfirmed);
    assert_eq!(state.tab_activities["one"].phase, MuseTabPhase::Blank);
    state.stop_bridge("a");
    assert!(state.tab_activities.is_empty());
  }

  #[test]
  fn account_errors_survive_peer_success_and_retry_only_the_failed_bridge() {
    let mut state = MusePluginRuntimeStatusState::default();
    let (tx_a, rx_a) = watch::channel(false);
    let (tx_b, rx_b) = watch::channel(false);
    state.native_bridges.insert("a".into(), tx_a);
    state.native_bridges.insert("b".into(), tx_b);
    let error = "lease-vm: https://example.test/ request failed (tunnel error: unsuccessful)";
    assert!(state.update_connection("a", &rx_a, false, Some(error)));
    assert!(!state.update_connection("a", &rx_a, false, Some(error)));
    assert!(state.update_connection("b", &rx_b, true, None));
    assert_eq!(state.native_errors["a"], "代理隧道不可用");
    assert!(state.restart_existing("b", false).is_none());
    assert!(state.restart_existing("absent", false).is_none());
    let new_rx = state.restart_existing("a", false).unwrap();
    assert!(*rx_a.borrow() && !*rx_b.borrow());
    assert!(state.native_errors.is_empty());
    assert!(!state.update_connection("a", &rx_a, false, Some(error)));
    assert!(state.update_connection("a", &new_rx, false, Some("unexpected detail")));
    assert_eq!(state.native_errors["a"], "连接失败");
    assert!(state.update_connection("a", &new_rx, true, None));
    assert!(state.native_errors.is_empty());
    assert_eq!(state.native_connected_uuids.len(), 2);
    state.update_connection("a", &new_rx, false, Some("HTTP 407 tunnel"));
    assert_eq!(state.native_errors["a"], "代理认证失败");
    state.stop_bridge("a");
    assert!(state.native_errors.is_empty());
    assert!(state.native_connected_uuids.contains("b"));
    state.stop_all();
    assert!(*rx_b.borrow());
    assert!(state.native_connected_uuids.is_empty());
  }

  #[tokio::test]
  async fn batch_route_changes_only_replace_affected_active_muse_bridges() {
    let (manager, _, _stop) = fixture(true).await;
    let mut locked = manager.inner.lock().await;
    let account = locked.store.accounts[0].clone();
    let first = account.uuid.as_str();
    let mut receivers = Vec::new();
    for id in [first, "peer", "offline", "third"] {
      if id != first {
        let mut other = account.clone();
        other.uuid = id.to_string();
        if id == "offline" {
          other.auth_state = AuthState::Unknown;
        }
        locked.store.accounts.push(other);
      }
      let (tx, rx) = watch::channel(false);
      locked.muse_plugin_state.native_bridges.insert(id.to_owned(), tx);
      receivers.push(rx);
    }
    let changed = [first, "offline", "third", first];
    locked.store.settings.muse_browser_plugin.enabled = false;
    assert!(SessionManager::prepare_muse_restarts(&mut locked, changed, true).is_empty());
    assert!(receivers.iter().all(|rx| !*rx.borrow()));
    locked.store.settings.muse_browser_plugin.enabled = true;
    let pending = SessionManager::prepare_muse_restarts(&mut locked, changed, true);
    assert_eq!(pending.len(), 2);
    assert!(*receivers[0].borrow() && *receivers[3].borrow());
    assert!(!*receivers[1].borrow() && !*receivers[2].borrow());
  }

  #[test]
  fn route_change_replaces_only_an_existing_bridge_and_ignores_its_old_result() {
    let mut state = MusePluginRuntimeStatusState::default();
    assert!(state.restart_existing("a", true).is_none());
    let (tx, old) = watch::channel(false);
    state.native_bridges.insert("a".into(), tx);
    assert!(state.update_connection("a", &old, true, None));
    let new = state.restart_existing("a", true).unwrap();
    assert!(*old.borrow());
    assert!(state.native_connected_uuids.is_empty());
    assert!(!state.update_connection("a", &old, false, Some("tunnel error")));
    assert!(state.update_connection("a", &new, true, None));
    assert!(state.native_errors.is_empty());
  }

  #[test]
  fn old_bridge_cannot_change_status_after_reconnect() {
    let mut state = MusePluginRuntimeStatusState::default();
    let (old, old_rx) = watch::channel(false);
    state.native_bridges.insert("account".into(), old);
    assert!(state.is_current_bridge("account", &old_rx));
    let (new, new_rx) = watch::channel(false);
    state.native_bridges.insert("account".into(), new);
    assert!(!state.is_current_bridge("account", &old_rx));
    assert!(state.is_current_bridge("account", &new_rx));
  }

  #[test]
  fn extract_poll_jobs_reads_full_batch_and_single_job_fallback() {
    let batch = json!({
      "jobs": [
        { "id": "00000000-0000-0000-0000-000000000001", "action": "read", "args": {} },
        { "id": "00000000-0000-0000-0000-000000000002", "action": "list_tabs", "args": {} }
      ],
      "job": { "id": "00000000-0000-0000-0000-000000000001", "action": "read", "args": {} }
    });
    assert_eq!(extract_poll_jobs(&batch).unwrap().len(), 2);

    let single = json!({ "job": { "id": "j1", "action": "read", "args": {} } });
    assert_eq!(extract_poll_jobs(&single).unwrap().len(), 1);

    let idle = json!({ "job": null });
    assert!(extract_poll_jobs(&idle).unwrap().is_empty());

    assert!(extract_poll_jobs(&json!({})).is_err());
  }

  #[test]
  fn takeover_resume_gating_and_bounded_recent_steps_work() {
    let acc = format!("takeover-test-{}", Uuid::new_v4().simple());
    clear_muse_takeover_state(&acc);
    assert!(!is_muse_browser_takeover_paused(&acc));
    assert!(!muse_browser_needs_fresh_observe(&acc));

    pause_muse_browser_for_takeover(&acc);
    assert!(is_muse_browser_takeover_paused(&acc));
    assert!(!muse_browser_needs_fresh_observe(&acc));

    resume_muse_browser_after_takeover(&acc);
    assert!(!is_muse_browser_takeover_paused(&acc));
    assert!(muse_browser_needs_fresh_observe(&acc));

    mark_muse_browser_fresh_observe_done(&acc);
    assert!(!muse_browser_needs_fresh_observe(&acc));

    // Bounded ring buffer and credential redaction
    for i in 0..(MAX_TAKEOVER_RECENT_STEPS + 10) {
      record_muse_browser_step(
        &acc,
        &format!("step-{i} http://user:secretpass@127.0.0.1:7890 Bearer tok123"),
      );
    }
    let st = get_muse_takeover_state(&acc);
    assert_eq!(st.recent_steps.len(), MAX_TAKEOVER_RECENT_STEPS);
    assert!(st.recent_steps.last().unwrap().contains(&format!("step-{}", MAX_TAKEOVER_RECENT_STEPS + 9)));
    assert!(!st.recent_steps.last().unwrap().contains("secretpass"));
    assert!(!st.recent_steps.last().unwrap().contains("tok123"));

    let diag = crate::protocol_muse::classify_muse_connect_error("unexpected EOF handshake");
    record_muse_connect_diagnostic(&acc, Some(diag.clone()), Some("JP-Node-2".into()));
    let st2 = get_muse_takeover_state(&acc);
    assert_eq!(st2.last_diagnostic, Some(diag));
    assert_eq!(st2.active_proxy_label.as_deref(), Some("JP-Node-2"));

    clear_muse_takeover_state(&acc);
  }
}
