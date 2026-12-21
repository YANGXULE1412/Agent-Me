use crate::{constant_time_eq, json_error, now_ms, sha256_hex, AppState};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{oneshot, Mutex};
use uuid::Uuid;

const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const SHARE_IDLE_EXPIRY_MS: u64 = 35_000;
const LATE_IN_FLIGHT_RETENTION_MS: u64 = 300_000;
const MAX_LATE_IN_FLIGHT_TOMBSTONES: usize = 128;
const MAX_POLL_BYTES: usize = 32 * 1024;

// Legacy desktops also expect a copy of the first job in "job".
fn poll_response(jobs: Vec<Value>, jobs_only: bool) -> Response {
  #[derive(serde::Serialize)]
  struct Poll<'a> {
    jobs: &'a [Value],
    #[serde(skip_serializing_if = "Option::is_none")]
    job: Option<&'a Value>,
  }
  let first = (!jobs_only).then(|| jobs.first().unwrap_or(&Value::Null));
  Json(Poll { jobs: &jobs, job: first }).into_response()
}

struct QueuedBrowserCall {
  id: String,
  job: Value,
  tx: oneshot::Sender<(bool, String)>,
}

struct InFlightBrowserCall {
  tx: Option<oneshot::Sender<(bool, String)>>,
  timed_out_at_ms: Option<u64>,
}

pub struct BrowserShareSlot {
  lease_id: String,
  host_account: String,
  background: bool,
  read_only: bool,
  last_seen_ms: u64,
  in_flight: HashMap<String, InFlightBrowserCall>,
  queue: VecDeque<QueuedBrowserCall>,
  poll_waiter: Option<PendingPoll>,
}

struct PendingPoll {
  tx: oneshot::Sender<Vec<Value>>,
  jobs_only: bool,
}

impl BrowserShareSlot {
  fn prune_stale_in_flight(&mut self, now: u64) {
    self.in_flight.retain(|_, call| {
      call
        .timed_out_at_ms
        .is_none_or(|ts| now.saturating_sub(ts) <= LATE_IN_FLIGHT_RETENTION_MS)
    });
    let tombstones: Vec<(String, u64)> = self
      .in_flight
      .iter()
      .filter_map(|(id, call)| {
        if call.tx.is_none() {
          Some((id.clone(), call.timed_out_at_ms.unwrap_or(0)))
        } else {
          None
        }
      })
      .collect();
    if tombstones.len() > MAX_LATE_IN_FLIGHT_TOMBSTONES {
      let mut sorted = tombstones;
      sorted.sort_by_key(|(_, ts)| *ts);
      let excess = sorted.len() - MAX_LATE_IN_FLIGHT_TOMBSTONES;
      for (id, _) in sorted.into_iter().take(excess) {
        self.in_flight.remove(&id);
      }
    }
  }

  fn take_next_poll_batch(&mut self, now: u64, jobs_only: bool) -> Vec<QueuedBrowserCall> {
    self.prune_stale_in_flight(now);
    let mut batch = Vec::new();
    let mut bytes = if jobs_only { br#"{"jobs":[]}"#.len() } else { br#"{"jobs":[],"job":}"#.len() };
    while let Some(call) = self.queue.pop_front() {
      let size = call.job.to_string().len();
      let cost = size + if !batch.is_empty() { 1 } else if jobs_only { 0 } else { size };
      if bytes + cost > MAX_POLL_BYTES {
        if batch.is_empty() {
          let _ = call.tx.send((true, "Browser command exceeds the device response limit.".into()));
          continue;
        }
        self.queue.push_front(call);
        break;
      }
      bytes += cost;
      batch.push(call);
    }
    batch
  }

  fn commit_in_flight_batch(&mut self, batch: Vec<QueuedBrowserCall>) -> Vec<Value> {
    let mut jobs = Vec::with_capacity(batch.len());
    for call in batch {
      jobs.push(call.job);
      self.in_flight.insert(
        call.id,
        InFlightBrowserCall {
          tx: Some(call.tx),
          timed_out_at_ms: None,
        },
      );
    }
    jobs
  }

  fn drain_queued_jobs(&mut self, now: u64, jobs_only: bool) -> Vec<Value> {
    let batch = self.take_next_poll_batch(now, jobs_only);
    self.commit_in_flight_batch(batch)
  }

  fn wake(&mut self, now: u64) {
    if !self.queue.is_empty() {
      if let Some(PendingPoll { tx, jobs_only }) = self.poll_waiter.take() {
        if tx.is_closed() {
          return;
        }
        let batch = self.take_next_poll_batch(now, jobs_only);
        if batch.is_empty() {
          self.poll_waiter = Some(PendingPoll { tx, jobs_only });
          return;
        }
        let jobs: Vec<Value> = batch.iter().map(|c| c.job.clone()).collect();
        match tx.send(jobs) {
          Ok(()) => {
            let _ = self.commit_in_flight_batch(batch);
          }
          Err(_) => {
            for call in batch.into_iter().rev() {
              self.queue.push_front(call);
            }
          }
        }
      }
    }
  }

  fn close(&mut self) {
    let msg = "AgentMe desktop disconnected or stopped sharing.".to_string();
    for (_, call) in self.in_flight.drain() {
      if let Some(tx) = call.tx {
        let _ = tx.send((true, msg.clone()));
      }
    }
    while let Some(item) = self.queue.pop_front() {
      let _ = item.tx.send((true, msg.clone()));
    }
    if let Some(waiter) = self.poll_waiter.take() {
      let _ = waiter.tx.send(Vec::new());
    }
  }
}

pub struct BrowserRelayHub {
  slots: Mutex<HashMap<String, BrowserShareSlot>>,
  call_timeout_ms: AtomicU64,
}

impl Default for BrowserRelayHub {
  fn default() -> Self {
    Self {
      slots: Mutex::new(HashMap::new()),
      call_timeout_ms: AtomicU64::new(20_000),
    }
  }
}

impl BrowserRelayHub {
  pub fn set_call_timeout_ms_for_test(&self, ms: u64) {
    self.call_timeout_ms.store(ms.max(10), Ordering::Relaxed);
  }

