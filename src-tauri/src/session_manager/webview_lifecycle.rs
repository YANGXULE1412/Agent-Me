use super::*;

#[cfg(desktop)]
#[derive(Default)]
pub(super) struct InitialProxyLoad {
  deadline: Option<std::time::Instant>,
  foreground: bool,
  // A targeted card load must not cascade into predictive prewarming.
  card_requested: bool,
  rendering_grace: bool,
  navigation_renewed: bool,
}

#[cfg(desktop)]
impl InitialProxyLoad {
  fn card_background(&self) -> bool {
    self.card_requested && !self.foreground
  }

  fn arm(&mut self, now: std::time::Instant) {
    self.deadline = Some(now + std::time::Duration::from_secs(30));
  }

  fn promote(&mut self, now: std::time::Instant) {
    if !self.foreground && self.deadline.is_some() {
      self.arm(now);
    }
    self.foreground = true;
  }

  // A login redirect may begin late. A redirect loop must still have a finite deadline.
  fn redirected(&mut self, now: std::time::Instant) {
    if self.deadline.is_some() && !self.navigation_renewed {
      self.navigation_renewed = true;
      self.arm(now);
    }
  }

  fn expired(&mut self, now: std::time::Instant, rendering: bool) -> bool {
    if self.deadline.is_none_or(|end| end > now) {
      return false;
    }
    // Allow one last native completion event, never renew on a persistent placeholder.
    if rendering && !self.rendering_grace {
      self.rendering_grace = true;
      self.deadline = Some(now + std::time::Duration::from_secs(5));
      return false;
    }
    true
  }
}

#[cfg(all(test, desktop))]
mod initial_proxy_load_tests {
  use super::InitialProxyLoad;
  use std::time::{Duration, Instant};

  #[test]
  fn muse_card_background_ends_only_on_foreground_promotion() {
    assert!(!InitialProxyLoad::default().card_background());
    let mut card = InitialProxyLoad { card_requested: true, ..Default::default() };
    let start = Instant::now();
    card.arm(start);
    card.redirected(start);
    assert!(card.card_background());
    card.promote(start);
    assert!(!card.card_background());
  }

  #[test]
  fn first_promotion_restores_budget_once() {
    let at = |second| Duration::from_secs(second);
    let start = Instant::now();
    let mut load = InitialProxyLoad::default();
    load.arm(start);
    load.promote(start + at(28));
    assert_eq!(load.deadline, Some(start + at(58)));
    assert!(!load.expired(start + at(30), false));
    load.promote(start + at(55));
    assert_eq!(load.deadline, Some(start + at(58)));
    assert!(load.expired(start + at(58), false));
  }

  #[test]
  fn foreground_navigation_and_rendering_grace_are_bounded() {
    let start = Instant::now();
    let mut load = InitialProxyLoad::default();
    load.promote(start);
    load.arm(start);
    load.promote(start + Duration::from_secs(29));
    assert!(!load.expired(start + Duration::from_secs(30), true));
    assert!(load.expired(start + Duration::from_secs(35), true));
  }

  #[test]
  fn repeated_redirects_cannot_extend_the_timeout_forever() {
    let start = Instant::now();
    let mut load = InitialProxyLoad::default();
    load.arm(start);
    load.redirected(start + Duration::from_secs(20));
    load.redirected(start + Duration::from_secs(49));
    assert!(load.expired(start + Duration::from_secs(50), false));
  }

  #[test]
  fn foreground_during_final_probe_invalidates_old_timeout() {
    let start = Instant::now();
    let mut load = InitialProxyLoad::default();
    load.arm(start);
    load.promote(start + Duration::from_secs(30));
    assert!(!load.expired(start + Duration::from_millis(30_600), false));
    assert!(load.expired(start + Duration::from_secs(60), false));
  }
}

#[cfg_attr(not(desktop), allow(dead_code))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct WebviewReadiness {
  pub paint_ready: bool,
  pub input_ready: bool,
}

#[cfg(desktop)]
impl WebviewReadiness {
  pub(super) fn ready_before_finish(&self, started_url: &Url, current_url: Option<&Url>) -> bool {
    self.input_ready && current_url == Some(started_url)
  }
}

impl SessionManager {
  pub async fn set_modal_active(
    &self,
    app: &AppHandle,
    active: bool,
  ) -> Result<ManagerSnapshot, String> {
    let mut locked = self.inner.lock().await;
    locked.modal_active = active;
    #[cfg(desktop)]
    Self::apply_desktop_layout_locked(app, &locked);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(Self::snapshot_from_locked(&locked))
  }

  pub fn ui_zoom_factor(&self) -> f64 {
    (normalize_ui_zoom_percent(self.ui_zoom_percent.load(Ordering::SeqCst)) as f64) / 100.0
  }

  pub(super) fn apply_ui_zoom_to_webviews(app: &AppHandle, zoom_percent: u16, warm_labels: &[String]) {
    let factor = (normalize_ui_zoom_percent(zoom_percent) as f64) / 100.0;
    #[cfg(desktop)]
    if let Some(mgr_wv) = app.get_webview("manager") {
      let _ = mgr_wv.set_zoom(factor);
    }
    #[cfg(target_os = "ios")]
    {
      use tauri::Manager;
      if let Some(mgr_wv) = app.get_webview_window("manager") {
        let _ = mgr_wv.set_zoom(factor);
      }
    }
    #[cfg(target_os = "android")]
    let _ = (app, factor);
    #[cfg(desktop)]
    for label in warm_labels {
      if let Some(wv) = app.get_webview(label) {
        let _ = wv.set_zoom(factor);
      }
    }
    #[cfg(not(desktop))]
    let _ = warm_labels;
  }

  pub(super) fn update_ui_zoom_locked(
    &self,
    locked: &mut InnerState,
    next: u16,
    persist: bool,
    preview_only: bool,
  ) -> Option<ManagerSnapshot> {
    if persist {
      locked.store.settings.ui_zoom_percent = next;
      self.ui_zoom_percent.store(next, Ordering::SeqCst);
      self.schedule_debounced_store_save();
      self.mark_store_dirty();
    }
    // Slider previews only update live WebViews. Keep full replies for saves and older clients.
    (persist || !preview_only).then(|| Self::snapshot_from_locked(locked))
  }

  pub async fn set_ui_zoom(
    &self,
    app: &AppHandle,
    zoom_percent: u16,
    persist: bool,
    preview_only: bool,
  ) -> Result<Option<ManagerSnapshot>, String> {
    let next = normalize_ui_zoom_percent(zoom_percent);
    let (snap, warm_labels) = {
      let mut locked = self.inner.lock().await;
      #[cfg(desktop)]
      let labels = locked
        .warm_pool
        .values()
        .flat_map(|e| {
          std::iter::once(e.webview_label.clone()).chain(e.popup_label.clone().into_iter())
        })
        .chain(locked.builtin_browser_tabs.iter().map(|t| t.label.clone()))
        .collect::<Vec<_>>();
      #[cfg(not(desktop))]
      let labels: Vec<String> = Vec::new();
      (self.update_ui_zoom_locked(&mut locked, next, persist, preview_only), labels)
    };
    Self::apply_ui_zoom_to_webviews(app, next, &warm_labels);
    if let Some(snapshot) = snap.as_ref().filter(|_| persist) {
      self.emit_snapshot(app, snapshot);
    }
    Ok(snap)
  }

  pub async fn set_desktop_drawer_open(
    &self,
    app: &AppHandle,
    open: bool,
  ) -> Result<(), String> {
    let mut locked = self.inner.lock().await;
    locked.desktop_drawer_open = open;
    #[cfg(desktop)]
    Self::apply_desktop_layout_locked(app, &locked);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
  }

  pub async fn set_desktop_left_pane_width(
    &self,
    app: &AppHandle,
    width: f64,
    top_offset: Option<f64>,
    viewport_width: Option<f64>,
    viewport_height: Option<f64>,
  ) -> Result<(), String> {
    let clamped_width = if width.is_finite() {
      width.clamp(0.0, 900.0)
    } else {
      LEFT_PANE_WIDTH
    };
    let clamped_top = top_offset.and_then(|v| {
      if v.is_finite() {
        Some(v.clamp(0.0, 200.0))
      } else {
        None
      }
    });

    #[cfg(desktop)]
    let (next_zoom_x, next_zoom_y) = {
      let win_dims = app.get_window("main").and_then(|main_win| {
        let phys = main_win.inner_size().ok()?;
        let scale = main_win.scale_factor().ok()?;
        if scale > 0.0 {
          Some(((phys.width as f64) / scale, (phys.height as f64) / scale))
        } else {
          None
        }
      });
      if let Some((win_w, win_h)) = win_dims {
        let zx = viewport_width
          .filter(|v| v.is_finite() && *v > 100.0)
          .map(|vw| (win_w / vw).clamp(0.5, 3.0));
        let zy = viewport_height
          .filter(|v| v.is_finite() && *v > 100.0)
          .map(|vh| (win_h / vh).clamp(0.5, 3.0));
        (zx, zy)
      } else {
        (None, None)
      }
    };
    #[cfg(not(desktop))]
    let (next_zoom_x, next_zoom_y): (Option<f64>, Option<f64>) = {
      let _ = (viewport_width, viewport_height);
      (None, None)
    };

    let mut locked = self.inner.lock().await;
    let mut changed = (locked.desktop_left_pane_width - clamped_width).abs() >= 0.25;
    locked.desktop_left_pane_width = clamped_width;

    if let Some(t) = clamped_top {
      if (locked.desktop_top_offset - t).abs() >= 0.25 {
        changed = true;
      }
      locked.desktop_top_offset = t;
    }
    if let Some(zx) = next_zoom_x {
      if (locked.desktop_css_zoom_x - zx).abs() >= 0.005 {
        changed = true;
      }
      locked.desktop_css_zoom_x = zx;
    }
    if let Some(zy) = next_zoom_y {
      if (locked.desktop_css_zoom_y - zy).abs() >= 0.005 {
        changed = true;
      }
      locked.desktop_css_zoom_y = zy;
    }

    if !changed {
      return Ok(());
    }
    #[cfg(desktop)]
    Self::apply_desktop_layout_locked(app, &locked);
    #[cfg(not(desktop))]
    let _ = app;
    Ok(())
  }

