use crate::platform::ImportedCookieSpec;
use crate::providers::host_matches;
use crate::storage::{now_ms, AccountKey};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

static VAULT_IO_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static VAULT_SECRET_CACHE: OnceLock<Mutex<HashMap<PathBuf, [u8; 32]>>> = OnceLock::new();
static VAULT_MEM_CACHE: OnceLock<Mutex<HashMap<PathBuf, CookieVaultFile>>> = OnceLock::new();

fn vault_io_lock() -> &'static Mutex<()> {
  VAULT_IO_LOCK.get_or_init(|| Mutex::new(()))
}

fn secret_cache() -> &'static Mutex<HashMap<PathBuf, [u8; 32]>> {
  VAULT_SECRET_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mem_cache() -> &'static Mutex<HashMap<PathBuf, CookieVaultFile>> {
  VAULT_MEM_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

const VAULT_FILE_NAME: &str = "cookie_vault.enc";
const VAULT_KEY_FILE_NAME: &str = ".vault_key";
const VAULT_MAGIC: &[u8; 8] = b"MAAMCV01";
const NONCE_LEN: usize = 12;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultAccountEntry {
  pub saved_at_ms: u64,
  #[serde(default)]
  pub cookies: Vec<ImportedCookieSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieVaultFile {
  pub version: u32,
  #[serde(default)]
  pub entries: BTreeMap<String, VaultAccountEntry>,
}

impl Default for CookieVaultFile {
  fn default() -> Self {
    Self {
      version: 1,
      entries: BTreeMap::new(),
    }
  }
}

pub fn vault_key(key: &AccountKey) -> String {
  format!("{}:{}", key.provider_id.as_str(), key.uuid)
}

fn vault_file_path(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join(VAULT_FILE_NAME)
}

fn vault_key_path(app_data_dir: &Path) -> PathBuf {
  app_data_dir.join(VAULT_KEY_FILE_NAME)
}

fn load_or_create_secret(app_data_dir: &Path) -> Result<[u8; 32], String> {
  if let Ok(guard) = secret_cache().lock() {
    if let Some(cached) = guard.get(app_data_dir) {
      return Ok(*cached);
    }
  }
  fs::create_dir_all(app_data_dir).map_err(|e| format!("创建保险箱目录失败: {e}"))?;
  let key_path = vault_key_path(app_data_dir);
  if let Ok(bytes) = fs::read(&key_path) {
    if bytes.len() >= 32 {
      let mut out = [0u8; 32];
      out.copy_from_slice(&bytes[..32]);
      if let Ok(mut guard) = secret_cache().lock() {
        guard.insert(app_data_dir.to_path_buf(), out);
      }
      return Ok(out);
    }
  }
  let mut secret = [0u8; 32];
  rand::thread_rng().fill_bytes(&mut secret);

  let tmp_path = app_data_dir.join(format!(".vault_key.tmp.{}", Uuid::new_v4().simple()));
  {
    let mut f = File::create(&tmp_path).map_err(|e| format!("创建保险箱密钥失败: {e}"))?;
    f.write_all(&secret)
      .map_err(|e| format!("写入保险箱密钥失败: {e}"))?;
    let _ = f.sync_all();
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
  }
  fs::rename(&tmp_path, &key_path).map_err(|e| {
    let _ = fs::remove_file(&tmp_path);
    format!("保存保险箱密钥失败: {e}")
  })?;
  if let Ok(mut guard) = secret_cache().lock() {
    guard.insert(app_data_dir.to_path_buf(), secret);
  }
  Ok(secret)
}

fn derive_aes_key(app_data_dir: &Path) -> Result<Key<Aes256Gcm>, String> {
  let secret = load_or_create_secret(app_data_dir)?;
  let mut hasher = Sha256::new();
  hasher.update(b"maam-cookie-vault-v1:");
  hasher.update(secret);
  let digest = hasher.finalize();
  Ok(*Key::<Aes256Gcm>::from_slice(&digest))
}

pub fn load_vault(app_data_dir: &Path) -> CookieVaultFile {
  let path = vault_file_path(app_data_dir);
  let Ok(raw) = fs::read(&path) else {
    return CookieVaultFile::default();
  };
  if raw.len() <= VAULT_MAGIC.len() + NONCE_LEN || &raw[..VAULT_MAGIC.len()] != VAULT_MAGIC {
    return CookieVaultFile::default();
  }
  let Ok(key) = derive_aes_key(app_data_dir) else {
    return CookieVaultFile::default();
  };
  let cipher = Aes256Gcm::new(&key);
  let nonce_slice = &raw[VAULT_MAGIC.len()..VAULT_MAGIC.len() + NONCE_LEN];
  let ciphertext = &raw[VAULT_MAGIC.len() + NONCE_LEN..];
  let Ok(plaintext) = cipher.decrypt(Nonce::from_slice(nonce_slice), ciphertext) else {
    return CookieVaultFile::default();
  };
  serde_json::from_slice::<CookieVaultFile>(&plaintext).unwrap_or_default()
}

fn load_vault_cached(app_data_dir: &Path) -> CookieVaultFile {
  if let Ok(guard) = mem_cache().lock() {
    if let Some(cached) = guard.get(app_data_dir) {
      return cached.clone();
    }
  }
  let disk = load_vault(app_data_dir);
  if let Ok(mut guard) = mem_cache().lock() {
    guard.insert(app_data_dir.to_path_buf(), disk.clone());
  }
  disk
}

pub fn save_vault_atomic(app_data_dir: &Path, vault: &CookieVaultFile) -> Result<(), String> {
  let key = derive_aes_key(app_data_dir)?;
  let cipher = Aes256Gcm::new(&key);
  let plaintext =
    serde_json::to_vec(vault).map_err(|e| format!("序列化 Cookie 保险箱失败: {e}"))?;

  let mut nonce_bytes = [0u8; NONCE_LEN];
  rand::thread_rng().fill_bytes(&mut nonce_bytes);
  let ciphertext = cipher
    .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_slice())
    .map_err(|e| format!("加密 Cookie 保险箱失败: {e}"))?;

  let path = vault_file_path(app_data_dir);
  let tmp_path = app_data_dir.join(format!(
    ".cookie_vault.tmp.{}",
    Uuid::new_v4().simple()
  ));
  {
    let mut file = File::create(&tmp_path).map_err(|e| format!("创建临时保险箱文件失败: {e}"))?;
    file
      .write_all(VAULT_MAGIC)
      .and_then(|_| file.write_all(&nonce_bytes))
      .and_then(|_| file.write_all(&ciphertext))
      .map_err(|e| format!("写入 Cookie 保险箱失败: {e}"))?;
    file
      .sync_all()
      .map_err(|e| format!("同步 Cookie 保险箱失败: {e}"))?;
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
  }
  fs::rename(&tmp_path, &path).map_err(|e| {
    let _ = fs::remove_file(&tmp_path);
    format!("保存 Cookie 保险箱失败: {e}")
  })?;
  if let Ok(mut guard) = mem_cache().lock() {
    guard.insert(app_data_dir.to_path_buf(), vault.clone());
  }
  Ok(())
}

