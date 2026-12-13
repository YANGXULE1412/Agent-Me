// Run from the project root with node scripts/benchmark-search.mjs.
import assert from "node:assert/strict";
import { performance } from "node:perf_hooks";
import { build } from "vite";

const [bundle] = await build({
  configFile: false,
  logLevel: "error",
  build: {
    write: false,
    lib: { entry: "src/utils/search.ts", formats: ["es"] },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
// i18n initializes the document language when the search module loads.
globalThis.document = { documentElement: {} };
const source = Buffer.from(bundle.output[0].code).toString("base64");
const { searchAllMessages, collectDashboardAlertItems, countDashboardAlerts } =
  await import(`data:text/javascript;base64,${source}`);

const message = (id, content, createdAtMs) => ({ id, role: "user", content, createdAtMs });
const state = {
  providers: [{ id: "cue", shortName: "Cue" }],
  accounts: [{ providerId: "cue", uuid: "a", alias: "Alice" }],
  groupChats: [{ id: "g", name: "Team", messages: [message("g0", "   alpha beta \n ", 3)] }],
  cueDirectChats: [{
    accountUuid: "a",
    messages: [message("d0", "alpha beta", 3), message("d1", "Beta and Alpha", 4)],
    archivedTopics: [{ id: "t", title: "Notes", messages: [message("t0", "Alpha Beta", 5)] }],
  }],
};

const ids = (q, limit) => searchAllMessages(state, q, limit).map((hit) => hit.msgId);
state.groupChats[0].messages[0].senderName = "Sara";
assert.deepEqual(ids("sara"), ["g0"]);
assert.deepEqual(ids("cue"), ["t0", "d1", "d0"]);
assert.deepEqual(ids("alice cue beta"), ["t0", "d1", "d0"]);
assert.deepEqual(ids("alpha beta"), ["t0", "g0", "d0", "d1"]);
assert.deepEqual(ids("alice", 1), ["t0"]);
assert.deepEqual(ids("  "), []);
assert.deepEqual(ids("beta", 0), []);
assert.deepEqual(ids("beta", 2), ["t0", "d1"]);
assert.equal(searchAllMessages(state, "ALPHA")[2].snippet, "alpha beta");
assert.equal(searchAllMessages(state, "notes")[0].topicId, "t");

// Later batches can still outrank the first 2 × limit, and ties must keep traversal order.
state.groupChats[0].messages = Array.from({ length: 100 }, (_, i) =>
  message(`group-${i}`, "Beta and Alpha", 30)
);
assert.deepEqual(ids("alpha beta", 6), ["t0", "d0", "group-99", "group-98", "group-97", "group-96"]);
assert.deepEqual(ids("alpha", 3), ["group-99", "group-98", "group-97"]);
state.cueDirectChats[0].archivedTopics[0].messages.push(message("late", "关键词\n跨行 的内容", 100));
assert.equal(searchAllMessages(state, "关键词 跨行", 1)[0].snippet, "关键词 跨行 的内容");

const count = 20_000;
state.groupChats = [];
state.cueDirectChats[0].archivedTopics = [];
state.cueDirectChats[0].messages = Array.from({ length: count }, (_, i) =>
  message(String(i), `Alpha \n ${"默认内容 ".repeat(24)} ${i % 200 === 0 ? "rare" : "normal"} ${i}`, i)
);
for (const [query, stride] of [["alpha", 1], ["rare", 200], ["missing", 0], ["alice cue rare", 200]]) {
  const expected = stride ? Array.from({ length: 24 }, (_, n) => String(count - stride * (n + 1))) : [];
  const samples = [];
  for (let i = 0; i < 18; i++) {
    const start = performance.now();
    const actual = ids(query);
    const duration = performance.now() - start;
    assert.deepEqual(actual, expected);
    if (i >= 3) samples.push(duration);
  }
  samples.sort((a, b) => a - b);
  console.log(`${count} messages, ${query}: median ${samples[7].toFixed(2)} ms`);
}

const alerts = {
  providers: [{ id: "muse", enabled: true, shortName: "Muse" }, { id: "cue", enabled: false }],
  settings: { lowQuotaAlertThresholdPct: 10 },
  accounts: Array.from({ length: 400 }, (_, i) => ({
    providerId: "muse", uuid: String(i), quotaPercent: i % 10 + 1, authState: "authenticated",
  })),
  accountErrors: [{ providerId: "muse", uuid: "9", message: "offline" }],
};
alerts.accounts.push({ providerId: "cue", uuid: "ignored", authState: "logged_out" });
const recommendations = collectDashboardAlertItems(alerts);
assert.equal(recommendations.length, 400);
assert.equal(recommendations[9].issueType, "error");
assert.equal(recommendations[0].replacement.uuid, "19");
assert.equal(recommendations[19].replacement.uuid, "29");
const samples = [];
for (let i = 0; i < 18; i++) {
  const start = performance.now();
  const size = countDashboardAlerts(alerts);
  const duration = performance.now() - start;
  assert.equal(size, recommendations.length);
  if (i >= 3) samples.push(duration);
}
samples.sort((a, b) => a - b);
console.log(`400 accounts with alerts: badge median ${samples[7].toFixed(2)} ms`);
