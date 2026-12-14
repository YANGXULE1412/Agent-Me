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
