//! Convert the stored sing-box-shaped outbound, never a user's complete Clash config.
//! Return None for unrepresentable options. The runtime decides if Xray can handle them.
use base64::{engine::general_purpose, Engine as _};
use serde_json::{json, Value};

pub(super) fn only(obj: &Value, keys: &[&str]) -> Option<()> {
  obj
    .as_object()?
    .keys()
    .all(|k| keys.contains(&k.as_str()))
    .then_some(())
}

fn string<'a>(obj: &'a Value, key: &str, default: &'a str) -> Option<&'a str> {
  obj.get(key).map_or(Some(default), Value::as_str)
}

fn required<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
  obj.get(key)?.as_str().filter(|s| !s.is_empty())
}

fn host(value: &str) -> Option<&str> {
  let s = value
    .strip_prefix('[')
    .and_then(|v| v.strip_suffix(']'))
    .unwrap_or(value);
  if s.parse::<std::net::Ipv6Addr>().is_ok() {
    return Some(s);
  }
  value
    .strip_suffix('.')
    .unwrap_or(value)
    .split('.')
    .all(|label| {
      !label.is_empty()
        && label
          .bytes()
          .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    })
    .then_some(value)
}

fn authority(value: &str) -> Option<&str> {
  let server = if value.ends_with(']') {
    value
  } else if let Some((server, port)) = value.rsplit_once(':') {
    if port.parse::<u16>().ok()? == 0 {
      return None;
    }
    server
  } else {
    value
  };
  host(server)?;
  (!server.contains(':') || server.starts_with('[')).then_some(value)
}

fn shadowsocks(method: &str, password: &str) -> Option<()> {
  let key_size = match method {
    "aes-128-gcm"
    | "aes-192-gcm"
    | "aes-256-gcm"
    | "chacha20-ietf-poly1305"
    | "xchacha20-ietf-poly1305"
    | "aes-128-ctr"
    | "aes-192-ctr"
    | "aes-256-ctr"
    | "aes-128-cfb"
    | "aes-192-cfb"
    | "aes-256-cfb"
    | "rc4-md5"
    | "chacha20-ietf"
    | "xchacha20" => return Some(()),
    "2022-blake3-aes-128-gcm" => 16,
    "2022-blake3-aes-256-gcm" => 32,
    "2022-blake3-chacha20-poly1305" if !password.contains(':') => 32,
    _ => return None,
  };
  password
    .split(':')
    .all(|s| {
      general_purpose::STANDARD
        .decode(s)
        .is_ok_and(|v| v.len() == key_size)
    })
    .then_some(())
}

