use serde::{Deserialize, Serialize};
use std::cmp::Ordering as VersionOrdering;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::Emitter;
use url::Url;

const LATEST_MANIFEST_URL: &str =
  "https://github.com/YANGXULE1412/Agent-Me/releases/latest/download/latest.json";
const RAW_MANIFEST_URL: &str =
  "https://raw.githubusercontent.com/YANGXULE1412/Agent-Me/main/updates/latest.json";
const JSDELIVR_MANIFEST_URL: &str =
  "https://cdn.jsdelivr.net/gh/YANGXULE1412/Agent-Me@main/updates/latest.json";
const GITHUB_LATEST_API_URL: &str =
  "https://api.github.com/repos/YANGXULE1412/Agent-Me/releases/latest";
const RELEASES_PAGE_URL: &str =
  "https://github.com/YANGXULE1412/Agent-Me/releases";

static UPDATE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct UpdateLockGuard;

impl UpdateLockGuard {
  fn try_acquire() -> Result<Self, String> {
    if UPDATE_IN_FLIGHT
      .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
      .is_err()
    {
      return Err("已有更新任务正在进行中".to_string());
    }
    Ok(Self)
  }
}

impl Drop for UpdateLockGuard {
  fn drop(&mut self) {
    UPDATE_IN_FLIGHT.store(false, Ordering::SeqCst);
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
  pub current_version: String,
  pub latest_version: String,
  pub has_update: bool,
  pub release_notes: String,
  pub pub_date: Option<String>,
  pub download_url: Option<String>,
  pub sha256: Option<String>,
  pub filename: Option<String>,
  pub size: Option<u64>,
  pub release_page_url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallUpdateRequest {
  pub version: String,
  pub download_url: String,
  pub sha256: Option<String>,
  pub filename: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallUpdateOutcome {
  pub status: String,
  pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
  pub stage: String,
  pub downloaded: u64,
  pub total: Option<u64>,
  pub percent: Option<u8>,
  pub message: String,
}

#[derive(Debug, Deserialize)]
struct LatestManifest {
  version: String,
  #[serde(default)]
  notes: String,
  #[serde(default)]
  pub_date: Option<String>,
  #[serde(default)]
  release_page_url: Option<String>,
  #[serde(default)]
  platforms: HashMap<String, LatestPlatformAsset>,
}

#[derive(Debug, Deserialize)]
struct LatestPlatformAsset {
  url: String,
  #[serde(default)]
  sha256: Option<String>,
  #[serde(default)]
  filename: Option<String>,
  #[serde(default)]
  size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
  tag_name: String,
  #[serde(default)]
  body: Option<String>,
  #[serde(default)]
  published_at: Option<String>,
  #[serde(default)]
  html_url: Option<String>,
  #[serde(default)]
  assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
  name: String,
  browser_download_url: String,
  size: u64,
  #[serde(default)]
  digest: Option<String>,
}

fn clean_version(raw: &str) -> &str {
  raw.trim().trim_start_matches(['v', 'V'])
}

#[derive(Debug, Eq, PartialEq)]
struct ParsedVersion {
  nums: Vec<u64>,
  is_prerelease: bool,
}

fn parse_version(raw: &str) -> ParsedVersion {
  let no_prefix = clean_version(raw);
  let no_build = no_prefix.split('+').next().unwrap_or(no_prefix);
  let (core, is_prerelease) = match no_build.split_once('-') {
    Some((c, pre)) => (c, !pre.trim().is_empty()),
    None => (no_build, false),
  };
  let nums = core
    .split('.')
    .map(|seg| seg.trim().parse::<u64>().unwrap_or(0))
    .collect();
  ParsedVersion { nums, is_prerelease }
}

fn is_newer_version(current: &str, latest: &str) -> bool {
  let c = parse_version(current);
  let l = parse_version(latest);
  let max_len = c.nums.len().max(l.nums.len());
  for i in 0..max_len {
    let cv = *c.nums.get(i).unwrap_or(&0);
    let lv = *l.nums.get(i).unwrap_or(&0);
    if lv != cv {
      return lv > cv;
    }
  }
  c.is_prerelease && !l.is_prerelease
}

fn compare_versions(left: &str, right: &str) -> VersionOrdering {
  let l = parse_version(left);
  let r = parse_version(right);
  let max_len = l.nums.len().max(r.nums.len());
  for i in 0..max_len {
    let lv = *l.nums.get(i).unwrap_or(&0);
    let rv = *r.nums.get(i).unwrap_or(&0);
    if lv != rv {
      return lv.cmp(&rv);
    }
  }
  match (l.is_prerelease, r.is_prerelease) {
    (true, false) => VersionOrdering::Less,
    (false, true) => VersionOrdering::Greater,
    _ => VersionOrdering::Equal,
  }
}

fn select_best_manifest_candidate(
  candidates: Vec<UpdateCheckResult>,
) -> Option<UpdateCheckResult> {
  let mut candidates = candidates.into_iter();
  let mut best = candidates.next()?;
  for candidate in candidates {
    let version_order = compare_versions(&candidate.latest_version, &best.latest_version);
    let prefer_same_version = version_order == VersionOrdering::Equal
      && ((candidate.download_url.is_some() && best.download_url.is_none())
        || (candidate.has_update && !best.has_update));
    if version_order == VersionOrdering::Greater || prefer_same_version {
      best = candidate;
    }
  }
  Some(best)
}

fn is_allowed_github_host(host: &str) -> bool {
  let lower = host.to_ascii_lowercase();
  lower == "github.com"
    || lower.ends_with(".github.com")
    || lower == "githubusercontent.com"
    || lower.ends_with(".githubusercontent.com")
}

fn validate_download_url(raw: &str) -> Result<Url, String> {
  let parsed = Url::parse(raw.trim()).map_err(|_| "无效的更新包下载地址".to_string())?;
  if parsed.scheme() != "https" {
    return Err("仅允许通过 HTTPS 下载更新包".to_string());
  }
  let host = parsed.host_str().ok_or_else(|| "更新地址缺少主机名".to_string())?;
  if !is_allowed_github_host(host) {
    return Err(format!("不支持的更新源主机: {host}"));
  }
  Ok(parsed)
}

fn sanitize_filename(raw: Option<&str>, fallback: &str) -> String {
  let base = raw
    .unwrap_or("")
    .rsplit(['/', '\\'])
    .next()
    .unwrap_or("")
    .trim();
  let cleaned: String = base
    .chars()
    .map(|c| {
      if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
        c
      } else {
        '_'
      }
    })
    .collect();
  let trimmed = cleaned.trim_start_matches('.').to_string();
  if trimmed.is_empty() || trimmed == ".." {
    fallback.to_string()
  } else {
    trimmed
  }
}

fn default_filename_for_platform(version: &str, url: &str) -> String {
  let from_url = Url::parse(url)
    .ok()
    .and_then(|u| u.path_segments().and_then(|mut s| s.next_back().map(str::to_string)));
  if let Some(name) = from_url {
    if !name.trim().is_empty() {
      return sanitize_filename(Some(&name), "update.bin");
    }
  }
  let ver = clean_version(version);
  match crate::platform::current_platform_name() {
    "macos" => format!("agent-me-{ver}-macos.app.tar.gz"),
    "windows" => format!("agent-me-{ver}-windows-setup.exe"),
    "android" => format!("agent-me-{ver}-android.apk"),
    "ios" => "agent-me-ios-unsigned.ipa".to_string(),
    _ => format!("agent-me-{ver}.bin"),
  }
}

fn select_github_asset<'a>(assets: &'a [GithubAsset], platform: &str) -> Option<&'a GithubAsset> {
  match platform {
    "macos" => assets
      .iter()
      .find(|a| a.name.to_ascii_lowercase().ends_with(".app.tar.gz"))
      .or_else(|| {
        assets
          .iter()
          .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
      }),
    "windows" => assets
      .iter()
      .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
      .or_else(|| {
        assets
          .iter()
          .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
      }),
    "android" => assets
      .iter()
      .find(|a| a.name.to_ascii_lowercase().ends_with("-release.apk"))
      .or_else(|| {
        assets
          .iter()
          .find(|a| a.name.to_ascii_lowercase().ends_with(".apk"))
      }),
    "ios" => assets
      .iter()
      .find(|a| a.name.to_ascii_lowercase().ends_with("-ios-unsigned.ipa"))
      .or_else(|| {
        assets
          .iter()
          .find(|a| a.name.to_ascii_lowercase().ends_with(".ipa"))
      }),
    _ => None,
  }
}