fn dedup_cookie_specs(specs: Vec<ImportedCookieSpec>) -> Vec<ImportedCookieSpec> {
  let mut map: BTreeMap<(String, String, String), ImportedCookieSpec> = BTreeMap::new();
  for mut spec in specs {
    let name = spec.name.trim().to_string();
    if name.is_empty() || spec.value.is_empty() {
      continue;
    }
    if spec.max_age_secs.is_some_and(|m| m <= 0) {
      continue;
    }
    spec.name = name.clone();
    let domain_norm = spec.domain.trim().to_ascii_lowercase();
    if domain_norm.trim_start_matches('.').is_empty() {
      continue;
    }
    spec.domain = domain_norm.clone();
    if spec.path.trim().is_empty() {
      spec.path = "/".to_string();
    }
    map.insert((domain_norm, spec.path.clone(), name), spec);
  }
  map.into_values().collect()
}

/// 到期时间相差不到这么多就不算变化：同一份 Cookie 的剩余有效期每秒都在减少，服务端也常常小幅顺延。
const VAULT_EXPIRY_TOLERANCE_MS: i64 = 60 * 60 * 1000;
/// 保险箱只记剩余有效期，恢复时从当时重新算起，所以存得越久误差越大：内容没变也隔这么久重存一次。
const VAULT_MAX_ENTRY_AGE_MS: u64 = 60 * 60 * 1000;

