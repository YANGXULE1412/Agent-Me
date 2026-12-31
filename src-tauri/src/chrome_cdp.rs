//! Native Chrome DevTools Protocol (CDP) engine for desktop browser automation.
//!
//! Provides:
//! - Cross-platform browser binary auto-detection (`discover_chrome_binaries`)
//! - Two secure connection modes:
//!   1. Managed isolated profile per `account_key` (`launch_managed_chrome`)
//!   2. Loopback-only attach to an existing Chrome debug port (`attach_local_chrome`)
//! - Async CDP client (`ChromeCdpClient`) with JSON-RPC 2.0 request-id matching & timeouts
//! - Trusted kernel-level input events (`isTrusted: true`), screenshots, AXTree compaction,
//!   and local file input upload
//! - `ChromeCdpPool` session lifecycle manager and bounded secret-redacting action trace buffer

#![allow(dead_code)]

use crate::storage::now_ms;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use url::Url;

/// Default maximum number of entries kept in the action trace ring buffer.
pub const DEFAULT_TRACE_CAPACITY: usize = 200;
/// Default maximum screenshot payload size in bytes (4 MiB).
pub const DEFAULT_SCREENSHOT_MAX_BYTES: usize = 4 * 1024 * 1024;
/// Hard upper bound for screenshot payload size in bytes (10 MiB).
pub const HARD_MAX_SCREENSHOT_BYTES: usize = 10 * 1024 * 1024;
/// Default JPEG compression quality.
pub const DEFAULT_SCREENSHOT_QUALITY: u8 = 80;
/// Default maximum number of nodes returned by `get_ax_tree_summary`.
pub const DEFAULT_AX_MAX_NODES: usize = 120;
/// Hard upper bound on nodes returned by `get_ax_tree_summary`.
pub const HARD_MAX_AX_NODES: usize = 500;
/// Default maximum characters for AXTree node `name` field.
pub const DEFAULT_AX_MAX_NAME_CHARS: usize = 120;
/// Default maximum characters for AXTree node `value` field.
pub const DEFAULT_AX_MAX_VALUE_CHARS: usize = 160;
/// Default CDP command timeout in milliseconds.
#[cfg(desktop)]
const DEFAULT_CDP_TIMEOUT_MS: u64 = 15_000;
/// Default managed Chrome launch timeout in milliseconds.
#[cfg(desktop)]
const DEFAULT_STARTUP_TIMEOUT_MS: u64 = 15_000;
/// Minimum allowed attach debug port (reject privileged system ports).
pub const MIN_ATTACH_PORT: u16 = 1024;
/// Maximum files permitted in a single `DOM.setFileInputFiles` call.
const MAX_UPLOAD_FILES: usize = 50;
/// Maximum length for trace error strings.
const MAX_TRACE_ERROR_CHARS: usize = 240;
/// Maximum length for trace target strings.
const MAX_TRACE_TARGET_CHARS: usize = 160;
/// Maximum length for custom binary paths.
const MAX_BINARY_PATH_CHARS: usize = 1024;
/// Maximum length for `account_key` identifiers.
const MAX_ACCOUNT_KEY_CHARS: usize = 128;

// ---------------------------------------------------------------------------
// Shared types (available on desktop and mobile)
// ---------------------------------------------------------------------------

/// Supported Chromium-family browser kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChromeBrowserKind {
  Chrome,
  Edge,
  Brave,
  Chromium,
  Custom,
}

/// Discovered local browser executable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeBinaryInfo {
  pub kind: ChromeBrowserKind,
  pub name: String,
  pub path: String,
}

/// How a CDP session was established.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChromeSessionMode {
  Managed { account_key: String },
  Attached,
}

/// Public metadata describing an active session in [`ChromeCdpPool`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeSessionInfo {
  pub session_id: String,
  pub mode: ChromeSessionMode,
  pub endpoint: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub proxy_redacted: Option<String>,
  pub headless: bool,
  pub created_at_ms: u64,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target_id: Option<String>,
}

/// Configuration for launching a managed isolated Chrome instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedChromeConfig {
  pub account_key: String,
  pub profile_dir: PathBuf,
  #[serde(default)]
  pub binary_path: Option<String>,
  #[serde(default)]
  pub proxy_url: Option<String>,
  #[serde(default)]
  pub headless: bool,
  #[serde(default)]
  pub start_url: Option<String>,
  #[serde(default)]
  pub window_width: Option<u32>,
  #[serde(default)]
  pub window_height: Option<u32>,
  #[serde(default)]
  pub startup_timeout_ms: Option<u64>,
}

/// Target descriptor returned by Chrome's `/json/list` or `/json/new`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeTargetInfo {
  pub id: String,
  #[serde(rename = "type", default)]
  pub target_type: String,
  #[serde(default)]
  pub title: String,
  #[serde(default)]
  pub url: String,
  #[serde(rename = "webSocketDebuggerUrl", default)]
  pub web_socket_debugger_url: Option<String>,
}

/// Screenshot output format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotFormat {
  Png,
  #[default]
  Jpeg,
}

/// Options for [`ChromeCdpClient::capture_screenshot`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotOptions {
  #[serde(default)]
  pub format: ScreenshotFormat,
  #[serde(default)]
  pub quality: Option<u8>,
  #[serde(default)]
  pub max_bytes: Option<usize>,
  #[serde(default = "default_true")]
  pub from_surface: bool,
}

fn default_true() -> bool {
  true
}

impl Default for ScreenshotOptions {
  fn default() -> Self {
    Self {
      format: ScreenshotFormat::Jpeg,
      quality: Some(DEFAULT_SCREENSHOT_QUALITY),
      max_bytes: Some(DEFAULT_SCREENSHOT_MAX_BYTES),
      from_surface: true,
    }
  }
}

/// Captured screenshot returned by CDP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotResult {
  pub format: ScreenshotFormat,
  pub data_base64: String,
  pub byte_len: usize,
}

/// Mouse button for trusted `Input.dispatchMouseEvent` actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
  #[default]
  Left,
  Right,
  Middle,
}

impl MouseButton {
  pub fn cdp_name(self) -> &'static str {
    match self {
      Self::Left => "left",
      Self::Right => "right",
      Self::Middle => "middle",
    }
  }

  pub fn cdp_mask(self) -> u8 {
    match self {
      Self::Left => 1,
      Self::Right => 2,
      Self::Middle => 4,
    }
  }
}

/// Compact representation of a single node from `Accessibility.getFullAXTree`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxNodeSummary {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub backend_dom_node_id: Option<i64>,
  pub role: String,
  pub name: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub value: Option<String>,
  pub disabled: bool,
  pub focused: bool,
  pub interactive: bool,
}

/// AI-friendly bounded summary of a page's accessibility tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AxTreeSummary {
  pub total_nodes: usize,
  pub returned_nodes: usize,
  pub truncated: bool,
  pub nodes: Vec<AxNodeSummary>,
}

/// Sanitized record of a single CDP action for auditing and diagnostics.
///
/// Never stores cookies, passwords, auth headers, or raw typed secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeActionTraceEntry {
  pub timestamp_ms: u64,
  pub session_id: String,
  pub action: String,
  pub target: String,
  pub is_trusted: bool,
  pub ok: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
  pub duration_ms: u64,
}

/// Bounded FIFO ring buffer holding recent [`ChromeActionTraceEntry`] items.
#[derive(Debug, Clone)]
pub struct ChromeActionTraceBuffer {
  capacity: usize,
  entries: VecDeque<ChromeActionTraceEntry>,
}

impl Default for ChromeActionTraceBuffer {
  fn default() -> Self {
    Self::new(DEFAULT_TRACE_CAPACITY)
  }
}

impl ChromeActionTraceBuffer {
  pub fn new(capacity: usize) -> Self {
    Self {
      capacity: capacity.max(1),
      entries: VecDeque::new(),
    }
  }

  pub fn capacity(&self) -> usize {
    self.capacity
  }

  pub fn len(&self) -> usize {
    self.entries.len()
  }

  pub fn is_empty(&self) -> bool {
    self.entries.is_empty()
  }

  pub fn push(&mut self, entry: ChromeActionTraceEntry) {
    if self.entries.len() >= self.capacity {
      let excess = self.entries.len() + 1 - self.capacity;
      for _ in 0..excess {
        self.entries.pop_front();
      }
    }
    self.entries.push_back(entry);
  }

  /// Return up to `limit` most recent entries (oldest-to-newest within that tail).
  pub fn recent(&self, limit: usize) -> Vec<ChromeActionTraceEntry> {
    if limit == 0 {
      return Vec::new();
    }
    let skip = self.entries.len().saturating_sub(limit);
    self.entries.iter().skip(skip).cloned().collect()
  }

  pub fn clear(&mut self) {
    self.entries.clear();
  }
}

// ---------------------------------------------------------------------------
// Pure validation, sanitization & redaction helpers
// ---------------------------------------------------------------------------

fn has_control_chars(s: &str) -> bool {
  s.chars().any(|c| c.is_control())
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
  if max_chars == 0 {
    return String::new();
  }
  let mut iter = s.chars();
  let mut out = String::new();
  for _ in 0..max_chars {
    match iter.next() {
      Some(ch) => out.push(ch),
      None => return out,
    }
  }
  if iter.next().is_some() {
    out.push('…');
  }
  out
}

fn is_loopback_host(host: &str) -> bool {
  let trimmed = host.trim();
  let unbracketed = trimmed
    .strip_prefix('[')
    .and_then(|s| s.strip_suffix(']'))
    .unwrap_or(trimmed);
  matches!(
    unbracketed.to_ascii_lowercase().as_str(),
    "127.0.0.1" | "localhost" | "::1"
  )
}

/// Sanitize an `account_key` so it can safely name a session and profile directory.
pub fn sanitize_account_key(raw: &str) -> Result<String, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("account_key 不能为空".to_string());
  }
  if has_control_chars(trimmed) {
    return Err("account_key 包含非法控制字符".to_string());
  }
  if trimmed.chars().count() > MAX_ACCOUNT_KEY_CHARS {
    return Err(format!("account_key 长度超过限制（{MAX_ACCOUNT_KEY_CHARS}）"));
  }
  if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
    return Err("account_key 不允许包含路径分隔符或 ..".to_string());
  }
  if !trimmed
    .chars()
    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
  {
    return Err("account_key 仅支持 ASCII 字母、数字及 . _ -".to_string());
  }
  Ok(trimmed.to_string())
}

/// Official Muse web entry URL (default landing page & extension install guide).
pub const MUSE_OFFICIAL_EXTENSION_URL: &str = "https://muse.ai/";
/// Subdirectory under a Chrome profile storing safely synced unpacked extensions.
const SYNCED_EXTENSIONS_DIR_NAME: &str = "maam-synced-extensions";
/// Subdirectory under `base_dir` storing per-account real Chrome profiles.
const ACCOUNT_PROFILES_DIR_NAME: &str = "chrome-profiles";
/// Maximum size accepted for a Chrome extension `manifest.json` file (512 KiB).
const MAX_EXTENSION_MANIFEST_BYTES: u64 = 512 * 1024;
/// Maximum number of files copied when syncing a Muse extension from a template profile.
const MAX_SYNCED_EXT_FILES: usize = 2_000;
/// Maximum total bytes copied when syncing a Muse extension from a template profile (50 MiB).
const MAX_SYNCED_EXT_BYTES: u64 = 50 * 1024 * 1024;

/// Metadata for an installed or synced Chromium extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledExtensionInfo {
  pub id: String,
  pub name: String,
  pub version: String,
  pub path: String,
}

/// Summary of a per-account real Chrome profile directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountChromeProfileSummary {
  pub account_key: String,
  pub profile_dir: String,
  pub running: bool,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub muse_extension: Option<InstalledExtensionInfo>,
}

/// Derive a deterministic isolated profile directory for an account key.
pub fn resolve_managed_profile_dir(base_dir: &Path, account_key: &str) -> Result<PathBuf, String> {
  let safe = sanitize_account_key(account_key)?;
  Ok(base_dir.join(format!("profile-{safe}")))
}

/// Derive the default per-account real Chrome profile directory:
/// `<base_dir>/chrome-profiles/<sanitized_key>`.
pub fn resolve_account_chrome_profile_dir(
  base_dir: &Path,
  account_key: &str,
) -> Result<PathBuf, String> {
  let safe = sanitize_account_key(account_key)?;
  Ok(base_dir.join(ACCOUNT_PROFILES_DIR_NAME).join(safe))
}

fn sanitize_extension_id(raw: &str) -> Result<String, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() || trimmed.len() > 128 || has_control_chars(trimmed) {
    return Err("扩展 ID 无效".to_string());
  }
  if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
    return Err("扩展 ID 包含非法路径字符".to_string());
  }
  if !trimmed
    .chars()
    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
  {
    return Err("扩展 ID 包含非法字符".to_string());
  }
  Ok(trimmed.to_string())
}

fn is_symlink_path(path: &Path) -> bool {
  std::fs::symlink_metadata(path)
    .map(|m| m.file_type().is_symlink())
    .unwrap_or(false)
}

fn compare_ext_versions(a: &str, b: &str) -> std::cmp::Ordering {
  let parse_parts = |v: &str| -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
      .filter(|s| !s.is_empty())
      .filter_map(|s| s.parse::<u64>().ok())
      .collect()
  };
  let pa = parse_parts(a);
  let pb = parse_parts(b);
  for i in 0..pa.len().max(pb.len()) {
    let va = pa.get(i).copied().unwrap_or(0);
    let vb = pb.get(i).copied().unwrap_or(0);
    match va.cmp(&vb) {
      std::cmp::Ordering::Equal => continue,
      other => return other,
    }
  }
  a.cmp(b)
}

fn string_references_muse_domain(s: &str) -> bool {
  let lower = s.to_ascii_lowercase();
  lower.contains("://muse.ai")
    || lower.contains("://*.muse.ai")
    || lower.contains(".muse.ai/")
    || lower.ends_with(".muse.ai")
    || lower == "muse.ai"
    || lower.starts_with("muse.ai/")
}

fn string_has_muse_word(s: &str) -> bool {
  s.split(|c: char| !c.is_ascii_alphanumeric())
    .any(|w| w.eq_ignore_ascii_case("muse"))
}

fn is_official_muse_manifest(manifest: &Value) -> bool {
  for key in ["host_permissions", "permissions"] {
    if let Some(arr) = manifest.get(key).and_then(|v| v.as_array()) {
      if arr
        .iter()
        .filter_map(|v| v.as_str())
        .any(string_references_muse_domain)
      {
        return true;
      }
    }
  }
  if let Some(scripts) = manifest.get("content_scripts").and_then(|v| v.as_array()) {
    for script in scripts {
      if let Some(matches) = script.get("matches").and_then(|v| v.as_array()) {
        if matches
          .iter()
          .filter_map(|v| v.as_str())
          .any(string_references_muse_domain)
        {
          return true;
        }
      }
    }
  }
  if let Some(matches) = manifest
    .get("externally_connectable")
    .and_then(|v| v.get("matches"))
    .and_then(|v| v.as_array())
  {
    if matches
      .iter()
      .filter_map(|v| v.as_str())
      .any(string_references_muse_domain)
    {
      return true;
    }
  }
  if let Some(homepage) = manifest.get("homepage_url").and_then(|v| v.as_str()) {
    if string_references_muse_domain(homepage) {
      return true;
    }
  }
  for key in ["name", "short_name"] {
    if let Some(val) = manifest.get(key).and_then(|v| v.as_str()) {
      if !val.starts_with("__MSG_") && string_has_muse_word(val) {
        return true;
      }
    }
  }
  false
}