fn extract_sha256_digest(raw: Option<&str>) -> Option<String> {
  let clean = raw?.trim();
  if clean.is_empty() {
    return None;
  }
  let hex = clean
    .strip_prefix("sha256:")
    .or_else(|| clean.strip_prefix("SHA256:"))
    .unwrap_or(clean)
    .trim();
  if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
    Some(hex.to_ascii_lowercase())
  } else {
    None
  }
}

fn build_http_client(user_agent: &str, timeout_secs: u64) -> Result<reqwest::Client, String> {
  crate::platform::new_reqwest_client_builder()
    .user_agent(user_agent)
    .connect_timeout(std::time::Duration::from_secs(15))
    .timeout(std::time::Duration::from_secs(timeout_secs))
    .redirect(reqwest::redirect::Policy::limited(10))
    .build()
    .map_err(|e| format!("创建网络客户端失败: {e}"))
}

async fn fetch_text_with_status(
  app: &AppHandle,
  url: &str,
  user_agent: &str,
  accept: Option<&str>,
) -> Result<(u16, String), String> {
  #[cfg(desktop)]
  {
    let _ = app;
    let client = build_http_client(user_agent, 25)?;
    let mut req = client.get(url);
    if let Some(acc) = accept {
      req = req.header("Accept", acc);
    }
    let resp = req
      .send()
      .await
      .map_err(|e| format!("检查更新网络请求失败: {e}"))?;
    if resp.url().scheme() != "https" {
      return Err("更新响应重定向到了非 HTTPS 地址".to_string());
    }
    let status = resp.status().as_u16();
    let body = resp
      .text()
      .await
      .map_err(|e| format!("读取更新响应内容失败: {e}"))?;
    Ok((status, body))
  }

  #[cfg(mobile)]
  {
    let res = crate::platform::mobile::fetch_text(app, url, user_agent, accept).await?;
    Ok((res.status, res.body))
  }
}

