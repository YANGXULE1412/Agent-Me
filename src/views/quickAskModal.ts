import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ensureLocaleLoaded,
  escapeHtml,
  getLanguage,
  LANGUAGE_STORAGE_KEY,
  setLanguage,
  t,
  tBackend,
  tHtml,
  type AppLanguage,
} from "../i18n";
import type {
  AccountKey,
  AccountRecord,
  ChatStreamDeltaEvent,
  ManagerSnapshot,
  PromptTemplate,
  ProviderId,
} from "../types";
import {
  findAccountPageError,
  localizeProviderShortName,
  sameAccountKey,
  sidebarAccountName,
} from "../utils/accountHelpers";
import { renderMessageTextWithMentions } from "../utils/markdown";
import { compareAccountAvailability, resolveAccountPresence } from "../utils/quota";

export interface QuickAskState {
  promptDraft: string;
  selectedRemarkTag: string | null;
  selectedTargetKey: AccountKey | null;
  sending: boolean;
  clipboardBusy?: boolean;
  streamingReply: string;
  error: string | null;
  lastTarget: AccountKey | null;
  slashActiveIdx: number;
}

export interface QuickAskCallbacks {
  onSend: (prompt: string, target: AccountKey) => Promise<void>;
  onStop?: () => Promise<void>;
  onReadClipboardAction?: (mode: "summarize" | "translate" | "raw") => Promise<void>;
  onCopy: (text: string) => Promise<void>;
  onSaveNote: (title: string, content: string, target: AccountKey | null) => Promise<void>;
  onOpenInMain: (target: AccountKey) => Promise<void>;
  onClose: () => void;
  onStateChange: () => void;
}

export interface QuickAskCandidate {
  key: AccountKey;
  label: string;
  providerShort: string;
  remark: string | null;
  quotaBadge: string;
  isExternal: boolean;
}

export function createInitialQuickAskState(): QuickAskState {
  return {
    promptDraft: "",
    selectedRemarkTag: null,
    selectedTargetKey: null,
    sending: false,
    streamingReply: "",
    error: null,
    lastTarget: null,
    slashActiveIdx: 0,
  };
}

export function collectQuickAskRemarkTags(snapshot: ManagerSnapshot): string[] {
  const enabledSet = new Set(snapshot.providers.filter((p) => p.enabled).map((p) => p.id));
  const counts = new Map<string, number>();
  for (const acc of snapshot.accounts) {
    if (!enabledSet.has(acc.providerId) || acc.authState !== "authenticated") continue;
    const tag = (acc.remark ?? "").trim();
    if (!tag) continue;
    counts.set(tag, (counts.get(tag) ?? 0) + 1);
  }
  return Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([tag]) => tag);
}

function formatCandidateQuotaBadge(acc: AccountRecord): string {
  const d = acc.quotaDetail;
  if (d) {
    if (d.planUsedPercent === null && /无限|UNLIMITED/i.test(d.planValue)) {
      return t("无限额度");
    }
    if (typeof d.planUsedPercent === "number" && Number.isFinite(d.planUsedPercent)) {
      return `${Math.max(0, Math.min(100, Math.round(100 - d.planUsedPercent)))}%`;
    }
  }
  if (typeof acc.quotaPercent === "number" && Number.isFinite(acc.quotaPercent)) {
    return `${Math.max(0, Math.min(100, Math.round(acc.quotaPercent)))}%`;
  }
  return "";
}

export function resolveQuickAskCandidates(
  snapshot: ManagerSnapshot,
  remarkTag: string | null
): QuickAskCandidate[] {
  const enabledProvs = new Map(
    snapshot.providers.filter((p) => p.enabled).map((p) => [p.id, p])
  );
  const tagFilter = (remarkTag ?? "").trim().toLowerCase();

  const healthyAccounts = snapshot.accounts
    .filter((acc) => {
      if (!enabledProvs.has(acc.providerId)) return false;
      if (acc.authState !== "authenticated") return false;
      if (acc.providerId === "momo") return false;
      if (tagFilter && (acc.remark ?? "").trim().toLowerCase() !== tagFilter) return false;
      if (findAccountPageError(snapshot, acc)) return false;
      return resolveAccountPresence(snapshot, acc).state !== "limited";
    })
    .sort((a, b) => compareAccountAvailability(a, b, snapshot));

  const out: QuickAskCandidate[] = healthyAccounts.map((acc) => {
    const prov = enabledProvs.get(acc.providerId);
    return {
      key: { providerId: acc.providerId, uuid: acc.uuid },
      label: sidebarAccountName(acc),
      providerShort: localizeProviderShortName(prov) || acc.providerId,
      remark: acc.remark?.trim() || null,
      quotaBadge: formatCandidateQuotaBadge(acc),
      isExternal: false,
    };
  });

  if (!tagFilter) {
    for (const ext of snapshot.externalAgents ?? []) {
      const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
      out.push({
        key: { providerId: pid, uuid: ext.id },
        label: ext.name,
        providerShort: pid.toUpperCase(),
        remark: null,
        quotaBadge: ext.kind === "openai_api" ? ext.model || "API" : "CLI",
        isExternal: true,
      });
    }
  }
  return out;
}

