//! Stage Mihomo and any required XHTTP routes together before publishing ports.
use super::desktop_runtime::{allocate_free_ports, XrayBatch};
use super::mihomo_config::{convert, only};
use super::mihomo_delay::{self, Batch};
use super::{build_manual_proxy_outbound, ChainedAccountSpec, PoolLocalNode, RelayOutboundSpec};
use super::{SubscriptionNode, Url, Value};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;

type Item<'a> = (String, &'a SubscriptionNode, bool);

#[derive(Clone, Default)]
pub(super) struct Routes {
  pub nodes: HashMap<(String, String), PoolLocalNode>,
  pub relay: Option<Url>,
  pub chains: HashMap<String, Url>,
}

struct Running {
  hash: [u8; 32],
  routes: Routes,
  cores: Vec<Batch>,
  xray: Option<XrayBatch>,
}

static LIVE: Mutex<Option<Running>> = Mutex::new(None);

#[derive(Default)]
pub(super) struct Plan {
  pub routes: Routes,
  next: Option<Running>,
  reuse: bool,
}

pub(super) fn shutdown() {
  if let Ok(mut live) = LIVE.lock() {
    *live = None;
  }
}

pub(super) fn proxy(outbound: &Value, name: &str, iface: Option<&str>) -> Option<Value> {
  let mut value = convert(outbound, name)?;
  if let Some(iface) = iface {
    value["interface-name"] = json!(iface);
  }
  Some(value)
}

pub(super) const UNSUPPORTED: &str = "Mihomo 和 Xray 暂不支持此节点的协议或参数";

pub(super) enum Outbound {
  Mihomo(Value),
  Xray,
}

// Selection depends on the configuration, never on a timeout or a failed request.
pub(super) fn select(raw: &Value, name: &str, iface: Option<&str>) -> Option<Outbound> {
  if let Some(out) = proxy(raw, name, iface) {
    return Some(Outbound::Mihomo(out));
  }
  if !super::has_xhttp_transport(raw) {
    return None;
  }
  check_xray_options(raw)?;
  super::build_xray_outbound(raw, name, iface).ok()?;
  Some(Outbound::Xray)
}

// Legacy JSON can contain settings the Xray builder doesn't copy. In particular,
// don't drop a required detour, interface binding or TLS policy when switching cores.
fn check_xray_options(raw: &Value) -> Option<()> {
  let fields: &[&str] = match raw["type"].as_str()? {
    "vless" => &["uuid", "flow", "encryption"],
    "vmess" if raw.get("alter_id").is_none_or(|v| v.as_u64() == Some(0)) => &["uuid", "security", "alter_id"],
    "trojan" => &["password"],
    _ => return None,
  };
  for key in raw.as_object()?.keys() {
    if !matches!(
      key.as_str(),
      "type" | "tag" | "server" | "server_port" | "tls" | "transport"
    ) && !fields.contains(&key.as_str())
    {
      return None;
    }
  }
  let tr = &raw["transport"];
  only(tr, &["type", "path", "host", "mode", "extra"])?;
  if tr.get("extra").is_some_and(|v| !v.is_object())
    || tr.get("mode").is_some_and(|v| {
      !matches!(
        v.as_str(),
        Some("auto" | "packet-up" | "stream-up" | "stream-one")
      )
    })
    || ["path", "host"]
      .iter()
      .any(|key| tr.get(*key).is_some_and(|v| !v.is_string()))
  {
    return None;
  }
  if let Some(tls) = raw.get("tls") {
    if !tls["enabled"].as_bool()? {
      return only(tls, &["enabled"]);
    }
    only(
      tls,
      &["enabled", "server_name", "insecure", "alpn", "utls", "reality"],
    )?;
    if let Some(utls) = tls.get("utls") {
      only(utls, &["enabled", "fingerprint"])?;
    }
    if let Some(reality) = tls.get("reality") {
      // Xray handles its own handshake. A Mihomo client option must not block XHTTP.
      only(reality, &["enabled", "public_key", "short_id", "spider_x", "support_x25519mlkem768"])?;
      if let Some(flag) = reality.get("support_x25519mlkem768") {
        flag.as_bool()?;
      }
      if !reality["enabled"].as_bool()? || reality["public_key"].as_str()?.is_empty() {
        return None;
      }
    }
  }
  Some(())
}

fn local_url(port: u16) -> Result<Url, String> {
  Url::parse(&format!("http://127.0.0.1:{port}")).map_err(|_| "生成本地代理入口失败".into())
}

pub(super) fn landing_proxy(url: &str, name: &str) -> Result<Value, String> {
  let out = build_manual_proxy_outbound(url, "landing")?;
  convert(&out, name).ok_or_else(|| "不支持该链式代理的落地参数".to_string())
}

