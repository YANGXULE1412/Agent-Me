import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { AccountKey, AccountRecord, ManagerSnapshot } from "../types";

export type ArenaLayout = 2 | 3 | 4;
export type ArenaPaneStatus = "idle" | "sending" | "done" | "error";

export interface ArenaPaneState {
  index: number;
  accountKey: AccountKey | null;
  status: ArenaPaneStatus;
  lastReply: string;
  error: string | null;
  updatedAtMs: number | null;
}

export interface ArenaViewState {
  layout: ArenaLayout;
  panes: ArenaPaneState[];
  promptDraft: string;
  useKnowledgeBase: boolean;
  broadcasting: boolean;
  slashHintVisible: boolean;
  error: string | null;
}

export interface ArenaViewCallbacks {
  onLayoutChange: (layout: ArenaLayout) => void;
  onSelectAccount: (paneIndex: number, key: AccountKey | null) => void;
  onBroadcast: (
    prompt: string,
    targets: Array<{ paneIndex: number; key: AccountKey }>,
    options: { useKnowledgeBase: boolean }
  ) => Promise<void>;
  onRetryPane?: (paneIndex: number, key: AccountKey, prompt: string) => Promise<void>;
  onClearPane?: (paneIndex: number) => void;
  onToggleKnowledgeBase?: (enabled: boolean) => void;
  onOpenSlashTemplates?: () => void;
  onClose?: () => void;
  onStateChange: () => void;
}

export function accountKeyToToken(key: AccountKey | null): string {
  return key ? `${key.providerId}::${key.uuid}` : "";
}

export function tokenToAccountKey(token: string): AccountKey | null {
  const sep = token.indexOf("::");
  if (sep <= 0 || sep + 2 >= token.length) return null;
  return {
    providerId: token.slice(0, sep),
    uuid: token.slice(sep + 2),
  };
}

export function resolveArenaEligibleAccounts(snapshot: ManagerSnapshot): AccountRecord[] {
  const enabledProviders = new Set(
    snapshot.providers.filter((p) => p.enabled).map((p) => p.id)
  );
  return snapshot.accounts.filter(
    (acc) => enabledProviders.has(acc.providerId) && acc.authState === "authenticated"
  );
}

function formatArenaAccountLabel(snapshot: ManagerSnapshot, acc: AccountRecord): string {
  const provider = snapshot.providers.find((p) => p.id === acc.providerId);
  const provName = provider?.shortName || provider?.name || acc.providerId;
  const alias = acc.alias?.trim() || acc.accountEmail?.trim() || acc.uuid.slice(0, 8);
  const remark = acc.remark?.trim() ? ` #${acc.remark.trim()}` : "";
  return `${provName} · ${alias}${remark}`;
}

export function createArenaPanesForLayout(
  layout: ArenaLayout,
  eligible: AccountRecord[],
  existing: ArenaPaneState[] = []
): ArenaPaneState[] {
  const panes: ArenaPaneState[] = [];
  for (let i = 0; i < layout; i += 1) {
    const prev = existing[i];
    if (prev) {
      panes.push({ ...prev, index: i });
      continue;
    }
    const acc = eligible[i] ?? null;
    panes.push({
      index: i,
      accountKey: acc ? { providerId: acc.providerId, uuid: acc.uuid } : null,
      status: "idle",
      lastReply: "",
      error: null,
      updatedAtMs: null,
    });
  }
  return panes;
}

export function createInitialArenaState(
  snapshot: ManagerSnapshot,
  layout: ArenaLayout = 2
): ArenaViewState {
  const eligible = resolveArenaEligibleAccounts(snapshot);
  return {
    layout,
    panes: createArenaPanesForLayout(layout, eligible),
    promptDraft: "",
    useKnowledgeBase: false,
    broadcasting: false,
    slashHintVisible: false,
    error: null,
  };
}

function statusBadgeMeta(status: ArenaPaneStatus): { cls: string; label: string } {
  switch (status) {
    case "sending":
      return { cls: "is-sending", label: t("发送中") };
    case "done":
      return { cls: "is-done", label: t("已完成") };
    case "error":
      return { cls: "is-error", label: t("失败") };
    case "idle":
      return { cls: "is-idle", label: t("就绪") };
  }
}

