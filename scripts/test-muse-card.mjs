import assert from "node:assert/strict";
import { build } from "vite";

// Load the actual TypeScript helpers, following test-account-switch.mjs.
globalThis.document = { documentElement: {} };
globalThis.localStorage = { getItem: () => "zh-CN" };
const [result] = await build({
  configFile: false, logLevel: "error",
  build: {
    write: false,
    lib: { entry: "src/museCard/model.ts", formats: ["es"] },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
const { projectCard, reconcileSlots, promote, isCached, cardPublisher } =
  await import("data:text/javascript;base64," + Buffer.from(result.output[0].code).toString("base64"));

const now = Date.now();
const make = (uuid, values = {}) => ({
  providerId: "muse", uuid, alias: "Private alias", agentName: "Seed",
  authState: "authenticated", quotaPercent: 3,
  proxyUrl: "https://user:secret@example.invalid:1234",
  cookieExpiresAtMs: 42, avatarUrl: "data:image/webp;base64,YWJj",
  quotaDetail: { planLabel: "周限额", planValue: "已使用 3%", planUsedPercent: 3,
    planSubtext: "每周限额将在12月31日 20:00重置", observedAtMs: now },
  ...values,
});
const state = {
  platform: "macos", providers: [{ id: "muse", enabled: true }],
  activeAccount: { providerId: "muse", uuid: "b" }, switchingAccount: { providerId: "muse", uuid: "c" },
  accounts: [make("a"), make("b", {proxyPoolId: "pool"}), make("c", {
    alias: "person@private.invalid", agentName: "", avatarUrl: "https://example.invalid/photo",
    authState: "logged_out",
  }), make("d", {providerId:"hark"}), make("e", { quotaDetail:null, quotaPercent:0 })],
  activeRoutes: [{providerId:"muse", uuid:"b", poolId:"pool", nodeId:"n", displayLabel:"Work · Tokyo",
    actualProxy:"https://secret@example.invalid", failoverActive:true}],
  proxyPools:[{id:"pool", name:"Work", subscriptionNodes:[{id:"n", name:"Tokyo", enabled:true}]}],
  groupChats:[{messages:[{text:"PRIVATE CHAT"}]}], settings:{password:"PRIVATE"},
};
const view = projectCard(state, "dark");
assert.equal(view.activeUuid, "b");
assert.equal(view.theme, "dark");
assert.deepEqual(view.sessions.map(s => s.uuid), ["a", "b", "c", "e"]);
const [a,b,c,e] = view.sessions;
const counted = projectCard(state, "light", id => ({ a: 7, b: 110, c: 8, e: NaN })[id]);
assert.deepEqual(counted.sessions.map(s => s.unread ?? 0), [7, 100, 0, 0]);
assert.deepEqual(view.sessions.map(s => s.unread ?? 0), [0, 0, 0, 0]);
assert.notEqual(a.name, b.name);
assert.equal(a.percent, 97);
assert.equal(a.value, "97%");
assert.equal(a.reset, "12月31日 20:00");
assert.equal(a.resetAt, null);
assert.equal(b.node, "Tokyo · 容灾");
assert.equal(a.node, "独立代理");
assert.equal(a.avatar, state.accounts[0].avatarUrl);
assert.equal(c.offline, true);
assert.equal(c.percent, null);
assert.equal(c.avatar, null);
assert.equal(e.percent, 0);
assert.equal(e.value, "0%");
assert.doesNotMatch(JSON.stringify(view), /PRIVATE|private\.invalid|secret|example\.invalid|cookie|Private alias|proxyUrl|actualProxy/);
assert.equal(isCached(a, now + 899999), false);
assert.equal(isCached(a, now + 900000), true);
assert.equal(isCached(e, now), true);
assert.equal(isCached(c, now), false);
assert.equal(isCached({...a, observedAt:now+6000}, now), true);

const project = (props, extra={}) => projectCard({...state,...extra,accounts:[make("b", props)]},"light").sessions[0];
assert.equal(project({quotaDetail:null, quotaPercent:null}).value,"—");
assert.equal(project({quotaDetail:null, quotaPercent:72}).percent,72);
const exact = now + 131580000;
assert.equal(project({quotaDetail:{...make("b").quotaDetail, planResetAtMs:exact}}).resetAt,exact);
assert.equal(project({quotaDetail:{...make("b").quotaDetail,planResetAtMs:NaN}}).resetAt,null);
assert.equal(project({authState:"logged_out",quotaDetail:{...make("b").quotaDetail,planResetAtMs:exact}}).resetAt,null);
const fromText = text => project({quotaDetail:null, quotaPercent:null, quotaText:text});
assert.equal(fromText("剩余额度 5600").value, "5600");
assert.equal(fromText("剩余 17 %").value, "17%");
assert.equal(fromText("剩余 17 ％").percent, 17);
assert.equal(fromText("已使用 90%").value, "—");
assert.equal(fromText("剩余 0").value, "0");
assert.equal(fromText("42% remaining").value, "42%");
assert.equal(fromText("100,200 tokens left").value, "100,200");
assert.equal(project({quotaDetail:{planValue:"无限额度",planUsedPercent:null},quotaPercent:null}).value,"∞");
assert.equal(project({agentName:"", autoAlias:true, alias:"+1 202-555-0179"}).name, "Muse 1");
assert.equal(project({avatarUrl:"data:image/svg+xml;base64,YWJj"}).avatar,null);
assert.equal(project({avatarUrl:"data:image/png;base64,!"}).avatar,null);
assert.equal(project({proxyPoolId:"pool",proxyPoolNodeId:"manual:private"}).node, "手动节点 · 容灾");
assert.equal(project({proxyPoolId:"gone"}).node, "节点不可用");
assert.equal(project({proxyUrl:null}).node, "跟随系统");
assert.equal(project({proxyPoolId:"pool"},{proxyPools:[{id:"pool",subscriptionNodes:[{id:"n",name:"https://u:p@example.invalid",enabled:true}]}]}).node, "代理池 · 容灾");
for (const name of ["[2001:db8::1]", "2001:db8::1", "JP 1-202-555-0179", "JP token=example", "SG password: example"]) {
  const proxyPools = [{ id: "pool", subscriptionNodes: [{ id: "n", name, enabled: true }] }];
  const redacted = project({ proxyPoolId: "pool", agentName: name }, { proxyPools });
  assert.equal(redacted.node, "代理池 · 容灾");
  assert.equal(redacted.name, "Muse 1");
}
const extra = project({quotaDetail: {planValue:"用尽",planUsedPercent:100,extraLabel:"额外",
  extraUsedPercent:30,extraSubtext:"从不过期",planSubtext:"约 2 小时后重置"}});
assert.deepEqual([extra.value,extra.percent,extra.extra,extra.reset], ["70%",70,true,"约 2 小时后"]);
const partial = project({quotaDetail:{planUsedPercent:100,planValue:"用尽",extraLabel:"额外",
  extraUsedPercent:null,extraValue:"已使用 5%（剩余 12 亿个口令）"}});
assert.equal(partial.value, "12 亿");
assert.equal(projectCard({...state, providers:[{id:"muse",enabled:false}]}, "light").sessions.length,0);
assert.equal(projectCard({...state, activeAccount:{providerId:"hark",uuid:"a"}}, "light").activeUuid,null);

const original = reconcileSlots([], view);
assert.deepEqual(original,["b","a","c","e"]);
const swapped = promote(original,"c");
assert.deepEqual(swapped,["c","a","b","e"]);
assert.deepEqual(original,["b","a","c","e"]);
assert.deepEqual(promote(swapped, "missing"), swapped);
assert.deepEqual(promote(swapped, "b"), original);
assert.deepEqual(reconcileSlots(swapped,{...view,activeUuid:"e",sessions:[b,a,e,c]}),swapped);
assert.deepEqual(reconcileSlots(swapped,{...view,sessions:[a,b,e,{uuid:"x"}]}),["b","a","e","x"]);
assert.deepEqual(reconcileSlots(original,{...view,sessions:[]}),[]);
assert.deepEqual(reconcileSlots([],{...view,sessions:[e]}),["e"]);

// A stream of metadata updates should send only changed display data, in order.
let current = view;
const sends = [];
const completions = [];
const publisher = cardPublisher(() => current, snapshot => {
  sends.push(snapshot);
  return new Promise(done => completions.push(done));
});
const tick = () => new Promise(done => setTimeout(done, 10));
publisher.refresh();
await tick();
assert.equal(sends.length, 0);
publisher.ready();
await tick();
assert.equal(sends.length, 1);
current = {...view, activeUuid:"c"};
publisher.refresh();
current = {...view, activeUuid:"e"};
publisher.refresh();
completions.shift()();
await tick();
assert.deepEqual(sends.map(s=>s.activeUuid),["b","e"]);
completions.shift()();
await tick();
publisher.refresh();
await tick();
assert.equal(sends.length,2);
publisher.closed();
current=view;
publisher.refresh();
await tick();
assert.equal(sends.length,2);
publisher.ready();
await tick();
assert.equal(sends.at(-1).activeUuid,"b");
completions.shift()();
publisher.closed();
console.log("Muse card projection, privacy, stale quota, two-way swaps and ordered updates passed");