pub async fn check_for_updates(app: &AppHandle) -> Result<UpdateCheckResult, String> {
  let current_version = app.package_info().version.to_string();
  let platform_key = crate::platform::current_platform_name();
  let user_agent = format!("agent-me/{current_version}");
  let mut manifest_candidates = Vec::new();

  for manifest_url in [LATEST_MANIFEST_URL, RAW_MANIFEST_URL, JSDELIVR_MANIFEST_URL] {
    if let Ok((200..=299, body)) =
      fetch_text_with_status(app, manifest_url, &user_agent, Some("application/json")).await
    {
      if let Ok(manifest) = serde_json::from_str::<LatestManifest>(&body) {
        let latest_version = clean_version(&manifest.version).to_string();
        let asset = manifest.platforms.get(platform_key);
        let download_url = asset
          .map(|a| a.url.trim().to_string())
          .filter(|u| !u.is_empty());
        let has_update = is_newer_version(&current_version, &latest_version);
        let res = UpdateCheckResult {
          current_version: current_version.clone(),
          latest_version: if latest_version.is_empty() {
            current_version.clone()
          } else {
            latest_version
          },
          has_update,
          release_notes: manifest.notes,
          pub_date: manifest.pub_date,
          download_url: download_url.clone(),
          sha256: asset.and_then(|a| extract_sha256_digest(a.sha256.as_deref())),
          filename: asset.and_then(|a| a.filename.clone()),
          size: asset.and_then(|a| a.size),
          release_page_url: manifest
            .release_page_url
            .unwrap_or_else(|| RELEASES_PAGE_URL.to_string()),
        };
        manifest_candidates.push(res);
      }
    }
  }

  let fallback_without_asset = select_best_manifest_candidate(manifest_candidates);
  if let Some(candidate) = fallback_without_asset.as_ref() {
    if candidate.has_update && candidate.download_url.is_some() {
      return Ok(candidate.clone());
    }
  }

  let api_fetch = fetch_text_with_status(
    app,
    GITHUB_LATEST_API_URL,
    &user_agent,
    Some("application/vnd.github+json"),
  )
  .await;

  let (status, body) = match api_fetch {
    Ok(pair) => pair,
    Err(err) => {
      if let Some(fallback) = fallback_without_asset {
        return Ok(fallback);
      }
      return Err(err);
    }
  };

  if status == 404 {
    if let Some(fallback) = fallback_without_asset {
      return Ok(fallback);
    }
    return Ok(UpdateCheckResult {
      current_version: current_version.clone(),
      latest_version: current_version,
      has_update: false,
      release_notes: "当前仓库尚未发布任何 GitHub Release 版本。".to_string(),
      pub_date: None,
      download_url: None,
      sha256: None,
      filename: None,
      size: None,
      release_page_url: RELEASES_PAGE_URL.to_string(),
    });
  }

  if !(200..=299).contains(&status) {
    if let Some(fallback) = fallback_without_asset {
      return Ok(fallback);
    }
    return Err(format!("检查更新失败（GitHub API HTTP {status}）"));
  }

  let release: GithubRelease = match serde_json::from_str(&body) {
    Ok(r) => r,
    Err(e) => {
      if let Some(fallback) = fallback_without_asset {
        return Ok(fallback);
      }
      return Err(format!("解析更新信息失败: {e}"));
    }
  };
  let latest_version = clean_version(&release.tag_name).to_string();
  let has_update = is_newer_version(&current_version, &latest_version);
  let asset = select_github_asset(&release.assets, platform_key);
  let api_result = UpdateCheckResult {
    current_version: current_version.clone(),
    latest_version: if latest_version.is_empty() {
      current_version
    } else {
      latest_version
    },
    has_update,
    release_notes: release.body.unwrap_or_default(),
    pub_date: release.published_at,
    download_url: asset.map(|a| a.browser_download_url.clone()),
    sha256: asset.and_then(|a| extract_sha256_digest(a.digest.as_deref())),
    filename: asset.map(|a| a.name.clone()),
    size: asset.map(|a| a.size),
    release_page_url: release
      .html_url
      .unwrap_or_else(|| RELEASES_PAGE_URL.to_string()),
  };
  if api_result.download_url.is_none() {
    if let Some(fallback) = fallback_without_asset {
      if !api_result.has_update || is_newer_version(&api_result.latest_version, &fallback.latest_version) {
        return Ok(fallback);
      }
    }
  }
  Ok(api_result)
}

#[cfg(desktop)]
fn emit_progress(
  app: &AppHandle,
  stage: &str,
  downloaded: u64,
  total: Option<u64>,
  percent: Option<u8>,
  message: &str,
) {
  let _ = app.emit(
    "update-progress",
    UpdateProgressEvent {
      stage: stage.to_string(),
      downloaded,
      total,
      percent,
      message: message.to_string(),
    },
  );
}

