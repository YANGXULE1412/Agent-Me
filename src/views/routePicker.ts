import { escapeHtml, t, tHtml } from "../i18n";
import type { ProxyPoolNodeTestResult, ProxyPoolSubLatency } from "../state/uiTypes";
import type { ProxyPool, SubscriptionNode } from "../types";
import { redactProxyCredentialsInText, sanitizeProxyDisplay } from "../utils/accountHelpers";
import { poolRevision } from "../utils/routeChecks";

// v4 discards pre-Mihomo measurements and expires stale health checks.
const NODE_LATENCY_CACHE_KEY = "agentme.poolNodeLatency.v4";
const NODE_LATENCY_TTL_MS = 5 * 60 * 1000;
const SUBSCRIPTION_CACHE_KEY = /^[\w-]+:sb_[0-9a-f]{12}$/;
const SAFE_DELAY_MESSAGE = /^(?:Mihomo 统一延迟 · https:\/\/(?:www\.gstatic\.com|cp\.cloudflare\.com) · \d+ms|Mihomo 未启动 · 备用测速 · 延迟 \d+ms)(?:（已绕过 TUN）)?$/;

export function isFreshNodeLatency(entry: ProxyPoolSubLatency | undefined, now = Date.now()): entry is ProxyPoolSubLatency {
  return !!entry && Number.isFinite(entry.measuredAt) &&
    entry.measuredAt <= now && now - entry.measuredAt < NODE_LATENCY_TTL_MS;
}

export function isUsableNodeLatency(entry: Pick<ProxyPoolSubLatency, "ok" | "latencyMs" | "targetBlocked">): boolean {
  return entry.ok && !entry.targetBlocked && Number.isFinite(entry.latencyMs) && entry.latencyMs > 0;
}

// Only persist stable subscription IDs and known probe summaries. Manual URLs,
// node labels and arbitrary diagnostics can contain credentials or private hosts.
function storedNodeLatency(key: string, entry: ProxyPoolSubLatency, now: number): ProxyPoolSubLatency | undefined {
  if (!SUBSCRIPTION_CACHE_KEY.test(key) || !isFreshNodeLatency(entry, now)) return;
  const { ok, latencyMs, targetBlocked, measuredAt, message } = entry;
  if (typeof ok !== "boolean" || !Number.isFinite(latencyMs)) return;
  return {
    ok, latencyMs, targetBlocked: Boolean(targetBlocked), measuredAt,
    message: typeof message === "string" && SAFE_DELAY_MESSAGE.test(message) ? message : "",
  };
}

