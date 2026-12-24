// node scripts/test-route-selection.mjs — synthetic inputs only, no services.
import assert from "node:assert/strict";
import { build } from "vite";

async function load(entry) {
  const [bundle] = await build({
    configFile: false, logLevel: "error",
    build: { write: false, lib: { entry, formats: ["es"] },
      rollupOptions: { output: { inlineDynamicImports: true } } },
  });
  return import(`data:text/javascript;base64,${Buffer.from(bundle.output[0].code).toString("base64")}`);
}

globalThis.document = { documentElement: {} };
const picker = await load("src/views/routePicker.ts");
const { poolRevision, AccountRouteChecks } = await load("src/utils/routeChecks.ts");
const now = Date.now();
const pool = {
  id: "test", name: "Fixture", updatedAtMs: now - 10, subscriptionUpdatedAtMs: now - 20,
  proxies: ["http://manual.invalid:8080"],
  subscriptionNodes: [{ id: "sb_0123456789ab", name: "Sample", protocol: "ss", enabled: true }],
};
const cache = new Map();
const node = pool.subscriptionNodes[0];
picker.recordPoolNodeLatencies(cache, pool.id, [
  { nodeId: node.id, proxy: node.name, ok: true, latencyMs: 7, message: "204" },
  { proxy: pool.proxies[0], ok: true, latencyMs: 20, message: "204" },
]);
const options = { currentValue: "pool:test|", pools: [pool], nodeLatencyMap: cache,
  directLabel: "Direct", kind: "account-modal", searchQuery: "", testingPoolIds: new Set() };
const display = (changes = {}) => picker.describeCurrentRouteSelection({ ...options, ...changes });
assert.match(display().label, /智能优选|Smart selection/);
assert.equal(display().latency, undefined, "a 204 delay must never stand in for account health");
assert.equal(display({ currentValue: `pool:test|${node.id}` }).latency.latencyMs, 7);
assert.match(display({ mobile: true }).label, /仅手动节点|manual nodes only/);
assert.match(display({ pools: [{ ...pool, dynamicRotating: true }] }).label, /动态轮换|Rotation/);
assert.notEqual(display({ pools: [] }).label, "Direct");
const popover = picker.buildRoutePickerPopoverHtml(options);
assert.doesNotMatch(popover.match(/data-route-pick-value="pool:test\|"[^]*?<\/button>/)?.[0] ?? "", /7ms|20ms/);
assert.match(popover, /7ms/);
assert.match(popover, /20ms/);
const mobile = picker.buildRoutePickerPopoverHtml({ ...options, mobile: true });
assert.doesNotMatch(mobile, /7ms/);
assert.match(mobile, /20ms/);
assert.match(picker.buildRoutePickerPopoverHtml({ ...options, mobile: true,
  pools: [{ ...pool, proxies: [] }] }), /data-route-pick-value="pool:test\|" disabled/);

const run = { revision: poolRevision(pool) };
const active = new Map([[pool.id, run]]);
picker.reconcilePoolMeasurements([pool], cache, active);
assert.equal(cache.size, 2);
const edited = { ...pool, subscriptionUpdatedAtMs: now + 1 };
picker.reconcilePoolMeasurements([edited], cache, active);
assert.equal(cache.size, 0);
assert.equal(run.cancelled, true);
picker.reconcilePoolMeasurements([pool], cache, active);
assert.equal(run.cancelled, true, "restoring a configuration cannot revive its pending probe");

const account = { providerId: "muse", uuid: "sample", proxyPoolId: pool.id };
const snapshot = { accounts: [account], proxyPools: [pool], activeRoutes: [] };
const checks = new AccountRouteChecks();
checks.sync(snapshot, assert.fail);
const current = checks.begin(account);
checks.sync({ ...snapshot, proxyPools: [edited] }, () => {});
assert.equal(current(), false, "a subscription refresh also invalidates the provider check");
console.log("Smart selection, mobile limits, rotating routes and stale result checks passed.");
