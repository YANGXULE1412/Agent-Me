import {
  CUSTOM_SITE_PRESETS,
  EXTERNAL_AGENT_PRESETS,
  TIMEZONE_PRESETS,
  customProviderBadgeColor,
} from "../constants/ui";
import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { ModalMode, ProxyPoolSubLatency } from "../state/uiTypes";
import type { CustomProviderRecord, ManagerSnapshot, PromptTemplate, ProviderInfo } from "../types";
import {
  formatShortTime,
  isMobilePlatform,
  localizeProviderShortName,
  redactProxyCredentialsInText,
  renderMemberAvatarNode,
  supportsAccountProxy,
} from "../utils/accountHelpers";
import { renderMessageTextWithMentions } from "../utils/markdown";
import { formatCookieExpiry } from "../utils/quota";
import { isDesktopOnlyRoute, renderRoutePickerTrigger } from "./routePicker";

export function renderAddRenameModalHtml(
  state: ManagerSnapshot,
  modal: Extract<ModalMode, { kind: "add" | "rename" }>,
  provider: ProviderInfo,
  overlayClass: string,
  poolsNodeLatencyMap: Map<string, ProxyPoolSubLatency>
): string {
  const platform = state.platform;
  const creating = modal.kind === "add";
  const saving = Boolean(modal.saving);
  const proxyTesting = Boolean(modal.proxyTesting);
  const supportsProxy = supportsAccountProxy(platform);
  const targetProviderId = modal.kind === "add" ? modal.providerId : null;
  const targetProvider = targetProviderId
    ? (state.providers.find((p) => p.id === targetProviderId) ?? provider)
    : provider;
  const title = creating
    ? t("新增 {0} 账号", escapeHtml(localizeProviderShortName(targetProvider)))
    : t("账号设置");
  const aliasPlaceholder = creating
    ? t("备注名称（留空自动获取名字，无名字则取邮箱）")
    : t("备注名称（留空保留原备注）");
  const testRes = modal.proxyTestResult;
  const proxyRotating = Boolean(modal.proxyRotating);
  const renameAcc = modal.kind === "rename" ? modal.account : null;
  const currentAcc = renameAcc
    ? (state.accounts.find(
        (a) => a.providerId === renameAcc.providerId && a.uuid === renameAcc.uuid
      ) ?? renameAcc)
    : null;
  const cookieInfo = currentAcc ? formatCookieExpiry(currentAcc) : null;
  const accountModal = modal;
  const pools = state.proxyPools ?? [];
  const selectedPool = accountModal.proxyPoolIdDraft
    ? (pools.find((pl) => pl.id === accountModal.proxyPoolIdDraft) ?? null)
    : null;
  const rawPinnedNodeId = (accountModal.proxyPoolNodeIdDraft ?? "").trim();
  const mobile = isMobilePlatform(platform);
  const desktopOnly = mobile && isDesktopOnlyRoute(selectedPool, rawPinnedNodeId, modal.proxyViaRelayDraft);
  const pinnedNodeValid =
    !selectedPool ||
    !rawPinnedNodeId ||
    (rawPinnedNodeId.startsWith("manual:")
      ? selectedPool.proxies.includes(rawPinnedNodeId.slice("manual:".length))
      : (selectedPool.subscriptionNodes ?? []).some((n) => n.enabled && !n.unsupported && n.id === rawPinnedNodeId));
  const hasInvalidPinnedNode = Boolean(selectedPool && rawPinnedNodeId && !pinnedNodeValid);
  const isCustomProxy = Boolean(
    accountModal.customProxyMode || (!selectedPool && modal.proxyDraft.trim().length > 0)
  );
  const unifiedRouteValue = selectedPool
    ? `pool:${selectedPool.id}|${accountModal.proxyPoolNodeIdDraft ?? ""}`
    : isCustomProxy
      ? "custom"
      : "direct";
  const hasSessionTemplate = selectedPool
    ? selectedPool.proxies.some((p) => /\{session\}|%7bsession%7d/i.test(p))
    : /\{session\}|%7bsession%7d/i.test(modal.proxyDraft);
  const cookieHasContent = Boolean((modal.cookieDraft ?? "").trim() || modal.cookieImporting);

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${title}</div>
          <input id="modal-alias-input" class="modal-input" maxlength="60" placeholder="${aliasPlaceholder}" aria-label="${tHtml("备注名称")}" value="${escapeHtml(modal.draft)}" ${saving ? "disabled" : ""} />
          ${
            supportsProxy
              ? `
            <label class="modal-desc" for="modal-unified-route-select">${tHtml("代理节点")}</label>
            <div class="proxy-input-row">
              ${renderRoutePickerTrigger({
                id: "modal-unified-route-select",
                kind: "account-modal",
                currentValue: unifiedRouteValue,
                mobile,
                pools,
                nodeLatencyMap: poolsNodeLatencyMap,
                directLabel: t("直连（跟随系统）"),
                customLabel: t("手动填写代理地址…"),
                hasInvalidPinnedNode,
                disabled: saving || proxyTesting,
                extraClass: "modal-input modal-select",
              })}
              ${!desktopOnly && !creating && hasSessionTemplate ? `<button id="proxy-rotate-session-btn" class="btn mini-test-btn" type="button" ${saving || proxyTesting || proxyRotating ? "disabled" : ""}>${proxyRotating ? t("切换中...") : t("换 IP")}</button>` : ""}
              <button id="proxy-test-btn" class="btn mini-test-btn" type="button" ${desktopOnly || saving || proxyTesting || proxyRotating ? "disabled" : ""}>${proxyTesting ? t("探测中...") : t("测速查IP")}</button>
            </div>
            ${desktopOnly ? `<div class="modal-hint" role="status">${tHtml("此线路仅支持桌面端。当前配置会保留，若要在手机使用，请选择手动代理或直连。")}</div>` : ""}
            ${
              isCustomProxy
                ? `
                  <input id="modal-proxy-input" class="modal-input" maxlength="512" placeholder="${tHtml("http://127.0.0.1:7890 或 socks5://user:pass@ip:port")}" value="${escapeHtml(modal.proxyDraft)}" autocomplete="off" spellcheck="false" ${saving || desktopOnly ? "disabled" : ""} />
                  ${
                    !isMobilePlatform(state.platform)
                      ? `
                        <label class="modal-check-row">
                          <input id="modal-proxy-via-relay-toggle" class="setting-checkbox" type="checkbox" ${modal.proxyViaRelayDraft ? "checked" : ""} ${saving || proxyTesting ? "disabled" : ""} />
                          <span>${tHtml("经前置线路中转")}</span>
                        </label>
                      `
                      : ""
                  }
                `
                : pools.length === 0
                  ? `<div class="modal-hint">${mobile ? tHtml("手机可使用手动代理或直连。") : tHtml("暂无已导入节点，可先在「代理池」导入 Clash 订阅或配置")}</div>`
                  : ""
            }
            ${testRes ? `<div id="proxy-test-result" class="proxy-test-box ${testRes.targetBlocked ? "warn" : testRes.ok ? "ok" : "err"}">${escapeHtml(redactProxyCredentialsInText(testRes.message))}</div>` : ""}
          `
              : ""
          }
          <label class="modal-desc" for="modal-timezone-input">${tHtml("时区")}</label>
          <div class="preset-chips">
            ${TIMEZONE_PRESETS.map((p) => {
              const chipActive = accountModal.timezoneDraft.trim() === p.value;
              return `<button class="preset-chip ${chipActive ? "active" : ""}" data-timezone-preset="${escapeHtml(p.value)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(t(p.label))}</button>`;
            }).join("")}
          </div>
          <input id="modal-timezone-input" class="modal-input" maxlength="64" placeholder="${tHtml("留空跟随系统，如 Asia/Tokyo")}" value="${escapeHtml(modal.timezoneDraft)}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
          ${
            !creating && !isMobilePlatform(platform)
              ? `
                <label class="modal-check-row" for="modal-keep-ready-toggle">
                  <input id="modal-keep-ready-toggle" class="setting-checkbox" type="checkbox" ${modal.keepReady ? "checked" : ""} ${saving ? "disabled" : ""} />
                  <span>${tHtml("保持就绪（后台常驻登录态与页面，快速切换免重载）")}</span>
                </label>
              `
              : ""
          }
          ${cookieInfo ? `<div class="cookie-detail-box ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.detailText)}</span></div>` : ""}
          <details class="modal-collapsible" ${cookieHasContent ? "open" : ""}>
            <summary class="modal-collapsible-summary">${tHtml("导入 Cookie（可选）")}</summary>
            <div class="modal-collapsible-body">
              <textarea id="modal-cookie-import-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 Cookie 或 JSON...")}" ${saving ? "disabled" : ""}>${escapeHtml(modal.cookieDraft ?? "")}</textarea>
              ${
                creating
                  ? ""
                  : `<div class="cookie-import-actions">
                       <span></span>
                       <button id="modal-import-cookie-btn" class="btn mini-test-btn" type="button" ${saving || modal.cookieImporting ? "disabled" : ""}>${modal.cookieImporting ? t("导入中...") : t("导入 Cookie")}</button>
                     </div>`
              }
            </div>
          </details>
          ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
          <div class="modal-footer">
            ${!creating && currentAcc ? `<div class="modal-footer-left"><button id="modal-clear-data-btn" class="btn danger-outline" type="button" ${saving ? "disabled" : ""}>${modal.confirmClear ? t("确认清空？") : t("清空登录缓存")}</button><button class="btn danger-outline" data-provider-id="${escapeHtml(currentAcc.providerId)}" data-remove-uuid="${escapeHtml(currentAcc.uuid)}" type="button" ${saving ? "disabled" : ""}>${tHtml("移除账号")}</button></div>` : ""}
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? (creating ? t("创建中...") : t("保存中...")) : creating ? t("创建并打开") : t("保存")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderExternalAgentsModalHtml(
  state: ManagerSnapshot,
  eModal: Extract<ModalMode, { kind: "external-agents" }>,
  overlayClass: string
): string {
  const saving = Boolean(eModal.saving);
  const mobile = isMobilePlatform(state.platform);
  const formKind = mobile ? "openai_api" : eModal.formKind;
  const agents = state.externalAgents ?? [];
  const presetsHtml = EXTERNAL_AGENT_PRESETS.map((p, idx) =>
    mobile && p.kind === "local_cli"
      ? ""
      : `<button class="skill-preset-chip" data-ext-preset-idx="${idx}" type="button" ${saving ? "disabled" : ""}>+ ${escapeHtml(t(p.label))}</button>`
  ).join("");
  const listHtml =
    agents.length === 0
      ? `<div class="group-picker-empty">${tHtml("暂未配置 API 或本地 CLI 成员，可点击下方预设或手动添加。")}</div>`
      : agents
          .map((ext) => {
            const desc =
              ext.kind === "openai_api"
                ? `${ext.model} · ${ext.baseUrl}`
                : `${ext.command} ${ext.args.join(" ")}`.trim();
            return `
                <div class="ext-agent-card">
                  <div class="ext-agent-main">
                    ${renderMemberAvatarNode(state, undefined, ext.name, "mini", ext.kind)}
                    <div class="ext-agent-meta">
                      <div class="ext-agent-name">${escapeHtml(ext.name)}</div>
                      <div class="ext-agent-sub">${escapeHtml(desc)}</div>
                    </div>
                  </div>
                  <div class="skill-card-ops">
                    <button class="mini-btn primary-text" data-ext-direct-id="${escapeHtml(ext.id)}" type="button" ${saving || (mobile && ext.kind === "local_cli") ? "disabled" : ""}>${tHtml("单聊")}</button>
                    <button class="mini-btn" data-edit-ext-id="${escapeHtml(ext.id)}" type="button" ${saving || (mobile && ext.kind === "local_cli") ? "disabled" : ""} ${mobile && ext.kind === "local_cli" ? `title="${tHtml("仅桌面端可编辑本地 CLI 智能体")}"` : ""}>${tHtml("编辑")}</button>
                    <button class="mini-btn danger-text" data-delete-ext-id="${escapeHtml(ext.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
              `;
          })
          .join("");

  const fieldsHtml =
    formKind === "openai_api"
      ? `
          <input id="ext-agent-url-input" class="modal-input" maxlength="260" placeholder="${tHtml("Base URL（例如 https://api.deepseek.com/v1 或 http://127.0.0.1:11434/v1）")}" value="${escapeHtml(eModal.baseUrlDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-key-input" class="modal-input" maxlength="512" type="password" placeholder="${tHtml("API Key（本机 Ollama 可留空）")}" value="${escapeHtml(eModal.apiKeyDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-model-input" class="modal-input" maxlength="120" placeholder="${tHtml("模型名称（例如 gpt-4o / deepseek-chat / qwen2.5:14b）")}" value="${escapeHtml(eModal.modelDraft)}" ${saving ? "disabled" : ""} />
        `
      : `
          <input id="ext-agent-cmd-input" class="modal-input" maxlength="260" placeholder="${tHtml("CLI 命令（例如 claude / codex / gemini）")}" value="${escapeHtml(eModal.commandDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-args-input" class="modal-input" maxlength="400" placeholder="${tHtml("命令参数，空格分隔（例如 -p 或 exec {prompt}；无 {prompt} 时走 stdin）")}" value="${escapeHtml(eModal.argsDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-workdir-input" class="modal-input" maxlength="260" placeholder="${tHtml("工作目录（选填，例如 /Users/name/project）")}" value="${escapeHtml(eModal.workdirDraft)}" ${saving ? "disabled" : ""} />
        `;

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("API / 本地 CLI 混合成员")}</div>
          <div class="modal-desc">${tHtml("配置直连 OpenAI 兼容接口或本地 CLI（如 Claude Code / Codex），与网页端账号混编入同一个群聊。")}</div>
          <div class="ext-agent-list">${listHtml}</div>
          <div class="skill-presets-row">
            <span class="skill-presets-label">${tHtml("快速填充：")}</span>
            ${presetsHtml}
          </div>
          <div class="skill-editor-box">
            <div class="ext-form-head">
              <span class="skill-editor-title">${eModal.editingId ? t("编辑成员") : t("新增直连成员")}</span>
              <div class="ext-kind-switch">
                <button class="mini-btn ${formKind === "openai_api" ? "primary-text" : ""}" data-ext-kind="openai_api" type="button" ${saving ? "disabled" : ""}>OpenAI API</button>
                ${
                  mobile
                    ? ""
                    : `<button class="mini-btn ${formKind === "local_cli" ? "primary-text" : ""}" data-ext-kind="local_cli" type="button" ${saving ? "disabled" : ""}>${tHtml("本地 CLI")}</button>`
                }
              </div>
            </div>
            <input id="ext-agent-name-input" class="modal-input" maxlength="40" placeholder="${tHtml("群聊显示名称（如：Claude-Code / DeepSeek）")}" value="${escapeHtml(eModal.nameDraft)}" ${saving ? "disabled" : ""} />
            ${fieldsHtml}
            <div class="skill-editor-actions">
              ${eModal.editingId ? `<button id="ext-agent-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
              <button id="ext-agent-save-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : eModal.editingId ? t("更新成员") : t("+ 保存成员")}</button>
            </div>
          </div>
          ${eModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(eModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button class="btn primary" data-modal-close="1" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderDeleteGroupModalHtml(
  modal: Extract<ModalMode, { kind: "delete-group" }>,
  overlayClass: string
): string {
  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${tHtml("删除群聊「{0}」", escapeHtml(modal.group.name))}</div>
          <div class="modal-desc">${tHtml("将删除该群聊及本地群聊记录。各成员账号与原生网页历史不受影响。")}</div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn danger" type="button">${tHtml("确认删除")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderCustomProviderModalHtml(
  state: ManagerSnapshot,
  cpModal: Extract<ModalMode, { kind: "custom-provider" }>,
  overlayClass: string
): string {
  const saving = Boolean(cpModal.saving);
  const customList: CustomProviderRecord[] = state.customProviders ?? [];
  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("自定义隔离网页站点")}</div>
          <div class="modal-desc">${tHtml("添加任意 AI 网站（需 HTTPS），享受多号 Cookie 隔离与独立代理路由。")}</div>
          <div class="skill-presets-row custom-site-presets">
            <span class="skill-presets-label">${tHtml("常用站点预设：")}</span>
            ${CUSTOM_SITE_PRESETS.map(
              (preset, idx) =>
                `<button class="preset-chip" data-custom-site-preset="${idx}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(preset.name)}</button>`
            ).join("")}
          </div>
          <div class="skill-editor-box">
            <div class="sync-inline-row">
              <input id="custom-site-name" class="modal-input" maxlength="32" placeholder="${tHtml("站点名称（如 ChatGPT）")}" value="${escapeHtml(cpModal.nameDraft)}" ${saving ? "disabled" : ""} />
              <input id="custom-site-short" class="modal-input" maxlength="12" placeholder="${tHtml("简称（如 GPT）")}" value="${escapeHtml(cpModal.shortNameDraft)}" ${saving ? "disabled" : ""} />
            </div>
            <input id="custom-site-url" class="modal-input" maxlength="256" placeholder="${tHtml("入口网址（如 https://chatgpt.com/）")}" value="${escapeHtml(cpModal.entryUrlDraft)}" ${saving ? "disabled" : ""} />
            <input id="custom-site-hosts" class="modal-input" maxlength="256" placeholder="${tHtml("附加 OAuth 登录域名（逗号分隔，如 accounts.google.com，可选）")}" value="${escapeHtml(cpModal.allowedHostsDraft)}" ${saving ? "disabled" : ""} />
            <div class="skill-editor-actions">
              <button id="custom-site-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("添加中...") : t("+ 添加自定义站点")}</button>
            </div>
          </div>
          ${
            customList.length > 0
              ? `<div class="ext-agent-list">
                  ${customList
                    .map(
                      (cp) => `
                    <div class="ext-agent-item">
                      <div class="ext-agent-main">
                        <div class="ext-agent-title">
                          <span>${escapeHtml(cp.name)}</span>
                          <span class="group-provider-tag" style="background:${customProviderBadgeColor(cp.id)};color:#fff">${escapeHtml(cp.shortName)}</span>
                        </div>
                        <div class="ext-agent-sub">${escapeHtml(cp.entryUrl)}</div>
                      </div>
                      <button class="mini-btn danger" data-delete-custom-provider="${escapeHtml(cp.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                    </div>
                  `
                    )
                    .join("")}
                </div>`
              : `<div class="modal-hint">${tHtml("暂未添加自定义站点")}</div>`
          }
          ${cpModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(cpModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button class="btn primary" data-modal-close="1" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
          </div>
        </div>
      </div>
    `;
}

export interface PromptTemplateModalExtras {
  tagsDraft?: string;
  personaDraft?: string;
  tagFilter?: string;
}

export function parsePromptTemplateTags(raw: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of raw.split(/[\s,，;；]+/)) {
    const clean = part.replace(/^#+/, "").trim();
    if (!clean) continue;
    const key = clean.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(clean.slice(0, 24));
    if (out.length >= 8) break;
  }
  return out;
}

export function renderPromptTemplatesModalHtml(
  state: ManagerSnapshot,
  tModal: Extract<ModalMode, { kind: "prompt-templates" }>,
  overlayClass: string,
  extras?: PromptTemplateModalExtras
): string {
  const saving = Boolean(tModal.saving);
  const templates: PromptTemplate[] = state.promptTemplates ?? [];
  const editingTpl = tModal.editingId
    ? templates.find((item) => item.id === tModal.editingId)
    : undefined;
  const tagsDraft =
    extras?.tagsDraft !== undefined
      ? extras.tagsDraft
      : (editingTpl?.tags ?? []).map((tg) => `#${tg}`).join(" ");
  const personaDraft =
    extras?.personaDraft !== undefined
      ? extras.personaDraft
      : editingTpl?.personaPrompt ?? "";
  const activeTagFilter = (extras?.tagFilter ?? "").trim();

  const tagCounts = new Map<string, number>();
  for (const tpl of templates) {
    for (const tg of tpl.tags ?? []) {
      const clean = tg.trim();
      if (!clean) continue;
      tagCounts.set(clean, (tagCounts.get(clean) ?? 0) + 1);
    }
  }
  const allTags = Array.from(tagCounts.entries())
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([tg]) => tg);
  const effectiveTagFilter = activeTagFilter && tagCounts.has(activeTagFilter) ? activeTagFilter : "";
  const visibleTemplates = effectiveTagFilter
    ? templates.filter((tpl) =>
        (tpl.tags ?? []).some((tg) => tg.trim().toLowerCase() === effectiveTagFilter.toLowerCase())
      )
    : templates;

  const cloudSyncActive = Boolean(
    state.settings.webdav?.autoSyncEnabled ||
      state.selfHostedSyncStatus?.connected ||
      state.settings.webdav?.url?.trim()
  );

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("Prompt 快捷指令模板")}</div>
          <div class="modal-desc">${tHtml("在直聊、群聊或全局快问输入框键入")} <code>/</code> ${tHtml("即可按指令缩写、名称或标签过滤并一键插入模板内容。")}</div>
          <div class="tpl-sync-hint ${cloudSyncActive ? "is-synced" : ""}">
            ${
              cloudSyncActive
                ? tHtml("已接入云同步 · 模板、标签与角色设定将随配置自动跨设备同步")
                : tHtml("本地保存 · 在「多端同步」中开启云同步后可跨设备共享模板")
            }
          </div>
          ${
            allTags.length > 0
              ? `
            <div class="tpl-tag-filter-bar" role="tablist" aria-label="${tHtml("按标签筛选模板")}">
              <button class="wx-remark-filter-pill ${!effectiveTagFilter ? "active" : ""}" data-tpl-tag-filter="" type="button">#${tHtml("全部")} (${templates.length})</button>
              ${allTags
                .map(
                  (tg) =>
                    `<button class="wx-remark-filter-pill ${effectiveTagFilter === tg ? "active" : ""}" data-tpl-tag-filter="${escapeHtml(tg)}" type="button">#${escapeHtml(tg)}</button>`
                )
                .join("")}
            </div>
          `
              : ""
          }
          <div class="tpl-list">
            ${
              visibleTemplates.length === 0
                ? `<div class="modal-hint">${effectiveTagFilter ? tHtml("当前标签下暂无模板。") : tHtml("暂无模板，可在下方新增。")}</div>`
                : visibleTemplates
                    .map((tpl) => {
                      const tagsHtml = (tpl.tags ?? [])
                        .filter((tg) => tg.trim())
                        .map((tg) => `<span class="tpl-tag-pill">#${escapeHtml(tg.trim())}</span>`)
                        .join("");
                      const persona = (tpl.personaPrompt ?? "").trim();
                      return `
                    <div class="tpl-item">
                      <div class="tpl-item-main">
                        <div class="tpl-item-head">
                          <code class="tpl-shortcut">/${escapeHtml(tpl.shortcut)}</code>
                          <span class="tpl-title">${escapeHtml(tpl.title)}</span>
                          ${tagsHtml}
                          ${persona ? `<span class="tpl-persona-badge" title="${escapeHtml(persona)}">${tHtml("含角色设定")}</span>` : ""}
                        </div>
                        <div class="tpl-preview">${escapeHtml(tpl.content)}</div>
                      </div>
                      <div class="tpl-item-ops">
                        <button class="mini-btn" data-edit-tpl-id="${escapeHtml(tpl.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                        <button class="mini-btn danger" data-delete-tpl-id="${escapeHtml(tpl.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                      </div>
                    </div>
                  `;
                    })
                    .join("")
            }
          </div>
          <div class="skill-editor-box">
            <div class="ext-form-head">
              <span class="skill-editor-title">${tModal.editingId ? t("编辑模板") : t("新增模板")}</span>
            </div>
            <div class="sync-inline-row">
              <input id="tpl-shortcut-input" class="modal-input" maxlength="24" placeholder="${tHtml("指令缩写（如 sum / tr / code）")}" value="${escapeHtml(tModal.shortcutDraft)}" ${saving ? "disabled" : ""} />
              <input id="tpl-title-input" class="modal-input" maxlength="40" placeholder="${tHtml("模板名称（如 总结要点）")}" value="${escapeHtml(tModal.titleDraft)}" ${saving ? "disabled" : ""} />
            </div>
            <input id="tpl-tags-input" class="modal-input" maxlength="120" placeholder="${tHtml("标签（可选，空格或逗号分隔，如 #写作 #代码 #翻译）")}" value="${escapeHtml(tagsDraft)}" ${saving ? "disabled" : ""} />
            <textarea id="tpl-persona-input" class="modal-textarea" rows="2" maxlength="1000" placeholder="${tHtml("角色 / 系统设定（可选，如：你是一名资深架构师，先给结论再列依据）…")}" ${saving ? "disabled" : ""}>${escapeHtml(personaDraft)}</textarea>
            <textarea id="tpl-content-input" class="modal-textarea" rows="3" maxlength="2000" placeholder="${tHtml("输入提示词正文内容（支持 {{clipboard}} / {{date}} / {{time}} 动态变量）…")}" ${saving ? "disabled" : ""}>${escapeHtml(tModal.contentDraft)}</textarea>
            <div class="skill-editor-actions">
              ${tModal.editingId ? `<button id="tpl-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
              <button id="tpl-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : tModal.editingId ? t("保存修改") : t("+ 新增模板")}</button>
            </div>
          </div>
          ${tModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(tModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button class="btn primary" data-modal-close="1" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderNotesMobileModalHtml(
  state: ManagerSnapshot,
  nm: Extract<ModalMode, { kind: "notes-mobile" }>,
  overlayClass: string
): string {
  const notes = state.notes ?? [];
  const q = nm.query.trim().toLowerCase();
  const filtered = q
    ? notes.filter(
        (n) =>
          n.title.toLowerCase().includes(q) ||
          n.content.toLowerCase().includes(q) ||
          (n.tags ?? []).some((tg) => tg.toLowerCase().includes(q))
      )
    : notes;
  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="ext-form-head">
            <div class="modal-title">${tHtml("全局笔记本 ({0})", notes.length)}</div>
            <button id="notes-new-btn" class="btn primary" type="button">${tHtml("+ 新建")}</button>
          </div>
          <label class="ai-note-toggle-row ${state.settings.aiNoteAccessEnabled ? "is-on" : ""}">
            <span class="ai-note-toggle-text">
              <strong>${tHtml("允许 AI 读写笔记本")}</strong>
              <small>${state.settings.aiNoteAccessEnabled ? tHtml("单聊与群聊 AI 可读取、新建或追加") : tHtml("关闭状态：AI 不会读取或修改笔记")}</small>
            </span>
            <input type="checkbox" class="setting-checkbox" data-ai-note-access-toggle="1" ${state.settings.aiNoteAccessEnabled ? "checked" : ""} />
          </label>
          <input id="notes-mobile-search-input" class="modal-input" placeholder="${tHtml("搜索笔记标题、正文或标签...")}" value="${escapeHtml(nm.query)}" />
          <div class="tpl-list">
            ${
              filtered.length === 0
                ? `<div class="modal-hint">${q ? t("未找到匹配的笔记") : t("暂无笔记")}</div>`
                : filtered
                    .map(
                      (n) => `
                  <div class="tpl-item" data-open-note-id="${escapeHtml(n.id)}" style="cursor:pointer;">
                    <div class="tpl-item-main">
                      <div class="tpl-item-head">
                        ${n.pinned ? `<span class="wx-note-pin">★</span>` : ""}
                        <span class="tpl-title">${escapeHtml(n.title)}</span>
                        <span class="wx-chat-time">${escapeHtml(formatShortTime(n.updatedAtMs))}</span>
                      </div>
                      <div class="tpl-preview">${escapeHtml(n.content.replace(/\s+/g, " ").trim().slice(0, 100))}</div>
                    </div>
                  </div>
                `
                    )
                    .join("")
            }
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderNoteEditorModalHtml(
  state: ManagerSnapshot,
  nModal: Extract<ModalMode, { kind: "note-editor" }>,
  viewMode: string,
  overlayClass: string
): string {
  const saving = Boolean(nModal.saving);
  const isNew = !nModal.noteId;
  const activeGrp = state.activeGroupId
    ? state.groupChats.find((g) => g.id === state.activeGroupId)
    : undefined;
  const canInsertChat =
    viewMode === "groups" || (viewMode === "provider" && Boolean(state.activeAccount));
  const parsedTags = nModal.tagsDraft
    .split(/[,，、\n]+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const previewMetaHtml =
    parsedTags.length > 0 || nModal.sourceLabelDraft
      ? `<div class="sync-inline-row">${parsedTags
          .map((tg) => `<span class="note-tag-pill">#${escapeHtml(tg)}</span>`)
          .join("")}${
          nModal.sourceLabelDraft
            ? `<span class="group-provider-tag" title="${escapeHtml(nModal.sourceLabelDraft)}">${escapeHtml(nModal.sourceLabelDraft)}</span>`
            : ""
        }</div>`
      : "";
  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card note-editor-card">
          <div class="ext-form-head">
            <div class="modal-title">${escapeHtml(
              nModal.previewMode
                ? nModal.titleDraft.trim() || t("未命名笔记")
                : isNew
                  ? t("新建笔记")
                  : t("编辑笔记")
            )}</div>
            <div class="note-editor-head-ops">
              <button id="note-pin-toggle-btn" class="mini-btn ${nModal.pinnedDraft ? "primary-text" : ""}" type="button" ${saving ? "disabled" : ""}>${nModal.pinnedDraft ? t("★ 已置顶") : t("☆ 置顶")}</button>
              <button id="note-preview-toggle-btn" class="mini-btn" type="button">${nModal.previewMode ? t("编辑模式") : t("Markdown 预览")}</button>
            </div>
          </div>
          ${
            nModal.previewMode
              ? `${previewMetaHtml}<div class="note-preview-box md-rendered">${renderMessageTextWithMentions(nModal.contentDraft || t("（暂无正文）"), [])}</div>`
              : `<input id="note-title-input" class="modal-input" maxlength="120" placeholder="${tHtml("笔记标题（留空将自动取正文首行）")}" value="${escapeHtml(nModal.titleDraft)}" ${saving ? "disabled" : ""} />
          <div class="sync-inline-row">
            <input id="note-tags-input" class="modal-input" maxlength="200" placeholder="${tHtml("标签（逗号分隔，如：方案, 待办）")}" value="${escapeHtml(nModal.tagsDraft)}" ${saving ? "disabled" : ""} />
            ${nModal.sourceLabelDraft ? `<span class="group-provider-tag" title="${escapeHtml(nModal.sourceLabelDraft)}">${escapeHtml(nModal.sourceLabelDraft)}</span>` : ""}
          </div>
          <textarea id="note-content-input" class="modal-textarea note-content-textarea" rows="10" maxlength="50000" placeholder="${tHtml("记录思路、要点或 AI 产出（支持 Markdown）…")}" ${saving ? "disabled" : ""}>${escapeHtml(nModal.contentDraft)}</textarea>`
          }
          ${nModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(nModal.error))}</div>` : ""}
          <div class="note-linkage-row">
            <button id="note-copy-btn" class="mini-btn" type="button" ${!nModal.contentDraft.trim() ? "disabled" : ""}>${tHtml("复制正文")}</button>
            ${!isNew ? `<button id="note-export-md-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("导出 .md")}</button>` : ""}
            ${canInsertChat ? `<button id="note-insert-chat-btn" class="mini-btn primary-text" type="button" ${!nModal.contentDraft.trim() ? "disabled" : ""}>${tHtml("发给当前对话")}</button>` : ""}
            ${activeGrp && viewMode === "groups" ? `<button id="note-push-group-ctx-btn" class="mini-btn" type="button" ${saving || !nModal.contentDraft.trim() ? "disabled" : ""}>${tHtml("写入群共享上下文")}</button>` : ""}
            ${!isNew ? `<button id="note-delete-btn" class="mini-btn danger" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>` : ""}
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="note-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存笔记")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderNotePickerModalHtml(
  state: ManagerSnapshot,
  pModal: Extract<ModalMode, { kind: "note-picker" }>,
  overlayClass: string
): string {
  const notes = state.notes ?? [];
  const q = pModal.query.trim().toLowerCase();
  const filtered = q
    ? notes.filter(
        (n) =>
          n.title.toLowerCase().includes(q) ||
          n.content.toLowerCase().includes(q) ||
          (n.tags ?? []).some((tg) => tg.toLowerCase().includes(q))
      )
    : notes;
  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("从笔记本引用内容")}</div>
          <input id="note-picker-search-input" class="modal-input" placeholder="${tHtml("搜索笔记标题或关键字...")}" value="${escapeHtml(pModal.query)}" />
          <div class="tpl-list">
            ${
              filtered.length === 0
                ? `<div class="modal-hint">${q ? t("未找到匹配的笔记") : t("暂无可引用笔记")}</div>`
                : filtered
                    .map(
                      (n) => `
                  <div class="tpl-item">
                    <div class="tpl-item-main">
                      <div class="tpl-item-head">
                        ${n.pinned ? `<span class="wx-note-pin">★</span>` : ""}
                        <span class="tpl-title">${escapeHtml(n.title)}</span>
                      </div>
                      <div class="tpl-preview">${escapeHtml(n.content.replace(/\s+/g, " ").trim().slice(0, 100))}</div>
                    </div>
                    <div class="tpl-item-ops">
                      <button class="mini-btn primary-text" data-pick-note-id="${escapeHtml(n.id)}" type="button">${tHtml("引用")}</button>
                    </div>
                  </div>
                `
                    )
                    .join("")
            }
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
}
