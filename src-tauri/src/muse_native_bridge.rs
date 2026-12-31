use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex as StdMutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};
use tokio::sync::{mpsc, watch, Mutex};
use uuid::Uuid;

use crate::builtin_browser::{
  capture_builtin_browser_snapshot, capture_webview_screenshot_base64, eval_webview_json,
  normalize_browser_url, MuseTabPhase,
};
#[cfg(windows)]
use crate::builtin_browser::{cdp_click_at, cdp_hover_at, cdp_press_key, cdp_scroll_at};
use crate::protocol_muse::{
  classify_muse_connect_error, MuseExtensionConnectOutcome, MuseExtensionNoiseConn,
};
use crate::session_manager::SessionManager;

const NATIVE_PAGE_JS: &str = include_str!("muse_native_page.js");
const MAX_OP_CACHE: usize = 64;
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(25);
const MAX_PAGE_COMMAND_MS: u64 = 25_000;

static TAB_BLOCKED_RULES: OnceLock<StdMutex<HashMap<String, Vec<String>>>> = OnceLock::new();

#[derive(Clone)]
struct NativeTabOwner {
  endpoint: Weak<Mutex<NativeEndpointState>>,
  binding_id: String,
  browser_task_id: String,
  caller_key: String,
}

static NATIVE_TAB_OWNERS: OnceLock<StdMutex<HashMap<String, NativeTabOwner>>> = OnceLock::new();

pub(crate) fn set_tab_blocked_rules(tab_id: &str, rules: Vec<String>) {
  let map = TAB_BLOCKED_RULES.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(mut guard) = map.lock() {
    guard.insert(tab_id.to_string(), rules);
  }
}

pub(crate) fn clear_tab_blocked_rules(tab_id: &str) {
  if let Some(map) = TAB_BLOCKED_RULES.get() {
    if let Ok(mut guard) = map.lock() {
      guard.remove(tab_id);
    }
  }
}

pub(crate) fn is_tab_url_blocked(tab_id: &str, url_str: &str) -> bool {
  let Some(map) = TAB_BLOCKED_RULES.get() else {
    return false;
  };
  let Ok(guard) = map.lock() else {
    return false;
  };
  let Some(rules) = guard.get(tab_id) else {
    return false;
  };
  is_url_blocked_by_rules(url_str, rules)
}

fn register_native_tab_owner(tab_id: &str, owner: NativeTabOwner) {
  let map = NATIVE_TAB_OWNERS.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(mut guard) = map.lock() {
    guard.insert(tab_id.to_string(), owner);
  }
}

fn unregister_native_tab_owner(tab_id: &str) -> Option<NativeTabOwner> {
  NATIVE_TAB_OWNERS.get()?.lock().ok()?.remove(tab_id)
}

/// 用户关闭、回收和代理阻断也会销毁视图。持有管理器锁时不能等待端点锁。
pub(crate) fn forget_native_tab(tab_id: &str) {
  clear_tab_blocked_rules(tab_id);
  let Some(owner) = unregister_native_tab_owner(tab_id) else { return };
  let Some(endpoint) = owner.endpoint.upgrade() else { return };
  if let Ok(mut state) = endpoint.try_lock() {
    state.targets.retain(|_, t| t.tab_id != tab_id);
    return;
  }
  let id = tab_id.to_owned();
  tauri::async_runtime::spawn(async move {
    endpoint.lock().await.targets.retain(|_, t| t.tab_id != id);
  });
}

pub(crate) fn lookup_native_tab_owner(
  tab_id: &str,
) -> Option<(Arc<Mutex<NativeEndpointState>>, String, String, String)> {
  let map = NATIVE_TAB_OWNERS.get()?;
  let mut guard = map.lock().ok()?;
  let entry = guard.get(tab_id)?;
  if let Some(endpoint) = entry.endpoint.upgrade() {
    Some((
      endpoint,
      entry.binding_id.clone(),
      entry.browser_task_id.clone(),
      entry.caller_key.clone(),
    ))
  } else {
    guard.remove(tab_id);
    None
  }
}

pub(crate) async fn adopt_popup_for_native_tab(
  source_tab_id: &str,
  app: &AppHandle,
  raw_url: String,
) -> Result<(), String> {
  let norm = normalize_browser_url(raw_url.trim())?;
  if is_tab_url_blocked(source_tab_id, &norm) {
    return Err("navigation_blocked".to_string());
  }
  let Some((state_arc, binding_id, browser_task_id, caller_key)) =
    lookup_native_tab_owner(source_tab_id)
  else {
    return Err("stale_page".to_string());
  };
  let (mgr, blocked_rules) = {
    let st = state_arc.lock().await;
    if st.find_active_task_by_binding(&binding_id).is_none() {
      return Err("stale_task".to_string());
    }
    if st.at_target_capacity(&binding_id) {
      return Err("target_capacity".to_string());
    }
    if is_url_blocked_by_rules(&norm, &st.blocked_rules) {
      return Err("navigation_blocked".to_string());
    }
    (Arc::clone(&st.session_mgr), st.blocked_rules.clone())
  };

  let (view, new_tab_id, new_tab_label) = mgr
    .create_background_builtin_browser_tab_for_muse(app, &caller_key, Some("about:blank".to_string()))
    .await?;

  let mut st = state_arc.lock().await;
  if st.find_active_task_by_binding(&binding_id).is_none()
    || !st.targets.values().any(|t| t.tab_id == source_tab_id)
    || app.get_webview(&new_tab_label).is_none()
  {
    drop(st);
    let _ = mgr.close_builtin_browser_tab_internal(app, &new_tab_id).await;
    return Err("stale_task".to_string());
  }
  if st.at_target_capacity(&binding_id) {
    drop(st);
    let _ = mgr.close_builtin_browser_tab_internal(app, &new_tab_id).await;
    return Err("target_capacity".to_string());
  }
  let effective_rules = if st.blocked_rules.is_empty() {
    blocked_rules
  } else {
    st.blocked_rules.clone()
  };
  if is_url_blocked_by_rules(&norm, &effective_rules) {
    drop(st);
    let _ = mgr.close_builtin_browser_tab_internal(app, &new_tab_id).await;
    return Err("navigation_blocked".to_string());
  }
  let target_num = st.next_target_num;
  st.next_target_num += 1;
  let target_id = format!("tab:{target_num}");
  let page_ref = format!("page_{}", Uuid::new_v4().simple());
  st.targets.insert(
    target_id.clone(),
    NativeTarget {
      target_id,
      page_ref,
      tab_id: new_tab_id.clone(),
      tab_label: new_tab_label.clone(),
      browser_task_id: browser_task_id.clone(),
      binding_id: binding_id.clone(),
      doc_id: None,
      url: norm.clone(),
      title: "新标签页".to_string(),
      ready: false,
    },
  );
  set_tab_blocked_rules(&new_tab_id, effective_rules);
  register_native_tab_owner(
    &new_tab_id,
    NativeTabOwner {
      endpoint: Arc::downgrade(&state_arc),
      binding_id,
      browser_task_id,
      caller_key,
    },
  );
  drop(st);
  if norm != "about:blank" {
    if let Ok(parsed) = norm.parse() {
      let _ = view.navigate(parsed);
    }
    mgr.update_builtin_browser_tab_meta(app, &new_tab_id, &new_tab_label, &norm, "");
  }
  Ok(())
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) async fn migrate_native_tab_labels(migrations: &[(String, String)]) {
  for (tab_id, new_label) in migrations {
    if let Some((state_arc, _, _, _)) = lookup_native_tab_owner(tab_id) {
      let mut st = state_arc.lock().await;
      for tgt in st.targets.values_mut() {
        if tgt.tab_id == *tab_id && tgt.tab_label != *new_label {
          tgt.replace_view(new_label);
        }
      }
    }
  }
}

#[derive(Debug, Clone)]
pub(crate) struct NativeTaskBinding {
  pub browser_task_id: String,
  pub binding_id: String,
  pub control_mode: String,
  pub control_epoch: i64,
  pub state: String,
  pub retired: bool,
  pub cleanup_complete: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct NativeTarget {
  pub target_id: String,
  pub page_ref: String,
  pub tab_id: String,
  pub tab_label: String,
  pub browser_task_id: String,
  pub binding_id: String,
  pub doc_id: Option<String>,
  pub url: String,
  pub title: String,
  pub ready: bool,
}

impl NativeTarget {
  fn invalidate_document(&mut self) {
    self.ready = false;
    self.doc_id = None;
  }

  #[cfg_attr(not(windows), allow(dead_code))]
  fn replace_view(&mut self, new_label: &str) {
    self.tab_label = new_label.to_owned();
    self.page_ref = format!("page_{}", Uuid::new_v4().simple());
    self.invalidate_document();
  }

  fn same_view(&self, other: &NativeTarget) -> bool {
    self.page_ref == other.page_ref && self.tab_label == other.tab_label && self.binding_id == other.binding_id
  }

  fn accept_document(&mut self, doc_id: &str, metadata: &Value) {
    self.doc_id = Some(doc_id.to_owned());
    self.ready = true;
    if let Some(url) = metadata.get("url").and_then(Value::as_str) {
      self.url = url.to_owned();
    }
    if let Some(title) = metadata.get("title").and_then(Value::as_str) {
      self.title = title.to_owned();
    }
  }
}

pub(crate) struct NativeEndpointState {
  pub app: AppHandle,
  pub trace_dir: Option<std::path::PathBuf>,
  pub session_mgr: Arc<SessionManager>,
  pub _account_uuid: String,
  pub display_name: String,
  pub caller_key: String,
  pub node_id: String,
  pub runtime_id: String,
  pub generation: u64,
  pub tasks: HashMap<String, NativeTaskBinding>,
  pub targets: HashMap<String, NativeTarget>,
  pub next_target_num: u64,
  pub policy_revision: i64,
  pub blocked_policy_revision: i64,
  pub blocked_rules: Vec<String>,
  pub header_policy_revision: i64,
  pub navigation_outcome_sequence: i64,
  pub desktop_defaults_enabled: bool,
  pub task_exec_locks: HashMap<String, Arc<Mutex<()>>>,
  pub op_cache: HashMap<String, Value>,
  pub op_order: VecDeque<String>,
  pub ambiguous_ops: HashMap<String, HashSet<String>>,
}

impl NativeEndpointState {
  fn new(
    app: AppHandle,
    session_mgr: Arc<SessionManager>,
    account_uuid: String,
    display_name: String,
    node_id: String,
    runtime_id: String,
    generation: u64,
  ) -> Self {
    let trace_dir = app.path().app_data_dir().ok();
    Self {
      caller_key: format!("muse:{}", account_uuid.trim()),
      app,
      trace_dir,
      session_mgr,
      _account_uuid: account_uuid,
      display_name,
      node_id,
      runtime_id,
      generation,
      tasks: HashMap::new(),
      targets: HashMap::new(),
      next_target_num: 1,
      policy_revision: 0,
      blocked_policy_revision: 0,
      blocked_rules: Vec::new(),
      header_policy_revision: 0,
      navigation_outcome_sequence: 0,
      desktop_defaults_enabled: false,
      task_exec_locks: HashMap::new(),
      op_cache: HashMap::new(),
      op_order: VecDeque::new(),
      ambiguous_ops: HashMap::new(),
    }
  }

  fn identity(&self) -> Value {
    json!({
      "browser_instance_id": self.runtime_id,
      "websocket_generation": self.generation,
    })
  }

  fn find_active_task_by_binding(&self, binding_id: &str) -> Option<&NativeTaskBinding> {
    self
      .tasks
      .values()
      .find(|t| !t.retired && t.binding_id == binding_id)
  }

  fn find_active_task_by_binding_mut(&mut self, binding_id: &str) -> Option<&mut NativeTaskBinding> {
    self
      .tasks
      .values_mut()
      .find(|t| !t.retired && t.binding_id == binding_id)
  }

  fn at_target_capacity(&self, binding_id: &str) -> bool {
    self.targets.values().filter(|t| t.binding_id == binding_id).nth(9).is_some()
  }

  fn targets_for_binding(&self, binding_id: &str) -> Vec<NativeTarget> {
    self
      .targets
      .values()
      .filter(|t| t.binding_id == binding_id)
      .cloned()
      .collect()
  }

  fn resolve_target_id(&self, page: &Value) -> Option<String> {
    if let Some(s) = page.as_str().map(str::trim).filter(|s| !s.is_empty()) {
      if let Some(t) = self.targets.values().find(|t| t.page_ref == s) {
        return Some(t.target_id.clone());
      }
    }
    extract_target_id_from_page_ref(page)
  }

  fn cache_op(&mut self, op_key: String, resp: Value) {
    if !self.op_cache.contains_key(&op_key) {
      if self.op_order.len() >= MAX_OP_CACHE {
        if let Some(oldest) = self.op_order.pop_front() {
          self.op_cache.remove(&oldest);
        }
      }
      self.op_order.push_back(op_key.clone());
    }
    self.op_cache.insert(op_key, resp);
  }

  pub(crate) fn record_ambiguous_op(&mut self, binding_id: &str, op_id: &str) {
    self
      .ambiguous_ops
      .entry(binding_id.to_string())
      .or_default()
      .insert(op_id.to_string());
  }

  pub(crate) fn is_ambiguous_op(&self, binding_id: &str, op_id: &str) -> bool {
    self
      .ambiguous_ops
      .get(binding_id)
      .is_some_and(|ops| ops.contains(op_id))
  }

  pub(crate) fn clear_ambiguous_ops_for_binding(&mut self, binding_id: &str) {
    self.ambiguous_ops.remove(binding_id);
  }
}

const NATIVE_TRACE_MAX_BYTES: u64 = 256 * 1024;

/// 每次写文件，系统至少要弄脏一整页再加上目录信息（实测约 19 KB），一行日志只有一百多字节。
/// 所以先攒在内存里，隔这么久一起写。
const NATIVE_TRACE_FLUSH_DELAY: Duration = Duration::from_secs(5);
const NATIVE_TRACE_BUFFER_MAX_BYTES: usize = 32 * 1024;

static NATIVE_TRACE_BUFFER: StdMutex<BTreeMap<std::path::PathBuf, String>> =
  StdMutex::new(BTreeMap::new());

/// 多个 Muse 账号的连接会同时写这份日志：整行进缓冲并加锁，避免行与行交错。
fn append_native_trace(trace_dir: Option<&std::path::Path>, line: &str) {
  let Some(dir) = trace_dir else {
    return;
  };
  let ms = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis())
    .unwrap_or(0);
  let entry = format!("[{ms}] {line}\n");
  let mut buffers = NATIVE_TRACE_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
  let buffer = buffers.entry(dir.to_path_buf()).or_default();
  let starts_batch = buffer.is_empty();
  buffer.push_str(&entry);
  let mut write_now = buffer.len() >= NATIVE_TRACE_BUFFER_MAX_BYTES;
  if !write_now && starts_batch {
    let flush_dir = dir.to_path_buf();
    // 线程建不出来时不能 panic：这里跑在 Muse 通道的任务里，直接写盘即可。
    write_now = std::thread::Builder::new()
      .name("muse-trace-flush".into())
      .spawn(move || {
        std::thread::sleep(NATIVE_TRACE_FLUSH_DELAY);
        flush_native_trace_dir(&flush_dir);
      })
      .is_err();
  }
  if write_now {
    write_native_trace(dir, &std::mem::take(buffer));
  }
}

fn flush_native_trace_dir(dir: &std::path::Path) {
  let mut buffers = NATIVE_TRACE_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
  if let Some(text) = buffers.remove(dir) {
    write_native_trace(dir, &text);
  }
}

/// panic 时调用，保住崩溃前最后几行。锁可能正被出事的线程拿着，所以拿不到就跳过，绝不等待。
pub(crate) fn try_flush_native_trace() {
  let mut buffers = match NATIVE_TRACE_BUFFER.try_lock() {
    Ok(guard) => guard,
    Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
    Err(std::sync::TryLockError::WouldBlock) => return,
  };
  for (dir, text) in std::mem::take(&mut *buffers) {
    write_native_trace(&dir, &text);
  }
}

/// 退出前调用，把还没写出的几行补上。
pub(crate) fn flush_native_trace() {
  let mut buffers = NATIVE_TRACE_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
  for (dir, text) in std::mem::take(&mut *buffers) {
    write_native_trace(&dir, &text);
  }
}

/// 超过上限时把旧日志转存为 `.1.log`，而不是清空，排查时仍能看到上一段记录。
/// 调用方必须持有 `NATIVE_TRACE_BUFFER` 的锁。
fn write_native_trace(dir: &std::path::Path, text: &str) {
  use std::io::Write as _;
  if text.is_empty() {
    return;
  }
  let path = dir.join("muse-native-trace.log");
  if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > NATIVE_TRACE_MAX_BYTES) {
    let _ = std::fs::rename(&path, dir.join("muse-native-trace.1.log"));
  }
  if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
    let _ = f.write_all(text.as_bytes());
  }
}

pub(crate) fn deterministic_node_id(account_uuid: &str) -> String {
  let mut hasher = Sha256::new();
  hasher.update(b"agentme-muse-native:");
  hasher.update(account_uuid.trim().as_bytes());
  let digest = hasher.finalize();
  let mut bytes = [0u8; 16];
  bytes.copy_from_slice(&digest[..16]);
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  Uuid::from_bytes(bytes).hyphenated().to_string()
}

pub(crate) fn extension_platform_display_name() -> &'static str {
  if cfg!(target_os = "macos") {
    "Chrome on macOS"
  } else if cfg!(windows) {
    "Chrome on Windows"
  } else {
    "Chrome on Linux"
  }
}

