use super::*;
use super::super::tests::account;
use crate::{
  providers::ProviderId,
  storage::{AccountsStoreFile, ExternalAgentKind, ExternalAgentRecord},
};
use tokio::io::BufStream;

type ClientSocket = BufStream<TcpStream>;

async fn read(client: &mut ClientSocket) -> Option<Value> {
  let mut line = String::new();
  let count = tokio::time::timeout(Duration::from_secs(2), client.read_line(&mut line))
    .await
    .unwrap()
    .unwrap();
  (count > 0).then(|| serde_json::from_str(&line).unwrap())
}

async fn send(client: &mut ClientSocket, msg: Value) {
  client
    .write_all(format!("{msg}\n").as_bytes())
    .await
    .unwrap();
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
  let mut client = BufStream::new(
    TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
      .await
      .unwrap(),
  );
  client.write_all(PRELUDE).await.unwrap();
  client.flush().await.unwrap();
  let mut reply = [0; 16];
  client.read_exact(&mut reply).await.unwrap();
  assert_eq!(&reply, instance.as_bytes());
  let init = rpc(
    &mut client,
    json!({"jsonrpc":"2.0","id":1,"method":"initialize",
      "params":{"protocolVersion":LEGACY,"capabilities":{},"clientInfo":{"name":"mock","version":"1"}}}),
  )
  .await;
  assert_eq!(init["result"]["protocolVersion"], LEGACY);
  let id = init["result"]["instructions"]
    .as_str()
    .unwrap()
    .split("编号 ")
    .nth(1)
    .unwrap()
    .chars()
    .take(12)
    .collect::<String>();
  send(
    &mut client,
    json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
  )
  .await;
  // Synchronize the notification before a test expires or revokes this socket.
  assert_eq!(
    rpc(&mut client, json!({"jsonrpc":"2.0","id":"ready","method":"ping"}))
      .await["id"],
    "ready"
  );
  (client, id)
}

fn ask(prompt: &str) -> Value {
  json!({"jsonrpc":"2.0","method":"tools/call","id":"same-request-id",
    "params":{"name":"agentme_ask","arguments":{"prompt":prompt}}})
}

fn grant_default(server: &Shared, id: &str, acc: Account) -> Result<(), String> {
  server.lock().unwrap().grant(
    id,
    acc,
    "test-label".into(),
    McpGrantScopes::default(),
    None,
    None,
  )
}

#[tokio::test]
async fn loopback_scopes_clients_and_handles_cancellation_revocation_and_shutdown() {
  let mut store = AccountsStoreFile::default();
  let a = account(&mut store, ProviderId::hark(), "alpha");
  let b = account(&mut store, ProviderId::xiaodou(), "beta");
  let server = Shared::default();
  assert!(server.lock().unwrap().status().is_null());
  let (events, mut rx) = tokio::sync::mpsc::unbounded_channel();
  start(server.clone(), None, move |call| {
    let _ = events.send(());
    async move {
      match call {
        ToolCall::Ask { account, prompt } => {
          if prompt == "pending" {
            std::future::pending::<()>().await;
          }
          Ok(format!("{}-{prompt}", account.key.uuid))
        }
        _ => Err(()),
      }
    }
  })
  .await
  .unwrap();
  assert_eq!(
    server.lock().unwrap().status()["stableArgs"],
    json!(["--agentme-mcp"])
  );
  let (mut one, id1) = connect(&server).await;
  let (mut two, id2) = connect(&server).await;
  assert_ne!(id1, id2);
  let one_list = rpc(
    &mut one,
    json!({"jsonrpc":"2.0","method":"tools/list","id":2}),
  )
  .await;
  assert_eq!(one_list["result"]["tools"].as_array().unwrap().len(), 6);
  assert_eq!(rpc(&mut two, ask("test")).await["result"]["isError"], true);
  assert!(rx.try_recv().is_err());
  assert!(grant_default(&server, "wrong", a.clone()).is_err());
  grant_default(&server, &id1, a.clone()).unwrap();
  assert!(grant_default(&server, &id2, a).is_err());
  grant_default(&server, &id2, b).unwrap();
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
  for _ in 0..2 {
    rx.recv().await.unwrap();
  }
  send(&mut one, ask("pending")).await;
  rx.recv().await.unwrap();
  send(
    &mut one,
    json!({"jsonrpc":"2.0","method":"notifications/cancelled",
      "params":{"requestId":"same-request-id"}}),
  )
  .await;
  assert_eq!(
    rpc(&mut one, ask("next")).await["result"]["content"][0]["text"],
    "alpha-next"
  );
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
  start(server.clone(), None, |_| async { panic!("unexpected call") })
    .await
    .unwrap();
  let port = server.lock().unwrap().listener.as_ref().unwrap().port;
  let mut client = TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
    .await
    .unwrap();
  client
    .write_all(b"POST / HTTP/1.1\r\nHost: localhost\r\n\r\n")
    .await
    .unwrap();
  let mut byte = [0u8];
  let response = tokio::time::timeout(Duration::from_secs(2), client.read(&mut byte))
    .await
    .unwrap();
  assert!(matches!(response, Ok(0) | Err(_)));
  assert!(server.lock().unwrap().clients.is_empty());
  server.lock().unwrap().stop();
}

