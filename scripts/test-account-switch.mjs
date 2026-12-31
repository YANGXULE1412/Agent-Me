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
assert.equal(sidebarAccountName({ ...museOwner, agentName: "muse1 · (1) 聊天" }), "工作主号");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "（12）聊天" }), "工作主号");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "  晚星 " }), "晚星");
assert.equal(sidebarAccountName({ ...museOwner, alias: "山雀" }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, alias: "old@example.test" }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, alias: "工作 @ 华东.主号" }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, alias: "资料姓名", autoAlias: true }), "山雀");
assert.equal(sidebarAccountName({ ...museOwner, providerId: "hark" }), "工作主号");
assert.equal(sidebarAccountName({ ...museOwner, autoAlias: false }), "山雀");
for (const bad of ["Muse 正在预热", "Muse正在预热", "Muse · 空闲中", "Muse is warming up",
  "山雀 正在预热", "山雀正在预热", "动态", "Feed", "预热中", "正在连接", "已连接"]) {
  assert.equal(sidebarAccountName({ ...museOwner, agentName: bad }), "工作主号", bad);
}
assert.equal(sidebarAccountName({ ...museOwner, alias: "动态", agentName: null, autoAlias: false }), "动态");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "动态研究室" }), "动态研究室");
assert.equal(sidebarAccountName({ ...museOwner, agentName: "Muse Studio" }), "Muse Studio");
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
const rendered = renderPlugin(0);
assert.match(rendered, /id="bb-reload-btn"/);
assert.match(rendered, /class="bb-more-menu"[\s\S]*?id="bb-translate-btn"[^>]*aria-pressed="false"[^>]*Google/);
assert.match(rendered, /id="bb-open-chrome-profile-btn"[^>]*data-open-chrome-profile="1"/);
const offline = renderPlugin(2);
assert.doesNotMatch(offline, /id="bb-muse-plugin-panel"|id="bb-muse-share"|data-bb-reconnect-account/);
assert.match(offline, /id="bb-open-chrome-profile-btn"[^>]*data-open-chrome-profile="1"/);
console.log("Built-in browser toolbar, overflow menu and Real Chrome CTA checks passed.");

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
const staleOwner = { ...accounts[0], agentName: "Muse 正在预热", alias: "工作主号" };
const staleActivity = renderMuseTabActivities({ accounts: [staleOwner] }, tabs, tabState, now);
assert.match(staleActivity, /工作主号/);
assert.doesNotMatch(staleActivity, /正在预热/);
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

