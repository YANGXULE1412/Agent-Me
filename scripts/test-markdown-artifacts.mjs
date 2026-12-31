// Run with: node scripts/test-markdown-artifacts.mjs
import assert from "node:assert/strict";
import { build } from "vite";

async function loadModule(entry) {
  const [bundle] = await build({
    configFile: false,
    logLevel: "error",
    build: {
      write: false,
      lib: { entry, formats: ["es"] },
      rollupOptions: {
        external: [/^pdfjs-dist\//],
        output: { inlineDynamicImports: true },
      },
    },
  });
  const source = Buffer.from(bundle.output[0].code).toString("base64");
  return import(`data:text/javascript;base64,${source}`);
}

function unescapeHtml(s) {
  return s
    .replace(/&#39;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/&gt;/g, ">")
    .replace(/&lt;/g, "<")
    .replace(/&amp;/g, "&");
}

function stripTagsToText(html) {
  return unescapeHtml(html.replace(/<[^>]+>/g, ""));
}

globalThis.document = { documentElement: { lang: "zh-CN" }, title: "AgentMe" };
globalThis.localStorage = {
  _data: { maam_language: "zh-CN" },
  getItem(k) {
    return this._data[k] ?? null;
  },
  setItem(k, v) {
    this._data[k] = String(v);
  },
};

const i18n = await loadModule("src/i18n.ts");
const md = await loadModule("src/utils/markdown.ts");
const health = await loadModule("src/views/healthCheckModal.ts");
const search = await loadModule("src/views/globalSearch.ts");
const { english } = await loadModule("src/locales/en.ts");

// 1. Lazy-load English locale checks
{
  assert.equal(i18n.getLanguage(), "zh-CN");
  assert.equal(i18n.isLocaleLoaded("zh-CN"), true);
  assert.equal(i18n.isLocaleLoaded("en"), false, "EN locale should NOT be loaded on Chinese cold start");
  assert.equal(await i18n.ensureLocaleLoaded("zh-CN"), false);
  assert.equal(i18n.isLocaleLoaded("en"), false);

  // Before loading EN, switching to EN gracefully falls back to source key
  i18n.setLanguage("en");
  assert.equal(i18n.t("存为笔记"), "存为笔记");
  assert.equal(await i18n.ensureLocaleLoaded("en"), true, "First EN load returns true");
  assert.equal(await i18n.ensureLocaleLoaded("en"), false, "Second EN load is a no-op returning false");
  assert.equal(i18n.isLocaleLoaded("en"), true);
  assert.equal(i18n.t("存为笔记"), "Save to Notes");
  assert.equal(i18n.tBackend("Cue 会话有效"), "Cue session active");
  assert.equal(i18n.tBackend("剩余 85%"), "85% left");

  // Switch back to zh-CN for remaining tests
  i18n.setLanguage("zh-CN");

  for (const key of [
    "源码",
    "存为笔记",
    "展开全部",
    "已折叠 {0} 字",
    "账号一键体检与修复",
    "代理隧道",
    "目标站可达",
    "Cookie 与保险库",
    "协议与额度",
    "一键切健康节点",
    "从保险库恢复",
    "重新登录",
    "刷新额度",
    "重新体检",
    "全局全文搜索",
    "归档话题",
    "笔记",
    "未找到匹配的历史消息或笔记",
    "共 {0} 条命中",
  ]) {
    assert.ok(typeof english[key] === "string" && english[key].length > 0, `missing EN key: ${key}`);
  }
}
console.log("Lazy EN locale and Wave 1 i18n checks passed.");

// 2. Syntax highlighting XSS safety & lossless textContent across languages
{
  const samples = [
    ["ts", `const x: number = 42; // <script>alert(1)</script>\nexport function greet(name: string) { return "hi " + name; }`],
    ["rust", `#[derive(Debug)]\npub fn run<'a>(s: &'a str) -> usize { println!("{}", s); 1_000usize }`],
    ["py", `@cached\ndef compute(n: int) -> int:\n    # comment\n    return n * 2\n`],
    ["json", `{"key": "value", "count": 3, "ok": true, "xss": "<img src=x onerror=alert(1)>"}`],
    ["sql", `SELECT id, name FROM accounts WHERE enabled = TRUE -- note`],
    ["bash", `export FOO="bar"\nif [ -n "$FOO" ]; then echo $FOO; fi # ok`],
    ["html", `<!-- c --><div class="box" data-x="1">hello & world</div>`],
    ["css", `.card { color: #2563eb; padding: 12px; /* pad */ }`],
    ["go", `package main\nfunc main() { fmt.Println("ok", 7) }`],
    ["swift", `@MainActor struct App { let count = 1 }`],
    ["kotlin", `data class Item(val id: Int) { fun show() = "ok" }`],
  ];

  for (const [lang, code] of samples) {
    const highlighted = md.highlightCodeToHtml(code, lang);
    assert.match(highlighted, /class="md-tok-/, `expected token spans for ${lang}`);
    assert.equal(stripTagsToText(highlighted), code, `highlighted textContent must equal raw code for ${lang}`);
    assert.equal(highlighted.includes("<script"), false, `raw <script> leaked in ${lang}`);
    assert.equal(highlighted.includes("<img"), false, `raw <img> leaked in ${lang}`);
  }

  const xssCode = `const s = "<script>alert('xss')</script><img src=x onerror=alert(1)>";`;
  const xssOut = md.highlightCodeToHtml(xssCode, "js");
  assert.equal(xssOut.includes("<script>"), false);
  assert.equal(xssOut.includes("<img "), false);
  assert.match(xssOut, /&lt;script&gt;/);
  assert.equal(stripTagsToText(xssOut), xssCode);
}
console.log("Syntax highlighting XSS safety and token checks passed.");

// 3. Sandboxed SVG & HTML artifact preview escaping
{
  const htmlBlock = [
    "```html",
    `<div onclick="alert(1)">Hello</div><script>alert("boom")</script><p title='"><script>x()</script>'>safe</p>`,
    "```",
  ].join("\n");
  const rendered = md.renderMessageTextWithMentions(htmlBlock, [], false);
  assert.match(rendered, /data-artifact-toggle="html"/);
  assert.match(rendered, /data-save-artifact-note="html"/);
  assert.match(rendered, /<iframe class="md-artifact-iframe" sandbox=""/);
  assert.equal(rendered.includes("allow-scripts"), false, "iframe MUST NOT allow scripts");
  assert.equal(rendered.includes("allow-same-origin"), false, "iframe MUST NOT allow same-origin");
  assert.equal(rendered.includes("<script>"), false, "no raw <script> tag in rendered output");
  assert.equal(rendered.includes("onclick="), false, "inline event handler stripped in preview");

  const srcdoc = md.buildSandboxedArtifactSrcdoc("svg", `<svg width="40" height="40"><script>evil()</script><circle cx="20" cy="20" r="10" onload="evil()"/></svg>`);
  assert.equal(srcdoc.includes("<script"), false);
  assert.equal(srcdoc.includes("onload="), false);
  assert.match(srcdoc, /<circle cx="20" cy="20" r="10"/);

  const svgFence = "```svg\n<svg viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>\n```";
  const svgHtml = md.renderMessageTextWithMentions(svgFence, [], false);
  assert.match(svgHtml, /data-artifact-toggle="svg"/);
  assert.match(svgHtml, /data-save-artifact-note="svg"/);
  assert.match(svgHtml, /sandbox=""/);
}
console.log("Sandboxed SVG & HTML artifact preview checks passed.");

// 4. Built-in CSP-safe Mermaid SVG renderer
{
  const flow = md.renderMermaidToSvg(`
    flowchart LR
      A[用户输入 <script>x</script>] --> B{代理检测}
      B -->|通过| C((完成))
      B -.->|异常| A
  `);
  assert.equal(flow.ok, true);
  assert.equal(flow.diagramKind, "flowchart");
  assert.match(flow.svg, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);
  assert.match(flow.svg, /&lt;script&gt;x&lt;\/script&gt;/);
  assert.equal(flow.svg.includes("<script>"), false);
  assert.match(flow.svg, /通过/);
  assert.match(flow.svg, /完成/);

  const seq = md.renderMermaidToSvg(`
    sequenceDiagram
      participant U as User
      participant A as AgentMe
      U->>A: 发送请求
      Note over U,A: 端到端加密
      A-->>U: 返回结果
  `);
  assert.equal(seq.ok, true);
  assert.equal(seq.diagramKind, "sequence");
  assert.match(seq.svg, /AgentMe/);
  assert.match(seq.svg, /端到端加密/);
  assert.match(seq.svg, /返回结果/);

  const unsupported = md.renderMermaidToSvg(`gantt\n  title Demo\n  section A`);
  assert.equal(unsupported.ok, false);

  const mmdFence = "```mermaid\ngraph TD\n  Start[开始] --> End[结束]\n```";
  const mmdHtml = md.renderMessageTextWithMentions(mmdFence, [], false);
  assert.match(mmdHtml, /data-artifact-toggle="mermaid"/);
  assert.match(mmdHtml, /data-save-artifact-note="mermaid"/);
  assert.match(mmdHtml, /class="md-mermaid-svg"/);
  assert.match(mmdHtml, /<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"/);

  const fallbackFence = "```mermaid\npie title Pets\n  \"Dogs\" : 386\n```";
  const fallbackHtml = md.renderMessageTextWithMentions(fallbackFence, [], false);
  assert.match(fallbackHtml, /class="md-artifact-fallback"/);
}
console.log("Mermaid SVG rendering and fallback checks passed.");

// 5. Collapsible long assistant replies (> 1200 chars)
{
  const shortText = "这是一条短回复。".repeat(20);
  const shortHtml = md.renderCollapsibleAssistantMarkdown(shortText, { messageId: "m-short" });
  assert.equal(shortHtml.includes("md-collapsible"), false);

  const longText = "这是一段很长的分析内容，用于验证折叠阈值。".repeat(90); // > 1200 chars
  assert.ok(Array.from(longText).length > md.DEFAULT_LONG_REPLY_COLLAPSE_CHARS);

  const collapsedHtml = md.renderCollapsibleAssistantMarkdown(longText, {
    messageId: "m-long",
    expandedIds: new Set(),
  });
  assert.match(collapsedHtml, /class="md-collapsible is-collapsed"/);
  assert.match(collapsedHtml, /data-toggle-collapse-msg="m-long"/);
  assert.match(collapsedHtml, /展开全部/);

  const expandedHtml = md.renderCollapsibleAssistantMarkdown(longText, {
    messageId: "m-long",
    expandedIds: new Set(["m-long"]),
  });
  assert.match(expandedHtml, /class="md-collapsible is-expanded"/);
  assert.match(expandedHtml, /收起/);

  const searchedHtml = md.renderCollapsibleAssistantMarkdown(longText, {
    messageId: "m-long",
    expandedIds: new Set(),
    searchQuery: "折叠阈值",
  });
  assert.match(searchedHtml, /class="md-collapsible is-expanded"/);
  assert.match(searchedHtml, /<mark class="chat-search-mark">折叠阈值<\/mark>/);
}
console.log("Long-reply collapse checks passed.");

// 6. Health Check & Self-Repair Modal renderer
{
  const acc = {
    providerId: "muse",
    uuid: "acc-hc-1",
    alias: "主力 Muse",
    agentName: "Atlas",
    remark: "主力号",
  };
  const runningHtml = health.buildHealthCheckModalHtml(acc, null, true, null);
  assert.match(runningHtml, /账号一键体检与修复/);
  assert.match(runningHtml, /id="health-check-rerun-btn"[^>]*disabled/);
  assert.equal((runningHtml.match(/data-health-stage=/g) ?? []).length, 4);

  const report = {
    providerId: "muse",
    uuid: "acc-hc-1",
    checkedAtMs: Date.now(),
    overall: "error",
    stages: [
      { id: "proxy_tunnel", title: "代理隧道", status: "ok", detail: "本地代理桥已连通", latencyMs: 18, suggestedAction: null },
      { id: "target_reachability", title: "目标站可达", status: "error", detail: "HTTP 403 <script>x</script>", latencyMs: 912, suggestedAction: "switch_node" },
      { id: "cookie_vault", title: "Cookie 与保险库", status: "warn", detail: "保险库有可用备份", latencyMs: null, suggestedAction: "restore_vault" },
      { id: "protocol_quota", title: "协议与额度", status: "warn", detail: "额度数据过期", latencyMs: 42, suggestedAction: "refresh_quota" },
    ],
  };
  const doneHtml = health.buildHealthCheckModalHtml(acc, report, false, null);
  assert.match(doneHtml, /data-health-fix="switch_node"/);
  assert.match(doneHtml, /data-health-fix="restore_vault"/);
  assert.match(doneHtml, /data-health-fix="refresh_quota"/);
  assert.match(doneHtml, /912 ms/);
  assert.equal(doneHtml.includes("<script>x</script>"), false);
  assert.match(doneHtml, /&lt;script&gt;x&lt;\/script&gt;/);
}
console.log("Health check modal checks passed.");

// 7. Global Full-Text Search across direct, archived topics, groups, and notes
{
  const now = Date.now();
  const state = {
    platform: "macos",
    providers: [
      { id: "muse", name: "Muse", shortName: "Muse", enabled: true },
      { id: "hark", name: "Hark", shortName: "Hark", enabled: true },
    ],
    accounts: [
      { providerId: "muse", uuid: "u-1", alias: "主力号A", remark: "主力号", authState: "authenticated" },
      { providerId: "hark", uuid: "u-2", alias: "备用号B", remark: "代码", authState: "authenticated" },
    ],
    externalAgents: [],
    cueDirectChats: [
      {
        providerId: "muse",
        accountUuid: "u-1",
        activeTopicTitle: "部署计划",
        messages: [
          { id: "dm-1", role: "assistant", senderName: "Muse", content: "今天先把 Cloudflare Tunnel 和 WebSocket 心跳接通。", createdAtMs: now - 3000 },
        ],
        archivedTopics: [
          {
            id: "topic-arch-1",
            title: "历史排障：WebSocket 断连",
            updatedAtMs: now - 60_000,
            messages: [
              { id: "tm-1", role: "assistant", senderName: "Muse", content: "排查发现是代理超时导致 WebSocket 断连。", createdAtMs: now - 60_000 },
            ],
          },
        ],
      },
    ],
    groupChats: [
      {
        id: "grp-1",
        name: "架构评审群",
        members: [],
        messages: [
          { id: "gm-1", role: "assistant", senderName: "Hark", content: "建议在 WebSocket 重连前加入离线 outbox 队列 <script>bad()</script>。", createdAtMs: now - 2000 },
        ],
      },
    ],
    notes: [
      {
        id: "note-1",
        title: "WebSocket 实时同步设计",
        content: "WebSocket 心跳、断线重连和冲突副本策略汇总。",
        tags: ["架构", "同步"],
        pinned: true,
        createdAtMs: now - 10_000,
        updatedAtMs: now - 1000,
      },
    ],
  };

  const hits = search.searchGlobalWorkspace(state, "WebSocket", 20);
  assert.equal(hits.length, 4, "should match across direct, archived topic, group, and note");
  const kinds = new Set(hits.map((h) => h.kind));
  assert.deepEqual(kinds, new Set(["direct", "direct_topic", "group", "note"]));

  // Title + pinned exact match (note-1) should rank #1
  assert.equal(hits[0].kind, "note");
  assert.deepEqual(hits[0].jump, { kind: "note", noteId: "note-1" });

  // Verify exact jump descriptors for each kind
  const directHit = hits.find((h) => h.kind === "direct");
  assert.deepEqual(directHit.jump, { kind: "direct", providerId: "muse", accountUuid: "u-1", messageId: "dm-1" });
  const topicHit = hits.find((h) => h.kind === "direct_topic");
  assert.deepEqual(topicHit.jump, { kind: "direct_topic", providerId: "muse", accountUuid: "u-1", topicId: "topic-arch-1", messageId: "tm-1" });
  const groupHit = hits.find((h) => h.kind === "group");
  assert.deepEqual(groupHit.jump, { kind: "group", groupId: "grp-1", messageId: "gm-1" });

  // Multi-term AND query narrows accurately
  const narrow = search.searchGlobalWorkspace(state, "WebSocket outbox", 10);
  assert.equal(narrow.length, 1);
  assert.equal(narrow[0].kind, "group");

  // HTML rendering escapes XSS and emits jump data attributes + <mark>
  const html = search.renderGlobalSearchHitsHtml(hits, "WebSocket");
  assert.match(html, /data-gs-kind="direct"/);
  assert.match(html, /data-gs-kind="direct_topic"[^>]*data-gs-topic="topic-arch-1"/);
  assert.match(html, /data-gs-kind="group"[^>]*data-gs-group="grp-1"/);
  assert.match(html, /data-gs-kind="note"[^>]*data-gs-note="note-1"/);
  assert.match(html, /<mark class="gs-mark">WebSocket<\/mark>/);
  assert.equal(html.includes("<script>bad()</script>"), false);
}
console.log("Global full-text search ranking and rendering checks passed.");