pub(crate) fn host_reply_capabilities() -> Value {
  json!({
    "card_fill": { "contract_version": 1 },
    "card_fill_form_shapes": { "contract_version": 1 },
    "card_fill_held_key": { "contract_version": 1, "max_key_lifetime_secs": 11100 },
    "card_fill_reproof": { "contract_version": 1 },
    "card_fill_staged": { "contract_version": 1, "max_key_lifetime_secs": 11100 },
    "control_display_labels": { "contract_version": 1 },
    "credential_seal_info": { "contract_version": 1 },
    "image_loads": { "contract_version": 2 },
    "sdk_hbi_version": "3.147.20",
    "sdk_target": "wasm32-unknown-unknown",
    "private_shopify_cart": { "contract_version": 1 },
  })
}

pub(crate) fn host_inventory_and_caps() -> Value {
  let mut map = match host_reply_capabilities() {
    Value::Object(m) => m,
    _ => serde_json::Map::new(),
  };
  map.insert("pointer_hold".into(), json!({ "contract_version": 1 }));
  map.insert("desktop_defaults".into(), json!({ "contract_version": 1 }));
  map.insert("input_parity".into(), json!({ "contract_version": 1 }));
  map.insert(
    "visual_capture".into(),
    json!({
      "contract_version": 1,
      "formats": ["image/jpeg", "image/png"],
      "supported": cfg!(any(target_os = "macos", windows))
    }),
  );
  map.insert(
    "trusted_input".into(),
    json!({
      "contract_version": 1,
      "native_cdp": cfg!(windows),
      "dom_fallback": true
    }),
  );
  Value::Object(map)
}

pub(crate) fn build_register_capabilities_payload(
  node_id: &str,
  runtime_id: &str,
  generation: u64,
) -> Value {
  let display = extension_platform_display_name();
  let link_nonce = Uuid::new_v4().hyphenated().to_string();
  json!({
    "client_id": node_id,
    "platform": "chrome_extension",
    "display_name": display,
    "version": "2.1.86",
    "enabled_permissions": [],
    "link_nonce": link_nonce,
    "device_metadata": {
      "device_family": "chrome",
      "model_id": display,
      "is_wakeup_supported": false,
      "delivery_app": "chrome_extension",
      "metadata": {
        "browser_endpoint_protocol_revision": "2",
        "browser_harness_kind": "core_sdk",
        "browser_harness_version": "2",
        "browser_endpoint_runtime_incarnation": runtime_id,
        "browser_endpoint_connection_generation": generation.to_string(),
        "browser_endpoint_capacity": "10",
        "browser_endpoint_max_targets_per_task": "10",
        "action_boundary_consent_supported": "true",
        "browser_endpoint_reregistered_task_ids": "true",
        "browser_endpoint_client_enabled": "true",
        "browser_endpoint_client_default": "true",
        "browser_endpoint_wake_push": "false",
        "browser_endpoint_web_push_endpoint": "",
        "browser_endpoint_web_push_status": "no_push_manager"
      }
    },
    "capabilities": {
      "data_sources": {},
      "device_commands": {
        "browser.endpoint.v1": {
          "timeout_ms": 120000,
          "supports_background_execution": true
        }
      },
      "hatch_app_commands": {}
    }
  })
}

pub(crate) fn parse_client_invoke_request(params_json: &str) -> Result<Value, String> {
  let parsed: Value = serde_json::from_str(params_json)
    .map_err(|_| "Invalid browser request JSON.".to_string())?;
  if let Some(inner_str) = parsed.get("argumentsJson").and_then(|v| v.as_str()) {
    let inner: Value = serde_json::from_str(inner_str)
      .map_err(|_| "Invalid browser inner argumentsJson.".to_string())?;
    return Ok(inner);
  }
  if parsed.is_object() {
    Ok(parsed)
  } else {
    Err("Invalid browser request object.".to_string())
  }
}

pub(crate) fn endpoint_error_payload(request_id: &str, code: &str, ambiguous: bool) -> Value {
  json!({
    "id": request_id,
    "error": {
      "code": code,
      "message": format!("Browser endpoint refused: {code}"),
      "ambiguous_mutation": ambiguous,
    }
  })
}

fn endpoint_ok_payload(request_id: &str, result: Value) -> Value {
  json!({
    "id": request_id,
    "result": result,
  })
}

pub(crate) fn build_owner_snapshot(
  runtime_id: &str,
  generation: u64,
  task: &NativeTaskBinding,
  owned_targets: &[NativeTarget],
  selected_target_id: Option<&str>,
) -> Value {
  let make_ref = |tid: &str| {
    json!({
      "kind": "cdpTarget",
      "browserInstanceId": runtime_id,
      "targetId": tid,
    })
  };
  let owned: Vec<Value> = owned_targets
    .iter()
    .map(|t| make_ref(&t.target_id))
    .collect();
  let ready: Vec<Value> = owned_targets
    .iter()
    .filter(|t| t.ready)
    .map(|t| make_ref(&t.target_id))
    .collect();
  json!({
    "browserInstanceId": runtime_id,
    "generation": generation,
    "task": {
      "browserTaskId": task.browser_task_id,
      "bindingId": task.binding_id,
    },
    "storageMode": "shared",
    "browserContextId": Value::Null,
    "control": if task.retired {
      "stopped"
    } else if task.control_mode == "human" {
      "human"
    } else {
      "automation"
    },
    "controlRevision": task.control_epoch,
    "ownedTargets": owned,
    "readyTargets": ready,
    "selectedTarget": selected_target_id.map(make_ref),
  })
}

pub(crate) struct ReportEnvelopeArgs<'a> {
  pub operation_id: &'a str,
  pub page: &'a str,
  pub task_ref: &'a Value,
  pub outcome: Value,
  pub effect: &'a str,
  pub receipt: Option<Value>,
  pub observation: Option<Value>,
  pub document: Option<&'a str>,
  pub page_metadata: Option<Value>,
  pub execution_ms: u64,
}

pub(crate) fn build_report_envelope(args: ReportEnvelopeArgs<'_>) -> Value {
  let receipt_val = match args.receipt {
    Some(r) => json!({ "kind": "available", "receipt": r }),
    None => json!({ "kind": "notProduced" }),
  };
  let obs_val = match args.observation {
    Some(o) => json!({ "kind": "available", "observation": o }),
    None => json!({ "kind": "notRequested" }),
  };
  let meta_val = args.page_metadata.map(|m| {
    json!({
      "document": args.document,
      "metadata": m,
    })
  });
  json!({
    "apiVersion": 2,
    "report": {
      "operationId": args.operation_id,
      "page": args.page,
      "task": args.task_ref,
      "outcome": args.outcome,
      "effect": args.effect,
      "progress": Value::Null,
      "settlement": "settled",
      "receipt": receipt_val,
      "observation": obs_val,
      "continuation": Value::Null,
      "document": args.document,
      "pageMetadata": meta_val,
      "timings": {
        "queuedMs": 0,
        "executionMs": args.execution_ms,
        "observationMs": if matches!(obs_val["kind"].as_str(), Some("available")) { 2 } else { 0 }
      }
    }
  })
}

pub(crate) fn build_page_close_receipt(op_id: &str) -> Value {
  json!({
    "apiVersion": 2,
    "receipt": {
      "operationId": op_id,
      "outcome": { "kind": "closed" },
      "settlement": "settled",
    }
  })
}

#[cfg(test)]
fn default_page_metadata(url: &str, title: &str) -> Value {
  let vp_scope = format!(
    "vp_{}_0000000000000000_0000000000000000",
    Uuid::new_v4().simple()
  );
  json!({
    "url": url,
    "title": title,
    "viewport": {
      "width": 1280.0,
      "height": 800.0,
      "deviceScaleFactor": Value::Null,
      "scope": vp_scope,
      "scrollX": 0.0,
      "scrollY": 0.0,
      "scrollMaxY": 0
    },
    "contentType": "text/html"
  })
}

fn build_rejected_outcome(code: &str) -> Value {
  json!({
    "kind": "rejected",
    "failure": {
      "code": code,
      "detail": Value::Null,
    }
  })
}

fn unwrap_request_envelope<'a>(params: &'a Value) -> &'a Value {
  params.get("request").unwrap_or(params)
}

struct PageExecOk {
  receipt: Value,
  observation: Option<Value>,
  doc_id: String,
  metadata: Value,
}

struct PageExecErr {
  code: &'static str,
  detail: String,
  ambiguous: bool,
}

type PageExecResult = Result<PageExecOk, PageExecErr>;

const PAGE_READY_TIMEOUT: &str = "等待页面就绪超时";

fn failed_page_phase(err: &PageExecErr, blank: bool) -> MuseTabPhase {
  if blank && err.code == "unavailable" {
    MuseTabPhase::Blank
  } else if err.ambiguous || err.detail == PAGE_READY_TIMEOUT {
    MuseTabPhase::Unconfirmed
  } else {
    MuseTabPhase::Failed
  }
}

// Keep page text, destinations and command arguments out of the manager UI.
fn activity_kind(cmd: &str) -> &'static str {
  match cmd {
    "navigate" | "reload" | "history" => "navigate",
    "observe" | "readPage" | "readElement" | "capture" | "captureScreenshot" | "screenshot" => {
      "read"
    }
    "click" | "clickAt" => "click",
    "fill" | "fillAt" | "press" | "select" | "setChecked" => "input",
    "scroll" | "scrollAt" => "scroll",
    "wait" => "wait",
    _ => "interact",
  }
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
enum NativeCdpInputPlan {
  ClickAt { x: f64, y: f64 },
  Hover { x: f64, y: f64 },
  ScrollAt { x: f64, y: f64, delta_x: f64, delta_y: f64 },
  Press { key: String },
}

#[allow(dead_code)]
fn extract_point_xy(command: &Value) -> Option<(f64, f64)> {
  let pt = command.get("point")?;
  let x = pt.get("x").and_then(Value::as_f64)?;
  let y = pt.get("y").and_then(Value::as_f64)?;
  if x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 {
    Some((x, y))
  } else {
    None
  }
}

#[allow(dead_code)]
fn extract_native_cdp_input_plan(command: &Value) -> Option<NativeCdpInputPlan> {
  let kind = command.get("kind").and_then(Value::as_str)?;
  match kind {
    "clickAt" => {
      let (x, y) = extract_point_xy(command)?;
      Some(NativeCdpInputPlan::ClickAt { x, y })
    }
    "hover" => {
      let (x, y) = extract_point_xy(command)?;
      Some(NativeCdpInputPlan::Hover { x, y })
    }
    "scrollAt" => {
      let (x, y) = extract_point_xy(command)?;
      let delta_x = command
        .get("deltaX")
        .or_else(|| command.get("delta").and_then(|d| d.get("x")))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
      let delta_y = command
        .get("deltaY")
        .or_else(|| command.get("delta").and_then(|d| d.get("y")))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
      if delta_x == 0.0 && delta_y == 0.0 {
        return None;
      }
      Some(NativeCdpInputPlan::ScrollAt {
        x,
        y,
        delta_x,
        delta_y,
      })
    }
    "press" => {
      if command.get("target").is_some_and(|t| !t.is_null()) {
        return None;
      }
      let key = command
        .get("key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
      Some(NativeCdpInputPlan::Press {
        key: key.to_string(),
      })
    }
    _ => None,
  }
}

fn wants_observation_screenshot(command: &Value, observe_after: &Value) -> bool {
  let truthy = |obj: &Value, key: &str| obj.get(key).and_then(Value::as_bool) == Some(true);
  truthy(command, "includeScreenshot")
    || truthy(command, "screenshot")
    || truthy(observe_after, "includeScreenshot")
    || truthy(observe_after, "screenshot")
}

fn annotate_action_receipt(receipt: &mut Value, cmd_kind: &str, is_trusted: bool, input_mode: &str) {
  if !matches!(
    cmd_kind,
    "click" | "clickAt" | "hover" | "fill" | "fillAt" | "press" | "select" | "setChecked" | "scroll" | "scrollAt"
  ) {
    return;
  }
  if let Some(obj) = receipt.as_object_mut() {
    obj.insert(
      "inputParity".to_string(),
      json!({
        "isTrusted": is_trusted,
        "inputMode": input_mode
      }),
    );
  }
}

fn receipt_phase(metadata: &Value) -> MuseTabPhase {
  match metadata["url"].as_str().map(str::trim) {
    Some("about:blank" | "") => MuseTabPhase::Blank,
    Some(url) if url.starts_with("https://") || url.starts_with("http://") => MuseTabPhase::Confirmed,
    _ => MuseTabPhase::Unconfirmed,
  }
}

fn is_mutating_page_command(cmd_kind: &str) -> bool {
  matches!(
    cmd_kind,
    "navigate"
      | "reload"
      | "history"
      | "click"
      | "clickAt"
      | "hover"
      | "focus"
      | "fill"
      | "fillAt"
      | "press"
      | "select"
      | "setChecked"
      | "scroll"
      | "scrollAt"
  )
}

fn extract_rule_strings(arr: &[Value]) -> Vec<String> {
  let mut out = Vec::new();
  for item in arr {
    if let Some(s) = item.as_str() {
      let clean = s.trim();
      if !clean.is_empty() {
        out.push(clean.to_string());
      }
      continue;
    }
    if let Some(obj) = item.as_object() {
      if obj.get("enabled").and_then(|v| v.as_bool()) == Some(false) {
        continue;
      }
      if let Some(s) = obj
        .get("pattern")
        .or_else(|| obj.get("domain"))
        .or_else(|| obj.get("host"))
        .or_else(|| obj.get("hostname"))
        .or_else(|| obj.get("url"))
        .or_else(|| obj.get("origin"))
        .or_else(|| obj.get("match"))
        .or_else(|| obj.get("site"))
        .or_else(|| obj.get("rule"))
        .or_else(|| obj.get("value"))
        .and_then(|v| v.as_str())
      {
        let clean = s.trim();
        if !clean.is_empty() {
          out.push(clean.to_string());
        }
      }
    }
  }
  out
}

pub(crate) fn parse_blocked_policy_rules(params: &Value) -> Option<Vec<String>> {
  let containers: Vec<&Value> = [
    Some(params),
    params.get("policy"),
    params.get("blocked_policy"),
    params.get("blockedPolicy"),
  ]
  .into_iter()
  .flatten()
  .collect();
  for container in containers {
    for key in [
      "rules",
      "entries",
      "domains",
      "hosts",
      "blocked_domains",
      "blockedDomains",
      "blocked_hosts",
      "blockedHosts",
      "blocked_sites",
      "blockedSites",
      "blocked_urls",
      "blockedUrls",
      "blocked_rules",
      "blockedRules",
      "patterns",
      "sites",
    ] {
      if let Some(arr) = container.get(key).and_then(|v| v.as_array()) {
        return Some(extract_rule_strings(arr));
      }
    }
  }
  None
}

fn parse_policy_blocked_rules_only(params: &Value) -> Option<Vec<String>> {
  if let Some(sub) = params.get("blocked_policy").or_else(|| params.get("blockedPolicy")) {
    if let Some(rules) = parse_blocked_policy_rules(sub) {
      return Some(rules);
    }
  }
  let containers: Vec<&Value> = [Some(params), params.get("policy")].into_iter().flatten().collect();
  for container in containers {
    for key in [
      "blocked_domains",
      "blockedDomains",
      "blocked_hosts",
      "blockedHosts",
      "blocked_sites",
      "blockedSites",
      "blocked_urls",
      "blockedUrls",
      "blocked_rules",
      "blockedRules",
    ] {
      if let Some(arr) = container.get(key).and_then(|v| v.as_array()) {
        return Some(extract_rule_strings(arr));
      }
    }
  }
  None
}

fn glob_match(pattern: &str, text: &str) -> bool {
  let p: Vec<char> = pattern.chars().collect();
  let t: Vec<char> = text.chars().collect();
  let mut pi = 0usize;
  let mut ti = 0usize;
  let mut star_pi: Option<usize> = None;
  let mut star_ti = 0usize;
  while ti < t.len() {
    if pi < p.len() && p[pi] == t[ti] {
      pi += 1;
      ti += 1;
    } else if pi < p.len() && p[pi] == '*' {
      star_pi = Some(pi);
      star_ti = ti;
      pi += 1;
    } else if let Some(sp) = star_pi {
      pi = sp + 1;
      star_ti += 1;
      ti = star_ti;
    } else {
      return false;
    }
  }
  while pi < p.len() && p[pi] == '*' {
    pi += 1;
  }
  pi == p.len()
}

pub(crate) fn is_url_blocked_by_rules(url_str: &str, rules: &[String]) -> bool {
  let Ok(parsed) = url::Url::parse(url_str) else {
    return false;
  };
  let Some(host_raw) = parsed.host_str() else {
    return false;
  };
  let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
  let full_url = parsed.as_str().to_ascii_lowercase();
  let host_and_path = format!(
    "{}{}",
    match parsed.port() {
      Some(p) => format!("{host}:{p}"),
      None => host.clone(),
    },
    parsed.path().to_ascii_lowercase()
  );

  for raw in rules {
    let mut rule = raw.trim().to_ascii_lowercase();
    if rule.is_empty() {
      continue;
    }
    if rule == "*" || rule == "*://*/*" {
      return true;
    }
    if rule.contains("://") {
      if rule.contains('*') {
        if glob_match(&rule, &full_url) {
          return true;
        }
      } else {
        let base = rule.trim_end_matches('/');
        if full_url == base
          || full_url
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#'))
        {
          return true;
        }
      }
      continue;
    }
    if rule.contains('/') {
      let clean = rule.trim_start_matches("*.");
      if rule.contains('*') {
        if glob_match(clean, &host_and_path) || glob_match(&rule, &host_and_path) {
          return true;
        }
      } else if host_and_path == clean || host_and_path.starts_with(clean) {
        return true;
      }
      continue;
    }
    rule = rule.trim_start_matches("*.").trim_end_matches('.').to_string();
    if rule.is_empty() {
      continue;
    }
    if rule.contains('*') {
      if glob_match(&rule, &host) {
        return true;
      }
    } else if host == rule || host.ends_with(&format!(".{rule}")) {
      return true;
    }
  }
  false
}

fn navigation_committed(value: &Value, nonce: &str, before: &str, destination: Option<&str>, reload: bool) -> bool {
  let (Some(current_nonce), Some(url)) = (value["nonce"].as_str(), value["href"].as_str()) else {
    return false;
  };
  if !usable_document_url(url, destination) {
    return false;
  }
  current_nonce != nonce || (!reload && url != before && destination.is_none_or(|target| url == target))
}

fn usable_document_url(url: &str, destination: Option<&str>) -> bool {
  url.starts_with("http://") || url.starts_with("https://")
    || (url == "about:blank" && destination.is_none_or(|target| target == "about:blank"))
}

async fn wait_for_navigation_commit_and_ready(
  wv: &tauri::Webview,
  nonce: &str,
  before: &str,
  destination: Option<&str>,
  reload: bool,
  max_ms: u64,
) -> Option<String> {
  let started = Instant::now();
  // Reading innerText here would force a layout of the whole page on every poll.
  let script = "JSON.stringify({nonce:String(window.__agentmeNavNonce||''),rs:document.readyState,href:location.href})";
  while let Some(remaining) = max_ms.checked_sub(started.elapsed().as_millis() as u64) {
    if remaining == 0 {
      break;
    }
    if let Ok(val) = eval_webview_json(wv, script, remaining.min(500)).await {
      if matches!(val["rs"].as_str(), Some("complete" | "interactive"))
        && navigation_committed(&val, nonce, before, destination, reload)
      {
        return val["href"].as_str().map(str::to_owned);
      }
    }
    tokio::time::sleep(Duration::from_millis(remaining.min(80))).await;
  }
  None
}

fn page_driver_envelope(command: &Value, observe_after: &Value, document: Option<&str>) -> Value {
  let mut envelope = json!({ "command": command });
  if observe_after.is_object() {
    envelope["observeAfter"] = observe_after.clone();
  }
  if !matches!(command["kind"].as_str(), Some("observe" | "readPage" | "info")) {
    if let Some(id) = document {
      envelope["expectedDocument"] = Value::String(id.to_owned());
    }
  }
  envelope
}

fn build_native_eval_script(envelope: &Value, install: bool) -> String {
  let payload = envelope.to_string();
  let bootstrap = if install { NATIVE_PAGE_JS } else { "return JSON.stringify([false]);" };
  format!(
    "(() => {{ if (typeof window.__agentmeNativePageExec !== 'function') {{ {bootstrap} }} return JSON.stringify(window.__agentmeNativePageExec({payload})); }})()"
  )
}

async fn run_page_driver_json(
  wv: &tauri::Webview,
  envelope: &Value,
  timeout_ms: u64,
) -> Result<Value, String> {
  let started = Instant::now();
  if timeout_ms == 0 {
    return Err("页面指令已超时".into());
  }
  let script = build_native_eval_script(envelope, false);
  let result = eval_webview_json(wv, &script, timeout_ms).await?;
  // Only the explicit pre-execution sentinel permits a second dispatch. A lost callback
  // may already have submitted a form and must never trigger a replay.
  if result != json!([false]) {
    return Ok(result);
  }
  let remaining = timeout_ms.saturating_sub(started.elapsed().as_millis() as u64);
  if remaining == 0 {
    return Err("页面驱动加载超时".into());
  }
  eval_webview_json(wv, &build_native_eval_script(envelope, true), remaining).await
}

fn confirmed_document(value: &Value, destination: Option<&str>) -> bool {
  value["ok"] == true
    && value["document"].as_str().is_some_and(|id| !id.trim().is_empty())
    && value["metadata"]["url"].as_str().is_some_and(|url| usable_document_url(url, destination))
}

async fn read_ready_document(
  wv: &tauri::Webview,
  destination: Option<&str>,
  observe_after: &Value,
  timeout_ms: u64,
  driver_loaded: bool,
) -> Option<Value> {
  let started = Instant::now();
  let envelope = page_driver_envelope(&json!({"kind": "info"}), observe_after, None);
  let mut initial = !driver_loaded;
  loop {
    let remaining = timeout_ms.saturating_sub(started.elapsed().as_millis() as u64);
    if remaining == 0 {
      return None;
    }
    let reply = if initial {
      initial = false;
      eval_webview_json(wv, &build_native_eval_script(&envelope, true), remaining.min(2500)).await
    } else {
      run_page_driver_json(wv, &envelope, remaining.min(1500)).await
    };
    if let Ok(v) = reply {
      if confirmed_document(&v, destination) {
        return Some(v);
      }
    }
    tokio::time::sleep(Duration::from_millis(remaining.min(100))).await;
  }
}

fn map_driver_failure_code(code: &str) -> &'static str {
  match code {
    "unsupported" => "unsupported",
    "staleRef" | "notFound" => "staleRef",
    "detached" => "detached",
    "navigationBlocked" | "invalidUrl" => "navigationBlocked",
    _ => "unavailable",
  }
}

