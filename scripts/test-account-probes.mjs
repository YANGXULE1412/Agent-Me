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
const ios = "src-tauri/plugins/account-session/ios/Sources/AccountWebViewController.swift";
for (const file of [android, ios]) {
  const mobileSource = readFileSync(new URL("../" + file, import.meta.url), "utf8");
  const lists = mobileSource.split("\n").filter(line => /spec\.providerId !in setOf|let builtIns: Set<String>/.test(line));
  assert.ok(lists.length > 0 && lists.every(line => line.includes('"momo"')), "Momo must use the built-in probe on " + file);
}
const reader = readFileSync(new URL("../src-tauri/src/session_manager/agent_name.js", import.meta.url), "utf8");
const embeddedScript = name => extract("src-tauri/src/session_manager/webview_scripts.rs",
  'const ' + name + ': &str = concat!(r#"', '"#);').replace('"#, include_str!("agent_name.js"), r#"', () => reader);
const mobileInit = embeddedScript("MOBILE_MUSE_AGENT_INIT_JS");
for (const [hostname, protocol, frame, expected] of [
  ["muse.ai", "https:", false, true], ["app.muse.ai", "https:", false, true],
  ["muse.ai.invalid", "https:", false, false], ["notmuse.ai", "https:", false, false],
  ["muse.ai", "http:", false, false], ["muse.ai", "https:", true, false],
]) {
  const window = {};
  window.top = frame ? {} : window;
  new Script(mobileInit).runInNewContext({ window, location: { hostname, protocol } });
  assert.equal(typeof window.__maamReadAgentName === "function", expected);
}
const probes = {
  "macOS/Windows": embeddedScript("IDENTITY_PROBE_JS"),
  Android: mobileInit + extract(android, 'const val QUOTA_HOOK_INIT_SCRIPT = """', '"""') +
    extract(android, 'val IDENTITY_PROBE_SCRIPT = QUOTA_HOOK_INIT_SCRIPT + """', '"""'),
  iOS: mobileInit + extract(ios, 'let identityProbeJs = #"""', '"""#'),
};

// JVM CONSTANT_Utf8 caps compile-time string constants (including folded const val concatenations) at 65,535 bytes.
{
  const ktSource = readFileSync(new URL("../" + android, import.meta.url), "utf8");
  const constSizes = new Map();
  const constDeclRe = /\bconst\s+val\s+([A-Z0-9_]+)\s*=\s*([^\n]+)/g;
  for (const m of ktSource.matchAll(constDeclRe)) {
    const [, name, rhsLine] = m;
    const rhsStart = m.index + m[0].indexOf("=") + 1;
    let totalBytes = 0;
    const refMatch = rhsLine.match(/^\s*([A-Z0-9_]+)\s*\+\s*"""/);
    if (refMatch) {
      totalBytes += constSizes.get(refMatch[1]) || 0;
    }
    const tripleIdx = ktSource.indexOf('"""', rhsStart);
    const lineEnd = ktSource.indexOf("\n", rhsStart);
    if (tripleIdx >= 0 && (lineEnd < 0 || tripleIdx < lineEnd)) {
      const closeIdx = ktSource.indexOf('"""', tripleIdx + 3);
      assert.ok(closeIdx > tripleIdx, `Unclosed triple-quoted string for const val ${name}`);
      totalBytes += Buffer.byteLength(ktSource.slice(tripleIdx + 3, closeIdx), "utf8");
    } else {
      const quoteMatch = rhsLine.match(/^\s*"([^"]*)"/);
      if (quoteMatch) totalBytes += Buffer.byteLength(quoteMatch[1], "utf8");
    }
    constSizes.set(name, totalBytes);
    assert.ok(
      totalBytes < 60_000,
      `Android const val ${name} is ${totalBytes} UTF-8 bytes (>= 60000 limit; JVM CONSTANT_Utf8 max is 65535)`,
    );
  }
  assert.ok(constSizes.has("QUOTA_HOOK_INIT_SCRIPT"), "Expected QUOTA_HOOK_INIT_SCRIPT const val in AccountWebActivity.kt");
  assert.ok(!constSizes.has("IDENTITY_PROBE_SCRIPT"), "IDENTITY_PROBE_SCRIPT must not be const val (exceeds JVM 64KB UTF-8 limit)");
  let pos = 0;
  while ((pos = ktSource.indexOf('"""', pos)) !== -1) {
    const close = ktSource.indexOf('"""', pos + 3);
    assert.ok(close > pos, "Unclosed triple-quoted string in AccountWebActivity.kt");
    const literalBytes = Buffer.byteLength(ktSource.slice(pos + 3, close), "utf8");
    assert.ok(
      literalBytes < 60_000,
      `Android raw string literal at offset ${pos} is ${literalBytes} UTF-8 bytes (>= 60000 limit)`,
    );
    pos = close + 3;
  }
}

// Only a real click on the official sign-in control can hand off to the desktop browser.
{
  const init = new Script(extract("src-tauri/src/session_manager/webview_scripts.rs",
    'const MOMO_SIGNIN_INIT_JS: &str = r#"', '"#;'));
  const simulate = ({ origin = "https://hey-momo.com", trusted = true, frame = false,
    login = true, disabled = false, hidden = false } = {}) => {
    const opened = [];
    const window = {};
    window.top = frame ? {} : window;
    let click;
    const document = { hidden, addEventListener(kind, handler) { if (kind === "click") click = handler; } };
    init.runInNewContext({ window, document, location: { origin, assign: url => opened.push(url) } });
    const event = {
      isTrusted: trusted, target: { closest: selector => login &&
        selector === "main.login.signin .signin-ways button.way.google" ? { disabled } : null },
      preventDefault() { this.prevented = true; }, stopImmediatePropagation() {},
    };
    click?.(event);
    click?.(event);
    assert.equal(Boolean(event.prevented), Boolean(opened.length));
    return opened;
  };
  assert.deepEqual(simulate(), ["https://hey-momo.com/__agentme/momo-signin"]);
  for (const scenario of [{ origin: "https://hey-momo.com.example.org" }, { trusted: false },
    { hidden: true }, { frame: true }, { login: false }, { disabled: true }]) {
    assert.deepEqual(simulate(scenario), []);
  }
}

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
  // The login screen and the signed-in conversation use the same Momo URL.
  const location = { origin: "https://hey-momo.com", hostname: "hey-momo.com",
    protocol: "https:", pathname: "/app", hash: "#/chat/momo" };
  const visible = new Set();
  const document = {
    body: { innerText: "Contact friend@host.test" }, readyState: "complete",
    querySelectorAll: s => visible.has(s) ? [{ getClientRects: () => [{}] }] : [],
    addEventListener() {},
  };
  const window = { document, location };
  window.top = window;
  const readMomo = () => JSON.parse(probe.runInNewContext({
    document, location, window, self: window, getComputedStyle: () => ({}),
  }, { timeout: 1200 }));
  assert.equal(readMomo().auth, false, platform);
  assert.equal(readMomo().loggedOut, false, platform);
  visible.add("main.login.signin");
  assert.equal(readMomo().loggedOut, true, platform);
  visible.add(".thread-body form.composer textarea.field");
  assert.equal(readMomo().auth, false, platform);
  visible.delete("main.login.signin");
  const signedIn = readMomo();
  assert.equal(signedIn.auth, true, platform);
  assert.equal(signedIn.email, "", platform);
  visible.clear();
  visible.add("main.login.signin");
  assert.equal(readMomo().loggedOut, true, platform);
  assert.equal(read(sample, "muse.ai", "/login").loggedOut, true, platform);
  if (platform !== "Android") {
    assert.equal(read(sample, "accountscenter.meta.com").email, "demo+one@host.test", platform);
  }
  console.log(platform + " identity probe passed");
}

