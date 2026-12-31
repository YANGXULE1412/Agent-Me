use crate::storage::{now_ms, normalize_uuid, McpClientServerRecord, McpClientTransport};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;
use url::Url;
use uuid::Uuid;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_TOOL_OUTPUT_CHARS: usize = 16_000;
#[cfg(desktop)]
const MAX_STDIO_STDOUT_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
  pub server_id: String,
  pub server_name: String,
  pub name: String,
  #[serde(default)]
  pub description: String,
  #[serde(default)]
  pub input_schema: Value,
  #[serde(default)]
  pub is_write_like: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolCallResult {
  pub server_id: String,
  pub tool_name: String,
  pub content: String,
  pub is_error: bool,
}

fn has_control_chars(s: &str) -> bool {
  s.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n')
}

pub fn validate_mcp_server(server: &McpClientServerRecord) -> Result<(), String> {
  if server.name.trim().is_empty() {
    return Err("MCP 服务器名称不能为空".to_string());
  }
  if has_control_chars(&server.name) {
    return Err("MCP 服务器名称包含非法控制字符".to_string());
  }
  match server.transport {
    McpClientTransport::Stdio => {
      let cmd = server.command.trim();
      if cmd.is_empty() {
        return Err("Stdio MCP 命令不能为空".to_string());
      }
      if has_control_chars(cmd) || cmd.chars().count() > 260 {
        return Err("Stdio MCP 命令无效或长度超限".to_string());
      }
      for arg in &server.args {
        if has_control_chars(arg) || arg.chars().count() > 1024 {
          return Err("Stdio MCP 参数包含非法控制字符或过长".to_string());
        }
      }
      for (k, v) in &server.env {
        if k.trim().is_empty() || has_control_chars(k) || has_control_chars(v) {
          return Err("Stdio MCP 环境变量包含非法键或控制字符".to_string());
        }
      }
    }
    McpClientTransport::Http => {
      let raw_url = server.url.trim();
      if raw_url.is_empty() || has_control_chars(raw_url) {
        return Err("HTTP MCP 地址不能为空且不能包含控制字符".to_string());
      }
      let parsed = Url::parse(raw_url).map_err(|_| "HTTP MCP 地址格式无效".to_string())?;
      let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
      if host.is_empty() {
        return Err("HTTP MCP 地址缺少有效主机名".to_string());
      }
      let is_local_http = parsed.scheme() == "http"
        && matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1");
      if parsed.scheme() != "https" && !is_local_http {
        return Err("HTTP MCP 仅支持 https:// 或本机 http://localhost".to_string());
      }
      for (k, v) in &server.headers {
        if k.trim().is_empty() || has_control_chars(k) || has_control_chars(v) {
          return Err("HTTP MCP 请求头包含非法名称或控制字符".to_string());
        }
      }
    }
  }
  Ok(())
}

pub fn classify_tool_write_like(
  name: &str,
  description: &str,
  annotations: Option<&Value>,
) -> bool {
  if let Some(ann) = annotations.and_then(|v| v.as_object()) {
    if ann.get("destructiveHint").and_then(|v| v.as_bool()) == Some(true) {
      return true;
    }
    if ann.get("readOnlyHint").and_then(|v| v.as_bool()) == Some(true) {
      return false;
    }
  }

  let mut tokens: Vec<String> = Vec::new();
  let mut cur = String::new();
  for ch in name.chars() {
    if !ch.is_ascii_alphanumeric() {
      if !cur.is_empty() {
        tokens.push(cur.to_ascii_lowercase());
        cur.clear();
      }
    } else if ch.is_ascii_uppercase() && !cur.is_empty() {
      tokens.push(cur.to_ascii_lowercase());
      cur.clear();
      cur.push(ch);
    } else {
      cur.push(ch);
    }
  }
  if !cur.is_empty() {
    tokens.push(cur.to_ascii_lowercase());
  }

  const WRITE_TOKENS: &[&str] = &[
    "write",
    "create",
    "update",
    "delete",
    "remove",
    "drop",
    "edit",
    "modify",
    "patch",
    "put",
    "post",
    "insert",
    "append",
    "exec",
    "execute",
    "run",
    "shell",
    "bash",
    "cmd",
    "command",
    "send",
    "publish",
    "push",
    "commit",
    "deploy",
    "install",
    "uninstall",
    "kill",
    "stop",
    "restart",
    "move",
    "rename",
    "chmod",
    "chown",
    "rm",
    "mkdir",
    "set",
    "save",
    "upsert",
    "clear",
    "reset",
    "purge",
    "revoke",
    "apply",
  ];
  if tokens.iter().any(|t| WRITE_TOKENS.contains(&t.as_str())) {
    return true;
  }

  let desc_low = description.to_ascii_lowercase();
  const DESC_WRITE_HINTS: &[&str] = &[
    "deletes ",
    "delete ",
    "removes ",
    "modifies ",
    "writes ",
    "overwrites ",
    "executes ",
    "runs a command",
    "run shell",
    "destructive",
    "删除",
    "写入",
    "修改",
    "覆盖",
    "执行命令",
  ];
  DESC_WRITE_HINTS.iter().any(|h| desc_low.contains(h))
}