export function extractSlashTemplateQuery(draft: string): string | null {
  const match = /^\/([^\s]*)$/.exec(draft.trimStart());
  if (!match) return null;
  return match[1].toLowerCase();
}

export function filterQuickAskTemplates(
  templates: readonly PromptTemplate[],
  slashQuery: string
): PromptTemplate[] {
  const q = slashQuery.trim().toLowerCase();
  if (!q) return templates.slice(0, 8);
  return templates
    .filter((tpl) => {
      if (tpl.shortcut.toLowerCase().includes(q)) return true;
      if (tpl.title.toLowerCase().includes(q)) return true;
      return (tpl.tags ?? []).some((tg) => tg.toLowerCase().includes(q));
    })
    .slice(0, 8);
}

export function renderQuickAskModalHtml(
  snapshot: ManagerSnapshot,
  state: QuickAskState,
  overlayClass: string
): string {
  const remarkTags = collectQuickAskRemarkTags(snapshot);
  const candidates = resolveQuickAskCandidates(snapshot, state.selectedRemarkTag);
  const effectiveTarget =
    (state.selectedTargetKey &&
      candidates.find((c) => sameAccountKey(c.key, state.selectedTargetKey!))) ||
    candidates[0] ||
    null;

  const slashQuery = extractSlashTemplateQuery(state.promptDraft);
  const slashTemplates =
    slashQuery !== null
      ? filterQuickAskTemplates(snapshot.promptTemplates ?? [], slashQuery)
      : [];
  const safeSlashIdx =
    slashTemplates.length > 0
      ? Math.max(0, Math.min(slashTemplates.length - 1, state.slashActiveIdx))
      : 0;

  const replyHtml = state.streamingReply.trim()
    ? renderMessageTextWithMentions(state.streamingReply, [], false)
    : "";
  const openTargetKey = state.lastTarget ?? effectiveTarget?.key ?? null;

  return `
    <div class="${overlayClass} quick-ask-overlay" role="dialog" aria-modal="true" aria-labelledby="quick-ask-title">
      <div class="modal-card quick-ask-modal">
        <div class="quick-ask-header">
          <div class="quick-ask-title-row">
            <span id="quick-ask-title" class="quick-ask-title">${tHtml("全局快问")}</span>
            ${
              effectiveTarget
                ? `<span class="quick-ask-auto-pill">${escapeHtml(
                    t(
                      state.selectedTargetKey ? "已选：{0}" : "自动优选：{0}",
                      `${effectiveTarget.label} · ${effectiveTarget.providerShort}${effectiveTarget.quotaBadge ? ` (${effectiveTarget.quotaBadge})` : ""}`
                    )
                  )}</span>`
                : `<span class="quick-ask-auto-pill is-warn">${tHtml("暂无可用在线账号")}</span>`
            }
          </div>
          <button id="quick-ask-close-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">×</button>
        </div>

        ${
          remarkTags.length > 0
            ? `
          <div class="quick-ask-tag-bar" role="tablist" aria-label="${tHtml("按备注标签路由")}">
            <button class="wx-remark-filter-pill ${state.selectedRemarkTag === null ? "active" : ""}" data-qa-tag="" type="button">#${tHtml("自动路由")}</button>
            ${remarkTags
              .map(
                (tag) =>
                  `<button class="wx-remark-filter-pill ${state.selectedRemarkTag === tag ? "active" : ""}" data-qa-tag="${escapeHtml(tag)}" type="button">#${escapeHtml(tag)}</button>`
              )
              .join("")}
          </div>
        `
            : ""
        }

        <div class="quick-ask-route-row">
          <select id="quick-ask-target-select" class="modal-input" aria-label="${tHtml("选择回答账号")}" ${state.sending ? "disabled" : ""}>
            <option value="">${
              candidates[0]
                ? escapeHtml(
                    t(
                      "自动优选最健康账号（{0}）",
                      `${candidates[0].label} · ${candidates[0].providerShort}`
                    )
                  )
                : tHtml("自动优选最健康账号")
            }</option>
            ${candidates
              .map((c) => {
                const val = `${c.key.providerId}::${c.key.uuid}`;
                const selected = Boolean(
                  state.selectedTargetKey && sameAccountKey(state.selectedTargetKey, c.key)
                );
                return `<option value="${escapeHtml(val)}" ${selected ? "selected" : ""}>${escapeHtml(
                  `${c.label} · ${c.providerShort}${c.remark ? ` #${c.remark}` : ""}${c.quotaBadge ? ` (${c.quotaBadge})` : ""}`
                )}</option>`;
              })
              .join("")}
          </select>
          <div class="quick-ask-clip-ops">
            <button id="quick-ask-clip-summarize-btn" class="mini-btn" type="button" ${state.sending || state.clipboardBusy ? "disabled" : ""} title="${tHtml("读取系统剪贴板内容并一键生成摘要")}">${tHtml("剪贴板总结")}</button>
            <button id="quick-ask-clip-translate-btn" class="mini-btn" type="button" ${state.sending || state.clipboardBusy ? "disabled" : ""} title="${tHtml("读取系统剪贴板内容并一键翻译")}">${tHtml("剪贴板翻译")}</button>
          </div>
        </div>

        <div class="quick-ask-input-wrap">
          <textarea
            id="quick-ask-input"
            class="modal-textarea quick-ask-textarea"
            rows="3"
            maxlength="20000"
            placeholder="${tHtml("输入问题立即提问（键入 / 调出提示词模板，Enter 发送，Shift+Enter 换行，Esc 关闭）…")}"
            ${state.sending ? "disabled" : ""}
          >${escapeHtml(state.promptDraft)}</textarea>
          ${
            slashTemplates.length > 0
              ? `
            <div id="quick-ask-slash-menu" class="quick-ask-slash-menu" role="listbox">
              ${slashTemplates
                .map(
                  (tpl, idx) => `
                  <button type="button" class="quick-ask-slash-item ${idx === safeSlashIdx ? "active" : ""}" data-qa-tpl-idx="${idx}">
                    <code>/${escapeHtml(tpl.shortcut)}</code>
                    <span class="quick-ask-slash-title">${escapeHtml(tpl.title)}</span>
                    ${(tpl.tags ?? []).slice(0, 2).map((tg) => `<span class="tpl-tag-pill">#${escapeHtml(tg)}</span>`).join("")}
                  </button>
                `
                )
                .join("")}
            </div>
          `
              : ""
          }
        </div>

        ${state.error ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}

        ${
          state.sending || replyHtml
            ? `
          <div class="quick-ask-reply-box">
            ${
              replyHtml
                ? `<div class="group-msg-text md-rendered">${replyHtml}</div>`
                : `<div class="group-msg-pending">${tHtml("正在思考并流式返回结果…")}</div>`
            }
          </div>
        `
            : ""
        }

        <div class="quick-ask-footer">
          <div class="quick-ask-footer-ops">
            ${
              state.streamingReply.trim()
                ? `
              <button id="quick-ask-copy-btn" class="mini-btn" type="button">${tHtml("复制")}</button>
              <button id="quick-ask-save-note-btn" class="mini-btn" type="button">${tHtml("存为笔记")}</button>
            `
                : ""
            }
            ${
              openTargetKey
                ? `<button id="quick-ask-open-main-btn" class="mini-btn" type="button">${tHtml("在主窗口打开")}</button>`
                : ""
            }
          </div>
          <div class="quick-ask-footer-primary">
            ${
              state.sending && callbacksReadyStopHint()
                ? `<button id="quick-ask-stop-btn" class="btn danger-outline" type="button">${tHtml("停止")}</button>`
                : `<button id="quick-ask-send-btn" class="btn primary" type="button" ${state.sending || !effectiveTarget || !state.promptDraft.trim() ? "disabled" : ""}>${state.sending ? tHtml("发送中…") : tHtml("发送")}</button>`
            }
          </div>
        </div>
      </div>
    </div>
  `;
}

function callbacksReadyStopHint(): boolean {
  return true;
}

export function bindQuickAskModalEvents(
  container: HTMLElement,
  snapshot: ManagerSnapshot,
  state: QuickAskState,
  callbacks: QuickAskCallbacks
): void {
  const input = container.querySelector<HTMLTextAreaElement>("#quick-ask-input");
  const candidates = resolveQuickAskCandidates(snapshot, state.selectedRemarkTag);
  const effectiveTarget =
    (state.selectedTargetKey &&
      candidates.find((c) => sameAccountKey(c.key, state.selectedTargetKey!))) ||
    candidates[0] ||
    null;

  const applyTemplateAt = (idx: number) => {
    const sq = extractSlashTemplateQuery(state.promptDraft);
    if (sq === null) return false;
    const list = filterQuickAskTemplates(snapshot.promptTemplates ?? [], sq);
    const tpl = list[idx];
    if (!tpl) return false;
    const persona = (tpl.personaPrompt ?? "").trim();
    state.promptDraft = persona ? `${persona}\n\n${tpl.content}` : tpl.content;
    state.slashActiveIdx = 0;
    callbacks.onStateChange();
    return true;
  };

  const triggerSend = () => {
    const text = state.promptDraft.trim();
    if (!text || state.sending || !effectiveTarget) return;
    state.lastTarget = effectiveTarget.key;
    void callbacks.onSend(text, effectiveTarget.key);
  };

  input?.addEventListener("input", () => {
    const prevSlash = extractSlashTemplateQuery(state.promptDraft) !== null;
    state.promptDraft = input.value;
    const nextSlash = extractSlashTemplateQuery(state.promptDraft) !== null;
    state.slashActiveIdx = 0;
    const sendBtn = container.querySelector<HTMLButtonElement>("#quick-ask-send-btn");
    if (sendBtn) sendBtn.disabled = state.sending || !effectiveTarget || !state.promptDraft.trim();
    if (prevSlash || nextSlash) {
      callbacks.onStateChange();
    }
  });

  input?.addEventListener("keydown", (ev) => {
    const sq = extractSlashTemplateQuery(state.promptDraft);
    const list = sq !== null ? filterQuickAskTemplates(snapshot.promptTemplates ?? [], sq) : [];
    if (list.length > 0) {
      if (ev.key === "ArrowDown") {
        ev.preventDefault();
        state.slashActiveIdx = (state.slashActiveIdx + 1) % list.length;
        callbacks.onStateChange();
        return;
      }
      if (ev.key === "ArrowUp") {
        ev.preventDefault();
        state.slashActiveIdx = (state.slashActiveIdx - 1 + list.length) % list.length;
        callbacks.onStateChange();
        return;
      }
      if ((ev.key === "Enter" && !ev.isComposing) || ev.key === "Tab") {
        ev.preventDefault();
        applyTemplateAt(state.slashActiveIdx);
        return;
      }
    }
    if (ev.key === "Escape") {
      ev.preventDefault();
      callbacks.onClose();
      return;
    }
    if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing) {
      ev.preventDefault();
      triggerSend();
    }
  });

  container.querySelectorAll<HTMLButtonElement>("[data-qa-tpl-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const idx = Number(btn.dataset.qaTplIdx ?? "-1");
      if (idx >= 0) applyTemplateAt(idx);
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-qa-tag]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const tag = (btn.dataset.qaTag ?? "").trim();
      state.selectedRemarkTag = tag || null;
      state.selectedTargetKey = null;
      callbacks.onStateChange();
    });
  });

  container.querySelector<HTMLSelectElement>("#quick-ask-target-select")?.addEventListener("change", (ev) => {
    const val = (ev.currentTarget as HTMLSelectElement).value;
    if (!val) {
      state.selectedTargetKey = null;
    } else {
      const sep = val.indexOf("::");
      if (sep > 0) {
        state.selectedTargetKey = {
          providerId: val.slice(0, sep),
          uuid: val.slice(sep + 2),
        };
      }
    }
    callbacks.onStateChange();
  });

  container.querySelector("#quick-ask-send-btn")?.addEventListener("click", triggerSend);
  container.querySelector("#quick-ask-clip-summarize-btn")?.addEventListener("click", () => {
    if (callbacks.onReadClipboardAction) void callbacks.onReadClipboardAction("summarize");
  });
  container.querySelector("#quick-ask-clip-translate-btn")?.addEventListener("click", () => {
    if (callbacks.onReadClipboardAction) void callbacks.onReadClipboardAction("translate");
  });
  container.querySelector("#quick-ask-stop-btn")?.addEventListener("click", () => {
    if (callbacks.onStop) void callbacks.onStop();
  });
  container.querySelector("#quick-ask-copy-btn")?.addEventListener("click", () => {
    if (state.streamingReply.trim()) void callbacks.onCopy(state.streamingReply.trim());
  });
  container.querySelector("#quick-ask-save-note-btn")?.addEventListener("click", () => {
    const content = state.streamingReply.trim();
    if (!content) return;
    const title = state.promptDraft.trim().split(/\r?\n/)[0].slice(0, 40) || t("全局快问摘录");
    void callbacks.onSaveNote(title, content, state.lastTarget ?? effectiveTarget?.key ?? null);
  });
  container.querySelector("#quick-ask-open-main-btn")?.addEventListener("click", () => {
    const target = state.lastTarget ?? effectiveTarget?.key;
    if (target) void callbacks.onOpenInMain(target);
  });
  container.querySelector("#quick-ask-close-btn")?.addEventListener("click", () => {
    callbacks.onClose();
  });
}

export async function mountQuickAskHost(root: HTMLElement): Promise<void> {
  await ensureLocaleLoaded(getLanguage());
  document.documentElement.classList.add("quick-ask-standalone");
  document.body.classList.add("quick-ask-standalone");

  const params = new URLSearchParams(window.location.search);
  let snapshot = await invoke<ManagerSnapshot>("get_manager_state");
  const qaState = createInitialQuickAskState();
  const initialPrompt = params.get("prompt");
  if (initialPrompt) qaState.promptDraft = initialPrompt;
  let activeMsgId = "";

  const closeWindow = () => {
    try {
      void getCurrentWindow().close();
    } catch {
      window.close();
    }
  };

  const resolveSmartTarget = async (): Promise<AccountKey | null> => {
    if (qaState.selectedTargetKey) return qaState.selectedTargetKey;
    if (qaState.selectedRemarkTag) {
      try {
        const routed = await invoke<AccountKey | null>("route_account_by_tag", {
          tag: qaState.selectedRemarkTag,
          providerId: null,
        });
        if (routed) return routed;
      } catch {
      }
    }
    return resolveQuickAskCandidates(snapshot, qaState.selectedRemarkTag)[0]?.key ?? null;
  };

  const callbacks: QuickAskCallbacks = {
    onSend: async (prompt, fallbackTarget) => {
      const target = (await resolveSmartTarget()) ?? fallbackTarget;
      qaState.sending = true;
      qaState.error = null;
      qaState.streamingReply = "";
      qaState.lastTarget = target;
      activeMsgId = "";
      paint();
      try {
        const nextSnap = await invoke<ManagerSnapshot>("send_direct_message", {
          providerId: target.providerId,
          uuid: target.uuid,
          content: prompt,
          attachments: [],
        });
        snapshot = nextSnap;
        const chat = (nextSnap.cueDirectChats ?? []).find(
          (c) => (c.providerId ?? "cue") === target.providerId && c.accountUuid === target.uuid
        );
        const lastAssistant = [...(chat?.messages ?? [])].reverse().find((m) => m.role === "assistant");
        if (lastAssistant) {
          activeMsgId = lastAssistant.id;
          if (lastAssistant.content?.trim()) qaState.streamingReply = lastAssistant.content;
          if (lastAssistant.status === "done" || lastAssistant.status === "error") {
            qaState.sending = false;
            if (lastAssistant.error) qaState.error = lastAssistant.error;
          }
        }
      } catch (err) {
        qaState.error = String(err);
        qaState.sending = false;
      }
      paint();
    },
    onStop: async () => {
      const target = qaState.lastTarget;
      if (!target || !activeMsgId) {
        qaState.sending = false;
        paint();
        return;
      }
      try {
        await invoke("cancel_direct_message", {
          providerId: target.providerId,
          uuid: target.uuid,
          messageId: activeMsgId,
        });
      } catch {
      }
      qaState.sending = false;
      paint();
    },
    onReadClipboardAction: async (mode) => {
      qaState.clipboardBusy = true;
      qaState.error = null;
      paint();
      try {
        const clip = (await invoke<string>("read_local_clipboard_text")).trim();
        if (!clip) {
          qaState.error = t("剪贴板为空，请先复制文本后再试");
        } else if (mode === "summarize") {
          qaState.promptDraft = `${t("请简洁总结以下内容的核心要点：")}\n\n${clip.slice(0, 8000)}`;
        } else if (mode === "translate") {
          qaState.promptDraft = `${t("请将以下内容自然流畅地翻译为中文（若原文为中文则译为英文）：")}\n\n${clip.slice(0, 8000)}`;
        } else {
          qaState.promptDraft = clip.slice(0, 8000);
        }
      } catch (err) {
        qaState.error = String(err);
      } finally {
        qaState.clipboardBusy = false;
        paint();
        root.querySelector<HTMLTextAreaElement>("#quick-ask-input")?.focus();
      }
    },
    onCopy: async (text) => {
      try {
        await navigator.clipboard?.writeText(text);
      } catch {
      }
    },
    onSaveNote: async (title, content, target) => {
      try {
        snapshot = await invoke<ManagerSnapshot>("upsert_note", {
          id: null,
          title,
          content,
          tags: ["quick-ask"],
          pinned: false,
          sourceLabel: target ? `${target.providerId}` : "Quick Ask",
        });
      } catch (err) {
        qaState.error = String(err);
        paint();
      }
    },
    onOpenInMain: async (target) => {
      try {
        await invoke("switch_account", { providerId: target.providerId, uuid: target.uuid });
        await invoke("window_control", { action: "show" });
      } catch {
      }
      closeWindow();
    },
    onClose: closeWindow,
    onStateChange: () => paint(),
  };

  const paint = () => {
    root.innerHTML = renderQuickAskModalHtml(snapshot, qaState, "quick-ask-host-wrap");
    bindQuickAskModalEvents(root, snapshot, qaState, callbacks);
  };

  await listen<ChatStreamDeltaEvent>("chat-stream-delta", (ev) => {
    const p = ev.payload;
    if (
      p.kind === "direct" &&
      qaState.lastTarget &&
      p.providerId === qaState.lastTarget.providerId &&
      p.accountUuid === qaState.lastTarget.uuid
    ) {
      activeMsgId = p.msgId;
      qaState.streamingReply = p.content;
      const box = root.querySelector<HTMLElement>(".quick-ask-reply-box .group-msg-text");
      if (box) {
        box.innerHTML = renderMessageTextWithMentions(p.content, [], false);
      } else {
        paint();
      }
    }
  });

  await listen<ManagerSnapshot>("manager-state-changed", (ev) => {
    if (!ev.payload || !Array.isArray(ev.payload.accounts)) return;
    snapshot = ev.payload;
    if (qaState.lastTarget) {
      const chat = (snapshot.cueDirectChats ?? []).find(
        (c) =>
          (c.providerId ?? "cue") === qaState.lastTarget!.providerId &&
          c.accountUuid === qaState.lastTarget!.uuid
      );
      const msg = activeMsgId
        ? chat?.messages.find((m) => m.id === activeMsgId)
        : [...(chat?.messages ?? [])].reverse().find((m) => m.role === "assistant");
      if (msg) {
        if (msg.content?.trim()) qaState.streamingReply = msg.content;
        if (msg.status === "done" || msg.status === "error") {
          qaState.sending = false;
          if (msg.error) qaState.error = msg.error;
        }
      }
    }
    paint();
  });

  await listen<{ initialPrompt?: string | null; autoReadClipboard?: boolean }>(
    "quick-ask-prefill",
    (ev) => {
      if (ev.payload?.initialPrompt) {
        qaState.promptDraft = ev.payload.initialPrompt;
        paint();
      } else if (ev.payload?.autoReadClipboard && callbacks.onReadClipboardAction) {
        void callbacks.onReadClipboardAction("summarize");
      }
    }
  );

  window.addEventListener("storage", (ev) => {
    if (ev.key !== LANGUAGE_STORAGE_KEY) return;
    const next: AppLanguage = ev.newValue === "en" ? "en" : "zh-CN";
    if (next === getLanguage()) return;
    void ensureLocaleLoaded(next)
      .then(() => {
        setLanguage(next);
        paint();
      })
      .catch(() => {});
  });

  paint();
  if (params.get("clip") === "1" && callbacks.onReadClipboardAction) {
    void callbacks.onReadClipboardAction("summarize");
  } else {
    root.querySelector<HTMLTextAreaElement>("#quick-ask-input")?.focus();
  }
}
