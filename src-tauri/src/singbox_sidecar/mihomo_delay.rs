//! Isolated Mihomo processes. Send configuration via stdin, never in the command
//! line or a config file. Only short-lived latency batches use a controller.
use super::desktop_runtime::{resolve_core_binary, TempSidecarGuard};
use super::{measure_tunnel_rtt_with_status, RTT_TEST_TARGETS};
use reqwest::Client;
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct WorkDir(PathBuf);

impl Drop for WorkDir {
  fn drop(&mut self) {
    for file in ["delay.sock", "config.yaml", "cache.db", "agentme.ready"] {
      let _ = std::fs::remove_file(self.0.join(file));
    }
    let _ = std::fs::remove_dir(&self.0);
  }
}

pub(crate) struct Batch {
  client: Client,
  // Stop the process before removing its working directory.
  process: TempSidecarGuard,
  _dir: WorkDir,
}

fn config(ports: &[u16]) -> Value {
  let proxies: Vec<_> = ports
    .iter()
    .map(|port| {
      json!({
        "name": format!("n{port}"), "type": "http", "server": "127.0.0.1", "port": port,
      })
    })
    .collect();
  config_for(proxies)
}

pub(super) fn config_for(proxies: Vec<Value>) -> Value {
  let mut policy = serde_json::Map::new();
  for proxy in &proxies {
    let (Some(iface), Some(host)) = (proxy["interface-name"].as_str(), proxy["server"].as_str()) else {
      continue;
    };
    if host.parse::<std::net::IpAddr>().is_ok() || iface.is_empty() {
      continue;
    }
    // A TUN fake IP cannot be dialed on the physical interface. Resolve only
    // bypassed proxy hosts there, using the same resolvers as the legacy cores.
    policy.entry(host).or_insert_with(|| {
      json!(super::BYPASS_DNS_SERVERS.map(|ip| format!("{ip}#{iface}")))
    });
  }
  let mut config = json!({
    "allow-lan": false,
    "mode": "rule",
    "unified-delay": true,
    "geo-auto-update": false,
    "log-level": "silent",
    "proxies": proxies,
    "rules": ["MATCH,REJECT"]
  });
  if !policy.is_empty() {
    config["dns"] = json!({
      "enable": true,
      "ipv6": false,
      "enhanced-mode": "redir-host",
      "nameserver": ["system"],
      "proxy-server-nameserver": ["system"],
      "proxy-server-nameserver-policy": policy,
    });
  }
  config
}

impl Batch {
  pub(crate) async fn start(ports: &[u16]) -> Result<Self, String> {
    Self::launch(config(ports), &[]).await
  }

  pub(super) fn running(&mut self) -> bool {
    matches!(self.process.child_mut().try_wait(), Ok(None))
  }

