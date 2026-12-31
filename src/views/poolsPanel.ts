import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import { ICON_GAUGE, ICON_REFRESH, ICON_SETTINGS, ICON_TRASH } from "../constants/ui";
import type { ProxyPoolSubLatency } from "../state/uiTypes";
import type {
  AccountRecord,
  LocalClashDiscoveryResult,
  ManagerSnapshot,
  MuseBrowserPluginStatus,
  ProviderInfo,
  ProxyPool,
  ProxyTestResult,
} from "../types";
import {
  isMobilePlatform,
  localizeProviderName,
  redactProxyCredentialsInText,
  renderProviderLogo,
  sanitizeProxyDisplay,
  sidebarAccountName,
  supportsAccountProxy,
} from "../utils/accountHelpers";
import { isDesktopOnlyRoute, renderRoutePickerTrigger } from "./routePicker";

export function routeStatusText(
  state: ManagerSnapshot, acc: AccountRecord, result: { ok: boolean; latencyMs?: number | null; targetBlocked?: boolean } | undefined,
  plugin?: MuseBrowserPluginStatus | null
): string {
  const parts = [!result ? t("已保存，正在验证线路…") : result.targetBlocked ? t("代理已连通，目标站受限") : !result.ok ? t("线路验证失败")
    : typeof result.latencyMs === "number" ? t("线路可用 · {0}ms", result.latencyMs) : t("线路可用")];
  const pageError = state.accountErrors?.some((e) => e.providerId === acc.providerId && e.uuid === acc.uuid);
  parts.push(pageError ? t("账号页面异常") : acc.authState === "authenticated" ? t("已登录")
    : acc.authState === "logged_out" ? t("未登录") : t("登录待确认"));
  if (acc.providerId === "muse" && !isMobilePlatform(state.platform)) {
    parts.push(state.settings?.museBrowserPlugin?.enabled === false || plugin?.enabled === false ? t("插件已关闭")
      : !plugin ? t("插件待确认")
      : plugin?.nativeErrors?.[acc.uuid] ? t("插件连接失败")
      : plugin?.nativeConnectedUuids?.includes(acc.uuid) ? t("插件已连接")
      : t("插件未连接"));
  }
  return parts.join(" · ");
}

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
  renderVerification: (account: AccountRecord) => string;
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
  batchOpen?: boolean;
  batchSelectedKeys?: Set<string>;
  batchTargetValue?: string;
  batchRunning?: boolean;
  batchProgress?: { done: number; total: number } | null;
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
    batchOpen = false,
    batchSelectedKeys,
    batchTargetValue = "direct",
    batchRunning = false,
    batchProgress = null,
  } = params;

  const mobile = isMobilePlatform(state.platform);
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
        sidebarAccountName(acc).toLowerCase().includes(q) ||
        acc.alias.toLowerCase().includes(q) ||
        (acc.remark ?? "").toLowerCase().includes(q) ||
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

  const batchSelectedCount = proxyAccounts.filter((acc) =>
    batchSelectedKeys?.has(`${acc.providerId}:${acc.uuid}`)
  ).length;
  const batchTargetOptionsHtml = [
    `<option value="direct" ${batchTargetValue === "direct" ? "selected" : ""}>${tHtml("直连")}</option>`,
    ...pools.flatMap((pool) => {
      const manualItems = pool.proxies.map((proxy) => ({
        val: `pool:${pool.id}|manual:${proxy}`,
        label: `${pool.name} · ${sanitizeProxyDisplay(proxy) || proxy}`,
      }));
      const subItems = mobile
        ? []
        : (pool.subscriptionNodes ?? [])
            .filter((n) => n.enabled && !n.unsupported)
            .map((n) => ({
              val: `pool:${pool.id}|${n.id}`,
              label: `${pool.name} · ${n.name}`,
            }));
      const canUsePool = !mobile || pool.proxies.length > 0;
      if (!canUsePool) return [];
      const autoVal = `pool:${pool.id}`;
      return [
        `<option value="${escapeHtml(autoVal)}" ${batchTargetValue === autoVal ? "selected" : ""}>${tHtml("代理池: {0}（自动择优）", escapeHtml(pool.name))}</option>`,
        ...manualItems.map(
          (item) =>
            `<option value="${escapeHtml(item.val)}" ${batchTargetValue === item.val ? "selected" : ""}>  └ ${escapeHtml(item.label)}</option>`
        ),
        ...subItems.map(
          (item) =>
            `<option value="${escapeHtml(item.val)}" ${batchTargetValue === item.val ? "selected" : ""}>  └ ${escapeHtml(item.label)}</option>`
        ),
      ];
    }),
  ].join("");

  const batchPanelHtml =
    batchOpen && proxyAccounts.length > 0
      ? `
        <div class="wx-pool-batch-panel">
          <div class="wx-pool-batch-head">
            <span class="wx-pool-batch-title">${tHtml("批量分配账号线路")}</span>
            <div class="wx-pool-batch-ops">
              <button id="pools-batch-select-all" class="mini-btn" type="button" ${batchRunning ? "disabled" : ""}>${tHtml("全选")}</button>
              <button id="pools-batch-select-none" class="mini-btn" type="button" ${batchRunning ? "disabled" : ""}>${tHtml("清空")}</button>
            </div>
          </div>
          <div class="wx-pool-batch-list">
            ${proxyAccounts
              .map((acc) => {
                const keyStr = `${acc.providerId}:${acc.uuid}`;
                const checked = Boolean(batchSelectedKeys?.has(keyStr));
                const curPool = acc.proxyPoolId ? poolMap.get(acc.proxyPoolId) : undefined;
                const curNodeName = curPool
                  ? resolvePoolNodeDisplayName(curPool, acc.proxyPoolNodeId)
                  : null;
                const curRoute = curPool
                  ? curNodeName || curPool.name
                  : acc.proxyUrl
                    ? t("独立")
                    : t("直连");
                const remarkText = (acc.remark ?? "").trim();
                return `
                  <label class="wx-pool-batch-item">
                    <input type="checkbox" data-pools-batch-key="${escapeHtml(keyStr)}" ${checked ? "checked" : ""} ${batchRunning ? "disabled" : ""} />
                    <span class="wx-pool-batch-name" title="${escapeHtml(sidebarAccountName(acc))}">${escapeHtml(sidebarAccountName(acc))}</span>
                    ${remarkText ? `<span class="wx-remark-badge" title="${escapeHtml(remarkText)}">${escapeHtml(remarkText)}</span>` : ""}
                    <span class="wx-pool-batch-route" title="${escapeHtml(curRoute)}">${escapeHtml(curRoute)}</span>
                  </label>
                `;
              })
              .join("")}
          </div>
          <div class="wx-pool-batch-footer">
            <select id="pools-batch-target-select" class="modal-input wx-pools-input" ${batchRunning ? "disabled" : ""}>
              ${batchTargetOptionsHtml}
            </select>
            <button id="pools-batch-apply-btn" class="wx-pill-btn primary" type="button" ${batchRunning || batchSelectedCount === 0 ? "disabled" : ""}>${
              batchRunning && batchProgress
                ? tHtml("正在批量分配 ({0}/{1})…", batchProgress.done, batchProgress.total)
                : tHtml("批量应用 ({0})", batchSelectedCount)
            }</button>
          </div>
        </div>
      `
      : "";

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

      ${mobile ? `<div class="wx-pools-hint">${tHtml("手机可使用手动代理或直连。")}</div>` : `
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
      </div>`}

      <div class="wx-pool-account-routing-section">
        <div class="wx-pool-section-head">
          <span class="wx-pool-section-title">${tHtml("账号节点 ({0})", proxyAccounts.length)}</span>
          ${
            proxyAccounts.length > 0
              ? `<button id="pools-batch-toggle-btn" class="wx-pill-btn ${batchOpen ? "primary" : ""}" type="button" ${batchRunning ? "disabled" : ""}>${batchOpen ? tHtml("收起批量") : tHtml("批量分配")}</button>`
              : ""
          }
        </div>
        ${batchPanelHtml}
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
                    const rawNodeId = (acc.proxyPoolNodeId ?? "").trim();
                    const curNodeName = curPool
                      ? resolvePoolNodeDisplayName(curPool, acc.proxyPoolNodeId)
                      : null;
                    const hasInvalidPinnedNode = Boolean(curPool && rawNodeId && !curNodeName);
                    const currentValue = acc.proxyPoolId
                      ? `pool:${acc.proxyPoolId}|${acc.proxyPoolNodeId ?? ""}`
                      : acc.proxyUrl
                        ? "custom"
                        : "direct";
                    const desktopOnly = mobile && isDesktopOnlyRoute(curPool, rawNodeId, acc.proxyViaRelay);
                    const routeBadge = desktopOnly ? t("仅桌面端") : curPool
                      ? hasInvalidPinnedNode
                        ? t("{0} · 失效节点", curPool.name)
                        : curNodeName || (curPool.dynamicRotating ? t("动态轮换") : t("智能优选"))
                      : acc.proxyPoolId ? t("代理池或节点不可用")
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
                          <span class="wx-pool-route-name">${escapeHtml(sidebarAccountName(acc))}</span>
                          <span class="wx-route-status-pill ${isLogged ? "logged" : "offline"}" title="${isLogged ? tHtml("已登录") : tHtml("未登录")}"></span>
                          <span class="wx-brand-tag wx-route-badge" title="${escapeHtml(routeBadge)}">${escapeHtml(routeBadge)}</span>
                        </div>
                        <div class="wx-pool-route-controls">
                          ${renderRoutePickerTrigger({
                            kind: "pools-account",
                            mobile,
                            providerId: acc.providerId,
                            uuid: acc.uuid,
                            currentValue,
                            pools,
                            nodeLatencyMap,
                            directLabel: t("直连"),
                            customLabel: acc.proxyUrl ? sanitizeProxyDisplay(acc.proxyUrl) : undefined,
                            hasInvalidPinnedNode,
                            disabled: isAssigning,
                            extraClass: "wx-account-route-trigger",
                          })}
                          <button class="wx-pool-icon-btn ${isTestingIp ? "spinning" : ""}" data-test-account-route="${escapeHtml(keyStr)}" title="${tHtml("测速并查看当前出口 IP")}" type="button" ${desktopOnly || isAssigning || isTestingIp ? "disabled" : ""}>${ICON_GAUGE}</button>
                        </div>
                        ${
                          ipRes
                            ? `<div class="wx-pools-status ${ipRes.ok ? "ok" : "err"}">${escapeHtml(
                                ipRes.ok
                                  ? `${ipRes.latencyMs}ms${ipRes.exitLocation ? ` · ${ipRes.exitLocation}` : ""}${ipRes.exitIp ? ` · ${ipRes.exitIp}` : ""}`
                                  : redactProxyCredentialsInText(tBackend(ipRes.message))
                              )}</div>`
                            : fb
                              ? `<div class="wx-pools-status ${fb.ok ? "ok" : "err"}">${escapeHtml(redactProxyCredentialsInText(tBackend(fb.text)))}</div>`
                              : ""
                        }
                        ${params.renderVerification(acc)}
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
                  const subCount = (pool.subscriptionNodes ?? []).filter((n) => n.enabled && !n.unsupported).length;
                  const totalNodes = pool.proxies.length + subCount;
                  const isSpeedTesting = testingPoolId === pool.id;
                  const isRefreshingSub = refreshingSubPoolId === pool.id;
                  return `
                    <div class="wx-pool-card" data-edit-pool-id="${escapeHtml(pool.id)}">
                      <div class="wx-pool-card-top">
                        <span class="wx-pool-name">${escapeHtml(pool.name)}</span>
                        <span class="wx-brand-tag">${totalNodes}</span>
                        <div class="wx-pool-card-ops">
                          <button class="wx-pool-icon-btn ${isSpeedTesting ? "spinning" : ""}" data-pool-speedtest="${escapeHtml(pool.id)}" title="${tHtml("一键测速并按延迟排序")}" type="button" ${isSpeedTesting || !totalNodes || (mobile && !pool.proxies.length) ? "disabled" : ""}>${ICON_GAUGE}</button>
                          ${
                            !mobile && pool.subscriptionUrl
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
                              .map((a) => `<span class="wx-pool-acc-chip">${escapeHtml(sidebarAccountName(a))}</span>`)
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