fn read_muse_extension_manifest(ext_id: &str, ext_dir: &Path) -> Option<InstalledExtensionInfo> {
  if is_symlink_path(ext_dir) {
    return None;
  }
  let manifest_path = ext_dir.join("manifest.json");
  let meta = std::fs::symlink_metadata(&manifest_path).ok()?;
  if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_EXTENSION_MANIFEST_BYTES {
    return None;
  }
  let raw = std::fs::read_to_string(&manifest_path).ok()?;
  let parsed: Value = serde_json::from_str(&raw).ok()?;
  if !is_official_muse_manifest(&parsed) {
    return None;
  }
  let raw_name = parsed
    .get("name")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("");
  let short_name = parsed
    .get("short_name")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("");
  let name = if !raw_name.is_empty() && !raw_name.starts_with("__MSG_") {
    raw_name.to_string()
  } else if !short_name.is_empty() && !short_name.starts_with("__MSG_") {
    short_name.to_string()
  } else {
    format!("Muse Extension ({ext_id})")
  };
  let version = parsed
    .get("version")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("0.0.0")
    .to_string();
  Some(InstalledExtensionInfo {
    id: ext_id.to_string(),
    name: truncate_chars(&name, 120),
    version: truncate_chars(&version, 48),
    path: ext_dir.to_string_lossy().to_string(),
  })
}

fn scan_store_muse_extensions(profile_dir: &Path) -> Vec<InstalledExtensionInfo> {
  let mut results = Vec::new();
  let root = profile_dir.join("Default").join("Extensions");
  if is_symlink_path(&root) {
    return results;
  }
  let Ok(ext_entries) = std::fs::read_dir(&root) else {
    return results;
  };
  for ext_entry in ext_entries.flatten() {
    let ext_path = ext_entry.path();
    if is_symlink_path(&ext_path) || !ext_path.is_dir() {
      continue;
    }
    let Some(ext_id_raw) = ext_entry.file_name().to_str().map(str::to_string) else {
      continue;
    };
    let Ok(ext_id) = sanitize_extension_id(&ext_id_raw) else {
      continue;
    };
    let Ok(ver_entries) = std::fs::read_dir(&ext_path) else {
      continue;
    };
    for ver_entry in ver_entries.flatten() {
      let ver_path = ver_entry.path();
      if is_symlink_path(&ver_path) || !ver_path.is_dir() {
        continue;
      }
      if let Some(info) = read_muse_extension_manifest(&ext_id, &ver_path) {
        results.push(info);
      }
    }
  }
  results
}

fn scan_synced_muse_extensions(profile_dir: &Path) -> Vec<InstalledExtensionInfo> {
  let mut results = Vec::new();
  let root = profile_dir.join(SYNCED_EXTENSIONS_DIR_NAME);
  if is_symlink_path(&root) {
    return results;
  }
  let Ok(entries) = std::fs::read_dir(&root) else {
    return results;
  };
  for entry in entries.flatten() {
    let path = entry.path();
    if is_symlink_path(&path) || !path.is_dir() {
      continue;
    }
    let Some(ext_id_raw) = entry.file_name().to_str().map(str::to_string) else {
      continue;
    };
    let Ok(ext_id) = sanitize_extension_id(&ext_id_raw) else {
      continue;
    };
    if let Some(info) = read_muse_extension_manifest(&ext_id, &path) {
      results.push(info);
    }
  }
  results
}

fn pick_latest_extension(candidates: Vec<(bool, InstalledExtensionInfo)>) -> Option<InstalledExtensionInfo> {
  candidates
    .into_iter()
    .max_by(|(a_store, a), (b_store, b)| {
      compare_ext_versions(&a.version, &b.version)
        .then_with(|| a_store.cmp(b_store))
        .then_with(|| a.id.cmp(&b.id))
    })
    .map(|(_, info)| info)
}

/// Detect the latest official Muse extension installed in a Chrome profile.
///
/// Scans both `<profile_dir>/Default/Extensions/*/*/manifest.json` and
/// `<profile_dir>/maam-synced-extensions/*/manifest.json`, rejecting symlinks.
pub fn detect_muse_extension_in_profile(profile_dir: &Path) -> Option<InstalledExtensionInfo> {
  let mut candidates = Vec::new();
  for ext in scan_store_muse_extensions(profile_dir) {
    candidates.push((true, ext));
  }
  for ext in scan_synced_muse_extensions(profile_dir) {
    candidates.push((false, ext));
  }
  pick_latest_extension(candidates)
}

/// Detect the latest Muse extension synced into `<profile_dir>/maam-synced-extensions`.
pub fn detect_synced_muse_extension(profile_dir: &Path) -> Option<InstalledExtensionInfo> {
  let candidates = scan_synced_muse_extensions(profile_dir)
    .into_iter()
    .map(|ext| (false, ext))
    .collect();
  pick_latest_extension(candidates)
}

fn copy_ext_dir_recursive(
  src_dir: &Path,
  dst_dir: &Path,
  file_count: &mut usize,
  total_bytes: &mut u64,
) -> Result<(), String> {
  std::fs::create_dir_all(dst_dir).map_err(|e| format!("创建扩展目录失败：{e}"))?;
  let entries = std::fs::read_dir(src_dir).map_err(|e| format!("读取扩展目录失败：{e}"))?;
  for entry in entries {
    let entry = entry.map_err(|e| format!("遍历扩展文件失败：{e}"))?;
    let name = entry.file_name();
    let name_str = name.to_string_lossy();
    // Skip Chrome Web Store signature metadata which breaks unpacked `--load-extension`.
    if name_str == "_metadata" {
      continue;
    }
    if name_str.contains("..") || name_str.contains('/') || name_str.contains('\\') {
      return Err("扩展目录包含非法文件名".to_string());
    }
    let src_path = entry.path();
    let meta = std::fs::symlink_metadata(&src_path)
      .map_err(|e| format!("读取扩展文件属性失败：{e}"))?;
    if meta.file_type().is_symlink() {
      return Err(format!("出于安全考虑，拒绝同步包含符号链接的扩展文件：{name_str}"));
    }
    let dst_path = dst_dir.join(&name);
    if meta.is_dir() {
      copy_ext_dir_recursive(&src_path, &dst_path, file_count, total_bytes)?;
    } else if meta.is_file() {
      *file_count += 1;
      if *file_count > MAX_SYNCED_EXT_FILES {
        return Err(format!("扩展文件数量超过上限（{MAX_SYNCED_EXT_FILES}）"));
      }
      *total_bytes = total_bytes.saturating_add(meta.len());
      if *total_bytes > MAX_SYNCED_EXT_BYTES {
        return Err("扩展总大小超过上限（50 MiB）".to_string());
      }
      std::fs::copy(&src_path, &dst_path)
        .map_err(|e| format!("复制扩展文件失败（{name_str}）：{e}"))?;
    }
  }
  Ok(())
}

/// Safely copy the detected official Muse extension from `source_profile_dir` into
/// `<target_profile_dir>/maam-synced-extensions/<ext_id>`.
///
/// Rejects path traversal and symlinks, skips `_metadata`, and writes via a staging
/// directory so partially copied extensions are never left behind.
pub fn sync_muse_extension_from_template(
  source_profile_dir: &Path,
  target_profile_dir: &Path,
) -> Result<InstalledExtensionInfo, String> {
  if !source_profile_dir.exists() || !source_profile_dir.is_dir() {
    return Err("源 Chrome Profile 目录不存在".to_string());
  }
  if is_symlink_path(source_profile_dir) {
    return Err("拒绝从符号链接 Profile 目录同步扩展".to_string());
  }
  let ext = detect_muse_extension_in_profile(source_profile_dir)
    .ok_or_else(|| "源 Chrome Profile 中未检测到官方 Muse 扩展".to_string())?;
  let safe_id = sanitize_extension_id(&ext.id)?;

  let canon_source_root = std::fs::canonicalize(source_profile_dir)
    .map_err(|e| format!("解析源 Profile 路径失败：{e}"))?;
  let raw_src_ext_dir = PathBuf::from(&ext.path);
  if is_symlink_path(&raw_src_ext_dir) {
    return Err("拒绝同步符号链接扩展目录".to_string());
  }
  let canon_src_ext_dir = std::fs::canonicalize(&raw_src_ext_dir)
    .map_err(|e| format!("解析源扩展路径失败：{e}"))?;
  if !canon_src_ext_dir.starts_with(&canon_source_root) {
    return Err("源扩展路径越界，已拒绝同步".to_string());
  }

  let synced_root = target_profile_dir.join(SYNCED_EXTENSIONS_DIR_NAME);
  std::fs::create_dir_all(&synced_root)
    .map_err(|e| format!("创建目标扩展缓存目录失败：{e}"))?;
  if is_symlink_path(&synced_root) {
    return Err("目标扩展缓存目录不允许为符号链接".to_string());
  }
  let canon_synced_root = std::fs::canonicalize(&synced_root)
    .map_err(|e| format!("解析目标扩展缓存目录失败：{e}"))?;
  let final_dir = canon_synced_root.join(&safe_id);
  if !final_dir.starts_with(&canon_synced_root) {
    return Err("目标扩展路径越界，已拒绝同步".to_string());
  }

  let staging_dir = canon_synced_root.join(format!(".tmp-{safe_id}-{}", uuid::Uuid::new_v4()));
  let mut file_count = 0usize;
  let mut total_bytes = 0u64;
  if let Err(err) = copy_ext_dir_recursive(&canon_src_ext_dir, &staging_dir, &mut file_count, &mut total_bytes) {
    let _ = std::fs::remove_dir_all(&staging_dir);
    return Err(err);
  }
  if !staging_dir.join("manifest.json").is_file() {
    let _ = std::fs::remove_dir_all(&staging_dir);
    return Err("同步后的扩展缺少 manifest.json".to_string());
  }

  if final_dir.exists() {
    std::fs::remove_dir_all(&final_dir)
      .map_err(|e| {
        let _ = std::fs::remove_dir_all(&staging_dir);
        format!("清理旧版同步扩展失败：{e}")
      })?;
  }
  std::fs::rename(&staging_dir, &final_dir).map_err(|e| {
    let _ = std::fs::remove_dir_all(&staging_dir);
    format!("提交同步扩展目录失败：{e}")
  })?;

  Ok(InstalledExtensionInfo {
    id: safe_id,
    name: ext.name,
    version: ext.version,
    path: final_dir.to_string_lossy().to_string(),
  })
}

/// Build validated command-line args for a visible per-account real Chrome profile.
///
/// Never passes `--headless` or `--disable-extensions`. Defaults `start_url` to
/// [`MUSE_OFFICIAL_EXTENSION_URL`] and appends `--load-extension=<dirs>` when provided.
pub fn build_account_chrome_launch_args(
  port: u16,
  profile_dir: &Path,
  proxy_url: Option<&str>,
  start_url: Option<&str>,
  extension_dirs: &[PathBuf],
) -> Result<Vec<String>, String> {
  let landing = match start_url.map(str::trim).filter(|s| !s.is_empty()) {
    Some(u) => u,
    None => MUSE_OFFICIAL_EXTENSION_URL,
  };
  let mut args = build_managed_chrome_args(
    port,
    profile_dir,
    proxy_url,
    false,
    1280,
    860,
    Some(landing),
  )?;
  if !extension_dirs.is_empty() {
    let mut joined = Vec::with_capacity(extension_dirs.len());
    for dir in extension_dirs {
      let s = dir
        .to_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "扩展目录路径必须是有效的 UTF-8".to_string())?;
      if has_control_chars(s) || s.contains(',') {
        return Err("扩展目录路径包含非法控制字符或逗号".to_string());
      }
      if !dir.is_dir() || !dir.join("manifest.json").is_file() {
        return Err(format!("扩展目录无效或缺少 manifest.json：{s}"));
      }
      joined.push(s.to_string());
    }
    let ext_flag = format!("--load-extension={}", joined.join(","));
    // Keep the landing URL as the final positional argument.
    let insert_at = args.len().saturating_sub(1);
    args.insert(insert_at, ext_flag);
  }
  Ok(args)
}

fn probe_profile_running_via_devtools_port(profile_dir: &Path) -> bool {
  let port_file = profile_dir.join("DevToolsActivePort");
  let Ok(raw) = std::fs::read_to_string(port_file) else {
    return false;
  };
  let Some(port) = raw.lines().next().and_then(|l| l.trim().parse::<u16>().ok()) else {
    return false;
  };
  if port < MIN_ATTACH_PORT {
    return false;
  }
  let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
  std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(50)).is_ok()
}

/// List per-account real Chrome profiles under `<base_dir>/chrome-profiles/*`.
pub fn list_account_chrome_profiles(base_dir: &Path) -> Vec<AccountChromeProfileSummary> {
  let root = base_dir.join(ACCOUNT_PROFILES_DIR_NAME);
  let Ok(entries) = std::fs::read_dir(&root) else {
    return Vec::new();
  };
  let mut profiles = Vec::new();
  for entry in entries.flatten() {
    let path = entry.path();
    if is_symlink_path(&path) || !path.is_dir() {
      continue;
    }
    let Some(name) = entry.file_name().to_str().map(str::to_string) else {
      continue;
    };
    let Ok(account_key) = sanitize_account_key(&name) else {
      continue;
    };
    let running = probe_profile_running_via_devtools_port(&path);
    let muse_extension = detect_muse_extension_in_profile(&path);
    profiles.push(AccountChromeProfileSummary {
      account_key,
      profile_dir: path.to_string_lossy().to_string(),
      running,
      muse_extension,
    });
  }
  profiles.sort_by(|a, b| a.account_key.cmp(&b.account_key));
  profiles
}

/// Validate a user-provided custom Chrome/Edge/Brave binary path.
pub fn validate_custom_binary_path(raw: &str) -> Result<PathBuf, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("自定义浏览器路径不能为空".to_string());
  }
  if has_control_chars(trimmed) {
    return Err("自定义浏览器路径包含非法控制字符".to_string());
  }
  if trimmed.chars().count() > MAX_BINARY_PATH_CHARS {
    return Err("自定义浏览器路径过长".to_string());
  }
  if trimmed.starts_with('-') {
    return Err("自定义浏览器路径不能以 '-' 开头".to_string());
  }
  let path = PathBuf::from(trimmed);
  if !path.exists() {
    return Err(format!("自定义浏览器路径不存在：{trimmed}"));
  }
  if !path.is_file() {
    return Err(format!("自定义浏览器路径不是有效文件：{trimmed}"));
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&path)
      .map_err(|e| format!("无法读取浏览器文件属性：{e}"))?
      .permissions()
      .mode();
    if mode & 0o111 == 0 {
      return Err(format!("自定义浏览器文件不可执行：{trimmed}"));
    }
  }
  Ok(path)
}

