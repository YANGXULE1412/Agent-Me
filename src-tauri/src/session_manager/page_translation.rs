use super::*;
use crate::builtin_browser::eval_webview_json;
use serde_json::Value;
use std::time::Duration;

const INSTALL: &str = include_str!("page_translation.js");
const ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=zh-CN&dt=t&dj=1";
const UNAVAILABLE: &str = "Google 翻译暂时不可用，请稍后重试";
const MISMATCH: &str = "译文与原文段落不匹配，已停止翻译";

fn translation_client(proxy: Option<&Url>) -> Result<reqwest::Client, String> {
  // Reuse HTTP connections across batches without retaining page text or browser cookies.
  static CLIENT: std::sync::Mutex<Option<(Option<Url>, reqwest::Client)>> = std::sync::Mutex::new(None);
  let mut slot = CLIENT.lock().map_err(|_| UNAVAILABLE)?;
  if let Some((route, client)) = &*slot {
    if route.as_ref() == proxy {
      return Ok(client.clone());
    }
  }
  let mut builder = platform::new_reqwest_client_builder()
    .connect_timeout(Duration::from_secs(6))
    .timeout(Duration::from_secs(16))
    .redirect(reqwest::redirect::Policy::none());
  if let Some(url) = proxy {
    let local = crate::proxy_bridge::resolve_pinned_local_http_proxy(url).map_err(|_| UNAVAILABLE)?;
    builder = builder.proxy(reqwest::Proxy::all(local.as_str()).map_err(|_| UNAVAILABLE)?);
  }
  let client = builder.build().map_err(|_| UNAVAILABLE)?;
  *slot = Some((proxy.cloned(), client.clone()));
  Ok(client)
}

fn parse_lines(body: &Value, count: usize) -> Result<Vec<String>, String> {
  let sentences = body["sentences"].as_array().ok_or(UNAVAILABLE)?;
  let mut translated = String::new();
  for sentence in sentences {
    translated.push_str(sentence["trans"].as_str().ok_or(UNAVAILABLE)?);
  }
  let lines: Vec<String> = translated.lines().map(|line| line.trim().to_owned()).collect();
  if lines.len() == count && !lines.iter().any(String::is_empty) {
    return Ok(lines);
  }
  // Some batches omit the line break in the translation but keep it in the source.
  // Only partition on explicit boundaries. Never guess where the next node begins.
  let mut lines = Vec::new();
  let mut line = String::new();
  for sentence in sentences {
    let source = sentence["orig"].as_str().ok_or(MISMATCH)?;
    let text = sentence["trans"].as_str().ok_or(UNAVAILABLE)?;
    if source.trim_end().contains('\n') || text.trim_end().contains('\n') {
      return Err(MISMATCH.into());
    }
    line.push_str(text);
    if source.ends_with('\n') {
      lines.push(line.trim().to_owned());
      line.clear();
    }
  }
  if !line.is_empty() {
    lines.push(line.trim().to_owned());
  }
  if lines.len() != count || lines.iter().any(String::is_empty) {
    return Err(MISMATCH.into());
  }
  Ok(lines)
}

async fn translate_text(client: reqwest::Client, lines: &[String]) -> Result<Vec<String>, String> {
  if lines.is_empty() || lines.len() > 32 || lines.iter().any(|s| s.is_empty() || s.contains(['\r','\n']))
    || lines.iter().map(|s| s.encode_utf16().count() + 1).sum::<usize>() > 3600
  {
    return Err("翻译段落超出限制".into());
  }
  let body = url::form_urlencoded::Serializer::new(String::new())
    .append_pair("q", &lines.join("\n")).finish();
  let response = client.post(ENDPOINT)
    .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
    .body(body)
    .send().await.map_err(|_| UNAVAILABLE)?;
  if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
    return Err("翻译请求过于频繁，请稍后重试".into());
  }
  if !response.status().is_success() {
    return Err(UNAVAILABLE.into());
  }
  parse_lines(&response.json().await.map_err(|_| UNAVAILABLE)?, lines.len())
}