pub(super) fn relay_group(relay: Value, chains: &[ChainedAccountSpec]) -> Option<Vec<Value>> {
  let mut proxies = vec![relay];
  for (idx, spec) in chains.iter().enumerate() {
    let mut landing = landing_proxy(&spec.landing_url, &format!("chain{idx}")).ok()?;
    landing["dialer-proxy"] = json!("relay");
    proxies.push(landing);
  }
  Some(proxies)
}

// Route credentials are passed to local clients in memory and to Mihomo
// on stdin. A replacement core always receives a new set.
#[derive(Default)]
struct Staged {
  urls: HashMap<String, Url>,
  cores: Vec<(Value, Vec<u16>)>,
}

// Preserve DNS isolation. A physically bound relay and its landing routes
// must share a core. Unbound routes must never inherit that DNS policy.
fn runtime_groups(proxies: Vec<Value>) -> Result<Staged, String> {
  let relay_bound = proxies
    .iter()
    .any(|p| p["name"] == "relay" && p.get("interface-name").is_some());
  let mut groups = [Vec::new(), Vec::new()];
  for proxy in proxies {
    let bound = proxy.get("interface-name").is_some() || (relay_bound && proxy["dialer-proxy"] == "relay");
    groups[usize::from(bound)].push(proxy);
  }
  let mut staged = Staged::default();
  let ports = allocate_free_ports(groups.iter().filter(|nodes| !nodes.is_empty()).count())?;
  for (nodes, port) in groups.into_iter().filter(|nodes| !nodes.is_empty()).zip(ports) {
    let mut users = Vec::with_capacity(nodes.len());
    let mut rules = Vec::with_capacity(nodes.len() + 1);
    for node in &nodes {
      let name = node["name"].as_str().ok_or("缺少内部节点标识")?;
      // Names are internal ("node0", "relay", "chain0"), not subscription labels.
      if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) || staged.urls.contains_key(name) {
        return Err("无效或重复的内部节点标识".into());
      }
      let url = crate::proxy_bridge::local_pool_url(port)?;
      users.push(json!({"username":url.username(), "password":url.password().ok_or("未生成本机代理凭据")?}));
      rules.push(format!("IN-USER,{},{name}", url.username()));
      staged.urls.insert(name.to_owned(), url);
    }
    rules.push("MATCH,REJECT".to_owned());
    let mut config = mihomo_delay::config_for(nodes);
    config["rules"] = json!(rules);
    config["listeners"] = json!([{
      "name":"pool", "type":"http", "listen":"127.0.0.1", "port":port, "users":users,
    }]);
    staged.cores.push((config, vec![port]));
  }
  Ok(staged)
}

