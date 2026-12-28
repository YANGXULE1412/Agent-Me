use base64::Engine as _;
use std::borrow::Cow;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, RwLock};

pub(crate) mod automatic;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const POOL_FAILOVER_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_HEADER_BYTES: usize = 32 * 1024;
const POOL_FAIL_THRESHOLD: u8 = 2;
const POOL_COOLDOWN: Duration = Duration::from_secs(120);
const MAX_BRIDGE_MAP_ENTRIES: usize = 128;

struct CachedBridge {
  local_url: url::Url,
  last_activity_seq: Arc<AtomicU64>,
  active_conns: Arc<AtomicUsize>,
  shutdown_tx: watch::Sender<bool>,
  /// 有网页把这个端口写进了自己的代理配置：网页关闭前不会再来查地址，不能回收。
  pinned: bool,
}

pub struct EphemeralProxyBridge {
  local_url: url::Url,
  shutdown_tx: Option<watch::Sender<bool>>,
}

impl EphemeralProxyBridge {
  pub fn url(&self) -> &url::Url {
    &self.local_url
  }
}

impl Drop for EphemeralProxyBridge {
  fn drop(&mut self) {
    if let Some(tx) = self.shutdown_tx.take() {
      let _ = tx.send(true);
    }
  }
}

struct ActiveConnGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnGuard {
  fn drop(&mut self) {
    self.0.fetch_sub(1, Ordering::Relaxed);
  }
}

static BRIDGE_MAP: OnceLock<Mutex<HashMap<String, CachedBridge>>> = OnceLock::new();
static BRIDGE_USE_SEQ: AtomicU64 = AtomicU64::new(1);
static ROUTE_UPDATE_SEQ: AtomicU64 = AtomicU64::new(1);

fn register_bridge_listener(listener: std::net::TcpListener) -> Result<TcpListener, String> {
  // Register before publishing the address, including when called outside a Tokio task.
  let runtime = tauri::async_runtime::handle();
  let _guard = runtime.inner().enter();
  TcpListener::from_std(listener).map_err(|e| format!("注册本地代理监听失败: {e}"))
}

async fn accept_bridge_client<F>(mut accept: impl FnMut() -> F) -> TcpStream
where
  F: std::future::Future<Output = std::io::Result<(TcpStream, std::net::SocketAddr)>>,
{
  // WebViews retain this port. A reset in the accept queue must not end its listener.
  let mut delay = Duration::from_millis(10);
  loop {
    match accept().await {
      Ok((stream, _)) => return stream,
      Err(err) => {
        if delay == Duration::from_millis(160) {
          crate::applog!("[proxy] local listener retrying after repeated accept errors ({:?})", err.kind());
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(1));
      }
    }
  }
}

pub fn hash_pool_node_index(account_uuid: &str, len: usize) -> usize {
  if len == 0 {
    return 0;
  }
  let mut hash: u64 = 14695981039346656037;
  for b in account_uuid.as_bytes() {
    hash ^= *b as u64;
    hash = hash.wrapping_mul(1099511628211);
  }
  (hash as usize) % len
}

#[derive(Debug, Clone)]
pub struct PoolRouteState {
  route_revision: u64,
  selection: Option<automatic::Selection>,
  listener_url: Option<url::Url>,
  update_seq: u64,
  pub pool_id: String,
  pub proxies: Vec<url::Url>,
  pub pinned_index: usize,
  pub manual_pinned: bool,
  pub dynamic_rotating: bool,
  pub rr_cursor: usize,
  pub fail_counts: Vec<u8>,
  pub cooldown_until: Vec<Option<Instant>>,
  pub last_active_url: Option<url::Url>,
  /// Set while a running automatic route is rebuilt so a healthy node stays in place.
  keep_pinned: bool,
}

impl PoolRouteState {
  fn new(
    account_uuid: &str,
    pool_id: &str,
    proxies: Vec<url::Url>,
    preferred_index: Option<usize>,
    dynamic_rotating: bool,
  ) -> Self {
    let manual_pinned = preferred_index.is_some_and(|i| i < proxies.len());
    let pinned_index = match preferred_index {
      Some(idx) if idx < proxies.len() => idx,
      _ => hash_pool_node_index(account_uuid, proxies.len()),
    };
    Self {
      route_revision: 0,
      selection: None,
      listener_url: None,
      update_seq: 0,
      pool_id: pool_id.to_string(),
      fail_counts: vec![0; proxies.len()],
      cooldown_until: vec![None; proxies.len()],
      proxies,
      pinned_index,
      manual_pinned,
      dynamic_rotating,
      rr_cursor: pinned_index,
      last_active_url: None,
      keep_pinned: false,
    }
  }

  fn update_proxies(
    &mut self,
    account_uuid: Option<&str>,
    pool_id: &str,
    new_proxies: Vec<url::Url>,
    preferred_index: Option<Option<usize>>,
    dynamic_rotating: bool,
  ) {
    let pool_changed = self.pool_id != pool_id;
    let same_urls = self.proxies.len() == new_proxies.len()
      && self
        .proxies
        .iter()
        .zip(new_proxies.iter())
        .all(|(a, b)| a.as_str() == b.as_str());
    if !pool_changed && self.dynamic_rotating == dynamic_rotating && same_urls {
      let pref_unchanged = match preferred_index {
        None => true,
        Some(None) => !self.manual_pinned,
        Some(Some(idx)) => self.manual_pinned && self.pinned_index == idx,
      };
      if pref_unchanged {
        return;
      }
    }

    // A previous connection may finish after a node change or a pool reorder.
    // Its index belongs to the old configuration only.
    self.route_revision = self.route_revision.wrapping_add(1);
    self.keep_pinned = !pool_changed && self.selection.as_ref().is_some_and(|s| s.is_started());
    self.selection = None;
    self.pool_id = pool_id.to_string();
    self.dynamic_rotating = dynamic_rotating;
    let prev_pinned_url = self.proxies.get(self.pinned_index).map(|u| u.as_str().to_string());
    let (new_pinned, next_manual) = match preferred_index {
      Some(Some(idx)) if idx < new_proxies.len() => (idx, true),
      Some(Some(_)) => {
        if new_proxies.is_empty() {
          (0, true)
        } else {
          (hash_pool_node_index(account_uuid.unwrap_or_default(), new_proxies.len()), false)
        }
      }
      Some(None) => {
        if self.manual_pinned || pool_changed {
          (hash_pool_node_index(account_uuid.unwrap_or_default(), new_proxies.len()), false)
        } else {
          let kept = prev_pinned_url
            .and_then(|prev| new_proxies.iter().position(|u| u.as_str() == prev))
            .unwrap_or_else(|| {
              if new_proxies.is_empty() {
                0
              } else {
                self.pinned_index % new_proxies.len()
              }
            });
          (kept, false)
        }
      }
      None => {
        let kept = prev_pinned_url
          .and_then(|prev| new_proxies.iter().position(|u| u.as_str() == prev))
          .unwrap_or_else(|| {
            if new_proxies.is_empty() {
              0
            } else {
              self.pinned_index % new_proxies.len()
            }
          });
        (kept, self.manual_pinned)
      }
    };

    let now = Instant::now();
    let mut prev_health: HashMap<&str, (u8, Option<Instant>)> =
      HashMap::with_capacity(self.proxies.len());
    for (idx, prev_url) in self.proxies.iter().enumerate() {
      let until = self.cooldown_until.get(idx).copied().flatten().filter(|u| *u > now);
      let fails = if self.cooldown_until.get(idx).copied().flatten().is_some_and(|u| u <= now) {
        0
      } else {
        self.fail_counts.get(idx).copied().unwrap_or(0)
      };
      prev_health.insert(prev_url.as_str(), (fails, until));
    }

    let mut next_fail_counts = Vec::with_capacity(new_proxies.len());
    let mut next_cooldown_until = Vec::with_capacity(new_proxies.len());
    for next_url in &new_proxies {
      if let Some((fails, until)) = prev_health.get(next_url.as_str()).copied() {
        next_fail_counts.push(fails);
        next_cooldown_until.push(until);
      } else {
        next_fail_counts.push(0);
        next_cooldown_until.push(None);
      }
    }

    if pool_changed || next_manual || self.manual_pinned {
      self.last_active_url = new_proxies.get(new_pinned).cloned();
    } else if let Some(ref prev_active) = self.last_active_url {
      if !new_proxies.iter().any(|u| u.as_str() == prev_active.as_str()) {
        self.last_active_url = None;
      }
    }

    self.fail_counts = next_fail_counts;
    self.cooldown_until = next_cooldown_until;
    self.proxies = new_proxies;
    self.pinned_index = new_pinned;
    self.manual_pinned = next_manual;
  }

  fn candidate_indices(&mut self) -> Vec<usize> {
    let now = Instant::now();
    for i in 0..self.proxies.len() {
      if let Some(until) = self.cooldown_until[i] {
        if now >= until {
          self.cooldown_until[i] = None;
          self.fail_counts[i] = 0;
        }
      }
    }
    let len = self.proxies.len();
    if self.manual_pinned && self.pinned_index < len {
      return vec![self.pinned_index];
    }
    if let Some(selection) = &self.selection {
      return std::iter::once(self.pinned_index)
        .chain(selection.order.iter().copied().filter(|&idx| idx != self.pinned_index))
        .filter(|&idx| self.cooldown_until[idx].is_none()).collect();
    }
    let start = if self.dynamic_rotating && !self.manual_pinned && len > 1 {
      let cur = self.rr_cursor % len;
      self.rr_cursor = self.rr_cursor.wrapping_add(1);
      cur
    } else {
      self.pinned_index
    };
    let mut out = Vec::with_capacity(len);
    for offset in 0..len {
      let idx = (start + offset) % len;
      if self.cooldown_until[idx].is_none() {
        out.push(idx);
      }
    }
    out
  }

  fn mark_success(&mut self, revision: u64, idx: usize) {
    if revision == self.route_revision && idx < self.proxies.len() {
      self.fail_counts[idx] = 0;
      self.cooldown_until[idx] = None;
      // Retrying this request on a backup need not move a healthy session.
      if self.selection.is_some() && idx != self.pinned_index {
        return;
      }
      self.last_active_url = Some(self.proxies[idx].clone());
      if !self.dynamic_rotating && !self.manual_pinned {
        self.pinned_index = idx;
      }
    }
  }

  fn enter_cooldown(&mut self, idx: usize) {
    self.cooldown_until[idx] = Some(Instant::now() + POOL_COOLDOWN);
    if let Some(s) = &mut self.selection {
      s.transport_failed(idx);
    }
    if self
      .last_active_url
      .as_ref()
      .is_some_and(|u| u.as_str() == self.proxies[idx].as_str())
    {
      self.last_active_url = None;
    }
    if !self.manual_pinned && self.pinned_index == idx {
      let len = self.proxies.len();
      let next = if let Some(s) = &self.selection {
        s.order.iter().copied().find(|&i| self.cooldown_until[i].is_none())
      } else {
        (1..len).map(|offset| (idx + offset) % len)
          .find(|&cand| self.cooldown_until[cand].is_none())
      };
      if let Some(next_idx) = next {
        self.pinned_index = next_idx;
        self.auto_switched();
      }
    }
  }

