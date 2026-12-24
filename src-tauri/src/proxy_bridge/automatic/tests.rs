use super::*;
use serde_json::json;
use std::sync::atomic::AtomicUsize;

fn route(len: usize) -> PoolRouteState {
  let urls = (0..len).map(|i| Url::parse(&format!("http://127.0.0.1:{}", 18000 + i)).unwrap()).collect();
  let mut state = PoolRouteState::new("account", "pool", urls, None, false);
  state.pinned_index = 0;
  state.set_selection(Some(Plan {
    target: "https://provider.invalid/".into(),
    keys: (0..len).map(|i| format!("{i:064x}")).collect(),
  }));
  state
}

#[test]
fn only_the_provider_probe_can_confirm_reachability() {
  let target = "https://provider.invalid/entry";
  let mut probe = ProxyTestResult {
    ok: true, latency_ms: 1, status_code: Some(204), used_proxy: true,
    target_host: "other.invalid".into(), target_blocked: false, message: String::new(),
    exit_ip: None, exit_location: None, route_label: None,
  };
  assert_eq!(Outcome::from_probe(target, &probe), None);
  probe.status_code = Some(200);
  assert_eq!(Outcome::from_probe(target, &probe), None);
  probe.target_host = "provider.invalid".into();
  assert_eq!(Outcome::from_probe(target, &probe), Some(Outcome::Reachable(1)));
  probe.used_proxy = false;
  assert_eq!(Outcome::from_probe(target, &probe), None);
  probe.used_proxy = true;
  probe.ok = false;
  probe.status_code = Some(429);
  probe.target_blocked = true;
  assert_eq!(Outcome::from_probe(target, &probe), Some(Outcome::Restricted));
}

#[test]
fn prefer_reachability_then_stability_then_latency_across_restart() {
  let mut state = route(5);
  let revision = state.route_revision;
  state.observe(revision, 1, 0, Outcome::Failed, 1);
  state.observe(revision, 2, 0, Outcome::Reachable(1), 2);
  state.observe(revision, 1, 1, Outcome::Restricted, 2);
  state.observe(revision, 1, 2, Outcome::Reachable(200), 2);
  state.observe(revision, 1, 3, Outcome::Reachable(120), 2);
  assert_eq!(state.pinned_index, 3);
  assert_eq!(state.candidate_indices(), vec![3, 2, 0, 4, 1]);

  let s = state.selection.unwrap();
  let entries: HashMap<_, _> = s.plan.keys.iter().cloned().zip(s.history).collect();
  let encoded = serde_json::to_vec(&entries).unwrap();
  let mut cache = Cache { nodes: serde_json::from_slice(&encoded).unwrap(), ..Default::default() };
  cache.prune(3);
  let restored = s.plan.keys.iter().map(|k| cache.nodes.get(k).cloned().unwrap_or_default()).collect();
  let next = Selection::new(s.plan, restored, 0, 3);
  assert_eq!(next.order[0], 3);
  assert!(next.started, "a cached choice should not wait for initial probes");
  cache.prune(2 + HISTORY_MS);
  assert!(cache.nodes.is_empty());
  assert_eq!(History(vec![(100, Outcome::Reachable(5))]).rank(99), History::default().rank(99));
}

#[test]
fn healthy_sessions_and_single_restrictions_do_not_move() {
  let mut state = route(3);
  let revision = state.route_revision;
  state.observe(revision, 1, 0, Outcome::Reachable(400), 1);
  state.selection_started();
  state.mark_success(revision, 0);
  state.observe(revision, 1, 1, Outcome::Reachable(3), 2);
  state.observe(revision, 2, 0, Outcome::Restricted, 3);
  assert_eq!(state.pinned_index, 0);
  assert_eq!(state.last_active_url.as_ref(), state.proxies.first());
  state.observe(revision, 3, 0, Outcome::Reachable(500), 4);
  state.observe(revision, 4, 0, Outcome::Failed, 5);
  assert_eq!(state.pinned_index, 0);
  state.observe(revision, 5, 0, Outcome::Failed, 6);
  assert_eq!(state.pinned_index, 1);
  assert!(state.selection.as_ref().unwrap().failover);
  assert!(state.cooldown_until.iter().all(Option::is_none));
  state.mark_success(revision, 0);
  state.observe(revision, 6, 0, Outcome::Reachable(1), 7);
  assert_eq!(state.pinned_index, 1);
}