pub fn parse_sse_jsonrpc_response(raw: &str, expected_id: u64) -> Result<Value, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("MCP 服务返回空响应".to_string());
  }
  if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
    return extract_jsonrpc_result_or_err(&val, Some(expected_id));
  }

  let mut data_buf = String::new();
  let mut matched: Option<Value> = None;
  let mut fallback: Option<Value> = None;

  let mut flush_event = |buf: &mut String| {
    let payload = buf.trim();
    if payload.is_empty() || payload == "[DONE]" {
      buf.clear();
      return;
    }
    if let Ok(val) = serde_json::from_str::<Value>(payload) {
      let id_matches = val.get("id").and_then(|v| v.as_u64()) == Some(expected_id);
      if id_matches {
        matched = Some(val);
      } else if val.get("result").is_some() || val.get("error").is_some() {
        fallback = Some(val);
      }
    }
    buf.clear();
  };

  for line in raw.lines() {
    let l = line.trim_end_matches('\r');
    if l.is_empty() {
      flush_event(&mut data_buf);
      continue;
    }
    if let Some(rest) = l.strip_prefix("data:") {
      if !data_buf.is_empty() {
        data_buf.push('\n');
      }
      data_buf.push_str(rest.trim_start());
    }
  }
  flush_event(&mut data_buf);

  if let Some(val) = matched.or(fallback) {
    extract_jsonrpc_result_or_err(&val, None)
  } else {
    Err("无法从 MCP SSE 响应中解析 JSON-RPC 结果".to_string())
  }
}

fn extract_jsonrpc_result_or_err(val: &Value, expected_id: Option<u64>) -> Result<Value, String> {
  if let Some(exp) = expected_id {
    if let Some(actual) = val.get("id").and_then(|v| v.as_u64()) {
      if actual != exp {
        return Err(format!("MCP JSON-RPC 响应 ID 不匹配（期望 {exp}，实际 {actual}）"));
      }
    }
  }
  if let Some(err) = val.get("error") {
    let msg = err
      .get("message")
      .and_then(|v| v.as_str())
      .unwrap_or("MCP 返回未知错误");
    return Err(msg.to_string());
  }
  val
    .get("result")
    .cloned()
    .ok_or_else(|| "MCP JSON-RPC 响应缺少 result 字段".to_string())
}

