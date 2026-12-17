import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { promisify } from "node:util";

// Runs inside the fresh browser page, using only the shipping page script.
function exercise(run) {
  const check = (value, message) => { if (!value) throw new Error(message); };
  const read = () => JSON.parse(run({ action: "read", next: crypto.randomUUID() }));
  const perform = (action, view, label, more = {}) => {
    const el = view.elements.find(o => o.label === label);
    check(el, "Control missing: " + label);
    return JSON.parse(run({ action, args: { observation: view.observation, element: el.ref, ...more } }));
  };
  try {
    const initial = read();
    check(!JSON.stringify(initial).includes("private-fixture-marker"), "Protected input leaked");
    check(!initial.text.includes("offscreen-fixture-marker"), "Hidden content leaked");
    check(perform("type", initial, "Password", { text: "sample" }).error, "Password input allowed");
    check(perform("type", read(), "Search", { text: "sample" }).acted, "Text input failed");
    check(perform("select", read(), "Colour", { option: "Green" }).acted, "Selection failed");
    const before = read();
    const otherMuse = read();
    check(perform("click", before, "Generate").acted, "Click failed");
    check(perform("click", otherMuse, "Generate").error, "Another Muse used a snapshot taken before the click");
    const generated = document.querySelector("output").textContent;
    check(/^sample Green [0-9a-f-]{36}$/.test(generated) && read().text.includes(generated), "Click result did not round trip");
    check(perform("click", before, "Generate").error, "Old observation was accepted");
    const detached = read();
    document.querySelector("button").replaceWith(document.querySelector("button").cloneNode(true));
    check(perform("click", detached, "Generate").error, "Replaced element was accepted");
    const scrolled = JSON.parse(run({ action: "scroll", args: { observation: read().observation, direction: "down" } }));
    check(scrolled.acted && read().text.includes("Bottom row"), "Scrolling did not expose the bottom row");
    document.body.dataset.result = "passed";
  } catch (err) { document.body.dataset.result = err.message; }
}

function exerciseNative() {
  const run = (command, expectedDocument) => window.__agentmeNativePageExec({ command, expectedDocument });
  const check = (value, message) => { if (!value) throw new Error(message); };
  try {
    const info = run({ kind: "info" });
    check(info.ok && info.metadata.url.startsWith("http://127.0.0.1:"), "Native page not ready");
    const input = document.querySelector("input");
    const search = { kind: "fill", element: { selector: "input" }, value: "native" };
    check(!run(search, "expired").ok && !input.value, "Stale document accepted");
    check(run(search, info.document).receipt.observedValue === "native", "Native input mismatch");
    check(run({ kind: "click", element: { selector: "button" } }).ok, "Native click failed");
    check(document.querySelector("output").textContent.startsWith("native Blue "), "Native click result missing");
    const facts = run({ kind: "observe", scope: "viewport" }).observation.controlFacts;
    const button = facts.find(x => x.role === "button");
    check(button, "Native button missing");
    const old = document.querySelector("button");
    old.replaceWith(old.cloneNode(true));
    input.focus();
    let pressed = 0;
    document.addEventListener("keydown", () => pressed++);
    const result = run({ kind: "press", key: "Enter", target: {
      kind: "element", element: { ref: button.reference, selector: "button" },
    } });
    check(result.code === "staleRef" && !pressed, "Stale button redirected a key press");
    const rect = document.querySelector("button").getBoundingClientRect();
    check(!run({ kind: "fillAt", point: { x: rect.x + 2, y: rect.y + 2 }, value: "wrong" }).ok,
      "Filled a non-editable target");
    check(input.value === "native", "Coordinate input was redirected to the previous field");
    input.value = "";
    document.body.dataset.native = "passed";
  } catch (err) { document.body.dataset.native = err.message; }
}

test("the browser page reads, acts, and rejects sensitive or stale element targets", {
  skip: !process.env.AGENTME_TEST_BROWSER && "Set AGENTME_TEST_BROWSER to a local Chrome or Edge executable.",
  timeout: 30000,
}, async t => {
  const native = await readFile(new URL("../src-tauri/src/muse_native_page.js", import.meta.url), "utf8");
  const source = await readFile(new URL("../src-tauri/src/muse_browser_page.js", import.meta.url), "utf8");
  const html = `<!doctype html><title>Local fixture</title><style>body{font:16px system-ui}#lower{margin-top:100vh}</style>
    <input type="search" aria-label="Search"><input type="password" aria-label="Password" value="private-fixture-marker">
    <select aria-label="Colour"><option>Blue</option><option>Green</option></select>
    <button type="button">Generate</button><output>Ready</output><div hidden>offscreen-fixture-marker</div><div id="lower">Bottom row</div>
    <script src="/test.js"></script>`;
  const script = `${native}
    document.addEventListener("DOMContentLoaded", () => {
    const onGenerate = () => {
    document.querySelector("output").textContent = [document.querySelector("input").value,
      document.querySelector("select").value, crypto.randomUUID()].join(" ");
  };
  document.querySelector("button").onclick = onGenerate;
  (${exerciseNative})();
  document.querySelector("button").onclick = onGenerate;
  (${exercise})(${source});
  });`;
  const stdout = await dumpDomInBrowser(t, html, script);
  assert.equal(/<body[^>]*data-native="([^"]*)"/.exec(stdout)?.[1], "passed");
  assert.equal(/<body[^>]*data-result="([^"]*)"/.exec(stdout)?.[1], "passed");
});