fn extract_target_id_from_page_ref(page: &Value) -> Option<String> {
  if let Some(s) = page.as_str().map(str::trim).filter(|s| !s.is_empty()) {
    return Some(s.strip_prefix("life_").unwrap_or(s).to_string());
  }
  page
    .get("target")
    .and_then(|t| t.get("targetId"))
    .or_else(|| page.get("nativePage").and_then(|t| t.get("targetId")))
    .or_else(|| page.get("targetId"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
}

fn extract_target_id_from_scope(scope: &Value) -> Option<String> {
  scope
    .get("nativePage")
    .and_then(|t| t.get("targetId"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(ToString::to_string)
}

pub(crate) fn extract_response_status_tag(resp: &Value) -> String {
  if let Some(err_code) = resp
    .get("error")
    .and_then(|e| e.get("code"))
    .and_then(|v| v.as_str())
  {
    return format!("err:{err_code}");
  }
  let failure = resp
    .get("result")
    .and_then(|r| r.get("report"))
    .and_then(|r| {
      r.get("report")
        .and_then(|inner| inner.get("outcome"))
        .or_else(|| r.get("outcome"))
    })
    .and_then(|o| o.get("failure"))
    .and_then(|f| f.get("code"))
    .and_then(|v| v.as_str());
  if let Some(rej) = failure {
    format!("rejected:{rej}")
  } else {
    "ok".to_string()
  }
}

pub(crate) async fn handle_endpoint_request(
  state_arc: &Arc<Mutex<NativeEndpointState>>,
  raw_params_json: &str,
) -> Value {
  let trace_dir = {
    let st = state_arc.lock().await;
    st.trace_dir.clone()
  };
  let started = Instant::now();
  let req = match parse_client_invoke_request(raw_params_json) {
    Ok(v) => v,
    Err(msg) => {
      append_native_trace(trace_dir.as_deref(), &format!("recv parse_err err={msg}"));
      return json!({
        "error": {
          "code": "invalid_arguments",
          "message": msg,
          "ambiguous_mutation": false
        }
      });
    }
  };
  let request_id = req
    .get("request_id")
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .trim()
    .to_string();
  let method = req
    .get("method")
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .trim()
    .to_string();
  let params = req.get("params").cloned().unwrap_or(Value::Null);
  let cmd_tag = params
    .get("request")
    .unwrap_or(&params)
    .get("command")
    .and_then(|c| c.get("kind"))
    .and_then(|v| v.as_str())
    .map(|k| format!(" cmd={k}"))
    .unwrap_or_default();
  let ep = req.get("endpoint");
  let ep_proto = ep
    .and_then(|e| e.get("protocol_revision"))
    .and_then(|v| v.as_u64())
    .map(|v| v.to_string())
    .unwrap_or_else(|| "-".to_string());
  let ep_h_kind = ep
    .and_then(|e| e.get("harness"))
    .and_then(|h| h.get("kind"))
    .and_then(|v| v.as_str())
    .unwrap_or("-");
  let ep_h_ver = ep
    .and_then(|e| e.get("harness"))
    .and_then(|h| h.get("version"))
    .and_then(|v| v.as_u64())
    .map(|v| v.to_string())
    .unwrap_or_else(|| "-".to_string());
  let ep_node = ep
    .and_then(|e| e.get("node_id"))
    .and_then(|v| v.as_str())
    .unwrap_or("-");
  let ep_rt = ep
    .and_then(|e| e.get("runtime_incarnation"))
    .and_then(|v| v.as_str())
    .unwrap_or("-");
  let ep_gen = ep
    .and_then(|e| e.get("connection_generation"))
    .and_then(|v| v.as_u64())
    .map(|v| v.to_string())
    .unwrap_or_else(|| "-".to_string());
  append_native_trace(
    trace_dir.as_deref(),
    &format!(
      "recv {method}{cmd_tag} req={request_id} proto={ep_proto} harness={ep_h_kind}/{ep_h_ver} node={ep_node} rt={ep_rt} gen={ep_gen}"
    ),
  );

  let (resp, early_reason) =
    dispatch_endpoint_request(state_arc, &req, &request_id, &method, &params).await;
  let status_tag = extract_response_status_tag(&resp);
  let reason_tag = early_reason
    .map(|r| format!(" reason={r}"))
    .unwrap_or_default();
  let page_tag = if method == "page.prepare" {
    resp
      .get("result")
      .and_then(|r| r.get("page"))
      .and_then(|v| v.as_str())
      .map(|p| format!(" page={p}"))
      .unwrap_or_default()
  } else {
    String::new()
  };
  let ms = started.elapsed().as_millis();
  append_native_trace(
    trace_dir.as_deref(),
    &format!(
      "done {method}{cmd_tag}{page_tag} req={request_id} {status_tag}{reason_tag} ms={ms}"
    ),
  );
  resp
}

async fn dispatch_endpoint_request(
  state_arc: &Arc<Mutex<NativeEndpointState>>,
  req: &Value,
  request_id: &str,
  method: &str,
  params: &Value,
) -> (Value, Option<&'static str>) {
  if request_id.is_empty() {
    return (
      json!({
        "error": {
          "code": "invalid_arguments",
          "message": "Invalid browser request identity.",
          "ambiguous_mutation": false
        }
      }),
      Some("missing_request_id"),
    );
  }

  let Some(endpoint_obj) = req.get("endpoint").and_then(|v| v.as_object()) else {
    return (
      endpoint_error_payload(request_id, "invalid_arguments", false),
      Some("missing_endpoint"),
    );
  };
  let protocol_rev = endpoint_obj
    .get("protocol_revision")
    .and_then(|v| v.as_u64())
    .unwrap_or(0);
  if protocol_rev != 2 {
    return (
      endpoint_error_payload(request_id, "stale_connection", false),
      Some("bad_protocol_revision"),
    );
  }
  let harness_kind = endpoint_obj
    .get("harness")
    .and_then(|h| h.get("kind"))
    .and_then(|v| v.as_str())
    .unwrap_or("");
  let harness_ver = endpoint_obj
    .get("harness")
    .and_then(|h| h.get("version"))
    .and_then(|v| v.as_u64())
    .unwrap_or(0);
  if harness_kind != "core_sdk" || harness_ver != 2 {
    return (
      endpoint_error_payload(request_id, "unsupported_harness", false),
      Some("bad_harness"),
    );
  }

  {
    let st = state_arc.lock().await;
    let node_id = endpoint_obj
      .get("node_id")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    let runtime_inc = endpoint_obj
      .get("runtime_incarnation")
      .and_then(|v| v.as_str())
      .unwrap_or("");
    let conn_gen = endpoint_obj
      .get("connection_generation")
      .and_then(|v| v.as_u64())
      .unwrap_or(0);
    if (!node_id.is_empty() && node_id != st.node_id)
      || (!runtime_inc.is_empty() && runtime_inc != st.runtime_id)
      || (conn_gen != 0 && conn_gen != st.generation)
    {
      return (
        endpoint_error_payload(request_id, "stale_connection", false),
        Some("identity_mismatch"),
      );
    }
  }

  if !params.is_object() {
    return (
      endpoint_error_payload(request_id, "invalid_arguments", false),
      Some("params_not_object"),
    );
  }

  let resp = match method {
    "browser.task.inventory" => {
      let st = state_arc.lock().await;
      let expected_gen = params
        .get("expected_websocket_generation")
        .and_then(|v| v.as_u64())
        .unwrap_or(st.generation);
      if expected_gen != st.generation {
        return (
          endpoint_error_payload(request_id, "stale_connection", false),
          Some("inventory_stale_gen"),
        );
      }
      let bindings: Vec<Value> = st
        .tasks
        .values()
        .map(|t| {
          json!({
            "browser_instance_id": st.runtime_id,
            "websocket_generation": st.generation,
            "browser_task_id": t.browser_task_id,
            "binding_id": t.binding_id,
            "storage_mode": "shared",
            "navigation_consent_mode": "enforced",
            "state": if t.retired { "retired" } else { "active" },
            "control_epoch": t.control_epoch,
            "control_mode": t.control_mode,
            "site_access": [],
            "pending_navigations": [],
            "navigation_outcomes": []
          })
        })
        .collect();
      let targets: Vec<Value> = st
        .targets
        .values()
        .filter(|tgt| {
          st.tasks
            .get(&tgt.browser_task_id)
            .is_some_and(|t| !t.retired)
        })
        .map(|tgt| {
          json!({
            "target_id": tgt.target_id,
            "kind": "page",
            "classification": "task_owned",
            "browser_task_id": tgt.browser_task_id,
            "binding_id": tgt.binding_id,
            "storage_mode": "shared",
            "readiness": if tgt.ready { "ready" } else { "bootstrapping" }
          })
        })
        .collect();

      let mut payload = match host_inventory_and_caps() {
        Value::Object(m) => m,
        _ => serde_json::Map::new(),
      };
      payload.insert("browser_instance_id".into(), json!(st.runtime_id));
      payload.insert("websocket_generation".into(), json!(st.generation));
      payload.insert("capability_version".into(), json!(3));
      payload.insert("action_boundary_consent_supported".into(), json!(true));
      payload.insert("task_target_listing_supported".into(), json!(true));
      payload.insert("presentation_resize".into(), json!(false));
      payload.insert(
        "external_provider_credential_fill_supported".into(),
        json!(false),
      );
      payload.insert("input_focus".into(), json!(false));
      payload.insert("policy_revision".into(), json!(st.policy_revision));
      payload.insert("ephemeral_policy_revision".into(), json!(0));
      payload.insert(
        "blocked_policy_revision".into(),
        json!(st.blocked_policy_revision),
      );
      payload.insert(
        "header_policy_revision".into(),
        json!(st.header_policy_revision),
      );
      payload.insert("task_state_supported".into(), json!(true));
      payload.insert(
        "navigation_outcome_sequence".into(),
        json!(st.navigation_outcome_sequence),
      );
      payload.insert("bindings".into(), Value::Array(bindings));
      payload.insert("targets".into(), Value::Array(targets));
      endpoint_ok_payload(request_id, Value::Object(payload))
    }

    "browser.desktop_defaults.configure" | "browser.input_parity.configure" => {
      let Some(enabled) = params.get("enabled").and_then(|v| v.as_bool()) else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let mut st = state_arc.lock().await;
      st.desktop_defaults_enabled = enabled;
      endpoint_ok_payload(request_id, json!({ "enabled": enabled }))
    }

    "browser.task.register" => {
      let Some(browser_task_id) = params
        .get("browser_task_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let storage_mode = params
        .get("storage_mode")
        .and_then(|v| v.as_str())
        .unwrap_or("shared");
      let consent_mode = params
        .get("navigation_consent_mode")
        .and_then(|v| v.as_str())
        .unwrap_or("enforced");
      if storage_mode != "shared" || consent_mode != "enforced" {
        return (endpoint_error_payload(request_id, "unsupported_task_mode", false), None);
      }

      let (resp, app, mgr, account_name) = {
        let mut st = state_arc.lock().await;
        if let Some(existing) = st.tasks.get(browser_task_id).cloned() {
          if existing.retired {
            return (endpoint_error_payload(request_id, "stale_task", false), None);
          }
          let id_obj = st.identity();
          (
            json!({
              "browser_instance_id": id_obj["browser_instance_id"],
              "websocket_generation": id_obj["websocket_generation"],
              "browser_task_id": existing.browser_task_id,
              "binding_id": existing.binding_id,
              "storage_mode": "shared",
              "navigation_consent_mode": "enforced",
            }),
            st.app.clone(),
            Arc::clone(&st.session_mgr),
            st.display_name.clone(),
          )
        } else {
          let active_count = st.tasks.values().filter(|t| !t.retired).count();
          if active_count >= 10 {
            return (endpoint_error_payload(request_id, "capacity", false), None);
          }
          let binding_id = Uuid::new_v4().hyphenated().to_string();
          st.tasks.insert(
            browser_task_id.to_string(),
            NativeTaskBinding {
              browser_task_id: browser_task_id.to_string(),
              binding_id: binding_id.clone(),
              control_mode: "agent".to_string(),
              control_epoch: 1,
              state: "working".to_string(),
              retired: false,
              cleanup_complete: false,
            },
          );
          let id_obj = st.identity();
          (
            json!({
              "browser_instance_id": id_obj["browser_instance_id"],
              "websocket_generation": id_obj["websocket_generation"],
              "browser_task_id": browser_task_id,
              "binding_id": binding_id,
              "storage_mode": "shared",
              "navigation_consent_mode": "enforced",
            }),
            st.app.clone(),
            Arc::clone(&st.session_mgr),
            st.display_name.clone(),
          )
        }
      };
      mgr
        .record_native_muse_activity(&app, format!("{account_name}: 已登记原生浏览器任务"))
        .await;
      endpoint_ok_payload(request_id, resp)
    }

    "browser.task.create_target" => {
      let Some(binding_id) = params
        .get("binding_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let raw_url = params
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("about:blank");
      let initial_url = if raw_url == "about:blank" {
        "about:blank".to_string()
      } else if let Ok(norm) = normalize_browser_url(raw_url) {
        norm
      } else {
        return (endpoint_error_payload(request_id, "invalid_target_url", false), None);
      };

      let (app, mgr, caller_key, browser_task_id, runtime_id, generation) = {
        let st = state_arc.lock().await;
        let Some(task) = st.find_active_task_by_binding(binding_id) else {
          return (endpoint_error_payload(request_id, "stale_task", false), None);
        };
        if initial_url != "about:blank" && is_url_blocked_by_rules(&initial_url, &st.blocked_rules) {
          return (endpoint_error_payload(request_id, "navigation_blocked", false), None);
        }
        if st.at_target_capacity(binding_id) {
          return (endpoint_error_payload(request_id, "target_capacity", false), None);
        }
        (
          st.app.clone(),
          Arc::clone(&st.session_mgr),
          st.caller_key.clone(),
          task.browser_task_id.clone(),
          st.runtime_id.clone(),
          st.generation,
        )
      };

      let (view, tab_id, tab_label) = match mgr
        .create_background_builtin_browser_tab_for_muse(&app, &caller_key, Some("about:blank".to_string()))
        .await
      {
        Ok(res) => res,
        Err(_) => return (endpoint_error_payload(request_id, "target_unavailable", false), None),
      };
      // A caller may poll inventory before calling page.prepare. Only a real driver
      // reply makes a new blank target ready for its first command.
      let initial_doc = if initial_url == "about:blank" {
        read_ready_document(&view, Some(&initial_url), &Value::Null, 500, false).await
      } else {
        None
      };
      let mut st = state_arc.lock().await;
      if st.find_active_task_by_binding(binding_id).is_none() || app.get_webview(&tab_label).is_none() {
        drop(st);
        let _ = mgr.close_builtin_browser_tab_internal(&app, &tab_id).await;
        return (endpoint_error_payload(request_id, "stale_task", false), None);
      }
      if st.at_target_capacity(binding_id) {
        drop(st);
        let _ = mgr.close_builtin_browser_tab_internal(&app, &tab_id).await;
        return (endpoint_error_payload(request_id, "target_capacity", false), None);
      }
      if initial_url != "about:blank" && is_url_blocked_by_rules(&initial_url, &st.blocked_rules) {
        drop(st);
        let _ = mgr.close_builtin_browser_tab_internal(&app, &tab_id).await;
        return (endpoint_error_payload(request_id, "navigation_blocked", false), None);
      }
      let target_num = st.next_target_num;
      st.next_target_num += 1;
      let target_id = format!("tab:{target_num}");
      let page_ref = format!("page_{}", Uuid::new_v4().simple());
      let mut target = NativeTarget {
        target_id: target_id.clone(),
        page_ref,
        tab_id: tab_id.clone(),
        tab_label: tab_label.clone(),
        browser_task_id: browser_task_id.clone(),
        binding_id: binding_id.to_string(),
        doc_id: None,
        url: initial_url.clone(),
        title: "新标签页".to_string(),
        ready: false,
      };
      if let Some(doc) = initial_doc.filter(|doc| doc["metadata"]["url"] == "about:blank") {
        target.accept_document(doc["document"].as_str().unwrap_or_default(), &doc["metadata"]);
      }
      st.targets.insert(target_id.clone(), target);
      set_tab_blocked_rules(&tab_id, st.blocked_rules.clone());
      register_native_tab_owner(
        &tab_id,
        NativeTabOwner {
          endpoint: Arc::downgrade(state_arc),
          binding_id: binding_id.to_string(),
          browser_task_id,
          caller_key,
        },
      );
      drop(st);
      if initial_url != "about:blank" {
        if let Ok(parsed) = initial_url.parse() {
          let _ = view.navigate(parsed);
        }
        mgr.update_builtin_browser_tab_meta(&app, &tab_id, &tab_label, &initial_url, "");
      }
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": runtime_id,
          "websocket_generation": generation,
          "binding_id": binding_id,
          "target_id": target_id,
        }),
      )
    }

    "browser.task.list_targets" | "browser.task.targets" => {
      let Some(binding_id) = params
        .get("binding_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let (runtime_id, generation, task_id, target_list, app) = {
        let st = state_arc.lock().await;
        let Some(task) = st.find_active_task_by_binding(binding_id) else {
          return (endpoint_error_payload(request_id, "stale_task", false), None);
        };
        (
          st.runtime_id.clone(),
          st.generation,
          task.browser_task_id.clone(),
          st.targets_for_binding(binding_id),
          st.app.clone(),
        )
      };
      let targets_json: Vec<Value> = target_list
        .into_iter()
        .map(|t| {
          let live_url = app
            .get_webview(&t.tab_label)
            .and_then(|w| w.url().ok())
            .map(|u| u.to_string())
            .unwrap_or(t.url);
          json!({
            "target_id": t.target_id,
            "url": live_url,
            "title": t.title,
          })
        })
        .collect();
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": runtime_id,
          "websocket_generation": generation,
          "browser_task_id": task_id,
          "binding_id": binding_id,
          "targets": targets_json,
        }),
      )
    }

    "browser.task.retire" => {
      let Some(binding_id) = params
        .get("binding_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
      else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let (runtime_id, generation, task_id, tab_ids, app, mgr) = {
        let mut st = state_arc.lock().await;
        let Some(task) = st.tasks.values_mut().find(|t| t.binding_id == binding_id) else {
          return (endpoint_error_payload(request_id, "stale_task", false), None);
        };
        task.retired = true;
        task.cleanup_complete = true;
        let task_id = task.browser_task_id.clone();
        let mut target_keys = Vec::new();
        let mut tab_ids = Vec::new();
        for (k, tgt) in &st.targets {
          if tgt.binding_id == binding_id {
            target_keys.push(k.clone());
            tab_ids.push(tgt.tab_id.clone());
          }
        }
        for tid in &target_keys {
          st.targets.remove(tid);
        }
        st.task_exec_locks.remove(binding_id);
        st.clear_ambiguous_ops_for_binding(binding_id);
        (
          st.runtime_id.clone(),
          st.generation,
          task_id,
          tab_ids,
          st.app.clone(),
          Arc::clone(&st.session_mgr),
        )
      };
      for tid in tab_ids {
        clear_tab_blocked_rules(&tid);
        unregister_native_tab_owner(&tid);
        let _ = mgr.close_builtin_browser_tab_internal(&app, &tid).await;
      }
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": runtime_id,
          "websocket_generation": generation,
          "browser_task_id": task_id,
          "binding_id": binding_id,
          "state": "retired",
          "cleanup_complete": true,
        }),
      )
    }

    "browser.task.control" => {
      let Some(binding_id) = params.get("binding_id").and_then(|v| v.as_str()) else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let mode = params
        .get("control_mode")
        .and_then(|v| v.as_str())
        .unwrap_or("agent");
      let op_id = params
        .get("operation_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
      let op_seq = params
        .get("operation_sequence")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
      let mut st = state_arc.lock().await;
      let runtime_id = st.runtime_id.clone();
      let generation = st.generation;
      let Some(task) = st.find_active_task_by_binding_mut(binding_id) else {
        return (endpoint_error_payload(request_id, "stale_task", false), None);
      };
      let expected_epoch = params
        .get("expected_control_epoch")
        .and_then(|v| v.as_i64())
        .unwrap_or(task.control_epoch);
      if expected_epoch != task.control_epoch {
        return (endpoint_error_payload(request_id, "stale_control", false), None);
      }
      if mode != "agent" && mode != "human" {
        return (endpoint_error_payload(request_id, "invalid_control", false), None);
      }
      task.control_mode = mode.to_string();
      task.control_epoch += 1;
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": runtime_id,
          "websocket_generation": generation,
          "browser_task_id": task.browser_task_id,
          "binding_id": task.binding_id,
          "control_mode": task.control_mode,
          "control_epoch": task.control_epoch,
          "operation_id": op_id,
          "operation_sequence": op_seq,
          "operation_generation": generation,
          "site_access": [],
          "settled_pending_ids": [],
        }),
      )
    }

    "browser.task.state" => {
      let Some(binding_id) = params.get("binding_id").and_then(|v| v.as_str()) else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let state_str = params
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("working");
      if !matches!(state_str, "working" | "completed" | "failed") {
        return (endpoint_error_payload(request_id, "invalid_task_state", false), None);
      }
      let op_id = params
        .get("operation_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
      let op_seq = params
        .get("operation_sequence")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
      let mut st = state_arc.lock().await;
      let runtime_id = st.runtime_id.clone();
      let generation = st.generation;
      let Some(task) = st.find_active_task_by_binding_mut(binding_id) else {
        return (endpoint_error_payload(request_id, "stale_task", false), None);
      };
      task.state = state_str.to_string();
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": runtime_id,
          "websocket_generation": generation,
          "browser_task_id": task.browser_task_id,
          "binding_id": task.binding_id,
          "state": task.state,
          "operation_id": op_id,
          "operation_sequence": op_seq,
          "operation_generation": generation,
        }),
      )
    }

    "browser.task.policy" | "browser.task.blocked_policy" | "browser.task.header_policy" => {
      let req_rev = params.get("revision").and_then(|v| v.as_i64());
      let mut st = state_arc.lock().await;
      let rev = match method {
        "browser.task.policy" => {
          if let Some(rules) = parse_policy_blocked_rules_only(params) {
            st.blocked_rules = rules;
            let cur_rules = st.blocked_rules.clone();
            for tgt in st.targets.values() {
              set_tab_blocked_rules(&tgt.tab_id, cur_rules.clone());
            }
          }
          st.policy_revision = req_rev.unwrap_or(st.policy_revision + 1);
          st.policy_revision
        }
        "browser.task.blocked_policy" => {
          if let Some(rules) = parse_blocked_policy_rules(params) {
            st.blocked_rules = rules;
            let cur_rules = st.blocked_rules.clone();
            for tgt in st.targets.values() {
              set_tab_blocked_rules(&tgt.tab_id, cur_rules.clone());
            }
          }
          st.blocked_policy_revision = req_rev.unwrap_or(st.blocked_policy_revision + 1);
          st.blocked_policy_revision
        }
        _ => {
          st.header_policy_revision = req_rev.unwrap_or(st.header_policy_revision + 1);
          st.header_policy_revision
        }
      };
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": st.runtime_id,
          "websocket_generation": st.generation,
          "revision": rev,
        }),
      )
    }

    "browser.task.site_access" => {
      let Some(binding_id) = params.get("binding_id").and_then(|v| v.as_str()) else {
        return (endpoint_error_payload(request_id, "invalid_arguments", false), None);
      };
      let st = state_arc.lock().await;
      let Some(task) = st.find_active_task_by_binding(binding_id) else {
        return (endpoint_error_payload(request_id, "stale_task", false), None);
      };
      let pending_ids = params
        .get("pending_ids")
        .cloned()
        .filter(|v| v.is_array())
        .unwrap_or_else(|| json!([]));
      endpoint_ok_payload(
        request_id,
        json!({
          "browser_instance_id": st.runtime_id,
          "websocket_generation": st.generation,
          "control_epoch": task.control_epoch,
          "settled_pending_ids": pending_ids,
          "site_access": [],
        }),
      )
    }

    "page.prepare" => handle_page_prepare(state_arc, request_id, params).await,
    "page.observe" | "page.perform" => {
      handle_page_command(state_arc, request_id, method, params).await
    }
    "page.close" => handle_page_close(state_arc, request_id, params).await,

    _ => endpoint_error_payload(request_id, "unsupported_operation", false),
  };
  (resp, None)
}

