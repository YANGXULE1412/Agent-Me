// Run with node scripts/test-account-switch.mjs. Only synthetic, in-memory fixtures.
import assert from "node:assert/strict";
import { build } from "vite";

async function loadModule(entry) {
  const [bundle] = await build({
    configFile: false,
    logLevel: "error",
    build: {
      write: false,
      lib: { entry, formats: ["es"] },
      rollupOptions: { output: { inlineDynamicImports: true } },
    },
  });
  const source = Buffer.from(bundle.output[0].code).toString("base64");
  return import(`data:text/javascript;base64,${source}`);
}

globalThis.document = { documentElement: {} };
const { restoreSwitchHistory, applyChatStreamDelta, isCurrentStreamDelta } = await loadModule("src/utils/accountSwitch.ts");
const { getChatActivity } = await loadModule("src/utils/accountHelpers.ts");
const versions = { groupChatsVersion: "7", cueDirectChatsVersion: "8" };
const current = {
  ...versions,
  activeAccount: { providerId: "muse", uuid: "one" },
  groupChats: [{ id: "team", messages: [] }],
  cueDirectChats: [{ accountUuid: "one", messages: [], archivedTopics: [{ id: "topic" }] }],
};
const reply = { ...versions, activeAccount: { providerId: "muse", uuid: "two" } };
const switched = restoreSwitchHistory(reply, current);
assert.equal(switched.activeAccount.uuid, "two");
assert.equal(switched.groupChats, current.groupChats);
assert.equal(switched.cueDirectChats, current.cueDirectChats);
assert.equal(current.activeAccount.uuid, "one");

// Concurrent updates, local stream text and a missing cache all require a fresh full snapshot.
assert.equal(restoreSwitchHistory(reply, null), null);
assert.equal(restoreSwitchHistory(reply, { ...current, groupChatsVersion: "9" }), null);
assert.equal(restoreSwitchHistory(reply, { ...current, cueDirectChatsVersion: undefined }), null);
assert.equal(restoreSwitchHistory(reply, { ...current, cueDirectChats: undefined }), null);
const cleared = restoreSwitchHistory({ ...reply, groupChats: [], groupChatsVersion: "10" }, current);
assert.deepEqual(cleared.groupChats, []);
assert.equal(cleared.cueDirectChats, current.cueDirectChats);
const legacy = { activeAccount: reply.activeAccount, groupChats: [], cueDirectChats: [] };
assert.deepEqual(restoreSwitchHistory(legacy, current), legacy);

// The same guard is needed for a full switch reply and a late get_manager_state fallback.
for (const kind of ["direct", "group"]) {
  const field = kind === "direct" ? "cueDirectChats" : "groupChats";
  const version = field + "Version";
  const make = (v, content, status) => ({
    ...current, [version]: v,
    [field]: [{ ...current[field][0], messages: [{ id: "msg", content, status }] }],
  });
  const stale = { ...make("9", "partial", "streaming"), activeAccount: reply.activeAccount };
  const done = make("10", "complete", "done");
  const restored = restoreSwitchHistory(stale, done);
  assert.equal(restored.activeAccount.uuid, "two");
  assert.equal(restored[field], done[field]);
  assert.equal(restored[version], "10");
  assert.equal(getChatActivity(restored[field][0].messages).pending, undefined);
  const delta = { kind, providerId: "cue", accountUuid: "one", groupId: "team", msgId: "msg",
    content: "second chunk", historyVersion: "11" };
  const streaming = make("8", "first chunk", "streaming");
  assert.equal(applyChatStreamDelta(streaming, delta), true);
  const recovered = restoreSwitchHistory(stale, streaming);
  assert.equal(recovered[field][0].messages[0].content, "second chunk");
  assert.equal(isCurrentStreamDelta(recovered, delta), true);
  assert.equal(applyChatStreamDelta(recovered, { ...delta, historyVersion: "10", content: "late" }), false);
  const final = restoreSwitchHistory(make("12", "complete", "done"), recovered);
  assert.equal(isCurrentStreamDelta(final, delta), false);
  assert.equal(applyChatStreamDelta(final, delta), false);
  assert.equal(final[field][0].messages[0].content, "complete");
  const empty = restoreSwitchHistory({ ...stale, [version]: "13", [field]: [] }, final);
  assert.deepEqual(empty[field], []);
  const big = make("9007199254740993", "complete", "done");
  assert.equal(restoreSwitchHistory({ ...stale, [version]: "9007199254740992" }, big)[field], big[field]);
}

const messages = [
  { id: "a", status: "needs_auth" },
  { id: "b", status: "queued" },
  { id: "c", status: "streaming" },
];
const activity = getChatActivity(messages);
assert.equal(activity.needsAuth, true);
assert.equal(activity.pending.id, "c");
messages[2].content = "stream delta";
assert.equal(getChatActivity(messages), activity);
const completed = messages.map((m) => ({ ...m, status: "done" }));
assert.equal(getChatActivity(completed).pending, undefined);
assert.equal(getChatActivity(completed).needsAuth, false);
console.log("Account switch history, interleaved updates and message status checks passed.");