/// 每次保存都要重新加密并写出整个保险箱（所有账号），所以内容没有实质变化时跳过。
fn vault_entry_is_current(entry: &VaultAccountEntry, next: &[ImportedCookieSpec], now: u64) -> bool {
  let age_ms = now.saturating_sub(entry.saved_at_ms);
  if entry.saved_at_ms > now || age_ms >= VAULT_MAX_ENTRY_AGE_MS || entry.cookies.len() != next.len() {
    return false;
  }
  entry.cookies.iter().zip(next).all(|(old, new)| {
    let same_expiry = match (old.max_age_secs, new.max_age_secs) {
      (None, None) => true,
      (Some(old_secs), Some(new_secs)) => {
        let old_left_ms = old_secs.saturating_mul(1000).saturating_sub(age_ms as i64);
        new_secs.saturating_mul(1000).abs_diff(old_left_ms) < VAULT_EXPIRY_TOLERANCE_MS as u64
      }
      _ => false,
    };
    same_expiry
      && old.name == new.name
      && old.value == new.value
      && old.domain == new.domain
      && old.path == new.path
      && old.secure == new.secure
      && old.http_only == new.http_only
      && old.same_site == new.same_site
  })
}

pub fn upsert_account_cookies(
  app_data_dir: &Path,
  key: &AccountKey,
  cookies: Vec<ImportedCookieSpec>,
) -> Result<(), String> {
  let cleaned = dedup_cookie_specs(cookies);
  if cleaned.is_empty() {
    return Ok(());
  }
  let _guard = vault_io_lock().lock().unwrap_or_else(|e| e.into_inner());
  let mut vault = load_vault_cached(app_data_dir);
  let now = now_ms();
  if vault
    .entries
    .get(&vault_key(key))
    .is_some_and(|entry| vault_entry_is_current(entry, &cleaned, now))
    && vault_file_path(app_data_dir).exists()
  {
    return Ok(());
  }
  vault.entries.insert(
    vault_key(key),
    VaultAccountEntry {
      saved_at_ms: now,
      cookies: cleaned,
    },
  );
  save_vault_atomic(app_data_dir, &vault)
}

pub fn load_account_cookies(app_data_dir: &Path, key: &AccountKey) -> Option<VaultAccountEntry> {
  let _guard = vault_io_lock().lock().unwrap_or_else(|e| e.into_inner());
  let vault = load_vault_cached(app_data_dir);
  vault
    .entries
    .get(&vault_key(key))
    .filter(|e| !e.cookies.is_empty())
    .cloned()
}

pub fn remove_account_cookies(app_data_dir: &Path, key: &AccountKey) {
  let _guard = vault_io_lock().lock().unwrap_or_else(|e| e.into_inner());
  let mut vault = load_vault_cached(app_data_dir);
  if vault.entries.remove(&vault_key(key)).is_some() {
    let _ = save_vault_atomic(app_data_dir, &vault);
  }
}

enum SetCookieAction {
  Upsert(ImportedCookieSpec),
  Delete {
    domain: String,
    path: String,
    name: String,
  },
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
  let y = year - if month <= 2 { 1 } else { 0 };
  let era = if y >= 0 { y } else { y - 399 } / 400;
  let yoe = (y - era * 400) as u64;
  let m = month as u64;
  let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as u64 - 1;
  let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
  era * 146_097 + doe as i64 - 719_468
}

fn parse_http_month(token: &str) -> Option<u32> {
  match token.get(..3)?.to_ascii_lowercase().as_str() {
    "jan" => Some(1),
    "feb" => Some(2),
    "mar" => Some(3),
    "apr" => Some(4),
    "may" => Some(5),
    "jun" => Some(6),
    "jul" => Some(7),
    "aug" => Some(8),
    "sep" => Some(9),
    "oct" => Some(10),
    "nov" => Some(11),
    "dec" => Some(12),
    _ => None,
  }
}

