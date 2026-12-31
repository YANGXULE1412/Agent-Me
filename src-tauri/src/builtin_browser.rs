#[cfg(desktop)]
use crate::browser_bridge::{BrowserAction, PageElementInfo, PageSnapshot};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(desktop)]
use std::collections::HashMap;
#[cfg(desktop)]
use std::path::Path;
#[cfg(desktop)]
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
#[cfg(desktop)]
use std::time::Duration;
#[cfg(desktop)]
use tauri::{AppHandle, Emitter, Manager};

#[allow(dead_code)]
pub const MAX_SCREENSHOT_BYTES: usize = 1_500_000;
#[allow(dead_code)]
pub const MAX_SCREENSHOT_BASE64_LEN: usize = 2_200_000;

#[allow(dead_code)]
pub const BUILTIN_BROWSER_LABEL: &str = "builtin_browser";
pub const DEFAULT_BUILTIN_BROWSER_URL: &str = "https://www.bing.com";
pub const BUILTIN_BROWSER_CMD_HOST: &str = "__maam_browser_cmd.local";
pub const BUILTIN_BROWSER_EVT_HOST: &str = "__maam_bb_evt.local";
#[cfg_attr(not(desktop), allow(dead_code))]
pub const MAX_BUILTIN_BROWSER_TABS: usize = 16;

#[allow(dead_code)]
pub fn strip_browser_control_prefix(raw: &str) -> (&str, bool) {
  let t = raw.trim();
  let lower = t.to_ascii_lowercase();
  for prefix in ["/web ", "/web\t", "/browser ", "/browser\t"] {
    if lower.starts_with(prefix) {
      return (t[prefix.len()..].trim_start(), true);
    }
  }
  for prefix in ["/浏览器", "@浏览器", "浏览器:", "浏览器："] {
    if let Some(rest) = t.strip_prefix(prefix) {
      return (rest.trim_start(), true);
    }
  }
  (t, false)
}

#[allow(dead_code)]
fn contains_ascii_word(lower: &str, word: &str) -> bool {
  let bytes = lower.as_bytes();
  let wlen = word.len();
  let mut idx = 0;
  while let Some(pos) = lower[idx..].find(word) {
    let start = idx + pos;
    let end = start + wlen;
    let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
    let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
    if left_ok && right_ok {
      return true;
    }
    idx = start + 1;
  }
  false
}

#[allow(dead_code)]
fn contains_domain_hint(lower: &str) -> bool {
  if lower.contains("http://") || lower.contains("https://") || lower.contains("www.") {
    return true;
  }
  const TLDS: [&str; 12] = [
    ".com", ".cn", ".org", ".net", ".io", ".dev", ".ai", ".app", ".gov", ".edu", ".tv", ".co",
  ];
  let bytes = lower.as_bytes();
  for tld in TLDS {
    let mut idx = 0;
    while let Some(pos) = lower[idx..].find(tld) {
      let start = idx + pos;
      let end = start + tld.len();
      let left_ok = start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'-');
      let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
      if left_ok && right_ok {
        return true;
      }
      idx = start + 1;
    }
  }
  false
}

#[allow(dead_code)]
pub fn is_browser_control_intent(raw: &str) -> bool {
  let (t, forced) = strip_browser_control_prefix(raw);
  if t.is_empty() {
    return false;
  }
  if forced {
    return true;
  }
  let lower = t.to_ascii_lowercase();
  if contains_domain_hint(&lower) {
    return true;
  }
  const PAGE_WORDS: [&str; 30] = [
    "浏览器",
    "网页",
    "页面",
    "网站",
    "网址",
    "链接",
    "标签页",
    "右边",
    "右侧",
    "当前页",
    "这个页",
    "这页",
    "上一页",
    "下一页",
    "刷新页面",
    "刷新一下",
    "返回上一页",
    "后退",
    "前进",
    "滚动",
    "往下滑",
    "往上滑",
    "向下滚",
    "向上滚",
    "滑到底",
    "回顶部",
    "填表",
    "表单",
    "热搜",
    "webpage",
  ];
  if PAGE_WORDS.iter().any(|w| lower.contains(w))
    || lower.contains("browser")
    || lower.contains("website")
  {
    return true;
  }

  const UI_ACTIONS: [&str; 11] = [
    "点击",
    "点一下",
    "点开",
    "点进",
    "点第",
    "选第",
    "输入到",
    "填入",
    "勾选",
    "提交表单",
    "切换标签",
  ];
  if UI_ACTIONS.iter().any(|w| t.contains(w))
    || ["click", "scroll", "reload", "refresh"]
      .iter()
      .any(|w| contains_ascii_word(&lower, w))
    || lower.contains("go back")
  {
    return true;
  }

  const OPEN_VERBS: [&str; 9] = [
    "打开",
    "访问",
    "前往",
    "跳转",
    "进一下",
    "去看看",
    "帮我打开",
    "帮我进",
    "上一下",
  ];
  const SITE_TARGETS: [&str; 25] = [
    "百度",
    "必应",
    "谷歌",
    "知乎",
    "小红书",
    "微博",
    "淘宝",
    "京东",
    "拼多多",
    "b站",
    "哔哩哔哩",
    "抖音",
    "豆瓣",
    "掘金",
    "csdn",
    "github",
    "youtube",
    "twitter",
    "维基",
    "百科",
    "官网",
    "首页",
    "新闻",
    "google",
    "bing",
  ];
  if OPEN_VERBS.iter().any(|verb| {
    lower
      .find(verb)
      .is_some_and(|pos| SITE_TARGETS.iter().any(|site| lower[pos + verb.len()..].contains(site)))
  }) {
    return true;
  }

  const WEB_SEARCH: [&str; 15] = [
    "网上搜",
    "上网搜",
    "百度搜",
    "谷歌搜",
    "必应搜",
    "去搜",
    "搜一下",
    "搜一搜",
    "搜索一下",
    "帮我搜",
    "查一下今天",
    "查一下今日",
    "查一下最新",
    "查实时",
    "查天气",
  ];
  if WEB_SEARCH.iter().any(|w| t.contains(w)) {
    return true;
  }

  const READ_VERBS: [&str; 8] = [
    "总结",
    "概括",
    "翻译",
    "提取",
    "分析",
    "读一下",
    "看一下",
    "解释一下",
  ];
  const READ_REFS: [&str; 10] = [
    "网页",
    "页面",
    "文章",
    "内容",
    "右边",
    "右侧",
    "当前",
    "这个",
    "这页",
    "上面",
  ];
  if READ_VERBS.iter().any(|verb| {
    t.find(verb).is_some_and(|pos| {
      let tail: String = t[pos + verb.len()..].chars().take(10).collect();
      READ_REFS.iter().any(|r| tail.contains(r))
    })
  }) {
    return true;
  }

  if t.chars().count() <= 24 {
    const EXACT_CMDS: [&str; 12] = [
      "下一页",
      "上一页",
      "往下翻",
      "往上翻",
      "往下滑",
      "往上滑",
      "再往下",
      "继续往下",
      "继续翻",
      "返回",
      "后退",
      "刷新",
    ];
    if EXACT_CMDS.contains(&t)
      || t.starts_with("搜")
      || t.starts_with("打开")
      || t.starts_with("点击")
      || t.starts_with("点第")
      || t.starts_with("看第")
    {
      return true;
    }
    if let Some(rest) = t.strip_prefix('点') {
      let core = rest.strip_suffix('个').unwrap_or(rest);
      if !core.is_empty()
        && core
          .chars()
          .all(|c| c.is_ascii_digit() || "一二三四五六七八九十".contains(c))
      {
        return true;
      }
    }
  }
  false
}

