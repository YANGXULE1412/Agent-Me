import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { AccountRecord, ManagerSnapshot } from "../types";

export type MuseGalleryKind = "all" | "image" | "svg" | "html";
export type MuseGalleryTab = "gallery" | "workspace" | "approval";
export type MuseApprovalModeOption = "manual" | "smartSafe" | "approveAll";

export interface MuseGalleryItemView {
  id: string;
  accountUuid: string;
  accountLabel: string;
  kind: "image" | "svg" | "html";
  title: string;
  prompt: string;
  sourcePreview: string;
  createdAtMs: number;
  tags?: string[];
}

export interface MuseWorkspaceFileSummaryView {
  relPath: string;
  sizeBytes: number;
  extension: string;
}

export interface MuseExtractedArtifactView {
  relPath: string;
  language: string;
  content: string;
  sourceHint: string;
}

export interface MuseFileWriteDiffPreviewView {
  relPath: string;
  existsBefore: boolean;
  addedLines: number;
  removedLines: number;
  unifiedDiff: string;
  safeToWrite: boolean;
}

export interface MuseApprovalLogViewEntry {
  timestampMs: number;
  accountUuid: string;
  accountLabel: string;
  actionSummary: string;
  decision: string;
  mode: MuseApprovalModeOption;
  autoApproved: boolean;
}

export interface MuseGalleryModalState {
  activeTab: MuseGalleryTab;
  // Gallery
  items: MuseGalleryItemView[];
  filterAccountUuid: string;
  filterKind: MuseGalleryKind;
  filterQuery: string;
  multiDrawPrompt: string;
  multiDrawAccountUuids: string[];
  multiDrawBusy: boolean;
  // Workspace Bridge
  workspaceRootPath: string;
  workspaceScanSummary: string;
  workspaceFiles: MuseWorkspaceFileSummaryView[];
  artifacts: MuseExtractedArtifactView[];
  selectedArtifactPath: string | null;
  diffPreview: MuseFileWriteDiffPreviewView | null;
  workspaceBusy: boolean;
  // Approval Engine
  approvalMode: MuseApprovalModeOption;
  approvalLogs: MuseApprovalLogViewEntry[];
  // Status
  notice: string | null;
  error: string | null;
}

export interface MuseGalleryModalCallbacks {
  onParallelDraw: (prompt: string, accountUuids: string[]) => Promise<void>;
  onCopyPrompt?: (prompt: string) => Promise<void> | void;
  onScanWorkspace: (rootPath: string) => Promise<void>;
  onPreviewArtifactDiff: (rootPath: string, artifact: MuseExtractedArtifactView) => Promise<void>;
  onConfirmWriteArtifact: (rootPath: string, artifact: MuseExtractedArtifactView) => Promise<void>;
  onChangeApprovalMode: (mode: MuseApprovalModeOption) => Promise<void>;
  onRefreshApprovalLogs?: () => Promise<void>;
  onClose: () => void;
  onStateChange: () => void;
}

export function createInitialMuseGalleryModalState(
  activeTab: MuseGalleryTab = "gallery"
): MuseGalleryModalState {
  return {
    activeTab,
    items: [],
    filterAccountUuid: "",
    filterKind: "all",
    filterQuery: "",
    multiDrawPrompt: "",
    multiDrawAccountUuids: [],
    multiDrawBusy: false,
    workspaceRootPath: "",
    workspaceScanSummary: "",
    workspaceFiles: [],
    artifacts: [],
    selectedArtifactPath: null,
    diffPreview: null,
    workspaceBusy: false,
    approvalMode: "smartSafe",
    approvalLogs: [],
    notice: null,
    error: null,
  };
}

export function isSafePreviewMediaUrl(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return (
    lower.startsWith("https://") ||
    lower.startsWith("http://") ||
    lower.startsWith("data:image/")
  );
}

export function collectMuseImageAccounts(snapshot: ManagerSnapshot): {
  accounts: AccountRecord[];
  imageTaggedUuids: Set<string>;
} {
  const accounts = snapshot.accounts.filter(
    (acc) => acc.providerId === "muse" && acc.authState === "authenticated"
  );
  const imageTaggedUuids = new Set<string>();
  for (const acc of accounts) {
    const remark = (acc.remark ?? "").toLowerCase();
    if (remark.includes("生图") || remark.includes("image") || remark.includes("画图")) {
      imageTaggedUuids.add(acc.uuid);
    }
  }
  return { accounts, imageTaggedUuids };
}

