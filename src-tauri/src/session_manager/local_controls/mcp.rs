//! One stdio process ↔ one loopback connection ↔ one temporary, manager-approved account.
//! All tools are strictly scoped and sanitized; there is no desktop, CLI, file, or browser control.
use super::{Account, AccountKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{oneshot, watch};
use uuid::Uuid;

const MAX_LINE: u64 = 64 * 1024;
const PAIR: Duration = Duration::from_secs(120);
const DEFAULT_GRANT_MINS: u64 = 15;
const MAX_GRANT_MINS: u64 = 480;
const MODERN: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";
const PRELUDE: &[u8] = b"AgentMe-MCP-stdio/1\n";
pub(super) const ENDPOINT_FILENAME: &str = "mcp_endpoint.json";
const MAX_SESSIONS_PER_CONN: usize = 8;
const MAX_TURNS_PER_SESSION: usize = 12;
const MAX_HISTORY_ENTRY_CHARS: usize = 4000;

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct McpGrantScopes {
  #[serde(default)]
  pub allow_quota: bool,
  #[serde(default)]
  pub allow_notes_read: bool,
  #[serde(default)]
  pub allow_notes_write: bool,
  #[serde(default)]
  pub allow_group_ask: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct McpEndpointFile {
  pub port: u16,
  pub instance: Uuid,
  pub pid: u32,
  pub updated_at_ms: u64,
}

pub(super) fn clamp_grant_duration_mins(raw: Option<u64>) -> u64 {
  match raw {
    None => DEFAULT_GRANT_MINS,
    Some(m) if m < 60 => DEFAULT_GRANT_MINS,
    Some(m) if m < MAX_GRANT_MINS => 60,
    Some(_) => MAX_GRANT_MINS,
  }
}

fn unix_now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

#[cfg(any(target_os = "macos", windows))]
fn default_mcp_endpoint_path() -> Option<PathBuf> {
  #[cfg(target_os = "macos")]
  {
    std::env::var_os("HOME").map(|home| {
      PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("com.yangxule1707.accountmanager")
        .join(ENDPOINT_FILENAME)
    })
  }
  #[cfg(windows)]
  {
    std::env::var_os("APPDATA").map(|appdata| {
      PathBuf::from(appdata)
        .join("com.yangxule1707.accountmanager")
        .join(ENDPOINT_FILENAME)
    })
  }
}

pub(super) fn write_endpoint_file(path: &Path, endpoint: &McpEndpointFile) -> std::io::Result<()> {
  use std::io::Write;
  if let Some(parent) = path.parent() {
    std::fs::create_dir_all(parent)?;
  }
  let bytes = serde_json::to_vec(endpoint)
    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
  let tmp_path = path.with_file_name(format!(
    ".{ENDPOINT_FILENAME}.tmp.{}",
    Uuid::new_v4().simple()
  ));

  let write_res = (|| -> std::io::Result<()> {
    #[cfg(unix)]
    let mut file = {
      use std::os::unix::fs::OpenOptionsExt;
      std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp_path)?
    };
    #[cfg(not(unix))]
    let mut file = std::fs::OpenOptions::new()
      .write(true)
      .create_new(true)
      .open(&tmp_path)?;

    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
  })();

  if let Err(err) = write_res {
    let _ = std::fs::remove_file(&tmp_path);
    return Err(err);
  }

  if let Err(err) = std::fs::rename(&tmp_path, path) {
    #[cfg(windows)]
    {
      if path.exists() {
        let _ = std::fs::remove_file(path);
        if std::fs::rename(&tmp_path, path).is_ok() {
          return Ok(());
        }
      }
    }
    let _ = std::fs::remove_file(&tmp_path);
    return Err(err);
  }
  Ok(())
}

pub(super) fn read_endpoint_file(path: &Path) -> Option<McpEndpointFile> {
  let bytes = std::fs::read(path).ok()?;
  let ep: McpEndpointFile = serde_json::from_slice(&bytes).ok()?;
  if ep.port < 1024 || ep.pid == 0 {
    return None;
  }
  Some(ep)
}

pub(super) fn remove_endpoint_file_if_matches(path: &Path, instance: Uuid) {
  if let Some(ep) = read_endpoint_file(path) {
    if ep.instance == instance {
      let _ = std::fs::remove_file(path);
    }
  }
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn try_mcp_stdio() -> bool {
  let mut args = std::env::args_os().skip(1);
  if args.next().as_deref() != Some(std::ffi::OsStr::new("--agentme-mcp")) {
    return false;
  }
  match (args.next(), args.next(), args.next()) {
    // Stable fixed-arg mode: `AgentMe --agentme-mcp`
    (None, None, None) => {
      if let Some(ep) = default_mcp_endpoint_path().and_then(|p| read_endpoint_file(&p)) {
        let _ = forward_stdio(ep.port, ep.instance);
      }
    }
    // Legacy explicit-arg mode: `AgentMe --agentme-mcp <port> <instance>`
    (Some(raw_port), Some(raw_inst), None) => {
      let port = raw_port.to_str().and_then(|s| s.parse::<u16>().ok());
      let instance = raw_inst.to_str().and_then(|s| s.parse::<Uuid>().ok());
      if let (Some(port @ 1024..), Some(instance)) = (port, instance) {
        let _ = forward_stdio(port, instance);
      }
    }
    _ => {}
  }
  // Never fall through to GUI startup, log initialization or account storage.
  true
}

#[cfg(any(target_os = "macos", windows))]
fn forward_stdio(port: u16, instance: Uuid) -> std::io::Result<()> {
  use std::io::{self, Read, Write};
  use std::net::{Shutdown, SocketAddr};
  let addr = SocketAddr::from(([127, 0, 0, 1], port));
  let mut socket = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
  socket.set_read_timeout(Some(Duration::from_secs(3)))?;
  socket.write_all(PRELUDE)?;
  let mut reply = [0u8; 16];
  socket.read_exact(&mut reply)?;
  if &reply != instance.as_bytes() {
    return Ok(());
  }
  socket.set_read_timeout(None)?;
  let mut outbound = socket.try_clone()?;
  std::thread::spawn(move || {
    let _ = io::copy(&mut io::stdin().lock(), &mut outbound);
    let _ = outbound.shutdown(Shutdown::Both);
  });
  let mut stdout = io::stdout().lock();
  let mut chunk = [0u8; 8192];
  loop {
    let n = socket.read(&mut chunk)?;
    if n == 0 {
      return Ok(());
    }
    stdout.write_all(&chunk[..n])?;
    stdout.flush()?;
  }
}

struct Listener {
  port: u16,
  instance: Uuid,
  endpoint_path: Option<PathBuf>,
  _shutdown: oneshot::Sender<()>,
}

impl Drop for Listener {
  fn drop(&mut self) {
    if let Some(path) = &self.endpoint_path {
      remove_endpoint_file_if_matches(path, self.instance);
    }
  }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Grant {
  pub(super) account: Account,
  pub(super) label: String,
  pub(super) scopes: McpGrantScopes,
  pub(super) group_id: Option<String>,
}

struct Client {
  grant: Option<Grant>,
  expires: watch::Sender<Instant>,
}

#[derive(Default)]
pub(super) struct Server {
  listener: Option<Listener>,
  clients: BTreeMap<String, Client>,
}

impl Server {
  pub(super) fn stop(&mut self) {
    self.listener = None;
    self.clients.clear(); // dropping each watch sender also interrupts pending calls
  }

  pub(super) fn revoke(&mut self, id: &str) {
    self.clients.remove(id);
  }

  pub(super) fn prune(&mut self, valid: impl Fn(&Account) -> bool) {
    self.clients.retain(|_, c| {
      *c.expires.borrow() > Instant::now()
        && c.grant.as_ref().is_none_or(|g| valid(&g.account))
    });
  }

  pub(super) fn grant(
    &mut self,
    id: &str,
    account: Account,
    label: String,
    scopes: McpGrantScopes,
    duration_mins: Option<u64>,
    group_id: Option<String>,
  ) -> Result<(), String> {
    if !eligible(&account.key) {
      return Err("此账号暂不支持隔离调用".into());
    }
    if self
      .clients
      .values()
      .any(|c| c.grant.as_ref().is_some_and(|g| g.account.key == account.key))
    {
      return Err("此账号已授权给另一个连接，请先撤销".into());
    }
    let client = self
      .clients
      .get_mut(id)
      .filter(|c| c.grant.is_none() && *c.expires.borrow() > Instant::now())
      .ok_or("连接编号无效、已授权或已过期")?;
    let mins = clamp_grant_duration_mins(duration_mins);
    client
      .expires
      .send(Instant::now() + Duration::from_secs(mins * 60))
      .map_err(|_| "连接已断开")?;
    client.grant = Some(Grant {
      account,
      label,
      scopes,
      group_id,
    });
    Ok(())
  }

  fn grant_for(&self, id: &str) -> Option<Grant> {
    self.listener.as_ref()?;
    self
      .clients
      .get(id)
      .filter(|c| *c.expires.borrow() > Instant::now())?
      .grant
      .clone()
  }

  #[cfg(test)]
  fn account(&self, id: &str) -> Option<Account> {
    self.grant_for(id).map(|g| g.account)
  }

  pub(super) fn status(&self) -> Value {
    let Some(server) = &self.listener else {
      return Value::Null;
    };
    let clients = self
      .clients
      .iter()
      .filter_map(|(id, c)| {
        let g = c.grant.as_ref()?;
        let remaining = c
          .expires
          .borrow()
          .saturating_duration_since(Instant::now())
          .as_secs();
        Some(json!({
          "id": id,
          "account": g.account.key,
          "label": g.label,
          "remaining": remaining,
          "scopes": g.scopes,
          "groupId": g.group_id
        }))
      })
      .collect::<Vec<_>>();
    json!({
      "command": std::env::current_exe().ok(),
      "args": ["--agentme-mcp", server.port.to_string(), server.instance.to_string()],
      "stableArgs": ["--agentme-mcp"],
      "clients": clients
    })
  }
}

pub(super) fn eligible(key: &AccountKey) -> bool {
  key.provider_id.is_hark()
    || key.provider_id.is_xiaodou()
    || key.provider_id.is_muse()
    || key.provider_id.is_dot()
    || key.provider_id.is_cue()
    || key.provider_id.is_external()
}

pub(super) enum ToolCall {
  Ask {
    account: Account,
    prompt: String,
  },
  QuotaSummary,
  SearchNotes {
    query: String,
    limit: usize,
  },
  SaveNote {
    title: String,
    content: String,
    tags: Vec<String>,
  },
  AskGroup {
    group_id: String,
    prompt: String,
  },
}

type Shared = Arc<Mutex<Server>>;

pub(super) async fn start<F, Fut>(
  server: Shared,
  endpoint_dir: Option<PathBuf>,
  dispatch: F,
) -> Result<(), String>
where
  F: Fn(ToolCall) -> Fut + Send + Sync + 'static,
  Fut: Future<Output = Result<String, ()>> + Send,
{
  let socket = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
    .await
    .map_err(|_| "本机监听失败")?;
  let port = socket.local_addr().map_err(|_| "无法分配本机端口")?.port();
  let instance = Uuid::new_v4();
  let endpoint_path = endpoint_dir.map(|dir| dir.join(ENDPOINT_FILENAME));
  let (tx, mut stop) = oneshot::channel();
  {
    let mut state = server.lock().unwrap();
    if state.listener.is_some() {
      return Ok(());
    }
    if let Some(path) = &endpoint_path {
      let endpoint = McpEndpointFile {
        port,
        instance,
        pid: std::process::id(),
        updated_at_ms: unix_now_ms(),
      };
      let _ = write_endpoint_file(path, &endpoint);
    }
    state.listener = Some(Listener {
      port,
      instance,
      endpoint_path,
      _shutdown: tx,
    });
  }
  let dispatch = Arc::new(dispatch);
  let permits = Arc::new(tokio::sync::Semaphore::new(12));
  tokio::spawn(async move {
    loop {
      let result = tokio::select! {
        biased;
        _ = &mut stop => return,
        incoming = socket.accept() => incoming,
      };
      let Ok((stream, peer)) = result else {
        let mut state = server.lock().unwrap();
        if state
          .listener
          .as_ref()
          .is_some_and(|s| s.instance == instance)
        {
          state.stop();
        }
        return;
      };
      if !peer.ip().is_loopback() {
        continue;
      }
      let Ok(permit) = permits.clone().try_acquire_owned() else {
        continue;
      };
      let srv = Arc::clone(&server);
      let dispatch = Arc::clone(&dispatch);
      tokio::spawn(async move {
        let _permit = permit;
        connect(stream, instance, srv, &*dispatch).await;
      });
    }
  });
  Ok(())
}

async fn connect<F, Fut>(mut stream: TcpStream, instance: Uuid, server: Shared, dispatch: &F)
where
  F: Fn(ToolCall) -> Fut,
  Fut: Future<Output = Result<String, ()>>,
{
  let mut prelude = [0u8; PRELUDE.len()];
  if !matches!(
    tokio::time::timeout(Duration::from_secs(3), stream.read_exact(&mut prelude)).await,
    Ok(Ok(_))
  ) || prelude != PRELUDE
  {
    return;
  }
  let id = Uuid::new_v4().simple().to_string()[..12].to_uppercase();
  let (tx, mut lifetime) = watch::channel(Instant::now() + PAIR);
  {
    let mut state = server.lock().unwrap();
    if state
      .listener
      .as_ref()
      .is_none_or(|s| s.instance != instance)
      || state.clients.contains_key(&id)
    {
      return;
    }
    state.clients.insert(
      id.clone(),
      Client {
        grant: None,
        expires: tx,
      },
    );
  }
  let cancel = async {
    loop {
      let until = *lifetime.borrow_and_update();
      tokio::select! {
        result = lifetime.changed() => if result.is_err() { break },
        _ = tokio::time::sleep_until(until.into()) => break,
      }
    }
  };
  let serve = async {
    if stream.write_all(instance.as_bytes()).await.is_ok() {
      let _ = conversation(stream, &id, &server, dispatch).await;
    }
  };
  tokio::select! { biased; _ = cancel => {}, _ = serve => {} }
  server.lock().unwrap().revoke(&id);
}

#[derive(Default)]
pub(super) struct SessionMemory {
  order: VecDeque<String>,
  turns: BTreeMap<String, VecDeque<(String, String)>>,
}

impl SessionMemory {
  pub(super) fn format_prompt(&self, session_id: &str, prompt: &str) -> String {
    let Some(history) = self.turns.get(session_id) else {
      return prompt.to_string();
    };
    if history.is_empty() {
      return prompt.to_string();
    }
    let mut out = format!("[Conversation History (session: {session_id})]\n");
    for (u, a) in history {
      out.push_str("User: ");
      out.push_str(u);
      out.push('\n');
      out.push_str("Assistant: ");
      out.push_str(a);
      out.push('\n');
    }
    out.push_str("[Current Request]\n");
    out.push_str(prompt);
    out
  }

  pub(super) fn record_turn(&mut self, session_id: &str, user_prompt: &str, assistant_reply: &str) {
    if !self.turns.contains_key(session_id) {
      while self.turns.len() >= MAX_SESSIONS_PER_CONN {
        if let Some(oldest) = self.order.pop_front() {
          self.turns.remove(&oldest);
        } else {
          break;
        }
      }
      self.order.push_back(session_id.to_string());
    } else if let Some(pos) = self.order.iter().position(|s| s == session_id) {
      self.order.remove(pos);
      self.order.push_back(session_id.to_string());
    }
    let entry = self.turns.entry(session_id.to_string()).or_default();
    while entry.len() >= MAX_TURNS_PER_SESSION {
      entry.pop_front();
    }
    let u: String = user_prompt.chars().take(MAX_HISTORY_ENTRY_CHARS).collect();
    let a: String = assistant_reply
      .chars()
      .take(MAX_HISTORY_ENTRY_CHARS)
      .collect();
    entry.push_back((u, a));
  }

  #[cfg(test)]
  pub(super) fn clear(&mut self) {
    self.order.clear();
    self.turns.clear();
  }

  #[cfg(test)]
  pub(super) fn session_count(&self) -> usize {
    self.turns.len()
  }

  #[cfg(test)]
  pub(super) fn turn_count(&self, session_id: &str) -> usize {
    self.turns.get(session_id).map_or(0, VecDeque::len)
  }
}

fn valid_session_id(raw: &str) -> bool {
  !raw.is_empty()
    && raw.len() <= 64
    && raw
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

enum CallPlan {
  Ask {
    prompt: String,
    session_id: Option<String>,
  },
  QuotaSummary,
  SearchNotes {
    query: String,
    limit: usize,
  },
  SaveNote {
    title: String,
    content: String,
    tags: Vec<String>,
  },
  AskGroup {
    group_id: String,
    prompt: String,
  },
}

enum Request {
  Reply(Value),
  Ignore,
  Call(Value, CallPlan),
}

#[derive(Default)]
enum Protocol {
  #[default]
  New,
  Initializing,
  Legacy,
  Modern,
}

fn error(id: &Value, code: i32, message: &str) -> Value {
  json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn tool_result(id: &Value, text: &str, failed: bool) -> Value {
  json!({"jsonrpc":"2.0","id":id,"result":{"resultType":"complete",
    "content":[{"type":"text","text":text}],"isError":failed}})
}

fn tools_catalog() -> Value {
  json!([
    {
      "name": "agentme_status",
      "description": "Get this connection's local pairing code or authorization status.",
      "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
    },
    {
      "name": "agentme_ask",
      "description": "Send one text prompt to the authorized AI account. Optional session_id keeps short in-memory context for this connection only. May consume quota. No desktop control.",
      "inputSchema": {
        "type": "object",
        "properties": {
          "prompt": {"type": "string", "minLength": 1, "maxLength": 12000},
          "session_id": {"type": "string", "minLength": 1, "maxLength": 64, "pattern": "^[A-Za-z0-9_-]{1,64}$"}
        },
        "required": ["prompt"],
        "additionalProperties": false
      }
    },
    {
      "name": "agentme_quota_summary",
      "description": "Return redacted per-account remaining quota percentages and reset info (requires allowQuota scope).",
      "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
    },
    {
      "name": "agentme_search_notes",
      "description": "Search local AgentMe notes (read-only, requires allowNotesRead scope).",
      "inputSchema": {
        "type": "object",
        "properties": {
          "query": {"type": "string", "maxLength": 200},
          "limit": {"type": "integer", "minimum": 1, "maximum": 20}
        },
        "additionalProperties": false
      }
    },
    {
      "name": "agentme_save_note",
      "description": "Create a new note in AgentMe tagged as MCP (create-only, never overwrites or deletes; requires allowNotesWrite scope).",
      "inputSchema": {
        "type": "object",
        "properties": {
          "title": {"type": "string", "minLength": 1, "maxLength": 120},
          "content": {"type": "string", "minLength": 1, "maxLength": 20000},
          "tags": {
            "type": "array",
            "items": {"type": "string", "maxLength": 32},
            "maxItems": 8
          }
        },
        "required": ["title", "content"],
        "additionalProperties": false
      }
    },
    {
      "name": "agentme_ask_group",
      "description": "Send one prompt to a multi-AI group chat in AgentMe and return summarized replies (requires allowGroupAsk scope).",
      "inputSchema": {
        "type": "object",
        "properties": {
          "prompt": {"type": "string", "minLength": 1, "maxLength": 4000},
          "group_id": {"type": "string", "minLength": 1, "maxLength": 128}
        },
        "required": ["prompt"],
        "additionalProperties": false
      }
    }
  ])
}

fn format_status_text(client: &str, grant: Option<&Grant>) -> String {
  let Some(g) = grant else {
    return format!(
      "在 AgentMe 设置 → 高级与扩展 → 本机 MCP 中输入连接编号 {client}，选择账号并授权。"
    );
  };
  let mut perms = vec!["ask"];
  if g.scopes.allow_quota {
    perms.push("quota");
  }
  if g.scopes.allow_notes_read {
    perms.push("notes:read");
  }
  if g.scopes.allow_notes_write {
    perms.push("notes:write");
  }
  if g.scopes.allow_group_ask {
    perms.push("group:ask");
  }
  let mut text = format!(
    "Connected to authorized account ({}). Scopes: {}.",
    g.label,
    perms.join(", ")
  );
  if let Some(gid) = &g.group_id {
    text.push_str(&format!(" Default group: {gid}."));
  }
  text
}

impl Protocol {
  fn request(&mut self, bytes: &[u8], client: &str, grant: Option<&Grant>) -> Request {
    let Ok(msg) = serde_json::from_slice::<Value>(bytes) else {
      return Request::Reply(error(&Value::Null, -32700, "Parse error"));
    };
    let method = msg["method"].as_str().unwrap_or("");
    let id = &msg["id"];
    if msg["jsonrpc"] != "2.0" || method.is_empty() {
      return Request::Reply(error(&Value::Null, -32600, "Invalid request"));
    }
    if msg.get("id").is_none() && method.starts_with("notifications/") {
      if method == "notifications/initialized" && matches!(self, Self::Initializing) {
        *self = Self::Legacy;
      }
      return Request::Ignore;
    }
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
      return Request::Reply(error(&Value::Null, -32600, "Invalid request id"));
    }
    let params = &msg["params"];
    let reply = |result: Value| Request::Reply(json!({"jsonrpc":"2.0","id":id,"result":result}));
    let info = json!({"name":"agentme-local","version":env!("CARGO_PKG_VERSION")});
    let status = format_status_text(client, grant);
    if method == "initialize" && matches!(self, Self::New) {
      let version = match params["protocolVersion"].as_str() {
        Some(v @ ("2025-06-18" | "2025-03-26" | "2024-11-05")) => v,
        _ => LEGACY,
      };
      *self = Self::Initializing;
      return reply(json!({"protocolVersion":version,"serverInfo":info,"capabilities":{"tools":{}},"instructions":status}));
    }
    let meta = &params["_meta"];
    let version = &meta["io.modelcontextprotocol/protocolVersion"];
    if matches!(self, Self::New | Self::Modern) {
      if version != MODERN {
        return Request::Reply(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32022,
          "message":"Unsupported protocol version","data":{"supported":[MODERN,LEGACY],"requested":version}}}));
      }
      if !meta["io.modelcontextprotocol/clientCapabilities"].is_object() {
        return Request::Reply(error(id, -32602, "Missing client capabilities"));
      }
      *self = Self::Modern;
    }
    match method {
      "ping" => reply(json!({})),
      "server/discover" if matches!(self, Self::Modern) => reply(json!({
        "resultType": "complete",
        "_meta": {"io.modelcontextprotocol/serverInfo": info},
        "supportedVersions": [MODERN, LEGACY],
        "capabilities": {"tools": {}},
        "instructions": status
      })),
      _ if matches!(self, Self::Initializing) => Request::Reply(error(id, -32002, "Not initialized")),
      "tools/list" => reply(json!({"resultType": "complete", "tools": tools_catalog()})),
      "tools/call" => self.parse_tool_call(id, params, grant, &status),
      _ => Request::Reply(error(id, -32601, "Method not found")),
    }
  }

  fn parse_tool_call(
    &self,
    id: &Value,
    params: &Value,
    grant: Option<&Grant>,
    status: &str,
  ) -> Request {
    let name = params["name"].as_str().unwrap_or("");
    let args = &params["arguments"];
    match name {
      "agentme_status" => {
        if !(args.is_null() || args.as_object().is_some_and(|a| a.is_empty())) {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        }
        Request::Reply(tool_result(id, status, false))
      }
      "agentme_ask" => {
        let Some(obj) = args.as_object() else {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        };
        if !obj.keys().all(|k| k == "prompt" || k == "session_id") {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        }
        let prompt = obj.get("prompt").and_then(Value::as_str).unwrap_or("").trim();
        if prompt.is_empty() || prompt.chars().count() > 12000 {
          return Request::Reply(error(id, -32602, "Invalid prompt"));
        }
        let session_id = match obj.get("session_id") {
          None | Some(Value::Null) => None,
          Some(Value::String(s)) if valid_session_id(s) => Some(s.clone()),
          _ => return Request::Reply(error(id, -32602, "Invalid session_id")),
        };
        if grant.is_none() {
          return Request::Reply(tool_result(id, status, true));
        }
        Request::Call(
          id.clone(),
          CallPlan::Ask {
            prompt: prompt.into(),
            session_id,
          },
        )
      }
      "agentme_quota_summary" => {
        if !(args.is_null() || args.as_object().is_some_and(|a| a.is_empty())) {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        }
        let Some(g) = grant else {
          return Request::Reply(tool_result(id, status, true));
        };
        if !g.scopes.allow_quota {
          return Request::Reply(tool_result(
            id,
            "此连接未授权查看额度摘要（需在 AgentMe 中勾选 allowQuota）。",
            true,
          ));
        }
        Request::Call(id.clone(), CallPlan::QuotaSummary)
      }
      "agentme_search_notes" => {
        let obj = match args {
          Value::Null => None,
          Value::Object(map) => {
            if !map.keys().all(|k| k == "query" || k == "limit") {
              return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
            }
            Some(map)
          }
          _ => return Request::Reply(error(id, -32602, "Invalid tool or arguments")),
        };
        let query = match obj.and_then(|m| m.get("query")) {
          None | Some(Value::Null) => String::new(),
          Some(Value::String(s)) if s.chars().count() <= 200 => s.trim().to_string(),
          _ => return Request::Reply(error(id, -32602, "Invalid query")),
        };
        let limit = match obj.and_then(|m| m.get("limit")) {
          None | Some(Value::Null) => 10usize,
          Some(v) => match v.as_u64() {
            Some(n) if (1..=20).contains(&n) => n as usize,
            _ => return Request::Reply(error(id, -32602, "Invalid limit")),
          },
        };
        let Some(g) = grant else {
          return Request::Reply(tool_result(id, status, true));
        };
        if !g.scopes.allow_notes_read {
          return Request::Reply(tool_result(
            id,
            "此连接未授权检索笔记（需在 AgentMe 中勾选 allowNotesRead）。",
            true,
          ));
        }
        Request::Call(id.clone(), CallPlan::SearchNotes { query, limit })
      }
      "agentme_save_note" => {
        let Some(obj) = args.as_object() else {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        };
        if !obj
          .keys()
          .all(|k| k == "title" || k == "content" || k == "tags")
        {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        }
        let title = obj.get("title").and_then(Value::as_str).unwrap_or("").trim();
        if title.is_empty() || title.chars().count() > 120 {
          return Request::Reply(error(id, -32602, "Invalid note title"));
        }
        let content = obj
          .get("content")
          .and_then(Value::as_str)
          .unwrap_or("")
          .trim();
        if content.is_empty() || content.chars().count() > 20000 {
          return Request::Reply(error(id, -32602, "Invalid note content"));
        }
        let tags = match obj.get("tags") {
          None | Some(Value::Null) => Vec::new(),
          Some(Value::Array(arr)) if arr.len() <= 8 => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
              let Some(raw) = item.as_str() else {
                return Request::Reply(error(id, -32602, "Invalid note tags"));
              };
              let trimmed = raw.trim();
              if trimmed.is_empty() || trimmed.chars().count() > 32 {
                return Request::Reply(error(id, -32602, "Invalid note tags"));
              }
              out.push(trimmed.to_string());
            }
            out
          }
          _ => return Request::Reply(error(id, -32602, "Invalid note tags")),
        };
        let Some(g) = grant else {
          return Request::Reply(tool_result(id, status, true));
        };
        if !g.scopes.allow_notes_write {
          return Request::Reply(tool_result(
            id,
            "此连接未授权新增笔记（需在 AgentMe 中勾选 allowNotesWrite）。",
            true,
          ));
        }
        Request::Call(
          id.clone(),
          CallPlan::SaveNote {
            title: title.to_string(),
            content: content.to_string(),
            tags,
          },
        )
      }
      "agentme_ask_group" => {
        let Some(obj) = args.as_object() else {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        };
        if !obj.keys().all(|k| k == "prompt" || k == "group_id") {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        }
        let prompt = obj.get("prompt").and_then(Value::as_str).unwrap_or("").trim();
        if prompt.is_empty() || prompt.chars().count() > 4000 {
          return Request::Reply(error(id, -32602, "Invalid prompt"));
        }
        let requested_group = match obj.get("group_id") {
          None | Some(Value::Null) => None,
          Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 128 {
              return Request::Reply(error(id, -32602, "Invalid group_id"));
            }
            Some(trimmed.to_string())
          }
          _ => return Request::Reply(error(id, -32602, "Invalid group_id")),
        };
        let Some(g) = grant else {
          return Request::Reply(tool_result(id, status, true));
        };
        if !g.scopes.allow_group_ask {
          return Request::Reply(tool_result(
            id,
            "此连接未授权群聊会诊（需在 AgentMe 中勾选 allowGroupAsk）。",
            true,
          ));
        }
        let target_group_id = match (&g.group_id, requested_group) {
          (Some(pinned), None) => pinned.clone(),
          (Some(pinned), Some(req)) if req == *pinned => pinned.clone(),
          (Some(_), Some(_)) => {
            return Request::Reply(tool_result(
              id,
              "此连接仅限向已授权的指定群聊发起会诊。",
              true,
            ));
          }
          (None, Some(req)) => req,
          (None, None) => {
            return Request::Reply(tool_result(
              id,
              "请指定目标 group_id，或在 AgentMe 授权时选择默认群聊。",
              true,
            ));
          }
        };
        Request::Call(
          id.clone(),
          CallPlan::AskGroup {
            group_id: target_group_id,
            prompt: prompt.to_string(),
          },
        )
      }
      _ => Request::Reply(error(id, -32602, "Invalid tool or arguments")),
    }
  }
}

