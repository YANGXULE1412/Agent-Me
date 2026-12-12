import assert from "node:assert/strict";
import { randomBytes, randomUUID } from "node:crypto";
import { once } from "node:events";
import test from "node:test";
import { createBrowserConnector } from "./server.mjs";

const pair = () => ({ account: randomUUID(), deviceKey: randomBytes(32).toString("hex"), museKey: randomBytes(32).toString("hex") });

async function fixture(t, group = false) {
  const first = pair(), second = pair(), member = pair(), lease = randomUUID();
  let now = Date.now();
  const devicePair = group ? { ...first, members: [{ account: member.account, museKey: member.museKey }] } : first;
  const server = createBrowserConnector([devicePair, second], { clock: () => now });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => { server.close(); server.closeAllConnections(); });
  const root = "http://127.0.0.1:" + server.address().port;
  async function post(path, key, body, headers = {}) {
    const response = await fetch(root + path, { method: "POST", headers: {
      authorization: "Bearer " + key, "content-type": "application/json", ...headers,
    }, body: JSON.stringify(body) });
    return { status: response.status, body: await response.json().catch(() => null) };
  }
  const device = (name, fields = {}) => post("/device/" + name, first.deviceKey, { lease, ...fields });
  const rpc = (method, params, key = first.museKey) => post("/mcp", key, { jsonrpc: "2.0", id: randomUUID(), method, params });
  const call = (action, args = {}, key) => rpc("tools/call", { name: "agentme_browser_" + action, arguments: args }, key);
  return { first, second, member, lease, post, device, rpc, call, advance: ms => { now += ms; } };
}

test("Muse can negotiate HTTP MCP, list the built-in actions, and see when the tab is offline", async t => {
  const f = await fixture(t);
  for (const protocolVersion of ["2025-06-18", "2025-11-25"]) {
    assert.equal((await f.rpc("initialize", { protocolVersion })).body.result.protocolVersion, protocolVersion);
  }
  assert.equal((await f.post("/mcp", f.first.museKey, { jsonrpc: "2.0", method: "notifications/initialized" })).status, 202);
  const tools = (await f.rpc("tools/list")).body.result.tools;
  assert.deepEqual(tools.map(x => x.name.slice("agentme_browser_".length)).sort(), ["back", "click", "list_tabs", "navigate", "open_tab", "read", "scroll", "search", "select", "switch_tab", "type"]);
  assert.equal((await f.call("read")).body.result.isError, true);
});

test("device and Muse credentials are distinct, scoped to an account, and reject a foreign browser origin", async t => {
  const f = await fixture(t);
  assert.equal((await f.post("/mcp", f.first.deviceKey, {})).status, 401);
  assert.equal((await f.post("/device/poll", f.first.museKey, { lease: f.lease })).status, 401);
  assert.equal((await f.post("/mcp", f.first.museKey, {}, { origin: "https://unrelated.invalid" })).status, 403);
  assert.equal((await f.device("start", { account: f.second.account })).status, 403);
  assert.equal((await f.device("start", { account: f.first.account })).status, 200);
  assert.equal((await f.call("read", {}, f.second.museKey)).body.result.isError, true);
  assert.equal((await f.device("start", { account: f.first.account, lease: randomUUID() })).status, 409);
});

test("a tool call reaches the paired device once and returns its page result to the MCP caller", async t => {
  const f = await fixture(t);
  await f.device("start", { account: f.first.account });
  const args = { element: "e1", observation: randomUUID() };
  const response = f.call("click", args);
  const { job } = (await f.device("poll")).body;
  assert.equal(job.action, "click");
  assert.deepEqual(job.args, args);
  const waitingPoll = f.device("poll");
  assert.equal((await f.call("click", args)).body.result.isError, true);
  assert.equal((await f.device("result", { id: randomUUID(), text: "old", isError: false })).status, 409);
  const pageText = randomUUID();
  assert.equal((await f.device("result", { id: job.id, text: pageText, isError: false })).status, 200);
  assert.equal((await response).body.result.content[0].text, pageText);
  assert.equal((await f.device("result", { id: job.id, text: pageText, isError: false })).status, 409);
  await f.device("stop");
  assert.equal((await waitingPoll).body.job, null);
  assert.equal((await f.call("read")).body.result.isError, true);
});