// A queued action must not start after the caller has timed out.
async fn page_execution_guard(
  lock: &Mutex<()>,
  remaining_ms: u64,
) -> Option<tokio::sync::MutexGuard<'_, ()>> {
  if remaining_ms == 0 {
    return None;
  }
  tokio::time::timeout(Duration::from_millis(remaining_ms), lock.lock()).await.ok()
}

async fn handle_page_prepare(
  state_arc: &Arc<Mutex<NativeEndpointState>>,
  request_id: &str,
  params: &Value,
) -> Value {
  let req_params = unwrap_request_envelope(params);
  let op_id = req_params
    .get("operationId")
    .and_then(|v| v.as_str())
    .unwrap_or(request_id)
    .to_string();
  let Some(scope) = req_params.get("scope") else {
    return endpoint_error_payload(request_id, "invalid_arguments", false);
  };
  let task_ref = scope.get("task").cloned().unwrap_or(Value::Null);
  let Some(binding_id) = task_ref.get("bindingId").and_then(|v| v.as_str()) else {
    return endpoint_error_payload(request_id, "stale_task", false);
  };
  let Some(target_id) = extract_target_id_from_scope(scope) else {
    return endpoint_error_payload(request_id, "stale_page", false);
  };

  let queued_at = Instant::now();
  let exec_lock = {
    let mut st = state_arc.lock().await;
    if st.find_active_task_by_binding(binding_id).is_none() {
      return endpoint_error_payload(request_id, "stale_task", false);
    }
    Arc::clone(st.task_exec_locks.entry(binding_id.to_owned()).or_default())
  };
  let budget = req_params["budget"]["remainingMs"].as_u64().unwrap_or(6000).min(6000);
  let remaining = || budget.saturating_sub(queued_at.elapsed().as_millis() as u64);
  let Some(_guard) = page_execution_guard(&exec_lock, remaining()).await else {
    return endpoint_error_payload(request_id, "page_unavailable", false);
  };
  let (app, mgr, target, runtime_id, generation, task, blocked_rules, trace_dir) = {
    let st = state_arc.lock().await;
    let Some(task) = st.find_active_task_by_binding(binding_id).cloned() else {
      return endpoint_error_payload(request_id, "stale_task", false);
    };
    let Some(tgt) = st.targets.get(&target_id).cloned() else {
      return endpoint_error_payload(request_id, "page_unavailable", false);
    };
    if tgt.binding_id != binding_id {
      return endpoint_error_payload(request_id, "stale_page", false);
    }
    (
      st.app.clone(),
      Arc::clone(&st.session_mgr),
      tgt,
      st.runtime_id.clone(),
      st.generation,
      task,
      st.blocked_rules.clone(),
      st.trace_dir.clone(),
    )
  };

  let Some(wv) = app.get_webview(&target.tab_label) else {
    return endpoint_error_payload(request_id, "page_unavailable", false);
  };
  let live_url = wv.url().ok().map(|u| u.to_string()).unwrap_or_else(|| target.url.clone());
  if is_url_blocked_by_rules(&live_url, &blocked_rules) {
    if let Ok(blank) = "about:blank".parse::<url::Url>() {
      let _ = wv.navigate(blank);
    }
    return endpoint_error_payload(request_id, "navigation_blocked", false);
  }

  let started = Instant::now();
  if remaining() == 0 {
    return endpoint_error_payload(request_id, "page_unavailable", false);
  }
  let result = read_ready_document(&wv, Some(&target.url), &Value::Null, remaining(), target.ready).await;
  let exec_ms = started.elapsed().as_millis() as u64;
  let Some(mut v) = result else {
    {
      let mut st = state_arc.lock().await;
      if let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) {
        t.invalidate_document();
      }
    }
    append_native_trace(
      trace_dir.as_deref(),
      &format!("prepare_not_ready target={} ms={exec_ms}", target.target_id),
    );
    return wrap_rejected_report(
      state_arc, request_id, &op_id, &target.page_ref, &task_ref, "unavailable",
    ).await;
  };
  let doc_id = v["document"].as_str().unwrap_or_default().to_owned();
  let metadata = v["metadata"].take();
  let owned_targets = {
    let mut st = state_arc.lock().await;
    let prep_url = metadata["url"].as_str().unwrap_or_default();
    if is_url_blocked_by_rules(prep_url, &st.blocked_rules)
      || is_tab_url_blocked(&target.tab_id, prep_url)
    {
      if let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) {
        t.invalidate_document();
        t.url = "about:blank".to_owned();
        t.title.clear();
      }
      drop(st);
      if let Ok(blank) = "about:blank".parse() {
        let _ = wv.navigate(blank);
      }
      mgr.update_builtin_browser_tab_meta(&app, &target.tab_id, &target.tab_label, "about:blank", "");
      return endpoint_error_payload(request_id, "navigation_blocked", false);
    }
    let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) else {
      return endpoint_error_payload(request_id, "stale_page", false);
    };
    t.accept_document(&doc_id, &metadata);
    st.targets_for_binding(binding_id)
  };

  let page_lifecycle_ref = target.page_ref.clone();
  let receipt = json!({
    "kind": "info",
    "document": doc_id,
    "metadata": metadata,
  });
  let report = build_report_envelope(ReportEnvelopeArgs {
    operation_id: &op_id,
    page: &page_lifecycle_ref,
    task_ref: &task_ref,
    outcome: json!({ "kind": "finished" }),
    effect: "notStarted",
    receipt: Some(receipt),
    observation: None,
    document: Some(&doc_id),
    page_metadata: Some(metadata),
    execution_ms: exec_ms,
  });
  let owner = build_owner_snapshot(
    &runtime_id,
    generation,
    &task,
    &owned_targets,
    None,
  );
  endpoint_ok_payload(
    request_id,
    json!({
      "apiVersion": 2,
      "report": report,
      "owner": owner,
      "page": page_lifecycle_ref,
    }),
  )
}