#[cfg(desktop)]
async fn download_to_updates_cache(
  app: &AppHandle,
  url: &str,
  expected_sha256: Option<&str>,
  filename: &str,
  user_agent: &str,
) -> Result<(std::path::PathBuf, u64), String> {
  use sha2::{Digest, Sha256};
  use std::io::Write;
  use tauri::Manager;

  let cache_root = app
    .path()
    .app_cache_dir()
    .map_err(|e| format!("获取缓存目录失败: {e}"))?;
  let updates_dir = cache_root.join("updates");
  std::fs::create_dir_all(&updates_dir).map_err(|e| format!("创建更新目录失败: {e}"))?;

  let dest_path = updates_dir.join(filename);
  let expected_hex = extract_sha256_digest(expected_sha256);

  if let Some(ref want) = expected_hex {
    if dest_path.is_file() {
      if let Ok(actual) = compute_file_sha256_hex(&dest_path) {
        if actual == *want {
          let len = std::fs::metadata(&dest_path).map(|m| m.len()).unwrap_or(0);
          return Ok((dest_path, len));
        }
      }
    }
  }

  let part_path = updates_dir.join(format!("{filename}.part"));
  let _ = std::fs::remove_file(&part_path);

  emit_progress(app, "downloading", 0, None, Some(0), "正在连接下载服务器...");

  let client = build_http_client(user_agent, 600)?;
  let mut resp = client
    .get(url)
    .send()
    .await
    .map_err(|e| format!("下载更新包失败: {e}"))?;

  if resp.url().scheme() != "https" {
    return Err("下载响应重定向到了非 HTTPS 地址".to_string());
  }
  if !resp.status().is_success() {
    return Err(format!("下载更新包失败（HTTP {}）", resp.status().as_u16()));
  }

  let total = resp.content_length().filter(|&n| n > 0);
  let mut file =
    std::fs::File::create(&part_path).map_err(|e| format!("创建临时更新文件失败: {e}"))?;
  let mut hasher = Sha256::new();
  let mut downloaded: u64 = 0;
  let mut last_emit = std::time::Instant::now();
  let mut last_percent: Option<u8> = None;

  while let Some(chunk) = resp
    .chunk()
    .await
    .map_err(|e| {
      let _ = std::fs::remove_file(&part_path);
      format!("读取下载数据失败: {e}")
    })?
  {
    file.write_all(&chunk).map_err(|e| {
      let _ = std::fs::remove_file(&part_path);
      format!("写入临时更新文件失败: {e}")
    })?;
    hasher.update(&chunk);
    downloaded = downloaded.saturating_add(chunk.len() as u64);

    let pct = total.map(|t| ((downloaded.saturating_mul(100)) / t).min(100) as u8);
    if last_emit.elapsed() >= std::time::Duration::from_millis(150) || (pct.is_some() && pct != last_percent) {
      last_emit = std::time::Instant::now();
      last_percent = pct;
      emit_progress(app, "downloading", downloaded, total, pct, "正在下载更新包...");
    }
  }

  file.flush().map_err(|e| format!("刷新缓存失败: {e}"))?;
  drop(file);

  emit_progress(
    app,
    "verifying",
    downloaded,
    total.or(Some(downloaded)),
    Some(100),
    "正在校验更新包完整性...",
  );

  let actual_hex = format!("{:x}", hasher.finalize());
  if let Some(want) = expected_hex {
    if actual_hex != want {
      let _ = std::fs::remove_file(&part_path);
      return Err("更新包 SHA-256 校验失败，请重试".to_string());
    }
  }

  if dest_path.exists() {
    let _ = std::fs::remove_file(&dest_path);
  }
  std::fs::rename(&part_path, &dest_path).map_err(|e| {
    let _ = std::fs::remove_file(&part_path);
    format!("保存更新包失败: {e}")
  })?;

  if let Ok(entries) = std::fs::read_dir(&updates_dir) {
    for entry in entries.flatten() {
      let p = entry.path();
      if p != dest_path {
        if p.is_dir() {
          let _ = std::fs::remove_dir_all(&p);
        } else {
          let _ = std::fs::remove_file(&p);
        }
      }
    }
  }

  Ok((dest_path, downloaded))
}

#[cfg(desktop)]
fn compute_file_sha256_hex(path: &std::path::Path) -> Result<String, std::io::Error> {
  use sha2::{Digest, Sha256};
  use std::io::Read;

  let mut file = std::fs::File::open(path)?;
  let mut hasher = Sha256::new();
  let mut buf = [0u8; 16 * 1024];
  loop {
    let n = file.read(&mut buf)?;
    if n == 0 {
      break;
    }
    hasher.update(&buf[..n]);
  }
  Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(target_os = "ios")]
async fn verify_ios_update_sha256(
  url: &Url,
  expected_sha256: &str,
  user_agent: &str,
) -> Result<u64, String> {
  let client = build_http_client(user_agent, 600)?;
  let mut resp = client
    .get(url.clone())
    .send()
    .await
    .map_err(|e| format!("下载更新包失败: {e}"))?;
  if resp.url().scheme() != "https" {
    return Err("下载响应重定向到了非 HTTPS 地址".to_string());
  }
  if !resp.status().is_success() {
    return Err(format!("下载更新包失败（HTTP {}）", resp.status().as_u16()));
  }

  use sha2::{Digest, Sha256};
  let mut hasher = Sha256::new();
  let mut downloaded = 0u64;
  while let Some(chunk) = resp
    .chunk()
    .await
    .map_err(|e| format!("读取更新包失败: {e}"))?
  {
    hasher.update(&chunk);
    downloaded = downloaded.saturating_add(chunk.len() as u64);
  }
  let actual = format!("{:x}", hasher.finalize());
  if actual != expected_sha256 {
    return Err("更新包 SHA-256 校验失败，请重试".to_string());
  }
  Ok(downloaded)
}

#[cfg(target_os = "macos")]
fn find_current_app_bundle() -> Option<std::path::PathBuf> {
  let exe = std::env::current_exe().ok()?;
  let mut cur = exe.as_path();
  while let Some(parent) = cur.parent() {
    if parent
      .extension()
      .and_then(|s| s.to_str())
      .map(|ext| ext.eq_ignore_ascii_case("app"))
      .unwrap_or(false)
    {
      return Some(parent.to_path_buf());
    }
    cur = parent;
  }
  None
}

#[cfg(target_os = "macos")]
fn has_write_permission(dir: &std::path::Path) -> bool {
  let probe = dir.join(format!(".maam-write-probe-{}", std::process::id()));
  match std::fs::OpenOptions::new()
    .write(true)
    .create_new(true)
    .open(&probe)
  {
    Ok(_) => {
      let _ = std::fs::remove_file(&probe);
      true
    }
    Err(_) => false,
  }
}