impl Plan {
  pub(super) async fn prepare(
    items: &[Item<'_>],
    relay: Option<&RelayOutboundSpec>,
    chains: &[ChainedAccountSpec],
    iface: Option<&str>,
    reuse: bool,
  ) -> Result<Self, String> {
    if items.is_empty() && relay.is_none() && chains.is_empty() {
      return Ok(Self::default());
    }
    if !chains.is_empty() && relay.is_none() {
      return Err("缺少前置中转，无法建立链式代理".into());
    }
    // Hash the requested routes before allocating any ephemeral Xray ports.
    let mut hash = Sha256::new();
    hash.update(json!([iface]).to_string());
    for (pool, node, bypass) in items {
      hash.update(json!([pool, node.id, node.name, bypass, node.outbound]).to_string());
    }
    if let Some(r) = relay {
      hash.update(json!(["relay", r.outbound, r.bypass_tun]).to_string());
      for c in chains {
        hash.update(json!([c.account_uuid, c.landing_url]).to_string());
      }
    }
    let hash: [u8; 32] = hash.finalize().into();
    if reuse {
      let mut slot = LIVE.lock().map_err(|_| "读取代理运行状态失败")?;
      if let Some(live) = slot.as_mut() {
        if live.hash == hash
          && live.cores.iter_mut().all(Batch::running)
          && live.xray.as_mut().is_none_or(XrayBatch::running)
        {
          return Ok(Self {
            routes: live.routes.clone(),
            next: None,
            reuse: true,
          });
        }
      }
    }

    let mut proxies = Vec::new();
    let mut selected = Vec::new();
    let mut xray_items = Vec::new();
    for (pool, node, bypass) in items {
      let name = format!("node{}", selected.len());
      match select(&node.outbound, &name, iface.filter(|_| *bypass)) {
        Some(Outbound::Mihomo(out)) => {
          proxies.push(out);
          selected.push((pool, node));
        }
        Some(Outbound::Xray) => xray_items.push((pool, *node, *bypass)),
        None => continue,
      }
    }
    let mut native_relay = None;
    let mut xray_relay = None;
    if let Some(r) = relay {
      match select(&r.outbound, "relay", iface.filter(|_| r.bypass_tun)) {
        Some(Outbound::Mihomo(out)) => native_relay = Some(out),
        Some(Outbound::Xray) => xray_relay = Some(r),
        None => return Err(format!("前置中转不可用，{UNSUPPORTED}")),
      }
    }
    let mut routes = Routes::default();
    let xray = if !xray_items.is_empty() || xray_relay.is_some() {
      let entries: Vec<_> = xray_items
        .iter()
        .map(|(_, node, bypass)| (*node, *bypass))
        .collect();
      let batch = XrayBatch::start(&entries, xray_relay, iface).await?;
      for ((pool, node, _), port) in xray_items.into_iter().zip(&batch.ports) {
        routes.nodes.insert(
          (pool.clone(), node.id.clone()),
          PoolLocalNode {
            node_id: node.id.clone(),
            name: node.name.clone(),
            url: local_url(*port)?,
          },
        );
      }
      if let Some(port) = batch.relay_port {
        routes.relay = Some(local_url(port)?);
        if !chains.is_empty() {
          // Xray owns the physical interface. Mihomo must reach it only on loopback.
          native_relay = Some(json!({"name":"relay", "type":"http", "server":"127.0.0.1", "port":port}));
        }
      }
      Some(batch)
    } else {
      None
    };
    let has_relay = native_relay.is_some();
    if let Some(out) = native_relay {
      proxies.extend(relay_group(out, chains).ok_or("不支持该链式代理的落地参数")?);
    }
    let Staged { mut urls, cores: batches } = runtime_groups(proxies)?;
    let mut bind = |name: &str| -> Result<Url, String> {
      urls.remove(name).ok_or_else(|| "本机代理未生成指定线路".to_string())
    };
    for (idx, (pool, node)) in selected.into_iter().enumerate() {
      let local = PoolLocalNode {
        node_id: node.id.clone(),
        name: node.name.clone(),
        url: bind(&format!("node{idx}"))?,
      };
      routes.nodes.insert((pool.clone(), node.id.clone()), local);
    }
    if has_relay {
      let local_relay = bind("relay")?;
      routes.relay.get_or_insert(local_relay);
      for (idx, chain) in chains.iter().enumerate() {
        routes
          .chains
          .insert(chain.account_uuid.clone(), bind(&format!("chain{idx}"))?);
      }
    }
    let mut cores = Vec::new();
    if !urls.is_empty() {
      return Err("本机代理存在未分配的线路".into());
    }
    for (config, group_ports) in batches {
      cores.push(Batch::launch(config, &group_ports).await?);
    }
    let next = Some(Running {
      hash,
      cores,
      routes: routes.clone(),
      xray,
    });
    Ok(Self {
      routes,
      next,
      reuse: false,
    })
  }

  // If another transport failed while staging, dropping this plan leaves the
  // previous live process intact. Commit only after all bridges have switched.
  pub(super) fn commit(self) {
    if !self.reuse {
      if let Ok(mut slot) = LIVE.lock() {
        *slot = self.next;
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::super::make_node;
  use super::*;
  use crate::proxy_bridge as bridge;
  use base64::Engine as _;
  use std::sync::atomic::{AtomicUsize, Ordering};
  use std::sync::Arc;
  use std::time::Duration;
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  use tokio::net::{TcpListener, TcpStream};

  async fn mock_proxy(
    expected: Vec<&'static str>,
    reply: &'static str,
  ) -> (Value, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
      let (mut socket, _) = listener.accept().await.unwrap();
      for line in expected {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
          head.push(socket.read_u8().await.unwrap());
        }
        let req = std::str::from_utf8(&head).unwrap().lines().next().unwrap();
        assert!(req.starts_with(line), "wrong proxy route: {req}");
        if line.starts_with("CONNECT") {
          socket
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .unwrap();
        } else {
          socket
            .write_all(
              format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
              )
              .as_bytes(),
            )
            .await
            .unwrap();
        }
      }
    });
    (
      json!({"type":"http","server":"127.0.0.1","server_port":port}),
      task,
    )
  }

  async fn check(url: &Url, expected: &str) {
    let client = reqwest::Client::builder()
      .no_proxy()
      .proxy(reqwest::Proxy::all(url.as_str()).unwrap())
      .timeout(Duration::from_secs(4))
      .build()
      .unwrap();
    let response = client.get("http://fixture.invalid/test").send().await.unwrap();
    assert_eq!(response.text().await.unwrap(), expected);
  }