async fn handle_page_command(
  state_arc: &Arc<Mutex<NativeEndpointState>>,
  request_id: &str,
  method: &str,
  params: &Value,
) -> Value {
  let req_params = unwrap_request_envelope(params);
  let op_id = req_params
    .get("operationId")
    .and_then(|v| v.as_str())
    .unwrap_or(request_id)
    .to_string();
  let Some(command) = req_params.get("command") else {
    return endpoint_error_payload(request_id, "invalid_page_command", false);
  };
  let cmd_kind = command.get("kind").and_then(|v| v.as_str()).unwrap_or("");
  if method == "page.observe"
    && !matches!(cmd_kind, "observe" | "capture" | "captureScreenshot" | "screenshot")
  {
    return endpoint_error_payload(request_id, "invalid_page_command", false);
  }
  let task_ref = req_params.get("task").cloned().unwrap_or(Value::Null);
  let page_ref_in = req_params.get("page").cloned().unwrap_or(Value::Null);
  let observe_after = req_params.get("observeAfter").cloned().unwrap_or(Value::Null);
  let Some(binding_id) = task_ref.get("bindingId").and_then(|v| v.as_str()) else {
    return endpoint_error_payload(request_id, "stale_task", false);
  };
  let enforces_agent_control = method == "page.perform" || is_mutating_page_command(cmd_kind);
  let expected_control_rev = req_params
    .get("expectedControlRevision")
    .or_else(|| req_params.get("controlRevision"))
    .or_else(|| req_params.get("expected_control_epoch"))
    .or_else(|| task_ref.get("controlRevision"))
    .and_then(|v| v.as_i64());

  let queued_at = Instant::now();
  let exec_lock = {
    let mut st = state_arc.lock().await;
    if st.is_ambiguous_op(binding_id, &op_id) {
      return endpoint_error_payload(request_id, "ambiguous_mutation", true);
    }
    let cache_key = format!("{binding_id}:{op_id}");
    if let Some(cached) = st.op_cache.get(&cache_key) {
      return endpoint_ok_payload(request_id, cached.clone());
    }
    Arc::clone(
      st.task_exec_locks
        .entry(binding_id.to_string())
        .or_insert_with(|| Arc::new(Mutex::new(()))),
    )
  };
  let budget_ms = req_params["budget"]["remainingMs"].as_u64()
    .unwrap_or(MAX_PAGE_COMMAND_MS).min(MAX_PAGE_COMMAND_MS);
  let remaining = || budget_ms.saturating_sub(queued_at.elapsed().as_millis() as u64);
  let Some(_binding_guard) = page_execution_guard(&exec_lock, remaining()).await else {
    return endpoint_error_payload(request_id, "page_unavailable", false);
  };

  let (app, mgr, target, task, runtime_id, generation, caller, account_uuid, blocked_rules, trace_dir) = {
    let st = state_arc.lock().await;
    if st.is_ambiguous_op(binding_id, &op_id) {
      return endpoint_error_payload(request_id, "ambiguous_mutation", true);
    }
    let cache_key = format!("{binding_id}:{op_id}");
    if let Some(cached) = st.op_cache.get(&cache_key) {
      return endpoint_ok_payload(request_id, cached.clone());
    }
    let Some(task) = st.find_active_task_by_binding(binding_id).cloned() else {
      return endpoint_error_payload(request_id, "stale_task", false);
    };
    let req_tid = st.resolve_target_id(&page_ref_in);
    let tgt = match req_tid.as_deref() {
      Some(id) => {
        let Some(t) = st.targets.get(id).cloned() else {
          return endpoint_error_payload(request_id, "page_unavailable", false);
        };
        if t.binding_id != binding_id {
          return endpoint_error_payload(request_id, "stale_page", false);
        }
        t
      }
      None => {
        let mut targets = st.targets.values().filter(|t| t.binding_id == binding_id);
        let Some(t) = targets.next() else {
          return endpoint_error_payload(request_id, "page_unavailable", false);
        };
        if !page_ref_in.is_null() || targets.next().is_some() {
          return endpoint_error_payload(request_id, "stale_page", false);
        }
        t.clone()
      }
    };
    if (!tgt.ready && cmd_kind != "navigate")
      || req_params.get("expectedDocument").or_else(|| req_params.get("document"))
        .and_then(Value::as_str).is_some_and(|id| Some(id) != tgt.doc_id.as_deref())
    {
      return endpoint_error_payload(request_id, "stale_page", false);
    }
    if enforces_agent_control
      && (task.control_mode != "agent"
        || expected_control_rev.is_some_and(|rev| rev != task.control_epoch))
    {
      let lifecycle_ref = page_ref_in
        .as_str()
        .map(ToString::to_string)
        .unwrap_or_else(|| tgt.page_ref.clone());
      drop(st);
      return wrap_rejected_report(
        state_arc,
        request_id,
        &op_id,
        &lifecycle_ref,
        &task_ref,
        "unauthorized",
      )
      .await;
    }
    (
      st.app.clone(),
      Arc::clone(&st.session_mgr),
      tgt,
      task,
      st.runtime_id.clone(),
      st.generation,
      st.caller_key.clone(),
      st._account_uuid.clone(),
      st.blocked_rules.clone(),
      st.trace_dir.clone(),
    )
  };

  let Some(wv) = app.get_webview(&target.tab_label) else {
    return endpoint_error_payload(request_id, "page_unavailable", false);
  };

  let started = Instant::now();
  let page_lifecycle_ref = page_ref_in
    .as_str()
    .map(ToString::to_string)
    .unwrap_or_else(|| target.page_ref.clone());

  if !matches!(cmd_kind, "navigate" | "history") {
    let cur_live_url = wv
      .url()
      .ok()
      .map(|u| u.to_string())
      .unwrap_or_else(|| target.url.clone());
    if is_url_blocked_by_rules(&cur_live_url, &blocked_rules) {
      if let Ok(blank) = "about:blank".parse::<url::Url>() {
        let _ = wv.navigate(blank);
      }
      mgr.update_builtin_browser_tab_meta(&app, &target.tab_id, &target.tab_label, "about:blank", "");
      {
        let mut st = state_arc.lock().await;
        if let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) {
          t.invalidate_document();
          t.url = "about:blank".to_string();
        }
      }
      return wrap_rejected_report(
        state_arc,
        request_id,
        &op_id,
        &page_lifecycle_ref,
        &task_ref,
        "navigationBlocked",
      )
      .await;
    }
  }

  if remaining() == 0 {
    return wrap_rejected_report(
      state_arc, request_id, &op_id, &page_lifecycle_ref, &task_ref, "unavailable",
    ).await;
  }
  // Human Takeover & Resume gate: block mutating commands while user has taken over,
  // and enforce a fresh visual snapshot before the first mutation after resume.
  if is_mutating_page_command(cmd_kind) {
    if SessionManager::is_muse_browser_takeover_paused(&account_uuid) {
      SessionManager::record_muse_browser_step(
        &account_uuid,
        &format!("已暂停自动操作（用户接管中）：{}", activity_kind(cmd_kind)),
      );
      return wrap_rejected_report(
        state_arc,
        request_id,
        &op_id,
        &page_lifecycle_ref,
        &task_ref,
        "user_takeover_paused",
      )
      .await;
    }
    if SessionManager::muse_browser_needs_fresh_observe(&account_uuid) {
      match capture_builtin_browser_snapshot(&wv).await {
        Ok(fresh_snap) => {
          SessionManager::mark_muse_browser_fresh_observe_done(&account_uuid);
          let shot_hint = if fresh_snap.screenshot_base64.is_some() {
            "含截图"
          } else {
            "仅DOM"
          };
          SessionManager::record_muse_browser_step(
            &account_uuid,
            &format!("交还恢复：已完成最新页面核验（{shot_hint}）"),
          );
        }
        Err(_) => {
          SessionManager::record_muse_browser_step(
            &account_uuid,
            "交还恢复核验失败，已阻止过时操作",
          );
          return wrap_rejected_report(
            state_arc,
            request_id,
            &op_id,
            &page_lifecycle_ref,
            &task_ref,
            "unavailable",
          )
          .await;
        }
      }
    }
  }
  let activity = mgr.begin_muse_tab_action(
    &app, &caller, &target.tab_id, &target.tab_label, activity_kind(cmd_kind),
  ).await;
  let exec_result: PageExecResult = match cmd_kind {
    "navigate" | "history" | "reload" => async {
      let unavailable = |message: &str, ambiguous| PageExecErr {
        code: "unavailable",
        detail: message.to_owned(),
        ambiguous,
      };
      let blocked = || PageExecErr {
        code: "navigationBlocked",
        detail: "导航地址无效或已被阻止".into(),
        ambiguous: false,
      };
      let destination = if cmd_kind == "navigate" {
        let raw_url = command.get("url")
          .or_else(|| command.get("destination"))
          .or_else(|| command.get("target").and_then(|t| t.get("url")))
          .and_then(Value::as_str)
          .unwrap_or("").trim();
        let norm = normalize_browser_url(raw_url).map_err(|_| blocked())?;
        if is_url_blocked_by_rules(&norm, &blocked_rules) {
          return Err(blocked());
        }
        Some(norm.parse::<url::Url>().map_err(|_| blocked())?)
      } else {
        None
      };
      let nonce = Uuid::new_v4().simple().to_string();
      let mark = format!(
        "(() => {{ window.__agentmeNavNonce = '{nonce}'; return JSON.stringify({{nonce:window.__agentmeNavNonce,href:location.href,length:history.length}}); }})()"
      );
      let previous = eval_webview_json(&wv, &mark, remaining().min(1000)).await
        .map_err(|_| unavailable("原页面尚未就绪，未发起导航", false))?;
      if previous["nonce"].as_str() != Some(&nonce) {
        return Err(unavailable("无法确认当前页面，未发起导航", false));
      }
      let before = previous["href"].as_str().filter(|url| !url.is_empty())
        .ok_or_else(|| unavailable("无法读取当前地址，未发起导航", false))?;
      let delta = command["delta"].as_i64().unwrap_or_else(|| {
        if command["direction"] == "forward" { 1 } else { -1 }
      });
      if cmd_kind == "history" && (i32::try_from(delta).is_err()
        || previous["length"].as_u64().is_some_and(|n| delta.unsigned_abs() >= n))
      {
        return Err(unavailable("没有可跳转的历史记录", false));
      }
      if remaining() == 0 {
        return Err(unavailable("导航时间不足，未发起导航", false));
      }
      {
        let mut st = state_arc.lock().await;
        let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) else {
          return Err(unavailable("原标签页已关闭或重建", false));
        };
        if remaining() == 0 {
          return Err(unavailable("导航时间不足，未发起导航", false));
        }
        t.invalidate_document();
        if let Some(url) = &destination {
          t.url = url.to_string();
        }
      }
      let expected = destination.as_ref().map(url::Url::as_str);
      let reload = cmd_kind == "reload" || (cmd_kind == "history" && delta == 0);
      if let Some(url) = destination.as_ref() {
        wv.navigate(url.clone()).map_err(|_| unavailable("浏览器未接受导航请求", false))?;
      } else {
        let nav_js = if reload {
          "(() => { location.reload(); return JSON.stringify(true); })()".to_owned()
        } else {
          format!("(() => {{ history.go({delta}); return JSON.stringify(true); }})()")
        };
        if !matches!(eval_webview_json(&wv, &nav_js, remaining().min(1500)).await, Ok(Value::Bool(true))) {
          return Err(unavailable("未收到历史跳转或刷新回执，请先重新读取页面", true));
        }
      }
      let committed = wait_for_navigation_commit_and_ready(
        &wv, &nonce, before, expected, reload, remaining().min(12000),
      ).await;
      append_native_trace(
        trace_dir.as_deref(),
        &format!("nav_commit kind={cmd_kind} confirmed={} ms={}", committed.is_some(), started.elapsed().as_millis()),
      );
      let after = committed.ok_or_else(|| unavailable("未确认页面跳转，请先重新读取页面", true))?;
      if is_url_blocked_by_rules(&after, &blocked_rules) || is_tab_url_blocked(&target.tab_id, &after) {
        if let Ok(blank) = "about:blank".parse() {
          let _ = wv.navigate(blank);
        }
        mgr.update_builtin_browser_tab_meta(&app, &target.tab_id, &target.tab_label, "about:blank", "");
        return Err(blocked());
      }
      let mut result = read_ready_document(&wv, Some(&after), &observe_after, remaining().min(4000), false)
        .await.ok_or_else(|| unavailable("已发起跳转，未能读取新页面", true))?;
      let doc_id = result["document"].as_str().unwrap_or_default().to_owned();
      let metadata = result["metadata"].take();
      let final_url = metadata["url"].as_str().unwrap_or_default();
      if is_url_blocked_by_rules(final_url, &blocked_rules) || is_tab_url_blocked(&target.tab_id, final_url) {
        if let Ok(blank) = "about:blank".parse() {
          let _ = wv.navigate(blank);
        }
        mgr.update_builtin_browser_tab_meta(&app, &target.tab_id, &target.tab_label, "about:blank", "");
        return Err(blocked());
      }
      Ok(PageExecOk {
        receipt: json!({
          "kind": "navigation",
          "transition": {
            "kind": "navigation",
            "waitedMs": started.elapsed().as_millis() as u64,
            "before": before,
            "after": final_url,
            "documentChanged": target.doc_id.as_deref() != Some(doc_id.as_str()),
            "readiness": "ready"
          }
        }),
        observation: result.get_mut("observation").filter(|v| v.is_object()).map(Value::take),
        doc_id,
        metadata,
      })
    }.await,

    "wait" => {
      let delay = command["condition"]["kind"].as_str().unwrap_or("delay") == "delay";
      if delay {
        let ms = command["condition"]["durationMs"].as_u64()
          .or_else(|| command["durationMs"].as_u64()).unwrap_or(500)
          .min(remaining().saturating_sub(500));
        tokio::time::sleep(Duration::from_millis(ms)).await;
      }
      let max_wait = command["timeoutMs"].as_u64().unwrap_or(4000).min(remaining());
      let deadline = Instant::now() + Duration::from_millis(max_wait);
      let env = if delay { json!({"command": {"kind":"info"}}) } else { json!({"command":command}) };
      loop {
        let response = run_page_driver_json(&wv, &env, remaining().min(2000)).await;
        let timed_out = Instant::now() >= deadline || remaining() == 0;
        if let Ok(mut v) = response {
          if confirmed_document(&v, None) {
            let matched = delay || v["matched"] == true;
            if matched || timed_out {
              let doc_id = v["document"].as_str().unwrap_or_default().to_owned();
              break Ok(PageExecOk {
                receipt: json!({ "kind":"wait", "matched":matched, "document":doc_id }),
                observation: None,
                doc_id,
                metadata: v["metadata"].take(),
              });
            }
          }
        }
        if timed_out {
          break Err(PageExecErr { code: "unavailable", detail: PAGE_READY_TIMEOUT.into(), ambiguous: false });
        }
        tokio::time::sleep(Duration::from_millis(remaining().min(160))).await;
      }
    }

    "capture" | "captureScreenshot" | "screenshot" => {
      let (doc_opt, shot_opt) = tokio::join!(
        read_ready_document(&wv, None, &observe_after, remaining().min(2500), target.ready),
        capture_webview_screenshot_base64(&wv)
      );
      match (doc_opt, shot_opt) {
        (Some(mut doc), Some((b64, mime))) => {
          let doc_id = doc["document"].as_str().unwrap_or_default().to_owned();
          let metadata = doc["metadata"].take();
          let bytes_approx = (b64.len() / 4) * 3;
          Ok(PageExecOk {
            receipt: json!({
              "kind": "capture",
              "mimeType": mime,
              "data": b64,
              "encoding": "base64",
              "bytesApprox": bytes_approx,
              "document": doc_id,
              "metadata": metadata,
            }),
            observation: doc
              .get_mut("observation")
              .filter(|o| o.is_object())
              .map(Value::take),
            doc_id,
            metadata,
          })
        }
        (_, None) => Err(PageExecErr {
          code: "unavailable",
          detail: "当前视图暂无法截取屏幕截图".into(),
          ambiguous: false,
        }),
        (None, Some(_)) => Err(PageExecErr {
          code: "unavailable",
          detail: PAGE_READY_TIMEOUT.into(),
          ambiguous: false,
        }),
      }
    }

    _ => {
      #[cfg(windows)]
      let cdp_outcome: Option<PageExecResult> = if let Some(plan) = extract_native_cdp_input_plan(command) {
        let dispatched = match plan {
          NativeCdpInputPlan::ClickAt { x, y } => cdp_click_at(&wv, x, y).await,
          NativeCdpInputPlan::Hover { x, y } => cdp_hover_at(&wv, x, y).await,
          NativeCdpInputPlan::ScrollAt {
            x,
            y,
            delta_x,
            delta_y,
          } => cdp_scroll_at(&wv, x, y, delta_x, delta_y).await,
          NativeCdpInputPlan::Press { ref key } => cdp_press_key(&wv, key).await,
        };
        if dispatched.is_ok() {
          tokio::time::sleep(Duration::from_millis(60)).await;
          if let Some(mut v) =
            read_ready_document(&wv, None, &observe_after, remaining().min(3000), target.ready)
              .await
          {
            let doc_id = v["document"].as_str().unwrap_or_default().to_owned();
            let metadata = v["metadata"].take();
            let mut receipt = json!({
              "kind": cmd_kind,
              "document": doc_id,
            });
            annotate_action_receipt(&mut receipt, cmd_kind, true, "cdp");
            let mut obs = v
              .get_mut("observation")
              .filter(|o| o.is_object())
              .map(Value::take);
            if wants_observation_screenshot(command, &observe_after) {
              if let (Some(Value::Object(obs_map)), Some((b64, mime))) =
                (obs.as_mut(), capture_webview_screenshot_base64(&wv).await)
              {
                obs_map.insert(
                  "screenshot".to_string(),
                  json!({
                    "mimeType": mime,
                    "data": b64,
                    "encoding": "base64"
                  }),
                );
              }
            }
            Some(Ok(PageExecOk {
              receipt,
              observation: obs,
              doc_id,
              metadata,
            }))
          } else {
            // CDP already dispatched the input; never replay via DOM fallback.
            Some(Err(PageExecErr {
              code: "unavailable",
              detail: PAGE_READY_TIMEOUT.into(),
              ambiguous: is_mutating_page_command(cmd_kind),
            }))
          }
        } else {
          None
        }
      } else {
        None
      };
      #[cfg(not(windows))]
      let cdp_outcome: Option<PageExecResult> = None;

      if let Some(res) = cdp_outcome {
        res
      } else {
        let env = page_driver_envelope(command, &observe_after, target.doc_id.as_deref());
        match run_page_driver_json(&wv, &env, remaining().min(12000)).await {
          Ok(mut v) if confirmed_document(&v, None) => {
            let mut receipt = v.get_mut("receipt").map(Value::take).unwrap_or_default();
            annotate_action_receipt(&mut receipt, cmd_kind, false, "dom_fallback");
            let mut obs = v
              .get_mut("observation")
              .filter(|o| o.is_object())
              .map(Value::take);
            if wants_observation_screenshot(command, &observe_after) {
              if let (Some(Value::Object(obs_map)), Some((b64, mime))) =
                (obs.as_mut(), capture_webview_screenshot_base64(&wv).await)
              {
                obs_map.insert(
                  "screenshot".to_string(),
                  json!({
                    "mimeType": mime,
                    "data": b64,
                    "encoding": "base64"
                  }),
                );
              }
            }
            Ok(PageExecOk {
              receipt,
              observation: obs,
              doc_id: v["document"].as_str().unwrap_or_default().to_owned(),
              metadata: v["metadata"].take(),
            })
          }
          Ok(v) => {
            let code = v
              .get("code")
              .and_then(|s| s.as_str())
              .unwrap_or("unavailable");
            let msg = v
              .get("message")
              .and_then(|s| s.as_str())
              .unwrap_or("页面执行被拒绝")
              .to_string();
            let ambiguous = v.get("ambiguous").and_then(|b| b.as_bool()).unwrap_or(false);
            Err(PageExecErr {
              code: map_driver_failure_code(code),
              detail: msg,
              ambiguous,
            })
          }
          Err(err_msg) => Err(PageExecErr {
            code: "unavailable",
            detail: err_msg,
            ambiguous: is_mutating_page_command(cmd_kind),
          }),
        }
      }
    }
  };

  let exec_ms = started.elapsed().as_millis() as u64;
  let blank = exec_result.is_err() && activity.is_some()
    && matches!(cmd_kind, "navigate" | "reload" | "history" | "observe" | "readPage" | "wait")
    && wv.url().is_ok_and(|url| url.as_str() == "about:blank");
  let (reply_payload, is_error_cache) = match exec_result {
    Ok(PageExecOk {
      receipt,
      observation: obs,
      doc_id,
      metadata,
    }) => {
      let owned_targets = {
        let mut st = state_arc.lock().await;
        let final_url = metadata["url"].as_str().unwrap_or_default();
        if is_url_blocked_by_rules(final_url, &st.blocked_rules)
          || is_tab_url_blocked(&target.tab_id, final_url)
        {
          if let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) {
            t.invalidate_document();
            t.url = "about:blank".to_owned();
            t.title.clear();
          }
          drop(st);
          if let Ok(blank) = "about:blank".parse() {
            let _ = wv.navigate(blank);
          }
          mgr.update_builtin_browser_tab_meta(&app, &target.tab_id, &target.tab_label, "about:blank", "");
          mgr.finish_muse_tab_action(&app, &target.tab_id, activity, MuseTabPhase::Failed).await;
          return endpoint_error_payload(request_id, "navigation_blocked", false);
        }
        let Some(t) = st.targets.get_mut(&target.target_id).filter(|t| t.same_view(&target)) else {
          if is_mutating_page_command(cmd_kind) {
            st.record_ambiguous_op(binding_id, &op_id);
            drop(st);
            mgr.finish_muse_tab_action(&app, &target.tab_id, activity, MuseTabPhase::Unconfirmed).await;
            return endpoint_error_payload(request_id, "ambiguous_mutation", true);
          }
          drop(st);
          mgr.finish_muse_tab_action(&app, &target.tab_id, activity, MuseTabPhase::Unconfirmed).await;
          return endpoint_error_payload(request_id, "stale_page", false);
        };
        t.accept_document(&doc_id, &metadata);
        st.targets_for_binding(binding_id)
      };
      mgr.update_builtin_browser_tab_meta(
        &app, &target.tab_id, &target.tab_label, metadata["url"].as_str().unwrap_or_default(),
        metadata["title"].as_str().unwrap_or_default(),
      );
      mgr.finish_muse_tab_action(&app, &target.tab_id, activity, receipt_phase(&metadata)).await;
      let parity_tag = receipt
        .get("inputParity")
        .and_then(|p| p.get("inputMode"))
        .and_then(Value::as_str)
        .map(|m| format!(" ({m})"))
        .unwrap_or_default();
      SessionManager::record_muse_browser_step(
        &account_uuid,
        &format!("执行 {} 完成{}", activity_kind(cmd_kind), parity_tag),
      );
      let effect_str = if is_mutating_page_command(cmd_kind) {
        "completed"
      } else {
        "notStarted"
      };
      let report = build_report_envelope(ReportEnvelopeArgs {
        operation_id: &op_id,
        page: &page_lifecycle_ref,
        task_ref: &task_ref,
        outcome: json!({ "kind": "finished" }),
        effect: effect_str,
        receipt: Some(receipt),
        observation: obs,
        document: Some(&doc_id),
        page_metadata: Some(metadata),
        execution_ms: exec_ms,
      });
      let owner = build_owner_snapshot(
        &runtime_id,
        generation,
        &task,
        &owned_targets,
        None,
      );
      (
        json!({
          "report": report,
          "owner": owner,
        }),
        false,
      )
    }
    Err(err) if err.ambiguous => {
      {
        let mut st = state_arc.lock().await;
        st.record_ambiguous_op(binding_id, &op_id);
      }
      mgr.finish_muse_tab_action(&app, &target.tab_id, activity, failed_page_phase(&err, blank)).await;
      return endpoint_error_payload(request_id, "ambiguous_mutation", true);
    }
    Err(err) => {
      let phase = failed_page_phase(&err, blank);
      mgr.finish_muse_tab_action(&app, &target.tab_id, activity, phase).await;
      let owned_targets = {
        let st = state_arc.lock().await;
        st.targets_for_binding(binding_id)
      };
      let report = build_report_envelope(ReportEnvelopeArgs {
        operation_id: &op_id,
        page: &page_lifecycle_ref,
        task_ref: &task_ref,
        outcome: build_rejected_outcome(err.code),
        effect: "notStarted",
        receipt: None,
        observation: None,
        document: target.doc_id.as_deref(),
        page_metadata: None,
        execution_ms: exec_ms,
      });
      let owner = build_owner_snapshot(
        &runtime_id,
        generation,
        &task,
        &owned_targets,
        None,
      );
      (
        json!({
          "report": report,
          "owner": owner,
        }),
        true,
      )
    }
  };

  if !is_error_cache {
    let mut st = state_arc.lock().await;
    st.cache_op(format!("{binding_id}:{op_id}"), reply_payload.clone());
  }
  endpoint_ok_payload(request_id, reply_payload)
}