fn apply_tls(proxy: &mut Value, kind: &str, server: &str, tls: &Value) -> Option<()> {
  only(
    tls,
    &["enabled", "server_name", "insecure", "alpn", "utls", "reality"],
  )?;
  let sni = host(string(tls, "server_name", server)?)?;
  let verify_off = tls.get("insecure").map_or(Some(false), Value::as_bool)?;
  if matches!(kind, "vmess" | "vless" | "http") {
    proxy["tls"] = json!(true);
  }
  // Mihomo can infer SNI from a WebSocket Host header. The stored outbound
  // instead verifies the server address unless server_name explicitly overrides it.
  let name_key = if matches!(kind, "vmess" | "vless") {
    "servername"
  } else {
    "sni"
  };
  proxy[name_key] = json!(sni);
  proxy["skip-cert-verify"] = json!(verify_off);
  if let Some(alpn) = tls.get("alpn") {
    let names = alpn.as_array()?;
    if kind == "http"
      || names.is_empty()
      || !names.iter().all(|v| {
        v.as_str()
          .is_some_and(|s| !s.is_empty() && s.len() <= 255 && !s.contains(char::is_control))
      })
    {
      return None;
    }
    proxy["alpn"] = alpn.clone();
  }
  if let Some(utls) = tls.get("utls") {
    only(utls, &["enabled", "fingerprint"])?;
    if !matches!(kind, "vmess" | "vless" | "trojan") || !utls["enabled"].as_bool()? {
      return None;
    }
    let fp = required(utls, "fingerprint")?;
    if !matches!(
      fp,
      "chrome"
        | "firefox"
        | "safari"
        | "ios"
        | "android"
        | "edge"
        | "360"
        | "qq"
        | "random"
        | "randomized"
        | "chrome120"
        | "firefox120"
        | "safari16"
        | "chrome_psk"
        | "chrome_psk_shuffle"
        | "chrome_padding_psk_shuffle"
        | "chrome_pq"
        | "chrome_pq_psk"
    ) {
      return None;
    }
    proxy["client-fingerprint"] = json!(fp);
  }
  if let Some(reality) = tls.get("reality") {
    // adapter/outbound/reality.go has no spider-x. Never discard an Xray-specific setting.
    only(reality, &["enabled", "public_key", "short_id", "support_x25519mlkem768"])?;
    if kind != "vless" || !reality["enabled"].as_bool()? || tls.get("server_name").is_none() {
      return None;
    }
    let pk = required(reality, "public_key")?;
    let sid = string(reality, "short_id", "")?;
    if general_purpose::URL_SAFE_NO_PAD.decode(pk).ok()?.len() != 32
      || sid.len() > 16
      || sid.len() % 2 != 0
      || !sid.bytes().all(|b| b.is_ascii_hexdigit())
    {
      return None;
    }
    proxy["reality-opts"] = json!({ "public-key": pk, "short-id": sid });
    if let Some(flag) = reality.get("support_x25519mlkem768") {
      proxy["reality-opts"]["support-x25519mlkem768"] = json!(flag.as_bool()?);
    }
    if proxy.get("client-fingerprint").is_none() {
      proxy["client-fingerprint"] = json!("chrome");
    }
  }
  Some(())
}

fn headers(raw: &Value) -> Option<Value> {
  let mut result = json!({});
  for (key, value) in raw.as_object()? {
    let s = value.as_str()?;
    if key.is_empty()
      || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
      || s.contains(char::is_control)
      || result.as_object()?.keys().any(|k| k.eq_ignore_ascii_case(key))
    {
      return None;
    }
    let canonical = if key.eq_ignore_ascii_case("host") {
      authority(s)?;
      "Host"
    } else {
      key
    };
    result[canonical] = json!(s);
  }
  Some(result)
}

fn xhttp_options(tr: &Value) -> Option<Value> {
  only(tr, &["type", "path", "host", "mode", "extra"])?;
  let path = string(tr, "path", "/")?;
  let mode = string(tr, "mode", "auto")?;
  if path.contains(['?', '#'])
    || path.contains(char::is_control)
    || !matches!(mode, "auto" | "packet-up" | "stream-up" | "stream-one")
  {
    return None;
  }
  let mut opts = json!({ "path": path, "mode": mode });
  if tr.get("host").is_some() {
    opts["host"] = json!(authority(required(tr, "host")?)?);
  }
  if let Some(extra) = tr.get("extra") {
    // Mihomo's XHTTPOptions takes individual fields, not Xray's "extra" object.
    // In particular downloadSettings, noSSEHeader and scMaxBufferedPosts are not interchangeable.
    for (key, value) in extra.as_object()? {
      let target = match key.as_str() {
        "headers" => {
          let h = headers(value)?;
          if h.get("Host").is_some() {
            return None;
          }
          opts["headers"] = h;
          continue;
        }
        "noGRPCHeader" => {
          opts["no-grpc-header"] = json!(value.as_bool()?);
          continue;
        }
        "xPaddingBytes" => "x-padding-bytes",
        "scMaxEachPostBytes" => "sc-max-each-post-bytes",
        "scMinPostsIntervalMs" => "sc-min-posts-interval-ms",
        _ => return None,
      };
      let range = match value {
        Value::String(s) => s.clone(),
        _ => value.as_u64()?.to_string(),
      };
      let (start, end) = range.split_once('-').unwrap_or((&range, &range));
      let start = start.parse::<u32>().ok()?;
      if start == 0 || end.parse::<u32>().ok()? < start {
        return None;
      }
      opts[target] = json!(range);
    }
  }
  Some(opts)
}

