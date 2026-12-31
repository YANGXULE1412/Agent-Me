import { escapeHtml, getLanguage, t, tBackend, tHtml } from "../i18n";
import { REPLY_SOUND_PRESETS } from "../constants/ui";
import type { ModalMode, SettingsTab } from "../state/uiTypes";
import type { ManagerSnapshot, MuseApprovalMode } from "../types";
import { isMobilePlatform, supportsAccountProxy } from "../utils/accountHelpers";
import { resolveReplySoundPreset } from "../utils/sound";

export interface SettingsModalRenderDeps {
  uiZoomMin: number;
  uiZoomMax: number;
  uiZoomStep: number;
  uiZoomPresets: readonly number[];
  keepAliveNowBusy: boolean;
  keepAliveNowFeedback: string;
  renderImCard: () => string;
  autoQuotaRelayEnabled?: boolean;
  quickAskShortcut?: string;
  floatingBallEnabled?: boolean;
  mcpPendingApprovalsCount?: number;
  museApprovalMode?: MuseApprovalMode;
}

export function renderSettingsModalHtml(
  state: ManagerSnapshot,
  modal: Extract<ModalMode, { kind: "settings" }>,
  overlayClass: string,
  deps: SettingsModalRenderDeps
): string {
  const settingsModal = modal;
  const saving = Boolean(modal.saving);
  const shortcutPresets = [
    { label: t("默认"), val: "CommandOrControl+Shift+M" },
    { label: "Alt+Space", val: "Alt+Space" },
    { label: "Cmd/Ctrl+Alt+A", val: "CommandOrControl+Alt+A" },
    { label: t("禁用"), val: "" },
  ];
  const statusText = state.globalShortcutActive
    ? t("快捷键已生效")
    : state.globalShortcutError
      ? state.globalShortcutError
      : state.settings.globalShortcut
        ? t("未激活")
        : t("已禁用");
  const intervalPresets = [
    { label: t("5 分钟"), val: 5 },
    { label: t("15 分钟"), val: 15 },
    { label: t("30 分钟"), val: 30 },
    { label: t("仅手动"), val: 0 },
  ];
  const maxWarmPresets = [
    { label: t("2 极省"), val: 2 },
    { label: t("4 推荐"), val: 4 },
    { label: t("8 均衡"), val: 8 },
    { label: t("16 高保活"), val: 16 },
  ];
  const idleReclaimPresets = [
    { label: t("10 分钟"), val: 10 },
    { label: t("20 分钟"), val: 20 },
    { label: t("60 分钟"), val: 60 },
    { label: t("不回收"), val: 0 },
  ];
  const mhAccounts = state.accounts.filter(
    (a) => a.providerId === "muse" || a.providerId === "hark"
  );
  const mhLightweightCount = mhAccounts.filter((a) => Boolean(a.lightweightChat)).length;
  const mhWebCount = mhAccounts.length - mhLightweightCount;
  const isMobile = isMobilePlatform(state.platform);
  const supportsProxy = supportsAccountProxy(state.platform);
  const settingsTabs: Array<{ id: SettingsTab; label: string }> = [
    { id: "general", label: t("常规") },
    { id: "automation", label: t("性能与保活") },
    { id: "notifications", label: t("通知") },
    ...(!isMobile || supportsProxy ? [{ id: "integrations" as const, label: t("高级与扩展") }] : []),
  ];
  const requestedTab: SettingsTab = modal.tab === "network" ? "integrations" : modal.tab;
  const activeTab: SettingsTab = settingsTabs.some((tb) => tb.id === requestedTab)
    ? requestedTab
    : "general";

  const generalTabHtml = `
      <div class="settings-group-card">
        <div class="settings-group-title">${tHtml("外观与语言")}</div>
        <label class="setting-row" for="modal-language-select">
          <span class="setting-label">${tHtml("界面语言")}</span>
          <select id="modal-language-select" class="modal-input setting-select">
            <option value="zh-CN" lang="zh-CN" ${getLanguage() === "zh-CN" ? "selected" : ""}>简体中文</option>
            <option value="en" lang="en" ${getLanguage() === "en" ? "selected" : ""}>English</option>
          </select>
        </label>
        <div class="notify-sound-panel">
          <div class="notify-sound-row">
            <span class="notify-sound-label">${tHtml("字体与缩放")}</span>
            <div class="notify-sound-controls">
              <input id="modal-ui-zoom-slider" class="notify-volume-slider" type="range" min="${deps.uiZoomMin}" max="${deps.uiZoomMax}" step="${deps.uiZoomStep}" value="${escapeHtml(String(modal.uiZoomPercent))}" ${saving ? "disabled" : ""} />
              <span id="modal-ui-zoom-pct" class="notify-volume-pct">${escapeHtml(String(modal.uiZoomPercent))}%</span>
              <button id="modal-ui-zoom-reset-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("重置")}</button>
            </div>
          </div>
          <div class="notify-sound-row">
            <span class="notify-sound-label">${tHtml("快捷档位")}</span>
            <div class="notify-sound-presets">
              ${(() => {
                const currentZoom = modal.uiZoomPercent;
                return deps.uiZoomPresets
                  .map((pct) => {
                    const active = currentZoom === pct;
                    return `<button class="notify-preset-btn${active ? " active" : ""}" type="button" data-ui-zoom-preset="${pct}" ${saving ? "disabled" : ""}>${pct}%</button>`;
                  })
                  .join("");
              })()}
            </div>
          </div>
        </div>
      </div>
      ${
        !isMobile
          ? `
      <div class="settings-group-card">
        <div class="settings-group-title">${tHtml("窗口与快捷键")}</div>
        <label class="setting-row" for="modal-tray-checkbox">
          <span class="setting-label">${tHtml("关闭主窗口时最小化到托盘")}</span>
          <input id="modal-tray-checkbox" class="setting-checkbox" type="checkbox" ${modal.minimizeToTray ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-shortcut-input">${tHtml("全局呼出快捷键")}</label>
            <span class="shortcut-status-pill ${state.globalShortcutActive ? "ok" : state.globalShortcutError ? "err" : ""}" title="${escapeHtml(statusText)}">${escapeHtml(state.globalShortcutActive ? t("已生效") : state.globalShortcutError ? t("注册失败") : t("未启用"))}</span>
          </div>
          <input id="modal-shortcut-input" class="modal-input" maxlength="80" placeholder="${tHtml("CommandOrControl+Shift+M（留空禁用）")}" value="${escapeHtml(modal.globalShortcut)}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
          <div class="preset-chips">
            ${shortcutPresets
              .map(
                (p) =>
                  `<button class="preset-chip" data-shortcut-preset="${escapeHtml(p.val)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
              )
              .join("")}
          </div>
          ${state.globalShortcutError && !modal.error ? `<div class="modal-hint error-hint">${escapeHtml(tBackend(state.globalShortcutError))}</div>` : ""}
        </div>
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-quick-ask-shortcut-input">${tHtml("全局快问浮窗快捷键")}</label>
          </div>
          <input id="modal-quick-ask-shortcut-input" class="modal-input" maxlength="80" placeholder="${tHtml("Alt+Q（留空禁用）")}" value="${escapeHtml(deps.quickAskShortcut ?? state.settings.quickAskShortcut ?? "")}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
          <div class="preset-chips">
            ${[
              { label: "Alt+Q", val: "Alt+Q" },
              { label: "Cmd/Ctrl+Shift+Space", val: "CommandOrControl+Shift+Space" },
              { label: t("禁用"), val: "" },
            ]
              .map(
                (p) =>
                  `<button class="preset-chip" data-quick-ask-shortcut-preset="${escapeHtml(p.val)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
              )
              .join("")}
          </div>
        </div>
        <label class="setting-row" for="modal-floating-ball-checkbox">
          <span class="setting-label">${tHtml("启用桌面悬浮窗 / 贴边悬浮球（默认关闭）")}</span>
          <input id="modal-floating-ball-checkbox" class="setting-checkbox" type="checkbox" ${deps.floatingBallEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
      </div>
      `
          : ""
      }
    `;

  const automationTabHtml = `
      <div class="settings-group-card">
        <div class="settings-group-title">${tHtml("自动化与直连")}</div>
        <label class="setting-row" for="modal-auto-approve-checkbox">
          <span class="setting-label">${t("自动审批非高危权限请求")}</span>
          <input id="modal-auto-approve-checkbox" class="setting-checkbox" type="checkbox" ${modal.autoApprove ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        ${(() => {
          const curMode: MuseApprovalMode =
            deps.museApprovalMode ??
            state.settings.museApprovalMode ??
            (modal.autoApprove ? "smartSafe" : "manual");
          return `
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-muse-approval-mode-select">${tHtml("Muse 审批策略")}</label>
            <button id="settings-open-muse-approval-log-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("查看审批日志与 Muse 工作台")}</button>
          </div>
          <select id="modal-muse-approval-mode-select" class="modal-input" ${saving ? "disabled" : ""}>
            <option value="manual" ${curMode === "manual" ? "selected" : ""}>${tHtml("手动审批")}</option>
            <option value="smartSafe" ${curMode === "smartSafe" ? "selected" : ""}>${tHtml("安全分级自动审批（默认）")}</option>
            <option value="approveAll" ${curMode === "approveAll" ? "selected" : ""}>${tHtml("全部自动审批（切走账号后台照样通过）")}</option>
          </select>
        </div>`;
        })()}
        <label class="setting-row" for="modal-protocol-transport-checkbox">
          <span class="setting-label">${tHtml("协议直连加速（失败自动回退网页）")}</span>
          <input id="modal-protocol-transport-checkbox" class="setting-checkbox" type="checkbox" ${modal.enableProtocolTransport ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <label class="setting-row" for="modal-ai-note-access-checkbox">
          <span class="setting-label">${tHtml("允许 AI 读写全局笔记本")}</span>
          <input id="modal-ai-note-access-checkbox" class="setting-checkbox" type="checkbox" data-ai-note-access-toggle="1" ${state.settings.aiNoteAccessEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        ${
          !isMobile
            ? `
        <label class="setting-row" for="modal-isolate-proxy-checkbox">
          <span class="setting-label">${tHtml("同代理仅保活当前账号（防限流）")}</span>
          <input id="modal-isolate-proxy-checkbox" class="setting-checkbox" type="checkbox" ${modal.isolateSameProxyKeepAlive ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        `
            : ""
        }
      </div>
      ${
        !isMobile
          ? `
      <div class="settings-group-card">
        <label class="setting-row setting-row-card-head" for="modal-persistent-keep-alive-checkbox">
          <div class="settings-card-heading">
            <div class="settings-group-title">${tHtml("持久化保活（加密 Cookie 保险库）")}</div>
            <div class="modal-hint">${tHtml("开启后立即全量保活，并在系统休眠唤醒、定时巡检及退出软件时自动加密备份与续期，脱离网页常驻不掉线。")}</div>
          </div>
          <input id="modal-persistent-keep-alive-checkbox" class="setting-checkbox" type="checkbox" ${modal.persistentKeepAliveEnabled ? "checked" : ""} ${saving || deps.keepAliveNowBusy ? "disabled" : ""} />
        </label>
        ${deps.keepAliveNowFeedback ? `<div class="modal-hint ok-hint">${escapeHtml(deps.keepAliveNowFeedback)}</div>` : ""}
      </div>
      <div class="settings-group-card">
        <div class="settings-group-title">${tHtml("内存与保活调度")}</div>
        <div class="modal-hint">${tHtml("下次预热优先考虑常用账号。闲置回收会保留当前页、正在执行任务和已设为保持就绪的账号，设为 0 可关闭闲置回收。")}</div>
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-max-warm-input">${tHtml("后台保活窗口上限")}</label>
            <input id="modal-max-warm-input" class="modal-input settings-num-inline" type="number" min="1" max="24" step="1" value="${escapeHtml(String(modal.maxWarmDesktopViews))}" ${saving ? "disabled" : ""} />
          </div>
          <div class="preset-chips">
            ${maxWarmPresets
              .map(
                (p) =>
                  `<button class="preset-chip ${settingsModal.maxWarmDesktopViews === p.val ? "active" : ""}" data-max-warm-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
              )
              .join("")}
          </div>
          <div class="modal-hint">${tHtml("未加载窗口的登录态由加密 Cookie 保险库托管，同时保留最近切换页面，切过去即可继续输入。")}</div>
        </div>
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-idle-reclaim-input">${tHtml("闲置页自动回收（分钟）")}</label>
            <input id="modal-idle-reclaim-input" class="modal-input settings-num-inline" type="number" min="0" max="180" step="1" value="${escapeHtml(String(modal.idleReclaimMins))}" ${saving ? "disabled" : ""} />
          </div>
          <div class="preset-chips">
            ${idleReclaimPresets
              .map(
                (p) =>
                  `<button class="preset-chip ${settingsModal.idleReclaimMins === p.val ? "active" : ""}" data-idle-reclaim-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
              )
              .join("")}
          </div>
        </div>
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-sync-interval-input">${tHtml("额度检测间隔（分钟）")}</label>
            <input id="modal-sync-interval-input" class="modal-input settings-num-inline" type="number" min="0" max="120" step="1" value="${escapeHtml(String(modal.silentSyncIntervalMins))}" ${saving ? "disabled" : ""} />
          </div>
          <div class="preset-chips">
            ${intervalPresets
              .map(
                (p) =>
                  `<button class="preset-chip ${settingsModal.silentSyncIntervalMins === p.val ? "active" : ""}" data-sync-interval-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
              )
              .join("")}
          </div>
        </div>
      </div>
      <div class="settings-group-card">
        <div class="settings-group-title">${tHtml("低额告警与自动故障转移")}</div>
        <div class="setting-field">
          <div class="setting-field-head">
            <label class="modal-desc" for="modal-low-quota-threshold-input">${tHtml("剩余额度低于阈值触发告警（%）")}</label>
            <input id="modal-low-quota-threshold-input" class="modal-input settings-num-inline" type="number" min="0" max="95" step="1" value="${escapeHtml(String(modal.lowQuotaAlertThresholdPct))}" ${saving ? "disabled" : ""} />
          </div>
          <div class="preset-chips">
            ${[
              { label: "5%", val: 5 },
              { label: "10%", val: 10 },
              { label: "20%", val: 20 },
              { label: t("关闭"), val: 0 },
            ]
              .map(
                (p) =>
                  `<button class="preset-chip ${settingsModal.lowQuotaAlertThresholdPct === p.val ? "active" : ""}" data-low-quota-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
              )
              .join("")}
          </div>
        </div>
        <label class="setting-row" for="modal-auto-failover-checkbox">
          <span class="setting-label">${tHtml("主号限额/失效时自动切换备用号（单聊 / 群聊 / 定时任务）")}</span>
          <input id="modal-auto-failover-checkbox" class="setting-checkbox" type="checkbox" ${modal.autoFailoverEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <label class="setting-row" for="modal-auto-quota-relay-checkbox">
          <span class="setting-label">${tHtml("单聊额度耗尽时自动携上下文接力至同平台备用号")}</span>
          <input id="modal-auto-quota-relay-checkbox" class="setting-checkbox" type="checkbox" ${deps.autoQuotaRelayEnabled ?? Boolean(state.settings.autoQuotaRelayEnabled) ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
      </div>
      ${
        mhAccounts.length > 0
          ? `
        <details class="modal-collapsible">
          <summary class="modal-collapsible-summary">${tHtml("Muse / Hark 轻量对话批量切换（{0} 网页 · {1} 轻量）", mhWebCount, mhLightweightCount)}</summary>
          <div class="modal-collapsible-body">
            <div class="preset-chips">
              <button id="modal-batch-lightweight-on-btn" class="btn mini-test-btn" type="button" ${saving || mhWebCount === 0 ? "disabled" : ""}>${tHtml("一键全部切轻量")}</button>
              <button id="modal-batch-lightweight-off-btn" class="btn mini-test-btn" type="button" ${saving || mhLightweightCount === 0 ? "disabled" : ""}>${tHtml("全部切回网页")}</button>
            </div>
            <div class="modal-hint">${tHtml("日常推荐保持网页模式；仅需极低内存群发测试时可批量切换。")}</div>
          </div>
        </details>
      `
          : ""
      }
      `
          : ""
      }
    `;

  const notificationsTabHtml = `
      <div class="settings-group-card">
        <div class="setting-field-head">
          <span class="settings-group-title">${tHtml("回复提醒")}</span>
          <button id="modal-test-notify-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("测试通知")}</button>
        </div>
        <label class="setting-row" for="modal-reply-notification-checkbox">
          <span class="setting-label">${tHtml("弹出系统桌面通知")}</span>
          <input id="modal-reply-notification-checkbox" class="setting-checkbox" type="checkbox" ${modal.replyNotificationEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <label class="setting-row" for="modal-reply-sound-checkbox">
          <span class="setting-label">${tHtml("播放回复提示音")}</span>
          <input id="modal-reply-sound-checkbox" class="setting-checkbox" type="checkbox" ${modal.replySoundEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <label class="setting-row" for="modal-notify-background-only-checkbox">
          <span class="setting-label">${tHtml("仅在后台或非当前会话时提醒")}</span>
          <input id="modal-notify-background-only-checkbox" class="setting-checkbox" type="checkbox" ${modal.notifyOnlyWhenBackground ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
      </div>
      <div class="notify-sound-panel">
        <div class="notify-sound-row">
          <span class="notify-sound-label">${tHtml("提示音音量")}</span>
          <div class="notify-sound-controls">
            <input id="modal-reply-sound-volume" class="notify-volume-slider" type="range" min="10" max="100" step="5" value="${escapeHtml(String(modal.replySoundVolume))}" ${saving ? "disabled" : ""} />
            <span id="modal-reply-sound-volume-pct" class="notify-volume-pct">${escapeHtml(String(modal.replySoundVolume))}%</span>
            <button id="modal-preview-sound-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("试听")}</button>
          </div>
        </div>
        <div class="notify-sound-row">
          <span class="notify-sound-label">${tHtml("内置音效")}</span>
          <div class="notify-sound-presets">
            ${(() => {
              const currentPreset = modal.replySoundPreset;
              const hasCustomSound = Boolean(
                modal.replySoundCustomDataUrl ||
                  (!modal.clearReplySoundCustom && modal.replySoundCustomName)
              );
              return REPLY_SOUND_PRESETS.map((preset) => {
                const active = !hasCustomSound && currentPreset === preset.id;
                return `<button class="notify-preset-btn${active ? " active" : ""}" type="button" data-reply-sound-preset="${preset.id}" ${saving ? "disabled" : ""}>${tHtml(preset.label)}</button>`;
              }).join("");
            })()}
          </div>
        </div>
        <div class="notify-sound-row">
          <span class="notify-sound-label">${tHtml("通知音效")}</span>
          ${(() => {
            const hasCustomSound = Boolean(
              modal.replySoundCustomDataUrl ||
                (!modal.clearReplySoundCustom && modal.replySoundCustomName)
            );
            const soundTitle = hasCustomSound
              ? modal.replySoundCustomName || t("自定义通知音")
              : `${t("内置")} · ${t(resolveReplySoundPreset(modal.replySoundPreset).label)}`;
            return `<span class="notify-sound-name" title="${escapeHtml(soundTitle)}">${escapeHtml(soundTitle)}</span>`;
          })()}
          <div class="notify-sound-actions">
            <input id="modal-reply-sound-file" type="file" accept="audio/*,.mp3,.wav,.ogg,.m4a,.aac,.flac,.webm" hidden />
            <button id="modal-pick-sound-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("上传音频")}</button>
            ${
              modal.replySoundCustomDataUrl ||
              (!modal.clearReplySoundCustom && modal.replySoundCustomName)
                ? `<button id="modal-clear-sound-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("恢复默认")}</button>`
                : ""
            }
          </div>
        </div>
      </div>
    `;

  const mcpServerCount = (state.mcpClientServers ?? []).length;
  const mcpPendingCount = deps.mcpPendingApprovalsCount ?? 0;
  const integrationsTabHtml = `
      ${state.platform === "macos" || state.platform === "windows" ? '<div id="local-controls"></div>' : ""}
      ${
        !isMobile
          ? `
      <div class="settings-group-card">
        <div class="setting-field-head">
          <div class="settings-card-heading">
            <div class="settings-group-title">${tHtml("独立真 Chrome · 官方 Muse 插件（默认）")}</div>
            <div class="modal-hint">${tHtml("为每个账号启动独立隔离的真 Chrome 并挂载本号代理，官方 Muse 插件安装一次即可一键同步至全部账号。")}</div>
          </div>
          <button id="settings-open-chrome-profile-btn" class="btn mini-test-btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("真 Chrome")}</button>
        </div>
      </div>
      `
          : ""
      }
      <div class="settings-group-card">
        <div class="setting-field-head">
          <div class="settings-card-heading">
            <div class="settings-group-title">${tHtml("MCP 外部工具服务（MCP Client）")}${mcpPendingCount > 0 ? ` <span class="me-update-badge">${tHtml("{0} 项待审批", mcpPendingCount)}</span>` : ""}</div>
            <div class="modal-hint">${tHtml("接入 stdio 或 HTTP/SSE MCP Server，供群聊与定时任务安全调用外部工具。")}</div>
          </div>
          <button id="settings-open-mcp-client-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("管理 ({0})", mcpServerCount)}</button>
        </div>
      </div>
      ${
        supportsProxy
          ? `
      <div class="settings-group-card">
        <div class="setting-field-head">
          <div class="settings-card-heading">
            <div class="settings-group-title">${tHtml("代理池路由")}</div>
            <div class="modal-hint">${tHtml("支持 Clash 节点导入与账号独立节点绑定。")}</div>
          </div>
          <button id="settings-open-proxy-pool-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("管理 ({0})", (state.proxyPools ?? []).length)}</button>
        </div>
      </div>
      `
          : ""
      }
      ${
        !isMobile
          ? `
      <details class="modal-collapsible">
        <summary class="modal-collapsible-summary">${tHtml("微信 / QQ 机器人通道")}</summary>
        <div class="modal-collapsible-body">
          ${activeTab === "integrations" ? deps.renderImCard() : ""}
        </div>
      </details>
      <details class="modal-collapsible" ${state.protocolCaptureEnabled ? "open" : ""}>
        <summary class="modal-collapsible-summary">${tHtml("网络抓包诊断")}</summary>
        <div class="modal-collapsible-body">
          <label class="setting-row" for="modal-proto-capture-checkbox">
            <span class="setting-label">${tHtml("开启协议抓包（自动脱敏密钥）")}</span>
            <input id="modal-proto-capture-checkbox" class="setting-checkbox" type="checkbox" ${state.protocolCaptureEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
          </label>
          <div class="setting-field-head">
            <span class="modal-hint">${tHtml("触发异常或上传后可导出供排查。")}</span>
            <button id="modal-export-proto-capture-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("导出抓包")}</button>
          </div>
        </div>
      </details>
      `
          : ""
      }
    `;

  const tabBodyHtml =
    activeTab === "automation"
      ? automationTabHtml
      : activeTab === "notifications"
        ? notificationsTabHtml
        : activeTab === "integrations" && (!isMobile || supportsProxy)
          ? integrationsTabHtml
          : generalTabHtml;

  return `
      <div class="${overlayClass}" role="dialog" aria-modal="true">
        <div class="modal-card settings-modal-card">
          <div class="modal-title">${isMobile ? t("应用设置") : t("桌面端设置")}</div>
          <div class="settings-tabs" role="tablist">
            ${settingsTabs
              .map(
                (tb) =>
                  `<button class="settings-tab-btn${activeTab === tb.id ? " active" : ""}" type="button" role="tab" aria-selected="${activeTab === tb.id ? "true" : "false"}" data-settings-tab="${tb.id}" ${saving ? "disabled" : ""}>${escapeHtml(tb.label)}</button>`
              )
              .join("")}
          </div>
          <div class="settings-tab-body" role="tabpanel">
            ${tabBodyHtml}
          </div>
          ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存")}</button>
          </div>
        </div>
      </div>
    `;
}