// Exercise the desktop probe's real selection, crop and cache logic. Simulate
// engines that silently encode PNG instead of WebP, including large image data.
{
  const probe = new Script(probes["macOS/Windows"]);
  const encoded = (type, size) => ("data:image/" + type + ";base64,").padEnd(size, "A");
  function capture({ hostname = "muse.ai", width = 480, height = 320, video = false,
    encode = () => encoded("webp", 800), alpha = 255, cache = {}, header = false } = {}) {
    const draws = [];
    const source = {
      tagName: video ? "VIDEO" : "IMG", currentSrc: "blob:synthetic-portrait",
      ...(video ? { readyState: 2, videoWidth: width, videoHeight: height }
        : { complete: true, naturalWidth: width, naturalHeight: height }),
      closest: () => null, getBoundingClientRect: () => ({ width: 54, height: 54 }),
    };
    const selector = header ? 'header [class*="avatar" i] img' : '[data-hatch-media-owner="avatar-layer"]';
    const document = {
      body: { innerText: "" }, readyState: "complete", images: [],
      querySelector: () => null, querySelectorAll: s => s === selector ? [source] : [],
      addEventListener() {},
      createElement: () => ({
        getContext: () => ({
          drawImage: (_source, ...rect) => draws.push(rect),
          getImageData: (_x, _y, w, h) => ({ data: new Uint8ClampedArray(w * h * 4).fill(alpha) }),
        }),
        toDataURL(type) { return encode(this.width, type); },
      }),
    };
    const location = { hostname, pathname: "/chat" };
    const window = { document, location, __maamAuthCheck: { status: "ok", checkedAt: Date.now() }, ...cache };
    window.top = window;
    const storage = { length: 0, getItem: () => null };
    const result = JSON.parse(probe.runInNewContext({
      document, window, self: window, location, localStorage: storage, sessionStorage: storage,
      URL, getComputedStyle: () => ({}),
    }, { timeout: 1200 }));
    assert.ok(result.auth);
    return { avatar: result.avatar, draws, sizes: draws.map(rect => rect[6]), window };
  }
  const portrait = capture();
  assert.deepEqual(portrait.draws, [[80, 0, 320, 320, 0, 0, 192, 192]]);
  assert.equal(portrait.avatar, encoded("webp", 800));
  assert.equal(portrait.window.__maamAvatarTier, 3);
  assert.deepEqual(capture({ hostname: "app.muse.ai", video: true, width: 140 }).sizes, [140]);
  assert.deepEqual(capture({ height: 48 }).sizes, [48]);
  assert.deepEqual(capture({ hostname: "app.hark.com" }).sizes, [72]);
  const explicitPng = capture({ encode: (_size, type) => type === "image/png" ? encoded("png", 512) : "data:," });
  assert.equal(explicitPng.avatar, encoded("png", 512));
  const png = capture({ encode: size => encoded("png", size > 96 ? 60_000 : 45_000) });
  assert.deepEqual(png.sizes, [192, 128, 96]);
  assert.equal(png.avatar.length, 45_000);
  const last = capture({ width: 128, encode: size => encoded("png", size > 72 ? 64_000 : 25_000) });
  assert.deepEqual(last.sizes, [128, 96, 72]);
  assert.equal(last.avatar.length, 25_000);
  const cache = { __maamAvatarTier: 3, __maamAvatarKey: "old", __maamAvatarData: encoded("png", 500) };
  assert.equal(capture({ cache, alpha: 0 }).avatar, cache.__maamAvatarData);
  assert.equal(capture({ cache, encode: () => encoded("png", 60_000) }).avatar, cache.__maamAvatarData);
  assert.deepEqual(capture({ cache, header: true }).sizes, []);
  assert.deepEqual(capture({ cache: { ...cache, __maamAvatarKey: "blob:synthetic-portrait" } }).sizes, []);
  console.log("Desktop Muse portrait size, PNG fallback, cache and transparency checks passed");
}

// The same chat swaps its floating avatar for a large portrait and status
// when the right rail opens. Its label can be text directly inside a button.
for (const [platform, source] of Object.entries(probes)) {
  const probe = new Script(source);
  const rect = (x, top, width, height) => ({ left: x - width / 2, right: x + width / 2, top, bottom: top + height, width, height });
  const storage = { length: 0, getItem: () => null };
  const location = { hostname: "muse.ai", pathname: "/chat", protocol: "https:" };
  const window = { location, innerWidth: 882, innerHeight: 750, __maamAuthCheck: { status: "ok" } };
  window.top = window;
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
  if (platform === "macOS/Windows") {
    assert.equal(window.__maamMuseNameChanged(), false, "idle headers need no new probe");
    portrait.parentElement.lines[0].data = "雨燕";
    assert.equal(window.__maamMuseNameChanged(), true, "a rename wakes the foreground probe");
    assert.equal(read(), "雨燕");
    assert.equal(window.__maamMuseNameChanged(), false);
    portrait.parentElement.lines[0].isConnected = false;
    assert.equal(window.__maamMuseNameChanged(), true, "a replaced avatar is checked again");
    render("云朵");
    assert.equal(read(), "云朵");
  }
  for (const text of ["Muse 正在预热", "Muse正在预热", "Muse\n正在预热", "Muse · 空闲中",
    "Muse is warming up", "动态", "Feed", "文档", "正在连接", "muse1 · (1) 聊天"]) {
    render(text);
    assert.equal(read(), "云朵", text + " cannot replace the last confirmed nickname");
  }
  render("晚星 正在预热");
  assert.equal(read(), "晚星");
  render("晨风正在预热");
  assert.equal(read(), "晨风");
  if (platform === "macOS/Windows") {
    portrait.parentElement.lines[0].data = "晨风正在连接";
    assert.equal(window.__maamMuseNameChanged(), false, "a status-only change does not wake the full probe");
  }
  render("新月 · 已连接");
  assert.equal(read(), "新月");
  render("Muse Studio");
  assert.equal(read(), "Muse Studio");
  render("动态研究室");
  assert.equal(read(), "动态研究室");
  render("朝霞", "正在预热");
  assert.equal(read(), "朝霞");
  portrait.parentElement.lines[0].rect = rect(741, 206, 66, 23);
  portrait.parentElement.lines[0].data = "青山";
  assert.equal(read(), "青山", "a profile tolerates a small offset relative to a large avatar");
  portrait.parentElement.lines[0].rect = rect(850, 206, 66, 23);
  portrait.parentElement.lines[0].data = "旁边的文字";
  assert.equal(read(), "青山", "a distant label must not overwrite a nickname");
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
  // Android also installs its download handler at document start.
  assert.equal(hooks.length, platform === "Android" ? 2 : 1);
  for (const hook of hooks) hook({ target: portrait });
  render("青鸟", "空闲中", true);
  timer();
  if (platform === "macOS/Windows") assert.equal(window.__maamMuseNameChanged(), true);
  portrait = modal = null;
  assert.equal(read(), "青鸟", "a profile opened and closed between probes still updates the name");
  window.__maamAgentName = "接口新名";
  if (platform === "macOS/Windows") assert.equal(window.__maamMuseNameChanged(), true);
  assert.equal(read(), "接口新名");
  window.__maamAgentName = "Muse 正在预热";
  assert.equal(read(), "接口新名", "a status must not displace a good API value");
  window.__maamAgentName = "";
  delete window.__maamAgentHeader;
  for (const label of ["空闲中", "已连接", "聊天", "通话", "邀请", "批准记录"]) {
    render(label);
    assert.equal(read(), "");
  }
  portrait = null;
  document.title = "（3）聊天 — 白露";
  assert.equal(read(), "白露");
  document.title = "（2）聊天 - 小星 - Muse";
  assert.equal(read(), "小星");
  document.title = "日程安排 — Muse";
  assert.equal(read(), "");
  document.title = "出行清单 - Muse";
  assert.equal(read(), "");
  console.log(platform + " Muse chat header, profile rail, short visits and title checks passed");
}

