use crate::storage::{ProxyPool, SubscriptionNode};
use base64::Engine as _;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
#[cfg(any(desktop, test))]
use std::path::Path;
use std::time::Duration;
use url::Url;

const MAX_PARSED_NODES: usize = 200;
pub const MAX_ACTIVE_NODES_PER_POOL: usize = 40;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalClashProfileInfo {
  pub name: String,
  pub path: String,
  pub source_app: String,
  pub node_count: usize,
  pub modified_ms: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClashControllerGroupInfo {
  pub name: String,
  pub group_type: String,
  pub now: String,
  pub all: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClashControllerNodeInfo {
  pub name: String,
  pub node_type: String,
  pub delay_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalClashControllerInfo {
  pub controller_url: String,
  pub secret: Option<String>,
  pub proxy_port: Option<u16>,
  pub socks_port: Option<u16>,
  pub mixed_port: Option<u16>,
  pub proxy_url: Option<String>,
  pub groups: Vec<ClashControllerGroupInfo>,
  pub nodes: Vec<ClashControllerNodeInfo>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalClashDiscoveryResult {
  pub profiles: Vec<LocalClashProfileInfo>,
  pub controller: Option<LocalClashControllerInfo>,
  pub scanned_paths: usize,
}

fn stable_node_id(protocol: &str, server: &str, port: u16, name: &str) -> String {
  let mut hasher = Sha256::new();
  hasher.update(protocol.as_bytes());
  hasher.update(b":");
  hasher.update(server.as_bytes());
  hasher.update(b":");
  hasher.update(port.to_string().as_bytes());
  hasher.update(b":");
  hasher.update(name.as_bytes());
  let digest = hasher.finalize();
  format!(
    "sb_{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
    digest[0], digest[1], digest[2], digest[3], digest[4], digest[5]
  )
}

fn decode_base64_flexible(raw: &str) -> Option<String> {
  let cleaned: String = raw
    .trim()
    .chars()
    .filter(|c| !c.is_ascii_whitespace())
    .collect();
  if cleaned.is_empty() {
    return None;
  }
  let std_normalized = cleaned.replace('-', "+").replace('_', "/");
  let pad_len = (4 - (std_normalized.len() % 4)) % 4;
  let padded = format!("{std_normalized}{}", "=".repeat(pad_len));
  let bytes = base64::engine::general_purpose::STANDARD
    .decode(padded.as_bytes())
    .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(std_normalized.as_bytes()))
    .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(cleaned.as_bytes()))
    .ok()?;
  String::from_utf8(bytes).ok()
}

fn percent_decode(raw: &str) -> String {
  percent_decode_bytes(raw.as_bytes())
}

fn percent_decode_bytes(bytes: &[u8]) -> String {
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
      if let Some(h) = hex {
        if let Ok(val) = u8::from_str_radix(h, 16) {
          out.push(val);
          i += 3;
          continue;
        }
      }
    } else if bytes[i] == b'+' {
      out.push(b' ');
      i += 1;
      continue;
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8_lossy(&out).to_string()
}

fn val_as_str(v: &Value) -> Option<String> {
  match v {
    Value::String(s) => {
      let t = s.trim();
      if t.is_empty() {
        None
      } else {
        Some(t.to_string())
      }
    }
    Value::Number(n) => Some(n.to_string()),
    _ => None,
  }
}

fn val_as_u16(v: &Value) -> Option<u16> {
  match v {
    Value::Number(n) => n.as_u64().and_then(|x| u16::try_from(x).ok()),
    Value::String(s) => {
      let t = s.trim();
      if let Ok(p) = t.parse::<u16>() {
        return Some(p);
      }
      let first = t.split([',', '-', '/']).next()?.trim();
      first.parse::<u16>().ok()
    }
    _ => None,
  }
}

fn val_as_bool(v: &Value) -> Option<bool> {
  match v {
    Value::Bool(b) => Some(*b),
    Value::Number(n) => n.as_i64().map(|x| x != 0),
    Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
      "1" | "true" | "yes" | "tls" => Some(true),
      "0" | "false" | "no" | "none" | "" => Some(false),
      _ => None,
    },
    _ => None,
  }
}

fn build_tls_object(
  enabled: bool,
  server_name: Option<String>,
  insecure: bool,
  alpn: Vec<String>,
  fingerprint: Option<String>,
  reality_pk: Option<String>,
  reality_sid: Option<String>,
) -> Option<Value> {
  build_tls_object_with_spider_x(
    enabled,
    server_name,
    insecure,
    alpn,
    fingerprint,
    reality_pk,
    reality_sid,
    None,
  )
}

fn build_tls_object_with_spider_x(
  enabled: bool,
  server_name: Option<String>,
  insecure: bool,
  alpn: Vec<String>,
  fingerprint: Option<String>,
  reality_pk: Option<String>,
  reality_sid: Option<String>,
  reality_spider_x: Option<String>,
) -> Option<Value> {
  if !enabled && reality_pk.is_none() {
    return None;
  }
  let mut tls = serde_json::Map::new();
  tls.insert("enabled".to_string(), json!(true));
  if let Some(sni) = server_name.filter(|s| !s.is_empty()) {
    tls.insert("server_name".to_string(), json!(sni));
  }
  if insecure {
    tls.insert("insecure".to_string(), json!(true));
  }
  if !alpn.is_empty() {
    tls.insert("alpn".to_string(), json!(alpn));
  }
  if let Some(fp) = fingerprint.filter(|s| !s.is_empty()) {
    tls.insert(
      "utls".to_string(),
      json!({ "enabled": true, "fingerprint": fp }),
    );
  }
  if let Some(pk) = reality_pk.filter(|s| !s.is_empty()) {
    let mut reality = serde_json::Map::new();
    reality.insert("enabled".to_string(), json!(true));
    reality.insert("public_key".to_string(), json!(pk));
    if let Some(sid) = reality_sid.filter(|s| !s.is_empty()) {
      reality.insert("short_id".to_string(), json!(sid));
    }
    if let Some(spx) = reality_spider_x.filter(|s| !s.is_empty()) {
      reality.insert("spider_x".to_string(), json!(spx));
    }
    tls.insert("reality".to_string(), Value::Object(reality));
  }
  Some(Value::Object(tls))
}

fn build_xhttp_transport_object(
  path: Option<String>,
  host: Option<String>,
  mode: Option<String>,
  extra: Option<serde_json::Map<String, Value>>,
) -> Value {
  let mut obj = serde_json::Map::new();
  obj.insert("type".to_string(), json!("xhttp"));
  if let Some(p) = path.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
    obj.insert("path".to_string(), json!(p));
  }
  if let Some(h) = host.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
    obj.insert("host".to_string(), json!(h));
  }
  if let Some(m) = mode.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
    obj.insert("mode".to_string(), json!(m));
  }
  if let Some(ex) = extra.filter(|m| !m.is_empty()) {
    obj.insert("extra".to_string(), Value::Object(ex));
  }
  Value::Object(obj)
}

fn parse_xhttp_clash_opts(xhttp_opts: Option<&Value>) -> Value {
  let path = xhttp_opts.and_then(|x| x.get("path")).and_then(val_as_str);
  let host = xhttp_opts
    .and_then(|x| x.get("host"))
    .and_then(|h| {
      val_as_str(h).or_else(|| h.as_array().and_then(|arr| arr.first()).and_then(val_as_str))
    })
    .or_else(|| {
      xhttp_opts
        .and_then(|x| x.get("headers"))
        .and_then(|h| h.get("Host").or_else(|| h.get("host")))
        .and_then(val_as_str)
    });
  let mode = xhttp_opts.and_then(|x| x.get("mode")).and_then(val_as_str);
  let mut extra = serde_json::Map::new();
  if let Some(x) = xhttp_opts {
    if let Some(raw_ex) = x.get("extra") {
      if let Some(obj) = raw_ex.as_object() {
        for (k, v) in obj {
          extra.insert(k.clone(), v.clone());
        }
      } else if let Some(s) = raw_ex.as_str() {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(s) {
          for (k, v) in obj {
            extra.insert(k, v);
          }
        }
      }
    }
    let key_map = [
      ("headers", "headers"),
      ("no-sse-header", "noSSEHeader"),
      ("noSSEHeader", "noSSEHeader"),
      ("no-grpc-header", "noGRPCHeader"),
      ("noGRPCHeader", "noGRPCHeader"),
      ("x-padding-bytes", "xPaddingBytes"),
      ("xPaddingBytes", "xPaddingBytes"),
      ("sc-max-each-post-bytes", "scMaxEachPostBytes"),
      ("scMaxEachPostBytes", "scMaxEachPostBytes"),
      ("sc-min-posts-interval-ms", "scMinPostsIntervalMs"),
      ("scMinPostsIntervalMs", "scMinPostsIntervalMs"),
      ("sc-max-buffered-posts", "scMaxBufferedPosts"),
      ("scMaxBufferedPosts", "scMaxBufferedPosts"),
      ("xmux", "xmux"),
      ("download-settings", "downloadSettings"),
      ("downloadSettings", "downloadSettings"),
    ];
    for (src_key, dst_key) in key_map {
      if let Some(val) = x.get(src_key) {
        if !val.is_null() {
          extra.insert(dst_key.to_string(), val.clone());
        }
      }
    }
  }
  build_xhttp_transport_object(path, host, mode, Some(extra))
}

fn parse_extra_json_object(raw: Option<&String>) -> Option<serde_json::Map<String, Value>> {
  let s = raw?.trim();
  if s.is_empty() {
    return None;
  }
  match serde_json::from_str::<Value>(s) {
    Ok(Value::Object(map)) if !map.is_empty() => Some(map),
    _ => None,
  }
}

fn build_transport_object(
  net: Option<&str>,
  path: Option<String>,
  host: Option<String>,
  service_name: Option<String>,
) -> Option<Value> {
  let kind = net?.trim().to_ascii_lowercase();
  match kind.as_str() {
    "ws" => {
      let mut obj = serde_json::Map::new();
      obj.insert("type".to_string(), json!("ws"));
      if let Some(p) = path.filter(|s| !s.is_empty()) {
        obj.insert("path".to_string(), json!(p));
      }
      if let Some(h) = host.filter(|s| !s.is_empty()) {
        obj.insert("headers".to_string(), json!({ "Host": h }));
      }
      Some(Value::Object(obj))
    }
    "grpc" => {
      let mut obj = serde_json::Map::new();
      obj.insert("type".to_string(), json!("grpc"));
      if let Some(sn) = service_name.or(path).filter(|s| !s.is_empty()) {
        obj.insert("service_name".to_string(), json!(sn));
      }
      Some(Value::Object(obj))
    }
    "h2" | "http" => {
      let mut obj = serde_json::Map::new();
      obj.insert("type".to_string(), json!("http"));
      if let Some(p) = path.filter(|s| !s.is_empty()) {
        obj.insert("path".to_string(), json!(p));
      }
      if let Some(h) = host.filter(|s| !s.is_empty()) {
        let hosts: Vec<String> = h
          .split(',')
          .map(str::trim)
          .filter(|s| !s.is_empty())
          .map(ToString::to_string)
          .collect();
        if !hosts.is_empty() {
          obj.insert("host".to_string(), json!(hosts));
        }
      }
      Some(Value::Object(obj))
    }
    _ => None,
  }
}

fn make_node(protocol: &str, name: String, server: String, port: u16, outbound: Value) -> SubscriptionNode {
  let clean_name = if name.trim().is_empty() {
    format!("{server}:{port}")
  } else {
    name.trim().to_string()
  };
  let id = stable_node_id(protocol, &server, port, &clean_name);
  SubscriptionNode {
    id,
    name: clean_name,
    protocol: protocol.to_string(),
    server,
    port,
    outbound,
    enabled: true,
    unsupported: None,
  }
}

/// 导入时保留所有内置内核可处理的传输，具体内核由运行时按节点参数选择。
fn unsupported_transport_reason(net: Option<&str>) -> Option<String> {
  let kind = net.map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
  match kind.as_str() {
    "" | "tcp" | "raw" | "none" | "ws" | "grpc" | "h2" | "http" | "xhttp" | "splithttp" => None,
    other => Some(format!("暂不支持 {} 传输", other.to_ascii_uppercase())),
  }
}

pub(crate) fn is_xray_outbound(outbound: &Value) -> bool {
  outbound
    .get("transport")
    .and_then(|t| t.get("type"))
    .and_then(Value::as_str)
    .is_some_and(|t| t.eq_ignore_ascii_case("xhttp") || t.eq_ignore_ascii_case("splithttp"))
}

pub(crate) fn is_xray_node(node: &SubscriptionNode) -> bool {
  is_xray_outbound(&node.outbound)
}

fn mark_unsupported_transport(mut node: SubscriptionNode, net: Option<&str>) -> SubscriptionNode {
  node.unsupported = unsupported_transport_reason(net);
  node
}

/// 已启用且至少有一种内置内核可处理的节点。
pub(crate) fn is_runnable_node(node: &SubscriptionNode) -> bool {
  node.enabled && node.unsupported.is_none()
}

