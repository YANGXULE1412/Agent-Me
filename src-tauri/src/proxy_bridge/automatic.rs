//! Provider-specific selection for account pools. Transport and HTTPS-204 checks
//! are deliberately outside this history: neither proves that the site works.
use super::{PoolRouteState, POOL_FAIL_THRESHOLD};
use crate::platform::{self, ProxyTestResult};
use crate::storage::{now_ms, AccountRecord, ProxyPool};
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{watch, RwLock, Semaphore};
use url::Url;

#[cfg(test)]
mod tests;

const HISTORY_MS: u64 = 30 * 60_000;
const MAX_NODES: usize = 1024;
const MAX_SAMPLES: usize = 8;
const FIRST_WAIT: Duration = Duration::from_millis(400);
const REFRESH: Duration = Duration::from_secs(120);
const RETRY: Duration = Duration::from_secs(10);
const SAMPLE_SIZE: usize = 3;
// Also bound concurrent provider checks across accounts and provider groups.
pub(crate) static PROBE_SLOTS: Semaphore = Semaphore::const_new(4);
pub(crate) static BATCH_SLOTS: Semaphore = Semaphore::const_new(2);
static PROBE_SEQ: AtomicU64 = AtomicU64::new(1);
pub(crate) static ROUTE_CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
  target: String,
  keys: Vec<String>,
}