  #[tokio::test]
  #[ignore = "requires packaged Mihomo; uses only loopback sockets"]
  async fn packaged_core_preserves_per_node_and_chained_routes() {
    let direct = vec!["CONNECT fixture.invalid:80 ", "GET /test "];
    let (alpha, a) = mock_proxy(direct.clone(), "one").await;
    let (beta, b) = mock_proxy(direct.clone(), "two").await;
    let (relay, r) = mock_proxy(
      vec![
        "CONNECT 127.0.0.1:19001 ",
        "CONNECT fixture.invalid:80 ",
        "GET /test ",
      ],
      "two-hop",
    )
    .await;
    let n1 = make_node("http", "one".into(), "127.0.0.1".into(), 1, alpha);
    let n2 = make_node("http", "two".into(), "127.0.0.1".into(), 2, beta);
    let incompatible = make_node(
      "socks",
      "legacy".into(),
      "127.0.0.1".into(),
      3,
      json!({"type":"socks","server":"127.0.0.1","server_port":3,"version":"4a"}),
    );
    let relay = RelayOutboundSpec {
      outbound: relay,
      bypass_tun: false,
      label: "local".into(),
    };
    let chain = ChainedAccountSpec {
      account_uuid: "test".into(),
      landing_url: "http://127.0.0.1:19001".into(),
    };
    let entries = [
      ("demo".into(), &n1, false),
      ("demo".into(), &n2, false),
      ("demo".into(), &incompatible, false),
    ];
    let chains = [chain];
    let plan = Plan::prepare(&entries, Some(&relay), &chains, None, false)
      .await
      .unwrap();
    assert_eq!(plan.routes.nodes.len(), 2);
    assert!(plan.next.as_ref().unwrap().xray.is_none());
    let first = plan.routes.nodes[&("demo".into(), n1.id.clone())].url.clone();
    let second = plan.routes.nodes[&("demo".into(), n2.id.clone())].url.clone();
    assert!(first != second);
    assert_eq!(first.port(), second.port());
    assert_eq!(first.port(), plan.routes.chains["test"].port());
    assert!(first.username() != second.username());
    assert!(plan.routes.relay.is_some());
    plan.commit();
    let plan = Plan::prepare(&entries, Some(&relay), &chains, None, true)
      .await
      .unwrap();
    assert!(plan.reuse);
    assert!(plan.routes.nodes[&("demo".into(), n1.id.clone())].url == first);
    // Dropping an uncommitted reconfiguration must leave the original ports up.
    let replacement = Plan::prepare(&entries[..1], None, &[], None, true).await.unwrap();
    assert!(!replacement.reuse);
    drop(replacement);
    // Even a core that exits while parsing a replacement must not take
    // the previously committed routes down.
    let mut invalid = mihomo_delay::config_for(Vec::new());
    invalid["rules"] = json!(["MATCH,missing-upstream"]);
    let unused = allocate_free_ports(1).unwrap();
    assert!(Batch::launch(invalid, &unused).await.is_err());
    check(&first, "one").await;
    check(&second, "two").await;
    check(&plan.routes.chains["test"], "two-hop").await;
    a.await.unwrap();
    b.await.unwrap();
    r.await.unwrap();
    plan.commit();
    let mut pending = Batch::start(&[first.port().unwrap()]).await.unwrap();
    super::super::desktop_runtime::stop_runtime();
    assert!(pending.running());
    assert!(
      tokio::net::TcpStream::connect(("127.0.0.1", first.port().unwrap()))
        .await
        .is_err()
    );
  }