#[test]
fn restrictions_never_exhaust_a_pool_and_transport_failover_respects_rank() {
  let mut state = route(3);
  let revision = state.route_revision;
  state.selection_started();
  for i in 0..3 {
    state.observe(revision, 1, i, Outcome::Restricted, 1);
    state.observe(revision, 2, i, Outcome::Restricted, 2);
  }
  assert_eq!(state.candidate_indices().len(), 3);
  assert_eq!(state.pinned_index, 0);
  state.observe(revision, 3, 0, Outcome::Reachable(100), 3);
  state.observe(revision, 3, 2, Outcome::Reachable(10), 3);
  state.mark_failure(revision, 0);
  state.mark_success(revision, 2);
  assert_eq!(state.pinned_index, 0);
  state.mark_failure(revision, 0);
  assert_eq!(state.pinned_index, 2);
  for i in [2, 1] {
    state.mark_immediate_cooldown(state.route_revision, i);
  }
  assert!(state.candidate_indices().is_empty(), "exhausted pool must fail closed");
}

#[test]
fn edited_route_and_out_of_order_results_cannot_rewrite_history() {
  let mut state = route(2);
  let revision = state.route_revision;
  let plan = state.selection.as_ref().unwrap().plan.clone();
  let urls = state.proxies.clone();
  state.update_proxies(Some("account"), "pool", urls.clone(), Some(Some(1)), false);
  state.set_selection(Some(plan.clone()));
  assert!(state.selection.is_none());
  assert_eq!(state.candidate_indices(), vec![1]);
  state.update_proxies(Some("account"), "pool", urls.clone(), Some(None), true);
  state.set_selection(Some(plan.clone()));
  assert!(state.selection.is_none());
  assert_ne!(state.candidate_indices()[0], state.candidate_indices()[0]);
  state.update_proxies(Some("account"), "pool", urls, Some(None), false);
  state.set_selection(Some(plan));
  state.observe(revision, 1, 1, Outcome::Reachable(7), 1);
  let current = state.route_revision;
  state.observe(current, 3, 1, Outcome::Reachable(9), 2);
  state.observe(current, 2, 1, Outcome::Failed, 3);
  assert_eq!(state.selection.as_ref().unwrap().history[1].0, vec![(2, Outcome::Reachable(9))]);
}

#[test]
fn manual_recheck_owns_the_route_while_an_older_background_probe_finishes() {
  let mut state = route(2);
  state.selection_started();
  let rev = state.route_revision;
  let s = state.selection.as_mut().unwrap();
  let background = s.reserve(0, false).unwrap();
  let manual = s.reserve(0, true).unwrap();
  assert!(s.reserve(0, false).is_none());
  state.observe(rev, background, 0, Outcome::Failed, 100);
  state.observe(rev, manual, 0, Outcome::Reachable(90), 101);
  let selection = state.selection.as_ref().unwrap();
  assert_eq!(selection.failures, 0);
  assert_eq!(selection.history[0].0, vec![(101, Outcome::Reachable(90))]);
}

#[test]
fn provider_health_checks_use_canonical_active_proxy_and_fail_closed_when_pool_is_missing() {
  use crate::session_manager::{PlannedProxyTarget, SessionManager};
  let account: AccountRecord = serde_json::from_value(json!({
    "uuid":"test", "providerId":"muse", "alias":"fixture", "createdAtMs":1, "proxyPoolId":"pool"
  })).unwrap();
  let pool: ProxyPool = serde_json::from_value(json!({
    "id":"pool", "name":"test", "updatedAtMs":1,
    "proxies":["http://127.0.0.1:18001","http://127.0.0.1:18002"]
  })).unwrap();
  let active = 1 - super::super::hash_pool_node_index(&account.uuid, 2);
  let live = HashMap::from([(account.uuid.clone(), format!("{}/", pool.proxies[active]))]);
  let plan = |pools: &[ProxyPool]| SessionManager::plan_account_proxy_health_probes(
    std::slice::from_ref(&account), pools, &HashMap::new(), false, &HashMap::new(), &live,
  );
  let (_, probes) = plan(std::slice::from_ref(&pool));
  assert_eq!(probes, vec![pool.proxies[active].clone()]);
  let (missing, probes) = plan(&[]);
  assert!(probes.is_empty());
  assert!(matches!(missing[0].target, PlannedProxyTarget::Unready { .. }));
}

