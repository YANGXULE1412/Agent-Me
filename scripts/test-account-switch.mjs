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
const { getChatActivity, sidebarAccountName } = await loadModule("src/utils/accountHelpers.ts");
const museOwner = { providerId: "muse", agentName: "山雀", alias: "工作主号" };
assert.equal(sidebarAccountName(museOwner), "山雀");
assert.equal(museOwner.alias, "工作主号", "the note is still stored and searchable");
assert.equal(sidebarAccountName({ ...museOwner, agentName: null }), "工作主号");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "(1) 聊天" }), "工作主号");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "（12）聊天" }), "工作主号");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "  晚星 " }), "晚星");
assert.equal(sidebarAccountName({ ...museOwner, alias: "山雀" }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, alias: "old@example.test" }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, alias: "工作 @ 华东.主号" }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, alias: "资料姓名", autoAlias: true }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, providerId: "hark" }), "工作主号");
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
assert.equal(restoreSwitchHistory(reply, { ...current, groupChats: undefined }), null);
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

// The initial mobile row and later account updates share one quota ring and caption.
const quota = await loadModule("src/utils/quota.ts");
const account = {
  providerId: "muse", uuid: "one", authState: "authenticated", quotaPercent: 99,
  quotaDetail: { planLabel: "免费版", planValue: "已用 3%", planUsedPercent: 3,
    planSubtext: "周限额重置时间：12月15日", extraUsedPercent: null },
};
function mobileQuotaRow(acc) {
  const presence = quota.resolveAccountPresence({ accountErrors: [] }, acc);
  const summary = quota.buildSidebarQuotaSummary(acc, presence, quota.resolveQuotaState(acc));
  const caption = quota.renderMobileQuotaCaption(summary, true, false);
  assert.doesNotMatch(caption, /wx-quota-orb/);
  return quota.renderQuotaOrb(acc, summary, "row") + caption;
}
const row = mobileQuotaRow(account);
assert.match(row, /wx-quota-ring-val">97%</);
assert.match(row, /wx-quota-reset">[^<]*15/);
assert.doesNotMatch(row, /99%|wx-quota-text/);
assert.equal(mobileQuotaRow({ ...account, authState: "logged_out" }), "");
const weekly = mobileQuotaRow({ ...account, quotaDetail: {
  ...account.quotaDetail, extraLabel: "周限额", extraUsedPercent: 88,
} });
assert.match(weekly, /wx-quota-ring-val">12%</);
assert.match(weekly, /wx-quota-text">[^<]*97%[^<]*12%/);
const unmeasured = mobileQuotaRow({ ...account, quotaDetail: {
  ...account.quotaDetail, planUsedPercent: 100, extraLabel: "额外额度",
} });
assert.match(unmeasured, /wx-quota-ring-val">—</);
for (const used of [0, 84, 85, 90, 99, 100]) {
  const extra = { ...account, quotaDetail: {
    ...account.quotaDetail, planUsedPercent: 100, planValue: "已使用 100%",
    extraLabel: "额外额度", extraValue: "已使用 " + used + "%", extraUsedPercent: used,
  } };
  const presence = quota.resolveAccountPresence({ accountErrors: [] }, extra);
  const summary = quota.buildSidebarQuotaSummary(extra, presence, quota.resolveQuotaState(extra));
  assert.equal(summary.remainingPct, 100 - used);
  assert.equal(summary.tone, used === 100 ? "limited" : used >= 85 ? "low" : "extra");
  if (used < 100) {
    assert.match(summary.wideText, /额外/);
    const panel = quota.renderQuotaDetailPanel(extra.quotaDetail, quota.resolveQuotaState(extra));
    assert.ok(panel.includes("余 " + (100 - used) + "%"));
    assert.match(panel, /quota-extra-pill [^>]+>[^<]*100% · [^<]+</);
  }
}
const withQuota = (uuid, quotaPercent) => ({ ...account, uuid, quotaPercent, quotaDetail: null });
const ranked = { accounts: [
  withQuota("a", 10), withQuota("b", 75), withQuota("c", 98),
  { ...withQuota("d", 99), authState: "logged_out" }, withQuota("e", 96),
], accountErrors: [{ providerId: "muse", uuid: "e", message: "offline" }] };
assert.equal(quota.findBestAvailableAccount(ranked, "muse", "c")?.uuid, "b");
assert.equal(quota.findBestAvailableAccount(ranked, "muse")?.uuid, "c");
assert.equal(quota.findBestAvailableAccount(ranked, "dot"), null);
console.log("Mobile quota ring, reset caption and smart switch checks passed.");

const { renderRailPanel } = await loadModule("src/views/railPanel.ts");
const rail = (hasUpdate) => renderRailPanel({
  state: { accounts: [], providers: [], groupChats: [] }, pinnedRailProviders: [],
  themeMode: "light", themeLabelText: "Light", themeIconSvg: "", hasUpdate, latestVersion: "1.2.3",
});
assert.doesNotMatch(rail(false), /update-dot/);
// The compact rail hides the text spans inside utility buttons.
assert.match(rail(true), /id="check-update-btn"[^>]*has-update[^>]*1\.2\.3[^>]*>[\s\S]*?<i class="update-dot" aria-hidden="true">/);

const { renderBuiltinBrowserSidePane, renderMuseTabActivities } = await loadModule("src/views/builtinBrowserPane.ts");
const accounts = ["one", "two", "three"].map((uuid) => ({
  uuid, alias: uuid, providerId: "muse", authState: "authenticated",
}));
function renderPlugin(active, overrides = {}) {
  return renderBuiltinBrowserSidePane({
    state: { accounts, activeAccount: accounts[active], settings: {} },
    tabs: [], activeTabId: "", widthPct: 50, urlInput: "", title: "", statusText: "",
    pluginPanelOpen: true, pluginBusy: false, museSharing: false,
    pluginStatus: {
      enabled: true, running: true, connected: true, nativeConnectedUuids: ["one", "two"],
      nativeErrors: { three: "代理隧道不可用" }, lastError: "代理隧道不可用", ...overrides,
    },
  });
}
assert.match(renderPlugin(0), /id="bb-translate-btn"[^>]*aria-pressed="false"[^>]*Google[\s\S]*?id="bb-reload-btn"/);
const offline = renderPlugin(2);
assert.match(offline, /id="bb-muse-share"[^>]*has-error/);
assert.match(offline, /2\/3 在线/);
assert.match(offline, /代理隧道不可用/);
assert.match(offline, /当前账号无法通过代理连接 Muse/);
assert.doesNotMatch(offline, /正在连接…/);
assert.deepEqual(offline.match(/data-bb-reconnect-account="[^"]*"/g), ['data-bb-reconnect-account="three"']);
assert.match(renderPlugin(0), /id="bb-muse-share"[^>]*is-online/);
assert.match(renderPlugin(2, { nativeErrors: {}, lastError: null }), /当前账号 · 连接中/);
const recovered = renderPlugin(2, { nativeConnectedUuids: ["one", "two", "three"], nativeErrors: {}, lastError: null });
assert.match(recovered, /3\/3 在线/);
assert.doesNotMatch(recovered, /data-bb-reconnect-account|has-error|代理隧道/);
console.log("Per-account Muse connection state and retry controls passed.");

const { AccountRouteChecks } = await loadModule("src/utils/routeChecks.ts");
const checks = new AccountRouteChecks();
const clearedKeys = [];
const routed = (node, updatedAt = 1) => ({
  accounts: [{ ...accounts[0], proxyPoolId: "pool", proxyPoolNodeId: node }, accounts[1]],
  proxyPools: [{ id: "pool", subscriptionUpdatedAtMs: updatedAt }],
  activeRoutes: [{ providerId: "muse", uuid: "one", nodeId: node }],
});
const sync = (state) => checks.sync(state, (key) => clearedKeys.push(key));
const first = routed("old");
sync(first);
const oldCheck = checks.begin(first.accounts[0]);
const peer = checks.begin(first.accounts[1]);
sync(routed("old"));
assert.ok(oldCheck() && peer());
const changed = routed("new");
sync(changed);
assert.deepEqual(clearedKeys, ["muse:one"]);
const fresh = checks.begin(changed.accounts[0]);
assert.ok(!oldCheck() && fresh() && peer());
sync(first);
assert.ok(!fresh() && !oldCheck() && peer());
const slow = checks.begin(first.accounts[0]);
const retest = checks.begin(first.accounts[0]);
assert.ok(retest() && !slow());
sync(routed("old", 2));
assert.ok(!retest() && peer());
const beforeDirect = checks.begin(first.accounts[0]);
sync({ accounts: accounts.slice(0, 2), proxyPools: [] });
assert.ok(!beforeDirect() && peer());
sync({ accounts: [] });
assert.ok(!peer());
console.log("Route change, delayed results, direct mode and account removal checks passed.");

const manualPool = {
  ...first,
  proxyPools: [{ id: "pool", updatedAtMs: 1, subscriptionUpdatedAtMs: null }],
};
sync(manualPool);
const beforeEdit = checks.begin(manualPool.accounts[0]);
sync({ ...manualPool, proxyPools: [{ ...manualPool.proxyPools[0], updatedAtMs: 2 }] });
assert.ok(!beforeEdit(), "replacing a pool under the same ID expires the old result");
const active = checks.beginManual(first.accounts[0]);
assert.ok(!checks.canRefresh(first.accounts[0]) && checks.canRefresh(first.accounts[1]));
sync(changed);
assert.ok(!active.isCurrent() && checks.canRefresh(changed.accounts[0]));
const replacement = checks.beginManual(changed.accounts[0]);
active.finish();
assert.ok(replacement.isCurrent() && !checks.canRefresh(changed.accounts[0]));
replacement.finish();
assert.ok(checks.canRefresh(changed.accounts[0]));

const relayed = { ...accounts[0], proxyViaRelay: true };
const viaRelay = (nodeId) => ({
  accounts: [relayed, accounts[1]],
  settings: { relayProxy: { enabled: true, poolId: "r", nodeId } },
});
sync(viaRelay("one"));
const relayCheck = checks.begin(relayed);
const directCheck = checks.begin(accounts[1]);
sync(viaRelay("two"));
assert.ok(!relayCheck() && directCheck());
console.log("Manual retests, in-place pool edits and relay changes passed.");

const now = Date.now();
const observed = { ...account, quotaDetail: { ...account.quotaDetail, observedAtMs: now } };
assert.match(quota.renderQuotaTime(observed), /额度更新于/);
assert.doesNotMatch(mobileQuotaRow(observed), / stale/);
assert.equal(quota.quotaFreshness(now, now + 899_999).stale, false);
assert.equal(quota.quotaFreshness(now, now + 900_000).stale, true);
assert.equal(quota.quotaFreshness(now + 60_000, now).stale, true);
assert.match(quota.renderQuotaTime(account), /缓存额度/);
assert.match(mobileQuotaRow(account), / stale/);
assert.equal(quota.renderQuotaTime({}), "");

const tabs = [{ id: "tab_1" }, { id: "tab_2" }];
const tabActivities = [
  { accountUuid: "one", tabId: "tab_1", action: "read", phase: "confirmed", updatedAtMs: now, sequence: 3 },
  { accountUuid: "two", tabId: "tab_2", action: "navigate", phase: "running", updatedAtMs: now, sequence: 2 },
];
const tabState = { enabled: true, tabActivities };
const activeTasks = renderMuseTabActivities({ accounts }, tabs, tabState, now);
assert.match(activeTasks.replace(/<[^>]*>/g, ""), /two · 标签 2 · 正在加载网页[\s\S]*one · 标签 1 · 已读取网页/);
assert.match(renderMuseTabActivities({ accounts }, tabs, tabState, now + 30_000), /结果未确认/);
assert.doesNotMatch(renderMuseTabActivities({ accounts }, tabs.slice(1), tabState, now), /已读取网页/);
assert.equal(renderMuseTabActivities({ accounts: [] }, tabs, tabState, now), "");
assert.equal(renderMuseTabActivities({ accounts }, tabs, { ...tabState, enabled: false }, now), "");
for (const phase of ["created", "blank", "failed", "unconfirmed"]) {
  const result = renderMuseTabActivities({ accounts: [{ ...accounts[0], alias: "<example>" }] }, tabs,
    { enabled: true, tabActivities: [{ ...tabActivities[0], phase }] }, now);
  assert.match(result, /&lt;example&gt;/);
  assert.doesNotMatch(result, /已读取网页|已加载网页|<example>/);
}
for (const activeTabId of ["tab_1", "tab_2"]) {
  const pane = renderBuiltinBrowserSidePane({
    state: { accounts: [accounts[0], { ...accounts[1], agentName: "蓝<鲸>" }], settings: {} },
    tabs, activeTabId, widthPct: 50, urlInput: "", title: "", statusText: "",
    pluginPanelOpen: false, pluginBusy: false, museSharing: false,
    pluginStatus: { ...tabState, nativeConnectedUuids: ["one", "two"] },
  });
  assert.doesNotMatch(pane, /bb-page-frame|bb-frame-head|bb-operator|data-bb-collapse-frame/);
  assert.match(pane, /class="bb-task-strip"[\s\S]*data-task-tab="tab_2"[\s\S]*蓝&lt;鲸&gt;[\s\S]*data-task-tab="tab_1"/);
  assert.equal(pane.match(/id="builtin-browser-mount-hole"/g)?.length, 1);
}
console.log("All Muse tab activities stay in the task strip with no page frame.");
const { canRestoreRoute, routeChoice } = await loadModule("src/utils/routeChecks.ts");
const { routeStatusText } = await loadModule("src/views/poolsPanel.ts");
const routeState = { platform: "macos", accounts, proxyPools: [
  { id: "pool", proxies: ["manual-node"], subscriptionNodes: [
    { id: "new", enabled: true }, { id: "old", enabled: false },
  ] },
] };
assert.equal(canRestoreRoute(routeState, routeChoice(changed.accounts[0])), true);
assert.equal(canRestoreRoute(routeState, routeChoice(first.accounts[0])), false);
for (const platform of ["ios", "android"]) {
  const phone = { ...routeState, platform };
  assert.equal(canRestoreRoute(phone, routeChoice(changed.accounts[0])), false);
  assert.equal(canRestoreRoute(phone, { proxyPoolId: "pool", proxyPoolNodeId: "manual:manual-node" }), true);
  assert.equal(canRestoreRoute(phone, { proxyPoolId: "pool", proxyPoolNodeId: "manual:gone" }), false);
  assert.doesNotMatch(routeStatusText(phone, accounts[0], { ok: true }), /插件/);
}
const plugin = { enabled: true, nativeConnectedUuids: ["two"], nativeErrors: { one: "failed" } };
assert.match(routeStatusText(routeState, accounts[0], undefined, plugin), /正在验证/);
assert.match(routeStatusText(routeState, accounts[0], { ok: true }, null), /插件待确认/);
const resolving = new AccountRouteChecks();
const pendingRoute = { ...changed, activeRoutes: [] };
resolving.sync(pendingRoute, assert.fail);
const beforeResolution = resolving.beginManual(pendingRoute.accounts[0]);
let resolved;
resolving.sync(changed, (_key, account) => { resolved = account; });
assert.equal(resolved, changed.accounts[0]);
assert.ok(!beforeResolution.isCurrent());
resolving.beginManual(resolved);
resolving.sync(first, (_key, account) => { resolved = account; });
assert.equal(resolved, undefined, "switching again must invalidate any scheduled recheck");
assert.match(routeStatusText(routeState, accounts[0], { ok: true, latencyMs: 123 }, plugin), /线路可用.*123ms.*插件连接失败/);
assert.match(routeStatusText(routeState, accounts[1], { ok: false }, plugin), /线路验证失败.*插件已连接/);
assert.match(routeStatusText({ ...routeState, accountErrors: [accounts[1]] }, accounts[1], { ok: true }, plugin), /账号页面异常/);
console.log("Quota freshness, tab receipts and route verification/restore checks passed.");

const { PageTranslation } = await loadModule("src/utils/pageTranslation.ts");
{
  const calls = [];
  let pending;
  let finish;
  globalThis.window = {
    setTimeout(fn) { pending = fn; return 1; },
    clearTimeout() { pending = undefined; },
  };
  const pages = tabs.map(tab => ({ ...tab, url: "https://example.test/" + tab.id }));
  const controller = new PageTranslation((action, tab, id, url) => {
    calls.push({ action, tab, id, url });
    if (action === "translate_next") return new Promise(resolve => { finish = resolve; });
    return Promise.resolve(action === "translate_start" ? "more" : "gone");
  }, () => {}, assert.fail);
  controller.sync(pages, "tab_1");
  assert.equal(calls.length, 0);
  controller.toggle(pages[0]);
  await Promise.resolve();
  assert.equal(calls[0].url, pages[0].url);
  pending();
  controller.sync(pages, "tab_2");
  finish("more");
  await Promise.resolve();
  assert.equal(pending, undefined);
  assert.equal(controller.state, "off");
  assert.ok(calls.every(c => c.tab === "tab_1"));
  controller.sync(pages, "tab_1");
  assert.equal(controller.state, "translated");
  assert.equal(calls.at(-1).action, "translate_next");
  controller.sync([{ ...pages[0], url: "https://example.test/other" }], "tab_1");
  finish("more");
  await Promise.resolve();
  assert.equal(controller.state, "off");
  assert.equal(calls.at(-1).action, "translate_restore");
  assert.equal(calls.at(-1).id, calls[0].id);
  assert.equal(pending, undefined);
}
console.log("Update badge and tab-scoped translation controls passed.");

// Readiness pip checks (no "!" text, ready / warming / error / sleeping)
{
  const baseAcc = {
    providerId: "muse",
    uuid: "u-readiness",
    alias: "Tester",
    authState: "authenticated",
    keepReady: false,
    lightweightChat: false,
  };
  const makeState = (over = {}) => ({
    accounts: [baseAcc],
    warmAccounts: [],
    activeAccount: null,
    switchingAccount: null,
    keepReadyStatuses: [],
    accountErrors: [],
    ...over,
  });

  const warmPip = quota.resolveAccountReadinessPip(
    makeState({ warmAccounts: [{ providerId: "muse", uuid: "u-readiness" }] }),
    baseAcc,
  );
  assert.equal(warmPip.state, "ready");
  assert.equal(quota.renderReadinessPip(warmPip).includes("!"), false);
  assert.match(quota.renderReadinessPip(warmPip), /wx-presence-dot ready/);

  const warmingPip = quota.resolveAccountReadinessPip(
    makeState({ switchingAccount: { providerId: "muse", uuid: "u-readiness" } }),
    baseAcc,
  );
  assert.equal(warmingPip.state, "warming");
  assert.match(quota.renderReadinessPip(warmingPip), /wx-presence-dot warming/);

  const sleepingPip = quota.resolveAccountReadinessPip(makeState(), baseAcc);
  assert.equal(sleepingPip.state, "sleeping");
  assert.equal(quota.renderReadinessPip(sleepingPip), "");

  const errorPip = quota.resolveAccountReadinessPip(
    makeState(),
    { ...baseAcc, authState: "logged_out" },
  );
  assert.equal(errorPip.state, "error");
  const errorHtml = quota.renderReadinessPip(errorPip);
  assert.match(errorHtml, /wx-presence-dot error/);
  assert.equal(errorHtml.includes("!"), false);

  const unauthedActivePip = quota.resolveAccountReadinessPip(
    makeState({ activeAccount: { providerId: "muse", uuid: "u-readiness" } }),
    { ...baseAcc, authState: "unknown" },
  );
  assert.equal(unauthedActivePip.state, "sleeping");

  const mobileActivePip = quota.resolveAccountReadinessPip(
    makeState({ platform: "android", activeAccount: { providerId: "muse", uuid: "u-readiness" } }),
    baseAcc,
  );
  assert.equal(mobileActivePip.state, "sleeping");
}
console.log("Sidebar readiness pip checks passed.");
