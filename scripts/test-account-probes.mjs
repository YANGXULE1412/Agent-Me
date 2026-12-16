// Run the embedded platform scripts against synthetic pages without making requests.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Script } from "node:vm";

function extract(path, start, end) {
  const source = readFileSync(new URL("../" + path, import.meta.url), "utf8");
  const offset = source.indexOf(start);
  assert.ok(offset >= 0, "Missing " + start);
  const from = offset + start.length;
  const to = source.indexOf(end, from);
  assert.ok(to > from, "Missing end of script in " + path);
  return source.slice(from, to);
}

const android = "src-tauri/plugins/account-session/android/src/main/java/com/yangxule1707/accountmanager/AccountWebActivity.kt";
const probes = {
  "macOS/Windows": extract("src-tauri/src/session_manager/webview_scripts.rs", 'const IDENTITY_PROBE_JS: &str = r#"', '"#;'),
  Android: extract(android, 'const val QUOTA_HOOK_INIT_SCRIPT = """', '"""') +
    extract(android, 'const val IDENTITY_PROBE_SCRIPT = QUOTA_HOOK_INIT_SCRIPT + """', '"""'),
  iOS: extract("src-tauri/plugins/account-session/ios/Sources/AccountWebViewController.swift", 'let identityProbeJs = #"""', '"""#'),
};

const media = "data:image/png;base64," + "A".repeat(120_000);
const sample = media + " support@site.test,Demo+one@host.test";
for (const [platform, source] of Object.entries(probes)) {
  const probe = new Script(source, { filename: platform + "-probe.js" });
  function read(text, hostname = "muse.ai", pathname = "/chat") {
    const storage = { length: 0, getItem: () => null };
    const location = { hostname, pathname, protocol: "https:" };
    const document = {
      body: { innerText: text }, readyState: "complete", images: [],
      querySelector: () => null, querySelectorAll: () => [], addEventListener() {},
    };
    const window = { document, location, __maamAuthCheck: { status: "ok", checkedAt: Date.now() } };
    window.top = window;
    const env = { window, self: window, document, location, URL, getComputedStyle: () => ({}),
      localStorage: storage, sessionStorage: storage };
    return JSON.parse(probe.runInNewContext(env, { timeout: 1200 }));
  }

  assert.equal(read("Demo+one@host.test").email, "demo+one@host.test", platform);
  assert.equal(read(sample).email, "demo+one@host.test", platform);
  assert.equal(read(media + " @unassigned").email, "", platform);
  assert.equal(read(media).auth, true, platform);
  assert.equal(read(sample, "muse.ai", "/login").loggedOut, true, platform);
  if (platform !== "Android") {
    assert.equal(read(sample, "accountscenter.meta.com").email, "demo+one@host.test", platform);
  }
  console.log(platform + " identity probe passed");
}

// The same chat swaps its floating avatar for a large portrait and status
// when the right rail opens. Its label can be text directly inside a button.
{
  const probe = new Script(probes["macOS/Windows"]);
  const rect = (x, top, width, height) => ({ left: x - width / 2, right: x + width / 2, top, bottom: top + height, width, height });
  const storage = { length: 0, getItem: () => null };
  const location = { hostname: "muse.ai", pathname: "/chat" };
  const window = { location, innerWidth: 882, innerHeight: 750, __maamAuthCheck: { status: "ok" } };
  const composer = { getBoundingClientRect: () => rect(441, 670, 750, 60) };
  const hooks = [];
  let portrait, modal, timer;
  const document = {
    body: { innerText: "" }, readyState: "complete", title: "(1) 聊天", images: [],
    querySelector: () => null,
    querySelectorAll: (s) => {
      if (s.startsWith("textarea,")) return [composer];
      if (s.startsWith("dialog[open]")) return modal ? [modal] : [];
      if (s.startsWith("[data-hatch-avatar-host],") || s === "img, video, canvas") return portrait ? [portrait] : [];
      return [];
    },
    addEventListener: (kind, fn) => { if (kind === "click") hooks.push(fn); },
    createTreeWalker: (group) => {
      const lines = group.lines.values();
      return { nextNode: () => lines.next().value };
    },
    createRange: () => ({
      selectNodeContents(t) { this.line = t; },
      getBoundingClientRect() { return this.line.rect; },
    }),
  };
  window.document = document;
  const read = () => JSON.parse(probe.runInNewContext({
    window, document, location, localStorage: storage, sessionStorage: storage,
    URL, getComputedStyle: () => ({}), setTimeout: fn => { timer = fn; }, clearTimeout: () => {},
  }, { timeout: 1200 })).agentName;
  function render(name, status = "", popup = false) {
    const x = status ? 701 : 441;
    const box = {
      getBoundingClientRect: () => status ? rect(x, 0, 360, 298) : rect(x, 10, 80, 83),
      closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
    };
    box.lines = [
      { data: name, parentElement: box, rect: status ? rect(x, 206, 66, 23) : rect(x, 72, 40, 14) },
      { data: status, parentElement: box, rect: rect(x + 8, 235, 50, 16) },
    ];
    portrait = {
      parentElement: box, matches: () => true, contains: () => false,
      closest: s => s.startsWith("[data-hatch-avatar-host]") ? portrait : null,
      getBoundingClientRect: () => status ? rect(x, 66, 128, 128) : rect(x, 11, 54, 54),
    };
    modal = popup ? { ...box, isConnected: true, querySelectorAll: () => [portrait] } : null;
  }
  render("云朵");
  assert.equal(read(), "云朵");
  render("山雀", "已连接");
  assert.equal(read(), "山雀");
  render("山雀", "空闲中", true);
  assert.equal(read(), "山雀");
  render("批准记录", "已连接", true);
  assert.equal(read(), "");
  render("账号姓名", "账号设置", true);
  assert.equal(read(), "");
  render("山雀");
  assert.equal(read(), "山雀");
  assert.equal(hooks.length, 1);
  hooks[0]({ target: portrait });
  render("青鸟", "空闲中", true);
  timer();
  portrait = modal = null;
  assert.equal(read(), "青鸟", "a profile opened and closed between probes still updates the name");
  delete window.__maamAgentHeader;
  for (const label of ["空闲中", "已连接", "聊天", "通话", "邀请", "批准记录"]) {
    render(label);
    assert.equal(read(), "");
  }
  portrait = null;
  document.title = "（3）聊天 — 白露";
  assert.equal(read(), "白露");
  document.title = "日程安排 — Muse";
  assert.equal(read(), "");
  console.log("Muse chat header, profile rail, short visits and title checks passed");
}