async fn wrap_rejected_report(
  state_arc: &Arc<Mutex<NativeEndpointState>>,
  request_id: &str,
  op_id: &str,
  page_lifecycle_ref: &str,
  task_ref: &Value,
  fail_code: &str,
) -> Value {
  let binding_id = task_ref
    .get("bindingId")
    .and_then(|v| v.as_str())
    .unwrap_or("");
  let target_id = page_lifecycle_ref
    .strip_prefix("life_")
    .unwrap_or(page_lifecycle_ref);
  let (runtime_id, generation, task_opt, doc_id_opt, owned_targets) = {
    let st = state_arc.lock().await;
    (
      st.runtime_id.clone(),
      st.generation,
      st.find_active_task_by_binding(binding_id).cloned(),
      st.targets
        .values()
        .find(|t| {
          t.binding_id == binding_id
            && (t.page_ref == page_lifecycle_ref || t.target_id == target_id)
        })
        .and_then(|t| t.doc_id.clone()),
      st.targets_for_binding(binding_id),
    )
  };
  let report = build_report_envelope(ReportEnvelopeArgs {
    operation_id: op_id,
    page: page_lifecycle_ref,
    task_ref,
    outcome: build_rejected_outcome(fail_code),
    effect: "notStarted",
    receipt: None,
    observation: None,
    document: doc_id_opt.as_deref(),
    page_metadata: None,
    execution_ms: 0,
  });
  let mut payload = json!({ "report": report });
  if let Some(ref task) = task_opt {
    payload["owner"] = build_owner_snapshot(
      &runtime_id,
      generation,
      task,
      &owned_targets,
      None,
    );
  }
  endpoint_ok_payload(request_id, payload)
}

async fn handle_page_close(
  state_arc: &Arc<Mutex<NativeEndpointState>>,
  request_id: &str,
  params: &Value,
) -> Value {
  let req_params = unwrap_request_envelope(params);
  let op_id = req_params
    .get("operationId")
    .and_then(|v| v.as_str())
    .unwrap_or(request_id)
    .to_string();
  let page_ref = req_params.get("page").cloned().unwrap_or(Value::Null);
  let task_ref = req_params.get("task").cloned().unwrap_or(Value::Null);
  let Some(binding_id) = task_ref.get("bindingId").and_then(|v| v.as_str()) else {
    return endpoint_error_payload(request_id, "stale_task", false);
  };

  let (app, mgr, close_tab_id) = {
    let mut st = state_arc.lock().await;
    let target_id = st.resolve_target_id(&page_ref);
    if st.find_active_task_by_binding(binding_id).is_none() {
      return endpoint_error_payload(request_id, "stale_task", false);
    }
    let tid = match target_id {
      Some(id) => match st.targets.get(&id) {
        Some(t) if t.binding_id == binding_id => st.targets.remove(&id).map(|t| t.tab_id),
        Some(_) => return endpoint_error_payload(request_id, "stale_page", false),
        None => None,
      },
      None => None,
    };
    (st.app.clone(), Arc::clone(&st.session_mgr), tid)
  };
  if let Some(tid) = close_tab_id {
    clear_tab_blocked_rules(&tid);
    unregister_native_tab_owner(&tid);
    let _ = mgr.close_builtin_browser_tab_internal(&app, &tid).await;
  }
  endpoint_ok_payload(request_id, build_page_close_receipt(&op_id))
}

