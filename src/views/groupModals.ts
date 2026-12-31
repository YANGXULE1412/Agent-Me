import { GROUP_SKILL_PRESETS } from "../constants/ui";
import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { ModalMode } from "../state/uiTypes";
import type { ExternalAgentKind, ManagerSnapshot } from "../types";
import {
  formatGroupPickerHint,
  isAccountGroupEligible,
  localizeProviderShortName,
  renderMemberAvatarNode,
  renderProviderLogo,
  resolveMemberMeta,
  sameAccountKey,
  sidebarAccountName,
} from "../utils/accountHelpers";
import { formatCookieExpiry } from "../utils/quota";
import { GROUP_WORKFLOW_PRESETS } from "./groupWorkflowPresets";

export interface GroupMcpDraft {
  serverIds: string[];
  allowedTools: string[];
}

export function renderGroupModalHtml(
  state: ManagerSnapshot,
  gModal: Extract<ModalMode, { kind: "group" }>,
  overlayClass: string,
  mcpDraft?: GroupMcpDraft
): string {
  const editing = Boolean(gModal.group);
  const saving = Boolean(gModal.saving);
  const extAgents = state.externalAgents ?? [];
  const eligibleCount =
    state.accounts.filter((a) => isAccountGroupEligible(state, a)).length + extAgents.length;
  const ineligibleCount = state.accounts.length + extAgents.length - eligibleCount;

  const providerGroupsHtml = state.providers
    .filter((p) => p.enabled)
    .map((p) => {
      const accs = state.accounts.filter((a) => {
        if (a.providerId !== p.id) return false;
        if (isAccountGroupEligible(state, a)) return true;
        return Boolean(
          editing &&
            a.authState !== "logged_out" &&
            gModal.selectedMembers.some((m) => m.providerId === a.providerId && m.uuid === a.uuid)
        );
      });
      if (accs.length === 0) return "";
      return `
          <div class="group-picker-section">
            <div class="group-picker-provider">${renderProviderLogo(p, "group-picker-plogo")}<span>${escapeHtml(localizeProviderShortName(p))}</span></div>
            <div class="group-member-list">
              ${accs
                .map((acc) => {
                  const checked = gModal.selectedMembers.some(
                    (m) => m.providerId === acc.providerId && m.uuid === acc.uuid
                  );
                  const cookieHint = formatCookieExpiry(acc);
                  const cueRoles = acc.providerId === "cue" ? (acc.cueAgents ?? []) : [];
                  const subRolesHtml =
                    cueRoles.length > 0
                      ? `<div class="cue-subroles-box">
                          <div class="cue-subroles-tip">${tHtml("可选 Cue 角色作为独立成员入群：")}</div>
                          <div class="cue-subroles-grid">
                            ${cueRoles
                              .map((ag) => {
                                const compUuid = `${acc.uuid}#${ag.agentUid}`;
                                const subChecked = gModal.selectedMembers.some(
                                  (m) => m.providerId === "cue" && m.uuid === compUuid
                                );
                                return `
                                  <button
                                    class="cue-subrole-chip ${subChecked ? "selected" : ""}"
                                    data-toggle-group-member="1"
                                    data-member-provider="cue"
                                    data-member-uuid="${escapeHtml(compUuid)}"
                                    title="${escapeHtml(ag.rolePrompt || ag.description || ag.name)}"
                                    type="button"
                                    ${saving ? "disabled" : ""}
                                  >
                                    <span class="cue-subrole-check">${subChecked ? "✓" : "+"}</span>
                                    <span>${escapeHtml(ag.name)}</span>
                                  </button>
                                `;
                              })
                              .join("")}
                          </div>
                        </div>`
                      : "";
                  return `
                    <div class="group-member-wrap">
                      <button
                        class="group-member-option ${checked ? "selected" : ""}"
                        data-toggle-group-member="1"
                        data-member-provider="${escapeHtml(acc.providerId)}"
                        data-member-uuid="${escapeHtml(acc.uuid)}"
                        type="button"
                        ${saving ? "disabled" : ""}
                      >
                        <span class="group-check-box">${checked ? "✓" : ""}</span>
                        ${renderMemberAvatarNode(state, acc, sidebarAccountName(acc), "mini")}
                        <span class="group-option-meta">
                          <span class="group-option-name">${escapeHtml(sidebarAccountName(acc))}</span>
                          ${cookieHint ? `<span class="group-option-sub">${escapeHtml(cookieHint.shortText)}</span>` : ""}
                        </span>
                      </button>
                      ${subRolesHtml}
                    </div>
                  `;
                })
                .join("")}
            </div>
          </div>
        `;
    })
    .filter(Boolean)
    .join("");

  const extKindGroups: Array<{ kind: ExternalAgentKind; title: string; pid: "api" | "cli" }> = [
    { kind: "openai_api", title: "OpenAI API", pid: "api" },
    { kind: "local_cli", title: t("本地 CLI"), pid: "cli" },
  ];
  const externalGroupHtml = extKindGroups
    .map(({ kind, title, pid }) => {
      const list = extAgents.filter((e) => e.kind === kind);
      if (list.length === 0) return "";
      return `
          <div class="group-picker-section">
            <div class="group-picker-provider"><span>${escapeHtml(title)}</span><span class="group-provider-tag">${tHtml("直连")}</span></div>
            <div class="group-member-list">
              ${list
                .map((ext) => {
                  const checked = gModal.selectedMembers.some(
                    (m) => m.providerId === pid && m.uuid === ext.id
                  );
                  const sub = ext.kind === "openai_api" ? ext.model : ext.command;
                  return `
                    <button
                      class="group-member-option ${checked ? "selected" : ""}"
                      data-toggle-group-member="1"
                      data-member-provider="${pid}"
                      data-member-uuid="${escapeHtml(ext.id)}"
                      type="button"
                      ${saving ? "disabled" : ""}
                    >
                      <span class="group-check-box">${checked ? "✓" : ""}</span>
                      ${renderMemberAvatarNode(state, undefined, ext.name, "mini", ext.kind)}
                      <span class="group-option-meta">
                        <span class="group-option-name">${escapeHtml(ext.name)}</span>
                        <span class="group-option-sub">${escapeHtml(sub)}</span>
                      </span>
                    </button>
                  `;
                })
                .join("")}
            </div>
          </div>
        `;
    })
    .filter(Boolean)
    .join("");

  const pickerContent = `${providerGroupsHtml}${externalGroupHtml}`;
  const hintText = formatGroupPickerHint(
    eligibleCount,
    ineligibleCount,
    gModal.selectedMembers.length,
    Boolean(pickerContent)
  );

  const presetsStripHtml = !editing
    ? `<div class="group-preset-strip">
          <span class="group-preset-label">${tHtml("快速模板：")}</span>
          ${GROUP_WORKFLOW_PRESETS.map((p) => {
            const selected = gModal.presetId === p.id;
            return `<button class="group-preset-chip ${selected ? "active" : ""}" data-group-preset-id="${escapeHtml(p.id)}" type="button" title="${escapeHtml(t(p.sharedContext))}" ${saving ? "disabled" : ""}>${escapeHtml(t(p.name))}</button>`;
          }).join("")}
        </div>`
    : "";

  const enabledMcpServers = (state.mcpClientServers ?? []).filter((s) => s.enabled);
  const selectedMcpIds = new Set(mcpDraft?.serverIds ?? gModal.group?.mcpServerIds ?? []);
  const mcpToolsText = (mcpDraft?.allowedTools ?? gModal.group?.mcpAllowedTools ?? []).join(", ");
  const mcpBindingHtml =
    enabledMcpServers.length > 0
      ? `
        <details class="modal-collapsible group-mcp-section" ${selectedMcpIds.size > 0 ? "open" : ""}>
          <summary class="modal-collapsible-summary">${tHtml("MCP 工具服务绑定（可选，已选 {0} 个）", selectedMcpIds.size)}</summary>
          <div class="modal-collapsible-body">
            <div class="group-mcp-server-list">
              ${enabledMcpServers
                .map(
                  (srv) => `
                  <label class="local-scope-check">
                    <input type="checkbox" data-group-mcp-server-id="${escapeHtml(srv.id)}" ${selectedMcpIds.has(srv.id) ? "checked" : ""} ${saving ? "disabled" : ""} />
                    <span>${escapeHtml(srv.name)} <small>(${srv.transport === "stdio" ? "STDIO" : "HTTP"})</small></span>
                  </label>
                `
                )
                .join("")}
            </div>
            <input id="modal-group-mcp-tools-input" class="modal-input" maxlength="400" placeholder="${tHtml("允许的工具白名单（可选，逗号分隔；留空按服务配置）")}" value="${escapeHtml(mcpToolsText)}" ${saving ? "disabled" : ""} />
          </div>
        </details>
      `
      : "";

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-modal-card">
          <div class="modal-title">${editing ? t("编辑「{0}」", escapeHtml(gModal.group!.name)) : t("创建群聊")}</div>
          ${presetsStripHtml}
          <input id="modal-group-name-input" class="modal-input" maxlength="32" placeholder="${tHtml("群聊名称（如：产品头脑风暴）")}" aria-label="${tHtml("群聊名称")}" value="${escapeHtml(gModal.nameDraft)}" ${saving ? "disabled" : ""} />
          <div class="group-picker-head-row">
            <div class="modal-desc">${tHtml("选择参与群聊的网页账号或 API / CLI 成员")}</div>
            <button id="open-external-agents-from-group-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 管理 API/CLI")}</button>
          </div>
          <div class="group-member-picker">
            ${pickerContent || `<div class="group-picker-empty">${tHtml("当前没有可用成员，可登录网页或点击右上角添加 API / CLI")}</div>`}
          </div>
          ${mcpBindingHtml}
          <div id="modal-group-hint" class="modal-hint">${escapeHtml(hintText)}</div>
          ${gModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(gModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving || gModal.selectedMembers.length === 0 ? "disabled" : ""}>${saving ? (editing ? t("保存中...") : t("创建中...")) : editing ? t("保存") : t("创建群聊")}</button>
          </div>
        </div>
      </div>
    `;
}

export function renderGroupKnowledgeModalHtml(
  state: ManagerSnapshot,
  kModal: Extract<ModalMode, { kind: "group-knowledge" }>,
  overlayClass: string
): string {
  const saving = Boolean(kModal.saving);
  const enabledCount = kModal.skillsDraft.filter((s) => s.enabled).length;
  const latestGroup = state.groupChats.find((g) => g.id === kModal.group.id) ?? kModal.group;

  let tabBody = "";
  if (kModal.tab === "context") {
    tabBody = `
        <div class="modal-desc">${tHtml("所有被 @ 唤醒的成员在首次进入或配置变更后自动增量同步此上下文，API / CLI 成员每轮自动携带。")}</div>
        <textarea
          id="modal-group-context-input"
          class="modal-textarea"
          rows="8"
          maxlength="8000"
          placeholder="${tHtml("例如：项目采用 Tauri + Rust + TypeScript；核心约束是低内存；当前正在排查…")}"
          ${saving ? "disabled" : ""}
        >${escapeHtml(kModal.contextDraft)}</textarea>
        <div class="modal-hint"><span id="modal-group-context-count">${kModal.contextDraft.length}</span>${tHtml("/8000 字符 · 也可点消息「沉淀上下文」或顶部「沉淀本轮结论」")}</div>
      `;
  } else if (kModal.tab === "skills") {
    const presetsHtml = GROUP_SKILL_PRESETS.map((p, idx) => {
      const added = kModal.skillsDraft.some((s) => s.name === p.name);
      return `<button class="skill-preset-chip" data-add-skill-preset="${idx}" type="button" title="${escapeHtml(t(p.description))}" ${saving || added ? "disabled" : ""}>${added ? "✓" : "+"} ${escapeHtml(t(p.name))}</button>`;
    }).join("");

    const skillsHtml =
      kModal.skillsDraft.length === 0
        ? `<div class="group-picker-empty">${tHtml("暂未添加共享技能，可点击上方预设或下方自定义添加。")}</div>`
        : kModal.skillsDraft
            .map(
              (s) => `
              <div class="skill-card ${s.enabled ? "" : "disabled"}">
                <div class="skill-card-head">
                  <label class="skill-toggle-label">
                    <input type="checkbox" data-toggle-skill-id="${escapeHtml(s.id)}" ${s.enabled ? "checked" : ""} ${saving ? "disabled" : ""} />
                    <span class="skill-card-name">${escapeHtml(s.name)}</span>
                  </label>
                  <div class="skill-card-ops">
                    <button class="mini-btn" data-edit-skill-id="${escapeHtml(s.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                    <button class="mini-btn danger-text" data-delete-skill-id="${escapeHtml(s.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
                <div class="skill-card-desc">${escapeHtml(s.description || s.content)}</div>
              </div>
            `
            )
            .join("");

    tabBody = `
        <div class="skill-presets-row">
          <span class="skill-presets-label">${tHtml("预设：")}</span>
          ${presetsHtml}
        </div>
        <div class="skills-list">${skillsHtml}</div>
        <div class="skill-editor-box">
          <div class="skill-editor-title">${kModal.editingSkillId ? t("编辑共享技能") : t("添加自定义技能")}</div>
          <input id="modal-skill-name-input" class="modal-input" maxlength="48" placeholder="${tHtml("技能名称（如：代码审查规范）")}" value="${escapeHtml(kModal.skillNameDraft)}" ${saving ? "disabled" : ""} />
          <input id="modal-skill-desc-input" class="modal-input" maxlength="120" placeholder="${tHtml("简短说明（选填）")}" value="${escapeHtml(kModal.skillDescDraft)}" ${saving ? "disabled" : ""} />
          <textarea id="modal-skill-content-input" class="modal-textarea" rows="3" maxlength="2000" placeholder="${tHtml("输入注入给各 AI 成员的技能指令原文…")}" ${saving ? "disabled" : ""}>${escapeHtml(kModal.skillContentDraft)}</textarea>
          <div class="skill-editor-actions">
            ${kModal.editingSkillId ? `<button id="modal-skill-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
            <button id="modal-skill-save-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${kModal.editingSkillId ? t("更新技能") : t("+ 添加技能")}</button>
          </div>
        </div>
      `;
  } else if (kModal.tab === "roles") {
    const roleRowsHtml = latestGroup.members
      .map((m) => {
        const meta = resolveMemberMeta(state, m);
        const roleRec = kModal.rolesDraft.find((r) => sameAccountKey(r.member, m));
        const curRole = roleRec?.role ?? "";
        const curCueAgentUid = roleRec?.cueAgentUid ?? "";
        const cueAgentsList =
          !meta.isExternal && meta.acc?.providerId === "cue" ? (meta.acc.cueAgents ?? []) : [];
        const cueRoleSelectHtml =
          cueAgentsList.length > 0
            ? `
                <select
                  class="modal-input modal-select role-cue-agent-select"
                  data-role-cue-agent-provider="${escapeHtml(m.providerId)}"
                  data-role-cue-agent-uuid="${escapeHtml(m.uuid)}"
                  ${saving ? "disabled" : ""}
                >
                  <option value="" ${!curCueAgentUid ? "selected" : ""}>${tHtml("默认 Cue Agent（按群聊会话自动）")}</option>
                  ${cueAgentsList
                    .map(
                      (ag) =>
                        `<option value="${escapeHtml(ag.agentUid)}" ${curCueAgentUid === ag.agentUid ? "selected" : ""}>${tHtml("Cue 角色：{0}", escapeHtml(ag.name))}</option>`
                    )
                    .join("")}
                </select>
              `
            : "";
        const binding = !meta.isExternal
          ? (latestGroup.threadBindings ?? []).find((tb) => sameAccountKey(tb.member, m))
          : undefined;
        let boundShort = "";
        if (binding) {
          try {
            const u = new URL(binding.threadUrl);
            boundShort = `${u.hostname}${u.pathname}`;
          } catch {
            boundShort = binding.threadUrl;
          }
        }
        const bindingHtml = meta.isExternal
          ? `<div class="role-thread-row"><span class="thread-stateless-tag">${tHtml("无状态直连（每轮携带完整上下文）")}</span></div>`
          : binding
            ? `
                <div class="role-thread-row">
                  <span class="thread-bound-pill" title="${escapeHtml(binding.threadUrl)}">${tHtml("已绑定专属会话 · {0}", escapeHtml(boundShort))}</span>
                  <button class="mini-btn" data-reset-thread-provider="${escapeHtml(m.providerId)}" data-reset-thread-uuid="${escapeHtml(m.uuid)}" type="button" ${saving ? "disabled" : ""}>${tHtml("重置会话")}</button>
                </div>
              `
            : `<div class="role-thread-row"><span class="thread-unbound-tag">${tHtml("首次发消息时自动创建专属会话（不污染日常聊天）")}</span></div>`;

        return `
            <div class="role-row">
              <div class="role-member-meta">
                ${renderMemberAvatarNode(state, meta.acc, meta.alias, "mini", meta.ext?.kind)}
                <span class="role-member-name">${escapeHtml(meta.alias)}</span>
                <span class="group-provider-tag">${escapeHtml(meta.providerShort)}</span>
              </div>
              <input
                class="modal-input role-input"
                maxlength="120"
                data-role-provider="${escapeHtml(m.providerId)}"
                data-role-uuid="${escapeHtml(m.uuid)}"
                placeholder="${tHtml("成员分工（如：前端性能优化与交互评审）")}"
                value="${escapeHtml(curRole)}"
                ${saving ? "disabled" : ""}
              />
              ${cueRoleSelectHtml}
              ${bindingHtml}
            </div>
          `;
      })
      .join("");

    tabBody = `
        <div class="modal-desc">${tHtml("配置各成员专属分工指令，并可查看/重置网页成员绑定的群聊独立会话 URL。")}</div>
        <div class="role-list">${roleRowsHtml || `<div class="group-picker-empty">${tHtml("暂无成员")}</div>`}</div>
      `;
  } else {
    const snap = kModal.adaptersSnap;
    const chipsHtml = (snap?.adapters ?? [])
      .map(
        (a) =>
          `<span class="adapter-chip" title="${escapeHtml(a.hostPatterns.join(", "))}">${escapeHtml(a.name)} (${escapeHtml(a.id)})</span>`
      )
      .join("");
    tabBody = `
        <div class="modal-desc">${tHtml("声明式网站适配器（内置 Muse / Hark 规则，可按需热覆盖选择器）与 Fetch/SSE 只读挂钩协同工作。")}</div>
        <div class="adapter-chip-row">${chipsHtml || `<span class="modal-hint">${tHtml("正在读取规则…")}</span>`}</div>
        <div class="modal-hint">${tHtml("覆盖规则文件（保存即热生效，无需重编译）：")}<code>${escapeHtml(snap?.overridePath ?? "site_adapters.json")}</code></div>
        <textarea
          id="modal-adapters-json-input"
          class="modal-textarea code"
          rows="7"
          placeholder='${tHtml("可选：输入 JSON 数组覆盖内置规则，例如 [{\"id\":\"muse\",\"name\":\"Muse\",\"hostPatterns\":[\"muse.ai\"],\"composerSelectors\":[\"textarea\"]}]")}'
          ${saving ? "disabled" : ""}
        >${escapeHtml(kModal.adaptersJsonDraft)}</textarea>
        <div class="skill-editor-actions">
          <button id="modal-adapters-reset-btn" class="mini-btn" type="button" ${saving || !snap?.hasOverrides ? "disabled" : ""}>${tHtml("恢复内置默认")}</button>
        </div>
      `;
  }

  const confirmLabel =
    kModal.tab === "adapters"
      ? saving
        ? t("保存中...")
        : t("保存并热生效")
      : saving
        ? t("保存中...")
        : t("保存配置");

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("共享上下文 & 技能 · {0}", escapeHtml(latestGroup.name))}</div>
          <div class="knowledge-tabs">
            <button class="knowledge-tab ${kModal.tab === "context" ? "active" : ""}" data-knowledge-tab="context" type="button" ${saving ? "disabled" : ""}>${tHtml("共享上下文")}</button>
            <button class="knowledge-tab ${kModal.tab === "skills" ? "active" : ""}" data-knowledge-tab="skills" type="button" ${saving ? "disabled" : ""}>${tHtml("共享技能 ({0})", enabledCount)}</button>
            <button class="knowledge-tab ${kModal.tab === "roles" ? "active" : ""}" data-knowledge-tab="roles" type="button" ${saving ? "disabled" : ""}>${tHtml("分工 &amp; 会话")}</button>
            <button class="knowledge-tab ${kModal.tab === "adapters" ? "active" : ""}" data-knowledge-tab="adapters" type="button" ${saving ? "disabled" : ""}>${tHtml("站点规则{0}", kModal.adaptersSnap?.hasOverrides ? " *" : "")}</button>
          </div>
          ${tabBody}
          ${kModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(kModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${confirmLabel}</button>
          </div>
        </div>
      </div>
    `;
}