fn parse_string_vec(val: Option<&Value>) -> Vec<String> {
  val
    .and_then(|v| v.as_array())
    .map(|arr| {
      arr
        .iter()
        .filter_map(|item| item.as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .take(64)
        .collect()
    })
    .unwrap_or_default()
}

fn parse_string_map(val: Option<&Value>) -> BTreeMap<String, String> {
  let mut out = BTreeMap::new();
  if let Some(obj) = val.and_then(|v| v.as_object()) {
    for (k, v) in obj.iter().take(64) {
      if let Some(s) = v.as_str() {
        out.insert(k.trim().to_string(), s.to_string());
      }
    }
  }
  out
}

fn parse_single_server_obj(name_hint: Option<&str>, obj: &serde_json::Map<String, Value>) -> Result<McpClientServerRecord, String> {
  let raw_id = obj
    .get("id")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty());
  let id = raw_id
    .and_then(normalize_uuid)
    .unwrap_or_else(|| Uuid::new_v4().hyphenated().to_string());
  let name = obj
    .get("name")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .or(name_hint.map(str::trim).filter(|s| !s.is_empty()))
    .ok_or_else(|| "导入配置缺少服务器名称".to_string())?
    .chars()
    .take(60)
    .collect::<String>();

  let command = obj
    .get("command")
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("")
    .to_string();
  let url = obj
    .get("url")
    .or_else(|| obj.get("serverUrl"))
    .or_else(|| obj.get("endpoint"))
    .and_then(|v| v.as_str())
    .map(str::trim)
    .unwrap_or("")
    .to_string();

  let explicit_transport = obj
    .get("transport")
    .or_else(|| obj.get("type"))
    .and_then(|v| v.as_str())
    .map(|s| s.trim().to_ascii_lowercase());
  let transport = match explicit_transport.as_deref() {
    Some("http" | "sse" | "streamable-http" | "streamable_http") => McpClientTransport::Http,
    Some("stdio") => McpClientTransport::Stdio,
    _ => {
      if !url.is_empty() && command.is_empty() {
        McpClientTransport::Http
      } else {
        McpClientTransport::Stdio
      }
    }
  };

  let enabled = obj
    .get("enabled")
    .and_then(|v| v.as_bool())
    .unwrap_or(true);
  let require_approval_for_writes = obj
    .get("requireApprovalForWrites")
    .or_else(|| obj.get("require_approval_for_writes"))
    .and_then(|v| v.as_bool())
    .unwrap_or(true);

  let rec = McpClientServerRecord {
    id,
    name,
    enabled,
    transport,
    command,
    args: parse_string_vec(obj.get("args")),
    env: parse_string_map(obj.get("env")),
    url,
    headers: parse_string_map(obj.get("headers")),
    allowed_tools: parse_string_vec(
      obj.get("allowedTools").or_else(|| obj.get("allowed_tools")),
    ),
    require_approval_for_writes,
    created_at_ms: obj
      .get("createdAtMs")
      .or_else(|| obj.get("created_at_ms"))
      .and_then(|v| v.as_u64())
      .unwrap_or_else(now_ms),
  };
  validate_mcp_server(&rec)?;
  Ok(rec)
}

pub fn parse_mcp_servers_import_json(raw: &str) -> Result<Vec<McpClientServerRecord>, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("导入 JSON 不能为空".to_string());
  }
  let parsed: Value =
    serde_json::from_str(trimmed).map_err(|e| format!("解析 MCP 配置 JSON 失败: {e}"))?;

  let mut out = Vec::new();
  if let Some(arr) = parsed.as_array() {
    for item in arr.iter().take(64) {
      let obj = item
        .as_object()
        .ok_or_else(|| "MCP 服务器数组项必须是 JSON 对象".to_string())?;
      out.push(parse_single_server_obj(None, obj)?);
    }
  } else if let Some(root) = parsed.as_object() {
    if let Some(servers_obj) = root
      .get("mcpServers")
      .or_else(|| root.get("mcp_servers"))
      .and_then(|v| v.as_object())
    {
      for (name, val) in servers_obj.iter().take(64) {
        let obj = val
          .as_object()
          .ok_or_else(|| format!("MCP 服务器「{name}」配置必须是 JSON 对象"))?;
        out.push(parse_single_server_obj(Some(name), obj)?);
      }
    } else if let Some(arr) = root.get("servers").and_then(|v| v.as_array()) {
      for item in arr.iter().take(64) {
        let obj = item
          .as_object()
          .ok_or_else(|| "servers 数组项必须是 JSON 对象".to_string())?;
        out.push(parse_single_server_obj(None, obj)?);
      }
    } else if root.contains_key("command") || root.contains_key("url") {
      out.push(parse_single_server_obj(None, root)?);
    } else {
      return Err("未识别的 MCP 导入格式（支持 {\"mcpServers\": {...}} 或数组）".to_string());
    }
  } else {
    return Err("MCP 导入 JSON 根节点必须是对象或数组".to_string());
  }

  if out.is_empty() {
    return Err("导入配置中未包含任何 MCP 服务器".to_string());
  }
  Ok(out)
}