fn apply_transport(proxy: &mut Value, kind: &str, tr: &Value, secure: bool) -> Option<()> {
  let network = required(tr, "type")?;
  let alpn = proxy.get("alpn");
  let reality = proxy.get("reality-opts").is_some();
  match network {
    "tcp" => only(tr, &["type"])?,
    "ws" => {
      only(
        tr,
        &[
          "type",
          "path",
          "headers",
          "max_early_data",
          "early_data_header_name",
        ],
      )?;
      if reality || alpn.is_some_and(|a| a != &json!(["http/1.1"])) {
        return None;
      }
      let path = string(tr, "path", "/")?;
      // Mihomo strips ?ed= and enables early data even when sing-box treated it as a query.
      let implicit_early_data = path
        .split_once('?')
        .is_some_and(|(_, q)| url::form_urlencoded::parse(q.as_bytes()).any(|(k, _)| k == "ed"));
      if path.contains(char::is_control)
        || path.contains('#')
        || path.starts_with("//")
        || implicit_early_data
      {
        return None;
      }
      let mut h = match tr.get("headers") {
        Some(raw) => headers(raw)?,
        None => json!({}),
      };
      if h.get("Host").is_none() {
        let server = proxy["server"].as_str()?;
        let port = proxy["port"].as_u64()?;
        h["Host"] = json!(if server.contains(':') {
          format!("[{server}]:{port}")
        } else {
          format!("{server}:{port}")
        });
      }
      let mut opts = json!({ "path": path, "headers": h });
      if let Some(n) = tr.get("max_early_data") {
        opts["max-early-data"] = json!(u32::try_from(n.as_u64()?).ok()?);
      }
      if let Some(header) = tr.get("early_data_header_name") {
        if !header
          .as_str()?
          .bytes()
          .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
          return None;
        }
        opts["early-data-header-name"] = header.clone();
      }
      proxy["network"] = json!("ws");
      proxy["ws-opts"] = opts;
    }
    "grpc" => {
      only(tr, &["type", "service_name"])?;
      let service = required(tr, "service_name")?;
      if !service
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || alpn.is_some_and(|a| a != &json!(["h2"]))
      {
        return None;
      }
      proxy["network"] = json!("grpc");
      proxy["grpc-opts"] = json!({ "grpc-service-name": service });
    }
    "http" if kind != "trojan" => {
      only(tr, &["type", "path", "host", "method"])?;
      let path = string(tr, "path", "/")?;
      let method = string(tr, "method", "PUT")?;
      if !path.starts_with('/')
        || path.contains(['?', '#', '%'])
        || path.contains(char::is_control)
        || method.is_empty()
        || !method.bytes().all(|b| b.is_ascii_uppercase())
      {
        return None;
      }
      let hosts = match tr.get("host") {
        None => json!([]),
        Some(Value::String(h)) => json!([authority(h)?]),
        Some(Value::Array(a)) if a.iter().all(|v| v.as_str().and_then(authority).is_some()) => json!(a),
        _ => return None,
      };
      // sing-box v2rayhttp selects HTTP/2 only under TLS. Mihomo h2 always sends PUT.
      if secure {
        if method != "PUT" || alpn.is_some_and(|a| a != &json!(["h2"])) {
          return None;
        }
        proxy["network"] = json!("h2");
        proxy["h2-opts"] = json!({ "path": path, "host": hosts });
      } else {
        proxy["network"] = json!("http");
        proxy["http-opts"] = json!({ "method": method, "path": [path], "headers": { "Host": hosts } });
      }
    }
    "xhttp" | "splithttp" if kind == "vless" && secure => {
      if (alpn.is_some_and(|a| a == &json!(["h3"])) && proxy.get("client-fingerprint").is_some())
        || (reality && alpn.is_some_and(|a| a == &json!(["http/1.1"])))
      {
        return None;
      }
      proxy["network"] = json!("xhttp");
      proxy["xhttp-opts"] = xhttp_options(tr)?;
    }
    _ => return None,
  }
  Some(())
}