/// Validate and normalize an optional proxy URL for `--proxy-server=<proxy_url>`.
///
/// Only single-proxy `http`, `https`, `socks4`, and `socks5` URLs without embedded
/// credentials, query strings, fragments, or flag/rule separators are accepted.
pub fn validate_proxy_url(raw: Option<&str>) -> Result<Option<String>, String> {
  let Some(raw_str) = raw else {
    return Ok(None);
  };
  let trimmed = raw_str.trim();
  if trimmed.is_empty() {
    return Ok(None);
  }
  if has_control_chars(trimmed) {
    return Err("代理地址包含非法控制字符".to_string());
  }
  if trimmed
    .chars()
    .any(|c| c.is_whitespace() || matches!(c, ';' | ',' | '=' | '"' | '\'' | '\\'))
  {
    return Err("代理地址包含非法空白或分隔字符".to_string());
  }
  let parsed = Url::parse(trimmed).map_err(|_| "代理地址格式无效".to_string())?;
  let scheme = parsed.scheme().to_ascii_lowercase();
  if !matches!(scheme.as_str(), "http" | "https" | "socks4" | "socks5") {
    return Err(format!(
      "不支持的代理协议：{scheme}（仅支持 http、https、socks4、socks5）"
    ));
  }
  if !parsed.username().is_empty() || parsed.password().is_some() {
    return Err("代理地址不支持内嵌账号密码，请改用本机代理桥接".to_string());
  }
  if parsed.query().is_some() || parsed.fragment().is_some() {
    return Err("代理地址不允许包含查询参数或片段".to_string());
  }
  if parsed.path() != "" && parsed.path() != "/" {
    return Err("代理地址不允许包含路径".to_string());
  }
  let host = parsed
    .host_str()
    .filter(|h| !h.is_empty())
    .ok_or_else(|| "代理地址缺少主机名".to_string())?;
  let port_suffix = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
  Ok(Some(format!("{scheme}://{host}{port_suffix}")))
}

/// Format a proxy URL safely for logs and session metadata (never includes credentials).
pub fn redact_proxy_for_log(proxy_url: &str) -> String {
  match Url::parse(proxy_url.trim()) {
    Ok(parsed) => {
      let scheme = parsed.scheme().to_ascii_lowercase();
      match parsed.host_str() {
        Some(host) if !host.is_empty() => {
          let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
          format!("{scheme}://{host}{port}")
        }
        _ => "[redacted-proxy]".to_string(),
      }
    }
    Err(_) => "[redacted-proxy]".to_string(),
  }
}

/// Validate a navigation or startup URL (only `http`, `https`, or `about:blank`).
pub fn validate_navigation_url(raw: &str) -> Result<String, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("目标 URL 不能为空".to_string());
  }
  if has_control_chars(trimmed) {
    return Err("目标 URL 包含非法控制字符".to_string());
  }
  if trimmed.eq_ignore_ascii_case("about:blank") {
    return Ok("about:blank".to_string());
  }
  let parsed = Url::parse(trimmed).map_err(|_| "目标 URL 格式无效".to_string())?;
  let scheme = parsed.scheme().to_ascii_lowercase();
  if !matches!(scheme.as_str(), "http" | "https") {
    return Err(format!(
      "仅支持 http/https 或 about:blank 导航地址，当前为：{scheme}"
    ));
  }
  if parsed.host_str().is_none() {
    return Err("目标 URL 缺少有效主机名".to_string());
  }
  Ok(parsed.to_string())
}

/// Validate a loopback-only Chrome attach host and port.
///
/// Strictly allows `127.0.0.1`, `localhost`, or `::1` and ports `1024..=65535`.
pub fn validate_attach_endpoint(host: &str, port: u16) -> Result<String, String> {
  let trimmed = host.trim();
  if trimmed.is_empty() || has_control_chars(trimmed) {
    return Err("调试主机地址无效".to_string());
  }
  if !is_loopback_host(trimmed) {
    return Err(format!(
      "出于安全考虑，仅允许连接本机回环地址（127.0.0.1 / localhost / ::1），拒绝：{trimmed}"
    ));
  }
  if port < MIN_ATTACH_PORT {
    return Err(format!(
      "调试端口必须在 {MIN_ATTACH_PORT}..=65535 范围内，拒绝：{port}"
    ));
  }
  let unbracketed = trimmed
    .strip_prefix('[')
    .and_then(|s| s.strip_suffix(']'))
    .unwrap_or(trimmed);
  let canonical_host = match unbracketed.to_ascii_lowercase().as_str() {
    "127.0.0.1" => "127.0.0.1",
    "localhost" => "localhost",
    "::1" => "[::1]",
    _ => unreachable!("checked by is_loopback_host"),
  };
  Ok(format!("http://{canonical_host}:{port}"))
}

/// Validate a CDP WebSocket debugger URL to guarantee loopback-only attachment.
pub fn validate_cdp_ws_url(ws_url: &str) -> Result<Url, String> {
  let trimmed = ws_url.trim();
  if trimmed.is_empty() || has_control_chars(trimmed) {
    return Err("CDP WebSocket 地址无效".to_string());
  }
  let parsed = Url::parse(trimmed).map_err(|_| "CDP WebSocket 地址格式无效".to_string())?;
  if parsed.scheme() != "ws" {
    return Err(format!(
      "CDP WebSocket 仅支持本机 ws://，拒绝：{}",
      parsed.scheme()
    ));
  }
  if !parsed.username().is_empty() || parsed.password().is_some() {
    return Err("CDP WebSocket 地址不允许包含凭据".to_string());
  }
  let host = parsed
    .host_str()
    .ok_or_else(|| "CDP WebSocket 地址缺少主机名".to_string())?;
  if !is_loopback_host(host) {
    return Err(format!("拒绝连接非本机 CDP WebSocket：{host}"));
  }
  let port = parsed
    .port()
    .ok_or_else(|| "CDP WebSocket 地址缺少显式端口".to_string())?;
  if port < MIN_ATTACH_PORT {
    return Err(format!(
      "CDP WebSocket 端口必须在 {MIN_ATTACH_PORT}..=65535 范围内，拒绝：{port}"
    ));
  }
  Ok(parsed)
}

/// Validate a Chrome target ID for safe interpolation in `/json/activate/<id>` and `/json/close/<id>`.
pub fn validate_target_id(target_id: &str) -> Result<String, String> {
  let trimmed = target_id.trim();
  if trimmed.is_empty() || trimmed.len() > 128 || has_control_chars(trimmed) {
    return Err("目标标签页 ID 无效".to_string());
  }
  if !trimmed
    .chars()
    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
  {
    return Err("目标标签页 ID 包含非法字符".to_string());
  }
  Ok(trimmed.to_string())
}

/// Build validated command-line arguments for launching managed Chrome/Edge.
pub fn build_managed_chrome_args(
  port: u16,
  profile_dir: &Path,
  proxy_url: Option<&str>,
  headless: bool,
  window_width: u32,
  window_height: u32,
  start_url: Option<&str>,
) -> Result<Vec<String>, String> {
  if port < MIN_ATTACH_PORT {
    return Err(format!(
      "远程调试端口必须在 {MIN_ATTACH_PORT}..=65535 范围内，当前为：{port}"
    ));
  }
  let profile_str = profile_dir
    .to_str()
    .filter(|s| !s.trim().is_empty())
    .ok_or_else(|| "profile_dir 必须是有效的非空 UTF-8 路径".to_string())?;
  if has_control_chars(profile_str) {
    return Err("profile_dir 包含非法控制字符".to_string());
  }
  let sanitized_proxy = validate_proxy_url(proxy_url)?;
  let sanitized_url = match start_url {
    Some(u) if !u.trim().is_empty() => validate_navigation_url(u)?,
    _ => "about:blank".to_string(),
  };
  let w = window_width.clamp(320, 7680);
  let h = window_height.clamp(240, 4320);

  let mut args = vec![
    format!("--user-data-dir={profile_str}"),
    format!("--remote-debugging-port={port}"),
    "--remote-debugging-address=127.0.0.1".to_string(),
    "--no-first-run".to_string(),
    "--no-default-browser-check".to_string(),
    "--disable-default-apps".to_string(),
    "--disable-sync".to_string(),
    format!("--window-size={w},{h}"),
  ];
  if let Some(proxy) = sanitized_proxy {
    args.push(format!("--proxy-server={proxy}"));
  }
  if headless {
    args.push("--headless=new".to_string());
  }
  args.push(sanitized_url);
  Ok(args)
}

/// Strip URL credentials, path, query, and fragment so traces only retain origin.
pub fn sanitize_url_origin(raw: &str) -> String {
  let trimmed = raw.trim();
  if trimmed.eq_ignore_ascii_case("about:blank") {
    return "about:blank".to_string();
  }
  match Url::parse(trimmed) {
    Ok(parsed) => {
      let scheme = parsed.scheme().to_ascii_lowercase();
      if matches!(scheme.as_str(), "http" | "https" | "ws" | "wss") {
        if let Some(host) = parsed.host_str().filter(|h| !h.is_empty()) {
          let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
          return format!("{scheme}://{host}{port}");
        }
      }
      format!("{scheme}:[redacted]")
    }
    Err(_) => "[redacted-url]".to_string(),
  }
}

/// Redact likely secret values (cookies, passwords, bearer tokens, API keys) from trace text.
pub fn redact_trace_text(raw: &str, max_chars: usize) -> String {
  const SECRET_KEYS: &[&str] = &[
    "set-cookie",
    "cookie",
    "authorization",
    "bearer",
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "session_id",
    "sessionid",
    "access_token",
    "refresh_token",
    "credential",
    "jwt",
  ];

  // Replace control chars with spaces first to keep single-line trace entries.
  let cleaned: String = raw
    .chars()
    .map(|c| if c.is_control() { ' ' } else { c })
    .collect();
  let lower = cleaned.to_ascii_lowercase();

  // Quick check: if no sensitive keyword appears, just truncate.
  if !SECRET_KEYS.iter().any(|k| lower.contains(k)) {
    return truncate_chars(cleaned.trim(), max_chars);
  }

  // Redact `key=value` / `key: value` / `Bearer <val>` segments conservatively.
  let mut out = String::with_capacity(cleaned.len());
  let bytes = cleaned.as_bytes();
  let mut i = 0usize;
  while i < bytes.len() {
    let slice_lower = &lower[i..];
    let mut matched: Option<&str> = None;
    for key in SECRET_KEYS {
      if slice_lower.starts_with(key) {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let after = i + key.len();
        let next_ok = after >= bytes.len()
          || matches!(
            bytes[after],
            b'=' | b':' | b' ' | b'\t' | b'"' | b'\''
          );
        if prev_ok && next_ok {
          matched = Some(*key);
          break;
        }
      }
    }
    if let Some(key) = matched {
      // Emit key itself
      out.push_str(&cleaned[i..i + key.len()]);
      let mut j = i + key.len();
      // Preserve optional closing quote on JSON keys like "password": "abc"
      if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
        out.push(bytes[j] as char);
        j += 1;
      }
      while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
        out.push(bytes[j] as char);
        j += 1;
      }
      if key == "bearer" && j < bytes.len() && !matches!(bytes[j], b',' | b';' | b')' | b']' | b'}') {
        out.push_str("[REDACTED]");
        while j < bytes.len()
          && !matches!(bytes[j], b' ' | b'\t' | b',' | b';' | b')' | b']' | b'}' | b'"' | b'\'')
        {
          j += 1;
        }
        i = j;
        continue;
      }
      if j < bytes.len() && matches!(bytes[j], b'=' | b':') {
        out.push(bytes[j] as char);
        j += 1;
        while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
          out.push(bytes[j] as char);
          j += 1;
        }
        // Quoted value
        if j < bytes.len() && matches!(bytes[j], b'"' | b'\'') {
          let quote = bytes[j];
          j += 1;
          while j < bytes.len() && bytes[j] != quote {
            j += 1;
          }
          if j < bytes.len() {
            j += 1;
          }
          out.push_str("[REDACTED]");
          i = j;
          continue;
        }
        // For `Authorization: Bearer <token>` / `Basic <token>`, consume auth scheme too.
        if key == "authorization" {
          let scheme_start = j;
          let mut scheme_end = j;
          while scheme_end < bytes.len()
            && !matches!(bytes[scheme_end], b' ' | b'\t' | b',' | b';' | b')' | b']' | b'}')
          {
            scheme_end += 1;
          }
          let scheme = &lower[scheme_start..scheme_end];
          if matches!(scheme, "bearer" | "basic" | "digest" | "token") {
            out.push_str(&cleaned[scheme_start..scheme_end]);
            j = scheme_end;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
              out.push(bytes[j] as char);
              j += 1;
            }
          }
        }
        // Unquoted value until delimiter
        out.push_str("[REDACTED]");
        while j < bytes.len() && !matches!(bytes[j], b' ' | b'\t' | b',' | b';' | b')' | b']' | b'}')
        {
          j += 1;
        }
        i = j;
        continue;
      }
      i = j;
      continue;
    }
    let ch = cleaned[i..].chars().next().unwrap();
    out.push(ch);
    i += ch.len_utf8();
  }
  truncate_chars(out.trim(), max_chars)
}

/// Construct a sanitized [`ChromeActionTraceEntry`].
pub fn build_trace_entry(
  session_id: &str,
  action: &str,
  target: &str,
  is_trusted: bool,
  ok: bool,
  error: Option<&str>,
  duration_ms: u64,
) -> ChromeActionTraceEntry {
  ChromeActionTraceEntry {
    timestamp_ms: now_ms(),
    session_id: truncate_chars(session_id, 96),
    action: truncate_chars(action, 64),
    target: redact_trace_text(target, MAX_TRACE_TARGET_CHARS),
    is_trusted,
    ok,
    error: error.map(|e| redact_trace_text(e, MAX_TRACE_ERROR_CHARS)),
    duration_ms,
  }
}

// ---------------------------------------------------------------------------
// Pure CDP JSON-RPC command builders
// ---------------------------------------------------------------------------

pub fn build_navigate_cmd(url: &str) -> Result<(&'static str, Value), String> {
  let safe_url = validate_navigation_url(url)?;
  Ok(("Page.navigate", json!({ "url": safe_url })))
}

pub fn build_reload_cmd(ignore_cache: bool) -> (&'static str, Value) {
  ("Page.reload", json!({ "ignoreCache": ignore_cache }))
}

pub fn build_evaluate_js_cmd(
  expression: &str,
  return_by_value: bool,
  await_promise: bool,
) -> Result<(&'static str, Value), String> {
  if expression.trim().is_empty() {
    return Err("JS 表达式不能为空".to_string());
  }
  Ok((
    "Runtime.evaluate",
    json!({
      "expression": expression,
      "returnByValue": return_by_value,
      "awaitPromise": await_promise,
      "userGesture": true
    }),
  ))
}