#[cfg(desktop)]
struct ChildKillGuard(Option<std::process::Child>);

#[cfg(desktop)]
impl ChildKillGuard {
  fn kill_and_reap_sync(&mut self) {
    if let Some(mut child) = self.0.take() {
      let _ = child.kill();
      let _ = child.wait();
    }
  }

  async fn kill_and_reap_async(&mut self) {
    if let Some(mut child) = self.0.take() {
      let _ = child.kill();
      let _ = tokio::task::spawn_blocking(move || {
        let _ = child.wait();
      })
      .await;
    }
  }
}

#[cfg(desktop)]
impl Drop for ChildKillGuard {
  fn drop(&mut self) {
    self.kill_and_reap_sync();
  }
}

#[cfg(desktop)]
async fn stdio_jsonrpc_call(
  server: &McpClientServerRecord,
  method: &str,
  params: Value,
) -> Result<Value, String> {
  stdio_jsonrpc_call_with_timeout(server, method, params, Duration::from_secs(REQUEST_TIMEOUT_SECS))
    .await
}

#[cfg(desktop)]
async fn stdio_jsonrpc_call_with_timeout(
  server: &McpClientServerRecord,
  method: &str,
  params: Value,
  timeout: Duration,
) -> Result<Value, String> {
  use std::io::{BufRead, BufReader, Write};
  use std::process::{Command, Stdio};

  let mut cmd = Command::new(server.command.trim());
  cmd
    .args(&server.args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
  for (k, v) in &server.env {
    cmd.env(k, v);
  }
  #[cfg(windows)]
  {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
  }

  let child = cmd
    .spawn()
    .map_err(|e| format!("启动 MCP Stdio 进程失败（{}）：{e}", server.command))?;
  let mut guard = ChildKillGuard(Some(child));

  let mut stdin = guard
    .0
    .as_mut()
    .and_then(|c| c.stdin.take())
    .ok_or_else(|| "无法获取 MCP 进程标准输入".to_string())?;
  let stdout = guard
    .0
    .as_mut()
    .and_then(|c| c.stdout.take())
    .ok_or_else(|| "无法获取 MCP 进程标准输出".to_string())?;

  let method_owned = method.to_string();
  let mut io_task = tokio::task::spawn_blocking(move || -> Result<Value, String> {
    let init_req = json!({
      "jsonrpc": "2.0",
      "id": 1,
      "method": "initialize",
      "params": {
        "protocolVersion": MCP_PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": { "name": "AgentMe", "version": env!("CARGO_PKG_VERSION") }
      }
    });
    let init_notif = json!({
      "jsonrpc": "2.0",
      "method": "notifications/initialized"
    });
    let target_req = json!({
      "jsonrpc": "2.0",
      "id": 2,
      "method": method_owned,
      "params": params
    });

    let write_res: Result<(), String> = (|| {
      writeln!(stdin, "{init_req}").map_err(|e| format!("写入 MCP initialize 失败: {e}"))?;
      writeln!(stdin, "{init_notif}").map_err(|e| format!("写入 MCP initialized 失败: {e}"))?;
      writeln!(stdin, "{target_req}").map_err(|e| format!("写入 MCP 请求失败: {e}"))?;
      stdin.flush().map_err(|e| format!("刷新 MCP 标准输入失败: {e}"))?;
      Ok(())
    })();
    drop(stdin);

    if let Err(err) = write_res {
      return Err(err);
    }

    let mut reader = BufReader::new(stdout);
    let mut total_bytes = 0usize;
    let mut found: Option<Result<Value, String>> = None;
    let mut line = String::new();
    while total_bytes < MAX_STDIO_STDOUT_BYTES {
      line.clear();
      match reader.read_line(&mut line) {
        Ok(0) => break,
        Ok(n) => {
          total_bytes += n;
          let trimmed = line.trim();
          if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
          }
          if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if val.get("id").and_then(|v| v.as_u64()) == Some(2) {
              found = Some(extract_jsonrpc_result_or_err(&val, Some(2)));
              break;
            }
          }
        }
        Err(err) => {
          found = Some(Err(format!("读取 MCP 标准输出失败: {err}")));
          break;
        }
      }
    }
    found.unwrap_or_else(|| Err("MCP Stdio 进程未返回对应 JSON-RPC 响应".to_string()))
  });

  match tokio::time::timeout(timeout, &mut io_task).await {
    Ok(join_res) => {
      guard.kill_and_reap_async().await;
      join_res.map_err(|e| format!("MCP Stdio 执行任务异常: {e}"))?
    }
    Err(_) => {
      guard.kill_and_reap_async().await;
      let _ = tokio::time::timeout(Duration::from_millis(500), io_task).await;
      Err(format!(
        "MCP Stdio 请求超时（>{}s）",
        timeout.as_secs().max(1)
      ))
    }
  }
}

