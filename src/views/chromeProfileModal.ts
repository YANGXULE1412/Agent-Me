import { escapeHtml, t, tBackend, tHtml } from "../i18n";

export type BrowserAutomationEngine = "managed_chrome" | "attach_local_cdp";

export interface DetectedChromeBinary {
  name: string;
  path: string;
  version?: string | null;
  kind?: "chrome" | "edge" | "brave" | "chromium" | string;
}

export interface InstalledExtensionInfo {
  id: string;
  name: string;
  version: string;
  path: string;
}

export interface ChromeActionTraceEntry {
  timestampMs: number;
  action: string;
  origin: string;
  isTrusted: boolean;
  ok: boolean;
  error?: string | null;
  durationMs?: number | null;
}

export interface ChromeProfileAccountItem {
  providerId: string;
  uuid: string;
  alias: string;
  remark?: string | null;
  proxyLabel: string;
  running?: boolean;
  debugPort?: number | null;
  authState?: string;
  museExtension?: InstalledExtensionInfo | null;
}

export interface ChromeProfileModalState {
  engine: BrowserAutomationEngine;
  detectedBinaries: DetectedChromeBinary[];
  selectedBinaryPath: string;
  customBinaryPathDraft: string;
  attachHostDraft: string;
  attachPortDraft: string;
  attachConnected?: boolean;
  attachStatusText?: string | null;
  accounts: ChromeProfileAccountItem[];
  launchingAccountKey?: string | null;
  syncingExtensionTargetKey?: string | null;
  traceEntries: ChromeActionTraceEntry[];
  traceOpen: boolean;
  saving?: boolean;
  error?: string | null;
  notice?: string | null;
}

export interface ChromeProfileModalCallbacks {
  onChangeEngine: (engine: BrowserAutomationEngine) => Promise<void> | void;
  onSelectBinary: (binaryPath: string) => Promise<void> | void;
  onSaveCustomBinary: (binaryPath: string) => Promise<void> | void;
  onAttachLocalCdp: (host: string, port: number) => Promise<void> | void;
  onLaunchAccountChrome: (providerId: string, uuid: string) => Promise<void> | void;
  onOpenExtensionInstallPage?: (providerId: string, uuid: string) => Promise<void> | void;
  onSyncExtensionFromAccount?: (
    sourceProviderId: string,
    sourceUuid: string,
    targetProviderId: string,
    targetUuid: string
  ) => Promise<void> | void;
  onCloseAccountChrome?: (providerId: string, uuid: string) => Promise<void> | void;
  onRefreshBinaries?: () => Promise<void> | void;
  onRefreshTrace?: () => Promise<void> | void;
  onClose: () => void;
  onStateChange: () => void;
}

const LOOPBACK_HOSTS = new Set(["127.0.0.1", "localhost", "::1"]);

export function createInitialChromeProfileModalState(
  accounts: ChromeProfileAccountItem[] = []
): ChromeProfileModalState {
  return {
    engine: "managed_chrome",
    detectedBinaries: [],
    selectedBinaryPath: "",
    customBinaryPathDraft: "",
    attachHostDraft: "127.0.0.1",
    attachPortDraft: "9222",
    attachConnected: false,
    attachStatusText: null,
    accounts,
    launchingAccountKey: null,
    syncingExtensionTargetKey: null,
    traceEntries: [],
    traceOpen: false,
    saving: false,
    error: null,
    notice: null,
  };
}

export function validateAttachLoopbackInput(
  rawHost: string,
  rawPort: string
): { ok: true; host: string; port: number } | { ok: false; error: string } {
  const host = rawHost.trim().toLowerCase();
  if (!LOOPBACK_HOSTS.has(host)) {
    return {
      ok: false,
      error: t("出于安全限制，调试端口仅允许连接本机回环地址（127.0.0.1 / localhost / ::1）"),
    };
  }
  const port = Number.parseInt(rawPort.trim(), 10);
  if (!Number.isInteger(port) || port < 1024 || port > 65535) {
    return {
      ok: false,
      error: t("调试端口需为 1024 ~ 65535 之间的有效整数"),
    };
  }
  return { ok: true, host, port };
}