impl Plan {
  pub(crate) fn for_account(
    account: &AccountRecord,
    pool: &ProxyPool,
    candidates: &[(String, String, Url)],
  ) -> Option<Self> {
    if candidates.len() < 2 || pool.dynamic_rotating
      || account.proxy_pool_node_id.as_deref().is_some_and(|id| !id.trim().is_empty())
      || candidates.iter().any(|(_, _, url)| platform::proxy_url_has_rand_template(url.as_str()))
    {
      return None;
    }
    let target = crate::providers::resolve_provider(&account.provider_id)?.info.entry_url;
    let url = Url::parse(&target).ok()?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str().is_none()
      || !url.username().is_empty() || url.password().is_some()
    {
      return None;
    }
    // Never persist URLs, node names, credentials, account identifiers, or the
    // sidecar's temporary local port. A subscription ID survives a restart.
    let scope = (
      &account.uuid, account.created_at_ms, account.provider_id.as_str(), &target, &account.proxy_session_nonce,
      &pool.id, pool.updated_at_ms, pool.subscription_updated_at_ms, pool.bypass_tun,
    );
    let keys = candidates.iter().map(|(id, _, url)| {
      let endpoint = id.starts_with("manual:").then_some(url.as_str());
      let identity = serde_json::to_vec(&(&scope, id, endpoint)).ok()?;
      Some(crate::sync_bundle::sha256_hex_bytes(&identity))
    }).collect::<Option<Vec<_>>>()?;
    Some(Self { target, keys })
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Outcome {
  Reachable(u64),
  Restricted,
  Failed,
}

impl Outcome {
  fn from_probe(target: &str, probe: &ProxyTestResult) -> Option<Self> {
    if !probe.used_proxy || Url::parse(target).ok()?.host_str()? != probe.target_host
      || probe.status_code == Some(204)
    {
      return None;
    }
    if probe.target_blocked {
      Some(Self::Restricted)
    } else if probe.ok {
      Some(Self::Reachable(probe.latency_ms.max(1)))
    } else {
      Some(Self::Failed)
    }
  }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct History(Vec<(u64, Outcome)>);

impl History {
  fn trim(&mut self, now: u64) {
    self.0.retain(|(at, _)| *at <= now && now - at < HISTORY_MS);
    self.0.drain(..self.0.len().saturating_sub(MAX_SAMPLES));
  }

  fn add(&mut self, now: u64, outcome: Outcome) {
    self.0.push((now, outcome));
    self.trim(now);
  }

  // Current reachability, then success rate, then mean provider latency.
  fn rank(&self, now: u64) -> (u8, Reverse<u64>, u64) {
    let mut status = 1;
    let (mut total, mut successes, mut latency) = (0u64, 0u64, 0u64);
    for &(at, outcome) in &self.0 {
      if at > now || now - at >= HISTORY_MS {
        continue;
      }
      total += 1;
      status = match outcome {
        Outcome::Reachable(ms) => {
          successes += 1;
          latency = latency.saturating_add(ms);
          0
        }
        Outcome::Restricted => 2,
        Outcome::Failed => 3,
      };
    }
    (status, Reverse(successes * 1000 / total.max(1)), latency / successes.max(1))
  }
}

#[derive(Default)]
struct Cache {
  path: Option<PathBuf>,
  nodes: HashMap<String, History>,
  pending: bool,
}

impl Cache {
  fn prune(&mut self, now: u64) {
    self.nodes.retain(|key, history| {
      history.trim(now);
      !history.0.is_empty() && key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
    });
    if self.nodes.len() > MAX_NODES {
      let mut keys: Vec<_> = self.nodes.iter()
        .map(|(key, hist)| (hist.0.last().unwrap().0, key.clone())).collect();
      keys.sort_unstable();
      for (_, key) in keys.into_iter().take(self.nodes.len() - MAX_NODES) {
        self.nodes.remove(&key);
      }
    }
  }
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

#[cfg(not(test))]
pub(crate) fn initialize(dir: &std::path::Path) {
  CACHE.get_or_init(|| {
    let path = dir.join("provider-route-health-v1.json");
    let nodes = std::fs::metadata(&path).ok().filter(|m| m.len() <= 1_048_576)
      .and_then(|_| std::fs::read(&path).ok())
      .and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut cache = Cache { path: Some(path), nodes, pending: false };
    cache.prune(now_ms());
    Mutex::new(cache)
  });
}

fn save_sample(key: &str, history: &History) {
  let Some(cache) = CACHE.get() else { return };
  let mut locked = cache.lock().unwrap_or_else(|e| e.into_inner());
  locked.nodes.insert(key.to_owned(), history.clone());
  if locked.pending {
    return;
  }
  locked.pending = true;
  tauri::async_runtime::spawn(async move {
    tokio::time::sleep(Duration::from_millis(250)).await;
    tauri::async_runtime::spawn_blocking(move || {
      static WRITER: Mutex<()> = Mutex::new(());
      let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
      let (path, bytes) = {
        let mut locked = cache.lock().unwrap_or_else(|e| e.into_inner());
        locked.pending = false;
        locked.prune(now_ms());
        (locked.path.clone(), serde_json::to_vec(&locked.nodes))
      };
      if let (Some(path), Ok(bytes)) = (path, bytes) {
        let temp = path.with_extension("tmp");
        if std::fs::write(&temp, bytes).and_then(|_| std::fs::rename(&temp, path)).is_err() {
          crate::applog!("[proxy] could not persist provider health cache");
        }
      }
    });
  });
}

#[derive(Clone, Debug)]
pub(super) struct Selection {
  plan: Plan,
  history: Vec<History>,
  pub(super) order: Vec<usize>,
  pub(super) failover: bool,
  started: bool,
  last_probe: Vec<u64>,
  manual: Option<(u64, Instant)>,
  failures: u8,
  next_probe: Instant,
  in_flight: Option<watch::Sender<bool>>,
  cursor: usize,
}

impl Selection {
  fn new(plan: Plan, history: Vec<History>, start: usize, now: u64) -> Self {
    let len = history.len();
    let mut selection = Self {
      plan, history, order: (0..len).map(|offset| (start + offset) % len).collect(),
      failover: false, started: false, last_probe: vec![0; len], manual: None, failures: 0,
      next_probe: Instant::now(), in_flight: None, cursor: 0,
    };
    selection.rank(now);
    selection.started = selection.history[selection.order[0]].rank(now).0 == 0;
    selection
  }

  fn rank(&mut self, now: u64) {
    self.order.sort_by_cached_key(|&i| self.history[i].rank(now));
  }

  pub(super) fn is_started(&self) -> bool {
    self.started
  }

  fn record(&mut self, idx: usize, result: Outcome, now: u64) {
    self.history[idx].add(now, result);
    save_sample(&self.plan.keys[idx], &self.history[idx]);
    self.rank(now);
  }

  fn manual_pending(&self) -> bool {
    self.manual.is_some_and(|(_, until)| until > Instant::now())
  }

  fn reserve(&mut self, idx: usize, manual: bool) -> Option<u64> {
    if !manual && (self.manual_pending() || self.in_flight.is_some()) {
      return None;
    }
    let seq = PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
    // A newer dispatch supersedes earlier results even if it has yet to finish.
    self.last_probe[idx] = seq - 1;
    if manual {
      self.manual = Some((seq, Instant::now() + Duration::from_secs(30)));
    }
    Some(seq)
  }

  pub(super) fn transport_failed(&mut self, idx: usize) {
    self.record(idx, Outcome::Failed, now_ms());
  }
}

impl PoolRouteState {
  pub(super) fn set_selection(&mut self, plan: Option<Plan>) {
    if self.selection.as_ref().map(|s| &s.plan) == plan.as_ref() {
      return;
    }
    self.route_revision = self.route_revision.wrapping_add(1);
    // Rebuilding a route that is already carrying traffic (new local ports,
    // the same node set) must not move a healthy session to a slightly faster node.
    let keep_current = std::mem::take(&mut self.keep_pinned)
      || self.selection.as_ref().is_some_and(|s| s.started);
    self.selection = None;
    let Some(plan) = plan else { return };
    let len = self.proxies.len();
    if self.manual_pinned || self.dynamic_rotating || len < 2 || plan.keys.len() != len {
      return;
    }
    let history = {
      let cache = CACHE.get().map(|c| c.lock().unwrap_or_else(|e| e.into_inner()));
      plan.keys.iter().map(|key| {
        cache.as_ref().and_then(|c| c.nodes.get(key)).cloned().unwrap_or_default()
      }).collect()
    };
    self.last_active_url = None;
    let now = now_ms();
    let mut selection = Selection::new(plan, history, self.pinned_index, now);
    let next = if keep_current && self.pinned_index < len
      && selection.history[self.pinned_index].rank(now).0 == 0
    {
      selection.started = true;
      self.pinned_index
    } else {
      selection.order[0]
    };
    if self.pinned_index != next {
      ROUTE_CHANGED.notify_one();
    }
    self.pinned_index = next;
    self.selection = Some(selection);
  }

  pub(super) fn selection_started(&mut self) {
    if let Some(selection) = self.selection.as_mut() {
      if !selection.started {
        ROUTE_CHANGED.notify_one();
      }
      selection.started = true;
    }
  }

  pub(super) fn auto_switched(&mut self) {
    if let Some(s) = self.selection.as_mut() {
      s.started = true;
      s.failover = true;
      s.failures = 0;
      s.manual = None;
      s.next_probe = Instant::now() + RETRY;
      s.in_flight = None;
      // In-flight CONNECTs and probes belong to the previous candidate.
      self.route_revision = self.route_revision.wrapping_add(1);
      self.last_active_url = None;
      // The listener port stays stable. Drop only the client's cache entry so
      // subsequent requests reconnect; existing clones and streams stay alive.
      crate::protocol_client::evict_protocol_http_client(self.listener_url.as_ref());
      ROUTE_CHANGED.notify_one();
    }
  }

  fn observe(&mut self, revision: u64, seq: u64, idx: usize, result: Outcome, now: u64) {
    if revision != self.route_revision || idx >= self.proxies.len() {
      return;
    }
    let Some(s) = self.selection.as_mut() else { return };
    if seq <= s.last_probe[idx] { return; }
    s.last_probe[idx] = seq;
    s.record(idx, result, now);
    if matches!(result, Outcome::Reachable(_)) {
      self.cooldown_until[idx] = None;
      self.fail_counts[idx] = 0;
    }
    if idx == self.pinned_index {
      s.failures = if matches!(result, Outcome::Reachable(_)) {
        0
      } else {
        s.failures.saturating_add(1)
      };
      s.next_probe = Instant::now() + if s.failures == 0 { REFRESH } else { RETRY };
    }
    if !s.started {
      // Only choose among completed successes while the first connection waits.
      if s.history[s.order[0]].rank(now).0 == 0 {
        self.pinned_index = s.order[0];
        s.failures = 0;
        s.next_probe = Instant::now() + REFRESH;
      }
    } else if s.failures >= POOL_FAIL_THRESHOLD {
      // A restriction is scoped to this provider; never cool the whole pool.
      if let Some(&better) = s.order.iter().find(|&&i| i != self.pinned_index
        && self.cooldown_until[i].is_none() && s.history[i].rank(now).0 == 0)
      {
        self.pinned_index = better;
        self.auto_switched();
      }
    }
  }
}

// Manual/scheduled provider tests can also update the same live route. Capture
// its identity before dispatch so an A -> B -> A edit cannot replay old data.
pub(crate) struct Ticket {
  state: Arc<RwLock<PoolRouteState>>,
  revision: u64,
  seq: u64,
  idx: usize,
}

impl Ticket {
  pub(crate) fn capture(account: &str, target: &str, proxy: &str, manual: bool) -> Option<Self> {
    let state = Arc::clone(&super::POOL_ACCOUNT_MAP.get()?.lock().ok()?.get(account)?.1);
    let mut guard = state.try_write().ok()?;
    let idx = guard.pinned_index;
    if guard.selection.as_ref()?.plan.target != target || guard.proxies.get(idx)? != &Url::parse(proxy).ok()? {
      return None;
    }
    let revision = guard.route_revision;
    let seq = guard.selection.as_mut()?.reserve(idx, manual)?;
    drop(guard);
    Some(Self { state, revision, seq, idx })
  }

  pub(crate) async fn finish(self, result: Option<&ProxyTestResult>) {
    let mut guard = self.state.write().await;
    if guard.route_revision != self.revision || guard.pinned_index != self.idx { return; }
    let Some(selection) = &mut guard.selection else { return };
    if selection.manual.is_some_and(|(seq, _)| seq == self.seq) {
      selection.manual = None;
    }
    let outcome = match result {
      None => Outcome::Failed,
      Some(probe) => match Outcome::from_probe(&selection.plan.target, probe) {
        Some(outcome) => outcome,
        None => return,
      },
    };
    guard.observe(self.revision, self.seq, self.idx, outcome, now_ms());
  }
}

// Called on actual pool traffic, after reading the request and before CONNECT.
// No app-startup task waits for a pool sweep, and parallel CONNECTs share a job.
pub(super) async fn prepare(state: &Arc<RwLock<PoolRouteState>>) {
  prepare_with(state, |target, url| async move {
    match platform::test_account_proxy(&target, &platform::format_account_proxy(&url)).await {
      Ok(probe) => Outcome::from_probe(&target, &probe),
      Err(_) => Some(Outcome::Failed),
    }
  }).await;
}

async fn prepare_with<F, Fut>(state: &Arc<RwLock<PoolRouteState>>, probe: F)
where
  F: Fn(String, Url) -> Fut + Send + Sync + 'static,
  Fut: std::future::Future<Output = Option<Outcome>> + Send + 'static,
{
  let wait = {
    let mut guard = state.write().await;
    let revision = guard.route_revision;
    let active = guard.pinned_index;
    let Some(s) = guard.selection.as_mut() else { return };
    if s.manual_pending() {
      return;
    }
    if let Some(tx) = &s.in_flight {
      (!s.started).then(|| tx.subscribe())
    } else if s.started && Instant::now() < s.next_probe {
      None
    } else {
      let target = s.plan.target.clone();
      let seq = PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
      let (tx, rx) = watch::channel(false);
      s.in_flight = Some(tx);
      s.next_probe = Instant::now() + RETRY;
      let wait = (!s.started).then_some(rx);
      let mut indices = vec![active];
      if !s.started || s.failures > 0 {
        for _ in 0..s.order.len() {
          let idx = s.order[s.cursor % s.order.len()];
          s.cursor = s.cursor.wrapping_add(1);
          if idx != active {
            indices.push(idx);
          }
          if indices.len() >= SAMPLE_SIZE { break; }
        }
      }
      for &i in &indices {
        s.last_probe[i] = seq - 1;
      }
      let mut candidates: Vec<_> = indices.into_iter()
        .filter(|&i| guard.cooldown_until[i].is_none())
        .map(|i| (i, guard.proxies[i].clone())).collect();
      if candidates.is_empty() {
        if let Some(recovery_idx) = guard.earliest_cooldown_index() {
          if let Some(s) = guard.selection.as_mut() {
            if recovery_idx < s.last_probe.len() {
              s.last_probe[recovery_idx] = seq - 1;
            }
          }
          candidates.push((recovery_idx, guard.proxies[recovery_idx].clone()));
        }
      }
      let state = Arc::clone(state);
      tauri::async_runtime::spawn(async move {
        let mut probes = stream::iter(candidates).map(|(i, url)| {
          let target = target.clone();
          let state = Arc::clone(&state);
          let probe = &probe;
          async move {
            let _slot = PROBE_SLOTS.acquire().await.ok()?;
            if state.read().await.route_revision != revision { return None; }
            let outcome = tokio::time::timeout(Duration::from_secs(6), probe(target, url))
              .await.unwrap_or(Some(Outcome::Failed))?;
            Some((i, outcome))
          }
        }).buffer_unordered(SAMPLE_SIZE);
        while let Some(result) = probes.next().await {
          let mut guard = state.write().await;
          if guard.route_revision != revision { return; }
          if let Some((idx, outcome)) = result {
            guard.observe(revision, seq, idx, outcome, now_ms());
          }
        }
        let mut guard = state.write().await;
        if guard.route_revision == revision {
          if let Some(s) = guard.selection.as_mut() {
            s.in_flight = None;
          }
        }
      });
      wait
    }
  };
  if let Some(mut ready) = wait {
    let _ = tokio::time::timeout(FIRST_WAIT, ready.changed()).await;
  }
}

#[cfg(test)]
mod cooldown_recovery_tests {
  use super::*;
  use std::sync::Mutex as StdMutex;

  #[tokio::test]
  async fn prepare_with_probes_earliest_cooled_candidate_when_all_nodes_are_cooled() {
    let proxies: Vec<Url> = (0..3)
      .map(|i| Url::parse(&format!("http://127.0.0.1:{}", 23000 + i)).unwrap())
      .collect();
    let keys: Vec<String> = (0..3).map(|i| format!("{i:064x}")).collect();
    let mut route = PoolRouteState::new("acc-auto-cool", "pool-auto-cool", proxies, None, false);
    route.set_selection(Some(Plan {
      target: "https://example.test/".to_string(),
      keys,
    }));
    let now = Instant::now();
    route.pinned_index = 0;
    route.cooldown_until = vec![
      Some(now + Duration::from_secs(90)),
      Some(now + Duration::from_secs(20)),
      Some(now + Duration::from_secs(60)),
    ];
    let state = Arc::new(RwLock::new(route));
    let probed_ports = Arc::new(StdMutex::new(Vec::new()));
    let ports_for_probe = Arc::clone(&probed_ports);

    prepare_with(&state, move |_target, url| {
      let ports_for_probe = Arc::clone(&ports_for_probe);
      async move {
        if let Some(port) = url.port() {
          ports_for_probe.lock().unwrap().push(port);
        }
        Some(Outcome::Reachable(12))
      }
    })
    .await;

    tokio::time::timeout(Duration::from_secs(2), async {
      while state.read().await.selection.as_ref().unwrap().in_flight.is_some() {
        tokio::time::sleep(Duration::from_millis(5)).await;
      }
    })
    .await
    .unwrap();

    assert_eq!(*probed_ports.lock().unwrap(), vec![23001]);
    let guard = state.read().await;
    assert!(guard.cooldown_until[1].is_none(), "successful recovery probe must clear cooldown");
    assert_eq!(guard.pinned_index, 1);
  }
}