  fn mark_failure(&mut self, revision: u64, idx: usize) {
    if revision == self.route_revision && idx < self.proxies.len() {
      self.fail_counts[idx] = self.fail_counts[idx].saturating_add(1);
      if self.fail_counts[idx] >= POOL_FAIL_THRESHOLD {
        self.enter_cooldown(idx);
      }
    }
  }

  fn mark_immediate_cooldown(&mut self, revision: u64, idx: usize) {
    if revision == self.route_revision && idx < self.proxies.len() {
      self.fail_counts[idx] = self.fail_counts[idx].max(POOL_FAIL_THRESHOLD);
      self.enter_cooldown(idx);
    }
  }
}

#[derive(Debug, Clone)]
struct ChainedUpstreamState {
  seq: u64,
  upstream: Option<url::Url>,
}

type PoolListenerEntry = (url::Url, Arc<RwLock<PoolRouteState>>, Arc<AtomicBool>);
static POOL_ACCOUNT_MAP: OnceLock<Mutex<HashMap<String, PoolListenerEntry>>> = OnceLock::new();
type ChainedListenerEntry = (url::Url, Arc<RwLock<ChainedUpstreamState>>);
static CHAINED_ACCOUNT_MAP: OnceLock<Mutex<HashMap<String, ChainedListenerEntry>>> = OnceLock::new();

pub fn get_account_active_pool_proxy(account_uuid: &str) -> Option<url::Url> {
  active_pool_route(account_uuid).map(|(url, _)| url)
}

pub(crate) fn active_pool_route(account_uuid: &str) -> Option<(url::Url, bool)> {
  let map = POOL_ACCOUNT_MAP.get()?;
  let state_arc = {
    let guard = map.lock().ok()?;
    guard.get(account_uuid).map(|(_, st, _)| Arc::clone(st))?
  };
  let guard = state_arc.try_read().ok()?;
  let failover = guard.selection.as_ref().is_some_and(|s| s.failover);
  if let Some(ref active) = guard.last_active_url {
    if guard.proxies.iter().any(|u| u.as_str() == active.as_str()) {
      return Some((active.clone(), failover));
    }
  }
  guard.proxies.get(guard.pinned_index).cloned().map(|url| (url, failover))
}

pub fn resolve_chained_account_http_proxy(
  account_uuid: &str,
  upstream: url::Url,
) -> Result<url::Url, String> {
  let map = CHAINED_ACCOUNT_MAP.get_or_init(|| Mutex::new(HashMap::new()));
  let mut guard = map.lock().map_err(|_| "前置链式代理映射锁异常".to_string())?;
  if let Some((local_url, upstream_lock)) = guard.get(account_uuid) {
    let url_clone = local_url.clone();
    let lock_clone = Arc::clone(upstream_lock);
    let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
    let wrote = if let Ok(mut w) = lock_clone.try_write() {
      if seq > w.seq {
        w.seq = seq;
        w.upstream = Some(upstream.clone());
      }
      true
    } else {
      false
    };
    if !wrote {
      tauri::async_runtime::spawn(async move {
        let mut w = lock_clone.write().await;
        if seq > w.seq {
          w.seq = seq;
          w.upstream = Some(upstream);
        }
      });
    }
    return Ok(url_clone);
  }

  let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
    .map_err(|e| format!("启动链式代理本地监听失败: {e}"))?;
  std_listener
    .set_nonblocking(true)
    .map_err(|e| format!("配置链式代理监听失败: {e}"))?;
  let local_addr = std_listener
    .local_addr()
    .map_err(|e| format!("获取链式代理端口失败: {e}"))?;
  let local_url = url::Url::parse(&format!("http://127.0.0.1:{}", local_addr.port()))
    .map_err(|e| format!("生成链式代理地址失败: {e}"))?;

  let listener = register_bridge_listener(std_listener)?;
  let init_seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
  let upstream_lock = Arc::new(RwLock::new(ChainedUpstreamState {
    seq: init_seq,
    upstream: Some(upstream),
  }));
  let upstream_for_task = Arc::clone(&upstream_lock);
  tauri::async_runtime::spawn(async move {
    loop {
      let stream = accept_bridge_client(|| listener.accept()).await;
      let ul = Arc::clone(&upstream_for_task);
      tauri::async_runtime::spawn(async move {
        let _ = handle_chained_client(stream, ul).await;
      });
    }
  });

  guard.insert(account_uuid.to_string(), (local_url.clone(), upstream_lock));
  Ok(local_url)
}

pub fn sync_all_chained_account_upstreams(next_upstreams: &HashMap<String, url::Url>) {
  let Some(map) = CHAINED_ACCOUNT_MAP.get() else {
    return;
  };
  let entries: Vec<(String, Arc<RwLock<ChainedUpstreamState>>)> = {
    let Ok(guard) = map.lock() else {
      return;
    };
    guard
      .iter()
      .map(|(uuid, (_, lock))| (uuid.clone(), Arc::clone(lock)))
      .collect()
  };
  let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
  for (uuid, lock) in entries {
    let next_val = next_upstreams.get(&uuid).cloned();
    let wrote = if let Ok(mut w) = lock.try_write() {
      if seq > w.seq {
        w.seq = seq;
        w.upstream = next_val.clone();
      }
      true
    } else {
      false
    };
    if !wrote {
      tauri::async_runtime::spawn(async move {
        let mut w = lock.write().await;
        if seq > w.seq {
          w.seq = seq;
          w.upstream = next_val;
        }
      });
    }
  }
}

pub async fn sync_all_chained_account_upstreams_awaited(
  next_upstreams: &HashMap<String, url::Url>,
) {
  let Some(map) = CHAINED_ACCOUNT_MAP.get() else {
    return;
  };
  let entries: Vec<(String, Arc<RwLock<ChainedUpstreamState>>)> = {
    let Ok(guard) = map.lock() else {
      return;
    };
    guard
      .iter()
      .map(|(uuid, (_, lock))| (uuid.clone(), Arc::clone(lock)))
      .collect()
  };
  let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
  for (uuid, lock) in entries {
    let next_val = next_upstreams.get(&uuid).cloned();
    let mut w = lock.write().await;
    if seq > w.seq {
      w.seq = seq;
      w.upstream = next_val;
    }
  }
}

pub fn is_dynamic_rotating_proxy(proxy_url: &url::Url) -> bool {
  if crate::platform::proxy_url_has_rand_template(proxy_url.as_str()) {
    return true;
  }
  let Some(map) = POOL_ACCOUNT_MAP.get() else {
    return false;
  };
  let Ok(guard) = map.lock() else {
    return false;
  };
  guard.values().any(|(local_url, _, dyn_flag)| {
    local_url.as_str() == proxy_url.as_str() && dyn_flag.load(Ordering::Relaxed)
  })
}

pub fn resolve_pool_http_proxy(
  account_uuid: &str,
  pool_id: &str,
  proxies: Vec<url::Url>,
  preferred_index: Option<usize>,
  dynamic_rotating: bool,
) -> Result<url::Url, String> {
  resolve_account_pool_http_proxy(account_uuid, pool_id, proxies, preferred_index, dynamic_rotating, None)
}

pub(crate) fn resolve_account_pool_http_proxy(
  account_uuid: &str,
  pool_id: &str,
  proxies: Vec<url::Url>,
  preferred_index: Option<usize>,
  dynamic_rotating: bool,
  plan: Option<automatic::Plan>,
) -> Result<url::Url, String> {
  if proxies.is_empty() {
    return Err("代理池内没有可用节点，已阻止直连".to_string());
  }
  let map = POOL_ACCOUNT_MAP.get_or_init(|| Mutex::new(HashMap::new()));
  let mut guard = map.lock().map_err(|_| "代理池路由锁异常".to_string())?;
  if let Some((local_url, state_arc, dyn_flag)) = guard.get(account_uuid) {
    let url_clone = local_url.clone();
    let pid = pool_id.to_string();
    let uuid_owned = account_uuid.to_string();
    let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
    match state_arc.try_write() {
      Ok(mut w) => {
        if seq > w.update_seq {
          w.update_seq = seq;
          dyn_flag.store(dynamic_rotating, Ordering::Relaxed);
          w.update_proxies(
            Some(&uuid_owned),
            &pid,
            proxies,
            Some(preferred_index),
            dynamic_rotating,
          );
          w.set_selection(plan);
        }
      }
      Err(_) => {
        let state_clone = Arc::clone(state_arc);
        let dyn_clone = Arc::clone(dyn_flag);
        tauri::async_runtime::spawn(async move {
          let mut w = state_clone.write().await;
          if seq > w.update_seq {
            w.update_seq = seq;
            dyn_clone.store(dynamic_rotating, Ordering::Relaxed);
            w.update_proxies(
              Some(&uuid_owned),
              &pid,
              proxies,
              Some(preferred_index),
              dynamic_rotating,
            );
            w.set_selection(plan);
          }
        });
      }
    }
    return Ok(url_clone);
  }

  let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
    .map_err(|e| format!("启动代理池本地路由失败: {e}"))?;
  std_listener
    .set_nonblocking(true)
    .map_err(|e| format!("配置代理池监听失败: {e}"))?;
  let local_addr = std_listener
    .local_addr()
    .map_err(|e| format!("获取代理池端口失败: {e}"))?;
  let local_url = url::Url::parse(&format!("http://127.0.0.1:{}", local_addr.port()))
    .map_err(|e| format!("生成代理池地址失败: {e}"))?;

  let dyn_flag = Arc::new(AtomicBool::new(dynamic_rotating));
  let mut route = PoolRouteState::new(
    account_uuid,
    pool_id,
    proxies,
    preferred_index,
    dynamic_rotating,
  );
  route.listener_url = Some(local_url.clone());
  route.set_selection(plan);
  let state_arc = Arc::new(RwLock::new(route));
  let listener = register_bridge_listener(std_listener)?;
  let state_for_task = Arc::clone(&state_arc);
  tauri::async_runtime::spawn(async move {
    loop {
      let stream = accept_bridge_client(|| listener.accept()).await;
      let st = Arc::clone(&state_for_task);
      tauri::async_runtime::spawn(async move {
        let _ = handle_pool_client(stream, st).await;
      });
    }
  });

  guard.insert(
    account_uuid.to_string(),
    (local_url.clone(), state_arc, dyn_flag),
  );
  Ok(local_url)
}

pub fn update_account_pool_route_if_present(
  account_uuid: &str,
  pool_id: &str,
  proxies: Vec<url::Url>,
  preferred_index: Option<usize>,
  dynamic_rotating: bool,
  plan: Option<automatic::Plan>,
) {
  let Some(map) = POOL_ACCOUNT_MAP.get() else {
    return;
  };
  let (state_arc, dyn_flag) = {
    let Ok(guard) = map.lock() else {
      return;
    };
    let Some((_, state_arc, dyn_flag)) = guard.get(account_uuid) else {
      return;
    };
    (Arc::clone(state_arc), Arc::clone(dyn_flag))
  };
  let pid = pool_id.to_string();
  let uuid_owned = account_uuid.to_string();
  let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
  match state_arc.try_write() {
    Ok(mut w) => {
      if seq > w.update_seq {
        w.update_seq = seq;
        dyn_flag.store(dynamic_rotating, Ordering::Relaxed);
        w.update_proxies(
          Some(&uuid_owned),
          &pid,
          proxies,
          Some(preferred_index),
          dynamic_rotating,
        );
        w.set_selection(plan);
      }
    }
    Err(_) => {
      let state_clone = Arc::clone(&state_arc);
      let dyn_clone = Arc::clone(&dyn_flag);
      tauri::async_runtime::spawn(async move {
        let mut w = state_clone.write().await;
        if seq > w.update_seq {
          w.update_seq = seq;
          dyn_clone.store(dynamic_rotating, Ordering::Relaxed);
          w.update_proxies(
            Some(&uuid_owned),
            &pid,
            proxies,
            Some(preferred_index),
            dynamic_rotating,
          );
          w.set_selection(plan);
        }
      });
    }
  };
}

