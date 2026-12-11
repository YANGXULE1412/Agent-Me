import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import { ICON_GAUGE, ICON_REFRESH, ICON_SETTINGS, ICON_TRASH } from "../constants/ui";
import type { ProxyPoolSubLatency } from "../state/uiTypes";
import type {
  AccountRecord,
  LocalClashDiscoveryResult,
  ManagerSnapshot,
  ProviderInfo,
  ProxyPool,
  ProxyTestResult,
  SubscriptionNode,
} from "../types";
import {
  localizeAccountAlias,
  localizeProviderName,
  renderProviderLogo,
  sanitizeProxyDisplay,
  supportsAccountProxy,
} from "../utils/accountHelpers";

export interface PoolsPanelParams {
  state: ManagerSnapshot;
  query: string;
  importMode: "sub" | "clash";
  subUrlDraft: string;
  subNameDraft: string;
  subImporting: boolean;
  subMessage: { ok: boolean; text: string } | null;
  clashDiscovering: boolean;
  clashDiscovery: LocalClashDiscoveryResult | null;
  clashControllerUrlDraft: string;
  clashSecretDraft: string;
  clashError: string;
  clashSwitchingGroup: string | null;
  assigningAccountKey: string | null;
  assignFeedback: { key: string; ok: boolean; text: string } | null;
  testingAccountKey: string | null;
  accountIpResultMap: Map<string, ProxyTestResult>;
  testingPoolId: string | null;
  refreshingSubPoolId: string | null;
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>;
  resolvePoolNodeDisplayName: (pool: ProxyPool, nodeId: string | null | undefined) => string | null;
  resolveAccountPoolSummary: (
    state: ManagerSnapshot,
    acc: AccountRecord
  ) => { poolName: string; pinnedNodeName: string | null } | null;
}

function getPoolNodeLatency(
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>,
  poolId: string,
  optKey: string
): ProxyPoolSubLatency | undefined {
  return nodeLatencyMap.get(`${poolId}:${optKey}`) ?? nodeLatencyMap.get(optKey);
}

function compareNodeOptionsByLatency<T extends { optKey: string; label: string }>(
  a: T,
  b: T,
  poolId: string,
  nodeLatencyMap: Map<string, ProxyPoolSubLatency>
): number {
  const la = getPoolNodeLatency(nodeLatencyMap, poolId, a.optKey);
  const lb = getPoolNodeLatency(nodeLatencyMap, poolId, b.optKey);
  const rank = (lat: ProxyPoolSubLatency | undefined): number => {
    if (!lat) return 1_000_000;
    if (lat.ok) return lat.latencyMs;
    return 2_000_000;
  };
  const ra = rank(la);
  const rb = rank(lb);
  if (ra !== rb) return ra - rb;
  return a.label.localeCompare(b.label);
}