#[test]
fn cache_scope_tracks_pool_account_provider_and_session_but_ignores_sidecar_ports() {
  let mut account: AccountRecord = serde_json::from_value(json!({
    "uuid":"synthetic-account", "providerId":"muse", "alias":"fixture", "createdAtMs":1,
    "proxyPoolId":"synthetic-pool"
  })).unwrap();
  let mut pool: ProxyPool = serde_json::from_value(json!({
    "id":"synthetic-pool", "name":"test", "updatedAtMs":1
  })).unwrap();
  let mut candidates = vec![
    ("manual:http://manual.invalid:1234".into(), "mock".into(), Url::parse("http://manual.invalid:1234").unwrap()),
    ("sb_abcd".into(), "fixture".into(), Url::parse("http://127.0.0.1:1234").unwrap()),
  ];
  let initial = Plan::for_account(&account, &pool, &candidates).unwrap();
  assert!(initial.keys.iter().all(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())));
  candidates[1].2.set_port(Some(4321)).unwrap();
  assert_eq!(Plan::for_account(&account, &pool, &candidates).unwrap(), initial);
  for field in ["uuid", "providerId", "proxySessionNonce"] {
    let mut changed = serde_json::to_value(&account).unwrap();
    changed[field] = json!(if field == "providerId" { "cue" } else { "different" });
    let other = serde_json::from_value(changed).unwrap();
    assert_ne!(Plan::for_account(&other, &pool, &candidates).unwrap().keys, initial.keys);
  }
  pool.updated_at_ms += 1;
  assert_ne!(Plan::for_account(&account, &pool, &candidates).unwrap().keys, initial.keys);
  pool.dynamic_rotating = true;
  assert!(Plan::for_account(&account, &pool, &candidates).is_none());
  pool.dynamic_rotating = false;
  account.proxy_pool_node_id = Some(candidates[1].0.clone());
  assert!(Plan::for_account(&account, &pool, &candidates).is_none());
}

#[tokio::test]
async fn mobile_webviews_get_only_loopback_http_or_an_explicit_error() {
  use crate::platform::resolve_mobile_proxy_for_webview;
  for raw in ["http://remote.invalid:80", "socks5://remote.invalid:1080"] {
    let upstream = Url::parse(raw).unwrap();
    let proxy = resolve_mobile_proxy_for_webview(Some(&upstream)).unwrap().unwrap();
    assert!(proxy.starts_with("http://127.0.0.1:"));
    assert_eq!(resolve_mobile_proxy_for_webview(Some(&upstream)).unwrap(), Some(proxy));
  }
  let pool_listener = Url::parse("http://127.0.0.1:19405").unwrap();
  assert_eq!(resolve_mobile_proxy_for_webview(Some(&pool_listener)).unwrap().as_deref(),
    Some("http://127.0.0.1:19405"));
  let invalid = Url::parse("ftp://remote.invalid:1234").unwrap();
  assert!(resolve_mobile_proxy_for_webview(Some(&invalid)).is_err());
  assert!(resolve_mobile_proxy_for_webview(None).unwrap().is_none());
}