async fn cleanup_endpoint_tabs(state_arc: &Arc<Mutex<NativeEndpointState>>) {
  let (app, mgr, tab_ids) = {
    let mut st = state_arc.lock().await;
    let ids: Vec<String> = st.targets.drain().map(|(_, t)| t.tab_id).collect();
    st.tasks.clear();
    st.task_exec_locks.clear();
    st.ambiguous_ops.clear();
    (st.app.clone(), Arc::clone(&st.session_mgr), ids)
  };
  for tid in tab_ids {
    clear_tab_blocked_rules(&tid);
    unregister_native_tab_owner(&tid);
    let _ = mgr.close_builtin_browser_tab_internal(&app, &tid).await;
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InvokeResultDisposition {
  Ok { resolved: bool },
  Retryable(String),
  Fatal(String),
  Rejected(String),
}

pub(crate) fn classify_invoke_result_response(status: u64, val: &Value) -> InvokeResultDisposition {
  let resolved_opt = val
    .get("resolved")
    .and_then(|v| v.as_bool())
    .or_else(|| {
      val
        .get("result")
        .and_then(|r| r.get("resolved"))
        .and_then(|v| v.as_bool())
    });
  let preview: String = val.to_string().chars().take(160).collect();
  if status == 408 || status == 429 || status >= 500 {
    return InvokeResultDisposition::Retryable(format!("invoke-result HTTP {status}: {preview}"));
  }
  if status == 401 || status == 403 {
    return InvokeResultDisposition::Fatal(format!("invoke-result auth HTTP {status}: {preview}"));
  }
  if status >= 400 {
    return InvokeResultDisposition::Rejected(format!("invoke-result HTTP {status}: {preview}"));
  }
  if val.get("ok") == Some(&Value::Bool(false)) || val.get("error").is_some() {
    return InvokeResultDisposition::Rejected(format!(
      "invoke-result refused HTTP {status}: {preview}"
    ));
  }
  InvokeResultDisposition::Ok {
    resolved: resolved_opt.unwrap_or(false),
  }
}

async fn post_invoke_result(
  conn: &mut MuseExtensionNoiseConn,
  trace_dir: Option<&std::path::Path>,
  invoke_id: &str,
  method_tag: &str,
  payload: &Value,
) -> Result<(), String> {
  let body = json!({
    "invoke_id": invoke_id,
    "ok": true,
    "payload_json": serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string()),
  });
  for attempt in 0..2 {
    let (st, val) = conn
      .daemon_post_json("/client/invoke-result", &body, Duration::from_secs(10))
      .await?;
    match classify_invoke_result_response(st, &val) {
      InvokeResultDisposition::Ok { resolved } => {
        if method_tag.starts_with("page.") || !resolved {
          append_native_trace(
            trace_dir,
            &format!(
              "invoke-result method={method_tag} id={invoke_id} http={st} resolved={resolved}"
            ),
          );
        }
        return Ok(());
      }
      InvokeResultDisposition::Rejected(msg) => {
        append_native_trace(
          trace_dir,
          &format!("invoke-result rejected method={method_tag} id={invoke_id} {msg}"),
        );
        return Ok(());
      }
      InvokeResultDisposition::Fatal(msg) => {
        append_native_trace(
          trace_dir,
          &format!("invoke-result fatal method={method_tag} id={invoke_id} {msg}"),
        );
        return Err(msg);
      }
      InvokeResultDisposition::Retryable(msg) => {
        append_native_trace(
          trace_dir,
          &format!(
            "invoke-result retry attempt={attempt} method={method_tag} id={invoke_id} {msg}"
          ),
        );
        if attempt == 0 {
          tokio::time::sleep(Duration::from_millis(250)).await;
          continue;
        }
        return Err(msg);
      }
    }
  }
  Ok(())
}

/// 断线后留住 Muse 标签页的时长：超过还没重连上，就按原来的方式关掉。
const CARRIED_TABS_GRACE: Duration = Duration::from_secs(120);

fn should_release_carried_tabs(disconnected_for: Duration) -> bool {
  disconnected_for >= CARRIED_TABS_GRACE
}

/// 连接稳定跑过 15 秒后的断开（Muse 服务器例行重置订阅流）立即重连；
/// 刚连上就断的按退避等待，避免对服务器狂刷。返回 None 表示立即重连。
fn reconnect_delay(session_lasted: Duration, backoff_secs: u64) -> Option<Duration> {
  if session_lasted >= Duration::from_secs(15) {
    None
  } else {
    Some(Duration::from_secs(backoff_secs))
  }
}

pub(crate) fn spawn_native_muse_bridge_for_account(
  session_mgr: Arc<SessionManager>,
  app: AppHandle,
  account_uuid: String,
  mut cancel_rx: watch::Receiver<bool>,
) {
  tauri::async_runtime::spawn(async move {
    let node_id = deterministic_node_id(&account_uuid);
    let mut generation: u64 = 0;
    let mut backoff_secs: u64 = 2;
    // 整个桥接生命周期用同一个浏览器身份：断线重连只让 websocket_generation 加一，
    // 和真实 Chrome 扩展重连一样，Muse 会认作同一个浏览器，继续用已有的任务和标签页。
    let runtime_id = Uuid::new_v4().hyphenated().to_string();
    // 断线时先留住任务和标签页；宽限期内重连成功就交给新连接接着用。
    let mut carried_state: Option<(Arc<Mutex<NativeEndpointState>>, Instant)> = None;

    tokio::select! {
      _ = session_mgr.wait_for_muse_route_startup(&account_uuid) => {}
      _ = cancel_rx.changed() => return,
    }

    loop {
      if *cancel_rx.borrow() {
        break;
      }
      if carried_state
        .as_ref()
        .is_some_and(|(_, since)| should_release_carried_tabs(since.elapsed()))
      {
        if let Some((state, _)) = carried_state.take() {
          let trace_dir = { state.lock().await.trace_dir.clone() };
          append_native_trace(trace_dir.as_deref(), "released carried tabs: reconnect grace expired");
          cleanup_endpoint_tabs(&state).await;
        }
      }

      let creds_res = session_mgr
        .native_muse_account_creds(&app, &account_uuid)
        .await;
      let (cookie_header, proxy_url, display_name) = match creds_res {
        Ok(Some(v)) => v,
        Ok(None) => {
          session_mgr
            .set_native_muse_connected(&app, &account_uuid, &cancel_rx, false, None)
            .await;
          if session_mgr.is_muse_account_authenticated(&account_uuid).await {
            backoff_secs = (backoff_secs * 2).min(15);
            tokio::select! {
              _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
              _ = cancel_rx.changed() => break,
            }
            continue;
          }
          break;
        }
        Err(proxy_err) => {
          session_mgr
            .set_native_muse_connected(&app, &account_uuid, &cancel_rx, false, Some(proxy_err))
            .await;
          tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
            _ = cancel_rx.changed() => break,
          }
          backoff_secs = (backoff_secs * 2).min(30);
          continue;
        }
      };

      let mut conn = match MuseExtensionNoiseConn::connect(proxy_url.as_ref(), &cookie_header).await
      {
        MuseExtensionConnectOutcome::Connected(c) => {
          SessionManager::record_muse_connect_diagnostic(&account_uuid, None, None);
          c
        }
        MuseExtensionConnectOutcome::NeedsAuth(msg) => {
          let diag = classify_muse_connect_error(&msg);
          SessionManager::record_muse_connect_diagnostic(&account_uuid, Some(diag), None);
          session_mgr
            .set_native_muse_connected(&app, &account_uuid, &cancel_rx, false, Some(msg))
            .await;
          tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(60)) => {}
            _ = cancel_rx.changed() => break,
          }
          continue;
        }
        MuseExtensionConnectOutcome::Failed(msg) => {
          let diag = classify_muse_connect_error(&msg);
          SessionManager::record_muse_connect_diagnostic(&account_uuid, Some(diag), None);
          session_mgr
            .set_native_muse_connected(&app, &account_uuid, &cancel_rx, false, Some(msg))
            .await;
          tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
            _ = cancel_rx.changed() => break,
          }
          backoff_secs = (backoff_secs * 2).min(30);
          continue;
        }
      };

      generation = generation.saturating_add(1);
      let reg_payload = build_register_capabilities_payload(&node_id, &runtime_id, generation);

      let format_daemon_err_preview = |val: &Value| -> String {
        let raw = match val {
          Value::String(s) => s.clone(),
          other => other.to_string(),
        };
        raw.chars().take(160).collect()
      };
      let handshake_res: Result<(), String> = async {
        let (st1, v1) = conn
          .daemon_post_json("/client/register-capabilities", &reg_payload, Duration::from_secs(12))
          .await?;
        if st1 >= 400 {
          return Err(format!(
            "register-capabilities HTTP {st1}: {}",
            format_daemon_err_preview(&v1)
          ));
        }
        let (st2, v2) = conn
          .daemon_post_json(
            "/api/client/runtime-state",
            &json!({ "app_visibility": "foreground" }),
            Duration::from_secs(10),
          )
          .await?;
        if st2 >= 400 {
          return Err(format!(
            "runtime-state HTTP {st2}: {}",
            format_daemon_err_preview(&v2)
          ));
        }
        let _ = conn.send_keepalive_ping().await;
        conn.start_chat_subscribe(Duration::from_secs(12)).await?;
        let (st3, v3) = conn
          .daemon_post_json("/client/register-capabilities", &reg_payload, Duration::from_secs(12))
          .await?;
        if st3 >= 400 {
          return Err(format!(
            "post-subscribe register-capabilities HTTP {st3}: {}",
            format_daemon_err_preview(&v3)
          ));
        }
        Ok(())
      }
      .await;

      if let Err(err) = handshake_res {
        session_mgr
          .set_native_muse_connected(&app, &account_uuid, &cancel_rx, false, Some(err))
          .await;
        tokio::select! {
          _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
          _ = cancel_rx.changed() => break,
        }
        backoff_secs = (backoff_secs * 2).min(30);
        continue;
      }

      session_mgr
        .set_native_muse_connected(&app, &account_uuid, &cancel_rx, true, None)
        .await;
      let resumed = carried_state.is_some();
      let endpoint_state = match carried_state.take() {
        Some((state, _)) => {
          {
            let mut st = state.lock().await;
            st.generation = generation;
            st.display_name = display_name.clone();
          }
          state
        }
        None => Arc::new(Mutex::new(NativeEndpointState::new(
          app.clone(),
          Arc::clone(&session_mgr),
          account_uuid.clone(),
          display_name.clone(),
          node_id.clone(),
          runtime_id.clone(),
          generation,
        ))),
      };
      let trace_dir = { endpoint_state.lock().await.trace_dir.clone() };
      append_native_trace(
        trace_dir.as_deref(),
        &format!("connected gen={generation} rt={runtime_id} resumed={resumed}"),
      );
      let (reply_tx, mut reply_rx) = mpsc::unbounded_channel::<(String, String, Value)>();
      let mut in_flight: usize = 0;
      let connected_at = Instant::now();
      let mut last_ping = Instant::now();
      let mut session_err: Option<String> = None;

      loop {
        if *cancel_rx.borrow() {
          break;
        }
        while let Ok((invoke_id, method_tag, payload)) = reply_rx.try_recv() {
          in_flight = in_flight.saturating_sub(1);
          if let Err(e) =
            post_invoke_result(&mut conn, trace_dir.as_deref(), &invoke_id, &method_tag, &payload)
              .await
          {
            session_err = Some(e);
            break;
          }
        }
        if session_err.is_some() {
          break;
        }

        if last_ping.elapsed() >= KEEP_ALIVE_INTERVAL {
          if let Err(e) = conn.send_keepalive_ping().await {
            session_err = Some(e);
            break;
          }
          last_ping = Instant::now();
        }

        let poll_timeout = if in_flight > 0 {
          Duration::from_millis(45)
        } else {
          Duration::from_millis(300)
        };
        tokio::select! {
          _ = cancel_rx.changed() => {
            break;
          }
          maybe_reply = reply_rx.recv() => {
            if let Some((invoke_id, method_tag, payload)) = maybe_reply {
              in_flight = in_flight.saturating_sub(1);
              if let Err(e) = post_invoke_result(&mut conn, trace_dir.as_deref(), &invoke_id, &method_tag, &payload).await {
                session_err = Some(e);
                break;
              }
            }
          }
          ev_res = conn.read_next_sub_event(poll_timeout) => {
            match ev_res {
              Ok(Some(ev)) => {
                let ev_name = ev.get("event").and_then(|s| s.as_str()).unwrap_or("");
                if ev_name == "client.invoke" {
                  if let Some(payload) = ev.get("payload") {
                    let cmd_id = payload.get("command_id").and_then(|s| s.as_str()).unwrap_or("");
                    if cmd_id == "browser.endpoint.v1" {
                      if let Some(invoke_id) = payload.get("invoke_id").and_then(|s| s.as_str()).map(ToString::to_string) {
                        let params_json = payload.get("params_json").and_then(|s| s.as_str()).unwrap_or("").to_string();
                        let parsed_req = parse_client_invoke_request(&params_json).ok();
                        let method_tag = parsed_req
                          .as_ref()
                          .and_then(|v| v.get("method").and_then(|m| m.as_str()).map(ToString::to_string))
                          .unwrap_or_else(|| "unknown".to_string());
                        if in_flight >= 8 {
                          append_native_trace(
                            trace_dir.as_deref(),
                            &format!("busy method={method_tag} invoke_id={invoke_id} in_flight={in_flight}"),
                          );
                          let request_id = parsed_req
                            .as_ref()
                            .and_then(|v| v.get("request_id").and_then(|id| id.as_str()))
                            .unwrap_or(&invoke_id);
                          let busy_payload = endpoint_error_payload(request_id, "busy", false);
                          let _ = reply_tx.send((
                            invoke_id,
                            format!("{method_tag}:busy"),
                            busy_payload,
                          ));
                          in_flight += 1;
                        } else {
                          in_flight += 1;
                          let st_clone = Arc::clone(&endpoint_state);
                          let tx_clone = reply_tx.clone();
                          tauri::async_runtime::spawn(async move {
                            let res = handle_endpoint_request(&st_clone, &params_json).await;
                            let _ = tx_clone.send((invoke_id, method_tag, res));
                          });
                        }
                      } else {
                        append_native_trace(
                          trace_dir.as_deref(),
                          &format!("drop event=client.invoke command_id={cmd_id} reason=missing_invoke_id"),
                        );
                      }
                    } else {
                      append_native_trace(
                        trace_dir.as_deref(),
                        &format!("drop event=client.invoke command_id={cmd_id}"),
                      );
                    }
                  } else {
                    append_native_trace(
                      trace_dir.as_deref(),
                      "drop event=client.invoke reason=missing_payload",
                    );
                  }
                }
              }
              Ok(None) => {}
              Err(e) => {
                session_err = Some(e);
                break;
              }
            }
          }
        }
      }

      append_native_trace(
        trace_dir.as_deref(),
        &format!("disconnected gen={generation} err={session_err:?}"),
      );
      session_mgr
        .set_native_muse_connected(&app, &account_uuid, &cancel_rx, false, session_err)
        .await;

      if *cancel_rx.borrow() {
        cleanup_endpoint_tabs(&endpoint_state).await;
        break;
      }
      carried_state = Some((endpoint_state, Instant::now()));
      match reconnect_delay(connected_at.elapsed(), backoff_secs) {
        None => backoff_secs = 2,
        Some(delay) => {
          tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = cancel_rx.changed() => break,
          }
          backoff_secs = (backoff_secs * 2).min(30);
        }
      }
    }

    if let Some((state, _)) = carried_state.take() {
      cleanup_endpoint_tabs(&state).await;
    }

    session_mgr.cleanup_closed_native_bridge(&app, &account_uuid, &cancel_rx).await;
  });
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn native_trace_lines_are_written_in_batches_and_rotated() {
    let dir = std::env::temp_dir().join(format!("agentme-trace-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("muse-native-trace.log");
    for i in 0..10 {
      append_native_trace(Some(&dir), &format!("line-{i}"));
    }
    assert!(!path.exists(), "a short burst must not touch the disk line by line");
    flush_native_trace_dir(&dir);
    let text = std::fs::read_to_string(&path).unwrap();
    let names: Vec<_> = text.lines().map(|l| l.split_once("] ").unwrap().1.to_string()).collect();
    assert_eq!(names, (0..10).map(|i| format!("line-{i}")).collect::<Vec<_>>());

    append_native_trace(Some(&dir), &"x".repeat(NATIVE_TRACE_BUFFER_MAX_BYTES));
    assert!(std::fs::metadata(&path).unwrap().len() > NATIVE_TRACE_BUFFER_MAX_BYTES as u64, "a full buffer is written at once");

    std::fs::write(&path, vec![b'y'; NATIVE_TRACE_MAX_BYTES as usize + 1]).unwrap();
    append_native_trace(Some(&dir), "after-rotation");
    flush_native_trace_dir(&dir);
    assert!(std::fs::read_to_string(&path).unwrap().ends_with("after-rotation\n"));
    assert!(dir.join("muse-native-trace.1.log").exists());

    append_native_trace(Some(&dir), "before-panic");
    {
      let _held = NATIVE_TRACE_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
      try_flush_native_trace(); // 锁被占用时必须立刻返回，不能卡死
    }
    for _ in 0..200 {
      try_flush_native_trace();
      if std::fs::read_to_string(&path).unwrap().ends_with("before-panic\n") { break; }
      std::thread::sleep(Duration::from_millis(5));
    }
    assert!(std::fs::read_to_string(&path).unwrap().ends_with("before-panic\n"));
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_routine_reset_after_a_healthy_session_reconnects_immediately() {
    // Muse 服务器约每 6 分钟例行重置订阅流：不该再白等 2 秒。
    assert_eq!(reconnect_delay(Duration::from_secs(351), 2), None);
    assert_eq!(reconnect_delay(Duration::from_secs(15), 8), None);
    // 刚连上就断：按退避等，避免对服务器狂刷。
    assert_eq!(reconnect_delay(Duration::from_secs(3), 2), Some(Duration::from_secs(2)));
    assert_eq!(reconnect_delay(Duration::from_secs(0), 16), Some(Duration::from_secs(16)));
  }

  #[test]
  fn muse_tabs_survive_a_short_disconnect_but_not_a_long_one() {
    assert!(!should_release_carried_tabs(Duration::from_secs(10)));
    assert!(!should_release_carried_tabs(Duration::from_secs(84)), "longest observed reconnect gap");
    assert!(should_release_carried_tabs(Duration::from_secs(120)));
  }

  #[test]
  fn activity_needs_a_real_web_document() {
    assert_eq!(receipt_phase(&json!({"url":"about:blank"})), MuseTabPhase::Blank);
    assert_eq!(receipt_phase(&json!({})), MuseTabPhase::Unconfirmed);
    assert_eq!(receipt_phase(&json!({"url":"https://example.test/"})), MuseTabPhase::Confirmed);
    assert_eq!(activity_kind("readPage"), "read");
    assert_eq!(activity_kind("anything else"), "interact");
    let err = PageExecErr { code: "unavailable", detail: String::new(), ambiguous: true };
    assert_eq!(failed_page_phase(&err, true), MuseTabPhase::Blank);
    assert_eq!(failed_page_phase(&err, false), MuseTabPhase::Unconfirmed);
    let blocked = PageExecErr { code: "navigationBlocked", detail: String::new(), ambiguous: false };
    assert_eq!(failed_page_phase(&blocked, true), MuseTabPhase::Failed);
  }

  #[test]
  fn parse_invoke_request_supports_direct_and_wrapped_json() {
    let direct = r#"{"request_id":"req-1","method":"browser.task.inventory","params":{"expected_websocket_generation":1},"endpoint":{"protocol_revision":2,"harness":{"kind":"core_sdk","version":2}}}"#;
    let parsed_direct = parse_client_invoke_request(direct).expect("direct");
    assert_eq!(parsed_direct["request_id"], "req-1");
    assert_eq!(parsed_direct["method"], "browser.task.inventory");

    let wrapped = serde_json::json!({ "argumentsJson": direct }).to_string();
    let parsed_wrapped = parse_client_invoke_request(&wrapped).expect("wrapped");
    assert_eq!(parsed_wrapped["request_id"], "req-1");
    assert_eq!(parsed_wrapped["method"], "browser.task.inventory");
  }

  #[test]
  fn register_capabilities_has_extension_metadata() {
    let payload = build_register_capabilities_payload("node-1", "rt-1", 3);
    assert_eq!(payload["platform"], "chrome_extension");
    assert!(payload["device_metadata"]["metadata"]
      .get("browser_endpoint_presentation_capture")
      .is_none());
    assert_eq!(
      payload["capabilities"]["device_commands"]["browser.endpoint.v1"]["supports_background_execution"],
      true
    );
    assert_eq!(
      payload["device_metadata"]["metadata"]["browser_endpoint_connection_generation"],
      "3"
    );
    assert_eq!(
      payload["device_metadata"]["metadata"]["browser_harness_version"],
      "2"
    );
  }

  #[test]
  fn deterministic_node_id_is_valid_uuid_and_stable() {
    let a = deterministic_node_id("muse-acc-1");
    let b = deterministic_node_id("muse-acc-1");
    let c = deterministic_node_id("muse-acc-2");
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert!(Uuid::parse_str(&a).is_ok());
  }

  #[test]
  fn report_envelope_and_close_receipt_shapes() {
    let task_ref = json!({ "browserTaskId": "task-1", "bindingId": "bind-1" });
    let meta = default_page_metadata("https://example.com/", "Example");
    let page_ref = format!("page_{}", Uuid::new_v4().simple());
    let doc_ref = format!("doc_{}", Uuid::new_v4().simple());
    let report = build_report_envelope(ReportEnvelopeArgs {
      operation_id: "op-1",
      page: &page_ref,
      task_ref: &task_ref,
      outcome: json!({ "kind": "finished" }),
      effect: "notStarted",
      receipt: Some(json!({ "kind": "info", "document": doc_ref, "metadata": meta })),
      observation: None,
      document: Some(&doc_ref),
      page_metadata: Some(meta),
      execution_ms: 4,
    });
    assert_eq!(report["apiVersion"], 2);
    assert!(report["report"]["page"].as_str().unwrap_or("").starts_with("page_"));
    assert_eq!(report["report"]["outcome"]["kind"], "finished");
    assert_eq!(report["report"]["effect"], "notStarted");
    assert_eq!(report["report"]["receipt"]["kind"], "available");
    assert_eq!(report["report"]["receipt"]["receipt"]["kind"], "info");
    assert!(report["report"].get("capture").is_none());
    assert!(report["report"].get("audio").is_none());
    assert!(report["report"].get("heldPointer").is_none());

    let rejected = build_rejected_outcome("unsupported");
    assert_eq!(rejected["kind"], "rejected");
    assert!(rejected["failure"]["detail"].is_null());

    let wrapped = json!({
      "apiVersion": 2,
      "request": { "operationId": "op-w", "page": "life_tab_9" }
    });
    assert_eq!(unwrap_request_envelope(&wrapped)["operationId"], "op-w");
    assert_eq!(
      extract_target_id_from_page_ref(&unwrap_request_envelope(&wrapped)["page"]).as_deref(),
      Some("tab_9")
    );

    let close = build_page_close_receipt("op-close");
    assert_eq!(close["apiVersion"], 2);
    assert_eq!(close["receipt"]["outcome"]["kind"], "closed");
    assert_eq!(close["receipt"]["settlement"], "settled");
  }

  #[test]
  fn navigation_needs_a_real_commit_and_a_document() {
    let old = "https://example.test/before";
    let next = "https://example.test/after";
    let same = json!({"nonce":"current", "href":old});
    assert!(!navigation_committed(&same, "current", old, None, false));
    assert!(!navigation_committed(&same, "current", old, Some(next), false));
    assert!(!navigation_committed(&json!({}), "current", old, None, true));
    let changed = json!({"nonce":"current", "href":next});
    assert!(navigation_committed(&changed, "current", old, None, false));
    assert!(!navigation_committed(&changed, "current", old, None, true));
    assert!(navigation_committed(&json!({"nonce":"", "href":old}), "current", old, None, true));
    let blank = json!({"nonce":"", "href":"about:blank"});
    assert!(!navigation_committed(&blank, "current", old, Some(next), false));
    let mut info = json!({"ok":true, "metadata":{"url":"about:blank"}});
    assert!(!confirmed_document(&info, None));
    info["document"] = json!("doc_one");
    assert!(!confirmed_document(&info, Some(next)));
    assert!(confirmed_document(&info, Some("about:blank")));
    info["metadata"]["url"] = json!(next);
    assert!(confirmed_document(&info, Some(next)));
    info["ok"] = json!(false);
    assert!(!confirmed_document(&info, Some(next)));
  }

  #[test]
  fn rebuilding_a_view_retires_the_old_page_reference() {
    let mut target = NativeTarget {
      target_id: "tab:1".into(), page_ref: "page_old".into(), tab_id: "tab_1".into(),
      tab_label: "view_one".into(), browser_task_id: "task".into(), binding_id: "binding".into(),
      url: "about:blank".into(), title: String::new(), doc_id: None, ready: false,
    };
    target.accept_document("doc_1", &json!({"url":"https://example.test/","title":"one"}));
    assert!(target.ready);
    let old = target.clone();
    target.replace_view("view_two");
    assert!(!target.ready && target.doc_id.is_none());
    assert_ne!(old.page_ref, target.page_ref);
    assert!(!target.same_view(&old));
    assert_eq!(target.target_id, old.target_id);
  }

  #[tokio::test]
  async fn expired_page_commands_do_not_run_after_queueing() {
    let lock = Mutex::new(());
    assert!(page_execution_guard(&lock, 0).await.is_none());
    let first = lock.lock().await;
    assert!(page_execution_guard(&lock, 5).await.is_none());
    drop(first);
    assert!(page_execution_guard(&lock, 100).await.is_some());
  }

  #[test]
  fn warm_driver_avoids_resending_the_bootstrap() {
    let envelope = page_driver_envelope(
      &json!({"kind":"observe","scope":"viewport"}), &Value::Null, Some("doc_1"),
    );
    assert_eq!(envelope, json!({"command":{"kind":"observe","scope":"viewport"}}));
    let guarded = page_driver_envelope(&json!({"kind":"fill"}), &json!({"scope":"viewport"}), Some("doc_1"));
    assert_eq!(guarded["expectedDocument"], "doc_1");
    assert_eq!(guarded["observeAfter"]["scope"], "viewport");
    let cold = build_native_eval_script(&envelope, true);
    let warm = build_native_eval_script(&envelope, false);
    assert!(cold.contains(NATIVE_PAGE_JS));
    assert!(!warm.contains(NATIVE_PAGE_JS));
    assert!(warm.len() * 100 < cold.len());
    println!("driver payload bytes: cold={} warm={}", cold.len(), warm.len());
  }

  #[test]
  fn native_page_driver_js_executes_under_node() {
    let test_js = r#"
      global.Element = function() {};
      global.KeyboardEvent = function(type, init) { this.type = type; Object.assign(this, init || {}); };
      global.window = { innerWidth: 1280, innerHeight: 800, devicePixelRatio: 1, scrollX: 0, scrollY: 0, location: { href: 'https://example.com/' }, getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }) };
      const pwEl = {
        tagName: 'INPUT',
        type: 'password',
        value: 'SuperSecret123!',
        id: 'pw-box',
        isConnected: true,
        innerText: '',
        textContent: '',
        getAttribute: (n) => n === 'type' ? 'password' : n === 'value' ? 'SuperSecret123!' : null,
      };
      const otpEl = {
        tagName: 'INPUT',
        type: 'text',
        value: '847291',
        id: 'otp-code',
        isConnected: true,
        innerText: '',
        textContent: '',
        getAttribute: (n) => n === 'autocomplete' ? 'one-time-code' : n === 'name' ? 'otp' : null,
      };
      const containerEl = {
        tagName: 'DIV',
        isConnected: true,
        innerHTML: '<form><input type="password" value="secret99"><input autocomplete="one-time-code" value="123456"><input type="text" name="user" value="alice"></form>',
        innerText: '',
        textContent: '',
        getAttribute: () => null,
      };
      const events = [];
      const searchBox = {
        tagName: 'INPUT',
        isConnected: true,
        dispatchEvent: (ev) => { events.push(ev); return true; },
      };
      const pwFillEl = {
        tagName: 'INPUT',
        type: 'password',
        value: 'old-autofill',
        id: 'pw-fill',
        isConnected: true,
        dispatchEvent: () => true,
        scrollIntoView: () => {},
        focus: () => { global.document.activeElement = pwFillEl; },
        getAttribute: (n) => n === 'type' ? 'password' : null,
      };
      const ccEl = {
        tagName: 'INPUT',
        type: 'text',
        value: '4111111111111111',
        id: 'cc-box',
        isConnected: true,
        innerText: '',
        textContent: '',
        dispatchEvent: () => true,
        scrollIntoView: () => {},
        focus: () => { global.document.activeElement = ccEl; },
        getAttribute: (n) => n === 'autocomplete' ? 'cc-number' : n === 'name' ? 'account' : null,
      };
      global.HTMLInputElement = function() {};
      global.HTMLTextAreaElement = function() {};
      global.Event = function(type, init) { this.type = type; Object.assign(this, init || {}); };
      global.PointerEvent = function(type, init) { this.type = type; Object.assign(this, init || {}); };
      global.MouseEvent = function(type, init) { this.type = type; Object.assign(this, init || {}); };
      global.document = {
        title: 'Test Page',
        contentType: 'text/html',
        activeElement: searchBox,
        elementFromPoint: () => pwFillEl,
        documentElement: {
          scrollHeight: 1200,
          outerHTML: '<html><body><input type="password" value="pw-val"><input autocomplete="cc-number" value="4111111111111111"><input type="text" name="q" value="public-q"></body></html>'
        },
        body: { innerText: 'Hello World', scrollHeight: 1200, querySelectorAll: () => [] },
        querySelectorAll: () => [],
        querySelector: (sel) => sel === '#pw' ? pwEl : sel === '#otp' ? otpEl : sel === '#box' ? containerEl : sel === '#pw-fill' ? pwFillEl : sel === '#cc' ? ccEl : null,
      };
      global.__capturedEvents = events;
    "#;
    let envelope = json!({"command":{"kind":"info"}});
    let initial = build_native_eval_script(&envelope, true);
    let warm = build_native_eval_script(&envelope, false);
    let script = format!(
      "{test_js}\n\
      if (({warm}) !== '[false]') process.exit(26);\n\
      const initialDoc = JSON.parse({initial}).document;\n\
      if (!initialDoc || JSON.parse({warm}).document !== initialDoc) process.exit(27);\n\
      document.readyState = 'loading';\n\
      if (JSON.parse({warm}).ok) process.exit(28);\n\
      document.readyState = 'interactive';\n\
      const clk = window.__agentmeNativePageExec({{ command: {{ kind: 'click', element: {{ ref: 'el_missing' }} }} }});\n\
      if (clk.ok !== false || clk.code !== 'staleRef') process.exit(2);\n\
      const obs = window.__agentmeNativePageExec({{ command: {{ kind: 'observe', scope: 'viewport' }} }});\n\
      if (!obs.ok || obs.receipt.kind !== 'observed') process.exit(3);\n\
      if (!/^doc_[0-9a-f]{{32}}$/.test(obs.document || '')) process.exit(11);\n\
      if (!String((obs.metadata && obs.metadata.viewport && obs.metadata.viewport.scope) || '').startsWith('vp_')) process.exit(12);\n\
      const pwRead = window.__agentmeNativePageExec({{ command: {{ kind: 'readElementFields', element: {{ selector: '#pw' }}, reads: ['value', {{ kind: 'attribute', name: 'value' }}] }} }});\n\
      if (!pwRead.ok || pwRead.receipt.values[0].value !== '[REDACTED]' || pwRead.receipt.values[1].value !== '[REDACTED]') process.exit(4);\n\
      const otpRead = window.__agentmeNativePageExec({{ command: {{ kind: 'readElement', element: {{ selector: '#otp' }}, read: 'value' }} }});\n\
      if (!otpRead.ok || otpRead.receipt.value.value !== '[REDACTED]') process.exit(5);\n\
      const ccRead = window.__agentmeNativePageExec({{ command: {{ kind: 'readElement', element: {{ selector: '#cc' }}, read: 'value' }} }});\n\
      if (!ccRead.ok || ccRead.receipt.value.value !== '[REDACTED]') process.exit(13);\n\
      const ccFill = window.__agentmeNativePageExec({{ command: {{ kind: 'fill', element: {{ selector: '#cc' }}, value: '5500000000000004' }} }});\n\
      if (!ccFill.ok || ccFill.receipt.observedValue !== '[REDACTED]') process.exit(14);\n\
      const ccAppend = window.__agentmeNativePageExec({{ command: {{ kind: 'fill', element: {{ selector: '#cc' }}, mode: 'append', value: '9999' }} }});\n\
      if (!ccAppend.ok || ccAppend.receipt.observedValue !== '[REDACTED]') process.exit(15);\n\
      const boxHtml = window.__agentmeNativePageExec({{ command: {{ kind: 'readElement', element: {{ selector: '#box' }}, read: 'html' }} }});\n\
      if (!boxHtml.ok || boxHtml.receipt.value.value.includes('secret99') || boxHtml.receipt.value.value.includes('123456') || !boxHtml.receipt.value.value.includes('alice')) process.exit(6);\n\
      const pageHtml = window.__agentmeNativePageExec({{ command: {{ kind: 'readPage', read: 'html' }} }});\n\
      if (!pageHtml.ok || pageHtml.receipt.text.includes('pw-val') || pageHtml.receipt.text.includes('4111111111111111') || !pageHtml.receipt.text.includes('public-q')) process.exit(7);\n\
      global.document.activeElement = searchBox;\n\
      const prs = window.__agentmeNativePageExec({{ command: {{ kind: 'press', key: 'Enter' }} }});\n\
      if (!prs.ok || global.__capturedEvents[0].keyCode !== 13) process.exit(8);\n\
      const pwFill = window.__agentmeNativePageExec({{ command: {{ kind: 'fill', element: {{ selector: '#pw-fill' }}, mode: 'append', value: '+new' }} }});\n\
      if (!pwFill.ok || pwFill.receipt.observedValue !== '[REDACTED]') process.exit(9);\n\
      const pwFillAt = window.__agentmeNativePageExec({{ command: {{ kind: 'fillAt', point: {{ x: 10, y: 10 }}, value: 'pin-888' }} }});\n\
      if (!pwFillAt.ok || pwFillAt.receipt.observedValue !== '[REDACTED]') process.exit(10);\n\
      const run = command => window.__agentmeNativePageExec({{ command }});\n\
      global.document.activeElement = searchBox;\n\
      const count = events.length;\n\
      const missing = run({{kind:'press', target:{{kind:'element',element:{{ref:'gone'}}}},key:'Enter'}});\n\
      if (missing.code !== 'staleRef' || count !== events.length) process.exit(16);\n\
      const fill = {{kind:'fill',element:{{selector:'#box'}},value:'sample',submit:true}};\n\
      if (run(fill).ok) process.exit(17);\n\
      document.elementFromPoint = () => containerEl;\n\
      if (run({{kind:'fillAt',point:{{x:1,y:1}},value:'sample'}}).ok || count !== events.length) process.exit(18);\n\
      containerEl.isContentEditable = true;\n\
      containerEl.dispatchEvent = () => true;\n\
      if (run({{...fill,submit:false}}).receipt.observedValue !== 'sample') process.exit(19);\n\
      containerEl.dispatchEvent = ev => {{ if (ev.type === 'input') containerEl.textContent = ''; return true; }};\n\
      if (run(fill).ok) process.exit(20);"
    );
    use std::io::Write;
    let mut node = std::process::Command::new("node")
      .arg("-")
      .stdin(std::process::Stdio::piped())
      .spawn().expect("run node on PATH");
    node.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
    let status = node.wait().expect("wait for Node fixture");
    assert!(status.success(), "node exited with {:?}", status.code());
  }

  #[test]
  fn blocked_policy_rules_and_mutation_helpers_work() {
    let rules = parse_blocked_policy_rules(&json!({
      "rules": [
        "evil.com",
        { "domain": "*.bank.internal" },
        { "pattern": "https://example.com/admin/*" }
      ]
    }))
    .expect("rules");
    assert_eq!(rules.len(), 3);
    assert!(is_url_blocked_by_rules("https://evil.com/login", &rules));
    assert!(is_url_blocked_by_rules("https://sub.evil.com/", &rules));
    assert!(is_url_blocked_by_rules("https://portal.bank.internal/pay", &rules));
    assert!(is_url_blocked_by_rules("https://example.com/admin/users", &rules));
    assert!(!is_url_blocked_by_rules("https://example.com/docs", &rules));

    assert!(is_mutating_page_command("click"));
    assert!(is_mutating_page_command("fill"));
    assert!(!is_mutating_page_command("readPage"));
    assert!(!is_mutating_page_command("observe"));

    let err_payload = endpoint_error_payload("req-9", "ambiguous_mutation", true);
    assert_eq!(err_payload["error"]["code"], "ambiguous_mutation");
    assert_eq!(err_payload["error"]["ambiguous_mutation"], true);

    let inv = host_inventory_and_caps();
    assert!(inv.get("card_fill").is_some());
    assert!(inv.get("sdk_hbi_version").is_some());
    assert!(inv.get("desktop_defaults").is_some());

    let top = endpoint_ok_payload("req-10", json!({ "report": { "ok": true } }));
    assert_eq!(top["id"], "req-10");
    assert!(top["result"]["report"].is_object());
    assert!(top.get("card_fill").is_none());
    assert!(top["result"].get("card_fill").is_none());

    assert_eq!(
      extract_target_id_from_page_ref(&json!("life_tab:12")).as_deref(),
      Some("tab:12")
    );

    set_tab_blocked_rules("tab_unit_blk", vec!["blocked.example".into()]);
    assert!(is_tab_url_blocked("tab_unit_blk", "https://sub.blocked.example/a"));
    assert!(!is_tab_url_blocked("tab_unit_blk", "https://allowed.example/"));
    clear_tab_blocked_rules("tab_unit_blk");
    assert!(!is_tab_url_blocked("tab_unit_blk", "https://sub.blocked.example/a"));

    let nested_rej = json!({
      "id": "r-rej",
      "result": {
        "report": build_report_envelope(ReportEnvelopeArgs {
          operation_id: "op-r",
          page: "page_00000000000000000000000000000001",
          task_ref: &json!({ "browserTaskId": "t", "bindingId": "b" }),
          outcome: build_rejected_outcome("unavailable"),
          effect: "notStarted",
          receipt: None,
          observation: None,
          document: None,
          page_metadata: None,
          execution_ms: 1,
        })
      }
    });
    assert_eq!(extract_response_status_tag(&nested_rej), "rejected:unavailable");
    assert_eq!(
      extract_response_status_tag(&endpoint_error_payload("r-err", "stale_page", false)),
      "err:stale_page"
    );

    assert_eq!(
      classify_invoke_result_response(200, &json!({ "resolved": true })),
      InvokeResultDisposition::Ok { resolved: true }
    );
    assert_eq!(
      classify_invoke_result_response(200, &json!({ "ok": true, "result": { "resolved": true } })),
      InvokeResultDisposition::Ok { resolved: true }
    );
    assert_eq!(
      classify_invoke_result_response(200, &json!({ "resolved": false })),
      InvokeResultDisposition::Ok { resolved: false }
    );
    assert!(matches!(
      classify_invoke_result_response(503, &json!({ "error": "down" })),
      InvokeResultDisposition::Retryable(_)
    ));
    assert!(matches!(
      classify_invoke_result_response(429, &json!({})),
      InvokeResultDisposition::Retryable(_)
    ));
    assert!(matches!(
      classify_invoke_result_response(401, &json!({})),
      InvokeResultDisposition::Fatal(_)
    ));
    assert!(matches!(
      classify_invoke_result_response(400, &json!({})),
      InvokeResultDisposition::Rejected(_)
    ));
    assert!(matches!(
      classify_invoke_result_response(200, &json!({ "ok": false, "error": "bad" })),
      InvokeResultDisposition::Rejected(_)
    ));

    // Verify ambiguous_ops outlives > 64 op_cache evictions and clears on retire
    let mut cache: HashMap<String, Value> = HashMap::new();
    let mut order: VecDeque<String> = VecDeque::new();
    let mut ambig: HashMap<String, HashSet<String>> = HashMap::new();
    ambig.entry("bind-1".to_string()).or_default().insert("op-mut".to_string());
    for i in 0..80 {
      let k = format!("bind-1:read-{i}");
      if order.len() >= MAX_OP_CACHE {
        if let Some(old) = order.pop_front() {
          cache.remove(&old);
        }
      }
      order.push_back(k.clone());
      cache.insert(k, json!({ "n": i }));
    }
    assert!(ambig.get("bind-1").is_some_and(|s| s.contains("op-mut")));
    ambig.remove("bind-1");
    assert!(!ambig.contains_key("bind-1"));
  }

  #[test]
  fn parity_capabilities_cdp_plans_and_receipt_annotations_work() {
    let inv = host_inventory_and_caps();
    assert_eq!(inv["visual_capture"]["contract_version"], 1);
    assert_eq!(inv["trusted_input"]["contract_version"], 1);
    assert_eq!(inv["trusted_input"]["dom_fallback"], true);
    assert_eq!(activity_kind("capture"), "read");
    assert_eq!(activity_kind("captureScreenshot"), "read");

    assert_eq!(
      extract_native_cdp_input_plan(&json!({"kind": "clickAt", "point": {"x": 120.5, "y": 42.0}})),
      Some(NativeCdpInputPlan::ClickAt { x: 120.5, y: 42.0 })
    );
    assert_eq!(
      extract_native_cdp_input_plan(&json!({"kind": "hover", "point": {"x": 10, "y": 20}})),
      Some(NativeCdpInputPlan::Hover { x: 10.0, y: 20.0 })
    );
    assert_eq!(
      extract_native_cdp_input_plan(&json!({
        "kind": "scrollAt",
        "point": {"x": 300, "y": 400},
        "deltaY": 240
      })),
      Some(NativeCdpInputPlan::ScrollAt {
        x: 300.0,
        y: 400.0,
        delta_x: 0.0,
        delta_y: 240.0
      })
    );
    assert_eq!(
      extract_native_cdp_input_plan(&json!({"kind": "press", "key": "Enter"})),
      Some(NativeCdpInputPlan::Press {
        key: "Enter".into()
      })
    );
    // Element-targeted press must fall through to DOM driver for staleRef validation.
    assert!(extract_native_cdp_input_plan(&json!({
      "kind": "press",
      "target": {"kind": "element", "element": {"ref": "el_1"}},
      "key": "Enter"
    }))
    .is_none());
    // Negative coordinates are rejected.
    assert!(
      extract_native_cdp_input_plan(&json!({"kind": "clickAt", "point": {"x": -5, "y": 10}}))
        .is_none()
    );

    assert!(wants_observation_screenshot(
      &json!({"kind": "observe", "includeScreenshot": true}),
      &Value::Null
    ));
    assert!(wants_observation_screenshot(
      &json!({"kind": "click"}),
      &json!({"scope": "viewport", "screenshot": true})
    ));
    assert!(!wants_observation_screenshot(
      &json!({"kind": "observe"}),
      &Value::Null
    ));

    let mut rcpt = json!({"kind": "clicked"});
    annotate_action_receipt(&mut rcpt, "clickAt", true, "cdp");
    assert_eq!(rcpt["inputParity"]["isTrusted"], true);
    assert_eq!(rcpt["inputParity"]["inputMode"], "cdp");

    let mut obs_rcpt = json!({"kind": "observed"});
    annotate_action_receipt(&mut obs_rcpt, "observe", false, "dom_fallback");
    assert!(obs_rcpt.get("inputParity").is_none());
  }
}