export function renderPoolsPanel(params: PoolsPanelParams): string {
  const {
    state,
    query,
    importMode,
    subUrlDraft,
    subNameDraft,
    subImporting,
    subMessage,
    clashDiscovering,
    clashDiscovery,
    clashControllerUrlDraft,
    clashSecretDraft,
    clashError,
    clashSwitchingGroup,
    assigningAccountKey,
    assignFeedback,
    testingAccountKey,
    accountIpResultMap,
    testingPoolId,
    refreshingSubPoolId,
    nodeLatencyMap,
    resolvePoolNodeDisplayName,
    resolveAccountPoolSummary,
  } = params;

  const pools = state.proxyPools ?? [];
  const q = query.trim().toLowerCase();
  const filteredPools = q
    ? pools.filter(
        (p) =>
          p.name.toLowerCase().includes(q) ||
          p.proxies.some((x) => x.toLowerCase().includes(q)) ||
          (p.subscriptionUrl ?? "").toLowerCase().includes(q) ||
          (p.subscriptionNodes ?? []).some((n) => n.name.toLowerCase().includes(q)) ||
          (p.timezone ?? "").toLowerCase().includes(q)
      )
    : pools;

  const poolMap = new Map<string, ProxyPool>(pools.map((p) => [p.id, p]));
  const providerMap = new Map<string, ProviderInfo>(state.providers.map((p) => [p.id, p]));

  const boundCountByPool = new Map<string, AccountRecord[]>();
  for (const acc of state.accounts) {
    if (acc.proxyPoolId) {
      const arr = boundCountByPool.get(acc.proxyPoolId) ?? [];
      arr.push(acc);
      boundCountByPool.set(acc.proxyPoolId, arr);
    }
  }

  const proxyAccounts = [...state.accounts]
    .filter((acc) => {
      if (!supportsAccountProxy(state.platform)) return false;
      if (!q) return true;
      const prov = providerMap.get(acc.providerId);
      const pName = prov ? localizeProviderName(prov).toLowerCase() : acc.providerId.toLowerCase();
      const summary = resolveAccountPoolSummary(state, acc);
      const routeText = summary
        ? `${summary.poolName} ${summary.pinnedNodeName ?? ""}`.toLowerCase()
        : sanitizeProxyDisplay(acc.proxyUrl).toLowerCase();
      return (
        localizeAccountAlias(acc.alias).toLowerCase().includes(q) ||
        pName.includes(q) ||
        routeText.includes(q)
      );
    })
    .sort((a, b) => {
      const aLogged = a.authState === "authenticated" ? 0 : 1;
      const bLogged = b.authState === "authenticated" ? 0 : 1;
      if (aLogged !== bLogged) return aLogged - bLogged;
      return a.createdAtMs - b.createdAtMs;
    });

  const loggedInCount = state.accounts.filter((a) => a.authState === "authenticated").length;
  const ctrl = clashDiscovery?.controller ?? null;
  const profiles = clashDiscovery?.profiles ?? [];
  const busyClash = clashDiscovering || Boolean(clashSwitchingGroup) || subImporting;

  const clashSectionHtml =
    importMode === "sub"
      ? `
        <div class="wx-clash-panel">
          <input id="pools-quick-sub-url" class="modal-input wx-pools-input" maxlength="2048" placeholder="${tHtml("粘贴 Clash 订阅链接 (https://...) 或节点分享链接")}" value="${escapeHtml(subUrlDraft)}" autocomplete="off" spellcheck="false" ${subImporting ? "disabled" : ""} />
          <div class="wx-clash-row">
            <input id="pools-quick-sub-name" class="modal-input wx-pools-input" maxlength="40" placeholder="${tHtml("代理池名称（可选）")}" value="${escapeHtml(subNameDraft)}" ${subImporting ? "disabled" : ""} />
            <button id="pools-quick-sub-import-btn" class="wx-pill-btn primary" type="button" ${subImporting ? "disabled" : ""}>${subImporting ? tHtml("导入中...") : tHtml("导入")}</button>
          </div>
        </div>
      `
      : `
        <div class="wx-clash-panel">
          <div class="wx-clash-row">
            <button id="pools-clash-scan-btn" class="wx-pill-btn primary" type="button" ${busyClash ? "disabled" : ""}>${clashDiscovering ? tHtml("扫描中...") : tHtml("检测 Clash")}</button>
            ${ctrl?.proxyUrl ? `<button id="pools-clash-add-local-port-btn" class="wx-pill-btn" type="button" ${busyClash ? "disabled" : ""}>${tHtml("添加 {0}", escapeHtml(ctrl.proxyUrl))}</button>` : ""}
          </div>
          <div class="wx-clash-row">
            <input id="pools-clash-ctrl-url" class="modal-input wx-pools-input" maxlength="128" placeholder="${tHtml("控制器 127.0.0.1:9090")}" value="${escapeHtml(clashControllerUrlDraft)}" autocomplete="off" spellcheck="false" ${busyClash ? "disabled" : ""} />
            <input id="pools-clash-ctrl-secret" class="modal-input wx-pools-input wx-clash-secret" maxlength="128" placeholder="${tHtml("Secret")}" value="${escapeHtml(clashSecretDraft)}" autocomplete="off" spellcheck="false" ${busyClash ? "disabled" : ""} />
          </div>
          ${
            profiles.length > 0
              ? `
                <div class="wx-clash-sub-block">
                  <div class="wx-clash-sub-title">${tHtml("本地 Clash 配置（推荐独立分流）")}</div>
                  <div class="wx-clash-profile-list">
                    ${profiles
                      .map(
                        (p) => `
                          <div class="wx-clash-profile-row">
                            <div class="wx-clash-profile-meta">
                              <span class="wx-clash-profile-name" title="${escapeHtml(p.path)}">${escapeHtml(p.name)}</span>
                              <span class="wx-clash-profile-sub">${escapeHtml(p.sourceApp)} · ${p.nodeCount}</span>
                            </div>
                            <button class="wx-pill-btn" data-clash-import-profile="${escapeHtml(p.path)}" data-clash-profile-name="${escapeHtml(p.name)}" type="button" ${busyClash ? "disabled" : ""}>${tHtml("导入")}</button>
                          </div>
                        `
                      )
                      .join("")}
                  </div>
                </div>
              `
              : ""
          }
          ${
            ctrl
              ? `
                <div class="wx-clash-sub-block">
                  <div class="wx-clash-sub-title">${tHtml("控制器 ({0})", escapeHtml(ctrl.controllerUrl))}</div>
                  ${
                    ctrl.groups.length === 0
                      ? `<div class="wx-pools-hint">${tHtml("已连通 · {0} 节点", ctrl.nodes.length)}</div>`
                      : `<div class="wx-clash-group-list">${ctrl.groups
                          .map(
                            (grp) => `
                              <div class="wx-clash-group-row">
                                <span class="wx-clash-group-name" title="${escapeHtml(grp.name)}">${escapeHtml(grp.name)}</span>
                                <select class="wx-account-node-select" data-clash-group-select="${escapeHtml(grp.name)}" ${busyClash ? "disabled" : ""}>
                                  ${grp.all
                                    .map((nodeName) => {
                                      const nodeInfo = ctrl.nodes.find((n) => n.name === nodeName);
                                      const delayLabel = nodeInfo?.delayMs ? ` · ${nodeInfo.delayMs}ms` : "";
                                      return `<option value="${escapeHtml(nodeName)}" ${grp.now === nodeName ? "selected" : ""}>${escapeHtml(nodeName + delayLabel)}</option>`;
                                    })
                                    .join("")}
                                </select>
                              </div>
                            `
                          )
                          .join("")}</div>`
                  }
                </div>
              `
              : clashDiscovery && profiles.length === 0
                ? `<div class="wx-pools-hint">${tHtml("未检测到本地 Clash 配置或控制器")}</div>`
                : ""
          }
        </div>
      `;

  const bannerMsg =
    importMode === "clash" && clashError ? { ok: false, text: clashError } : subMessage;

  return `
    <div class="wx-pools-col">
      <div class="wx-pools-head-card">
        <div class="wx-pools-head-row">
          <div>
            <div class="wx-pools-title">${tHtml("代理池路由")}</div>
            <div class="wx-pools-sub">${tHtml("{0} 池 · {1} 已登录", pools.length, loggedInCount)}</div>
          </div>
          <button id="proxy-pool-btn" class="wx-pool-icon-btn" title="${tHtml("高级管理与前置线路")}" type="button">${ICON_SETTINGS}</button>
        </div>
      </div>

      <div class="wx-clash-import-card">
        <div class="wx-clash-tabs" role="tablist">
          <button class="wx-clash-tab ${importMode === "sub" ? "active" : ""}" data-pools-import-mode="sub" type="button" role="tab" aria-selected="${importMode === "sub"}">${tHtml("Clash 订阅")}</button>
          <button class="wx-clash-tab ${importMode === "clash" ? "active" : ""}" data-pools-import-mode="clash" type="button" role="tab" aria-selected="${importMode === "clash"}">${tHtml("本地 Clash")}</button>
        </div>
        ${clashSectionHtml}
        ${
          bannerMsg
            ? `<div class="wx-pools-status ${bannerMsg.ok ? "ok" : "err"}">${escapeHtml(tBackend(bannerMsg.text))}</div>`
            : ""
        }
      </div>

      <div class="wx-pool-account-routing-section">
        <div class="wx-pool-section-head">
          <span class="wx-pool-section-title">${tHtml("账号节点 ({0})", proxyAccounts.length)}</span>
        </div>
        ${
          proxyAccounts.length === 0
            ? `<div class="wx-pools-hint">${tHtml("暂无可配置代理的账号")}</div>`
            : `<div class="wx-pool-route-list">
                ${proxyAccounts
                  .map((acc) => {
                    const keyStr = `${acc.providerId}:${acc.uuid}`;
                    const prov = providerMap.get(acc.providerId);
                    const isLogged = acc.authState === "authenticated";
                    const curPool = acc.proxyPoolId ? poolMap.get(acc.proxyPoolId) : undefined;
                    const curNodeName = curPool
                      ? resolvePoolNodeDisplayName(curPool, acc.proxyPoolNodeId)
                      : null;
                    const currentValue = curPool
                      ? `pool:${curPool.id}|${acc.proxyPoolNodeId ?? ""}`
                      : acc.proxyUrl
                        ? "custom"
                        : "direct";
                    const routeBadge = curPool
                      ? curNodeName || t("{0}·自动", curPool.name)
                      : acc.proxyUrl
                        ? t("独立")
                        : t("直连");
                    const isAssigning = assigningAccountKey === keyStr;
                    const isTestingIp = testingAccountKey === keyStr;
                    const ipRes = accountIpResultMap.get(keyStr);
                    const fb = assignFeedback?.key === keyStr ? assignFeedback : null;
                    return `
                      <div class="wx-pool-route-card">
                        <div class="wx-pool-route-top">
                          <span class="wx-pool-route-logo">${prov ? renderProviderLogo(prov, "wx-pool-mini-logo") : escapeHtml(acc.providerId)}</span>
                          <span class="wx-pool-route-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
                          <span class="wx-route-status-pill ${isLogged ? "logged" : "offline"}" title="${isLogged ? tHtml("已登录") : tHtml("未登录")}"></span>
                          <span class="wx-brand-tag wx-route-badge" title="${escapeHtml(routeBadge)}">${escapeHtml(routeBadge)}</span>
                        </div>
                        <div class="wx-pool-route-controls">
                          <select class="wx-account-node-select" data-route-provider="${escapeHtml(acc.providerId)}" data-route-uuid="${escapeHtml(acc.uuid)}" ${isAssigning ? "disabled" : ""}>
                            <option value="direct" ${currentValue === "direct" ? "selected" : ""}>${tHtml("直连")}</option>
                            ${
                              currentValue === "custom" && acc.proxyUrl
                                ? `<option value="custom" selected>${escapeHtml(sanitizeProxyDisplay(acc.proxyUrl))}</option>`
                                : ""
                            }
                            ${pools
                              .map((pool) => {
                                const enabledSubNodes: SubscriptionNode[] = (
                                  pool.subscriptionNodes ?? []
                                ).filter((n) => n.enabled);
                                const subItems = enabledSubNodes
                                  .map((n) => ({
                                    optKey: n.id,
                                    optVal: `pool:${pool.id}|${n.id}`,
                                    label: `[${n.protocol.toUpperCase()}] ${n.name}`,
                                  }))
                                  .sort((a, b) =>
                                    compareNodeOptionsByLatency(a, b, pool.id, nodeLatencyMap)
                                  );
                                const manualItems = pool.proxies
                                  .map((proxyAddr) => ({
                                    optKey: proxyAddr,
                                    optVal: `pool:${pool.id}|manual:${proxyAddr}`,
                                    label: `[手动] ${sanitizeProxyDisplay(proxyAddr)}`,
                                  }))
                                  .sort((a, b) =>
                                    compareNodeOptionsByLatency(a, b, pool.id, nodeLatencyMap)
                                  );
                                const autoVal = `pool:${pool.id}|`;
                                return `
                                  <optgroup label="${escapeHtml(pool.name)}">
                                    <option value="${escapeHtml(autoVal)}" ${currentValue === autoVal ? "selected" : ""}>${tHtml("自动 · {0}", escapeHtml(pool.name))}</option>
                                    ${subItems
                                      .map((item) => {
                                        const lat = getPoolNodeLatency(
                                          nodeLatencyMap,
                                          pool.id,
                                          item.optKey
                                        );
                                        const latSuffix = lat
                                          ? lat.ok
                                            ? ` · ${lat.latencyMs}ms`
                                            : ` · ✕`
                                          : "";
                                        return `<option value="${escapeHtml(item.optVal)}" ${currentValue === item.optVal ? "selected" : ""}>${escapeHtml(item.label + latSuffix)}</option>`;
                                      })
                                      .join("")}
                                    ${manualItems
                                      .map((item) => {
                                        const lat = getPoolNodeLatency(
                                          nodeLatencyMap,
                                          pool.id,
                                          item.optKey
                                        );
                                        const latSuffix = lat
                                          ? lat.ok
                                            ? ` · ${lat.latencyMs}ms`
                                            : ` · ✕`
                                          : "";
                                        return `<option value="${escapeHtml(item.optVal)}" ${currentValue === item.optVal ? "selected" : ""}>${escapeHtml(item.label + latSuffix)}</option>`;
                                      })
                                      .join("")}
                                  </optgroup>
                                `;
                              })
                              .join("")}
                          </select>
                          <button class="wx-pool-icon-btn ${isTestingIp ? "spinning" : ""}" data-test-account-route="${escapeHtml(keyStr)}" title="${tHtml("测速并查看当前出口 IP")}" type="button" ${isAssigning || isTestingIp ? "disabled" : ""}>${ICON_GAUGE}</button>
                        </div>
                        ${
                          ipRes
                            ? `<div class="wx-pools-status ${ipRes.ok ? "ok" : "err"}">${escapeHtml(
                                ipRes.ok
                                  ? `${ipRes.latencyMs}ms${ipRes.exitLocation ? ` · ${ipRes.exitLocation}` : ""}${ipRes.exitIp ? ` · ${ipRes.exitIp}` : ""}`
                                  : tBackend(ipRes.message)
                              )}</div>`
                            : fb
                              ? `<div class="wx-pools-status ${fb.ok ? "ok" : "err"}">${escapeHtml(tBackend(fb.text))}</div>`
                              : ""
                        }
                      </div>
                    `;
                  })
                  .join("")}
              </div>`
        }
      </div>

      ${
        filteredPools.length === 0
          ? `<div class="wx-empty-col">
               <div class="wx-empty-text">${q ? t("未找到匹配的代理池") : t("尚未创建代理池")}</div>
               <button class="wx-pill-btn primary" data-desktop-quick-action="proxy-pool" type="button">${tHtml("+ 新建")}</button>
             </div>`
          : `<div class="wx-pool-list">
              <div class="wx-pool-section-head">
                <span class="wx-pool-section-title">${tHtml("代理池 ({0})", filteredPools.length)}</span>
                <button class="wx-pill-btn" data-desktop-quick-action="proxy-pool" type="button">${tHtml("+ 新建")}</button>
              </div>
              ${filteredPools
                .map((pool) => {
                  const bound = boundCountByPool.get(pool.id) ?? [];
                  const subCount = (pool.subscriptionNodes ?? []).filter((n) => n.enabled).length;
                  const totalNodes = pool.proxies.length + subCount;
                  const isSpeedTesting = testingPoolId === pool.id;
                  const isRefreshingSub = refreshingSubPoolId === pool.id;
                  return `
                    <div class="wx-pool-card" data-edit-pool-id="${escapeHtml(pool.id)}">
                      <div class="wx-pool-card-top">
                        <span class="wx-pool-name">${escapeHtml(pool.name)}</span>
                        <span class="wx-brand-tag">${totalNodes}</span>
                        <div class="wx-pool-card-ops">
                          <button class="wx-pool-icon-btn ${isSpeedTesting ? "spinning" : ""}" data-pool-speedtest="${escapeHtml(pool.id)}" title="${tHtml("一键测速并按延迟排序")}" type="button" ${isSpeedTesting ? "disabled" : ""}>${ICON_GAUGE}</button>
                          ${
                            pool.subscriptionUrl
                              ? `<button class="wx-pool-icon-btn ${isRefreshingSub ? "spinning" : ""}" data-pool-refresh-sub="${escapeHtml(pool.id)}" title="${tHtml("一键刷新订阅节点")}" type="button" ${isRefreshingSub ? "disabled" : ""}>${ICON_REFRESH}</button>`
                              : ""
                          }
                          <button class="wx-pool-icon-btn danger" data-pool-delete="${escapeHtml(pool.id)}" data-pool-delete-name="${escapeHtml(pool.name)}" title="${tHtml("删除代理池")}" type="button">${ICON_TRASH}</button>
                        </div>
                      </div>
                      <div class="wx-pool-meta">
                        <span>${escapeHtml(pool.timezone || t("跟随系统"))}</span>
                        <span>${tHtml("{0} 账号", bound.length)}</span>
                      </div>
                      ${
                        bound.length > 0
                          ? `<div class="wx-pool-accounts">${bound
                              .slice(0, 4)
                              .map((a) => `<span class="wx-pool-acc-chip">${escapeHtml(localizeAccountAlias(a.alias))}</span>`)
                              .join("")}${bound.length > 4 ? `<span class="wx-pool-acc-chip">+${bound.length - 4}</span>` : ""}</div>`
                          : ""
                      }
                    </div>
                  `;
                })
                .join("")}
            </div>`
      }
    </div>
  `;
}