export function filterMuseGalleryItems(
  items: MuseGalleryItemView[],
  accountUuid: string,
  kind: MuseGalleryKind,
  query: string
): MuseGalleryItemView[] {
  const q = query.trim().toLowerCase();
  return items.filter((item) => {
    if (accountUuid && item.accountUuid !== accountUuid) return false;
    if (kind !== "all" && item.kind !== kind) return false;
    if (!q) return true;
    if (item.title.toLowerCase().includes(q)) return true;
    if (item.prompt.toLowerCase().includes(q)) return true;
    if (item.accountLabel.toLowerCase().includes(q)) return true;
    return (item.tags ?? []).some((tg) => tg.toLowerCase().includes(q));
  });
}

function formatLogTime(ts: number): string {
  if (!ts) return "-";
  const d = new Date(ts);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

function approvalModeLabel(mode: MuseApprovalModeOption): string {
  switch (mode) {
    case "manual":
      return t("手动审批");
    case "smartSafe":
      return t("安全分级自动");
    case "approveAll":
      return t("全部自动审批");
  }
}

function renderGalleryTabHtml(
  state: MuseGalleryModalState,
  snapshot: ManagerSnapshot
): string {
  const { accounts: museAccounts, imageTaggedUuids } = collectMuseImageAccounts(snapshot);
  const filtered = filterMuseGalleryItems(
    state.items,
    state.filterAccountUuid,
    state.filterKind,
    state.filterQuery
  );
  const selectedUuids = new Set(state.multiDrawAccountUuids);

  const accountOptions = [
    `<option value="">${tHtml("全部 Muse 账号")}</option>`,
    ...museAccounts.map(
      (acc) =>
        `<option value="${escapeHtml(acc.uuid)}" ${state.filterAccountUuid === acc.uuid ? "selected" : ""}>${escapeHtml(acc.alias || acc.uuid.slice(0, 8))}</option>`
    ),
  ].join("");

  const kindChips = (["all", "image", "svg", "html"] as MuseGalleryKind[])
    .map((k) => {
      const label = k === "all" ? t("全部") : k.toUpperCase();
      return `<button type="button" class="mini-btn ${state.filterKind === k ? "primary active" : ""}" data-mg-kind="${k}">${escapeHtml(label)}</button>`;
    })
    .join("");

  const multiDrawTargetsHtml =
    museAccounts.length > 0
      ? museAccounts
          .map((acc) => {
            const isImgTag = imageTaggedUuids.has(acc.uuid);
            const label = acc.alias || acc.uuid.slice(0, 8);
            return `
              <label class="mg-draw-account-chip ${isImgTag ? "is-image-tag" : ""}">
                <input type="checkbox" data-mg-draw-uuid="${escapeHtml(acc.uuid)}" ${selectedUuids.has(acc.uuid) ? "checked" : ""} ${state.multiDrawBusy ? "disabled" : ""} />
                <span>${escapeHtml(label)}${isImgTag ? ` #${tHtml("生图")}` : ""}</span>
              </label>
            `;
          })
          .join("")
      : `<span class="modal-hint">${tHtml("暂无已登录的 Muse 账号")}</span>`;

  const cardsHtml =
    filtered.length > 0
      ? filtered
          .map((item) => {
            const previewHtml =
              item.kind === "image" && isSafePreviewMediaUrl(item.sourcePreview)
                ? `<img class="mg-card-img" src="${escapeHtml(item.sourcePreview)}" alt="${escapeHtml(item.title)}" loading="lazy" />`
                : `<pre class="mg-card-code">${escapeHtml(item.sourcePreview.slice(0, 420))}</pre>`;
            return `
              <article class="mg-card" data-mg-item-id="${escapeHtml(item.id)}">
                <div class="mg-card-preview">${previewHtml}</div>
                <div class="mg-card-meta">
                  <div class="mg-card-head">
                    <strong>${escapeHtml(item.title)}</strong>
                    <span class="wx-brand-tag">${escapeHtml(item.kind.toUpperCase())}</span>
                  </div>
                  <div class="mg-card-sub">
                    <span>${escapeHtml(item.accountLabel)}</span>
                    <span>${escapeHtml(formatLogTime(item.createdAtMs))}</span>
                  </div>
                  ${
                    item.prompt
                      ? `<p class="mg-card-prompt" title="${escapeHtml(item.prompt)}">${escapeHtml(item.prompt)}</p>`
                      : ""
                  }
                  <div class="mg-card-ops">
                    <button type="button" class="mini-btn" data-mg-copy-prompt="${escapeHtml(item.prompt)}">${tHtml("复制提示词")}</button>
                  </div>
                </div>
              </article>
            `;
          })
          .join("")
      : `<div class="modal-hint">${tHtml("当前筛选条件下暂无画廊产物。")}</div>`;

  return `
    <div class="mg-parallel-draw-box">
      <div class="mg-section-title">${tHtml("并行抽卡（一键多号生图）")}</div>
      <div class="mg-draw-targets">${multiDrawTargetsHtml}</div>
      <div class="mg-draw-row">
        <input id="mg-draw-prompt-input" type="text" value="${escapeHtml(state.multiDrawPrompt)}" placeholder="${tHtml("输入统一提示词，同时发送到勾选的 Muse 账号…")}" ${state.multiDrawBusy ? "disabled" : ""} />
        <button id="mg-draw-submit-btn" type="button" class="btn primary" ${state.multiDrawBusy || state.multiDrawAccountUuids.length === 0 ? "disabled" : ""}>${state.multiDrawBusy ? tHtml("发送中…") : tHtml("并行抽卡 ({0})", state.multiDrawAccountUuids.length)}</button>
      </div>
    </div>

    <div class="mg-filter-bar">
      <select id="mg-filter-account-select">${accountOptions}</select>
      <div class="mg-kind-chips">${kindChips}</div>
      <input id="mg-filter-query-input" type="text" value="${escapeHtml(state.filterQuery)}" placeholder="${tHtml("搜索标题、提示词或标签…")}" />
    </div>

    <div class="mg-grid" style="display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:10px;">
      ${cardsHtml}
    </div>
  `;
}

function renderUnifiedDiffLines(unifiedDiff: string): string {
  return unifiedDiff
    .split(/\r?\n/)
    .map((line) => {
      let cls = "mg-diff-ctx";
      if (line.startsWith("+++") || line.startsWith("---")) cls = "mg-diff-file";
      else if (line.startsWith("@@")) cls = "mg-diff-hunk";
      else if (line.startsWith("+")) cls = "mg-diff-add";
      else if (line.startsWith("-")) cls = "mg-diff-del";
      return `<div class="mg-diff-line ${cls}">${escapeHtml(line)}</div>`;
    })
    .join("");
}

function renderWorkspaceTabHtml(state: MuseGalleryModalState): string {
  const artifactsHtml =
    state.artifacts.length > 0
      ? state.artifacts
          .map((art) => {
            const active = state.selectedArtifactPath === art.relPath;
            return `
              <div class="mg-artifact-row ${active ? "is-active" : ""}">
                <div class="mg-artifact-meta">
                  <code>${escapeHtml(art.relPath)}</code>
                  <span class="wx-brand-tag">${escapeHtml(art.language || "text")}</span>
                </div>
                <button type="button" class="mini-btn" data-mg-preview-artifact="${escapeHtml(art.relPath)}" ${state.workspaceBusy ? "disabled" : ""}>${tHtml("预览差异")}</button>
              </div>
            `;
          })
          .join("")
      : `<div class="modal-hint">${tHtml("暂未提取到带文件路径提示的代码产物。")}</div>`;

  const previewHtml = state.diffPreview
    ? `
      <div class="mg-diff-panel">
        <div class="mg-diff-head">
          <strong>${escapeHtml(state.diffPreview.relPath)}</strong>
          <span>${state.diffPreview.existsBefore ? tHtml("修改现有文件") : tHtml("新建文件")} · +${state.diffPreview.addedLines} / -${state.diffPreview.removedLines}</span>
          <button id="mg-confirm-write-btn" type="button" class="btn primary" ${state.workspaceBusy || !state.diffPreview.safeToWrite ? "disabled" : ""}>${tHtml("确认写入本地文件")}</button>
        </div>
        <div class="mg-diff-body">${renderUnifiedDiffLines(state.diffPreview.unifiedDiff)}</div>
      </div>
    `
    : "";

  return `
    <div class="mg-ws-bind-row">
      <input id="mg-ws-root-input" type="text" value="${escapeHtml(state.workspaceRootPath)}" placeholder="${tHtml("输入受控本地工作区目录绝对路径…")}" ${state.workspaceBusy ? "disabled" : ""} />
      <button id="mg-ws-scan-btn" type="button" class="btn primary" ${state.workspaceBusy ? "disabled" : ""}>${state.workspaceBusy ? tHtml("扫描中…") : tHtml("绑定并扫描")}</button>
    </div>
    ${state.workspaceScanSummary ? `<pre class="mg-ws-summary">${escapeHtml(state.workspaceScanSummary)}</pre>` : ""}
    <div class="mg-section-title">${tHtml("可回写产物列表 ({0})", state.artifacts.length)}</div>
    <div class="mg-artifact-list">${artifactsHtml}</div>
    ${previewHtml}
  `;
}

function renderApprovalTabHtml(state: MuseGalleryModalState): string {
  const options: Array<{ mode: MuseApprovalModeOption; title: string; desc: string; warn?: boolean }> = [
    {
      mode: "manual",
      title: t("手动审批"),
      desc: t("所有 Muse 审批请求均保留弹窗，由你逐条确认。"),
    },
    {
      mode: "smartSafe",
      title: t("安全分级自动审批（推荐）"),
      desc: t("自动放行只读、浏览与信息查询等安全操作；涉及付款、删除、外发消息等动作仍需人工确认。"),
    },
    {
      mode: "approveAll",
      title: t("全部自动审批（含后台切走账号）"),
      desc: t("后台轮询全部已登录 Muse 账号（含已切走或关闭页面的账号）并自动放行所有待审批请求，请谨慎开启。"),
      warn: true,
    },
  ];

  const modeCardsHtml = options
    .map(
      (opt) => `
      <label class="mg-approval-card ${state.approvalMode === opt.mode ? "is-selected" : ""} ${opt.warn ? "is-warn" : ""}">
        <input type="radio" name="mg-approval-mode" value="${opt.mode}" ${state.approvalMode === opt.mode ? "checked" : ""} />
        <div>
          <strong>${escapeHtml(opt.title)}</strong>
          <p>${escapeHtml(opt.desc)}</p>
        </div>
      </label>
    `
    )
    .join("");

  const logsHtml =
    state.approvalLogs.length > 0
      ? state.approvalLogs
          .map(
            (entry) => `
            <div class="mg-log-row">
              <span class="mg-log-time">${escapeHtml(formatLogTime(entry.timestampMs))}</span>
              <strong class="mg-log-acc">${escapeHtml(entry.accountLabel)}</strong>
              <span class="mg-log-summary">${escapeHtml(entry.actionSummary)}</span>
              <span class="wx-brand-tag">${escapeHtml(entry.decision)}</span>
              <span class="mg-log-mode">${escapeHtml(approvalModeLabel(entry.mode))} · ${entry.autoApproved ? tHtml("自动") : tHtml("手动")}</span>
            </div>
          `
          )
          .join("")
      : `<div class="modal-hint">${tHtml("暂无审批审计日志。")}</div>`;

  return `
    <div class="mg-approval-modes" role="radiogroup" aria-label="${tHtml("Muse 审批模式")}">
      ${modeCardsHtml}
    </div>
    <div class="mg-log-header">
      <div class="mg-section-title">${tHtml("最近审批日志 ({0})", state.approvalLogs.length)}</div>
      <button id="mg-refresh-logs-btn" type="button" class="mini-btn">${tHtml("刷新日志")}</button>
    </div>
    <div class="mg-log-timeline">${logsHtml}</div>
  `;
}

export function renderMuseGalleryModalHtml(
  state: MuseGalleryModalState,
  snapshot: ManagerSnapshot,
  overlayClass = "modal-overlay"
): string {
  const tabBody =
    state.activeTab === "workspace"
      ? renderWorkspaceTabHtml(state)
      : state.activeTab === "approval"
        ? renderApprovalTabHtml(state)
        : renderGalleryTabHtml(state, snapshot);

  return `
    <div class="${escapeHtml(overlayClass)}" role="dialog" aria-modal="true" aria-label="${tHtml("Muse 增强工作台")}">
      <div class="modal-card muse-gallery-modal">
        <div class="modal-header">
          <h3>${tHtml("Muse 增强工作台")}</h3>
          <button id="mg-close-btn" class="mini-btn" type="button" aria-label="${tHtml("关闭")}">${tHtml("关闭")}</button>
        </div>

        <nav class="mg-tabs" role="tablist">
          <button type="button" role="tab" aria-selected="${state.activeTab === "gallery"}" class="mini-btn ${state.activeTab === "gallery" ? "primary active" : ""}" data-mg-tab="gallery">${tHtml("统一画廊")}</button>
          <button type="button" role="tab" aria-selected="${state.activeTab === "workspace"}" class="mini-btn ${state.activeTab === "workspace" ? "primary active" : ""}" data-mg-tab="workspace">${tHtml("本地工作区")}</button>
          <button type="button" role="tab" aria-selected="${state.activeTab === "approval"}" class="mini-btn ${state.activeTab === "approval" ? "primary active" : ""}" data-mg-tab="approval">${tHtml("审批策略与日志")}</button>
        </nav>

        <div class="mg-tab-content">
          ${tabBody}
        </div>

        ${state.notice ? `<div class="modal-hint ok-hint">${escapeHtml(tBackend(state.notice))}</div>` : ""}
        ${state.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}
      </div>
    </div>
  `;
}

export function bindMuseGalleryModalEvents(
  container: HTMLElement,
  state: MuseGalleryModalState,
  callbacks: MuseGalleryModalCallbacks
): void {
  container.querySelectorAll<HTMLButtonElement>("[data-mg-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const tab = btn.dataset.mgTab as MuseGalleryTab;
      if (tab === "gallery" || tab === "workspace" || tab === "approval") {
        state.activeTab = tab;
        state.error = null;
        callbacks.onStateChange();
      }
    });
  });

  // Gallery events
  container.querySelector<HTMLInputElement>("#mg-draw-prompt-input")?.addEventListener("input", (ev) => {
    state.multiDrawPrompt = (ev.currentTarget as HTMLInputElement).value;
  });

  container.querySelectorAll<HTMLInputElement>("[data-mg-draw-uuid]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const uuid = cb.dataset.mgDrawUuid;
      if (!uuid) return;
      const set = new Set(state.multiDrawAccountUuids);
      if (cb.checked) set.add(uuid);
      else set.delete(uuid);
      state.multiDrawAccountUuids = Array.from(set);
      callbacks.onStateChange();
    });
  });

  container.querySelector("#mg-draw-submit-btn")?.addEventListener("click", () => {
    const prompt = state.multiDrawPrompt.trim();
    if (!prompt) {
      state.error = t("请输入并行抽卡提示词");
      callbacks.onStateChange();
      return;
    }
    if (state.multiDrawAccountUuids.length === 0) {
      state.error = t("请至少勾选一个 Muse 账号");
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    void callbacks.onParallelDraw(prompt, [...state.multiDrawAccountUuids]);
  });

  container.querySelector<HTMLSelectElement>("#mg-filter-account-select")?.addEventListener("change", (ev) => {
    state.filterAccountUuid = (ev.currentTarget as HTMLSelectElement).value;
    callbacks.onStateChange();
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mg-kind]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const kind = btn.dataset.mgKind as MuseGalleryKind;
      if (kind === "all" || kind === "image" || kind === "svg" || kind === "html") {
        state.filterKind = kind;
        callbacks.onStateChange();
      }
    });
  });

  container.querySelector<HTMLInputElement>("#mg-filter-query-input")?.addEventListener("input", (ev) => {
    state.filterQuery = (ev.currentTarget as HTMLInputElement).value;
    callbacks.onStateChange();
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mg-copy-prompt]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const prompt = btn.dataset.mgCopyPrompt ?? "";
      if (prompt) void callbacks.onCopyPrompt?.(prompt);
    });
  });

  // Workspace Bridge events
  container.querySelector<HTMLInputElement>("#mg-ws-root-input")?.addEventListener("input", (ev) => {
    state.workspaceRootPath = (ev.currentTarget as HTMLInputElement).value;
  });

  container.querySelector("#mg-ws-scan-btn")?.addEventListener("click", () => {
    const root = state.workspaceRootPath.trim();
    if (!root) {
      state.error = t("请输入本地工作区目录路径");
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    void callbacks.onScanWorkspace(root);
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mg-preview-artifact]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const rel = btn.dataset.mgPreviewArtifact;
      const art = state.artifacts.find((a) => a.relPath === rel);
      const root = state.workspaceRootPath.trim();
      if (!art || !root) return;
      state.selectedArtifactPath = art.relPath;
      state.error = null;
      void callbacks.onPreviewArtifactDiff(root, art);
    });
  });

  container.querySelector("#mg-confirm-write-btn")?.addEventListener("click", () => {
    const root = state.workspaceRootPath.trim();
    const art = state.artifacts.find((a) => a.relPath === state.selectedArtifactPath);
    if (!root || !art) return;
    state.error = null;
    void callbacks.onConfirmWriteArtifact(root, art);
  });

  // Approval Engine events
  container.querySelectorAll<HTMLInputElement>('input[name="mg-approval-mode"]').forEach((radio) => {
    radio.addEventListener("change", () => {
      const val = radio.value as MuseApprovalModeOption;
      if (val === "manual" || val === "smartSafe" || val === "approveAll") {
        state.approvalMode = val;
        state.error = null;
        void callbacks.onChangeApprovalMode(val);
        callbacks.onStateChange();
      }
    });
  });

  container.querySelector("#mg-refresh-logs-btn")?.addEventListener("click", () => {
    void callbacks.onRefreshApprovalLogs?.();
  });

  container.querySelector("#mg-close-btn")?.addEventListener("click", () => {
    callbacks.onClose();
  });
}
