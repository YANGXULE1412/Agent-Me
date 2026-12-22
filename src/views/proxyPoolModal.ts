import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import { TIMEZONE_PRESETS } from "../constants/ui";
import type { ModalMode, ProxyPoolSubLatency } from "../state/uiTypes";
import { isFreshNodeLatency, isUsableNodeLatency } from "./routePicker";
import type {
  ManagerSnapshot,
  ProxyPool,
  SubscriptionNode,
} from "../types";
import {
  isMobilePlatform,
  isSameKey,
  localizeProviderShortName,
  redactProxyCredentialsInText,
  sanitizeProxyDisplay,
  sidebarAccountName,
} from "../utils/accountHelpers";

export interface ProxyPoolModalRenderDeps {
  resolvePoolNodeDisplayName: (
    pool: ProxyPool,
    nodeId: string | null | undefined
  ) => string | null;
}

export function renderSubProbeBadge(result: ProxyPoolSubLatency): string {
  const message = redactProxyCredentialsInText(result.message);
  if (isUsableNodeLatency(result)) {
    const cls = result.latencyMs < 300 ? "fast" : result.latencyMs <= 1000 ? "medium" : "slow";
    return `<span class="pool-sub-latency ${cls}" title="${escapeHtml(message || `${result.latencyMs}ms`)}">${result.latencyMs}ms</span>`;
  }
  if (result.targetBlocked) {
    return `<span class="pool-sub-latency warn" title="${escapeHtml(message)}">${tHtml("受限")}</span>`;
  }
  const shortErr = /403|451|受限|封锁|拦截/.test(result.message)
    ? t("受限")
    : /429|限流/.test(result.message)
      ? t("限流")
      : /407|鉴权/.test(result.message)
        ? t("鉴权")
        : /timeout|超时/i.test(result.message)
          ? t("超时")
          : t("失败");
  return `<span class="pool-sub-latency err" title="${escapeHtml(message)}">${shortErr}</span>`;
}

