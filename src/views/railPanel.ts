import { escapeHtml, t, tHtml } from "../i18n";
import {
  ICON_CHAT_BUBBLE,
  ICON_CONTACTS_RAIL,
  ICON_MUSE_CARD,
  ICON_NOTEBOOK,
  ICON_PLUS,
  ICON_POOL_RAIL,
  ICON_SETTINGS,
  ICON_SYNC,
  ICON_UPDATE,
  PROVIDER_LOGOS,
  customProviderBadgeColor,
  renderAppLogoSvg,
} from "../constants/ui";
import type {
  AccountRecord,
  ManagerSnapshot,
  ProviderInfo,
  ThemeMode,
} from "../types";
import {
  computeAvatarText,
  findAccountPageError,
  groupHasNeedsAuth,
  isSameKey,
  sidebarAccountName,
  localizeProviderShortName,
  resolveAccountAvatarUrl,
  supportsMuseCard,
} from "../utils/accountHelpers";
import {
  buildSidebarQuotaSummary,
  renderQuotaOrb,
  resolveAccountPresence,
  resolveQuotaState,
} from "../utils/quota";
import { getUnreadCount, totalUnreadCount, unreadKeyForAccount, unreadKeyForGroup } from "../utils/unread";

export type RailTabId = "chats" | "groups" | "pools" | "notes";

export interface RailSyncIndicator {
  dotClass: "online" | "connecting" | "idle";
  tooltip: string;
}

export interface RailRenderParams {
  state: ManagerSnapshot;
  desktopTab: RailTabId;
  chatPlatformFilter: string;
  viewMode: "provider" | "groups";
  themeMode: ThemeMode;
  themeLabelText: string;
  themeIconSvg: string;
  hasUpdate: boolean;
  latestVersion?: string;
  syncInd: RailSyncIndicator | null;
  pinnedRailProviders: string[];
  railAppsPickerOpen: boolean;
  builtinBrowserOpen?: boolean;
}

