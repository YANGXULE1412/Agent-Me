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
  AuthState, CloudSyncProvider, ConflictItem, CueDirectChatRecord, CustomProviderRecord,
  DirectApprovalRequest, DirectChatTopic, ExternalAgentKind, ExternalAgentRecord, GroupChatRecord,
  GroupMediaAttachment, GroupMemberRole, GroupReplyStatus, GroupSharedSkill, GroupWorkflowMode,
  NoteRecord, PromptTemplate, ProxyPool, QuotaDetail, SubscriptionNode,
  CUSTOM_REPLY_SOUND_FILE_SENTINEL,
};
use serde::Serialize;
#[cfg(desktop)]
use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(desktop)]
use tauri::Manager;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

pub const APP_TITLE: &str = "AgentMe";
const MAX_GROUP_MEMBERS: usize = 30;
const REVIEW_INLINE_CHAR_LIMIT: usize = 1200;
const REVIEW_FALLBACK_CHAR_LIMIT: usize = 4500;
#[cfg_attr(not(desktop), allow(dead_code))]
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


mod auth_flows;
mod direct_chat;
mod group_chat;
mod integrations;
mod keep_alive;
mod notes_ops;
mod scheduler;
mod sync_ops;
mod webview_lifecycle;
mod webview_scripts;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
use webview_scripts::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountPageError {
  pub provider_id: ProviderId,
  pub uuid: String,
  pub message: String,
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
  pub group_chats: Vec<GroupChatRecord>,
  pub active_group_id: Option<String>,
  pub external_agents: Vec<ExternalAgentRecord>,
  pub cue_direct_chats: Vec<CueDirectChatRecord>,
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
  pub self_hosted_sync_status: crate::self_hosted_sync::SelfHostedSyncStatus,
  #[serde(default)]
  pub keep_ready_statuses: Vec<AccountKeepReadyStatus>,
  #[serde(default)]
  pub active_routes: Vec<AccountActiveRoute>,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPoolNodeTestResult {
  #[serde(skip_serializing_if = "Option::is_none")]
  pub node_id: Option<String>,
  pub proxy: String,
  pub ok: bool,
  pub latency_ms: u64,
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
  builtin_browser_active_label: Option<String>,
}

#[cfg(desktop)]
struct WarmDesktopEntry {
  account_key: AccountKey,
  view_instance_id: u64,
  webview_label: String,
  popup_label: Option<String>,
  paint_ready: bool,
  input_ready: bool,
  paint_ready_flag: Arc<AtomicBool>,
  input_ready_flag: Arc<AtomicBool>,
  staged_painted: bool,
  navigation_reached: bool,
  load_gen: Arc<AtomicU64>,
  last_url: Option<Url>,
  captured_identity_hint: Option<String>,
  watcher_running: bool,
  probe_notify: Arc<tokio::sync::Notify>,
  last_used_ms: u64,
  alive_flag: Arc<AtomicBool>,
  suspended: AtomicBool,
  last_bounds: std::sync::Mutex<Option<(i32, i32, u32, u32)>>,
  input_frozen: AtomicBool,
  profile_verified: bool,
  is_hidden: AtomicBool,
  direct_control_active: AtomicBool,
  memory_low: AtomicBool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct MuseVmKeepAliveState {
  pub last_attempt_ms: u64,
  pub last_success_ms: u64,
  pub consecutive_failures: u32,
  pub next_retry_after_ms: u64,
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

struct InnerState {
  store_path: PathBuf,
  app_data_dir: PathBuf,
  store: AccountsStoreFile,
  conflicts: Vec<ConflictItem>,
  selected_provider_id: ProviderId,
  active_slot: Option<ActiveSessionSlot>,
  last_active_per_provider: HashMap<ProviderId, AccountKey>,
  #[cfg(desktop)]
  warm_pool: HashMap<AccountKey, WarmDesktopEntry>,
  #[cfg(desktop)]
  prewarm_failed: HashSet<AccountKey>,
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
  #[cfg(desktop)]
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
  builtin_browser_tabs: Vec<BuiltinBrowserTabEntry>,
  #[cfg(desktop)]
  builtin_browser_active_tab_id: Option<String>,
  #[cfg(desktop)]
  builtin_browser_next_tab_seq: u64,
  #[cfg(desktop)]
  builtin_browser_applied_proxy: Option<String>,
  #[cfg(desktop)]
  builtin_browser_recoverable_tabs: Vec<(String, String)>,
  account_keep_ready_gen: HashMap<AccountKey, u64>,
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
    eprintln!(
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
    primary_url: Option<String>,
    fallback_url: Option<String>,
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

pub struct SessionManager {
  current_seq: Arc<AtomicU64>,
  active_view_id: Arc<AtomicU64>,
  view_counter: AtomicU64,
  last_sync_timestamp: AtomicU64,
  minimize_to_tray: AtomicBool,
  auto_approve: AtomicBool,
  persistent_keep_alive_enabled: AtomicBool,
  ui_zoom_percent: AtomicU16,
  protocol_capture: AtomicBool,
  main_window_focused: AtomicBool,
  singbox_ready: AtomicBool,
  notification_seq: std::sync::atomic::AtomicI32,
  notification_targets: std::sync::Mutex<HashMap<i32, NotificationClickTarget>>,
  alerted_account_states: std::sync::Mutex<HashSet<(AccountKey, String)>>,
  store_mutation_version: AtomicU64,
  last_pushed_mutation_version: AtomicU64,
  cloud_push_notify: Arc<tokio::sync::Notify>,
  store_save_dirty: Arc<AtomicBool>,
  store_save_notify: Arc<tokio::sync::Notify>,
  store_disk_write_lock: tokio::sync::Mutex<()>,
  store_disk_revision: AtomicU64,
  store_disk_written_revision: AtomicU64,
  settings_update_seq: AtomicU64,
  #[cfg(test)]
  force_disk_write_error: AtomicBool,
  last_emitted_snapshot_hash: AtomicU64,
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
  builtin_browser_cancel: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
  #[cfg(desktop)]
  builtin_browser_paused: Arc<AtomicBool>,
  #[cfg(desktop)]
  builtin_browser_pause_notify: Arc<tokio::sync::Notify>,
  #[cfg(desktop)]
  builtin_browser_proxy_rebuild_seq: AtomicU64,
  #[cfg(desktop)]
  im_channels: Arc<crate::im_channel::ImChannelRuntime>,
  self_hosted_rt: Arc<crate::self_hosted_sync::SelfHostedRealtimeRuntime>,
  inner: Mutex<InnerState>,
}

impl SessionManager {
  pub fn new(app_data_dir: PathBuf) -> Self {
    let store_path = app_data_dir.join("accounts.json");
    let mut loaded = load_or_migrate_store(&store_path);
    let mut healed_task_names = false;
    for acc in &mut loaded.store.accounts {
      if acc.agent_name.as_deref().is_some_and(Self::is_task_like_agent_name) {
        acc.agent_name = None;
        healed_task_names = true;
      }
      if Self::is_task_like_agent_name(&acc.alias) {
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
    if healed_task_names {
      let _ = save_store_atomic(&store_path, &loaded.store);
    }
    crate::providers::sync_custom_providers(&loaded.store.custom_providers);
    let initial_minimize = loaded.store.settings.minimize_to_tray;
    let initial_auto_approve = loaded.store.settings.auto_approve;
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
    let browser_bridge =
      crate::browser_bridge::BrowserBridgeRuntime::new(app_data_dir.clone(), initial_bridge_cfg);
    #[cfg(desktop)]
    let im_channels = crate::im_channel::ImChannelRuntime::new();
    let self_hosted_rt = crate::self_hosted_sync::SelfHostedRealtimeRuntime::new();

    Self {
      current_seq: Arc::new(AtomicU64::new(1)),
      active_view_id: Arc::new(AtomicU64::new(0)),
      view_counter: AtomicU64::new(1),
      last_sync_timestamp: AtomicU64::new(0),
      minimize_to_tray: AtomicBool::new(initial_minimize),
      auto_approve: AtomicBool::new(initial_auto_approve),
      persistent_keep_alive_enabled: AtomicBool::new(initial_persistent_keep_alive),
      ui_zoom_percent: AtomicU16::new(initial_ui_zoom),
      protocol_capture: AtomicBool::new(false),
      main_window_focused: AtomicBool::new(true),
      singbox_ready: AtomicBool::new(false),
      notification_seq: std::sync::atomic::AtomicI32::new(100),
      notification_targets: std::sync::Mutex::new(HashMap::new()),
      alerted_account_states: std::sync::Mutex::new(HashSet::new()),
      store_mutation_version: AtomicU64::new(0),
      last_pushed_mutation_version: AtomicU64::new(0),
      cloud_push_notify: Arc::new(tokio::sync::Notify::new()),
      store_save_dirty: Arc::new(AtomicBool::new(false)),
      store_save_notify: Arc::new(tokio::sync::Notify::new()),
      store_disk_write_lock: tokio::sync::Mutex::new(()),
      store_disk_revision: AtomicU64::new(0),
      store_disk_written_revision: AtomicU64::new(0),
      settings_update_seq: AtomicU64::new(0),
      #[cfg(test)]
      force_disk_write_error: AtomicBool::new(false),
      last_emitted_snapshot_hash: AtomicU64::new(0),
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
      builtin_browser_cancel: std::sync::Mutex::new(None),
      #[cfg(desktop)]
      builtin_browser_paused: Arc::new(AtomicBool::new(false)),
      #[cfg(desktop)]
      builtin_browser_pause_notify: Arc::new(tokio::sync::Notify::new()),
      #[cfg(desktop)]
      builtin_browser_proxy_rebuild_seq: AtomicU64::new(0),
      #[cfg(desktop)]
      im_channels,
      self_hosted_rt,
      inner: Mutex::new(InnerState {
        store_path,
        app_data_dir,
        store: loaded.store,
        conflicts: loaded.conflicts,
        selected_provider_id: initial_provider,
        active_slot: None,
        last_active_per_provider: HashMap::new(),
        #[cfg(desktop)]
        warm_pool: HashMap::new(),
        #[cfg(desktop)]
        prewarm_failed: HashSet::new(),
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
        #[cfg(desktop)]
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
        builtin_browser_direct_control: true,
        #[cfg(desktop)]
        builtin_browser_tabs: Vec::new(),
        #[cfg(desktop)]
        builtin_browser_active_tab_id: None,
        #[cfg(desktop)]
        builtin_browser_next_tab_seq: 1,
        #[cfg(desktop)]
        builtin_browser_applied_proxy: None,
        #[cfg(desktop)]
        builtin_browser_recoverable_tabs: Vec::new(),
        account_keep_ready_gen: HashMap::new(),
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

  async fn send_muse_protocol_with_tracking(
    &self,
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
    let mut locked = self.inner.lock().await;
    if let Some(cnt) = locked.in_flight_protocol_muse.get_mut(&base_key) {
      *cnt = cnt.saturating_sub(1);
      if *cnt == 0 {
        locked.in_flight_protocol_muse.remove(&base_key);
      }
    }
    let now = now_ms();
    locked.recent_muse_activity_ms.insert(base_key, now);
    locked
      .recent_muse_activity_ms
      .retain(|_, ts| now.saturating_sub(*ts) <= 300_000);
    res
  }

  fn start_webview_auto_approve_watcher(self: &Arc<Self>, app: AppHandle) {
    let mgr = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      let mut triggered_waiting: HashSet<(String, String)> = HashSet::new();
      loop {
        if !mgr.auto_approve.load(Ordering::SeqCst) {
          triggered_waiting.clear();
          tokio::time::sleep(std::time::Duration::from_secs(4)).await;
          continue;
        }
        if triggered_waiting.len() > 256 {
          triggered_waiting.clear();
        }
        let now = now_ms();
        let (targets, pending_group_approvals, pending_direct_approvals) = {
          let locked = mgr.inner.lock().await;
          let mut seen = HashSet::new();
          let mut out: Vec<(AccountKey, Option<Url>)> = Vec::new();
          let mut group_ap: Vec<(String, String, String)> = Vec::new();
          let mut direct_ap: Vec<(ProviderId, String, String, String)> = Vec::new();

          let mut push_muse_target = |key: &AccountKey, require_webview: bool| {
            let base = base_account_key(key);
            if !base.provider_id.is_muse() || !seen.insert(base.clone()) {
              return;
            }
            #[cfg(desktop)]
            if require_webview && !locked.warm_pool.contains_key(&base) {
              return;
            }
            if let Some(acc) = locked.store.accounts.iter().find(|a| {
              a.provider_id == base.provider_id
                && a.uuid == base.uuid
                && a.auth_state == AuthState::Authenticated
            }) {
              if require_webview && acc.lightweight_chat {
                return;
              }
              let Ok(proxy) = Self::resolve_account_effective_proxy_strict(&locked.store, acc) else {
                return;
              };
              out.push((base, proxy));
            }
          };

          #[cfg(mobile)]
          if let Some(ref slot) = locked.active_slot {
            if slot.view_instance_id > 0 {
              push_muse_target(&slot.account_key, true);
            }
          }
          #[cfg(desktop)]
          for k in locked.in_flight_group_members.keys() {
            push_muse_target(k, true);
          }
          for k in locked.in_flight_protocol_muse.keys() {
            push_muse_target(k, false);
          }
          for (k, ts) in &locked.recent_muse_activity_ms {
            if now.saturating_sub(*ts) <= 180_000 {
              push_muse_target(k, false);
            }
          }
          for g in &locked.store.group_chats {
            for m in &g.messages {
              if m.status != GroupReplyStatus::WaitingApproval {
                continue;
              }
              let (Some(sender_key), Some(ap)) = (m.sender.as_ref(), m.pending_approval.as_ref()) else {
                continue;
              };
              if sender_key.provider_id.is_muse() {
                push_muse_target(sender_key, false);
              }
              if sender_key.provider_id.is_muse() || sender_key.provider_id.is_hark() {
                if let Some(decision) = pick_protocol_auto_approve_decision(&sender_key.provider_id, ap) {
                  if triggered_waiting.insert((m.id.clone(), ap.approval_id.clone())) {
                    group_ap.push((g.id.clone(), m.id.clone(), decision));
                  }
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
                push_muse_target(&k, false);
              }
              if pid.is_muse() || pid.is_hark() {
                if let Some(decision) = pick_protocol_auto_approve_decision(&pid, ap) {
                  if triggered_waiting.insert((m.id.clone(), ap.approval_id.clone())) {
                    direct_ap.push((pid.clone(), c.account_uuid.clone(), m.id.clone(), decision));
                  }
                }
              }
            }
          }
          (out, group_ap, direct_ap)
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

        if targets.is_empty() {
          tokio::time::sleep(std::time::Duration::from_secs(4)).await;
          continue;
        }
        for (key, proxy_url) in targets {
          let cookie_header = mgr
            .read_protocol_cookie_header_for_key(&app, &key)
            .await
            .unwrap_or_default();
          if cookie_header.trim().is_empty() {
            continue;
          }
          let _ = crate::protocol_muse::poll_and_decide_pending_approvals(
            proxy_url.as_ref(),
            &cookie_header,
            pick_muse_auto_approve_decision,
          )
          .await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(3500)).await;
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
    let locked = self.inner.lock().await;
    *locked
      .last_applied_layout
      .lock()
      .unwrap_or_else(|e| e.into_inner()) = None;
    for entry in locked.warm_pool.values() {
      if locked.in_flight_group_members.contains_key(&entry.account_key)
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
    if visible && focused {
      let _ = win.hide();
      if let Some(mgr) = app.try_state::<Arc<SessionManager>>() {
        let mgr_hide = Arc::clone(&*mgr);
        let app_hide = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_hide.suspend_all_desktop_webviews_for_tray_hide(&app_hide).await;
        });
      }
    } else {
      let _ = win.unminimize();
      let _ = win.show();
      let _ = win.set_focus();
    }
  }

  #[cfg(desktop)]
  async fn apply_global_shortcut_on(app: &AppHandle, shortcut: &str) -> Result<bool, String> {
    let trimmed = shortcut.trim().to_string();
    let app_handle = app.clone();
    tokio::task::spawn_blocking(move || {
      use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

      let gs = app_handle.global_shortcut();
      let _ = gs.unregister_all();
      if trimmed.is_empty() {
        return Ok(false);
      }
      gs.on_shortcut(trimmed.as_str(), move |app_cb, _hotkey, event| {
        if event.state == ShortcutState::Pressed {
          Self::toggle_main_window(app_cb);
        }
      })
      .map_err(|e| format!("快捷键格式无效或已被其他应用占用: {e}"))?;
      Ok(true)
    })
    .await
    .map_err(|e| format!("应用全局快捷键中断: {e}"))?
  }

  fn snapshot_from_locked(locked: &InnerState) -> ManagerSnapshot {
    let (active_account, switching_account) = match &locked.active_slot {
      Some(slot) if slot.committed => (Some(slot.account_key.clone()), None),
      Some(slot) => (None, Some(slot.account_key.clone())),
      None => (None, None),
    };

    #[cfg(desktop)]
    let warm_accounts = locked
      .warm_pool
      .values()
      .filter(|e| e.paint_ready && e.input_ready && e.input_ready_flag.load(Ordering::Acquire))
      .map(|e| e.account_key.clone())
      .collect::<Vec<_>>();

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
        let is_ready = if Self::uses_native_direct_stage(acc) {
          if acc.auth_state != AuthState::Authenticated {
            false
          } else if acc.provider_id.is_muse() {
            locked
              .muse_vm_keep_alive_state
              .get(&key)
              .is_some_and(|s| s.last_success_ms > 0)
          } else {
            true
          }
        } else {
          #[cfg(desktop)]
          {
            locked
              .warm_pool
              .get(&key)
              .is_some_and(|e| e.paint_ready && e.input_ready && e.input_ready_flag.load(Ordering::Acquire))
          }
          #[cfg(not(desktop))]
          {
            false
          }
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
          return AccountKeepReadyStatus {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            enabled: true,
            state: KeepReadyState::Waiting,
            detail: Some(if Self::uses_native_direct_stage(acc) {
              "正在建立后台发送通道".to_string()
            } else {
              "正在预热网页会话".to_string()
            }),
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
            Ok(Some((pool_name, candidates, expected_idx, _, _))) => {
              let live_url = crate::proxy_bridge::get_account_active_pool_proxy(&acc.uuid);
              let matched = live_url.as_ref().and_then(|u| {
                candidates
                  .iter()
                  .enumerate()
                  .find(|(_, (_, _, cu))| cu == u)
              });
              let (chosen_idx, failover_active) = match matched {
                Some((idx, _)) => (idx, idx != expected_idx),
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
          let label = if acc.proxy_via_relay && locked.store.settings.relay_proxy.enabled {
            format!("前置中转 · {safe}")
          } else {
            safe.clone()
          };
          return Some(AccountActiveRoute {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            display_label: label,
            actual_proxy: Some(safe),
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
      group_chats: locked.store.group_chats.clone(),
      active_group_id: locked.active_group_id.clone(),
      external_agents: locked.store.external_agents.clone(),
      cue_direct_chats: locked.store.cue_direct_chats.clone(),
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
    let Some(pool) = store.proxy_pools.iter().find(|p| p.id == pool_id) else {
      return Ok(None);
    };
    let sb_nodes = crate::singbox_sidecar::get_pool_local_nodes(&pool.id);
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
        candidates.push((format!("manual:{raw}"), raw.clone(), url));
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
      let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
      let preferred_idx = if pinned { Some(active_idx) } else { None };
      let local_url = crate::proxy_bridge::resolve_pool_http_proxy(
        &account.uuid,
        pool_id,
        urls,
        preferred_idx,
        dynamic_rotating,
      )?;
      return Ok(Some(local_url));
    }
    let raw_proxy = account.proxy_url.as_deref().unwrap_or_default();
    if raw_proxy.trim().is_empty() {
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
    if account.proxy_via_relay && store.settings.relay_proxy.enabled {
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
    if !has_template && !parsed.is_empty() {
      crate::proxy_bridge::sync_pool_routes(&pool.id, &parsed, pool.dynamic_rotating);
    }
    for acc in store
      .accounts
      .iter()
      .filter(|a| a.proxy_pool_id.as_deref() == Some(pool_id))
    {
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
        let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
        let preferred_idx = if pinned { Some(active_idx) } else { None };
        crate::proxy_bridge::update_account_pool_route_if_present(
          &acc.uuid,
          pool_id,
          urls,
          preferred_idx,
          dynamic_rotating,
        );
      }
    }
  }

  fn expand_proxy_pool_entries(raw_lines: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_lines {
      let trimmed = raw.trim();
      if trimmed.is_empty() || trimmed.starts_with('#') {
        continue;
      }
      if let Some((prefix, range_part)) = trimmed.rsplit_once(':') {
        let range_clean = range_part.trim_end_matches('/');
        if let Some((start_s, end_s)) = range_clean.split_once('-') {
          if !start_s.is_empty()
            && !end_s.is_empty()
            && start_s.bytes().all(|b| b.is_ascii_digit())
            && end_s.bytes().all(|b| b.is_ascii_digit())
          {
            let start_p: u16 = start_s.parse().map_err(|_| format!("端口范围无效: {trimmed}"))?;
            let end_p: u16 = end_s.parse().map_err(|_| format!("端口范围无效: {trimmed}"))?;
            if start_p == 0 || end_p < start_p || end_p - start_p > 100 {
              return Err(format!("端口范围无效或跨度过大(最多100个): {trimmed}"));
            }
            for port in start_p..=end_p {
              let candidate = format!("{prefix}:{port}");
              let parsed = platform::parse_account_proxy(&candidate)?
                .ok_or_else(|| format!("代理地址无效: {candidate}"))?;
              let normalized = platform::format_account_proxy(&parsed);
              if seen.insert(normalized.clone()) {
                out.push(normalized);
              }
            }
            continue;
          }
        }
      }
      let parsed = platform::parse_account_proxy(trimmed)?
        .ok_or_else(|| format!("代理地址无效: {trimmed}"))?;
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

  async fn sync_singbox_runtime(&self, app: &AppHandle) -> Result<(), String> {
    #[cfg(desktop)]
    {
      let (pools, relay_proxy, accounts) = {
        let locked = self.inner.lock().await;
        (
          locked.store.proxy_pools.clone(),
          locked.store.settings.relay_proxy.clone(),
          locked.store.accounts.clone(),
        )
      };
      crate::singbox_sidecar::sync_runtime(app, &pools, &relay_proxy, &accounts).await?;
      let store_snapshot = {
        let locked = self.inner.lock().await;
        locked.store.clone()
      };
      for pool in &pools {
        Self::sync_bound_pool_routes(&store_snapshot, &pool.id);
      }
    }
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
  }

  fn emit_to_shell<S: Serialize + Clone>(app: &AppHandle, event: &str, payload: S) {
    #[cfg(desktop)]
    {
      let _ = app.emit_to("manager", event, payload);
    }
    #[cfg(not(desktop))]
    {
      let _ = app.emit(event, payload);
    }
  }

  pub(super) fn compute_snapshot_hash(snap: &ManagerSnapshot) -> u64 {
    use std::hash::Hasher;
    struct HashWriter(std::collections::hash_map::DefaultHasher);
    impl std::io::Write for HashWriter {
      fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf);
        Ok(buf.len())
      }
      fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
      }
    }
    let mut writer = HashWriter(std::collections::hash_map::DefaultHasher::new());
    if serde_json::to_writer(&mut writer, snap).is_err() {
      return 0;
    }
    let h = writer.0.finish();
    if h == 0 { 1 } else { h }
  }

  pub(super) fn bump_store_disk_revision(&self) -> u64 {
    self.store_disk_revision.fetch_add(1, Ordering::AcqRel) + 1
  }

  pub(super) fn schedule_debounced_store_save(&self) {
    self.bump_store_disk_revision();
    self.store_save_dirty.store(true, Ordering::Release);
    self.store_save_notify.notify_one();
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
    tokio::task::spawn_blocking(move || save_store_atomic(&path, &store))
      .await
      .map_err(|e| format!("后台保存配置任务中断: {e}"))??;
    self
      .store_disk_written_revision
      .fetch_max(snapshot_rev, Ordering::AcqRel);
    if snapshot_rev >= self.store_disk_revision.load(Ordering::Acquire) {
      self.store_save_dirty.store(false, Ordering::Release);
    }
    Ok(())
  }

  pub(super) async fn run_debounced_store_writer_once(
    &self,
    app: Option<&AppHandle>,
  ) -> Result<(), String> {
    if !self.store_save_dirty.swap(false, Ordering::AcqRel) {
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
        self.store_save_dirty.store(true, Ordering::Release);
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
      loop {
        if fail_streak == 0 {
          mgr.store_save_notify.notified().await;
          tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        } else {
          let wait_ms = BACKOFF_MS[(fail_streak - 1).min(BACKOFF_MS.len() - 1)];
          tokio::select! {
            _ = mgr.store_save_notify.notified() => {
              tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            _ = tokio::time::sleep(std::time::Duration::from_millis(wait_ms)) => {}
          }
        }
        if mgr.run_debounced_store_writer_once(Some(&app)).await.is_ok() {
          fail_streak = 0;
        } else {
          fail_streak = fail_streak.saturating_add(1);
        }
      }
    });
  }

  pub fn flush_pending_store_save_blocking(&self) {
    if !self.store_save_dirty.swap(false, Ordering::AcqRel) {
      return;
    }
    let Ok(_write_guard) = self.store_disk_write_lock.try_lock() else {
      self.store_save_dirty.store(true, Ordering::Release);
      return;
    };
    let target_rev = self.store_disk_revision.load(Ordering::Acquire);
    let snapshot_pair = if let Ok(locked) = self.inner.try_lock() {
      Some((locked.store_path.clone(), locked.store.clone()))
    } else if tokio::runtime::Handle::try_current().is_err() {
      let locked = self.inner.blocking_lock();
      Some((locked.store_path.clone(), locked.store.clone()))
    } else {
      None
    };
    if let Some((path, store)) = snapshot_pair {
      if save_store_atomic(&path, &store).is_ok() {
        self
          .store_disk_written_revision
          .fetch_max(target_rev, Ordering::AcqRel);
      } else {
        self.store_save_dirty.store(true, Ordering::Release);
      }
    } else {
      self.store_save_dirty.store(true, Ordering::Release);
    }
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
      acc.quota_percent.hash(&mut hasher);
      std::mem::discriminant(&acc.auth_state).hash(&mut hasher);
    }
    let h = hasher.finish();
    if h == 0 { 1 } else { h }
  }

  fn emit_snapshot(&self, app: &AppHandle, snap: &ManagerSnapshot) {
    let hash = Self::compute_snapshot_hash(snap);
    if hash != 0 && self.last_emitted_snapshot_hash.swap(hash, Ordering::AcqRel) == hash {
      return;
    }
    #[cfg(desktop)]
    {
      let tray_hash = Self::compute_tray_menu_hash(snap);
      if tray_hash != 0 && self.last_tray_menu_hash.swap(tray_hash, Ordering::AcqRel) != tray_hash {
        crate::refresh_tray_menu(app, snap);
      }
    }
    Self::emit_to_shell(app, "manager-state-changed", snap);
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
    self.last_emitted_snapshot_hash.store(0, Ordering::Release);
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
  }

  pub async fn run_startup_tasks(self: &Arc<Self>, app: &AppHandle) {
    #[cfg(desktop)]
    {
      let initial_shortcut = {
        let locked = self.inner.lock().await;
        locked.store.settings.global_shortcut.clone()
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
      if let Err(err) = self.sync_singbox_runtime(app).await {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(err);
      }
      self.singbox_ready.store(true, Ordering::Release);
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
    }

    #[cfg(mobile)]
    {
      self.singbox_ready.store(true, Ordering::Release);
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
    self.retry_pending_cleanups(app).await;
    {
      let webdav_cfg = {
        let locked = self.inner.lock().await;
        locked.store.settings.webdav.clone()
      };
      self
        .self_hosted_rt
        .sync_with_config(Arc::clone(self), app.clone(), webdav_cfg);
      self.emit_current_snapshot(app).await;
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
      tokio::time::sleep(tokio::time::Duration::from_secs(8)).await;
      let scope = if mgr_startup_muse.persistent_keep_alive_enabled() {
        keep_alive::KeepAliveScope::AllAuthenticated
      } else {
        keep_alive::KeepAliveScope::KeepReadyOnly
      };
      let _ = mgr_startup_muse
        .run_muse_vm_keep_alive_tick_with_scope(&app_startup_muse, scope, true, true)
        .await;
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
      loop {
        interval.tick().await;
        let now = now_ms();
        let woke_from_sleep = now.saturating_sub(last_tick_wall_ms) > 120_000;
        last_tick_wall_ms = now;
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
      }
    });

    #[cfg(desktop)]
    {
      let mgr_reclaim = Arc::clone(self);
      let app_reclaim = app.clone();
      tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(120));
        interval.tick().await;
        loop {
          interval.tick().await;
          mgr_reclaim.reclaim_idle_desktop_webviews(&app_reclaim).await;
        }
      });
    }

    let candidate = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() || locked.notice.is_some() {
        None
      } else if let Some(key) = locked.store.last_committed.clone() {
        let in_cleanup = locked.store.pending_cleanup.contains(&key);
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
    let candidate: Option<AccountKey> = {
      let _ = candidate;
      None
    };

    let had_startup_candidate = candidate.is_some();
    if let Some(key) = candidate {
      let _ = self.switch_account_internal(app, key, true).await;
    } else {
      let snap = self.get_snapshot().await;
      self.emit_snapshot(app, &snap);
    }

    let mgr_prewarm = Arc::clone(self);
    let app_prewarm = app.clone();
    tauri::async_runtime::spawn(async move {
      let (initial_delay_ms, extra_rounds, round_delay_ms) = if cfg!(windows) {
        (
          if had_startup_candidate { 2500 } else { 1200 },
          if had_startup_candidate { 2 } else { 3 },
          3500,
        )
      } else {
        (
          if had_startup_candidate { 900 } else { 350 },
          if had_startup_candidate { 3 } else { 4 },
          550,
        )
      };
      tokio::time::sleep(std::time::Duration::from_millis(initial_delay_ms)).await;
      mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
      for _ in 0..extra_rounds {
        tokio::time::sleep(std::time::Duration::from_millis(round_delay_ms)).await;
        mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
      }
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

  async fn retry_pending_cleanups(&self, app: &AppHandle) {
    let keys = {
      let locked = self.inner.lock().await;
      locked.store.pending_cleanup.clone()
    };
    if keys.is_empty() {
      return;
    }

    for key in keys {
      let deleted = self.delete_profile_for_key(app, &key.uuid).await;
      if deleted.is_ok() {
        let mut locked = self.inner.lock().await;
        locked.store.pending_cleanup.retain(|k| k != &key);
        self.schedule_debounced_store_save();
      }
    }
  }

  async fn delete_profile_for_key(&self, app: &AppHandle, uuid_str: &str) -> Result<(), String> {
    #[cfg(desktop)]
    {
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

  #[cfg(desktop)]
  fn close_warm_entry(app: &AppHandle, entry: WarmDesktopEntry) {
    entry.alive_flag.store(false, Ordering::SeqCst);
    entry.probe_notify.notify_one();
    if let Some(popup_label) = entry.popup_label {
      if let Some(popup_win) = app.get_webview_window(&popup_label) {
        let _ = popup_win.close();
      }
    }
    if let Some(wv) = app.get_webview(&entry.webview_label) {
      let _ = wv.hide();
      let _ = wv.close();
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
          for n in pool.subscription_nodes.iter().filter(|n| n.enabled) {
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
        let max_warm = Self::effective_max_warm_views(&locked.store.settings);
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
        let _ = mgr.prewarm_desktop_account_with_limit(&app_h, acc, true).await;
      }
    });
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
          && locked.in_flight_group_members.get(*k).copied().unwrap_or(0) == 0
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
            && locked.in_flight_group_members.get(*k).copied().unwrap_or(0) == 0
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
      }
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  fn effective_max_warm_views(settings: &AppSettings) -> usize {
    normalize_max_warm_desktop_views(settings.max_warm_desktop_views) as usize
  }

  #[cfg(desktop)]
  async fn reclaim_idle_desktop_webviews(&self, app: &AppHandle) {
    let now = now_ms();
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let idle_reclaim_mins = locked.store.settings.idle_reclaim_mins;
      let isolate_same_proxy = locked.store.settings.isolate_same_proxy_keep_alive;
      if locked.warm_pool.len() <= 1 && !isolate_same_proxy {
        return;
      }
      let needs_auth_members = Self::group_needs_auth_members(&locked);
      let mut closed_any = false;

      if isolate_same_proxy {
        let mut all_entries: Vec<(AccountKey, u64)> = locked
          .warm_pool
          .iter()
          .filter(|(k, entry)| {
            entry.paint_ready
              && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
              && locked.in_flight_group_members.get(*k).copied().unwrap_or(0) == 0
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

      if idle_reclaim_mins > 0 && !self.persistent_keep_alive_enabled() {
        let idle_ms = (idle_reclaim_mins as u64) * 60_000;
        let mut candidates: Vec<(AccountKey, u64)> = locked
          .warm_pool
          .iter()
          .filter(|(k, entry)| {
            entry.paint_ready
              && entry.last_used_ms > 0
              && now.saturating_sub(entry.last_used_ms) >= idle_ms
              && locked.active_slot.as_ref().map(|s| &s.account_key) != Some(*k)
              && locked.in_flight_group_members.get(*k).copied().unwrap_or(0) == 0
              && !needs_auth_members.contains(*k)
              && !Self::is_account_keep_ready_locked(&locked, k)
          })
          .map(|(k, entry)| (k.clone(), entry.last_used_ms))
          .collect();
        candidates.sort_by_key(|(_, last_used)| *last_used);
        let keep_recent = 4usize
          .min(Self::effective_max_warm_views(&locked.store.settings))
          .min(locked.warm_pool.len());
        for (victim, _) in candidates {
          if locked.warm_pool.len() <= keep_recent {
            break;
          }
          if let Some(entry) = locked.warm_pool.remove(&victim) {
            Self::close_warm_entry(app, entry);
            closed_any = true;
          }
        }
      }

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
  ) {
    let prev = entry.direct_control_active.swap(enabled, Ordering::AcqRel);
    if prev != enabled {
      Self::sync_webview_browser_direct_control(wv, enabled);
    }
  }

  #[cfg(desktop)]
  fn sync_webview_browser_direct_control(wv: &tauri::Webview, enabled: bool) {
    if enabled {
      let js = format!(
        "(() => {{ if (window !== window.top) return; {};\nwindow.__maamBrowserDirectControl = true; }})();",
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
    let Some(main_win) = app.get_window("main") else {
      return;
    };
    let Ok(phys_size) = main_win.inner_size() else {
      return;
    };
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
    let direct_ctrl_active =
      bb_phys.is_some() && locked.builtin_browser_direct_control && !locked.modal_active;
    let active_bb_label = locked
      .builtin_browser_active_tab_id
      .as_deref()
      .and_then(|aid| locked.builtin_browser_tabs.iter().find(|t| t.id == aid))
      .or_else(|| locked.builtin_browser_tabs.first())
      .map(|t| t.label.clone());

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
      builtin_browser_active_label: active_bb_label.clone(),
    };
    let hide_all_for_modal = locked.modal_active || right_phys <= 1 || wv_height_phys <= 1;
    let all_suspended_match = locked.warm_pool.values().all(|entry| {
      let keep_ready_bg = !hide_all_for_modal
        && Self::is_account_keep_ready_locked(locked, &entry.account_key);
      if hide_all_for_modal {
        entry.suspended.load(Ordering::Acquire)
      } else {
        let keep_vis = if bb_phys.is_some() {
          bb_shows_left_active && Some(&entry.webview_label) == active_committed_label.as_ref()
        } else {
          Some(&entry.webview_label) == active_committed_label.as_ref()
            || (stage_loading_behind && Some(&entry.webview_label) == active_loading_label.as_ref())
        };
        let keep_grp = bb_phys.is_none()
          && group_work_behind
          && locked.in_flight_group_members.contains_key(&entry.account_key);
        if keep_grp || keep_vis || keep_ready_bg {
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
      if *cache == Some(next_layout.clone()) && all_suspended_match {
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
          Self::sync_entry_browser_direct_control_if_needed(&wv, entry, false);
          if is_active {
            Self::set_entry_input_frozen_if_needed(&wv, entry, locked.modal_active);
          }
          Self::set_entry_low_memory_if_needed(&wv, entry, true);
          if !entry.suspended.swap(true, Ordering::AcqRel) {
            let _ = wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(true)");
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
        let keep_ready_bg = Self::is_account_keep_ready_locked(locked, &entry.account_key);
        if let Some(wv) = app.get_webview(&entry.webview_label) {
          Self::hide_warm_entry_if_needed(&wv, entry);
          #[cfg(target_os = "macos")]
          if let Some(split_rect) = left_active_rect {
            Self::apply_warm_entry_bounds_if_changed(&wv, entry, split_rect);
          }
          Self::sync_entry_browser_direct_control_if_needed(&wv, entry, false);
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
            entry.probe_notify.notify_one();
            Self::apply_warm_entry_bounds_if_changed(&acc_wv, entry, split_rect);
            if let Some(mgr_wv) = app.get_webview("manager") {
              platform::lower_desktop_webview_to_bottom(&mgr_wv);
            }
            #[cfg(windows)]
            entry.is_hidden.store(false, Ordering::Release);
            #[cfg(not(windows))]
            Self::show_warm_entry_if_needed(&acc_wv, entry);
            platform::ensure_desktop_webview_interactive(&acc_wv);
            Self::set_entry_input_frozen_if_needed(&acc_wv, entry, false);
            Self::sync_entry_browser_direct_control_if_needed(&acc_wv, entry, direct_ctrl_active);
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
      let keep_awake = (group_work_behind && locked.in_flight_group_members.contains_key(&entry.account_key))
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
          platform::prepare_desktop_loading_webview_behind(&wv);
        } else {
          Self::hide_warm_entry_if_needed(&wv, entry);
        }
        #[cfg(all(not(target_os = "macos"), not(windows)))]
        Self::hide_warm_entry_if_needed(&wv, entry);
        Self::set_entry_input_frozen_if_needed(&wv, entry, false);
        Self::sync_entry_browser_direct_control_if_needed(&wv, entry, false);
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
          Self::set_entry_low_memory_if_needed(&acc_wv, entry, false);
          if entry.suspended.swap(false, Ordering::AcqRel) {
            let _ = acc_wv.eval("window.__maamSetSuspended && window.__maamSetSuspended(false)");
          }
          entry.probe_notify.notify_one();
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
          Self::sync_entry_browser_direct_control_if_needed(&acc_wv, entry, false);
        }
      }
    } else if let Some(mgr_wv) = app.get_webview("manager") {
      platform::raise_desktop_webview_to_front(&mgr_wv);
    }
  }

  #[cfg(desktop)]
  pub async fn recompute_desktop_bounds(&self, app: &AppHandle) {
    let locked = self.inner.lock().await;
    Self::apply_desktop_layout_locked(app, &locked);
  }

  #[cfg(windows)]
  pub async fn reapply_desktop_layout_on_focus(&self, app: &AppHandle) {
    let locked = self.inner.lock().await;
    Self::apply_desktop_layout_locked(app, &locked);
    if locked.modal_active {
      return;
    }
    let active_bb_label = if locked.builtin_browser_visible {
      locked
        .builtin_browser_active_tab_id
        .as_deref()
        .and_then(|aid| locked.builtin_browser_tabs.iter().find(|t| t.id == aid))
        .or_else(|| locked.builtin_browser_tabs.first())
        .map(|t| t.label.clone())
    } else {
      None
    };
    let active_acc_label = locked.active_slot.as_ref().and_then(|slot| {
      let hiding_browser_wait = (slot.account_key.provider_id.is_dot()
        && locked.dot_browser_waiting_uuid.as_deref() == Some(slot.account_key.uuid.as_str()))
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
    } else if let Some(acc_label) = active_acc_label {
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

    let (created_key, profile_dir) = {
      let mut locked = self.inner.lock().await;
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

      let new_record = AccountRecord {
        provider_id: provider_id.clone(),
        uuid: uuid.clone(),
        alias,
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
      if new_record.proxy_pool_id.is_some() {
        proxy_raw = Self::resolve_account_effective_proxy_strict(&locked.store, &new_record)?
          .map(|eff| eff.to_string())
          .unwrap_or_default();
      }
      locked.store.accounts.push(new_record);
      let save_rev = self.bump_store_disk_revision();
      locked.selected_provider_id = provider_id.clone();
      let dir = locked.app_data_dir.join("profiles").join(&uuid);
      drop(locked);
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked
          .store
          .accounts
          .retain(|a| !(a.provider_id == provider_id && a.uuid == uuid));
        return Err(err);
      }
      self.mark_store_dirty();
      (AccountKey { provider_id, uuid }, dir)
    };

    if effective_via_relay {
      let _ = self.sync_singbox_runtime(app).await;
    }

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
    let pool_probe = if let Some(pool_id) = clean_pool_id {
      let locked = self.inner.lock().await;
      let probe_uuid = account_uuid
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("probe000");
      let alias_opt = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == provider_id && a.uuid == probe_uuid)
        .map(|a| a.alias.clone());
      let resolved = Self::resolve_account_pool_route_candidates(
        &locked.store,
        pool_id,
        probe_uuid,
        provider_id.as_str(),
        alias_opt.as_deref(),
        locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == provider_id && a.uuid == probe_uuid)
          .and_then(|a| a.proxy_session_nonce.as_deref()),
        proxy_pool_node_id,
        true,
      )?;
      let Some((pool_name, candidates, active_idx, pinned, _dynamic_rotating)) = resolved else {
        return Err("所选代理池内没有可用节点（如已勾选订阅节点请先保存代理池）".to_string());
      };
      let (_, node_name, candidate_url) = candidates[active_idx].clone();
      Some((pool_name, node_name, pinned, candidate_url))
    } else {
      None
    };

    if let Some((pool_name, node_name, pinned, candidate_url)) = pool_probe {
      let route_tag = format!(
        "池「{}」· {} ({})",
        pool_name,
        node_name,
        if pinned { "固定" } else { "自动" }
      );
      let proxy_str = candidate_url.to_string();
      let (res, exit_info) = tokio::join!(
        platform::test_account_proxy(&entry_url, &proxy_str),
        platform::probe_proxy_exit_ip(&proxy_str)
      );
      let mut result = res?;
      result.route_label = Some(route_tag.clone());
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
      return crate::singbox_sidecar::probe_chained_proxy_temp(
        app,
        &relay_spec,
        &resolved,
        &entry_url,
      )
      .await;
    }

    let (res, exit_info) = tokio::join!(
      platform::test_account_proxy(&entry_url, &resolved),
      platform::probe_proxy_exit_ip(&resolved)
    );
    let mut result = res?;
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
      && raw_timezone.is_none()
      && raw_proxy_pool_id.is_none()
      && lightweight_chat.is_none()
      && keep_ready.is_none()
      && (raw_proxy_url.is_none() || !platform::SUPPORTS_ACCOUNT_PROXY)
    {
      return Err("账号别名不能为空".to_string());
    }
    let proxy_update = raw_proxy_url.map(platform::parse_account_proxy).transpose()?;
    let timezone_update = raw_timezone.map(platform::parse_account_timezone).transpose()?;

    let mut locked = self.inner.lock().await;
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
    if !alias.is_empty() {
      updated.alias = alias.to_string();
      updated.auto_alias = false;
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
    if (proxy_changed || timezone_changed) && !locked.conflicts.is_empty() {
      return Err("请先处理 UUID 归属冲突后再修改代理或时区".to_string());
    }
    if updated == prev_record {
      return Ok(Self::snapshot_from_locked(&locked));
    }
    #[cfg(desktop)]
    Self::validate_keep_ready_for_candidate_locked(&locked, &updated)?;
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };
    let next_keep_ready_gen = if keep_ready_changed || lightweight_changed || proxy_changed {
      let g = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
      locked.account_keep_ready_gen.insert(key.clone(), g);
      locked.keep_ready_waiting_reasons.remove(&key);
      locked.keep_ready_errors.remove(&key);
      g
    } else {
      locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0)
    };
    locked.store.accounts[index] = updated.clone();
    let save_rev = self.bump_store_disk_revision();
    drop(locked);
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      if let Some(cur) = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id == provider_id && a.uuid == uuid)
      {
        cur.alias = prev_record.alias;
        cur.auto_alias = prev_record.auto_alias;
        cur.proxy_url = prev_record.proxy_url;
        cur.proxy_via_relay = prev_record.proxy_via_relay;
        cur.proxy_pool_id = prev_record.proxy_pool_id;
        cur.proxy_pool_node_id = prev_record.proxy_pool_node_id;
        cur.timezone = prev_record.timezone;
        cur.lightweight_chat = prev_record.lightweight_chat;
        cur.keep_ready = prev_record.keep_ready;
        cur.keep_ready_updated_at_ms = prev_record.keep_ready_updated_at_ms;
      }
      if keep_ready_changed || lightweight_changed || proxy_changed {
        let g = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
        locked.account_keep_ready_gen.insert(key, g);
      }
      return Err(err);
    }

    if proxy_changed {
      let _ = self.sync_singbox_runtime(app).await;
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
        let title = format!("{} · {}", spec.info.short_name, final_acc.alias);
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
      crate::protocol_muse::sync_muse_priority_account_pool_key(&uuid, None, None);
    }

    let snap = Self::snapshot_from_locked(&locked);
    drop(locked);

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

    let (resolved_id, pool_template, candidate_pools, candidate_relay, candidate_accounts) = {
      let locked = self.inner.lock().await;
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
      for acc in &mut candidate_store.accounts {
        let key_tuple = (acc.provider_id.clone(), acc.uuid.clone());
        let should_bind = target_set.contains(&key_tuple);
        let was_bound = acc.proxy_pool_id.as_deref() == Some(resolved_id.as_str());
        if should_bind {
          if !was_bound {
            acc.proxy_pool_id = Some(resolved_id.clone());
            acc.proxy_pool_node_id = None;
            acc.proxy_url = None;
            if acc.timezone.is_none() {
              acc.timezone = timezone.clone();
            }
          } else if let Some(ref pinned_id) = acc.proxy_pool_node_id {
            if !node_exists_in_pool(pinned_id) {
              acc.proxy_pool_node_id = None;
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

    let mut affected_keys = Vec::new();
    let (prev_pool, prev_bindings) = {
      let mut locked = self.inner.lock().await;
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
      let mut prev_bindings = Vec::new();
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
              acc.proxy_pool_node_id = None;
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
        return Err(err);
      }
      (prev_pool, prev_bindings)
    };

    let save_rev = self.bump_store_disk_revision();
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let (rollback_pools, rollback_relay, rollback_accs) = {
        let mut locked = self.inner.lock().await;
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
      };
      #[cfg(desktop)]
      let _ = crate::singbox_sidecar::sync_runtime(app, &rollback_pools, &rollback_relay, &rollback_accs).await;
      return Err(err);
    }

    #[allow(unused_mut)]
    let (rebuild_active, snap) = {
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      Self::sync_bound_pool_routes(&locked.store, &resolved_id);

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
      let rebuild = {
        let mut target: Option<(AccountRecord, PathBuf, u64, u64)> = None;
        let active_key_opt = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        for key in &affected_keys {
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
    let next_nonce: String = Uuid::new_v4().simple().to_string().chars().take(10).collect();

    let (old_effective, prev_nonce, save_rev) = {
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
      locked.store.accounts[index].proxy_session_nonce = Some(next_nonce.clone());
      let rev = self.bump_store_disk_revision();
      (old_eff, prev_nonce, rev)
    };
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      let mut locked = self.inner.lock().await;
      if let Some(cur) = locked
        .store
        .accounts
        .iter_mut()
        .find(|a| a.provider_id == provider_id && a.uuid == uuid)
      {
        cur.proxy_session_nonce = prev_nonce;
      }
      return Err(err);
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
    if let Some(ref pid) = locked.store.accounts[index].proxy_pool_id.clone() {
      Self::sync_bound_pool_routes(&locked.store, pid);
    } else if let Ok(Some(new_eff)) =
      Self::resolve_account_effective_proxy_strict(&locked.store, &locked.store.accounts[index])
    {
      crate::protocol_client::evict_protocol_http_client(Some(&new_eff));
    }

    let notice_text = format!("已为「{alias}」刷新代理会话 IP");
    let key = AccountKey {
      provider_id: provider_id.clone(),
      uuid: uuid.clone(),
    };

    #[cfg(desktop)]
    {
      let native_stage = Self::uses_native_direct_stage(&locked.store.accounts[index]);
      let was_active = locked
        .active_slot
        .as_ref()
        .is_some_and(|slot| slot.account_key == key);
      locked.prewarm_failed.remove(&key);
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      if was_active && !native_stage {
        let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        locked.notice = Some(notice_text);
        let account = locked.store.accounts[index].clone();
        let app_data_dir = locked.app_data_dir.clone();
        let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
        drop(locked);
        let _ = self.sync_singbox_runtime(app).await;
        return self
          .open_desktop_session(app, account, app_data_dir, next_seq, view_instance_id, false)
          .await;
      }
      Self::apply_desktop_layout_locked(app, &locked);
    }
    #[cfg(not(desktop))]
    let _ = (&key, app);

    locked.notice = Some(notice_text);
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub async fn delete_proxy_pool(
    self: &Arc<Self>,
    app: &AppHandle,
    pool_id: &str,
  ) -> Result<ManagerSnapshot, String> {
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

    let (prev_pools, prev_relay, prev_accounts, affected_keys, save_rev) = {
      let mut locked = self.inner.lock().await;
      let prev_pools = locked.store.proxy_pools.clone();
      let prev_relay = locked.store.settings.relay_proxy.clone();
      let prev_accounts = locked.store.accounts.clone();
      locked.store.proxy_pools.retain(|p| p.id != pool_id);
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
        }
      }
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

    let (rebuild_active, snap) = {
      let mut locked = self.inner.lock().await;
      self.mark_store_dirty();
      #[cfg(desktop)]
      let rebuild = {
        let mut target: Option<(AccountRecord, PathBuf, u64, u64)> = None;
        let active_key_opt = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        for key in &affected_keys {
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
      let parsed = platform::parse_account_proxy(raw)?
        .ok_or_else(|| "前置线路代理地址无效".to_string())?;
      Some(platform::format_account_proxy(&parsed))
    } else {
      None
    };

    if enabled && clean_pool_id.is_none() && clean_manual_url.is_none() {
      return Err("启用前置线路中转时，请选择代理池节点或填写有效代理地址".to_string());
    }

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

    let (prev_cfg, prev_pools, prev_accounts, save_rev) = {
      let mut locked = self.inner.lock().await;
      let prev_cfg = locked.store.settings.relay_proxy.clone();
      locked.store.settings.relay_proxy = next_cfg;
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
        let mut target: Option<(AccountRecord, PathBuf, u64, u64)> = None;
        let active_key_opt = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        for key in &affected_keys {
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
      locked.notice = Some(if enabled {
        "已保存并启用全局前置线路中转代理".to_string()
      } else {
        "已关闭全局前置线路中转代理".to_string()
      });
      (rebuild, Self::snapshot_from_locked(&locked))
    };

    #[cfg(desktop)]
    {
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
    app: &AppHandle,
    raw_provider: &str,
    raw_proxies: &[String],
    subscription_nodes: Option<Vec<SubscriptionNode>>,
    bypass_tun: bool,
  ) -> Result<Vec<ProxyPoolNodeTestResult>, String> {
    let has_nonempty_manual = raw_proxies
      .iter()
      .any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'));
    let sub_nodes = subscription_nodes.unwrap_or_default();
    let has_active_sub = sub_nodes.iter().any(|n| n.enabled);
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
    let sem = Arc::new(tokio::sync::Semaphore::new(12));
    let mut tasks = Vec::with_capacity(proxies.len());
    for proxy in proxies {
      let resolved = platform::resolve_proxy_url_template(&proxy, &pid_str, "probe000", Some("probe"));
      let permit_sem = Arc::clone(&sem);
      tasks.push(tokio::spawn(async move {
        let _permit = permit_sem.acquire_owned().await;
        match platform::test_proxy_node_latency(&resolved).await {
          Ok(res) => ProxyPoolNodeTestResult {
            node_id: None,
            proxy,
            ok: res.ok,
            latency_ms: res.latency_ms,
            message: res.message,
          },
          Err(err) => ProxyPoolNodeTestResult {
            node_id: None,
            proxy,
            ok: false,
            latency_ms: 0,
            message: err,
          },
        }
      }));
    }
    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
      if let Ok(item) = task.await {
        results.push(item);
      }
    }

    #[cfg(desktop)]
    if has_active_sub {
      let sub_res =
        crate::singbox_sidecar::test_subscription_nodes_temp(app, &sub_nodes, bypass_tun).await?;
      for (node_id, label, outcome) in sub_res {
        match outcome {
          Ok((ms, msg)) => results.push(ProxyPoolNodeTestResult {
            node_id: Some(node_id),
            proxy: label,
            ok: true,
            latency_ms: ms,
            message: msg,
          }),
          Err(err) => results.push(ProxyPoolNodeTestResult {
            node_id: Some(node_id),
            proxy: label,
            ok: false,
            latency_ms: 0,
            message: err,
          }),
        }
      }
    }
    #[cfg(not(desktop))]
    let (_app, _bypass_tun) = (app, bypass_tun);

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
          for (nid, nname, nurl) in sb_nodes {
            ordered.push((nid.clone(), nname.clone(), nurl.clone()));
          }
          let total_nodes = ordered.len();
          let (route_label, primary_url, fallback_url) = if ordered.is_empty() {
            (None, None, None)
          } else {
            let clean_pref = acc
              .proxy_pool_node_id
              .as_deref()
              .map(str::trim)
              .filter(|s| !s.is_empty());
            let (expected_idx, pinned) = match clean_pref.and_then(|pref| {
              ordered.iter().position(|(id, _, _)| id == pref)
            }) {
              Some(i) => (i, true),
              None => (
                crate::proxy_bridge::hash_pool_node_index(&acc.uuid, ordered.len()),
                false,
              ),
            };
            let live_idx = active_urls_by_uuid
              .get(&acc.uuid)
              .and_then(|live_url| ordered.iter().position(|(_, _, u)| u == live_url));
            let idx = live_idx.unwrap_or(expected_idx);
            let mode_tag = if pinned {
              "固定"
            } else if live_idx.is_some_and(|li| li != expected_idx) {
              "当前容灾节点"
            } else if live_idx.is_some() {
              "当前生效"
            } else {
              "自动"
            };
            let label = format!("{} · {} ({mode_tag})", pool.name, ordered[idx].1);
            let primary = ordered[idx].2.clone();
            push_unique(&primary);
            let fallback = if !pinned && ordered.len() > 1 {
              let next_idx = (idx + 1) % ordered.len();
              let fb = ordered[next_idx].2.clone();
              push_unique(&fb);
              Some(fb)
            } else {
              None
            };
            (Some(label), Some(primary), fallback)
          };
          planned.push(PlannedAccountProxyProbe {
            provider_id: acc.provider_id.clone(),
            uuid: acc.uuid.clone(),
            target: PlannedProxyTarget::Pool {
              pool_name: pool.name.clone(),
              total_nodes,
              route_label,
              primary_url,
              fallback_url,
            },
          });
          continue;
        }
      }

      if let Some(raw_proxy) = acc
        .proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        if acc.proxy_via_relay && relay_enabled {
          if let Some(chained_url) = chained_by_uuid.get(&acc.uuid) {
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
  ) -> Result<Vec<AccountProxyHealthResult>, String> {
    use futures_util::stream::{self, StreamExt};

    let provider_id =
      ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let spec = resolve_provider(&provider_id)
      .ok_or_else(|| "未找到对应的服务配置".to_string())?;
    let entry_url = spec.info.entry_url;

    let (accounts, pools, needs_singbox, relay_enabled) = {
      let locked = self.inner.lock().await;
      let accs = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.provider_id == provider_id)
        .cloned()
        .collect::<Vec<_>>();
      let pools = locked.store.proxy_pools.clone();
      let relay_on = locked.store.settings.relay_proxy.enabled;
      let needs_sb = accs.iter().any(|acc| {
        (acc.proxy_via_relay && relay_on)
          || acc.proxy_pool_id.as_deref().is_some_and(|pid| {
            pools.iter().any(|p| {
              p.id == pid && p.subscription_nodes.iter().any(|n| n.enabled)
            })
          })
      });
      (accs, pools, needs_sb, relay_on)
    };

    if needs_singbox && !self.singbox_ready.load(Ordering::Acquire) {
      for _ in 0..40 {
        if self.singbox_ready.load(Ordering::Acquire) {
          break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
      }
    }

    let mut sb_nodes_by_pool: HashMap<String, Vec<(String, String, String)>> = HashMap::new();
    let mut chained_by_uuid: HashMap<String, String> = HashMap::new();
    let mut active_urls_by_uuid: HashMap<String, String> = HashMap::new();
    for acc in &accounts {
      if let Some(pid) = acc.proxy_pool_id.as_deref() {
        if !sb_nodes_by_pool.contains_key(pid) {
          let nodes = crate::singbox_sidecar::get_pool_local_nodes(pid)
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

    let probe_results: Vec<(String, (bool, Option<u64>, String))> = stream::iter(unique_proxies)
      .map(|proxy| {
        let target = entry_url.clone();
        async move {
          let res = match platform::test_account_proxy(&target, &proxy).await {
            Ok(r) => (r.ok, Some(r.latency_ms), r.message),
            Err(e) => (false, None, e),
          };
          (proxy, res)
        }
      })
      .buffer_unordered(4)
      .collect()
      .await;

    let result_map: HashMap<String, (bool, Option<u64>, String)> = probe_results.into_iter().collect();

    let mut out = Vec::with_capacity(planned.len());
    for item in planned {
      match item.target {
        PlannedProxyTarget::Pool {
          pool_name,
          total_nodes,
          route_label,
          primary_url,
          fallback_url,
        } => {
          let mut checked = 0usize;
          let mut ok_count = 0usize;
          let mut best_ms: Option<u64> = None;
          let mut first_err: Option<String> = None;
          for probe_url in [primary_url.as_ref(), fallback_url.as_ref()].into_iter().flatten() {
            checked += 1;
            if let Some((ok, ms, msg)) = result_map.get(probe_url) {
              if *ok {
                ok_count += 1;
                if let Some(m) = ms {
                  best_ms = Some(best_ms.map_or(*m, |prev| prev.min(*m)));
                }
              } else if first_err.is_none() {
                first_err = Some(msg.clone());
              }
            }
          }
          let ok = ok_count > 0;
          let route_prefix = route_label
            .as_ref()
            .map(|r| format!("[{r}] "))
            .unwrap_or_default();
          let message = if total_nodes == 0 {
            format!("{route_prefix}代理池「{pool_name}」暂无可用节点")
          } else if ok {
            format!(
              "{route_prefix}代理池「{pool_name}」可用 (抽检 {ok_count}/{checked} · 共 {total_nodes} 节点 · {}ms)",
              best_ms.unwrap_or(0)
            )
          } else {
            format!(
              "{route_prefix}代理池「{pool_name}」节点暂不可用：{}",
              first_err.unwrap_or_else(|| "连接失败".to_string())
            )
          };
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: true,
            ok,
            latency_ms: best_ms,
            message,
            route_label,
          });
        }
        PlannedProxyTarget::Single {
          resolved,
          route_label,
        } => {
          let (ok, latency_ms, message) = result_map
            .get(&resolved)
            .cloned()
            .unwrap_or((false, None, "未检测到代理状态".to_string()));
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: true,
            ok,
            latency_ms,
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
            message,
            route_label,
          });
        }
        PlannedProxyTarget::None => {
          out.push(AccountProxyHealthResult {
            provider_id: item.provider_id,
            uuid: item.uuid,
            configured: false,
            ok: true,
            latency_ms: None,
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
    if locked.store.pending_cleanup.contains(&key)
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

    if has_warm {
      let specs = self
        .read_windows_cookie_specs_for_hosts(app, key, allowed_hosts, urls)
        .await?;
      if !specs.is_empty() {
        Self::put_cached_windows_cookie_specs(key, &specs);
      }
      return Ok(specs);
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

    let specs = self
      .read_windows_cookie_specs_for_hosts(app, key, allowed_hosts, urls)
      .await?;
    if !specs.is_empty() {
      Self::put_cached_windows_cookie_specs(key, &specs);
      let vault_dir = app_data_dir;
      let vault_key = key.clone();
      let specs_copy = specs.clone();
      let _ = tauri::async_runtime::spawn_blocking(move || {
        let _ = crate::cookie_vault::upsert_account_cookies(&vault_dir, &vault_key, specs_copy);
      })
      .await;
    }
    Ok(specs)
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
      return Ok(None);
    }

    #[cfg(all(desktop, not(target_os = "macos")))]
    {
      let _ = url;
      let parsed_uuid = Uuid::parse_str(&key.uuid).map_err(|_| "账号资料标识无效".to_string())?;
      let tauri_cookies = specs
        .iter()
        .map(platform::imported_cookie_to_tauri)
        .collect::<Result<Vec<_>, _>>()?;

      let existing_wv = {
        let locked = self.inner.lock().await;
        locked
          .warm_pool
          .get(key)
          .and_then(|entry| app.get_webview(&entry.webview_label))
      };

      let (wv, created_temp) = match existing_wv {
        Some(wv) => (wv, false),
        None => {
          let proxy = platform::parse_account_proxy(proxy_raw)?;
          let window = app.get_window("main").ok_or_else(|| "主窗口不存在".to_string())?;
          let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
          #[allow(unused_mut)]
          let mut builder = tauri::webview::WebviewBuilder::new(
            format!("cookie-import-{instance_id}"),
            tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
          )
          .on_navigation(|nav_url| nav_url.as_str() == "about:blank")
          .focused(false)
          .data_directory(profile_dir.to_path_buf());
          #[cfg(windows)]
          {
            builder = platform::with_windows_account_proxy(
              builder,
              proxy.as_ref(),
              &app.config().identifier,
            )?;
          }
          let (position, size) = Self::initial_hidden_child_rect(&window);
          let temp_wv = window
            .add_child(builder, position, size)
            .map_err(|_| "无法创建 Cookie 导入视图，请重试".to_string())?;
          let _ = temp_wv.hide();
          (temp_wv, true)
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
          if created_temp {
            let _ = wv.cookies();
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
      (
        locked.app_data_dir.clone(),
        spec,
        url,
        account.proxy_url.clone().unwrap_or_default(),
        locked.app_data_dir.join("profiles").join(&key.uuid),
      )
    };

    let cookie_hint = platform::extract_identity_hint_from_cookies(&specs);

    let win_cold_summary = self
      .write_imported_cookies_to_store(app, &key, &url, &proxy_raw, &profile_dir, &specs)
      .await?;
    let _ = crate::cookie_vault::upsert_account_cookies(&app_data_dir_for_vault, &key, specs.clone());
    Self::invalidate_account_cookie_cache(&key);

    #[cfg(desktop)]
    {
      let (was_active, was_warm) = {
        let mut locked = self.inner.lock().await;
        if provider_id.is_hark() && locked.hark_browser_waiting_uuid.as_deref() == Some(uuid.as_str()) {
          locked.hark_browser_waiting_uuid = None;
        }
        locked.account_page_errors.remove(&key);
        locked.prewarm_failed.remove(&key);
        locked.cookie_checked_at.remove(&key);
        if let Some(hint) = cookie_hint {
          locked.cookie_identity_hints.insert(key.clone(), hint);
        }
        if let Some(target) = locked
          .store
          .accounts
          .iter_mut()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          target.auth_state = AuthState::Unknown;
          target.auth_updated_at_ms = now_ms();
          target.cookie_expires_at_ms = None;
          target.cookie_session_only = false;
        }
        self.schedule_debounced_store_save();
        self.mark_store_dirty();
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
        locked.account_page_errors.remove(&key);
        if let Some(hint) = cookie_hint {
          locked.cookie_identity_hints.insert(key.clone(), hint);
        }
        if let Some(target) = locked
          .store
          .accounts
          .iter_mut()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          target.auth_state = AuthState::Unknown;
          target.auth_updated_at_ms = now_ms();
        }
        self.schedule_debounced_store_save();
        self.mark_store_dirty();
        locked.notice = Some(format!("已通过 {notice_source} 更新账号登录态，点击账号即可进入"));
        Self::snapshot_from_locked(&locked)
      };
      self.schedule_auth_cloud_push(app);
      self.emit_snapshot(app, &snap);
      Ok(snap)
    }

    #[cfg(not(any(desktop, mobile)))]
    {
      let _ = (win_cold_summary, cookie_hint, notice_source);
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
      locked.store.accounts.remove(idx);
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
        crate::protocol_muse::sync_muse_priority_account_pool_key(&uuid, None, None);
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
        let closed = if let Some(warm_entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, warm_entry);
          Self::apply_desktop_layout_locked(app, &locked);
          true
        } else {
          false
        };
        let pdir = locked.app_data_dir.join("profiles").join(&uuid);
        (closed, removed_via_relay, pdir)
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

    if removed_via_relay {
      let _ = self.sync_singbox_runtime(app).await;
    }
    Ok(self.get_snapshot().await)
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
            .prewarm_desktop_account_with_limit(&app_pw, acc_pw, true)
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
            crate::protocol_muse::sync_muse_priority_account_pool_key(&uuid_m, None, None);
            return;
          }
          crate::protocol_muse::sync_muse_priority_account_pool_key(
            &uuid_m,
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
          if let Some(cur) = locked
            .store
            .accounts
            .iter_mut()
            .find(|a| a.provider_id == provider_id && a.uuid == uuid)
          {
            cur.keep_ready = prev;
            cur.keep_ready_updated_at_ms = prev_updated;
          }
          let rollback_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) + 1;
          locked.account_keep_ready_gen.insert(key, rollback_gen);
          return Err(err);
        }
        self.mark_store_dirty();
      }
      (next_gen, Some(acc), snap)
    };
    if let Some(acc) = acc_opt {
      if enabled {
        self.spawn_single_account_keep_ready_warmup(app, acc, next_gen);
      } else {
        if acc.provider_id.is_muse() {
          crate::protocol_muse::sync_muse_priority_account_pool_key(&acc.uuid, None, None);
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
      if key.provider_id.is_muse() {
        crate::protocol_muse::sync_muse_priority_account_pool_key(&uuid, None, None);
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
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      self.persist_store_serialized(save_rev).await?;
      let mut locked = self.inner.lock().await;

      #[cfg(desktop)]
      let closed = {
        locked.prewarm_failed.remove(&key);
        locked.keep_ready_waiting_reasons.remove(&key);
        locked.keep_ready_errors.remove(&key);
        locked.cookie_checked_at.remove(&key);
        locked.group_context_synced.retain(|(_, k), _| k != &key);
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
          Self::apply_desktop_layout_locked(app, &locked);
          true
        } else {
          false
        }
      };
      #[cfg(not(desktop))]
      let closed = false;

      let pdir = locked.app_data_dir.join("profiles").join(&uuid);
      (active_matches, closed, pdir)
    };

    if provider_id.is_dot() {
      crate::protocol_dot::clear_oauth_credentials(&dot_profile_dir);
    }

    if closed_desktop_view {
      tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    match self.delete_profile_for_key(app, &uuid).await {
      Ok(()) => {
        let save_rev = {
          let mut locked = self.inner.lock().await;
          locked.store.pending_cleanup.retain(|k| k != &key);
          self.bump_store_disk_revision()
        };
        self.persist_store_serialized(save_rev).await?;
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
  ) -> Result<ManagerSnapshot, String> {
    let shortcut = raw_shortcut.trim().to_string();
    if shortcut.chars().count() > 80 {
      return Err("全局快捷键长度过长".to_string());
    }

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

    let next_auto_approve = auto_approve.unwrap_or_else(|| self.auto_approve.load(Ordering::SeqCst));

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
      locked.store.settings.minimize_to_tray = minimize_to_tray;
      locked.store.settings.global_shortcut = shortcut;
      locked.store.settings.auto_approve = next_auto_approve;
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
      }
      return Err(err);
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
              && locked.in_flight_group_members.get(&k).copied().unwrap_or(0) == 0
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
