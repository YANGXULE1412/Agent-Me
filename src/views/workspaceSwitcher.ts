import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { ManagerSnapshot } from "../types";

export interface WorkspacePreset {
  id: string;
  name: string;
  icon: string;
  accountTags: string[];
  defaultPoolId: string | null;
  templateTags: string[];
  mcpServerIds: string[];
  builtIn?: boolean;
}

export interface WorkspaceEditorDraft {
  name: string;
  icon: string;
  accountTagsText: string;
  defaultPoolId: string | null;
  templateTagsText: string;
  mcpServerIds: string[];
}

export interface WorkspaceSwitcherState {
  presets: WorkspacePreset[];
  activeWorkspaceId: string;
  modalOpen: boolean;
  editingId: string | null;
  draft: WorkspaceEditorDraft;
  error: string | null;
}

export interface WorkspaceSwitcherCallbacks {
  onSelectWorkspace: (workspaceId: string) => void;
  onSavePreset: (preset: WorkspacePreset) => Promise<void> | void;
  onDeletePreset: (workspaceId: string) => Promise<void> | void;
  onOpenModal?: () => void;
  onCloseModal?: () => void;
  onStateChange: () => void;
}

export function createDefaultWorkspacePresets(): WorkspacePreset[] {
  return [
    {
      id: "all",
      name: t("全部"),
      icon: "🌐",
      accountTags: [],
      defaultPoolId: null,
      templateTags: [],
      mcpServerIds: [],
      builtIn: true,
    },
    {
      id: "coding",
      name: t("编程"),
      icon: "💻",
      accountTags: ["coding", "编程", "dev"],
      defaultPoolId: null,
      templateTags: ["code", "编程", "debug"],
      mcpServerIds: [],
      builtIn: true,
    },
    {
      id: "writing",
      name: t("创作"),
      icon: "✍️",
      accountTags: ["writing", "创作", "content"],
      defaultPoolId: null,
      templateTags: ["writing", "创作", "润色"],
      mcpServerIds: [],
      builtIn: true,
    },
  ];
}

export function createEmptyWorkspaceDraft(): WorkspaceEditorDraft {
  return {
    name: "",
    icon: "📁",
    accountTagsText: "",
    defaultPoolId: null,
    templateTagsText: "",
    mcpServerIds: [],
  };
}

export function createInitialWorkspaceSwitcherState(
  presets: WorkspacePreset[] = createDefaultWorkspacePresets(),
  activeWorkspaceId = "all"
): WorkspaceSwitcherState {
  const safePresets = presets.length > 0 ? presets : createDefaultWorkspacePresets();
  const resolvedActive = safePresets.some((p) => p.id === activeWorkspaceId)
    ? activeWorkspaceId
    : safePresets[0].id;
  return {
    presets: safePresets,
    activeWorkspaceId: resolvedActive,
    modalOpen: false,
    editingId: null,
    draft: createEmptyWorkspaceDraft(),
    error: null,
  };
}

export function parseCommaTags(raw: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of raw.split(/[,，\n]/)) {
    const cleaned = part.trim().replace(/^#+/, "");
    if (!cleaned) continue;
    const key = cleaned.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      out.push(cleaned);
    }
  }
  return out;
}

export function draftFromWorkspacePreset(preset: WorkspacePreset): WorkspaceEditorDraft {
  return {
    name: preset.name,
    icon: preset.icon,
    accountTagsText: preset.accountTags.join(", "),
    defaultPoolId: preset.defaultPoolId ?? null,
    templateTagsText: preset.templateTags.join(", "),
    mcpServerIds: [...preset.mcpServerIds],
  };
}