fn convert_clash_proxy_to_node(obj: &Value) -> Option<SubscriptionNode> {
  let raw_type = obj.get("type").and_then(val_as_str)?.to_ascii_lowercase();
  let server = obj.get("server").and_then(val_as_str)?;
  let port = obj.get("port").and_then(val_as_u16).filter(|p| *p > 0)?;
  let name = obj
    .get("name")
    .and_then(val_as_str)
    .unwrap_or_else(|| format!("{server}:{port}"));

  let skip_cert = obj
    .get("skip-cert-verify")
    .and_then(val_as_bool)
    .unwrap_or(false);
  let fp = obj
    .get("client-fingerprint")
    .or_else(|| obj.get("fingerprint"))
    .and_then(val_as_str);
  let alpn: Vec<String> = obj
    .get("alpn")
    .and_then(|v| v.as_array())
    .map(|arr| {
      arr
        .iter()
        .filter_map(val_as_str)
        .collect::<Vec<_>>()
    })
    .unwrap_or_default();

  let net = obj.get("network").and_then(val_as_str);
  let net_lc = net.as_deref().map(|s| s.trim().to_ascii_lowercase());
  let net_is_xhttp = matches!(net_lc.as_deref(), Some("xhttp") | Some("splithttp"));
  let ws_opts = obj.get("ws-opts");
  let grpc_opts = obj.get("grpc-opts");
  let h2_opts = obj.get("h2-opts");
  let xhttp_opts = obj
    .get("xhttp-opts")
    .or_else(|| obj.get("splithttp-opts"));

  let transport = match net_lc.as_deref() {
    Some("ws") => {
      let path = ws_opts.and_then(|w| w.get("path")).and_then(val_as_str);
      let host = ws_opts
        .and_then(|w| w.get("headers"))
        .and_then(|h| h.get("Host").or_else(|| h.get("host")))
        .and_then(val_as_str);
      build_transport_object(Some("ws"), path, host, None)
    }
    Some("grpc") => {
      let sn = grpc_opts
        .and_then(|g| g.get("grpc-service-name"))
        .and_then(val_as_str);
      build_transport_object(Some("grpc"), None, None, sn)
    }
    Some("h2") | Some("http") => {
      let path = h2_opts.and_then(|h| h.get("path")).and_then(val_as_str);
      let host = h2_opts
        .and_then(|h| h.get("host"))
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(val_as_str);
      build_transport_object(Some("http"), path, host, None)
    }
    Some("xhttp") | Some("splithttp") => Some(parse_xhttp_clash_opts(xhttp_opts)),
    _ => None,
  };

  match raw_type.as_str() {
    "ss" | "shadowsocks" => {
      let method = obj.get("cipher").and_then(val_as_str)?;
      let password = obj.get("password").and_then(val_as_str)?;
      let outbound = json!({
        "type": "shadowsocks",
        "server": server,
        "server_port": port,
        "method": method,
        "password": password,
      });
      Some(make_node("ss", name, server, port, outbound))
    }
    "vmess" => {
      let uuid = obj.get("uuid").and_then(val_as_str)?;
      let security = obj
        .get("cipher")
        .and_then(val_as_str)
        .unwrap_or_else(|| "auto".to_string());
      let alter_id = obj
        .get("alterId")
        .or_else(|| obj.get("alter_id"))
        .and_then(val_as_u16)
        .unwrap_or(0);
      let tls_enabled = obj.get("tls").and_then(val_as_bool).unwrap_or(false);
      let sni = obj
        .get("servername")
        .or_else(|| obj.get("sni"))
        .and_then(val_as_str);
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("vmess"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      out.insert("security".to_string(), json!(security));
      out.insert("alter_id".to_string(), json!(alter_id));
      if let Some(tls) = build_tls_object(tls_enabled, sni, skip_cert, alpn, fp, None, None) {
        out.insert("tls".to_string(), tls);
      }
      if let Some(tr) = transport {
        out.insert("transport".to_string(), tr);
      }
      Some(mark_unsupported_transport(make_node("vmess", name, server, port, Value::Object(out)), net.as_deref()))
    }
    "vless" => {
      let uuid = obj.get("uuid").and_then(val_as_str)?;
      let flow = obj.get("flow").and_then(val_as_str);
      let encryption = if net_is_xhttp {
        obj.get("encryption").and_then(val_as_str)
      } else {
        None
      };
      let tls_enabled = obj.get("tls").and_then(val_as_bool).unwrap_or(false);
      let sni = obj
        .get("servername")
        .or_else(|| obj.get("sni"))
        .and_then(val_as_str);
      let reality = obj.get("reality-opts");
      let r_pk = reality.and_then(|r| r.get("public-key")).and_then(val_as_str);
      let r_sid = reality.and_then(|r| r.get("short-id")).and_then(val_as_str);
      let r_spx = if net_is_xhttp {
        reality.and_then(|r| r.get("spider-x")).and_then(val_as_str)
      } else {
        None
      };
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("vless"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      if let Some(fl) = flow {
        out.insert("flow".to_string(), json!(fl));
      }
      if let Some(enc) = encryption {
        out.insert("encryption".to_string(), json!(enc));
      }
      if let Some(tls) = build_tls_object_with_spider_x(
        tls_enabled || r_pk.is_some(),
        sni,
        skip_cert,
        alpn,
        fp,
        r_pk,
        r_sid,
        r_spx,
      ) {
        out.insert("tls".to_string(), tls);
      }
      if let Some(tr) = transport {
        out.insert("transport".to_string(), tr);
      }
      Some(mark_unsupported_transport(make_node("vless", name, server, port, Value::Object(out)), net.as_deref()))
    }
    "trojan" => {
      let password = obj.get("password").and_then(val_as_str)?;
      let sni = obj
        .get("sni")
        .or_else(|| obj.get("servername"))
        .and_then(val_as_str)
        .unwrap_or_else(|| server.clone());
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("trojan"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("password".to_string(), json!(password));
      if let Some(tls) = build_tls_object(true, Some(sni), skip_cert, alpn, fp, None, None) {
        out.insert("tls".to_string(), tls);
      }
      if let Some(tr) = transport {
        out.insert("transport".to_string(), tr);
      }
      Some(mark_unsupported_transport(make_node("trojan", name, server, port, Value::Object(out)), net.as_deref()))
    }
    "hysteria2" => {
      let password = obj.get("password").and_then(val_as_str)?;
      let sni = obj
        .get("sni")
        .or_else(|| obj.get("servername"))
        .and_then(val_as_str)
        .unwrap_or_else(|| server.clone());
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("hysteria2"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("password".to_string(), json!(password));
      if let Some(obfs) = obj.get("obfs").and_then(val_as_str) {
        let mut obfs_obj = serde_json::Map::new();
        obfs_obj.insert("type".to_string(), json!(obfs));
        if let Some(obfs_pw) = obj.get("obfs-password").and_then(val_as_str) {
          obfs_obj.insert("password".to_string(), json!(obfs_pw));
        }
        out.insert("obfs".to_string(), Value::Object(obfs_obj));
      }
      if let Some(tls) = build_tls_object(true, Some(sni), skip_cert, alpn, None, None, None) {
        out.insert("tls".to_string(), tls);
      }
      Some(make_node("hysteria2", name, server, port, Value::Object(out)))
    }
    "tuic" => {
      let uuid = obj.get("uuid").and_then(val_as_str)?;
      let password = obj.get("password").and_then(val_as_str).unwrap_or_default();
      let sni = obj
        .get("sni")
        .or_else(|| obj.get("servername"))
        .and_then(val_as_str)
        .unwrap_or_else(|| server.clone());
      let cc = obj
        .get("congestion-controller")
        .and_then(val_as_str)
        .unwrap_or_else(|| "bbr".to_string());
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("tuic"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      if !password.is_empty() {
        out.insert("password".to_string(), json!(password));
      }
      out.insert("congestion_control".to_string(), json!(cc));
      if let Some(tls) = build_tls_object(true, Some(sni), skip_cert, alpn, None, None, None) {
        out.insert("tls".to_string(), tls);
      }
      Some(make_node("tuic", name, server, port, Value::Object(out)))
    }
    "socks5" | "socks" => {
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("socks"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("version".to_string(), json!("5"));
      if let Some(u) = obj.get("username").and_then(val_as_str) {
        out.insert("username".to_string(), json!(u));
      }
      if let Some(p) = obj.get("password").and_then(val_as_str) {
        out.insert("password".to_string(), json!(p));
      }
      Some(make_node("socks5", name, server, port, Value::Object(out)))
    }
    "http" => {
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("http"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      if let Some(u) = obj.get("username").and_then(val_as_str) {
        out.insert("username".to_string(), json!(u));
      }
      if let Some(p) = obj.get("password").and_then(val_as_str) {
        out.insert("password".to_string(), json!(p));
      }
      if obj.get("tls").and_then(val_as_bool).unwrap_or(false) {
        let sni = obj.get("sni").and_then(val_as_str);
        if let Some(tls) = build_tls_object(true, sni, skip_cert, alpn, None, None, None) {
          out.insert("tls".to_string(), tls);
        }
      }
      Some(make_node("http", name, server, port, Value::Object(out)))
    }
    _ => None,
  }
}

fn parse_query_map(url: &Url) -> std::collections::HashMap<String, String> {
  url
    .query_pairs()
    .map(|(k, v)| (k.to_ascii_lowercase(), v.to_string()))
    .collect()
}

fn parse_uri_line(raw_line: &str) -> Option<SubscriptionNode> {
  let line = raw_line.trim();
  if line.is_empty() || line.starts_with('#') {
    return None;
  }
  if let Some(rest) = line.strip_prefix("vmess://") {
    let decoded = decode_base64_flexible(rest)?;
    let v: Value = serde_json::from_str(&decoded).ok()?;
    let server = v.get("add").and_then(val_as_str)?;
    let port = v.get("port").and_then(val_as_u16).filter(|p| *p > 0)?;
    let uuid = v.get("id").and_then(val_as_str)?;
    let name = v
      .get("ps")
      .and_then(val_as_str)
      .unwrap_or_else(|| format!("{server}:{port}"));
    let alter_id = v.get("aid").and_then(val_as_u16).unwrap_or(0);
    let security = v
      .get("scy")
      .and_then(val_as_str)
      .unwrap_or_else(|| "auto".to_string());
    let net = v.get("net").and_then(val_as_str);
    let host = v.get("host").and_then(val_as_str);
    let path = v.get("path").and_then(val_as_str);
    let tls_enabled = v.get("tls").and_then(val_as_bool).unwrap_or(false);
    let sni = v.get("sni").and_then(val_as_str).or_else(|| host.clone());
    let fp = v.get("fp").and_then(val_as_str);
    let skip_cert = v
      .get("skip-cert-verify")
      .and_then(val_as_bool)
      .unwrap_or(false);
    let mut out = serde_json::Map::new();
    out.insert("type".to_string(), json!("vmess"));
    out.insert("server".to_string(), json!(server));
    out.insert("server_port".to_string(), json!(port));
    out.insert("uuid".to_string(), json!(uuid));
    out.insert("security".to_string(), json!(security));
    out.insert("alter_id".to_string(), json!(alter_id));
    if let Some(tls) = build_tls_object(tls_enabled, sni, skip_cert, vec![], fp, None, None) {
      out.insert("tls".to_string(), tls);
    }
    if matches!(
      net.as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref(),
      Some("xhttp") | Some("splithttp")
    ) {
      let extra = v
        .get("extra")
        .and_then(|ex| {
          ex.as_object()
            .cloned()
            .or_else(|| ex.as_str().and_then(|s| parse_extra_json_object(Some(&s.to_string()))))
        });
      out.insert(
        "transport".to_string(),
        build_xhttp_transport_object(
          path,
          host.clone(),
          v.get("mode").and_then(val_as_str),
          extra,
        ),
      );
    } else if let Some(tr) = build_transport_object(net.as_deref(), path, host.clone(), None) {
      out.insert("transport".to_string(), tr);
    }
    return Some(mark_unsupported_transport(make_node("vmess", name, server, port, Value::Object(out)), net.as_deref()));
  }

  if let Some(rest) = line.strip_prefix("ss://") {
    let (main_part, frag) = match rest.split_once('#') {
      Some((a, b)) => (a, Some(percent_decode(b))),
      None => (rest, None),
    };
    let (without_q, _) = main_part.split_once('?').unwrap_or((main_part, ""));
    let (creds, host_port) = if let Some((left, right)) = without_q.split_once('@') {
      let decoded = decode_base64_flexible(left).unwrap_or_else(|| percent_decode(left));
      (decoded, right.to_string())
    } else {
      let decoded = decode_base64_flexible(without_q)?;
      let (left, right) = decoded.rsplit_once('@')?;
      (left.to_string(), right.to_string())
    };
    let (method, password) = creds.split_once(':')?;
    let (server, port_str) = host_port.trim_end_matches('/').rsplit_once(':')?;
    let clean_server = server.trim_matches(['[', ']']).to_string();
    let port: u16 = port_str.parse().ok().filter(|p| *p > 0)?;
    let name = frag.unwrap_or_else(|| format!("{clean_server}:{port}"));
    let outbound = json!({
      "type": "shadowsocks",
      "server": clean_server,
      "server_port": port,
      "method": method,
      "password": password,
    });
    return Some(make_node("ss", name, clean_server, port, outbound));
  }

  let parsed = Url::parse(line).ok()?;
  let scheme = parsed.scheme().to_ascii_lowercase();
  let server = parsed.host_str()?.trim_matches(['[', ']']).to_string();
  let port = parsed.port()?;
  let name = parsed
    .fragment()
    .map(percent_decode)
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| format!("{server}:{port}"));
  let q = parse_query_map(&parsed);
  let insecure = q
    .get("insecure")
    .or_else(|| q.get("allowinsecure"))
    .or_else(|| q.get("skip-cert-verify"))
    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
  let sni = q
    .get("sni")
    .or_else(|| q.get("peer"))
    .cloned()
    .filter(|s| !s.is_empty());
  let fp = q.get("fp").cloned().filter(|s| !s.is_empty());
  let alpn: Vec<String> = q
    .get("alpn")
    .map(|v| {
      v.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
    })
    .unwrap_or_default();

  match scheme.as_str() {
    "vless" => {
      let uuid = percent_decode(parsed.username());
      if uuid.is_empty() {
        return None;
      }
      let flow = q.get("flow").cloned().filter(|s| !s.is_empty());
      let sec = q.get("security").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
      let r_pk = q.get("pbk").cloned().filter(|s| !s.is_empty());
      let r_sid = q.get("sid").cloned().filter(|s| !s.is_empty());
      let tls_enabled = sec == "tls" || sec == "reality" || r_pk.is_some();
      let net = q.get("type").map(String::as_str);
      let net_is_xhttp = matches!(
        net.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("xhttp") | Some("splithttp")
      );
      let r_spx = if net_is_xhttp {
        q.get("spx").cloned().filter(|s| !s.is_empty())
      } else {
        None
      };
      let encryption = if net_is_xhttp {
        q.get("encryption").cloned().filter(|s| !s.is_empty())
      } else {
        None
      };
      let tr = if net_is_xhttp {
        Some(build_xhttp_transport_object(
          q.get("path").cloned(),
          q.get("host").cloned(),
          q.get("mode").cloned(),
          parse_extra_json_object(q.get("extra")),
        ))
      } else {
        build_transport_object(
          net,
          q.get("path").cloned(),
          q.get("host").cloned(),
          q.get("servicename").cloned(),
        )
      };
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("vless"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      if let Some(fl) = flow {
        out.insert("flow".to_string(), json!(fl));
      }
      if let Some(enc) = encryption {
        out.insert("encryption".to_string(), json!(enc));
      }
      if let Some(tls) =
        build_tls_object_with_spider_x(tls_enabled, sni, insecure, alpn, fp, r_pk, r_sid, r_spx)
      {
        out.insert("tls".to_string(), tls);
      }
      if let Some(t) = tr {
        out.insert("transport".to_string(), t);
      }
      Some(mark_unsupported_transport(make_node("vless", name, server, port, Value::Object(out)), net))
    }
    "trojan" => {
      let password = percent_decode(parsed.username());
      if password.is_empty() {
        return None;
      }
      let net = q.get("type").map(String::as_str);
      let net_is_xhttp = matches!(
        net.map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        Some("xhttp") | Some("splithttp")
      );
      let tr = if net_is_xhttp {
        Some(build_xhttp_transport_object(
          q.get("path").cloned(),
          q.get("host").cloned(),
          q.get("mode").cloned(),
          parse_extra_json_object(q.get("extra")),
        ))
      } else {
        build_transport_object(
          net,
          q.get("path").cloned(),
          q.get("host").cloned(),
          q.get("servicename").cloned(),
        )
      };
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("trojan"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("password".to_string(), json!(password));
      if let Some(tls) = build_tls_object(true, sni.or_else(|| Some(server.clone())), insecure, alpn, fp, None, None) {
        out.insert("tls".to_string(), tls);
      }
      if let Some(t) = tr {
        out.insert("transport".to_string(), t);
      }
      Some(mark_unsupported_transport(make_node("trojan", name, server, port, Value::Object(out)), net))
    }
    "hysteria2" | "hy2" => {
      let password = percent_decode(parsed.username());
      if password.is_empty() {
        return None;
      }
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("hysteria2"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("password".to_string(), json!(password));
      if let Some(obfs) = q.get("obfs").filter(|s| !s.is_empty()) {
        let mut o = serde_json::Map::new();
        o.insert("type".to_string(), json!(obfs));
        if let Some(pw) = q.get("obfs-password").filter(|s| !s.is_empty()) {
          o.insert("password".to_string(), json!(pw));
        }
        out.insert("obfs".to_string(), Value::Object(o));
      }
      if let Some(tls) = build_tls_object(true, sni.or_else(|| Some(server.clone())), insecure, alpn, None, None, None) {
        out.insert("tls".to_string(), tls);
      }
      Some(make_node("hysteria2", name, server, port, Value::Object(out)))
    }
    "tuic" => {
      let uuid = percent_decode(parsed.username());
      if uuid.is_empty() {
        return None;
      }
      let password = parsed.password().map(percent_decode).unwrap_or_default();
      let cc = q
        .get("congestion_control")
        .or_else(|| q.get("congestion-controller"))
        .cloned()
        .unwrap_or_else(|| "bbr".to_string());
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("tuic"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      if !password.is_empty() {
        out.insert("password".to_string(), json!(password));
      }
      out.insert("congestion_control".to_string(), json!(cc));
      if let Some(tls) = build_tls_object(true, sni.or_else(|| Some(server.clone())), insecure, alpn, None, None, None) {
        out.insert("tls".to_string(), tls);
      }
      Some(make_node("tuic", name, server, port, Value::Object(out)))
    }
    "socks5" | "socks5h" | "socks" => {
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("socks"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("version".to_string(), json!("5"));
      let u = percent_decode(parsed.username());
      if !u.is_empty() {
        out.insert("username".to_string(), json!(u));
      }
      if let Some(p) = parsed.password().map(percent_decode).filter(|s| !s.is_empty()) {
        out.insert("password".to_string(), json!(p));
      }
      Some(make_node("socks5", name, server, port, Value::Object(out)))
    }
    "http" | "https" => {
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("http"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      let u = percent_decode(parsed.username());
      if !u.is_empty() {
        out.insert("username".to_string(), json!(u));
      }
      if let Some(p) = parsed.password().map(percent_decode).filter(|s| !s.is_empty()) {
        out.insert("password".to_string(), json!(p));
      }
      if scheme == "https" {
        if let Some(tls) = build_tls_object(true, sni.or_else(|| Some(server.clone())), insecure, vec![], None, None, None) {
          out.insert("tls".to_string(), tls);
        }
      }
      Some(make_node("http", name, server, port, Value::Object(out)))
    }
    _ => None,
  }
}

fn push_unique_node(
  nodes: &mut Vec<SubscriptionNode>,
  seen_ids: &mut HashSet<String>,
  n: SubscriptionNode,
) {
  if nodes.len() < MAX_PARSED_NODES && seen_ids.insert(n.id.clone()) {
    nodes.push(n);
  }
}

pub fn parse_subscription_content(raw: &str) -> Result<Vec<SubscriptionNode>, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("订阅内容为空".to_string());
  }

  let mut nodes = Vec::new();
  let mut seen_ids = HashSet::new();

  if trimmed.starts_with('{') {
    if let Ok(json_val) = serde_json::from_str::<Value>(trimmed) {
      if let Some(outbounds) = json_val.get("outbounds").and_then(|v| v.as_array()) {
        for ob in outbounds {
          let Some(proto) = ob.get("type").and_then(val_as_str) else {
            continue;
          };
          let lower = proto.to_ascii_lowercase();
          if !matches!(
            lower.as_str(),
            "vmess" | "vless" | "shadowsocks" | "trojan" | "hysteria2" | "tuic" | "socks" | "http"
          ) {
            continue;
          }
          let Some(server) = ob.get("server").and_then(val_as_str) else {
            continue;
          };
          let Some(port) = ob.get("server_port").and_then(val_as_u16).filter(|p| *p > 0) else {
            continue;
          };
          let name = ob
            .get("tag")
            .and_then(val_as_str)
            .unwrap_or_else(|| format!("{server}:{port}"));
          let proto_label = if lower == "shadowsocks" { "ss" } else { lower.as_str() };
          push_unique_node(
            &mut nodes,
            &mut seen_ids,
            make_node(proto_label, name, server, port, ob.clone()),
          );
        }
        if !nodes.is_empty() {
          return Ok(nodes);
        }
      }
    }
  }

  if trimmed.contains("proxies:") {
    if let Ok(yaml_val) = serde_yaml::from_str::<Value>(trimmed) {
      if let Some(proxies) = yaml_val.get("proxies").and_then(|v| v.as_array()) {
        for p in proxies {
          if let Some(node) = convert_clash_proxy_to_node(p) {
            push_unique_node(&mut nodes, &mut seen_ids, node);
          }
        }
        if !nodes.is_empty() {
          return Ok(nodes);
        }
      }
    }
  }

  let candidate_text = if trimmed.contains("://") {
    trimmed.to_string()
  } else {
    decode_base64_flexible(trimmed).unwrap_or_else(|| trimmed.to_string())
  };

  for line in candidate_text.lines() {
    if let Some(node) = parse_uri_line(line) {
      push_unique_node(&mut nodes, &mut seen_ids, node);
    }
  }

  if nodes.is_empty() {
    return Err("未能从订阅内容中解析出支持的节点（支持 Clash YAML / Base64 URI / sing-box JSON）".to_string());
  }
  Ok(nodes)
}

fn format_error_chain(err: &(dyn std::error::Error + 'static)) -> String {
  let mut parts = vec![err.to_string()];
  let mut cur = err.source();
  while let Some(src) = cur {
    let s = src.to_string();
    if !parts.last().is_some_and(|p| p == &s) {
      parts.push(s);
    }
    cur = src.source();
  }
  parts.join(": ")
}

async fn send_subscription_get(
  url: &str,
  accept_invalid_certs: bool,
  no_proxy: bool,
) -> Result<reqwest::Response, reqwest::Error> {
  let mut builder = reqwest::Client::builder()
    .timeout(Duration::from_secs(30))
    .http1_only()
    .no_gzip()
    .no_deflate()
    .danger_accept_invalid_certs(accept_invalid_certs)
    .user_agent("clash-verge/v2.0.0");
  if no_proxy {
    builder = builder.no_proxy();
  }
  let client = builder.build()?;
  client
    .get(url)
    .header(reqwest::header::ACCEPT, "*/*")
    .header(reqwest::header::ACCEPT_ENCODING, "identity")
    .header(reqwest::header::CONNECTION, "close")
    .send()
    .await
}

async fn fetch_via_reqwest(
  url: &str,
  accept_invalid_certs: bool,
  no_proxy: bool,
) -> Result<Vec<SubscriptionNode>, String> {
  let mut resp = send_subscription_get(url, accept_invalid_certs, no_proxy)
    .await
    .map_err(|e| format!("拉取订阅失败: {}", format_error_chain(&e)))?;
  let status = resp.status();
  if !status.is_success() {
    return Err(format!("订阅服务器返回异常状态 HTTP {}", status.as_u16()));
  }
  let mut buf: Vec<u8> = Vec::new();
  let mut read_err: Option<String> = None;
  loop {
    match resp.chunk().await {
      Ok(Some(chunk)) => {
        buf.extend_from_slice(&chunk);
        if buf.len() > 10 * 1024 * 1024 {
          return Err("订阅内容过大（超过 10MB）".to_string());
        }
      }
      Ok(None) => break,
      Err(e) => {
        read_err = Some(format!("读取订阅响应内容失败: {}", format_error_chain(&e)));
        break;
      }
    }
  }
  if buf.is_empty() {
    if let Some(err) = read_err {
      return Err(err);
    }
    return Err("订阅服务器返回空内容".to_string());
  }
  let body = String::from_utf8_lossy(&buf);
  let clean_body = body.strip_prefix('\u{feff}').unwrap_or(&body);
  match parse_subscription_content(clean_body) {
    Ok(nodes) => Ok(nodes),
    Err(parse_err) => Err(read_err.unwrap_or(parse_err)),
  }
}

#[cfg(desktop)]
async fn fetch_via_system_curl(url: &str) -> Result<Vec<SubscriptionNode>, String> {
  let target = url.to_string();
  let out = tokio::task::spawn_blocking(move || {
    let mut cmd = std::process::Command::new("curl");
    cmd
      .args([
        "-sSLk",
        "--compressed",
        "--max-time",
        "25",
        "-A",
        "clash-verge/v2.0.0",
        "--",
        &target,
      ])
      .stdin(std::process::Stdio::null())
      .stdout(std::process::Stdio::piped())
      .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output()
  })
  .await
  .map_err(|e| format!("curl 调用失败: {e}"))?
  .map_err(|e| format!("执行 curl 失败: {e}"))?;

  if !out.status.success() && out.stdout.is_empty() {
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    return Err(if err.is_empty() {
      format!("curl 请求失败 ({})", out.status)
    } else {
      format!("curl 请求失败: {err}")
    });
  }
  let body = String::from_utf8_lossy(&out.stdout);
  let clean_body = body.strip_prefix('\u{feff}').unwrap_or(&body);
  parse_subscription_content(clean_body)
}

pub async fn fetch_subscription_nodes(source: &str) -> Result<Vec<SubscriptionNode>, String> {
  let trimmed = source.trim();
  if trimmed.is_empty() {
    return Err("请输入订阅链接或节点分享内容".to_string());
  }
  if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
    let first_err = match fetch_via_reqwest(trimmed, false, false).await {
      Ok(nodes) => return Ok(nodes),
      Err(err) => err,
    };
    if let Ok(nodes) = fetch_via_reqwest(trimmed, true, false).await {
      return Ok(nodes);
    }
    if let Ok(nodes) = fetch_via_reqwest(trimmed, true, true).await {
      return Ok(nodes);
    }
    #[cfg(desktop)]
    {
      if let Ok(nodes) = fetch_via_system_curl(trimmed).await {
        return Ok(nodes);
      }
    }
    return Err(first_err);
  }
  parse_subscription_content(trimmed)
}

#[cfg_attr(not(desktop), allow(dead_code))]
fn normalize_clash_external_controller(raw: &str) -> Option<String> {
  let clean = raw.trim().trim_matches('"').trim_matches('\'').trim();
  if clean.is_empty() {
    return None;
  }
  let with_scheme = if clean.starts_with("http://") || clean.starts_with("https://") {
    clean.to_string()
  } else if clean.starts_with(':') {
    format!("http://127.0.0.1{clean}")
  } else {
    format!("http://{clean}")
  };
  let mut parsed = Url::parse(&with_scheme).ok()?;
  let host = parsed.host_str()?.to_ascii_lowercase();
  let port = parsed.port_or_known_default()?;
  let normalized_host: String = if matches!(host.as_str(), "0.0.0.0" | "::" | "[::]") {
    "127.0.0.1".to_string()
  } else if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
    parsed.host_str()?.to_string()
  } else {
    return None;
  };
  let _ = parsed.set_scheme("http");
  let _ = parsed.set_host(Some(&normalized_host));
  let _ = parsed.set_port(Some(port));
  Some(parsed.as_str().trim_end_matches('/').to_string())
}

#[cfg_attr(not(desktop), allow(dead_code))]
pub fn validate_loopback_controller_url(raw: &str) -> Result<String, String> {
  let clean = raw.trim();
  if clean.is_empty() {
    return Err("请输入本地 Clash 控制器地址".to_string());
  }
  let candidate = if clean.starts_with("http://") || clean.starts_with("https://") {
    clean.to_string()
  } else if clean.starts_with(':') {
    format!("http://127.0.0.1{clean}")
  } else {
    format!("http://{clean}")
  };
  let parsed = Url::parse(&candidate).map_err(|_| "Clash 控制器地址格式无效".to_string())?;
  if !matches!(parsed.scheme(), "http" | "https") {
    return Err("Clash 控制器仅支持 HTTP/HTTPS 协议".to_string());
  }
  let host = parsed
    .host_str()
    .ok_or_else(|| "Clash 控制器地址缺少主机名".to_string())?
    .to_ascii_lowercase();
  if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
    return Err("出于安全考虑，仅允许连接本机回环 Clash 控制器 (127.0.0.1 / localhost)".to_string());
  }
  let port = parsed
    .port_or_known_default()
    .ok_or_else(|| "Clash 控制器地址缺少端口".to_string())?;
  Ok(format!("{}://{}:{}", parsed.scheme(), host, port))
}

#[cfg_attr(not(desktop), allow(dead_code))]
pub fn parse_clash_controller_config(yaml_str: &str) -> (Option<String>, Option<String>, Option<u16>) {
  let Ok(val) = serde_yaml::from_str::<Value>(yaml_str) else {
    return (None, None, None);
  };
  let controller = val
    .get("external-controller")
    .and_then(val_as_str)
    .and_then(|s| normalize_clash_external_controller(&s));
  let secret = val.get("secret").and_then(val_as_str);
  let proxy_port = val
    .get("mixed-port")
    .and_then(val_as_u16)
    .filter(|p| *p > 0)
    .or_else(|| val.get("port").and_then(val_as_u16).filter(|p| *p > 0))
    .or_else(|| val.get("socks-port").and_then(val_as_u16).filter(|p| *p > 0));
  (controller, secret, proxy_port)
}

#[cfg_attr(not(desktop), allow(dead_code))]
pub fn parse_clash_proxies_payload(
  proxies_json: &Value,
) -> (Vec<ClashControllerGroupInfo>, Vec<ClashControllerNodeInfo>) {
  let mut groups = Vec::new();
  let mut nodes = Vec::new();
  let Some(map) = proxies_json.get("proxies").and_then(|v| v.as_object()) else {
    return (groups, nodes);
  };

  let mut global_group: Option<ClashControllerGroupInfo> = None;
  for (name, item) in map {
    let node_type = item.get("type").and_then(val_as_str).unwrap_or_default();
    let lower_type = node_type.to_ascii_lowercase();
    if matches!(
      lower_type.as_str(),
      "selector" | "urltest" | "fallback" | "loadbalance"
    ) {
      let all = item
        .get("all")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(val_as_str).collect::<Vec<_>>())
        .unwrap_or_default();
      if all.is_empty() {
        continue;
      }
      let now = item.get("now").and_then(val_as_str).unwrap_or_default();
      let info = ClashControllerGroupInfo {
        name: name.clone(),
        group_type: node_type,
        now,
        all,
      };
      if name.eq_ignore_ascii_case("GLOBAL") {
        global_group = Some(info);
      } else {
        groups.push(info);
      }
      continue;
    }

    if matches!(
      name.to_ascii_uppercase().as_str(),
      "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "COMPATIBLE"
    ) || matches!(
      lower_type.as_str(),
      "direct" | "reject" | "rejectdrop" | "pass" | "compatible"
    ) {
      continue;
    }
    let delay_ms = item
      .get("history")
      .filter(|_| item.get("alive").and_then(Value::as_bool) != Some(false))
      .and_then(|v| v.as_array())
      .and_then(|arr| arr.last())
      .and_then(|h| h.get("delay"))
      .and_then(|d| d.as_u64())
      .and_then(|d| if d > 0 { u32::try_from(d).ok() } else { None });
    nodes.push(ClashControllerNodeInfo {
      name: name.clone(),
      node_type,
      delay_ms,
    });
  }

  groups.sort_by(|a, b| {
    let a_sel = a.group_type.eq_ignore_ascii_case("selector");
    let b_sel = b.group_type.eq_ignore_ascii_case("selector");
    b_sel.cmp(&a_sel).then_with(|| a.name.cmp(&b.name))
  });
  if let Some(g) = global_group {
    groups.push(g);
  }
  nodes.sort_by(|a, b| a.name.cmp(&b.name));
  (groups, nodes)
}

#[cfg(desktop)]
fn encode_clash_path_segment(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len());
  for b in raw.as_bytes() {
    if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
      out.push(*b as char);
    } else {
      out.push_str(&format!("%{:02X}", b));
    }
  }
  out
}

#[cfg(desktop)]
fn build_clash_controller_proxy_url(
  mixed_port: Option<u16>,
  proxy_port: Option<u16>,
  socks_port: Option<u16>,
) -> Option<String> {
  if let Some(p) = mixed_port.filter(|p| *p > 0) {
    return Some(format!("http://127.0.0.1:{p}"));
  }
  if let Some(p) = proxy_port.filter(|p| *p > 0) {
    return Some(format!("http://127.0.0.1:{p}"));
  }
  if let Some(p) = socks_port.filter(|p| *p > 0) {
    return Some(format!("socks5://127.0.0.1:{p}"));
  }
  None
}

#[cfg(desktop)]
fn collect_local_clash_search_dirs() -> Vec<(String, std::path::PathBuf)> {
  let mut dirs = Vec::new();
  #[cfg(target_os = "macos")]
  if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
    let app_support = home.join("Library").join("Application Support");
    dirs.push((
      "Clash Verge Rev".to_string(),
      app_support
        .join("io.github.clash-verge-rev.clash-verge-rev")
        .join("profiles"),
    ));
    dirs.push((
      "Clash Verge Rev".to_string(),
      app_support.join("io.github.clash-verge-rev.clash-verge-rev"),
    ));
    dirs.push((
      "Clash Verge".to_string(),
      app_support.join("clash-verge").join("profiles"),
    ));
    dirs.push((
      "Clash Nyanpasu".to_string(),
      app_support.join("clash-nyanpasu").join("profiles"),
    ));
    dirs.push((
      "FlClash".to_string(),
      app_support.join("com.follow.clash").join("profiles"),
    ));
    dirs.push((
      "ClashX".to_string(),
      home.join(".config").join("clashx"),
    ));
    dirs.push((
      "ClashX".to_string(),
      home.join(".config").join("clash"),
    ));
    dirs.push((
      "Mihomo".to_string(),
      home.join(".config").join("mihomo"),
    ));
  }
  #[cfg(target_os = "windows")]
  {
    if let Some(appdata) = std::env::var_os("APPDATA").map(std::path::PathBuf::from) {
      dirs.push((
        "Clash Verge Rev".to_string(),
        appdata
          .join("io.github.clash-verge-rev.clash-verge-rev")
          .join("profiles"),
      ));
      dirs.push((
        "Clash Verge Rev".to_string(),
        appdata.join("io.github.clash-verge-rev.clash-verge-rev"),
      ));
      dirs.push((
        "Clash Verge".to_string(),
        appdata.join("clash-verge").join("profiles"),
      ));
      dirs.push((
        "Clash Nyanpasu".to_string(),
        appdata.join("clash-nyanpasu").join("profiles"),
      ));
      dirs.push((
        "FlClash".to_string(),
        appdata.join("FlClash").join("profiles"),
      ));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) {
      dirs.push(("Clash".to_string(), profile.join(".config").join("clash")));
      dirs.push(("Mihomo".to_string(), profile.join(".config").join("mihomo")));
    }
  }
  #[cfg(all(unix, not(target_os = "macos")))]
  if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
    let cfg = home.join(".config");
    dirs.push(("Clash Verge Rev".to_string(), cfg.join("clash-verge-rev").join("profiles")));
    dirs.push(("Clash Verge".to_string(), cfg.join("clash-verge").join("profiles")));
    dirs.push(("Clash Nyanpasu".to_string(), cfg.join("clash-nyanpasu").join("profiles")));
    dirs.push(("Clash".to_string(), cfg.join("clash")));
    dirs.push(("Mihomo".to_string(), cfg.join("mihomo")));
  }
  dirs
}

#[cfg(any(desktop, test))]
pub(crate) fn parse_clash_verge_profile_index(yaml_content: &str) -> HashMap<String, String> {
  let mut names = HashMap::new();
  let Ok(root) = serde_yaml::from_str::<serde_yaml::Value>(yaml_content) else {
    return names;
  };
  let Some(items) = root.get("items").and_then(|v| v.as_sequence()) else {
    return names;
  };
  for item in items {
    let Some(name) = item
      .get("name")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    else {
      continue;
    };
    if let Some(file_name) = item
      .get("file")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      let lower_file = file_name.to_ascii_lowercase();
      names.insert(lower_file.clone(), name.to_string());
      if let Some(stem) = Path::new(file_name).file_stem().and_then(|s| s.to_str()) {
        names.insert(stem.to_ascii_lowercase(), name.to_string());
      }
    }
    if let Some(uid) = item
      .get("uid")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      names.insert(uid.to_ascii_lowercase(), name.to_string());
    }
  }
  names
}

#[cfg(desktop)]
fn load_clash_verge_profile_names(dir: &Path) -> HashMap<String, String> {
  let mut candidates = vec![dir.join("profiles.yaml"), dir.join("profiles.yml")];
  if let Some(parent) = dir.parent() {
    candidates.push(parent.join("profiles.yaml"));
    candidates.push(parent.join("profiles.yml"));
  }
  for cand in candidates {
    if let Ok(content) = std::fs::read_to_string(&cand) {
      let parsed = parse_clash_verge_profile_index(&content);
      if !parsed.is_empty() {
        return parsed;
      }
    }
  }
  HashMap::new()
}

#[cfg(desktop)]
fn is_clash_runtime_cache_filename(lower_name: &str) -> bool {
  matches!(
    lower_name,
    "clash-verge.yaml" | "clash-verge.yml" | "runtime.yaml" | "runtime.yml"
  )
}

#[cfg(desktop)]
async fn probe_clash_controller(
  client: &reqwest::Client,
  controller_url: &str,
  secret: Option<&str>,
) -> Result<LocalClashControllerInfo, String> {
  let clean_url = validate_loopback_controller_url(controller_url)?;
  let clean_secret = secret.map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string);

  let mut proxies_req = client.get(format!("{clean_url}/proxies"));
  if let Some(sec) = &clean_secret {
    proxies_req = proxies_req.bearer_auth(sec);
  }
  let proxies_resp = proxies_req
    .send()
    .await
    .map_err(|e| format!("无法连接 Clash 控制器 ({clean_url}): {e}"))?;
  if proxies_resp.status() == reqwest::StatusCode::UNAUTHORIZED {
    return Err("Clash 控制器密钥 (Secret) 校验失败".to_string());
  }
  if !proxies_resp.status().is_success() {
    return Err(format!(
      "Clash 控制器返回异常状态 HTTP {}",
      proxies_resp.status().as_u16()
    ));
  }
  let proxies_json: Value = proxies_resp
    .json()
    .await
    .map_err(|e| format!("解析 Clash /proxies 响应失败: {e}"))?;
  let (groups, nodes) = parse_clash_proxies_payload(&proxies_json);

  let mut cfg_req = client.get(format!("{clean_url}/configs"));
  if let Some(sec) = &clean_secret {
    cfg_req = cfg_req.bearer_auth(sec);
  }
  let (mut proxy_port, mut socks_port, mut mixed_port) = (None, None, None);
  if let Ok(cfg_resp) = cfg_req.send().await {
    if cfg_resp.status().is_success() {
      if let Ok(cfg_json) = cfg_resp.json::<Value>().await {
        proxy_port = cfg_json.get("port").and_then(val_as_u16).filter(|p| *p > 0);
        socks_port = cfg_json.get("socks-port").and_then(val_as_u16).filter(|p| *p > 0);
        mixed_port = cfg_json.get("mixed-port").and_then(val_as_u16).filter(|p| *p > 0);
      }
    }
  }
  let proxy_url = build_clash_controller_proxy_url(mixed_port, proxy_port, socks_port);

  Ok(LocalClashControllerInfo {
    controller_url: clean_url,
    secret: clean_secret,
    proxy_port,
    socks_port,
    mixed_port,
    proxy_url,
    groups,
    nodes,
  })
}

