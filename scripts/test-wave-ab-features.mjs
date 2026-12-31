// Run with: node scripts/test-wave-ab-features.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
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

globalThis.document = { documentElement: { lang: "zh-CN" }, title: "AgentMe" };
globalThis.localStorage = {
  getItem: () => "zh-CN",
  setItem: () => {},
};

const mcpClient = await loadModule("src/views/mcpClientModal.ts");
const quickAsk = await loadModule("src/views/quickAskModal.ts");
const exportFmt = await loadModule("src/utils/exportFormats.ts");
const extraModals = await loadModule("src/views/extraModals.ts");
const localControls = await loadModule("src/views/localControls.ts");
const floatingBall = await loadModule("src/views/floatingBall.ts");
const groupModals = await loadModule("src/views/groupModals.ts");
const settingsModal = await loadModule("src/views/settingsModal.ts");

// 1. Prompt template `/` filtering, `#tag` parsing, and modal rendering
{
  assert.deepEqual(
    extraModals.parsePromptTemplateTags("#代码, 写作  #代码  #翻译;"),
    ["代码", "写作", "翻译"]
  );

  const templates = [
    { id: "t1", shortcut: "code", title: "代码评审", content: "Review this", tags: ["代码", "工程"], personaPrompt: "你是架构师" },
    { id: "t2", shortcut: "sum", title: "要点总结", content: "Summarize", tags: ["写作"], personaPrompt: null },
    { id: "t3", shortcut: "tr", title: "技术翻译", content: "Translate", tags: ["翻译", "代码"], personaPrompt: null },
  ];

  assert.equal(quickAsk.extractSlashTemplateQuery("/code"), "code");
  assert.equal(quickAsk.extractSlashTemplateQuery("hello /code"), null);
  assert.deepEqual(
    quickAsk.filterQuickAskTemplates(templates, "代码").map((t) => t.id),
    ["t1", "t3"]
  );
  assert.deepEqual(
    quickAsk.filterQuickAskTemplates(templates, "sum").map((t) => t.id),
    ["t2"]
  );

  const snap = {
    platform: "macos",
    providers: [{ id: "muse", name: "Muse", shortName: "Muse", enabled: true }],
    accounts: [],
    promptTemplates: templates,
    settings: { webdav: { autoSyncEnabled: true, url: "https://dav.example.com" } },
  };
  const html = extraModals.renderPromptTemplatesModalHtml(
    snap,
    { kind: "prompt-templates", editingId: "t1", shortcutDraft: "code", titleDraft: "代码评审", contentDraft: "Review this" },
    "inline-modal",
    { tagFilter: "代码" }
  );
  assert.match(html, /id="tpl-tags-input"/);
  assert.match(html, /id="tpl-persona-input"/);
  assert.match(html, /data-tpl-tag-filter="代码"/);
  assert.match(html, /含角色设定/);
  assert.equal(html.includes("要点总结"), false, "tag filter should hide non-matching templates");
}
console.log("Prompt template tag parsing, `/` filtering and modal checks passed.");