pub fn build_capture_screenshot_cmd(
  opts: &ScreenshotOptions,
) -> Result<(&'static str, Value), String> {
  let max_bytes = opts
    .max_bytes
    .unwrap_or(DEFAULT_SCREENSHOT_MAX_BYTES)
    .clamp(1024, HARD_MAX_SCREENSHOT_BYTES);
  let _ = max_bytes; // validated during response decode as well
  let params = match opts.format {
    ScreenshotFormat::Png => json!({
      "format": "png",
      "fromSurface": opts.from_surface,
    }),
    ScreenshotFormat::Jpeg => {
      let quality = opts.quality.unwrap_or(DEFAULT_SCREENSHOT_QUALITY).clamp(1, 100);
      json!({
        "format": "jpeg",
        "quality": quality,
        "fromSurface": opts.from_surface,
      })
    }
  };
  Ok(("Page.captureScreenshot", params))
}

fn validate_coords(x: f64, y: f64) -> Result<(f64, f64), String> {
  if !x.is_finite() || !y.is_finite() {
    return Err("坐标值必须为有限数值".to_string());
  }
  if !(0.0..=100_000.0).contains(&x) || !(0.0..=100_000.0).contains(&y) {
    return Err(format!("坐标超出有效范围：({x}, {y})"));
  }
  Ok((x, y))
}

pub fn build_mouse_click_cmds(
  x: f64,
  y: f64,
  button: MouseButton,
  click_count: u8,
) -> Result<Vec<(&'static str, Value)>, String> {
  let (x, y) = validate_coords(x, y)?;
  let count = click_count.clamp(1, 3);
  let btn_name = button.cdp_name();
  let btn_mask = button.cdp_mask();
  let mut cmds = Vec::with_capacity((count as usize) * 2);
  for n in 1..=count {
    cmds.push((
      "Input.dispatchMouseEvent",
      json!({
        "type": "mousePressed",
        "x": x,
        "y": y,
        "button": btn_name,
        "buttons": btn_mask,
        "clickCount": n,
      }),
    ));
    cmds.push((
      "Input.dispatchMouseEvent",
      json!({
        "type": "mouseReleased",
        "x": x,
        "y": y,
        "button": btn_name,
        "buttons": 0,
        "clickCount": n,
      }),
    ));
  }
  Ok(cmds)
}

pub fn build_mouse_hover_cmd(x: f64, y: f64) -> Result<(&'static str, Value), String> {
  let (x, y) = validate_coords(x, y)?;
  Ok((
    "Input.dispatchMouseEvent",
    json!({
      "type": "mouseMoved",
      "x": x,
      "y": y,
      "button": "none",
      "buttons": 0,
    }),
  ))
}

pub fn build_mouse_scroll_cmd(
  x: f64,
  y: f64,
  delta_x: f64,
  delta_y: f64,
) -> Result<(&'static str, Value), String> {
  let (x, y) = validate_coords(x, y)?;
  if !delta_x.is_finite() || !delta_y.is_finite() {
    return Err("滚动增量必须为有限数值".to_string());
  }
  Ok((
    "Input.dispatchMouseEvent",
    json!({
      "type": "mouseWheel",
      "x": x,
      "y": y,
      "deltaX": delta_x,
      "deltaY": delta_y,
    }),
  ))
}

pub fn build_insert_text_cmd(text: &str) -> Result<(&'static str, Value), String> {
  if text.contains('\0') {
    return Err("输入文本不允许包含 NUL 字符".to_string());
  }
  Ok(("Input.insertText", json!({ "text": text })))
}

struct KeySpec {
  key: &'static str,
  code: &'static str,
  windows_virtual_key_code: u16,
  text: Option<&'static str>,
}

fn lookup_named_key(key: &str) -> Option<KeySpec> {
  match key {
    "Enter" | "Return" => Some(KeySpec {
      key: "Enter",
      code: "Enter",
      windows_virtual_key_code: 13,
      text: Some("\r"),
    }),
    "Tab" => Some(KeySpec {
      key: "Tab",
      code: "Tab",
      windows_virtual_key_code: 9,
      text: None,
    }),
    "Escape" | "Esc" => Some(KeySpec {
      key: "Escape",
      code: "Escape",
      windows_virtual_key_code: 27,
      text: None,
    }),
    "Backspace" => Some(KeySpec {
      key: "Backspace",
      code: "Backspace",
      windows_virtual_key_code: 8,
      text: None,
    }),
    "Delete" => Some(KeySpec {
      key: "Delete",
      code: "Delete",
      windows_virtual_key_code: 46,
      text: None,
    }),
    "Space" | " " => Some(KeySpec {
      key: " ",
      code: "Space",
      windows_virtual_key_code: 32,
      text: Some(" "),
    }),
    "ArrowUp" => Some(KeySpec {
      key: "ArrowUp",
      code: "ArrowUp",
      windows_virtual_key_code: 38,
      text: None,
    }),
    "ArrowDown" => Some(KeySpec {
      key: "ArrowDown",
      code: "ArrowDown",
      windows_virtual_key_code: 40,
      text: None,
    }),
    "ArrowLeft" => Some(KeySpec {
      key: "ArrowLeft",
      code: "ArrowLeft",
      windows_virtual_key_code: 37,
      text: None,
    }),
    "ArrowRight" => Some(KeySpec {
      key: "ArrowRight",
      code: "ArrowRight",
      windows_virtual_key_code: 39,
      text: None,
    }),
    "Home" => Some(KeySpec {
      key: "Home",
      code: "Home",
      windows_virtual_key_code: 36,
      text: None,
    }),
    "End" => Some(KeySpec {
      key: "End",
      code: "End",
      windows_virtual_key_code: 35,
      text: None,
    }),
    "PageUp" => Some(KeySpec {
      key: "PageUp",
      code: "PageUp",
      windows_virtual_key_code: 33,
      text: None,
    }),
    "PageDown" => Some(KeySpec {
      key: "PageDown",
      code: "PageDown",
      windows_virtual_key_code: 34,
      text: None,
    }),
    _ => None,
  }
}

/// Build `Input.dispatchKeyEvent` `keyDown` + `keyUp` commands.
///
/// `modifiers` follows CDP bitmask: Alt=1, Ctrl=2, Meta/Command=4, Shift=8.
pub fn build_key_press_cmds(key: &str, modifiers: u8) -> Result<Vec<(&'static str, Value)>, String> {
  if key.is_empty() {
    return Err("按键名称不能为空".to_string());
  }
  if key.chars().any(|c| c == '\0' || c == '\r' || c == '\n') {
    return Err("按键名称包含非法控制字符".to_string());
  }
  let mods = modifiers & 0x0f;
  let (cdp_key, code, vk, text) = if let Some(spec) = lookup_named_key(key) {
    (
      spec.key.to_string(),
      spec.code.to_string(),
      spec.windows_virtual_key_code,
      spec.text.map(|s| s.to_string()),
    )
  } else if key.chars().count() == 1 {
    let ch = key.chars().next().unwrap();
    let code = if ch.is_ascii_alphabetic() {
      format!("Key{}", ch.to_ascii_uppercase())
    } else if ch.is_ascii_digit() {
      format!("Digit{ch}")
    } else {
      String::new()
    };
    let vk = if ch.is_ascii() {
      ch.to_ascii_uppercase() as u16
    } else {
      0
    };
    let text = if mods & (2 | 4) == 0 && !ch.is_control() {
      Some(ch.to_string())
    } else {
      None
    };
    (ch.to_string(), code, vk, text)
  } else {
    (key.to_string(), key.to_string(), 0, None)
  };

  let mut down = json!({
    "type": "keyDown",
    "key": cdp_key,
    "modifiers": mods,
  });
  let mut up = json!({
    "type": "keyUp",
    "key": cdp_key,
    "modifiers": mods,
  });
  if !code.is_empty() {
    down["code"] = json!(code);
    up["code"] = json!(code);
  }
  if vk > 0 {
    down["windowsVirtualKeyCode"] = json!(vk);
    down["nativeVirtualKeyCode"] = json!(vk);
    up["windowsVirtualKeyCode"] = json!(vk);
    up["nativeVirtualKeyCode"] = json!(vk);
  }
  if let Some(t) = text {
    down["text"] = json!(t);
  }
  Ok(vec![
    ("Input.dispatchKeyEvent", down),
    ("Input.dispatchKeyEvent", up),
  ])
}

/// Validate local files and build a `DOM.setFileInputFiles` command.
pub fn build_set_file_input_files_cmd(
  files: &[String],
  backend_node_id: Option<i64>,
  node_id: Option<i64>,
) -> Result<(&'static str, Value), String> {
  if files.is_empty() {
    return Err("上传文件列表不能为空".to_string());
  }
  if files.len() > MAX_UPLOAD_FILES {
    return Err(format!("单次最多上传 {MAX_UPLOAD_FILES} 个文件"));
  }
  let valid_backend = backend_node_id.filter(|id| *id > 0);
  let valid_node = node_id.filter(|id| *id > 0);
  if valid_backend.is_none() && valid_node.is_none() {
    return Err("必须提供有效的 backend_dom_node_id 或 node_id".to_string());
  }

  let mut validated_paths = Vec::with_capacity(files.len());
  for raw in files {
    let trimmed = raw.trim();
    if trimmed.is_empty() || has_control_chars(trimmed) {
      return Err("上传文件路径为空或包含非法控制字符".to_string());
    }
    let path = PathBuf::from(trimmed);
    if !path.exists() {
      return Err(format!("上传文件不存在：{trimmed}"));
    }
    if !path.is_file() {
      return Err(format!("上传路径不是有效文件：{trimmed}"));
    }
    let resolved = std::fs::canonicalize(&path).unwrap_or(path);
    let resolved_str = resolved
      .to_str()
      .ok_or_else(|| "上传文件路径不是有效 UTF-8".to_string())?;
    validated_paths.push(resolved_str.to_string());
  }

  let mut params = json!({ "files": validated_paths });
  if let Some(id) = valid_backend {
    params["backendNodeId"] = json!(id);
  }
  if let Some(id) = valid_node {
    params["nodeId"] = json!(id);
  }
  Ok(("DOM.setFileInputFiles", params))
}

/// Decode and bound-check a base64 screenshot payload returned by `Page.captureScreenshot`.
pub fn parse_screenshot_response(
  resp: &Value,
  format: ScreenshotFormat,
  max_bytes: usize,
) -> Result<ScreenshotResult, String> {
  let limit = max_bytes.clamp(1024, HARD_MAX_SCREENSHOT_BYTES);
  let data_b64 = resp
    .get("data")
    .and_then(|v| v.as_str())
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "CDP 截图响应缺少 base64 data 字段".to_string())?;

  // Fast pre-check before decoding full buffer.
  let estimated_bytes = (data_b64.len() / 4).saturating_mul(3);
  if estimated_bytes > limit.saturating_add(3) {
    return Err(format!(
      "截图大小超过上限（约 {estimated_bytes} 字节 > {limit} 字节）"
    ));
  }
  let decoded = BASE64_STANDARD
    .decode(data_b64)
    .map_err(|e| format!("截图 base64 解码失败：{e}"))?;
  if decoded.len() > limit {
    return Err(format!(
      "截图大小超过上限（{} 字节 > {limit} 字节）",
      decoded.len()
    ));
  }
  Ok(ScreenshotResult {
    format,
    data_base64: data_b64.to_string(),
    byte_len: decoded.len(),
  })
}

// ---------------------------------------------------------------------------
// AXTree compaction
// ---------------------------------------------------------------------------

fn ax_value_str(node: &Value, field: &str) -> String {
  node
    .get(field)
    .and_then(|v| v.get("value").or(Some(v)))
    .and_then(|v| match v {
      Value::String(s) => Some(s.clone()),
      Value::Number(n) => Some(n.to_string()),
      Value::Bool(b) => Some(b.to_string()),
      _ => None,
    })
    .unwrap_or_default()
}

fn ax_bool_prop(node: &Value, prop_name: &str) -> bool {
  node
    .get("properties")
    .and_then(|v| v.as_array())
    .map(|props| {
      props.iter().any(|p| {
        p.get("name").and_then(|n| n.as_str()) == Some(prop_name)
          && p
            .get("value")
            .and_then(|v| v.get("value"))
            .and_then(|v| v.as_bool())
            == Some(true)
      })
    })
    .unwrap_or(false)
}

fn is_interactive_role(role: &str) -> bool {
  matches!(
    role.to_ascii_lowercase().as_str(),
    "button"
      | "link"
      | "textbox"
      | "searchbox"
      | "combobox"
      | "listbox"
      | "option"
      | "checkbox"
      | "radio"
      | "switch"
      | "tab"
      | "menuitem"
      | "menuitemcheckbox"
      | "menuitemradio"
      | "slider"
      | "spinbutton"
      | "treeitem"
      | "file"
  )
}

fn is_informative_role(role: &str) -> bool {
  matches!(
    role.to_ascii_lowercase().as_str(),
    "heading" | "img" | "dialog" | "alertdialog" | "alert" | "status" | "navigation" | "main"
  )
}

/// Compact a raw CDP `Accessibility.getFullAXTree` JSON payload into an AI-friendly bounded list.
///
/// Interactive controls are prioritized over non-interactive informative landmarks when truncating.
pub fn compact_ax_tree(
  raw_tree: &Value,
  max_nodes: usize,
  max_name_chars: usize,
  max_value_chars: usize,
) -> AxTreeSummary {
  let limit = max_nodes.clamp(1, HARD_MAX_AX_NODES);
  let name_cap = max_name_chars.clamp(16, 512);
  let value_cap = max_value_chars.clamp(16, 512);

  let raw_nodes = raw_tree
    .get("nodes")
    .or_else(|| raw_tree.get("result").and_then(|r| r.get("nodes")))
    .and_then(|v| v.as_array());

  let Some(nodes_arr) = raw_nodes else {
    return AxTreeSummary {
      total_nodes: 0,
      returned_nodes: 0,
      truncated: false,
      nodes: Vec::new(),
    };
  };

  let mut interactive_nodes = Vec::new();
  let mut informative_nodes = Vec::new();
  let total_nodes = nodes_arr.len();

  for node in nodes_arr {
    if node.get("ignored").and_then(|v| v.as_bool()) == Some(true) {
      continue;
    }
    let role = ax_value_str(node, "role");
    if role.is_empty()
      || matches!(
        role.to_ascii_lowercase().as_str(),
        "none" | "generic" | "inlinetextbox" | "linebreak" | "rootwebarea" | "webarea"
      )
    {
      continue;
    }
    let interactive = is_interactive_role(&role);
    let informative = is_informative_role(&role);
    if !interactive && !informative {
      continue;
    }

    let raw_name = ax_value_str(node, "name");
    let trimmed_name = raw_name.trim();
    let raw_value = ax_value_str(node, "value");
    let trimmed_value = raw_value.trim();

    if !interactive && trimmed_name.is_empty() && trimmed_value.is_empty() {
      continue;
    }

    let summary = AxNodeSummary {
      backend_dom_node_id: node.get("backendDOMNodeId").and_then(|v| v.as_i64()),
      role,
      name: truncate_chars(trimmed_name, name_cap),
      value: if trimmed_value.is_empty() {
        None
      } else {
        Some(truncate_chars(trimmed_value, value_cap))
      },
      disabled: ax_bool_prop(node, "disabled"),
      focused: ax_bool_prop(node, "focused"),
      interactive,
    };

    if interactive {
      interactive_nodes.push(summary);
    } else {
      informative_nodes.push(summary);
    }
  }

  let total_candidates = interactive_nodes.len() + informative_nodes.len();
  let mut selected = Vec::with_capacity(limit.min(total_candidates));
  for item in interactive_nodes.into_iter().chain(informative_nodes) {
    if selected.len() >= limit {
      break;
    }
    selected.push(item);
  }
  let truncated = total_candidates > selected.len();
  let returned_nodes = selected.len();

  AxTreeSummary {
    total_nodes,
    returned_nodes,
    truncated,
    nodes: selected,
  }
}