export function loadNodeLatencyCache(target: Map<string, ProxyPoolSubLatency>): void {
  try {
    const raw = localStorage.getItem(NODE_LATENCY_CACHE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as Record<string, ProxyPoolSubLatency>;
    if (!parsed || typeof parsed !== "object") return;
    const now = Date.now();
    for (const [k, v] of Object.entries(parsed)) {
      const entry = storedNodeLatency(k, v, now);
      if (entry) target.set(k, entry);
    }
  } catch {
    // ignore storage errors
  }
}

export function saveNodeLatencyCache(source: Map<string, ProxyPoolSubLatency>): void {
  try {
    const now = Date.now();
    const obj: Record<string, ProxyPoolSubLatency> = {};
    let count = 0;
    for (const [k, v] of source.entries()) {
      if (count >= 600) break;
      const entry = storedNodeLatency(k, v, now);
      if (!entry) continue;
      obj[k] = entry;
      count += 1;
    }
    localStorage.setItem(NODE_LATENCY_CACHE_KEY, JSON.stringify(obj));
  } catch {
    // ignore storage errors
  }
}

export function recordPoolNodeLatencies(
  target: Map<string, ProxyPoolSubLatency>,
  poolId: string | null,
  results: (ProxyPoolNodeTestResult & { measuredAt?: number })[]
) {
  const now = Date.now();
  const rows = results.map(({ nodeId, proxy, ok, latencyMs, targetBlocked, message, measuredAt = now }) => {
    const entry = { ok, latencyMs, targetBlocked, message: redactProxyCredentialsInText(message), measuredAt };
    // For subscription results, proxy is a display label, not another node key.
    const key = nodeId || proxy;
    if (poolId && key) target.set(`${poolId}:${key}`, entry);
    return { ...entry, nodeId, proxy };
  });
  if (poolId && results.some((r) => r.nodeId)) saveNodeLatencyCache(target);
  return rows;
}

export function getPoolNodeLatency(
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>,
  poolId: string,
  optKey: string
): ProxyPoolSubLatency | undefined {
  const entry = nodeLatencyMap.get(`${poolId}:${optKey}`);
  return isFreshNodeLatency(entry) ? entry : undefined;
}

// An in-place edit may keep both the pool ID and subscription node IDs. Drop
// partial rows as well as the final reply from a previous configuration.
export function reconcilePoolMeasurements(
  pools: ProxyPool[],
  cache: Map<string, ProxyPoolSubLatency>,
  running: Map<string, { revision: string; cancelled?: boolean }>
): void {
  const current = new Map(pools.map((pool) => [pool.id, pool]));
  for (const [id, run] of running) {
    const pool = current.get(id);
    if (!pool || run.revision !== poolRevision(pool)) run.cancelled = true;
  }
  let changed = false;
  for (const [key, entry] of cache) {
    const poolId = key.slice(0, key.indexOf(":"));
    const pool = current.get(poolId);
    if (!pool || running.get(poolId)?.cancelled ||
        entry.measuredAt < Math.max(pool.updatedAtMs ?? 0, pool.subscriptionUpdatedAtMs ?? 0)) {
      cache.delete(key);
      changed = true;
    }
  }
  if (changed) saveNodeLatencyCache(cache);
}

export function automaticPoolLabel(pool: ProxyPool, mobile = false): string {
  const mode = pool.dynamicRotating ? t("动态轮换") : t("智能优选");
  return mobile && pool.proxies.length
    ? t("{0} · {1}（仅手动节点）", mode, pool.name)
    : `${mode} · ${pool.name}`;
}

export function poolNodesToTest(pool: ProxyPool, mobile: boolean, cache?: Map<string, ProxyPoolSubLatency>) {
  const needsTest = (key: string) => !cache || !getPoolNodeLatency(cache, pool.id, key);
  return {
    subscriptionNodes: mobile ? [] : (pool.subscriptionNodes ?? []).filter((n) => n.enabled && !n.unsupported && needsTest(n.id)),
    proxies: pool.proxies.filter(needsTest),
  };
}

export function compareNodeOptionsByLatency<
  T extends { optKey: string; label: string; unsupported?: string | null },
>(a: T, b: T, poolId: string, nodeLatencyMap: Map<string, ProxyPoolSubLatency>): number {
  const rank = (item: T): number => {
    // 内核不支持的节点永远用不了，排在最后。
    if (item.unsupported) return 3_000_000;
    const lat = getPoolNodeLatency(nodeLatencyMap, poolId, item.optKey);
    if (!lat) return 1_000_000;
    if (isUsableNodeLatency(lat)) return lat.latencyMs;
    return 2_000_000;
  };
  const ra = rank(a);
  const rb = rank(b);
  if (ra !== rb) return ra - rb;
  return a.label.localeCompare(b.label);
}

export function getPoolBestLatency(
  pool: ProxyPool,
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>,
  manualOnly = false
): ProxyPoolSubLatency | undefined {
  let best: ProxyPoolSubLatency | undefined;
  for (const n of manualOnly ? [] : pool.subscriptionNodes ?? []) {
    if (!n.enabled || n.unsupported) continue;
    const lat = getPoolNodeLatency(nodeLatencyMap, pool.id, n.id);
    if (lat && isUsableNodeLatency(lat) && (!best || lat.latencyMs < best.latencyMs)) {
      best = lat;
    }
  }
  for (const p of pool.proxies) {
    const lat = getPoolNodeLatency(nodeLatencyMap, pool.id, p);
    if (lat && isUsableNodeLatency(lat) && (!best || lat.latencyMs < best.latencyMs)) {
      best = lat;
    }
  }
  return best;
}

export function formatLatencyBadgeHtml(
  lat: ProxyPoolSubLatency | undefined,
  testing = false,
  placeholder = "--"
): string {
  if (testing) {
    return `<span class="route-lat loading">${tHtml("测速中")}</span>`;
  }
  if (!isFreshNodeLatency(lat)) {
    return `<span class="route-lat muted">${escapeHtml(placeholder)}</span>`;
  }
  const msg = redactProxyCredentialsInText(lat.message);
  if (lat.targetBlocked) {
    return `<span class="route-lat warn" title="${escapeHtml(msg)}">${tHtml("受限")}</span>`;
  }
  if (!isUsableNodeLatency(lat)) {
    // 只有真的超时才写「超时」；被服务器断开、内核不支持等写明原因，悬停可看完整说明。
    const label = msg.startsWith("不支持") ? t("不支持") : msg.includes("超时") ? t("超时") : t("不可用");
    return `<span class="route-lat fail" title="${escapeHtml(msg)}">${escapeHtml(label)}</span>`;
  }
  const cls = lat.latencyMs < 250 ? "fast" : lat.latencyMs < 800 ? "med" : "slow";
  return `<span class="route-lat ${cls}" title="${escapeHtml(msg || `${lat.latencyMs}ms`)}">${lat.latencyMs}ms</span>`;
}

/** 节点行右侧的标记：内核不支持的节点不看测速结果，直接写明原因。 */
export function formatNodeBadgeHtml(
  unsupported: string | null | undefined,
  lat: ProxyPoolSubLatency | undefined,
  testing = false
): string {
  if (unsupported) {
    return `<span class="route-lat fail" title="${escapeHtml(unsupported)}">${tHtml("不支持")}</span>`;
  }
  return formatLatencyBadgeHtml(lat, testing);
}

export { isDesktopOnlyRoute } from "../utils/routeChecks";

export interface RouteDisplayInfo {
  label: string;
  latency?: ProxyPoolSubLatency;
}

export function describeCurrentRouteSelection(opts: {
  currentValue: string;
  pools: ProxyPool[];
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>;
  directLabel: string;
  customLabel?: string;
  hasInvalidPinnedNode?: boolean;
  mobile?: boolean;
}): RouteDisplayInfo {
  const {
    currentValue,
    pools,
    nodeLatencyMap,
    directLabel,
    customLabel,
    hasInvalidPinnedNode = false,
  } = opts;
  if (hasInvalidPinnedNode) {
    return { label: t("已失效固定节点（需重选）") };
  }
  if (currentValue === "direct") {
    return { label: directLabel };
  }
  if (currentValue === "custom") {
    return { label: customLabel || t("手动填写代理地址…") };
  }
  if (currentValue.startsWith("pool:")) {
    const rest = currentValue.slice("pool:".length);
    const sep = rest.indexOf("|");
    const poolId = sep >= 0 ? rest.slice(0, sep) : rest;
    const nodeId = sep >= 0 ? rest.slice(sep + 1) : "";
    const pool = pools.find((p) => p.id === poolId);
    if (pool) {
      if (!nodeId) {
        // The minimum 204 latency is not the account's actual provider latency.
        return { label: automaticPoolLabel(pool, opts.mobile) };
      }
      if (nodeId.startsWith("manual:")) {
        const proxyAddr = nodeId.slice("manual:".length);
        return {
          label: t("[手动] {0}", sanitizeProxyDisplay(proxyAddr)),
          latency: getPoolNodeLatency(nodeLatencyMap, pool.id, proxyAddr),
        };
      }
      const sub = (pool.subscriptionNodes ?? []).find((n) => n.id === nodeId);
      if (sub) {
        return {
          label: `[${sub.protocol.toUpperCase()}] ${sub.name}`,
          latency: sub.enabled && !sub.unsupported && !opts.mobile
            ? getPoolNodeLatency(nodeLatencyMap, pool.id, sub.id)
            : undefined,
        };
      }
    }
    return { label: t("代理池或节点不可用") };
  }
  return { label: directLabel };
}

export function renderRoutePickerTrigger(opts: {
  id?: string;
  kind: "pools-account" | "account-modal";
  providerId?: string;
  uuid?: string;
  currentValue: string;
  pools: ProxyPool[];
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>;
  directLabel: string;
  customLabel?: string;
  hasInvalidPinnedNode?: boolean;
  mobile?: boolean;
  disabled?: boolean;
  extraClass?: string;
}): string {
  const info = describeCurrentRouteSelection(opts);
  return `
    <button
      ${opts.id ? `id="${escapeHtml(opts.id)}"` : ""}
      class="route-picker-trigger ${opts.extraClass ?? ""}"
      type="button"
      data-route-picker-trigger="1"
      data-route-picker-kind="${escapeHtml(opts.kind)}"
      ${opts.providerId ? `data-route-provider="${escapeHtml(opts.providerId)}"` : ""}
      ${opts.uuid ? `data-route-uuid="${escapeHtml(opts.uuid)}"` : ""}
      data-current-value="${escapeHtml(opts.currentValue)}"
      data-direct-label="${escapeHtml(opts.directLabel)}"
      aria-haspopup="listbox"
      ${opts.disabled ? "disabled" : ""}
    >
      <span class="route-picker-trigger-label" title="${escapeHtml(info.label)}">${escapeHtml(info.label)}</span>
      ${info.latency ? formatLatencyBadgeHtml(info.latency, false, "") : ""}
      <span class="route-picker-caret" aria-hidden="true">▾</span>
    </button>
  `;
}

export function buildRoutePickerPopoverHtml(opts: {
  kind: "pools-account" | "account-modal";
  currentValue: string;
  directLabel: string;
  customUrl?: string;
  hasInvalidPinnedNode?: boolean;
  mobile?: boolean;
  searchQuery: string;
  pools: ProxyPool[];
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>;
  testingPoolIds: Set<string>;
  testProgress?: ReadonlyMap<string, { pending: ReadonlySet<string>; total: number }>;
}): string {
  const {
    kind,
    currentValue,
    directLabel,
    customUrl,
    hasInvalidPinnedNode = false,
    searchQuery,
    pools,
    nodeLatencyMap,
    testingPoolIds,
  } = opts;
  const mobile = Boolean(opts.mobile);
  const q = searchQuery.trim().toLowerCase();
  const isAnyTesting = testingPoolIds.size > 0;
  const progressLabel = (id: string) => {
    const progress = opts.testProgress?.get(id);
    return progress?.total ? `${progress.total - progress.pending.size}/${progress.total}` : tHtml("测速中…");
  };

  const matches = (label: string, extra = ""): boolean => {
    if (!q) return true;
    return label.toLowerCase().includes(q) || extra.toLowerCase().includes(q);
  };

  const sections: string[] = [];

  if (matches(directLabel, "direct 直连")) {
    const sel = currentValue === "direct";
    sections.push(`
      <button type="button" class="route-picker-opt ${sel ? "selected" : ""}" data-route-pick-value="direct">
        <span class="route-picker-opt-check">${sel ? "✓" : ""}</span>
        <span class="route-picker-opt-label">${escapeHtml(directLabel)}</span>
      </button>
    `);
  }

  if (hasInvalidPinnedNode) {
    sections.push(`
      <div class="route-picker-opt is-disabled">
        <span class="route-picker-opt-check">!</span>
        <span class="route-picker-opt-label">${tHtml("已失效固定节点（需重选）")}</span>
      </div>
    `);
  }

  if (kind === "pools-account" && currentValue === "custom" && customUrl) {
    const label = sanitizeProxyDisplay(customUrl);
    if (matches(label)) {
      sections.push(`
        <button type="button" class="route-picker-opt selected" data-route-pick-value="custom">
          <span class="route-picker-opt-check">✓</span>
          <span class="route-picker-opt-label">${escapeHtml(label)}</span>
        </button>
      `);
    }
  }

  for (const pool of pools) {
    const isTesting = testingPoolIds.has(pool.id);
    const progress = isTesting ? opts.testProgress?.get(pool.id) : undefined;
    const enabledSubNodes: SubscriptionNode[] = (pool.subscriptionNodes ?? []).filter(
      (n) => n.enabled
    );
    const subItems = enabledSubNodes
      .map((n) => ({
        optKey: n.id,
        optVal: `pool:${pool.id}|${n.id}`,
        label: `[${n.protocol.toUpperCase()}] ${n.name}`,
        unsupported: mobile ? t("仅桌面端") : n.unsupported ?? null,
      }))
      .sort((a, b) => isTesting ? 0 : compareNodeOptionsByLatency(a, b, pool.id, nodeLatencyMap))
      .filter((item) => matches(item.label, pool.name));

    const manualItems = pool.proxies
      .map((proxyAddr) => ({
        optKey: proxyAddr,
        optVal: `pool:${pool.id}|manual:${proxyAddr}`,
        label: t("[手动] {0}", sanitizeProxyDisplay(proxyAddr)),
        unsupported: null as string | null,
      }))
      .sort((a, b) => isTesting ? 0 : compareNodeOptionsByLatency(a, b, pool.id, nodeLatencyMap))
      .filter((item) => matches(item.label, pool.name));

    const autoVal = `pool:${pool.id}|`;
    const autoDisabled = pool.proxies.length === 0 && (mobile || !enabledSubNodes.some((n) => !n.unsupported));
    const autoLabel = automaticPoolLabel(pool, mobile);
    const showAuto = matches(autoLabel, `${pool.name} 自动 auto`);

    if (!showAuto && subItems.length === 0 && manualItems.length === 0) {
      continue;
    }

    sections.push(`<div class="route-picker-group-hdr"><span>${escapeHtml(pool.name)}</span>${isTesting ? `<span class="route-lat loading">${progressLabel(pool.id)}</span>` : ""}</div>`);

    if (showAuto) {
      const sel = currentValue === autoVal;
      sections.push(`
        <button type="button" class="route-picker-opt ${sel ? "selected" : ""}" data-route-pick-value="${escapeHtml(autoVal)}" ${autoDisabled ? "disabled" : ""}>
          <span class="route-picker-opt-check">${sel ? "✓" : ""}</span>
          <span class="route-picker-opt-label" title="${pool.dynamicRotating ? tHtml("按连接轮换节点") : tHtml("优先选择能访问目标平台的稳定节点，当前线路持续异常时才切换。")}">${escapeHtml(autoLabel)}</span>
          ${autoDisabled ? `<span class="route-lat fail">${mobile && enabledSubNodes.length ? tHtml("仅桌面端") : tHtml("不可用")}</span>` : ""}
        </button>
      `);
    }

    for (const item of [...subItems, ...manualItems]) {
      const sel = currentValue === item.optVal;
      const lat = getPoolNodeLatency(nodeLatencyMap, pool.id, item.optKey);
      const unsupported = item.unsupported;
      sections.push(`
        <button type="button" class="route-picker-opt ${sel ? "selected" : ""} ${unsupported ? "unsupported" : ""}" data-route-pick-value="${escapeHtml(item.optVal)}" ${unsupported ? "disabled" : ""}>
          <span class="route-picker-opt-check">${sel ? "✓" : ""}</span>
          <span class="route-picker-opt-label" title="${escapeHtml(unsupported ? `${item.label} · ${unsupported}` : item.label)}">${escapeHtml(item.label)}</span>
          ${mobile && unsupported ? `<span class="route-lat fail">${tHtml("仅桌面端")}</span>` : formatNodeBadgeHtml(unsupported, lat, isTesting && (!progress || progress.pending.has(item.optKey)))}
        </button>
      `);
    }
  }

  if (kind === "account-modal" && matches(t("手动填写代理地址…"), "custom manual")) {
    const sel = currentValue === "custom";
    sections.push(`
      <div class="route-picker-sep"></div>
      <button type="button" class="route-picker-opt ${sel ? "selected" : ""}" data-route-pick-value="custom">
        <span class="route-picker-opt-check">${sel ? "✓" : ""}</span>
        <span class="route-picker-opt-label">${tHtml("手动填写代理地址…")}</span>
      </button>
    `);
  }

  return `
    <div class="route-picker-head">
      <input id="route-picker-search-input" class="route-picker-search" type="text" placeholder="${tHtml("搜索节点名称…")}" value="${escapeHtml(searchQuery)}" autocomplete="off" spellcheck="false" />
      <button id="route-picker-speedtest-btn" class="route-picker-test-btn" type="button" ${!pools.some(p => p.proxies.length > 0 || (!mobile && p.subscriptionNodes?.some(n => n.enabled && !n.unsupported))) || isAnyTesting ? "disabled" : ""} title="${tHtml("测速全部代理池节点")}">
        ${testingPoolIds.size === 1 ? progressLabel([...testingPoolIds][0]) : isAnyTesting ? tHtml("测速中…") : tHtml("测速")}
      </button>
    </div>
    <div class="route-picker-list" role="listbox">
      ${sections.length > 0 ? sections.join("") : `<div class="route-picker-empty">${tHtml("没有匹配的节点")}</div>`}
    </div>
  `;
}
