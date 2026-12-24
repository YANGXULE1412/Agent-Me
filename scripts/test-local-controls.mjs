// Synthetic management-page fixtures, no native invocation or real account.
import assert from "node:assert/strict";
import { build } from "vite";
import { test } from "node:test";

globalThis.document = { documentElement: {} };
globalThis.localStorage = {getItem: () => "zh-CN"};
const [bundle] = await build({
  configFile: false,
  logLevel: "error",
  build: {
    write: false,
    lib: { entry: "src/views/localControls.ts", formats: ["es"] },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
const { renderLocalControls } = await import("data:text/javascript;base64," + Buffer.from(bundle.output[0].code).toString("base64"));
const account = { providerId: "hark", uuid: "mock-1", authState: "authenticated", alias: "Test <img>" };
const state = {
  platform: "macos",
  accounts: [
    account,
    { ...account, uuid: "logged-out", authState: "logged_out" },
    { ...account, uuid: "cli", providerId: "cli" },
    { ...account, uuid: "blocked", providerId: "muse" },
    { ...account, uuid: "expired", cookieExpiresAtMs: 1 },
    { ...account, uuid: "pending" },
    { ...account, uuid: "conflict" },
  ],
  pendingCleanup: [{ uuid: "pending" }],
  conflicts: [{ uuid: "conflict" }],
};
const idle = { desktop: { enabled: false, count: 0 }, mcp: null };

test("both privileges start off and stay unavailable on mobile", () => {
  for (const platform of ["android","ios","linux"]) {
    assert.equal(renderLocalControls({ ...state, platform }, idle), "");
  }
  const html = renderLocalControls(state, idle);
  assert.equal(html.match(/type="checkbox"/g)?.length, 2);
  assert.doesNotMatch(html, /checked|data-local="approve"|data-local="grant"/);
});

test("MCP grants only eligible signed-in accounts and displays escaped client-local config", () => {
  const mcp = { command: "test/mock <client>", args: ["--agentme-mcp", "12345", "mock"],
    clients: [{ id: "mock", account, remaining: 30 }] };
  const html = renderLocalControls(state, { ...idle, mcp });
  assert.match(html, /data-local="revoke"/);
  assert.match(html, /option value="mock-1"/);
  assert.doesNotMatch(html, /<client>|<img>|logged-out|value="(?:cli|blocked|expired|pending|conflict)"|data-local="stop"/);
});

test("approval displays full escaped before/after, requires a new confirmation and independent stop", () => {
  const pending = { id: "mock1234", account, step:{ action:"replace", target:"draft", text:"</pre><script>bad()</script>" },
    before:"<current>", fromWeb:true, remaining:60 };
  const html = renderLocalControls({ ...state, platform: "windows" },
    { ...idle, desktop:{ enabled:true, active:account, count:2, pending } });
  assert.match(html, /Ctrl \+ Alt \+ Shift \+ F12/);
  assert.match(html, /data-local="stop"/);
  assert.match(html, /data-local="deny"/);
  assert.match(html, /data-local="approve"[^>]*disabled/);
  assert.match(html, /&lt;current&gt;/);
  assert.match(html, /&lt;script&gt;/);
  assert.doesNotMatch(html, /<script>|<img>|data-local="grant"/);
});
