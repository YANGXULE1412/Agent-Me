import { escapeHtml, t, tBackend, tHtml } from "../i18n";

export type BrowserHudPhase = "idle" | "running" | "paused_takeover" | "error";
export type BrowserHudInputParity = "cdp" | "dom_fallback" | "unknown";

export interface BrowserHudDiagnostic {
  kind?: string;
  userMessage: string;
  suggestion?: string | null;
  proxySwitchedTo?: string | null;
}

export interface BrowserHudStepEntry {
  timestampMs?: number;
  text: string;
  isTrusted?: boolean;
  ok?: boolean;
}

export interface BrowserHudState {
  accountUuid: string;
  accountLabel?: string;
  phase: BrowserHudPhase;
  stepText: string;
  inputParity?: BrowserHudInputParity;
  isTrusted?: boolean;
  diagnostic?: BrowserHudDiagnostic | null;
  recentSteps: ReadonlyArray<string | BrowserHudStepEntry>;
  traceOpen: boolean;
  busy?: boolean;
}

export interface BrowserHudCallbacks {
  onPause: (accountUuid: string) => Promise<void> | void;
  onResume: (accountUuid: string) => Promise<void> | void;
  onOpenExternalChrome: (accountUuid: string) => Promise<void> | void;
  onToggleTrace: (nextOpen: boolean) => void;
}

function formatHudStepTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

function phaseMeta(phase: BrowserHudPhase): { cls: string; label: string } {
  switch (phase) {
    case "running":
      return { cls: "is-running", label: t("Muse 操作中") };
    case "paused_takeover":
      return { cls: "is-paused", label: t("人工接管中") };
    case "error":
      return { cls: "is-error", label: t("连接异常") };
    default:
      return { cls: "is-idle", label: t("空闲待命") };
  }
}

function parityBadgeHtml(
  parity: BrowserHudInputParity | undefined,
  isTrusted: boolean | undefined
): string {
  if (parity === "cdp" || isTrusted === true) {
    return `<span class="browser-hud-parity is-cdp" title="${tHtml("内核级可信输入 (isTrusted: true)")}">${tHtml("原生 CDP")}</span>`;
  }
  if (parity === "dom_fallback") {
    return `<span class="browser-hud-parity is-dom" title="${tHtml("DOM 脚本回退模式")}">${tHtml("DOM 回退")}</span>`;
  }
  return "";
}

function normalizeStepEntry(item: string | BrowserHudStepEntry): BrowserHudStepEntry {
  if (typeof item === "string") {
    return { text: item };
  }
  return item;
}