export function buildWorkspacePresetFromDraft(
  draft: WorkspaceEditorDraft,
  editingId: string | null,
  builtIn = false
): { ok: true; preset: WorkspacePreset } | { ok: false; error: string } {
  const name = draft.name.trim();
  if (!name) {
    return { ok: false, error: t("请输入工作区名称") };
  }
  if (name.length > 32) {
    return { ok: false, error: t("工作区名称不能超过 32 个字符") };
  }
  const icon = draft.icon.trim().slice(0, 8) || "📁";
  const id =
    editingId ||
    `ws_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;

  return {
    ok: true,
    preset: {
      id,
      name,
      icon,
      accountTags: parseCommaTags(draft.accountTagsText),
      defaultPoolId: draft.defaultPoolId?.trim() || null,
      templateTags: parseCommaTags(draft.templateTagsText),
      mcpServerIds: Array.from(
        new Set(draft.mcpServerIds.map((x) => x.trim()).filter(Boolean))
      ),
      builtIn,
    },
  };
}

export function matchesWorkspaceAccount(
  preset: WorkspacePreset,
  accountRemark: string | null | undefined
): boolean {
  if (preset.accountTags.length === 0) return true;
  const remark = (accountRemark ?? "").trim().toLowerCase();
  if (!remark) return false;
  return preset.accountTags.some((tag) => tag.trim().toLowerCase() === remark);
}

export function renderWorkspaceSwitcherBarHtml(state: WorkspaceSwitcherState): string {
  const pillsHtml = state.presets
    .map((preset) => {
      const active = preset.id === state.activeWorkspaceId;
      return `
        <button
          type="button"
          class="workspace-pill ${active ? "active" : ""}"
          data-ws-select-id="${escapeHtml(preset.id)}"
          aria-pressed="${active ? "true" : "false"}"
          title="${escapeHtml(preset.accountTags.length > 0 ? `#${preset.accountTags.join(" #")}` : preset.name)}"
        >
          <span class="workspace-pill-icon" aria-hidden="true">${escapeHtml(preset.icon)}</span>
          <span class="workspace-pill-name">${escapeHtml(preset.name)}</span>
        </button>
      `;
    })
    .join("");

  return `
    <nav class="workspace-switcher-bar" aria-label="${tHtml("工作区切换")}">
      <div class="workspace-pills-scroll">
        ${pillsHtml}
      </div>
      <button
        type="button"
        id="workspace-manage-btn"
        class="workspace-manage-btn mini-btn"
        title="${tHtml("管理工作区预设")}"
      >+ ${tHtml("工作区")}</button>
    </nav>
  `;
}

export function renderWorkspaceEditorModalHtml(
  state: WorkspaceSwitcherState,
  snapshot: ManagerSnapshot,
  overlayClass = "modal-overlay"
): string {
  const pools = snapshot.proxyPools ?? [];
  const mcpServers = snapshot.mcpClientServers ?? [];
  const selectedMcpSet = new Set(state.draft.mcpServerIds);

  const presetListHtml = state.presets
    .map((preset) => {
      const tagHint =
        preset.accountTags.length > 0
          ? preset.accountTags.map((tg) => `#${tg}`).join(" ")
          : t("不限账号标签");
      return `
        <div class="workspace-preset-row ${state.editingId === preset.id ? "is-editing" : ""}">
          <div class="workspace-preset-info">
            <span class="workspace-preset-icon" aria-hidden="true">${escapeHtml(preset.icon)}</span>
            <strong>${escapeHtml(preset.name)}</strong>
            ${preset.builtIn ? `<span class="wx-brand-tag">${tHtml("内置")}</span>` : ""}
            <span class="workspace-preset-tags">${escapeHtml(tagHint)}</span>
          </div>
          <div class="workspace-preset-ops">
            <button type="button" class="mini-btn" data-ws-edit-id="${escapeHtml(preset.id)}">${tHtml("编辑")}</button>
            ${
              preset.builtIn
                ? ""
                : `<button type="button" class="mini-btn danger" data-ws-delete-id="${escapeHtml(preset.id)}">${tHtml("删除")}</button>`
            }
          </div>
        </div>
      `;
    })
    .join("");

  const poolOptionsHtml = [
    `<option value="">${tHtml("默认（不指定代理池）")}</option>`,
    ...pools.map(
      (pool) =>
        `<option value="${escapeHtml(pool.id)}" ${state.draft.defaultPoolId === pool.id ? "selected" : ""}>${escapeHtml(pool.name)}</option>`
    ),
  ].join("");

  const mcpHtml =
    mcpServers.length > 0
      ? mcpServers
          .map(
            (srv) => `
            <label class="workspace-mcp-item">
              <input type="checkbox" data-ws-mcp-id="${escapeHtml(srv.id)}" ${selectedMcpSet.has(srv.id) ? "checked" : ""} />
              <span>${escapeHtml(srv.name)}</span>
            </label>
          `
          )
          .join("")
      : `<span class="modal-hint">${tHtml("暂未配置外部 MCP 服务")}</span>`;

  return `
    <div class="${escapeHtml(overlayClass)}" role="dialog" aria-modal="true" aria-label="${tHtml("工作区预设管理")}">
      <div class="modal-card workspace-editor-modal">
        <div class="modal-header">
          <h3>${tHtml("工作区预设")}</h3>
          <button id="ws-modal-close-btn" class="mini-btn" type="button" aria-label="${tHtml("关闭")}">${tHtml("关闭")}</button>
        </div>

        <div class="workspace-preset-list">
          ${presetListHtml}
        </div>

        <div class="workspace-form-section">
          <h4>${state.editingId ? tHtml("编辑工作区") : tHtml("新建工作区")}</h4>
          <div class="workspace-form-grid">
            <label class="workspace-field">
              <span>${tHtml("图标")}</span>
              <input id="ws-icon-input" type="text" maxlength="8" value="${escapeHtml(state.draft.icon)}" placeholder="📁" />
            </label>
            <label class="workspace-field workspace-field-grow">
              <span>${tHtml("名称")}</span>
              <input id="ws-name-input" type="text" maxlength="32" value="${escapeHtml(state.draft.name)}" placeholder="${tHtml("例如：研究 / 客服")}" />
            </label>
          </div>
          <label class="workspace-field">
            <span>${tHtml("绑定账号标签（逗号分隔，留空表示全部）")}</span>
            <input id="ws-account-tags-input" type="text" value="${escapeHtml(state.draft.accountTagsText)}" placeholder="coding, dev" />
          </label>
          <label class="workspace-field">
            <span>${tHtml("默认代理池")}</span>
            <select id="ws-pool-select">
              ${poolOptionsHtml}
            </select>
          </label>
          <label class="workspace-field">
            <span>${tHtml("模板标签过滤（逗号分隔）")}</span>
            <input id="ws-template-tags-input" type="text" value="${escapeHtml(state.draft.templateTagsText)}" placeholder="code, debug" />
          </label>
          <div class="workspace-field">
            <span>${tHtml("默认启用 MCP 服务")}</span>
            <div class="workspace-mcp-list">${mcpHtml}</div>
          </div>
        </div>

        ${state.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}

        <div class="modal-footer">
          ${state.editingId ? `<button id="ws-cancel-edit-btn" class="mini-btn" type="button">${tHtml("取消编辑")}</button>` : ""}
          <button id="ws-save-btn" class="btn primary" type="button">${state.editingId ? tHtml("保存修改") : tHtml("添加工作区")}</button>
        </div>
      </div>
    </div>
  `;
}

