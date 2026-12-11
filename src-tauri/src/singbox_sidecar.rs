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
    tls.insert("reality".to_string(), Value::Object(reality));
  }
  Some(Value::Object(tls))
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
  }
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
  let ws_opts = obj.get("ws-opts");
  let grpc_opts = obj.get("grpc-opts");
  let h2_opts = obj.get("h2-opts");

  let transport = match net.as_deref() {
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
      Some(make_node("vmess", name, server, port, Value::Object(out)))
    }
    "vless" => {
      let uuid = obj.get("uuid").and_then(val_as_str)?;
      let flow = obj.get("flow").and_then(val_as_str);
      let tls_enabled = obj.get("tls").and_then(val_as_bool).unwrap_or(false);
      let sni = obj
        .get("servername")
        .or_else(|| obj.get("sni"))
        .and_then(val_as_str);
      let reality = obj.get("reality-opts");
      let r_pk = reality.and_then(|r| r.get("public-key")).and_then(val_as_str);
      let r_sid = reality.and_then(|r| r.get("short-id")).and_then(val_as_str);
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("vless"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      if let Some(fl) = flow {
        out.insert("flow".to_string(), json!(fl));
      }
      if let Some(tls) = build_tls_object(tls_enabled || r_pk.is_some(), sni, skip_cert, alpn, fp, r_pk, r_sid) {
        out.insert("tls".to_string(), tls);
      }
      if let Some(tr) = transport {
        out.insert("transport".to_string(), tr);
      }
      Some(make_node("vless", name, server, port, Value::Object(out)))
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
      Some(make_node("trojan", name, server, port, Value::Object(out)))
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
    if let Some(tr) = build_transport_object(net.as_deref(), path, host.clone(), None) {
      out.insert("transport".to_string(), tr);
    }
    return Some(make_node("vmess", name, server, port, Value::Object(out)));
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
      let tr = build_transport_object(
        net,
        q.get("path").cloned(),
        q.get("host").cloned(),
        q.get("servicename").cloned(),
      );
      let mut out = serde_json::Map::new();
      out.insert("type".to_string(), json!("vless"));
      out.insert("server".to_string(), json!(server));
      out.insert("server_port".to_string(), json!(port));
      out.insert("uuid".to_string(), json!(uuid));
      if let Some(fl) = flow {
        out.insert("flow".to_string(), json!(fl));
      }
      if let Some(tls) = build_tls_object(tls_enabled, sni, insecure, alpn, fp, r_pk, r_sid) {
        out.insert("tls".to_string(), tls);
      }
      if let Some(t) = tr {
        out.insert("transport".to_string(), t);
      }
      Some(make_node("vless", name, server, port, Value::Object(out)))
    }
    "trojan" => {
      let password = percent_decode(parsed.username());
      if password.is_empty() {
        return None;
      }
      let net = q.get("type").map(String::as_str);
      let tr = build_transport_object(
        net,
        q.get("path").cloned(),
        q.get("host").cloned(),
        q.get("servicename").cloned(),
      );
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
      Some(make_node("trojan", name, server, port, Value::Object(out)))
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
  ];
  KEYWORDS.iter().any(|k| low.contains(k))
}