pub async fn discover_local_clash_sources(
  controller_url: Option<&str>,
  secret: Option<&str>,
) -> LocalClashDiscoveryResult {
  #[cfg(not(desktop))]
  {
    let _ = (controller_url, secret);
    return LocalClashDiscoveryResult {
      profiles: Vec::new(),
      controller: None,
      scanned_paths: 0,
    };
  }
  #[cfg(desktop)]
  {
    let (profiles, scanned_paths, discovered_controllers) = tokio::task::spawn_blocking(|| {
      let mut raw_profiles: Vec<(LocalClashProfileInfo, bool)> = Vec::new();
      let mut seen_paths: HashSet<String> = HashSet::new();
      let mut discovered_controllers: Vec<(String, Option<String>)> = Vec::new();
      let mut scanned_paths: usize = 0;

      for (source_app, dir) in collect_local_clash_search_dirs() {
        if !dir.is_dir() {
          continue;
        }
        scanned_paths += 1;
        let profile_names = load_clash_verge_profile_names(&dir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
          continue;
        };
        for entry in entries.flatten() {
          let path = entry.path();
          if !path.is_file() {
            continue;
          }
          let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
          };
          if fname.starts_with('.') {
            continue;
          }
          let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
          if !matches!(ext.as_str(), "yaml" | "yml") {
            continue;
          }
          let Ok(meta) = entry.metadata() else {
            continue;
          };
          if meta.len() == 0 || meta.len() > 5 * 1024 * 1024 {
            continue;
          }
          let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
          let canonical_str = canonical.to_string_lossy().to_string();
          if !seen_paths.insert(canonical_str.clone()) {
            continue;
          }
          let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
          };
          let lower_name = fname.to_ascii_lowercase();
          if lower_name == "profiles.yaml" || lower_name == "profiles.yml" {
            continue;
          }
          if matches!(
            lower_name.as_str(),
            "config.yaml" | "config.yml" | "clash-verge.yaml" | "verge.yaml" | "runtime.yaml"
          ) {
            let (ctrl, sec, _) = parse_clash_controller_config(&content);
            if let Some(c) = ctrl {
              discovered_controllers.push((c, sec));
            }
          }
          if content.contains("proxies:") {
            if let Ok(nodes) = parse_subscription_content(&content) {
              if !nodes.is_empty() {
                let modified_ms = meta
                  .modified()
                  .ok()
                  .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                  .map(|d| d.as_millis() as u64)
                  .unwrap_or(0);
                let stem_lower = path
                  .file_stem()
                  .and_then(|s| s.to_str())
                  .unwrap_or(fname)
                  .to_ascii_lowercase();
                let display_name = profile_names
                  .get(&lower_name)
                  .or_else(|| profile_names.get(&stem_lower))
                  .cloned()
                  .unwrap_or_else(|| {
                    path
                      .file_stem()
                      .and_then(|s| s.to_str())
                      .unwrap_or(fname)
                      .to_string()
                  });
                raw_profiles.push((
                  LocalClashProfileInfo {
                    name: display_name,
                    path: canonical_str,
                    source_app: source_app.clone(),
                    node_count: nodes.len(),
                    modified_ms,
                  },
                  is_clash_runtime_cache_filename(&lower_name),
                ));
              }
            }
          }
        }
      }

      let apps_with_dedicated_profiles: HashSet<String> = raw_profiles
        .iter()
        .filter(|(_, is_runtime)| !*is_runtime)
        .map(|(info, _)| info.source_app.clone())
        .collect();
      let mut profiles: Vec<LocalClashProfileInfo> = raw_profiles
        .into_iter()
        .filter(|(info, is_runtime)| !*is_runtime || !apps_with_dedicated_profiles.contains(&info.source_app))
        .map(|(info, _)| info)
        .collect();
      profiles.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then_with(|| a.name.cmp(&b.name)));
      profiles.truncate(20);
      (profiles, scanned_paths, discovered_controllers)
    })
    .await
    .unwrap_or_default();

    let mut candidates: Vec<(String, Option<String>)> = Vec::new();
    let custom_secret = secret.map(str::trim).filter(|s| !s.is_empty()).map(ToString::to_string);
    if let Some(raw_ctrl) = controller_url.map(str::trim).filter(|s| !s.is_empty()) {
      if let Ok(valid) = validate_loopback_controller_url(raw_ctrl) {
        candidates.push((valid, custom_secret.clone()));
      }
    }
    for (url, cfg_sec) in discovered_controllers {
      if !candidates.iter().any(|(u, _)| u == &url) {
        candidates.push((url, custom_secret.clone().or(cfg_sec)));
      }
    }
    for default_url in [
      "http://127.0.0.1:9097",
      "http://127.0.0.1:9090",
      "http://127.0.0.1:59090",
      "http://127.0.0.1:9999",
    ] {
      if !candidates.iter().any(|(u, _)| u == default_url) {
        candidates.push((default_url.to_string(), custom_secret.clone()));
      }
    }

    let mut controller = None;
    if let Ok(client) = reqwest::Client::builder()
      .no_proxy()
      .timeout(Duration::from_millis(650))
      .build()
    {
      for (url, sec) in candidates {
        if let Ok(info) = probe_clash_controller(&client, &url, sec.as_deref()).await {
          controller = Some(info);
          break;
        }
      }
    }

    LocalClashDiscoveryResult {
      profiles,
      controller,
      scanned_paths,
    }
  }
}

pub async fn import_local_clash_file(path: &str) -> Result<Vec<SubscriptionNode>, String> {
  #[cfg(not(desktop))]
  {
    let _ = path;
    Err("当前平台不支持读取本地 Clash 配置文件，请使用订阅链接导入".to_string())
  }
  #[cfg(desktop)]
  {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
      return Err("请提供本地 Clash 配置文件路径".to_string());
    }
    tokio::task::spawn_blocking(move || {
      let pb = std::path::PathBuf::from(&trimmed);
      if !pb.is_file() {
        return Err("指定的本地 Clash 配置文件不存在".to_string());
      }
      let ext = pb
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
      if !matches!(ext.as_str(), "yaml" | "yml" | "txt" | "json") {
        return Err("仅支持读取 .yaml / .yml / .txt / .json 配置文件".to_string());
      }
      let meta = std::fs::metadata(&pb).map_err(|e| format!("读取文件信息失败: {e}"))?;
      if meta.len() > 10 * 1024 * 1024 {
        return Err("配置文件过大（超过 10MB）".to_string());
      }
      let content = std::fs::read_to_string(&pb).map_err(|e| format!("读取配置文件失败: {e}"))?;
      let clean = content.strip_prefix('\u{feff}').unwrap_or(&content);
      parse_subscription_content(clean)
    })
    .await
    .map_err(|e| format!("解析本地文件任务失败: {e}"))?
  }
}

pub async fn select_clash_controller_proxy(
  controller_url: &str,
  secret: Option<&str>,
  group_name: &str,
  proxy_name: &str,
) -> Result<LocalClashControllerInfo, String> {
  #[cfg(not(desktop))]
  {
    let _ = (controller_url, secret, group_name, proxy_name);
    Err("当前平台不支持连接本地 Clash 控制器".to_string())
  }
  #[cfg(desktop)]
  {
    let clean_url = validate_loopback_controller_url(controller_url)?;
    let clean_group = group_name.trim();
    let clean_proxy = proxy_name.trim();
    if clean_group.is_empty() || clean_proxy.is_empty() {
      return Err("Clash 策略组或节点名称不能为空".to_string());
    }
    let client = reqwest::Client::builder()
      .no_proxy()
      .timeout(Duration::from_secs(3))
      .build()
      .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;
    let encoded_group = encode_clash_path_segment(clean_group);
    let mut req = client
      .put(format!("{clean_url}/proxies/{encoded_group}"))
      .json(&json!({ "name": clean_proxy }));
    if let Some(sec) = secret.map(str::trim).filter(|s| !s.is_empty()) {
      req = req.bearer_auth(sec);
    }
    let resp = req
      .send()
      .await
      .map_err(|e| format!("切换 Clash 节点请求失败: {e}"))?;
    if !resp.status().is_success() {
      return Err(format!(
        "Clash 控制器拒绝切换节点 (HTTP {})",
        resp.status().as_u16()
      ));
    }
    probe_clash_controller(&client, &clean_url, secret).await
  }
}

#[cfg(any(desktop, test))]
fn is_virtual_tun_iface(name: &str) -> bool {
  let low = name.trim().to_ascii_lowercase();
  if low.is_empty() {
    return true;
  }
  const PREFIXES: &[&str] = &[
    "utun",
    "tun",
    "tap",
    "ppp",
    "ipsec",
    "feth",
    "bridge",
    "gif",
    "stf",
    "wg",
    "tailscale",
    "zt",
    "lo",
  ];
  if PREFIXES.iter().any(|p| low.starts_with(p)) {
    return true;
  }
  const KEYWORDS: &[&str] = &[
    "wintun",
    "clash",
    "mihomo",
    "sing-box",
    "shadowrocket",
    "wireguard",
    "tailscale",
    "zerotier",
    "vpn",
    "nekoray",
    "v2ray",
    "tap-windows",
    "virtual",
    "loopback",
    "singbox",
    "flclash",
    "tunnel",
  ];
  KEYWORDS.iter().any(|k| low.contains(k))
}

#[cfg(any(desktop, test))]
fn is_broad_ipv4_split_prefix(dest: &str) -> bool {
  let Some((net, mask)) = dest.split_once('/') else {
    return false;
  };
  let Ok(prefix_len) = mask.parse::<u8>() else {
    return false;
  };
  if !matches!(prefix_len, 1..=3) {
    return false;
  }
  let parts: Vec<&str> = net.split('.').collect();
  (1..=4).contains(&parts.len()) && parts.iter().all(|p| p.parse::<u8>().is_ok())
}

#[cfg(any(all(desktop, target_os = "macos"), test))]
pub fn parse_macos_bypass_interface(netstat_output: &str) -> Option<String> {
  let mut default_routes: Vec<(&str, &str)> = Vec::new();
  let mut has_tun_split_route = false;
  for line in netstat_output.lines() {
    if line.trim_start().starts_with("Internet6:") {
      break;
    }
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() >= 4 && cols[0] == "default" {
      default_routes.push((cols[1], cols[3]));
    } else if cols.len() >= 4 && is_broad_ipv4_split_prefix(cols[0]) {
      let flags = cols[2];
      let iface = cols[3];
      if flags.contains('U')
        && !flags.contains('I')
        && !flags.contains('R')
        && !flags.contains('B')
        && is_virtual_tun_iface(iface)
      {
        has_tun_split_route = true;
      }
    }
  }
  let primary_is_tun = default_routes
    .first()
    .is_some_and(|(_, iface)| is_virtual_tun_iface(iface));
  if !primary_is_tun && !has_tun_split_route {
    return None;
  }
  for (gw, iface) in default_routes {
    if is_virtual_tun_iface(iface) {
      continue;
    }
    if let Ok(ip) = gw.parse::<std::net::Ipv4Addr>() {
      if !ip.is_unspecified() {
        return Some(iface.to_string());
      }
    }
  }
  None
}

#[cfg(any(all(desktop, target_os = "windows"), test))]
pub fn parse_windows_bypass_interface(json_output: &str) -> Option<String> {
  let trimmed = json_output.trim().trim_start_matches('\u{feff}');
  if trimmed.is_empty() {
    return None;
  }
  let val: Value = serde_json::from_str(trimmed).ok()?;
  let items: Vec<&Value> = match &val {
    Value::Array(arr) => arr.iter().collect(),
    Value::Object(_) => vec![&val],
    _ => return None,
  };
  let is_virtual_item = |item: &Value| -> bool {
    let name = item.get("Name").and_then(|v| v.as_str()).unwrap_or("");
    let desc = item.get("Desc").and_then(|v| v.as_str()).unwrap_or("");
    let is_virt = item.get("Virtual").and_then(|v| v.as_bool()).unwrap_or(false);
    is_virt || is_virtual_tun_iface(name) || is_virtual_tun_iface(desc)
  };
  fn win_prefix_of(item: &Value) -> &str {
    item
      .get("Prefix")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .unwrap_or("0.0.0.0/0")
  }
  let is_default = |item: &Value| -> bool {
    let p = win_prefix_of(item);
    p.is_empty() || p == "0.0.0.0/0"
  };
  let default_items: Vec<&Value> = items.iter().copied().filter(|item| is_default(item)).collect();
  let primary_default_is_tun = default_items
    .first()
    .is_some_and(|item| is_virtual_item(item));
  let has_tun_split = items.iter().any(|item| {
    !is_default(item) && is_broad_ipv4_split_prefix(win_prefix_of(item)) && is_virtual_item(item)
  });
  if !primary_default_is_tun && !has_tun_split {
    return None;
  }
  for item in default_items {
    if is_virtual_item(item) {
      continue;
    }
    let name = item.get("Name").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
    let gw = item.get("Gw").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
    if name.is_empty() || name.contains('\u{FFFD}') {
      continue;
    }
    if let Ok(ip) = gw.parse::<std::net::Ipv4Addr>() {
      if !ip.is_unspecified() {
        return Some(name.to_string());
      }
    }
  }
  None
}

#[cfg(any(desktop, test))]
const BYPASS_DNS_SERVERS: [&str; 2] = ["223.5.5.5", "119.29.29.29"];

#[cfg(any(desktop, test))]
fn build_bypass_dns_block() -> Value {
  json!({
    "servers": [
      { "tag": "direct_dns", "address": BYPASS_DNS_SERVERS[0], "detour": "direct_bypass" },
      { "tag": "direct_dns_2", "address": BYPASS_DNS_SERVERS[1], "detour": "direct_bypass" }
    ],
    "final": "direct_dns",
    "strategy": "ipv4_only"
  })
}

#[derive(Debug, Clone)]
#[cfg_attr(not(desktop), allow(dead_code))]
pub struct RelayOutboundSpec {
  pub outbound: Value,
  pub bypass_tun: bool,
  pub label: String,
}

#[derive(Debug, Clone)]
#[cfg_attr(not(desktop), allow(dead_code))]
pub struct ChainedAccountSpec {
  pub account_uuid: String,
  pub landing_url: String,
}

pub fn build_manual_proxy_outbound(
  raw_url: &str,
  tag: &str,
  detour: Option<&str>,
  bind_interface: Option<&str>,
) -> Result<Value, String> {
  let parsed = crate::platform::parse_account_proxy(raw_url)?
    .ok_or_else(|| "代理地址不能为空".to_string())?;
  let server = parsed
    .host_str()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "代理地址缺少主机名".to_string())?
    .trim_matches(['[', ']'])
    .to_string();
  let port = parsed
    .port_or_known_default()
    .ok_or_else(|| "代理地址缺少端口".to_string())?;

  let mut out = serde_json::Map::new();
  out.insert("tag".to_string(), json!(tag));
  out.insert("server".to_string(), json!(server));
  out.insert("server_port".to_string(), json!(port));

  match parsed.scheme().to_ascii_lowercase().as_str() {
    "http" => {
      out.insert("type".to_string(), json!("http"));
    }
    "https" => {
      out.insert("type".to_string(), json!("http"));
      out.insert("tls".to_string(), json!({ "enabled": true }));
    }
    "socks" | "socks5" | "socks5h" => {
      out.insert("type".to_string(), json!("socks"));
      out.insert("version".to_string(), json!("5"));
    }
    other => return Err(format!("不支持的链式代理协议: {other}")),
  }

  let user = percent_decode(parsed.username());
  if !user.is_empty() {
    out.insert("username".to_string(), json!(user));
  }
  if let Some(pass_raw) = parsed.password() {
    let pass = percent_decode(pass_raw);
    if !pass.is_empty() {
      out.insert("password".to_string(), json!(pass));
    }
  }

  if let Some(d) = detour.map(str::trim).filter(|s| !s.is_empty()) {
    out.insert("detour".to_string(), json!(d));
  } else if let Some(iface) = bind_interface.map(str::trim).filter(|s| !s.is_empty()) {
    out.insert("bind_interface".to_string(), json!(iface));
  }

  Ok(Value::Object(out))
}

pub fn resolve_relay_outbound(
  relay: &crate::storage::RelayProxyConfig,
  pools: &[ProxyPool],
) -> Option<RelayOutboundSpec> {
  if !relay.enabled {
    return None;
  }
  if let Some(pid) = relay.pool_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
    let pool = pools.iter().find(|p| p.id == pid)?;
    let bypass = relay.bypass_tun && pool.bypass_tun;
    let pref = relay.node_id.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(pref_id) = pref {
      if let Some(node) = pool.subscription_nodes.iter().find(|n| is_runnable_node(n) && n.id == pref_id) {
        return Some(RelayOutboundSpec {
          outbound: node.outbound.clone(),
          bypass_tun: bypass,
          label: format!("{} / {}", pool.name, node.name),
        });
      }
      if let Some(manual_raw) = pref_id.strip_prefix("manual:") {
        if pool.proxies.iter().any(|p| p == manual_raw) {
          if let Ok(ob) = build_manual_proxy_outbound(manual_raw, "out_relay", None, None) {
            let safe_manual = crate::session_manager::sanitize_proxy_display(manual_raw);
            return Some(RelayOutboundSpec {
              outbound: ob,
              bypass_tun: bypass,
              label: format!("{} / {}", pool.name, safe_manual),
            });
          }
        }
      }
      return None;
    }

    if let Some(node) = pool.subscription_nodes.iter().find(|n| is_runnable_node(n)) {
      return Some(RelayOutboundSpec {
        outbound: node.outbound.clone(),
        bypass_tun: bypass,
        label: format!("{} / {}", pool.name, node.name),
      });
    }
    if let Some(first_proxy) = pool.proxies.first() {
      if let Ok(ob) = build_manual_proxy_outbound(first_proxy, "out_relay", None, None) {
        let safe_first = crate::session_manager::sanitize_proxy_display(first_proxy);
        return Some(RelayOutboundSpec {
          outbound: ob,
          bypass_tun: bypass,
          label: format!("{} / {}", pool.name, safe_first),
        });
      }
    }
    return None;
  }

  let manual = relay
    .manual_url
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())?;
  let ob = build_manual_proxy_outbound(manual, "out_relay", None, None).ok()?;
  Some(RelayOutboundSpec {
    outbound: ob,
    bypass_tun: relay.bypass_tun,
    label: crate::session_manager::sanitize_proxy_display(manual),
  })
}