pub(crate) fn format_host_port(host: &str, port: u16) -> String {
  let clean = host.trim_matches(['[', ']']);
  if clean.contains(':') {
    format!("[{clean}]:{port}")
  } else {
    format!("{clean}:{port}")
  }
}

pub async fn connect_proxied_tcp(
  proxy_url: Option<&url::Url>,
  target_host: &str,
  target_port: u16,
) -> Result<TcpStream, String> {
  let target_authority = format_host_port(target_host, target_port);
  let Some(upstream) = proxy_url else {
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&target_authority))
      .await
      .map_err(|_| "直连目标主机超时".to_string())?
      .map_err(|e| format!("直连目标主机失败: {e}"))?;
    let _ = stream.set_nodelay(true);
    return Ok(stream);
  };

  let effective = resolve_local_http_proxy(upstream)?;
  let mut stream = connect_upstream_tcp(&effective).await?;
  let mut connect_req = format!(
    "CONNECT {target_authority} HTTP/1.1\r\nHost: {target_authority}\r\n"
  );
  if let Some(auth) = build_basic_auth_header(&effective) {
    connect_req.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
  }
  connect_req.push_str("\r\n");
  let (resp_buf, resp_end) = tokio::time::timeout(CONNECT_TIMEOUT, async {
    stream
      .write_all(connect_req.as_bytes())
      .await
      .map_err(|e| format!("发送代理 CONNECT 失败: {e}"))?;
    read_http_head(&mut stream).await
  })
  .await
  .map_err(|_| "代理 WebSocket CONNECT 握手超时".to_string())??;
  let status_line = std::str::from_utf8(&resp_buf[..resp_end])
    .unwrap_or_default()
    .lines()
    .next()
    .unwrap_or_default();
  let code = status_line
    .split_whitespace()
    .nth(1)
    .and_then(|s| s.parse::<u16>().ok())
    .unwrap_or(0);
  if !(200..300).contains(&code) {
    return Err(format!("代理拒绝 WebSocket CONNECT: {status_line}"));
  }
  Ok(stream)
}

pub type AccountPoolRouteUpdate = (String, String, Vec<url::Url>, Option<usize>, bool, Option<automatic::Plan>);
type AccountPoolRouteRef<'a> = (&'a str, &'a [url::Url], Option<usize>, bool, &'a Option<automatic::Plan>);

pub async fn sync_all_pool_and_account_routes_awaited(
  pool_updates: &[(String, Vec<url::Url>, bool)],
  account_updates: &[AccountPoolRouteUpdate],
) {
  let Some(map) = POOL_ACCOUNT_MAP.get() else {
    return;
  };
  let entries: Vec<(
    String,
    Arc<RwLock<PoolRouteState>>,
    Arc<std::sync::atomic::AtomicBool>,
  )> = {
    let Ok(guard) = map.lock() else {
      return;
    };
    guard
      .iter()
      .map(|(uuid, (_, state_arc, dyn_flag))| {
        (uuid.clone(), Arc::clone(state_arc), Arc::clone(dyn_flag))
      })
      .collect()
  };

  let acc_map: HashMap<&str, AccountPoolRouteRef<'_>> = account_updates
    .iter()
    .map(|(uuid, pid, urls, pref, dyn_rot, plan)| {
      (
        uuid.as_str(),
        (pid.as_str(), urls.as_slice(), *pref, *dyn_rot, plan),
      )
    })
    .collect();
  let pool_map: HashMap<&str, (&[url::Url], bool)> = pool_updates
    .iter()
    .map(|(pid, urls, dyn_rot)| (pid.as_str(), (urls.as_slice(), *dyn_rot)))
    .collect();

  let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
  for (uuid, state_arc, dyn_flag) in entries {
    if let Some((pid, urls, pref, dyn_rot, plan)) = acc_map.get(uuid.as_str()) {
      let mut w = state_arc.write().await;
      if seq > w.update_seq {
        w.update_seq = seq;
        dyn_flag.store(*dyn_rot, Ordering::Relaxed);
        w.update_proxies(Some(&uuid), pid, urls.to_vec(), Some(*pref), *dyn_rot);
        w.set_selection((*plan).clone());
      }
    } else {
      let mut w = state_arc.write().await;
      if seq > w.update_seq {
        w.update_seq = seq;
        let cur_pid = w.pool_id.clone();
        if w.manual_pinned || w.selection.is_some() {
          dyn_flag.store(false, Ordering::Relaxed);
          w.update_proxies(Some(&uuid), &cur_pid, Vec::new(), Some(Some(0)), false);
        } else if let Some((urls, dyn_rot)) = pool_map.get(cur_pid.as_str()) {
          dyn_flag.store(*dyn_rot, Ordering::Relaxed);
          w.update_proxies(None, &cur_pid, urls.to_vec(), None, *dyn_rot);
        } else {
          dyn_flag.store(false, Ordering::Relaxed);
          w.update_proxies(None, &cur_pid, Vec::new(), None, false);
        }
      }
    }
  }
}

#[cfg(test)]
pub fn sync_pool_routes(pool_id: &str, proxies: &[url::Url], dynamic_rotating: bool) {
  let empty = std::collections::HashSet::new();
  sync_pool_routes_excluding(pool_id, proxies, dynamic_rotating, &empty);
}

pub fn sync_pool_routes_excluding(
  pool_id: &str,
  proxies: &[url::Url],
  dynamic_rotating: bool,
  exclude_uuids: &std::collections::HashSet<String>,
) {
  let Some(map) = POOL_ACCOUNT_MAP.get() else {
    return;
  };
  let Ok(guard) = map.lock() else {
    return;
  };
  let seq = ROUTE_UPDATE_SEQ.fetch_add(1, Ordering::SeqCst);
  for (uuid, (_, state_arc, dyn_flag)) in guard.iter() {
    if exclude_uuids.contains(uuid.as_str()) {
      continue;
    }
    let pid = pool_id.to_string();
    let list = proxies.to_vec();
    match state_arc.try_write() {
      Ok(mut w) => {
        if seq > w.update_seq && w.pool_id == pid && !w.manual_pinned {
          w.update_seq = seq;
          dyn_flag.store(dynamic_rotating, Ordering::Relaxed);
          w.update_proxies(None, &pid, list, None, dynamic_rotating);
        }
      }
      Err(_) => {
        let state_clone = Arc::clone(state_arc);
        let dyn_clone = Arc::clone(dyn_flag);
        tauri::async_runtime::spawn(async move {
          let mut w = state_clone.write().await;
          if seq > w.update_seq && w.pool_id == pid && !w.manual_pinned {
            w.update_seq = seq;
            dyn_clone.store(dynamic_rotating, Ordering::Relaxed);
            w.update_proxies(None, &pid, list, None, dynamic_rotating);
          }
        });
      }
    }
  }
}

fn needs_local_bridge(proxy: &url::Url) -> bool {
  match proxy.scheme() {
    "http" => !proxy.username().is_empty() || proxy.password().is_some(),
    "socks5" | "socks5h" => true,
    _ => false,
  }
}

pub fn resolve_ephemeral_local_http_proxy(upstream: &url::Url) -> Result<EphemeralProxyBridge, String> {
  // All callers here can supply Basic auth. A second listener would give
  // unauthenticated local access to a route and defeat the port reduction.
  if is_pool_endpoint(upstream) || !needs_local_bridge(upstream) {
    return Ok(EphemeralProxyBridge {
      local_url: upstream.clone(),
      shutdown_tx: None,
    });
  }
  open_ephemeral_http_bridge(upstream)
}

// A batch delay test passes only fresh loopback ports to the packaged core.
pub(crate) fn open_ephemeral_http_bridge(upstream: &url::Url) -> Result<EphemeralProxyBridge, String> {
  let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
    .map_err(|e| format!("启动临时本地代理转发失败: {e}"))?;
  std_listener
    .set_nonblocking(true)
    .map_err(|e| format!("配置临时本地代理监听失败: {e}"))?;
  let local_addr = std_listener
    .local_addr()
    .map_err(|e| format!("获取临时本地代理端口失败: {e}"))?;
  let local_url = url::Url::parse(&format!("http://127.0.0.1:{}", local_addr.port()))
    .map_err(|e| format!("生成临时本地代理地址失败: {e}"))?;

  let listener = register_bridge_listener(std_listener)?;
  let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
  let upstream_owned = upstream.clone();
  tauri::async_runtime::spawn(async move {
    loop {
      tokio::select! {
        res = shutdown_rx.changed() => {
          if res.is_err() || *shutdown_rx.borrow() {
            break;
          }
        }
        stream = accept_bridge_client(|| listener.accept()) => {
          let upstream_clone = upstream_owned.clone();
          tauri::async_runtime::spawn(async move {
            let _ = handle_client(stream, upstream_clone).await;
          });
        }
      }
    }
  });

  Ok(EphemeralProxyBridge {
    local_url,
    shutdown_tx: Some(shutdown_tx),
  })
}

/// 用完即弃的调用方（协议请求、建连、客户端缓存）用这个：每次都会重新查一遍地址，
/// 所以它们拿到的本地端口在缓存满时可以被回收。
pub fn resolve_local_http_proxy(upstream: &url::Url) -> Result<url::Url, String> {
  // All callers here can supply Basic auth. A second listener would give
  // unauthenticated local access to a route and defeat the port reduction.
  if is_pool_endpoint(upstream) || !needs_local_bridge(upstream) {
    return Ok(upstream.clone());
  }
  resolve_cached_local_http_proxy(upstream, false)
}

/// 网页（WKWebView / WebView2）创建时把本地端口写进自己的代理配置，直到关闭都不会再来查，
/// 这类端口一旦被回收，网页的所有请求都会连不上，所以永不回收。
pub fn resolve_pinned_local_http_proxy(upstream: &url::Url) -> Result<url::Url, String> {
  if !needs_local_bridge(upstream) {
    return Ok(upstream.clone());
  }
  resolve_cached_local_http_proxy(upstream, true)
}

#[cfg(any(mobile, test))]
pub(crate) fn resolve_mobile_http_proxy(upstream: &url::Url) -> Result<url::Url, String> {
  // Both native adapters accept loopback HTTP only, even without credentials.
  match upstream.scheme() {
    "http" if matches!(upstream.host_str(), Some("127.0.0.1" | "localhost")) =>
      resolve_pinned_local_http_proxy(upstream),
    "http" | "socks5" | "socks5h" => resolve_cached_local_http_proxy(upstream, true),
    _ => Err("不支持的手机代理协议，已阻止直连".into()),
  }
}

