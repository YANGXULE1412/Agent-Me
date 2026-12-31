use super::*;

#[cfg(windows)]
#[allow(dead_code)]
enum WindowsBuiltinRebuildOutcome {
  NoTabs,
  Succeeded {
    rebuilt_count: usize,
  },
  PartialFailure {
    rebuilt_count: usize,
    failed_count: usize,
    first_error: String,
  },
  AllFailed {
    failed_count: usize,
    first_error: String,
  },
  Superseded,
}

impl SessionManager {
  #[cfg(desktop)]
  pub async fn get_browser_bridge_status(&self) -> crate::storage::BrowserBridgeStatus {
    self.browser_bridge.status()
  }

  #[cfg(desktop)]
  pub async fn update_browser_bridge_config(
    self: &Arc<Self>,
    app: &AppHandle,
    enabled: bool,
    port: u16,
    max_agent_steps: u8,
    require_approval_for_sensitive: bool,
    regenerate_token: bool,
  ) -> Result<(ManagerSnapshot, crate::storage::BrowserBridgeStatus), String> {
    if port < 1024 {
      return Err("端口号须在 1024 ~ 65535 之间".to_string());
    }
    let clamped_steps = max_agent_steps.clamp(1, 30);
    let (next_cfg, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let mut cfg = locked.store.settings.browser_bridge.clone();
      cfg.enabled = enabled;
      cfg.port = port;
      cfg.max_agent_steps = clamped_steps;
      cfg.require_approval_for_sensitive = require_approval_for_sensitive;
      if regenerate_token || (enabled && cfg.token.trim().is_empty()) {
        cfg.token = crate::browser_bridge::generate_bridge_token();
      }
      locked.store.settings.browser_bridge = cfg.clone();
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      let snap = Self::snapshot_from_locked(&locked);
      (cfg, save_rev, snap)
    };
    self.persist_store_serialized(save_rev).await?;

    self.emit_snapshot(app, &snap);
    self
      .browser_bridge
      .sync_with_config(Arc::clone(self), app.clone(), next_cfg)
      .await;
    let status = self.browser_bridge.status();
    Ok((snap, status))
  }

  #[cfg(desktop)]
  pub async fn launch_local_chrome_companion(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> Result<(ManagerSnapshot, crate::storage::BrowserBridgeStatus, String), String> {
    let _ = app;
    let snap = self.get_snapshot().await;
    let status = self.get_browser_bridge_status().await;
    Ok((
      snap,
      status,
      "已升级为内置分屏浏览器工作台，请点击左侧「浏览器」或顶部「内置浏览器」直接对话控制。".to_string(),
    ))
  }

  #[cfg(desktop)]
  pub async fn sync_account_cookies_from_chrome(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: &str,
    raw_uuid: &str,
  ) -> Result<ManagerSnapshot, String> {
    let provider_id = ProviderId::parse(raw_provider).ok_or_else(|| "无效的服务标识".to_string())?;
    let uuid = normalize_uuid(raw_uuid).ok_or_else(|| "无效的账号 UUID".to_string())?;
    let spec = resolve_provider(&provider_id).ok_or_else(|| "未找到对应的服务配置".to_string())?;
    let url = Url::parse(&spec.info.entry_url).map_err(|_| "服务入口地址无效".to_string())?;
    let mut domains: Vec<String> = Vec::new();
    if let Some(host) = url.host_str() {
      let clean = host.trim().trim_start_matches('.').to_string();
      if !clean.is_empty() {
        domains.push(clean);
      }
    }
    for h in &spec.allowed_hosts {
      let clean = h.trim().trim_start_matches('.').to_string();
      if !clean.is_empty() && !domains.contains(&clean) {
        domains.push(clean);
      }
    }
    let raw_cookies = self.browser_bridge.request_site_cookies(&domains).await?;
    let allowed_refs: Vec<String> = spec
      .allowed_hosts
      .iter()
      .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
      .collect();
    let specs: Vec<platform::ImportedCookieSpec> = raw_cookies
      .into_iter()
      .filter(|c| !c.name.trim().is_empty())
      .filter(|c| {
        let dom = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
        allowed_refs.is_empty()
          || allowed_refs
            .iter()
            .any(|h| dom == *h || dom.ends_with(&format!(".{h}")))
      })
      .collect();
    if specs.is_empty() {
      return Err("Chrome 伴侣中未找到该站点的登录 Cookie，请先在伴侣浏览器内登录该网站后重试".to_string());
    }
    self
      .apply_imported_cookie_specs(app, raw_provider, &uuid, specs, "Chrome 伴侣接管")
      .await
  }

  #[cfg(desktop)]
  fn reveal_extension_dir(dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
      if std::process::Command::new("open")
        .arg("-R")
        .arg(dir)
        .spawn()
        .is_err()
      {
        open::that_detached(dir).map_err(|e| format!("打开扩展目录失败: {e}"))?;
      }
    }
    #[cfg(target_os = "windows")]
    {
      if std::process::Command::new("explorer")
        .arg(format!("/select,{}", dir.display()))
        .spawn()
        .is_err()
      {
        open::that_detached(dir).map_err(|e| format!("打开扩展目录失败: {e}"))?;
      }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      open::that_detached(dir).map_err(|e| format!("打开扩展目录失败: {e}"))?;
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub(super) fn builtin_browser_state_from_locked(
    locked: &InnerState,
  ) -> crate::builtin_browser::BuiltinBrowserState {
    Self::revoke_invalid_muse_share(locked);
    let active_tab = locked
      .builtin_browser_active_tab_id
      .as_deref()
      .and_then(|aid| locked.builtin_browser_tabs.iter().find(|t| t.id == aid))
      .or_else(|| locked.builtin_browser_tabs.first());
    let tabs = locked
      .builtin_browser_tabs
      .iter()
      .map(|t| crate::builtin_browser::BuiltinBrowserTabInfo {
        id: t.id.clone(),
        title: if t.title.trim().is_empty() {
          t.url.clone()
        } else {
          t.title.clone()
        },
        url: t.url.clone(),
      })
      .collect();
    crate::builtin_browser::BuiltinBrowserState {
      url: active_tab
        .map(|t| t.url.clone())
        .unwrap_or_else(|| crate::builtin_browser::DEFAULT_BUILTIN_BROWSER_URL.to_string()),
      title: active_tab.map(|t| t.title.clone()).unwrap_or_default(),
      ready: active_tab.is_some_and(|t| !locked.builtin_browser_discarded_tabs.contains_key(&t.id))
        && locked.builtin_browser_proxy_blocked_error.is_none(),
      active_tab_id: active_tab.map(|t| t.id.clone()).unwrap_or_default(),
      tabs,
      proxy_mode: locked.store.settings.builtin_browser_proxy_mode.clone(),
      muse_sharing: Self::muse_share_connected_for_active_tab(locked),
      muse_plugin_status: Some(Self::muse_plugin_status_from_locked(locked)),
      proxy_blocked_error: locked.builtin_browser_proxy_blocked_error.clone(),
      recoverable_tabs: locked.builtin_browser_recoverable_tabs.clone(),
    }
  }

  #[cfg(desktop)]
  fn close_webview_labels(app: &AppHandle, labels: &[String]) {
    for lbl in labels {
      if let Some(wv) = app.get_webview(lbl) {
        let _ = wv.hide();
        let _ = wv.close();
      }
    }
  }

  #[cfg(desktop)]
  fn block_builtin_browser_tabs_locked(
    app: &AppHandle,
    locked: &mut InnerState,
    err: &str,
  ) -> Vec<String> {
    let old_tabs = std::mem::take(&mut locked.builtin_browser_tabs);
    let mut closed_labels = Vec::with_capacity(old_tabs.len());
    for tab in old_tabs {
      Self::forget_muse_tab(locked, &tab.id);
      Self::forget_plugin_tab_locked(locked, &tab.id);
      closed_labels.push(tab.label);
      if !locked
        .builtin_browser_blocked_tabs
        .iter()
        .any(|(u, _)| u == &tab.url)
      {
        locked.builtin_browser_blocked_tabs.push((tab.url, tab.title));
      }
    }
    locked.builtin_browser_active_tab_id = None;
    locked.builtin_browser_proxy_blocked_error = Some(err.to_string());
    locked.builtin_browser_applied_proxy = Some("__proxy_blocked__".to_string());
    Self::apply_desktop_layout_locked(app, locked);
    closed_labels
  }

  #[cfg(desktop)]
  async fn restore_blocked_builtin_browser_tabs(
    &self,
    app: &AppHandle,
    proxy_url: Option<&Url>,
    rebuild_seq: Option<u64>,
  ) {
    let (blocked_tabs, rect, dir, zoom) = {
      let locked = self.inner.lock().await;
      if let Some(expected) = rebuild_seq {
        if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != expected {
          return;
        }
      }
      if locked.builtin_browser_blocked_tabs.is_empty() {
        return;
      }
      (
        locked.builtin_browser_blocked_tabs.clone(),
        locked.builtin_browser_rect,
        locked.app_data_dir.clone(),
        self.ui_zoom_factor(),
      )
    };
    let (px, py, pw, ph) = rect.unwrap_or((420.0, 52.0, 760.0, 680.0));
    let mut restored_urls: HashSet<String> = HashSet::new();
    let mut failed_items: Vec<crate::builtin_browser::BuiltinBrowserRecoverableTab> = Vec::new();
    let mut first_err: Option<String> = None;

    for (target_u, target_title) in blocked_tabs {
      if let Some(expected) = rebuild_seq {
        if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != expected {
          return;
        }
      }
      let (tab_id, tab_label) = {
        let mut locked = self.inner.lock().await;
        let seq = locked.builtin_browser_next_tab_seq.max(1);
        locked.builtin_browser_next_tab_seq = seq + 1;
        let tid = format!("tab_{seq}");
        let lbl = format!("builtin_browser_tab_{seq}");
        locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
          id: tid.clone(),
          label: lbl.clone(),
          url: target_u.clone(),
          title: target_title.clone(),
        });
        if locked.builtin_browser_active_tab_id.is_none() {
          locked.builtin_browser_active_tab_id = Some(tid.clone());
        }
        (tid, lbl)
      };
      let mut created_err = None;
      #[cfg(windows)]
      {
        for attempt in 0..4u32 {
          match crate::builtin_browser::create_builtin_browser_tab_webview(
            app,
            &dir,
            &tab_id,
            &tab_label,
            tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
            tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
            Some(&target_u),
            proxy_url,
            zoom,
          )
          .await
          {
            Ok(_) => {
              created_err = None;
              break;
            }
            Err(err) => {
              if attempt < 3 && platform::windows_webview_options_in_use_msg(&err) {
                tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                continue;
              }
              created_err = Some(err);
              break;
            }
          }
        }
      }
      #[cfg(not(windows))]
      {
        if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
          app,
          &dir,
          &tab_id,
          &tab_label,
          tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
          tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
          Some(&target_u),
          proxy_url,
          zoom,
        )
        .await
        {
          created_err = Some(err);
        }
      }
      if let Some(err) = created_err {
        if first_err.is_none() {
          first_err = Some(err.clone());
        }
        let rec_seq = {
          let mut locked = self.inner.lock().await;
          locked.builtin_browser_tabs.retain(|t| t.id != tab_id);
          if locked.builtin_browser_active_tab_id.as_deref() == Some(tab_id.as_str()) {
            locked.builtin_browser_active_tab_id =
              locked.builtin_browser_tabs.first().map(|t| t.id.clone());
          }
          let s = locked.builtin_browser_next_tab_seq.max(1);
          locked.builtin_browser_next_tab_seq = s + 1;
          s
        };
        failed_items.push(crate::builtin_browser::BuiltinBrowserRecoverableTab {
          id: format!("rec_{rec_seq}"),
          url: target_u,
          title: target_title,
          error: err,
        });
      } else {
        restored_urls.insert(target_u);
      }
    }