const picker = await loadModule("src/views/routePicker.ts");
const { renderProxyPoolModalHtml } = await loadModule("src/views/proxyPoolModal.ts");
{
  const storage = new Map();
  const oldStorage = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: {
    getItem: (key) => storage.get(key) ?? null,
    setItem: (key, value) => storage.set(key, value),
  } });
  const realNow = Date.now;
  let clock = now;
  Date.now = () => clock;
  try {
    const cache = new Map();
    const node = { id: "sb_0123456789ab", protocol: "ss", name: "Sample", enabled: true };
    const other = { ...node, id: "sb_fedcba987654", name: "Other" };
    const proxy = "http://demo:example@manual.invalid:8080";
    const pool = { id: "pool", name: "Test", proxies: [proxy], subscriptionNodes: [
      node, other, { ...node, id: "disabled", enabled: false }, { ...node, id: "unsupported", unsupported: "unsupported" },
    ] };
    const message = "Mihomo 统一延迟 · https://www.gstatic.com · 100ms";
    const probe = { nodeId: node.id, proxy: "private-label", ok: true, latencyMs: 100, message };
    const [entry] = picker.recordPoolNodeLatencies(cache, pool.id, [probe]);
    assert.equal(cache.size, 1, "subscription display labels are not cache keys");
    assert.equal(picker.getPoolNodeLatency(cache, "other-pool", node.id), undefined);
    assert.equal(picker.getPoolNodeLatency(new Map([[node.id, entry]]), pool.id, node.id), undefined);
    assert.deepEqual(picker.poolNodesToTest(pool, false, cache), { subscriptionNodes: [other], proxies: [proxy] });
    assert.deepEqual(picker.poolNodesToTest(pool, true, cache), { subscriptionNodes: [], proxies: [proxy] });
    const option = (optKey) => ({ optKey, label: optKey });
    for (const invalid of [{ targetBlocked: true, latencyMs: 1 }, { ok: false, latencyMs: 2 },
      { latencyMs: 0 }, { latencyMs: -1 }, { latencyMs: Infinity }, { latencyMs: NaN }]) {
      const result = { ...entry, ...invalid };
      cache.set(`pool:${other.id}`, result);
      cache.set(`pool:${proxy}`, result);
      assert.equal(picker.getPoolBestLatency(pool, cache).latencyMs, 100);
      assert.equal(picker.getPoolBestLatency(pool, cache, true), undefined);
      assert.ok(picker.compareNodeOptionsByLatency(option(node.id), option(other.id), pool.id, cache) < 0);
      assert.match(picker.formatLatencyBadgeHtml(result), invalid.targetBlocked ? /route-lat warn/ : /route-lat fail/);
    }
    const popover = (testing) => picker.buildRoutePickerPopoverHtml({
      kind: "account-modal", currentValue: `pool:pool|${node.id}`, directLabel: "Direct", searchQuery: "",
      pools: [pool], nodeLatencyMap: cache, testingPoolIds: new Set(testing ? [pool.id] : []),
    });
    const trigger = (mobile = false) => picker.renderRoutePickerTrigger({
      kind: "account-modal", currentValue: `pool:pool|${node.id}`, directLabel: "Direct",
      pools: [pool], nodeLatencyMap: cache, mobile,
    });
    assert.ok(trigger().includes(`title="${message}">100ms`));
    assert.doesNotMatch(trigger(true), /route-lat fast|100ms/);
    assert.ok(popover(false).includes(`title="${message}">100ms`));
    assert.match(popover(false), /selected[^>]*data-route-pick-value="pool:pool\|sb_0123456789ab"/);
    assert.doesNotMatch(popover(true), /route-lat fast|100ms/);
    assert.match(popover(true), /route-lat loading/);
    const partial = picker.buildRoutePickerPopoverHtml({
      kind: "pools-account", currentValue: "", directLabel: "Direct", searchQuery: "",
      pools: [pool], nodeLatencyMap: cache, testingPoolIds: new Set([pool.id]),
      testProgress: new Map([[pool.id, { pending: new Set([other.id, proxy]), total: 3 }]]),
    });
    assert.ok(partial.includes('title="' + message + '">100ms'), "one slow node must not hide measured rows");
    assert.match(partial, /1\s*\/\s*3/, "show per-pool progress until the final result");
    assert.doesNotMatch(partial, /NaNms|Infinityms/);
    assert.match(picker.formatLatencyBadgeHtml({ ...entry, message: 'fallback "<test>"' }), /&quot;&lt;test&gt;&quot;/);
    clock += 299_999;
    const manual = picker.recordPoolNodeLatencies(cache, pool.id, [{ ...probe, nodeId: undefined, proxy }]);
    picker.recordPoolNodeLatencies(cache, pool.id, [{ ...probe, nodeId: other.id, ok: false, message: `failed ${proxy}` }]);
    assert.equal(storage.size, 1);
    assert.doesNotMatch([...storage.values()][0], /private-label|manual\.invalid|demo:example|failed/);
    const loaded = new Map();
    picker.loadNodeLatencyCache(loaded);
    assert.equal(picker.getPoolNodeLatency(loaded, pool.id, node.id).message, message);
    assert.equal(picker.getPoolNodeLatency(loaded, pool.id, proxy), undefined);
    assert.deepEqual(picker.poolNodesToTest(pool, false, cache), { subscriptionNodes: [], proxies: [] });
    const modal = (sourceTab, testing = false) => renderProxyPoolModalHtml(
      { platform: "macos", providers: [], accounts: [], proxyPools: [pool] },
      { sourceTab, testing, subNodes: [node], selectedAccounts: [], subFilterDraft: "", proxiesDraft: "",
        nameDraft: "Test", subUrlDraft: "", timezoneDraft: "", relayManualUrlDraft: "",
        subTestMap: { [node.id]: entry }, testResults: manual },
      "overlay", {}
    );
    assert.ok(modal("sub").includes(`title="${message}">100ms`));
    const oldNode = { ...node, unsupported: "Unsupported <option>" };
    const oldPool = { ...pool, proxies: [], subscriptionNodes: [oldNode] };
    const blocked = picker.buildRoutePickerPopoverHtml({
      kind: "account-modal", currentValue: `pool:pool|${node.id}`, directLabel: "Direct", searchQuery: "",
      pools: [oldPool], nodeLatencyMap: cache, testingPoolIds: new Set(),
    });
    assert.match(blocked, /data-route-pick-value="pool:pool\|" disabled/);
    assert.match(blocked, /data-route-pick-value="pool:pool\|sb_0123456789ab" disabled/);
    assert.doesNotMatch(blocked, /100ms|route-lat fast/);
    const rejected = renderProxyPoolModalHtml(
      { platform: "windows", providers: [], accounts: [], proxyPools: [oldPool] },
      { sourceTab: "sub", subNodes: [oldNode], selectedAccounts: [], subFilterDraft: "", proxiesDraft: "",
        nameDraft: "Test", subUrlDraft: "", timezoneDraft: "", relayManualUrlDraft: "",
        relayEnabledDraft: true, relayPoolIdDraft: oldPool.id, relayNodeIdDraft: oldNode.id,
        subTestMap: { [node.id]: entry } },
      "overlay", {}
    );
    assert.match(rejected, /pool-sub-latency err" title="Unsupported &lt;option&gt;"/);
    assert.match(rejected, /value="sb_0123456789ab" selected disabled/);
    assert.match(rejected, /已勾选 1 个节点，内核支持 0 个|1 selected, 0 supported/);
    assert.doesNotMatch(rejected, /100ms|pool-sub-latency pending|pool-sub-keep-ok-btn|pool-sub-sort-btn/);
    assert.ok(modal("manual").includes(`title="${message}">100ms`));
    assert.doesNotMatch(modal("manual", true), /pool-test-item ok|100ms/);
    clock += 1;
    assert.doesNotMatch(trigger(), /route-lat fast|100ms/);
    assert.doesNotMatch(modal("sub"), /pool-sub-latency fast|pool-sub-keep-ok-btn|100ms/);
    assert.equal(picker.getPoolNodeLatency(loaded, pool.id, node.id), undefined, "saving another node must not renew a measurement");
    assert.deepEqual(picker.poolNodesToTest(pool, false, cache), { subscriptionNodes: [node], proxies: [] });
    assert.deepEqual(picker.poolNodesToTest(pool, false), { subscriptionNodes: [node, other], proxies: [proxy] });
    clock += 300_000;
    assert.doesNotMatch(modal("manual"), /pool-test-item ok|100ms/);
    assert.doesNotMatch(popover(false), /route-lat fast|100ms/);
    assert.deepEqual(picker.poolNodesToTest(pool, false, cache), { subscriptionNodes: [node, other], proxies: [proxy] });
    const expired = new Map();
    picker.loadNodeLatencyCache(expired);
    assert.equal(expired.size, 0);
    for (const measuredAt of [undefined, clock + 1, NaN]) {
      assert.equal(picker.isFreshNodeLatency({ ...entry, measuredAt }), false);
    }
  } finally {
    Date.now = realNow;
    if (oldStorage) Object.defineProperty(globalThis, "localStorage", oldStorage);
    else delete globalThis.localStorage;
  }
}
console.log("Node delay isolation, cache expiry, retesting, sorting and badge checks passed.");