/// 缓存满时挑一个可以关掉的本地端口：没被网页占用、当前没有连接、最久没用。
fn pick_evictable_bridge(map: &HashMap<String, CachedBridge>) -> Option<String> {
  map
    .iter()
    .filter(|(_, entry)| !entry.pinned && entry.active_conns.load(Ordering::Relaxed) == 0)
    .min_by_key(|(_, entry)| entry.last_activity_seq.load(Ordering::Relaxed))
    .map(|(k, _)| k.clone())
}

fn resolve_cached_local_http_proxy(upstream: &url::Url, pin: bool) -> Result<url::Url, String> {
  let key = upstream.as_str().to_string();
  let map = BRIDGE_MAP.get_or_init(|| Mutex::new(HashMap::new()));
  let mut guard = map.lock().map_err(|_| "代理桥接缓存锁异常".to_string())?;
  let use_seq = BRIDGE_USE_SEQ.fetch_add(1, Ordering::Relaxed);
  if let Some(existing) = guard.get_mut(&key) {
    existing.last_activity_seq.store(use_seq, Ordering::Relaxed);
    existing.pinned |= pin;
    return Ok(existing.local_url.clone());
  }

  let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
    .map_err(|e| format!("启动本地代理转发失败: {e}"))?;
  std_listener
    .set_nonblocking(true)
    .map_err(|e| format!("配置本地代理监听失败: {e}"))?;
  let local_addr = std_listener
    .local_addr()
    .map_err(|e| format!("获取本地代理端口失败: {e}"))?;
  let local_url = url::Url::parse(&format!("http://127.0.0.1:{}", local_addr.port()))
    .map_err(|e| format!("生成本地代理地址失败: {e}"))?;

  let listener = register_bridge_listener(std_listener)?;
  let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
  let last_activity_seq = Arc::new(AtomicU64::new(use_seq));
  let active_conns = Arc::new(AtomicUsize::new(0));
  let upstream_owned = upstream.clone();
  let seq_for_task = Arc::clone(&last_activity_seq);
  let active_for_task = Arc::clone(&active_conns);
  tauri::async_runtime::spawn(async move {
    loop {
      tokio::select! {
        res = shutdown_rx.changed() => {
          if res.is_err() || *shutdown_rx.borrow() {
            break;
          }
        }
        stream = accept_bridge_client(|| listener.accept()) => {
          seq_for_task.store(BRIDGE_USE_SEQ.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
          active_for_task.fetch_add(1, Ordering::Relaxed);
          let conn_guard = ActiveConnGuard(Arc::clone(&active_for_task));
          let upstream_clone = upstream_owned.clone();
          tauri::async_runtime::spawn(async move {
            let _conn_guard = conn_guard;
            let _ = handle_client(stream, upstream_clone).await;
          });
        }
      }
    }
  });

  if guard.len() >= MAX_BRIDGE_MAP_ENTRIES {
    if let Some(oldest_idle_key) = pick_evictable_bridge(&guard) {
      if let Some(evicted) = guard.remove(&oldest_idle_key) {
        let _ = evicted.shutdown_tx.send(true);
      }
    }
  }

  guard.insert(
    key,
    CachedBridge {
      local_url: local_url.clone(),
      last_activity_seq,
      active_conns,
      shutdown_tx,
      pinned: pin,
    },
  );
  Ok(local_url)
}

fn decode_url_component(raw: &str) -> String {
  let bytes = raw.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
        if let Ok(val) = u8::from_str_radix(hex, 16) {
          out.push(val);
          i += 3;
          continue;
        }
      }
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8_lossy(&out).into_owned()
}

fn build_basic_auth_header(upstream: &url::Url) -> Option<String> {
  if upstream.username().is_empty() && upstream.password().is_none() {
    return None;
  }
  let user = decode_url_component(upstream.username());
  let pass = upstream.password().map(decode_url_component).unwrap_or_default();
  let token = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
  Some(format!("Basic {token}"))
}

async fn read_http_head<S: AsyncRead + Unpin>(stream: &mut S) -> Result<(Vec<u8>, usize), String> {
  let mut buf = Vec::with_capacity(2048);
  let mut chunk = [0u8; 2048];
  loop {
    let n = stream
      .read(&mut chunk)
      .await
      .map_err(|e| format!("读取代理请求失败: {e}"))?;
    if n == 0 {
      return Err("客户端提前断开连接".to_string());
    }
    buf.extend_from_slice(&chunk[..n]);
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
      return Ok((buf, pos + 4));
    }
    if buf.len() > MAX_HEADER_BYTES {
      return Err("HTTP 代理请求头过大".to_string());
    }
  }
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(String, u16), String> {
  let trimmed = authority.trim();
  if let Some(rest) = trimmed.strip_prefix('[') {
    let (host, after) = rest.split_once(']').ok_or_else(|| "IPv6 目标格式无效".to_string())?;
    let port = if let Some(p) = after.strip_prefix(':') {
      p.parse::<u16>().map_err(|_| "目标端口无效".to_string())?
    } else if after.is_empty() {
      default_port
    } else {
      return Err("IPv6 目标格式无效".to_string());
    };
    return Ok((host.to_string(), port));
  }
  if let Some((host, port_str)) = trimmed.rsplit_once(':') {
    let port = port_str.parse::<u16>().map_err(|_| "目标端口无效".to_string())?;
    return Ok((host.to_string(), port));
  }
  Ok((trimmed.to_string(), default_port))
}

async fn connect_upstream_tcp_with_timeout(
  upstream: &url::Url,
  timeout: Duration,
) -> Result<TcpStream, String> {
  let host = upstream.host_str().ok_or_else(|| "代理缺少主机".to_string())?;
  let port = upstream.port_or_known_default().ok_or_else(|| "代理缺少端口".to_string())?;
  let addr = format_host_port(host, port);
  let stream = tokio::time::timeout(timeout, TcpStream::connect(&addr))
    .await
    .map_err(|_| "连接代理服务器超时".to_string())?
    .map_err(|e| format!("连接代理服务器失败: {e}"))?;
  let _ = stream.set_nodelay(true);
  Ok(stream)
}

async fn connect_upstream_tcp(upstream: &url::Url) -> Result<TcpStream, String> {
  connect_upstream_tcp_with_timeout(upstream, CONNECT_TIMEOUT).await
}

async fn socks5_handshake_connect<S: AsyncRead + AsyncWrite + Unpin>(
  stream: &mut S,
  upstream: &url::Url,
  target_host: &str,
  target_port: u16,
) -> Result<(), String> {
  let has_auth = !upstream.username().is_empty() || upstream.password().is_some();
  if has_auth {
    stream
      .write_all(&[0x05, 0x02, 0x00, 0x02])
      .await
      .map_err(|e| format!("SOCKS5 握手发送失败: {e}"))?;
  } else {
    stream
      .write_all(&[0x05, 0x01, 0x00])
      .await
      .map_err(|e| format!("SOCKS5 握手发送失败: {e}"))?;
  }

  let mut method_resp = [0u8; 2];
  stream
    .read_exact(&mut method_resp)
    .await
    .map_err(|e| format!("SOCKS5 握手响应读取失败: {e}"))?;
  if method_resp[0] != 0x05 {
    return Err("SOCKS5 协议版本不匹配".to_string());
  }

  match method_resp[1] {
    0x00 => {}
    0x02 => {
      if !has_auth {
        return Err("SOCKS5 代理需要认证，请提供用户名和密码".to_string());
      }
      let user = decode_url_component(upstream.username());
      let pass = upstream.password().map(decode_url_component).unwrap_or_default();
      let ubytes = user.as_bytes();
      let pbytes = pass.as_bytes();
      if ubytes.len() > 255 || pbytes.len() > 255 {
        return Err("SOCKS5 用户名或密码过长".to_string());
      }
      let mut auth_req = Vec::with_capacity(3 + ubytes.len() + pbytes.len());
      auth_req.push(0x01);
      auth_req.push(ubytes.len() as u8);
      auth_req.extend_from_slice(ubytes);
      auth_req.push(pbytes.len() as u8);
      auth_req.extend_from_slice(pbytes);
      stream
        .write_all(&auth_req)
        .await
        .map_err(|e| format!("SOCKS5 认证发送失败: {e}"))?;
      let mut auth_resp = [0u8; 2];
      stream
        .read_exact(&mut auth_resp)
        .await
        .map_err(|e| format!("SOCKS5 认证响应读取失败: {e}"))?;
      if auth_resp[1] != 0x00 {
        return Err("SOCKS5 用户名或密码错误".to_string());
      }
    }
    0xFF => return Err("SOCKS5 服务端拒绝了所有认证方式".to_string()),
    other => return Err(format!("不支持的 SOCKS5 认证方式: {other}")),
  }

  let mut req = Vec::with_capacity(32 + target_host.len());
  req.extend_from_slice(&[0x05, 0x01, 0x00]);
  let clean_host = target_host.trim_matches(['[', ']']);
  if let Ok(ip) = clean_host.parse::<IpAddr>() {
    match ip {
      IpAddr::V4(v4) => {
        req.push(0x01);
        req.extend_from_slice(&v4.octets());
      }
      IpAddr::V6(v6) => {
        req.push(0x04);
        req.extend_from_slice(&v6.octets());
      }
    }
  } else {
    let hbytes = clean_host.as_bytes();
    if hbytes.is_empty() || hbytes.len() > 255 {
      return Err("目标域名长度无效".to_string());
    }
    req.push(0x03);
    req.push(hbytes.len() as u8);
    req.extend_from_slice(hbytes);
  }
  req.extend_from_slice(&target_port.to_be_bytes());

  stream
    .write_all(&req)
    .await
    .map_err(|e| format!("SOCKS5 CONNECT 发送失败: {e}"))?;

  let mut reply_head = [0u8; 4];
  stream
    .read_exact(&mut reply_head)
    .await
    .map_err(|e| format!("SOCKS5 CONNECT 响应读取失败: {e}"))?;
  if reply_head[0] != 0x05 || reply_head[1] != 0x00 {
    return Err(format!("SOCKS5 CONNECT 失败，状态码: {}", reply_head[1]));
  }
  match reply_head[3] {
    0x01 => {
      let mut skip = [0u8; 6];
      stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
    }
    0x03 => {
      let mut len_buf = [0u8; 1];
      stream.read_exact(&mut len_buf).await.map_err(|e| e.to_string())?;
      let mut skip = vec![0u8; len_buf[0] as usize + 2];
      stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
    }
    0x04 => {
      let mut skip = [0u8; 18];
      stream.read_exact(&mut skip).await.map_err(|e| e.to_string())?;
    }
    _ => return Err("SOCKS5 返回未知地址类型".to_string()),
  }
  Ok(())
}

fn expand_per_connection_rand_placeholder(upstream: &url::Url) -> Cow<'_, url::Url> {
  if !crate::platform::proxy_url_has_rand_template(upstream.as_str()) {
    return Cow::Borrowed(upstream);
  }
  let rand_hex: String = uuid::Uuid::new_v4().simple().to_string().chars().take(8).collect();
  let expanded = upstream
    .as_str()
    .replace("%7B", "{")
    .replace("%7b", "{")
    .replace("%7D", "}")
    .replace("%7d", "}")
    .replace("{rand}", &rand_hex)
    .replace("{RAND}", &rand_hex);
  match url::Url::parse(&expanded) {
    Ok(parsed) => Cow::Owned(parsed),
    Err(_) => Cow::Borrowed(upstream),
  }
}