  pub(super) async fn launch(config: Value, listeners: &[u16]) -> Result<Self, String> {
    let bin = resolve_core_binary("mihomo", "未找到内置 Mihomo")?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    // A standard macOS TMPDIR can exceed the Unix socket path limit.
    #[cfg(unix)]
    let base = PathBuf::from("/tmp");
    #[cfg(windows)]
    let base = std::env::temp_dir();
    let path = base.join(format!("agentme-delay-{id}"));
    let dir = &mut std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
      use std::os::unix::fs::DirBuilderExt;
      dir.mode(0o700);
    }
    dir.create(&path).map_err(|_| "无法创建测速临时目录")?;
    let dir = WorkDir(path);
    let mut cmd = Command::new(bin);
    cmd
      .current_dir(&dir.0)
      .arg("-d")
      .arg(&dir.0)
      .args(["-f", "-"])
      .stdin(Stdio::piped())
      .stdout(Stdio::null())
      .stderr(Stdio::null());
    for var in [
      "CLASH_OVERRIDE_EXTERNAL_CONTROLLER",
      "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_TLS",
      "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_UNIX",
      "CLASH_OVERRIDE_EXTERNAL_CONTROLLER_PIPE",
      "CLASH_OVERRIDE_EXTERNAL_UI",
      "CLASH_OVERRIDE_SECRET",
      "CLASH_CONFIG_STRING",
      "CLASH_POST_UP",
      "CLASH_POST_DOWN",
    ] {
      cmd.env_remove(var);
    }
    if !listeners.is_empty() {
      // The packaged core binds its sockets earlier than tunnel.OnRunning().
      // Its post-up hook runs only after hub.Parse has finished. No input from
      // a subscription, account, path or credential is used in this command.
      #[cfg(unix)]
      cmd.args(["-post-up", ": > agentme.ready"])
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env_remove("ENV")
        .env_remove("BASH_ENV");
      #[cfg(windows)]
      cmd.args(["-post-up", "type nul > agentme.ready"]);
    }
    let client = Client::builder()
      .no_proxy()
      .redirect(reqwest::redirect::Policy::none());
    #[cfg(unix)]
    let client = {
      let socket = dir.0.join("delay.sock");
      if listeners.is_empty() {
        cmd.arg("-ext-ctl-unix").arg(&socket);
      }
      client.unix_socket(socket)
    };
    #[cfg(windows)]
    let client = {
      use std::os::windows::process::CommandExt;
      let pipe = format!(r"\\.\pipe\agentme-delay-{id}");
      cmd.creation_flags(0x0800_0000);
      if listeners.is_empty() {
        cmd.arg("-ext-ctl-pipe").arg(&pipe);
      }
      client.windows_named_pipe(pipe)
    };
    let client = client.build().map_err(|_| "无法初始化 Mihomo 控制客户端")?;
    let child = cmd.spawn().map_err(|_| "Mihomo 启动失败")?;
    let mut process = TempSidecarGuard::new(child);
    let mut input = process
      .child_mut()
      .stdin
      .take()
      .ok_or("无法打开 Mihomo 配置通道")?;
    let writing = tokio::task::spawn_blocking(move || input.write_all(config.to_string().as_bytes()));
    tokio::time::timeout(Duration::from_secs(5), writing)
      .await
      .map_err(|_| "Mihomo 配置超时")?
      .map_err(|_| "Mihomo 配置任务中止")?
      .map_err(|_| "无法传送 Mihomo 配置")?;
    if !listeners.is_empty() {
      // A CONNECT can be acknowledged and immediately dropped during startup.
      // Never publish the replacement in that state. The previous batch remains
      // live if the marker, process or final TCP listener check fails.
      let ready = dir.0.join("agentme.ready");
      let started = Instant::now();
      while !ready.is_file() {
        if process.child_mut().try_wait().map_err(|_| "检查 Mihomo 失败")?.is_some() {
          return Err("Mihomo 未完成初始化就已退出".into());
        }
        if started.elapsed() >= Duration::from_secs(5) {
          return Err("等待 Mihomo 转发就绪超时".into());
        }
        tokio::time::sleep(Duration::from_millis(8)).await;
      }
      let _ = std::fs::remove_file(ready);
      let stderr = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
      super::desktop_runtime::wait_ports_ready(listeners, process.child_mut(), &stderr, "Mihomo").await?;
      return Ok(Self {
        client,
        process,
        _dir: dir,
      });
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(4) {
      if process
        .child_mut()
        .try_wait()
        .map_err(|_| "检查 Mihomo 失败")?
        .is_some()
      {
        return Err("Mihomo 提前退出".into());
      }
      if client
        .get("http://localhost/version")
        .timeout(Duration::from_millis(250))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
      {
        return Ok(Self {
          client,
          process,
          _dir: dir,
        });
      }
      tokio::time::sleep(Duration::from_millis(35)).await;
    }
    Err("Mihomo 启动超时".into())
  }

  pub(crate) fn client(&self) -> Client {
    self.client.clone()
  }
}

async fn test_url(client: &Client, port: u16, url: &str, budget: Duration) -> Result<Option<u64>, String> {
  let route = format!("http://localhost/proxies/n{port}");
  let timeout = budget.as_millis().clamp(1, 30_000).to_string();
  let response = client
    .get(format!("{route}/delay"))
    .query(&[("url", url), ("timeout", &timeout), ("expected", "204")])
    .timeout(budget + Duration::from_millis(300))
    .send()
    .await
    .map_err(|_| "Mihomo 测速请求失败")?;
  if response.status() == reqwest::StatusCode::GATEWAY_TIMEOUT {
    return Err("节点连接超时".into());
  }
  let data: Value = response
    .error_for_status()
    .map_err(|_| "节点连接失败")?
    .json()
    .await
    .map_err(|_| "Mihomo 测速结果无效")?;
  let delay = data["delay"]
    .as_u64()
    .filter(|ms| (1..=65_535).contains(ms))
    .ok_or("Mihomo 未返回有效延迟")?;

  // /delay also returns a number for an unexpected HTTP status. Only the
  // per-URL record reflects expected=204. Global alive/history can stay green.
  let meta: Value = client
    .get(route)
    .timeout(Duration::from_millis(500))
    .send()
    .await
    .and_then(|r| r.error_for_status())
    .map_err(|_| "读取 Mihomo 测速状态失败")?
    .json()
    .await
    .map_err(|_| "Mihomo 健康状态无效")?;
  match meta["extra"][url]["alive"].as_bool() {
    Some(true) => Ok(Some(delay)),
    Some(false) => Ok(None),
    None => Err("无法确认测速站响应".into()),
  }
}

