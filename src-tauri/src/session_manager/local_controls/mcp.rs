//! One stdio process ↔ one loopback connection ↔ one temporary, manager-approved account.
//! There is deliberately no account-list, job lookup, desktop, CLI, file or browser tool.
use super::{Account, AccountKey};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{oneshot, watch};
use uuid::Uuid;

const MAX_LINE: u64 = 64 * 1024;
const PAIR: Duration = Duration::from_secs(120);
const GRANT: Duration = Duration::from_secs(15 * 60);
const MODERN: &str = "2026-07-28";
#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
const LEGACY: &str = "2025-11-25";
const PRELUDE: &[u8] = b"AgentMe-MCP-stdio/1\n";

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn try_mcp_stdio() -> bool {
  let mut args = std::env::args_os().skip(1);
  if args.next().as_deref() != Some(std::ffi::OsStr::new("--agentme-mcp")) {
    return false;
  }
  let port = args.next().and_then(|s| s.to_str()?.parse::<u16>().ok());
  let instance = args.next().and_then(|s| s.to_str()?.parse::<Uuid>().ok());
  if let (Some(port @ 1024..), Some(instance), None) = (port, instance, args.next()) {
    let _ = forward_stdio(port, instance);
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
    if n == 0 { return Ok(()); }
    stdout.write_all(&chunk[..n])?;
    stdout.flush()?;
  }
}

struct Listener {
  port: u16,
  instance: Uuid,
  _shutdown: oneshot::Sender<()>,
}

struct Client {
  account: Option<Account>,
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
    self.clients.retain(|_, c| *c.expires.borrow() > Instant::now()
      && c.account.as_ref().is_none_or(&valid));
  }

  pub(super) fn grant(&mut self, id: &str, account: Account) -> Result<(), String> {
    if !eligible(&account.key) {
      return Err("此账号暂不支持隔离调用".into());
    }
    if self.clients.values().any(|c| c.account.as_ref().is_some_and(|a| a.key == account.key)) {
      return Err("此账号已授权给另一个连接，请先撤销".into());
    }
    let client = self.clients.get_mut(id).filter(|c| c.account.is_none() && *c.expires.borrow() > Instant::now())
      .ok_or("连接编号无效、已授权或已过期")?;
    client.expires.send(Instant::now() + GRANT).map_err(|_| "连接已断开")?;
    client.account = Some(account);
    Ok(())
  }

  fn account(&self, id: &str) -> Option<Account> {
    self.listener.as_ref()?;
    self.clients.get(id).filter(|c| *c.expires.borrow() > Instant::now())?.account.clone()
  }

  pub(super) fn status(&self) -> Value {
    let Some(server) = &self.listener else { return Value::Null };
    let clients = self.clients.iter().filter_map(|(id, c)| {
      let a = c.account.as_ref()?;
      let remaining = c.expires.borrow().saturating_duration_since(Instant::now()).as_secs();
      Some(json!({"id":id,"account":a.key,"remaining":remaining}))
    }).collect::<Vec<_>>();
    json!({
      "command": std::env::current_exe().ok(),
      "args": ["--agentme-mcp", server.port.to_string(), server.instance.to_string()],
      "clients":clients
    })
  }
}

pub(super) fn eligible(key: &AccountKey) -> bool {
  key.provider_id.is_hark() || key.provider_id.is_xiaodou()
}

type Shared = Arc<Mutex<Server>>;

pub(super) async fn start<F, Fut>(server: Shared, ask: F) -> Result<(), String>
where
  F: Fn(Account, String) -> Fut + Send + Sync + 'static,
  Fut: Future<Output = Result<String, ()>> + Send,
{
  let socket = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await.map_err(|_| "本机监听失败")?;
  let port = socket.local_addr().map_err(|_| "无法分配本机端口")?.port();
  let instance = Uuid::new_v4();
  let (tx, mut stop) = oneshot::channel();
  {
    let mut state = server.lock().unwrap();
    if state.listener.is_some() { return Ok(()); }
    state.listener = Some(Listener { port, instance, _shutdown: tx });
  }
  let ask = Arc::new(ask);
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
        if state.listener.as_ref().is_some_and(|s| s.instance == instance) { state.stop(); }
        return;
      };
      if !peer.ip().is_loopback() { continue; }
      let Ok(permit) = permits.clone().try_acquire_owned() else { continue };
      let srv = Arc::clone(&server);
      let ask = Arc::clone(&ask);
      tokio::spawn(async move {
        let _permit = permit;
        connect(stream, instance, srv, &*ask).await;
      });
    }
  });
  Ok(())
}

async fn connect<F, Fut>(mut stream: TcpStream, instance: Uuid, server: Shared, ask: &F)
where
  F: Fn(Account, String) -> Fut,
  Fut: Future<Output = Result<String, ()>>,
{
  let mut prelude = [0u8; PRELUDE.len()];
  if !matches!(tokio::time::timeout(Duration::from_secs(3), stream.read_exact(&mut prelude)).await, Ok(Ok(_)))
    || prelude != PRELUDE { return; }
  let id = Uuid::new_v4().simple().to_string()[..12].to_uppercase();
  let (tx, mut lifetime) = watch::channel(Instant::now() + PAIR);
  {
    let mut state = server.lock().unwrap();
    if state.listener.as_ref().is_none_or(|s| s.instance != instance) || state.clients.contains_key(&id) {
      return;
    }
    state.clients.insert(id.clone(), Client { account: None, expires: tx });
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
      let _ = conversation(stream, &id, &server, ask).await;
    }
  };
  tokio::select! { biased; _ = cancel => {}, _ = serve => {} }
  server.lock().unwrap().revoke(&id);
}