const ICON_RAIL_APPS_COLLECTOR = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></svg>`;

function renderRailProviderThumb(prov: ProviderInfo, cls: string): string {
  const logo = PROVIDER_LOGOS[prov.id];
  if (logo) {
    return `<img src="${escapeHtml(logo.src)}" alt="${escapeHtml(localizeProviderShortName(prov))}" class="${cls} is-${escapeHtml(prov.id)}" draggable="false" />`;
  }
  const ch = Array.from(localizeProviderShortName(prov).trim())[0]?.toUpperCase() || "A";
  const bg = customProviderBadgeColor(prov.id);
  return `<span class="wx-rail-app-fallback" style="background:${bg}">${escapeHtml(ch)}</span>`;
}

export function renderRailPanel(params: RailRenderParams): string {
  const {
    state,
    desktopTab,
    chatPlatformFilter,
    viewMode,
    themeMode,
    themeLabelText,
    themeIconSvg,
    hasUpdate,
    latestVersion,
    syncInd,
    pinnedRailProviders,
    railAppsPickerOpen,
    builtinBrowserOpen,
  } = params;

  const enabledProvidersList = state.providers.filter((p) => p.enabled);
  const enabledProviders = new Set(enabledProvidersList.map((p) => p.id));
  const anyGroupNeedsAuth = state.groupChats.some(groupHasNeedsAuth);
  const needsAuthCount = state.accounts.filter(
    (a) =>
      enabledProviders.has(a.providerId) &&
      (a.authState === "logged_out" || Boolean(findAccountPageError(state, a)))
  ).length;
  const unreadTotal = totalUnreadCount();
  const badgeCount = unreadTotal > 0 ? unreadTotal : (anyGroupNeedsAuth ? 1 : 0) + needsAuthCount;
  const groupUnreadCount = state.groupChats.reduce(
    (sum, g) => sum + getUnreadCount(unreadKeyForGroup(g.id)),
    0
  );

  const pinnedSet = new Set(pinnedRailProviders);
  const railPlatformsHtml = enabledProvidersList
    .filter((p) => pinnedSet.has(p.id))
    .map((prov) => {
      const pid = prov.id;
      const pAccounts = state.accounts.filter((a) => a.providerId === pid);
      const pUnreadAccounts = pAccounts.filter(
        (a) => getUnreadCount(unreadKeyForAccount(a.providerId, a.uuid)) > 0
      ).length;
      const isViewingProvider =
        viewMode === "provider" && !state.activeGroupId && state.activeAccount?.providerId === pid;
      const isFilteringProvider = desktopTab === "chats" && chatPlatformFilter === pid;
      const isActive = isViewingProvider || isFilteringProvider;
      const shortLabel = localizeProviderShortName(prov);
      return `
        <button class="wx-rail-app-btn ${isActive ? "active" : ""}" data-rail-provider="${escapeHtml(pid)}" title="${escapeHtml(shortLabel)}" type="button">
          <span class="wx-rail-app-tile is-${escapeHtml(pid)}">
            ${renderRailProviderThumb(prov, "wx-rail-app-img")}
            ${
              pUnreadAccounts > 0
                ? `<span class="wx-badge-dot wx-rail-app-badge">${pUnreadAccounts > 99 ? "99+" : pUnreadAccounts}</span>`
                : ""
            }
          </span>
          <span class="wx-rail-label">${escapeHtml(shortLabel)}</span>
        </button>
      `;
    })
    .join("");

  const pickerPopoverHtml = railAppsPickerOpen
    ? `
      <div id="wx-rail-apps-picker-popover" class="wx-rail-apps-popover" role="dialog" aria-label="${tHtml("平台收纳")}">
        <div class="wx-rail-apps-pop-head">
          <span>${tHtml("平台图标收纳")}</span>
          <div class="wx-rail-apps-pop-quick">
            <button id="wx-rail-pin-used-btn" class="wx-rail-apps-qbtn" type="button">${tHtml("仅已加号")}</button>
            <button id="wx-rail-pin-all-btn" class="wx-rail-apps-qbtn" type="button">${tHtml("全选")}</button>
          </div>
        </div>
        <div class="wx-rail-apps-pop-list">
          ${enabledProvidersList
            .map((prov) => {
              const cnt = state.accounts.filter((a) => a.providerId === prov.id).length;
              const checked = pinnedSet.has(prov.id);
              const shortLabel = localizeProviderShortName(prov);
              return `
                <div class="wx-rail-apps-pop-row">
                  <label class="wx-rail-apps-pop-check" title="${tHtml("勾选后显示在左侧栏")}">
                    <input type="checkbox" data-rail-pin-toggle="${escapeHtml(prov.id)}" ${checked ? "checked" : ""} />
                  </label>
                  <button class="wx-rail-apps-pop-jump" data-rail-picker-jump="${escapeHtml(prov.id)}" type="button" title="${tHtml("点击直接打开 {0}", escapeHtml(shortLabel))}">
                    <span class="wx-rail-apps-pop-ico">${renderRailProviderThumb(prov, "wx-rail-apps-pop-img")}</span>
                    <span class="wx-rail-apps-pop-name">${escapeHtml(shortLabel)}</span>
                    <span class="wx-rail-apps-pop-cnt">${cnt}</span>
                  </button>
                </div>
              `;
            })
            .join("")}
        </div>
      </div>
    `
    : "";

  return `
    <aside class="wx-rail" data-wx-drag="1">
      <div class="wx-rail-drag-spacer" data-wx-drag="1"></div>
      <div class="wx-rail-brand" data-wx-drag="1" title="${tHtml("AgentMe · AI 助手多账号工作台")}">
        ${renderAppLogoSvg("wx-rail-brand-img")}
      </div>
      <nav class="wx-rail-nav" aria-label="${tHtml("主导航")}">
        <button class="wx-rail-btn ${desktopTab === "chats" ? "active" : ""}" data-desktop-tab="chats" title="${tHtml("消息与对话")}" type="button">
          <span class="wx-rail-icon">
            ${ICON_CHAT_BUBBLE}
            ${badgeCount > 0 ? `<span class="wx-badge-dot">${badgeCount > 99 ? "99+" : badgeCount}</span>` : ""}
          </span>
          <span class="wx-rail-label">${tHtml("消息")}</span>
        </button>
        <button class="wx-rail-btn ${desktopTab === "groups" ? "active" : ""}" data-desktop-tab="groups" title="${tHtml("群聊（已创建的多 AI 协同群组）")}" type="button">
          <span class="wx-rail-icon">
            ${ICON_CONTACTS_RAIL}
            ${groupUnreadCount > 0 ? `<span class="wx-badge-dot">${groupUnreadCount > 99 ? "99+" : groupUnreadCount}</span>` : ""}
          </span>
          <span class="wx-rail-label">${tHtml("群聊")}</span>
        </button>
        <div class="wx-rail-divider" role="separator" aria-hidden="true"></div>
        <div class="wx-rail-apps" aria-label="${tHtml("AI 平台直达")}">
          ${railPlatformsHtml}
          <button id="wx-rail-apps-picker-btn" class="wx-rail-app-btn wx-rail-collector-btn ${railAppsPickerOpen ? "active" : ""}" title="${tHtml("平台收纳：勾选显示在左侧的平台图标")}" type="button">
            <span class="wx-rail-app-tile is-collector">
              ${ICON_RAIL_APPS_COLLECTOR}
            </span>
            <span class="wx-rail-label">${tHtml("平台")}</span>
          </button>
        </div>
      </nav>
      ${pickerPopoverHtml}
      <div class="wx-rail-tools" aria-label="${tHtml("工具与配置")}">
        <button class="wx-rail-btn ${!builtinBrowserOpen && desktopTab === "pools" ? "active" : ""}" data-desktop-tab="pools" title="${tHtml("代理池路由")}" type="button">
          <span class="wx-rail-icon">${ICON_POOL_RAIL}</span>
          <span class="wx-rail-label">${tHtml("代理池")}</span>
        </button>
        <button class="wx-rail-btn ${!builtinBrowserOpen && desktopTab === "notes" ? "active" : ""}" data-desktop-tab="notes" title="${tHtml("全局笔记本（跨端同步 Markdown 备忘与 AI 摘录）")}" type="button">
          <span class="wx-rail-icon">${ICON_NOTEBOOK}</span>
          <span class="wx-rail-label">${tHtml("笔记本")}</span>
        </button>
      </div>
      <div class="wx-rail-footer">
        ${supportsMuseCard(state.platform) ? `
          <button id="muse-card-btn" data-open-muse-card class="wx-rail-util-btn" type="button" title="${tHtml("Muse 桌面卡片")}" aria-label="${tHtml("Muse 桌面卡片")}">
            ${ICON_MUSE_CARD}
            <span>${tHtml("卡片")}</span>
          </button>` : ""}
        <button id="sync-btn" class="wx-rail-util-btn" title="${escapeHtml(syncInd ? syncInd.tooltip : t("跨设备多端加密同步"))}" type="button">
          ${ICON_SYNC}
          <span>${tHtml("同步")}</span>
          ${syncInd ? `<i class="sync-rail-dot ${syncInd.dotClass}" aria-hidden="true"></i>` : ""}
        </button>
        <button id="theme-toggle-btn" class="wx-rail-util-btn" title="${tHtml("外观主题：{0}（点击切换）", themeLabelText)}" type="button" data-theme-mode="${escapeHtml(themeMode)}">
          ${themeIconSvg}
          <span>${escapeHtml(themeLabelText)}</span>
        </button>
        <button id="check-update-btn" class="wx-rail-util-btn ${hasUpdate ? "has-update" : ""}" title="${hasUpdate ? t("发现新版本 v{0}（点击更新）", escapeHtml(latestVersion || "")) : t("检查更新")}" type="button">
          ${ICON_UPDATE}
          <span>${hasUpdate ? tHtml("新版") : tHtml("更新")}</span>
          ${hasUpdate ? `<i class="update-dot" aria-hidden="true"></i>` : ""}
        </button>
        <button id="settings-btn" class="wx-rail-util-btn ${state.globalShortcutError ? "has-warn" : ""}" title="${state.globalShortcutError ? escapeHtml(state.globalShortcutError) : t("托盘常驻与全局快捷键设置")}" type="button">
          ${ICON_SETTINGS}
          <span>${tHtml("设置")}</span>
          ${state.globalShortcutError ? `<span class="warn-dot" aria-hidden="true"></span>` : ""}
        </button>
      </div>
    </aside>
    <div id="wx-rail-resizer" class="wx-col-resizer wx-rail-resizer" title="${tHtml("拖拽缩放导航栏宽度（双击恢复默认，拖至最左收起）")}"></div>
  `;
}

export function renderRailFlyoutHtml(
  state: ManagerSnapshot,
  provider: ProviderInfo,
  viewMode: "provider" | "groups"
): string {
  const accounts = state.accounts.filter((a: AccountRecord) => a.providerId === provider.id);
  const title = localizeProviderShortName(provider);
  const rowsHtml =
    accounts.length === 0
      ? `<div class="wx-flyout-empty">${tHtml("暂无账号")}</div>`
      : accounts
          .map((acc) => {
            const active = viewMode === "provider" && !state.activeGroupId && isSameKey(state.activeAccount, acc);
            const av = resolveAccountAvatarUrl(acc);
            const quotaState = resolveQuotaState(acc);
            const presence = resolveAccountPresence(state, acc);
            const summary = buildSidebarQuotaSummary(acc, presence, quotaState);
            const displayAlias = sidebarAccountName(acc);
            return `
              <button class="wx-flyout-item ${active ? "active" : ""}" data-flyout-provider="${escapeHtml(acc.providerId)}" data-flyout-uuid="${escapeHtml(acc.uuid)}" type="button">
                <span class="wx-flyout-avatar">
                  ${av ? `<img src="${escapeHtml(av)}" alt="" />` : `<span>${escapeHtml(computeAvatarText(acc))}</span>`}
                </span>
                <span class="wx-flyout-name" title="${escapeHtml(displayAlias)}">${escapeHtml(displayAlias)}</span>
                ${renderQuotaOrb(acc, summary, "mini")}
              </button>
            `;
          })
          .join("");

  return `
    <div class="wx-flyout-head">
      <span>${escapeHtml(title)} (${accounts.length})</span>
      <button class="wx-flyout-add-btn" data-flyout-add-provider="${escapeHtml(provider.id)}" title="${tHtml("新增 {0} 账号", escapeHtml(title))}" type="button">${ICON_PLUS}</button>
    </div>
    <div class="wx-flyout-list">
      ${rowsHtml}
    </div>
  `;
}