// Regression checks for Unicode escape decoding, Meta Accounts Center JSON displayName,
// pill buttons, 80px portraits, warming status, and split-view composer centering.
{
  const captureSrc = extract(
    "src-tauri/src/session_manager/webview_scripts.rs",
    'pub(super) const LOGIN_CAPTURE_INIT_JS: &str = r#"',
    '"#;',
  );
  const probe = new Script(probes["macOS/Windows"]);
  const rect = (x, top, width, height) => ({
    left: x - width / 2, right: x + width / 2, top, bottom: top + height, width, height,
  });

  // 1. LOGIN_CAPTURE_INIT_JS decodes \uXXXX escapes in RSC/API text payloads
  let seenFetch = null;
  const fakeWindow = {
    location: { protocol: "https:", hostname: "muse.ai", pathname: "/chat" },
    __maamAuthCheck: { status: "ok" },
    addEventListener() {},
    document: {
      documentElement: { dataset: {} },
      addEventListener() {},
      querySelectorAll: () => [],
      getElementById: () => null,
    },
    fetch: async () => ({
      ok: true,
      status: 200,
      headers: { get: () => "text/x-component" },
      clone() { return this; },
      async text() {
        return '1:{"userId":"u1","displayName":"\\u5f20\\u4e09","hatchName":"\\u9752\\u9e1f"}';
      },
    }),
  };
  fakeWindow.top = fakeWindow;
  fakeWindow.window = fakeWindow;
  const captureEnv = {
    window: fakeWindow,
    self: fakeWindow,
    document: fakeWindow.document,
    location: fakeWindow.location,
    URL,
    Date,
    setTimeout: () => 0,
    clearTimeout: () => {},
  };
  new Script(captureSrc).runInNewContext(captureEnv, { timeout: 1200 });
  await fakeWindow.fetch("https://muse.ai/api/profile");
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(fakeWindow.__maamApiName, "张三");
  assert.equal(fakeWindow.__maamAgentName, "青鸟");

  // 2. __next_f decodes \uXXXX escapes too (with LOGIN_CAPTURE_INIT_JS + IDENTITY_PROBE_JS)
  {
    const storage = { length: 0, getItem: () => null };
    const location = { protocol: "https:", hostname: "muse.ai", pathname: "/chat" };
    const document = {
      body: { innerText: "" }, readyState: "complete", title: "(1) 聊天", images: [],
      documentElement: { dataset: {} },
      querySelector: () => null, querySelectorAll: () => [], addEventListener() {}, getElementById: () => null,
    };
    const window = {
      location, document, innerWidth: 900, innerHeight: 750,
      __maamAuthCheck: { status: "ok" },
      addEventListener() {},
      __next_f: [[1, '1:{"hatchName":"\\u661f\\u8fb0","viewer":{"displayName":"\\u674e\\u56db","email":"star@test.example"}}']],
    };
    window.top = window;
    window.window = window;
    const env = {
      window, self: window, document, location, localStorage: storage, sessionStorage: storage,
      URL, Date, getComputedStyle: () => ({}), setTimeout: () => 0, clearTimeout: () => {},
    };
    new Script(captureSrc).runInNewContext(env, { timeout: 1200 });
    const res = JSON.parse(probe.runInNewContext(env, { timeout: 1200 }));
    assert.equal(res.agentName, "星辰");
    assert.equal(res.displayName, "李四");
    assert.equal(res.email, "star@test.example");
  }

  // 3. accountscenter.meta.com extracts valid displayName and ignores UI chrome labels
  {
    const runMeta = (jsonText) => {
      const storage = { length: 0, getItem: () => null };
      const location = { hostname: "accountscenter.meta.com", pathname: "/personal_info/contact_points/" };
      const scriptNode = { textContent: jsonText };
      const document = {
        body: { innerText: "user@meta.example" }, readyState: "complete", title: "Accounts Center", images: [],
        querySelector: () => null,
        querySelectorAll: (s) => (s.includes("application/json") ? [scriptNode] : []),
        addEventListener() {},
      };
      const window = { location, document };
      return JSON.parse(probe.runInNewContext({
        window, document, location, localStorage: storage, sessionStorage: storage,
        URL, getComputedStyle: () => ({}), setTimeout: () => 0, clearTimeout: () => {},
      }, { timeout: 1200 }));
    };
    assert.equal(
      runMeta('{"viewer":{"full_name":"Accounts Center","display_name":"Alice Chen"}}').displayName,
      "Alice Chen",
    );
    assert.equal(
      runMeta('{"viewer":{"full_name":"\\u9690\\u79c1\\u653f\\u7b56"}}').displayName,
      "",
    );
  }

  // 4. Muse py-2 pill button, 80px portrait + 预热中, and split-view composerCenterX
  {
    const storage = { length: 0, getItem: () => null };
    const location = { hostname: "muse.ai", pathname: "/chat" };
    // Split view width 1400; composer shifted right (center X = 1000)
    const composer = { getBoundingClientRect: () => rect(1000, 670, 560, 60) };
    let activePortrait = null;
    let activeBox = null;
    const document = {
      body: { innerText: "" }, readyState: "complete", title: "(1) 聊天", images: [],
      querySelector: () => null,
      querySelectorAll: (s) => {
        if (s.startsWith("textarea,")) return [composer];
        if (s.startsWith("[data-hatch-avatar-host],") || s === "img, video, canvas") {
          return activePortrait ? [activePortrait] : [];
        }
        return [];
      },
      addEventListener() {},
      createTreeWalker: (group) => {
        const lines = group.lines.values();
        return { nextNode: () => lines.next().value };
      },
      createRange: () => ({
        selectNodeContents(t) { this.line = t; },
        getBoundingClientRect() { return this.line.rect; },
      }),
    };
    const window = { location, document, innerWidth: 1400, innerHeight: 800, __maamAuthCheck: { status: "ok" } };
    const evalAgent = () => JSON.parse(probe.runInNewContext({
      window, document, location, localStorage: storage, sessionStorage: storage,
      URL, getComputedStyle: () => ({}), setTimeout: () => 0, clearTimeout: () => {},
    }, { timeout: 1200 })).agentName;

    // 4a. py-2 pill button around top avatar centered at composerCenterX (1000), not window center (700)
    delete window.__maamAgentHeader;
    activeBox = {
      getBoundingClientRect: () => rect(1000, 12, 100, 80),
      closest: () => null, matches: (s) => s.includes("header"), contains: () => true, querySelectorAll: () => [],
    };
    const pillBtn = {
      parentElement: activeBox,
      getBoundingClientRect: () => rect(1000, 68, 72, 34), // height 34 <= line(16) + 20, > +10
      innerText: "海螺",
      closest: () => null,
      matches: () => false,
      contains: () => false,
    };
    activeBox.lines = [
      { data: "海", parentElement: pillBtn, rect: rect(990, 74, 16, 16) },
      { data: "螺", parentElement: pillBtn, rect: rect(1010, 74, 16, 16) },
    ];
    activePortrait = {
      parentElement: activeBox,
      matches: () => false,
      contains: () => false,
      closest: (s) => (s.includes("header") ? activeBox : s.includes("button") ? pillBtn : null),
      getBoundingClientRect: () => rect(1000, 14, 48, 48),
    };
    assert.equal(evalAgent(), "海螺");

    // 4b. 80px (w-20 h-20) portrait below top bar (top = 110) with "预热中" status
    delete window.__maamAgentHeader;
    activeBox = {
      getBoundingClientRect: () => rect(1160, 80, 320, 260),
      closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
    };
    activeBox.lines = [
      { data: "织梦", parentElement: activeBox, rect: rect(1160, 208, 60, 22) },
      { data: "· 预热中", parentElement: activeBox, rect: rect(1160, 240, 68, 16) },
    ];
    activePortrait = {
      parentElement: activeBox, matches: () => true, contains: () => false,
      closest: () => null,
      getBoundingClientRect: () => rect(1160, 110, 80, 80),
    };
    assert.equal(evalAgent(), "织梦");

    // 4c. Top-bar 80x80 portrait (outside aside/modal) returns name without status line;
    // aside 80x80 portrait without status line returns "", and with status line returns name.
    delete window.__maamAgentHeader;
    activeBox = {
      getBoundingClientRect: () => rect(1000, 12, 220, 130),
      closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
    };
    activeBox.lines = [{ data: "晨风", parentElement: activeBox, rect: rect(1000, 98, 60, 20) }];
    activePortrait = {
      parentElement: activeBox, matches: () => true, contains: () => false,
      closest: () => null,
      getBoundingClientRect: () => rect(1000, 14, 80, 80),
    };
    assert.equal(evalAgent(), "晨风");

    delete window.__maamAgentHeader;
    const asideEl = { matches: () => true, getBoundingClientRect: () => rect(1260, 200, 320, 420) };
    activeBox = {
      getBoundingClientRect: () => rect(1260, 240, 260, 140),
      closest: (s) => (s.includes("aside") || s.includes("complementary") ? asideEl : null),
      matches: () => false,
      contains: () => true,
      querySelectorAll: () => [],
    };
    activeBox.lines = [{ data: "晨风", parentElement: activeBox, rect: rect(1260, 340, 60, 20) }];
    activePortrait = {
      parentElement: activeBox, matches: () => true, contains: () => false,
      closest: (s) => (s.includes("aside") || s.includes("complementary") ? asideEl : null),
      getBoundingClientRect: () => rect(1260, 250, 80, 80),
    };
    assert.equal(evalAgent(), "");
    activeBox.lines = [
      { data: "晨风", parentElement: activeBox, rect: rect(1260, 340, 60, 20) },
      { data: "· 预热中", parentElement: activeBox, rect: rect(1260, 366, 68, 16) },
    ];
    assert.equal(evalAgent(), "晨风");
  }

  // 5. Reject GraphQL AccountsCenterQuery in Meta JSON across desktop, Android, and iOS probes
  for (const platform of ["macOS/Windows", "Android", "iOS"]) {
    const pScript = new Script(probes[platform]);
    const runMetaPlatform = (jsonText) => {
      const storage = { length: 0, getItem: () => null };
      const location = { protocol: "https:", hostname: "accountscenter.meta.com", pathname: "/personal_info" };
      const scriptNode = { textContent: jsonText };
      const document = {
        body: { innerText: "user@meta.example" },
        readyState: "complete",
        title: "Accounts Center",
        images: [],
        querySelector: () => null,
        querySelectorAll: (s) => (s.includes("application/json") ? [scriptNode] : []),
        addEventListener() {},
      };
      const window = { location, document, __maamAuthCheck: { status: "ok" } };
      return JSON.parse(pScript.runInNewContext({
        window, document, location, localStorage: storage, sessionStorage: storage,
        URL, getComputedStyle: () => ({}), setTimeout: () => 0, clearTimeout: () => {},
      }, { timeout: 1200 }));
    };
    const metaQueryRes = runMetaPlatform(
      '{"data":{"viewer":{"full_name":"AccountsCenterQuery","displayName":"Alice Chen"}}}'
    );
    assert.notEqual(metaQueryRes.displayName, "AccountsCenterQuery", `${platform}: must reject AccountsCenterQuery`);
    assert.equal(metaQueryRes.displayName, "Alice Chen", `${platform}: must extract Alice Chen`);
  }

  // 6. Synthetic parity checks for Android & iOS probes (custom provider, chatgpt.com, \uXXXX, agentName, composer email guard)
  for (const platform of ["Android", "iOS"]) {
    const pScript = new Script(probes[platform]);
    const runMobile = ({ hostname, pathname = "/chat", custom = false, customHost = "", bodyText = "", withComposer = true, agentName = "", emailAttr = "", mailtoHref = "", authCheck = { status: "ok" } }) => {
      const storage = { length: 0, getItem: () => null };
      const location = { protocol: "https:", hostname, pathname };
      const composer = { disabled: false, readOnly: false, getBoundingClientRect: () => rect(500, 600, 320, 48) };
      const emailEls = [];
      if (emailAttr) emailEls.push({ getAttribute: (k) => (k === "data-email" ? emailAttr : null) });
      if (mailtoHref) emailEls.push({ getAttribute: (k) => (k === "href" ? mailtoHref : null) });
      const document = {
        body: { innerText: bodyText },
        readyState: "complete",
        title: "Chat",
        images: [],
        activeElement: null,
        querySelector: () => emailEls[0] || null,
        querySelectorAll: (s) => {
          if (s.startsWith("textarea,") && withComposer) return [composer];
          if (s.includes("[data-email]") && emailEls.length > 0) return emailEls;
          return [];
        },
        addEventListener() {},
      };
      const window = {
        location,
        document,
        innerWidth: 900,
        innerHeight: 800,
        __maamIsCustom: custom,
        __maamCustomHost: customHost,
        __maamAgentName: agentName,
        __maamAuthCheck: authCheck,
      };
      window.top = window;
      return JSON.parse(pScript.runInNewContext({
        window, document, location, localStorage: storage, sessionStorage: storage,
        URL, getComputedStyle: () => ({}), setTimeout: () => 0, clearTimeout: () => {},
      }, { timeout: 1200 }));
    };

    const customOk = runMobile({
      hostname: "chat.custom.example",
      custom: true,
      customHost: "chat.custom.example",
      bodyText: "hello@chat-bubble.example",
      withComposer: true,
      agentName: "\\u9752\\u9e1f",
      emailAttr: "owner@company.example",
    });
    assert.equal(customOk.loggedOut, false, `${platform}: custom provider with composer stays logged in`);
    assert.equal(customOk.agentName, "青鸟", `${platform}: decodes \\uXXXX agentName`);
    assert.equal(customOk.email, "owner@company.example", `${platform}: uses data-email when composer hides body emails`);
    for (const label of ["Muse正在预热", "Muse 正在预热", "Muse is warming up", "动态", "Feed"]) {
      assert.equal(runMobile({ hostname: "muse.ai", agentName: label }).agentName, "", platform + ": " + label);
    }

    const bubbleOnly = runMobile({
      hostname: "chatgpt.com",
      bodyText: "mention someone@bubble.example inside chat",
      withComposer: true,
    });
    assert.equal(bubbleOnly.loggedOut, false, `${platform}: chatgpt.com with composer stays authenticated`);
    assert.equal(bubbleOnly.email, "", `${platform}: ignores chat-bubble email while composer is visible`);

    const accountPageEmail = runMobile({
      hostname: "chatgpt.com",
      pathname: "/#settings",
      bodyText: "Signed in as user@real.example",
      withComposer: false,
    });
    assert.equal(accountPageEmail.email, "user@real.example", `${platform}: extracts body email without composer`);

    const customErrorPage = runMobile({
      hostname: "chat.custom.example",
      custom: true,
      customHost: "chat.custom.example",
      bodyText: "503 Service Temporarily Unavailable",
      withComposer: false,
      authCheck: null,
    });
    assert.equal(customErrorPage.auth, false, `${platform}: custom provider error page without composer or auth signal must not mark auth=true`);

    const chatgptErrorPage = runMobile({
      hostname: "chatgpt.com",
      bodyText: "502 Bad Gateway",
      withComposer: false,
      authCheck: null,
    });
    assert.equal(chatgptErrorPage.auth, false, `${platform}: chatgpt.com error page without composer or auth signal must not mark auth=true`);

    const settingsSupportError = runMobile({
      hostname: "chat.custom.example",
      pathname: "/settings",
      custom: true,
      customHost: "chat.custom.example",
      bodyText: "503 Service Temporarily Unavailable",
      withComposer: false,
      mailtoHref: "mailto:support@company.com",
      authCheck: null,
    });
    assert.equal(settingsSupportError.auth, false, `${platform}: /settings error page with mailto:support@ must not mark auth=true`);
  }
  console.log("Unicode escapes, Meta JSON displayName, pill button, 80px portrait, split-view & mobile parity checks passed");
}