// Runs inside the fresh browser page: HTML reads hide secret fields but keep ordinary editors.
function exerciseRedaction() {
  const run = command => window.__agentmeNativePageExec({ command });
  const check = (value, message) => { if (!value) throw new Error(message); };
  try {
    const reads = [
      ["readPage", run({ kind: "readPage", read: "html" }).receipt.text],
      ["readElement", run({ kind: "readElement", element: { selector: "#fields" }, read: "html" }).receipt.value.value],
    ];
    for (const [how, html] of reads) {
      for (const marker of ["expand", "panel", "company", "footprint", "discard"]) {
        check(html.includes(`ordinary-${marker}-marker`), `${how}: ordinary ${marker} editor was redacted`);
      }
      for (const marker of ["otp", "password", "underscore", "card", "cjk"]) {
        check(!html.includes(`secret-${marker}-marker`), `${how}: secret ${marker} field leaked`);
      }
    }
    document.body.dataset.redaction = "passed";
  } catch (err) { document.body.dataset.redaction = err.message; }
}

test("html reads redact secret editors without hiding ordinary ones", {
  skip: !process.env.AGENTME_TEST_BROWSER && "Set AGENTME_TEST_BROWSER to a local Chrome or Edge executable.",
  timeout: 30000,
}, async t => {
  const native = await readFile(new URL("../src-tauri/src/muse_native_page.js", import.meta.url), "utf8");
  const html = `<!doctype html><meta charset="utf-8"><title>Redaction fixture</title><div id="fields">
    <textarea aria-label="Expand message">ordinary-expand-marker</textarea>
    <div contenteditable="true" id="composer-panel">ordinary-panel-marker</div>
    <textarea placeholder="Company notes">ordinary-company-marker</textarea>
    <textarea aria-label="Footprint notes">ordinary-footprint-marker</textarea>
    <textarea placeholder="Discard expired drafts">ordinary-discard-marker</textarea>
    <textarea name="otp">secret-otp-marker</textarea>
    <div contenteditable="true" aria-label="Password">secret-password-marker</div>
    <textarea name="user_password">secret-underscore-marker</textarea>
    <textarea id="billingCardNumber">secret-card-marker</textarea>
    <textarea placeholder="请输入验证码">secret-cjk-marker</textarea>
    </div><script src="/test.js"></script>`;
  const script = `${native}
    document.addEventListener("DOMContentLoaded", () => (${exerciseRedaction})());`;
  const stdout = await dumpDomInBrowser(t, html, script);
  assert.equal(/<body[^>]*data-redaction="([^"]*)"/.exec(stdout)?.[1], "passed");
});

async function dumpDomInBrowser(t, html, script, extraArgs = []) {
  const server = createServer((req, res) => {
    const js = req.url === "/test.js";
    res.setHeader("Content-Type", js ? "text/javascript" : "text/html");
    res.end(js ? script : html);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => { server.close(); server.closeAllConnections(); });
  const profile = await mkdtemp(join(tmpdir(), "agentme-browser-test-"));
  t.after(() => rm(profile, { recursive: true, force: true }));
  const { stdout } = await promisify(execFile)(process.env.AGENTME_TEST_BROWSER, [
    "--headless=new", "--disable-background-networking", "--no-first-run", "--disable-sync",
    "--disable-component-update", "--no-default-browser-check", "--no-proxy-server",
    "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
    "--window-size=800,600", "--user-data-dir=" + profile, ...extraArgs, "--dump-dom", "http://127.0.0.1:" + server.address().port,
  ], { timeout: 20000 });
  return stdout;
}

// Runs inside the fresh browser page: an idle (suspended) background account page must not
// keep animation loops spinning, while a normal page still animates.
function exerciseSuspendedRaf() {
  const countFrames = ms => new Promise(resolve => {
    let frames = 0;
    let running = true;
    const tick = () => { if (!running) return; frames++; requestAnimationFrame(tick); };
    requestAnimationFrame(tick);
    setTimeout(() => { running = false; resolve(frames); }, ms);
  });
  (async () => {
    try {
      const normal = await countFrames(1000);
      document.documentElement.dataset.maamSuspended = "1";
      const suspended = await countFrames(2000);
      delete document.documentElement.dataset.maamSuspended;
      if (normal < 10) throw new Error(`normal page stopped animating (${normal} frames/s)`);
      if (suspended > 4) throw new Error(`suspended page kept animating: ${suspended} frames in 2s`);
      document.body.dataset.raf = "passed";
    } catch (err) { document.body.dataset.raf = err.message; }
  })();
}

test("idle background account pages stop driving animation frames", {
  skip: !process.env.AGENTME_TEST_BROWSER && "Set AGENTME_TEST_BROWSER to a local Chrome or Edge executable.",
  timeout: 30000,
}, async t => {
  const rust = await readFile(new URL("../src-tauri/src/session_manager/webview_scripts.rs", import.meta.url), "utf8");
  const rafScript = /pub\(super\) const BACKGROUND_RAF_INIT_JS: &str = r#"([\s\S]*?)"#;/.exec(rust)?.[1];
  assert.ok(rafScript, "BACKGROUND_RAF_INIT_JS not found");
  const html = `<!doctype html><meta charset="utf-8"><title>raf</title><body><script src="/test.js"></script>`;
  const script = `${rafScript};\n(${exerciseSuspendedRaf})();`;
  const stdout = await dumpDomInBrowser(t, html, script, ["--virtual-time-budget=5000"]);
  assert.equal(/<body[^>]*data-raf="([^"]*)"/.exec(stdout)?.[1], "passed");
});