#[cfg(target_os = "macos")]
async fn install_macos_update(
  app: &AppHandle,
  dest_path: &std::path::Path,
  downloaded: u64,
) -> Result<InstallUpdateOutcome, String> {
  let lower_name = dest_path
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or("")
    .to_ascii_lowercase();

  if lower_name.ends_with(".dmg") {
    open::that_detached(dest_path).map_err(|e| format!("打开 DMG 安装包失败: {e}"))?;
    let msg = "已打开 DMG 镜像，请将应用拖入 Applications 完成覆盖安装";
    emit_progress(app, "ready", downloaded, Some(downloaded), Some(100), msg);
    return Ok(InstallUpdateOutcome {
      status: "installer_launched".to_string(),
      message: msg.to_string(),
    });
  }

  emit_progress(
    app,
    "installing",
    downloaded,
    Some(downloaded),
    Some(100),
    "正在解压新版本应用...",
  );

  let parent_dir = dest_path
    .parent()
    .ok_or_else(|| "更新包路径异常".to_string())?
    .to_path_buf();
  let extract_dir = parent_dir.join(format!(
    "extract-{}",
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_secs())
      .unwrap_or(0)
  ));
  let archive_path = dest_path.to_path_buf();
  let extract_dir_for_task = extract_dir.clone();

  let extracted_app = tokio::task::spawn_blocking(move || -> Result<std::path::PathBuf, String> {
    if extract_dir_for_task.exists() {
      let _ = std::fs::remove_dir_all(&extract_dir_for_task);
    }
    std::fs::create_dir_all(&extract_dir_for_task)
      .map_err(|e| format!("创建解压目录失败: {e}"))?;

    let status = std::process::Command::new("/usr/bin/tar")
      .arg("-xzf")
      .arg(&archive_path)
      .arg("-C")
      .arg(&extract_dir_for_task)
      .status()
      .map_err(|e| format!("调用 tar 解压失败: {e}"))?;

    if !status.success() {
      return Err("解压更新压缩包失败".to_string());
    }

    let mut found_app = None;
    for entry in std::fs::read_dir(&extract_dir_for_task)
      .map_err(|e| format!("扫描解压目录失败: {e}"))?
      .flatten()
    {
      let p = entry.path();
      if p.is_dir()
        && p
          .extension()
          .and_then(|s| s.to_str())
          .map(|ext| ext.eq_ignore_ascii_case("app"))
          .unwrap_or(false)
      {
        found_app = Some(p);
        break;
      }
    }

    let app_bundle = found_app.ok_or_else(|| "更新包中未找到 .app 应用目录".to_string())?;
    let _ = std::process::Command::new("/usr/bin/xattr")
      .args(["-dr", "com.apple.quarantine"])
      .arg(&app_bundle)
      .status();
    Ok(app_bundle)
  })
  .await
  .map_err(|e| format!("解压任务中断: {e}"))??;

  let Some(current_app) = find_current_app_bundle() else {
    open::that_detached(&extract_dir).map_err(|e| format!("打开新版本目录失败: {e}"))?;
    let msg = "当前处于开发运行模式，已解压新版本到目录，请手动替换";
    emit_progress(app, "ready", downloaded, Some(downloaded), Some(100), msg);
    return Ok(InstallUpdateOutcome {
      status: "installer_launched".to_string(),
      message: msg.to_string(),
    });
  };

  let app_parent = current_app
    .parent()
    .ok_or_else(|| "无法定位当前应用所在目录".to_string())?;
  if !has_write_permission(app_parent) {
    open::that_detached(&extract_dir).map_err(|e| format!("打开新版本目录失败: {e}"))?;
    let msg = "当前应用目录无写入权限，已打开新版本所在目录，请手动拖入替换";
    emit_progress(app, "ready", downloaded, Some(downloaded), Some(100), msg);
    return Ok(InstallUpdateOutcome {
      status: "installer_launched".to_string(),
      message: msg.to_string(),
    });
  }

  let swap_script = build_macos_swap_script();

  std::process::Command::new("/bin/sh")
    .arg("-c")
    .arg(swap_script)
    .arg("_")
    .arg(std::process::id().to_string())
    .arg(&extracted_app)
    .arg(&current_app)
    .arg(&extract_dir)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .spawn()
    .map_err(|e| format!("启动覆盖更新进程失败: {e}"))?;

  let msg = "更新已就绪，正在重启应用...";
  emit_progress(app, "ready", downloaded, Some(downloaded), Some(100), msg);

  let app_clone = app.clone();
  tauri::async_runtime::spawn(async move {
    use tauri::Manager as _;
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    if let Some(mgr) = app_clone.try_state::<std::sync::Arc<crate::session_manager::SessionManager>>() {
      if let Err(err) = mgr.flush_pending_store_save().await {
        crate::applog!("[updater] 重启前保存配置失败: {err}");
      }
    }
    crate::mark_quit_requested();
    crate::cleanup_tray_before_exit(&app_clone);
    app_clone.exit(0);
  });

  Ok(InstallUpdateOutcome {
    status: "restarting".to_string(),
    message: msg.to_string(),
  })
}