#[cfg(any(desktop, test))]
#[allow(dead_code)]
pub fn build_singbox_config(
  entries: &[(u16, &SubscriptionNode, bool)],
  bypass_iface: Option<&str>,
) -> Value {
  build_singbox_config_full(entries, None, None, &[], bypass_iface)
}

#[cfg(any(desktop, test))]
pub fn build_singbox_config_full(
  entries: &[(u16, &SubscriptionNode, bool)],
  relay: Option<&RelayOutboundSpec>,
  relay_port: Option<u16>,
  chained: &[(u16, &ChainedAccountSpec)],
  bypass_iface: Option<&str>,
) -> Value {
  let mut inbounds = Vec::with_capacity(entries.len() + chained.len() + 1);
  let mut outbounds = Vec::with_capacity(entries.len() + chained.len() + 3);
  let mut rules = Vec::with_capacity(entries.len() + chained.len() + 1);
  let mut any_bypass = false;

  for (idx, (port, node, bypass_tun)) in entries.iter().enumerate() {
    let in_tag = format!("in_{idx}");
    let out_tag = format!("out_{idx}");
    inbounds.push(json!({
      "type": "mixed",
      "tag": in_tag,
      "listen": "127.0.0.1",
      "listen_port": port,
    }));
    let mut ob = match node.outbound.clone() {
      Value::Object(map) => map,
      _ => serde_json::Map::new(),
    };
    ob.insert("tag".to_string(), json!(out_tag));
    if *bypass_tun {
      if let Some(iface) = bypass_iface {
        ob.insert("bind_interface".to_string(), json!(iface));
        any_bypass = true;
      }
    }
    outbounds.push(Value::Object(ob));
    rules.push(json!({
      "inbound": [in_tag],
      "outbound": out_tag,
    }));
  }

  if let Some(relay_spec) = relay {
    let mut ob = match relay_spec.outbound.clone() {
      Value::Object(map) => map,
      _ => serde_json::Map::new(),
    };
    ob.insert("tag".to_string(), json!("out_relay"));
    ob.remove("detour");
    if relay_spec.bypass_tun {
      if let Some(iface) = bypass_iface {
        ob.insert("bind_interface".to_string(), json!(iface));
        any_bypass = true;
      }
    }
    outbounds.push(Value::Object(ob));

    if let Some(rp) = relay_port {
      inbounds.push(json!({
        "type": "mixed",
        "tag": "in_relay",
        "listen": "127.0.0.1",
        "listen_port": rp,
      }));
      rules.push(json!({
        "inbound": ["in_relay"],
        "outbound": "out_relay",
      }));
    }

    for (idx, (port, spec)) in chained.iter().enumerate() {
      let in_tag = format!("in_chain_{idx}");
      let out_tag = format!("out_chain_{idx}");
      if let Ok(ob_val) = build_manual_proxy_outbound(&spec.landing_url, &out_tag, Some("out_relay"), None) {
        inbounds.push(json!({
          "type": "mixed",
          "tag": in_tag,
          "listen": "127.0.0.1",
          "listen_port": port,
        }));
        outbounds.push(ob_val);
        rules.push(json!({
          "inbound": [in_tag],
          "outbound": out_tag,
        }));
      }
    }
  }

  outbounds.push(json!({
    "type": "direct",
    "tag": "direct",
  }));
  if any_bypass {
    if let Some(iface) = bypass_iface {
      outbounds.push(json!({
        "type": "direct",
        "tag": "direct_bypass",
        "bind_interface": iface,
      }));
    }
  }

  let mut root = json!({
    "log": { "level": "error" },
    "inbounds": inbounds,
    "outbounds": outbounds,
    "route": {
      "rules": rules,
      "final": "direct",
    }
  });
  if any_bypass && bypass_iface.is_some() {
    if let Some(obj) = root.as_object_mut() {
      obj.insert("dns".to_string(), build_bypass_dns_block());
    }
  }
  root
}

#[cfg(any(desktop, test))]
pub fn build_singbox_test_config(
  nodes: &[&SubscriptionNode],
  clash_api_port: u16,
  bypass_iface: Option<&str>,
) -> Value {
  let mut outbounds = Vec::with_capacity(nodes.len() + 2);
  for (idx, node) in nodes.iter().enumerate() {
    let out_tag = format!("out_{idx}");
    let mut ob = match node.outbound.clone() {
      Value::Object(map) => map,
      _ => serde_json::Map::new(),
    };
    ob.insert("tag".to_string(), json!(out_tag));
    if let Some(iface) = bypass_iface {
      ob.insert("bind_interface".to_string(), json!(iface));
    }
    outbounds.push(Value::Object(ob));
  }
  outbounds.push(json!({
    "type": "direct",
    "tag": "direct",
  }));
  if let Some(iface) = bypass_iface {
    outbounds.push(json!({
      "type": "direct",
      "tag": "direct_bypass",
      "bind_interface": iface,
    }));
  }

  let route = match bypass_iface {
    Some(iface) => json!({
      "default_interface": iface,
      "final": "direct",
    }),
    None => json!({
      "final": "direct",
    }),
  };

  let mut root = json!({
    "log": { "level": "error" },
    "inbounds": [],
    "outbounds": outbounds,
    "route": route,
    "experimental": {
      "clash_api": {
        "external_controller": format!("127.0.0.1:{clash_api_port}"),
      }
    }
  });
  if bypass_iface.is_some() {
    if let Some(obj) = root.as_object_mut() {
      obj.insert("dns".to_string(), build_bypass_dns_block());
    }
  }
  root
}

#[cfg(any(desktop, test))]
pub fn build_xray_outbound(
  raw_outbound: &Value,
  tag: &str,
  bypass_iface: Option<&str>,
) -> Result<Value, String> {
  let obj = raw_outbound
    .as_object()
    .ok_or_else(|| "无效的 Xray 节点出站配置".to_string())?;
  let proto = obj
    .get("type")
    .and_then(Value::as_str)
    .ok_or_else(|| "Xray 节点缺少协议类型".to_string())?
    .to_ascii_lowercase();
  let server = obj
    .get("server")
    .and_then(Value::as_str)
    .ok_or_else(|| "Xray 节点缺少服务器地址".to_string())?;
  let port = obj
    .get("server_port")
    .and_then(Value::as_u64)
    .filter(|p| *p > 0 && *p <= 65535)
    .ok_or_else(|| "Xray 节点缺少有效端口".to_string())?;

  let settings = match proto.as_str() {
    "vless" => {
      let uuid = obj
        .get("uuid")
        .and_then(Value::as_str)
        .ok_or_else(|| "VLESS XHTTP 节点缺少 uuid".to_string())?;
      let enc = obj
        .get("encryption")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("none");
      let mut user = serde_json::Map::new();
      user.insert("id".to_string(), json!(uuid));
      user.insert("encryption".to_string(), json!(enc));
      if let Some(flow) = obj
        .get("flow")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
      {
        user.insert("flow".to_string(), json!(flow));
      }
      json!({
        "vnext": [{
          "address": server,
          "port": port,
          "users": [Value::Object(user)]
        }]
      })
    }
    "vmess" => {
      let uuid = obj
        .get("uuid")
        .and_then(Value::as_str)
        .ok_or_else(|| "VMess XHTTP 节点缺少 uuid".to_string())?;
      let security = obj
        .get("security")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("auto");
      json!({
        "vnext": [{
          "address": server,
          "port": port,
          "users": [{
            "id": uuid,
            "security": security
          }]
        }]
      })
    }
    "trojan" => {
      let password = obj
        .get("password")
        .and_then(Value::as_str)
        .ok_or_else(|| "Trojan XHTTP 节点缺少密码".to_string())?;
      json!({
        "servers": [{
          "address": server,
          "port": port,
          "password": password
        }]
      })
    }
    other => return Err(format!("Xray-core 暂不支持 {other} XHTTP 节点")),
  };

  let tr = obj.get("transport");
  let mut xhttp_settings = serde_json::Map::new();
  let path = tr
    .and_then(|t| t.get("path"))
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("/");
  xhttp_settings.insert("path".to_string(), json!(path));
  if let Some(host) = tr
    .and_then(|t| t.get("host"))
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
  {
    xhttp_settings.insert("host".to_string(), json!(host));
  }
  if let Some(mode) = tr
    .and_then(|t| t.get("mode"))
    .and_then(Value::as_str)
    .map(str::trim)
    .filter(|s| !s.is_empty())
  {
    xhttp_settings.insert("mode".to_string(), json!(mode));
  }
  if let Some(extra) = tr
    .and_then(|t| t.get("extra"))
    .and_then(Value::as_object)
    .filter(|m| !m.is_empty())
  {
    xhttp_settings.insert("extra".to_string(), Value::Object(extra.clone()));
  }

  let mut stream = serde_json::Map::new();
  stream.insert("network".to_string(), json!("xhttp"));
  stream.insert("xhttpSettings".to_string(), Value::Object(xhttp_settings));

  if let Some(tls) = obj.get("tls").filter(|t| t.get("enabled").and_then(Value::as_bool) == Some(true)) {
    let utls_fp = tls
      .get("utls")
      .and_then(|u| u.get("fingerprint"))
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty());
    let sni = tls
      .get("server_name")
      .and_then(Value::as_str)
      .map(str::trim)
      .filter(|s| !s.is_empty());

    if let Some(reality) = tls
      .get("reality")
      .filter(|r| r.get("enabled").and_then(Value::as_bool) == Some(true))
    {
      let pk = reality
        .get("public_key")
        .and_then(Value::as_str)
        .unwrap_or_default();
      let sid = reality
        .get("short_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
      let spx = reality
        .get("spider_x")
        .and_then(Value::as_str)
        .unwrap_or_default();
      stream.insert("security".to_string(), json!("reality"));
      stream.insert(
        "realitySettings".to_string(),
        json!({
          "serverName": sni.unwrap_or(""),
          "fingerprint": utls_fp.unwrap_or("chrome"),
          "publicKey": pk,
          "shortId": sid,
          "spiderX": spx
        }),
      );
    } else {
      let mut tls_settings = serde_json::Map::new();
      if let Some(sn) = sni {
        tls_settings.insert("serverName".to_string(), json!(sn));
      }
      if tls.get("insecure").and_then(Value::as_bool) == Some(true) {
        tls_settings.insert("allowInsecure".to_string(), json!(true));
      }
      if let Some(alpn) = tls.get("alpn").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        tls_settings.insert("alpn".to_string(), Value::Array(alpn.clone()));
      }
      if let Some(fp) = utls_fp {
        tls_settings.insert("fingerprint".to_string(), json!(fp));
      }
      stream.insert("security".to_string(), json!("tls"));
      stream.insert("tlsSettings".to_string(), Value::Object(tls_settings));
    }
  } else {
    stream.insert("security".to_string(), json!("none"));
  }

  if let Some(iface) = bypass_iface.map(str::trim).filter(|s| !s.is_empty()) {
    stream.insert(
      "sockopt".to_string(),
      json!({
        "interface": iface,
        "domainStrategy": "UseIPv4"
      }),
    );
  }

  Ok(json!({
    "tag": tag,
    "protocol": proto,
    "settings": settings,
    "streamSettings": Value::Object(stream)
  }))
}

#[cfg(any(desktop, test))]
pub fn build_xray_config_full(
  entries: &[(u16, &SubscriptionNode, bool)],
  relay: Option<(&RelayOutboundSpec, u16)>,
  bypass_iface: Option<&str>,
) -> Result<Value, String> {
  let mut inbounds = Vec::with_capacity(entries.len() + 1);
  let mut outbounds = Vec::with_capacity(entries.len() + 3);
  let mut rules = Vec::with_capacity(entries.len() + 2);
  let mut any_bypass = false;

  for (idx, (port, node, bypass_tun)) in entries.iter().enumerate() {
    let in_tag = format!("in_{idx}");
    let out_tag = format!("out_{idx}");
    let iface = if *bypass_tun {
      bypass_iface.inspect(|_| {
        any_bypass = true;
      })
    } else {
      None
    };
    let ob = build_xray_outbound(&node.outbound, &out_tag, iface)?;
    inbounds.push(json!({
      "tag": in_tag,
      "listen": "127.0.0.1",
      "port": port,
      "protocol": "http",
      "settings": { "allowTransparent": false }
    }));
    outbounds.push(ob);
    rules.push(json!({
      "type": "field",
      "inboundTag": [in_tag],
      "outboundTag": out_tag
    }));
  }

  if let Some((relay_spec, relay_port)) = relay {
    let iface = if relay_spec.bypass_tun {
      bypass_iface.inspect(|_| {
        any_bypass = true;
      })
    } else {
      None
    };
    let ob = build_xray_outbound(&relay_spec.outbound, "out_relay", iface)?;
    inbounds.push(json!({
      "tag": "in_relay",
      "listen": "127.0.0.1",
      "port": relay_port,
      "protocol": "http",
      "settings": { "allowTransparent": false }
    }));
    outbounds.push(ob);
    rules.push(json!({
      "type": "field",
      "inboundTag": ["in_relay"],
      "outboundTag": "out_relay"
    }));
  }

  outbounds.push(json!({
    "tag": "direct",
    "protocol": "freedom"
  }));
  if any_bypass {
    if let Some(iface) = bypass_iface {
      outbounds.push(json!({
        "tag": "direct_bypass",
        "protocol": "freedom",
        "streamSettings": { "sockopt": { "interface": iface } }
      }));
      rules.push(json!({
        "type": "field",
        "inboundTag": ["dns_out"],
        "outboundTag": "direct_bypass"
      }));
    }
  }

  let mut root = json!({
    "log": { "loglevel": "error" },
    "inbounds": inbounds,
    "outbounds": outbounds,
    "routing": { "rules": rules }
  });
  if any_bypass && bypass_iface.is_some() {
    if let Some(obj) = root.as_object_mut() {
      obj.insert(
        "dns".to_string(),
        json!({
          "servers": [
            { "address": BYPASS_DNS_SERVERS[0], "port": 53 },
            { "address": BYPASS_DNS_SERVERS[1], "port": 53 }
          ],
          "queryStrategy": "UseIPv4",
          "tag": "dns_out"
        }),
      );
    }
  }
  Ok(root)
}

/// 给仍需 sing-box 的节点分配独立入口，让统一测速经由对应的实际出站。
pub fn add_rtt_test_inbounds(cfg: &mut Value, inbound_ports: &[u16]) {
  let inbounds: Vec<Value> = inbound_ports
    .iter()
    .enumerate()
    .map(|(idx, port)| {
      json!({
        "type": "mixed",
        "tag": format!("in_{idx}"),
        "listen": "127.0.0.1",
        "listen_port": port,
      })
    })
    .collect();
  let rules: Vec<Value> = (0..inbound_ports.len())
    .map(|idx| json!({ "inbound": [format!("in_{idx}")], "outbound": format!("out_{idx}") }))
    .collect();
  if let Some(root) = cfg.as_object_mut() {
    root.insert("inbounds".to_string(), Value::Array(inbounds));
    if let Some(route) = root.get_mut("route").and_then(Value::as_object_mut) {
      route.insert("rules".to_string(), Value::Array(rules));
    }
  }
}

#[cfg(desktop)]
pub(crate) mod mihomo_delay;
#[cfg(desktop)]
mod mihomo_config;
#[cfg(desktop)]
mod mihomo_runtime;

const RTT_TEST_TARGETS: &[(&str, &str)] = &[
  ("https://www.gstatic.com", "/generate_204"),
  ("https://cp.cloudflare.com", "/generate_204"),
];

fn is_usable_rtt_status(status: u16) -> bool {
  status == 204
}

fn is_target_access_restriction_status(status: u16) -> bool {
  matches!(status, 403 | 429 | 451)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TunnelRttProbeResult {
  pub latency_ms: u64,
  pub target_blocked: bool,
  pub target_status: Option<u16>,
}

#[derive(Debug)]
enum RttProbeError {
  TargetBlocked { status: u16, latency_ms: u64 },
  Message(String),
}

impl From<String> for RttProbeError {
  fn from(value: String) -> Self {
    Self::Message(value)
  }
}

/// Fallback when the packaged delay engine cannot be started.
pub(crate) async fn measure_tunnel_rtt_with_status(
  proxy_port: u16,
  total_timeout: Duration,
) -> Result<TunnelRttProbeResult, String> {
  measure_tunnel_rtt_with_targets(proxy_port, total_timeout, RTT_TEST_TARGETS).await
}

async fn measure_tunnel_rtt_with_targets(
  proxy_port: u16,
  total_timeout: Duration,
  targets: &[(&str, &str)],
) -> Result<TunnelRttProbeResult, String> {
  // HTTPS probes must go through the selected node, even when system networking works.
  let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{proxy_port}"))
    .map_err(|e| format!("测速代理地址无效: {e}"))?;
  let client = reqwest::Client::builder()
    .proxy(proxy)
    .redirect(reqwest::redirect::Policy::none())
    .connect_timeout(total_timeout)
    .timeout(total_timeout)
    .pool_max_idle_per_host(1)
    .user_agent("AgentMe proxy health check")
    .build()
    .map_err(|e| format!("初始化测速客户端失败: {e}"))?;

  async fn probe_target(
    client: &reqwest::Client,
    host: &str,
    path: &str,
  ) -> Result<u64, RttProbeError> {
    let target = format!("{host}{path}");
    let (status, latency_ms) = crate::platform::measure_204_delay(client, &target).await
      .map_err(|err| {
        if err.is_timeout() {
          "节点连接超时".to_string()
        } else {
          "节点不可用：连接被服务器中断或拒绝".to_string()
        }
      })?;
    if is_target_access_restriction_status(status) {
      return Err(RttProbeError::TargetBlocked {
        status,
        latency_ms,
      });
    }
    if !is_usable_rtt_status(status) {
      return Err(RttProbeError::Message(format!(
        "节点不可用：测试站点返回 HTTP {status}"
      )));
    }

    Ok(latency_ms)
  }

  let probe = async move {
    let mut first_error = None;
    let mut blocked_results = Vec::with_capacity(targets.len());
    let per_target_timeout = total_timeout
      .checked_div(targets.len() as u32)
      .unwrap_or(total_timeout);
    for (host, path) in targets {
      match tokio::time::timeout(per_target_timeout, probe_target(&client, host, path)).await {
        Ok(Ok(ms)) => {
          return Ok(TunnelRttProbeResult {
            latency_ms: ms,
            target_blocked: false,
            target_status: None,
          });
        }
        Ok(Err(RttProbeError::TargetBlocked { status, latency_ms })) => {
          blocked_results.push((status, latency_ms));
          if first_error.is_none() {
            first_error = Some(format!("目标站受限：测试站点返回 HTTP {status}"));
          }
        }
        Ok(Err(RttProbeError::Message(err))) => {
          if first_error.is_none() {
            first_error = Some(err);
          }
        }
        Err(_) => {
          if first_error.is_none() {
            first_error = Some("节点连接超时".to_string());
          }
        }
      }
    }
    if blocked_results.len() == targets.len() {
      let (status, latency_ms) = blocked_results
        .into_iter()
        .min_by_key(|(_, ms)| *ms)
        .unwrap_or((403, 1));
      return Ok(TunnelRttProbeResult {
        latency_ms,
        target_blocked: true,
        target_status: Some(status),
      });
    }
    Err(first_error.unwrap_or_else(|| "节点不可用：没有可用的测试站点".to_string()))
  };
  tokio::time::timeout(total_timeout, probe)
    .await
    .map_err(|_| "节点连接超时".to_string())?
}

pub fn collect_active_pool_nodes_prioritized<'a>(
  pool: &'a ProxyPool,
  pinned_ids: &HashSet<&str>,
) -> Vec<&'a SubscriptionNode> {
  let mut chosen = Vec::with_capacity(MAX_ACTIVE_NODES_PER_POOL);
  let mut seen = HashSet::new();
  for node in pool.subscription_nodes.iter().filter(|n| is_runnable_node(n)) {
    if pinned_ids.contains(node.id.as_str()) && seen.insert(node.id.as_str()) {
      chosen.push(node);
      if chosen.len() >= MAX_ACTIVE_NODES_PER_POOL {
        return chosen;
      }
    }
  }
  for node in pool.subscription_nodes.iter().filter(|n| is_runnable_node(n)) {
    if seen.insert(node.id.as_str()) {
      chosen.push(node);
      if chosen.len() >= MAX_ACTIVE_NODES_PER_POOL {
        break;
      }
    }
  }
  chosen
}

#[allow(dead_code)]
pub fn collect_active_pool_nodes(pool: &ProxyPool) -> Vec<&SubscriptionNode> {
  collect_active_pool_nodes_prioritized(pool, &HashSet::new())
}

#[derive(Debug, Clone)]
pub struct PoolLocalNode {
  pub node_id: String,
  pub name: String,
  pub url: Url,
}

#[cfg(any(desktop, test))]
fn wait_port_ready_backoff_ms(attempt: usize) -> u64 {
  match attempt {
    0..=5 => 25,
    6..=11 => 50,
    _ => 100,
  }
}

#[cfg(desktop)]
mod desktop_runtime {
  use super::*;
  use std::collections::HashMap;
  use std::path::PathBuf;
  use std::process::{Child, Command, Stdio};
  use std::sync::{Mutex, OnceLock};
  use tauri::{AppHandle, Manager};

  struct ManagedChild {
    config_hash: String,
    child: Child,
    pool_nodes: Vec<(String, PoolLocalNode)>,
    relay_url: Option<Url>,
    chained_urls: HashMap<String, Url>,
  }

  static CHILD_STATE: OnceLock<Mutex<Option<ManagedChild>>> = OnceLock::new();
  static XRAY_CHILD_STATE: OnceLock<Mutex<Option<ManagedChild>>> = OnceLock::new();
  static TEMP_CHILD_PIDS: OnceLock<Mutex<HashMap<u64, u32>>> = OnceLock::new();
  static NEXT_TEMP_CHILD_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