pub fn extract_direct_browser_command(url: &url::Url) -> Option<String> {
  if url.host_str() != Some(BUILTIN_BROWSER_CMD_HOST) {
    return None;
  }
  url
    .query_pairs()
    .find(|(k, _)| k == "msg")
    .map(|(_, v)| v.trim().to_string())
    .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserChatTurn {
  pub role: String,
  pub content: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MuseTabPhase {
  Created,
  Running,
  Confirmed,
  Blank,
  Unconfirmed,
  Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuseTabActivity {
  pub account_uuid: String,
  pub tab_id: String,
  pub action: String,
  pub phase: MuseTabPhase,
  pub sequence: u64,
  pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MuseBrowserPluginStatus {
  pub enabled: bool,
  pub running: bool,
  pub connected: bool,
  pub read_only: bool,
  pub allow_all_muse_background: bool,
  pub relay_mode: String,
  pub enrolled_muse_count: usize,
  #[serde(default)]
  pub active_muse_tabs: usize,
  #[serde(default)]
  pub tab_activities: Vec<MuseTabActivity>,
  #[serde(default)]
  pub native_connected_uuids: Vec<String>,
  #[serde(default)]
  pub native_errors: std::collections::BTreeMap<String, String>,
  pub last_activity: Option<String>,
  pub last_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum MuseShareRequest {
  Start {
    account_uuid: String,
    tab_id: String,
    relay_url: String,
    device_key: String,
    #[serde(default)]
    background: bool,
    #[serde(default)]
    read_only: bool,
    #[serde(default)]
    allow_all_muse: bool,
  },
  Stop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserTabInfo {
  pub id: String,
  pub title: String,
  pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserRecoverableTab {
  pub id: String,
  pub title: String,
  pub url: String,
  pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserState {
  pub url: String,
  pub title: String,
  pub ready: bool,
  pub active_tab_id: String,
  pub tabs: Vec<BuiltinBrowserTabInfo>,
  pub proxy_mode: String,
  #[serde(default)]
  pub muse_sharing: bool,
  #[serde(default)]
  pub muse_plugin_status: Option<MuseBrowserPluginStatus>,
  #[serde(default)]
  pub proxy_blocked_error: Option<String>,
  #[serde(default)]
  pub recoverable_tabs: Vec<BuiltinBrowserRecoverableTab>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserEvent {
  pub task_id: String,
  pub kind: String,
  pub step: usize,
  pub max_steps: usize,
  pub thought: String,
  pub action_summary: String,
  pub page_url: String,
  pub page_title: String,
  pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserNavEvent {
  pub url: String,
  pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinBrowserSelectionEvent {
  pub action: String,
  pub text: String,
  pub page_url: String,
  pub page_title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(desktop), allow(dead_code))]
pub enum BuiltinBrowserJsEvent {
  Nav {
    url: String,
    title: String,
  },
  Selection {
    action: String,
    text: String,
    page_url: String,
    page_title: String,
  },
  TogglePane,
}

#[cfg_attr(not(desktop), allow(dead_code))]
pub fn parse_builtin_browser_evt(url: &url::Url) -> Option<BuiltinBrowserJsEvent> {
  if url.host_str() != Some(BUILTIN_BROWSER_EVT_HOST) {
    return None;
  }
  let mut kind = String::new();
  let mut nav_url = String::new();
  let mut title = String::new();
  let mut act = String::new();
  let mut text = String::new();
  for (k, v) in url.query_pairs() {
    match k.as_ref() {
      "kind" => kind = v.trim().to_string(),
      "url" => nav_url = v.trim().to_string(),
      "title" => title = v.trim().to_string(),
      "act" => act = v.trim().to_string(),
      "text" => text = v.trim().to_string(),
      _ => {}
    }
  }
  match kind.as_str() {
    "nav" if !nav_url.is_empty() && nav_url != "about:blank" => Some(BuiltinBrowserJsEvent::Nav {
      url: nav_url,
      title,
    }),
    "sel" if !act.is_empty() && !text.is_empty() => Some(BuiltinBrowserJsEvent::Selection {
      action: act,
      text,
      page_url: nav_url,
      page_title: title,
    }),
    "toggle_pane" => Some(BuiltinBrowserJsEvent::TogglePane),
    _ => None,
  }
}

pub fn strip_html_to_text(html: &str) -> String {
  let mut out = String::with_capacity(html.len().min(8192));
  let lower = html.to_ascii_lowercase();
  let bytes = html.as_bytes();
  let lbytes = lower.as_bytes();
  let mut i = 0usize;
  let mut in_tag = false;
  let mut skip_tag: Option<&'static str> = None;

  while i < bytes.len() {
    if let Some(end_tag) = skip_tag {
      if lbytes[i..].starts_with(end_tag.as_bytes()) {
        i += end_tag.len();
        skip_tag = None;
        continue;
      }
      let next_char_len = html[i..].chars().next().map_or(1, char::len_utf8);
      i += next_char_len;
      continue;
    }
    if in_tag {
      if bytes[i] == b'>' {
        in_tag = false;
        out.push(' ');
      }
      i += 1;
      continue;
    }
    if bytes[i] == b'<' {
      if lbytes[i..].starts_with(b"<script") {
        skip_tag = Some("</script>");
        i += 7;
        continue;
      }
      if lbytes[i..].starts_with(b"<style") {
        skip_tag = Some("</style>");
        i += 6;
        continue;
      }
      if lbytes[i..].starts_with(b"<noscript") {
        skip_tag = Some("</noscript>");
        i += 9;
        continue;
      }
      in_tag = true;
      i += 1;
      continue;
    }
    if let Some(ch) = html[i..].chars().next() {
      out.push(ch);
      i += ch.len_utf8();
    } else {
      break;
    }
  }

  let decoded = out
    .replace("&nbsp;", " ")
    .replace("&amp;", "&")
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace("&quot;", "\"")
    .replace("&#39;", "'");
  decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn fnv1a_hash_hex(text: &str) -> String {
  let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
  for &b in text.as_bytes() {
    hash ^= u64::from(b);
    hash = hash.wrapping_mul(0x0100_0000_01b3);
  }
  format!("{hash:016x}")
}

pub fn normalize_browser_url(raw: &str) -> Result<String, String> {
  let trimmed = raw.trim();
  if trimmed.is_empty() {
    return Err("请输入网址或搜索关键词".to_string());
  }
  let lower = trimmed.to_ascii_lowercase();
  if lower.contains("://") {
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
      return Err("出于安全考虑，仅支持打开 http 或 https 网页".to_string());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| "网址格式无效，请检查后重试".to_string())?;
    return Ok(parsed.to_string());
  }
  if lower.starts_with("file:")
    || lower.starts_with("javascript:")
    || lower.starts_with("data:")
    || lower.starts_with("vbscript:")
  {
    return Err("出于安全考虑，不支持该协议地址".to_string());
  }
  let parts_ws: Option<(&str, &str)> = trimmed.split_once(char::is_whitespace);
  if let Some((prefix, rest)) = parts_ws {
    let q = rest.trim();
    if !q.is_empty() {
      let encoded: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
      match prefix.to_ascii_lowercase().as_str() {
        "g" | "google" => return Ok(format!("https://www.google.com/search?q={encoded}")),
        "bd" | "baidu" => return Ok(format!("https://www.baidu.com/s?wd={encoded}")),
        "gh" | "github" => return Ok(format!("https://github.com/search?q={encoded}")),
        "bili" | "bz" => return Ok(format!("https://search.bilibili.com/all?keyword={encoded}")),
        "zh" | "zhihu" => return Ok(format!("https://www.zhihu.com/search?type=content&q={encoded}")),
        "yt" | "youtube" => return Ok(format!("https://www.youtube.com/results?search_query={encoded}")),
        _ => {}
      }
    }
  }
  let looks_like_host = !trimmed.contains(char::is_whitespace)
    && (trimmed.contains('.')
      || lower == "localhost"
      || lower.starts_with("localhost:")
      || lower.starts_with("127.0.0.1"));
  if looks_like_host {
    let candidate = format!("https://{trimmed}");
    if let Ok(parsed) = url::Url::parse(&candidate) {
      if parsed.host_str().is_some() {
        return Ok(parsed.to_string());
      }
    }
  }
  let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
  Ok(format!("https://www.bing.com/search?q={encoded}"))
}

#[cfg_attr(not(desktop), allow(dead_code))]
pub fn infer_direct_search_url(goal: &str) -> Option<(String, String)> {
  let (clean, _) = strip_browser_control_prefix(goal);
  let trimmed = clean.trim();
  if trimmed.is_empty() || trimmed.chars().count() > 140 {
    return None;
  }
  if [
    "当前页",
    "这个页",
    "这页",
    "右侧",
    "右边",
    "点第",
    "打开第",
    "点击",
    "滚动",
    "往下",
    "往上",
    "上一页",
    "下一页",
    "后退",
    "刷新",
    "总结",
    "翻译",
    "分析",
    "解释",
  ]
  .iter()
  .any(|kw| trimmed.contains(kw))
  {
    return None;
  }
  let lower = trimmed.to_ascii_lowercase();
  if lower.starts_with("http://") || lower.starts_with("https://") {
    if let Ok(u) = normalize_browser_url(trimmed) {
      return Some((u.clone(), format!("直达 {u}")));
    }
  }

  let enc = |s: &str| -> String {
    url::form_urlencoded::byte_serialize(s.trim().as_bytes()).collect()
  };

  let engines: &[(&[&str], &str, &str)] = &[
    (&["哔哩哔哩", "b站", "bilibili"], "https://search.bilibili.com/all?keyword=", "https://www.bilibili.com/"),
    (&["github"], "https://github.com/search?q=", "https://github.com/"),
    (&["知乎", "zhihu"], "https://www.zhihu.com/search?type=content&q=", "https://www.zhihu.com/"),
    (&["百度", "baidu"], "https://www.baidu.com/s?wd=", "https://www.baidu.com/"),
    (&["谷歌", "google"], "https://www.google.com/search?q=", "https://www.google.com/"),
    (&["youtube", "油管"], "https://www.youtube.com/results?search_query=", "https://www.youtube.com/"),
    (&["小红书"], "https://www.xiaohongshu.com/search_result?keyword=", "https://www.xiaohongshu.com/"),
    (&["必应", "bing"], "https://www.bing.com/search?q=", "https://www.bing.com/"),
    (&["微博"], "https://s.weibo.com/weibo?q=", "https://weibo.com/"),
    (&["豆瓣"], "https://www.douban.com/search?q=", "https://www.douban.com/"),
    (&["掘金"], "https://juejin.cn/search?query=", "https://juejin.cn/"),
  ];

  for &(aliases, search_prefix, home_url) in engines {
    for &alias in aliases {
      if let Some(alias_pos) = lower.find(alias) {
        let mut had_search_verb_before_alias = false;
        for sep in ["搜索一下", "搜一下", "搜一搜", "搜索", "查找", "查一下", "搜", "查"] {
          if let Some(pos) = trimmed.find(sep) {
            if alias_pos < pos {
              let after = trimmed[pos + sep.len()..]
                .trim()
                .trim_matches(|c| matches!(c, '“' | '”' | '"' | '\'' | ' '));
              if !after.is_empty() && after.to_ascii_lowercase() != alias {
                let target = format!("{search_prefix}{}", enc(after));
                return Some((target, format!("直达站内搜索：{after}")));
              }
            } else {
              had_search_verb_before_alias = true;
            }
            break;
          }
        }
        if !had_search_verb_before_alias {
          for open_kw in ["打开", "访问", "前往", "进入", "逛逛", "看下", "看一下"] {
            if trimmed.contains(open_kw) {
              return Some((home_url.to_string(), format!("直达 {alias}")));
            }
          }
        }
      }
    }
  }

  for prefix in [
    "帮我在网上搜一下",
    "帮我网上搜一下",
    "上网搜一下",
    "网上搜一下",
    "帮我搜索一下",
    "帮我搜一下",
    "帮我搜一搜",
    "帮我查一下",
    "搜索一下",
    "搜一下",
    "搜一搜",
    "查一下",
    "帮我搜",
    "搜索",
    "搜",
  ] {
    if let Some(rest) = trimmed.strip_prefix(prefix) {
      let query = rest.trim().trim_start_matches([':', '：', ' ']);
      if !query.is_empty() && query.chars().count() <= 80 {
        let target = if contains_domain_hint(&query.to_ascii_lowercase()) && !query.contains(' ') {
          normalize_browser_url(query).ok()?
        } else {
          format!("https://www.bing.com/search?q={}", enc(query))
        };
        return Some((target, format!("直达搜索：{query}")));
      }
    }
  }
  None
}

#[cfg(desktop)]
pub async fn wait_for_webview_ready(wv: &tauri::Webview, min_ms: u64, max_ms: u64) {
  let min_wait = min_ms.min(max_ms);
  if min_wait > 0 {
    tokio::time::sleep(Duration::from_millis(min_wait)).await;
  }
  let deadline = tokio::time::Instant::now() + Duration::from_millis(max_ms.saturating_sub(min_wait));
  while tokio::time::Instant::now() < deadline {
    if let Ok(val) = eval_webview_json(
      wv,
      "(() => JSON.stringify({ r: document.readyState, n: (document.body && document.body.innerText ? document.body.innerText.length : 0) }))()",
      160,
    )
    .await
    {
      let rs = val.get("r").and_then(|v| v.as_str()).unwrap_or("");
      let len = val.get("n").and_then(|v| v.as_u64()).unwrap_or(0);
      if rs == "complete" || (rs == "interactive" && len > 80) {
        return;
      }
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
  }
}

#[cfg(desktop)]
pub fn eval_webview_json(
  wv: &tauri::Webview,
  script: &str,
  timeout_ms: u64,
) -> impl std::future::Future<Output = Result<Value, String>> + Send + 'static {
  let (tx, rx) = tokio::sync::oneshot::channel::<String>();
  let tx_cell = Arc::new(StdMutex::new(Some(tx)));
  let tx_inner = Arc::clone(&tx_cell);
  let submitted = wv.eval_with_callback(script, move |raw| {
    if let Some(sender) = tx_inner.lock().unwrap_or_else(|e| e.into_inner()).take() {
      let _ = sender.send(raw);
    }
  })
  .map_err(|e| format!("与内置浏览器通信失败: {e}"));
  async move {
    submitted?;
    let raw = tokio::time::timeout(Duration::from_millis(timeout_ms), rx)
      .await
      .map_err(|_| "读取内置浏览器页面超时".to_string())?
      .map_err(|_| "读取内置浏览器页面通道中断".to_string())?;
    serde_json::from_str::<String>(&raw)
      .ok()
      .and_then(|s| serde_json::from_str::<Value>(&s).ok())
      .or_else(|| serde_json::from_str::<Value>(&raw).ok())
      .ok_or_else(|| "解析内置浏览器页面数据失败".to_string())
  }
}

#[cfg(desktop)]
const BUILTIN_BROWSER_INIT_JS: &str = r#"(() => {
  try {
    if (window !== window.top || window.__maamBbInitInstalled) return;
    window.__maamBbInitInstalled = true;

    let lastHref = String(location.href || '');
    let lastTitle = String(document.title || '');
    let navTimer = null;
    const emitNav = () => {
      navTimer = null;
      const href = String(location.href || '');
      const title = String(document.title || '');
      if (!href || href === 'about:blank') return;
      if (href === lastHref && title === lastTitle) return;
      lastHref = href;
      lastTitle = title;
      try {
        location.assign(
          'https://__maam_bb_evt.local/?kind=nav&url=' +
            encodeURIComponent(href.slice(0, 1200)) +
            '&title=' +
            encodeURIComponent(title.slice(0, 200))
        );
      } catch (_) {}
    };
    const scheduleNav = () => {
      if (navTimer !== null) clearTimeout(navTimer);
      navTimer = setTimeout(emitNav, 160);
    };
    const origPush = history.pushState;
    if (typeof origPush === 'function') {
      history.pushState = function (...args) {
        const ret = origPush.apply(this, args);
        scheduleNav();
        return ret;
      };
    }
    const origReplace = history.replaceState;
    if (typeof origReplace === 'function') {
      history.replaceState = function (...args) {
        const ret = origReplace.apply(this, args);
        scheduleNav();
        return ret;
      };
    }
    window.addEventListener('popstate', scheduleNav, true);
    window.addEventListener('hashchange', scheduleNav, true);
    const titleEl = document.querySelector('title');
    if (titleEl && typeof MutationObserver === 'function') {
      new MutationObserver(scheduleNav).observe(titleEl, {
        childList: true,
        characterData: true,
        subtree: true,
      });
    }

    let selBubble = null;
    let cachedSelText = '';
    const removeSelBubble = () => {
      if (selBubble && selBubble.parentNode) {
        try { selBubble.parentNode.removeChild(selBubble); } catch (_) {}
      }
      selBubble = null;
      cachedSelText = '';
    };
    const showSelBubble = (text, rect) => {
      removeSelBubble();
      const host = document.body || document.documentElement;
      if (!host || !rect) return;
      cachedSelText = text;
      const box = document.createElement('div');
      box.setAttribute('data-maam-bb-sel-ui', '1');
      const top = Math.max(8, Math.min(window.innerHeight - 40, rect.top - 40));
      const left = Math.max(8, Math.min(window.innerWidth - 208, rect.left + rect.width / 2 - 96));
      box.style.cssText =
        'position:fixed;z-index:2147483647;display:flex;align-items:center;gap:4px;padding:4px 7px;' +
        'border-radius:999px;background:rgba(17,24,39,0.95);color:#fff;box-shadow:0 6px 20px rgba(0,0,0,0.28);' +
        'font:600 12px/1.2 -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;' +
        `top:${Math.round(top)}px;left:${Math.round(left)}px;`;
      // Selection rects are in viewport pixels. Cancel inherited page zoom so
      // the fixed toolbar uses the same coordinates and keeps readable buttons.
      const pageZoom = parseFloat(getComputedStyle(document.documentElement).zoom) *
        (document.body ? parseFloat(getComputedStyle(document.body).zoom) : 1);
      if (pageZoom > 0 && pageZoom !== 1) box.style.zoom = String(1 / pageZoom);
      const actions = [
        ['ask', '问 AI'],
        ['translate', '翻译'],
        ['note', '存笔记'],
      ];
      for (const [act, label] of actions) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.textContent = label;
        btn.style.cssText =
          'border:none;background:transparent;color:#f9fafb;padding:4px 8px;border-radius:999px;' +
          'cursor:pointer;font:inherit;white-space:nowrap;';
        btn.addEventListener('mouseenter', () => {
          btn.style.background = 'rgba(255,255,255,0.16)';
        });
        btn.addEventListener('mouseleave', () => {
          btn.style.background = 'transparent';
        });
        btn.addEventListener('mousedown', (ev) => {
          ev.preventDefault();
          ev.stopPropagation();
        });
        btn.addEventListener('click', (ev) => {
          ev.preventDefault();
          ev.stopPropagation();
          const chosen = cachedSelText;
          removeSelBubble();
          try { window.getSelection()?.removeAllRanges(); } catch (_) {}
          if (!chosen) return;
          try {
            location.assign(
              'https://__maam_bb_evt.local/?kind=sel&act=' +
                encodeURIComponent(act) +
                '&text=' +
                encodeURIComponent(chosen.slice(0, 1500)) +
                '&url=' +
                encodeURIComponent(String(location.href || '').slice(0, 800)) +
                '&title=' +
                encodeURIComponent(String(document.title || '').slice(0, 160))
            );
          } catch (_) {}
        });
        box.appendChild(btn);
      }
      host.appendChild(box);
      selBubble = box;
    };
    let selTimer = null;
    const handleSelectionCheck = (ev) => {
      if (ev && ev.target && ev.target.closest && ev.target.closest('[data-maam-bb-sel-ui]')) return;
      if (selTimer !== null) clearTimeout(selTimer);
      selTimer = setTimeout(() => {
        selTimer = null;
        const active = document.activeElement;
        if (active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA' || active.isContentEditable)) {
          removeSelBubble();
          return;
        }
        const sel = window.getSelection ? window.getSelection() : null;
        const txt = sel ? String(sel.toString() || '').trim() : '';
        if (!sel || sel.rangeCount === 0 || txt.length < 2 || txt.length > 1500) {
          removeSelBubble();
          return;
        }
        const rect = sel.getRangeAt(0).getBoundingClientRect();
        if (!rect || (rect.width === 0 && rect.height === 0)) {
          removeSelBubble();
          return;
        }
        showSelBubble(txt, rect);
      }, 140);
    };
    document.addEventListener('mouseup', handleSelectionCheck, true);
    document.addEventListener('keyup', handleSelectionCheck, true);
    document.addEventListener('mousedown', (ev) => {
      if (ev.target && ev.target.closest && ev.target.closest('[data-maam-bb-sel-ui]')) return;
      removeSelBubble();
    }, true);
    window.addEventListener('scroll', removeSelBubble, { passive: true, capture: true });
    window.addEventListener('resize', removeSelBubble, { passive: true });
    document.addEventListener('keydown', (ev) => {
      try {
        if ((ev.metaKey || ev.ctrlKey) && !ev.shiftKey && !ev.altKey && (ev.key === '\\' || ev.code === 'Backslash')) {
          ev.preventDefault();
          ev.stopPropagation();
          location.assign('https://__maam_bb_evt.local/?kind=toggle_pane');
        }
      } catch (_) {}
    }, true);
  } catch (_) {}
})();"#;

#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
fn attach_builtin_browser_tab_sync(
  app: &AppHandle,
  app_data_dir: &Path,
  tab_id: &str,
  tab_label: &str,
  init_pos: tauri::LogicalPosition<f64>,
  init_size: tauri::LogicalSize<f64>,
  initial_url: Option<&str>,
  proxy_url: Option<&url::Url>,
  zoom_factor: f64,
) -> Result<tauri::Webview, String> {
  if let Some(existing) = app.get_webview(tab_label) {
    let _ = existing.set_zoom(zoom_factor);
    return Ok(existing);
  }
  let main_win = app
    .get_window("main")
    .ok_or_else(|| "主窗口不存在，无法打开内置浏览器".to_string())?;

  let start_url_str = match initial_url.map(str::trim).filter(|s| !s.is_empty()) {
    Some(u) if u.eq_ignore_ascii_case("about:blank") => "about:blank".to_string(),
    Some(u) => normalize_browser_url(u).unwrap_or_else(|_| DEFAULT_BUILTIN_BROWSER_URL.to_string()),
    None => DEFAULT_BUILTIN_BROWSER_URL.to_string(),
  };
  #[cfg_attr(target_os = "macos", allow(unused_variables))]
  let parsed_url: url::Url = start_url_str
    .parse()
    .map_err(|_| "内置浏览器初始地址无效".to_string())?;

  let app_nav = app.clone();
  let app_load = app.clone();
  let app_win = app.clone();
  let tab_id_nav = tab_id.to_string();
  let tab_label_nav = tab_label.to_string();
  let tab_id_load = tab_id.to_string();
  let tab_id_win = tab_id.to_string();

  #[cfg(target_os = "macos")]
  let initial_nav_url: url::Url = "about:blank"
    .parse()
    .map_err(|_| "about:blank 无效".to_string())?;
  #[cfg(not(target_os = "macos"))]
  let initial_nav_url: url::Url = parsed_url.clone();

  #[allow(unused_mut)]
  let mut builder = tauri::webview::WebviewBuilder::new(
    tab_label,
    tauri::WebviewUrl::External(initial_nav_url),
  )
  .disable_drag_drop_handler()
  .zoom_hotkeys_enabled(true)
  .focused(false)
  .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
  .initialization_script(BUILTIN_BROWSER_INIT_JS)
  .initialization_script(include_str!("builtin_browser_fit.js"))
  .on_navigation(move |url| {
    if let Some(evt) = parse_builtin_browser_evt(url) {
      match evt {
        BuiltinBrowserJsEvent::Nav { url: nav_u, title } => {
          if let Some(mgr) = app_nav.try_state::<Arc<crate::session_manager::SessionManager>>() {
            mgr.update_builtin_browser_tab_meta(&app_nav, &tab_id_nav, &tab_label_nav, &nav_u, &title);
          } else {
            let _ = app_nav.emit_to(
              "manager",
              "builtin-browser-nav",
              BuiltinBrowserNavEvent { url: nav_u, title },
            );
          }
        }
        BuiltinBrowserJsEvent::Selection {
          action,
          text,
          page_url,
          page_title,
        } => {
          let _ = app_nav.emit_to(
            "manager",
            "builtin-browser-selection",
            BuiltinBrowserSelectionEvent {
              action,
              text,
              page_url,
              page_title,
            },
          );
        }
        BuiltinBrowserJsEvent::TogglePane => {
          let _ = app_nav.emit_to("manager", "toggle-builtin-browser", ());
        }
      }
      return false;
    }
    let scheme = url.scheme().to_ascii_lowercase();
    if scheme != "http" && scheme != "https" && url.as_str() != "about:blank" {
      return false;
    }
    if crate::muse_native_bridge::is_tab_url_blocked(&tab_id_nav, url.as_str()) {
      return false;
    }
    true
  })
  .on_new_window(move |url, _features| {
    if crate::providers::is_silent_background_iframe_url(&url) {
      return tauri::webview::NewWindowResponse::Deny;
    }
    if crate::muse_native_bridge::is_tab_url_blocked(&tab_id_win, url.as_str()) {
      return tauri::webview::NewWindowResponse::Deny;
    }
    let scheme = url.scheme().to_ascii_lowercase();
    if scheme == "http" || scheme == "https" {
      let app_t = app_win.clone();
      let src_tab = tab_id_win.clone();
      let target = url.to_string();
      tauri::async_runtime::spawn(async move {
        if let Some(mgr) = app_t.try_state::<Arc<crate::session_manager::SessionManager>>() {
          let _ = mgr
            .handle_builtin_browser_popup(&app_t, &src_tab, target)
            .await;
        }
      });
    }
    tauri::webview::NewWindowResponse::Deny
  })
  .on_page_load(move |wv, payload| {
    let url_str = payload.url().to_string();
    if url_str == "about:blank" {
      return;
    }
    if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
      let app_t = app_load.clone();
      let url_c = url_str.clone();
      let tid = tab_id_load.clone();
      if let Some(mgr) = app_t.try_state::<Arc<crate::session_manager::SessionManager>>() {
        mgr.update_builtin_browser_tab_meta(&app_t, &tid, wv.label(), &url_c, "");
      }
      let wv_c = wv.clone();
      tauri::async_runtime::spawn(async move {
        let Ok(meta) = eval_webview_json(
          &wv_c,
          "(() => JSON.stringify({ title: String(document.title || ''), url: String(location.href || '') }))()",
          1200,
        )
        .await else { return };
        if meta["url"].as_str() != Some(url_c.as_str()) {
          return;
        }
        let title = meta["title"].as_str().unwrap_or_default();
        if let Some(mgr) = app_t.try_state::<Arc<crate::session_manager::SessionManager>>() {
          mgr.update_builtin_browser_tab_meta(&app_t, &tid, wv_c.label(), &url_c, title);
        } else {
          let _ = app_t.emit_to(
            "manager",
            "builtin-browser-nav",
            BuiltinBrowserNavEvent { url: url_c, title: title.to_owned() },
          );
        }
      });
    }
  });

  #[cfg(target_os = "macos")]
  {
    let _ = app_data_dir;
    builder = builder
      .data_store_identifier([
        0xa9, 0xe1, 0x70, 0x07, 0xb2, 0x4b, 0x4c, 0x11, 0x9a, 0x8e, 0x31, 0x5c, 0x67, 0x90, 0xab,
        0x01,
      ])
      .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
  }
  #[cfg(not(target_os = "macos"))]
  {
    let profile_dir = app_data_dir.join("builtin-browser-profile");
    let _ = std::fs::create_dir_all(&profile_dir);
    builder = builder.data_directory(profile_dir);
  }
  #[cfg(windows)]
  {
    builder = crate::platform::with_windows_account_proxy(
      builder,
      proxy_url,
      &app.config().identifier,
    )?;
  }
  #[cfg(not(windows))]
  let _ = proxy_url;

  #[cfg(windows)]
  let attach_pos = {
    let offscreen_x = main_win
      .inner_size()
      .ok()
      .zip(main_win.scale_factor().ok())
      .filter(|(_, s)| *s > 0.0)
      .map(|(p, s)| (p.width as f64) / s)
      .unwrap_or(1280.0)
      .max(2000.0)
      + 1000.0;
    tauri::LogicalPosition::new(offscreen_x, init_pos.y)
  };
  #[cfg(not(windows))]
  let attach_pos = init_pos;

  let wv = main_win
    .add_child(builder, attach_pos, init_size)
    .map_err(|e| {
      #[cfg(windows)]
      if crate::platform::windows_webview_options_in_use(&e) {
        return format!("挂载内置浏览器视图失败 [WEBVIEW2_OPTIONS_IN_USE]: {e}");
      }
      format!("挂载内置浏览器视图失败: {e}")
    })?;
  let _ = wv.hide();
  let _ = wv.set_zoom(zoom_factor);
  Ok(wv)
}

#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
pub async fn create_builtin_browser_tab_webview(
  app: &AppHandle,
  app_data_dir: &Path,
  tab_id: &str,
  tab_label: &str,
  init_pos: tauri::LogicalPosition<f64>,
  init_size: tauri::LogicalSize<f64>,
  initial_url: Option<&str>,
  proxy_url: Option<&url::Url>,
  zoom_factor: f64,
) -> Result<tauri::Webview, String> {
  #[cfg(windows)]
  let wv = {
    let retry_until = tokio::time::Instant::now() + Duration::from_secs(4);
    let mut attempt: u8 = 0;
    loop {
      match attach_builtin_browser_tab_sync(
        app,
        app_data_dir,
        tab_id,
        tab_label,
        init_pos,
        init_size,
        initial_url,
        proxy_url,
        zoom_factor,
      ) {
        Ok(wv) => break wv,
        Err(err) if crate::platform::windows_webview_options_in_use_msg(&err) => {
          if tokio::time::Instant::now() >= retry_until {
            return Err(err);
          }
          let ms = match attempt {
            0 => 50,
            1 => 80,
            _ => 120,
          };
          attempt = attempt.saturating_add(1);
          tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        Err(err) => return Err(err),
      }
    }
  };
  #[cfg(not(windows))]
  let wv = attach_builtin_browser_tab_sync(
    app,
    app_data_dir,
    tab_id,
    tab_label,
    init_pos,
    init_size,
    initial_url,
    proxy_url,
    zoom_factor,
  )?;

  #[cfg(target_os = "macos")]
  {
    let start_url_str = match initial_url.map(str::trim).filter(|s| !s.is_empty()) {
      Some(u) if u.eq_ignore_ascii_case("about:blank") => "about:blank".to_string(),
      Some(u) => normalize_browser_url(u).unwrap_or_else(|_| DEFAULT_BUILTIN_BROWSER_URL.to_string()),
      None => DEFAULT_BUILTIN_BROWSER_URL.to_string(),
    };
    if let Err(err) = crate::platform::configure_desktop_proxy(&wv, proxy_url.cloned()).await {
      let _ = wv.close();
      return Err(format!("内置浏览器配置代理失败，已阻止直连: {err}"));
    }
    // about:blank 也必须显式跳转一次：tauri-runtime-wry 创建视图时会跳过 about:blank，
    // 视图于是从未加载；而 wry 在首次导航提交前只把脚本排队、丢掉回调，
    // 所有 eval_with_callback 都会立刻报「通道中断」，Muse 新建的空白标签因此读不了页。
    let target_url: url::Url = match start_url_str.parse() {
      Ok(u) => u,
      Err(_) => {
        let _ = wv.close();
        return Err("内置浏览器初始地址无效".to_string());
      }
    };
    if let Err(err) = wv.navigate(target_url) {
      let _ = wv.close();
      return Err(format!("内置浏览器导航失败: {err}"));
    }
    if start_url_str == "about:blank" {
      // 空白标签几毫秒内就会提交；等它提交后再交给调用方，避免 Muse 的首次读页抢在前面。
      wait_for_first_document_commit(&wv, Duration::from_secs(2)).await;
    }
  }
  #[cfg(not(target_os = "macos"))]
  let _ = proxy_url;

  Ok(wv)
}

/// wry 在首次导航提交前会丢掉 eval 回调（立即报「通道中断」），能拿到回调结果就说明文档已提交。
/// 超时不报错：之后的读页会给出明确的失败原因。
#[cfg(target_os = "macos")]
async fn wait_for_first_document_commit(wv: &tauri::Webview, max_wait: Duration) {
  let deadline = std::time::Instant::now() + max_wait;
  loop {
    if eval_webview_json(wv, "JSON.stringify(true)", 300).await.is_ok() {
      return;
    }
    if std::time::Instant::now() >= deadline {
      return;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
  }
}

#[cfg(desktop)]
const BUILTIN_BROWSER_SNAPSHOT_JS: &str = r#"(() => {
    try {
      const vh = window.innerHeight || 760;
      const interactive = Array.from(document.querySelectorAll(
        'a[href], button, input, textarea, select, [role="button"], [role="link"], [role="tab"], [contenteditable="true"]'
      ));
      const candidates = [];
      for (let idx = 0; idx < interactive.length; idx++) {
        const el = interactive[idx];
        const rect = el.getBoundingClientRect();
        if (rect.width < 2 || rect.height < 2) continue;
        const st = getComputedStyle(el);
        if (st.display === 'none' || st.visibility === 'hidden' || Number(st.opacity) === 0) continue;
        if (rect.bottom < -120 || rect.top > vh + 560) continue;
        const tag = (el.tagName || '').toLowerCase();
        const type = (el.getAttribute('type') || '').toLowerCase();
        const isInput = tag === 'input' || tag === 'textarea' || tag === 'select' || el.isContentEditable;
        let score = isInput ? 100 : 10;
        if (el.closest && el.closest('main, article, [role="main"], #b_results .b_algo, #search .g, #content_left .result, [data-testid="results-list"], .bili-video-card, .SearchResult-Card, ytd-video-renderer, section.note-item, h1, h2, h3')) {
          score += 70;
        }
        if (rect.top >= -20 && rect.top <= vh + 20) {
          score += 30;
        }
        if (el.closest && el.closest('header, nav, footer, [role="navigation"], [role="banner"], [role="contentinfo"], [id*="cookie" i], [class*="cookie" i], [class*="consent" i]')) {
          if (!isInput) score -= 70;
        }
        if (tag === 'input' && (type === 'search' || /search|q|wd|keyword|搜索/i.test((el.name || '') + ' ' + (el.placeholder || '') + ' ' + (el.getAttribute('aria-label') || '')))) {
          score += 40;
        }
        candidates.push({ el, rect, tag, type, score, idx });
      }
      candidates.sort((a, b) => (b.score - a.score) || (a.idx - b.idx));
      const picked = candidates.slice(0, 65).sort((a, b) => a.idx - b.idx);
      const elements = [];
      let seq = 1;
      for (const item of picked) {
        const { el, rect, tag, type } = item;
        const id = 'e' + (seq++);
        el.setAttribute('data-maam-id', id);
        const role = el.getAttribute('role') || '';
        const isPassword = type === 'password';
        const text = (isPassword ? '' : el.innerText || el.value || '').replace(/\s+/g, ' ').trim().slice(0, 90);
        const placeholder = (el.getAttribute('placeholder') || '').slice(0, 60);
        const ariaLabel = (el.getAttribute('aria-label') || '').slice(0, 60);
        const href = tag === 'a' ? (el.getAttribute('href') || '').slice(0, 220) : '';
        const val = !isPassword && (tag === 'input' || tag === 'textarea' || tag === 'select')
          ? String(el.value || '').slice(0, 60)
          : '';
        const combined = `${text} ${ariaLabel} ${placeholder} ${href}`.toLowerCase();
        const isSensitive = isPassword || /(pay|checkout|delete|logout|purchase|payment|支付|付款|下单|删除|注销)/i.test(combined);
        elements.push({
          id,
          tag,
          type,
          role,
          text,
          placeholder,
          ariaLabel,
          href,
          value: val,
          isPassword,
          isSensitive,
          rect: [Math.round(rect.left), Math.round(rect.top), Math.round(rect.width), Math.round(rect.height)]
        });
      }
      const sel = String((window.getSelection && window.getSelection()) || '').slice(0, 1200);
      let searchDigest = '';
      try {
        const resultNodes = document.querySelectorAll('#b_results .b_algo, #search .g, #content_left .result, [data-testid="results-list"] > div, .bili-video-card, .SearchResult-Card, ytd-video-renderer, section.note-item');
        if (resultNodes.length > 0) {
          const items = [];
          for (const node of resultNodes) {
            if (items.length >= 10) break;
            const h = node.querySelector('h2 a, h3 a, a[data-maam-id], a[href]');
            const titleTxt = ((h && h.innerText) || '').replace(/\s+/g, ' ').trim().slice(0, 90);
            let href = (h && h.href) || (h && h.getAttribute('href')) || '';
            if (href && /^https?:\/\/www\.bing\.com\/ck\//i.test(href)) {
              const cite = node.querySelector('cite');
              const citeTxt = ((cite && cite.innerText) || '').replace(/\s+/g, '').replace(/›/g, '/').trim();
              if (/^https?:\/\//i.test(citeTxt)) href = citeTxt;
              else if (/^[a-z0-9.-]+\.[a-z]{2,}/i.test(citeTxt)) href = 'https://' + citeTxt;
            }
            const eid = (h && h.getAttribute && h.getAttribute('data-maam-id')) || '';
            const snipEl = node.querySelector('.b_caption p, .b_lineclamp2, .b_lineclamp3, .b_lineclamp4, .VwiC3b, .c-abstract, p');
            const snip = ((snipEl && snipEl.innerText) || node.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 180);
            if (titleTxt) {
              const eidTag = eid ? `{${eid}} ` : '';
              items.push(`[${items.length + 1}] ${eidTag}${titleTxt}${snip ? ' — ' + snip : ''}${href && /^https?:/i.test(href) ? ' (' + href.slice(0, 200) + ')' : ''}`);
            }
          }
          if (items.length > 0) searchDigest = '【搜索结果摘要】\n' + items.join('\n') + '\n\n';
        }
      } catch (_) {}
      let headingsDigest = '';
      try {
        const heads = [];
        for (const hEl of document.querySelectorAll('h1, h2, h3')) {
          if (heads.length >= 10) break;
          if (hEl.closest && hEl.closest('header, nav, footer, [aria-hidden="true"]')) continue;
          const r = hEl.getBoundingClientRect();
          if (r.height < 6) continue;
          const ht = (hEl.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 80);
          if (ht && !heads.includes(ht)) heads.push(ht);
        }
        if (heads.length > 1) headingsDigest = '【页面标题大纲】\n' + heads.map((h) => '- ' + h).join('\n') + '\n\n';
      } catch (_) {}
      let cleanBody = '';
      try {
        const mainEl = document.querySelector('main, article, [role="main"]');
        const srcRoot = (mainEl && mainEl.innerText && mainEl.innerText.trim().length > 120) ? mainEl : document.body;
        if (srcRoot) {
          const clone = srcRoot.cloneNode(true);
          clone.querySelectorAll('script, style, noscript, svg, nav, footer, aside, [aria-hidden="true"], [role="navigation"], [role="banner"], [role="contentinfo"]').forEach((n) => n.remove());
          cleanBody = (clone.innerText || clone.textContent || '').replace(/\n{3,}/g, '\n\n').trim();
        }
      } catch (_) {
        const mainEl = document.querySelector('main, article, [role="main"]');
        cleanBody = ((mainEl && mainEl.innerText && mainEl.innerText.trim().length > 120 ? mainEl.innerText : (document.body && document.body.innerText)) || '').replace(/\n{3,}/g, '\n\n').trim();
      }
      const bodyText = (searchDigest + headingsDigest + cleanBody).slice(0, 5600);
      let enrichedText = bodyText;
      if (enrichedText.trim().length < 260) {
        try {
          const extras = [];
          const seenEx = new Set();
          for (const el of document.querySelectorAll('[aria-label], img[alt], figure figcaption, [role="article"], article, section')) {
            if (extras.length >= 20) break;
            if (el.closest && el.closest('header, nav, footer, [aria-hidden="true"]')) continue;
            const t = (el.getAttribute('aria-label') || el.getAttribute('alt') || el.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 120);
            if (t.length >= 4 && !seenEx.has(t) && !enrichedText.includes(t)) {
              seenEx.add(t);
              extras.push(t);
            }
          }
          if (extras.length > 0) {
            enrichedText = (enrichedText + (enrichedText ? '\n\n' : '') + '【图文/卡片补充】\n' + extras.join(' · ')).slice(0, 5600);
          }
        } catch (_) {}
      }
      return JSON.stringify({
        url: String(location.href || ''),
        title: String(document.title || ''),
        selection: sel,
        text: enrichedText,
        scrollY: Math.round(window.scrollY || 0),
        scrollHeight: Math.round((document.documentElement && document.documentElement.scrollHeight) || 0),
        viewportHeight: vh,
        elements
      });
    } catch (_) {
      return JSON.stringify(null);
    }
  })()"#;

#[allow(dead_code)]
pub fn validate_screenshot_payload(b64: &str, mime: &str) -> Option<(String, String)> {
  let clean = b64.trim();
  if clean.is_empty() || clean.len() > MAX_SCREENSHOT_BASE64_LEN {
    return None;
  }
  let norm_mime = mime.trim().to_ascii_lowercase();
  if norm_mime != "image/jpeg" && norm_mime != "image/png" {
    return None;
  }
  Some((clean.to_string(), norm_mime))
}

#[allow(dead_code)]
pub fn build_cdp_capture_screenshot_params(quality: u8) -> Value {
  json!({
    "format": "jpeg",
    "quality": quality.clamp(30, 95),
    "fromSurface": true
  })
}

#[allow(dead_code)]
pub fn parse_cdp_screenshot_response(raw_json: &str) -> Option<(String, String)> {
  let parsed: Value = serde_json::from_str(raw_json).ok()?;
  let data = parsed.get("data").and_then(Value::as_str)?;
  validate_screenshot_payload(data, "image/jpeg")
}

#[allow(dead_code)]
pub fn build_cdp_mouse_event(
  event_type: &str,
  x: f64,
  y: f64,
  button: &str,
  click_count: i32,
  delta_x: Option<f64>,
  delta_y: Option<f64>,
) -> Value {
  let cx = if x.is_finite() { x.clamp(0.0, 16384.0) } else { 0.0 };
  let cy = if y.is_finite() { y.clamp(0.0, 16384.0) } else { 0.0 };
  let mut payload = json!({
    "type": event_type,
    "x": cx,
    "y": cy,
    "button": button,
    "clickCount": click_count.max(0)
  });
  if let Some(dx) = delta_x.filter(|v| v.is_finite()) {
    payload["deltaX"] = json!(dx.clamp(-10000.0, 10000.0));
  }
  if let Some(dy) = delta_y.filter(|v| v.is_finite()) {
    payload["deltaY"] = json!(dy.clamp(-10000.0, 10000.0));
  }
  payload
}

#[allow(dead_code)]
pub fn build_cdp_insert_text(text: &str) -> Value {
  json!({ "text": text })
}

#[allow(dead_code)]
pub fn build_cdp_key_event(event_type: &str, raw_key: &str) -> Option<Value> {
  let trimmed = raw_key.trim();
  if trimmed.is_empty() {
    return None;
  }
  let (key, code, vk, text): (&str, &str, i32, Option<&str>) = match trimmed.to_ascii_lowercase().as_str() {
    "enter" | "return" => ("Enter", "Enter", 13, Some("\r")),
    "tab" => ("Tab", "Tab", 9, Some("\t")),
    "escape" | "esc" => ("Escape", "Escape", 27, None),
    "backspace" => ("Backspace", "Backspace", 8, None),
    "delete" => ("Delete", "Delete", 46, None),
    "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38, None),
    "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40, None),
    "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37, None),
    "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39, None),
    "home" => ("Home", "Home", 36, None),
    "end" => ("End", "End", 35, None),
    "pageup" => ("PageUp", "PageUp", 33, None),
    "pagedown" => ("PageDown", "PageDown", 34, None),
    "space" | " " => (" ", "Space", 32, Some(" ")),
    _ => {
      let mut chars = trimmed.chars();
      let ch = chars.next()?;
      if chars.next().is_some() {
        return None;
      }
      let vk = if ch.is_ascii() {
        ch.to_ascii_uppercase() as i32
      } else {
        0
      };
      let mut payload = json!({
        "type": event_type,
        "key": trimmed,
        "windowsVirtualKeyCode": vk,
        "nativeVirtualKeyCode": vk
      });
      if event_type == "keyDown" {
        payload["text"] = json!(trimmed);
        payload["unmodifiedText"] = json!(trimmed);
      }
      return Some(payload);
    }
  };
  let mut payload = json!({
    "type": event_type,
    "key": key,
    "code": code,
    "windowsVirtualKeyCode": vk,
    "nativeVirtualKeyCode": vk
  });
  if event_type == "keyDown" {
    if let Some(t) = text {
      payload["text"] = json!(t);
      payload["unmodifiedText"] = json!(t);
    }
  }
  Some(payload)
}

#[cfg(windows)]
pub async fn call_webview2_cdp(
  wv: &tauri::Webview,
  method: &str,
  params_json: &str,
) -> Result<String, String> {
  let method_owned = method.to_string();
  let params_owned = params_json.to_string();
  let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
  let tx_slot = Arc::new(StdMutex::new(Some(tx)));

  wv.with_webview(move |platform_wv| unsafe {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows::core::{HSTRING, PCWSTR};

    let send_outcome =
      |slot: &Arc<StdMutex<Option<tokio::sync::oneshot::Sender<Result<String, String>>>>>,
       outcome: Result<String, String>| {
        if let Some(sender) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
          let _ = sender.send(outcome);
        }
      };

    let core = match platform_wv.controller().CoreWebView2() {
      Ok(c) => c,
      Err(e) => {
        send_outcome(&tx_slot, Err(format!("获取 CoreWebView2 失败: {e}")));
        return;
      }
    };

    let method_w = HSTRING::from(method_owned);
    let params_w = HSTRING::from(params_owned);
    let tx_cb = Arc::clone(&tx_slot);
    let handler =
      CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |err_code, res_json| {
        let outcome = if err_code.is_ok() {
          Ok(res_json)
        } else {
          Err(format!("WebView2 CDP 调用失败: {err_code:?}"))
        };
        if let Some(sender) = tx_cb.lock().unwrap_or_else(|e| e.into_inner()).take() {
          let _ = sender.send(outcome);
        }
        Ok(())
      }));

    let method_ptr = PCWSTR(method_w.as_ptr());
    let params_ptr = PCWSTR(params_w.as_ptr());
    if let Err(e) = core.CallDevToolsProtocolMethod(method_ptr, params_ptr, &handler) {
      send_outcome(&tx_slot, Err(format!("发起 WebView2 CDP 调用失败: {e}")));
    }
  })
  .map_err(|e| format!("访问 Windows WebView2 失败: {e}"))?;

  match tokio::time::timeout(Duration::from_secs(3), rx).await {
    Ok(Ok(res)) => res,
    Ok(Err(_)) => Err("Windows WebView2 CDP 回调中断".to_string()),
    Err(_) => Err("Windows WebView2 CDP 调用超时".to_string()),
  }
}

#[cfg(windows)]
pub async fn cdp_click_at(wv: &tauri::Webview, x: f64, y: f64) -> Result<(), String> {
  let mv = build_cdp_mouse_event("mouseMoved", x, y, "none", 0, None, None).to_string();
  let down = build_cdp_mouse_event("mousePressed", x, y, "left", 1, None, None).to_string();
  let up = build_cdp_mouse_event("mouseReleased", x, y, "left", 1, None, None).to_string();
  call_webview2_cdp(wv, "Input.dispatchMouseEvent", &mv).await?;
  call_webview2_cdp(wv, "Input.dispatchMouseEvent", &down).await?;
  call_webview2_cdp(wv, "Input.dispatchMouseEvent", &up).await?;
  Ok(())
}

#[cfg(windows)]
pub async fn cdp_hover_at(wv: &tauri::Webview, x: f64, y: f64) -> Result<(), String> {
  let mv = build_cdp_mouse_event("mouseMoved", x, y, "none", 0, None, None).to_string();
  call_webview2_cdp(wv, "Input.dispatchMouseEvent", &mv).await?;
  Ok(())
}

#[cfg(windows)]
pub async fn cdp_scroll_at(
  wv: &tauri::Webview,
  x: f64,
  y: f64,
  delta_x: f64,
  delta_y: f64,
) -> Result<(), String> {
  let wheel =
    build_cdp_mouse_event("mouseWheel", x, y, "none", 0, Some(delta_x), Some(delta_y)).to_string();
  call_webview2_cdp(wv, "Input.dispatchMouseEvent", &wheel).await?;
  Ok(())
}

#[cfg(windows)]
pub async fn cdp_insert_text(wv: &tauri::Webview, text: &str) -> Result<(), String> {
  let payload = build_cdp_insert_text(text).to_string();
  call_webview2_cdp(wv, "Input.insertText", &payload).await?;
  Ok(())
}

#[cfg(windows)]
pub async fn cdp_press_key(wv: &tauri::Webview, key: &str) -> Result<(), String> {
  let down = build_cdp_key_event("keyDown", key)
    .ok_or_else(|| format!("不支持的 CDP 按键: {key}"))?
    .to_string();
  let up = build_cdp_key_event("keyUp", key)
    .ok_or_else(|| format!("不支持的 CDP 按键: {key}"))?
    .to_string();
  call_webview2_cdp(wv, "Input.dispatchKeyEvent", &down).await?;
  call_webview2_cdp(wv, "Input.dispatchKeyEvent", &up).await?;
  Ok(())
}

#[cfg(desktop)]
pub async fn capture_webview_screenshot_base64(wv: &tauri::Webview) -> Option<(String, String)> {
  #[cfg(target_os = "macos")]
  {
    use base64::Engine as _;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{msg_send, sel};

    let (tx, rx) = tokio::sync::oneshot::channel::<Option<(String, String)>>();
    let tx_slot = Arc::new(StdMutex::new(Some(tx)));
    let tx_submit = Arc::clone(&tx_slot);

    let dispatched = wv.with_webview(move |platform_wv| unsafe {
      let send =
        |slot: &Arc<StdMutex<Option<tokio::sync::oneshot::Sender<Option<(String, String)>>>>>,
         val: Option<(String, String)>| {
          if let Some(sender) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = sender.send(val);
          }
        };

      let wk: *mut AnyObject = platform_wv.inner().cast();
      if wk.is_null() {
        send(&tx_submit, None);
        return;
      }
      let snap_sel = sel!(takeSnapshotWithConfiguration:completionHandler:);
      let responds: Bool = msg_send![wk, respondsToSelector: snap_sel];
      if !responds.as_bool() {
        send(&tx_submit, None);
        return;
      }

      let tx_cb = Arc::clone(&tx_submit);
      let block = block2::RcBlock::new(move |image: *mut AnyObject, err: *mut AnyObject| {
        let captured = autoreleasepool(|_| -> Option<(String, String)> {
          if !err.is_null() || image.is_null() {
            return None;
          }
          let tiff: *mut AnyObject = msg_send![image, TIFFRepresentation];
          if tiff.is_null() {
            return None;
          }
          let rep_cls = AnyClass::get(c"NSBitmapImageRep")?;
          let rep: *mut AnyObject = msg_send![rep_cls, imageRepWithData: tiff];
          if rep.is_null() {
            return None;
          }
          // Prefer compact JPEG (NSBitmapImageFileTypeJPEG = 3, quality 0.72), fallback to PNG (4).
          let (data, mime) = {
            let mut jpeg_data: *mut AnyObject = std::ptr::null_mut();
            if let (Some(num_cls), Some(dict_cls)) =
              (AnyClass::get(c"NSNumber"), AnyClass::get(c"NSDictionary"))
            {
              let factor: *mut AnyObject = msg_send![num_cls, numberWithDouble: 0.72f64];
              let key = objc2_foundation::NSString::from_str("NSImageCompressionFactor");
              let props: *mut AnyObject = msg_send![
                dict_cls,
                dictionaryWithObject: factor,
                forKey: (&*key as *const objc2_foundation::NSString).cast::<AnyObject>()
              ];
              jpeg_data = msg_send![rep, representationUsingType: 3usize, properties: props];
            }
            if !jpeg_data.is_null() {
              (jpeg_data, "image/jpeg")
            } else {
              let png_data: *mut AnyObject = msg_send![
                rep,
                representationUsingType: 4usize,
                properties: std::ptr::null::<AnyObject>()
              ];
              (png_data, "image/png")
            }
          };
          if data.is_null() {
            return None;
          }
          let len: usize = msg_send![data, length];
          let ptr: *const u8 = msg_send![data, bytes];
          if ptr.is_null() || len == 0 || len > MAX_SCREENSHOT_BYTES {
            return None;
          }
          let slice = std::slice::from_raw_parts(ptr, len);
          let encoded = base64::engine::general_purpose::STANDARD.encode(slice);
          validate_screenshot_payload(&encoded, mime)
        });
        if let Some(sender) = tx_cb.lock().unwrap_or_else(|e| e.into_inner()).take() {
          let _ = sender.send(captured);
        }
      });

      let _: () = msg_send![
        wk,
        takeSnapshotWithConfiguration: std::ptr::null::<AnyObject>(),
        completionHandler: &*block
      ];
    });

    if dispatched.is_err() {
      return None;
    }
    tokio::time::timeout(Duration::from_millis(2500), rx)
      .await
      .ok()
      .and_then(|r| r.ok())
      .flatten()
  }

  #[cfg(windows)]
  {
    let params = build_cdp_capture_screenshot_params(72).to_string();
    let raw = call_webview2_cdp(wv, "Page.captureScreenshot", &params)
      .await
      .ok()?;
    parse_cdp_screenshot_response(&raw)
  }

  #[cfg(all(not(target_os = "macos"), not(windows)))]
  {
    let _ = wv;
    None
  }
}

#[cfg(desktop)]
pub async fn capture_builtin_browser_snapshot(wv: &tauri::Webview) -> Result<PageSnapshot, String> {
  let (dom_res, shot_opt) = tokio::join!(
    eval_webview_json(wv, BUILTIN_BROWSER_SNAPSHOT_JS, 2500),
    capture_webview_screenshot_base64(wv)
  );
  let dom_val = dom_res?;
  let elements: Vec<PageElementInfo> = dom_val
    .get("elements")
    .and_then(|v| serde_json::from_value(v.clone()).ok())
    .ok_or_else(|| "读取内置浏览器页面失败，请刷新页面后重试".to_string())?;
  let url = dom_val
    .get("url")
    .and_then(|v| v.as_str())
    .map(ToString::to_string)
    .or_else(|| wv.url().ok().map(|u| u.to_string()))
    .unwrap_or_default();
  let title = dom_val
    .get("title")
    .and_then(|v| v.as_str())
    .unwrap_or("")
    .to_string();
  let (screenshot_base64, screenshot_mime) = match shot_opt {
    Some((b64, mime)) => (Some(b64), Some(mime)),
    None => (None, None),
  };

  Ok(PageSnapshot {
    tab_id: None,
    engine: "builtin-webview".to_string(),
    url,
    title,
    selection: dom_val
      .get("selection")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .to_string(),
    text: dom_val
      .get("text")
      .and_then(|v| v.as_str())
      .unwrap_or("")
      .to_string(),
    scroll_y: dom_val.get("scrollY").and_then(|v| v.as_i64()).unwrap_or(0),
    scroll_height: dom_val.get("scrollHeight").and_then(|v| v.as_i64()).unwrap_or(0),
    viewport_height: dom_val.get("viewportHeight").and_then(|v| v.as_i64()).unwrap_or(760),
    elements,
    tabs: Vec::new(),
    screenshot_base64,
    screenshot_mime,
  })
}

#[cfg(desktop)]
pub async fn execute_builtin_browser_action(
  wv: &tauri::Webview,
  action: &BrowserAction,
) -> Result<String, String> {
  match action {
    BrowserAction::Observe => Ok("已刷新读取当前页面".to_string()),
    BrowserAction::Navigate { url } | BrowserAction::OpenTab { url } => {
      let normalized = normalize_browser_url(url)?;
      let parsed: url::Url = normalized.parse().map_err(|_| "目标网址格式无效".to_string())?;
      wv.navigate(parsed).map_err(|e| format!("跳转失败: {e}"))?;
      wait_for_webview_ready(wv, 120, 900).await;
      Ok(format!("已打开 {normalized}"))
    }
    BrowserAction::SwitchTab { .. } => Ok("内置浏览器使用单页视图，无需切换标签".to_string()),
    BrowserAction::Click { element_id } => {
      let id_lit = serde_json::to_string(element_id).unwrap_or_else(|_| "\"\"".to_string());
      #[cfg(windows)]
      {
        let locate_js = format!(
          r#"(() => {{
            const el = document.querySelector('[data-maam-id=' + {id_lit} + ']');
            if (!el) return JSON.stringify({{ ok: false, err: '未找到目标元素' }});
            el.scrollIntoView({{ block: 'center', inline: 'center' }});
            const anchor = el.closest ? el.closest('a[target]') : null;
            if (anchor) anchor.removeAttribute('target');
            const r = el.getBoundingClientRect();
            return JSON.stringify({{ ok: true, x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height }});
          }})()"#
        );
        if let Ok(loc) = eval_webview_json(wv, &locate_js, 1800).await {
          if loc.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            let x = loc.get("x").and_then(|v| v.as_f64()).unwrap_or(-1.0);
            let y = loc.get("y").and_then(|v| v.as_f64()).unwrap_or(-1.0);
            let w = loc.get("w").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let h = loc.get("h").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if w > 0.5 && h > 0.5 && x >= 0.0 && y >= 0.0 && cdp_click_at(wv, x, y).await.is_ok() {
              wait_for_webview_ready(wv, 110, 560).await;
              return Ok(format!("已点击 [{element_id}]"));
            }
          }
        }
      }
      let js = format!(
        r#"(() => {{
          const el = document.querySelector('[data-maam-id=' + {id_lit} + ']');
          if (!el) return JSON.stringify({{ ok: false, err: '未找到目标元素' }});
          el.scrollIntoView({{ block: 'center', inline: 'center' }});
          const anchor = el.closest ? el.closest('a[target]') : null;
          if (anchor) anchor.removeAttribute('target');
          if (typeof el.focus === 'function') el.focus();
          el.click();
          return JSON.stringify({{ ok: true }});
        }})()"#
      );
      let res = eval_webview_json(wv, &js, 2200).await?;
      if res.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(
          res
            .get("err")
            .and_then(|v| v.as_str())
            .unwrap_or("点击元素失败")
            .to_string(),
        );
      }
      wait_for_webview_ready(wv, 110, 560).await;
      Ok(format!("已点击 [{element_id}]"))
    }
    BrowserAction::Type {
      element_id,
      text,
      clear,
      press_enter,
    } => {
      let id_lit = serde_json::to_string(element_id).unwrap_or_else(|_| "\"\"".to_string());
      let txt_lit = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string());
      let clear_lit = if *clear { "true" } else { "false" };
      let enter_lit = if *press_enter { "true" } else { "false" };
      #[cfg(windows)]
      {
        let focus_js = format!(
          r#"(() => {{
            const el = document.querySelector('[data-maam-id=' + {id_lit} + ']');
            if (!el) return JSON.stringify({{ ok: false }});
            el.scrollIntoView({{ block: 'center', inline: 'center' }});
            el.focus();
            if ({clear_lit}) {{
              if (el.isContentEditable) {{
                el.textContent = '';
              }} else if (typeof el.select === 'function') {{
                el.select();
              }} else {{
                el.value = '';
              }}
            }}
            return JSON.stringify({{ ok: true }});
          }})()"#
        );
        if eval_webview_json(wv, &focus_js, 1800)
          .await
          .ok()
          .and_then(|v| v.get("ok").and_then(|b| b.as_bool()))
          == Some(true)
          && cdp_insert_text(wv, text).await.is_ok()
        {
          if *press_enter {
            let _ = cdp_press_key(wv, "Enter").await;
            wait_for_webview_ready(wv, 130, 760).await;
          } else {
            tokio::time::sleep(Duration::from_millis(90)).await;
          }
          return Ok(format!("已在 [{element_id}] 输入内容"));
        }
      }
      let js = format!(
        r#"(() => {{
          const el = document.querySelector('[data-maam-id=' + {id_lit} + ']');
          if (!el) return JSON.stringify({{ ok: false, err: '未找到输入框元素' }});
          el.scrollIntoView({{ block: 'center', inline: 'center' }});
          el.focus();
          const valStr = {txt_lit};
          if (el.isContentEditable) {{
            if ({clear_lit}) el.textContent = '';
            el.textContent = (el.textContent || '') + valStr;
            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
          }} else {{
            const nextVal = {clear_lit} ? valStr : (String(el.value || '') + valStr);
            const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
            const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
            if (setter) setter.call(el, nextVal);
            else el.value = nextVal;
            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
            el.dispatchEvent(new Event('change', {{ bubbles: true }}));
          }}
          if ({enter_lit}) {{
            el.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
            el.dispatchEvent(new KeyboardEvent('keypress', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
            el.dispatchEvent(new KeyboardEvent('keyup', {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }}));
            if (el.form && typeof el.form.requestSubmit === 'function') {{
              try {{ el.form.requestSubmit(); }} catch (_) {{}}
            }}
          }}
          return JSON.stringify({{ ok: true }});
        }})()"#
      );
      let res = eval_webview_json(wv, &js, 2200).await?;
      if res.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(
          res
            .get("err")
            .and_then(|v| v.as_str())
            .unwrap_or("输入内容失败")
            .to_string(),
        );
      }
      if *press_enter {
        wait_for_webview_ready(wv, 130, 760).await;
      } else {
        tokio::time::sleep(Duration::from_millis(90)).await;
      }
      Ok(format!("已在 [{element_id}] 输入内容"))
    }
    BrowserAction::Select { element_id, value } => {
      let id_lit = serde_json::to_string(element_id).unwrap_or_else(|_| "\"\"".to_string());
      let val_lit = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string());
      let js = format!(
        r#"(() => {{
          const el = document.querySelector('[data-maam-id=' + {id_lit} + ']');
          if (!el || el.tagName !== 'SELECT') return JSON.stringify({{ ok: false, err: '未找到下拉框元素' }});
          const target = {val_lit};
          for (const opt of Array.from(el.options || [])) {{
            if (opt.value === target || opt.text.trim() === target) {{
              el.value = opt.value;
              el.dispatchEvent(new Event('change', {{ bubbles: true }}));
              return JSON.stringify({{ ok: true }});
            }}
          }}
          return JSON.stringify({{ ok: false, err: '未匹配到指定选项' }});
        }})()"#
      );
      let res = eval_webview_json(wv, &js, 2000).await?;
      if res.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(
          res
            .get("err")
            .and_then(|v| v.as_str())
            .unwrap_or("选择选项失败")
            .to_string(),
        );
      }
      tokio::time::sleep(Duration::from_millis(120)).await;
      Ok(format!("已选择 {value}"))
    }
    BrowserAction::Scroll { direction, amount } => {
      let px = amount.unwrap_or(560).clamp(100, 3000);
      let dir = direction.trim().to_ascii_lowercase();
      #[cfg(windows)]
      if matches!(dir.as_str(), "up" | "down") {
        let dy = if dir == "up" { -(px as f64) } else { px as f64 };
        let vp = eval_webview_json(
          wv,
          "JSON.stringify({w: window.innerWidth || 800, h: window.innerHeight || 600})",
          600,
        )
        .await
        .ok();
        let cx = vp
          .as_ref()
          .and_then(|v| v.get("w").and_then(|n| n.as_f64()))
          .unwrap_or(800.0)
          / 2.0;
        let cy = vp
          .as_ref()
          .and_then(|v| v.get("h").and_then(|n| n.as_f64()))
          .unwrap_or(600.0)
          / 2.0;
        if cdp_scroll_at(wv, cx, cy, 0.0, dy).await.is_ok() {
          tokio::time::sleep(Duration::from_millis(80)).await;
          return Ok(format!("已滚动页面（{direction}）"));
        }
      }
      let js = match dir.as_str() {
        "up" => format!(
          r#"(() => {{
            const before = window.scrollY || document.documentElement.scrollTop || 0;
            window.scrollBy({{ top: -{px}, behavior: 'instant' }});
            const after = window.scrollY || document.documentElement.scrollTop || 0;
            if (Math.abs(after - before) >= 4) return;
            let best = null, bestArea = 0;
            for (const el of document.querySelectorAll('div, main, section, article')) {{
              const st = getComputedStyle(el);
              if (!/(auto|scroll|overlay)/.test(st.overflowY)) continue;
              if (el.scrollHeight <= el.clientHeight + 20 || el.scrollTop <= 0) continue;
              const r = el.getBoundingClientRect();
              const area = r.width * r.height;
              if (area > bestArea) {{ bestArea = area; best = el; }}
            }}
            if (best) best.scrollBy({{ top: -{px}, behavior: 'instant' }});
          }})()"#
        ),
        "top" => r#"(() => {
            window.scrollTo({ top: 0, behavior: 'instant' });
            let best = null, bestArea = 0;
            for (const el of document.querySelectorAll('div, main, section, article')) {
              const st = getComputedStyle(el);
              if (!/(auto|scroll|overlay)/.test(st.overflowY)) continue;
              if (el.scrollHeight <= el.clientHeight + 20) continue;
              const r = el.getBoundingClientRect();
              const area = r.width * r.height;
              if (area > bestArea) { bestArea = area; best = el; }
            }
            if (best) best.scrollTo({ top: 0, behavior: 'instant' });
          })()"#.to_string(),
        "bottom" => r#"(() => {
            window.scrollTo({ top: document.body.scrollHeight, behavior: 'instant' });
            let best = null, bestArea = 0;
            for (const el of document.querySelectorAll('div, main, section, article')) {
              const st = getComputedStyle(el);
              if (!/(auto|scroll|overlay)/.test(st.overflowY)) continue;
              if (el.scrollHeight <= el.clientHeight + 20) continue;
              const r = el.getBoundingClientRect();
              const area = r.width * r.height;
              if (area > bestArea) { bestArea = area; best = el; }
            }
            if (best) best.scrollTo({ top: best.scrollHeight, behavior: 'instant' });
          })()"#.to_string(),
        _ => format!(
          r#"(() => {{
            const before = window.scrollY || document.documentElement.scrollTop || 0;
            window.scrollBy({{ top: {px}, behavior: 'instant' }});
            const after = window.scrollY || document.documentElement.scrollTop || 0;
            if (Math.abs(after - before) >= 4) return;
            let best = null, bestArea = 0;
            for (const el of document.querySelectorAll('div, main, section, article')) {{
              const st = getComputedStyle(el);
              if (!/(auto|scroll|overlay)/.test(st.overflowY)) continue;
              if (el.scrollHeight <= el.clientHeight + 20) continue;
              const r = el.getBoundingClientRect();
              const area = r.width * r.height;
              if (area > bestArea) {{ bestArea = area; best = el; }}
            }}
            if (best) best.scrollBy({{ top: {px}, behavior: 'instant' }});
          }})()"#
        ),
      };
      let _ = wv.eval(&js);
      tokio::time::sleep(Duration::from_millis(80)).await;
      Ok(format!("已滚动页面（{direction}）"))
    }
    BrowserAction::GoBack => {
      let _ = wv.eval("history.back();");
      wait_for_webview_ready(wv, 120, 560).await;
      Ok("已返回上一页".to_string())
    }
    BrowserAction::Wait { ms } => {
      let clamped = (*ms).clamp(200, 5000);
      tokio::time::sleep(Duration::from_millis(clamped)).await;
      Ok(format!("已等待 {clamped} ms"))
    }
    BrowserAction::PressKey { key, .. } => {
      #[cfg(windows)]
      if cdp_press_key(wv, key).await.is_ok() {
        tokio::time::sleep(Duration::from_millis(100)).await;
        return Ok(format!("已按下按键 {key}"));
      }
      let key_lit = serde_json::to_string(key).unwrap_or_else(|_| "\"Enter\"".to_string());
      let js = format!(
        r#"(() => {{
          const t = document.activeElement || document.body;
          if (!t) return;
          const k = {key_lit};
          t.dispatchEvent(new KeyboardEvent('keydown', {{ key: k, bubbles: true }}));
          t.dispatchEvent(new KeyboardEvent('keyup', {{ key: k, bubbles: true }}));
          if (k === 'Enter' && t.form && typeof t.form.requestSubmit === 'function') {{
            try {{ t.form.requestSubmit(); }} catch (_) {{}}
          }}
        }})()"#
      );
      let _ = wv.eval(&js);
      tokio::time::sleep(Duration::from_millis(100)).await;
      Ok(format!("已按下按键 {key}"))
    }
    BrowserAction::ReadUrl { .. }
    | BrowserAction::Batch { .. }
    | BrowserAction::SaveNote { .. }
    | BrowserAction::AskUser { .. }
    | BrowserAction::Done { .. } => Ok("状态/批量动作已处理".to_string()),
  }
}