#[cfg(any(all(desktop, target_os = "macos"), test))]
pub fn parse_macos_bypass_interface(netstat_output: &str) -> Option<String> {
  let mut default_routes: Vec<(&str, &str)> = Vec::new();
  for line in netstat_output.lines() {
    let cols: Vec<&str> = line.split_whitespace().collect();
    if cols.len() >= 4 && cols[0] == "default" {
      default_routes.push((cols[1], cols[3]));
    }
  }
  let (_, primary_if) = *default_routes.first()?;
  if !is_virtual_tun_iface(primary_if) {
    return None;
  }
  for (gw, iface) in default_routes.into_iter().skip(1) {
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
  let trimmed = json_output.trim();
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
  let first = *items.first()?;
  if !is_virtual_item(first) {
    return None;
  }
  for item in items.into_iter().skip(1) {
    if is_virtual_item(item) {
      continue;
    }
    let name = item.get("Name").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
    let gw = item.get("Gw").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
    if name.is_empty() {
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
fn build_bypass_dns_block() -> Value {
  json!({
    "servers": [
      { "tag": "direct_dns", "address": "223.5.5.5", "detour": "direct_bypass" },
      { "tag": "direct_dns_2", "address": "119.29.29.29", "detour": "direct_bypass" }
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
      if let Some(node) = pool.subscription_nodes.iter().find(|n| n.enabled && n.id == pref_id) {
        return Some(RelayOutboundSpec {
          outbound: node.outbound.clone(),
          bypass_tun: bypass,
          label: format!("{} / {}", pool.name, node.name),
        });
      }
      if let Some(manual_raw) = pref_id.strip_prefix("manual:") {
        if pool.proxies.iter().any(|p| p == manual_raw) {
          if let Ok(ob) = build_manual_proxy_outbound(manual_raw, "out_relay", None, None) {
            return Some(RelayOutboundSpec {
              outbound: ob,
              bypass_tun: bypass,
              label: format!("{} / {}", pool.name, manual_raw),
            });
          }
        }
      }
      return None;
    }

    if let Some(node) = pool.subscription_nodes.iter().find(|n| n.enabled) {
      return Some(RelayOutboundSpec {
        outbound: node.outbound.clone(),
        bypass_tun: bypass,
        label: format!("{} / {}", pool.name, node.name),
      });
    }
    if let Some(first_proxy) = pool.proxies.first() {
      if let Ok(ob) = build_manual_proxy_outbound(first_proxy, "out_relay", None, None) {
        return Some(RelayOutboundSpec {
          outbound: ob,
          bypass_tun: bypass,
          label: format!("{} / {}", pool.name, first_proxy),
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
    label: manual.to_string(),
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

pub fn collect_active_pool_nodes_prioritized<'a>(
  pool: &'a ProxyPool,
  pinned_ids: &HashSet<&str>,
) -> Vec<&'a SubscriptionNode> {
  let mut chosen = Vec::with_capacity(MAX_ACTIVE_NODES_PER_POOL);
  let mut seen = HashSet::new();
  for node in pool.subscription_nodes.iter().filter(|n| n.enabled) {
    if pinned_ids.contains(node.id.as_str()) && seen.insert(node.id.as_str()) {
      chosen.push(node);
      if chosen.len() >= MAX_ACTIVE_NODES_PER_POOL {
        return chosen;
      }
    }
  }
  for node in pool.subscription_nodes.iter().filter(|n| n.enabled) {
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
pub fn collect_active_pool_nodes<'a>(pool: &'a ProxyPool) -> Vec<&'a SubscriptionNode> {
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
  }

  static CHILD_STATE: OnceLock<Mutex<Option<ManagedChild>>> = OnceLock::new();
  static SYNC_RUNTIME_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
  static POOL_LOCAL_URLS: OnceLock<std::sync::RwLock<HashMap<String, Vec<PoolLocalNode>>>> =
    OnceLock::new();
  static CHAINED_ACCOUNT_URLS: OnceLock<std::sync::RwLock<HashMap<String, Url>>> =
    OnceLock::new();
  static RELAY_LOCAL_URL: OnceLock<std::sync::RwLock<Option<Url>>> = OnceLock::new();
  static BYPASS_IFACE_CACHE: OnceLock<Mutex<Option<(std::time::Instant, Option<String>)>>> =
    OnceLock::new();
  const BYPASS_IFACE_CACHE_TTL: Duration = Duration::from_secs(60);

  pub fn resolve_singbox_binary() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let exe_name = "sing-box.exe";
    #[cfg(not(windows))]
    let exe_name = "sing-box";

    if let Ok(cur_exe) = std::env::current_exe() {
      if let Some(dir) = cur_exe.parent() {
        let bundled = dir.join(exe_name);
        if bundled.is_file() {
          return Ok(bundled);
        }
      }
    }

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
        format!("sing-box-{target_triple}.exe")
      } else {
        format!("sing-box-{target_triple}")
      };
      let dev_path = manifest_dir.join("binaries").join(&dev_name);
      if dev_path.is_file() {
        return Ok(dev_path);
      }
    }

    if which_in_path(exe_name).is_some() {
      return Ok(PathBuf::from(exe_name));
    }

    Err("未找到内置 sing-box 核心可执行文件，请检查安装完整性或运行 scripts/fetch-sing-box.mjs".to_string())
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

  fn allocate_free_ports(count: usize) -> Result<Vec<u16>, String> {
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

  fn spawn_singbox_process(bin: &PathBuf, config_path: &PathBuf) -> Result<Child, String> {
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
    cmd
      .spawn()
      .map_err(|e| format!("启动 sing-box 内核失败: {e}"))
  }

  async fn wait_port_ready(port: u16, child: &mut Child) -> Result<(), String> {
    wait_ports_ready(&[port], child).await
  }

  async fn wait_ports_ready(ports: &[u16], child: &mut Child) -> Result<(), String> {
    if ports.is_empty() {
      return Ok(());
    }
    for attempt in 0..32 {
      if let Ok(Some(status)) = child.try_wait() {
        let mut stderr_msg = String::new();
        if let Some(mut err) = child.stderr.take() {
          use std::io::Read;
          let _ = err.read_to_string(&mut stderr_msg);
        }
        let detail = stderr_msg.trim();
        return Err(if detail.is_empty() {
          format!("sing-box 启动后异常退出 ({status})")
        } else {
          format!("sing-box 启动失败: {}", detail.chars().take(240).collect::<String>())
        });
      }
      let mut all_open = true;
      for &port in ports {
        let addr = format!("127.0.0.1:{port}");
        if tokio::net::TcpStream::connect(&addr).await.is_err() {
          all_open = false;
          break;
        }
      }
      if all_open {
        return Ok(());
      }
      tokio::time::sleep(Duration::from_millis(super::wait_port_ready_backoff_ms(attempt))).await;
    }
    Err("等待 sing-box 本地端口就绪超时".to_string())
  }

  pub fn shutdown_all() {
    if let Some(lock) = CHILD_STATE.get() {
      if let Ok(mut guard) = lock.lock() {
        if let Some(mut managed) = guard.take() {
          let _ = managed.child.kill();
          let _ = managed.child.wait();
        }
      }
    }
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

  fn detect_physical_bypass_interface() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
      let out = Command::new("netstat")
        .args(["-rn", "-f", "inet"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
      if !out.status.success() {
        return None;
      }
      let stdout = String::from_utf8_lossy(&out.stdout);
      return parse_macos_bypass_interface(&stdout);
    }
    #[cfg(target_os = "windows")]
    {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      let script = r#"
        $routes = Get-NetRoute -AddressFamily IPv4 -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue | Sort-Object RouteMetric, InterfaceMetric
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
            }
          }
        }
        $items | ConvertTo-Json -Compress
      "#;
      let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .ok()?;
      if !out.status.success() {
        return None;
      }
      let stdout = String::from_utf8_lossy(&out.stdout);
      return parse_windows_bypass_interface(&stdout);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      None
    }
  }

  async fn detect_physical_bypass_interface_cached() -> Option<String> {
    let cache = BYPASS_IFACE_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
      if let Some((ts, cached)) = guard.as_ref() {
        if ts.elapsed() < BYPASS_IFACE_CACHE_TTL {
          return cached.clone();
        }
      }
    }
    let result = tokio::task::spawn_blocking(detect_physical_bypass_interface)
      .await
      .ok()
      .flatten();
    if let Ok(mut guard) = cache.lock() {
      *guard = Some((std::time::Instant::now(), result.clone()));
    }
    result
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
          let resolved = crate::platform::resolve_proxy_url_template(
            raw,
            a.provider_id.as_str(),
            &a.uuid,
            Some(&a.alias),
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
      shutdown_all();
      return Ok(());
    }

    let any_bypass = flat_items.iter().any(|(_, _, bypass)| *bypass)
      || relay_spec.as_ref().is_some_and(|r| r.bypass_tun);
    let bypass_iface = if any_bypass {
      detect_physical_bypass_interface_cached().await
    } else {
      None
    };

    let mut hasher = Sha256::new();
    hasher.update(bypass_iface.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"\n");
    for (pid, node, bypass) in &flat_items {
      hasher.update(pid.as_bytes());
      hasher.update(b"|");
      hasher.update(node.id.as_bytes());
      hasher.update(b"|");
      hasher.update(if *bypass { b"1" } else { b"0" });
      hasher.update(b"|");
      hasher.update(node.outbound.to_string().as_bytes());
      hasher.update(b"\n");
    }
    if let Some(ref rs) = relay_spec {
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

    {
      let lock = CHILD_STATE.get_or_init(|| Mutex::new(None));
      if let Ok(mut guard) = lock.lock() {
        if let Some(ref mut existing) = *guard {
          if existing.config_hash == next_hash && matches!(existing.child.try_wait(), Ok(None)) {
            return Ok(());
          }
        }
      }
    }

    let total_ports = flat_items.len()
      + if relay_spec.is_some() { 1 } else { 0 }
      + chained_specs.len();
    let bin = resolve_singbox_binary()?;
    let ports = allocate_free_ports(total_ports)?;

    let pool_ports = &ports[..flat_items.len()];
    let mut cursor = flat_items.len();
    let relay_port = if relay_spec.is_some() {
      let p = ports[cursor];
      cursor += 1;
      Some(p)
    } else {
      None
    };
    let chain_ports = &ports[cursor..];

    let cfg_entries: Vec<(u16, &SubscriptionNode, bool)> = pool_ports
      .iter()
      .zip(flat_items.iter())
      .map(|(p, (_, n, bypass))| (*p, *n, *bypass))
      .collect();
    let chained_entries: Vec<(u16, &ChainedAccountSpec)> = chain_ports
      .iter()
      .zip(chained_specs.iter())
      .map(|(p, s)| (*p, s))
      .collect();
    let cfg_json = build_singbox_config_full(
      &cfg_entries,
      relay_spec.as_ref(),
      relay_port,
      &chained_entries,
      bypass_iface.as_deref(),
    );
    let rdir = runtime_dir(app)?;
    let cfg_path = rdir.join("sing-box-runtime.json");
    let staging_path = rdir.join("sing-box-runtime.staging.json");
    let cfg_bytes =
      serde_json::to_vec_pretty(&cfg_json).map_err(|e| format!("序列化 sing-box 配置失败: {e}"))?;
    std::fs::write(&staging_path, &cfg_bytes)
      .map_err(|e| format!("写入 sing-box 临时配置失败: {e}"))?;

    let mut child = match spawn_singbox_process(&bin, &staging_path) {
      Ok(c) => c,
      Err(err) => {
        let _ = std::fs::remove_file(&staging_path);
        return Err(err);
      }
    };
    if let Err(err) = wait_ports_ready(&ports, &mut child).await {
      let _ = child.kill();
      let _ = child.wait();
      let _ = std::fs::remove_file(&staging_path);
      return Err(err);
    }

    if std::fs::rename(&staging_path, &cfg_path).is_err() {
      let _ = std::fs::write(&cfg_path, &cfg_bytes);
      let _ = std::fs::remove_file(&staging_path);
    }

    let mut next_map: HashMap<String, Vec<PoolLocalNode>> = HashMap::new();
    for ((pid, node, _), port) in flat_items.iter().zip(pool_ports.iter()) {
      if let Ok(u) = Url::parse(&format!("http://127.0.0.1:{port}")) {
        next_map.entry(pid.clone()).or_default().push(PoolLocalNode {
          node_id: node.id.clone(),
          name: node.name.clone(),
          url: u,
        });
      }
    }

    let next_relay_url = relay_port.and_then(|p| Url::parse(&format!("http://127.0.0.1:{p}")).ok());
    let mut next_chained_map: HashMap<String, Url> = HashMap::new();
    for (spec, port) in chained_specs.iter().zip(chain_ports.iter()) {
      if let Ok(u) = Url::parse(&format!("http://127.0.0.1:{port}")) {
        next_chained_map.insert(spec.account_uuid.clone(), u);
      }
    }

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
    crate::proxy_bridge::sync_all_chained_account_upstreams(&next_chained_map);

    let prev_managed = CHILD_STATE
      .get_or_init(|| Mutex::new(None))
      .lock()
      .ok()
      .and_then(|mut guard| {
        guard.replace(ManagedChild {
          config_hash: next_hash,
          child,
        })
      });
    if let Some(mut old) = prev_managed {
      let _ = old.child.kill();
      let _ = old.child.wait();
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
    let bin = resolve_singbox_binary()?;
    let port = *allocate_free_ports(1)?
      .first()
      .ok_or_else(|| "分配本地链式测速端口失败".to_string())?;
    let bypass_iface = if relay_spec.bypass_tun {
      detect_physical_bypass_interface_cached().await
    } else {
      None
    };
    let chain_spec = ChainedAccountSpec {
      account_uuid: "probe".to_string(),
      landing_url: landing_url.to_string(),
    };
    let chained = [(port, &chain_spec)];
    let cfg_json = build_singbox_config_full(
      &[],
      Some(relay_spec),
      None,
      &chained,
      bypass_iface.as_deref(),
    );
    let cfg_path = runtime_dir(app)?.join("sing-box-chain-test.json");
    let cfg_bytes =
      serde_json::to_vec_pretty(&cfg_json).map_err(|e| format!("序列化链式测速配置失败: {e}"))?;
    std::fs::write(&cfg_path, cfg_bytes)
      .map_err(|e| format!("写入链式测速配置失败: {e}"))?;

    let mut child = match spawn_singbox_process(&bin, &cfg_path) {
      Ok(c) => c,
      Err(err) => {
        let _ = std::fs::remove_file(&cfg_path);
        return Err(err);
      }
    };
    if let Err(err) = wait_port_ready(port, &mut child).await {
      let _ = child.kill();
      let _ = child.wait();
      let _ = std::fs::remove_file(&cfg_path);
      return Err(err);
    }

    let local_proxy = format!("http://127.0.0.1:{port}");
    let (res, exit_info) = tokio::join!(
      crate::platform::test_account_proxy(entry_url, &local_proxy),
      crate::platform::probe_proxy_exit_ip(&local_proxy)
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&cfg_path);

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
  ) -> Result<Vec<(String, String, Result<(u64, String), String>)>, String> {
    let active: Vec<&SubscriptionNode> = nodes
      .iter()
      .filter(|n| n.enabled)
      .collect();
    if active.is_empty() {
      return Ok(Vec::new());
    }

    let bin = resolve_singbox_binary()?;
    let clash_api_port = *allocate_free_ports(1)?
      .first()
      .ok_or_else(|| "分配本地测速端口失败".to_string())?;
    let bypass_iface = if bypass_tun {
      detect_physical_bypass_interface_cached().await
    } else {
      None
    };
    let cfg_json = build_singbox_test_config(&active, clash_api_port, bypass_iface.as_deref());
    let cfg_path = runtime_dir(app)?.join("sing-box-test.json");
    let cfg_bytes =
      serde_json::to_vec_pretty(&cfg_json).map_err(|e| format!("序列化测速配置失败: {e}"))?;
    std::fs::write(&cfg_path, cfg_bytes)
      .map_err(|e| format!("写入测速配置失败: {e}"))?;

    let mut child = spawn_singbox_process(&bin, &cfg_path)?;
    if let Err(err) = wait_port_ready(clash_api_port, &mut child).await {
      let _ = child.kill();
      let _ = child.wait();
      let _ = std::fs::remove_file(&cfg_path);
      return Err(err);
    }

    let client = crate::platform::new_reqwest_client_builder()
      .no_proxy()
      .connect_timeout(Duration::from_secs(2))
      .timeout(Duration::from_secs(6))
      .build()
      .map_err(|e| format!("初始化测速客户端失败: {e}"))?;

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(12));
    let mut tasks = Vec::with_capacity(active.len());
    let bypass_tag = if bypass_iface.is_some() {
      "（已绕过 TUN）"
    } else {
      ""
    };
    for (idx, node) in active.iter().enumerate() {
      let node_id = node.id.clone();
      let label = format!("[{}] {}", node.protocol.to_ascii_uppercase(), node.name);
      let api_url = format!(
        "http://127.0.0.1:{clash_api_port}/proxies/out_{idx}/delay?url=http%3A%2F%2Fwww.gstatic.com%2Fgenerate_204&timeout=5000"
      );
      let cli = client.clone();
      let permit_sem = std::sync::Arc::clone(&sem);
      let suffix = bypass_tag.to_string();
      tasks.push(tokio::spawn(async move {
        let _permit = permit_sem.acquire_owned().await;
        let res = match cli.get(&api_url).send().await {
          Ok(resp) => {
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            if status.is_success() {
              if let Some(delay) = body.get("delay").and_then(|v| v.as_u64()).filter(|d| *d > 0) {
                Ok((delay, format!("节点连通 · 延迟 {delay}ms{suffix}")))
              } else {
                Err("测速未返回有效延迟".to_string())
              }
            } else {
              let msg = body
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("");
              if status.as_u16() == 504 || msg.eq_ignore_ascii_case("Timeout") {
                Err("节点连接超时".to_string())
              } else if !msg.is_empty() {
                Err(format!("节点不可用: {msg}"))
              } else {
                Err(format!("节点不可用 (HTTP {})", status.as_u16()))
              }
            }
          }
          Err(err) => Err(format!("测速请求失败: {err}")),
        };
        (node_id, label, res)
      }));
    }

    let mut results = Vec::with_capacity(tasks.len());
    for t in tasks {
      if let Ok(item) = t.await {
        results.push(item);
      }
    }

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&cfg_path);
    Ok(results)
  }
}

#[cfg(desktop)]
#[allow(unused_imports)]
pub use desktop_runtime::{
  get_chained_account_proxy, get_pool_local_nodes, get_pool_local_proxies, get_relay_local_proxy,
  probe_chained_proxy_temp, shutdown_all, sync_pools, sync_runtime, test_subscription_nodes_temp,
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
}