fn parse_http_date_to_unix_secs(raw: &str) -> Option<i64> {
  let tokens: Vec<&str> = raw
    .split(|c: char| !c.is_ascii_alphanumeric() && c != ':')
    .filter(|t| !t.is_empty())
    .collect();
  let mut time: Option<(u32, u32, u32)> = None;
  let mut month: Option<u32> = None;
  let mut day: Option<u32> = None;
  let mut year: Option<i64> = None;

  for tok in tokens {
    if time.is_none() && tok.contains(':') {
      let mut hms = tok.split(':');
      let h = hms.next()?.parse::<u32>().ok()?;
      let m = hms.next()?.parse::<u32>().ok()?;
      let s = hms.next()?.parse::<u32>().ok()?;
      if hms.next().is_none() && h < 24 && m < 60 && s <= 60 {
        time = Some((h, m, s.min(59)));
        continue;
      }
    }
    if month.is_none() {
      if let Some(m) = parse_http_month(tok) {
        month = Some(m);
        continue;
      }
    }
    if tok.bytes().all(|b| b.is_ascii_digit()) {
      let val = tok.parse::<i64>().ok()?;
      if day.is_none() && tok.len() <= 2 && (1..=31).contains(&val) {
        day = Some(val as u32);
      } else if year.is_none() && (tok.len() == 4 || tok.len() == 2) {
        year = Some(if tok.len() == 2 {
          if val >= 70 { 1900 + val } else { 2000 + val }
        } else {
          val
        });
      }
    }
  }

  let (h, m, s) = time?;
  let month = month?;
  let day = day?;
  let year = year?;
  if !(1601..=9999).contains(&year) {
    return None;
  }
  let days = days_from_civil(year, month, day);
  Some(days * 86_400 + (h as i64) * 3600 + (m as i64) * 60 + s as i64)
}

fn parse_set_cookie_action_for_hosts(
  raw: &str,
  default_domain: &str,
  allowed_hosts: &[String],
  now_unix_secs: i64,
) -> Option<SetCookieAction> {
  let mut parts = raw.split(';');
  let first = parts.next()?.trim();
  let (name_raw, val_raw) = first.split_once('=')?;
  let name = name_raw.trim().to_string();
  let value = val_raw.trim().to_string();
  if name.is_empty() {
    return None;
  }

  let mut domain = default_domain.trim().to_ascii_lowercase();
  let mut path = "/".to_string();
  let mut secure = false;
  let mut http_only = false;
  let mut same_site = None;
  let mut max_age_secs = None;
  let mut has_max_age = false;
  let mut max_age_deleted = false;
  let mut expires_past = false;

  for attr in parts {
    let a = attr.trim();
    if a.is_empty() {
      continue;
    }
    if let Some((k, v)) = a.split_once('=') {
      let key = k.trim().to_ascii_lowercase();
      let val = v.trim();
      match key.as_str() {
        "domain" => {
          let clean = val.trim_start_matches('.').to_ascii_lowercase();
          if !clean.is_empty() {
            domain = if val.starts_with('.') {
              format!(".{clean}")
            } else {
              clean
            };
          }
        }
        "path" => {
          if !val.is_empty() {
            path = val.to_string();
          }
        }
        "max-age" => {
          if let Ok(n) = val.parse::<i64>() {
            has_max_age = true;
            if n <= 0 {
              max_age_deleted = true;
              max_age_secs = None;
            } else {
              max_age_deleted = false;
              max_age_secs = Some(n);
            }
          }
        }
        "expires" => {
          if let Some(exp) = parse_http_date_to_unix_secs(val) {
            expires_past = exp <= now_unix_secs;
          }
        }
        "samesite" => {
          same_site = match val.to_ascii_lowercase().as_str() {
            "lax" => Some("lax".to_string()),
            "strict" => Some("strict".to_string()),
            "none" => Some("none".to_string()),
            _ => None,
          };
        }
        _ => {}
      }
    } else {
      match a.to_ascii_lowercase().as_str() {
        "secure" => secure = true,
        "httponly" => http_only = true,
        _ => {}
      }
    }
  }

  let bare_domain = domain.trim_start_matches('.');
  if bare_domain.is_empty() {
    return None;
  }
  let host_allowed = allowed_hosts.is_empty()
    || allowed_hosts
      .iter()
      .any(|allowed| allowed == "*" || host_matches(bare_domain, allowed));
  if !host_allowed {
    return None;
  }

  let deleted = max_age_deleted || (!has_max_age && expires_past) || value.is_empty();
  if deleted {
    return Some(SetCookieAction::Delete { domain, path, name });
  }

  Some(SetCookieAction::Upsert(ImportedCookieSpec {
    name,
    value,
    domain,
    path,
    secure,
    http_only,
    same_site,
    max_age_secs,
  }))
}

