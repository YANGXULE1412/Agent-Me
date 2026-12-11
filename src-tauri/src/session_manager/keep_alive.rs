use super::*;
use crate::cookie_vault;

const VAULT_BACKUP_COOLDOWN_MS: u64 = 10 * 60 * 1000;
const VAULT_HEAL_COOLDOWN_MS: u64 = 10 * 60 * 1000;
const KEEP_ALIVE_DEFAULT_INTERVAL_MS: u64 = 15 * 60 * 1000;
const KEEP_ALIVE_URGENT_INTERVAL_MS: u64 = 5 * 60 * 1000;
const KEEP_ALIVE_EXPIRY_URGENT_WINDOW_MS: u64 = 48 * 60 * 60 * 1000;
const KEEP_ALIVE_BATCH_LIMIT: usize = 4;
pub(super) const MUSE_VM_KEEP_ALIVE_INTERVAL_MS: u64 = 2 * 60 * 1000;

#[cfg(desktop)]
const MUSE_WEBVIEW_RECONNECT_NUDGE_JS: &str = r#"(() => {
  try {
    const host = (location.hostname || '').toLowerCase();
    if (host !== 'muse.ai' && !host.endsWith('.muse.ai')) return;
    const statusSel = 'header, [class*="status" i], [data-testid*="status" i], aside, main';
    const els = document.querySelectorAll(statusSel);
    const idleOrWarmingRe = /^(?:正在预热|预热中|空闲中|连接中|正在连接|已断开|warming\s*up|idle|reconnecting|disconnected)[….\s]*$/i;
    const connectedRe = /^(?:已连接|connected)$/i;
    let sawConnected = false;
    let sawIdleOrWarming = false;
    for (let i = 0; i < els.length && i < 80; i++) {
      const root = els[i];
      const nodes = root.querySelectorAll('span, div, p, button, strong');
      for (let j = 0; j < nodes.length && j < 120; j++) {
        const el = nodes[j];
        if (el.children.length > 0) continue;
        const txt = (el.textContent || '').replace(/\s+/g, ' ').trim();
        if (!txt || txt.length > 48) continue;
        if (connectedRe.test(txt)) {
          sawConnected = true;
        } else if (idleOrWarmingRe.test(txt)) {
          sawIdleOrWarming = true;
        }
      }
      if (sawConnected) break;
    }
    if (!sawConnected && sawIdleOrWarming) {
      const ve = new Event('visibilitychange');
      ve.__maamAllow = true;
      document.dispatchEvent(ve);
      window.dispatchEvent(new Event('online'));
      if (typeof PointerEvent === 'function') {
        document.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientX: 24, clientY: 24 }));
      }
    }
  } catch (_) {}
})()"#;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepAliveReport {
  pub total_auth: usize,
  pub vaulted_count: usize,
  pub refreshed_count: usize,
  pub last_run_ms: u64,
}

pub(super) fn keep_alive_interval_for_account(acc: &AccountRecord, now: u64) -> u64 {
  if acc.cookie_session_only {
    return KEEP_ALIVE_URGENT_INTERVAL_MS;
  }
  if let Some(exp) = acc.cookie_expires_at_ms {
    if exp.saturating_sub(now) <= KEEP_ALIVE_EXPIRY_URGENT_WINDOW_MS {
      return KEEP_ALIVE_URGENT_INTERVAL_MS;
    }
  }
  KEEP_ALIVE_DEFAULT_INTERVAL_MS
}

pub(super) fn should_attempt_self_heal(last_heal_at: Option<u64>, now: u64) -> bool {
  match last_heal_at {
    Some(prev) => now.saturating_sub(prev) >= VAULT_HEAL_COOLDOWN_MS,
    None => true,
  }
}

pub(super) fn should_run_muse_vm_keep_alive(last_at: Option<u64>, now: u64) -> bool {
  match last_at {
    Some(prev) => now.saturating_sub(prev) >= MUSE_VM_KEEP_ALIVE_INTERVAL_MS,
    None => true,
  }
}