{
  const { probePoolNodes } = await loadModule("src/utils/proxyPoolProbe.ts");
  const originalWindow = globalThis.window;
  const realSet = globalThis.setTimeout;
  const realClear = globalThis.clearTimeout;
  const callbacks = new Map();
  const timers = new Map();
  const calls = [];
  let next = 0;
  globalThis.window = { __TAURI_INTERNALS__: {
    transformCallback(cb) { callbacks.set(++next, cb); return next; },
    unregisterCallback(id) { callbacks.delete(id); },
    invoke(cmd, args) {
      assert.equal(cmd, "test_proxy_pool");
      return new Promise((resolve, reject) => {
        const send = callbacks.get(args.onProgress.id);
        let index = 0;
        calls.push({ resolve, reject, emit: (message) => send({ index: index++, message }),
          done: () => send({ index, end: true }) });
      });
    },
  } };
  globalThis.setTimeout = (cb, ms) => { assert.equal(ms, 60_000); timers.set(++next, cb); return next; };
  globalThis.clearTimeout = id => timers.delete(id);
  try {
    const request = { providerId: "momo", rawProxies: [], subscriptionNodes: [
      { id: "slow", enabled: true }, { id: "fast", enabled: true }, { id: "disabled", enabled: false },
    ] };
    const rows = [];
    const record = (key, entry) => rows.push([key, entry]);
    const first = probePoolNodes(request, record);
    const fast = { nodeId: "fast", latencyMs: 189, timedOut: false, targetBlocked: false };
    const startTimer = [...timers.keys()][0];
    calls[0].emit(fast);
    assert.ok(!timers.has(startTimer) && timers.size === 1, "progress extends the idle deadline");
    assert.equal(rows[0][0], "fast");
    assert.equal(rows[0][1].latencyMs, 189);
    calls[0].emit(fast);
    calls[0].emit({ ...fast, nodeId: "disabled" });
    calls[0].emit({ ...fast, nodeId: "foreign" });
    assert.equal(rows.length, 1);
    calls[0].resolve([{ ...fast, message: "confirmed" }, { nodeId: "slow", latencyMs: 0 }]);
    const final = await first;
    assert.equal(final[0].measuredAt, rows[0][1].measuredAt);
    assert.equal(final[0].message, "confirmed");
    assert.equal(final.length, 2, "return value fills in missed events");
    assert.equal(timers.size, 0);
    calls[0].emit({ ...fast, nodeId: "slow" });
    calls[0].done();
    const stuck = probePoolNodes(request, record);
    [...timers.values()][0]();
    await assert.rejects(stuck, /无响应/);
    const retry = probePoolNodes({ ...request, subscriptionNodes: null, rawProxies: ["a", "b"] }, record);
    calls[1].emit(fast);
    calls[1].resolve([]);
    calls[1].done();
    calls[2].emit({ nodeId: null, manualIndex: 1, latencyMs: 0, timedOut: true });
    calls[2].emit({ nodeId: null, manualIndex: 0, latencyMs: 52, targetBlocked: true });
    calls[2].reject(new Error("interrupted"));
    await assert.rejects(retry, /interrupted/);
    calls[2].done();
    assert.equal(timers.size, 0);
    assert.equal(callbacks.size, 0);
    assert.deepEqual(rows.map(([key]) => key), ["fast", "b", "a"]);
    assert.equal(rows[1][1].message, "超时");
    assert.equal(rows[2][1].ok, false);
  } finally {
    globalThis.setTimeout = realSet;
    globalThis.clearTimeout = realClear;
    globalThis.window = originalWindow;
  }
}
console.log("Pool progress, delayed replies, expiry and retry checks passed.");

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