    let (bb_state, err_snap) = {
      let mut locked = self.inner.lock().await;
      locked
        .builtin_browser_blocked_tabs
        .retain(|(u, _)| !restored_urls.contains(u) && !failed_items.iter().any(|f| &f.url == u));
      for item in failed_items {
        if let Some(existing) = locked
          .builtin_browser_recoverable_tabs
          .iter_mut()
          .find(|r| r.url == item.url)
        {
          existing.error = item.error;
        } else {
          locked.builtin_browser_recoverable_tabs.push(item);
        }
      }
      locked.builtin_browser_proxy_blocked_error = None;
      locked.builtin_browser_applied_proxy = proxy_url.map(|u| u.to_string());
      let es = first_err.map(|err| {
        locked.notice = Some(format!("内置浏览器恢复标签页部分失败：{err}"));
        Self::snapshot_from_locked(&locked)
      });
      Self::apply_desktop_layout_locked(app, &locked);
      (Self::builtin_browser_state_from_locked(&locked), es)
    };
    if let Some(snap) = err_snap {
      self.emit_snapshot(app, &snap);
    }
    let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
  }

  #[cfg(desktop)]
  pub(crate) fn resolve_builtin_browser_proxy_locked(
    store: &AccountsStoreFile,
    active_key: Option<&AccountKey>,
  ) -> Result<Option<Url>, String> {
    let mode = store.settings.builtin_browser_proxy_mode.trim();
    if mode.is_empty() || mode.eq_ignore_ascii_case("system") {
      return Ok(None);
    }
    if mode.eq_ignore_ascii_case("active_account") {
      let target_key = active_key.or(store.last_committed.as_ref());
      if let Some(k) = target_key {
        if let Some(acc) = store
          .accounts
          .iter()
          .find(|a| a.provider_id == k.provider_id && a.uuid == k.uuid)
        {
          return Self::resolve_account_effective_proxy(store, acc);
        }
      }
      return Ok(None);
    }
    if let Some(rest) = mode.strip_prefix("pool:") {
      let (pool_id, node_id) = match rest.split_once(':') {
        Some((pid, nid)) if !nid.trim().is_empty() => (pid.trim(), Some(nid.trim())),
        _ => (rest.trim(), None),
      };
      if let Some((_, candidates, active_idx, pinned, dynamic_rotating)) =
        Self::resolve_account_pool_route_candidates(
          store,
          pool_id,
          "__builtin_browser__",
          "builtin_browser",
          Some("BuiltinBrowser"),
          None,
          node_id,
          false,
        )?
      {
        let urls = candidates.into_iter().map(|(_, _, u)| u).collect();
        let preferred_idx = if pinned || node_id.is_some() {
          Some(active_idx)
        } else {
          None
        };
        let local_url = crate::proxy_bridge::resolve_pool_http_proxy(
          "__builtin_browser__",
          pool_id,
          urls,
          preferred_idx,
          dynamic_rotating,
        )?;
        return Ok(Some(local_url));
      }
      return Err(format!(
        "内置浏览器绑定的代理池（{pool_id}）不存在或暂无可用节点"
      ));
    }
    platform::parse_account_proxy(mode)
  }

  #[cfg(desktop)]
  pub(crate) async fn active_builtin_browser_tab_label(&self) -> Option<String> {
    let locked = self.inner.lock().await;
    locked
      .builtin_browser_active_tab_id
      .as_deref()
      .and_then(|aid| locked.builtin_browser_tabs.iter().find(|t| t.id == aid))
      .or_else(|| locked.builtin_browser_tabs.first())
      .map(|t| t.label.clone())
  }

  #[cfg(desktop)]
  pub(super) fn apply_tab_meta(
    tab: &mut BuiltinBrowserTabEntry,
    label: &str,
    url: &str,
    title: &str,
  ) -> bool {
    // Rebuilding the backing view keeps the tab id, but retires the old callbacks.
    if tab.label != label {
      return false;
    }
    let changed_url = !url.is_empty() && tab.url != url;
    let title = if url == "about:blank" { "新标签页" } else { title };
    let changed_title = !title.is_empty() && tab.title != title;
    if changed_url {
      tab.url = url.to_owned();
    }
    if changed_title {
      tab.title = title.to_owned();
    }
    changed_url || changed_title
  }

  #[cfg(desktop)]
  pub(crate) fn update_builtin_browser_tab_meta(
    self: &Arc<Self>,
    app: &AppHandle,
    tab_id: &str,
    label: &str,
    url: &str,
    title: &str,
  ) {
    let update = |locked: &mut InnerState, id: &str, label: &str, url: &str, title: &str| {
      let Some(tab) = locked.builtin_browser_tabs.iter_mut().find(|t| t.id == id) else {
        return None;
      };
      if !Self::apply_tab_meta(tab, label, url, title) {
        return None;
      }
      Some((
        locked.builtin_browser_active_tab_id.as_deref() == Some(id),
        Self::builtin_browser_state_from_locked(locked),
      ))
    };
    let emit = |app: &AppHandle, state: Option<(bool, crate::builtin_browser::BuiltinBrowserState)>| {
      let Some((active, bb_state)) = state else { return };
      Self::emit_to_shell(app, "builtin-browser-state", &bb_state);
      if active {
        Self::emit_to_shell(app, "builtin-browser-nav", &crate::builtin_browser::BuiltinBrowserNavEvent {
          url: bb_state.url,
          title: bb_state.title,
        });
      }
    };
    let (url, title) = (url.trim(), title.trim());
    if let Ok(mut locked) = self.inner.try_lock() {
      let state = update(&mut locked, tab_id, label, url, title);
      drop(locked);
      emit(app, state);
      return;
    }
    let mgr = Arc::clone(self);
    let app = app.clone();
    let (id, label, url, title) = (tab_id.to_owned(), label.to_owned(), url.to_owned(), title.to_owned());
    tauri::async_runtime::spawn(async move {
      let mut locked = mgr.inner.lock().await;
      let state = update(&mut locked, &id, &label, &url, &title);
      drop(locked);
      emit(&app, state);
    });
  }

  #[cfg(desktop)]
  pub(crate) async fn refresh_builtin_browser_proxy_if_following_active(
    &self,
    app: &AppHandle,
  ) {
    let rebuild_seq = self
      .builtin_browser_proxy_rebuild_seq
      .fetch_add(1, Ordering::SeqCst)
      + 1;
    let (is_follow, proxy_res, labels, needs_rebuild, has_blocked) = {
      let locked = self.inner.lock().await;
      let follow = locked
        .store
        .settings
        .builtin_browser_proxy_mode
        .trim()
        .eq_ignore_ascii_case("active_account");
      let has_live = !locked.builtin_browser_tabs.is_empty();
      let has_blocked = !locked.builtin_browser_blocked_tabs.is_empty();
      if !follow || (!has_live && !has_blocked) {
        return;
      }
      let active_key = locked.active_slot.as_ref().map(|s| &s.account_key);
      let proxy_res = Self::resolve_builtin_browser_proxy_locked(&locked.store, active_key);
      let desired_str = match &proxy_res {
        Ok(Some(u)) => Some(u.to_string()),
        Ok(None) => None,
        Err(_) => Some("__proxy_blocked__".to_string()),
      };
      let changed = locked.builtin_browser_applied_proxy != desired_str
        || locked.builtin_browser_proxy_blocked_error.is_some()
        || locked.builtin_browser_tabs.iter().any(|t| {
          !locked.builtin_browser_discarded_tabs.contains_key(&t.id)
            && app.get_webview(&t.label).is_none()
        });
      let labs: Vec<String> = locked
        .builtin_browser_tabs
        .iter()
        .map(|t| t.label.clone())
        .collect();
      (follow, proxy_res, labs, changed, has_blocked)
    };
    if !is_follow || !needs_rebuild {
      return;
    }
    let proxy_opt = match proxy_res {
      Ok(p) => p,
      Err(err) => {
        let block_msg = format!("内置浏览器切换账号代理失败，已阻断旧标签联网：{err}");
        let (closed_labels, snap, bb_state) = {
          let mut locked = self.inner.lock().await;
          let closed = Self::block_builtin_browser_tabs_locked(app, &mut locked, &block_msg);
          locked.notice = Some(block_msg);
          (
            closed,
            Self::snapshot_from_locked(&locked),
            Self::builtin_browser_state_from_locked(&locked),
          )
        };
        Self::close_webview_labels(app, &closed_labels);
        self.emit_snapshot(app, &snap);
        let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
        return;
      }
    };

    if has_blocked && labels.is_empty() {
      self
        .restore_blocked_builtin_browser_tabs(app, proxy_opt.as_ref(), Some(rebuild_seq))
        .await;
      return;
    }

    #[cfg(target_os = "macos")]
    {
      for lbl in &labels {
        if let Some(wv) = app.get_webview(lbl) {
          if let Err(err) = crate::platform::configure_desktop_proxy(&wv, proxy_opt.clone()).await {
            let block_msg = format!("内置浏览器应用代理失败，已阻断旧标签联网：{err}");
            let (closed_labels, snap, bb_state) = {
              let mut locked = self.inner.lock().await;
              let closed = Self::block_builtin_browser_tabs_locked(app, &mut locked, &block_msg);
              locked.notice = Some(block_msg);
              (
                closed,
                Self::snapshot_from_locked(&locked),
                Self::builtin_browser_state_from_locked(&locked),
              )
            };
            Self::close_webview_labels(app, &closed_labels);
            self.emit_snapshot(app, &snap);
            let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
            return;
          }
          break;
        }
      }
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) == rebuild_seq {
        let bb_state = {
          let mut locked = self.inner.lock().await;
          locked.builtin_browser_proxy_blocked_error = None;
          locked.builtin_browser_applied_proxy = proxy_opt.as_ref().map(|u| u.to_string());
          Self::builtin_browser_state_from_locked(&locked)
        };
        let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
        if has_blocked {
          self
            .restore_blocked_builtin_browser_tabs(app, proxy_opt.as_ref(), Some(rebuild_seq))
            .await;
        }
      }
    }
    #[cfg(windows)]
    {
      let _ = labels;
      let _ = self
        .rebuild_windows_builtin_browser_tabs(app, proxy_opt.as_ref(), rebuild_seq)
        .await;
      if has_blocked {
        self
          .restore_blocked_builtin_browser_tabs(app, proxy_opt.as_ref(), Some(rebuild_seq))
          .await;
      }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (app, proxy_opt, labels, rebuild_seq);
  }

  #[cfg(windows)]
  async fn rebuild_windows_builtin_browser_tabs(
    &self,
    app: &AppHandle,
    proxy_url: Option<&Url>,
    rebuild_seq: u64,
  ) -> WindowsBuiltinRebuildOutcome {
    let (old_tabs, active_prev_id, rect, dir, zoom) = {
      let locked = self.inner.lock().await;
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
        return WindowsBuiltinRebuildOutcome::Superseded;
      }
      if locked.builtin_browser_tabs.is_empty() {
        return WindowsBuiltinRebuildOutcome::NoTabs;
      }
      (
        locked.builtin_browser_tabs.clone(),
        locked.builtin_browser_active_tab_id.clone(),
        locked.builtin_browser_rect,
        locked.app_data_dir.clone(),
        self.ui_zoom_factor(),
      )
    };
    let old_tab_ids: HashSet<String> = old_tabs.iter().map(|t| t.id.clone()).collect();
    let mut scroll_positions: Vec<(f64, f64)> = Vec::with_capacity(old_tabs.len());
    for tab in &old_tabs {
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
        return WindowsBuiltinRebuildOutcome::Superseded;
      }
      let pos = if let Some(wv) = app.get_webview(&tab.label) {
        crate::builtin_browser::eval_webview_json(
          &wv,
          "(() => JSON.stringify({ x: window.scrollX || 0, y: window.scrollY || 0 }))()",
          450,
        )
        .await
        .ok()
        .map(|v| {
          (
            v.get("x").and_then(|n| n.as_f64()).unwrap_or(0.0).max(0.0),
            v.get("y").and_then(|n| n.as_f64()).unwrap_or(0.0).max(0.0),
          )
        })
        .unwrap_or((0.0, 0.0))
      } else {
        (0.0, 0.0)
      };
      scroll_positions.push(pos);
    }
    if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
      return WindowsBuiltinRebuildOutcome::Superseded;
    }
    {
      let mut locked = self.inner.lock().await;
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
        return WindowsBuiltinRebuildOutcome::Superseded;
      }
      locked.builtin_browser_applied_proxy = Some("__rebuilding__".to_string());
    }
    for tab in &old_tabs {
      if let Some(wv) = app.get_webview(&tab.label) {
        let _ = wv.hide();
        let _ = wv.close();
      }
    }
    let (px, py, pw, ph) = rect.unwrap_or((420.0, 52.0, 760.0, 680.0));
    let mut rebuilt: Vec<BuiltinBrowserTabEntry> = Vec::with_capacity(old_tabs.len());
    let mut recoverable: Vec<(String, crate::builtin_browser::BuiltinBrowserRecoverableTab)> = Vec::new();
    let mut next_active = None;
    let mut restore_targets: Vec<(String, f64, f64)> = Vec::new();
    let mut migrated_labels: Vec<(String, String)> = Vec::new();
    let mut failed_tab_ids: Vec<String> = Vec::new();
    let mut first_err: Option<String> = None;

    let close_created_orphans = |tabs: &[BuiltinBrowserTabEntry]| {
      for entry in tabs {
        if let Some(wv) = app.get_webview(&entry.label) {
          let _ = wv.hide();
          let _ = wv.close();
        }
      }
    };

    for (idx, tab) in old_tabs.into_iter().enumerate() {
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
        close_created_orphans(&rebuilt);
        return WindowsBuiltinRebuildOutcome::Superseded;
      }
      let seq = {
        let mut locked = self.inner.lock().await;
        let s = locked.builtin_browser_next_tab_seq.max(1);
        locked.builtin_browser_next_tab_seq = s + 1;
        s
      };
      let preserved_id = tab.id.clone();
      let new_label = format!("builtin_browser_tab_{seq}");
      let (sx, sy) = scroll_positions.get(idx).copied().unwrap_or((0.0, 0.0));
      let mut tab_err: Option<String> = None;
      for attempt in 0..4u32 {
        if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
          close_created_orphans(&rebuilt);
          return WindowsBuiltinRebuildOutcome::Superseded;
        }
        match crate::builtin_browser::create_builtin_browser_tab_webview(
          app,
          &dir,
          &preserved_id,
          &new_label,
          tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
          tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
          Some(&tab.url),
          proxy_url,
          zoom,
        )
        .await
        {
          Ok(_) => {
            tab_err = None;
            break;
          }
          Err(err) => {
            if attempt < 3 && platform::windows_webview_options_in_use_msg(&err) {
              tokio::time::sleep(std::time::Duration::from_millis(80)).await;
              continue;
            }
            tab_err = Some(err);
            break;
          }
        }
      }
      let created_ok = tab_err.is_none();
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
        if created_ok {
          if let Some(wv) = app.get_webview(&new_label) {
            let _ = wv.hide();
            let _ = wv.close();
          }
        }
        close_created_orphans(&rebuilt);
        return WindowsBuiltinRebuildOutcome::Superseded;
      }
      if created_ok {
        if active_prev_id.as_deref() == Some(preserved_id.as_str()) {
          next_active = Some(preserved_id.clone());
        }
        if sx > 2.0 || sy > 2.0 {
          restore_targets.push((new_label.clone(), sx, sy));
        }
        migrated_labels.push((preserved_id.clone(), new_label.clone()));
        rebuilt.push(BuiltinBrowserTabEntry {
          id: preserved_id,
          label: new_label,
          url: tab.url,
          title: tab.title,
        });
      } else {
        failed_tab_ids.push(preserved_id.clone());
        let err_msg = tab_err.unwrap_or_else(|| "重建标签页失败".to_string());
        if first_err.is_none() {
          first_err = Some(err_msg.clone());
        }
        recoverable.push((
          preserved_id,
          crate::builtin_browser::BuiltinBrowserRecoverableTab {
            id: format!("rec_{seq}"),
            url: tab.url,
            title: tab.title,
            error: err_msg,
          },
        ));
      }
    }
    let rebuilt_count;
    let (outcome, bb_state, err_snap, closed_during_rebuild) = {
      let mut locked = self.inner.lock().await;
      if self.builtin_browser_proxy_rebuild_seq.load(Ordering::SeqCst) != rebuild_seq {
        drop(locked);
        close_created_orphans(&rebuilt);
        return WindowsBuiltinRebuildOutcome::Superseded;
      }
      let surviving_old_ids: HashSet<String> = locked
        .builtin_browser_tabs
        .iter()
        .filter(|t| old_tab_ids.contains(&t.id))
        .map(|t| t.id.clone())
        .collect();
      let concurrent_new_tabs: Vec<BuiltinBrowserTabEntry> = locked
        .builtin_browser_tabs
        .iter()
        .filter(|t| !old_tab_ids.contains(&t.id))
        .cloned()
        .collect();
      let mut kept_rebuilt = Vec::with_capacity(rebuilt.len() + concurrent_new_tabs.len());
      let mut closed_during_rebuild = Vec::new();
      for entry in rebuilt {
        if surviving_old_ids.contains(&entry.id) {
          kept_rebuilt.push(entry);
        } else {
          closed_during_rebuild.push(entry);
        }
      }
      migrated_labels.retain(|(tid, _)| surviving_old_ids.contains(tid));
      restore_targets.retain(|(lbl, _, _)| {
        kept_rebuilt.iter().any(|entry| entry.label == *lbl)
      });
      recoverable.retain(|(tid, _)| surviving_old_ids.contains(tid));
      let failed_count = recoverable.len();
      if failed_count == 0 {
        first_err = None;
      }
      let active_on_concurrent = locked
        .builtin_browser_active_tab_id
        .as_ref()
        .is_some_and(|aid| concurrent_new_tabs.iter().any(|t| &t.id == aid));
      let next_active_surviving = next_active.filter(|aid| surviving_old_ids.contains(aid));
      if !active_on_concurrent {
        locked.builtin_browser_active_tab_id = next_active_surviving.or_else(|| {
          kept_rebuilt
            .first()
            .or_else(|| concurrent_new_tabs.first())
            .map(|t| t.id.clone())
        });
      }
      kept_rebuilt.extend(concurrent_new_tabs);
      rebuilt_count = kept_rebuilt.len();
      locked.builtin_browser_tabs = kept_rebuilt;
      locked.builtin_browser_discarded_tabs.retain(|id, _| !old_tab_ids.contains(id));
      Self::migrate_muse_tab_labels_locked(&mut locked, &migrated_labels);
      for failed_tid in &failed_tab_ids {
        Self::forget_muse_tab(&mut locked, failed_tid);
        Self::forget_plugin_tab_locked(&mut locked, failed_tid);
      }
      locked.builtin_browser_proxy_blocked_error = None;
      for (_, item) in recoverable {
        if let Some(existing) = locked
          .builtin_browser_recoverable_tabs
          .iter_mut()
          .find(|r| r.url == item.url)
        {
          existing.error = item.error;
          if !item.title.trim().is_empty() {
            existing.title = item.title;
          }
        } else {
          locked.builtin_browser_recoverable_tabs.push(item);
        }
      }
      let outcome = if let Some(err_msg) = first_err {
        if rebuilt_count == 0 {
          locked.builtin_browser_applied_proxy = Some("__proxy_error__".to_string());
          locked.notice = Some(format!(
            "内置浏览器重建全部失败（已保留 {failed_count} 个待恢复标签）：{err_msg}"
          ));
          WindowsBuiltinRebuildOutcome::AllFailed {
            failed_count,
            first_error: err_msg,
          }
        } else {
          locked.builtin_browser_applied_proxy = proxy_url.map(|u| u.to_string());
          locked.notice = Some(format!(
            "内置浏览器重建部分失败（成功 {rebuilt_count} 个，待恢复 {failed_count} 个）：{err_msg}"
          ));
          WindowsBuiltinRebuildOutcome::PartialFailure {
            rebuilt_count,
            failed_count,
            first_error: err_msg,
          }
        }
      } else {
        locked.builtin_browser_applied_proxy = proxy_url.map(|u| u.to_string());
        WindowsBuiltinRebuildOutcome::Succeeded { rebuilt_count }
      };
      let es = if !matches!(outcome, WindowsBuiltinRebuildOutcome::Succeeded { .. }) {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      };
      Self::apply_desktop_layout_locked(app, &locked);
      (outcome, Self::builtin_browser_state_from_locked(&locked), es, closed_during_rebuild)
    };
    close_created_orphans(&closed_during_rebuild);
    crate::muse_native_bridge::migrate_native_tab_labels(&migrated_labels).await;
    if let Some(snap) = err_snap {
      self.emit_snapshot(app, &snap);
    }
    let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
    if !restore_targets.is_empty() {
      let app_sc = app.clone();
      tauri::async_runtime::spawn(async move {
        for delay_ms in [1100u64, 1500u64] {
          tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
          for (lbl, sx, sy) in &restore_targets {
            if let Some(wv) = app_sc.get_webview(lbl) {
              let _ = wv.eval(&format!("try {{ window.scrollTo({sx:.0}, {sy:.0}); }} catch (_) {{}}"));
            }
          }
        }
      });
    }
    outcome
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub async fn set_builtin_browser_layout(
    self: &Arc<Self>,
    app: &AppHandle,
    visible: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    url: Option<String>,
    direct_control: Option<bool>,
    auto_control: Option<bool>,
    preview_only: bool,
  ) -> Result<Option<crate::builtin_browser::BuiltinBrowserState>, String> {
    let (app_data_dir, need_create_tab, existing_active_label, proxy_url, zoom_factor) = {
      let mut locked = self.inner.lock().await;
      let prev_visible = locked.builtin_browser_visible;
      let prev_rect = locked.builtin_browser_rect;
      let active_lbl = locked
        .builtin_browser_active_tab_id
        .as_deref()
        .and_then(|aid| locked.builtin_browser_tabs.iter().find(|t| t.id == aid))
        .or_else(|| locked.builtin_browser_tabs.first())
        .map(|t| t.label.clone());
      let same_rect = match (prev_rect, visible && width > 40.0 && height > 40.0) {
        (None, false) => true,
        (Some((px, py, pw, ph)), true) => {
          (px - x).abs() < 0.5
            && (py - y).abs() < 0.5
            && (pw - width).abs() < 0.5
            && (ph - height).abs() < 0.5
        }
        _ => false,
      };
      let is_noop = url.is_none()
        && direct_control.is_none()
        && auto_control.is_none()
        && visible == prev_visible
        && same_rect
        && (!visible
          || active_lbl
            .as_deref()
            .and_then(|l| app.get_webview(l))
            .is_some());
      if is_noop {
        return Ok(Some(Self::builtin_browser_state_from_locked(&locked)));
      }
      if let Some(dc) = direct_control {
        locked.builtin_browser_direct_control = dc;
        locked.builtin_browser_auto_control = auto_control.unwrap_or(true);
      }
      locked.builtin_browser_visible = visible;
      locked.builtin_browser_rect = if visible && width > 40.0 && height > 40.0 {
        Some((x, y, width, height))
      } else {
        None
      };
      Self::revoke_invalid_muse_share(&locked);
      let active_key = locked.active_slot.as_ref().map(|s| &s.account_key);
      let proxy = match Self::resolve_builtin_browser_proxy_locked(&locked.store, active_key) {
        Ok(p) => p,
        Err(err) => {
          let block_msg = format!("内置浏览器代理不可用，已阻止旧标签联网：{err}");
          let closed = Self::block_builtin_browser_tabs_locked(app, &mut locked, &block_msg);
          let bb_state = Self::builtin_browser_state_from_locked(&locked);
          drop(locked);
          Self::close_webview_labels(app, &closed);
          let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
          return Err(block_msg);
        }
      };
      locked.builtin_browser_proxy_blocked_error = None;
      let zoom = self.ui_zoom_factor();
      (
        locked.app_data_dir.clone(),
        visible
          && width > 40.0
          && height > 40.0
          && (locked.builtin_browser_tabs.is_empty() || !locked.builtin_browser_blocked_tabs.is_empty()),
        active_lbl,
        proxy,
        zoom,
      )
    };

    if need_create_tab {
      let has_blocked = {
        let locked = self.inner.lock().await;
        !locked.builtin_browser_blocked_tabs.is_empty()
      };
      if has_blocked {
        self
          .restore_blocked_builtin_browser_tabs(app, proxy_url.as_ref(), None)
          .await;
      }
      let (existing_empty, recoverable_list, blocked_err_opt) = {
        let locked = self.inner.lock().await;
        (
          locked.builtin_browser_tabs.is_empty(),
          if url.as_deref().map(str::trim).is_some_and(|s| !s.is_empty()) {
            Vec::new()
          } else {
            locked.builtin_browser_recoverable_tabs.clone()
          },
          locked.builtin_browser_proxy_blocked_error.clone(),
        )
      };
      if let Some(err) = blocked_err_opt {
        return Err(err);
      }
      if existing_empty {
        if !recoverable_list.is_empty() {
          for rec in recoverable_list {
            let (tab_id, tab_label) = {
              let mut locked = self.inner.lock().await;
              let seq = locked.builtin_browser_next_tab_seq.max(1);
              locked.builtin_browser_next_tab_seq = seq + 1;
              let tid = format!("tab_{seq}");
              let lbl = format!("builtin_browser_tab_{seq}");
              locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
                id: tid.clone(),
                label: lbl.clone(),
                url: rec.url.clone(),
                title: rec.title.clone(),
              });
              locked.builtin_browser_active_tab_id = Some(tid.clone());
              locked.builtin_browser_applied_proxy = proxy_url.as_ref().map(|u| u.to_string());
              (tid, lbl)
            };
            if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
              app,
              &app_data_dir,
              &tab_id,
              &tab_label,
              tauri::LogicalPosition::new(x.max(0.0), y.max(0.0)),
              tauri::LogicalSize::new(width.max(41.0), height.max(41.0)),
              Some(&rec.url),
              proxy_url.as_ref(),
              zoom_factor,
            )
            .await
            {
              let bb_state = {
                let mut locked = self.inner.lock().await;
                locked.builtin_browser_tabs.retain(|t| t.id != tab_id);
                locked.builtin_browser_active_tab_id =
                  locked.builtin_browser_tabs.first().map(|t| t.id.clone());
                if let Some(entry) = locked
                  .builtin_browser_recoverable_tabs
                  .iter_mut()
                  .find(|r| r.id == rec.id)
                {
                  entry.error = err.clone();
                }
                Self::apply_desktop_layout_locked(app, &locked);
                Self::builtin_browser_state_from_locked(&locked)
              };
              let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
              return Err(err);
            }
            let mut locked = self.inner.lock().await;
            locked
              .builtin_browser_recoverable_tabs
              .retain(|r| r.id != rec.id);
          }
        } else {
          let start = url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|u| crate::builtin_browser::normalize_browser_url(u).ok())
            .unwrap_or_else(|| crate::builtin_browser::DEFAULT_BUILTIN_BROWSER_URL.to_string());
          let (tab_id, tab_label) = {
            let mut locked = self.inner.lock().await;
            let seq = locked.builtin_browser_next_tab_seq.max(1);
            locked.builtin_browser_next_tab_seq = seq + 1;
            let tid = format!("tab_{seq}");
            let lbl = format!("builtin_browser_tab_{seq}");
            locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
              id: tid.clone(),
              label: lbl.clone(),
              url: start.clone(),
              title: "新标签页".to_string(),
            });
            locked.builtin_browser_active_tab_id = Some(tid.clone());
            locked.builtin_browser_applied_proxy = proxy_url.as_ref().map(|u| u.to_string());
            (tid, lbl)
          };
          if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
            app,
            &app_data_dir,
            &tab_id,
            &tab_label,
            tauri::LogicalPosition::new(x.max(0.0), y.max(0.0)),
            tauri::LogicalSize::new(width.max(41.0), height.max(41.0)),
            Some(&start),
            proxy_url.as_ref(),
            zoom_factor,
          )
          .await
          {
            let mut locked = self.inner.lock().await;
            locked.builtin_browser_tabs.retain(|t| t.id != tab_id);
            locked.builtin_browser_active_tab_id =
              locked.builtin_browser_tabs.first().map(|t| t.id.clone());
            locked.builtin_browser_applied_proxy = None;
            return Err(err);
          }
        }
      }
    } else if visible {
      if let (Some(lbl), Some(raw_url)) = (
        existing_active_label,
        url.as_deref().map(str::trim).filter(|s| !s.is_empty()),
      ) {
        if let Some(wv) = app.get_webview(&lbl) {
          if let Ok(normalized) = crate::builtin_browser::normalize_browser_url(raw_url) {
            if let Ok(parsed) = normalized.parse() {
              let _ = wv.navigate(parsed);
            }
          }
        }
      }
    }

    {
      let locked = self.inner.lock().await;
      Self::apply_desktop_layout_locked(app, &locked);
    }

    // Each drag frame still applies geometry and route checks. Read the live page once on release.
    if preview_only && visible && url.is_none() && !need_create_tab {
      return Ok(None);
    }
    self.builtin_browser_get_state(app).await.map(Some)
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_get_state(
    &self,
    app: &AppHandle,
  ) -> Result<crate::builtin_browser::BuiltinBrowserState, String> {
    let mut state = {
      let locked = self.inner.lock().await;
      Self::builtin_browser_state_from_locked(&locked)
    };
    if let Some(lbl) = self.active_builtin_browser_tab_label().await {
      if let Some(wv) = app.get_webview(&lbl) {
        if let Ok(u) = wv.url() {
          let u_str = u.to_string();
          if !u_str.is_empty() && u_str != "about:blank" {
            state.url = u_str;
          }
        }
        if let Ok(v) = crate::builtin_browser::eval_webview_json(
          &wv,
          "(() => JSON.stringify({ title: String(document.title || '') }))()",
          600,
        )
        .await
        {
          if let Some(t) = v.get("title").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
            state.title = t.to_string();
          }
        }
      }
    }
    Ok(state)
  }

  #[cfg(desktop)]
  pub(super) async fn ensure_builtin_browser_route_unblocked(&self, app: &AppHandle) -> Result<Option<Url>, String> {
    let mut locked = self.inner.lock().await;
    let active_key = locked.active_slot.as_ref().map(|s| &s.account_key);
    match Self::resolve_builtin_browser_proxy_locked(&locked.store, active_key) {
      Ok(proxy) => {
        if let Some(err) = locked.builtin_browser_proxy_blocked_error.clone() {
          // Proxy just became valid again; clear block error when tabs aren't stale.
          if locked.builtin_browser_tabs.is_empty() && locked.builtin_browser_blocked_tabs.is_empty() {
            locked.builtin_browser_proxy_blocked_error = None;
          } else {
            return Err(err);
          }
        }
        Ok(proxy)
      }
      Err(err) => {
        let block_msg = format!("内置浏览器当前代理不可用，已阻止旧标签联网：{err}");
        let closed = Self::block_builtin_browser_tabs_locked(app, &mut locked, &block_msg);
        let bb_state = Self::builtin_browser_state_from_locked(&locked);
        drop(locked);
        Self::close_webview_labels(app, &closed);
        let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
        Err(block_msg)
      }
    }
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_navigate(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_url: String,
  ) -> Result<crate::builtin_browser::BuiltinBrowserState, String> {
    let _ = self.ensure_builtin_browser_route_unblocked(app).await?;
    let normalized = crate::builtin_browser::normalize_browser_url(&raw_url)?;
    let parsed: url::Url = normalized
      .parse()
      .map_err(|_| "网址格式无效，请检查后重试".to_string())?;
    let active_lbl = self.active_builtin_browser_tab_label().await;
    if let Some(lbl) = active_lbl {
      if let Some(wv) = app.get_webview(&lbl) {
        wv.navigate(parsed).map_err(|e| format!("打开网页失败: {e}"))?;
        let mut locked = self.inner.lock().await;
        if let Some(tab) = locked.builtin_browser_tabs.iter_mut().find(|t| t.label == lbl) {
          tab.url = normalized.clone();
        }
        return Ok(Self::builtin_browser_state_from_locked(&locked));
      }
    }
    let rect = {
      let locked = self.inner.lock().await;
      locked.builtin_browser_rect
    };
    let (px, py, pw, ph) = rect.unwrap_or((420.0, 52.0, 760.0, 680.0));
    self
      .set_builtin_browser_layout(app, true, px, py, pw, ph, Some(normalized), None, None, false)
      .await?
      .ok_or_else(|| "内置浏览器未返回导航状态".to_string())
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_control(&self, app: &AppHandle, action: String) -> Result<(), String> {
    let _ = self.ensure_builtin_browser_route_unblocked(app).await?;
    let Some(lbl) = self.active_builtin_browser_tab_label().await else {
      return Err("内置浏览器尚未就绪".to_string());
    };
    let Some(wv) = app.get_webview(&lbl) else {
      return Err("内置浏览器尚未就绪".to_string());
    };
    match action.trim() {
      "back" => {
        wv.eval("history.back();").map_err(|e| format!("后退失败: {e}"))?;
      }
      "forward" => {
        wv.eval("history.forward();").map_err(|e| format!("前进失败: {e}"))?;
      }
      "reload" => {
        wv.eval("location.reload();").map_err(|e| format!("刷新失败: {e}"))?;
      }
      "home" => {
        let parsed: url::Url = crate::builtin_browser::DEFAULT_BUILTIN_BROWSER_URL
          .parse()
          .map_err(|_| "主页地址无效".to_string())?;
        wv.navigate(parsed).map_err(|e| format!("返回主页失败: {e}"))?;
      }
      other => return Err(format!("不支持的浏览器控制动作: {other}")),
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_tabs_action(
    self: &Arc<Self>,
    app: &AppHandle,
    action: String,
    tab_id: Option<String>,
    url: Option<String>,
  ) -> Result<crate::builtin_browser::BuiltinBrowserState, String> {
    self.builtin_browser_tabs_action_scoped(app, action, tab_id, url, None).await
  }

  #[cfg(desktop)]
  pub(super) fn select_builtin_browser_tab_locked(state: &mut InnerState, tab: &str, muse_lease: Option<&str>) {
    if let Some(lease) = muse_lease {
      Self::set_muse_active_tab(state, lease, tab);
      // Persistent shares have their own selection even when the right pane is visible.
      if state.builtin_browser_active_tab_id.is_some() && (state.modal_active ||
        !state.builtin_browser_visible || Self::muse_persistent_background_sharing(state)) {
        return;
      }
    }
    state.builtin_browser_active_tab_id = Some(tab.to_owned());
  }

  #[cfg(desktop)]
  pub(super) async fn builtin_browser_tabs_action_scoped(
    self: &Arc<Self>,
    app: &AppHandle,
    action: String,
    tab_id: Option<String>,
    url: Option<String>,
    muse: Option<(&str, &str)>,
  ) -> Result<crate::builtin_browser::BuiltinBrowserState, String> {
    match action.trim() {
      "new" | "popup" => {
        let proxy = self.ensure_builtin_browser_route_unblocked(app).await?;
        let capped_target = {
          let mut locked = self.inner.lock().await;
          if let Some((lease, actor)) = muse {
            Self::validate_muse_tab_change(&locked, lease, actor, None)?;
            if locked.builtin_browser_tabs.len() >= crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS {
              return Err("内置浏览器已达到标签页上限".into());
            }
          }
          if action == "popup" && Self::muse_sharing(&locked) {
            return Ok(Self::builtin_browser_state_from_locked(&locked));
          }
          let target_url = url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|u| crate::builtin_browser::normalize_browser_url(u).ok())
            .unwrap_or_else(|| crate::builtin_browser::DEFAULT_BUILTIN_BROWSER_URL.to_string());
          if locked.builtin_browser_tabs.len() >= crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS {
            if action == "popup"
              && tab_id
                .as_deref()
                .is_some_and(|sid| locked.builtin_browser_active_tab_id.as_deref() != Some(sid))
            {
              return Err("内置浏览器已达到标签页上限，后台标签页无法覆盖当前页".into());
            }
            Some(target_url)
          } else {
            let seq = locked.builtin_browser_next_tab_seq.max(1);
            locked.builtin_browser_next_tab_seq = seq + 1;
            let new_id = format!("tab_{seq}");
            let new_label = format!("builtin_browser_tab_{seq}");
            locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
              id: new_id.clone(),
              label: new_label.clone(),
              url: target_url.clone(),
              title: "新标签页".to_string(),
            });
            if let Some((lease, _)) = muse {
              Self::add_muse_tab(&mut locked, lease, &new_id, &new_label);
            }
            let previous = locked.builtin_browser_active_tab_id.clone();
            Self::select_builtin_browser_tab_locked(&mut locked, &new_id, muse.map(|(lease, _)| lease));
            locked.builtin_browser_applied_proxy = proxy.as_ref().map(|u| u.to_string());
            let r = locked.builtin_browser_rect;
            let (px, py, pw, ph) = r.unwrap_or((420.0, 52.0, 760.0, 680.0));
            let dir = locked.app_data_dir.clone();
            let zoom = self.ui_zoom_factor();
            drop(locked);
            if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
              app,
              &dir,
              &new_id,
              &new_label,
              tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
              tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
              Some(&target_url),
              proxy.as_ref(),
              zoom,
            )
            .await
            {
              let mut locked = self.inner.lock().await;
              locked.builtin_browser_tabs.retain(|t| t.id != new_id);
              Self::forget_muse_tab(&mut locked, &new_id);
              if locked.builtin_browser_active_tab_id.as_ref() == Some(&new_id) {
                locked.builtin_browser_active_tab_id = previous.filter(|id| locked.builtin_browser_tabs.iter().any(|t| &t.id == id))
                  .or_else(|| locked.builtin_browser_tabs.last().map(|t| t.id.clone()));
              }
              Self::apply_desktop_layout_locked(app, &locked);
              let _ = app.emit_to("manager", "builtin-browser-state", Self::builtin_browser_state_from_locked(&locked));
              return Err(err);
            }
            let locked = self.inner.lock().await;
            Self::apply_desktop_layout_locked(app, &locked);
            let st = Self::builtin_browser_state_from_locked(&locked);
            let _ = app.emit_to("manager", "builtin-browser-state", &st);
            let _ = app.emit_to(
              "manager",
              "builtin-browser-nav",
              crate::builtin_browser::BuiltinBrowserNavEvent {
                url: st.url.clone(),
                title: st.title.clone(),
              },
            );
            return Ok(st);
          }
        };
        if let Some(u) = capped_target {
          return self.builtin_browser_navigate(app, u).await;
        }
        self.builtin_browser_get_state(app).await
      }
      "switch" => {
        let _ = self.ensure_builtin_browser_route_unblocked(app).await?;
        let tid = tab_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .ok_or_else(|| "缺少标签页 ID".to_string())?;
        let st = {
          let mut locked = self.inner.lock().await;
          if let Some((lease, actor)) = muse {
            Self::validate_muse_tab_change(&locked, lease, actor, Some(tid))?;
          }
          if !locked.builtin_browser_tabs.iter().any(|t| t.id == tid) {
            return Err("目标标签页已关闭".to_string());
          }
          if let Some(status @ DiscardedTab::Failed) = locked.builtin_browser_discarded_tabs.get_mut(tid) {
            *status = DiscardedTab::Idle;
          }
          Self::select_builtin_browser_tab_locked(&mut locked, tid, muse.map(|(lease, _)| lease));
          Self::apply_desktop_layout_locked(app, &locked);
          Self::builtin_browser_state_from_locked(&locked)
        };
        let _ = app.emit_to("manager", "builtin-browser-state", &st);
        let _ = app.emit_to(
          "manager",
          "builtin-browser-nav",
          crate::builtin_browser::BuiltinBrowserNavEvent {
            url: st.url.clone(),
            title: st.title.clone(),
          },
        );
        Ok(st)
      }
      "retry_recoverable" => {
        let proxy = self.ensure_builtin_browser_route_unblocked(app).await?;
        let target_rec_id = tab_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .ok_or_else(|| "缺少待恢复标签页 ID".to_string())?;
        let (rec, new_id, new_label, px, py, pw, ph, dir, zoom) = {
          let mut locked = self.inner.lock().await;
          if locked.builtin_browser_tabs.len() >= crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS {
            return Err(format!(
              "当前已达到最大标签页数（{} 个），请先关闭一个标签后再重试恢复",
              crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS
            ));
          }
          let rec = locked
            .builtin_browser_recoverable_tabs
            .iter()
            .find(|r| r.id == target_rec_id)
            .cloned()
            .ok_or_else(|| "未找到对应的待恢复标签页".to_string())?;
          let seq = locked.builtin_browser_next_tab_seq.max(1);
          locked.builtin_browser_next_tab_seq = seq + 1;
          let nid = format!("tab_{seq}");
          let nlbl = format!("builtin_browser_tab_{seq}");
          let (px, py, pw, ph) = locked
            .builtin_browser_rect
            .unwrap_or((420.0, 52.0, 760.0, 680.0));
          (
            rec,
            nid,
            nlbl,
            px,
            py,
            pw,
            ph,
            locked.app_data_dir.clone(),
            self.ui_zoom_factor(),
          )
        };
        if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
          app,
          &dir,
          &new_id,
          &new_label,
          tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
          tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
          Some(&rec.url),
          proxy.as_ref(),
          zoom,
        )
        .await
        {
          let bb_state = {
            let mut locked = self.inner.lock().await;
            if let Some(entry) = locked
              .builtin_browser_recoverable_tabs
              .iter_mut()
              .find(|r| r.id == rec.id)
            {
              entry.error = err.clone();
            }
            Self::builtin_browser_state_from_locked(&locked)
          };
          let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
          return Err(err);
        }
        let st = {
          let mut locked = self.inner.lock().await;
          locked
            .builtin_browser_recoverable_tabs
            .retain(|r| r.id != rec.id);
          locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
            id: new_id.clone(),
            label: new_label,
            url: rec.url,
            title: rec.title,
          });
          locked.builtin_browser_active_tab_id = Some(new_id);
          locked.builtin_browser_applied_proxy = proxy.as_ref().map(|u| u.to_string());
          Self::apply_desktop_layout_locked(app, &locked);
          Self::builtin_browser_state_from_locked(&locked)
        };
        let _ = app.emit_to("manager", "builtin-browser-state", &st);
        let _ = app.emit_to(
          "manager",
          "builtin-browser-nav",
          crate::builtin_browser::BuiltinBrowserNavEvent {
            url: st.url.clone(),
            title: st.title.clone(),
          },
        );
        Ok(st)
      }
      "dismiss_recoverable" => {
        let st = {
          let mut locked = self.inner.lock().await;
          match tab_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some("*") | None => locked.builtin_browser_recoverable_tabs.clear(),
            Some(tid) => locked
              .builtin_browser_recoverable_tabs
              .retain(|r| r.id != tid),
          }
          Self::builtin_browser_state_from_locked(&locked)
        };
        let _ = app.emit_to("manager", "builtin-browser-state", &st);
        Ok(st)
      }
      "close" => {
        let (closed_label, st) = {
          let mut locked = self.inner.lock().await;
          if locked.builtin_browser_tabs.len() <= 1 {
            return Ok(Self::builtin_browser_state_from_locked(&locked));
          }
          let target_id = tab_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| locked.builtin_browser_active_tab_id.clone())
            .unwrap_or_default();
          let Some(pos) = locked
            .builtin_browser_tabs
            .iter()
            .position(|t| t.id == target_id)
          else {
            return Ok(Self::builtin_browser_state_from_locked(&locked));
          };
          let removed = locked.builtin_browser_tabs.remove(pos);
          Self::forget_muse_tab(&mut locked, &removed.id);
          Self::forget_plugin_tab_locked(&mut locked, &removed.id);
          if locked.builtin_browser_active_tab_id.as_deref() == Some(removed.id.as_str()) {
            let next_idx = pos.min(locked.builtin_browser_tabs.len().saturating_sub(1));
            locked.builtin_browser_active_tab_id =
              locked.builtin_browser_tabs.get(next_idx).map(|t| t.id.clone());
          }
          Self::apply_desktop_layout_locked(app, &locked);
          (removed.label, Self::builtin_browser_state_from_locked(&locked))
        };
        if let Some(wv) = app.get_webview(&closed_label) {
          let _ = wv.hide();
          let _ = wv.close();
        }
        let _ = app.emit_to("manager", "builtin-browser-state", &st);
        let _ = app.emit_to(
          "manager",
          "builtin-browser-nav",
          crate::builtin_browser::BuiltinBrowserNavEvent {
            url: st.url.clone(),
            title: st.title.clone(),
          },
        );
        Ok(st)
      }
      other => Err(format!("不支持的标签页动作: {other}")),
    }
  }

  #[cfg(desktop)]
  pub(super) fn forget_plugin_tab_locked(locked: &mut InnerState, tab_id: &str) {
    crate::muse_native_bridge::forget_native_tab(tab_id);
    locked.builtin_browser_discarded_tabs.remove(tab_id);
    locked.builtin_browser_tab_last_active_ms.remove(tab_id);
    let rt = &mut locked.muse_plugin_state;
    rt.observations.retain(|_, (id, _)| id != tab_id);
    rt.tab_last_used_ms.remove(tab_id);
    rt.tab_activities.remove(tab_id);
    for list in rt.caller_tabs.values_mut() {
      list.retain(|t| t != tab_id);
    }
    rt.caller_tabs.retain(|_, list| !list.is_empty());
    let cleared_callers: Vec<String> = rt
      .caller_active_tab
      .iter()
      .filter_map(|(k, v)| (v == tab_id).then(|| k.clone()))
      .collect();
    for caller in cleared_callers {
      if let Some(next_tab) = rt.caller_tabs.get(&caller).and_then(|l| l.first()).cloned() {
        rt.caller_active_tab.insert(caller, next_tab);
      } else {
        rt.caller_active_tab.remove(&caller);
      }
    }
  }

  #[cfg(desktop)]
  pub(crate) async fn close_builtin_browser_tab_internal(
    self: &Arc<Self>,
    app: &AppHandle,
    tab_id: &str,
  ) {
    let closed_label = {
      let mut locked = self.inner.lock().await;
      let Some(pos) = locked
        .builtin_browser_tabs
        .iter()
        .position(|t| t.id == tab_id)
      else {
        return;
      };
      let removed = locked.builtin_browser_tabs.remove(pos);
      Self::forget_muse_tab(&mut locked, &removed.id);
      Self::forget_plugin_tab_locked(&mut locked, &removed.id);
      if locked.builtin_browser_active_tab_id.as_deref() == Some(removed.id.as_str()) {
        let next_idx = pos.min(locked.builtin_browser_tabs.len().saturating_sub(1));
        locked.builtin_browser_active_tab_id = locked
          .builtin_browser_tabs
          .get(next_idx)
          .map(|t| t.id.clone());
      }
      Self::apply_desktop_layout_locked(app, &locked);
      removed.label
    };
    if let Some(wv) = app.get_webview(&closed_label) {
      let _ = wv.hide();
      let _ = wv.close();
    }
    let st = {
      let locked = self.inner.lock().await;
      Self::builtin_browser_state_from_locked(&locked)
    };
    let _ = app.emit_to("manager", "builtin-browser-state", &st);
  }

  /// 选出可以卸载网页的后台标签（纯逻辑，便于测试）：不是当前标签、尚未卸载、不归 Muse 操作、
  /// 是普通网页，且闲置超过 `idle_ms`（为 None 时表示内存紧张，不看闲置时长）。
  #[cfg_attr(not(desktop), allow(dead_code))]
  pub(super) fn pick_discardable_builtin_tabs(
    tabs: &[(String, String, String)],
    active_tab_id: Option<&str>,
    already_discarded: &HashMap<String, DiscardedTab>,
    protected: &HashSet<String>,
    last_active_ms: &HashMap<String, u64>,
    now: u64,
    idle_ms: Option<u64>,
  ) -> Vec<(String, String)> {
    tabs
      .iter()
      .filter(|(id, _, url)| {
        Some(id.as_str()) != active_tab_id
          && !already_discarded.contains_key(id)
          && !protected.contains(id)
          && (url.starts_with("http://") || url.starts_with("https://"))
      })
      .filter(|(id, _, _)| match idle_ms {
        None => true,
        Some(ms) => last_active_ms
          .get(id)
          .is_some_and(|last| now.saturating_sub(*last) >= ms),
      })
      .map(|(id, label, _)| (id.clone(), label.clone()))
      .collect()
  }

  /// 卸载闲置后台标签的网页以释放内存（每个约 300–500MB）：标签、标题和地址保留，切回时重新加载。
  /// 与 Muse 共享期间不卸载，Muse 正在操作的标签也不卸载。返回卸载数量。
  #[cfg(desktop)]
  pub(super) fn discard_idle_builtin_tabs_locked(
    app: &AppHandle,
    locked: &mut InnerState,
    now: u64,
    idle_ms: Option<u64>,
  ) -> usize {
    let active = locked
      .builtin_browser_active_tab_id
      .clone()
      .or_else(|| locked.builtin_browser_tabs.first().map(|t| t.id.clone()));
    if let Some(id) = &active {
      locked.builtin_browser_tab_last_active_ms.insert(id.clone(), now);
    }
    // 第一次见到的标签从现在开始计闲置时间。
    for tab in &locked.builtin_browser_tabs {
      locked
        .builtin_browser_tab_last_active_ms
        .entry(tab.id.clone())
        .or_insert(now);
    }
    if Self::muse_sharing(locked) {
      return 0;
    }
    let mut protected: HashSet<String> = locked
      .muse_plugin_state
      .caller_tabs
      .values()
      .flatten()
      .cloned()
      .collect();
    for tab in &locked.builtin_browser_tabs {
      if crate::muse_native_bridge::lookup_native_tab_owner(&tab.id).is_some() {
        protected.insert(tab.id.clone());
      }
    }
    let tabs: Vec<(String, String, String)> = locked
      .builtin_browser_tabs
      .iter()
      .map(|t| (t.id.clone(), t.label.clone(), t.url.clone()))
      .collect();
    let victims = Self::pick_discardable_builtin_tabs(
      &tabs,
      active.as_deref(),
      &locked.builtin_browser_discarded_tabs,
      &protected,
      &locked.builtin_browser_tab_last_active_ms,
      now,
      idle_ms,
    );
    for (id, label) in &victims {
      if let Some(wv) = app.get_webview(label) {
        let _ = wv.hide();
        let _ = wv.close();
      }
      locked.builtin_browser_discarded_tabs.insert(id.clone(), DiscardedTab::Idle);
    }
    victims.len()
  }

  #[cfg(desktop)]
  pub(super) async fn discard_idle_builtin_tabs(self: &Arc<Self>, app: &AppHandle, idle_ms: Option<u64>) {
    let st = {
      let mut locked = self.inner.lock().await;
      let n = Self::discard_idle_builtin_tabs_locked(app, &mut locked, now_ms(), idle_ms);
      if n == 0 {
        return;
      }
      crate::applog!("[memory] unloaded {n} idle built-in browser tab(s)");
      Self::builtin_browser_state_from_locked(&locked)
    };
    let _ = app.emit_to("manager", "builtin-browser-state", &st);
  }

  #[cfg(desktop)]
  async fn mark_tab_restore_failed(&self, app: &AppHandle, tab: &BuiltinBrowserTabEntry) {
    let (snapshot, state) = {
      let mut locked = self.inner.lock().await;
      if !locked.builtin_browser_tabs.iter().any(|t| t.id == tab.id && t.label == tab.label)
        || locked.builtin_browser_discarded_tabs.get(&tab.id) != Some(&DiscardedTab::Restoring)
      {
        return;
      }
      locked.builtin_browser_discarded_tabs.insert(tab.id.clone(), DiscardedTab::Failed);
      locked.notice = Some("恢复网页失败，请检查网络后再次点击该标签页重试".into());
      (Self::snapshot_from_locked(&locked), Self::builtin_browser_state_from_locked(&locked))
    };
    self.emit_snapshot(app, &snapshot);
    Self::emit_to_shell(app, "builtin-browser-state", &state);
  }

  /// 标签 ID 不变。失败后只在用户再次选择时重试，避免每次布局都重新创建视图。
  #[cfg(desktop)]
  pub(super) async fn restore_discarded_builtin_tab(self: &Arc<Self>, app: &AppHandle, tab_id: String) {
    let prep = {
      let mut locked = self.inner.lock().await;
      if locked.builtin_browser_discarded_tabs.get(&tab_id) != Some(&DiscardedTab::Idle) {
        return;
      }
      let Some(tab) = locked.builtin_browser_tabs.iter().find(|t| t.id == tab_id).cloned() else {
        return;
      };
      if app.get_webview(&tab.label).is_some() {
        locked.builtin_browser_discarded_tabs.remove(&tab_id);
        return;
      }
      locked.builtin_browser_discarded_tabs.insert(tab_id.clone(), DiscardedTab::Restoring);
      let seq = locked.builtin_browser_next_tab_seq.max(1);
      locked.builtin_browser_next_tab_seq = seq + 1;
      let (px, py, pw, ph) = locked
        .builtin_browser_rect
        .unwrap_or((420.0, 52.0, 760.0, 680.0));
      (
        tab,
        format!("builtin_browser_tab_{seq}"),
        (px, py, pw, ph),
        locked.app_data_dir.clone(),
        self.ui_zoom_factor(),
      )
    };
    let (tab, new_label, (px, py, pw, ph), dir, zoom) = prep;
    let proxy = match self.ensure_builtin_browser_route_unblocked(app).await {
      Ok(p) => p,
      Err(_) => {
        self.mark_tab_restore_failed(app, &tab).await;
        return;
      }
    };
    let created = crate::builtin_browser::create_builtin_browser_tab_webview(
      app,
      &dir,
      &tab.id,
      &new_label,
      tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
      tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
      Some(&tab.url),
      proxy.as_ref(),
      zoom,
    )
    .await;
    if created.is_err() {
      self.mark_tab_restore_failed(app, &tab).await;
      return;
    }
    let st = {
      let mut locked = self.inner.lock().await;
      let Some(entry) = locked.builtin_browser_tabs.iter_mut().find(|t| t.id == tab_id && t.label == tab.label) else {
        drop(locked);
        if let Some(wv) = app.get_webview(&new_label) {
          let _ = wv.close();
        }
        return;
      };
      entry.label = new_label;
      locked.builtin_browser_discarded_tabs.remove(&tab_id);
      locked.builtin_browser_tab_last_active_ms.insert(tab_id, now_ms());
      locked.builtin_browser_applied_proxy = proxy.as_ref().map(|u| u.to_string());
      Self::apply_desktop_layout_locked(app, &locked);
      Self::builtin_browser_state_from_locked(&locked)
    };
    let _ = app.emit_to("manager", "builtin-browser-state", &st);
  }

  #[cfg(desktop)]
  pub(crate) async fn handle_builtin_browser_popup(
    self: &Arc<Self>,
    app: &AppHandle,
    source_tab_id: &str,
    url: String,
  ) -> Result<(), String> {
    if crate::muse_native_bridge::lookup_native_tab_owner(source_tab_id).is_some() {
      return crate::muse_native_bridge::adopt_popup_for_native_tab(source_tab_id, app, url).await;
    }

    let plugin_caller_opt = {
      let locked = self.inner.lock().await;
      locked
        .muse_plugin_state
        .caller_tabs
        .iter()
        .find_map(|(caller, list)| {
          list
            .iter()
            .any(|t| t == source_tab_id)
            .then(|| caller.clone())
        })
    };
    if let Some(caller_id) = plugin_caller_opt {
      return self
        .create_background_builtin_browser_tab_for_muse(app, &caller_id, Some(url))
        .await
        .map(|_| ());
    }

    let share_info = {
      let locked = self.inner.lock().await;
      Self::muse_share_active_lease_for_tab_locked(&locked, source_tab_id)
    };
    if let Some((lease_id, persistent_bg)) = share_info {
      let proxy = self.ensure_builtin_browser_route_unblocked(app).await?;
      let target_url = crate::builtin_browser::normalize_browser_url(url.trim())?;
      let (new_id, new_label, px, py, pw, ph, dir, zoom, previous, update_user_active) = {
        let mut locked = self.inner.lock().await;
        if locked.builtin_browser_tabs.len() >= crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS {
          return Err("内置浏览器已达到标签页上限，无法打开后台弹窗".into());
        }
        let seq = locked.builtin_browser_next_tab_seq.max(1);
        locked.builtin_browser_next_tab_seq = seq + 1;
        let new_id = format!("tab_{seq}");
        let new_label = format!("builtin_browser_tab_{seq}");
        locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
          id: new_id.clone(),
          label: new_label.clone(),
          url: target_url.clone(),
          title: "新标签页".to_string(),
        });
        Self::add_muse_tab(&mut locked, &lease_id, &new_id, &new_label);
        let previous = locked.builtin_browser_active_tab_id.clone();
        let update_user_active = if persistent_bg
          || locked.modal_active
          || !locked.builtin_browser_visible
          || locked.builtin_browser_active_tab_id.as_deref() != Some(source_tab_id)
        {
          if locked.builtin_browser_active_tab_id.is_none() {
            locked.builtin_browser_active_tab_id = Some(new_id.clone());
          }
          false
        } else {
          locked.builtin_browser_active_tab_id = Some(new_id.clone());
          true
        };
        locked.builtin_browser_applied_proxy = proxy.as_ref().map(|u| u.to_string());
        let (px, py, pw, ph) = locked
          .builtin_browser_rect
          .unwrap_or((420.0, 52.0, 760.0, 680.0));
        let dir = locked.app_data_dir.clone();
        let zoom = self.ui_zoom_factor();
        (new_id, new_label, px, py, pw, ph, dir, zoom, previous, update_user_active)
      };

      if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
        app,
        &dir,
        &new_id,
        &new_label,
        tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
        tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
        Some(&target_url),
        proxy.as_ref(),
        zoom,
      )
      .await
      {
        let mut locked = self.inner.lock().await;
        locked.builtin_browser_tabs.retain(|t| t.id != new_id);
        Self::forget_muse_tab(&mut locked, &new_id);
        if update_user_active && locked.builtin_browser_active_tab_id.as_ref() == Some(&new_id) {
          locked.builtin_browser_active_tab_id = previous
            .filter(|id| locked.builtin_browser_tabs.iter().any(|t| &t.id == id))
            .or_else(|| locked.builtin_browser_tabs.last().map(|t| t.id.clone()));
        }
        Self::apply_desktop_layout_locked(app, &locked);
        let _ = app.emit_to(
          "manager",
          "builtin-browser-state",
          Self::builtin_browser_state_from_locked(&locked),
        );
        return Err(err);
      }

      let locked = self.inner.lock().await;
      Self::apply_desktop_layout_locked(app, &locked);
      let st = Self::builtin_browser_state_from_locked(&locked);
      let _ = app.emit_to("manager", "builtin-browser-state", &st);
      return Ok(());
    }

    self
      .builtin_browser_tabs_action(
        app,
        "popup".to_string(),
        Some(source_tab_id.to_string()),
        Some(url),
      )
      .await
      .map(|_| ())
  }

  /// Create a dedicated background tab for a Muse caller without stealing focus or
  /// clobbering the user's currently viewed active tab. If the 16-tab cap is reached,
  /// evicts the least-recently-used idle tab owned by another Muse caller.
  #[cfg(desktop)]
  pub(crate) async fn create_background_builtin_browser_tab_for_muse(
    self: &Arc<Self>,
    app: &AppHandle,
    caller_id: &str,
    initial_url: Option<String>,
  ) -> Result<(tauri::Webview, String, String), String> {
    let _create_guard = self.muse_plugin_tab_create_lock.lock().await;
    let proxy = self.ensure_builtin_browser_route_unblocked(app).await?;

    let target_url = match initial_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      Some(u) if u.eq_ignore_ascii_case("about:blank") => "about:blank".to_string(),
      Some(u) => crate::builtin_browser::normalize_browser_url(u)
        .unwrap_or_else(|_| crate::builtin_browser::DEFAULT_BUILTIN_BROWSER_URL.to_string()),
      None => crate::builtin_browser::DEFAULT_BUILTIN_BROWSER_URL.to_string(),
    };

    let evict_candidate = {
      let locked = self.inner.lock().await;
      if locked.builtin_browser_tabs.len() >= crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS {
        Self::select_lru_evictable_muse_tab_locked(&locked, caller_id)
      } else {
        None
      }
    };
    if let Some(evict_id) = evict_candidate {
      self.close_builtin_browser_tab_internal(app, &evict_id).await;
    }

    let (new_id, new_label, px, py, pw, ph, dir, zoom) = {
      let mut locked = self.inner.lock().await;
      if locked.builtin_browser_tabs.len() >= crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS {
        return Err(format!(
          "内置浏览器已达到最大标签页上限（{} 个），请关闭不需要的标签后重试",
          crate::builtin_browser::MAX_BUILTIN_BROWSER_TABS
        ));
      }
      let seq = locked.builtin_browser_next_tab_seq.max(1);
      locked.builtin_browser_next_tab_seq = seq + 1;
      let new_id = format!("tab_{seq}");
      let new_label = format!("builtin_browser_tab_{seq}");
      locked.builtin_browser_tabs.push(BuiltinBrowserTabEntry {
        id: new_id.clone(),
        label: new_label.clone(),
        url: target_url.clone(),
        title: "新标签页".to_string(),
      });
      if locked.builtin_browser_active_tab_id.is_none() {
        locked.builtin_browser_active_tab_id = Some(new_id.clone());
      }
      locked.builtin_browser_applied_proxy = proxy.as_ref().map(|u| u.to_string());
      let (px, py, pw, ph) = locked
        .builtin_browser_rect
        .unwrap_or((420.0, 52.0, 760.0, 680.0));
      let dir = locked.app_data_dir.clone();
      let zoom = self.ui_zoom_factor();
      (new_id, new_label, px, py, pw, ph, dir, zoom)
    };

    if let Err(err) = crate::builtin_browser::create_builtin_browser_tab_webview(
      app,
      &dir,
      &new_id,
      &new_label,
      tauri::LogicalPosition::new(px.max(0.0), py.max(0.0)),
      tauri::LogicalSize::new(pw.max(41.0), ph.max(41.0)),
      Some(&target_url),
      proxy.as_ref(),
      zoom,
    )
    .await
    {
      let mut locked = self.inner.lock().await;
      locked.builtin_browser_tabs.retain(|t| t.id != new_id);
      Self::forget_muse_tab(&mut locked, &new_id);
      Self::forget_plugin_tab_locked(&mut locked, &new_id);
      if locked.builtin_browser_active_tab_id.as_deref() == Some(new_id.as_str()) {
        locked.builtin_browser_active_tab_id =
          locked.builtin_browser_tabs.last().map(|t| t.id.clone());
      }
      Self::apply_desktop_layout_locked(app, &locked);
      let _ = app.emit_to(
        "manager",
        "builtin-browser-state",
        Self::builtin_browser_state_from_locked(&locked),
      );
      return Err(err);
    }

    let wv = {
      let mut locked = self.inner.lock().await;
      if !locked.builtin_browser_tabs.iter().any(|t| t.id == new_id && t.label == new_label) {
        drop(locked);
        Self::close_webview_labels(app, &[new_label]);
        return Err("新建标签页已关闭或重建".into());
      }
      let now_ms_val = super::now_ms();
      let rt = &mut locked.muse_plugin_state;
      let list = rt.caller_tabs.entry(caller_id.to_string()).or_default();
      if !list.iter().any(|t| t == &new_id) {
        list.push(new_id.clone());
      }
      rt.caller_active_tab
        .insert(caller_id.to_string(), new_id.clone());
      rt.tab_last_used_ms.insert(new_id.clone(), now_ms_val);
      rt.track_tab(caller_id, &new_id, "create", crate::builtin_browser::MuseTabPhase::Created);
      Self::apply_desktop_layout_locked(app, &locked);
      let st = Self::builtin_browser_state_from_locked(&locked);
      let _ = app.emit_to("manager", "builtin-browser-state", &st);
      app
        .get_webview(&new_label)
        .ok_or_else(|| "未能获取新建标签页视图".to_string())?
    };

    Ok((wv, new_id, new_label))
  }

  #[cfg(desktop)]
  async fn rollback_builtin_browser_proxy(
    &self,
    app: &AppHandle,
    prev_mode: &str,
    persist_disk: bool,
    should_resync_routes: bool,
  ) {
    let (rb_rev, pools, relay, accounts) = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.builtin_browser_proxy_mode = prev_mode.to_string();
      Self::set_cached_builtin_browser_proxy_mode(prev_mode);
      let rev = if persist_disk {
        Some(self.bump_store_disk_revision())
      } else {
        None
      };
      (
        rev,
        locked.store.proxy_pools.clone(),
        locked.store.settings.relay_proxy.clone(),
        locked.store.accounts.clone(),
      )
    };
    if let Some(rev) = rb_rev {
      let _ = self.persist_store_serialized(rev).await;
    }
    if should_resync_routes {
      let _ = crate::singbox_sidecar::sync_runtime(app, &pools, &relay, &accounts).await;
      Self::collect_and_sync_all_pool_routes_awaited(&pools, &accounts).await;
    }
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_set_proxy(
    self: &Arc<Self>,
    app: &AppHandle,
    proxy_mode: String,
  ) -> Result<ManagerSnapshot, String> {
    let clean_mode = if proxy_mode.trim().is_empty() {
      "system".to_string()
    } else {
      proxy_mode.trim().to_string()
    };
    let _proxy_guard = self.proxy_config_lock.lock().await;
    let prev_cached_mode = Self::get_cached_builtin_browser_proxy_mode();
    let mut synced_runtime = false;
    if clean_mode.starts_with("pool:") {
      let (pools, relay, accounts) = {
        let locked = self.inner.lock().await;
        (
          locked.store.proxy_pools.clone(),
          locked.store.settings.relay_proxy.clone(),
          locked.store.accounts.clone(),
        )
      };
      Self::set_cached_builtin_browser_proxy_mode(&clean_mode);
      if let Err(err) = crate::singbox_sidecar::sync_runtime(app, &pools, &relay, &accounts).await {
        Self::set_cached_builtin_browser_proxy_mode(&prev_cached_mode);
        return Err(err);
      }
      synced_runtime = true;
    }
    let (proxy_url, old_tabs, save_rev, prev_mode) = {
      let mut locked = self.inner.lock().await;
      let prev_mode = locked.store.settings.builtin_browser_proxy_mode.clone();
      locked.store.settings.builtin_browser_proxy_mode = clean_mode.clone();
      let active_key = locked.active_slot.as_ref().map(|s| &s.account_key);
      let resolved = match Self::resolve_builtin_browser_proxy_locked(&locked.store, active_key) {
        Ok(p) => p,
        Err(err) => {
          drop(locked);
          self
            .rollback_builtin_browser_proxy(
              app,
              &prev_mode,
              false,
              synced_runtime || prev_mode.starts_with("pool:"),
            )
            .await;
          return Err(err);
        }
      };
      Self::set_cached_builtin_browser_proxy_mode(&clean_mode);
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      (resolved, locked.builtin_browser_tabs.clone(), save_rev, prev_mode)
    };
    let should_resync_routes = synced_runtime || prev_mode.starts_with("pool:");
    if let Err(err) = self.persist_store_serialized(save_rev).await {
      self
        .rollback_builtin_browser_proxy(app, &prev_mode, false, should_resync_routes)
        .await;
      return Err(err);
    }

    #[cfg(target_os = "macos")]
    {
      let mac_seq = self
        .builtin_browser_proxy_rebuild_seq
        .fetch_add(1, Ordering::SeqCst)
        + 1;
      for tab in &old_tabs {
        if let Some(wv) = app.get_webview(&tab.label) {
          if let Err(err) = crate::platform::configure_desktop_proxy(&wv, proxy_url.clone()).await {
            self
              .rollback_builtin_browser_proxy(app, &prev_mode, true, should_resync_routes)
              .await;
            return Err(err);
          }
          break;
        }
      }
      let has_blocked = {
        let mut locked = self.inner.lock().await;
        locked.builtin_browser_proxy_blocked_error = None;
        locked.builtin_browser_applied_proxy = proxy_url.as_ref().map(|u| u.to_string());
        locked.notice = Some("已更新内置浏览器代理配置".to_string());
        !locked.builtin_browser_blocked_tabs.is_empty()
      };
      if has_blocked {
        self
          .restore_blocked_builtin_browser_tabs(app, proxy_url.as_ref(), Some(mac_seq))
          .await;
      }
    }
    #[cfg(windows)]
    {
      let _ = old_tabs;
      let rebuild_seq = self
        .builtin_browser_proxy_rebuild_seq
        .fetch_add(1, Ordering::SeqCst)
        + 1;
      let outcome = self
        .rebuild_windows_builtin_browser_tabs(app, proxy_url.as_ref(), rebuild_seq)
        .await;
      match outcome {
        WindowsBuiltinRebuildOutcome::NoTabs => {
          let has_blocked = {
            let mut locked = self.inner.lock().await;
            locked.builtin_browser_proxy_blocked_error = None;
            locked.builtin_browser_applied_proxy = proxy_url.as_ref().map(|u| u.to_string());
            locked.notice = Some("已更新内置浏览器代理配置".to_string());
            !locked.builtin_browser_blocked_tabs.is_empty()
          };
          if has_blocked {
            self
              .restore_blocked_builtin_browser_tabs(app, proxy_url.as_ref(), Some(rebuild_seq))
              .await;
          }
        }
        WindowsBuiltinRebuildOutcome::Succeeded { .. } => {
          let has_blocked = {
            let mut locked = self.inner.lock().await;
            locked.notice = Some("已切换内置浏览器代理并恢复各标签页滚动位置".to_string());
            !locked.builtin_browser_blocked_tabs.is_empty()
          };
          if has_blocked {
            self
              .restore_blocked_builtin_browser_tabs(app, proxy_url.as_ref(), Some(rebuild_seq))
              .await;
          }
        }
        WindowsBuiltinRebuildOutcome::PartialFailure { .. } => {
          let has_blocked = {
            let locked = self.inner.lock().await;
            !locked.builtin_browser_blocked_tabs.is_empty()
          };
          if has_blocked {
            self
              .restore_blocked_builtin_browser_tabs(app, proxy_url.as_ref(), Some(rebuild_seq))
              .await;
          }
        }
        WindowsBuiltinRebuildOutcome::AllFailed { first_error, .. } => {
          let (snap, bb_state) = {
            let locked = self.inner.lock().await;
            (
              Self::snapshot_from_locked(&locked),
              Self::builtin_browser_state_from_locked(&locked),
            )
          };
          self.emit_snapshot(app, &snap);
          let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
          return Err(first_error);
        }
        WindowsBuiltinRebuildOutcome::Superseded => {
          let bb_state = {
            let locked = self.inner.lock().await;
            Self::builtin_browser_state_from_locked(&locked)
          };
          let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
          return Ok(self.get_snapshot().await);
        }
      }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (proxy_url, old_tabs);

    let (snap, bb_state) = {
      let locked = self.inner.lock().await;
      (
        Self::snapshot_from_locked(&locked),
        Self::builtin_browser_state_from_locked(&locked),
      )
    };
    self.emit_snapshot(app, &snap);
    let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
    Ok(snap)
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_toggle_bookmark(
    &self,
    app: &AppHandle,
    title: Option<String>,
    url: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    let raw_url = match url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      Some(u) => u.to_string(),
      None => self.builtin_browser_get_state(app).await?.url,
    };
    let normalized = crate::builtin_browser::normalize_browser_url(&raw_url)?;
    let fallback_title = title
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string)
      .unwrap_or_else(|| normalized.clone());

    let snap = {
      let mut locked = self.inner.lock().await;
      if let Some(pos) = locked
        .store
        .settings
        .builtin_browser_bookmarks
        .iter()
        .position(|b| b.url == normalized)
      {
        locked.store.settings.builtin_browser_bookmarks.remove(pos);
        locked.notice = Some("已从内置浏览器书签移除".to_string());
      } else {
        locked
          .store
          .settings
          .builtin_browser_bookmarks
          .push(crate::storage::BuiltinBrowserBookmark {
            id: Uuid::new_v4().hyphenated().to_string(),
            title: fallback_title.chars().take(40).collect(),
            url: normalized,
          });
        if locked.store.settings.builtin_browser_bookmarks.len() > 30 {
          locked.store.settings.builtin_browser_bookmarks.remove(0);
        }
        locked.notice = Some("已收藏到内置浏览器书签".to_string());
      }
      self.schedule_debounced_store_save();
      self.mark_store_dirty();
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  #[cfg(desktop)]
  pub async fn builtin_browser_quick_action(
    self: &Arc<Self>,
    app: &AppHandle,
    action: String,
    group_id: Option<String>,
    selection_text: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    let state = self.builtin_browser_get_state(app).await?;
    let active_wv = match self.active_builtin_browser_tab_label().await {
      Some(lbl) => app.get_webview(&lbl),
      None => None,
    };

    match action.trim() {
      "save_note" => {
        let sel = selection_text
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty());
        let (title, content, src_url) = if let Some(s) = sel {
          let page_t = if state.title.trim().is_empty() {
            "网页划词摘录"
          } else {
            state.title.trim()
          };
          (
            format!("{page_t} · 摘录").chars().take(80).collect::<String>(),
            format!("> 来源：[{}]({})\n\n{}", page_t, state.url, s),
            state.url.clone(),
          )
        } else if let Some(wv) = active_wv {
          let page = crate::builtin_browser::capture_builtin_browser_snapshot(&wv).await?;
          let t = if page.title.trim().is_empty() {
            page.url.clone()
          } else {
            page.title.trim().to_string()
          };
          let clip: String = page.text.chars().take(4000).collect();
          (
            t.chars().take(80).collect::<String>(),
            format!("来源：{}\n\n{}", page.url, clip),
            page.url,
          )
        } else {
          return Err("内置浏览器尚未打开网页".to_string());
        };
        let snap = self
          .upsert_note(
            app,
            None,
            &title,
            &content,
            vec!["网页收藏".to_string()],
            false,
            Some(&src_url),
          )
          .await?;
        self.emit_snapshot(app, &snap);
        Ok(snap)
      }
      "share_group" => {
        let target_gid = {
          let locked = self.inner.lock().await;
          group_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|gid| locked.store.group_chats.iter().find(|g| g.id == gid))
            .or_else(|| {
              locked
                .active_group_id
                .as_deref()
                .and_then(|gid| locked.store.group_chats.iter().find(|g| g.id == gid))
            })
            .or_else(|| locked.store.group_chats.first())
            .map(|g| g.id.clone())
            .ok_or_else(|| "请先创建一个群聊后再分享网页".to_string())?
        };
        let wv = active_wv.ok_or_else(|| "内置浏览器尚未打开网页".to_string())?;
        let page = crate::builtin_browser::capture_builtin_browser_snapshot(&wv).await?;
        let title = if page.title.trim().is_empty() {
          page.url.as_str()
        } else {
          page.title.trim()
        };
        let excerpt: String = page.text.chars().take(2400).collect();
        let prompt = format!(
          "请各位一起阅读我在内置浏览器打开的以下网页，并从各自角度给出核心重点与分析：\n标题：{title}\n链接：{}\n\n正文摘录：\n{excerpt}",
          page.url
        );
        let (snap, _) = self
          .send_group_message_inner(app, target_gid, prompt, None, None, None, None, false)
          .await?;
        Ok(snap)
      }
      "handoff_mobile" => {
        let wv = active_wv.ok_or_else(|| "内置浏览器尚未打开网页".to_string())?;
        let page = crate::builtin_browser::capture_builtin_browser_snapshot(&wv).await?;
        let base_title = if page.title.trim().is_empty() {
          page.url.trim().to_string()
        } else {
          page.title.trim().to_string()
        };
        let note_title: String = format!("📱 跨端接力 · {base_title}").chars().take(80).collect();
        let clip: String = page.text.chars().take(4500).collect();
        let content = format!(
          "来源：[{}]({})\n> 已从电脑端内置浏览器置顶接力至手机继续阅读\n\n{}",
          base_title, page.url, clip
        );
        let snap = self
          .upsert_note(
            app,
            None,
            &note_title,
            &content,
            vec!["跨端接力".to_string(), "内置浏览器".to_string()],
            true,
            Some(&page.url),
          )
          .await?;
        self.emit_snapshot(app, &snap);
        Ok(snap)
      }
      other => Err(format!("不支持的快捷操作: {other}")),
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn builtin_browser_add_monitor(
    self: &Arc<Self>,
    app: &AppHandle,
    title: Option<String>,
    url: Option<String>,
    every_mins: u32,
    notify_im: bool,
    monitor_condition: Option<String>,
  ) -> Result<ManagerSnapshot, String> {
    let raw_url = match url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      Some(u) => u.to_string(),
      None => {
        #[cfg(desktop)]
        {
          self.builtin_browser_get_state(app).await?.url
        }
        #[cfg(not(desktop))]
        {
          return Err("请输入要巡检的网页地址".to_string());
        }
      }
    };
    let normalized = crate::builtin_browser::normalize_browser_url(&raw_url)?;
    let clean_title = title
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(ToString::to_string)
      .unwrap_or_else(|| format!("巡检：{normalized}"));
    let clean_condition = monitor_condition
      .as_deref()
      .map(str::trim)
      .filter(|s| !s.is_empty())
      .map(|s| s.chars().take(240).collect::<String>());
    let mins = every_mins.clamp(1, 10_080);

    let (task_id, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let default_key = locked
        .active_slot
        .as_ref()
        .map(|s| s.account_key.clone())
        .or_else(|| locked.store.last_committed.clone())
        .or_else(|| {
          locked.store.accounts.first().map(|a| AccountKey {
            provider_id: a.provider_id.clone(),
            uuid: a.uuid.clone(),
          })
        })
        .unwrap_or(AccountKey {
          provider_id: ProviderId::muse(),
          uuid: "builtin_monitor".to_string(),
        });
      let tid = Uuid::new_v4().hyphenated().to_string();
      locked
        .store
        .scheduled_tasks
        .push(crate::storage::ScheduledTaskRecord {
          id: tid.clone(),
          title: clean_title.chars().take(60).collect(),
          provider_id: default_key.provider_id,
          account_uuid: default_key.uuid,
          prompt: format!("监控网页内容变化：{normalized}"),
          schedule: crate::storage::ScheduledTaskSchedule::Interval {
            every_mins: mins.min(u16::MAX as u32) as u16,
          },
          enabled: true,
          auto_failover_on_limit: false,
          notify_on_finish: true,
          last_run_at_ms: None,
          last_status: Some("正在建立基线…".to_string()),
          last_summary: None,
          monitor_url: Some(normalized),
          monitor_condition: clean_condition,
          last_content_hash: None,
          last_excerpt: None,
          prev_excerpt: None,
          notify_im_channels: notify_im,
          created_at_ms: now_ms(),
          mcp_server_ids: Vec::new(),
          mcp_allowed_tools: Vec::new(),
        });
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      locked.notice = Some("已加入网页定时巡检".to_string());
      (tid, save_rev, Self::snapshot_from_locked(&locked))
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);

    let mgr_bg = Arc::clone(self);
    let app_bg = app.clone();
    tauri::async_runtime::spawn(async move {
      let _ = mgr_bg.run_scheduled_task_now(&app_bg, &task_id).await;
    });

    Ok(snap)
  }

  #[cfg(desktop)]
  pub async fn set_builtin_browser_paused(&self, paused: bool) -> Result<bool, String> {
    self.builtin_browser_paused.store(paused, Ordering::Release);
    if !paused {
      self.builtin_browser_pause_notify.notify_waiters();
    }
    Ok(paused)
  }

  #[cfg(desktop)]
  pub async fn stop_builtin_browser_task(&self) -> Result<(), String> {
    self.builtin_browser_paused.store(false, Ordering::Release);
    self.builtin_browser_pause_notify.notify_waiters();
    if let Ok(mut guard) = self.builtin_browser_cancel.lock() {
      if let Some(tx) = guard.take() {
        let _ = tx.send(());
      }
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub async fn run_builtin_browser_chat(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_provider: String,
    account_uuid: String,
    message: String,
    history: Vec<crate::builtin_browser::BuiltinBrowserChatTurn>,
  ) -> Result<String, String> {
    let trimmed_goal = message.trim().to_string();
    if trimmed_goal.is_empty() {
      return Err("请输入聊天内容或要执行的浏览器指令".to_string());
    }
    let pid = ProviderId::parse(&raw_provider).ok_or_else(|| "无效的 AI 服务标识".to_string())?;
    let active_lbl = self
      .active_builtin_browser_tab_label()
      .await
      .ok_or_else(|| "内置浏览器尚未加载完成，请稍候 1 秒再发送".to_string())?;
    let Some(_) = app.get_webview(&active_lbl) else {
      return Err("内置浏览器尚未加载完成，请稍候 1 秒再发送".to_string());
    };

    let (max_steps, require_approval, proxy_url_opt) = {
      let mut locked = self.inner.lock().await;
      let cfg = locked.store.settings.browser_bridge.clone();
      let active_k = locked.active_slot.as_ref().map(|s| s.account_key.clone());
      let proxy = match Self::resolve_builtin_browser_proxy_locked(&locked.store, active_k.as_ref()) {
        Ok(p) => p,
        Err(err) => {
          let block_msg = format!("内置浏览器当前代理不可用，已阻止旧标签继续联网：{err}");
          let closed = Self::block_builtin_browser_tabs_locked(app, &mut locked, &block_msg);
          let bb_state = Self::builtin_browser_state_from_locked(&locked);
          drop(locked);
          Self::close_webview_labels(app, &closed);
          let _ = app.emit_to("manager", "builtin-browser-state", &bb_state);
          return Err(block_msg);
        }
      };
      if let Some(ref err) = locked.builtin_browser_proxy_blocked_error {
        return Err(err.clone());
      }
      (
        usize::from(cfg.max_agent_steps.clamp(1, 16)),
        cfg.require_approval_for_sensitive,
        proxy,
      )
    };

    let ownership = self.builtin_browser_ownership.clone().try_read_owned()
      .map_err(|_| "Muse 正在共享此标签页，请在原对话中操作")?;
    self.builtin_browser_paused.store(false, Ordering::Release);
    self.builtin_browser_pause_notify.notify_waiters();
    let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
    if let Ok(mut guard) = self.builtin_browser_cancel.lock() {
      if let Some(prev) = guard.replace(cancel_tx) {
        let _ = prev.send(());
      }
    }

    let task_id = Uuid::new_v4().hyphenated().to_string();
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    let tid = task_id.clone();

    tauri::async_runtime::spawn(async move {
      let _ownership = ownership;
      let emit_evt = |kind: &str,
                      step: usize,
                      thought: String,
                      action_summary: String,
                      page_url: String,
                      page_title: String,
                      text: String| {
        SessionManager::emit_to_shell(
          &app_handle,
          "builtin-browser-event",
          crate::builtin_browser::BuiltinBrowserEvent {
            task_id: tid.clone(),
            kind: kind.to_string(),
            step,
            max_steps,
            thought,
            action_summary,
            page_url,
            page_title,
            text,
          },
        );
      };

      emit_evt(
        "started",
        0,
        String::new(),
        "读取当前内置浏览器页面".to_string(),
        String::new(),
        String::new(),
        trimmed_goal.clone(),
      );

      let mut action_logs: Vec<String> = Vec::new();
      let mut deep_context = String::new();
      let mut auto_deep_read_done = false;

      if let Some((fast_url, fast_desc)) =
        crate::builtin_browser::infer_direct_search_url(&trimmed_goal)
      {
        if let Some(live_lbl) = mgr.active_builtin_browser_tab_label().await {
          if let Some(live_wv) = app_handle.get_webview(&live_lbl) {
            let cur_u = live_wv.url().ok().map(|u| u.to_string()).unwrap_or_default();
            if cur_u != fast_url {
              if let Ok(parsed) = fast_url.parse::<url::Url>() {
                let _ = live_wv.navigate(parsed);
                crate::builtin_browser::wait_for_webview_ready(&live_wv, 140, 900).await;
                emit_evt(
                  "step",
                  0,
                  String::new(),
                  fast_desc.clone(),
                  fast_url.clone(),
                  String::new(),
                  fast_desc.clone(),
                );
                action_logs.push(format!("第0步: {fast_desc}"));
              }
            }
          }
        }
      }

      for step in 1..=max_steps {
        let mut emitted_paused = false;
        loop {
          let notified = mgr.builtin_browser_pause_notify.notified();
          tokio::pin!(notified);
          notified.as_mut().enable();
          if !mgr.builtin_browser_paused.load(Ordering::Acquire) {
            break;
          }
          if !emitted_paused {
            emit_evt(
              "paused",
              step,
              String::new(),
              "已暂停 · 等待人工接管（完成后点继续）".to_string(),
              String::new(),
              String::new(),
              "等待人工接管，请在右侧浏览器操作完成后点击「继续」".to_string(),
            );
            emitted_paused = true;
          }
          tokio::select! {
            _ = &mut notified => {
              if !mgr.builtin_browser_paused.load(Ordering::Acquire) {
                emit_evt(
                  "resumed",
                  step,
                  String::new(),
                  "继续接力执行".to_string(),
                  String::new(),
                  String::new(),
                  "已恢复执行，重新读取当前页面…".to_string(),
                );
                break;
              }
            }
            _ = &mut cancel_rx => {
              mgr.builtin_browser_paused.store(false, Ordering::Release);
              emit_evt(
                "error",
                step,
                String::new(),
                "已停止".to_string(),
                String::new(),
                String::new(),
                "已停止本次控制".to_string(),
              );
              return;
            }
          }
        }

        if !matches!(
          cancel_rx.try_recv(),
          Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ) {
          emit_evt(
            "error",
            step,
            String::new(),
            "已停止".to_string(),
            String::new(),
            String::new(),
            "已停止本次控制".to_string(),
          );
          return;
        }

        let live_lbl = mgr.active_builtin_browser_tab_label().await;
        let Some(live_wv) = live_lbl.as_deref().and_then(|l| app_handle.get_webview(l)) else {
          emit_evt(
            "error",
            step,
            String::new(),
            "内置浏览器已关闭".to_string(),
            String::new(),
            String::new(),
            "内置浏览器视图已关闭，请重新打开后再试".to_string(),
          );
          return;
        };

        let snapshot = match crate::builtin_browser::capture_builtin_browser_snapshot(&live_wv).await
        {
          Ok(s) => s,
          Err(err) => {
            emit_evt(
              "error",
              step,
              String::new(),
              "读取页面失败".to_string(),
              String::new(),
              String::new(),
              err,
            );
            return;
          }
        };

        if step == 1
          && !auto_deep_read_done
          && crate::builtin_browser::is_deep_research_goal(&trimmed_goal)
          && (snapshot.text.starts_with("【搜索结果摘要】")
            || snapshot.url.contains("/search")
            || snapshot.url.contains("?q=")
            || snapshot.url.contains("?wd="))
        {
          auto_deep_read_done = true;
          let candidate_urls = crate::builtin_browser::extract_search_result_urls(&snapshot, 3);
          if !candidate_urls.is_empty() {
            emit_evt(
              "step",
              0,
              String::new(),
              format!("正在并行深读前 {} 篇相关原文…", candidate_urls.len()),
              snapshot.url.clone(),
              snapshot.title.clone(),
              String::new(),
            );
            use futures_util::StreamExt as _;
            let mut futs = futures_util::stream::FuturesUnordered::new();
            for (label, target_u) in &candidate_urls {
              let px = proxy_url_opt.clone();
              let u = target_u.clone();
              let lbl = label.clone();
              futs.push(async move {
                let fetched = crate::builtin_browser::fetch_clean_webpage_excerpt(
                  px.as_ref(),
                  &u,
                  1250,
                )
                .await;
                (lbl, u, fetched)
              });
            }
            let mut deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(3200);
            let mut blocks: Vec<String> = Vec::new();
            while !futs.is_empty() {
              let now = tokio::time::Instant::now();
              if now >= deadline {
                break;
              }
              match tokio::time::timeout(deadline - now, futs.next()).await {
                Ok(Some((lbl, target_u, res))) => {
                  if let Ok((page_title, excerpt)) = res {
                    let heading = if page_title.trim().is_empty() {
                      lbl
                    } else {
                      page_title
                    };
                    blocks.push(format!(
                      "[原文{}] {} ({})\n{}",
                      blocks.len() + 1,
                      heading.trim(),
                      target_u,
                      excerpt.trim()
                    ));
                    if blocks.len() >= 2 && !futs.is_empty() {
                      let quorum_tail =
                        tokio::time::Instant::now() + std::time::Duration::from_millis(550);
                      if quorum_tail < deadline {
                        deadline = quorum_tail;
                      }
                    }
                  }
                }
                _ => break,
              }
            }
            if !blocks.is_empty() {
              deep_context = blocks.join("\n\n");
              action_logs.push(format!("已并行深读 {} 篇搜索结果原文", blocks.len()));
            }
          }
        }

        let prompt = crate::builtin_browser::build_builtin_browser_prompt(
          &trimmed_goal,
          &history,
          step,
          max_steps,
          &action_logs,
          &snapshot,
          &deep_context,
        );

        let (turn_cancel_tx, turn_cancel_rx) = tokio::sync::oneshot::channel::<()>();
        let (early_action_tx, early_action_rx) = tokio::sync::oneshot::channel::<String>();
        let (prog_tx, mut prog_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let app_stream = app_handle.clone();
        let tid_stream = tid.clone();
        let page_url_stream = snapshot.url.clone();
        let page_title_stream = snapshot.title.clone();
        let fwd = tauri::async_runtime::spawn(async move {
          let mut early_tx = Some(early_action_tx);
          let mut last_emit = std::time::Instant::now() - std::time::Duration::from_millis(200);
          while let Some(mut partial) = prog_rx.recv().await {
            if let Some((_, act)) = crate::browser_bridge::parse_browser_action(&partial) {
              if !matches!(
                act,
                crate::browser_bridge::BrowserAction::Done { .. }
                  | crate::browser_bridge::BrowserAction::AskUser { .. }
              ) {
                let drain_until =
                  tokio::time::Instant::now() + std::time::Duration::from_millis(95);
                loop {
                  let rem = drain_until.saturating_duration_since(tokio::time::Instant::now());
                  if rem.is_zero() {
                    break;
                  }
                  match tokio::time::timeout(rem, prog_rx.recv()).await {
                    Ok(Some(newer)) => partial = newer,
                    _ => break,
                  }
                }
                if let Some(tx) = early_tx.take() {
                  let _ = tx.send(partial);
                }
                break;
              }
            }
            let now = std::time::Instant::now();
            if now.duration_since(last_emit) < std::time::Duration::from_millis(120) {
              continue;
            }
            last_emit = now;
            SessionManager::emit_to_shell(
              &app_stream,
              "builtin-browser-event",
              crate::builtin_browser::BuiltinBrowserEvent {
                task_id: tid_stream.clone(),
                kind: "stream".to_string(),
                step,
                max_steps,
                thought: String::new(),
                action_summary: String::new(),
                page_url: page_url_stream.clone(),
                page_title: page_title_stream.clone(),
                text: partial,
              },
            );
          }
        });

        let ai_result = {
          let ai_fut = mgr.execute_bridge_ai_turn(
            &app_handle,
            &pid,
            &account_uuid,
            &prompt,
            &[],
            Some(prog_tx),
            turn_cancel_rx,
          );
          let wait_early = async move {
            match early_action_rx.await {
              Ok(txt) => txt,
              Err(_) => std::future::pending().await,
            }
          };
          tokio::pin!(ai_fut);
          tokio::pin!(wait_early);
          tokio::select! {
            _ = &mut cancel_rx => {
              let _ = turn_cancel_tx.send(());
              Err("__CANCELLED__".to_string())
            }
            early_txt = &mut wait_early => {
              let _ = turn_cancel_tx.send(());
              Ok(early_txt)
            }
            res = &mut ai_fut => res,
          }
        };
        let _ = fwd.await;

        let reply_text = match ai_result {
          Ok(txt) => txt,
          Err(err) => {
            let msg = if err == "__CANCELLED__" {
              "已停止本次控制".to_string()
            } else {
              err
            };
            emit_evt(
              "error",
              step,
              String::new(),
              "AI 响应中断".to_string(),
              snapshot.url.clone(),
              snapshot.title.clone(),
              msg,
            );
            return;
          }
        };

        let Some((thought, action)) = crate::browser_bridge::parse_browser_action(&reply_text) else {
          emit_evt(
            "done",
            step,
            String::new(),
            "完成".to_string(),
            snapshot.url.clone(),
            snapshot.title.clone(),
            reply_text,
          );
          return;
        };

        match &action {
          crate::browser_bridge::BrowserAction::Done { summary } => {
            emit_evt(
              "done",
              step,
              thought,
              "任务完成".to_string(),
              snapshot.url.clone(),
              snapshot.title.clone(),
              summary.clone(),
            );
            return;
          }
          crate::browser_bridge::BrowserAction::AskUser { message } => {
            emit_evt(
              "done",
              step,
              thought,
              "等待你在右侧浏览器处理".to_string(),
              snapshot.url.clone(),
              snapshot.title.clone(),
              format!("需要你手动完成：{message}\n请在右侧内置浏览器操作完成后，在左侧继续发消息即可。"),
            );
            return;
          }
          crate::browser_bridge::BrowserAction::SaveNote {
            title,
            content,
            tags,
            append_to,
          } => {
            let existing_id = if let Some(ref target_hint) = append_to {
              let locked = mgr.inner.lock().await;
              locked
                .store
                .notes
                .iter()
                .find(|n| {
                  n.id == *target_hint || n.title.eq_ignore_ascii_case(target_hint.trim())
                })
                .map(|n| (n.id.clone(), n.title.clone(), n.content.clone(), n.tags.clone(), n.pinned))
            } else {
              None
            };
            let save_res = if let Some((eid, etitle, econtent, etags, epinned)) = existing_id {
              let merged = if econtent.trim().is_empty() {
                content.clone()
              } else {
                format!("{}\n\n{}", econtent.trim_end(), content)
              };
              mgr
                .upsert_note(
                  &app_handle,
                  Some(&eid),
                  if title.trim().is_empty() {
                    &etitle
                  } else {
                    title
                  },
                  &merged,
                  if tags.is_empty() { etags } else { tags.clone() },
                  epinned,
                  Some(&snapshot.url),
                )
                .await
            } else {
              mgr
                .upsert_note(
                  &app_handle,
                  None,
                  title,
                  content,
                  tags.clone(),
                  false,
                  Some(&snapshot.url),
                )
                .await
            };
            match save_res {
              Ok(snap) => {
                mgr.emit_snapshot(&app_handle, &snap);
                let label = format!("已保存笔记《{}》", title.trim());
                emit_evt(
                  "step",
                  step,
                  thought,
                  label.clone(),
                  snapshot.url.clone(),
                  snapshot.title.clone(),
                  String::new(),
                );
                action_logs.push(format!("步骤{step}: {label} -> 成功"));
              }
              Err(err) => {
                action_logs.push(format!("步骤{step}: 保存笔记失败: {err}"));
              }
            }
            continue;
          }
          _ => {}
        }

        let risk = crate::browser_bridge::assess_action_risk(&action, &snapshot);
        if require_approval && risk.requires_approval {
          let reason = risk
            .reason
            .unwrap_or_else(|| "涉及敏感/支付/删除操作，已暂停".to_string());
          emit_evt(
            "done",
            step,
            thought,
            risk.action_label.clone(),
            snapshot.url.clone(),
            snapshot.title.clone(),
            format!(
              "安全保护已暂停「{}」：{reason}\n如需继续，请在右侧内置浏览器中手动点击确认，然后继续和我对话。",
              risk.action_label
            ),
          );
          return;
        }

        emit_evt(
          "step",
          step,
          thought.clone(),
          risk.action_label.clone(),
          snapshot.url.clone(),
          snapshot.title.clone(),
          String::new(),
        );

        match &action {
          crate::browser_bridge::BrowserAction::ReadUrl { url } => {
            match crate::builtin_browser::fetch_clean_webpage_excerpt(
              proxy_url_opt.as_ref(),
              url,
              3400,
            )
            .await
            {
              Ok((page_title, excerpt)) => {
                let heading = if page_title.trim().is_empty() {
                  url.as_str()
                } else {
                  page_title.trim()
                };
                let block = format!("[深读] {heading} ({url})\n{excerpt}");
                if deep_context.is_empty() {
                  deep_context = block;
                } else {
                  deep_context = format!("{block}\n\n{deep_context}");
                  if deep_context.chars().count() > 5200 {
                    deep_context = deep_context.chars().take(5200).collect();
                  }
                }
                action_logs.push(format!("步骤{step}: 已深读 {heading}"));
              }
              Err(err) => {
                action_logs.push(format!("步骤{step}: 深读 {url} 失败: {err}"));
              }
            }
          }
          crate::browser_bridge::BrowserAction::Batch { actions } => {
            for (idx, sub) in actions.iter().take(4).enumerate() {
              if matches!(
                sub,
                crate::browser_bridge::BrowserAction::Batch { .. }
                  | crate::browser_bridge::BrowserAction::Done { .. }
                  | crate::browser_bridge::BrowserAction::AskUser { .. }
                  | crate::browser_bridge::BrowserAction::SaveNote { .. }
                  | crate::browser_bridge::BrowserAction::ReadUrl { .. }
              ) {
                continue;
              }
              let sub_risk = crate::browser_bridge::assess_action_risk(sub, &snapshot);
              if require_approval && sub_risk.requires_approval {
                action_logs.push(format!(
                  "步骤{step}.{}: 安全策略跳过敏感子动作「{}」",
                  idx + 1,
                  sub_risk.action_label
                ));
                break;
              }
              match crate::builtin_browser::execute_builtin_browser_action(&live_wv, sub).await {
                Ok(detail) => {
                  action_logs.push(format!(
                    "步骤{step}.{}: {} -> 成功 ({detail})",
                    idx + 1,
                    sub_risk.action_label
                  ));
                }
                Err(err) => {
                  action_logs.push(format!(
                    "步骤{step}.{}: {} -> 失败: {err}",
                    idx + 1,
                    sub_risk.action_label
                  ));
                  break;
                }
              }
            }
          }
          _ => {
            match crate::builtin_browser::execute_builtin_browser_action(&live_wv, &action).await {
              Ok(detail) => {
                action_logs.push(format!("步骤{step}: {} -> 成功 ({detail})", risk.action_label));
              }
              Err(err) => {
                action_logs.push(format!("步骤{step}: {} -> 失败: {err}", risk.action_label));
              }
            }
          }
        }
      }

      emit_evt(
        "done",
        max_steps,
        String::new(),
        "已达单轮最大步数".to_string(),
        String::new(),
        String::new(),
        format!(
          "已执行完本轮 {max_steps} 步操作，你可以继续在左侧发消息让我接着操作：\n{}",
          action_logs.join("\n")
        ),
      );
    });

    Ok(task_id)
  }

  #[cfg(desktop)]
  pub async fn open_browser_extension_dir(&self) -> Result<String, String> {
    let app_data_dir = {
      let locked = self.inner.lock().await;
      locked.app_data_dir.clone()
    };
    let dir = crate::browser_bridge::export_bundled_extension(&app_data_dir)?;
    Self::reveal_extension_dir(&dir)?;
    Ok(dir.to_string_lossy().to_string())
  }

  #[cfg(desktop)]
  pub async fn get_im_channel_statuses(&self) -> Vec<crate::storage::ImChannelRuntimeStatus> {
    let configs = {
      let locked = self.inner.lock().await;
      locked.store.settings.im_channels.clone()
    };
    self.im_channels.statuses(&configs)
  }

  #[cfg(desktop)]
  pub(crate) async fn get_im_channel_config(
    &self,
    channel_id: &str,
  ) -> Option<crate::storage::ImChannelConfig> {
    let locked = self.inner.lock().await;
    locked
      .store
      .settings
      .im_channels
      .iter()
      .find(|c| c.id == channel_id)
      .cloned()
  }

  #[cfg(desktop)]
  pub(crate) async fn lookup_account_display(&self, key: &AccountKey) -> Option<String> {
    let locked = self.inner.lock().await;
    Self::resolve_member_alias_locked(&locked, key)
  }

  #[cfg(desktop)]
  pub(crate) async fn list_im_group_summaries(&self) -> Vec<(String, String, &'static str)> {
    let locked = self.inner.lock().await;
    locked
      .store
      .group_chats
      .iter()
      .map(|g| {
        let mode = match g.workflow_mode {
          GroupWorkflowMode::Parallel => "并发问答",
          GroupWorkflowMode::Review => "协作评审",
          GroupWorkflowMode::A2aRelay => "AI互传接力",
          GroupWorkflowMode::Commander => "指挥官统筹",
        };
        (g.id.clone(), g.name.clone(), mode)
      })
      .collect()
  }

  #[cfg(desktop)]
  pub(crate) async fn update_im_wechat_cursor(&self, channel_id: &str, updates_buf: &str) {
    let mut locked = self.inner.lock().await;
    if let Some(ch) = locked
      .store
      .settings
      .im_channels
      .iter_mut()
      .find(|c| c.id == channel_id)
    {
      if ch.wechat_updates_buf != updates_buf {
        ch.wechat_updates_buf = updates_buf.to_string();
        self.schedule_debounced_store_save();
      }
    }
  }

  #[cfg(desktop)]
  pub(crate) async fn rebind_im_channel_group(
    &self,
    app: &AppHandle,
    channel_id: &str,
    keyword: &str,
  ) -> Result<(String, String), String> {
    let needle = keyword.trim().to_ascii_lowercase();
    let (gid, gname, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let matched = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case(keyword.trim()))
        .or_else(|| {
          locked
            .store
            .group_chats
            .iter()
            .find(|g| g.name.to_ascii_lowercase().contains(&needle))
        })
        .map(|g| (g.id.clone(), g.name.clone()))
        .ok_or_else(|| format!("未找到包含「{}」的群聊", keyword.trim()))?;
      let ch = locked
        .store
        .settings
        .im_channels
        .iter_mut()
        .find(|c| c.id == channel_id)
        .ok_or_else(|| "未找到对应的消息通道".to_string())?;
      ch.target_kind = crate::storage::ImChannelTargetKind::Group;
      ch.target_group_id = Some(matched.0.clone());
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      (matched.0, matched.1, save_rev, Self::snapshot_from_locked(&locked))
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok((gid, gname))
  }

  #[cfg(desktop)]
  pub(crate) async fn list_im_account_summaries(
    &self,
  ) -> Vec<(AccountKey, String, String, bool)> {
    let locked = self.inner.lock().await;
    let mut out = Vec::new();
    for acc in &locked.store.accounts {
      let pname = resolve_provider(&acc.provider_id)
        .map(|s| s.info.short_name)
        .unwrap_or_else(|| acc.provider_id.as_str().to_string());
      out.push((
        AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        },
        pname,
        acc.alias.clone(),
        acc.auth_state == AuthState::Authenticated,
      ));
    }
    for ext in &locked.store.external_agents {
      let pname = match ext.kind {
        ExternalAgentKind::OpenaiApi => "API".to_string(),
        ExternalAgentKind::LocalCli => "CLI".to_string(),
      };
      out.push((ext.account_key(), pname, ext.name.clone(), true));
    }
    out
  }

  #[cfg(desktop)]
  pub(crate) async fn rebind_im_channel_account(
    &self,
    app: &AppHandle,
    channel_id: &str,
    keyword: &str,
  ) -> Result<(AccountKey, String), String> {
    let raw_kw = keyword.trim();
    let needle = raw_kw.to_ascii_lowercase();
    if needle.is_empty() {
      return Err("请指定账号别名或平台名".to_string());
    }
    let (acc_key, display, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let mut candidates: Vec<(AccountKey, String, bool, bool)> = Vec::new();
      for acc in &locked.store.accounts {
        let pname = resolve_provider(&acc.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| acc.provider_id.as_str().to_string());
        let label = format!("{pname} · {}", acc.alias);
        let alias_l = acc.alias.to_ascii_lowercase();
        let pname_l = pname.to_ascii_lowercase();
        let exact = alias_l == needle || label.to_ascii_lowercase() == needle;
        let matched = exact
          || alias_l.contains(&needle)
          || pname_l.contains(&needle)
          || label.to_ascii_lowercase().contains(&needle);
        if matched {
          candidates.push((
            AccountKey {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
            },
            label,
            exact,
            acc.auth_state == AuthState::Authenticated,
          ));
        }
      }
      for ext in &locked.store.external_agents {
        let pname = match ext.kind {
          ExternalAgentKind::OpenaiApi => "API",
          ExternalAgentKind::LocalCli => "CLI",
        };
        let label = format!("{pname} · {}", ext.name);
        let name_l = ext.name.to_ascii_lowercase();
        let exact = name_l == needle || label.to_ascii_lowercase() == needle;
        if exact || name_l.contains(&needle) || label.to_ascii_lowercase().contains(&needle) {
          candidates.push((ext.account_key(), label, exact, true));
        }
      }
      candidates.sort_by_key(|c| (!(c.2), !(c.3)));
      let (key, display, _, _) = candidates
        .into_iter()
        .next()
        .ok_or_else(|| format!("未找到包含「{raw_kw}」的账号"))?;

      let ch = locked
        .store
        .settings
        .im_channels
        .iter_mut()
        .find(|c| c.id == channel_id)
        .ok_or_else(|| "未找到对应的消息通道".to_string())?;
      ch.target_kind = crate::storage::ImChannelTargetKind::Direct;
      ch.target_account = Some(key.clone());
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      (key, display, save_rev, Self::snapshot_from_locked(&locked))
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok((acc_key, display))
  }

  #[cfg(desktop)]
  pub(crate) async fn list_im_group_members(
    &self,
    group_id: &str,
  ) -> Result<(String, GroupWorkflowMode, Vec<(usize, AccountKey, String, String, bool, bool)>), String> {
    let locked = self.inner.lock().await;
    let grp = locked
      .store
      .group_chats
      .iter()
      .find(|g| g.id == group_id)
      .ok_or_else(|| "目标群聊不存在".to_string())?;
    let mut rows = Vec::with_capacity(grp.members.len());
    for (idx, mk) in grp.members.iter().enumerate() {
      let pname = if mk.provider_id.as_str() == "api" {
        "API".to_string()
      } else if mk.provider_id.as_str() == "cli" {
        "CLI".to_string()
      } else {
        resolve_provider(&mk.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| mk.provider_id.as_str().to_string())
      };
      let alias = Self::resolve_member_alias_locked(&locked, mk)
        .unwrap_or_else(|| mk.uuid.clone());
      let is_cmd = grp.commander.as_ref() == Some(mk);
      let available = if mk.provider_id.is_external() {
        locked
          .store
          .external_agents
          .iter()
          .any(|e| e.account_key() == *mk)
      } else {
        Self::find_group_member_account_locked(&locked, mk)
          .is_some_and(|a| a.auth_state != AuthState::LoggedOut)
      };
      rows.push((idx + 1, mk.clone(), pname, alias, is_cmd, available));
    }
    Ok((grp.name.clone(), grp.workflow_mode, rows))
  }

  #[cfg(desktop)]
  pub(crate) async fn set_im_group_workflow(
    &self,
    app: &AppHandle,
    group_id: &str,
    mode: GroupWorkflowMode,
  ) -> Result<(String, &'static str), String> {
    let (gname, hops) = {
      let locked = self.inner.lock().await;
      let grp = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| "目标群聊不存在".to_string())?;
      (grp.name.clone(), grp.max_relay_hops)
    };
    let snap = self
      .update_group_workflow(group_id.to_string(), mode, hops, None)
      .await?;
    self.emit_snapshot(app, &snap);
    let label = match mode {
      GroupWorkflowMode::Parallel => "并发问答",
      GroupWorkflowMode::Review => "协作评审",
      GroupWorkflowMode::A2aRelay => "AI互传接力",
      GroupWorkflowMode::Commander => "指挥官统筹",
    };
    Ok((gname, label))
  }

  #[cfg(desktop)]
  pub(crate) async fn set_im_group_commander(
    &self,
    app: &AppHandle,
    group_id: &str,
    selector: &str,
  ) -> Result<(String, String), String> {
    let trimmed = selector.trim();
    if trimmed.is_empty() {
      return Err("请指定指挥官编号或名称，例如 `/commander 1`".to_string());
    }
    let (gname, hops, members) = {
      let locked = self.inner.lock().await;
      let grp = locked
        .store
        .group_chats
        .iter()
        .find(|g| g.id == group_id)
        .ok_or_else(|| "目标群聊不存在".to_string())?;
      let mut list = Vec::with_capacity(grp.members.len());
      for (idx, mk) in grp.members.iter().enumerate() {
        let pname = resolve_provider(&mk.provider_id)
          .map(|s| s.info.short_name)
          .unwrap_or_else(|| mk.provider_id.as_str().to_string());
        let alias = Self::resolve_member_alias_locked(&locked, mk)
          .unwrap_or_else(|| mk.uuid.clone());
        list.push((idx + 1, mk.clone(), pname, alias));
      }
      (grp.name.clone(), grp.max_relay_hops, list)
    };

    let needle = trimmed.to_ascii_lowercase();
    let picked = if let Ok(num) = trimmed.parse::<usize>() {
      members.iter().find(|(n, _, _, _)| *n == num)
    } else {
      members
        .iter()
        .find(|(_, _, _, a)| a.eq_ignore_ascii_case(trimmed))
        .or_else(|| members.iter().find(|(_, _, p, _)| p.eq_ignore_ascii_case(trimmed)))
        .or_else(|| {
          members.iter().find(|(_, _, p, a)| {
            a.to_ascii_lowercase().contains(&needle) || p.to_ascii_lowercase().contains(&needle)
          })
        })
    }
    .ok_or_else(|| format!("群聊中未找到成员「{trimmed}」，发送 `/m` 可查看编号"))?
    .clone();

    let snap = self
      .update_group_workflow(
        group_id.to_string(),
        GroupWorkflowMode::Commander,
        hops,
        Some(picked.1),
      )
      .await?;
    self.emit_snapshot(app, &snap);
    Ok((gname, format!("{} · {}", picked.2, picked.3)))
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(crate) async fn dispatch_im_inbound_to_group(
    self: &Arc<Self>,
    app: &AppHandle,
    group_id: &str,
    sender_label: &str,
    content: &str,
    target_members: Option<Vec<AccountKey>>,
    reply_mode: crate::storage::ImChannelReplyMode,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
  ) -> Result<String, String> {
    let (_, user_msg_id) = self
      .send_group_message_inner(
        app,
        group_id.to_string(),
        content.to_string(),
        target_members,
        None,
        Some(sender_label.to_string()),
        None,
        false,
      )
      .await?;

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(180);
    let mut idle_ticks = 0u8;

    loop {
      tokio::select! {
        _ = &mut cancel_rx => return Err("任务已取消".to_string()),
        _ = tokio::time::sleep(std::time::Duration::from_millis(400)) => {}
      }

      let (has_active, any_replies, finished_replies, first_err) = {
        let locked = self.inner.lock().await;
        let Some(grp) = locked.store.group_chats.iter().find(|g| g.id == group_id) else {
          return Err("目标群聊已被删除".to_string());
        };
        let Some(u_pos) = grp.messages.iter().position(|m| m.id == user_msg_id) else {
          return Err("未找到已派发的群聊消息".to_string());
        };
        let tail = &grp.messages[u_pos + 1..];
        let end_idx = tail
          .iter()
          .position(|m| m.role == "user")
          .unwrap_or(tail.len());
        let round_msgs: Vec<&GroupChatMessage> = tail[..end_idx]
          .iter()
          .filter(|m| m.role == "assistant")
          .collect();

        let active = round_msgs.iter().any(|m| {
          matches!(
            m.status,
            GroupReplyStatus::Queued
              | GroupReplyStatus::Sending
              | GroupReplyStatus::Streaming
              | GroupReplyStatus::WaitingApproval
          )
        });
        let done_list: Vec<(String, Option<String>, String)> = round_msgs
          .iter()
          .filter(|m| m.status == GroupReplyStatus::Done && !m.content.trim().is_empty())
          .map(|m| {
            (
              m.sender_name.clone(),
              m.stage_label.clone(),
              m.content.trim().to_string(),
            )
          })
          .collect();
        let err_opt = round_msgs
          .iter()
          .find(|m| matches!(m.status, GroupReplyStatus::Error | GroupReplyStatus::NeedsAuth))
          .and_then(|m| m.error.clone());
        (active, !round_msgs.is_empty(), done_list, err_opt)
      };

      if !has_active && any_replies {
        idle_ticks = idle_ticks.saturating_add(1);
      } else {
        idle_ticks = 0;
      }

      if idle_ticks >= 3 || tokio::time::Instant::now() >= deadline {
        if finished_replies.is_empty() {
          if let Some(err) = first_err {
            return Err(err);
          }
          return Err("群聊成员暂未返回有效回复".to_string());
        }

        if reply_mode == crate::storage::ImChannelReplyMode::Summary {
          if let Some((speaker, _, text)) = finished_replies.iter().rev().find(|(_, stg, _)| {
            stg
              .as_deref()
              .is_some_and(|s| s.starts_with("指挥汇总") || s == "综合定稿")
          }) {
            return Ok(format!("[{speaker} · 汇总]\n{text}"));
          }
          if finished_replies.len() == 1 {
            return Ok(finished_replies[0].2.clone());
          }
        } else if finished_replies.len() == 1 {
          return Ok(finished_replies[0].2.clone());
        }

        let formatted = finished_replies
          .into_iter()
          .map(|(speaker, stage, text)| match stage {
            Some(s) if !s.trim().is_empty() => format!("【{speaker} · {s}】\n{text}"),
            _ => format!("【{speaker}】\n{text}"),
          })
          .collect::<Vec<_>>()
          .join("\n\n---\n\n");
        return Ok(formatted);
      }
    }
  }

  #[cfg(desktop)]
  pub async fn save_im_channel(
    self: &Arc<Self>,
    app: &AppHandle,
    mut channel: crate::storage::ImChannelConfig,
  ) -> Result<(ManagerSnapshot, Vec<crate::storage::ImChannelRuntimeStatus>), String> {
    channel.name = channel.name.trim().to_string();
    if channel.name.is_empty() {
      channel.name = match channel.kind {
        crate::storage::ImChannelKind::WechatIlink => "微信 iLink 助手".to_string(),
        crate::storage::ImChannelKind::QqBot => "QQ 机器人".to_string(),
      };
    }
    if channel.id.trim().is_empty() {
      channel.id = format!("im_{}", Uuid::new_v4().simple());
    } else {
      channel.id = channel.id.trim().to_string();
    }
    if channel.wechat_base_url.trim().is_empty() {
      channel.wechat_base_url = crate::storage::DEFAULT_WECHAT_ILINK_BASE_URL.to_string();
    } else {
      channel.wechat_base_url =
        crate::im_channel::validate_wechat_base_url(&channel.wechat_base_url)?;
    }
    channel.wechat_bot_token = channel.wechat_bot_token.trim().to_string();
    channel.wechat_bot_id = channel.wechat_bot_id.trim().to_string();
    channel.wechat_user_id = channel.wechat_user_id.trim().to_string();
    channel.qq_app_id = channel.qq_app_id.trim().to_string();
    channel.qq_client_secret = channel.qq_client_secret.trim().to_string();
    channel.allowed_senders = channel
      .allowed_senders
      .into_iter()
      .map(|s| s.trim().to_string())
      .filter(|s| !s.is_empty())
      .collect();
    if !channel.wechat_user_id.is_empty()
      && !channel.allowed_senders.iter().any(|s| s == &channel.wechat_user_id)
    {
      channel.allowed_senders.push(channel.wechat_user_id.clone());
    }

    if channel.enabled {
      match channel.kind {
        crate::storage::ImChannelKind::WechatIlink if channel.wechat_bot_token.is_empty() => {
          return Err("启用微信 iLink 前请先扫码绑定登录".to_string());
        }
        crate::storage::ImChannelKind::QqBot
          if channel.qq_app_id.is_empty() || channel.qq_client_secret.is_empty() =>
        {
          return Err("启用 QQ 机器人前请填写 AppID 与 AppSecret".to_string());
        }
        _ => {}
      }
    }

    let (all_channels, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let existing_buf = locked
        .store
        .settings
        .im_channels
        .iter()
        .find(|c| c.id == channel.id)
        .map(|c| c.wechat_updates_buf.clone())
        .unwrap_or_default();
      if channel.wechat_updates_buf.is_empty() && !existing_buf.is_empty() {
        channel.wechat_updates_buf = existing_buf;
      }
      if let Some(pos) = locked
        .store
        .settings
        .im_channels
        .iter()
        .position(|c| c.id == channel.id)
      {
        locked.store.settings.im_channels[pos] = channel;
      } else {
        locked.store.settings.im_channels.push(channel);
      }
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      let list = locked.store.settings.im_channels.clone();
      let snap = Self::snapshot_from_locked(&locked);
      (list, save_rev, snap)
    };
    self.persist_store_serialized(save_rev).await?;

    self.emit_snapshot(app, &snap);
    self
      .im_channels
      .sync_channels(Arc::clone(self), app.clone(), all_channels.clone());
    let statuses = self.im_channels.statuses(&all_channels);
    Ok((snap, statuses))
  }

  #[cfg(desktop)]
  pub async fn delete_im_channel(
    self: &Arc<Self>,
    app: &AppHandle,
    channel_id: String,
  ) -> Result<(ManagerSnapshot, Vec<crate::storage::ImChannelRuntimeStatus>), String> {
    let trimmed = channel_id.trim().to_string();
    let (all_channels, save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      let before = locked.store.settings.im_channels.len();
      locked.store.settings.im_channels.retain(|c| c.id != trimmed);
      if locked.store.settings.im_channels.len() == before {
        return Err("未找到对应的外部消息通道".to_string());
      }
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      let list = locked.store.settings.im_channels.clone();
      let snap = Self::snapshot_from_locked(&locked);
      (list, save_rev, snap)
    };
    self.persist_store_serialized(save_rev).await?;

    self.emit_snapshot(app, &snap);
    self
      .im_channels
      .sync_channels(Arc::clone(self), app.clone(), all_channels.clone());
    let statuses = self.im_channels.statuses(&all_channels);
    Ok((snap, statuses))
  }

  #[cfg(desktop)]
  pub(crate) async fn list_bridge_notes(&self) -> Vec<(String, String, Vec<String>, bool, u64)> {
    let locked = self.inner.lock().await;
    locked
      .store
      .notes
      .iter()
      .take(40)
      .map(|n| {
        (
          n.id.clone(),
          n.title.clone(),
          n.tags.clone(),
          n.pinned,
          n.updated_at_ms,
        )
      })
      .collect()
  }

  #[cfg(desktop)]
  #[allow(clippy::too_many_arguments)]
  pub(crate) async fn save_bridge_note(
    &self,
    app: &AppHandle,
    note_id: Option<&str>,
    title: &str,
    content: &str,
    tags: Vec<String>,
    append: bool,
    source_label: Option<&str>,
  ) -> Result<(String, String), String> {
    if append {
      let body: String = content.trim_end().chars().take(50_000).collect();
      if body.trim().is_empty() {
        return Err("追加内容不能为空".to_string());
      }
      let appended = {
        let mut locked = self.inner.lock().await;
        let target_id = note_agent::resolve_target_note(&locked.store.notes, note_id, Some(title))
          .map(|n| n.id.clone());
        if let Some(tid) = target_id {
          let mut saved_title = String::new();
          if let Some(existing) = locked.store.notes.iter_mut().find(|n| n.id == tid) {
            if existing.content.trim().is_empty() {
              existing.content = body.clone();
            } else {
              let merged = format!("{}\n\n{}", existing.content.trim_end(), body);
              existing.content = merged.chars().take(50_000).collect();
            }
            for raw_tag in &tags {
              let clean: String = raw_tag.trim().chars().take(24).collect();
              if !clean.is_empty()
                && existing.tags.len() < 10
                && !existing.tags.iter().any(|t| t.eq_ignore_ascii_case(&clean))
              {
                existing.tags.push(clean);
              }
            }
            existing.updated_at_ms = now_ms();
            saved_title = existing.title.clone();
          }
          Self::sort_notes_vec(&mut locked.store.notes);
          let save_rev = self.bump_store_disk_revision();
          self.mark_store_dirty();
          Some((tid, saved_title, save_rev, Self::snapshot_from_locked(&locked)))
        } else {
          None
        }
      };
      if let Some((tid, saved_title, save_rev, snap)) = appended {
        self.persist_store_serialized(save_rev).await?;
        self.emit_snapshot(app, &snap);
        return Ok((tid, saved_title));
      }
    }

    let snap = self
      .upsert_note(app, note_id, title, content, tags, false, source_label)
      .await?;
    let resolved = note_agent::resolve_target_note(&snap.notes, note_id, Some(title))
      .or_else(|| snap.notes.first())
      .map(|n| (n.id.clone(), n.title.clone()))
      .unwrap_or_else(|| (String::new(), title.trim().to_string()));
    Ok(resolved)
  }

  #[cfg(desktop)]
  pub(crate) async fn build_bridge_note_prompt_section(
    &self,
    provider_id: &ProviderId,
  ) -> Option<String> {
    if provider_id.is_hark() {
      return None;
    }
    let locked = self.inner.lock().await;
    if !locked.store.settings.ai_note_access_enabled {
      return None;
    }
    Some(note_agent::build_note_index_prompt(&locked.store.notes))
  }

  #[cfg(desktop)]
  pub(crate) async fn apply_bridge_note_actions(
    &self,
    app: &AppHandle,
    raw_reply: &str,
    orig_prompt: &str,
    source_label: &str,
    allow_read_followup: bool,
  ) -> (Vec<AiNoteActionRecord>, Option<String>) {
    let parsed = note_agent::parse_note_actions(raw_reply);
    if parsed.is_empty() {
      return (Vec::new(), None);
    }
    let (records, followup_opt, snap_opt) = {
      let mut locked = self.inner.lock().await;
      if !locked.store.settings.ai_note_access_enabled {
        return (Vec::new(), None);
      }
      let (records, read_payloads, store_mutated) = Self::apply_parsed_note_actions_locked(
        &mut locked.store,
        parsed,
        source_label,
        allow_read_followup,
      );
      if store_mutated {
        self.schedule_debounced_store_save();
        self.mark_store_dirty();
      }
      let followup = if read_payloads.is_empty() {
        None
      } else {
        Some(note_agent::build_read_followup_prompt(
          orig_prompt,
          &read_payloads,
        ))
      };
      let snap = if store_mutated {
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      };
      (records, followup, snap)
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    (records, followup_opt)
  }

  #[cfg(desktop)]
  pub(crate) async fn resolve_bridge_note_action(
    &self,
    app: &AppHandle,
    record: &mut AiNoteActionRecord,
    approve: bool,
  ) -> Result<(), String> {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let mutated = Self::resolve_single_note_action_locked(&mut locked.store, record, approve)?;
      if mutated {
        let save_rev = self.bump_store_disk_revision();
        self.mark_store_dirty();
        Some((save_rev, Self::snapshot_from_locked(&locked)))
      } else {
        None
      }
    };
    if let Some((save_rev, snap)) = snap_opt {
      self.persist_store_serialized(save_rev).await?;
      self.emit_snapshot(app, &snap);
    }
    Ok(())
  }

  #[cfg(desktop)]
  pub(crate) async fn undo_bridge_note_action(
    &self,
    app: &AppHandle,
    record: &mut AiNoteActionRecord,
  ) -> Result<(), String> {
    let (save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      Self::undo_single_note_action_locked(&mut locked.store, record)?;
      let save_rev = self.bump_store_disk_revision();
      self.mark_store_dirty();
      (save_rev, Self::snapshot_from_locked(&locked))
    };
    self.persist_store_serialized(save_rev).await?;
    self.emit_snapshot(app, &snap);
    Ok(())
  }

}