pub(super) fn convert(outbound: &Value, name: &str) -> Option<Value> {
  let kind = required(outbound, "type")?;
  let server = host(required(outbound, "server")?)?;
  let port = match &outbound["server_port"] {
    Value::String(s) => s.parse::<u16>().ok()?,
    number => u16::try_from(number.as_u64()?).ok()?,
  };
  if name.trim().is_empty() || name.contains(char::is_control) || port == 0 {
    return None;
  }
  let mut fields = outbound.clone();
  let map = fields.as_object_mut()?;
  for key in ["type", "tag", "server", "server_port"] {
    map.remove(key);
  }
  let tls = map.remove("tls");
  let tr = map.remove("transport");
  let mut proxy = json!({ "name": name, "type": kind, "server": server, "port": port });
  let secure = match tls.as_ref() {
    Some(t) if t["enabled"].as_bool()? => {
      if !matches!(kind, "vmess" | "vless" | "trojan" | "http" | "tuic" | "hysteria2") {
        return None;
      }
      apply_tls(&mut proxy, kind, server, t)?;
      true
    }
    Some(t) => {
      only(t, &["enabled"])?;
      false
    }
    None => false,
  };
  if matches!(kind, "trojan" | "tuic" | "hysteria2") && !secure {
    return None;
  }
  if let Some(tr) = &tr {
    if !matches!(kind, "vmess" | "vless" | "trojan") {
      return None;
    }
    apply_transport(&mut proxy, kind, tr, secure)?;
  }
  if matches!(kind, "vmess" | "vless" | "tuic") {
    let id = required(&fields, "uuid")?;
    uuid::Uuid::parse_str(id).ok()?;
    proxy["uuid"] = json!(id);
  }
  if matches!(kind, "shadowsocks" | "trojan" | "hysteria2") {
    proxy["password"] = json!(required(&fields, "password")?);
  }
  if matches!(kind, "shadowsocks" | "vmess" | "vless" | "socks" | "trojan") {
    proxy["udp"] = json!(true);
  }
  match kind {
    "shadowsocks" => {
      only(&fields, &["method", "password"])?;
      let method = required(&fields, "method")?;
      shadowsocks(method, required(&fields, "password")?)?;
      proxy["type"] = json!("ss");
      proxy["cipher"] = json!(method);
    }
    "vmess" => {
      only(
        &fields,
        &[
          "uuid",
          "security",
          "alter_id",
          "global_padding",
          "authenticated_length",
          "packet_encoding",
        ],
      )?;
      let security = string(&fields, "security", "auto")?;
      if !matches!(
        security,
        "auto" | "zero" | "none" | "aes-128-cfb" | "aes-128-gcm" | "chacha20-poly1305"
      ) {
        return None;
      }
      let alter = fields.get("alter_id").map_or(Some(0), Value::as_u64)?;
      proxy["alterId"] = json!(u16::try_from(alter).ok()?);
      proxy["cipher"] = json!(security);
      for (from, to) in [
        ("global_padding", "global-padding"),
        ("authenticated_length", "authenticated-length"),
      ] {
        if let Some(v) = fields.get(from) {
          proxy[to] = json!(v.as_bool()?);
        }
      }
    }
    "vless" => {
      only(&fields, &["uuid", "flow", "encryption", "packet_encoding"])?;
      if string(&fields, "encryption", "none")? != "none" {
        return None;
      }
      match string(&fields, "flow", "")? {
        "" => {}
        "xtls-rprx-vision" if secure && proxy.get("network").is_none() => {
          proxy["flow"] = json!("xtls-rprx-vision");
          // Older imports lost the switch. Only default it for TCP + REALITY + Vision.
          if let Some(reality) = proxy.get_mut("reality-opts") {
            reality.as_object_mut()?.entry("support-x25519mlkem768").or_insert(json!(true));
          }
        }
        _ => return None,
      }
    }
    "trojan" => only(&fields, &["password"])?,
    "hysteria2" => {
      only(&fields, &["password", "obfs", "up_mbps", "down_mbps"])?;
      if let Some(obfs) = fields.get("obfs") {
        only(obfs, &["type", "password"])?;
        if required(obfs, "type")? != "salamander" {
          return None;
        }
        proxy["obfs"] = json!("salamander");
        proxy["obfs-password"] = json!(required(obfs, "password")?);
      }
      for (from, to) in [("up_mbps", "up"), ("down_mbps", "down")] {
        if let Some(v) = fields.get(from) {
          proxy[to] = json!(format!("{} Mbps", u32::try_from(v.as_u64()?).ok()?));
        }
      }
    }
    "tuic" => {
      only(
        &fields,
        &[
          "uuid",
          "password",
          "congestion_control",
          "udp_relay_mode",
          "zero_rtt_handshake",
        ],
      )?;
      let cc = string(&fields, "congestion_control", "cubic")?;
      let udp = string(&fields, "udp_relay_mode", "native")?;
      if !matches!(cc, "bbr" | "cubic" | "new_reno") || !matches!(udp, "native" | "quic") {
        return None;
      }
      proxy["password"] = json!(string(&fields, "password", "")?);
      proxy["congestion-controller"] = json!(cc);
      proxy["udp-relay-mode"] = json!(udp);
      if let Some(zero_rtt) = fields.get("zero_rtt_handshake") {
        proxy["reduce-rtt"] = json!(zero_rtt.as_bool()?);
      }
    }
    "http" | "socks" => {
      if kind == "socks" {
        only(&fields, &["username", "password", "version"])?;
        if string(&fields, "version", "5")? != "5" {
          return None;
        }
        proxy["type"] = json!("socks5");
      } else {
        only(&fields, &["username", "password"])?;
      }
      let user = string(&fields, "username", "")?;
      let password = string(&fields, "password", "")?;
      // Mihomo HTTP omits authorization entirely when either half is empty.
      if (user.is_empty() && !password.is_empty())
        || (kind == "http" && !user.is_empty() && password.is_empty())
        || (kind == "socks" && (user.len() > 255 || password.len() > 255))
      {
        return None;
      }
      if !user.is_empty() {
        proxy["username"] = json!(user);
        proxy["password"] = json!(password);
      }
    }
    _ => return None,
  }
  if let Some(enc) = fields.get("packet_encoding") {
    if !matches!(enc.as_str()?, "xudp" | "packetaddr") {
      return None;
    }
    proxy["packet-encoding"] = enc.clone();
  }
  Some(proxy)
}