  pub fn call_timeout(&self) -> Duration {
    Duration::from_millis(self.call_timeout_ms.load(Ordering::Relaxed))
  }

  pub async fn clear_user(&self, user_id: &str) {
    let mut guard = self.slots.lock().await;
    if let Some(mut slot) = guard.remove(user_id) {
      slot.close();
    }
  }
}

fn valid_secret(raw: &str) -> bool {
  let len = raw.len();
  (32..=160).contains(&len)
    && raw
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
  headers
    .get(header::AUTHORIZATION)
    .and_then(|v| v.to_str().ok())
    .and_then(|s| s.strip_prefix("Bearer "))
    .map(str::trim)
    .filter(|s| valid_secret(s))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterPairingMemberBody {
  pub account: String,
  #[serde(alias = "muse_key")]
  pub muse_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterPairingBody {
  pub device_key: String,
  pub muse_key: String,
  #[serde(default = "default_true")]
  pub read_only: bool,
  #[serde(default = "default_true")]
  pub background: bool,
  #[serde(default)]
  pub account: Option<String>,
  #[serde(default)]
  pub members: Option<Vec<RegisterPairingMemberBody>>,
}

fn default_true() -> bool {
  true
}

fn check_hash_cross_user_conflict(
  conn: &rusqlite::Connection,
  user_id: &str,
  key_hash: &str,
) -> Result<bool, rusqlite::Error> {
  let in_pairings: Option<String> = conn
    .query_row(
      "SELECT user_id FROM browser_pairings WHERE (device_key_hash = ?1 OR muse_key_hash = ?1) AND user_id != ?2 LIMIT 1",
      params![key_hash, user_id],
      |r| r.get(0),
    )
    .optional()?;
  if in_pairings.is_some() {
    return Ok(true);
  }
  let in_members: Option<String> = conn
    .query_row(
      "SELECT user_id FROM browser_pairing_members WHERE muse_key_hash = ?1 AND user_id != ?2 LIMIT 1",
      params![key_hash, user_id],
      |r| r.get(0),
    )
    .optional()?;
  Ok(in_members.is_some())
}

pub async fn register_browser_device_handler(
  State(state): State<Arc<AppState>>,
  headers: HeaderMap,
  Json(body): Json<RegisterPairingBody>,
) -> Response {
  let authed = match crate::authenticate_request(&state, &headers, None) {
    Ok(a) => a,
    Err(resp) => return resp,
  };
  let dev_k = body.device_key.trim();
  let muse_k = body.muse_key.trim();
  if !valid_secret(dev_k) || !valid_secret(muse_k) || constant_time_eq(dev_k.as_bytes(), muse_k.as_bytes()) {
    return json_error(
      StatusCode::BAD_REQUEST,
      "invalid_keys",
      "deviceKey 与 museKey 须为不同的 32~160 位 URL 安全密钥",
    );
  }
  let muse_hash = sha256_hex(muse_k.as_bytes());
  let mut member_rows: Vec<(String, String)> = Vec::new();
  if let Some(ref members) = body.members {
    let mut seen_accounts = HashSet::new();
    let mut seen_hashes = HashSet::from([muse_hash.clone()]);
    for m in members {
      let Some(acc) = valid_caller_token(&m.account) else {
        return json_error(StatusCode::BAD_REQUEST, "invalid_member", "成员账号标识格式无效");
      };
      let mk = m.muse_key.trim();
      if !valid_secret(mk) || constant_time_eq(dev_k.as_bytes(), mk.as_bytes()) {
        return json_error(StatusCode::BAD_REQUEST, "invalid_keys", "成员 museKey 格式无效");
      }
      let mh = sha256_hex(mk.as_bytes());
      if !seen_accounts.insert(acc.clone()) || !seen_hashes.insert(mh.clone()) {
        return json_error(
          StatusCode::BAD_REQUEST,
          "duplicate_member",
          "配对成员账号和密钥不可重复",
        );
      }
      member_rows.push((acc, mh));
    }
  } else if let Some(ref raw_acc) = body.account {
    let clean = raw_acc.trim();
    if !clean.is_empty() {
      let Some(acc) = valid_caller_token(clean) else {
        return json_error(StatusCode::BAD_REQUEST, "invalid_member", "成员账号标识格式无效");
      };
      member_rows.push((acc, sha256_hex(muse_k.as_bytes())));
    }
  }
  let dev_hash = sha256_hex(dev_k.as_bytes());
  let now = now_ms() as i64;
  {
    let Ok(conn) = state.db.lock() else {
      return json_error(StatusCode::INTERNAL_SERVER_ERROR, "db_lock", "服务内部繁忙");
    };
    let mut hashes_to_check = vec![dev_hash.clone(), muse_hash.clone()];
    for (_, mh) in &member_rows {
      hashes_to_check.push(mh.clone());
    }
    for kh in &hashes_to_check {
      match check_hash_cross_user_conflict(&conn, &authed.user_id, kh) {
        Ok(true) => {
          return json_error(
            StatusCode::CONFLICT,
            "pairing_conflict",
            "密钥已被其他配对占用，请重新生成密钥后再试",
          );
        }
        Ok(false) => {}
        Err(err) => {
          return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "db_error",
            format!("校验浏览器插件配对失败: {err}"),
          );
        }
      }
    }
    let Ok(tx) = conn.unchecked_transaction() else {
      return json_error(StatusCode::INTERNAL_SERVER_ERROR, "db_error", "启动事务失败");
    };
    let res = tx.execute(
      r#"
      INSERT INTO browser_pairings (user_id, device_key_hash, muse_key_hash, read_only, background, updated_at_ms)
      VALUES (?1, ?2, ?3, ?4, ?5, ?6)
      ON CONFLICT(user_id) DO UPDATE SET
        device_key_hash = excluded.device_key_hash,
        muse_key_hash = excluded.muse_key_hash,
        read_only = excluded.read_only,
        background = excluded.background,
        updated_at_ms = excluded.updated_at_ms
      "#,
      params![
        authed.user_id,
        dev_hash,
        muse_hash,
        i32::from(body.read_only),
        i32::from(body.background),
        now,
      ],
    );
    if let Err(err) = res {
      return json_error(
        StatusCode::CONFLICT,
        "pairing_conflict",
        format!("保存浏览器插件配对信息失败: {err}"),
      );
    }
    if let Err(err) = tx.execute(
      "DELETE FROM browser_pairing_members WHERE user_id = ?1",
      params![authed.user_id],
    ) {
      return json_error(
        StatusCode::CONFLICT,
        "pairing_conflict",
        format!("更新浏览器成员配对失败: {err}"),
      );
    }
    for (acc, mh) in &member_rows {
      if let Err(err) = tx.execute(
        r#"
        INSERT INTO browser_pairing_members (user_id, member_account, muse_key_hash, updated_at_ms)
        VALUES (?1, ?2, ?3, ?4)
        "#,
        params![authed.user_id, acc, mh, now],
      ) {
        return json_error(
          StatusCode::CONFLICT,
          "pairing_conflict",
          format!("保存浏览器成员配对失败: {err}"),
        );
      }
    }
    if let Err(err) = tx.commit() {
      return json_error(
        StatusCode::CONFLICT,
        "pairing_conflict",
        format!("提交浏览器插件配对失败: {err}"),
      );
    }
  }
  state.browser_relay.clear_user(&authed.user_id).await;
  Json(json!({
    "ok": true,
    "readOnly": body.read_only,
    "background": body.background,
  }))
  .into_response()
}

struct PairingRecord {
  user_id: String,
  read_only: bool,
  background: bool,
  member_account: Option<String>,
}

fn lookup_pairing(state: &AppState, headers: &HeaderMap, is_device: bool) -> Result<PairingRecord, Response> {
  let Some(token) = extract_bearer(headers) else {
    return Err((
      StatusCode::UNAUTHORIZED,
      [(header::WWW_AUTHENTICATE, "Bearer realm=\"AgentMe browser\"")],
      Json(json!({ "error": "unauthorized" })),
    )
      .into_response());
  };
  let hash = sha256_hex(token.as_bytes());
  let Ok(conn) = state.db.lock() else {
    return Err(json_error(StatusCode::INTERNAL_SERVER_ERROR, "db_lock", "服务内部繁忙"));
  };
  if !is_device {
    let member_row: Option<(String, i64, i64, String)> = conn
      .query_row(
        r#"
        SELECT p.user_id, p.read_only, p.background, m.member_account
        FROM browser_pairing_members m
        JOIN browser_pairings p ON p.user_id = m.user_id
        WHERE m.muse_key_hash = ?1
        "#,
        params![hash],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
      )
      .optional()
      .map_err(|_| json_error(StatusCode::INTERNAL_SERVER_ERROR, "db_error", "数据库读取失败"))?;
    if let Some((user_id, read_only, background, member_account)) = member_row {
      return Ok(PairingRecord {
        user_id,
        read_only: read_only != 0,
        background: background != 0,
        member_account: Some(member_account),
      });
    }
  }
  let col = if is_device {
    "device_key_hash"
  } else {
    "muse_key_hash"
  };
  let sql = format!(
    "SELECT user_id, read_only, background FROM browser_pairings WHERE {col} = ?1"
  );
  let row: Option<(String, i64, i64)> = conn
    .query_row(&sql, params![hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
    .optional()
    .map_err(|_| json_error(StatusCode::INTERNAL_SERVER_ERROR, "db_error", "数据库读取失败"))?;
  let Some((user_id, read_only, background)) = row else {
    return Err((
      StatusCode::UNAUTHORIZED,
      [(header::WWW_AUTHENTICATE, "Bearer realm=\"AgentMe browser\"")],
      Json(json!({ "error": "unauthorized" })),
    )
      .into_response());
  };
  Ok(PairingRecord {
    user_id,
    read_only: read_only != 0,
    background: background != 0,
    member_account: None,
  })
}

fn registered_member_accounts(state: &AppState, user_id: &str) -> Vec<String> {
  let Ok(conn) = state.db.lock() else {
    return Vec::new();
  };
  let Ok(mut stmt) = conn.prepare(
    "SELECT member_account FROM browser_pairing_members WHERE user_id = ?1 ORDER BY updated_at_ms ASC, member_account ASC",
  ) else {
    return Vec::new();
  };
  let Ok(rows) = stmt.query_map(params![user_id], |r| r.get::<_, String>(0)) else {
    return Vec::new();
  };
  rows.filter_map(Result::ok).collect()
}

pub async fn device_start_handler(
  State(state): State<Arc<AppState>>,
  headers: HeaderMap,
  Json(body): Json<Value>,
) -> Response {
  let pairing = match lookup_pairing(&state, &headers, true) {
    Ok(p) => p,
    Err(r) => return r,
  };
  let Some(lease) = body.get("lease").and_then(Value::as_str).filter(|s| Uuid::parse_str(s).is_ok()) else {
    return json_error(StatusCode::BAD_REQUEST, "invalid_lease", "缺少有效的 lease");
  };
  let host_account = body
    .get("account")
    .and_then(Value::as_str)
    .unwrap_or(&pairing.user_id)
    .to_string();
  let requested_background = body
    .get("background")
    .and_then(Value::as_bool)
    .unwrap_or(pairing.background);
  let requested_read_only = body
    .get("readOnly")
    .and_then(Value::as_bool)
    .unwrap_or(pairing.read_only);
  if requested_background && !pairing.background {
    return json_error(
      StatusCode::FORBIDDEN,
      "pairing_policy",
      "当前浏览器配对未授权后台共享",
    );
  }
  if !requested_read_only && pairing.read_only {
    return json_error(
      StatusCode::FORBIDDEN,
      "pairing_policy",
      "当前浏览器配对仅允许只读操作",
    );
  }
  let background = requested_background;
  let read_only = requested_read_only;
  let now = now_ms();
  let registered = registered_member_accounts(&state, &pairing.user_id);
  let mut members = registered;
  if members.is_empty() {
    members.push(host_account.clone());
  } else if !members.iter().any(|account| account == &host_account) {
    members.insert(0, host_account.clone());
  }
  let mut guard = state.browser_relay.slots.lock().await;
  start_or_replace_slot(
    &mut guard,
    &pairing.user_id,
    lease,
    host_account,
    background,
    read_only,
    now,
  );
  Json(json!({ "ok": true, "members": members })).into_response()
}

fn prune_expired_slot_if_needed(
  slots: &mut HashMap<String, BrowserShareSlot>,
  user_id: &str,
  now: u64,
) {
  let expired = slots
    .get(user_id)
    .is_some_and(|slot| now.saturating_sub(slot.last_seen_ms) > SHARE_IDLE_EXPIRY_MS);
  if expired {
    if let Some(mut old) = slots.remove(user_id) {
      old.close();
    }
  }
}

fn start_or_replace_slot(
  slots: &mut HashMap<String, BrowserShareSlot>,
  user_id: &str,
  lease: &str,
  host_account: String,
  background: bool,
  read_only: bool,
  now: u64,
) {
  prune_expired_slot_if_needed(slots, user_id, now);
  if let Some(prev) = slots.get(user_id) {
    if prev.lease_id != lease {
      if let Some(mut old) = slots.remove(user_id) {
        old.close();
      }
    }
  }
  slots
    .entry(user_id.to_string())
    .and_modify(|s| {
      s.last_seen_ms = now;
      s.host_account = host_account.clone();
      s.background = background;
      s.read_only = read_only;
    })
    .or_insert_with(|| BrowserShareSlot {
      lease_id: lease.to_string(),
      host_account,
      background,
      read_only,
      last_seen_ms: now,
      in_flight: HashMap::new(),
      queue: VecDeque::new(),
      poll_waiter: None,
    });
}

pub async fn device_poll_handler(
  State(state): State<Arc<AppState>>,
  headers: HeaderMap,
  Json(body): Json<Value>,
) -> Response {
  let pairing = match lookup_pairing(&state, &headers, true) {
    Ok(p) => p,
    Err(r) => return r,
  };
  let Some(lease) = body.get("lease").and_then(Value::as_str).filter(|s| Uuid::parse_str(s).is_ok()) else {
    return json_error(StatusCode::BAD_REQUEST, "invalid_lease", "缺少有效的 lease");
  };
  let jobs_only = body.get("jobsOnly").and_then(Value::as_bool) == Some(true);
  let rx = {
    let mut guard = state.browser_relay.slots.lock().await;
    let now = now_ms();
    prune_expired_slot_if_needed(&mut guard, &pairing.user_id, now);
    let Some(slot) = guard.get_mut(&pairing.user_id) else {
      return (StatusCode::GONE, Json(json!({ "error": "share_ended" }))).into_response();
    };
    if slot.lease_id != lease {
      return (StatusCode::GONE, Json(json!({ "error": "share_ended" }))).into_response();
    }
    slot.last_seen_ms = now;
    if slot.poll_waiter.as_ref().is_some_and(|waiter| !waiter.tx.is_closed()) {
      return StatusCode::CONFLICT.into_response();
    }
    if !slot.queue.is_empty() {
      let batch = slot.drain_queued_jobs(now, jobs_only);
      drop(guard);
      return poll_response(batch, jobs_only);
    }
    let (tx, rx) = oneshot::channel();
    slot.poll_waiter = Some(PendingPoll { tx, jobs_only });
    rx
  };

  let batch = match tokio::time::timeout(Duration::from_secs(10), rx).await {
    Ok(Ok(jobs)) => jobs,
    _ => {
      let mut guard = state.browser_relay.slots.lock().await;
      if let Some(slot) = guard.get_mut(&pairing.user_id) {
        if slot.lease_id == lease && slot.poll_waiter.as_ref().is_some_and(|waiter| waiter.tx.is_closed()) {
          slot.poll_waiter = None;
        }
      }
      Vec::new()
    }
  };
  poll_response(batch, jobs_only)
}

pub async fn device_result_handler(
  State(state): State<Arc<AppState>>,
  headers: HeaderMap,
  Json(body): Json<Value>,
) -> Response {
  let pairing = match lookup_pairing(&state, &headers, true) {
    Ok(p) => p,
    Err(r) => return r,
  };
  let Some(lease) = body.get("lease").and_then(Value::as_str).filter(|s| Uuid::parse_str(s).is_ok()) else {
    return json_error(StatusCode::BAD_REQUEST, "invalid_lease", "缺少有效的 lease");
  };
  let Some(job_id) = body.get("id").and_then(Value::as_str) else {
    return StatusCode::BAD_REQUEST.into_response();
  };
  let Some(is_error) = body.get("isError").and_then(Value::as_bool) else {
    return StatusCode::BAD_REQUEST.into_response();
  };
  let Some(text) = body.get("text").and_then(Value::as_str) else {
    return StatusCode::BAD_REQUEST.into_response();
  };
  let mut guard = state.browser_relay.slots.lock().await;
  let now = now_ms();
  prune_expired_slot_if_needed(&mut guard, &pairing.user_id, now);
  let Some(slot) = guard.get_mut(&pairing.user_id) else {
    return (StatusCode::GONE, Json(json!({ "error": "share_ended" }))).into_response();
  };
  if slot.lease_id != lease {
    return (StatusCode::GONE, Json(json!({ "error": "share_ended" }))).into_response();
  }
  slot.last_seen_ms = now;
  slot.prune_stale_in_flight(now);
  let Some(entry) = slot.in_flight.remove(job_id) else {
    return StatusCode::CONFLICT.into_response();
  };
  if let Some(tx) = entry.tx {
    let _ = tx.send((is_error, text.to_string()));
    slot.wake(now);
    Json(json!({ "ok": true })).into_response()
  } else {
    slot.wake(now);
    Json(json!({ "ok": true, "late": true })).into_response()
  }
}

pub async fn device_stop_handler(
  State(state): State<Arc<AppState>>,
  headers: HeaderMap,
  Json(body): Json<Value>,
) -> Response {
  let pairing = match lookup_pairing(&state, &headers, true) {
    Ok(p) => p,
    Err(r) => return r,
  };
  let Some(lease) = body.get("lease").and_then(Value::as_str).filter(|s| Uuid::parse_str(s).is_ok()) else {
    return json_error(StatusCode::BAD_REQUEST, "invalid_lease", "缺少有效的 lease");
  };
  let mut guard = state.browser_relay.slots.lock().await;
  let now = now_ms();
  prune_expired_slot_if_needed(&mut guard, &pairing.user_id, now);
  let Some(slot) = guard.get(&pairing.user_id) else {
    return (StatusCode::GONE, Json(json!({ "error": "share_ended" }))).into_response();
  };
  if slot.lease_id != lease {
    return (StatusCode::GONE, Json(json!({ "error": "share_ended" }))).into_response();
  }
  if let Some(mut old) = guard.remove(&pairing.user_id) {
    old.close();
  }
  Json(json!({ "ok": true })).into_response()
}

fn relay_tools(read_only: bool) -> Vec<Value> {
  let def = |action: &str, description: &str, properties: Value, required: &[&str], ro: bool| {
    json!({
      "name": format!("agentme_browser_{action}"),
      "description": description,
      "inputSchema": {
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
      },
      "annotations": {
        "readOnlyHint": ro,
        "destructiveHint": false,
        "idempotentHint": ro,
        "openWorldHint": true
      }
    })
  };
  if read_only {
    return vec![
      def("read", "Read the active AgentMe browser tab text and links.", json!({}), &[], true),
      def("navigate", "Open an HTTP/HTTPS URL in the shared tab.", json!({ "url": { "type": "string", "minLength": 1, "maxLength": 2048 } }), &["url"], true),
      def("search", "Search the web in AgentMe built-in browser.", json!({ "query": { "type": "string", "minLength": 1, "maxLength": 500 }, "engine": { "type": "string", "enum": ["bing", "google", "baidu", "duckduckgo"] } }), &["query"], true),
      def("scroll", "Scroll the shared tab vertically.", json!({ "direction": { "type": "string", "enum": ["up", "down"] } }), &["direction"], true),
      def("back", "Go back in history.", json!({}), &[], true),
      def("list_tabs", "List shared tabs.", json!({}), &[], true),
      def("open_tab", "Open a new shared tab.", json!({ "url": { "type": "string", "minLength": 1, "maxLength": 2048 } }), &["url"], true),
      def("switch_tab", "Switch to a shared tab.", json!({ "tab": { "type": "string", "minLength": 1, "maxLength": 24 } }), &["tab"], true),
    ];
  }
  let obs = json!({ "type": "string", "minLength": 1, "maxLength": 36 });
  let el = json!({ "type": "string", "minLength": 1, "maxLength": 5 });
  vec![
    def("read", "Read the currently shared AgentMe tab.", json!({}), &[], true),
    def("navigate", "Open an HTTP or HTTPS URL in the shared tab.", json!({ "observation": obs, "url": { "type": "string", "minLength": 1, "maxLength": 2048 } }), &["observation", "url"], false),
    def("back", "Go back in the shared tab's history.", json!({ "observation": obs }), &["observation"], false),
    def("click", "Click a visible element on the shared tab.", json!({ "observation": obs, "element": el }), &["observation", "element"], false),
    def("type", "Type text into a visible field.", json!({ "observation": obs, "element": el, "text": { "type": "string", "minLength": 1, "maxLength": 2000 } }), &["observation", "element", "text"], false),
    def("select", "Select an option by visible label.", json!({ "observation": obs, "element": el, "option": { "type": "string", "minLength": 1, "maxLength": 160 } }), &["observation", "element", "option"], false),
    def("search", "Submit a visible search field.", json!({ "observation": obs, "element": el }), &["observation", "element"], false),
    def("scroll", "Scroll one viewport.", json!({ "observation": obs, "direction": { "type": "string", "enum": ["up", "down"] } }), &["observation", "direction"], false),
    def("list_tabs", "List shared tabs.", json!({}), &[], true),
    def("open_tab", "Open a new shared tab.", json!({ "url": { "type": "string", "minLength": 1, "maxLength": 2048 } }), &["url"], false),
    def("switch_tab", "Switch to a shared tab.", json!({ "tab": { "type": "string", "minLength": 1, "maxLength": 24 } }), &["tab"], false),
  ]
}

fn validate_relay_args(tool: &Value, args: &Value) -> bool {
  let Some(obj) = args.as_object() else {
    return false;
  };
  let Some(props) = tool["inputSchema"]["properties"].as_object() else {
    return false;
  };
  let Some(req) = tool["inputSchema"]["required"].as_array() else {
    return false;
  };
  if !req
    .iter()
    .filter_map(Value::as_str)
    .all(|k| obj.contains_key(k))
  {
    return false;
  }
  for (k, v) in obj {
    let Some(rule) = props.get(k) else {
      return false;
    };
    let Some(s) = v.as_str() else {
      return false;
    };
    let len = s.chars().count() as u64;
    if rule.get("minLength").and_then(Value::as_u64).is_some_and(|m| len < m) {
      return false;
    }
    if rule.get("maxLength").and_then(Value::as_u64).is_some_and(|m| len > m) {
      return false;
    }
    if rule.get("enum").and_then(Value::as_array).is_some_and(|arr| !arr.iter().any(|x| x.as_str() == Some(s))) {
      return false;
    }
    if k == "observation" && Uuid::parse_str(s).is_err() {
      return false;
    }
  }
  true
}

fn valid_caller_token(raw: &str) -> Option<String> {
  let clean = raw.trim();
  if (1..=80).contains(&clean.len())
    && clean
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
  {
    Some(clean.to_string())
  } else {
    None
  }
}

pub async fn muse_mcp_handler(
  State(state): State<Arc<AppState>>,
  headers: HeaderMap,
  Json(body): Json<Value>,
) -> Response {
  muse_mcp_inner(state, headers, body, None).await
}

pub async fn muse_mcp_caller_handler(
  State(state): State<Arc<AppState>>,
  Path(caller): Path<String>,
  headers: HeaderMap,
  Json(body): Json<Value>,
) -> Response {
  let Some(valid_caller) = valid_caller_token(&caller) else {
    return StatusCode::BAD_REQUEST.into_response();
  };
  muse_mcp_inner(state, headers, body, Some(valid_caller)).await
}

async fn muse_mcp_inner(
  state: Arc<AppState>,
  headers: HeaderMap,
  body: Value,
  path_caller: Option<String>,
) -> Response {
  let pairing = match lookup_pairing(&state, &headers, false) {
    Ok(p) => p,
    Err(r) => return r,
  };
  if let Some(proto) = headers
    .get("mcp-protocol-version")
    .and_then(|v| v.to_str().ok())
  {
    if !SUPPORTED_PROTOCOLS.contains(&proto) {
      return StatusCode::BAD_REQUEST.into_response();
    }
  }
  let method = body.get("method").and_then(Value::as_str).unwrap_or("");
  if body.get("jsonrpc").and_then(Value::as_str) != Some("2.0") || method.is_empty() {
    return StatusCode::BAD_REQUEST.into_response();
  }
  let id = body.get("id").cloned();
  if id.is_none() && method.starts_with("notifications/") {
    return StatusCode::ACCEPTED.into_response();
  }
  let Some(rpc_id) = id.filter(|v| v.is_number() || v.is_string()) else {
    return StatusCode::BAD_REQUEST.into_response();
  };
  let params = body.get("params").cloned().unwrap_or_else(|| json!({}));
  let reply = |result: Value| Json(json!({ "jsonrpc": "2.0", "id": rpc_id, "result": result })).into_response();
  let err_reply = |code: i64, message: &str| {
    Json(json!({ "jsonrpc": "2.0", "id": rpc_id, "error": { "code": code, "message": message } })).into_response()
  };

  let eff_read_only = {
    let mut guard = state.browser_relay.slots.lock().await;
    let now = now_ms();
    if let Some(slot) = guard.get(&pairing.user_id) {
      if now.saturating_sub(slot.last_seen_ms) > SHARE_IDLE_EXPIRY_MS {
        if let Some(mut stale) = guard.remove(&pairing.user_id) {
          stale.close();
        }
      }
    }
    guard.get(&pairing.user_id).map_or(pairing.read_only, |slot| slot.read_only)
  };

  match method {
    "initialize" => {
      if let (Some(bound), Some(pc)) = (pairing.member_account.as_deref(), path_caller.as_deref()) {
        if bound != pc {
          return json_error(
            StatusCode::FORBIDDEN,
            "caller_mismatch",
            "路径调用方与当前配对成员身份不匹配",
          );
        }
      }
      let ver = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|v| SUPPORTED_PROTOCOLS.contains(v))
        .unwrap_or(SUPPORTED_PROTOCOLS[0]);
      // Mcp-Session-Id is routing-only and never carries caller identity.
      let sid = format!("sess_{}", Uuid::new_v4().simple());
      let mut resp = reply(json!({
        "protocolVersion": ver,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "agentme-sync-browser", "version": "1.0.0" },
        "instructions": "Use these tools to read and search the user's AgentMe built-in browser. Each connected Muse account receives its own dedicated browser tab and runs concurrently in parallel.",
      }));
      if let Ok(hdr_val) = HeaderValue::from_str(&sid) {
        resp
          .headers_mut()
          .insert(HeaderName::from_static("mcp-session-id"), hdr_val);
      }
      resp
    }
    "ping" => reply(json!({})),
    "tools/list" => reply(json!({ "tools": relay_tools(eff_read_only) })),
    "tools/call" => {
      if let (Some(bound), Some(pc)) = (pairing.member_account.as_deref(), path_caller.as_deref()) {
        if bound != pc {
          return json_error(
            StatusCode::FORBIDDEN,
            "caller_mismatch",
            "路径调用方与当前配对成员身份不匹配",
          );
        }
      }
      let name = params.get("name").and_then(Value::as_str).unwrap_or("");
      let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
      let list = relay_tools(eff_read_only);
      let Some(tool) = list.iter().find(|t| t["name"].as_str() == Some(name)) else {
        return err_reply(-32602, "Unknown tool or invalid arguments.");
      };
      if !validate_relay_args(tool, &args) {
        return err_reply(-32602, "Unknown tool or invalid arguments.");
      }
      let action = name.strip_prefix("agentme_browser_").unwrap_or(name);
      let (tx, rx) = oneshot::channel();
      let job_id = Uuid::new_v4().to_string();
      {
        let mut guard = state.browser_relay.slots.lock().await;
        let now = now_ms();
        if let Some(slot) = guard.get(&pairing.user_id) {
          if now.saturating_sub(slot.last_seen_ms) > SHARE_IDLE_EXPIRY_MS {
            if let Some(mut stale) = guard.remove(&pairing.user_id) {
              stale.close();
            }
          }
        }
        let Some(slot) = guard.get_mut(&pairing.user_id) else {
          return reply(json!({
            "content": [{ "type": "text", "text": "AgentMe desktop is not connected or browser sharing is turned off." }],
            "isError": true
          }));
        };
        let caller_id = if let Some(bound) = pairing.member_account.as_deref() {
          bound.to_string()
        } else {
          path_caller.unwrap_or_else(|| slot.host_account.clone())
        };
        let job = json!({ "id": job_id, "action": action, "args": args, "account": caller_id });
        let call = QueuedBrowserCall {
          id: job_id.clone(),
          job,
          tx,
        };
        slot.queue.push_back(call);
        slot.wake(now);
      }
      match tokio::time::timeout(state.browser_relay.call_timeout(), rx).await {
        Ok(Ok((is_err, text))) => reply(json!({
          "content": [{ "type": "text", "text": text }],
          "isError": is_err
        })),
        _ => {
          let mut guard = state.browser_relay.slots.lock().await;
          let now = now_ms();
          if let Some(slot) = guard.get_mut(&pairing.user_id) {
            slot.queue.retain(|c| c.id != job_id);
            if let Some(entry) = slot.in_flight.get_mut(&job_id) {
              entry.tx = None;
              entry.timed_out_at_ms = Some(now);
            }
            slot.prune_stale_in_flight(now);
          }
          reply(json!({
            "content": [{ "type": "text", "text": "Call timed out. Read the tab before retrying." }],
            "isError": true
          }))
        }
      }
    }
    _ => err_reply(-32601, "Method not found"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn poll_limits_serialized_bytes_and_retains_the_remaining_fifo() {
    let mut slots = HashMap::new();
    start_or_replace_slot(&mut slots, "u", "lease", "acc".into(), true, false, 0);
    let slot = slots.get_mut("u").unwrap();
    for i in 0..9 {
      let (tx, _) = oneshot::channel();
      let id = i.to_string();
      let job = json!({"id":id, "action":"type", "args":{"text":"测".repeat(2000)}});
      slot.queue.push_back(QueuedBrowserCall { id, job, tx });
    }
    for (i, jobs_only) in [false, true].into_iter().enumerate() {
      let jobs = if jobs_only {
        let (tx, rx) = oneshot::channel();
        slot.poll_waiter = Some(PendingPoll { tx, jobs_only });
        slot.wake(1);
        rx.await.unwrap()
      } else {
        slot.drain_queued_jobs(1, jobs_only)
      };
      assert_eq!(jobs.len(), if jobs_only { 5 } else { 4 });
      let res = poll_response(jobs, jobs_only);
      let body = axum::body::to_bytes(res.into_body(), MAX_POLL_BYTES).await.unwrap();
      let payload: Value = serde_json::from_slice(&body).unwrap();
      assert_eq!(payload["jobs"][0]["id"], (i * 4).to_string());
      assert_eq!(payload.get("job").is_none(), jobs_only);
      assert_eq!(slot.queue.len() + slot.in_flight.len(), 9);
    }
    assert!(slot.queue.is_empty());
  }

  #[test]
  fn start_replaces_expired_slot_with_new_lease() {
    let mut slots = HashMap::new();
    let user = "user-1";
    start_or_replace_slot(&mut slots, user, "old-lease", "acc".into(), true, false, 1_000);
    // Advance well past SHARE_IDLE_EXPIRY_MS and start with same or new lease
    let later = 1_000 + SHARE_IDLE_EXPIRY_MS + 60_000;
    start_or_replace_slot(&mut slots, user, "new-lease", "acc".into(), true, false, later);
    let slot = slots.get(user).expect("slot exists");
    assert_eq!(slot.lease_id, "new-lease");
    assert_eq!(slot.last_seen_ms, later);

    // Expired slot with identical lease resets stale queue/in_flight instead of preserving them
    let (q_tx, _q_rx) = oneshot::channel();
    slots.get_mut(user).unwrap().queue.push_back(QueuedBrowserCall {
      id: "stale-job".into(),
      job: json!({"id": "stale-job", "action": "read"}),
      tx: q_tx,
    });
    let later2 = later + SHARE_IDLE_EXPIRY_MS + 60_000;
    start_or_replace_slot(&mut slots, user, "new-lease", "acc".into(), true, false, later2);
    let refreshed = slots.get(user).expect("slot recreated");
    assert!(refreshed.queue.is_empty());
    assert!(refreshed.in_flight.is_empty());
  }

  #[test]
  fn wake_preserves_queued_jobs_when_poll_receiver_is_dropped() {
    let mut slots = HashMap::new();
    start_or_replace_slot(&mut slots, "u", "lease", "acc".into(), true, false, 100);
    let slot = slots.get_mut("u").unwrap();
    let (job_tx, _job_rx) = oneshot::channel();
    slot.queue.push_back(QueuedBrowserCall {
      id: "job-1".into(),
      job: json!({"id": "job-1", "action": "read"}),
      tx: job_tx,
    });
    let (poll_tx, poll_rx) = oneshot::channel();
    slot.poll_waiter = Some(PendingPoll {
      tx: poll_tx,
      jobs_only: false,
    });
    drop(poll_rx);

    slot.wake(101);
    assert_eq!(slot.queue.len(), 1);
    assert!(slot.in_flight.is_empty());
  }

  #[test]
  fn prune_expired_slot_evicts_idle_slot_past_expiry() {
    let mut slots = HashMap::new();
    start_or_replace_slot(&mut slots, "u", "lease", "acc".into(), true, false, 1_000);
    prune_expired_slot_if_needed(&mut slots, "u", 1_000 + SHARE_IDLE_EXPIRY_MS);
    assert!(slots.contains_key("u"));
    prune_expired_slot_if_needed(&mut slots, "u", 1_000 + SHARE_IDLE_EXPIRY_MS + 1);
    assert!(!slots.contains_key("u"));
  }
}