enum Request {
  Reply(Value),
  Ignore,
  Ask(Value, String),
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

impl Protocol {
  fn request(&mut self, bytes: &[u8], client: &str, granted: bool) -> Request {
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
    let status = if granted { "Connected to the authorized account.".into() } else {
      format!("在 AgentMe 设置 → 高级与扩展 → 本机 MCP 中输入连接编号 {client}，选择账号并授权。")
    };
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
      "server/discover" if matches!(self, Self::Modern) =>
        reply(json!({"resultType":"complete","_meta":{"io.modelcontextprotocol/serverInfo":info},
          "supportedVersions":[MODERN,LEGACY],"capabilities":{"tools":{}},"instructions":status})),
      _ if matches!(self, Self::Initializing) => Request::Reply(error(id, -32002, "Not initialized")),
      "tools/list" => reply(json!({"resultType":"complete","tools":[
        {"name":"agentme_status","description":"Get this connection's local pairing code or authorization status.",
          "inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"agentme_ask","description":"Send one text prompt to the authorized AI account. May consume quota. No desktop control.",
          "inputSchema":{"type":"object","properties":{"prompt":{"type":"string","minLength":1,"maxLength":12000}},
            "required":["prompt"],"additionalProperties":false}}
      ]})),
      "tools/call" => {
        let args = &params["arguments"];
        if params["name"] == "agentme_status" && (args.is_null() || args.as_object().is_some_and(|a| a.is_empty())) {
          return Request::Reply(tool_result(id, &status, false));
        }
        if params["name"] != "agentme_ask" || !args.as_object().is_some_and(|a| a.len() == 1) {
          return Request::Reply(error(id, -32602, "Invalid tool or arguments"));
        }
        let prompt = args["prompt"].as_str().unwrap_or("").trim();
        if prompt.is_empty() || prompt.chars().count() > 12000 {
          return Request::Reply(error(id, -32602, "Invalid prompt"));
        }
        if !granted { return Request::Reply(tool_result(id, &status, true)); }
        Request::Ask(id.clone(), prompt.into())
      }
      _ => Request::Reply(error(id, -32601, "Method not found")),
    }
  }
}

async fn conversation<F, Fut>(stream: TcpStream, client: &str, server: &Shared, ask: &F) -> std::io::Result<()>
where
  F: Fn(Account, String) -> Fut,
  Fut: Future<Output = Result<String, ()>>,
{
  let (read, mut write) = stream.into_split();
  let mut input = BufReader::new(read);
  let mut protocol = Protocol::New;
  let mut line = Vec::new();
  let mut in_flight: Option<(Value, Account, std::pin::Pin<Box<tokio::time::Timeout<Fut>>>)> = None;
  loop {
    let mut bounded = (&mut input).take(MAX_LINE + 1 - line.len() as u64);
    let response = tokio::select! {
      biased;
      n = bounded.read_until(b'\n', &mut line) => {
        if n? == 0 || line.len() as u64 > MAX_LINE || line.last() != Some(&b'\n') { return Ok(()); }
        let account = server.lock().unwrap().account(client);
        let bytes = std::mem::take(&mut line);
        match protocol.request(&bytes, client, account.is_some()) {
          Request::Ignore => {
            if let Ok(msg) = serde_json::from_slice::<Value>(&bytes) {
              if msg["method"] == "notifications/cancelled" && in_flight.as_ref()
                .is_some_and(|(id, _, _)| id == &msg["params"]["requestId"]) { in_flight = None; }
            }
            continue;
          }
          Request::Reply(reply) => reply,
          Request::Ask(id, prompt) => {
            if in_flight.is_some() {
              tool_result(&id, "This connection already has a pending request.", true)
            } else if let Some(account) = account {
              let work = tokio::time::timeout(Duration::from_secs(180), ask(account.clone(), prompt));
              in_flight = Some((id, account, Box::pin(work)));
              continue;
            } else { return Ok(()); }
          }
        }
      }
      result = async {
        let (_, _, work) = in_flight.as_mut().unwrap();
        work.await
      }, if in_flight.is_some() => {
        let (id, account, _) = in_flight.take().unwrap();
        if server.lock().unwrap().account(client) != Some(account) { return Ok(()); }
        match result {
          Ok(Ok(text)) if !text.trim().is_empty() && text.len() <= 512 * 1024 => tool_result(&id, &text, false),
          _ => tool_result(&id, "Result unavailable or unverified. Delivery is uncertain. Do not retry automatically.", true),
        }
      }
    };
    let mut bytes = response.to_string().into_bytes();
    bytes.push(b'\n');
    tokio::time::timeout(Duration::from_secs(5), write.write_all(&bytes)).await??;
  }
}