export function renderBrowserHudHtml(state: BrowserHudState): string {
  const meta = phaseMeta(state.phase);
  const busy = Boolean(state.busy);
  const safeUuid = escapeHtml(state.accountUuid);
  const stepDisplay = state.stepText.trim()
    ? tBackend(state.stepText.trim())
    : state.phase === "paused_takeover"
      ? t("已暂停 Muse 自动操作，完成后点击「交还 Muse 继续」将重新截图核验")
      : state.phase === "idle"
        ? t("等待 Muse 发起浏览或交互步骤")
        : t("正在与页面同步状态…");

  const diag = state.diagnostic;
  const diagText = diag?.userMessage?.trim()
    ? [
        tBackend(diag.userMessage.trim()),
        diag.proxySwitchedTo?.trim()
          ? t("已切节点：{0}", diag.proxySwitchedTo.trim())
          : "",
      ]
        .filter(Boolean)
        .join(" · ")
    : "";
  const diagTitle = [diagText, diag?.suggestion ? tBackend(diag.suggestion) : ""]
    .filter(Boolean)
    .join("\n");

  const boundedSteps = state.recentSteps.slice(-30).map(normalizeStepEntry);
  const isPaused = state.phase === "paused_takeover";

  const traceDrawerHtml = state.traceOpen
    ? `
      <div class="browser-hud-trace-drawer" role="region" aria-label="${tHtml("脱敏动作轨迹")}">
        ${
          boundedSteps.length === 0
            ? `<div class="browser-hud-trace-empty">${tHtml("暂无近期动作轨迹")}</div>`
            : `<ol class="browser-hud-trace-list">
                ${boundedSteps
                  .map((entry) => {
                    const timeHtml =
                      typeof entry.timestampMs === "number" && entry.timestampMs > 0
                        ? `<span class="browser-hud-trace-time">${escapeHtml(formatHudStepTime(entry.timestampMs))}</span>`
                        : "";
                    const trustTag =
                      entry.isTrusted === true
                        ? `<span class="browser-hud-trace-chip is-cdp">CDP</span>`
                        : entry.isTrusted === false
                          ? `<span class="browser-hud-trace-chip is-dom">DOM</span>`
                          : "";
                    const statusCls =
                      entry.ok === false ? "is-err" : entry.ok === true ? "is-ok" : "";
                    return `
                      <li class="browser-hud-trace-item ${statusCls}">
                        ${timeHtml}
                        ${trustTag}
                        <span class="browser-hud-trace-text">${escapeHtml(tBackend(entry.text))}</span>
                      </li>
                    `;
                  })
                  .join("")}
              </ol>`
        }
      </div>
    `
    : "";

  return `
    <div class="browser-hud-bar ${meta.cls}" data-browser-hud-account="${safeUuid}" role="status" aria-live="polite">
      <div class="browser-hud-top">
        <div class="browser-hud-status-group">
          <span class="browser-hud-dot ${meta.cls}" aria-hidden="true"></span>
          <span class="browser-hud-phase">${escapeHtml(meta.label)}</span>
          ${state.accountLabel ? `<span class="browser-hud-account">${escapeHtml(state.accountLabel)}</span>` : ""}
          ${parityBadgeHtml(state.inputParity, state.isTrusted)}
          <span class="browser-hud-step" title="${escapeHtml(stepDisplay)}">${escapeHtml(stepDisplay)}</span>
        </div>
        <div class="browser-hud-actions">
          ${
            isPaused
              ? `<button type="button" class="mini-btn primary" data-hud-action="resume" data-hud-account="${safeUuid}" ${busy ? "disabled" : ""}>${tHtml("交还 Muse 继续")}</button>`
              : `<button type="button" class="mini-btn" data-hud-action="pause" data-hud-account="${safeUuid}" ${busy ? "disabled" : ""}>${tHtml("暂停 / 我来接管")}</button>`
          }
          <button type="button" class="mini-btn ${state.traceOpen ? "active" : ""}" data-hud-action="toggle-trace" aria-expanded="${state.traceOpen}">${escapeHtml(t("动作轨迹 ({0})", boundedSteps.length))}</button>
          <button type="button" class="mini-btn" data-hud-action="open-chrome" data-hud-account="${safeUuid}" ${busy ? "disabled" : ""} title="${tHtml("在独立隔离的真 Chrome 窗口中打开此账号，自动挂本号代理")}">${tHtml("独立真 Chrome 打开")}</button>
        </div>
      </div>
      ${
        diagText
          ? `<div class="browser-hud-diag-pill" title="${escapeHtml(diagTitle)}">
               <span>${escapeHtml(diagText)}</span>
               ${diag?.suggestion ? `<span class="browser-hud-diag-hint">${escapeHtml(tBackend(diag.suggestion))}</span>` : ""}
             </div>`
          : ""
      }
      ${traceDrawerHtml}
    </div>
  `;
}

export function bindBrowserHudEvents(
  container: HTMLElement,
  state: BrowserHudState,
  callbacks: BrowserHudCallbacks
): void {
  container.querySelectorAll<HTMLButtonElement>("[data-hud-action]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const action = btn.dataset.hudAction;
      const uuid = btn.dataset.hudAccount || state.accountUuid;
      if (action === "pause") {
        void callbacks.onPause(uuid);
      } else if (action === "resume") {
        void callbacks.onResume(uuid);
      } else if (action === "open-chrome") {
        void callbacks.onOpenExternalChrome(uuid);
      } else if (action === "toggle-trace") {
        callbacks.onToggleTrace(!state.traceOpen);
      }
    });
  });
}
