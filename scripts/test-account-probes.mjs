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
const probes = {
  "macOS/Windows": extract("src-tauri/src/session_manager/webview_scripts.rs", 'const IDENTITY_PROBE_JS: &str = r#"', '"#;'),
  Android: extract(android, 'const val QUOTA_HOOK_INIT_SCRIPT = """', '"""') +
    extract(android, 'const val IDENTITY_PROBE_SCRIPT = QUOTA_HOOK_INIT_SCRIPT + """', '"""'),
  iOS: extract(ios, 'let identityProbeJs = #"""', '"""#'),
};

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
  document.title = "（2）聊天 - 小星 - Muse";
  assert.equal(read(), "小星");
  document.title = "日程安排 — Muse";
  assert.equal(read(), "");
  document.title = "出行清单 - Muse";
  assert.equal(read(), "");
  console.log("Muse chat header, profile rail, short visits and title checks passed");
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