fn keep_alive_probe_target(provider_id: &ProviderId) -> Option<(&'static str, &'static str)> {
  if provider_id.is_muse() {
    Some(("https://muse.ai/api/client-version", "https://muse.ai/"))
  } else if provider_id.is_hark() {
    Some(("https://app.hark.com/api/profile", "https://app.hark.com/"))
  } else if provider_id.is_cue() {
    Some(("https://cue.im/", "https://cue.im/"))
  } else if provider_id.is_xiaodou() {
    Some(("https://www.doubao.com/", "https://www.doubao.com/"))
  } else if provider_id.is_dot() {
    Some(("https://chatgpt.com/backend-api/me", "https://chatgpt.com/"))
  } else {
    None
  }
}

impl SessionManager {
  pub(super) async fn read_cookie_specs_for_vault(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    allowed_hosts: &[String],
    entry_url: &Url,
  ) -> Option<Vec<platform::ImportedCookieSpec>> {
    #[cfg(target_os = "macos")]
    {
      let _ = entry_url;
      let parsed_uuid = Uuid::parse_str(&key.uuid).ok()?;
      platform::read_macos_cookie_specs_for_hosts(app, parsed_uuid, allowed_hosts.to_vec())
        .await
        .ok()
        .filter(|specs| !specs.is_empty())
    }

    #[cfg(windows)]
    {
      let has_warm = {
        let locked = self.inner.lock().await;
        locked.warm_pool.contains_key(key)
      };
      if !has_warm {
        return None;
      }
      let specs = self
        .read_windows_cookie_specs_for_hosts(
          app,
          key,
          allowed_hosts.to_vec(),
          vec![entry_url.clone()],
        )
        .await
        .ok()
        .filter(|specs| !specs.is_empty())?;
      Self::put_cached_windows_cookie_specs(key, &specs);
      Some(specs)
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
      let _ = (self, app, key, allowed_hosts, entry_url);
      None
    }
  }

  pub(super) async fn backup_account_cookies_to_vault(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    force: bool,
  ) {
    let now = now_ms();
    let (app_data_dir, spec, entry_url) = {
      let mut locked = self.inner.lock().await;
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return;
      };
      if acc.auth_state != AuthState::Authenticated {
        return;
      }
      if !force
        && locked
          .vault_last_backup_at
          .get(&key)
          .is_some_and(|&ts| now.saturating_sub(ts) < VAULT_BACKUP_COOLDOWN_MS)
      {
        return;
      }
      let Some(spec) = resolve_provider(&key.provider_id) else {
        return;
      };
      let Ok(entry_url) = Url::parse(&spec.info.entry_url) else {
        return;
      };
      locked.vault_last_backup_at.insert(key.clone(), now);
      (locked.app_data_dir.clone(), spec, entry_url)
    };