#[cfg(test)]
mod tests {
  use super::super::{build_manual_proxy_outbound, convert_clash_proxy_to_node, parse_uri_line};
  use super::*;

  const ID: &str = "11111111-2222-3333-4444-555555555555";
  const PK: &str = "sCYo9mW-tQ4W4nV2fG0M_x8Z7Y5x4W3v2U1t0S9r8Q4";

  fn subscription(uri: &str) -> Value {
    parse_uri_line(uri).expect("parse fixture").outbound
  }

  #[test]
  fn manual_and_https_routes_keep_credentials_and_certificate_name() {
    let raw =
      build_manual_proxy_outbound("socks5h://demo:fixture%40pass@[::1]:1080", "test").unwrap();
    let socks = convert(&raw, "relay").unwrap();
    assert_eq!(
      socks,
      json!({
        "name":"relay", "type":"socks5", "server":"::1", "port":1080, "udp":true,
        "username":"demo", "password":"fixture@pass"
      })
    );
    let https = subscription("https://demo:fixture@192.0.2.5:8443?sni=proxy.example.com");
    let proxy = convert(&https, "landing").unwrap();
    assert_eq!(proxy["tls"], true);
    assert_eq!(proxy["sni"], "proxy.example.com");
    assert_eq!(proxy["skip-cert-verify"], false);
    assert_eq!(proxy["username"], "demo");
    let basic = build_manual_proxy_outbound("http://demo@localhost:3128", "test").unwrap();
    assert!(convert(&basic, "partial-auth").is_none());
  }