// AgentMe's own Mihomo upstream uses one authenticated loopback socket per
// DNS group. The URL is an in-memory routing capability, never a saved node.
#[cfg(desktop)]
pub(crate) fn local_pool_url(port: u16) -> Result<url::Url, String> {
  let user = uuid::Uuid::new_v4().simple();
  let password = uuid::Uuid::new_v4().simple();
  url::Url::parse(&format!("http://am-pool-{user}:{password}@127.0.0.1:{port}"))
    .map_err(|_| "创建临时本机线路失败".to_owned())
}

pub(crate) fn is_pool_endpoint(proxy: &url::Url) -> bool {
  fn token(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
  }
  proxy.scheme() == "http"
    && proxy.host_str() == Some("127.0.0.1")
    && proxy.username().strip_prefix("am-pool-").is_some_and(token)
    && proxy.password().is_some_and(token)
}

// Validate client input separately from node health and authentication.
fn managed_http_options(head: &str) -> Result<(std::collections::HashSet<String>, bool), String> {
  let mut options = std::collections::HashSet::new();
  let mut upgrade_header = false;
  for line in head.split("\r\n").skip(1).take_while(|line| !line.is_empty()) {
    let Some((key, value)) = line.split_once(':') else {
      return Err("本地代理请求头格式不正确".into());
    };
    let key = key.trim();
    if key.eq_ignore_ascii_case("connection") || key.eq_ignore_ascii_case("proxy-connection") {
      for token in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if ["host", "content-length", "transfer-encoding"].iter().any(|v| token.eq_ignore_ascii_case(v)) {
          return Err("不允许将请求目标或正文长度标为逐跳字段".into());
        }
        options.insert(token.to_ascii_lowercase());
      }
    } else if key.eq_ignore_ascii_case("upgrade") && !value.trim().is_empty() {
      upgrade_header = true;
    }
  }
  let upgrade = upgrade_header && options.contains("upgrade");
  Ok((options, upgrade))
}

// The bridge streams bytes after the first HTTP request. For a shared
// listener a second plaintext request needs fresh auth. Close each ordinary
// request, keeping CONNECT and genuine protocol upgrades bidirectional.
fn rebuild_proxy_request(
  proxy: &url::Url,
  head: &str,
  method: &str,
  target: &str,
  version: &str,
) -> Result<String, String> {
  let managed = is_pool_endpoint(proxy);
  let lines = head.split("\r\n").skip(1).take_while(|line| !line.is_empty());
  let (options, upgrade) = if managed { managed_http_options(head)? } else { Default::default() };
  let mut rebuilt = format!("{method} {target} {version}\r\n");
  for line in lines {
    let key = line.split_once(':').map_or(line, |(name, _)| name.trim());
    if key.eq_ignore_ascii_case("proxy-authorization") {
      continue;
    }
    if managed {
      if key.eq_ignore_ascii_case("connection") || key.eq_ignore_ascii_case("proxy-connection")
        || key.eq_ignore_ascii_case("keep-alive")
      {
        continue;
      }
      if key.eq_ignore_ascii_case("upgrade") {
        if !upgrade {
          continue;
        }
      } else if options.contains(&key.to_ascii_lowercase()) {
        continue;
      }
    }
    rebuilt.push_str(line);
    rebuilt.push_str("\r\n");
  }
  if managed {
    rebuilt.push_str(if upgrade {
      "Connection: upgrade\r\n"
    } else {
      "Connection: close\r\nProxy-Connection: close\r\n"
    });
  }
  if let Some(auth) = build_basic_auth_header(proxy) {
    rebuilt.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
  }
  rebuilt.push_str("\r\n");
  Ok(rebuilt)
}

async fn connect_upstream_for_request(
  upstream: &url::Url,
  head_str: &str,
  method: &str,
  target: &str,
  version: &str,
) -> Result<(TcpStream, bool, Vec<u8>), String> {
  connect_upstream_for_request_with_timeout(upstream, head_str, method, target, version, CONNECT_TIMEOUT).await
}

async fn connect_upstream_for_request_with_timeout(
  upstream: &url::Url,
  head_str: &str,
  method: &str,
  target: &str,
  version: &str,
  connect_timeout: Duration,
) -> Result<(TcpStream, bool, Vec<u8>), String> {
  let effective_upstream = expand_per_connection_rand_placeholder(upstream);
  let upstream = effective_upstream.as_ref();
  tokio::time::timeout(connect_timeout, async move {
    if method.eq_ignore_ascii_case("CONNECT") {
      let (target_host, target_port) = split_host_port(target, 443)?;
      let mut remote = connect_upstream_tcp_with_timeout(upstream, connect_timeout).await?;
      if upstream.scheme() == "http" {
        let authority = format_host_port(&target_host, target_port);
        let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
        if let Some(auth) = build_basic_auth_header(upstream) {
          req.push_str(&format!("Proxy-Authorization: {auth}\r\n"));
        }
        req.push_str("\r\n");
        remote
          .write_all(req.as_bytes())
          .await
          .map_err(|e| format!("发送上游 CONNECT 失败: {e}"))?;
        let (resp_buf, resp_end) = read_http_head(&mut remote).await?;
        let status_line = std::str::from_utf8(&resp_buf[..resp_end])
          .unwrap_or_default()
          .lines()
          .next()
          .unwrap_or_default();
        let code = status_line
          .split_whitespace()
          .nth(1)
          .and_then(|s| s.parse::<u16>().ok())
          .unwrap_or(0);
        if !(200..300).contains(&code) {
          return Err(format!("上游 HTTP 代理拒绝 CONNECT: {status_line}"));
        }
        return Ok((remote, true, resp_buf[resp_end..].to_vec()));
      } else {
        socks5_handshake_connect(&mut remote, upstream, &target_host, target_port).await?;
        return Ok((remote, true, Vec::new()));
      }
    }

    let parsed_target = url::Url::parse(target).map_err(|_| "不支持的明文代理请求目标".to_string())?;
    let target_host = parsed_target
      .host_str()
      .ok_or_else(|| "明文请求缺少目标主机".to_string())?
      .to_string();
    let target_port = parsed_target.port_or_known_default().unwrap_or(80);
    let mut remote = connect_upstream_tcp_with_timeout(upstream, connect_timeout).await?;
    if upstream.scheme() == "http" {
      let rebuilt = rebuild_proxy_request(upstream, head_str, method, target, version)?;
      remote.write_all(rebuilt.as_bytes()).await.map_err(|e| e.to_string())?;
    } else {
      socks5_handshake_connect(&mut remote, upstream, &target_host, target_port).await?;
      let lines = head_str.split("\r\n").skip(1);
      let path_and_query = match parsed_target.query() {
        Some(q) => format!("{}?{q}", parsed_target.path()),
        None => parsed_target.path().to_string(),
      };
      let mut rebuilt = format!("{method} {path_and_query} {version}\r\n");
      for line in lines {
        if line.is_empty() {
          break;
        }
        if line.to_ascii_lowercase().starts_with("proxy-connection:") {
          continue;
        }
        rebuilt.push_str(line);
        rebuilt.push_str("\r\n");
      }
      rebuilt.push_str("\r\n");
      remote.write_all(rebuilt.as_bytes()).await.map_err(|e| e.to_string())?;
    }

    Ok((remote, false, Vec::new()))
  })
  .await
  .map_err(|_| "代理节点连接或握手超时".to_string())?
}

async fn finish_tunnel(
  mut client: TcpStream,
  mut remote: TcpStream,
  send_200: bool,
  extra_downstream: Vec<u8>,
  extra_upstream: &[u8],
) -> Result<(u64, u64), String> {
  if send_200 {
    client
      .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
      .await
      .map_err(|e| format!("响应本地 CONNECT 失败: {e}"))?;
  }
  if !extra_upstream.is_empty() {
    remote.write_all(extra_upstream).await.map_err(|e| e.to_string())?;
  }
  if !extra_downstream.is_empty() {
    client.write_all(&extra_downstream).await.map_err(|e| e.to_string())?;
  }
  let (c2r, r2c) = tokio::io::copy_bidirectional(&mut client, &mut remote)
    .await
    .unwrap_or((0, 0));
  Ok((
    c2r.saturating_add(extra_upstream.len() as u64),
    r2c.saturating_add(extra_downstream.len() as u64),
  ))
}

async fn handle_client(mut client: TcpStream, upstream: url::Url) -> Result<(), String> {
  let _ = client.set_nodelay(true);
  let (buf, head_end) = read_http_head(&mut client).await?;
  let head_str = std::str::from_utf8(&buf[..head_end]).map_err(|_| "HTTP 请求头非 UTF-8".to_string())?;
  let request_line = head_str.split("\r\n").next().ok_or_else(|| "缺少 HTTP 请求行".to_string())?;
  let mut parts = request_line.split_whitespace();
  let method = parts.next().ok_or_else(|| "缺少 HTTP 方法".to_string())?;
  let target = parts.next().ok_or_else(|| "缺少请求目标".to_string())?;
  let version = parts.next().unwrap_or("HTTP/1.1");
  let extra_bytes = &buf[head_end..];

  match connect_upstream_for_request(&upstream, head_str, method, target, version).await {
    Ok((remote, send_200, extra_downstream)) => {
      finish_tunnel(client, remote, send_200, extra_downstream, extra_bytes)
        .await
        .map(|_| ())
    }
    Err(err) => {
      if method.eq_ignore_ascii_case("CONNECT") {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
      }
      Err(err)
    }
  }
}

async fn handle_chained_client(
  mut client: TcpStream,
  upstream_lock: Arc<RwLock<ChainedUpstreamState>>,
) -> Result<(), String> {
  let _ = client.set_nodelay(true);
  let (buf, head_end) = read_http_head(&mut client).await?;
  let head_str = std::str::from_utf8(&buf[..head_end]).map_err(|_| "HTTP 请求头非 UTF-8".to_string())?;
  let request_line = head_str.split("\r\n").next().ok_or_else(|| "缺少 HTTP 请求行".to_string())?;
  let mut parts = request_line.split_whitespace();
  let method = parts.next().ok_or_else(|| "缺少 HTTP 方法".to_string())?;
  let target = parts.next().ok_or_else(|| "缺少请求目标".to_string())?;
  let version = parts.next().unwrap_or("HTTP/1.1");
  let extra_bytes = &buf[head_end..];

  let upstream = { upstream_lock.read().await.upstream.clone() };
  let Some(upstream) = upstream else {
    let _ = client
      .write_all(b"HTTP/1.1 502 Bad Gateway\r\nX-Proxy-Chain-Error: upstream-unready\r\n\r\n")
      .await;
    return Err("链式前置上游尚未就绪，已阻止直连".to_string());
  };

  match connect_upstream_for_request(&upstream, head_str, method, target, version).await {
    Ok((remote, send_200, extra_downstream)) => {
      finish_tunnel(client, remote, send_200, extra_downstream, extra_bytes)
        .await
        .map(|_| ())
    }
    Err(err) => {
      if method.eq_ignore_ascii_case("CONNECT") {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
      }
      Err(err)
    }
  }
}