#[cfg(not(desktop))]
async fn stdio_jsonrpc_call(
  _server: &McpClientServerRecord,
  _method: &str,
  _params: Value,
) -> Result<Value, String> {
  Err("移动端不支持本地 Stdio MCP 进程，请使用 HTTP/SSE MCP 服务器".to_string())
}

async fn http_jsonrpc_call(
  server: &McpClientServerRecord,
  method: &str,
  params: Value,
) -> Result<Value, String> {
  let client = crate::platform::new_reqwest_client_builder()
    .connect_timeout(Duration::from_secs(8))
    .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
    .build()
    .map_err(|e| format!("初始化 MCP HTTP 客户端失败: {e}"))?;

  let mut session_id: Option<String> = None;
  let init_body = json!({
    "jsonrpc": "2.0",
    "id": 1,
    "method": "initialize",
    "params": {
      "protocolVersion": MCP_PROTOCOL_VERSION,
      "capabilities": {},
      "clientInfo": { "name": "AgentMe", "version": env!("CARGO_PKG_VERSION") }
    }
  });
  let mut init_req = client
    .post(server.url.trim())
    .header(reqwest::header::CONTENT_TYPE, "application/json")
    .header(
      reqwest::header::ACCEPT,
      "application/json, text/event-stream",
    )
    .json(&init_body);
  for (k, v) in &server.headers {
    init_req = init_req.header(k.trim(), v.as_str());
  }
  if let Ok(resp) = init_req.send().await {
    if let Some(sid) = resp
      .headers()
      .get("mcp-session-id")
      .and_then(|v| v.to_str().ok())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    {
      session_id = Some(sid.to_string());
    }
  }

  let req_body = json!({
    "jsonrpc": "2.0",
    "id": 2,
    "method": method,
    "params": params
  });
  let mut req = client
    .post(server.url.trim())
    .header(reqwest::header::CONTENT_TYPE, "application/json")
    .header(
      reqwest::header::ACCEPT,
      "application/json, text/event-stream",
    )
    .json(&req_body);
  if let Some(ref sid) = session_id {
    req = req.header("Mcp-Session-Id", sid.as_str());
  }
  for (k, v) in &server.headers {
    req = req.header(k.trim(), v.as_str());
  }
  let resp = req
    .send()
    .await
    .map_err(|e| format!("请求 HTTP MCP 失败: {e}"))?;
  let status = resp.status();
  let body = resp
    .text()
    .await
    .map_err(|e| format!("读取 HTTP MCP 响应失败: {e}"))?;
  if !status.is_success() {
    let snippet: String = body.trim().chars().take(200).collect();
    return Err(format!("HTTP MCP 返回状态码 {}：{snippet}", status.as_u16()));
  }
  parse_sse_jsonrpc_response(&body, 2)
}

async fn send_mcp_request(
  server: &McpClientServerRecord,
  method: &str,
  params: Value,
) -> Result<Value, String> {
  validate_mcp_server(server)?;
  match server.transport {
    McpClientTransport::Stdio => stdio_jsonrpc_call(server, method, params).await,
    McpClientTransport::Http => http_jsonrpc_call(server, method, params).await,
  }
}

