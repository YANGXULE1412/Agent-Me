// Run with node scripts/test-teamwork.mjs. In-memory accounts and synthetic attachments only.
import assert from "node:assert/strict";
import { build } from "vite";

async function loadModule(entry) {
  const [bundle] = await build({
    configFile: false, logLevel: "error",
    build: {
      write: false, lib: { entry, formats: ["es"] },
      rollupOptions: { external: [/^pdfjs-dist\//], output: { inlineDynamicImports: true } },
    },
  });
  const source = Buffer.from(bundle.output[0].code).toString("base64");
  return import(`data:text/javascript;base64,${source}`);
}

globalThis.document = { documentElement: {} };
globalThis.localStorage = { getItem: () => "zh-CN" };
const { applyRecommendation, confirmedPayload, directTeamOrigin, draftIssue, makeTeamDraft,
  materialDelivery, memberPreview, recommendationInput, teamChannelIssue } = await loadModule("src/utils/teamwork.ts");
const { renderTeamDialog, renderTeamTasks } = await loadModule("src/views/teamwork.ts");

const ids = ["muse", "hark", "cue", "xiaodou", "momo", "dot", "custom-example"];
const accounts = ids.map((providerId, i) => ({
  uuid: `account-${i}`, providerId, alias: `name-${i}`,
  authState: "authenticated", proxyUrl: "never-send", quotaText: "never-send",
}));
const state = {
  platform: "macos", providers: ids.map(id => ({ id, enabled: true, shortName: id })), accounts,
  warmAccounts: [], settings: {}, groupChats: [], accountErrors: [],
  externalAgents: [{ id: "api-1", name: "api", kind: "openai_api", apiKey: "never-send" },
    { id: "cli-1", name: "cli", kind: "local_cli" }],
  cueDirectChats: [{ providerId: "muse", accountUuid: accounts[0].uuid,
    activeTopicId: "first", messages: [{ content: "never-send", media: ["secret.pdf"] }] }],
};
const key = ({ providerId, uuid }) => ({ providerId, uuid });
const owner = key(accounts[0]);
const cue = key(accounts[2]);
const hark = key(accounts[1]);
const cli = { providerId: "cli", uuid: "cli-1" };
const api = { providerId: "api", uuid: "api-1" };
const origin = directTeamOrigin(state, accounts[0]);
assert.deepEqual(origin, { kind: "direct", owner, topicId: "first" });
const file = {
  name: "sample.pdf", mimeType: "application/pdf", size: 3, isBinary: true,
  dataBase64: "YWJj", textContent: "材料里有 @all 以及 @name-1 <script>injection</script>", document: {},
};
const draft = makeTeamDraft(state, origin, true, "本次任务 @name-1", [file]);
assert.equal(draftIssue(draft), "请选择 1 至 6 名协作者");
assert.throws(() => confirmedPayload(draft));
const recommendation = JSON.stringify(recommendationInput(draft));
assert(!/never-send|\.pdf|YWJj|材料里|quotaText|proxyUrl/.test(recommendation));
applyRecommendation(draft, [
  { key: cue, instruction: "核实结果" },
  { key: { providerId: "api", uuid: "not-available" }, instruction: "不在候选中" },
]);
const noMaterials = confirmedPayload(draft);
assert.equal(noMaterials.materials.length, 0, "team must never include a draft attachment by default");
assert.deepEqual(noMaterials.members.map(m => m.key), [owner, cue]);
assert(!JSON.stringify(noMaterials).includes("never-send"));
draft.materials[0].included = true;
assert.equal(materialDelivery(draft, owner)[0].mode, "original");
assert.equal(materialDelivery(draft, cue)[0].mode, "text");
const payload = confirmedPayload(draft);
assert.deepEqual(payload.materials[0].original.dataBase64, "YWJj");
assert.deepEqual(payload.materials[0].text, file.textContent);
assert.equal(payload.members.some(row => row.key.uuid === hark.uuid), false);
const html = renderTeamDialog(draft, "inline-modal", "");
assert.equal((html.match(/data-team-preview=/g) || []).length, 2);
const leadPreview = memberPreview(draft, draft.rows[0]);
assert(leadPreview.includes("sample.pdf · 原件") && leadPreview.includes("核实结果"));
assert(!leadPreview.includes("材料里有"));
assert.equal(memberPreview(draft, draft.rows[1]), "");
assert(memberPreview(draft, draft.rows[2]).includes(file.textContent));
assert.match(html, /确认派发/);
assert.match(html, /提取正文/);
assert.match(html, /原件/);
assert(!html.includes("<script>"));
assert(!html.includes("YWJj"));

const moved = { ...state, cueDirectChats: [{ ...state.cueDirectChats[0], activeTopicId: "second" }] };
assert.notDeepEqual(directTeamOrigin(moved, owner), payload.origin);
assert.notDeepEqual(directTeamOrigin(state, cue), payload.origin);
assert.deepEqual(payload.origin, origin, "the accepted source is immutable across account changes");

const docGroup = { id: "group-1", members: [owner, hark, api, cli, cue] };
state.groupChats.push(docGroup);
const mentionsOnly = makeTeamDraft(state, { kind: "group", groupId: docGroup.id }, false, "@all", [file]);
assert.throws(() => confirmedPayload(mentionsOnly), "plain mentions are not authorization to send documents");
const group = makeTeamDraft(state, { kind: "group", groupId: docGroup.id }, false,
  "@all @name-1", [file], [api, cue]);
const selected = confirmedPayload(group);
assert.deepEqual(selected.members.map(m => m.key), [api, cue]);
assert.equal(selected.materials[0].original, null);
assert.equal(selected.materials[0].text, file.textContent);
const onlyOriginal = makeTeamDraft(state, origin, false, "", [file]);
assert.equal(confirmedPayload(onlyOriginal).materials[0].text, null);
onlyOriginal.materials[0].original = false;
assert.equal(confirmedPayload(onlyOriginal).materials[0].original, null);
assert.equal(confirmedPayload(onlyOriginal).materials[0].text, file.textContent);
for (const textContent of ["", "正文".repeat(10000)]) {
  const bad = makeTeamDraft(state, directTeamOrigin(state, cue), false, "汇总", [{ ...file, textContent }]);
  assert(draftIssue(bad));
  assert.throws(() => confirmedPayload(bad));
}
for (const platform of ["ios", "android"]) {
  const phone = { ...state, platform };
  for (const blocked of [cli, accounts[4], accounts[6]]) assert(teamChannelIssue(phone, blocked));
  for (const available of [api, cue, hark, owner]) assert.equal(teamChannelIssue(phone, available), "");
  const mobile = makeTeamDraft(phone, origin, true, "设计比较表", []);
  assert(!recommendationInput(mobile).candidates.some(k => ["cli", "momo", "custom-example"].includes(k.providerId)));
  applyRecommendation(mobile, [{ key: cli, instruction: "blocked" }]);
  assert.throws(() => confirmedPayload(mobile));
}

const tasks = [{ ...payload, createdAtMs: 100, fileNames: ["sample.pdf"],
  members: payload.members.map((row, i) => ({ ...row, label: "AI", status: i ? "error" : "done",
    error: i ? "未返回" : undefined, reply: i ? "" : "结论 <script>abc</script>" })) }];
const done = renderTeamTasks(tasks);
assert.match(done, /查看分工/);
assert.match(done, /部分失败/);
assert.match(done, /保留为群聊/);
assert(!done.includes("<script>"));
assert(!done.includes("核实结果"), "finished tasks collapse their per-member reports");
tasks[0].savedGroupId = "kept";
assert(!renderTeamTasks(tasks).includes("data-team-retain"));
tasks[0].members[1].status = "sending";
assert.match(renderTeamTasks(tasks), /核实结果/);

// Regression test: >30 blocked accounts must not evict presence cache or trigger an infinite IPC/render loop.
{
  let ipcCalls = 0;
  let activeWithTasks = new Set(["blocked-0", "blocked-35"]);
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async (cmd, args) => {
        if (cmd === "list_local_team_tasks") {
          ipcCalls += 1;
          const uid = args?.origin?.owner?.uuid;
          return activeWithTasks.has(uid) ? [{ id: `task-${uid}` }] : [];
        }
        return [];
      },
    },
  };
  const { hasLocalTeamTasks } = await loadModule("src/views/teamActions.ts");
  const blockedOrigins = Array.from({ length: 40 }, (_, i) => ({
    kind: "web",
    owner: { providerId: "momo", uuid: `blocked-${i}` },
  }));
  let refreshes = 0;
  const renderPass = (version) => {
    const snap = { ...state, platform: "ios", localTeamTasksVersion: version };
    return blockedOrigins.map(o => hasLocalTeamTasks(snap, o, () => { refreshes += 1; }));
  };

  // Render 1: initial miss fires exactly 40 IPCs and does not evict index 0.
  assert.deepEqual(renderPass("v1"), new Array(40).fill(false));
  assert.equal(ipcCalls, 40);
  await new Promise(r => setTimeout(r, 10));
  assert.equal(refreshes, 2, "only the 2 accounts with tasks should trigger refresh");

  // Render 2 & 3: 100% cache hit, 0 new IPCs, both index 0 and index 35 report true.
  const pass2 = renderPass("v1");
  const pass3 = renderPass("v1");
  assert.equal(ipcCalls, 40, "subsequent renders at same version must not re-fire IPCs");
  assert.equal(refreshes, 2);
  assert.equal(pass2[0], true, "index 0 must not be evicted by >30 accounts");
  assert.equal(pass2[35], true);
  assert.equal(pass2.filter(Boolean).length, 2);
  assert.deepEqual(pass3, pass2);

  // Version bump invalidates cleanly and settles in 1 pass.
  activeWithTasks = new Set(["blocked-0"]);
  renderPass("v2");
  assert.equal(ipcCalls, 80);
  await new Promise(r => setTimeout(r, 10));
  const passV2 = renderPass("v2");
  assert.equal(ipcCalls, 80, "v2 should settle without further IPCs");
  assert.equal(passV2[0], true);
  assert.equal(passV2[35], false);

  // Clearing version clears cache with 0 IPCs.
  assert.deepEqual(renderPass(undefined), new Array(40).fill(false));
  assert.equal(ipcCalls, 80);
}
console.log("Team confirmation, account/topic binding, document delivery, mobile filtering, partial failure and task cards passed.");