// 2. Multi-format export engine (Markdown, Printable HTML XSS safety, filename sanitization)
{
  assert.equal(exportFmt.sanitizeExportFilename('foo/bar:baz*?"<>|  test', "md"), "foo_bar_baz_-test.md");

  const msgs = [
    {
      id: "m1",
      role: "user",
      sender: null,
      senderName: "我",
      content: "帮我检查 `<script>alert(1)</script>` 安全性",
      createdAtMs: 1700000000000,
      status: "done",
      targets: [],
      error: null,
    },
    {
      id: "m2",
      role: "assistant",
      sender: { providerId: "muse", uuid: "u1" },
      senderName: "Muse <img>",
      content: "结论：已转义。\n```ts\nconst x = '<script>bad()</script>';\n```",
      createdAtMs: 1700000005000,
      status: "done",
      targets: [],
      error: null,
    },
  ];
  const mdOut = exportFmt.formatMessagesAsMarkdown("安全审计", msgs, {
    providerLabel: "Muse",
    tags: ["安全"],
    exportedAtMs: 1700000010000,
  });
  assert.match(mdOut, /^# 安全审计/m);
  assert.match(mdOut, /#安全/);
  assert.match(mdOut, /const x =/);

  const htmlOut = exportFmt.buildPrintableHtmlDocument("标题 <script>evil()</script>", msgs, {
    providerLabel: "Muse <b>1</b>",
    exportedAtMs: 1700000010000,
  });
  assert.match(htmlOut, /@media print/);
  assert.equal(htmlOut.includes("<script>evil()</script>"), false);
  assert.equal(htmlOut.includes("<script>alert(1)</script>"), false);
  assert.equal(htmlOut.includes("<script>bad()</script>"), false);
  assert.equal(htmlOut.includes("Muse <img>"), false);
  assert.match(htmlOut, /&lt;script&gt;evil\(\)&lt;\/script&gt;/);

  const noteHtml = exportFmt.buildPrintableNoteHtmlDocument({
    id: "n1",
    title: "架构笔记",
    content: "正文中包含 <img onerror=alert(1)>",
    tags: ["架构"],
    pinned: false,
    createdAtMs: 1700000000000,
    updatedAtMs: 1700000000000,
  });
  assert.equal(noteHtml.includes("<img onerror"), false);
  assert.match(noteHtml, /&lt;img onerror=alert\(1\)&gt;/);
}
console.log("Multi-format export Markdown & printable HTML XSS safety checks passed.");

// 3. MCP Client Modal form parsing, validation, and XSS-safe rendering
{
  assert.deepEqual(mcpClient.parseArgsList('-y "@mcp/server-fs" "/tmp/my dir"'), [
    "-y",
    "@mcp/server-fs",
    "/tmp/my dir",
  ]);
  assert.deepEqual(mcpClient.parseKeyValueLines("API_KEY=secret\n# comment\nMODE=read"), {
    API_KEY: "secret",
    MODE: "read",
  });

  const invalidHttp = mcpClient.buildMcpClientServerFromForm(
    { ...mcpClient.createDefaultMcpClientForm(), name: "bad", transport: "http", url: "javascript:alert(1)" },
    null
  );
  assert.equal(invalidHttp.ok, false);

  const built = mcpClient.buildMcpClientServerFromForm(
    {
      ...mcpClient.createDefaultMcpClientForm(),
      name: "fs <script>x</script>",
      transport: "stdio",
      command: "npx",
      argsText: "-y @modelcontextprotocol/server-filesystem .",
      allowedTools: ["read_file"],
    },
    null
  );
  assert.equal(built.ok, true);

  const modalHtml = mcpClient.renderMcpClientModalHtml(
    {
      servers: [built.server],
      editingId: built.server.id,
      form: mcpClient.formFromMcpClientServer(built.server),
      discoveredToolsByServer: {
        [built.server.id]: [
          { serverId: built.server.id, serverName: built.server.name, name: "read_file", description: "Read", inputSchema: {}, isWriteLike: false },
          { serverId: built.server.id, serverName: built.server.name, name: "write_file", description: "Write <img>", inputSchema: {}, isWriteLike: true },
        ],
      },
      testingServerId: null,
      importOpen: true,
      importJsonDraft: '{"mcpServers":{}}',
      pendingApprovals: [
        {
          id: "ap-1",
          serverId: built.server.id,
          serverName: built.server.name,
          toolName: "write_file",
          argumentsJson: '{"path":"</pre><script>bad()</script>"}',
          createdAtMs: Date.now(),
        },
      ],
    },
    "modal-backdrop"
  );
  assert.match(modalHtml, /data-mcp-approve-id="ap-1"/);
  assert.match(modalHtml, /data-mcp-deny-id="ap-1"/);
  assert.match(modalHtml, /data-mcp-allow-tool="read_file"[^>]*checked/);
  assert.match(modalHtml, /mcp-risk-badge is-write/);
  assert.equal(modalHtml.includes("<script>x</script>"), false);
  assert.equal(modalHtml.includes("<script>bad()</script>"), false);
  assert.equal(modalHtml.includes("Write <img>"), false);
}
console.log("MCP Client modal validation and XSS safety checks passed.");

// 4. Quick Ask Modal candidate ranking, `#tag` routing, `/` slash popup & XSS safety
{
  const snap = {
    platform: "macos",
    providers: [
      { id: "muse", name: "Muse", shortName: "Muse", enabled: true },
      { id: "hark", name: "Hark", shortName: "Hark", enabled: true },
    ],
    accounts: [
      { providerId: "muse", uuid: "u-low", alias: "低额号", remark: "代码", authState: "authenticated", quotaPercent: 18 },
      { providerId: "hark", uuid: "u-high", alias: "高额号 <script>1</script>", remark: "代码", authState: "authenticated", quotaPercent: 95 },
      { providerId: "muse", uuid: "u-write", alias: "写作号", remark: "写作", authState: "authenticated", quotaPercent: 80 },
      { providerId: "muse", uuid: "u-out", alias: "已退出", remark: "代码", authState: "logged_out", quotaPercent: 100 },
    ],
    externalAgents: [{ id: "api-1", kind: "openai_api", name: "GPT API", model: "gpt-4o", baseUrl: "https://api.example.com" }],
    promptTemplates: [
      { id: "t1", shortcut: "fix", title: "排障分析", content: "Analyze bug", tags: ["代码"] },
    ],
    accountErrors: [],
    settings: {},
  };

  const codeCandidates = quickAsk.resolveQuickAskCandidates(snap, "代码");
  assert.equal(codeCandidates.length, 2);
  assert.equal(codeCandidates[0].key.uuid, "u-high", "highest remaining quota account should rank first");

  const qaHtml = quickAsk.renderQuickAskModalHtml(
    snap,
    {
      ...quickAsk.createInitialQuickAskState(),
      promptDraft: "/fi",
      selectedRemarkTag: "代码",
      streamingReply: "回复内容 `<script>boom()</script>`",
    },
    "quick-ask-host-wrap"
  );
  assert.match(qaHtml, /id="quick-ask-clip-summarize-btn"/);
  assert.match(qaHtml, /id="quick-ask-clip-translate-btn"/);
  assert.match(qaHtml, /id="quick-ask-slash-menu"/);
  assert.match(qaHtml, /data-qa-tag="代码"/);
  assert.equal(qaHtml.includes("<script>1</script>"), false);
  assert.equal(qaHtml.includes("<script>boom()</script>"), false);
}
console.log("Quick Ask ranking, slash autocomplete, clipboard actions, and XSS checks passed.");

// 5. Local MCP snippets (Cursor/Claude/Codex/Antigravity), Floating Ball, Settings & Group MCP bindings
{
  const mcpStatus = {
    command: "/Applications/AgentMe.app/Contents/MacOS/agent-me",
    args: ["--agentme-mcp", "49152", "abc123"],
    stableArgs: ["--agentme-mcp"],
    clients: [
      {
        id: "c1",
        account: { providerId: "muse", uuid: "u1" },
        remaining: 900,
        scopes: { allowQuota: true, allowNotesRead: true, allowNotesWrite: false, allowGroupAsk: false },
      },
    ],
  };
  assert.match(localControls.buildMcpClientConfigSnippet(mcpStatus, "cursor"), /"--agentme-mcp"/);
  assert.match(localControls.buildMcpClientConfigSnippet(mcpStatus, "claude"), /"type": "stdio"/);
  assert.match(localControls.buildMcpClientConfigSnippet(mcpStatus, "codex"), /\[mcp_servers\.agentme\]/);
  assert.match(localControls.buildMcpClientConfigSnippet(mcpStatus, "raw"), /"49152"/);

  const fbHtml = floatingBall.renderFloatingBallHtml(true);
  assert.match(fbHtml, /id="floating-ball-orb"/);
  assert.match(fbHtml, /data-fb-action="quick-ask"/);
  assert.match(fbHtml, /data-fb-action="clip-ask"/);
  assert.match(fbHtml, /data-fb-action="hide"/);

  const grpHtml = groupModals.renderGroupModalHtml(
    {
      platform: "macos",
      providers: [],
      accounts: [],
      externalAgents: [],
      mcpClientServers: [{ id: "srv-1", name: "github", enabled: true, transport: "http", command: "", args: [], env: {}, url: "https://mcp.example.com", headers: {}, allowedTools: [], requireApprovalForWrites: true, createdAtMs: 1 }],
    },
    { kind: "group", nameDraft: "Test", selectedMembers: [] },
    "inline-modal",
    { serverIds: ["srv-1"], allowedTools: ["list_issues"] }
  );
  assert.match(grpHtml, /data-group-mcp-server-id="srv-1"[^>]*checked/);
  assert.match(grpHtml, /id="modal-group-mcp-tools-input"[^>]*value="list_issues"/);

  const setHtml = settingsModal.renderSettingsModalHtml(
    {
      platform: "macos",
      providers: [],
      accounts: [],
      settings: {},
      proxyPools: [],
      mcpClientServers: [{ id: "srv-1" }],
    },
    {
      kind: "settings",
      tab: "integrations",
      minimizeToTray: true,
      globalShortcut: "",
      autoApprove: false,
      isolateSameProxyKeepAlive: false,
      maxWarmDesktopViews: 8,
      idleReclaimMins: 20,
      silentSyncIntervalMins: 15,
      enableProtocolTransport: true,
      uiZoomPercent: 100,
      replyNotificationEnabled: true,
      replySoundEnabled: true,
      replySoundPreset: "chime",
      replySoundVolume: 80,
      replySoundCustomName: null,
      replySoundCustomDataUrl: null,
      clearReplySoundCustom: false,
      notifyOnlyWhenBackground: true,
      lowQuotaAlertThresholdPct: 10,
      autoFailoverEnabled: true,
      persistentKeepAliveEnabled: true,
    },
    "inline-modal",
    {
      uiZoomMin: 80,
      uiZoomMax: 130,
      uiZoomStep: 5,
      uiZoomPresets: [100],
      keepAliveNowBusy: false,
      keepAliveNowFeedback: "",
      renderImCard: () => "",
      mcpPendingApprovalsCount: 2,
    }
  );
  assert.match(setHtml, /id="settings-open-mcp-client-btn"/);
  assert.match(setHtml, /2 项待审批/);

  const setGeneralHtml = settingsModal.renderSettingsModalHtml(
    {
      platform: "macos",
      providers: [],
      accounts: [],
      settings: {},
      proxyPools: [],
      mcpClientServers: [],
    },
    {
      kind: "settings",
      tab: "general",
      minimizeToTray: true,
      globalShortcut: "",
      autoApprove: false,
      isolateSameProxyKeepAlive: false,
      maxWarmDesktopViews: 8,
      idleReclaimMins: 20,
      silentSyncIntervalMins: 15,
      enableProtocolTransport: true,
      uiZoomPercent: 100,
      replyNotificationEnabled: true,
      replySoundEnabled: true,
      replySoundPreset: "chime",
      replySoundVolume: 80,
      replySoundCustomName: null,
      replySoundCustomDataUrl: null,
      clearReplySoundCustom: false,
      notifyOnlyWhenBackground: true,
      lowQuotaAlertThresholdPct: 10,
      autoFailoverEnabled: true,
      persistentKeepAliveEnabled: true,
    },
    "inline-modal",
    {
      uiZoomMin: 80,
      uiZoomMax: 130,
      uiZoomStep: 5,
      uiZoomPresets: [100],
      keepAliveNowBusy: false,
      keepAliveNowFeedback: "",
      renderImCard: () => "",
      floatingBallEnabled: false,
    }
  );
  assert.match(setGeneralHtml, /启用桌面悬浮窗 \/ 贴边悬浮球（默认关闭）/);
  assert.doesNotMatch(setGeneralHtml, /id="modal-floating-ball-checkbox"[^>]*checked/);
}
console.log("Local MCP snippets, Floating Ball, Group MCP & Settings checks passed.");

// 6. Default language always falls back to zh-CN even when navigator.language is en-US
{
  const prevStorage = globalThis.localStorage;
  const prevNavDesc = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  try {
    globalThis.localStorage = { getItem: () => null, setItem: () => {} };
    Object.defineProperty(globalThis, "navigator", {
      value: { language: "en-US" },
      configurable: true,
      writable: true,
    });
    const freshI18n = await loadModule("src/i18n.ts");
    assert.equal(
      freshI18n.getLanguage(),
      "zh-CN",
      "Default language must be zh-CN when localStorage is empty even if navigator.language is en-US"
    );
  } finally {
    globalThis.localStorage = prevStorage;
    if (prevNavDesc) Object.defineProperty(globalThis, "navigator", prevNavDesc);
  }
}
console.log("Default Simplified Chinese fallback check passed.");

// 7. 100% EN dictionary coverage (0 missing Chinese t/tHtml keys, 0 duplicate keys, placeholder parity)
{
  const enSrc = fs.readFileSync("src/locales/en.ts", "utf8");
  const engEnd = enSrc.indexOf("} as const;");
  assert.ok(engEnd > 0, "src/locales/en.ts must export english object ending with } as const;");
  const engBlock = enSrc.slice(0, engEnd);
  const enMap = new Map();
  const duplicates = [];
  for (const line of engBlock.split("\n")) {
    const m = line.match(/^\s*"((?:\\.|[^"\\])*)"\s*:\s*"((?:\\.|[^"\\])*)"/);
    if (!m) continue;
    const key = JSON.parse(`"${m[1]}"`);
    const val = JSON.parse(`"${m[2]}"`);
    if (enMap.has(key)) duplicates.push(key);
    enMap.set(key, val);
  }
  assert.deepEqual(duplicates, [], `Duplicate keys found in src/locales/en.ts english: ${duplicates.join(", ")}`);

  const auditedFiles = [
    "src/views/arenaView.ts",
    "src/views/batchQueueModal.ts",
    "src/views/workspaceSwitcher.ts",
    "src/views/museGalleryModal.ts",
    "src/views/browserHud.ts",
    "src/views/chromeProfileModal.ts",
    "src/views/builtinBrowserPane.ts",
    "src/views/floatingBall.ts",
    "src/views/quickAskModal.ts",
    "src/views/mcpClientModal.ts",
    "src/views/localControls.ts",
    "src/views/settingsModal.ts",
    "src/views/extraModals.ts",
    "src/views/healthCheckModal.ts",
    "src/views/globalSearch.ts",
    "src/utils/exportFormats.ts",
  ];
  const missing = [];
  const badPlaceholders = [];
  for (const file of auditedFiles) {
    const src = fs.readFileSync(file, "utf8");
    for (const m of src.matchAll(/\bt(?:Html)?\(\s*"((?:\\.|[^"\\])*)"/g)) {
      const key = JSON.parse(`"${m[1]}"`);
      if (!/[\u4e00-\u9fff]/.test(key)) continue;
      if (!enMap.has(key)) {
        missing.push(`${file}: ${key}`);
      } else {
        const expectedPh = [...new Set(key.match(/\{\d+\}/g) ?? [])].sort();
        const actualPh = [...new Set(enMap.get(key).match(/\{\d+\}/g) ?? [])].sort();
        if (JSON.stringify(expectedPh) !== JSON.stringify(actualPh)) {
          badPlaceholders.push(`${file}: ${key} -> ${enMap.get(key)}`);
        }
      }
    }
  }
  assert.deepEqual(missing, [], `Missing EN translations:\n${missing.join("\n")}`);
  assert.deepEqual(badPlaceholders, [], `Placeholder mismatch in EN translations:\n${badPlaceholders.join("\n")}`);
}
console.log("100% EN i18n coverage, duplicate-free, and placeholder parity checks passed.");
