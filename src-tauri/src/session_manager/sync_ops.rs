use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CloudPullOutcome {
  Applied,
  UpToDate,
  RemoteNotFound,
  Skipped,
  Failed(String),
}

impl SessionManager {
  pub(super) async fn build_sync_bundle_payload(
    &self,
    app: &AppHandle,
    include_proxy: bool,
    account_keys: Option<&[String]>,
  ) -> Result<(crate::sync_bundle::SyncBundlePayload, usize), String> {
    let (
      accounts,
      group_chats,
      external_agents,
      cue_direct_chats,
      custom_providers,
      prompt_templates,
      notes,
      proxy_pools,
      relay_proxy,
      mask_account_email,
    ) = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先处理冲突后再导出".to_string());
      }
      let all_accounts = locked
        .store
        .accounts
        .iter()
        .filter(|a| {
          !locked
            .store
            .pending_cleanup
            .iter()
            .any(|p| p.provider_id == a.provider_id && p.uuid == a.uuid)
        })
        .collect::<Vec<_>>();
      let total_count = all_accounts.len();
      let selected_set = account_keys.map(|keys| {
        keys
          .iter()
          .map(|k| k.trim().to_ascii_lowercase())
          .collect::<HashSet<String>>()
      });
      let accounts = all_accounts
        .into_iter()
        .filter(|a| {
          if let Some(ref set) = selected_set {
            let key = format!(
              "{}:{}",
              a.provider_id.as_str().to_ascii_lowercase(),
              a.uuid.to_ascii_lowercase()
            );
            set.contains(&key)
          } else {
            true
          }
        })
        .cloned()
        .map(|mut cloned| {
          if !include_proxy {
            cloned.proxy_url = None;
            cloned.proxy_via_relay = false;
            cloned.proxy_pool_id = None;
            cloned.proxy_pool_node_id = None;
            cloned.proxy_session_nonce = None;
          }
          cloned
        })
        .collect::<Vec<_>>();
      if selected_set.is_some() && total_count > 0 && accounts.is_empty() {
        return Err("请至少选择一个要同步的账号".to_string());
      }
      let relay_proxy = if include_proxy && locked.store.settings.relay_proxy.enabled {
        Some(locked.store.settings.relay_proxy.clone())
      } else {
        None
      };
      let proxy_pools = if !include_proxy {
        Vec::new()
      } else if accounts.len() < total_count {
        let mut referenced_pool_ids = accounts
          .iter()
          .filter_map(|a| a.proxy_pool_id.as_deref())
          .map(str::trim)
          .filter(|id| !id.is_empty())
          .collect::<HashSet<&str>>();
        if let Some(relay_pid) = relay_proxy
          .as_ref()
          .and_then(|r| r.pool_id.as_deref())
          .map(str::trim)
          .filter(|id| !id.is_empty())
        {
          referenced_pool_ids.insert(relay_pid);
        }
        locked
          .store
          .proxy_pools
          .iter()
          .filter(|pool| referenced_pool_ids.contains(pool.id.as_str()))
          .cloned()
          .collect::<Vec<_>>()
      } else {
        locked.store.proxy_pools.clone()
      };
      let (group_chats, mut cue_direct_chats) = if accounts.len() < total_count {
        let kept_keys = accounts
          .iter()
          .map(|a| (a.provider_id.clone(), a.uuid.to_ascii_lowercase()))
          .collect::<HashSet<(ProviderId, String)>>();
        let groups = locked
          .store
          .group_chats
          .iter()
          .filter_map(|group| {
            let member_kept = |m: &AccountKey| -> bool {
              let base = base_account_key(m);
              base.provider_id.is_external()
                || kept_keys.contains(&(base.provider_id, base.uuid.to_ascii_lowercase()))
            };
            if !group.members.iter().any(|m| !m.provider_id.is_external() && member_kept(m)) {
              return None;
            }
            let mut grp = group.clone();
            grp.members.retain(&member_kept);
            grp.member_roles.retain(|r| member_kept(&r.member));
            grp.thread_bindings.retain(|tb| member_kept(&tb.member));
            if grp.commander.as_ref().is_some_and(|c| !grp.members.contains(c)) {
              grp.commander = grp.members.first().cloned();
            }
            Some(grp)
          })
          .collect::<Vec<_>>();
        let direct = locked
          .store
          .cue_direct_chats
          .iter()
          .filter(|c| {
            let pid = c.provider_id.clone().unwrap_or_else(ProviderId::cue);
            pid.is_external() || kept_keys.contains(&(pid, c.account_uuid.to_ascii_lowercase()))
          })
          .cloned()
          .collect::<Vec<_>>();
        (groups, direct)
      } else {
        (locked.store.group_chats.to_vec(), locked.store.cue_direct_chats.to_vec())
      };
      super::teamwork::exclude_local_topics(&mut cue_direct_chats, &locked.store.local_team_tasks);
      (
        accounts,
        group_chats,
        locked.store.external_agents.clone(),
        cue_direct_chats,
        locked.store.custom_providers.clone(),
        locked.store.prompt_templates.clone(),
        locked.store.notes.clone(),
        proxy_pools,
        relay_proxy,
        Some(locked.store.settings.mask_account_email),
      )
    };

    let mut account_cookies: std::collections::BTreeMap<String, Vec<platform::ImportedCookieSpec>> =
      std::collections::BTreeMap::new();
    let mut dot_oauth_credentials: std::collections::BTreeMap<
      String,
      crate::protocol_dot::DotOAuthCredentials,
    > = std::collections::BTreeMap::new();
    let mut cookie_account_count = 0usize;
    let (profiles_root, clearing) = {
      let locked = self.inner.lock().await;
      let clearing: HashSet<_> = locked.store.pending_login_clear.iter()
        .chain(&locked.store.pending_cleanup).map(|key| key.uuid.clone()).collect();
      (locked.app_data_dir.join("profiles"), clearing)
    };

    for acc in &accounts {
      if clearing.contains(&acc.uuid) {
        continue;
      }
      let Some(spec) = resolve_provider(&acc.provider_id) else {
        continue;
      };
      if !spec.info.enabled {
        continue;
      }
      let key_str = format!("{}:{}", acc.provider_id.as_str(), acc.uuid);
      let mut cookie_specs: Vec<platform::ImportedCookieSpec> = Vec::new();

      #[cfg(target_os = "macos")]
      {
        let _ = app;
        if let Ok(parsed_uuid) = Uuid::parse_str(&acc.uuid) {
          if let Ok(list) = platform::read_macos_cookie_specs_for_hosts(
            app,
            parsed_uuid,
            spec.allowed_hosts.clone(),
          )
          .await
          {
            cookie_specs = list;
          }
        }
      }

      #[cfg(windows)]
      {
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        let urls = Self::collect_provider_cookie_urls(&spec);
        if let Ok(list) = self
          .read_windows_cookie_specs_fast(
            app,
            &key,
            spec.allowed_hosts.clone(),
            urls,
            true,
          )
          .await
        {
          cookie_specs = list;
        }
      }

      #[cfg(mobile)]
      {
        let urls = Self::collect_provider_cookie_urls(&spec)
          .into_iter()
          .map(|u| u.to_string())
          .collect::<Vec<_>>();
        if let Ok(list) = platform::mobile::export_profile_cookies(
          app,
          &acc.uuid,
          spec.allowed_hosts.clone(),
          urls,
        )
        .await
        {
          cookie_specs = list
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
        }
      }

      #[cfg(not(any(target_os = "macos", windows, mobile)))]
      {
        let _ = (app, &spec);
      }

      let mut has_account_auth = false;
      if !cookie_specs.is_empty() {
        account_cookies.insert(key_str.clone(), cookie_specs);
        has_account_auth = true;
      }
      if acc.provider_id.is_dot() {
        let dot_profile_dir = profiles_root.join(&acc.uuid);
        if let Some(creds) = crate::protocol_dot::load_oauth_credentials(&dot_profile_dir) {
          dot_oauth_credentials.insert(key_str, creds);
          has_account_auth = true;
        }
      }
      if has_account_auth {
        cookie_account_count += 1;
      }
    }

    let payload = crate::sync_bundle::SyncBundlePayload {
      schema_version: 1,
      exported_at_ms: now_ms(),
      source_platform: platform::current_platform_name().to_string(),
      accounts,
      account_cookies,
      dot_oauth_credentials,
      group_chats,
      external_agents,
      cue_direct_chats,
      custom_providers,
      prompt_templates,
      notes,
      proxy_pools,
      relay_proxy,
      mask_account_email,
    };
    Ok((payload, cookie_account_count))
  }

  pub(super) fn merge_synced_pool(existing: &mut ProxyPool, incoming: ProxyPool) -> bool {
    if incoming.updated_at_ms > existing.updated_at_ms {
      *existing = incoming;
      return true;
    }
    if incoming.updated_at_ms < existing.updated_at_ms {
      return false;
    }

    // Raw TCP legitimately has no transport. Only repair explicitly unsupported legacy XHTTP.
    let legacy = existing.updated_at_ms == 0;
    let mut changed = false;
    if legacy {
      let mut known: HashSet<_> = existing.proxies.iter().cloned().collect();
      for proxy in incoming.proxies {
        if known.insert(proxy.clone()) {
          existing.proxies.push(proxy);
          changed = true;
        }
      }
    }
    if incoming.subscription_nodes.is_empty()
      || (!legacy && !existing.subscription_nodes.iter().any(|n| n.unsupported.is_some()))
    {
      return changed;
    }
    let mut by_id: HashMap<_, _> = existing.subscription_nodes.iter().enumerate()
      .map(|(idx, node)| (node.id.clone(), idx)).collect();
    for mut node in incoming.subscription_nodes {
      if let Some(&idx) = by_id.get(&node.id) {
        let local = &mut existing.subscription_nodes[idx];
        if local.outbound.get("transport").is_none()
          && local.unsupported.as_deref().is_some_and(|reason| {
            matches!(reason, "暂不支持 XHTTP 传输" | "暂不支持 SPLITHTTP 传输")
          })
          && crate::singbox_sidecar::has_xhttp_transport(&node.outbound)
          && node.unsupported.is_none()
        {
          node.enabled = local.enabled;
          *local = node;
          changed = true;
        }
      } else if legacy {
        by_id.insert(node.id.clone(), existing.subscription_nodes.len());
        existing.subscription_nodes.push(node);
        changed = true;
      }
    }
    changed
  }

  pub(super) fn is_placeholder_alias(raw: &str) -> bool {
    let clean = raw.trim();
    clean.is_empty() || clean == "待登录账号" || clean == "已登录账号"
  }

  pub(super) fn sanitize_synced_agent_name(
    provider_id: &ProviderId,
    raw: Option<&str>,
  ) -> Option<String> {
    raw
      .map(str::trim)
      .filter(|s| {
        !s.is_empty()
          && s.chars().count() <= 40
          && !s.contains('@')
          && !Self::is_agent_name_noise(provider_id, s)
      })
      .map(ToString::to_string)
  }

  pub(super) fn merge_synced_account_identity(
    existing: &mut AccountRecord,
    incoming: &AccountRecord,
    accept_cookie: bool,
  ) {
    if let Some(inc_agent) =
      Self::sanitize_synced_agent_name(&incoming.provider_id, incoming.agent_name.as_deref())
    {
      let existing_invalid = existing.agent_name.as_deref()
        .is_some_and(|s| Self::is_agent_name_noise(&existing.provider_id, s));
      if accept_cookie || existing.agent_name.is_none() || existing_invalid {
        existing.agent_name = Some(inc_agent);
      }
    }
    let inc_alias_trim = incoming.alias.trim();
    if !inc_alias_trim.is_empty() && !Self::is_stale_muse_alias(incoming) {
      let ext_placeholder = Self::is_placeholder_alias(&existing.alias);
      let inc_placeholder = Self::is_placeholder_alias(inc_alias_trim);
      if !inc_placeholder && (existing.auto_alias || ext_placeholder || !incoming.auto_alias) {
        existing.alias = inc_alias_trim.to_string();
        existing.auto_alias = incoming.auto_alias;
      } else if ext_placeholder
        && inc_placeholder
        && (existing.alias.trim() != "已登录账号" || inc_alias_trim == "已登录账号")
      {
        existing.alias = inc_alias_trim.to_string();
        existing.auto_alias = incoming.auto_alias;
      }
    }
    if existing.provider_id.is_muse() && Self::is_placeholder_alias(&existing.alias) {
      if let Some(ag) = Self::sanitize_synced_agent_name(&existing.provider_id, existing.agent_name.as_deref()) {
        existing.alias = ag;
        existing.auto_alias = true;
      }
    }
    let inc_remark = incoming
      .remark
      .as_deref()
      .map(|s| s.trim().chars().take(32).collect::<String>())
      .filter(|s| !s.is_empty());
    if let Some(r) = inc_remark {
      if existing.remark.is_none() || accept_cookie || existing.remark.as_deref() != Some(r.as_str()) {
        existing.remark = Some(r);
      }
    }
    let inc_email = incoming
      .account_email
      .as_deref()
      .map(|s| s.trim().chars().take(120).collect::<String>())
      .filter(|s| !s.is_empty());
    if incoming.account_email_manual {
      if let Some(email) = inc_email {
        existing.account_email = Some(email);
        existing.account_email_manual = true;
      }
    } else if !existing.account_email_manual {
      if let Some(email) = inc_email {
        if existing.account_email.is_none() || accept_cookie {
          existing.account_email = Some(email);
          existing.account_email_manual = false;
        }
      } else if existing.account_email.is_none() && crate::storage::looks_like_email(&existing.alias) {
        existing.account_email = Some(existing.alias.trim().to_string());
        existing.account_email_manual = false;
      }
    }
  }

  pub(super) fn merge_synced_direct_chat_messages(
    existing: &mut Vec<crate::storage::GroupChatMessage>,
    incoming: Vec<crate::storage::GroupChatMessage>,
  ) {
    for msg in incoming {
      if let Some(existing_msg) = existing.iter_mut().find(|m| m.id == msg.id) {
        let _ = Self::merge_message_media_sync_blobs(existing_msg, &msg);
      } else {
        existing.push(msg);
      }
    }
    existing.sort_by_key(|m| m.created_at_ms);
    if existing.len() > 80 {
      let excess = existing.len() - 80;
      existing.drain(..excess);
    }
  }

  pub(super) async fn apply_sync_bundle(
    self: &Arc<Self>,
    app: &AppHandle,
    payload: crate::sync_bundle::SyncBundlePayload,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    let profile_guard = self.profile_mutation_lock.lock().await;
    let mut added_accounts = 0usize;
    let mut updated_accounts = 0usize;
    let mut merged_groups = 0usize;
    let mut merged_external_agents = 0usize;
    let mut merged_proxy_pools = 0usize;
    let mut relay_proxy_imported = false;
    let mut relay_missing_notice = false;
    let mut pending_relay_aliases: Vec<String> = Vec::new();
    let mut invalid_pinned_warnings: Vec<String> = Vec::new();
    let mut keep_ready_conflicts: Vec<String> = Vec::new();
    let mut proxy_changed_keys: Vec<AccountKey> = Vec::new();
    let mut lightweight_changed_keys: Vec<AccountKey> = Vec::new();
    #[cfg(desktop)]
    let mut proxy_reload_keys: Vec<AccountKey> = Vec::new();
    let mut pending_cookie_writes: Vec<(
      AccountKey,
      ProviderSpec,
      PathBuf,
      Vec<platform::ImportedCookieSpec>,
    )> = Vec::new();
    let mut pending_dot_writes: Vec<(
      AccountKey,
      PathBuf,
      crate::protocol_dot::DotOAuthCredentials,
    )> = Vec::new();
    let mut accepted_cookie_ts: HashMap<(ProviderId, String), u64> = HashMap::new();

    {
      let mut locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return Err("存在 UUID 归属冲突，请先处理冲突后再导入".to_string());
      }

      if !payload.custom_providers.is_empty() {
        for cp in payload.custom_providers {
          let Some(pid) = ProviderId::parse(&cp.id).filter(|p| p.is_custom()) else {
            continue;
          };
          let Ok(parsed) = Url::parse(cp.entry_url.trim()) else {
            continue;
          };
          if parsed.scheme() != "https" || cp.name.trim().is_empty() {
            continue;
          }
          if !locked
            .store
            .custom_providers
            .iter()
            .any(|existing| existing.id == pid.as_str())
            && locked.store.custom_providers.len() < 30
          {
            locked.store.custom_providers.push(cp);
          }
        }
        crate::providers::sync_custom_providers(&locked.store.custom_providers);
      }

      for tpl in payload.prompt_templates {
        if tpl.id.trim().is_empty()
          || tpl.shortcut.trim().is_empty()
          || tpl.title.trim().is_empty()
          || tpl.content.trim().is_empty()
        {
          continue;
        }
        let exists = locked.store.prompt_templates.iter().any(|existing| {
          existing.id == tpl.id || existing.shortcut.eq_ignore_ascii_case(&tpl.shortcut)
        });
        if !exists {
          locked.store.prompt_templates.push(tpl);
        }
      }

      let note_sync_baseline_ms = locked.store.settings.webdav.last_sync_at_ms;
      for incoming_note in payload.notes {
        Self::merge_note_with_conflict_copy(
          &mut locked.store.notes,
          incoming_note,
          note_sync_baseline_ms,
        );
      }
      locked.store.notes.sort_by(|a, b| {
        b.pinned
          .cmp(&a.pinned)
          .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
      });
      if locked.store.notes.len() > 500 {
        locked.store.notes.truncate(500);
      }

      if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
        for mut pool in payload.proxy_pools {
          let pool_id = pool.id.trim().to_string();
          let pool_name = pool.name.trim().to_string();
          if pool_id.is_empty() || pool_name.is_empty() {
            continue;
          }
          pool.id = pool_id;
          pool.name = pool_name;

          let mut seen_proxies = HashSet::new();
          let mut clean_proxies = Vec::new();
          for raw_proxy in pool.proxies {
            if let Some(formatted) = platform::parse_account_proxy(&raw_proxy)
              .ok()
              .flatten()
              .map(|u| platform::format_account_proxy(&u))
            {
              if seen_proxies.insert(formatted.clone()) {
                clean_proxies.push(formatted);
              }
            }
          }
          pool.proxies = clean_proxies;
          pool.timezone = pool
            .timezone
            .as_deref()
            .and_then(|t| platform::parse_account_timezone(t).ok().flatten());
          pool.subscription_url = pool
            .subscription_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && crate::protocol_client::is_safe_public_url(s, false))
            .map(ToString::to_string);
          pool.node_filter = pool
            .node_filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
          pool
            .subscription_nodes
            .retain(|n| !n.id.trim().is_empty());
          #[cfg(desktop)]
          crate::singbox_sidecar::refresh_node_support(&mut pool.subscription_nodes);

          let has_active_sub = pool.subscription_nodes.iter().any(|n| n.enabled);
          if pool.proxies.is_empty() && !has_active_sub {
            continue;
          }

          if let Some(existing) = locked.store.proxy_pools.iter_mut().find(|p| p.id == pool.id) {
            if Self::merge_synced_pool(existing, pool) {
              merged_proxy_pools += 1;
            }
          } else {
            locked.store.proxy_pools.push(pool);
            merged_proxy_pools += 1;
          }
        }
      }

      let validate_pool_binding = |pools: &[ProxyPool],
                                   raw_pool_id: Option<&str>,
                                   raw_node_id: Option<&str>|
       -> (Option<String>, Option<String>, bool) {
        let Some(pid) = raw_pool_id.map(str::trim).filter(|s| !s.is_empty()) else {
          return (None, None, false);
        };
        let Some(pool) = pools.iter().find(|p| p.id == pid) else {
          return (None, None, false);
        };
        let clean_nid = raw_node_id
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToString::to_string);
        let node_valid = match clean_nid.as_deref() {
          Some(nid) => {
            if let Some(raw_manual) = nid.strip_prefix("manual:") {
              pool.proxies.iter().any(|p| p == raw_manual)
            } else {
              pool
                .subscription_nodes
                .iter()
                .any(|n| n.enabled && n.id == nid)
            }
          }
          None => true,
        };
        // Item 04: Preserve pinned node_id even when missing/disabled rather than resetting to auto.
        (Some(pid.to_string()), clean_nid, !node_valid)
      };

      if let Some(mask) = payload.mask_account_email {
        locked.store.settings.mask_account_email = mask;
      }

      if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
        if let Some(mut inc_relay) = payload.relay_proxy {
          let manual_ok = inc_relay
            .manual_url
            .as_deref()
            .and_then(|u| platform::parse_account_proxy(u).ok().flatten())
            .map(|u| platform::format_account_proxy(&u));
          inc_relay.manual_url = manual_ok;
          let (valid_pid, valid_nid, relay_node_invalid) = validate_pool_binding(
            &locked.store.proxy_pools,
            inc_relay.pool_id.as_deref(),
            inc_relay.node_id.as_deref(),
          );
          if relay_node_invalid {
            invalid_pinned_warnings.push("全局前置代理固定节点".to_string());
          }
          inc_relay.pool_id = valid_pid;
          inc_relay.node_id = valid_nid;
          if !locked.store.settings.relay_proxy.enabled
            && inc_relay.enabled
            && (inc_relay.pool_id.is_some() || inc_relay.manual_url.is_some())
          {
            locked.store.settings.relay_proxy = inc_relay;
            relay_proxy_imported = true;
          }
        }
      }

      for mut incoming in payload.accounts {
        let Some(norm_uuid) = normalize_uuid(&incoming.uuid) else {
          continue;
        };
        if resolve_provider(&incoming.provider_id).is_none() {
          continue;
        }
        incoming.uuid = norm_uuid.clone();
        if Self::is_stale_muse_alias(&incoming) {
          incoming.alias = "已登录账号".into();
          incoming.auto_alias = true;
        }
        incoming.agent_name =
          Self::sanitize_synced_agent_name(&incoming.provider_id, incoming.agent_name.as_deref());
        if locked.store.accounts.iter().any(|existing| {
          existing.uuid == norm_uuid && existing.provider_id != incoming.provider_id
        }) {
          continue;
        }
        let proxy_valid = if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
          incoming
            .proxy_url
            .as_deref()
            .and_then(|p| platform::parse_account_proxy(p).ok().flatten())
            .map(|u| platform::format_account_proxy(&u))
        } else {
          None
        };
        let (pool_id_valid, pool_node_id_valid, acc_pinned_invalid) =
          if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
            validate_pool_binding(
              &locked.store.proxy_pools,
              incoming.proxy_pool_id.as_deref(),
              incoming.proxy_pool_node_id.as_deref(),
            )
          } else {
            (None, None, false)
          };
        if acc_pinned_invalid {
          invalid_pinned_warnings.push(incoming.alias.clone());
        }
        let tz_valid = incoming
          .timezone
          .as_deref()
          .and_then(|t| platform::parse_account_timezone(t).ok().flatten());

        if let Some(existing) = locked.store.accounts.iter_mut().find(|a| {
          a.provider_id == incoming.provider_id && a.uuid == incoming.uuid
        }) {
          let accept_cookie = existing.auth_state != AuthState::Authenticated
            || incoming.auth_updated_at_ms > existing.auth_updated_at_ms
            || (incoming.auth_updated_at_ms == 0 && existing.auth_updated_at_ms == 0);
          if accept_cookie {
            accepted_cookie_ts.insert(
              (incoming.provider_id.clone(), incoming.uuid.clone()),
              incoming.auth_updated_at_ms,
            );
          }
          Self::merge_synced_account_identity(existing, &incoming, accept_cookie);
          if incoming.created_at_ms > 0
            && (existing.created_at_ms == 0 || incoming.created_at_ms < existing.created_at_ms)
          {
            existing.created_at_ms = incoming.created_at_ms;
          }
          if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
            let prev_proxy_state = (
              existing.proxy_url.clone(),
              existing.proxy_via_relay,
              existing.proxy_pool_id.clone(),
              existing.proxy_pool_node_id.clone(),
            );
            if pool_id_valid.is_some() {
              existing.proxy_pool_id = pool_id_valid;
              existing.proxy_pool_node_id = pool_node_id_valid;
              existing.proxy_url = None;
              existing.proxy_via_relay = false;
            } else if proxy_valid.is_some() {
              existing.proxy_url = proxy_valid;
              existing.proxy_via_relay = incoming.proxy_via_relay;
              existing.proxy_pool_id = None;
              existing.proxy_pool_node_id = None;
            }
            if existing.proxy_session_nonce.is_none() && incoming.proxy_session_nonce.is_some() {
              existing.proxy_session_nonce = incoming.proxy_session_nonce;
            }
            let next_proxy_state = (
              existing.proxy_url.clone(),
              existing.proxy_via_relay,
              existing.proxy_pool_id.clone(),
              existing.proxy_pool_node_id.clone(),
            );
            if next_proxy_state != prev_proxy_state {
              proxy_changed_keys.push(AccountKey {
                provider_id: existing.provider_id.clone(),
                uuid: existing.uuid.clone(),
              });
            }
          }
          if tz_valid.is_some() {
            existing.timezone = tz_valid;
          }
          if existing.avatar_url.is_none() && incoming.avatar_url.is_some() {
            existing.avatar_url = incoming.avatar_url;
          }
          if incoming.lightweight_chat && !existing.lightweight_chat {
            existing.lightweight_chat = true;
            lightweight_changed_keys.push(AccountKey {
              provider_id: existing.provider_id.clone(),
              uuid: existing.uuid.clone(),
            });
          }
          let prev_kr = existing.keep_ready;
          match (incoming.keep_ready_updated_at_ms, existing.keep_ready_updated_at_ms) {
            (Some(inc_ts), Some(ext_ts)) => {
              if inc_ts > ext_ts {
                existing.keep_ready = incoming.keep_ready;
                existing.keep_ready_updated_at_ms = Some(inc_ts);
              }
            }
            (Some(inc_ts), None) => {
              existing.keep_ready = incoming.keep_ready;
              existing.keep_ready_updated_at_ms = Some(inc_ts);
            }
            (None, Some(_)) => {}
            (None, None) => {
              if incoming.keep_ready {
                existing.keep_ready = true;
              }
            }
          }
          let changed_kr = prev_kr != existing.keep_ready;
          let ek = AccountKey {
            provider_id: existing.provider_id.clone(),
            uuid: existing.uuid.clone(),
          };
          let muse_kr_off = existing.provider_id.is_muse() && !existing.keep_ready;
          let existing_uuid = existing.uuid.clone();
          if !incoming.cue_agents.is_empty() {
            for inc_agent in incoming.cue_agents {
              if !existing.cue_agents.iter().any(|a| a.agent_uid == inc_agent.agent_uid) {
                existing.cue_agents.push(inc_agent);
              }
            }
          }
          if existing.active_cue_agent_uid.is_none() && incoming.active_cue_agent_uid.is_some() {
            existing.active_cue_agent_uid = incoming.active_cue_agent_uid;
          }
          if changed_kr {
            let next_g = locked.account_keep_ready_gen.get(&ek).copied().unwrap_or(0) + 1;
            locked.account_keep_ready_gen.insert(ek.clone(), next_g);
            if muse_kr_off {
              crate::protocol_muse::sync_muse_priority_account_pool_key_gen(
                &existing_uuid,
                next_g,
                None,
                None,
              );
            }
          }
          let edit_rev = locked.account_edit_revisions.get(&ek).copied().unwrap_or(0) + 1;
          locked.account_edit_revisions.insert(ek, edit_rev);
          updated_accounts += 1;
        } else {
          let mut rec = incoming;
          accepted_cookie_ts.insert(
            (rec.provider_id.clone(), rec.uuid.clone()),
            rec.auth_updated_at_ms,
          );
          if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
            if pool_id_valid.is_some() {
              rec.proxy_pool_id = pool_id_valid;
              rec.proxy_pool_node_id = pool_node_id_valid;
              rec.proxy_url = None;
              rec.proxy_via_relay = false;
            } else {
              rec.proxy_url = proxy_valid;
              rec.proxy_via_relay = rec.proxy_via_relay && rec.proxy_url.is_some();
              rec.proxy_pool_id = None;
              rec.proxy_pool_node_id = None;
            }
            if rec.proxy_pool_id.is_some() || (rec.proxy_via_relay && rec.proxy_url.is_some()) {
              proxy_changed_keys.push(AccountKey {
                provider_id: rec.provider_id.clone(),
                uuid: rec.uuid.clone(),
              });
            }
          } else {
            rec.proxy_url = None;
            rec.proxy_via_relay = false;
            rec.proxy_pool_id = None;
            rec.proxy_pool_node_id = None;
            rec.proxy_session_nonce = None;
          }
          rec.remark = rec
            .remark
            .as_deref()
            .map(|s| s.trim().chars().take(32).collect::<String>())
            .filter(|s| !s.is_empty());
          rec.account_email = rec
            .account_email
            .as_deref()
            .map(|s| s.trim().chars().take(120).collect::<String>())
            .filter(|s| !s.is_empty());
          if rec.account_email.is_none() {
            rec.account_email_manual = false;
            if crate::storage::looks_like_email(&rec.alias) {
              rec.account_email = Some(rec.alias.trim().to_string());
            }
          }
          rec.timezone = tz_valid;
          rec.auth_state = AuthState::Unknown;
          rec.cookie_expires_at_ms = None;
          rec.cookie_session_only = false;
          if rec.alias.trim().is_empty() {
            rec.alias = rec
              .agent_name
              .clone()
              .unwrap_or_else(|| format!("账号 {}", locked.store.accounts.len() + 1));
            rec.auto_alias = true;
          } else if rec.provider_id.is_muse() && Self::is_placeholder_alias(&rec.alias) {
            if let Some(ref ag) = rec.agent_name {
              rec.alias = ag.clone();
              rec.auto_alias = true;
            }
          }
          let new_ek = AccountKey {
            provider_id: rec.provider_id.clone(),
            uuid: rec.uuid.clone(),
          };
          let edit_rev = locked.account_edit_revisions.get(&new_ek).copied().unwrap_or(0) + 1;
          locked.account_edit_revisions.insert(new_ek.clone(), edit_rev);
          locked.store.accounts.push(rec);
          added_accounts += 1;
        }
      }

      for ext in payload.external_agents {
        if ext.id.trim().is_empty() || ext.name.trim().is_empty() {
          continue;
        }
        if ext.kind == ExternalAgentKind::LocalCli {
          // 出于安全考虑，禁止从外部同步包直接导入本地 CLI 执行命令
          continue;
        }
        let Ok(validated) = group_transport::normalize_external_agent_input(
          Some(ext.id.as_str()),
          ext.kind,
          &ext.name,
          &ext.base_url,
          &ext.api_key,
          &ext.model,
          &ext.command,
          ext.args,
          ext.workdir.as_deref(),
          Some(ext.created_at_ms),
        ) else {
          continue;
        };
        if !crate::protocol_client::is_safe_public_url(&validated.base_url, true) {
          continue;
        }
        if !locked.store.external_agents.iter().any(|e| e.id == validated.id) {
          locked.store.external_agents.push(validated);
          merged_external_agents += 1;
        }
      }

      for mut grp in payload.group_chats {
        if grp.id.trim().is_empty() || grp.name.trim().is_empty() {
          continue;
        }
        let accs_snapshot = locked.store.accounts.clone();
        let exts_snapshot = locked.store.external_agents.clone();
        let member_valid = |m: &AccountKey| -> bool {
          let base = base_account_key(m);
          if base.provider_id.is_external() {
            exts_snapshot.iter().any(|e| e.account_key() == base)
          } else {
            accs_snapshot
              .iter()
              .any(|a| a.provider_id == base.provider_id && a.uuid == base.uuid)
          }
        };
        grp.members.retain(&member_valid);
        grp.member_roles.retain(|r| member_valid(&r.member));
        grp.thread_bindings.retain(|tb| member_valid(&tb.member));
        if grp.commander.as_ref().is_some_and(|c| !grp.members.contains(c)) {
          grp.commander = grp.members.first().cloned();
        }
        if let Some(existing) = locked.store.group_chats.iter_mut().find(|g| g.id == grp.id) {
          for m in grp.members {
            if !existing.members.contains(&m) {
              existing.members.push(m);
            }
          }
          for role in grp.member_roles {
            if existing.members.contains(&role.member)
              && !existing.member_roles.iter().any(|r| r.member == role.member)
            {
              existing.member_roles.push(role);
            }
          }
          if existing.workflow_mode == GroupWorkflowMode::Parallel
            && grp.workflow_mode != GroupWorkflowMode::Parallel
          {
            existing.workflow_mode = grp.workflow_mode;
            existing.max_relay_hops = grp.max_relay_hops;
          }
          if existing.commander.is_none() && grp.commander.is_some() {
            existing.commander = grp.commander.filter(|c| existing.members.contains(c));
          }
          if existing.shared_context.trim().is_empty() && !grp.shared_context.trim().is_empty() {
            existing.shared_context = grp.shared_context;
          }
          for sk in grp.shared_skills {
            if !existing.shared_skills.iter().any(|s| s.id == sk.id) {
              existing.shared_skills.push(sk);
            }
          }
          for msg in grp.messages {
            if let Some(existing_msg) = existing.messages.iter_mut().find(|m| m.id == msg.id) {
              let _ = Self::merge_message_media_sync_blobs(existing_msg, &msg);
            } else {
              existing.messages.push(msg);
            }
          }
          existing.messages.sort_by_key(|m| m.created_at_ms);
        } else if !grp.members.is_empty() {
          locked.store.group_chats.push(grp);
          merged_groups += 1;
        }
      }

      for mut dc in payload.cue_direct_chats {
        let Some(norm_uuid) = normalize_uuid(&dc.account_uuid) else {
          continue;
        };
        let target_pid = dc.provider_id.clone().unwrap_or_else(ProviderId::cue);
        let owner_exists = if target_pid.is_external() {
          locked.store.external_agents.iter().any(|e| {
            e.account_key()
              == AccountKey {
                provider_id: target_pid.clone(),
                uuid: norm_uuid.clone(),
              }
          })
        } else {
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == target_pid && a.uuid == norm_uuid)
        };
        if !owner_exists {
          continue;
        }
        dc.account_uuid = norm_uuid.clone();
        dc.provider_id = if target_pid.is_cue() {
          None
        } else {
          Some(target_pid.clone())
        };
        for m in &mut dc.messages {
          if matches!(
            m.status,
            GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
          ) {
            m.stage_label = None;
            if m.content.trim().is_empty() {
              m.status = GroupReplyStatus::Error;
              m.error.get_or_insert_with(|| "同步时上轮回复未完成".to_string());
            } else {
              m.status = GroupReplyStatus::Done;
            }
          }
        }
        if let Some(existing) = locked.store.cue_direct_chats.iter_mut().find(|c| {
          c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &target_pid
            && c.account_uuid == norm_uuid
        }) {
          if existing.thread_url.is_none() && dc.thread_url.is_some() {
            existing.thread_url = dc.thread_url;
          }
          Self::merge_synced_direct_chat_messages(&mut existing.messages, dc.messages);
          for topic in dc.archived_topics {
            if !existing.archived_topics.iter().any(|t| t.id == topic.id) {
              existing.archived_topics.push(topic);
            }
          }
          if existing.archived_topics.len() > 30 {
            existing.archived_topics.truncate(30);
          }
        } else {
          locked.store.cue_direct_chats.push(dc);
        }
      }

      let app_data_dir = locked.app_data_dir.clone();
      for acc in &locked.store.accounts {
        if !accepted_cookie_ts.contains_key(&(acc.provider_id.clone(), acc.uuid.clone())) {
          continue;
        }
        let key_str = format!("{}:{}", acc.provider_id.as_str(), acc.uuid);
        if acc.provider_id.is_dot() {
          if let Some(creds) = payload.dot_oauth_credentials.get(&key_str) {
            pending_dot_writes.push((
              AccountKey {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
              },
              app_data_dir.join("profiles").join(&acc.uuid),
              creds.clone(),
            ));
          }
        }
        let Some(specs) = payload.account_cookies.get(&key_str) else {
          continue;
        };
        if specs.is_empty() {
          continue;
        }
        let Some(spec) = resolve_provider(&acc.provider_id) else {
          continue;
        };
        if !spec.info.enabled {
          continue;
        }
        let mut merged_specs = specs.clone();
        if acc.provider_id.is_cue() {
          let extracted_tok = specs
            .iter()
            .find(|c| {
              c.name.trim().eq_ignore_ascii_case("cue_session_id") && !c.value.trim().is_empty()
            })
            .or_else(|| {
              specs.iter().find(|c| {
                c.name.trim().eq_ignore_ascii_case("session_id") && !c.value.trim().is_empty()
              })
            })
            .map(|c| c.value.trim().to_string());
          if let Some(tok) = extracted_tok {
            for extra in crate::protocol_cue::build_cue_cookie_specs(&tok) {
              let extra_dom = extra.domain.trim().trim_start_matches('.').to_ascii_lowercase();
              let already_has = merged_specs.iter().any(|existing| {
                existing.name.trim().eq_ignore_ascii_case(&extra.name)
                  && existing
                    .domain
                    .trim()
                    .trim_start_matches('.')
                    .to_ascii_lowercase()
                    == extra_dom
              });
              if !already_has {
                merged_specs.push(extra);
              }
            }
          }
        }
        let key = AccountKey {
          provider_id: acc.provider_id.clone(),
          uuid: acc.uuid.clone(),
        };
        pending_cookie_writes.push((
          key,
          spec,
          app_data_dir.join("profiles").join(&acc.uuid),
          merged_specs,
        ));
      }

      #[cfg(desktop)]
      {
        let kr_demotions = Self::enforce_keep_ready_limits_after_merge(&mut locked.store);
        for (dk, alias, reason) in kr_demotions {
          let next_g = locked.account_keep_ready_gen.get(&dk).copied().unwrap_or(0) + 1;
          locked.account_keep_ready_gen.insert(dk.clone(), next_g);
          locked.keep_ready_waiting_reasons.remove(&dk);
          locked.keep_ready_errors.insert(dk.clone(), reason.clone());
          if dk.provider_id.is_muse() {
            crate::protocol_muse::sync_muse_priority_account_pool_key_gen(
              &dk.uuid,
              next_g,
              None,
              None,
            );
          }
          keep_ready_conflicts.push(format!("{alias}（{reason}）"));
        }
      }

      if include_proxy && platform::SUPPORTS_ACCOUNT_PROXY {
        let relay_ok = locked.store.settings.relay_proxy.enabled
          && crate::singbox_sidecar::resolve_relay_outbound(
            &locked.store.settings.relay_proxy,
            &locked.store.proxy_pools,
          )
          .is_some();
        if !relay_ok {
          let pending_keys: Vec<(AccountKey, String, bool)> = locked
            .store
            .accounts
            .iter()
            .filter(|a| a.proxy_via_relay && a.proxy_pool_id.is_none())
            .map(|a| {
              (
                AccountKey {
                  provider_id: a.provider_id.clone(),
                  uuid: a.uuid.clone(),
                },
                a.alias.clone(),
                a.keep_ready,
              )
            })
            .collect();
          if !pending_keys.is_empty() {
            relay_missing_notice = true;
            for (pk, palias, is_kr) in pending_keys {
              pending_relay_aliases.push(palias);
              if is_kr {
                locked.keep_ready_errors.insert(
                  pk,
                  "已开启「通过前置代理」，本机缺少可用全局前置代理（待配置后放行）".to_string(),
                );
              }
            }
          }
        }
      }

      #[cfg(desktop)]
      {
        let mut relayout_lightweight = false;
        for key in &lightweight_changed_keys {
          locked.prewarm_failed.remove(key);
          locked.keep_ready_errors.remove(key);
          locked.muse_vm_keep_alive_state.remove(key);
          let ready_for_lightweight = locked.store.accounts.iter().any(|a| {
            a.provider_id == key.provider_id
              && a.uuid == key.uuid
              && a.lightweight_chat
              && a.auth_state == crate::storage::AuthState::Authenticated
          });
          if !ready_for_lightweight {
            continue;
          }
          if let Some(entry) = locked.warm_pool.remove(key) {
            if let Some(wv) = app.get_webview(&entry.webview_label) {
              if let Ok(cur_url) = wv.url() {
                if Self::is_direct_thread_url(&key.provider_id, cur_url.as_str()) {
                  let url_str = cur_url.to_string();
                  if let Some(chat) = locked.store.cue_direct_chats.iter_mut().find(|c| {
                    c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &key.provider_id
                      && c.account_uuid == key.uuid
                  }) {
                    if chat.thread_url.as_deref() != Some(url_str.as_str()) {
                      chat.thread_url = Some(url_str);
                    }
                  } else {
                    locked.store.cue_direct_chats.push(CueDirectChatRecord {
                      provider_id: Some(key.provider_id.clone()),
                      account_uuid: key.uuid.clone(),
                      thread_url: Some(url_str),
                      last_remote_event_id: None,
                      active_topic_id: None,
                      active_topic_title: None,
                      archived_topics: Vec::new(),
                      messages: Vec::new(),
                    });
                  }
                }
              }
            }
            Self::close_warm_entry(app, entry);
          }
          if locked
            .active_slot
            .as_ref()
            .is_some_and(|s| &s.account_key == key)
          {
            relayout_lightweight = true;
          }
        }
        let mut affected_proxy_keys: HashSet<AccountKey> =
          proxy_changed_keys.iter().cloned().collect();
        if merged_proxy_pools > 0 || relay_proxy_imported {
          for acc in &locked.store.accounts {
            let uses_pool = merged_proxy_pools > 0 && acc.proxy_pool_id.is_some();
            let uses_relay =
              relay_proxy_imported && (acc.proxy_via_relay || acc.proxy_pool_id.is_some());
            if uses_pool || uses_relay {
              affected_proxy_keys.insert(AccountKey {
                provider_id: acc.provider_id.clone(),
                uuid: acc.uuid.clone(),
              });
            }
          }
        }
        for key in &affected_proxy_keys {
          locked.prewarm_failed.remove(key);
          locked.keep_ready_errors.remove(key);
          locked.muse_vm_keep_alive_state.remove(key);
          if locked
            .active_slot
            .as_ref()
            .is_some_and(|s| &s.account_key == key)
            && !lightweight_changed_keys.contains(key)
            && !proxy_reload_keys.contains(key)
          {
            proxy_reload_keys.push(key.clone());
          }
          if let Some(entry) = locked.warm_pool.remove(key) {
            Self::close_warm_entry(app, entry);
          }
        }
        if relayout_lightweight {
          Self::apply_desktop_layout_locked(app, &locked);
        }
      }

      if merged_proxy_pools > 0 || !proxy_changed_keys.is_empty() || relay_proxy_imported {
        self.proxy_config_version.fetch_add(1, Ordering::AcqRel);
      }

      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      self.persist_store_serialized(save_rev).await?;
    }

    if merged_proxy_pools > 0 || !proxy_changed_keys.is_empty() || relay_proxy_imported {
      let _ = self.sync_singbox_runtime(app).await;
    }

    #[cfg(desktop)]
    {
      if merged_proxy_pools > 0 || relay_proxy_imported {
        self.close_all_muse_network_windows(app);
      } else {
        for key in &proxy_changed_keys {
          self.close_muse_network_windows_for_account(app, key);
        }
      }
    }

    let resolved_cookie_writes: Vec<_> = if pending_cookie_writes.is_empty() {
      Vec::new()
    } else {
      let locked = self.inner.lock().await;
      pending_cookie_writes
        .into_iter()
        .map(|(key, spec, profile_dir, specs)| {
          let proxy_raw = locked
            .store
            .accounts
            .iter()
            .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
            .and_then(|acc| {
              Self::resolve_account_effective_proxy(&locked.store, acc)
                .ok()
                .flatten()
                .map(|u| platform::format_account_proxy(&u))
                .or_else(|| acc.proxy_url.clone())
            })
            .unwrap_or_default();
          (key, spec, proxy_raw, profile_dir, specs)
        })
        .collect()
    };

    let mut skipped_cookie_accounts = 0usize;
    let mut first_cookie_err: Option<String> = None;
    let mut refreshed_keys: Vec<AccountKey> = Vec::new();

    let mut cookie_ok_keys: HashSet<AccountKey> = HashSet::new();

    for (key, spec, proxy_raw, profile_dir, specs) in resolved_cookie_writes {
      let Ok(url) = Url::parse(&spec.info.entry_url) else {
        skipped_cookie_accounts += 1;
        continue;
      };
      match self
        .write_imported_cookies_to_store(app, &key, &url, &proxy_raw, &profile_dir, &specs)
        .await
      {
        Ok(_) => {
          if cookie_ok_keys.insert(key.clone()) {
            refreshed_keys.push(key);
          }
        }
        Err(err) => {
          crate::applog!(
            "[sync-cookie-import] failed {:?} {}: {}",
            key.provider_id, key.uuid, err
          );
          if first_cookie_err.is_none() {
            first_cookie_err = Some(err);
          }
          skipped_cookie_accounts += 1;
        }
      }
    }

    for (key, profile_dir, creds) in pending_dot_writes {
      match crate::protocol_dot::save_oauth_credentials(&profile_dir, &creds) {
        Ok(_) => {
          if cookie_ok_keys.insert(key.clone()) {
            refreshed_keys.push(key);
          }
        }
        Err(err) => {
          crate::applog!("[sync-dot-oauth-import] failed {}: {}", key.uuid, err);
          if first_cookie_err.is_none() {
            first_cookie_err = Some(err);
          }
          if !cookie_ok_keys.contains(&key) {
            skipped_cookie_accounts += 1;
          }
        }
      }
    }
    let imported_cookie_accounts = cookie_ok_keys.len();

    let snap = {
      let mut locked = self.inner.lock().await;
      let cleanup_changed = locked.store.finish_imported_logins(&cookie_ok_keys);
      let sync_mark_ts = now_ms();
      locked
        .recent_synced_cookie_keys
        .retain(|_, ts| sync_mark_ts.saturating_sub(*ts) <= 60_000);
      for key in &refreshed_keys {
        locked.account_page_errors.remove(key);
        locked
          .recent_synced_cookie_keys
          .insert(key.clone(), sync_mark_ts);
        #[cfg(desktop)]
        {
          locked.prewarm_failed.remove(key);
          locked.cookie_checked_at.remove(key);
        }
        if let Some(target) = locked
          .store
          .accounts
          .iter_mut()
          .find(|a| a.provider_id == key.provider_id && a.uuid == key.uuid)
        {
          target.auth_state = AuthState::Unknown;
          if let Some(&ts) = accepted_cookie_ts.get(&(key.provider_id.clone(), key.uuid.clone())) {
            if ts > target.auth_updated_at_ms {
              target.auth_updated_at_ms = ts;
            }
          }
          target.cookie_expires_at_ms = None;
          target.cookie_session_only = false;
        }
      }
      let mut notice = format!(
        "同步完成：新增 {} 个账号，更新 {} 个账号，写入 {} 个账号登录态",
        added_accounts, updated_accounts, imported_cookie_accounts
      );
      if merged_proxy_pools > 0 {
        notice.push_str(&format!("，合并 {} 个代理池", merged_proxy_pools));
      }
      if skipped_cookie_accounts > 0 {
        let reason = first_cookie_err.unwrap_or_else(|| "未知错误".to_string());
        notice.push_str(&format!(
          "，{} 个账号登录态写入失败（{}）",
          skipped_cookie_accounts, reason
        ));
      }
      if relay_missing_notice {
        let who = if pending_relay_aliases.is_empty() {
          String::new()
        } else {
          format!("（{}）", pending_relay_aliases.join("、"))
        };
        notice.push_str(&format!(
          "；待配置全局前置代理{who}：本机缺少可用前置线路，补齐前置配置前已阻止这些账号直接走落地代理"
        ));
      }
      if !invalid_pinned_warnings.is_empty() {
        notice.push_str(&format!(
          "；以下固定节点绑定已失效并保留待重选：{}",
          invalid_pinned_warnings.join("、")
        ));
      }
      if !keep_ready_conflicts.is_empty() {
        notice.push_str(&format!(
          "；以下账号常驻规则冲突已自动降级并停止常驻：{}",
          keep_ready_conflicts.join("；")
        ));
      }
      locked.notice = Some(notice);
      let snap = Self::snapshot_from_locked(&locked);
      if cleanup_changed {
        let revision = self.bump_store_disk_revision();
        drop(locked);
        self.persist_store_serialized(revision).await?;
      } else {
        self.schedule_debounced_store_save();
      }
      snap
    };
    drop(profile_guard);
    self.emit_snapshot(app, &snap);

    for key in &refreshed_keys {
      if key.provider_id.is_cue() {
        let _ = self.refresh_cue_account_status(app, &key.uuid).await;
      } else if key.provider_id.is_xiaodou() || key.provider_id.is_dot() {
        let _ = self
          .refresh_lightweight_account_status(app, key.clone(), false)
          .await;
      } else if key.provider_id.is_hark() || key.provider_id.is_muse() {
        let is_lightweight = {
          let locked = self.inner.lock().await;
          locked
            .store
            .accounts
            .iter()
            .any(|a| a.provider_id == key.provider_id && a.uuid == key.uuid && a.lightweight_chat)
        };
        if is_lightweight {
          let _ = self
            .refresh_lightweight_account_status(app, key.clone(), false)
            .await;
        }
      }
    }

    #[cfg(desktop)]
    for key in refreshed_keys
      .iter()
      .chain(proxy_reload_keys.iter().filter(|k| !refreshed_keys.contains(k)))
    {
      let should_reload = {
        let locked = self.inner.lock().await;
        locked
          .active_slot
          .as_ref()
          .is_some_and(|s| &s.account_key == key)
          || locked.warm_pool.contains_key(key)
      };
      if should_reload {
        let _ = self
          .reload_account(app, key.provider_id.as_str(), &key.uuid)
          .await;
      }
    }

    let final_snap = self.get_snapshot().await;

    Ok(ImportSyncBundleResponse {
      snapshot: final_snap,
      summary: crate::sync_bundle::SyncImportSummary {
        added_accounts,
        updated_accounts,
        imported_cookie_accounts,
        skipped_cookie_accounts,
        merged_groups,
        merged_external_agents,
        merged_proxy_pools,
        keep_ready_conflicts,
      },
    })
  }

  pub async fn export_sync_bundle(
    &self,
    app: &AppHandle,
    passphrase: String,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::ExportSyncBundleResponse, String> {
    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref())
      .await?;
    let account_count = payload.accounts.len();
    let bundle_json = crate::sync_bundle::encrypt_sync_bundle(&payload, &passphrase)?;
    let filename = format!("account-manager-sync-{}.maam", now_ms() / 1000);

    #[cfg(desktop)]
    let (saved_path, download_id) = {
      let base_dir = app
        .path()
        .download_dir()
        .ok()
        .filter(|p| p.exists())
        .unwrap_or_else(|| app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from(".")));
      let dest = base_dir.join(&filename);
      if std::fs::write(&dest, bundle_json.as_bytes()).is_ok() {
        let id = self.download_counter.fetch_add(1, Ordering::SeqCst);
        self
          .recent_downloads
          .lock()
          .unwrap_or_else(|e| e.into_inner())
          .insert(id, dest.clone());
        (Some(dest.to_string_lossy().to_string()), Some(id))
      } else {
        (None, None)
      }
    };
    #[cfg(not(desktop))]
    let (saved_path, download_id) = {
      let _ = app;
      (None, None)
    };

    Ok(crate::sync_bundle::ExportSyncBundleResponse {
      filename,
      saved_path,
      download_id,
      bundle_json,
      account_count,
      cookie_account_count,
    })
  }

  pub async fn import_sync_bundle(
    self: &Arc<Self>,
    app: &AppHandle,
    bundle_json: String,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    let payload = crate::sync_bundle::decrypt_sync_bundle(&bundle_json, &passphrase)?;
    self.apply_sync_bundle(app, payload, include_proxy).await
  }

  pub async fn start_lan_sync_share(
    &self,
    app: &AppHandle,
    passphrase: Option<String>,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::LanSyncShareInfo, String> {
    let _ = self.stop_lan_sync_share(app).await;

    let pass = match passphrase.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
      Some(p) => crate::sync_bundle::validate_sync_passphrase(p)?,
      None => crate::sync_bundle::generate_lan_pin(),
    };

    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref())
      .await?;
    let account_count = payload.accounts.len();
    let encrypted = crate::sync_bundle::encrypt_sync_bundle(&payload, &pass)?;
    let started = crate::sync_bundle::spawn_lan_sync_server(encrypted, pass.clone(), 3, 180).await?;

    {
      let mut locked = self.inner.lock().await;
      if let Some(prev) = locked.lan_sync_cancel.take() {
        let _ = prev.send(());
      }
      locked.lan_sync_cancel = Some(started.cancel_tx);
    }

    Ok(crate::sync_bundle::LanSyncShareInfo {
      mode: "lan".to_string(),
      relay_url: None,
      address: started.address,
      passphrase: pass,
      sync_uri: started.sync_uri,
      qr_svg: started.qr_svg,
      expires_at_ms: started.expires_at_ms,
      max_downloads: started.max_downloads,
      account_count,
      cookie_account_count,
    })
  }

  pub async fn start_relay_sync_share(
    &self,
    app: &AppHandle,
    relay_url: Option<String>,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::LanSyncShareInfo, String> {
    let _ = self.stop_lan_sync_share(app).await;

    let base_url =
      crate::sync_bundle::normalize_relay_base_url(relay_url.as_deref().unwrap_or(""))?;
    let (payload, cookie_account_count) = self
      .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref())
      .await?;
    let account_count = payload.accounts.len();
    let prepared = crate::sync_bundle::prepare_relay_drop(&payload, &base_url, 3, 180)?;
    crate::sync_bundle::upload_relay_drop(app, &base_url, prepared.upload_json).await?;

    {
      let mut locked = self.inner.lock().await;
      locked.active_relay_drop = Some(crate::sync_bundle::ActiveRelayDrop {
        relay_url: base_url.clone(),
        channel_id: prepared.channel_id.clone(),
        delete_token: prepared.delete_token,
      });
    }

    let host = url::Url::parse(&base_url)
      .ok()
      .and_then(|u| u.host_str().map(str::to_string))
      .unwrap_or_else(|| base_url.clone());

    Ok(crate::sync_bundle::LanSyncShareInfo {
      mode: "relay".to_string(),
      relay_url: Some(base_url),
      address: format!("{host} / {}", &prepared.channel_id[..8]),
      passphrase: "每次随机 256-bit 密钥（仅含于二维码）".to_string(),
      sync_uri: prepared.sync_uri,
      qr_svg: prepared.qr_svg,
      expires_at_ms: prepared.expires_at_ms,
      max_downloads: prepared.max_downloads,
      account_count,
      cookie_account_count,
    })
  }

  pub async fn stop_lan_sync_share(&self, app: &AppHandle) -> Result<(), String> {
    let relay_drop = {
      let mut locked = self.inner.lock().await;
      if let Some(cancel) = locked.lan_sync_cancel.take() {
        let _ = cancel.send(());
      }
      locked.active_relay_drop.take()
    };
    if let Some(drop) = relay_drop {
      let _ = crate::sync_bundle::delete_relay_drop(app, &drop).await;
    }
    Ok(())
  }

  pub async fn pull_lan_sync_share(
    self: &Arc<Self>,
    app: &AppHandle,
    address: String,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    if crate::sync_bundle::is_relay_sync_uri(&address) {
      let target = crate::sync_bundle::parse_relay_target(&address, &passphrase)?;
      let resp = crate::sync_bundle::fetch_relay_drop(app, &target).await?;
      let payload = crate::sync_bundle::decrypt_relay_drop(&resp, &target.key)?;
      return self.apply_sync_bundle(app, payload, include_proxy).await;
    }
    let (ip, port, pass) = crate::sync_bundle::parse_lan_target(&address, &passphrase)?;
    let encrypted = crate::sync_bundle::fetch_lan_sync_bundle(ip, port, &pass).await?;
    let payload = crate::sync_bundle::decrypt_sync_bundle(&encrypted, &pass)?;
    self.apply_sync_bundle(app, payload, include_proxy).await
  }

  pub async fn scan_sync_qr_code(&self, app: &AppHandle) -> Result<ScanQrResult, String> {
    #[cfg(mobile)]
    {
      let res = platform::mobile::scan_qr_code(app).await?;
      Ok(ScanQrResult {
        content: res.content,
        cancelled: res.cancelled,
      })
    }
    #[cfg(not(mobile))]
    {
      let _ = app;
      Err("桌面端请使用加密备份文件或输入局域网同步地址".to_string())
    }
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn persist_cloud_sync_config(
    &self,
    app: &AppHandle,
    req_cfg: &crate::sync_bundle::CloudSyncRequestConfig,
    resolved_gist_id: Option<&str>,
    sync_passphrase: Option<&str>,
    exported_at_ms: Option<u64>,
    remote_snapshot_revision: Option<u64>,
    status_note: Option<&str>,
  ) -> Result<(), String> {
    let clean_file = crate::sync_bundle::normalize_cloud_filename(req_cfg.filename.as_deref());
    let clean_slot = crate::sync_bundle::normalize_cloud_slot_id(&req_cfg.slot_id)
      .unwrap_or_else(|_| "default".to_string());
    let snap = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.settings.webdav.clone();
      let mut next = previous.clone();
      next.provider = req_cfg.provider;
      next.url = req_cfg.url.trim().to_string();
      next.username = req_cfg.username.trim().to_string();
      next.password = req_cfg.password.clone();
      next.filename = clean_file;
      next.auth_header_name = req_cfg.auth_header_name.trim().to_string();
      next.auth_token = req_cfg.auth_token.trim().to_string();
      next.gist_id = resolved_gist_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| req_cfg.gist_id.trim())
        .to_string();
      next.slot_id = clean_slot;
      if let Some(pass) = sync_passphrase {
        if !pass.trim().is_empty() {
          next.sync_passphrase = pass.to_string();
        }
      }
      if let Some(ts) = exported_at_ms {
        next.last_sync_at_ms = now_ms();
        if ts > next.last_remote_exported_at_ms {
          next.last_remote_exported_at_ms = ts;
        }
      }
      if let Some(rev) = remote_snapshot_revision {
        next.last_remote_snapshot_revision = Some(rev);
      }
      if let Some(st) = status_note {
        next.last_sync_status = st.to_string();
      }
      locked.store.settings.webdav = next;
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked.store.settings.webdav = previous;
        return Err(err);
      }
      let locked = self.inner.lock().await;
      Self::snapshot_from_locked(&locked)
    };
    self.emit_snapshot(app, &snap);
    Ok(())
  }

  pub async fn test_cloud_sync(
    &self,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
  ) -> Result<crate::sync_bundle::CloudSyncTestResult, String> {
    let res = crate::sync_bundle::test_cloud_sync_connection(app, &cfg).await?;
    let _ = self
      .persist_cloud_sync_config(
        app,
        &cfg,
        res.resolved_gist_id.as_deref(),
        None,
        None,
        None,
        Some("云端连接测试通过"),
      )
      .await;
    Ok(res)
  }

  pub async fn push_cloud_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    passphrase: String,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::CloudSyncPushResult, String> {
    crate::sync_bundle::validate_cloud_sync_request_config(&cfg, false)?;
    let _ = crate::sync_bundle::validate_sync_passphrase(&passphrase)?;
    let _guard = self.webdav_sync_lock.lock().await;
    if cfg.provider == CloudSyncProvider::SelfHosted {
      self
        .ensure_self_hosted_media_blobs_uploaded(app, &cfg.url, &cfg.auth_token, &passphrase)
        .await;
    }

    let (mut remote_ts_seen, mut last_applied_rev) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      (w.last_remote_exported_at_ms, w.last_remote_snapshot_revision)
    };
    let mut expected_rev: Option<u64> = None;

    for attempt in 0..3usize {
      if (attempt == 0
        && crate::sync_bundle::validate_cloud_sync_request_config(&cfg, true).is_ok())
        || attempt > 0
      {
        match crate::sync_bundle::download_cloud_sync_bundle_checked(app, &cfg).await? {
          crate::sync_bundle::CloudSyncDownloadOutcome::NotFound { revision } => {
            expected_rev = revision.or(expected_rev);
          }
          crate::sync_bundle::CloudSyncDownloadOutcome::Found {
            encrypted_json,
            revision,
          } => {
            expected_rev = revision.or(expected_rev);
            let remote_payload =
              crate::sync_bundle::decrypt_sync_bundle(&encrypted_json, &passphrase)?;
            let rev_changed = revision.is_some() && revision != last_applied_rev;
            if attempt > 0 || rev_changed || remote_payload.exported_at_ms > remote_ts_seen {
              remote_ts_seen = remote_ts_seen.max(remote_payload.exported_at_ms);
              let _ = self
                .apply_sync_bundle(app, remote_payload, include_proxy)
                .await?;
              last_applied_rev = revision.or(last_applied_rev);
            }
          }
        }
      }

      let ver = self.store_mutation_version.load(Ordering::SeqCst);
      let (payload, cookie_account_count) = self
        .build_sync_bundle_payload(app, include_proxy, account_keys.as_deref())
        .await?;
      let exported_at = payload.exported_at_ms.max(remote_ts_seen);
      let account_count = payload.accounts.len();
      let encrypted = crate::sync_bundle::encrypt_sync_bundle(&payload, &passphrase)?;
      let size_bytes = encrypted.len();

      match crate::sync_bundle::upload_cloud_sync_bundle_checked(
        app,
        &cfg,
        encrypted,
        expected_rev,
      )
      .await
      {
        Ok((remote_url, resolved_gist_id, new_rev)) => {
          self
            .last_pushed_mutation_version
            .store(ver, Ordering::SeqCst);
          let _ = self
            .persist_cloud_sync_config(
              app,
              &cfg,
              resolved_gist_id.as_deref(),
              Some(&passphrase),
              Some(exported_at),
              new_rev,
              Some("已手动加密上传至云端"),
            )
            .await;
          return Ok(crate::sync_bundle::CloudSyncPushResult {
            remote_url,
            resolved_gist_id,
            account_count,
            cookie_account_count,
            size_bytes,
          });
        }
        Err(crate::sync_bundle::CloudSyncUploadError::RevisionConflict {
          current_revision,
          message,
        }) => {
          if attempt < 2 {
            expected_rev = current_revision;
            continue;
          }
          return Err(message);
        }
        Err(crate::sync_bundle::CloudSyncUploadError::Other(err)) => return Err(err),
      }
    }

    Err("云端快照连续发生版本冲突，请稍后重试".to_string())
  }

  pub async fn pull_cloud_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    crate::sync_bundle::validate_cloud_sync_request_config(&cfg, true)?;
    let _ = crate::sync_bundle::validate_sync_passphrase(&passphrase)?;
    let _guard = self.webdav_sync_lock.lock().await;
    let (encrypted, rev) = match crate::sync_bundle::download_cloud_sync_bundle_checked(app, &cfg).await? {
      crate::sync_bundle::CloudSyncDownloadOutcome::Found {
        encrypted_json,
        revision,
      } => (encrypted_json, revision),
      crate::sync_bundle::CloudSyncDownloadOutcome::NotFound { .. } => {
        return Err("云端尚无快照文件".to_string());
      }
    };
    let payload = crate::sync_bundle::decrypt_sync_bundle(&encrypted, &passphrase)?;
    let exported_at = payload.exported_at_ms;
    let res = self.apply_sync_bundle(app, payload, include_proxy).await?;
    let _ = self
      .persist_cloud_sync_config(
        app,
        &cfg,
        None,
        Some(&passphrase),
        Some(exported_at),
        rev,
        Some("已从云端拉取并合并"),
      )
      .await;
    Ok(res)
  }

  pub(crate) fn should_apply_remote_sync_snapshot(
    attempt: usize,
    remote_revision: Option<u64>,
    last_applied_revision: Option<u64>,
    remote_exported_at_ms: u64,
    last_remote_exported_at_ms: u64,
  ) -> bool {
    let rev_changed = remote_revision.is_some() && remote_revision != last_applied_revision;
    attempt > 0 || rev_changed || remote_exported_at_ms > last_remote_exported_at_ms
  }

  #[cfg(desktop)]
  pub(crate) fn enforce_keep_ready_limits_after_merge(
    store: &mut AccountsStoreFile,
  ) -> Vec<(AccountKey, String, String)> {
    let mut active_indices: Vec<usize> = store
      .accounts
      .iter()
      .enumerate()
      .filter(|(_, a)| a.keep_ready)
      .map(|(idx, _)| idx)
      .collect();
    if active_indices.is_empty() {
      return Vec::new();
    }
    active_indices.sort_by(|&ia, &ib| {
      let ta = store.accounts[ia].keep_ready_updated_at_ms.unwrap_or(0);
      let tb = store.accounts[ib].keep_ready_updated_at_ms.unwrap_or(0);
      tb.cmp(&ta).then_with(|| ia.cmp(&ib))
    });

    let mut temp_store = store.clone();
    for acc in &mut temp_store.accounts {
      acc.keep_ready = false;
    }

    let mut demoted = Vec::new();
    for idx in active_indices {
      let mut cand = temp_store.accounts[idx].clone();
      cand.keep_ready = true;
      match Self::validate_keep_ready_for_candidate_store(&temp_store, &cand) {
        Ok(()) => {
          temp_store.accounts[idx].keep_ready = true;
        }
        Err(reason) => {
          let acc = &mut store.accounts[idx];
          acc.keep_ready = false;
          demoted.push((
            AccountKey {
              provider_id: acc.provider_id.clone(),
              uuid: acc.uuid.clone(),
            },
            acc.alias.clone(),
            reason,
          ));
        }
      }
    }
    demoted
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_cloud_sync_config(
    self: &Arc<Self>,
    app: &AppHandle,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    sync_passphrase: &str,
    auto_sync_enabled: bool,
    auto_pull_on_startup: bool,
    auto_push_on_auth: bool,
    auto_pull_on_resume: bool,
    auto_push_interval_mins: u16,
    auto_include_proxy: bool,
  ) -> Result<ManagerSnapshot, String> {
    if auto_sync_enabled {
      crate::sync_bundle::validate_cloud_sync_request_config(&cfg, false)?;
      let _ = crate::sync_bundle::validate_sync_passphrase(sync_passphrase)?;
    }
    let clean_file = crate::sync_bundle::normalize_cloud_filename(cfg.filename.as_deref());
    let clean_slot = crate::sync_bundle::normalize_cloud_slot_id(&cfg.slot_id)
      .unwrap_or_else(|_| "default".to_string());
    let interval = auto_push_interval_mins.clamp(1, 1440);
    let (snap, next_cfg) = {
      let mut locked = self.inner.lock().await;
      let previous = locked.store.settings.webdav.clone();
      let mut next = previous.clone();
      next.provider = cfg.provider;
      next.url = cfg.url.trim().to_string();
      next.username = cfg.username.trim().to_string();
      next.password = cfg.password;
      next.filename = clean_file;
      next.auth_header_name = cfg.auth_header_name.trim().to_string();
      next.auth_token = cfg.auth_token.trim().to_string();
      next.gist_id = cfg.gist_id.trim().to_string();
      next.slot_id = clean_slot;
      next.sync_passphrase = sync_passphrase.to_string();
      next.auto_sync_enabled = auto_sync_enabled;
      next.auto_pull_on_startup = auto_pull_on_startup;
      next.auto_push_on_auth = auto_push_on_auth;
      next.auto_pull_on_resume = auto_pull_on_resume;
      next.auto_push_interval_mins = interval;
      next.auto_include_proxy = auto_include_proxy;
      next.sync_realtime_enabled = cfg.sync_realtime_enabled;
      if (previous.provider == CloudSyncProvider::SelfHosted
        && next.provider != CloudSyncProvider::SelfHosted)
        || (next.provider == CloudSyncProvider::SelfHosted
          && (previous.url.trim() != next.url || previous.username.trim() != next.username))
      {
        next.sync_events_cursor = 0;
        next.sync_failed_event_seq = None;
        next.last_remote_snapshot_revision = None;
      }
      next.last_sync_status = if auto_sync_enabled {
        format!("已开启自动同步（每 {interval} 分钟 / 登录变更即时触发）")
      } else {
        "自动同步已关闭".to_string()
      };
      locked.store.settings.webdav = next.clone();
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked.store.settings.webdav = previous;
        return Err(err);
      }
      let locked = self.inner.lock().await;
      (Self::snapshot_from_locked(&locked), next)
    };
    self
      .self_hosted_rt
      .sync_with_config(Arc::clone(self), app.clone(), next_cfg);
    let _ = snap;
    let updated_snap = self.get_snapshot().await;
    self.emit_snapshot(app, &updated_snap);
    Ok(updated_snap)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn export_cloud_sync_config_qr(
    &self,
    cfg: crate::sync_bundle::CloudSyncRequestConfig,
    sync_passphrase: String,
    auto_sync_enabled: bool,
    auto_pull_on_startup: bool,
    auto_push_on_auth: bool,
    auto_pull_on_resume: bool,
    auto_push_interval_mins: u16,
    auto_include_proxy: bool,
  ) -> Result<crate::sync_bundle::CloudSyncConfigQrResult, String> {
    let payload = crate::sync_bundle::CloudSyncSharePayload {
      v: 2,
      provider: cfg.provider,
      url: cfg.url.trim().to_string(),
      username: cfg.username.trim().to_string(),
      password: cfg.password,
      filename: crate::sync_bundle::normalize_cloud_filename(cfg.filename.as_deref()),
      auth_header_name: cfg.auth_header_name.trim().to_string(),
      auth_token: cfg.auth_token.trim().to_string(),
      gist_id: cfg.gist_id.trim().to_string(),
      slot_id: crate::sync_bundle::normalize_cloud_slot_id(&cfg.slot_id)?,
      sync_passphrase,
      encrypted_secrets: String::new(),
      auto_sync_enabled,
      auto_pull_on_startup,
      auto_push_on_auth,
      auto_pull_on_resume,
      auto_push_interval_mins: auto_push_interval_mins.clamp(1, 1440),
      auto_include_proxy,
      sync_realtime_enabled: cfg.sync_realtime_enabled,
    };
    crate::sync_bundle::encode_cloud_sync_config_uri(&payload)
  }

  pub async fn import_cloud_sync_config_uri(
    self: &Arc<Self>,
    app: &AppHandle,
    raw_uri: String,
    sync_passphrase: String,
    pull_now: bool,
  ) -> Result<ManagerSnapshot, String> {
    let payload = crate::sync_bundle::decode_cloud_sync_config_uri(&raw_uri)?;
    let (password, auth_token, imported_passphrase) =
      crate::sync_bundle::decrypt_cloud_sync_config_secrets(&payload, &sync_passphrase)?;
    let req_cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: payload.provider,
      url: payload.url,
      username: payload.username,
      password,
      filename: Some(payload.filename),
      auth_header_name: payload.auth_header_name,
      auth_token,
      gist_id: payload.gist_id,
      slot_id: payload.slot_id,
      sync_realtime_enabled: payload.sync_realtime_enabled,
    };
    let snap = self
      .update_cloud_sync_config(
        app,
        req_cfg.clone(),
        &imported_passphrase,
        payload.auto_sync_enabled,
        payload.auto_pull_on_startup,
        payload.auto_push_on_auth,
        payload.auto_pull_on_resume,
        payload.auto_push_interval_mins,
        payload.auto_include_proxy,
      )
      .await?;

    if pull_now
      && crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, true).is_ok()
    {
      let out_snap = match self
        .pull_cloud_sync(
          app,
          req_cfg,
          imported_passphrase,
          payload.auto_include_proxy,
        )
        .await
      {
        Ok(res) => res.snapshot,
        Err(err) if err.contains("404") || err.contains("尚无") => snap,
        Err(err) => return Err(err),
      };
      #[cfg(desktop)]
      {
        let mgr_plugin = Arc::clone(self);
        let app_plugin = app.clone();
        tauri::async_runtime::spawn(async move {
          mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
        });
      }
      return Ok(out_snap);
    }
    #[cfg(desktop)]
    {
      let mgr_plugin = Arc::clone(self);
      let app_plugin = app.clone();
      tauri::async_runtime::spawn(async move {
        mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
      });
    }
    Ok(snap)
  }

  pub async fn test_webdav_sync(
    &self,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    filename: Option<String>,
  ) -> Result<crate::sync_bundle::WebDavTestResult, String> {
    let res = crate::sync_bundle::test_webdav_connection(
      app,
      &url,
      &username,
      &password,
      filename.as_deref(),
    )
    .await?;
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url,
      username,
      password,
      filename,
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    let _ = self
      .persist_cloud_sync_config(app, &cfg, None, None, None, None, Some("WebDAV 连接测试通过"))
      .await;
    Ok(res)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn push_webdav_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    filename: Option<String>,
    passphrase: String,
    include_proxy: bool,
    account_keys: Option<Vec<String>>,
  ) -> Result<crate::sync_bundle::WebDavPushResult, String> {
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url,
      username,
      password,
      filename,
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    let res = self
      .push_cloud_sync(app, cfg, passphrase, include_proxy, account_keys)
      .await?;
    Ok(crate::sync_bundle::WebDavPushResult {
      remote_url: res.remote_url,
      account_count: res.account_count,
      cookie_account_count: res.cookie_account_count,
      size_bytes: res.size_bytes,
    })
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn pull_webdav_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    filename: Option<String>,
    passphrase: String,
    include_proxy: bool,
  ) -> Result<ImportSyncBundleResponse, String> {
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url,
      username,
      password,
      filename,
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    self
      .pull_cloud_sync(app, cfg, passphrase, include_proxy)
      .await
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn update_webdav_auto_sync(
    self: &Arc<Self>,
    app: &AppHandle,
    url: &str,
    username: &str,
    password: &str,
    filename: Option<&str>,
    sync_passphrase: &str,
    auto_sync_enabled: bool,
    auto_pull_on_startup: bool,
    auto_push_interval_mins: u16,
    auto_include_proxy: bool,
  ) -> Result<ManagerSnapshot, String> {
    let (push_on_auth, pull_on_resume) = {
      let locked = self.inner.lock().await;
      (
        locked.store.settings.webdav.auto_push_on_auth,
        locked.store.settings.webdav.auto_pull_on_resume,
      )
    };
    let cfg = crate::sync_bundle::CloudSyncRequestConfig {
      provider: CloudSyncProvider::Webdav,
      url: url.to_string(),
      username: username.to_string(),
      password: password.to_string(),
      filename: filename.map(ToString::to_string),
      auth_header_name: String::new(),
      auth_token: String::new(),
      gist_id: String::new(),
      slot_id: "default".to_string(),
      sync_realtime_enabled: false,
    };
    self
      .update_cloud_sync_config(
        app,
        cfg,
        sync_passphrase,
        auto_sync_enabled,
        auto_pull_on_startup,
        push_on_auth,
        pull_on_resume,
        auto_push_interval_mins,
        auto_include_proxy,
      )
      .await
  }

  #[allow(clippy::too_many_arguments)]
  pub(super) async fn update_webdav_sync_meta(
    &self,
    app: &AppHandle,
    sync_at_ms: Option<u64>,
    remote_exported_at_ms: Option<u64>,
    remote_snapshot_revision: Option<u64>,
    status: String,
    resolved_gist_id: Option<&str>,
  ) {
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let w = &mut locked.store.settings.webdav;
      if let Some(ts) = sync_at_ms {
        w.last_sync_at_ms = ts;
      }
      if let Some(rts) = remote_exported_at_ms {
        if rts > w.last_remote_exported_at_ms {
          w.last_remote_exported_at_ms = rts;
        }
      }
      if let Some(rev) = remote_snapshot_revision {
        w.last_remote_snapshot_revision = Some(rev);
      }
      if let Some(gid) = resolved_gist_id.map(str::trim).filter(|s| !s.is_empty()) {
        w.gist_id = gid.to_string();
      }
      w.last_sync_status = status;
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      if self.persist_store_serialized(save_rev).await.is_ok() {
        let locked = self.inner.lock().await;
        Some(Self::snapshot_from_locked(&locked))
      } else {
        None
      }
    };
    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
  }

  pub(crate) fn schedule_auth_cloud_push(self: &Arc<Self>, app: &AppHandle) {
    let seq = self.auth_sync_push_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
      tokio::time::sleep(tokio::time::Duration::from_secs(3)).await;
      if mgr.auth_sync_push_seq.load(Ordering::SeqCst) != seq {
        return;
      }
      let enabled = {
        let locked = mgr.inner.lock().await;
        locked.conflicts.is_empty()
          && locked.store.settings.webdav.auto_sync_enabled
          && locked.store.settings.webdav.auto_push_on_auth
      };
      if enabled {
        mgr.run_cloud_auto_push(&app_handle, true).await;
      }
    });
  }

  pub(crate) fn trigger_cloud_pull_on_resume(
    self: &Arc<Self>,
    app: &AppHandle,
    cooldown_ms: u64,
  ) {
    let now = now_ms();
    let prev = self.last_resume_pull_ms.load(Ordering::SeqCst);
    if now > prev && now - prev < cooldown_ms {
      return;
    }
    if self
      .last_resume_pull_ms
      .compare_exchange(prev, now, Ordering::SeqCst, Ordering::SeqCst)
      .is_err()
    {
      return;
    }
    let mgr = Arc::clone(self);
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
      let enabled = {
        let locked = mgr.inner.lock().await;
        locked.conflicts.is_empty()
          && locked.store.settings.webdav.auto_sync_enabled
          && locked.store.settings.webdav.auto_pull_on_resume
      };
      if enabled {
        mgr.run_cloud_auto_pull(&app_handle, false).await;
      }
    });
  }

  pub(crate) async fn run_cloud_auto_pull(
    self: &Arc<Self>,
    app: &AppHandle,
    is_startup: bool,
  ) -> CloudPullOutcome {
    let cfg = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return CloudPullOutcome::Skipped;
      }
      locked.store.settings.webdav.clone()
    };
    if !cfg.auto_sync_enabled || cfg.sync_passphrase.trim().len() < 4 {
      return CloudPullOutcome::Skipped;
    }
    if is_startup && !cfg.auto_pull_on_startup {
      return CloudPullOutcome::Skipped;
    }
    if !is_startup
      && !cfg.auto_pull_on_resume
      && !(cfg.provider == CloudSyncProvider::SelfHosted && cfg.sync_realtime_enabled)
    {
      return CloudPullOutcome::Skipped;
    }
    let req_cfg = crate::sync_bundle::CloudSyncRequestConfig::from_webdav_config(&cfg);
    if let Err(err) = crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, true) {
      return CloudPullOutcome::Failed(err);
    }
    let prefix = if is_startup { "启动" } else { "恢复" };
    let _guard = self.webdav_sync_lock.lock().await;
    let (encrypted, remote_rev) =
      match crate::sync_bundle::download_cloud_sync_bundle_checked(app, &req_cfg).await {
        Ok(crate::sync_bundle::CloudSyncDownloadOutcome::Found {
          encrypted_json,
          revision,
        }) => (encrypted_json, revision),
        Ok(crate::sync_bundle::CloudSyncDownloadOutcome::NotFound { revision }) => {
          self
            .update_webdav_sync_meta(
              app,
              None,
              None,
              revision,
              "云端尚无备份，变更后将自动创建".to_string(),
              None,
            )
            .await;
          return CloudPullOutcome::RemoteNotFound;
        }
        Err(err) => {
          self
            .update_webdav_sync_meta(
              app,
              None,
              None,
              None,
              format!("{prefix}自动拉取跳过：{err}"),
              None,
            )
            .await;
          return CloudPullOutcome::Failed(err);
        }
      };
    let payload = match crate::sync_bundle::decrypt_sync_bundle(&encrypted, &cfg.sync_passphrase) {
      Ok(p) => p,
      Err(err) => {
        self
          .update_webdav_sync_meta(
            app,
            None,
            None,
            None,
            format!("自动解密失败：{err}"),
            None,
          )
          .await;
        return CloudPullOutcome::Failed(err);
      }
    };
    let remote_ts = payload.exported_at_ms;
    let is_up_to_date = if let Some(rev) = remote_rev {
      cfg.last_remote_snapshot_revision == Some(rev)
    } else {
      remote_ts <= cfg.last_remote_exported_at_ms
    };
    if is_up_to_date {
      self
        .update_webdav_sync_meta(
          app,
          Some(now_ms()),
          None,
          remote_rev,
          format!("{prefix}检查：本地已是最新"),
          None,
        )
        .await;
      return CloudPullOutcome::UpToDate;
    }
    match self
      .apply_sync_bundle(app, payload, cfg.auto_include_proxy)
      .await
    {
      Ok(res) => {
        let mut locked = self.inner.lock().await;
        locked.notice = None;
        drop(locked);
        self
          .update_webdav_sync_meta(
            app,
            Some(now_ms()),
            Some(remote_ts),
            remote_rev,
            format!(
              "{prefix}已自动合并（新增 {} / 更新 {} 账号 / 同步 {} 登录态）",
              res.summary.added_accounts,
              res.summary.updated_accounts,
              res.summary.imported_cookie_accounts
            ),
            None,
          )
          .await;
        CloudPullOutcome::Applied
      }
      Err(err) => {
        self
          .update_webdav_sync_meta(
            app,
            None,
            None,
            None,
            format!("{prefix}自动合并失败：{err}"),
            None,
          )
          .await;
        CloudPullOutcome::Failed(err)
      }
    }
  }

  pub(super) async fn run_cloud_auto_push(self: &Arc<Self>, app: &AppHandle, bypass_interval: bool) {
    let cur_ver = self.store_mutation_version.load(Ordering::SeqCst);
    let pushed_ver = self.last_pushed_mutation_version.load(Ordering::SeqCst);
    if !bypass_interval && (cur_ver == 0 || cur_ver == pushed_ver) {
      return;
    }
    let cfg = {
      let locked = self.inner.lock().await;
      if !locked.conflicts.is_empty() {
        return;
      }
      locked.store.settings.webdav.clone()
    };
    if !cfg.auto_sync_enabled || cfg.sync_passphrase.trim().len() < 4 {
      return;
    }
    let req_cfg = crate::sync_bundle::CloudSyncRequestConfig::from_webdav_config(&cfg);
    if crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, false).is_err() {
      return;
    }
    if !bypass_interval {
      let interval_ms = u64::from(cfg.auto_push_interval_mins.max(1)) * 60_000;
      let now = now_ms();
      if cfg.last_sync_at_ms > 0 && now.saturating_sub(cfg.last_sync_at_ms) < interval_ms {
        return;
      }
    }

    let _guard = self.webdav_sync_lock.lock().await;
    let mut remote_ts_seen = cfg.last_remote_exported_at_ms;
    let mut last_applied_rev = cfg.last_remote_snapshot_revision;
    let mut expected_rev = cfg.last_remote_snapshot_revision;

    if cfg.provider == CloudSyncProvider::SelfHosted {
      self
        .ensure_self_hosted_media_blobs_uploaded(
          app,
          &cfg.url,
          &cfg.auth_token,
          &cfg.sync_passphrase,
        )
        .await;
    }

    for attempt in 0..3usize {
      if (attempt == 0 && crate::sync_bundle::validate_cloud_sync_request_config(&req_cfg, true).is_ok())
        || attempt > 0
      {
        match crate::sync_bundle::download_cloud_sync_bundle_checked(app, &req_cfg).await {
          Ok(crate::sync_bundle::CloudSyncDownloadOutcome::NotFound { revision }) => {
            expected_rev = revision.or(expected_rev);
          }
          Ok(crate::sync_bundle::CloudSyncDownloadOutcome::Found {
            encrypted_json,
            revision,
          }) => {
            expected_rev = revision.or(expected_rev);
            let remote_payload =
              match crate::sync_bundle::decrypt_sync_bundle(&encrypted_json, &cfg.sync_passphrase) {
                Ok(p) => p,
                Err(err) => {
                  self
                    .update_webdav_sync_meta(
                      app,
                      None,
                      None,
                      last_applied_rev,
                      format!("自动同步已中止（云端解密失败，保留远端快照）：{err}"),
                      None,
                    )
                    .await;
                  return;
                }
              };
            let remote_exported_at = remote_payload.exported_at_ms;
            if Self::should_apply_remote_sync_snapshot(
              attempt,
              revision,
              last_applied_rev,
              remote_exported_at,
              remote_ts_seen,
            ) {
              match self
                .apply_sync_bundle(app, remote_payload, cfg.auto_include_proxy)
                .await
              {
                Ok(_) => {
                  remote_ts_seen = remote_ts_seen.max(remote_exported_at);
                  last_applied_rev = revision.or(last_applied_rev);
                  let mut locked = self.inner.lock().await;
                  locked.notice = None;
                }
                Err(err) => {
                  self
                    .update_webdav_sync_meta(
                      app,
                      None,
                      None,
                      last_applied_rev,
                      format!("自动同步已中止（合并云端失败）：{err}"),
                      None,
                    )
                    .await;
                  return;
                }
              }
            }
          }
          Err(err) => {
            self
              .update_webdav_sync_meta(
                app,
                None,
                None,
                last_applied_rev,
                format!("自动同步已中止（拉取远端校验失败）：{err}"),
                None,
              )
              .await;
            return;
          }
        }
      }

      let target_ver = self.store_mutation_version.load(Ordering::SeqCst);
      let (payload, _) = match self
        .build_sync_bundle_payload(app, cfg.auto_include_proxy, None)
        .await
      {
        Ok(v) => v,
        Err(err) => {
          self
            .update_webdav_sync_meta(
              app,
              None,
              Some(remote_ts_seen),
              last_applied_rev,
              format!("自动同步打包失败：{err}"),
              None,
            )
            .await;
          return;
        }
      };
      let new_exported_at = payload.exported_at_ms.max(remote_ts_seen);
      let encrypted = match crate::sync_bundle::encrypt_sync_bundle(&payload, &cfg.sync_passphrase) {
        Ok(b) => b,
        Err(err) => {
          self
            .update_webdav_sync_meta(
              app,
              None,
              Some(remote_ts_seen),
              last_applied_rev,
              format!("自动加密失败：{err}"),
              None,
            )
            .await;
          return;
        }
      };
      match crate::sync_bundle::upload_cloud_sync_bundle_checked(
        app,
        &req_cfg,
        encrypted,
        expected_rev,
      )
      .await
      {
        Ok((_, resolved_gist_id, new_rev)) => {
          self
            .last_pushed_mutation_version
            .store(target_ver, Ordering::SeqCst);
          let status_label = if bypass_interval {
            "登录态变更已自动同步至云端".to_string()
          } else {
            "自动静默同步完成".to_string()
          };
          self
            .update_webdav_sync_meta(
              app,
              Some(now_ms()),
              Some(new_exported_at),
              new_rev.or(expected_rev).or(last_applied_rev),
              status_label,
              resolved_gist_id.as_deref(),
            )
            .await;
          return;
        }
        Err(crate::sync_bundle::CloudSyncUploadError::RevisionConflict {
          current_revision,
          message,
        }) => {
          if attempt < 2 {
            expected_rev = current_revision;
            continue;
          }
          self
            .update_webdav_sync_meta(
              app,
              None,
              Some(remote_ts_seen),
              last_applied_rev,
              format!("自动上传冲突：{message}"),
              None,
            )
            .await;
          return;
        }
        Err(crate::sync_bundle::CloudSyncUploadError::Other(err)) => {
          self
            .update_webdav_sync_meta(
              app,
              None,
              Some(remote_ts_seen),
              last_applied_rev,
              format!("自动上传失败：{err}"),
              None,
            )
            .await;
          return;
        }
      }
    }
  }

  pub(super) fn group_metadata_event_payload(
    g: &GroupChatRecord,
  ) -> crate::self_hosted_sync::SyncEventPayload {
    let mut slim = g.clone();
    slim.messages.clear();
    crate::self_hosted_sync::SyncEventPayload::GroupUpsert { group: slim }
  }

  pub(super) fn sanitize_sync_message_for_event(msg: &GroupChatMessage) -> GroupChatMessage {
    let mut out = msg.clone();
    for m in &mut out.media {
      if m.url.starts_with("data:") && m.url.len() > 128 * 1024 {
        m.url.clear();
      }
    }
    out
  }

  pub(super) fn merge_message_media_sync_blobs(
    existing: &mut GroupChatMessage,
    incoming: &GroupChatMessage,
  ) -> bool {
    if incoming.media.is_empty() {
      return false;
    }
    if existing.media.is_empty() {
      existing.media = incoming.media.clone();
      return true;
    }
    let mut changed = false;
    for inc in &incoming.media {
      let Some(ref sha) = inc.sync_blob_sha256 else {
        continue;
      };
      if let Some(target) = existing.media.iter_mut().find(|em| {
        em.sync_blob_sha256.is_none()
          && ((em.local_path.is_some() && em.local_path == inc.local_path)
            || (!em.url.is_empty() && em.url == inc.url)
            || (em.name.is_some() && em.name == inc.name && em.kind == inc.kind))
      }) {
        target.sync_blob_sha256 = Some(sha.clone());
        changed = true;
      }
    }
    changed
  }

  pub(super) async fn ensure_self_hosted_media_blobs_uploaded(
    &self,
    app: &AppHandle,
    url: &str,
    token: &str,
    passphrase: &str,
  ) {
    if url.trim().is_empty()
      || token.trim().is_empty()
      || passphrase.trim().chars().count() < 4
    {
      return;
    }
    let (app_data_dir, pending_files) = {
      let locked = self.inner.lock().await;
      let mut names = Vec::<String>::new();
      let mut seen = HashSet::<String>::new();
      let mut collect_msgs = |msgs: &[GroupChatMessage]| {
        for msg in msgs {
          for m in &msg.media {
            if m.sync_blob_sha256.is_some() {
              continue;
            }
            if let Some(ref lp) = m.local_path {
              if let Ok(safe) = Self::validate_media_cache_filename(lp) {
                let s = safe.to_string();
                if seen.insert(s.clone()) {
                  names.push(s);
                }
              }
            }
          }
        }
      };
      for grp in &locked.store.group_chats {
        collect_msgs(&grp.messages);
      }
      for dc in &locked.store.cue_direct_chats {
        collect_msgs(&dc.messages);
        for topic in &dc.archived_topics {
          collect_msgs(&topic.messages);
        }
      }
      (locked.app_data_dir.clone(), names)
    };
    if pending_files.is_empty() {
      return;
    }
    let mut uploaded = HashMap::<String, String>::new();
    let cache_dir = app_data_dir.join("media_cache");
    for fname in pending_files {
      let path = cache_dir.join(&fname);
      let Ok(meta) = std::fs::metadata(&path) else {
        continue;
      };
      if meta.len() == 0 || meta.len() > crate::sync_bundle::MAX_SYNC_BLOB_RAW_BYTES as u64 {
        continue;
      }
      let Ok(bytes) = tokio::fs::read(&path).await else {
        continue;
      };
      if let Ok(sha) = crate::self_hosted_sync::upload_encrypted_blob(
        app,
        url,
        token,
        passphrase,
        &bytes,
      )
      .await
      {
        uploaded.insert(fname, sha);
      }
    }
    if uploaded.is_empty() {
      return;
    }
    let mut locked = self.inner.lock().await;
    let mut changed = false;
    let apply_msgs = |msgs: &mut [GroupChatMessage], changed_flag: &mut bool| {
      for msg in msgs {
        for m in &mut msg.media {
          if m.sync_blob_sha256.is_none() {
            if let Some(ref lp) = m.local_path {
              if let Some(sha) = uploaded.get(lp.trim()) {
                m.sync_blob_sha256 = Some(sha.clone());
                *changed_flag = true;
              }
            }
          }
        }
      }
    };
    for grp in &mut locked.store.group_chats {
      apply_msgs(&mut grp.messages, &mut changed);
    }
    for dc in &mut locked.store.cue_direct_chats {
      apply_msgs(&mut dc.messages, &mut changed);
      for topic in &mut dc.archived_topics {
        apply_msgs(&mut topic.messages, &mut changed);
      }
    }
    if changed {
      self.schedule_debounced_store_save();
    }
  }

  pub(super) fn spawn_self_hosted_event_push(
    app: &AppHandle,
    cfg: &crate::storage::WebDavConfig,
    rt: &Arc<crate::self_hosted_sync::SelfHostedRealtimeRuntime>,
    kind: &'static str,
    entity_id: String,
    payload: crate::self_hosted_sync::SyncEventPayload,
  ) {
    Self::spawn_self_hosted_event_push_with_media(app, cfg, rt, None, kind, entity_id, payload);
  }

  pub(super) fn spawn_self_hosted_event_push_with_media(
    app: &AppHandle,
    cfg: &crate::storage::WebDavConfig,
    rt: &Arc<crate::self_hosted_sync::SelfHostedRealtimeRuntime>,
    app_data_dir: Option<PathBuf>,
    kind: &'static str,
    entity_id: String,
    mut payload: crate::self_hosted_sync::SyncEventPayload,
  ) {
    if cfg.provider != CloudSyncProvider::SelfHosted
      || !cfg.auto_sync_enabled
      || !cfg.sync_realtime_enabled
      || cfg.url.trim().is_empty()
      || cfg.auth_token.trim().is_empty()
      || cfg.sync_passphrase.trim().chars().count() < 4
    {
      return;
    }
    let app_clone = app.clone();
    let rt_clone = Arc::clone(rt);
    if let Some(ref data_dir) = app_data_dir {
      rt_clone.set_outbox_dir(data_dir);
    }
    let url = cfg.url.clone();
    let token = cfg.auth_token.clone();
    let passphrase = cfg.sync_passphrase.clone();
    let event_id = Uuid::new_v4().hyphenated().to_string();
    tauri::async_runtime::spawn(async move {
      if let Some(ref data_dir) = app_data_dir {
        match &mut payload {
          crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert { message, .. }
          | crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert { message, .. } => {
            for m in &mut message.media {
              if m.sync_blob_sha256.is_some() {
                continue;
              }
              let Some(ref lp) = m.local_path else {
                continue;
              };
              if let Ok(safe) = Self::validate_media_cache_filename(lp) {
                let path = data_dir.join("media_cache").join(safe);
                if let Ok(bytes) = tokio::fs::read(&path).await {
                  if !bytes.is_empty()
                    && bytes.len() <= crate::sync_bundle::MAX_SYNC_BLOB_RAW_BYTES
                  {
                    if let Ok(sha) = crate::self_hosted_sync::upload_encrypted_blob(
                      &app_clone,
                      &url,
                      &token,
                      &passphrase,
                      &bytes,
                    )
                    .await
                    {
                      m.sync_blob_sha256 = Some(sha);
                    }
                  }
                }
              }
            }
          }
          _ => {}
        }
      }
      match crate::self_hosted_sync::push_single_event(
        &app_clone,
        &url,
        &token,
        &passphrase,
        &event_id,
        kind,
        &entity_id,
        &payload,
      )
      .await
      {
        Ok(latest_seq) => {
          rt_clone.advance_seq(latest_seq);
        }
        Err(_) => {
          rt_clone.enqueue_outbox_event(crate::self_hosted_sync::PendingOutboxEvent {
            event_id,
            kind: kind.to_string(),
            entity_id,
            payload,
            created_at_ms: now_ms(),
          });
        }
      }
    });
  }

  pub(crate) async fn app_data_dir_path(&self) -> PathBuf {
    self.inner.lock().await.app_data_dir.clone()
  }

  pub(super) fn merge_note_with_conflict_copy(
    notes: &mut Vec<NoteRecord>,
    incoming: NoteRecord,
    last_sync_at_ms: u64,
  ) -> bool {
    if incoming.id.trim().is_empty()
      || (incoming.title.trim().is_empty() && incoming.content.trim().is_empty())
    {
      return false;
    }
    let Some(existing_idx) = notes.iter().position(|n| n.id == incoming.id) else {
      notes.push(incoming);
      return true;
    };
    let existing = notes[existing_idx].clone();
    let content_diverged = existing.title.trim() != incoming.title.trim()
      || existing.content.trim() != incoming.content.trim();
    let concurrent_edit = if last_sync_at_ms > 0 {
      existing.updated_at_ms > last_sync_at_ms && incoming.updated_at_ms > last_sync_at_ms
    } else {
      existing.updated_at_ms > 0
        && incoming.updated_at_ms > 0
        && existing.updated_at_ms.abs_diff(incoming.updated_at_ms) <= 10 * 60 * 1000
    };

    if content_diverged && concurrent_edit {
      let (winner, loser) = if incoming.updated_at_ms >= existing.updated_at_ms {
        (incoming, existing)
      } else {
        (existing, incoming)
      };
      notes[existing_idx] = winner;
      let base_title = loser.title.trim();
      let conflict_title = if base_title.ends_with("(冲突副本)") {
        base_title.to_string()
      } else if base_title.is_empty() {
        "未命名笔记 (冲突副本)".to_string()
      } else {
        format!("{base_title} (冲突副本)")
      };
      let duplicate_exists = notes.iter().any(|n| {
        n.title.trim() == conflict_title && n.content.trim() == loser.content.trim()
      });
      if !duplicate_exists {
        let mut copy = loser;
        copy.id = Uuid::new_v4().hyphenated().to_string();
        copy.title = conflict_title;
        copy.pinned = false;
        notes.push(copy);
      }
      return true;
    }

    if incoming.updated_at_ms > existing.updated_at_ms
      || (incoming.updated_at_ms == existing.updated_at_ms
        && (existing.pinned != incoming.pinned || existing.tags != incoming.tags))
    {
      notes[existing_idx] = incoming;
      return true;
    }
    false
  }

  pub(crate) async fn enqueue_group_upsert_by_id(&self, app: &AppHandle, group_id: &str) {
    let locked = self.inner.lock().await;
    if let Some(g) = locked.store.group_chats.iter().find(|g| g.id == group_id) {
      Self::spawn_self_hosted_event_push(
        app,
        &locked.store.settings.webdav,
        &self.self_hosted_rt,
        "group_upsert",
        group_id.to_string(),
        Self::group_metadata_event_payload(g),
      );
    }
  }

  pub(crate) async fn current_self_hosted_cursor(&self) -> u64 {
    let locked = self.inner.lock().await;
    locked.store.settings.webdav.sync_events_cursor
  }

  pub(crate) async fn apply_self_hosted_sync_events(
    &self,
    app: &AppHandle,
    envelopes: Vec<crate::self_hosted_sync::SelfHostedEventEnvelope>,
  ) -> Result<usize, String> {
    self
      .apply_self_hosted_sync_events_internal(app, envelopes, false)
      .await
      .map(|(applied, _)| applied)
  }

  pub(crate) async fn apply_self_hosted_sync_events_ws(
    self: &Arc<Self>,
    app: &AppHandle,
    envelopes: Vec<crate::self_hosted_sync::SelfHostedEventEnvelope>,
  ) -> Result<usize, String> {
    let res = self
      .apply_self_hosted_sync_events_internal(app, envelopes, true)
      .await;
    let should_backfill = match &res {
      Ok((_, gap)) => *gap,
      Err(_) => true,
    };
    if should_backfill {
      let mgr = Arc::clone(self);
      let app_h = app.clone();
      tauri::async_runtime::spawn(async move {
        let _ = mgr.self_hosted_sync_pull_events_internal(&app_h).await;
      });
    }
    res.map(|(applied, _)| applied)
  }

  async fn apply_self_hosted_sync_events_internal(
    &self,
    app: &AppHandle,
    envelopes: Vec<crate::self_hosted_sync::SelfHostedEventEnvelope>,
    require_contiguous_from_cursor: bool,
  ) -> Result<(usize, bool), String> {
    if envelopes.is_empty() {
      return Ok((0, false));
    }
    let max_batch_seq = envelopes.iter().map(|e| e.seq).max().unwrap_or(0);
    let (passphrase, local_device_id, prev_cursor, prev_failed_seq) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      if w.provider != CloudSyncProvider::SelfHosted || w.sync_passphrase.trim().chars().count() < 4
      {
        return Err("尚未配置自建同步加密口令".to_string());
      }
      (
        w.sync_passphrase.clone(),
        w.sync_device_id.clone(),
        w.sync_events_cursor,
        w.sync_failed_event_seq,
      )
    };

    let (decoded, contiguous_seq, next_failed_seq, first_decrypt_err) =
      Self::plan_self_hosted_event_batch(
        prev_cursor,
        prev_failed_seq,
        &local_device_id,
        envelopes,
        require_contiguous_from_cursor,
        |ciphertext| crate::self_hosted_sync::decrypt_event_payload(ciphertext, &passphrase),
      );

    let applied_count = decoded.len();
    let failed_changed = next_failed_seq != prev_failed_seq;
    let has_gap_or_failure = next_failed_seq.is_some()
      || (require_contiguous_from_cursor && max_batch_seq > contiguous_seq);
    if applied_count == 0 && contiguous_seq <= prev_cursor {
      if failed_changed || first_decrypt_err.is_some() {
        let (snap_opt, save_rev) = {
          let mut locked = self.inner.lock().await;
          locked.store.settings.webdav.sync_failed_event_seq = next_failed_seq;
          if let Some(ref err) = first_decrypt_err {
            locked.store.settings.webdav.last_sync_status = format!(
              "部分增量同步事件解密失败（游标停在 #{prev_cursor}{}）：{err}",
              next_failed_seq
                .map(|s| format!("，待重试 #{s}"))
                .unwrap_or_default()
            );
          }
          self.self_hosted_rt.advance_seq(contiguous_seq);
          locked.self_hosted_sync_status = self.self_hosted_rt.status();
          let rev = self.bump_store_disk_revision();
          (Some(Self::snapshot_from_locked(&locked)), rev)
        };
        let _ = self.persist_store_serialized(save_rev).await;
        if let Some(snap) = snap_opt {
          self.emit_snapshot(app, &snap);
        }
      }
      if let Some(err) = first_decrypt_err {
        return Err(err);
      }
      return Ok((0, has_gap_or_failure));
    }
    let snap_opt = {
      let mut locked = self.inner.lock().await;
      let mut changed = false;

      for event in decoded {
        match event {
          crate::self_hosted_sync::SyncEventPayload::GroupUpsert { mut group } => {
            if group.id.trim().is_empty() || group.name.trim().is_empty() {
              continue;
            }
            if let Some(existing) = locked
              .store
              .group_chats
              .iter_mut()
              .find(|g| g.id == group.id)
            {
              existing.name = group.name;
              existing.members = group.members;
              existing.member_roles = group.member_roles;
              existing.workflow_mode = group.workflow_mode;
              existing.max_relay_hops = group.max_relay_hops;
              existing.commander = group.commander;
              existing.shared_context = group.shared_context;
              existing.shared_skills = group.shared_skills;
              for msg in group.messages {
                if let Some(existing_msg) = existing.messages.iter_mut().find(|m| m.id == msg.id) {
                  let _ = Self::merge_message_media_sync_blobs(existing_msg, &msg);
                } else {
                  existing.messages.push(msg);
                }
              }
              existing.messages.sort_by_key(|m| m.created_at_ms);
              if existing.messages.len() > 120 {
                let excess = existing.messages.len() - 120;
                existing.messages.drain(..excess);
              }
              changed = true;
            } else {
              group.messages.sort_by_key(|m| m.created_at_ms);
              locked.store.group_chats.push(group);
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::GroupMessageUpsert { group_id, mut message } => {
            if matches!(
              message.status,
              GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
            ) {
              message.stage_label = None;
              if message.content.trim().is_empty() {
                message.status = GroupReplyStatus::Error;
                message
                  .error
                  .get_or_insert_with(|| "同步时上轮回复未完成".to_string());
              } else {
                message.status = GroupReplyStatus::Done;
              }
            }
            if let Some(existing_grp) = locked
              .store
              .group_chats
              .iter_mut()
              .find(|g| g.id == group_id)
            {
              if let Some(existing_msg) = existing_grp
                .messages
                .iter_mut()
                .find(|m| m.id == message.id)
              {
                let media_merged = Self::merge_message_media_sync_blobs(existing_msg, &message);
                let should_update = (message.status == GroupReplyStatus::Done
                  && existing_msg.status != GroupReplyStatus::Done)
                  || message.content.len() > existing_msg.content.len()
                  || (existing_msg.media.is_empty() && !message.media.is_empty());
                if should_update {
                  *existing_msg = message;
                  changed = true;
                } else if media_merged {
                  changed = true;
                }
              } else {
                existing_grp.messages.push(message);
                existing_grp.messages.sort_by_key(|m| m.created_at_ms);
                if existing_grp.messages.len() > 120 {
                  let excess = existing_grp.messages.len() - 120;
                  existing_grp.messages.drain(..excess);
                }
                changed = true;
              }
            }
          }
          crate::self_hosted_sync::SyncEventPayload::GroupDelete { group_id, .. } => {
            let before = locked.store.group_chats.len();
            locked.store.group_chats.retain(|g| g.id != group_id);
            if locked.store.group_chats.len() != before {
              if locked.active_group_id.as_deref() == Some(group_id.as_str()) {
                locked.active_group_id =
                  locked.store.group_chats.first().map(|g| g.id.clone());
              }
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::DirectMessageUpsert {
            provider_id,
            account_uuid,
            thread_url,
            mut message,
          } => {
            let Some(norm_uuid) = normalize_uuid(&account_uuid) else {
              continue;
            };
            if matches!(
              message.status,
              GroupReplyStatus::Queued | GroupReplyStatus::Sending | GroupReplyStatus::Streaming
            ) {
              message.stage_label = None;
              if message.content.trim().is_empty() {
                message.status = GroupReplyStatus::Error;
                message
                  .error
                  .get_or_insert_with(|| "同步时上轮回复未完成".to_string());
              } else {
                message.status = GroupReplyStatus::Done;
              }
            }
            let pos = locked
              .store
              .cue_direct_chats
              .iter()
              .position(|c| {
                c.provider_id.as_ref().unwrap_or(&ProviderId::cue()) == &provider_id
                  && c.account_uuid == norm_uuid
              })
              .unwrap_or_else(|| {
                locked.store.cue_direct_chats.push(CueDirectChatRecord {
                  provider_id: if provider_id.is_cue() {
                    None
                  } else {
                    Some(provider_id.clone())
                  },
                  account_uuid: norm_uuid.clone(),
                  thread_url: thread_url.clone(),
                  last_remote_event_id: None,
                  active_topic_id: None,
                  active_topic_title: None,
                  archived_topics: Vec::new(),
                  messages: Vec::new(),
                });
                locked.store.cue_direct_chats.len() - 1
              });
            let chat = &mut locked.store.cue_direct_chats[pos];
            if chat.thread_url.is_none() && thread_url.is_some() {
              chat.thread_url = thread_url;
              changed = true;
            }
            if let Some(existing_msg) = chat.messages.iter_mut().find(|m| m.id == message.id) {
              let media_merged = Self::merge_message_media_sync_blobs(existing_msg, &message);
              let should_update = (message.status == GroupReplyStatus::Done
                && existing_msg.status != GroupReplyStatus::Done)
                || message.content.len() > existing_msg.content.len()
                || (existing_msg.media.is_empty() && !message.media.is_empty());
              if should_update {
                *existing_msg = message;
                changed = true;
              } else if media_merged {
                changed = true;
              }
            } else {
              chat.messages.push(message);
              chat.messages.sort_by_key(|m| m.created_at_ms);
              if chat.messages.len() > 80 {
                let excess = chat.messages.len() - 80;
                chat.messages.drain(..excess);
              }
              changed = true;
            }
          }
          crate::self_hosted_sync::SyncEventPayload::NoteUpsert { note } => {
            let note_sync_baseline_ms = locked.store.settings.webdav.last_sync_at_ms;
            if Self::merge_note_with_conflict_copy(
              &mut locked.store.notes,
              note,
              note_sync_baseline_ms,
            ) {
              changed = true;
            }
            locked.store.notes.sort_by(|a, b| {
              b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            });
            if locked.store.notes.len() > 500 {
              locked.store.notes.truncate(500);
            }
          }
          crate::self_hosted_sync::SyncEventPayload::NoteDelete { note_id, .. } => {
            let before = locked.store.notes.len();
            locked.store.notes.retain(|n| n.id != note_id);
            if locked.store.notes.len() != before {
              changed = true;
            }
          }
        }
      }

      let prev_cursor_now = locked.store.settings.webdav.sync_events_cursor;
      let target_cursor = contiguous_seq.max(prev_cursor_now);
      let cursor_advanced = target_cursor > prev_cursor_now;
      let failed_changed_now = locked.store.settings.webdav.sync_failed_event_seq != next_failed_seq;
      if cursor_advanced {
        locked.store.settings.webdav.sync_events_cursor = target_cursor;
      }
      locked.store.settings.webdav.sync_failed_event_seq = next_failed_seq;
      if let Some(ref err) = first_decrypt_err {
        locked.store.settings.webdav.last_sync_status = format!(
          "部分增量同步事件解密失败（游标停在 #{target_cursor}{}）：{err}",
          next_failed_seq
            .map(|s| format!("，待重试 #{s}"))
            .unwrap_or_default()
        );
      }
      self.self_hosted_rt.advance_seq(target_cursor);
      locked.self_hosted_sync_status = self.self_hosted_rt.status();
      if changed || cursor_advanced || failed_changed_now || first_decrypt_err.is_some() {
        let rev = self.bump_store_disk_revision();
        let snap = Self::snapshot_from_locked(&locked);
        drop(locked);
        let _ = self.persist_store_serialized(rev).await;
        Some(snap)
      } else {
        None
      }
    };

    if let Some(snap) = snap_opt {
      self.emit_snapshot(app, &snap);
    }
    if let Some(err) = first_decrypt_err {
      return Err(err);
    }
    Ok((applied_count, has_gap_or_failure))
  }

  pub(crate) fn plan_self_hosted_event_batch<F>(
    prev_cursor: u64,
    failed_seq_opt: Option<u64>,
    local_device_id: &str,
    mut envelopes: Vec<crate::self_hosted_sync::SelfHostedEventEnvelope>,
    require_contiguous_from_cursor: bool,
    mut decrypt: F,
  ) -> (
    Vec<crate::self_hosted_sync::SyncEventPayload>,
    u64,
    Option<u64>,
    Option<String>,
  )
  where
    F: FnMut(&str) -> Result<crate::self_hosted_sync::SyncEventPayload, String>,
  {
    envelopes.sort_by_key(|e| e.seq);
    let mut contiguous_seq = prev_cursor;
    let mut unresolved_failed_seq = failed_seq_opt;
    let mut hit_gap_or_failure = false;
    let mut decoded = Vec::new();
    let mut first_decrypt_err: Option<String> = None;

    for env in envelopes {
      if let Some(fail_seq) = unresolved_failed_seq {
        if env.seq > fail_seq {
          hit_gap_or_failure = true;
        }
      }
      if require_contiguous_from_cursor && env.seq > contiguous_seq.saturating_add(1) {
        hit_gap_or_failure = true;
      }
      if !local_device_id.is_empty() && env.device_id == local_device_id {
        if unresolved_failed_seq == Some(env.seq) {
          unresolved_failed_seq = None;
        }
        if !hit_gap_or_failure && unresolved_failed_seq.is_none() {
          contiguous_seq = contiguous_seq.max(env.seq);
        }
        continue;
      }
      match decrypt(&env.ciphertext) {
        Ok(payload) => {
          decoded.push(payload);
          if unresolved_failed_seq == Some(env.seq) {
            unresolved_failed_seq = None;
          }
          if !hit_gap_or_failure && unresolved_failed_seq.is_none() {
            contiguous_seq = contiguous_seq.max(env.seq);
          }
        }
        Err(err) => {
          hit_gap_or_failure = true;
          unresolved_failed_seq = Some(match unresolved_failed_seq {
            Some(prev) => prev.min(env.seq),
            None => env.seq,
          });
          if first_decrypt_err.is_none() {
            first_decrypt_err = Some(err);
          }
        }
      }
    }

    (decoded, contiguous_seq, unresolved_failed_seq, first_decrypt_err)
  }

  pub(crate) fn should_initialize_remote_after_auth(
    prev_local_has_data: bool,
    pull_outcome: &CloudPullOutcome,
  ) -> bool {
    prev_local_has_data && matches!(pull_outcome, CloudPullOutcome::RemoteNotFound)
  }

  pub(crate) async fn self_hosted_sync_pull_events_internal(
    &self,
    app: &AppHandle,
  ) -> Result<usize, String> {
    let mut total_applied = 0usize;
    {
      let (data_dir, url, token, passphrase, ready) = {
        let locked = self.inner.lock().await;
        let w = &locked.store.settings.webdav;
        let ready = w.provider == CloudSyncProvider::SelfHosted
          && !w.url.trim().is_empty()
          && !w.auth_token.trim().is_empty()
          && w.sync_passphrase.trim().chars().count() >= 4;
        (
          locked.app_data_dir.clone(),
          w.url.clone(),
          w.auth_token.clone(),
          w.sync_passphrase.clone(),
          ready,
        )
      };
      self.self_hosted_rt.set_outbox_dir(&data_dir);
      if ready {
        let _ = self
          .self_hosted_rt
          .drain_outbox(app, &url, &token, &passphrase)
          .await;
      }
    }
    for _ in 0..20 {
      let (url, token, cursor) = {
        let locked = self.inner.lock().await;
        let w = &locked.store.settings.webdav;
        if w.provider != CloudSyncProvider::SelfHosted
          || w.url.trim().is_empty()
          || w.auth_token.trim().is_empty()
          || w.sync_passphrase.trim().chars().count() < 4
        {
          return Ok(total_applied);
        }
        (w.url.clone(), w.auth_token.clone(), w.sync_events_cursor)
      };

      let page =
        crate::self_hosted_sync::pull_events(app, &url, &token, cursor, 200).await?;
      if page.events.is_empty() {
        self.self_hosted_rt.advance_seq(page.latest_seq);
        break;
      }
      let applied = self.apply_self_hosted_sync_events(app, page.events).await?;
      total_applied += applied;
      let next_cursor = self.current_self_hosted_cursor().await;
      if !page.has_more || next_cursor <= cursor {
        break;
      }
    }
    Ok(total_applied)
  }

  #[allow(clippy::too_many_arguments)]
  pub async fn self_hosted_sync_auth(
    self: &Arc<Self>,
    app: &AppHandle,
    url: String,
    username: String,
    password: String,
    invite_code: Option<String>,
    sync_passphrase: String,
    is_register: bool,
    sync_realtime_enabled: bool,
  ) -> Result<ManagerSnapshot, String> {
    let _ = crate::sync_bundle::validate_sync_passphrase(&sync_passphrase)?;
    let (clean_url, auth) = crate::self_hosted_sync::auth_register_or_login(
      app,
      &url,
      &username,
      &password,
      invite_code.as_deref(),
      is_register,
    )
    .await?;

    let (next_cfg, prev_local_has_data) = {
      let mut locked = self.inner.lock().await;
      let has_data = !locked.store.accounts.is_empty()
        || !locked.store.group_chats.is_empty()
        || !locked.store.cue_direct_chats.is_empty()
        || !locked.store.notes.is_empty()
        || !locked.store.external_agents.is_empty();
      let previous = locked.store.settings.webdav.clone();
      let mut next = previous.clone();
      let identity_changed = previous.provider != CloudSyncProvider::SelfHosted
        || previous.url.trim() != clean_url
        || previous.username.trim() != auth.username;
      next.provider = CloudSyncProvider::SelfHosted;
      next.url = clean_url.clone();
      next.username = auth.username.clone();
      next.password.clear();
      next.auth_token = auth.access_token;
      next.sync_device_id = auth.device_id;
      next.sync_passphrase = sync_passphrase;
      next.auto_sync_enabled = true;
      next.sync_realtime_enabled = sync_realtime_enabled;
      if identity_changed {
        next.sync_events_cursor = 0;
        next.sync_failed_event_seq = None;
        next.last_remote_exported_at_ms = 0;
        next.last_remote_snapshot_revision = None;
      }
      next.last_sync_at_ms = now_ms();
      next.last_sync_status = if is_register {
        format!("已注册并登录自建账号 {}", auth.username)
      } else {
        format!("已登录自建账号 {}", auth.username)
      };
      locked.store.settings.webdav = next.clone();
      let save_rev = self.bump_store_disk_revision();
      drop(locked);
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked.store.settings.webdav = previous;
        return Err(err);
      }
      (next, has_data)
    };

    let pull_outcome = self.run_cloud_auto_pull(app, false).await;
    let _ = self.self_hosted_sync_pull_events_internal(app).await;
    if Self::should_initialize_remote_after_auth(prev_local_has_data, &pull_outcome) {
      self.mark_store_dirty();
      self.run_cloud_auto_push(app, true).await;
    } else if let CloudPullOutcome::Failed(reason) = pull_outcome {
      let mut locked = self.inner.lock().await;
      locked.notice = Some(format!(
        "云端可能已有快照但拉取或解密失败，已停止自动覆盖远端：{reason}"
      ));
    }
    self
      .self_hosted_rt
      .sync_with_config(Arc::clone(self), app.clone(), next_cfg);
    #[cfg(desktop)]
    {
      let mgr_plugin = Arc::clone(self);
      let app_plugin = app.clone();
      tauri::async_runtime::spawn(async move {
        mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
      });
    }
    let snap = self.get_snapshot().await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub async fn self_hosted_sync_list_devices(
    &self,
    app: &AppHandle,
  ) -> Result<Vec<crate::self_hosted_sync::SelfHostedDeviceInfo>, String> {
    let (url, token) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      if w.provider != CloudSyncProvider::SelfHosted || w.auth_token.trim().is_empty() {
        return Err("请先登录自建同步账号".to_string());
      }
      (w.url.clone(), w.auth_token.clone())
    };
    crate::self_hosted_sync::list_devices(app, &url, &token).await
  }

  pub async fn self_hosted_sync_revoke_device(
    self: &Arc<Self>,
    app: &AppHandle,
    device_id: &str,
  ) -> Result<Vec<crate::self_hosted_sync::SelfHostedDeviceInfo>, String> {
    let (url, token, local_device_id) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      if w.provider != CloudSyncProvider::SelfHosted || w.auth_token.trim().is_empty() {
        return Err("请先登录自建同步账号".to_string());
      }
      (
        w.url.clone(),
        w.auth_token.clone(),
        w.sync_device_id.clone(),
      )
    };
    crate::self_hosted_sync::revoke_device(app, &url, &token, device_id).await?;
    if !local_device_id.is_empty() && device_id.trim() == local_device_id {
      let _ = self.self_hosted_sync_logout(app).await;
      return Ok(Vec::new());
    }
    crate::self_hosted_sync::list_devices(app, &url, &token).await
  }

  pub async fn self_hosted_sync_logout(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> Result<ManagerSnapshot, String> {
    let (url, token) = {
      let locked = self.inner.lock().await;
      let w = &locked.store.settings.webdav;
      (w.url.clone(), w.auth_token.clone())
    };
    if !url.trim().is_empty() && !token.trim().is_empty() {
      let _ = crate::self_hosted_sync::logout(app, &url, &token).await;
    }
    self.self_hosted_rt.stop();
    let snap = {
      let (save_rev, prev_webdav) = {
        let mut locked = self.inner.lock().await;
        let prev = locked.store.settings.webdav.clone();
        locked.store.settings.webdav.auth_token.clear();
        locked.store.settings.webdav.sync_device_id.clear();
        locked.store.settings.webdav.last_sync_status = "已退出自建同步账号".to_string();
        (self.bump_store_disk_revision(), prev)
      };
      if let Err(err) = self.persist_store_serialized(save_rev).await {
        let mut locked = self.inner.lock().await;
        locked.store.settings.webdav = prev_webdav;
        return Err(err);
      }
      let mut locked = self.inner.lock().await;
      locked.self_hosted_sync_status = self.self_hosted_rt.status();
      Self::snapshot_from_locked(&locked)
    };
    #[cfg(desktop)]
    {
      let mgr_plugin = Arc::clone(self);
      let app_plugin = app.clone();
      tauri::async_runtime::spawn(async move {
        mgr_plugin.sync_muse_browser_plugin_runtime(&app_plugin).await;
      });
    }
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

  pub(super) fn manual_pull_status(outcome: CloudPullOutcome, applied: usize) -> Result<String, String> {
    if let CloudPullOutcome::Failed(reason) = outcome {
      return Err(format!("云端快照拉取失败，已同步 {applied} 条增量变更：{reason}"));
    }
    Ok(if applied > 0 {
      format!("已同步 {applied} 条最新消息与变更")
    } else {
      "实时消息已是最新".to_string()
    })
  }

  pub async fn self_hosted_sync_pull_events_now(
    self: &Arc<Self>,
    app: &AppHandle,
  ) -> Result<ManagerSnapshot, String> {
    let outcome = self.run_cloud_auto_pull(app, false).await;
    let applied = self.self_hosted_sync_pull_events_internal(app).await?;
    // Incremental updates can succeed independently. Keep the snapshot failure
    // recorded by the pull, even if there are no new events.
    let status = Self::manual_pull_status(outcome, applied)?;
    let (save_rev, snap) = {
      let mut locked = self.inner.lock().await;
      locked.store.settings.webdav.last_sync_at_ms = now_ms();
      locked.store.settings.webdav.last_sync_status = status;
      locked.self_hosted_sync_status = self.self_hosted_rt.status();
      (self.bump_store_disk_revision(), Self::snapshot_from_locked(&locked))
    };
    let _ = self.persist_store_serialized(save_rev).await;
    self.emit_snapshot(app, &snap);
    Ok(snap)
  }

}

#[cfg(test)]
mod note_conflict_merge_tests {
  use super::*;

  fn make_note(id: &str, title: &str, content: &str, updated_at_ms: u64) -> NoteRecord {
    NoteRecord {
      id: id.to_string(),
      title: title.to_string(),
      content: content.to_string(),
      tags: Vec::new(),
      pinned: true,
      source_label: None,
      created_at_ms: 500,
      updated_at_ms,
    }
  }

  #[test]
  fn clean_fast_forward_does_not_create_conflict_copy() {
    let mut notes = vec![make_note("n1", "Plan", "v1", 1000)];
    let changed = SessionManager::merge_note_with_conflict_copy(
      &mut notes,
      make_note("n1", "Plan", "v2", 2000),
      1500,
    );
    assert!(changed);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].content, "v2");
  }

  #[test]
  fn concurrent_edits_preserve_newer_and_deduplicate_conflict_copy() {
    let mut notes = vec![make_note("n1", "Plan", "local edit", 2000)];
    let incoming = make_note("n1", "Plan", "remote edit", 2500);
    assert!(SessionManager::merge_note_with_conflict_copy(
      &mut notes,
      incoming.clone(),
      1500
    ));
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].id, "n1");
    assert_eq!(notes[0].content, "remote edit");
    assert_ne!(notes[1].id, "n1");
    assert_eq!(notes[1].title, "Plan (冲突副本)");
    assert_eq!(notes[1].content, "local edit");
    assert!(!notes[1].pinned);

    // Re-pulling the same remote note must not duplicate the conflict copy
    let _ = SessionManager::merge_note_with_conflict_copy(&mut notes, incoming, 1500);
    assert_eq!(notes.len(), 2);
  }

  #[test]
  fn concurrent_edit_where_local_is_newer_preserves_remote_as_conflict_copy() {
    let mut notes = vec![make_note("n1", "Spec", "local newer", 3000)];
    let incoming = make_note("n1", "Spec", "remote older", 2200);
    assert!(SessionManager::merge_note_with_conflict_copy(
      &mut notes,
      incoming,
      1500
    ));
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].content, "local newer");
    assert_eq!(notes[1].title, "Spec (冲突副本)");
    assert_eq!(notes[1].content, "remote older");
  }
}