pub fn merge_set_cookie_headers(
  existing: &[ImportedCookieSpec],
  set_cookies: &[String],
  default_domain: &str,
  allowed_hosts: &[String],
) -> (Vec<ImportedCookieSpec>, bool) {
  let mut map: BTreeMap<(String, String, String), ImportedCookieSpec> = BTreeMap::new();
  for spec in existing {
    let k = (
      spec.domain.to_ascii_lowercase(),
      spec.path.clone(),
      spec.name.clone(),
    );
    map.insert(k, spec.clone());
  }

  let now_secs = (now_ms() / 1000) as i64;
  let mut changed = false;
  for raw in set_cookies {
    let Some(action) = parse_set_cookie_action_for_hosts(raw, default_domain, allowed_hosts, now_secs)
    else {
      continue;
    };
    match action {
      SetCookieAction::Upsert(parsed) => {
        let k = (
          parsed.domain.to_ascii_lowercase(),
          parsed.path.clone(),
          parsed.name.clone(),
        );
        let differs = map
          .get(&k)
          .is_none_or(|prev| prev.value != parsed.value || prev.max_age_secs != parsed.max_age_secs);
        if differs {
          changed = true;
        }
        map.insert(k, parsed);
      }
      SetCookieAction::Delete { domain, path, name } => {
        let k = (domain.to_ascii_lowercase(), path, name);
        if map.remove(&k).is_some() {
          changed = true;
        }
      }
    }
  }

  (map.into_values().collect(), changed)
}