#[tokio::test]
async fn failover_only_changes_new_connections_and_never_replays_active_streams() {
  use super::super::{handle_pool_client, read_http_head};
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  use tokio::net::{TcpListener, TcpStream};

  async fn synthetic_upstream(marker: u8) -> Url {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}", server.local_addr().unwrap())).unwrap();
    tokio::spawn(async move {
      let (mut tunnel, _) = server.accept().await.unwrap();
      read_http_head(&mut tunnel).await.unwrap();
      tunnel.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
      while tunnel.read_u8().await.is_ok() {
        tunnel.write_u8(marker).await.unwrap();
      }
    });
    url
  }

  async fn connect(listener: &TcpListener, state: Arc<RwLock<PoolRouteState>>) -> TcpStream {
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
    let (bridge, _) = listener.accept().await.unwrap();
    tokio::spawn(handle_pool_client(bridge, state));
    client.write_all(b"CONNECT 127.0.0.1:1 HTTP/1.1\r\nHost: 127.0.0.1:1\r\n\r\n").await.unwrap();
    let (head, _) = read_http_head(&mut client).await.unwrap();
    assert!(head.starts_with(b"HTTP/1.1 200"));
    client
  }

  tokio::time::timeout(Duration::from_secs(3), async {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut route = route(2);
    route.listener_url = Some(Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
    route.proxies = vec![synthetic_upstream(1).await, synthetic_upstream(2).await];
    let rev = route.route_revision;
    route.observe(rev, 1, 0, Outcome::Reachable(70), now_ms());
    route.selection_started();
    route.observe(rev, 1, 1, Outcome::Reachable(3), now_ms());
    let state = Arc::new(RwLock::new(route));
    let mut first = connect(&listener, Arc::clone(&state)).await;
    first.write_u8(10).await.unwrap();
    assert_eq!(first.read_u8().await.unwrap(), 1);
    {
      let mut guard = state.write().await;
      guard.observe(rev, 2, 0, Outcome::Restricted, now_ms());
      guard.observe(rev, 3, 0, Outcome::Restricted, now_ms());
    }
    let mut second = connect(&listener, state).await;
    second.write_u8(20).await.unwrap();
    assert_eq!(second.read_u8().await.unwrap(), 2);
    first.write_u8(30).await.unwrap();
    assert_eq!(first.read_u8().await.unwrap(), 1);
  }).await.unwrap();
}

#[tokio::test]
async fn cold_connects_share_bounded_sampling_and_do_not_wait_for_a_slow_pool() {
  let state = Arc::new(RwLock::new(route(100)));
  let calls = Arc::new(AtomicUsize::new(0));
  let slow = Arc::new(tokio::sync::Notify::new());
  let probe = {
    let calls = Arc::clone(&calls);
    let slow = Arc::clone(&slow);
    move |_target: String, url: Url| {
      calls.fetch_add(1, Ordering::Relaxed);
      let slow = Arc::clone(&slow);
      async move {
        match url.port() {
          Some(18000) => Some(Outcome::Restricted),
          Some(18001) => Some(Outcome::Reachable(10)),
          _ => { slow.notified().await; Some(Outcome::Reachable(1)) }
        }
      }
    }
  };
  tokio::time::timeout(Duration::from_secs(2), async {
    tokio::join!(prepare_with(&state, probe.clone()), prepare_with(&state, probe));
  }).await.unwrap();
  assert_eq!(calls.load(Ordering::Relaxed), SAMPLE_SIZE);
  {
    let mut guard = state.write().await;
    assert_eq!(guard.pinned_index, 1);
    guard.selection_started();
  }
  slow.notify_one();
  tokio::time::timeout(Duration::from_secs(2), async {
    while state.read().await.selection.as_ref().unwrap().in_flight.is_some() {
      tokio::time::sleep(Duration::from_millis(5)).await;
    }
  }).await.unwrap();
  let guard = state.read().await;
  assert_eq!(guard.selection.as_ref().unwrap().order[0], 2);
  assert_eq!(guard.pinned_index, 1, "late fast result is for a future selection only");
}

#[test]
fn rebuilding_started_route_keeps_healthy_pinned_node() {
  let mut state = route(3);
  let old_plan = state.selection.as_ref().unwrap().plan.clone();
  // Mark node 1 healthy and fast, node 0 healthy and slower, then pin node 0 as started.
  state.selection_started();
  let rev = state.route_revision;
  let seq0 = state.selection.as_mut().unwrap().reserve(0, false).unwrap();
  let seq1 = state.selection.as_mut().unwrap().reserve(1, false).unwrap();
  state.observe(rev, seq0, 0, Outcome::Reachable(80), now_ms());
  state.observe(rev, seq1, 1, Outcome::Reachable(10), now_ms());
  assert_eq!(state.pinned_index, 0);

  // Simulate sidecar port rotation (same node keys, new local URLs).
  let rotated: Vec<Url> = (0..3)
    .map(|i| Url::parse(&format!("http://127.0.0.1:{}", 19000 + i)).unwrap())
    .collect();
  state.update_proxies(Some("account"), "pool", rotated, Some(None), false);
  state.set_selection(Some(old_plan));
  assert_eq!(state.pinned_index, 0, "healthy started node must not move to a faster node");
}