struct InFlight<Fut> {
  id: Value,
  account: Account,
  session_turn: Option<(String, String)>,
  work: std::pin::Pin<Box<tokio::time::Timeout<Fut>>>,
}

async fn conversation<F, Fut>(
  stream: TcpStream,
  client: &str,
  server: &Shared,
  dispatch: &F,
) -> std::io::Result<()>
where
  F: Fn(ToolCall) -> Fut,
  Fut: Future<Output = Result<String, ()>>,
{
  let (read, mut write) = stream.into_split();
  let mut input = BufReader::new(read);
  let mut protocol = Protocol::New;
  let mut line = Vec::new();
  let mut sessions = SessionMemory::default();
  let mut in_flight: Option<InFlight<Fut>> = None;
  loop {
    let mut bounded = (&mut input).take(MAX_LINE + 1 - line.len() as u64);
    let response = tokio::select! {
      biased;
      n = bounded.read_until(b'\n', &mut line) => {
        if n? == 0 || line.len() as u64 > MAX_LINE || line.last() != Some(&b'\n') {
          return Ok(());
        }
        let grant = server.lock().unwrap().grant_for(client);
        let bytes = std::mem::take(&mut line);
        match protocol.request(&bytes, client, grant.as_ref()) {
          Request::Ignore => {
            if let Ok(msg) = serde_json::from_slice::<Value>(&bytes) {
              if msg["method"] == "notifications/cancelled"
                && in_flight
                  .as_ref()
                  .is_some_and(|f| f.id == msg["params"]["requestId"])
              {
                in_flight = None;
              }
            }
            continue;
          }
          Request::Reply(reply) => reply,
          Request::Call(id, plan) => {
            if in_flight.is_some() {
              tool_result(&id, "This connection already has a pending request.", true)
            } else if let Some(grant) = grant {
              let (call, session_turn) = match plan {
                CallPlan::Ask { prompt, session_id } => {
                  let formatted = match session_id.as_deref() {
                    Some(sid) => sessions.format_prompt(sid, &prompt),
                    None => prompt.clone(),
                  };
                  let turn = session_id.map(|sid| (sid, prompt));
                  (
                    ToolCall::Ask {
                      account: grant.account.clone(),
                      prompt: formatted,
                    },
                    turn,
                  )
                }
                CallPlan::QuotaSummary => (ToolCall::QuotaSummary, None),
                CallPlan::SearchNotes { query, limit } => {
                  (ToolCall::SearchNotes { query, limit }, None)
                }
                CallPlan::SaveNote { title, content, tags } => {
                  (ToolCall::SaveNote { title, content, tags }, None)
                }
                CallPlan::AskGroup { group_id, prompt } => {
                  (ToolCall::AskGroup { group_id, prompt }, None)
                }
              };
              let work = tokio::time::timeout(Duration::from_secs(180), dispatch(call));
              in_flight = Some(InFlight {
                id,
                account: grant.account,
                session_turn,
                work: Box::pin(work),
              });
              continue;
            } else {
              return Ok(());
            }
          }
        }
      }
      result = async {
        let f = in_flight.as_mut().unwrap();
        (&mut f.work).await
      }, if in_flight.is_some() => {
        let f = in_flight.take().unwrap();
        if server
          .lock()
          .unwrap()
          .grant_for(client)
          .map(|g| g.account)
          != Some(f.account)
        {
          return Ok(());
        }
        match result {
          Ok(Ok(text)) if !text.trim().is_empty() && text.len() <= 512 * 1024 => {
            if let Some((sid, raw_prompt)) = f.session_turn {
              sessions.record_turn(&sid, &raw_prompt, &text);
            }
            tool_result(&f.id, &text, false)
          }
          _ => tool_result(
            &f.id,
            "Result unavailable or unverified. Delivery is uncertain. Do not retry automatically.",
            true,
          ),
        }
      }
    };
    let mut bytes = response.to_string().into_bytes();
    bytes.push(b'\n');
    tokio::time::timeout(Duration::from_secs(5), write.write_all(&bytes)).await??;
  }
}