pub fn cookie_specs_to_header(specs: &[ImportedCookieSpec], target_host: &str) -> String {
  let clean_host = target_host.trim().to_ascii_lowercase();
  let mut by_name = BTreeMap::<String, String>::new();
  for spec in specs {
    if spec.name.is_empty() || spec.value.is_empty() {
      continue;
    }
    if spec.max_age_secs.is_some_and(|m| m <= 0) {
      continue;
    }
    let bare_domain = spec.domain.trim_start_matches('.');
    if !clean_host.is_empty() && !bare_domain.is_empty() && !host_matches(&clean_host, bare_domain) {
      continue;
    }
    by_name.insert(spec.name.clone(), spec.value.clone());
  }
  by_name
    .into_iter()
    .map(|(k, v)| format!("{k}={v}"))
    .collect::<Vec<_>>()
    .join("; ")
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::providers::ProviderId;

  fn sample_cookie(name: &str, value: &str, domain: &str) -> ImportedCookieSpec {
    ImportedCookieSpec {
      name: name.to_string(),
      value: value.to_string(),
      domain: domain.to_string(),
      path: "/".to_string(),
      secure: true,
      http_only: true,
      same_site: Some("lax".to_string()),
      max_age_secs: Some(86_400),
    }
  }

  #[test]
  fn vault_encrypt_decrypt_roundtrip_and_remove() {
    let dir = std::env::temp_dir().join(format!("maam-vault-test-{}", Uuid::new_v4()));
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "11111111-1111-1111-1111-111111111111".to_string(),
    };
    let cookies = vec![sample_cookie("sid", "secret-token-value", ".muse.ai")];
    upsert_account_cookies(&dir, &key, cookies.clone()).expect("upsert vault");

    // Verify encrypted on disk (magic header present, plaintext token not leaked).
    let raw = fs::read(dir.join(VAULT_FILE_NAME)).expect("vault file exists");
    assert!(raw.starts_with(VAULT_MAGIC));
    assert!(!raw.windows(18).any(|w| w == b"secret-token-value"));

    let loaded = load_account_cookies(&dir, &key).expect("loaded vault entry");
    assert_eq!(loaded.cookies, cookies);
    // Repeated lookup hits process-wide memory cache.
    let loaded_cached = load_account_cookies(&dir, &key).expect("cached vault entry");
    assert_eq!(loaded_cached.cookies, cookies);

    let header = cookie_specs_to_header(&loaded.cookies, "muse.ai");
    assert_eq!(header, "sid=secret-token-value");

    remove_account_cookies(&dir, &key);
    assert!(load_account_cookies(&dir, &key).is_none());

    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn unchanged_cookies_do_not_rewrite_the_vault_file() {
    let dir = std::env::temp_dir().join(format!("maam-vault-skip-{}", Uuid::new_v4()));
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "22222222-2222-2222-2222-222222222222".to_string(),
    };
    // 每次加密都用新的随机数，所以只要重写过，文件内容就一定不同。
    let file = || fs::read(dir.join(VAULT_FILE_NAME)).expect("vault file");
    upsert_account_cookies(&dir, &key, vec![sample_cookie("sid", "a", ".muse.ai")]).unwrap();
    let first = file();

    // 剩余有效期只是随时间自然减少，或服务端小幅顺延：不算变化。
    for max_age in [86_400, 86_395, 87_000] {
      let mut same = sample_cookie("sid", "a", ".muse.ai");
      same.max_age_secs = Some(max_age);
      upsert_account_cookies(&dir, &key, vec![same]).unwrap();
      assert!(file() == first, "max_age {max_age} must not rewrite the vault");
    }

    let mut renewed = sample_cookie("sid", "a", ".muse.ai");
    renewed.max_age_secs = Some(30 * 86_400);
    upsert_account_cookies(&dir, &key, vec![renewed]).unwrap();
    let second = file();
    assert!(second != first, "a real renewal must be saved");

    upsert_account_cookies(&dir, &key, vec![sample_cookie("sid", "b", ".muse.ai")]).unwrap();
    assert!(file() != second, "a new value must be saved");
    assert_eq!(load_account_cookies(&dir, &key).unwrap().cookies[0].value, "b");

    fs::remove_file(dir.join(VAULT_FILE_NAME)).unwrap();
    upsert_account_cookies(&dir, &key, vec![sample_cookie("sid", "b", ".muse.ai")]).unwrap();
    assert!(dir.join(VAULT_FILE_NAME).exists(), "a deleted vault must be written again");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn an_old_vault_entry_is_saved_again_even_if_unchanged() {
    let now = now_ms();
    let entry = |age_ms: u64| VaultAccountEntry {
      saved_at_ms: now - age_ms,
      cookies: vec![sample_cookie("sid", "a", ".muse.ai")],
    };
    let after = |age_ms: u64| {
      let mut spec = sample_cookie("sid", "a", ".muse.ai");
      spec.max_age_secs = Some(86_400 - (age_ms / 1000) as i64);
      vec![spec]
    };
    let fresh = 50 * 60 * 1000;
    let old = 61 * 60 * 1000;
    assert!(vault_entry_is_current(&entry(fresh), &after(fresh), now));
    assert!(!vault_entry_is_current(&entry(old), &after(old), now));
  }

  #[test]
  fn merge_set_cookie_headers_updates_and_preserves_existing_cookies() {
    let existing = vec![
      sample_cookie("sid", "old-sid", ".muse.ai"),
      sample_cookie("prefs", "dark", "muse.ai"),
    ];
    let allowed = vec!["muse.ai".to_string()];
    let set_cookies = vec![
      "sid=new-sid; Domain=.muse.ai; Path=/; Max-Age=2592000; HttpOnly; Secure".to_string(),
      "deleted=; Domain=.muse.ai; Path=/; Max-Age=0".to_string(),
      "evil=1; Domain=.evil.example; Path=/".to_string(),
    ];

    let (merged, changed) = merge_set_cookie_headers(&existing, &set_cookies, "muse.ai", &allowed);
    assert!(changed);
    assert_eq!(merged.len(), 2);
    assert!(merged.iter().any(|c| c.name == "sid" && c.value == "new-sid"));
    assert!(merged.iter().any(|c| c.name == "prefs" && c.value == "dark"));
  }

  #[test]
  fn merge_set_cookie_headers_deletes_existing_cookies_on_max_age_zero_past_expires_or_empty() {
    let existing = vec![
      sample_cookie("a", "val-a", ".muse.ai"),
      sample_cookie("b", "val-b", ".muse.ai"),
      sample_cookie("c", "val-c", "muse.ai"),
      sample_cookie("keep", "val-keep", ".muse.ai"),
    ];
    let allowed = vec!["muse.ai".to_string()];
    let set_cookies = vec![
      "a=stale; Domain=.muse.ai; Path=/; Max-Age=0".to_string(),
      "b=stale; Domain=.muse.ai; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT".to_string(),
      "c=; Path=/".to_string(),
      "keep=; Domain=.evil.example; Path=/; Max-Age=0".to_string(),
    ];

    let (merged, changed) = merge_set_cookie_headers(&existing, &set_cookies, "muse.ai", &allowed);
    assert!(changed);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].name, "keep");
    assert_eq!(merged[0].value, "val-keep");

    // Deleting an already-absent cookie must report changed = false.
    let (merged2, changed2) = merge_set_cookie_headers(
      &merged,
      &["missing=; Domain=.muse.ai; Path=/; Max-Age=0".to_string()],
      "muse.ai",
      &allowed,
    );
    assert!(!changed2);
    assert_eq!(merged2.len(), 1);
  }
}
