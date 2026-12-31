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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum KeepAliveScope {
  AllAuthenticated,
  KeepReadyOnly,
  SingleAccount(AccountKey),
}

pub(super) fn scope_matches_account(
  scope: &KeepAliveScope,
  key: &AccountKey,
  keep_ready: bool,
) -> bool {
  match scope {
    KeepAliveScope::AllAuthenticated => true,
    KeepAliveScope::KeepReadyOnly => keep_ready,
    KeepAliveScope::SingleAccount(target) => target == key,
  }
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

#[cfg(test)]
pub(super) fn should_run_muse_vm_keep_alive(last_at: Option<u64>, now: u64) -> bool {
  match last_at {
    Some(prev) => now.saturating_sub(prev) >= MUSE_VM_KEEP_ALIVE_INTERVAL_MS,
    None => true,
  }
}

pub(super) fn should_run_muse_vm_keep_alive_state(
  state: Option<&MuseVmKeepAliveState>,
  now: u64,
) -> bool {
  match state {
    None => true,
    Some(st) => {
      if now < st.next_retry_after_ms {
        return false;
      }
      st.last_success_ms == 0 || now.saturating_sub(st.last_success_ms) >= MUSE_VM_KEEP_ALIVE_INTERVAL_MS
    }
  }
}

pub(super) fn record_muse_vm_keep_alive_outcome(
  state: &mut MuseVmKeepAliveState,
  now: u64,
  ok: bool,
) {
  if ok {
    state.last_success_ms = now;
    state.consecutive_failures = 0;
    state.next_retry_after_ms = now.saturating_add(MUSE_VM_KEEP_ALIVE_INTERVAL_MS);
  } else {
    state.consecutive_failures = state.consecutive_failures.saturating_add(1);
    const BACKOFF_MS: [u64; 4] = [15_000, 30_000, 60_000, 120_000];
    let idx = (state.consecutive_failures as usize).saturating_sub(1).min(BACKOFF_MS.len() - 1);
    state.next_retry_after_ms = now.saturating_add(BACKOFF_MS[idx]);
  }
}

fn summarize_imported_cookies_expiry(
  specs: &[platform::ImportedCookieSpec],
  now: u64,
) -> platform::CookieExpirySummary {
  let metas: Vec<platform::CookieMeta> = specs
    .iter()
    .map(|s| {
      let session_only = s.max_age_secs.is_none();
      let expires_at_ms = s.max_age_secs.and_then(|secs| {
        if secs <= 0 {
          None
        } else {
          Some(now.saturating_add((secs as u64).saturating_mul(1000)))
        }
      });
      platform::CookieMeta {
        name: s.name.clone(),
        http_only: s.http_only,
        session_only,
        expires_at_ms,
      }
    })
    .collect();
  platform::summarize_cookie_expiry(&metas, now)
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
      let proxy_raw = match Self::resolve_account_effective_proxy_strict(&locked.store, acc) {
        Ok(Some(u)) => platform::format_account_proxy(&u),
        Ok(None) => String::new(),
        Err(_) => return false,
      };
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
    let report = self
      .run_background_keep_alive_tick_with_scope(app, KeepAliveScope::AllAuthenticated, true)
      .await;
    let _ = self
      .run_muse_vm_keep_alive_tick_with_scope(app, KeepAliveScope::AllAuthenticated, true, true)
      .await;
    Ok(report)
  }

  #[allow(dead_code)]
  pub(super) async fn run_muse_vm_keep_alive_tick(
    self: &Arc<Self>,
    app: &AppHandle,
    force_all: bool,
  ) -> usize {
    self
      .run_muse_vm_keep_alive_tick_with_scope(
        app,
        KeepAliveScope::AllAuthenticated,
        force_all,
        force_all,
      )
      .await
  }

  pub(super) async fn run_muse_vm_keep_alive_tick_with_scope(
    self: &Arc<Self>,
    app: &AppHandle,
    scope: KeepAliveScope,
    force_channel_reverify: bool,
    force_vm_all: bool,
  ) -> usize {
    use futures_util::stream::{self, StreamExt};

    let now = now_ms();
    struct MuseVmTarget {
      key: AccountKey,
      proxy_url: Option<Url>,
      app_data_dir: PathBuf,
      allowed_hosts: Vec<String>,
      entry_url: Url,
      warm_label: Option<String>,
      keep_ready: bool,
      keep_ready_gen: u64,
      vm_due: bool,
    }
    let (targets, proxy_failed_keys): (Vec<MuseVmTarget>, Vec<(AccountKey, bool, String)>) = {
      let mut locked = self.inner.lock().await;
      let mut out = Vec::new();
      let mut proxy_failed = Vec::new();
      for acc in &locked.store.accounts {
        if !acc.provider_id.is_muse() || acc.auth_state != AuthState::Authenticated {
          continue;
        }
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        if !scope_matches_account(&scope, &key, acc.keep_ready) {
          continue;
        }
        let proxy_url = match Self::resolve_account_effective_proxy_strict(&locked.store, acc) {
          Ok(p) => p,
          Err(err) => {
            crate::applog!(
              "[muse-vm-keep-alive] 跳过账号 {}:{}（代理未就绪）: {}",
              key.provider_id.as_str(),
              key.uuid,
              err
            );
            proxy_failed.push((key, acc.keep_ready, err));
            continue;
          }
        };
        let state_opt = locked.muse_vm_keep_alive_state.get(&key);
        let cur_fp = Self::proxy_url_fingerprint(proxy_url.as_ref());
        let route_changed = state_opt.is_none_or(|s| s.route_fingerprint.as_deref() != Some(cur_fp.as_str()));
        let vm_due = force_vm_all
          || route_changed
          || (acc.keep_ready && !state_opt.is_some_and(|s| s.vm_ready) && state_opt.is_none_or(|s| now >= s.next_retry_after_ms))
          || should_run_muse_vm_keep_alive_state(state_opt, now);
        // For keep_ready Muse accounts, maintain their active send WebSocket/Noise channel even between VM lease checks.
        if !vm_due && !acc.keep_ready {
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
        #[cfg(desktop)]
        let warm_label = locked
          .warm_pool
          .get(&key)
          .map(|e| e.webview_label.clone());
        #[cfg(not(desktop))]
        let warm_label: Option<String> = None;
        let keep_ready_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0);
        out.push(MuseVmTarget {
          key,
          proxy_url,
          app_data_dir: locked.app_data_dir.clone(),
          allowed_hosts: spec.allowed_hosts,
          entry_url,
          warm_label,
          keep_ready: acc.keep_ready,
          keep_ready_gen,
          vm_due,
        });
      }
      for (k, is_kr, err) in &proxy_failed {
        let entry = locked.muse_vm_keep_alive_state.entry(k.clone()).or_default();
        entry.last_attempt_ms = now;
        entry.vm_ready = false;
        entry.channel_ready = false;
        entry.channel_last_verified_ms = 0;
        entry.route_fingerprint = None;
        record_muse_vm_keep_alive_outcome(entry, now, false);
        if *is_kr {
          locked.keep_ready_errors.insert(k.clone(), err.clone());
        }
      }
      for t in &out {
        if t.vm_due {
          let entry = locked.muse_vm_keep_alive_state.entry(t.key.clone()).or_default();
          entry.last_attempt_ms = now;
        }
      }
      out.sort_by_key(|t| std::cmp::Reverse(t.keep_ready));
      (out, proxy_failed)
    };

    if targets.is_empty() {
      if !proxy_failed_keys.is_empty() {
        let snap = self.get_snapshot().await;
        self.emit_snapshot(app, &snap);
      }
      return 0;
    }

    struct MuseVmOutcome {
      key: AccountKey,
      keep_ready_gen: u64,
      route_fp: String,
      vm_ok: Option<bool>,
      channel_ok: bool,
      still_keep_ready: bool,
      err: Option<String>,
    }

    let results: Vec<MuseVmOutcome> = stream::iter(targets)
      .map(|t| async move {
        let route_fp = Self::proxy_url_fingerprint(t.proxy_url.as_ref());
        let base_specs = match self
          .read_cookie_specs_for_vault(app, &t.key, &t.allowed_hosts, &t.entry_url)
          .await
        {
          Some(specs) => specs,
          None => match cookie_vault::load_account_cookies(&t.app_data_dir, &t.key) {
            Some(entry) => entry.cookies,
            None => {
              return MuseVmOutcome {
                key: t.key,
                keep_ready_gen: t.keep_ready_gen,
                route_fp,
                vm_ok: t.vm_due.then_some(false),
                channel_ok: false,
                still_keep_ready: t.keep_ready,
                err: Some("缺少 Muse 登录 Cookie".to_string()),
              };
            }
          },
        };
        let cookie_header = cookie_vault::cookie_specs_to_header(&base_specs, "muse.ai");
        if cookie_header.is_empty() {
          return MuseVmOutcome {
            key: t.key,
            keep_ready_gen: t.keep_ready_gen,
            route_fp,
            vm_ok: t.vm_due.then_some(false),
            channel_ok: false,
            still_keep_ready: t.keep_ready,
            err: Some("缺少 Muse 登录 Cookie".to_string()),
          };
        }
        let still_keep_ready = if t.keep_ready {
          let locked = self.inner.lock().await;
          let gen_ok = locked.account_keep_ready_gen.get(&t.key).copied().unwrap_or(0) == t.keep_ready_gen;
          let flag_ok = locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == t.key.provider_id && a.uuid == t.key.uuid && a.keep_ready);
          gen_ok && flag_ok
        } else {
          false
        };
        if still_keep_ready {
          crate::protocol_muse::sync_muse_priority_account_pool_key_gen(
            &t.key.uuid,
            t.keep_ready_gen,
            Some(&cookie_header),
            t.proxy_url.as_ref(),
          );
        }
        let bucket = format!("{}:{}", t.key.provider_id.as_str(), t.key.uuid);
        let mut vm_ok = true;
        let mut last_err: Option<String> = None;
        if t.vm_due {
          match crate::protocol_muse::keep_muse_vm_warm(&bucket, t.proxy_url.as_ref(), &cookie_header).await {
            Ok(true) => vm_ok = true,
            Ok(false) => {
              vm_ok = false;
              last_err = Some("Muse 登录态已失效，请重新登录".to_string());
            }
            Err(err) => {
              vm_ok = false;
              last_err = Some(err);
            }
          }
        }
        let channel_ok = if still_keep_ready {
          match crate::protocol_muse::ensure_muse_channel_ready(
            t.proxy_url.as_ref(),
            &cookie_header,
            force_channel_reverify || t.vm_due,
          )
          .await
          {
            Ok(true) => true,
            Ok(false) => {
              if last_err.is_none() {
                last_err = Some("Muse 登录态或发送通道未就绪".to_string());
              }
              false
            }
            Err(err) => {
              if last_err.is_none() {
                last_err = Some(err);
              }
              false
            }
          }
        } else {
          true
        };
        let overall_ok = vm_ok && channel_ok;
        #[cfg(desktop)]
        if overall_ok {
          if let Some(label) = t.warm_label {
            if let Some(wv) = app.get_webview(&label) {
              let _ = wv.eval(MUSE_WEBVIEW_RECONNECT_NUDGE_JS);
            }
          }
        }
        #[cfg(not(desktop))]
        let _ = t.warm_label;
        MuseVmOutcome {
          key: t.key,
          keep_ready_gen: t.keep_ready_gen,
          route_fp,
          vm_ok: t.vm_due.then_some(vm_ok),
          channel_ok,
          still_keep_ready,
          err: last_err,
        }
      })
      .buffer_unordered(4)
      .collect()
      .await;

    let done_at = now_ms();
    let mut warmed_count = 0usize;
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let mut status_changed = !proxy_failed_keys.is_empty();
      for res in results {
        let cur_gen = locked.account_keep_ready_gen.get(&res.key).copied().unwrap_or(0);
        let cur_acc = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == res.key.provider_id && a.uuid == res.key.uuid)
          .cloned();
        let Some(cur_acc) = cur_acc else {
          continue;
        };
        if cur_gen != res.keep_ready_gen || (res.still_keep_ready && !cur_acc.keep_ready) {
          // Stale probe from an earlier keep_ready/proxy generation; ignore completely.
          continue;
        }
        if !res.still_keep_ready && cur_acc.keep_ready {
          continue;
        }
        let cur_fp = Self::account_route_fingerprint_locked(&locked.store, &cur_acc);
        let was_ready = Self::is_lightweight_muse_channel_ready(
          locked.muse_vm_keep_alive_state.get(&res.key),
          cur_fp.as_deref(),
          done_at,
        );
        let overall_ok = res.vm_ok.unwrap_or(true) && res.channel_ok;
        let entry = locked.muse_vm_keep_alive_state.entry(res.key.clone()).or_default();
        if entry.route_fingerprint.as_deref() != Some(res.route_fp.as_str()) {
          entry.vm_ready = false;
          entry.channel_ready = false;
          entry.channel_last_verified_ms = 0;
          entry.route_fingerprint = Some(res.route_fp.clone());
        }
        if let Some(v_ok) = res.vm_ok {
          entry.vm_ready = v_ok;
          record_muse_vm_keep_alive_outcome(entry, done_at, overall_ok);
        } else if !overall_ok {
          record_muse_vm_keep_alive_outcome(entry, done_at, false);
        }
        if res.still_keep_ready {
          entry.channel_ready = res.channel_ok;
          if res.channel_ok {
            entry.channel_last_verified_ms = done_at;
          } else {
            entry.channel_last_verified_ms = 0;
          }
          let now_ready = Self::is_lightweight_muse_channel_ready(
            Some(entry),
            cur_fp.as_deref(),
            done_at,
          );
          if was_ready != now_ready {
            status_changed = true;
          }
          if overall_ok {
            if locked.keep_ready_errors.remove(&res.key).is_some() {
              status_changed = true;
            }
            if locked.keep_ready_waiting_reasons.remove(&res.key).is_some() {
              status_changed = true;
            }
          } else if let Some(err) = res.err {
            if locked.keep_ready_errors.get(&res.key) != Some(&err) {
              locked.keep_ready_errors.insert(res.key.clone(), err);
              status_changed = true;
            }
          }
        }
        if overall_ok {
          warmed_count += 1;
        }
      }
      if status_changed {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }

    warmed_count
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

  #[allow(dead_code)]
  pub(super) async fn run_background_keep_alive_tick_with_mode(
    self: &Arc<Self>,
    app: &AppHandle,
    force_all: bool,
  ) -> KeepAliveReport {
    self
      .run_background_keep_alive_tick_with_scope(app, KeepAliveScope::AllAuthenticated, force_all)
      .await
  }

  pub(super) async fn run_background_keep_alive_tick_with_scope(
    self: &Arc<Self>,
    app: &AppHandle,
    scope: KeepAliveScope,
    force_all: bool,
  ) -> KeepAliveReport {
    use futures_util::stream::{self, StreamExt};

    let now = now_ms();
    struct KeepAliveCandidate {
      key: AccountKey,
      proxy_url: Option<Url>,
      proxy_raw: String,
      app_data_dir: PathBuf,
      profile_dir: PathBuf,
      spec: ProviderSpec,
      entry_url: Url,
    }
    let (total_auth, selected): (usize, Vec<KeepAliveCandidate>) = {
      let mut locked = self.inner.lock().await;
      let mut total_auth = 0usize;
      let mut candidates = Vec::new();
      let mut skipped_proxy_err: Vec<(AccountKey, u64)> = Vec::new();
      for acc in &locked.store.accounts {
        if acc.auth_state != AuthState::Authenticated {
          continue;
        }
        total_auth += 1;
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        if !scope_matches_account(&scope, &key, acc.keep_ready) {
          continue;
        }
        let min_interval = keep_alive_interval_for_account(acc, now);
        if !force_all {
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
        let proxy_url = match Self::resolve_account_effective_proxy_strict(&locked.store, acc) {
          Ok(p) => p,
          Err(err) => {
            crate::applog!(
              "[keep-alive] 跳过账号 {}:{}（代理配置未就绪，禁止直连退回）: {}",
              key.provider_id.as_str(),
              key.uuid,
              err
            );
            skipped_proxy_err.push((key, min_interval));
            continue;
          }
        };
        let proxy_raw = proxy_url
          .as_ref()
          .map(platform::format_account_proxy)
          .unwrap_or_default();
        let profile_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
        candidates.push(KeepAliveCandidate {
          key,
          proxy_url,
          proxy_raw,
          app_data_dir: locked.app_data_dir.clone(),
          profile_dir,
          spec,
          entry_url,
        });
        if !force_all && candidates.len() >= KEEP_ALIVE_BATCH_LIMIT {
          break;
        }
      }
      for (k, min_interval) in skipped_proxy_err {
        // Retry in ~30s once proxy/relay finishes starting, rather than waiting a full cycle.
        let retry_ts = now.saturating_sub(min_interval.saturating_sub(30_000));
        locked.keep_alive_last_at.insert(k, retry_ts);
      }
      for cand in &candidates {
        locked.keep_alive_last_at.insert(cand.key.clone(), now);
      }
      (total_auth, candidates)
    };

    let per_account_counts: Vec<(usize, usize)> = stream::iter(selected)
      .map(|cand| async move {
        let KeepAliveCandidate {
          key,
          proxy_url,
          proxy_raw,
          app_data_dir,
          profile_dir,
          spec,
          entry_url,
        } = cand;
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
              // Always sync rotated cookies into the webview store FIRST before updating vault/metadata
              // so Windows WebView2 cannot later overwrite the vault with stale cookies.
              match self
                .write_imported_cookies_to_store(
                  app,
                  &key,
                  &entry_url,
                  &proxy_raw,
                  &profile_dir,
                  &merged,
                )
                .await
              {
                Ok(summary_opt) => {
                  let _ = cookie_vault::upsert_account_cookies(&app_data_dir, &key, merged.clone());
                  Self::invalidate_account_cookie_cache(&key);
                  #[cfg(desktop)]
                  {
                    let summary = summary_opt
                      .unwrap_or_else(|| summarize_imported_cookies_expiry(&merged, now_ms()));
                    self.apply_cookie_expiry_summary(app, &key, summary).await;
                  }
                  #[cfg(not(desktop))]
                  let _ = summary_opt;
                }
                Err(err) => {
                  crate::applog!(
                    "[keep-alive] 写入轮换后 Cookie 到网页存储失败（{}:{}），保留既有会话避免覆盖: {}",
                    key.provider_id.as_str(),
                    key.uuid,
                    err
                  );
                }
              }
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
      remark: None,
      account_email: None,
      account_email_manual: false,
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
      keep_ready: false,
      keep_ready_updated_at_ms: None,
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