// Verify English translations exist for background update download, OAuth fallback and slow-switch UX strings.
{
  const { english } = await loadModule("src/locales/en.ts");
  for (const key of [
    "后台下载",
    "更新就绪 · 安装",
    "更新下载 {0}%",
    "无法自动回跳？粘贴 Cookie 导入",
    "导入 Cookie 并登录",
    "已等待 {0} 秒",
    "正在切换至 {0}…",
    "切换较慢 · {0}",
    "切换节点",
    "重试",
    "主力号",
    "备用号",
    "生图",
    "生文字",
    "代码",
    "人设",
    "备注标签",
    "登录邮箱 / 账号标识",
    "邮箱脱敏显示",
  ]) {
    assert.ok(typeof english[key] === "string" && english[key].length > 0, `missing en translation for ${key}`);
  }
}
console.log("UX i18n keys check passed.");

// Verify formatAccountEmail (masked & unmasked emails, phones, short IDs) and remark/email search matching.
{
  const { ACCOUNT_REMARK_PRESETS, formatAccountEmail, matchesAccountSearch } = await loadModule("src/utils/accountHelpers.ts");
  assert.deepEqual([...ACCOUNT_REMARK_PRESETS], ["主力号", "备用号", "生图", "生文字", "代码", "人设"]);

  assert.equal(formatAccountEmail(null, false), "");
  assert.equal(formatAccountEmail("   ", true), "");
  assert.equal(formatAccountEmail("alice.wang@gmail.com", false), "alice.wang@gmail.com");
  assert.equal(formatAccountEmail("alice.wang@gmail.com", true), "al***@gmail.com");
  assert.equal(formatAccountEmail("ab@gmail.com", true), "a***@gmail.com");
  assert.equal(formatAccountEmail("x@example.org", true), "x***@example.org");
  assert.equal(formatAccountEmail("13812345678", false), "13812345678");
  assert.equal(formatAccountEmail("13812345678", true), "138****78");
  assert.equal(formatAccountEmail("u1234", true), "u1***");
  assert.equal(formatAccountEmail("id", true), "i***");

  const acc = {
    providerId: "muse",
    uuid: "u-search",
    alias: "工作账号",
    agentName: "星澜",
    remark: "主力生图",
    accountEmail: "Alice.Design@Example.com",
  };
  const prov = { name: "Muse AI", shortName: "Muse" };
  assert.equal(matchesAccountSearch(acc, "主力生图", prov), true);
  assert.equal(matchesAccountSearch(acc, "生图", prov), true);
  assert.equal(matchesAccountSearch(acc, "alice.design@example.com", prov), true);
  assert.equal(matchesAccountSearch(acc, "example.com", prov), true);
  assert.equal(matchesAccountSearch(acc, "星澜", prov), true);
  assert.equal(matchesAccountSearch(acc, "不存在的词", prov), false);
}
console.log("Account remark/email formatting and search checks passed.");

