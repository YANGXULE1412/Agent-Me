use diehao_sync_server::{build_router, AppState, RegisterMode, ServerConfig};
use futures_util::StreamExt;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use uuid::Uuid;

fn temp_data_dir(tag: &str) -> PathBuf {
  std::env::temp_dir().join(format!("diehao-sync-test-{tag}-{}", Uuid::new_v4().simple()))
}

async fn spawn_test_server(mode: RegisterMode, invite: Option<&str>) -> (String, PathBuf) {
  let dir = temp_data_dir("srv");
  let cfg = ServerConfig {
    data_dir: dir.clone(),
    allow_register: mode,
    invite_code: invite.map(ToString::to_string),
    max_snapshot_bytes: 2 * 1024 * 1024,
    max_blob_bytes: 2 * 1024 * 1024,
  };
  let state = AppState::new(cfg).expect("init state");
  let app = build_router(state);
  let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
  let addr = listener.local_addr().expect("addr");
  tokio::spawn(async move {
    let _ = axum::serve(listener, app).await;
  });
  (format!("http://{addr}"), dir)
}

#[tokio::test]
async fn first_only_lock_login_devices_snapshot_events_ws_and_blobs() {
  let (base, dir) = spawn_test_server(RegisterMode::FirstOnly, None).await;
  let http = reqwest::Client::new();

  let h1: Value = http
    .get(format!("{base}/health"))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(h1["ok"], json!(true));
  assert_eq!(h1["hasUsers"], json!(false));
  assert_eq!(h1["registrationOpen"], json!(true));

  let r1 = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({
      "username": "Alice",
      "password": "secret123",
      "deviceName": "MacBook",
      "platform": "macos"
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(r1.status().as_u16(), 200);
  let r1_json: Value = r1.json().await.unwrap();
  let tok1 = r1_json["accessToken"].as_str().unwrap().to_string();
  let dev1 = r1_json["deviceId"].as_str().unwrap().to_string();

  let r2 = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({
      "username": "bob",
      "password": "secret123"
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(r2.status().as_u16(), 403);

  let l2 = http
    .post(format!("{base}/v1/auth/login"))
    .json(&json!({
      "username": "alice",
      "password": "secret123",
      "deviceName": "iPhone",
      "platform": "ios"
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(l2.status().as_u16(), 200);
  let l2_json: Value = l2.json().await.unwrap();
  let tok2 = l2_json["accessToken"].as_str().unwrap().to_string();
  let dev2 = l2_json["deviceId"].as_str().unwrap().to_string();
  assert_ne!(dev1, dev2);

  let devs: Value = http
    .get(format!("{base}/v1/auth/devices"))
    .bearer_auth(&tok1)
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(devs["devices"].as_array().unwrap().len(), 2);

  let snap1 = http
    .put(format!("{base}/v1/snapshot"))
    .bearer_auth(&tok1)
    .json(&json!({ "payload": "enc-snap-1", "expectedRevision": 0 }))
    .send()
    .await
    .unwrap();
  assert_eq!(snap1.status().as_u16(), 200);
  let snap1_json: Value = snap1.json().await.unwrap();
  assert_eq!(snap1_json["revision"], json!(1));

  let snap_conflict = http
    .put(format!("{base}/v1/snapshot"))
    .bearer_auth(&tok2)
    .json(&json!({ "payload": "enc-snap-stale", "expectedRevision": 0 }))
    .send()
    .await
    .unwrap();
  assert_eq!(snap_conflict.status().as_u16(), 409);

  let snap_get: Value = http
    .get(format!("{base}/v1/snapshot"))
    .bearer_auth(&tok2)
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(snap_get["payload"], json!("enc-snap-1"));

  let ws_url = format!("{}/v1/ws", base.replacen("http://", "ws://", 1));
  let mut req = ws_url.into_client_request().unwrap();
  req.headers_mut().insert(
    "Authorization",
    HeaderValue::from_str(&format!("Bearer {tok2}")).unwrap(),
  );
  let (mut ws2, _) = tokio_tungstenite::connect_async(req).await.unwrap();
  let welcome_raw = ws2.next().await.unwrap().unwrap().into_text().unwrap();
  let welcome: Value = serde_json::from_str(&welcome_raw).unwrap();
  assert_eq!(welcome["type"], json!("welcome"));
  assert_eq!(welcome["snapshotRevision"], json!(1));

  let post_ev = http
    .post(format!("{base}/v1/events"))
    .bearer_auth(&tok1)
    .json(&json!({
      "events": [
        { "eventId": "ev-1", "kind": "group_message_upsert", "entityId": "grp-1", "ciphertext": "ct-1" },
        { "eventId": "ev-1", "kind": "group_message_upsert", "entityId": "grp-1", "ciphertext": "ct-1" }
      ]
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(post_ev.status().as_u16(), 200);
  let post_ev_json: Value = post_ev.json().await.unwrap();
  assert_eq!(post_ev_json["accepted"], json!(1));
  assert_eq!(post_ev_json["latestSeq"], json!(1));

  let ev_ws_raw = ws2.next().await.unwrap().unwrap().into_text().unwrap();
  let ev_ws: Value = serde_json::from_str(&ev_ws_raw).unwrap();
  assert_eq!(ev_ws["type"], json!("events"));
  assert_eq!(ev_ws["events"][0]["eventId"], json!("ev-1"));

  let pull_ev: Value = http
    .get(format!("{base}/v1/events?since=0&limit=50"))
    .bearer_auth(&tok2)
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(pull_ev["events"].as_array().unwrap().len(), 1);

  let blob_data = b"encrypted-image-bytes-demo".to_vec();
  let blob_hash = format!("{:x}", Sha256::digest(&blob_data));
  let put_blob = http
    .put(format!("{base}/v1/blobs/{blob_hash}"))
    .bearer_auth(&tok1)
    .body(blob_data.clone())
    .send()
    .await
    .unwrap();
  assert_eq!(put_blob.status().as_u16(), 200);
  let got_blob = http
    .get(format!("{base}/v1/blobs/{blob_hash}"))
    .bearer_auth(&tok2)
    .send()
    .await
    .unwrap()
    .bytes()
    .await
    .unwrap();
  assert_eq!(got_blob.as_ref(), blob_data.as_slice());

  let revoke = http
    .delete(format!("{base}/v1/auth/devices/{dev2}"))
    .bearer_auth(&tok1)
    .send()
    .await
    .unwrap();
  assert_eq!(revoke.status().as_u16(), 200);
  let devs_after = http
    .get(format!("{base}/v1/auth/devices"))
    .bearer_auth(&tok2)
    .send()
    .await
    .unwrap();
  assert_eq!(devs_after.status().as_u16(), 401);

  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn browser_relay_registers_pairs_serves_readonly_mcp_and_turns_fifo() {
  let (base, dir) = spawn_test_server(RegisterMode::FirstOnly, None).await;
  let http = reqwest::Client::new();

  let reg: Value = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({ "username": "browseruser", "password": "password123" }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let sync_tok = reg["accessToken"].as_str().unwrap().to_string();

  let device_key = format!("dev_{}", Uuid::new_v4().simple());
  let muse_key = format!("muse_{}", Uuid::new_v4().simple());
  let reg_browser = http
    .post(format!("{base}/v1/browser/device/register"))
    .bearer_auth(&sync_tok)
    .json(&json!({
      "deviceKey": device_key,
      "museKey": muse_key,
      "readOnly": true,
      "background": true,
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(reg_browser.status().as_u16(), 200);

  let lease = Uuid::new_v4().to_string();
  let start = http
    .post(format!("{base}/browser/device/start"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "account": Uuid::new_v4().to_string(),
      "background": true,
      "readOnly": true,
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(start.status().as_u16(), 200);

  // Wrong key is rejected with 401
  let bad_mcp = http
    .post(format!("{base}/browser/mcp"))
    .bearer_auth("invalid_muse_key_00000000000000000000000")
    .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
    .send()
    .await
    .unwrap();
  assert_eq!(bad_mcp.status().as_u16(), 401);

  // tools/list only exposes readOnlyHint=true tools and search
  let list_resp: Value = http
    .post(format!("{base}/browser/mcp"))
    .bearer_auth(&muse_key)
    .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let tools = list_resp["result"]["tools"].as_array().unwrap();
  assert!(tools.iter().all(|t| t["annotations"]["readOnlyHint"] == json!(true)));
  assert!(tools.iter().any(|t| t["name"] == json!("agentme_browser_search")));
  assert!(!tools.iter().any(|t| t["name"] == json!("agentme_browser_click")));

  // Queue two concurrent MCP calls -> delivered FIFO to device poll and resolved separately
  let http_a = http.clone();
  let http_b = http.clone();
  let url_mcp = format!("{base}/browser/mcp");
  let mk_a = muse_key.clone();
  let mk_b = muse_key.clone();
  let call_a = tokio::spawn(async move {
    http_a
      .post(&url_mcp)
      .bearer_auth(&mk_a)
      .json(&json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": { "name": "agentme_browser_search", "arguments": { "query": "hello" } }
      }))
      .send()
      .await
      .unwrap()
      .json::<Value>()
      .await
      .unwrap()
  });
  let url_mcp_b = format!("{base}/browser/mcp");
  let call_b = tokio::spawn(async move {
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    http_b
      .post(&url_mcp_b)
      .bearer_auth(&mk_b)
      .json(&json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "tools/call",
        "params": { "name": "agentme_browser_read", "arguments": {} }
      }))
      .send()
      .await
      .unwrap()
      .json::<Value>()
      .await
      .unwrap()
  });

  let poll1: Value = http
    .post(format!("{base}/browser/device/poll"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let job1 = &poll1["job"];
  assert_eq!(job1["action"], json!("search"));
  assert_eq!(job1["args"]["query"], json!("hello"));

  http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease, "id": job1["id"], "isError": false, "text": "res-search" }))
    .send()
    .await
    .unwrap();

  let poll2: Value = http
    .post(format!("{base}/browser/device/poll"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let job2 = &poll2["job"];
  assert_eq!(job2["action"], json!("read"));

  http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease, "id": job2["id"], "isError": false, "text": "res-read" }))
    .send()
    .await
    .unwrap();

  let res_a = call_a.await.unwrap();
  let res_b = call_b.await.unwrap();
  assert_eq!(res_a["result"]["content"][0]["text"], json!("res-search"));
  assert_eq!(res_b["result"]["content"][0]["text"], json!("res-read"));

  http
    .post(format!("{base}/browser/device/stop"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap();

  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn browser_relay_batches_parallel_caller_jobs_and_resolves_out_of_order() {
  let (base, dir) = spawn_test_server(RegisterMode::FirstOnly, None).await;
  let http = reqwest::Client::new();

  let reg: Value = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({ "username": "paralleluser", "password": "password123" }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let sync_tok = reg["accessToken"].as_str().unwrap().to_string();

  let device_key = format!("dev_{}", Uuid::new_v4().simple());
  let muse_key = format!("muse_{}", Uuid::new_v4().simple());
  let reg_browser = http
    .post(format!("{base}/v1/browser/device/register"))
    .bearer_auth(&sync_tok)
    .json(&json!({
      "deviceKey": device_key,
      "museKey": muse_key,
      "readOnly": true,
      "background": true,
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(reg_browser.status().as_u16(), 200);

  let lease = Uuid::new_v4().to_string();
  let start = http
    .post(format!("{base}/browser/device/start"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "account": Uuid::new_v4().to_string(),
      "background": true,
      "readOnly": true,
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(start.status().as_u16(), 200);

  let init_resp = http
    .post(format!("{base}/browser/mcp"))
    .bearer_auth(&muse_key)
    .json(&json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "initialize",
      "params": { "protocolVersion": "2025-11-25" }
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(init_resp.status().as_u16(), 200);
  let sid_hdr = init_resp
    .headers()
    .get("mcp-session-id")
    .and_then(|v| v.to_str().ok())
    .expect("initialize returns mcp-session-id")
    .to_string();
  assert!(sid_hdr.starts_with("sess_"));

  let http_a = http.clone();
  let http_b = http.clone();
  let url_a = format!("{base}/browser/mcp/muse-acc-1");
  let url_b = format!("{base}/browser/mcp/muse-acc-2");
  let mk_a = muse_key.clone();
  let mk_b = muse_key.clone();

  let call_a = tokio::spawn(async move {
    http_a
      .post(&url_a)
      .bearer_auth(&mk_a)
      .json(&json!({
        "jsonrpc": "2.0",
        "id": 21,
        "method": "tools/call",
        "params": { "name": "agentme_browser_search", "arguments": { "query": "first" } }
      }))
      .send()
      .await
      .unwrap()
      .json::<Value>()
      .await
      .unwrap()
  });

  let call_b = tokio::spawn(async move {
    http_b
      .post(&url_b)
      .bearer_auth(&mk_b)
      .json(&json!({
        "jsonrpc": "2.0",
        "id": 22,
        "method": "tools/call",
        "params": { "name": "agentme_browser_search", "arguments": { "query": "second" } }
      }))
      .send()
      .await
      .unwrap()
      .json::<Value>()
      .await
      .unwrap()
  });

  // Give both MCP requests a moment to queue before polling so a single poll receives both jobs.
  tokio::time::sleep(std::time::Duration::from_millis(60)).await;
  let poll: Value = http
    .post(format!("{base}/browser/device/poll"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let jobs = poll["jobs"].as_array().expect("jobs batch");
  assert_eq!(jobs.len(), 2);

  let job_a = jobs
    .iter()
    .find(|j| j["account"] == json!("muse-acc-1"))
    .expect("job for muse-acc-1");
  let job_b = jobs
    .iter()
    .find(|j| j["account"] == json!("muse-acc-2"))
    .expect("job for muse-acc-2");

  // Resolve B before A (out-of-order)
  let r_b = http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease, "id": job_b["id"], "isError": false, "text": "done-b" }))
    .send()
    .await
    .unwrap();
  assert_eq!(r_b.status().as_u16(), 200);

  let r_a = http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease, "id": job_a["id"], "isError": false, "text": "done-a" }))
    .send()
    .await
    .unwrap();
  assert_eq!(r_a.status().as_u16(), 200);

  let res_a = call_a.await.unwrap();
  let res_b = call_b.await.unwrap();
  assert_eq!(res_a["result"]["content"][0]["text"], json!("done-a"));
  assert_eq!(res_b["result"]["content"][0]["text"], json!("done-b"));

  let _ = http
    .post(format!("{base}/browser/device/stop"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await;
  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn default_mcp_endpoint_ignores_generated_sess_header_for_caller_identity() {
  let (base, dir) = spawn_test_server(RegisterMode::FirstOnly, None).await;
  let http = reqwest::Client::new();

  let reg: Value = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({ "username": "sessuser", "password": "password123" }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let sync_tok = reg["accessToken"].as_str().unwrap().to_string();

  let device_key = format!("dev_{}", Uuid::new_v4().simple());
  let muse_key = format!("muse_{}", Uuid::new_v4().simple());
  let reg_browser = http
    .post(format!("{base}/v1/browser/device/register"))
    .bearer_auth(&sync_tok)
    .json(&json!({
      "deviceKey": device_key,
      "museKey": muse_key,
      "readOnly": false,
      "background": true,
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(reg_browser.status().as_u16(), 200);

  let lease = Uuid::new_v4().to_string();
  http
    .post(format!("{base}/browser/device/start"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "account": "acc-host",
      "background": true,
      "readOnly": false,
    }))
    .send()
    .await
    .unwrap();

  let init_resp = http
    .post(format!("{base}/browser/mcp"))
    .bearer_auth(&muse_key)
    .json(&json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "initialize",
      "params": { "protocolVersion": "2025-11-25" }
    }))
    .send()
    .await
    .unwrap();
  let sid_hdr = init_resp
    .headers()
    .get("mcp-session-id")
    .and_then(|v| v.to_str().ok())
    .unwrap()
    .to_string();
  assert!(sid_hdr.starts_with("sess_"));

  let call_url = format!("{base}/browser/mcp");
  let call = tokio::spawn({
    let http = http.clone();
    let muse_key = muse_key.clone();
    let sid_hdr = sid_hdr.clone();
    async move {
      http
        .post(&call_url)
        .bearer_auth(&muse_key)
        .header("mcp-session-id", &sid_hdr)
        .json(&json!({
          "jsonrpc": "2.0",
          "id": 2,
          "method": "tools/call",
          "params": { "name": "agentme_browser_read", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()
    }
  });

  let poll: Value = http
    .post(format!("{base}/browser/device/poll"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(poll["job"]["account"], json!("acc-host"));

  http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease, "id": poll["job"]["id"], "isError": false, "text": "ok" }))
    .send()
    .await
    .unwrap();
  let res = call.await.unwrap();
  assert_eq!(res["result"]["content"][0]["text"], json!("ok"));
  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn pairing_member_identity_and_late_dispatched_result() {
  let dir = temp_data_dir("relay-members");
  let cfg = ServerConfig {
    data_dir: dir.clone(),
    allow_register: RegisterMode::FirstOnly,
    invite_code: None,
    max_snapshot_bytes: 2 * 1024 * 1024,
    max_blob_bytes: 2 * 1024 * 1024,
  };
  let state = AppState::new(cfg).expect("init state");
  state.set_browser_call_timeout_ms_for_test(90);
  let app = build_router(state);
  let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
  let addr = listener.local_addr().expect("addr");
  tokio::spawn(async move {
    let _ = axum::serve(listener, app).await;
  });
  let base = format!("http://{addr}");
  let http = reqwest::Client::new();

  let reg: Value = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({ "username": "memberuser", "password": "password123" }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let sync_tok = reg["accessToken"].as_str().unwrap().to_string();

  let device_key = format!("dev_{}", Uuid::new_v4().simple());
  let muse_key_primary = format!("muse_{}", Uuid::new_v4().simple());
  let muse_key_a = format!("muse_a_{}", Uuid::new_v4().simple());
  let muse_key_b = format!("muse_b_{}", Uuid::new_v4().simple());

  let reg_browser = http
    .post(format!("{base}/v1/browser/device/register"))
    .bearer_auth(&sync_tok)
    .json(&json!({
      "deviceKey": device_key,
      "museKey": muse_key_primary,
      "readOnly": true,
      "background": true,
      "members": [
        { "account": "acc_alpha", "museKey": muse_key_a },
        { "account": "acc_beta", "museKey": muse_key_b }
      ]
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(reg_browser.status().as_u16(), 200);

  let lease = Uuid::new_v4().to_string();
  let start_res: Value = http
    .post(format!("{base}/browser/device/start"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "account": "acc_alpha",
      "background": true,
      "readOnly": true,
    }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(start_res["members"], json!(["acc_alpha", "acc_beta"]));

  // Initialize A and B; swap Mcp-Session-Id headers and verify caller stays bound to key.
  let init_a = http
    .post(format!("{base}/mcp"))
    .bearer_auth(&muse_key_a)
    .json(&json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "initialize",
      "params": { "protocolVersion": "2025-11-25" }
    }))
    .send()
    .await
    .unwrap();
  let sid_a = init_a
    .headers()
    .get("mcp-session-id")
    .and_then(|v| v.to_str().ok())
    .unwrap()
    .to_string();

  // Mismatched explicit path caller must be rejected.
  let mismatch = http
    .post(format!("{base}/mcp/acc_beta"))
    .bearer_auth(&muse_key_a)
    .json(&json!({
      "jsonrpc": "2.0",
      "id": 2,
      "method": "tools/call",
      "params": { "name": "agentme_browser_read", "arguments": {} }
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(mismatch.status().as_u16(), 403);

  // Use muse_key_b while passing sid_a header — must execute as acc_beta, not acc_alpha.
  let call_b = tokio::spawn({
    let http = http.clone();
    let base = base.clone();
    let muse_key_b = muse_key_b.clone();
    let sid_a = sid_a.clone();
    async move {
      http
        .post(format!("{base}/mcp"))
        .bearer_auth(&muse_key_b)
        .header("mcp-session-id", &sid_a)
        .json(&json!({
          "jsonrpc": "2.0",
          "id": 3,
          "method": "tools/call",
          "params": { "name": "agentme_browser_read", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()
    }
  });

  // Poll immediately to move the job into in_flight, then wait longer than 90ms so MCP call times out.
  let poll1: Value = http
    .post(format!("{base}/browser/device/poll"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(poll1["job"]["account"], json!("acc_beta"));
  let timed_out_job_id = poll1["job"]["id"].as_str().unwrap().to_string();

  let timeout_resp = call_b.await.unwrap();
  assert_eq!(timeout_resp["result"]["isError"], json!(true));

  // Late result arrives after timeout: must return 200 { ok: true, late: true } and NOT 409!
  let late_res = http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "id": timed_out_job_id,
      "isError": false,
      "text": "late-output"
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(late_res.status().as_u16(), 200);
  let late_json: Value = late_res.json().await.unwrap();
  assert_eq!(late_json, json!({ "ok": true, "late": true }));

  // Subsequent tool call for acc_alpha on the same lease must still succeed normally.
  let call_a = tokio::spawn({
    let http = http.clone();
    let base = base.clone();
    let muse_key_a = muse_key_a.clone();
    async move {
      http
        .post(format!("{base}/mcp"))
        .bearer_auth(&muse_key_a)
        .json(&json!({
          "jsonrpc": "2.0",
          "id": 4,
          "method": "tools/call",
          "params": { "name": "agentme_browser_read", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap()
    }
  });
  let poll2: Value = http
    .post(format!("{base}/browser/device/poll"))
    .bearer_auth(&device_key)
    .json(&json!({ "lease": lease }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(poll2["job"]["account"], json!("acc_alpha"));
  let r2 = http
    .post(format!("{base}/browser/device/result"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "id": poll2["job"]["id"],
      "isError": false,
      "text": "fresh-alpha"
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(r2.status().as_u16(), 200);
  let res_a = call_a.await.unwrap();
  assert_eq!(res_a["result"]["content"][0]["text"], json!("fresh-alpha"));

  let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn browser_pairing_rejects_policy_escalation_and_keeps_primary_member() {
  let (base, dir) = spawn_test_server(RegisterMode::FirstOnly, None).await;
  let http = reqwest::Client::new();

  let reg: Value = http
    .post(format!("{base}/v1/auth/register"))
    .json(&json!({ "username": "pair-policy", "password": "password123" }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  let sync_token = reg["accessToken"].as_str().unwrap().to_string();
  let device_key = format!("dev_{}", Uuid::new_v4().simple());
  let primary_key = format!("muse_{}", Uuid::new_v4().simple());
  let member_key = format!("muse_{}", Uuid::new_v4().simple());
  let primary_account = Uuid::new_v4().to_string();
  let member_account = Uuid::new_v4().to_string();

  let duplicate = http
    .post(format!("{base}/v1/browser/device/register"))
    .bearer_auth(&sync_token)
    .json(&json!({
      "deviceKey": device_key,
      "museKey": primary_key,
      "readOnly": true,
      "background": false,
      "members": [{ "account": member_account, "museKey": primary_key }]
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(duplicate.status().as_u16(), 400);

  let registered = http
    .post(format!("{base}/v1/browser/device/register"))
    .bearer_auth(&sync_token)
    .json(&json!({
      "deviceKey": device_key,
      "museKey": primary_key,
      "readOnly": true,
      "background": false,
      "members": [{ "account": member_account, "museKey": member_key }]
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(registered.status().as_u16(), 200);

  let lease = Uuid::new_v4().to_string();
  let escalated = http
    .post(format!("{base}/browser/device/start"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "account": primary_account,
      "background": true,
      "readOnly": false
    }))
    .send()
    .await
    .unwrap();
  assert_eq!(escalated.status().as_u16(), 403);

  let start: Value = http
    .post(format!("{base}/browser/device/start"))
    .bearer_auth(&device_key)
    .json(&json!({
      "lease": lease,
      "account": primary_account,
      "background": false,
      "readOnly": true
    }))
    .send()
    .await
    .unwrap()
    .json()
    .await
    .unwrap();
  assert_eq!(start["members"], json!([primary_account, member_account]));

  let _ = std::fs::remove_dir_all(&dir);
}