  pub async fn set_app_theme(
    &self,
    app: &AppHandle,
    mode: &str,
    effective_dark: bool,
  ) -> Result<(), String> {
    let _ = effective_dark;
    #[cfg(desktop)]
    {
      let theme = match mode.trim() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
      };
      if let Some(main_win) = app.get_window("main") {
        let _ = main_win.set_theme(theme);
      }
    }
    #[cfg(not(desktop))]
    let _ = (app, mode);
    Ok(())
  }

  pub async fn open_official_site(
    &self,
    app: &AppHandle,
    raw_provider: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let homepage = {
      let locked = self.inner.lock().await;
      let _ = locked;
      resolve_provider(&provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?
        .info
        .homepage_url
    };

    #[cfg(desktop)]
    {
      let _ = app;
      let url_to_open = homepage.clone();
      tokio::task::spawn_blocking(move || platform::open_external_browser(&url_to_open))
        .await
        .map_err(|e| format!("打开官网浏览器任务异常: {e}"))??;
    }
    #[cfg(mobile)]
    {
      crate::platform::mobile::open_external_url(app, &homepage).await?;
    }

    Ok(self.get_snapshot().await)
  }

  pub async fn resolve_uuid_conflict(
    &self,
    keep_provider_raw: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let keep_provider =
      ProviderId::parse(keep_provider_raw).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;

    let mut locked = self.inner.lock().await;
    let mut kept_first = false;
    for acc in &mut locked.store.accounts {
      if acc.uuid == uuid {
        if acc.provider_id == keep_provider && !kept_first {
          kept_first = true;
        } else {
          acc.uuid = Uuid::new_v4().hyphenated().to_string();
        }
      }
    }
    locked.conflicts = detect_conflicts(&locked.store.accounts);
    if locked.conflicts.is_empty() {
      locked.notice = None;
    }
    let save_rev = self.bump_store_disk_revision();
    let snap = Self::snapshot_from_locked(&locked);
    drop(locked);
    self.persist_store_serialized(save_rev).await?;
    Ok(snap)
  }

  pub async fn dismiss_notice(&self) -> ManagerSnapshot {
    let mut locked = self.inner.lock().await;
    locked.notice = None;
    Self::snapshot_from_locked(&locked)
  }

  pub async fn switch_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let key = AccountKey { provider_id, uuid };
    let res = self.switch_account_internal(app, key, false).await;
    #[cfg(desktop)]
    if res.is_ok() {
      let mgr_px = Arc::clone(self);
      let app_px = app.clone();
      tauri::async_runtime::spawn(async move {
        mgr_px
          .refresh_builtin_browser_proxy_if_following_active(&app_px)
          .await;
      });
    }
    res
  }

  pub async fn switch_account_by_index(
    self: &Arc<Self>,
    app: &AppHandle,
    index_1_based: u8,
  ) -> Result<ManagerSnapshot, String> {
    if index_1_based == 0 {
      return Ok(self.get_snapshot().await);
    }
    let (provider_id, target_uuid) = {
      let locked = self.inner.lock().await;
      let pid = locked.selected_provider_id.clone();
      let accounts: Vec<_> = locked
        .store
        .accounts
        .iter()
        .filter(|a| a.provider_id == pid)
        .collect();
      let idx = (index_1_based - 1) as usize;
      if let Some(acc) = accounts.get(idx) {
        (pid, acc.uuid.clone())
      } else {
        return Ok(Self::snapshot_from_locked(&locked));
      }
    };
    self.switch_account(app, provider_id.as_str(), &target_uuid).await
  }

  pub async fn trigger_silent_sync(self: &Arc<Self>, app: &AppHandle, force: bool) {
    let now = now_ms();
    let (isolate_same_proxy, interval_mins) = {
      let locked = self.inner.lock().await;
      (
        locked.store.settings.isolate_same_proxy_keep_alive,
        locked.store.settings.silent_sync_interval_mins,
      )
    };
    if !force {
      if interval_mins == 0 {
        return;
      }
      let cooldown_ms = (interval_mins as u64) * 60_000;
      let last = self.last_sync_timestamp.load(Ordering::SeqCst);
      if now > last && now - last < cooldown_ms {
        return;
      }
    }
    self.last_sync_timestamp.store(now, Ordering::SeqCst);

    #[cfg(not(desktop))]
    {
      let _ = isolate_same_proxy;
      let (cue_uuids, lw_keys): (Vec<String>, Vec<AccountKey>) = {
        let locked = self.inner.lock().await;
        let cues = locked
          .store
          .accounts
          .iter()
          .filter(|a| a.provider_id.is_cue() && a.auth_state == AuthState::Authenticated)
          .map(|a| a.uuid.clone())
          .collect();
        let lws = locked
          .store
          .accounts
          .iter()
          .filter(|a| {
            a.auth_state == AuthState::Authenticated
              && a.lightweight_chat
              && (a.provider_id.is_hark()
                || a.provider_id.is_muse()
                || a.provider_id.is_xiaodou()
                || a.provider_id.is_dot())
          })
          .map(|a| AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          })
          .collect();
        (cues, lws)
      };
      for uuid in cue_uuids {
        let mgr_cue = Arc::clone(self);
        let app_cue = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr_cue.refresh_cue_account_status(&app_cue, &uuid).await;
        });
      }
      for key in lw_keys {
        let mgr_lw = Arc::clone(self);
        let app_lw = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr_lw.refresh_lightweight_account_status(&app_lw, key, false).await;
        });
      }
    }

    #[cfg(desktop)]
    {
      let warm_targets = {
        let mut locked = self.inner.lock().await;
        if force {
          locked.prewarm_failed.clear();
        }
        let active_key = locked.active_slot.as_ref().map(|s| s.account_key.clone());
        locked
          .warm_pool
          .iter()
          .filter(|(k, _)| force || !isolate_same_proxy || active_key.as_ref() == Some(*k))
          .map(|(k, v)| (k.clone(), v.webview_label.clone(), v.view_instance_id, Arc::downgrade(&v.identity_probe)))
          .collect::<Vec<_>>()
      };

      #[cfg(target_os = "macos")]
      let warm_set: HashSet<AccountKey> = warm_targets.iter().map(|(k, ..)| k.clone()).collect();

      for (idx, (key, wv_label, vid, probe_gate)) in warm_targets.into_iter().enumerate() {
        if idx > 0 {
          tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        if probe_gate.upgrade().is_none() {
          continue;
        }
        if let Some(wv) = app.get_webview(&wv_label) {
          let _ = wv.eval(r#"(() => {
            try {
              if (typeof window.__maamVerifySession === 'function') {
                window.__maamVerifySession(true);
              }
              if (typeof window.__maamRefreshBackendQuota === 'function') {
                window.__maamRefreshBackendQuota(true);
              }
            } catch (_) {}
          })()"#);

          let mgr = Arc::clone(self);
          let app_handle = app.clone();
          tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(350)).await;
            if let Some(probe) = Self::eval_identity_probe(&wv, probe_gate).await {
              if probe.is_auth {
                let usable_name = is_usable_display_name(&probe.display_name)
                  .then(|| probe.display_name.trim().to_string());
                let fallback_email = if !probe.email.is_empty() {
                  Some(probe.email)
                } else if !probe.typed.is_empty() {
                  Some(probe.typed)
                } else {
                  let locked = mgr.inner.lock().await;
                  locked.cookie_identity_hints.get(&key).cloned()
                };
                let resolved_identity = usable_name.or(fallback_email);
                let soft_identity: Option<String> = None;
                let (just_authenticated, _) = mgr
                  .apply_detected_metadata(
                    &app_handle,
                    key.clone(),
                    vid,
                    resolved_identity,
                    soft_identity,
                    if probe.avatar.is_empty() {
                      None
                    } else {
                      Some(probe.avatar)
                    },
                    if probe.quota_text.is_empty() {
                      None
                    } else {
                      Some(probe.quota_text)
                    },
                    probe.quota_pct,
                    probe.quota_detail,
                  )
                  .await;
                if !probe.agent_name.is_empty() {
                  mgr
                    .apply_detected_agent_name(&app_handle, key.clone(), vid, &probe.agent_name)
                    .await;
                }
                mgr
                  .refresh_account_cookie_expiry(&app_handle, key, force || just_authenticated)
                  .await;
              } else if probe.logged_out {
                let was_auth = {
                  let locked = mgr.inner.lock().await;
                  locked.store.accounts.iter().any(|a| {
                    a.provider_id == key.provider_id
                      && a.uuid == key.uuid
                      && a.auth_state == AuthState::Authenticated
                  })
                };
                mgr.apply_logged_out_state(&app_handle, key.clone(), vid).await;
                if probe.stale_session && was_auth && probe.typed.is_empty() {
                  if key.provider_id.is_muse() {
                    if let Ok(u) = Url::parse("https://muse.ai/api/logout") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_hark() {
                    if let Ok(u) = Url::parse("https://app.hark.com/login") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_cue() {
                    if let Ok(u) = Url::parse("https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcue") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_xiaodou() {
                    if let Ok(u) = Url::parse("https://www.doubao.com/") {
                      let _ = wv.navigate(u);
                    }
                  } else if key.provider_id.is_dot() {
                    if let Ok(u) = Url::parse("https://chatgpt.com/dots") {
                      let _ = wv.navigate(u);
                    }
                  }
                }
              } else if !probe.page_error.is_empty() {
                mgr
                  .apply_page_error_state(&app_handle, key, vid, probe.page_error)
                  .await;
              }
            }
          });
        }
      }

      #[cfg(target_os = "macos")]
      {
        let cold_auth_keys: Vec<AccountKey> = {
          let locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .iter()
            .filter(|a| a.auth_state == AuthState::Authenticated && !a.provider_id.is_cue())
            .map(|a| AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            })
            .filter(|k| !warm_set.contains(k))
            .collect()
        };
        for key in cold_auth_keys {
          let mgr_cold = Arc::clone(self);
          let app_cold = app.clone();
          tauri::async_runtime::spawn(async move {
            mgr_cold.refresh_account_cookie_expiry(&app_cold, key, force).await;
          });
        }
      }

      {
        let (cue_uuids, lw_keys): (Vec<String>, Vec<AccountKey>) = {
          let locked = self.inner.lock().await;
          let cues = locked
            .store
            .accounts
            .iter()
            .filter(|a| a.provider_id.is_cue() && a.auth_state == AuthState::Authenticated)
            .map(|a| a.uuid.clone())
            .collect();
          let lws = locked
            .store
            .accounts
            .iter()
            .filter(|a| {
              a.auth_state == AuthState::Authenticated
                && a.lightweight_chat
                && (a.provider_id.is_hark()
                  || a.provider_id.is_muse()
                  || a.provider_id.is_xiaodou()
                  || a.provider_id.is_dot())
            })
            .map(|a| AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            })
            .collect();
          (cues, lws)
        };
        for uuid in cue_uuids {
          let mgr_cue = Arc::clone(self);
          let app_cue = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_cue.refresh_cue_account_status(&app_cue, &uuid).await;
          });
        }
        for key in lw_keys {
          let mgr_lw = Arc::clone(self);
          let app_lw = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_lw.refresh_lightweight_account_status(&app_lw, key, false).await;
          });
        }
      }

      if force || !isolate_same_proxy {
        let mgr_prewarm = Arc::clone(self);
        let app_prewarm = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_prewarm.prewarm_next_cold_account(&app_prewarm).await;
        });
      }
    }
  }

  #[cfg(desktop)]
  fn consume_outgoing_foreground_reply_locked(app: &AppHandle, locked: &InnerState, next_key: &AccountKey) {
    if !locked.store.settings.notify_only_when_background {
      return;
    }
    if let Some(slot) = &locked.active_slot {
      if slot.committed && slot.account_key != *next_key {
        if let Some(entry) = locked.warm_pool.get(&slot.account_key) {
          if let Some(wv) = app.get_webview(&entry.webview_label) {
            let _ = wv.eval("window.__maamPopWebReply && window.__maamPopWebReply()");
          }
        }
      }
    }
  }

  pub(super) async fn switch_account_internal(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    is_cold_start: bool,
  ) -> Result<ManagerSnapshot, String> {
    let next_seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
    self.switch_account_at_seq(app, key, is_cold_start, next_seq).await
  }

  pub(super) async fn switch_account_at_seq(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    is_cold_start: bool,
    next_seq: u64,
  ) -> Result<ManagerSnapshot, String> {
    {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != next_seq {
        return Ok(Self::snapshot_from_locked(&locked));
      }
      if locked.active_group_id.is_none() && !is_cold_start && !locked.store.profile_cleanup_pending(&key) {
        let is_native_stage = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .is_some_and(Self::uses_native_direct_stage);
        #[cfg(desktop)]
        let warm_alive = is_native_stage
          || locked
            .warm_pool
            .get(&key)
            .is_some_and(|e| app.get_webview(&e.webview_label).is_some());
        #[cfg(not(desktop))]
        let warm_alive = true;
        let same_committed = warm_alive
          && locked
            .active_slot
            .as_ref()
            .is_some_and(|slot| slot.committed && slot.account_key == key);
        if same_committed {
          if let Some(slot) = &mut locked.active_slot {
            slot.switch_seq = next_seq;
          }
          #[cfg(desktop)]
          let (wake_label, snap) = {
            *locked
              .last_applied_layout
              .lock()
              .unwrap_or_else(|e| e.into_inner()) = None;
            Self::apply_desktop_layout_locked(app, &locked);
            let label = (!locked.modal_active)
              .then(|| {
                locked
                  .warm_pool
                  .get(&key)
                  .map(|e| e.webview_label.clone())
              })
              .flatten();
            (label, Self::snapshot_from_locked(&locked))
          };
          #[cfg(not(desktop))]
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          #[cfg(desktop)]
          if let Some(label) = wake_label {
            self.wake_foreground_desktop_webview(app, next_seq, key, &label, false);
          }
          return Ok(snap);
        }
      }
    }

    let (needs_cue_probe, needs_lw_probe, should_resume_pull) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty()
        || key.provider_id.is_external()
        || locked.store.profile_cleanup_pending(&key)
      {
        (false, false, false)
      } else if let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      {
        (
          key.provider_id.is_cue() && acc.auth_state != AuthState::Authenticated,
          (key.provider_id.is_xiaodou()
            || key.provider_id.is_dot()
            || (cfg!(mobile) && (key.provider_id.is_hark() || key.provider_id.is_muse())))
            && acc.lightweight_chat
            && acc.auth_state != AuthState::Authenticated,
          acc.auth_state != AuthState::Authenticated
            && locked.store.settings.webdav.auto_sync_enabled
            && locked.store.settings.webdav.auto_pull_on_resume,
        )
      } else {
        (false, false, false)
      }
    };
    if should_resume_pull {
      self.trigger_cloud_pull_on_resume(app, 25_000);
    }
    if needs_cue_probe {
      let cookie_header = self
        .read_cue_cookie_header_for_key(app, &key)
        .await
        .unwrap_or_default();
      if crate::protocol_cue::extract_cue_token(&cookie_header).is_some() {
        let _ = self.refresh_cue_account_status(app, &key.uuid).await;
      }
    } else if needs_lw_probe {
      let _ = self
        .refresh_lightweight_account_status(app, key.clone(), false)
        .await;
    }
    if (needs_cue_probe || needs_lw_probe) && self.current_seq.load(Ordering::SeqCst) != next_seq {
      return Ok(self.get_snapshot().await);
    }

    #[cfg(desktop)]
    {
      enum DesktopSwitchPlan {
        InstantWarm {
          view_instance_id: u64,
          webview_label: String,
          modal_active: bool,
          need_identity_watcher: bool,
          probe_notify: Arc<tokio::sync::Notify>,
          snapshot: ManagerSnapshot,
        },
        AwaitWarmLoading {
          view_instance_id: u64,
          snapshot: ManagerSnapshot,
        },
        CreateCold {
          account: AccountRecord,
          app_data_dir: PathBuf,
          view_instance_id: u64,
        },
        Abort(ManagerSnapshot),
      }

      let plan = {
        let mut locked = self.inner.lock().await;
        if self.current_seq.load(Ordering::SeqCst) != next_seq {
          return Ok(Self::snapshot_from_locked(&locked));
        }
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，已停留在管理页".to_string());
        }
        if self.main_window_focused.load(Ordering::Acquire) {
          Self::consume_outgoing_foreground_reply_locked(app, &locked, &key);
        }
        if let Some(outgoing) = locked.active_slot.as_ref().filter(|s| s.committed && s.account_key != key) {
          if let Some(entry) = locked.warm_pool.get(&outgoing.account_key) {
            entry.probe_notify.notify_one();
          }
        }
        if key.provider_id.is_external() {
          let ext = locked
            .store
            .external_agents
            .iter()
            .find(|e| e.account_key() == key)
            .cloned()
            .ok_or_else(|| "未找到对应的 API / CLI 成员配置".to_string())?;
          locked.active_group_id = None;
          locked.cue_browser_waiting_uuid = None;
          locked.hark_browser_waiting_uuid = None;
          locked.notice = None;
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
          locked.active_slot = Some(ActiveSessionSlot {
            account_key: key.clone(),
            view_instance_id: vid,
            switch_seq: next_seq,
            committed: true,
          });
          self.active_view_id.store(vid, Ordering::SeqCst);
          if let Some(main_win) = app.get_window("main") {
            let tag = if key.provider_id.is_api() { "API" } else { "CLI" };
            let _ = main_win.set_title(&format!("{tag} · {}", ext.name));
          }
          Self::apply_desktop_layout_locked(app, &locked);
          return Ok(Self::snapshot_from_locked(&locked));
        }
        let spec = resolve_provider(&key.provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        if !spec.info.enabled {
          return Err(format!("{} 尚未开放应用内嵌", spec.info.name));
        }
        if locked.store.profile_cleanup_pending(&key) {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.notice = Some("该账号正在清理本地资料，请稍后重试或重新创建".to_string());
          DesktopSwitchPlan::Abort(Self::snapshot_from_locked(&locked))
        } else {
          let Some(account_idx) = locked
            .store
            .accounts
            .iter()
            .position(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          else {
            self.hide_foreground_slot(app, next_seq, &mut locked).await;
            locked.notice = Some("账号归属核对失败，已回到管理页".to_string());
            return Ok(Self::snapshot_from_locked(&locked));
          };

          locked.active_group_id = None;
          locked.selected_provider_id = key.provider_id.clone();
          locked.cue_browser_waiting_uuid = None;
          locked.hark_browser_waiting_uuid = None;
          locked.notice = None;
          locked.prewarm_failed.remove(&key);
          if Self::uses_native_direct_stage(&locked.store.accounts[account_idx]) {
            let authenticated = locked.store.accounts[account_idx].auth_state == AuthState::Authenticated;
            self.hide_foreground_slot(app, next_seq, &mut locked).await;
            if let Some(entry) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, entry);
            }
            let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
            locked.active_slot = Some(ActiveSessionSlot {
              account_key: key.clone(),
              view_instance_id: vid,
              switch_seq: next_seq,
              committed: true,
            });
            self.active_view_id.store(vid, Ordering::SeqCst);
            if let Some(main_win) = app.get_window("main") {
              let _ = main_win.set_title(&format!(
                "{} · {}",
                spec.info.short_name,
                Self::account_display_name(&locked.store.accounts[account_idx])
              ));
            }
            Self::apply_desktop_layout_locked(app, &locked);
            let snap = Self::snapshot_from_locked(&locked);
            drop(locked);
            if key.provider_id.is_cue() {
              let mgr_bg = Arc::clone(self);
              let app_bg = app.clone();
              let uuid_bg = key.uuid.clone();
              tauri::async_runtime::spawn(async move {
                let _ = mgr_bg.refresh_cue_account_status(&app_bg, &uuid_bg).await;
              });
            } else if (key.provider_id.is_xiaodou() || key.provider_id.is_dot())
              && authenticated
            {
              let mgr_bg = Arc::clone(self);
              let app_bg = app.clone();
              let key_bg = key.clone();
              tauri::async_runtime::spawn(async move {
                let _ = mgr_bg.refresh_lightweight_account_status(&app_bg, key_bg, false).await;
              });
            }
            return Ok(snap);
          }
          if locked.store.settings.isolate_same_proxy_keep_alive {
            Self::evict_same_proxy_group_warm_entries(app, &mut locked, &key);
          }

          let warm_state = locked.warm_pool.get(&key).and_then(|entry| {
            // A sync can update the account while its cached page is still open.
            // Recreate the view on selection so its document-start script matches.
            if entry.timezone_at_load != locked.store.accounts[account_idx].timezone {
              return None;
            }
            if app.get_webview(&entry.webview_label).is_some() {
              Some((
                entry.view_instance_id,
                entry.paint_ready,
                entry.watcher_running,
                Arc::clone(&entry.probe_notify),
              ))
            } else {
              None
            }
          });

          if let Some((vid, paint_ready, watcher_running, probe_notify)) = warm_state {
            if paint_ready {
              Self::close_active_slot_popups_locked(app, &mut locked);
              locked.pending_external_auth = None;
              let need_save_last_committed = locked.store.last_committed.as_ref() != Some(&key);
              if need_save_last_committed {
                locked.store.last_committed = Some(key.clone());
              }
              locked.warm_history.record(&key);
              locked
                .last_active_per_provider
                .insert(key.provider_id.clone(), key.clone());
              locked.active_slot = Some(ActiveSessionSlot {
                account_key: key.clone(),
                view_instance_id: vid,
                switch_seq: next_seq,
                committed: true,
              });
              self.active_view_id.store(vid, Ordering::SeqCst);
              let title = format!(
                "{} · {}",
                spec.info.short_name,
                Self::account_display_name(&locked.store.accounts[account_idx])
              );
              if let Some(main_win) = app.get_window("main") {
                let _ = main_win.set_title(&title);
              }
              let need_watcher = !watcher_running;
              let modal_active = locked.modal_active;
              let mut resolved_label = format!("account-{vid}");
              if let Some(entry) = locked.warm_pool.get_mut(&key) {
                entry.last_used_ms = now_ms();
                #[cfg(any(target_os = "macos", windows))]
                {
                  entry.staged_painted = true;
                }
                resolved_label = entry.webview_label.clone();
                if need_watcher {
                  entry.watcher_running = true;
                }
              }
              // InstantWarm starts or wakes the watcher after focus. Don't schedule a second probe here.
              Self::apply_desktop_layout_with_probe_locked(app, &locked, false);
              if need_save_last_committed {
                self.schedule_debounced_store_save();
              }
              let snapshot = Self::snapshot_from_locked(&locked);
              DesktopSwitchPlan::InstantWarm {
                view_instance_id: vid,
                webview_label: resolved_label,
                modal_active,
                need_identity_watcher: need_watcher,
                probe_notify,
                snapshot,
              }
            } else {
              Self::close_active_slot_popups_locked(app, &mut locked);
              locked.pending_external_auth = None;
              if let Some(entry) = locked.warm_pool.get_mut(&key) {
                entry.last_used_ms = now_ms();
                entry.initial_proxy_load.promote(std::time::Instant::now());
              }
              locked.active_slot = Some(ActiveSessionSlot {
                account_key: key.clone(),
                view_instance_id: vid,
                switch_seq: next_seq,
                committed: false,
              });
              self.active_view_id.store(vid, Ordering::SeqCst);
              Self::apply_desktop_layout_locked(app, &locked);
              let snapshot = Self::snapshot_from_locked(&locked);
              DesktopSwitchPlan::AwaitWarmLoading {
                view_instance_id: vid,
                snapshot,
              }
            }
          } else {
            self.hide_foreground_slot(app, next_seq, &mut locked).await;
            if let Some(entry) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, entry);
            }
            let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
            let dir = locked.app_data_dir.clone();
            DesktopSwitchPlan::CreateCold {
              account: locked.store.accounts[account_idx].clone(),
              app_data_dir: dir,
              view_instance_id: vid,
            }
          }
        }
      };

      match plan {
        DesktopSwitchPlan::Abort(snap) => Ok(snap),
        DesktopSwitchPlan::InstantWarm {
          view_instance_id,
          webview_label,
          modal_active,
          need_identity_watcher,
          probe_notify,
          snapshot,
        } => {
          if !modal_active {
            self.wake_foreground_desktop_webview(app, next_seq, key.clone(), &webview_label, false);
          }
          if need_identity_watcher {
            self.spawn_desktop_identity_watcher(app.clone(), key, view_instance_id, probe_notify);
          } else {
            probe_notify.notify_one();
          }
          Ok(snapshot)
        }
        DesktopSwitchPlan::AwaitWarmLoading {
          view_instance_id,
          snapshot,
        } => {
          let _ = view_instance_id;
          Ok(snapshot)
        }
        DesktopSwitchPlan::CreateCold {
          account,
          app_data_dir,
          view_instance_id,
        } => {
          self
            .open_desktop_session(
              app,
              account,
              app_data_dir,
              next_seq,
              view_instance_id,
              is_cold_start,
            )
            .await
        }
      }
    }

    #[cfg(mobile)]
    {
      let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
      let account_record = {
        let mut locked = self.inner.lock().await;
        if !locked.conflicts.is_empty() {
          return Err("存在 UUID 归属冲突，已停留在管理页".to_string());
        }
        if key.provider_id.is_external() {
          if !locked
            .store
            .external_agents
            .iter()
            .any(|e| e.account_key() == key)
          {
            return Err("未找到对应的 API / CLI 成员配置".to_string());
          }
          locked.active_group_id = None;
          locked.notice = None;
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.active_slot = Some(ActiveSessionSlot {
            account_key: key,
            view_instance_id,
            switch_seq: next_seq,
            committed: true,
          });
          self.active_view_id.store(view_instance_id, Ordering::SeqCst);
          return Ok(Self::snapshot_from_locked(&locked));
        }
        let spec = resolve_provider(&key.provider_id)
          .ok_or_else(|| "未找到对应的服务配置".to_string())?;
        if !spec.info.enabled {
          return Err(format!("{} 尚未开放应用内嵌", spec.info.name));
        }
        if locked.store.profile_cleanup_pending(&key) {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.notice = Some("该账号正在清理本地资料，请稍后重试或重新创建".to_string());
          return Ok(Self::snapshot_from_locked(&locked));
        }
        let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
          .cloned()
        else {
          self.hide_foreground_slot(app, next_seq, &mut locked).await;
          locked.notice = Some("账号归属核对失败，已回到管理页".to_string());
          return Ok(Self::snapshot_from_locked(&locked));
        };
        platform::parse_account_proxy(acc.proxy_url.as_deref().unwrap_or_default())?;
        locked.active_group_id = None;
        locked.selected_provider_id = key.provider_id.clone();
        locked.notice = None;
        self.hide_foreground_slot(app, next_seq, &mut locked).await;
        if Self::uses_native_direct_stage(&acc) {
          locked.active_slot = Some(ActiveSessionSlot {
            account_key: key.clone(),
            view_instance_id,
            switch_seq: next_seq,
            committed: true,
          });
          self.active_view_id.store(view_instance_id, Ordering::SeqCst);
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          if key.provider_id.is_cue() {
            let mgr_bg = Arc::clone(self);
            let app_bg = app.clone();
            let uuid_bg = key.uuid.clone();
            tauri::async_runtime::spawn(async move {
              let _ = mgr_bg.refresh_cue_account_status(&app_bg, &uuid_bg).await;
            });
          } else if key.provider_id.is_xiaodou() && acc.auth_state == AuthState::Authenticated {
            let mgr_bg = Arc::clone(self);
            let app_bg = app.clone();
            let key_bg = key.clone();
            tauri::async_runtime::spawn(async move {
              let _ = mgr_bg.refresh_lightweight_account_status(&app_bg, key_bg, false).await;
            });
          }
          return Ok(snap);
        }
        acc
      };

      self
        .open_mobile_session(app, account_record, next_seq, view_instance_id, is_cold_start, None)
        .await
    }
  }

  #[cfg(desktop)]
  pub(super) fn extract_download_filename(path: Option<&std::path::Path>, url: &Url) -> String {
    if let Some(name) = path
      .and_then(|p| p.file_name())
      .and_then(|s| s.to_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      return name.to_string();
    }
    url
      .path_segments()
      .and_then(|mut segments| segments.rfind(|s| !s.is_empty()))
      .filter(|s| !s.is_empty())
      .unwrap_or("下载文件")
      .to_string()
  }

  #[cfg(desktop)]
  pub(super) fn record_recent_download(&self, download_id: u64, path: PathBuf) {
    let mut recent = self.recent_downloads.lock().unwrap_or_else(|e| e.into_inner());
    recent.insert(download_id, path);
    while recent.len() > 32 {
      if let Some(&oldest_id) = recent.keys().min() {
        recent.remove(&oldest_id);
      } else {
        break;
      }
    }
  }

  #[cfg(desktop)]
  pub(super) fn sanitize_download_filename(raw: &str) -> String {
    let cleaned: String = raw
      .trim()
      .chars()
      .map(|ch| {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
          '_'
        } else {
          ch
        }
      })
      .collect();
    let trimmed = cleaned.trim_matches([' ', '.']);
    if trimmed.is_empty() {
      "download".to_string()
    } else {
      trimmed.to_string()
    }
  }

  #[cfg(desktop)]
  pub(super) fn resolve_desktop_download_destination(
    app: &AppHandle,
    url: &Url,
    current_dest: &std::path::Path,
  ) -> PathBuf {
    let fallback_dir = app
      .path()
      .download_dir()
      .ok()
      .or_else(|| app.path().desktop_dir().ok())
      .or_else(|| app.path().home_dir().ok())
      .unwrap_or_else(std::env::temp_dir);

    let raw_parent = current_dest
      .parent()
      .filter(|p| !p.as_os_str().is_empty())
      .map(PathBuf::from);
    let target_dir = match raw_parent {
      Some(dir) if dir.is_absolute() && std::fs::create_dir_all(&dir).is_ok() => dir,
      _ => {
        let _ = std::fs::create_dir_all(&fallback_dir);
        fallback_dir
      }
    };

    let raw_name = Self::extract_download_filename(Some(current_dest), url);
    let safe_name = Self::sanitize_download_filename(&raw_name);
    let mut candidate = target_dir.join(&safe_name);
    if !candidate.exists() {
      return candidate;
    }

    let path_obj = std::path::Path::new(&safe_name);
    let stem = path_obj
      .file_stem()
      .and_then(|s| s.to_str())
      .filter(|s| !s.is_empty())
      .unwrap_or("download");
    let ext = path_obj
      .extension()
      .and_then(|s| s.to_str())
      .filter(|s| !s.is_empty());

    for idx in 1..=999u32 {
      let next_name = match ext {
        Some(e) => format!("{stem} ({idx}).{e}"),
        None => format!("{stem} ({idx})"),
      };
      candidate = target_dir.join(next_name);
      if !candidate.exists() {
        return candidate;
      }
    }
    target_dir.join(format!("{stem}-{}", now_ms()))
  }

  #[cfg(desktop)]
  pub(super) fn is_probable_download_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "https" | "http") {
      return false;
    }
    if let Some(q) = url.query() {
      let ql = q.to_ascii_lowercase();
      if ql.contains("response-content-disposition=")
        || ql.contains("content-disposition=")
        || ql.contains("download=")
        || ql.contains("filename=")
        || ql.contains("attachment")
        || ql.contains("dl=1")
        || ql.contains("x-amz-signature=")
      {
        return true;
      }
    }
    let path_low = url.path().to_ascii_lowercase();
    [
      ".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".mp4", ".webm", ".mov", ".mp3", ".wav",
      ".pdf", ".zip", ".tar", ".gz", ".7z", ".rar", ".csv", ".tsv", ".json", ".md", ".txt", ".docx",
      ".doc", ".xlsx", ".xls", ".pptx", ".ppt", ".py", ".js", ".ts", ".html", ".xml", ".yaml",
      ".yml", ".apk", ".dmg", ".exe", ".msi", ".deb", ".epub",
    ]
    .iter()
    .any(|ext| path_low.ends_with(ext))
  }

  #[cfg(desktop)]
  pub(super) fn unwrap_link_shim_url(url: &Url) -> Option<Url> {
    let host = url.host_str()?.to_ascii_lowercase();
    if !matches!(
      host.as_str(),
      "l.meta.ai" | "l.facebook.com" | "lm.facebook.com" | "l.instagram.com"
    ) {
      return None;
    }
    for (k, v) in url.query_pairs() {
      if k == "u" {
        if let Ok(parsed) = Url::parse(v.as_ref()) {
          if matches!(parsed.scheme(), "https" | "http") {
            return Some(parsed);
          }
        }
      }
    }
    None
  }

  #[cfg(desktop)]
  pub(super) fn is_probable_auth_popup_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    let auth_hosts = [
      "auth",
      "login",
      "oauth",
      "accounts",
      "signin",
      "appleid",
      "idmsa",
      "sso",
    ];
    if auth_hosts.iter().any(|kw| host.contains(kw)) {
      return true;
    }
    let auth_paths = ["/login", "/signin", "/oauth", "/authorize", "/auth", "/sso"];
    auth_paths.iter().any(|kw| path.contains(kw))
  }

  #[cfg(desktop)]
  pub(super) fn format_popup_title(url: &Url) -> String {
    match url.host_str() {
      Some(host) if Self::is_probable_auth_popup_url(url) => format!("登录认证 · {host}"),
      Some(host) => host.to_string(),
      None => "新窗口".to_string(),
    }
  }

  #[cfg(desktop)]
  pub(super) fn handle_desktop_download_event(
    &self,
    app: &AppHandle,
    pending: &std::sync::Mutex<HashMap<String, VecDeque<(u64, PathBuf)>>>,
    event: tauri::webview::DownloadEvent<'_>,
  ) -> bool {
    match event {
      tauri::webview::DownloadEvent::Requested { url, destination } => {
        let resolved_dest = Self::resolve_desktop_download_destination(app, &url, destination.as_path());
        *destination = resolved_dest.clone();
        let download_id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        let filename = Self::extract_download_filename(Some(resolved_dest.as_path()), &url);
        pending
          .lock()
          .unwrap_or_else(|e| e.into_inner())
          .entry(url.as_str().to_string())
          .or_default()
          .push_back((download_id, resolved_dest));
        let _ = app.emit(
          "download-event",
          DownloadNoticeEvent {
            id: download_id,
            filename,
            status: "started",
            error: None,
          },
        );
        true
      }
      tauri::webview::DownloadEvent::Finished { url, path, success } => {
        let entry = {
          let mut map = pending.lock().unwrap_or_else(|e| e.into_inner());
          let popped = map.get_mut(url.as_str()).and_then(VecDeque::pop_front);
          if map.get(url.as_str()).is_some_and(VecDeque::is_empty) {
            map.remove(url.as_str());
          }
          popped
        };
        let (download_id, fallback_path) = match entry {
          Some((id, dest)) => (id, Some(dest)),
          None => (self.download_counter.fetch_add(1, Ordering::SeqCst), None),
        };
        let final_path = path.or(fallback_path);
        let filename = Self::extract_download_filename(final_path.as_deref(), &url);
        if success {
          if let Some(saved_path) = final_path {
            self.record_recent_download(download_id, saved_path);
          }
          let _ = app.emit(
            "download-event",
            DownloadNoticeEvent {
              id: download_id,
              filename,
              status: "completed",
              error: None,
            },
          );
        } else {
          let _ = app.emit(
            "download-event",
            DownloadNoticeEvent {
              id: download_id,
              filename,
              status: "failed",
              error: Some("下载未完成或已取消".to_string()),
            },
          );
        }
        true
      }
      _ => true,
    }
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(super) fn build_desktop_account_webview(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    provider_spec: ProviderSpec,
    parsed_uuid: Uuid,
    profile_dir: &std::path::Path,
    proxy_url: Option<&Url>,
    timezone: Option<&str>,
    webview_label: &str,
    view_instance_id: u64,
    allow_blank: Arc<AtomicBool>,
    alive_flag: Arc<AtomicBool>,
    load_gen: Arc<AtomicU64>,
    paint_ready_flag: Arc<AtomicBool>,
    input_ready_flag: Arc<AtomicBool>,
  ) -> tauri::webview::WebviewBuilder<tauri::Wry> {
    let alive_nav = Arc::clone(&alive_flag);
    let mgr_for_nav = Arc::clone(self);
    let app_for_nav = app.clone();
    let allow_blank_nav = Arc::clone(&allow_blank);
    let spec_for_nav = provider_spec.clone();
    let key_for_nav = key.clone();

    let alive_popup = Arc::clone(&alive_flag);
    let active_vid_popup = Arc::clone(&self.active_view_id);
    let mgr_for_popup = Arc::clone(self);
    let app_for_popup = app.clone();
    let spec_for_popup = provider_spec.clone();
    let key_for_popup = key.clone();
    let popup_counter = Arc::new(AtomicU64::new(1));

    let alive_load = Arc::clone(&alive_flag);
    let load_gen_for_load = Arc::clone(&load_gen);
    let mgr_for_load = Arc::clone(self);
    let app_for_load = app.clone();
    let spec_for_load = provider_spec.clone();
    let key_for_load = key;
    let handle_page_load = !cfg!(windows) || proxy_url.is_none();

    let pending_downloads: Arc<std::sync::Mutex<HashMap<String, VecDeque<(u64, PathBuf)>>>> =
      Arc::new(std::sync::Mutex::new(HashMap::new()));
    let mgr_for_dl = Arc::clone(self);
    let app_for_dl = app.clone();
    let pending_for_dl = Arc::clone(&pending_downloads);
    let mgr_for_popup_dl = Arc::clone(self);
    let app_for_popup_dl = app.clone();
    let pending_for_popup_dl = Arc::clone(&pending_downloads);

    let proto_capture_active = self.protocol_capture.load(Ordering::SeqCst);
    #[allow(unused_mut)]
    let mut builder = tauri::webview::WebviewBuilder::new(
      webview_label,
      tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
    )
    .disable_drag_drop_handler()
    .zoom_hotkeys_enabled(true)
    .focused(false)
    .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
    .initialization_script(&format!(
      "window.__maamAutoApprove = {}; window.__maamProtoCapture = {};",
      if self.auto_approve.load(Ordering::SeqCst) {
        "true"
      } else {
        "false"
      },
      if proto_capture_active {
        "true"
      } else {
        "false"
      }
    ))
    .initialization_script(LOGIN_CAPTURE_INIT_JS.replace(
      "__MAAM_AUTO_APPROVE_WATCHER__",
      WEBVIEW_AUTO_APPROVE_WATCHER_JS,
    ))
    .initialization_script(KEEP_LIVE_VISIBILITY_INIT_JS)
    .initialization_script(BACKGROUND_RAF_INIT_JS)
    .initialization_script(crate::site_adapters::NET_HOOK_INIT_JS)
    .initialization_script(PROTOCOL_CAPTURE_INIT_JS)
    .initialization_script(WEBVIEW_BROWSER_DIRECT_CONTROL_JS);

    if key_for_load.provider_id.is_momo() {
      builder = builder.initialization_script(MOMO_SIGNIN_INIT_JS);
    } else if key_for_load.provider_id.is_hark() {
      builder = builder
        .initialization_script(
          r#"(() => {
          document.addEventListener('click', (e) => {
            const target = e.target;
            const btn = target && target.closest ? target.closest('[data-testid="google-sign-in"], button, a') : null;
            if (!btn) return;
            const host = (location.hostname || '').toLowerCase();
            if (host !== 'app.hark.com' && !host.endsWith('.hark.com')) return;
            const testid = (btn.getAttribute && btn.getAttribute('data-testid')) || '';
            const onLogin = (location.pathname || '').startsWith('/login');
            const label = (btn.innerText || btn.textContent || '');
            if (testid === 'google-sign-in' || (onLogin && /google/i.test(label))) {
              e.preventDefault();
              e.stopImmediatePropagation();
              location.assign('https://accounts.google.com/__maam_hark_external_oauth?provider=google');
            } else if (testid === 'apple-sign-in' || (onLogin && /apple/i.test(label))) {
              e.preventDefault();
              e.stopImmediatePropagation();
              location.assign('https://accounts.google.com/__maam_hark_external_oauth?provider=apple');
            }
          }, true);
        })();"#,
        );
    }

    let timezone_js = timezone.map(platform::build_timezone_override_init_js);
    #[cfg(not(windows))]
    if let Some(ref tz_script) = timezone_js {
      builder = builder.initialization_script(tz_script);
    }
    let popup_timezone_js = timezone_js;

    let mut builder = builder
    .on_navigation(move |url| {
      if !alive_nav.load(Ordering::SeqCst) {
        return false;
      }
      if url.host_str() == Some(crate::builtin_browser::BUILTIN_BROWSER_CMD_HOST) {
        if let Some(msg) = crate::builtin_browser::extract_direct_browser_command(url) {
          let mgr_bb = Arc::clone(&mgr_for_nav);
          let app_bb = app_for_nav.clone();
          let pid_bb = key_for_nav.provider_id.as_str().to_string();
          let uuid_bb = key_for_nav.uuid.clone();
          tauri::async_runtime::spawn(async move {
            if let Err(err) = mgr_bb
              .run_builtin_browser_chat(&app_bb, pid_bb, uuid_bb, msg, Vec::new())
              .await
            {
              SessionManager::emit_to_shell(
                &app_bb,
                "builtin-browser-event",
                crate::builtin_browser::BuiltinBrowserEvent {
                  task_id: String::new(),
                  kind: "error".to_string(),
                  step: 0,
                  max_steps: 0,
                  thought: String::new(),
                  action_summary: String::new(),
                  page_url: String::new(),
                  page_title: String::new(),
                  text: err,
                },
              );
            }
          });
        }
        return false;
      }
      if key_for_nav.provider_id.is_cue() && matches!(url.scheme(), "cuedev" | "cue") {
        let mgr_cb = Arc::clone(&mgr_for_nav);
        let app_cb = app_for_nav.clone();
        let cb_url = url.to_string();
        tauri::async_runtime::spawn(async move {
          mgr_cb.handle_cue_desktop_callback(&app_cb, &cb_url).await;
        });
        return false;
      }
      let can_blank = allow_blank_nav.load(Ordering::SeqCst);
      match classify_top_level_url(&spec_for_nav, url, can_blank) {
        NavigationDecision::AllowBlank => true,
        NavigationDecision::AllowHttps => true,
        NavigationDecision::ExternalGoogleOAuth => {
          let mgr_ext = Arc::clone(&mgr_for_nav);
          let app_ext = app_for_nav.clone();
          let key_ext = key_for_nav.clone();
          let oauth_url = url.to_string();
          tauri::async_runtime::spawn(async move {
            mgr_ext
              .handle_external_google_oauth(&app_ext, key_ext, view_instance_id, oauth_url)
              .await;
          });
          false
        }
        NavigationDecision::Deny => {
          if crate::providers::is_silent_background_iframe_url(url) {
            return false;
          }
          if Self::is_probable_download_url(url) {
            let _ = open::that_detached(url.as_str());
          }
          false
        }
      }
    })
    .on_new_window(move |url, features| {
      if !alive_popup.load(Ordering::SeqCst)
        || active_vid_popup.load(Ordering::SeqCst) != view_instance_id
      {
        return tauri::webview::NewWindowResponse::Deny;
      }
      if crate::providers::is_silent_background_iframe_url(&url) {
        return tauri::webview::NewWindowResponse::Deny;
      }
      if key_for_popup.provider_id.is_cue() && matches!(url.scheme(), "cuedev" | "cue") {
        let mgr_cb = Arc::clone(&mgr_for_popup);
        let app_cb = app_for_popup.clone();
        let cb_url = url.to_string();
        tauri::async_runtime::spawn(async move {
          mgr_cb.handle_cue_desktop_callback(&app_cb, &cb_url).await;
        });
        return tauri::webview::NewWindowResponse::Deny;
      }
      if let Some(unwrapped) = Self::unwrap_link_shim_url(&url) {
        if matches!(
          classify_top_level_url(&spec_for_popup, &unwrapped, false),
          NavigationDecision::Deny
        ) && !Self::is_probable_download_url(&unwrapped)
        {
          let _ = open::that_detached(unwrapped.as_str());
          return tauri::webview::NewWindowResponse::Deny;
        }
      }
      let decision = classify_top_level_url(&spec_for_popup, &url, true);
      match decision {
        NavigationDecision::ExternalGoogleOAuth => {
          let mgr_ext = Arc::clone(&mgr_for_popup);
          let app_ext = app_for_popup.clone();
          let key_ext = key_for_popup.clone();
          let oauth_url = url.to_string();
          tauri::async_runtime::spawn(async move {
            mgr_ext
              .handle_external_google_oauth(&app_ext, key_ext, view_instance_id, oauth_url)
              .await;
          });
          return tauri::webview::NewWindowResponse::Deny;
        }
        NavigationDecision::Deny => {
          if matches!(url.scheme(), "https" | "http") {
            let _ = open::that_detached(url.as_str());
          }
          return tauri::webview::NewWindowResponse::Deny;
        }
        NavigationDecision::AllowBlank | NavigationDecision::AllowHttps => {}
      }

      let popup_idx = popup_counter.fetch_add(1, Ordering::SeqCst);
      let popup_label = format!("auth-popup-{view_instance_id}-{popup_idx}");
      let popup_label_for_close = popup_label.clone();
      let popup_label_for_slot = popup_label.clone();
      let popup_label_for_dl = popup_label.clone();
      let popup_downloaded = Arc::new(AtomicBool::new(false));
      let popup_downloaded_dl = Arc::clone(&popup_downloaded);

      let alive_popup_nav = Arc::clone(&alive_popup);
      let active_vid_popup_nav = Arc::clone(&active_vid_popup);
      let app_popup_nav = app_for_popup.clone();
      let mgr_popup_nav = Arc::clone(&mgr_for_popup);
      let spec_popup_nav = spec_for_popup.clone();
      let key_popup_nav = key_for_popup.clone();

      let popup_title = Self::format_popup_title(&url);

      let popup_mgr_dl = Arc::clone(&mgr_for_popup_dl);
      let popup_app_dl = app_for_popup_dl.clone();
      let popup_pending_dl = Arc::clone(&pending_for_popup_dl);
      let popup_tz_js = popup_timezone_js.clone();

      let popup_builder = tauri::WebviewWindowBuilder::new(
        &app_for_popup,
        &popup_label,
        tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
      )
      .disable_drag_drop_handler()
      .window_features(features)
      .initialization_script(LOGIN_CAPTURE_INIT_JS.replace(
        "__MAAM_AUTO_APPROVE_WATCHER__",
        WEBVIEW_AUTO_APPROVE_WATCHER_JS,
      ));
      let popup_builder = if let Some(ref tz_script) = popup_tz_js {
        popup_builder.initialization_script(tz_script)
      } else {
        popup_builder
      };
      let popup_builder = popup_builder
      .title(&popup_title)
      .on_download(move |_wv, event| {
        let is_requested = matches!(event, tauri::webview::DownloadEvent::Requested { .. });
        let is_finished = matches!(event, tauri::webview::DownloadEvent::Finished { .. });
        let ok = popup_mgr_dl.handle_desktop_download_event(&popup_app_dl, &popup_pending_dl, event);
        if is_requested {
          popup_downloaded_dl.store(true, Ordering::SeqCst);
          if let Some(pw) = popup_app_dl.get_webview_window(&popup_label_for_dl) {
            let _ = pw.hide();
          }
        } else if is_finished && popup_downloaded_dl.load(Ordering::SeqCst) {
          if let Some(pw) = popup_app_dl.get_webview_window(&popup_label_for_dl) {
            let _ = pw.close();
          }
        }
        ok
      })
      .on_navigation(move |nav_url| {
        if !alive_popup_nav.load(Ordering::SeqCst)
          || active_vid_popup_nav.load(Ordering::SeqCst) != view_instance_id
        {
          if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
            let _ = pw.close();
          }
          return false;
        }
        if key_popup_nav.provider_id.is_cue() && matches!(nav_url.scheme(), "cuedev" | "cue") {
          if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
            let _ = pw.close();
          }
          let mgr_cb = Arc::clone(&mgr_popup_nav);
          let app_cb = app_popup_nav.clone();
          let cb_url = nav_url.to_string();
          tauri::async_runtime::spawn(async move {
            mgr_cb.handle_cue_desktop_callback(&app_cb, &cb_url).await;
          });
          return false;
        }
        match classify_top_level_url(&spec_popup_nav, nav_url, true) {
          NavigationDecision::AllowBlank => true,
          NavigationDecision::AllowHttps => {
            if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
              let _ = pw.set_title(&Self::format_popup_title(nav_url));
            }
            true
          }
          NavigationDecision::ExternalGoogleOAuth => {
            if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
              let _ = pw.close();
            }
            let mgr_ext = Arc::clone(&mgr_popup_nav);
            let app_ext = app_popup_nav.clone();
            let key_ext = key_popup_nav.clone();
            let oauth_url = nav_url.to_string();
            tauri::async_runtime::spawn(async move {
              mgr_ext
                .handle_external_google_oauth(&app_ext, key_ext, view_instance_id, oauth_url)
                .await;
            });
            false
          }
          NavigationDecision::Deny => {
            let target = Self::unwrap_link_shim_url(nav_url).unwrap_or_else(|| nav_url.clone());
            if crate::providers::is_silent_background_iframe_url(&target) {
              return false;
            }
            if Self::is_probable_download_url(&target) {
              return true;
            }
            if matches!(target.scheme(), "https" | "http") {
              let _ = open::that_detached(target.as_str());
              if let Some(pw) = app_popup_nav.get_webview_window(&popup_label_for_close) {
                let _ = pw.close();
              }
            }
            false
          }
        }
      });

      match popup_builder.build() {
        Ok(popup_window) => {
          let mgr_slot = Arc::clone(&mgr_for_popup);
          let app_slot = app_for_popup.clone();
          let key_slot = key_for_popup.clone();
          tauri::async_runtime::spawn(async move {
            mgr_slot
              .register_desktop_popup(&app_slot, key_slot, view_instance_id, popup_label_for_slot)
              .await;
          });
          tauri::webview::NewWindowResponse::Create {
            window: popup_window,
          }
        }
        Err(_) => tauri::webview::NewWindowResponse::Deny,
      }
    })
    .on_download(move |_wv, event| {
      mgr_for_dl.handle_desktop_download_event(&app_for_dl, &pending_for_dl, event)
    })
    .on_page_load(move |_wv, payload| {
      if payload.url().as_str() == "about:blank" {
        return;
      }
      if crate::providers::is_silent_background_iframe_url(payload.url()) {
        if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
          if let Ok(home) = Url::parse(&spec_for_load.info.entry_url) {
            let _ = _wv.navigate(home);
          }
        }
        return;
      }
      if !alive_load.load(Ordering::SeqCst) {
        return;
      }
      match payload.event() {
        tauri::webview::PageLoadEvent::Started => {
          paint_ready_flag.store(false, Ordering::SeqCst);
          input_ready_flag.store(false, Ordering::SeqCst);
          if !handle_page_load {
            return;
          }
          let started_gen = load_gen_for_load.fetch_add(1, Ordering::SeqCst) + 1;
          let mgr_reset = Arc::clone(&mgr_for_load);
          let key_reset = key_for_load.clone();
          let started_url = payload.url().clone();
          let app_started = app_for_load.clone();
          tauri::async_runtime::spawn(async move {
            let mut locked = mgr_reset.inner.lock().await;
            let Some(entry) = locked.warm_pool.get_mut(&key_reset) else { return };
            if entry.view_instance_id != view_instance_id
              || entry.load_gen.load(Ordering::SeqCst) != started_gen
            {
              return;
            }
            entry.paint_ready = false;
            entry.input_ready = false;
            entry.identity_probe = Arc::default();
            if started_gen > 1 {
              entry.initial_proxy_load.redirected(std::time::Instant::now());
            }
            // Only a new, verified foreground view can be shown before all subresources
            // finish. Windows proxy views still require the native navigation result.
            if started_gen != 1 || !entry.profile_verified
              || entry.navigation_reached || entry.last_url.is_some()
              || !locked.active_slot.as_ref().is_some_and(|slot| {
                !slot.committed && slot.view_instance_id == view_instance_id && slot.account_key == key_reset
              })
            {
              return;
            }
            drop(locked);
            mgr_reset.wait_paint_and_finalize_desktop(
              &app_started, key_reset, view_instance_id, started_url, started_gen, true,
            ).await;
          });
        }
        tauri::webview::PageLoadEvent::Finished => {
          if !handle_page_load {
            return;
          }
          let expected_gen = load_gen_for_load.fetch_add(1, Ordering::SeqCst) + 1;
          let loaded_url = payload.url().clone();
          let mgr_commit = Arc::clone(&mgr_for_load);
          let app_commit = app_for_load.clone();
          let key_commit = key_for_load.clone();
          tauri::async_runtime::spawn(async move {
            mgr_commit
              .wait_paint_and_finalize_desktop(
                &app_commit,
                key_commit,
                view_instance_id,
                loaded_url,
                expected_gen,
                false,
              )
              .await;
          });
        }
      }
    });

    #[cfg(target_os = "macos")]
    {
      let _ = profile_dir;
      builder = builder
        .data_store_identifier(*parsed_uuid.as_bytes())
        .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
    }

    #[cfg(not(target_os = "macos"))]
    {
      let _ = parsed_uuid;
      builder = builder.data_directory(profile_dir.to_path_buf());
    }

    builder
  }

  #[cfg(desktop)]
  pub(super) fn initial_hidden_child_rect(
    main_win: &tauri::Window,
  ) -> (tauri::LogicalPosition<f64>, tauri::LogicalSize<f64>) {
    let (win_w, win_h) = match (main_win.inner_size(), main_win.scale_factor()) {
      (Ok(phys), Ok(scale)) if scale > 0.0 => {
        ((phys.width as f64) / scale, (phys.height as f64) / scale)
      }
      _ => (1280.0, 800.0),
    };
    let left_w = win_w.min(LEFT_PANE_WIDTH);
    let right_w = (win_w - left_w).max(600.0);
    let right_h = (win_h - DESKTOP_WEBVIEW_TOP_OFFSET).max(360.0);
    (
      tauri::LogicalPosition::new(win_w.max(2000.0) + 1000.0, DESKTOP_WEBVIEW_TOP_OFFSET),
      tauri::LogicalSize::new(right_w, right_h),
    )
  }

  #[cfg(desktop)]
  pub(super) fn discard_desktop_view_locked(
    &self,
    app: &AppHandle,
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
    notice: String,
  ) -> bool {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return false;
    }
    if let Some(entry) = locked.warm_pool.remove(key) {
      Self::close_warm_entry(app, entry);
    }
    if locked
      .store
      .accounts
      .iter()
      .any(|a| &a.provider_id == &key.provider_id && a.uuid == key.uuid && a.keep_ready)
    {
      locked.keep_ready_errors.insert(key.clone(), notice.clone());
      locked.keep_ready_waiting_reasons.remove(key);
    }
    if locked.active_slot.as_ref().is_some_and(|slot| slot.view_instance_id == view_instance_id) {
      locked.active_slot = None;
      self.active_view_id.store(0, Ordering::SeqCst);
      locked.notice = Some(notice);
      Self::apply_desktop_layout_locked(app, locked);
    }
    true
  }

  #[cfg(desktop)]
  pub(super) fn initial_account_child_position(
    left: i32, top: i32, width: u32, scale: f64, windows: bool,
  ) -> tauri::LogicalPosition<f64> {
    // WebView2 creates a visible child HWND before add_child returns. Keep it
    // outside the client area even if a modal opens during creation.
    let x = if windows { -f64::from(width) - 16.0 } else { f64::from(left) };
    tauri::LogicalPosition::new(x / scale, f64::from(top) / scale)
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(super) async fn attach_desktop_account_webview(
    self: &Arc<Self>,
    app: &AppHandle,
    key: &AccountKey,
    parsed_uuid: Uuid,
    profile_dir: &std::path::Path,
    webview_label: &str,
    view_instance_id: u64,
    alive_flag: &Arc<AtomicBool>,
    load_gen: &Arc<AtomicU64>,
  ) -> Result<(), String> {
    let main_win = app.get_window("main").ok_or_else(|| "主窗口不存在".to_string())?;
    let (init_pos, init_size, attached_stage_rect) = {
      let locked = self.inner.lock().await;
      if locked.warm_pool.get(key).is_some_and(|e| e.initial_proxy_load.card_background()) {
        // Avoid briefly covering the main window before the new native child can be hidden.
        let (p, s) = Self::initial_hidden_child_rect(&main_win);
        (p, s, None)
      } else if let Some((lx, ty, rw, wh, scale)) = Self::desktop_stage_rect_locked(&main_win, &locked) {
        if rw > 1 && wh > 1 {
          (
            Self::initial_account_child_position(lx, ty, rw, scale, cfg!(windows)),
            tauri::LogicalSize::new((rw as f64) / scale, (wh as f64) / scale),
            Some((lx, ty, rw, wh)),
          )
        } else {
          let (p, s) = Self::initial_hidden_child_rect(&main_win);
          (p, s, None)
        }
      } else {
        let (p, s) = Self::initial_hidden_child_rect(&main_win);
        (p, s, None)
      }
    };
    #[cfg(windows)]
    {
      let retry_until = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
      let mut retry_attempt: u32 = 0;
      loop {
        match self
          .attach_desktop_account_webview_once(
            app,
            &main_win,
            init_pos,
            init_size,
            attached_stage_rect,
            key,
            parsed_uuid,
            profile_dir,
            webview_label,
            view_instance_id,
            alive_flag,
            load_gen,
          )
          .await?
        {
          None => return Ok(()),
          Some(err) => {
            if !platform::windows_webview_options_in_use(&err) {
              return Err(format!("创建独立账号视图失败: {err}"));
            }
            if tokio::time::Instant::now() >= retry_until {
              return Err("该账号的旧 WebView2 会话尚未退出，请稍后重新打开账号".to_string());
            }
            let backoff_ms = match retry_attempt {
              0 => 50,
              1 => 80,
              _ => 120,
            };
            retry_attempt = retry_attempt.saturating_add(1);
            tokio::time::sleep(std::time::Duration::from_millis(backoff_ms)).await;
          }
        }
      }
    }
    #[cfg(not(windows))]
    {
      match self
        .attach_desktop_account_webview_once(
          app,
          &main_win,
          init_pos,
          init_size,
          attached_stage_rect,
          key,
          parsed_uuid,
          profile_dir,
          webview_label,
          view_instance_id,
          alive_flag,
          load_gen,
        )
        .await?
      {
        None => Ok(()),
        Some(err) => Err(format!("创建独立账号视图失败: {err}")),
      }
    }
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  async fn attach_desktop_account_webview_once(
    self: &Arc<Self>,
    app: &AppHandle,
    main_win: &tauri::Window,
    init_pos: tauri::LogicalPosition<f64>,
    init_size: tauri::LogicalSize<f64>,
    attached_stage_rect: Option<(i32, i32, u32, u32)>,
    key: &AccountKey,
    parsed_uuid: Uuid,
    profile_dir: &std::path::Path,
    webview_label: &str,
    view_instance_id: u64,
    alive_flag: &Arc<AtomicBool>,
    load_gen: &Arc<AtomicU64>,
  ) -> Result<Option<tauri::Error>, String> {
    let (proxy_url, timezone, provider_spec, paint_flag, input_flag) = {
      let locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, key, view_instance_id) {
        return Ok(None);
      }
      let spec = resolve_provider(&key.provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      let account = locked
        .store
        .accounts
        .iter()
        .find(|account| account.provider_id == key.provider_id && account.uuid == key.uuid)
        .ok_or_else(|| "账号不存在，已阻止加载".to_string())?;
      let (pf, inf) = locked
        .warm_pool
        .get(key)
        .map(|e| (Arc::clone(&e.paint_ready_flag), Arc::clone(&e.input_ready_flag)))
        .unwrap_or_else(|| (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false))));
      (
        Self::resolve_account_effective_proxy(&locked.store, account)?,
        account.timezone.clone(),
        spec,
        pf,
        inf,
      )
    };
    let builder = self.build_desktop_account_webview(
      app,
      key.clone(),
      provider_spec,
      parsed_uuid,
      profile_dir,
      proxy_url.as_ref(),
      timezone.as_deref(),
      webview_label,
      view_instance_id,
      Arc::new(AtomicBool::new(true)),
      Arc::clone(alive_flag),
      Arc::clone(load_gen),
      paint_flag,
      input_flag,
    );
    #[cfg(windows)]
    let builder =
      platform::with_windows_account_proxy(builder, proxy_url.as_ref(), &app.config().identifier)?;
    let result = main_win.add_child(builder, init_pos, init_size);

    match result {
      Ok(webview) => {
        let _ = webview.set_zoom(self.ui_zoom_factor());
        if cfg!(windows) {
          let locked = self.inner.lock().await;
          let _ = webview.hide();
          if let Some(entry) = locked.warm_pool.get(key).filter(|e| e.view_instance_id == view_instance_id) {
            entry.is_hidden.store(true, Ordering::Release);
            if !locked.modal_active && locked.active_slot.as_ref().is_some_and(|slot| {
              slot.view_instance_id == view_instance_id && slot.account_key == *key
            }) {
              // A layout computed before add_child could not place this view.
              // Recheck the current slot and bounds, including split view.
              *locked.last_applied_layout.lock().unwrap_or_else(|e| e.into_inner()) = None;
              Self::apply_desktop_layout_with_probe_locked(app, &locked, false);
            }
          }
          drop(locked);
          self.navigate_desktop_account(app, &webview, key, view_instance_id, load_gen).await?;
          return Ok(None);
        }
        let (top_label_to_raise, hide_new_for_modal) = {
          let locked = self.inner.lock().await;
          if let Some(rect) = attached_stage_rect {
            if let Some(entry) = locked.warm_pool.get(key) {
              if entry.view_instance_id == view_instance_id {
                *entry.last_bounds.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
              }
            }
          }
          let active_label = if locked.modal_active {
            None
          } else {
            locked.active_slot.as_ref().and_then(|slot| {
              if slot.committed {
                locked
                  .warm_pool
                  .get(&slot.account_key)
                  .map(|e| e.webview_label.clone())
              } else {
                None
              }
            })
          };
          let hide_bg = locked.modal_active || attached_stage_rect.is_none();
          if hide_bg {
            if let Some(entry) = locked.warm_pool.get(key) {
              if entry.view_instance_id == view_instance_id {
                entry.is_hidden.store(true, Ordering::Release);
              }
            }
          }
          (active_label, hide_bg)
        };
        if hide_new_for_modal {
          let _ = webview.hide();
        } else {
          let _ = webview.show();
          if let Some(top_label) = top_label_to_raise {
            if top_label != webview_label {
              if let Some(top_wv) = app.get_webview(&top_label) {
                platform::raise_desktop_webview_to_front(&top_wv);
              }
            } else {
              if let Some(mgr_wv) = app.get_webview("manager") {
                platform::lower_desktop_webview_to_bottom(&mgr_wv);
              }
              platform::ensure_desktop_webview_interactive(&webview);
            }
          } else if let Some(mgr_wv) = app.get_webview("manager") {
            platform::raise_desktop_webview_to_front(&mgr_wv);
          }
        }
        self
          .navigate_desktop_account(app, &webview, key, view_instance_id, load_gen)
          .await?;
        Ok(None)
      }
      Err(err) => Ok(Some(err)),
    }
  }

  #[cfg(desktop)]
  pub(super) async fn navigate_desktop_account(
    self: &Arc<Self>,
    app: &AppHandle,
    webview: &tauri::Webview,
    key: &AccountKey,
    view_instance_id: u64,
    load_gen: &Arc<AtomicU64>,
  ) -> Result<(), String> {
    let _ = load_gen;
    let (proxy_url, timezone, uuid, profile_dir, entry_url_str) = {
      let mut locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, key, view_instance_id) {
        drop(locked);
        let _ = webview.close();
        return Ok(());
      }
      let spec = resolve_provider(&key.provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      let pending_url = if locked.warm_pool.get(key).is_some_and(|e| e.initial_proxy_load.card_background()) {
        None
      } else {
        locked.pending_open_urls.remove(key)
      };
      let account = locked
        .store
        .accounts
        .iter()
        .find(|account| account.provider_id == key.provider_id && account.uuid == key.uuid)
        .ok_or_else(|| "账号不存在，已阻止加载".to_string())?;
      let proxy_url = Self::resolve_account_effective_proxy(&locked.store, account)?;
      let timezone = account.timezone.clone();
      let uuid = Uuid::parse_str(&key.uuid).map_err(|err| format!("非法 UUID: {err}"))?;
      let profile_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
      (proxy_url, timezone, uuid, profile_dir, pending_url.unwrap_or(spec.info.entry_url))
    };
    let uses_proxy = proxy_url.is_some();

    Self::invalidate_account_cookie_cache(key);

    #[cfg(windows)]
    {
      let _ = uuid;
      platform::verify_and_configure_windows_webview(webview, &profile_dir, timezone.as_deref())
        .await?;
    }
    #[cfg(target_os = "macos")]
    {
      let _ = (&profile_dir, &timezone);
      let on_failed: Option<Box<dyn Fn() + Send + 'static>> = if uses_proxy {
        let mgr = Arc::clone(self);
        let app = app.clone();
        let key = key.clone();
        let generation = Arc::clone(load_gen);
        Some(Box::new(move || {
          let expected_gen = generation.load(Ordering::SeqCst);
          let mgr = Arc::clone(&mgr);
          let app = app.clone();
          let key = key.clone();
          tauri::async_runtime::spawn(async move {
            mgr
              .fail_initial_proxy_load(
                &app,
                key,
                view_instance_id,
                expected_gen,
                "页面加载失败，请检查该账号的代理地址和连接",
              )
              .await;
          });
        }))
      } else {
        None
      };
      platform::verify_and_configure_macos_webview(webview, uuid, proxy_url, on_failed).await?;
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
      let _ = timezone;
      platform::verify_desktop_profile_binding(webview, uuid, &profile_dir).await?;
    }
    #[cfg(windows)]
    if uses_proxy {
      let mgr = Arc::clone(self);
      let app = app.clone();
      let key = key.clone();
      let load_gen_win = Arc::clone(load_gen);
      let entry_url_win = entry_url_str.clone();
      let wv_win = webview.clone();
      let mgr_start = Arc::clone(self);
      let key_start = key.clone();
      platform::on_windows_navigation_completed(
        webview,
        Arc::clone(load_gen),
        move |started_gen| {
          let mgr_s = Arc::clone(&mgr_start);
          let key_s = key_start.clone();
          tauri::async_runtime::spawn(async move {
            let mut locked = mgr_s.inner.lock().await;
            let Some(entry) = locked.warm_pool.get_mut(&key_s) else { return };
            if entry.view_instance_id != view_instance_id
              || entry.load_gen.load(Ordering::SeqCst) != started_gen
            {
              return;
            }
            entry.paint_ready_flag.store(false, Ordering::SeqCst);
            entry.input_ready_flag.store(false, Ordering::SeqCst);
            entry.paint_ready = false;
            entry.input_ready = false;
            entry.identity_probe = Arc::default();
            if started_gen > 1 {
              entry.initial_proxy_load.redirected(std::time::Instant::now());
            }
          });
        },
        move |expected_gen, result| {
        let mgr = Arc::clone(&mgr);
        let app = app.clone();
        let key = key.clone();
        let load_gen_cb = Arc::clone(&load_gen_win);
        let entry_url_nav = entry_url_win.clone();
        let wv_nav = wv_win.clone();
        tauri::async_runtime::spawn(async move {
          if load_gen_cb.load(Ordering::SeqCst) != expected_gen {
            return;
          }
          match result {
            Ok(url) => {
              if crate::providers::is_silent_background_iframe_url(&url) {
                if let Ok(home) = url::Url::parse(&entry_url_nav) {
                  let _ = wv_nav.navigate(home);
                }
                return;
              }
              {
                let mut locked = mgr.inner.lock().await;
                let Some(entry) = locked.warm_pool.get_mut(&key) else { return };
                if entry.view_instance_id != view_instance_id
                  || entry.load_gen.load(Ordering::SeqCst) != expected_gen
                {
                  return;
                }
                entry.paint_ready_flag.store(false, Ordering::SeqCst);
                entry.input_ready_flag.store(false, Ordering::SeqCst);
                entry.paint_ready = false;
                entry.input_ready = false;
                entry.identity_probe = Arc::default();
              }
              mgr
                .wait_paint_and_finalize_desktop(
                  &app,
                  key,
                  view_instance_id,
                  url,
                  expected_gen,
                  false,
                )
                .await;
            }
            Err(reason) => {
              mgr.fail_initial_proxy_load(
                &app,
                key,
                view_instance_id,
                expected_gen,
                reason,
              )
              .await;
            }
          }
        });
      })
      .await?;
    }

    let entry_url = entry_url_str
      .parse()
      .map_err(|err| format!("服务入口地址错误: {err}"))?;
    {
      let mut locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, key, view_instance_id) {
        drop(locked);
        let _ = webview.close();
        return Ok(());
      }
      if let Some(entry) = locked.warm_pool.get_mut(key) {
        if entry.view_instance_id == view_instance_id {
          entry.profile_verified = true;
          if uses_proxy {
            entry.initial_proxy_load.arm(std::time::Instant::now());
          }
        }
      }
    }
    webview.navigate(entry_url).map_err(|err| format!("导航到服务入口失败: {err}"))?;

    if uses_proxy {
      let mgr = Arc::clone(self);
      let app = app.clone();
      let key = key.clone();
      tauri::async_runtime::spawn(async move {
        mgr.watch_initial_proxy_load(&app, key, view_instance_id).await;
      });
    }
    Ok(())
  }

  #[cfg(desktop)]
  async fn watch_initial_proxy_load(
    self: &Arc<Self>, app: &AppHandle, key: AccountKey, view_instance_id: u64,
  ) {
    loop {
      let (deadline, label, generation) = {
        let locked = self.inner.lock().await;
        let Some(entry) = locked.warm_pool.get(&key) else { return };
        if entry.view_instance_id != view_instance_id || entry.paint_ready || entry.navigation_reached {
          return;
        }
        let Some(deadline) = entry.initial_proxy_load.deadline else { return };
        (deadline, entry.webview_label.clone(), entry.load_gen.load(Ordering::SeqCst))
      };
      if let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) {
        tokio::time::sleep(remaining).await;
        continue;
      }

      // No state lock across WebView IPC. A switch or a new navigation can win this race.
      let mut rendering = false;
      if let Some(wv) = app.get_webview(&label) {
        if let (Some(spec), Ok(url)) = (resolve_provider(&key.provider_id), wv.url()) {
          if classify_top_level_url(&spec, &url, false) == NavigationDecision::AllowHttps {
            let mut state = Self::eval_readiness_state(&wv).await;
            if !state.paint_ready {
              // The first positive DOM sample starts the two-frame / 400 ms paint check.
              tokio::time::sleep(std::time::Duration::from_millis(420)).await;
              {
                let locked = self.inner.lock().await;
                let Some(entry) = locked.warm_pool.get(&key) else { return };
                if entry.view_instance_id != view_instance_id || entry.paint_ready || entry.navigation_reached {
                  return;
                }
                if generation != entry.load_gen.load(Ordering::SeqCst)
                  || entry.initial_proxy_load.deadline != Some(deadline)
                {
                  continue;
                }
              }
              if wv.url().ok().as_ref() == Some(&url) {
                state = Self::eval_readiness_state(&wv).await;
              }
            }
            rendering = state.paint_ready && wv.url().ok().as_ref() == Some(&url);
            // WebView2 still needs its native proxy/certificate navigation result.
            #[cfg(not(windows))]
            if rendering && state.input_ready {
              self.wait_paint_and_finalize_desktop(
                app, key.clone(), view_instance_id, url, generation, true,
              ).await;
            }
          }
        }
      }
      let mut locked = self.inner.lock().await;
      let Some(entry) = locked.warm_pool.get_mut(&key) else { return };
      if entry.view_instance_id != view_instance_id || entry.paint_ready || entry.navigation_reached {
        return;
      }
      if generation != entry.load_gen.load(Ordering::SeqCst)
        || !entry.initial_proxy_load.expired(std::time::Instant::now(), rendering)
      {
        continue;
      }
      if self.discard_desktop_view_locked(
        app, &mut locked, &key, view_instance_id, "页面加载超时，请在账号详情中检测当前线路".into(),
      ) {
        locked.prewarm_failed.insert(key);
        self.emit_snapshot(app, &Self::snapshot_from_locked(&locked));
      }
      return;
    }
  }

  #[cfg(desktop)]
  pub(super) async fn fail_initial_proxy_load(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    expected_gen: u64,
    notice: &str,
  ) {
    let mut locked = self.inner.lock().await;
    if locked
      .warm_pool
      .get(&key)
      .is_some_and(|entry| entry.paint_ready || entry.navigation_reached
        || entry.load_gen.load(Ordering::SeqCst) != expected_gen)
    {
      return;
    }
    if self.discard_desktop_view_locked(app, &mut locked, &key, view_instance_id, notice.to_owned()) {
      locked.prewarm_failed.insert(key);
      self.emit_snapshot(app, &Self::snapshot_from_locked(&locked));
    }
  }

  #[cfg(desktop)]
  pub(super) async fn open_desktop_session(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
    app_data_dir: PathBuf,
    expected_seq: u64,
    view_instance_id: u64,
    is_cold_start: bool,
  ) -> Result<ManagerSnapshot, String> {
    let parsed_uuid = Uuid::parse_str(&account.uuid).map_err(|e| format!("非法 UUID: {e}"))?;
    let profile_dir = app_data_dir.join("profiles").join(&account.uuid);

    #[cfg(windows)]
    if is_cold_start && !profile_dir.exists() {
      let mut locked = self.inner.lock().await;
      locked.notice = Some("上次已提交账号的 Windows WebView2 资料目录缺失，已停留在管理页".to_string());
      return Ok(Self::snapshot_from_locked(&locked));
    }
    #[cfg(not(windows))]
    let _ = is_cold_start;

    #[cfg(windows)]
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("创建资料目录失败: {e}"))?;

    let webview_label = format!("account-{view_instance_id}");
    let alive_flag = Arc::new(AtomicBool::new(true));
    let load_gen = Arc::new(AtomicU64::new(0));
    let key = AccountKey {
      provider_id: account.provider_id,
      uuid: account.uuid.clone(),
    };

    let loading_snap = {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != expected_seq {
        return Ok(Self::snapshot_from_locked(&locked));
      }
      if let Some(entry) = locked.warm_pool.remove(&key) {
        Self::close_warm_entry(app, entry);
      }
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id,
        switch_seq: expected_seq,
        committed: false,
      });
      self.active_view_id.store(view_instance_id, Ordering::SeqCst);
      crate::applog!("[webview] create {webview_label} via open ({}:{})", key.provider_id.as_str(), key.uuid.get(..8).unwrap_or(&key.uuid));
      locked.warm_pool.insert(
        key.clone(),
        WarmDesktopEntry {
          account_key: key.clone(),
          timezone_at_load: account.timezone.clone(),
          view_instance_id,
          webview_label: webview_label.clone(),
          popup_label: None,
          paint_ready: false,
          input_ready: false,
          paint_ready_flag: Arc::new(AtomicBool::new(false)),
          input_ready_flag: Arc::new(AtomicBool::new(false)),
          staged_painted: false,
          navigation_reached: false,
          initial_proxy_load: InitialProxyLoad { foreground: true, ..Default::default() },
          load_gen: Arc::clone(&load_gen),
          last_url: None,
          captured_identity_hint: None,
          watcher_running: false,
          probe_notify: Arc::new(tokio::sync::Notify::new()),
          identity_probe: Arc::default(),
          last_used_ms: now_ms(),
          warmed_at_ms: now_ms(),
          reply_pending_until_ms: 0,
          alive_flag: Arc::clone(&alive_flag),
          suspended: AtomicBool::new(false),
          last_bounds: std::sync::Mutex::new(None),
          input_frozen: AtomicBool::new(false),
          profile_verified: false,
          is_hidden: AtomicBool::new(false),
          direct_control_active: AtomicBool::new(false),
          auto_control_active: AtomicBool::new(false),
          memory_low: AtomicBool::new(false),
        },
      );
      let max_warm = Self::runtime_warm_pool_cap(&locked.store.settings);
      Self::evict_warm_pool_if_needed(app, &mut locked, Some(&key), max_warm);
      Self::apply_desktop_layout_locked(app, &locked);
      Self::snapshot_from_locked(&locked)
    };
    let mgr_open = Arc::clone(self);
    let app_open = app.clone();
    let key_open = key.clone();
    let profile_dir_open = profile_dir.clone();
    let webview_label_open = webview_label.clone();
    let alive_flag_open = Arc::clone(&alive_flag);
    let load_gen_open = Arc::clone(&load_gen);
    tauri::async_runtime::spawn(async move {
      let result = mgr_open
        .attach_desktop_account_webview(
          &app_open,
          &key_open,
          parsed_uuid,
          &profile_dir_open,
          &webview_label_open,
          view_instance_id,
          &alive_flag_open,
          &load_gen_open,
        )
        .await;
      if let Err(err) = result {
        let snap_opt = {
          let mut locked = mgr_open.inner.lock().await;
          if mgr_open.discard_desktop_view_locked(
            &app_open,
            &mut locked,
            &key_open,
            view_instance_id,
            err,
          ) {
            Some(Self::snapshot_from_locked(&locked))
          } else {
            None
          }
        };
        if let Some(snap) = snap_opt {
          mgr_open.emit_snapshot(&app_open, &snap);
        }
        return;
      }

      let locked = mgr_open.inner.lock().await;
      if locked
        .active_slot
        .as_ref()
        .is_some_and(|slot| {
          slot.account_key == key_open
            && slot.view_instance_id == view_instance_id
            && !slot.committed
        })
      {
        Self::apply_desktop_layout_locked(&app_open, &locked);
      }
    });

    // Creating the actual page must not wait for a large first state event to serialize.
    self.emit_snapshot(app, &loading_snap);
    Ok(loading_snap)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn parse_readiness_state_raw(raw: &str) -> WebviewReadiness {
    let trimmed = raw.trim();
    if trimmed == "true" {
      return WebviewReadiness {
        paint_ready: true,
        input_ready: true,
      };
    }
    let val = serde_json::from_str::<String>(trimmed)
      .ok()
      .and_then(|inner| serde_json::from_str::<serde_json::Value>(&inner).ok())
      .or_else(|| serde_json::from_str::<serde_json::Value>(trimmed).ok());
    if let Some(v) = val {
      let input_ready = v.get("inputReady").and_then(|b| b.as_bool()).unwrap_or(false);
      let paint_ready = v.get("paintReady").and_then(|b| b.as_bool()).unwrap_or(input_ready) || input_ready;
      return WebviewReadiness {
        paint_ready,
        input_ready,
      };
    }
    WebviewReadiness::default()
  }

  #[cfg(desktop)]
  pub(super) async fn eval_readiness_state(webview: &tauri::Webview) -> WebviewReadiness {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx_cell = Arc::new(std::sync::Mutex::new(Some(tx)));
    let tx_inner = Arc::clone(&tx_cell);
    if webview
      .eval_with_callback(DOM_PAINT_READY_JS, move |raw| {
        if let Some(sender) = tx_inner.lock().unwrap_or_else(|e| e.into_inner()).take() {
          let _ = sender.send(raw);
        }
      })
      .is_err()
    {
      return WebviewReadiness::default();
    }

    match tokio::time::timeout(std::time::Duration::from_millis(600), rx).await {
      Ok(Ok(raw)) => Self::parse_readiness_state_raw(&raw),
      _ => WebviewReadiness::default(),
    }
  }

  #[cfg(desktop)]
  fn spawn_continue_desktop_readiness_probe(
    self: &Arc<Self>,
    app: AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    expected_load_gen: u64,
    wv_label: String,
    alive_flag: Arc<AtomicBool>,
    load_gen: Arc<AtomicU64>,
  ) {
    let mgr = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        if !alive_flag.load(Ordering::SeqCst)
          || load_gen.load(Ordering::SeqCst) != expected_load_gen
        {
          return;
        }
        let Some(wv) = app.get_webview(&wv_label) else {
          return;
        };
        #[cfg(target_os = "macos")]
        if platform::is_macos_webview_loading(&wv).await {
          continue;
        }
        let state = Self::eval_readiness_state(&wv).await;
        if state.input_ready {
          let current_seq_snap = mgr.current_seq.load(Ordering::SeqCst);
          let (snap_opt, wake_params) = {
            let mut locked = mgr.inner.lock().await;
            let Some(entry) = locked.warm_pool.get_mut(&key) else {
              return;
            };
            if entry.view_instance_id != view_instance_id
              || entry.load_gen.load(Ordering::SeqCst) != expected_load_gen
            {
              return;
            }
            entry.paint_ready = true;
            entry.input_ready = true;
            entry.paint_ready_flag.store(true, Ordering::SeqCst);
            entry.input_ready_flag.store(true, Ordering::SeqCst);
            let entry_label = entry.webview_label.clone();
            let is_fg = !locked.modal_active
              && locked.active_group_id.is_none()
              && locked.active_slot.as_ref().is_some_and(|s| {
                s.account_key == key
                  && s.view_instance_id == view_instance_id
                  && s.switch_seq == current_seq_snap
                  && s.committed
              });
            locked.keep_ready_waiting_reasons.remove(&key);
            locked.keep_ready_errors.remove(&key);
            locked.prewarm_failed.remove(&key);
            let wake = is_fg.then_some((current_seq_snap, entry_label));
            (Some(Self::snapshot_from_locked(&locked)), wake)
          };
          if let Some((seq_wake, label_wake)) = wake_params {
            mgr.wake_foreground_desktop_webview(&app, seq_wake, key.clone(), &label_wake, false);
          }
          if let Some(snap) = snap_opt {
            mgr.emit_snapshot(&app, &snap);
          }
          return;
        } else if state.paint_ready {
          let mut locked = mgr.inner.lock().await;
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id
              && entry.load_gen.load(Ordering::SeqCst) == expected_load_gen
            {
              entry.paint_ready = true;
              entry.paint_ready_flag.store(true, Ordering::SeqCst);
            }
          }
        }
      }
    });
  }

  #[cfg(desktop)]
  pub(super) async fn wait_paint_and_finalize_desktop(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    loaded_url: Url,
    expected_load_gen: u64,
    before_load_finished: bool,
  ) {
    let wait_params = {
      let mut locked = self.inner.lock().await;
      let Some(spec) = resolve_provider(&key.provider_id) else {
        return;
      };
      if classify_top_level_url(&spec, &loaded_url, false) != NavigationDecision::AllowHttps {
        return;
      }
      locked.warm_pool.get_mut(&key).and_then(|e| {
        if e.view_instance_id == view_instance_id
          && e.load_gen.load(Ordering::SeqCst) == expected_load_gen
        {
          if !before_load_finished {
            e.navigation_reached = true;
            e.initial_proxy_load.deadline = None;
          }
          Some((
            e.webview_label.clone(),
            e.paint_ready && e.input_ready,
            Arc::clone(&e.alive_flag),
            Arc::clone(&e.load_gen),
          ))
        } else {
          None
        }
      })
    };

    let Some((wv_label, already_ready, alive_flag, load_gen)) = wait_params else {
      return;
    };

    if let Some(wv) = app.get_webview(&wv_label) {
      let _ = wv.set_zoom(self.ui_zoom_factor());
    }

    let mut readiness = if already_ready && !before_load_finished {
      WebviewReadiness {
        paint_ready: true,
        input_ready: true,
      }
    } else {
      WebviewReadiness::default()
    };
    let mut fg_timed_out = false;

    if !already_ready || before_load_finished {
      let mut fg_wait_started: Option<std::time::Instant> = None;
      let mut bg_paint_ready_since: Option<std::time::Instant> = None;
      for tick in 0..100 {
        if !alive_flag.load(Ordering::SeqCst)
          || load_gen.load(Ordering::SeqCst) != expected_load_gen
        {
          return;
        }
        let is_fg_now = {
          let cur_seq = self.current_seq.load(Ordering::SeqCst);
          let locked = self.inner.lock().await;
          locked.active_slot.as_ref().is_some_and(|s| {
            s.account_key == key
              && s.view_instance_id == view_instance_id
              && s.switch_seq == cur_seq
              && !s.committed
          })
        };
        if before_load_finished && !is_fg_now {
          return;
        }
        if is_fg_now {
          let started = fg_wait_started.get_or_insert_with(std::time::Instant::now);
          let fg_cap_ms: u64 = 2200;
          if started.elapsed() >= std::time::Duration::from_millis(fg_cap_ms) {
            if before_load_finished {
              return;
            }
            fg_timed_out = true;
            break;
          }
        } else {
          fg_wait_started = None;
        }
        let Some(wv) = app.get_webview(&wv_label) else {
          return;
        };
        let sleep_ms = if before_load_finished {
          60
        } else if is_fg_now {
          if tick < 20 { 30 } else { 60 }
        } else if tick < 20 {
          80
        } else {
          150
        };
        #[cfg(target_os = "macos")]
        if !before_load_finished && platform::is_macos_webview_loading(&wv).await {
          tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
          continue;
        }
        let probed = Self::eval_readiness_state(&wv).await;
        if before_load_finished && !probed.input_ready {
          tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
          continue;
        }
        if probed.paint_ready {
          readiness.paint_ready = true;
          if bg_paint_ready_since.is_none() {
            bg_paint_ready_since = Some(std::time::Instant::now());
          }
        }
        if probed.input_ready {
          readiness = WebviewReadiness {
            paint_ready: true,
            input_ready: true,
          };
          tokio::time::sleep(std::time::Duration::from_millis(16)).await;
          if !alive_flag.load(Ordering::SeqCst)
            || load_gen.load(Ordering::SeqCst) != expected_load_gen
          {
            return;
          }
          break;
        }
        if is_fg_now && readiness.paint_ready {
          // Valid non-empty content is already painted; commit & show immediately after identity
          // checks while spawn_continue_desktop_readiness_probe tracks composer input readiness.
          tokio::time::sleep(std::time::Duration::from_millis(16)).await;
          if !alive_flag.load(Ordering::SeqCst)
            || load_gen.load(Ordering::SeqCst) != expected_load_gen
          {
            return;
          }
          break;
        }
        if !is_fg_now
          && readiness.paint_ready
          && bg_paint_ready_since
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(400))
        {
          break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
      }
      if let Some(wv) = app.get_webview(&wv_label) {
        let _ = wv.set_zoom(self.ui_zoom_factor());
      }
    }

    if before_load_finished {
      let Some(wv) = app.get_webview(&wv_label) else { return };
      if !readiness.ready_before_finish(&loaded_url, wv.url().ok().as_ref()) {
        return;
      }
    }
    let check_params = {
      let locked = self.inner.lock().await;
      locked.warm_pool.get(&key).and_then(|e| {
        if e.view_instance_id == view_instance_id {
          Some((
            e.webview_label.clone(),
            locked.app_data_dir.join("profiles").join(&key.uuid),
            e.profile_verified,
          ))
        } else {
          None
        }
      })
    };

    let Some((wv_label, expected_dir, already_verified)) = check_params else {
      return;
    };
    if !already_verified {
      let Ok(parsed_uuid) = Uuid::parse_str(&key.uuid) else {
        return;
      };
      let Some(wv) = app.get_webview(&wv_label) else {
        return;
      };

      if let Err(err) =
        platform::verify_desktop_profile_binding(&wv, parsed_uuid, &expected_dir).await
      {
        let snap = {
          let mut locked = self.inner.lock().await;
          if !self.discard_desktop_view_locked(app, &mut locked, &key, view_instance_id, err) {
            return;
          }
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
        return;
      }
      let mut locked = self.inner.lock().await;
      if let Some(entry) = locked.warm_pool.get_mut(&key) {
        if entry.view_instance_id == view_instance_id {
          entry.profile_verified = true;
        }
      }
    }

    let current_seq_snap = self.current_seq.load(Ordering::SeqCst);
    let card_background;
    let (snap_opt, start_watcher, probe_notify_opt, wake_params, need_bg_probe) = {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() || locked.store.profile_cleanup_pending(&key) {
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
        return;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .cloned()
      else {
        if let Some(entry) = locked.warm_pool.remove(&key) {
          Self::close_warm_entry(app, entry);
        }
        return;
      };

      let is_foreground_waiting = locked
        .active_slot
        .as_ref()
        .map(|s| {
          s.account_key == key
            && s.view_instance_id == view_instance_id
            && s.switch_seq == current_seq_snap
            && !s.committed
        })
        .unwrap_or(false);

      if before_load_finished && !is_foreground_waiting {
        return;
      }
      let mut need_watcher = false;
      let wv_label;
      let probe_notify;
      let paint_ok = if is_foreground_waiting {
        readiness.paint_ready || readiness.input_ready || fg_timed_out
      } else {
        readiness.paint_ready || readiness.input_ready
      };
      let input_ok = readiness.input_ready;
      if let Some(entry) = locked.warm_pool.get_mut(&key) {
        if entry.view_instance_id != view_instance_id
          || entry.load_gen.load(Ordering::SeqCst) != expected_load_gen
        {
          return;
        }
        wv_label = entry.webview_label.clone();
        card_background = entry.initial_proxy_load.card_background() && !is_foreground_waiting
          && entry.last_used_ms == 0;
        entry.paint_ready = paint_ok;
        entry.input_ready = input_ok;
        entry.paint_ready_flag.store(paint_ok, Ordering::SeqCst);
        entry.input_ready_flag.store(input_ok, Ordering::SeqCst);
        if is_foreground_waiting {
          entry.staged_painted = true;
        }
        entry.last_url = Some(loaded_url);
        if !entry.watcher_running {
          entry.watcher_running = true;
          need_watcher = true;
        }
        probe_notify = Arc::clone(&entry.probe_notify);
      } else {
        return;
      }

      if is_foreground_waiting {
        locked.store.last_committed = Some(key.clone());
        locked.warm_history.record(&key);
        self.schedule_debounced_store_save();
        if let Some(slot) = &mut locked.active_slot {
          slot.committed = true;
        }
        if let Some(entry) = locked.warm_pool.get_mut(&key) {
          entry.last_used_ms = now_ms();
        }
        locked
          .last_active_per_provider
          .insert(key.provider_id.clone(), key.clone());
        let short_name = resolve_provider(&key.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| key.provider_id.as_str().to_string());
        let title = format!("{short_name} · {}", Self::account_display_name(&acc));
        if let Some(main_win) = app.get_window("main") {
          let _ = main_win.set_title(&title);
        }
        Self::apply_desktop_layout_locked(app, &locked);
        let wake = (!locked.modal_active && !wv_label.is_empty())
          .then_some((current_seq_snap, wv_label.clone()));
        (
          Some(Self::snapshot_from_locked(&locked)),
          need_watcher,
          Some(probe_notify),
          wake,
          !input_ok,
        )
      } else {
        let should_rearm_bb = locked.builtin_browser_visible
          && locked.builtin_browser_direct_control
          && !Self::muse_sharing(&locked)
          && !locked.modal_active
          && locked
            .active_slot
            .as_ref()
            .is_some_and(|s| s.committed && s.account_key == key);
        if should_rearm_bb && !key.provider_id.is_muse() {
          if let Some(active_wv) = app.get_webview(&wv_label) {
            if let Some(entry) = locked.warm_pool.get(&key) {
              entry.direct_control_active.store(true, Ordering::Release);
              entry.auto_control_active.store(locked.builtin_browser_auto_control, Ordering::Release);
            }
            Self::sync_webview_browser_direct_control(&active_wv, true, locked.builtin_browser_auto_control);
          }
        }
        (
          Some(Self::snapshot_from_locked(&locked)),
          need_watcher,
          Some(probe_notify),
          None,
          !input_ok,
        )
      }
    };

    if need_bg_probe {
      self.spawn_continue_desktop_readiness_probe(
        app.clone(),
        key.clone(),
        view_instance_id,
        expected_load_gen,
        wv_label,
        Arc::clone(&alive_flag),
        Arc::clone(&load_gen),
      );
    }

    if let Some((wake_seq, label)) = wake_params {
      self.wake_foreground_desktop_webview(app, wake_seq, key.clone(), &label, true);
    }

    if let Some(probe_notify) = probe_notify_opt {
      if start_watcher {
        self.spawn_desktop_identity_watcher(app.clone(), key, view_instance_id, probe_notify);
      } else {
        probe_notify.notify_one();
      }
    }

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }

    if card_background { return; }
    let mgr_next = Arc::clone(self);
    let app_next = app.clone();
    tauri::async_runtime::spawn(async move {
      let next_prewarm_delay_ms = if cfg!(windows) { 350 } else { 150 };
      tokio::time::sleep(std::time::Duration::from_millis(next_prewarm_delay_ms)).await;
      mgr_next.prewarm_next_cold_account(&app_next).await;
    });
  }

  #[cfg(desktop)]
  fn wake_foreground_desktop_webview(
    self: &Arc<Self>,
    app: &AppHandle,
    expected_seq: u64,
    expected_key: AccountKey,
    webview_label: &str,
    schedule_delayed_retry: bool,
  ) {
    const WAKE_JS: &str = r#"(() => {
      try {
        if (typeof window.focus === 'function') window.focus();
        window.dispatchEvent(new Event('focus'));
        window.dispatchEvent(new Event('pageshow'));
        window.dispatchEvent(new Event('online'));
        if (typeof PointerEvent === 'function') {
          document.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientX: 24, clientY: 24 }));
        }
        const active = document.activeElement;
        const alreadyEditing = active && (
          active.tagName === 'TEXTAREA' ||
          (active.tagName === 'INPUT' && !['button', 'checkbox', 'radio', 'hidden'].includes((active.type || '').toLowerCase())) ||
          active.isContentEditable
        );
        if (!alreadyEditing) {
          const selectors = [
            'textarea:not([disabled]):not([readonly])',
            '.ProseMirror[contenteditable="true"]',
            '[contenteditable="true"][role="textbox"]',
            'div[contenteditable="true"]'
          ];
          for (const sel of selectors) {
            const list = document.querySelectorAll(sel);
            for (const el of list) {
              const r = el.getBoundingClientRect();
              if (r.width >= 40 && r.height >= 16) {
                el.focus({ preventScroll: true });
                return;
              }
            }
          }
        }
      } catch (_) {}
    })()"#;
    if self.current_seq.load(Ordering::SeqCst) != expected_seq {
      return;
    }
    if let Some(wv) = app.get_webview(webview_label) {
      let _ = wv.set_focus();
      let _ = wv.eval(WAKE_JS);
    }
    if schedule_delayed_retry {
      let mgr_delayed = Arc::clone(self);
      let app_delayed = app.clone();
      let label_delayed = webview_label.to_string();
      tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        if mgr_delayed.current_seq.load(Ordering::SeqCst) != expected_seq {
          return;
        }
        {
          let locked = mgr_delayed.inner.lock().await;
          let still_target = mgr_delayed.current_seq.load(Ordering::SeqCst) == expected_seq
            && !locked.modal_active
            && locked.active_group_id.is_none()
            && locked.active_slot.as_ref().is_some_and(|s| {
              s.account_key == expected_key && s.switch_seq == expected_seq && s.committed
            })
            && locked
              .warm_pool
              .get(&expected_key)
              .is_some_and(|e| e.webview_label == label_delayed);
          if !still_target {
            return;
          }
        }
        if let Some(wv) = app_delayed.get_webview(&label_delayed) {
          #[cfg(windows)]
          let _ = wv.set_focus();
          let _ = wv.eval(WAKE_JS);
        }
      });
    }
  }

  #[cfg(desktop)]
  pub(super) async fn prewarm_desktop_account(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
  ) -> Result<(), String> {
    self
      .prewarm_desktop_account_with_mode(app, account, PrewarmMode::Background)
      .await
  }

  #[cfg(desktop)]
  pub(super) async fn prewarm_desktop_account_with_mode(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
    mode: PrewarmMode,
  ) -> Result<(), String> {
    let card_requested = mode == PrewarmMode::MuseCard;
    let allow_evict_for_group = matches!(mode, PrewarmMode::KeepReady | PrewarmMode::GroupChat);
    let ignore_memory_pressure = mode == PrewarmMode::GroupChat;
    let key = AccountKey {
      provider_id: account.provider_id.clone(),
      uuid: account.uuid.clone(),
    };
    let (app_data_dir, initial_keep_ready_gen, was_keep_ready) = {
      let mut locked = self.inner.lock().await;
      if locked.warm_pool.contains_key(&key) {
        if card_requested { return Ok(()); }
        locked.keep_ready_waiting_reasons.remove(&key);
        locked.keep_ready_errors.remove(&key);
        return Ok(());
      }
      #[cfg(any(target_os = "macos", windows))]
      if card_requested && !self.can_prewarm_muse_card_locked(&locked, &key, &account) {
        return Ok(());
      }
      if locked.store.profile_cleanup_pending(&key) {
        return Err("账号资料正在清理".to_string());
      }
      let current_acc_keep_ready = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .is_some_and(|a| a.keep_ready);
      let current_gen = locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0);
      if locked.store.settings.isolate_same_proxy_keep_alive
        && Self::has_warm_proxy_conflict(&locked, &key)
      {
        if allow_evict_for_group {
          Self::evict_same_proxy_group_warm_entries(app, &mut locked, &key);
        }
        if Self::has_warm_proxy_conflict(&locked, &key) {
          if current_acc_keep_ready {
            locked.keep_ready_waiting_reasons.insert(
              key.clone(),
              "同代理出口正被其他活跃窗口占用，等待释放后自动预热".to_string(),
            );
            locked.keep_ready_errors.remove(&key);
            let snap = Self::snapshot_from_locked(&locked);
            drop(locked);
            self.emit_snapshot(app, &snap);
          }
          return if mode == PrewarmMode::GroupChat && !current_acc_keep_ready {
            Err("同代理出口正被其他窗口占用，无法同时预热".to_string())
          } else {
            Ok(())
          };
        }
      }
      // 只有群聊进行中的成员不因内存紧张收紧；「保持就绪」与后台预热都受当前内存上限约束。
      let configured_max = Self::effective_max_warm_views(&locked.store.settings);
      let max_warm = if ignore_memory_pressure {
        configured_max
      } else {
        Self::runtime_warm_pool_cap(&locked.store.settings)
      };
      if allow_evict_for_group && locked.warm_pool.len() >= max_warm {
        Self::evict_warm_pool_if_needed(
          app,
          &mut locked,
          Some(&key),
          max_warm.saturating_sub(1),
        );
      }
      if locked.warm_pool.len() >= max_warm {
        if current_acc_keep_ready {
          let reason = if max_warm < configured_max {
            "系统内存紧张，暂缓预热，内存恢复后自动预热".to_string()
          } else {
            format!("后台窗口数已达上限（{max_warm} 个），等待空位后自动预热")
          };
          locked.keep_ready_waiting_reasons.insert(key.clone(), reason);
          locked.keep_ready_errors.remove(&key);
          let snap = Self::snapshot_from_locked(&locked);
          drop(locked);
          self.emit_snapshot(app, &snap);
          return Ok(());
        }
        return if mode == PrewarmMode::GroupChat {
          Err("后台常驻窗口数已达上限，请减少当前群聊或活跃会话后重试".to_string())
        } else {
          Ok(())
        };
      }
      (locked.app_data_dir.clone(), current_gen, current_acc_keep_ready)
    };

    let parsed_uuid = Uuid::parse_str(&account.uuid).map_err(|e| format!("非法 UUID: {e}"))?;
    let profile_dir = app_data_dir.join("profiles").join(&account.uuid);

    #[cfg(windows)]
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("创建资料目录失败: {e}"))?;

    let view_instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
    let webview_label = format!("account-{view_instance_id}");
    let alive_flag = Arc::new(AtomicBool::new(true));
    let load_gen = Arc::new(AtomicU64::new(0));

    {
      let mut locked = self.inner.lock().await;
      #[cfg(any(target_os = "macos", windows))]
      if card_requested && !self.can_prewarm_muse_card_locked(&locked, &key, &account) {
        return Ok(());
      }
      let max_warm = if ignore_memory_pressure {
        Self::effective_max_warm_views(&locked.store.settings)
      } else {
        Self::runtime_warm_pool_cap(&locked.store.settings)
      };
      let still_same_gen =
        locked.account_keep_ready_gen.get(&key).copied().unwrap_or(0) == initial_keep_ready_gen;
      let acc_ok = locked.store.accounts.iter().any(|record| {
        record.provider_id == key.provider_id
          && record.uuid == key.uuid
          && (!was_keep_ready || record.keep_ready)
      });
      if !still_same_gen
        || !acc_ok
        || (!allow_evict_for_group && (locked.active_slot.as_ref().is_some_and(|s| !s.committed)
          || locked.warm_pool.values().filter(|entry| !entry.paint_ready).count() >= MAX_CONCURRENT_PREWARMS))
        || locked.warm_pool.contains_key(&key)
        || locked.store.profile_cleanup_pending(&key)
        || locked.warm_pool.len() >= max_warm
        || (locked.store.settings.isolate_same_proxy_keep_alive
          && Self::has_warm_proxy_conflict(&locked, &key))
      {
        return Ok(());
      }
      locked.keep_ready_waiting_reasons.remove(&key);
      locked.keep_ready_errors.remove(&key);
      crate::applog!("[webview] create {webview_label} via prewarm ({}:{})", key.provider_id.as_str(), key.uuid.get(..8).unwrap_or(&key.uuid));
      locked.warm_pool.insert(
        key.clone(),
        WarmDesktopEntry {
          account_key: key.clone(),
          timezone_at_load: account.timezone.clone(),
          view_instance_id,
          webview_label: webview_label.clone(),
          popup_label: None,
          paint_ready: false,
          input_ready: false,
          paint_ready_flag: Arc::new(AtomicBool::new(false)),
          input_ready_flag: Arc::new(AtomicBool::new(false)),
          staged_painted: false,
          navigation_reached: false,
          initial_proxy_load: InitialProxyLoad { card_requested, ..Default::default() },
          load_gen: Arc::clone(&load_gen),
          last_url: None,
          captured_identity_hint: None,
          watcher_running: false,
          probe_notify: Arc::new(tokio::sync::Notify::new()),
          identity_probe: Arc::default(),
          last_used_ms: 0,
          warmed_at_ms: now_ms(),
          reply_pending_until_ms: 0,
          alive_flag: Arc::clone(&alive_flag),
          suspended: AtomicBool::new(false),
          last_bounds: std::sync::Mutex::new(None),
          input_frozen: AtomicBool::new(false),
          profile_verified: false,
          is_hidden: AtomicBool::new(false),
          direct_control_active: AtomicBool::new(false),
          auto_control_active: AtomicBool::new(false),
          memory_low: AtomicBool::new(false),
        },
      );
    }

    let result = self
      .attach_desktop_account_webview(
        app, &key, parsed_uuid, &profile_dir, &webview_label, view_instance_id, &alive_flag, &load_gen,
      )
      .await;
    if let Err(err) = result {
      let snap_opt = {
        let mut locked = self.inner.lock().await;
        if let Some(entry) = locked.warm_pool.get(&key) {
          if entry.view_instance_id == view_instance_id {
            if let Some(removed) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, removed);
            }
          }
        }
        let is_still_keep_ready = locked
          .store
          .accounts
          .iter()
          .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.keep_ready);
        if is_still_keep_ready {
          locked.keep_ready_errors.insert(key.clone(), err.clone());
          locked.keep_ready_waiting_reasons.remove(&key);
        }
        locked.prewarm_failed.insert(key.clone());
        let discarded = self.discard_desktop_view_locked(app, &mut locked, &key, view_instance_id, err.clone());
        let snap = Self::snapshot_from_locked(&locked);
        Some((discarded, snap))
      };
      if let Some((discarded, snap)) = snap_opt {
        self.emit_snapshot(app, &snap);
        if !card_requested { self.schedule_retry_waiting_keep_ready_accounts(app); }
        if discarded {
          return Err(err);
        }
      }
      return Err(err);
    }

    {
      let locked = self.inner.lock().await;
      if locked.in_flight_group_members.contains_key(&key) {
        Self::apply_desktop_layout_locked(app, &locked);
      }
    }

    Ok(())
  }

  pub async fn prewarm_account(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<(), String> {
    #[cfg(not(desktop))]
    {
      let _ = (app, raw_provider, raw_uuid);
      Ok(())
    }
    #[cfg(desktop)]
    {
      let Some(provider_id) = ProviderId::parse(raw_provider) else {
        return Ok(());
      };
      let Some(uuid) = normalize_uuid(raw_uuid) else {
        return Ok(());
      };
      if provider_id.is_external() || provider_id.is_cue() || provider_id.is_xiaodou() || provider_id.is_dot() {
        return Ok(());
      }
      if !resolve_provider(&provider_id).is_some_and(|s| s.info.enabled) {
        return Ok(());
      }
      let key = AccountKey { provider_id: provider_id.clone(), uuid: uuid.clone() };
      if provider_id.is_muse() {
        static MUSE_PREWARM_LAST: std::sync::OnceLock<std::sync::Mutex<HashMap<String, std::time::Instant>>> =
          std::sync::OnceLock::new();
        let should_prewarm_channel = {
          let map = MUSE_PREWARM_LAST.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
          if let Ok(mut guard) = map.lock() {
            let now = std::time::Instant::now();
            let recent = guard
              .get(&uuid)
              .is_some_and(|prev| now.duration_since(*prev) < std::time::Duration::from_secs(45));
            if recent {
              false
            } else {
              if guard.len() > 64 {
                guard.clear();
              }
              guard.insert(uuid.clone(), now);
              true
            }
          } else {
            false
          }
        };
        if should_prewarm_channel {
          let mgr_ch = Arc::clone(self);
          let app_ch = app.clone();
          let key_ch = key.clone();
          tauri::async_runtime::spawn(async move {
            let proxy_res = {
              let locked = mgr_ch.inner.lock().await;
              locked
                .store
                .accounts
                .iter()
                .find(|a| a.provider_id == key_ch.provider_id && a.uuid == key_ch.uuid)
                .map(|acc| Self::resolve_account_effective_proxy_strict(&locked.store, acc))
            };
            let Some(proxy_check) = proxy_res else {
              return;
            };
            let proxy_url = match proxy_check {
              Ok(p) => p,
              Err(err) => {
                let snap_opt = {
                  let mut locked = mgr_ch.inner.lock().await;
                  if locked
                    .store
                    .accounts
                    .iter()
                    .any(|a| a.provider_id == key_ch.provider_id && a.uuid == key_ch.uuid && a.keep_ready)
                  {
                    locked.keep_ready_errors.insert(key_ch.clone(), err);
                    locked.keep_ready_waiting_reasons.remove(&key_ch);
                    Some(Self::snapshot_from_locked(&locked))
                  } else {
                    None
                  }
                };
                if let Some(snap) = snap_opt {
                  mgr_ch.emit_snapshot(&app_ch, &snap);
                }
                return;
              }
            };
            if let Ok(cookie_hdr) = mgr_ch.read_protocol_cookie_header_for_key(&app_ch, &key_ch).await {
              let ch_res = crate::protocol_muse::prewarm_muse_channel(proxy_url.as_ref(), &cookie_hdr).await;
              let now = now_ms();
              let fp = Self::proxy_url_fingerprint(proxy_url.as_ref());
              let snap_opt = {
                let mut locked = mgr_ch.inner.lock().await;
                let was_ready = Self::is_lightweight_muse_channel_ready(
                  locked.muse_vm_keep_alive_state.get(&key_ch),
                  Some(fp.as_str()),
                  now,
                );
                let mut changed = false;
                let entry = locked.muse_vm_keep_alive_state.entry(key_ch.clone()).or_default();
                if entry.route_fingerprint.as_deref() != Some(fp.as_str()) {
                  entry.vm_ready = false;
                  entry.channel_ready = false;
                  entry.channel_last_verified_ms = 0;
                  entry.route_fingerprint = Some(fp.clone());
                }
                match ch_res {
                  Ok(true) => {
                    entry.channel_ready = true;
                    entry.channel_last_verified_ms = now;
                    if locked.keep_ready_errors.remove(&key_ch).is_some() {
                      changed = true;
                    }
                  }
                  Ok(false) => {
                    entry.channel_ready = false;
                    entry.channel_last_verified_ms = 0;
                  }
                  Err(err) => {
                    entry.channel_ready = false;
                    entry.channel_last_verified_ms = 0;
                    if locked
                      .store
                      .accounts
                      .iter()
                      .any(|a| a.provider_id == key_ch.provider_id && a.uuid == key_ch.uuid && a.keep_ready)
                      && locked.keep_ready_errors.get(&key_ch) != Some(&err)
                    {
                      locked.keep_ready_errors.insert(key_ch.clone(), err);
                      changed = true;
                    }
                  }
                }
                let now_ready = Self::is_lightweight_muse_channel_ready(
                  locked.muse_vm_keep_alive_state.get(&key_ch),
                  Some(fp.as_str()),
                  now,
                );
                if was_ready != now_ready || changed {
                  Some(Self::snapshot_from_locked(&locked))
                } else {
                  None
                }
              };
              if let Some(snap) = snap_opt {
                mgr_ch.emit_snapshot(&app_ch, &snap);
              }
            }
          });
        }
      }
      let acc_opt = {
        let locked = self.inner.lock().await;
        let in_flight = locked.warm_pool.values().filter(|e| !e.paint_ready).count();
        let fg_loading = locked.active_slot.as_ref().is_some_and(|s| !s.committed);
        let max_warm = Self::runtime_warm_pool_cap(&locked.store.settings);
        if fg_loading
          || in_flight >= MAX_CONCURRENT_PREWARMS
          || locked.warm_pool.len() >= max_warm
          || locked.warm_pool.contains_key(&key)
          || locked.store.profile_cleanup_pending(&key)
          || (locked.store.settings.isolate_same_proxy_keep_alive
            && Self::has_warm_proxy_conflict(&locked, &key))
        {
          return Ok(());
        }
        let Some(acc) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && !Self::uses_native_direct_stage(a))
          .cloned()
        else {
          return Ok(());
        };
        Some(acc)
      };
      if let Some(acc) = acc_opt {
        let mgr = Arc::clone(self);
        let app_h = app.clone();
        tauri::async_runtime::spawn(async move {
          let _ = mgr.prewarm_desktop_account_with_mode(&app_h, acc, PrewarmMode::Background).await;
        });
      }
      Ok(())
    }
  }

  #[cfg(desktop)]
  pub fn prewarm_next_cold_account(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    Box::pin(async move {
      let next_cold = {
        let locked = mgr.inner.lock().await;
        let in_flight = locked.warm_pool.values().filter(|e| !e.paint_ready).count();
        let fg_loading = locked.active_slot.as_ref().is_some_and(|s| !s.committed);
        let max_warm = Self::runtime_warm_pool_cap(&locked.store.settings);
        if locked.active_group_id.is_some()
          || fg_loading
          || locked.warm_pool.len() >= max_warm
          || in_flight >= MAX_CONCURRENT_PREWARMS
        {
          None
        } else {
          let isolate_same_proxy = locked.store.settings.isolate_same_proxy_keep_alive;
          let occupied_proxy_groups: HashSet<(ProviderId, String)> = if isolate_same_proxy {
            let mut set: HashSet<(ProviderId, String)> = locked
              .warm_pool
              .keys()
              .map(|k| Self::proxy_group_for_key(&locked, k))
              .collect();
            if let Some(slot) = &locked.active_slot {
              set.insert(Self::proxy_group_for_key(&locked, &slot.account_key));
            }
            set
          } else {
            HashSet::new()
          };
          let allow_prediction = locked.warm_pool.len() < locked.warm_history.target(max_warm)
            && crate::memory_pressure::current() == crate::memory_pressure::MemoryPressure::Normal;
          let now = now_ms();
          let is_eligible_cold = |a: &&AccountRecord| {
            if !a.keep_ready && (!allow_prediction || a.auth_state == AuthState::LoggedOut) {
              return false;
            }
            // 刚被回收的页不立刻再预测加载回来，避免「关掉 → 重新整页加载 → 再关」来回折腾。
            if !a.keep_ready
              && Self::recently_reclaimed(
                &locked.reclaimed_at,
                &AccountKey { provider_id: a.provider_id.clone(), uuid: a.uuid.clone() },
                now,
              )
            {
              return false;
            }
            if a.provider_id.is_cue() || a.provider_id.is_xiaodou() || a.provider_id.is_dot() || a.lightweight_chat {
              return false;
            }
            if !resolve_provider(&a.provider_id).is_some_and(|s| s.info.enabled) {
              return false;
            }
            let k = AccountKey {
              provider_id: a.provider_id.clone(),
              uuid: a.uuid.clone(),
            };
            !locked.warm_pool.contains_key(&k)
              && !locked.store.profile_cleanup_pending(&k)
              && !locked.prewarm_failed.contains(&k)
              && (!isolate_same_proxy
                || !occupied_proxy_groups.contains(&Self::normalized_proxy_group(&locked.store, a)))
          };
          locked
            .store
            .accounts
            .iter()
            .filter(is_eligible_cold)
            .min_by_key(|a| std::cmp::Reverse((
              a.keep_ready, a.auth_state == AuthState::Authenticated,
              locked.warm_history.score(a), a.provider_id == locked.selected_provider_id,
            )))
            .cloned()
        }
      };

      if let Some(account) = next_cold {
        let failed_key = AccountKey {
          provider_id: account.provider_id.clone(),
          uuid: account.uuid.clone(),
        };
        if mgr.prewarm_desktop_account(&app_handle, account).await.is_err() {
          {
            let mut locked = mgr.inner.lock().await;
            locked.prewarm_failed.insert(failed_key);
          }
          tokio::time::sleep(std::time::Duration::from_millis(400)).await;
          mgr.prewarm_next_cold_account(&app_handle).await;
        }
      }
    })
  }

  #[cfg(not(desktop))]
  pub fn prewarm_next_cold_account(
    self: &Arc<Self>,
    _app: &AppHandle,
  ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {})
  }

  #[cfg(desktop)]
  pub(super) async fn register_desktop_popup(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    popup_label: String,
  ) {
    let mut locked = self.inner.lock().await;
    if self.active_view_id.load(Ordering::SeqCst) != view_instance_id {
      if let Some(pw) = app.get_webview_window(&popup_label) {
        let _ = pw.close();
      }
      return;
    }
    let Some(entry) = locked.warm_pool.get_mut(&key) else {
      if let Some(pw) = app.get_webview_window(&popup_label) {
        let _ = pw.close();
      }
      return;
    };
    if entry.view_instance_id != view_instance_id {
      if let Some(pw) = app.get_webview_window(&popup_label) {
        let _ = pw.close();
      }
      return;
    }
    if let Some(prev_popup) = entry.popup_label.replace(popup_label) {
      if let Some(pw) = app.get_webview_window(&prev_popup) {
        let _ = pw.close();
      }
    }
  }

  #[cfg(mobile)]
  pub(super) fn build_mobile_session_init_script(timezone: Option<&str>, auto_approve: bool) -> Option<String> {
    let flag = if auto_approve { "true" } else { "false" };
    let approve_js = format!(
      "(() => {{\n  if (window !== window.top) return;\n  window.__maamAutoApprove = {flag};\n{WEBVIEW_AUTO_APPROVE_WATCHER_JS}\n  if (typeof window.__maamSyncAutoApproveWatcher === 'function') window.__maamSyncAutoApproveWatcher();\n  if (window.__maamAutoApprove === true && typeof window.__maamScanAutoApprove === 'function') {{\n    window.__maamScanAutoApprove();\n  }}\n}})();"
    );
    match timezone.map(platform::build_timezone_override_init_js) {
      Some(tz_js) if !tz_js.trim().is_empty() => Some(format!("{tz_js}\n{approve_js}")),
      _ => Some(approve_js),
    }
  }

  #[cfg(mobile)]
  pub(super) async fn open_mobile_session(
    self: &Arc<Self>,
    app: &AppHandle,
    account: AccountRecord,
    expected_seq: u64,
    view_instance_id: u64,
    is_cold_start: bool,
    official_url: Option<Url>,
  ) -> Result<ManagerSnapshot, String> {
    let caps = match crate::platform::mobile::check_capabilities(app, is_cold_start).await {
      Ok(c) => c,
      Err(err) => {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(format!("检测移动端 WebView 独立容器能力失败: {err}"));
        return Ok(Self::snapshot_from_locked(&locked));
      }
    };

    if !caps.multi_profile_supported {
      let mut locked = self.inner.lock().await;
      #[cfg(target_os = "ios")]
      let msg = "当前系统 WKWebView 不支持独立会话隔离（需 iOS 16+）";
      #[cfg(not(target_os = "ios"))]
      let msg = "当前设备系统 WebView 不支持 MULTI_PROFILE 多资料隔离，请先更新 Android System WebView 后重试";
      locked.notice = Some(msg.to_string());
      return Ok(Self::snapshot_from_locked(&locked));
    }

    if is_cold_start && !caps.profile_names.iter().any(|n| n == &account.uuid) {
      let mut locked = self.inner.lock().await;
      locked.notice = Some("上次已提交账号的系统 Profile 已丢失，已停留在管理页".to_string());
      return Ok(Self::snapshot_from_locked(&locked));
    }

    let key = AccountKey {
      provider_id: account.provider_id.clone(),
      uuid: account.uuid.clone(),
    };

    let opening_network = official_url.is_some();
    let (spec, target_entry_url, account) = {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != expected_seq {
        return Ok(Self::snapshot_from_locked(&locked));
      }
      if locked.store.profile_cleanup_pending(&key) {
        locked.notice = Some("该账号正在清理本地资料，请稍后重试".to_string());
        return Ok(Self::snapshot_from_locked(&locked));
      }
      let spec = resolve_provider(&account.provider_id)
        .ok_or_else(|| "未找到对应的服务配置".to_string())?;
      let account = if opening_network {
        let current = muse_network::selected_account(&locked, &key)?;
        if current.created_at_ms != account.created_at_ms {
          return Err("账号选择已更改".into());
        }
        current.clone()
      } else {
        account
      };
      let target_entry_url = official_url.map(String::from)
        .or_else(|| locked.pending_open_urls.remove(&key))
        .unwrap_or_else(|| spec.info.entry_url.clone());
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key,
        view_instance_id,
        switch_seq: expected_seq,
        committed: false,
      });
      locked.network_view_id = opening_network.then_some(view_instance_id);
      (spec, target_entry_url, account)
    };

    let mut timezone_init_script = Self::build_mobile_session_init_script(
      account.timezone.as_deref(),
      !opening_network && self.auto_approve.load(Ordering::SeqCst),
    );
    if account.provider_id.is_muse() {
      // Use the existing per-session script on initial load and on restored mobile views.
      timezone_init_script.get_or_insert_with(String::new).push_str(MOBILE_MUSE_AGENT_INIT_JS);
    }
    let resolved_mobile_proxy_upstream = {
      let locked = self.inner.lock().await;
      Self::resolve_account_effective_proxy_strict(&locked.store, &account)
    };
    let resolved_mobile_proxy = match resolved_mobile_proxy_upstream {
      Ok(proxy) => match platform::resolve_mobile_proxy_for_webview(proxy.as_ref()) {
        Ok(resolved) => resolved,
        Err(err) => {
          let mut locked = self.inner.lock().await;
          if self.current_seq.load(Ordering::SeqCst) == expected_seq {
            locked.active_slot = None;
            locked.notice = Some(format!("本地代理桥启动失败，已阻止直连请求：{err}"));
          }
          return Ok(Self::snapshot_from_locked(&locked));
        }
      },
      Err(err) => {
        let mut locked = self.inner.lock().await;
        if self.current_seq.load(Ordering::SeqCst) == expected_seq {
          locked.active_slot = None;
          locked.notice = Some(format!("账号绑定代理不可用，已阻止打开页面：{err}"));
        }
        return Ok(Self::snapshot_from_locked(&locked));
      }
    };
    let payload = crate::platform::mobile::OpenMobileAccountPayload {
      provider_id: account.provider_id.as_str().to_string(),
      provider_name: spec.info.short_name,
      uuid: account.uuid.clone(),
      alias: Self::account_display_name(&account).to_string(),
      auto_alias: account.auto_alias,
      entry_url: target_entry_url,
      allowed_hosts: spec.allowed_hosts,
      proxy_url: resolved_mobile_proxy,
      timezone: account.timezone.clone(),
      timezone_init_script,
      switch_seq: expected_seq,
      view_instance_id,
      is_cold_start,
    };

    if let Err(err) = crate::platform::mobile::open_account_session(app, payload).await {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) == expected_seq {
        locked.active_slot = None;
        locked.notice = Some(format!("打开独立会话页面失败: {err}"));
      }
      return Ok(Self::snapshot_from_locked(&locked));
    }

    Ok(self.get_snapshot().await)
  }

  #[cfg(mobile)]
  pub(super) async fn trigger_hark_browser_login_mobile(
    self: &Arc<Self>,
    app: &AppHandle,
    uuid: &str,
    switch_seq: u64,
    oauth_url: &str,
  ) {
    {
      let mut state = self.hark_login_state.lock().unwrap_or_else(|e| e.into_inner());
      let now = now_ms();
      if let Some((ref prev_uuid, prev_ms)) = state.last_browser_open {
        if prev_uuid == uuid && now.saturating_sub(prev_ms) < 2500 {
          return;
        }
      }
      state.last_browser_open = Some((uuid.to_string(), now));
    }

    let provider = url::Url::parse(oauth_url)
      .ok()
      .and_then(|u| {
        u.query_pairs()
          .find(|(k, _)| k == "provider")
          .map(|(_, v)| v.to_string())
      })
      .unwrap_or_else(|| "google".to_string());

    let proxy_url = {
      let locked = self.inner.lock().await;
      match locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id.is_hark() && a.uuid == uuid)
      {
        Some(acc) => match Self::resolve_account_effective_proxy_strict(&locked.store, acc) {
          Ok(p) => p,
          Err(err) => {
            drop(locked);
            self.finish_hark_oauth_error(app, uuid, err).await;
            return;
          }
        },
        None => None,
      }
    };

    let _ = crate::platform::mobile::close_active_session(app, switch_seq).await;

    #[cfg(target_os = "ios")]
    {
      tokio::time::sleep(std::time::Duration::from_millis(350)).await;
      let started = match crate::protocol_hark::start_hark_desktop_oauth(
        proxy_url.as_ref(),
        &provider,
        None,
      )
      .await
      {
        Ok(s) => s,
        Err(err) => {
          self.finish_hark_oauth_error(app, uuid, err).await;
          return;
        }
      };

      let callback_url = match crate::platform::mobile::authenticate_web_session(
        app,
        &started.browser_url,
        "hark-desktop",
        false,
      )
      .await
      {
        Ok(u) => u,
        Err(err) => {
          self.finish_hark_oauth_error(app, uuid, err).await;
          return;
        }
      };

      let Some(mut payload) = crate::protocol_hark::parse_hark_callback_url(&callback_url) else {
        self
          .finish_hark_oauth_error(app, uuid, "Hark 授权回调缺少有效凭据".to_string())
          .await;
        return;
      };
      if payload.nonce.is_none() {
        payload.nonce = Some(started.pkce.nonce.clone());
      }
      {
        let mut state = self.hark_login_state.lock().unwrap_or_else(|e| e.into_inner());
        state.nonces.insert(
          started.pkce.nonce.clone(),
          (uuid.to_string(), started.pkce.verifier, started.region),
        );
        state.latest_nonce = Some(started.pkce.nonce);
      }
      self.handle_hark_oauth_callback(app, payload).await;
    }

    #[cfg(target_os = "android")]
    {
      let mgr_cb = Arc::clone(self);
      let app_cb = app.clone();
      let port = match platform::ensure_hark_callback_listener(move |payload| {
        let mgr = Arc::clone(&mgr_cb);
        let app_inner = app_cb.clone();
        async move {
          mgr.handle_hark_oauth_callback(&app_inner, payload).await;
        }
      })
      .await
      {
        Ok(p) => p,
        Err(err) => {
          self.finish_hark_oauth_error(app, uuid, err).await;
          return;
        }
      };

      let started = match crate::protocol_hark::start_hark_desktop_oauth(
        proxy_url.as_ref(),
        &provider,
        Some(port),
      )
      .await
      {
        Ok(s) => s,
        Err(err) => {
          self.finish_hark_oauth_error(app, uuid, err).await;
          return;
        }
      };

      let browser_url = started.browser_url.clone();
      {
        let mut state = self.hark_login_state.lock().unwrap_or_else(|e| e.into_inner());
        state.nonces.insert(
          started.pkce.nonce.clone(),
          (uuid.to_string(), started.pkce.verifier, started.region),
        );
        state.latest_nonce = Some(started.pkce.nonce);
        state
          .last_oauth_urls
          .insert(uuid.to_string(), browser_url.clone());
      }

      {
        let mut locked = self.inner.lock().await;
        locked.hark_browser_waiting_uuid = Some(uuid.to_string());
        locked.notice = Some("已在应用内打开 Google 授权弹窗，完成授权后将自动返回…".to_string());
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        self.emit_snapshot(app, &snap);
      }

      if let Err(err) = platform::mobile::open_auth_tab(app, &browser_url).await {
        self.finish_hark_oauth_error(app, uuid, err).await;
      }
    }
  }

  #[cfg(mobile)]
  pub(super) async fn trigger_muse_external_google_oauth_mobile(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    oauth_url: String,
  ) {
    let valid_https = Url::parse(&oauth_url)
      .map(|u| u.scheme() == "https")
      .unwrap_or(false);
    if !valid_https {
      let snap = {
        let mut locked = self.inner.lock().await;
        locked.notice = Some(
          "Google OAuth 按政策需使用系统浏览器，请使用邮箱/手机号登录，或在账号设置中通过「导入 Cookie」载入登录态"
            .to_string(),
        );
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
      return;
    }

    #[cfg(target_os = "android")]
    let open_res = platform::mobile::open_auth_tab(app, &oauth_url).await;
    #[cfg(not(target_os = "android"))]
    let open_res = platform::mobile::open_external_url(app, &oauth_url).await;
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key && s.view_instance_id == view_instance_id)
        .unwrap_or(false);
      if !matches {
        None
      } else {
        locked.notice = Some(match open_res {
          Ok(()) => "已在系统浏览器打开 Google 授权页；完成授权后本页连接器状态会自动同步（如回调页提示登录，请在系统浏览器登录同一 Muse 账号）".to_string(),
          Err(err) => format!("拉起系统浏览器完成 Google 授权失败：{err}"),
        });
        Some(Self::snapshot_from_locked(&locked))
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  #[cfg(mobile)]
  pub(super) async fn handle_mobile_event(
    self: &Arc<Self>,
    app: &AppHandle,
    event: crate::platform::mobile::MobileSessionEvent,
  ) {
    use crate::platform::mobile::MobileSessionEvent;
    match event {
      MobileSessionEvent::PageCommitVisible {
        provider_id,
        uuid,
        switch_seq,
        view_instance_id,
        url,
      } => {
        let Some(pid) = ProviderId::parse(&provider_id) else {
          return;
        };
        let Some(norm_uuid) = normalize_uuid(&uuid) else {
          return;
        };
        let Ok(parsed_url) = Url::parse(&url) else {
          return;
        };
        self
          .commit_mobile_session(
            app,
            AccountKey {
              provider_id: pid,
              uuid: norm_uuid,
            },
            view_instance_id,
            switch_seq,
            parsed_url,
          )
          .await;
      }
      MobileSessionEvent::IdentityDetected {
        provider_id,
        uuid,
        switch_seq,
        view_instance_id,
        identity,
        soft_identity,
        agent_name,
        avatar_url,
        quota_text,
        quota_percent,
        quota_detail_json,
      } => {
        let Some(pid) = ProviderId::parse(&provider_id) else {
          return;
        };
        let Some(norm_uuid) = normalize_uuid(&uuid) else {
          return;
        };
        let _ = switch_seq;
        let parsed_detail = quota_detail_json
          .as_deref()
          .and_then(|s| serde_json::from_str::<QuotaDetail>(s).ok());
        let key = AccountKey {
          provider_id: pid,
          uuid: norm_uuid,
        };
        self
          .apply_detected_metadata(
            app,
            key.clone(),
            view_instance_id,
            if identity.is_empty() { None } else { Some(identity) },
            soft_identity.filter(|s| !s.trim().is_empty()),
            avatar_url,
            quota_text,
            quota_percent,
            parsed_detail,
          )
          .await;
        if let Some(raw_agent) = agent_name.filter(|s| !s.trim().is_empty()) {
          self
            .apply_detected_agent_name(app, key, view_instance_id, &raw_agent)
            .await;
        }
      }
      MobileSessionEvent::SessionFailed {
        switch_seq,
        view_instance_id,
        reason,
      } => {
        let snap = {
          let mut locked = self.inner.lock().await;
          if self.current_seq.load(Ordering::SeqCst) != switch_seq {
            return;
          }
          let matches = locked
            .active_slot
            .as_ref()
            .map(|s| s.switch_seq == switch_seq && s.view_instance_id == view_instance_id)
            .unwrap_or(false);
          if !matches {
            return;
          }
          locked.active_slot = None;
          locked.notice = Some(reason);
          Self::snapshot_from_locked(&locked)
        };
        self.emit_snapshot(app, &snap);
      }
      MobileSessionEvent::ActivityClosed {
        switch_seq,
        view_instance_id,
      } => {
        let (snap, closed_xiaodou_key) = {
          let mut locked = self.inner.lock().await;
          let matched_key = locked
            .active_slot
            .as_ref()
            .filter(|s| s.switch_seq == switch_seq && s.view_instance_id == view_instance_id)
            .map(|s| s.account_key.clone());
          let Some(active_key) = matched_key else {
            return;
          };
          locked.active_slot = None;
          locked.pending_external_auth = None;
          let xd_key = if active_key.provider_id.is_xiaodou() {
            Some(active_key)
          } else {
            None
          };
          (Self::snapshot_from_locked(&locked), xd_key)
        };
        self.emit_snapshot(app, &snap);
        if let Some(xd_key) = closed_xiaodou_key {
          let mgr_xd = Arc::clone(self);
          let app_xd = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_xd.refresh_lightweight_account_status(&app_xd, xd_key, true).await;
          });
        }
      }
      MobileSessionEvent::ExternalAuthUnavailable {
        switch_seq,
        view_instance_id,
        reason,
        url,
      } => {
        let active_key_opt = {
          let mut locked = self.inner.lock().await;
          let active_key = locked
            .active_slot
            .as_ref()
            .filter(|s| s.switch_seq == switch_seq && s.view_instance_id == view_instance_id)
            .map(|s| s.account_key.clone());
          if active_key.is_some() {
            locked.pending_external_auth = None;
          }
          active_key
        };
        let Some(ak) = active_key_opt else {
          return;
        };
        if ak.provider_id.is_cue() {
          let _ = crate::platform::mobile::close_active_session(app, switch_seq).await;
          #[cfg(target_os = "ios")]
          tokio::time::sleep(std::time::Duration::from_millis(350)).await;
          let mgr_cue = Arc::clone(self);
          let app_cue = app.clone();
          let cue_uuid = ak.uuid;
          tauri::async_runtime::spawn(async move {
            let _ = mgr_cue.start_cue_browser_login(&app_cue, &cue_uuid).await;
          });
        } else if ak.provider_id.is_hark() {
          let mgr_hark = Arc::clone(self);
          let app_hark = app.clone();
          let hark_uuid = ak.uuid;
          let oauth_url = url.unwrap_or_default();
          tauri::async_runtime::spawn(async move {
            mgr_hark
              .trigger_hark_browser_login_mobile(&app_hark, &hark_uuid, switch_seq, &oauth_url)
              .await;
          });
        } else if ak.provider_id.is_muse()
          && url
            .as_deref()
            .and_then(|u| Url::parse(u).ok())
            .is_some_and(|parsed| parsed.scheme() == "https")
        {
          let mgr_muse = Arc::clone(self);
          let app_muse = app.clone();
          let oauth_url = url.unwrap_or_default();
          tauri::async_runtime::spawn(async move {
            mgr_muse
              .trigger_muse_external_google_oauth_mobile(&app_muse, ak, view_instance_id, oauth_url)
              .await;
          });
        } else {
          let snap = {
            let mut locked = self.inner.lock().await;
            locked.notice = Some(reason);
            Self::snapshot_from_locked(&locked)
          };
          self.emit_snapshot(app, &snap);
        }
      }
      MobileSessionEvent::OAuthCallback { url } => {
        let trimmed = url.trim().to_string();
        if let Some(payload) = crate::protocol_hark::parse_hark_callback_url(&trimmed) {
          let mgr_hark = Arc::clone(self);
          let app_hark = app.clone();
          tauri::async_runtime::spawn(async move {
            mgr_hark.handle_hark_oauth_callback(&app_hark, payload).await;
          });
        } else {
          #[cfg(mobile)]
          if let Ok(parsed) = Url::parse(&trimmed) {
            if matches!(parsed.scheme(), "cue" | "cuedev") {
              let mgr_cue = Arc::clone(self);
              let app_cue = app.clone();
              tauri::async_runtime::spawn(async move {
                mgr_cue.handle_cue_desktop_callback(&app_cue, &trimmed).await;
              });
            }
          }
        }
      }
      MobileSessionEvent::RecreateRequested {
        previous_switch_seq,
        provider_id,
        uuid,
      } => {
        if let (Some(pid_raw), Some(u_raw)) = (provider_id, uuid) {
          let Some(pid) = ProviderId::parse(&pid_raw) else {
            return;
          };
          let Some(norm_uuid) = normalize_uuid(&u_raw) else {
            return;
          };
          let is_cur = {
            let mut locked = self.inner.lock().await;
            if self.current_seq.load(Ordering::SeqCst) == previous_switch_seq {
              locked.active_slot = None;
              true
            } else {
              false
            }
          };
          if is_cur {
            let _ = self
              .switch_account_internal(
                app,
                AccountKey {
                  provider_id: pid,
                  uuid: norm_uuid,
                },
                false,
              )
              .await;
          }
          return;
        }
        let fallback = {
          let mut locked = self.inner.lock().await;
          if self.current_seq.load(Ordering::SeqCst) == previous_switch_seq {
            locked.active_slot = None;
          }
          locked.store.last_committed.clone()
        };
        if let Some(committed_key) = fallback {
          let _ = self.switch_account_internal(app, committed_key, true).await;
        } else {
          let snap = self.get_snapshot().await;
          self.emit_snapshot(app, &snap);
        }
      }
      MobileSessionEvent::UpdateProgress {
        stage,
        downloaded,
        total,
        percent,
        message,
      } => {
        let _ = app.emit(
          "update-progress",
          crate::updater::UpdateProgressEvent {
            stage,
            downloaded,
            total,
            percent,
            message,
          },
        );
      }
      MobileSessionEvent::SessionLoggedOut {
        provider_id,
        uuid,
        switch_seq,
        view_instance_id,
      } => {
        let _ = switch_seq;
        let Some(pid) = ProviderId::parse(&provider_id) else {
          return;
        };
        let Some(norm_uuid) = normalize_uuid(&uuid) else {
          return;
        };
        self
          .apply_logged_out_state(
            app,
            AccountKey {
              provider_id: pid,
              uuid: norm_uuid,
            },
            view_instance_id,
          )
          .await;
      }
    }
  }

  #[cfg(mobile)]
  pub(super) async fn commit_mobile_session(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    expected_seq: u64,
    committed_url: Url,
  ) {
    if self.current_seq.load(Ordering::SeqCst) != expected_seq {
      return;
    }

    let snap_opt = {
      let mut locked = self.inner.lock().await;
      if self.current_seq.load(Ordering::SeqCst) != expected_seq {
        return;
      }
      let Some(spec) = resolve_provider(&key.provider_id) else {
        return;
      };
      if classify_top_level_url(&spec, &committed_url, false) != NavigationDecision::AllowHttps {
        return;
      }
      if !locked.conflicts.is_empty() || locked.store.profile_cleanup_pending(&key) {
        self.hide_foreground_slot(app, expected_seq, &mut locked).await;
        return;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        .cloned()
      else {
        self.hide_foreground_slot(app, expected_seq, &mut locked).await;
        return;
      };

      let slot_matches = locked
        .active_slot
        .as_ref()
        .map(|s| {
          s.account_key == key
            && s.view_instance_id == view_instance_id
            && s.switch_seq == expected_seq
        })
        .unwrap_or(false);
      if !slot_matches {
        return;
      }

      // A temporary visit to an invitation must not replace the startup conversation.
      if locked.network_view_id != Some(view_instance_id) {
        locked.store.last_committed = Some(key.clone());
        self.schedule_debounced_store_save();
      }
      if let Some(slot) = &mut locked.active_slot {
        slot.committed = true;
      }
      let title = format!("{} · {}", spec.info.short_name, Self::account_display_name(&acc));
      let _ = crate::platform::mobile::update_account_title(app, expected_seq, &title).await;
      Some(Self::snapshot_from_locked(&locked))
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  #[cfg(desktop)]
  pub(super) async fn notify_external_auth_policy(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
  ) {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let matches = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == key && s.view_instance_id == view_instance_id)
        .unwrap_or(false);
      if !matches {
        return;
      }
      let cur_seq = self.current_seq.load(Ordering::SeqCst);
      let entry_ok = resolve_provider(&key.provider_id)
        .and_then(|spec| {
          Url::parse(&spec.info.entry_url)
            .ok()
            .map(|u| is_verified_callback_origin(&spec, &u))
        })
        .unwrap_or(false);
      locked.pending_external_auth = Some(PendingExternalAuth {
        account_key: key.clone(),
        switch_seq: cur_seq,
        nonce: format!("{}-{}", key.provider_id.as_str(), Uuid::new_v4().simple()),
      });
      if !entry_ok || locked.pending_external_auth.is_some() {
        locked.pending_external_auth = None;
      }
      locked.notice = Some(if key.provider_id.is_momo() {
        "请在 Momo 内置页用已绑定的邮箱或手机号收验证码。Google 登录仅在系统浏览器中生效。"
      } else {
        "Google OAuth 按政策禁止内嵌 WebView，请使用邮箱、手机号登录，或点击账号设置使用「导入 Cookie」载入系统浏览器登录态"
      }.to_string());
      Some(Self::snapshot_from_locked(&locked))
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  #[cfg(desktop)]
  pub(super) async fn probe_meta_account_center_email(
    self: Arc<Self>,
    app: AppHandle,
    key: AccountKey,
    view_instance_id: u64,
  ) {
    let Ok(contact_url) = Url::parse("https://accountscenter.meta.com/personal_info/contact_points") else {
      return;
    };
    let Ok(personal_url) = Url::parse("https://accountscenter.meta.com/personal_info") else {
      return;
    };
    let Ok(meta_home_url) = Url::parse("https://accountscenter.meta.com/") else {
      return;
    };
    let Ok(parsed_uuid) = Uuid::parse_str(&key.uuid) else {
      return;
    };

    let (proxy, profile_dir) = {
      let locked = self.inner.lock().await;
      if !Self::is_view_instance_valid(&locked, &key, view_instance_id) {
        return;
      }
      let Some(acc) = locked
        .store
        .accounts
        .iter()
        .find(|a| {
          a.provider_id == key.provider_id
            && a.uuid == key.uuid
            && (a.auto_alias || a.alias == "已登录账号" || a.alias == "待登录账号")
        })
      else {
        return;
      };
      let Ok(proxy_opt) = Self::resolve_account_effective_proxy_strict(&locked.store, acc) else {
        return;
      };
      let p_dir = locked.app_data_dir.join("profiles").join(&key.uuid);
      (proxy_opt, p_dir)
    };

    let root_meta_url = Url::parse("https://www.meta.com/").unwrap_or_else(|_| meta_home_url.clone());

    #[cfg(windows)]
    let has_win_cookies = self
      .read_windows_cookie_specs_fast(
        &app,
        &key,
        vec![
          "meta.com".to_string(),
          "www.meta.com".to_string(),
          "accountscenter.meta.com".to_string(),
        ],
        vec![contact_url.clone(), root_meta_url.clone()],
        true,
      )
      .await
      .is_ok_and(|specs| !specs.is_empty());
    #[cfg(not(windows))]
    let has_win_cookies = true;

    #[cfg(target_os = "macos")]
    {
      let hdr1 = platform::read_macos_cookies_for_url(&app, parsed_uuid, contact_url.clone())
        .await
        .map(|(h, _)| h)
        .unwrap_or_default();
      let hdr2 = if hdr1.trim().is_empty() {
        platform::read_macos_cookies_for_url(&app, parsed_uuid, root_meta_url.clone())
          .await
          .map(|(h, _)| h)
          .unwrap_or_default()
      } else {
        hdr1
      };
      if hdr2.trim().is_empty() {
        return;
      }
    }
    #[cfg(windows)]
    {
      if !has_win_cookies {
        return;
      }
    }
    #[cfg(not(windows))]
    let _ = (has_win_cookies, root_meta_url);

    let Some(window) = app.get_window("main") else {
      return;
    };
    let build_temp_wv = || {
      let instance_id = self.view_counter.fetch_add(1, Ordering::SeqCst);
      #[allow(unused_mut)]
      let mut builder = tauri::webview::WebviewBuilder::new(
        format!("meta-id-{instance_id}"),
        tauri::WebviewUrl::External("about:blank".parse().expect("valid blank url")),
      )
      .focused(false)
      .initialization_script(LOGIN_CAPTURE_INIT_JS.replace("__MAAM_AUTO_APPROVE_WATCHER__", ""))
      .on_navigation(|nav_url| {
        if nav_url.as_str() == "about:blank" {
          return true;
        }
        if nav_url.scheme() != "https" {
          return false;
        }
        nav_url
          .host_str()
          .map(|h| {
            let low = h.to_ascii_lowercase();
            low == "meta.com" || low.ends_with(".meta.com")
          })
          .unwrap_or(false)
      });

      #[cfg(target_os = "macos")]
      {
        let _ = &proxy;
        builder = builder
          .data_store_identifier(*parsed_uuid.as_bytes())
          .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
      }
      #[cfg(not(target_os = "macos"))]
      {
        builder = builder.data_directory(profile_dir.clone());
      }
      #[cfg(windows)]
      {
        builder = platform::with_windows_account_proxy(
          builder,
          proxy.as_ref(),
          &app.config().identifier,
        )?;
      }
      Ok::<_, String>(builder)
    };

    #[cfg(windows)]
    let temp_wv = {
      let mut created = None;
      for attempt in 0..3u8 {
        let Ok(builder) = build_temp_wv() else {
          return;
        };
        let (position, size) = Self::initial_hidden_child_rect(&window);
        match window.add_child(builder, position, size) {
          Ok(wv) => {
            created = Some(wv);
            break;
          }
          Err(err) if platform::windows_webview_options_in_use(&err) && attempt < 2 => {
            tokio::time::sleep(std::time::Duration::from_millis(180 * u64::from(attempt + 1))).await;
          }
          Err(_) => return,
        }
      }
      let Some(wv) = created else {
        return;
      };
      wv
    };
    #[cfg(not(windows))]
    let temp_wv = {
      let Ok(builder) = build_temp_wv() else {
        return;
      };
      let (position, size) = Self::initial_hidden_child_rect(&window);
      let Ok(wv) = window.add_child(builder, position, size) else {
        return;
      };
      wv
    };
    let _ = temp_wv.hide();

    let run_probe = async {
      if platform::verify_desktop_profile_binding(&temp_wv, parsed_uuid, &profile_dir)
        .await
        .is_err()
      {
        return;
      }
      if temp_wv.navigate(contact_url).is_err() {
        return;
      }
      let mut resolved_email: Option<String> = None;
      let mut fallback_display_name: Option<String> = None;
      let mut temp_probe = Arc::default();
      for attempt in 0..16 {
        if (attempt == 5 && temp_wv.navigate(personal_url.clone()).is_ok())
          || (attempt == 10 && temp_wv.navigate(meta_home_url.clone()).is_ok())
        {
          temp_probe = Arc::default();
        }
        tokio::time::sleep(std::time::Duration::from_millis(if attempt == 0 { 900 } else { 650 }))
          .await;
        let still_needed = {
          let locked = self.inner.lock().await;
          Self::is_view_instance_valid(&locked, &key, view_instance_id)
            && locked.store.accounts.iter().any(|a| {
              a.provider_id == key.provider_id
                && a.uuid == key.uuid
                && (a.auto_alias || a.alias == "已登录账号" || a.alias == "待登录账号")
            })
        };
        if !still_needed {
          break;
        }
        let Some(probe) = Self::eval_identity_probe(&temp_wv, Arc::downgrade(&temp_probe)).await else {
          continue;
        };
        if probe.logged_out {
          break;
        }
        if fallback_display_name.is_none() && is_usable_display_name(&probe.display_name) {
          fallback_display_name = Some(probe.display_name.trim().to_string());
        }
        if !probe.email.is_empty() {
          resolved_email = Some(probe.email);
          break;
        }
      }
      if let Some(best_identity) = resolved_email.or(fallback_display_name) {
        let _ = self
          .apply_detected_metadata(
            &app,
            key.clone(),
            view_instance_id,
            Some(best_identity),
            None,
            None,
            None,
            None,
            None,
          )
          .await;
      }
    };

    run_probe.await;
    let _ = temp_wv.close();
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn compute_identity_watcher_delay_ms(
    tick_count: u32,
    consecutive_auth_ticks: u32,
    is_active_slot: bool,
    has_confirmed_auth: bool,
  ) -> u64 {
    if tick_count < 6 {
      950
    } else if !is_active_slot {
      if has_confirmed_auth && consecutive_auth_ticks >= 2 {
        180_000
      } else {
        30_000
      }
    } else if has_confirmed_auth && consecutive_auth_ticks >= 4 {
      30_000
    } else if tick_count < 14 {
      10_000
    } else {
      25_000
    }
  }

  #[cfg(desktop)]
  pub(super) fn spawn_desktop_identity_watcher(
    self: &Arc<Self>,
    app: AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    probe_notify: Arc<tokio::sync::Notify>,
  ) {
    let mgr = Arc::clone(self);
    tauri::async_runtime::spawn(async move {
      let mut tick_count: u32 = 0;
      let mut consecutive_auth_ticks: u32 = 0;
      let mut consecutive_logged_out: u8 = 0;
      let mut consecutive_page_error: u8 = 0;
      let mut stale_session_reset_done = false;
      let mut has_confirmed_auth = false;
      let mut meta_center_probe_attempts: u8 = 0;
      let meta_center_probe_inflight = Arc::new(std::sync::atomic::AtomicBool::new(false));
      let mut popup_probe = (String::new(), Arc::default());
      let mut next_delay_ms: Option<u64> = None;
      let mut name_watch: Option<(String, std::sync::Weak<Mutex<()>>)> = None;
      loop {
        if let Some(delay_ms) = next_delay_ms.take() {
          if consecutive_logged_out == 1 || consecutive_page_error == 1 {
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
          } else {
            let due = tokio::time::sleep(std::time::Duration::from_millis(delay_ms));
            tokio::pin!(due);
            let watch = name_watch.take();
            loop {
              tokio::select! {
                _ = &mut due => break,
                _ = probe_notify.notified() => break,
                _ = tokio::time::sleep(std::time::Duration::from_millis(1500)),
                    if watch.is_some() && mgr.active_view_id.load(Ordering::SeqCst) == view_instance_id => {
                  let Some((label, gate)) = &watch else { break };
                  if gate.strong_count() == 0 || mgr.active_view_id.load(Ordering::SeqCst) != view_instance_id {
                    break;
                  }
                  let Some(view) = app.get_webview(label) else { break };
                  if Self::muse_name_changed(&view, gate).await {
                    break;
                  }
                }
              }
            }
          }
        }
        tick_count = tick_count.saturating_add(1);

        let watcher_target = {
          let locked = mgr.inner.lock().await;
          let account_exists = locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid);
          if !account_exists {
            None
          } else {
            let active_now = locked
              .active_slot
              .as_ref()
              .is_some_and(|s| s.account_key == key);
            locked.warm_pool.get(&key).and_then(|e| {
              if e.view_instance_id == view_instance_id && e.alive_flag.load(Ordering::SeqCst) {
                Some((e.webview_label.clone(), e.popup_label.clone(), active_now, Arc::downgrade(&e.identity_probe)))
              } else {
                None
              }
            })
          }
        };

        let Some((wv_label, popup_label, is_active_slot, probe_gate)) = watcher_target else {
          let mut locked = mgr.inner.lock().await;
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id {
              entry.watcher_running = false;
            }
          }
          break;
        };

        if let Some(p_label) = popup_label {
          if let Some(p_wv) = app.get_webview(&p_label) {
            if popup_probe.0 != p_label {
              popup_probe = (p_label.clone(), Arc::default());
            }
            if let Some(probe) = Self::eval_identity_probe(&p_wv, Arc::downgrade(&popup_probe.1)).await {
              let popup_hint = if !probe.email.is_empty() {
                Some(probe.email)
              } else if !probe.typed.is_empty() {
                Some(probe.typed)
              } else {
                None
              };
              if let Some(hint_val) = popup_hint {
                let mut locked = mgr.inner.lock().await;
                if let Some(entry) = locked.warm_pool.get_mut(&key) {
                  if entry.view_instance_id == view_instance_id && entry.popup_label.as_ref() == Some(&p_label) {
                    entry.captured_identity_hint = Some(hint_val);
                  }
                }
              }
            }
          }
        }

        let Some(main_wv) = app.get_webview(&wv_label) else {
          let mut locked = mgr.inner.lock().await;
          if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id {
              entry.watcher_running = false;
            }
          }
          break;
        };
        let Some(probe) = Self::eval_identity_probe(&main_wv, probe_gate.clone()).await else {
          next_delay_ms = Some(if tick_count < 6 { 800 } else { 6500 });
          continue;
        };

        if let Some(idx) = probe.pending_hotkey {
          let mgr_hotkey = Arc::clone(&mgr);
          let app_hotkey = app.clone();
          tauri::async_runtime::spawn(async move {
            let _ = mgr_hotkey.switch_account_by_index(&app_hotkey, idx).await;
          });
        }

        let (resolved_identity, soft_identity) = {
          let mut locked = mgr.inner.lock().await;
          let cookie_hint = locked.cookie_identity_hints.get(&key).cloned();
          let mut relayout = false;
          let identity = if let Some(entry) = locked.warm_pool.get_mut(&key) {
            if entry.view_instance_id == view_instance_id {
              let now = now_ms();
              relayout = (entry.reply_pending_until_ms > now) != probe.reply_pending;
              entry.reply_pending_until_ms = if probe.reply_pending { now + 45_000 } else { 0 };
              if !probe.typed.is_empty() {
                entry.captured_identity_hint = Some(probe.typed.clone());
              }
              if probe.is_auth {
                let usable_name = is_usable_display_name(&probe.display_name)
                  .then(|| probe.display_name.trim().to_string());
                let fallback_email = if !probe.email.is_empty() {
                  Some(probe.email)
                } else if entry.captured_identity_hint.is_some() {
                  entry.captured_identity_hint.clone()
                } else {
                  cookie_hint
                };
                let strong = usable_name.or(fallback_email);
                let soft = if strong.is_none() {
                  if !probe.display_name.is_empty() {
                    Some(probe.display_name)
                  } else if consecutive_auth_ticks >= 3 {
                    Some("已登录账号".to_string())
                  } else {
                    None
                  }
                } else {
                  None
                };
                (strong, soft)
              } else {
                (None, None)
              }
            } else {
              (None, None)
            }
          } else {
            (None, None)
          };
          if relayout {
            Self::apply_desktop_layout_locked(&app, &locked);
          }
          identity
        };

        if probe.is_auth {
          if is_active_slot && key.provider_id.is_muse() {
            name_watch = Some((wv_label, probe_gate));
          }
          has_confirmed_auth = true;
          consecutive_auth_ticks = consecutive_auth_ticks.saturating_add(1);
          consecutive_logged_out = 0;
          consecutive_page_error = 0;
          stale_session_reset_done = false;
          if key.provider_id.is_muse()
            && resolved_identity.is_none()
            && !meta_center_probe_inflight.load(Ordering::Acquire)
            && (meta_center_probe_attempts == 0
              || (meta_center_probe_attempts == 1 && consecutive_auth_ticks >= 3))
          {
            let needs_meta_probe = {
              let locked = mgr.inner.lock().await;
              locked.store.accounts.iter().any(|a| {
                a.provider_id == key.provider_id
                  && a.uuid == key.uuid
                  && (a.auto_alias || a.alias == "已登录账号" || a.alias == "待登录账号")
              })
            };
            if needs_meta_probe
              && meta_center_probe_inflight
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
              meta_center_probe_attempts = meta_center_probe_attempts.saturating_add(1);
              let mgr_meta = Arc::clone(&mgr);
              let app_meta = app.clone();
              let key_meta = key.clone();
              let inflight_flag = Arc::clone(&meta_center_probe_inflight);
              tauri::async_runtime::spawn(async move {
                mgr_meta
                  .probe_meta_account_center_email(app_meta, key_meta, view_instance_id)
                  .await;
                inflight_flag.store(false, Ordering::Release);
              });
            }
          }
          let (just_authenticated, needs_cookie_check) = mgr
            .apply_detected_metadata(
              &app,
              key.clone(),
              view_instance_id,
              resolved_identity,
              soft_identity,
              if probe.avatar.is_empty() {
                None
              } else {
                Some(probe.avatar)
              },
              if probe.quota_text.is_empty() {
                None
              } else {
                Some(probe.quota_text)
              },
              probe.quota_pct,
              probe.quota_detail,
            )
            .await;
          if !probe.agent_name.is_empty() {
            mgr
              .apply_detected_agent_name(&app, key.clone(), view_instance_id, &probe.agent_name)
              .await;
          }
          if just_authenticated || needs_cookie_check {
            let mgr_cookie = Arc::clone(&mgr);
            let app_cookie = app.clone();
            let key_cookie = key.clone();
            tauri::async_runtime::spawn(async move {
              mgr_cookie
                .refresh_account_cookie_expiry(&app_cookie, key_cookie, just_authenticated)
                .await;
            });
          }
          next_delay_ms = Some(Self::compute_identity_watcher_delay_ms(
            tick_count,
            consecutive_auth_ticks,
            is_active_slot,
            has_confirmed_auth,
          ).min(if probe.reply_pending { 12_000 } else { u64::MAX }));
        } else if probe.logged_out {
          consecutive_auth_ticks = 0;
          meta_center_probe_attempts = 0;
          consecutive_page_error = 0;
          consecutive_logged_out = consecutive_logged_out.saturating_add(1);
          if consecutive_logged_out >= 2 {
            let can_attempt_heal = has_confirmed_auth || {
              let locked = mgr.inner.lock().await;
              locked
                .store
                .accounts
                .iter()
                .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.auth_state == AuthState::Authenticated)
            };
            if can_attempt_heal && mgr.try_self_heal_logged_out_account(&app, &key).await {
              consecutive_logged_out = 0;
              if let Some(spec_heal) = resolve_provider(&key.provider_id) {
                if let Ok(u) = Url::parse(&spec_heal.info.entry_url) {
                  let _ = main_wv.navigate(u);
                }
              }
              next_delay_ms = Some(2500);
              continue;
            }
            mgr
              .apply_logged_out_state(&app, key.clone(), view_instance_id)
              .await;
            if probe.stale_session
              && !stale_session_reset_done
              && has_confirmed_auth
              && probe.typed.is_empty()
            {
              stale_session_reset_done = true;
              if key.provider_id.is_muse() {
                if let Ok(u) = Url::parse("https://muse.ai/api/logout") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_hark() {
                if let Ok(u) = Url::parse("https://app.hark.com/login") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_cue() {
                if let Ok(u) = Url::parse("https://cue.im/login?from=desktop&type=signIn&desktopAgents=1&redirectUrl=https%3A%2F%2Fcue.im%2Flogin-success%3FdesktopAgents%3D1%26agentsScheme%3Dcue") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_xiaodou() {
                if let Ok(u) = Url::parse("https://www.doubao.com/") {
                  let _ = main_wv.navigate(u);
                }
              } else if key.provider_id.is_dot() {
                if let Ok(u) = Url::parse("https://chatgpt.com/dots") {
                  let _ = main_wv.navigate(u);
                }
              }
            }
            has_confirmed_auth = false;
            next_delay_ms = Some(Self::compute_identity_watcher_delay_ms(
              tick_count,
              consecutive_auth_ticks,
              is_active_slot,
              has_confirmed_auth,
            ));
          } else {
            next_delay_ms = Some(300);
          }
        } else if !probe.page_error.is_empty() {
          consecutive_auth_ticks = 0;
          consecutive_logged_out = 0;
          consecutive_page_error = consecutive_page_error.saturating_add(1);
          if consecutive_page_error >= 2 {
            mgr
              .record_page_error_diag(&key, &probe.page_error, &probe.page_diag)
              .await;
            mgr
              .apply_page_error_state(&app, key.clone(), view_instance_id, probe.page_error)
              .await;
            next_delay_ms = Some(Self::compute_identity_watcher_delay_ms(
              tick_count,
              consecutive_auth_ticks,
              is_active_slot,
              has_confirmed_auth,
            ));
          } else {
            next_delay_ms = Some(400);
          }
        } else {
          consecutive_auth_ticks = 0;
          consecutive_logged_out = 0;
          consecutive_page_error = 0;
          next_delay_ms = Some(if tick_count < 6 {
            500
          } else {
            Self::compute_identity_watcher_delay_ms(
              tick_count,
              consecutive_auth_ticks,
              is_active_slot,
              has_confirmed_auth,
            )
          });
        }
      }
    });
  }

  #[cfg(desktop)]
  pub(super) fn identity_probe_channel(
    gate: &std::sync::Weak<Mutex<()>>,
  ) -> Option<(tokio::sync::oneshot::Receiver<String>, impl Fn(String) + Send + 'static)> {
    // Dropping the receiver on timeout doesn't cancel WebKit's queued script.
    // Keep the permit with its callback so a watcher and a refresh cannot pile up.
    let permit = gate.upgrade()?.try_lock_owned().ok()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let pending = std::sync::Mutex::new(Some((tx, permit)));
    Some((rx, move |raw| {
      if let Some((sender, permit)) = pending.lock().unwrap_or_else(|e| e.into_inner()).take() {
        drop(permit);
        let _ = sender.send(raw);
      }
    }))
  }

  #[cfg(desktop)]
  async fn muse_name_changed(webview: &tauri::Webview, gate: &std::sync::Weak<Mutex<()>>) -> bool {
    // Use the same one-in-flight limit as a full probe. A positive signal only
    // wakes that probe, which still checks authentication and the view instance.
    let Some((rx, callback)) = Self::identity_probe_channel(gate) else { return false };
    let js = "Boolean(!document.hidden && window.__maamMuseNameChanged?.())";
    if webview.eval_with_callback(js, callback).is_err() {
      return false;
    }
    matches!(
      tokio::time::timeout(std::time::Duration::from_millis(500), rx).await,
      Ok(Ok(raw)) if raw == "true" && gate.strong_count() != 0
    )
  }

  #[cfg(desktop)]
  async fn eval_identity_probe(
    webview: &tauri::Webview,
    gate: std::sync::Weak<Mutex<()>>,
  ) -> Option<DesktopProbeResult> {
    let (rx, callback) = Self::identity_probe_channel(&gate)?;
    webview.eval_with_callback(IDENTITY_PROBE_JS, callback).ok()?;

    let raw = tokio::time::timeout(std::time::Duration::from_millis(1200), rx)
      .await
      .ok()?
      .ok()?;
    gate.upgrade()?;

    let inner_json = serde_json::from_str::<String>(&raw).ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&inner_json).ok()?;
    let is_auth = val.get("auth").and_then(|v| v.as_bool()).unwrap_or(false);
    let logged_out = val.get("loggedOut").and_then(|v| v.as_bool()).unwrap_or(false);
    let stale_session = val.get("staleSession").and_then(|v| v.as_bool()).unwrap_or(false);
    let page_error = val
      .get("pageError")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let page_diag = val
      .get("pageDiag")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let typed = val
      .get("typed")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let email = val
      .get("email")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let display_name = val
      .get("displayName")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let agent_name = val
      .get("agentName")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let avatar = val
      .get("avatar")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let quota_text = val
      .get("quotaText")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .to_string();
    let quota_pct = val
      .get("quotaPct")
      .and_then(|v| v.as_u64())
      .map(|n| n.min(100) as u8);
    let quota_detail = val
      .get("quotaDetail")
      .filter(|v| !v.is_null())
      .and_then(|v| serde_json::from_value::<QuotaDetail>(v.clone()).ok())
      .filter(|d| !d.plan_label.trim().is_empty() || !d.plan_value.trim().is_empty());
    let pending_hotkey = val
      .get("pendingHotkey")
      .and_then(|v| v.as_u64())
      .map(|n| n as u8);

    Some(DesktopProbeResult {
      reply_pending: val["replyPending"].as_bool().unwrap_or(false),
      is_auth,
      logged_out,
      stale_session,
      page_error,
      page_diag,
      typed,
      email,
      display_name,
      agent_name,
      avatar,
      quota_text,
      quota_pct,
      quota_detail,
      pending_hotkey,
    })
  }

  pub(super) fn is_view_instance_valid(locked: &InnerState, key: &AccountKey, view_instance_id: u64) -> bool {
    if locked.store.profile_cleanup_pending(key) {
      return false;
    }
    if view_instance_id == 0
      && (key.provider_id.is_cue()
        || key.provider_id.is_hark()
        || key.provider_id.is_muse()
        || key.provider_id.is_xiaodou()
        || key.provider_id.is_dot())
    {
      return true;
    }
    #[cfg(desktop)]
    {
      locked
        .warm_pool
        .get(key)
        .map(|e| e.view_instance_id == view_instance_id)
        .unwrap_or(false)
    }
    #[cfg(not(desktop))]
    {
      locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key == *key && s.view_instance_id == view_instance_id)
        .unwrap_or(false)
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn apply_page_error_state_locked(
    locked: &mut InnerState,
    key: AccountKey,
    view_instance_id: u64,
    message: &str,
  ) -> Option<ManagerSnapshot> {
    let trimmed = message.trim().to_string();
    if trimmed.is_empty() || !Self::is_view_instance_valid(locked, &key, view_instance_id) {
      return None;
    }
    if !locked
      .store
      .accounts
      .iter()
      .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
    {
      return None;
    }
    if locked.account_page_errors.get(&key) == Some(&trimmed) {
      return None;
    }
    locked.account_page_errors.insert(key, trimmed);
    Some(Self::snapshot_from_locked(locked))
  }

  #[cfg(desktop)]
  pub(super) async fn record_page_error_diag(&self, key: &AccountKey, error: &str, diag: &str) {
    use std::io::Write;
    let path = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.join("page_error_diag.log")
    };
    let ts = now_ms();
    let line = format!(
      "ts={ts} provider={} uuid={} error={} diag={}\n",
      key.provider_id.as_str(),
      key.uuid,
      error,
      diag
    );
    if let Ok(existing) = std::fs::read_to_string(&path) {
      if existing.len() > 256 * 1024 {
        let _ = std::fs::write(&path, line.as_bytes());
        return;
      }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
      let _ = f.write_all(line.as_bytes());
    }
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) async fn apply_page_error_state(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    message: String,
  ) {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      Self::apply_page_error_state_locked(&mut locked, key, view_instance_id, &message)
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub(super) fn apply_logged_out_state_locked(
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
  ) -> Option<ManagerSnapshot> {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return None;
    }

    #[cfg(desktop)]
    locked.cookie_checked_at.remove(key);
    locked.cookie_identity_hints.remove(key);
    let cleared_err = locked.account_page_errors.remove(key).is_some();

    let target = locked
      .store
      .accounts
      .iter_mut()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)?;

    let revert_placeholder = target.auto_alias && target.alias == "已登录账号";
    let store_changed = revert_placeholder
      || !(target.auth_state == AuthState::LoggedOut
        && target.quota_detail.is_none()
        && target.quota_text.is_none()
        && target.quota_percent.is_none()
        && target.cookie_expires_at_ms.is_none()
        && !target.cookie_session_only);

    if !store_changed && !cleared_err {
      return None;
    }

    if store_changed {
      target.auth_state = AuthState::LoggedOut;
      if revert_placeholder {
        target.alias = "待登录账号".to_string();
      }
      target.quota_detail = None;
      target.quota_text = None;
      target.quota_percent = None;
      target.cookie_expires_at_ms = None;
      target.cookie_session_only = false;
    }

    Some(Self::snapshot_from_locked(locked))
  }

  pub(super) async fn apply_logged_out_state(
    &self,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
  ) {
    if key.provider_id.is_cue() {
      self.stop_cue_realtime_listener(&key.uuid);
    }
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      Self::apply_logged_out_state_locked(&mut locked, &key, view_instance_id)
    };

    if let Some(snap) = snap_opt {
      self.schedule_debounced_store_save();
      self.emit_snapshot(app, &snap);
      self.check_and_alert_account_health(app, &key).await;
    }
  }

  #[cfg(desktop)]
  #[allow(dead_code)]
  pub(super) async fn apply_cookie_expiry_summary(
    &self,
    app: &AppHandle,
    key: &AccountKey,
    summary: platform::CookieExpirySummary,
  ) {
    let checked_at = now_ms();
    let patch_opt = {
      let mut locked = self.inner.lock().await;
      let Some(idx) = locked
        .store
        .accounts
        .iter()
        .position(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
      else {
        return;
      };
      if locked.store.accounts[idx].auth_state == AuthState::LoggedOut {
        return;
      }
      if summary.expires_at_ms.is_some() || summary.session_only {
        locked.cookie_checked_at.insert(key.clone(), checked_at);
      }
      let target = &mut locked.store.accounts[idx];
      if target.cookie_expires_at_ms == summary.expires_at_ms
        && target.cookie_session_only == summary.session_only
      {
        return;
      }
      // 很多网站每次请求都会把到期时间往后顺延一点，这种变化不必立刻写盘。
      let only_moved = target.cookie_expires_at_ms.is_some()
        && summary.expires_at_ms.is_some()
        && target.cookie_session_only == summary.session_only;
      target.cookie_expires_at_ms = summary.expires_at_ms;
      target.cookie_session_only = summary.session_only;
      if only_moved {
        self.schedule_lazy_store_save();
      } else {
        self.schedule_debounced_store_save();
      }
      Self::build_account_meta_patch_locked(&locked, key)
    };

    if let Some(patch) = patch_opt {
      self.emit_account_meta_patch(app, &patch);
      self.check_and_alert_account_health(app, key).await;
    }
  }

  #[cfg(desktop)]
  #[allow(dead_code)]
  pub(super) async fn refresh_account_cookie_expiry(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    force: bool,
  ) {
    const COOKIE_CHECK_COOLDOWN_MS: u64 = 10 * 60 * 1000;
    let now = now_ms();

    #[cfg(not(any(target_os = "macos", windows)))]
    {
      let _ = (app, key, force, now, COOKIE_CHECK_COOLDOWN_MS);
      return;
    }

    #[cfg(any(target_os = "macos", windows))]
    {
      let url_opt = {
        let locked = self.inner.lock().await;
        let Some(account) = locked
          .store
          .accounts
          .iter()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        else {
          return;
        };
        if account.auth_state == AuthState::LoggedOut {
          return;
        }
        if !force {
          if let Some(&last_checked) = locked.cookie_checked_at.get(&key) {
            if now.saturating_sub(last_checked) < COOKIE_CHECK_COOLDOWN_MS {
              return;
            }
          }
        }
        let Some(spec) = resolve_provider(&key.provider_id) else {
          return;
        };
        if !spec.info.enabled {
          return;
        }
        let Ok(url) = Url::parse(&spec.info.entry_url) else {
          return;
        };

        #[cfg(target_os = "macos")]
        let platform_target = Uuid::parse_str(&key.uuid).ok().map(|uuid| (url, uuid));

        #[cfg(windows)]
        let platform_target = locked
          .warm_pool
          .get(&key)
          .and_then(|entry| app.get_webview(&entry.webview_label))
          .map(|webview| (url, webview));

        platform_target
      };

      let Some((url, handle)) = url_opt else {
        return;
      };

      #[cfg(target_os = "macos")]
      let summary_res = platform::read_macos_cookies_for_url(app, handle, url)
        .await
        .map(|(_, summary)| summary);

      #[cfg(windows)]
      let summary_res = Self::read_windows_webview_cookies(handle, url)
        .await
        .map(|(_, summary)| summary);

      if let Ok(summary) = summary_res {
        self.apply_cookie_expiry_summary(app, &key, summary).await;
        self.backup_account_cookies_to_vault(app, key, force).await;
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) fn apply_detected_metadata_locked(
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
    identity_opt: Option<String>,
    soft_identity_opt: Option<String>,
    avatar_opt: Option<String>,
    quota_text_opt: Option<String>,
    quota_pct_opt: Option<u8>,
    quota_detail_opt: Option<QuotaDetail>,
  ) -> (Option<AccountMetaPatchEvent>, bool, bool, Option<String>, bool, bool) {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return (None, false, false, None, false, false);
    }

    let cleared_err = locked.account_page_errors.remove(key).is_some();
    let suppressed_by_recent_sync = locked
      .recent_synced_cookie_keys
      .remove(key)
      .is_some_and(|ts| now_ms().saturating_sub(ts) <= 60_000);

    let Some(target) = locked
      .store
      .accounts
      .iter_mut()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
    else {
      return (None, false, false, None, false, false);
    };

    let mut changed = false;
    // 只有下面两种变化时不必立刻写盘：头像换了一帧，或额度数值没变、只是又确认了一次。
    let mut volatile_changed = false;
    let mut became_authenticated = false;
    let mut alias_updated = None;

    if target.auth_state != AuthState::Authenticated {
      target.auth_state = AuthState::Authenticated;
      if !suppressed_by_recent_sync || target.auth_updated_at_ms == 0 {
        target.auth_updated_at_ms = now_ms();
      }
      became_authenticated = true;
      changed = true;
    }
    let should_push_auth = became_authenticated && !suppressed_by_recent_sync;

    let is_placeholder_alias = target.alias == "已登录账号" || target.alias == "待登录账号";
    if target.auto_alias || is_placeholder_alias {
      let has_detected_agent_name = target
        .agent_name
        .as_deref()
        .is_some_and(|n| !n.is_empty() && target.alias == n);
      if !has_detected_agent_name {
        let usable = |name: &String| !key.provider_id.is_muse() || !Self::is_muse_ui_label(name);
        if let Some(raw_id) = identity_opt.filter(usable) {
          let cleaned = raw_id.trim();
          if !cleaned.is_empty() && cleaned.len() <= 80 {
            if target.alias != cleaned {
              target.alias = cleaned.to_string();
              alias_updated = Some(cleaned.to_string());
              changed = true;
            }
            // Muse often reports the user's profile before the companion mounts.
            // Keep that fallback replaceable, just like a placeholder.
            let follow_name = key.provider_id.is_muse() && !cleaned.contains('@');
            if target.auto_alias != follow_name {
              target.auto_alias = follow_name;
              changed = true;
            }
          }
        } else if let Some(raw_soft) = soft_identity_opt.filter(usable) {
          let cleaned = raw_soft.trim();
          if !cleaned.is_empty() && cleaned.len() <= 80 {
            let should_apply_soft = target.alias == "待登录账号"
              || (cleaned != "已登录账号" && target.alias != cleaned);
            if should_apply_soft {
              target.alias = cleaned.to_string();
              alias_updated = Some(cleaned.to_string());
              changed = true;
            }
          }
        }
      }
    }

    if let Some(av) = avatar_opt {
      if av.starts_with("data:image/") && av.len() < 480_000 && target.avatar_url.as_ref() != Some(&av) {
        // Muse 的头像是动画，每次打开网页截到的画面都不同。
        if target.avatar_url.replace(av).is_some() {
          volatile_changed = true;
        } else {
          changed = true;
        }
      }
    }

    // A cached document can report again after a newer provider response.
    // Treat its text, percent and detail as one sample.
    let now = now_ms();
    let last_seen = target.quota_detail.as_ref()
      .and_then(|previous| previous.observed_at_ms)
      .filter(|&t| t > 0 && t <= now + 5_000);
    let mut accept_quota = last_seen.is_none();
    if let Some(mut detail) = quota_detail_opt {
      detail.observed_at_ms = detail.observed_at_ms.filter(|&t| t > 0 && t <= now + 5_000);
      if let (Some(previous), Some(last)) = (&target.quota_detail, last_seen) {
        accept_quota = detail.observed_at_ms.is_some_and(|t| t >= last);
        if accept_quota && detail.observed_at_ms.is_some_and(|t| t < last + 60_000) {
          let observed = detail.observed_at_ms.replace(last);
          if detail != *previous {
            detail.observed_at_ms = observed;
          }
        }
      }
      if accept_quota && target.quota_detail.as_ref() != Some(&detail) {
        let only_time_changed = target.quota_detail.as_ref().is_some_and(|previous| {
          QuotaDetail { observed_at_ms: previous.observed_at_ms, ..detail.clone() } == *previous
        });
        target.quota_detail = Some(detail);
        if only_time_changed {
          volatile_changed = true;
        } else {
          changed = true;
        }
      }
    }

    if let Some(qt) = quota_text_opt.filter(|_| accept_quota) {
      let cleaned_qt = qt.trim();
      if !cleaned_qt.is_empty() && cleaned_qt.len() <= 60 {
        let is_placeholder = cleaned_qt == "额度充足" || cleaned_qt == "正在同步额度…";
        let should_overwrite = match (&target.quota_text, is_placeholder) {
          (Some(existing), true) if existing != "额度充足" && existing != "正在同步额度…" => false,
          (Some(existing), _) if existing == cleaned_qt && target.quota_percent == quota_pct_opt => false,
          _ => true,
        };
        if should_overwrite {
          target.quota_text = Some(cleaned_qt.to_string());
          target.quota_percent = quota_pct_opt;
          changed = true;
        }
      }
    }

    let needs_cookie_check =
      became_authenticated || (target.cookie_expires_at_ms.is_none() && !target.cookie_session_only);
    let display_name = Self::account_display_name(target).to_string();

    // A routine quota or profile refresh only needs the changed account. Cloning
    // all conversations here would hold the manager lock for the entire history.
    let patch_opt = if changed || volatile_changed || cleared_err {
      Self::build_account_meta_patch_locked(locked, key)
    } else {
      None
    };

    let fg_title = if patch_opt.is_some() {
      alias_updated.and_then(|_| {
        let is_fg = locked
          .active_slot
          .as_ref()
          .map(|s| s.committed && &s.account_key == key)
          .unwrap_or(false);
        if is_fg {
          let short_name = resolve_provider(&key.provider_id)
            .map(|s| s.info.short_name)
            .unwrap_or_else(|| key.provider_id.as_str().to_string());
          Some(format!("{short_name} · {display_name}"))
        } else {
          None
        }
      })
    } else {
      None
    };

    (
      patch_opt,
      became_authenticated,
      needs_cookie_check,
      fg_title,
      should_push_auth,
      changed,
    )
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn apply_detected_metadata(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    identity_opt: Option<String>,
    soft_identity_opt: Option<String>,
    avatar_opt: Option<String>,
    quota_text_opt: Option<String>,
    quota_pct_opt: Option<u8>,
    quota_detail_opt: Option<QuotaDetail>,
  ) -> (bool, bool) {
    let (patch_opt, became_authenticated, needs_cookie_check, fg_title, should_push_auth, save_now) = {
      let mut locked = self.inner.lock().await;
      Self::apply_detected_metadata_locked(
        &mut locked,
        &key,
        view_instance_id,
        identity_opt,
        soft_identity_opt,
        avatar_opt,
        quota_text_opt,
        quota_pct_opt,
        quota_detail_opt,
      )
    };

    let Some(patch) = patch_opt else {
      return (became_authenticated, needs_cookie_check);
    };
    if save_now {
      self.schedule_debounced_store_save();
    } else {
      self.schedule_lazy_store_save();
    }
    // Publish before waiting on the mobile title update, which may outlive a newer quota change.
    if !became_authenticated {
      self.emit_account_meta_patch(app, &patch);
    }
    if let Some(title) = fg_title {
      #[cfg(desktop)]
      if let Some(main_win) = app.get_window("main") {
        let _ = main_win.set_title(&title);
      }
      #[cfg(mobile)]
      {
        let seq_opt = {
          let locked = self.inner.lock().await;
          locked
            .active_slot
            .as_ref()
            .filter(|s| {
              s.account_key == key
                && (view_instance_id == 0 || s.view_instance_id == view_instance_id)
            })
            .map(|s| s.switch_seq)
        };
        if let Some(seq) = seq_opt {
          let _ = crate::platform::mobile::update_account_title(app, seq, &title).await;
        }
      }
    }

    if became_authenticated {
      if key.provider_id.is_muse() {
        #[cfg(desktop)]
        {
          let should_resync = {
            let locked = self.inner.lock().await;
            locked.store.settings.muse_browser_plugin.enabled
          };
          if should_resync {
            let mgr_plugin = Arc::clone(self);
            let app_plugin = app.clone();
            tauri::async_runtime::spawn(async move {
              mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
            });
          }
        }
      }
      if key.provider_id.is_hark() {
        #[cfg(desktop)]
        {
          let mut locked = self.inner.lock().await;
          if locked.hark_browser_waiting_uuid.as_deref() == Some(key.uuid.as_str()) {
            locked.hark_browser_waiting_uuid = None;
            Self::apply_desktop_layout_locked(app, &locked);
          }
        }
      }
      if key.provider_id.is_cue() && view_instance_id > 0 {
        #[cfg(desktop)]
        {
          let mut locked = self.inner.lock().await;
          if let Some(entry) = locked.warm_pool.remove(&key) {
            Self::close_warm_entry(app, entry);
          }
          Self::apply_desktop_layout_locked(app, &locked);
        }
        #[cfg(mobile)]
        {
          let seq_opt = {
            let locked = self.inner.lock().await;
            locked
              .active_slot
              .as_ref()
              .filter(|s| {
                s.account_key == key
                  && (view_instance_id == 0 || s.view_instance_id == view_instance_id)
              })
              .map(|s| s.switch_seq)
          };
          if let Some(next_seq) = seq_opt {
            let _ = crate::platform::mobile::close_active_session(app, next_seq).await;
          }
        }
      }
      if key.provider_id.is_xiaodou() && view_instance_id > 0 {
        let should_close = {
          let locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.lightweight_chat)
        };
        if should_close {
          #[cfg(desktop)]
          {
            let mut locked = self.inner.lock().await;
            if let Some(entry) = locked.warm_pool.remove(&key) {
              Self::close_warm_entry(app, entry);
            }
            Self::apply_desktop_layout_locked(app, &locked);
          }
          #[cfg(mobile)]
          {
            let seq_opt = {
              let locked = self.inner.lock().await;
              locked
                .active_slot
                .as_ref()
                .filter(|s| s.account_key == key && s.view_instance_id == view_instance_id)
                .map(|s| s.switch_seq)
            };
            if let Some(next_seq) = seq_opt {
              let _ = crate::platform::mobile::close_active_session(app, next_seq).await;
            }
          }
        }
        let mgr_xd = Arc::clone(self);
        let app_xd = app.clone();
        let key_xd = key.clone();
        tauri::async_runtime::spawn(async move {
          let proxy_res = {
            let locked = mgr_xd.inner.lock().await;
            locked
              .store
              .accounts
              .iter()
              .find(|a| a.provider_id == key_xd.provider_id && a.uuid == key_xd.uuid)
              .map(|acc| Self::resolve_account_effective_proxy_strict(&locked.store, acc))
          };
          let Ok(proxy_url) = proxy_res.unwrap_or(Ok(None)) else {
            return;
          };
          if let Ok(cookie_header) = mgr_xd.read_protocol_cookie_header_for_key(&app_xd, &key_xd).await {
            if let crate::protocol_client::ProtocolOutcome::Ok(st) =
              crate::protocol_xiaodou::fetch_account_status(proxy_url.as_ref(), &cookie_header).await
            {
              let resolved_id = st.name.or(st.mobile);
              let snap_opt = {
                let mut locked = mgr_xd.inner.lock().await;
                Self::apply_detected_metadata_locked(
                  &mut locked,
                  &key_xd,
                  0,
                  resolved_id,
                  None,
                  st.avatar_url,
                  st.quota_text,
                  st.quota_percent,
                  st.quota_detail,
                )
                .0
                .map(|_| Self::snapshot_from_locked(&locked))
              };
              if let Some(snap) = snap_opt {
                mgr_xd.schedule_debounced_store_save();
                mgr_xd.emit_snapshot(&app_xd, &snap);
              }
            }
          }
        });
      }
      if should_push_auth {
        self.mark_store_dirty();
        self.schedule_auth_cloud_push(app);
      }
      let snap = {
        let locked = self.inner.lock().await;
        Self::snapshot_from_locked(&locked)
      };
      self.emit_snapshot(app, &snap);
    }
    self.check_and_alert_account_health(app, &key).await;

    (became_authenticated, needs_cookie_check)
  }

  pub(super) fn is_muse_chat_label(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    let lower = lower.rsplit_once('·')
      .map(|(_, label)| label.trim())
      .filter(|label| label.starts_with(['(', '（']))
      .unwrap_or(&lower);
    ["聊天", "chats", "chat"].iter().any(|label| {
      let Some(rest) = lower.strip_prefix(label).or_else(|| lower.strip_suffix(label)) else {
        return false;
      };
      let rest = rest.trim();
      if rest.is_empty() {
        return true;
      }
      let Some(count) = rest.strip_prefix(['(', '（']).and_then(|s| s.strip_suffix([')', '）'])) else {
        return false;
      };
      let digits = count.trim().trim_end_matches('+');
      !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())
    })
  }

  pub(super) fn is_agent_name_noise(provider: &ProviderId, name: &str) -> bool {
    Self::is_task_like_agent_name(name) || (provider.is_muse() && Self::is_muse_ui_label(name))
  }

  // Older versions copied detected names into the alias, sometimes without
  // setting auto_alias. Leave an independent note alone even if it says "Feed".
  pub(super) fn is_stale_muse_alias(account: &AccountRecord) -> bool {
    account.provider_id.is_muse()
      && (account.auto_alias || account.agent_name.as_deref().map(str::trim) == Some(account.alias.trim()))
      && Self::is_agent_name_noise(&account.provider_id, &account.alias)
  }

  // Some layouts join the avatar name and its status.
  // Only the page reader can separate them reliably. Never store the joined label.
  pub(super) fn is_muse_ui_label(raw: &str) -> bool {
    if Self::is_muse_chat_label(raw) {
      return true;
    }
    let lower = raw.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    let text = lower.trim_end_matches(['…', '.']).trim_end();
    if matches!(text, "muse" | "动态" | "feed" | "文档" | "documents" | "通话" | "邀请" | "批准记录"
      | "call" | "invite" | "approval history" | "approval log" | "approval records") {
      return true;
    }
    [
      "正在预热", "预热中", "正在连接", "连接中", "正在重连", "重连中", "正在启动", "启动中",
      "正在初始化", "初始化中", "正在唤醒", "唤醒中", "空闲中", "空闲", "已连接", "已断开",
      "工作中", "思考中", "已休眠", "休眠中", "待命", "在线", "忙碌", "正在思考", "正在工作",
      "warming up", "connecting", "reconnecting", "initializing", "starting up", "waking up",
      "idle", "connected", "working", "thinking", "sleeping", "busy",
    ].iter().any(|status| text.strip_suffix(status).is_some_and(|prefix| {
      prefix.is_empty() || prefix == "muse" || prefix.ends_with([' ', '·', '•']) || status.starts_with("正在")
    }))
  }

  pub(super) fn is_task_like_agent_name(raw: &str) -> bool {
    let clean = raw.trim();
    if clean.is_empty() {
      return false;
    }
    if clean.chars().count() > 20
      || clean.chars().any(|c| {
        matches!(
          c,
          '，' | '。' | '！' | '？' | '：' | '；' | '、' | ',' | '.' | '!' | '?' | ':' | ';' | '\n' | '\r'
        )
      })
    {
      return true;
    }
    let lower = clean.to_ascii_lowercase();
    if matches!(
      lower.as_str(),
      "账号"
        | "账户"
        | "账号详情"
        | "账户详情"
        | "详情"
        | "详细信息"
        | "个人资料"
        | "我的账号"
        | "设置"
        | "使用情况"
        | "用量"
        | "额度"
        | "账单"
        | "订阅"
        | "套餐"
        | "免费版"
        | "专业版"
        | "高级版"
        | "已连接"
        | "未连接"
        | "扩展"
        | "扩展程序"
        | "浏览器"
        | "集成"
        | "chrome"
        | "google"
        | "muse"
        | "muse for chrome"
        | "download muse for chrome"
        | "account"
        | "account details"
        | "details"
        | "profile"
        | "settings"
        | "billing"
        | "usage"
        | "integrations"
        | "connections"
        | "extensions"
        | "browser"
        | "free"
        | "pro"
        | "plus"
        | "connected"
        | "online"
        | "offline"
        | "active"
        | "default"
        | "general"
        | "loading"
        | "unknown"
        | "warming"
        | "warming up"
        | "waking"
        | "waking up"
        | "awakening"
        | "starting"
        | "starting up"
        | "initializing"
        | "booting"
        | "connecting"
        | "reconnecting"
        | "disconnecting"
        | "disconnected"
        | "thinking"
        | "working"
        | "searching"
        | "researching"
        | "typing"
        | "replying"
        | "responding"
        | "generating"
        | "processing"
        | "preparing"
        | "sending"
        | "syncing"
        | "refreshing"
        | "waiting"
        | "running"
        | "executing"
        | "analyzing"
        | "reading"
        | "idle"
        | "busy"
        | "sleeping"
        | "asleep"
        | "ready"
        | "unavailable"
        | "error"
        | "failed"
        | "retry"
        | "retrying"
        | "已断开"
        | "断开连接"
        | "在线"
        | "离线"
        | "已离线"
        | "连接中"
        | "已休眠"
        | "休眠"
        | "空闲"
        | "待命"
        | "忙碌"
        | "未就绪"
        | "已就绪"
        | "已阅读"
        | "发送失败"
        | "连接失败"
        | "连接超时"
        | "网络异常"
        | "预热"
        | "预热中"
        | "启动"
        | "启动中"
        | "重连"
        | "重连中"
        | "思考中"
        | "工作中"
        | "加载中"
        | "初始化中"
        | "唤醒中"
    ) {
      return true;
    }
    if clean.starts_with("正在")
      || clean.starts_with("努力")
      || clean.starts_with("仍在")
      || clean.starts_with("即将")
      || clean.starts_with("准备")
      || clean.starts_with("开始")
      || clean.starts_with("重新")
    {
      return true;
    }
    if let Some(stem) = clean.strip_suffix('中') {
      if matches!(
        stem,
        "预热"
          | "连接"
          | "重连"
          | "启动"
          | "初始化"
          | "唤醒"
          | "加载"
          | "思考"
          | "工作"
          | "搜索"
          | "检索"
          | "回复"
          | "输入"
          | "生成"
          | "处理"
          | "准备"
          | "发送"
          | "待命"
          | "空闲"
          | "休眠"
          | "同步"
          | "刷新"
          | "等待"
          | "执行"
          | "运行"
          | "分析"
          | "读取"
          | "解析"
          | "查询"
      ) {
        return true;
      }
    }
    clean.starts_with("每天")
      || clean.starts_with("每周")
      || clean.starts_with("每月")
      || clean.starts_with("定时")
      || clean.starts_with("提醒")
      || clean.contains("预定任务")
      || clean.contains("智能体功能导览")
      || clean.contains("查看所有")
      || clean.contains("账号详情")
      || clean.contains("账户详情")
      || clean.contains("详细信息")
      || clean.contains("个人资料")
      || clean.contains("使用情况")
      || clean.contains("连接的应用")
      || lower.contains("muse for chrome")
      || lower.starts_with("daily ")
      || lower.starts_with("weekly ")
      || lower.starts_with("every ")
      || lower.contains("scheduled")
  }

  pub(super) fn apply_detected_agent_name_locked(
    locked: &mut InnerState,
    key: &AccountKey,
    view_instance_id: u64,
    raw_agent_name: &str,
  ) -> (Option<AccountMetaPatchEvent>, Option<String>) {
    if !Self::is_view_instance_valid(locked, key, view_instance_id) {
      return (None, None);
    }
    let clean = raw_agent_name.trim();
    if clean.is_empty() || clean.chars().count() > 40 || clean.contains('@')
      || Self::is_agent_name_noise(&key.provider_id, clean)
    {
      return (None, None);
    }
    let Some(target) = locked
      .store
      .accounts
      .iter_mut()
      .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
    else {
      return (None, None);
    };
    let prev_agent = target.agent_name.clone();
    let mut changed = false;
    if target.agent_name.as_deref() != Some(clean) {
      target.agent_name = Some(clean.to_string());
      changed = true;
    }
    // A manual note can also contain '@'. Only replace an actual address on Muse.
    let email_alias = target.alias.split_once('@').is_some_and(|(name, domain)| {
      !key.provider_id.is_muse() || (!name.is_empty() && !target.alias.contains(char::is_whitespace)
        && !domain.contains('@') && domain.split_once('.').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()))
    });
    let should_sync_alias = target.auto_alias
      || target.alias == "待登录账号"
      || target.alias == "已登录账号"
      || (email_alias && (!key.provider_id.is_muse() || prev_agent.is_none()))
      || (!key.provider_id.is_muse() && (Self::is_task_like_agent_name(&target.alias)
        || prev_agent.as_deref() == Some(target.alias.as_str())));
    let mut alias_updated = None;
    if should_sync_alias && target.alias != clean {
      target.alias = clean.to_string();
      if key.provider_id.is_muse() {
        target.auto_alias = true;
      }
      alias_updated = Some(clean.to_string());
      changed = true;
    }
    if !changed {
      return (None, None);
    }
    let display_name = Self::account_display_name(target).to_string();
    let fg_title = if alias_updated.is_some()
      || (key.provider_id.is_muse() && target.agent_name != prev_agent)
    {
      locked.active_slot.as_ref().and_then(|slot| {
        if slot.committed && slot.account_key == *key {
          resolve_provider(&key.provider_id)
            .map(|spec| format!("{} · {}", spec.info.short_name, display_name))
        } else {
          None
        }
      })
    } else {
      None
    };
    (Self::build_account_meta_patch_locked(locked, key), fg_title)
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(crate) fn account_display_name(acc: &AccountRecord) -> &str {
    if acc.provider_id.is_muse() {
      if let Some(agent) = acc.agent_name.as_deref().map(str::trim).filter(|s| {
        !s.is_empty()
          && s.chars().count() <= 40
          && !s.contains('@')
          && !Self::is_agent_name_noise(&acc.provider_id, s)
      }) {
        return agent;
      }
    }
    &acc.alias
  }

  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) async fn apply_detected_agent_name(
    self: &Arc<Self>,
    app: &AppHandle,
    key: AccountKey,
    view_instance_id: u64,
    raw_agent_name: &str,
  ) {
    let (patch, fg_title, mobile_seq) = {
      let mut locked = self.inner.lock().await;
      let (patch, fg_title) =
        Self::apply_detected_agent_name_locked(&mut locked, &key, view_instance_id, raw_agent_name);
      let mobile_seq = fg_title.as_ref().and_then(|_| {
        locked
          .active_slot
          .as_ref()
          .filter(|s| {
            s.account_key == key && (view_instance_id == 0 || s.view_instance_id == view_instance_id)
          })
          .map(|s| s.switch_seq)
      });
      (patch, fg_title, mobile_seq)
    };
    let Some(patch) = patch else { return };
    self.mark_store_dirty();
    self.schedule_debounced_store_save();
    self.emit_account_meta_patch(app, &patch);
    if let Some(title) = fg_title {
      #[cfg(desktop)]
      {
        let _ = mobile_seq;
        if let Some(main_win) = app.get_window("main") {
          let _ = main_win.set_title(&title);
        }
      }
      #[cfg(mobile)]
      if let Some(seq) = mobile_seq {
        let _ = crate::platform::mobile::update_account_title(app, seq, &title).await;
      }
    }
  }

}