#[tokio::test]
async fn expired_or_disconnected_clients_cannot_reclaim_a_grant() {
  let mut store = AccountsStoreFile::default();
  let a = account(&mut store, ProviderId::hark(), "a");
  let server = Shared::default();
  start(server.clone(), None, |_| async { Ok("ok".into()) })
    .await
    .unwrap();
  let (mut one, id1) = connect(&server).await;
  grant_default(&server, &id1, a.clone()).unwrap();
  {
    let state = server.lock().unwrap();
    state.clients[&id1].expires.send(Instant::now()).unwrap();
    assert!(state.account(&id1).is_none());
  }
  assert!(read(&mut one).await.is_none());
  let (mut two, id2) = connect(&server).await;
  assert_ne!(id1, id2);
  assert_eq!(rpc(&mut two, ask("test")).await["result"]["isError"], true);
  grant_default(&server, &id2, a.clone()).unwrap();
  drop(two);
  tokio::time::timeout(Duration::from_secs(2), async {
    while !server.lock().unwrap().clients.is_empty() {
      tokio::task::yield_now().await;
    }
  })
  .await
  .unwrap();
  assert!(grant_default(&server, &id2, a).is_err());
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
  let Request::Reply(reply) = protocol.request(discover.to_string().as_bytes(), "test", None)
  else {
    panic!()
  };
  assert_eq!(reply["result"]["supportedVersions"][0], MODERN);
  assert!(matches!(protocol, Protocol::Modern));
  let Request::Reply(reply) = protocol.request(ask("bad").to_string().as_bytes(), "test", None)
  else {
    panic!()
  };
  assert_eq!(reply["error"]["code"], -32022);
  let mut legacy = Protocol::New;
  let init = json!({"jsonrpc":"2.0","id":"init","method":"initialize","params":{"protocolVersion":LEGACY}});
  legacy.request(init.to_string().as_bytes(), "mock", None);
  let Request::Reply(reply) = legacy.request(ask("bad").to_string().as_bytes(), "mock", None)
  else {
    panic!()
  };
  assert_eq!(reply["error"]["code"], -32002);
}

