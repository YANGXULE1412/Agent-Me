use crate::group_transport;
use crate::group_transport::ResolvedMemberTransport;
use crate::note_agent;
use crate::platform::{self, current_platform_name, ProxyTestResult};
use crate::providers::{
  all_provider_infos, classify_top_level_url, resolve_provider, NavigationDecision, ProviderId,
  ProviderInfo, ProviderSpec,
};
#[cfg(desktop)]
use crate::providers::is_verified_callback_origin;
#[cfg(desktop)]
use crate::site_adapters::SiteAdapterConfig;
use crate::site_adapters::{self, SiteAdaptersSnapshot};
use crate::storage::GroupChatMessage;
use crate::storage::GroupThreadBinding;
#[cfg(desktop)]
use crate::storage::DirectApprovalOption;
use crate::storage::{
  base_account_key, cue_role_uid_from_key, detect_conflicts, format_cue_role_uuid,
  load_offloaded_custom_reply_sound, load_or_migrate_store, normalize_idle_reclaim_mins,
  normalize_max_warm_desktop_views, normalize_reply_sound_preset, normalize_ui_zoom_percent,
  normalize_uuid, now_ms, parse_cue_role_uuid, remove_offloaded_custom_reply_sound,
  save_store_atomic, write_offloaded_custom_reply_sound, AccountKey, AccountRecord,
  AccountsStoreFile, AiNoteActionKind, AiNoteActionRecord, AiNoteActionStatus, AppSettings,
  AuthState, ChatHistory, CloudSyncProvider, ConflictItem, CueDirectChatRecord, CustomProviderRecord,
  DirectApprovalRequest, DirectChatTopic, ExternalAgentKind, ExternalAgentRecord, GroupChatRecord,
  GroupMediaAttachment, GroupMemberRole, GroupReplyStatus, GroupSharedSkill, GroupWorkflowMode,
  McpClientServerRecord, NoteRecord, PromptTemplate, ProxyPool, QuotaDetail, SubscriptionNode,
  CUSTOM_REPLY_SOUND_FILE_SENTINEL,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
#[cfg(desktop)]
use tauri::Manager;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

pub const APP_TITLE: &str = "AgentMe";
/// 内置浏览器后台标签闲置多久后卸载网页（内存紧张时立即卸载）。
#[cfg(desktop)]
const BUILTIN_TAB_IDLE_DISCARD_MS: u64 = 30 * 60 * 1000;

/// 后台页被回收后，预测预热要等多久才能再把它加载回来。
const RECLAIM_PREWARM_COOLDOWN_MS: u64 = 15 * 60 * 1000;

/// 主窗口是否不在用户眼前（最小化、隐藏到托盘、或被其他窗口完全挡住 / 在别的桌面）。
#[cfg(desktop)]
static MAIN_WINDOW_OUT_OF_SIGHT: AtomicBool = AtomicBool::new(false);

#[cfg(desktop)]
fn main_window_out_of_sight() -> bool {
  MAIN_WINDOW_OUT_OF_SIGHT.load(Ordering::Acquire)
}

/// 记录主窗口可见性，返回它是否刚刚变化。
#[cfg(desktop)]
fn set_main_window_out_of_sight(out_of_sight: bool) -> bool {
  MAIN_WINDOW_OUT_OF_SIGHT.swap(out_of_sight, Ordering::AcqRel) != out_of_sight
}
const MAX_GROUP_MEMBERS: usize = 30;
const REVIEW_INLINE_CHAR_LIMIT: usize = 1200;
const REVIEW_FALLBACK_CHAR_LIMIT: usize = 4500;
#[cfg_attr(not(desktop), allow(dead_code))]
/// 每次保存都要把整份 accounts.json 写出并强制刷盘，所以后台保存之间至少隔这么久。
/// 聊天回复也走这里，隔太久会在崩溃时丢内容，所以只留 1 秒，用来挡住失控的连续写盘。
/// 手机系统随时可能结束后台应用，又没有退出前保存的机会，所以手机端不加间隔。
const STORE_SAVE_MIN_GAP: std::time::Duration =
  std::time::Duration::from_secs(if cfg!(desktop) { 1 } else { 0 });
const STORE_LAZY_SAVE_MAX_DELAY: std::time::Duration =
  std::time::Duration::from_secs(if cfg!(desktop) { 10 * 60 } else { 30 });

fn debounced_store_save_delay(since_last_write: Option<std::time::Duration>) -> std::time::Duration {
  let settle = std::time::Duration::from_millis(250);
  since_last_write.map_or(settle, |elapsed| settle.max(STORE_SAVE_MIN_GAP.saturating_sub(elapsed)))
}

const AUTO_ROUTE_STICKY_MAX_USED_PCT: u8 = 85;
#[cfg_attr(not(desktop), allow(dead_code))]
const AUTO_ROUTE_COOLDOWN_MS: u64 = 120_000;
const LEFT_PANE_WIDTH: f64 = 340.0;
#[cfg_attr(not(desktop), allow(dead_code))]
const DESKTOP_WEBVIEW_TOP_OFFSET: f64 = 52.0;
#[cfg(desktop)]
const DESKTOP_RIGHT_DRAWER_WIDTH: f64 = 258.0;
#[cfg(desktop)]
const BUILTIN_BROWSER_RESIZER_WIDTH: f64 = 8.0;
#[cfg(desktop)]
const GROUP_MAX_CONCURRENT_WORKERS: usize = 6;
#[cfg(all(desktop, windows))]
const MAX_CONCURRENT_PREWARMS: usize = 1;
#[cfg(all(desktop, not(windows)))]
const MAX_CONCURRENT_PREWARMS: usize = 4;
#[cfg(windows)]
static WINDOWS_COOKIE_SPEC_CACHE: std::sync::OnceLock<
  std::sync::Mutex<HashMap<AccountKey, (std::time::Instant, Vec<platform::ImportedCookieSpec>)>>,
> = std::sync::OnceLock::new();
#[cfg(windows)]
const WINDOWS_COOKIE_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(120);
#[cfg(windows)]
static WINDOWS_TEMP_COOKIE_WV_SEM: std::sync::OnceLock<tokio::sync::Semaphore> =
  std::sync::OnceLock::new();
#[cfg(desktop)]
static BUILTIN_BROWSER_PROXY_MODE_CACHE: std::sync::OnceLock<std::sync::RwLock<String>> =
  std::sync::OnceLock::new();


mod auth_flows;
#[allow(unused_imports)]
pub use auth_flows::{AccountHealthCheckReport, HealthCheckStage};
mod direct_chat;
mod group_chat;
pub(crate) mod teamwork;
mod integrations;
#[cfg(desktop)]
pub(crate) mod local_controls;
#[cfg(desktop)]
mod muse_browser_share;
#[cfg(desktop)]
mod page_translation;
mod keep_alive;
mod notes_ops;
mod muse_network;
mod scheduler;
mod sync_ops;
mod webview_lifecycle;
mod webview_scripts;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
use webview_scripts::*;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopMemorySummary {
  pub warm_view_count: usize,
  pub idle_releasable_count: usize,
  pub keep_ready_count: usize,
  pub active_sidecar_listeners: usize,
  pub released_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPageError {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolApprovalItem {
  pub id: String,
  pub server_id: String,
  pub server_name: String,
  pub tool_name: String,
  pub arguments_json: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub requested_by: Option<String>,
  pub created_at_ms: u64,
  pub status: String,
}

struct PendingMcpToolApproval {
  item: McpToolApprovalItem,
  tx: tokio::sync::oneshot::Sender<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteExportResponse {
  pub filename: String,
  pub content: String,
  pub mime: String,
  pub mime_type: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MuseApprovalStateResponse {
  pub mode: crate::protocol_muse::MuseApprovalMode,
  pub log: Vec<crate::protocol_muse::MuseApprovalLogEntry>,
}

const MUSE_APPROVAL_MODE_MANUAL: u8 = 0;
const MUSE_APPROVAL_MODE_SMART_SAFE: u8 = 1;
const MUSE_APPROVAL_MODE_APPROVE_ALL: u8 = 2;
const MUSE_APPROVAL_LOG_CAPACITY: usize = 100;
const MUSE_HOT_ACTIVITY_TTL_MS: u64 = 30 * 60 * 1000;

pub(crate) fn parse_muse_approval_mode(
  raw: &str,
) -> Option<crate::protocol_muse::MuseApprovalMode> {
  match raw.trim().to_ascii_lowercase().as_str() {
    "manual" => Some(crate::protocol_muse::MuseApprovalMode::Manual),
    "smartsafe" | "smart_safe" | "smart-safe" => {
      Some(crate::protocol_muse::MuseApprovalMode::SmartSafe)
    }
    "approveall" | "approve_all" | "approve-all" | "all" => {
      Some(crate::protocol_muse::MuseApprovalMode::ApproveAll)
    }
    _ => None,
  }
}

pub(crate) fn muse_approval_mode_str(
  mode: crate::protocol_muse::MuseApprovalMode,
) -> &'static str {
  match mode {
    crate::protocol_muse::MuseApprovalMode::Manual => "manual",
    crate::protocol_muse::MuseApprovalMode::SmartSafe => "smartSafe",
    crate::protocol_muse::MuseApprovalMode::ApproveAll => "approveAll",
  }
}

fn muse_approval_mode_to_u8(mode: crate::protocol_muse::MuseApprovalMode) -> u8 {
  match mode {
    crate::protocol_muse::MuseApprovalMode::Manual => MUSE_APPROVAL_MODE_MANUAL,
    crate::protocol_muse::MuseApprovalMode::SmartSafe => MUSE_APPROVAL_MODE_SMART_SAFE,
    crate::protocol_muse::MuseApprovalMode::ApproveAll => MUSE_APPROVAL_MODE_APPROVE_ALL,
  }
}

fn muse_approval_mode_from_u8(val: u8) -> crate::protocol_muse::MuseApprovalMode {
  match val {
    MUSE_APPROVAL_MODE_SMART_SAFE => crate::protocol_muse::MuseApprovalMode::SmartSafe,
    MUSE_APPROVAL_MODE_APPROVE_ALL => crate::protocol_muse::MuseApprovalMode::ApproveAll,
    _ => crate::protocol_muse::MuseApprovalMode::Manual,
  }
}

pub(crate) fn resolve_effective_muse_approval_mode(
  settings: &AppSettings,
) -> crate::protocol_muse::MuseApprovalMode {
  if let Some(ref raw) = settings.muse_approval_mode {
    if let Some(mode) = parse_muse_approval_mode(raw) {
      return mode;
    }
  }
  if settings.auto_approve {
    crate::protocol_muse::MuseApprovalMode::SmartSafe
  } else {
    crate::protocol_muse::MuseApprovalMode::Manual
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerSnapshot {
  pub platform: &'static str,
  pub providers: Vec<ProviderInfo>,
  pub accounts: Vec<AccountRecord>,
  pub selected_provider_id: ProviderId,
  pub active_account: Option<AccountKey>,
  pub switching_account: Option<AccountKey>,
  pub warm_accounts: Vec<AccountKey>,
  pub last_committed: Option<AccountKey>,
  pub pending_cleanup: Vec<AccountKey>,
  pub conflicts: Vec<ConflictItem>,
  pub notice: Option<String>,
  pub modal_active: bool,
  pub settings: AppSettings,
  pub global_shortcut_active: bool,
  pub global_shortcut_error: Option<String>,
  pub group_chats_version: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub local_team_tasks_version: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub group_chats: Option<ChatHistory<GroupChatRecord>>,
  pub active_group_id: Option<String>,
  pub external_agents: Vec<ExternalAgentRecord>,
  pub cue_direct_chats_version: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub cue_direct_chats: Option<ChatHistory<CueDirectChatRecord>>,
  pub proxy_pools: Vec<ProxyPool>,
  pub account_errors: Vec<AccountPageError>,
  pub cue_browser_waiting_uuid: Option<String>,
  pub hark_browser_waiting_uuid: Option<String>,
  #[serde(default)]
  pub dot_browser_waiting_uuid: Option<String>,
  #[serde(default)]
  pub dot_oauth_authorize_url: Option<String>,
  pub official_relay_url: Option<String>,
  #[serde(default)]
  pub protocol_capture_enabled: bool,
  #[serde(default)]
  pub custom_providers: Vec<CustomProviderRecord>,
  #[serde(default)]
  pub prompt_templates: Vec<PromptTemplate>,
  #[serde(default)]
  pub notes: Vec<NoteRecord>,
  #[serde(default)]
  pub scheduled_tasks: Vec<crate::storage::ScheduledTaskRecord>,
  #[serde(default)]
  pub mcp_client_servers: Vec<McpClientServerRecord>,
  #[serde(default)]
  pub self_hosted_sync_status: crate::self_hosted_sync::SelfHostedSyncStatus,
  #[serde(default)]
  pub keep_ready_statuses: Vec<AccountKeepReadyStatus>,
  #[serde(default)]
  pub active_routes: Vec<AccountActiveRoute>,
}

impl ManagerSnapshot {
  // Switch replies and state events can reuse the two histories independently.
  pub(crate) fn for_account_switch(mut self, groups: Option<&str>, direct: Option<&str>) -> Self {
    if groups == Some(self.group_chats_version.as_str()) {
      self.group_chats = None;
    }
    if direct == Some(self.cue_direct_chats_version.as_str()) {
      self.cue_direct_chats = None;
    }
    self
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PendingLoginClearAction {
  DropEntry,
  Defer,
  ClearProfile,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeepReadyState {
  Idle,
  Waiting,
  Ready,
  Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountKeepReadyStatus {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub enabled: bool,
  pub state: KeepReadyState,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountActiveRoute {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub display_label: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub actual_proxy: Option<String>,
  pub failover_active: bool,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub pool_id: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub node_id: Option<String>,
}

pub(crate) fn redact_proxy_credentials_in_text(text: &str) -> String {
  let mut out = String::with_capacity(text.len());
  let mut rest = text;
  const SCHEMES: [&str; 6] = [
    "http://",
    "https://",
    "socks5h://",
    "socks5://",
    "socks4://",
    "socks://",
  ];
  while let Some((idx, _scheme)) = SCHEMES
    .iter()
    .filter_map(|s| rest.find(s).map(|i| (i, *s)))
    .min_by_key(|(i, _)| *i)
  {
    out.push_str(&rest[..idx]);
    let after = &rest[idx..];
    let end = after
      .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '}' | '"' | '\'' | ',' | '，' | '）' | '；' | ';'))
      .unwrap_or(after.len());
    let candidate = &after[..end];
    if candidate.contains('@') {
      out.push_str(&sanitize_proxy_display(candidate));
    } else {
      out.push_str(candidate);
    }
    rest = &after[end..];
  }
  out.push_str(rest);
  out
}

pub(crate) fn sanitize_proxy_display(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return String::new();
  }
  if let Ok(parsed) = Url::parse(trimmed) {
    let scheme = parsed.scheme();
    if let Some(host) = parsed.host_str() {
      return match parsed.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
      };
    }
  }
  if let Some((_, rhs)) = trimmed.rsplit_once('@') {
    if let Some((scheme, _)) = trimmed.split_once("://") {
      return format!("{scheme}://{rhs}");
    }
    return rhs.to_string();
  }
  trimmed.to_string()
}

// Progress never carries a proxy URL, a label or a core error string.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProxyPoolProbeProgress {
  node_id: Option<String>,
  manual_index: Option<usize>,
  latency_ms: u64,
  target_blocked: bool,
  timed_out: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPoolNodeTestResult {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub node_id: Option<String>,
  pub proxy: String,
  pub ok: bool,
  pub latency_ms: u64,
  pub target_blocked: bool,
  pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountProxyHealthResult {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub configured: bool,
  pub ok: bool,
  pub latency_ms: Option<u64>,
  /// The proxy transport reached the target, but the target refused or
  /// throttled the probe. Keep `ok` false so route failover remains safe while
  /// the UI can avoid showing a proxy-handshake error.
  pub target_blocked: bool,
  pub message: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub route_label: Option<String>,
}

#[cfg(desktop)]
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadNoticeEvent {
  pub id: u64,
  pub filename: String,
  pub status: &'static str,
  pub error: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct PendingExternalAuth {
  account_key: AccountKey,
  switch_seq: u64,
  nonce: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(desktop), allow(dead_code))]
enum DiscardedTab {
  Idle,
  Restoring,
  Failed,
}

#[cfg(desktop)]
#[derive(Debug, Clone)]
pub(crate) struct BuiltinBrowserTabEntry {
  pub id: String,
  pub label: String,
  pub url: String,
  pub title: String,
}

#[cfg(desktop)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct AppliedDesktopLayout {
  win_w_phys: u32,
  win_h_phys: u32,
  left_phys: u32,
  top_phys: u32,
  right_phys: u32,
  wv_height_phys: u32,
  active_committed_label: Option<String>,
  active_loading_label: Option<String>,
  modal_active: bool,
  group_work_behind: bool,
  warm_count: usize,
  builtin_browser_visible: bool,
  builtin_browser_phys: Option<(i32, i32, u32, u32)>,
  builtin_browser_direct_control: bool,
  builtin_browser_auto_control: bool,
  builtin_browser_active_label: Option<String>,
  builtin_browser_tab_labels: Vec<String>,
}

#[cfg(desktop)]
struct WarmDesktopEntry {
  account_key: AccountKey,
  timezone_at_load: Option<String>,
  view_instance_id: u64,
  webview_label: String,
  popup_label: Option<String>,
  paint_ready: bool,
  input_ready: bool,
  paint_ready_flag: Arc<AtomicBool>,
  input_ready_flag: Arc<AtomicBool>,
  staged_painted: bool,
  navigation_reached: bool,
  initial_proxy_load: webview_lifecycle::InitialProxyLoad,
  load_gen: Arc<AtomicU64>,
  last_url: Option<Url>,
  captured_identity_hint: Option<String>,
  watcher_running: bool,
  probe_notify: Arc<tokio::sync::Notify>,
  identity_probe: Arc<Mutex<()>>,
  last_used_ms: u64,
  warmed_at_ms: u64,
  reply_pending_until_ms: u64,
  alive_flag: Arc<AtomicBool>,
  suspended: AtomicBool,
  last_bounds: std::sync::Mutex<Option<(i32, i32, u32, u32)>>,
  input_frozen: AtomicBool,
  profile_verified: bool,
  is_hidden: AtomicBool,
  direct_control_active: AtomicBool,
  auto_control_active: AtomicBool,
  memory_low: AtomicBool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct MuseVmKeepAliveState {
  pub last_attempt_ms: u64,
  pub last_success_ms: u64,
  pub consecutive_failures: u32,
  pub next_retry_after_ms: u64,
  pub route_fingerprint: Option<String>,
  pub vm_ready: bool,
  pub channel_ready: bool,
  pub channel_last_verified_ms: u64,
}

struct ActiveSessionSlot {
  account_key: AccountKey,
  view_instance_id: u64,
  #[cfg_attr(desktop, allow(dead_code))]
  switch_seq: u64,
  committed: bool,
}

#[cfg_attr(not(desktop), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AccountQuotaEval {
  depleted: bool,
  sticky_ok: bool,
  tier: u8,
  effective_used_pct: u8,
}

#[cfg_attr(not(desktop), allow(dead_code))]
fn is_quota_value_depleted(val: &str) -> bool {
  val.contains("用尽")
    || val.contains("耗尽")
    || val.contains("DEPLETED")
    || val.contains("剩余 0")
    || val.contains("剩余0")
}

#[cfg_attr(not(desktop), allow(dead_code))]
fn is_quota_value_low(val: &str) -> bool {
  val.contains("偏低") || val.contains("LOW")
}

#[cfg_attr(not(desktop), allow(dead_code))]
fn evaluate_account_quota(acc: &AccountRecord) -> AccountQuotaEval {
  if let Some(d) = &acc.quota_detail {
    let plan_used = d.plan_used_percent.map(|p| p.min(100));
    let plan_val = d.plan_value.as_str();
    let plan_depleted = plan_used.is_some_and(|p| p >= 100) || is_quota_value_depleted(plan_val);
    let plan_low = !plan_depleted
      && (plan_used.is_some_and(|p| p >= AUTO_ROUTE_STICKY_MAX_USED_PCT)
        || is_quota_value_low(plan_val));

    let has_extra = d.extra_label.is_some()
      || d.extra_value.is_some()
      || d.extra_used_percent.is_some();
    let extra_used = d.extra_used_percent.map(|p| p.min(100));
    let extra_val = d.extra_value.as_deref().unwrap_or("");
    let extra_depleted = has_extra
      && (extra_used.is_some_and(|p| p >= 100) || is_quota_value_depleted(extra_val));
    let extra_low = has_extra
      && !extra_depleted
      && (extra_used.is_some_and(|p| p >= AUTO_ROUTE_STICKY_MAX_USED_PCT)
        || is_quota_value_low(extra_val));
    let extra_is_cap = d.extra_label.as_deref().is_some_and(|lbl| {
      let lower = lbl.to_ascii_lowercase();
      lbl.contains('月')
        || lbl.contains('周')
        || lower.contains("monthly")
        || lower.contains("weekly")
    });

    if extra_is_cap {
      if plan_depleted || extra_depleted {
        return AccountQuotaEval {
          depleted: true,
          sticky_ok: false,
          tier: 4,
          effective_used_pct: 100,
        };
      }
      let effective_used_pct = plan_used.unwrap_or(0).max(extra_used.unwrap_or(0));
      let low = plan_low || extra_low;
      return AccountQuotaEval {
        depleted: false,
        sticky_ok: !low,
        tier: if low { 1 } else { 0 },
        effective_used_pct,
      };
    }

    if plan_depleted {
      if !has_extra || extra_depleted {
        return AccountQuotaEval {
          depleted: true,
          sticky_ok: false,
          tier: 4,
          effective_used_pct: 100,
        };
      }
      return AccountQuotaEval {
        depleted: false,
        sticky_ok: !extra_low,
        tier: if extra_low { 2 } else { 1 },
        effective_used_pct: extra_used.unwrap_or(if extra_low { 90 } else { 50 }),
      };
    }

    let sticky_ok = !plan_low;
    let effective_used_pct = plan_used.unwrap_or(if plan_low { 90 } else { 50 });
    return AccountQuotaEval {
      depleted: false,
      sticky_ok,
      tier: if plan_low { 1 } else { 0 },
      effective_used_pct,
    };
  }

  if let Some(rem) = acc.quota_percent {
    let used = 100u8.saturating_sub(rem.min(100));
    if used >= 100 || acc.quota_text.as_deref().is_some_and(is_quota_value_depleted) {
      return AccountQuotaEval {
        depleted: true,
        sticky_ok: false,
        tier: 4,
        effective_used_pct: 100,
      };
    }
    let low = used >= AUTO_ROUTE_STICKY_MAX_USED_PCT
      || acc.quota_text.as_deref().is_some_and(is_quota_value_low);
    return AccountQuotaEval {
      depleted: false,
      sticky_ok: !low,
      tier: if low { 1 } else { 0 },
      effective_used_pct: used,
    };
  }

  if let Some(txt) = acc.quota_text.as_deref() {
    if is_quota_value_depleted(txt) {
      return AccountQuotaEval {
        depleted: true,
        sticky_ok: false,
        tier: 4,
        effective_used_pct: 100,
      };
    }
    if is_quota_value_low(txt) {
      return AccountQuotaEval {
        depleted: false,
        sticky_ok: false,
        tier: 1,
        effective_used_pct: 90,
      };
    }
  }

  AccountQuotaEval {
    depleted: false,
    sticky_ok: true,
    tier: 3,
    effective_used_pct: 50,
  }
}

#[cfg(desktop)]
#[derive(Default)]
struct WarmHistory(VecDeque<AccountKey>);

#[cfg(desktop)]
impl WarmHistory {
  fn from_usage(store: &AccountsStoreFile, now: u64) -> Self {
    let mut recent = Self::default();
    for sample in store.usage_metrics.iter().rev().filter(|s| {
      s.ok && s.timestamp_ms <= now && now - s.timestamp_ms <= 7 * 86_400_000
    }).take(32) {
      recent.0.push_front(AccountKey {
        provider_id: sample.provider_id.clone(),
        uuid: sample.account_uuid.clone(),
      });
    }
    recent
  }

  fn record(&mut self, key: &AccountKey) {
    if self.0.back() == Some(key) { return; }
    if self.0.len() >= 32 { self.0.pop_front(); }
    self.0.push_back(key.clone());
  }

  fn score(&self, account: &AccountRecord) -> usize {
    self.0.iter().rev().enumerate()
      .filter(|(_, key)| key.provider_id == account.provider_id && key.uuid == account.uuid)
      .map(|(i, _)| 32 / (1 + i / 3))
      .sum()
  }

  fn target(&self, cap: usize) -> usize {
    // Leave space for deliberate hover/click warmups instead of filling every
    // slot with guesses when the user normally only switches between two tabs.
    let distinct = self.0.iter().rev().take(12).collect::<HashSet<_>>().len();
    cap.min((distinct + 1).max(3))
  }

  fn idle_expired(last_used: u64, warmed_at: u64, now: u64, idle_ms: u64, recent: bool) -> bool {
    // A speculative page may never be selected. Give used, recent pages one
    // extra idle interval, without making a small pool permanently resident.
    let limit = if last_used != 0 && recent { idle_ms.saturating_mul(2) } else { idle_ms };
    idle_ms > 0 && now.saturating_sub(last_used.max(warmed_at)) >= limit
  }
}

struct InnerState {
  store_path: PathBuf,
  app_data_dir: PathBuf,
  store: AccountsStoreFile,
  conflicts: Vec<ConflictItem>,
  selected_provider_id: ProviderId,
  active_slot: Option<ActiveSessionSlot>,
  #[cfg(mobile)]
  network_view_id: Option<u64>,
  last_active_per_provider: HashMap<ProviderId, AccountKey>,
  #[cfg(desktop)]
  warm_pool: HashMap<AccountKey, WarmDesktopEntry>,
  #[cfg(desktop)]
  warm_history: WarmHistory,
  #[cfg(desktop)]
  prewarm_failed: HashSet<AccountKey>,
  /// 被闲置回收或保温池上限挤掉的时间。冷却期内预测预热不再把它整页加载回来。
  #[cfg(desktop)]
  reclaimed_at: HashMap<AccountKey, u64>,
  #[cfg(desktop)]
  cookie_checked_at: HashMap<AccountKey, u64>,
  vault_last_backup_at: HashMap<AccountKey, u64>,
  #[cfg_attr(not(desktop), allow(dead_code))]
  vault_last_heal_at: HashMap<AccountKey, u64>,
  keep_alive_last_at: HashMap<AccountKey, u64>,
  muse_vm_keep_alive_state: HashMap<AccountKey, MuseVmKeepAliveState>,
  #[cfg(desktop)]
  in_flight_group_members: HashMap<AccountKey, usize>,
  in_flight_protocol_muse: HashMap<AccountKey, usize>,
  recent_muse_activity_ms: HashMap<AccountKey, u64>,
  group_context_synced: HashMap<(String, AccountKey), (u64, u64)>,
  group_member_locks: HashMap<AccountKey, Arc<tokio::sync::Mutex<()>>>,
  #[cfg_attr(not(desktop), allow(dead_code))]
  group_channel_last_account: HashMap<(String, ProviderId), AccountKey>,
  #[cfg_attr(not(desktop), allow(dead_code))]
  account_last_assigned_ms: HashMap<AccountKey, u64>,
  #[cfg_attr(not(desktop), allow(dead_code))]
  account_cooldown_until_ms: HashMap<AccountKey, u64>,
  account_page_errors: HashMap<AccountKey, String>,
  cookie_identity_hints: HashMap<AccountKey, String>,
  recent_synced_cookie_keys: HashMap<AccountKey, u64>,
  pending_external_auth: Option<PendingExternalAuth>,
  cue_browser_waiting_uuid: Option<String>,
  hark_browser_waiting_uuid: Option<String>,
  dot_browser_waiting_uuid: Option<String>,
  dot_oauth_authorize_url: Option<String>,
  xiaodou_pending_clear: HashSet<AccountKey>,
  xiaodou_sms_pre_cookies: HashMap<String, Vec<platform::ImportedCookieSpec>>,
  notice: Option<String>,
  modal_active: bool,
  #[cfg_attr(not(desktop), allow(dead_code))]
  desktop_drawer_open: bool,
  #[cfg_attr(not(desktop), allow(dead_code))]
  desktop_left_pane_width: f64,
  #[cfg_attr(not(desktop), allow(dead_code))]
  desktop_top_offset: f64,
  #[cfg_attr(not(desktop), allow(dead_code))]
  desktop_css_zoom_x: f64,
  #[cfg_attr(not(desktop), allow(dead_code))]
  desktop_css_zoom_y: f64,
  #[cfg(desktop)]
  last_applied_layout: std::sync::Mutex<Option<AppliedDesktopLayout>>,
  #[cfg(desktop)]
  builtin_browser_visible: bool,
  #[cfg(desktop)]
  builtin_browser_rect: Option<(f64, f64, f64, f64)>,
  #[cfg(desktop)]
  builtin_browser_direct_control: bool,
  #[cfg(desktop)]
  builtin_browser_auto_control: bool,
  #[cfg(desktop)]
  muse_browser_share: Option<muse_browser_share::BrowserShare>,
  #[cfg(desktop)]
  muse_plugin_state: muse_browser_share::MusePluginRuntimeStatusState,
  #[cfg(desktop)]
  builtin_browser_tabs: Vec<BuiltinBrowserTabEntry>,
  /// 为省内存已关闭网页的后台标签：标签、标题和地址保留，切回时重新加载。
  #[cfg(desktop)]
  builtin_browser_discarded_tabs: HashMap<String, DiscardedTab>,
  /// 每个标签最近一次处于当前标签的时间，用来判断是否闲置。
  #[cfg(desktop)]
  builtin_browser_tab_last_active_ms: HashMap<String, u64>,
  #[cfg(desktop)]
  builtin_browser_active_tab_id: Option<String>,
  #[cfg(desktop)]
  builtin_browser_next_tab_seq: u64,
  #[cfg(desktop)]
  builtin_browser_applied_proxy: Option<String>,
  #[cfg(desktop)]
  builtin_browser_proxy_blocked_error: Option<String>,
  #[cfg(desktop)]
  builtin_browser_blocked_tabs: Vec<(String, String)>,
  #[cfg(desktop)]
  builtin_browser_recoverable_tabs: Vec<crate::builtin_browser::BuiltinBrowserRecoverableTab>,
  account_keep_ready_gen: HashMap<AccountKey, u64>,
  account_edit_revisions: HashMap<AccountKey, u64>,
  keep_ready_waiting_reasons: HashMap<AccountKey, String>,
  keep_ready_errors: HashMap<AccountKey, String>,
  global_shortcut_active: bool,
  global_shortcut_error: Option<String>,
  active_group_id: Option<String>,
  lan_sync_cancel: Option<tokio::sync::oneshot::Sender<()>>,
  active_relay_drop: Option<crate::sync_bundle::ActiveRelayDrop>,
  pending_open_urls: HashMap<AccountKey, String>,
  protocol_capture_enabled: bool,
  self_hosted_sync_status: crate::self_hosted_sync::SelfHostedSyncStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedMediaPayload {
  pub filename: String,
  pub mime_type: String,
  pub size_bytes: u64,
  pub data_base64: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub text_content: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProtocolCaptureResponse {
  pub filename: String,
  pub saved_path: Option<String>,
  pub app_data_path: String,
  pub download_id: Option<u64>,
  pub entry_count: usize,
  pub script_hint_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSyncBundleResponse {
  pub snapshot: ManagerSnapshot,
  pub summary: crate::sync_bundle::SyncImportSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportChatMarkdownResponse {
  pub filename: String,
  pub saved_path: Option<String>,
  pub download_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanQrResult {
  pub content: String,
  pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XiaodouQrStartResult {
  pub token: String,
  pub qr_data_url: String,
  pub expire_time: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XiaodouQrPollResult {
  pub status: String,
  pub message: Option<String>,
  pub snapshot: Option<ManagerSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XiaodouSmsSendResponse {
  pub retry_after_secs: u64,
  pub message: String,
}

#[cfg(any(desktop, target_os = "android"))]
#[derive(Default)]
struct PendingCueLoginState {
  nonces: HashMap<
    String,
    (
      String,
      Option<tokio::sync::oneshot::Sender<Result<ManagerSnapshot, String>>>,
    ),
  >,
  latest_uuid: Option<String>,
  #[cfg(desktop)]
  last_browser_open: Option<(String, u64)>,
  #[cfg(desktop)]
  last_oauth_urls: HashMap<String, String>,
}

#[derive(Default)]
struct PendingHarkLoginState {
  nonces: HashMap<String, (String, String, Option<String>)>,
  latest_nonce: Option<String>,
  #[cfg(mobile)]
  last_browser_open: Option<(String, u64)>,
  #[allow(dead_code)]
  last_oauth_urls: HashMap<String, String>,
}

struct DotOAuthPending {
  uuid: String,
  state: String,
  code_verifier: String,
  redirect_uri: String,
  #[allow(dead_code)]
  auth_url: String,
  cancel_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

const MAX_PROTOCOL_AUTO_APPROVALS: usize = 6;

fn merge_protocol_reply_text(base: &str, incoming: &str) -> String {
  if base.trim().is_empty() {
    incoming.to_string()
  } else if incoming.trim().is_empty() {
    base.to_string()
  } else if incoming.starts_with(base) {
    incoming.to_string()
  } else {
    format!("{}\n\n{}", base.trim_end(), incoming)
  }
}

fn contains_ascii_word_phrase(haystack_lower: &str, phrase: &str) -> bool {
  let bytes = haystack_lower.as_bytes();
  let mut offset = 0usize;
  while let Some(pos) = haystack_lower[offset..].find(phrase) {
    let start = offset + pos;
    let end = start + phrase.len();
    let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
    let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
    if before_ok && after_ok {
      return true;
    }
    offset = start + 1;
  }
  false
}

fn is_dangerous_protocol_approval(approval: &DirectApprovalRequest) -> bool {
  if approval
    .options
    .iter()
    .any(|o| o.decision.trim_start().starts_with('{') || o.decision.contains("secretId"))
  {
    return true;
  }
  let hint = approval.display_hint.as_deref().unwrap_or("");
  let combined = format!("{} {}", approval.summary, hint);
  let cjk_terms = [
    "删除",
    "移除",
    "注销",
    "清空",
    "退出登录",
    "退出账户",
    "确认退出",
    "支付",
    "付款",
    "购买",
    "订阅",
    "充值",
    "转账",
    "密码",
    "更改邮箱",
    "停用",
    "封禁",
    "银行卡",
    "信用卡",
  ];
  if cjk_terms.iter().any(|t| combined.contains(t)) {
    return true;
  }
  let lower = combined.to_ascii_lowercase();
  let ascii_terms = [
    "delete",
    "remove",
    "logout",
    "log out",
    "sign out",
    "payment",
    "purchase",
    "billing",
    "checkout",
    "subscribe",
    "charge",
    "transfer",
    "password",
    "deactivate",
    "reset account",
    "cardfill",
    "card_fill",
    "credit card",
    "credential",
    "oauth_revoke",
    "account_delete",
    "rm -rf",
    "format_disk",
  ];
  ascii_terms
    .iter()
    .any(|t| contains_ascii_word_phrase(&lower, t))
}

fn pick_protocol_auto_approve_decision(
  provider_id: &ProviderId,
  approval: &DirectApprovalRequest,
) -> Option<String> {
  if is_dangerous_protocol_approval(approval) {
    return None;
  }
  if provider_id.is_muse() {
    for target in [
      "allow_once",
      "allow",
      "allow_session",
      "allow_always",
      "approve",
      "approve_once",
      "allow_this_time",
      "grant",
      "accept",
      "confirm",
    ] {
      if let Some(opt) = approval
        .options
        .iter()
        .find(|o| !o.destructive && o.decision.trim().eq_ignore_ascii_case(target))
      {
        return Some(opt.decision.clone());
      }
    }
    if let Some(opt) = approval.options.iter().find(|o| {
      if o.destructive {
        return false;
      }
      let low = o.decision.trim().to_ascii_lowercase();
      low.starts_with("allow") || low.starts_with("approve")
    }) {
      return Some(opt.decision.clone());
    }
    if approval.options.is_empty() {
      return Some("allow_once".to_string());
    }
    return None;
  }
  if provider_id.is_hark() {
    for target in ["approve", "allow", "allow_once"] {
      if let Some(opt) = approval
        .options
        .iter()
        .find(|o| !o.destructive && o.decision.trim().eq_ignore_ascii_case(target))
      {
        return Some(opt.decision.clone());
      }
    }
    return None;
  }
  None
}

fn pick_muse_auto_approve_decision(approval: &DirectApprovalRequest) -> Option<String> {
  pick_protocol_auto_approve_decision(&ProviderId::muse(), approval)
}

#[allow(clippy::too_many_arguments)]
async fn auto_resolve_protocol_approvals(
  provider_id: &ProviderId,
  proxy_url: Option<&Url>,
  cookie_header: &str,
  bound_thread_url: Option<&str>,
  auto_approve_flag: &AtomicBool,
  allow_auto_approve: bool,
  initial_outcome: crate::protocol_client::ProtocolOutcome<crate::protocol_client::ProtocolReply>,
  progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> crate::protocol_client::ProtocolOutcome<crate::protocol_client::ProtocolReply> {
  if !allow_auto_approve || !(provider_id.is_muse() || provider_id.is_hark()) {
    return initial_outcome;
  }
  let mut base_text = String::new();
  let mut last_thread_url = bound_thread_url.map(ToString::to_string);
  let mut seen_ids = HashSet::new();
  let mut rounds = 0usize;
  let mut outcome = initial_outcome;

  while let crate::protocol_client::ProtocolOutcome::NeedsApproval {
    partial_text,
    thread_url,
    approval,
  } = outcome
  {
    base_text = merge_protocol_reply_text(&base_text, &partial_text);
    if let Some(u) = thread_url {
      last_thread_url = Some(u);
    }
    if !auto_approve_flag.load(Ordering::SeqCst)
      || rounds >= MAX_PROTOCOL_AUTO_APPROVALS
      || approval.approval_id.trim().is_empty()
      || !seen_ids.insert(approval.approval_id.clone())
    {
      return crate::protocol_client::ProtocolOutcome::NeedsApproval {
        partial_text: base_text,
        thread_url: last_thread_url,
        approval,
      };
    }
    let Some(decision) = pick_protocol_auto_approve_decision(provider_id, &approval) else {
      return crate::protocol_client::ProtocolOutcome::NeedsApproval {
        partial_text: base_text,
        thread_url: last_thread_url,
        approval,
      };
    };
    rounds += 1;
    crate::applog!(
      "[protocol-auto-approve] {:?} round={} aid={} decision={}",
      provider_id, rounds, approval.approval_id, decision
    );

    let (step_tx, step_handle) = if let Some(ref outer_tx) = progress_tx {
      let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
      let outer = outer_tx.clone();
      let base_snapshot = base_text.clone();
      let handle = tauri::async_runtime::spawn(async move {
        while let Some(chunk) = rx.recv().await {
          let _ = outer.send(merge_protocol_reply_text(&base_snapshot, &chunk));
        }
      });
      (Some(tx), Some(handle))
    } else {
      (None, None)
    };

    let next_outcome = if provider_id.is_muse() {
      crate::protocol_muse::resolve_approval_and_resume(
        proxy_url,
        cookie_header,
        &approval.approval_id,
        &decision,
        approval.message_revision,
        approval.allow_always_scope.as_deref(),
        step_tx,
      )
      .await
    } else {
      let cid = approval
        .conversation_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .or_else(|| {
          last_thread_url
            .as_deref()
            .and_then(crate::protocol_hark::parse_hark_cid_from_thread_url)
        })
        .unwrap_or_default();
      let did = approval.dispatch_id.as_deref().unwrap_or("");
      crate::protocol_hark::resolve_approval_and_resume(
        proxy_url,
        cookie_header,
        &cid,
        did,
        &approval.approval_id,
        &decision,
        step_tx,
      )
      .await
    };

    if let Some(handle) = step_handle {
      let _ = handle.await;
    }
    outcome = next_outcome;
  }

  match outcome {
    crate::protocol_client::ProtocolOutcome::Ok(mut reply) => {
      reply.text = merge_protocol_reply_text(&base_text, &reply.text);
      if reply.thread_url.is_none() {
        reply.thread_url = last_thread_url;
      }
      crate::protocol_client::ProtocolOutcome::Ok(reply)
    }
    crate::protocol_client::ProtocolOutcome::FallbackWebView(_)
      if rounds > 0 && !base_text.trim().is_empty() =>
    {
      crate::protocol_client::ProtocolOutcome::Ok(crate::protocol_client::ProtocolReply {
        text: base_text,
        media: Vec::new(),
        thread_url: last_thread_url,
      })
    }
    other => other,
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationClickTarget {
  pub kind: String,
  pub provider_id: Option<String>,
  pub account_uuid: Option<String>,
  pub group_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiReplyNotificationPayload {
  pub kind: String,
  pub title: String,
  pub body: String,
  pub provider_id: Option<String>,
  pub account_uuid: Option<String>,
  pub group_id: Option<String>,
  pub play_sound: bool,
  pub show_popup: bool,
  pub only_when_background: bool,
  pub window_focused: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountMetaPatchEvent {
  pub provider_id: ProviderId,
  pub account_uuid: String,
  pub alias: String,
  pub auto_alias: bool,
  pub remark: Option<String>,
  pub account_email: Option<String>,
  pub account_email_manual: bool,
  pub agent_name: Option<String>,
  pub avatar_url: Option<String>,
  pub quota_text: Option<String>,
  pub quota_percent: Option<u8>,
  pub quota_detail: Option<QuotaDetail>,
  pub auth_state: AuthState,
  pub cookie_expires_at_ms: Option<u64>,
  pub cookie_session_only: bool,
  pub page_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStreamDeltaEvent {
  pub kind: &'static str,
  pub provider_id: Option<String>,
  pub account_uuid: Option<String>,
  pub group_id: Option<String>,
  pub msg_id: String,
  pub content: String,
  pub history_version: String,
}

pub(crate) fn is_pure_stream_delta(
  persist: bool,
  prev_status: GroupReplyStatus,
  next_status: GroupReplyStatus,
  has_extra_updates: bool,
) -> bool {
  !persist
    && prev_status == GroupReplyStatus::Streaming
    && next_status == GroupReplyStatus::Streaming
    && !has_extra_updates
}

#[derive(Debug, Clone)]
pub(crate) enum PlannedProxyTarget {
  Pool {
    pool_name: String,
    total_nodes: usize,
    route_label: Option<String>,
    #[cfg_attr(not(test), allow(dead_code))]
    primary_url: Option<String>,
    #[cfg_attr(not(test), allow(dead_code))]
    fallback_url: Option<String>,
    probe_urls: Vec<String>,
  },
  Single {
    resolved: String,
    route_label: Option<String>,
  },
  Unready {
    message: String,
    route_label: Option<String>,
  },
  None,
}

#[derive(Debug, Clone)]
pub(crate) struct PlannedAccountProxyProbe {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub target: PlannedProxyTarget,
}

const INITIAL_SWITCH_SEQ: u64 = 1;

#[cfg(desktop)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PrewarmMode {
  Background,
  KeepReady,
  GroupChat,
}

pub struct SessionManager {
  current_seq: Arc<AtomicU64>,
  active_view_id: Arc<AtomicU64>,
  view_counter: AtomicU64,
  last_sync_timestamp: AtomicU64,
  minimize_to_tray: AtomicBool,
  auto_approve: AtomicBool,
  muse_approval_mode: AtomicU8,
  muse_approval_log: std::sync::Mutex<VecDeque<crate::protocol_muse::MuseApprovalLogEntry>>,
  chrome_cdp_pool: crate::chrome_cdp::ChromeCdpPool,
  persistent_keep_alive_enabled: AtomicBool,
  ui_zoom_percent: AtomicU16,
  protocol_capture: AtomicBool,
  main_window_focused: AtomicBool,
  singbox_ready: AtomicBool,
  singbox_ready_notify: Arc<tokio::sync::Notify>,
  notification_seq: std::sync::atomic::AtomicI32,
  notification_targets: std::sync::Mutex<HashMap<i32, NotificationClickTarget>>,
  alerted_account_states: std::sync::Mutex<HashSet<(AccountKey, String)>>,
  store_mutation_version: AtomicU64,
  last_pushed_mutation_version: AtomicU64,
  cloud_push_notify: Arc<tokio::sync::Notify>,
  store_save_notify: Arc<tokio::sync::Notify>,
  store_disk_write_lock: tokio::sync::Mutex<()>,
  team_dispatch_lock: tokio::sync::Mutex<()>,
  team_cancels: std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
  team_planning_cancels: std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
  #[cfg(desktop)]
  muse_network_windows: std::sync::Mutex<HashMap<AccountKey, HashSet<String>>>,
  store_disk_revision: AtomicU64,
  store_disk_written_revision: AtomicU64,
  last_written_chats_sig: std::sync::Mutex<Option<(String, String)>>,
  last_written_notes_sig: std::sync::Mutex<Option<u64>>,
  // Serialize profile deletion and incoming sync writes without holding inner across I/O.
  profile_mutation_lock: tokio::sync::Mutex<()>,
  proxy_config_lock: tokio::sync::Mutex<()>,
  proxy_config_version: AtomicU64,
  proxy_pool_test_semaphore: Arc<tokio::sync::Semaphore>,
  account_edit_locks: std::sync::Mutex<HashMap<AccountKey, Arc<tokio::sync::Mutex<()>>>>,
  settings_update_seq: AtomicU64,
  #[cfg(test)]
  force_disk_write_error: AtomicBool,
  last_emitted_snapshot: std::sync::Mutex<Option<(u64, String, String)>>,
  #[cfg_attr(not(desktop), allow(dead_code))]
  last_tray_menu_hash: AtomicU64,
  auth_sync_push_seq: AtomicU64,
  last_resume_pull_ms: AtomicU64,
  webdav_sync_lock: tokio::sync::Mutex<()>,
  #[cfg(desktop)]
  download_counter: AtomicU64,
  #[cfg(desktop)]
  recent_downloads: std::sync::Mutex<HashMap<u64, PathBuf>>,
  #[cfg(desktop)]
  group_worker_semaphore: Arc<tokio::sync::Semaphore>,
  #[cfg(any(desktop, target_os = "android"))]
  cue_login_state: std::sync::Mutex<PendingCueLoginState>,
  hark_login_state: std::sync::Mutex<PendingHarkLoginState>,
  dot_oauth_pending: std::sync::Mutex<Option<DotOAuthPending>>,
  direct_inflight_cancels:
    std::sync::Mutex<HashMap<(ProviderId, String, String), tokio::sync::oneshot::Sender<()>>>,
  cue_listeners: std::sync::Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>,
  cue_account_turn_locks: std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
  group_cue_watchers: std::sync::Mutex<HashMap<String, (String, tokio::sync::watch::Sender<bool>)>>,
  group_webview_interactions:
    std::sync::Mutex<HashMap<String, tokio::sync::oneshot::Sender<(String, Option<String>)>>>,
  #[cfg(desktop)]
  browser_bridge: Arc<crate::browser_bridge::BrowserBridgeRuntime>,
  #[cfg(desktop)]
  local_controls: local_controls::Controls,
  #[cfg(desktop)]
  builtin_browser_cancel: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
  #[cfg(desktop)]
  builtin_browser_ownership: Arc<tokio::sync::RwLock<()>>,
  #[cfg(desktop)]
  builtin_browser_paused: Arc<AtomicBool>,
  #[cfg(desktop)]
  builtin_browser_pause_notify: Arc<tokio::sync::Notify>,
  #[cfg(desktop)]
  builtin_browser_proxy_rebuild_seq: AtomicU64,
  #[cfg(desktop)]
  muse_plugin_op_lock: tokio::sync::Mutex<()>,
  #[cfg(desktop)]
  muse_plugin_tab_create_lock: tokio::sync::Mutex<()>,
  #[cfg(desktop)]
  im_channels: Arc<crate::im_channel::ImChannelRuntime>,
  self_hosted_rt: Arc<crate::self_hosted_sync::SelfHostedRealtimeRuntime>,
  mcp_pending_approvals: std::sync::Mutex<HashMap<String, PendingMcpToolApproval>>,
  inner: Mutex<InnerState>,
}

impl SessionManager {
  pub fn new(app_data_dir: PathBuf) -> Self {
    #[cfg(not(test))]
    crate::proxy_bridge::automatic::initialize(&app_data_dir);
    let store_path = app_data_dir.join("accounts.json");
    let mut loaded = load_or_migrate_store(&store_path);
    load_sharded_history_into_store(&app_data_dir, &mut loaded.store);
    #[cfg(desktop)]
    for pool in &mut loaded.store.proxy_pools {
      crate::singbox_sidecar::refresh_node_support(&mut pool.subscription_nodes);
    }
    #[cfg(desktop)]
    Self::set_cached_builtin_browser_proxy_mode(&loaded.store.settings.builtin_browser_proxy_mode);
    let mut healed_task_names = false;
    for acc in &mut loaded.store.accounts {
      let reset_alias = if acc.provider_id.is_muse() {
        Self::is_stale_muse_alias(acc)
      } else {
        Self::is_task_like_agent_name(&acc.alias)
      };
      if acc.agent_name.as_deref().is_some_and(|s| Self::is_agent_name_noise(&acc.provider_id, s)) {
        acc.agent_name = None;
        healed_task_names = true;
      }
      if reset_alias {
        acc.alias = if acc.auth_state == AuthState::Authenticated {
          "已登录账号".to_string()
        } else {
          "待登录账号".to_string()
        };
        acc.auto_alias = true;
        healed_task_names = true;
      }
    }
    if let Some(ref inline_sound) = loaded.store.settings.reply_sound_custom_data_url {
      if inline_sound.starts_with("data:audio/")
        && write_offloaded_custom_reply_sound(&app_data_dir, inline_sound).is_ok()
      {
        loaded.store.settings.reply_sound_custom_data_url =
          Some(CUSTOM_REPLY_SOUND_FILE_SENTINEL.to_string());
        healed_task_names = true;
      }
    }
    let last_written_chats_sig = std::sync::Mutex::new(None);
    let last_written_notes_sig = std::sync::Mutex::new(None);
    if healed_task_names {
      let _ = save_store_sharded_atomic(
        &store_path,
        &loaded.store,
        &last_written_chats_sig,
        &last_written_notes_sig,
      );
    }
    crate::providers::sync_custom_providers(&loaded.store.custom_providers);
    let initial_minimize = loaded.store.settings.minimize_to_tray;
    let initial_muse_mode = resolve_effective_muse_approval_mode(&loaded.store.settings);
    let initial_auto_approve =
      initial_muse_mode != crate::protocol_muse::MuseApprovalMode::Manual;
    let initial_persistent_keep_alive = loaded.store.settings.persistent_keep_alive_enabled;
    let initial_ui_zoom = normalize_ui_zoom_percent(loaded.store.settings.ui_zoom_percent);
    let initial_provider = loaded
      .store
      .last_committed
      .as_ref()
      .map(|k| k.provider_id.clone())
      .filter(|pid| {
        resolve_provider(pid).is_some_and(|spec| spec.info.enabled)
      })
      .unwrap_or_else(ProviderId::muse);
    #[cfg(desktop)]
    let initial_bridge_cfg = loaded.store.settings.browser_bridge.clone();
    #[cfg(desktop)]
    let warm_history = WarmHistory::from_usage(&loaded.store, now_ms());
    #[cfg(desktop)]
    let browser_bridge =
      crate::browser_bridge::BrowserBridgeRuntime::new(app_data_dir.clone(), initial_bridge_cfg);
    #[cfg(desktop)]
    let im_channels = crate::im_channel::ImChannelRuntime::new();
    let self_hosted_rt = crate::self_hosted_sync::SelfHostedRealtimeRuntime::new();
    self_hosted_rt.set_outbox_dir(&app_data_dir);

    Self {
      current_seq: Arc::new(AtomicU64::new(INITIAL_SWITCH_SEQ)),
      active_view_id: Arc::new(AtomicU64::new(0)),
      view_counter: AtomicU64::new(1),
      last_sync_timestamp: AtomicU64::new(0),
      minimize_to_tray: AtomicBool::new(initial_minimize),
      auto_approve: AtomicBool::new(initial_auto_approve),
      muse_approval_mode: AtomicU8::new(muse_approval_mode_to_u8(initial_muse_mode)),
      muse_approval_log: std::sync::Mutex::new(VecDeque::with_capacity(MUSE_APPROVAL_LOG_CAPACITY)),
      chrome_cdp_pool: crate::chrome_cdp::ChromeCdpPool::new(),
      persistent_keep_alive_enabled: AtomicBool::new(initial_persistent_keep_alive),
      ui_zoom_percent: AtomicU16::new(initial_ui_zoom),
      protocol_capture: AtomicBool::new(false),
      main_window_focused: AtomicBool::new(true),
      singbox_ready: AtomicBool::new(false),
      singbox_ready_notify: Arc::new(tokio::sync::Notify::new()),
      notification_seq: std::sync::atomic::AtomicI32::new(100),
      notification_targets: std::sync::Mutex::new(HashMap::new()),
      alerted_account_states: std::sync::Mutex::new(HashSet::new()),
      store_mutation_version: AtomicU64::new(0),
      last_pushed_mutation_version: AtomicU64::new(0),
      cloud_push_notify: Arc::new(tokio::sync::Notify::new()),
      store_save_notify: Arc::new(tokio::sync::Notify::new()),
      store_disk_write_lock: tokio::sync::Mutex::new(()),
      team_dispatch_lock: tokio::sync::Mutex::new(()),
      team_cancels: std::sync::Mutex::new(HashMap::new()),
      team_planning_cancels: std::sync::Mutex::new(HashMap::new()),
      #[cfg(desktop)]
      muse_network_windows: std::sync::Mutex::new(HashMap::new()),
      store_disk_revision: AtomicU64::new(0),
      store_disk_written_revision: AtomicU64::new(0),
      last_written_chats_sig,
      last_written_notes_sig,
      profile_mutation_lock: tokio::sync::Mutex::new(()),
      proxy_config_lock: tokio::sync::Mutex::new(()),
      proxy_config_version: AtomicU64::new(0),
      proxy_pool_test_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
      account_edit_locks: std::sync::Mutex::new(HashMap::new()),
      settings_update_seq: AtomicU64::new(0),
      #[cfg(test)]
      force_disk_write_error: AtomicBool::new(false),
      last_emitted_snapshot: std::sync::Mutex::new(None),
      last_tray_menu_hash: AtomicU64::new(0),
      auth_sync_push_seq: AtomicU64::new(0),
      last_resume_pull_ms: AtomicU64::new(0),
      webdav_sync_lock: tokio::sync::Mutex::new(()),
      #[cfg(desktop)]
      download_counter: AtomicU64::new(1),
      #[cfg(desktop)]
      recent_downloads: std::sync::Mutex::new(HashMap::new()),
      #[cfg(desktop)]
      group_worker_semaphore: Arc::new(tokio::sync::Semaphore::new(GROUP_MAX_CONCURRENT_WORKERS)),
      #[cfg(any(desktop, target_os = "android"))]
      cue_login_state: std::sync::Mutex::new(PendingCueLoginState::default()),
      hark_login_state: std::sync::Mutex::new(PendingHarkLoginState::default()),
      dot_oauth_pending: std::sync::Mutex::new(None),
      direct_inflight_cancels: std::sync::Mutex::new(HashMap::new()),
      cue_listeners: std::sync::Mutex::new(HashMap::new()),
      cue_account_turn_locks: std::sync::Mutex::new(HashMap::new()),
      group_cue_watchers: std::sync::Mutex::new(HashMap::new()),
      group_webview_interactions: std::sync::Mutex::new(HashMap::new()),
      #[cfg(desktop)]
      browser_bridge,
      #[cfg(desktop)]
      local_controls: local_controls::Controls::default(),
      #[cfg(desktop)]
      builtin_browser_cancel: std::sync::Mutex::new(None),
      #[cfg(desktop)]
      builtin_browser_ownership: Arc::new(tokio::sync::RwLock::new(())),
      #[cfg(desktop)]
      builtin_browser_paused: Arc::new(AtomicBool::new(false)),
      #[cfg(desktop)]
      builtin_browser_pause_notify: Arc::new(tokio::sync::Notify::new()),
      #[cfg(desktop)]
      builtin_browser_proxy_rebuild_seq: AtomicU64::new(0),
      #[cfg(desktop)]
      muse_plugin_op_lock: tokio::sync::Mutex::new(()),
      #[cfg(desktop)]
      muse_plugin_tab_create_lock: tokio::sync::Mutex::new(()),
      #[cfg(desktop)]
      im_channels,
      self_hosted_rt,
      mcp_pending_approvals: std::sync::Mutex::new(HashMap::new()),
      inner: Mutex::new(InnerState {
        store_path,
        app_data_dir,
        store: loaded.store,
        conflicts: loaded.conflicts,
        selected_provider_id: initial_provider,
        active_slot: None,
        #[cfg(mobile)]
        network_view_id: None,
        last_active_per_provider: HashMap::new(),
        #[cfg(desktop)]
        warm_pool: HashMap::new(),
        #[cfg(desktop)]
        warm_history,
        #[cfg(desktop)]
        prewarm_failed: HashSet::new(),
        #[cfg(desktop)]
        reclaimed_at: HashMap::new(),
        #[cfg(desktop)]
        cookie_checked_at: HashMap::new(),
        vault_last_backup_at: HashMap::new(),
        vault_last_heal_at: HashMap::new(),
        keep_alive_last_at: HashMap::new(),
        muse_vm_keep_alive_state: HashMap::new(),
        #[cfg(desktop)]
        in_flight_group_members: HashMap::new(),
        in_flight_protocol_muse: HashMap::new(),
        recent_muse_activity_ms: HashMap::new(),
        group_context_synced: HashMap::new(),
        group_member_locks: HashMap::new(),
        group_channel_last_account: HashMap::new(),
        account_last_assigned_ms: HashMap::new(),
        account_cooldown_until_ms: HashMap::new(),
        account_page_errors: HashMap::new(),
        cookie_identity_hints: HashMap::new(),
        recent_synced_cookie_keys: HashMap::new(),
        pending_external_auth: None,
        cue_browser_waiting_uuid: None,
        hark_browser_waiting_uuid: None,
        dot_browser_waiting_uuid: None,
        dot_oauth_authorize_url: None,
        xiaodou_pending_clear: HashSet::new(),
        xiaodou_sms_pre_cookies: HashMap::new(),
        notice: loaded.startup_notice,
        modal_active: false,
        desktop_drawer_open: false,
        desktop_left_pane_width: LEFT_PANE_WIDTH,
        desktop_top_offset: DESKTOP_WEBVIEW_TOP_OFFSET,
        desktop_css_zoom_x: 1.0,
        desktop_css_zoom_y: 1.0,
        #[cfg(desktop)]
        last_applied_layout: std::sync::Mutex::new(None),
        #[cfg(desktop)]
        builtin_browser_visible: false,
        #[cfg(desktop)]
        builtin_browser_rect: None,
        #[cfg(desktop)]
        builtin_browser_direct_control: false,
        #[cfg(desktop)]
        builtin_browser_auto_control: false,
        #[cfg(desktop)]
        muse_browser_share: None,
        #[cfg(desktop)]
        muse_plugin_state: muse_browser_share::MusePluginRuntimeStatusState::default(),
        #[cfg(desktop)]
        builtin_browser_tabs: Vec::new(),
        #[cfg(desktop)]
        builtin_browser_discarded_tabs: HashMap::new(),
        #[cfg(desktop)]
        builtin_browser_tab_last_active_ms: HashMap::new(),
        #[cfg(desktop)]
        builtin_browser_active_tab_id: None,
        #[cfg(desktop)]
        builtin_browser_next_tab_seq: 1,
        #[cfg(desktop)]
        builtin_browser_applied_proxy: None,
        #[cfg(desktop)]
        builtin_browser_proxy_blocked_error: None,
        #[cfg(desktop)]
        builtin_browser_blocked_tabs: Vec::new(),
        #[cfg(desktop)]
        builtin_browser_recoverable_tabs: Vec::new(),
        account_keep_ready_gen: HashMap::new(),
        account_edit_revisions: HashMap::new(),
        keep_ready_waiting_reasons: HashMap::new(),
        keep_ready_errors: HashMap::new(),
        global_shortcut_active: false,
        global_shortcut_error: None,
        active_group_id: None,
        lan_sync_cancel: None,
        active_relay_drop: None,
        pending_open_urls: HashMap::new(),
        protocol_capture_enabled: false,
        self_hosted_sync_status: Default::default(),
      }),
    }
  }

  pub(super) fn proxy_url_fingerprint(proxy_url: Option<&Url>) -> String {
    match proxy_url {
      Some(u) => u.to_string(),
      None => "direct".to_string(),
    }
  }

  pub(super) fn account_route_fingerprint_locked(
    store: &AccountsStoreFile,
    acc: &AccountRecord,
  ) -> Option<String> {
    let has_proxy = acc.proxy_pool_id.is_some()
      || acc
        .proxy_url
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    if !has_proxy {
      return Some("direct".to_string());
    }
    match Self::resolve_account_effective_proxy_strict(store, acc) {
      Ok(Some(url)) => Some(url.to_string()),
      Ok(None) => Some("direct".to_string()),
      Err(_) => None,
    }
  }

  pub(super) fn is_lightweight_muse_channel_ready(
    st: Option<&MuseVmKeepAliveState>,
    cur_route_fp: Option<&str>,
    now: u64,
  ) -> bool {
    const MUSE_CHANNEL_FRESH_MS: u64 = 180_000;
    let (Some(s), Some(fp)) = (st, cur_route_fp) else {
      return false;
    };
    s.route_fingerprint.as_deref() == Some(fp)
      && s.vm_ready
      && s.channel_ready
      && s.channel_last_verified_ms > 0
      && now.saturating_sub(s.channel_last_verified_ms) < MUSE_CHANNEL_FRESH_MS
  }

  async fn send_muse_protocol_with_tracking(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    proxy_url: Option<&Url>,
    cookie_header: &str,
    prompt: &str,
    attachments: &[crate::protocol_client::DirectUploadAttachment],
    progress_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
  ) -> crate::protocol_client::ProtocolOutcome<crate::protocol_client::ProtocolReply> {
    let base_key = base_account_key(key);
    {
      let mut locked = self.inner.lock().await;
      *locked
        .in_flight_protocol_muse
        .entry(base_key.clone())
        .or_insert(0) += 1;
      locked.recent_muse_activity_ms.insert(base_key.clone(), now_ms());
    }
    let muse_auto = crate::protocol_muse::MuseInlineAutoApprove {
      enabled: &self.auto_approve,
      max_rounds: MAX_PROTOCOL_AUTO_APPROVALS,
      pick_decision: &pick_muse_auto_approve_decision,
    };
    let res = crate::protocol_muse::send_and_stream_reply_with_auto_approve(
      proxy_url,
      cookie_header,
      prompt,
      attachments,
      progress_tx,
      Some(&muse_auto),
    )
    .await;
    let now = now_ms();
    let fp = Self::proxy_url_fingerprint(proxy_url);
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      if let Some(cnt) = locked.in_flight_protocol_muse.get_mut(&base_key) {
        *cnt = cnt.saturating_sub(1);
        if *cnt == 0 {
          locked.in_flight_protocol_muse.remove(&base_key);
        }
      }
      locked.recent_muse_activity_ms.insert(base_key.clone(), now);
      locked
        .recent_muse_activity_ms
        .retain(|_, ts| now.saturating_sub(*ts) <= 300_000);

      let mut ui_changed = false;
      if base_key.provider_id.is_muse() {
        let was_ready = Self::is_lightweight_muse_channel_ready(
          locked.muse_vm_keep_alive_state.get(&base_key),
          Some(fp.as_str()),
          now,
        );
        let entry = locked
          .muse_vm_keep_alive_state
          .entry(base_key.clone())
          .or_default();
        if entry.route_fingerprint.as_deref() != Some(fp.as_str()) {
          entry.vm_ready = false;
          entry.channel_ready = false;
          entry.channel_last_verified_ms = 0;
          entry.route_fingerprint = Some(fp.clone());
        }
        match &res {
          crate::protocol_client::ProtocolOutcome::Ok(_) => {
            entry.vm_ready = true;
            entry.channel_ready = true;
            entry.channel_last_verified_ms = now;
            entry.last_success_ms = now;
            entry.consecutive_failures = 0;
            if locked.keep_ready_errors.remove(&base_key).is_some() {
              ui_changed = true;
            }
            if locked.keep_ready_waiting_reasons.remove(&base_key).is_some() {
              ui_changed = true;
            }
          }
          crate::protocol_client::ProtocolOutcome::NeedsAuth(msg) => {
            entry.vm_ready = false;
            entry.channel_ready = false;
            entry.channel_last_verified_ms = 0;
            if locked.keep_ready_errors.get(&base_key) != Some(msg) {
              locked.keep_ready_errors.insert(base_key.clone(), msg.clone());
              ui_changed = true;
            }
          }
          crate::protocol_client::ProtocolOutcome::FallbackWebView(_) => {
            entry.channel_ready = false;
            entry.channel_last_verified_ms = 0;
          }
          crate::protocol_client::ProtocolOutcome::NeedsApproval { .. } => {
            entry.vm_ready = true;
            entry.channel_ready = true;
            entry.channel_last_verified_ms = now;
          }
        }
        let now_ready = Self::is_lightweight_muse_channel_ready(
          locked.muse_vm_keep_alive_state.get(&base_key),
          Some(fp.as_str()),
          now,
        );
        if was_ready != now_ready {
          ui_changed = true;
        }
      }
      ui_changed.then(|| Self::snapshot_from_locked(&locked))
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    res
  }

  fn current_muse_approval_mode(&self) -> crate::protocol_muse::MuseApprovalMode {
    muse_approval_mode_from_u8(self.muse_approval_mode.load(Ordering::SeqCst))
  }

  fn append_muse_approval_log_entries(
    &self,
    app: &AppHandle,
    entries: Vec<crate::protocol_muse::MuseApprovalLogEntry>,
  ) {
    if entries.is_empty() {
      return;
    }
    {
      let mut guard = self
        .muse_approval_log
        .lock()
        .unwrap_or_else(|e| e.into_inner());
      for entry in entries {
        if guard.len() >= MUSE_APPROVAL_LOG_CAPACITY {
          guard.pop_front();
        }
        guard.push_back(entry);
      }
    }
    Self::emit_to_shell(app, "muse-approval-log-updated", self.get_muse_approval_state());
  }

  pub fn get_muse_approval_state(&self) -> MuseApprovalStateResponse {
    let log = {
      let guard = self
        .muse_approval_log
        .lock()
        .unwrap_or_else(|e| e.into_inner());
      guard.iter().cloned().collect()
    };
    MuseApprovalStateResponse {
      mode: self.current_muse_approval_mode(),
      log,
    }
  }

  pub async fn set_muse_approval_mode(
    &self,
    app: &AppHandle,
    raw_mode: &str,
  ) -> Result<MuseApprovalStateResponse, String> {
    let mode = parse_muse_approval_mode(raw_mode)
      .ok_or_else(|| "无效的 Muse 审批模式（可选 manual / smartSafe / approveAll）".to_string())?;
    let mode_str = muse_approval_mode_str(mode).to_string();
    let auto_flag = mode != crate::protocol_muse::MuseApprovalMode::Manual;
    let (prev_mode, prev_auto, save_rev, snap, warm_labels) = {
      let mut locked = self.inner.lock().await;
      let prev_mode = locked.store.settings.muse_approval_mode.clone();
      let prev_auto = locked.store.settings.auto_approve;
      locked.store.settings.muse_approval_mode = Some(mode_str);
      locked.store.settings.auto_approve = auto_flag;
      self.mark_store_dirty();
      let rev = self.bump_store_disk_revision();
      #[cfg(desktop)]
      let labels = locked
        .warm_pool
        .values()
        .map(|e| e.webview_label.clone())
        .collect::<Vec<_>>();
      #[cfg(not(desktop))]
      let labels: Vec<String> = Vec::new();
      (
        prev_mode,
        prev_auto,
        rev,
        Self::snapshot_from_locked(&locked),
        labels,
      )
    };
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      locked.store.settings.muse_approval_mode = prev_mode;
      locked.store.settings.auto_approve = prev_auto;
      return Err(err);
    }
    self
      .muse_approval_mode
      .store(muse_approval_mode_to_u8(mode), Ordering::SeqCst);
    self.auto_approve.store(auto_flag, Ordering::SeqCst);
    #[cfg(desktop)]
    {
      let sync_js = format!(
        "(() => {{ try {{ window.__maamAutoApprove = {}; if (typeof window.__maamSyncAutoApproveWatcher === 'function') window.__maamSyncAutoApproveWatcher(); if (window.__maamAutoApprove && typeof window.__maamScanAutoApprove === 'function') window.__maamScanAutoApprove(); }} catch (_) {{}} }})()",
        if auto_flag { "true" } else { "false" }
      );
      for label in &warm_labels {
        if let Some(wv) = app.get_webview(label) {
          let _ = wv.eval(&sync_js);
        }
      }
    }
    #[cfg(not(desktop))]
    let _ = warm_labels;
    self.emit_snapshot(app, &snap);
    let state = self.get_muse_approval_state();
    Self::emit_to_shell(app, "muse-approval-log-updated", state.clone());
    Ok(state)
  }

  pub fn pause_muse_takeover(&self, account_uuid: &str) -> serde_json::Value {
    let clean = account_uuid.trim();
    #[cfg(desktop)]
    {
      Self::pause_muse_browser_for_takeover(clean);
      Self::get_muse_takeover_state_json(clean)
    }
    #[cfg(not(desktop))]
    {
      let _ = clean;
      serde_json::json!({
        "takeoverPaused": false,
        "needsFreshObserve": false,
        "recentSteps": [],
        "lastDiagnostic": null,
        "activeProxyLabel": null,
      })
    }
  }

  pub fn resume_muse_takeover(&self, account_uuid: &str) -> serde_json::Value {
    let clean = account_uuid.trim();
    #[cfg(desktop)]
    {
      Self::resume_muse_browser_after_takeover(clean);
      Self::get_muse_takeover_state_json(clean)
    }
    #[cfg(not(desktop))]
    {
      let _ = clean;
      serde_json::json!({
        "takeoverPaused": false,
        "needsFreshObserve": false,
        "recentSteps": [],
        "lastDiagnostic": null,
        "activeProxyLabel": null,
      })
    }
  }

  pub fn get_muse_takeover_state(&self, account_uuid: &str) -> serde_json::Value {
    let clean = account_uuid.trim();
    #[cfg(desktop)]
    {
      Self::get_muse_takeover_state_json(clean)
    }
    #[cfg(not(desktop))]
    {
      let _ = clean;
      serde_json::json!({
        "takeoverPaused": false,
        "needsFreshObserve": false,
        "recentSteps": [],
        "lastDiagnostic": null,
        "activeProxyLabel": null,
      })
    }
  }

  pub async fn list_account_chrome_profiles(
    &self,
  ) -> Vec<crate::chrome_cdp::AccountChromeProfileSummary> {
    let base_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    self
      .chrome_cdp_pool
      .list_account_chrome_profiles(&base_dir)
      .await
  }

  pub async fn open_account_chrome_profile(
    &self,
    raw_provider: &str,
    raw_uuid: &str,
    start_url: Option<&str>,
  ) -> Result<serde_json::Value, String> {
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let (base_dir, proxy_opt, default_url) = {
      let locked = self.inner.lock().await;
      let acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "未找到对应的账号".to_string())?;
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)?;
      let entry_url = if provider_id.is_muse() {
        crate::chrome_cdp::MUSE_OFFICIAL_EXTENSION_URL.to_string()
      } else {
        resolve_provider(&provider_id)
          .map(|spec| spec.info.entry_url)
          .unwrap_or_else(|| crate::chrome_cdp::MUSE_OFFICIAL_EXTENSION_URL.to_string())
      };
      (locked.app_data_dir.clone(), proxy_url, entry_url)
    };

    let chrome_proxy: Option<String> = match proxy_opt {
      None => None,
      Some(url) => {
        let needs_local_bridge = !url.username().is_empty()
          || url.password().is_some()
          || url.scheme().eq_ignore_ascii_case("socks5h");
        if needs_local_bridge {
          let bridged = crate::proxy_bridge::resolve_local_http_proxy(&url)?;
          Some(bridged.to_string().trim_end_matches('/').to_string())
        } else {
          Some(url.to_string().trim_end_matches('/').to_string())
        }
      }
    };

    let account_key = format!("{}_{}", provider_id.as_str(), uuid);
    let target_url = start_url
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or(default_url.as_str());

    let info = self
      .chrome_cdp_pool
      .open_account_chrome_profile(
        &base_dir,
        &account_key,
        chrome_proxy.as_deref(),
        None,
        Some(target_url),
      )
      .await?;

    serde_json::to_value(&info).map_err(|e| format!("序列化 Chrome 会话信息失败: {e}"))
  }

  pub async fn sync_muse_extension_to_profile(
    &self,
    source_uuid: &str,
    target_uuid: &str,
  ) -> Result<crate::chrome_cdp::InstalledExtensionInfo, String> {
    let base_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    let resolve_key = |raw: &str| -> Result<String, String> {
      let trimmed = raw.trim();
      if trimmed.is_empty() {
        return Err("账号标识不能为空".to_string());
      }
      if trimmed.contains('_') {
        return Ok(trimmed.to_string());
      }
      let norm = normalize_uuid(trimmed).ok_or_else(|| "无效的账号 UUID".to_string())?;
      Ok(format!("muse_{norm}"))
    };
    let src_key = resolve_key(source_uuid)?;
    let dst_key = resolve_key(target_uuid)?;
    let src_dir = crate::chrome_cdp::resolve_account_chrome_profile_dir(&base_dir, &src_key)?;
    let dst_dir = crate::chrome_cdp::resolve_account_chrome_profile_dir(&base_dir, &dst_key)?;

    tokio::task::spawn_blocking(move || {
      crate::chrome_cdp::sync_muse_extension_from_template(&src_dir, &dst_dir)
    })
    .await
    .map_err(|e| format!("同步官方 Muse 扩展任务异常: {e}"))?
  }

  pub fn get_chrome_cdp_traces(&self) -> Vec<crate::chrome_cdp::ChromeActionTraceEntry> {
    self.chrome_cdp_pool.recent_traces(200)
  }

  pub async fn search_local_kb(
    &self,
    query: &str,
    top_k: Option<usize>,
    max_chars: Option<usize>,
  ) -> String {
    let clean_query = query.trim();
    if clean_query.is_empty() {
      return String::new();
    }
    let docs: Vec<crate::local_kb::KbDocumentInput> = {
      let locked = self.inner.lock().await;
      locked
        .store
        .notes
        .iter()
        .map(|n| crate::local_kb::KbDocumentInput {
          id: n.id.clone(),
          title: n.title.clone(),
          source: n
            .source_label
            .clone()
            .unwrap_or_else(|| "本地笔记".to_string()),
          content: n.content.clone(),
        })
        .collect()
    };
    if docs.is_empty() {
      return String::new();
    }
    let idx = crate::local_kb::LocalKbIndex::from_documents(
      &docs,
      crate::local_kb::ChunkConfig::default(),
    );
    idx.build_context_block(
      clean_query,
      top_k.unwrap_or(5).clamp(1, 20),
      max_chars.unwrap_or(3000).clamp(200, 12_000),
    )
  }

  pub async fn collect_muse_gallery(&self) -> Vec<crate::muse_superpowers::MuseGalleryItem> {
    let inputs: Vec<crate::muse_superpowers::MuseGallerySourceInput> = {
      let locked = self.inner.lock().await;
      let account_labels: HashMap<(ProviderId, String), String> = locked
        .store
        .accounts
        .iter()
        .map(|a| {
          let lbl = a
            .agent_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(a.alias.as_str())
            .to_string();
          ((a.provider_id.clone(), a.uuid.clone()), lbl)
        })
        .collect();

      let mut out = Vec::new();
      for chat in &locked.store.cue_direct_chats {
        let pid = chat.provider_id.clone().unwrap_or_else(ProviderId::cue);
        if !pid.is_muse() {
          continue;
        }
        let label = account_labels
          .get(&(pid.clone(), chat.account_uuid.clone()))
          .cloned()
          .unwrap_or_else(|| "Muse".to_string());
        let mut last_user_prompt = String::new();
        for msg in &chat.messages {
          if msg.role == "user" {
            last_user_prompt = msg.content.clone();
            continue;
          }
          if msg.role != "assistant" {
            continue;
          }
          let media_urls: Vec<String> = msg
            .media
            .iter()
            .map(|m| m.url.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();
          out.push(crate::muse_superpowers::MuseGallerySourceInput {
            id: msg.id.clone(),
            account_uuid: chat.account_uuid.clone(),
            account_label: label.clone(),
            prompt_context: last_user_prompt.clone(),
            content: msg.content.clone(),
            media_urls,
            created_at_ms: msg.created_at_ms,
          });
        }
      }
      for group in &locked.store.group_chats {
        let mut last_user_prompt = String::new();
        for msg in &group.messages {
          if msg.role == "user" {
            last_user_prompt = msg.content.clone();
            continue;
          }
          let Some(ref sender) = msg.sender else {
            continue;
          };
          if !sender.provider_id.is_muse() {
            continue;
          }
          let label = account_labels
            .get(&(sender.provider_id.clone(), sender.uuid.clone()))
            .cloned()
            .unwrap_or_else(|| msg.sender_name.clone());
          let media_urls: Vec<String> = msg
            .media
            .iter()
            .map(|m| m.url.trim().to_string())
            .filter(|u| !u.is_empty())
            .collect();
          out.push(crate::muse_superpowers::MuseGallerySourceInput {
            id: msg.id.clone(),
            account_uuid: sender.uuid.clone(),
            account_label: label,
            prompt_context: last_user_prompt.clone(),
            content: msg.content.clone(),
            media_urls,
            created_at_ms: msg.created_at_ms,
          });
        }
      }
      out
    };
    crate::muse_superpowers::collect_muse_gallery_items(&inputs)
  }

  fn start_webview_auto_approve_watcher(self: &Arc<Self>, app: AppHandle) {
    let mgr = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      use futures_util::stream::{self, StreamExt};

      let mut triggered_waiting: HashSet<(String, String)> = HashSet::new();
      let mut last_cold_poll_ms: u64 = 0;

      loop {
        let mode = mgr.current_muse_approval_mode();
        if mode == crate::protocol_muse::MuseApprovalMode::Manual {
          triggered_waiting.clear();
          tokio::time::sleep(std::time::Duration::from_secs(3)).await;
          continue;
        }
        if triggered_waiting.len() > 256 {
          triggered_waiting.clear();
        }
        let now = now_ms();
        let run_cold_tier = now.saturating_sub(last_cold_poll_ms) >= 12_000;
        if run_cold_tier {
          last_cold_poll_ms = now;
        }

        let (hot_targets, cold_targets, pending_group_approvals, pending_direct_approvals) = {
          let locked = mgr.inner.lock().await;
          let mut hot_keys: HashSet<AccountKey> = HashSet::new();
          let mut group_ap: Vec<(String, String, String)> = Vec::new();
          let mut direct_ap: Vec<(ProviderId, String, String, String)> = Vec::new();

          if let Some(ref slot) = locked.active_slot {
            let base = base_account_key(&slot.account_key);
            if base.provider_id.is_muse() {
              hot_keys.insert(base);
            }
          }
          #[cfg(desktop)]
          for k in locked.in_flight_group_members.keys() {
            let base = base_account_key(k);
            if base.provider_id.is_muse() {
              hot_keys.insert(base);
            }
          }
          for k in locked.in_flight_protocol_muse.keys() {
            let base = base_account_key(k);
            if base.provider_id.is_muse() {
              hot_keys.insert(base);
            }
          }
          for (k, ts) in &locked.recent_muse_activity_ms {
            if now.saturating_sub(*ts) <= MUSE_HOT_ACTIVITY_TTL_MS {
              let base = base_account_key(k);
              if base.provider_id.is_muse() {
                hot_keys.insert(base);
              }
            }
          }
          for g in &locked.store.group_chats {
            for m in &g.messages {
              if m.status != GroupReplyStatus::WaitingApproval {
                continue;
              }
              let (Some(sender_key), Some(ap)) = (m.sender.as_ref(), m.pending_approval.as_ref())
              else {
                continue;
              };
              if sender_key.provider_id.is_muse() {
                hot_keys.insert(base_account_key(sender_key));
              }
              let decision_opt = if sender_key.provider_id.is_muse() {
                crate::protocol_muse::pick_muse_approval_decision_with_mode(mode, ap)
              } else if sender_key.provider_id.is_hark() {
                pick_protocol_auto_approve_decision(&sender_key.provider_id, ap)
              } else {
                None
              };
              if let Some(decision) = decision_opt {
                if triggered_waiting.insert((m.id.clone(), ap.approval_id.clone())) {
                  group_ap.push((g.id.clone(), m.id.clone(), decision));
                }
              }
            }
          }
          for c in &locked.store.cue_direct_chats {
            let pid = c.provider_id.clone().unwrap_or_else(ProviderId::cue);
            for m in &c.messages {
              if m.status != GroupReplyStatus::WaitingApproval {
                continue;
              }
              let Some(ap) = m.pending_approval.as_ref() else {
                continue;
              };
              let k = AccountKey {
                provider_id: pid.clone(),
                uuid: c.account_uuid.clone(),
              };
              if pid.is_muse() {
                hot_keys.insert(base_account_key(&k));
              }
              let decision_opt = if pid.is_muse() {
                crate::protocol_muse::pick_muse_approval_decision_with_mode(mode, ap)
              } else if pid.is_hark() {
                pick_protocol_auto_approve_decision(&pid, ap)
              } else {
                None
              };
              if let Some(decision) = decision_opt {
                if triggered_waiting.insert((m.id.clone(), ap.approval_id.clone())) {
                  direct_ap.push((pid.clone(), c.account_uuid.clone(), m.id.clone(), decision));
                }
              }
            }
          }

          let mut hot: Vec<(AccountKey, String, Option<Url>)> = Vec::new();
          let mut cold: Vec<(AccountKey, String, Option<Url>)> = Vec::new();
          for acc in &locked.store.accounts {
            if !acc.provider_id.is_muse() || acc.auth_state != AuthState::Authenticated {
              continue;
            }
            let Ok(proxy) = Self::resolve_account_effective_proxy_strict(&locked.store, acc) else {
              continue;
            };
            let key = AccountKey {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
            };
            let label = acc
              .agent_name
              .as_deref()
              .map(str::trim)
              .filter(|s| !s.is_empty())
              .unwrap_or(acc.alias.as_str())
              .to_string();
            if hot_keys.contains(&key) {
              hot.push((key, label, proxy));
            } else if run_cold_tier {
              cold.push((key, label, proxy));
            }
          }
          (hot, cold, group_ap, direct_ap)
        };

        for (gid, mid, decision) in pending_group_approvals {
          let mgr_g = Arc::clone(&mgr);
          let app_g = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_g
              .resolve_group_approval(&app_g, gid, mid, decision, None)
              .await;
          });
        }
        for (pid, uuid, mid, decision) in pending_direct_approvals {
          let mgr_d = Arc::clone(&mgr);
          let app_d = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_d
              .resolve_direct_approval(&app_d, pid.as_str(), &uuid, &mid, &decision)
              .await;
          });
        }

        let mut all_targets = hot_targets;
        all_targets.extend(cold_targets);

        if !all_targets.is_empty() {
          let mgr_poll = Arc::clone(&mgr);
          let app_poll = app.clone();
          let results: Vec<(AccountKey, Vec<crate::protocol_muse::MuseApprovalLogEntry>)> =
            stream::iter(all_targets)
              .map(move |(key, label, proxy_url)| {
                let mgr_inner = Arc::clone(&mgr_poll);
                let app_inner = app_poll.clone();
                async move {
                  let cookie_header = mgr_inner
                    .read_protocol_cookie_header_for_key(&app_inner, &key)
                    .await
                    .unwrap_or_default();
                  if cookie_header.trim().is_empty() {
                    return (key, Vec::new());
                  }
                  let entries = crate::protocol_muse::poll_and_decide_pending_approvals_with_log(
                    proxy_url.as_ref(),
                    &cookie_header,
                    &key.uuid,
                    &label,
                    mode,
                  )
                  .await
                  .unwrap_or_default();
                  (key, entries)
                }
              })
              .buffer_unordered(4)
              .collect()
              .await;

          let mut approved_keys: Vec<AccountKey> = Vec::new();
          let mut collected_entries: Vec<crate::protocol_muse::MuseApprovalLogEntry> = Vec::new();
          for (key, entries) in results {
            if !entries.is_empty() {
              approved_keys.push(key);
              collected_entries.extend(entries);
            }
          }
          if !approved_keys.is_empty() {
            let touch_ts = now_ms();
            let mut locked = mgr.inner.lock().await;
            for key in approved_keys {
              locked.recent_muse_activity_ms.insert(key, touch_ts);
            }
          }
          if !collected_entries.is_empty() {
            mgr.append_muse_approval_log_entries(&app, collected_entries);
          }
        }

        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
      }
    });
  }

  #[cfg(any(desktop, test))]
  pub(crate) fn compute_reply_notify_poll_ms(idle_rounds: u32, window_focused: bool) -> u64 {
    if idle_rounds < 4 {
      2_000
    } else if idle_rounds < 12 {
      4_000
    } else if window_focused {
      6_000
    } else {
      8_000
    }
  }

  #[cfg(desktop)]
  fn start_webview_reply_notify_watcher(self: &Arc<Self>, app: AppHandle) {
    let mgr = Arc::clone(self);
    let pop_js = r#"(() => {
  try {
    if (typeof window.__maamPopWebReply !== 'function') return 'null';
    return JSON.stringify(window.__maamPopWebReply());
  } catch (_) {
    return 'null';
  }
})()"#;
    tauri::async_runtime::spawn(async move {
      let mut idle_rounds: u32 = 0;
      loop {
        let (notify_enabled, only_when_background) = {
          let locked = mgr.inner.lock().await;
          let s = &locked.store.settings;
          (
            s.reply_notification_enabled || s.reply_sound_enabled,
            s.notify_only_when_background,
          )
        };
        if !notify_enabled {
          idle_rounds = 0;
          tokio::time::sleep(std::time::Duration::from_secs(3)).await;
          continue;
        }

        let window_focused = mgr.main_window_focused.load(Ordering::SeqCst);
        let targets: Vec<(AccountKey, String, String, String, bool)> = {
          let locked = mgr.inner.lock().await;
          let active_key = locked.active_slot.as_ref().map(|s| &s.account_key);
          let mut out = Vec::new();
          for (key, entry) in &locked.warm_pool {
            if !entry.paint_ready {
              continue;
            }
            if locked.in_flight_group_members.keys().any(|k| base_account_key(k) == *key) {
              continue;
            }
            let Some(acc) = locked
              .store
              .accounts
              .iter()
              .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
            else {
              continue;
            };
            if acc.lightweight_chat {
              continue;
            }
            let suppress_notify = only_when_background && window_focused && active_key == Some(key);
            let short_name = resolve_provider(&key.provider_id)
              .map(|spec| spec.info.short_name)
              .unwrap_or_else(|| key.provider_id.as_str().to_string());
            out.push((
              key.clone(),
              entry.webview_label.clone(),
              short_name,
              acc.alias.clone(),
              suppress_notify,
            ));
          }
          out
        };

        let mut got_reply = false;
        if !targets.is_empty() {
          for (key, label, short_name, alias, suppress_notify) in targets {
            let Some(wv) = app.get_webview(&label) else {
              continue;
            };
            let Some(val) = Self::eval_json_callback(&wv, pop_js).await else {
              continue;
            };
            let seq = val.get("seq").and_then(|v| v.as_u64()).unwrap_or(0);
            if seq == 0 || suppress_notify {
              continue;
            }
            got_reply = true;
            let snippet = val
              .get("snippet")
              .and_then(|v| v.as_str())
              .map(str::trim)
              .filter(|s| !s.is_empty())
              .unwrap_or("网页会话收到新回复")
              .to_string();
            mgr
              .notify_ai_reply(
                &app,
                "direct",
                format!("{short_name} · {alias}"),
                snippet,
                Some(key.provider_id.as_str().to_string()),
                Some(key.uuid.clone()),
                None,
              )
              .await;
          }
        }

        if got_reply {
          idle_rounds = 0;
        } else {
          idle_rounds = idle_rounds.saturating_add(1);
        }
        let sleep_ms = Self::compute_reply_notify_poll_ms(idle_rounds, window_focused);
        tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
      }
    });
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub fn minimize_to_tray_enabled(&self) -> bool {
    self.minimize_to_tray.load(Ordering::SeqCst)
  }

  pub fn persistent_keep_alive_enabled(&self) -> bool {
    self.persistent_keep_alive_enabled.load(Ordering::SeqCst)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub fn set_main_window_focused(&self, focused: bool) {
    #[cfg(desktop)]
    if !focused {
      self.invalidate_desktop_focus();
    }
    self.main_window_focused.store(focused, Ordering::SeqCst);
  }

  pub(crate) fn format_notification_preview(content: &str, has_media: bool) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
      return if has_media {
        "[收到图片/附件回复]".to_string()
      } else {
        "收到新回复".to_string()
      };
    }
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(80).collect();
    if chars.next().is_some() {
      format!("{head}…")
    } else {
      head
    }
  }

  pub fn take_notification_target(&self, id: i32) -> Option<NotificationClickTarget> {
    self
      .notification_targets
      .lock()
      .ok()
      .and_then(|mut map| map.remove(&id))
  }

  fn mark_store_dirty(&self) {
    self.store_mutation_version.fetch_add(1, Ordering::SeqCst);
    self.cloud_push_notify.notify_one();
  }

  fn send_system_notification(app: &AppHandle, notif_id: i32, title: &str, body: &str) {
    use tauri_plugin_notification::{NotificationExt, PermissionState};
    let notif = app.notification();
    let mut perm = notif.permission_state().unwrap_or(PermissionState::Denied);
    if matches!(perm, PermissionState::Prompt | PermissionState::PromptWithRationale) {
      perm = notif.request_permission().unwrap_or(PermissionState::Denied);
    }
    if perm == PermissionState::Granted {
      let _ = notif.builder().id(notif_id).title(title).body(body).show();
    }
  }

  #[allow(clippy::too_many_arguments)]
  async fn notify_ai_reply(
    &self,
    app: &AppHandle,
    kind: &str,
    title: String,
    body: String,
    provider_id: Option<String>,
    account_uuid: Option<String>,
    group_id: Option<String>,
  ) {
    let (show_popup, play_sound, only_when_background, is_same_chat) = {
      let locked = self.inner.lock().await;
      let settings = &locked.store.settings;
      let same_chat = match kind {
        "direct" => {
          locked.active_group_id.is_none()
            && locked.active_slot.as_ref().is_some_and(|slot| {
              Some(slot.account_key.provider_id.as_str()) == provider_id.as_deref()
                && Some(slot.account_key.uuid.as_str()) == account_uuid.as_deref()
            })
        }
        "group" => {
          locked.active_group_id.is_some()
            && locked.active_group_id.as_deref() == group_id.as_deref()
        }
        _ => false,
      };
      (
        settings.reply_notification_enabled,
        settings.reply_sound_enabled,
        settings.notify_only_when_background,
        same_chat,
      )
    };

    if !show_popup && !play_sound {
      return;
    }
    if only_when_background
      && cfg!(desktop)
      && self.main_window_focused.load(Ordering::SeqCst)
      && is_same_chat
    {
      return;
    }

    #[cfg(desktop)]
    let window_focused = self.main_window_focused.load(Ordering::SeqCst);
    #[cfg(not(desktop))]
    let window_focused = false;

    let payload = AiReplyNotificationPayload {
      kind: kind.to_string(),
      title: title.clone(),
      body: body.clone(),
      provider_id: provider_id.clone(),
      account_uuid: account_uuid.clone(),
      group_id: group_id.clone(),
      play_sound,
      show_popup,
      only_when_background,
      window_focused,
    };
    Self::emit_to_shell(app, "ai-reply-notify", &payload);

    if show_popup {
      let notif_id = self.notification_seq.fetch_add(1, Ordering::SeqCst);
      if let Ok(mut map) = self.notification_targets.lock() {
        if map.len() > 100 {
          if let Some(oldest_key) = map.keys().min().copied() {
            map.remove(&oldest_key);
          }
        }
        map.insert(
          notif_id,
          NotificationClickTarget {
            kind: kind.to_string(),
            provider_id,
            account_uuid,
            group_id,
          },
        );
      }
      let app_h = app.clone();
      let title_owned = title;
      let body_owned = body;
      let _ = tokio::task::spawn_blocking(move || {
        Self::send_system_notification(&app_h, notif_id, &title_owned, &body_owned);
      });
    }
  }

  fn clear_account_health_alert(&self, key: &AccountKey, alert_kind: &str) {
    if let Ok(mut set) = self.alerted_account_states.lock() {
      set.remove(&(key.clone(), alert_kind.to_string()));
    }
  }

  async fn maybe_emit_account_health_alert(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    alias: &str,
    provider_label: &str,
    alert_kind: &str,
    message: &str,
  ) {
    let inserted = self
      .alerted_account_states
      .lock()
      .map(|mut set| set.insert((key.clone(), alert_kind.to_string())))
      .unwrap_or(false);
    if !inserted {
      return;
    }
    self
      .notify_ai_reply(
        app,
        "direct",
        format!("{provider_label} · {alias}"),
        message.to_string(),
        Some(key.provider_id.as_str().to_string()),
        Some(key.uuid.clone()),
        None,
      )
      .await;
  }

  async fn check_and_alert_account_health(&self, app: &AppHandle, key: &AccountKey) {
    let acc_opt = {
      let locked = self.inner.lock().await;
      locked
        .store
        .accounts
        .iter()
        .find(|a| &a.provider_id == &key.provider_id && a.uuid == key.uuid)
        .cloned()
    };
    let Some(acc) = acc_opt else {
      return;
    };
    let provider_label = resolve_provider(&acc.provider_id)
      .map(|s| s.info.short_name)
      .unwrap_or_else(|| acc.provider_id.as_str().to_string());

    if acc.auth_state == AuthState::LoggedOut {
      self
        .maybe_emit_account_health_alert(
          app,
          key,
          &acc.alias,
          &provider_label,
          "logged_out",
          "登录态已失效，请在看板中重新登录或切换其他可用账号",
        )
        .await;
      return;
    }
    self.clear_account_health_alert(key, "logged_out");

    let eval = evaluate_account_quota(&acc);
    if eval.depleted {
      self
        .maybe_emit_account_health_alert(
          app,
          key,
          &acc.alias,
          &provider_label,
          "quota_depleted",
          "当前账号额度已耗尽，建议在看板中一键切换到其他可用账号",
        )
        .await;
    } else {
      self.clear_account_health_alert(key, "quota_depleted");
    }

    let now = now_ms();
    if let Some(exp) = acc.cookie_expires_at_ms {
      if exp <= now || exp.saturating_sub(now) <= 24 * 3600 * 1000 {
        let msg = if exp <= now {
          "Cookie 已过期，请及时刷新或重新登录"
        } else {
          "Cookie 将在 24 小时内过期，建议提前续签"
        };
        self
          .maybe_emit_account_health_alert(
            app,
            key,
            &acc.alias,
            &provider_label,
            "cookie_expiring",
            msg,
          )
          .await;
      } else {
        self.clear_account_health_alert(key, "cookie_expiring");
      }
    }
  }

  pub async fn test_reply_notification(
    &self,
    app: &AppHandle,
    enable_popup: bool,
    enable_sound: bool,
  ) -> Result<(), String> {
    if !enable_popup && !enable_sound {
      return Err("请至少开启「系统弹窗通知」或「提示音」中的一项".to_string());
    }
    let payload = AiReplyNotificationPayload {
      kind: "test".to_string(),
      title: "AgentMe · 通知测试".to_string(),
      body: "AI 回复通知已启用".to_string(),
      provider_id: None,
      account_uuid: None,
      group_id: None,
      play_sound: enable_sound,
      show_popup: enable_popup,
      only_when_background: false,
      window_focused: true,
    };
    Self::emit_to_shell(app, "ai-reply-notify", &payload);

    if enable_popup {
      let app_h = app.clone();
      tokio::task::spawn_blocking(move || -> Result<(), String> {
        use tauri_plugin_notification::{NotificationExt, PermissionState};
        let notif = app_h.notification();
        let mut perm = notif.permission_state().unwrap_or(PermissionState::Denied);
        if matches!(perm, PermissionState::Prompt | PermissionState::PromptWithRationale) {
          perm = notif.request_permission().unwrap_or(PermissionState::Denied);
        }
        if perm != PermissionState::Granted {
          return Err("系统通知权限未授予，请在系统设置中允许「AgentMe」发送通知".to_string());
        }
        notif
          .builder()
          .title("AgentMe · 通知测试")
          .body("AI 回复通知已启用")
          .show()
          .map_err(|e| format!("发送测试通知失败: {e}"))
      })
      .await
      .map_err(|e| format!("通知任务异常: {e}"))??;
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub async fn suspend_all_desktop_webviews_for_tray_hide(&self, app: &AppHandle) {
    self.invalidate_desktop_focus();
    set_main_window_out_of_sight(true);
    let locked = self.inner.lock().await;
    *locked
      .last_applied_layout
      .lock()
      .unwrap_or_else(|e| e.into_inner()) = None;
    for entry in locked.warm_pool.values() {
      if Self::has_active_work(&locked, &entry.account_key)
        || Self::is_account_keep_ready_locked(&locked, &entry.account_key)
      {
        continue;
      }
      if let Some(wv) = app.get_webview(&entry.webview_label) {
        Self::set_entry_low_memory_if_needed(&wv, entry, true);
        if !entry.suspended.swap(true, Ordering::AcqRel) {
          let _ = wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(true)");
        }
      }
    }
  }

  #[cfg(desktop)]
  pub fn toggle_main_window(app: &AppHandle) {
    let Some(win) = app.get_window("main") else {
      return;
    };
    let visible = win.is_visible().unwrap_or(false);
    let focused = win.is_focused().unwrap_or(false);
    let minimized = win.is_minimized().unwrap_or(false);
    if visible && focused && !minimized {
      let _ = win.hide();
      if let Some(mgr) = app.try_state::<Arc<SessionManager>>() {
        let mgr_hide = Arc::clone(&*mgr);
        let app_hide = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_hide.suspend_all_desktop_webviews_for_tray_hide(&app_hide).await;
        });
      }
    } else {
      platform::restore_and_focus_main_window(app);
    }
  }

  #[cfg(desktop)]
  async fn apply_global_shortcut_on(app: &AppHandle, shortcut: &str) -> Result<bool, String> {
    let trimmed = shortcut.trim().to_string();
    let mgr = app.try_state::<Arc<SessionManager>>();
    let binding = match &mgr {
      Some(mgr) => Some(mgr.local_controls.bindings.lock().await),
      None => None,
    };
    if binding.as_deref().copied().unwrap_or(false) && local_controls::is_stop_shortcut(&trimmed) {
      return Err("此组合键用于整机控制急停，请选择其他快捷键".into());
    }
    let app_handle = app.clone();
    tokio::task::spawn_blocking(move || {
      use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

      let gs = app_handle.global_shortcut();
      // 只重绑呼出键，整机控制的急停键必须始终独立可用。
      static TOGGLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
      let mut previous = TOGGLE.lock().unwrap_or_else(|e| e.into_inner());
      if let Some(old) = previous.as_deref() {
        gs.unregister(old).map_err(|_| "原快捷键解绑失败".to_string())?;
        *previous = None;
      }
      if trimmed.is_empty() {
        return Ok(false);
      }
      gs.on_shortcut(trimmed.as_str(), move |app_cb, _hotkey, event| {
        if event.state == ShortcutState::Pressed {
          Self::toggle_main_window(app_cb);
        }
      })
      .map_err(|e| format!("快捷键格式无效或已被其他应用占用: {e}"))?;
      *previous = Some(trimmed);
      Ok(true)
    })
    .await
    .map_err(|e| format!("应用全局快捷键中断: {e}"))?
  }

  #[cfg(desktop)]
  async fn apply_quick_ask_shortcut_on(app: &AppHandle, shortcut: &str) -> Result<bool, String> {
    let trimmed = shortcut.trim().to_string();
    let mgr = app.try_state::<Arc<SessionManager>>();
    let binding = match &mgr {
      Some(mgr) => Some(mgr.local_controls.bindings.lock().await),
      None => None,
    };
    if binding.as_deref().copied().unwrap_or(false) && local_controls::is_stop_shortcut(&trimmed) {
      return Err("此组合键用于整机控制急停，请选择其他全局快问快捷键".into());
    }
    let app_handle = app.clone();
    tokio::task::spawn_blocking(move || {
      use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

      let gs = app_handle.global_shortcut();
      static QUICK_ASK_TOGGLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
      let mut previous = QUICK_ASK_TOGGLE.lock().unwrap_or_else(|e| e.into_inner());
      if let Some(old) = previous.as_deref() {
        let _ = gs.unregister(old);
        *previous = None;
      }
      if trimmed.is_empty() {
        return Ok(false);
      }
      gs.on_shortcut(trimmed.as_str(), move |app_cb, _hotkey, event| {
        if event.state == ShortcutState::Pressed {
          if let Some(m) = app_cb.try_state::<Arc<SessionManager>>() {
            let mgr_cb = Arc::clone(&*m);
            let app_inner = app_cb.clone();
            tauri::async_runtime::spawn(async move {
              let _ = mgr_cb.open_quick_ask_window(&app_inner, None, false).await;
            });
          }
        }
      })
      .map_err(|e| format!("全局快问快捷键格式无效或已被其他应用占用: {e}"))?;
      *previous = Some(trimmed);
      Ok(true)
    })
    .await
    .map_err(|e| format!("应用全局快问快捷键中断: {e}"))?
  }

  #[cfg(desktop)]
  fn sync_floating_ball_window(app: &AppHandle, enabled: bool) -> Result<(), String> {
    if !enabled {
      if let Some(win) = app.get_webview_window("floating-ball") {
        let _ = win.close();
      }
      return Ok(());
    }
    if let Some(win) = app.get_webview_window("floating-ball") {
      let _ = win.set_always_on_top(true);
      let _ = win.show();
      return Ok(());
    }

    let mut builder = tauri::WebviewWindowBuilder::new(
      app,
      "floating-ball",
      tauri::WebviewUrl::App("index.html?mode=floating-ball".into()),
    )
    .title("AgentMe")
    .inner_size(180.0, 220.0)
    .resizable(false)
    .decorations(false)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true);

    #[cfg(not(target_os = "macos"))]
    {
      builder = builder.transparent(true);
    }

    if let Ok(Some(mon)) = app.primary_monitor() {
      let scale = mon.scale_factor().max(1.0);
      let work = mon.work_area();
      let right_x = ((work.position.x as f64 + work.size.width as f64) / scale - 200.0).max(16.0);
      let bottom_y = ((work.position.y as f64 + work.size.height as f64) / scale - 240.0).max(40.0);
      builder = builder.position(right_x, bottom_y);
    }

    builder
      .build()
      .map_err(|e| format!("创建悬浮球窗口失败: {e}"))?;
    Ok(())
  }

  pub async fn read_local_clipboard_text(&self) -> String {
    #[cfg(any(target_os = "macos", windows))]
    {
      tokio::task::spawn_blocking(|| {
        arboard::Clipboard::new()
          .and_then(|mut cb| cb.get_text())
          .unwrap_or_default()
          .chars()
          .take(50_000)
          .collect()
      })
      .await
      .unwrap_or_default()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
      String::new()
    }
  }

  pub async fn set_main_window_always_on_top(
    &self,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<bool, String> {
    #[cfg(desktop)]
    {
      let win = app
        .get_window("main")
        .ok_or_else(|| "未找到主窗口".to_string())?;
      win
        .set_always_on_top(enabled)
        .map_err(|e| format!("设置窗口置顶失败: {e}"))?;
      Ok(enabled)
    }
    #[cfg(not(desktop))]
    {
      let _ = (app, enabled);
      Ok(false)
    }
  }

  pub async fn open_quick_ask_window(
    &self,
    app: &AppHandle,
    initial_prompt: Option<String>,
    auto_read_clipboard: bool,
  ) -> Result<(), String> {
    #[cfg(not(desktop))]
    {
      let _ = (app, initial_prompt, auto_read_clipboard);
      Err("独立全局快问窗口仅支持桌面端".to_string())
    }
    #[cfg(desktop)]
    {
      let clean_prompt = initial_prompt
        .map(|s| s.trim().chars().take(2000).collect::<String>())
        .filter(|s| !s.is_empty());
      if let Some(win) = app.get_webview_window("quick-ask") {
        let _ = win.unminimize();
        let _ = win.set_always_on_top(true);
        let _ = win.show();
        let _ = win.set_focus();
        let payload = serde_json::json!({
          "initialPrompt": clean_prompt,
          "autoReadClipboard": auto_read_clipboard,
        });
        let _ = app.emit_to("quick-ask", "quick-ask-prefill", payload);
        return Ok(());
      }

      let mut url = Url::parse("http://localhost/index.html")
        .expect("static localhost url");
      {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("mode", "quick-ask");
        if auto_read_clipboard {
          qp.append_pair("clip", "1");
        }
        if let Some(ref p) = clean_prompt {
          qp.append_pair("prompt", p);
        }
      }
      let rel_url = url[url::Position::BeforePath..].trim_start_matches('/').to_string();

      let mut builder = tauri::WebviewWindowBuilder::new(
        app,
        "quick-ask",
        tauri::WebviewUrl::App(rel_url.into()),
      )
      .title("AgentMe · Quick Ask")
      .inner_size(560.0, 480.0)
      .min_inner_size(420.0, 340.0)
      .always_on_top(true)
      .decorations(true)
      .center();

      if let Ok(Some(mon)) = app.primary_monitor() {
        let scale = mon.scale_factor().max(1.0);
        let work = mon.work_area();
        let w = (work.size.width as f64 / scale).clamp(440.0, 560.0);
        let h = (work.size.height as f64 / scale).clamp(360.0, 480.0);
        builder = builder.inner_size(w, h);
      }

      let win = builder
        .build()
        .map_err(|e| format!("创建全局快问窗口失败: {e}"))?;
      let _ = win.show();
      let _ = win.set_focus();
      Ok(())
    }
  }

  pub async fn set_floating_ball_enabled(
    &self,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    #[cfg(not(desktop))]
    {
      let _ = (app, enabled);
      return Err("桌面悬浮球仅支持桌面端".to_string());
    }
    #[cfg(desktop)]
    {
      let (previous, save_rev) = {
        let mut locked = self.inner.lock().await;
        let prev = locked.store.settings.floating_ball_enabled;
        locked.store.settings.floating_ball_enabled = enabled;
        self.mark_store_dirty();
        (prev, self.bump_store_disk_revision())
      };
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked.store.settings.floating_ball_enabled = previous;
        return Err(err);
      }
      if let Err(err) = Self::sync_floating_ball_window(app, enabled) {
        let mut locked = self.inner.lock().await;
        locked.store.settings.floating_ball_enabled = previous;
        let rev = self.bump_store_disk_revision();
        drop(locked);
        let _ = self.persist_store_serialized(rev).await;
        return Err(err);
      }
      let snap = {
        let locked = self.inner.lock().await;
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }
  }

  pub async fn route_account_by_tag(
    &self,
    raw_tag: &str,
    raw_provider_id: Option<&str>,
  ) -> Option<AccountKey> {
    let tag = raw_tag.trim().trim_start_matches('#').to_ascii_lowercase();
    let provider_filter = raw_provider_id
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .and_then(ProviderId::parse);
    let now = now_ms();
    let locked = self.inner.lock().await;
    let enabled_providers: HashSet<ProviderId> = all_provider_infos()
      .into_iter()
      .filter(|p| p.enabled)
      .map(|p| p.id)
      .collect();

    let mut candidates: Vec<(bool, u8, u8, String, AccountKey)> = locked
      .store
      .accounts
      .iter()
      .filter(|acc| {
        if !enabled_providers.contains(&acc.provider_id) {
          return false;
        }
        if acc.auth_state != AuthState::Authenticated || acc.provider_id.is_momo() {
          return false;
        }
        if let Some(ref pf) = provider_filter {
          if &acc.provider_id != pf {
            return false;
          }
        }
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        if locked.account_page_errors.contains_key(&key) {
          return false;
        }
        if locked
          .account_cooldown_until_ms
          .get(&key)
          .is_some_and(|until| *until > now)
        {
          return false;
        }
        let eval = evaluate_account_quota(acc);
        if eval.depleted {
          return false;
        }
        if tag.is_empty() {
          return true;
        }
        let remark_low = acc.remark.as_deref().unwrap_or("").trim().to_ascii_lowercase();
        let alias_low = acc.alias.trim().to_ascii_lowercase();
        remark_low.contains(&tag) || alias_low.contains(&tag)
      })
      .map(|acc| {
        let remark_low = acc.remark.as_deref().unwrap_or("").trim().to_ascii_lowercase();
        let exact_remark = !tag.is_empty()
          && (remark_low == tag
            || remark_low
              .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；' | '/' | '#'))
              .any(|tok| tok == tag));
        let eval = evaluate_account_quota(acc);
        (
          !exact_remark,
          eval.tier,
          eval.effective_used_pct,
          acc.uuid.clone(),
          AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          },
        )
      })
      .collect();

    candidates.sort_by(|a, b| {
      a.0
        .cmp(&b.0)
        .then_with(|| a.1.cmp(&b.1))
        .then_with(|| a.2.cmp(&b.2))
        .then_with(|| a.3.cmp(&b.3))
    });
    candidates.into_iter().next().map(|(_, _, _, _, key)| key)
  }

  pub fn list_mcp_pending_approvals(&self) -> Vec<McpToolApprovalItem> {
    let guard = self
      .mcp_pending_approvals
      .lock()
      .unwrap_or_else(|e| e.into_inner());
    let mut items: Vec<McpToolApprovalItem> = guard.values().map(|p| p.item.clone()).collect();
    items.sort_by_key(|i| i.created_at_ms);
    items
  }

  pub fn resolve_mcp_tool_approval(
    &self,
    app: &AppHandle,
    approval_id: &str,
    approve: bool,
  ) -> Result<Vec<McpToolApprovalItem>, String> {
    let clean_id = approval_id.trim();
    if clean_id.is_empty() {
      return Err("无效的审批请求 ID".to_string());
    }
    let removed = {
      let mut guard = self
        .mcp_pending_approvals
        .lock()
        .unwrap_or_else(|e| e.into_inner());
      guard.remove(clean_id)
    };
    let Some(pending) = removed else {
      return Err("该 MCP 审批请求已处理或已超时".to_string());
    };
    let _ = pending.tx.send(approve);
    let remaining = self.list_mcp_pending_approvals();
    Self::emit_to_shell(app, "mcp-approvals-changed", remaining.clone());
    Ok(remaining)
  }

  pub(super) async fn request_mcp_tool_approval(
    &self,
    app: &AppHandle,
    server: &McpClientServerRecord,
    tool_name: &str,
    args_json: &str,
    requested_by: Option<&str>,
  ) -> Result<(), String> {
    let approval_id = Uuid::new_v4().hyphenated().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
    let item = McpToolApprovalItem {
      id: approval_id.clone(),
      server_id: server.id.clone(),
      server_name: server.name.clone(),
      tool_name: tool_name.to_string(),
      arguments_json: args_json.chars().take(2000).collect(),
      requested_by: requested_by
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect()),
      created_at_ms: now_ms(),
      status: "pending".to_string(),
    };
    {
      let mut guard = self
        .mcp_pending_approvals
        .lock()
        .unwrap_or_else(|e| e.into_inner());
      guard.insert(approval_id.clone(), PendingMcpToolApproval { item, tx });
    }
    Self::emit_to_shell(app, "mcp-approvals-changed", self.list_mcp_pending_approvals());

    match tokio::time::timeout(std::time::Duration::from_secs(90), rx).await {
      Ok(Ok(true)) => Ok(()),
      Ok(Ok(false)) | Ok(Err(_)) => Err("用户已拒绝该 MCP 写入类工具调用".to_string()),
      Err(_) => {
        {
          let mut guard = self
            .mcp_pending_approvals
            .lock()
            .unwrap_or_else(|e| e.into_inner());
          guard.remove(&approval_id);
        }
        Self::emit_to_shell(app, "mcp-approvals-changed", self.list_mcp_pending_approvals());
        Err("MCP 写入类工具审批超时（90 秒未确认），已自动拒绝".to_string())
      }
    }
  }

  pub(super) async fn collect_mcp_openai_tools_for_ids(
    &self,
    server_ids: &[String],
    allowed_tools: &[String],
    read_only_only: bool,
  ) -> (
    Vec<serde_json::Value>,
    HashMap<String, (McpClientServerRecord, crate::mcp_client::McpToolInfo)>,
  ) {
    if server_ids.is_empty() {
      return (Vec::new(), HashMap::new());
    }
    let id_set: HashSet<&str> = server_ids.iter().map(|s| s.trim()).collect();
    let servers: Vec<McpClientServerRecord> = {
      let locked = self.inner.lock().await;
      locked
        .store
        .mcp_client_servers
        .iter()
        .filter(|s| s.enabled && id_set.contains(s.id.as_str()))
        .cloned()
        .collect()
    };
    if servers.is_empty() {
      return (Vec::new(), HashMap::new());
    }

    let mut defs = Vec::new();
    let mut routes = HashMap::new();
    let mut seq = 0usize;

    for srv in servers {
      let Ok(tools) = crate::mcp_client::list_tools_for_server(&srv).await else {
        continue;
      };
      for tool in tools {
        if defs.len() >= 48 {
          break;
        }
        if read_only_only && tool.is_write_like {
          continue;
        }
        if !srv.allowed_tools.is_empty() && !srv.allowed_tools.iter().any(|t| t == &tool.name) {
          continue;
        }
        if !allowed_tools.is_empty() {
          let scoped = format!("{}::{}", srv.id, tool.name);
          if !allowed_tools
            .iter()
            .any(|t| t == &tool.name || t == &scoped)
          {
            continue;
          }
        }
        seq += 1;
        let sanitized: String = tool
          .name
          .chars()
          .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
              c
            } else {
              '_'
            }
          })
          .take(44)
          .collect();
        let fn_name = format!("mcp_{seq}_{sanitized}");
        let desc = if tool.description.trim().is_empty() {
          format!("[MCP: {}] {}", srv.name, tool.name)
        } else {
          format!("[MCP: {}] {}", srv.name, tool.description)
        };
        let params = if tool.input_schema.is_object() {
          tool.input_schema.clone()
        } else {
          serde_json::json!({ "type": "object", "properties": {} })
        };
        defs.push(serde_json::json!({
          "type": "function",
          "function": {
            "name": fn_name,
            "description": desc,
            "parameters": params,
          }
        }));
        routes.insert(fn_name, (srv.clone(), tool));
      }
    }

    (defs, routes)
  }

  pub async fn save_mcp_client_server(
    &self,
    app: &AppHandle,
    mut server: McpClientServerRecord,
  ) -> Result<ManagerSnapshot, String> {
    server.name = server.name.trim().chars().take(60).collect();
    server.command = server.command.trim().to_string();
    server.url = server.url.trim().to_string();
    server.args = server
      .args
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .take(64)
      .collect();
    server.allowed_tools = server
      .allowed_tools
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .take(128)
      .collect();
    server.id = normalize_uuid(&server.id)
      .unwrap_or_else(|| Uuid::new_v4().hyphenated().to_string());
    crate::mcp_client::validate_mcp_server(&server)?;

    let (previous, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.mcp_client_servers.clone();
      if let Some(existing) = locked
        .store
        .mcp_client_servers
        .iter_mut()
        .find(|s| s.id == server.id)
      {
        server.created_at_ms = existing.created_at_ms;
        *existing = server;
      } else {
        if locked.store.mcp_client_servers.len() >= 64 {
          return Err("MCP 服务器数量已达上限（64 个）".to_string());
        }
        if server.created_at_ms == 0 {
          server.created_at_ms = now_ms();
        }
        locked.store.mcp_client_servers.push(server);
      }
      self.mark_store_dirty();
      locked.notice = Some("已保存 MCP 服务器配置".to_string());
      (
        previous,
        self.bump_store_disk_revision(),
        Self::snapshot_from_locked(&locked),
      )
    };
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      locked.store.mcp_client_servers = previous;
      return Err(err);
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_mcp_client_server(
    &self,
    app: &AppHandle,
    server_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let clean_id = server_id.trim();
    if clean_id.is_empty() {
      return Err("无效的 MCP 服务器 ID".to_string());
    }
    let (previous, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.mcp_client_servers.clone();
      let before = locked.store.mcp_client_servers.len();
      locked
        .store
        .mcp_client_servers
        .retain(|s| s.id != clean_id);
      if locked.store.mcp_client_servers.len() == before {
        return Err("未找到对应的 MCP 服务器".to_string());
      }
      if locked
        .store
        .group_chats
        .iter()
        .any(|g| g.mcp_server_ids.iter().any(|id| id == clean_id))
      {
        for g in &mut locked.store.group_chats {
          g.mcp_server_ids.retain(|id| id != clean_id);
        }
      }
      for t in &mut locked.store.scheduled_tasks {
        t.mcp_server_ids.retain(|id| id != clean_id);
      }
      self.mark_store_dirty();
      locked.notice = Some("已删除 MCP 服务器".to_string());
      (
        previous,
        self.bump_store_disk_revision(),
        Self::snapshot_from_locked(&locked),
      )
    };
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      locked.store.mcp_client_servers = previous;
      return Err(err);
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn import_mcp_client_servers(
    &self,
    app: &AppHandle,
    raw_json: &str,
  ) -> Result<ManagerSnapshot, String> {
    let parsed = crate::mcp_client::parse_mcp_servers_import_json(raw_json)?;
    let count = parsed.len();
    let (previous, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.mcp_client_servers.clone();
      for mut srv in parsed {
        if let Some(existing) = locked
          .store
          .mcp_client_servers
          .iter_mut()
          .find(|s| s.id == srv.id || s.name.eq_ignore_ascii_case(&srv.name))
        {
          srv.id = existing.id.clone();
          srv.created_at_ms = existing.created_at_ms;
          *existing = srv;
        } else if locked.store.mcp_client_servers.len() < 64 {
          locked.store.mcp_client_servers.push(srv);
        }
      }
      self.mark_store_dirty();
      locked.notice = Some(format!("已导入 {count} 个 MCP 服务器配置"));
      (
        previous,
        self.bump_store_disk_revision(),
        Self::snapshot_from_locked(&locked),
      )
    };
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      locked.store.mcp_client_servers = previous;
      return Err(err);
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn test_mcp_client_server(
    &self,
    server_id: &str,
  ) -> Result<Vec<crate::mcp_client::McpToolInfo>, String> {
    let clean_id = server_id.trim();
    let server = {
      let locked = self.inner.lock().await;
      locked
        .store
        .mcp_client_servers
        .iter()
        .find(|s| s.id == clean_id)
        .cloned()
        .ok_or_else(|| "未找到对应的 MCP 服务器".to_string())?
    };
    crate::mcp_client::list_tools_for_server(&server).await
  }

  pub async fn clip_active_webview_to_note(
    &self,
    app: &AppHandle,
    raw_provider: Option<&str>,
    raw_uuid: Option<&str>,
    custom_title: Option<&str>,
  ) -> Result<ManagerSnapshot, String> {
    #[cfg(not(desktop))]
    {
      let _ = (app, raw_provider, raw_uuid, custom_title);
      Err("网页一键剪藏仅支持桌面端".to_string())
    }
    #[cfg(desktop)]
    {
      let (wv_label, tag_hint) = {
        let locked = self.inner.lock().await;
        let explicit_key = match (raw_provider, raw_uuid) {
          (Some(p), Some(u)) => ProviderId::parse(p).and_then(|pid| {
            normalize_uuid(u).map(|uuid| AccountKey {
              provider_id: pid,
              uuid,
            })
          }),
          _ => None,
        };
        let target_key = explicit_key.or_else(|| locked.active_slot.as_ref().map(|s| s.account_key.clone()));
        if let Some(ref k) = target_key {
          if let Some(entry) = locked.warm_pool.get(k) {
            (entry.webview_label.clone(), k.provider_id.as_str().to_string())
          } else if let Some(tab_id) = locked.builtin_browser_active_tab_id.as_deref() {
            if let Some(tab) = locked.builtin_browser_tabs.iter().find(|t| t.id == tab_id) {
              (tab.label.clone(), "浏览器".to_string())
            } else {
              return Err("当前账号网页尚未加载，请先打开对应网页后再剪藏".to_string());
            }
          } else {
            return Err("当前账号网页尚未加载，请先打开对应网页后再剪藏".to_string());
          }
        } else if let Some(tab_id) = locked.builtin_browser_active_tab_id.as_deref() {
          if let Some(tab) = locked.builtin_browser_tabs.iter().find(|t| t.id == tab_id) {
            (tab.label.clone(), "浏览器".to_string())
          } else {
            return Err("当前没有正在浏览的网页可供剪藏".to_string());
          }
        } else {
          return Err("当前没有正在浏览的网页可供剪藏".to_string());
        }
      };

      let Some(wv) = app.get_webview(&wv_label) else {
        return Err("未找到活动网页视图，请先切换或刷新页面后再剪藏".to_string());
      };

      let (tx, rx) = tokio::sync::oneshot::channel::<String>();
      let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
      let tx_inner = Arc::clone(&tx_cell);
      let clip_js = r#"(() => {
        try {
          const sel = (window.getSelection && String(window.getSelection() || '').trim()) || '';
          const primary = document.querySelector('article, main, [role="main"]') || document.body;
          const full = ((primary && primary.innerText) || '').trim();
          const text = (sel.length >= 12 ? sel : full).slice(0, 24000);
          return JSON.stringify({
            title: String(document.title || '').trim().slice(0, 120),
            url: String(location.href || '').trim(),
            isSelection: sel.length >= 12,
            text
          });
        } catch (e) {
          return JSON.stringify({ error: String(e), title: '', url: '', isSelection: false, text: '' });
        }
      })()"#;

      wv.eval_with_callback(clip_js, move |raw| {
        if let Some(sender) = tx_inner.lock().unwrap_or_else(|e| e.into_inner()).take() {
          let _ = sender.send(raw);
        }
      })
      .map_err(|e| format!("读取当前网页正文失败: {e}"))?;

      let raw = tokio::time::timeout(std::time::Duration::from_millis(3200), rx)
        .await
        .map_err(|_| "读取当前网页超时，请确认网页已加载完成".to_string())?
        .map_err(|_| "读取当前网页通道中断".to_string())?;

      let parsed: serde_json::Value = serde_json::from_str::<String>(&raw)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .or_else(|| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .ok_or_else(|| "解析剪藏内容失败".to_string())?;

      if let Some(err) = parsed.get("error").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return Err(format!("读取网页剪藏失败: {err}"));
      }

      let page_title = parsed
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("网页剪藏");
      let final_title = custom_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(page_title);
      let url_opt = parsed
        .get("url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
      let body = parsed
        .get("text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
      if body.is_empty() && url_opt.is_none() {
        return Err("当前网页正文为空，无法剪藏".to_string());
      }
      let mut tags = vec!["剪藏".to_string()];
      if !tag_hint.is_empty() {
        tags.push(tag_hint);
      }
      self
        .save_clipped_webview_note(app, final_title, body, url_opt, tags)
        .await
    }
  }

  pub async fn export_note_bundle(
    &self,
    note_id: &str,
    format: &str,
  ) -> Result<NoteExportResponse, String> {
    let bundle = self.build_note_export_bundle(note_id, format).await?;
    Ok(NoteExportResponse {
      filename: bundle.filename,
      content: bundle.content,
      mime: bundle.mime_type.clone(),
      mime_type: bundle.mime_type,
    })
  }

  fn snapshot_from_locked(locked: &InnerState) -> ManagerSnapshot {
    let (active_account, switching_account) = match &locked.active_slot {
      Some(slot) if slot.committed => (Some(slot.account_key.clone()), None),
      Some(slot) => (None, Some(slot.account_key.clone())),
      None => (None, None),
    };

    #[cfg(desktop)]
    let mut warm_accounts = Vec::with_capacity(locked.warm_pool.len());

    #[cfg(not(desktop))]
    let warm_accounts = Vec::new();

    let providers = all_provider_infos();
    let account_errors = locked
      .account_page_errors
      .iter()
      .map(|(k, msg)| AccountPageError {
        provider_id: k.provider_id.clone(),
        uuid: k.uuid.clone(),
        message: msg.clone(),
      })
      .collect::<Vec<_>>();

    let mut settings_snap = locked.store.settings.clone();
    if settings_snap
      .reply_sound_custom_data_url
      .as_deref()
      .is_some_and(|s| s.starts_with("data:audio/"))
    {
      settings_snap.reply_sound_custom_data_url = Some(CUSTOM_REPLY_SOUND_FILE_SENTINEL.to_string());
    }

    let keep_ready_statuses = locked
      .store
      .accounts
      .iter()
      .map(|acc| {
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        #[cfg(desktop)]
        let webview_ready = locked.warm_pool.get(&key).is_some_and(|entry| {
          entry.timezone_at_load == acc.timezone && entry.paint_ready && entry.input_ready
            && entry.input_ready_flag.load(Ordering::Acquire)
        });
        #[cfg(desktop)]
        if webview_ready {
          warm_accounts.push(key.clone());
        }
        #[cfg(not(desktop))]
        let webview_ready = false;
        if !acc.keep_ready {
          return AccountKeepReadyStatus {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            enabled: false,
            state: KeepReadyState::Idle,
            detail: None,
          };
        }
        if let Some(err) = locked
          .keep_ready_errors
          .get(&key)
          .or_else(|| locked.account_page_errors.get(&key))
        {
          return AccountKeepReadyStatus {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            enabled: true,
            state: KeepReadyState::Failed,
            detail: Some(err.clone()),
          };
        }
        if let Some(reason) = locked.keep_ready_waiting_reasons.get(&key) {
          return AccountKeepReadyStatus {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            enabled: true,
            state: KeepReadyState::Waiting,
            detail: Some(reason.clone()),
          };
        }
        let muse_route_fp = if Self::uses_native_direct_stage(acc) && acc.provider_id.is_muse() {
          Self::account_route_fingerprint_locked(&locked.store, acc)
        } else {
          None
        };
        let is_ready = if Self::uses_native_direct_stage(acc) {
          if acc.auth_state != AuthState::Authenticated {
            false
          } else if acc.provider_id.is_muse() {
            Self::is_lightweight_muse_channel_ready(
              locked.muse_vm_keep_alive_state.get(&key),
              muse_route_fp.as_deref(),
              now_ms(),
            )
          } else {
            true
          }
        } else {
          webview_ready
        };
        if !is_ready {
          #[cfg(desktop)]
          if !Self::uses_native_direct_stage(acc) && locked.prewarm_failed.contains(&key) {
            return AccountKeepReadyStatus {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
              enabled: true,
              state: KeepReadyState::Failed,
              detail: Some("常驻页面预热失败，请检查代理或手动点击重试".to_string()),
            };
          }
          let waiting_detail = if Self::uses_native_direct_stage(acc) {
            if acc.provider_id.is_muse() {
              if muse_route_fp.is_none() {
                "当前代理线路尚未就绪".to_string()
              } else if let Some(st) = locked.muse_vm_keep_alive_state.get(&key) {
                if st.route_fingerprint.as_deref() == muse_route_fp.as_deref() {
                  if st.vm_ready && !st.channel_ready {
                    "VM 已唤醒，正在建立当前线路发送通道".to_string()
                  } else if !st.vm_ready && st.channel_ready {
                    "发送通道已连接，正在确认 VM 就绪状态".to_string()
                  } else {
                    "正在建立当前线路发送通道".to_string()
                  }
                } else {
                  "代理线路已变更，正在重新建立发送通道".to_string()
                }
              } else {
                "正在建立当前线路发送通道".to_string()
              }
            } else {
              "正在建立后台发送通道".to_string()
            }
          } else {
            "正在预热网页会话".to_string()
          };
          return AccountKeepReadyStatus {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            enabled: true,
            state: KeepReadyState::Waiting,
            detail: Some(waiting_detail),
          };
        }
        AccountKeepReadyStatus {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
          enabled: true,
          state: KeepReadyState::Ready,
          detail: None,
        }
      })
      .collect::<Vec<_>>();

    let active_routes = locked
      .store
      .accounts
      .iter()
      .filter_map(|acc| {
        if let Some(pid) = acc
          .proxy_pool_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
        {
          match Self::resolve_account_pool_route_candidates(
            &locked.store,
            pid,
            &acc.uuid,
            acc.provider_id.as_str(),
            Some(&acc.alias),
            acc.proxy_session_nonce.as_deref(),
            acc.proxy_pool_node_id.as_deref(),
            false,
          ) {
            Ok(Some((pool_name, candidates, expected_idx, pinned, _))) => {
              let live = if pinned { None } else { crate::proxy_bridge::active_pool_route(&acc.uuid) };
              let live_url = live.as_ref().map(|(url, _)| url);
              let matched = live_url.and_then(|u| {
                candidates
                  .iter()
                  .enumerate()
                  .find(|(_, (_, _, cu))| cu == u)
              });
              let (chosen_idx, failover_active) = match matched {
                Some((idx, _)) => (idx, live.is_some_and(|(_, failed_over)| failed_over)),
                None => (expected_idx, false),
              };
              let (nid, nname, nurl) = &candidates[chosen_idx];
              let safe_node_name = if nid.starts_with("manual:") {
                sanitize_proxy_display(nname)
              } else {
                nname.clone()
              };
              return Some(AccountActiveRoute {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
                display_label: format!("{pool_name} · {safe_node_name}"),
                actual_proxy: Some(sanitize_proxy_display(nurl.as_str())),
                failover_active,
                pool_id: Some(pid.to_string()),
                node_id: Some(nid.clone()),
              });
            }
            Ok(None) | Err(_) => {
              let pool_name = locked
                .store
                .proxy_pools
                .iter()
                .find(|p| p.id == pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| pid.to_string());
              return Some(AccountActiveRoute {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
                display_label: format!("{pool_name} · 节点不可用"),
                actual_proxy: None,
                failover_active: false,
                pool_id: Some(pid.to_string()),
                node_id: acc.proxy_pool_node_id.clone(),
              });
            }
          }
        }
        if let Some(raw_proxy) = acc
          .proxy_url
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
        {
          let safe = sanitize_proxy_display(raw_proxy);
          let relay_ready = locked.store.settings.relay_proxy.enabled
            && crate::singbox_sidecar::resolve_relay_outbound(
              &locked.store.settings.relay_proxy,
              &locked.store.proxy_pools,
            )
            .is_some();
          let (label, actual_proxy) = if acc.proxy_via_relay {
            if relay_ready {
              (format!("前置中转 · {safe}"), Some(safe))
            } else {
              (format!("待配置全局前置代理 · {safe}"), None)
            }
          } else {
            (safe.clone(), Some(safe))
          };
          return Some(AccountActiveRoute {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            display_label: label,
            actual_proxy,
            failover_active: false,
            pool_id: None,
            node_id: None,
          });
        }
        None
      })
      .collect::<Vec<_>>();

    ManagerSnapshot {
      platform: current_platform_name(),
      providers,
      accounts: locked.store.accounts.clone(),
      selected_provider_id: locked.selected_provider_id.clone(),
      active_account,
      switching_account,
      warm_accounts,
      last_committed: locked.store.last_committed.clone(),
      pending_cleanup: locked.store.pending_cleanup.clone(),
      conflicts: locked.conflicts.clone(),
      notice: locked.notice.clone(),
      modal_active: locked.modal_active,
      settings: settings_snap,
      global_shortcut_active: locked.global_shortcut_active,
      global_shortcut_error: locked.global_shortcut_error.clone(),
      group_chats_version: locked.store.group_chats.version(),
      local_team_tasks_version: (!locked.store.local_team_tasks.is_empty()).then(|| locked.store.local_team_tasks.version()),
      group_chats: Some(locked.store.group_chats.clone()),
      active_group_id: locked.active_group_id.clone(),
      external_agents: locked.store.external_agents.clone(),
      cue_direct_chats_version: locked.store.cue_direct_chats.version(),
      cue_direct_chats: Some(locked.store.cue_direct_chats.clone()),
      proxy_pools: locked.store.proxy_pools.clone(),
      account_errors,
      cue_browser_waiting_uuid: locked.cue_browser_waiting_uuid.clone(),
      hark_browser_waiting_uuid: locked.hark_browser_waiting_uuid.clone(),
      dot_browser_waiting_uuid: locked.dot_browser_waiting_uuid.clone(),
      dot_oauth_authorize_url: locked.dot_oauth_authorize_url.clone(),
      official_relay_url: crate::sync_bundle::official_relay_url(),
      protocol_capture_enabled: locked.protocol_capture_enabled,
      custom_providers: locked.store.custom_providers.clone(),
      prompt_templates: locked.store.prompt_templates.clone(),
      notes: locked.store.notes.clone(),
      scheduled_tasks: locked.store.scheduled_tasks.clone(),
      mcp_client_servers: locked.store.mcp_client_servers.clone(),
      self_hosted_sync_status: locked.self_hosted_sync_status.clone(),
      keep_ready_statuses,
      active_routes,
    }
  }

  pub async fn get_custom_reply_sound_data_url(&self) -> Option<String> {
    let (dir, current) = {
      let locked = self.inner.lock().await;
      (
        locked.app_data_dir.clone(),
        locked.store.settings.reply_sound_custom_data_url.clone(),
      )
    };
    match current.as_deref() {
      Some(s) if s == CUSTOM_REPLY_SOUND_FILE_SENTINEL => load_offloaded_custom_reply_sound(&dir),
      Some(s) if s.starts_with("data:audio/") => Some(s.to_string()),
      _ => load_offloaded_custom_reply_sound(&dir),
    }
  }

  fn acquire_account_edit_lock_arc(&self, key: &AccountKey) -> Arc<tokio::sync::Mutex<()>> {
    let mut guard = self
      .account_edit_locks
      .lock()
      .unwrap_or_else(|e| e.into_inner());
    Arc::clone(
      guard
        .entry(key.clone())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
    )
  }

  fn check_mobile_pool_route(pool: &ProxyPool, preferred_node_id: Option<&str>) -> Result<(), String> {
    let pinned = preferred_node_id.map(str::trim).filter(|s| !s.is_empty());
    let requires_sidecar = match pinned {
      Some(id) => !id.starts_with("manual:") && pool.subscription_nodes.iter().any(|n| n.id == id),
      None => pool.proxies.is_empty() && pool.subscription_nodes.iter().any(|n| n.enabled),
    };
    if requires_sidecar {
      return Err("订阅节点仅支持桌面端，请在账号设置中选择手动代理或明确选择直连".into());
    }
    Ok(())
  }

  fn check_mobile_relay(via_relay: bool) -> Result<(), String> {
    if via_relay {
      return Err("前置中转仅支持桌面端，请在账号设置中重新选择手动代理或直连".into());
    }
    Ok(())
  }

  fn inactive_subscription_ids(pool: &ProxyPool) -> HashSet<&str> {
    pool
      .subscription_nodes
      .iter()
      .filter(|n| !crate::singbox_sidecar::is_runnable_node(n))
      .map(|n| n.id.as_str())
      .collect()
  }

  fn runnable_pool_nodes(pool: &ProxyPool) -> Vec<crate::singbox_sidecar::PoolLocalNode> {
    let mut nodes = crate::singbox_sidecar::get_pool_local_nodes(&pool.id);
    if !nodes.is_empty() {
      // A refresh may remove a node before the previous listener is retired.
      let enabled: HashSet<_> = pool.subscription_nodes.iter()
        .filter(|n| crate::singbox_sidecar::is_runnable_node(n))
        .map(|n| n.id.as_str()).collect();
      nodes.retain(|n| enabled.contains(n.node_id.as_str()));
    }
    nodes
  }

  #[allow(clippy::too_many_arguments, clippy::type_complexity)]
  fn resolve_account_pool_route_candidates_with_pools(
    pools: &[ProxyPool],
    pool_id: &str,
    account_uuid: &str,
    provider_id: &str,
    alias: Option<&str>,
    session_nonce: Option<&str>,
    preferred_node_id: Option<&str>,
    expand_rand: bool,
  ) -> Result<Option<(String, Vec<(String, String, Url)>, usize, bool, bool)>, String> {
    let Some(pool) = pools.iter().find(|p| p.id == pool_id) else {
      return Ok(None);
    };
    if cfg!(mobile) {
      Self::check_mobile_pool_route(pool, preferred_node_id)?;
    }
    let sb_nodes = Self::runnable_pool_nodes(pool);
    let mut candidates: Vec<(String, String, Url)> =
      Vec::with_capacity(pool.proxies.len() + sb_nodes.len());
    for raw in &pool.proxies {
      let resolved = platform::resolve_proxy_url_template_with_session(
        raw,
        provider_id,
        account_uuid,
        alias,
        session_nonce,
        expand_rand,
      );
      if let Some(url) = platform::parse_account_proxy(&resolved)? {
        candidates.push((format!("manual:{raw}"), sanitize_proxy_display(raw), url));
      }
    }
    for n in sb_nodes {
      candidates.push((n.node_id, n.name, n.url));
    }
    let clean_pref = preferred_node_id.map(str::trim).filter(|s| !s.is_empty());
    let (active_idx, pinned) = if let Some(pref) = clean_pref {
      if let Some(idx) = candidates.iter().position(|(id, _, _)| id == pref) {
        (idx, true)
      } else if let Some(raw_manual) = pref.strip_prefix("manual:") {
        return Err(format!(
          "账号固定的手动代理节点已移除或无效（{}）",
          sanitize_proxy_display(raw_manual)
        ));
      } else if let Some(sub_node) = pool.subscription_nodes.iter().find(|n| n.id == pref) {
        if let Some(reason) = &sub_node.unsupported {
          return Err(format!("账号固定的节点「{}」不可用，{reason}", sub_node.name));
        }
        if sub_node.enabled {
          return Err(format!(
            "账号固定的节点「{}」未启动或超出运行上限（单池最多运行 {} 个节点）",
            sub_node.name,
            crate::singbox_sidecar::MAX_ACTIVE_NODES_PER_POOL
          ));
        } else {
          return Err(format!("账号固定的节点「{}」已被停用", sub_node.name));
        }
      } else {
        return Err(format!("账号固定的代理节点已不存在或已禁用（{pref}）"));
      }
    } else if candidates.is_empty() {
      return Ok(None);
    } else {
      (
        crate::proxy_bridge::hash_pool_node_index(account_uuid, candidates.len()),
        false,
      )
    };
    if candidates.is_empty() {
      return Ok(None);
    }
    Ok(Some((
      pool.name.clone(),
      candidates,
      active_idx,
      pinned,
      pool.dynamic_rotating,
    )))
  }

  #[allow(clippy::too_many_arguments, clippy::type_complexity)]
  fn resolve_account_pool_route_candidates(
    store: &AccountsStoreFile,
    pool_id: &str,
    account_uuid: &str,
    provider_id: &str,
    alias: Option<&str>,
    session_nonce: Option<&str>,
    preferred_node_id: Option<&str>,
    expand_rand: bool,
  ) -> Result<Option<(String, Vec<(String, String, Url)>, usize, bool, bool)>, String> {
    Self::resolve_account_pool_route_candidates_with_pools(
      &store.proxy_pools,
      pool_id,
      account_uuid,
      provider_id,
      alias,
      session_nonce,
      preferred_node_id,
      expand_rand,
    )
  }

  pub(super) fn resolve_account_effective_proxy_strict(
    store: &AccountsStoreFile,
    account: &AccountRecord,
  ) -> Result<Option<Url>, String> {
    if let Some(pool_id) = account
      .proxy_pool_id
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      let Some((_, candidates, active_idx, pinned, dynamic_rotating)) =
        Self::resolve_account_pool_route_candidates(
          store,
          pool_id,
          &account.uuid,
          account.provider_id.as_str(),
          Some(&account.alias),
          account.proxy_session_nonce.as_deref(),
          account.proxy_pool_node_id.as_deref(),
          false,
        )?
      else {
        return Err(format!("账号绑定的代理池（{pool_id}）不存在或暂无可用节点"));
      };
      let plan = store.proxy_pools.iter().find(|p| p.id == pool_id)
        .and_then(|pool| crate::proxy_bridge::automatic::Plan::for_account(account, pool, &candidates));
      let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
      let preferred_idx = if pinned { Some(active_idx) } else { None };
      let local_url = crate::proxy_bridge::resolve_account_pool_http_proxy(
        &account.uuid,
        pool_id,
        urls,
        preferred_idx,
        dynamic_rotating,
        plan,
      )?;
      return Ok(Some(local_url));
    }
    if cfg!(mobile) {
      Self::check_mobile_relay(account.proxy_via_relay)?;
    }
    let raw_proxy = account.proxy_url.as_deref().unwrap_or_default();
    if raw_proxy.trim().is_empty() {
      if account.proxy_via_relay {
        return Err("账号已开启通过全局前置代理，但缺少落地代理地址（待配置）".to_string());
      }
      return Ok(None);
    }
    let resolved_single = platform::resolve_proxy_url_template_with_session(
      raw_proxy,
      account.provider_id.as_str(),
      &account.uuid,
      Some(&account.alias),
      account.proxy_session_nonce.as_deref(),
      false,
    );
    if account.proxy_via_relay {
      if !store.settings.relay_proxy.enabled
        || crate::singbox_sidecar::resolve_relay_outbound(
          &store.settings.relay_proxy,
          &store.proxy_pools,
        )
        .is_none()
      {
        return Err("账号已开启通过全局前置代理，但本机尚未配置可用的全局前置代理（待配置）".to_string());
      }
      #[cfg(desktop)]
      crate::singbox_sidecar::chained_account_spec(account)?;
      return crate::singbox_sidecar::get_chained_account_proxy(&account.uuid)
        .map(Some)
        .ok_or_else(|| "账号前置中转代理尚未就绪".to_string());
    }
    match platform::parse_account_proxy(&resolved_single)? {
      Some(url) => Ok(Some(url)),
      None => Err("账号代理地址为空或解析失败".to_string()),
    }
  }

  fn resolve_account_effective_proxy(
    store: &AccountsStoreFile,
    account: &AccountRecord,
  ) -> Result<Option<Url>, String> {
    Self::resolve_account_effective_proxy_strict(store, account)
  }

  #[cfg(desktop)]
  pub(crate) fn set_cached_builtin_browser_proxy_mode(mode: &str) {
    let lock = BUILTIN_BROWSER_PROXY_MODE_CACHE
      .get_or_init(|| std::sync::RwLock::new(String::new()));
    if let Ok(mut guard) = lock.write() {
      *guard = mode.trim().to_string();
    }
  }

  #[cfg(desktop)]
  pub(crate) fn get_cached_builtin_browser_proxy_mode() -> String {
    BUILTIN_BROWSER_PROXY_MODE_CACHE
      .get_or_init(|| std::sync::RwLock::new(String::new()))
      .read()
      .map(|guard| guard.clone())
      .unwrap_or_default()
  }

  #[cfg(desktop)]
  fn build_builtin_browser_pool_route_update(
    pools: &[ProxyPool],
    mode: &str,
  ) -> Option<crate::proxy_bridge::AccountPoolRouteUpdate> {
    let rest = mode.trim().strip_prefix("pool:")?;
    let (pid, nid) = match rest.split_once(':') {
      Some((pid, nid)) if !nid.trim().is_empty() => (pid.trim(), Some(nid.trim())),
      _ => (rest.trim(), None),
    };
    if pid.is_empty() {
      return None;
    }
    if let Ok(Some((_, candidates, active_idx, pinned, dynamic_rotating))) =
      Self::resolve_account_pool_route_candidates_with_pools(
        pools,
        pid,
        "__builtin_browser__",
        "builtin_browser",
        Some("BuiltinBrowser"),
        None,
        nid,
        false,
      )
    {
      let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
      let preferred_idx = if pinned || nid.is_some() {
        Some(active_idx)
      } else {
        None
      };
      Some((
        "__builtin_browser__".to_string(),
        pid.to_string(),
        urls,
        preferred_idx,
        dynamic_rotating,
        None,
      ))
    } else {
      Some((
        "__builtin_browser__".to_string(),
        pid.to_string(),
        Vec::new(),
        nid.map(|_| 0),
        false,
        None,
      ))
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  fn sync_bound_pool_routes(store: &AccountsStoreFile, pool_id: &str) {
    let Some(pool) = store.proxy_pools.iter().find(|p| p.id == pool_id) else {
      return;
    };
    let mut has_template = false;
    let mut parsed: Vec<Url> = Vec::new();
    for p in &pool.proxies {
      if platform::proxy_url_has_account_template(p) {
        has_template = true;
      }
      if let Ok(Some(u)) = platform::parse_account_proxy(p) {
        parsed.push(u);
      }
    }
    parsed.extend(crate::singbox_sidecar::get_pool_local_proxies(&pool.id));
    let mut covered_uuids = std::collections::HashSet::new();
    for acc in store
      .accounts
      .iter()
      .filter(|a| a.proxy_pool_id.as_deref() == Some(pool_id))
    {
      covered_uuids.insert(acc.uuid.clone());
      if let Ok(Some((_, candidates, active_idx, pinned, dynamic_rotating))) =
        Self::resolve_account_pool_route_candidates(
          store,
          pool_id,
          &acc.uuid,
          acc.provider_id.as_str(),
          Some(&acc.alias),
          acc.proxy_session_nonce.as_deref(),
          acc.proxy_pool_node_id.as_deref(),
          false,
        )
      {
        let plan = crate::proxy_bridge::automatic::Plan::for_account(acc, pool, &candidates);
        let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
        let preferred_idx = if pinned { Some(active_idx) } else { None };
        crate::proxy_bridge::update_account_pool_route_if_present(
          &acc.uuid,
          pool_id,
          urls,
          preferred_idx,
          dynamic_rotating,
          plan,
        );
      } else {
        let preferred_idx = acc
          .proxy_pool_node_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(|_| 0);
        crate::proxy_bridge::update_account_pool_route_if_present(
          &acc.uuid,
          pool_id,
          Vec::new(),
          preferred_idx,
          false,
          None,
        );
      }
    }
    #[cfg(desktop)]
    if let Some((uuid, pid, urls, preferred_idx, dynamic_rotating, plan)) =
      Self::build_builtin_browser_pool_route_update(
        &store.proxy_pools,
        &store.settings.builtin_browser_proxy_mode,
      )
    {
      if pid == pool_id {
        covered_uuids.insert(uuid.clone());
        crate::proxy_bridge::update_account_pool_route_if_present(
          &uuid,
          &pid,
          urls,
          preferred_idx,
          dynamic_rotating,
          plan,
        );
      }
    }
    if !has_template {
      crate::proxy_bridge::sync_pool_routes_excluding(
        &pool.id,
        &parsed,
        pool.dynamic_rotating,
        &covered_uuids,
      );
    }
  }

  #[cfg(desktop)]
  pub(crate) async fn collect_and_sync_all_pool_routes_awaited(
    pools: &[ProxyPool],
    accounts: &[AccountRecord],
  ) {
    let mut pool_updates: Vec<(String, Vec<Url>, bool)> = Vec::new();
    for pool in pools {
      let mut has_template = false;
      let mut parsed: Vec<Url> = Vec::new();
      for p in &pool.proxies {
        if platform::proxy_url_has_account_template(p) {
          has_template = true;
        }
        if let Ok(Some(u)) = platform::parse_account_proxy(p) {
          parsed.push(u);
        }
      }
      parsed.extend(crate::singbox_sidecar::get_pool_local_proxies(&pool.id));
      if !has_template && !parsed.is_empty() {
        pool_updates.push((pool.id.clone(), parsed, pool.dynamic_rotating));
      }
    }

    let mut account_updates: Vec<crate::proxy_bridge::AccountPoolRouteUpdate> = Vec::new();
    for acc in accounts {
      let Some(pid) = acc
        .proxy_pool_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
      else {
        continue;
      };
      let Ok(Some((_, candidates, active_idx, pinned, dynamic_rotating))) =
        Self::resolve_account_pool_route_candidates_with_pools(
          pools,
          pid,
          &acc.uuid,
          acc.provider_id.as_str(),
          Some(&acc.alias),
          acc.proxy_session_nonce.as_deref(),
          acc.proxy_pool_node_id.as_deref(),
          false,
        )
      else {
        let preferred_idx = if acc
          .proxy_pool_node_id
          .as_deref()
          .map(str::trim)
          .is_some_and(|s| !s.is_empty())
        {
          Some(0)
        } else {
          None
        };
        account_updates.push((
          acc.uuid.clone(),
          pid.to_string(),
          Vec::new(),
          preferred_idx,
          false,
          None,
        ));
        continue;
      };
      let plan = pools.iter().find(|p| p.id == pid)
        .and_then(|pool| crate::proxy_bridge::automatic::Plan::for_account(acc, pool, &candidates));
      let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
      let preferred_idx = if pinned { Some(active_idx) } else { None };
      account_updates.push((
        acc.uuid.clone(),
        pid.to_string(),
        urls,
        preferred_idx,
        dynamic_rotating,
        plan,
      ));
    }
    let bb_mode = Self::get_cached_builtin_browser_proxy_mode();
    if let Some(bb_update) = Self::build_builtin_browser_pool_route_update(pools, &bb_mode) {
      account_updates.push(bb_update);
    }

    crate::proxy_bridge::sync_all_pool_and_account_routes_awaited(&pool_updates, &account_updates)
      .await;
  }

  fn expand_proxy_pool_entries(raw_lines: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_lines {
      let trimmed = raw.trim();
      if trimmed.is_empty() || trimmed.starts_with('#') {
        continue;
      }
      let safe_trimmed = sanitize_proxy_display(trimmed);
      if let Some((prefix, range_part)) = trimmed.rsplit_once(':') {
        let range_clean = range_part.trim_end_matches('/');
        if let Some((start_s, end_s)) = range_clean.split_once('-') {
          if !start_s.is_empty()
            && !end_s.is_empty()
            && start_s.bytes().all(|b| b.is_ascii_digit())
            && end_s.bytes().all(|b| b.is_ascii_digit())
          {
            let start_p: u16 = start_s.parse().map_err(|_| format!("端口范围无效: {safe_trimmed}"))?;
            let end_p: u16 = end_s.parse().map_err(|_| format!("端口范围无效: {safe_trimmed}"))?;
            if start_p == 0 || end_p < start_p || end_p - start_p > 100 {
              return Err(format!("端口范围无效或跨度过大(最多100个): {safe_trimmed}"));
            }
            for port in start_p..=end_p {
              let candidate = format!("{prefix}:{port}");
              let safe_candidate = sanitize_proxy_display(&candidate);
              let parsed = platform::parse_account_proxy(&candidate)
                .map_err(|e| redact_proxy_credentials_in_text(&e))?
                .ok_or_else(|| format!("代理地址无效: {safe_candidate}"))?;
              let normalized = platform::format_account_proxy(&parsed);
              if seen.insert(normalized.clone()) {
                out.push(normalized);
              }
            }
            continue;
          }
        }
      }
      let parsed = platform::parse_account_proxy(trimmed)
        .map_err(|e| redact_proxy_credentials_in_text(&e))?
        .ok_or_else(|| format!("代理地址无效: {safe_trimmed}"))?;
      let normalized = platform::format_account_proxy(&parsed);
      if seen.insert(normalized.clone()) {
        out.push(normalized);
      }
    }
    if out.is_empty() {
      return Err("请至少输入一条有效代理地址".to_string());
    }
    Ok(out)
  }

  pub(crate) async fn sync_singbox_runtime(&self, app: &AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    {
      let _proxy_guard = self.proxy_config_lock.lock().await;
      let (pools, relay_proxy, accounts) = {
        let locked = self.inner.lock().await;
        (
          locked.store.proxy_pools.clone(),
          locked.store.settings.relay_proxy.clone(),
          locked.store.accounts.clone(),
        )
      };
      crate::singbox_sidecar::sync_runtime(app, &pools, &relay_proxy, &accounts).await?;
      if let Some(warn) = crate::singbox_sidecar::take_last_bypass_warning() {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(warn);
      }
      Self::collect_and_sync_all_pool_routes_awaited(&pools, &accounts).await;
    }
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
  }

  fn emit_to_shell<S: Serialize + Clone>(app: &AppHandle, event: &str, payload: S) {
    #[cfg(desktop)]
    {
      let _ = app.emit_to("manager", event, payload.clone());
      if app.get_webview_window("quick-ask").is_some() {
        let _ = app.emit_to("quick-ask", event, payload);
      }
    }
    #[cfg(not(desktop))]
    {
      let _ = app.emit(event, payload);
    }
  }

  pub(super) fn compute_snapshot_hash(snap: &ManagerSnapshot) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();

    snap.platform.hash(&mut h);
    snap.selected_provider_id.hash(&mut h);
    snap.active_account.hash(&mut h);
    snap.switching_account.hash(&mut h);
    snap.warm_accounts.hash(&mut h);
    snap.last_committed.hash(&mut h);
    snap.pending_cleanup.hash(&mut h);
    snap.notice.hash(&mut h);
    snap.modal_active.hash(&mut h);
    snap.global_shortcut_active.hash(&mut h);
    snap.global_shortcut_error.hash(&mut h);
    snap.group_chats_version.hash(&mut h);
    snap.local_team_tasks_version.hash(&mut h);
    snap.group_chats.as_ref().map(ChatHistory::version).hash(&mut h);
    snap.active_group_id.hash(&mut h);
    snap.cue_direct_chats_version.hash(&mut h);
    snap.cue_direct_chats.as_ref().map(ChatHistory::version).hash(&mut h);
    snap.cue_browser_waiting_uuid.hash(&mut h);
    snap.hark_browser_waiting_uuid.hash(&mut h);
    snap.dot_browser_waiting_uuid.hash(&mut h);
    snap.dot_oauth_authorize_url.hash(&mut h);
    snap.official_relay_url.hash(&mut h);
    snap.protocol_capture_enabled.hash(&mut h);

    snap.providers.len().hash(&mut h);
    for p in &snap.providers {
      p.id.hash(&mut h);
      p.name.hash(&mut h);
      p.short_name.hash(&mut h);
      p.enabled.hash(&mut h);
      p.status_text.hash(&mut h);
      p.entry_url.hash(&mut h);
      p.homepage_url.hash(&mut h);
      p.is_custom.hash(&mut h);
    }

    snap.accounts.len().hash(&mut h);
    for acc in &snap.accounts {
      acc.provider_id.hash(&mut h);
      acc.uuid.hash(&mut h);
      acc.alias.hash(&mut h);
      acc.remark.hash(&mut h);
      acc.account_email.hash(&mut h);
      acc.account_email_manual.hash(&mut h);
      acc.agent_name.hash(&mut h);
      acc.created_at_ms.hash(&mut h);
      acc.auto_alias.hash(&mut h);
      acc.proxy_url.hash(&mut h);
      acc.proxy_via_relay.hash(&mut h);
      acc.proxy_pool_id.hash(&mut h);
      acc.proxy_pool_node_id.hash(&mut h);
      acc.proxy_session_nonce.hash(&mut h);
      acc.timezone.hash(&mut h);
      acc.avatar_url.hash(&mut h);
      acc.quota_text.hash(&mut h);
      acc.quota_percent.hash(&mut h);
      if let Some(ref qd) = acc.quota_detail {
        1u8.hash(&mut h);
        qd.observed_at_ms.hash(&mut h);
        qd.plan_label.hash(&mut h);
        qd.plan_value.hash(&mut h);
        qd.plan_subtext.hash(&mut h);
        qd.plan_used_percent.hash(&mut h);
        qd.extra_label.hash(&mut h);
        qd.extra_value.hash(&mut h);
        qd.extra_subtext.hash(&mut h);
        qd.extra_used_percent.hash(&mut h);
      } else {
        0u8.hash(&mut h);
      }
      std::mem::discriminant(&acc.auth_state).hash(&mut h);
      acc.auth_updated_at_ms.hash(&mut h);
      acc.cookie_expires_at_ms.hash(&mut h);
      acc.cookie_session_only.hash(&mut h);
      acc.lightweight_chat.hash(&mut h);
      acc.keep_ready.hash(&mut h);
      acc.keep_ready_updated_at_ms.hash(&mut h);
      acc.cue_agents.len().hash(&mut h);
      for ca in &acc.cue_agents {
        ca.agent_uid.hash(&mut h);
        ca.session_uid.hash(&mut h);
        ca.name.hash(&mut h);
        ca.description.hash(&mut h);
        ca.avatar_url.hash(&mut h);
        ca.is_manus.hash(&mut h);
        ca.is_custom.hash(&mut h);
        ca.role_prompt.hash(&mut h);
      }
      acc.active_cue_agent_uid.hash(&mut h);
    }

    snap.conflicts.len().hash(&mut h);
    for c in &snap.conflicts {
      c.uuid.hash(&mut h);
      c.providers.hash(&mut h);
    }

    let s = &snap.settings;
    s.minimize_to_tray.hash(&mut h);
    s.global_shortcut.hash(&mut h);
    s.ui_zoom_percent.hash(&mut h);
    s.auto_approve.hash(&mut h);
    s.isolate_same_proxy_keep_alive.hash(&mut h);
    s.max_warm_desktop_views.hash(&mut h);
    s.idle_reclaim_mins.hash(&mut h);
    s.silent_sync_interval_mins.hash(&mut h);
    s.enable_protocol_transport.hash(&mut h);
    s.reply_notification_enabled.hash(&mut h);
    s.reply_sound_enabled.hash(&mut h);
    s.reply_sound_preset.hash(&mut h);
    s.reply_sound_volume.hash(&mut h);
    s.reply_sound_custom_name.hash(&mut h);
    s.reply_sound_custom_data_url.hash(&mut h);
    s.notify_only_when_background.hash(&mut h);
    s.ai_note_access_enabled.hash(&mut h);
    s.low_quota_alert_threshold_pct.hash(&mut h);
    s.auto_failover_enabled.hash(&mut h);
    s.persistent_keep_alive_enabled.hash(&mut h);
    s.mask_account_email.hash(&mut h);
    s.auto_quota_relay_enabled.hash(&mut h);
    s.quick_ask_shortcut.hash(&mut h);
    s.floating_ball_enabled.hash(&mut h);
    s.muse_approval_mode.hash(&mut h);
    if let Some(ref b) = s.main_window_bounds {
      1u8.hash(&mut h);
      (b.x, b.y, b.width, b.height, b.maximized).hash(&mut h);
    } else {
      0u8.hash(&mut h);
    }
    (
      s.relay_proxy.enabled,
      &s.relay_proxy.pool_id,
      &s.relay_proxy.node_id,
      &s.relay_proxy.manual_url,
      s.relay_proxy.bypass_tun,
    )
      .hash(&mut h);
    std::mem::discriminant(&s.webdav.provider).hash(&mut h);
    (
      &s.webdav.url,
      &s.webdav.username,
      &s.webdav.filename,
      &s.webdav.gist_id,
      &s.webdav.slot_id,
      s.webdav.sync_events_cursor,
      s.webdav.sync_failed_event_seq,
      s.webdav.sync_realtime_enabled,
      s.webdav.auto_sync_enabled,
    )
      .hash(&mut h);
    (
      s.webdav.auto_pull_on_startup,
      s.webdav.auto_push_on_auth,
      s.webdav.auto_pull_on_resume,
      s.webdav.auto_push_interval_mins,
      s.webdav.auto_include_proxy,
      s.webdav.last_sync_at_ms,
      s.webdav.last_remote_exported_at_ms,
      s.webdav.last_remote_snapshot_revision,
      &s.webdav.last_sync_status,
    )
      .hash(&mut h);
    (
      s.browser_bridge.enabled,
      s.browser_bridge.port,
      &s.browser_bridge.token,
      s.browser_bridge.max_agent_steps,
      s.browser_bridge.require_approval_for_sensitive,
    )
      .hash(&mut h);
    s.im_channels.len().hash(&mut h);
    for ch in &s.im_channels {
      std::mem::discriminant(&ch.kind).hash(&mut h);
      std::mem::discriminant(&ch.target_kind).hash(&mut h);
      std::mem::discriminant(&ch.reply_mode).hash(&mut h);
      (
        &ch.id,
        &ch.name,
        ch.enabled,
        &ch.target_group_id,
        &ch.target_account,
        ch.allow_all_senders,
        &ch.allowed_senders,
        &ch.wechat_base_url,
        &ch.wechat_bot_id,
        &ch.wechat_user_id,
        &ch.qq_app_id,
        ch.qq_sandbox,
      )
        .hash(&mut h);
    }
    s.builtin_browser_proxy_mode.hash(&mut h);
    s.builtin_browser_bookmarks.len().hash(&mut h);
    for bm in &s.builtin_browser_bookmarks {
      (&bm.id, &bm.title, &bm.url).hash(&mut h);
    }
    (
      s.muse_browser_plugin.enabled,
      s.muse_browser_plugin.read_only,
      s.muse_browser_plugin.allow_all_muse_background,
      &s.muse_browser_plugin.relay_mode,
      &s.muse_browser_plugin.custom_relay_url,
      s.muse_browser_plugin.local_port,
      &s.muse_browser_plugin.public_mcp_url,
      s.muse_browser_plugin.auto_start_tunnel,
      s.muse_browser_plugin.user_configured,
      &s.muse_browser_plugin.bound_muse_uuids,
    )
      .hash(&mut h);

    snap.external_agents.len().hash(&mut h);
    for ext in &snap.external_agents {
      std::mem::discriminant(&ext.kind).hash(&mut h);
      (
        &ext.id,
        &ext.name,
        &ext.base_url,
        ext.api_key.len(),
        &ext.model,
        &ext.command,
        &ext.args,
        &ext.workdir,
        ext.created_at_ms,
      )
        .hash(&mut h);
    }

    snap.proxy_pools.len().hash(&mut h);
    for pool in &snap.proxy_pools {
      (
        &pool.id,
        &pool.name,
        &pool.proxies,
        &pool.timezone,
        &pool.subscription_url,
        &pool.node_filter,
        pool.subscription_updated_at_ms,
        pool.bypass_tun,
        pool.dynamic_rotating,
        pool.updated_at_ms,
        pool.subscription_nodes.len(),
      )
        .hash(&mut h);
      for n in &pool.subscription_nodes {
        (&n.id, &n.name, &n.protocol, &n.server, n.port, n.enabled, &n.unsupported).hash(&mut h);
      }
    }

    snap.account_errors.len().hash(&mut h);
    for err in &snap.account_errors {
      (&err.provider_id, &err.uuid, &err.message).hash(&mut h);
    }

    snap.custom_providers.len().hash(&mut h);
    for cp in &snap.custom_providers {
      (&cp.id, &cp.name, &cp.short_name, &cp.entry_url, &cp.allowed_hosts, cp.created_at_ms)
        .hash(&mut h);
    }

    snap.prompt_templates.len().hash(&mut h);
    for tpl in &snap.prompt_templates {
      (
        &tpl.id,
        &tpl.shortcut,
        &tpl.title,
        &tpl.content,
        &tpl.tags,
        &tpl.persona_prompt,
        tpl.updated_at_ms,
      )
        .hash(&mut h);
    }

    hash_notes_into(&snap.notes, &mut h);

    snap.scheduled_tasks.len().hash(&mut h);
    for t in &snap.scheduled_tasks {
      match t.schedule {
        crate::storage::ScheduledTaskSchedule::Daily { hour, minute } => (0u8, hour, minute).hash(&mut h),
        crate::storage::ScheduledTaskSchedule::Interval { every_mins } => (1u8, every_mins).hash(&mut h),
      }
      (
        &t.id,
        &t.title,
        &t.provider_id,
        &t.account_uuid,
        &t.prompt,
        t.enabled,
        t.auto_failover_on_limit,
        t.notify_on_finish,
      )
        .hash(&mut h);
      (
        t.last_run_at_ms,
        &t.last_status,
        &t.last_summary,
        &t.monitor_url,
        &t.monitor_condition,
        &t.last_content_hash,
        t.notify_im_channels,
        &t.mcp_server_ids,
        &t.mcp_allowed_tools,
        t.created_at_ms,
      )
        .hash(&mut h);
    }

    snap.mcp_client_servers.len().hash(&mut h);
    for srv in &snap.mcp_client_servers {
      std::mem::discriminant(&srv.transport).hash(&mut h);
      (
        &srv.id,
        &srv.name,
        srv.enabled,
        &srv.command,
        &srv.args,
        srv.env.len(),
        &srv.url,
        srv.headers.len(),
        &srv.allowed_tools,
        srv.require_approval_for_writes,
        srv.created_at_ms,
      )
        .hash(&mut h);
    }

    (
      snap.self_hosted_sync_status.connected,
      snap.self_hosted_sync_status.connecting,
      snap.self_hosted_sync_status.latest_seq,
      &snap.self_hosted_sync_status.last_error,
    )
      .hash(&mut h);

    snap.keep_ready_statuses.len().hash(&mut h);
    for kr in &snap.keep_ready_statuses {
      std::mem::discriminant(&kr.state).hash(&mut h);
      (&kr.provider_id, &kr.uuid, kr.enabled, &kr.detail).hash(&mut h);
    }

    snap.active_routes.len().hash(&mut h);
    for r in &snap.active_routes {
      (
        &r.provider_id,
        &r.uuid,
        &r.display_label,
        &r.actual_proxy,
        r.failover_active,
        &r.pool_id,
        &r.node_id,
      )
        .hash(&mut h);
    }

    let out = h.finish();
    if out == 0 { 1 } else { out }
  }

  pub(super) fn bump_store_disk_revision(&self) -> u64 {
    self.store_disk_revision.fetch_add(1, Ordering::AcqRel) + 1
  }

  pub(super) fn has_pending_store_save(&self) -> bool {
    self.store_disk_written_revision.load(Ordering::Acquire)
      < self.store_disk_revision.load(Ordering::Acquire)
  }

  pub(super) fn schedule_debounced_store_save(&self) {
    self.bump_store_disk_revision();
    self.store_save_notify.notify_one();
  }

  /// 给额度更新时间、头像画面、Cookie 到期时间这类会不停变化、又能随时重新取到的字段用。
  /// 只标记为待保存：搭下一次保存一起写，最迟 `STORE_LAZY_SAVE_MAX_DELAY` 后落盘，正常退出时也会写。
  pub(super) fn schedule_lazy_store_save(&self) {
    self.bump_store_disk_revision();
  }

  pub(super) async fn persist_store_serialized(&self, min_rev: u64) -> Result<(), String> {
    let _write_guard = self.store_disk_write_lock.lock().await;
    if min_rev > 0 && self.store_disk_written_revision.load(Ordering::Acquire) >= min_rev {
      return Ok(());
    }
    #[cfg(test)]
    if self.force_disk_write_error.load(Ordering::Acquire) {
      return Err("模拟磁盘写入失败".to_string());
    }
    let (path, store, snapshot_rev) = {
      let locked = self.inner.lock().await;
      (
        locked.store_path.clone(),
        locked.store.clone(),
        self.store_disk_revision.load(Ordering::Acquire),
      )
    };
    let prev_chats_sig = self
      .last_written_chats_sig
      .lock()
      .ok()
      .and_then(|g| g.clone());
    let prev_notes_sig = self
      .last_written_notes_sig
      .lock()
      .ok()
      .and_then(|g| *g);
    let (next_chats_sig, next_notes_sig) = tokio::task::spawn_blocking(move || {
      let chats_cell = std::sync::Mutex::new(prev_chats_sig);
      let notes_cell = std::sync::Mutex::new(prev_notes_sig);
      save_store_sharded_atomic(&path, &store, &chats_cell, &notes_cell)?;
      Ok::<_, String>((
        chats_cell.into_inner().ok().flatten(),
        notes_cell.into_inner().ok().flatten(),
      ))
    })
    .await
    .map_err(|e| format!("后台保存配置任务中断: {e}"))??;
    if let Ok(mut g) = self.last_written_chats_sig.lock() {
      *g = next_chats_sig;
    }
    if let Ok(mut g) = self.last_written_notes_sig.lock() {
      *g = next_notes_sig;
    }
    self
      .store_disk_written_revision
      .fetch_max(snapshot_rev, Ordering::AcqRel);
    Ok(())
  }

  pub(super) async fn run_debounced_store_writer_once(
    &self,
    app: Option<&AppHandle>,
  ) -> Result<(), String> {
    if !self.has_pending_store_save() {
      return Ok(());
    }
    let target_rev = self.store_disk_revision.load(Ordering::Acquire);
    match self.persist_store_serialized(target_rev).await {
      Ok(()) => {
        let cleared_notice_snap = {
          let mut locked = self.inner.lock().await;
          if locked
            .notice
            .as_deref()
            .is_some_and(|n| n.starts_with("后台保存配置失败"))
          {
            locked.notice = None;
            Some(Self::snapshot_from_locked(&locked))
          } else {
            None
          }
        };
        if let (Some(app_h), Some(snap)) = (app, cleared_notice_snap) {
          self.emit_snapshot(app_h, &snap);
        }
        Ok(())
      }
      Err(err) => {
        let snap = {
          let mut locked = self.inner.lock().await;
          locked.notice = Some(format!("后台保存配置失败，将自动重试：{err}"));
          Self::snapshot_from_locked(&locked)
        };
        if let Some(app_h) = app {
          self.emit_snapshot(app_h, &snap);
        }
        Err(err)
      }
    }
  }

  pub fn start_debounced_store_writer(self: &Arc<Self>, app: AppHandle) {
    const BACKOFF_MS: &[u64] = &[1000, 2000, 5000, 10000, 30000];
    let mgr = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      let mut fail_streak = 0usize;
      let mut last_write: Option<std::time::Instant> = None;
      loop {
        if fail_streak == 0 {
          // 写盘期间来的请求，notify 会留着，这里立刻返回，不会漏。
          tokio::select! {
            _ = mgr.store_save_notify.notified() => {
              tokio::time::sleep(debounced_store_save_delay(last_write.map(|t| t.elapsed()))).await;
            }
            _ = tokio::time::sleep(STORE_LAZY_SAVE_MAX_DELAY) => {}
          }
        } else {
          let wait_ms = BACKOFF_MS[(fail_streak - 1).min(BACKOFF_MS.len() - 1)];
          tokio::select! {
            _ = mgr.store_save_notify.notified() => {
              tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            _ = tokio::time::sleep(std::time::Duration::from_millis(wait_ms)) => {}
          }
        }
        let had_pending = mgr.has_pending_store_save();
        if mgr.run_debounced_store_writer_once(Some(&app)).await.is_ok() {
          fail_streak = 0;
          if had_pending {
            last_write = Some(std::time::Instant::now());
          }
        } else {
          fail_streak = fail_streak.saturating_add(1);
        }
      }
    });
  }

  pub async fn flush_pending_store_save(&self) -> Result<(), String> {
    let mut attempts = 0usize;
    while self.has_pending_store_save() {
      let target_rev = self.store_disk_revision.load(Ordering::Acquire);
      match self.persist_store_serialized(target_rev).await {
        Ok(()) => {
          attempts = 0;
        }
        Err(err) => {
          attempts += 1;
          crate::applog!("[store-flush] 异步落盘失败 (attempt {attempts}): {err}");
          if attempts >= 2 {
            return Err(err);
          }
          tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
      }
    }
    Ok(())
  }

  fn lock_tokio_mutex_sync<'a, T>(mutex: &'a tokio::sync::Mutex<T>) -> tokio::sync::MutexGuard<'a, T> {
    match tokio::runtime::Handle::try_current() {
      Err(_) => mutex.blocking_lock(),
      Ok(handle) => {
        if let Ok(g) = mutex.try_lock() {
          return g;
        }
        if matches!(handle.runtime_flavor(), tokio::runtime::RuntimeFlavor::MultiThread) {
          return tokio::task::block_in_place(|| mutex.blocking_lock());
        }
        // Fallback for current_thread runtime (e.g. unit tests) without panicking.
        for _ in 0..400 {
          if let Ok(g) = mutex.try_lock() {
            return g;
          }
          std::thread::sleep(std::time::Duration::from_millis(10));
        }
        mutex
          .try_lock()
          .expect("timed out waiting for mutex on current_thread runtime")
      }
    }
  }

  pub fn flush_pending_store_save_blocking(&self) -> Result<(), String> {
    let mut attempts = 0usize;
    while self.has_pending_store_save() {
      let _write_guard = Self::lock_tokio_mutex_sync(&self.store_disk_write_lock);
      if !self.has_pending_store_save() {
        break;
      }
      #[cfg(test)]
      if self.force_disk_write_error.load(Ordering::Acquire) {
        return Err("模拟磁盘写入失败".to_string());
      }
      let (path, store, target_rev) = {
        let locked = Self::lock_tokio_mutex_sync(&self.inner);
        (
          locked.store_path.clone(),
          locked.store.clone(),
          self.store_disk_revision.load(Ordering::Acquire),
        )
      };
      match save_store_sharded_atomic(
        &path,
        &store,
        &self.last_written_chats_sig,
        &self.last_written_notes_sig,
      ) {
        Ok(()) => {
          self
            .store_disk_written_revision
            .fetch_max(target_rev, Ordering::AcqRel);
          attempts = 0;
        }
        Err(err) => {
          attempts += 1;
          crate::applog!("[store-flush] 退出前落盘失败 (attempt {attempts}): {err}");
          if attempts >= 2 {
            return Err(err);
          }
          std::thread::sleep(std::time::Duration::from_millis(50));
        }
      }
    }
    Ok(())
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  fn compute_tray_menu_hash(snap: &ManagerSnapshot) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    snap.settings.reply_sound_enabled.hash(&mut hasher);
    snap.settings.low_quota_alert_threshold_pct.hash(&mut hasher);
    if let Some(ref act) = snap.active_account {
      act.provider_id.as_str().hash(&mut hasher);
      act.uuid.hash(&mut hasher);
    }
    snap.warm_accounts.len().hash(&mut hasher);
    for w in &snap.warm_accounts {
      w.provider_id.as_str().hash(&mut hasher);
      w.uuid.hash(&mut hasher);
    }
    snap.accounts.len().hash(&mut hasher);
    for acc in &snap.accounts {
      acc.provider_id.as_str().hash(&mut hasher);
      acc.uuid.hash(&mut hasher);
      acc.alias.hash(&mut hasher);
      acc.agent_name.hash(&mut hasher);
      acc.quota_percent.hash(&mut hasher);
      std::mem::discriminant(&acc.auth_state).hash(&mut hasher);
    }
    let h = hasher.finish();
    if h == 0 { 1 } else { h }
  }

  fn prepare_snapshot_event(&self, snap: &ManagerSnapshot) -> Option<ManagerSnapshot> {
    // Every write to ChatHistory advances its version. Hash the versions instead of
    // walking all messages, then attach only the lists that changed.
    let mut event = snap.clone();
    let groups = event.group_chats.take();
    let direct = event.cue_direct_chats.take();
    let hash = Self::compute_snapshot_hash(&event);
    let mut last = self.last_emitted_snapshot.lock().unwrap_or_else(|e| e.into_inner());
    if hash != 0 && last.as_ref().is_some_and(|s| s.0 == hash) {
      return None;
    }
    if last.as_ref().is_none_or(|s| s.1 != event.group_chats_version) {
      event.group_chats = groups;
    }
    if last.as_ref().is_none_or(|s| s.2 != event.cue_direct_chats_version) {
      event.cue_direct_chats = direct;
    }
    *last = Some((hash, event.group_chats_version.clone(), event.cue_direct_chats_version.clone()));
    Some(event)
  }

  fn emit_snapshot(&self, app: &AppHandle, snap: &ManagerSnapshot) {
    let Some(event) = self.prepare_snapshot_event(snap) else { return };
    #[cfg(desktop)]
    {
      let tray_hash = Self::compute_tray_menu_hash(snap);
      if tray_hash != 0 && self.last_tray_menu_hash.swap(tray_hash, Ordering::AcqRel) != tray_hash {
        crate::refresh_tray_menu(app, snap);
      }
    }
    Self::emit_to_shell(app, "manager-state-changed", &event);
  }

  fn emit_stream_delta(&self, app: &AppHandle, delta: &ChatStreamDeltaEvent) {
    Self::emit_to_shell(app, "chat-stream-delta", delta);
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  fn build_account_meta_patch_locked(
    locked: &InnerState,
    key: &AccountKey,
  ) -> Option<AccountMetaPatchEvent> {
    let acc = locked
      .store
      .accounts
      .iter()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)?;
    Some(AccountMetaPatchEvent {
      provider_id: acc.provider_id.clone(),
      account_uuid: acc.uuid.clone(),
      alias: acc.alias.clone(),
      auto_alias: acc.auto_alias,
      remark: acc.remark.clone(),
      account_email: acc.account_email.clone(),
      account_email_manual: acc.account_email_manual,
      agent_name: acc.agent_name.clone(),
      avatar_url: acc.avatar_url.clone(),
      quota_text: acc.quota_text.clone(),
      quota_percent: acc.quota_percent,
      quota_detail: acc.quota_detail.clone(),
      auth_state: acc.auth_state,
      cookie_expires_at_ms: acc.cookie_expires_at_ms,
      cookie_session_only: acc.cookie_session_only,
      page_error: locked.account_page_errors.get(key).cloned(),
    })
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn emit_account_meta_patch(&self, app: &AppHandle, patch: &AccountMetaPatchEvent) {
    Self::emit_to_shell(app, "account-meta-patch", patch);
  }

  pub async fn get_snapshot(&self) -> ManagerSnapshot {
    let mut locked = self.inner.lock().await;
    locked.self_hosted_sync_status = self.self_hosted_rt.status();
    Self::snapshot_from_locked(&locked)
  }

  pub(crate) async fn emit_current_snapshot(&self, app: &AppHandle) {
    *self.last_emitted_snapshot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
  }

  #[cfg(desktop)]
  fn collect_startup_singbox_subset(
    store: &AccountsStoreFile,
    candidate_key: Option<&AccountKey>,
  ) -> Option<(Vec<ProxyPool>, crate::storage::RelayProxyConfig, Vec<AccountRecord>)> {
    let key = candidate_key?;
    let acc = store
      .accounts
      .iter()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)?;
    if let Some(pid) = acc
      .proxy_pool_id
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      let pool = store.proxy_pools.iter().find(|p| p.id == pid)?;
      if !pool.subscription_nodes.iter().any(|n| n.enabled) {
        return None;
      }
      let disabled_relay = crate::storage::RelayProxyConfig {
        enabled: false,
        ..Default::default()
      };
      return Some((vec![pool.clone()], disabled_relay, vec![acc.clone()]));
    }
    if acc.proxy_via_relay {
      if !store.settings.relay_proxy.enabled {
        return None;
      }
      let relay = store.settings.relay_proxy.clone();
      let mut sub_pools = Vec::new();
      if let Some(rpid) = relay
        .pool_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        if let Some(pool) = store.proxy_pools.iter().find(|p| p.id == rpid) {
          sub_pools.push(pool.clone());
        }
      }
      return Some((sub_pools, relay, vec![acc.clone()]));
    }
    None
  }

  fn reserve_startup_switch(&self) -> Option<u64> {
    let next = INITIAL_SWITCH_SEQ + 1;
    self.current_seq.compare_exchange(INITIAL_SWITCH_SEQ, next, Ordering::SeqCst, Ordering::SeqCst)
      .ok().map(|_| next)
  }

  pub async fn run_startup_tasks(self: &Arc<Self>, app: &AppHandle) {
    self.retry_pending_cleanups(app).await;
    #[cfg_attr(not(mobile), allow(unused_mut))]
    let mut candidate = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() || self.current_seq.load(Ordering::SeqCst) != INITIAL_SWITCH_SEQ {
        None
      } else if let Some(key) = locked.store.last_committed.clone() {
        let in_cleanup = locked.store.profile_cleanup_pending(&key);
        let exists = locked
          .store
          .accounts
          .iter()
          .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid);
        let enabled = resolve_provider(&key.provider_id)
          .is_some_and(|spec| spec.info.enabled);
        if in_cleanup || !exists {
          locked.store.last_committed = None;
          self.schedule_debounced_store_save();
          locked.notice = Some("上次记录的账号键不存在或已清理，已回到管理页".to_string());
          None
        } else if !enabled {
          None
        } else {
          locked.selected_provider_id = key.provider_id.clone();
          Some(key)
        }
      } else {
        None
      }
    };

    #[cfg(mobile)]
    {
      candidate = None;
    }

    #[cfg(desktop)]
    {
      let (initial_shortcut, initial_quick_ask_shortcut, initial_floating_ball, subset_opt) = {
        let locked = self.inner.lock().await;
        (
          locked.store.settings.global_shortcut.clone(),
          locked.store.settings.quick_ask_shortcut.clone(),
          locked.store.settings.floating_ball_enabled,
          Self::collect_startup_singbox_subset(&locked.store, candidate.as_ref()),
        )
      };
      let shortcut_res = Self::apply_global_shortcut_on(app, &initial_shortcut).await;
      let mut locked = self.inner.lock().await;
      match shortcut_res {
        Ok(active) => {
          locked.global_shortcut_active = active;
          locked.global_shortcut_error = None;
        }
        Err(err) => {
          locked.global_shortcut_active = false;
          locked.global_shortcut_error = Some(err);
        }
      }
      drop(locked);

      if !initial_quick_ask_shortcut.trim().is_empty() {
        let _ = Self::apply_quick_ask_shortcut_on(app, &initial_quick_ask_shortcut).await;
      }
      if initial_floating_ball {
        let _ = Self::sync_floating_ball_window(app, true);
      }

      if let Some((sub_pools, sub_relay, sub_accounts)) = subset_opt {
        if let Err(err) =
          crate::singbox_sidecar::sync_runtime(app, &sub_pools, &sub_relay, &sub_accounts).await
        {
          let mut locked = self.inner.lock().await;
          locked.notice = Some(err);
        } else {
          let locked = self.inner.lock().await;
          for pool in &sub_pools {
            Self::sync_bound_pool_routes(&locked.store, &pool.id);
          }
        }
      }

      let mgr_sb = Arc::clone(self);
      let app_sb = app.clone();
      tauri::async_runtime::spawn(async move {
        if let Err(err) = mgr_sb.sync_singbox_runtime(&app_sb).await {
          let snap = {
            let mut locked = mgr_sb.inner.lock().await;
            if locked.notice.is_none() {
              locked.notice = Some(err);
            }
            Self::snapshot_from_locked(&locked)
          };
          mgr_sb.emit_snapshot(&app_sb, &snap);
        }
        mgr_sb.singbox_ready.store(true, Ordering::Release);
        mgr_sb.singbox_ready_notify.notify_waiters();
      });

      #[cfg(any(target_os = "macos", windows))]
      {
        let mgr_cue = Arc::clone(self);
        let app_cue = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr_cue.ensure_cue_listener(&app_cue).await;
        });
      }
      {
        let im_cfgs = {
          let locked = self.inner.lock().await;
          locked.store.settings.im_channels.clone()
        };
        if im_cfgs.iter().any(|c| c.enabled) {
          self
            .im_channels
            .sync_channels(Arc::clone(self), app.clone(), im_cfgs);
        }
      }
      self.start_webview_reply_notify_watcher(app.clone());
      {
        let mgr_plugin = Arc::clone(self);
        let app_plugin = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
        });
      }
    }

    #[cfg(mobile)]
    {
      self.singbox_ready.store(true, Ordering::Release);
      self.singbox_ready_notify.notify_waiters();
      let mgr = Arc::clone(self);
      let app_clone = app.clone();
      let channel = tauri::ipc::Channel::new(move |body| {
        if let tauri::ipc::InvokeResponseBody::Json(raw_json) = body {
          if let Ok(evt) =
            serde_json::from_str::<crate::platform::mobile::MobileSessionEvent>(&raw_json)
          {
            let mgr_inner = Arc::clone(&mgr);
            let app_inner = app_clone.clone();
            tauri::async_runtime::spawn(async move {
              mgr_inner.handle_mobile_event(&app_inner, evt).await;
            });
          }
        }
        Ok(())
      });
      let _ = crate::platform::mobile::subscribe_events(app, channel).await;
    }

    self.start_webview_auto_approve_watcher(app.clone());
    {
      let manager = Arc::downgrade(self);
      let app = app.clone();
      tauri::async_runtime::spawn(async move {
        loop {
          crate::proxy_bridge::automatic::ROUTE_CHANGED.notified().await;
          tokio::time::sleep(std::time::Duration::from_millis(150)).await;
          let Some(manager) = manager.upgrade() else { break };
          let snap = manager.get_snapshot().await;
          manager.emit_snapshot(&app, &snap);
        }
      });
    }
    {
      let mgr_cleanup = Arc::clone(self);
      let app_cleanup = app.clone();
      tauri::async_runtime::spawn(async move {
        mgr_cleanup.retry_pending_cleanups(&app_cleanup).await;
      });
    }
    {
      let webdav_cfg = {
        let locked = self.inner.lock().await;
        locked.store.settings.webdav.clone()
      };
      self
        .self_hosted_rt
        .sync_with_config(Arc::clone(self), app.clone(), webdav_cfg);
      if candidate.is_none() {
        self.emit_current_snapshot(app).await;
      }
    }

    let mgr_sh_dirty = Arc::clone(self);
    let app_sh_dirty = app.clone();
    tauri::async_runtime::spawn(async move {
      loop {
        mgr_sh_dirty.cloud_push_notify.notified().await;
        let cur_ver = mgr_sh_dirty.store_mutation_version.load(Ordering::SeqCst);
        let pushed_ver = mgr_sh_dirty
          .last_pushed_mutation_version
          .load(Ordering::SeqCst);
        if cur_ver == 0 || cur_ver == pushed_ver {
          continue;
        }
        let sh_ready = {
          let locked = mgr_sh_dirty.inner.lock().await;
          let w = &locked.store.settings.webdav;
          locked.conflicts.is_empty()
            && w.provider == CloudSyncProvider::SelfHosted
            && w.auto_sync_enabled
            && w.sync_realtime_enabled
            && !w.url.trim().is_empty()
            && !w.auth_token.trim().is_empty()
            && w.sync_passphrase.trim().chars().count() >= 4
        };
        if !sh_ready {
          continue;
        }
        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
        mgr_sh_dirty.run_cloud_auto_push(&app_sh_dirty, true).await;
      }
    });

    let mgr_startup_muse = Arc::clone(self);
    let app_startup_muse = app.clone();
    tauri::async_runtime::spawn(async move {
      tokio::time::sleep(tokio::time::Duration::from_millis(120)).await;
      let needs_singbox = {
        let locked = mgr_startup_muse.inner.lock().await;
        locked.store.accounts.iter().any(|a| {
          a.provider_id.is_muse()
            && a.auth_state == AuthState::Authenticated
            && a.keep_ready
            && (a.proxy_pool_id.is_some() || a.proxy_via_relay)
        })
      };
      if needs_singbox && !mgr_startup_muse.singbox_ready.load(Ordering::Acquire) {
        let _ = tokio::time::timeout(
          tokio::time::Duration::from_millis(4500),
          mgr_startup_muse.singbox_ready_notify.notified(),
        )
        .await;
      }
      let _ = mgr_startup_muse
        .run_muse_vm_keep_alive_tick_with_scope(
          &app_startup_muse,
          keep_alive::KeepAliveScope::KeepReadyOnly,
          true,
          true,
        )
        .await;
      if mgr_startup_muse.persistent_keep_alive_enabled() {
        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
        let _ = mgr_startup_muse
          .run_muse_vm_keep_alive_tick_with_scope(
            &app_startup_muse,
            keep_alive::KeepAliveScope::AllAuthenticated,
            false,
            false,
          )
          .await;
      }
    });

    let mgr_periodic = Arc::clone(self);
    let app_periodic = app.clone();
    tauri::async_runtime::spawn(async move {
      tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
      mgr_periodic
        .run_cloud_auto_pull(&app_periodic, true)
        .await;
      let lw_keys: Vec<AccountKey> = {
        let locked = mgr_periodic.inner.lock().await;
        locked
          .store
          .accounts
          .iter()
          .filter(|a| {
            a.auth_state == AuthState::Authenticated
              && (a.provider_id.is_cue()
                || ((a.provider_id.is_xiaodou() || a.provider_id.is_dot()) && a.lightweight_chat))
          })
          .map(|a| AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          })
          .collect()
      };
      {
        use futures_util::StreamExt as _;
        futures_util::stream::iter(lw_keys)
          .for_each_concurrent(4, |key| {
            let mgr_ref = &mgr_periodic;
            let app_ref = &app_periodic;
            async move {
              if key.provider_id.is_cue() {
                let _ = mgr_ref.refresh_cue_account_status(app_ref, &key.uuid).await;
              } else {
                let _ = mgr_ref
                  .refresh_lightweight_account_status(app_ref, key, false)
                  .await;
              }
            }
          })
          .await;
      }

      let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(60));
      interval.tick().await;
      let mut last_tick_wall_ms = now_ms();
      #[cfg(desktop)]
      let mut bg_backoff_tick: u8 = 0;
      loop {
        interval.tick().await;
        let now = now_ms();
        let woke_from_sleep = now.saturating_sub(last_tick_wall_ms) > 120_000;
        last_tick_wall_ms = now;
        if woke_from_sleep {
          let wake_snap = {
            let mut locked = mgr_periodic.inner.lock().await;
            let mut any_changed = false;
            for st in locked.muse_vm_keep_alive_state.values_mut() {
              if st.channel_ready || st.channel_last_verified_ms > 0 {
                st.channel_ready = false;
                st.channel_last_verified_ms = 0;
                any_changed = true;
              }
            }
            any_changed.then(|| Self::snapshot_from_locked(&locked))
          };
          if let Some(snap) = wake_snap {
            mgr_periodic.emit_snapshot(&app_periodic, &snap);
          }
          #[cfg(desktop)]
          {
            let mgr_plugin = Arc::clone(&mgr_periodic);
            let app_plugin = app_periodic.clone();
            tauri::async_runtime::spawn(async move {
              mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
            });
          }
        }
        #[cfg(desktop)]
        let skip_heavy_bg = if !woke_from_sleep && main_window_out_of_sight() {
          bg_backoff_tick = (bg_backoff_tick + 1) % 3;
          bg_backoff_tick != 0
        } else {
          bg_backoff_tick = 0;
          false
        };
        #[cfg(not(desktop))]
        let skip_heavy_bg = false;
        if skip_heavy_bg {
          mgr_periodic
            .run_due_scheduled_tasks_tick(&app_periodic)
            .await;
          continue;
        }
        let interval_mins = {
          let locked = mgr_periodic.inner.lock().await;
          locked.store.settings.silent_sync_interval_mins
        };
        if interval_mins > 0 {
          mgr_periodic.trigger_silent_sync(&app_periodic, false).await;
        }
        let scope = if mgr_periodic.persistent_keep_alive_enabled() {
          keep_alive::KeepAliveScope::AllAuthenticated
        } else {
          keep_alive::KeepAliveScope::KeepReadyOnly
        };
        let _ = mgr_periodic
          .run_background_keep_alive_tick_with_scope(&app_periodic, scope.clone(), woke_from_sleep)
          .await;
        let _ = mgr_periodic
          .run_muse_vm_keep_alive_tick_with_scope(&app_periodic, scope, woke_from_sleep, woke_from_sleep)
          .await;
        mgr_periodic
          .run_cloud_auto_push(&app_periodic, false)
          .await;
        mgr_periodic
          .run_due_scheduled_tasks_tick(&app_periodic)
          .await;
        mgr_periodic.retry_pending_cleanups(&app_periodic).await;
      }
    });

    #[cfg(desktop)]
    {
      let mgr_reclaim = Arc::clone(self);
      let app_reclaim = app.clone();
      tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(120));
        interval.tick().await;
        let mut bg_reclaim_tick: u8 = 0;
        loop {
          interval.tick().await;
          if main_window_out_of_sight() {
            bg_reclaim_tick = (bg_reclaim_tick + 1) % 3;
            if bg_reclaim_tick != 0 {
              continue;
            }
          } else {
            bg_reclaim_tick = 0;
          }
          mgr_reclaim.reclaim_idle_desktop_webviews(&app_reclaim).await;
          mgr_reclaim.sweep_orphan_account_webviews(&app_reclaim).await;
          mgr_reclaim
            .discard_idle_builtin_tabs(&app_reclaim, Some(BUILTIN_TAB_IDLE_DISCARD_MS))
            .await;
        }
      });

      // 前台每 5 秒、隐藏/最小化时退避至 15 秒读一次系统内存压力（一次 sysctl，开销极低）。
      // 紧张时收紧保温池并回收；恢复正常时补齐因内存紧张而暂缓的「保持就绪」账号。
      let mgr_pressure = Arc::clone(self);
      let app_pressure = app.clone();
      tauri::async_runtime::spawn(async move {
        loop {
          let delay_secs = if main_window_out_of_sight() { 15 } else { 5 };
          tokio::time::sleep(tokio::time::Duration::from_secs(delay_secs)).await;
          let level = crate::memory_pressure::read_system();
          let changed = crate::memory_pressure::update(level);
          if changed {
            crate::applog!("[memory] system pressure -> {}", level.label());
          }
          if level == crate::memory_pressure::MemoryPressure::Normal {
            if changed {
              mgr_pressure.schedule_retry_waiting_keep_ready_accounts(&app_pressure);
            }
          } else {
            mgr_pressure.reclaim_for_memory_pressure(&app_pressure).await;
            mgr_pressure.discard_idle_builtin_tabs(&app_pressure, None).await;
          }
          if let Some(out_of_sight) = platform::is_main_window_out_of_sight(&app_pressure).await {
            if set_main_window_out_of_sight(out_of_sight) {
              crate::applog!(
                "[render] main window {}",
                if out_of_sight { "out of sight: suspending idle pages" } else { "back in sight: resuming" }
              );
              mgr_pressure.recompute_desktop_bounds(&app_pressure).await;
            }
          }
        }
      });
    }

    let had_startup_candidate = candidate.is_some();
    if let Some(key) = candidate {
      // A click during initialization takes precedence over restoring the last page.
      if let Some(seq) = self.reserve_startup_switch() {
        let _ = self.switch_account_at_seq(app, key, true, seq).await;
      }
    }
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);

    let mgr_prewarm = Arc::clone(self);
    let app_prewarm = app.clone();
    tauri::async_runtime::spawn(async move {
      #[cfg(desktop)]
      {
        let initial_delay_ms = if cfg!(windows) {
          if had_startup_candidate { 350 } else { 150 }
        } else if had_startup_candidate {
          180
        } else {
          100
        };
        tokio::time::sleep(std::time::Duration::from_millis(initial_delay_ms)).await;

        // Prioritize all eligible cold keep_ready desktop accounts with concurrency bounds
        // and wait briefly for foreground initial commit or proxy readiness instead of
        // skipping rounds blindly.
        for _ in 0..24 {
          let (has_cold_kr, kr_needs_singbox, fg_loading, in_flight, at_cap) = {
            let locked = mgr_prewarm.inner.lock().await;
            let max_warm = Self::runtime_warm_pool_cap(&locked.store.settings);
            let at_cap = locked.warm_pool.len() >= max_warm;
            let in_flight = locked.warm_pool.values().filter(|e| !e.paint_ready).count();
            let fg_loading = locked.active_slot.as_ref().is_some_and(|s| !s.committed);
            let mut has_kr = false;
            let mut needs_sb = false;
            for a in &locked.store.accounts {
              if !a.keep_ready
                || a.provider_id.is_cue()
                || a.provider_id.is_xiaodou()
                || a.provider_id.is_dot()
                || a.lightweight_chat
                || !resolve_provider(&a.provider_id).is_some_and(|s| s.info.enabled)
              {
                continue;
              }
              let k = AccountKey {
                provider_id: a.provider_id.clone(),
                uuid: a.uuid.clone(),
              };
              if !locked.warm_pool.contains_key(&k)
                && !locked.store.profile_cleanup_pending(&k)
                && !locked.prewarm_failed.contains(&k)
                && !locked.keep_ready_errors.contains_key(&k)
                && !locked.keep_ready_waiting_reasons.contains_key(&k)
              {
                has_kr = true;
                if a.proxy_pool_id.is_some() || a.proxy_via_relay {
                  needs_sb = true;
                }
              }
            }
            (has_kr, needs_sb, fg_loading, in_flight, at_cap)
          };
          if !has_cold_kr {
            break;
          }
          if at_cap {
            let snap_opt = {
              let mut locked = mgr_prewarm.inner.lock().await;
              let configured_max = Self::effective_max_warm_views(&locked.store.settings);
              let max_warm = Self::runtime_warm_pool_cap(&locked.store.settings);
              if locked.warm_pool.len() >= max_warm {
                let reason = if max_warm < configured_max {
                  "系统内存紧张，暂缓预热，内存恢复后自动预热".to_string()
                } else {
                  format!("后台窗口数已达上限（{max_warm} 个），等待空位后自动预热")
                };
                let pending_kr_keys: Vec<AccountKey> = locked
                  .store
                  .accounts
                  .iter()
                  .filter(|a| {
                    a.keep_ready
                      && !Self::uses_native_direct_stage(a)
                      && resolve_provider(&a.provider_id).is_some_and(|s| s.info.enabled)
                  })
                  .map(|a| AccountKey {
                    provider_id: a.provider_id.clone(),
                    uuid: a.uuid.clone(),
                  })
                  .filter(|k| {
                    !locked.warm_pool.contains_key(k)
                      && !locked.store.profile_cleanup_pending(k)
                      && !locked.prewarm_failed.contains(k)
                      && !locked.keep_ready_errors.contains_key(k)
                      && !locked.keep_ready_waiting_reasons.contains_key(k)
                  })
                  .collect();
                let mut changed = false;
                for k in pending_kr_keys {
                  locked.keep_ready_waiting_reasons.insert(k, reason.clone());
                  changed = true;
                }
                changed.then(|| Self::snapshot_from_locked(&locked))
              } else {
                None
              }
            };
            if let Some(snap) = snap_opt {
              mgr_prewarm.emit_snapshot(&app_prewarm, &snap);
            }
            break;
          }
          if kr_needs_singbox && !mgr_prewarm.singbox_ready.load(Ordering::Acquire) {
            let _ = tokio::time::timeout(
              std::time::Duration::from_millis(600),
              mgr_prewarm.singbox_ready_notify.notified(),
            )
            .await;
          }
          if fg_loading || in_flight >= MAX_CONCURRENT_PREWARMS {
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
            continue;
          }
          mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
          let pace_ms = if cfg!(windows) { 350 } else { 150 };
          tokio::time::sleep(std::time::Duration::from_millis(pace_ms)).await;
        }

        let extra_rounds = if cfg!(windows) { 2 } else { 3 };
        let round_delay_ms = if cfg!(windows) { 900 } else { 350 };
        for _ in 0..extra_rounds {
          tokio::time::sleep(std::time::Duration::from_millis(round_delay_ms)).await;
          mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
        }
      }
      #[cfg(not(desktop))]
      let _ = (&app_prewarm, had_startup_candidate);

      let media_dir = {
        let locked = mgr_prewarm.inner.lock().await;
        locked.app_data_dir.join("media_cache")
      };
      let _ = tokio::task::spawn_blocking(move || {
        SessionManager::prune_media_cache_dir(&media_dir);
      })
      .await;
    });
  }

  pub(crate) fn classify_pending_login_clear_action(
    account: Option<&AccountRecord>,
    in_warm: bool,
    is_active: bool,
  ) -> PendingLoginClearAction {
    let Some(acc) = account else {
      // Deleted accounts are handled by `pending_cleanup`.
      return PendingLoginClearAction::DropEntry;
    };
    if acc.auth_state == AuthState::Authenticated {
      // Re-authenticated / re-imported after clear; preserve fresh credentials and cancel cleanup.
      return PendingLoginClearAction::DropEntry;
    }
    if in_warm || is_active {
      return PendingLoginClearAction::Defer;
    }
    PendingLoginClearAction::ClearProfile
  }

  async fn retry_pending_cleanups(&self, app: &AppHandle) {
    let keys = {
      let locked = self.inner.lock().await;
      locked.store.pending_cleanup.clone()
    };

    for key in keys {
      let _profile_guard = self.profile_mutation_lock.lock().await;
      let ownership_status = {
        let mut locked = self.inner.lock().await;
        if !locked.store.pending_cleanup.contains(&key) {
          continue;
        }
        #[cfg(desktop)]
        let in_warm = locked.warm_pool.keys().any(|k| k.uuid == key.uuid);
        #[cfg(not(desktop))]
        let in_warm = false;
        let owned_by_live = locked.store.accounts.iter().any(|a| a.uuid == key.uuid)
          || in_warm
          || locked
            .active_slot
            .as_ref()
            .is_some_and(|s| s.account_key.uuid == key.uuid);
        if owned_by_live {
          locked.store.pending_cleanup.retain(|k| k != &key);
          self.schedule_debounced_store_save();
          false
        } else {
          true
        }
      };
      if !ownership_status {
        continue;
      }
      let deleted = self.delete_profile_for_key(app, &key.uuid).await;
      if deleted.is_ok() {
        let mut locked = self.inner.lock().await;
        let still_safe = !locked.store.accounts.iter().any(|a| a.uuid == key.uuid);
        if still_safe {
          locked.store.pending_cleanup.retain(|k| k != &key);
          self.schedule_debounced_store_save();
        }
      }
    }

    let login_clear_keys = {
      let locked = self.inner.lock().await;
      locked.store.pending_login_clear.clone()
    };
    for key in login_clear_keys {
      let _profile_guard = self.profile_mutation_lock.lock().await;
      let action = {
        let mut locked = self.inner.lock().await;
        if !locked.store.pending_login_clear.contains(&key) {
          continue;
        }
        #[cfg(desktop)]
        let in_warm = locked.warm_pool.contains_key(&key);
        #[cfg(not(desktop))]
        let in_warm = false;
        let is_active = locked
          .active_slot
          .as_ref()
          .is_some_and(|s| s.account_key == key);
        let account = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid);
        let decision = Self::classify_pending_login_clear_action(account, in_warm, is_active);
        if decision == PendingLoginClearAction::DropEntry {
          locked.store.pending_login_clear.retain(|k| k != &key);
          self.schedule_debounced_store_save();
        }
        decision
      };
      if action != PendingLoginClearAction::ClearProfile {
        continue;
      }
      if self.delete_profile_for_key(app, &key.uuid).await.is_ok() {
        let save_rev = {
          let mut locked = self.inner.lock().await;
          locked.store.pending_login_clear.retain(|k| k != &key);
          self.bump_store_disk_revision()
        };
        let _ = self.persist_store_serialized(save_rev).await;
      }
    }
  }

  async fn delete_profile_for_key(&self, app: &AppHandle, uuid_str: &str) -> Result<(), String> {
    #[cfg(desktop)]
    {
      self.close_muse_network_windows_for_account(
        app,
        &AccountKey {
          provider_id: ProviderId::muse(),
          uuid: uuid_str.to_string(),
        },
      );
      let app_data_dir = {
        let locked = self.inner.lock().await;
        locked.app_data_dir.clone()
      };
      platform::delete_desktop_profile(app, &app_data_dir, uuid_str).await
    }
    #[cfg(mobile)]
    {
      crate::platform::mobile::delete_profile(app, uuid_str).await
    }
    #[cfg(all(not(desktop), not(mobile)))]
    {
      let _ = (app, uuid_str);
      Ok(())
    }
  }

  /// 账号网页（`account-<序号>`）一律先登记进保温池再创建。活着却不在保温池里的就是孤儿：
  /// 没有任何流程会再关它，页面和它独占的网页进程会一直占着几百 MB 内存。
  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(crate) fn find_orphan_account_webviews<'a>(
    live_labels: impl IntoIterator<Item = &'a str>,
    pool_labels: &HashSet<&str>,
  ) -> Vec<String> {
    live_labels
      .into_iter()
      .filter(|label| {
        label
          .strip_prefix("account-")
          .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
      })
      .filter(|label| !pool_labels.contains(label))
      .map(str::to_string)
      .collect()
  }

  /// 每两分钟核对一次：关掉孤儿账号网页，并在网页数量变化时记一行日志，方便对照网页进程数。
  #[cfg(desktop)]
  pub(super) async fn sweep_orphan_account_webviews(&self, app: &AppHandle) {
    let live = app.webviews();
    let (orphans, pool_len, summary) = {
      let locked = self.inner.lock().await;
      let pool_labels: HashSet<&str> = locked.warm_pool.values().map(|e| e.webview_label.as_str()).collect();
      let orphans = Self::find_orphan_account_webviews(live.keys().map(String::as_str), &pool_labels);
      let count = |prefix: &str| live.keys().filter(|l| l.starts_with(prefix)).count();
      let summary = format!(
        "live={} account={} builtin_tabs={} warm_pool={} builtin_entries={}",
        live.len(),
        count("account-"),
        count("builtin_browser_tab_"),
        locked.warm_pool.len(),
        locked.builtin_browser_tabs.len()
      );
      (orphans, locked.warm_pool.len(), summary)
    };
    for label in &orphans {
      crate::applog!("[webview-audit] closing orphan account webview {label} (warm_pool={pool_len})");
      if let Some(wv) = live.get(label) {
        platform::close_webview_and_reap_process(app, wv.clone());
      }
    }
    static LAST_SUMMARY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let mut last = LAST_SUMMARY.lock().unwrap_or_else(|e| e.into_inner());
    if *last != summary {
      crate::applog!("[webview-audit] {summary}");
      *last = summary;
    }
  }

  #[cfg(desktop)]
  fn close_warm_entry(app: &AppHandle, entry: WarmDesktopEntry) {
    crate::applog!(
      "[webview] close {} ({}:{})",
      entry.webview_label,
      entry.account_key.provider_id.as_str(),
      entry.account_key.uuid.get(..8).unwrap_or(&entry.account_key.uuid)
    );
    entry.alive_flag.store(false, Ordering::SeqCst);
    entry.probe_notify.notify_one();
    if let Some(popup_label) = entry.popup_label {
      if let Some(popup_win) = app.get_webview_window(&popup_label) {
        let _ = popup_win.close();
      }
    }
    if let Some(wv) = app.get_webview(&entry.webview_label) {
      platform::close_webview_and_reap_process(app, wv);
    }
  }

  #[cfg(desktop)]
  fn group_needs_auth_members(locked: &InnerState) -> HashSet<AccountKey> {
    locked
      .active_group_id
      .as_ref()
      .and_then(|gid| locked.store.group_chats.iter().find(|g| &g.id == gid))
      .map(|g| {
        g.messages
          .iter()
          .filter(|m| m.status == GroupReplyStatus::NeedsAuth)
          .filter_map(|m| m.sender.clone())
          .collect()
      })
      .unwrap_or_default()
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  fn normalized_proxy_group(store: &AccountsStoreFile, account: &AccountRecord) -> (ProviderId, String) {
    let normalize_static_url = |raw: &str| -> String {
      let trimmed = raw.trim();
      if trimmed.is_empty() {
        return String::new();
      }
      let resolved = platform::resolve_proxy_url_template_with_session(
        trimmed,
        account.provider_id.as_str(),
        &account.uuid,
        Some(&account.alias),
        account.proxy_session_nonce.as_deref(),
        false,
      );
      if let Ok(Some(parsed)) = platform::parse_account_proxy(&resolved) {
        return platform::format_account_proxy(&parsed).to_ascii_lowercase();
      }
      resolved.to_ascii_lowercase()
    };

    if let Some(pool_id) = account.proxy_pool_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      if let Some(pool) = store.proxy_pools.iter().find(|p| p.id == pool_id) {
        let has_template = pool
          .proxies
          .iter()
          .any(|p| platform::proxy_url_has_account_template(p));
        if pool.dynamic_rotating || has_template {
          return (account.provider_id.clone(), format!("dynamic:{}", account.uuid));
        }

        let mut static_entries: Vec<(String, Option<String>)> = Vec::new();
        for raw in &pool.proxies {
          let resolved_url = if platform::proxy_url_has_rand_template(raw) {
            None
          } else {
            Some(normalize_static_url(raw))
          };
          static_entries.push((format!("manual:{raw}"), resolved_url));
        }
        let sb_nodes = crate::singbox_sidecar::get_pool_local_nodes(&pool.id);
        if !sb_nodes.is_empty() {
          for n in sb_nodes {
            static_entries.push((n.node_id, None));
          }
        } else {
          for n in pool.subscription_nodes.iter().filter(|n| crate::singbox_sidecar::is_runnable_node(n)) {
            static_entries.push((n.id.clone(), None));
          }
        }

        let clean_pref = account
          .proxy_pool_node_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty());

        let chosen = if let Some(pref) = clean_pref {
          static_entries
            .iter()
            .find(|(id, _)| id == pref)
            .cloned()
            .unwrap_or_else(|| {
              let manual_norm = pref.strip_prefix("manual:").map(&normalize_static_url);
              (pref.to_string(), manual_norm)
            })
        } else if !static_entries.is_empty() {
          let idx = crate::proxy_bridge::hash_pool_node_index(&account.uuid, static_entries.len());
          static_entries[idx].clone()
        } else {
          return (account.provider_id.clone(), format!("pool:{pool_id}:empty"));
        };

        if let Some(norm_url) = chosen.1 {
          return (account.provider_id.clone(), norm_url);
        }
        return (account.provider_id.clone(), format!("pool:{pool_id}:node:{}", chosen.0));
      }
    }
    let raw_proxy = account
      .proxy_url
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .unwrap_or("");
    if raw_proxy.is_empty() {
      return (account.provider_id.clone(), String::new());
    }
    if platform::proxy_url_has_rand_template(raw_proxy) {
      return (account.provider_id.clone(), format!("dynamic:{}", account.uuid));
    }
    (account.provider_id.clone(), normalize_static_url(raw_proxy))
  }

  #[cfg(desktop)]
  fn proxy_group_for_key(locked: &InnerState, key: &AccountKey) -> (ProviderId, String) {
    locked
      .store
      .accounts
      .iter()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      .map(|a| Self::normalized_proxy_group(&locked.store, a))
      .unwrap_or_else(|| (key.provider_id.clone(), String::new()))
  }

  #[cfg(desktop)]
  fn has_warm_proxy_conflict(locked: &InnerState, key: &AccountKey) -> bool {
    let target_group = Self::proxy_group_for_key(locked, key);
    if let Some(slot) = &locked.active_slot {
      if slot.account_key != *key && Self::proxy_group_for_key(locked, &slot.account_key) == target_group {
        return true;
      }
    }
    locked
      .warm_pool
      .keys()
      .any(|k| *k != *key && Self::proxy_group_for_key(locked, k) == target_group)
  }

  #[cfg(desktop)]
  fn is_account_keep_ready_locked(locked: &InnerState, key: &AccountKey) -> bool {
    locked
      .store
      .accounts
      .iter()
      .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.keep_ready)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(crate) fn validate_keep_ready_for_candidate_store(
    store: &AccountsStoreFile,
    candidate: &AccountRecord,
  ) -> Result<(), String> {
    if !candidate.keep_ready {
      return Ok(());
    }
    if candidate.provider_id.is_muse() {
      let other_muse_keep_ready = store
        .accounts
        .iter()
        .filter(|a| {
          !(a.provider_id == candidate.provider_id && a.uuid == candidate.uuid)
            && a.provider_id.is_muse()
            && a.keep_ready
        })
        .count();
      if other_muse_keep_ready >= crate::protocol_muse::MUSE_CONN_POOL_MAX {
        return Err(format!(
          "Muse 常驻连接已达连接池上限（{} 个），请先取消其他 Muse 账号的「保持就绪」",
          crate::protocol_muse::MUSE_CONN_POOL_MAX
        ));
      }
    }
    if !Self::uses_native_direct_stage(candidate) {
      let max_warm = Self::effective_max_warm_views(&store.settings);
      let other_keep_ready_webviews = store
        .accounts
        .iter()
        .filter(|a| {
          !(a.provider_id == candidate.provider_id && a.uuid == candidate.uuid)
            && a.keep_ready
            && !Self::uses_native_direct_stage(a)
        })
        .count();
      if other_keep_ready_webviews >= max_warm {
        return Err(format!(
          "已开启「保持就绪」的网页账号已达窗口上限（{max_warm} 个），请先取消其他账号或在设置中调高窗口上限"
        ));
      }
    }
    if store.settings.isolate_same_proxy_keep_alive {
      let target_group = Self::normalized_proxy_group(store, candidate);
      if let Some(conflict) = store.accounts.iter().find(|a| {
        !(a.provider_id == candidate.provider_id && a.uuid == candidate.uuid)
          && a.keep_ready
          && Self::normalized_proxy_group(store, a) == target_group
      }) {
        return Err(format!(
          "已开启「同代理隔离」，账号「{}」与当前账号使用相同代理出口，不能同时设为「保持就绪」",
          conflict.alias
        ));
      }
    }
    Ok(())
  }

  #[cfg(desktop)]
  fn validate_keep_ready_for_candidate_locked(
    locked: &InnerState,
    candidate: &AccountRecord,
  ) -> Result<(), String> {
    Self::validate_keep_ready_for_candidate_store(&locked.store, candidate)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(crate) fn validate_all_keep_ready_accounts(store: &AccountsStoreFile) -> Result<(), String> {
    for acc in store.accounts.iter().filter(|a| a.keep_ready) {
      Self::validate_keep_ready_for_candidate_store(store, acc)?;
    }
    Ok(())
  }

  #[cfg(desktop)]
  fn keep_ready_settings_conflict_notice(locked: &InnerState) -> Option<String> {
    let keep_ready_webviews: Vec<&AccountRecord> = locked
      .store
      .accounts
      .iter()
      .filter(|a| a.keep_ready && !Self::uses_native_direct_stage(a))
      .collect();
    let max_warm = Self::effective_max_warm_views(&locked.store.settings);
    if keep_ready_webviews.len() > max_warm {
      return Some(format!(
        "当前有 {} 个网页账号开启了「保持就绪」，超过窗口上限（{max_warm} 个），超出账号在打开更多页面时仍可能被临时回收",
        keep_ready_webviews.len()
      ));
    }
    if locked.store.settings.isolate_same_proxy_keep_alive {
      let mut seen = HashSet::new();
      for acc in locked.store.accounts.iter().filter(|a| a.keep_ready) {
        let group = Self::normalized_proxy_group(&locked.store, acc);
        if !seen.insert(group) {
          return Some(format!(
            "已开启「同代理隔离」，「保持就绪」账号「{}」与其他常驻账号存在同代理冲突，建议为常驻账号分配独立代理",
            acc.alias
          ));
        }
      }
    }
    None
  }

  #[cfg(desktop)]
  pub(super) fn schedule_retry_waiting_keep_ready_accounts(self: &Arc<Self>, app: &AppHandle) {
    let mgr = Arc::clone(self);
    let app_h = app.clone();
    tauri::async_runtime::spawn(async move {
      let waiting_accounts: Vec<AccountRecord> = {
        let locked = mgr.inner.lock().await;
        let max_warm = Self::runtime_warm_pool_cap(&locked.store.settings);
        if locked.warm_pool.len() >= max_warm {
          return;
        }
        locked
          .store
          .accounts
          .iter()
          .filter(|a| {
            a.keep_ready
              && a.auth_state == AuthState::Authenticated
              && !Self::uses_native_direct_stage(a)
              && resolve_provider(&a.provider_id).is_some_and(|s| s.info.enabled)
              && {
                let k = AccountKey {
                  provider_id: a.provider_id.clone(),
                  uuid: a.uuid.clone(),
                };
                !locked.warm_pool.contains_key(&k)
                  && locked.keep_ready_waiting_reasons.contains_key(&k)
                  && !locked.keep_ready_errors.contains_key(&k)
              }
          })
          .cloned()
          .collect()
      };
      for acc in waiting_accounts {
        let _ = mgr
          .prewarm_desktop_account_with_mode(&app_h, acc, PrewarmMode::KeepReady)
          .await;
      }
    });
  }

  #[cfg(desktop)]
  fn has_active_work(locked: &InnerState, key: &AccountKey) -> bool {
    let now = now_ms();
    locked.in_flight_group_members.get(key).copied().unwrap_or(0) > 0
      || locked.group_member_locks.get(key).is_some_and(|lock| lock.try_lock().is_err())
      || locked.in_flight_protocol_muse.get(key).copied().unwrap_or(0) > 0
      || locked.warm_pool.get(key).is_some_and(|entry| entry.reply_pending_until_ms > now)
      || (key.provider_id.is_muse() && locked.muse_plugin_state.account_running(&key.uuid, now))
  }

  #[cfg(desktop)]
  fn evict_same_proxy_group_warm_entries(
    app: &AppHandle,
    locked: &mut InnerState,
    keep_key: &AccountKey,
  ) {
    let target_group = Self::proxy_group_for_key(locked, keep_key);
    let needs_auth_members = Self::group_needs_auth_members(locked);
    let victims: Vec<AccountKey> = locked
      .warm_pool
      .keys()
      .filter(|k| {
        *k != keep_key
          && Self::proxy_group_for_key(locked, k) == target_group
          && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
          && !Self::has_active_work(locked, k)
          && !needs_auth_members.contains(*k)
          && !Self::is_account_keep_ready_locked(locked, k)
      })
      .cloned()
      .collect();
    for victim in victims {
      if let Some(entry) = locked.warm_pool.remove(&victim) {
        Self::close_warm_entry(app, entry);
      }
    }
  }

  #[cfg(desktop)]
  fn evict_warm_pool_if_needed(
    app: &AppHandle,
    locked: &mut InnerState,
    protect: Option<&AccountKey>,
    max_len: usize,
  ) {
    let needs_auth_members = Self::group_needs_auth_members(locked);

    while locked.warm_pool.len() > max_len {
      let victim_key = locked
        .warm_pool
        .iter()
        .filter(|(k, _)| {
          Some(*k) != protect
            && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
            && !Self::has_active_work(locked, k)
            && !needs_auth_members.contains(*k)
            && !Self::is_account_keep_ready_locked(locked, k)
        })
        .min_by_key(|(_, entry)| (entry.last_used_ms, entry.view_instance_id))
        .map(|(k, _)| k.clone());
      let Some(victim) = victim_key else {
        break;
      };
      if let Some(entry) = locked.warm_pool.remove(&victim) {
        Self::close_warm_entry(app, entry);
        locked.reclaimed_at.insert(victim, now_ms());
      }
    }
  }

  /// 冷却期内被回收过的账号，预测预热先不碰；用户点进去或设了保持就绪不受影响。
  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(crate) fn recently_reclaimed(reclaimed_at: &HashMap<AccountKey, u64>, key: &AccountKey, now: u64) -> bool {
    reclaimed_at
      .get(key)
      .is_some_and(|&at| now.saturating_sub(at) < RECLAIM_PREWARM_COOLDOWN_MS)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  fn effective_max_warm_views(settings: &AppSettings) -> usize {
    normalize_max_warm_desktop_views(settings.max_warm_desktop_views) as usize
  }

  /// 保温池此刻允许的数量：平时等于设置的上限，系统内存紧张时收紧。
  /// 只用于预热和回收；校验「保持就绪」设置时仍用 `effective_max_warm_views`。
  #[cfg(desktop)]
  fn runtime_warm_pool_cap(settings: &AppSettings) -> usize {
    crate::memory_pressure::warm_pool_cap(
      Self::effective_max_warm_views(settings),
      crate::memory_pressure::current(),
    )
  }

  /// 系统内存紧张时，按最近使用时间回收后台账号网页，直到降到收紧后的上限。
  /// 当前账号、群聊进行中的成员、需要登录和「保持就绪」的账号不回收。
  #[cfg(desktop)]
  async fn reclaim_for_memory_pressure(&self, app: &AppHandle) {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let cap = Self::runtime_warm_pool_cap(&locked.store.settings);
      let before = locked.warm_pool.len();
      if before <= cap {
        return;
      }
      Self::evict_warm_pool_if_needed(app, &mut locked, None, cap);
      let after = locked.warm_pool.len();
      if after == before {
        return;
      }
      crate::applog!(
        "[memory] pressure {}: reclaimed {} background account webviews ({} -> {})",
        crate::memory_pressure::current().label(),
        before - after,
        before,
        after
      );
      Some(Self::snapshot_from_locked(&locked))
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub async fn get_desktop_memory_summary(&self) -> DesktopMemorySummary {
    #[cfg(desktop)]
    {
      let locked = self.inner.lock().await;
      let needs_auth_members = Self::group_needs_auth_members(&locked);
      let warm_view_count = locked.warm_pool.len();
      let keep_ready_count = locked
        .warm_pool
        .keys()
        .filter(|k| Self::is_account_keep_ready_locked(&locked, k))
        .count();
      let idle_releasable_count = locked
        .warm_pool
        .iter()
        .filter(|(k, entry)| {
          entry.paint_ready
            && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
            && !Self::has_active_work(&locked, k)
            && !needs_auth_members.contains(*k)
            && !Self::is_account_keep_ready_locked(&locked, k)
        })
        .count();
      DesktopMemorySummary {
        warm_view_count,
        idle_releasable_count,
        keep_ready_count,
        active_sidecar_listeners: crate::singbox_sidecar::active_listener_count(),
        released_count: 0,
      }
    }
    #[cfg(not(desktop))]
    {
      DesktopMemorySummary::default()
    }
  }

  pub async fn release_idle_desktop_webviews(&self, app: &AppHandle) -> DesktopMemorySummary {
    #[cfg(desktop)]
    {
      let (summary, snap_opt) = {
        let mut locked = self.inner.lock().await;
        let needs_auth_members = Self::group_needs_auth_members(&locked);
        let victims: Vec<AccountKey> = locked
          .warm_pool
          .iter()
          .filter(|(k, entry)| {
            entry.paint_ready
              && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
              && !Self::has_active_work(&locked, k)
              && !needs_auth_members.contains(*k)
              && !Self::is_account_keep_ready_locked(&locked, k)
          })
          .map(|(k, _)| k.clone())
          .collect();
        let mut released_count = 0usize;
        for victim in victims {
          if let Some(entry) = locked.warm_pool.remove(&victim) {
            Self::close_warm_entry(app, entry);
            released_count += 1;
          }
        }
        let warm_view_count = locked.warm_pool.len();
        let keep_ready_count = locked
          .warm_pool
          .keys()
          .filter(|k| Self::is_account_keep_ready_locked(&locked, k))
          .count();
        let summary = DesktopMemorySummary {
          warm_view_count,
          idle_releasable_count: 0,
          keep_ready_count,
          active_sidecar_listeners: crate::singbox_sidecar::active_listener_count(),
          released_count,
        };
        let snap_opt = (released_count > 0).then(|| Self::snapshot_from_locked(&locked));
        (summary, snap_opt)
      };
      if let Some(snap) = snap_opt {
        self.emit_snapshot(app, &snap);
      }
      summary
    }
    #[cfg(not(desktop))]
    {
      let _ = app;
      DesktopMemorySummary::default()
    }
  }

  #[cfg(desktop)]
  async fn reclaim_idle_desktop_webviews(&self, app: &AppHandle) {
    let now = now_ms();
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let idle_reclaim_mins = locked.store.settings.idle_reclaim_mins;
      let isolate_same_proxy = locked.store.settings.isolate_same_proxy_keep_alive;
      if locked.warm_pool.is_empty() || (idle_reclaim_mins == 0 && !isolate_same_proxy
        && locked.warm_pool.len() <= Self::runtime_warm_pool_cap(&locked.store.settings)) {
        return;
      }
      // Busy accounts can temporarily exceed the cap. Revisit them when their work ends.
      let before = locked.warm_pool.len();
      let cap = Self::runtime_warm_pool_cap(&locked.store.settings);
      if before > cap {
        Self::evict_warm_pool_if_needed(app, &mut locked, None, cap);
      }
      let needs_auth_members = Self::group_needs_auth_members(&locked);
      let mut closed_any = locked.warm_pool.len() < before;

      if isolate_same_proxy {
        let mut all_entries: Vec<(AccountKey, u64)> = locked
          .warm_pool
          .iter()
          .filter(|(k, entry)| {
            entry.paint_ready
              && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
              && !Self::has_active_work(&locked, k)
              && !needs_auth_members.contains(*k)
              && !Self::is_account_keep_ready_locked(&locked, k)
          })
          .map(|(k, entry)| (k.clone(), entry.last_used_ms))
          .collect();
        all_entries.sort_by_key(|(_, last_used)| *last_used);
        let mut group_counts: HashMap<(ProviderId, String), usize> = HashMap::new();
        for k in locked.warm_pool.keys() {
          *group_counts
            .entry(Self::proxy_group_for_key(&locked, k))
            .or_insert(0) += 1;
        }
        if let Some(slot) = &locked.active_slot {
          if !locked.warm_pool.contains_key(&slot.account_key) {
            *group_counts
              .entry(Self::proxy_group_for_key(&locked, &slot.account_key))
              .or_insert(0) += 1;
          }
        }
        let mut duplicate_victims: Vec<AccountKey> = Vec::new();
        for (victim, _) in &all_entries {
          let group = Self::proxy_group_for_key(&locked, victim);
          if group_counts.get(&group).copied().unwrap_or(0) > 1 {
            duplicate_victims.push(victim.clone());
            if let Some(cnt) = group_counts.get_mut(&group) {
              *cnt = cnt.saturating_sub(1);
            }
          }
        }
        for victim in duplicate_victims {
          if let Some(entry) = locked.warm_pool.remove(&victim) {
            Self::close_warm_entry(app, entry);
            closed_any = true;
          }
        }
      }

      if idle_reclaim_mins > 0 {
        let idle_ms = (idle_reclaim_mins as u64) * 60_000;
        let mut candidates: Vec<(AccountKey, u64, u64)> = locked
          .warm_pool
          .iter()
          .filter(|(k, entry)| {
            entry.paint_ready
              && WarmHistory::idle_expired(entry.last_used_ms, entry.warmed_at_ms, now, idle_ms, false)
              && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
              && !Self::has_active_work(&locked, k)
              && !needs_auth_members.contains(*k)
              && !Self::is_account_keep_ready_locked(&locked, k)
          })
          .map(|(k, entry)| (k.clone(), entry.last_used_ms, entry.warmed_at_ms))
          .collect();
        candidates.sort_by_key(|(_, last_used, _)| *last_used);
        let keep_recent = locked.warm_history.target(4)
          .min(cap)
          .min(locked.warm_pool.len());
        for (victim, last_used, warmed_at) in candidates {
          if locked.warm_pool.len() <= keep_recent
            && !WarmHistory::idle_expired(last_used, warmed_at, now, idle_ms, true)
          {
            continue;
          }
          if let Some(entry) = locked.warm_pool.remove(&victim) {
            Self::close_warm_entry(app, entry);
            locked.reclaimed_at.insert(victim, now);
            closed_any = true;
          }
        }
      }
      locked
        .reclaimed_at
        .retain(|_, at| now.saturating_sub(*at) < RECLAIM_PREWARM_COOLDOWN_MS);

      if closed_any {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  #[cfg(desktop)]
  fn close_active_slot_popups_locked(app: &AppHandle, locked: &mut InnerState) {
    if let Some(old_slot) = &locked.active_slot {
      if let Some(entry) = locked.warm_pool.get_mut(&old_slot.account_key) {
        if let Some(popup_label) = entry.popup_label.take() {
          if let Some(popup_win) = app.get_webview_window(&popup_label) {
            let _ = popup_win.close();
          }
        }
      }
    }
  }

  async fn hide_foreground_slot(&self, app: &AppHandle, next_seq: u64, locked: &mut InnerState) {
    locked.pending_external_auth = None;
    self.active_view_id.store(0, Ordering::SeqCst);
    #[cfg(desktop)]
    Self::close_active_slot_popups_locked(app, locked);
    if let Some(old_slot) = locked.active_slot.take() {
      #[cfg(desktop)]
      {
        let _ = (next_seq, old_slot);
      }
      #[cfg(mobile)]
      {
        let _ = old_slot;
        let _ = crate::platform::mobile::close_active_session(app, next_seq).await;
      }
    }
    #[cfg(desktop)]
    {
      if let Some(main_win) = app.get_window("main") {
        let _ = main_win.set_title(APP_TITLE);
      }
      Self::apply_desktop_layout_locked(app, locked);
    }
  }

  #[cfg(desktop)]
  fn set_right_webview_input_frozen(webview: &tauri::Webview, frozen: bool) {
    #[cfg(windows)]
    {
      let _ = webview.with_webview(move |pwv| unsafe {
        let mut hwnd = windows::Win32::Foundation::HWND::default();
        if pwv.controller().ParentWindow(&mut hwnd).is_ok() && !hwnd.0.is_null() {
          let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(hwnd, !frozen);
        }
      });
    }

    #[cfg(not(windows))]
    if frozen {
      let _ = webview.eval(
        r#"(() => {
          try {
            document.documentElement.inert = true;
            document.activeElement?.blur?.();
            if (!document.getElementById('__mgr_freeze_shield__')) {
              const s = document.createElement('div');
              s.id = '__mgr_freeze_shield__';
              s.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:transparent;cursor:not-allowed;';
              for (const ev of ['mousedown','mouseup','click','keydown','keyup','keypress','focusin','wheel','touchstart']) {
                s.addEventListener(ev, (e) => { e.stopImmediatePropagation(); e.preventDefault(); }, true);
              }
              document.documentElement.appendChild(s);
            }
          } catch (_) {}
        })()"#,
      );
    } else {
      let _ = webview.eval(
        r#"(() => {
          try {
            document.documentElement.inert = false;
            document.getElementById('__mgr_freeze_shield__')?.remove();
          } catch (_) {}
        })()"#,
      );
    }
  }

  #[cfg(desktop)]
  fn apply_warm_entry_bounds_if_changed(
    wv: &tauri::Webview,
    entry: &WarmDesktopEntry,
    rect: (i32, i32, u32, u32),
  ) {
    let mut bounds_guard = entry
      .last_bounds
      .lock()
      .unwrap_or_else(|e| e.into_inner());
    if *bounds_guard == Some(rect) {
      return;
    }
    if wv
      .set_bounds(tauri::Rect {
        position: tauri::PhysicalPosition::new(rect.0, rect.1).into(),
        size: tauri::PhysicalSize::new(rect.2, rect.3).into(),
      })
      .is_ok()
    {
      *bounds_guard = Some(rect);
    }
  }

  #[cfg(desktop)]
  fn set_entry_input_frozen_if_needed(
    wv: &tauri::Webview,
    entry: &WarmDesktopEntry,
    frozen: bool,
  ) {
    let prev = entry.input_frozen.swap(frozen, Ordering::AcqRel);
    if prev != frozen {
      Self::set_right_webview_input_frozen(wv, frozen);
    }
  }

  #[cfg(desktop)]
  fn set_entry_low_memory_if_needed(
    wv: &tauri::Webview,
    entry: &WarmDesktopEntry,
    low: bool,
  ) {
    let prev = entry.memory_low.swap(low, Ordering::AcqRel);
    if prev != low {
      platform::set_desktop_webview_low_memory(wv, low);
    }
  }

  #[cfg(desktop)]
  fn hide_warm_entry_if_needed(wv: &tauri::Webview, entry: &WarmDesktopEntry) {
    if !entry.is_hidden.swap(true, Ordering::AcqRel) {
      let _ = wv.hide();
    }
  }

  #[cfg(all(desktop, not(windows)))]
  fn show_warm_entry_if_needed(wv: &tauri::Webview, entry: &WarmDesktopEntry) {
    if entry.is_hidden.swap(false, Ordering::AcqRel) {
      let _ = wv.show();
    }
  }

  #[cfg(desktop)]
  fn sync_entry_browser_direct_control_if_needed(
    wv: &tauri::Webview,
    entry: &WarmDesktopEntry,
    enabled: bool,
    auto: bool,
  ) {
    let prev = entry.direct_control_active.swap(enabled, Ordering::AcqRel);
    let prev_auto = entry.auto_control_active.swap(auto, Ordering::AcqRel);
    if prev != enabled || (enabled && auto != prev_auto) {
      Self::sync_webview_browser_direct_control(wv, enabled, auto);
    }
  }

  #[cfg(desktop)]
  fn sync_webview_browser_direct_control(wv: &tauri::Webview, enabled: bool, auto: bool) {
    if enabled {
      let js = format!(
        "(() => {{ if (window !== window.top) return; {};\nwindow.__maamBrowserAutoControl = {auto}; window.__maamBrowserDirectControl = true; }})();",
        webview_scripts::WEBVIEW_BROWSER_DIRECT_CONTROL_JS
      );
      let _ = wv.eval(&js);
    } else {
      let _ = wv.eval("if (window.__maamBrowserDirectControl) window.__maamBrowserDirectControl = false;");
    }
  }

  #[cfg(desktop)]
  fn desktop_stage_rect_locked(
    main_win: &tauri::Window,
    locked: &InnerState,
  ) -> Option<(i32, i32, u32, u32, f64)> {
    let phys_size = main_win.inner_size().ok()?;
    let scale = main_win.scale_factor().ok()?;
    if scale <= 0.0 {
      return None;
    }
    let win_w = (phys_size.width as f64) / scale;
    let win_h = (phys_size.height as f64) / scale;
    let zoom_x = locked.desktop_css_zoom_x.clamp(0.5, 3.0);
    let zoom_y = locked.desktop_css_zoom_y.clamp(0.5, 3.0);
    let left_pane_w = (locked.desktop_left_pane_width * zoom_x).clamp(0.0, (win_w - 240.0).max(0.0));
    let top_offset_w = (locked.desktop_top_offset * zoom_y).clamp(0.0, (win_h - 120.0).max(0.0));
    let left_phys = ((left_pane_w * scale).round().max(0.0) as u32).min(phys_size.width);
    let top_phys = ((top_offset_w * scale).round().max(0.0) as u32).min(phys_size.height);
    let drawer_w = DESKTOP_RIGHT_DRAWER_WIDTH * zoom_x;
    let drawer_open = locked.desktop_drawer_open && (win_w - left_pane_w) >= 620.0;
    let drawer_phys = if drawer_open {
      ((drawer_w * scale).round().max(0.0) as u32)
        .min(phys_size.width.saturating_sub(left_phys))
    } else {
      0
    };
    let mut right_phys = phys_size
      .width
      .saturating_sub(left_phys)
      .saturating_sub(drawer_phys);
    if locked.builtin_browser_visible {
      if let Some((rx, _ry, rw, rh)) = locked.builtin_browser_rect {
        if rw > 40.0 && rh > 40.0 {
          let bx = (rx * zoom_x * scale).round().max(0.0) as u32;
          let gap = (BUILTIN_BROWSER_RESIZER_WIDTH * zoom_x * scale).round().max(6.0) as u32;
          let split_w = bx.saturating_sub(left_phys).saturating_sub(gap);
          if split_w > 120 {
            right_phys = right_phys.min(split_w);
          }
        }
      }
    }
    let wv_height_phys = phys_size.height.saturating_sub(top_phys);
    Some((left_phys as i32, top_phys as i32, right_phys, wv_height_phys, scale))
  }

  #[cfg(desktop)]
  fn apply_desktop_layout_locked(app: &AppHandle, locked: &InnerState) {
    Self::apply_desktop_layout_with_probe_locked(app, locked, true);
  }

  #[cfg(desktop)]
  fn apply_desktop_layout_with_probe_locked(app: &AppHandle, locked: &InnerState, probe_active: bool) {
    Self::revoke_invalid_muse_share(locked);
    let Some(main_win) = app.get_window("main") else {
      return;
    };
    let Ok(phys_size) = main_win.inner_size() else {
      return;
    };
    if phys_size.width == 0
      || phys_size.height == 0
      || main_win.is_minimized().unwrap_or(false)
    {
      return;
    }
    let Ok(scale) = main_win.scale_factor() else {
      return;
    };
    let (win_w, win_h) = (
      (phys_size.width as f64) / scale,
      (phys_size.height as f64) / scale,
    );

    let zoom_x = locked.desktop_css_zoom_x.clamp(0.5, 3.0);
    let zoom_y = locked.desktop_css_zoom_y.clamp(0.5, 3.0);
    let left_pane_w = (locked.desktop_left_pane_width * zoom_x).clamp(0.0, (win_w - 240.0).max(0.0));
    let top_offset_w = (locked.desktop_top_offset * zoom_y).clamp(0.0, (win_h - 120.0).max(0.0));
    let left_phys = ((left_pane_w * scale).round().max(0.0) as u32).min(phys_size.width);
    let top_phys = ((top_offset_w * scale).round().max(0.0) as u32).min(phys_size.height);
    let drawer_w = DESKTOP_RIGHT_DRAWER_WIDTH * zoom_x;
    let drawer_open = locked.desktop_drawer_open && (win_w - left_pane_w) >= 620.0;
    let drawer_phys = if drawer_open {
      ((drawer_w * scale).round().max(0.0) as u32)
        .min(phys_size.width.saturating_sub(left_phys))
    } else {
      0
    };
    let right_phys = phys_size
      .width
      .saturating_sub(left_phys)
      .saturating_sub(drawer_phys);
    let wv_height_phys = phys_size.height.saturating_sub(top_phys);

    let active_committed_label = locked.active_slot.as_ref().and_then(|slot| {
      let hiding_native_stage = slot.account_key.provider_id.is_external()
        || locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == slot.account_key.provider_id && a.uuid == slot.account_key.uuid)
          .is_some_and(Self::uses_native_direct_stage);
      let hiding_browser_wait = hiding_native_stage
        || (slot.account_key.provider_id.is_cue()
          && locked.cue_browser_waiting_uuid.as_deref() == Some(slot.account_key.uuid.as_str()))
        || (slot.account_key.provider_id.is_hark()
          && locked.hark_browser_waiting_uuid.as_deref() == Some(slot.account_key.uuid.as_str()));
      if slot.committed && !hiding_browser_wait {
        locked
          .warm_pool
          .get(&slot.account_key)
          .map(|e| e.webview_label.clone())
      } else {
        None
      }
    });

    let active_loading_label = locked.active_slot.as_ref().and_then(|slot| {
      if !slot.committed {
        locked
          .warm_pool
          .get(&slot.account_key)
          .map(|e| e.webview_label.clone())
      } else {
        None
      }
    });

    let stage_loading_behind = cfg!(any(target_os = "macos", windows))
      && active_committed_label.is_none()
      && active_loading_label.is_some()
      && right_phys > 1
      && wv_height_phys > 1;
    let group_work_behind = cfg!(target_os = "macos")
      && active_committed_label.is_none()
      && right_phys > 1
      && wv_height_phys > 1;

    let bb_phys = if locked.builtin_browser_visible {
      locked.builtin_browser_rect.and_then(|(rx, ry, rw, rh)| {
        if rw > 40.0 && rh > 40.0 {
          let x = (rx * zoom_x * scale).round().max(0.0) as i32;
          let y = (ry * zoom_y * scale).round().max(0.0) as i32;
          let w = ((rw * zoom_x * scale).round().max(1.0) as u32)
            .min(phys_size.width.saturating_sub(x.max(0) as u32));
          let h = ((rh * zoom_y * scale).round().max(1.0) as u32)
            .min(phys_size.height.saturating_sub(y.max(0) as u32));
          if w > 40 && h > 40 {
            Some((x, y, w, h))
          } else {
            None
          }
        } else {
          None
        }
      })
    } else {
      None
    };

    let resizer_gap_phys = (BUILTIN_BROWSER_RESIZER_WIDTH * zoom_x * scale).round().max(6.0) as u32;
    let left_split_w = bb_phys.map(|(bx, _, _, _)| {
      (bx.max(0) as u32)
        .saturating_sub(left_phys)
        .saturating_sub(resizer_gap_phys)
    });
    let bb_shows_left_active =
      left_split_w.is_some_and(|w| w > 120) && active_committed_label.is_some();
    let direct_ctrl_active = bb_shows_left_active
      && locked.builtin_browser_direct_control
      && !Self::muse_sharing(locked)
      && locked
        .active_slot
        .as_ref()
        .is_some_and(|s| !s.account_key.provider_id.is_muse());
    let active_bb_tab = locked
      .builtin_browser_active_tab_id
      .as_deref()
      .and_then(|aid| locked.builtin_browser_tabs.iter().find(|t| t.id == aid))
      .or_else(|| locked.builtin_browser_tabs.first());
    let active_bb_label = active_bb_tab.map(|t| t.label.clone());
    // 当前标签的网页曾为省内存被卸载：无论是点击、关掉别的标签还是 Muse 切换让它成为当前标签，
    // 都在这里统一触发重新加载。
    if locked.builtin_browser_visible {
      if let Some(tab) = active_bb_tab.filter(|t| {
        locked.builtin_browser_discarded_tabs.get(&t.id) == Some(&DiscardedTab::Idle)
      }) {
        if let Some(mgr) = app.try_state::<Arc<SessionManager>>() {
          let mgr = Arc::clone(&mgr);
          let app_restore = app.clone();
          let tab_id = tab.id.clone();
          tauri::async_runtime::spawn(async move {
            mgr.restore_discarded_builtin_tab(&app_restore, tab_id).await;
          });
        }
      }
    }

    let next_layout = AppliedDesktopLayout {
      win_w_phys: phys_size.width,
      win_h_phys: phys_size.height,
      left_phys,
      top_phys,
      right_phys,
      wv_height_phys,
      active_committed_label: active_committed_label.clone(),
      active_loading_label: active_loading_label.clone(),
      modal_active: locked.modal_active,
      group_work_behind,
      warm_count: locked.warm_pool.len(),
      builtin_browser_visible: bb_phys.is_some(),
      builtin_browser_phys: bb_phys,
      builtin_browser_direct_control: direct_ctrl_active,
      builtin_browser_auto_control: locked.builtin_browser_auto_control,
      builtin_browser_active_label: active_bb_label.clone().filter(|l| app.get_webview(l).is_some()),
      builtin_browser_tab_labels: locked
        .builtin_browser_tabs
        .iter()
        .filter(|t| app.get_webview(&t.label).is_some())
        .map(|t| t.label.clone())
        .collect(),
    };
    let hide_all_for_modal = locked.modal_active || right_phys <= 1 || wv_height_phys <= 1;
    let window_out_of_sight = main_window_out_of_sight();
    let all_suspended_match = || locked.warm_pool.values().all(|entry| {
      let busy = Self::has_active_work(locked, &entry.account_key);
      let keep_ready_bg = busy || Self::is_account_keep_ready_locked(locked, &entry.account_key);
      if hide_all_for_modal {
        entry.suspended.load(Ordering::Acquire) != busy
      } else {
        let in_sight_active = !window_out_of_sight
          && Some(&entry.webview_label) == active_committed_label.as_ref();
        let keep_vis = if bb_phys.is_some() {
          bb_shows_left_active && in_sight_active
        } else {
          in_sight_active
            || (stage_loading_behind && Some(&entry.webview_label) == active_loading_label.as_ref())
        };
        if keep_vis || keep_ready_bg {
          !entry.suspended.load(Ordering::Acquire)
        } else {
          entry.suspended.load(Ordering::Acquire)
        }
      }
    });
    let win_resized = {
      let mut cache = locked
        .last_applied_layout
        .lock()
        .unwrap_or_else(|e| e.into_inner());
      if cache.as_ref() == Some(&next_layout) && all_suspended_match() {
        return;
      }
      let resized = cache
        .as_ref()
        .is_none_or(|prev| prev.win_w_phys != phys_size.width || prev.win_h_phys != phys_size.height);
      *cache = Some(next_layout);
      resized
    };

    if win_resized {
      if let Some(mgr_wv) = app.get_webview("manager") {
        let _ = mgr_wv.set_bounds(tauri::Rect {
          position: tauri::PhysicalPosition::new(0, 0).into(),
          size: tauri::PhysicalSize::new(phys_size.width, phys_size.height).into(),
        });
      }
    }

    if locked.modal_active || right_phys <= 1 || wv_height_phys <= 1 {
      for tab in &locked.builtin_browser_tabs {
        if let Some(bb_wv) = app.get_webview(&tab.label) {
          let _ = bb_wv.hide();
        }
      }
      for entry in locked.warm_pool.values() {
        let is_active = Some(&entry.webview_label) == active_committed_label.as_ref();
        if let Some(wv) = app.get_webview(&entry.webview_label) {
          Self::hide_warm_entry_if_needed(&wv, entry);
          Self::sync_entry_browser_direct_control_if_needed(&wv, entry, false, false);
          if is_active {
            Self::set_entry_input_frozen_if_needed(&wv, entry, locked.modal_active);
          }
          let suspend = !Self::has_active_work(locked, &entry.account_key);
          Self::set_entry_low_memory_if_needed(&wv, entry, suspend);
          if entry.suspended.swap(suspend, Ordering::AcqRel) != suspend {
            let _ = wv.eval(format!("window.__maamSetSuspended && window.__maamSetSuspended({suspend})"));
          }
        }
      }
      if let Some(mgr_wv) = app.get_webview("manager") {
        platform::raise_desktop_webview_to_front(&mgr_wv);
        if locked.modal_active {
          let _ = mgr_wv.set_focus();
        }
      }
      return;
    }

    if let Some((bx, by, bw, bh)) = bb_phys {
      let left_active_rect = if bb_shows_left_active && wv_height_phys > 1 {
        left_split_w.map(|w| (left_phys as i32, top_phys as i32, w, wv_height_phys))
      } else {
        None
      };
      let shown_left_label = if left_active_rect.is_some() {
        active_committed_label.as_deref()
      } else {
        None
      };
      for entry in locked.warm_pool.values() {
        if shown_left_label == Some(entry.webview_label.as_str()) {
          continue;
        }
        let keep_ready_bg = Self::is_account_keep_ready_locked(locked, &entry.account_key)
          || Self::has_active_work(locked, &entry.account_key);
        if let Some(wv) = app.get_webview(&entry.webview_label) {
          Self::hide_warm_entry_if_needed(&wv, entry);
          #[cfg(target_os = "macos")]
          if let Some(split_rect) = left_active_rect {
            Self::apply_warm_entry_bounds_if_changed(&wv, entry, split_rect);
          }
          Self::sync_entry_browser_direct_control_if_needed(&wv, entry, false, false);
          Self::set_entry_low_memory_if_needed(&wv, entry, !keep_ready_bg);
          if keep_ready_bg {
            if entry.suspended.swap(false, Ordering::AcqRel) {
              let _ = wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(false)");
            }
          } else if !entry.suspended.swap(true, Ordering::AcqRel) {
            let _ = wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(true)");
          }
        }
      }
      if let (Some(active_label), Some(split_rect)) = (shown_left_label, left_active_rect) {
        if let Some(entry) = locked
          .warm_pool
          .values()
          .find(|e| e.webview_label == active_label)
        {
          if let Some(acc_wv) = app.get_webview(active_label) {
            Self::set_entry_low_memory_if_needed(&acc_wv, entry, false);
            if entry.suspended.swap(false, Ordering::AcqRel) {
              let _ = acc_wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(false)");
            }
            if probe_active {
              entry.probe_notify.notify_one();
            }
            Self::apply_warm_entry_bounds_if_changed(&acc_wv, entry, split_rect);
            #[cfg(windows)]
            if let Some(mgr_wv) = app.get_webview("manager") {
              platform::lower_desktop_webview_to_bottom(&mgr_wv);
            }
            #[cfg(windows)]
            entry.is_hidden.store(false, Ordering::Release);
            #[cfg(not(windows))]
            Self::show_warm_entry_if_needed(&acc_wv, entry);
            platform::ensure_desktop_webview_interactive(&acc_wv);
            Self::set_entry_input_frozen_if_needed(&acc_wv, entry, false);
            Self::sync_entry_browser_direct_control_if_needed(&acc_wv, entry, direct_ctrl_active, locked.builtin_browser_auto_control);
          }
        }
      }
      for tab in &locked.builtin_browser_tabs {
        if active_bb_label.as_deref() == Some(tab.label.as_str()) {
          continue;
        }
        if let Some(bb_wv) = app.get_webview(&tab.label) {
          let _ = bb_wv.hide();
        }
      }
      if let Some(ref target_bb_label) = active_bb_label {
        if let Some(bb_wv) = app.get_webview(target_bb_label) {
          #[cfg(windows)]
          if let Some(mgr_wv) = app.get_webview("manager") {
            platform::lower_desktop_webview_to_bottom(&mgr_wv);
          }
          let _ = bb_wv.set_bounds(tauri::Rect {
            position: tauri::PhysicalPosition::new(bx, by).into(),
            size: tauri::PhysicalSize::new(bw, bh).into(),
          });
          let _ = bb_wv.show();
          platform::ensure_desktop_webview_interactive(&bb_wv);
        }
      }
      return;
    } else {
      for tab in &locked.builtin_browser_tabs {
        if let Some(bb_wv) = app.get_webview(&tab.label) {
          let _ = bb_wv.hide();
        }
      }
    }

    let stage_rect = (left_phys as i32, top_phys as i32, right_phys, wv_height_phys);

    // Keep background warm WebViews alive behind active/manager on macOS;
    // hide inactive child HWNDs on Windows/Linux so WebView2 never steals focus or clips white over the stage.
    for entry in locked.warm_pool.values() {
      let is_active = Some(&entry.webview_label) == active_committed_label.as_ref();
      if is_active {
        continue;
      }
      let is_loading_fg =
        stage_loading_behind && Some(&entry.webview_label) == active_loading_label.as_ref();
      let keep_ready_bg = Self::is_account_keep_ready_locked(locked, &entry.account_key);
      let keep_awake = Self::has_active_work(locked, &entry.account_key)
        || is_loading_fg
        || keep_ready_bg;
      if let Some(wv) = app.get_webview(&entry.webview_label) {
        #[cfg(target_os = "macos")]
        Self::apply_warm_entry_bounds_if_changed(&wv, entry, stage_rect);
        #[cfg(target_os = "macos")]
        Self::show_warm_entry_if_needed(&wv, entry);
        #[cfg(windows)]
        if is_loading_fg {
          Self::apply_warm_entry_bounds_if_changed(&wv, entry, stage_rect);
          entry.is_hidden.store(false, Ordering::Release);
          platform::prepare_windows_loading_webview_behind(&wv);
        } else {
          Self::hide_warm_entry_if_needed(&wv, entry);
        }
        #[cfg(all(not(target_os = "macos"), not(windows)))]
        Self::hide_warm_entry_if_needed(&wv, entry);
        Self::set_entry_input_frozen_if_needed(&wv, entry, false);
        Self::sync_entry_browser_direct_control_if_needed(&wv, entry, false, false);
        Self::set_entry_low_memory_if_needed(&wv, entry, !keep_awake);
        if keep_awake {
          if entry.suspended.swap(false, Ordering::AcqRel) {
            let _ = wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(false)");
          }
        } else if !entry.suspended.swap(true, Ordering::AcqRel) {
          let _ = wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(true)");
        }
      }
    }

    if let Some(active_label) = active_committed_label {
      if let Some(entry) = locked
        .warm_pool
        .values()
        .find(|e| e.webview_label == active_label)
      {
        if let Some(acc_wv) = app.get_webview(&active_label) {
          // 窗口最小化、被完全遮住或藏到托盘时，当前页面也没人看：没有回复在进行就一起挂起，
          // 免得它的动画在后台一直渲染、占着显卡。窗口回到眼前就恢复。
          let suspend_active = window_out_of_sight
            && !Self::has_active_work(locked, &entry.account_key)
            && !Self::is_account_keep_ready_locked(locked, &entry.account_key);
          Self::set_entry_low_memory_if_needed(&acc_wv, entry, suspend_active);
          if entry.suspended.swap(suspend_active, Ordering::AcqRel) != suspend_active {
            let _ = acc_wv.eval(format!(
              "window.__maamSetSuspended && window.__maamSetSuspended({suspend_active})"
            ));
          }
          if probe_active {
            entry.probe_notify.notify_one();
          }
          #[cfg(windows)]
          if let Some(mgr_wv) = app.get_webview("manager") {
            platform::lower_desktop_webview_to_bottom(&mgr_wv);
          }
          Self::apply_warm_entry_bounds_if_changed(&acc_wv, entry, stage_rect);
          #[cfg(windows)]
          entry.is_hidden.store(false, Ordering::Release);
          #[cfg(not(windows))]
          Self::show_warm_entry_if_needed(&acc_wv, entry);
          platform::ensure_desktop_webview_interactive(&acc_wv);
          Self::set_entry_input_frozen_if_needed(&acc_wv, entry, false);
          Self::sync_entry_browser_direct_control_if_needed(&acc_wv, entry, false, false);
        }
      }
    } else if let Some(mgr_wv) = app.get_webview("manager") {
      platform::raise_desktop_webview_to_front(&mgr_wv);
    }
  }

  /// 主窗口拿到焦点时立即标记为可见，不等 5 秒一次的检查，当前页面马上恢复。
  #[cfg(desktop)]
  pub fn mark_main_window_in_sight(&self) {
    if set_main_window_out_of_sight(false) {
      crate::applog!("[render] main window focused: resuming");
    }
  }

  #[cfg(desktop)]
  pub async fn recompute_desktop_bounds(&self, app: &AppHandle) {
    let locked = self.inner.lock().await;
    Self::apply_desktop_layout_locked(app, &locked);
  }

  #[cfg(desktop)]
  pub async fn force_reapply_desktop_layout_after_restore(&self, app: &AppHandle) {
    self.mark_main_window_in_sight();
    for _ in 0..4 {
      let ready = app.get_window("main").is_some_and(|w| {
        !w.is_minimized().unwrap_or(false)
          && w.inner_size().is_ok_and(|sz| sz.width > 0 && sz.height > 0)
      });
      if ready {
        break;
      }
      tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }
    {
      let locked = self.inner.lock().await;
      if let Ok(mut cache) = locked.last_applied_layout.lock() {
        *cache = None;
      };
    }
    #[cfg(windows)]
    self.reapply_desktop_layout_on_focus(app).await;
    #[cfg(not(windows))]
    self.recompute_desktop_bounds(app).await;
  }

  #[cfg(desktop)]
  pub fn saved_main_window_bounds(&self) -> Option<crate::storage::MainWindowBounds> {
    self
      .inner
      .try_lock()
      .ok()
      .and_then(|locked| locked.store.settings.main_window_bounds.clone())
  }

  #[cfg(desktop)]
  pub async fn record_main_window_bounds(&self, app: &AppHandle) {
    let Some(main_win) = app.get_window("main") else {
      return;
    };
    if main_win.is_minimized().unwrap_or(false) || !main_win.is_visible().unwrap_or(true) {
      return;
    }
    let maximized = main_win.is_maximized().unwrap_or(false);
    let Ok(size) = main_win.inner_size() else {
      return;
    };
    if size.width < 760 || size.height < 520 {
      return;
    }
    let Ok(pos) = main_win.outer_position() else {
      return;
    };
    let mut locked = self.inner.lock().await;
    if maximized {
      if let Some(ref mut prev) = locked.store.settings.main_window_bounds {
        if !prev.maximized {
          prev.maximized = true;
          self.schedule_lazy_store_save();
        }
      } else {
        locked.store.settings.main_window_bounds = Some(crate::storage::MainWindowBounds {
          x: pos.x,
          y: pos.y,
          width: size.width,
          height: size.height,
          maximized: true,
        });
        self.schedule_lazy_store_save();
      }
    } else {
      let next = crate::storage::MainWindowBounds {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
        maximized: false,
      };
      if locked.store.settings.main_window_bounds.as_ref() != Some(&next) {
        locked.store.settings.main_window_bounds = Some(next);
        self.schedule_lazy_store_save();
      }
    }
  }

  #[cfg(windows)]
  pub async fn reapply_desktop_layout_on_focus(&self, app: &AppHandle) {
    let locked = self.inner.lock().await;
    Self::apply_desktop_layout_locked(app, &locked);
    let Some(layout) = locked
      .last_applied_layout
      .lock()
      .unwrap_or_else(|e| e.into_inner())
      .clone()
    else {
      return;
    };
    if layout.modal_active || layout.right_phys <= 1 || layout.wv_height_phys <= 1 {
      return;
    }
    let active_bb_label = if layout.builtin_browser_phys.is_some() {
      layout.builtin_browser_active_label
    } else {
      None
    };
    let active_acc_label = layout.active_committed_label;
    if let Some(bb_label) = active_bb_label {
      if let Some(mgr_wv) = app.get_webview("manager") {
        platform::lower_desktop_webview_to_bottom(&mgr_wv);
      }
      if let Some(acc_label) = active_acc_label {
        let acc_visible = locked
          .warm_pool
          .values()
          .find(|e| e.webview_label == acc_label)
          .is_some_and(|e| !e.is_hidden.load(Ordering::Acquire));
        if acc_visible {
          if let Some(acc_wv) = app.get_webview(&acc_label) {
            platform::ensure_desktop_webview_interactive(&acc_wv);
          }
        }
      }
      if let Some(bb_wv) = app.get_webview(&bb_label) {
        let _ = bb_wv.show();
        platform::ensure_desktop_webview_interactive(&bb_wv);
      }
    } else if let Some(acc_label) = active_acc_label.filter(|_| layout.builtin_browser_phys.is_none()) {
      if let Some(mgr_wv) = app.get_webview("manager") {
        platform::lower_desktop_webview_to_bottom(&mgr_wv);
      }
      if let Some(acc_wv) = app.get_webview(&acc_label) {
        if let Some(entry) = locked.warm_pool.values().find(|e| e.webview_label == acc_label) {
          entry.is_hidden.store(false, Ordering::Release);
        }
        platform::ensure_desktop_webview_interactive(&acc_wv);
      }
    }
  }

  pub async fn select_provider(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;

    #[cfg(desktop)]
    let warm_restore = {
      let mut locked = self.inner.lock().await;
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      locked.active_group_id = None;
      locked.selected_provider_id = provider_id.clone();
      self.hide_foreground_slot(app, next_seq, &mut locked).await;
      if spec.info.enabled && locked.conflicts.is_empty() {
        locked
          .last_active_per_provider
          .get(&provider_id)
          .cloned()
          .filter(|k| {
            locked
              .warm_pool
              .get(k)
              .map(|e| e.paint_ready)
              .unwrap_or(false)
              && locked
                .store
                .accounts
                .iter()
                .any(|a| a.provider_id == k.provider_id && a.uuid == k.uuid)
          })
      } else {
        None
      }
    };

    #[cfg(desktop)]
    if let Some(restore_key) = warm_restore {
      return self.switch_account_internal(app, restore_key, false).await;
    }

    #[cfg(not(desktop))]
    {
      let mut locked = self.inner.lock().await;
      let _ = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      locked.active_group_id = None;
      locked.selected_provider_id = provider_id;
      self.hide_foreground_slot(app, next_seq, &mut locked).await;
      return Ok(Self::snapshot_from_locked(&locked));
    }

    #[cfg(desktop)]
    Ok(self.get_snapshot().await)
  }

  fn validate_candidate_account_proxy_binding(
    store: &AccountsStoreFile,
    acc: &AccountRecord,
  ) -> Result<(), String> {
    if let Some(pid) = acc
      .proxy_pool_id
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      let Some(pool) = store.proxy_pools.iter().find(|p| p.id == pid) else {
        return Err("所选代理池不存在".to_string());
      };
      if cfg!(mobile) {
        Self::check_mobile_pool_route(pool, acc.proxy_pool_node_id.as_deref())?;
      }
      if let Some(nid) = acc
        .proxy_pool_node_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        if let Some(raw_manual) = nid.strip_prefix("manual:") {
          if !pool.proxies.iter().any(|p| p == raw_manual) {
            return Err(format!(
              "账号固定的手动代理节点已移除或无效（{}）",
              sanitize_proxy_display(raw_manual)
            ));
          }
        } else if let Some(sub) = pool.subscription_nodes.iter().find(|n| n.id == nid) {
          if let Some(reason) = &sub.unsupported {
            return Err(format!("账号固定的节点「{}」不可用，{reason}", sub.name));
          }
          if !sub.enabled {
            return Err(format!("账号固定的节点「{}」已被停用，请先启用或更换节点", sub.name));
          }
        } else {
          return Err(format!("账号固定的代理节点不存在（{nid}）"));
        }
      } else if pool.proxies.is_empty() && !pool.subscription_nodes.iter().any(crate::singbox_sidecar::is_runnable_node) {
        return Err(format!("代理池「{}」暂无可用节点", pool.name));
      }
    } else if acc.proxy_via_relay {
      if cfg!(mobile) {
        Self::check_mobile_relay(true)?;
      }
      if acc
        .proxy_url
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
      {
        return Err("开启通过全局前置代理时，请填写有效落地代理地址".to_string());
      }
      if !store.settings.relay_proxy.enabled
        || crate::singbox_sidecar::resolve_relay_outbound(
          &store.settings.relay_proxy,
          &store.proxy_pools,
        )
        .is_none()
      {
        return Err("开启通过全局前置线路中转时，请先在「代理池」中配置并启用可用的全局前置代理".to_string());
      }
      #[cfg(desktop)]
      crate::singbox_sidecar::chained_account_spec(acc)?;
    }
    Ok(())
  }

  fn account_uses_singbox_routing(store: &AccountsStoreFile, acc: &AccountRecord) -> bool {
    if let Some(pid) = acc
      .proxy_pool_id
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      return store
        .proxy_pools
        .iter()
        .find(|p| p.id == pid)
        .is_some_and(|p| p.subscription_nodes.iter().any(|n| n.enabled));
    }
    acc.proxy_via_relay
      && acc
        .proxy_url
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn add_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_alias: &str,
    raw_proxy_url: Option<&str>,
    raw_timezone: Option<&str>,
    raw_cookies: Option<&str>,
    raw_proxy_pool_id: Option<&str>,
    raw_proxy_pool_node_id: Option<&str>,
    proxy_via_relay: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let trimmed = raw_alias.trim();
    let (alias, auto_alias) = if trimmed.is_empty() {
      ("待登录账号".to_string(), true)
    } else {
      (trimmed.to_string(), false)
    };
    let clean_pool_id = raw_proxy_pool_id
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    let clean_pool_node_id = if clean_pool_id.is_some() {
      raw_proxy_pool_node_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
    } else {
      None
    };
    let proxy_url = if clean_pool_id.is_some() {
      None
    } else {
      platform::parse_account_proxy(raw_proxy_url.unwrap_or_default())?
        .map(|url| platform::format_account_proxy(&url))
    };
    let effective_via_relay = clean_pool_id.is_none()
      && proxy_url.is_some()
      && proxy_via_relay.unwrap_or(false);
    let timezone = platform::parse_account_timezone(raw_timezone.unwrap_or_default())?;
    let mut proxy_raw = proxy_url.clone().unwrap_or_default();

    let cookie_raw_opt = raw_cookies
      .map(|s| s.trim())
      .filter(|s| !s.is_empty());

    let (parsed_cookie_specs, cookie_hint, url_opt, spec_enabled_check) = {
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      if !spec.info.enabled {
        return Err(format!("{} 当前待接入，暂不支持添加内嵌账号", spec.info.name));
      }
      if let Some(raw_ck) = cookie_raw_opt {
        let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
        let default_host = url
          .host_str()
          .ok_or_else(|| "服务入口域名无效".to_string())?
          .to_string();
        let specs = platform::parse_imported_cookies(
          raw_ck,
          &default_host,
          &spec.allowed_hosts,
          (now_ms() / 1000) as i64,
        )?;
        let hint = platform::extract_identity_hint_from_cookies(&specs);
        (Some(specs), hint, Some(url), spec.info.name)
      } else {
        (None, None, None, spec.info.name)
      }
    };
    let _ = spec_enabled_check;

    let needs_proxy_lock = clean_pool_id.is_some() || effective_via_relay;
    let _proxy_guard = if needs_proxy_lock {
      Some(self.proxy_config_lock.lock().await)
    } else {
      None
    };

    let (created_key, profile_dir) = {
      let (new_record, uuid, candidate_store, prev_pools, prev_relay, prev_accounts, uses_singbox) = {
        let locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("请先处理 UUID 归属冲突后再新增账号".to_string());
        }

        let uuid = loop {
          let candidate = Uuid::new_v4().hyphenated().to_string();
          let used_in_accounts = locked.store.accounts.iter().any(|a| a.uuid == candidate);
          let used_in_cleanup = locked.store.pending_cleanup.iter().any(|k| k.uuid == candidate);
          if !used_in_accounts && !used_in_cleanup {
            break candidate;
          }
        };

        let initial_auth = if parsed_cookie_specs.is_some() {
          AuthState::Unknown
        } else {
          AuthState::LoggedOut
        };

        if let Some(ref pid) = clean_pool_id {
          if !locked.store.proxy_pools.iter().any(|p| &p.id == pid) {
            return Err("所选代理池不存在".to_string());
          }
        }

        let initial_email = if crate::storage::looks_like_email(&alias) {
          Some(alias.trim().to_string())
        } else {
          None
        };
        let new_record = AccountRecord {
          provider_id: provider_id.clone(),
          uuid: uuid.clone(),
          alias,
          remark: None,
          account_email: initial_email,
          account_email_manual: false,
          agent_name: None,
          created_at_ms: now_ms(),
          auto_alias,
          proxy_url,
          proxy_via_relay: effective_via_relay,
          proxy_pool_id: clean_pool_id.clone(),
          proxy_pool_node_id: clean_pool_node_id.clone(),
          proxy_session_nonce: None,
          timezone,
          avatar_url: None,
          quota_text: None,
          quota_percent: None,
          quota_detail: None,
          auth_state: initial_auth,
          auth_updated_at_ms: if initial_auth == AuthState::Authenticated {
            now_ms()
          } else {
            0
          },
          cookie_expires_at_ms: None,
          cookie_session_only: false,
          lightweight_chat: provider_id.is_xiaodou() || provider_id.is_dot(),
          keep_ready: false,
          keep_ready_updated_at_ms: None,
          cue_agents: Vec::new(),
          active_cue_agent_uid: None,
        };
        Self::validate_candidate_account_proxy_binding(&locked.store, &new_record)?;
        let mut candidate_store = locked.store.clone();
        candidate_store.accounts.push(new_record.clone());
        let uses_sb = Self::account_uses_singbox_routing(&candidate_store, &new_record);
        (
          new_record,
          uuid,
          candidate_store,
          locked.store.proxy_pools.clone(),
          locked.store.settings.relay_proxy.clone(),
          locked.store.accounts.clone(),
          uses_sb,
        )
      };

      #[cfg(desktop)]
      if uses_singbox {
        crate::singbox_sidecar::sync_runtime(
          app,
          &candidate_store.proxy_pools,
          &candidate_store.settings.relay_proxy,
          &candidate_store.accounts,
        )
        .await?;
      }
      #[cfg(not(desktop))]
      let _ = (&prev_pools, &prev_relay, &prev_accounts, uses_singbox);

      if new_record.proxy_pool_id.is_some() || new_record.proxy_via_relay {
        match Self::resolve_account_effective_proxy_strict(&candidate_store, &new_record) {
          Ok(eff_opt) => {
            proxy_raw = eff_opt.map(|eff| platform::format_account_proxy(&eff)).unwrap_or_default();
          }
          Err(err) => {
            #[cfg(desktop)]
            if uses_singbox {
              let _ = crate::singbox_sidecar::sync_runtime(
                app,
                &prev_pools,
                &prev_relay,
                &prev_accounts,
              )
              .await;
            }
            return Err(err);
          }
        }
      }

      let (save_rev, dir) = {
        let mut locked = self.inner.lock().await;
        locked.store.accounts.push(new_record);
        let save_rev = self.bump_store_disk_revision();
        self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
        locked.selected_provider_id = provider_id.clone();
        (save_rev, locked.app_data_dir.join("profiles").join(&uuid))
      };
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        {
          let mut locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .retain(|a| !(a.provider_id == provider_id && a.uuid == uuid));
        }
        #[cfg(desktop)]
        if uses_singbox {
          let _ = crate::singbox_sidecar::sync_runtime(
            app,
            &prev_pools,
            &prev_relay,
            &prev_accounts,
          )
          .await;
        }
        return Err(err);
      }
      self.mark_store_dirty();
      (AccountKey { provider_id, uuid }, dir)
    };
    drop(_proxy_guard);

    if let (Some(specs), Some(url)) = (parsed_cookie_specs.as_ref(), url_opt.as_ref()) {
      let write_res = self
        .write_imported_cookies_to_store(app, &created_key, url, &proxy_raw, &profile_dir, specs)
        .await;
      let win_cold_summary = match write_res {
        Ok(summary) => summary,
        Err(err) => {
          let save_rev = {
            let mut locked = self.inner.lock().await;
            locked.cookie_identity_hints.remove(&created_key);
            locked
              .store
              .accounts
              .retain(|a| !(a.provider_id == created_key.provider_id && a.uuid == created_key.uuid));
            self.bump_store_disk_revision()
          };
          let _ = self.persist_store_serialized(save_rev).await;
          return Err(err);
        }
      };

      if let Some(hint) = cookie_hint {
        let mut locked = self.inner.lock().await;
        locked.cookie_identity_hints.insert(created_key.clone(), hint);
      }

      #[cfg(desktop)]
      if let Some(summary) = win_cold_summary {
        self.apply_cookie_expiry_summary(app, &created_key, summary).await;
      }
      #[cfg(not(desktop))]
      let _ = win_cold_summary;

      if created_key.provider_id.is_xiaodou() || created_key.provider_id.is_dot() {
        let _ = self
          .refresh_lightweight_account_status(app, created_key.clone(), false)
          .await;
      }

      let _ = self.switch_account_internal(app, created_key, false).await?;
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some("已通过 Cookie 添加一个账号".to_string());
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      return Ok(snap);
    }

    self.switch_account_internal(app, created_key, false).await
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn test_account_proxy(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_proxy_url: &str,
    account_uuid: Option<&str>,
    proxy_pool_id: Option<&str>,
    proxy_pool_node_id: Option<&str>,
    proxy_via_relay: Option<bool>,
  ) -> Result<ProxyTestResult, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let entry_url = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?
      .info
      .entry_url;

    let clean_pool_id = proxy_pool_id.map(str::trim).filter(|s| !s.is_empty());
    if cfg!(mobile) && clean_pool_id.is_none() {
      Self::check_mobile_relay(proxy_via_relay.unwrap_or(false))?;
    }
    let pool_probe = if let Some(pool_id) = clean_pool_id {
      let locked = self.inner.lock().await;
      let probe_uuid = account_uuid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("probe000");
      let saved_acc = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == provider_id && a.uuid == probe_uuid);
      let alias_opt = saved_acc.map(|a| a.alias.clone());
      let resolved_res = Self::resolve_account_pool_route_candidates(
        &locked.store,
        pool_id,
        probe_uuid,
        provider_id.as_str(),
        alias_opt.as_deref(),
        saved_acc.and_then(|a| a.proxy_session_nonce.as_deref()),
        proxy_pool_node_id,
        true,
      );
      let req_node_clean = proxy_pool_node_id.map(str::trim).filter(|s| !s.is_empty());
      let resolved = match resolved_res {
        Ok(Some(found)) => Some(found),
        Ok(None) => {
          #[cfg(desktop)]
          if let Some(pool) = locked.store.proxy_pools.iter().find(|p| p.id == pool_id) {
            if let Some((sub_node, mode_label)) =
              select_temp_probe_subscription_node(pool, probe_uuid, req_node_clean)
            {
              let pool_name = pool.name.clone();
              let bypass_tun = pool.bypass_tun;
              drop(locked);
              let mut result = crate::singbox_sidecar::probe_pool_node_temp(
                pool_id,
                &pool_name,
                &sub_node,
                bypass_tun,
                mode_label,
                &entry_url,
              )
              .await
              .map_err(|e| redact_proxy_credentials_in_text(&e))?;
              result.message = redact_proxy_credentials_in_text(&result.message);
              return Ok(result);
            }
          }
          None
        }
        Err(err) => {
          #[cfg(desktop)]
          if req_node_clean.is_some_and(|pref| !pref.starts_with("manual:")) {
            if let Some(pool) = locked.store.proxy_pools.iter().find(|p| p.id == pool_id) {
              if let Some((sub_node, mode_label)) =
                select_temp_probe_subscription_node(pool, probe_uuid, req_node_clean)
              {
                let pool_name = pool.name.clone();
                let bypass_tun = pool.bypass_tun;
                drop(locked);
                let mut result = crate::singbox_sidecar::probe_pool_node_temp(
                  pool_id,
                  &pool_name,
                  &sub_node,
                  bypass_tun,
                  mode_label,
                  &entry_url,
                )
                .await
                .map_err(|e| redact_proxy_credentials_in_text(&e))?;
                result.message = redact_proxy_credentials_in_text(&result.message);
                return Ok(result);
              }
            }
          }
          return Err(err);
        }
      };
      let Some((pool_name, candidates, expected_idx, pinned, dynamic_rotating)) = resolved else {
        return Err("所选代理池内没有可用节点（如已勾选订阅节点请先保存代理池）".to_string());
      };
      let matches_saved_binding = saved_acc.is_some_and(|acc| {
        acc.proxy_pool_id.as_deref().map(str::trim) == Some(pool_id)
          && acc.proxy_pool_node_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) == req_node_clean
      });
      let live = if matches_saved_binding && !pinned {
        crate::proxy_bridge::active_pool_route(probe_uuid)
      } else {
        None
      };
      let live_idx = live
        .as_ref()
        .and_then(|(u, _)| candidates.iter().position(|(_, _, cu)| cu == u));
      let chosen_idx = live_idx.unwrap_or(expected_idx);
      let (_, raw_node_name, candidate_url) = candidates[chosen_idx].clone();
      let node_name = sanitize_proxy_display(&raw_node_name);
      let mode_label = if pinned {
        "固定"
      } else if dynamic_rotating {
        "动态轮换"
      } else if live.is_some_and(|(_, failed_over)| failed_over) {
        "自动·当前容灾"
      } else if live_idx.is_some() {
        "自动·当前生效"
      } else {
        "自动"
      };
      let ticket = if matches_saved_binding && !pinned && !dynamic_rotating {
        crate::proxy_bridge::automatic::Ticket::capture(probe_uuid, &entry_url, candidate_url.as_str(), true)
      } else {
        None
      };
      Some((pool_name, node_name, mode_label, candidate_url, ticket))
    } else {
      None
    };

    if let Some((pool_name, node_name, mode_label, candidate_url, ticket)) = pool_probe {
      let route_tag = format!("池「{}」· {} ({})", pool_name, node_name, mode_label);
      let proxy_str = platform::format_account_proxy(&candidate_url);
      let (res, exit_info) = tokio::join!(
        platform::test_account_proxy(&entry_url, &proxy_str),
        platform::probe_proxy_exit_ip(&proxy_str)
      );
      if let Some(ticket) = ticket {
        ticket.finish(res.as_ref().ok()).await;
      }
      let mut result = res.map_err(|e| redact_proxy_credentials_in_text(&e))?;
      result.route_label = Some(route_tag.clone());
      result.message = redact_proxy_credentials_in_text(&result.message);
      if let Some((ip, loc)) = exit_info {
        let loc_part = loc
          .as_ref()
          .map(|l| format!(" ({l})"))
          .unwrap_or_default();
        result.exit_ip = Some(ip.clone());
        result.exit_location = loc;
        result.message = format!("{route_tag} · {} · 出口 {ip}{loc_part}", result.message);
      } else {
        result.message = format!("{route_tag} · {}", result.message);
      }
      return Ok(result);
    }

    let (resolved, probe_session_nonce) = {
      let locked = self.inner.lock().await;
      let acc_match = account_uuid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|uid| {
          locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == provider_id && a.uuid == uid)
        });
      let nonce = acc_match.and_then(|a| a.proxy_session_nonce.clone());
      let resolved = platform::resolve_proxy_url_template_with_session(
        raw_proxy_url,
        provider_id.as_str(),
        acc_match.map(|a| a.uuid.as_str()).unwrap_or("probe000"),
        acc_match.map(|a| a.alias.as_str()).or(Some("probe")),
        nonce.as_deref(),
        true,
      );
      (resolved, nonce)
    };
    let _ = probe_session_nonce;

    if proxy_via_relay.unwrap_or(false) && !resolved.trim().is_empty() {
      let relay_spec = {
        let locked = self.inner.lock().await;
        crate::singbox_sidecar::resolve_relay_outbound(
          &locked.store.settings.relay_proxy,
          &locked.store.proxy_pools,
        )
      }
      .ok_or_else(|| "请先在「代理池」中启用并配置全局前置线路代理".to_string())?;
      let mut result = crate::singbox_sidecar::probe_chained_proxy_temp(
        app,
        &relay_spec,
        &resolved,
        &entry_url,
      )
      .await
      .map_err(|e| redact_proxy_credentials_in_text(&e))?;
      if let Some(rl) = result.route_label.take() {
        result.route_label = Some(redact_proxy_credentials_in_text(&rl));
      }
      result.message = redact_proxy_credentials_in_text(&result.message);
      return Ok(result);
    }

    let (res, exit_info) = tokio::join!(
      platform::test_account_proxy(&entry_url, &resolved),
      platform::probe_proxy_exit_ip(&resolved)
    );
    let mut result = res.map_err(|e| redact_proxy_credentials_in_text(&e))?;
    result.message = redact_proxy_credentials_in_text(&result.message);
    if !resolved.trim().is_empty() {
      result.route_label = Some(sanitize_proxy_display(&resolved));
    }
    if let Some((ip, loc)) = exit_info {
      let loc_part = loc
        .as_ref()
        .map(|l| format!(" ({l})"))
        .unwrap_or_default();
      result.exit_ip = Some(ip.clone());
      result.exit_location = loc;
      result.message = format!("{} · 出口 {ip}{loc_part}", result.message);
    }
    Ok(result)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_account_settings(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    raw_alias: &str,
    raw_remark: Option<&str>,
    raw_account_email: Option<&str>,
    raw_proxy_url: Option<&str>,
    raw_timezone: Option<&str>,
    raw_proxy_pool_id: Option<&str>,
    raw_proxy_pool_node_id: Option<&str>,
    proxy_via_relay: Option<bool>,
    lightweight_chat: Option<bool>,
    keep_ready: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let alias = raw_alias.trim();
    if alias.is_empty()
      && raw_remark.is_none()
      && raw_account_email.is_none()
      && raw_timezone.is_none()
      && raw_proxy_pool_id.is_none()
      && lightweight_chat.is_none()
      && keep_ready.is_none()
      && (raw_proxy_url.is_none() || !platform::SUPPORTS_ACCOUNT_PROXY)
    {
      return Err("账号别名不能为空".to_string());
    }
    let proxy_update = raw_proxy_url
      .map(platform::parse_account_proxy)
      .transpose()
      .map_err(|e| redact_proxy_credentials_in_text(&e))?;
    let timezone_update = raw_timezone.map(platform::parse_account_timezone).transpose()?;

    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let account_edit_lock = self.acquire_account_edit_lock_arc(&key);
    let _account_edit_guard = account_edit_lock.lock().await;
    let _proxy_guard = self.proxy_config_lock.lock().await;

    let (
      spec,
      prev_record,
      updated,
      meta_only_changed,
      proxy_changed,
      timezone_changed,
      lightweight_changed,
      keep_ready_changed,
      candidate_store,
      prev_pools,
      prev_relay,
      prev_accounts,
      needs_singbox_sync,
    ) = {
      let locked = self.inner.lock().await;
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      let index = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "未找到匹配的账号记录".to_string())?;
      let prev_record = locked.store.accounts[index].clone();
      let mut updated = prev_record.clone();
      if !alias.is_empty() && alias != prev_record.alias {
        updated.alias = alias.to_string();
        updated.auto_alias = false;
      }
      if let Some(raw_r) = raw_remark {
        let clean: String = raw_r.trim().chars().take(32).collect();
        updated.remark = (!clean.is_empty()).then_some(clean);
      }
      if let Some(raw_e) = raw_account_email {
        let clean: String = raw_e.trim().chars().take(120).collect();
        if clean.is_empty() {
          updated.account_email = None;
          updated.account_email_manual = false;
        } else {
          updated.account_email = Some(clean);
          updated.account_email_manual = true;
        }
      }

      if let Some(lw) = lightweight_chat {
        if lw != updated.lightweight_chat
          && !provider_id.is_hark()
          && !provider_id.is_muse()
          && !provider_id.is_dot()
        {
          return Err("仅 Hark、Muse 与 Dot 账号支持切换原生轻量单聊模式".to_string());
        }
        updated.lightweight_chat = lw;
      }

      if let Some(kr) = keep_ready {
        if kr != updated.keep_ready {
          updated.keep_ready = kr;
          updated.keep_ready_updated_at_ms = Some(now_ms());
        }
      }

      if let Some(raw_pid) = raw_proxy_pool_id {
        let clean_pid = raw_pid.trim();
        if clean_pid.is_empty() {
          updated.proxy_pool_id = None;
          updated.proxy_pool_node_id = None;
          if let Some(proxy) = proxy_update {
            updated.proxy_url = proxy.map(|url| platform::format_account_proxy(&url));
          }
        } else {
          if !locked.store.proxy_pools.iter().any(|p| p.id == clean_pid) {
            return Err("所选代理池不存在".to_string());
          }
          updated.proxy_pool_id = Some(clean_pid.to_string());
          updated.proxy_url = None;
          if let Some(raw_nid) = raw_proxy_pool_node_id {
            let clean_nid = raw_nid.trim();
            updated.proxy_pool_node_id = if clean_nid.is_empty() {
              None
            } else {
              Some(clean_nid.to_string())
            };
          }
        }
      } else if let Some(proxy) = proxy_update {
        updated.proxy_url = proxy.map(|url| platform::format_account_proxy(&url));
        if updated.proxy_url.is_some() {
          updated.proxy_pool_id = None;
          updated.proxy_pool_node_id = None;
        }
      } else if let Some(raw_nid) = raw_proxy_pool_node_id {
        if updated.proxy_pool_id.is_some() {
          let clean_nid = raw_nid.trim();
          updated.proxy_pool_node_id = if clean_nid.is_empty() {
            None
          } else {
            Some(clean_nid.to_string())
          };
        }
      }

      if let Some(via) = proxy_via_relay {
        updated.proxy_via_relay = via && updated.proxy_pool_id.is_none() && updated.proxy_url.is_some();
      } else if updated.proxy_pool_id.is_some() || updated.proxy_url.is_none() {
        updated.proxy_via_relay = false;
      }

      if let Some(tz) = timezone_update {
        updated.timezone = tz;
      }
      let proxy_changed = updated.proxy_url != prev_record.proxy_url
        || updated.proxy_via_relay != prev_record.proxy_via_relay
        || updated.proxy_pool_id != prev_record.proxy_pool_id
        || updated.proxy_pool_node_id != prev_record.proxy_pool_node_id;
      let timezone_changed = updated.timezone != prev_record.timezone;
      let lightweight_changed = updated.lightweight_chat != prev_record.lightweight_chat;
      let keep_ready_changed = updated.keep_ready != prev_record.keep_ready;
      let alias_changed =
        updated.alias != prev_record.alias || updated.auto_alias != prev_record.auto_alias;
      let meta_only_changed = !proxy_changed
        && !timezone_changed
        && !lightweight_changed
        && !keep_ready_changed
        && !alias_changed;
      if (proxy_changed || timezone_changed) && !locked.conflicts.is_empty() {
        return Err("请先处理 UUID 归属冲突后再修改代理或时区".to_string());
      }
      if updated == prev_record {
        return Ok(Self::snapshot_from_locked(&locked));
      }
      if proxy_changed {
        Self::validate_candidate_account_proxy_binding(&locked.store, &updated)?;
      }
      let mut candidate_store = locked.store.clone();
      candidate_store.accounts[index] = updated.clone();
      #[cfg(desktop)]
      if !meta_only_changed {
        Self::validate_keep_ready_for_candidate_locked(&locked, &updated)?;
      }
      let needs_sb = proxy_changed
        && (Self::account_uses_singbox_routing(&candidate_store, &updated)
          || Self::account_uses_singbox_routing(&locked.store, &prev_record));
      (
        spec,
        prev_record,
        updated,
        meta_only_changed,
        proxy_changed,
        timezone_changed,
        lightweight_changed,
        keep_ready_changed,
        candidate_store,
        locked.store.proxy_pools.clone(),
        locked.store.settings.relay_proxy.clone(),
        locked.store.accounts.clone(),
        needs_sb,
      )
    };

    #[cfg(desktop)]
    if needs_singbox_sync {
      crate::singbox_sidecar::sync_runtime(
        app,
        &candidate_store.proxy_pools,
        &candidate_store.settings.relay_proxy,
        &candidate_store.accounts,
      )
      .await?;
    }

    let updated_proxy = if proxy_changed {
      match Self::resolve_account_effective_proxy_strict(&candidate_store, &updated) {
        Ok(proxy) => proxy,
        Err(err) => {
          #[cfg(desktop)]
          if needs_singbox_sync {
            let _ = crate::singbox_sidecar::sync_runtime(
              app,
              &prev_pools,
              &prev_relay,
              &prev_accounts,
            )
            .await;
          }
          return Err(redact_proxy_credentials_in_text(&err));
        }
      }
    } else {
      None
    };

    let (next_keep_ready_gen, my_edit_rev, save_rev) = {
      let mut locked = self.inner.lock().await;
      let Some(index) = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
      else {
        #[cfg(desktop)]
        let rollback = needs_singbox_sync.then(|| {
          (
            locked.store.proxy_pools.clone(),
            locked.store.settings.relay_proxy.clone(),
            locked.store.accounts.clone(),
          )
        });
        drop(locked);
        #[cfg(desktop)]
        if let Some((pools, relay, accounts)) = rollback {
          let _ = crate::singbox_sidecar::sync_runtime(app, &pools, &relay, &accounts).await;
        }
        return Err("未找到匹配的账号记录".to_string());
      };
      let next_keep_ready_gen = if keep_ready_changed || lightweight_changed || proxy_changed {
        let g = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
        locked.account_keep_ready_gen.insert(key.clone(), g);
        locked.keep_ready_waiting_reasons.remove(&key);
        locked.keep_ready_errors.remove(&key);
        locked.muse_vm_keep_alive_state.remove(&key);
        g
      } else {
        locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0)
      };
      let edit_rev = locked.account_edit_revisions.get(&key).copied().unwrap_or(0) + 1;
      locked.account_edit_revisions.insert(key.clone(), edit_rev);
      {
        let cur = &mut locked.store.accounts[index];
        cur.alias = updated.alias.clone();
        cur.auto_alias = updated.auto_alias;
        cur.remark = updated.remark.clone();
        cur.account_email = updated.account_email.clone();
        cur.account_email_manual = updated.account_email_manual;
        cur.proxy_url = updated.proxy_url.clone();
        cur.proxy_via_relay = updated.proxy_via_relay;
        cur.proxy_pool_id = updated.proxy_pool_id.clone();
        cur.proxy_pool_node_id = updated.proxy_pool_node_id.clone();
        cur.timezone = updated.timezone.clone();
        cur.lightweight_chat = updated.lightweight_chat;
        cur.keep_ready = updated.keep_ready;
        cur.keep_ready_updated_at_ms = updated.keep_ready_updated_at_ms;
      }
      if proxy_changed {
        self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      }
      let save_rev = self.bump_store_disk_revision();
      (next_keep_ready_gen, edit_rev, save_rev)
    };

    if let Err(err) = self.persist_store_serialized(save_rev).await {
      {
        let mut locked = self.inner.lock().await;
        if locked.account_edit_revisions.get(&key).copied() == Some(my_edit_rev) {
          if let Some(cur) = locked
            .store
            .accounts
            .iter_mut()
            .find(|a| a.provider_id == provider_id && a.uuid == uuid)
          {
            cur.alias = prev_record.alias;
            cur.auto_alias = prev_record.auto_alias;
            cur.remark = prev_record.remark;
            cur.account_email = prev_record.account_email;
            cur.account_email_manual = prev_record.account_email_manual;
            cur.proxy_url = prev_record.proxy_url;
            cur.proxy_via_relay = prev_record.proxy_via_relay;
            cur.proxy_pool_id = prev_record.proxy_pool_id;
            cur.proxy_pool_node_id = prev_record.proxy_pool_node_id;
            cur.timezone = prev_record.timezone;
            cur.lightweight_chat = prev_record.lightweight_chat;
            cur.keep_ready = prev_record.keep_ready;
            cur.keep_ready_updated_at_ms = prev_record.keep_ready_updated_at_ms;
          }
          let next_rev = my_edit_rev + 1;
          locked.account_edit_revisions.insert(key.clone(), next_rev);
          if keep_ready_changed || lightweight_changed || proxy_changed {
            let g = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
            locked.account_keep_ready_gen.insert(key.clone(), g);
          }
        }
      }
      #[cfg(desktop)]
      if needs_singbox_sync {
        let _ = crate::singbox_sidecar::sync_runtime(
          app,
          &prev_pools,
          &prev_relay,
          &prev_accounts,
        )
        .await;
      }
      return Err(err);
    }

    if meta_only_changed {
      let snap = {
        let locked = self.inner.lock().await;
        Self::snapshot_from_locked(&locked)
      };
      self.mark_store_dirty();
      drop(_proxy_guard);
      drop(_account_edit_guard);
      self.emit_snapshot(app, &snap);
      return Ok(snap);
    }

    if proxy_changed {
      if updated.proxy_pool_id.is_none() && prev_record.proxy_pool_id.is_some() {
        crate::proxy_bridge::update_account_pool_route_if_present(&uuid, "", Vec::new(), None, false, None);
      }
      #[cfg(desktop)]
      Self::collect_and_sync_all_pool_routes_awaited(&candidate_store.proxy_pools, &candidate_store.accounts).await;
      // A pool keeps its local address across node changes. Do not reuse a
      // keep-alive connection established through the previous node.
      if updated.proxy_pool_id.is_some() {
        crate::protocol_client::evict_protocol_http_client(updated_proxy.as_ref());
      }
    }

    let mut locked = self.inner.lock().await;
    let Some(index) = locked
      .store
      .accounts
      .iter()
      .position(|a| a.provider_id == provider_id && a.uuid == uuid)
    else {
      return Err("未找到匹配的账号记录".to_string());
    };
    let final_acc = locked.store.accounts[index].clone();
    let is_authed = final_acc.auth_state == AuthState::Authenticated;
    let was_active = locked.active_slot.as_ref().is_some_and(|slot| slot.account_key == key);

    #[cfg(desktop)]
    if proxy_changed && final_acc.provider_id.is_muse() {
      // Switching the pool only affects new connections. Reopen the existing
      // channel after the new account binding has been saved and applied.
      self.restart_muse_bridges_locked(app, &mut locked, [uuid.as_str()], true);
    }

    #[cfg(desktop)]
    if lightweight_changed && final_acc.lightweight_chat {
      if let Some(entry) = locked.warm_pool.remove(&key) {
        if let Some(wv) = app.get_webview(&entry.webview_label) {
          if let Ok(cur_url) = wv.url() {
            if Self::is_direct_thread_url(&provider_id, cur_url.as_str()) {
              let url_str = cur_url.to_string();
              if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
                c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
                  && c.account_uuid == uuid
              }) {
                chat.thread_url = Some(url_str);
              } else {
                locked.store.cue_direct_chats.push(CueDirectChatRecord {
                  provider_id: Some(provider_id.clone()),
                  account_uuid: uuid.clone(),
                  thread_url: Some(url_str),
                  last_remote_event_id: None,
                  active_topic_id: None,
                  active_topic_title: None,
                  archived_topics: Vec::new(),
                  messages: Vec::new(),
                });
              }
              self.schedule_debounced_store_save();
            }
          }
        }
        Self::close_warm_entry(app, entry);
      }
      if was_active && is_authed {
        Self::apply_desktop_layout_locked(app, &locked);
      }
      locked.pending_open_urls.remove(&key);
    } else if lightweight_changed && !final_acc.lightweight_chat {
      if let Some(thread_url) = locked
        .store
        .cue_direct_chats
        .iter()
        .find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
            && c.account_uuid == uuid
        })
        .and_then(|c| c.thread_url.clone())
        .filter(|tu| Self::is_direct_thread_url(&provider_id, tu))
      {
        locked.pending_open_urls.insert(key.clone(), thread_url);
      }
    }

    #[cfg(desktop)]
    if proxy_changed || timezone_changed {
      self.close_muse_network_windows_for_account(app, &key);
    }

    #[cfg(desktop)]
    if (proxy_changed || timezone_changed || (lightweight_changed && !final_acc.lightweight_chat))
      && !Self::uses_native_direct_stage(&final_acc)
    {
      locked.prewarm_failed.remove(&key);
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      if was_active {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        locked.notice = None;
        let app_data_dir = locked.app_data_dir.clone();
        let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
        drop(locked);
        drop(_proxy_guard);
        drop(_account_edit_guard);
        if final_acc.keep_ready && is_authed && final_acc.provider_id.is_muse() {
          self.spawn_single_account_keep_ready_warmup(app, final_acc.clone(), next_keep_ready_gen);
        }
        return self
          .open_desktop_session(app, final_acc, app_data_dir, next_seq, view_instance_id, false)
          .await;
      } else {
        Self::apply_desktop_layout_locked(app, &locked);
      }
    } else if proxy_changed {
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      Self::apply_desktop_layout_locked(app, &locked);
    }

    if let Some(slot) = &locked.active_slot {
      if slot.committed && slot.account_key.provider_id == provider_id && slot.account_key.uuid == uuid {
        let title = format!("{} · {}", spec.info.short_name, Self::account_display_name(&final_acc));
        #[cfg(desktop)]
        if let Some(main_win) = app.get_window("main") {
          let _ = main_win.set_title(&title);
        }
        #[cfg(mobile)]
        {
          let _ = crate::platform::mobile::update_account_title(app, slot.switch_seq, &title).await;
        }
      }
    }

    if final_acc.provider_id.is_muse() && !final_acc.keep_ready {
      crate::protocol_muse::sync_muse_priority_account_pool_key_gen(
        &uuid,
        next_keep_ready_gen,
        None,
        None,
      );
    }

    let snap = Self::snapshot_from_locked(&locked);
    drop(locked);
    self.mark_store_dirty();
    drop(_proxy_guard);
    drop(_account_edit_guard);

    if final_acc.keep_ready && (keep_ready_changed || lightweight_changed || proxy_changed) {
      self.spawn_single_account_keep_ready_warmup(app, final_acc, next_keep_ready_gen);
    } else if keep_ready_changed && !final_acc.keep_ready {
      #[cfg(desktop)]
      self.schedule_retry_waiting_keep_ready_accounts(app);
    }

    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn fetch_subscription_nodes(
    &self,
    source: &str,
  ) -> Result<Vec<SubscriptionNode>, String> {
    crate::singbox_sidecar::fetch_subscription_nodes(source).await
  }

  #[cfg(desktop)]
  fn pool_route_changed(old: &ProxyPool, new: &ProxyPool, pinned: Option<&str>) -> bool {
    if old.bypass_tun != new.bypass_tun || old.dynamic_rotating != new.dynamic_rotating {
      return true;
    }
    let Some(id) = pinned.filter(|s| !s.is_empty()) else {
      return old.proxies != new.proxies || old.subscription_nodes != new.subscription_nodes;
    };
    if let Some(address) = id.strip_prefix("manual:") {
      return old.proxies.iter().any(|p| p == address) != new.proxies.iter().any(|p| p == address);
    }
    old.subscription_nodes.iter().find(|n| n.id == id)
      != new.subscription_nodes.iter().find(|n| n.id == id)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn save_proxy_pool(
    self: &Arc<Self>,
    app: &AppHandle,
    pool_id: Option<&str>,
    raw_name: &str,
    raw_proxies: &[String],
    raw_timezone: Option<&str>,
    account_keys: &[AccountKey],
    subscription_url: Option<&str>,
    node_filter: Option<&str>,
    subscription_nodes: Option<Vec<SubscriptionNode>>,
    bypass_tun: bool,
    dynamic_rotating: bool,
  ) -> Result<ManagerSnapshot, String> {
    let name = raw_name.trim();
    if name.is_empty() {
      return Err("代理池名称不能为空".to_string());
    }
    let has_nonempty_manual = raw_proxies
      .iter()
      .any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
    let sub_nodes = subscription_nodes.unwrap_or_default();
    #[cfg(desktop)]
    let sub_nodes = {
      let mut nodes = sub_nodes;
      crate::singbox_sidecar::refresh_node_support(&mut nodes);
      nodes
    };
    let has_active_sub = sub_nodes.iter().any(|n| n.enabled);
    if !has_nonempty_manual && !has_active_sub {
      return Err("请至少输入一条有效代理地址，或拉取并勾选至少 1 个订阅节点".to_string());
    }
    let proxies = if has_nonempty_manual {
      Self::expand_proxy_pool_entries(raw_proxies)?
    } else {
      Vec::new()
    };
    let timezone = raw_timezone
      .map(platform::parse_account_timezone)
      .transpose()?
      .flatten();
    let target_set: HashSet<(ProviderId, String)> = account_keys
      .iter()
      .map(|k| (k.provider_id.clone(), k.uuid.clone()))
      .collect();
    let clean_sub_url = subscription_url
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    let clean_filter = node_filter
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    let sub_updated_ms = if !sub_nodes.is_empty() {
      Some(now_ms())
    } else {
      None
    };

    let _proxy_guard = self.proxy_config_lock.lock().await;
    let (
      resolved_id,
      pool_template,
      candidate_pools,
      candidate_relay,
      candidate_accounts,
      base_proxy_ver,
      invalid_pinned_aliases,
    ) = {
      let locked = self.inner.lock().await;
      let base_ver = self.proxy_config_version.load(Ordering::Acquire);
      let resolved_id = pool_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
      let pool = ProxyPool {
        id: resolved_id.clone(),
        name: name.to_string(),
        proxies: proxies.clone(),
        timezone: timezone.clone(),
        subscription_url: clean_sub_url.clone(),
        node_filter: clean_filter.clone(),
        subscription_nodes: sub_nodes.clone(),
        subscription_updated_at_ms: sub_updated_ms,
        bypass_tun,
        dynamic_rotating,
        updated_at_ms: now_ms(),
      };
      let mut candidate_store = locked.store.clone();
      if let Some(pos) = candidate_store.proxy_pools.iter().position(|p| p.id == resolved_id) {
        candidate_store.proxy_pools[pos] = pool.clone();
      } else {
        candidate_store.proxy_pools.push(pool.clone());
      }
      let node_exists_in_pool = |node_id: &str| -> bool {
        if let Some(raw_manual) = node_id.strip_prefix("manual:") {
          return pool.proxies.iter().any(|p| p == raw_manual);
        }
        pool.subscription_nodes.iter().any(|n| n.enabled && n.id == node_id)
      };
      let mut invalid_pinned_aliases: Vec<String> = Vec::new();
      for acc in &mut candidate_store.accounts {
        let key_tuple = (acc.provider_id.clone(), acc.uuid.clone());
        let should_bind = target_set.contains(&key_tuple);
        let was_bound = acc.proxy_pool_id.as_deref() == Some(resolved_id.as_str());
        if should_bind {
          if !was_bound {
            if cfg!(mobile) {
              Self::check_mobile_pool_route(&pool, None)?;
            }
            acc.proxy_pool_id = Some(resolved_id.clone());
            acc.proxy_pool_node_id = None;
            acc.proxy_url = None;
            if acc.timezone.is_none() {
              acc.timezone = timezone.clone();
            }
          } else if let Some(ref pinned_id) = acc.proxy_pool_node_id {
            if !node_exists_in_pool(pinned_id) {
              // Item 04: Preserve the pinned node binding instead of silently resetting to auto.
              invalid_pinned_aliases.push(acc.alias.clone());
            }
          }
        } else if was_bound {
          acc.proxy_pool_id = None;
          acc.proxy_pool_node_id = None;
        }
      }
      if candidate_store.settings.relay_proxy.enabled
        && candidate_store.settings.relay_proxy.pool_id.as_deref() == Some(resolved_id.as_str())
        && crate::singbox_sidecar::resolve_relay_outbound(
          &candidate_store.settings.relay_proxy,
          &candidate_store.proxy_pools,
        )
        .is_none()
      {
        return Err("前置中转所选节点已从该代理池移除或停用，请先更新前置中转设置".to_string());
      }
      #[cfg(desktop)]
      Self::validate_all_keep_ready_accounts(&candidate_store)?;
      (
        resolved_id,
        pool,
        candidate_store.proxy_pools,
        candidate_store.settings.relay_proxy,
        candidate_store.accounts,
        base_ver,
        invalid_pinned_aliases,
      )
    };

    #[cfg(desktop)]
    crate::singbox_sidecar::sync_runtime(
      app,
      &candidate_pools,
      &candidate_relay,
      &candidate_accounts,
    )
    .await?;
    let bypass_warning = crate::singbox_sidecar::take_last_bypass_warning();

    let mut affected_keys = Vec::new();
    #[cfg(desktop)]
    let mut changed_muse_ids = Vec::new();
    let mut final_invalid_pinned_aliases = invalid_pinned_aliases;
    let (prev_pool, prev_bindings) = {
      let mut locked = self.inner.lock().await;
      let cur_ver = self.proxy_config_version.load(Ordering::Acquire);
      let version_drifted = cur_ver != base_proxy_ver;
      let prev_pos = locked
        .store
        .proxy_pools
        .iter()
        .position(|p| p.id == resolved_id);
      let prev_pool = prev_pos.map(|pos| locked.store.proxy_pools[pos].clone());
      let prev_dynamic_rotating = prev_pool.as_ref().map(|p| p.dynamic_rotating);
      if let Some(pos) = prev_pos {
        locked.store.proxy_pools[pos] = pool_template.clone();
      } else {
        locked.store.proxy_pools.push(pool_template.clone());
      }
      let node_exists_in_pool = |node_id: &str| -> bool {
        if let Some(raw_manual) = node_id.strip_prefix("manual:") {
          return pool_template.proxies.iter().any(|p| p == raw_manual);
        }
        pool_template
          .subscription_nodes
          .iter()
          .any(|n| n.enabled && n.id == node_id)
      };
      let relay_uses_pool = locked.store.settings.relay_proxy.enabled
        && locked.store.settings.relay_proxy.pool_id.as_deref() == Some(resolved_id.as_str());
      #[cfg(desktop)]
      let relay_node = locked.store.settings.relay_proxy.node_id.clone();
      #[cfg(desktop)]
      let pool_changed = prev_pool.as_ref().is_none_or(|old| Self::pool_route_changed(old, &pool_template, None));
      let mut prev_bindings = Vec::new();
      final_invalid_pinned_aliases.clear();
      for acc in &mut locked.store.accounts {
        prev_bindings.push((
          acc.provider_id.clone(),
          acc.uuid.clone(),
          acc.proxy_pool_id.clone(),
          acc.proxy_pool_node_id.clone(),
          acc.proxy_url.clone(),
          acc.timezone.clone(),
        ));
        let key_tuple = (acc.provider_id.clone(), acc.uuid.clone());
        let should_bind = target_set.contains(&key_tuple);
        let was_bound = acc.proxy_pool_id.as_deref() == Some(resolved_id.as_str());
        let relay_uses_this_pool = acc.proxy_via_relay && relay_uses_pool;
        #[cfg(desktop)]
        if acc.provider_id.is_muse() && (was_bound || should_bind || relay_uses_this_pool) {
          let pin = if relay_uses_this_pool { relay_node.as_deref() } else { acc.proxy_pool_node_id.as_deref() };
          if was_bound != should_bind || (pool_changed && prev_pool.as_ref().is_none_or(|old| {
            pin.is_none() || Self::pool_route_changed(old, &pool_template, pin)
          })) {
            changed_muse_ids.push(acc.uuid.clone());
          }
        }
        if should_bind {
          let mut changed = false;
          if !was_bound {
            acc.proxy_pool_id = Some(resolved_id.clone());
            acc.proxy_pool_node_id = None;
            acc.proxy_url = None;
            if acc.timezone.is_none() {
              acc.timezone = timezone.clone();
            }
            changed = true;
          } else if let Some(ref pinned_id) = acc.proxy_pool_node_id {
            if !node_exists_in_pool(pinned_id) {
              final_invalid_pinned_aliases.push(acc.alias.clone());
              changed = true;
            }
          }
          if !changed && prev_dynamic_rotating.is_some_and(|prev| prev != dynamic_rotating) {
            changed = true;
          }
          if changed || prev_pool.is_some() {
            affected_keys.push(AccountKey {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
            });
          }
        } else if was_bound {
          acc.proxy_pool_id = None;
          acc.proxy_pool_node_id = None;
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        } else if relay_uses_this_pool {
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        }
      }
      #[cfg(desktop)]
      if let Err(err) = Self::validate_all_keep_ready_accounts(&locked.store) {
        let (rollback_pools, rollback_relay, rollback_accs) =
          Self::rollback_proxy_pool_save_locked(&mut locked, &resolved_id, prev_pool, prev_bindings);
        drop(locked);
        let _ = crate::singbox_sidecar::sync_runtime(app, &rollback_pools, &rollback_relay, &rollback_accs).await;
        return Err(err);
      }
      if version_drifted {
        let p = locked.store.proxy_pools.clone();
        let r = locked.store.settings.relay_proxy.clone();
        let a = locked.store.accounts.clone();
        drop(locked);
        #[cfg(desktop)]
        if let Err(err) = crate::singbox_sidecar::sync_runtime(app, &p, &r, &a).await {
          let (rollback_pools, rollback_relay, rollback_accs) = {
            let mut locked = self.inner.lock().await;
            Self::rollback_proxy_pool_save_locked(&mut locked, &resolved_id, prev_pool, prev_bindings)
          };
          let _ = crate::singbox_sidecar::sync_runtime(app, &rollback_pools, &rollback_relay, &rollback_accs).await;
          return Err(err);
        }
      }
      (prev_pool, prev_bindings)
    };

    {
      let mut locked = self.inner.lock().await;
      self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      for ak in &affected_keys {
        let rev = locked.account_edit_revisions.get(ak).copied().unwrap_or(0) + 1;
        locked.account_edit_revisions.insert(ak.clone(), rev);
        locked.muse_vm_keep_alive_state.remove(ak);
      }
      if !final_invalid_pinned_aliases.is_empty() {
        locked.notice = Some(format!(
          "以下账号固定的节点已失效或停用，已保留原绑定等待重选：{}",
          final_invalid_pinned_aliases.join("、")
        ));
      } else if let Some(warn) = bypass_warning {
        locked.notice = Some(warn);
      }
    }

    let save_rev = self.bump_store_disk_revision();
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let (rollback_pools, rollback_relay, rollback_accs) = {
        let mut locked = self.inner.lock().await;
        Self::rollback_proxy_pool_save_locked(&mut locked, &resolved_id, prev_pool, prev_bindings)
      };
      #[cfg(desktop)]
      let _ = crate::singbox_sidecar::sync_runtime(app, &rollback_pools, &rollback_relay, &rollback_accs).await;
      return Err(err);
    }

    #[cfg(desktop)]
    {
      let (pools_now, accounts_now) = {
        let locked = self.inner.lock().await;
        (locked.store.proxy_pools.clone(), locked.store.accounts.clone())
      };
      Self::collect_and_sync_all_pool_routes_awaited(&pools_now, &accounts_now).await;
    }

    #[allow(unused_mut)]
    let (rebuild_active, snap) = {
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();

      let evict_urls: Vec<Option<Url>> = affected_keys
        .iter()
        .filter_map(|k| {
          locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == k.provider_id && a.uuid == k.uuid)
        })
        .map(|a| Self::resolve_account_effective_proxy_strict(&locked.store, a).ok().flatten())
        .collect();
      for u in &evict_urls {
        crate::protocol_client::evict_protocol_http_client(u.as_ref());
      }
      #[cfg(desktop)]
      self.restart_muse_bridges_locked(app, &mut locked, changed_muse_ids.iter().map(String::as_str), true);

      #[cfg(desktop)]
      let rebuild = {
        let mut target: Option<(AccountRecord, PathBuf, u64, u64)> = None;
        let active_key_opt = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        for key in &affected_keys {
          self.close_muse_network_windows_for_account(app, key);
          locked.prewarm_failed.remove(key);
          locked.keep_ready_errors.remove(key);
          if let Some(entry) = locked.warm_pool.remove(key) {
            Self::close_warm_entry(app, entry);
          }
          if active_key_opt.as_ref() == Some(key) {
            if let Some(acc) = locked
              .store
              .accounts
              .iter()
              .find(|a| {
                a.provider_id == key.provider_id
                  && a.uuid == key.uuid
                  && !Self::uses_native_direct_stage(a)
              })
              .cloned()
            {
              let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
              let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
              let app_data_dir = locked.app_data_dir.clone();
              locked.active_slot = None;
              target = Some((acc, app_data_dir, next_seq, view_instance_id));
            }
          }
        }
        Self::apply_desktop_layout_locked(app, &locked);
        target
      };
      #[cfg(not(desktop))]
      let rebuild: Option<(AccountRecord, PathBuf, u64, u64)> = {
        let _ = app;
        None
      };

      (rebuild, Self::snapshot_from_locked(&locked))
    };

    #[cfg(desktop)]
    {
      drop(_proxy_guard);
      self.schedule_retry_waiting_keep_ready_accounts(app);
      if let Some((account, app_data_dir, next_seq, view_instance_id)) = rebuild_active {
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, view_instance_id, false)
          .await;
      }
    }
    Ok(snap)
  }

  pub async fn rotate_account_proxy_session(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let account_edit_lock = self.acquire_account_edit_lock_arc(&key);
    let _account_edit_guard = account_edit_lock.lock().await;
    let _proxy_guard = self.proxy_config_lock.lock().await;
    let next_nonce: String = Uuid::new_v4().simple().to_string().chars().take(10).collect();

    let (old_effective, prev_nonce, candidate_store, prev_pools, prev_relay, prev_accounts, uses_sb, my_edit_rev, save_rev) = {
      let mut locked = self.inner.lock().await;
      let index = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "未找到匹配的账号记录".to_string())?;
      let old_eff = Self::resolve_account_effective_proxy_strict(&locked.store, &locked.store.accounts[index])
        .ok()
        .flatten();
      let prev_nonce = locked.store.accounts[index].proxy_session_nonce.clone();
      let prev_pools = locked.store.proxy_pools.clone();
      let prev_relay = locked.store.settings.relay_proxy.clone();
      let prev_accounts = locked.store.accounts.clone();
      locked.store.accounts[index].proxy_session_nonce = Some(next_nonce.clone());
      let uses_sb = Self::account_uses_singbox_routing(&locked.store, &locked.store.accounts[index]);
      let edit_rev = locked.account_edit_revisions.get(&key).copied().unwrap_or(0) + 1;
      locked.account_edit_revisions.insert(key.clone(), edit_rev);
      locked.muse_vm_keep_alive_state.remove(&key);
      let g = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
      locked.account_keep_ready_gen.insert(key.clone(), g);
      self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      let rev = self.bump_store_disk_revision();
      (
        old_eff,
        prev_nonce,
        locked.store.clone(),
        prev_pools,
        prev_relay,
        prev_accounts,
        uses_sb,
        edit_rev,
        rev,
      )
    };
    #[cfg(not(desktop))]
    let _ = (&prev_pools, &prev_relay, &prev_accounts, uses_sb);

    #[cfg(desktop)]
    if uses_sb {
      if let Err(err) = crate::singbox_sidecar::sync_runtime(
        app,
        &candidate_store.proxy_pools,
        &candidate_store.settings.relay_proxy,
        &candidate_store.accounts,
      )
      .await
      {
        let mut locked = self.inner.lock().await;
        if locked.account_edit_revisions.get(&key).copied() == Some(my_edit_rev) {
          if let Some(cur) = locked
            .store
            .accounts
            .iter_mut()
            .find(|a| a.provider_id == provider_id && a.uuid == uuid)
          {
            cur.proxy_session_nonce = prev_nonce;
          }
          locked.account_edit_revisions.insert(key.clone(), my_edit_rev + 1);
        }
        return Err(err);
      }
    }

    if let Err(err) = self.persist_store_serialized(save_rev).await {
      {
        let mut locked = self.inner.lock().await;
        if locked.account_edit_revisions.get(&key).copied() == Some(my_edit_rev) {
          if let Some(cur) = locked
            .store
            .accounts
            .iter_mut()
            .find(|a| a.provider_id == provider_id && a.uuid == uuid)
          {
            cur.proxy_session_nonce = prev_nonce;
          }
          locked.account_edit_revisions.insert(key.clone(), my_edit_rev + 1);
        }
      }
      #[cfg(desktop)]
      if uses_sb {
        let _ = crate::singbox_sidecar::sync_runtime(app, &prev_pools, &prev_relay, &prev_accounts).await;
      }
      return Err(err);
    }

    #[cfg(desktop)]
    {
      Self::collect_and_sync_all_pool_routes_awaited(
        &candidate_store.proxy_pools,
        &candidate_store.accounts,
      )
      .await;
    }

    let mut locked = self.inner.lock().await;
    self.mark_store_dirty();
    let index = locked
      .store
      .accounts
      .iter()
      .position(|a| a.provider_id == provider_id && a.uuid == uuid)
      .ok_or_else(|| "未找到匹配的账号记录".to_string())?;
    let alias = locked.store.accounts[index].alias.clone();

    crate::protocol_client::evict_protocol_http_client(old_effective.as_ref());
    if let Ok(Some(new_eff)) =
      Self::resolve_account_effective_proxy_strict(&locked.store, &locked.store.accounts[index])
    {
      crate::protocol_client::evict_protocol_http_client(Some(&new_eff));
    }

    let notice_text = format!("已为「{alias}」刷新代理会话 IP");
    let current_kr_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0);
    let final_acc = locked.store.accounts[index].clone();

    #[cfg(desktop)]
    {
      if final_acc.provider_id.is_muse() {
        self.restart_muse_bridges_locked(app, &mut locked, [uuid.as_str()], true);
      }
      let native_stage = Self::uses_native_direct_stage(&final_acc);
      let was_active = locked
        .active_slot
        .as_ref()
        .is_some_and(|slot| slot.account_key == key);
      locked.prewarm_failed.remove(&key);
      self.close_muse_network_windows_for_account(app, &key);
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      if was_active && !native_stage {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        locked.notice = Some(notice_text);
        let app_data_dir = locked.app_data_dir.clone();
        let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
        drop(locked);
        drop(_proxy_guard);
        drop(_account_edit_guard);
        return self
          .open_desktop_session(app, final_acc, app_data_dir, next_seq, view_instance_id, false)
          .await;
      }
      Self::apply_desktop_layout_locked(app, &locked);
    }
    #[cfg(not(desktop))]
    let _ = (&key, app);

    locked.notice = Some(notice_text);
    let snap = Self::snapshot_from_locked(&locked);
    drop(locked);
    self.mark_store_dirty();
    drop(_proxy_guard);
    drop(_account_edit_guard);
    if final_acc.keep_ready {
      self.spawn_single_account_keep_ready_warmup(app, final_acc, current_kr_gen);
    }
    Ok(snap)
  }

  pub async fn delete_proxy_pool(
    self: &Arc<Self>,
    app: &AppHandle,
    pool_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let _proxy_guard = self.proxy_config_lock.lock().await;
    let (candidate_pools, candidate_relay, candidate_accounts) = {
      let locked = self.inner.lock().await;
      let mut candidate_store = locked.store.clone();
      candidate_store.proxy_pools.retain(|p| p.id != pool_id);
      if candidate_store.settings.relay_proxy.pool_id.as_deref() == Some(pool_id) {
        candidate_store.settings.relay_proxy.pool_id = None;
        candidate_store.settings.relay_proxy.node_id = None;
        if candidate_store
          .settings
          .relay_proxy
          .manual_url
          .as_deref()
          .is_none_or(|s| s.trim().is_empty())
        {
          candidate_store.settings.relay_proxy.enabled = false;
        }
      }
      for acc in &mut candidate_store.accounts {
        if acc.proxy_pool_id.as_deref() == Some(pool_id) {
          acc.proxy_pool_id = None;
          acc.proxy_pool_node_id = None;
        }
      }
      #[cfg(desktop)]
      Self::validate_all_keep_ready_accounts(&candidate_store)?;
      (
        candidate_store.proxy_pools,
        candidate_store.settings.relay_proxy,
        candidate_store.accounts,
      )
    };

    #[cfg(desktop)]
    crate::singbox_sidecar::sync_runtime(
      app,
      &candidate_pools,
      &candidate_relay,
      &candidate_accounts,
    )
    .await?;
    let bypass_warning = crate::singbox_sidecar::take_last_bypass_warning();

    let (prev_pools, prev_relay, prev_accounts, affected_keys, save_rev) = {
      let mut locked = self.inner.lock().await;
      let prev_pools = locked.store.proxy_pools.clone();
      let prev_relay = locked.store.settings.relay_proxy.clone();
      let prev_accounts = locked.store.accounts.clone();
      locked.store.proxy_pools.retain(|p| p.id != pool_id);
      let relay_removed = prev_relay.enabled && prev_relay.pool_id.as_deref() == Some(pool_id);
      if locked.store.settings.relay_proxy.pool_id.as_deref() == Some(pool_id) {
        locked.store.settings.relay_proxy.pool_id = None;
        locked.store.settings.relay_proxy.node_id = None;
        if locked
          .store
          .settings
          .relay_proxy
          .manual_url
          .as_deref()
          .is_none_or(|s| s.trim().is_empty())
        {
          locked.store.settings.relay_proxy.enabled = false;
        }
      }
      let mut affected_keys = Vec::new();
      for acc in &mut locked.store.accounts {
        if acc.proxy_pool_id.as_deref() == Some(pool_id) {
          acc.proxy_pool_id = None;
          acc.proxy_pool_node_id = None;
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        } else if relay_removed && acc.proxy_via_relay {
          affected_keys.push(AccountKey {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
          });
        }
      }
      for ak in &affected_keys {
        let rev = locked.account_edit_revisions.get(ak).copied().unwrap_or(0) + 1;
        locked.account_edit_revisions.insert(ak.clone(), rev);
        locked.muse_vm_keep_alive_state.remove(ak);
      }
      if let Some(warn) = bypass_warning {
        locked.notice = Some(warn);
      }
      self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      let rev = self.bump_store_disk_revision();
      (prev_pools, prev_relay, prev_accounts, affected_keys, rev)
    };

    if let Err(err) = self.persist_store_serialized(save_rev).await {
      {
        let mut locked = self.inner.lock().await;
        locked.store.proxy_pools = prev_pools.clone();
        locked.store.settings.relay_proxy = prev_relay.clone();
        locked.store.accounts = prev_accounts.clone();
      }
      #[cfg(desktop)]
      let _ = crate::singbox_sidecar::sync_runtime(app, &prev_pools, &prev_relay, &prev_accounts).await;
      return Err(err);
    }

    #[cfg(desktop)]
    {
      let (pools_now, accounts_now) = {
        let locked = self.inner.lock().await;
        (locked.store.proxy_pools.clone(), locked.store.accounts.clone())
      };
      Self::collect_and_sync_all_pool_routes_awaited(&pools_now, &accounts_now).await;
    }

    let (rebuild_active, snap) = {
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      #[cfg(desktop)]
      let rebuild = {
        let ids = affected_keys.iter().filter(|key| key.provider_id.is_muse()).map(|key| key.uuid.as_str());
        self.restart_muse_bridges_locked(app, &mut locked, ids, true);
        let mut target: Option<(AccountRecord, PathBuf, u64, u64)> = None;
        let active_key_opt = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        for key in &affected_keys {
          self.close_muse_network_windows_for_account(app, key);
          locked.prewarm_failed.remove(key);
          locked.keep_ready_errors.remove(key);
          if let Some(entry) = locked.warm_pool.remove(key) {
            Self::close_warm_entry(app, entry);
          }
          if active_key_opt.as_ref() == Some(key) {
            if let Some(acc) = locked
              .store
              .accounts
              .iter()
              .find(|a| {
                a.provider_id == key.provider_id
                  && a.uuid == key.uuid
                  && !Self::uses_native_direct_stage(a)
              })
              .cloned()
            {
              let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
              let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
              let app_data_dir = locked.app_data_dir.clone();
              locked.active_slot = None;
              target = Some((acc, app_data_dir, next_seq, view_instance_id));
            }
          }
        }
        Self::apply_desktop_layout_locked(app, &locked);
        target
      };
      #[cfg(not(desktop))]
      let rebuild: Option<(AccountRecord, PathBuf, u64, u64)> = {
        let _ = (app, &affected_keys);
        None
      };
      (rebuild, Self::snapshot_from_locked(&locked))
    };

    #[cfg(desktop)]
    {
      drop(_proxy_guard);
      self.schedule_retry_waiting_keep_ready_accounts(app);
      if let Some((account, app_data_dir, next_seq, view_instance_id)) = rebuild_active {
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, view_instance_id, false)
          .await;
      }
    }
    Ok(snap)
  }

  pub async fn update_relay_proxy_settings(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
    pool_id: Option<&str>,
    node_id: Option<&str>,
    manual_url: Option<&str>,
    bypass_tun: Option<bool>,
  ) -> Result<ManagerSnapshot, String> {
    let clean_pool_id = pool_id
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string);
    let clean_node_id = if clean_pool_id.is_some() {
      node_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
    } else {
      None
    };
    let clean_manual_url = if let Some(raw) = manual_url.map(str::trim).filter(|s| !s.is_empty()) {
      let parsed = platform::parse_account_proxy(raw)
        .map_err(|e| redact_proxy_credentials_in_text(&e))?
        .ok_or_else(|| "前置线路代理地址无效".to_string())?;
      Some(platform::format_account_proxy(&parsed))
    } else {
      None
    };

    if enabled && clean_pool_id.is_none() && clean_manual_url.is_none() {
      return Err("启用前置线路中转时，请选择代理池节点或填写有效代理地址".to_string());
    }

    let _proxy_guard = self.proxy_config_lock.lock().await;
    let (next_cfg, candidate_pools, candidate_accounts) = {
      let locked = self.inner.lock().await;
      if let Some(ref pid) = clean_pool_id {
        if !locked.store.proxy_pools.iter().any(|p| &p.id == pid) {
          return Err("所选前置代理池不存在".to_string());
        }
      }
      let next_bypass = bypass_tun.unwrap_or(locked.store.settings.relay_proxy.bypass_tun);
      let next_cfg = crate::storage::RelayProxyConfig {
        enabled,
        pool_id: clean_pool_id,
        node_id: clean_node_id,
        manual_url: clean_manual_url,
        bypass_tun: next_bypass,
      };
      if enabled
        && crate::singbox_sidecar::resolve_relay_outbound(&next_cfg, &locked.store.proxy_pools)
          .is_none()
      {
        return Err("所选前置线路节点无效或当前代理池暂无可用节点".to_string());
      }
      (
        next_cfg,
        locked.store.proxy_pools.clone(),
        locked.store.accounts.clone(),
      )
    };

    #[cfg(desktop)]
    crate::singbox_sidecar::sync_runtime(app, &candidate_pools, &next_cfg, &candidate_accounts)
      .await?;
    let bypass_warning = crate::singbox_sidecar::take_last_bypass_warning();

    let (prev_cfg, prev_pools, prev_accounts, save_rev) = {
      let mut locked = self.inner.lock().await;
      let prev_cfg = locked.store.settings.relay_proxy.clone();
      locked.store.settings.relay_proxy = next_cfg;
      let relay_keys: Vec<AccountKey> = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.proxy_via_relay)
        .map(|acc| AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        })
        .collect();
      for ak in relay_keys {
        locked.muse_vm_keep_alive_state.remove(&ak);
      }
      self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      let rev = self.bump_store_disk_revision();
      (
        prev_cfg,
        locked.store.proxy_pools.clone(),
        locked.store.accounts.clone(),
        rev,
      )
    };

    if let Err(err) = self.persist_store_serialized(save_rev).await {
      {
        let mut locked = self.inner.lock().await;
        locked.store.settings.relay_proxy = prev_cfg.clone();
      }
      #[cfg(desktop)]
      let _ = crate::singbox_sidecar::sync_runtime(app, &prev_pools, &prev_cfg, &prev_accounts).await;
      return Err(err);
    }

    #[cfg(desktop)]
    {
      let (pools_now, accounts_now) = {
        let locked = self.inner.lock().await;
        (locked.store.proxy_pools.clone(), locked.store.accounts.clone())
      };
      Self::collect_and_sync_all_pool_routes_awaited(&pools_now, &accounts_now).await;
    }

    let (rebuild_active, snap) = {
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      let affected_keys: Vec<AccountKey> = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.proxy_via_relay)
        .map(|a| AccountKey {
          provider_id: a.provider_id.clone(),
          uuid: a.uuid.clone(),
        })
        .collect();
      for key in &affected_keys {
        if let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          if let Ok(Some(eff)) = Self::resolve_account_effective_proxy_strict(&locked.store, acc) {
            crate::protocol_client::evict_protocol_http_client(Some(&eff));
          }
        }
      }
      #[cfg(desktop)]
      let rebuild = {
        if prev_cfg != locked.store.settings.relay_proxy {
          let ids = affected_keys.iter().filter(|key| key.provider_id.is_muse()).map(|key| key.uuid.as_str());
          self.restart_muse_bridges_locked(app, &mut locked, ids, true);
        }
        let mut target: Option<(AccountRecord, PathBuf, u64, u64)> = None;
        let active_key_opt = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        for key in &affected_keys {
          self.close_muse_network_windows_for_account(app, key);
          locked.prewarm_failed.remove(key);
          locked.keep_ready_errors.remove(key);
          if let Some(entry) = locked.warm_pool.remove(key) {
            Self::close_warm_entry(app, entry);
          }
          if active_key_opt.as_ref() == Some(key) {
            if let Some(acc) = locked
              .store
              .accounts
              .iter()
              .find(|a| {
                a.provider_id == key.provider_id
                  && a.uuid == key.uuid
                  && !Self::uses_native_direct_stage(a)
              })
              .cloned()
            {
              let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
              let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
              let app_data_dir = locked.app_data_dir.clone();
              locked.active_slot = None;
              target = Some((acc, app_data_dir, next_seq, view_instance_id));
            }
          }
        }
        Self::apply_desktop_layout_locked(app, &locked);
        target
      };
      #[cfg(not(desktop))]
      let rebuild: Option<(AccountRecord, PathBuf, u64, u64)> = None;
      locked.notice = Some(if let Some(warn) = bypass_warning {
        warn
      } else if enabled {
        "已保存并启用全局前置线路中转代理".to_string()
      } else {
        "已关闭全局前置线路中转代理".to_string()
      });
      (rebuild, Self::snapshot_from_locked(&locked))
    };

    #[cfg(desktop)]
    {
      drop(_proxy_guard);
      self.schedule_retry_waiting_keep_ready_accounts(app);
      if let Some((account, app_data_dir, next_seq, view_instance_id)) = rebuild_active {
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, view_instance_id, false)
          .await;
      }
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn test_proxy_pool(
    &self,
    _app: &AppHandle,
    raw_provider: &str,
    raw_proxies: &[String],
    subscription_nodes: Option<Vec<SubscriptionNode>>,
    bypass_tun: bool,
    on_progress: Option<tauri::ipc::Channel<ProxyPoolProbeProgress>>,
  ) -> Result<Vec<ProxyPoolNodeTestResult>, String> {
    // A pool test may start temporary proxy cores. Limit the
    // number of whole-pool tests so opening the route picker cannot create a
    // process storm, while still allowing two independent pools to progress.
    let _pool_test_permit = tokio::time::timeout(
      std::time::Duration::from_secs(20), self.proxy_pool_test_semaphore.acquire(),
    )
    .await
    .map_err(|_| "代理池测速排队超时，请稍后重试".to_string())?
    .map_err(|_| "代理池测速调度器已关闭".to_string())?;
    let report = |node_id: Option<&str>, manual_index, outcome: &Result<(u64, String, bool), String>| {
      let Some(channel) = &on_progress else { return };
      let (latency_ms, target_blocked, timed_out) = match outcome {
        Ok((ms, _, blocked)) => (*ms, *blocked, false),
        Err(err) => (0, false, err.contains("超时") || err.contains("timeout")),
      };
      let _ = channel.send(ProxyPoolProbeProgress {
        node_id: node_id.map(str::to_owned), manual_index, latency_ms, target_blocked, timed_out,
      });
    };
    let has_nonempty_manual = raw_proxies
      .iter()
      .any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
    let sub_nodes = subscription_nodes.unwrap_or_default();
    let has_active_sub = sub_nodes.iter().any(|n| n.enabled);
    if cfg!(mobile) && has_active_sub {
      return Err("订阅节点仅支持桌面端，请在账号设置中选择手动代理或明确选择直连".into());
    }
    if !has_nonempty_manual && !has_active_sub {
      return Err("请至少输入一条有效代理地址或勾选至少 1 个订阅节点".to_string());
    }
    let proxies = if has_nonempty_manual {
      Self::expand_proxy_pool_entries(raw_proxies)?
    } else {
      Vec::new()
    };
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let pid_str = provider_id.as_str().to_string();
    let mut results = Vec::with_capacity(proxies.len() + sub_nodes.len());
    // Cap the number of temporary listeners as well as the active probes.
    for chunk in proxies.chunks(48) {
      use futures_util::{stream, StreamExt};
      let resolved: Vec<_> = chunk.iter().map(|proxy| {
        platform::resolve_proxy_url_template(proxy, &pid_str, "probe000", Some("probe"))
      }).collect();
      let base = results.len();
      let report_manual = |index, outcome| {
        report(None, Some(base + index), &outcome);
        (index, outcome)
      };
      #[cfg(desktop)]
      let mut tests = {
        use crate::singbox_sidecar::mihomo_delay;
        let bridges: Vec<_> = resolved.into_iter().map(|raw| {
          let url = platform::parse_account_proxy(&raw)?
            .ok_or_else(|| "代理地址无效".to_string())?;
          crate::proxy_bridge::open_ephemeral_http_bridge(&url)
        }).collect();
        let ports: Vec<_> = bridges.iter().filter_map(|b| b.as_ref().ok()?.url().port()).collect();
        let batch = if ports.is_empty() { None } else { mihomo_delay::Batch::start(&ports).await.ok() };
        let client = batch.as_ref().map(mihomo_delay::Batch::client);
        stream::iter(bridges.into_iter().enumerate()).map(|(index, bridge)| {
          let client = client.clone();
          async move {
            let result = async {
              let guard = bridge?;
              let port = guard.url().port().ok_or("本地测速端口无效")?;
              mihomo_delay::measure(client.as_ref(), port, std::time::Duration::from_secs(6)).await
            }.await;
            report_manual(index, result)
          }
        }).buffer_unordered(6).collect::<Vec<_>>().await
      };
      #[cfg(not(desktop))]
      let mut tests = stream::iter(resolved.into_iter().enumerate()).map(|(index, raw)| async move {
        let result = platform::test_proxy_node_latency(&raw).await.and_then(|res| {
          if res.ok || res.target_blocked {
            Ok((res.latency_ms, res.message, res.target_blocked))
          } else {
            Err(res.message)
          }
        });
        report_manual(index, result)
      }).buffer_unordered(6).collect::<Vec<_>>().await;
      tests.sort_unstable_by_key(|(index, _)| *index);
      for (index, outcome) in tests {
        let proxy = &chunk[index];
        let (latency_ms, message, target_blocked) = outcome.unwrap_or_else(|err| {
          (0, redact_proxy_credentials_in_text(&err), false)
        });
        results.push(ProxyPoolNodeTestResult {
          node_id: None,
          proxy: proxy.clone(),
          ok: latency_ms > 0 && !target_blocked,
          latency_ms,
          target_blocked,
          message,
        });
      }
    }

    #[cfg(desktop)]
    if has_active_sub {
      let sub_res = crate::singbox_sidecar::test_subscription_nodes_temp(
        &sub_nodes, bypass_tun, &|id, result| report(Some(id), None, result),
      ).await?;
      for (node_id, label, outcome) in sub_res {
        match outcome {
          Ok((ms, msg, target_blocked)) => results.push(ProxyPoolNodeTestResult {
            node_id: Some(node_id),
            proxy: label,
            ok: !target_blocked,
            latency_ms: ms,
            target_blocked,
            message: msg,
          }),
          Err(err) => results.push(ProxyPoolNodeTestResult {
            node_id: Some(node_id),
            proxy: label,
            ok: false,
            latency_ms: 0,
            target_blocked: false,
            message: err,
          }),
        }
      }
    }
    #[cfg(not(desktop))]
    let _ = bypass_tun;

    Ok(results)
  }

  pub(crate) fn plan_account_proxy_health_probes(
    accounts: &[AccountRecord],
    pools: &[ProxyPool],
    sb_nodes_by_pool: &HashMap<String, Vec<(String, String, String)>>,
    relay_enabled: bool,
    chained_by_uuid: &HashMap<String, String>,
    active_urls_by_uuid: &HashMap<String, String>,
  ) -> (Vec<PlannedAccountProxyProbe>, Vec<String>) {
    let mut seen_proxies: HashSet<String> = HashSet::new();
    let mut unique_proxies: Vec<String> = Vec::new();
    let mut push_unique = |proxy: &str| {
      if !proxy.trim().is_empty() && seen_proxies.insert(proxy.to_string()) {
        unique_proxies.push(proxy.to_string());
      }
    };

    let mut planned = Vec::with_capacity(accounts.len());
    for acc in accounts {
      if let Some(pid) = acc.proxy_pool_id.as_deref() {
        if let Some(pool) = pools.iter().find(|p| p.id == pid) {
          let sb_nodes = sb_nodes_by_pool
            .get(&pool.id)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
          let mut ordered: Vec<(String, String, String)> =
            Vec::with_capacity(pool.proxies.len() + sb_nodes.len());
          for p in &pool.proxies {
            let resolved_p = platform::resolve_proxy_url_template_with_session(
              p,
              acc.provider_id.as_str(),
              &acc.uuid,
              Some(&acc.alias),
              acc.proxy_session_nonce.as_deref(),
              true,
            );
            ordered.push((format!("manual:{p}"), sanitize_proxy_display(p), resolved_p));
          }
          let inactive = Self::inactive_subscription_ids(pool);
          for (nid, nname, nurl) in sb_nodes {
            if !inactive.contains(nid.as_str()) {
              ordered.push((nid.clone(), nname.clone(), nurl.clone()));
            }
          }
          let total_nodes = ordered.len();
          let clean_pref = acc
            .proxy_pool_node_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
          if let Some(pref) = clean_pref {
            if let Some(idx) = ordered.iter().position(|(id, _, _)| id == pref) {
              let label = format!("{} · {} (固定)", pool.name, ordered[idx].1);
              let primary = ordered[idx].2.clone();
              push_unique(&primary);
              planned.push(PlannedAccountProxyProbe {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
                target: PlannedProxyTarget::Pool {
                  pool_name: pool.name.clone(),
                  total_nodes,
                  route_label: Some(label),
                  primary_url: Some(primary.clone()),
                  fallback_url: None,
                  probe_urls: vec![primary],
                },
              });
            } else {
              let node = pool.subscription_nodes.iter().find(|n| n.id == pref);
              let pref_display = pref
                .strip_prefix("manual:")
                .map(sanitize_proxy_display)
                .or_else(|| node.map(|n| n.name.clone()))
                .unwrap_or_else(|| pref.to_string());
              let reason = node.and_then(|n| n.unsupported.as_deref())
                .unwrap_or("已失效或被停用，请重新选择节点");
              planned.push(PlannedAccountProxyProbe {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
                target: PlannedProxyTarget::Unready {
                  message: format!(
                    "代理池「{}」中固定节点「{pref_display}」{reason}",
                    pool.name
                  ),
                  route_label: Some(format!("{} · 固定节点已失效", pool.name)),
                },
              });
            }
          } else if ordered.is_empty() {
            planned.push(PlannedAccountProxyProbe {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
              target: PlannedProxyTarget::Pool {
                pool_name: pool.name.clone(),
                total_nodes: 0,
                route_label: None,
                primary_url: None,
                fallback_url: None,
                probe_urls: Vec::new(),
              },
            });
          } else {
            let expected_idx = crate::proxy_bridge::hash_pool_node_index(&acc.uuid, ordered.len());
            let live_idx = active_urls_by_uuid
              .get(&acc.uuid)
              .and_then(|live_url| {
                // Manual URLs are stored without a slash; the live URL is canonical.
                let parsed = Url::parse(live_url).ok();
                ordered.iter().position(|(_, _, u)| u == live_url ||
                  parsed.as_ref().is_some_and(|live| Url::parse(u).as_ref().ok() == Some(live)))
              });
            let idx = live_idx.unwrap_or(expected_idx);
            let mode_tag = if pool.dynamic_rotating {
              "动态轮换"
            } else if live_idx.is_some() {
              "当前生效"
            } else {
              "自动"
            };
            let label = format!("{} · {} ({mode_tag})", pool.name, ordered[idx].1);
            let sample_cap = ordered.len().min(6);
            let mut probe_urls = Vec::with_capacity(sample_cap);
            for offset in 0..sample_cap {
              let cand = ordered[(idx + offset) % ordered.len()].2.clone();
              if !probe_urls.contains(&cand) {
                probe_urls.push(cand);
              }
            }
            let primary = probe_urls.first().cloned();
            let fallback = probe_urls.get(1).cloned();
            if let Some(ref p) = primary {
              push_unique(p);
            }
            planned.push(PlannedAccountProxyProbe {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
              target: PlannedProxyTarget::Pool {
                pool_name: pool.name.clone(),
                total_nodes,
                route_label: Some(label),
                primary_url: primary,
                fallback_url: fallback,
                probe_urls,
              },
            });
          }
          continue;
        }
        planned.push(PlannedAccountProxyProbe {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
          target: PlannedProxyTarget::Unready {
            message: "账号绑定的代理池不存在，已阻止直连".into(),
            route_label: Some("代理池不可用".into()),
          },
        });
        continue;
      }

      if let Some(raw_proxy) = acc
        .proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        if acc.proxy_via_relay {
          if !relay_enabled {
            planned.push(PlannedAccountProxyProbe {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
              target: PlannedProxyTarget::Unready {
                message: "待配置全局前置代理（当前未启用或未找到可用的全局前置线路）".to_string(),
                route_label: Some(format!("待配置前置 · {}", sanitize_proxy_display(raw_proxy))),
              },
            });
          } else if let Some(chained_url) = chained_by_uuid.get(&acc.uuid) {
            push_unique(chained_url);
            planned.push(PlannedAccountProxyProbe {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
              target: PlannedProxyTarget::Single {
                resolved: chained_url.clone(),
                route_label: Some(format!("经前置中转 · {}", sanitize_proxy_display(raw_proxy))),
              },
            });
          } else {
            planned.push(PlannedAccountProxyProbe {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
              target: PlannedProxyTarget::Unready {
                message: "前置中转代理未就绪或不可达".to_string(),
                route_label: Some(format!("经前置中转 · {}", sanitize_proxy_display(raw_proxy))),
              },
            });
          }
          continue;
        }
        let resolved_single = platform::resolve_proxy_url_template_with_session(
          raw_proxy,
          acc.provider_id.as_str(),
          &acc.uuid,
          Some(&acc.alias),
          acc.proxy_session_nonce.as_deref(),
          true,
        );
        push_unique(&resolved_single);
        planned.push(PlannedAccountProxyProbe {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
          target: PlannedProxyTarget::Single {
            resolved: resolved_single,
            route_label: Some(sanitize_proxy_display(raw_proxy)),
          },
        });
      } else {
        planned.push(PlannedAccountProxyProbe {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
          target: PlannedProxyTarget::None,
        });
      }
    }

    (planned, unique_proxies)
  }

  pub async fn check_accounts_proxy_health(
    &self,
    raw_provider: &str,
    account_uuid: Option<&str>,
    verify_direct: bool,
  ) -> Result<Vec<AccountProxyHealthResult>, String> {
    use futures_util::stream::{self, StreamExt};

    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    let entry_url = spec.info.entry_url;

    let (accounts, pools, needs_singbox, relay_enabled, version) = {
      let locked = self.inner.lock().await;
      let accs = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.provider_id == provider_id && account_uuid.is_none_or(|id| id == a.uuid))
        .cloned()
        .collect::<Vec<_>>();
      let pools = locked.store.proxy_pools.iter()
        .filter(|p| account_uuid.is_none() || accs.iter().any(|a| a.proxy_pool_id.as_ref() == Some(&p.id)))
        .cloned().collect::<Vec<_>>();
      let relay_on = locked.store.settings.relay_proxy.enabled;
      let needs_sb = cfg!(desktop) && accs.iter().any(|acc| {
        (acc.proxy_via_relay && relay_on)
          || acc.proxy_pool_id.as_deref().is_some_and(|pid| {
            pools.iter().any(|p| {
              p.id == pid && p.subscription_nodes.iter().any(|n| n.enabled)
            })
          })
      });
      (accs, pools, needs_sb, relay_on, self.proxy_config_version.load(Ordering::Acquire))
    };

    if needs_singbox && !self.singbox_ready.load(Ordering::Acquire) {
      for _ in 0..40 {
        if self.singbox_ready.load(Ordering::Acquire) {
          break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
      }
    }

    if self.proxy_config_version.load(Ordering::Acquire) != version {
      return Ok(Vec::new());
    }
    let mut sb_nodes_by_pool: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
    let mut chained_by_uuid: HashMap<String, String> = HashMap::new();
    let mut active_urls_by_uuid: HashMap<String, String> = HashMap::new();
    for acc in &accounts {
      if let Some(pid) = acc.proxy_pool_id.as_deref() {
        if !sb_nodes_by_pool.contains_key(pid) {
          let nodes = pools.iter().find(|pool| pool.id == *pid)
            .map(Self::runnable_pool_nodes).unwrap_or_default()
            .into_iter()
            .map(|n| (n.node_id, n.name, n.url.to_string()))
            .collect();
          sb_nodes_by_pool.insert(pid.to_string(), nodes);
        }
        if let Some(active_u) = crate::proxy_bridge::get_account_active_pool_proxy(&acc.uuid) {
          active_urls_by_uuid.insert(acc.uuid.clone(), active_u.to_string());
        }
      } else if acc.proxy_via_relay && relay_enabled {
        if let Some(chained) = crate::singbox_sidecar::get_chained_account_proxy(&acc.uuid) {
          chained_by_uuid.insert(acc.uuid.clone(), chained.to_string());
        }
      }
    }

    let (planned, unique_proxies) = Self::plan_account_proxy_health_probes(
      &accounts,
      &pools,
      &sb_nodes_by_pool,
      relay_enabled,
      &chained_by_uuid,
      &active_urls_by_uuid,
    );
    let mut tickets: HashMap<String, Vec<crate::proxy_bridge::automatic::Ticket>> = HashMap::new();
    for item in &planned {
      if let PlannedProxyTarget::Pool { primary_url: Some(url), .. } = &item.target {
        if let Some(ticket) = crate::proxy_bridge::automatic::Ticket::capture(&item.uuid, &entry_url, url, false) {
          tickets.entry(url.clone()).or_default().push(ticket);
        }
      }
    }
    let result_map: HashMap<String, (bool, Option<u64>, String, bool)> = stream::iter(unique_proxies)
      .map(|proxy| {
        let target = entry_url.clone();
        let observers = tickets.remove(&proxy).unwrap_or_default();
        async move {
          let _batch = if account_uuid.is_none() {
            crate::proxy_bridge::automatic::BATCH_SLOTS.acquire().await.ok()
          } else {
            None
          };
          let _slot = crate::proxy_bridge::automatic::PROBE_SLOTS.acquire().await.ok();
          if self.proxy_config_version.load(Ordering::Acquire) != version {
            return (proxy, (false, None, "线路已变更".into(), false));
          }
          let result = platform::test_account_proxy(&target, &proxy).await;
          if self.proxy_config_version.load(Ordering::Acquire) == version {
            for observer in observers {
              observer.finish(result.as_ref().ok()).await;
            }
          }
          let res = match result {
            Ok(r) => (r.ok, Some(r.latency_ms), redact_proxy_credentials_in_text(&r.message), r.target_blocked),
            Err(e) => (false, None, redact_proxy_credentials_in_text(&e), false),
          };
          (proxy, res)
        }
      })
      .buffer_unordered(4)
      .collect()
      .await;

    if self.proxy_config_version.load(Ordering::Acquire) != version {
      return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(planned.len());
    for item in planned {
      match item.target {
        PlannedProxyTarget::Pool { pool_name, total_nodes, route_label, probe_urls, .. } => {
          // Only the active endpoint can answer an account health check. Backup
          // samples are for selection and never turn a failed active route green.
          let (ok, latency_ms, detail, target_blocked) = probe_urls.first()
            .and_then(|url| result_map.get(url)).cloned()
            .unwrap_or((false, None, "当前节点未就绪".to_string(), false));
          let message = if total_nodes == 0 {
            format!("代理池「{pool_name}」暂无可用节点")
          } else {
            format!("[{}] {detail}", route_label.as_deref().unwrap_or(&pool_name))
          };
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: true,
            ok,
            latency_ms,
            target_blocked,
            message,
            route_label,
          });
        }
        PlannedProxyTarget::Single {
          resolved,
          route_label,
        } => {
          let (ok, latency_ms, message, target_blocked) = result_map
            .get(&resolved)
            .cloned()
            .unwrap_or((false, None, "未检测到代理状态".to_string(), false));
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: true,
            ok,
            latency_ms,
            target_blocked,
            message,
            route_label,
          });
        }
        PlannedProxyTarget::Unready {
          message,
          route_label,
        } => {
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: true,
            ok: false,
            latency_ms: None,
            target_blocked: false,
            message,
            route_label,
          });
        }
        PlannedProxyTarget::None => {
          if verify_direct && account_uuid.is_some() && accounts.iter().any(|a| {
            a.uuid == item.uuid && a.proxy_pool_id.is_none() && a.proxy_url.is_none() && !a.proxy_via_relay
          }) {
            let (ok, latency_ms, message, target_blocked) = match platform::test_account_proxy(&entry_url, "").await {
              Ok(r) => (r.ok, Some(r.latency_ms), r.message, r.target_blocked),
              Err(e) => (false, None, e, false),
            };
            out.push(AccountProxyHealthResult {
              provider_id: item.provider_id,
              uuid: item.uuid,
              configured: false,
              ok,
              latency_ms,
              target_blocked,
              message: redact_proxy_credentials_in_text(&message),
              route_label: None,
            });
            continue;
          }
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: false,
            ok: true,
            latency_ms: None,
            target_blocked: false,
            message: "未配置独立代理（使用系统网络）".to_string(),
            route_label: None,
          });
        }
      }
    }
    Ok(out)
  }

  pub async fn copy_account_cookie(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<(), String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid,
    };
    let locked = self.inner.lock().await;
    if !locked.conflicts.is_empty() {
      return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
    }
    if locked.store.profile_cleanup_pending(&key)
      || !locked.store.accounts.iter().any(|account| {
        account.provider_id == key.provider_id && account.uuid == key.uuid
      })
    {
      return Err("账号归属核对失败，未找到可用的账号".to_string());
    }
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    if !spec.info.enabled {
      return Err("该服务尚未开放应用内嵌".to_string());
    }
    let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;

    #[cfg(target_os = "macos")]
    {
      drop(locked);
      let uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      let specs =
        platform::read_macos_cookie_specs_for_hosts(app, uuid, spec.allowed_hosts.clone()).await?;
      if specs.is_empty() {
        return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
      }
      if let Ok((_, summary)) = platform::read_macos_cookies_for_url(app, uuid, url).await {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      }
      let json = platform::format_exported_cookies_json(&specs, (now_ms() / 1000) as i64);
      platform::write_cookie_clipboard(app, json).await
    }
    #[cfg(windows)]
    {
      let urls = Self::collect_provider_cookie_urls(&spec);
      let allowed_hosts = spec.allowed_hosts.clone();
      drop(locked);
      let (specs, summary_res) = self
        .read_windows_cookie_specs_and_summary(app, &key, allowed_hosts, urls, url)
        .await?;
      if specs.is_empty() {
        return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
      }
      if let Ok((_, summary)) = summary_res {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      }
      let json = platform::format_exported_cookies_json(&specs, (now_ms() / 1000) as i64);
      platform::write_cookie_clipboard(app, json).await
    }
    #[cfg(mobile)]
    {
      drop(locked);
      let urls = Self::collect_provider_cookie_urls(&spec)
        .into_iter()
        .map(|u| u.to_string())
        .collect::<Vec<_>>();
      let mobile_specs = platform::mobile::export_profile_cookies(
        app,
        &key.uuid,
        spec.allowed_hosts.clone(),
        urls,
      )
      .await?;
      if mobile_specs.is_empty() {
        return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
      }
      let specs: Vec<platform::ImportedCookieSpec> = mobile_specs
        .into_iter()
        .map(|c| platform::ImportedCookieSpec {
          name: c.name,
          value: c.value,
          domain: c.domain,
          path: c.path,
          secure: c.secure,
          http_only: c.http_only,
          same_site: c.same_site,
          max_age_secs: c.max_age_secs,
        })
        .collect();
      let json = platform::format_exported_cookies_json(&specs, (now_ms() / 1000) as i64);
      platform::mobile::copy_profile_cookie(app, &key.uuid, url.as_str(), Some(json)).await
    }
    #[cfg(not(any(target_os = "macos", windows, mobile)))]
    {
      drop(locked);
      let _ = (app, url);
      Err("当前平台不支持复制 Cookie".to_string())
    }
  }

  #[cfg(windows)]
  async fn read_windows_webview_cookies(
    webview: tauri::Webview,
    url: Url,
  ) -> Result<(String, platform::CookieExpirySummary), String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
      let current_ms = now_ms();
      let cookies = webview
        .cookies_for_url(url)
        .map_err(|_| "读取账号 Cookie 失败".to_string())?;
      let mut pairs = Vec::with_capacity(cookies.len());
      let mut metas = Vec::with_capacity(cookies.len());
      for cookie in &cookies {
        let (session_only, expires_at_ms) = match cookie.expires_datetime() {
          None => (true, None),
          Some(dt) => match platform::unix_secs_i64_to_ms(dt.unix_timestamp()) {
            Some(exp) if exp > current_ms => (false, Some(exp)),
            _ => continue,
          },
        };
        let name = cookie.name().to_string();
        metas.push(platform::CookieMeta {
          name: name.clone(),
          http_only: cookie.http_only().unwrap_or(false),
          session_only,
          expires_at_ms,
        });
        pairs.push(format!("{}={}", cookie.name(), cookie.value()));
      }
      let header = pairs.join("; ");
      let summary = platform::summarize_cookie_expiry(&metas, current_ms);
      Ok((header, summary))
    });
    tokio::time::timeout(std::time::Duration::from_secs(6), task)
      .await
      .map_err(|_| "读取账号 Cookie 超时".to_string())?
      .map_err(|_| "读取账号 Cookie 中断".to_string())?
  }

  #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
  pub(super) fn invalidate_account_cookie_cache(key: &AccountKey) {
    #[cfg(windows)]
    if let Some(lock) = WINDOWS_COOKIE_SPEC_CACHE.get() {
      if let Ok(mut map) = lock.lock() {
        map.remove(key);
      }
    }
    #[cfg(target_os = "macos")]
    if let Ok(parsed) = Uuid::parse_str(&key.uuid) {
      platform::invalidate_macos_cookie_cache(parsed);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = key;
  }

  #[cfg(windows)]
  fn get_cached_windows_cookie_specs(
    key: &AccountKey,
  ) -> Option<Vec<platform::ImportedCookieSpec>> {
    let lock = WINDOWS_COOKIE_SPEC_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut map = lock.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((ts, specs)) = map.get(key) {
      if ts.elapsed() < WINDOWS_COOKIE_CACHE_TTL && !specs.is_empty() {
        return Some(specs.clone());
      }
      map.remove(key);
    }
    None
  }

  #[cfg(windows)]
  fn put_cached_windows_cookie_specs(
    key: &AccountKey,
    specs: &[platform::ImportedCookieSpec],
  ) {
    if specs.is_empty() {
      return;
    }
    let lock = WINDOWS_COOKIE_SPEC_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut map = lock.lock().unwrap_or_else(|e| e.into_inner());
    map.insert(key.clone(), (std::time::Instant::now(), specs.to_vec()));
  }

  #[cfg(windows)]
  fn filter_cookie_specs_for_hosts(
    specs: Vec<platform::ImportedCookieSpec>,
    allowed_hosts: &[String],
  ) -> Vec<platform::ImportedCookieSpec> {
    if allowed_hosts.is_empty() {
      return specs;
    }
    specs
      .into_iter()
      .filter(|c| {
        let bare = c.domain.trim().trim_start_matches('.');
        !bare.is_empty()
          && allowed_hosts
            .iter()
            .any(|allowed| allowed == "*" || crate::providers::host_matches(bare, allowed))
      })
      .collect()
  }

  #[cfg(windows)]
  async fn resolve_or_create_windows_cookie_webview(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    label_prefix: &str,
  ) -> Result<
    Option<(
      PathBuf,
      Uuid,
      tauri::Webview,
      Option<tokio::sync::SemaphorePermit<'static>>,
    )>,
    String,
  > {
    let uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
    let (profile_dir, existing, proxy) = {
      let locked = self.inner.lock().await;
      let p_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
      let existing_wv = locked
        .warm_pool
        .get(key)
        .and_then(|entry| app.get_webview(&entry.webview_label));
      let proxy_opt = if existing_wv.is_some() {
        None
      } else {
        let account = locked
          .store
          .accounts
          .iter()
          .find(|account| account.provider_id == key.provider_id && account.uuid == key.uuid)
          .ok_or_else(|| "未找到可用的账号".to_string())?;
        Self::resolve_account_effective_proxy(&locked.store, account)?
      };
      (p_dir, existing_wv, proxy_opt)
    };

    if let Some(webview) = existing {
      return Ok(Some((profile_dir, uuid, webview, None)));
    }
    if !profile_dir.is_dir() {
      return Ok(None);
    }

    let permit = WINDOWS_TEMP_COOKIE_WV_SEM
      .get_or_init(|| tokio::sync::Semaphore::new(1))
      .acquire()
      .await
      .map_err(|_| "Cookie 读取并发锁异常".to_string())?;
    let retry_until = tokio::time::Instant::now() + std::time::Duration::from_secs(4);
    let mut retry_attempt: u32 = 0;
    let webview = loop {
      let window = app
        .get_window("main")
        .ok_or_else(|| "主窗口不存在".to_string())?;
      let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
      let builder = tauri::webview::WebviewBuilder::new(
        format!("{label_prefix}-{instance_id}"),
        tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
      )
      .data_directory(profile_dir.clone())
      .on_navigation(|url| url.as_str() == "about:blank")
      .focused(false);
      let builder =
        platform::with_windows_account_proxy(builder, proxy.as_ref(), &app.config().identifier)?;
      let (position, size) = Self::initial_hidden_child_rect(&window);
      match window.add_child(builder, position, size) {
        Ok(wv) => {
          let _ = wv.hide();
          break wv;
        }
        Err(err) if platform::windows_webview_options_in_use(&err) => {
          if tokio::time::Instant::now() >= retry_until {
            return Err("该账号的会话资料正忙，请稍后重试".to_string());
          }
          let backoff_ms = match retry_attempt {
            0 => 50,
            1 => 80,
            _ => 120,
          };
          retry_attempt = retry_attempt.saturating_add(1);
          tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
        }
        Err(_) => return Err("无法打开该账号的会话资料，请重试".to_string()),
      }
    };
    Ok(Some((profile_dir, uuid, webview, Some(permit))))
  }

  #[cfg(windows)]
  async fn read_windows_cookies_for_url(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    url: Url,
  ) -> Result<(String, platform::CookieExpirySummary), String> {
    let Some((profile_dir, uuid, webview, temp_permit)) = self
      .resolve_or_create_windows_cookie_webview(app, key, "cookie")
      .await?
    else {
      return Err("该账号暂无可复制的 Cookie，请先登录".to_string());
    };

    let result = async {
      platform::verify_desktop_profile_binding(&webview, uuid, &profile_dir).await?;
      Self::read_windows_webview_cookies(webview.clone(), url).await
    }
    .await;
    if temp_permit.is_some() {
      let _ = webview.close();
    }
    drop(temp_permit);
    result
  }

  #[cfg(windows)]
  async fn read_windows_webview_cookie_specs(
    webview: tauri::Webview,
    allowed_hosts: Vec<String>,
    urls: Vec<Url>,
  ) -> Result<Vec<platform::ImportedCookieSpec>, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
      let current_ms = now_ms();
      let mut out = Vec::new();
      let mut seen: HashSet<(String, String, String)> = HashSet::new();
      let map_same_site = |ss: Option<tauri::webview::cookie::SameSite>| -> Option<String> {
        match ss {
          Some(tauri::webview::cookie::SameSite::Lax) => Some("lax".to_string()),
          Some(tauri::webview::cookie::SameSite::Strict) => Some("strict".to_string()),
          Some(tauri::webview::cookie::SameSite::None) => Some("none".to_string()),
          None => None,
        }
      };
      let mut push_win_cookie = |cookie: &tauri::webview::Cookie<'_>, fallback_host: &str| {
        let max_age_secs = match cookie.expires_datetime() {
          None => None,
          Some(dt) => match platform::unix_secs_i64_to_ms(dt.unix_timestamp()) {
            Some(exp) if exp > current_ms => {
              Some(((exp.saturating_sub(current_ms)) / 1000).clamp(1, 365 * 86_400) as i64)
            }
            _ => return,
          },
        };
        let name = cookie.name().to_string();
        if name.is_empty() {
          return;
        }
        let domain = cookie
          .domain()
          .map(|d| d.trim().to_ascii_lowercase())
          .filter(|d| !d.is_empty())
          .unwrap_or_else(|| fallback_host.to_string());
        let bare_domain = domain.trim_start_matches('.');
        if bare_domain.is_empty()
          || (!allowed_hosts.is_empty()
            && !allowed_hosts
              .iter()
              .any(|allowed| crate::providers::host_matches(bare_domain, allowed)))
        {
          return;
        }
        let path = cookie
          .path()
          .map(|p| p.to_string())
          .filter(|p| !p.is_empty())
          .unwrap_or_else(|| "/".to_string());
        let dedup_key = (domain.clone(), path.clone(), name.clone());
        if !seen.insert(dedup_key) {
          return;
        }
        out.push(platform::ImportedCookieSpec {
          name,
          value: cookie.value().to_string(),
          domain,
          path,
          secure: cookie.secure().unwrap_or(true),
          http_only: cookie.http_only().unwrap_or(false),
          same_site: map_same_site(cookie.same_site()),
          max_age_secs,
        });
      };

      if let Ok(all_cookies) = webview.cookies() {
        for cookie in &all_cookies {
          push_win_cookie(cookie, "");
        }
      } else {
        for url in urls {
          let Ok(cookies) = webview.cookies_for_url(url.clone()) else {
            continue;
          };
          let fallback_host = url.host_str().unwrap_or("").to_ascii_lowercase();
          for cookie in &cookies {
            push_win_cookie(cookie, &fallback_host);
          }
        }
      }
      Ok::<Vec<platform::ImportedCookieSpec>, String>(out)
    });
    tokio::time::timeout(std::time::Duration::from_secs(6), task)
      .await
      .map_err(|_| "读取账号 Cookie 超时".to_string())?
      .map_err(|_| "读取账号 Cookie 中断".to_string())?
  }

  #[cfg(windows)]
  async fn read_windows_cookie_specs_for_hosts(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    allowed_hosts: Vec<String>,
    urls: Vec<Url>,
  ) -> Result<Vec<platform::ImportedCookieSpec>, String> {
    let Some((profile_dir, uuid, webview, temp_permit)) = self
      .resolve_or_create_windows_cookie_webview(app, key, "sync-cookie")
      .await?
    else {
      return Ok(Vec::new());
    };

    let result = async {
      platform::verify_desktop_profile_binding(&webview, uuid, &profile_dir).await?;
      Self::read_windows_webview_cookie_specs(webview.clone(), allowed_hosts, urls).await
    }
    .await;

    if temp_permit.is_some() {
      let _ = webview.close();
    }
    drop(temp_permit);
    result
  }

  #[cfg(windows)]
  async fn read_windows_cookie_specs_and_summary(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    allowed_hosts: Vec<String>,
    urls: Vec<Url>,
    url: Url,
  ) -> Result<
    (
      Vec<platform::ImportedCookieSpec>,
      Result<(String, platform::CookieExpirySummary), String>,
    ),
    String,
  > {
    let Some((profile_dir, uuid, webview, temp_permit)) = self
      .resolve_or_create_windows_cookie_webview(app, key, "cookie")
      .await?
    else {
      return Ok((Vec::new(), Err("该账号暂无可复制的 Cookie，请先登录".to_string())));
    };

    let result = async {
      platform::verify_desktop_profile_binding(&webview, uuid, &profile_dir).await?;
      let specs =
        Self::read_windows_webview_cookie_specs(webview.clone(), allowed_hosts, urls).await?;
      let summary_res = Self::read_windows_webview_cookies(webview.clone(), url).await;
      Ok((specs, summary_res))
    }
    .await;

    if temp_permit.is_some() {
      let _ = webview.close();
    }
    drop(temp_permit);
    result
  }

  #[cfg(windows)]
  async fn read_windows_cookie_specs_fast(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    allowed_hosts: Vec<String>,
    urls: Vec<Url>,
    allow_vault_fallback: bool,
  ) -> Result<Vec<platform::ImportedCookieSpec>, String> {
    let (has_warm, app_data_dir) = {
      let locked = self.inner.lock().await;
      let warm = locked
        .warm_pool
        .get(key)
        .and_then(|entry| app.get_webview(&entry.webview_label))
        .is_some();
      (warm, locked.app_data_dir.clone())
    };

    let (full_hosts, full_urls) = if let Some(spec) = resolve_provider(&key.provider_id) {
      let mut hosts = spec.allowed_hosts.clone();
      for h in &allowed_hosts {
        if !hosts.iter().any(|x| x.eq_ignore_ascii_case(h)) {
          hosts.push(h.clone());
        }
      }
      let mut merged_urls = Self::collect_provider_cookie_urls(&spec);
      for u in &urls {
        if !merged_urls.iter().any(|x| x.as_str() == u.as_str()) {
          merged_urls.push(u.clone());
        }
      }
      (hosts, merged_urls)
    } else {
      (allowed_hosts.clone(), urls.clone())
    };

    if has_warm {
      let full_specs = self
        .read_windows_cookie_specs_for_hosts(app, key, full_hosts, full_urls)
        .await?;
      if !full_specs.is_empty() {
        Self::put_cached_windows_cookie_specs(key, &full_specs);
      }
      return Ok(Self::filter_cookie_specs_for_hosts(full_specs, &allowed_hosts));
    }

    if let Some(cached) = Self::get_cached_windows_cookie_specs(key) {
      let filtered = Self::filter_cookie_specs_for_hosts(cached, &allowed_hosts);
      if !filtered.is_empty() {
        return Ok(filtered);
      }
    }

    if allow_vault_fallback {
      let vault_dir = app_data_dir.clone();
      let vault_key = key.clone();
      if let Ok(Some(entry)) = tauri::async_runtime::spawn_blocking(move || {
        crate::cookie_vault::load_account_cookies(&vault_dir, &vault_key)
      })
      .await
      {
        Self::put_cached_windows_cookie_specs(key, &entry.cookies);
        let filtered = Self::filter_cookie_specs_for_hosts(entry.cookies, &allowed_hosts);
        if !filtered.is_empty() {
          return Ok(filtered);
        }
      }
    }

    let full_specs = self
      .read_windows_cookie_specs_for_hosts(app, key, full_hosts, full_urls)
      .await?;
    if !full_specs.is_empty() {
      Self::put_cached_windows_cookie_specs(key, &full_specs);
      let vault_dir = app_data_dir;
      let vault_key = key.clone();
      let specs_copy = full_specs.clone();
      let _ = tauri::async_runtime::spawn_blocking(move || {
        let _ = crate::cookie_vault::upsert_account_cookies(&vault_dir, &vault_key, specs_copy);
      })
      .await;
    }
    Ok(Self::filter_cookie_specs_for_hosts(full_specs, &allowed_hosts))
  }

  async fn write_imported_cookies_to_store(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    url: &Url,
    proxy_raw: &str,
    profile_dir: &Path,
    specs: &[platform::ImportedCookieSpec],
  ) -> Result<Option<platform::CookieExpirySummary>, String> {
    #[cfg(target_os = "macos")]
    {
      let _ = (url, proxy_raw, profile_dir);
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      platform::write_macos_cookies_to_store(app, parsed_uuid, specs).await?;
      Self::invalidate_account_cookie_cache(key);
      return Ok(None);
    }

    #[cfg(all(desktop, not(target_os = "macos")))]
    {
      #[cfg(not(windows))]
      let _ = url;
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      let tauri_cookies = specs
        .iter()
        .map(platform::imported_cookie_to_tauri)
        .collect::<Result<Vec<_>, _>>()?;

      let (app_data_dir, existing_wv, resolved_proxy_opt) = {
        let locked = self.inner.lock().await;
        let existing = locked
          .warm_pool
          .get(key)
          .and_then(|entry| app.get_webview(&entry.webview_label));
        let resolved = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .and_then(|a| {
            Self::resolve_account_effective_proxy(&locked.store, a)
              .ok()
              .flatten()
          });
        (locked.app_data_dir.clone(), existing, resolved)
      };
      let _ = &app_data_dir;

      let (wv, created_temp, _temp_permit) = match existing_wv {
        Some(wv) => (wv, false, None),
        None => {
          let proxy = match resolved_proxy_opt {
            Some(u) => Some(u),
            None => platform::parse_account_proxy(proxy_raw)?,
          };
          #[cfg(not(windows))]
          let _ = &proxy;

          #[cfg(windows)]
          let (temp_wv, permit) = {
            let permit = WINDOWS_TEMP_COOKIE_WV_SEM
              .get_or_init(|| tokio::sync::Semaphore::new(1))
              .acquire()
              .await
              .map_err(|_| "Cookie 写入并发锁异常".to_string())?;
            let retry_until = tokio::time::Instant::now() + std::time::Duration::from_secs(4);
            let mut retry_attempt: u32 = 0;
            let wv = loop {
              let window = app
                .get_window("main")
                .ok_or_else(|| "主窗口不存在".to_string())?;
              let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
              let builder = tauri::webview::WebviewBuilder::new(
                format!("cookie-import-{instance_id}"),
                tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
              )
              .on_navigation(|nav_url| nav_url.as_str() == "about:blank")
              .focused(false)
              .data_directory(profile_dir.to_path_buf());
              let builder = platform::with_windows_account_proxy(
                builder,
                proxy.as_ref(),
                &app.config().identifier,
              )?;
              let (position, size) = Self::initial_hidden_child_rect(&window);
              match window.add_child(builder, position, size) {
                Ok(wv) => {
                  let _ = wv.hide();
                  break wv;
                }
                Err(err) if platform::windows_webview_options_in_use(&err) => {
                  if tokio::time::Instant::now() >= retry_until {
                    return Err("该账号的会话资料正忙，请稍后重试".to_string());
                  }
                  let backoff_ms = match retry_attempt {
                    0 => 50,
                    1 => 80,
                    _ => 120,
                  };
                  retry_attempt = retry_attempt.saturating_add(1);
                  tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
                }
                Err(_) => return Err("无法创建 Cookie 导入视图，请重试".to_string()),
              }
            };
            (wv, Some(permit))
          };

          #[cfg(not(windows))]
          let (temp_wv, permit): (tauri::Webview, Option<()>) = {
            let window = app
              .get_window("main")
              .ok_or_else(|| "主窗口不存在".to_string())?;
            let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
            let builder = tauri::webview::WebviewBuilder::new(
              format!("cookie-import-{instance_id}"),
              tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
            )
            .on_navigation(|nav_url| nav_url.as_str() == "about:blank")
            .focused(false)
            .data_directory(profile_dir.to_path_buf());
            let (position, size) = Self::initial_hidden_child_rect(&window);
            let wv = window
              .add_child(builder, position, size)
              .map_err(|_| "无法创建 Cookie 导入视图，请重试".to_string())?;
            let _ = wv.hide();
            (wv, None)
          };

          (temp_wv, true, permit)
        }
      };

      let apply_res: Result<Option<platform::CookieExpirySummary>, String> = async {
        platform::verify_desktop_profile_binding(&wv, parsed_uuid, profile_dir).await?;
        for cookie in tauri_cookies {
          wv.set_cookie(cookie)
            .map_err(|err| format!("写入 Cookie 失败: {err}"))?;
        }
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        #[cfg(windows)]
        {
          Self::invalidate_account_cookie_cache(key);
          let allowed_hosts = resolve_provider(&key.provider_id)
            .map(|s| s.allowed_hosts.clone())
            .unwrap_or_default();
          let fresh_specs = Self::read_windows_webview_cookie_specs(
            wv.clone(),
            allowed_hosts,
            vec![url.clone()],
          )
          .await
          .ok()
          .filter(|v| !v.is_empty())
          .unwrap_or_else(|| specs.to_vec());
          Self::put_cached_windows_cookie_specs(key, &fresh_specs);
          let vault_dir = app_data_dir.clone();
          let vault_key = key.clone();
          let _ = tauri::async_runtime::spawn_blocking(move || {
            let _ = crate::cookie_vault::upsert_account_cookies(&vault_dir, &vault_key, fresh_specs);
          })
          .await;
          if created_temp {
            if let Ok((_, summary)) = Self::read_windows_webview_cookies(wv.clone(), url.clone()).await
            {
              return Ok(Some(summary));
            }
          }
        }
        Ok(None)
      }
      .await;

      if created_temp {
        let _ = wv.close();
      }
      drop(_temp_permit);
      apply_res
    }

    #[cfg(mobile)]
    {
      let _ = (self, proxy_raw, profile_dir);
      let headers = specs
        .iter()
        .map(platform::imported_cookie_to_set_cookie_header)
        .collect::<Vec<_>>();
      let mobile_specs = specs
        .iter()
        .map(|s| platform::mobile::MobileImportedCookie {
          name: s.name.clone(),
          value: s.value.clone(),
          domain: s.domain.clone(),
          path: s.path.clone(),
          secure: s.secure,
          http_only: s.http_only,
          same_site: s.same_site.clone(),
          max_age_secs: s.max_age_secs,
        })
        .collect::<Vec<_>>();
      platform::mobile::import_profile_cookies(
        app,
        &key.uuid,
        url.as_str(),
        headers,
        mobile_specs,
      )
      .await?;
      Ok(None)
    }

    #[cfg(not(any(desktop, mobile)))]
    {
      let _ = (self, app, key, url, proxy_raw, profile_dir, specs);
      Err("当前平台不支持导入 Cookie".to_string())
    }
  }

  pub async fn import_account_cookies(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    raw_cookies: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
    let default_host = url
      .host_str()
      .ok_or_else(|| "服务入口域名无效".to_string())?
      .to_string();
    let specs = platform::parse_imported_cookies(
      raw_cookies,
      &default_host,
      &spec.allowed_hosts,
      (now_ms() / 1000) as i64,
    )?;
    self
      .apply_imported_cookie_specs(app, raw_provider, raw_uuid, specs, "Cookie")
      .await
  }

  pub(super) async fn apply_imported_cookie_specs(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    specs: Vec<platform::ImportedCookieSpec>,
    notice_source: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    if specs.is_empty() {
      return Err("未找到可用的站点 Cookie".to_string());
    }

    let profile_guard = self.profile_mutation_lock.lock().await;
    let (app_data_dir_for_vault, _spec, url, proxy_raw, profile_dir) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
      }
      if locked.store.pending_cleanup.contains(&key) {
        return Err("该账号正在清理缓存，请稍后再试".to_string());
      }
      let account = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的账号记录".to_string())?;
      let spec = resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      if !spec.info.enabled {
        return Err("该服务尚未开放应用内嵌".to_string());
      }
      let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
      let proxy_raw = Self::resolve_account_effective_proxy(&locked.store, account)
        .ok()
        .flatten()
        .map(|u| platform::format_account_proxy(&u))
        .or_else(|| account.proxy_url.clone())
        .unwrap_or_default();
      (
        locked.app_data_dir.clone(),
        spec,
        url,
        proxy_raw,
        locked.app_data_dir.join("profiles").join(&key.uuid),
      )
    };

    let cookie_hint = platform::extract_identity_hint_from_cookies(&specs);

    let win_cold_summary = self
      .write_imported_cookies_to_store(app, &key, &url, &proxy_raw, &profile_dir, &specs)
      .await?;
    #[cfg(not(windows))]
    {
      let _ = crate::cookie_vault::upsert_account_cookies(&app_data_dir_for_vault, &key, specs);
      Self::invalidate_account_cookie_cache(&key);
    }
    #[cfg(windows)]
    let _ = (&app_data_dir_for_vault, specs);

    let cleanup_rev = {
      let mut locked = self.inner.lock().await;
      locked.account_page_errors.remove(&key);
      if let Some(hint) = cookie_hint {
        locked.cookie_identity_hints.insert(key.clone(), hint);
      }
      if let Some(target) = locked.store.accounts.iter_mut()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      {
        target.auth_state = AuthState::Unknown;
        target.auth_updated_at_ms = now_ms();
        target.cookie_expires_at_ms = None;
        target.cookie_session_only = false;
      }
      let had_pending = locked.store.pending_login_clear.contains(&key);
      locked.store.pending_login_clear.retain(|k| k != &key);
      self.mark_store_dirty();
      if had_pending {
        Some(self.bump_store_disk_revision())
      } else {
        self.schedule_debounced_store_save();
        None
      }
    };
    if let Some(rev) = cleanup_rev {
      self.persist_store_serialized(rev).await?;
    }
    drop(profile_guard);

    #[cfg(desktop)]
    {
      let (was_active, was_warm) = {
        let mut locked = self.inner.lock().await;
        if provider_id.is_hark() && locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.hark_browser_waiting_uuid = None;
        }
        locked.prewarm_failed.remove(&key);
        locked.cookie_checked_at.remove(&key);
        let active = locked
          .active_slot
          .as_ref()
          .is_some_and(|s| s.account_key == key);
        let warm = locked.warm_pool.contains_key(&key);
        (active, warm)
      };

      self.schedule_auth_cloud_push(app);

      if provider_id.is_cue() {
        return self.refresh_cue_account_status(app, &uuid).await;
      }
      if provider_id.is_xiaodou() || provider_id.is_dot() {
        return self.refresh_lightweight_account_status(app, key, true).await;
      }

      if was_active || was_warm {
        let _ = self.reload_account(app, raw_provider, raw_uuid).await?;
        let snap = {
          let mut locked = self.inner.lock().await;
          locked.notice = Some(format!("已通过 {notice_source} 更新账号登录态并刷新页面"));
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
        return Ok(snap);
      }

      if let Some(summary) = win_cold_summary {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
      } else {
        self.refresh_account_cookie_expiry(app, key.clone(), true).await;
      }

      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(format!("已通过 {notice_source} 更新账号登录态，点击账号即可加载"));
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }

    #[cfg(mobile)]
    {
      let _ = win_cold_summary;
      if provider_id.is_cue() {
        return self.refresh_cue_account_status(app, &uuid).await;
      }
      if provider_id.is_xiaodou() || provider_id.is_dot() {
        return self.refresh_lightweight_account_status(app, key, true).await;
      }
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(format!("已通过 {notice_source} 更新账号登录态，点击账号即可进入"));
        Self::snapshot_from_locked(&locked)
      };
      self.schedule_auth_cloud_push(app);
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }

    #[cfg(not(any(desktop, mobile)))]
    {
      let _ = (win_cold_summary, notice_source);
      Err("当前平台不支持导入 Cookie".to_string())
    }
  }

  pub async fn remove_account(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    if provider_id.is_cue() {
      self.stop_cue_realtime_listener(&uuid);
    }
    if provider_id.is_dot() {
      self.cancel_pending_dot_oauth_for_uuid(&uuid);
    }

    let profile_guard = self.profile_mutation_lock.lock().await;
    let (closed_desktop_view, removed_via_relay, profile_dir_for_dot) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
      }
      let idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "账号归属核对失败，未找到该账号".to_string())?;

      let removed_via_relay = locked.store.accounts[idx].proxy_via_relay;
      self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      crate::proxy_bridge::update_account_pool_route_if_present(&uuid, "", Vec::new(), None, false, None);
      locked.store.accounts.remove(idx);
      locked.store.local_team_tasks.retain(|task| task.origin.owner() != Some(&key));
      self.stop_removed_team_tasks(&locked.store);
      for group in &mut locked.store.group_chats {
        group
          .members
          .retain(|m| base_account_key(m) != key);
        group
          .member_roles
          .retain(|mr| base_account_key(&mr.member) != key);
        group
          .thread_bindings
          .retain(|tb| base_account_key(&tb.member) != key);
        if group.commander.as_ref().is_some_and(|c| base_account_key(c) == key) {
          group.commander = group.members.first().cloned();
        }
      }
      #[cfg(desktop)]
      locked
        .group_context_synced
        .retain(|(_, k), _| base_account_key(k) != key);
      if locked.store.last_committed.as_ref() == Some(&key) {
        locked.store.last_committed = None;
      }
      if locked.last_active_per_provider.get(&provider_id) == Some(&key) {
        locked.last_active_per_provider.remove(&provider_id);
      }
      locked.account_page_errors.remove(&key);
      locked.keep_ready_waiting_reasons.remove(&key);
      locked.keep_ready_errors.remove(&key);
      let next_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
      locked.account_keep_ready_gen.insert(key.clone(), next_gen);
      locked.cookie_identity_hints.remove(&key);
      locked.vault_last_backup_at.remove(&key);
      locked.vault_last_heal_at.remove(&key);
      locked.keep_alive_last_at.remove(&key);
      locked.muse_vm_keep_alive_state.remove(&key);
      if key.provider_id.is_muse() {
        crate::protocol_muse::sync_muse_priority_account_pool_key_gen(&uuid, next_gen, None, None);
        #[cfg(desktop)]
        {
          locked.muse_plugin_state.stop_bridge(&uuid);
        }
      }
      crate::cookie_vault::remove_account_cookies(&locked.app_data_dir, &key);
      Self::invalidate_account_cookie_cache(&key);
      crate::storage::remove_offloaded_avatars_for_uuid(&locked.store_path, &uuid);
      if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.cue_browser_waiting_uuid = None;
      }
      if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.hark_browser_waiting_uuid = None;
      }
      if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.dot_browser_waiting_uuid = None;
        locked.dot_oauth_authorize_url = None;
      }
      if !locked.store.pending_cleanup.contains(&key) {
        locked.store.pending_cleanup.push(key.clone());
      }
      locked.store.pending_login_clear.retain(|k| k != &key);
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      self.persist_store_serialized(save_rev).await?;
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();

      let active_matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key)
        .unwrap_or(false);
      if active_matches {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
      }

      #[cfg(desktop)]
      {
        locked.prewarm_failed.remove(&key);
        locked.cookie_checked_at.remove(&key);
        let closed_network = self.close_muse_network_windows_for_account(app, &key);
        let closed = if let Some(warm_entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, warm_entry);
          Self::apply_desktop_layout_locked(app, &locked);
          true
        } else {
          false
        };
        let pdir = locked.app_data_dir.join("profiles").join(&uuid);
        (closed || closed_network, removed_via_relay, pdir)
      }
      #[cfg(not(desktop))]
      {
        let pdir = locked.app_data_dir.join("profiles").join(&uuid);
        (false, removed_via_relay, pdir)
      }
    };

    if provider_id.is_dot() {
      crate::protocol_dot::clear_oauth_credentials(&profile_dir_for_dot);
    }

    if closed_desktop_view {
      tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }

    if self.delete_profile_for_key(app, &uuid).await.is_ok() {
      let mut locked = self.inner.lock().await;
      locked.store.pending_cleanup.retain(|k| k != &key);
      self.schedule_debounced_store_save();
    }

    drop(profile_guard);
    if removed_via_relay {
      let _ = self.sync_singbox_runtime(app).await;
    }
    Ok(self.get_snapshot().await)
  }

  #[allow(clippy::type_complexity)]
  fn rollback_proxy_pool_save_locked(
    locked: &mut InnerState,
    resolved_id: &str,
    prev_pool: Option<ProxyPool>,
    prev_bindings: Vec<(
      ProviderId,
      String,
      Option<String>,
      Option<String>,
      Option<String>,
      Option<String>,
    )>,
  ) -> (Vec<ProxyPool>, crate::storage::RelayProxyConfig, Vec<AccountRecord>) {
    if let Some(old_pool) = prev_pool {
      if let Some(pos) = locked.store.proxy_pools.iter().position(|p| p.id == resolved_id) {
        locked.store.proxy_pools[pos] = old_pool;
      }
    } else {
      locked.store.proxy_pools.retain(|p| p.id != resolved_id);
    }
    for (pid, uid, old_pid, old_nid, old_url, old_tz) in prev_bindings {
      if let Some(cur) = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id == pid && a.uuid == uid)
      {
        cur.proxy_pool_id = old_pid;
        cur.proxy_pool_node_id = old_nid;
        cur.proxy_url = old_url;
        cur.timezone = old_tz;
      }
    }
    (
      locked.store.proxy_pools.clone(),
      locked.store.settings.relay_proxy.clone(),
      locked.store.accounts.clone(),
    )
  }

  pub async fn reorder_accounts(
    &self,
    raw_provider: &str,
    ordered_uuids: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let mut locked = self.inner.lock().await;
    if !locked.conflicts.is_empty() {
      return Err("存在 UUID 归属冲突，请先处理冲突后再调整顺序".to_string());
    }

    let slot_indices: Vec<usize> = locked
      .store
      .accounts
      .iter()
      .enumerate()
      .filter_map(|(idx, acc)| (acc.provider_id == provider_id).then_some(idx))
      .collect();

    if ordered_uuids.len() != slot_indices.len() {
      return Err("账号数量变化，请刷新后重试".to_string());
    }

    let existing_by_uuid: HashMap<String, usize> = slot_indices
      .iter()
      .map(|&idx| (locked.store.accounts[idx].uuid.clone(), idx))
      .collect();

    let mut seen = HashSet::with_capacity(ordered_uuids.len());
    let mut reordered = Vec::with_capacity(ordered_uuids.len());
    for raw_uuid in ordered_uuids {
      let uuid = normalize_uuid(&raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
      if !seen.insert(uuid.clone()) {
        return Err("存在重复的账号排序项".to_string());
      }
      let &src_idx = existing_by_uuid
        .get(&uuid)
        .ok_or_else(|| "账号列表已变更，请刷新后重试".to_string())?;
      reordered.push(locked.store.accounts[src_idx].clone());
    }

    let unchanged = slot_indices
      .iter()
      .zip(reordered.iter())
      .all(|(&idx, record)| locked.store.accounts[idx].uuid == record.uuid);
    if unchanged {
      return Ok(Self::snapshot_from_locked(&locked));
    }

    let previous_order: Vec<String> = slot_indices
      .iter()
      .map(|&idx| locked.store.accounts[idx].uuid.clone())
      .collect();
    for (slot_idx, record) in slot_indices.into_iter().zip(reordered.into_iter()) {
      locked.store.accounts[slot_idx] = record;
    }
    let save_rev = self.bump_store_disk_revision();
    drop(locked);
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      Self::restore_provider_account_order_locked(&mut locked.store.accounts, &provider_id, &previous_order);
      return Err(err);
    }
    self.mark_store_dirty();
    let locked = self.inner.lock().await;
    Ok(Self::snapshot_from_locked(&locked))
  }

  fn restore_provider_account_order_locked(
    accounts: &mut [AccountRecord],
    provider_id: &ProviderId,
    previous_order: &[String],
  ) {
    let slot_indices: Vec<usize> = accounts
      .iter()
      .enumerate()
      .filter_map(|(idx, acc)| (acc.provider_id == *provider_id).then_some(idx))
      .collect();
    if slot_indices.is_empty() {
      return;
    }
    let mut current_for_provider: Vec<AccountRecord> =
      slot_indices.iter().map(|&idx| accounts[idx].clone()).collect();
    let mut restored: Vec<AccountRecord> = Vec::with_capacity(current_for_provider.len());
    for prev_uuid in previous_order {
      if let Some(pos) = current_for_provider.iter().position(|a| a.uuid == *prev_uuid) {
        restored.push(current_for_provider.remove(pos));
      }
    }
    restored.extend(current_for_provider);
    for (slot_idx, rec) in slot_indices.into_iter().zip(restored.into_iter()) {
      accounts[slot_idx] = rec;
    }
  }

}

impl SessionManager {
  pub async fn add_custom_provider(
    &self,
    app: &AppHandle,
    raw_name: &str,
    raw_short_name: Option<&str>,
    raw_entry_url: &str,
    raw_allowed_hosts: Vec<String>,
  ) -> Result<ManagerSnapshot, String> {
    let name = raw_name.trim().chars().take(40).collect::<String>();
    if name.is_empty() {
      return Err("站点名称不能为空".to_string());
    }
    let parsed_url = Url::parse(raw_entry_url.trim())
      .map_err(|_| "请输入合法的 HTTPS 站点地址（例如 https://chatgpt.com/）".to_string())?;
    if parsed_url.scheme() != "https"
      || parsed_url.host_str().is_none_or(|h| h.trim().is_empty())
    {
      return Err("自定义站点仅支持 HTTPS 协议与有效域名".to_string());
    }
    let short_name = raw_short_name
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(16).collect::<String>())
      .unwrap_or_else(|| name.chars().take(12).collect());
    let mut allowed_hosts = Vec::new();
    for raw in raw_allowed_hosts {
      let clean = raw
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches('.')
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
      if !clean.is_empty() && !allowed_hosts.contains(&clean) {
        allowed_hosts.push(clean);
      }
    }
    let snap = {
      let mut locked = self.inner.lock().await;
      if locked.store.custom_providers.len() >= 30 {
        return Err("最多支持添加 30 个自定义站点".to_string());
      }
      let id = format!(
        "custom-{}",
        &Uuid::new_v4().simple().to_string()[..8]
      );
      locked.store.custom_providers.push(CustomProviderRecord {
        id: id.clone(),
        name: name.clone(),
        short_name,
        entry_url: parsed_url.to_string(),
        allowed_hosts,
        created_at_ms: now_ms(),
      });
      crate::providers::sync_custom_providers(&locked.store.custom_providers);
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked.store.custom_providers.retain(|p| p.id != id);
        crate::providers::sync_custom_providers(&locked.store.custom_providers);
        return Err(err);
      }
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      if let Some(pid) = ProviderId::parse(&id) {
        locked.selected_provider_id = pid;
      }
      locked.notice = Some(format!("已添加自定义隔离站点「{name}」"));
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn delete_custom_provider(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider_id: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id =
      ProviderId::parse(raw_provider_id).filter(|p| p.is_custom()).ok_or_else(|| "无效的自定义站点标识".to_string())?;
    #[cfg(desktop)]
    let mut closed_keys = Vec::new();
    let snap = {
      let mut locked = self.inner.lock().await;
      let Some(pos) = locked
        .store
        .custom_providers
        .iter()
        .position(|p| p.id == provider_id.as_str())
      else {
        return Err("未找到目标自定义站点".to_string());
      };
      let removed = locked.store.custom_providers.remove(pos);
      let mut dropped_keys = Vec::new();
      locked.store.accounts.retain(|a| {
        if a.provider_id == provider_id {
          dropped_keys.push(AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          });
          false
        } else {
          true
        }
      });
      for k in &dropped_keys {
        if !locked.store.pending_cleanup.contains(k) {
          locked.store.pending_cleanup.push(k.clone());
        }
        locked.store.pending_login_clear.retain(|x| x != k);
        if locked.store.last_committed.as_ref() == Some(k) {
          locked.store.last_committed = None;
        }
        locked.account_page_errors.remove(k);
        locked.cookie_identity_hints.remove(k);
        #[cfg(desktop)]
        if let Some(entry) = locked.warm_pool.remove(k) {
          closed_keys.push((k.clone(), entry));
        }
      }
      for group in &mut locked.store.group_chats {
        group.members.retain(|m| m.provider_id != provider_id);
        group.member_roles.retain(|mr| mr.member.provider_id != provider_id);
        group.thread_bindings.retain(|tb| tb.member.provider_id != provider_id);
      }
      locked.last_active_per_provider.remove(&provider_id);
      if locked
        .active_slot
        .as_ref()
        .is_some_and(|s| s.account_key.provider_id == provider_id)
      {
        locked.active_slot = None;
      }
      if locked.selected_provider_id == provider_id {
        locked.selected_provider_id = ProviderId::muse();
      }
      crate::providers::sync_custom_providers(&locked.store.custom_providers);
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      self.persist_store_serialized(save_rev).await?;
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      #[cfg(desktop)]
      Self::apply_desktop_layout_locked(app, &locked);
      locked.notice = Some(format!("已删除自定义站点「{}」", removed.name));
      Self::snapshot_from_locked(&locked)
    };
    #[cfg(desktop)]
    for (_, entry) in closed_keys {
      Self::close_warm_entry(app, entry);
    }
    self.retry_pending_cleanups(app).await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn export_chat_markdown(
    &self,
    app: &AppHandle,
    raw_filename: &str,
    content: &str,
  ) -> Result<ExportChatMarkdownResponse, String> {
    #[cfg(desktop)]
    let filename = {
      let mut cleaned = Self::sanitize_download_filename(raw_filename);
      if !cleaned.to_ascii_lowercase().ends_with(".md") {
        cleaned.push_str(".md");
      }
      cleaned
    };
    #[cfg(not(desktop))]
    let filename = {
      let trimmed = raw_filename.trim();
      if trimmed.is_empty() {
        "chat-export.md".to_string()
      } else if trimmed.to_ascii_lowercase().ends_with(".md") {
        trimmed.to_string()
      } else {
        format!("{trimmed}.md")
      }
    };

    #[cfg(desktop)]
    let (saved_path, download_id) = {
      let base_dir = app
        .path()
        .download_dir()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from(".")));
      let mut dest = base_dir.join(&filename);
      if dest.exists() {
        let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("chat");
        dest = base_dir.join(format!("{stem}-{}.md", now_ms() / 1000));
      }
      if std::fs::write(&dest, content.as_bytes()).is_ok() {
        let id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        self.record_recent_download(id, dest.clone());
        let saved_name = dest
          .file_name()
          .and_then(|s| s.to_str())
          .unwrap_or(&filename)
          .to_string();
        let mut locked = self.inner.lock().await;
        locked.notice = Some(format!("已导出对话记录至下载目录：{saved_name}"));
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        self.emit_snapshot(app, &snap);
        (Some(dest.to_string_lossy().to_string()), Some(id))
      } else {
        (None, None)
      }
    };
    #[cfg(not(desktop))]
    let (saved_path, download_id) = {
      let _ = (app, content);
      (None, None)
    };

    Ok(ExportChatMarkdownResponse {
      filename,
      saved_path,
      download_id,
    })
  }

  pub async fn export_active_webview_chat(
    &self,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ExportChatMarkdownResponse, String> {
    #[cfg(not(desktop))]
    {
      let _ = (app, raw_provider, raw_uuid);
      Err("网页对话导出仅支持桌面端".to_string())
    }
    #[cfg(desktop)]
    {
      let provider_id =
        ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
      let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
      let provider_name = resolve_provider(&provider_id)
        .map(|s| s.info.name.clone())
        .unwrap_or_else(|| provider_id.as_str().to_string());
      let key = AccountKey { provider_id, uuid };
      let (alias, wv_label) = {
        let locked = self.inner.lock().await;
        let alias = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .map(|a| a.alias.clone())
          .unwrap_or_else(|| key.uuid.clone());
        let wv_label = locked.warm_pool.get(&key).map(|e| e.webview_label.clone());
        (alias, wv_label)
      };
      let Some(label) = wv_label else {
        return Err("该账号网页尚未加载，请先点击切换到该账号并打开对话后再导出".to_string());
      };
      let Some(wv) = app.get_webview(&label) else {
        return Err("未找到正在运行的账号网页视图，请刷新该账号页面后再导出".to_string());
      };

      let (tx, rx) = tokio::sync::oneshot::channel::<String>();
      let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
      let tx_inner = Arc::clone(&tx_cell);
      let extract_js = r#"(() => {
        try {
          const pad = (n) => String(n).padStart(2, '0');
          const d = new Date();
          const stamp = `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
          const exportedAt = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
          const isVisible = (el) => {
            if (!el) return false;
            if (el.closest('nav, aside, header, footer, textarea')) return false;
            const st = getComputedStyle(el);
            return st.display !== 'none' && st.visibility !== 'hidden';
          };
          const inferRole = (el) => {
            const attr = (el.getAttribute('data-message-author-role') || el.getAttribute('data-role') || '').toLowerCase();
            if (attr.includes('user') || attr.includes('human')) return '用户';
            if (attr.includes('assistant') || attr.includes('model') || attr.includes('ai')) return '助手';
            const cls = (typeof el.className === 'string' ? el.className : '').toLowerCase();
            if (cls.includes('user') || cls.includes('human') || cls.includes('self')) return '用户';
            if (cls.includes('assistant') || cls.includes('bot') || cls.includes('reply') || cls.includes('claude') || cls.includes('gemini')) return '助手';
            return '';
          };
          const selectors = [
            '[data-message-author-role]',
            '[data-testid*="conversation-turn"]',
            'main article',
            '[class*="message-content"]',
            '[class*="chat-message"]',
            '[class*="prose"]'
          ];
          const seen = new Set();
          const messages = [];
          for (const sel of selectors) {
            const nodes = Array.from(document.querySelectorAll(sel));
            for (const node of nodes) {
              if (!isVisible(node)) continue;
              const txt = (node.innerText || '').trim();
              if (!txt || txt.length < 2) continue;
              const clipped = txt.slice(0, 24000);
              if (seen.has(clipped)) continue;
              let nestedDuplicate = false;
              for (const prev of seen) {
                if (prev.includes(clipped) || (clipped.includes(prev) && clipped.length - prev.length < 60)) {
                  nestedDuplicate = true;
                  break;
                }
              }
              if (nestedDuplicate) continue;
              seen.add(clipped);
              messages.push({ role: inferRole(node), text: clipped });
              if (messages.length >= 160) break;
            }
            if (messages.length >= 2) break;
          }
          const mainEl = document.querySelector('main') || document.body;
          const fallbackText = ((mainEl && mainEl.innerText) || '').trim().slice(0, 200000);
          return JSON.stringify({
            title: String(document.title || ''),
            url: String(location.href || ''),
            stamp,
            exportedAt,
            messages,
            fallbackText
          });
        } catch (e) {
          return JSON.stringify({ error: String(e), title: '', url: location.href || '', stamp: '', exportedAt: '', messages: [], fallbackText: '' });
        }
      })()"#;

      wv.eval_with_callback(extract_js, move |raw| {
        if let Some(sender) = tx_inner.lock().unwrap_or_else(|e| e.into_inner()).take() {
          let _ = sender.send(raw);
        }
      })
      .map_err(|e| format!("读取当前页面对话失败: {e}"))?;

      let raw = tokio::time::timeout(std::time::Duration::from_millis(3200), rx)
        .await
        .map_err(|_| "读取当前页面超时，请确认网页已完成加载".to_string())?
        .map_err(|_| "读取当前页面通道中断".to_string())?;

      let parsed: serde_json::Value = serde_json::from_str::<String>(&raw)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .or_else(|| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .ok_or_else(|| "解析页面对话内容失败".to_string())?;

      if let Some(err) = parsed.get("error").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        return Err(format!("读取页面对话异常: {err}"));
      }

      let title = parsed
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&alias)
        .to_string();
      let url = parsed
        .get("url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
      let exported_at = parsed
        .get("exportedAt")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
      let stamp = parsed
        .get("stamp")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| (now_ms() / 1000).to_string());

      let mut body = String::new();
      if let Some(msgs) = parsed.get("messages").and_then(|v| v.as_array()) {
        if !msgs.is_empty() {
          for (idx, item) in msgs.iter().enumerate() {
            let role = item
              .get("role")
              .and_then(|v| v.as_str())
              .map(str::trim)
              .unwrap_or("");
            let text = item
              .get("text")
              .and_then(|v| v.as_str())
              .map(str::trim)
              .unwrap_or("");
            if text.is_empty() {
              continue;
            }
            let heading = if !role.is_empty() {
              format!("## {}", role)
            } else {
              format!("## 消息 {}", idx + 1)
            };
            body.push_str(&format!("{heading}\n\n{text}\n\n"));
          }
        }
      }
      if body.trim().is_empty() {
        let fallback = parsed
          .get("fallbackText")
          .and_then(|v| v.as_str())
          .map(str::trim)
          .unwrap_or("");
        if fallback.is_empty() {
          return Err("当前页面未检测到可导出的对话内容".to_string());
        }
        body.push_str(fallback);
        body.push('\n');
      }

      let md = format!(
        "# {alias} · 对话记录\n\n- 平台：{provider_name}\n- 页面：{title}\n- 地址：{url}\n- 导出时间：{exported_at}\n\n---\n\n{body}"
      );
      let filename = format!("{alias}-{stamp}.md");
      self.export_chat_markdown(app, &filename, &md).await
    }
  }

  pub async fn set_protocol_capture_enabled(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    self.protocol_capture.store(enabled, Ordering::SeqCst);
    #[cfg(desktop)]
    let wv_labels: Vec<String> = {
      let mut locked = self.inner.lock().await;
      locked.protocol_capture_enabled = enabled;
      locked.notice = Some(if enabled {
        "已开启协议抓包诊断：请在账号页面触发一次授权点击或文件上传，再到设置中导出抓包".to_string()
      } else {
        "已关闭协议抓包诊断".to_string()
      });
      locked
        .warm_pool
        .values()
        .map(|e| e.webview_label.clone())
        .collect()
    };
    #[cfg(desktop)]
    {
      let flag = if enabled { "true" } else { "false" };
      let reset_part = if enabled {
        "if (typeof window.__maamProtoCaptureReset === 'function') window.__maamProtoCaptureReset();"
      } else {
        ""
      };
      let js = format!("(() => {{ try {{ window.__maamProtoCapture = {flag}; {reset_part} }} catch (_) {{}} }})()");
      for label in wv_labels {
        if let Some(wv) = app.get_webview(&label) {
          let _ = wv.eval(&js);
        }
      }
    }
    #[cfg(not(desktop))]
    {
      let _ = app;
      let mut locked = self.inner.lock().await;
      locked.protocol_capture_enabled = enabled;
    }
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn export_protocol_capture(
    &self,
    app: &AppHandle,
  ) -> Result<ExportProtocolCaptureResponse, String> {
    #[cfg(not(desktop))]
    {
      let _ = app;
      Err("协议抓包诊断导出仅支持桌面端".to_string())
    }
    #[cfg(desktop)]
    {
      let (app_data_dir, targets) = {
        let locked = self.inner.lock().await;
        let list = locked
          .warm_pool
          .values()
          .map(|e| {
            let alias = locked
              .store
              .accounts
              .iter()
              .find(|a| a.provider_id == e.account_key.provider_id && a.uuid == e.account_key.uuid)
              .map(|a| a.alias.clone())
              .unwrap_or_else(|| e.account_key.uuid.clone());
            (e.account_key.clone(), alias, e.webview_label.clone())
          })
          .collect::<Vec<_>>();
        (locked.app_data_dir.clone(), list)
      };

      for (_, _, label) in &targets {
        if let Some(wv) = app.get_webview(label) {
          let _ = wv.eval(
            "(() => { try { if (typeof window.__maamScanCaptureScripts === 'function') window.__maamScanCaptureScripts(); } catch (_) {} })()",
          );
        }
      }
      tokio::time::sleep(std::time::Duration::from_millis(1600)).await;

      let mut captured_views = Vec::new();
      let mut entry_count = 0usize;
      let mut script_hint_count = 0usize;
      for (key, alias, label) in targets {
        let Some(wv) = app.get_webview(&label) else {
          continue;
        };
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();
        let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
        let tx_inner = Arc::clone(&tx_cell);
        let eval_script = r#"(() => {
          try {
            return JSON.stringify({
              url: location.href,
              logs: Array.isArray(window.__maamProtoCaptureLogs) ? window.__maamProtoCaptureLogs : [],
              scriptHints: Array.isArray(window.__maamProtoScriptHints) ? window.__maamProtoScriptHints : [],
              scripts: Array.isArray(window.__maamProtoScripts) ? window.__maamProtoScripts : [],
              scanDone: window.__maamProtoScanDone === true
            });
          } catch (e) {
            return JSON.stringify({ url: location.href, error: String(e), logs: [], scriptHints: [], scripts: [], scanDone: false });
          }
        })()"#;
        if wv
          .eval_with_callback(eval_script, move |raw| {
            if let Some(sender) = tx_inner.lock().unwrap_or_else(|e| e.into_inner()).take() {
              let _ = sender.send(raw);
            }
          })
          .is_err()
        {
          continue;
        }
        let Ok(Ok(raw)) = tokio::time::timeout(std::time::Duration::from_millis(1500), rx).await else {
          continue;
        };
        let parsed = serde_json::from_str::<String>(&raw)
          .ok()
          .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
          .or_else(|| serde_json::from_str::<serde_json::Value>(&raw).ok())
          .unwrap_or_else(|| serde_json::json!({ "raw": raw }));
        entry_count += parsed
          .get("logs")
          .and_then(|v| v.as_array())
          .map(|a| a.len())
          .unwrap_or(0);
        script_hint_count += parsed
          .get("scriptHints")
          .and_then(|v| v.as_array())
          .map(|a| a.len())
          .unwrap_or(0);
        captured_views.push(serde_json::json!({
          "providerId": key.provider_id,
          "uuid": key.uuid,
          "alias": alias,
          "capture": parsed,
        }));
      }

      let report = serde_json::json!({
        "exportedAtMs": now_ms(),
        "viewCount": captured_views.len(),
        "entryCount": entry_count,
        "scriptHintCount": script_hint_count,
        "views": captured_views,
        // 软件运行日志末尾，排查后台回收、断线、更新失败等问题用。
        "runtimeLog": crate::runtime_log::read_tail(&app_data_dir, 256 * 1024),
      });
      let pretty = serde_json::to_string_pretty(&report)
        .map_err(|e| format!("序列化抓包日志失败: {e}"))?;

      let app_data_file = app_data_dir.join("protocol-capture.json");
      std::fs::write(&app_data_file, pretty.as_bytes())
        .map_err(|e| format!("写入抓包日志失败: {e}"))?;

      let filename = format!("maam-protocol-capture-{}.json", now_ms() / 1000);
      let base_dir = app
        .path()
        .download_dir()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| app_data_dir.clone());
      let dl_dest = base_dir.join(&filename);
      let (saved_path, download_id) = if std::fs::write(&dl_dest, pretty.as_bytes()).is_ok() {
        let id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        self.record_recent_download(id, dl_dest.clone());
        (Some(dl_dest.to_string_lossy().to_string()), Some(id))
      } else {
        (None, None)
      };

      let app_data_path = app_data_file.to_string_lossy().to_string();
      let mut locked = self.inner.lock().await;
      locked.notice = Some(format!(
        "已导出抓包诊断（{entry_count} 条请求/帧，{script_hint_count} 条脚本线索）：{app_data_path}"
      ));
      let snap = Self::snapshot_from_locked(&locked);
      drop(locked);
      self.emit_snapshot(app, &snap);

      Ok(ExportProtocolCaptureResponse {
        filename,
        saved_path,
        app_data_path,
        download_id,
        entry_count,
        script_hint_count,
      })
    }
  }

  pub async fn reload_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };

    #[cfg(desktop)]
    {
      let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
      let action = {
        let mut locked = self.inner.lock().await;
        let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == provider_id && a.uuid == uuid)
          .cloned()
        else {
          return Err("未找到对应的账号记录".to_string());
        };
        let spec = resolve_provider(&provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        if !spec.info.enabled {
          return Err("该服务尚未开放应用内嵌".to_string());
        }
        if acc.provider_id.is_cue() && acc.auth_state == AuthState::Authenticated {
          drop(locked);
          return self.refresh_cue_account_status(app, &uuid).await;
        }
        if Self::uses_native_direct_stage(&acc) {
          let active = locked
            .active_slot
            .as_ref()
            .is_some_and(|s| s.account_key == key);
          if let Some(entry) = locked.warm_pool.remove(&key) {
            Self::close_warm_entry(app, entry);
          }
          if active {
            Self::apply_desktop_layout_locked(app, &locked);
          }
          drop(locked);
          return self.refresh_lightweight_account_status(app, key, true).await;
        }
        if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.cue_browser_waiting_uuid = None;
        }
        if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.hark_browser_waiting_uuid = None;
        }
        let was_active = locked
          .active_slot
          .as_ref()
          .is_some_and(|s| s.account_key == key);
        locked.account_page_errors.remove(&key);
        locked.prewarm_failed.remove(&key);
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
        if was_active {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          let app_data_dir = locked.app_data_dir.clone();
          let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
          Some((acc, app_data_dir, vid))
        } else {
          Self::apply_desktop_layout_locked(app, &locked);
          None
        }
      };

      if let Some((account, app_data_dir, vid)) = action {
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, vid, false)
          .await;
      }
      return Ok(self.get_snapshot().await);
    }

    #[cfg(not(desktop))]
    {
      let locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .cloned()
      else {
        return Err("未找到对应的账号记录".to_string());
      };
      if acc.provider_id.is_cue() && acc.auth_state == AuthState::Authenticated {
        drop(locked);
        return self.refresh_cue_account_status(app, &uuid).await;
      }
      if Self::uses_native_direct_stage(&acc) {
        drop(locked);
        return self.refresh_lightweight_account_status(app, key, true).await;
      }
      Ok(Self::snapshot_from_locked(&locked))
    }
  }

  fn spawn_single_account_keep_ready_warmup(
    self: &Arc<Self>,
    app: &AppHandle,
    acc: AccountRecord,
    expected_gen: u64,
  ) {
    let key = AccountKey {
      provider_id: acc.provider_id.clone(),
      uuid: acc.uuid.clone(),
    };
    #[cfg(desktop)]
    if !Self::uses_native_direct_stage(&acc)
      && resolve_provider(&acc.provider_id).is_some_and(|s| s.info.enabled)
    {
      let mgr_pw = Arc::clone(self);
      let app_pw = app.clone();
      let acc_pw = acc.clone();
      let key_pw = key.clone();
      tauri::async_runtime::spawn(async move {
        let should_prewarm = {
          let locked = mgr_pw.inner.lock().await;
          let cur_gen = locked
            .account_keep_ready_gen
            .get(&key_pw)
            .copied()
            .unwrap_or(0);
          let still_on = locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key_pw.provider_id && a.uuid == key_pw.uuid && a.keep_ready);
          still_on && cur_gen == expected_gen && !locked.warm_pool.contains_key(&key_pw)
        };
        if should_prewarm {
          let _ = mgr_pw
            .prewarm_desktop_account_with_mode(&app_pw, acc_pw, PrewarmMode::KeepReady)
            .await;
        }
      });
    }
    if acc.provider_id.is_muse() && acc.auth_state == AuthState::Authenticated {
      let mgr_m = Arc::clone(self);
      let app_m = app.clone();
      let key_m = key;
      let uuid_m = acc.uuid;
      tauri::async_runtime::spawn(async move {
        let proxy_res = {
          let locked = mgr_m.inner.lock().await;
          let cur_gen = locked
            .account_keep_ready_gen
            .get(&key_m)
            .copied()
            .unwrap_or(0);
          let target_acc = locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == key_m.provider_id && a.uuid == key_m.uuid && a.keep_ready);
          if cur_gen != expected_gen {
            return;
          }
          match target_acc {
            Some(a) => Some(Self::resolve_account_effective_proxy_strict(&locked.store, a)),
            None => None,
          }
        };
        let Some(proxy_check) = proxy_res else {
          return;
        };
        let proxy_url = match proxy_check {
          Ok(p) => p,
          Err(err) => {
            let snap = {
              let mut locked = mgr_m.inner.lock().await;
              if locked
                .account_keep_ready_gen
                .get(&key_m)
                .copied()
                .unwrap_or(0)
                != expected_gen
              {
                return;
              }
              locked.keep_ready_errors.insert(key_m.clone(), err);
              locked.keep_ready_waiting_reasons.remove(&key_m);
              Self::snapshot_from_locked(&locked)
            };
            mgr_m.emit_snapshot(&app_m, &snap);
            return;
          }
        };
        if let Ok(cookie_hdr) = mgr_m.read_protocol_cookie_header_for_key(&app_m, &key_m).await {
          let still_valid = {
            let locked = mgr_m.inner.lock().await;
            locked
              .account_keep_ready_gen
              .get(&key_m)
              .copied()
              .unwrap_or(0)
              == expected_gen
              && locked
                .store
                .accounts
                .iter()
                .any(|a| a.provider_id == key_m.provider_id && a.uuid == key_m.uuid && a.keep_ready)
          };
          if !still_valid {
            // Do NOT remove from MUSE_PRIORITY_BY_ACCOUNT here: a newer keep_ready toggle
            // (e.g. rapid ON -> OFF -> ON) already owns the latest registration state.
            return;
          }
          crate::protocol_muse::sync_muse_priority_account_pool_key_gen(
            &uuid_m,
            expected_gen,
            Some(&cookie_hdr),
            proxy_url.as_ref(),
          );
        }
        let _ = mgr_m
          .run_muse_vm_keep_alive_tick_with_scope(
            &app_m,
            keep_alive::KeepAliveScope::SingleAccount(key_m),
            true,
            true,
          )
          .await;
      });
    }
  }

  pub async fn set_account_keep_ready(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
    enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let account_edit_lock = self.acquire_account_edit_lock_arc(&key);
    let _account_edit_guard = account_edit_lock.lock().await;
    let (next_gen, acc_opt, snap) = {
      let mut locked = self.inner.lock().await;
      let idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == provider_id && a.uuid == uuid)
        .ok_or_else(|| "未找到匹配的账号记录".to_string())?;
      let prev = locked.store.accounts[idx].keep_ready;
      let prev_updated = locked.store.accounts[idx].keep_ready_updated_at_ms;
      let mut candidate = locked.store.accounts[idx].clone();
      candidate.keep_ready = enabled;
      #[cfg(desktop)]
      Self::validate_keep_ready_for_candidate_locked(&locked, &candidate)?;
      let next_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
      locked.account_keep_ready_gen.insert(key.clone(), next_gen);
      locked.keep_ready_waiting_reasons.remove(&key);
      locked.keep_ready_errors.remove(&key);
      let my_edit_rev = locked.account_edit_revisions.get(&key).copied().unwrap_or(0) + 1;
      locked.account_edit_revisions.insert(key.clone(), my_edit_rev);
      let changed = prev != enabled;
      let save_rev = if changed {
        locked.store.accounts[idx].keep_ready = enabled;
        locked.store.accounts[idx].keep_ready_updated_at_ms = Some(now_ms());
        Some(self.bump_store_disk_revision())
      } else {
        None
      };
      let acc = locked.store.accounts[idx].clone();
      let snap = Self::snapshot_from_locked(&locked);
      drop(locked);
      if let Some(rev) = save_rev {
        if let Err(err) = self.persist_store_serialized(rev).await {
          let mut locked = self.inner.lock().await;
          if locked.account_edit_revisions.get(&key).copied() == Some(my_edit_rev) {
            if let Some(cur) = locked
              .store
              .accounts
              .iter_mut()
              .find(|a| a.provider_id == provider_id && a.uuid == uuid)
            {
              cur.keep_ready = prev;
              cur.keep_ready_updated_at_ms = prev_updated;
            }
            locked.account_edit_revisions.insert(key.clone(), my_edit_rev + 1);
            let rollback_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
            locked.account_keep_ready_gen.insert(key, rollback_gen);
          }
          return Err(err);
        }
        self.mark_store_dirty();
      }
      (next_gen, Some(acc), snap)
    };
    drop(_account_edit_guard);
    if let Some(acc) = acc_opt {
      if enabled {
        self.spawn_single_account_keep_ready_warmup(app, acc, next_gen);
      } else {
        if acc.provider_id.is_muse() {
          crate::protocol_muse::sync_muse_priority_account_pool_key_gen(
            &acc.uuid,
            next_gen,
            None,
            None,
          );
        }
        #[cfg(desktop)]
        self.schedule_retry_waiting_keep_ready_accounts(app);
      }
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn clear_account_data(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    if provider_id.is_cue() {
      self.stop_cue_realtime_listener(&uuid);
    }
    if provider_id.is_dot() {
      self.cancel_pending_dot_oauth_for_uuid(&uuid);
    }

    let profile_guard = self.profile_mutation_lock.lock().await;
    let (was_active, closed_desktop_view, dot_profile_dir) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先完成归属裁决".to_string());
      }
      let idx = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .ok_or_else(|| "未找到对应的账号记录".to_string())?;

      let active_matches = locked
        .active_slot
        .as_ref()
        .is_some_and(|s| s.account_key == key);
      if active_matches {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
      }

      locked.store.accounts[idx].auth_state = AuthState::LoggedOut;
      locked.store.accounts[idx].quota_detail = None;
      locked.store.accounts[idx].quota_text = None;
      locked.store.accounts[idx].quota_percent = None;
      locked.store.accounts[idx].avatar_url = None;
      locked.store.accounts[idx].cookie_expires_at_ms = None;
      locked.store.accounts[idx].cookie_session_only = false;
      locked.account_page_errors.remove(&key);
      locked.cookie_identity_hints.remove(&key);
      locked.vault_last_backup_at.remove(&key);
      locked.vault_last_heal_at.remove(&key);
      locked.keep_alive_last_at.remove(&key);
      locked.muse_vm_keep_alive_state.remove(&key);
      let logout_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
      locked.account_keep_ready_gen.insert(key.clone(), logout_gen);
      if key.provider_id.is_muse() {
        crate::protocol_muse::sync_muse_priority_account_pool_key_gen(&uuid, logout_gen, None, None);
        #[cfg(desktop)]
        {
          locked.muse_plugin_state.stop_bridge(&uuid);
        }
      }
      crate::cookie_vault::remove_account_cookies(&locked.app_data_dir, &key);
      Self::invalidate_account_cookie_cache(&key);
      crate::storage::remove_offloaded_avatars_for_uuid(&locked.store_path, &uuid);
      if locked.cue_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.cue_browser_waiting_uuid = None;
      }
      if locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.hark_browser_waiting_uuid = None;
      }
      if locked.dot_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
        locked.dot_browser_waiting_uuid = None;
        locked.dot_oauth_authorize_url = None;
      }
      if !locked.store.pending_login_clear.contains(&key) {
        locked.store.pending_login_clear.push(key.clone());
      }
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      self.persist_store_serialized(save_rev).await?;
      self.mark_store_dirty();
      let mut locked = self.inner.lock().await;

      #[cfg(desktop)]
      let closed = {
        locked.prewarm_failed.remove(&key);
        locked.keep_ready_waiting_reasons.remove(&key);
        locked.keep_ready_errors.remove(&key);
        locked.cookie_checked_at.remove(&key);
        locked.group_context_synced.retain(|(_, k), _| k != &key);
        let closed_network = self.close_muse_network_windows_for_account(app, &key);
        let closed_warm = if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
          Self::apply_desktop_layout_locked(app, &locked);
          true
        } else {
          false
        };
        closed_warm || closed_network
      };
      #[cfg(not(desktop))]
      let closed = false;

      let pdir = locked.app_data_dir.join("profiles").join(&uuid);
      (active_matches, closed, pdir)
    };

    if provider_id.is_dot() {
      crate::protocol_dot::clear_oauth_credentials(&dot_profile_dir);
    }

    #[cfg(desktop)]
    if provider_id.is_muse() {
      let bb = {
        let locked = self.inner.lock().await;
        Self::builtin_browser_state_from_locked(&locked)
      };
      Self::emit_to_shell(app, "builtin-browser-state", &bb);
    }

    if closed_desktop_view {
      tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    match self.delete_profile_for_key(app, &uuid).await {
      Ok(()) => {
        let save_rev = {
          let mut locked = self.inner.lock().await;
          locked.store.pending_login_clear.retain(|k| k != &key);
          self.bump_store_disk_revision()
        };
        self.persist_store_serialized(save_rev).await?;
        self.mark_store_dirty();
        drop(profile_guard);
        let snap = self.get_snapshot().await;
        if was_active {
          return self.switch_account_internal(app, key, false).await;
        }
        Ok(snap)
      }
      Err(err) => {
        let snap = self.get_snapshot().await;
        self.emit_snapshot(app, &snap);
        Err(err)
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_app_settings(
    self: &Arc<Self>,
    app: &AppHandle,
    minimize_to_tray: bool,
    raw_shortcut: &str,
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
    let shortcut = raw_shortcut.trim().to_string();
    if shortcut.chars().count() > 80 {
      return Err("全局快捷键长度过长".to_string());
    }
    let validated_quick_ask_shortcut = if let Some(raw_qa) = quick_ask_shortcut {
      let qa = raw_qa.trim().to_string();
      if qa.chars().count() > 80 {
        return Err("全局快问快捷键长度过长".to_string());
      }
      if !qa.is_empty() && !shortcut.is_empty() && qa.eq_ignore_ascii_case(&shortcut) {
        return Err("全局快问快捷键不能与主窗口呼出快捷键相同".to_string());
      }
      Some(qa)
    } else {
      None
    };

    let validated_custom_data = if let Some(raw_data) = reply_sound_custom_data_url {
      let trimmed = raw_data.trim().to_string();
      if trimmed.is_empty() {
        None
      } else if !trimmed.starts_with("data:audio/") {
        return Err("自定义通知音格式不支持，请选择常见音频文件".to_string());
      } else if trimmed.len() > 2_900_000 {
        return Err("自定义通知音文件过大，请选择 2MB 以内的音频".to_string());
      } else {
        Some(trimmed)
      }
    } else {
      None
    };

    let validated_custom_name = reply_sound_custom_name
      .map(|s| s.trim().chars().take(120).collect::<String>())
      .filter(|s| !s.is_empty());

    #[cfg(desktop)]
    let (global_shortcut_active, global_shortcut_error) = {
      let (old_shortcut, old_active) = {
        let locked = self.inner.lock().await;
        (
          locked.store.settings.global_shortcut.clone(),
          locked.global_shortcut_active,
        )
      };
      match Self::apply_global_shortcut_on(app, &shortcut).await {
        Ok(active) => (active, None),
        Err(err) => {
          if old_active && !old_shortcut.trim().is_empty() {
            let _ = Self::apply_global_shortcut_on(app, &old_shortcut).await;
          }
          return Err(err);
        }
      }
    };

    #[cfg(not(desktop))]
    let (global_shortcut_active, global_shortcut_error) = {
      let _ = app;
      (false, None)
    };

    let requested_muse_mode = match muse_approval_mode {
      Some(ref raw) if !raw.trim().is_empty() => Some(
        parse_muse_approval_mode(raw)
          .ok_or_else(|| "无效的 Muse 审批模式（可选 manual / smartSafe / approveAll）".to_string())?,
      ),
      _ => None,
    };
    let current_muse_mode = self.current_muse_approval_mode();
    let next_muse_mode = match (requested_muse_mode, auto_approve) {
      (Some(m), _) => m,
      (None, Some(true)) => {
        if current_muse_mode == crate::protocol_muse::MuseApprovalMode::ApproveAll {
          crate::protocol_muse::MuseApprovalMode::ApproveAll
        } else {
          crate::protocol_muse::MuseApprovalMode::SmartSafe
        }
      }
      (None, Some(false)) => crate::protocol_muse::MuseApprovalMode::Manual,
      (None, None) => current_muse_mode,
    };
    let next_auto_approve =
      next_muse_mode != crate::protocol_muse::MuseApprovalMode::Manual;

    let (
      my_settings_seq,
      save_rev,
      previous,
      next_isolate,
      next_max_warm,
      next_ui_zoom,
      next_persistent_keep_alive,
    ) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.settings.clone();
      let next_isolate = isolate_same_proxy_keep_alive.unwrap_or(previous.isolate_same_proxy_keep_alive);
      let next_max_warm = max_warm_desktop_views
        .map(normalize_max_warm_desktop_views)
        .unwrap_or_else(|| normalize_max_warm_desktop_views(previous.max_warm_desktop_views));
      let next_idle_reclaim = idle_reclaim_mins
        .map(normalize_idle_reclaim_mins)
        .unwrap_or_else(|| normalize_idle_reclaim_mins(previous.idle_reclaim_mins));
      let next_interval = silent_sync_interval_mins
        .map(|v| v.min(120))
        .unwrap_or(previous.silent_sync_interval_mins);
      let next_protocol = enable_protocol_transport.unwrap_or(previous.enable_protocol_transport);
      let next_ui_zoom = ui_zoom_percent
        .map(normalize_ui_zoom_percent)
        .unwrap_or_else(|| normalize_ui_zoom_percent(previous.ui_zoom_percent));
      let next_reply_notif =
        reply_notification_enabled.unwrap_or(previous.reply_notification_enabled);
      let next_reply_sound = reply_sound_enabled.unwrap_or(previous.reply_sound_enabled);
      let next_reply_preset = reply_sound_preset
        .as_deref()
        .map(normalize_reply_sound_preset)
        .unwrap_or_else(|| normalize_reply_sound_preset(&previous.reply_sound_preset));
      let next_reply_volume = reply_sound_volume
        .map(|v| v.min(100))
        .unwrap_or(previous.reply_sound_volume);
      let (next_custom_name, next_custom_data) = if clear_reply_sound_custom.unwrap_or(false) {
        remove_offloaded_custom_reply_sound(&locked.app_data_dir);
        (None, None)
      } else if let Some(data_url) = validated_custom_data {
        let cname = validated_custom_name
          .or_else(|| previous.reply_sound_custom_name.clone())
          .or_else(|| Some("自定义通知音".to_string()));
        write_offloaded_custom_reply_sound(&locked.app_data_dir, &data_url)?;
        (cname, Some(CUSTOM_REPLY_SOUND_FILE_SENTINEL.to_string()))
      } else {
        (
          previous.reply_sound_custom_name.clone(),
          previous.reply_sound_custom_data_url.clone(),
        )
      };
      let next_notify_bg_only =
        notify_only_when_background.unwrap_or(previous.notify_only_when_background);
      let next_persistent_keep_alive =
        persistent_keep_alive_enabled.unwrap_or(previous.persistent_keep_alive_enabled);
      let next_mask_account_email =
        mask_account_email.unwrap_or(previous.mask_account_email);
      let next_auto_quota_relay =
        auto_quota_relay_enabled.unwrap_or(previous.auto_quota_relay_enabled);
      let next_quick_ask_shortcut = validated_quick_ask_shortcut
        .clone()
        .unwrap_or_else(|| previous.quick_ask_shortcut.clone());
      let next_floating_ball = floating_ball_enabled.unwrap_or(previous.floating_ball_enabled);
      locked.store.settings.minimize_to_tray = minimize_to_tray;
      locked.store.settings.global_shortcut = shortcut;
      locked.store.settings.auto_approve = next_auto_approve;
      locked.store.settings.muse_approval_mode =
        Some(muse_approval_mode_str(next_muse_mode).to_string());
      locked.store.settings.isolate_same_proxy_keep_alive = next_isolate;
      locked.store.settings.max_warm_desktop_views = next_max_warm;
      locked.store.settings.idle_reclaim_mins = next_idle_reclaim;
      locked.store.settings.silent_sync_interval_mins = next_interval;
      locked.store.settings.enable_protocol_transport = next_protocol;
      locked.store.settings.ui_zoom_percent = next_ui_zoom;
      locked.store.settings.reply_notification_enabled = next_reply_notif;
      locked.store.settings.reply_sound_enabled = next_reply_sound;
      locked.store.settings.reply_sound_preset = next_reply_preset;
      locked.store.settings.reply_sound_volume = next_reply_volume;
      locked.store.settings.reply_sound_custom_name = next_custom_name;
      locked.store.settings.reply_sound_custom_data_url = next_custom_data;
      locked.store.settings.notify_only_when_background = next_notify_bg_only;
      locked.store.settings.persistent_keep_alive_enabled = next_persistent_keep_alive;
      locked.store.settings.mask_account_email = next_mask_account_email;
      locked.store.settings.auto_quota_relay_enabled = next_auto_quota_relay;
      locked.store.settings.quick_ask_shortcut = next_quick_ask_shortcut;
      locked.store.settings.floating_ball_enabled = next_floating_ball;
      let my_seq = self.settings_update_seq.fetch_add(1, Ordering::SeqCst) + 1;
      let save_rev = self.bump_store_disk_revision();
      (
        my_seq,
        save_rev,
        previous,
        next_isolate,
        next_max_warm,
        next_ui_zoom,
        next_persistent_keep_alive,
      )
    };

    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      if self.settings_update_seq.load(Ordering::SeqCst) == my_settings_seq {
        let s = &mut locked.store.settings;
        s.minimize_to_tray = previous.minimize_to_tray;
        s.global_shortcut = previous.global_shortcut;
        s.auto_approve = previous.auto_approve;
        s.muse_approval_mode = previous.muse_approval_mode.clone();
        s.isolate_same_proxy_keep_alive = previous.isolate_same_proxy_keep_alive;
        s.max_warm_desktop_views = previous.max_warm_desktop_views;
        s.idle_reclaim_mins = previous.idle_reclaim_mins;
        s.silent_sync_interval_mins = previous.silent_sync_interval_mins;
        s.enable_protocol_transport = previous.enable_protocol_transport;
        s.ui_zoom_percent = previous.ui_zoom_percent;
        s.reply_notification_enabled = previous.reply_notification_enabled;
        s.reply_sound_enabled = previous.reply_sound_enabled;
        s.reply_sound_preset = previous.reply_sound_preset;
        s.reply_sound_volume = previous.reply_sound_volume;
        s.reply_sound_custom_name = previous.reply_sound_custom_name;
        s.reply_sound_custom_data_url = previous.reply_sound_custom_data_url;
        s.notify_only_when_background = previous.notify_only_when_background;
        s.persistent_keep_alive_enabled = previous.persistent_keep_alive_enabled;
        s.mask_account_email = previous.mask_account_email;
        s.auto_quota_relay_enabled = previous.auto_quota_relay_enabled;
        s.quick_ask_shortcut = previous.quick_ask_shortcut;
        s.floating_ball_enabled = previous.floating_ball_enabled;
      }
      return Err(err);
    }

    #[cfg(desktop)]
    {
      if let Some(ref qa_shortcut) = validated_quick_ask_shortcut {
        if let Err(err) = Self::apply_quick_ask_shortcut_on(app, qa_shortcut).await {
          let _ = Self::apply_quick_ask_shortcut_on(app, &previous.quick_ask_shortcut).await;
          let mut locked = self.inner.lock().await;
          locked.store.settings.quick_ask_shortcut = previous.quick_ask_shortcut.clone();
          let rev = self.bump_store_disk_revision();
          drop(locked);
          let _ = self.persist_store_serialized(rev).await;
          return Err(err);
        }
      }
      if let Some(fb_enabled) = floating_ball_enabled {
        if fb_enabled != previous.floating_ball_enabled {
          let _ = Self::sync_floating_ball_window(app, fb_enabled);
        }
      }
    }

    let (snap, warm_labels, should_trigger_prewarm) = {
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      #[cfg(desktop)]
      if next_isolate {
        if let Some(active_key) = locked.active_slot.as_ref().map(|s| s.account_key.clone()) {
          Self::evict_same_proxy_group_warm_entries(app, &mut locked, &active_key);
        } else {
          let mut seen_groups: HashSet<(ProviderId, String)> = HashSet::new();
          let needs_auth_members = Self::group_needs_auth_members(&locked);
          let mut entries: Vec<(AccountKey, u64)> = locked
            .warm_pool
            .iter()
            .map(|(k, e)| (k.clone(), e.last_used_ms))
            .collect();
          entries.sort_by_key(|(_, ts)| std::cmp::Reverse(*ts));
          for (k, _) in entries {
            let group = Self::proxy_group_for_key(&locked, &k);
            if !seen_groups.insert(group)
              && !Self::has_active_work(&locked, &k)
              && !needs_auth_members.contains(&k)
            {
              if let Some(entry) = locked.warm_pool.remove(&k) {
                Self::close_warm_entry(app, entry);
              }
            }
          }
        }
      }
      #[cfg(desktop)]
      if next_max_warm < previous.max_warm_desktop_views {
        Self::evict_warm_pool_if_needed(app, &mut locked, None, next_max_warm as usize);
      }
      self.minimize_to_tray.store(minimize_to_tray, Ordering::SeqCst);
      self.auto_approve.store(next_auto_approve, Ordering::SeqCst);
      self
        .muse_approval_mode
        .store(muse_approval_mode_to_u8(next_muse_mode), Ordering::SeqCst);
      self
        .persistent_keep_alive_enabled
        .store(next_persistent_keep_alive, Ordering::SeqCst);
      self.ui_zoom_percent.store(next_ui_zoom, Ordering::SeqCst);
      locked.global_shortcut_active = global_shortcut_active;
      locked.global_shortcut_error = global_shortcut_error;
      #[cfg(desktop)]
      if let Some(conflict_msg) = Self::keep_ready_settings_conflict_notice(&locked) {
        locked.notice = Some(conflict_msg);
      }
      #[cfg(desktop)]
      let labels = locked
        .warm_pool
        .values()
        .map(|e| e.webview_label.clone())
        .collect::<Vec<_>>();
      #[cfg(not(desktop))]
      let labels: Vec<String> = Vec::new();
      (
        Self::snapshot_from_locked(&locked),
        labels,
        (previous.isolate_same_proxy_keep_alive && !next_isolate)
          || next_max_warm > previous.max_warm_desktop_views,
      )
    };

    #[cfg(desktop)]
    {
      let sync_js = format!(
        "(() => {{ try {{ window.__maamAutoApprove = {}; if (typeof window.__maamSyncAutoApproveWatcher === 'function') window.__maamSyncAutoApproveWatcher(); if (window.__maamAutoApprove && typeof window.__maamScanAutoApprove === 'function') window.__maamScanAutoApprove(); }} catch (_) {{}} }})()",
        if next_auto_approve { "true" } else { "false" }
      );
      for label in &warm_labels {
        if let Some(wv) = app.get_webview(label) {
          let _ = wv.eval(&sync_js);
        }
      }
      Self::apply_ui_zoom_to_webviews(app, snap.settings.ui_zoom_percent, &warm_labels);
      if should_trigger_prewarm {
        let mgr_prewarm = Arc::clone(self);
        let app_prewarm = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
        });
      }
    }
    #[cfg(not(desktop))]
    {
      Self::apply_ui_zoom_to_webviews(app, snap.settings.ui_zoom_percent, &warm_labels);
      let _ = (warm_labels, should_trigger_prewarm);
    }

    if snap.settings.reply_notification_enabled {
      let app_perm = app.clone();
      let _ = tokio::task::spawn_blocking(move || {
        use tauri_plugin_notification::{NotificationExt, PermissionState};
        let notif = app_perm.notification();
        if matches!(
          notif.permission_state(),
          Ok(PermissionState::Prompt | PermissionState::PromptWithRationale)
        ) {
          let _ = notif.request_permission();
        }
      });
    }

    Ok(snap)
  }

  pub async fn reveal_downloaded_file(&self, download_id: u64) -> Result<(), String> {
    #[cfg(desktop)]
    {
      let path = self
        .recent_downloads
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&download_id)
        .cloned()
        .ok_or_else(|| "未找到对应的下载文件记录".to_string())?;
      platform::reveal_path_in_file_manager(&path)
    }
    #[cfg(not(desktop))]
    {
      let _ = download_id;
      Err("当前平台不支持打开本地文件夹".to_string())
    }
  }

  #[cfg_attr(target_os = "macos", allow(dead_code))]
  fn collect_provider_cookie_urls(spec: &ProviderSpec) -> Vec<Url> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    if let Ok(u) = Url::parse(&spec.info.entry_url) {
      if seen.insert(u.as_str().to_string()) {
        urls.push(u);
      }
    }
    for host in &spec.allowed_hosts {
      let clean = host.trim().trim_start_matches('.').to_ascii_lowercase();
      if clean.is_empty() {
        continue;
      }
      if let Ok(u) = Url::parse(&format!("https://{clean}/")) {
        if seen.insert(u.as_str().to_string()) {
          urls.push(u);
        }
      }
    }
    urls
  }

}

const CHATS_HISTORY_SHARD_FILE: &str = "chats_history.json";
const NOTES_STORE_SHARD_FILE: &str = "notes_store.json";
const SHARD_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatsHistoryShard {
  #[serde(default)]
  version: u32,
  #[serde(default)]
  group_chats: ChatHistory<GroupChatRecord>,
  #[serde(default)]
  cue_direct_chats: ChatHistory<CueDirectChatRecord>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NotesStoreShard {
  #[serde(default)]
  version: u32,
  #[serde(default)]
  notes: Vec<NoteRecord>,
}

fn hash_notes_into<H: std::hash::Hasher>(notes: &[NoteRecord], h: &mut H) {
  use std::hash::Hash;
  notes.len().hash(h);
  for n in notes {
    (
      &n.id,
      &n.title,
      n.content.len(),
      &n.content,
      &n.tags,
      n.pinned,
      &n.source_label,
      n.created_at_ms,
      n.updated_at_ms,
    )
      .hash(h);
  }
}

fn hash_notes(notes: &[NoteRecord]) -> u64 {
  use std::hash::Hasher;
  let mut h = std::collections::hash_map::DefaultHasher::new();
  hash_notes_into(notes, &mut h);
  h.finish()
}

fn write_json_file_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
  use std::io::Write;
  if let Some(parent) = path.parent() {
    std::fs::create_dir_all(parent).map_err(|e| format!("创建存储目录失败: {e}"))?;
  }
  let bytes = serde_json::to_vec(value).map_err(|e| format!("序列化分片数据失败: {e}"))?;
  let tmp_name = format!(
    "{}.tmp.{}",
    path
      .file_name()
      .and_then(|n| n.to_str())
      .unwrap_or("shard.json"),
    Uuid::new_v4().simple()
  );
  let tmp_path = path.with_file_name(tmp_name);
  let write_res = (|| -> std::io::Result<()> {
    let mut file = std::fs::File::create(&tmp_path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
  })();
  if let Err(err) = write_res {
    let _ = std::fs::remove_file(&tmp_path);
    return Err(format!("写入分片临时文件失败: {err}"));
  }
  if let Err(err) = std::fs::rename(&tmp_path, path) {
    #[cfg(windows)]
    {
      if path.exists() {
        let _ = std::fs::remove_file(path);
        if std::fs::rename(&tmp_path, path).is_ok() {
          return Ok(());
        }
      }
    }
    let _ = std::fs::remove_file(&tmp_path);
    return Err(format!("替换分片文件失败: {err}"));
  }
  Ok(())
}

fn recover_stale_inflight_messages(messages: &mut [GroupChatMessage]) {
  for msg in messages {
    if matches!(
      msg.status,
      GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
    ) {
      if msg.content.trim().is_empty() {
        msg
          .error
          .get_or_insert_with(|| "上次应用退出时未完成生成".to_string());
        msg.status = GroupReplyStatus::Error;
      } else {
        msg.status = GroupReplyStatus::Done;
      }
    } else if msg.status == GroupReplyStatus::WaitingApproval && msg.pending_approval.is_none() {
      msg
        .error
        .get_or_insert_with(|| "上次授权请求状态不完整".to_string());
      msg.status = GroupReplyStatus::Error;
    }
  }
}

fn load_sharded_history_into_store(app_data_dir: &Path, store: &mut AccountsStoreFile) {
  let chats_path = app_data_dir.join(CHATS_HISTORY_SHARD_FILE);
  if store.group_chats.is_empty() && store.cue_direct_chats.is_empty() && chats_path.exists() {
    match std::fs::read(&chats_path)
      .ok()
      .and_then(|bytes| serde_json::from_slice::<ChatsHistoryShard>(&bytes).ok())
    {
      Some(mut shard) => {
        for chat in &mut shard.group_chats {
          recover_stale_inflight_messages(&mut chat.messages);
        }
        for chat in &mut shard.cue_direct_chats {
          recover_stale_inflight_messages(&mut chat.messages);
          for topic in &mut chat.archived_topics {
            recover_stale_inflight_messages(&mut topic.messages);
          }
        }
        store.group_chats = shard.group_chats;
        store.cue_direct_chats = shard.cue_direct_chats;
      }
      None => {
        crate::applog!("[store-shard] failed to parse {}", chats_path.display());
      }
    }
  }
  let notes_path = app_data_dir.join(NOTES_STORE_SHARD_FILE);
  if store.notes.is_empty() && notes_path.exists() {
    match std::fs::read(&notes_path)
      .ok()
      .and_then(|bytes| serde_json::from_slice::<NotesStoreShard>(&bytes).ok())
    {
      Some(shard) => {
        store.notes = shard.notes;
      }
      None => {
        crate::applog!("[store-shard] failed to parse {}", notes_path.display());
      }
    }
  }
}

fn save_store_sharded_atomic(
  store_path: &Path,
  store: &AccountsStoreFile,
  last_chats_sig: &std::sync::Mutex<Option<(String, String)>>,
  last_notes_sig: &std::sync::Mutex<Option<u64>>,
) -> Result<(), String> {
  let app_data_dir = store_path.parent().unwrap_or_else(|| Path::new("."));
  let chats_path = app_data_dir.join(CHATS_HISTORY_SHARD_FILE);
  let notes_path = app_data_dir.join(NOTES_STORE_SHARD_FILE);

  let chats_sig = (store.group_chats.version(), store.cue_direct_chats.version());
  let need_chats = !chats_path.exists()
    || last_chats_sig
      .lock()
      .ok()
      .and_then(|g| g.clone())
      .as_ref()
      != Some(&chats_sig);
  if need_chats {
    let shard = ChatsHistoryShard {
      version: SHARD_SCHEMA_VERSION,
      group_chats: store.group_chats.clone(),
      cue_direct_chats: store.cue_direct_chats.clone(),
    };
    write_json_file_atomic(&chats_path, &shard)?;
    if let Ok(mut g) = last_chats_sig.lock() {
      *g = Some(chats_sig);
    }
  }

  let notes_sig = hash_notes(&store.notes);
  let need_notes = !notes_path.exists()
    || last_notes_sig.lock().ok().and_then(|g| *g) != Some(notes_sig);
  if need_notes {
    let shard = NotesStoreShard {
      version: SHARD_SCHEMA_VERSION,
      notes: store.notes.clone(),
    };
    write_json_file_atomic(&notes_path, &shard)?;
    if let Ok(mut g) = last_notes_sig.lock() {
      *g = Some(notes_sig);
    }
  }

  // Keep accounts.json compact while shards hold append-heavy chat history and notes.
  let mut compact = store.clone();
  compact.group_chats = ChatHistory::default();
  compact.cue_direct_chats = ChatHistory::default();
  compact.notes = Vec::new();
  save_store_atomic(store_path, &compact)
}

#[cfg(any(desktop, test))]
fn select_temp_probe_subscription_node(
  pool: &ProxyPool,
  probe_uuid: &str,
  preferred_node_id: Option<&str>,
) -> Option<(crate::storage::SubscriptionNode, &'static str)> {
  let clean_pref = preferred_node_id.map(str::trim).filter(|s| !s.is_empty());
  if let Some(pref) = clean_pref {
    if pref.starts_with("manual:") {
      return None;
    }
    let node = pool
      .subscription_nodes
      .iter()
      .find(|n| n.id == pref && n.enabled && n.unsupported.is_none())?;
    return Some((node.clone(), "固定"));
  }
  let runnable: Vec<&crate::storage::SubscriptionNode> = pool
    .subscription_nodes
    .iter()
    .filter(|n| n.enabled && n.unsupported.is_none())
    .collect();
  if runnable.is_empty() {
    return None;
  }
  let idx = crate::proxy_bridge::hash_pool_node_index(probe_uuid, runnable.len());
  let mode_label = if pool.dynamic_rotating {
    "动态轮换"
  } else {
    "自动"
  };
  Some((runnable[idx].clone(), mode_label))
}

#[cfg(test)]
mod sharded_store_tests {
  use super::*;

  #[tokio::test]
  async fn sharded_store_save_reload_and_legacy_single_file_migration() {
    let dir = std::env::temp_dir().join(format!("maam-shard-test-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store_path = dir.join("accounts.json");

    // 1. Seed a legacy single-file accounts.json with embedded chats and notes (no shard files).
    let mut legacy = AccountsStoreFile::default();
    let acc_key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "11111111-1111-4111-8111-111111111111".to_string(),
    };
    legacy.accounts.push(AccountRecord {
      provider_id: acc_key.provider_id.clone(),
      uuid: acc_key.uuid.clone(),
      alias: "测试账号".to_string(),
      remark: None,
      account_email: None,
      account_email_manual: false,
      agent_name: None,
      created_at_ms: 100,
      auto_alias: false,
      proxy_url: None,
      proxy_via_relay: false,
      proxy_pool_id: None,
      proxy_pool_node_id: None,
      proxy_session_nonce: None,
      timezone: None,
      avatar_url: None,
      quota_text: None,
      quota_percent: None,
      quota_detail: None,
      auth_state: AuthState::Authenticated,
      auth_updated_at_ms: 100,
      cookie_expires_at_ms: None,
      cookie_session_only: false,
      lightweight_chat: false,
      keep_ready: false,
      keep_ready_updated_at_ms: None,
      cue_agents: Vec::new(),
      active_cue_agent_uid: None,
    });
    legacy.group_chats.push(GroupChatRecord {
      id: "grp-1".to_string(),
      name: "研发群".to_string(),
      members: vec![acc_key.clone()],
      member_roles: Vec::new(),
      shared_context: "ctx".to_string(),
      shared_skills: Vec::new(),
      thread_bindings: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 1,
      commander: None,
      messages: Vec::new(),
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
      created_at_ms: 100,
    });
    legacy.cue_direct_chats.push(CueDirectChatRecord {
      provider_id: Some(acc_key.provider_id.clone()),
      account_uuid: acc_key.uuid.clone(),
      thread_url: Some("https://muse.ai/chat/1".to_string()),
      last_remote_event_id: None,
      active_topic_id: None,
      active_topic_title: None,
      archived_topics: Vec::new(),
      messages: Vec::new(),
    });
    legacy.notes.push(NoteRecord {
      id: "note-1".to_string(),
      title: "架构笔记".to_string(),
      content: "分片存储验证".to_string(),
      tags: vec!["perf".to_string()],
      pinned: true,
      source_label: None,
      created_at_ms: 100,
      updated_at_ms: 100,
    });
    save_store_atomic(&store_path, &legacy).unwrap();
    assert!(!dir.join(CHATS_HISTORY_SHARD_FILE).exists());
    assert!(!dir.join(NOTES_STORE_SHARD_FILE).exists());

    // 2. Legacy load migrates transparently into memory.
    let mgr = SessionManager::new(dir.clone());
    {
      let locked = mgr.inner.lock().await;
      assert_eq!(locked.store.group_chats.len(), 1);
      assert_eq!(locked.store.cue_direct_chats.len(), 1);
      assert_eq!(locked.store.notes.len(), 1);
    }

    // 3. Flush persists chats_history.json & notes_store.json and compacts accounts.json.
    mgr.schedule_debounced_store_save();
    mgr.flush_pending_store_save().await.unwrap();
    assert!(dir.join(CHATS_HISTORY_SHARD_FILE).exists());
    assert!(dir.join(NOTES_STORE_SHARD_FILE).exists());

    let compact_disk = load_or_migrate_store(&store_path).store;
    assert!(compact_disk.group_chats.is_empty());
    assert!(compact_disk.cue_direct_chats.is_empty());
    assert!(compact_disk.notes.is_empty());

    // 4. Reloading via SessionManager::new restores all sharded data identically,
    //    and recovers any stale in-flight messages left from an unclean exit.
    {
      let chats_path = dir.join(CHATS_HISTORY_SHARD_FILE);
      let mut shard: ChatsHistoryShard =
        serde_json::from_slice(&std::fs::read(&chats_path).unwrap()).unwrap();
      shard.group_chats[0].messages.push(GroupChatMessage {
        id: "m-inflight-empty".to_string(),
        role: "assistant".to_string(),
        sender: Some(acc_key.clone()),
        sender_name: "测试账号".to_string(),
        content: String::new(),
        created_at_ms: 101,
        status: GroupReplyStatus::Streaming,
        targets: Vec::new(),
        error: None,
        stage_label: None,
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
      });
      shard.cue_direct_chats[0].messages.push(GroupChatMessage {
        id: "m-inflight-partial".to_string(),
        role: "assistant".to_string(),
        sender: Some(acc_key.clone()),
        sender_name: "测试账号".to_string(),
        content: "partial text".to_string(),
        created_at_ms: 102,
        status: GroupReplyStatus::Streaming,
        targets: Vec::new(),
        error: None,
        stage_label: None,
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: Vec::new(),
      });
      write_json_file_atomic(&chats_path, &shard).unwrap();
    }
    let mgr2 = SessionManager::new(dir.clone());
    {
      let locked = mgr2.inner.lock().await;
      assert_eq!(locked.store.group_chats.len(), 1);
      assert_eq!(locked.store.group_chats[0].name, "研发群");
      assert_eq!(
        locked.store.group_chats[0].messages[0].status,
        GroupReplyStatus::Error
      );
      assert!(locked.store.group_chats[0].messages[0].error.is_some());
      assert_eq!(locked.store.cue_direct_chats.len(), 1);
      assert_eq!(
        locked.store.cue_direct_chats[0].account_uuid,
        "11111111-1111-4111-8111-111111111111"
      );
      assert_eq!(
        locked.store.cue_direct_chats[0].messages[0].status,
        GroupReplyStatus::Done
      );
      assert_eq!(locked.store.notes.len(), 1);
      assert_eq!(locked.store.notes[0].title, "架构笔记");
    }

    // 5. Structural snapshot hash reflects mutations without JSON serialization.
    let mut snap = mgr2.get_snapshot().await;
    let h0 = SessionManager::compute_snapshot_hash(&snap);
    assert_ne!(h0, 0);
    assert_eq!(SessionManager::compute_snapshot_hash(&snap), h0);
    snap.notice = Some("changed".to_string());
    let h1 = SessionManager::compute_snapshot_hash(&snap);
    assert_ne!(h1, h0);
    snap.notes[0].title = "新标题".to_string();
    let h2 = SessionManager::compute_snapshot_hash(&snap);
    assert_ne!(h2, h1);
    snap.settings.mask_account_email = true;
    let h3 = SessionManager::compute_snapshot_hash(&snap);
    assert_ne!(h3, h2);

    // 6. SessionManager::new initializes self_hosted_rt outbox dir so early failures persist.
    mgr2
      .self_hosted_rt
      .enqueue_outbox_event(crate::self_hosted_sync::PendingOutboxEvent {
        event_id: "evt-startup-1".to_string(),
        kind: "group_delete".to_string(),
        entity_id: "grp-1".to_string(),
        payload: crate::self_hosted_sync::SyncEventPayload::GroupDelete {
          group_id: "grp-1".to_string(),
          deleted_at_ms: 100,
        },
        created_at_ms: 100,
      });
    assert!(dir.join("self_hosted_outbox.json").exists());

    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn select_temp_probe_subscription_node_handles_unassigned_pools() {
    let mk_node = |id: &str, enabled: bool, unsupported: Option<&str>| {
      crate::storage::SubscriptionNode {
        id: id.to_string(),
        name: format!("Node-{id}"),
        protocol: "vless".to_string(),
        server: "example.com".to_string(),
        port: 443,
        outbound: serde_json::json!({}),
        enabled,
        unsupported: unsupported.map(str::to_string),
      }
    };
    let pool = ProxyPool {
      id: "pool-unassigned".to_string(),
      name: "Unassigned".to_string(),
      proxies: Vec::new(),
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: vec![
        mk_node("n-disabled", false, None),
        mk_node("n-unsup", true, Some("bad")),
        mk_node("n-ok", true, None),
      ],
      subscription_updated_at_ms: None,
      bypass_tun: true,
      dynamic_rotating: false,
      updated_at_ms: 1,
    };

    let auto_pick = select_temp_probe_subscription_node(&pool, "probe000", None).unwrap();
    assert_eq!(auto_pick.0.id, "n-ok");
    assert_eq!(auto_pick.1, "自动");

    let pinned_pick = select_temp_probe_subscription_node(&pool, "probe000", Some("n-ok")).unwrap();
    assert_eq!(pinned_pick.0.id, "n-ok");
    assert_eq!(pinned_pick.1, "固定");

    assert!(select_temp_probe_subscription_node(&pool, "probe000", Some("n-disabled")).is_none());
    assert!(select_temp_probe_subscription_node(&pool, "probe000", Some("n-unsup")).is_none());
    assert!(select_temp_probe_subscription_node(&pool, "probe000", Some("manual:http://1.2.3.4")).is_none());
  }
}