  #[test]
  fn vmess_ws_does_not_use_the_host_header_for_certificate_verification() {
    let mut raw = convert_clash_proxy_to_node(&json!({
      "type":"vmess", "server":"jp.example.com", "port":8443, "uuid":ID,
      "cipher":"aes-128-gcm", "alterId":3, "tls":true, "network":"ws",
      "ws-opts":{"path":"/ws", "headers":{"Host":"cdn.example.com"}}
    }))
    .unwrap()
    .outbound;
    let p = convert(&raw, "n1").unwrap();
    assert_eq!(p["servername"], "jp.example.com");
    assert_eq!(p["skip-cert-verify"], false);
    assert_eq!(p["cipher"], "aes-128-gcm");
    assert_eq!(p["alterId"], 3);
    assert_eq!(p["network"], "ws");
    assert_eq!(p["ws-opts"]["headers"]["Host"], "cdn.example.com");
    raw["tls"]["insecure"] = json!(true);
    assert_eq!(convert(&raw, "n1").unwrap()["skip-cert-verify"], true);
    raw["transport"]["path"] = json!("/ws?ed=1024");
    assert!(convert(&raw, "n1").is_none());
  }

  #[test]
  fn vless_reality_vision_and_compatible_xhttp_keep_different_options() {
    let mut raw = subscription(&format!(
      "vless://{ID}@sg.example.com:443?security=reality&pbk={PK}&sid=abcd&sni=cert.example.com&fp=ios&type=xhttp&path=%2Fx&host=cdn.example.com&mode=auto"
    ));
    raw["transport"]["extra"] = json!({"xPaddingBytes":"100-200", "noGRPCHeader":true});
    let p = convert(&raw, "n2").unwrap();
    assert_eq!(p["reality-opts"], json!({ "public-key":PK, "short-id":"abcd" }));
    assert_eq!(p["client-fingerprint"], "ios");
    assert_eq!(p["servername"], "cert.example.com");
    assert_eq!(p["network"], "xhttp");
    assert_eq!(
      p["xhttp-opts"],
      json!({
        "host":"cdn.example.com", "path":"/x", "mode":"auto", "x-padding-bytes":"100-200", "no-grpc-header":true
      })
    );
    raw.as_object_mut().unwrap().remove("transport");
    raw["tls"].as_object_mut().unwrap().remove("utls");
    raw["flow"] = json!("xtls-rprx-vision");
    let vision = convert(&raw, "n3").unwrap();
    assert_eq!(vision["flow"], "xtls-rprx-vision");
    assert_eq!(vision["client-fingerprint"], "chrome");
    assert_eq!(vision["reality-opts"]["support-x25519mlkem768"], true);
    let mut tls_only = raw.clone();
    tls_only["tls"].as_object_mut().unwrap().remove("reality");
    assert!(convert(&tls_only, "n4").unwrap().get("reality-opts").is_none());
    raw["tls"]["reality"]["short_id"] = json!("abc");
    assert!(convert(&raw, "n3").is_none());
  }

  #[test]
  fn xray_only_options_never_silently_turn_into_plain_tcp() {
    let raw = subscription(&format!(
      "vless://{ID}@sg.example.com:443?security=reality&pbk={PK}&sid=abcd&sni=cert.example.com&type=xhttp"
    ));
    for extra in [
      json!({"downloadSettings":{}}),
      json!({"noSSEHeader":true}),
      json!({"xmux":{}}),
    ] {
      let mut changed = raw.clone();
      changed["transport"]["extra"] = extra;
      assert!(convert(&changed, "x").is_none());
    }
    let mut spider = raw;
    spider["tls"]["reality"]["spider_x"] = json!("/home");
    assert!(convert(&spider, "x").is_none());
    let mut vmess = subscription(&format!(
      "vless://{ID}@sg.example.com:443?security=tls&type=xhttp"
    ));
    vmess["type"] = json!("vmess");
    assert!(convert(&vmess, "x").is_none());
    assert!(convert(
      &subscription("trojan://fixture@sg.example.com:443?type=xhttp"),
      "x"
    )
    .is_none());
  }