#[cfg(desktop)]
fn is_usable_display_name(raw: &str) -> bool {
  let trimmed = raw.trim();
  if trimmed.is_empty()
    || trimmed.chars().count() > 40
    || trimmed.contains('@')
    || SessionManager::is_task_like_agent_name(trimmed)
  {
    return false;
  }
  let low = trimmed.to_ascii_lowercase();
  !matches!(
    low.as_str(),
    "user"
      | "account"
      | "muse"
      | "hark"
      | "cue"
      | "chatgpt"
      | "dot"
      | "doubao"
      | "豆包"
      | "小豆"
      | "已登录账号"
      | "待登录账号"
      | "sign in"
      | "login"
  )
}

#[cfg(desktop)]
pub(super) struct DesktopProbeResult {
  pub(super) reply_pending: bool,
  pub(super) is_auth: bool,
  pub(super) logged_out: bool,
  pub(super) stale_session: bool,
  pub(super) page_error: String,
  pub(super) page_diag: String,
  pub(super) typed: String,
  pub(super) email: String,
  pub(super) display_name: String,
  pub(super) agent_name: String,
  pub(super) avatar: String,
  pub(super) quota_text: String,
  pub(super) quota_pct: Option<u8>,
  pub(super) quota_detail: Option<QuotaDetail>,
  pub(super) pending_hotkey: Option<u8>,
}
