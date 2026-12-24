use super::*;

fn network_target(link: &str) -> Result<Url, String> {
  let raw = link.trim();
  let invalid = "请使用 Muse 官方网络或共享空间的 HTTPS 邀请链接";
  if raw.len() > 4096 || raw.chars().any(|c| c.is_control() || c == '\\') {
    return Err(invalid.into());
  }
  let url = Url::parse(if raw.is_empty() { "https://muse.ai/network" } else { raw })
    .map_err(|_| invalid)?;
  let section = url.path().split('/').nth(1).unwrap_or("");
  if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty()
    || url.password().is_some()
    || !matches!(url.host_str(), Some("muse.ai" | "www.muse.ai" | "meta.ai" | "www.meta.ai"))
    || !matches!(section, "network" | "invite" | "invites" | "space" | "spaces" | "join" | "share" | "i")
  {
    return Err(invalid.into());
  }
  Ok(url)
}

pub(super) fn selected_account<'a>(state: &'a InnerState, key: &AccountKey) -> Result<&'a AccountRecord, String> {
  if !state.conflicts.is_empty() || state.store.profile_cleanup_pending(key) {
    return Err("账号资料暂不可用，请稍后重试".into());
  }
  state.store.accounts.iter().find(|a| {
    a.provider_id.is_muse() && a.provider_id == key.provider_id && a.uuid == key.uuid
      && a.auth_state == AuthState::Authenticated
      && !a.cookie_expires_at_ms.is_some_and(|expires| expires > 0 && expires <= now_ms())
  }).ok_or_else(|| "请先登录所选 Muse 账号".into())
}

impl SessionManager {
  pub async fn open_muse_network(
    self: &Arc<Self>, app: &AppHandle, uuid: &str, link: &str,
  ) -> Result<ManagerSnapshot, String> {
    let url = network_target(link)?;
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: normalize_uuid(uuid).ok_or("账号标识无效")?,
    };
    let vid = self.view_counter.fetch_add(1, Ordering::SeqCst);
    #[cfg(mobile)]
    {
      let mut locked = self.inner.lock().await;
      let account = selected_account(&locked, &key)?.clone();
      let seq = self.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
      self.hide_foreground_slot(app, seq, &mut locked).await;
      locked.notice = None;
      drop(locked);
      return self.open_mobile_session(app, account, seq, vid, false, Some(url)).await;
    }
    #[cfg(desktop)]
    {
      // A separate window keeps the current chat, drafts and protocol mode intact.
      let (account, proxy) = {
        let locked = self.inner.lock().await;
        let account = selected_account(&locked, &key)?;
        (account.clone(), Self::resolve_account_effective_proxy_strict(&locked.store, account)?)
      };
      let spec = resolve_provider(&key.provider_id).ok_or("服务不可用")?;
      let label = format!("muse-network-{vid}");
      let mut builder = tauri::WebviewWindowBuilder::new(
        app, &label, tauri::WebviewUrl::External(Url::parse("about:blank").unwrap()),
      )
        .title(format!("Muse Network · {}", Self::account_display_name(&account)))
        .visible(false)
        .inner_size(960., 720.)
        .min_inner_size(380., 440.)
        .disable_drag_drop_handler()
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_navigation(move |target| {
          target.as_str() == "about:blank"
            || classify_top_level_url(&spec, target, false) == NavigationDecision::AllowHttps
        });
      #[cfg(target_os = "macos")]
      let id = Uuid::parse_str(&key.uuid).map_err(|_| "账号标识无效")?;
      #[cfg(target_os = "macos")]
      {
        builder = builder.data_store_identifier(*id.as_bytes());
        if let Some(tz) = account.timezone.as_deref() {
          builder = builder.initialization_script(platform::build_timezone_override_init_js(tz));
        }
      }
      #[cfg(not(target_os = "macos"))]
      let profile = self.inner.lock().await.app_data_dir.join("profiles").join(&key.uuid);
      #[cfg(not(target_os = "macos"))]
      {
        builder = builder.data_directory(profile.clone());
      }
      #[cfg(windows)]
      {
        let args = platform::windows_account_browser_args(proxy.as_ref(), &app.config().identifier)?;
        builder = builder.additional_browser_args(&args);
      }
      #[cfg(not(any(target_os = "macos", windows)))]
      if proxy.is_some() { return Err("当前平台不支持独立代理".into()); }
      let window = builder.build().map_err(|_| "无法创建共享空间窗口，请检查账号线路")?;
      #[cfg(windows)]
      let timezone = account.timezone.clone();
      let still_valid = move |state: &InnerState| {
        selected_account(state, &key).is_ok_and(|current| {
          current.created_at_ms == account.created_at_ms && current.timezone == account.timezone
            && current.proxy_url == account.proxy_url && current.proxy_pool_id == account.proxy_pool_id
            && current.proxy_pool_node_id == account.proxy_pool_node_id
            && current.proxy_session_nonce == account.proxy_session_nonce
            && current.proxy_via_relay == account.proxy_via_relay
        })
      };
      let result: Result<(), String> = async {
        #[cfg(target_os = "macos")]
        platform::verify_and_configure_macos_webview(window.as_ref(), id, proxy, None).await?;
        #[cfg(windows)]
        platform::verify_and_configure_windows_webview(window.as_ref(), &profile, timezone.as_deref()).await?;
        #[cfg(not(any(target_os = "macos", windows)))]
        platform::verify_desktop_profile_binding(window.as_ref(), Uuid::parse_str(&key.uuid).unwrap(), &profile).await?;
        if !still_valid(&*self.inner.lock().await) { return Err("账号选择已更改".into()); }
        window.navigate(url).map_err(|_| "无法打开共享空间")?;
        window.show().map_err(|_| "无法显示共享空间窗口")?;
        Ok(())
      }.await;
      if let Err(err) = result {
        let _ = window.destroy();
        return Err(err);
      }
      let mgr = Arc::downgrade(self);
      let handle = app.clone();
      tauri::async_runtime::spawn(async move {
        loop {
          tokio::time::sleep(std::time::Duration::from_secs(1)).await;
          let Some(view) = handle.get_webview_window(&label) else { break };
          let Some(mgr) = mgr.upgrade() else { break };
          if !still_valid(&*mgr.inner.lock().await) {
            let _ = view.destroy();
            break;
          }
        }
      });
      Ok(self.get_snapshot().await)
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn network_links_only_allow_official_entry_points() {
    assert_eq!(network_target(" ").unwrap().as_str(), "https://muse.ai/network");
    assert!(network_target("https://muse.ai/network/invite/example").is_ok());
    assert!(network_target("https://www.muse.ai/spaces/demo").is_ok());
    for invalid in ["javascript:alert(1)", "http://muse.ai/network", "https://muse.ai.evil.test/join",
      "https://muse.ai@other.test/invite", "https://other.test@muse.ai/invite",
      "https://muse.ai:444/space", "https://muse.ai/network/../api", "https://muse.ai/api"] {
      assert!(network_target(invalid).is_err());
    }
  }
}