#[cfg(desktop)]
pub fn is_deep_research_goal(goal: &str) -> bool {
  let trimmed = goal.trim();
  if trimmed.chars().count() < 4 {
    return false;
  }
  let lower = trimmed.to_ascii_lowercase();
  if [
    "点击第",
    "点第",
    "往下滑",
    "往上滑",
    "滚动",
    "刷新",
    "后退",
    "返回",
  ]
  .iter()
  .any(|k| trimmed.starts_with(k))
  {
    return false;
  }
  [
    "搜索",
    "搜一下",
    "搜一搜",
    "查一下",
    "查询",
    "调研",
    "研究",
    "对比",
    "比较",
    "评测",
    "新闻",
    "最新",
    "今日",
    "今天",
    "趋势",
    "总结",
    "分析",
    "为什么",
    "怎么",
    "如何",
    "有哪些",
    "推荐",
    "介绍",
    "价格",
    "资料",
    "research",
    "compare",
    "news",
    "latest",
    "why",
    "how",
    "what",
    "which",
    "review",
  ]
  .iter()
  .any(|kw| trimmed.contains(kw) || lower.contains(kw))
}

#[cfg(desktop)]
pub fn extract_search_result_urls(snapshot: &PageSnapshot, max_urls: usize) -> Vec<(String, String)> {
  let mut results: Vec<(String, String)> = Vec::new();
  let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
  let is_candidate_url = |u: &str| -> bool {
    let low = u.trim().to_ascii_lowercase();
    if !(low.starts_with("http://") || low.starts_with("https://")) {
      return false;
    }
    let skip_hosts = [
      "bing.com/search",
      "bing.com/ck/",
      "bing.com/aclick",
      "google.com/search",
      "baidu.com/s?",
      "doubleclick.net",
      "googleadservices.com",
      "/aclick",
      "/pagead",
    ];
    !skip_hosts.iter().any(|bad| low.contains(bad))
  };

  for line in snapshot.text.lines() {
    if results.len() >= max_urls {
      break;
    }
    let t = line.trim();
    if !t.starts_with('[') || !t.ends_with(')') {
      continue;
    }
    if let Some(open_paren) = t.rfind(" (http") {
      let url_candidate = t[open_paren + 2..t.len() - 1].trim();
      if is_candidate_url(url_candidate) && seen.insert(url_candidate.to_string()) {
        let title_part = t[..open_paren]
          .split(" — ")
          .next()
          .unwrap_or("")
          .trim()
          .chars()
          .take(70)
          .collect::<String>();
        results.push((title_part, url_candidate.to_string()));
      }
    }
  }

  if results.len() < max_urls {
    for el in &snapshot.elements {
      if results.len() >= max_urls {
        break;
      }
      if el.tag == "a" && is_candidate_url(&el.href) && seen.insert(el.href.clone()) {
        let label: String = el.text.trim().chars().take(70).collect();
        if !label.is_empty() && !is_noise_element_label(&label) {
          results.push((label, el.href.clone()));
        }
      }
    }
  }
  results
}