/// 安装包要替换 sing-box / xray 的可执行文件，所以先停掉后台代理再启动安装程序。
/// 安装程序没能启动时软件会继续运行，必须按当前配置把代理拉回来，否则所有走代理的账号都会断线。
#[cfg(any(windows, test))]
async fn launch_installer_with_sidecars_stopped<Fut>(
  stop_sidecars: impl FnOnce(),
  launch_installer: impl FnOnce() -> std::io::Result<()>,
  restore_sidecars: impl FnOnce() -> Fut,
) -> Result<(), String>
where
  Fut: std::future::Future<Output = Result<(), String>>,
{
  stop_sidecars();
  if let Err(err) = launch_installer() {
    if let Err(restore_err) = restore_sidecars().await {
      crate::applog!("[updater] 安装程序启动失败后恢复后台代理也失败: {restore_err}");
    }
    return Err(format!("启动安装程序失败: {err}"));
  }
  Ok(())
}

#[cfg(windows)]
async fn install_windows_update(
  app: &AppHandle,
  dest_path: &std::path::Path,
  downloaded: u64,
) -> Result<InstallUpdateOutcome, String> {
  use tauri::Manager as _;

  let lower_name = dest_path
    .file_name()
    .and_then(|n| n.to_str())
    .unwrap_or("")
    .to_ascii_lowercase();
  if !lower_name.ends_with(".exe") {
    return Err("不支持的 Windows 安装包格式".to_string());
  }

  emit_progress(
    app,
    "installing",
    downloaded,
    Some(downloaded),
    Some(100),
    "正在停止后台代理并启动安装程序...",
  );

  let mgr = app
    .try_state::<std::sync::Arc<crate::session_manager::SessionManager>>()
    .map(|state| std::sync::Arc::clone(state.inner()));
  if let Some(mgr) = mgr.as_ref() {
    if let Err(err) = mgr.flush_pending_store_save().await {
      crate::applog!("[updater] 更新前保存配置失败: {err}");
    }
  }

  launch_installer_with_sidecars_stopped(
    crate::singbox_sidecar::shutdown_all,
    || {
      std::process::Command::new(dest_path)
        .args(["/P", "/UPDATE", "/R"])
        .spawn()
        .map(|_| ())
    },
    move || async move {
      match mgr {
        Some(mgr) => mgr.sync_singbox_runtime(app).await,
        None => Ok(()),
      }
    },
  )
  .await?;

  let msg = "已启动安装程序，正在退出并完成替换...";
  emit_progress(app, "ready", downloaded, Some(downloaded), Some(100), msg);

  let app_clone = app.clone();
  tauri::async_runtime::spawn(async move {
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    crate::mark_quit_requested();
    crate::cleanup_tray_before_exit(&app_clone);
    app_clone.exit(0);
  });

  Ok(InstallUpdateOutcome {
    status: "restarting".to_string(),
    message: msg.to_string(),
  })
}

pub async fn download_and_install_update(
  app: &AppHandle,
  req: InstallUpdateRequest,
) -> Result<InstallUpdateOutcome, String> {
  let validated_url = validate_download_url(&req.download_url)?;
  let _guard = UpdateLockGuard::try_acquire()?;
  let current_version = app.package_info().version.to_string();
  let user_agent = format!("multi-agent-account-manager/{current_version}");
  let fallback_name = default_filename_for_platform(&req.version, validated_url.as_str());
  let filename = sanitize_filename(req.filename.as_deref(), &fallback_name);

  #[cfg(target_os = "android")]
  {
    let sha = extract_sha256_digest(req.sha256.as_deref());
    let res = crate::platform::mobile::download_and_install_apk(
      app,
      validated_url.as_str(),
      sha.as_deref(),
      &filename,
      &user_agent,
    )
    .await?;
    Ok(InstallUpdateOutcome {
      status: res.status,
      message: res.message,
    })
  }

  #[cfg(target_os = "ios")]
  {
    let _ = filename;
    let expected_sha256 = extract_sha256_digest(req.sha256.as_deref())
      .ok_or_else(|| "更新包缺少有效 SHA-256，已阻止安装".to_string())?;
    let _downloaded = verify_ios_update_sha256(&validated_url, &expected_sha256, &user_agent).await?;
    crate::platform::mobile::open_external_url(app, validated_url.as_str()).await?;
    Ok(InstallUpdateOutcome {
      status: "installer_launched".to_string(),
      message: "已校验新版 IPA，并在 Safari 打开下载地址，下载后请通过自签工具覆盖安装".to_string(),
    })
  }

  #[cfg(desktop)]
  {
    let (dest_path, downloaded) = match download_to_updates_cache(
      app,
      validated_url.as_str(),
      req.sha256.as_deref(),
      &filename,
      &user_agent,
    )
    .await
    {
      Ok(pair) => pair,
      Err(err) => {
        emit_progress(app, "error", 0, None, None, &err);
        return Err(err);
      }
    };

    #[cfg(target_os = "macos")]
    {
      match install_macos_update(app, &dest_path, downloaded).await {
        Ok(outcome) => Ok(outcome),
        Err(err) => {
          emit_progress(app, "error", downloaded, Some(downloaded), None, &err);
          Err(err)
        }
      }
    }

    #[cfg(windows)]
    {
      match install_windows_update(app, &dest_path, downloaded).await {
        Ok(outcome) => Ok(outcome),
        Err(err) => {
          emit_progress(app, "error", downloaded, Some(downloaded), None, &err);
          Err(err)
        }
      }
    }

    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
      open::that_detached(&dest_path).map_err(|e| format!("打开更新文件失败: {e}"))?;
      let msg = "已下载更新包并打开文件";
      emit_progress(app, "ready", downloaded, Some(downloaded), Some(100), msg);
      Ok(InstallUpdateOutcome {
        status: "installer_launched".to_string(),
        message: msg.to_string(),
      })
    }
  }
}