    if let Some(specs) = self
      .read_cookie_specs_for_vault(app, &key, &spec.allowed_hosts, &entry_url)
      .await
    {
      let _ = cookie_vault::upsert_account_cookies(&app_data_dir, &key, specs);
    }
  }

  #[cfg(desktop)]
  pub(super) async fn try_self_heal_logged_out_account(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
  ) -> bool {
    let now = now_ms();
    let (app_data_dir, entry_url, proxy_raw, profile_dir, vault_entry) = {
      let mut locked = self.inner.lock().await;
      if !should_attempt_self_heal(locked.vault_last_heal_at.get(key).copied(), now) {
        return false;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return false;
      };
      let proxy_raw = acc.proxy_url.clone().unwrap_or_default();
      let Some(spec) = resolve_provider(&key.provider_id) else {
        return false;
      };
      let Ok(entry_url) = Url::parse(&spec.info.entry_url) else {
        return false;
      };
      let Some(vault_entry) = cookie_vault::load_account_cookies(&locked.app_data_dir, key) else {
        return false;
      };
      locked.vault_last_heal_at.insert(key.clone(), now);
      (
        locked.app_data_dir.clone(),
        entry_url,
        proxy_raw,
        locked.app_data_dir.join("profiles").join(&key.uuid),
        vault_entry,
      )
    };

    let _ = &app_data_dir;
    self
      .write_imported_cookies_to_store(
        app,
        key,
        &entry_url,
        &proxy_raw,
        &profile_dir,
        &vault_entry.cookies,
      )
      .await
      .is_ok()
  }

  pub async fn run_persistent_keep_alive_now(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> Result<KeepAliveReport, String> {
    let report = self.run_background_keep_alive_tick_with_mode(app, true).await;
    let _ = self.run_muse_vm_keep_alive_tick(app, true).await;
    Ok(report)
  }

  pub(super) async fn run_muse_vm_keep_alive_tick(
    self: &Arc<Self>,
    app: &AppHandle,
    force_all: bool,
  ) -> usize {
    use futures_util::stream::{self, StreamExt};

    let now = now_ms();
    let targets: Vec<(AccountKey, Option<Url>, PathBuf, Vec<String>, Url, Option<String>)> = {
      let mut locked = self.inner.lock().await;
      let mut out = Vec::new();
      for acc in &locked.store.accounts {
        if !acc.provider_id.is_muse() || acc.auth_state != AuthState::Authenticated {
          continue;
        }
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        if !force_all
          && !should_run_muse_vm_keep_alive(
            locked.muse_vm_keep_alive_last_at.get(&key).copied(),
            now,
          )
        {
          continue;
        }
        let Some(spec) = resolve_provider(&key.provider_id) else {
          continue;
        };
        if !spec.info.enabled {
          continue;
        }
        let Ok(entry_url) = Url::parse(&spec.info.entry_url) else {
          continue;
        };
        let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)
          .ok()
          .flatten();
        #[cfg(desktop)]
        let warm_label = locked
          .warm_pool
          .get(&key)
          .map(|e| e.webview_label.clone());
        #[cfg(not(desktop))]
        let warm_label: Option<String> = None;
        out.push((
          key,
          proxy_url,
          locked.app_data_dir.clone(),
          spec.allowed_hosts,
          entry_url,
          warm_label,
        ));
      }
      for (key, _, _, _, _, _) in &out {
        locked.muse_vm_keep_alive_last_at.insert(key.clone(), now);
      }
      out
    };

    if targets.is_empty() {
      return 0;
    }

    let results: Vec<usize> = stream::iter(targets)
      .map(|(key, proxy_url, app_data_dir, allowed_hosts, entry_url, warm_label)| async move {
        let base_specs = match self
          .read_cookie_specs_for_vault(app, &key, &allowed_hosts, &entry_url)
          .await
        {
          Some(specs) => specs,
          None => match cookie_vault::load_account_cookies(&app_data_dir, &key) {
            Some(entry) => entry.cookies,
            None => return 0,
          },
        };
        let cookie_header = cookie_vault::cookie_specs_to_header(&base_specs, "muse.ai");
        if cookie_header.is_empty() {
          return 0;
        }
        let bucket = format!("{}:{}", key.provider_id.as_str(), key.uuid);
        let warmed = matches!(
          crate::protocol_muse::keep_muse_vm_warm(&bucket, proxy_url.as_ref(), &cookie_header).await,
          Ok(true)
        );
        #[cfg(desktop)]
        if warmed {
          if let Some(label) = warm_label {
            if let Some(wv) = app.get_webview(&label) {
              let _ = wv.eval(MUSE_WEBVIEW_RECONNECT_NUDGE_JS);
            }
          }
        }
        #[cfg(not(desktop))]
        let _ = warm_label;
        if warmed { 1 } else { 0 }
      })
      .buffer_unordered(4)
      .collect()
      .await;

    results.into_iter().sum()
  }

  pub(crate) async fn backup_all_authenticated_cookies_to_vault(
    self: &Arc<Self>,
    app: &AppHandle,
  ) {
    let targets: Vec<(AccountKey, Vec<String>, Url, PathBuf)> = {
      let locked = self.inner.lock().await;
      locked
        .store
        .accounts
        .iter()
        .filter(|a| a.auth_state == AuthState::Authenticated)
        .filter_map(|a| {
          let spec = resolve_provider(&a.provider_id)?;
          let entry_url = Url::parse(&spec.info.entry_url).ok()?;
          Some((
            AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            },
            spec.allowed_hosts,
            entry_url,
            locked.app_data_dir.clone(),
          ))
        })
        .collect()
    };

    use futures_util::stream::{self, StreamExt};

    stream::iter(targets)
      .for_each_concurrent(4, |(key, allowed_hosts, entry_url, app_data_dir)| async move {
        if let Some(specs) = self
          .read_cookie_specs_for_vault(app, &key, &allowed_hosts, &entry_url)
          .await
        {
          let _ = cookie_vault::upsert_account_cookies(&app_data_dir, &key, specs);
        }
      })
      .await;
  }

  pub(super) async fn run_background_keep_alive_tick_with_mode(
    self: &Arc<Self>,
    app: &AppHandle,
    force_all: bool,
  ) -> KeepAliveReport {
    use futures_util::stream::{self, StreamExt};

    let now = now_ms();
    let (total_auth, selected): (usize, Vec<(AccountKey, Option<Url>, PathBuf, ProviderSpec, Url)>) = {
      let mut locked = self.inner.lock().await;
      let mut total_auth = 0usize;
      let mut candidates = Vec::new();
      for acc in &locked.store.accounts {
        if acc.auth_state != AuthState::Authenticated {
          continue;
        }
        total_auth += 1;
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        if !force_all {
          let min_interval = keep_alive_interval_for_account(acc, now);
          if locked
            .keep_alive_last_at
            .get(&key)
            .is_some_and(|&ts| now.saturating_sub(ts) < min_interval)
          {
            continue;
          }
        }
        let Some(spec) = resolve_provider(&key.provider_id) else {
          continue;
        };
        if !spec.info.enabled || keep_alive_probe_target(&key.provider_id).is_none() {
          continue;
        }
        let Ok(entry_url) = Url::parse(&spec.info.entry_url) else {
          continue;
        };
        let proxy_url = Self::resolve_account_effective_proxy(&locked.store, acc)
          .ok()
          .flatten();
        candidates.push((key, proxy_url, locked.app_data_dir.clone(), spec, entry_url));
        if !force_all && candidates.len() >= KEEP_ALIVE_BATCH_LIMIT {
          break;
        }
      }
      for (key, _, _, _, _) in &candidates {
        locked.keep_alive_last_at.insert(key.clone(), now);
      }
      (total_auth, candidates)
    };

    let per_account_counts: Vec<(usize, usize)> = stream::iter(selected)
      .map(|(key, proxy_url, app_data_dir, spec, entry_url)| async move {
        let mut acct_vaulted = 0usize;
        let mut acct_refreshed = 0usize;
        let Some((probe_url, referer)) = keep_alive_probe_target(&key.provider_id) else {
          return (0, 0);
        };
        let Ok(parsed_probe) = Url::parse(probe_url) else {
          return (0, 0);
        };
        let target_host = parsed_probe.host_str().unwrap_or_default().to_ascii_lowercase();

        let live_specs = self
          .read_cookie_specs_for_vault(app, &key, &spec.allowed_hosts, &entry_url)
          .await;
        let vault_entry = cookie_vault::load_account_cookies(&app_data_dir, &key);
        let Some(base_specs) = live_specs.clone().or_else(|| vault_entry.as_ref().map(|v| v.cookies.clone())) else {
          return (0, 0);
        };

        // Ensure vault always has an encrypted snapshot of currently active cookies.
        if let Some(ref fresh_live) = live_specs {
          if force_all || vault_entry.is_none() {
            if cookie_vault::upsert_account_cookies(&app_data_dir, &key, fresh_live.clone()).is_ok() {
              acct_vaulted = 1;
            }
          } else {
            acct_vaulted = 1;
          }
        } else if vault_entry.is_some() {
          acct_vaulted = 1;
        }

        let cookie_header = cookie_vault::cookie_specs_to_header(&base_specs, &target_host);
        if cookie_header.is_empty() {
          return (acct_vaulted, 0);
        }

        let bucket = format!("{}:{}", key.provider_id.as_str(), key.uuid);
        let Ok(client) =
          crate::protocol_client::build_account_protocol_http_client(&bucket, proxy_url.as_ref(), 15)
        else {
          return (acct_vaulted, 0);
        };

        let resp = match client
          .get(probe_url)
          .header(reqwest::header::COOKIE, &cookie_header)
          .header(reqwest::header::ORIGIN, referer.trim_end_matches('/'))
          .header(reqwest::header::REFERER, referer)
          .send()
          .await
        {
          Ok(r) => r,
          Err(_) => {
            crate::protocol_client::evict_account_protocol_http_client(&bucket);
            return (acct_vaulted, 0);
          }
        };

        let status = resp.status();
        if status.is_success() || status.is_redirection() {
          acct_refreshed = 1;
          let mut set_cookies = Vec::new();
          for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
            if let Ok(raw) = val.to_str() {
              set_cookies.push(raw.to_string());
            }
          }
          if !set_cookies.is_empty() {
            let (merged, changed) = cookie_vault::merge_set_cookie_headers(
              &base_specs,
              &set_cookies,
              &target_host,
              &spec.allowed_hosts,
            );
            if changed {
              let _ = cookie_vault::upsert_account_cookies(&app_data_dir, &key, merged.clone());
              Self::invalidate_account_cookie_cache(&key);
              #[cfg(target_os = "macos")]
              if let Ok(parsed_uuid) = Uuid::parse_str(&key.uuid) {
                let _ = platform::write_macos_cookies_to_store(app, parsed_uuid, &merged).await;
              }
              #[cfg(desktop)]
              self.refresh_account_cookie_expiry(app, key.clone(), true).await;
            }
          }
        }
        (acct_vaulted, acct_refreshed)
      })
      .buffer_unordered(4)
      .collect()
      .await;

    let mut vaulted_count = 0usize;
    let mut refreshed_count = 0usize;
    for (v, r) in per_account_counts {
      vaulted_count += v;
      refreshed_count += r;
    }

    KeepAliveReport {
      total_auth,
      vaulted_count,
      refreshed_count,
      last_run_ms: now,
    }
  }
}