#[cfg(desktop)]
pub fn extract_html_title_and_excerpt(html: &str, max_chars: usize) -> (String, String) {
  let lower = html.to_ascii_lowercase();
  let title = if let (Some(start), Some(end)) = (lower.find("<title"), lower.find("</title>")) {
    let after_open = html[start..].find('>').map(|i| start + i + 1);
    match after_open {
      Some(s) if s < end && end <= html.len() => strip_html_to_text(&html[s..end]),
      _ => String::new(),
    }
  } else {
    String::new()
  };
  let text = strip_html_to_text(html);
  let excerpt: String = text.chars().take(max_chars).collect();
  (title, excerpt)
}

#[cfg(desktop)]
static BUILTIN_HTTP_CLIENTS: OnceLock<StdMutex<HashMap<String, reqwest::Client>>> = OnceLock::new();

#[cfg(desktop)]
fn get_or_build_builtin_http_client(proxy_url: Option<&url::Url>) -> Result<reqwest::Client, String> {
  let key = proxy_url.map(|u| u.as_str().to_string()).unwrap_or_default();
  let cache = BUILTIN_HTTP_CLIENTS.get_or_init(|| StdMutex::new(HashMap::new()));
  if let Ok(guard) = cache.lock() {
    if let Some(c) = guard.get(&key) {
      return Ok(c.clone());
    }
  }
  let mut builder = reqwest::Client::builder()
    .timeout(Duration::from_millis(3200))
    .connect_timeout(Duration::from_millis(1600))
    .pool_idle_timeout(Duration::from_secs(90))
    .pool_max_idle_per_host(8)
    .redirect(reqwest::redirect::Policy::limited(4))
    .user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");
  if let Some(p) = proxy_url {
    if let Ok(px) = reqwest::Proxy::all(p.as_str()) {
      builder = builder.proxy(px);
    }
  }
  let client = builder.build().map_err(|e| format!("初始化请求失败: {e}"))?;
  if let Ok(mut guard) = cache.lock() {
    if guard.len() >= 16 {
      guard.clear();
    }
    guard.insert(key, client.clone());
  }
  Ok(client)
}