function formatTraceTime(ms: number): string {
  if (!ms || !Number.isFinite(ms)) return "";
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function renderChromeProfileModalHtml(
  state: ChromeProfileModalState,
  overlayClass: string
): string {
  const busy = Boolean(state.saving);
  const sortedAccounts = [...state.accounts].sort((a, b) => {
    const aMuse = a.providerId === "muse" ? 0 : 1;
    const bMuse = b.providerId === "muse" ? 0 : 1;
    if (aMuse !== bMuse) return aMuse - bMuse;
    return a.alias.localeCompare(b.alias);
  });

  const installedSourceAcc =
    sortedAccounts.find((a) => Boolean(a.museExtension?.path)) ?? null;

  const engineOptions: Array<{ id: BrowserAutomationEngine; title: string; desc: string }> = [
    {
      id: "managed_chrome",
      title: t("独立真 Chrome · 官方 Muse 插件（默认）"),
      desc: t("为每个账号创建独立隔离 Profile 并自动挂本号代理。官方 Muse Chrome 扩展安装一次即可一键同步至全部账号，原生体验、零串号。"),
    },
    {
      id: "attach_local_cdp",
      title: t("直连本机 Chrome 调试端口 127.0.0.1（高级 CDP）"),
      desc: t("仅限本机回环地址，供高级用户直接接管已开启 --remote-debugging-port 的本地浏览器。"),
    },
  ];

  const binariesHtml =
    state.detectedBinaries.length === 0
      ? `<div class="modal-hint">${tHtml("尚未自动检测到本地 Chrome / Edge / Brave，可点击「重新扫描」或在下方填写可执行文件路径。")}</div>`
      : `<div class="chrome-binary-list">
          ${state.detectedBinaries
            .map((bin) => {
              const active = state.selectedBinaryPath === bin.path;
              return `
                <button type="button" class="chrome-binary-item ${active ? "active" : ""}" data-chrome-select-bin="${escapeHtml(bin.path)}" ${busy ? "disabled" : ""}>
                  <span class="chrome-binary-main">
                    <strong>${escapeHtml(bin.name)}</strong>
                    ${bin.version ? `<span class="chrome-binary-ver">${escapeHtml(bin.version)}</span>` : ""}
                  </span>
                  <span class="chrome-binary-path" title="${escapeHtml(bin.path)}">${escapeHtml(bin.path)}</span>
                </button>
              `;
            })
            .join("")}
        </div>`;

  const attachSectionHtml =
    state.engine === "attach_local_cdp"
      ? `
        <div class="skill-editor-box chrome-attach-box">
          <div class="ext-form-head">
            <span class="skill-editor-title">${tHtml("本机 Chrome 调试端口连接（仅限回环）")}</span>
            ${
              state.attachConnected
                ? `<span class="hc-overall-pill is-ok">${tHtml("已连通")}</span>`
                : ""
            }
          </div>
          <div class="sync-inline-row">
            <input id="chrome-attach-host-input" class="modal-input" maxlength="32" placeholder="127.0.0.1" value="${escapeHtml(state.attachHostDraft)}" ${busy ? "disabled" : ""} />
            <input id="chrome-attach-port-input" class="modal-input" maxlength="6" placeholder="9222" value="${escapeHtml(state.attachPortDraft)}" ${busy ? "disabled" : ""} />
            <button id="chrome-attach-connect-btn" class="btn primary" type="button" ${busy ? "disabled" : ""}>${tHtml("连接端口")}</button>
          </div>
          ${
            state.attachStatusText
              ? `<div class="modal-hint">${escapeHtml(tBackend(state.attachStatusText))}</div>`
              : `<div class="modal-hint">${tHtml("启动本地 Chrome 时附加参数：--remote-debugging-port=9222 --remote-debugging-address=127.0.0.1")}</div>`
          }
        </div>
      `
      : "";

  const accountCardsHtml =
    sortedAccounts.length === 0
      ? `<div class="modal-hint">${tHtml("暂无已添加的账号，请先在主界面添加 Muse 或其他 AI 账号。")}</div>`
      : sortedAccounts
          .map((acc) => {
            const key = `${acc.providerId}:${acc.uuid}`;
            const launching = state.launchingAccountKey === key;
            const syncingExt = state.syncingExtensionTargetKey === key;
            const remark = (acc.remark ?? "").trim();
            const extInfo = acc.museExtension ?? null;
            const canSyncFromOther = Boolean(
              installedSourceAcc &&
                !(
                  installedSourceAcc.providerId === acc.providerId &&
                  installedSourceAcc.uuid === acc.uuid
                )
            );
            const extBadgeHtml = extInfo
              ? `<span class="hc-overall-pill is-ok" title="${escapeHtml(extInfo.name)}">${escapeHtml(
                  t("已安装官方扩展 v{0}", extInfo.version || "1.0")
                )}</span>`
              : `<span class="hc-overall-pill is-warn">${tHtml("未安装")}</span>`;

            return `
              <div class="chrome-profile-card ${acc.running ? "is-running" : ""}" data-chrome-account-key="${escapeHtml(key)}">
                <div class="chrome-profile-main">
                  <div class="chrome-profile-head">
                    <span class="chrome-profile-alias">${escapeHtml(acc.alias)}</span>
                    <span class="wx-brand-tag">${escapeHtml(acc.providerId)}</span>
                    ${remark ? `<span class="wx-remark-badge">${escapeHtml(remark)}</span>` : ""}
                    ${extBadgeHtml}
                    ${
                      acc.running
                        ? `<span class="hc-overall-pill is-ok">${escapeHtml(
                            acc.debugPort ? t("运行中 :{0}", acc.debugPort) : t("运行中")
                          )}</span>`
                        : ""
                    }
                  </div>
                  <div class="chrome-profile-proxy">${escapeHtml(t("当前线路：{0}", acc.proxyLabel || t("直连")))}</div>
                </div>
                <div class="chrome-profile-ops">
                  <button
                    type="button"
                    class="btn mini-test-btn primary"
                    data-chrome-launch-provider="${escapeHtml(acc.providerId)}"
                    data-chrome-launch-uuid="${escapeHtml(acc.uuid)}"
                    ${busy || launching ? "disabled" : ""}
                  >${launching ? tHtml("启动中…") : tHtml("用独立真 Chrome 打开（挂本号代理）")}</button>
                  <button
                    type="button"
                    class="mini-btn"
                    data-chrome-open-ext-provider="${escapeHtml(acc.providerId)}"
                    data-chrome-open-ext-uuid="${escapeHtml(acc.uuid)}"
                    ${busy ? "disabled" : ""}
                  >${tHtml("打开插件安装页")}</button>
                  <button
                    type="button"
                    class="mini-btn"
                    data-chrome-sync-ext-target-provider="${escapeHtml(acc.providerId)}"
                    data-chrome-sync-ext-target-uuid="${escapeHtml(acc.uuid)}"
                    data-chrome-sync-ext-source-provider="${escapeHtml(installedSourceAcc?.providerId ?? "")}"
                    data-chrome-sync-ext-source-uuid="${escapeHtml(installedSourceAcc?.uuid ?? "")}"
                    ${busy || syncingExt || !canSyncFromOther ? "disabled" : ""}
                    title="${
                      canSyncFromOther
                        ? escapeHtml(t("从「{0}」一键同步官方 Muse 扩展到本账号隔离档案", installedSourceAcc!.alias))
                        : tHtml("请先在任意一个账号的独立真 Chrome 中安装官方 Muse 扩展")
                    }"
                  >${syncingExt ? tHtml("同步中…") : tHtml("从已装账号一键同步扩展")}</button>
                  ${
                    acc.running
                      ? `<button type="button" class="mini-btn danger" data-chrome-close-provider="${escapeHtml(acc.providerId)}" data-chrome-close-uuid="${escapeHtml(acc.uuid)}" ${busy ? "disabled" : ""}>${tHtml("关闭实例")}</button>`
                      : ""
                  }
                </div>
              </div>
            `;
          })
          .join("");

  const recentTrace = state.traceEntries.slice(-40).reverse();
  const traceHtml = state.traceOpen
    ? `
      <div class="chrome-trace-panel" role="region" aria-label="${tHtml("脱敏动作轨迹")}">
        ${
          recentTrace.length === 0
            ? `<div class="modal-hint">${tHtml("暂无 CDP 动作轨迹记录。")}</div>`
            : `<div class="chrome-trace-list">
                ${recentTrace
                  .map(
                    (entry) => `
                    <div class="chrome-trace-row ${entry.ok ? "is-ok" : "is-err"}">
                      <span class="chrome-trace-time">${escapeHtml(formatTraceTime(entry.timestampMs))}</span>
                      <span class="chrome-trace-action"><code>${escapeHtml(entry.action)}</code></span>
                      <span class="chrome-trace-origin" title="${escapeHtml(entry.origin)}">${escapeHtml(entry.origin)}</span>
                      <span class="browser-hud-trace-chip ${entry.isTrusted ? "is-cdp" : "is-dom"}">${entry.isTrusted ? "isTrusted" : "DOM"}</span>
                      ${typeof entry.durationMs === "number" ? `<span class="chrome-trace-dur">${Math.max(0, Math.round(entry.durationMs))}ms</span>` : ""}
                      <span class="chrome-trace-status ${entry.ok ? "is-ok" : "is-err"}">${entry.ok ? tHtml("成功") : escapeHtml(tBackend(entry.error || t("失败")))}</span>
                    </div>
                  `
                  )
                  .join("")}
              </div>`
        }
      </div>
    `
    : "";

  return `
    <div class="${overlayClass}" role="dialog" aria-modal="true" aria-labelledby="chrome-profile-modal-title">
      <div class="modal-card group-knowledge-modal-card chrome-profile-modal">
        <div class="ext-form-head">
          <div>
            <div id="chrome-profile-modal-title" class="modal-title">${tHtml("独立真 Chrome · 官方 Muse 插件")}</div>
            <div class="modal-desc">${tHtml("默认通过独立隔离的真 Chrome + 官方 Muse 扩展操控网页，每个账号独享独立 Profile 与代理环境，安装一次即可复用到全部账号。")}</div>
          </div>
          <button id="chrome-modal-close-x-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">×</button>
        </div>

        <div class="chrome-engine-grid" role="radiogroup" aria-label="${tHtml("浏览器引擎模式")}">
          ${engineOptions
            .map(
              (opt) => `
              <button type="button" class="chrome-engine-card ${state.engine === opt.id ? "active" : ""}" data-chrome-engine="${opt.id}" ${busy ? "disabled" : ""}>
                <div class="chrome-engine-title">${escapeHtml(opt.title)}</div>
                <div class="chrome-engine-desc">${escapeHtml(opt.desc)}</div>
              </button>
            `
            )
            .join("")}
        </div>

        ${attachSectionHtml}

        <div class="skill-editor-box">
          <div class="ext-form-head">
            <span class="skill-editor-title">${tHtml("本机浏览器内核检测")}</span>
            <button id="chrome-refresh-bins-btn" class="mini-btn" type="button" ${busy ? "disabled" : ""}>${tHtml("重新扫描")}</button>
          </div>
          ${binariesHtml}
          <div class="sync-inline-row chrome-custom-bin-row">
            <input id="chrome-custom-bin-input" class="modal-input" maxlength="400" placeholder="${tHtml("自定义浏览器可执行文件路径（可选，如 /Applications/Google Chrome.app/...）")}" value="${escapeHtml(state.customBinaryPathDraft)}" ${busy ? "disabled" : ""} />
            <button id="chrome-save-custom-bin-btn" class="mini-btn" type="button" ${busy ? "disabled" : ""}>${tHtml("应用路径")}</button>
          </div>
        </div>

        <div class="chrome-profiles-section">
          <div class="ext-form-head">
            <span class="skill-editor-title">${escapeHtml(t("按账号独立真 Chrome 档案 ({0})", sortedAccounts.length))}</span>
          </div>
          <div class="modal-hint">${tHtml("在首个账号的独立真 Chrome 中安装一次官方 Muse 插件后，其他账号点击「从已装账号一键同步扩展」即可直接复用，无需重复安装且各账号 Cookie 完全隔离。")}</div>
          <div class="chrome-profile-list">${accountCardsHtml}</div>
        </div>

        <div class="chrome-trace-section">
          <div class="ext-form-head">
            <button id="chrome-toggle-trace-btn" class="mini-btn ${state.traceOpen ? "active" : ""}" type="button" aria-expanded="${state.traceOpen}">${escapeHtml(t("脱敏动作轨迹 ({0})", state.traceEntries.length))}</button>
            ${state.traceOpen ? `<button id="chrome-refresh-trace-btn" class="mini-btn" type="button">${tHtml("刷新轨迹")}</button>` : ""}
          </div>
          ${traceHtml}
        </div>

        ${state.notice ? `<div class="modal-hint ok-hint">${escapeHtml(tBackend(state.notice))}</div>` : ""}
        ${state.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}

        <div class="modal-footer">
          <button id="chrome-modal-close-btn" class="btn primary" type="button" ${busy ? "disabled" : ""}>${tHtml("完成")}</button>
        </div>
      </div>
    </div>
  `;
}

export function bindChromeProfileModalEvents(
  container: HTMLElement,
  state: ChromeProfileModalState,
  callbacks: ChromeProfileModalCallbacks
): void {
  container.querySelectorAll<HTMLButtonElement>("[data-chrome-engine]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.chromeEngine as BrowserAutomationEngine | undefined;
      if (next && next !== state.engine) {
        state.engine = next;
        state.error = null;
        void callbacks.onChangeEngine(next);
        callbacks.onStateChange();
      }
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-chrome-select-bin]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const path = btn.dataset.chromeSelectBin;
      if (!path) return;
      state.selectedBinaryPath = path;
      void callbacks.onSelectBinary(path);
      callbacks.onStateChange();
    });
  });

  container.querySelector<HTMLInputElement>("#chrome-custom-bin-input")?.addEventListener("input", (ev) => {
    state.customBinaryPathDraft = (ev.currentTarget as HTMLInputElement).value;
  });

  container.querySelector("#chrome-save-custom-bin-btn")?.addEventListener("click", () => {
    const clean = state.customBinaryPathDraft.trim();
    if (/[\r\n\0]/.test(clean)) {
      state.error = t("浏览器路径包含非法控制字符");
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    state.selectedBinaryPath = clean;
    void callbacks.onSaveCustomBinary(clean);
  });

  container.querySelector<HTMLInputElement>("#chrome-attach-host-input")?.addEventListener("input", (ev) => {
    state.attachHostDraft = (ev.currentTarget as HTMLInputElement).value;
  });

  container.querySelector<HTMLInputElement>("#chrome-attach-port-input")?.addEventListener("input", (ev) => {
    state.attachPortDraft = (ev.currentTarget as HTMLInputElement).value;
  });

  container.querySelector("#chrome-attach-connect-btn")?.addEventListener("click", () => {
    const checked = validateAttachLoopbackInput(state.attachHostDraft, state.attachPortDraft);
    if (!checked.ok) {
      state.error = checked.error;
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    void callbacks.onAttachLocalCdp(checked.host, checked.port);
  });

  container.querySelectorAll<HTMLButtonElement>("[data-chrome-launch-uuid]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pid = btn.dataset.chromeLaunchProvider;
      const uuid = btn.dataset.chromeLaunchUuid;
      if (pid && uuid) void callbacks.onLaunchAccountChrome(pid, uuid);
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-chrome-open-ext-uuid]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pid = btn.dataset.chromeOpenExtProvider;
      const uuid = btn.dataset.chromeOpenExtUuid;
      if (pid && uuid && callbacks.onOpenExtensionInstallPage) {
        void callbacks.onOpenExtensionInstallPage(pid, uuid);
      }
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-chrome-sync-ext-target-uuid]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const srcPid = btn.dataset.chromeSyncExtSourceProvider;
      const srcUuid = btn.dataset.chromeSyncExtSourceUuid;
      const dstPid = btn.dataset.chromeSyncExtTargetProvider;
      const dstUuid = btn.dataset.chromeSyncExtTargetUuid;
      if (srcPid && srcUuid && dstPid && dstUuid && callbacks.onSyncExtensionFromAccount) {
        void callbacks.onSyncExtensionFromAccount(srcPid, srcUuid, dstPid, dstUuid);
      }
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-chrome-close-uuid]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pid = btn.dataset.chromeCloseProvider;
      const uuid = btn.dataset.chromeCloseUuid;
      if (pid && uuid && callbacks.onCloseAccountChrome) {
        void callbacks.onCloseAccountChrome(pid, uuid);
      }
    });
  });

  container.querySelector("#chrome-refresh-bins-btn")?.addEventListener("click", () => {
    if (callbacks.onRefreshBinaries) void callbacks.onRefreshBinaries();
  });

  container.querySelector("#chrome-toggle-trace-btn")?.addEventListener("click", () => {
    state.traceOpen = !state.traceOpen;
    callbacks.onStateChange();
  });

  container.querySelector("#chrome-refresh-trace-btn")?.addEventListener("click", () => {
    if (callbacks.onRefreshTrace) void callbacks.onRefreshTrace();
  });

  container.querySelector("#chrome-modal-close-btn")?.addEventListener("click", () => {
    callbacks.onClose();
  });
  container.querySelector("#chrome-modal-close-x-btn")?.addEventListener("click", () => {
    callbacks.onClose();
  });
}