#[tokio::test]
async fn endpoint_file_writes_reads_and_cleans_up_only_matching_instance() {
  let dir = std::env::temp_dir().join(format!("agentme-mcp-ep-{}", Uuid::new_v4().simple()));
  let _ = std::fs::remove_dir_all(&dir);
  std::fs::create_dir_all(&dir).unwrap();
  let ep_path = dir.join(ENDPOINT_FILENAME);

  let server = Shared::default();
  start(server.clone(), Some(dir.clone()), |_| async {
    Ok("ok".into())
  })
  .await
  .unwrap();

  let ep = read_endpoint_file(&ep_path).expect("endpoint file should be written on start");
  let (port, instance) = {
    let lock = server.lock().unwrap();
    let l = lock.listener.as_ref().unwrap();
    (l.port, l.instance)
  };
  assert_eq!(ep.port, port);
  assert_eq!(ep.instance, instance);
  assert_eq!(ep.pid, std::process::id());
  assert!(ep.updated_at_ms > 0);

  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&ep_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
  }

  // Cleanup with mismatched instance must NOT delete our active endpoint file.
  remove_endpoint_file_if_matches(&ep_path, Uuid::new_v4());
  assert!(ep_path.exists());

  // Stopping server drops Listener and removes matching endpoint file.
  server.lock().unwrap().stop();
  assert!(!ep_path.exists());

  let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn session_memory_enforces_session_and_turn_bounds_and_clears() {
  let mut mem = SessionMemory::default();
  for i in 0..10 {
    let sid = format!("s{i}");
    mem.record_turn(&sid, &format!("u{i}"), &format!("a{i}"));
  }
  assert_eq!(mem.session_count(), MAX_SESSIONS_PER_CONN);
  assert_eq!(mem.turn_count("s0"), 0);
  assert_eq!(mem.turn_count("s1"), 0);
  assert_eq!(mem.turn_count("s9"), 1);

  for t in 0..15 {
    mem.record_turn("s9", &format!("q{t}"), &format!("r{t}"));
  }
  assert_eq!(mem.turn_count("s9"), MAX_TURNS_PER_SESSION);
  let prompt = mem.format_prompt("s9", "latest");
  assert!(prompt.contains("[Conversation History (session: s9)]"));
  assert!(!prompt.contains("User: q0\n"));
  assert!(prompt.contains("User: q14\n"));
  assert!(prompt.contains("[Current Request]\nlatest"));

  mem.clear();
  assert_eq!(mem.session_count(), 0);
  assert_eq!(mem.format_prompt("s9", "fresh"), "fresh");
}

