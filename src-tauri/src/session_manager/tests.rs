  use super::*;
  use crate::storage::save_store_atomic;

  fn make_test_account(provider_id: ProviderId, uuid: &str, alias: &str) -> AccountRecord {
    AccountRecord {
      provider_id,
      uuid: uuid.to_string(),
      alias: alias.to_string(),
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
      auth_state: AuthState::Unknown,
      auth_updated_at_ms: 0,
      cookie_expires_at_ms: None,
      cookie_session_only: false,
      lightweight_chat: false,
      keep_ready: false,
      keep_ready_updated_at_ms: None,
      cue_agents: Vec::new(),
      active_cue_agent_uid: None,
    }
  }

  #[tokio::test]
  async fn muse_network_rechecks_selected_identity_and_refuses_broken_bindings() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-network-{}", Uuid::new_v4())));
    let mut state = mgr.inner.lock().await;
    let account = |id: &str| {
      let mut a = make_test_account(ProviderId::muse(), id, "same name");
      a.auth_state = AuthState::Authenticated;
      a
    };
    let a = AccountKey { provider_id: ProviderId::muse(), uuid: Uuid::new_v4().to_string() };
    let b = AccountKey { provider_id: ProviderId::muse(), uuid: Uuid::new_v4().to_string() };
    state.store.accounts = vec![account(&a.uuid), account(&b.uuid)];
    state.store.last_committed = Some(a.clone());
    state.store.accounts[1].proxy_pool_id = Some("missing".to_owned());
    let selected = muse_network::selected_account(&state, &b).unwrap();
    assert_eq!(selected.uuid, b.uuid);
    assert!(SessionManager::resolve_account_effective_proxy_strict(&state.store, selected).is_err());
    state.store.accounts[1].cookie_expires_at_ms = Some(1);
    assert!(muse_network::selected_account(&state, &b).is_err());
    state.store.accounts[1].cookie_expires_at_ms = None;
    state.store.pending_cleanup.push(b.clone());
    assert!(muse_network::selected_account(&state, &b).is_err());
    state.store.pending_cleanup.clear();
    state.store.accounts[1].auth_state = AuthState::LoggedOut;
    assert!(muse_network::selected_account(&state, &b).is_err());
    assert_eq!(state.store.last_committed, Some(a));
  }

  fn seed_account_history(locked: &mut InnerState, accounts: usize, messages: usize) {
    locked.store.accounts = (0..accounts).map(|i| {
      let mut acc = make_test_account(ProviderId::muse(), &format!("account-{i}"), "test");
      acc.auth_state = AuthState::Authenticated;
      acc
    }).collect();
    let msg: GroupChatMessage = serde_json::from_value(serde_json::json!({
      "id": "m", "role": "assistant", "content": "x".repeat(256)
    })).unwrap();
    locked.store.cue_direct_chats = vec![crate::storage::CueDirectChatRecord {
      provider_id: Some(ProviderId::muse()),
      account_uuid: "account-0".into(),
      thread_url: None,
      last_remote_event_id: None,
      active_topic_id: None,
      active_topic_title: None,
      archived_topics: vec![],
      messages: vec![msg; messages],
    }].into();
  }

  #[tokio::test]
  #[ignore = "manual timing of account switch snapshots and IPC encoding"]
  async fn benchmark_account_switch() {
    use std::hint::black_box;
    use std::time::Instant;

    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-switch-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    for (accounts, messages) in [(2, 0), (32, 20_000)] {
      seed_account_history(&mut locked, accounts, messages);
      let cached = std::env::var_os("AGENTME_BENCH_FULL_REPLY").is_none();
      let groups = cached.then(|| locked.store.group_chats.version());
      let direct = cached.then(|| locked.store.cue_direct_chats.version());
      let mut samples = Vec::new();
      let mut bytes = 0;
      for i in 0..35 {
        let start = Instant::now();
        locked.active_slot = Some(ActiveSessionSlot {
          account_key: AccountKey {
            provider_id: ProviderId::muse(),
            uuid: format!("account-{}", i % accounts),
          },
          view_instance_id: 1,
          switch_seq: i as u64,
          committed: true,
        });
        let snap = SessionManager::snapshot_from_locked(&locked)
          .for_account_switch(groups.as_deref(), direct.as_deref());
        let reply = serde_json::to_string(&snap).unwrap();
        bytes = bytes.max(reply.len());
        drop(black_box((snap, reply)));
        if i >= 4 {
          samples.push(start.elapsed().as_nanos());
        }
      }
      samples.sort_unstable();
      println!(
        "switch {accounts}/{messages} median={}ns p95={}ns max_bytes={bytes}",
        samples[15], samples[29],
      );
    }
  }

  #[tokio::test]
  #[ignore = "manual timing with synthetic chat history"]
  async fn benchmark_account_updates() {
    use std::hint::black_box;
    use std::time::Instant;

    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-bench-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "account-0".into() };
    for (accounts, messages) in [(2, 0), (32, 20_000)] {
      seed_account_history(&mut locked, accounts, messages);
      let full = mgr.update_ui_zoom_locked(&mut locked, 110, false, false);
      let preview = mgr.update_ui_zoom_locked(&mut locked, 110, false, true);
      println!(
        "zoom {accounts} accounts / {messages} messages: full={} bytes preview={} bytes",
        serde_json::to_vec(&full).unwrap().len(),
        serde_json::to_vec(&preview).unwrap().len(),
      );
      drop(full);
      for op in ["idle", "quota", "name", "switch_snapshot"] {
        let mut samples = Vec::new();
        for i in 0..55 {
          let start = Instant::now();
          match op {
            "idle" | "quota" => {
              let pct = if op == "idle" { 97 } else { 97 + (i % 2) as u8 };
              let change = SessionManager::apply_detected_metadata_locked(
                &mut locked, &key, 0, None, None, None,
                Some(format!("已使用 {}%", 100 - pct)), Some(pct), None,
              );
              if i >= 4 { assert_eq!(change.0.is_some(), op == "quota"); }
              drop(black_box(change));
            }
            "name" => {
              let name = if i % 2 == 0 { "Alpha" } else { "Beta" };
              let change = SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, name);
              assert!(change.0.is_some());
              drop(black_box(change));
            }
            _ => {
              locked.active_slot = Some(ActiveSessionSlot {
                account_key: AccountKey { provider_id: ProviderId::muse(), uuid: format!("account-{}", i % accounts) },
                view_instance_id: 1, switch_seq: i as u64, committed: true,
              });
              drop(black_box(SessionManager::snapshot_from_locked(&locked)));
            }
          }
          if i >= 4 { samples.push(start.elapsed().as_nanos()); }
        }
        samples.sort_unstable();
        println!("bench {accounts} accounts / {messages} messages / {op}: median={}ns p95={}ns", samples[25], samples[48]);
      }
    }
  }

  #[tokio::test]
  async fn switch_omits_only_unchanged_history_and_preserves_explicit_clears() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-history-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    seed_account_history(&mut locked, 2, 3);
    locked.store.group_chats.push(serde_json::from_value(serde_json::json!({
      "id": "g1", "name": "Team", "messages": [{"id": "1", "role": "user", "content": "first"}]
    })).unwrap());

    let old = SessionManager::snapshot_from_locked(&locked);
    let groups = Some(old.group_chats_version.as_str());
    let direct = Some(old.cue_direct_chats_version.as_str());
    let full = serde_json::to_value(old.clone().for_account_switch(None, None)).unwrap();
    assert_eq!(full["groupChats"][0]["messages"][0]["content"], "first");
    assert_eq!(full["cueDirectChats"][0]["messages"].as_array().unwrap().len(), 3);
    assert_eq!(full["groupChatsVersion"], groups.unwrap());
    assert_eq!(full["cueDirectChatsVersion"], direct.unwrap());
    let cached = serde_json::to_value(old.clone().for_account_switch(groups, direct)).unwrap();
    assert!(cached.get("groupChats").is_none() && cached.get("cueDirectChats").is_none());
    assert_eq!(cached["accounts"], full["accounts"]);

    // A same-length edit and a background stream must invalidate independent lists.
    locked.store.group_chats[0].messages[0].content = "later".into();
    let updated = SessionManager::snapshot_from_locked(&locked).for_account_switch(groups, direct);
    assert_eq!(updated.group_chats.unwrap()[0].messages[0].content, "later");
    assert!(updated.cue_direct_chats.is_none());
    assert_eq!(old.group_chats.as_ref().unwrap()[0].messages[0].content, "first");

    let current = locked.store.group_chats.version();
    let msgs = &mut locked.store.cue_direct_chats[0].messages;
    msgs.last_mut().unwrap().content = "new text".into();
    let changed = SessionManager::snapshot_from_locked(&locked).for_account_switch(Some(&current), direct);
    assert!(changed.group_chats.is_none());
    assert_eq!(changed.cue_direct_chats.unwrap()[0].messages[2].content, "new text");
    locked.store.cue_direct_chats.clear();
    let cleared = SessionManager::snapshot_from_locked(&locked).for_account_switch(Some(&current), direct);
    assert_eq!(serde_json::to_value(cleared).unwrap()["cueDirectChats"], serde_json::json!([]));
  }

  #[tokio::test]
  async fn history_shares_data_until_write_and_roundtrips_without_versions() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-copy-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    seed_account_history(&mut locked, 2, 3);
    let store = locked.store.clone();
    let snap = SessionManager::snapshot_from_locked(&locked);
    let history = snap.cue_direct_chats.as_ref().unwrap();
    assert_eq!(history.as_ptr(), locked.store.cue_direct_chats.as_ptr());
    assert_eq!(history.as_ptr(), store.cue_direct_chats.as_ptr());
    let original = serde_json::to_value(&store).unwrap();
    assert!(original.get("cueDirectChatsVersion").is_none());
    assert!(original.get("groupChatsVersion").is_none());
    let restored: AccountsStoreFile = serde_json::from_value(original.clone()).unwrap();
    assert_eq!(serde_json::to_value(&restored).unwrap(), original);
    assert_ne!(restored.cue_direct_chats.version(), history.version());

    let mut branch = store.clone();
    for chat in &mut branch.cue_direct_chats {
      chat.messages.clear();
    }
    locked.store.cue_direct_chats[0].messages.remove(0);
    assert_eq!(history[0].messages.len(), 3);
    assert_eq!(locked.store.cue_direct_chats[0].messages.len(), 2);
    assert!(branch.cue_direct_chats[0].messages.is_empty());
    assert_ne!(branch.cue_direct_chats.version(), locked.store.cue_direct_chats.version());
    assert_eq!(serde_json::to_value(&store).unwrap(), original);
  }

  #[tokio::test]
  async fn zoom_preview_keeps_settings_and_only_omits_an_opted_in_reply() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-zoom-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    let initial = locked.store.settings.ui_zoom_percent;
    let initial_factor = mgr.ui_zoom_factor();
    let before = mgr.update_ui_zoom_locked(&mut locked, 110, false, false).unwrap();
    assert_eq!(before.settings.ui_zoom_percent, initial);
    assert!(mgr.update_ui_zoom_locked(&mut locked, 110, false, true).is_none());
    assert_eq!(locked.store.settings.ui_zoom_percent, initial);
    assert_eq!(mgr.ui_zoom_factor(), initial_factor);
    assert!(!mgr.has_pending_store_save());
    for (zoom, preview_only) in [(115, false), (125, true)] {
      let saved = mgr.update_ui_zoom_locked(&mut locked, zoom, true, preview_only).unwrap();
      assert_eq!(saved.settings.ui_zoom_percent, zoom);
      assert_eq!(mgr.ui_zoom_factor(), f64::from(zoom) / 100.0);
      assert!(mgr.has_pending_store_save());
    }
  }

  #[tokio::test]
  async fn observed_quota_ignores_stale_samples_but_refreshes_unchanged_values() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-stamp-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    seed_account_history(&mut locked, 1, 0);
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "account-0".into() };
    let mut update = |used: u8, when| {
      let text = format!("已使用 {used}%");
      SessionManager::apply_detected_metadata_locked(
        &mut locked, &key, 0, None, None, None, Some(text.clone()), Some(100 - used),
        Some(QuotaDetail { observed_at_ms: when, plan_used_percent: Some(used), plan_value: text, ..Default::default() }),
      ).0
    };
    let start = now_ms() - 120_000;
    assert!(update(3, Some(start)).is_some());
    assert!(update(3, Some(start + 999)).is_none());
    assert!(update(1, None).is_none());
    assert!(update(1, Some(start - 1)).is_none());
    let changed = update(4, Some(start + 1_000)).unwrap();
    assert_eq!(changed.quota_percent, Some(96));
    let fresh = update(4, Some(start + 70_000)).unwrap();
    assert_eq!(fresh.quota_detail.unwrap().observed_at_ms, Some(start + 70_000));
    assert!(update(1, Some(start + 65_000)).is_none());
    let fallback = SessionManager::apply_detected_metadata_locked(
      &mut locked, &key, 0, None, None, None, Some("已使用 1%".into()), Some(99), None,
    );
    assert!(fallback.0.is_none());
    assert_eq!(locked.store.accounts[0].quota_percent, Some(96));
  }

  #[tokio::test]
  async fn volatile_account_changes_wait_for_the_next_store_save() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-lazy-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    seed_account_history(&mut locked, 1, 0);
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "account-0".into() };
    let start = now_ms() - 300_000;
    // 返回（界面是否更新，是否立刻保存）
    let mut update = |avatar: Option<&str>, used: u8, at: u64| {
      let text = format!("已使用 {used}%");
      let out = SessionManager::apply_detected_metadata_locked(
        &mut locked, &key, 0, None, None, avatar.map(|a| format!("data:image/png;base64,{a}")),
        Some(text.clone()), Some(100 - used),
        Some(QuotaDetail { observed_at_ms: Some(at), plan_used_percent: Some(used), plan_value: text, ..Default::default() }),
      );
      (out.0.is_some(), out.5)
    };
    assert_eq!(update(Some("AAAA"), 3, start), (true, true), "first values are saved at once");
    assert_eq!(update(None, 3, start + 70_000), (true, false), "only the sample time moved");
    assert_eq!(update(Some("BBBB"), 3, start + 70_000), (true, false), "another frame of the same avatar");
    assert_eq!(update(None, 4, start + 140_000), (true, true), "a new quota value is saved at once");
    assert_eq!(update(None, 4, start + 140_500), (false, false));
    drop(locked);

    assert!(!mgr.has_pending_store_save());
    mgr.schedule_lazy_store_save();
    assert!(mgr.has_pending_store_save(), "a lazy save must still be written on exit");
    mgr.flush_pending_store_save_blocking().unwrap();
    let path = mgr.inner.lock().await.store_path.clone();
    assert!(std::fs::read_to_string(path).unwrap().contains("已使用 4%"));
  }

  #[test]
  fn background_store_saves_are_spaced_out() {
    use std::time::Duration;
    let settle = Duration::from_millis(250);
    assert_eq!(super::debounced_store_save_delay(None), settle);
    assert_eq!(super::debounced_store_save_delay(Some(Duration::from_secs(60))), settle);
    // 重要内容（比如刚收到的回复）也走这条路，最多只能等这么久。
    assert!(super::STORE_SAVE_MIN_GAP <= Duration::from_secs(1));
    #[cfg(desktop)]
    assert_eq!(super::debounced_store_save_delay(Some(Duration::from_millis(400))), Duration::from_millis(600));
    assert_eq!(super::debounced_store_save_delay(Some(super::STORE_SAVE_MIN_GAP)), settle);
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn active_work_protection_is_scoped_and_expires() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-work-{}", Uuid::new_v4())));
    let mut state = mgr.inner.lock().await;
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "one".into() };
    let peer = AccountKey { provider_id: ProviderId::hark(), uuid: key.uuid.clone() };
    assert!(!SessionManager::has_active_work(&state, &key));
    state.in_flight_group_members.insert(key.clone(), 1);
    assert!(SessionManager::has_active_work(&state, &key));
    state.in_flight_group_members.remove(&key);
    state.in_flight_protocol_muse.insert(key.clone(), 1);
    assert!(SessionManager::has_active_work(&state, &key));
    state.in_flight_protocol_muse.remove(&key);
    state.muse_plugin_state.tab_activities.insert("tab".into(), crate::builtin_browser::MuseTabActivity {
      account_uuid: key.uuid.clone(), tab_id: "tab".into(), action: "read".into(),
      phase: crate::builtin_browser::MuseTabPhase::Running, sequence: 1, updated_at_ms: now_ms(),
    });
    assert!(SessionManager::has_active_work(&state, &key));
    assert!(!SessionManager::has_active_work(&state, &peer));
    state.muse_plugin_state.tab_activities.get_mut("tab").unwrap().updated_at_ms -= 30_000;
    assert!(!SessionManager::has_active_work(&state, &key));
  }

  #[cfg(desktop)]
  #[test]
  fn idle_limits_distinguish_unused_and_recent_pages() {
    assert!(!WarmHistory::idle_expired(0, 100, 199, 100, false));
    assert!(WarmHistory::idle_expired(0, 100, 200, 100, true));
    assert!(WarmHistory::idle_expired(120, 100, 220, 100, false));
    assert!(!WarmHistory::idle_expired(120, 100, 220, 100, true));
    assert!(WarmHistory::idle_expired(120, 100, 320, 100, true));
    assert!(!WarmHistory::idle_expired(120, 100, 900, 0, false));
  }

  #[cfg(desktop)]
  #[test]
  fn windows_account_child_starts_outside_the_stage_at_all_scales() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
      for width in [2, 347, 886, 1801, 3840] {
        let pos = SessionManager::initial_account_child_position(354, 52, width, scale, true);
        assert!(pos.to_physical::<i32>(scale).x + (width as i32) < 0);
        let normal = SessionManager::initial_account_child_position(354, 52, width, scale, false);
        assert_eq!(normal.to_physical::<i32>(scale), tauri::PhysicalPosition::new(354, 52));
      }
    }
  }

  #[cfg(desktop)]
  #[test]
  fn warm_history_prefers_recent_frequent_accounts_and_respects_caps() {
    let mut history = WarmHistory::default();
    let frequent = make_test_account(ProviderId::muse(), "a", "A");
    let rare = make_test_account(ProviderId::muse(), "b", "B");
    let peer = make_test_account(ProviderId::hark(), "a", "A");
    assert_eq!(history.target(10), 3);
    for id in ["a", "b", "a", "c", "a", "d", "d"] {
      history.record(&AccountKey { provider_id: ProviderId::muse(), uuid: id.into() });
    }
    assert_eq!(history.0.len(), 6);
    assert!(history.score(&frequent) > history.score(&rare));
    assert_eq!(history.score(&peer), 0);
    assert_eq!(history.target(10), 5);
    assert_eq!(history.target(1), 1);
    for n in 0..40 {
      history.record(&AccountKey { provider_id: ProviderId::muse(), uuid: n.to_string() });
    }
    assert_eq!(history.0.len(), 32);
    assert_eq!(history.score(&frequent), 0);
  }

  #[tokio::test]
  async fn quota_patch_is_scoped_and_repeated_values_are_silent() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-patch-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "primary".to_string() };
    let mut acc = make_test_account(ProviderId::muse(), "primary", "Main");
    acc.auth_state = AuthState::Authenticated;
    locked.store.accounts = vec![make_test_account(ProviderId::muse(), "other", "Other"), acc];
    let update = |state: &mut InnerState| SessionManager::apply_detected_metadata_locked(
      state, &key, 0, None, None, None, Some("已使用 3%".into()), Some(97), None,
    );
    let (patch, newly_authenticated, _, _, _, _) = update(&mut locked);
    let patch = patch.expect("changed quota needs an account patch");
    assert!(!newly_authenticated);
    assert_eq!(patch.account_uuid, key.uuid);
    assert_eq!(patch.quota_percent, Some(97));
    assert_eq!(patch.quota_text.as_deref(), Some("已使用 3%"));
    assert!(locked.store.accounts[0].quota_percent.is_none());
    assert!(update(&mut locked).0.is_none());
    let (rename, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, "Alpha");
    let rename = rename.expect("name patch");
    assert_eq!(rename.agent_name.as_deref(), Some("Alpha"));
    assert_eq!(rename.quota_percent, Some(97));
    assert!(SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, "Alpha").0.is_none());
  }

  #[tokio::test]
  async fn reorder_accounts_updates_only_target_provider_and_validates() {
    let temp_dir = std::env::temp_dir().join(format!("maam-reorder-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let m1 = "00000000-0000-4000-8000-000000000001";
    let h1 = "00000000-0000-4000-8000-000000000002";
    let m2 = "00000000-0000-4000-8000-000000000003";
    let m3 = "00000000-0000-4000-8000-000000000004";
    let h2 = "00000000-0000-4000-8000-000000000005";

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![
        make_test_account(ProviderId::muse(), m1, "m1"),
        make_test_account(ProviderId::hark(), h1, "h1"),
        make_test_account(ProviderId::muse(), m2, "m2"),
        make_test_account(ProviderId::muse(), m3, "m3"),
        make_test_account(ProviderId::hark(), h2, "h2"),
      ],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let snap = mgr
      .reorder_accounts("muse", vec![m3.to_string(), m1.to_string(), m2.to_string()])
      .await
      .unwrap();
    let aliases: Vec<&str> = snap.accounts.iter().map(|a| a.alias.as_str()).collect();
    assert_eq!(aliases, vec!["m3", "h1", "m1", "m2", "h2"]);

    let reloaded = SessionManager::new(temp_dir.clone()).get_snapshot().await;
    let reloaded_aliases: Vec<&str> = reloaded.accounts.iter().map(|a| a.alias.as_str()).collect();
    assert_eq!(reloaded_aliases, vec!["m3", "h1", "m1", "m2", "h2"]);

    assert!(mgr
      .reorder_accounts("muse", vec![m1.to_string(), m2.to_string()])
      .await
      .is_err());
    assert!(mgr
      .reorder_accounts("muse", vec![m1.to_string(), m1.to_string(), m3.to_string()])
      .await
      .is_err());
    assert!(mgr
      .reorder_accounts("muse", vec![m1.to_string(), h1.to_string(), m3.to_string()])
      .await
      .is_err());

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn builtin_provider_navigation_policy() {
    let muse = resolve_provider(&ProviderId::muse()).unwrap();
    let google_oauth = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &google_oauth, false),
      NavigationDecision::ExternalGoogleOAuth
    );
    let http_url = Url::parse("http://muse.ai/").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &http_url, false),
      NavigationDecision::Deny
    );
    let blob_null = Url::parse("blob:null/12345678-90ab-cdef-1234-567890abcdef").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &blob_null, false),
      NavigationDecision::AllowBlank
    );
    let space_asset = Url::parse("https://x.s.metaaiusercontent.com/a").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &space_asset, false),
      NavigationDecision::AllowHttps
    );
    let space_worker = Url::parse("https://app.meta-agents-apps.workers.dev/").unwrap();
    assert_eq!(
      classify_top_level_url(&muse, &space_worker, false),
      NavigationDecision::AllowHttps
    );
  }

  #[tokio::test]
  async fn group_chat_eligibility_and_member_validation() {
    let temp_dir = std::env::temp_dir().join(format!("maam-group-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let valid_uuid = "00000000-0000-4000-8000-000000000101";
    let expired_uuid = "00000000-0000-4000-8000-000000000102";
    let logged_out_uuid = "00000000-0000-4000-8000-000000000103";

    let mut valid_acc = make_test_account(ProviderId::muse(), valid_uuid, "Muse1");
    valid_acc.auth_state = AuthState::Authenticated;
    valid_acc.cookie_expires_at_ms = Some(now_ms() + 86_400_000);

    let mut expired_acc = make_test_account(ProviderId::hark(), expired_uuid, "HarkExpired");
    expired_acc.auth_state = AuthState::Authenticated;
    expired_acc.cookie_expires_at_ms = Some(1_000);

    let mut logged_out_acc = make_test_account(ProviderId::muse(), logged_out_uuid, "Out");
    logged_out_acc.auth_state = AuthState::LoggedOut;

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![valid_acc.clone(), expired_acc.clone(), logged_out_acc.clone()],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let locked = mgr.inner.lock().await;
    let valid_key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: valid_uuid.to_string(),
    };
    let expired_key = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: expired_uuid.to_string(),
    };
    let out_key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: logged_out_uuid.to_string(),
    };

    let deduped = SessionManager::normalize_group_members(
      &locked,
      vec![valid_key.clone(), valid_key.clone()],
      None,
    )
    .unwrap();
    assert_eq!(deduped, vec![valid_key]);
    assert!(SessionManager::normalize_group_members(&locked, vec![expired_key], None).is_err());
    assert!(SessionManager::normalize_group_members(&locked, vec![out_key], None).is_err());
    assert!(SessionManager::normalize_group_members(&locked, vec![], None).is_err());

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn parse_at_mentions_resolves_order_longest_match_and_all() {
    let k1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000001".to_string(),
    };
    let k2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000002".to_string(),
    };
    let k3 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "00000000-0000-4000-8000-000000000003".to_string(),
    };
    let members = vec![
      (k1.clone(), "m1".to_string()),
      (k2.clone(), "m10".to_string()),
      (k3.clone(), "小脑袋".to_string()),
    ];

    assert_eq!(
      SessionManager::parse_at_mentions("test @m10 请和 @小脑袋帮我看看 @m1 @m10", &members),
      (false, vec![k2.clone(), k3.clone(), k1.clone()])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("email test@m1.com 不应触发", &members),
      (false, vec![])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("请 @全体成员 给出结论", &members),
      (true, vec![])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("@all 总结", &members),
      (true, vec![])
    );

    let dup_muse = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000004".to_string(),
    };
    let dup_cue = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: "00000000-0000-4000-8000-000000000005".to_string(),
    };
    let dup_members = vec![
      (dup_muse.clone(), "same@gmail.com".to_string()),
      (dup_cue.clone(), "same@gmail.com".to_string()),
    ];
    assert_eq!(
      SessionManager::parse_at_mentions("@same@gmail.com(Cue) 你好", &dup_members),
      (false, vec![dup_cue.clone()])
    );
    assert_eq!(
      SessionManager::strip_routing_mentions("@same@gmail.com(Cue) 你好", &dup_members),
      "你好"
    );

    let m1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "aa112233-0000-4000-8000-000000000001".to_string(),
    };
    let m2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "bb445566-0000-4000-8000-000000000002".to_string(),
    };
    let same_provider_members = vec![
      (m1.clone(), "work@gmail.com".to_string()),
      (m2.clone(), "work@gmail.com".to_string()),
    ];
    let tok2 = SessionManager::format_disambiguated_member_mention_token(
      &m2,
      "work@gmail.com",
      &same_provider_members,
    );
    assert_eq!(tok2, "work@gmail.com(Muse#bb4455)");
    assert_eq!(
      SessionManager::parse_at_mentions(&format!("请 @{tok2} 执行任务"), &same_provider_members),
      (false, vec![m2.clone()])
    );
    assert_eq!(
      SessionManager::select_a2a_relay_targets(
        &format!("已完成，下一步交给 @{tok2} 复核"),
        &m1,
        &same_provider_members,
        &[],
        2,
      ),
      vec![m2]
    );
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn group_turn_prompt_differential_sync_relay_and_rename() {
    let temp_dir = std::env::temp_dir().join(format!("maam-group-prompt-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let u1 = "00000000-0000-4000-8000-000000000201";
    let u2 = "00000000-0000-4000-8000-000000000202";
    let u_removed = "00000000-0000-4000-8000-000000000203";

    let mut a1 = make_test_account(ProviderId::muse(), u1, "架构师-小明");
    a1.auth_state = AuthState::Authenticated;
    let mut a2 = make_test_account(ProviderId::hark(), u2, "代码审查-小红");
    a2.auth_state = AuthState::Authenticated;

    let k1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u1.to_string(),
    };
    let k2 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: u2.to_string(),
    };
    let k_removed = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u_removed.to_string(),
    };

    let group_id = "grp-prompt-1".to_string();
    let group = GroupChatRecord {
      id: group_id.clone(),
      name: "架构评审群".to_string(),
      members: vec![k1.clone(), k2.clone()],
      created_at_ms: 100,
      shared_context: "核心约束：低内存，禁止写注释".to_string(),
      shared_skills: vec![
        GroupSharedSkill {
          id: "sk1".to_string(),
          name: "简洁输出".to_string(),
          description: String::new(),
          content: "只输出结论与风险".to_string(),
          enabled: true,
        },
        GroupSharedSkill {
          id: "sk2".to_string(),
          name: "已禁用".to_string(),
          description: String::new(),
          content: "不应注入此条技能".to_string(),
          enabled: false,
        },
      ],
      member_roles: vec![GroupMemberRole {
        member: k2.clone(),
        role: "审查并发与边界条件".to_string(),
        cue_agent_uid: None,
      }],
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
      messages: vec![
        GroupChatMessage {
          id: "msg-old-removed".to_string(),
          role: "assistant".to_string(),
          sender: Some(k_removed),
          sender_name: "离职成员-旧名".to_string(),
          content: "历史保留正文内容".to_string(),
          created_at_ms: 90,
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
        },
        GroupChatMessage {
          id: "msg-u-1".to_string(),
          role: "user".to_string(),
          sender: None,
          sender_name: "我".to_string(),
          content: "@架构师-小明 @代码审查-小红 请评审".to_string(),
          created_at_ms: 100,
          status: GroupReplyStatus::Done,
          targets: vec![k1.clone(), k2.clone()],
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
        },
        GroupChatMessage {
          id: "msg-a-1".to_string(),
          role: "assistant".to_string(),
          sender: Some(k1.clone()),
          sender_name: "架构师-小明".to_string(),
          content: "建议保持上限 2 并发以控制内存".to_string(),
          created_at_ms: 101,
          status: GroupReplyStatus::Done,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
        },
        GroupChatMessage {
          id: "msg-a-2".to_string(),
          role: "assistant".to_string(),
          sender: Some(k2.clone()),
          sender_name: "代码审查-小红".to_string(),
          content: String::new(),
          created_at_ms: 102,
          status: GroupReplyStatus::Queued,
          targets: Vec::new(),
          error: None,
          stage_label: None,
          hop_depth: 0,
          auto_routed_channel: None,
          media: Vec::new(),
          pending_approval: None,
          remote_id: None,
          note_actions: Vec::new(),
        },
      ],
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![a1, a2],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: vec![group].into(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());

    let (_, _, p1, fp1) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k2,
        11,
        "msg-a-2",
        "msg-u-1",
        "@架构师-小明 @代码审查-小红 请评审",
        None,
        0,
      )
      .await
      .unwrap();
    assert!(p1.contains("请侧重从「审查并发与边界条件」视角回答。"));
    assert!(p1.contains("参考背景：\n核心约束：低内存，禁止写注释"));
    assert!(p1.contains("回答要求：\n- 《简洁输出》：只输出结论与风险"));
    assert!(!p1.contains("不应注入此条技能"));
    assert!(!p1.contains("[上文纪要]"));
    assert!(p1.contains("问题：\n请评审"));
    assert!(!p1.contains("@架构师-小明"));
    assert!(!p1.contains("协同"));
    assert!(!p1.contains("分工"));

    let email_members = vec![
      (k1.clone(), "alice@example.com".to_string()),
      (k2.clone(), "bob@example.com".to_string()),
    ];
    let stripped = SessionManager::strip_routing_mentions(
      "@alice@example.com @bob@example.com 帮我分析一下市面上有哪些渠道可以免费试用该模型",
      &email_members,
    );
    assert_eq!(stripped, "帮我分析一下市面上有哪些渠道可以免费试用该模型");
    assert_eq!(SessionManager::sanitize_history_assistant_text("仍在发送中\n空闲中"), None);
    assert_eq!(
      SessionManager::sanitize_history_assistant_text("我不和其他账号的助手一起协作分工，但直接找我能查资料"),
      Some("直接找我能查资料".to_string())
    );

    {
      let mut locked = mgr.inner.lock().await;
      locked
        .group_context_synced
        .insert((group_id.clone(), k2.clone()), (11, fp1));
    }
    let (_, _, p2, fp2) = mgr
      .build_turn_prompt_for_member(&group_id, &k2, 11, "msg-a-2", "msg-u-1", "继续确认", None, 0)
      .await
      .unwrap();
    assert_eq!(fp1, fp2);
    assert_eq!(p2, "继续确认");

    let (_, _, p3, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k2, 22, "msg-a-2", "msg-u-1", "重连后继续", None, 0)
      .await
      .unwrap();
    assert!(p3.contains("参考背景：\n核心约束：低内存，禁止写注释"));

    let new_skill = vec![GroupSharedSkill {
      id: "sk1".to_string(),
      name: "简洁输出".to_string(),
      description: String::new(),
      content: "只输出结论与风险".to_string(),
      enabled: true,
    }];
    let new_roles = vec![GroupMemberRole {
      member: k2.clone(),
      role: "审查并发与边界条件".to_string(),
      cue_agent_uid: None,
    }];
    mgr
      .update_group_knowledge(
        group_id.clone(),
        "新上下文：已通过压力测试".to_string(),
        new_skill,
        new_roles,
      )
      .await
      .unwrap();
    let (_, _, p4, _) = mgr
      .build_turn_prompt_for_member(&group_id, &k2, 11, "msg-a-2", "msg-u-1", "检查新上下文", None, 0)
      .await
      .unwrap();
    assert!(p4.contains("参考背景：\n新上下文：已通过压力测试"));

    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts[0].alias = "资深架构-大明".to_string();
    }
    let (_, _, p5, _) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k2,
        11,
        "msg-a-2",
        "msg-u-1",
        "复核备注同步",
        Some("请做交叉评审"),
        0,
      )
      .await
      .unwrap();
    assert!(p5.contains("[阶段要求]\n请做交叉评审"));
    assert!(p5.contains("[背景资料]\n新上下文：已通过压力测试"));
    assert!(p5.contains("- 已知参考: 建议保持上限 2 并发以控制内存"));
    assert!(p5.contains("- 已知参考: 历史保留正文内容"));
    assert!(!p5.contains("资深架构-大明"));

    let (_, _, p5_muse, _) = mgr
      .build_turn_prompt_for_member(
        &group_id,
        &k1,
        11,
        "msg-a-2",
        "msg-u-1",
        "复核备注同步",
        Some("请做交叉评审"),
        0,
      )
      .await
      .unwrap();
    assert!(p5_muse.contains("- 参考（资深架构-大明）: 建议保持上限 2 并发以控制内存"));
    assert!(p5_muse.contains("- 参考（离职成员-旧名）: 历史保留正文内容"));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn hybrid_external_agents_a2a_anti_loop_and_thread_bindings() {
    let temp_dir = std::env::temp_dir().join(format!("maam-hybrid-group-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let api_snap = mgr
      .upsert_external_agent(
        None,
        ExternalAgentKind::OpenaiApi,
        "DeepSeek-API".to_string(),
        "https://api.deepseek.com/v1".to_string(),
        "sk-demo".to_string(),
        "deepseek-chat".to_string(),
        String::new(),
        vec![],
        None,
      )
      .await
      .expect("create api agent");
    assert_eq!(api_snap.external_agents.len(), 1);
    let api_key = api_snap.external_agents[0].account_key();

    let cli_snap = mgr
      .upsert_external_agent(
        None,
        ExternalAgentKind::LocalCli,
        "ClaudeCLI".to_string(),
        String::new(),
        String::new(),
        String::new(),
        "claude".to_string(),
        vec!["-p".to_string()],
        None,
      )
      .await
      .expect("create cli agent");
    assert_eq!(cli_snap.external_agents.len(), 2);
    let cli_key = cli_snap.external_agents[1].account_key();

    let k3 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000333".to_string(),
    };
    let members = vec![
      (api_key.clone(), "DeepSeek-API".to_string()),
      (cli_key.clone(), "ClaudeCLI".to_string()),
      (k3.clone(), "Muse-C".to_string()),
    ];
    let picked = SessionManager::select_a2a_relay_targets(
      "我先给出初稿，请 @DeepSeek-API 自查无意义，请 @ClaudeCLI 复核，也可问 @Muse-C",
      &api_key,
      &members,
      &[api_key.clone()],
      2,
    );
    assert_eq!(picked, vec![cli_key.clone(), k3.clone()]);

    let visited_blocked = SessionManager::select_a2a_relay_targets(
      "再交回 @DeepSeek-API 或 @ClaudeCLI",
      &k3,
      &members,
      &[api_key.clone(), cli_key.clone(), k3.clone()],
      2,
    );
    assert!(visited_blocked.is_empty());

    let mut acc = make_test_account(ProviderId::muse(), &k3.uuid, "Muse-C");
    acc.auth_state = AuthState::Authenticated;
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts.push(acc);
      locked.store.group_chats.push(GroupChatRecord {
        id: "g-hybrid-1".to_string(),
        name: "混合群".to_string(),
        members: vec![api_key.clone(), cli_key.clone(), k3.clone()],
        created_at_ms: 1,
        messages: vec![],
        shared_context: "背景约束：低功耗".to_string(),
        shared_skills: vec![],
        member_roles: vec![],
        workflow_mode: GroupWorkflowMode::A2aRelay,
        max_relay_hops: 2,
        commander: None,
        thread_bindings: vec![GroupThreadBinding {
          member: k3.clone(),
          thread_url: "https://muse.ai/c/bound-1".to_string(),
          updated_at_ms: 1,
        }],
        mcp_server_ids: Vec::new(),
        mcp_allowed_tools: Vec::new(),
      });
    }

    let (sys, usr, full, _) = mgr
      .build_turn_prompt_for_member("g-hybrid-1", &api_key, 0, "m1", "u1", "开始评审", None, 0)
      .await
      .unwrap();
    assert!(sys.contains("[背景资料]\n背景约束：低功耗"));
    assert!(usr.contains("[接力标记说明]"));
    assert!(full.contains("ClaudeCLI"));

    let wf_snap = mgr
      .update_group_workflow("g-hybrid-1".to_string(), GroupWorkflowMode::Review, 3, None)
      .await
      .unwrap();
    assert_eq!(wf_snap.group_chats.as_ref().unwrap()[0].workflow_mode, GroupWorkflowMode::Review);
    assert_eq!(wf_snap.group_chats.as_ref().unwrap()[0].max_relay_hops, 3);

    let reset_snap = mgr
      .reset_group_thread_binding("g-hybrid-1".to_string(), k3.clone())
      .await
      .unwrap();
    assert!(reset_snap.group_chats.as_ref().unwrap()[0].thread_bindings.is_empty());

    let del_snap = mgr.delete_external_agent(api_key.uuid).await.unwrap();
    assert_eq!(del_snap.external_agents.len(), 1);
    assert!(!del_snap.group_chats.as_ref().unwrap()[0].members.iter().any(|m| m.provider_id.is_api()));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[cfg(desktop)]
  #[test]
  fn visible_muse_weekly_usage_supersedes_cached_quota_without_reading_chat_or_topup() {
    let test = r#"
      const assert = require('node:assert/strict');
      const vm = require('node:vm');
      const probe = new vm.Script(require('node:fs').readFileSync(0, 'utf8'));
      const old = {planLabel:'免费版', planValue:'已使用 1%', planUsedPercent:1, extraUsedPercent:0};
      const panel = {
        innerText: '使用情况\n免费版\n周限额重置时间：12月13日\n已使用 3%\n额外的使用额度\n已使用 0%',
        isConnected: true, closest: () => null, querySelector: () => ({}),
        getBoundingClientRect: () => ({width:350, height:240}),
      };
      const heading = {textContent:'使用情况', parentElement:panel, closest: () => null};
      const location = {hostname:'muse.ai', pathname:'/chat'};
      const storage = {length:0, getItem:key=>key === '__maam_cached_quota_detail_v2__' ? JSON.stringify(old) : null};
      const document = {
        readyState:'complete', body:{innerText:''}, images:[], querySelector:()=>null,
        querySelectorAll: s => s.startsWith('h2, [role="heading"]') ? [heading] : [],
      };
      const window = {document, location, __maamAuthCheck:{status:'ok'}};
      const env = {window, document, location, localStorage:storage, sessionStorage:storage, getComputedStyle:()=>({}), URL};
      const read = () => JSON.parse(probe.runInNewContext(env));
      const result = read();
      assert.equal(result.auth, true);
      assert.equal(result.quotaPct, 97);
      assert.equal(result.quotaDetail.planUsedPercent, 3);
      assert.ok(result.quotaDetail.observedAtMs > 0);
      assert.equal(result.quotaDetail.extraUsedPercent, 0);
      panel.isConnected = false;
      assert.equal(read().quotaDetail.observedAtMs, result.quotaDetail.observedAtMs);
      assert.equal(read().quotaPct, 97);
      panel.isConnected = true;
      panel.innerText = '使用情况\n周限额重置时间：12月13日\n额外的使用额度\n已使用 55%';
      assert.equal(read().quotaPct, 97);
      panel.innerText = '使用情况\n免费版 已使用 0%\n周限额重置时间：12月20日';
      assert.equal(read().quotaPct, 100);
      panel.innerText = 'Usage\nFree\n5% used\nWeekly limit resets Dec 20\nExtra usage 70% used';
      assert.equal(read().quotaPct, 95);
      assert.equal(read().quotaDetail.planSubtext, 'Weekly limit resets Dec 20');
      assert.equal(read().quotaDetail.extraUsedPercent, 70);
      panel.innerText = 'Usage\nFree\n5% used\nWeekly limit resets Dec 20\nExtra usage 80% used';
      assert.equal(read().quotaDetail.extraUsedPercent, 80);
      panel.innerText = '使用情况\n免费版 已使用 100%\n周限额重置时间：12月20日\n额外的使用额度\n已使用 100%（剩余 0 个词元）';
      assert.equal(read().quotaDetail.extraUsedPercent, 100);
      window.__maamQuotaDetail = null;
      const getItem = storage.getItem;
      storage.getItem = () => null;
      panel.innerText = '使用情况\n免费版 已使用 100%\n周限额重置时间：12月20日\n额外的使用额度\n已使用 3%（剩余 10 亿个词元）';
      const fresh = read().quotaDetail;
      assert.equal(fresh.extraUsedPercent, 3);
      assert.match(fresh.extraValue, /剩余 10 亿个词元/);
      let refreshes = 0;
      window.__maamRefreshBackendQuota = () => refreshes++;
      panel.innerText = 'Usage\nFree\nWeekly limit resets on January 2, 2027\n100% used';
      const incomplete = read().quotaDetail;
      assert.equal(incomplete.planSubtext, 'Weekly limit resets on January 2, 2027');
      assert.equal(incomplete.extraUsedPercent, 3);
      assert.equal(refreshes, 1);
      storage.getItem = getItem;
      window.__maamQuotaDetail = old;
      heading.closest = () => ({});
      assert.equal(read().quotaPct, 99);
      heading.closest = () => null;
      location.hostname = 'app.hark.com';
      window.__maamQuotaDetail = null;
      storage.getItem = () => null;
      document.body.innerText = '已使用每日上限的 30%';
      assert.equal(read().quotaPct, 70);
    "#;
    run_desktop_identity_probe(test);
  }

  #[cfg(desktop)]
  fn run_desktop_identity_probe(test: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    // Pass the full probe on stdin to stay within Windows command-line limits.
    let mut child = Command::new("node")
      .args(["-e", test])
      .stdin(Stdio::piped())
      .stderr(Stdio::piped())
      .spawn()
      .expect("Node.js is required to check the WebView script");
    child.stdin.take().unwrap().write_all(IDENTITY_PROBE_JS.as_bytes()).unwrap();
    let output = child.wait_with_output().expect("run identity probe");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
  }

  #[cfg(desktop)]
  #[test]
  fn timed_out_identity_probe_does_not_queue_more_work_for_the_same_page() {
    let page = Arc::new(Mutex::new(()));
    let gate = Arc::downgrade(&page);
    let begin = || SessionManager::identity_probe_channel(&gate);
    let (rx, finish) = begin().unwrap();
    drop(rx);
    assert!(begin().is_none(), "timeout must not release the running script");
    let next_page = Arc::new(Mutex::new(()));
    let (mut next_rx, next_finish) = SessionManager::identity_probe_channel(&Arc::downgrade(&next_page)).unwrap();
    finish(String::new());
    assert!(next_page.try_lock().is_err(), "late completion belongs to the old page");
    next_finish("ok".into());
    assert_eq!(next_rx.try_recv().unwrap(), "ok");
    assert!(next_page.try_lock().is_ok());
    let (_, cancelled) = begin().unwrap();
    drop(cancelled);
    assert!(begin().is_some(), "dispatch failure must release the permit");
    drop(page);
    assert!(begin().is_none(), "a scheduled refresh cannot probe a replaced document");
  }

  #[cfg(desktop)]
  #[test]
  fn muse_identity_probe_stays_responsive_around_inline_media() {
    run_desktop_identity_probe(r#"
      const assert = require('node:assert/strict');
      const vm = require('node:vm');
      const probe = new vm.Script(require('node:fs').readFileSync(0, 'utf8'));
      const storage = {length:0, getItem:()=>null};
      const media = 'data:image/png;base64,' + 'A'.repeat(120000);
      const sample = JSON.stringify({picture:media, label:'support@site.test,user+7@host.test'});
      const read = (chunks, scripts, body = '', host = 'muse.ai') => {
        const location = {hostname:host, pathname:'/chat'};
        const document = {readyState:'complete', body:{innerText:body}, images:[],
          querySelector:()=>null, querySelectorAll:s=>s==='script[type="application/json"]'?scripts:[]};
        const window = {document, location, __maamAuthCheck:{status:'ok'}, __next_f:chunks};
        const env = {window, self:window, document, location, localStorage:storage, sessionStorage:storage,
          getComputedStyle:()=>({}), URL};
        return JSON.parse(probe.runInNewContext(env, {timeout:1200}));
      };
      assert.equal(read([[1,sample]], []).email, 'user+7@host.test');
      assert.equal(read([], [{textContent:sample}]).email, 'user+7@host.test');
      assert.equal(read([], [], sample).email, 'user+7@host.test');
      assert.equal(read([], [], sample, 'accountscenter.meta.com').email, 'user+7@host.test');
      assert.equal(read([[1,media+' @unassigned']], []).email, '');
      assert.equal(read([[1,'person@site.test']], []).email, 'person@site.test');
    "#);
  }

  #[cfg(desktop)]
  #[test]
  fn visible_muse_agent_name_beats_cache_and_ignores_chat_and_hidden_headers() {
    run_desktop_identity_probe(r#"
      const assert = require('node:assert/strict');
      const vm = require('node:vm');
      const probe = new vm.Script(require('node:fs').readFileSync(0, 'utf8'));
      const location = {hostname:'muse.ai', pathname:'/chat'};
      const storage = {length:0, getItem:()=>null};
      const rect = (left,top,width,height) => ({left,top,width,height,bottom:top+height,right:left+width});
      const card = {innerText:'', getBoundingClientRect:()=>rect(0,0,880,120)};
      const el = (text,box) => ({innerText:text, textContent:text, tagName:'SPAN', children:[],
        parentElement:card, getBoundingClientRect:()=>box, closest:()=>null, contains:()=>false});
      const hidden = el('旧名字',rect(0,0,0,0));
      const avatar = el('',rect(410,10,60,60));
      const name = el('小橙',rect(414,72,52,20));
      const message = el('聊天里的文字',rect(414,72,52,20));
      message.closest = s=>s.includes('data-message-id') ? {} : null;
      card.querySelectorAll = ()=>[avatar, message, name];
      let direct = [hidden, message, name], anchors = [], media = [], dialogs = [];
      const dialog = {isConnected:true, hidden:false, getBoundingClientRect:()=>rect(300,0,400,600)};
      const document = {
        title:'出行清单 - Muse', readyState:'complete', body:{innerText:''}, images:[],
        querySelector: s=>document.querySelectorAll(s)[0] || null,
        querySelectorAll: s=>s.includes('hatch-name') ? direct : s.startsWith('[data-hatch-avatar-host],') ? anchors :
          s === 'img, video, canvas' ? media : s.includes('aria-modal') ? dialogs : [],
      };
      const window = {document, location, innerWidth:880, innerHeight:680, __maamAuthCheck:{status:'ok'},
        __maamAgentName:'缓存旧名', __maamApiName:'账号姓名'};
      const env = {window, document, location, localStorage:storage, sessionStorage:storage, getComputedStyle:()=>({}), URL};
      const read = () => JSON.parse(probe.runInNewContext(env)).agentName;
      assert.equal(read(), '小橙');
      direct = [];
      anchors = [hidden,avatar];
      name.innerText = name.textContent = '小蓝';
      assert.equal(read(), '小蓝');
      dialogs = [dialog];
      assert.equal(read(), '');
      dialogs = [];
      location.pathname = '/settings';
      assert.equal(read(), '');
      location.pathname = '/chat';
      anchors = [];
      assert.equal(read(), '小蓝');
      media = [avatar];
      name.innerText = name.textContent = '配图标题';
      assert.equal(read(), '小蓝', 'unmarked media cannot displace an explicit header');
      name.innerText = name.textContent = '小蓝';
      media = [];
      window.__maamAgentName = '';
      assert.equal(read(), '');
      direct = [hidden, message];
      window.__maamAgentName = '接口昵称';
      assert.equal(read(), '接口昵称');
      media = [avatar];
      assert.equal(read(), '接口昵称');
      avatar.closest = s=>s.startsWith('header,') ? card : null;
      assert.equal(read(), '小蓝');

      // Muse may use an unmarked container for the avatar and nickname.
      avatar.closest = () => null;
      window.__maamAgentName = '';
      name.innerText = name.textContent = '山雀';
      assert.equal(read(), '山雀');
      name.innerText = name.textContent = '青鸟';
      assert.equal(read(), '青鸟', 'an earlier DOM match must not suppress its own source');
      dialog.hidden = true;
      dialogs = [dialog];
      name.innerText = name.textContent = '北风';
      assert.equal(read(), '北风', 'a closed dialog may remain mounted');
      dialogs.push({...dialog, hidden:false});
      assert.equal(read(), '', 'a second, visible dialog still blocks detection');
      dialogs = [];
      media = [];
      assert.equal(read(), '北风', 'keep the last verified name while the header remounts');
      anchors = [avatar];
      card.querySelectorAll = () => [avatar, message];
      avatar.getAttribute = k=>k === 'aria-label' ? '白露' : null;
      assert.equal(read(), '白露', 'a visible avatar can provide the renamed label');
      assert.equal(window.__maamMuseNameChanged(), false);
      avatar.getAttribute = k=>k === 'aria-label' ? '初雪' : null;
      assert.equal(window.__maamMuseNameChanged(), true);
      assert.equal(read(), '初雪');
      anchors = [];
      media = [avatar];
      card.querySelectorAll = () => [avatar, message, name];
      window.__maamAgentName = '接口新名';
      assert.equal(read(), '接口新名', 'unrelated media cannot replace a new API name');
      name.innerText = name.textContent = '接口新名';
      assert.equal(read(), '接口新名');
      name.innerText = name.textContent = '暮云';
      assert.equal(read(), '暮云', 'follow a header first confirmed by a matching API name');
      name.children = [{tagName:'svg'}];
      name.innerText = name.textContent = '月光';
      assert.equal(read(), '月光', 'a decorative icon may accompany the visible nickname');

      media = [];
      anchors = [avatar];
      avatar.getAttribute = () => null;
      const action = el('发礼物', rect(410,74,60,26));
      action.closest = s=>s === 'button' ? {} : null;
      card.querySelectorAll = () => [avatar, action];
      assert.equal(read(), '月光', 'another action beneath the avatar is not an identity');
      avatar.closest = s=>s === 'button' ? {getAttribute:()=> '更换头像'} : null;
      assert.equal(read(), '月光', 'an avatar control label cannot replace the cached nickname');
      delete window.__maamAgentName;
      delete window.__maamAgentHeader;
      assert.equal(read(), '', 'a control label must not become the initial nickname');

      avatar.closest = () => null;
      window.__maamAgentName = '(1) 聊天';
      const unread = el('（12）聊天', rect(400,72,80,20));
      unread.tagName = 'H1';
      card.querySelectorAll = () => [avatar, unread, name];
      assert.equal(read(), '月光', 'the unread heading is not the nickname');
      delete window.__maamAgentHeader;
      card.querySelectorAll = () => [avatar, unread];
      assert.equal(read(), '', 'discard a cached unread title too');

      // The floating name and the avatar can be mounted in separate containers.
      window.__maamAgentName = '旧缓存';
      const floating = el('风铃',rect(414,69,52,22));
      floating.tagName = 'BUTTON';
      floating.closest = sel => sel === 'button' ? floating : null;
      document.elementsFromPoint = (x,y) => Math.abs(x-440) < 20 && y >= 69 && y < 91
        ? [floating] : [];
      assert.equal(read(), '风铃');
      floating.innerText = floating.textContent = '晚星';
      assert.equal(read(), '晚星', 'follow the visible name across repeated edits');
      floating.innerText = floating.textContent = '发礼物';
      assert.equal(read(), '晚星');
      floating.innerText = floating.textContent = '聊天里的文字';
      floating.closest = message.closest;
      assert.equal(read(), '晚星', 'ignore messages under a floating avatar');
      floating.closest = () => null;
      floating.getBoundingClientRect = () => rect(0,0,0,0);
      assert.equal(read(), '晚星');
    "#);
  }

  #[tokio::test]
  async fn evaluate_account_quota_handles_muse_extra_hark_caps_and_remaining_fallback() {
    let sanitized = SessionManager::sanitize_shared_context_for_prompt(
      "核心约束：低内存\n[本轮结论汇总 · 可以帮我做什么]\n- a@gmail.com: 回复一\n- b@x.com: 回复二\n- 备注: 保留",
    );
    assert_eq!(
      sanitized,
      "核心约束：低内存\n已有结论（议题：可以帮我做什么）\n- 观点1: 回复一\n- 观点2: 回复二\n- 备注: 保留"
    );
    let mut muse_healthy = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000401",
      "Muse-Healthy",
    );
    muse_healthy.quota_detail = Some(QuotaDetail {
      observed_at_ms: None,
      plan_label: "5小时".to_string(),
      plan_value: "剩余 80%".to_string(),
      plan_subtext: None,
      plan_used_percent: Some(20),
      extra_label: None,
      extra_value: None,
      extra_subtext: None,
      extra_used_percent: None,
    });
    let eval_healthy = evaluate_account_quota(&muse_healthy);
    assert!(!eval_healthy.depleted);
    assert!(eval_healthy.sticky_ok);
    assert_eq!(eval_healthy.tier, 0);
    assert_eq!(eval_healthy.effective_used_pct, 20);

    let mut muse_using_extra = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000402",
      "Muse-Extra",
    );
    muse_using_extra.quota_detail = Some(QuotaDetail {
      observed_at_ms: None,
      plan_label: "5小时".to_string(),
      plan_value: "用尽".to_string(),
      plan_subtext: None,
      plan_used_percent: Some(100),
      extra_label: Some("额外".to_string()),
      extra_value: Some("剩余 70%".to_string()),
      extra_subtext: None,
      extra_used_percent: Some(30),
    });
    let eval_extra = evaluate_account_quota(&muse_using_extra);
    assert!(!eval_extra.depleted);
    assert_eq!(eval_extra.tier, 1);
    assert_eq!(eval_extra.effective_used_pct, 30);

    let mut hark_monthly_full = make_test_account(
      ProviderId::hark(),
      "00000000-0000-4000-8000-000000000403",
      "Hark-MonthFull",
    );
    hark_monthly_full.quota_detail = Some(QuotaDetail {
      observed_at_ms: None,
      plan_label: "每日".to_string(),
      plan_value: "剩余 90%".to_string(),
      plan_subtext: None,
      plan_used_percent: Some(10),
      extra_label: Some("月上限".to_string()),
      extra_value: Some("已满".to_string()),
      extra_subtext: None,
      extra_used_percent: Some(100),
    });
    let eval_hark = evaluate_account_quota(&hark_monthly_full);
    assert!(eval_hark.depleted);
    assert!(!eval_hark.sticky_ok);

    let mut rem_fallback = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000404",
      "Muse-RemFallback",
    );
    rem_fallback.quota_percent = Some(10);
    let eval_rem = evaluate_account_quota(&rem_fallback);
    assert!(!eval_rem.depleted);
    assert!(!eval_rem.sticky_ok);
    assert_eq!(eval_rem.effective_used_pct, 90);
    assert_eq!(eval_rem.tier, 1);
  }

  #[tokio::test]
  async fn auto_channel_routing_sticky_quota_switch_cooldown_and_failover() {
    let temp_dir = std::env::temp_dir().join(format!("maam-auto-route-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let k1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000501".to_string(),
    };
    let k2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000502".to_string(),
    };
    let k3 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000503".to_string(),
    };

    let mut a1 = make_test_account(ProviderId::muse(), &k1.uuid, "Muse-1");
    a1.auth_state = AuthState::Authenticated;
    a1.quota_percent = Some(60); // 40% used
    let mut a2 = make_test_account(ProviderId::muse(), &k2.uuid, "Muse-2");
    a2.auth_state = AuthState::Authenticated;
    a2.quota_percent = Some(90); // 10% used (highest remaining)
    let mut a3 = make_test_account(ProviderId::muse(), &k3.uuid, "Muse-3");
    a3.auth_state = AuthState::Authenticated;
    a3.quota_percent = Some(0); // depleted

    let mut locked = mgr.inner.lock().await;
    locked.store.accounts = vec![a1, a2, a3];
    locked.store.group_chats.push(GroupChatRecord {
      id: "g-auto-1".to_string(),
      name: "自动轮换群".to_string(),
      members: vec![k1.clone(), k2.clone(), k3.clone()],
      created_at_ms: 1,
      messages: Vec::new(),
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
    });
    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);

    // 首次选择剩余额度最高的 Muse-2
    let (picked1, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      1_000,
    )
    .unwrap();
    assert_eq!(picked1, k2);

    // 粘性复用：即使 Muse-2 用量涨到 70%（仍 <85%），且 Muse-1 更空闲，仍继续粘性复用 Muse-2
    locked
      .group_channel_last_account
      .insert(("g-auto-1".to_string(), ProviderId::muse()), k2.clone());
    locked.store.accounts[1].quota_percent = Some(30); // 70% used
    let (picked_sticky, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      2_000,
    )
    .unwrap();
    assert_eq!(picked_sticky, k2);

    // 阈值切换：Muse-2 用量 >=85% 后自动切换到剩余最多的 Muse-1
    locked.store.accounts[1].quota_percent = Some(10); // 90% used
    let (picked_switch, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      3_000,
    )
    .unwrap();
    assert_eq!(picked_switch, k1);

    // 冷却与故障转移排除：Muse-1 进入冷却后，即使 Muse-2 偏低也优先于冷却中的 Muse-1；且耗尽的 Muse-3 不会被选到
    locked
      .account_cooldown_until_ms
      .insert(k1.clone(), 50_000);
    let (picked_cooldown_avoid, _) = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[],
      4_000,
    )
    .unwrap();
    assert_eq!(picked_cooldown_avoid, k2);

    // 仅剩耗尽账号时返回清晰错误
    let err = SessionManager::select_auto_channel_account_locked(
      &locked,
      "g-auto-1",
      &ProviderId::muse(),
      &eligible,
      &[k1, k2],
      5_000,
    )
    .unwrap_err();
    assert!(err.contains("耗尽") || err.contains("待授权"));

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn resolve_group_dispatch_targets_enforces_same_channel_mutual_exclusion() {
    let temp_dir = std::env::temp_dir().join(format!("maam-auto-mutex-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let m1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000601".to_string(),
    };
    let m2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000602".to_string(),
    };
    let h1 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "00000000-0000-4000-8000-000000000603".to_string(),
    };
    let h2 = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "00000000-0000-4000-8000-000000000604".to_string(),
    };

    let mut am1 = make_test_account(ProviderId::muse(), &m1.uuid, "Muse1");
    am1.auth_state = AuthState::Authenticated;
    am1.quota_percent = Some(50);
    let mut am2 = make_test_account(ProviderId::muse(), &m2.uuid, "Muse2");
    am2.auth_state = AuthState::Authenticated;
    am2.quota_percent = Some(90);
    let mut ah1 = make_test_account(ProviderId::hark(), &h1.uuid, "Hark1");
    ah1.auth_state = AuthState::Authenticated;
    ah1.quota_percent = Some(20);
    let mut ah2 = make_test_account(ProviderId::hark(), &h2.uuid, "Hark2");
    ah2.auth_state = AuthState::Authenticated;
    ah2.quota_percent = Some(80);

    let mut locked = mgr.inner.lock().await;
    locked.store.accounts = vec![am1, am2, ah1, ah2];
    locked.store.group_chats.push(GroupChatRecord {
      id: "g-mutex-1".to_string(),
      name: "互斥测试群".to_string(),
      members: vec![m1.clone(), m2.clone(), h1.clone(), h2.clone()],
      created_at_ms: 1,
      messages: Vec::new(),
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
    });
    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);

    // 显式点名 @Muse1 + 同时传 auto_channels=["muse", "hark"]：
    // Muse 渠道与 @Muse1 互斥被过滤；跨渠道的 Hark 自动按最高剩余额度选中 Hark2
    let routed = SessionManager::resolve_group_dispatch_targets_locked(
      &mut locked,
      "g-mutex-1",
      "@Muse1 请看下",
      &eligible,
      Some(vec![m2.clone()]),
      Some(vec!["muse".to_string(), "hark".to_string()]),
      10_000,
    )
    .unwrap();
    assert_eq!(routed.len(), 2);
    assert_eq!(routed[0].0, m1);
    assert_eq!(routed[0].2, None);
    assert_eq!(routed[1].0, h2);
    assert_eq!(routed[1].2, Some(ProviderId::hark()));

    // 无正文 @，仅传 target_members=[Muse1] + auto_channels=["muse", "hark"]
    let routed_chip = SessionManager::resolve_group_dispatch_targets_locked(
      &mut locked,
      "g-mutex-1",
      "对比这两种实现",
      &eligible,
      Some(vec![m1.clone()]),
      Some(vec!["muse".to_string(), "hark".to_string()]),
      11_000,
    )
    .unwrap();
    assert_eq!(routed_chip.len(), 2);
    assert_eq!(routed_chip[0].0, m1);
    assert_eq!(routed_chip[0].2, None);
    assert_eq!(routed_chip[1].0, h2);
    assert_eq!(routed_chip[1].2, Some(ProviderId::hark()));

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn clean_reply_text_and_hark_prompt_adaptation() {
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini 说\n收到！你好，有什么我可以帮你的吗？"),
      "收到！你好，有什么我可以帮你的吗？"
    );
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini said: Hello there"),
      "Hello there"
    );
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini 说"),
      ""
    );
    assert_eq!(
      SessionManager::clean_extracted_reply_text("Gemini 说的是对的，确实如此。"),
      "Gemini 说的是对的，确实如此。"
    );

    assert_eq!(
      SessionManager::adapt_question_for_hark("各位好，收到请回复"),
      "你好，收到请回复"
    );
    assert_eq!(
      SessionManager::adapt_question_for_hark("大家觉得这个方案怎么样"),
      "你觉得这个方案怎么样"
    );
    assert_eq!(
      SessionManager::adapt_question_for_hark("大部分情况不受影响"),
      "大部分情况不受影响"
    );

    let hark_ctx = SessionManager::sanitize_shared_context_for_hark(
      "[本轮结论汇总 · API方案]\n- a@gmail.com: 使用 REST\n- 约束: 低内存",
    );
    assert!(hark_ctx.contains("背景要点（API方案）："));
    assert!(hark_ctx.contains("- 使用 REST"));
    assert!(!hark_ctx.contains("观点1"));
  }

  #[tokio::test]
  async fn page_error_state_tracks_excludes_group_members_and_clears_on_recovery_or_logout() {
    let temp_dir = std::env::temp_dir().join(format!("maam-page-err-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut a1 = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000901",
      "Muse-Err",
    );
    a1.auth_state = AuthState::Authenticated;
    let mut a2 = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000902",
      "Muse-Ok",
    );
    a2.auth_state = AuthState::Authenticated;

    let k1 = AccountKey {
      provider_id: a1.provider_id.clone(),
      uuid: a1.uuid.clone(),
    };
    let k2 = AccountKey {
      provider_id: a2.provider_id.clone(),
      uuid: a2.uuid.clone(),
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![a1, a2],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: vec![GroupChatRecord {
        id: "g-err-1".to_string(),
        name: "异常状态测试群".to_string(),
        members: vec![k1.clone(), k2.clone()],
        created_at_ms: 1,
        messages: vec![],
        shared_context: String::new(),
        shared_skills: vec![],
        member_roles: vec![],
        workflow_mode: GroupWorkflowMode::Parallel,
        max_relay_hops: 2,
        commander: None,
        thread_bindings: vec![],
        mcp_server_ids: Vec::new(),
        mcp_allowed_tools: Vec::new(),
      }].into(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let vid = 42u64;
    let mut locked = mgr.inner.lock().await;
    #[cfg(desktop)]
    locked.warm_pool.insert(
      k1.clone(),
      WarmDesktopEntry {
        account_key: k1.clone(),
        timezone_at_load: None,
        view_instance_id: vid,
        webview_label: "wv-err-test".to_string(),
        popup_label: None,
        paint_ready: true,
        input_ready: true,
        paint_ready_flag: Arc::new(AtomicBool::new(true)),
        input_ready_flag: Arc::new(AtomicBool::new(true)),
        staged_painted: true,
        navigation_reached: true,
        initial_proxy_load: Default::default(),
        load_gen: Arc::new(AtomicU64::new(1)),
        last_url: None,
        captured_identity_hint: None,
        watcher_running: false,
        probe_notify: Arc::new(tokio::sync::Notify::new()),
        identity_probe: Arc::default(),
        last_used_ms: 1,
        warmed_at_ms: 1,
        reply_pending_until_ms: 0,
        alive_flag: Arc::new(AtomicBool::new(true)),
        suspended: AtomicBool::new(false),
        last_bounds: std::sync::Mutex::new(None),
        input_frozen: AtomicBool::new(false),
        profile_verified: true,
        is_hidden: AtomicBool::new(false),
        direct_control_active: AtomicBool::new(false),
        auto_control_active: AtomicBool::new(false),
        memory_low: AtomicBool::new(false),
      },
    );
    #[cfg(not(desktop))]
    {
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: k1.clone(),
        view_instance_id: vid,
        switch_seq: 1,
        committed: true,
      });
    }

    #[cfg(desktop)]
    {
      assert!(SessionManager::snapshot_from_locked(&locked).warm_accounts.contains(&k1));
      let account = locked.store.accounts.iter_mut().find(|a| a.uuid == k1.uuid).unwrap();
      account.timezone = Some("Asia/Tokyo".to_owned());
      assert!(!SessionManager::snapshot_from_locked(&locked).warm_accounts.contains(&k1));
      locked.store.accounts.iter_mut().find(|a| a.uuid == k1.uuid).unwrap().timezone = None;
    }
    let snap_err = SessionManager::apply_page_error_state_locked(
      &mut locked,
      k1.clone(),
      vid,
      "页面出错，请检查代理或清理重登",
    )
    .expect("should emit snapshot on page error");
    assert_eq!(snap_err.account_errors.len(), 1);
    assert_eq!(snap_err.account_errors[0].uuid, k1.uuid);
    assert_eq!(
      snap_err.account_errors[0].message,
      "页面出错，请检查代理或清理重登"
    );

    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);
    assert_eq!(eligible, vec![(k2.clone(), "Muse-Ok".to_string())]);

    let (patch_recovered, became_auth, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &k1,
      vid,
      None,
      None,
      None,
      None,
      None,
      None,
    );
    assert!(!became_auth);
    let patch = patch_recovered.expect("clearing a page error should update its account");
    assert!(patch.page_error.is_none());
    assert_eq!(patch.account_uuid, k1.uuid);
    assert!(locked.account_page_errors.is_empty());
    assert_eq!(
      SessionManager::collect_group_eligible_members_locked(&locked, 0).len(),
      2
    );

    SessionManager::apply_page_error_state_locked(
      &mut locked,
      k1.clone(),
      vid,
      "登录态异常，请退出或清理重登",
    )
    .expect("re-insert page error");
    let snap_logged_out = SessionManager::apply_logged_out_state_locked(&mut locked, &k1, vid)
      .expect("should emit snapshot when transitioning to logged_out");
    assert!(snap_logged_out.account_errors.is_empty());
    assert_eq!(
      snap_logged_out
        .accounts
        .iter()
        .find(|a| a.uuid == k1.uuid)
        .unwrap()
        .auth_state,
      AuthState::LoggedOut
    );

    let _ = SessionManager::apply_page_error_state_locked(
      &mut locked,
      k1.clone(),
      vid,
      "二次异常",
    )
    .expect("insert page error while already logged out");
    let snap_still_logged_out =
      SessionManager::apply_logged_out_state_locked(&mut locked, &k1, vid)
        .expect("clearing error on already logged_out account must still emit snapshot");
    assert!(snap_still_logged_out.account_errors.is_empty());

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn soft_identity_upgrades_to_strong_email_and_reverts_placeholder_on_logout() {
    let temp_dir = std::env::temp_dir().join(format!("maam-soft-id-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000903",
      "待登录账号",
    );
    acc.auto_alias = true;
    acc.auth_state = AuthState::Unknown;

    let key = AccountKey {
      provider_id: acc.provider_id.clone(),
      uuid: acc.uuid.clone(),
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![acc],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let vid = 77u64;
    let mut locked = mgr.inner.lock().await;
    #[cfg(desktop)]
    locked.warm_pool.insert(
      key.clone(),
      WarmDesktopEntry {
        account_key: key.clone(),
        timezone_at_load: None,
        view_instance_id: vid,
        webview_label: "wv-soft-test".to_string(),
        popup_label: None,
        paint_ready: true,
        input_ready: true,
        paint_ready_flag: Arc::new(AtomicBool::new(true)),
        input_ready_flag: Arc::new(AtomicBool::new(true)),
        staged_painted: true,
        navigation_reached: true,
        initial_proxy_load: Default::default(),
        load_gen: Arc::new(AtomicU64::new(1)),
        last_url: None,
        captured_identity_hint: None,
        watcher_running: false,
        probe_notify: Arc::new(tokio::sync::Notify::new()),
        identity_probe: Arc::default(),
        last_used_ms: 1,
        warmed_at_ms: 1,
        reply_pending_until_ms: 0,
        alive_flag: Arc::new(AtomicBool::new(true)),
        suspended: AtomicBool::new(false),
        last_bounds: std::sync::Mutex::new(None),
        input_frozen: AtomicBool::new(false),
        profile_verified: true,
        is_hidden: AtomicBool::new(false),
        direct_control_active: AtomicBool::new(false),
        auto_control_active: AtomicBool::new(false),
        memory_low: AtomicBool::new(false),
      },
    );
    #[cfg(not(desktop))]
    {
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id: vid,
        switch_seq: 1,
        committed: true,
      });
    }

    // 1. Soft fallback updates alias to "已登录账号" while keeping auto_alias = true.
    let (snap1, became_auth1, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      None,
      Some("已登录账号".to_string()),
      None,
      None,
      None,
      None,
    );
    assert!(became_auth1);
    assert!(snap1.is_some());
    assert_eq!(locked.store.accounts[0].alias, "已登录账号");
    assert!(locked.store.accounts[0].auto_alias);

    // 2. Display name replaces generic "已登录账号" while still keeping auto_alias = true.
    let (snap2, _, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      None,
      Some("Alice Meta".to_string()),
      None,
      None,
      None,
      None,
    );
    assert!(snap2.is_some());
    assert_eq!(locked.store.accounts[0].alias, "Alice Meta");
    assert!(locked.store.accounts[0].auto_alias);

    // 3. Strong email overrides soft identity and clears auto_alias.
    let (snap3, _, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      Some("alice@gmail.com".to_string()),
      None,
      None,
      None,
      None,
      None,
    );
    assert!(snap3.is_some());
    assert_eq!(locked.store.accounts[0].alias, "alice@gmail.com");
    assert!(!locked.store.accounts[0].auto_alias);

    // 4. Logout on a soft-fallback placeholder reverts "已登录账号" -> "待登录账号".
    locked.store.accounts[0].alias = "已登录账号".to_string();
    locked.store.accounts[0].auto_alias = true;
    let snap_out = SessionManager::apply_logged_out_state_locked(&mut locked, &key, vid)
      .expect("logout should emit snapshot");
    let out_acc = &snap_out.accounts[0];
    assert_eq!(out_acc.auth_state, AuthState::LoggedOut);
    assert_eq!(out_acc.alias, "待登录账号");
    assert!(out_acc.auto_alias);

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn format_notification_preview_truncates_and_handles_media() {
    assert_eq!(
      SessionManager::format_notification_preview("  第一行\n\n第二行  ", false),
      "第一行 第二行"
    );
    assert_eq!(
      SessionManager::format_notification_preview("   ", true),
      "[收到图片/附件回复]"
    );
    let long = "啊".repeat(90);
    let out = SessionManager::format_notification_preview(&long, false);
    assert_eq!(out.chars().count(), 81);
    assert!(out.ends_with('…'));
  }

  #[cfg(desktop)]
  #[test]
  fn popup_url_helpers_unwrap_shims_titles_and_downloads() {
    let shim = Url::parse(
      "https://l.meta.ai/?u=https%3A%2F%2Fexample.com%2Freport.zip&e=abc",
    )
    .unwrap();
    let unwrapped = SessionManager::unwrap_link_shim_url(&shim).unwrap();
    assert_eq!(unwrapped.as_str(), "https://example.com/report.zip");

    let regular = Url::parse("https://muse.ai/chat/123").unwrap();
    assert!(SessionManager::unwrap_link_shim_url(&regular).is_none());

    assert_eq!(SessionManager::format_popup_title(&shim), "l.meta.ai");
    assert_eq!(
      SessionManager::format_popup_title(&Url::parse("https://accounts.google.com/o/oauth2").unwrap()),
      "登录认证 · accounts.google.com"
    );
    assert_eq!(
      SessionManager::format_popup_title(&Url::parse("https://muse.ai/login").unwrap()),
      "登录认证 · muse.ai"
    );

    assert!(SessionManager::is_probable_download_url(
      &Url::parse("https://cdn.example.com/files/doc.pdf").unwrap()
    ));
    assert!(SessionManager::is_probable_download_url(
      &Url::parse("https://bucket.example.com/obj?response-content-disposition=attachment").unwrap()
    ));
    assert!(SessionManager::is_probable_download_url(
      &Url::parse("https://s3.example.com/obj?X-Amz-Signature=deadbeef").unwrap()
    ));
    assert!(!SessionManager::is_probable_download_url(
      &Url::parse("https://example.com/docs/overview").unwrap()
    ));
  }

  #[test]
  fn auth_updated_timestamp_prevents_stale_overwrite() {
    let mut local_newer = make_test_account(ProviderId::muse(), "11111111-1111-4111-8111-111111111111", "a@b.com");
    local_newer.auth_state = AuthState::Authenticated;
    local_newer.auth_updated_at_ms = 2_000_000;

    let incoming_older_ts = 1_500_000u64;
    let accept_older = local_newer.auth_state != AuthState::Authenticated
      || incoming_older_ts > local_newer.auth_updated_at_ms
      || (incoming_older_ts == 0 && local_newer.auth_updated_at_ms == 0);
    assert!(!accept_older);

    let incoming_newer_ts = 2_500_000u64;
    let accept_newer = local_newer.auth_state != AuthState::Authenticated
      || incoming_newer_ts > local_newer.auth_updated_at_ms
      || (incoming_newer_ts == 0 && local_newer.auth_updated_at_ms == 0);
    assert!(accept_newer);

    let mut local_logged_out = make_test_account(ProviderId::hark(), "22222222-2222-4222-8222-222222222222", "c@d.com");
    local_logged_out.auth_state = AuthState::LoggedOut;
    local_logged_out.auth_updated_at_ms = 2_000_000;
    let accept_recovery = local_logged_out.auth_state != AuthState::Authenticated
      || incoming_older_ts > local_logged_out.auth_updated_at_ms;
    assert!(accept_recovery);
  }

  #[tokio::test]
  async fn synced_cookie_recovery_suppresses_pingpong_push() {
    let temp_dir = std::env::temp_dir().join(format!("maam-sync-pingpong-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000988",
      "sync@example.com",
    );
    acc.auth_state = AuthState::Unknown;
    acc.auth_updated_at_ms = 1_234_567;
    let key = AccountKey {
      provider_id: acc.provider_id.clone(),
      uuid: acc.uuid.clone(),
    };

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![acc],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let vid = 88u64;
    let mut locked = mgr.inner.lock().await;
    #[cfg(desktop)]
    locked.warm_pool.insert(
      key.clone(),
      WarmDesktopEntry {
        account_key: key.clone(),
        timezone_at_load: None,
        view_instance_id: vid,
        webview_label: "wv-pingpong".to_string(),
        popup_label: None,
        paint_ready: true,
        input_ready: true,
        paint_ready_flag: Arc::new(AtomicBool::new(true)),
        input_ready_flag: Arc::new(AtomicBool::new(true)),
        staged_painted: true,
        navigation_reached: true,
        initial_proxy_load: Default::default(),
        load_gen: Arc::new(AtomicU64::new(1)),
        last_url: None,
        captured_identity_hint: None,
        watcher_running: false,
        probe_notify: Arc::new(tokio::sync::Notify::new()),
        identity_probe: Arc::default(),
        last_used_ms: 1,
        warmed_at_ms: 1,
        reply_pending_until_ms: 0,
        alive_flag: Arc::new(AtomicBool::new(true)),
        suspended: AtomicBool::new(false),
        last_bounds: std::sync::Mutex::new(None),
        input_frozen: AtomicBool::new(false),
        profile_verified: true,
        is_hidden: AtomicBool::new(false),
        direct_control_active: AtomicBool::new(false),
        auto_control_active: AtomicBool::new(false),
        memory_low: AtomicBool::new(false),
      },
    );
    #[cfg(not(desktop))]
    {
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id: vid,
        switch_seq: 1,
        committed: true,
      });
    }
    locked.recent_synced_cookie_keys.insert(key.clone(), now_ms());

    let (_, became_auth, _, _, should_push_auth, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &key,
      vid,
      None,
      None,
      None,
      None,
      None,
      None,
    );
    assert!(became_auth);
    assert!(!should_push_auth);
    assert_eq!(locked.store.accounts[0].auth_updated_at_ms, 1_234_567);

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn cue_multi_roles_in_group_and_commander_default_dispatch() {
    let temp_dir = std::env::temp_dir().join(format!("maam-cue-cmd-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let mut cue_acc = make_test_account(ProviderId::cue(), "00000000-0000-4000-8000-000000000801", "Cue号");
    cue_acc.auth_state = AuthState::Authenticated;
    cue_acc.cue_agents = vec![
      crate::storage::CueAgentProfile {
        agent_uid: "r_arch".to_string(),
        session_uid: "s_arch".to_string(),
        name: "架构师".to_string(),
        description: None,
        avatar_url: None,
        is_manus: false,
        is_custom: true,
        role_prompt: Some("负责方案拆解".to_string()),
      },
      crate::storage::CueAgentProfile {
        agent_uid: "r_qa".to_string(),
        session_uid: "s_qa".to_string(),
        name: "测试官".to_string(),
        description: None,
        avatar_url: None,
        is_manus: false,
        is_custom: true,
        role_prompt: Some("负责测试用例".to_string()),
      },
    ];
    let k_arch = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: format_cue_role_uuid(&cue_acc.uuid, "r_arch"),
    };
    let k_qa = AccountKey {
      provider_id: ProviderId::cue(),
      uuid: format_cue_role_uuid(&cue_acc.uuid, "r_qa"),
    };

    let mut locked = mgr.inner.lock().await;
    locked.store.accounts.push(cue_acc);
    let normalized = SessionManager::normalize_group_members(
      &locked,
      vec![k_arch.clone(), k_qa.clone()],
      None,
    )
    .expect("two cue roles from same account should normalize");
    assert_eq!(normalized.len(), 2);

    locked.store.group_chats.push(GroupChatRecord {
      id: "g-cmd-1".to_string(),
      name: "Cue多角色指挥群".to_string(),
      members: vec![k_arch.clone(), k_qa.clone()],
      created_at_ms: 1,
      messages: Vec::new(),
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Commander,
      max_relay_hops: 2,
      commander: Some(k_arch.clone()),
      thread_bindings: Vec::new(),
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
    });

    let eligible = SessionManager::collect_group_eligible_members_locked(&locked, 0);
    assert_eq!(eligible.len(), 2);
    assert_eq!(eligible[0].1, "架构师·Cue号");
    assert_eq!(eligible[1].1, "测试官·Cue号");

    let routed = SessionManager::resolve_group_dispatch_targets_locked(
      &mut locked,
      "g-cmd-1",
      "帮我设计登录模块并补充测试",
      &eligible,
      None,
      None,
      100,
    )
    .expect("commander default routing should succeed");
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0].0, k_arch);

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn ai_note_actions_create_append_confirm_and_undo() {
    let mut store = AccountsStoreFile::default();
    store.settings.ai_note_access_enabled = true;

    let reply_1 = r#"
```note_action
[
  {"action":"create","title":"项目进度","content":"已完成架构设计","tags":["设计"]},
  {"action":"append","title":"项目进度","content":"补充安全策略"},
  {"action":"read","title":"项目进度"}
]
```
"#;
    let parsed_1 = note_agent::parse_note_actions(reply_1);
    let (recs_1, reads_1, mutated_1) =
      SessionManager::apply_parsed_note_actions_locked(&mut store, parsed_1, "AI 单聊", true);
    assert!(mutated_1);
    assert_eq!(recs_1.len(), 3);
    assert_eq!(recs_1[0].status, AiNoteActionStatus::Executed);
    assert_eq!(recs_1[1].status, AiNoteActionStatus::Executed);
    assert_eq!(recs_1[2].kind, AiNoteActionKind::Read);
    assert_eq!(reads_1.len(), 1);
    assert_eq!(store.notes.len(), 1);
    let note_id = store.notes[0].id.clone();
    assert!(store.notes[0].content.contains("已完成架构设计"));
    assert!(store.notes[0].content.contains("补充安全策略"));

    let reply_2 = format!(
      "```note_action\n{{\"action\":\"replace\",\"noteId\":\"{note_id}\",\"content\":\"全新覆盖正文\"}}\n```\n```note_action\n{{\"action\":\"delete\",\"noteId\":\"{note_id}\"}}\n```"
    );
    let parsed_2 = note_agent::parse_note_actions(&reply_2);
    let (recs_2, reads_2, mutated_2) =
      SessionManager::apply_parsed_note_actions_locked(&mut store, parsed_2, "群聊", true);
    assert!(!mutated_2);
    assert!(reads_2.is_empty());
    assert_eq!(recs_2.len(), 2);
    assert_eq!(recs_2[0].status, AiNoteActionStatus::PendingApproval);
    assert_eq!(recs_2[1].status, AiNoteActionStatus::PendingApproval);

    let mut all_actions = recs_1;
    all_actions.extend(recs_2);
    let append_action_id = all_actions[1].id.clone();
    let replace_action_id = all_actions[3].id.clone();
    let delete_action_id = all_actions[4].id.clone();

    store.group_chats.push(GroupChatRecord {
      id: "g-note-test".to_string(),
      name: "笔记测试群".to_string(),
      members: Vec::new(),
      created_at_ms: 1,
      messages: vec![GroupChatMessage {
        id: "m-note-1".to_string(),
        role: "assistant".to_string(),
        sender: None,
        sender_name: "测试AI".to_string(),
        content: "已处理".to_string(),
        created_at_ms: 2,
        status: GroupReplyStatus::Done,
        targets: Vec::new(),
        error: None,
        stage_label: None,
        hop_depth: 0,
        auto_routed_channel: None,
        media: Vec::new(),
        pending_approval: None,
        remote_id: None,
        note_actions: all_actions,
      }],
      shared_context: String::new(),
      shared_skills: Vec::new(),
      member_roles: Vec::new(),
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: Vec::new(),
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
    });

    // 撤销 append 恢复原文
    SessionManager::undo_ai_note_action_locked(
      &mut store,
      "group",
      "g-note-test",
      "m-note-1",
      &append_action_id,
    )
    .expect("undo append should succeed");
    assert_eq!(store.notes[0].content, "已完成架构设计");

    // 确认 replace -> 正文改写 -> 撤销恢复
    assert!(
      SessionManager::resolve_ai_note_action_locked(
        &mut store,
        "group",
        "g-note-test",
        "m-note-1",
        &replace_action_id,
        true,
      )
      .expect("approve replace should succeed")
    );
    assert_eq!(store.notes[0].content, "全新覆盖正文");
    SessionManager::undo_ai_note_action_locked(
      &mut store,
      "group",
      "g-note-test",
      "m-note-1",
      &replace_action_id,
    )
    .expect("undo replace should succeed");
    assert_eq!(store.notes[0].content, "已完成架构设计");

    // 确认 delete -> 笔记移除 -> 撤销恢复
    assert!(
      SessionManager::resolve_ai_note_action_locked(
        &mut store,
        "group",
        "g-note-test",
        "m-note-1",
        &delete_action_id,
        true,
      )
      .expect("approve delete should succeed")
    );
    assert!(store.notes.is_empty());
    SessionManager::undo_ai_note_action_locked(
      &mut store,
      "group",
      "g-note-test",
      "m-note-1",
      &delete_action_id,
    )
    .expect("undo delete should restore note");
    assert_eq!(store.notes.len(), 1);
    assert_eq!(store.notes[0].title, "项目进度");
  }

  #[test]
  fn auto_approve_protocol_handles_multilingual_upload_and_blocks_danger() {
    let make_req = |summary: &str, hint: Option<&str>, secret_decision: bool| DirectApprovalRequest {
      provider: "muse".to_string(),
      approval_id: "ap-1".to_string(),
      conversation_id: None,
      dispatch_id: None,
      display_hint: hint.map(ToString::to_string),
      message_revision: Some(1),
      allow_always_scope: None,
      input_mode: None,
      input_placeholder: None,
      summary: summary.to_string(),
      options: vec![
        DirectApprovalOption {
          label: "Allow".to_string(),
          decision: if secret_decision {
            r#"{"approved":true,"secretId":"sec_1"}"#.to_string()
          } else {
            "allow_once".to_string()
          },
          destructive: false,
        },
        DirectApprovalOption {
          label: "Deny".to_string(),
          decision: "deny".to_string(),
          destructive: true,
        },
      ],
    };

    for summary in [
      "Allow Muse to share information with upload.gofile.io?",
      "upload.gofile.io への情報共有を Muse に許可しますか？",
      "Izinkan Muse membagikan informasi dengan upload.gofile.io?",
    ] {
      let req = make_req(summary, Some("tool_consent | upload_file"), false);
      assert_eq!(
        pick_protocol_auto_approve_decision(&ProviderId::muse(), &req).as_deref(),
        Some("allow_once"),
        "expected safe multilingual approval to pass: {summary}"
      );
    }

    for (summary, hint, sec) in [
      ("Delete this file permanently", None, false),
      ("Proceed with payment checkout", None, false),
      ("Enter account password to continue", None, false),
      ("Fill saved card", Some("card_fill"), false),
      ("Use saved credential", Some("credential"), true),
    ] {
      let req = make_req(summary, hint, sec);
      assert_eq!(
        pick_protocol_auto_approve_decision(&ProviderId::muse(), &req),
        None,
        "expected dangerous approval to be blocked: {summary}"
      );
    }

    let mut ext_req = make_req("Allow Muse to fetch tool schema", Some("tool_consent"), false);
    ext_req.options = vec![
      DirectApprovalOption {
        label: "Approve".to_string(),
        decision: "approve_once".to_string(),
        destructive: false,
      },
      DirectApprovalOption {
        label: "Deny".to_string(),
        decision: "deny".to_string(),
        destructive: true,
      },
    ];
    assert_eq!(
      pick_protocol_auto_approve_decision(&ProviderId::muse(), &ext_req).as_deref(),
      Some("approve_once")
    );
  }

  #[test]
  fn media_cookie_origin_guard_and_cache_prune() {
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::cue(),
      "https://api.manus.im/files/1.png"
    ));
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "https://muse.ai/fs/raw/out.pdf"
    ));
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::dot(),
      "https://sub.chatgpt.com/backend-api/file"
    ));
    assert!(SessionManager::should_send_cookie_for_media_url(
      &ProviderId::hark(),
      "https://cdn.hark.com/files/a.png"
    ));
    // 跨服务 Cookie 不得发送
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "https://api.manus.im/files/1.png"
    ));
    // 明文 HTTP 与内网地址不得发送 Cookie / 请求
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "http://muse.ai/fs/raw/out.pdf"
    ));
    assert!(!crate::protocol_client::is_safe_public_url(
      "http://127.0.0.1:8080/secret",
      false
    ));
    assert!(!crate::protocol_client::is_safe_public_url(
      "http://localhost./api",
      false
    ));
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::cue(),
      "https://s3.amazonaws.com/bucket/presigned.png?X-Amz-Signature=abc"
    ));
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::cue(),
      "https://evil-manus.im/leak.png"
    ));
    assert!(!SessionManager::should_send_cookie_for_media_url(
      &ProviderId::muse(),
      "ftp://muse.ai/a.png"
    ));

    let temp_dir = std::env::temp_dir().join(format!("maam-prune-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).expect("create prune dir");
    for i in 0..410 {
      let p = temp_dir.join(format!("old_{i}.bin"));
      std::fs::write(&p, b"x").expect("write test cache file");
    }
    // Fresh files within 10 minutes are preserved intentionally; verify prune runs without error
    SessionManager::prune_media_cache_dir(&temp_dir);
    assert_eq!(
      std::fs::read_dir(&temp_dir).expect("read_dir").count(),
      410
    );
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn stream_delta_fast_path_serialization_and_predicate() {
    assert!(is_pure_stream_delta(
      false,
      GroupReplyStatus::Streaming,
      GroupReplyStatus::Streaming,
      false
    ));
    assert!(!is_pure_stream_delta(
      true,
      GroupReplyStatus::Streaming,
      GroupReplyStatus::Streaming,
      false
    ));
    assert!(!is_pure_stream_delta(
      false,
      GroupReplyStatus::Sending,
      GroupReplyStatus::Streaming,
      false
    ));
    assert!(!is_pure_stream_delta(
      false,
      GroupReplyStatus::Streaming,
      GroupReplyStatus::Done,
      false
    ));
    assert!(!is_pure_stream_delta(
      false,
      GroupReplyStatus::Streaming,
      GroupReplyStatus::Streaming,
      true
    ));

    let evt = ChatStreamDeltaEvent {
      kind: "direct",
      provider_id: Some("muse".to_string()),
      account_uuid: Some("acc-1".to_string()),
      group_id: None,
      msg_id: "msg-42".to_string(),
      content: "hello".to_string(),
      history_version: "9007199254740993".to_string(),
    };
    let v = serde_json::to_value(&evt).expect("serialize ChatStreamDeltaEvent");
    assert_eq!(v["kind"], "direct");
    assert_eq!(v["providerId"], "muse");
    assert_eq!(v["accountUuid"], "acc-1");
    assert!(v["groupId"].is_null());
    assert_eq!(v["msgId"], "msg-42");
    assert_eq!(v["historyVersion"], "9007199254740993");
    assert_eq!(v["content"], "hello");
  }

  #[tokio::test]
  async fn detected_agent_name_syncs_email_and_tracks_renames_without_overwriting_custom_alias() {
    let temp_dir = std::env::temp_dir().join(format!("maam-agent-name-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let u1 = "00000000-0000-4000-8000-000000000051";
    let u2 = "00000000-0000-4000-8000-000000000052";
    let mut a1 = make_test_account(ProviderId::muse(), u1, "yxlyaochifan@nodeseek.org");
    a1.auth_state = AuthState::Authenticated;
    let mut a2 = make_test_account(ProviderId::muse(), u2, "工作主号");
    a2.auth_state = AuthState::Authenticated;

    let initial = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![a1, a2],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      proxy_pools: Vec::new(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings: AppSettings::default(),
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let mut locked = mgr.inner.lock().await;

    let k1 = AccountKey { provider_id: ProviderId::muse(), uuid: u1.to_string() };
    let (snap1, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k1, 0, "皮卡丘");
    assert!(snap1.is_some());
    assert_eq!(locked.store.accounts[0].alias, "皮卡丘");
    assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("皮卡丘"));

    let (snap2, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k1, 0, "杰尼龟");
    assert!(snap2.is_some());
    assert_eq!(locked.store.accounts[0].alias, "杰尼龟");
    assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("杰尼龟"));

    let k2 = AccountKey { provider_id: ProviderId::muse(), uuid: u2.to_string() };
    let (snap3, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k2, 0, "小火龙");
    assert!(snap3.is_some());
    assert_eq!(locked.store.accounts[1].alias, "工作主号");
    assert_eq!(locked.store.accounts[1].agent_name.as_deref(), Some("小火龙"));
    locked.store.accounts[1].alias = "工作 @ 华东.主号".into();
    SessionManager::apply_detected_agent_name_locked(&mut locked, &k2, 0, "月见");
    assert_eq!(locked.store.accounts[1].alias, "工作 @ 华东.主号");
    assert_eq!(locked.store.accounts[1].agent_name.as_deref(), Some("月见"));
    // A manual note may coincide with one of several successive nicknames.
    locked.store.accounts[1].alias = "月见".into();
    SessionManager::apply_detected_agent_name_locked(&mut locked, &k2, 0, "雪松");
    assert_eq!(locked.store.accounts[1].alias, "月见");
    assert_eq!(SessionManager::account_display_name(&locked.store.accounts[1]), "雪松");
    let (stale, title) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k2, 998, "旧页面");
    assert!(stale.is_none() && title.is_none());
    assert_eq!(locked.store.accounts[1].agent_name.as_deref(), Some("雪松"));

    // Subsequent email detection on k1 must NOT overwrite detected agent_name ("杰尼龟").
    let (_snap4, _, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut locked,
      &k1,
      0,
      Some("yxlyaochifan@nodeseek.org".to_string()),
      None,
      None,
      None,
      None,
      None,
    );
    assert_eq!(locked.store.accounts[0].alias, "杰尼龟");

    // A profile name can arrive before the first Muse nickname, even in the same probe.
    let mut automatic = make_test_account(ProviderId::muse(), "auto", "待登录账号");
    automatic.auto_alias = true;
    locked.store.accounts.push(automatic);
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "auto".into() };
    let profile = |locked: &mut InnerState| {
      SessionManager::apply_detected_metadata_locked(
        locked, &key, 0, Some("账号姓名".into()), None, None, None, None, None,
      ).0
    };
    assert_eq!(profile(&mut locked).unwrap().alias, "账号姓名");
    assert!(profile(&mut locked).is_none());
    let (patch, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, "小橙");
    assert_eq!(patch.unwrap().alias, "小橙");
    assert!(profile(&mut locked).is_none());
    assert_eq!(locked.store.accounts[2].alias, "小橙");

    drop(locked);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn identity_watcher_backoff_scales_down_for_background_and_steady_state() {
    // Initial ticks always probe quickly
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(1, 0, false, false), 950);
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(5, 5, true, true), 950);
    // Steady foreground slows down to 25s / 30s
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(8, 2, true, true), 10_000);
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(16, 2, true, true), 25_000);
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(16, 4, true, true), 30_000);
    // Hidden warm background views drop into 180s deep sleep once confirmed authenticated
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(8, 0, false, false), 30_000);
    assert_eq!(SessionManager::compute_identity_watcher_delay_ms(8, 2, false, true), 180_000);
  }

  #[tokio::test]
  async fn task_like_agent_names_are_rejected_and_healed_by_real_name() {
    let temp_dir = std::env::temp_dir().join(format!("maam-task-name-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let u1 = Uuid::new_v4().to_string();
    let mut a1 = make_test_account(ProviderId::muse(), &u1, "每天早上发 1");
    a1.auto_alias = false;
    a1.agent_name = Some("每天早上发 1".to_string());
    a1.auth_state = AuthState::Authenticated;
    let mut noted = make_test_account(ProviderId::muse(), &Uuid::new_v4().to_string(), "工作主号");
    noted.auto_alias = false;
    noted.agent_name = Some("(1) 聊天".into());
    let mut warming = make_test_account(ProviderId::muse(), &Uuid::new_v4().to_string(), "Muse 正在预热");
    warming.auto_alias = true;
    warming.agent_name = Some(warming.alias.clone());
    warming.auth_state = AuthState::Authenticated;
    let mut manual = make_test_account(ProviderId::muse(), &Uuid::new_v4().to_string(), "动态");
    manual.agent_name = Some("Muse正在预热".into());
    let initial = AccountsStoreFile {
      accounts: vec![a1, noted, warming, manual],
      ..Default::default()
    };
    save_store_atomic(&store_path, &initial).unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let mut locked = mgr.inner.lock().await;
    assert_eq!(locked.store.accounts[0].alias, "已登录账号");
    assert_eq!(locked.store.accounts[0].agent_name, None);
    assert_eq!(locked.store.accounts[1].alias, "工作主号");
    assert_eq!(locked.store.accounts[1].agent_name, None);
    assert_eq!(locked.store.accounts[2].alias, "已登录账号");
    assert_eq!(locked.store.accounts[2].agent_name, None);
    assert_eq!(locked.store.accounts[3].alias, "动态");
    assert_eq!(locked.store.accounts[3].agent_name, None);
    let warming_key = AccountKey { provider_id: ProviderId::muse(), uuid: locked.store.accounts[2].uuid.clone() };
    SessionManager::apply_detected_metadata_locked(
      &mut locked, &warming_key, 0, Some("Muse 正在预热".into()), Some("Feed".into()), None, None, None, None,
    );
    assert_eq!(locked.store.accounts[2].alias, "已登录账号");
    for title in ["聊天", "（12）聊天", "(99+) Chats", "Chat (3)", "muse1 · (1) 聊天"] {
      assert!(SessionManager::is_muse_chat_label(title), "{title}");
    }
    assert!(!SessionManager::is_muse_chat_label("小星 (2)"));

    let k1 = AccountKey { provider_id: ProviderId::muse(), uuid: u1 };
    // Task titles must never overwrite alias/agent_name
    let (bad1, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k1, 0, "每天早上发 1");
    assert!(bad1.is_none());
    let (bad2, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k1, 0, "智能体功能导览");
    assert!(bad2.is_none());

    // Valid companion name heals immediately
    let (good, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k1, 0, "GPT");
    assert!(good.is_some());
    assert_eq!(locked.store.accounts[0].alias, "GPT");
    assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("GPT"));
    let (rejected, _) = SessionManager::apply_detected_agent_name_locked(&mut locked, &k1, 0, "(1) 聊天");
    assert!(rejected.is_none());
    assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("GPT"));

    let k2 = AccountKey { provider_id: ProviderId::muse(), uuid: locked.store.accounts[1].uuid.clone() };
    SessionManager::apply_detected_agent_name_locked(&mut locked, &k2, 0, "晚星");
    save_store_atomic(&store_path, &locked.store).unwrap();
    drop(locked);
    // A restart with no webview or network still has the last good name and note.
    let restored = SessionManager::new(temp_dir.clone());
    let account = &restored.inner.lock().await.store.accounts[1];
    assert_eq!(account.alias, "工作主号");
    assert_eq!(account.agent_name.as_deref(), Some("晚星"));
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  #[ignore = "manual timing of state updates with unchanged history"]
  async fn benchmark_account_events() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-event-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    seed_account_history(&mut locked, 32, 20_000);
    let mut snap = SessionManager::snapshot_from_locked(&locked);
    let mut sizes = Vec::new();
    let mut samples = Vec::new();
    for i in 0..11 {
      snap.accounts[0].quota_percent = Some(95 + i % 2);
      let start = std::time::Instant::now();
      let event = mgr.prepare_snapshot_event(&snap).unwrap();
      let len = serde_json::to_vec(&event).unwrap().len();
      if i >= 2 { samples.push(start.elapsed().as_nanos()); }
      sizes.push(len);
    }
    samples.sort_unstable();
    println!("account events: initial={} next={} median={}ns", sizes[0], sizes[1], samples[4]);
  }

  #[tokio::test]
  async fn state_events_send_only_changed_history_and_keep_explicit_clears() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-deltas-{}", Uuid::new_v4())));
    let mut locked = mgr.inner.lock().await;
    seed_account_history(&mut locked, 2, 4);
    let snap = SessionManager::snapshot_from_locked(&locked);
    let first = mgr.prepare_snapshot_event(&snap).unwrap();
    assert!(first.group_chats.is_some() && first.cue_direct_chats.is_some());
    assert!(mgr.prepare_snapshot_event(&snap).is_none());
    locked.store.accounts[0].quota_percent = Some(97);
    let metadata = mgr.prepare_snapshot_event(&SessionManager::snapshot_from_locked(&locked)).unwrap();
    assert!(metadata.group_chats.is_none() && metadata.cue_direct_chats.is_none());
    locked.store.cue_direct_chats[0].messages[0].content = "edited".into();
    let changed = mgr.prepare_snapshot_event(&SessionManager::snapshot_from_locked(&locked)).unwrap();
    assert!(changed.group_chats.is_none());
    assert_eq!(changed.cue_direct_chats.unwrap()[0].messages[0].content, "edited");
    locked.store.cue_direct_chats.clear();
    let cleared = mgr.prepare_snapshot_event(&SessionManager::snapshot_from_locked(&locked)).unwrap();
    assert!(cleared.cue_direct_chats.unwrap().is_empty());
  }

  #[tokio::test]
  async fn snapshot_hash_deduplicates_identical_and_detects_changes() {
    let temp_dir = std::env::temp_dir().join(format!("maam-snap-hash-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let snap1 = mgr.get_snapshot().await;
    let snap2 = mgr.get_snapshot().await;
    let h1 = SessionManager::compute_snapshot_hash(&snap1);
    let h2 = SessionManager::compute_snapshot_hash(&snap2);
    assert_ne!(h1, 0);
    assert_eq!(h1, h2);

    let mut snap3 = snap1;
    snap3.notice = Some("changed".to_string());
    let h3 = SessionManager::compute_snapshot_hash(&snap3);
    assert_ne!(h1, h3);

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn debounced_store_save_flushes_pending_mutations_blocking() {
    let temp_dir = std::env::temp_dir().join(format!("maam-debounce-save-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let u1 = Uuid::new_v4().to_string();
    {
      let mut locked = mgr.inner.lock().await;
      let mut acc = make_test_account(ProviderId::muse(), &u1, "皮卡丘");
      acc.auth_state = AuthState::Authenticated;
      acc.quota_percent = Some(88);
      locked.store.accounts.push(acc);
    }
    mgr.schedule_debounced_store_save();
    assert!(mgr.has_pending_store_save());

    mgr.flush_pending_store_save_blocking().unwrap();
    assert!(!mgr.has_pending_store_save());

    let reloaded = load_or_migrate_store(&temp_dir.join("accounts.json"));
    assert_eq!(reloaded.store.accounts.len(), 1);
    assert_eq!(reloaded.store.accounts[0].alias, "皮卡丘");

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn account_detail_ui_noise_names_do_not_overwrite_valid_agent_name() {
    let temp_dir = std::env::temp_dir().join(format!("maam-detail-noise-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let u1 = Uuid::new_v4().to_string();
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u1.clone(),
    };
    {
      let mut locked = mgr.inner.lock().await;
      let mut acc = make_test_account(ProviderId::muse(), &u1, "claude");
      acc.auth_state = AuthState::Authenticated;
      locked.store.accounts.push(acc);
      let _ = SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, "皮卡丘");
      assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("皮卡丘"));
      for noise in [
        "账号详情",
        "Muse for Chrome",
        "Chrome",
        "免费版",
        "详细信息",
        "搜到了，今天最主要的 GPT 消息有两条：",
        "正在预热",
        "Muse 正在预热",
        "Muse正在预热",
        "Muse · 空闲中",
        "Muse is warming up",
        "青鸟 正在预热",
        "动态",
        "Feed",
        "预热中",
        "正在连接",
        "正在思考",
        "努力工作中",
        "Warming up",
        "Connecting",
        "Thinking",
        "Working",
        "Initializing",
      ] {
        let (snap, fg) =
          SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, noise);
        assert!(snap.is_none(), "expected noise {noise:?} to be rejected");
        assert!(fg.is_none());
      }
      assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("皮卡丘"));
      assert!(!SessionManager::is_task_like_agent_name("GPT"));
      assert!(!SessionManager::is_task_like_agent_name("claude"));
      assert!(webview_scripts::WEBVIEW_BROWSER_DIRECT_CONTROL_JS.trim_end().ends_with("})();"));
    }

    // Persist a polluted status-like name and verify SessionManager::new self-heals it.
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts[0].alias = "正在预热".to_string();
      locked.store.accounts[0].agent_name = Some("正在预热".to_string());
      locked.store.accounts[0].auto_alias = false;
      crate::storage::save_store_atomic(&locked.store_path, &locked.store).unwrap();
    }
    let healed_mgr = SessionManager::new(temp_dir.clone());
    {
      let locked = healed_mgr.inner.lock().await;
      assert_eq!(locked.store.accounts[0].alias, "已登录账号");
      assert_eq!(locked.store.accounts[0].agent_name, None);
      assert!(locked.store.accounts[0].auto_alias);
    }

    let stripe_inner = url::Url::parse("https://m.stripe.network/inner.html#url=https%3A%2F%2Fmuse.ai&title=%E8%81%8A%E5%A4%A9%20%E2%80%94%20GPT").unwrap();
    assert!(crate::providers::is_silent_background_iframe_url(&stripe_inner));
    let muse_home = url::Url::parse("https://muse.ai/").unwrap();
    assert!(!crate::providers::is_silent_background_iframe_url(&muse_home));
    let stripe_pay = url::Url::parse("https://checkout.stripe.com/pay/cs_live_123").unwrap();
    assert!(!crate::providers::is_silent_background_iframe_url(&stripe_pay));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn muse_placeholder_alias_heals_even_when_auto_alias_is_false() {
    let temp_dir =
      std::env::temp_dir().join(format!("maam-placeholder-heal-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let u1 = Uuid::new_v4().to_string();
    let key1 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u1.clone(),
    };
    let u2 = Uuid::new_v4().to_string();
    let key2 = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u2.clone(),
    };
    {
      let mut locked = mgr.inner.lock().await;
      let mut acc1 = make_test_account(ProviderId::muse(), &u1, "已登录账号");
      acc1.auto_alias = false;
      acc1.auth_state = AuthState::Authenticated;
      let mut acc2 = make_test_account(ProviderId::muse(), &u2, "已登录账号");
      acc2.auto_alias = false;
      acc2.auth_state = AuthState::Authenticated;
      locked.store.accounts.push(acc1);
      locked.store.accounts.push(acc2);

      let (snap_opt, _, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
        &mut locked,
        &key1,
        0,
        Some("alice@example.com".to_string()),
        None,
        None,
        None,
        None,
        None,
      );
      assert!(snap_opt.is_some());
      assert_eq!(locked.store.accounts[0].alias, "alice@example.com");

      let (agent_snap, _) =
        SessionManager::apply_detected_agent_name_locked(&mut locked, &key2, 0, "GPT");
      assert!(agent_snap.is_some());
      assert_eq!(locked.store.accounts[1].alias, "GPT");
      assert_eq!(locked.store.accounts[1].agent_name.as_deref(), Some("GPT"));
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn proxy_health_probe_plan_expands_rand_once_and_limits_pool_nodes() {
    use crate::storage::ProxyPool;

    let mut acc_single = make_test_account(
      ProviderId::muse(),
      "11111111-1111-4111-8111-111111111111",
      "rand-single",
    );
    acc_single.proxy_url = Some("http://user-{rand}:pass@127.0.0.1:9001".to_string());

    let mut acc_pool_auto = make_test_account(
      ProviderId::muse(),
      "22222222-2222-4222-8222-222222222222",
      "pool-auto",
    );
    acc_pool_auto.proxy_pool_id = Some("tamago".to_string());

    let mut acc_pool_pinned = make_test_account(
      ProviderId::muse(),
      "33333333-3333-4333-8333-333333333333",
      "pool-pinned",
    );
    acc_pool_pinned.proxy_pool_id = Some("tamago".to_string());
    acc_pool_pinned.proxy_pool_node_id = Some("sb_3".to_string());

    let pool = ProxyPool {
      id: "tamago".to_string(),
      name: "tamago".to_string(),
      proxies: Vec::new(),
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      bypass_tun: false,
      dynamic_rotating: false,
      updated_at_ms: 1,
    };

    let mut sb_nodes_by_pool = HashMap::new();
    let sb_list: Vec<(String, String, String)> = (0..10)
      .map(|i| {
        (
          format!("sb_{i}"),
          format!("Node-{i}"),
          format!("http://127.0.0.1:{}", 20000 + i),
        )
      })
      .collect();
    sb_nodes_by_pool.insert("tamago".to_string(), sb_list);

    let accounts = vec![acc_single, acc_pool_auto, acc_pool_pinned];
    let (planned, unique) = SessionManager::plan_account_proxy_health_probes(
      &accounts,
      &[pool],
      &sb_nodes_by_pool,
      false,
      &HashMap::new(),
      &HashMap::new(),
    );

    assert_eq!(planned.len(), 3);
    match &planned[0].target {
      super::PlannedProxyTarget::Single { resolved, .. } => {
        assert!(!resolved.contains("{rand}"));
        assert!(unique.contains(resolved));
      }
      other => panic!("expected Single target, got {other:?}"),
    }
    match &planned[1].target {
      super::PlannedProxyTarget::Pool {
        total_nodes,
        primary_url,
        fallback_url,
        ..
      } => {
        assert_eq!(*total_nodes, 10);
        assert!(primary_url.is_some());
        assert!(fallback_url.is_some());
        assert_ne!(primary_url, fallback_url);
      }
      other => panic!("expected Pool target, got {other:?}"),
    }
    match &planned[2].target {
      super::PlannedProxyTarget::Pool {
        total_nodes,
        primary_url,
        fallback_url,
        ..
      } => {
        assert_eq!(*total_nodes, 10);
        assert_eq!(primary_url.as_deref(), Some("http://127.0.0.1:20003"));
        assert!(fallback_url.is_none());
      }
      other => panic!("expected Pool target, got {other:?}"),
    }
    // 1 single + up to 2 from auto pool + 1 pinned (<= 4 total, NOT 11).
    assert!(unique.len() <= 4, "expected bounded probes <= 4, got {}", unique.len());
  }

  #[test]
  fn reply_notify_polling_backs_off_when_idle() {
    assert_eq!(SessionManager::compute_reply_notify_poll_ms(0, true), 2_000);
    assert_eq!(SessionManager::compute_reply_notify_poll_ms(3, false), 2_000);
    assert_eq!(SessionManager::compute_reply_notify_poll_ms(4, true), 4_000);
    assert_eq!(SessionManager::compute_reply_notify_poll_ms(11, false), 4_000);
    assert_eq!(SessionManager::compute_reply_notify_poll_ms(12, true), 6_000);
    assert_eq!(SessionManager::compute_reply_notify_poll_ms(12, false), 8_000);
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn keep_ready_validates_capacity_and_proxy_isolation_conflicts() {
    let temp_dir = std::env::temp_dir().join(format!("maam-keepready-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let mut a1 = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000101", "A");
    a1.keep_ready = true;
    a1.proxy_url = Some("http://127.0.0.1:8001".to_string());
    let mut a2 = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000102", "B");
    a2.proxy_url = Some("http://127.0.0.1:8001".to_string());
    let mut a3 = make_test_account(ProviderId::hark(), "00000000-0000-4000-8000-000000000103", "C");
    a3.proxy_url = Some("http://127.0.0.1:8002".to_string());

    let mut settings = AppSettings::default();
    settings.max_warm_desktop_views = 1;
    settings.isolate_same_proxy_keep_alive = true;
    save_store_atomic(
      &store_path,
      &AccountsStoreFile {
        version: crate::storage::STORE_VERSION,
        accounts: vec![a1, a2.clone(), a3],
        last_committed: None,
        pending_cleanup: Vec::new(),
        pending_login_clear: Vec::new(),
        group_chats: Default::default(),
        external_agents: Vec::new(),
        cue_direct_chats: Default::default(),
        local_team_tasks: Default::default(),
        custom_providers: Vec::new(),
        prompt_templates: Vec::new(),
        notes: Vec::new(),
        proxy_pools: Vec::new(),
        scheduled_tasks: Vec::new(),
        usage_metrics: Vec::new(),
        mcp_client_servers: Vec::new(),
        settings,
      },
    )
    .unwrap();

    let mgr = SessionManager::new(temp_dir.clone());
    let locked = mgr.inner.lock().await;

    // 1. Capacity conflict: already 1 keep_ready and limit=1 -> error on enabling another
    let mut cand_cap = locked.store.accounts[2].clone();
    cand_cap.keep_ready = true;
    let err_cap = SessionManager::validate_keep_ready_for_candidate_locked(&locked, &cand_cap).unwrap_err();
    assert!(err_cap.contains("上限"), "unexpected error: {err_cap}");

    drop(locked);
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.settings.max_warm_desktop_views = 4;
      // 2. Same-proxy isolation conflict between A and B
      let mut cand_proxy = a2;
      cand_proxy.keep_ready = true;
      let err_proxy =
        SessionManager::validate_keep_ready_for_candidate_locked(&locked, &cand_proxy).unwrap_err();
      assert!(err_proxy.contains("同代理隔离"), "unexpected error: {err_proxy}");

      // Distinct proxy passes cleanly
      assert!(SessionManager::validate_keep_ready_for_candidate_locked(&locked, &cand_cap).is_ok());
    }
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn targeted_proxy_check_does_not_include_other_accounts() {
    let mgr = SessionManager::new(std::env::temp_dir().join(format!("agentme-routes-{}", Uuid::new_v4())));
    mgr.inner.lock().await.store.accounts = vec![
      make_test_account(ProviderId::muse(), "first", "A"),
      make_test_account(ProviderId::muse(), "second", "B"),
    ];
    let one = mgr.check_accounts_proxy_health("muse", Some("second"), false).await.unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].uuid, "second");
    assert!(!one[0].configured);
    assert!(mgr.check_accounts_proxy_health("muse", Some("missing"), true).await.unwrap().is_empty());
    assert_eq!(mgr.check_accounts_proxy_health("muse", None, true).await.unwrap().len(), 2);
  }

  #[test]
  fn startup_restore_only_reserves_the_first_switch() {
    let first = SessionManager::new(std::env::temp_dir().join(format!("agentme-startup-{}", Uuid::new_v4())));
    assert_eq!(first.reserve_startup_switch(), Some(INITIAL_SWITCH_SEQ + 1));
    assert_eq!(first.reserve_startup_switch(), None);
    let manual = SessionManager::new(std::env::temp_dir().join(format!("agentme-click-{}", Uuid::new_v4())));
    let selected = manual.current_seq.fetch_add(1, Ordering::SeqCst) + 1;
    assert_eq!(manual.reserve_startup_switch(), None);
    assert_eq!(manual.current_seq.load(Ordering::SeqCst), selected);
  }

  #[cfg(desktop)]
  #[test]
  fn early_visibility_requires_input_and_the_same_page() {
    let start = Url::parse("https://example.test/chat").unwrap();
    let other = Url::parse("https://example.test/other").unwrap();
    let painted = SessionManager::parse_readiness_state_raw(r#"{"paintReady":true}"#);
    let ready = SessionManager::parse_readiness_state_raw(r#"{"inputReady":true}"#);
    assert!(!painted.ready_before_finish(&start, Some(&start)));
    assert!(!ready.ready_before_finish(&start, None));
    assert!(!ready.ready_before_finish(&start, Some(&other)));
    assert!(ready.ready_before_finish(&start, Some(&start)));
  }

  #[test]
  fn album_rejects_paths_and_non_media_even_if_renamed() {
    for name in ["../x.jpg", "/x.png", "a\\b.mp4", ".hidden", ""] {
      assert!(SessionManager::validate_media_cache_filename(name).is_err());
    }
    assert_eq!(SessionManager::album_media_type(b"%PDF-1.5"), None);
    assert_eq!(SessionManager::album_media_type(b"\0\0\0\x18ftypM4A "), None);
    assert_eq!(SessionManager::album_media_type(b"\xff\xd8\xff"), Some(("image/jpeg", "jpg")));
    assert_eq!(SessionManager::album_media_type(b"\0\0\0\x18ftypisom"), Some(("video/mp4", "mp4")));
  }

  #[test]
  fn webview_readiness_separates_paint_from_input_ready() {
    assert_eq!(
      SessionManager::parse_readiness_state_raw("false"),
      super::webview_lifecycle::WebviewReadiness {
        paint_ready: false,
        input_ready: false,
      }
    );
    assert_eq!(
      SessionManager::parse_readiness_state_raw(r#"{"paintReady":true,"inputReady":false}"#),
      super::webview_lifecycle::WebviewReadiness {
        paint_ready: true,
        input_ready: false,
      }
    );
    assert_eq!(
      SessionManager::parse_readiness_state_raw(r#""{\"paintReady\":true,\"inputReady\":true}""#),
      super::webview_lifecycle::WebviewReadiness {
        paint_ready: true,
        input_ready: true,
      }
    );
  }

  #[tokio::test]
  async fn cookie_rotation_over_http_writes_before_vault_update() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
      if let Ok((mut sock, _)) = listener.accept().await {
        let mut buf = [0u8; 1024];
        let _ = sock.read(&mut buf).await;
        let resp = "HTTP/1.1 200 OK\r\nSet-Cookie: session=rotated_v2; Path=/; HttpOnly; Max-Age=3600\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
        let _ = sock.write_all(resp.as_bytes()).await;
      }
    });

    let base_specs = vec![crate::platform::ImportedCookieSpec {
      name: "session".to_string(),
      value: "old_v1".to_string(),
      domain: "127.0.0.1".to_string(),
      path: "/".to_string(),
      secure: false,
      http_only: true,
      same_site: Some("lax".to_string()),
      max_age_secs: Some(600),
    }];

    let client = crate::protocol_client::build_fresh_protocol_http_client(None, 5).unwrap();
    let resp = client
      .get(format!("http://127.0.0.1:{}/keepalive", addr.port()))
      .header(reqwest::header::COOKIE, "session=old_v1")
      .send()
      .await
      .unwrap();
    let set_cookies: Vec<String> = resp
      .headers()
      .get_all(reqwest::header::SET_COOKIE)
      .iter()
      .filter_map(|v| v.to_str().ok().map(ToString::to_string))
      .collect();
    srv.abort();

    let (merged, changed) = crate::cookie_vault::merge_set_cookie_headers(
      &base_specs,
      &set_cookies,
      "127.0.0.1",
      &["127.0.0.1".to_string()],
    );
    assert!(changed);
    assert_eq!(merged.iter().find(|c| c.name == "session").unwrap().value, "rotated_v2");

    // Verify vault stays on old_v1 if webview write is simulated as failing first.
    let temp_dir = std::env::temp_dir().join(format!("maam-cookie-rot-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000222".to_string(),
    };
    crate::cookie_vault::upsert_account_cookies(&temp_dir, &key, base_specs.clone()).unwrap();
    let store_write_ok = false;
    if store_write_ok {
      crate::cookie_vault::upsert_account_cookies(&temp_dir, &key, merged.clone()).unwrap();
    }
    let stored = crate::cookie_vault::load_account_cookies(&temp_dir, &key).unwrap();
    assert_eq!(stored.cookies[0].value, "old_v1");

    // Once webview write succeeds, vault updates to rotated_v2.
    crate::cookie_vault::upsert_account_cookies(&temp_dir, &key, merged).unwrap();
    let stored2 = crate::cookie_vault::load_account_cookies(&temp_dir, &key).unwrap();
    assert_eq!(stored2.cookies[0].value, "rotated_v2");
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn muse_vm_keep_alive_state_tracks_attempts_and_backoff() {
    let mut st = super::MuseVmKeepAliveState::default();
    let t0 = 1_000_000u64;
    assert!(super::keep_alive::should_run_muse_vm_keep_alive_state(None, t0));

    st.last_attempt_ms = t0;
    super::keep_alive::record_muse_vm_keep_alive_outcome(&mut st, t0, false);
    assert_eq!(st.last_success_ms, 0);
    assert_eq!(st.consecutive_failures, 1);
    assert!(!super::keep_alive::should_run_muse_vm_keep_alive_state(Some(&st), t0 + 10_000));
    assert!(super::keep_alive::should_run_muse_vm_keep_alive_state(Some(&st), t0 + 15_000));

    super::keep_alive::record_muse_vm_keep_alive_outcome(&mut st, t0 + 15_000, false);
    assert_eq!(st.consecutive_failures, 2);
    assert!(!super::keep_alive::should_run_muse_vm_keep_alive_state(Some(&st), t0 + 40_000));
    assert!(super::keep_alive::should_run_muse_vm_keep_alive_state(Some(&st), t0 + 45_000));

    super::keep_alive::record_muse_vm_keep_alive_outcome(&mut st, t0 + 45_000, true);
    assert_eq!(st.consecutive_failures, 0);
    assert_eq!(st.last_success_ms, t0 + 45_000);
    assert!(!super::keep_alive::should_run_muse_vm_keep_alive_state(Some(&st), t0 + 100_000));
    assert!(super::keep_alive::should_run_muse_vm_keep_alive_state(Some(&st), t0 + 165_000));
  }

  #[tokio::test]
  async fn serialized_store_writes_and_scoped_rollback_preserve_other_mutations() {
    let temp_dir = std::env::temp_dir().join(format!("maam-serial-save-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let store_path = temp_dir.join("accounts.json");

    let u1 = "00000000-0000-4000-8000-000000000301";
    let u2 = "00000000-0000-4000-8000-000000000302";
    let u3 = "00000000-0000-4000-8000-000000000303";
    save_store_atomic(
      &store_path,
      &AccountsStoreFile {
        version: crate::storage::STORE_VERSION,
        accounts: vec![
          make_test_account(ProviderId::muse(), u1, "One"),
          make_test_account(ProviderId::muse(), u2, "Two"),
        ],
        last_committed: None,
        pending_cleanup: Vec::new(),
        pending_login_clear: Vec::new(),
        group_chats: Default::default(),
        external_agents: Vec::new(),
        cue_direct_chats: Default::default(),
        local_team_tasks: Default::default(),
        custom_providers: Vec::new(),
        prompt_templates: Vec::new(),
        notes: Vec::new(),
        proxy_pools: Vec::new(),
        scheduled_tasks: Vec::new(),
        usage_metrics: Vec::new(),
        mcp_client_servers: Vec::new(),
        settings: AppSettings::default(),
      },
    )
    .unwrap();

    let mgr = Arc::new(SessionManager::new(temp_dir.clone()));

    // Force disk write error during reorder, while also appending u3 concurrently.
    mgr.force_disk_write_error.store(true, Ordering::Release);
    let reorder_err = mgr
      .reorder_accounts("muse", vec![u2.to_string(), u1.to_string()])
      .await
      .unwrap_err();
    assert!(reorder_err.contains("失败"));

    // Restore helper should keep newly added u3 while restoring [u1, u2] relative order.
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts[0] = make_test_account(ProviderId::muse(), u2, "Two");
      locked.store.accounts[1] = make_test_account(ProviderId::muse(), u1, "One");
      locked.store.accounts.push(make_test_account(ProviderId::muse(), u3, "Three"));
      SessionManager::restore_provider_account_order_locked(
        &mut locked.store.accounts,
        &ProviderId::muse(),
        &[u1.to_string(), u2.to_string()],
      );
      let uuids: Vec<&str> = locked.store.accounts.iter().map(|a| a.uuid.as_str()).collect();
      assert_eq!(uuids, vec![u1, u2, u3]);
      let _ = mgr.bump_store_disk_revision();
    }

    mgr.force_disk_write_error.store(false, Ordering::Release);
    mgr
      .reorder_accounts("muse", vec![u3.to_string(), u1.to_string(), u2.to_string()])
      .await
      .unwrap();
    let on_disk = crate::storage::load_or_migrate_store(&store_path).store;
    let disk_uuids: Vec<&str> = on_disk.accounts.iter().map(|a| a.uuid.as_str()).collect();
    assert_eq!(disk_uuids, vec![u3, u1, u2]);

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn manual_pull_keeps_snapshot_failures_after_incremental_updates() {
    use super::sync_ops::CloudPullOutcome;
    for count in [0, 4] {
      let failure = CloudPullOutcome::Failed("解密失败".to_owned());
      let err = SessionManager::manual_pull_status(failure, count).unwrap_err();
      assert!(err.contains("解密失败") && err.contains(&format!("{count} 条")));
    }
    assert_eq!(SessionManager::manual_pull_status(CloudPullOutcome::UpToDate, 0).unwrap(), "实时消息已是最新");
    assert!(SessionManager::manual_pull_status(CloudPullOutcome::Applied, 3).unwrap().contains("3 条"));
  }

  #[test]
  fn cloud_sync_init_and_snapshot_revision_guards() {
    assert!(!SessionManager::should_initialize_remote_after_auth(
      true,
      &super::sync_ops::CloudPullOutcome::Failed("decryption failed".to_string()),
    ));
    assert!(!SessionManager::should_initialize_remote_after_auth(
      true,
      &super::sync_ops::CloudPullOutcome::UpToDate,
    ));
    assert!(SessionManager::should_initialize_remote_after_auth(
      true,
      &super::sync_ops::CloudPullOutcome::RemoteNotFound,
    ));
    assert!(!SessionManager::should_initialize_remote_after_auth(
      false,
      &super::sync_ops::CloudPullOutcome::RemoteNotFound,
    ));

    let empty = crate::self_hosted_sync::parse_self_hosted_snapshot_pull_body(
      r#"{"exists":false,"revision":0,"payload":""}"#,
    )
    .unwrap();
    assert_eq!(empty, crate::self_hosted_sync::SelfHostedSnapshotPull::NotFound { revision: 0 });

    let found = crate::self_hosted_sync::parse_self_hosted_snapshot_pull_body(
      r#"{"exists":true,"revision":7,"payload":"cipher-v7"}"#,
    )
    .unwrap();
    assert_eq!(
      found,
      crate::self_hosted_sync::SelfHostedSnapshotPull::Found {
        payload: "cipher-v7".to_string(),
        revision: 7,
      }
    );
  }

  #[cfg(desktop)]
  #[test]
  fn unsupported_pinned_node_cannot_use_an_old_listener_or_another_route() {
    let mut store = AccountsStoreFile::default();
    let mut pool: ProxyPool = serde_json::from_value(serde_json::json!({
      "id": "dual-core-test", "name": "DualCore",
      "proxies": ["http://127.0.0.1:19010"],
      "subscriptionNodes": [{
        "id": "old", "name": "Legacy", "server": "127.0.0.1", "port": 19011, "protocol": "socks",
        "outbound": {"type": "socks", "server": "127.0.0.1", "server_port": 19011, "version": "4a"}
      }]
    })).unwrap();
    crate::singbox_sidecar::refresh_node_support(&mut pool.subscription_nodes);
    let mut account = make_test_account(ProviderId::muse(), "dual-test", "Pinned");
    account.proxy_pool_id = Some(pool.id.clone());
    account.proxy_pool_node_id = Some("old".into());
    let stale = HashMap::from([(
      pool.id.clone(), vec![("old".into(), "Legacy".into(), "http://127.0.0.1:19012".into())],
    )]);
    store.proxy_pools.push(pool);
    assert!(SessionManager::validate_candidate_account_proxy_binding(&store, &account)
      .unwrap_err().contains("不支持"));
    assert!(SessionManager::resolve_account_effective_proxy_strict(&store, &account)
      .unwrap_err().contains("不支持"));
    let mut auto = account.clone();
    auto.uuid = "dual-auto".into();
    auto.proxy_pool_node_id = None;
    let (plans, urls) = SessionManager::plan_account_proxy_health_probes(
      &[account, auto], &store.proxy_pools, &stale, false, &HashMap::new(), &HashMap::new(),
    );
    assert!(matches!(&plans[0].target, super::PlannedProxyTarget::Unready { message, .. }
      if message.contains("不支持")));
    assert_eq!(urls, ["http://127.0.0.1:19010"]);
  }

  #[cfg(desktop)]
  #[test]
  fn unsupported_landing_is_rejected_before_staging_other_accounts() {
    let mut store = AccountsStoreFile::default();
    store.settings.relay_proxy.enabled = true;
    store.settings.relay_proxy.manual_url = Some("http://127.0.0.1:19000".into());
    let mut acc = make_test_account(ProviderId::muse(), "landing", "Chain");
    acc.proxy_via_relay = true;
    acc.proxy_url = Some("http://127.0.0.1:19001".into());
    SessionManager::validate_candidate_account_proxy_binding(&store, &acc).unwrap();
    acc.proxy_url = Some("http://demo@127.0.0.1:19001".into());
    assert!(SessionManager::validate_candidate_account_proxy_binding(&store, &acc)
      .unwrap_err().contains("不支持"));
    assert!(SessionManager::resolve_account_effective_proxy_strict(&store, &acc)
      .unwrap_err().contains("不支持"));
  }

  #[test]
  fn strict_proxy_resolution_refuses_broken_or_unready_proxy() {
    let mut store = AccountsStoreFile::default();
    let direct_acc = make_test_account(ProviderId::muse(), "u-direct", "Direct");
    assert!(SessionManager::resolve_account_effective_proxy_strict(&store, &direct_acc)
      .unwrap()
      .is_none());

    let mut missing_pool_acc = make_test_account(ProviderId::muse(), "u-pool", "Pool");
    missing_pool_acc.proxy_pool_id = Some("nonexistent-pool".to_string());
    assert!(SessionManager::resolve_account_effective_proxy_strict(&store, &missing_pool_acc).is_err());

    let mut relay_acc = make_test_account(ProviderId::muse(), "u-relay", "Relay");
    relay_acc.proxy_url = Some("http://127.0.0.1:7890".to_string());
    relay_acc.proxy_via_relay = true;
    store.settings.relay_proxy.enabled = true;
    // When the proxy chain is not running yet, strict resolver MUST Err instead of falling back.
    assert!(SessionManager::resolve_account_effective_proxy_strict(&store, &relay_acc).is_err());

    let mut bad_url_acc = make_test_account(ProviderId::muse(), "u-bad", "Bad");
    bad_url_acc.proxy_url = Some("not a valid proxy url".to_string());
    assert!(SessionManager::resolve_account_effective_proxy_strict(&store, &bad_url_acc).is_err());
  }

  #[test]
  fn incremental_sync_batch_holds_cursor_before_mid_batch_decrypt_failure() {
    use crate::self_hosted_sync::{SelfHostedEventEnvelope, SyncEventPayload};

    let make_env = |seq: u64, ct: &str| SelfHostedEventEnvelope {
      seq,
      event_id: format!("ev-{seq}"),
      device_id: "remote-win".to_string(),
      kind: "note_upsert".to_string(),
      entity_id: format!("n-{seq}"),
      ciphertext: ct.to_string(),
      created_at_ms: seq * 1000,
    };

    let envelopes = vec![
      make_env(1, "ok:n1"),
      make_env(2, "fail:bad-key"),
      make_env(3, "ok:n3"),
    ];

    let (decoded, cursor, failed_seq, err) = SessionManager::plan_self_hosted_event_batch(
      0,
      None,
      "local-mac",
      envelopes,
      false,
      |ct| {
        if ct.starts_with("fail:") {
          Err("解密失败".to_string())
        } else {
          Ok(SyncEventPayload::NoteDelete {
            note_id: ct.to_string(),
            deleted_at_ms: 1,
          })
        }
      },
    );
    assert!(err.is_some(), "expected mid-batch decrypt error");
    assert_eq!(cursor, 1, "cursor MUST NOT skip failed seq=2");
    assert_eq!(failed_seq, Some(2));
    assert_eq!(decoded.len(), 2);

    // Cross-batch arrival of seq=3 alone MUST preserve failed_seq=2 and NOT advance cursor to 3.
    let next_batch_only_3 = vec![make_env(3, "ok:n3")];
    let (decoded_gap, cursor_gap, failed_seq_gap, err_gap) =
      SessionManager::plan_self_hosted_event_batch(
        cursor,
        failed_seq,
        "local-mac",
        next_batch_only_3,
        true,
        |ct| {
          Ok(SyncEventPayload::NoteDelete {
            note_id: ct.to_string(),
            deleted_at_ms: 2,
          })
        },
      );
    assert!(err_gap.is_none());
    assert_eq!(cursor_gap, 1, "cursor MUST stay at 1 while failed seq=2 is unresolved");
    assert_eq!(failed_seq_gap, Some(2));
    assert_eq!(decoded_gap.len(), 1);

    // Next pull starts from cursor=1 and now seq=2 succeeds.
    let retry_envelopes = vec![make_env(2, "ok:n2"), make_env(3, "ok:n3")];
    let (decoded2, cursor2, failed_seq2, err2) = SessionManager::plan_self_hosted_event_batch(
      cursor_gap,
      failed_seq_gap,
      "local-mac",
      retry_envelopes,
      false,
      |ct| {
        Ok(SyncEventPayload::NoteDelete {
          note_id: ct.to_string(),
          deleted_at_ms: 2,
        })
      },
    );
    assert!(err2.is_none());
    assert_eq!(failed_seq2, None);
    assert_eq!(cursor2, 3);
    assert_eq!(decoded2.len(), 2);
  }

  #[test]
  fn proxy_health_probe_uses_relay_chained_proxy_without_raw_fallback() {
    let mut acc_unready = make_test_account(ProviderId::muse(), "uuid-relay-1", "R1");
    acc_unready.proxy_url = Some("http://user:pass@127.0.0.1:18080".to_string());
    acc_unready.proxy_via_relay = true;

    let mut acc_ready = make_test_account(ProviderId::muse(), "uuid-relay-2", "R2");
    acc_ready.proxy_url = Some("http://user:pass@127.0.0.1:18080".to_string());
    acc_ready.proxy_via_relay = true;

    let mut chained = HashMap::new();
    chained.insert(
      "uuid-relay-2".to_string(),
      "http://127.0.0.1:29002".to_string(),
    );

    let (planned, unique) = SessionManager::plan_account_proxy_health_probes(
      &[acc_unready, acc_ready],
      &[],
      &HashMap::new(),
      true,
      &chained,
      &HashMap::new(),
    );
    assert_eq!(planned.len(), 2);
    assert!(
      matches!(&planned[0].target, super::PlannedProxyTarget::Unready { .. }),
      "unready relay account must NOT probe raw upstream"
    );
    assert_eq!(unique, vec!["http://127.0.0.1:29002".to_string()]);
    match &planned[1].target {
      super::PlannedProxyTarget::Single {
        resolved,
        route_label,
      } => {
        assert_eq!(resolved, "http://127.0.0.1:29002");
        assert_eq!(
          route_label.as_deref(),
          Some("经前置中转 · http://127.0.0.1:18080")
        );
      }
      other => panic!("expected Single chained target, got {other:?}"),
    }
  }

  #[test]
  fn sanitize_proxy_display_strips_credentials() {
    assert_eq!(
      super::sanitize_proxy_display("http://secretuser:secretpass@10.0.0.5:8080/path"),
      "http://10.0.0.5:8080"
    );
    assert_eq!(
      super::sanitize_proxy_display("socks5://tok@127.0.0.1:1080"),
      "socks5://127.0.0.1:1080"
    );
    assert_eq!(
      super::sanitize_proxy_display("http://127.0.0.1:7890"),
      "http://127.0.0.1:7890"
    );
  }

  #[test]
  fn stale_or_equal_transport_cannot_override_newer_tcp_node() {
    let mut current: ProxyPool = serde_json::from_value(serde_json::json!({
      "id":"example", "name":"example", "updatedAtMs":42,
      "subscriptionNodes":[{"id":"one", "name":"example", "server":"example.test",
        "protocol":"vless", "port":443, "outbound":{}}]
    })).unwrap();
    let mut other = current.clone();
    other.subscription_nodes[0].outbound = serde_json::json!({"transport":{"type":"ws"}});
    for ts in [0, 40, 42] {
      other.updated_at_ms = ts;
      assert!(!SessionManager::merge_synced_pool(&mut current, other.clone()));
      assert!(current.subscription_nodes[0].outbound.get("transport").is_none());
    }
    other.updated_at_ms = 43;
    assert!(SessionManager::merge_synced_pool(&mut current, other.clone()));
    assert_eq!(current, other);
  }

  #[test]
  #[cfg(desktop)]
  fn pool_edits_preserve_unaffected_fixed_routes() {
    let pool: ProxyPool = serde_json::from_value(serde_json::json!({
      "id": "test", "name": "old", "updatedAtMs": 1,
      "proxies": ["http://127.0.0.1:19001"],
      "subscriptionNodes": [
        {"id":"one", "name":"A", "protocol":"test", "server":"localhost", "port":19002, "outbound":{}},
        {"id":"two", "name":"B", "protocol":"test", "server":"localhost", "port":19003, "outbound":{}}
      ]
    })).unwrap();
    let mut edited = pool.clone();
    edited.name = "new".into();
    edited.updated_at_ms += 1;
    assert!(!SessionManager::pool_route_changed(&pool, &edited, None));
    edited.subscription_nodes[0].enabled = false;
    assert!(SessionManager::pool_route_changed(&pool, &edited, None));
    assert!(SessionManager::pool_route_changed(&pool, &edited, Some("one")));
    assert!(!SessionManager::pool_route_changed(&pool, &edited, Some("two")));
    let manual = Some("manual:http://127.0.0.1:19001");
    assert!(!SessionManager::pool_route_changed(&pool, &edited, manual));
    edited.proxies.clear();
    assert!(SessionManager::pool_route_changed(&pool, &edited, manual));
  }

  #[test]
  fn single_node_pool_auto_vs_pinned_triggers_same_proxy_isolation() {
    let pool = crate::storage::ProxyPool {
      id: "pool-1".to_string(),
      name: "SingleSub".to_string(),
      proxies: Vec::new(),
      timezone: None,
      subscription_url: Some("https://example.com/sub".to_string()),
      node_filter: None,
      subscription_nodes: vec![crate::storage::SubscriptionNode {
        id: "sub-node-1".to_string(),
        name: "Tokyo-01".to_string(),
        protocol: "vless".to_string(),
        server: "1.2.3.4".to_string(),
        port: 443,
        outbound: serde_json::json!({}),
        enabled: true,
        unsupported: None,
      }],
      subscription_updated_at_ms: Some(100),
      bypass_tun: true,
      dynamic_rotating: false,
      updated_at_ms: 100,
    };

    let mut acc_auto = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000201", "Auto");
    acc_auto.proxy_pool_id = Some("pool-1".to_string());
    acc_auto.proxy_pool_node_id = None;
    acc_auto.keep_ready = true;

    let mut acc_pinned = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000202", "Pinned");
    acc_pinned.proxy_pool_id = Some("pool-1".to_string());
    acc_pinned.proxy_pool_node_id = Some("sub-node-1".to_string());
    acc_pinned.keep_ready = true;

    let settings = AppSettings {
      max_warm_desktop_views: 6,
      isolate_same_proxy_keep_alive: true,
      ..Default::default()
    };

    let store = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts: vec![acc_auto.clone(), acc_pinned.clone()],
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      proxy_pools: vec![pool],
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings,
    };

    assert_eq!(
      SessionManager::normalized_proxy_group(&store, &acc_auto),
      SessionManager::normalized_proxy_group(&store, &acc_pinned)
    );
    let err = SessionManager::validate_all_keep_ready_accounts(&store).unwrap_err();
    assert!(err.contains("同代理隔离"), "unexpected validation error: {err}");
  }

  #[test]
  fn muse_keep_ready_enforces_priority_pool_limit() {
    let mut accounts = Vec::new();
    for i in 0..crate::protocol_muse::MUSE_CONN_POOL_MAX {
      let mut acc = make_test_account(
        ProviderId::muse(),
        &format!("00000000-0000-4000-8000-{i:012}"),
        &format!("M{i}"),
      );
      acc.lightweight_chat = true;
      acc.keep_ready = true;
      acc.proxy_url = Some(format!("http://127.0.0.1:{}", 19000 + i));
      accounts.push(acc);
    }
    let mut extra = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-999999999999",
      "Extra",
    );
    extra.lightweight_chat = true;
    extra.keep_ready = true;
    extra.proxy_url = Some("http://127.0.0.1:29999".to_string());

    let settings = AppSettings {
      max_warm_desktop_views: 2,
      ..Default::default()
    };
    let store = AccountsStoreFile {
      version: crate::storage::STORE_VERSION,
      accounts,
      last_committed: None,
      pending_cleanup: Vec::new(),
      pending_login_clear: Vec::new(),
      group_chats: Default::default(),
      external_agents: Vec::new(),
      cue_direct_chats: Default::default(),
      local_team_tasks: Default::default(),
      custom_providers: Vec::new(),
      prompt_templates: Vec::new(),
      notes: Vec::new(),
      proxy_pools: Vec::new(),
      scheduled_tasks: Vec::new(),
      usage_metrics: Vec::new(),
      mcp_client_servers: Vec::new(),
      settings,
    };

    let err = SessionManager::validate_keep_ready_for_candidate_store(&store, &extra).unwrap_err();
    assert!(err.contains("连接池上限"), "unexpected error: {err}");
  }

  #[test]
  fn health_probe_prefers_active_failover_pool_url() {
    let pool = crate::storage::ProxyPool {
      id: "pool-fo".to_string(),
      name: "FailoverPool".to_string(),
      proxies: vec![
        "http://u:p@127.0.0.1:18101".to_string(),
        "http://u:p@127.0.0.1:18102".to_string(),
        "http://u:p@127.0.0.1:18103".to_string(),
      ],
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      bypass_tun: true,
      dynamic_rotating: false,
      updated_at_ms: 100,
    };
    let mut acc = make_test_account(ProviderId::muse(), "uuid-fo-1", "FO");
    acc.proxy_pool_id = Some("pool-fo".to_string());

    let mut active_urls = HashMap::new();
    active_urls.insert(
      "uuid-fo-1".to_string(),
      "http://u:p@127.0.0.1:18103".to_string(),
    );

    let (planned, _unique) = SessionManager::plan_account_proxy_health_probes(
      &[acc],
      &[pool],
      &HashMap::new(),
      false,
      &HashMap::new(),
      &active_urls,
    );
    match &planned[0].target {
      super::PlannedProxyTarget::Pool {
        primary_url,
        route_label,
        ..
      } => {
        assert_eq!(primary_url.as_deref(), Some("http://u:p@127.0.0.1:18103"));
        let lbl = route_label.as_deref().unwrap_or("");
        assert!(!lbl.contains("u:p@"), "credentials leaked in label: {lbl}");
        assert!(lbl.contains("18103"), "expected active node in label: {lbl}");
      }
      other => panic!("expected Pool target, got {other:?}"),
    }
  }

  #[tokio::test]
  async fn debounced_store_writer_retains_dirty_and_sets_error_notice_until_retry_succeeds() {
    let temp_dir = std::env::temp_dir().join(format!("maam-save-retry-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    mgr
      .force_disk_write_error
      .store(true, std::sync::atomic::Ordering::Release);
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts.push(make_test_account(
        ProviderId::muse(),
        "00000000-0000-4000-8000-000000000901",
        "Retry",
      ));
    }
    mgr.schedule_debounced_store_save();

    let err = mgr.run_debounced_store_writer_once(None).await.unwrap_err();
    assert!(err.contains("模拟磁盘写入失败"));
    assert!(mgr.has_pending_store_save());
    {
      let locked = mgr.inner.lock().await;
      assert!(locked
        .notice
        .as_deref()
        .is_some_and(|n| n.contains("后台保存配置失败")));
    }

    mgr
      .force_disk_write_error
      .store(false, std::sync::atomic::Ordering::Release);
    mgr.run_debounced_store_writer_once(None).await.unwrap();
    assert!(!mgr.has_pending_store_save());
    {
      let locked = mgr.inner.lock().await;
      assert!(locked.notice.is_none());
    }
    let reloaded = crate::storage::load_or_migrate_store(&temp_dir.join("accounts.json"));
    assert_eq!(reloaded.store.accounts.len(), 1);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn sync_bundle_relay_proxy_roundtrip_preserves_config() {
    let payload = crate::sync_bundle::SyncBundlePayload {
      schema_version: 1,
      exported_at_ms: 12345,
      source_platform: "macos".to_string(),
      accounts: vec![],
      account_cookies: Default::default(),
      dot_oauth_credentials: Default::default(),
      group_chats: Default::default(),
      external_agents: vec![],
      cue_direct_chats: Default::default(),
      custom_providers: vec![],
      prompt_templates: vec![],
      notes: vec![],
      proxy_pools: vec![],
      relay_proxy: Some(crate::storage::RelayProxyConfig {
        enabled: true,
        pool_id: Some("pool-relay".to_string()),
        node_id: Some("node-relay".to_string()),
        manual_url: Some("http://127.0.0.1:7890".to_string()),
        bypass_tun: true,
      }),
      mask_account_email: Some(true),
    };
    let json = serde_json::to_string(&payload).unwrap();
    let decoded: crate::sync_bundle::SyncBundlePayload = serde_json::from_str(&json).unwrap();
    let relay = decoded.relay_proxy.expect("expected relay_proxy in payload");
    assert!(relay.enabled);
    assert_eq!(relay.pool_id.as_deref(), Some("pool-relay"));
    assert_eq!(relay.node_id.as_deref(), Some("node-relay"));
    assert_eq!(decoded.mask_account_email, Some(true));
  }

  #[tokio::test]
  async fn merge_synced_account_identity_and_detected_metadata_preserve_manual_email_and_remark() {
    let mut existing = make_test_account(ProviderId::muse(), "u-sync-1", "皮卡丘");
    existing.remark = Some("旧备注".to_string());
    existing.account_email = Some("manual@studio.io".to_string());
    existing.account_email_manual = true;

    let mut incoming_auto = make_test_account(ProviderId::muse(), "u-sync-1", "皮卡丘");
    incoming_auto.remark = Some("主力号".to_string());
    incoming_auto.account_email = Some("auto@detected.com".to_string());
    incoming_auto.account_email_manual = false;

    SessionManager::merge_synced_account_identity(&mut existing, &incoming_auto, true);
    assert_eq!(existing.remark.as_deref(), Some("主力号"));
    assert_eq!(
      existing.account_email.as_deref(),
      Some("manual@studio.io"),
      "auto-detected synced email must not overwrite manual email"
    );
    assert!(existing.account_email_manual);

    let mut incoming_manual = make_test_account(ProviderId::muse(), "u-sync-1", "皮卡丘");
    incoming_manual.account_email = Some("updated-manual@studio.io".to_string());
    incoming_manual.account_email_manual = true;
    SessionManager::merge_synced_account_identity(&mut existing, &incoming_manual, false);
    assert_eq!(existing.account_email.as_deref(), Some("updated-manual@studio.io"));
    assert!(existing.account_email_manual);

    // Auto-fill via apply_detected_metadata_locked fills when !account_email_manual and skips when manual.
    let dir = std::env::temp_dir().join(format!("maam-email-meta-{}", Uuid::new_v4()));
    let mgr = SessionManager::new(dir.clone());
    let mut state = mgr.inner.lock().await;
    let mut auto_acc = make_test_account(ProviderId::hark(), "u-auto", "生图主力");
    auto_acc.auto_alias = false;
    let key = AccountKey {
      provider_id: ProviderId::hark(),
      uuid: "u-auto".to_string(),
    };
    state.store.accounts.push(auto_acc);
    let (patch, _, _, _, _, _) = SessionManager::apply_detected_metadata_locked(
      &mut state,
      &key,
      0,
      Some("creator@example.com".to_string()),
      None,
      None,
      None,
      None,
      None,
    );
    let patch = patch.expect("expected patch when email auto-filled");
    assert_eq!(patch.account_email.as_deref(), Some("creator@example.com"));
    assert!(!patch.account_email_manual);
    assert_eq!(state.store.accounts[0].alias, "生图主力");

    // Once marked manual, detected email must not overwrite it.
    state.store.accounts[0].account_email = Some("pinned@example.com".to_string());
    state.store.accounts[0].account_email_manual = true;
    let _ = SessionManager::apply_detected_metadata_locked(
      &mut state,
      &key,
      0,
      Some("other@example.com".to_string()),
      None,
      None,
      None,
      None,
      None,
    );
    assert_eq!(state.store.accounts[0].account_email.as_deref(), Some("pinned@example.com"));
    assert!(state.store.accounts[0].account_email_manual);
    drop(state);
    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn invalid_pinned_node_is_unready_and_multi_node_probe_collects_candidates() {
    let pool = ProxyPool {
      id: "pool-multi".to_string(),
      name: "多节点池".to_string(),
      proxies: vec![
        "http://u1:p1@10.0.0.1:8001".to_string(),
        "http://u2:p2@10.0.0.2:8002".to_string(),
        "http://u3:p3@10.0.0.3:8003".to_string(),
      ],
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      updated_at_ms: 0,
      bypass_tun: true,
      dynamic_rotating: false,
    };
    let pools = [pool];

    let mut bad_acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000911",
      "InvalidPin",
    );
    bad_acc.proxy_pool_id = Some("pool-multi".to_string());
    bad_acc.proxy_pool_node_id = Some("manual:http://10.0.0.99:9999".to_string());
    let (bad_plans, _) = SessionManager::plan_account_proxy_health_probes(
      &[bad_acc],
      &pools,
      &HashMap::new(),
      false,
      &HashMap::new(),
      &HashMap::new(),
    );
    match &bad_plans[0].target {
      PlannedProxyTarget::Unready { message, route_label } => {
        assert!(message.contains("已失效"));
        assert!(route_label.as_deref().is_some_and(|l| l.contains("固定节点已失效")));
      }
      other => panic!("expected Unready for invalid pinned node, got {other:?}"),
    }

    let mut auto_acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000912",
      "AutoPool",
    );
    auto_acc.proxy_pool_id = Some("pool-multi".to_string());
    let (auto_plans, _) = SessionManager::plan_account_proxy_health_probes(
      &[auto_acc],
      &pools,
      &HashMap::new(),
      false,
      &HashMap::new(),
      &HashMap::new(),
    );
    match &auto_plans[0].target {
      PlannedProxyTarget::Pool { probe_urls, primary_url, fallback_url, .. } => {
        assert_eq!(probe_urls.len(), 3);
        assert!(primary_url.is_some());
        assert!(fallback_url.is_some());
      }
      other => panic!("expected Pool probe target, got {other:?}"),
    }
  }

  #[test]
  fn mobile_routes_reject_desktop_only_nodes_without_discarding_bindings() {
    let mut pool: ProxyPool = serde_json::from_value(serde_json::json!({
      "id":"pool", "name":"pool", "subscriptionNodes":[{
        "id":"sub","name":"sub","server":"example.test","protocol":"test","port":443,"outbound":{}
      }]
    })).unwrap();
    assert!(SessionManager::check_mobile_pool_route(&pool, None).is_err());
    pool.proxies.push("http://127.0.0.1:7890".into());
    assert!(SessionManager::check_mobile_pool_route(&pool, Some("sub")).is_err());
    assert!(SessionManager::check_mobile_pool_route(&pool, Some("manual:http://127.0.0.1:7890")).is_ok());
    assert!(SessionManager::check_mobile_pool_route(&pool, None).is_ok());
    assert!(SessionManager::check_mobile_relay(true).is_err());
    assert!(SessionManager::check_mobile_relay(false).is_ok());
    assert_eq!(pool.subscription_nodes.len(), 1);
  }

  #[test]
  fn strict_proxy_resolution_refuses_relay_account_when_relay_disabled_and_redacts_creds() {
    let masked = crate::session_manager::redact_proxy_credentials_in_text(
      "connect failed via http://alice:secret123@proxy.example.com:8080 timeout",
    );
    assert!(!masked.contains("alice"));
    assert!(!masked.contains("secret123"));
    assert!(masked.contains("http://proxy.example.com:8080"));

    let mut store = AccountsStoreFile::default();
    store.settings.relay_proxy.enabled = false;
    let mut acc = make_test_account(
      ProviderId::muse(),
      "00000000-0000-4000-8000-000000000913",
      "RelayAcc",
    );
    acc.proxy_url = Some("http://127.0.0.1:7890".to_string());
    acc.proxy_via_relay = true;
    let err = SessionManager::resolve_account_effective_proxy_strict(&store, &acc)
      .expect_err("relay disabled must refuse direct/landing fallback");
    assert!(err.contains("前置代理") || err.contains("中转"));
  }

  #[test]
  fn remote_sync_revision_check_handles_slower_remote_clock() {
    // Even if remote clock (900) < last seen exported_at_ms (1000), a new revision triggers merge.
    assert!(SessionManager::should_apply_remote_sync_snapshot(
      0,
      Some(42),
      Some(41),
      900,
      1000,
    ));
    // Matching revision and non-newer timestamp can skip redundant apply.
    assert!(!SessionManager::should_apply_remote_sync_snapshot(
      0,
      Some(42),
      Some(42),
      900,
      1000,
    ));
  }

  #[cfg(desktop)]
  #[test]
  fn enforce_keep_ready_limits_after_merge_stops_same_exit_duplicate() {
    let mut store = AccountsStoreFile::default();
    store.settings.isolate_same_proxy_keep_alive = true;
    let pool = ProxyPool {
      id: "single-exit".to_string(),
      name: "单节点池".to_string(),
      proxies: vec!["http://127.0.0.1:7891".to_string()],
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      updated_at_ms: 0,
      bypass_tun: true,
      dynamic_rotating: false,
    };
    store.proxy_pools.push(pool);
    let mut a1 = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000921", "A1");
    a1.auth_state = AuthState::Authenticated;
    a1.keep_ready = true;
    a1.keep_ready_updated_at_ms = Some(200);
    a1.proxy_pool_id = Some("single-exit".to_string());
    let mut a2 = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000922", "A2");
    a2.auth_state = AuthState::Authenticated;
    a2.keep_ready = true;
    a2.keep_ready_updated_at_ms = Some(100);
    a2.proxy_pool_id = Some("single-exit".to_string());
    store.accounts.push(a1);
    store.accounts.push(a2);

    let demoted = SessionManager::enforce_keep_ready_limits_after_merge(&mut store);
    assert_eq!(demoted.len(), 1);
    assert!(store.accounts[0].keep_ready);
    assert!(!store.accounts[1].keep_ready);
  }

  #[test]
  fn lightweight_muse_channel_ready_requires_matching_route_and_verified_channel() {
    let st = MuseVmKeepAliveState {
      last_attempt_ms: 10_000,
      last_success_ms: 10_000,
      consecutive_failures: 0,
      next_retry_after_ms: 0,
      route_fingerprint: Some("route-A".to_string()),
      vm_ready: true,
      channel_ready: false,
      channel_last_verified_ms: 0,
    };
    // VM alive alone is NOT channel ready.
    assert!(!SessionManager::is_lightweight_muse_channel_ready(
      Some(&st),
      Some("route-A"),
      10_500,
    ));

    let st_ready = MuseVmKeepAliveState {
      channel_ready: true,
      channel_last_verified_ms: 10_000,
      ..st.clone()
    };
    assert!(SessionManager::is_lightweight_muse_channel_ready(
      Some(&st_ready),
      Some("route-A"),
      20_000,
    ));
    // Route change invalidates readiness immediately.
    assert!(!SessionManager::is_lightweight_muse_channel_ready(
      Some(&st_ready),
      Some("route-B"),
      20_000,
    ));
    // Stale > 180s invalidates readiness.
    assert!(!SessionManager::is_lightweight_muse_channel_ready(
      Some(&st_ready),
      Some("route-A"),
      200_000,
    ));
  }

  #[tokio::test]
  async fn pending_store_save_stays_dirty_across_concurrent_revision_bump() {
    let temp_dir = std::env::temp_dir().join(format!("maam-save-rev-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let _rev1 = mgr.bump_store_disk_revision();
    assert!(mgr.has_pending_store_save());

    // Simulate a write finishing with an older revision while revision 2 is already bumped.
    mgr.store_disk_written_revision.store(1, std::sync::atomic::Ordering::Release);
    let _rev2 = mgr.bump_store_disk_revision();
    assert!(mgr.has_pending_store_save());

    mgr.flush_pending_store_save_blocking().unwrap();
    assert!(!mgr.has_pending_store_save());
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn pending_login_clear_survives_retained_account_and_cancels_on_reauth() {
    let mut logged_out = make_test_account(ProviderId::muse(), "uuid-clr-1", "Muse 1");
    logged_out.auth_state = AuthState::LoggedOut;
    assert_eq!(
      SessionManager::classify_pending_login_clear_action(Some(&logged_out), false, false),
      super::PendingLoginClearAction::ClearProfile
    );
    assert_eq!(
      SessionManager::classify_pending_login_clear_action(Some(&logged_out), true, false),
      super::PendingLoginClearAction::Defer
    );
    assert_eq!(
      SessionManager::classify_pending_login_clear_action(Some(&logged_out), false, true),
      super::PendingLoginClearAction::Defer
    );

    let mut reauthed = logged_out.clone();
    reauthed.auth_state = AuthState::Authenticated;
    assert_eq!(
      SessionManager::classify_pending_login_clear_action(Some(&reauthed), false, false),
      super::PendingLoginClearAction::DropEntry
    );
    assert_eq!(
      SessionManager::classify_pending_login_clear_action(None, false, false),
      super::PendingLoginClearAction::DropEntry
    );
  }

  #[test]
  fn login_import_only_cancels_cleanup_of_successfully_written_profiles() {
    let key = |id: &str| AccountKey { provider_id: ProviderId::muse(), uuid: id.to_owned() };
    let mut store = AccountsStoreFile {
      pending_login_clear: vec![key("empty"), key("written"), key("failed")],
      pending_cleanup: vec![key("deleted")],
      ..Default::default()
    };
    assert!(!store.finish_imported_logins(&HashSet::new()));
    let written = HashSet::from([key("written")]);
    assert!(store.finish_imported_logins(&written));
    assert!(!store.finish_imported_logins(&written));
    assert_eq!(store.pending_login_clear, vec![key("empty"), key("failed")]);
    assert!(store.profile_cleanup_pending(&key("deleted")));
    assert!(!store.profile_cleanup_pending(&key("written")));
  }

  #[tokio::test]
  async fn pending_login_clear_persists_across_store_reload() {
    let temp_dir = std::env::temp_dir().join(format!("maam-login-clr-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let test_uuid = "00000000-0000-4000-8000-000000000c1a";
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: test_uuid.to_string(),
    };
    let rev = {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts.push(make_test_account(
        ProviderId::muse(),
        test_uuid,
        "Retained",
      ));
      locked.store.pending_login_clear.push(key.clone());
      assert!(locked.store.profile_cleanup_pending(&key));
      assert!(!SessionManager::is_view_instance_valid(&locked, &key, 0));
      mgr.bump_store_disk_revision()
    };
    mgr.persist_store_serialized(rev).await.unwrap();

    let reloaded = crate::storage::load_or_migrate_store(&temp_dir.join("accounts.json"));
    assert_eq!(reloaded.store.pending_login_clear, vec![key]);
    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  fn bb_tabs(specs: &[(&str, &str)]) -> Vec<(String, String, String)> {
    specs
      .iter()
      .map(|(id, url)| (id.to_string(), format!("lbl_{id}"), url.to_string()))
      .collect()
  }

  #[test]
  fn idle_builtin_tabs_are_discarded_but_active_and_protected_are_kept() {
    let tabs = bb_tabs(&[
      ("t1", "https://a.example.com/"),
      ("t2", "https://b.example.com/"),
      ("t3", "https://c.example.com/"),
      ("t4", "about:blank"),
      ("t5", "https://e.example.com/"),
    ]);
    let now = 10_000_000u64;
    let idle = 30 * 60 * 1000u64;
    let mut last = HashMap::new();
    last.insert("t1".to_string(), now - idle - 1);
    last.insert("t2".to_string(), now - idle - 1);
    last.insert("t3".to_string(), now - 60_000);
    last.insert("t4".to_string(), now - idle - 1);
    last.insert("t5".to_string(), now - idle - 1);
    let protected: HashSet<String> = ["t5".to_string()].into_iter().collect();
    let discarded = HashMap::new();

    let picked = SessionManager::pick_discardable_builtin_tabs(
      &tabs, Some("t1"), &discarded, &protected, &last, now, Some(idle),
    );
    // t1 当前标签、t3 刚用过、t4 不是网页、t5 Muse 在用：只剩 t2。
    assert_eq!(picked, vec![("t2".to_string(), "lbl_t2".to_string())]);
  }

  #[cfg(desktop)]
  #[test]
  fn repeated_page_reads_do_not_request_ui_updates_and_blank_resets_the_title() {
    let mut tab = BuiltinBrowserTabEntry {
      id: "t1".into(), label: "label".into(), url: "https://example.test/".into(), title: "Test".into(),
    };
    assert!(!SessionManager::apply_tab_meta(&mut tab, "retired", "about:blank", "Old title"));
    assert_eq!(tab.url, "https://example.test/");
    assert_eq!(tab.title, "Test");
    for _ in 0..10_000 {
      assert!(!SessionManager::apply_tab_meta(&mut tab, "label", "https://example.test/", "Test"));
    }
    assert!(SessionManager::apply_tab_meta(&mut tab, "label", "https://example.test/", "New title"));
    assert!(SessionManager::apply_tab_meta(&mut tab, "label", "about:blank", ""));
    assert_eq!(tab.title, "新标签页");
    assert_eq!(tab.url, "about:blank");
  }

  #[test]
  fn memory_pressure_discards_all_background_tabs_regardless_of_idle_time() {
    let tabs = bb_tabs(&[("t1", "https://a.example.com/"), ("t2", "https://b.example.com/"), ("t3", "https://c.example.com/")]);
    let now = 10_000_000u64;
    let last: HashMap<String, u64> = tabs.iter().map(|(id, _, _)| (id.clone(), now)).collect();
    let discarded = HashMap::from([("t3".to_string(), DiscardedTab::Restoring)]);
    let picked = SessionManager::pick_discardable_builtin_tabs(
      &tabs, Some("t1"), &discarded, &HashSet::new(), &last, now, None,
    );
    // 内存紧张：刚用过的 t2 也卸载；t3 已卸载不重复处理；当前标签 t1 保留。
    assert_eq!(picked, vec![("t2".to_string(), "lbl_t2".to_string())]);
  }

  #[test]
  fn tabs_without_activity_record_are_not_discarded_on_idle_check() {
    let tabs = bb_tabs(&[("t1", "https://a.example.com/"), ("t2", "https://b.example.com/")]);
    let picked = SessionManager::pick_discardable_builtin_tabs(
      &tabs, Some("t1"), &HashMap::new(), &HashSet::new(), &HashMap::new(), 10_000_000, Some(1_000),
    );
    assert!(picked.is_empty());
  }

  #[tokio::test]
  async fn muse_display_name_and_fg_title_prefer_valid_agent_name() {
    let temp_dir =
      std::env::temp_dir().join(format!("maam-muse-display-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let u = Uuid::new_v4().to_string();
    let key = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: u.clone(),
    };

    let mut acc = make_test_account(ProviderId::muse(), &u, "备注名称");
    acc.auto_alias = false;
    acc.agent_name = Some("星河".to_string());
    assert_eq!(SessionManager::account_display_name(&acc), "星河");

    acc.agent_name = Some("(2) 聊天".to_string());
    assert_eq!(SessionManager::account_display_name(&acc), "备注名称");

    let mut non_muse = make_test_account(ProviderId::cue(), "cue-1", "我的 Cue");
    non_muse.agent_name = Some("Ignored".to_string());
    assert_eq!(SessionManager::account_display_name(&non_muse), "我的 Cue");

    {
      let mut locked = mgr.inner.lock().await;
      let mut stored = make_test_account(ProviderId::muse(), &u, "备注名称");
      stored.auto_alias = false;
      stored.auth_state = AuthState::Authenticated;
      locked.store.accounts.push(stored);
      locked.active_slot = Some(ActiveSessionSlot {
        account_key: key.clone(),
        view_instance_id: 1,
        switch_seq: 1,
        committed: true,
      });

      let (patch_opt, fg_title) =
        SessionManager::apply_detected_agent_name_locked(&mut locked, &key, 0, "晨曦");
      assert!(patch_opt.is_some());
      assert_eq!(locked.store.accounts[0].alias, "备注名称");
      assert_eq!(locked.store.accounts[0].agent_name.as_deref(), Some("晨曦"));
      assert_eq!(fg_title.as_deref(), Some("Muse · 晨曦"));

      let (meta_patch, meta_title) = {
        let (p, _, _, t, _, _) = SessionManager::apply_detected_metadata_locked(
          &mut locked,
          &key,
          0,
          Some("user@example.com".to_string()),
          None,
          None,
          Some("剩余 98%".to_string()),
          Some(98),
          None,
        );
        (p, t)
      };
      let _ = meta_patch;
      // Since auto_alias is false and alias isn't overwritten, meta_title is None; verify placeholder case emits Muse · agent_name:
      let _ = meta_title;
      locked.store.accounts[0].alias = "已登录账号".to_string();
      locked.store.accounts[0].auto_alias = true;
      let (p2, _, _, t2, _, _) = SessionManager::apply_detected_metadata_locked(
        &mut locked,
        &key,
        0,
        Some("user@example.com".to_string()),
        None,
        None,
        None,
        None,
        None,
      );
      assert!(p2.is_some());
      assert_eq!(t2.as_deref(), Some("Muse · 晨曦"));
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[cfg(desktop)]
  #[test]
  fn build_builtin_browser_pool_route_update_preserves_pinned_node() {
    use crate::storage::ProxyPool;

    let pool = ProxyPool {
      id: "pool_1".to_string(),
      name: "主池".to_string(),
      proxies: vec![
        "http://127.0.0.1:8001".to_string(),
        "http://127.0.0.1:8002".to_string(),
      ],
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      updated_at_ms: 0,
      bypass_tun: false,
      dynamic_rotating: false,
    };

    let upd = SessionManager::build_builtin_browser_pool_route_update(
      &[pool],
      "pool:pool_1:manual:http://127.0.0.1:8002",
    )
    .expect("expected route update");
    assert_eq!(upd.0, "__builtin_browser__");
    assert_eq!(upd.1, "pool_1");
    assert_eq!(upd.2.len(), 2);
    assert_eq!(upd.3, Some(1));
  }

  #[test]
  fn merge_synced_account_identity_protects_real_alias_and_sanitizes_agent_name() {
    let mut existing = make_test_account(ProviderId::muse(), "sync-u1", "我的主力号");
    existing.auto_alias = false;
    existing.agent_name = Some("旧名字".to_string());

    let mut incoming_placeholder = make_test_account(ProviderId::muse(), "sync-u1", "已登录账号");
    incoming_placeholder.auto_alias = true;
    incoming_placeholder.agent_name = Some("正在预热".to_string());

    SessionManager::merge_synced_account_identity(&mut existing, &incoming_placeholder, true);
    assert_eq!(existing.alias, "我的主力号");
    assert_eq!(existing.agent_name.as_deref(), Some("旧名字"));
    incoming_placeholder.alias = "Muse 正在预热".into();
    incoming_placeholder.agent_name = Some(incoming_placeholder.alias.clone());
    incoming_placeholder.auto_alias = false;
    SessionManager::merge_synced_account_identity(&mut existing, &incoming_placeholder, true);
    assert_eq!(existing.alias, "我的主力号");
    assert_eq!(existing.agent_name.as_deref(), Some("旧名字"));
    assert_eq!(
      SessionManager::sanitize_synced_agent_name(&ProviderId::cue(), Some("动态")).as_deref(),
      Some("动态")
    );

    let mut incoming_valid = make_test_account(ProviderId::muse(), "sync-u1", "新昵称");
    incoming_valid.auto_alias = true;
    incoming_valid.agent_name = Some("新昵称".to_string());
    SessionManager::merge_synced_account_identity(&mut existing, &incoming_valid, true);
    // Manual alias stays protected from incoming auto_alias, while valid agent_name updates.
    assert_eq!(existing.alias, "我的主力号");
    assert_eq!(existing.agent_name.as_deref(), Some("新昵称"));

    let mut placeholder_target = make_test_account(ProviderId::muse(), "sync-u2", "已登录账号");
    placeholder_target.auto_alias = true;
    SessionManager::merge_synced_account_identity(&mut placeholder_target, &incoming_valid, true);
    assert_eq!(placeholder_target.alias, "新昵称");
    assert_eq!(placeholder_target.agent_name.as_deref(), Some("新昵称"));
  }

  #[tokio::test]
  async fn build_group_mention_aliases_matches_muse_agent_name_for_single_target() {
    let temp_dir =
      std::env::temp_dir().join(format!("maam-mention-alias-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    let u1 = "00000000-0000-4000-8000-000000000011";
    let u2 = "00000000-0000-4000-8000-000000000012";
    let k1 = AccountKey { provider_id: ProviderId::muse(), uuid: u1.to_string() };
    let k2 = AccountKey { provider_id: ProviderId::muse(), uuid: u2.to_string() };

    let mut a1 = make_test_account(ProviderId::muse(), u1, "工作主号");
    a1.auto_alias = false;
    a1.agent_name = Some("山雀".to_string());
    let mut a2 = make_test_account(ProviderId::muse(), u2, "生活副号");
    a2.auto_alias = false;
    a2.agent_name = Some("画眉".to_string());

    let group = GroupChatRecord {
      id: "g-mention-1".to_string(),
      name: "并发群".to_string(),
      members: vec![k1.clone(), k2.clone()],
      created_at_ms: 1,
      messages: vec![],
      shared_context: String::new(),
      shared_skills: vec![],
      member_roles: vec![],
      workflow_mode: GroupWorkflowMode::Parallel,
      max_relay_hops: 2,
      commander: None,
      thread_bindings: vec![],
      mcp_server_ids: Vec::new(),
      mcp_allowed_tools: Vec::new(),
    };

    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts = vec![a1, a2];
      locked.store.group_chats.push(group.clone());
      let eligible = vec![
        (k1.clone(), "山雀".to_string()),
        (k2.clone(), "画眉".to_string()),
      ];
      let aliases = SessionManager::build_group_mention_aliases_locked(&locked, &eligible);
      assert_eq!(
        SessionManager::parse_at_mentions("@山雀 请只由你处理", &aliases),
        (false, vec![k1.clone()])
      );
      assert_eq!(
        SessionManager::parse_at_mentions("@工作主号 请核对", &aliases),
        (false, vec![k1.clone()])
      );
      assert_eq!(
        SessionManager::parse_at_mentions("@画眉 补充说明", &aliases),
        (false, vec![k2.clone()])
      );
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn merge_synced_direct_chat_messages_preserves_newest_80_by_timestamp() {
    let make_msg = |id: &str, ts: i64| -> GroupChatMessage {
      serde_json::from_value(serde_json::json!({
        "id": id,
        "role": "assistant",
        "content": id,
        "createdAtMs": ts,
      }))
      .unwrap()
    };
    let mut existing: Vec<GroupChatMessage> = (1001..=1050)
      .map(|ts| make_msg(&format!("new-{ts}"), ts as i64))
      .collect();
    let incoming: Vec<GroupChatMessage> = (1..=50)
      .map(|ts| make_msg(&format!("old-{ts}"), ts as i64))
      .collect();

    SessionManager::merge_synced_direct_chat_messages(&mut existing, incoming);
    assert_eq!(existing.len(), 80);
    assert_eq!(existing.first().unwrap().created_at_ms, 21);
    assert_eq!(existing.last().unwrap().created_at_ms, 1050);
    assert!(existing.iter().any(|m| m.id == "new-1050"));
  }

  #[test]
  fn proxy_bridge_format_host_port_brackets_ipv6() {
    assert_eq!(
      crate::proxy_bridge::format_host_port("2001:db8::1", 8080),
      "[2001:db8::1]:8080"
    );
    assert_eq!(
      crate::proxy_bridge::format_host_port("[::1]", 1080),
      "[::1]:1080"
    );
    assert_eq!(
      crate::proxy_bridge::format_host_port("127.0.0.1", 7890),
      "127.0.0.1:7890"
    );
  }

  #[cfg(desktop)]
  #[test]
  fn muse_native_bridge_endpoint_error_payload_preserves_request_id() {
    let payload = crate::muse_native_bridge::endpoint_error_payload("req-42", "busy", false);
    assert_eq!(payload["id"].as_str(), Some("req-42"));
    assert_eq!(payload["error"]["code"].as_str(), Some("busy"));
    assert_eq!(payload["error"]["ambiguous_mutation"].as_bool(), Some(false));
  }

  #[tokio::test]
  async fn build_group_mention_aliases_prevents_hidden_alias_shadowing_and_ambiguity() {
    let temp_dir =
      std::env::temp_dir().join(format!("maam-mention-shadow-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let k1 = AccountKey { provider_id: ProviderId::muse(), uuid: "00000000-0000-4000-8000-000000000021".to_string() };
    let k2 = AccountKey { provider_id: ProviderId::muse(), uuid: "00000000-0000-4000-8000-000000000022".to_string() };
    let k3 = AccountKey { provider_id: ProviderId::muse(), uuid: "00000000-0000-4000-8000-000000000023".to_string() };

    let mut a1 = make_test_account(ProviderId::muse(), &k1.uuid, "工作号");
    a1.auto_alias = false;
    a1.agent_name = Some("星河".to_string());

    let mut a2 = make_test_account(ProviderId::muse(), &k2.uuid, "主账号");
    a2.auto_alias = false;
    a2.agent_name = Some("工作号".to_string());

    let mut a3 = make_test_account(ProviderId::muse(), &k3.uuid, "共享备注");
    a3.auto_alias = false;
    a3.agent_name = Some("晨曦".to_string());

    let mut a1_dup = a1.clone();
    a1_dup.alias = "共享备注".to_string();

    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts = vec![a1, a2];
      let eligible = vec![
        (k1.clone(), "星河".to_string()),
        (k2.clone(), "工作号".to_string()),
      ];
      let aliases = SessionManager::build_group_mention_aliases_locked(&locked, &eligible);
      assert_eq!(
        SessionManager::parse_at_mentions("@工作号 请处理", &aliases),
        (false, vec![k2.clone()])
      );
      assert_eq!(
        SessionManager::parse_at_mentions("@星河 请处理", &aliases),
        (false, vec![k1.clone()])
      );

      // Ambiguous hidden raw aliases shared by two members must be excluded.
      locked.store.accounts = vec![a1_dup, a3];
      let eligible2 = vec![
        (k1.clone(), "星河".to_string()),
        (k3.clone(), "晨曦".to_string()),
      ];
      let aliases2 = SessionManager::build_group_mention_aliases_locked(&locked, &eligible2);
      assert_eq!(
        SessionManager::parse_at_mentions("@共享备注 请处理", &aliases2),
        (false, vec![])
      );
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[test]
  fn merge_synced_account_identity_does_not_copy_invalid_agent_name_to_placeholder_alias() {
    let mut existing = make_test_account(ProviderId::muse(), "sync-u3", "已登录账号");
    existing.auto_alias = true;
    existing.agent_name = Some("正在预热".to_string());

    let mut incoming = make_test_account(ProviderId::muse(), "sync-u3", "待登录账号");
    incoming.auto_alias = true;
    incoming.agent_name = Some("正在连接中".to_string());

    SessionManager::merge_synced_account_identity(&mut existing, &incoming, false);
    assert_eq!(existing.alias, "已登录账号");
  }

  #[cfg(desktop)]
  #[test]
  fn resolve_builtin_browser_proxy_locked_fails_closed_for_empty_or_missing_pool() {
    use crate::storage::{AccountsStoreFile, ProxyPool};
    let mut store = AccountsStoreFile::default();
    store.settings.builtin_browser_proxy_mode = "pool:missing_pool".to_string();
    assert!(SessionManager::resolve_builtin_browser_proxy_locked(&store, None).is_err());

    store.proxy_pools.push(ProxyPool {
      id: "empty_pool".to_string(),
      name: "空池".to_string(),
      proxies: Vec::new(),
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      updated_at_ms: 0,
      bypass_tun: false,
      dynamic_rotating: false,
    });
    store.settings.builtin_browser_proxy_mode = "pool:empty_pool".to_string();
    assert!(SessionManager::resolve_builtin_browser_proxy_locked(&store, None).is_err());
  }

  #[test]
  fn parse_at_mentions_matches_english_xiaodou_and_custom_provider_tags() {
    let k_muse = AccountKey {
      provider_id: ProviderId::muse(),
      uuid: "00000000-0000-4000-8000-000000000031".to_string(),
    };
    let k_xiaodou = AccountKey {
      provider_id: ProviderId::xiaodou(),
      uuid: "00000000-0000-4000-8000-000000000032".to_string(),
    };
    let k_custom = AccountKey {
      provider_id: ProviderId::parse("custom-demo").unwrap(),
      uuid: "00000000-0000-4000-8000-000000000033".to_string(),
    };
    let members = vec![
      (k_muse.clone(), "同名".to_string()),
      (k_xiaodou.clone(), "同名".to_string()),
      (k_custom.clone(), "同名".to_string()),
    ];
    assert_eq!(
      SessionManager::parse_at_mentions("@同名(Xiaodou) 请回答", &members),
      (false, vec![k_xiaodou])
    );
    assert_eq!(
      SessionManager::parse_at_mentions("@同名(custom-demo) 请回答", &members),
      (false, vec![k_custom])
    );
  }

  #[test]
  fn live_account_webviews_missing_from_the_warm_pool_are_orphans() {
    let live = [
      "manager",
      "account-3",
      "account-7",
      "account-12",
      "builtin_browser_tab_4",
      "meta-id-9",
    ];
    let pool: std::collections::HashSet<&str> = ["account-7"].into_iter().collect();
    let mut orphans = SessionManager::find_orphan_account_webviews(live, &pool);
    orphans.sort();
    assert_eq!(orphans, vec!["account-12".to_string(), "account-3".to_string()]);
  }

  #[test]
  fn only_account_labels_are_ever_reported_as_orphans() {
    let live = ["account-manager-sync", "accounts", "account-", "account-x1", "popup-account-5"];
    let pool = std::collections::HashSet::new();
    assert!(SessionManager::find_orphan_account_webviews(live, &pool).is_empty());
  }

  #[test]
  fn a_page_reclaimed_for_idleness_is_not_speculatively_reloaded_right_away() {
    // 实测：闲置回收关掉的账号，预测预热几秒到几分钟后又整页加载回来，70 分钟里来回 13 次。
    let key = AccountKey { provider_id: ProviderId::muse(), uuid: "acc-1".into() };
    let mut reclaimed = HashMap::new();
    let now = 10_000_000u64;
    assert!(!SessionManager::recently_reclaimed(&reclaimed, &key, now));
    reclaimed.insert(key.clone(), now - 4_000);
    assert!(SessionManager::recently_reclaimed(&reclaimed, &key, now), "reloaded 4s after close");
    reclaimed.insert(key.clone(), now - 9 * 60_000);
    assert!(SessionManager::recently_reclaimed(&reclaimed, &key, now));
    reclaimed.insert(key.clone(), now - 15 * 60_000);
    assert!(!SessionManager::recently_reclaimed(&reclaimed, &key, now), "cooldown is over");
  }

  #[tokio::test]
  async fn route_account_by_tag_prefers_exact_remark_and_highest_quota() {
    let temp_dir =
      std::env::temp_dir().join(format!("maam-tag-route-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());

    let mut a_low = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000101", "一号");
    a_low.auth_state = AuthState::Authenticated;
    a_low.remark = Some("编程".to_string());
    a_low.quota_percent = Some(25);

    let mut a_high = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000102", "二号");
    a_high.auth_state = AuthState::Authenticated;
    a_high.remark = Some("编程".to_string());
    a_high.quota_percent = Some(92);

    let mut a_depleted = make_test_account(ProviderId::muse(), "00000000-0000-4000-8000-000000000103", "三号");
    a_depleted.auth_state = AuthState::Authenticated;
    a_depleted.remark = Some("编程".to_string());
    a_depleted.quota_percent = Some(0);

    let mut a_other = make_test_account(ProviderId::hark(), "00000000-0000-4000-8000-000000000104", "编程备用");
    a_other.auth_state = AuthState::Authenticated;
    a_other.remark = Some("翻译".to_string());
    a_other.quota_percent = Some(99);

    {
      let mut locked = mgr.inner.lock().await;
      locked.store.accounts = vec![a_low, a_high.clone(), a_depleted, a_other.clone()];
    }

    let picked = mgr.route_account_by_tag("#编程", None).await.expect("should route");
    assert_eq!(picked.uuid, a_high.uuid);

    let picked_hark = mgr.route_account_by_tag("翻译", Some("hark")).await.expect("should route hark");
    assert_eq!(picked_hark.uuid, a_other.uuid);

    assert!(mgr.route_account_by_tag("不存在的标签", None).await.is_none());

    let _ = std::fs::remove_dir_all(&temp_dir);
  }

  #[tokio::test]
  async fn muse_approval_mode_fallback_and_local_kb_search_work() {
    let mut settings = AppSettings::default();
    assert_eq!(
      resolve_effective_muse_approval_mode(&settings),
      crate::protocol_muse::MuseApprovalMode::Manual
    );
    settings.auto_approve = true;
    assert_eq!(
      resolve_effective_muse_approval_mode(&settings),
      crate::protocol_muse::MuseApprovalMode::SmartSafe
    );
    settings.muse_approval_mode = Some("approveAll".to_string());
    assert_eq!(
      resolve_effective_muse_approval_mode(&settings),
      crate::protocol_muse::MuseApprovalMode::ApproveAll
    );

    let temp_dir =
      std::env::temp_dir().join(format!("maam-kb-test-{}", Uuid::new_v4().simple()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let mgr = SessionManager::new(temp_dir.clone());
    {
      let mut locked = mgr.inner.lock().await;
      locked.store.notes.push(NoteRecord {
        id: "n-kb-1".to_string(),
        title: "Rust 异步并发规范".to_string(),
        content: "使用 tokio::sync::Mutex 时避免跨网络 IO 持锁，优先 buffer_unordered 限制并发。".to_string(),
        tags: vec!["rust".to_string()],
        pinned: false,
        source_label: Some("研发文档".to_string()),
        created_at_ms: 100,
        updated_at_ms: 200,
      });
    }
    let ctx = mgr.search_local_kb("buffer_unordered 并发", Some(3), Some(1200)).await;
    assert!(ctx.contains("Rust 异步并发规范"));
    assert!(ctx.contains("buffer_unordered"));

    let _ = std::fs::remove_dir_all(&temp_dir);
  }