pub async fn list_tools_for_server(
  server: &McpClientServerRecord,
) -> Result<Vec<McpToolInfo>, String> {
  let result = send_mcp_request(server, "tools/list", json!({})).await?;
  let tools_arr = result
    .get("tools")
    .and_then(|v| v.as_array())
    .ok_or_else(|| "MCP tools/list 响应缺少 tools 数组".to_string())?;
  let mut out = Vec::with_capacity(tools_arr.len().min(128));
  for item in tools_arr.iter().take(128) {
    let Some(name) = item
      .get("name")
      .and_then(|v| v.as_str())
      .map(str::trim)
      .filter(|s| !s.is_empty())
    else {
      continue;
    };
    let description = item
      .get("description")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .trim()
      .chars()
      .take(400)
      .collect::<String>();
    let input_schema = item
      .get("inputSchema")
      .or_else(|| item.get("input_schema"))
      .cloned()
      .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
    let is_write_like = classify_tool_write_like(name, &description, item.get("annotations"));
    out.push(McpToolInfo {
      server_id: server.id.clone(),
      server_name: server.name.clone(),
      name: name.to_string(),
      description,
      input_schema,
      is_write_like,
    });
  }
  Ok(out)
}

pub async fn call_tool_on_server(
  server: &McpClientServerRecord,
  tool_name: &str,
  arguments: Value,
) -> Result<McpToolCallResult, String> {
  let clean_tool = tool_name.trim();
  if clean_tool.is_empty() || has_control_chars(clean_tool) {
    return Err("MCP 工具名称无效".to_string());
  }
  if !server.allowed_tools.is_empty() && !server.allowed_tools.iter().any(|t| t == clean_tool) {
    return Err(format!("工具「{clean_tool}」未在允许白名单中"));
  }
  let args_obj = if arguments.is_object() {
    arguments
  } else {
    json!({})
  };
  let result = send_mcp_request(
    server,
    "tools/call",
    json!({
      "name": clean_tool,
      "arguments": args_obj,
    }),
  )
  .await?;
  let is_error = result
    .get("isError")
    .and_then(|v| v.as_bool())
    .unwrap_or(false);
  let mut text_parts: Vec<String> = Vec::new();
  if let Some(arr) = result.get("content").and_then(|v| v.as_array()) {
    for part in arr {
      if let Some(txt) = part.get("text").and_then(|v| v.as_str()) {
        if !txt.trim().is_empty() {
          text_parts.push(txt.to_string());
        }
      } else if let Ok(serialized) = serde_json::to_string(part) {
        text_parts.push(serialized);
      }
    }
  } else if let Some(txt) = result.as_str() {
    text_parts.push(txt.to_string());
  } else if let Ok(serialized) = serde_json::to_string(&result) {
    text_parts.push(serialized);
  }
  let combined = text_parts.join("\n");
  let content: String = combined.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
  Ok(McpToolCallResult {
    server_id: server.id.clone(),
    tool_name: clean_tool.to_string(),
    content,
    is_error,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_import_json_supports_mcp_servers_map_and_array() {
    let map_json = r#"{
      "mcpServers": {
        "filesystem": {
          "command": "npx",
          "args": ["-y", "@modelcontextprotocol/server-filesystem", "/tmp"],
          "env": { "NODE_ENV": "production" }
        },
        "remoteDocs": {
          "url": "https://mcp.example.com/sse",
          "headers": { "Authorization": "Bearer secret" }
        }
      }
    }"#;
    let parsed = parse_mcp_servers_import_json(map_json).expect("map import should parse");
    assert_eq!(parsed.len(), 2);
    let fs = parsed.iter().find(|s| s.name == "filesystem").unwrap();
    assert_eq!(fs.transport, McpClientTransport::Stdio);
    assert_eq!(fs.command, "npx");
    assert_eq!(fs.args.len(), 3);
    assert!(fs.require_approval_for_writes);
    let remote = parsed.iter().find(|s| s.name == "remoteDocs").unwrap();
    assert_eq!(remote.transport, McpClientTransport::Http);
    assert_eq!(remote.url, "https://mcp.example.com/sse");

    let arr_json = r#"[{"name":"localHttp","url":"http://127.0.0.1:8787/mcp"}]"#;
    let parsed_arr = parse_mcp_servers_import_json(arr_json).expect("array import should parse");
    assert_eq!(parsed_arr.len(), 1);
    assert_eq!(parsed_arr[0].transport, McpClientTransport::Http);
  }

  #[test]
  fn classify_write_like_respects_annotations_and_heuristics() {
    assert!(!classify_tool_write_like("list_files", "List directory contents", None));
    assert!(!classify_tool_write_like("searchNotes", "Find matching notes", None));
    assert!(classify_tool_write_like("write_file", "Write content", None));
    assert!(classify_tool_write_like("deleteRecord", "Remove row", None));
    assert!(classify_tool_write_like("runShell", "Execute shell", None));
    assert!(classify_tool_write_like("custom_op", "Modifies user profile", None));

    let readonly_ann = json!({ "readOnlyHint": true });
    assert!(!classify_tool_write_like("run_query", "Execute read-only SQL", Some(&readonly_ann)));

    let destructive_ann = json!({ "readOnlyHint": true, "destructiveHint": true });
    assert!(classify_tool_write_like("inspect_item", "Read item", Some(&destructive_ann)));
  }

  #[test]
  fn parse_sse_response_handles_sse_stream_and_plain_json_and_errors() {
    let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"ping\"}]}}\n\n";
    let res = parse_sse_jsonrpc_response(sse, 2).expect("sse should match id 2");
    assert_eq!(res["tools"][0]["name"], "ping");

    let plain = r#"{"jsonrpc":"2.0","id":2,"result":{"ok":1}}"#;
    assert_eq!(parse_sse_jsonrpc_response(plain, 2).unwrap()["ok"], 1);

    let err_sse = "data: {\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32601,\"message\":\"Method not found\"}}\n\n";
    let err = parse_sse_jsonrpc_response(err_sse, 2).unwrap_err();
    assert!(err.contains("Method not found"));
  }

  #[test]
  fn validate_mcp_server_rejects_unsafe_inputs() {
    let base = McpClientServerRecord {
      id: "11111111-1111-4111-8111-111111111111".to_string(),
      name: "Test".to_string(),
      enabled: true,
      transport: McpClientTransport::Stdio,
      command: "".to_string(),
      args: vec![],
      env: BTreeMap::new(),
      url: String::new(),
      headers: BTreeMap::new(),
      allowed_tools: vec![],
      require_approval_for_writes: true,
      created_at_ms: 0,
    };
    assert!(validate_mcp_server(&base).is_err());

    let mut bad_cmd = base.clone();
    bad_cmd.command = "npx\nrm -rf /".to_string();
    assert!(validate_mcp_server(&bad_cmd).is_err());

    let mut bad_http = base.clone();
    bad_http.transport = McpClientTransport::Http;
    bad_http.url = "http://remote.example.com/mcp".to_string();
    assert!(validate_mcp_server(&bad_http).is_err());

    let mut ok_local = bad_http.clone();
    ok_local.url = "http://localhost:8080/mcp".to_string();
    assert!(validate_mcp_server(&ok_local).is_ok());

    let mut ok_https = bad_http;
    ok_https.url = "https://mcp.example.com/v1".to_string();
    assert!(validate_mcp_server(&ok_https).is_ok());
  }

  #[cfg(all(desktop, unix))]
  #[tokio::test]
  async fn stdio_jsonrpc_timeout_kills_child_and_unblocks_reader() {
    let srv = McpClientServerRecord {
      id: "22222222-2222-4222-8222-222222222222".to_string(),
      name: "HangTest".to_string(),
      enabled: true,
      transport: McpClientTransport::Stdio,
      command: "/bin/sleep".to_string(),
      args: vec!["30".to_string()],
      env: BTreeMap::new(),
      url: String::new(),
      headers: BTreeMap::new(),
      allowed_tools: vec![],
      require_approval_for_writes: true,
      created_at_ms: 0,
    };
    let started = std::time::Instant::now();
    let err = stdio_jsonrpc_call_with_timeout(
      &srv,
      "tools/list",
      json!({}),
      Duration::from_millis(120),
    )
    .await
    .unwrap_err();
    assert!(err.contains("超时"), "unexpected err: {err}");
    assert!(
      started.elapsed() < Duration::from_secs(3),
      "timeout cleanup took too long: {:?}",
      started.elapsed()
    );
  }
}
