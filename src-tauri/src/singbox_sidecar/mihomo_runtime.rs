//! Stage the Mihomo routes before publishing new local ports. Unsupported
//! routes are left for the existing sing-box/Xray transport selection.
use super::desktop_runtime::allocate_free_ports;
use super::mihomo_config::convert;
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

fn relay_group(
  relay: &RelayOutboundSpec,
  chains: &[ChainedAccountSpec],
  iface: Option<&str>,
) -> Option<Vec<Value>> {
  let mut proxies = vec![proxy(
    &relay.outbound,
    "relay",
    iface.filter(|_| relay.bypass_tun),
  )?];
  for (idx, spec) in chains.iter().enumerate() {
    let out = build_manual_proxy_outbound(&spec.landing_url, "landing", None, None).ok()?;
    let mut landing = convert(&out, &format!("chain{idx}"))?;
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
    let mut proxies = Vec::new();
    let mut selected = Vec::new();
    let mut hash = Sha256::new();
    for (pool, node, bypass) in items {
      let name = format!("node{}", selected.len());
      if let Some(out) = proxy(&node.outbound, &name, iface.filter(|_| *bypass)) {
        hash.update(json!([pool, node.id, node.name]).to_string());
        proxies.push(out);
        selected.push((pool, node));
      }
    }
    // A chain is atomic: never silently dial a landing proxy without its relay.
    let converted_relay = relay.and_then(|r| relay_group(r, chains, iface));
    let has_relay = converted_relay.is_some();
    if let Some(group) = converted_relay {
      for chain in chains {
        hash.update(json!([chain.account_uuid]).to_string());
      }
      proxies.extend(group);
    }
    if proxies.is_empty() {
      return Ok(Self::default());
    }
    let count = proxies.len();
    hash.update(serde_json::to_vec(&proxies).map_err(|_| "生成节点配置失败")?);
    let hash: [u8; 32] = hash.finalize().into();
    if reuse {
      let mut slot = LIVE.lock().map_err(|_| "读取 Mihomo 运行状态失败")?;
      if let Some(live) = slot.as_mut() {
        if live.hash == hash && live.cores.iter_mut().all(Batch::running) {
          return Ok(Self {
            routes: live.routes.clone(),
            next: None,
            reuse: true,
          });
        }
      }
    }

    let mut routes = Routes::default();
    let ports = allocate_free_ports(count)?;
    let mut listeners = Vec::with_capacity(count);
    let mut bind = |name: &str| -> Result<Url, String> {
      let port = ports[listeners.len()];
      listeners.push((port, listener(port, name)));
      Url::parse(&format!("http://127.0.0.1:{port}")).map_err(|_| "生成 Mihomo 入口失败".into())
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
      routes.relay = Some(bind("relay")?);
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
      "trojan",
      "legacy".into(),
      "127.0.0.1".into(),
      3,
      json!({"type":"trojan", "server":"127.0.0.1", "server_port":3,
        "password":"test-only","transport":{"type":"xhttp"}}),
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

  #[test]
  #[ignore = "requires packaged Xray and sing-box; validates synthetic configs without connecting"]
  fn packaged_core_checks_compatibility_configs() {
    use super::super::desktop_runtime::{resolve_singbox_binary, resolve_xray_binary};
    use super::super::{
      build_singbox_config, build_xray_config_full, convert_clash_proxy_to_node, is_xray_node,
    };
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
      assert!(convert(&node.outbound, kind).is_none() && is_xray_node(&node));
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
    let http = build_manual_proxy_outbound("http://demo@127.0.0.1:19053", "test", None, None).unwrap();
    let node = make_node("http", "test".into(), "127.0.0.1".into(), 19053, http);
    assert!(convert(&node.outbound, "test").is_none() && !is_xray_node(&node));
    validate(
      resolve_singbox_binary().unwrap(),
      &["check", "-c", "stdin"],
      build_singbox_config(&[(19054, &node, false)], None),
    );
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
    assert!(relay_group(&relay, &[bad], None).is_none());
    let p = proxy(&relay.outbound, "test", Some("en0")).unwrap();
    assert_eq!(p["interface-name"], "en0");
  }
}