pub async fn open_external_url(app: &AppHandle, raw_url: &str) -> Result<(), String> {
  let parsed = Url::parse(raw_url.trim()).map_err(|_| "无效的链接地址".to_string())?;
  if parsed.scheme() != "https" {
    return Err("仅支持打开 HTTPS 链接".to_string());
  }

  #[cfg(desktop)]
  {
    let _ = app;
    let clean_url = parsed.as_str().to_string();
    tokio::task::spawn_blocking(move || crate::platform::open_external_browser(&clean_url))
      .await
      .map_err(|e| format!("拉起系统浏览器任务异常: {e}"))?
  }

  #[cfg(mobile)]
  {
    crate::platform::mobile::open_external_url(app, parsed.as_str()).await
  }
}

#[cfg(target_os = "macos")]
fn build_macos_swap_script() -> &'static str {
  r#"pid="$1"
src_app="$2"
dst_app="$3"
extract_dir="$4"
open_cmd="${MAAM_OPEN_CMD:-/usr/bin/open}"
proc_check_cmd="${MAAM_PROCESS_CHECK_CMD:-}"
poll_attempts="${MAAM_LAUNCH_POLL_ATTEMPTS:-12}"
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 100 ]; do
  sleep 0.1
  i=$((i + 1))
done
backup="${dst_app}.maam-backup.$$"
rm -rf "$backup" 2>/dev/null || true
if [ -e "$dst_app" ]; then
  mv "$dst_app" "$backup" || exit 1
fi
rollback_old() {
  broken="${dst_app}.maam-failed.$$"
  rm -rf "$broken" 2>/dev/null || true
  if [ -e "$dst_app" ]; then
    mv "$dst_app" "$broken" 2>/dev/null || rm -rf "$dst_app" 2>/dev/null || true
  fi
  if [ -e "$backup" ]; then
    mv "$backup" "$dst_app" 2>/dev/null || true
  fi
  rm -rf "$broken" 2>/dev/null || true
  if [ -e "$dst_app" ]; then
    "$open_cmd" -n "$dst_app" 2>/dev/null || true
  fi
}
if mv "$src_app" "$dst_app"; then
  if [ -z "$MAAM_OPEN_CMD" ]; then
    /usr/bin/xattr -dr com.apple.quarantine "$dst_app" 2>/dev/null || true
  fi
  if ! "$open_cmd" -n "$dst_app"; then
    rollback_old
    exit 1
  fi
  verified=0
  j=0
  while [ "$j" -lt "$poll_attempts" ]; do
    if [ -n "$proc_check_cmd" ]; then
      if sh -c "$proc_check_cmd" >/dev/null 2>&1; then
        sleep 0.2
        if sh -c "$proc_check_cmd" >/dev/null 2>&1; then
          verified=1
          break
        fi
      fi
    elif /usr/bin/pgrep -f "$dst_app/Contents/MacOS/" >/dev/null 2>&1; then
      sleep 1
      if /usr/bin/pgrep -f "$dst_app/Contents/MacOS/" >/dev/null 2>&1; then
        verified=1
        break
      fi
    fi
    sleep 0.5
    j=$((j + 1))
  done
  if [ "$verified" -eq 1 ]; then
    rm -rf "$backup" "$extract_dir" 2>/dev/null || true
    exit 0
  fi
  rollback_old
  exit 1
else
  if [ -e "$backup" ] && [ ! -e "$dst_app" ]; then
    mv "$backup" "$dst_app" 2>/dev/null || true
  fi
  exit 1