  #[test]
  fn grpc_and_http_transports_preserve_the_protocol() {
    let tr = subscription("trojan://fixture@tr.example.com:443?type=grpc&serviceName=demo&alpn=h2");
    let p = convert(&tr, "n4").unwrap();
    assert_eq!(p["grpc-opts"]["grpc-service-name"], "demo");
    assert_eq!(p["sni"], "tr.example.com");
    assert_eq!(p["alpn"], json!(["h2"]));
    let mut http = subscription(&format!(
      "vless://{ID}@n.example.com:443?type=h2&security=tls&path=%2Fproxy&host=cdn.example.com"
    ));
    let p = convert(&http, "n5").unwrap();
    assert_eq!(p["network"], "h2");
    assert_eq!(p["h2-opts"], json!({"host":["cdn.example.com"], "path":"/proxy"}));
    http.as_object_mut().unwrap().remove("tls");
    let p = convert(&http, "n6").unwrap();
    assert_eq!(p["network"], "http");
    assert_eq!(p["http-opts"]["method"], "PUT");
    assert_eq!(p["http-opts"]["headers"]["Host"], json!(["cdn.example.com"]));
  }

  #[test]
  fn ss_hysteria2_and_tuic_preserve_protocol_specific_settings() {
    let ss = subscription("ss://aes-256-gcm:fixture@hk.example.com:8388");
    let p = convert(&ss, "n7").unwrap();
    assert_eq!(p["type"], "ss");
    assert_eq!(p["cipher"], "aes-256-gcm");
    let hy = subscription("hy2://fixture@hy.example.com:443?obfs=salamander&obfs-password=demo&alpn=h3");
    let p = convert(&hy, "n8").unwrap();
    assert_eq!(p["obfs"], "salamander");
    assert_eq!(p["obfs-password"], "demo");
    assert_eq!(p["alpn"], json!(["h3"]));
    let tuic = subscription(&format!(
      "tuic://{ID}:fixture@kr.example.com:443?congestion_control=bbr"
    ));
    let p = convert(&tuic, "n9").unwrap();
    assert_eq!(p["congestion-controller"], "bbr");
    assert_eq!(p["uuid"], ID);
    assert_eq!(p["sni"], "kr.example.com");
  }

  #[test]
  fn raw_json_outbounds_reject_unsupported_credentials_and_extensions() {
    let mut raw = json!({
      "type":"shadowsocks", "server":"proxy.example.com", "server_port":"8388",
      "method":"2022-blake3-aes-128-gcm", "password":general_purpose::STANDARD.encode([1u8; 16])
    });
    assert_eq!(convert(&raw, "ss").unwrap()["port"], 8388);
    raw["password"] = json!("invalid-fixture");
    assert!(convert(&raw, "ss").is_none());
    raw["method"] = json!("aes-256-gcm");
    raw["plugin"] = json!("unsupported");
    assert!(convert(&raw, "ss").is_none());
    let mut socks = subscription("socks5://localhost:1080");
    socks["version"] = json!("4a");
    assert!(convert(&socks, "socks").is_none());
    socks["version"] = json!("5");
    socks["username"] = json!("u".repeat(256));
    assert!(convert(&socks, "socks").is_none());
  }

  #[test]
  fn unknown_and_malformed_settings_reject_mihomo_conversion() {
    let raw = subscription(&format!("vless://{ID}@n.example.com:443?security=tls"));
    for (key, value) in [
      ("detour", json!("upstream")),
      ("bind_interface", json!("en0")),
      ("server_port", json!(0)),
      ("server_port", json!(65536)),
      ("server", json!("bad/host")),
      ("uuid", json!("")),
      ("tls", json!({"enabled":true, "certificate_path":"/unused"})),
      ("tls", json!({"enabled":true, "insecure":"false"})),
      ("tls", json!({"enabled":false, "reality":{"enabled":true}})),
      ("transport", json!({"type":"kcp"})),
      ("transport", json!({"type":"ws", "unknown":true})),
      (
        "transport",
        json!({"type":"ws", "headers":{"Host":"example.com:bad"}}),
      ),
      (
        "transport",
        json!({"type":"xhttp", "host":"example.com\r\nHeader: test"}),
      ),
    ] {
      let mut changed = raw.clone();
      changed[key] = value;
      assert!(convert(&changed, "fallback").is_none(), "{key}");
    }
  }
}
