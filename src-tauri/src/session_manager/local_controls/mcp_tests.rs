use super::*;
use super::super::tests::account;
use crate::{providers::ProviderId, storage::AccountsStoreFile};
use tokio::io::BufStream;

type ClientSocket = BufStream<TcpStream>;

async fn read(client: &mut ClientSocket) -> Option<Value> {
  let mut line = String::new();
  let count = tokio::time::timeout(Duration::from_secs(2), client.read_line(&mut line)).await.unwrap().unwrap();
  (count > 0).then(|| serde_json::from_str(&line).unwrap())
}

async fn send(client: &mut ClientSocket, msg: Value) {
  client.write_all(format!("{msg}\n").as_bytes()).await.unwrap();
  client.flush().await.unwrap();
}

async fn rpc(client: &mut ClientSocket, msg: Value) -> Value {
  send(client, msg).await;
  read(client).await.unwrap()
}

async fn connect(server: &Shared) -> (ClientSocket, String) {
  let (port, instance) = {
    let lock = server.lock().unwrap();
    let srv = lock.listener.as_ref().unwrap();
    (srv.port, srv.instance)
  };
  let mut client = BufStream::new(TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await.unwrap());
  client.write_all(PRELUDE).await.unwrap();
  client.flush().await.unwrap();
  let mut reply = [0;16];
  client.read_exact(&mut reply).await.unwrap();
  assert_eq!(&reply, instance.as_bytes());
  let init = rpc(&mut client, json!({"jsonrpc":"2.0","id":1,"method":"initialize",
    "params":{"protocolVersion":LEGACY,"capabilities":{},"clientInfo":{"name":"mock","version":"1"}}})).await;
  assert_eq!(init["result"]["protocolVersion"], LEGACY);
  let id = init["result"]["instructions"].as_str().unwrap().split("编号 ").nth(1).unwrap()
    .chars().take(12).collect::<String>();
  send(&mut client, json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await;
  // Synchronize the notification before a test expires or revokes this socket.
  assert_eq!(rpc(&mut client, json!({"jsonrpc":"2.0","id":"ready","method":"ping"})).await["id"], "ready");
  (client, id)
}

fn ask(prompt: &str) -> Value {
  json!({"jsonrpc":"2.0","method":"tools/call","id":"same-request-id",
    "params":{"name":"agentme_ask","arguments":{"prompt":prompt}}})
}

#[tokio::test]
async fn loopback_scopes_clients_and_handles_cancellation_revocation_and_shutdown() {
  let mut store = AccountsStoreFile::default();
  let a = account(&mut store, ProviderId::hark(), "alpha");
  let b = account(&mut store, ProviderId::xiaodou(), "beta");
  let server = Shared::default();
  assert!(server.lock().unwrap().status().is_null());
  let (events, mut rx) = tokio::sync::mpsc::unbounded_channel();
  start(server.clone(), move |account, prompt| {
    let _ = events.send(());
    async move {
      if prompt == "pending" { std::future::pending::<()>().await; }
      Ok(format!("{}-{prompt}", account.key.uuid))
    }
  }).await.unwrap();
  let (mut one, id1) = connect(&server).await;
  let (mut two, id2) = connect(&server).await;
  assert_ne!(id1, id2);
  let one_list = rpc(&mut one, json!({"jsonrpc":"2.0","method":"tools/list","id":2})).await;
  assert_eq!(one_list["result"]["tools"].as_array().unwrap().len(), 2);
  assert_eq!(rpc(&mut two, ask("test")).await["result"]["isError"], true);
  assert!(rx.try_recv().is_err());
  {
    let mut s = server.lock().unwrap();
    assert!(s.grant("wrong", a.clone()).is_err());
    s.grant(&id1, a.clone()).unwrap();
    assert!(s.grant(&id2, a).is_err());
    s.grant(&id2, b).unwrap();
  }
  let mut forged = ask("test");
  forged["params"]["arguments"]["account"] = json!("alpha");
  assert_eq!(rpc(&mut two, forged).await["error"]["code"], -32602);
  let mut forged = ask("unsafe");
  forged["params"]["name"] = json!("desktop");
  assert_eq!(rpc(&mut one, forged).await["error"]["code"], -32602);
  assert!(rx.try_recv().is_err());
  let (a, b) = tokio::join!(rpc(&mut one, ask("one")), rpc(&mut two, ask("two")));
  assert_eq!(a["result"]["content"][0]["text"], "alpha-one");
  assert_eq!(b["result"]["content"][0]["text"], "beta-two");
  for _ in 0..2 { rx.recv().await.unwrap(); }
  send(&mut one, ask("pending")).await;
  rx.recv().await.unwrap();
  send(&mut one, json!({"jsonrpc":"2.0","method":"notifications/cancelled",
    "params":{"requestId":"same-request-id"}})).await;
  assert_eq!(rpc(&mut one, ask("next")).await["result"]["content"][0]["text"], "alpha-next");
  rx.recv().await.unwrap();
  send(&mut one, ask("pending")).await;
  rx.recv().await.unwrap();
  server.lock().unwrap().revoke(&id1);
  assert!(read(&mut one).await.is_none());
  server.lock().unwrap().stop();
  assert!(read(&mut two).await.is_none());
  assert!(server.lock().unwrap().clients.is_empty());
}

#[tokio::test]
async fn browser_requests_never_reach_pairing_or_the_protocol_handler() {
  let server = Shared::default();
  start(server.clone(), |_, _| async { panic!("unexpected call") }).await.unwrap();
  let port = server.lock().unwrap().listener.as_ref().unwrap().port;
  let mut client = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await.unwrap();
  client.write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\n\r\n").await.unwrap();
  let mut byte = [0u8];
  let response = tokio::time::timeout(Duration::from_secs(2), client.read(&mut byte)).await.unwrap();
  assert!(matches!(response, Ok(0) | Err(_)));
  assert!(server.lock().unwrap().clients.is_empty());
  server.lock().unwrap().stop();
}

#[tokio::test]
async fn expired_or_disconnected_clients_cannot_reclaim_a_grant() {
  let mut store = AccountsStoreFile::default();
  let a = account(&mut store, ProviderId::hark(), "a");
  let server = Shared::default();
  start(server.clone(), |_, _| async { Ok("ok".into()) }).await.unwrap();
  let (mut one, id1) = connect(&server).await;
  {
    let mut state = server.lock().unwrap();
    state.grant(&id1, a.clone()).unwrap();
    state.clients[&id1].expires.send(Instant::now()).unwrap();
    assert!(state.account(&id1).is_none());
  }
  assert!(read(&mut one).await.is_none());
  let (mut two, id2) = connect(&server).await;
  assert_ne!(id1, id2);
  assert_eq!(rpc(&mut two, ask("test")).await["result"]["isError"], true);
  server.lock().unwrap().grant(&id2, a.clone()).unwrap();
  drop(two);
  tokio::time::timeout(Duration::from_secs(2), async {
    while !server.lock().unwrap().clients.is_empty() { tokio::task::yield_now().await; }
  }).await.unwrap();
  assert!(server.lock().unwrap().grant(&id2, a).is_err());
  server.lock().unwrap().stop();
}

#[test]
fn modern_discovery_and_legacy_handshake_are_separate() {
  let mut protocol = Protocol::New;
  let discover = json!({"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{
    "io.modelcontextprotocol/protocolVersion":MODERN,
    "io.modelcontextprotocol/clientCapabilities":{},
    "io.modelcontextprotocol/clientInfo":{"name":"test","version":"1"}
  }}});
  let Request::Reply(reply) = protocol.request(discover.to_string().as_bytes(), "test", false) else {panic!()};
  assert_eq!(reply["result"]["supportedVersions"][0], MODERN);
  assert!(matches!(protocol, Protocol::Modern));
  let Request::Reply(reply) = protocol.request(ask("bad").to_string().as_bytes(), "test", true) else {panic!()};
  assert_eq!(reply["error"]["code"], -32022);
  let mut legacy = Protocol::New;
  let init = json!({"jsonrpc":"2.0","id":"init","method":"initialize","params":{"protocolVersion":LEGACY}});
  legacy.request(init.to_string().as_bytes(), "mock", false);
  let Request::Reply(reply) = legacy.request(ask("bad").to_string().as_bytes(), "mock", true) else {panic!()};
  assert_eq!(reply["error"]["code"], -32002);
}