export function renderProxyPoolModalHtml(
  state: ManagerSnapshot,
  ppModal: Extract<ModalMode, { kind: "proxy-pool" }>,
  overlayClass: string,
  deps: ProxyPoolModalRenderDeps
): string {
  const platform = state.platform;
  const pools = state.proxyPools ?? [];
  const saving = Boolean(ppModal.saving);
  const testing = Boolean(ppModal.testing);
  const subFetching = Boolean(ppModal.subFetching);
  const busyPool = saving || testing || subFetching;
  const editing = Boolean(ppModal.poolId);
  const poolAccounts = state.accounts;
  const providerMap = new Map(state.providers.map((p) => [p.id, localizeProviderShortName(p)]));
  const isDesktop = !isMobilePlatform(platform);
  const activeTab: "sub" | "manual" = isDesktop ? ppModal.sourceTab : "manual";
  const manualCount = ppModal.proxiesDraft
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter((s) => s && !s.startsWith("#")).length;
  const filterTerms = ppModal.subFilterDraft
    .split(/[|,，\s]+/)
    .map((s) => s.trim().toLowerCase())
    .filter(Boolean);
  const matchesSubFilter = (name: string) =>
    filterTerms.length === 0 || filterTerms.some((term) => name.toLowerCase().includes(term));
  const visibleSubNodes = ppModal.subNodes.filter((n) => matchesSubFilter(n.name));
  const checkedSubs = ppModal.subNodes.filter((n) => n.enabled);
  const enabledSubCount = checkedSubs.filter((n) => !n.unsupported).length;
  const subCountHint = checkedSubs.length === enabledSubCount
    ? tHtml("已启用 {0}/{1} 个订阅节点（单池最多同时运行 40 个节点，固定节点优先启动）", enabledSubCount, ppModal.subNodes.length)
    : tHtml("已勾选 {0} 个节点，内核支持 {1} 个（单池最多同时运行 40 个节点，固定节点优先启动）", checkedSubs.length, enabledSubCount);
  const hasSubLatencies = ppModal.subNodes.some((n) => !n.unsupported && isFreshNodeLatency(ppModal.subTestMap?.[n.id]));
  const manualResults = testing ? [] : ppModal.testResults?.filter((r) => isFreshNodeLatency(r)) ?? [];
  const renderSubLatency = (n: SubscriptionNode) => {
    if (n.unsupported) {
      return `<span class="pool-sub-latency err" title="${escapeHtml(tBackend(n.unsupported))}">${tHtml("不支持")}</span>`;
    }
    const result = ppModal.subTestMap?.[n.id];
    if (isFreshNodeLatency(result)) return renderSubProbeBadge(result);
    return testing && n.enabled ? `<span class="pool-sub-latency pending">${tHtml("测速中")}</span>` : "";
  };

  const relayPool = ppModal.relayPoolIdDraft
    ? pools.find((p) => p.id === ppModal.relayPoolIdDraft) ?? null
    : null;
  const relayPoolNodeOpts = relayPool
    ? [
        ...(relayPool.subscriptionNodes ?? [])
          .filter((n) => n.enabled)
          .map((n) => ({
            id: n.id,
            label: `[${n.protocol.toUpperCase()}] ${n.name}${n.unsupported ? " · " + t("不支持") : ""}`,
            disabled: Boolean(n.unsupported),
          })),
        ...relayPool.proxies.map((p) => ({
          id: `manual:${p}`,
          label: t("[手动] {0}", sanitizeProxyDisplay(p)),
          disabled: false,
        })),
      ]
    : [];
  const relayBusy = Boolean(ppModal.relaySaving);

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card proxy-pool-modal">
          <div class="modal-title">${tHtml("路由器代理池（多对多绑定）")}</div>
          ${
            isDesktop
              ? `
                <div class="relay-proxy-card">
                  <div class="relay-proxy-head">
                    <label class="relay-proxy-title-row">
                      <input id="relay-enabled-checkbox" type="checkbox" ${ppModal.relayEnabledDraft ? "checked" : ""} ${relayBusy ? "disabled" : ""} />
                      <span>${tHtml("全局前置线路代理（二级中转，免开本机系统代理）")}</span>
                    </label>
                    <button id="relay-save-btn" class="btn mini-test-btn" type="button" ${relayBusy ? "disabled" : ""}>${relayBusy ? t("保存中...") : t("保存前置线路")}</button>
                  </div>
                  <div class="relay-proxy-grid">
                    <div>
                      <label class="modal-desc" for="relay-pool-select">${tHtml("选择中转代理池或手填节点")}</label>
                      <select id="relay-pool-select" class="modal-input modal-select" ${relayBusy ? "disabled" : ""}>
                        <option value="" ${!relayPool ? "selected" : ""}>${tHtml("手填节点地址")}</option>
                        ${pools
                          .map(
                            (p) =>
                              `<option value="${escapeHtml(p.id)}" ${ppModal.relayPoolIdDraft === p.id ? "selected" : ""}>${tHtml("代理池 · {0}", escapeHtml(p.name))}</option>`
                          )
                          .join("")}
                      </select>
                    </div>
                    ${
                      relayPool
                        ? `
                          <div>
                            <label class="modal-desc" for="relay-node-select">${tHtml("前置池内节点（可选）")}</label>
                            <select id="relay-node-select" class="modal-input modal-select" ${relayBusy ? "disabled" : ""}>
                              <option value="" ${!ppModal.relayNodeIdDraft ? "selected" : ""}>${tHtml("自动选择池内首个可用节点")}</option>
                              ${relayPoolNodeOpts
                                .map(
                                  (opt) =>
                                    `<option value="${escapeHtml(opt.id)}" ${ppModal.relayNodeIdDraft === opt.id ? "selected" : ""} ${opt.disabled ? "disabled" : ""}>${escapeHtml(opt.label)}</option>`
                                )
                                .join("")}
                            </select>
                          </div>
                        `
                        : `
                          <div>
                            <label class="modal-desc" for="relay-manual-url-input">${tHtml("手填节点地址")}</label>
                            <input id="relay-manual-url-input" class="modal-input" maxlength="512" placeholder="http://127.0.0.1:7890 / socks5://..." value="${escapeHtml(ppModal.relayManualUrlDraft)}" autocomplete="off" spellcheck="false" ${relayBusy ? "disabled" : ""} />
                          </div>
                        `
                    }
                  </div>
                  <label class="pool-bypass-tun-row" style="margin-top:0">
                    <input id="relay-bypass-tun-checkbox" type="checkbox" ${ppModal.relayBypassTunDraft ? "checked" : ""} ${relayBusy ? "disabled" : ""} />
                    <span>${tHtml("绕过系统 TUN 直连节点（避免与小火箭/Clash 双层代理）")}</span>
                  </label>
                  ${ppModal.relayError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(ppModal.relayError))}</div>` : ""}
                  ${ppModal.relaySavedMsg ? `<div class="relay-proxy-status">${escapeHtml(tBackend(ppModal.relaySavedMsg))}</div>` : ""}
                </div>
              `
              : ""
          }
          <div class="pool-tabs-row">
            ${pools
              .map((p) => {
                const cnt = p.proxies.length + (p.subscriptionNodes ?? []).filter((n) => n.enabled && !n.unsupported).length;
                return `<button class="pool-tab-btn ${ppModal.poolId === p.id ? "active" : ""}" data-select-pool="${escapeHtml(p.id)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.name)} <span>(${cnt})</span></button>`;
              })
              .join("")}
            <button id="pool-new-tab-btn" class="pool-tab-btn ${!ppModal.poolId ? "active" : ""}" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 新建池")}</button>
          </div>
          <div class="proxy-pool-grid">
            <div class="proxy-pool-col">
              <label class="modal-desc" for="pool-name-input">${tHtml("代理池名称")}</label>
              <input id="pool-name-input" class="modal-input" maxlength="40" placeholder="${tHtml("例如：美西住宅池")}" value="${escapeHtml(ppModal.nameDraft)}" ${saving ? "disabled" : ""} />
              <div class="pool-source-box">
                <div class="pool-source-header">
                  ${
                    isDesktop
                      ? `
                        <div class="pool-source-tabs" role="tablist">
                          <button class="pool-source-tab ${activeTab === "sub" ? "active" : ""}" data-pool-source-tab="sub" type="button" role="tab" aria-selected="${activeTab === "sub"}" ${busyPool ? "disabled" : ""}>${tHtml("订阅节点")} <span>(${enabledSubCount})</span></button>
                          <button class="pool-source-tab ${activeTab === "manual" ? "active" : ""}" data-pool-source-tab="manual" type="button" role="tab" aria-selected="${activeTab === "manual"}" ${busyPool ? "disabled" : ""}>${tHtml("手动节点")} <span id="pool-manual-count">(${manualCount})</span></button>
                        </div>
                      `
                      : `<span class="modal-desc">${tHtml("手动节点列表（HTTP / SOCKS5）")}</span>`
                  }
                  <button id="pool-test-btn" class="btn mini-test-btn" type="button" ${busyPool ? "disabled" : ""}>${testing ? t("测速中...") : t("测速")}</button>
                </div>
                ${
                  activeTab === "sub"
                    ? `
                      <div class="sync-inline-row">
                        <input id="pool-sub-url-input" class="modal-input" maxlength="2048" placeholder="${tHtml("粘贴机场订阅链接（Clash / Base64）或 vless:// / ss:// 节点链接")}" value="${escapeHtml(ppModal.subUrlDraft)}" autocomplete="off" spellcheck="false" ${busyPool ? "disabled" : ""} />
                        <button id="pool-sub-fetch-btn" class="btn mini-test-btn" type="button" ${busyPool ? "disabled" : ""}>${subFetching ? t("解析中...") : t("拉取解析")}</button>
                      </div>
                      ${
                        ppModal.subError
                          ? `<div class="update-error-box pool-sub-error" role="alert">${escapeHtml(tBackend(ppModal.subError))}</div>`
                          : ""
                      }
                      ${
                        ppModal.subNodes.length > 0
                          ? `
                            <div class="sync-inline-row pool-sub-filter-row">
                              <input id="pool-sub-filter-input" class="modal-input" maxlength="80" placeholder="${tHtml("按地区/关键词过滤，如：美国|日本|新加坡")}" value="${escapeHtml(ppModal.subFilterDraft)}" ${busyPool ? "disabled" : ""} />
                              <button id="pool-sub-select-matched-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("仅选匹配")}</button>
                              <button id="pool-sub-select-all-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("全选")}</button>
                              <button id="pool-sub-clear-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("清空")}</button>
                              ${hasSubLatencies ? `<button id="pool-sub-keep-ok-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("仅留可用")}</button><button id="pool-sub-sort-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("按延迟")}</button>` : ""}
                            </div>
                            <div class="modal-hint">${subCountHint}</div>
                            <div class="pool-sub-list">
                              ${
                                visibleSubNodes.length === 0
                                  ? `<div class="modal-hint">${tHtml("无匹配「{0}」的节点", escapeHtml(ppModal.subFilterDraft))}</div>`
                                  : visibleSubNodes
                                      .map(
                                        (n) => `
                                      <label class="pool-sub-item ${n.enabled ? "checked" : ""}">
                                        <input type="checkbox" data-sub-node-id="${escapeHtml(n.id)}" ${n.enabled ? "checked" : ""} ${busyPool ? "disabled" : ""} />
                                        <span class="pool-proto-tag">${escapeHtml(n.protocol.toUpperCase())}</span>
                                        <span class="pool-sub-name" title="${escapeHtml(`${n.server}:${n.port}`)}">${escapeHtml(n.name)}</span>
                                        ${renderSubLatency(n)}
                                      </label>
                                    `
                                      )
                                      .join("")
                              }
                            </div>
                          `
                          : `<div class="modal-hint">${tHtml("支持 vmess / vless / ss / trojan / hysteria2 / tuic。仅监听本机随机端口供绑定账号使用，不改系统代理。")}</div>`
                      }
                    `
                    : `
                      <textarea id="pool-proxies-input" class="modal-input pool-textarea" rows="4" placeholder="http://{account}:TOKEN@127.0.0.1:2260&#10;http://127.0.0.1:17891-17895&#10;socks5://user:pass@1.2.3.4:1080" spellcheck="false" ${saving ? "disabled" : ""}>${escapeHtml(ppModal.proxiesDraft)}</textarea>
                      <div class="modal-hint">${tHtml("支持纯动态入口（如 socks5://user:pass@host:1000）及模板占位符：{0}（按账号粘性会话，可一键换 IP）、{1}（按连接随机换 IP）", "<code>{session}</code>", "<code>{rand}</code>")}</div>
                      ${
                        manualResults.length > 0
                          ? `<div class="pool-test-list">
                              ${manualResults
                                .map((r) => {
                                  const ok = isUsableNodeLatency(r);
                                  const message = redactProxyCredentialsInText(r.message);
                                  const label = ok ? `${r.latencyMs}ms` : r.targetBlocked ? t("受限") : message || t("失败");
                                  return `<div class="pool-test-item ${ok ? "ok" : "err"}"><span class="pool-test-url">${escapeHtml(sanitizeProxyDisplay(r.proxy))}</span><span title="${escapeHtml(message)}">${escapeHtml(label)}</span></div>`;
                                })
                                .join("")}
                            </div>`
                          : ""
                      }
                    `
                }
              </div>
              ${ppModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(ppModal.error))}</div>` : ""}
              <label class="modal-desc" for="pool-timezone-input">${tHtml("联动默认时区（可选）")}</label>
              <input id="pool-timezone-input" class="modal-input" maxlength="64" placeholder="${tHtml("如 America/Los_Angeles（新绑定账号自动应用）")}" value="${escapeHtml(ppModal.timezoneDraft)}" ${saving ? "disabled" : ""} />
              <div class="preset-chips">
                ${TIMEZONE_PRESETS.map(
                  (p) =>
                    `<button class="preset-chip" data-pool-timezone-preset="${escapeHtml(p.value)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(t(p.label))}</button>`
                ).join("")}
              </div>
              <label class="pool-bypass-tun-row">
                <input id="pool-bypass-tun-checkbox" type="checkbox" ${ppModal.bypassTunDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
                <span>${tHtml("绕过系统 TUN 直连节点（避免与小火箭/Clash 双层代理）")}</span>
              </label>
              <label class="pool-bypass-tun-row">
                <input id="pool-dynamic-rotating-checkbox" type="checkbox" ${ppModal.dynamicRotatingDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
                <span>${tHtml("动态轮换模式（按请求/连接自动换 IP，适配住宅动态代理；同代理保活不冲突）")}</span>
              </label>
            </div>
            <div class="proxy-pool-col">
              <div class="pool-label-row">
                <span class="modal-desc">${tHtml("批量绑定账号（已选 {0} / {1}）", ppModal.selectedAccounts.length, poolAccounts.length)}</span>
                <div class="pool-quick-actions">
                  <button id="pool-select-all-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("全选")}</button>
                  <button id="pool-select-unassigned-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("仅未配代理")}</button>
                  <button id="pool-clear-select-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("清空")}</button>
                </div>
              </div>
              <div class="pool-account-list">
                ${
                  poolAccounts.length === 0
                    ? `<div class="modal-hint">${tHtml("暂无可绑定账号")}</div>`
                    : poolAccounts
                        .map((acc) => {
                          const checked = ppModal.selectedAccounts.some((k) => isSameKey(k, acc));
                          const pShort = providerMap.get(acc.providerId) ?? acc.providerId;
                          const currentPoolObj = ppModal.poolId
                            ? pools.find((p) => p.id === ppModal.poolId)
                            : undefined;
                          const pinnedName =
                            acc.proxyPoolId === ppModal.poolId && currentPoolObj
                              ? deps.resolvePoolNodeDisplayName(currentPoolObj, acc.proxyPoolNodeId)
                              : null;
                          const otherPool =
                            acc.proxyPoolId && acc.proxyPoolId !== ppModal.poolId
                              ? pools.find((p) => p.id === acc.proxyPoolId)?.name
                              : null;
                          const badge = otherPool
                            ? `<span class="pool-acc-tag">${tHtml("池:{0}", escapeHtml(otherPool))}</span>`
                            : pinnedName
                              ? `<span class="pool-acc-tag" title="${tHtml("已在账号设置中固定此节点")}">${tHtml("固定:{0}", escapeHtml(pinnedName))}</span>`
                              : acc.proxyUrl
                                ? `<span class="pool-acc-tag">${tHtml("独立代理")}</span>`
                                : "";
                          return `
                            <label class="pool-account-item ${checked ? "checked" : ""}">
                              <input type="checkbox" data-pool-account-provider="${escapeHtml(acc.providerId)}" data-pool-account-uuid="${escapeHtml(acc.uuid)}" ${checked ? "checked" : ""} ${saving ? "disabled" : ""} />
                              <span class="pool-acc-tag">${escapeHtml(pShort)}</span>
                              <span class="pool-acc-name">${escapeHtml(sidebarAccountName(acc))}</span>
                              ${badge}
                            </label>
                          `;
                        })
                        .join("")
                }
              </div>
              <div class="modal-hint">${tHtml(
                "支持端口区间与 Resin 粘性会话模板：用户名可用 {0}（自动派生为 {1}）、{2}、{3}、{4}。故障时自动切换池内节点，全部不可用时拦截保护不走直连。",
                "<code>{account}</code>",
                `<code>${tHtml("平台.账号ID")}</code>`,
                "<code>{provider}</code>",
                "<code>{short_uuid}</code>",
                "<code>{alias}</code>"
              )}</div>
            </div>
          </div>
          <div class="modal-footer">
            ${editing ? `<button id="pool-delete-btn" class="btn danger-outline left-action" type="button" ${saving ? "disabled" : ""}>${tHtml("删除此池")}</button>` : ""}
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存并应用")}</button>
          </div>
        </div>
      </div>
    `;
}
