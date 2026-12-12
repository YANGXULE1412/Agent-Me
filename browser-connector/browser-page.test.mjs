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

test("the browser page reads, acts, and rejects sensitive or stale element targets", {
  skip: !process.env.AGENTME_TEST_BROWSER && "Set AGENTME_TEST_BROWSER to a local Chrome or Edge executable.",
  timeout: 30000,
}, async t => {
  const source = await readFile(new URL("../src-tauri/src/muse_browser_page.js", import.meta.url), "utf8");
  const html = `<!doctype html><title>Local fixture</title><style>body{font:16px system-ui}#lower{margin-top:100vh}</style>
    <input type="search" aria-label="Search"><input type="password" aria-label="Password" value="private-fixture-marker">
    <select aria-label="Colour"><option>Blue</option><option>Green</option></select>
    <button type="button">Generate</button><output>Ready</output><div hidden>offscreen-fixture-marker</div><div id="lower">Bottom row</div>
    <script src="/test.js"></script>`;
  const script = `document.querySelector("button").onclick = () => {
    document.querySelector("output").textContent = [document.querySelector("input").value,
      document.querySelector("select").value, crypto.randomUUID()].join(" ");
  }; (${exercise})(${source});`;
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
    "--window-size=800,600", "--user-data-dir=" + profile, "--dump-dom", "http://127.0.0.1:" + server.address().port,
  ], { timeout: 20000 });
  assert.equal(/<body[^>]*data-result="([^"]*)"/.exec(stdout)?.[1], "passed");
});