test("stopping cancels an outstanding call and rejects a stale result after a new share starts", async t => {
  const f = await fixture(t);
  await f.device("start", { account: f.first.account });
  const pending = f.call("read");
  const { job } = (await f.device("poll")).body;
  await f.device("stop");
  assert.equal((await pending).body.result.isError, true);
  const fresh = randomUUID();
  assert.equal((await f.device("start", { lease: fresh, account: f.first.account })).status, 200);
  assert.equal((await f.device("result", { id: job.id, text: "late", isError: false })).status, 410);
  assert.equal((await f.device("stop")).status, 410);
});

test("expired or disconnected devices cannot resume the old lease", async t => {
  const f = await fixture(t);
  await f.device("start", { account: f.first.account });
  f.advance(30_001);
  assert.equal((await f.device("poll")).status, 410);
  await f.device("start", { account: f.first.account, lease: randomUUID() });
  f.advance(15 * 60_000 + 1);
  assert.equal((await f.call("read")).body.result.isError, true);
});

test("unknown tools, extra arguments and unobserved writes are rejected", async t => {
  const f = await fixture(t);
  for (const [action, args] of [["script", {}], ["read", { tab: "other" }], ["click", { element: "e1" }],
    ["type", { observation: randomUUID(), element: "e0", text: "sample" }],
    ["scroll", { observation: randomUUID(), direction: "left" }]]) {
    assert.equal((await f.call(action, args)).body.error.code, -32602);
  }
});

test("paired background accounts take turns on one device and receive only their own results", async t => {
  const f = await fixture(t, true);
  await f.device("start", { account: f.first.account });
  assert.equal((await f.call("list_tabs", {}, f.member.museKey)).body.result.isError, true);
  assert.equal((await f.call("open_tab", { url: "https://example.org/" })).body.error.code, -32602);
  await f.device("stop");
  const opened = await f.device("start", { account: f.first.account, background: true });
  assert.deepEqual(opened.body.members, [f.first.account, f.member.account]);
  assert.equal((await f.call("read", {}, f.second.museKey)).body.result.isError, true);

  const first = f.call("open_tab", { url: "https://example.org/" });
  const a = (await f.device("poll")).body.job;
  const next = f.call("switch_tab", { tab: "tab_2" }, f.member.museKey);
  assert.equal(a.account, f.first.account);
  assert.equal((await f.call("read")).body.result.isError, true);
  await f.device("result", { id: a.id, isError: false, text: "first result" });
  const b = (await f.device("poll")).body.job;
  assert.deepEqual([b.account, b.action, b.args.tab], [f.member.account, "switch_tab", "tab_2"]);
  await f.device("result", { id: b.id, isError: false, text: "second result" });
  assert.equal((await first).body.result.content[0].text, "first result");
  assert.equal((await next).body.result.content[0].text, "second result");

  const during = f.call("read");
  await f.device("poll");
  const queued = f.call("list_tabs", {}, f.member.museKey);
  await f.device("stop");
  assert.equal((await during).body.result.isError, true);
  assert.equal((await queued).body.result.isError, true);
});

test("a Muse identity or key cannot be enrolled in two browser groups", () => {
  const a = pair(), b = pair();
  assert.throws(() => createBrowserConnector([{ ...a, members: [b] }, b]), /unique/);
  assert.throws(() => createBrowserConnector([{ ...a, members: [{ account: b.account, museKey: a.deviceKey }] }]), /unique/);
});

test("readOnly background share exposes read-only tools including query search and blocks writes", async t => {
  const f = await fixture(t, true);
  assert.equal((await f.device("start", { account: f.first.account, background: true, readOnly: true })).status, 200);
  const tools = (await f.rpc("tools/list")).body.result.tools;
  assert.equal(tools.every(x => x.annotations.readOnlyHint === true), true);
  assert.deepEqual(
    tools.map(x => x.name.slice("agentme_browser_".length)).sort(),
    ["back", "list_tabs", "navigate", "open_tab", "read", "scroll", "search", "switch_tab"]
  );
  const badClick = await f.call("click", { observation: randomUUID(), element: "e1" });
  assert.equal(badClick.body.error.code, -32602);
  const callP = f.call("search", { query: "agentme" }, f.member.museKey);
  const poll = await f.device("poll");
  assert.equal(poll.body.job.action, "search");
  assert.equal(poll.body.job.args.query, "agentme");
  assert.equal(poll.body.job.account, f.member.account);
  await f.device("result", { id: poll.body.job.id, isError: false, text: "search-ok" });
  assert.equal((await callP).body.result.content[0].text, "search-ok");
});