#[tokio::test]
async fn scope_gating_and_session_id_history_work_end_to_end() {
  let mut store = AccountsStoreFile::default();
  let muse_acc = account(&mut store, ProviderId::muse(), "muse-1");
  let dot_acc = account(&mut store, ProviderId::dot(), "dot-1");
  let server = Shared::default();
  let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

  start(server.clone(), None, move |call| {
    let tx = tx.clone();
    async move {
      match call {
        ToolCall::Ask { prompt, .. } => {
          let _ = tx.send(format!("ask:{prompt}"));
          Ok(format!("reply:{prompt}"))
        }
        ToolCall::QuotaSummary => {
          let _ = tx.send("quota".into());
          Ok("quota-json".into())
        }
        ToolCall::SearchNotes { query, limit } => {
          let _ = tx.send(format!("search:{query}:{limit}"));
          Ok("notes-json".into())
        }
        ToolCall::SaveNote { title, .. } => {
          let _ = tx.send(format!("save:{title}"));
          Ok("saved".into())
        }
        ToolCall::AskGroup { group_id, prompt } => {
          let _ = tx.send(format!("group:{group_id}:{prompt}"));
          Ok("group-summary".into())
        }
      }
    }
  })
  .await
  .unwrap();

  // Client 1: default grant (all scopes false).
  let (mut c1, id1) = connect(&server).await;
  server
    .lock()
    .unwrap()
    .grant(
      &id1,
      muse_acc,
      "muse · demo".into(),
      McpGrantScopes::default(),
      Some(60),
      None,
    )
    .unwrap();

  let status_clients = server.lock().unwrap().status()["clients"]
    .as_array()
    .unwrap()
    .clone();
  assert_eq!(status_clients[0]["label"], "muse · demo");
  assert_eq!(status_clients[0]["scopes"]["allowQuota"], false);

  for (name, args) in [
    ("agentme_quota_summary", json!({})),
    ("agentme_search_notes", json!({"query": "rust"})),
    (
      "agentme_save_note",
      json!({"title": "t", "content": "body"}),
    ),
    (
      "agentme_ask_group",
      json!({"prompt": "hi", "group_id": "grp-1"}),
    ),
  ] {
    let res = rpc(
      &mut c1,
      json!({"jsonrpc":"2.0","id":name,"method":"tools/call","params":{"name":name,"arguments":args}}),
    )
    .await;
    assert_eq!(
      res["result"]["isError"], true,
      "unscoped tool {name} must fail"
    );
  }
  assert!(rx.try_recv().is_err(), "denied tools must never dispatch");

  // Invalid session_id is rejected with -32602.
  let bad_sid = rpc(
    &mut c1,
    json!({"jsonrpc":"2.0","id":"bad-sid","method":"tools/call",
      "params":{"name":"agentme_ask","arguments":{"prompt":"hi","session_id":"../bad"}}}),
  )
  .await;
  assert_eq!(bad_sid["error"]["code"], -32602);

  // Valid session_id persists history across turns on the same connection.
  let t1 = rpc(
    &mut c1,
    json!({"jsonrpc":"2.0","id":"t1","method":"tools/call",
      "params":{"name":"agentme_ask","arguments":{"prompt":"first","session_id":"thread_1"}}}),
  )
  .await;
  assert_eq!(t1["result"]["isError"], false);
  assert_eq!(rx.recv().await.unwrap(), "ask:first");

  let t2 = rpc(
    &mut c1,
    json!({"jsonrpc":"2.0","id":"t2","method":"tools/call",
      "params":{"name":"agentme_ask","arguments":{"prompt":"second","session_id":"thread_1"}}}),
  )
  .await;
  assert_eq!(t2["result"]["isError"], false);
  let dispatched_t2 = rx.recv().await.unwrap();
  assert!(dispatched_t2.contains("User: first"));
  assert!(dispatched_t2.contains("Assistant: reply:first"));
  assert!(dispatched_t2.contains("[Current Request]\nsecond"));

  // Client 2: all scopes granted, pinned to grp-pinned.
  let (mut c2, id2) = connect(&server).await;
  server
    .lock()
    .unwrap()
    .grant(
      &id2,
      dot_acc,
      "dot · main".into(),
      McpGrantScopes {
        allow_quota: true,
        allow_notes_read: true,
        allow_notes_write: true,
        allow_group_ask: true,
      },
      Some(480),
      Some("grp-pinned".into()),
    )
    .unwrap();

  let q = rpc(
    &mut c2,
    json!({"jsonrpc":"2.0","id":"q","method":"tools/call","params":{"name":"agentme_quota_summary","arguments":{}}}),
  )
  .await;
  assert_eq!(q["result"]["isError"], false);
  assert_eq!(rx.recv().await.unwrap(), "quota");

  let sn = rpc(
    &mut c2,
    json!({"jsonrpc":"2.0","id":"sn","method":"tools/call","params":{"name":"agentme_search_notes","arguments":{"query":"abc","limit":5}}}),
  )
  .await;
  assert_eq!(sn["result"]["isError"], false);
  assert_eq!(rx.recv().await.unwrap(), "search:abc:5");

  let sv = rpc(
    &mut c2,
    json!({"jsonrpc":"2.0","id":"sv","method":"tools/call","params":{"name":"agentme_save_note","arguments":{"title":"Memo","content":"Details","tags":["dev"]}}}),
  )
  .await;
  assert_eq!(sv["result"]["isError"], false);
  assert_eq!(rx.recv().await.unwrap(), "save:Memo");

  // Pinned group rejects mismatched group_id without dispatching.
  let bad_grp = rpc(
    &mut c2,
    json!({"jsonrpc":"2.0","id":"bg","method":"tools/call","params":{"name":"agentme_ask_group","arguments":{"prompt":"hi","group_id":"grp-other"}}}),
  )
  .await;
  assert_eq!(bad_grp["result"]["isError"], true);
  assert!(rx.try_recv().is_err());

  // Omitting group_id uses the pinned group.
  let ok_grp = rpc(
    &mut c2,
    json!({"jsonrpc":"2.0","id":"og","method":"tools/call","params":{"name":"agentme_ask_group","arguments":{"prompt":"review"}}}),
  )
  .await;
  assert_eq!(ok_grp["result"]["isError"], false);
  assert_eq!(rx.recv().await.unwrap(), "group:grp-pinned:review");

  server.lock().unwrap().stop();
}