  fn kill_pid(pid: u32) {
    #[cfg(target_os = "windows")]
    {
      use std::os::windows::process::CommandExt;
      let _ = Command::new("taskkill")
        .creation_flags(0x0800_0000)
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    }
    #[cfg(unix)]
    {
      let _ = Command::new("kill")
        .args(["-9", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    }
  }

  pub(super) struct TempSidecarGuard {
    id: u64,
    child: Option<Child>,
    cfg_path: PathBuf,
  }

  impl TempSidecarGuard {
    pub(super) fn new(child: Child, cfg_path: PathBuf) -> Self {
      let id = NEXT_TEMP_CHILD_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
      let pid = child.id();
      if let Ok(mut guard) = TEMP_CHILD_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
        guard.insert(id, pid);
      }
      Self {
        id,
        child: Some(child),
        cfg_path,
      }
    }

    pub(super) fn child_mut(&mut self) -> &mut Child {
      self.child.as_mut().expect("temp child active")
    }

    fn stop(&mut self) {
      if let Some(mut c) = self.child.take() {
        let _ = c.kill();
        if let Some(map) = TEMP_CHILD_PIDS.get() {
          if let Ok(mut guard) = map.lock() {
            guard.remove(&self.id);
          }
        }
        let _ = c.wait();
      } else if let Some(map) = TEMP_CHILD_PIDS.get() {
        if let Ok(mut guard) = map.lock() {
          guard.remove(&self.id);
        }
      }
      let _ = std::fs::remove_file(&self.cfg_path);
    }
  }

  impl Drop for TempSidecarGuard {
    fn drop(&mut self) {
      self.stop();
    }
  }
  static SYNC_RUNTIME_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
  static POOL_LOCAL_URLS: OnceLock<std::sync::RwLock<HashMap<String, Vec<PoolLocalNode>>>> =
    OnceLock::new();
  static CHAINED_ACCOUNT_URLS: OnceLock<std::sync::RwLock<HashMap<String, Url>>> =
    OnceLock::new();
  static RELAY_LOCAL_URL: OnceLock<std::sync::RwLock<Option<Url>>> = OnceLock::new();
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub(crate) enum BypassIfaceProbe {
    Found(String),
    NoTunActive,
    Failed(String),
  }

  static BYPASS_IFACE_CACHE: OnceLock<Mutex<Option<(std::time::Instant, BypassIfaceProbe)>>> =
    OnceLock::new();
  static LAST_BYPASS_WARNING: OnceLock<Mutex<Option<String>>> = OnceLock::new();
  const BYPASS_IFACE_CACHE_TTL: Duration = Duration::from_secs(15);
  const BYPASS_IFACE_FAIL_TTL: Duration = Duration::from_secs(5);
  #[cfg(target_os = "windows")]
  const BYPASS_CMD_TIMEOUT: Duration = Duration::from_secs(7);
  #[cfg(not(target_os = "windows"))]
  const BYPASS_CMD_TIMEOUT: Duration = Duration::from_millis(3500);

  pub(crate) fn run_command_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
  ) -> Result<std::process::Output, String> {
    use std::io::Read;
    cmd
      .stdin(Stdio::null())
      .stdout(Stdio::piped())
      .stderr(Stdio::piped());
    let mut child = cmd
      .spawn()
      .map_err(|e| format!("启动系统网卡探测命令失败: {e}"))?;
    let stdout_reader = child.stdout.take().map(|mut pipe| {
      std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        buf
      })
    });
    let stderr_reader = child.stderr.take().map(|mut pipe| {
      std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        buf
      })
    });
    let start = std::time::Instant::now();
    loop {
      match child.try_wait() {
        Ok(Some(status)) => {
          let stdout = stdout_reader
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
          let stderr = stderr_reader
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
          return Ok(std::process::Output {
            status,
            stdout,
            stderr,
          });
        }
        Ok(None) => {
          if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = stdout_reader {
              let _ = h.join();
            }
            if let Some(h) = stderr_reader {
              let _ = h.join();
            }
            return Err("系统物理网卡探测超时（已终止超时进程）".to_string());
          }
          std::thread::sleep(Duration::from_millis(25));
        }
        Err(e) => {
          let _ = child.kill();
          let _ = child.wait();
          return Err(format!("等待系统网卡探测进程失败: {e}"));
        }
      }
    }
  }

  pub fn take_last_bypass_warning() -> Option<String> {
    LAST_BYPASS_WARNING
      .get_or_init(|| Mutex::new(None))
      .lock()
      .ok()
      .and_then(|mut g| g.take())
  }

  fn set_last_bypass_warning(msg: Option<String>) {
    if let Ok(mut g) = LAST_BYPASS_WARNING.get_or_init(|| Mutex::new(None)).lock() {
      *g = msg;
    }
  }

  pub fn resolve_singbox_binary() -> Result<PathBuf, String> {
    resolve_core_binary(
      "sing-box",
      "未找到内置 sing-box 核心可执行文件，请检查安装完整性或运行 scripts/fetch-sing-box.mjs",
    )
  }

  pub fn resolve_xray_binary() -> Result<PathBuf, String> {
    resolve_core_binary(
      "xray",
      "未找到内置 xray 核心可执行文件，请检查安装完整性或运行 scripts/fetch-xray.mjs",
    )
  }

  pub(super) fn resolve_core_binary(base_name: &str, missing_err: &str) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let exe_name = format!("{base_name}.exe");
    #[cfg(not(windows))]
    let exe_name = base_name.to_string();

    if let Ok(cur_exe) = std::env::current_exe() {
      if let Some(dir) = cur_exe.parent() {
        let bundled = dir.join(&exe_name);
        if bundled.is_file() {
          return Ok(bundled);
        }
      }
    }

    #[cfg(debug_assertions)]
    {
      let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
      let target_triple = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
      } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
      } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "x86_64-pc-windows-msvc"
      } else {
        ""
      };
      if !target_triple.is_empty() {
        let dev_name = if cfg!(windows) {
          format!("{base_name}-{target_triple}.exe")
        } else {
          format!("{base_name}-{target_triple}")
        };
        let dev_path = manifest_dir.join("binaries").join(&dev_name);
        if dev_path.is_file() {
          return Ok(dev_path);
        }
      }
    }

    if base_name != "mihomo" && which_in_path(&exe_name).is_some() {
      return Ok(PathBuf::from(exe_name));
    }

    Err(missing_err.to_string())
  }

  fn which_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
      let cand = dir.join(bin);
      if cand.is_file() {
        return Some(cand);
      }
    }
    None
  }

  pub(super) fn allocate_free_ports(count: usize) -> Result<Vec<u16>, String> {
    let mut held = Vec::with_capacity(count);
    let mut ports = Vec::with_capacity(count);
    for _ in 0..count {
      let l = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("分配本地代理端口失败: {e}"))?;
      let port = l
        .local_addr()
        .map_err(|e| format!("读取本地代理端口失败: {e}"))?
        .port();
      ports.push(port);
      held.push(l);
    }
    drop(held);
    Ok(ports)
  }

  pub(super) fn attach_stderr_drain(child: &mut Child) -> std::sync::Arc<std::sync::Mutex<Vec<u8>>> {
    let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    if let Some(mut pipe) = child.stderr.take() {
      let dst = std::sync::Arc::clone(&buf);
      std::thread::spawn(move || {
        use std::io::Read;
        let mut chunk = [0u8; 1024];
        while let Ok(n) = pipe.read(&mut chunk) {
          if n == 0 {
            break;
          }
          if let Ok(mut g) = dst.lock() {
            if g.len() < 4096 {
              let remain = 4096 - g.len();
              g.extend_from_slice(&chunk[..n.min(remain)]);
            }
          }
        }
      });
    }
    buf
  }

  fn spawn_core_process(
    bin: &PathBuf,
    config_path: &PathBuf,
    core_name: &str,
  ) -> Result<(Child, std::sync::Arc<std::sync::Mutex<Vec<u8>>>), String> {
    let mut cmd = Command::new(bin);
    cmd
      .arg("run")
      .arg("-c")
      .arg(config_path)
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::piped());
    #[cfg(windows)]
    {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
      .spawn()
      .map_err(|e| format!("启动 {core_name} 内核失败: {e}"))?;
    let stderr_buf = attach_stderr_drain(&mut child);
    Ok((child, stderr_buf))
  }

  fn spawn_singbox_process(
    bin: &PathBuf,
    config_path: &PathBuf,
  ) -> Result<(Child, std::sync::Arc<std::sync::Mutex<Vec<u8>>>), String> {
    spawn_core_process(bin, config_path, "sing-box")
  }

  fn spawn_xray_process(
    bin: &PathBuf,
    config_path: &PathBuf,
  ) -> Result<(Child, std::sync::Arc<std::sync::Mutex<Vec<u8>>>), String> {
    spawn_core_process(bin, config_path, "xray")
  }

  async fn wait_port_ready(
    port: u16,
    child: &mut Child,
    stderr_buf: &std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    core_name: &str,
  ) -> Result<(), String> {
    wait_ports_ready(&[port], child, stderr_buf, core_name).await
  }

  pub(super) async fn wait_ports_ready(
    ports: &[u16],
    child: &mut Child,
    stderr_buf: &std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    core_name: &str,
  ) -> Result<(), String> {
    if ports.is_empty() {
      return Ok(());
    }
    let mut pending: Vec<u16> = ports.to_vec();
    for attempt in 0..32 {
      if let Ok(Some(status)) = child.try_wait() {
        if stderr_buf.lock().is_ok_and(|g| g.is_empty()) {
          tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let stderr_msg = stderr_buf
          .lock()
          .map(|g| String::from_utf8_lossy(&g).into_owned())
          .unwrap_or_default();
        let detail = stderr_msg.trim();
        return Err(if detail.is_empty() {
          format!("{core_name} 启动后异常退出 ({status})")
        } else {
          format!("{core_name} 启动失败: {}", detail.chars().take(240).collect::<String>())
        });
      }
      let mut still_pending = Vec::new();
      for port in pending {
        let addr = format!("127.0.0.1:{port}");
        if tokio::net::TcpStream::connect(&addr).await.is_err() {
          still_pending.push(port);
        }
      }
      if still_pending.is_empty() {
        return Ok(());
      }
      pending = still_pending;
      tokio::time::sleep(Duration::from_millis(super::wait_port_ready_backoff_ms(attempt))).await;
    }
    Err(format!("等待 {core_name} 本地端口就绪超时"))
  }

  fn kill_child_state(slot: &OnceLock<Mutex<Option<ManagedChild>>>) {
    if let Some(lock) = slot.get() {
      if let Ok(mut guard) = lock.lock() {
        if let Some(mut managed) = guard.take() {
          let _ = managed.child.kill();
          let _ = managed.child.wait();
        }
      }
    }
  }

  pub fn shutdown_all() {
    stop_runtime();
    if let Some(map) = TEMP_CHILD_PIDS.get() {
      let pids: Vec<u32> = map
        .lock()
        .map(|mut g| g.drain().map(|(_, pid)| pid).collect())
        .unwrap_or_default();
      for pid in pids {
        kill_pid(pid);
      }
    }
  }

  // Clearing saved routes must not interrupt an independent pool test.
  pub(super) fn stop_runtime() {
    mihomo_runtime::shutdown();
    kill_child_state(&CHILD_STATE);
    kill_child_state(&XRAY_CHILD_STATE);
    if let Some(map) = POOL_LOCAL_URLS.get() {
      if let Ok(mut w) = map.write() {
        w.clear();
      }
    }
    if let Some(map) = CHAINED_ACCOUNT_URLS.get() {
      if let Ok(mut w) = map.write() {
        w.clear();
      }
    }
    crate::proxy_bridge::sync_all_chained_account_upstreams(&HashMap::new());
    if let Some(lock) = RELAY_LOCAL_URL.get() {
      if let Ok(mut w) = lock.write() {
        *w = None;
      }
    }
  }

  pub fn get_pool_local_nodes(pool_id: &str) -> Vec<PoolLocalNode> {
    POOL_LOCAL_URLS
      .get()
      .and_then(|m| m.read().ok())
      .and_then(|r| r.get(pool_id).cloned())
      .unwrap_or_default()
  }

  pub fn get_pool_local_proxies(pool_id: &str) -> Vec<Url> {
    get_pool_local_nodes(pool_id)
      .into_iter()
      .map(|n| n.url)
      .collect()
  }

  pub fn get_chained_account_proxy(account_uuid: &str) -> Option<Url> {
    let raw = CHAINED_ACCOUNT_URLS
      .get()
      .and_then(|m| m.read().ok())
      .and_then(|r| r.get(account_uuid).cloned())?;
    crate::proxy_bridge::resolve_chained_account_http_proxy(account_uuid, raw).ok()
  }

  #[allow(dead_code)]
  pub fn get_relay_local_proxy() -> Option<Url> {
    RELAY_LOCAL_URL
      .get()
      .and_then(|m| m.read().ok())
      .and_then(|r| r.clone())
  }

  fn runtime_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
      .path()
      .app_data_dir()
      .map_err(|e| format!("获取应用数据目录失败: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
    Ok(dir)
  }

  fn detect_physical_bypass_interface() -> BypassIfaceProbe {
    #[cfg(target_os = "macos")]
    {
      let mut cmd = Command::new("netstat");
      cmd.args(["-rn", "-f", "inet"]);
      let out = match run_command_with_timeout(&mut cmd, BYPASS_CMD_TIMEOUT) {
        Ok(o) => o,
        Err(err) => return BypassIfaceProbe::Failed(err),
      };
      if !out.status.success() {
        return BypassIfaceProbe::Failed(format!("netstat 退出异常 ({})", out.status));
      }
      let stdout = String::from_utf8_lossy(&out.stdout);
      match parse_macos_bypass_interface(&stdout) {
        Some(iface) => BypassIfaceProbe::Found(iface),
        None => BypassIfaceProbe::NoTunActive,
      }
    }
    #[cfg(target_os = "windows")]
    {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      let script = r#"
        [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
        $OutputEncoding = [System.Text.UTF8Encoding]::new($false)
        $routes = Get-NetRoute -AddressFamily IPv4 -ErrorAction SilentlyContinue | Where-Object { $_.DestinationPrefix -eq '0.0.0.0/0' -or $_.DestinationPrefix -match '/[123]$' } | Sort-Object @{Expression={ $_.RouteMetric + $_.InterfaceMetric }}, RouteMetric, InterfaceMetric
        $adapters = @{}
        Get-NetAdapter -ErrorAction SilentlyContinue | ForEach-Object { $adapters[$_.ifIndex] = $_ }
        $items = @()
        foreach ($r in $routes) {
          $a = $adapters[$r.InterfaceIndex]
          if ($null -ne $a) {
            $items += [PSCustomObject]@{
              Name = [string]$a.Name
              Desc = [string]$a.InterfaceDescription
              Virtual = [bool]$a.Virtual
              Gw = [string]$r.NextHop
              Prefix = [string]$r.DestinationPrefix
            }
          }
        }
        $items | ConvertTo-Json -Compress
      "#;
      let mut cmd = Command::new("powershell");
      cmd
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW);
      let out = match run_command_with_timeout(&mut cmd, BYPASS_CMD_TIMEOUT) {
        Ok(o) => o,
        Err(err) => return BypassIfaceProbe::Failed(err),
      };
      if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let detail = stderr.trim();
        return BypassIfaceProbe::Failed(if detail.is_empty() {
          format!("PowerShell 网卡探测失败 ({})", out.status)
        } else {
          format!("PowerShell 网卡探测失败: {}", detail.chars().take(120).collect::<String>())
        });
      }
      let stdout = String::from_utf8_lossy(&out.stdout);
      return match parse_windows_bypass_interface(&stdout) {
        Some(iface) => BypassIfaceProbe::Found(iface),
        None => BypassIfaceProbe::NoTunActive,
      };
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      BypassIfaceProbe::NoTunActive
    }
  }

  async fn detect_physical_bypass_interface_cached() -> BypassIfaceProbe {
    let cache = BYPASS_IFACE_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
      if let Some((ts, cached)) = guard.as_ref() {
        let ttl = if matches!(cached, BypassIfaceProbe::Failed(_)) {
          BYPASS_IFACE_FAIL_TTL
        } else {
          BYPASS_IFACE_CACHE_TTL
        };
        if ts.elapsed() < ttl {
          return cached.clone();
        }
      }
    }
    let result = match tokio::task::spawn_blocking(detect_physical_bypass_interface).await {
      Ok(probe) => probe,
      Err(err) => BypassIfaceProbe::Failed(format!("网卡探测任务异常: {err}")),
    };
    if let Ok(mut guard) = cache.lock() {
      *guard = Some((std::time::Instant::now(), result.clone()));
    }
    result
  }

  pub(crate) fn resolve_chained_landing_url(
    raw: &str,
    provider_id: &str,
    account_uuid: &str,
    account_alias: Option<&str>,
    session_nonce: Option<&str>,
  ) -> String {
    let mut resolved = crate::platform::resolve_proxy_url_template_with_session(
      raw,
      provider_id,
      account_uuid,
      account_alias,
      session_nonce,
      false,
    );
    if resolved.contains("{rand}") || resolved.contains("{RAND}") {
      let replacement: String = session_nonce
        .map(|s| {
          s.trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(24)
            .collect::<String>()
            .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
          let short: String = account_uuid
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect();
          if short.is_empty() {
            "00000000".to_string()
          } else {
            short
          }
        });
      resolved = resolved
        .replace("{rand}", &replacement)
        .replace("{RAND}", &replacement);
    }
    resolved
  }

  #[allow(dead_code)]
  pub async fn sync_pools(app: &AppHandle, pools: &[ProxyPool]) -> Result<(), String> {
    sync_runtime(
      app,
      pools,
      &crate::storage::RelayProxyConfig::default(),
      &[],
    )
    .await
  }

  pub async fn sync_runtime(
    app: &AppHandle,
    pools: &[ProxyPool],
    relay: &crate::storage::RelayProxyConfig,
    accounts: &[crate::storage::AccountRecord],
  ) -> Result<(), String> {
    let _sync_guard = SYNC_RUNTIME_LOCK
      .get_or_init(|| tokio::sync::Mutex::new(()))
      .lock()
      .await;
    let bb_mode = crate::session_manager::SessionManager::get_cached_builtin_browser_proxy_mode();
    let mut pinned_by_pool: HashMap<&str, HashSet<&str>> = HashMap::new();
    for acc in accounts {
      if let (Some(pid), Some(nid)) = (
        acc.proxy_pool_id.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        acc
          .proxy_pool_node_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty() && !s.starts_with("manual:")),
      ) {
        pinned_by_pool.entry(pid).or_default().insert(nid);
      }
    }
    if let Some(rest) = bb_mode.strip_prefix("pool:") {
      if let Some((raw_pid, raw_nid)) = rest.split_once(':') {
        let pid = raw_pid.trim();
        let nid = raw_nid.trim();
        if !pid.is_empty() && !nid.is_empty() && !nid.starts_with("manual:") {
          pinned_by_pool.entry(pid).or_default().insert(nid);
        }
      }
    }
    if relay.enabled {
      if let (Some(pid), Some(nid)) = (
        relay.pool_id.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        relay
          .node_id
          .as_deref()
          .map(str::trim)
          .filter(|s| !s.is_empty() && !s.starts_with("manual:")),
      ) {
        pinned_by_pool.entry(pid).or_default().insert(nid);
      }
    }
    let empty_pinned: HashSet<&str> = HashSet::new();
    let mut flat_items: Vec<(String, &SubscriptionNode, bool)> = Vec::new();
    for pool in pools {
      let pinned = pinned_by_pool.get(pool.id.as_str()).unwrap_or(&empty_pinned);
      for node in collect_active_pool_nodes_prioritized(pool, pinned) {
        flat_items.push((pool.id.clone(), node, pool.bypass_tun));
      }
    }

    let relay_spec = resolve_relay_outbound(relay, pools);
    let chained_specs: Vec<ChainedAccountSpec> = if relay_spec.is_some() {
      accounts
        .iter()
        .filter(|a| a.proxy_pool_id.is_none() && a.proxy_via_relay)
        .filter_map(|a| {
          let raw = a.proxy_url.as_deref()?.trim();
          if raw.is_empty() {
            return None;
          }
          let resolved = resolve_chained_landing_url(
            raw,
            a.provider_id.as_str(),
            &a.uuid,
            Some(&a.alias),
            a.proxy_session_nonce.as_deref(),
          );
          if build_manual_proxy_outbound(&resolved, "check", Some("out_relay"), None).is_err() {
            return None;
          }
          Some(ChainedAccountSpec {
            account_uuid: a.uuid.clone(),
            landing_url: resolved,
          })
        })
        .collect()
    } else {
      Vec::new()
    };

    if flat_items.is_empty() && relay_spec.is_none() {
      stop_runtime();
      return Ok(());
    }

    let any_bypass = flat_items.iter().any(|(_, _, bypass)| *bypass)
      || relay_spec.as_ref().is_some_and(|r| r.bypass_tun);
    let bypass_iface = if any_bypass {
      match detect_physical_bypass_interface_cached().await {
        BypassIfaceProbe::Found(iface) => {
          set_last_bypass_warning(None);
          Some(iface)
        }
        BypassIfaceProbe::NoTunActive => {
          set_last_bypass_warning(None);
          None
        }
        BypassIfaceProbe::Failed(reason) => {
          let mut affected_routes: Vec<String> = pools
            .iter()
            .filter(|p| p.bypass_tun && p.subscription_nodes.iter().any(is_runnable_node))
            .map(|p| format!("代理池「{}」", p.name))
            .collect();
          if relay_spec.as_ref().is_some_and(|r| r.bypass_tun) {
            affected_routes.push("全局前置代理".to_string());
          }
          let scope = if affected_routes.is_empty() {
            "绕过 TUN 线路".to_string()
          } else {
            affected_routes.join("、")
          };
          set_last_bypass_warning(Some(format!(
            "物理网卡自动绑定失败（{reason}），以下线路暂未绕过 TUN：{scope}"
          )));
          None
        }
      }
    } else {
      set_last_bypass_warning(None);
      None
    };

    let mut preferred = mihomo_runtime::Plan::prepare(
      &flat_items, relay_spec.as_ref(), &chained_specs, bypass_iface.as_deref(), true,
    ).await.unwrap_or_default();
    let (relay_spec, chained_specs) = if preferred.routes.relay.is_some() {
      (None, Vec::new())
    } else {
      (relay_spec, chained_specs)
    };
    let fallback = flat_items.iter().filter(|(pid, node, _)| {
      !preferred.routes.nodes.contains_key(&(pid.clone(), node.id.clone()))
    });
    let sb_items: Vec<(String, &SubscriptionNode, bool)> = fallback.clone()
      .filter(|(_, node, _)| !is_xray_node(node))
      .cloned()
      .collect();
    let xray_items: Vec<(String, &SubscriptionNode, bool)> = fallback
      .filter(|(_, node, _)| is_xray_node(node))
      .cloned()
      .collect();
    let relay_is_xray = relay_spec.as_ref().is_some_and(|r| is_xray_outbound(&r.outbound));

    let rdir = runtime_dir(app)?;

    // 1. 准备或复用 Xray-core（仅当存在 XHTTP 节点或 XHTTP 前置时启动）
    enum XrayAction {
      Stop,
      Keep {
        pool_nodes: Vec<(String, PoolLocalNode)>,
        relay_url: Option<Url>,
      },
      Spawned(ManagedChild),
    }

    let xray_action = if xray_items.is_empty() && !relay_is_xray {
      XrayAction::Stop
    } else {
      let mut xray_hasher = Sha256::new();
      xray_hasher.update(bypass_iface.as_deref().unwrap_or("").as_bytes());
      xray_hasher.update(b"\n");
      for (pid, node, bypass) in &xray_items {
        xray_hasher.update(pid.as_bytes());
        xray_hasher.update(b"|");
        xray_hasher.update(node.id.as_bytes());
        xray_hasher.update(b"|");
        xray_hasher.update(if *bypass { b"1" } else { b"0" });
        xray_hasher.update(b"|");
        xray_hasher.update(node.outbound.to_string().as_bytes());
        xray_hasher.update(b"\n");
      }
      if relay_is_xray {
        if let Some(ref rs) = relay_spec {
          xray_hasher.update(b"XRAY_RELAY|");
          xray_hasher.update(if rs.bypass_tun { b"1" } else { b"0" });
          xray_hasher.update(b"|");
          xray_hasher.update(rs.outbound.to_string().as_bytes());
          xray_hasher.update(b"\n");
        }
      }
      let xray_hash = format!("{:x}", xray_hasher.finalize());

      let existing_xray = XRAY_CHILD_STATE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|mut guard| {
          if let Some(ref mut existing) = *guard {
            if existing.config_hash == xray_hash && matches!(existing.child.try_wait(), Ok(None)) {
              return Some((existing.pool_nodes.clone(), existing.relay_url.clone()));
            }
          }
          None
        });

      if let Some((pool_nodes, relay_url)) = existing_xray {
        XrayAction::Keep { pool_nodes, relay_url }
      } else {
        let total_xray_ports = xray_items.len() + if relay_is_xray { 1 } else { 0 };
        let xray_bin = resolve_xray_binary()?;
        let xray_ports = allocate_free_ports(total_xray_ports)?;
        let xray_pool_ports = &xray_ports[..xray_items.len()];
        let xray_relay_port = if relay_is_xray {
          Some(xray_ports[xray_items.len()])
        } else {
          None
        };
        let xray_cfg_entries: Vec<(u16, &SubscriptionNode, bool)> = xray_pool_ports
          .iter()
          .zip(xray_items.iter())
          .map(|(p, (_, n, bypass))| (*p, *n, *bypass))
          .collect();
        let xray_relay_pair = relay_spec
          .as_ref()
          .filter(|_| relay_is_xray)
          .and_then(|rs| xray_relay_port.map(|rp| (rs, rp)));
        let xray_cfg_json =
          build_xray_config_full(&xray_cfg_entries, xray_relay_pair, bypass_iface.as_deref())?;
        let xray_cfg_path = rdir.join("xray-runtime.json");
        let xray_staging_path = rdir.join("xray-runtime.staging.json");
        let xray_cfg_bytes = serde_json::to_vec_pretty(&xray_cfg_json)
          .map_err(|e| format!("序列化 xray 配置失败: {e}"))?;
        std::fs::write(&xray_staging_path, &xray_cfg_bytes)
          .map_err(|e| format!("写入 xray 临时配置失败: {e}"))?;

        let (mut xray_child, xray_stderr) = match spawn_xray_process(&xray_bin, &xray_staging_path) {
          Ok(c) => c,
          Err(err) => {
            let _ = std::fs::remove_file(&xray_staging_path);
            return Err(err);
          }
        };
        if let Err(err) = wait_ports_ready(&xray_ports, &mut xray_child, &xray_stderr, "xray").await {
          let _ = xray_child.kill();
          let _ = xray_child.wait();
          let _ = std::fs::remove_file(&xray_staging_path);
          return Err(err);
        }
        if std::fs::rename(&xray_staging_path, &xray_cfg_path).is_err() {
          let _ = std::fs::write(&xray_cfg_path, &xray_cfg_bytes);
          let _ = std::fs::remove_file(&xray_staging_path);
        }

        let mut xray_pool_nodes = Vec::with_capacity(xray_items.len());
        for ((pid, node, _), port) in xray_items.iter().zip(xray_pool_ports.iter()) {
          if let Ok(u) = Url::parse(&format!("http://127.0.0.1:{port}")) {
            xray_pool_nodes.push((
              pid.clone(),
              PoolLocalNode {
                node_id: node.id.clone(),
                name: node.name.clone(),
                url: u,
              },
            ));
          }
        }
        let xray_relay_url =
          xray_relay_port.and_then(|p| Url::parse(&format!("http://127.0.0.1:{p}")).ok());
        XrayAction::Spawned(ManagedChild {
          config_hash: xray_hash,
          child: xray_child,
          pool_nodes: xray_pool_nodes,
          relay_url: xray_relay_url,
          chained_urls: HashMap::new(),
        })
      }
    };

    let (xray_pool_nodes, xray_relay_url) = match &xray_action {
      XrayAction::Stop => (Vec::new(), None),
      XrayAction::Keep {
        pool_nodes,
        relay_url,
      } => (pool_nodes.clone(), relay_url.clone()),
      XrayAction::Spawned(m) => (m.pool_nodes.clone(), m.relay_url.clone()),
    };

    // 如果全局前置是 XHTTP 节点，由 Xray 提供本地前置端口；仅在有链式落地节点时让 sing-box 对接该端口。
    let sb_relay_spec: Option<RelayOutboundSpec> = if relay_is_xray {
      if chained_specs.is_empty() {
        None
      } else if let (Some(rs), Some(rp)) = (relay_spec.as_ref(), xray_relay_url.as_ref().and_then(|u| u.port())) {
        let local_ob = build_manual_proxy_outbound(&format!("http://127.0.0.1:{rp}"), "out_relay", None, None).ok();
        local_ob.map(|outbound| RelayOutboundSpec {
          outbound,
          bypass_tun: false,
          label: rs.label.clone(),
        })
      } else {
        None
      }
    } else {
      relay_spec.clone()
    };

    // 2. 准备或复用 sing-box
    enum SbAction {
      Stop,
      Keep {
        pool_nodes: Vec<(String, PoolLocalNode)>,
        relay_url: Option<Url>,
        chained_urls: HashMap<String, Url>,
      },
      Spawned(ManagedChild),
    }

    let sb_action = if sb_items.is_empty() && sb_relay_spec.is_none() {
      SbAction::Stop
    } else {
      let mut hasher = Sha256::new();
      hasher.update(bypass_iface.as_deref().unwrap_or("").as_bytes());
      hasher.update(b"\n");
      for (pid, node, bypass) in &sb_items {
        hasher.update(pid.as_bytes());
        hasher.update(b"|");
        hasher.update(node.id.as_bytes());
        hasher.update(b"|");
        hasher.update(if *bypass { b"1" } else { b"0" });
        hasher.update(b"|");
        hasher.update(node.outbound.to_string().as_bytes());
        hasher.update(b"\n");
      }
      if let Some(ref rs) = sb_relay_spec {
        hasher.update(b"RELAY|");
        hasher.update(if rs.bypass_tun { b"1" } else { b"0" });
        hasher.update(b"|");
        hasher.update(rs.outbound.to_string().as_bytes());
        hasher.update(b"\n");
        for cs in &chained_specs {
          hasher.update(b"CHAIN|");
          hasher.update(cs.account_uuid.as_bytes());
          hasher.update(b"|");
          hasher.update(cs.landing_url.as_bytes());
          hasher.update(b"\n");
        }
      }
      let next_hash = format!("{:x}", hasher.finalize());

      let existing_sb = CHILD_STATE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|mut guard| {
          if let Some(ref mut existing) = *guard {
            if existing.config_hash == next_hash && matches!(existing.child.try_wait(), Ok(None)) {
              return Some((
                existing.pool_nodes.clone(),
                existing.relay_url.clone(),
                existing.chained_urls.clone(),
              ));
            }
          }
          None
        });

      if let Some((pool_nodes, relay_url, chained_urls)) = existing_sb {
        SbAction::Keep {
          pool_nodes,
          relay_url,
          chained_urls,
        }
      } else {
        let spawn_sb_res: Result<ManagedChild, String> = (|| async {
          let total_ports = sb_items.len()
            + if sb_relay_spec.is_some() { 1 } else { 0 }
            + chained_specs.len();
          let bin = resolve_singbox_binary()?;
          let ports = allocate_free_ports(total_ports)?;

          let pool_ports = &ports[..sb_items.len()];
          let mut cursor = sb_items.len();
          let sb_relay_port = if sb_relay_spec.is_some() {
            let p = ports[cursor];
            cursor += 1;
            Some(p)
          } else {
            None
          };
          let chain_ports = &ports[cursor..];

          let cfg_entries: Vec<(u16, &SubscriptionNode, bool)> = pool_ports
            .iter()
            .zip(sb_items.iter())
            .map(|(p, (_, n, bypass))| (*p, *n, *bypass))
            .collect();
          let chained_entries: Vec<(u16, &ChainedAccountSpec)> = chain_ports
            .iter()
            .zip(chained_specs.iter())
            .map(|(p, s)| (*p, s))
            .collect();
          let cfg_json = build_singbox_config_full(
            &cfg_entries,
            sb_relay_spec.as_ref(),
            sb_relay_port,
            &chained_entries,
            bypass_iface.as_deref(),
          );
          let cfg_path = rdir.join("sing-box-runtime.json");
          let staging_path = rdir.join("sing-box-runtime.staging.json");
          let cfg_bytes = serde_json::to_vec_pretty(&cfg_json)
            .map_err(|e| format!("序列化 sing-box 配置失败: {e}"))?;
          std::fs::write(&staging_path, &cfg_bytes)
            .map_err(|e| format!("写入 sing-box 临时配置失败: {e}"))?;

          let (mut child, sb_stderr) = match spawn_singbox_process(&bin, &staging_path) {
            Ok(c) => c,
            Err(err) => {
              let _ = std::fs::remove_file(&staging_path);
              return Err(err);
            }
          };
          if let Err(err) = wait_ports_ready(&ports, &mut child, &sb_stderr, "sing-box").await {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&staging_path);
            return Err(err);
          }

          if std::fs::rename(&staging_path, &cfg_path).is_err() {
            let _ = std::fs::write(&cfg_path, &cfg_bytes);
            let _ = std::fs::remove_file(&staging_path);
          }

          let mut sb_pool_nodes = Vec::with_capacity(sb_items.len());
          for ((pid, node, _), port) in sb_items.iter().zip(pool_ports.iter()) {
            if let Ok(u) = Url::parse(&format!("http://127.0.0.1:{port}")) {
              sb_pool_nodes.push((
                pid.clone(),
                PoolLocalNode {
                  node_id: node.id.clone(),
                  name: node.name.clone(),
                  url: u,
                },
              ));
            }
          }
          let sb_relay_url =
            sb_relay_port.and_then(|p| Url::parse(&format!("http://127.0.0.1:{p}")).ok());
          let mut next_chained_map: HashMap<String, Url> = HashMap::new();
          for (spec, port) in chained_specs.iter().zip(chain_ports.iter()) {
            if let Ok(u) = Url::parse(&format!("http://127.0.0.1:{port}")) {
              next_chained_map.insert(spec.account_uuid.clone(), u);
            }
          }
          Ok(ManagedChild {
            config_hash: next_hash,
            child,
            pool_nodes: sb_pool_nodes,
            relay_url: sb_relay_url,
            chained_urls: next_chained_map,
          })
        })()
        .await;

        match spawn_sb_res {
          Ok(managed) => SbAction::Spawned(managed),
          Err(err) => {
            if let XrayAction::Spawned(mut new_xray) = xray_action {
              let _ = new_xray.child.kill();
              let _ = new_xray.child.wait();
            }
            return Err(err);
          }
        }
      }
    };

    let (sb_pool_nodes, sb_relay_url, mut next_chained_map) = match &sb_action {
      SbAction::Stop => (Vec::new(), None, HashMap::new()),
      SbAction::Keep {
        pool_nodes,
        relay_url,
        chained_urls,
      } => (pool_nodes.clone(), relay_url.clone(), chained_urls.clone()),
      SbAction::Spawned(m) => (
        m.pool_nodes.clone(),
        m.relay_url.clone(),
        m.chained_urls.clone(),
      ),
    };

    let mut sb_lookup: HashMap<(String, String), PoolLocalNode> = sb_pool_nodes
      .into_iter()
      .map(|(pid, n)| ((pid, n.node_id.clone()), n))
      .collect();
    let mut xray_lookup: HashMap<(String, String), PoolLocalNode> = xray_pool_nodes
      .into_iter()
      .map(|(pid, n)| ((pid, n.node_id.clone()), n))
      .collect();
    let mut next_map: HashMap<String, Vec<PoolLocalNode>> = HashMap::new();
    for (pid, node, _) in &flat_items {
      let key = (pid.clone(), node.id.clone());
      let entry = preferred.routes.nodes.remove(&key)
        .or_else(|| xray_lookup.remove(&key))
        .or_else(|| sb_lookup.remove(&key));
      if let Some(local_node) = entry {
        next_map.entry(pid.clone()).or_default().push(local_node);
      }
    }

    let next_relay_url = preferred.routes.relay.take().or(if relay_is_xray { xray_relay_url } else { sb_relay_url });
    next_chained_map.extend(preferred.routes.chains.drain());

    let url_lock = POOL_LOCAL_URLS.get_or_init(|| std::sync::RwLock::new(HashMap::new()));
    if let Ok(mut w) = url_lock.write() {
      *w = next_map;
    }
    let relay_lock = RELAY_LOCAL_URL.get_or_init(|| std::sync::RwLock::new(None));
    if let Ok(mut w) = relay_lock.write() {
      *w = next_relay_url;
    }
    let chain_lock = CHAINED_ACCOUNT_URLS.get_or_init(|| std::sync::RwLock::new(HashMap::new()));
    if let Ok(mut w) = chain_lock.write() {
      *w = next_chained_map.clone();
    }
    crate::proxy_bridge::sync_all_chained_account_upstreams_awaited(&next_chained_map).await;
    crate::session_manager::SessionManager::collect_and_sync_all_pool_routes_awaited(
      pools,
      accounts,
    )
    .await;

    preferred.commit();
    match xray_action {
      XrayAction::Stop => kill_child_state(&XRAY_CHILD_STATE),
      XrayAction::Keep { .. } => {}
      XrayAction::Spawned(managed) => {
        let prev = XRAY_CHILD_STATE
          .get_or_init(|| Mutex::new(None))
          .lock()
          .ok()
          .and_then(|mut guard| guard.replace(managed));
        if let Some(mut old) = prev {
          let _ = old.child.kill();
          let _ = old.child.wait();
        }
      }
    }
    match sb_action {
      SbAction::Stop => kill_child_state(&CHILD_STATE),
      SbAction::Keep { .. } => {}
      SbAction::Spawned(managed) => {
        let prev = CHILD_STATE
          .get_or_init(|| Mutex::new(None))
          .lock()
          .ok()
          .and_then(|mut guard| guard.replace(managed));
        if let Some(mut old) = prev {
          let _ = old.child.kill();
          let _ = old.child.wait();
        }
      }
    }

    Ok(())
  }

  pub async fn probe_chained_proxy_temp(
    app: &AppHandle,
    relay_spec: &RelayOutboundSpec,
    landing_url: &str,
    entry_url: &str,
  ) -> Result<crate::platform::ProxyTestResult, String> {
    let _ = build_manual_proxy_outbound(landing_url, "out_chain_0", Some("out_relay"), None)?;
    let relay_is_xray = is_xray_outbound(&relay_spec.outbound);
    let ports = allocate_free_ports(if relay_is_xray { 2 } else { 1 })?;
    let port = *ports
      .first()
      .ok_or_else(|| "分配本地链式测速端口失败".to_string())?;
    let bypass_iface = if relay_spec.bypass_tun {
      match detect_physical_bypass_interface_cached().await {
        BypassIfaceProbe::Found(iface) => Some(iface),
        BypassIfaceProbe::NoTunActive => None,
        BypassIfaceProbe::Failed(reason) => {
          set_last_bypass_warning(Some(format!(
            "前置代理({}) 绕过 TUN 物理网卡探测失败（{reason}）",
            relay_spec.label
          )));
          None
        }
      }
    } else {
      None
    };

    let chain_spec = ChainedAccountSpec {
      account_uuid: "probe".to_string(),
      landing_url: landing_url.to_string(),
    };
    if let Ok(plan) = mihomo_runtime::Plan::prepare(
      &[], Some(relay_spec), std::slice::from_ref(&chain_spec), bypass_iface.as_deref(), false,
    ).await {
      if let Some(local) = plan.routes.chains.get("probe") {
        return check_chain_target(relay_spec, entry_url, local.as_str()).await;
      }
    }
    let sb_bin = resolve_singbox_binary()?;
    let mut _temp_xray_guard: Option<TempSidecarGuard> = None;
    let sb_relay_spec = if relay_is_xray {
      let xray_bin = resolve_xray_binary()?;
      let xray_port = *ports
        .get(1)
        .ok_or_else(|| "分配 Xray 链式前置端口失败".to_string())?;
      let xray_cfg = build_xray_config_full(
        &[],
        Some((relay_spec, xray_port)),
        bypass_iface.as_deref(),
      )?;
      let xray_path =
        runtime_dir(app)?.join(format!("xray-chain-test-{}.json", uuid::Uuid::new_v4().simple()));
      let xray_bytes = serde_json::to_vec_pretty(&xray_cfg)
        .map_err(|e| format!("序列化 Xray 链式配置失败: {e}"))?;
      std::fs::write(&xray_path, xray_bytes)
        .map_err(|e| format!("写入 Xray 链式配置失败: {e}"))?;
      let (xchild, x_stderr) = match spawn_xray_process(&xray_bin, &xray_path) {
        Ok(c) => c,
        Err(err) => {
          let _ = std::fs::remove_file(&xray_path);
          return Err(err);
        }
      };
      let mut xguard = TempSidecarGuard::new(xchild, xray_path);
      wait_port_ready(xray_port, xguard.child_mut(), &x_stderr, "xray").await?;
      _temp_xray_guard = Some(xguard);
      RelayOutboundSpec {
        outbound: build_manual_proxy_outbound(
          &format!("http://127.0.0.1:{xray_port}"),
          "out_relay",
          None,
          None,
        )?,
        bypass_tun: false,
        label: relay_spec.label.clone(),
      }
    } else {
      relay_spec.clone()
    };

    let chained = [(port, &chain_spec)];
    let cfg_json = build_singbox_config_full(
      &[],
      Some(&sb_relay_spec),
      None,
      &chained,
      if relay_is_xray { None } else { bypass_iface.as_deref() },
    );
    let cfg_path =
      runtime_dir(app)?.join(format!("sing-box-chain-test-{}.json", uuid::Uuid::new_v4().simple()));
    let cfg_bytes =
      serde_json::to_vec_pretty(&cfg_json).map_err(|e| format!("序列化链式测速配置失败: {e}"))?;
    std::fs::write(&cfg_path, cfg_bytes)
      .map_err(|e| format!("写入链式测速配置失败: {e}"))?;

    let (child, sb_stderr) = match spawn_singbox_process(&sb_bin, &cfg_path) {
      Ok(c) => c,
      Err(err) => {
        let _ = std::fs::remove_file(&cfg_path);
        return Err(err);
      }
    };
    let mut sb_guard = TempSidecarGuard::new(child, cfg_path);
    wait_port_ready(port, sb_guard.child_mut(), &sb_stderr, "sing-box").await?;

    let local_proxy = format!("http://127.0.0.1:{port}");
    check_chain_target(relay_spec, entry_url, &local_proxy).await
  }

  async fn check_chain_target(
    relay_spec: &RelayOutboundSpec,
    entry_url: &str,
    local_proxy: &str,
  ) -> Result<crate::platform::ProxyTestResult, String> {
    let (res, exit_info) = tokio::join!(
      crate::platform::test_account_proxy(entry_url, local_proxy),
      crate::platform::probe_proxy_exit_ip(local_proxy)
    );

    let mut result = res?;
    let route_tag = format!("中转({}) → 落地代理", relay_spec.label);
    result.route_label = Some(route_tag.clone());
    if let Some((ip, loc)) = exit_info {
      let loc_part = loc
        .as_ref()
        .map(|l| format!(" ({l})"))
        .unwrap_or_default();
      result.exit_ip = Some(ip.clone());
      result.exit_location = loc;
      result.message = format!("{route_tag} · {} · 出口 {ip}{loc_part}", result.message);
    } else {
      result.message = format!("{route_tag} · {}", result.message);
    }
    Ok(result)
  }

  pub async fn test_subscription_nodes_temp(
    app: &AppHandle,
    nodes: &[SubscriptionNode],
    bypass_tun: bool,
    report: &(dyn Fn(&str, &Result<(u64, String, bool), String>) + Sync),
  ) -> Result<Vec<(String, String, Result<(u64, String, bool), String>)>, String> {
    // 未受支持的传输方式不放进测速进程，直接返回原因。
    let unsupported_results: Vec<(String, String, Result<(u64, String, bool), String>)> = nodes
      .iter()
      .filter(|n| n.enabled)
      .filter_map(|n| {
        n.unsupported.as_ref().map(|reason| {
          (
            n.id.clone(),
            format!("[{}] {}", n.protocol.to_ascii_uppercase(), n.name),
            Err(format!("不支持：{reason}")),
          )
        })
      })
      .collect();
    let active: Vec<&SubscriptionNode> = nodes.iter().filter(|n| is_runnable_node(n)).collect();
    if active.is_empty() {
      return Ok(unsupported_results);
    }

    let mut bypass_failed_reason: Option<String> = None;
    let bypass_iface = if bypass_tun {
      match detect_physical_bypass_interface_cached().await {
        BypassIfaceProbe::Found(iface) => Some(iface),
        BypassIfaceProbe::NoTunActive => None,
        BypassIfaceProbe::Failed(reason) => {
          bypass_failed_reason = Some(reason);
          None
        }
      }
    } else {
      None
    };

    let bypass_tag = if bypass_iface.is_some() {
      "（已绕过 TUN）".to_string()
    } else if let Some(ref reason) = bypass_failed_reason {
      format!("（未绕过 TUN：{reason}）")
    } else {
      String::new()
    };

    // Prefer native URLTest on exactly the same outbound as the live runtime.
    // Only unsupported transports need the local sing-box/Xray bridge.
    let mut native = Vec::new();
    let mut fallback = Vec::new();
    let mut proxies = Vec::new();
    for node in &active {
      let id = u16::try_from(native.len() + 1).map_err(|_| "测速节点数过多")?;
      if let Some(out) = mihomo_runtime::proxy(&node.outbound, &format!("n{id}"), bypass_iface.as_deref()) {
        proxies.push(out);
        native.push((*node, id));
      } else {
        fallback.push(*node);
      }
    }
    let native_batch = if proxies.is_empty() {
      None
    } else {
      mihomo_delay::Batch::launch(mihomo_delay::config_for(proxies), &[]).await.ok()
    };
    if native_batch.is_none() {
      fallback.extend(native.drain(..).map(|(node, _)| node));
    }
    let sb_active: Vec<&SubscriptionNode> = fallback
      .iter()
      .copied()
      .filter(|n| !is_xray_node(n))
      .collect();
    let xray_active: Vec<&SubscriptionNode> = fallback
      .iter()
      .copied()
      .filter(|n| is_xray_node(n))
      .collect();

    let sb_port_count = if sb_active.is_empty() { 0 } else { 1 + sb_active.len() };
    let xray_port_count = xray_active.len();
    let all_test_ports = allocate_free_ports(sb_port_count + xray_port_count)?;
    let (sb_ports_slice, xray_ports_slice) = all_test_ports.split_at(sb_port_count);
    let sb_ports = sb_ports_slice.to_vec();
    let xray_ports = xray_ports_slice.to_vec();

    // One isolated controller and a shared concurrency budget for both transports.
    let delay_ports = if sb_ports.is_empty() { &all_test_ports[..] } else { &all_test_ports[1..] };
    let delay_batch = if delay_ports.is_empty() {
      None
    } else {
      mihomo_delay::Batch::start(delay_ports).await.ok()
    };
    let sb_client = delay_batch.as_ref().map(mihomo_delay::Batch::client);
    let xray_client = sb_client.clone();
    let sb_budget = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
    let xray_budget = sb_budget.clone();
    let native_budget = sb_budget.clone();
    let native_tag = bypass_tag.clone();
    let run_native = async move {
      use futures_util::{stream, StreamExt};
      let Some(batch) = native_batch else { return Vec::new() };
      let client = batch.client();
      let jobs = native.into_iter().map(|(node, id)| {
        (node.id.clone(), format!("[{}] {}", node.protocol.to_ascii_uppercase(), node.name), id)
      }).collect::<Vec<_>>();
      stream::iter(jobs).map(|(node_id, label, id)| {
        let permit = native_budget.clone();
        let client = client.clone();
        let suffix = native_tag.clone();
        async move {
          let _permit = permit.acquire_owned().await;
          let result = mihomo_delay::measure(Some(&client), id, Duration::from_secs(8)).await
            .map(|(ms, detail, blocked)| (ms, format!("{detail}{suffix}"), blocked));
          report(&node_id, &result);
          (node_id, label, result)
        }
      }).buffer_unordered(6).collect::<Vec<_>>().await
    };
    let sb_active_for_task = sb_active.clone();
    let xray_active_for_task = xray_active.clone();
    let bypass_iface_sb = bypass_iface.clone();
    let bypass_iface_xray = bypass_iface.clone();
    let bypass_tag_sb = bypass_tag.clone();
    let bypass_tag_xray = bypass_tag.clone();

    let run_sb_fut = async move {
      if sb_active_for_task.is_empty() {
        return Ok::<Vec<(String, String, Result<(u64, String, bool), String>)>, String>(Vec::new());
      }
      let bin = resolve_singbox_binary()?;
      let ports = sb_ports;
      let (clash_api_port, inbound_ports) = ports
        .split_first()
        .map(|(api, rest)| (*api, rest.to_vec()))
        .ok_or_else(|| "分配本地测速端口失败".to_string())?;
      let mut cfg_json = build_singbox_test_config(&sb_active_for_task, clash_api_port, bypass_iface_sb.as_deref());
      add_rtt_test_inbounds(&mut cfg_json, &inbound_ports);
      let cfg_path =
        runtime_dir(app)?.join(format!("sing-box-test-{}.json", uuid::Uuid::new_v4().simple()));
      let cfg_bytes =
        serde_json::to_vec_pretty(&cfg_json).map_err(|e| format!("序列化测速配置失败: {e}"))?;
      std::fs::write(&cfg_path, cfg_bytes)
        .map_err(|e| format!("写入测速配置失败: {e}"))?;

      let (child, sb_stderr) = match spawn_singbox_process(&bin, &cfg_path) {
        Ok(c) => c,
        Err(err) => {
          let _ = std::fs::remove_file(&cfg_path);
          return Err(err);
        }
      };
      let mut sb_guard = TempSidecarGuard::new(child, cfg_path);
      wait_ports_ready(&ports, sb_guard.child_mut(), &sb_stderr, "sing-box").await?;

      // Keep sidecar probes below the pool-level scheduler limit. A burst of
      // slow or rate-limited nodes should not exhaust sockets and make healthy
      // nodes look unavailable.
      let sem = sb_budget;
      let mut tasks = Vec::with_capacity(sb_active_for_task.len());
      for (node, port) in sb_active_for_task.iter().zip(inbound_ports.iter().copied()) {
        let node_id = node.id.clone();
        let label = format!("[{}] {}", node.protocol.to_ascii_uppercase(), node.name);
        let name_low = node.name.to_ascii_lowercase();
        let stale_xhttp_hint = !is_xray_node(node)
          && node.outbound.get("transport").is_none()
          && (name_low.contains("xhttp") || name_low.contains("splithttp"));
        let permit_sem = std::sync::Arc::clone(&sem);
        let suffix = bypass_tag_sb.clone();
        let client = sb_client.clone();
        tasks.push(async move {
          let _permit = permit_sem.acquire_owned().await;
          let res = mihomo_delay::measure(client.as_ref(), port, Duration::from_secs(6))
            .await
            .map(|(latency_ms, message, target_blocked)| {
              (latency_ms, format!("{message}{suffix}"), target_blocked)
            })
            .map_err(|err| {
              if stale_xhttp_hint {
                format!("{err}（疑似旧版导入缺少 XHTTP 参数，请刷新订阅或重新导入 Clash 配置）")
              } else {
                err
              }
            });
          report(&node_id, &res);
          (node_id, label, res)
        });
      }
      let sb_out = futures_util::future::join_all(tasks).await;
      sb_guard.stop();
      Ok(sb_out)
    };

    let run_xray_fut = async move {
      if xray_active_for_task.is_empty() {
        return Ok::<Vec<(String, String, Result<(u64, String, bool), String>)>, String>(Vec::new());
      }
      let bin = resolve_xray_binary()?;
      let inbound_ports = xray_ports;
      let entries: Vec<(u16, &SubscriptionNode, bool)> = inbound_ports
        .iter()
        .copied()
        .zip(xray_active_for_task.iter().copied())
        .map(|(p, n)| (p, n, bypass_tun))
        .collect();
      let cfg_json = build_xray_config_full(&entries, None, bypass_iface_xray.as_deref())?;
      let cfg_path = runtime_dir(app)?.join(format!("xray-test-{}.json", uuid::Uuid::new_v4().simple()));
      let cfg_bytes = serde_json::to_vec_pretty(&cfg_json)
        .map_err(|e| format!("序列化 Xray 测速配置失败: {e}"))?;
      std::fs::write(&cfg_path, cfg_bytes)
        .map_err(|e| format!("写入 Xray 测速配置失败: {e}"))?;

      let (child, stderr_buf) = match spawn_xray_process(&bin, &cfg_path) {
        Ok(c) => c,
        Err(err) => {
          let _ = std::fs::remove_file(&cfg_path);
          return Err(err);
        }
      };
      let mut xray_guard = TempSidecarGuard::new(child, cfg_path);
      wait_ports_ready(&inbound_ports, xray_guard.child_mut(), &stderr_buf, "xray").await?;

      let sem = xray_budget;
      let mut tasks = Vec::with_capacity(xray_active_for_task.len());
      for (node, port) in xray_active_for_task.iter().zip(inbound_ports.iter().copied()) {
        let node_id = node.id.clone();
        let label = format!("[{}] {}", node.protocol.to_ascii_uppercase(), node.name);
        let permit_sem = std::sync::Arc::clone(&sem);
        let suffix = bypass_tag_xray.clone();
        let client = xray_client.clone();
        tasks.push(async move {
          let _permit = permit_sem.acquire_owned().await;
          let res = mihomo_delay::measure(client.as_ref(), port, Duration::from_secs(8))
            .await
            .map(|(latency_ms, message, target_blocked)| {
              (latency_ms, format!("{message}{suffix}"), target_blocked)
            });
          report(&node_id, &res);
          (node_id, label, res)
        });
      }
      let mut xray_out = futures_util::future::join_all(tasks).await;
      xray_guard.stop();
      let stderr_hint = stderr_buf.lock().ok().and_then(|bytes| {
        let raw = String::from_utf8_lossy(&bytes);
        let line = raw
          .lines()
          .map(str::trim)
          .find(|l| {
            !l.is_empty()
              && (l.contains("error")
                || l.contains("Error")
                || l.contains("failed")
                || l.contains("BindError"))
          })
          .or_else(|| raw.lines().map(str::trim).find(|l| !l.is_empty()))?;
        let compact: String = line.chars().take(120).collect();
        if compact.is_empty() { None } else { Some(compact) }
      });
      if let Some(hint) = stderr_hint {
        for (_, _, res) in &mut xray_out {
          if let Err(msg) = res {
            *msg = format!("{msg}（Xray: {hint}）");
          }
        }
      }
      Ok(xray_out)
    };

    let (mut results, sb_res, xray_res) = tokio::join!(run_native, run_sb_fut, run_xray_fut);
    let mut first_err: Option<String> = None;
    let sb_err = sb_res.as_ref().err().cloned();
    let xray_err = xray_res.as_ref().err().cloned();
    if let Ok(list) = sb_res {
      results.extend(list);
    }
    if let Ok(list) = xray_res {
      results.extend(list);
    }
    if let Some(err) = sb_err {
      first_err = Some(err.clone());
      if !sb_active.is_empty() {
        for node in &sb_active {
          results.push((
            node.id.clone(),
            format!("[{}] {}", node.protocol.to_ascii_uppercase(), node.name),
            Err(err.clone()),
          ));
        }
      }
    }
    if let Some(err) = xray_err {
      if first_err.is_none() {
        first_err = Some(err.clone());
      }
      if !xray_active.is_empty() {
        for node in &xray_active {
          results.push((
            node.id.clone(),
            format!("[{}] {}", node.protocol.to_ascii_uppercase(), node.name),
            Err(err.clone()),
          ));
        }
      }
    }
    if results.is_empty() && !active.is_empty() {
      if let Some(err) = first_err {
        return Err(err);
      }
    }
    results.extend(unsupported_results);
    Ok(results)
  }
}