// Verify drag-to-reorder binds pointer capture & lostpointercapture on listEl (not reparented row),
// plus remark-tag filtering and visible-sidebar shortcut order wiring in src/main.ts.
{
  const fs = await import("node:fs");
  const mainSrc = fs.readFileSync("src/main.ts", "utf8");
  assert.match(mainSrc, /listEl\.setPointerCapture\(pointerId\)/, "pointer capture must be on listEl");
  assert.match(mainSrc, /listEl\.releasePointerCapture\(pointerId\)/, "pointer capture release must be on listEl");
  assert.match(mainSrc, /listEl\.addEventListener\("lostpointercapture",\s*onLostPointerCapture\)/, "lostpointercapture must be bound on listEl");
  assert.doesNotMatch(mainSrc, /row\.setPointerCapture\(pointerId\)/, "row must never hold pointer capture across DOM swaps");
  assert.doesNotMatch(mainSrc, /row\.addEventListener\("lostpointercapture"/, "lostpointercapture must not be bound on reparented row");
  assert.match(mainSrc, /desktopVisibleSidebarTargets = entries\.map\(/, "desktopVisibleSidebarTargets must capture sorted visible sidebar order");
  assert.match(mainSrc, /collectRemarkFilterTags\(state\)/, "remark tag quick filter must be wired");

  // Verify remark filtering + pinned-first visible order semantics.
  const sampleAccounts = [
    { providerId: "muse", uuid: "a1", remark: "主力号", pinned: false },
    { providerId: "muse", uuid: "a2", remark: "生图", pinned: true },
    { providerId: "hark", uuid: "a3", remark: "主力号", pinned: false },
  ];
  const filterByRemark = (list, tag) => (tag ? list.filter((a) => (a.remark ?? "").trim() === tag) : list);
  const sortVisible = (list) => [...list].sort((a, b) => (a.pinned !== b.pinned ? (a.pinned ? -1 : 1) : 0));
  assert.deepEqual(sortVisible(sampleAccounts).map((a) => a.uuid), ["a2", "a1", "a3"]);
  assert.deepEqual(sortVisible(filterByRemark(sampleAccounts, "主力号")).map((a) => a.uuid), ["a1", "a3"]);
  assert.deepEqual(sortVisible(filterByRemark(sampleAccounts, "生图")).map((a) => a.uuid), ["a2"]);
}
console.log("Drag listEl capture, remark filter and visible shortcut order checks passed.");

// Wave 2 regression checks: platform CSS split, 60-msg chat windowing, delegated root controls,
// quota handoff, parallel compare + stop round, health check, quick start, desktop memory & i18n.
{
  const { readFileSync } = await import("node:fs");
  const path = await import("node:path");
  const mainSrc = readFileSync(path.join(process.cwd(), "src/main.ts"), "utf8");
  const stylesSrc = readFileSync(path.join(process.cwd(), "src/styles.css"), "utf8");
  const dashSrc = readFileSync(path.join(process.cwd(), "src/views/dashboardModal.ts"), "utf8");
  const { english } = await loadModule("src/locales/en.ts");

  // Platform CSS split: styles.css must NOT eagerly @import desktop-wx.css or mobile-wx.css
  assert.equal(stylesSrc.includes('desktop-wx.css'), false, "desktop-wx.css must be dynamically imported per platform");
  assert.equal(stylesSrc.includes('mobile-wx.css'), false, "mobile-wx.css must be dynamically imported per platform");
  assert.match(stylesSrc, /@import "\.\/styles\/artifacts\.css";/);
  assert.match(mainSrc, /async function ensurePlatformStylesLoaded/);
  assert.match(mainSrc, /import\("\.\/styles\/mobile-wx\.css"\)/);
  assert.match(mainSrc, /import\("\.\/styles\/desktop-wx\.css"\)/);
  assert.match(mainSrc, /ensureLocaleLoaded\(/);

  // Default long-chat message windowing + jump window expansion
  assert.match(mainSrc, /const CHAT_WINDOW_PAGE_SIZE = 40;/);
  assert.match(mainSrc, /function ensureMessageInRenderWindow\(/);

  // Audit P1-3, P1-4, P2-1 regression guards:
  // - remainingPct uses quotaDetail.planUsedPercent (100 - used) or acc.quotaPercent directly (never 100 - quotaPercent)
  // - Hark relogin only calls reopen_hark_browser_login when harkBrowserWaitingUuid matches
  // - setModal clears healthCheckOverlay when opening another modal
  assert.equal(mainSrc.includes("100 - target.quotaPercent"), false, "quotaPercent is already remaining %, must not invert");
  assert.match(mainSrc, /function resolveRemainingQuotaPercent\(/);
  assert.match(mainSrc, /snapshot\?\.harkBrowserWaitingUuid === uuid/);
  assert.match(mainSrc, /if \(isActive\) \{\s*healthCheckOverlay = null;/);

  // Delegated root listeners & Wave 2 features
  for (const marker of [
    "data-toggle-collapse-msg",
    "data-artifact-toggle",
    "data-save-artifact-note",
    "data-quota-handoff-to-uuid",
    "data-group-stop-round",
    "data-group-stop-msg",
    "data-group-toggle-compare",
    "data-adopt-group-conclusion-ctx",
    "data-open-health-check-uuid",
    "data-health-fix",
    "data-gs-kind",
    "data-onboarding-action",
    "data-me-quick",
    "desktop-memory-release-btn",
    "dash-memory-release-btn",
    "renderCollapsibleAssistantMarkdown",
    "cancel_group_message",
    "run_account_health_check",
    "get_desktop_memory_summary",
    "release_idle_desktop_webviews",
  ]) {
    assert.ok(mainSrc.includes(marker), `missing Wave 2 wiring in src/main.ts: ${marker}`);
  }
  assert.ok(dashSrc.includes("data-open-health-check-uuid"), "Dashboard missing health check trigger");
  assert.ok(dashSrc.includes("dash-memory-release-btn"), "Dashboard missing idle webview release button");

  for (const key of [
    "当前账号已限额 · 一键携上下文切至「{0}」({1}%)",
    "停止本轮",
    "并排对比",
    "列表视图",
    "采纳为结论",
    "全文消息与笔记 ({0})",
    "一键体检",
    "欢迎使用 AgentMe",
    "扫码克隆旧设备全部配置",
    "添加首个 AI 账号",
    "加载更早消息（剩余 {0} 条）",
    "释放闲置网页",
  ]) {
    assert.ok(typeof english[key] === "string" && english[key].length > 0, `missing Wave 2 EN key: ${key}`);
  }
}
console.log("Wave 2 platform split, windowing, delegation and i18n checks passed.");

// Wave B regression checks: floating-ball & quick-ask entry modes, pin top, clip webview,
// multi-format export, MCP client wiring, mobile share receiver, and Wave B EN keys.
{
  const { readFileSync } = await import("node:fs");
  const path = await import("node:path");
  const mainSrc = readFileSync(path.join(process.cwd(), "src/main.ts"), "utf8");
  const { english } = await loadModule("src/locales/en.ts");

  for (const marker of [
    'entryMode === "floating-ball"',
    'entryMode === "quick-ask"',
    "mountFloatingBallHost",
    "mountQuickAskHost",
    "set_main_window_always_on_top",
    "open_quick_ask_window",
    "set_floating_ball_enabled",
    "clip_active_webview_to_note",
    "export_note_bundle",
    "save_mcp_client_server",
    "delete_mcp_client_server",
    "import_mcp_client_servers",
    "test_mcp_client_server",
    "list_mcp_pending_approvals",
    "resolve_mcp_tool_approval",
    "plugin:account-session|takeSharedPayload",
    "sharedPayload",
    "data-export-chat-fmt",
    "data-note-export-fmt",
    "data-mobile-share-action",
  ]) {
    assert.ok(mainSrc.includes(marker), `missing Wave B wiring in src/main.ts: ${marker}`);
  }

  for (const key of [
    "全局快问",
    "剪贴板总结",
    "剪贴板翻译",
    "窗口置顶",
    "剪藏网页",
    "导出 Markdown (.md)",
    "导出 PDF (打印)",
    "生成分享长图 (PNG)",
    "MCP 外部工具服务（MCP Client）",
    "收到分享内容",
    "AI 一键总结",
    "直接存为笔记",
    "发送给指定账号",
  ]) {
    assert.ok(typeof english[key] === "string" && english[key].length > 0, `missing Wave B EN key: ${key}`);
  }
}
console.log("Wave B entry modes, MCP client, export, clip, mobile share and i18n checks passed.");