pub(crate) async fn measure(
  client: Option<&Client>,
  port: u16,
  timeout: Duration,
) -> Result<(u64, String, bool), String> {
  let Some(client) = client else {
    let result = measure_tunnel_rtt_with_status(port, timeout).await?;
    let detail = if result.target_blocked {
      format!("测速站受限 · HTTP {}", result.target_status.unwrap_or(403))
    } else {
      format!("延迟 {}ms", result.latency_ms)
    };
    return Ok((
      result.latency_ms,
      format!("Mihomo 未启动 · 备用测速 · {detail}"),
      result.target_blocked,
    ));
  };
  let mut blocked = false;
  let mut error = String::new();
  for (host, path) in RTT_TEST_TARGETS {
    let url = format!("{host}{path}");
    match test_url(client, port, &url, timeout / RTT_TEST_TARGETS.len() as u32).await {
      Ok(Some(delay)) => return Ok((delay, format!("Mihomo 统一延迟 · {host} · {delay}ms"), false)),
      Ok(None) => blocked = true,
      Err(err) => error = err,
    }
  }
  if blocked {
    Ok((0, "Mihomo · 测速站未返回预期的 HTTP 204".into(), true))
  } else {
    Err(format!("Mihomo · {error}"))
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  use tokio::net::{TcpListener, TcpStream};

  #[test]
  fn only_bypassed_proxy_hostnames_use_physical_interface_dns() {
    let normal = json!({"server":"normal.invalid"});
    let literal = json!({"server":"192.0.2.1", "interface-name":"en0"});
    assert!(config_for(vec![normal.clone(), literal.clone()]).get("dns").is_none());
    assert!(config(&[12345]).get("dns").is_none());
    for iface in ["en0", "Ethernet 2"] {
      let bound = json!({"server":"node.invalid", "interface-name":iface});
      let cfg = config_for(vec![bound, normal.clone(), literal.clone()]);
      let dns = &cfg["dns"];
      assert_eq!(dns["nameserver"], json!(["system"]));
      assert!(dns.get("listen").is_none());
      assert_eq!(dns["proxy-server-nameserver-policy"], json!({
        "node.invalid": [format!("223.5.5.5#{iface}"), format!("119.29.29.29#{iface}")]
      }));
    }
  }

  async fn request(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    while !data.ends_with(b"\r\n\r\n") && data.len() < 8192 {
      data.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(data)
      .unwrap()
      .lines()
      .next()
      .unwrap()
      .to_string()
  }

  #[tokio::test]
  #[ignore = "requires packaged Mihomo; uses only loopback sockets"]
  async fn packaged_core_verifies_status_and_unified_delay() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let batch = Batch::start(&[port]).await.unwrap();
    let server = tokio::spawn(async move {
      for status in [204, 200] {
        let (mut conn, _) = listener.accept().await.unwrap();
        let first = request(&mut conn).await;
        assert!(first.starts_with("CONNECT "), "expected proxy tunnel");
        conn
          .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
          .await
          .unwrap();
        for ms in [300, 15] {
          assert!(request(&mut conn).await.starts_with("HEAD /generate_204 "));
          tokio::time::sleep(Duration::from_millis(ms)).await;
          conn
            .write_all(format!("HTTP/1.1 {status} OK\r\nContent-Length: 0\r\n\r\n").as_bytes())
            .await
            .unwrap();
        }
      }
    });
    let url = "http://rtt.invalid/generate_204";
    let timeout = Duration::from_secs(3);
    let delay = test_url(&batch.client, port, url, timeout)
      .await
      .unwrap()
      .unwrap();
    assert!((10..250).contains(&delay), "expected second HEAD, got {delay} ms");
    println!("Mihomo local second HEAD {delay} ms");
    assert_eq!(test_url(&batch.client, port, url, timeout).await.unwrap(), None);
    server.await.unwrap();
    assert!(test_url(&batch.client, port, url, timeout).await.is_err());
  }

  #[tokio::test]
  #[ignore = "opt-in public 204 check via an explicitly supplied loopback proxy"]
  async fn packaged_core_checks_selected_loopback_proxy() {
    let port: u16 = std::env::var("AGENTME_TEST_PROXY_PORT").unwrap().parse().unwrap();
    assert_ne!(port, 0);
    let batch = Batch::start(&[port]).await.unwrap();
    let (ms, message, blocked) = measure(Some(&batch.client), port, Duration::from_secs(10))
      .await
      .unwrap();
    assert!(ms > 0 && !blocked);
    println!("{message}");
  }
}