#[cfg(desktop)]
#[allow(unused_imports)]
pub use desktop_runtime::{
  get_chained_account_proxy, get_pool_local_nodes, get_pool_local_proxies, get_relay_local_proxy,
  probe_chained_proxy_temp, shutdown_all, sync_pools, sync_runtime, take_last_bypass_warning,
  test_subscription_nodes_temp,
};

#[cfg(not(desktop))]
pub fn get_pool_local_nodes(_pool_id: &str) -> Vec<PoolLocalNode> {
  Vec::new()
}

#[cfg(not(desktop))]
pub fn get_pool_local_proxies(_pool_id: &str) -> Vec<Url> {
  Vec::new()
}

#[cfg(not(desktop))]
pub fn get_chained_account_proxy(_account_uuid: &str) -> Option<Url> {
  None
}

#[cfg(not(desktop))]
#[allow(dead_code)]
pub fn get_relay_local_proxy() -> Option<Url> {
  None
}

#[cfg(not(desktop))]
pub async fn probe_chained_proxy_temp(
  _app: &tauri::AppHandle,
  _relay_spec: &RelayOutboundSpec,
  _landing_url: &str,
  _entry_url: &str,
) -> Result<crate::platform::ProxyTestResult, String> {
  Err("当前平台不支持内置 sing-box 二级链式代理测试".to_string())
}