// Regression checks for Windows WebView2 & cross-platform Muse name detection fixes:
// 1. Suspended WebView2 checkVisibility(false) & iOS 16+ missing checkVisibility hidden dialog
// 2. Wide viewport left-aligned header/<nav>, [role="button"] & sibling right-of-avatar label, split-view top<=320
// 3. Chromium flex sibling protection in stackedName & joined Chinese status suffix stripping in splitStatus
// 4. __maamMuseNameChanged wakeup across blockedPage, open dialog, and late anchor mount
// 5. Chromium Lexical/React hasChatComposer ([contenteditable="plaintext-only"], "", [role="textbox"]) + visibility
// 6. recordAgentName unicode unescaping & noise guard across desktop, Android, and iOS
{
  const rect = (x, top, width, height) => ({
    left: x - width / 2, right: x + width / 2, top, bottom: top + height, width, height,
  });
  const boxRect = (left, top, width, height) => ({
    left, right: left + width, top, bottom: top + height, width, height,
  });

  // 1 & 2 & 3 & 5 across desktop, Android, and iOS
  for (const [platform, source] of Object.entries(probes)) {
    const probe = new Script(source, { filename: platform + "-win-regressions.js" });
    const runProbe = ({
      innerWidth = 1440,
      innerHeight = 900,
      pathname = "/chat",
      title = "(1) 聊天",
      composers = [{ getBoundingClientRect: () => rect(innerWidth / 2, 780, 700, 56) }],
      dialogs = [],
      anchors = [],
      media = [],
      names = [],
      querySelectorFn = null,
      styles = new WeakMap(),
      agentName = "",
    }) => {
      const storage = { length: 0, getItem: () => null };
      const location = { hostname: "muse.ai", pathname, protocol: "https:" };
      const document = {
        body: { innerText: "" },
        readyState: "complete",
        title,
        images: [],
        querySelector: querySelectorFn || (() => anchors[0] || null),
        querySelectorAll: (s) => {
          if (s.startsWith("textarea,")) return composers;
          if (s.startsWith("dialog[open]")) return dialogs;
          if (s.startsWith("[data-testid*=\"hatch-name\"")) return names;
          if (s === "img, video, canvas") return media;
          if (s.startsWith("[data-hatch-avatar-host],")) return [...anchors, ...media];
          return [];
        },
        addEventListener() {},
        createTreeWalker: (group) => {
          const lines = (group.lines || []).values();
          return { nextNode: () => lines.next().value };
        },
        createRange: () => ({
          selectNodeContents(t) { this.line = t; },
          getBoundingClientRect() { return this.line.rect; },
        }),
      };
      const window = {
        location,
        document,
        innerWidth,
        innerHeight,
        __maamAuthCheck: { status: "ok" },
        __maamAgentName: agentName,
      };
      window.top = window;
      const getComputedStyle = (el) => styles.get(el) || { display: "block", visibility: "visible", opacity: "1" };
      window.getComputedStyle = getComputedStyle;
      const res = JSON.parse(probe.runInNewContext({
        window, self: window, document, location, localStorage: storage, sessionStorage: storage,
        URL, getComputedStyle, setTimeout: () => 0, clearTimeout: () => {},
      }, { timeout: 1200 }));
      return { res, window, location };
    };

    // 1a. Suspended Windows WebView2: checkVisibility returns false (content-visibility: auto), still detects name
    {
      const styles = new WeakMap();
      const box = {
        getBoundingClientRect: () => rect(720, 10, 80, 82),
        closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
      };
      box.lines = [{ data: "白鹤", parentElement: box, rect: rect(720, 72, 40, 16) }];
      const avatar = {
        parentElement: box,
        isConnected: true,
        checkVisibility: () => false,
        matches: () => true,
        contains: () => false,
        closest: () => null,
        getBoundingClientRect: () => rect(720, 12, 48, 48),
      };
      const { res } = runProbe({ anchors: [avatar], styles });
      assert.equal(res.agentName, "白鹤", `${platform}: suspended WebView2 checkVisibility=false must still read name`);
    }

    // 1b. iOS 16-17.3 WebKit: checkVisibility is undefined; hidden pre-mounted [role="dialog"] must NOT block detection
    {
      const styles = new WeakMap();
      const hiddenParent = { nodeType: 1, parentElement: null };
      styles.set(hiddenParent, { display: "block", visibility: "hidden", opacity: "1" });
      const preMountedDialog = {
        nodeType: 1,
        isConnected: true,
        parentElement: hiddenParent,
        getBoundingClientRect: () => boxRect(100, 100, 400, 400),
        querySelectorAll: () => [],
      };
      const opacityZeroDialog = {
        nodeType: 1,
        isConnected: true,
        parentElement: null,
        getBoundingClientRect: () => boxRect(100, 100, 400, 400),
        querySelectorAll: () => [],
      };
      styles.set(opacityZeroDialog, { display: "block", visibility: "visible", opacity: "0" });
      const box = {
        getBoundingClientRect: () => rect(720, 10, 80, 82),
        closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
      };
      box.lines = [{ data: "松风", parentElement: box, rect: rect(720, 72, 40, 16) }];
      const avatar = {
        parentElement: box, matches: () => true, contains: () => false, closest: () => null,
        getBoundingClientRect: () => rect(720, 12, 48, 48),
      };
      const { res } = runProbe({ dialogs: [preMountedDialog, opacityZeroDialog], anchors: [avatar], styles });
      assert.equal(res.agentName, "松风", `${platform}: hidden pre-mounted dialog without checkVisibility must be ignored`);
    }

    // 2a. Wide Windows viewport (1440px): left-aligned avatar inside <nav> + [role="button"] chip
    {
      const nav = { tagName: "NAV", getBoundingClientRect: () => boxRect(0, 0, 1440, 64), closest: (s) => (s.includes("nav") ? nav : null), matches: (s) => s.includes("nav"), contains: () => true, querySelectorAll: () => [] };
      const labelNode = {
        tagName: "SPAN",
        innerText: "凌波",
        parentElement: null,
        children: [],
        contains: () => false,
        closest: (s) => (s.includes('[role="button"]') ? chip : s.includes("nav") ? nav : null),
        getBoundingClientRect: () => boxRect(82, 20, 64, 24),
      };
      const chip = {
        tagName: "DIV",
        parentElement: nav,
        textContent: "凌波",
        getBoundingClientRect: () => boxRect(24, 10, 140, 44),
        closest: (s) => (s.includes('[role="button"]') ? chip : s.includes("nav") ? nav : null),
        matches: (s) => s.includes('[role="button"]'),
        contains: (n) => n === labelNode || n === avatar,
        querySelectorAll: (s) => (s.includes("span") ? [labelNode] : []),
      };
      labelNode.parentElement = chip;
      const avatar = {
        tagName: "IMG",
        parentElement: chip,
        matches: () => false,
        contains: () => false,
        closest: (s) => (s.includes("nav") || s.includes("header") ? nav : s.includes('[role="button"]') ? chip : null),
        getBoundingClientRect: () => boxRect(32, 12, 40, 40),
      };
      const { res } = runProbe({ innerWidth: 1440, media: [avatar] });
      assert.equal(res.agentName, "凌波", `${platform}: left-aligned <nav> [role="button"] chip on 1440px viewport`);
    }

    // 2b. Wide Windows viewport (1280px): left-aligned avatar in <header> + sibling horizontal right-of-avatar label (no shared <button>)
    {
      const headerEl = {
        tagName: "HEADER",
        getBoundingClientRect: () => boxRect(0, 0, 1280, 64),
        closest: (s) => (s.includes("header") ? headerEl : null),
        matches: (s) => s.includes("header"),
        contains: () => true,
      };
      const leftGroup = {
        tagName: "DIV",
        parentElement: headerEl,
        getBoundingClientRect: () => boxRect(16, 8, 320, 48),
        closest: (s) => (s.includes("header") ? headerEl : null),
        matches: () => false,
        contains: () => true,
      };
      const nameNode = {
        tagName: "H2",
        innerText: "沧海",
        parentElement: leftGroup,
        children: [],
        contains: () => false,
        closest: (s) => (s.includes("header") ? headerEl : null),
        getBoundingClientRect: () => boxRect(78, 20, 180, 24), // sr.left - r.right = 78 - 64 = 14 <= 64
      };
      const farNode = {
        tagName: "SPAN",
        innerText: "远处标题",
        parentElement: headerEl,
        children: [],
        contains: () => false,
        closest: (s) => (s.includes("header") ? headerEl : null),
        getBoundingClientRect: () => boxRect(240, 20, 90, 24), // sr.left - r.right = 176 > 64
      };
      leftGroup.querySelectorAll = (s) => (s.includes("h2") ? [nameNode] : []);
      headerEl.querySelectorAll = (s) => (s.includes("h2") ? [nameNode, farNode] : []);
      const avatar = {
        tagName: "IMG",
        parentElement: leftGroup,
        matches: () => false,
        contains: () => false,
        closest: (s) => (s.includes("header") ? headerEl : null),
        getBoundingClientRect: () => boxRect(24, 12, 40, 40), // right = 64
      };
      const { res } = runProbe({ innerWidth: 1280, media: [avatar] });
      assert.equal(res.agentName, "沧海", `${platform}: sibling right-of-avatar label in <header> without shared <button>`);

      // Verify far label alone (> 64px right) does NOT match
      leftGroup.querySelectorAll = () => [];
      headerEl.querySelectorAll = (s) => (s.includes("span") ? [farNode] : []);
      const farRes = runProbe({ innerWidth: 1280, media: [avatar] });
      assert.equal(farRes.res.agentName, "", `${platform}: distant label (>64px right) must not match`);
    }

    // 2c. Strict ignore exclusion: chat message avatar must NEVER match even if near top of viewport
    {
      const msgBox = {
        tagName: "ARTICLE",
        getBoundingClientRect: () => boxRect(16, 16, 400, 64),
        closest: (s) => (s.includes("article") || s.includes("header") ? msgBox : null),
        matches: () => false,
        contains: () => true,
        querySelectorAll: () => [{
          tagName: "SPAN", innerText: "路人甲", children: [], contains: () => false,
          closest: (s) => (s.includes("article") ? msgBox : null),
          getBoundingClientRect: () => boxRect(76, 24, 80, 24),
        }],
      };
      const msgAvatar = {
        tagName: "IMG",
        parentElement: msgBox,
        matches: () => false,
        contains: () => false,
        closest: (s) => (s.includes("article") || s.includes("header") ? msgBox : null),
        getBoundingClientRect: () => boxRect(24, 20, 40, 40),
      };
      const { res } = runProbe({ innerWidth: 1280, media: [msgAvatar] });
      assert.equal(res.agentName, "", `${platform}: chat message avatar inside article must never match`);
    }

    // 2d. Right-rail plain-<div> split-view profile portrait at top = 240 (between 160 and 320)
    {
      const box = {
        getBoundingClientRect: () => rect(1160, 180, 320, 260),
        closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
      };
      const avatar = {
        parentElement: box, matches: () => false, contains: () => false, closest: () => null,
        getBoundingClientRect: () => rect(1160, 240, 96, 96),
      };
      box.lines = [{ data: "云帆", parentElement: box, rect: rect(1160, 356, 56, 22) }];
      assert.equal(runProbe({ innerWidth: 1440, media: [avatar] }).res.agentName, "", `${platform}: split-view portrait at top=240 without status must return empty`);
      box.lines = [
        { data: "云帆", parentElement: box, rect: rect(1160, 356, 56, 22) },
        { data: "空闲中", parentElement: box, rect: rect(1160, 386, 52, 16) },
      ];
      assert.equal(runProbe({ innerWidth: 1440, media: [avatar] }).res.agentName, "云帆", `${platform}: split-view portrait at top=240 with status returns name`);
    }

    // 2e. [data-testid*="hatch-name"] inside <nav> passes with allowNav = true
    {
      const nav = { tagName: "NAV" };
      const nameEl = {
        innerText: "扶摇",
        closest: (s) => (s === "nav" ? nav : null),
        getBoundingClientRect: () => boxRect(80, 18, 60, 24),
      };
      assert.equal(runProbe({ names: [nameEl] }).res.agentName, "扶摇", `${platform}: hatch-name inside <nav> must be detected`);
    }

    // 2f. Explicit [data-hatch-avatar-host] companion anchor takes precedence over earlier unmarked <nav> owner avatar
    {
      const navEl = {
        tagName: "NAV",
        getBoundingClientRect: () => boxRect(0, 0, 120, 96),
        closest: (s) => (s.includes("nav") ? navEl : null),
        matches: (s) => s.includes("nav"),
        contains: () => true,
        querySelectorAll: () => [],
      };
      navEl.lines = [{ data: "张伟", parentElement: navEl, rect: rect(44, 68, 36, 16) }];
      const ownerNavAvatar = {
        tagName: "IMG",
        parentElement: navEl,
        matches: () => false,
        contains: () => false,
        closest: (s) => (s.includes("nav") || s.includes("header") ? navEl : null),
        getBoundingClientRect: () => rect(44, 14, 44, 44),
      };
      const companionBox = {
        tagName: "HEADER",
        getBoundingClientRect: () => rect(720, 10, 120, 86),
        closest: (s) => (s.includes("header") ? companionBox : null),
        matches: (s) => s.includes("header"),
        contains: () => true,
        querySelectorAll: () => [],
      };
      companionBox.lines = [{ data: "星澜", parentElement: companionBox, rect: rect(720, 72, 40, 16) }];
      const companionAnchor = {
        tagName: "DIV",
        parentElement: companionBox,
        matches: (s) => s.includes("[data-hatch-avatar-host]"),
        contains: () => false,
        closest: (s) => (s.includes("[data-hatch-avatar-host]") ? companionAnchor : s.includes("header") ? companionBox : null),
        getBoundingClientRect: () => rect(720, 12, 48, 48),
      };
      // Place ownerNavAvatar BEFORE companionAnchor in document order inside querySelectorAll(anchors + ', ' + media)
      const { res } = runProbe({
        innerWidth: 1440,
        anchors: [ownerNavAvatar, companionAnchor],
        media: [],
      });
      assert.equal(res.agentName, "星澜", `${platform}: explicit hatch anchor must win over earlier unmarked <nav> owner avatar`);
    }

    // 3a. Chromium flex sibling protection in stackedName (multiple element children / button child / wide row)
    {
      const box = {
        getBoundingClientRect: () => rect(720, 10, 260, 92),
        closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
      };
      const flexRow = {
        parentElement: box,
        innerText: "云朵空闲中",
        children: [
          { tagName: "SPAN", textContent: "云朵" },
          { tagName: "SPAN", textContent: "空闲中" },
        ],
        closest: () => null, matches: () => false, contains: () => false,
        getBoundingClientRect: () => rect(720, 72, 110, 20),
      };
      const nameSpan = {
        parentElement: flexRow,
        innerText: "云朵",
        children: [],
        closest: () => null, matches: () => false, contains: () => false,
        getBoundingClientRect: () => rect(700, 72, 36, 18),
      };
      box.lines = [{ data: "云朵", parentElement: nameSpan, rect: rect(700, 72, 36, 18) }];
      const avatar = {
        parentElement: box, matches: () => true, contains: () => false, closest: () => null,
        getBoundingClientRect: () => rect(720, 12, 48, 48),
      };
      assert.equal(runProbe({ anchors: [avatar] }).res.agentName, "云朵", `${platform}: flex sibling status span must not merge into name`);

      // Flex row with sibling button child
      const btnRow = {
        parentElement: box,
        innerText: "星月编辑",
        children: [
          { tagName: "SPAN", textContent: "星月" },
          { tagName: "BUTTON", textContent: "编辑" },
        ],
        querySelector: (s) => (s.includes("button") ? { tagName: "BUTTON" } : null),
        closest: () => null, matches: () => false, contains: () => false,
        getBoundingClientRect: () => rect(720, 72, 80, 20),
      };
      const btnNameSpan = {
        parentElement: btnRow,
        innerText: "星月",
        children: [],
        closest: () => null, matches: () => false, contains: () => false,
        getBoundingClientRect: () => rect(704, 72, 36, 18),
      };
      box.lines = [{ data: "星月", parentElement: btnNameSpan, rect: rect(704, 72, 36, 18) }];
      assert.equal(runProbe({ anchors: [avatar] }).res.agentName, "星月", `${platform}: sibling button child must stop stackedName climb`);
    }

    // 3b. splitStatus joined Chinese status suffixes
    {
      const box = {
        getBoundingClientRect: () => rect(720, 10, 180, 88),
        closest: () => null, matches: () => false, contains: () => true, querySelectorAll: () => [],
      };
      const avatar = {
        parentElement: box, matches: () => true, contains: () => false, closest: () => null,
        getBoundingClientRect: () => rect(720, 12, 48, 48),
      };
      for (const suffix of ["空闲中", "已连接", "已断开", "预热中", "连接中", "重连中", "休眠中", "已休眠", "工作中", "思考中"]) {
        box.lines = [{ data: "星河" + suffix, parentElement: box, rect: rect(720, 72, 84, 18) }];
        assert.equal(runProbe({ anchors: [avatar] }).res.agentName, "星河", `${platform}: strips joined suffix ${suffix}`);
      }
      box.lines = [{ data: "Muse空闲中", parentElement: box, rect: rect(720, 72, 84, 18) }];
      assert.equal(runProbe({ anchors: [avatar] }).res.agentName, "", `${platform}: Muse空闲中 must return empty`);
      assert.equal(runProbe({ agentName: "星河空闲中" }).res.agentName, "", `${platform}: composite API value 星河空闲中 rejected`);
    }

    // 5. Chromium hasChatComposer: plaintext-only, empty contenteditable, [role="textbox"] + visibility check
    {
      const styles = new WeakMap();
      const hiddenComposer = {
        tagName: "DIV",
        getBoundingClientRect: () => rect(720, 780, 600, 48),
      };
      styles.set(hiddenComposer, { display: "none", visibility: "visible", opacity: "1" });
      const inputTextbox = {
        tagName: "INPUT",
        getAttribute: (k) => (k === "role" ? "textbox" : null),
        getBoundingClientRect: () => rect(720, 400, 320, 36),
      };
      assert.equal(
        runProbe({ title: "聊天 — 清泉", composers: [hiddenComposer, inputTextbox], styles }).res.agentName,
        "",
        `${platform}: hidden composer or <input role="textbox"> must not set hasChatComposer`,
      );

      for (const desc of ["plaintext-only", "empty-contenteditable", "role-textbox"]) {
        const lexicalComposer = {
          tagName: "DIV",
          getAttribute: (k) => (desc === "role-textbox" && k === "role" ? "textbox" : null),
          getBoundingClientRect: () => rect(720, 780, 520, 18), // height 18 >= 16, < 21
        };
        assert.equal(
          runProbe({ title: "聊天 — 清泉", composers: [lexicalComposer] }).res.agentName,
          "清泉",
          `${platform}: ${desc} composer enables title fallback`,
        );
      }
    }
  }

  // 4. Desktop __maamMuseNameChanged wakeup across blockedPage, open dialog, and late anchor mount
  {
    const desktopProbe = new Script(probes["macOS/Windows"]);
    const storage = { length: 0, getItem: () => null };
    const location = { hostname: "muse.ai", pathname: "/settings", protocol: "https:" };
    let openDialog = null;
    let mountedAnchor = null;
    const composer = { getBoundingClientRect: () => rect(500, 700, 600, 48) };
    const document = {
      body: { innerText: "" },
      readyState: "complete",
      title: "(1) 聊天",
      images: [],
      querySelector: () => mountedAnchor,
      querySelectorAll: (s) => {
        if (s.startsWith("textarea,")) return [composer];
        if (s.startsWith("dialog[open]")) return openDialog ? [openDialog] : [];
        return [];
      },
      addEventListener() {},
    };
    const window = {
      location, document, innerWidth: 1200, innerHeight: 800,
      __maamAuthCheck: { status: "ok" },
    };
    window.top = window;
    const runDesktop = () => JSON.parse(desktopProbe.runInNewContext({
      window, self: window, document, location, localStorage: storage, sessionStorage: storage,
      URL, getComputedStyle: () => ({ display: "block", visibility: "visible", opacity: "1" }),
      setTimeout: () => 0, clearTimeout: () => {},
    }, { timeout: 1200 }));

    // 4a. blockedPage (/settings) installs __maamMuseNameChanged before early return
    const res4a = runDesktop();
    assert.equal(res4a.auth, true);
    assert.equal(res4a.agentName, "");
    assert.equal(typeof window.__maamMuseNameChanged, "function");
    assert.equal(window.__maamMuseNameChanged(), false);
    location.pathname = "/chat";
    assert.equal(window.__maamMuseNameChanged(), true, "leaving blockedPage must wake probe immediately");

    // 4b. Open rename/settings dialog installs __maamMuseNameChanged before early return
    openDialog = {
      nodeType: 1,
      isConnected: true,
      closest: () => null,
      getBoundingClientRect: () => boxRect(200, 150, 420, 320),
      querySelectorAll: () => [],
    };
    const res4b = runDesktop();
    assert.equal(res4b.auth, true);
    assert.equal(res4b.agentName, "");
    assert.equal(window.__maamMuseNameChanged(), false, "while dialog stays open, no wake");
    openDialog = null;
    assert.equal(window.__maamMuseNameChanged(), true, "closing dialog must wake probe immediately");

    // 4c. Late header mount when labels.length === 0 and hadAnchor === false
    const res4c = runDesktop();
    assert.equal(res4c.auth, true);
    assert.equal(res4c.agentName, "");
    assert.equal(window.__maamMuseNameChanged(), false);
    mountedAnchor = { isConnected: true };
    assert.equal(window.__maamMuseNameChanged(), true, "late anchor mount must wake probe immediately");
  }

  // 6. recordAgentName unicode unescaping & noise guard across desktop, Android, and iOS init scripts
  {
    const initScripts = {
      "macOS/Windows": extract(
        "src-tauri/src/session_manager/webview_scripts.rs",
        'pub(super) const LOGIN_CAPTURE_INIT_JS: &str = r#"',
        '"#;',
      ),
      Android: extract(android, 'const val QUOTA_HOOK_INIT_SCRIPT = """', '"""'),
      iOS: extract(ios, 'private static let hookInitScript = #"""', '"""#'),
    };
    for (const [platform, initSrc] of Object.entries(initScripts)) {
      const storage = { length: 0, getItem: () => null, setItem() {}, removeItem() {} };
      const location = { protocol: "https:", hostname: "muse.ai", pathname: "/chat", origin: "https://muse.ai" };
      const document = {
        documentElement: { dataset: {}, style: {} },
        addEventListener() {},
        querySelectorAll: () => [],
        getElementById: () => null,
      };
      const window = {
        location,
        document,
        addEventListener() {},
        fetch: async () => ({ ok: true, status: 200, headers: { get: () => "application/json" }, clone() { return this; }, text: async () => "{}" }),
      };
      window.top = window;
      window.window = window;
      new Script(initSrc, { filename: platform + "-init.js" }).runInNewContext({
        window, self: window, document, location, URL, Date,
        localStorage: storage, sessionStorage: storage,
        setTimeout: () => 0, clearTimeout: () => {},
      }, { timeout: 1200 });

      assert.equal(typeof window.__maamRecordAgentName, "function", `${platform}: exposes __maamRecordAgentName`);
      window.__maamRecordAgentName("\\u9752\\u9e1f");
      assert.equal(window.__maamAgentName, "青鸟", `${platform}: recordAgentName decodes \\uXXXX`);

      for (const noise of [
        "动态", "Feed", "文档", "Documents", "通话", "邀请", "批准记录", "call", "invite",
        "muse1 · (1) 聊天", "Muse 正在预热", "Muse正在连接", "Muse is warming up", "Muse is thinking",
        "青鸟空闲中", "青鸟已连接", "青鸟已断开", "青鸟预热中", "青鸟工作中", "青鸟 · 空闲中",
        "\\u52a8\\u6001", "\\u9752\\u9e1f\\u7a7a\\u95f2\\u4e2d",
      ]) {
        window.__maamRecordAgentName(noise);
        assert.equal(window.__maamAgentName, "青鸟", `${platform}: noise "${noise}" must not overwrite valid companion name`);
      }

      window.__maamRecordAgentName("Muse Studio");
      assert.equal(window.__maamAgentName, "Muse Studio", `${platform}: valid companion name "Muse Studio" accepted`);
      window.__maamRecordAgentName("动态研究室");
      assert.equal(window.__maamAgentName, "动态研究室", `${platform}: valid companion name "动态研究室" accepted`);
    }
  }
  console.log("Windows WebView2, iOS 16+ visibility, wide header/<nav>, flex siblings, wakeup & recordAgentName regression checks passed");
}
