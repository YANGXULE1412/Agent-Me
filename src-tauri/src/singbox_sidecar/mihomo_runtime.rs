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

fn listener(port: u16, target: &str) -> Value {
  json!({
    "name": format!("in{port}"), "type": "http", "listen": "127.0.0.1",
    "port": port, "proxy": target,
  })
}

// Mihomo scopes DNS policies by hostname, not proxy. Separate overlapping
// pool policies so an ordinary route cannot inherit a physical DNS binding.
fn runtime_groups(proxies: Vec<Value>, listeners: Vec<(u16, Value)>) -> Vec<(Value, Vec<u16>)> {
  let relay_bound = proxies
    .iter()
    .any(|p| p["name"] == "relay" && p.get("interface-name").is_some());
  let mut groups = [
    (Vec::new(), Vec::new(), Vec::new()),
    (Vec::new(), Vec::new(), Vec::new()),
  ];
  for (proxy, (port, listener)) in proxies.into_iter().zip(listeners) {
    let bound = proxy.get("interface-name").is_some() || (relay_bound && proxy["dialer-proxy"] == "relay");
    let (nodes, inputs, ports) = &mut groups[usize::from(bound)];
    ports.push(port);
    nodes.push(proxy);
    inputs.push(listener);
  }
  groups
    .into_iter()
    .filter(|(nodes, _, _)| !nodes.is_empty())
    .map(|(nodes, inputs, ports)| {
      let mut config = mihomo_delay::config_for(nodes);
      config["listeners"] = Value::Array(inputs);
      (config, ports)
    })
    .collect()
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
    let ports = allocate_free_ports(proxies.len())?;
    let mut listeners = Vec::with_capacity(ports.len());
    let mut bind = |name: &str| -> Result<Url, String> {
      let port = ports[listeners.len()];
      listeners.push((port, listener(port, name)));
      local_url(port)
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
    for (config, group_ports) in runtime_groups(proxies, listeners) {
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
  use std::time::Duration;
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  use tokio::net::TcpListener;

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
    assert_ne!(first, second);
    assert!(plan.routes.relay.is_some());
    plan.commit();
    let plan = Plan::prepare(&entries, Some(&relay), &chains, None, true)
      .await
      .unwrap();
    assert!(plan.reuse);
    assert_eq!(plan.routes.nodes[&("demo".into(), n1.id.clone())].url, first);
    // Dropping an uncommitted reconfiguration must leave the original ports up.
    let replacement = Plan::prepare(&entries[..1], None, &[], None, true).await.unwrap();
    assert!(!replacement.reuse);
    drop(replacement);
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
    let inputs = [(21000, "normal"), (21001, "relay"), (21002, "chain0")]
      .into_iter()
      .map(|(port, name)| (port, listener(port, name)))
      .collect();
    let groups = runtime_groups(nodes, inputs);
    assert_eq!(groups.len(), 2);
    assert!(groups[0].0.get("dns").is_none());
    assert_eq!(groups[0].1, vec![21000]);
    assert_eq!(groups[1].1, vec![21001, 21002]);
    let dns = &groups[1].0["dns"]["proxy-server-nameserver-policy"];
    assert!(dns.get(host).is_some());
    assert!(dns.get("landing.invalid").is_none());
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
}