#[cfg(not(desktop))]
pub fn shutdown_all() {}

#[cfg(not(desktop))]
#[allow(dead_code)]
pub fn take_last_bypass_warning() -> Option<String> {
  None
}

#[cfg(all(test, desktop))]
mod tests {
  use super::*;

  #[test]
  fn parse_clash_yaml_supports_all_major_protocols() {
    let yaml = r#"
proxies:
  - name: "美国-VLESS"
    type: vless
    server: us.example.com
    port: 443
    uuid: 11111111-2222-3333-4444-555555555555
    tls: true
    servername: sni.example.com
    client-fingerprint: chrome
    reality-opts:
      public-key: AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA
      short-id: abcd
  - name: "日本-VMess"
    type: vmess
    server: jp.example.com
    port: 8443
    uuid: 22222222-2222-3333-4444-555555555555
    alterId: 0
    cipher: auto
    tls: true
    network: ws
    ws-opts:
      path: /ws
      headers:
        Host: jp.example.com
  - name: "香港-SS"
    type: ss
    server: hk.example.com
    port: 8388
    cipher: aes-256-gcm
    password: secret
  - name: "新加坡-Trojan"
    type: trojan
    server: sg.example.com
    port: 443
    password: tpass
    sni: sg.example.com
  - name: "美西-HY2"
    type: hysteria2
    server: hy.example.com
    port: 443
    password: hpass
    sni: hy.example.com
  - name: "韩国-TUIC"
    type: tuic
    server: kr.example.com
    port: 443
    uuid: 33333333-2222-3333-4444-555555555555
    password: kpass
    sni: kr.example.com
"#;
    let nodes = parse_subscription_content(yaml).unwrap();
    assert_eq!(nodes.len(), 6);
    assert_eq!(nodes[0].protocol, "vless");
    assert_eq!(nodes[1].protocol, "vmess");
    assert_eq!(nodes[2].protocol, "ss");
    assert_eq!(nodes[3].protocol, "trojan");
    assert_eq!(nodes[4].protocol, "hysteria2");
    assert_eq!(nodes[5].protocol, "tuic");

    let cfg = build_singbox_config(
      &nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (18000 + i as u16, n, true))
        .collect::<Vec<_>>(),
      None,
    );
    assert_eq!(cfg["inbounds"].as_array().unwrap().len(), 6);
    assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 7);
    assert_eq!(cfg["route"]["rules"].as_array().unwrap().len(), 6);

    if let Ok(bin) = desktop_runtime::resolve_singbox_binary() {
      let tmp = std::env::temp_dir().join(format!("singbox-test-{}.json", uuid::Uuid::new_v4()));
      std::fs::write(&tmp, serde_json::to_vec_pretty(&cfg).unwrap()).unwrap();
      let status = std::process::Command::new(&bin)
        .arg("check")
        .arg("-c")
        .arg(&tmp)
        .status()
        .unwrap();
      let _ = std::fs::remove_file(&tmp);
      assert!(status.success(), "sing-box check failed for generated config");
    }
  }

  #[test]
  fn clash_xhttp_vless_is_parsed_for_xray_with_opts() {
    let yaml = r#"
proxies:
  - { name: SG-XHTTP-Reality, type: vless, server: sg.example.com, port: 443, uuid: 11111111-2222-3333-4444-555555555555, network: xhttp, tls: true, servername: www.apple.com, client-fingerprint: ios, reality-opts: { public-key: AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA, short-id: abcd, spider-x: /home }, xhttp-opts: { path: /x, host: cdn.example.com, mode: auto, no-sse-header: true, x-padding-bytes: "100-200" } }
  - { name: US-Vision, type: vless, server: us.example.com, port: 443, uuid: 11111111-2222-3333-4444-555555555555, network: tcp, flow: xtls-rprx-vision, tls: true, servername: www.apple.com, reality-opts: { public-key: AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA, short-id: abcd } }
  - { name: JP-WS, type: vless, server: jp.example.com, port: 443, uuid: 11111111-2222-3333-4444-555555555555, network: ws, tls: true, ws-opts: { path: /ws } }
"#;
    let nodes = parse_subscription_content(yaml).expect("parse clash yaml");
    let by_name = |n: &str| nodes.iter().find(|x| x.name == n).expect(n).clone();

    let xhttp = by_name("SG-XHTTP-Reality");
    assert_eq!(xhttp.unsupported, None);
    assert!(is_runnable_node(&xhttp));
    assert!(is_xray_node(&xhttp));
    assert_eq!(xhttp.outbound["transport"]["type"], "xhttp");
    assert_eq!(xhttp.outbound["transport"]["path"], "/x");
    assert_eq!(xhttp.outbound["transport"]["host"], "cdn.example.com");
    assert_eq!(xhttp.outbound["transport"]["mode"], "auto");
    assert_eq!(xhttp.outbound["transport"]["extra"]["noSSEHeader"], true);
    assert_eq!(xhttp.outbound["transport"]["extra"]["xPaddingBytes"], "100-200");

    let vision = by_name("US-Vision");
    assert_eq!(vision.unsupported, None);
    assert!(is_runnable_node(&vision));
    assert!(!is_xray_node(&vision));

    let ws = by_name("JP-WS");
    assert_eq!(ws.unsupported, None);
    assert!(!is_xray_node(&ws));
    assert_eq!(ws.outbound["transport"]["type"], "ws");
  }

  #[test]
  fn uri_xhttp_vless_is_supported_while_httpupgrade_stays_unsupported() {
    let xhttp = parse_uri_line(
      "vless://11111111-2222-3333-4444-555555555555@sg.example.com:443?security=reality&pbk=AAAA&sid=ab&sni=www.apple.com&spx=%2Fsp&type=xhttp&path=%2Fx&mode=auto#SG-XHTTP",
    )
    .expect("parse xhttp uri");
    assert_eq!(xhttp.unsupported, None);
    assert!(is_runnable_node(&xhttp));
    assert!(is_xray_node(&xhttp));
    assert_eq!(xhttp.outbound["transport"]["type"], "xhttp");
    assert_eq!(xhttp.outbound["transport"]["path"], "/x");
    assert_eq!(xhttp.outbound["transport"]["mode"], "auto");

    let tcp = parse_uri_line(
      "vless://11111111-2222-3333-4444-555555555555@us.example.com:443?security=reality&pbk=AAAA&sid=ab&sni=www.apple.com&type=tcp&flow=xtls-rprx-vision#US-TCP",
    )
    .expect("parse tcp uri");
    assert_eq!(tcp.unsupported, None);
    assert!(!is_xray_node(&tcp));

    let upgrade = parse_uri_line(
      "vless://11111111-2222-3333-4444-555555555555@hk.example.com:443?security=tls&type=httpupgrade#HK-UP",
    )
    .expect("parse httpupgrade uri");
    assert_eq!(upgrade.unsupported.as_deref(), Some("暂不支持 HTTPUPGRADE 传输"));
    assert!(!is_runnable_node(&upgrade));
  }

  #[test]
  fn xray_generated_config_passes_xray_test_check() {
    let vless_xhttp = parse_uri_line(
      "vless://11111111-2222-3333-4444-555555555555@sg.example.com:443?security=reality&pbk=sCYo9mW-tQ4W4nV2fG0M_x8Z7Y5x4W3v2U1t0S9r8Q4&sid=abcd&sni=www.apple.com&fp=chrome&type=xhttp&path=%2Fx&host=cdn.example.com&mode=auto#SG-XHTTP",
    )
    .expect("vless xhttp");
    let trojan_xhttp = parse_uri_line(
      "trojan://secretpass@tr.example.com:443?security=tls&sni=tr.example.com&type=xhttp&path=%2Ftr#TR-XHTTP",
    )
    .expect("trojan xhttp");
    let vmess_payload = serde_json::json!({
      "v": "2",
      "ps": "VM-XHTTP",
      "add": "vm.example.com",
      "port": 443,
      "id": "11111111-2222-3333-4444-555555555555",
      "aid": 0,
      "scy": "auto",
      "net": "xhttp",
      "path": "/vm",
      "host": "vm.example.com",
      "mode": "packet-up",
      "tls": "tls",
      "sni": "vm.example.com"
    });
    let vmess_b64 = base64::engine::general_purpose::STANDARD
      .encode(serde_json::to_string(&vmess_payload).unwrap().as_bytes());
    let vmess_xhttp = parse_uri_line(&format!("vmess://{vmess_b64}")).expect("vmess xhttp");

    let cfg = build_xray_config_full(
      &[
        (29101, &vless_xhttp, true),
        (29102, &trojan_xhttp, false),
        (29103, &vmess_xhttp, true),
      ],
      None,
      Some("en0"),
    )
    .expect("build xray config");

    assert_eq!(cfg["inbounds"].as_array().unwrap().len(), 3);
    assert_eq!(cfg["routing"]["rules"].as_array().unwrap().len(), 4);
    assert_eq!(cfg["outbounds"][0]["streamSettings"]["network"], "xhttp");
    assert_eq!(cfg["outbounds"][0]["streamSettings"]["security"], "reality");
    assert_eq!(cfg["outbounds"][0]["streamSettings"]["sockopt"]["interface"], "en0");
    assert_eq!(cfg["outbounds"][0]["streamSettings"]["sockopt"]["domainStrategy"], "UseIPv4");
    assert!(cfg["outbounds"][1]["streamSettings"].get("sockopt").is_none());
    assert_eq!(cfg["dns"]["tag"], "dns_out");
    assert_eq!(cfg["dns"]["queryStrategy"], "UseIPv4");

    #[cfg(desktop)]
    if let Ok(bin) = desktop_runtime::resolve_xray_binary() {
      let tmp_dir = std::env::temp_dir().join(format!("xray-check-dir-{}", uuid::Uuid::new_v4()));
      std::fs::create_dir_all(&tmp_dir).unwrap();
      let tmp = tmp_dir.join("cfg.json");
      std::fs::write(&tmp, serde_json::to_vec_pretty(&cfg).unwrap()).unwrap();
      let out = std::process::Command::new(&bin)
        .current_dir(&tmp_dir)
        .arg("run")
        .arg("-test")
        .arg("-c")
        .arg(&tmp)
        .output()
        .unwrap();
      let _ = std::fs::remove_dir_all(&tmp_dir);
      assert!(
        out.status.success(),
        "xray -test failed: {}",
        String::from_utf8_lossy(&out.stderr)
      );
    }
  }

  #[test]
  fn disabled_or_unsupported_nodes_are_not_runnable() {
    let mut node = make_node("vless", "n".to_string(), "h".to_string(), 443, json!({}));
    assert!(is_runnable_node(&node));
    node.enabled = false;
    assert!(!is_runnable_node(&node));
    node.enabled = true;
    node.unsupported = Some("x".to_string());
    assert!(!is_runnable_node(&node));
  }

  #[test]
  fn rtt_status_classifies_target_restrictions_separately() {
    for status in [200, 301, 302, 307, 407] {
      assert!(!is_usable_rtt_status(status));
    }
    for status in [403, 429, 451] {
      assert!(is_target_access_restriction_status(status));
      assert!(!is_usable_rtt_status(status));
    }
    assert!(is_usable_rtt_status(204));
    assert!(!is_usable_rtt_status(500));
  }

  #[test]
  fn rtt_targets_use_https_port_443() {
    for (host, path) in RTT_TEST_TARGETS {
      assert_eq!(*path, "/generate_204");
      let target = Url::parse(&format!("{host}{path}")).expect("valid RTT target URL");
      assert_eq!(target.scheme(), "https");
      assert_eq!(target.port_or_known_default(), Some(443));
    }
  }

  #[test]
  fn rtt_test_inbounds_route_each_port_to_its_node() {
    let a = make_node("ss", "a".to_string(), "a.example.com".to_string(), 1, json!({"type": "shadowsocks"}));
    let b = make_node("ss", "b".to_string(), "b.example.com".to_string(), 2, json!({"type": "shadowsocks"}));
    let mut cfg = build_singbox_test_config(&[&a, &b], 19000, None);
    add_rtt_test_inbounds(&mut cfg, &[21001, 21002]);
    assert_eq!(cfg["inbounds"][1]["type"], "mixed");
    assert_eq!(cfg["inbounds"][1]["listen"], "127.0.0.1");
    assert_eq!(cfg["inbounds"][1]["listen_port"], 21002);
    assert_eq!(cfg["route"]["rules"][1]["inbound"][0], "in_1");
    assert_eq!(cfg["route"]["rules"][1]["outbound"], "out_1");
    assert_eq!(cfg["route"]["final"], "direct");
    assert_eq!(cfg["outbounds"][1]["tag"], "out_1");
  }

  const TEST_RTT_TARGETS: &[(&str, &str)] = &[
    ("http://rtt-test-1.invalid", "/generate_204"),
    ("http://rtt-test-2.invalid", "/generate_204"),
    ("http://rtt-test-3.invalid", "/"),
  ];

  /// 本地假 HTTP 代理，用来验证测速的状态、超时和往返计时。
  async fn spawn_fake_tunnel_proxy(mode: &'static str) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
      for _ in 0..TEST_RTT_TARGETS.len() {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 1024];
        let mut pending = Vec::new();
        loop {
          let n = sock.read(&mut buf).await.unwrap_or(0);
          if n == 0 {
            break;
          }
          pending.extend_from_slice(&buf[..n]);
          if pending.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
          }
        }
        if mode == "silent" {
          tokio::time::sleep(Duration::from_secs(5)).await;
          continue;
        }
        if mode == "drop" {
          continue;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
        if mode == "slow-body" {
          sock
            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
          // Let the server accept the second HEAD without waiting on the first socket.
          tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let _ = sock.write_all(b"body").await;
          });
          continue;
        }
        let response = if mode == "blocked" {
          b"HTTP/1.1 403 Forbidden\r\n\r\n".as_slice()
        } else {
          b"HTTP/1.1 204 No Content\r\n\r\n".as_slice()
        };
        sock.write_all(response).await.unwrap();
      }
    });
    port
  }

  #[tokio::test]
  async fn tunnel_rtt_sends_https_to_the_selected_proxy() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
      let (mut socket, _) = listener.accept().await.unwrap();
      let mut request = Vec::new();
      while !request.ends_with(b"\r\n\r\n") && request.len() < 8192 {
        request.push(socket.read_u8().await.unwrap());
      }
      assert!(request.starts_with(b"CONNECT rtt.invalid:443 HTTP/"));
      socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await.unwrap();
    });
    let targets = &[("https://rtt.invalid", "/generate_204")];
    assert!(measure_tunnel_rtt_with_targets(port, Duration::from_secs(2), targets).await.is_err());
    tokio::time::timeout(Duration::from_secs(2), server).await.unwrap().unwrap();
  }

  #[tokio::test]
  async fn tunnel_rtt_measures_round_trip_on_open_connection() {
    let port = spawn_fake_tunnel_proxy("ok").await;
    let result = measure_tunnel_rtt_with_targets(port, Duration::from_secs(3), TEST_RTT_TARGETS)
      .await
      .expect("rtt");
    assert!((40..400).contains(&result.latency_ms), "rtt {}ms", result.latency_ms);
    assert!(!result.target_blocked);
  }

  #[tokio::test]
  async fn tunnel_rtt_ignores_response_body_download_time() {
    let port = spawn_fake_tunnel_proxy("slow-body").await;
    let result = measure_tunnel_rtt_with_targets(port, Duration::from_secs(3), TEST_RTT_TARGETS)
      .await
      .expect("rtt");
    assert!(result.latency_ms < 250, "rtt {}ms included response body", result.latency_ms);
  }

  #[tokio::test]
  async fn tunnel_rtt_reports_dropped_connection() {
    let port = spawn_fake_tunnel_proxy("drop").await;
    let err = measure_tunnel_rtt_with_targets(port, Duration::from_secs(3), TEST_RTT_TARGETS)
      .await
      .unwrap_err();
    assert!(err.contains("中断或拒绝"), "{err}");
  }

  #[tokio::test]
  async fn tunnel_rtt_reports_timeout() {
    let port = spawn_fake_tunnel_proxy("silent").await;
    let err = measure_tunnel_rtt_with_targets(port, Duration::from_millis(300), TEST_RTT_TARGETS)
      .await
      .unwrap_err();
    assert_eq!(err, "节点连接超时");
  }

  #[tokio::test]
  async fn tunnel_rtt_marks_all_target_restrictions_without_marking_node_healthy() {
    let port = spawn_fake_tunnel_proxy("blocked").await;
    let result = measure_tunnel_rtt_with_targets(port, Duration::from_secs(3), TEST_RTT_TARGETS)
      .await
      .expect("target restriction result");
    assert!(result.target_blocked);
    assert_eq!(result.target_status, Some(403));
  }

  #[test]
  fn parse_base64_uri_list_supports_ss_vless_vmess_hy2() {
    let vmess_json = json!({
      "v": "2",
      "ps": "日本WS",
      "add": "jp.vmess.com",
      "port": "443",
      "id": "11111111-1111-1111-1111-111111111111",
      "aid": "0",
      "net": "ws",
      "host": "jp.vmess.com",
      "path": "/chat",
      "tls": "tls"
    })
    .to_string();
    let vmess_b64 = base64::engine::general_purpose::STANDARD.encode(vmess_json.as_bytes());
    let ss_creds = base64::engine::general_purpose::STANDARD.encode(b"aes-128-gcm:pass123");
    let raw_uris = format!(
      "vmess://{vmess_b64}\nss://{ss_creds}@hk.ss.com:8388#%E9%A6%99%E6%B8%AFSS\nvless://11111111-2222-3333-4444-555555555555@us.vless.com:443?security=reality&pbk=pk1&sid=s1&sni=example.com&fp=chrome#US-Reality\nhy2://mypass@sg.hy2.com:443?sni=sg.hy2.com#SG-HY2"
    );
    let encoded_sub = base64::engine::general_purpose::STANDARD.encode(raw_uris.as_bytes());
    let nodes = parse_subscription_content(&encoded_sub).unwrap();
    assert_eq!(nodes.len(), 4);
    assert_eq!(nodes[0].name, "日本WS");
    assert_eq!(nodes[1].name, "香港SS");
    assert_eq!(nodes[2].name, "US-Reality");
    assert_eq!(nodes[3].protocol, "hysteria2");
  }

  #[test]
  fn parse_macos_bypass_interface_detects_physical_after_tun() {
    let with_tun = "\
Routing tables
Internet:
Destination        Gateway            Flags               Netif Expire
default            link#27            UCSg                utun7
default            link#22            UCSIg               utun4
default            10.92.9.1          UGScIg                en7
";
    assert_eq!(
      parse_macos_bypass_interface(with_tun),
      Some("en7".to_string())
    );

    let without_tun = "\
Internet:
Destination        Gateway            Flags               Netif Expire
default            192.168.1.1        UGScIg                en0
";
    assert_eq!(parse_macos_bypass_interface(without_tun), None);
  }

  #[test]
  fn parse_windows_bypass_interface_detects_physical_after_wintun() {
    let with_wintun = r#"[
      {"Name":"Shadowrocket","Desc":"Wintun Userspace Tunnel","Virtual":true,"Gw":"0.0.0.0"},
      {"Name":"Ethernet","Desc":"Realtek PCIe GbE","Virtual":false,"Gw":"192.168.1.1"}
    ]"#;
    assert_eq!(
      parse_windows_bypass_interface(with_wintun),
      Some("Ethernet".to_string())
    );

    let direct_only = r#"{"Name":"WLAN","Desc":"Intel Wi-Fi","Virtual":false,"Gw":"192.168.1.1"}"#;
    assert_eq!(parse_windows_bypass_interface(direct_only), None);
  }

  #[test]
  fn parse_macos_bypass_interface_detects_split_route_tun() {
    let clash_verge_split = "\
Routing tables

Internet:
Destination        Gateway            Flags               Netif Expire
default            192.168.1.1        UGScg                 en1
1                  198.18.0.1         UGSc             utun1024
2/7                198.18.0.1         UGSc             utun1024
4/6                198.18.0.1         UGSc             utun1024
8/5                198.18.0.1         UGSc             utun1024
16/4               198.18.0.1         UGSc             utun1024
32/3               198.18.0.1         UGSc             utun1024
64/2               198.18.0.1         UGSc             utun1024
128.0/1            198.18.0.1         UGSc             utun1024
";
    assert_eq!(
      parse_macos_bypass_interface(clash_verge_split),
      Some("en1".to_string())
    );

    let openvpn_split = "\
Internet:
Destination        Gateway            Flags               Netif Expire
default            192.168.1.1        UGScg                 en0
0/1                10.8.0.1           UGSc                utun3
128.0/1            10.8.0.1           UGSc                utun3
";
    assert_eq!(
      parse_macos_bypass_interface(openvpn_split),
      Some("en0".to_string())
    );

    let narrow_vpn = "\
Internet:
Destination        Gateway            Flags               Netif Expire
default            192.168.1.1        UGScg                 en0
100.64/10          link#18            UCS                 utun4
10/8               10.0.0.1           UGSc                utun5
";
    assert_eq!(parse_macos_bypass_interface(narrow_vpn), None);

    let scoped_split = "\
Internet:
Destination        Gateway            Flags               Netif Expire
default            192.168.1.1        UGScg                 en0
128.0/1            198.18.0.1         UGScI            utun1024
";
    assert_eq!(parse_macos_bypass_interface(scoped_split), None);
  }

  #[test]
  fn parse_windows_bypass_interface_detects_split_route_tun() {
    let clash_split = r#"[
      {"Name":"WLAN","Desc":"Intel Wi-Fi","Virtual":false,"Gw":"192.168.1.1","Prefix":"0.0.0.0/0"},
      {"Name":"Mihomo","Desc":"Wintun Userspace Tunnel","Virtual":false,"Gw":"198.18.0.1","Prefix":"0.0.0.0/1"},
      {"Name":"Mihomo","Desc":"Wintun Userspace Tunnel","Virtual":false,"Gw":"198.18.0.1","Prefix":"128.0.0.0/1"}
    ]"#;
    assert_eq!(
      parse_windows_bypass_interface(clash_split),
      Some("WLAN".to_string())
    );

    let narrow_only = r#"[
      {"Name":"Ethernet","Desc":"Realtek PCIe GbE","Virtual":false,"Gw":"192.168.1.1","Prefix":"0.0.0.0/0"},
      {"Name":"Tailscale","Desc":"Tailscale Tunnel","Virtual":true,"Gw":"0.0.0.0","Prefix":"100.64.0.0/10"}
    ]"#;
    assert_eq!(parse_windows_bypass_interface(narrow_only), None);
  }

  #[test]
  fn parse_windows_bypass_interface_handles_utf8_bom_chinese_name_and_rejects_mojibake() {
    let bom_chinese = "\u{feff}[{\"Name\":\"以太网\",\"Desc\":\"Realtek PCIe GbE\",\"Virtual\":false,\"Gw\":\"192.168.1.1\",\"Prefix\":\"0.0.0.0/0\"},{\"Name\":\"Mihomo\",\"Desc\":\"Wintun Userspace Tunnel\",\"Virtual\":false,\"Gw\":\"198.18.0.1\",\"Prefix\":\"0.0.0.0/1\"}]";
    assert_eq!(
      parse_windows_bypass_interface(bom_chinese),
      Some("以太网".to_string())
    );

    let mojibake = "[{\"Name\":\"\u{FFFD}\u{FFFD}\u{FFFD}\",\"Desc\":\"Realtek PCIe GbE\",\"Virtual\":false,\"Gw\":\"192.168.1.1\",\"Prefix\":\"0.0.0.0/0\"},{\"Name\":\"Mihomo\",\"Desc\":\"Wintun Userspace Tunnel\",\"Virtual\":false,\"Gw\":\"198.18.0.1\",\"Prefix\":\"0.0.0.0/1\"}]";
    assert_eq!(parse_windows_bypass_interface(mojibake), None);
  }

  #[test]
  fn build_singbox_test_config_injects_bypass_interface_dns_and_clash_api() {
    let nodes = parse_subscription_content("ss://YWVzLTEyOC1nY206cGFzcw@hk.example.com:8388#HK").unwrap();
    let refs: Vec<&SubscriptionNode> = nodes.iter().collect();
    let cfg = build_singbox_test_config(&refs, 19879, Some("en7"));
    assert_eq!(cfg["route"]["default_interface"], json!("en7"));
    assert_eq!(cfg["dns"]["final"], json!("direct_dns"));
    assert_eq!(cfg["outbounds"][0]["bind_interface"], json!("en7"));
    assert_eq!(cfg["outbounds"][2]["tag"], json!("direct_bypass"));
    assert_eq!(
      cfg["experimental"]["clash_api"]["external_controller"],
      json!("127.0.0.1:19879")
    );
    if let Ok(bin) = desktop_runtime::resolve_singbox_binary() {
      let tmp = std::env::temp_dir().join(format!("singbox-bypass-{}.json", uuid::Uuid::new_v4()));
      std::fs::write(&tmp, serde_json::to_vec_pretty(&cfg).unwrap()).unwrap();
      let status = std::process::Command::new(&bin)
        .arg("check")
        .arg("-c")
        .arg(&tmp)
        .status()
        .unwrap();
      let _ = std::fs::remove_file(&tmp);
      assert!(status.success(), "sing-box check failed for test bypass config");
    }
  }

  #[test]
  fn build_singbox_config_supports_two_hop_detour_chain() {
    let nodes = parse_subscription_content(
      "vless://11111111-2222-3333-4444-555555555555@relay.example.com:443?security=tls&sni=relay.example.com#Relay",
    )
    .unwrap();
    let pool = ProxyPool {
      id: "pool_relay".to_string(),
      name: "机场".to_string(),
      proxies: Vec::new(),
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: nodes.clone(),
      subscription_updated_at_ms: None,
      bypass_tun: true,
      dynamic_rotating: false,
      updated_at_ms: 0,
    };
    let relay_cfg = crate::storage::RelayProxyConfig {
      enabled: true,
      pool_id: Some("pool_relay".to_string()),
      node_id: Some(nodes[0].id.clone()),
      manual_url: None,
      bypass_tun: true,
    };
    let relay_spec = resolve_relay_outbound(&relay_cfg, &[pool]).expect("relay spec");
    let chain = ChainedAccountSpec {
      account_uuid: "11111111-1111-4111-8111-111111111111".to_string(),
      landing_url: "socks5://user1:pass1@1.2.3.4:1080".to_string(),
    };
    let cfg = build_singbox_config_full(
      &[],
      Some(&relay_spec),
      Some(28100),
      &[(28101, &chain)],
      Some("en0"),
    );
    assert_eq!(cfg["outbounds"][0]["tag"], json!("out_relay"));
    assert_eq!(cfg["outbounds"][0]["bind_interface"], json!("en0"));
    assert_eq!(cfg["outbounds"][1]["tag"], json!("out_chain_0"));
    assert_eq!(cfg["outbounds"][1]["detour"], json!("out_relay"));
    assert!(cfg["outbounds"][1].get("bind_interface").is_none());
    assert_eq!(cfg["inbounds"].as_array().unwrap().len(), 2);

    if let Ok(bin) = desktop_runtime::resolve_singbox_binary() {
      let tmp = std::env::temp_dir().join(format!("singbox-chain-{}.json", uuid::Uuid::new_v4()));
      std::fs::write(&tmp, serde_json::to_vec_pretty(&cfg).unwrap()).unwrap();
      let status = std::process::Command::new(&bin)
        .arg("check")
        .arg("-c")
        .arg(&tmp)
        .status()
        .unwrap();
      let _ = std::fs::remove_file(&tmp);
      assert!(status.success(), "sing-box check failed for 2-hop chain config");
    }
  }

  #[test]
  fn parse_clash_controller_config_normalizes_host_secret_and_ports() {
    let yaml = r#"
mixed-port: 7897
external-controller: 0.0.0.0:9097
secret: "my-clash-secret"
"#;
    let (ctrl, secret, port) = parse_clash_controller_config(yaml);
    assert_eq!(ctrl.as_deref(), Some("http://127.0.0.1:9097"));
    assert_eq!(secret.as_deref(), Some("my-clash-secret"));
    assert_eq!(port, Some(7897));

    let colon_yaml = "port: 7890\nexternal-controller: :9090\n";
    let (ctrl2, secret2, port2) = parse_clash_controller_config(colon_yaml);
    assert_eq!(ctrl2.as_deref(), Some("http://127.0.0.1:9090"));
    assert_eq!(secret2, None);
    assert_eq!(port2, Some(7890));
  }

  #[test]
  fn parse_clash_proxies_payload_ignores_an_offline_nodes_last_delay() {
    let payload = json!({"proxies": {
      "Offline": {"type": "Vless", "alive": false, "history": [{"delay": 192}]}
    }});
    let (_, nodes) = parse_clash_proxies_payload(&payload);
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].delay_ms, None);
  }

  #[test]
  fn parse_clash_proxies_payload_extracts_groups_and_nodes() {
    let payload = json!({
      "proxies": {
        "GLOBAL": { "type": "Selector", "now": "Proxy", "all": ["Proxy", "DIRECT"] },
        "Proxy": { "type": "Selector", "now": "JP-01", "all": ["JP-01", "US-01", "DIRECT"] },
        "Auto": { "type": "URLTest", "now": "JP-01", "all": ["JP-01", "US-01"] },
        "DIRECT": { "type": "Direct" },
        "REJECT": { "type": "Reject" },
        "JP-01": { "type": "Vless", "history": [{ "delay": 45 }] },
        "US-01": { "type": "Trojan", "history": [{ "delay": 0 }, { "delay": 168 }] }
      }
    });
    let (groups, nodes) = parse_clash_proxies_payload(&payload);
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0].name, "Proxy");
    assert_eq!(groups[0].now, "JP-01");
    assert_eq!(groups[1].name, "Auto");
    assert_eq!(groups[2].name, "GLOBAL");
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0].name, "JP-01");
    assert_eq!(nodes[0].delay_ms, Some(45));
    assert_eq!(nodes[1].name, "US-01");
    assert_eq!(nodes[1].delay_ms, Some(168));
  }

  #[test]
  fn collect_active_pool_nodes_prioritizes_pinned_node_beyond_limit() {
    let mut nodes = Vec::new();
    for idx in 1..=45 {
      nodes.push(make_node(
        "vless",
        format!("Node-{idx:02}"),
        format!("n{idx}.example.com"),
        443,
        json!({ "type": "vless", "server": format!("n{idx}.example.com"), "server_port": 443 }),
      ));
    }
    let pinned_id = nodes[40].id.clone();
    let pool = ProxyPool {
      id: "pool_41".to_string(),
      name: "45Nodes".to_string(),
      proxies: Vec::new(),
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: nodes,
      subscription_updated_at_ms: None,
      bypass_tun: true,
      dynamic_rotating: false,
      updated_at_ms: 0,
    };
    let mut pinned = HashSet::new();
    pinned.insert(pinned_id.as_str());
    let active = collect_active_pool_nodes_prioritized(&pool, &pinned);
    assert_eq!(active.len(), MAX_ACTIVE_NODES_PER_POOL);
    assert_eq!(active[0].id, pinned_id);
  }

  #[test]
  fn resolve_relay_outbound_rejects_deleted_manual_or_disabled_pinned_node() {
    let nodes = parse_subscription_content(
      "vless://11111111-2222-3333-4444-555555555555@a.example.com:443#N1",
    )
    .unwrap();
    let pool = ProxyPool {
      id: "pool_relay_strict".to_string(),
      name: "StrictPool".to_string(),
      proxies: vec!["http://127.0.0.1:8888".to_string()],
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: nodes,
      subscription_updated_at_ms: None,
      bypass_tun: true,
      dynamic_rotating: false,
      updated_at_ms: 0,
    };
    let deleted_manual = crate::storage::RelayProxyConfig {
      enabled: true,
      pool_id: Some("pool_relay_strict".to_string()),
      node_id: Some("manual:http://127.0.0.1:9999".to_string()),
      manual_url: None,
      bypass_tun: true,
    };
    assert!(resolve_relay_outbound(&deleted_manual, std::slice::from_ref(&pool)).is_none());

    let missing_sub = crate::storage::RelayProxyConfig {
      enabled: true,
      pool_id: Some("pool_relay_strict".to_string()),
      node_id: Some("missing-node-id".to_string()),
      manual_url: None,
      bypass_tun: true,
    };
    assert!(resolve_relay_outbound(&missing_sub, std::slice::from_ref(&pool)).is_none());

    let auto_relay = crate::storage::RelayProxyConfig {
      enabled: true,
      pool_id: Some("pool_relay_strict".to_string()),
      node_id: None,
      manual_url: None,
      bypass_tun: true,
    };
    assert!(resolve_relay_outbound(&auto_relay, &[pool]).is_some());
  }

  #[test]
  fn validate_loopback_controller_url_enforces_loopback_only() {
    assert_eq!(
      validate_loopback_controller_url("127.0.0.1:9090").unwrap(),
      "http://127.0.0.1:9090"
    );
    assert_eq!(
      validate_loopback_controller_url("http://localhost:9097/").unwrap(),
      "http://localhost:9097"
    );
    assert!(validate_loopback_controller_url("http://192.168.1.10:9090").is_err());
    assert!(validate_loopback_controller_url("https://example.com:9090").is_err());
  }

  #[test]
  fn parse_clash_verge_profile_index_maps_uid_and_file_to_friendly_name() {
    let yaml = r#"
current: RYZ4ijA0IloS
items:
  - uid: RYZ4ijA0IloS
    type: remote
    name: "主力机场 · 专线"
    file: RYZ4ijA0IloS.yaml
  - uid: LJ9lfQFfb6EU
    type: remote
    name: "备用高速节点"
    file: LJ9lfQFfb6EU.yaml
"#;
    let map = parse_clash_verge_profile_index(yaml);
    assert_eq!(map.get("ryz4ija0ilos.yaml").map(String::as_str), Some("主力机场 · 专线"));
    assert_eq!(map.get("ryz4ija0ilos").map(String::as_str), Some("主力机场 · 专线"));
    assert_eq!(map.get("lj9lfqffb6eu.yaml").map(String::as_str), Some("备用高速节点"));
  }

  #[test]
  fn wait_port_ready_backoff_ms_progresses_smoothly() {
    for i in 0..6 {
      assert_eq!(wait_port_ready_backoff_ms(i), 25);
    }
    for i in 6..12 {
      assert_eq!(wait_port_ready_backoff_ms(i), 50);
    }
    for i in 12..32 {
      assert_eq!(wait_port_ready_backoff_ms(i), 100);
    }
  }

  #[test]
  fn resolve_relay_outbound_masks_manual_credentials_and_preserves_session_nonce() {
    let pool = ProxyPool {
      id: "relay-p1".to_string(),
      name: "前置池".to_string(),
      proxies: vec!["http://alice:supersecret@127.0.0.1:7890".to_string()],
      timezone: None,
      subscription_url: None,
      node_filter: None,
      subscription_nodes: Vec::new(),
      subscription_updated_at_ms: None,
      updated_at_ms: 0,
      bypass_tun: true,
      dynamic_rotating: false,
    };
    let relay = crate::storage::RelayProxyConfig {
      enabled: true,
      pool_id: Some("relay-p1".to_string()),
      node_id: Some("manual:http://alice:supersecret@127.0.0.1:7890".to_string()),
      manual_url: None,
      bypass_tun: true,
    };
    let spec = resolve_relay_outbound(&relay, &[pool]).expect("relay spec");
    assert!(!spec.label.contains("alice"));
    assert!(!spec.label.contains("supersecret"));
    assert!(spec.label.contains("127.0.0.1:7890"));

    let url1 = desktop_runtime::resolve_chained_landing_url(
      "http://user-session-{session}:pass@gate.example.com:8000",
      "muse",
      "acc-uuid-1",
      Some("A"),
      Some("nonce_42"),
    );
    let url2 = desktop_runtime::resolve_chained_landing_url(
      "http://user-session-{session}:pass@gate.example.com:8000",
      "muse",
      "acc-uuid-1",
      Some("A"),
      Some("nonce_99"),
    );
    assert!(url1.contains("nonce42"));
    assert!(url2.contains("nonce99"));
    assert_ne!(url1, url2);
  }

  #[test]
  fn run_command_with_timeout_kills_slow_process() {
    #[cfg(unix)]
    let mut cmd = std::process::Command::new("sleep");
    #[cfg(unix)]
    cmd.arg("2");
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("powershell");
    #[cfg(windows)]
    cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 2"]);

    let start = std::time::Instant::now();
    let err = desktop_runtime::run_command_with_timeout(&mut cmd, Duration::from_millis(80))
      .expect_err("expected timeout");
    assert!(err.contains("超时"));
    assert!(start.elapsed() < Duration::from_millis(1200));
  }

  #[test]
  fn attach_stderr_drain_drains_large_output_without_blocking() {
    use std::process::{Command, Stdio};

    #[cfg(unix)]
    let mut cmd = {
      let mut c = Command::new("sh");
      c.args(["-c", "i=0; while [ $i -lt 512 ]; do echo stderr_flood_012345678901234567890123456789 >&2; i=$((i+1)); done"]);
      c
    };
    #[cfg(windows)]
    let mut cmd = {
      let mut c = Command::new("cmd");
      c.args(["/C", "for /L %i in (1,1,512) do @echo stderr_flood_012345678901234567890123456789 1>&2"]);
      c
    };

    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn stderr test cmd");
    let stderr_buf = desktop_runtime::attach_stderr_drain(&mut child);
    let status = child.wait().expect("wait child");
    assert!(status.success());

    // Wait briefly for drain thread to push initial bytes
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while stderr_buf.lock().is_ok_and(|g| g.is_empty()) && std::time::Instant::now() < deadline {
      std::thread::sleep(Duration::from_millis(10));
    }
    let captured = stderr_buf
      .lock()
      .map(|g| String::from_utf8_lossy(&g).into_owned())
      .unwrap_or_default();
    assert!(captured.contains("stderr_flood_0123456789"));
  }
}