#[test]
fn duration_clamping_eligibility_and_external_agent_validity() {
  assert_eq!(clamp_grant_duration_mins(None), 15);
  assert_eq!(clamp_grant_duration_mins(Some(0)), 15);
  assert_eq!(clamp_grant_duration_mins(Some(15)), 15);
  assert_eq!(clamp_grant_duration_mins(Some(45)), 15);
  assert_eq!(clamp_grant_duration_mins(Some(60)), 60);
  assert_eq!(clamp_grant_duration_mins(Some(200)), 60);
  assert_eq!(clamp_grant_duration_mins(Some(480)), 480);
  assert_eq!(clamp_grant_duration_mins(Some(9999)), 480);

  for pid in [
    ProviderId::muse(),
    ProviderId::hark(),
    ProviderId::xiaodou(),
    ProviderId::dot(),
    ProviderId::cue(),
    ProviderId::api(),
    ProviderId::cli(),
  ] {
    assert!(
      eligible(&AccountKey {
        provider_id: pid.clone(),
        uuid: "id-1".into()
      }),
      "expected eligible for {}",
      pid.as_str()
    );
  }
  assert!(!eligible(&AccountKey {
    provider_id: ProviderId::parse("custom-site").unwrap(),
    uuid: "id-1".into()
  }));

  // External API and CLI agents validate via store.external_agents without cookies.
  let mut store = AccountsStoreFile::default();
  let api_ext = ExternalAgentRecord {
    id: "ext-api-1".into(),
    kind: ExternalAgentKind::OpenaiApi,
    name: "GPT-4o".into(),
    base_url: "https://api.example.com/v1".into(),
    api_key: "sk-test".into(),
    model: "gpt-4o".into(),
    command: String::new(),
    args: Vec::new(),
    workdir: None,
    created_at_ms: 42,
  };
  let cli_ext = ExternalAgentRecord {
    id: "ext-cli-1".into(),
    kind: ExternalAgentKind::LocalCli,
    name: "Codex CLI".into(),
    base_url: String::new(),
    api_key: String::new(),
    model: String::new(),
    command: "codex".into(),
    args: Vec::new(),
    workdir: None,
    created_at_ms: 43,
  };
  let api_key = api_ext.account_key();
  let cli_key = cli_ext.account_key();
  store.external_agents.push(api_ext);
  store.external_agents.push(cli_ext);

  let api_acc = Account::current(&store, &api_key).expect("api external agent should be valid");
  let cli_acc = Account::current(&store, &cli_key).expect("cli external agent should be valid");
  assert_eq!(api_acc.authenticated, 42);
  assert!(api_acc.valid(&store));
  assert!(Account {
    key: api_key.clone(),
    created: 42,
    authenticated: 0,
  }
  .valid(&store));
  assert!(cli_acc.valid(&store));

  // Clearing command invalidates CLI external agent.
  store.external_agents[1].command.clear();
  assert!(!cli_acc.valid(&store));

  // Request::Grant accepts legacy, camelCase, and snake_case optional fields, rejecting unknown fields.
  let acct_json = json!({
    "key": {"providerId": "muse", "uuid": "u-1"},
    "created": 10,
    "authenticated": 20
  });
  for valid_req in [
    json!({"kind": "grant", "id": "ABCD12345678", "account": acct_json}),
    json!({
      "kind": "grant",
      "id": "ABCD12345678",
      "account": acct_json,
      "scopes": {"allowQuota": true, "allowNotesRead": true},
      "durationMins": 60,
      "groupId": "grp-1"
    }),
    json!({
      "kind": "grant",
      "id": "ABCD12345678",
      "account": acct_json,
      "duration_mins": 480,
      "group_id": "grp-1"
    }),
  ] {
    assert!(
      serde_json::from_value::<super::super::Request>(valid_req).is_ok(),
      "expected valid Grant request"
    );
  }
  assert!(serde_json::from_value::<super::super::Request>(json!({
    "kind": "grant",
    "id": "ABCD12345678",
    "account": acct_json,
    "unknownField": true
  }))
  .is_err());
}