async fn handle_pool_client(mut client: TcpStream, state: Arc<RwLock<PoolRouteState>>) -> Result<(), String> {
  let _ = client.set_nodelay(true);
  let (buf, head_end) = read_http_head(&mut client).await?;
  let head_str = std::str::from_utf8(&buf[..head_end]).map_err(|_| "HTTP 请求头非 UTF-8".to_string())?;
  let request_line = head_str.split("\r\n").next().ok_or_else(|| "缺少 HTTP 请求行".to_string())?;
  let mut parts = request_line.split_whitespace();
  let method = parts.next().ok_or_else(|| "缺少 HTTP 方法".to_string())?;
  let target = parts.next().ok_or_else(|| "缺少请求目标".to_string())?;
  let version = parts.next().unwrap_or("HTTP/1.1");
  let extra_bytes = &buf[head_end..];

  // Keep bad requests out of health checks, cooldowns and round-robin state.
  if !method.eq_ignore_ascii_case("CONNECT") {
    if let Err(reason) = managed_http_options(head_str) {
      if state.read().await.proxies.iter().any(is_pool_endpoint) {
        let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").await;
        return Err(reason);
      }
    }
  }
  automatic::prepare(&state).await;
  let (mut revision, candidates, deadline) = {
    let mut guard = state.write().await;
    guard.selection_started();
    let candidates = guard.candidate_indices().into_iter()
      .map(|idx| (idx, guard.proxies[idx].clone()))
      .collect::<Vec<_>>();
    let deadline = guard.selection.as_ref().map(|_| Instant::now() + CONNECT_TIMEOUT);
    (guard.route_revision, candidates, deadline)
  };

  if candidates.is_empty() {
    let _ = client
      .write_all(b"HTTP/1.1 502 Bad Gateway\r\nX-Proxy-Pool-Error: all-upstreams-unavailable\r\n\r\n")
      .await;
    return Err("代理池内所有节点均不可用，已拦截直连".to_string());
  }

  let connect_timeout = if candidates.len() > 1 {
    POOL_FAILOVER_CONNECT_TIMEOUT
  } else {
    CONNECT_TIMEOUT
  };
  let can_failover = candidates.len() > 1;
  let mut client_200_sent = false;
  let mut buffered_client_chunk: Option<Vec<u8>> = None;

  for (idx, upstream) in candidates {
    // Bound retries across a large automatic pool. Exhausting this budget
    // follows the same fail-closed path as exhausting all candidates.
    let connect_timeout = deadline.map_or(connect_timeout, |end| {
      end.saturating_duration_since(Instant::now()).min(connect_timeout)
    });
    if connect_timeout.is_zero() { break; }
    match connect_upstream_for_request_with_timeout(
      &upstream,
      head_str,
      method,
      target,
      version,
      connect_timeout,
    )
    .await
    {
      Ok((mut remote, send_200, extra_downstream)) => {
        {
          let mut guard = state.write().await;
          guard.mark_success(revision, idx);
        }
        if send_200 {
          if !client_200_sent {
            client
              .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
              .await
              .map_err(|e| format!("响应本地 CONNECT 失败: {e}"))?;
            client_200_sent = true;
          }
          if !extra_downstream.is_empty() {
            let init_up = buffered_client_chunk.as_deref().unwrap_or(extra_bytes);
            if !init_up.is_empty() {
              remote.write_all(init_up).await.map_err(|e| e.to_string())?;
            }
            client.write_all(&extra_downstream).await.map_err(|e| e.to_string())?;
            let _ = tokio::io::copy_bidirectional(&mut client, &mut remote).await;
            return Ok(());
          }
          if can_failover {
            if buffered_client_chunk.is_none() {
              if !extra_bytes.is_empty() {
                buffered_client_chunk = Some(extra_bytes.to_vec());
              } else {
                let mut init_buf = [0u8; 8192];
                match tokio::time::timeout(Duration::from_millis(200), client.read(&mut init_buf)).await {
                  Ok(Ok(n)) if n > 0 => {
                    buffered_client_chunk = Some(init_buf[..n].to_vec());
                  }
                  Ok(Ok(_)) => return Ok(()),
                  Ok(Err(e)) => return Err(format!("读取客户端首包失败: {e}")),
                  Err(_) => {}
                }
              }
            }
            if let Some(ref first_chunk) = buffered_client_chunk {
              // A fragmented handshake needs more upstream bytes before it can answer.
              // Once more data arrives, commit this tunnel rather than replaying a prefix.
              let first_byte_timeout = deadline.map_or(connect_timeout, |end| {
                end.saturating_duration_since(Instant::now()).min(connect_timeout)
              });
              if first_byte_timeout.is_zero() { break; }
              let probe_ok = tokio::time::timeout(first_byte_timeout, async {
                remote.write_all(first_chunk).await?;
                let mut upstream = [0u8; 1];
                let mut downstream = [0u8; 1];
                tokio::select! {
                  biased;
                  _ = client.peek(&mut upstream) => Ok(true),
                  response = remote.peek(&mut downstream) => response.map(|n| n > 0),
                }
              })
              .await;
              match probe_ok {
                Ok(Ok(true)) => return finish_tunnel(client, remote, false, Vec::new(), &[]).await.map(|_| ()),
                _ => {
                  let mut guard = state.write().await;
                  // Another request may already have switched the route. Its
                  // index no longer applies, but this request should still try
                  // the remaining candidates before giving up.
                  if guard.route_revision == revision {
                    guard.mark_immediate_cooldown(revision, idx);
                    revision = guard.route_revision;
                  }
                  continue;
                }
              }
            } else {
              let res = finish_tunnel(client, remote, false, Vec::new(), &[]).await;
              if let Ok((c2r, r2c)) = res {
                if c2r > 0 && r2c == 0 {
                  let mut guard = state.write().await;
                  guard.mark_failure(revision, idx);
                }
              }
              return res.map(|_| ());
            }
          } else {
            let res = finish_tunnel(client, remote, false, extra_downstream, extra_bytes).await;
            if let Ok((c2r, r2c)) = res {
              if c2r > 0 && r2c == 0 {
                let mut guard = state.write().await;
                guard.mark_failure(revision, idx);
              }
            }
            return res.map(|_| ());
          }
        } else {
          let res = finish_tunnel(client, remote, false, extra_downstream, extra_bytes).await;
          if let Ok((c2r, r2c)) = res {
            if c2r > 0 && r2c == 0 {
              let mut guard = state.write().await;
              guard.mark_failure(revision, idx);
            }
          }
          return res.map(|_| ());
        }
      }
      Err(_) => {
        let mut guard = state.write().await;
        if guard.route_revision == revision {
          guard.mark_failure(revision, idx);
          revision = guard.route_revision;
        }
      }
    }
  }

  if !client_200_sent {
    let _ = client
      .write_all(b"HTTP/1.1 502 Bad Gateway\r\nX-Proxy-Pool-Error: failover-exhausted\r\n\r\n")
      .await;
  }
  Err("代理池节点连接全部失败，已阻止直连".to_string())
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::net::SocketAddr;

  #[cfg(desktop)]
  #[test]
  fn managed_proxy_plain_http_does_not_reuse_a_stream_without_fresh_auth() {
    let managed = local_pool_url(10000).unwrap();
    let generic = url::Url::parse("http://demo:example@127.0.0.1:10001").unwrap();
    let request = "GET http://fixture.invalid/ HTTP/1.1\r\nHost: fixture.invalid\r\nCONNECTION: keep-alive\r\nProxy-Connection: keep-alive\r\nProxy-Authorization: Basic discarded\r\n\r\n";
    let rebuilt = rebuild_proxy_request(&managed, request, "GET", "http://fixture.invalid/", "HTTP/1.1").unwrap();
    let lower = rebuilt.to_ascii_lowercase();
    assert_eq!(lower.matches("proxy-authorization:").count(), 1);
    assert!(!lower.contains("discarded"));
    assert!(!lower.contains("keep-alive"));
    assert!(lower.contains("\r\nconnection: close\r\n"));
    assert!(lower.contains("\r\nproxy-connection: close\r\n"));
    let old = rebuild_proxy_request(&generic, request, "GET", "http://fixture.invalid/", "HTTP/1.1").unwrap();
    assert!(old.contains("CONNECTION: keep-alive"));
    assert!(!old.contains("discarded"));
    let upgrade = "GET http://fixture.invalid/ws HTTP/1.1\r\nHost: fixture.invalid\r\nConnection: upgrade\r\nUpgrade: websocket\r\n\r\n";
    let websocket = rebuild_proxy_request(&managed, upgrade, "GET", "http://fixture.invalid/ws", "HTTP/1.1").unwrap();
    assert!(websocket.contains("Connection: upgrade\r\n"));
    assert!(!websocket.contains("Connection: close"));
    let ordinary = request.replace("CONNECTION: keep-alive", "CONNECTION: keep-alive, X-Private\r\nX-Private: marker\r\nUpgrade: websocket");
    let head = rebuild_proxy_request(&managed, &ordinary, "GET", "http://fixture.invalid/", "HTTP/1.1").unwrap();
    assert!(head.contains("Connection: close"));
    assert!(!head.contains("marker") && !head.contains("Upgrade:"));
    let ambiguous = ordinary.replace("X-Private", "Content-Length");
    assert!(rebuild_proxy_request(&managed, &ambiguous, "GET", "http://fixture.invalid/", "HTTP/1.1").is_err());
  }

  #[cfg(desktop)]
  #[test]
  fn managed_proxy_probe_and_protocol_clients_avoid_unnecessary_listeners() {
    let managed = local_pool_url(10000).unwrap();
    let ordinary = url::Url::parse("http://alice:demo@127.0.0.1:10001").unwrap();
    assert!(needs_local_bridge(&managed));
    assert!(needs_local_bridge(&ordinary));
    assert!(!is_pool_endpoint(&ordinary));
    let ephemeral = resolve_ephemeral_local_http_proxy(&managed).unwrap();
    assert!(ephemeral.url() == &managed);
    assert!(ephemeral.shutdown_tx.is_none());
    assert!(resolve_local_http_proxy(&managed).unwrap() == managed);
  }

  #[cfg(desktop)]
  #[tokio::test]
  async fn invalid_hop_header_is_a_client_error_and_does_not_cool_down_nodes() {
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = unused.local_addr().unwrap().port();
    let routes = vec![local_pool_url(port).unwrap(), local_pool_url(port).unwrap()];
    let state = Arc::new(RwLock::new(PoolRouteState::new("bad-client", "pool", routes, None, true)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for _ in 0..2 {
      let mut client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
      let (stream, _) = listener.accept().await.unwrap();
      client.write_all(b"GET http://fixture.invalid/ HTTP/1.1\r\nHost: fixture.invalid\r\nConnection: content-length\r\n\r\n").await.unwrap();
      assert!(handle_pool_client(stream, state.clone()).await.is_err());
      let (buf, _) = read_http_head(&mut client).await.unwrap();
      assert!(buf.starts_with(b"HTTP/1.1 400 "));
    }
    assert!(tokio::time::timeout(Duration::from_millis(40), unused.accept()).await.is_err());
    let guard = state.read().await;
    assert_eq!(guard.rr_cursor, guard.pinned_index);
    assert_eq!(guard.pinned_index, hash_pool_node_index("bad-client", 2));
    assert_eq!(guard.fail_counts, [0, 0]);
    assert!(guard.cooldown_until.iter().all(Option::is_none));
  }

  fn cached_bridge_for_test(last_seq: u64, active: usize, pinned: bool) -> CachedBridge {
    let (shutdown_tx, _shutdown_rx) = watch::channel(false);
    CachedBridge {
      local_url: url::Url::parse("http://127.0.0.1:1").unwrap(),
      last_activity_seq: Arc::new(AtomicU64::new(last_seq)),
      active_conns: Arc::new(AtomicUsize::new(active)),
      shutdown_tx,
      pinned,
    }
  }

  #[test]
  fn eviction_never_picks_a_bridge_a_webview_was_configured_with() {
    let mut map = HashMap::new();
    // 网页创建时把这个本地端口写进了自己的代理配置，之后一直闲着：最旧但不能关。
    map.insert("webview-idle-oldest".to_string(), cached_bridge_for_test(1, 0, true));
    map.insert("busy".to_string(), cached_bridge_for_test(2, 1, false));
    map.insert("probe-idle".to_string(), cached_bridge_for_test(3, 0, false));
    map.insert("probe-idle-newer".to_string(), cached_bridge_for_test(4, 0, false));
    assert_eq!(pick_evictable_bridge(&map).as_deref(), Some("probe-idle"));

    map.remove("probe-idle");
    map.remove("probe-idle-newer");
    assert_eq!(pick_evictable_bridge(&map), None, "pinned or busy bridges must stay open");
  }

  #[tokio::test]
  async fn pinning_an_existing_bridge_keeps_its_address_and_protects_it() {
    let upstream = url::Url::parse(&format!(
      "socks5://127.0.0.1:9/?pin-test={}",
      uuid::Uuid::new_v4().simple()
    ))
    .unwrap();
    let first = resolve_local_http_proxy(&upstream).unwrap();
    let pinned = resolve_pinned_local_http_proxy(&upstream).unwrap();
    assert_eq!(first, pinned, "the webview must reuse the already running bridge");
    let again = resolve_local_http_proxy(&upstream).unwrap();
    assert_eq!(first, again);
    let still_pinned = BRIDGE_MAP
      .get()
      .unwrap()
      .lock()
      .unwrap()
      .get(upstream.as_str())
      .map(|entry| entry.pinned);
    assert_eq!(still_pinned, Some(true), "a plain lookup must not unpin the bridge");
  }

  #[tokio::test]
  async fn pinned_mobile_bridge_hides_upstream_scheme_and_credentials() {
    for raw in [
      "http://alice:secret@127.0.0.1:18080",
      "socks5://alice:secret@127.0.0.1:18081",
    ] {
      let upstream = url::Url::parse(&format!("{raw}?pin-test={}", uuid::Uuid::new_v4().simple()))
        .unwrap();
      let local = resolve_pinned_local_http_proxy(&upstream).unwrap();
      assert_eq!(local.scheme(), "http");
      assert!(matches!(local.host_str(), Some("127.0.0.1" | "localhost")));
      assert!(local.username().is_empty());
      assert!(local.password().is_none());
      assert!(local.path().is_empty() || local.path() == "/");
      assert!(local.query().is_none());
    }
  }

  #[tokio::test]
  async fn bridge_listener_survives_queued_resets_and_accepts_the_next_clients() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut attempts = 0;
    for _ in 0..2 {
      let client = TcpStream::connect(addr).await.unwrap();
      let accepted = accept_bridge_client(|| {
        attempts += 1;
        let attempt = attempts;
        let listener = &listener;
        async move {
          match attempt {
            1 => Err(std::io::ErrorKind::ConnectionReset.into()),
            2 => Err(std::io::ErrorKind::ConnectionAborted.into()),
            _ => listener.accept().await,
          }
        }
      });
      let stream = tokio::time::timeout(Duration::from_secs(2), accepted).await.unwrap();
      assert_eq!(stream.peer_addr().unwrap(), client.local_addr().unwrap());
    }
    assert_eq!(attempts, 4);
  }

  async fn spawn_mock_socks5(require_auth: Option<(&'static str, &'static str)>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
      let (mut sock, _) = listener.accept().await.unwrap();
      let mut head = [0u8; 2];
      sock.read_exact(&mut head).await.unwrap();
      let mut methods = vec![0u8; head[1] as usize];
      sock.read_exact(&mut methods).await.unwrap();
      if let Some((expected_user, expected_pass)) = require_auth {
        assert!(methods.contains(&0x02));
        sock.write_all(&[0x05, 0x02]).await.unwrap();
        let mut ver_ulen = [0u8; 2];
        sock.read_exact(&mut ver_ulen).await.unwrap();
        let mut u = vec![0u8; ver_ulen[1] as usize];
        sock.read_exact(&mut u).await.unwrap();
        let mut plen = [0u8; 1];
        sock.read_exact(&mut plen).await.unwrap();
        let mut p = vec![0u8; plen[0] as usize];
        sock.read_exact(&mut p).await.unwrap();
        let ok = u == expected_user.as_bytes() && p == expected_pass.as_bytes();
        sock.write_all(&[0x01, if ok { 0x00 } else { 0x01 }]).await.unwrap();
        if !ok {
          return;
        }
      } else {
        sock.write_all(&[0x05, 0x00]).await.unwrap();
      }
      let mut req_head = [0u8; 4];
      sock.read_exact(&mut req_head).await.unwrap();
      match req_head[3] {
        0x01 => {
          let mut skip = [0u8; 6];
          sock.read_exact(&mut skip).await.unwrap();
        }
        0x03 => {
          let mut len = [0u8; 1];
          sock.read_exact(&mut len).await.unwrap();
          let mut skip = vec![0u8; len[0] as usize + 2];
          sock.read_exact(&mut skip).await.unwrap();
        }
        _ => panic!("unexpected atyp"),
      }
      sock.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0]).await.unwrap();
      let mut payload = [0u8; 4];
      sock.read_exact(&mut payload).await.unwrap();
      assert_eq!(&payload, b"PING");
      sock.write_all(b"PONG").await.unwrap();
    });
    addr
  }

  #[tokio::test]
  async fn socks5_bridge_supports_no_auth_and_user_pass_auth() {
    for (auth, url_prefix) in [
      (None, "socks5://".to_string()),
      (Some(("alice", "s3cr@t")), "socks5://alice:s3cr%40t@".to_string()),
    ] {
      let mock_addr = spawn_mock_socks5(auth).await;
      let upstream = url::Url::parse(&format!("{url_prefix}{mock_addr}")).unwrap();
      let local_proxy = resolve_local_http_proxy(&upstream).unwrap();
      assert_eq!(local_proxy.scheme(), "http");

      let mut stream = TcpStream::connect(format!(
        "127.0.0.1:{}",
        local_proxy.port().unwrap()
      ))
      .await
      .unwrap();
      stream
        .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
        .await
        .unwrap();
      let (resp, end) = read_http_head(&mut stream).await.unwrap();
      assert!(std::str::from_utf8(&resp[..end]).unwrap().contains("200"));

      stream.write_all(b"PING").await.unwrap();
      let mut pong = [0u8; 4];
      stream.read_exact(&mut pong).await.unwrap();
      assert_eq!(&pong, b"PONG");
    }
  }

  #[tokio::test]
  async fn pool_router_fails_over_and_blocks_direct_when_all_dead() {
    let dead_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_addr = dead_listener.local_addr().unwrap();
    drop(dead_listener);

    let live_addr = spawn_mock_socks5(None).await;
    let dead_url = url::Url::parse(&format!("socks5://{dead_addr}")).unwrap();
    let live_url = url::Url::parse(&format!("socks5://{live_addr}")).unwrap();

    let local_pool = resolve_pool_http_proxy(
      "acc-pool-test",
      "pool-1",
      vec![dead_url.clone(), live_url],
      None,
      false,
    )
    .unwrap();

    let mut stream = TcpStream::connect(format!("127.0.0.1:{}", local_pool.port().unwrap()))
      .await
      .unwrap();
    stream
      .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
      .await
      .unwrap();
    let (resp, end) = read_http_head(&mut stream).await.unwrap();
    assert!(std::str::from_utf8(&resp[..end]).unwrap().contains("200"));
    stream.write_all(b"PING").await.unwrap();
    let mut pong = [0u8; 4];
    stream.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"PONG");

    sync_pool_routes("pool-1", &[dead_url], false);
    let mut blocked_stream = TcpStream::connect(format!("127.0.0.1:{}", local_pool.port().unwrap()))
      .await
      .unwrap();
    blocked_stream
      .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
      .await
      .unwrap();
    let (fail_resp, fail_end) = read_http_head(&mut blocked_stream).await.unwrap();
    assert!(std::str::from_utf8(&fail_resp[..fail_end]).unwrap().contains("502"));
  }

  #[tokio::test]
  async fn pool_router_respects_preferred_index_pinning_and_dynamic_rotation() {
    let url_a = url::Url::parse("socks5://127.0.0.1:19001").unwrap();
    let url_b = url::Url::parse("socks5://127.0.0.1:19002").unwrap();
    let mut st = PoolRouteState::new("acc-pin", "pool-pin", vec![url_a.clone(), url_b.clone()], Some(1), false);
    assert_eq!(st.pinned_index, 1);
    assert!(st.manual_pinned);
    assert_eq!(st.candidate_indices().first().copied(), Some(1));

    st.update_proxies(Some("acc-pin"), "pool-pin", vec![url_a.clone(), url_b.clone()], Some(Some(0)), false);
    assert_eq!(st.pinned_index, 0);
    assert!(st.manual_pinned);

    let mut dyn_st = PoolRouteState::new("acc-dyn", "pool-dyn", vec![url_a, url_b], None, true);
    let first = dyn_st.candidate_indices().first().copied().unwrap();
    let second = dyn_st.candidate_indices().first().copied().unwrap();
    assert_ne!(first, second);

    let tpl_url = url::Url::parse("socks5://user-session-%7Brand%7D:pass@us.novproxy.io:1000").unwrap();
    let e1 = expand_per_connection_rand_placeholder(&tpl_url).into_owned();
    let e2 = expand_per_connection_rand_placeholder(&tpl_url).into_owned();
    assert!(!e1.as_str().contains("7B") && !e1.as_str().contains("{rand}"));
    assert_ne!(e1.username(), e2.username());
  }

  #[test]
  fn late_route_results_cannot_restore_a_previous_node_or_penalize_its_replacement() {
    let a = url::Url::parse("http://127.0.0.1:19001").unwrap();
    let b = url::Url::parse("http://127.0.0.1:19002").unwrap();
    let nodes = vec![a.clone(), b.clone()];
    let mut st = PoolRouteState::new("switch", "pool", nodes.clone(), Some(0), false);
    let old = st.route_revision;
    st.mark_success(old, 0);
    st.update_proxies(Some("switch"), "pool", nodes.clone(), Some(Some(1)), false);
    st.mark_success(old, 0);
    assert_eq!(st.last_active_url, Some(b.clone()));
    assert_eq!(st.candidate_indices(), vec![1]);
    let current = st.route_revision;
    st.update_proxies(Some("switch"), "pool", nodes, Some(Some(1)), false);
    assert_eq!(st.route_revision, current);
    st.update_proxies(Some("switch"), "pool", vec![b.clone(), a], Some(Some(0)), false);
    st.mark_immediate_cooldown(old, 0);
    st.mark_failure(old, 0);
    st.mark_success(current, 1);
    assert_eq!(st.last_active_url, Some(b));
    assert_eq!(st.fail_counts, vec![0, 0]);
    assert!(st.cooldown_until.iter().all(Option::is_none));
    st.mark_failure(st.route_revision, 0);
    assert_eq!(st.fail_counts[0], 1);
    let reordered = st.proxies.clone();
    st.update_proxies(Some("switch"), "pool", reordered, Some(None), false);
    assert!(!st.manual_pinned);
    assert_eq!(st.last_active_url.as_ref(), st.proxies.get(st.pinned_index));
  }

  #[tokio::test]
  async fn manual_pinned_node_never_fails_over_to_other_nodes() {
    let url_a = url::Url::parse("socks5://127.0.0.1:19011").unwrap();
    let url_b = url::Url::parse("socks5://127.0.0.1:19012").unwrap();
    let mut st = PoolRouteState::new("acc-sticky", "pool-sticky", vec![url_a, url_b], Some(1), false);
    assert_eq!(st.candidate_indices(), vec![1]);
    for _ in 0..(POOL_FAIL_THRESHOLD + 2) {
      st.mark_failure(st.route_revision, 1);
    }
    // Even after repeated failures, a manually pinned node must NOT drift to another node/region.
    assert_eq!(st.candidate_indices(), vec![1]);
  }

  #[tokio::test]
  async fn pool_failover_timeout_covers_http_connect_handshake_stall() {
    let stall_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stall_addr = stall_listener.local_addr().unwrap();
    let stall_task = tokio::spawn(async move {
      let mut held = Vec::new();
      while let Ok((sock, _)) = stall_listener.accept().await {
        held.push(sock);
      }
    });

    let live_addr = spawn_mock_socks5(None).await;
    let stall_url = url::Url::parse(&format!("http://{stall_addr}")).unwrap();
    let live_url = url::Url::parse(&format!("socks5://{live_addr}")).unwrap();

    let mut st = PoolRouteState::new("acc-stall", "pool-stall", vec![stall_url.clone(), live_url.clone()], None, false);
    st.pinned_index = 0;
    assert_eq!(st.candidate_indices(), vec![0, 1]);

    // Direct call to connect_upstream_for_request_with_timeout must enforce handshake timeout.
    let err = connect_upstream_for_request_with_timeout(
      &stall_url,
      "CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n",
      "CONNECT",
      "example.com:443",
      "HTTP/1.1",
      Duration::from_millis(250),
    )
    .await;
    assert!(err.is_err());

    // Simulate pool router marking stalled node failed and falling back to live node.
    let local_pool = resolve_pool_http_proxy(
      "acc-stall-pool",
      "pool-stall",
      vec![stall_url, live_url.clone()],
      None,
      false,
    )
    .unwrap();
    {
      let map = POOL_ACCOUNT_MAP.get().unwrap().lock().unwrap();
      let (_, st_arc, _) = map.get("acc-stall-pool").unwrap();
      let mut w = st_arc.try_write().unwrap();
      w.pinned_index = 0;
    }

    let start = Instant::now();
    let mut stream = TcpStream::connect(format!("127.0.0.1:{}", local_pool.port().unwrap()))
      .await
      .unwrap();
    stream
      .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
      .await
      .unwrap();
    let (resp, end) = read_http_head(&mut stream).await.unwrap();
    assert!(std::str::from_utf8(&resp[..end]).unwrap().contains("200"));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(get_account_active_pool_proxy("acc-stall-pool"), Some(live_url));
    stall_task.abort();
  }

  #[test]
  fn update_proxies_preserves_fail_counts_and_cooldowns_when_unchanged_or_reordered() {
    let u1 = url::Url::parse("http://127.0.0.1:21001").unwrap();
    let u2 = url::Url::parse("http://127.0.0.1:21002").unwrap();
    let u3 = url::Url::parse("http://127.0.0.1:21003").unwrap();
    let mut st = PoolRouteState::new("acc-cool", "pool-cool", vec![u1.clone(), u2.clone()], None, false);
    st.mark_failure(st.route_revision, 0);
    st.mark_failure(st.route_revision, 0);
    assert!(st.cooldown_until[0].is_some());

    // Repeating exact same config must preserve fail count & cooldown.
    st.update_proxies(Some("acc-cool"), "pool-cool", vec![u1.clone(), u2.clone()], Some(None), false);
    assert_eq!(st.fail_counts[0], 2);
    assert!(st.cooldown_until[0].is_some());

    // Adding a new node keeps existing node cooldown by URL.
    st.update_proxies(Some("acc-cool"), "pool-cool", vec![u2, u1, u3], Some(None), false);
    assert_eq!(st.fail_counts[1], 2);
    assert!(st.cooldown_until[1].is_some());
    assert_eq!(st.fail_counts[2], 0);
    assert!(st.cooldown_until[2].is_none());
  }

  #[tokio::test]
  async fn chained_account_listener_stays_stable_across_upstream_port_rotations() {
    let first_addr = spawn_mock_socks5(None).await;
    let first_bridge = resolve_local_http_proxy(&url::Url::parse(&format!("socks5://{first_addr}")).unwrap()).unwrap();
    let stable_url = resolve_chained_account_http_proxy("acc-chain-stable", first_bridge).unwrap();

    let mut s1 = TcpStream::connect(format!("127.0.0.1:{}", stable_url.port().unwrap())).await.unwrap();
    s1.write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n").await.unwrap();
    let (r1, e1) = read_http_head(&mut s1).await.unwrap();
    assert!(std::str::from_utf8(&r1[..e1]).unwrap().contains("200"));
    s1.write_all(b"PING").await.unwrap();
    let mut p1 = [0u8; 4];
    s1.read_exact(&mut p1).await.unwrap();
    assert_eq!(&p1, b"PONG");

    // Rotate upstream to a second port, verify stable_url stays identical and forwards cleanly.
    let second_addr = spawn_mock_socks5(None).await;
    let second_bridge = resolve_local_http_proxy(&url::Url::parse(&format!("socks5://{second_addr}")).unwrap()).unwrap();
    let mut next_map = HashMap::new();
    next_map.insert("acc-chain-stable".to_string(), second_bridge);
    sync_all_chained_account_upstreams(&next_map);

    let stable_url_after = resolve_chained_account_http_proxy(
      "acc-chain-stable",
      next_map.get("acc-chain-stable").unwrap().clone(),
    )
    .unwrap();
    assert_eq!(stable_url, stable_url_after);

    let mut s2 = TcpStream::connect(format!("127.0.0.1:{}", stable_url.port().unwrap())).await.unwrap();
    s2.write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n").await.unwrap();
    let (r2, e2) = read_http_head(&mut s2).await.unwrap();
    assert!(std::str::from_utf8(&r2[..e2]).unwrap().contains("200"));
    s2.write_all(b"PING").await.unwrap();
    let mut p2 = [0u8; 4];
    s2.read_exact(&mut p2).await.unwrap();
    assert_eq!(&p2, b"PONG");
  }

  #[test]
  fn deleting_pinned_node_fails_closed_without_falling_back_to_other_pool_nodes() {
    let u1 = url::Url::parse("http://127.0.0.1:22001").unwrap();
    let u2 = url::Url::parse("http://127.0.0.1:22002").unwrap();
    let mut st = PoolRouteState::new("acc-pin-del", "pool-pin", vec![u1, u2], Some(1), false);
    assert!(st.manual_pinned);
    assert_eq!(st.candidate_indices(), vec![1]);

    // Deleting the pinned node yields empty routes (fail-closed) while retaining manual_pinned.
    st.update_proxies(Some("acc-pin-del"), "pool-pin", Vec::new(), Some(Some(0)), false);
    assert!(st.manual_pinned);
    assert!(st.candidate_indices().is_empty());
    assert!(st.last_active_url.is_none());
  }

  #[tokio::test]
  async fn pool_forwards_fragmented_connect_before_the_first_response() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = url::Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let (sent, received) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
      let (mut sock, _) = listener.accept().await.unwrap();
      read_http_head(&mut sock).await.unwrap();
      sock.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
      let mut first = [0; 4];
      sock.read_exact(&mut first).await.unwrap();
      assert_eq!(&first, b"part");
      sent.send(()).unwrap();
      let mut rest = vec![0; 9000];
      sock.read_exact(&mut rest).await.unwrap();
      assert!(rest.iter().all(|b| *b == 7));
      sock.write_all(b"done").await.unwrap();
    });
    let local = resolve_pool_http_proxy("acc-fragments", "pool-fragments",
      vec![upstream, url::Url::parse("http://127.0.0.1:1").unwrap()], None, false).unwrap();
    let state = POOL_ACCOUNT_MAP.get().unwrap().lock().unwrap()["acc-fragments"].1.clone();
    state.write().await.pinned_index = 0;
    let mut stream = TcpStream::connect(("127.0.0.1", local.port().unwrap())).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
      stream.write_all(b"CONNECT example.test:443 HTTP/1.1\r\n\r\n").await.unwrap();
      read_http_head(&mut stream).await.unwrap();
      stream.write_all(b"part").await.unwrap();
      received.await.unwrap();
      stream.write_all(&[7; 9000]).await.unwrap();
      let mut reply = [0; 4];
      stream.read_exact(&mut reply).await.unwrap();
      assert_eq!(&reply, b"done");
      server.await.unwrap();
    }).await.expect("the second fragment must reach the upstream before it replies");
  }

  #[tokio::test]
  async fn pool_router_fails_over_when_upstream_accepts_connect_then_eofs_before_first_byte() {
    let eof_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let eof_addr = eof_listener.local_addr().unwrap();
    let eof_task = tokio::spawn(async move {
      if let Ok((mut sock, _)) = eof_listener.accept().await {
        let _ = read_http_head(&mut sock).await;
        let _ = sock
          .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
          .await;
        let mut req_buf = [0u8; 64];
        let _ = sock.read(&mut req_buf).await;
        drop(sock);
      }
    });

    let live_addr = spawn_mock_socks5(None).await;
    let eof_url = url::Url::parse(&format!("http://{eof_addr}")).unwrap();
    let live_url = url::Url::parse(&format!("socks5://{live_addr}")).unwrap();

    let local_pool = resolve_pool_http_proxy(
      "acc-eof-failover",
      "pool-eof",
      vec![eof_url.clone(), live_url.clone()],
      None,
      false,
    )
    .unwrap();
    let st_arc = {
      let map = POOL_ACCOUNT_MAP.get().unwrap().lock().unwrap();
      let (_, st_arc, _) = map.get("acc-eof-failover").unwrap();
      Arc::clone(st_arc)
    };
    {
      let mut w = st_arc.write().await;
      w.pinned_index = 0;
    }

    let mut stream = TcpStream::connect(format!("127.0.0.1:{}", local_pool.port().unwrap()))
      .await
      .unwrap();
    stream
      .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
      .await
      .unwrap();
    let (resp, end) = read_http_head(&mut stream).await.unwrap();
    assert!(std::str::from_utf8(&resp[..end]).unwrap().contains("200"));

    stream.write_all(b"PING").await.unwrap();
    let mut pong = [0u8; 4];
    stream.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"PONG");
    assert_eq!(get_account_active_pool_proxy("acc-eof-failover"), Some(live_url));
    {
      let mut w = st_arc.write().await;
      assert!(w.cooldown_until[0].is_some());
      assert_eq!(w.candidate_indices(), vec![1]);
    }
    eof_task.abort();
  }
}