#[cfg(test)]
mod keep_alive_tests {
  use super::*;
  use crate::storage::{AccountsStoreFile, AuthState};

  fn dummy_acc() -> AccountRecord {
    AccountRecord {
      provider_id: ProviderId::muse(),
      uuid: "11111111-1111-1111-1111-111111111111".to_string(),
      alias: "test".to_string(),
      agent_name: None,
      created_at_ms: 1,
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
      auth_updated_at_ms: 1,
      cookie_expires_at_ms: None,
      cookie_session_only: false,
      lightweight_chat: false,
      cue_agents: Vec::new(),
      active_cue_agent_uid: None,
    }
  }

  #[test]
  fn keep_alive_interval_boosts_for_expiring_cookies() {
    let _ = AccountsStoreFile::default();
    let now = 1_000_000_000_000u64;
    let mut acc = dummy_acc();
    assert_eq!(keep_alive_interval_for_account(&acc, now), KEEP_ALIVE_DEFAULT_INTERVAL_MS);

    acc.cookie_session_only = true;
    assert_eq!(keep_alive_interval_for_account(&acc, now), KEEP_ALIVE_URGENT_INTERVAL_MS);

    acc.cookie_session_only = false;
    acc.cookie_expires_at_ms = Some(now + 12 * 60 * 60 * 1000);
    assert_eq!(keep_alive_interval_for_account(&acc, now), KEEP_ALIVE_URGENT_INTERVAL_MS);

    acc.cookie_expires_at_ms = Some(now + 10 * 24 * 60 * 60 * 1000);
    assert_eq!(keep_alive_interval_for_account(&acc, now), KEEP_ALIVE_DEFAULT_INTERVAL_MS);
  }

  #[test]
  fn self_heal_cooldown_prevents_reload_loops() {
    let now = 1_000_000_000u64;
    assert!(should_attempt_self_heal(None, now));
    assert!(!should_attempt_self_heal(Some(now - 60_000), now));
    assert!(should_attempt_self_heal(Some(now - VAULT_HEAL_COOLDOWN_MS), now));
  }

  #[test]
  fn muse_vm_keep_alive_enforces_cooldown() {
    let now = 1_000_000_000u64;
    assert!(should_run_muse_vm_keep_alive(None, now));
    assert!(!should_run_muse_vm_keep_alive(
      Some(now - (MUSE_VM_KEEP_ALIVE_INTERVAL_MS - 1)),
      now
    ));
    assert!(should_run_muse_vm_keep_alive(
      Some(now - MUSE_VM_KEEP_ALIVE_INTERVAL_MS),
      now
    ));
  }
}