// ---------------------------------------------------------------------------
// Browser binary discovery
// ---------------------------------------------------------------------------

/// Auto-detect installed Chromium-based browsers on macOS, Windows, and Linux.
pub fn discover_chrome_binaries() -> Vec<ChromeBinaryInfo> {
  #[cfg(not(desktop))]
  {
    Vec::new()
  }

  #[cfg(desktop)]
  {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_if_exists = |kind: ChromeBrowserKind, name: &str, path: PathBuf| {
      if path.is_file() {
        let path_str = path.to_string_lossy().to_string();
        if seen.insert(path_str.clone()) {
          found.push(ChromeBinaryInfo {
            kind,
            name: name.to_string(),
            path: path_str,
          });
        }
      }
    };

    #[cfg(target_os = "macos")]
    {
      let candidates = [
        (
          ChromeBrowserKind::Chrome,
          "Google Chrome",
          "Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ),
        (
          ChromeBrowserKind::Edge,
          "Microsoft Edge",
          "Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ),
        (
          ChromeBrowserKind::Brave,
          "Brave Browser",
          "Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        ),
        (
          ChromeBrowserKind::Chromium,
          "Chromium",
          "Applications/Chromium.app/Contents/MacOS/Chromium",
        ),
      ];
      for (kind, name, rel) in candidates {
        push_if_exists(kind, name, Path::new("/").join(rel));
      }
      if let Ok(home) = std::env::var("HOME") {
        let home_path = PathBuf::from(home);
        for (kind, name, rel) in candidates {
          push_if_exists(kind, name, home_path.join(rel));
        }
      }
    }

    #[cfg(target_os = "windows")]
    {
      let roots = [
        std::env::var("PROGRAMFILES").ok(),
        std::env::var("PROGRAMFILES(X86)").ok(),
        std::env::var("LOCALAPPDATA").ok(),
      ];
      let rels = [
        (
          ChromeBrowserKind::Chrome,
          "Google Chrome",
          r"Google\Chrome\Application\chrome.exe",
        ),
        (
          ChromeBrowserKind::Edge,
          "Microsoft Edge",
          r"Microsoft\Edge\Application\msedge.exe",
        ),
        (
          ChromeBrowserKind::Brave,
          "Brave Browser",
          r"BraveSoftware\Brave-Browser\Application\brave.exe",
        ),
        (
          ChromeBrowserKind::Chromium,
          "Chromium",
          r"Chromium\Application\chrome.exe",
        ),
      ];
      for root in roots.into_iter().flatten() {
        let base = PathBuf::from(root);
        for (kind, name, rel) in rels {
          push_if_exists(kind, name, base.join(rel));
        }
      }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
      let candidates = [
        (ChromeBrowserKind::Chrome, "Google Chrome", "/usr/bin/google-chrome"),
        (
          ChromeBrowserKind::Chrome,
          "Google Chrome Stable",
          "/usr/bin/google-chrome-stable",
        ),
        (ChromeBrowserKind::Edge, "Microsoft Edge", "/usr/bin/microsoft-edge"),
        (ChromeBrowserKind::Brave, "Brave Browser", "/usr/bin/brave-browser"),
        (ChromeBrowserKind::Chromium, "Chromium", "/usr/bin/chromium"),
        (
          ChromeBrowserKind::Chromium,
          "Chromium",
          "/usr/bin/chromium-browser",
        ),
      ];
      for (kind, name, p) in candidates {
        push_if_exists(kind, name, PathBuf::from(p));
      }
    }

    found
  }
}

// ---------------------------------------------------------------------------
// Desktop implementation
// ---------------------------------------------------------------------------

#[cfg(desktop)]
mod desktop_impl {
  use super::*;
  use futures_util::{SinkExt, StreamExt};
  use std::collections::HashMap;
  use std::net::TcpListener;
  use std::process::{Child, Command, Stdio};
  use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
  use std::time::{Duration, Instant};
  use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};
  use tokio::task::AbortHandle;
  use tokio_tungstenite::tungstenite::Message;

  struct WsOutbound {
    id: u64,
    payload: String,
    reply: oneshot::Sender<Result<Value, String>>,
  }

  enum WsCommand {
    Request(WsOutbound),
    Close,
  }

  struct WsConnection {
    tx: mpsc::Sender<WsCommand>,
    abort_handle: AbortHandle,
  }

  impl WsConnection {
    async fn connect(ws_url: &str) -> Result<Self, String> {
      let validated = validate_cdp_ws_url(ws_url)?;
      let (ws_stream, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async(validated.as_str()),
      )
      .await
      .map_err(|_| "连接 CDP WebSocket 超时".to_string())?
      .map_err(|e| format!("连接 CDP WebSocket 失败：{e}"))?;

      let (tx, mut rx) = mpsc::channel::<WsCommand>(64);
      let join = tokio::spawn(async move {
        let (mut sink, mut stream) = ws_stream.split();
        let mut pending: HashMap<u64, oneshot::Sender<Result<Value, String>>> = HashMap::new();

        let fail_all = |map: &mut HashMap<u64, oneshot::Sender<Result<Value, String>>>, msg: &str| {
          for (_, waiter) in map.drain() {
            let _ = waiter.send(Err(msg.to_string()));
          }
        };

        loop {
          tokio::select! {
            cmd = rx.recv() => {
              match cmd {
                Some(WsCommand::Request(req)) => {
                  pending.insert(req.id, req.reply);
                  if let Err(err) = sink.send(Message::Text(req.payload.into())).await {
                    if let Some(waiter) = pending.remove(&req.id) {
                      let _ = waiter.send(Err(format!("发送 CDP 指令失败：{err}")));
                    }
                    fail_all(&mut pending, "CDP WebSocket 写入断开");
                    break;
                  }
                }
                Some(WsCommand::Close) | None => {
                  let _ = sink.send(Message::Close(None)).await;
                  fail_all(&mut pending, "CDP 会话已关闭");
                  break;
                }
              }
            }
            incoming = stream.next() => {
              match incoming {
                Some(Ok(Message::Text(text))) => {
                  if let Ok(val) = serde_json::from_str::<Value>(&text) {
                    if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
                      if let Some(waiter) = pending.remove(&id) {
                        if let Some(err_obj) = val.get("error") {
                          let msg = err_obj
                            .get("message")
                            .and_then(|v| v.as_str())
                            .unwrap_or("CDP error");
                          let code = err_obj
                            .get("code")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(-1);
                          let _ = waiter.send(Err(format!("CDP 错误 ({code}): {msg}")));
                        } else {
                          let result = val.get("result").cloned().unwrap_or(Value::Null);
                          let _ = waiter.send(Ok(result));
                        }
                      }
                    }
                  }
                }
                Some(Ok(Message::Ping(data))) => {
                  if sink.send(Message::Pong(data)).await.is_err() {
                    fail_all(&mut pending, "CDP WebSocket Pong 失败");
                    break;
                  }
                }
                Some(Ok(Message::Close(_))) | None => {
                  fail_all(&mut pending, "CDP WebSocket 已断开");
                  break;
                }
                Some(Ok(_)) => {}
                Some(Err(err)) => {
                  fail_all(&mut pending, &format!("CDP WebSocket 读取失败：{err}"));
                  break;
                }
              }
            }
          }
        }
      });

      Ok(Self {
        tx,
        abort_handle: join.abort_handle(),
      })
    }

    async fn close(&self) {
      let _ = self.tx.try_send(WsCommand::Close);
    }
  }

  impl Drop for WsConnection {
    fn drop(&mut self) {
      let _ = self.tx.try_send(WsCommand::Close);
      self.abort_handle.abort();
    }
  }

  /// RAII guard guaranteeing spawned browser processes are killed & reaped (no zombies).
  pub struct ManagedChildGuard {
    child: StdMutex<Option<Child>>,
    closed: AtomicBool,
  }

  impl ManagedChildGuard {
    fn new(child: Child) -> Self {
      Self {
        child: StdMutex::new(Some(child)),
        closed: AtomicBool::new(false),
      }
    }

    pub fn kill_and_reap(&self) {
      if self.closed.swap(true, Ordering::AcqRel) {
        return;
      }
      if let Ok(mut guard) = self.child.lock() {
        if let Some(mut child) = guard.take() {
          let _ = child.kill();
          let _ = child.wait();
        }
      }
    }

    fn has_exited(&self) -> Option<std::process::ExitStatus> {
      let mut guard = self.child.lock().ok()?;
      let child = guard.as_mut()?;
      child.try_wait().ok().flatten()
    }
  }

  impl Drop for ManagedChildGuard {
    fn drop(&mut self) {
      self.kill_and_reap();
    }
  }

  fn build_loopback_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
      .no_proxy()
      .timeout(Duration::from_secs(timeout_secs))
      .build()
      .map_err(|e| format!("创建本机 HTTP 客户端失败：{e}"))
  }

  fn pick_free_loopback_port() -> Result<u16, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
      .map_err(|e| format!("分配本机空闲调试端口失败：{e}"))?;
    let port = listener
      .local_addr()
      .map_err(|e| format!("读取本机调试端口失败：{e}"))?
      .port();
    drop(listener);
    if port < MIN_ATTACH_PORT {
      return Err(format!("系统分配了异常端口：{port}"));
    }
    Ok(port)
  }

  fn pick_page_target(targets: &[ChromeTargetInfo]) -> Option<&ChromeTargetInfo> {
    targets
      .iter()
      .find(|t| t.target_type == "page" && t.web_socket_debugger_url.is_some())
      .or_else(|| targets.iter().find(|t| t.web_socket_debugger_url.is_some()))
  }

  /// Async Chrome DevTools Protocol client bound to a loopback debugging endpoint.
  pub struct ChromeCdpClient {
    session_id: String,
    http_base: String,
    http: reqwest::Client,
    next_id: AtomicU64,
    ws: AsyncMutex<Option<(String, WsConnection)>>,
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  }

  impl ChromeCdpClient {
    pub(crate) fn new(
      session_id: String,
      http_base: String,
      trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
    ) -> Result<Self, String> {
      let http = build_loopback_http_client(8)?;
      Ok(Self {
        session_id,
        http_base,
        http,
        next_id: AtomicU64::new(1),
        ws: AsyncMutex::new(None),
        trace,
      })
    }

    pub fn session_id(&self) -> &str {
      &self.session_id
    }

    pub fn http_base(&self) -> &str {
      &self.http_base
    }

    fn record_trace(
      &self,
      action: &str,
      target: &str,
      is_trusted: bool,
      ok: bool,
      error: Option<&str>,
      started: Instant,
    ) {
      let entry = build_trace_entry(
        &self.session_id,
        action,
        target,
        is_trusted,
        ok,
        error,
        started.elapsed().as_millis() as u64,
      );
      if let Ok(mut buf) = self.trace.lock() {
        buf.push(entry);
      }
    }

    pub async fn list_targets(&self) -> Result<Vec<ChromeTargetInfo>, String> {
      let url = format!("{}/json/list", self.http_base);
      let resp = self
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("请求 /json/list 失败：{e}"))?;
      if !resp.status().is_success() {
        return Err(format!("/json/list 返回错误状态：{}", resp.status()));
      }
      resp
        .json::<Vec<ChromeTargetInfo>>()
        .await
        .map_err(|e| format!("解析 /json/list 响应失败：{e}"))
    }

    pub async fn new_tab(&self, initial_url: Option<&str>) -> Result<ChromeTargetInfo, String> {
      let safe_url = match initial_url {
        Some(u) if !u.trim().is_empty() => validate_navigation_url(u)?,
        _ => "about:blank".to_string(),
      };
      let mut parsed =
        Url::parse(&format!("{}/json/new", self.http_base)).map_err(|e| e.to_string())?;
      // Chrome expects the raw URL as the query string on `/json/new?<url>`.
      parsed.set_query(Some(&safe_url));
      let resp = self
        .http
        .put(parsed.as_str())
        .send()
        .await
        .map_err(|e| format!("请求 /json/new 失败：{e}"))?;
      let resp = if resp.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED {
        self
          .http
          .get(parsed.as_str())
          .send()
          .await
          .map_err(|e| format!("回退 GET /json/new 失败：{e}"))?
      } else {
        resp
      };
      if !resp.status().is_success() {
        return Err(format!("/json/new 返回错误状态：{}", resp.status()));
      }
      resp
        .json::<ChromeTargetInfo>()
        .await
        .map_err(|e| format!("解析 /json/new 响应失败：{e}"))
    }

    pub async fn activate_tab(&self, target_id: &str) -> Result<(), String> {
      let safe_id = validate_target_id(target_id)?;
      let url = format!("{}/json/activate/{safe_id}", self.http_base);
      let resp = self
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("激活标签页失败：{e}"))?;
      if !resp.status().is_success() {
        return Err(format!("/json/activate 返回错误状态：{}", resp.status()));
      }
      Ok(())
    }

    pub async fn close_tab(&self, target_id: &str) -> Result<(), String> {
      let safe_id = validate_target_id(target_id)?;
      let url = format!("{}/json/close/{safe_id}", self.http_base);
      let resp = self
        .http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("关闭标签页失败：{e}"))?;
      if !resp.status().is_success() {
        return Err(format!("/json/close 返回错误状态：{}", resp.status()));
      }
      let mut guard = self.ws.lock().await;
      if let Some((active_id, conn)) = guard.as_ref() {
        if active_id == &safe_id {
          conn.close().await;
          guard.take();
        }
      }
      Ok(())
    }

    /// Connect (or switch) the active WebSocket session to a specific target ID.
    pub async fn connect_target(&self, target_id: &str) -> Result<ChromeTargetInfo, String> {
      let safe_id = validate_target_id(target_id)?;
      let targets = self.list_targets().await?;
      let target = targets
        .into_iter()
        .find(|t| t.id == safe_id)
        .ok_or_else(|| format!("未找到目标标签页：{safe_id}"))?;
      let ws_url = target
        .web_socket_debugger_url
        .clone()
        .ok_or_else(|| "目标标签页未提供 webSocketDebuggerUrl".to_string())?;
      let conn = WsConnection::connect(&ws_url).await?;
      let mut guard = self.ws.lock().await;
      if let Some((_, old)) = guard.take() {
        old.close().await;
      }
      *guard = Some((safe_id, conn));
      Ok(target)
    }

    /// Return the currently attached target ID, if any.
    pub async fn active_target_id(&self) -> Option<String> {
      self.ws.lock().await.as_ref().map(|(id, _)| id.clone())
    }

    async fn ensure_ws_tx(&self) -> Result<mpsc::Sender<WsCommand>, String> {
      {
        let guard = self.ws.lock().await;
        if let Some((_, conn)) = guard.as_ref() {
          return Ok(conn.tx.clone());
        }
      }
      let targets = self.list_targets().await?;
      let target = match pick_page_target(&targets) {
        Some(t) => t.clone(),
        None => self.new_tab(Some("about:blank")).await?,
      };
      let ws_url = target
        .web_socket_debugger_url
        .ok_or_else(|| "Chrome 未返回可用的 webSocketDebuggerUrl".to_string())?;
      let conn = WsConnection::connect(&ws_url).await?;
      let tx = conn.tx.clone();
      let mut guard = self.ws.lock().await;
      *guard = Some((target.id, conn));
      Ok(tx)
    }

    /// Send a raw CDP JSON-RPC 2.0 command with request-id matching and timeout.
    pub async fn send_raw(
      &self,
      method: &str,
      params: Value,
      timeout_ms: Option<u64>,
    ) -> Result<Value, String> {
      let tx = self.ensure_ws_tx().await?;
      let id = self.next_id.fetch_add(1, Ordering::Relaxed);
      let payload = json!({
        "id": id,
        "method": method,
        "params": params,
      })
      .to_string();
      let (reply_tx, reply_rx) = oneshot::channel();
      tx.send(WsCommand::Request(WsOutbound {
        id,
        payload,
        reply: reply_tx,
      }))
      .await
      .map_err(|_| "CDP WebSocket 连接已关闭".to_string())?;

      let wait = Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_CDP_TIMEOUT_MS).clamp(500, 60_000));
      tokio::time::timeout(wait, reply_rx)
        .await
        .map_err(|_| format!("CDP 指令超时：{method}"))?
        .map_err(|_| format!("CDP 响应通道已关闭：{method}"))?
    }

    pub async fn disconnect(&self) {
      let mut guard = self.ws.lock().await;
      if let Some((_, conn)) = guard.take() {
        conn.close().await;
      }
    }

    // --- High-level browser automation actions ---

    pub async fn navigate(&self, url: &str) -> Result<Value, String> {
      let started = Instant::now();
      let origin = sanitize_url_origin(url);
      let res = match build_navigate_cmd(url) {
        Ok((method, params)) => self.send_raw(method, params, None).await,
        Err(e) => Err(e),
      };
      self.record_trace(
        "navigate",
        &origin,
        false,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn reload(&self, ignore_cache: bool) -> Result<Value, String> {
      let started = Instant::now();
      let (method, params) = build_reload_cmd(ignore_cache);
      let res = self.send_raw(method, params, None).await;
      self.record_trace(
        "reload",
        &format!("ignoreCache={ignore_cache}"),
        false,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn evaluate_js(&self, expression: &str, await_promise: bool) -> Result<Value, String> {
      let started = Instant::now();
      let target = format!("script_len={} [redacted]", expression.len());
      let res = match build_evaluate_js_cmd(expression, true, await_promise) {
        Ok((method, params)) => self.send_raw(method, params, None).await,
        Err(e) => Err(e),
      };
      self.record_trace(
        "evaluate_js",
        &target,
        false,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn capture_screenshot(
      &self,
      opts: ScreenshotOptions,
    ) -> Result<ScreenshotResult, String> {
      let started = Instant::now();
      let max_bytes = opts
        .max_bytes
        .unwrap_or(DEFAULT_SCREENSHOT_MAX_BYTES)
        .clamp(1024, HARD_MAX_SCREENSHOT_BYTES);
      let fmt = opts.format;
      let res = match build_capture_screenshot_cmd(&opts) {
        Ok((method, params)) => match self.send_raw(method, params, Some(20_000)).await {
          Ok(val) => parse_screenshot_response(&val, fmt, max_bytes),
          Err(e) => Err(e),
        },
        Err(e) => Err(e),
      };
      let target = match &res {
        Ok(r) => format!("{:?} bytes={}", r.format, r.byte_len),
        Err(_) => format!("{fmt:?}"),
      };
      self.record_trace(
        "capture_screenshot",
        &target,
        false,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn click_at(&self, x: f64, y: f64, button: MouseButton) -> Result<(), String> {
      let started = Instant::now();
      let target = format!("({x:.0},{y:.0}) {:?}", button);
      let res = async {
        let cmds = build_mouse_click_cmds(x, y, button, 1)?;
        for (method, params) in cmds {
          self.send_raw(method, params, None).await?;
        }
        Ok::<(), String>(())
      }
      .await;
      self.record_trace(
        "click_at",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn double_click_at(&self, x: f64, y: f64, button: MouseButton) -> Result<(), String> {
      let started = Instant::now();
      let target = format!("({x:.0},{y:.0}) {:?}", button);
      let res = async {
        let cmds = build_mouse_click_cmds(x, y, button, 2)?;
        for (method, params) in cmds {
          self.send_raw(method, params, None).await?;
        }
        Ok::<(), String>(())
      }
      .await;
      self.record_trace(
        "double_click_at",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn hover_at(&self, x: f64, y: f64) -> Result<(), String> {
      let started = Instant::now();
      let target = format!("({x:.0},{y:.0})");
      let res = match build_mouse_hover_cmd(x, y) {
        Ok((method, params)) => self.send_raw(method, params, None).await.map(|_| ()),
        Err(e) => Err(e),
      };
      self.record_trace(
        "hover_at",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn scroll_at(
      &self,
      x: f64,
      y: f64,
      delta_x: f64,
      delta_y: f64,
    ) -> Result<(), String> {
      let started = Instant::now();
      let target = format!("({x:.0},{y:.0}) dx={delta_x:.0} dy={delta_y:.0}");
      let res = match build_mouse_scroll_cmd(x, y, delta_x, delta_y) {
        Ok((method, params)) => self.send_raw(method, params, None).await.map(|_| ()),
        Err(e) => Err(e),
      };
      self.record_trace(
        "scroll_at",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn insert_text(&self, text: &str) -> Result<(), String> {
      let started = Instant::now();
      // Never record raw typed text (may contain passwords, OTPs, or secrets).
      let target = format!("text_len={} [redacted]", text.chars().count());
      let res = match build_insert_text_cmd(text) {
        Ok((method, params)) => self.send_raw(method, params, None).await.map(|_| ()),
        Err(e) => Err(e),
      };
      self.record_trace(
        "insert_text",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn press_key(&self, key: &str, modifiers: u8) -> Result<(), String> {
      let started = Instant::now();
      // Redact single printable characters so password keystrokes are not leaked.
      let key_label = if key.chars().count() == 1 && lookup_named_key(key).is_none() {
        "[char]".to_string()
      } else {
        truncate_chars(key, 32)
      };
      let target = format!("key={key_label} mods={modifiers}");
      let res = async {
        let cmds = build_key_press_cmds(key, modifiers)?;
        for (method, params) in cmds {
          self.send_raw(method, params, None).await?;
        }
        Ok::<(), String>(())
      }
      .await;
      self.record_trace(
        "press_key",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn get_ax_tree_summary(&self, max_nodes: usize) -> Result<AxTreeSummary, String> {
      let started = Instant::now();
      let cap = if max_nodes == 0 {
        DEFAULT_AX_MAX_NODES
      } else {
        max_nodes
      };
      let res = self
        .send_raw("Accessibility.getFullAXTree", json!({}), None)
        .await
        .map(|val| compact_ax_tree(&val, cap, DEFAULT_AX_MAX_NAME_CHARS, DEFAULT_AX_MAX_VALUE_CHARS));
      let target = match &res {
        Ok(s) => format!("nodes={}/{} trunc={}", s.returned_nodes, s.total_nodes, s.truncated),
        Err(_) => "ax_tree".to_string(),
      };
      self.record_trace(
        "get_ax_tree_summary",
        &target,
        false,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }

    pub async fn set_file_input_files(
      &self,
      files: &[String],
      backend_node_id: Option<i64>,
      node_id: Option<i64>,
    ) -> Result<(), String> {
      let started = Instant::now();
      // Record file count only (never leak full local filesystem paths).
      let target = format!("files={}", files.len());
      let res = match build_set_file_input_files_cmd(files, backend_node_id, node_id) {
        Ok((method, params)) => self.send_raw(method, params, None).await.map(|_| ()),
        Err(e) => Err(e),
      };
      self.record_trace(
        "set_file_input_files",
        &target,
        true,
        res.is_ok(),
        res.as_ref().err().map(String::as_str),
        started,
      );
      res
    }
  }

  /// Active session bundling a [`ChromeCdpClient`] with an optional managed browser process guard.
  pub struct ChromeCdpSession {
    pub info: ChromeSessionInfo,
    pub client: Arc<ChromeCdpClient>,
    child: Option<Arc<ManagedChildGuard>>,
  }

  impl ChromeCdpSession {
    pub async fn close(&self) {
      self.client.disconnect().await;
      if let Some(guard) = self.child.clone() {
        let _ = tokio::task::spawn_blocking(move || guard.kill_and_reap()).await;
      }
    }
  }

  impl Drop for ChromeCdpSession {
    fn drop(&mut self) {
      if let Some(guard) = self.child.take() {
        guard.kill_and_reap();
      }
    }
  }

  async fn wait_for_debug_endpoint(
    http_base: &str,
    timeout: Duration,
    child: Option<&ManagedChildGuard>,
  ) -> Result<ChromeTargetInfo, String> {
    let http = build_loopback_http_client(3)?;
    let list_url = format!("{http_base}/json/list");
    let deadline = Instant::now() + timeout;

    loop {
      if let Some(guard) = child {
        if let Some(status) = guard.has_exited() {
          return Err(format!("浏览器进程提前退出（{status}）"));
        }
      }
      if let Ok(resp) = http.get(&list_url).send().await {
        if resp.status().is_success() {
          if let Ok(targets) = resp.json::<Vec<ChromeTargetInfo>>().await {
            if let Some(target) = pick_page_target(&targets) {
              return Ok(target.clone());
            }
          }
        }
      }
      if Instant::now() >= deadline {
        return Err(format!("等待 Chrome CDP 调试端口就绪超时（{http_base}）"));
      }
      tokio::time::sleep(Duration::from_millis(120)).await;
    }
  }

  fn resolve_binary(custom_path: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
      return validate_custom_binary_path(raw);
    }
    let discovered = discover_chrome_binaries();
    let first = discovered
      .first()
      .ok_or_else(|| "未检测到本机 Chrome / Edge / Brave / Chromium 可执行文件".to_string())?;
    Ok(PathBuf::from(&first.path))
  }

  async fn spawn_and_connect_chrome(
    safe_key: String,
    binary: PathBuf,
    args: Vec<String>,
    port: u16,
    sanitized_proxy: Option<String>,
    headless: bool,
    startup_timeout: Duration,
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    let mut cmd = Command::new(&binary);
    cmd
      .args(&args)
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null());
    #[cfg(windows)]
    {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
      .spawn()
      .map_err(|e| format!("启动浏览器失败（{}）：{e}", binary.display()))?;
    let child_guard = Arc::new(ManagedChildGuard::new(child));

    let http_base = format!("http://127.0.0.1:{port}");
    let target = match wait_for_debug_endpoint(&http_base, startup_timeout, Some(&child_guard)).await
    {
      Ok(t) => t,
      Err(err) => {
        child_guard.kill_and_reap();
        return Err(err);
      }
    };

    let session_id = format!("managed:{safe_key}");
    let client = Arc::new(ChromeCdpClient::new(session_id.clone(), http_base.clone(), trace)?);
    if let Err(err) = client.connect_target(&target.id).await {
      child_guard.kill_and_reap();
      return Err(err);
    }

    let info = ChromeSessionInfo {
      session_id,
      mode: ChromeSessionMode::Managed {
        account_key: safe_key,
      },
      endpoint: http_base,
      proxy_redacted: sanitized_proxy.as_deref().map(redact_proxy_for_log),
      headless,
      created_at_ms: now_ms(),
      target_id: Some(target.id),
    };
    Ok(ChromeCdpSession {
      info,
      client,
      child: Some(child_guard),
    })
  }

  /// Launch a managed isolated Chrome/Edge process bound to `127.0.0.1:<ephemeral_port>`.
  pub async fn launch_managed_chrome(
    config: ManagedChromeConfig,
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    let safe_key = sanitize_account_key(&config.account_key)?;
    let binary = resolve_binary(config.binary_path.as_deref())?;
    let sanitized_proxy = validate_proxy_url(config.proxy_url.as_deref())?;

    std::fs::create_dir_all(&config.profile_dir)
      .map_err(|e| format!("创建隔离浏览器目录失败：{e}"))?;

    let port = pick_free_loopback_port()?;
    let width = config.window_width.unwrap_or(1280);
    let height = config.window_height.unwrap_or(800);
    let args = build_managed_chrome_args(
      port,
      &config.profile_dir,
      sanitized_proxy.as_deref(),
      config.headless,
      width,
      height,
      config.start_url.as_deref(),
    )?;
    let startup_timeout = Duration::from_millis(
      config
        .startup_timeout_ms
        .unwrap_or(DEFAULT_STARTUP_TIMEOUT_MS)
        .clamp(1_000, 30_000),
    );
    spawn_and_connect_chrome(
      safe_key,
      binary,
      args,
      port,
      sanitized_proxy,
      config.headless,
      startup_timeout,
      trace,
    )
    .await
  }

  /// Open a visible (never headless, extensions enabled) real Chrome profile for `account_key`.
  ///
  /// Uses `<base_dir>/chrome-profiles/<sanitized_key>` as `--user-data-dir`, binds the account's
  /// sanitized proxy, opens `start_url` (defaulting to [`MUSE_OFFICIAL_EXTENSION_URL`]), and
  /// auto-loads a synced Muse extension from `maam-synced-extensions/` when Chrome does not
  /// already have a Web Store install in `Default/Extensions`.
  pub async fn open_account_chrome_profile(
    base_dir: &Path,
    account_key: &str,
    proxy_url: Option<&str>,
    binary_path: Option<&str>,
    start_url: Option<&str>,
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    let safe_key = sanitize_account_key(account_key)?;
    let binary = resolve_binary(binary_path)?;
    let sanitized_proxy = validate_proxy_url(proxy_url)?;
    let profile_dir = resolve_account_chrome_profile_dir(base_dir, &safe_key)?;
    std::fs::create_dir_all(&profile_dir)
      .map_err(|e| format!("创建账号 Chrome Profile 目录失败：{e}"))?;

    let mut extension_dirs = Vec::new();
    if scan_store_muse_extensions(&profile_dir).is_empty() {
      if let Some(synced) = detect_synced_muse_extension(&profile_dir) {
        extension_dirs.push(PathBuf::from(synced.path));
      }
    }

    let port = pick_free_loopback_port()?;
    let args = build_account_chrome_launch_args(
      port,
      &profile_dir,
      sanitized_proxy.as_deref(),
      start_url,
      &extension_dirs,
    )?;
    spawn_and_connect_chrome(
      safe_key,
      binary,
      args,
      port,
      sanitized_proxy,
      false,
      Duration::from_millis(DEFAULT_STARTUP_TIMEOUT_MS),
      trace,
    )
    .await
  }

  /// Attach to an existing local Chrome debugging port (strictly loopback + `1024..=65535`).
  pub async fn attach_local_chrome(
    host: &str,
    port: u16,
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    let http_base = validate_attach_endpoint(host, port)?;
    let target = wait_for_debug_endpoint(&http_base, Duration::from_secs(5), None).await?;
    let host_key = host
      .trim()
      .trim_start_matches('[')
      .trim_end_matches(']')
      .to_ascii_lowercase();
    let session_id = format!("attach:{host_key}:{port}");
    let client = Arc::new(ChromeCdpClient::new(session_id.clone(), http_base.clone(), trace)?);
    client.connect_target(&target.id).await?;

    let info = ChromeSessionInfo {
      session_id,
      mode: ChromeSessionMode::Attached,
      endpoint: http_base,
      proxy_redacted: None,
      headless: false,
      created_at_ms: now_ms(),
      target_id: Some(target.id),
    };
    Ok(ChromeCdpSession {
      info,
      client,
      child: None,
    })
  }

  /// Pool managing per-account isolated managed Chrome instances and loopback attach sessions.
  pub struct ChromeCdpPool {
    sessions: AsyncMutex<HashMap<String, ChromeCdpSession>>,
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  }

  impl Default for ChromeCdpPool {
    fn default() -> Self {
      Self::new()
    }
  }

  impl ChromeCdpPool {
    pub fn new() -> Self {
      Self::with_trace_capacity(DEFAULT_TRACE_CAPACITY)
    }

    pub fn with_trace_capacity(capacity: usize) -> Self {
      Self {
        sessions: AsyncMutex::new(HashMap::new()),
        trace: Arc::new(StdMutex::new(ChromeActionTraceBuffer::new(capacity))),
      }
    }

    pub fn trace_handle(&self) -> Arc<StdMutex<ChromeActionTraceBuffer>> {
      Arc::clone(&self.trace)
    }

    pub async fn launch_managed(
      &self,
      config: ManagedChromeConfig,
    ) -> Result<ChromeSessionInfo, String> {
      let safe_key = sanitize_account_key(&config.account_key)?;
      let session_id = format!("managed:{safe_key}");
      // Tear down any previous instance for the same account key first so profiles never collide.
      let _ = self.close_session(&session_id).await;

      let session = launch_managed_chrome(config, Arc::clone(&self.trace)).await?;
      let info = session.info.clone();
      self.sessions.lock().await.insert(session_id, session);
      Ok(info)
    }

    /// Open a visible per-account real Chrome profile (official Muse extension default flow)
    /// and track it in this pool under `managed:<sanitized_key>`.
    pub async fn open_account_chrome_profile(
      &self,
      base_dir: &Path,
      account_key: &str,
      proxy_url: Option<&str>,
      binary_path: Option<&str>,
      start_url: Option<&str>,
    ) -> Result<ChromeSessionInfo, String> {
      let safe_key = sanitize_account_key(account_key)?;
      let session_id = format!("managed:{safe_key}");
      let _ = self.close_session(&session_id).await;

      let session = open_account_chrome_profile(
        base_dir,
        &safe_key,
        proxy_url,
        binary_path,
        start_url,
        Arc::clone(&self.trace),
      )
      .await?;
      let info = session.info.clone();
      self.sessions.lock().await.insert(session_id, session);
      Ok(info)
    }

    /// List account Chrome profiles enriched with live pool running state.
    pub async fn list_account_chrome_profiles(
      &self,
      base_dir: &Path,
    ) -> Vec<AccountChromeProfileSummary> {
      let active_keys: std::collections::HashSet<String> = self
        .sessions
        .lock()
        .await
        .values()
        .filter_map(|s| match &s.info.mode {
          ChromeSessionMode::Managed { account_key } => Some(account_key.clone()),
          ChromeSessionMode::Attached => None,
        })
        .collect();
      let mut profiles = super::list_account_chrome_profiles(base_dir);
      for item in &mut profiles {
        if active_keys.contains(&item.account_key) {
          item.running = true;
        }
      }
      profiles
    }

    pub async fn attach_local(&self, host: &str, port: u16) -> Result<ChromeSessionInfo, String> {
      let session = attach_local_chrome(host, port, Arc::clone(&self.trace)).await?;
      let id = session.info.session_id.clone();
      let info = session.info.clone();
      if let Some(old) = self.sessions.lock().await.insert(id, session) {
        old.close().await;
      }
      Ok(info)
    }

    pub async fn get_client(&self, session_id: &str) -> Result<Arc<ChromeCdpClient>, String> {
      self
        .sessions
        .lock()
        .await
        .get(session_id)
        .map(|s| Arc::clone(&s.client))
        .ok_or_else(|| format!("未找到活跃的 CDP 会话：{session_id}"))
    }

    pub async fn get_managed_client(
      &self,
      account_key: &str,
    ) -> Result<Arc<ChromeCdpClient>, String> {
      let safe_key = sanitize_account_key(account_key)?;
      self.get_client(&format!("managed:{safe_key}")).await
    }

    pub async fn list_sessions(&self) -> Vec<ChromeSessionInfo> {
      self
        .sessions
        .lock()
        .await
        .values()
        .map(|s| s.info.clone())
        .collect()
    }

    pub fn recent_traces(&self, limit: usize) -> Vec<ChromeActionTraceEntry> {
      self
        .trace
        .lock()
        .map(|buf| buf.recent(limit))
        .unwrap_or_default()
    }

    pub fn clear_traces(&self) {
      if let Ok(mut buf) = self.trace.lock() {
        buf.clear();
      }
    }

    pub async fn close_session(&self, session_id: &str) -> bool {
      let removed = self.sessions.lock().await.remove(session_id);
      if let Some(session) = removed {
        session.close().await;
        true
      } else {
        false
      }
    }

    pub async fn close_all(&self) -> usize {
      let drained: Vec<ChromeCdpSession> = self
        .sessions
        .lock()
        .await
        .drain()
        .map(|(_, s)| s)
        .collect();
      let count = drained.len();
      for session in drained {
        session.close().await;
      }
      count
    }
  }
}

// ---------------------------------------------------------------------------
// Mobile stubs (`#[cfg(not(desktop))]`)
// ---------------------------------------------------------------------------

#[cfg(not(desktop))]
mod mobile_stub {
  use super::*;

  const MOBILE_UNSUPPORTED: &str = "移动端暂不支持本地 Chrome CDP 浏览器自动化";

  pub struct ChromeCdpClient;

  impl ChromeCdpClient {
    pub fn session_id(&self) -> &str {
      ""
    }

    pub fn http_base(&self) -> &str {
      ""
    }

    pub async fn list_targets(&self) -> Result<Vec<ChromeTargetInfo>, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn new_tab(&self, _initial_url: Option<&str>) -> Result<ChromeTargetInfo, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn activate_tab(&self, _target_id: &str) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn close_tab(&self, _target_id: &str) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn connect_target(&self, _target_id: &str) -> Result<ChromeTargetInfo, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn active_target_id(&self) -> Option<String> {
      None
    }

    pub async fn send_raw(
      &self,
      _method: &str,
      _params: Value,
      _timeout_ms: Option<u64>,
    ) -> Result<Value, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn disconnect(&self) {}

    pub async fn navigate(&self, _url: &str) -> Result<Value, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn reload(&self, _ignore_cache: bool) -> Result<Value, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn evaluate_js(&self, _expression: &str, _await_promise: bool) -> Result<Value, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn capture_screenshot(
      &self,
      _opts: ScreenshotOptions,
    ) -> Result<ScreenshotResult, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn click_at(&self, _x: f64, _y: f64, _button: MouseButton) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn double_click_at(
      &self,
      _x: f64,
      _y: f64,
      _button: MouseButton,
    ) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn hover_at(&self, _x: f64, _y: f64) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn scroll_at(
      &self,
      _x: f64,
      _y: f64,
      _delta_x: f64,
      _delta_y: f64,
    ) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn insert_text(&self, _text: &str) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn press_key(&self, _key: &str, _modifiers: u8) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn get_ax_tree_summary(&self, _max_nodes: usize) -> Result<AxTreeSummary, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn set_file_input_files(
      &self,
      _files: &[String],
      _backend_node_id: Option<i64>,
      _node_id: Option<i64>,
    ) -> Result<(), String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }
  }

  pub struct ChromeCdpSession {
    pub info: ChromeSessionInfo,
    pub client: Arc<ChromeCdpClient>,
  }

  impl ChromeCdpSession {
    pub async fn close(&self) {}
  }

  pub async fn launch_managed_chrome(
    _config: ManagedChromeConfig,
    _trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    Err(MOBILE_UNSUPPORTED.to_string())
  }

  pub async fn open_account_chrome_profile(
    _base_dir: &Path,
    _account_key: &str,
    _proxy_url: Option<&str>,
    _binary_path: Option<&str>,
    _start_url: Option<&str>,
    _trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    Err(MOBILE_UNSUPPORTED.to_string())
  }

  pub async fn attach_local_chrome(
    _host: &str,
    _port: u16,
    _trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  ) -> Result<ChromeCdpSession, String> {
    Err(MOBILE_UNSUPPORTED.to_string())
  }

  pub struct ChromeCdpPool {
    trace: Arc<StdMutex<ChromeActionTraceBuffer>>,
  }

  impl Default for ChromeCdpPool {
    fn default() -> Self {
      Self::new()
    }
  }

  impl ChromeCdpPool {
    pub fn new() -> Self {
      Self::with_trace_capacity(DEFAULT_TRACE_CAPACITY)
    }

    pub fn with_trace_capacity(capacity: usize) -> Self {
      Self {
        trace: Arc::new(StdMutex::new(ChromeActionTraceBuffer::new(capacity))),
      }
    }

    pub fn trace_handle(&self) -> Arc<StdMutex<ChromeActionTraceBuffer>> {
      Arc::clone(&self.trace)
    }

    pub async fn launch_managed(
      &self,
      _config: ManagedChromeConfig,
    ) -> Result<ChromeSessionInfo, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn open_account_chrome_profile(
      &self,
      _base_dir: &Path,
      _account_key: &str,
      _proxy_url: Option<&str>,
      _binary_path: Option<&str>,
      _start_url: Option<&str>,
    ) -> Result<ChromeSessionInfo, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn list_account_chrome_profiles(
      &self,
      base_dir: &Path,
    ) -> Vec<AccountChromeProfileSummary> {
      super::list_account_chrome_profiles(base_dir)
    }

    pub async fn attach_local(&self, _host: &str, _port: u16) -> Result<ChromeSessionInfo, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn get_client(&self, _session_id: &str) -> Result<Arc<ChromeCdpClient>, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn get_managed_client(
      &self,
      _account_key: &str,
    ) -> Result<Arc<ChromeCdpClient>, String> {
      Err(MOBILE_UNSUPPORTED.to_string())
    }

    pub async fn list_sessions(&self) -> Vec<ChromeSessionInfo> {
      Vec::new()
    }

    pub fn recent_traces(&self, limit: usize) -> Vec<ChromeActionTraceEntry> {
      self
        .trace
        .lock()
        .map(|buf| buf.recent(limit))
        .unwrap_or_default()
    }

    pub fn clear_traces(&self) {
      if let Ok(mut buf) = self.trace.lock() {
        buf.clear();
      }
    }

    pub async fn close_session(&self, _session_id: &str) -> bool {
      false
    }

    pub async fn close_all(&self) -> usize {
      0
    }
  }
}

#[cfg(desktop)]
#[allow(unused_imports)]
pub use desktop_impl::{
  attach_local_chrome, launch_managed_chrome, open_account_chrome_profile, ChromeCdpClient,
  ChromeCdpPool, ChromeCdpSession, ManagedChildGuard,
};

#[cfg(not(desktop))]
#[allow(unused_imports)]
pub use mobile_stub::{
  attach_local_chrome, launch_managed_chrome, open_account_chrome_profile, ChromeCdpClient,
  ChromeCdpPool, ChromeCdpSession,
};

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
  use super::*;
  use uuid::Uuid;

  fn create_temp_file(name: &str, content: &[u8]) -> PathBuf {
    let path = std::env::temp_dir().join(format!("agentme-cdp-test-{}-{name}", Uuid::new_v4()));
    std::fs::write(&path, content).expect("write temp file");
    path
  }

  #[test]
  fn validates_custom_binary_and_proxy_sanitization() {
    assert!(validate_custom_binary_path("").is_err());
    assert!(validate_custom_binary_path("/bin/chrome\n--evil").is_err());
    assert!(validate_custom_binary_path("--headless").is_err());
    assert!(validate_custom_binary_path("/definitely/missing/chrome-bin").is_err());

    let temp_dir = std::env::temp_dir();
    assert!(validate_custom_binary_path(temp_dir.to_str().unwrap()).is_err());

    let bin_file = create_temp_file("chrome", b"#!/bin/sh\n");
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      let mut perms = std::fs::metadata(&bin_file).unwrap().permissions();
      perms.set_mode(0o644);
      std::fs::set_permissions(&bin_file, perms).unwrap();
      assert!(validate_custom_binary_path(bin_file.to_str().unwrap()).is_err());

      let mut perms = std::fs::metadata(&bin_file).unwrap().permissions();
      perms.set_mode(0o755);
      std::fs::set_permissions(&bin_file, perms).unwrap();
    }
    assert!(validate_custom_binary_path(bin_file.to_str().unwrap()).is_ok());
    let _ = std::fs::remove_file(&bin_file);

    // Proxy validation
    assert_eq!(validate_proxy_url(None).unwrap(), None);
    assert_eq!(validate_proxy_url(Some("   ")).unwrap(), None);
    assert_eq!(
      validate_proxy_url(Some("http://127.0.0.1:7890")).unwrap(),
      Some("http://127.0.0.1:7890".to_string())
    );
    assert_eq!(
      validate_proxy_url(Some("socks5://127.0.0.1:1080")).unwrap(),
      Some("socks5://127.0.0.1:1080".to_string())
    );
    assert!(validate_proxy_url(Some("ftp://127.0.0.1:21")).is_err());
    assert!(validate_proxy_url(Some("http://user:pass@127.0.0.1:7890")).is_err());
    assert!(validate_proxy_url(Some("http://127.0.0.1:7890\r\n--evil")).is_err());
    assert!(validate_proxy_url(Some("http://127.0.0.1:7890;direct://")).is_err());
    assert!(validate_proxy_url(Some("http://127.0.0.1:7890?a=1")).is_err());

    assert_eq!(
      redact_proxy_for_log("http://alice:hunter2@127.0.0.1:7890"),
      "http://127.0.0.1:7890"
    );

    // Managed launch args
    let args = build_managed_chrome_args(
      9222,
      Path::new("/tmp/profile-acct1"),
      Some("socks5://127.0.0.1:1080"),
      true,
      1440,
      900,
      Some("https://example.com/chat"),
    )
    .unwrap();
    assert!(args.contains(&"--user-data-dir=/tmp/profile-acct1".to_string()));
    assert!(args.contains(&"--remote-debugging-port=9222".to_string()));
    assert!(args.contains(&"--remote-debugging-address=127.0.0.1".to_string()));
    assert!(args.contains(&"--proxy-server=socks5://127.0.0.1:1080".to_string()));
    assert!(args.contains(&"--headless=new".to_string()));
    assert!(args.contains(&"--no-first-run".to_string()));
    assert!(args.contains(&"--no-default-browser-check".to_string()));
    assert_eq!(args.last().map(String::as_str), Some("https://example.com/chat"));

    assert!(build_managed_chrome_args(80, Path::new("/tmp/p"), None, false, 800, 600, None).is_err());
    assert!(sanitize_account_key("../escape").is_err());
    assert_eq!(sanitize_account_key("muse_acct-01").unwrap(), "muse_acct-01");
  }

  #[test]
  fn enforces_loopback_only_attach_and_ws_urls() {
    assert_eq!(
      validate_attach_endpoint("127.0.0.1", 9222).unwrap(),
      "http://127.0.0.1:9222"
    );
    assert_eq!(
      validate_attach_endpoint("localhost", 1024).unwrap(),
      "http://localhost:1024"
    );
    assert_eq!(
      validate_attach_endpoint("::1", 65535).unwrap(),
      "http://[::1]:65535"
    );
    assert_eq!(
      validate_attach_endpoint("[::1]", 9222).unwrap(),
      "http://[::1]:9222"
    );

    assert!(validate_attach_endpoint("example.com", 9222).is_err());
    assert!(validate_attach_endpoint("0.0.0.0", 9222).is_err());
    assert!(validate_attach_endpoint("192.168.1.5", 9222).is_err());
    assert!(validate_attach_endpoint("127.0.0.1", 80).is_err());
    assert!(validate_attach_endpoint("127.0.0.1", 1023).is_err());
    assert!(validate_attach_endpoint("127.0.0.1", 0).is_err());

    assert!(validate_cdp_ws_url("ws://127.0.0.1:9222/devtools/page/ABC").is_ok());
    assert!(validate_cdp_ws_url("ws://example.com:9222/devtools/page/ABC").is_err());
    assert!(validate_cdp_ws_url("wss://127.0.0.1:9222/devtools/page/ABC").is_err());
    assert!(validate_cdp_ws_url("ws://127.0.0.1:80/devtools/page/ABC").is_err());

    assert!(validate_target_id("ABCDEF-123_456").is_ok());
    assert!(validate_target_id("../json/version").is_err());
  }

  #[test]
  fn builds_cdp_input_screenshot_and_file_upload_commands() {
    let click_cmds = build_mouse_click_cmds(120.5, 240.0, MouseButton::Left, 1).unwrap();
    assert_eq!(click_cmds.len(), 2);
    assert_eq!(click_cmds[0].0, "Input.dispatchMouseEvent");
    assert_eq!(click_cmds[0].1["type"], "mousePressed");
    assert_eq!(click_cmds[0].1["button"], "left");
    assert_eq!(click_cmds[0].1["clickCount"], 1);
    assert_eq!(click_cmds[1].1["type"], "mouseReleased");

    let dbl_cmds = build_mouse_click_cmds(10.0, 20.0, MouseButton::Right, 2).unwrap();
    assert_eq!(dbl_cmds.len(), 4);
    assert_eq!(dbl_cmds[2].1["clickCount"], 2);
    assert_eq!(dbl_cmds[2].1["button"], "right");
    assert!(build_mouse_click_cmds(f64::NAN, 10.0, MouseButton::Left, 1).is_err());

    let (hover_m, hover_p) = build_mouse_hover_cmd(50.0, 60.0).unwrap();
    assert_eq!(hover_m, "Input.dispatchMouseEvent");
    assert_eq!(hover_p["type"], "mouseMoved");

    let (scroll_m, scroll_p) = build_mouse_scroll_cmd(100.0, 200.0, 0.0, -320.0).unwrap();
    assert_eq!(scroll_m, "Input.dispatchMouseEvent");
    assert_eq!(scroll_p["type"], "mouseWheel");
    assert_eq!(scroll_p["deltaY"], -320.0);

    let (ins_m, ins_p) = build_insert_text_cmd("你好 AgentMe").unwrap();
    assert_eq!(ins_m, "Input.insertText");
    assert_eq!(ins_p["text"], "你好 AgentMe");
    assert!(build_insert_text_cmd("bad\0text").is_err());

    let key_cmds = build_key_press_cmds("Enter", 2).unwrap();
    assert_eq!(key_cmds.len(), 2);
    assert_eq!(key_cmds[0].0, "Input.dispatchKeyEvent");
    assert_eq!(key_cmds[0].1["key"], "Enter");
    assert_eq!(key_cmds[0].1["modifiers"], 2);
    assert_eq!(key_cmds[0].1["windowsVirtualKeyCode"], 13);

    let (ss_m, ss_p) = build_capture_screenshot_cmd(&ScreenshotOptions {
      format: ScreenshotFormat::Jpeg,
      quality: Some(150),
      max_bytes: Some(2048),
      from_surface: true,
    })
    .unwrap();
    assert_eq!(ss_m, "Page.captureScreenshot");
    assert_eq!(ss_p["format"], "jpeg");
    assert_eq!(ss_p["quality"], 100);

    let small_b64 = BASE64_STANDARD.encode(b"fake-jpeg-bytes");
    let parsed =
      parse_screenshot_response(&json!({ "data": small_b64 }), ScreenshotFormat::Jpeg, 1024)
        .unwrap();
    assert_eq!(parsed.byte_len, 15);
    assert_eq!(parsed.format, ScreenshotFormat::Jpeg);

    let big_b64 = BASE64_STANDARD.encode(vec![7u8; 2048]);
    assert!(
      parse_screenshot_response(&json!({ "data": big_b64 }), ScreenshotFormat::Png, 1024).is_err()
    );

    let upload = create_temp_file("upload.txt", b"hello");
    let (file_m, file_p) =
      build_set_file_input_files_cmd(&[upload.to_string_lossy().to_string()], Some(42), None)
        .unwrap();
    assert_eq!(file_m, "DOM.setFileInputFiles");
    assert_eq!(file_p["backendNodeId"], 42);
    assert_eq!(file_p["files"].as_array().unwrap().len(), 1);
    assert!(build_set_file_input_files_cmd(&[], Some(42), None).is_err());
    assert!(build_set_file_input_files_cmd(&[upload.to_string_lossy().to_string()], None, None).is_err());
    let _ = std::fs::remove_file(&upload);
  }

  #[test]
  fn compacts_and_truncates_ax_tree_prioritizing_interactive_nodes() {
    let raw = json!({
      "nodes": [
        { "ignored": true, "role": { "value": "button" }, "name": { "value": "Hidden" } },
        { "role": { "value": "generic" }, "name": { "value": "wrapper" } },
        { "role": { "value": "heading" }, "name": { "value": "Welcome Page" }, "backendDOMNodeId": 10 },
        { "role": { "value": "heading" }, "name": { "value": "Second Heading" }, "backendDOMNodeId": 11 },
        {
          "role": { "value": "textbox" },
          "name": { "value": "Search query with a very very very long label that should truncate cleanly" },
          "value": { "value": "hello world value" },
          "backendDOMNodeId": 21,
          "properties": [{ "name": "focused", "value": { "value": true } }]
        },
        {
          "role": { "value": "button" },
          "name": { "value": "Submit" },
          "backendDOMNodeId": 22,
          "properties": [{ "name": "disabled", "value": { "value": false } }]
        }
      ]
    });

    let summary = compact_ax_tree(&raw, 3, 24, 16);
    assert_eq!(summary.total_nodes, 6);
    assert_eq!(summary.returned_nodes, 3);
    assert!(summary.truncated);
    // Interactive nodes come before headings.
    assert_eq!(summary.nodes[0].role, "textbox");
    assert_eq!(summary.nodes[0].backend_dom_node_id, Some(21));
    assert!(summary.nodes[0].focused);
    assert!(summary.nodes[0].interactive);
    assert!(summary.nodes[0].name.ends_with('…'));
    assert_eq!(summary.nodes[1].role, "button");
    assert_eq!(summary.nodes[1].name, "Submit");
    assert_eq!(summary.nodes[2].role, "heading");
    assert!(!summary.nodes[2].interactive);
  }

  #[test]
  fn trace_ring_buffer_caps_and_redacts_secrets() {
    let mut buf = ChromeActionTraceBuffer::new(3);
    for i in 0..5 {
      buf.push(build_trace_entry(
        "managed:acct1",
        &format!("act-{i}"),
        "https://example.com/chat?token=supersecret",
        true,
        true,
        None,
        i,
      ));
    }
    assert_eq!(buf.len(), 3);
    let recent = buf.recent(10);
    assert_eq!(recent[0].action, "act-2");
    assert_eq!(recent[2].action, "act-4");
    assert!(!recent[0].target.contains("supersecret"));
    assert!(recent[0].target.contains("[REDACTED]"));

    let entry = build_trace_entry(
      "attach:127.0.0.1:9222",
      "navigate",
      &sanitize_url_origin("https://user:pass@app.example.com:8443/private?sid=abc#frag"),
      false,
      false,
      Some("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9 cookie=SID=xyz password=\"s3cr3t!\""),
      42,
    );
    assert_eq!(entry.target, "https://app.example.com:8443");
    let err = entry.error.unwrap();
    assert!(!err.contains("eyJhbGciOiJIUzI1NiJ9"));
    assert!(!err.contains("SID=xyz"));
    assert!(!err.contains("s3cr3t!"));
    assert!(err.contains("[REDACTED]"));
    assert!(err.contains("Authorization: Bearer [REDACTED]"));
  }

  fn create_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agentme-cdp-dir-{}-{label}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
  }

  #[test]
  fn detects_and_syncs_official_muse_extension_and_builds_launch_args() {
    let base_dir = create_temp_dir("profiles-base");
    let src_profile = resolve_account_chrome_profile_dir(&base_dir, "muse_primary").unwrap();
    let dst_profile = resolve_account_chrome_profile_dir(&base_dir, "muse_backup").unwrap();
    std::fs::create_dir_all(&src_profile).unwrap();
    std::fs::create_dir_all(&dst_profile).unwrap();

    // Unrelated extension should be ignored.
    let other_dir = src_profile
      .join("Default")
      .join("Extensions")
      .join("otherext123")
      .join("9.9.9_0");
    std::fs::create_dir_all(&other_dir).unwrap();
    std::fs::write(
      other_dir.join("manifest.json"),
      r#"{"name":"Amusement Helper","version":"9.9.9","host_permissions":["https://example.com/*"]}"#,
    )
    .unwrap();

    // Two Muse versions: 1.2.0 and 1.10.0 -> should pick 1.10.0 (numeric version compare).
    let ext_id = "abcdefghijklmnopabcdefghijklmnop";
    let old_dir = src_profile
      .join("Default")
      .join("Extensions")
      .join(ext_id)
      .join("1.2.0_0");
    let new_dir = src_profile
      .join("Default")
      .join("Extensions")
      .join(ext_id)
      .join("1.10.0_0");
    std::fs::create_dir_all(old_dir.clone()).unwrap();
    std::fs::create_dir_all(new_dir.join("_metadata")).unwrap();
    std::fs::write(
      old_dir.join("manifest.json"),
      r#"{"name":"Muse Official","version":"1.2.0","host_permissions":["https://muse.ai/*"]}"#,
    )
    .unwrap();
    std::fs::write(
      new_dir.join("manifest.json"),
      r#"{"name":"__MSG_extName__","short_name":"Muse Browser","version":"1.10.0","host_permissions":["https://*.muse.ai/*"]}"#,
    )
    .unwrap();
    std::fs::write(new_dir.join("content.js"), "console.log('ok');").unwrap();
    std::fs::write(
      new_dir.join("_metadata").join("verified_contents.json"),
      "{}",
    )
    .unwrap();

    let detected = detect_muse_extension_in_profile(&src_profile).expect("detect muse ext");
    assert_eq!(detected.id, ext_id);
    assert_eq!(detected.version, "1.10.0");
    assert_eq!(detected.name, "Muse Browser");

    // Sync to backup profile skips `_metadata` and copies extension cleanly.
    let synced = sync_muse_extension_from_template(&src_profile, &dst_profile).expect("sync ext");
    assert_eq!(synced.id, ext_id);
    assert_eq!(synced.version, "1.10.0");
    let synced_path = PathBuf::from(&synced.path);
    assert!(synced_path.join("manifest.json").is_file());
    assert!(synced_path.join("content.js").is_file());
    assert!(!synced_path.join("_metadata").exists());

    // Build visible real Chrome launch args with `--load-extension` and default `https://muse.ai/`.
    let args = build_account_chrome_launch_args(
      9333,
      &dst_profile,
      Some("http://127.0.0.1:7890"),
      None,
      &[synced_path.clone()],
    )
    .unwrap();
    assert!(!args.iter().any(|a| a.starts_with("--headless")));
    assert!(!args.iter().any(|a| a.starts_with("--disable-extensions")));
    assert!(args.contains(&format!("--load-extension={}", synced_path.to_string_lossy())));
    assert!(args.contains(&"--proxy-server=http://127.0.0.1:7890".to_string()));
    assert_eq!(args.last().map(String::as_str), Some(MUSE_OFFICIAL_EXTENSION_URL));

    // Profile listing reports both accounts and their detected Muse extensions.
    let summaries = list_account_chrome_profiles(&base_dir);
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].account_key, "muse_backup");
    assert_eq!(summaries[0].muse_extension.as_ref().unwrap().version, "1.10.0");
    assert_eq!(summaries[1].account_key, "muse_primary");
    assert!(!summaries[0].running);

    // Symlink escape inside source extension directory must be rejected.
    #[cfg(unix)]
    {
      let outside = create_temp_file("outside-secret.txt", b"secret");
      std::os::unix::fs::symlink(&outside, new_dir.join("evil-link.txt")).unwrap();
      let dst2 = resolve_account_chrome_profile_dir(&base_dir, "muse_third").unwrap();
      assert!(sync_muse_extension_from_template(&src_profile, &dst2).is_err());
      let _ = std::fs::remove_file(&outside);
    }

    // Invalid extension ID / profile traversal rejection.
    assert!(sanitize_extension_id("../escape").is_err());
    assert!(resolve_account_chrome_profile_dir(&base_dir, "../escape").is_err());

    let _ = std::fs::remove_dir_all(&base_dir);
  }
}