export function bindWorkspaceSwitcherBarEvents(
  container: HTMLElement,
  state: WorkspaceSwitcherState,
  callbacks: WorkspaceSwitcherCallbacks
): void {
  container.querySelectorAll<HTMLButtonElement>("[data-ws-select-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.wsSelectId;
      if (!id || !state.presets.some((p) => p.id === id)) return;
      state.activeWorkspaceId = id;
      callbacks.onSelectWorkspace(id);
      callbacks.onStateChange();
    });
  });

  container.querySelector("#workspace-manage-btn")?.addEventListener("click", () => {
    state.modalOpen = true;
    state.error = null;
    callbacks.onOpenModal?.();
    callbacks.onStateChange();
  });
}

export function bindWorkspaceEditorModalEvents(
  container: HTMLElement,
  state: WorkspaceSwitcherState,
  callbacks: WorkspaceSwitcherCallbacks
): void {
  container.querySelector<HTMLInputElement>("#ws-icon-input")?.addEventListener("input", (ev) => {
    state.draft.icon = (ev.currentTarget as HTMLInputElement).value;
  });
  container.querySelector<HTMLInputElement>("#ws-name-input")?.addEventListener("input", (ev) => {
    state.draft.name = (ev.currentTarget as HTMLInputElement).value;
  });
  container.querySelector<HTMLInputElement>("#ws-account-tags-input")?.addEventListener("input", (ev) => {
    state.draft.accountTagsText = (ev.currentTarget as HTMLInputElement).value;
  });
  container.querySelector<HTMLInputElement>("#ws-template-tags-input")?.addEventListener("input", (ev) => {
    state.draft.templateTagsText = (ev.currentTarget as HTMLInputElement).value;
  });
  container.querySelector<HTMLSelectElement>("#ws-pool-select")?.addEventListener("change", (ev) => {
    const val = (ev.currentTarget as HTMLSelectElement).value.trim();
    state.draft.defaultPoolId = val || null;
  });

  container.querySelectorAll<HTMLInputElement>("[data-ws-mcp-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const id = cb.dataset.wsMcpId;
      if (!id) return;
      const set = new Set(state.draft.mcpServerIds);
      if (cb.checked) set.add(id);
      else set.delete(id);
      state.draft.mcpServerIds = Array.from(set);
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-ws-edit-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.wsEditId;
      const preset = state.presets.find((p) => p.id === id);
      if (!preset) return;
      state.editingId = preset.id;
      state.draft = draftFromWorkspacePreset(preset);
      state.error = null;
      callbacks.onStateChange();
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-ws-delete-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.wsDeleteId;
      if (!id) return;
      const target = state.presets.find((p) => p.id === id);
      if (!target || target.builtIn) return;
      state.presets = state.presets.filter((p) => p.id !== id);
      if (state.activeWorkspaceId === id) {
        state.activeWorkspaceId = state.presets[0]?.id ?? "all";
        callbacks.onSelectWorkspace(state.activeWorkspaceId);
      }
      if (state.editingId === id) {
        state.editingId = null;
        state.draft = createEmptyWorkspaceDraft();
      }
      void callbacks.onDeletePreset(id);
      callbacks.onStateChange();
    });
  });

  container.querySelector("#ws-cancel-edit-btn")?.addEventListener("click", () => {
    state.editingId = null;
    state.draft = createEmptyWorkspaceDraft();
    state.error = null;
    callbacks.onStateChange();
  });

  container.querySelector("#ws-save-btn")?.addEventListener("click", () => {
    const existing = state.editingId
      ? state.presets.find((p) => p.id === state.editingId)
      : undefined;
    const built = buildWorkspacePresetFromDraft(
      state.draft,
      state.editingId,
      Boolean(existing?.builtIn)
    );
    if (!built.ok) {
      state.error = built.error;
      callbacks.onStateChange();
      return;
    }
    const idx = state.presets.findIndex((p) => p.id === built.preset.id);
    if (idx >= 0) {
      state.presets[idx] = built.preset;
    } else {
      state.presets.push(built.preset);
    }
    state.editingId = null;
    state.draft = createEmptyWorkspaceDraft();
    state.error = null;
    void callbacks.onSavePreset(built.preset);
    callbacks.onStateChange();
  });

  container.querySelector("#ws-modal-close-btn")?.addEventListener("click", () => {
    state.modalOpen = false;
    state.error = null;
    callbacks.onCloseModal?.();
    callbacks.onStateChange();
  });
}