impl SessionManager {
  pub(crate) async fn translate_builtin_page(
    &self, app: &AppHandle, action: &str, tab_id: &str, id: &str, page_url: Option<&str>,
  ) -> Result<&'static str, String> {
    let id = Uuid::parse_str(id).map_err(|_| "无效的翻译请求")?;
    let (label, url) = {
      let locked = self.inner.lock().await;
      if action != "translate_restore" && (!locked.builtin_browser_visible ||
        locked.builtin_browser_active_tab_id.as_deref() != Some(tab_id)) {
        return Ok("paused");
      }
      let Some(tab) = locked.builtin_browser_tabs.iter().find(|tab| tab.id == tab_id) else {
        return Ok("gone");
      };
      (tab.label.clone(), tab.url.clone())
    };
    let Some(wv) = app.get_webview(&label) else { return Ok("gone") };
    let guard = format!("window.__agentMeTranslation?.id === '{id}'");
    if action == "translate_restore" {
      wv.eval(format!("if ({guard}) window.__agentMeTranslation.restore()"))
        .map_err(|_| "恢复原文失败，请刷新页面")?;
      return Ok("gone");
    }
    let page = wv.url().map_err(|_| "请等待网页加载完成")?;
    if !matches!(page.scheme(), "https" | "http") || Url::parse(&url).ok().as_ref() != Some(&page) {
      return Err("请等待网页加载完成".into());
    }
    if action == "translate_start" {
      // A tab may begin navigating between the toolbar click and the JS callback.
      if page_url != Some(url.as_str()) { return Err("请等待网页加载完成".into()) }
      let href = serde_json::to_string(page.as_str()).map_err(|_| "请等待网页加载完成")?;
      let start = format!("JSON.stringify(location.href === {href} && ({INSTALL})('{id}'))");
      return if eval_webview_json(&wv, &start, 2500).await? == true {
        Ok("more")
      } else {
        Err("请等待网页加载完成".into())
      };
    }

    let take = format!("JSON.stringify({guard} ? window.__agentMeTranslation.take() : null)");
    let data = eval_webview_json(&wv, &take, 3500).await?;
    if data.is_null() { return Ok("gone") }
    let lines: Vec<String> = serde_json::from_value(data).map_err(|_| "读取翻译段落失败")?;
    if lines.is_empty() { return Ok("idle") }
    let proxy = self.ensure_builtin_browser_route_unblocked(app).await
      .map_err(|_| "内置浏览器代理不可用，无法翻译")?;
    if wv.url().ok().as_ref() != Some(&page) { return Ok("gone") }
    let client = translation_client(proxy.as_ref())?;
    let translated = translate_text(client, &lines).await?;
    // A late reply from an earlier document must never mutate the new one.
    if wv.url().ok().as_ref() != Some(&page) { return Ok("gone") }
    let values = serde_json::to_string(&translated).map_err(|_| MISMATCH)?;
    let apply = format!("JSON.stringify({guard} && window.__agentMeTranslation.apply({values}))");
    if eval_webview_json(&wv, &apply, 3000).await? == true {
      Ok("more")
    } else {
      Ok("gone")
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn translation_preserves_node_boundaries_and_rejects_missing_text() {
    let body = serde_json::json!({"sentences":[{"trans":"春天来了。"},{"trans":"花开了。\n"},{"trans":"继续阅读"}]});
    assert_eq!(parse_lines(&body, 2).unwrap(), ["春天来了。花开了。", "继续阅读"]);
    assert!(parse_lines(&body, 3).is_err());
    assert!(parse_lines(&serde_json::json!({"sentences":[{"orig":"original"}]}), 1).is_err());
    let dropped_break = serde_json::json!({"sentences":[
      {"orig":"Start here\n", "trans":"从这里开始"}, {"orig":"Blue sky", "trans":"蓝天"}
    ]});
    assert_eq!(parse_lines(&dropped_break, 2).unwrap(), ["从这里开始", "蓝天"]);
  }

  #[tokio::test]
  #[ignore = "Opt-in check with a fixed synthetic Google translation request"]
  async fn translate_synthetic_page_batch() {
    let client = translation_client(None).unwrap();
    let lines = vec!["Start here".to_string(), "The bluebird landed on the window.".to_string()];
    let out = translate_text(client, &lines).await.unwrap();
    assert_eq!(out.len(), 2);
    assert!(out[0].contains("开始") && out[1].contains('窗'));
  }
}
