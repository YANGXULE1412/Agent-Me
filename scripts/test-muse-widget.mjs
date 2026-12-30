import assert from "node:assert/strict";
import { mock } from "node:test";
import { build } from "vite";

globalThis.document = { documentElement: {} };
globalThis.localStorage = { getItem: () => "zh-CN" };
const [bundle] = await build({
  configFile: false, logLevel: "error",
  build: {
    write: false, lib: { entry: "src/museCard/widget.ts", formats: ["es"] },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
const moduleUrl = "data:text/javascript;base64," + Buffer.from(bundle.output[0].code).toString("base64");
const { widgetPublisher } = await import(moduleUrl);

const now = Date.now();
const key = uuid => ({ providerId: "muse", uuid });
const account = (uuid, extra = {}) => ({
  ...key(uuid), createdAtMs: now - 1000, agentName: uuid, alias: "PRIVATE", authState: "authenticated",
  avatarUrl: "data:image/webp;base64,YWJj", proxyUrl: "https://token:PRIVATE@example.invalid",
  quotaDetail: { planUsedPercent: 12, planValue: "已使用 12%", planSubtext: "约 2 小时后重置",
    observedAtMs: now, planResetAtMs: now + 37 * 3600000 },
  ...extra,
});
const accounts = [
  account("out", { authState: "logged_out" }), account("unknown", { authState: "unknown" }),
  account("expired", { cookieExpiresAtMs: now - 1 }), account("other", { providerId: "hark" }),
  account("conflict"), account("clean"), account("missing-created", { createdAtMs: undefined }),
  account("a", { agentName: "token=PRIVATE", avatarUrl: "https://example.invalid/PRIVATE" }),
  account("b", { quotaDetail: { planValue: "", planSubtext: "token=PRIVATE", planResetAtMs: now + 1000 } }),
  account("c", { proxyPoolId: "pool", proxyPoolNodeId: "ambiguous",
    quotaDetail: { planValue: "用尽", planUsedPercent: 100, extraLabel: "额外", extraUsedPercent: 30,
      planSubtext: "约 2 天后重置", extraSubtext: "永不过期" } }),
  account("d"), account("e", { createdAtMs: now - 5000, proxyPoolId: "pool", proxyPoolNodeId: "east" }),
];
const manager = {
  platform: "macos", providers: [{ id: "muse", enabled: true }], accounts,
  activeAccount: key("e"), lastCommitted: key("c"), pendingCleanup: [key("clean")],
  conflicts: [{ uuid: "conflict", providers: ["muse", "hark"] }],
  proxyPools: [{ id: "pool", subscriptionNodes: [
    { id: "east", enabled: true, name: "Tokyo · PRIVATE" },
    { id: "ambiguous", enabled: true, name: "Singapore · JP" },
  ] }],
  cueDirectChats: [{ messages: [{ content: "PRIVATE" }] }], settings: { password: "PRIVATE" },
};
const original = structuredClone(manager);
const calls = [], writes = [], opens = [], expands = [];
let state = null, enabled = false, nextStatus, nextWrite;
const publisher = widgetPublisher(() => state, async (command, args) => {
  calls.push([command, args]);
  if (command === "muse_widget_status") {
    const result = nextStatus ?? { enabled };
    nextStatus = undefined;
    return result;
  }
  writes.push(args.snapshot);
  const result = nextWrite;
  nextWrite = undefined;
  return result;
}, async uuid => { opens.push(uuid); }, async uuid => { expands.push(uuid); });
const checks = () => calls.filter(([cmd]) => cmd === "muse_widget_status").length;
const ids = () => writes.at(-1).sessions.map(s => s.uuid);
const tick = async (ms = 0) => {
  mock.timers.tick(ms);
  await new Promise(resolve => setImmediate(resolve));
};
// The manager may be entirely hidden. Periodic wakes come from the native
// process and are separate from JavaScript's short change-coalescing delay.
async function nativeTick(ms) {
  await tick(ms);
  publisher.wake();
  await tick();
}
async function link(action, uuid) {
  nextStatus = { enabled, action, uuid };
  publisher.wake();
  await tick();
}

async function checkPaging() {
  const many = letters => ({ ...manager, activeAccount: key("a"), lastCommitted: null,
    accounts: [...letters].map(uuid => account(uuid)) });
  async function start(letters, status = {}) {
    publisher.stop();
    state = many(letters);
    nextStatus = { enabled: true, ...status };
    publisher.start();
    await tick();
  }
  function page(expected, number, count, selected = false) {
    const snap = writes.at(-1);
    assert.deepEqual(ids(), [...expected]);
    assert.deepEqual([snap.page, snap.pages], [number, count]);
    assert.deepEqual(Object.keys(snap).sort(), ["language", "page", "pages", "sessions"]);
    const [cmd, args] = calls.at(-1);
    assert.equal(cmd, "publish_muse_widget");
    assert.deepEqual(Object.keys(args).sort(), selected ? ["selected", "snapshot"] : ["snapshot"]);
    if (selected) assert.equal(args.selected, true);
  }
  enabled = true;
  for (const size of [0, 1, 2, 4, 5, 7, 8, 14]) {
    const all = "abcdefghijklmn".slice(0, size);
    await start(all);
    const count = Math.max(1, Math.ceil((size - 1) / 3));
    for (let i = 0; i < count; i++) {
      page(all.slice(0, 1) + all.slice(1 + 3 * i, 4 + 3 * i), i + 1, count);
      await link("next", "a");
    }
    page(all.slice(0, 4), 1, count);
  }

  await start("abcd");
  state = many("abcde");
  publisher.refresh();
  await tick(500);
  page("abcd", 1, 2); // Only the page count changed.
  await nativeTick(25000);
  page("abcd", 1, 2); // Polling never turns the page.

  await start("abcdefgh");
  await link("next", "b");
  await link("select", "f"); // Hidden, even though the account is valid.
  await link("select", "a"); // Primary is not a secondary button.
  page("abcd", 1, 3);
  await link("next", "a");
  page("aefg", 2, 3);
  await link("select", "f");
  page("feag", 2, 3, true);
  await nativeTick(25000);
  page("feag", 2, 3);
  await link("next", "a"); // Stale primary.
  page("feag", 2, 3);
  await link("next", "f");
  page("fh", 3, 3);
  await link("next", "f");
  page("fbcd", 1, 3);
  await link("next", "f");
  page("feag", 2, 3);
  state = many("habdcfegi");
  publisher.refresh();
  await tick(500);
  await link("next", "f");
  page("fhi", 3, 3);
  state = many("abcdefg");
  publisher.refresh();
  await tick(500);
  page("feag", 2, 2);
  state = many("abcdefg");
  state.accounts.find(a => a.uuid === "f").authState = "logged_out";
  publisher.refresh();
  await tick(500);
  assert(!ids().includes("f"));
  assert.equal(ids()[0], "a");

  // Restore the exact last page if Rust has only those opaque routes.
  const restored = { order: [..."fgba"], page: 2 };
  await start("abcdefgh", restored);
  page("fgba", 2, 3);
  await link("next", "f");
  page("fh", 3, 3);
  nextStatus = { enabled, ...restored, refresh: true };
  publisher.wake();
  await tick();
  page("fh", 3, 3); // Do not reset to the old cache on every check.
  await link("next", "f");
  page("fcde", 1, 3);
  await start("abcdefgh", { ...restored, action: "select", uuid: "b" });
  page("bgfa", 2, 3, true);
  await start("abcdefgh", { ...restored, action: "select", uuid: "d" });
  page("fgba", 2, 3);
  await start("abcdefgh", { order: [..."fhbceagd"], page: 2, action: "next", uuid: "f" });
  page("fd", 3, 3);
  await link("next", "f");
  page("fhbc", 1, 3);
  await start("abcde", { order: ["b", "d", "d", "gone"], page: 98 });
  page("bd", 2, 2);
  await start("acdefgh", { order: [..."abcdefgh"], page: 2, action: "select", uuid: "h" });
  page("afgh", 2, 2); // h was not on page 2 when the link was created.

  // A pending link wins over a wake with no action, including at cold start.
  let finish;
  publisher.stop();
  state = many("abcdefgh");
  const before = writes.length;
  nextStatus = new Promise(resolve => { finish = resolve; });
  publisher.start();
  await link("next", "f");
  finish({ ...restored, enabled, refresh: true });
  await tick();
  page("fh", 3, 3);
  assert.equal(writes.length, before + 1);

  // A request queued during a manager write refers to the last committed
  // page. A later render must not replace the pending click or repeat it.
  await start("abcdefgh");
  nextWrite = new Promise(resolve => { finish = resolve; });
  state.activeAccount = key("h");
  publisher.refresh();
  await tick(500);
  await link("select", "d");
  state.activeAccount = key("g");
  publisher.refresh();
  await tick(500);
  finish();
  await tick();
  page("dbca", 1, 3, true);
  await nativeTick(25000);
  page("dbca", 1, 3);

  // Old pages must not authorize a removed or recreated account.
  nextStatus = new Promise(resolve => { finish = resolve; });
  publisher.wake();
  state.accounts.find(a => a.uuid === "b").createdAtMs++;
  finish({ enabled, action: "select", uuid: "b" });
  await tick();
  assert.equal(ids()[0], "d");
  assert.equal(calls.at(-1)[1].selected, undefined);
  nextWrite = new Promise((_, reject) => { finish = reject; });
  await link("select", "c");
  assert.equal(calls.at(-1)[1].selected, true);
  finish(new Error("transient failure"));
  await tick();
  publisher.refresh();
  await tick(500);
  assert.equal(ids()[0], "c");
  assert.equal(calls.at(-1)[1].selected, undefined);

  await start("abcdefgh");
  nextStatus = new Promise(resolve => { finish = resolve; });
  publisher.wake();
  state.accounts.find(a => a.uuid === "b").authState = "logged_out";
  finish({ enabled, action: "select", uuid: "b" });
  await tick();
  page("acde", 1, 2); // Logging out removes the eighth slot and the third page.
  assert.deepEqual([opens, expands], [[], []]);
  assert(writes.every(w => w.sessions.length <= 4 &&
    new Set(w.sessions.map(s => s.uuid)).size === w.sessions.length));
  assert.equal(calls.filter(([, args]) => args?.selected).length, 4);

  // A transient status error does not change the page the user can still click.
  const recovery = [];
  for (const [action, uuid] of [["select", "b"], ["next", "a"]]) {
    await start("abcde");
    nextStatus = Promise.reject(new Error("status unavailable"));
    publisher.wake();
    await tick();
    nextStatus = { enabled, order: [..."abcd"], page: 1, action, uuid };
    publisher.wake();
    await tick();
    recovery.push([ids().join(""), writes.at(-1).page, !!calls.at(-1)[1].selected]);
  }
  // A pending action belongs to the login that was visible when it arrived.
  for (const action of ["open", "expand"]) {
    await start("abcde");
    await link(action, "b"); // Secondary portraits cannot open a session or card.
    for (const field of ["createdAtMs", "authUpdatedAtMs"]) {
      await start("abcde");
      nextStatus = new Promise(resolve => { finish = resolve; });
      publisher.wake();
      const primary = state.accounts[0];
      primary[field] = (primary[field] ?? 0) + 1;
      finish({ enabled, order: [..."abcd"], page: 1, action, uuid: "a" });
      await tick();
    }
    publisher.stop();
    state = many("abcde");
    nextStatus = new Promise(resolve => { finish = resolve; });
    publisher.start();
    state.accounts[0].authUpdatedAtMs = now;
    finish({ enabled, order: [..."abcd"], page: 1, action, uuid: "a" });
    await tick();
  }
  assert.deepEqual({ recovery, opens, expands }, {
    recovery: [["bacd", 1, true], ["ae", 2, false]], opens: [], expands: [],
  });
  const published = writes.length;
  state.accounts[0].authUpdatedAtMs++;
  publisher.refresh();
  await tick(500);
  assert.equal(writes.length, published + 1, "refresh the native route after reauthentication");
  assert.deepEqual(writes.at(-1), writes.at(-2), "login versions stay out of the widget payload");
  publisher.stop();
  enabled = false;
  calls.length = writes.length = 0;
}

mock.timers.enable({ apis: ["setTimeout", "setInterval", "Date"], now });
try {
  await checkPaging();
  for (state of [null, { ...manager, platform: "windows" }, { ...manager, platform: "linux" }]) {
    publisher.start();
    publisher.refresh();
    publisher.wake();
    await tick(50000);
  }
  assert.equal(calls.length, 0);
  state = manager;
  publisher.start();
  publisher.start();
  await tick();
  for (let i = 0; i < 100; i++) publisher.refresh();
  await tick(1000);
  assert.deepEqual(calls, [["muse_widget_status", undefined]]);

  enabled = true;
  await tick(25000);
  assert.equal(checks(), 1, "no duplicate web timer");
  await nativeTick(24000);
  assert.deepEqual(ids(), ["e", "a", "b", "c"]);
  assert.deepEqual(Object.keys(writes[0]).sort(), ["language", "page", "pages", "sessions"]);
  assert.equal(writes[0].language, "zh-CN");
  const [e, a, b, c] = writes[0].sessions;
  assert.deepEqual(e, { uuid: "e", createdAtMs: now - 5000, name: "e", avatar: "data:image/webp;base64,YWJj",
    percent: 88, value: "88%", extra: false, observedAt: now, resetAt: now + 37 * 3600000,
    reset: "1D12H", region: "JP" });
  assert.equal(a.avatar, null);
  assert.equal(b.reset, "—");
  assert.equal(c.region, null);
  assert.deepEqual([c.extra, c.value, c.reset], [true, "70%", "≈2D"]);
  assert.doesNotMatch(JSON.stringify(calls), /PRIVATE|example\.invalid|Tokyo|proxy|token|messages/);
  for (let i = 0; i < 100; i++) publisher.refresh();
  await tick(1000);
  assert.equal(writes.length, 1);
  assert.equal(checks(), 2);
  await nativeTick(24000);
  assert.equal(writes.length, 2, "periodic refresh even if only native messages changed");

  state = { ...manager, activeAccount: key("out") };
  publisher.refresh();
  await tick(500);
  assert.deepEqual(ids(), ["c", "a", "b", "d"]);
  state = { ...manager, activeAccount: null, lastCommitted: null };
  publisher.refresh();
  await tick(500);
  assert.deepEqual(ids(), ["a", "b", "c", "d"]);
  state = manager;
  publisher.refresh();
  await tick(500);
  // Click the visible tile during the manager's next coalescing window.
  state = { ...manager, activeAccount: key("d") };
  publisher.refresh();
  await link("select", "b");
  assert.deepEqual(ids(), ["b", "a", "e", "c"]);
  await link("select", "c");
  assert.deepEqual(ids(), ["c", "a", "e", "b"]);
  state = { ...manager, activeAccount: key("a") };
  await link("open", "c");
  await link("expand", "c");
  for (const invalid of ["unknown", "expired", "out", "conflict", "clean", "other", "missing"]) {
    await link("open", invalid);
    await link("expand", invalid);
    await link("select", invalid);
  }
  assert.deepEqual(ids(), ["c", "a", "e", "b"]);
  assert.deepEqual(opens, ["c"]);
  assert.deepEqual(expands, ["c"]);
  assert.deepEqual(manager, original);

  // Streaming should not postpone the first deadline or race an older write.
  const count = writes.length, polled = checks();
  let finish;
  nextWrite = new Promise(resolve => { finish = resolve; });
  for (let i = 0; i < 5; i++) {
    state = { ...manager, accounts: accounts.map(a => a.uuid === "c" ? { ...a, agentName: "New" + i } : a) };
    publisher.refresh();
    await tick(100);
  }
  assert.equal(writes.length, count + 1);
  assert.equal(writes.at(-1).sessions[0].name, "New4");
  state = { ...manager, accounts: [] };
  publisher.refresh();
  await tick(500);
  await link("open", "c");
  assert.equal(checks(), polled);
  assert.equal(writes.length, count + 1);
  finish();
  await tick();
  assert.equal(writes.length, count + 2);
  assert.deepEqual(ids(), []);
  assert.deepEqual(opens, ["c"]);
  state = manager;
  publisher.refresh();
  await tick(500);
  assert.deepEqual(ids(), ["e", "a", "b", "c"]);
  state = { ...manager, providers: [{ id: "muse", enabled: false }] };
  publisher.refresh();
  await tick(500);
  assert.deepEqual(ids(), []);

  state = manager;
  enabled = false;
  await link("open", "e");
  publisher.refresh();
  await tick(1000);
  assert.deepEqual(opens, ["c"]);
  assert.deepEqual(ids(), []);
  enabled = true;
  nextStatus = new Promise(resolve => { finish = resolve; });
  publisher.wake();
  publisher.stop();
  publisher.start();
  finish({ enabled: true, action: "expand", uuid: "a" });
  await tick();
  assert.deepEqual(expands, ["c"]);
  assert.deepEqual(ids(), ["e", "a", "b", "c"]);

  // The status result cannot authorize a session removed while IPC was pending.
  nextStatus = new Promise(resolve => { finish = resolve; });
  publisher.wake();
  state = { ...manager, accounts: [] };
  finish({ enabled: true, action: "open", uuid: "e" });
  await tick();
  assert.deepEqual(opens, ["c"]);
  assert.deepEqual(ids(), []);

  // A failed status must not reuse old consent. A failed write can be retried.
  nextStatus = Promise.reject(new Error("status unavailable"));
  publisher.wake();
  await tick();
  state = manager;
  publisher.refresh();
  await tick(500);
  assert.deepEqual(ids(), []);
  nextWrite = new Promise((_, reject) => { finish = reject; });
  publisher.wake();
  await tick();
  finish(new Error("write failed"));
  await tick();
  const attempts = writes.length;
  publisher.refresh();
  await tick(500);
  assert.equal(writes.length, attempts + 1);
  assert.deepEqual(ids(), ["e", "a", "b", "c"]);

  // Compare the final assistant text locally, ignoring in-flight and user text.
  let body = "PRIVATE_REPLY_1";
  const tail = { id: "PRIVATE_ID", role: "assistant", status: "streaming",
    get content() {
      assert.equal(this.status, "done");
      assert.equal(this.role, "assistant");
      return body;
    } };
  const chat = { providerId: "muse", accountUuid: "e", activeTopicId: "PRIVATE_TOPIC", messages: [tail] };
  const other = { ...chat, accountUuid: "a" };
  const refresh = async (changed = true) => {
    const before = writes.length;
    publisher.refresh();
    await tick(500);
    assert.equal(writes.length, before + Number(changed));
  };
  state = { ...manager, cueDirectChats: [{ ...chat, providerId: "hark" }, other, chat] };
  await refresh();
  other.activeTopicId = "PRIVATE_other";
  await refresh(false);
  chat.activeTopicId = "PRIVATE_TOPIC_2";
  await refresh();
  tail.status = "done";
  await refresh();
  body = "PRIVATE_REPLY_2";
  await refresh();
  await refresh(false);
  tail.role = "user";
  await refresh();
  tail.id = "PRIVATE_ID_2";
  await refresh();
  chat.messages = [];
  await refresh();
  state.cueDirectChats = [];
  await refresh();
  assert.doesNotMatch(JSON.stringify(calls), /PRIVATE|activeTopicId|messages|streaming/);

  // Older snapshots without observation timestamps must still expire.
  const legacy = account("legacy", { quotaDetail: { planValue: "", planSubtext: "约 1 分钟后重置" } });
  state = { ...manager, accounts: [legacy] };
  publisher.wake();
  await tick();
  const first = () => writes.at(-1).sessions[0];
  assert.deepEqual([first().reset, first().observedAt, first().resetAt], ["<1H", null, null]);
  for (let i = 0; i < 3; i++) {
    state = { ...state, accounts: [structuredClone(legacy)] };
    await nativeTick(25000);
  }
  assert.equal(first().reset, "—");
  state = { ...manager, accounts: [{ ...legacy, createdAtMs: now }] };
  publisher.refresh();
  await tick(500);
  assert.deepEqual([first().createdAtMs, first().reset], [now, "<1H"]);
  state = { ...manager, accounts: [{ ...legacy, createdAtMs: now + 1 }] };
  publisher.refresh();
  await tick(500);
  assert.equal(first().createdAtMs, now + 1, "identity alone must invalidate the published data");

  const total = calls.length;
  state = { ...manager, platform: "windows" };
  publisher.refresh();
  await tick(500);
  await tick(50000);
  assert.equal(calls.length, total);
  assert.deepEqual([...new Set(calls.map(([cmd]) => cmd))], ["muse_widget_status", "publish_muse_widget"]);

  globalThis.localStorage.getItem = () => "en";
  const en = await import(moduleUrl + "#en");
  state = { ...manager, accounts: [account("day", { quotaDetail: { planValue: "", planSubtext: "today" } })] };
  const english = en.widgetPublisher(() => state, async (command, args) => {
    if (command === "muse_widget_status") return { enabled: true };
    writes.push(args.snapshot);
  });
  english.start();
  await tick();
  english.stop();
  assert.deepEqual([writes.at(-1).language, first().reset], ["en", "Today"]);
} finally {
  publisher.stop();
  mock.timers.reset();
}
console.log("Muse widget passed: privacy, login changes, primary-only open/expand, status recovery, countdowns, preview edits, paging (0/1/2/4/5/7/8/14), cold restore, one-shot selection, queued links and ordered refresh");