#[cfg(desktop)]
pub async fn fetch_clean_webpage_excerpt(
  proxy_url: Option<&url::Url>,
  target_url: &str,
  max_chars: usize,
) -> Result<(String, String), String> {
  let parsed = url::Url::parse(target_url.trim()).map_err(|_| "链接格式无效".to_string())?;
  if !matches!(parsed.scheme(), "http" | "https") {
    return Err("仅支持读取 http/https 网页".to_string());
  }
  let client = get_or_build_builtin_http_client(proxy_url)?;
  let resp = client
    .get(parsed.clone())
    .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml,text/plain;q=0.9,*/*;q=0.8")
    .header(reqwest::header::ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8")
    .send()
    .await
    .map_err(|e| format!("访问失败: {e}"))?;
  if !resp.status().is_success() {
    return Err(format!("HTTP {}", resp.status().as_u16()));
  }
  let ctype = resp
    .headers()
    .get(reqwest::header::CONTENT_TYPE)
    .and_then(|v| v.to_str().ok())
    .unwrap_or("")
    .to_ascii_lowercase();
  if !ctype.is_empty()
    && !ctype.contains("text/")
    && !ctype.contains("html")
    && !ctype.contains("json")
    && !ctype.contains("xml")
  {
    return Err("非文本网页内容".to_string());
  }
  let bytes = resp.bytes().await.map_err(|e| format!("读取正文失败: {e}"))?;
  let capped = if bytes.len() > 512 * 1024 {
    &bytes[..512 * 1024]
  } else {
    &bytes[..]
  };
  let html = String::from_utf8_lossy(capped);
  let (title, excerpt) = extract_html_title_and_excerpt(&html, max_chars);
  if excerpt.trim().is_empty() {
    return Err("未提取到有效正文".to_string());
  }
  Ok((title, excerpt))
}

#[cfg(desktop)]
fn is_read_or_summary_goal(goal: &str) -> bool {
  let lower = goal.to_ascii_lowercase();
  [
    "总结",
    "概括",
    "翻译",
    "提取",
    "查看",
    "分析",
    "什么",
    "介绍",
    "新闻",
    "内容",
    "摘要",
    "对比",
    "read",
    "summar",
    "explain",
    "what",
  ]
  .iter()
  .any(|kw| goal.contains(kw) || lower.contains(kw))
}

#[cfg(desktop)]
fn compact_display_url(raw: &str) -> String {
  let trimmed = raw.trim();
  if let Ok(parsed) = url::Url::parse(trimmed) {
    let base = format!(
      "{}://{}{}{}",
      parsed.scheme(),
      parsed.host_str().unwrap_or(""),
      parsed.port().map(|p| format!(":{p}")).unwrap_or_default(),
      parsed.path()
    );
    let kept: Vec<String> = parsed
      .query_pairs()
      .filter(|(k, _)| {
        matches!(
          k.to_ascii_lowercase().as_str(),
          "q" | "wd" | "word" | "keyword" | "query" | "search" | "p" | "page" | "id" | "v"
        )
      })
      .map(|(k, v)| {
        let clip: String = v.chars().take(48).collect();
        format!("{k}={clip}")
      })
      .collect();
    let full = if kept.is_empty() {
      base
    } else {
      format!("{base}?{}", kept.join("&"))
    };
    return full.chars().take(120).collect();
  }
  trimmed.chars().take(120).collect()
}

#[cfg(desktop)]
fn is_noise_element_label(raw_label: &str) -> bool {
  let lower = raw_label.trim().to_ascii_lowercase();
  [
    "跳至内容",
    "辅助功能反馈",
    "javascript:void(0)",
    "扫描二维码下载",
    "隐私与 cookie",
    "法律声明",
    "关于我们的广告",
    "microsoft rewards",
    "skip to content",
    "skip to main",
  ]
  .iter()
  .any(|noise| raw_label.contains(noise) || lower.contains(noise))
}

#[cfg(desktop)]
fn format_compact_elements(elements: &[PageElementInfo]) -> String {
  let mut parts: Vec<String> = Vec::new();
  let mut total_chars = 0usize;
  for el in elements {
    if parts.len() >= 36 {
      break;
    }
    let raw_label = if !el.text.trim().is_empty() {
      el.text.trim()
    } else if !el.placeholder.trim().is_empty() {
      el.placeholder.trim()
    } else if !el.aria_label.trim().is_empty() {
      el.aria_label.trim()
    } else if !el.href.trim().is_empty() {
      el.href.trim()
    } else {
      ""
    };
    if raw_label.is_empty() || is_noise_element_label(raw_label) {
      continue;
    }
    let kind = match el.tag.as_str() {
      "button" => "btn",
      "textarea" => "textarea",
      "select" => "select",
      "input" => "input",
      "a" => "a",
      "" => {
        if el.role.is_empty() {
          "el"
        } else {
          el.role.as_str()
        }
      }
      other => other,
    };
    let clean_label: String = raw_label
      .split_whitespace()
      .collect::<Vec<_>>()
      .join(" ")
      .replace('"', "'")
      .chars()
      .take(44)
      .collect();
    let val_hint = if !el.value.trim().is_empty() && !el.is_password {
      let clean_v: String = el.value.trim().replace('"', "'").chars().take(24).collect();
      format!("(val=\"{clean_v}\")")
    } else {
      String::new()
    };
    let url_hint = if el.tag == "a" && (el.href.starts_with("http://") || el.href.starts_with("https://")) {
      let short_u: String = compact_display_url(&el.href).chars().take(55).collect();
      format!(" -> {short_u}")
    } else {
      String::new()
    };
    let entry = format!("{}:{}\"{}\"{val_hint}{url_hint}", el.id, kind, clean_label);
    let added_len = entry.chars().count() + if parts.is_empty() { 0 } else { 3 };
    if total_chars + added_len > 1400 {
      break;
    }
    total_chars += added_len;
    parts.push(entry);
  }
  parts.join(" | ")
}

#[cfg(desktop)]
pub fn build_builtin_browser_prompt(
  goal: &str,
  history: &[BuiltinBrowserChatTurn],
  step: usize,
  max_steps: usize,
  action_logs: &[String],
  snapshot: &PageSnapshot,
  deep_context: &str,
) -> String {
  let title: String = snapshot.title.trim().chars().take(72).collect();
  let url = compact_display_url(&snapshot.url);
  let mut lines = vec![
    format!("[内置浏览器 第{step}/{max_steps}步] 目标：{}", goal.trim()),
    if title.is_empty() {
      format!("页面：{url}")
    } else {
      format!("页面：{title} ({url})")
    },
  ];

  if snapshot.scroll_height > snapshot.viewport_height && snapshot.scroll_height > 0 {
    let pct = (((snapshot.scroll_y + snapshot.viewport_height).max(0) as f64)
      / (snapshot.scroll_height as f64)
      * 100.0)
      .round()
      .clamp(0.0, 100.0) as i64;
    lines.push(format!("滚动进度：约 {pct}%（y={}/{}）", snapshot.scroll_y, snapshot.scroll_height));
  }

  if !history.is_empty() {
    let ctx = history
      .iter()
      .rev()
      .take(4)
      .rev()
      .map(|t| {
        let role = if t.role == "user" { "用户" } else { "助手" };
        let txt: String = t.content.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect();
        format!("{role}: {txt}")
      })
      .collect::<Vec<_>>()
      .join(" | ");
    if !ctx.is_empty() {
      lines.push(format!("近期对话背景：{ctx}"));
    }
  }

  if !action_logs.is_empty() {
    let prev = action_logs
      .iter()
      .rev()
      .take(4)
      .rev()
      .map(|s| s.trim().chars().take(72).collect::<String>())
      .collect::<Vec<_>>()
      .join(" ; ");
    if !prev.is_empty() {
      lines.push(format!("已做：{prev}"));
    }
  }

  let elems = format_compact_elements(&snapshot.elements);
  if !elems.is_empty() {
    lines.push(format!("可点元素：{elems}"));
  }

  let on_search_page = snapshot.url.contains("/search")
    || snapshot.url.contains("?q=")
    || snapshot.url.contains("?wd=")
    || snapshot.text.starts_with("【搜索结果摘要】");
  let excerpt_limit = if is_read_or_summary_goal(goal) {
    4600
  } else if on_search_page {
    3400
  } else {
    2400
  };
  let trimmed_text = snapshot.text.trim();
  if !trimmed_text.is_empty() {
    let excerpt: String = trimmed_text.chars().take(excerpt_limit).collect();
    lines.push(format!("正文：\n{excerpt}"));
  }

  let trimmed_deep = deep_context.trim();
  if !trimmed_deep.is_empty() {
    let clipped_deep: String = trimmed_deep.chars().take(3800).collect();
    lines.push(format!("补充深读原文：\n{clipped_deep}"));
  }

  lines.push(
    r#"你是专业网页调研与浏览助手。若当前仅有搜索列表摘要且信息不够深入，请主动用 read_url 后台深读相关链接或 click 进入详情页/scroll 翻页；只有当你已掌握充分事实或目标明确完成时，才返回 done，并在 summary 中给出条理清晰、结构完整、含关键数据/结论/来源的高质量答复！禁止调用你自带的云端浏览器/联网搜索工具，所有网页操作由我本地执行，请直接回复1个纯JSON动作（不要用多余文字干扰解析）：{"type":"read_url","url":"https://..."} | {"type":"navigate","url":"https://..."} | {"type":"click","elementId":"e1"} | {"type":"type","elementId":"e2","text":"...","pressEnter":true} | {"type":"batch","actions":[...]} | {"type":"scroll","direction":"down"} | {"type":"go_back"} | {"type":"ask_user","message":"..."} | {"type":"done","summary":"完整结构化回答"}"#
      .to_string(),
  );
  lines.join("\n")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[cfg(desktop)]
  #[test]
  fn builtin_browser_snapshot_is_valid_javascript() {
    let output = std::process::Command::new("node")
      .args(["-e", "new (require('node:vm').Script)(process.argv[1])", BUILTIN_BROWSER_SNAPSHOT_JS])
      .output()
      .expect("Node.js is required to check the WebView script");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
  }

  #[cfg(desktop)]
  #[test]
  fn builtin_browser_keeps_selection_toolbar_at_viewport_scale() {
    let test = r#"
      const assert = require('node:assert/strict');
      const vm = require('node:vm');
      for (const zoom of [1, 0.5, 0.25]) {
        const events = {};
        let toolbar;
        const root = { zoom };
        const document = {
          documentElement: root,
          body: { zoom: 1, appendChild(el) { toolbar = el; } },
          createElement: () => ({ style: {}, appendChild() {}, addEventListener() {}, setAttribute() {} }),
          querySelector: () => null, addEventListener: (name, callback) => events[name] = callback,
        };
        const rect = { left: 300, top: 200, width: 40, height: 18 };
        const window = { innerWidth: 600, innerHeight: 600, addEventListener() {},
          getSelection: () => ({ rangeCount: 1, toString: () => 'sample',
            getRangeAt: () => ({ getBoundingClientRect: () => rect }) }) };
        window.top = window;
        vm.runInNewContext(process.argv[1], {
          window, document, history: {}, location: {}, getComputedStyle: el => el,
          setTimeout(fn) { fn(); },
        });
        events.mouseup({});
        assert.equal(Number(toolbar.style.zoom || 1) * zoom, 1);
        assert.match(toolbar.style.cssText, /top:160px;left:224px/);
      }
    "#;
    let output = std::process::Command::new("node")
      .args(["-e", test, BUILTIN_BROWSER_INIT_JS])
      .output()
      .expect("Node.js is required to check the WebView script");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
  }

  #[cfg(desktop)]
  #[test]
  fn builtin_browser_fits_only_overflowing_top_level_pages() {
    let test = r#"
      const assert = require("node:assert/strict");
      const vm = require("node:vm");
      const script = new vm.Script(process.argv[1]);
      function page({ frame = false, zoom = "", minWidth = 1140, nativeOverflow = 0, clipped = false } = {}) {
        const style = { zoom, maxWidth: "", removeProperty(name) {
          this[name === "max-width" ? "maxWidth" : "zoom"] = "";
        } };
        const root = {
          style, tagName: "HTML", clientWidth: 710,
          get scrollWidth() {
            return Math.max(this.clientWidth, clipped ? 1010 : 0, minWidth * (Number(style.zoom) || 1)) +
              (style.zoom && !style.maxWidth ? nativeOverflow : 0);
          }
        };
        const events = {};
        const window = { innerWidth: 727, addEventListener(name, fn) { events[name] = fn; } };
        const body = { offsetWidth: 710, children: [] };
        if (clipped) {
          const menu = { getBoundingClientRect: () => ({ left: 710, right: 1010, width: 300 }) };
          const content = { getBoundingClientRect: () => ({ left: 0, right: minWidth, width: minWidth }) };
          body.children.push(menu, {
            clientWidth: 710, get scrollWidth() { return minWidth; }, children: [content],
            getBoundingClientRect: () => ({ left: 0, right: 710, width: 710 }),
          });
        }
        let notify = () => {};
        class MutationObserver {
          constructor(callback) { this.callback = callback; }
          observe(target, options) {
            if (target === body && options.subtree && options.childList) notify = this.callback;
          }
        }
        if (!frame) window.top = window;
        script.runInNewContext({
          window, location: { protocol: "https:" },
          document: { documentElement: root, body, addEventListener() {} },
          MutationObserver, ResizeObserver: class { observe() {} },
          getComputedStyle: el => ({ zoom: "1", maxWidth: "none",
            overflowX: clipped && (el === root || el === body) ? "hidden" : "visible" }),
          setTimeout(fn) { fn(); }
        });
        return { style, changeContent(width) {
          minWidth = width;
          notify([{ type: "childList", target: {}, addedNodes: [{}], removedNodes: [] }]);
        }, resize(width) {
          root.clientWidth = width;
          window.innerWidth = width + 17;
          events.resize();
        } };
      }
      const tab = page();
      const first = Number(tab.style.zoom);
      assert(first > 0.6 && first * 1140 <= 710);
      tab.resize(710);
      assert.equal(Number(tab.style.zoom), first);
      tab.resize(400);
      assert(Number(tab.style.zoom) > 0.34 && Number(tab.style.zoom) * 1140 <= 400);
      tab.resize(1280);
      assert.equal(tab.style.zoom, "");
      assert.equal(page({ minWidth: 0 }).style.zoom, "");
      assert.equal(page({ minWidth: 727 }).style.zoom, "");
      const drawer = page({ minWidth: 0, clipped: true });
      assert.equal(drawer.style.zoom, "");
      drawer.changeContent(1100);
      assert(Number(drawer.style.zoom) > 0.6 && Number(drawer.style.zoom) * 1100 <= 710);
      drawer.changeContent(0);
      assert.equal(drawer.style.zoom, "");
      const dynamic = page({ minWidth: 0 });
      dynamic.changeContent(1100);
      assert(Number(dynamic.style.zoom) > 0.6 && Number(dynamic.style.zoom) * 1100 <= 710);
      dynamic.changeContent(0);
      assert.equal(dynamic.style.zoom, "");
      tab.resize(1135);
      assert(Number(tab.style.zoom) > 0.98 && Number(tab.style.zoom) * 1140 <= 1135);
      const narrow = page({ nativeOverflow: 8 });
      narrow.resize(300);
      assert.equal(narrow.style.maxWidth, "1140px");
      narrow.resize(1280);
      assert.equal(narrow.style.maxWidth, "");
      assert.equal(page({ minWidth: 5000 }).style.zoom, "");
      assert.equal(page({ frame: true }).style.zoom, "");
      assert.equal(page({ zoom: "1.2" }).style.zoom, "1.2");
      tab.resize(700);
      tab.style.zoom = "0.9";
      tab.resize(800);
      assert.equal(tab.style.zoom, "0.9");
    "#;
    let output = std::process::Command::new("node")
      .args(["-e", test, include_str!("builtin_browser_fit.js")])
      .output()
      .expect("Node.js is required to check the WebView script");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
  }

  #[test]
  fn builtin_browser_evt_parser_handles_nav_and_selection() {
    let nav_u: url::Url = "https://__maam_bb_evt.local/?kind=nav&url=https%3A%2F%2Fwww.bilibili.com%2Fvideo%2FBV1&title=%E5%93%94%E5%93%A9%E5%93%94%E5%93%A9"
      .parse()
      .expect("valid nav url");
    assert_eq!(
      parse_builtin_browser_evt(&nav_u),
      Some(BuiltinBrowserJsEvent::Nav {
        url: "https://www.bilibili.com/video/BV1".to_string(),
        title: "哔哩哔哩".to_string(),
      })
    );
    let sel_u: url::Url = "https://__maam_bb_evt.local/?kind=sel&act=translate&text=Hello%20%E4%B8%96%E7%95%8C&url=https%3A%2F%2Fexample.com&title=Example"
      .parse()
      .expect("valid sel url");
    assert_eq!(
      parse_builtin_browser_evt(&sel_u),
      Some(BuiltinBrowserJsEvent::Selection {
        action: "translate".to_string(),
        text: "Hello 世界".to_string(),
        page_url: "https://example.com".to_string(),
        page_title: "Example".to_string(),
      })
    );
  }

  #[test]
  fn strip_html_and_hash_detects_visible_text_changes() {
    let a = "<html><head><style>.x{color:red}</style><script>const r=1;</script></head><body><h1>价格：100元</h1></body></html>";
    let b = "<html><head><style>.x{color:blue}</style><script>const r=2;</script></head><body><h1>价格：100元</h1></body></html>";
    let c = "<html><body><h1>价格：99元</h1></body></html>";
    let ta = strip_html_to_text(a);
    let tb = strip_html_to_text(b);
    let tc = strip_html_to_text(c);
    assert_eq!(ta, "价格：100元");
    assert_eq!(ta, tb);
    assert_eq!(fnv1a_hash_hex(&ta), fnv1a_hash_hex(&tb));
    assert_ne!(fnv1a_hash_hex(&ta), fnv1a_hash_hex(&tc));
  }

  #[test]
  fn browser_intent_classifier_separates_web_commands_from_casual_chat() {
    assert!(!is_browser_control_intent("你好"));
    assert!(!is_browser_control_intent("在吗"));
    assert!(!is_browser_control_intent("帮我写个冒泡排序"));
    assert!(!is_browser_control_intent("谢谢"));
    assert!(!is_browser_control_intent("今天好累"));
    assert!(!is_browser_control_intent("帮我润色这段话"));

    assert!(is_browser_control_intent("打开 GitHub 搜 Tauri"));
    assert!(is_browser_control_intent("帮我总结一下右边这个网页"));
    assert!(is_browser_control_intent("点第一个"));
    assert!(is_browser_control_intent("往下滑"));
    assert!(is_browser_control_intent("去百度搜一下今天新闻"));
    assert!(is_browser_control_intent("https://example.com"));
    assert!(is_browser_control_intent("/web 查一下"));
  }

  #[test]
  fn extract_direct_browser_command_parses_utf8_message() {
    let url: url::Url = "https://__maam_browser_cmd.local/?msg=%E6%89%93%E5%BC%80%E7%99%BE%E5%BA%A6%E6%90%9C%20Tauri"
      .parse()
      .expect("valid url");
    assert_eq!(
      extract_direct_browser_command(&url).as_deref(),
      Some("打开百度搜 Tauri")
    );
    let empty: url::Url = "https://__maam_browser_cmd.local/?msg=%20%20"
      .parse()
      .expect("valid url");
    assert_eq!(extract_direct_browser_command(&empty), None);
    let other: url::Url = "https://muse.ai/?msg=hello"
      .parse()
      .expect("valid url");
    assert_eq!(extract_direct_browser_command(&other), None);
  }

  #[cfg(desktop)]
  #[test]
  fn compact_display_url_strips_tracking_params() {
    let raw = "https://www.bing.com/search?q=%E5%93%94%E5%93%A9%E5%93%94%E5%93%A9&form=QBLH&sp=-1&lq=0&pq=&sc=0-0&qs=n&sk=&cvid=8B014482DCE04F108ECE99ADD068DFE5";
    assert_eq!(compact_display_url(raw), "https://www.bing.com/search?q=哔哩哔哩");
  }

  #[cfg(desktop)]
  #[test]
  fn compact_builtin_browser_prompt_includes_context_and_deep_research() {
    let mut elements = Vec::new();
    for i in 1..=60 {
      elements.push(PageElementInfo {
        id: format!("e{i}"),
        tag: if i % 2 == 0 {
          "button".to_string()
        } else {
          "a".to_string()
        },
        r#type: String::new(),
        role: String::new(),
        text: format!("测试按钮与链接文本编号{i} 额外说明"),
        placeholder: String::new(),
        aria_label: String::new(),
        href: format!("https://example.com/{i}"),
        value: String::new(),
        checked: None,
        is_password: false,
        is_sensitive: false,
        rect: Some([0, 0, 100, 32]),
      });
    }
    let snapshot = PageSnapshot {
      tab_id: None,
      engine: "builtin".to_string(),
      url: "https://github.com/trending".to_string(),
      title: "Trending repositories on GitHub".to_string(),
      selection: String::new(),
      text: "【搜索结果摘要】\n[1] Tauri 2.0 — Build smaller desktop apps (https://v2.tauri.app/)\n"
        .to_string()
        + &"GitHub Trending 内容 ".repeat(200),
      scroll_y: 240,
      scroll_height: 2000,
      viewport_height: 760,
      elements,
      tabs: Vec::new(),
      screenshot_base64: None,
      screenshot_mime: None,
    };
    let history = vec![BuiltinBrowserChatTurn {
      role: "user".to_string(),
      content: "帮我调研一下 Tauri 2.0 特性".to_string(),
    }];
    let prompt = build_builtin_browser_prompt(
      "打开 GitHub 搜 Tauri",
      &history,
      1,
      10,
      &[],
      &snapshot,
      "【已自动深读】Tauri 2 支持移动端与桌面端。",
    );
    assert!(prompt.starts_with("[内置浏览器 第1/10步]"));
    assert!(prompt.contains("打开 GitHub 搜 Tauri"));
    assert!(prompt.contains("https://github.com/trending"));
    assert!(prompt.contains("禁止调用你自带的云端浏览器"));
    assert!(prompt.contains("read_url"));
    assert!(prompt.contains("近期对话背景：用户: 帮我调研一下 Tauri 2.0 特性"));
    assert!(prompt.contains("补充深读原文："));

    let urls = extract_search_result_urls(&snapshot, 3);
    assert_eq!(urls.len(), 3);
    assert_eq!(urls[0].1, "https://v2.tauri.app/");
    assert!(is_deep_research_goal("帮我调研一下 Tauri 2.0 最新变化"));
    assert!(!is_deep_research_goal("点击第一个"));
    assert!(crate::browser_bridge::parse_browser_action(r#"{"type":"read_url","url":"https://v2.tauri.app/"}"#).is_some());
    assert!(crate::browser_bridge::parse_browser_action(r#"{"type":"batch","actions":[{"type":"type","elementId":"e1","text":"hi"},{"type":"click","elementId":"e2"}]}"#).is_some());
  }

  #[test]
  fn normalize_browser_url_handles_urls_domains_searches_and_blocks_unsafe() {
    assert_eq!(
      normalize_browser_url("github.com").expect("domain"),
      "https://github.com/"
    );
    assert_eq!(
      normalize_browser_url("http://localhost:3000/test").expect("localhost"),
      "http://localhost:3000/test"
    );
    assert_eq!(
      normalize_browser_url("tauri 2 tutorial").expect("search query"),
      "https://www.bing.com/search?q=tauri+2+tutorial"
    );
    assert_eq!(
      normalize_browser_url("g rust tauri").expect("google shortcut"),
      "https://www.google.com/search?q=rust+tauri"
    );
    assert_eq!(
      normalize_browser_url("gh agentme").expect("github shortcut"),
      "https://github.com/search?q=agentme"
    );
    assert_eq!(
      normalize_browser_url("bili 极客湾").expect("bili shortcut"),
      "https://search.bilibili.com/all?keyword=%E6%9E%81%E5%AE%A2%E6%B9%BE"
    );
    assert_eq!(
      normalize_browser_url("bd 天气").expect("baidu shortcut"),
      "https://www.baidu.com/s?wd=%E5%A4%A9%E6%B0%94"
    );
    assert!(normalize_browser_url("file:///etc/passwd").is_err());
    assert!(normalize_browser_url("javascript:alert(1)").is_err());
    assert!(normalize_browser_url("   ").is_err());
  }

  #[test]
  fn infer_direct_search_url_routes_fast_and_skips_page_actions() {
    assert_eq!(
      infer_direct_search_url("搜一下哔哩哔哩").as_ref().map(|x| x.0.as_str()),
      Some("https://www.bing.com/search?q=%E5%93%94%E5%93%A9%E5%93%94%E5%93%A9")
    );
    assert_eq!(
      infer_direct_search_url("在 GitHub 搜 tauri").as_ref().map(|x| x.0.as_str()),
      Some("https://github.com/search?q=tauri")
    );
    assert_eq!(
      infer_direct_search_url("打开知乎").as_ref().map(|x| x.0.as_str()),
      Some("https://www.zhihu.com/")
    );
    assert!(infer_direct_search_url("总结当前网页内容").is_none());
    assert!(infer_direct_search_url("点击第2个链接").is_none());
  }

  #[test]
  fn screenshot_and_cdp_payload_builders_validate_and_clamp() {
    assert_eq!(
      validate_screenshot_payload(" /9j/4AAQ ", "IMAGE/JPEG"),
      Some(("/9j/4AAQ".to_string(), "image/jpeg".to_string()))
    );
    assert_eq!(
      validate_screenshot_payload("iVBORw0KGgo=", "image/png"),
      Some(("iVBORw0KGgo=".to_string(), "image/png".to_string()))
    );
    assert!(validate_screenshot_payload("", "image/jpeg").is_none());
    assert!(validate_screenshot_payload("abc", "image/gif").is_none());
    assert!(
      validate_screenshot_payload(&"A".repeat(MAX_SCREENSHOT_BASE64_LEN + 1), "image/jpeg")
        .is_none()
    );

    let cap_params = build_cdp_capture_screenshot_params(10);
    assert_eq!(cap_params["format"], "jpeg");
    assert_eq!(cap_params["quality"], 30);
    assert_eq!(cap_params["fromSurface"], true);
    assert_eq!(build_cdp_capture_screenshot_params(100)["quality"], 95);

    let parsed = parse_cdp_screenshot_response(r#"{"data":"/9j/4AAQ"}"#);
    assert_eq!(
      parsed,
      Some(("/9j/4AAQ".to_string(), "image/jpeg".to_string()))
    );
    assert!(parse_cdp_screenshot_response(r#"{"data":""}"#).is_none());
    assert!(parse_cdp_screenshot_response("not-json").is_none());

    let wheel = build_cdp_mouse_event("mouseWheel", -50.0, 200.0, "none", 0, Some(0.0), Some(420.0));
    assert_eq!(wheel["type"], "mouseWheel");
    assert_eq!(wheel["x"], 0.0);
    assert_eq!(wheel["y"], 200.0);
    assert_eq!(wheel["deltaY"], 420.0);

    let ins = build_cdp_insert_text("hello 世界");
    assert_eq!(ins["text"], "hello 世界");

    let enter_down = build_cdp_key_event("keyDown", "Enter").expect("Enter keyDown");
    assert_eq!(enter_down["key"], "Enter");
    assert_eq!(enter_down["windowsVirtualKeyCode"], 13);
    assert_eq!(enter_down["text"], "\r");

    let enter_up = build_cdp_key_event("keyUp", "Enter").expect("Enter keyUp");
    assert!(enter_up.get("text").is_none());

    let char_down = build_cdp_key_event("keyDown", "a").expect("char keyDown");
    assert_eq!(char_down["key"], "a");
    assert_eq!(char_down["windowsVirtualKeyCode"], 65);

    assert!(build_cdp_key_event("keyDown", "").is_none());
    assert!(build_cdp_key_event("keyDown", "UnknownMultiCharKey").is_none());
  }
}