  #[tokio::test]
  #[ignore = "requires packaged Xray and Mihomo; uses only loopback sockets"]
  async fn packaged_core_mihomo_chains_through_xray_without_direct_fallback() {
    let (landing, received) = mock_proxy(
      vec![
        "CONNECT 127.0.0.1:1 ",
        "CONNECT fixture.invalid:80 ",
        "GET /test ",
      ],
      "through-xray",
    )
    .await;
    let port = allocate_free_ports(1).unwrap()[0];
    let id = "11111111-2222-3333-4444-555555555555";
    // Only the loopback XHTTP fixture can reach the mock landing proxy.
    let server = json!({
      "log":{"loglevel":"error"},
      "inbounds":[{"listen":"127.0.0.1", "port":port, "protocol":"vless",
        "settings":{"clients":[{"id":id}], "decryption":"none"},
        "streamSettings":{"network":"xhttp", "xhttpSettings":{"path":"/test"}}}],
      "outbounds":[{"protocol":"http","settings":{
        "servers":[{"address":"127.0.0.1","port":landing["server_port"]}]
      }}]
    });
    let _server = XrayBatch::launch(server, &[port]).await.unwrap();
    let relay = RelayOutboundSpec {
      outbound: json!({"type":"vless", "server":"127.0.0.1", "server_port":port, "uuid":id,
        "transport":{"type":"xhttp", "path":"/test", "mode":"packet-up"}}),
      bypass_tun: false,
      label: "local".into(),
    };
    let chain = ChainedAccountSpec {
      account_uuid: "test".into(),
      landing_url: "http://127.0.0.1:1".into(),
    };
    let node = make_node(
      "vless",
      "test".into(),
      "127.0.0.1".into(),
      port,
      relay.outbound.clone(),
    );
    let plan = Plan::prepare(
      &[("demo".into(), &node, false)],
      Some(&relay),
      &[chain],
      None,
      false,
    )
    .await
    .unwrap();
    let running = plan.next.as_ref().unwrap();
    assert_eq!(running.cores.len(), 1);
    let xray = running.xray.as_ref().unwrap();
    assert_eq!(plan.routes.relay.as_ref().unwrap().port(), xray.relay_port);
    assert_eq!(
      plan.routes.nodes[&("demo".into(), node.id)].url.port(),
      Some(xray.ports[0])
    );
    check(&plan.routes.chains["test"], "through-xray").await;
    received.await.unwrap();
    let relay_port = xray.relay_port.unwrap();
    drop(plan);
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", relay_port))
      .await
      .is_err());
  }

  #[tokio::test]
  #[ignore = "requires packaged Xray and Mihomo; validates synthetic configs without connecting"]
  async fn packaged_core_checks_compatibility_configs() {
    use super::super::desktop_runtime::resolve_xray_binary;
    use super::super::{build_xray_config_full, convert_clash_proxy_to_node};
    use std::io::Write;
    use std::process::{Command, Stdio};

    fn validate(binary: std::path::PathBuf, args: &[&str], cfg: Value) {
      let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
      child
        .stdin
        .take()
        .unwrap()
        .write_all(cfg.to_string().as_bytes())
        .unwrap();
      assert!(child.wait().unwrap().success());
    }

    let nodes = ["vmess", "trojan"].map(|kind| {
      let node = convert_clash_proxy_to_node(&json!({
        "type":kind, "server":"127.0.0.1", "port":19050, "tls":true,
        "uuid":"11111111-2222-3333-4444-555555555555", "password":"test-only",
        "network":"xhttp", "xhttp-opts":{"path":"/test"}
      }))
      .unwrap();
      assert!(matches!(select(&node.outbound, kind, None), Some(Outbound::Xray)));
      node
    });
    let xr = build_xray_config_full(
      &[(19051, &nodes[0], false), (19052, &nodes[1], false)],
      None,
      None,
    )
    .unwrap();
    validate(
      resolve_xray_binary().unwrap(),
      &["run", "-test", "-format", "json", "-c", "stdin:"],
      xr,
    );
    let http = build_manual_proxy_outbound("http://demo@127.0.0.1:19053", "test").unwrap();
    let node = make_node("http", "test".into(), "127.0.0.1".into(), 19053, http);
    assert!(select(&node.outbound, "test", None).is_none());
    let supported = build_manual_proxy_outbound("http://127.0.0.1:19053", "test").unwrap();
    let proxy = convert(&supported, "test").unwrap();
    let mut batch = Batch::launch(mihomo_delay::config_for(vec![proxy]), &[])
      .await
      .unwrap();
    assert!(batch.running());
  }

  #[test]
  fn xhttp_fallback_requires_representable_options() {
    let raw = json!({
      "type":"vless", "uuid":"11111111-2222-3333-4444-555555555555",
      "server":"localhost", "server_port":1234, "tls":{"enabled":true},
      "transport":{"type":"xhttp", "extra":{"noSSEHeader":true}}
    });
    assert!(matches!(select(&raw, "n1", None), Some(Outbound::Xray)));
    for (key, value) in [
      ("detour", json!("other")),
      ("bind_interface", json!("test")),
      ("tls", json!(true)),
      ("tls", json!({"enabled":true, "unsupported_option":true})),
      ("transport", json!({"type":"xhttp", "mode":"invalid"})),
      ("transport", json!({"type":"xhttp", "extra":"invalid"})),
    ] {
      let mut bad = raw.clone();
      bad[key] = value;
      assert!(select(&bad, "n1", None).is_none(), "unexpected mapping of {key}");
    }
  }

  #[test]
  fn mixed_pools_isolate_dns_and_keep_chain_together() {
    let host = "fixture.invalid";
    let nodes = vec![
      json!({"name":"normal", "server":host}),
      json!({"name":"relay", "server":host, "interface-name":"en0"}),
      json!({"name":"chain0", "server":"landing.invalid", "dialer-proxy":"relay"}),
    ];
    let staged = runtime_groups(nodes).unwrap();
    let groups = &staged.cores;
    assert_eq!(groups.len(), 2);
    assert!(groups[0].0.get("dns").is_none());
    assert_eq!(groups[0].1.len(), 1);
    assert_eq!(groups[1].1.len(), 1);
    assert_ne!(groups[0].1, groups[1].1);
    assert_ne!(staged.urls["normal"].port(), staged.urls["relay"].port());
    assert_eq!(staged.urls["relay"].port(), staged.urls["chain0"].port());
    assert!(staged.urls["relay"] != staged.urls["chain0"]);
    let dns = &groups[1].0["dns"]["proxy-server-nameserver-policy"];
    assert!(dns.get(host).is_some());
    assert!(dns.get("landing.invalid").is_none());
  }

  #[test]
  fn shared_loopback_keeps_44_distinct_routes_and_rejects_unknown_users() {
    let nodes: Vec<_> = (0..44).map(|i| json!({"name":format!("node{i}"), "server":"127.0.0.1"})).collect();
    let staged = runtime_groups(nodes.clone()).unwrap();
    let fresh = runtime_groups(nodes).unwrap();
    assert_eq!(staged.cores.len(), 1);
    assert_eq!(staged.urls.len(), 44);
    let (config, ports) = &staged.cores[0];
    assert_eq!(config["allow-lan"], false);
    assert_eq!(config["mode"], "rule");
    assert_eq!(ports.len(), 1);
    assert_eq!(config["listeners"].as_array().unwrap().len(), 1);
    let endpoint = &config["listeners"][0];
    assert_eq!(endpoint["listen"], "127.0.0.1");
    assert_eq!(endpoint["type"], "http");
    assert_eq!(endpoint["port"], ports[0]);
    assert_eq!(endpoint["users"].as_array().unwrap().len(), 44);
    let rules = config["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 45);
    assert_eq!(rules.last().unwrap(), "MATCH,REJECT");
    let mut unique = std::collections::HashSet::new();
    for i in 0..44 {
      let name = format!("node{i}");
      let route = &staged.urls[&name];
      assert_eq!(route.host_str(), Some("127.0.0.1"));
      assert_eq!(route.port(), Some(ports[0]));
      assert!(crate::proxy_bridge::is_pool_endpoint(route));
      assert!(unique.insert(route.username()));
      assert!(route.password() != fresh.urls[&name].password());
      assert!(endpoint["users"][i]["username"].as_str() == Some(route.username()));
      assert!(endpoint["users"][i]["password"].as_str() == route.password());
      assert!(rules[i].as_str() == Some(format!("IN-USER,{},{name}", route.username()).as_str()));
    }
  }

  #[test]
  fn no_extra_listener_without_mihomo_and_reject_ambiguous_targets() {
    assert!(runtime_groups(vec![]).unwrap().cores.is_empty());
    for name in ["", "bad,destination", "unsafe\nname"] {
      assert!(runtime_groups(vec![json!({"name":name})]).is_err());
    }
    assert!(runtime_groups(vec![json!({"name":"same"}), json!({"name":"same"})]).is_err());
  }

  #[test]
  fn a_chain_must_never_fall_back_to_direct() {
    let relay = RelayOutboundSpec {
      outbound: json!({"type":"http","server":"127.0.0.1","server_port":19000}),
      bypass_tun: false,
      label: "local".into(),
    };
    let bad = ChainedAccountSpec {
      account_uuid: "test".into(),
      landing_url: "unknown://127.0.0.1:1".into(),
    };
    assert!(relay_group(proxy(&relay.outbound, "relay", None).unwrap(), &[bad]).is_none());
    let p = proxy(&relay.outbound, "test", Some("en0")).unwrap();
    assert_eq!(p["interface-name"], "en0");
  }

  // Local-only HTTP proxy and origin. Each route must arrive with its own
  // upstream credentials, never the loopback or WebView credentials.
  async fn read_request_head(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") && bytes.len() < 16_384 {
      bytes.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(bytes).unwrap()
  }

  async fn serve_test_route(mut socket: TcpStream, heads: Arc<AtomicUsize>) {
    let incoming = read_request_head(&mut socket).await;
    assert!(incoming.starts_with("CONNECT fixture.invalid:"));
    let headers: Vec<_> = incoming.lines().filter_map(|l| l.split_once(':'))
      .filter(|(k, _)| k.eq_ignore_ascii_case("proxy-authorization")).collect();
    assert_eq!(headers.len(), 1);
    let token = headers[0].1.split_whitespace().last().unwrap();
    let decoded = base64::engine::general_purpose::STANDARD.decode(token).unwrap();
    let auth = std::str::from_utf8(&decoded).unwrap();
    let name = auth.strip_suffix(":example-only").expect("only the fixture's own auth may leave the core");
    assert!(name.starts_with("route"));
    socket.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.unwrap();
    if incoming.starts_with("CONNECT fixture.invalid:443 ") {
      let mut ping = [0; 4];
      socket.read_exact(&mut ping).await.unwrap();
      assert_eq!(ping, *b"ping");
      socket.write_all(name.as_bytes()).await.unwrap();
      return;
    }
    let request = read_request_head(&mut socket).await;
    let lower = request.to_ascii_lowercase();
    assert!(!lower.contains("proxy-authorization:") && !lower.contains("x-private:")
      && !lower.contains("am-pool-") && !lower.contains("discard-this"));
    if request.starts_with("HEAD /check ") {
      assert_eq!(name, "route07");
      heads.fetch_add(1, Ordering::SeqCst);
      socket.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").await.unwrap();
      return;
    }
    if request.starts_with("POST /body?test=1 ") {
      let mut body = [0; 9];
      socket.read_exact(&mut body).await.unwrap();
      assert_eq!(&body, b"test-body");
    }
    if request.starts_with("GET /ws ") {
      assert!(lower.contains("upgrade: websocket"));
      socket.write_all(b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n").await.unwrap();
      let mut ping = [0; 4];
      socket.read_exact(&mut ping).await.unwrap();
      assert_eq!(ping, *b"ping");
      socket.write_all(name.as_bytes()).await.unwrap();
    } else {
      let status = if request.starts_with("GET /reject ") { "400 Bad Request" } else { "200 OK" };
      socket.write_all(format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{name}",
        name.len()
      ).as_bytes()).await.unwrap();
      // Prove the rejected upgrade terminates at the proxy, even when the
      // origin would otherwise hold the stream open.
      if request.starts_with("GET /reject ") {
        tokio::time::sleep(Duration::from_secs(4)).await;
      }
    }
  }

  async fn check_tunnel(address: &Url, route: usize) {
    let mut tunnel = bridge::connect_proxied_tcp(Some(address), "fixture.invalid", 443).await.unwrap();
    tunnel.write_all(b"ping").await.unwrap();
    let mut reply = [0u8; 7];
    tunnel.read_exact(&mut reply).await.unwrap();
    assert_eq!(std::str::from_utf8(&reply).unwrap(), format!("route{route:02}"));
  }

  async fn check_client_route(client: &reqwest::Client, route: usize) {
    let response = client.get("http://fixture.invalid/route").send().await.unwrap();
    assert!(response.status().is_success());
    assert_eq!(response.text().await.unwrap(), format!("route{route:02}"));
  }

  async fn check_upgrade(endpoint: &Url, path: &str, status: u16, route: usize) {
    let mut s = TcpStream::connect(("127.0.0.1", endpoint.port().unwrap())).await.unwrap();
    let request = format!(
      "GET http://fixture.invalid/{path} HTTP/1.1\r\nHost: fixture.invalid\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nProxy-Authorization: Basic discard-this\r\n\r\n"
    );
    s.write_all(request.as_bytes()).await.unwrap();
    let head = read_request_head(&mut s).await;
    assert!(head.starts_with(&format!("HTTP/1.1 {status} ")));
    if status == 101 {
      s.write_all(b"ping").await.unwrap();
    }
    let mut reply = [0; 7];
    s.read_exact(&mut reply).await.unwrap();
    assert_eq!(std::str::from_utf8(&reply).unwrap(), format!("route{route:02}"));
    if status != 101 {
      let eof = tokio::time::timeout(Duration::from_secs(2), s.read(&mut [0])).await;
      assert_eq!(eof.expect("the proxy must close a rejected upgrade").unwrap(), 0);
    }
  }

  #[tokio::test]
  #[ignore = "packaged Mihomo, local HTTP fixtures only"]
  async fn packaged_core_account_switch_and_44_concurrent_routes() {
    tokio::time::timeout(Duration::from_secs(45), async {
      let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
      let dest = listener.local_addr().unwrap().port();
      let heads = Arc::new(AtomicUsize::new(0));
      let observed = heads.clone();
      let task = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
          tokio::spawn(serve_test_route(socket, observed.clone()));
        }
      });
      let nodes: Vec<_> = (0..44).map(|i| {
        make_node("http", format!("route{i:02}"), "127.0.0.1".into(), dest, json!({
          "type":"http", "server":"127.0.0.1", "server_port": dest,
          "username":format!("route{i:02}"), "password":"example-only"
        }))
      }).collect();
      let entries: Vec<_> = nodes.iter().enumerate().map(|(i, node)| (format!("pool{}", i/40), node, false)).collect();
      let plan = Plan::prepare(&entries, None, &[], None, false).await.unwrap();
      let routes: Vec<_> = entries.iter().map(|(pool, node, _)| {
        plan.routes.nodes[&(pool.clone(), node.id.clone())].url.clone()
      }).collect();
      let ports: std::collections::HashSet<_> = routes.iter().map(|u| u.port().unwrap()).collect();
      assert_eq!(ports.len(), 1);
      assert_eq!(routes.iter().map(Url::as_str).collect::<std::collections::HashSet<_>>().len(), 44);
      for order in [false, true] {
        let calls = (0..44).map(|i| {
          let index = if order {43-i} else {i};
          check_tunnel(&routes[index], index)
        });
        futures_util::future::join_all(calls).await;
      }
      let a = "isolated-account-one";
      let b = "isolated-account-two";
      let bridge_a = bridge::resolve_account_pool_http_proxy(a, "p", routes.clone(), Some(2), false, None).unwrap();
      let bridge_b = bridge::resolve_account_pool_http_proxy(b, "p", routes.clone(), Some(40), false, None).unwrap();
      assert_ne!(bridge_a.port(), bridge_b.port());
      tokio::join!(check_tunnel(&bridge_a, 2), check_tunnel(&bridge_b, 40));
      let client = crate::protocol_client::build_account_protocol_http_client(a, Some(&bridge_a), 6).unwrap();
      check_client_route(&client, 2).await;
      check_client_route(&client, 2).await;
      let moved: Vec<bridge::AccountPoolRouteUpdate> = vec![
        (a.into(), "p".into(), routes.clone(), Some(43), false, None),
        (b.into(), "p".into(), routes.clone(), Some(1), false, None)
      ];
      bridge::sync_all_pool_and_account_routes_awaited(&[], &moved).await;
      tokio::join!(check_tunnel(&bridge_a, 43), check_tunnel(&bridge_b, 1));
      assert!(bridge::active_pool_route(a).unwrap().0 == routes[43]);
      assert!(bridge::active_pool_route(b).unwrap().0 == routes[1]);
      let fresh = crate::protocol_client::build_account_protocol_http_client(b, Some(&bridge_b), 6).unwrap();
      check_client_route(&fresh, 1).await;
      // No earlier plaintext connection may retain the previous route.
      check_client_route(&client, 43).await;
      let mut posted = TcpStream::connect(("127.0.0.1", bridge_a.port().unwrap())).await.unwrap();
      posted.write_all(concat!(
        "POST http://fixture.invalid/body?test=1 HTTP/1.1\r\nHost: fixture.invalid\r\n",
        "Connection: keep-alive, X-Private\r\nX-Private: discard-this\r\n",
        "Proxy-Authorization: Basic discard-this\r\nContent-Length: 9\r\n\r\ntest-body"
      ).as_bytes()).await.unwrap();
      let head = read_request_head(&mut posted).await;
      assert!(head.starts_with("HTTP/1.1 200 ") && head.to_ascii_lowercase().contains("connection: close"));
      let mut body = Vec::new();
      posted.read_to_end(&mut body).await.unwrap();
      assert_eq!(body, b"route43");
      let protocol_a = crate::protocol_client::build_protocol_http_client(Some(&routes[0]), 6).unwrap();
      let protocol_b = crate::protocol_client::build_protocol_http_client(Some(&routes[1]), 6).unwrap();
      tokio::join!(check_client_route(&protocol_a, 0), check_client_route(&protocol_b, 1));
      let ephemeral = bridge::resolve_ephemeral_local_http_proxy(&routes[7]).unwrap();
      assert!(ephemeral.url() == &routes[7]);
      check(ephemeral.url(), "route07").await;
      // Exercise the same URL round trip and concurrent use as the account
      // drawer. Both the initial and the warm probe must reach the origin.
      let raw = crate::platform::format_account_proxy(&routes[7]);
      let (probe, _) = tokio::join!(
        crate::platform::test_account_proxy("http://fixture.invalid/check", &raw),
        check(ephemeral.url(), "route07")
      );
      let probe = probe.unwrap();
      assert!(probe.ok && probe.used_proxy && probe.status_code == Some(204));
      assert_eq!(heads.load(Ordering::SeqCst), 2);
      let pinned = bridge::resolve_pinned_local_http_proxy(&routes[8]).unwrap();
      assert!(pinned.username().is_empty() && pinned.password().is_none());
      check_tunnel(&pinned, 8).await;
      let chained = bridge::resolve_chained_account_http_proxy("isolated-chain", routes[10].clone()).unwrap();
      check_tunnel(&chained, 10).await;
      check(&chained, "route10").await;
      check_upgrade(&bridge_a, "ws", 101, 43).await;
      check_upgrade(&bridge_b, "reject", 400, 1).await;
      check_tunnel(&bridge_b, 1).await;
      let mut wrong = routes[0].clone();
      wrong.set_password(routes[1].password()).unwrap();
      assert!(bridge::is_pool_endpoint(&wrong));
      assert!(bridge::connect_proxied_tcp(Some(&wrong), "fixture.invalid", 443).await.is_err());
      let mut raw = TcpStream::connect(("127.0.0.1", routes[0].port().unwrap())).await.unwrap();
      raw.write_all(b"CONNECT fixture.invalid:443 HTTP/1.1\r\nHost: fixture.invalid:443\r\n\r\n").await.unwrap();
      assert!(read_request_head(&mut raw).await.starts_with("HTTP/1.1 407 "));
      let next = Plan::prepare(&entries, None, &[], None, false).await.unwrap();
      let next_first = &next.routes.nodes[&(entries[0].0.clone(), nodes[0].id.clone())].url;
      let mut stale = routes[0].clone();
      stale.set_port(next_first.port()).unwrap();
      assert!(bridge::connect_proxied_tcp(Some(&stale), "fixture.invalid", 443).await.is_err());
      check_tunnel(next_first, 0).await;
      drop(next);
      check_tunnel(&bridge_a, 43).await;
      drop(plan);
      task.abort();
    }).await.expect("loopback route test timed out");
  }
}