export function renderArenaViewHtml(
  state: ArenaViewState,
  snapshot: ManagerSnapshot
): string {
  const eligible = resolveArenaEligibleAccounts(snapshot);
  const panes = createArenaPanesForLayout(state.layout, eligible, state.panes);
  const activeTargetCount = panes.filter((p) => p.accountKey !== null).length;

  const layoutButtons = ([2, 3, 4] as ArenaLayout[])
    .map(
      (n) => `
      <button
        type="button"
        class="mini-btn ${state.layout === n ? "primary active" : ""}"
        data-arena-layout="${n}"
        aria-pressed="${state.layout === n ? "true" : "false"}"
        ${state.broadcasting ? "disabled" : ""}
      >${n} ${tHtml("栏")}</button>`
    )
    .join("");

  const panesHtml = panes
    .map((pane) => {
      const selectedToken = accountKeyToToken(pane.accountKey);
      const badge = statusBadgeMeta(pane.status);
      const optionsHtml = [
        `<option value="">${tHtml("— 选择已登录网页账号 —")}</option>`,
        ...eligible.map((acc) => {
          const tok = accountKeyToToken({ providerId: acc.providerId, uuid: acc.uuid });
          return `<option value="${escapeHtml(tok)}" ${tok === selectedToken ? "selected" : ""}>${escapeHtml(formatArenaAccountLabel(snapshot, acc))}</option>`;
        }),
      ].join("");

      const bodyHtml =
        pane.status === "error" && pane.error
          ? `<div class="arena-pane-error" role="alert">${escapeHtml(tBackend(pane.error))}</div>`
          : pane.lastReply.trim()
            ? `<div class="arena-pane-reply">${escapeHtml(pane.lastReply)}</div>`
            : `<div class="arena-pane-empty">${
                pane.status === "sending"
                  ? tHtml("正在等待响应…")
                  : pane.accountKey
                    ? tHtml("输入统一提示词后点击广播，将在此处对比回复。")
                    : tHtml("请先为该分栏选择一个已登录账号。")
              }</div>`;

      return `
        <section class="arena-pane" data-arena-pane="${pane.index}">
          <header class="arena-pane-head">
            <span class="arena-pane-index">#${pane.index + 1}</span>
            <select
              class="arena-account-select"
              data-arena-account-select="${pane.index}"
              aria-label="${tHtml("选择分栏 {0} 的账号", pane.index + 1)}"
              ${state.broadcasting ? "disabled" : ""}
            >
              ${optionsHtml}
            </select>
            <span class="arena-status-badge ${badge.cls}" data-arena-status="${escapeHtml(pane.status)}">${escapeHtml(badge.label)}</span>
            <div class="arena-pane-ops">
              ${
                pane.status === "error" && pane.accountKey && state.promptDraft.trim()
                  ? `<button type="button" class="mini-btn" data-arena-retry-pane="${pane.index}" ${state.broadcasting ? "disabled" : ""}>${tHtml("重试")}</button>`
                  : ""
              }
              <button type="button" class="mini-btn" data-arena-clear-pane="${pane.index}" ${state.broadcasting ? "disabled" : ""}>${tHtml("清空")}</button>
            </div>
          </header>
          <div class="arena-pane-body">
            ${bodyHtml}
          </div>
        </section>
      `;
    })
    .join("");

  return `
    <div class="arena-view-root" data-arena-layout="${state.layout}">
      <header class="arena-toolbar">
        <div class="arena-toolbar-left">
          <h3 class="arena-title">${tHtml("多网页 AI 竞技场")}</h3>
          <span class="arena-meta">${tHtml("已选 {0}/{1} 个账号", activeTargetCount, state.layout)}</span>
        </div>
        <div class="arena-toolbar-right">
          <div class="arena-layout-switcher" role="group" aria-label="${tHtml("分栏布局")}">
            ${layoutButtons}
          </div>
          <button type="button" id="arena-close-btn" class="mini-btn" aria-label="${tHtml("关闭")}">${tHtml("关闭")}</button>
        </div>
      </header>

      <div class="arena-grid arena-grid-${state.layout}" style="display:grid;grid-template-columns:repeat(${state.layout === 4 ? 2 : state.layout},minmax(0,1fr));gap:10px;">
        ${panesHtml}
      </div>

      ${state.error ? `<div class="update-error-box arena-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}

      <footer class="arena-composer">
        <div class="arena-composer-hints">
          <button type="button" id="arena-slash-hint-btn" class="mini-btn" ${state.broadcasting ? "disabled" : ""}>${tHtml("/ 快捷模板")}</button>
          <label class="arena-kb-toggle">
            <input type="checkbox" id="arena-kb-checkbox" ${state.useKnowledgeBase ? "checked" : ""} ${state.broadcasting ? "disabled" : ""} />
            <span>${tHtml("@知识库 检索注入")}</span>
          </label>
          <span class="arena-hint-text">${tHtml("输入 / 呼出模板 · Ctrl/⌘ + Enter 广播")}</span>
        </div>
        <div class="arena-composer-row">
          <textarea
            id="arena-prompt-input"
            class="arena-prompt-input"
            rows="3"
            placeholder="${tHtml("输入问题，同时广播至所有已选分栏（支持 / 模板与 @知识库）…")}"
            ${state.broadcasting ? "disabled" : ""}
          >${escapeHtml(state.promptDraft)}</textarea>
          <button
            type="button"
            id="arena-broadcast-btn"
            class="btn primary"
            ${state.broadcasting || activeTargetCount === 0 ? "disabled" : ""}
          >${state.broadcasting ? tHtml("广播中…") : tHtml("广播发送 ({0})", activeTargetCount)}</button>
        </div>
      </footer>
    </div>
  `;
}

export function bindArenaViewEvents(
  container: HTMLElement,
  state: ArenaViewState,
  snapshot: ManagerSnapshot,
  callbacks: ArenaViewCallbacks
): void {
  const eligible = resolveArenaEligibleAccounts(snapshot);

  container.querySelectorAll<HTMLButtonElement>("[data-arena-layout]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const parsed = Number(btn.dataset.arenaLayout);
      if (parsed !== 2 && parsed !== 3 && parsed !== 4) return;
      state.layout = parsed;
      state.panes = createArenaPanesForLayout(parsed, eligible, state.panes);
      state.error = null;
      callbacks.onLayoutChange(parsed);
      callbacks.onStateChange();
    });
  });

  container.querySelectorAll<HTMLSelectElement>("[data-arena-account-select]").forEach((sel) => {
    sel.addEventListener("change", () => {
      const paneIndex = Number(sel.dataset.arenaAccountSelect);
      if (!Number.isInteger(paneIndex) || paneIndex < 0 || paneIndex >= state.panes.length) return;
      const key = tokenToAccountKey(sel.value);
      state.panes[paneIndex].accountKey = key;
      state.panes[paneIndex].error = null;
      callbacks.onSelectAccount(paneIndex, key);
      callbacks.onStateChange();
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-arena-clear-pane]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const paneIndex = Number(btn.dataset.arenaClearPane);
      const pane = state.panes[paneIndex];
      if (!pane) return;
      pane.status = "idle";
      pane.lastReply = "";
      pane.error = null;
      pane.updatedAtMs = Date.now();
      callbacks.onClearPane?.(paneIndex);
      callbacks.onStateChange();
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-arena-retry-pane]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const paneIndex = Number(btn.dataset.arenaRetryPane);
      const pane = state.panes[paneIndex];
      const prompt = state.promptDraft.trim();
      if (!pane || !pane.accountKey || !prompt || !callbacks.onRetryPane) return;
      pane.status = "sending";
      pane.error = null;
      callbacks.onStateChange();
      void callbacks.onRetryPane(paneIndex, pane.accountKey, prompt);
    });
  });

  const promptInput = container.querySelector<HTMLTextAreaElement>("#arena-prompt-input");
  const triggerBroadcast = () => {
    const prompt = state.promptDraft.trim();
    if (!prompt) {
      state.error = t("请输入要广播的提示词");
      callbacks.onStateChange();
      return;
    }
    const targets = state.panes
      .slice(0, state.layout)
      .filter((p): p is ArenaPaneState & { accountKey: AccountKey } => p.accountKey !== null)
      .map((p) => ({ paneIndex: p.index, key: p.accountKey }));
    if (targets.length === 0) {
      state.error = t("请至少选择一个已登录账号");
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    for (const target of targets) {
      state.panes[target.paneIndex].status = "sending";
      state.panes[target.paneIndex].error = null;
    }
    void callbacks.onBroadcast(prompt, targets, {
      useKnowledgeBase: state.useKnowledgeBase,
    });
  };

  if (promptInput) {
    promptInput.addEventListener("input", () => {
      state.promptDraft = promptInput.value;
      state.slashHintVisible = state.promptDraft.trimStart().startsWith("/");
    });
    promptInput.addEventListener("keydown", (ev) => {
      if ((ev.metaKey || ev.ctrlKey) && ev.key === "Enter") {
        ev.preventDefault();
        triggerBroadcast();
      }
    });
  }

  container.querySelector<HTMLInputElement>("#arena-kb-checkbox")?.addEventListener("change", (ev) => {
    const checked = Boolean((ev.currentTarget as HTMLInputElement).checked);
    state.useKnowledgeBase = checked;
    callbacks.onToggleKnowledgeBase?.(checked);
  });

  container.querySelector("#arena-slash-hint-btn")?.addEventListener("click", () => {
    callbacks.onOpenSlashTemplates?.();
  });

  container.querySelector("#arena-broadcast-btn")?.addEventListener("click", () => {
    triggerBroadcast();
  });

  container.querySelector("#arena-close-btn")?.addEventListener("click", () => {
    callbacks.onClose?.();
  });
}