fi"#
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn installer_that_fails_to_start_brings_the_stopped_proxies_back() {
    use std::sync::atomic::AtomicUsize;
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let restores = std::sync::Arc::new(AtomicUsize::new(0));

    let (ev_stop, ev_launch, ev_restore, restore_count) =
      (events.clone(), events.clone(), events.clone(), restores.clone());
    let res = launch_installer_with_sidecars_stopped(
      move || ev_stop.lock().unwrap().push("stop"),
      move || {
        ev_launch.lock().unwrap().push("launch");
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "blocked by antivirus"))
      },
      move || async move {
        ev_restore.lock().unwrap().push("restore");
        restore_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
      },
    )
    .await;

    let err = res.expect_err("a failed launch must be reported");
    assert!(err.contains("启动安装程序失败"), "{err}");
    assert_eq!(*events.lock().unwrap(), vec!["stop", "launch", "restore"]);
    assert_eq!(restores.load(Ordering::SeqCst), 1);
  }

  #[tokio::test]
  async fn installer_that_starts_leaves_the_proxies_stopped() {
    let restored = std::sync::Arc::new(AtomicBool::new(false));
    let restored_flag = restored.clone();
    let res = launch_installer_with_sidecars_stopped(
      || {},
      || Ok(()),
      move || async move {
        restored_flag.store(true, Ordering::SeqCst);
        Ok(())
      },
    )
    .await;
    assert!(res.is_ok());
    assert!(!restored.load(Ordering::SeqCst), "the installer must replace the sidecar binaries");
  }

  #[test]
  fn updater_sources_point_to_agent_me_repo() {
    assert_eq!(
      LATEST_MANIFEST_URL,
      "https://github.com/YANGXULE1412/Agent-Me/releases/latest/download/latest.json"
    );
    assert_eq!(
      RAW_MANIFEST_URL,
      "https://raw.githubusercontent.com/YANGXULE1412/Agent-Me/main/updates/latest.json"
    );
    assert!(JSDELIVR_MANIFEST_URL.contains("YANGXULE1412/Agent-Me"));
  }

  #[test]
  fn version_comparison_and_url_validation_work() {
    assert!(is_newer_version("0.6.1", "0.7.0"));
    assert!(!is_newer_version("0.7.0", "0.7.0"));
    assert!(validate_download_url(
      "https://github.com/YANGXULE1412/Agent-Me/releases/download/v0.7.0/agent-me-macos-arm64.app.tar.gz"
    )
    .is_ok());
    assert!(validate_download_url("http://github.com/evil.zip").is_err());
    assert!(validate_download_url("https://evil.example.com/app.zip").is_err());
  }

  #[test]
  fn update_manifest_selection_prefers_newer_mirror() {
    let candidate = |version: &str, download_url: Option<&str>| UpdateCheckResult {
      current_version: "0.8.20".to_string(),
      latest_version: version.to_string(),
      has_update: is_newer_version("0.8.20", version),
      release_notes: String::new(),
      pub_date: None,
      download_url: download_url.map(str::to_string),
      sha256: None,
      filename: None,
      size: None,
      release_page_url: RELEASES_PAGE_URL.to_string(),
    };

    let selected = select_best_manifest_candidate(vec![
      candidate("0.8.20", Some("https://github.com/current")),
      candidate("0.8.21", Some("https://github.com/new")),
    ])
    .expect("manifest candidate");
    assert_eq!(selected.latest_version, "0.8.21");
    assert_eq!(selected.download_url.as_deref(), Some("https://github.com/new"));
  }

  #[test]
  fn update_manifest_selection_keeps_newer_candidate_without_asset_for_api_fallback() {
    let candidate = |version: &str, download_url: Option<&str>| UpdateCheckResult {
      current_version: "0.8.20".to_string(),
      latest_version: version.to_string(),
      has_update: is_newer_version("0.8.20", version),
      release_notes: String::new(),
      pub_date: None,
      download_url: download_url.map(str::to_string),
      sha256: None,
      filename: None,
      size: None,
      release_page_url: RELEASES_PAGE_URL.to_string(),
    };

    let selected = select_best_manifest_candidate(vec![
      candidate("0.8.21", None),
      candidate("0.8.20", Some("https://github.com/current")),
    ])
    .expect("manifest candidate");
    assert_eq!(selected.latest_version, "0.8.21");
    assert!(selected.download_url.is_none());
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn macos_swap_script_keeps_backup_until_launch_verified_and_rolls_back_on_failure() {
    let dir = std::env::temp_dir().join(format!("maam-updater-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let dst = dir.join("AgentMe.app");
    let src_fail = dir.join("NewFail.app");
    let extract_fail = dir.join("extract_fail");
    std::fs::create_dir_all(dst.join("Contents/MacOS")).unwrap();
    std::fs::write(dst.join("Contents/MacOS/ver"), "old").unwrap();
    std::fs::create_dir_all(src_fail.join("Contents/MacOS")).unwrap();
    std::fs::write(src_fail.join("Contents/MacOS/ver"), "new-broken").unwrap();
    std::fs::create_dir_all(&extract_fail).unwrap();

    // Case 1: launch/process verification fails -> rolls back to old app and exits non-zero
    let status_fail = std::process::Command::new("/bin/sh")
      .arg("-c")
      .arg(build_macos_swap_script())
      .arg("_")
      .arg("999999")
      .arg(&src_fail)
      .arg(&dst)
      .arg(&extract_fail)
      .env("MAAM_OPEN_CMD", "true")
      .env("MAAM_PROCESS_CHECK_CMD", "false")
      .env("MAAM_LAUNCH_POLL_ATTEMPTS", "2")
      .status()
      .unwrap();
    assert!(!status_fail.success());
    assert_eq!(std::fs::read_to_string(dst.join("Contents/MacOS/ver")).unwrap(), "old");
    let leftover_backups = std::fs::read_dir(&dir)
      .unwrap()
      .flatten()
      .filter(|e| e.file_name().to_string_lossy().contains("maam-backup"))
      .count();
    assert_eq!(leftover_backups, 0);

    // Case 2: launch/process verification succeeds -> keeps new app and cleans backup & extract_dir
    let src_ok = dir.join("NewOk.app");
    let extract_ok = dir.join("extract_ok");
    std::fs::create_dir_all(src_ok.join("Contents/MacOS")).unwrap();
    std::fs::write(src_ok.join("Contents/MacOS/ver"), "new-ok").unwrap();
    std::fs::create_dir_all(&extract_ok).unwrap();

    let status_ok = std::process::Command::new("/bin/sh")
      .arg("-c")
      .arg(build_macos_swap_script())
      .arg("_")
      .arg("999999")
      .arg(&src_ok)
      .arg(&dst)
      .arg(&extract_ok)
      .env("MAAM_OPEN_CMD", "true")
      .env("MAAM_PROCESS_CHECK_CMD", "true")
      .env("MAAM_LAUNCH_POLL_ATTEMPTS", "2")
      .status()
      .unwrap();
    assert!(status_ok.success());
    assert_eq!(std::fs::read_to_string(dst.join("Contents/MacOS/ver")).unwrap(), "new-ok");
    assert!(!extract_ok.exists());
    let leftover_ok = std::fs::read_dir(&dir)
      .unwrap()
      .flatten()
      .filter(|e| e.file_name().to_string_lossy().contains("maam-backup"))
      .count();
    assert_eq!(leftover_ok, 0);
    let _ = std::fs::remove_dir_all(&dir);
  }
}
