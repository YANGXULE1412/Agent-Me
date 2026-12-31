/// <reference types="vite/client" />
import { addPluginListener, invoke } from "@tauri-apps/api/core";
import { probePoolNodes } from "./utils/proxyPoolProbe";
import { listen, type EventCallback } from "@tauri-apps/api/event";
import { ensureLocaleLoaded, escapeHtml, getLanguage, setLanguage, t, tBackend, tHtml } from "./i18n";

import "./styles.css";
import {
  CUSTOM_SITE_PRESETS,
  EXTERNAL_AGENT_PRESETS,
  GROUP_SKILL_PRESETS,
  ICON_BOLT,
  ICON_CHAT_BUBBLE,
  ICON_CONTACTS,
  ICON_COPY,
  ICON_DASHBOARD,
  ICON_EDIT,
  ICON_EXPORT,
  ICON_GLOBE,
  ICON_GROUP,
  ICON_HISTORY,
  ICON_ME,
  ICON_MORE_DOTS,
  ICON_NOTEBOOK_SM,
  ICON_PIN,
  ICON_PLUS,
  ICON_POOL_RAIL,
  ICON_PROXY_STATUS,
  ICON_REFRESH,
  ICON_SEARCH,
  ICON_SETTINGS,
  ICON_SIDEBAR_TOGGLE,
  ICON_SYNC,
  ICON_TEMPLATE,
  ICON_THEME_DARK,
  ICON_THEME_LIGHT,
  ICON_THEME_SYSTEM,
  ICON_TRASH,
  ICON_UPDATE,
  ICON_USER_PLUS,
  ICON_WIN_CLOSE,
  ICON_WIN_MAX,
  ICON_WIN_MIN,
  renderAppLogoSvg,
} from "./constants/ui";
import { renderRailPanel } from "./views/railPanel";
import { bindLocalControls, hasLocalReview, refreshLocalControls } from "./views/localControls";
import { renderGroupsPanel } from "./views/groupsPanel";
import { directTeamOrigin, makeTeamDraft, teamChannelIssue, type TeamDraft, type TeamOrigin } from "./utils/teamwork";
import { bindTeamDialog, cancelTeamPlanning, documentDraft, hasLocalTeamTasks, localTaskHtml, prepareTeamDocuments } from "./views/teamActions";
import { bindTeamTasks, renderTeamDialog } from "./views/teamwork";
import { networkAccounts, renderMuseNetwork } from "./views/museNetwork";
import { isPreviewDocument, previewDocument } from "./utils/documentPreview";
import { renderPoolsPanel, routeStatusText } from "./views/poolsPanel";
import { buildDirectHandoverContext } from "./utils/handover";
import { AccountRouteChecks, canRestoreRoute, poolRevision, proxyHealthKey, routeChoice, sameAccountRoute, type RouteChoice } from "./utils/routeChecks";
import {
  applyChatStreamDelta,
  isCurrentStreamDelta,
  reconcileHistory,
  restoreSwitchHistory,
  type AccountSwitchReply,
} from "./utils/accountSwitch";
import { GROUP_WORKFLOW_PRESETS, formatGroupRoundArchiveMarkdown } from "./views/groupWorkflowPresets";
import { initMobileTouchGestures } from "./utils/mobileGestures";
import { PageTranslation } from "./utils/pageTranslation";
import {
  shouldTriggerBuiltinBrowserControl,
  renderBuiltinBrowserSidePane,
  renderMuseTabActivities,
  patchBuiltinBrowserStatusDom,
  patchBuiltinBrowserTabsDom,
} from "./views/builtinBrowserPane";
import {
  buildRoutePickerPopoverHtml,
  isFreshNodeLatency,
  isUsableNodeLatency,
  loadNodeLatencyCache,
  poolNodesToTest,
  reconcilePoolMeasurements,
  recordPoolNodeLatencies,
} from "./views/routePicker";
import type {
  AccountProxyHealthResult,
  ChatFilterPill,
  DesktopSidebarLayout,
  DirectDraftAttachment,
  DirectShellConfig,
  GlobalSearchHit,
  MobileTab,
  ModalMode,
  ProxyPoolNodeTestResult,
  ProxyPoolSubLatency,
  QuotaStatus,
  SettingsTab,
  XiaodouQrState,
} from "./state/uiTypes";
import {
  ACCOUNT_REMARK_PRESETS,
  computeAvatarText,
  findAccountPageError,
  findAccountRecord,
  findExternalAgent,
  formatAccountEmail,
  formatBytes,
  formatChatDividerTime,
  formatGroupPickerHint,
  formatProgressSummary,
  formatReviewStageChain,
  formatShortTime,
  getChatActivity,
  getLatestRoundCompletedReplies,
  groupByMemberCategory,
  groupHasNeedsAuth,
  isAccountGroupEligible,
  isExternalProviderId,
  isMobilePlatform,
  isSameKey,
  localizeAccountAlias,
  matchesAccountSearch,
  sidebarAccountName,
  localizeProviderName,
  localizeProviderShortName,
  parseCueRoleUuid,
  renderCategoryIcon,
  redactProxyCredentialsInText,
  renderMemberAvatarNode,
  renderProviderLogo,
  renderUserAvatarHtml,
  resolveAccountAvatarUrl,
  resolveAccountKeepReadyBadge,
  resolveGroupMessageSenderName,
  resolveMemberCategory,
  resolveMemberMeta,
  sameAccountKey,
  sanitizeProxyDisplay,
  shouldShowChatTimeDivider,
  supportsAccountProxy,
} from "./utils/accountHelpers";
import {
  extractComposerAtMentions,
  formatConversationMarkdown,
  formatDisambiguatedMentionLabel,
  highlightSearchMatchesInHtml,
  isAsciiWordChar,
  memberProviderTag,
  renderCollapsibleAssistantMarkdown,
  renderMessageTextWithMentions,
  stripNoteActionBlocksForDisplay,
} from "./utils/markdown";
import {
  computeMediaImgDisplaySize,
  base64ToUint8Array,
  fetchCachedMediaPayload,
  getOrCreateMediaBlobUrl,
  hydrateCachedMediaElements,
  isSafeExternalHttpUrl,
  mediaImageDimensions,
  mediaObjectUrlCache,
  pdfPreviewPagesCache,
  renderMessageMediaHtml,
  renderPdfPagesFromBase64,
  renderPdfPagesFromUrl,
  setActiveMediaPreviewKeyProvider,
} from "./utils/media";
import {
  buildSidebarQuotaSummary,
  compareAccountAvailability,
  findBestAvailableAccount,
  formatCookieExpiry,
  quotaDetailDisplay,
  formatShortResetText,
  renderMobileQuotaCaption,
  renderPresencePip,
  renderQuotaDetailPanel,
  renderQuotaOrb,
  renderQuotaTime,
  renderReadinessPip,
  refreshQuotaTimes,
  resolveAccountPresence,
  resolveAccountReadinessPip,
  resolveQuotaState,
} from "./utils/quota";
import { countDashboardAlerts, searchAllMessages } from "./utils/search";
import {
  ensureNotifyAudioContext,
  invalidateCachedCustomReplySound,
  playReplyNotificationSound,
  resolveReplySoundPreset,
  setSoundSettingsProvider,
} from "./utils/sound";
import {
  clearUnreadForActiveSelection as clearUnreadForActiveSelectionBase,
  clearUnreadForTarget,
  getUnreadCount,
  incrementUnreadForTarget,
  renderUnreadBadgeHtml,
  totalUnreadCount,
  unreadKeyForAccount,
  unreadKeyForGroup,
} from "./utils/unread";
import type {
  AccountHealthCheckReport,
  AccountKey,
  AccountMetaPatchEvent,
  AccountRecord,
  AccountUsageMetricsSummary,
  AiReplyNotificationPayload,
  BuiltinBrowserEvent,
  BuiltinBrowserNavEvent,
  BuiltinBrowserRecoverableTab,
  BuiltinBrowserSelectionEvent,
  BuiltinBrowserState,
  BuiltinBrowserTabInfo,
  ChatStreamDeltaEvent,
  CueDirectChatRecord,
  DesktopMemorySummary,
  DirectChatTopic,
  HealthCheckSuggestedAction,
  McpClientServerRecord,
  McpToolApprovalItem,
  McpToolInfo,
  MuseApprovalLogEntry,
  MuseApprovalMode,
  MuseApprovalStateResponse,
  SharedIncomingPayload,
  DirectUploadAttachment,
  DownloadNoticeEvent,
  ExternalAgentKind,
  ExternalAgentRecord,
  ExportSyncBundleResponse,
  GroupChatMessage,
  GroupChatRecord,
  GroupWorkflowMode,
  ImChannelConfig,
  ImChannelKind,
  ImChannelReplyMode,
  ImChannelRuntimeStatus,
  ImChannelSaveResponse,
  ImChannelTargetKind,
  ImWechatQrPollResult,
  ImWechatQrStartResult,
  ImportSyncBundleResponse,
  InstallUpdateOutcome,
  CloudSyncConfigQrResult,
  CloudSyncProvider,
  CloudSyncPushResult,
  CloudSyncTestResult,
  LanSyncShareInfo,
  LocalClashControllerInfo,
  LocalClashDiscoveryResult,
  ManagerSnapshot,
  MuseBrowserPluginConfig,
  MuseBrowserPluginStatus,
  NotificationClickTarget,
  PromptTemplate,
  ProviderId,
  ProviderInfo,
  ProxyPool,
  ProxyTestResult,
  ScanQrResult,
  ScheduledTaskRecord,
  SelfHostedDeviceInfo,
  SiteAdaptersSnapshot,
  SubscriptionNode,
  ThemeMode,
  UpdateCheckResult,
  UpdateProgressEvent,
} from "./types";

const proxyHealthMap = new Map<string, AccountProxyHealthResult>();
const routeChecks = new AccountRouteChecks();
const switchedRoutes = new Map<string, { previous: RouteChoice; timer: number; rechecked: boolean }>();
const routeRecheckTimers = new Map<string, number>();

function scheduleRouteHealthRecheck(acc: AccountRecord): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  if (!acc.proxyPoolId && !acc.proxyUrl) return;
  const key = proxyHealthKey(acc.providerId, acc.uuid);
  if (switchedRoutes.has(key) || proxyHealthMap.has(key)) return;
  window.clearTimeout(routeRecheckTimers.get(key));
  const timer = window.setTimeout(() => {
    routeRecheckTimers.delete(key);
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    const current = findAccountRecord(snapshot, acc);
    if (!current || (!current.proxyPoolId && !current.proxyUrl)) return;
    if (switchedRoutes.has(key) || proxyHealthMap.has(key)) return;
    void refreshProxyHealth(current.providerId, current.uuid);
  }, 450);
  routeRecheckTimers.set(key, timer);
}

function refreshMissingProxyHealthForAllProviders(state: ManagerSnapshot | null): void {
  if (!state || isMobilePlatform(state.platform)) return;
  const pids = new Set<ProviderId>();
  for (const a of state.accounts) {
    if (
      (a.proxyPoolId || a.proxyUrl) &&
      !proxyHealthMap.has(proxyHealthKey(a.providerId, a.uuid))
    ) {
      pids.add(a.providerId);
    }
  }
  pids.forEach((pid) => {
    void refreshProxyHealth(pid);
  });
}

function forgetRouteSwitch(key: string): void {
  window.clearTimeout(switchedRoutes.get(key)?.timer);
  switchedRoutes.delete(key);
}

function syncRouteChecks(state: ManagerSnapshot): void {
  if (state.proxyPools !== lastMeasuredPools) {
    lastMeasuredPools = state.proxyPools;
    reconcilePoolMeasurements(state.proxyPools ?? [], poolsNodeLatencyMap, poolTestProgress);
  }
  routeChecks.sync(state, (key, resolved) => {
    proxyHealthMap.delete(key);
    poolsAccountIpResultMap.delete(key);
    const saved = switchedRoutes.get(key);
    if (resolved && saved && !saved.rechecked) {
      saved.rechecked = true;
      queueMicrotask(() => {
        if (switchedRoutes.get(key) !== saved || !snapshot) return;
        const current = findAccountRecord(snapshot, resolved);
        if (current && sameAccountRoute(current, resolved)) void verifyRouteSwitch(saved.previous, current, true);
        else forgetRouteSwitch(key);
      });
    } else {
      forgetRouteSwitch(key);
      const targetAcc =
        resolved ??
        state.accounts.find((a) => proxyHealthKey(a.providerId, a.uuid) === key);
      if (targetAcc) scheduleRouteHealthRecheck(targetAcc);
    }
  });
}

function renderRouteVerification(state: ManagerSnapshot, acc: AccountRecord): string {
  const key = proxyHealthKey(acc.providerId, acc.uuid);
  const previous = switchedRoutes.get(key)?.previous;
  if (!previous) return "";
  const result = proxyHealthMap.get(key);
  const text = routeStatusText(state, acc, result, musePluginStatus);
  const canUndo = canRestoreRoute(state, previous);
  const resultClass = !result ? "checking" : result.targetBlocked ? "warn" : result.ok ? "ok" : "err";
  return `<div class="wx-pools-status wx-route-check ${resultClass}" role="status">
    <span data-route-check="${escapeHtml(key)}">${escapeHtml(text)}</span>
    ${canUndo ? `<button type="button" class="mini-btn" data-restore-route="${escapeHtml(key)}" ${poolsAssigningAccountKey ? "disabled" : ""}>${tHtml("切回原线路")}</button>` : ""}
  </div>`;
}

function patchRouteStates(): void {
  if (!snapshot || !switchedRoutes.size) return;
  const state = snapshot;
  document.querySelectorAll<HTMLElement>("[data-route-check]").forEach((el) => {
    const key = el.dataset.routeCheck!;
    const acc = state.accounts.find((a) => proxyHealthKey(a.providerId, a.uuid) === key);
    if (acc && switchedRoutes.has(key)) {
      const next = routeStatusText(state, acc, proxyHealthMap.get(key), musePluginStatus);
      if (el.textContent !== next) el.textContent = next;
    }
  });
}

async function verifyRouteSwitch(previous: RouteChoice, acc: AccountRecord, recheck = false): Promise<void> {
  if (!snapshot) return;
  syncRouteChecks(snapshot);
  const { providerId, uuid } = acc;
  const key = proxyHealthKey(providerId, uuid);
  const check = routeChecks.beginManual(acc);
  if (!recheck) {
    forgetRouteSwitch(key);
    const timer = window.setTimeout(() => {
      forgetRouteSwitch(key);
      if (document.querySelector(`[data-route-check="${CSS.escape(key)}"]`)) rerenderPreservingScroll();
    }, 3 * 60_000);
    switchedRoutes.set(key, { previous: routeChoice(previous), timer, rechecked: false });
  }
  proxyHealthMap.delete(key);
  poolsAccountIpResultMap.delete(key);
  rerenderPreservingScroll();
  try {
    const verifyDirect = !acc.proxyPoolId && !acc.proxyUrl && !acc.proxyViaRelay;
    const rows = await invoke<AccountProxyHealthResult[]>("check_accounts_proxy_health", {
      providerId, accountUuid: uuid, verifyDirect,
    });
    if (!check.isCurrent()) return;
    const result = rows.find((r) => r.providerId === providerId && r.uuid === uuid);
    if (!result || (!result.configured && (!verifyDirect || (result.ok && result.latencyMs == null)))) {
      throw new Error(t("线路未就绪"));
    }
    proxyHealthMap.set(key, result);
  } catch (error) {
    if (!check.isCurrent()) return;
    proxyHealthMap.set(key, { providerId, uuid, configured: Boolean(acc.proxyPoolId || acc.proxyUrl),
      ok: false, latencyMs: null, message: redactProxyCredentialsInText(String(error)) });
  } finally {
    check.finish();
  }
  if (!snapshot || !check.isCurrent()) return;
  const current = findAccountRecord(snapshot, acc);
  if (!current || !sameAccountRoute(current, acc)) return;
  rerenderPreservingScroll();
  if (!document.querySelector(`[data-route-check="${CSS.escape(key)}"]`)) {
    showInlineNotice(`${current.alias} · ${routeStatusText(snapshot, current, proxyHealthMap.get(key), musePluginStatus)}`);
  }
}

function resolvePoolNodeDisplayName(pool: ProxyPool, nodeId: string | null | undefined): string | null {
  const clean = (nodeId ?? "").trim();
  if (!clean) return null;
  if (clean.startsWith("manual:")) {
    return sanitizeProxyDisplay(clean.slice("manual:".length));
  }
  const found = (pool.subscriptionNodes ?? []).find((n) => n.enabled && !n.unsupported && n.id === clean);
  return found ? found.name : null;
}

function resolveAccountPoolSummary(
  snapshot: ManagerSnapshot,
  acc: AccountRecord
): {
  poolName: string;
  pinnedNodeName: string | null;
  resolvedNodeName: string | null;
  isAuto: boolean;
  rotating: boolean;
  hasInvalidPinnedNode?: boolean;
  failoverActive?: boolean;
} | null {
  if (!acc.proxyPoolId) return null;
  const pool = (snapshot.proxyPools ?? []).find((pl) => pl.id === acc.proxyPoolId);
  if (!pool) return null;
  const rawPinnedId = (acc.proxyPoolNodeId ?? "").trim();
  const pinnedNodeName = resolvePoolNodeDisplayName(pool, rawPinnedId);
  const hasInvalidPinnedNode = Boolean(rawPinnedId && !pinnedNodeName);
  const activeRoute = (snapshot.activeRoutes ?? []).find(
    (r) => r.providerId === acc.providerId && r.uuid === acc.uuid && r.poolId === pool.id
  );
  const liveNodeName =
    activeRoute?.displayLabel.startsWith(`${pool.name} · `)
      ? activeRoute.displayLabel.slice(`${pool.name} · `.length)
      : null;
  const resolvedNodeName = hasInvalidPinnedNode
    ? null
    : (liveNodeName ?? pinnedNodeName);
  return {
    poolName: pool.name,
    pinnedNodeName,
    resolvedNodeName,
    isAuto: !rawPinnedId,
    rotating: !rawPinnedId && Boolean(pool.dynamicRotating),
    hasInvalidPinnedNode,
    failoverActive: activeRoute?.failoverActive ?? false,
  };
}

function mergeSubscriptionNodesById(
  prevNodes: SubscriptionNode[] | null | undefined,
  fetchedNodes: SubscriptionNode[],
  defaultEnabledFn: (node: SubscriptionNode, index: number) => boolean
): SubscriptionNode[] {
  const prevEnabledMap = new Map((prevNodes ?? []).map((n) => [n.id, n.enabled]));
  return fetchedNodes.map((n, idx) => {
    const prev = prevEnabledMap.get(n.id);
    return {
      ...n,
      enabled: prev !== undefined ? prev : defaultEnabledFn(n, idx),
    };
  });
}

function resolveProxyPoolTestProviderId(
  selected: AccountKey[],
  fallback: ProviderId,
  isSubTab: boolean,
  providers: ProviderInfo[]
): ProviderId {
  if (selected.length > 0) {
    const overseas = selected.find((a) => a.providerId !== "xiaodou");
    return overseas ? overseas.providerId : selected[0].providerId;
  }
  if (isSubTab && fallback === "xiaodou") {
    const overseasProvider = providers.find((p) => p.id !== "xiaodou");
    return overseasProvider ? overseasProvider.id : fallback;
  }
  return fallback;
}

function proxyDotDisplay(item: AccountProxyHealthResult): { dotCls: string; dotTitle: string } {
  if (item.targetBlocked) {
    return {
      dotCls: "is-mid",
      dotTitle: item.message || t("代理已连通，目标站受限"),
    };
  }
  if (!item.ok) return { dotCls: "is-err", dotTitle: item.message || t("代理异常") };
  const latency = typeof item.latencyMs === "number" ? `${t("代理延迟")} ${item.latencyMs}ms` : t("代理正常");
  return {
    dotCls: typeof item.latencyMs === "number" && item.latencyMs < 1200 ? "is-fast" : "is-mid",
    dotTitle: item.routeLabel ? `${item.routeLabel} · ${latency}` : latency,
  };
}

function patchProxyHealthDotsInDom(list: AccountProxyHealthResult[]): void {
  if (list.length === 0) return;
  for (const item of list) {
    const sel = `.wx-chat-row[data-provider-id="${CSS.escape(item.providerId)}"][data-switch-uuid="${CSS.escape(item.uuid)}"]`;
    const row = document.querySelector<HTMLElement>(sel);
    if (!row) continue;
    const top = row.querySelector<HTMLElement>(".wx-chat-top");
    if (!top) continue;
    const existing = top.querySelector<HTMLElement>(".wx-proxy-dot");
    if (!item.configured) {
      existing?.remove();
      continue;
    }
    const { dotCls, dotTitle } = proxyDotDisplay(item);
    if (existing) {
      existing.className = `wx-proxy-dot ${dotCls}`;
      existing.title = dotTitle;
    } else {
      const span = document.createElement("span");
      span.className = `wx-proxy-dot ${dotCls}`;
      span.title = dotTitle;
      const nameEl = top.querySelector(".wx-chat-name");
      if (nameEl) {
        nameEl.insertAdjacentElement("afterend", span);
      } else {
        top.prepend(span);
      }
    }
  }
}

async function refreshProxyHealth(providerId: ProviderId, accountUuid?: string): Promise<void> {
  if (!snapshot) return;
  const checks = new Map(snapshot.accounts
    .filter((a) => a.providerId === providerId && (!accountUuid || a.uuid === accountUuid) && (a.proxyPoolId || a.proxyUrl))
    .filter((a) => routeChecks.canRefresh(a) && !switchedRoutes.has(proxyHealthKey(a.providerId, a.uuid)))
    .map((a) => [a.uuid, routeChecks.begin(a)]));
  if (!checks.size) return;
  try {
    const results = await invoke<AccountProxyHealthResult[]>("check_accounts_proxy_health", {
      providerId, accountUuid: accountUuid ?? null,
    });
    const list = results.filter((item) => item.providerId === providerId && checks.get(item.uuid)?.());
    if (!list.length) return;
    for (const item of list) {
      proxyHealthMap.set(proxyHealthKey(item.providerId, item.uuid), item);
    }
    if (modal.kind === "none" && !isMobilePlatform(snapshot.platform)) {
      if (desktopDrawerOpen) {
        rerenderPreservingScroll();
      } else {
        patchProxyHealthDotsInDom(list);
      }
    }
  } catch (err) {
    if (accountUuid && checks.get(accountUuid)?.()) showInlineNotice(redactProxyCredentialsInText(String(err)));
  }
}

async function testSavedAccountRoute(acc: AccountRecord, source: "pools" | "drawer"): Promise<void> {
  const key = proxyHealthKey(acc.providerId, acc.uuid);
  const check = routeChecks.beginManual(acc);
  try {
    const res = await invoke<ProxyTestResult>("test_account_proxy", {
      providerId: acc.providerId,
      proxyUrl: acc.proxyPoolId ? "" : (acc.proxyUrl ?? ""),
      accountUuid: acc.uuid,
      proxyPoolId: acc.proxyPoolId ?? null,
      proxyPoolNodeId: acc.proxyPoolNodeId ?? null,
      proxyViaRelay: Boolean(acc.proxyViaRelay),
    }).catch((err): ProxyTestResult => ({
      ok: false, latencyMs: 0, statusCode: null, targetHost: "", usedProxy: false,
      message: redactProxyCredentialsInText(String(err)),
    }));
    if (!check.isCurrent()) return;
    proxyHealthMap.set(key, {
      providerId: acc.providerId,
      uuid: acc.uuid,
      configured: Boolean(acc.proxyPoolId || acc.proxyUrl),
      ok: res.ok,
      latencyMs: res.ok ? res.latencyMs : null,
      targetBlocked: res.targetBlocked,
      message: redactProxyCredentialsInText(res.message),
      routeLabel: res.routeLabel ?? proxyHealthMap.get(key)?.routeLabel,
    });
    // This measures an account's service endpoint, not the pool's delay probe.
    if (source === "pools") {
      poolsAccountIpResultMap.set(key, res);
    } else {
      poolsAccountIpResultMap.delete(key);
    }
  } finally {
    check.finish();
  }
}

const groupApprovalInputDrafts: Record<string, string> = {};

setActiveMediaPreviewKeyProvider(() =>
  modal.kind === "media-preview" ? modal.localPath || modal.url : ""
);

let directTopicsOpen = false;
let pendingScrollMessageId: string | null = null;
let dashboardProviderFilter = "all";
let dashboardStatusFilter: "all" | "alerts" | "available" = "all";
let dashboardRefreshingAll = false;

function clearUnreadForActiveSelection(state: ManagerSnapshot | null): boolean {
  return clearUnreadForActiveSelectionBase(state, viewMode);
}

let cueStageBusy = false;
let cueTokenDraft = "";
let cueStageError = "";
let cueShowTokenPaste = false;
let cueDirectSending = false;
let failedDirectRetry: { providerId: ProviderId; uuid: string; draftKey: string; text: string } | null = null;
let failedGroupRetry: { groupId: string; text: string } | null = null;
let dotCallbackDraft = "";
let dotShowManualPaste = false;
let xiaodouQrState: XiaodouQrState | null = null;
let xiaodouQrPollTimer: number | null = null;
let xiaodouQrPollingInflight = false;
let xiaodouCookieDraft = "";
let xiaodouLoginTab: "sms" | "qr" | "cookie" = "sms";
let xiaodouSmsHint = "";

function clearXiaodouAuthDrafts(): void {
  stopXiaodouQrPolling();
  xiaodouQrState = null;
  xiaodouCookieDraft = "";
  xiaodouSmsHint = "";
}

function stopXiaodouQrPolling(): void {
  if (xiaodouQrPollTimer !== null) {
    window.clearInterval(xiaodouQrPollTimer);
    xiaodouQrPollTimer = null;
  }
  xiaodouQrPollingInflight = false;
}

async function loadXiaodouQrCode(uuid: string): Promise<void> {
  stopXiaodouQrPolling();
  xiaodouQrState = {
    uuid,
    token: "",
    qrDataUrl: "",
    status: "loading",
  };
  rerenderPreservingScroll();
  try {
    const res = await invoke<{ token: string; qrDataUrl: string; expireTime: number }>(
      "start_xiaodou_qr_login",
      { uuid }
    );
    if (xiaodouQrState?.uuid !== uuid) return;
    xiaodouQrState = {
      uuid,
      token: res.token,
      qrDataUrl: res.qrDataUrl,
      status: "new",
    };
    rerenderPreservingScroll();
  } catch (err) {
    if (xiaodouQrState?.uuid !== uuid) return;
    xiaodouQrState = {
      uuid,
      token: "",
      qrDataUrl: "",
      status: "error",
      message: String(err),
    };
    rerenderPreservingScroll();
  }
}

function ensureXiaodouQrLifecycle(
  target:
    | {
        providerId: ProviderId;
        uuid: string;
        account?: AccountRecord;
      }
    | null
): void {
  const needsQr = Boolean(
    target &&
      target.providerId === "xiaodou" &&
      target.account &&
      target.account.authState !== "authenticated" &&
      xiaodouLoginTab === "qr"
  );
  if (!needsQr || !target) {
    stopXiaodouQrPolling();
    return;
  }
  const uuid = target.uuid;
  if (!xiaodouQrState || xiaodouQrState.uuid !== uuid) {
    void loadXiaodouQrCode(uuid);
    return;
  }
  if (xiaodouQrState.status !== "new" && xiaodouQrState.status !== "scanned") {
    stopXiaodouQrPolling();
    return;
  }
  if (xiaodouQrPollTimer !== null) {
    return;
  }
  xiaodouQrPollTimer = window.setInterval(async () => {
    if (
      xiaodouQrPollingInflight ||
      !xiaodouQrState ||
      xiaodouQrState.uuid !== uuid ||
      !xiaodouQrState.token ||
      (xiaodouQrState.status !== "new" && xiaodouQrState.status !== "scanned")
    ) {
      return;
    }
    xiaodouQrPollingInflight = true;
    const tok = xiaodouQrState.token;
    try {
      const res = await invoke<{
        status: "new" | "scanned" | "confirmed" | "expired" | "refused" | "error";
        message?: string | null;
        snapshot?: ManagerSnapshot | null;
      }>("poll_xiaodou_qr_login", { uuid, token: tok });
      if (!xiaodouQrState || xiaodouQrState.uuid !== uuid || xiaodouQrState.token !== tok) {
        return;
      }
      if (res.status === "confirmed") {
        clearXiaodouAuthDrafts();
        cueStageError = "";
        if (res.snapshot) {
          snapshot = res.snapshot;
        }
        rerenderPreservingScroll();
        return;
      }
      const changed =
        xiaodouQrState.status !== res.status ||
        (xiaodouQrState.message ?? "") !== (res.message ?? "");
      xiaodouQrState.status = res.status;
      if (res.message !== undefined) {
        xiaodouQrState.message = res.message ?? undefined;
      }
      if (res.status === "expired" || res.status === "refused" || res.status === "error") {
        stopXiaodouQrPolling();
      }
      if (changed) {
        rerenderPreservingScroll();
      }
    } catch (err) {
      stopXiaodouQrPolling();
      if (xiaodouQrState && xiaodouQrState.uuid === uuid) {
        xiaodouQrState.status = "error";
        xiaodouQrState.message = String(err);
        rerenderPreservingScroll();
      }
    } finally {
      xiaodouQrPollingInflight = false;
    }
  }, 2000);
}
let harkStageBusy = false;
let harkStageError = "";
let harkCookieDraft = "";
let harkCookieDetailsOpen = false;
let oauthWaitingStartedKey = "";
let oauthWaitingStartedAtMs = 0;
let oauthWaitingTimer: number | undefined;

function clearOAuthWaitingTimer(): void {
  if (oauthWaitingTimer !== undefined) {
    window.clearInterval(oauthWaitingTimer);
    oauthWaitingTimer = undefined;
  }
}

function formatOAuthWaitingElapsed(): string {
  const secs = oauthWaitingStartedAtMs > 0 ? Math.max(0, Math.floor((Date.now() - oauthWaitingStartedAtMs) / 1000)) : 0;
  if (secs >= 60) {
    return t("已等待 {0} 分 {1} 秒", Math.floor(secs / 60), secs % 60);
  }
  return t("已等待 {0} 秒", secs);
}

function syncOAuthWaitingElapsed(state: ManagerSnapshot | null): void {
  let nextKey = "";
  if (state) {
    if (
      state.selectedProviderId === "hark" &&
      state.activeAccount?.providerId === "hark" &&
      state.harkBrowserWaitingUuid &&
      state.harkBrowserWaitingUuid === state.activeAccount.uuid
    ) {
      nextKey = `hark:${state.harkBrowserWaitingUuid}`;
    } else if (
      state.activeAccount?.providerId === "dot" &&
      state.dotBrowserWaitingUuid &&
      state.dotBrowserWaitingUuid === state.activeAccount.uuid
    ) {
      nextKey = `dot:${state.dotBrowserWaitingUuid}`;
    }
  }
  if (!nextKey) {
    if (oauthWaitingStartedKey || oauthWaitingTimer !== undefined) {
      clearOAuthWaitingTimer();
      oauthWaitingStartedKey = "";
      oauthWaitingStartedAtMs = 0;
      harkCookieDraft = "";
      harkCookieDetailsOpen = false;
    }
    return;
  }
  if (nextKey !== oauthWaitingStartedKey) {
    clearOAuthWaitingTimer();
    oauthWaitingStartedKey = nextKey;
    oauthWaitingStartedAtMs = Date.now();
    harkCookieDraft = "";
    harkCookieDetailsOpen = false;
    oauthWaitingTimer = window.setInterval(() => {
      const el = document.querySelector<HTMLElement>("#oauth-waiting-elapsed");
      if (el) {
        el.textContent = formatOAuthWaitingElapsed();
      } else if (!oauthWaitingStartedKey) {
        clearOAuthWaitingTimer();
      }
    }, 1000);
  }
}
let directSearchOpen = false;
let directSearchQuery = "";
let groupSearchOpen = false;
let groupSearchQuery = "";
const MAX_CHAT_VIEW_STATE_ENTRIES = 80;
const CHAT_WINDOW_PAGE_SIZE = 40;
const chatRenderLimitByKey = new Map<string, number>();
function ensureMessageInRenderWindow(
  key: string,
  messages: readonly { id: string }[],
  targetMsgId: string
): void {
  const idx = messages.findIndex((m) => m.id === targetMsgId);
  if (idx < 0) return;
  const needed = messages.length - idx + 8;
  if (needed > getChatRenderLimit(key, messages)) {
    setChatRenderLimit(key, needed);
  }
}
function capMapSize<K, V>(map: Map<K, V>, maxEntries = MAX_CHAT_VIEW_STATE_ENTRIES): void {
  while (map.size > maxEntries) {
    const oldest = map.keys().next().value;
    if (oldest === undefined) break;
    map.delete(oldest);
  }
}
function setChatRenderLimit(key: string, limit: number): void {
  chatRenderLimitByKey.delete(key);
  chatRenderLimitByKey.set(key, limit);
  capMapSize(chatRenderLimitByKey);
}
function getChatRenderLimit(key: string, messages?: readonly { id: string }[]): number {
  const limit = chatRenderLimitByKey.get(key) ?? CHAT_WINDOW_PAGE_SIZE;
  const anchor = chatScrollStates[key]?.anchor;
  if (!messages || !anchor || messages.length <= limit || forceChatScrollBottomKeys.has(key)) return limit;
  // Don't evict the message being read when the next reply pushes it off the page.
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].id === anchor.id) return Math.max(limit, messages.length - i);
  }
  return limit;
}
let searchInputDebounceTimer: number | null = null;
function cancelDebouncedSearchRender(): void {
  if (searchInputDebounceTimer !== null) {
    window.clearTimeout(searchInputDebounceTimer);
    searchInputDebounceTimer = null;
  }
}
function scheduleDebouncedSearchRender(ev: Event, applyQuery: () => void): void {
  applyQuery();
  cancelDebouncedSearchRender();
  const ie = ev as InputEvent;
  if (ie.isComposing || isImeComposing) {
    deferredFullRenderAfterIme = true;
    return;
  }
  searchInputDebounceTimer = window.setTimeout(() => {
    searchInputDebounceTimer = null;
    if (isImeComposing) {
      deferredFullRenderAfterIme = true;
      return;
    }
    rerenderPreservingScroll();
  }, 120);
}
let drawerDiagTestingKey: string | null = null;
async function openAddModalForProvider(targetPid: ProviderId): Promise<void> {
  await setModal({
    kind: "add",
    providerId: targetPid,
    draft: "",
    proxyDraft: "",
    proxyViaRelayDraft: false,
    proxyPoolIdDraft: "",
    proxyPoolNodeIdDraft: "",
    timezoneDraft: "",
    cookieDraft: "",
  });
}
async function runLocalClashDiscovery(): Promise<void> {
  if (poolsClashDiscovering) return;
  poolsClashDiscovering = true;
  poolsClashError = "";
  rerenderPreservingScroll();
  try {
    poolsClashDiscovery = await invoke<LocalClashDiscoveryResult>(
      "discover_local_clash_sources",
      {
        controllerUrl: poolsClashControllerUrlDraft.trim() || null,
        secret: poolsClashSecretDraft.trim() || null,
      }
    );
    if (poolsClashDiscovery.controller?.controllerUrl && !poolsClashControllerUrlDraft.trim()) {
      poolsClashControllerUrlDraft = poolsClashDiscovery.controller.controllerUrl;
    }
  } catch (err) {
    poolsClashError = String(err);
  } finally {
    poolsClashDiscovering = false;
    rerenderPreservingScroll();
  }
}
const cueDirectDrafts: Record<string, string> = {};
const directAttachedFiles: Record<string, DirectDraftAttachment[]> = {};

const syncingMsgIds = new Set<string>();

const THEME_STORAGE_KEY = "maam_theme_mode";
const systemDarkQuery = window.matchMedia("(prefers-color-scheme: dark)");
let themeMode: ThemeMode = loadSavedThemeMode();
let nativeLanguageUpdate = Promise.resolve();

function syncNativeLanguage(): Promise<void> {
  const language = getLanguage();
  nativeLanguageUpdate = nativeLanguageUpdate
    .then(() => invoke<void>("set_app_language", { language }))
    .catch(() => {});
  return nativeLanguageUpdate;
}

function loadSavedThemeMode(): ThemeMode {
  try {
    const raw = localStorage.getItem(THEME_STORAGE_KEY);
    if (raw === "light" || raw === "dark" || raw === "system") {
      return raw;
    }
  } catch {
    // ignore storage errors
  }
  return "system";
}

function effectiveTheme(): "light" | "dark" {
  if (themeMode === "system") {
    return systemDarkQuery.matches ? "dark" : "light";
  }
  return themeMode;
}

function applyTheme(): void {
  const effective = effectiveTheme();
  document.documentElement.dataset.theme = effective;
  void invoke("set_app_theme", {
    mode: themeMode,
    effectiveDark: effective === "dark",
  }).catch(() => {});
}

function themeLabel(mode: ThemeMode): string {
  if (mode === "dark") return t("深色");
  if (mode === "light") return t("浅色");
  return t("跟随");
}

function themeIcon(mode: ThemeMode): string {
  if (mode === "dark") return ICON_THEME_DARK;
  if (mode === "light") return ICON_THEME_LIGHT;
  return ICON_THEME_SYSTEM;
}

function cycleThemeMode(): void {
  themeMode = themeMode === "system" ? "light" : themeMode === "light" ? "dark" : "system";
  try {
    localStorage.setItem(THEME_STORAGE_KEY, themeMode);
  } catch {
    // ignore storage errors
  }
  applyTheme();
  rerenderPreservingScroll();
}

applyTheme();
systemDarkQuery.addEventListener("change", () => {
  if (themeMode === "system") {
    applyTheme();
    if (snapshot) {
      rerenderPreservingScroll();
    }
  }
});

let snapshot: ManagerSnapshot | null = null;
setSoundSettingsProvider(() => snapshot?.settings ?? null);
let hoverPrewarmTimer: number | null = null;

function clearHoverPrewarmTimer(): void {
  if (hoverPrewarmTimer !== null) {
    window.clearTimeout(hoverPrewarmTimer);
    hoverPrewarmTimer = null;
  }
}

let modal: ModalMode = { kind: "none" };
const activeStreamingAccountKeys = new Map<string, number>();
let latestModalOpeners: {
  openDashboard: (
    tab?: "overview" | "metrics" | "tasks",
    force?: boolean,
    initialExpandedMonitorDiffId?: string | null
  ) => Promise<void>;
  openProxyPool: (initialPoolId?: string, force?: boolean) => Promise<void>;
  openSettings: (tab?: SettingsTab, force?: boolean) => Promise<void>;
  openPromptTemplates: (force?: boolean) => Promise<void>;
  openBuiltinBrowser: () => Promise<void>;
  openSync: () => Promise<void>;
} | null = null;

const BB_WIDTH_STORAGE_KEY = "maam_bb_width_pct_v1";

function loadSavedBbWidthPct(): number {
  try {
    const raw = Number(localStorage.getItem(BB_WIDTH_STORAGE_KEY) || "50");
    if (Number.isFinite(raw)) {
      return Math.min(70, Math.max(30, Math.round(raw * 10) / 10));
    }
  } catch {
  }
  return 50;
}

let builtinBrowserOpen = false;
let builtinBrowserWidthPct = loadSavedBbWidthPct();
let builtinBrowserUrlInput = "https://www.bing.com";
let builtinBrowserTitle = "";
let builtinBrowserTabs: BuiltinBrowserTabInfo[] = [];
let builtinBrowserActiveTabId = "";
let builtinBrowserActiveTabReady = false;
const pageTranslation = new PageTranslation(
  (action, tabId, translationId, pageUrl) => invoke("builtin_browser_control", { action, tabId, translationId, pageUrl }),
  patchTranslationButton,
  (message) => showInlineNotice(tBackend(message))
);

function patchTranslationButton(): void {
  const button = document.querySelector<HTMLButtonElement>("#bb-translate-btn");
  if (!button) return;
  const state = pageTranslation.state;
  button.setAttribute("aria-pressed", String(state !== "off"));
  button.setAttribute("aria-busy", String(state === "translating"));
  button.title = state === "off" ? t("翻译为简体中文（将本页正文及新增文字发送至 Google）")
    : state === "translating" ? t("正在翻译，点击恢复原文") : t("已开启网页翻译，点击恢复原文");
  button.setAttribute("aria-label", button.title);
}

let museBrowserSharing = false;
let musePluginStatus: MuseBrowserPluginStatus | null = null;
let museActivityTimeout: number | undefined;

function patchMuseActivities(): void {
  window.clearTimeout(museActivityTimeout);
  const strip = document.querySelector<HTMLElement>(".bb-task-strip");
  if (!strip || !snapshot || !builtinBrowserOpen) return;
  const height = strip.offsetHeight;
  strip.innerHTML = renderMuseTabActivities(snapshot, builtinBrowserTabs, musePluginStatus);
  if (height !== strip.offsetHeight) syncBuiltinBrowserLayoutToBackend(true);
  scheduleMuseActivityExpiry();
}

function scheduleMuseActivityExpiry(): void {
  window.clearTimeout(museActivityTimeout);
  const now = Date.now();
  const next = Math.min(...(musePluginStatus?.tabActivities ?? [])
    .filter((a) => a.phase === "running" && a.updatedAtMs + 30_000 > now)
    .map((a) => a.updatedAtMs + 30_000 - now));
  if (Number.isFinite(next)) museActivityTimeout = window.setTimeout(patchMuseActivities, next + 20);
}
let musePluginPanelOpen = false;
let musePluginBusy = false;
let builtinBrowserRunning = false;
let builtinBrowserPaused = false;
let builtinBrowserStep = 0;
let builtinBrowserMaxSteps = 0;
let builtinBrowserTaskId: string | null = null;
let builtinBrowserStatusText = "";
let builtinBrowserStatusError = false;
let builtinBrowserProxyBlockedError: string | null = null;
let builtinBrowserRecoverableTabs: BuiltinBrowserRecoverableTab[] = [];
let builtinBrowserLayoutRaf: number | null = null;
let builtinBrowserDragging = false;
let builtinBrowserMount: HTMLElement | null = null;
let builtinBrowserResizeObserver: ResizeObserver | null = null;
let lastBuiltinBrowserLayoutKey = "";

function syncBuiltinBrowserStatusUi(): void {
  const progressPct =
    builtinBrowserRunning && builtinBrowserMaxSteps > 0
      ? Math.max(4, Math.min(100, Math.round((builtinBrowserStep / builtinBrowserMaxSteps) * 100)))
      : 0;
  if (
    !patchBuiltinBrowserStatusDom(
      builtinBrowserRunning,
      builtinBrowserStatusText,
      builtinBrowserStatusError,
      dismissBuiltinBrowserStatusAction,
      stopBuiltinBrowserTaskAction,
      () => syncBuiltinBrowserLayoutToBackend(true),
      builtinBrowserPaused,
      togglePauseBuiltinBrowserTaskAction,
      progressPct
    )
  ) {
    render();
    syncBuiltinBrowserLayoutToBackend(true);
  }
}

function dismissBuiltinBrowserStatusAction(): void {
  builtinBrowserStatusText = "";
  builtinBrowserStatusError = false;
  render();
  syncBuiltinBrowserLayoutToBackend(true);
}

async function togglePauseBuiltinBrowserTaskAction(): Promise<void> {
  if (!builtinBrowserRunning) return;
  const prevPaused = builtinBrowserPaused;
  const nextPaused = !prevPaused;
  try {
    await invoke("builtin_browser_set_paused", { paused: nextPaused });
    builtinBrowserPaused = nextPaused;
    builtinBrowserStatusText = nextPaused
      ? t("已暂停操作（点击继续恢复）")
      : builtinBrowserStep > 0
        ? t("继续执行（第{0}步）…", builtinBrowserStep)
        : t("继续执行中…");
    builtinBrowserStatusError = false;
  } catch (err) {
    builtinBrowserPaused = prevPaused;
    const msg = err instanceof Error ? err.message : String(err);
    builtinBrowserStatusText = t("暂停操作失败：{0}", msg);
    builtinBrowserStatusError = true;
  }
  syncBuiltinBrowserStatusUi();
}

function stopBuiltinBrowserTaskAction(): void {
  void invoke("stop_builtin_browser_task").catch(() => {});
  builtinBrowserRunning = false;
  builtinBrowserPaused = false;
  builtinBrowserStep = 0;
  builtinBrowserMaxSteps = 0;
  builtinBrowserStatusText = t("已停止操作");
  builtinBrowserStatusError = false;
  syncBuiltinBrowserStatusUi();
}

function switchBuiltinBrowserTabAction(tid: string): void {
  if (!tid || (tid === builtinBrowserActiveTabId && builtinBrowserActiveTabReady)) return;
  void invoke<BuiltinBrowserState>("builtin_browser_tabs_action", {
    action: "switch",
    tabId: tid,
    url: null,
  })
    .then((st) => {
      applyBuiltinBrowserState(st, true);
      syncBuiltinBrowserLayoutToBackend(true);
    })
    .catch((err) => {
      builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
      builtinBrowserStatusError = true;
      syncBuiltinBrowserStatusUi();
    });
}

function closeBuiltinBrowserTabAction(tid: string): void {
  if (!tid) return;
  void invoke<BuiltinBrowserState>("builtin_browser_tabs_action", {
    action: "close",
    tabId: tid,
    url: null,
  })
    .then((st) => {
      applyBuiltinBrowserState(st, true);
    })
    .catch((err) => {
      builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
      builtinBrowserStatusError = true;
      syncBuiltinBrowserStatusUi();
    });
}

function openNewBuiltinBrowserTabAction(): void {
  void invoke<BuiltinBrowserState>("builtin_browser_tabs_action", {
    action: "new",
    tabId: null,
    url: null,
  })
    .then((st) => {
      applyBuiltinBrowserState(st, true);
      syncBuiltinBrowserLayoutToBackend(true);
    })
    .catch((err) => {
      showInlineNotice(String(err));
    });
}

function applyBuiltinBrowserState(
  st: BuiltinBrowserState | null | undefined,
  allowRerender = true
): void {
  if (!st) return;
  const urlInput = document.querySelector<HTMLInputElement>("#bb-url-input");
  builtinBrowserActiveTabReady = st.ready;
  if (st.url && (!urlInput || document.activeElement !== urlInput || st.activeTabId !== builtinBrowserActiveTabId)) {
    builtinBrowserUrlInput = st.url === "about:blank" ? "" : st.url;
    if (urlInput) urlInput.value = builtinBrowserUrlInput;
  }
  const nextTabs = Array.isArray(st.tabs) ? st.tabs : [];
  const tabsChanged = builtinBrowserTabs.length !== nextTabs.length || nextTabs.some((tab, i) => {
    const prev = builtinBrowserTabs[i];
    return prev.id !== tab.id || prev.title !== tab.title || prev.url !== tab.url;
  });
  const prevActive = builtinBrowserActiveTabId;
  const nextActive = st.activeTabId ?? "";
  const sharingChanged = museBrowserSharing !== st.museSharing;
  museBrowserSharing = st.museSharing;
  const prevPlugin = musePluginStatus;
  const nextPlugin = st.musePluginStatus ?? null;
  musePluginStatus = nextPlugin;
  if (switchedRoutes.size) patchRouteStates();
  const pluginChanged = prevPlugin?.enabled !== nextPlugin?.enabled ||
    prevPlugin?.running !== nextPlugin?.running ||
    prevPlugin?.connected !== nextPlugin?.connected ||
    JSON.stringify(prevPlugin?.nativeConnectedUuids) !== JSON.stringify(nextPlugin?.nativeConnectedUuids) ||
    JSON.stringify(prevPlugin?.nativeErrors) !== JSON.stringify(nextPlugin?.nativeErrors) ||
    prevPlugin?.lastError !== nextPlugin?.lastError ||
    (musePluginPanelOpen && (
      prevPlugin?.activeMuseTabs !== nextPlugin?.activeMuseTabs ||
      (prevPlugin?.tabActivities?.length ? null : prevPlugin?.lastActivity) !==
        (nextPlugin?.tabActivities?.length ? null : nextPlugin?.lastActivity)
    ));
  const prevTitle = builtinBrowserTitle;
  const nextTitle = st.title ?? "";
  const prevBlocked = builtinBrowserProxyBlockedError;
  const nextBlocked = st.proxyBlockedError ?? null;
  const prevRecJson = JSON.stringify(builtinBrowserRecoverableTabs);
  const nextRec = Array.isArray(st.recoverableTabs) ? st.recoverableTabs : [];
  const nextRecJson = JSON.stringify(nextRec);
  builtinBrowserTabs = nextTabs;
  builtinBrowserActiveTabId = nextActive;
  pageTranslation.sync(nextTabs, builtinBrowserOpen ? nextActive : "");
  builtinBrowserTitle = nextTitle;
  builtinBrowserProxyBlockedError = nextBlocked;
  builtinBrowserRecoverableTabs = nextRec;
  const overlayChanged = prevBlocked !== nextBlocked || prevRecJson !== nextRecJson;
  const tabAvailabilityChanged = Boolean(prevActive) !== Boolean(nextActive);
  if (allowRerender && builtinBrowserOpen && (sharingChanged || pluginChanged || tabAvailabilityChanged)) {
    render();
    syncBuiltinBrowserLayoutToBackend(true);
    return;
  }
  if (allowRerender && builtinBrowserOpen &&
      (tabsChanged || JSON.stringify(prevPlugin?.tabActivities) !== JSON.stringify(nextPlugin?.tabActivities))) {
    patchMuseActivities();
  }
  if (
    allowRerender &&
    builtinBrowserOpen &&
    (overlayChanged || tabsChanged || prevActive !== nextActive || prevTitle !== nextTitle)
  ) {
    if (overlayChanged) {
      render();
      syncBuiltinBrowserLayoutToBackend(true);
      return;
    }
    const patched = patchBuiltinBrowserTabsDom(
      builtinBrowserTabs,
      builtinBrowserActiveTabId,
      builtinBrowserUrlInput,
      builtinBrowserTitle,
      switchBuiltinBrowserTabAction,
      closeBuiltinBrowserTabAction,
      openNewBuiltinBrowserTabAction
    );
    if (!patched) {
      render();
    }
  }
}

async function triggerBuiltinBrowserPrompt(promptText: string): Promise<void> {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  const targetAcc =
    snapshot.activeAccount ??
    snapshot.accounts.find((a) => a.providerId === "muse" && a.authState === "authenticated") ??
    snapshot.accounts.find((a) => a.authState === "authenticated") ??
    snapshot.accounts[0];
  if (!targetAcc) {
    showInlineNotice(t("请先在左侧选择或登录一个 AI 账号"));
    return;
  }
  if (museBrowserSharing && targetAcc.providerId === "muse") {
    showInlineNotice(t("请在当前 Muse 对话中操作共享标签页"));
    return;
  }
  if (!builtinBrowserOpen) {
    builtinBrowserOpen = true;
    lastBuiltinBrowserLayoutKey = "";
  }
  if (builtinBrowserRunning) {
    showInlineNotice(t("当前浏览器任务正在执行中，请稍候或点击停止"));
    return;
  }
  builtinBrowserRunning = true;
  builtinBrowserPaused = false;
  builtinBrowserStep = 0;
  builtinBrowserMaxSteps = 0;
  builtinBrowserStatusText = t("正在读取右侧网页…");
  builtinBrowserStatusError = false;
  builtinBrowserTaskId = null;
  render();
  syncBuiltinBrowserLayoutToBackend(true);
  try {
    builtinBrowserTaskId = await invoke<string>("run_builtin_browser_chat", {
      providerId: targetAcc.providerId,
      accountUuid: targetAcc.uuid,
      message: promptText,
      history: [],
    });
  } catch (err) {
    builtinBrowserRunning = false;
    builtinBrowserPaused = false;
    builtinBrowserStatusText = String(err);
    builtinBrowserStatusError = true;
    render();
    syncBuiltinBrowserLayoutToBackend(true);
  }
}
let modalReturnStack: ModalMode[] = [];
let optimisticSwitching: AccountKey | null = null;
const SLOW_SWITCH_THRESHOLD_MS = 4500;
let switchingTrackedKey = "";
let switchingStartedAtMs = 0;
let switchingSlowElapsed = false;
let switchingSlowTimer: number | undefined;

function clearSwitchingSlowTimer(): void {
  if (switchingSlowTimer !== undefined) {
    window.clearTimeout(switchingSlowTimer);
    switchingSlowTimer = undefined;
  }
}

function armSwitchingSlowTimer(targetKey: string): void {
  clearSwitchingSlowTimer();
  switchingTrackedKey = targetKey;
  switchingStartedAtMs = Date.now();
  switchingSlowElapsed = false;
  switchingSlowTimer = window.setTimeout(() => {
    switchingSlowTimer = undefined;
    if (!snapshot) return;
    const cur = effectiveSwitchingKey(snapshot);
    if (!cur || `${cur.providerId}:${cur.uuid}` !== targetKey) return;
    switchingSlowElapsed = true;
    rerenderPreservingScroll();
  }, SLOW_SWITCH_THRESHOLD_MS);
}

function syncSwitchingState(state: ManagerSnapshot | null): void {
  const key = state ? effectiveSwitchingKey(state) : null;
  const nextId = key ? `${key.providerId}:${key.uuid}` : "";
  if (!nextId) {
    if (switchingTrackedKey || switchingStartedAtMs || switchingSlowElapsed || switchingSlowTimer !== undefined) {
      clearSwitchingSlowTimer();
      switchingTrackedKey = "";
      switchingStartedAtMs = 0;
      switchingSlowElapsed = false;
    }
    return;
  }
  if (nextId !== switchingTrackedKey) {
    armSwitchingSlowTimer(nextId);
  }
}
let busy = false;
let viewMode: "provider" | "groups" = "provider";
let mobileGroupListOpen = false;
let mobileTab: MobileTab = "messages";
const pendingMediaSaves = new Set<string>();
let mobileQuickMenuOpen = false;
let mobileContactQuery = "";
let mobileMessagesQuery = "";
let mobileGroupToolsOpen = false;
const MOBILE_COLLAPSED_GROUPS_KEY = "maam.mobile.collapsedGroups";
const DESKTOP_PINNED_IDS_KEY = "maam.desktop.pinnedIds";
const DESKTOP_SIDEBAR_LAYOUT_KEY = "maam_desktop_sidebar_layout_v2";
const SYNC_INCLUDE_PROXY_KEY = "maam_sync_include_proxy";
const DESKTOP_RAIL_DEFAULT_W = 72;
const DESKTOP_RAIL_MIN_W = 68;
const DESKTOP_RAIL_MAX_W = 124;
const DESKTOP_RAIL_COLLAPSE_THRESHOLD = 36;
const DESKTOP_LIST_DEFAULT_W = 264;
const DESKTOP_LIST_MIN_W = 180;
const DESKTOP_LIST_MAX_W = 400;
const DESKTOP_LIST_COLLAPSE_THRESHOLD = 130;

function loadDesktopSidebarLayout(): DesktopSidebarLayout {
  const def: DesktopSidebarLayout = {
    railVisible: true,
    listVisible: true,
    railWidth: DESKTOP_RAIL_DEFAULT_W,
    listWidth: DESKTOP_LIST_DEFAULT_W,
  };
  try {
    const raw = localStorage.getItem(DESKTOP_SIDEBAR_LAYOUT_KEY);
    if (!raw) return def;
    const p = JSON.parse(raw) as Partial<DesktopSidebarLayout>;
    return {
      railVisible: typeof p.railVisible === "boolean" ? p.railVisible : true,
      listVisible: typeof p.listVisible === "boolean" ? p.listVisible : true,
      railWidth:
        typeof p.railWidth === "number" && Number.isFinite(p.railWidth)
          ? Math.max(DESKTOP_RAIL_MIN_W, Math.min(DESKTOP_RAIL_MAX_W, Math.round(p.railWidth)))
          : DESKTOP_RAIL_DEFAULT_W,
      listWidth:
        typeof p.listWidth === "number" && Number.isFinite(p.listWidth)
          ? Math.max(DESKTOP_LIST_MIN_W, Math.min(DESKTOP_LIST_MAX_W, Math.round(p.listWidth)))
          : DESKTOP_LIST_DEFAULT_W,
    };
  } catch {
    return def;
  }
}

let desktopSidebarLayout: DesktopSidebarLayout = loadDesktopSidebarLayout();
let desktopLayoutAnimTimer: number | null = null;
let desktopBackendWidthRaf: number | null = null;
let desktopZoomSettleTimer: number | null = null;
let lastSyncedDesktopLayoutKey = "";

function saveDesktopSidebarLayout(): void {
  try {
    localStorage.setItem(DESKTOP_SIDEBAR_LAYOUT_KEY, JSON.stringify(desktopSidebarLayout));
  } catch {
  }
}

function getEffectiveRailWidth(): number {
  return desktopSidebarLayout.railVisible ? desktopSidebarLayout.railWidth : 0;
}

function getEffectiveListWidth(): number {
  const raw = desktopSidebarLayout.listVisible ? desktopSidebarLayout.listWidth : 0;
  if (raw <= 0) return 0;
  const vw = window.innerWidth;
  if (Number.isFinite(vw) && vw > 320) {
    const rw = getEffectiveRailWidth();
    const maxList = Math.max(0, Math.floor(vw - rw - 260));
    return Math.min(raw, maxList);
  }
  return raw;
}

function getDesktopLeftPaneWidth(): number {
  return getEffectiveRailWidth() + getEffectiveListWidth() + 18;
}

const UI_ZOOM_MIN = 70;
const UI_ZOOM_MAX = 150;
const UI_ZOOM_STEP = 5;
const UI_ZOOM_PRESETS = [80, 90, 100, 110, 125] as const;

function clampUiZoomPercent(v?: number | null): number {
  const raw = Number(v);
  if (!Number.isFinite(raw)) return 100;
  return Math.max(UI_ZOOM_MIN, Math.min(UI_ZOOM_MAX, Math.round(raw)));
}

function syncAndroidDocumentZoom(zoomPercent: number): void {
  if (snapshot?.platform !== "android") return;
  const clamped = clampUiZoomPercent(zoomPercent);
  document.documentElement.style.zoom = clamped === 100 ? "" : String(clamped / 100);
}

function scheduleDesktopLayoutSyncAfterZoom(): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  lastSyncedDesktopLayoutKey = "";
  syncDesktopLeftPaneWidthToBackend();
  if (desktopZoomSettleTimer !== null) window.clearTimeout(desktopZoomSettleTimer);
  desktopZoomSettleTimer = window.setTimeout(() => {
    desktopZoomSettleTimer = null;
    lastSyncedDesktopLayoutKey = "";
    syncDesktopLeftPaneWidthToBackend(true);
  }, 80);
}

async function applyFrontendUiZoom(zoomPercent: number, persist: boolean): Promise<void> {
  const clamped = clampUiZoomPercent(zoomPercent);
  syncAndroidDocumentZoom(clamped);
  try {
    const nextSnap = await invoke<ManagerSnapshot | null>("set_ui_zoom", {
      zoomPercent: clamped,
      persist,
      previewOnly: !persist,
    });
    if (persist && nextSnap) {
      snapshot = nextSnap;
      syncViewModeFromSnapshot(nextSnap);
      if (modal.kind === "settings") {
        modal.uiZoomPercent = clamped;
      }
      rerenderPreservingScroll();
    }
  } catch {
  }
  scheduleDesktopLayoutSyncAfterZoom();
}

function syncDesktopLeftPaneWidthToBackend(immediate = false): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  const push = () => {
    desktopBackendWidthRaf = null;
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    const headerEl = document.querySelector<HTMLElement>(".wx-stage-header");
    const raw = getDesktopLeftPaneWidth();
    const rawTop = headerEl ? headerEl.getBoundingClientRect().bottom : 52;
    const width = Number.isFinite(raw) ? Math.max(0, raw) : 0;
    const topOffset = Number.isFinite(rawTop) && rawTop > 0 ? rawTop : 52;
    const vw = Number.isFinite(window.innerWidth) ? window.innerWidth : 0;
    const vh = Number.isFinite(window.innerHeight) ? window.innerHeight : 0;
    const key = `${width.toFixed(1)}|${topOffset.toFixed(1)}|${vw.toFixed(1)}|${vh.toFixed(1)}`;
    if (lastSyncedDesktopLayoutKey === key) return;
    lastSyncedDesktopLayoutKey = key;
    void invoke<void>("set_desktop_left_pane_width", {
      width,
      topOffset,
      viewportWidth: vw > 0 ? vw : undefined,
      viewportHeight: vh > 0 ? vh : undefined,
    }).catch(() => {});
  };
  if (immediate) {
    if (desktopBackendWidthRaf !== null) {
      cancelAnimationFrame(desktopBackendWidthRaf);
      desktopBackendWidthRaf = null;
    }
    push();
    return;
  }
  if (desktopBackendWidthRaf === null) {
    desktopBackendWidthRaf = requestAnimationFrame(push);
  }
}

let sidebarToggleAnimRafId: number | null = null;
let keepAliveNowBusy = false;
let keepAliveNowFeedback = "";

function syncBuiltinBrowserLayoutToBackend(immediate = false): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  const push = () => {
    builtinBrowserLayoutRaf = null;
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    if (modal.kind !== "none") return;
    if (!builtinBrowserOpen) {
      pageTranslation.sync(builtinBrowserTabs, "");
      builtinBrowserResizeObserver?.disconnect();
      builtinBrowserMount = null;
      if (lastBuiltinBrowserLayoutKey !== "hidden") {
        lastBuiltinBrowserLayoutKey = "hidden";
        void invoke<BuiltinBrowserState>("set_builtin_browser_layout", {
          visible: false,
          x: 0,
          y: 0,
          width: 0,
          height: 0,
          url: null,
          directControl: false,
        }).catch(() => {});
      }
      return;
    }
    const hole = document.querySelector<HTMLElement>("#builtin-browser-mount-hole");
    if (!hole) return;
    // Toolbar wrapping and status changes can resize the WebView without a window resize.
    if (hole !== builtinBrowserMount && typeof ResizeObserver !== "undefined") {
      builtinBrowserResizeObserver ??= new ResizeObserver(() => syncBuiltinBrowserLayoutToBackend());
      builtinBrowserResizeObserver.disconnect();
      builtinBrowserResizeObserver.observe(hole);
      builtinBrowserMount = hole;
    }
    const rect = hole.getBoundingClientRect();
    if (rect.width <= 40 || rect.height <= 40) return;
    const directCtrlForActive = Boolean(
      builtinBrowserOpen &&
      snapshot?.activeAccount &&
      snapshot.activeAccount.providerId !== "muse"
    );
    // Include the drag phase so release always refreshes the live URL and title, even at identical bounds.
    const previewOnly = builtinBrowserDragging;
    const key = `vis|${previewOnly ? "drag" : "rest"}|${rect.left.toFixed(1)}|${rect.top.toFixed(1)}|${rect.width.toFixed(1)}|${rect.height.toFixed(1)}|dc:${directCtrlForActive ? 1 : 0}|auto:${bbAutoControlEnabled ? 1 : 0}`;
    if (lastBuiltinBrowserLayoutKey === key) return;
    lastBuiltinBrowserLayoutKey = key;
    void invoke<BuiltinBrowserState | null>("set_builtin_browser_layout", {
      visible: true,
      previewOnly,
      x: rect.left,
      y: rect.top,
      width: rect.width,
      height: rect.height,
      url: null,
      directControl: directCtrlForActive,
      autoControl: bbAutoControlEnabled,
    })
      .then((st) => {
        applyBuiltinBrowserState(st, true);
      })
      .catch(() => {
        if (lastBuiltinBrowserLayoutKey === key) {
          lastBuiltinBrowserLayoutKey = "";
        }
      });
  };
  if (immediate) {
    if (builtinBrowserLayoutRaf !== null) {
      cancelAnimationFrame(builtinBrowserLayoutRaf);
      builtinBrowserLayoutRaf = null;
    }
    push();
    return;
  }
  if (builtinBrowserLayoutRaf === null) {
    builtinBrowserLayoutRaf = requestAnimationFrame(push);
  }
}

function closeBuiltinBrowserWorkspace(rerender = false): void {
  if (!builtinBrowserOpen) return;
  if (builtinBrowserRunning || builtinBrowserPaused) {
    void invoke("stop_builtin_browser_task").catch(() => {});
    builtinBrowserRunning = false;
    builtinBrowserPaused = false;
    builtinBrowserStep = 0;
    builtinBrowserMaxSteps = 0;
    builtinBrowserTaskId = null;
    builtinBrowserStatusText = "";
    builtinBrowserStatusError = false;
  }
  builtinBrowserOpen = false;
  lastBuiltinBrowserLayoutKey = "";
  syncBuiltinBrowserLayoutToBackend(true);
  if (rerender) {
    render();
  }
}

function animateDesktopSidebarToggle(targetVisible: boolean, onDone?: () => void): void {
  if (sidebarToggleAnimRafId !== null) {
    cancelAnimationFrame(sidebarToggleAnimRafId);
    sidebarToggleAnimRafId = null;
  }
  const prevVisible = desktopSidebarLayout.listVisible;
  desktopSidebarLayout.railVisible = true;
  desktopSidebarLayout.listVisible = targetVisible;
  saveDesktopSidebarLayout();

  const shell = document.querySelector<HTMLElement>(".desktop-shell.wx-desktop");
  if (!shell || prevVisible === targetVisible) {
    applyDesktopSidebarDom(false);
    lastSyncedDesktopLayoutKey = "";
    syncDesktopLeftPaneWidthToBackend(true);
    onDone?.();
    return;
  }

  const rw = getEffectiveRailWidth();
  const fullListW = desktopSidebarLayout.listWidth;
  const startW = prevVisible ? fullListW : 0;
  const endW = targetVisible ? fullListW : 0;
  const listCol = shell.querySelector<HTMLElement>(".wx-middle-col");
  const listResizer = shell.querySelector<HTMLElement>("#wx-list-resizer");
  const edgeBtn = shell.querySelector<HTMLButtonElement>("#wx-sidebar-collapse-btn");
  const isMac = snapshot?.platform === "macos";
  const safePx = isMac ? 78 : 0;

  if (listCol) listCol.classList.remove("is-collapsed");
  if (listResizer) listResizer.style.display = targetVisible ? "" : "none";
  if (edgeBtn) {
    edgeBtn.classList.toggle("is-collapsed", !targetVisible);
    const label = targetVisible ? t("折叠侧边列表") : t("展开侧边列表");
    edgeBtn.title = label;
    edgeBtn.setAttribute("aria-label", label);
  }

  const headerEl = document.querySelector<HTMLElement>(".wx-stage-header");
  const rawTop = headerEl ? headerEl.getBoundingClientRect().bottom : 52;
  const topOffset = Number.isFinite(rawTop) && rawTop > 0 ? rawTop : 52;
  const startTime = performance.now();
  const durationMs = 190;

  const step = (now: number) => {
    const tNorm = Math.min(1, Math.max(0, (now - startTime) / durationMs));
    const ease = 1 - Math.pow(1 - tNorm, 3);
    const curW = startW + (endW - startW) * ease;
    const progress = fullListW > 0 ? curW / fullListW : targetVisible ? 1 : 0;
    const collapsedSearchPl = 10;
    const expandedSearchPl = Math.max(10, safePx - rw);
    const curSearchPl = collapsedSearchPl + (expandedSearchPl - collapsedSearchPl) * progress;
    const curStagePl = Math.max(16, (safePx - rw) * (1 - progress));

    shell.style.setProperty("--wx-list-w", `${curW.toFixed(1)}px`);
    shell.style.setProperty("--wx-list-search-pl", `${curSearchPl.toFixed(1)}px`);
    shell.style.setProperty("--wx-stage-header-pl", `${curStagePl.toFixed(1)}px`);

    const vw = Number.isFinite(window.innerWidth) ? window.innerWidth : 0;
    const vh = Number.isFinite(window.innerHeight) ? window.innerHeight : 0;
    const paneWidth = rw + curW + 18;
    lastSyncedDesktopLayoutKey = `${paneWidth.toFixed(1)}|${topOffset.toFixed(1)}|${vw.toFixed(1)}|${vh.toFixed(1)}`;
    void invoke<void>("set_desktop_left_pane_width", {
      width: paneWidth,
      topOffset,
      viewportWidth: vw > 0 ? vw : undefined,
      viewportHeight: vh > 0 ? vh : undefined,
    }).catch(() => {});

    if (tNorm < 1) {
      sidebarToggleAnimRafId = requestAnimationFrame(step);
    } else {
      sidebarToggleAnimRafId = null;
      applyDesktopSidebarDom(false);
      lastSyncedDesktopLayoutKey = "";
      syncDesktopLeftPaneWidthToBackend(true);
      lastBuiltinBrowserLayoutKey = "";
      syncBuiltinBrowserLayoutToBackend(true);
      onDone?.();
    }
  };
  sidebarToggleAnimRafId = requestAnimationFrame(step);
}

function applyDesktopSidebarDom(animate = false): void {
  const shell = document.querySelector<HTMLElement>(".desktop-shell.wx-desktop");
  if (!shell) return;
  if (desktopLayoutAnimTimer !== null) {
    clearTimeout(desktopLayoutAnimTimer);
    desktopLayoutAnimTimer = null;
  }
  if (animate) {
    shell.classList.add("wx-layout-animating");
    desktopLayoutAnimTimer = window.setTimeout(() => {
      shell.classList.remove("wx-layout-animating");
      desktopLayoutAnimTimer = null;
      lastSyncedDesktopLayoutKey = "";
      syncDesktopLeftPaneWidthToBackend(true);
    }, 180);
  } else {
    shell.classList.remove("wx-layout-animating");
  }

  const rw = getEffectiveRailWidth();
  const lw = getEffectiveListWidth();
  const isMac = snapshot?.platform === "macos";
  const safePx = isMac ? 78 : 0;
  const listSearchPl = desktopSidebarLayout.listVisible ? Math.max(10, safePx - rw) : 10;
  const stageHeaderPl = desktopSidebarLayout.listVisible
    ? 16
    : Math.max(16, safePx - rw);

  shell.style.setProperty("--wx-rail-w", `${rw}px`);
  shell.style.setProperty("--wx-list-w", `${lw}px`);
  shell.style.setProperty("--wx-list-search-pl", `${listSearchPl}px`);
  shell.style.setProperty("--wx-stage-header-pl", `${stageHeaderPl}px`);

  const rail = shell.querySelector<HTMLElement>(".wx-rail");
  if (rail) {
    rail.classList.toggle("is-collapsed", !desktopSidebarLayout.railVisible);
    rail.classList.toggle("is-compact", rw > 0 && rw <= 64);
    rail.classList.toggle("is-wide", rw >= 92);
  }
  const railResizer = shell.querySelector<HTMLElement>("#wx-rail-resizer");
  if (railResizer) {
    railResizer.style.display = desktopSidebarLayout.railVisible ? "" : "none";
  }

  const listCol = shell.querySelector<HTMLElement>(".wx-middle-col");
  if (listCol) {
    listCol.classList.toggle("is-collapsed", !desktopSidebarLayout.listVisible);
    listCol.classList.toggle("is-narrow", lw > 0 && lw < 215);
  }
  const listResizer = shell.querySelector<HTMLElement>("#wx-list-resizer");
  if (listResizer) {
    listResizer.style.display = desktopSidebarLayout.listVisible ? "" : "none";
  }

  const edgeBtn = shell.querySelector<HTMLButtonElement>("#wx-sidebar-collapse-btn");
  if (edgeBtn) {
    edgeBtn.classList.toggle("is-collapsed", !desktopSidebarLayout.listVisible);
    const label = desktopSidebarLayout.listVisible ? t("折叠侧边列表") : t("展开侧边列表");
    edgeBtn.title = label;
    edgeBtn.setAttribute("aria-label", label);
  }
}

function loadStringSetStorage(key: string): string[] {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function saveStringSetStorage(key: string, values: Set<string>): void {
  try {
    localStorage.setItem(key, JSON.stringify([...values]));
  } catch {
    // ignore storage errors
  }
}

const CHAT_PLATFORM_FILTER_KEY = "maam_chat_platform_filter_v1";
let chatPlatformFilter: string = (() => {
  try {
    return localStorage.getItem(CHAT_PLATFORM_FILTER_KEY) || "all";
  } catch {
    return "all";
  }
})();
let lastChatFilterBarScrollLeft = 0;

function setChatPlatformFilter(next: string): void {
  chatPlatformFilter = next;
  try {
    localStorage.setItem(CHAT_PLATFORM_FILTER_KEY, next);
  } catch {
    // ignore storage errors
  }
}

const mobileCollapsedGroups = new Set<string>(loadStringSetStorage(MOBILE_COLLAPSED_GROUPS_KEY));
type DesktopTab = "chats" | "groups" | "pools" | "notes";
let desktopTab: DesktopTab = "chats";
let desktopSearchQuery = "";
let desktopQuickMenuOpen = false;
let desktopDrawerOpen = false;
let groupTargetPopoverOpen = false;
const desktopPinnedIds = new Set<string>(loadStringSetStorage(DESKTOP_PINNED_IDS_KEY));
const PINNED_RAIL_PROVIDERS_KEY = "agentme.pinnedRailProviders.v1";
let railAppsPickerOpen = false;
let railAppsModalElevated = false;
let exportingAccountChatKey: string | null = null;
const autoFailoverHandledKeys = new Set<string>();

function loadStoredPinnedRailProviders(): string[] | null {
  try {
    const raw = localStorage.getItem(PINNED_RAIL_PROVIDERS_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) {
      return parsed.map((x) => String(x)).filter(Boolean);
    }
  } catch {
  }
  return null;
}

function getPinnedRailProviders(state: ManagerSnapshot): string[] {
  const enabledIds = new Set(state.providers.filter((p) => p.enabled).map((p) => p.id));
  const stored = loadStoredPinnedRailProviders();
  if (stored !== null) {
    return stored.filter((id) => enabledIds.has(id));
  }
  const withAccounts = ["muse", "hark", "momo", "cue", "xiaodou", "dot"].filter(
    (pid) => enabledIds.has(pid) && state.accounts.some((a) => a.providerId === pid)
  );
  if (withAccounts.length > 0) return withAccounts;
  return enabledIds.has("muse") ? ["muse"] : Array.from(enabledIds).slice(0, 1);
}

function savePinnedRailProviders(ids: string[]): void {
  try {
    localStorage.setItem(PINNED_RAIL_PROVIDERS_KEY, JSON.stringify(Array.from(new Set(ids))));
  } catch {
  }
}

async function setRailAppsPickerOpen(next: boolean): Promise<void> {
  railAppsPickerOpen = next;
  const needRaise = next && !desktopSidebarLayout.listVisible && modal.kind === "none";
  if (needRaise && !railAppsModalElevated) {
    railAppsModalElevated = true;
    try {
      await invoke("set_modal_active", { active: true });
    } catch {
    }
  } else if (!next && railAppsModalElevated) {
    railAppsModalElevated = false;
    if (modal.kind === "none") {
      try {
        await invoke("set_modal_active", { active: false });
      } catch {
      }
    }
  }
  rerenderPreservingScroll();
}
let poolsImportMode: "sub" | "clash" = "sub";
let poolsSubUrlDraft = "";
let poolsSubNameDraft = "";
let poolsSubImporting = false;
let poolsSubMessage: { ok: boolean; text: string } | null = null;
let poolsClashDiscovering = false;
let poolsClashDiscovery: LocalClashDiscoveryResult | null = null;
let poolsClashControllerUrlDraft = "";
let poolsClashSecretDraft = "";
let poolsClashError = "";
let poolsClashSwitchingGroup: string | null = null;
let poolsAssigningAccountKey: string | null = null;
let poolsBatchOpen = false;
const poolsBatchSelectedKeys = new Set<string>();
let poolsBatchTargetValue = "direct";
let poolsBatchRunning = false;
let poolsBatchProgress: { done: number; total: number } | null = null;
let activeRemarkFilter: string | null = null;
type SidebarSwitchTarget =
  | { kind: "account"; providerId: ProviderId; uuid: string }
  | { kind: "group"; groupId: string }
  | { kind: "external"; providerId: ProviderId; uuid: string };
let desktopVisibleSidebarTargets: SidebarSwitchTarget[] = [];

// ====== Wave 2: Lazy Platform CSS, Lazy Modules, Artifacts, Health Check, Memory, Compare ======
let loadedPlatformCssKind: "desktop" | "mobile" | null = null;
let loadingPlatformCssPromise: Promise<void> | null = null;
async function ensurePlatformStylesLoaded(platform: string | undefined): Promise<void> {
  const targetKind: "desktop" | "mobile" =
    platform === "android" || platform === "ios" || platform === "mobile"
      ? "mobile"
      : "desktop";
  if (loadedPlatformCssKind === targetKind) return;
  const p =
    targetKind === "mobile"
      ? import("./styles/mobile-wx.css").then(() => {
          loadedPlatformCssKind = "mobile";
        })
      : import("./styles/desktop-wx.css").then(() => {
          loadedPlatformCssKind = "desktop";
        });
  loadingPlatformCssPromise = p;
  await p;
  if (loadingPlatformCssPromise === p) loadingPlatformCssPromise = null;
}

const expandedMessageIds = new Set<string>();
const groupCompareModeByGroup = new Map<string, boolean>();
const collapsedCompareCardIds = new Set<string>();

let loadedHealthCheckModal: typeof import("./views/healthCheckModal") | null = null;
let loadedGlobalSearch: typeof import("./views/globalSearch") | null = null;
let loadingGlobalSearchPromise: Promise<typeof import("./views/globalSearch")> | null = null;
function ensureGlobalSearchLoaded(): Promise<typeof import("./views/globalSearch")> {
  if (loadedGlobalSearch) return Promise.resolve(loadedGlobalSearch);
  if (!loadingGlobalSearchPromise) {
    loadingGlobalSearchPromise = import("./views/globalSearch").then((mod) => {
      loadedGlobalSearch = mod;
      return mod;
    });
  }
  return loadingGlobalSearchPromise;
}

type HealthCheckOverlayState = {
  providerId: ProviderId;
  uuid: string;
  running: boolean;
  report: AccountHealthCheckReport | null;
  error: string | null;
};
let healthCheckOverlay: HealthCheckOverlayState | null = null;
let desktopMemorySummary: DesktopMemorySummary | null = null;
let desktopMemoryReleasing = false;

// ====== Wave B: Pin Top, Quick Ask, MCP Client, Multi-Format Export, Templates, Mobile Share ======
let mainWindowAlwaysOnTop = false;
let settingsAutoQuotaRelayDraft = false;
let settingsQuickAskShortcutDraft = "";
let settingsFloatingBallDraft = false;
let groupMcpServerIdsDraft: string[] = [];
let groupMcpAllowedToolsDraft = "";
let tplTagsDraft = "";
let tplPersonaDraft = "";
let tplTagFilter = "";
let openExportMenuKind: "direct" | "group" | null = null;
let mcpPendingApprovalsCount = 0;

let loadedMcpClientModal: typeof import("./views/mcpClientModal") | null = null;
let mcpClientOverlay: import("./views/mcpClientModal").McpClientModalState | null = null;
let mobileShareOverlay: { payload: SharedIncomingPayload; selectedTargetKey: string } | null = null;

// ====== Wave E: Chrome Profile Launcher, Browser HUD, Muse Hub, Arena, Batch Queue, Workspaces ======
let settingsMuseApprovalModeDraft: MuseApprovalMode = "smartSafe";
let loadedChromeProfileModal: typeof import("./views/chromeProfileModal") | null = null;
let chromeProfileOverlay: import("./views/chromeProfileModal").ChromeProfileModalState | null = null;

let loadedMuseGalleryModal: typeof import("./views/museGalleryModal") | null = null;
let museGalleryOverlay: import("./views/museGalleryModal").MuseGalleryModalState | null = null;

let loadedArenaView: typeof import("./views/arenaView") | null = null;
let arenaOverlay: import("./views/arenaView").ArenaViewState | null = null;

let loadedBatchQueueModal: typeof import("./views/batchQueueModal") | null = null;
let batchQueueOverlay: import("./views/batchQueueModal").BatchQueueModalState | null = null;

let loadedWorkspaceSwitcher: typeof import("./views/workspaceSwitcher") | null = null;
let workspaceSwitcherState: import("./views/workspaceSwitcher").WorkspaceSwitcherState | null = null;
const WORKSPACES_STORAGE_KEY = "agentme_workspaces_v1";

let loadedBrowserHud: typeof import("./views/browserHud") | null = null;
let browserHudTraceOpen = false;
let browserHudTakeover: {
  accountUuid: string;
  takeoverPaused: boolean;
  recentSteps: string[];
  lastDiagnostic?: {
    kind?: string;
    userMessage?: string;
    user_message?: string;
    suggestion?: string | null;
    proxySwitchedTo?: string | null;
    proxy_switched_to?: string | null;
  } | null;
} | null = null;

async function ensureBrowserHudLoaded(): Promise<void> {
  if (!loadedBrowserHud) {
    loadedBrowserHud = await import("./views/browserHud");
  }
}

async function refreshBrowserHudTakeoverState(accountUuid: string): Promise<void> {
  if (!accountUuid) return;
  try {
    const raw = await invoke<Record<string, unknown>>("get_muse_takeover_state", { accountUuid });
    browserHudTakeover = {
      accountUuid,
      takeoverPaused: Boolean(raw?.takeoverPaused ?? raw?.takeover_paused),
      recentSteps: Array.isArray(raw?.recentSteps ?? raw?.recent_steps)
        ? ((raw?.recentSteps ?? raw?.recent_steps) as unknown[]).map((x) => String(x))
        : [],
      lastDiagnostic: (raw?.lastDiagnostic ?? raw?.last_diagnostic ?? null) as NonNullable<typeof browserHudTakeover>["lastDiagnostic"],
    };
  } catch {
  }
}

async function closeAllWaveEOverlays(restoreWebviews = true): Promise<void> {
  const hadAny = Boolean(
    chromeProfileOverlay ||
      museGalleryOverlay ||
      arenaOverlay ||
      batchQueueOverlay ||
      workspaceSwitcherState?.modalOpen
  );
  chromeProfileOverlay = null;
  museGalleryOverlay = null;
  arenaOverlay = null;
  batchQueueOverlay = null;
  if (workspaceSwitcherState) workspaceSwitcherState.modalOpen = false;
  if (
    hadAny &&
    restoreWebviews &&
    snapshot &&
    !isMobilePlatform(snapshot.platform) &&
    modal.kind === "none" &&
    !healthCheckOverlay &&
    !mcpClientOverlay
  ) {
    try {
      await invoke("set_modal_active", { active: false });
    } catch {
    }
  }
  if (hadAny) render();
}

async function activateDesktopOverlayGuard(): Promise<void> {
  if (modal.kind !== "none") await setModal({ kind: "none" });
  healthCheckOverlay = null;
  mcpClientOverlay = null;
  chromeProfileOverlay = null;
  museGalleryOverlay = null;
  arenaOverlay = null;
  batchQueueOverlay = null;
  if (workspaceSwitcherState) workspaceSwitcherState.modalOpen = false;
  if (snapshot && !isMobilePlatform(snapshot.platform)) {
    try {
      await invoke("set_modal_active", { active: true });
    } catch {
    }
  }
}

async function refreshChromeProfileOverlayData(): Promise<void> {
  if (!chromeProfileOverlay || !snapshot) return;
  const target = chromeProfileOverlay;
  try {
    const [bins, profiles, traces] = await Promise.all([
      invoke<Array<{ name: string; path: string; version?: string | null; kind?: string }>>(
        "discover_chrome_binaries"
      ).catch(() => []),
      invoke<
        Array<{
          accountKey?: string;
          account_key?: string;
          running?: boolean;
          debugPort?: number | null;
          debug_port?: number | null;
          museExtension?: { id: string; name: string; version: string; path: string } | null;
          muse_extension?: { id: string; name: string; version: string; path: string } | null;
        }>
      >("list_account_chrome_profiles").catch(() => []),
      invoke<
        Array<{
          timestampMs?: number;
          timestamp_ms?: number;
          action?: string;
          origin?: string;
          target?: string;
          isTrusted?: boolean;
          is_trusted?: boolean;
          ok?: boolean;
          error?: string | null;
          durationMs?: number | null;
          duration_ms?: number | null;
        }>
      >("get_chrome_cdp_traces").catch(() => []),
    ]);
    if (chromeProfileOverlay !== target) return;
    target.detectedBinaries = bins;
    if (!target.selectedBinaryPath && bins.length > 0) {
      target.selectedBinaryPath = bins[0].path;
    }
    const profileByKey = new Map<string, (typeof profiles)[number]>();
    for (const p of profiles) {
      const k = p.accountKey ?? p.account_key ?? "";
      if (k) profileByKey.set(k, p);
    }
    target.accounts = snapshot.accounts.map((acc) => {
      const underscoreKey = `${acc.providerId}_${acc.uuid}`;
      const colonKey = `${acc.providerId}:${acc.uuid}`;
      const prof =
        profileByKey.get(underscoreKey) ??
        profileByKey.get(colonKey) ??
        profileByKey.get(acc.uuid);
      return {
        providerId: acc.providerId,
        uuid: acc.uuid,
        alias: sidebarAccountName(acc),
        remark: acc.remark ?? null,
        proxyLabel: formatSwitchingRouteLabel(snapshot!, acc),
        running: Boolean(prof?.running),
        debugPort: prof?.debugPort ?? prof?.debug_port ?? null,
        authState: acc.authState,
        museExtension: prof?.museExtension ?? prof?.muse_extension ?? null,
      };
    });
    target.traceEntries = traces.map((tr) => ({
      timestampMs: tr.timestampMs ?? tr.timestamp_ms ?? 0,
      action: tr.action ?? "",
      origin: tr.origin ?? tr.target ?? "",
      isTrusted: Boolean(tr.isTrusted ?? tr.is_trusted),
      ok: Boolean(tr.ok),
      error: tr.error ?? null,
      durationMs: tr.durationMs ?? tr.duration_ms ?? null,
    }));
    render();
  } catch {
  }
}

const directReplyWaiters = new Set<() => void>();

function notifyDirectReplyWaiters(): void {
  if (directReplyWaiters.size === 0) return;
  for (const fn of [...directReplyWaiters]) {
    try {
      fn();
    } catch {
    }
  }
}

function findDirectAssistantMessage(
  snap: ManagerSnapshot | null,
  providerId: string,
  uuid: string,
  assistantMsgId: string | null
): { id: string; content: string; status?: string; error?: string | null } | undefined {
  if (!snap) return undefined;
  const chat = (snap.cueDirectChats ?? []).find(
    (c) => (c.providerId ?? "cue") === providerId && c.accountUuid === uuid
  );
  if (!chat) return undefined;
  if (assistantMsgId) {
    const exact = chat.messages.find((m) => m.id === assistantMsgId);
    if (exact) return exact;
  }
  return [...chat.messages].reverse().find((m) => m.role === "assistant");
}

function waitForDirectMessageReply(
  providerId: string,
  uuid: string,
  assistantMsgId: string | null,
  initialSnap: ManagerSnapshot,
  opts: {
    onProgress?: (content: string) => void;
    isCancelled?: () => boolean;
    timeoutMs?: number;
  } = {}
): Promise<{ content: string; status: "done" | "error"; error: string | null }> {
  const initial = findDirectAssistantMessage(initialSnap, providerId, uuid, assistantMsgId);
  if (initial && (initial.status === "done" || initial.status === "error")) {
    return Promise.resolve({
      content: initial.content ?? "",
      status: initial.status === "error" ? "error" : "done",
      error: initial.error ?? null,
    });
  }
  const timeoutMs = opts.timeoutMs ?? 180_000;
  const startedAt = Date.now();
  let lastContent = initial?.content ?? "";
  if (lastContent) {
    opts.onProgress?.(lastContent);
  }
  return new Promise((resolve) => {
    let settled = false;
    const finish = (res: { content: string; status: "done" | "error"; error: string | null }) => {
      if (settled) return;
      settled = true;
      directReplyWaiters.delete(check);
      clearInterval(timer);
      resolve(res);
    };
    const check = () => {
      if (settled) return;
      if (opts.isCancelled?.()) {
        if (assistantMsgId) {
          void invoke("cancel_direct_message", {
            providerId,
            uuid,
            msgId: assistantMsgId,
          }).catch(() => {});
        }
        finish({
          content: lastContent,
          status: "error",
          error: t("已取消"),
        });
        return;
      }
      const cur = findDirectAssistantMessage(snapshot ?? initialSnap, providerId, uuid, assistantMsgId);
      if (cur) {
        const nextText = cur.content ?? "";
        if (nextText !== lastContent) {
          lastContent = nextText;
          opts.onProgress?.(lastContent);
        }
        if (cur.status === "done" || cur.status === "error") {
          finish({
            content: nextText,
            status: cur.status === "error" ? "error" : "done",
            error: cur.error ?? null,
          });
          return;
        }
      }
      if (Date.now() - startedAt >= timeoutMs) {
        finish({
          content: lastContent,
          status: lastContent.trim() ? "done" : "error",
          error: lastContent.trim() ? null : t("等待回复超时"),
        });
      }
    };
    const timer = window.setInterval(check, 400);
    directReplyWaiters.add(check);
    check();
  });
}

async function openChromeProfileModalOverlay(): Promise<void> {
  if (!snapshot) return;
  await activateDesktopOverlayGuard();
  if (!loadedChromeProfileModal) {
    loadedChromeProfileModal = await import("./views/chromeProfileModal");
  }
  chromeProfileOverlay = loadedChromeProfileModal.createInitialChromeProfileModalState(
    snapshot.accounts.map((acc) => ({
      providerId: acc.providerId,
      uuid: acc.uuid,
      alias: sidebarAccountName(acc),
      remark: acc.remark ?? null,
      proxyLabel: formatSwitchingRouteLabel(snapshot!, acc),
      authState: acc.authState,
    }))
  );
  render();
  await refreshChromeProfileOverlayData();
}

async function openMuseGalleryModalOverlay(
  initialTab: "gallery" | "workspace" | "approval" = "gallery"
): Promise<void> {
  if (!snapshot) return;
  await activateDesktopOverlayGuard();
  if (!loadedMuseGalleryModal) {
    loadedMuseGalleryModal = await import("./views/museGalleryModal");
  }
  const st = loadedMuseGalleryModal.createInitialMuseGalleryModalState(initialTab);
  st.approvalMode =
    snapshot.settings.museApprovalMode ??
    (snapshot.settings.autoApprove ? "smartSafe" : "manual");
  museGalleryOverlay = st;
  render();
  try {
    const [items, approvalState] = await Promise.all([
      invoke<import("./views/museGalleryModal").MuseGalleryItemView[]>("collect_muse_gallery").catch(
        () => []
      ),
      invoke<MuseApprovalStateResponse>("get_muse_approval_state").catch(() => null),
    ]);
    if (museGalleryOverlay === st) {
      st.items = items;
      if (approvalState) {
        st.approvalMode = approvalState.mode;
        st.approvalLogs = approvalState.log ?? [];
      }
      render();
    }
  } catch {
  }
}

async function openArenaModalOverlay(): Promise<void> {
  if (!snapshot) return;
  await activateDesktopOverlayGuard();
  if (!loadedArenaView) {
    loadedArenaView = await import("./views/arenaView");
  }
  arenaOverlay = loadedArenaView.createInitialArenaState(snapshot, 2);
  render();
}

async function openBatchQueueModalOverlay(): Promise<void> {
  if (!snapshot) return;
  await activateDesktopOverlayGuard();
  if (!loadedBatchQueueModal) {
    loadedBatchQueueModal = await import("./views/batchQueueModal");
  }
  batchQueueOverlay = loadedBatchQueueModal.createInitialBatchQueueModalState();
  render();
}

async function openWorkspaceEditorOverlay(): Promise<void> {
  if (!snapshot) return;
  await activateDesktopOverlayGuard();
  if (!loadedWorkspaceSwitcher) {
    loadedWorkspaceSwitcher = await import("./views/workspaceSwitcher");
  }
  if (!workspaceSwitcherState) {
    let savedPresets: import("./views/workspaceSwitcher").WorkspacePreset[] | undefined;
    try {
      const raw = localStorage.getItem(WORKSPACES_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed) && parsed.length > 0) savedPresets = parsed;
      }
    } catch {
    }
    workspaceSwitcherState = loadedWorkspaceSwitcher.createInitialWorkspaceSwitcherState(savedPresets);
  }
  workspaceSwitcherState.modalOpen = true;
  render();
}

async function triggerRegionScreenshotQuickAsk(): Promise<void> {
  try {
    const b64 = await invoke<string | null>("capture_region_screenshot");
    if (!b64) {
      showInlineNotice(t("当前未捕获到截图（已取消）"));
      return;
    }
    await invoke("open_quick_ask_window", {
      initialPrompt: t("请分析刚才截取的屏幕区域内容并给出要点："),
      autoReadClipboard: false,
    });
    showInlineNotice(t("已发送区域截图至全局快问"));
  } catch (err) {
    showInlineNotice(tBackend(String(err)));
  }
}

function parseCsvList(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/[\s,，;；]+/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
}

function parsePromptTagsSimple(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/[\s,，;；]+/)
        .map((s) => s.replace(/^#+/, "").trim().slice(0, 24))
        .filter(Boolean)
    )
  ).slice(0, 8);
}

async function refreshMcpPendingApprovals(): Promise<McpToolApprovalItem[]> {
  try {
    const list = await invoke<McpToolApprovalItem[]>("list_mcp_pending_approvals");
    const pending = list.filter((item) => !item.status || item.status === "pending");
    mcpPendingApprovalsCount = pending.length;
    if (mcpClientOverlay) {
      mcpClientOverlay.pendingApprovals = list;
    }
    return list;
  } catch {
    return [];
  }
}

async function openMcpClientModalOverlay(): Promise<void> {
  if (!snapshot) return;
  if (modal.kind !== "none") {
    await setModal({ kind: "none" });
  }
  healthCheckOverlay = null;
  if (!loadedMcpClientModal) {
    loadedMcpClientModal = await import("./views/mcpClientModal");
  }
  const approvals = await refreshMcpPendingApprovals();
  mcpClientOverlay = {
    servers: [...(snapshot.mcpClientServers ?? [])],
    editingId: null,
    form: loadedMcpClientModal.createDefaultMcpClientForm(),
    discoveredToolsByServer: {},
    testingServerId: null,
    importOpen: false,
    importJsonDraft: "",
    importError: null,
    pendingApprovals: approvals,
    saving: false,
    error: null,
    notice: null,
  };
  if (!isMobilePlatform(snapshot.platform)) {
    try {
      await invoke("set_modal_active", { active: true });
    } catch {
    }
  }
  render();
}

async function closeMcpClientModalOverlay(): Promise<void> {
  if (!mcpClientOverlay) return;
  mcpClientOverlay = null;
  if (snapshot && !isMobilePlatform(snapshot.platform) && modal.kind === "none" && !healthCheckOverlay) {
    try {
      await invoke("set_modal_active", { active: false });
    } catch {
    }
  }
  render();
}

function renderMobileShareOverlayHtml(state: ManagerSnapshot): string {
  if (!mobileShareOverlay) return "";
  const { payload, selectedTargetKey } = mobileShareOverlay;
  const enabledSet = new Set(state.providers.filter((p) => p.enabled).map((p) => p.id));
  const provMap = new Map(state.providers.map((p) => [p.id, p]));
  const targets = state.accounts.filter(
    (a) => enabledSet.has(a.providerId) && a.authState === "authenticated" && a.providerId !== "momo"
  );
  const previewText = [payload.title, payload.url, payload.text].filter(Boolean).join("\n").slice(0, 600);
  return `
    <div class="modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="mobile-share-title">
      <div class="modal-card mobile-share-sheet">
        <div class="ext-form-head">
          <div id="mobile-share-title" class="modal-title">${tHtml("收到分享内容")}</div>
          <button type="button" class="ghost-icon-btn" data-mobile-share-action="close" aria-label="${tHtml("关闭")}">×</button>
        </div>
        <div class="mobile-share-preview">${escapeHtml(previewText)}</div>
        <div class="mobile-share-actions">
          <button type="button" class="btn primary" data-mobile-share-action="summarize">${tHtml("AI 一键总结")}</button>
          <button type="button" class="btn" data-mobile-share-action="note">${tHtml("直接存为笔记")}</button>
          ${
            targets.length > 0
              ? `
            <div class="mobile-share-target-row">
              <select id="mobile-share-target-select" class="modal-input">
                ${targets
                  .map((a) => {
                    const k = `${a.providerId}::${a.uuid}`;
                    const prov = provMap.get(a.providerId);
                    return `<option value="${escapeHtml(k)}" ${selectedTargetKey === k ? "selected" : ""}>${escapeHtml(
                      `${sidebarAccountName(a)} · ${localizeProviderShortName(prov) || a.providerId}`
                    )}</option>`;
                  })
                  .join("")}
              </select>
              <button type="button" class="btn" data-mobile-share-action="send">${tHtml("发送给指定账号")}</button>
            </div>
          `
              : ""
          }
        </div>
      </div>
    </div>
  `;
}

function renderWaveBOverlays(state: ManagerSnapshot): string {
  const parts: string[] = [];
  if (mcpClientOverlay && loadedMcpClientModal) {
    parts.push(loadedMcpClientModal.renderMcpClientModalHtml(mcpClientOverlay, "modal-backdrop"));
  }
  if (chromeProfileOverlay && loadedChromeProfileModal) {
    parts.push(loadedChromeProfileModal.renderChromeProfileModalHtml(chromeProfileOverlay, "modal-backdrop"));
  }
  if (museGalleryOverlay && loadedMuseGalleryModal) {
    parts.push(loadedMuseGalleryModal.renderMuseGalleryModalHtml(museGalleryOverlay, state, "modal-backdrop"));
  }
  if (arenaOverlay && loadedArenaView) {
    parts.push(
      `<div class="modal-backdrop arena-modal-overlay" role="dialog" aria-modal="true"><div class="modal-card arena-modal-card">${loadedArenaView.renderArenaViewHtml(arenaOverlay, state)}</div></div>`
    );
  }
  if (batchQueueOverlay && loadedBatchQueueModal) {
    parts.push(loadedBatchQueueModal.renderBatchQueueModalHtml(batchQueueOverlay, state, "modal-backdrop"));
  }
  if (workspaceSwitcherState?.modalOpen && loadedWorkspaceSwitcher) {
    parts.push(loadedWorkspaceSwitcher.renderWorkspaceEditorModalHtml(workspaceSwitcherState, state, "modal-backdrop"));
  }
  if (mobileShareOverlay) {
    parts.push(renderMobileShareOverlayHtml(state));
  }
  return parts.join("");
}

function presentSharedPayload(payload: SharedIncomingPayload | null | undefined): void {
  if (!payload) return;
  const hasContent = Boolean(payload.text?.trim() || payload.url?.trim() || payload.title?.trim());
  if (!hasContent || !snapshot) return;
  const firstAcc = snapshot.accounts.find(
    (a) => a.authState === "authenticated" && a.providerId !== "momo"
  );
  mobileShareOverlay = {
    payload,
    selectedTargetKey: firstAcc ? `${firstAcc.providerId}::${firstAcc.uuid}` : "",
  };
  render();
}

async function pollMobileSharedPayload(): Promise<void> {
  if (!snapshot || !isMobilePlatform(snapshot.platform)) return;
  try {
    const item = await invoke<SharedIncomingPayload | null>("plugin:account-session|takeSharedPayload");
    if (item) presentSharedPayload(item);
  } catch {
  }
}

async function runMultiFormatChatExport(
  fmt: "md" | "pdf" | "png",
  title: string,
  messages: readonly GroupChatMessage[],
  providerLabel?: string
): Promise<void> {
  if (messages.length === 0) return;
  const exp = await import("./utils/exportFormats");
  if (fmt === "md") {
    const mdText = exp.formatMessagesAsMarkdown(title, messages, { providerLabel });
    exp.downloadTextFile(exp.sanitizeExportFilename(title, "md"), mdText);
    showInlineNotice(t("已导出 Markdown (.md)"));
  } else if (fmt === "pdf") {
    const html = exp.buildPrintableHtmlDocument(title, messages, { providerLabel });
    await exp.exportViaPrintDialog(html);
  } else if (fmt === "png") {
    const blob = await exp.renderShareCardPngBlob(title, messages, { providerLabel });
    exp.downloadBlob(exp.sanitizeExportFilename(title, "png"), blob);
    showInlineNotice(t("已导出分享长图 PNG"));
  }
}

async function runNoteMultiFormatExport(noteId: string, fmt: "pdf" | "png"): Promise<void> {
  if (!snapshot) return;
  const note = (snapshot.notes ?? []).find((n) => n.id === noteId);
  if (!note) return;
  const exp = await import("./utils/exportFormats");
  if (fmt === "pdf") {
    try {
      const bundle = await invoke<{ filename: string; content: string; mime: string }>("export_note_bundle", {
        noteId,
        format: "html",
      });
      await exp.exportViaPrintDialog(bundle.content);
    } catch {
      await exp.exportViaPrintDialog(exp.buildPrintableNoteHtmlDocument(note));
    }
  } else {
    const blob = await exp.renderNoteShareCardPngBlob(note);
    exp.downloadBlob(exp.sanitizeExportFilename(note.title || "note", "png"), blob);
    showInlineNotice(t("已导出分享长图 PNG"));
  }
}

async function refreshDesktopMemorySummary(): Promise<void> {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  try {
    desktopMemorySummary = await invoke<DesktopMemorySummary>("get_desktop_memory_summary");
    if (modal.kind === "settings" || modal.kind === "dashboard") {
      rerenderPreservingScroll();
    }
  } catch {
  }
}

async function releaseIdleDesktopWebviewsAction(): Promise<void> {
  if (!snapshot || isMobilePlatform(snapshot.platform) || desktopMemoryReleasing) return;
  desktopMemoryReleasing = true;
  rerenderPreservingScroll();
  try {
    const res = await invoke<DesktopMemorySummary>("release_idle_desktop_webviews");
    desktopMemorySummary = res;
    showInlineNotice(
      res.releasedCount > 0
        ? t("已释放 {0} 个闲置网页视图", res.releasedCount)
        : t("当前暂无可释放的闲置网页视图")
    );
  } catch (err) {
    showInlineNotice(tBackend(String(err)));
  } finally {
    desktopMemoryReleasing = false;
    rerenderPreservingScroll();
  }
}

async function openHealthCheckModal(providerId: ProviderId, uuid: string): Promise<void> {
  if (!snapshot) return;
  if (modal.kind !== "none") {
    await setModal({ kind: "none" });
  }
  healthCheckOverlay = {
    providerId,
    uuid,
    running: true,
    report: null,
    error: null,
  };
  if (!isMobilePlatform(snapshot.platform)) {
    try {
      await invoke("set_modal_active", { active: true });
    } catch {
    }
  }
  if (!loadedHealthCheckModal) {
    loadedHealthCheckModal = await import("./views/healthCheckModal");
  }
  render();
  await runHealthCheckIntoOverlay(providerId, uuid);
}

async function runHealthCheckIntoOverlay(providerId: ProviderId, uuid: string): Promise<void> {
  if (!healthCheckOverlay) return;
  healthCheckOverlay.running = true;
  healthCheckOverlay.error = null;
  render();
  try {
    const report = await invoke<AccountHealthCheckReport>("run_account_health_check", {
      providerId,
      uuid,
    });
    if (
      healthCheckOverlay &&
      healthCheckOverlay.providerId === providerId &&
      healthCheckOverlay.uuid === uuid
    ) {
      healthCheckOverlay.report = report;
      healthCheckOverlay.running = false;
      render();
    }
  } catch (err) {
    if (
      healthCheckOverlay &&
      healthCheckOverlay.providerId === providerId &&
      healthCheckOverlay.uuid === uuid
    ) {
      healthCheckOverlay.error = String(err);
      healthCheckOverlay.running = false;
      render();
    }
  }
}

async function closeHealthCheckModal(): Promise<void> {
  if (!healthCheckOverlay) return;
  healthCheckOverlay = null;
  if (snapshot && !isMobilePlatform(snapshot.platform) && modal.kind === "none") {
    try {
      await invoke("set_modal_active", { active: false });
    } catch {
    }
  }
  render();
}

function renderHealthCheckOverlay(state: ManagerSnapshot): string {
  if (!healthCheckOverlay || !loadedHealthCheckModal) return "";
  const acc =
    state.accounts.find(
      (a) =>
        a.providerId === healthCheckOverlay!.providerId &&
        a.uuid === healthCheckOverlay!.uuid
    ) ?? null;
  return loadedHealthCheckModal.buildHealthCheckModalHtml(
    acc,
    healthCheckOverlay.report,
    healthCheckOverlay.running,
    healthCheckOverlay.error
  );
}

const RATE_LIMIT_ERROR_RE =
  /限额|额度已|用量已满|已用尽|rate.?limit|quota|too many requests|\b429\b|limit reached/i;

function resolveRemainingQuotaPercent(acc: AccountRecord): number | null {
  const d = acc.quotaDetail;
  if (d) {
    if (d.planUsedPercent === null && /无限|UNLIMITED/i.test(d.planValue)) {
      return 100;
    }
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));
    let rem: number | null =
      typeof d.planUsedPercent === "number" && Number.isFinite(d.planUsedPercent)
        ? Math.max(0, Math.min(100, Math.round(100 - d.planUsedPercent)))
        : typeof acc.quotaPercent === "number" && Number.isFinite(acc.quotaPercent)
          ? Math.max(0, Math.min(100, Math.round(acc.quotaPercent)))
          : null;
    if (
      rem !== null &&
      extraIsCap &&
      typeof d.extraUsedPercent === "number" &&
      Number.isFinite(d.extraUsedPercent)
    ) {
      rem = Math.min(rem, Math.max(0, Math.min(100, Math.round(100 - d.extraUsedPercent))));
    }
    return rem;
  }
  if (typeof acc.quotaPercent === "number" && Number.isFinite(acc.quotaPercent)) {
    return Math.max(0, Math.min(100, Math.round(acc.quotaPercent)));
  }
  return null;
}

function findHealthyQuotaHandoffTarget(
  state: ManagerSnapshot,
  acc: AccountRecord,
  allMessages: readonly GroupChatMessage[]
): { target: AccountRecord; remainingPct: number | null } | null {
  const presence = resolveAccountPresence(state, acc);
  const lastAssistant = [...allMessages].reverse().find((m) => m.role === "assistant");
  const errorLimited = Boolean(
    lastAssistant &&
      lastAssistant.status === "error" &&
      lastAssistant.error &&
      RATE_LIMIT_ERROR_RE.test(lastAssistant.error)
  );
  if (presence.state !== "limited" && !errorLimited) return null;

  const siblings = state.accounts.filter(
    (a) =>
      a.providerId === acc.providerId &&
      a.uuid !== acc.uuid &&
      a.authState === "authenticated" &&
      !findAccountPageError(state, a) &&
      resolveAccountPresence(state, a).state !== "limited"
  );
  if (siblings.length === 0) return null;
  const sorted = [...siblings].sort((a, b) => compareAccountAvailability(a, b, state));
  const target = sorted[0];
  const remainingPct = resolveRemainingQuotaPercent(target);
  return { target, remainingPct };
}

function renderQuickStartCardHtml(state: ManagerSnapshot, variant: "desktop" | "mobile"): string {
  const supportsPools = supportsAccountProxy(state.platform);
  return `
    <div class="onboarding-quickstart ${variant === "mobile" ? "is-mobile" : ""}">
      <div class="stage-logo-tile">${renderAppLogoSvg("stage-app-logo")}</div>
      <div class="onboarding-qs-title">${tHtml("欢迎使用 AgentMe")}</div>
      <div class="onboarding-qs-sub">${tHtml("选择以下任一方式快速开始你的多 AI 账号工作台")}</div>
      <div class="onboarding-qs-grid">
        <button class="onboarding-qs-card" data-onboarding-action="sync" type="button">
          <span class="onboarding-qs-ico">${ICON_SYNC}</span>
          <span class="onboarding-qs-name">${tHtml("扫码克隆旧设备全部配置")}</span>
          <span class="onboarding-qs-desc">${tHtml("通过二维码或自建/WebDAV 同步一键迁移账号与代理")}</span>
        </button>
        ${
          supportsPools
            ? `<button class="onboarding-qs-card" data-onboarding-action="pools" type="button">
                 <span class="onboarding-qs-ico">${ICON_POOL_RAIL}</span>
                 <span class="onboarding-qs-name">${tHtml("导入 Clash 订阅")}</span>
                 <span class="onboarding-qs-desc">${tHtml("配置多节点代理池，为不同账号分配独立线路")}</span>
               </button>`
            : `<button class="onboarding-qs-card" data-onboarding-action="dashboard" type="button">
                 <span class="onboarding-qs-ico">${ICON_DASHBOARD}</span>
                 <span class="onboarding-qs-name">${tHtml("额度总览")}</span>
                 <span class="onboarding-qs-desc">${tHtml("剩余额度、Cookie 有效期总览与一键切换")}</span>
               </button>`
        }
        <button class="onboarding-qs-card primary" data-onboarding-action="add-account" type="button">
          <span class="onboarding-qs-ico">${ICON_PLUS}</span>
          <span class="onboarding-qs-name">${tHtml("添加首个 AI 账号")}</span>
          <span class="onboarding-qs-desc">${tHtml("立即登录 Muse、Hark、Cue、ChatGPT 等平台")}</span>
        </button>
      </div>
    </div>
  `;
}

function highlightJumpedMessageDom(msgId: string): void {
  if (!msgId) return;
  const run = (attempts: number) => {
    const el = document.querySelector<HTMLElement>(`.group-msg[data-msg-id="${CSS.escape(msgId)}"], .group-compare-card[data-msg-id="${CSS.escape(msgId)}"]`);
    if (el) {
      el.scrollIntoView({ behavior: "smooth", block: "center" });
      el.classList.remove("gs-jump-highlight");
      void el.offsetWidth;
      el.classList.add("gs-jump-highlight");
      window.setTimeout(() => el.classList.remove("gs-jump-highlight"), 2300);
      return;
    }
    if (attempts > 0) {
      window.setTimeout(() => run(attempts - 1), 90);
    }
  };
  requestAnimationFrame(() => run(6));
}

async function jumpToGlobalSearchHit(dataset: DOMStringMap): Promise<void> {
  if (!snapshot) return;
  const kind = dataset.gsKind;
  if (!kind) return;
  if (modal.kind === "command-palette") {
    await setModal({ kind: "none" });
  }
  const msgId = dataset.gsMsg ?? "";

  if (kind === "note") {
    const noteId = dataset.gsNote;
    const note = (snapshot.notes ?? []).find((n) => n.id === noteId);
    if (!note) return;
    await setModal({
      kind: "note-editor",
      noteId: note.id,
      titleDraft: note.title,
      contentDraft: note.content,
      tagsDraft: (note.tags ?? []).join(", "),
      pinnedDraft: Boolean(note.pinned),
      sourceLabelDraft: note.sourceLabel ?? null,
      previewMode: false,
    });
    return;
  }

  if (kind === "group") {
    const groupId = dataset.gsGroup;
    if (!groupId) return;
    const group = snapshot.groupChats.find((g) => g.id === groupId);
    if (group && msgId) {
      ensureMessageInRenderWindow(`group:${groupId}`, group.messages, msgId);
    }
    viewMode = "groups";
    desktopTab = "chats";
    mobileGroupListOpen = false;
    await callCommand("select_group_chat", { groupId }, null);
    highlightJumpedMessageDom(msgId);
    return;
  }

  if (kind === "direct" || kind === "direct_topic") {
    const providerId = dataset.gsProvider as ProviderId | undefined;
    const accountUuid = dataset.gsUuid;
    if (!providerId || !accountUuid) return;
    viewMode = "provider";
    desktopTab = "chats";
    await callCommand("switch_account", { providerId, uuid: accountUuid }, null);
    if (kind === "direct_topic" && dataset.gsTopic) {
      try {
        snapshot = await invoke<ManagerSnapshot>("switch_direct_chat_topic", {
          providerId,
          uuid: accountUuid,
          topicId: dataset.gsTopic,
        });
      } catch (err) {
        showInlineNotice(tBackend(String(err)));
      }
    }
    const chat = (snapshot?.cueDirectChats ?? []).find(
      (c) => (c.providerId ?? "cue") === providerId && c.accountUuid === accountUuid
    );
    if (chat && msgId) {
      ensureMessageInRenderWindow(`direct:${providerId}:${accountUuid}`, chat.messages, msgId);
    }
    if (snapshot && isMobilePlatform(snapshot.platform)) {
      await setModal({ kind: "cue-auth", providerId, uuid: accountUuid });
    } else {
      rerenderPreservingScroll();
    }
    highlightJumpedMessageDom(msgId);
  }
}
let poolsAssignFeedback: { key: string; ok: boolean; text: string } | null = null;
let poolsTestingAccountKey: string | null = null;
const poolsAccountIpResultMap = new Map<string, ProxyTestResult>();
let poolsTestingPoolId: string | null = null;
let poolsRefreshingSubPoolId: string | null = null;
const poolsNodeLatencyMap = new Map<string, ProxyPoolSubLatency>();
loadNodeLatencyCache(poolsNodeLatencyMap);
let lastMeasuredPools: ManagerSnapshot["proxyPools"];
const poolTestProgress = new Map<string, { pending: Set<string>; total: number; revision: string; cancelled?: boolean }>();
let poolProgressRender: number | undefined;
const BB_AUTO_CONTROL_KEY = "agentme.bbAutoControl.v1";
let bbAutoControlEnabled = (() => {
  try {
    return localStorage.getItem(BB_AUTO_CONTROL_KEY) !== "false";
  } catch {
    return true;
  }
})();
let pendingDeleteNoteId: string | null = null;
let pendingDeleteNoteTimer: number | null = null;

function canShowDesktopDrawer(): boolean {
  return desktopDrawerOpen && window.innerWidth - getDesktopLeftPaneWidth() >= 620;
}

async function setDesktopDrawerOpen(open: boolean): Promise<void> {
  desktopDrawerOpen = open;
  try {
    await invoke<void>("set_desktop_drawer_open", { open });
  } catch {
  }
  rerenderPreservingScroll();
}

function saveCollapsedMobileGroups(): void {
  saveStringSetStorage(MOBILE_COLLAPSED_GROUPS_KEY, mobileCollapsedGroups);
}

function resolveElementProviderId(el: HTMLElement | null, fallback: ProviderId): ProviderId {
  const pid =
    el?.dataset.providerId ||
    el?.closest<HTMLElement>("[data-provider-id]")?.dataset.providerId;
  return (pid as ProviderId) || fallback;
}
let lastGroupListScroll = 0;
let shouldAnimateModal = false;
let modalOverlayScrollTop = 0;
let groupMemberPickerScrollTop = 0;
let modalCardScrollTop = 0;
let lastRenderedModalKind: ModalMode["kind"] = "none";
let modalInnerScrollTops: Record<string, number> = {};
const MODAL_INNER_SCROLL_SELECTORS = [
  ".group-member-picker",
  ".tpl-list",
  ".ext-list",
  ".pool-list",
  ".dashboard-body",
  ".note-preview-box",
  ".group-knowledge-body",
  ".team-body",
  ".settings-tab-body",
];

function modalOverlayClass(): string {
  return shouldAnimateModal ? "inline-modal animate-in" : "inline-modal";
}
const groupDrafts: Record<string, string> = {};
const groupAttachedFiles: Record<string, DirectDraftAttachment[]> = {};
const groupTargets: Record<string, AccountKey[]> = {};
const groupAutoChannels: Record<string, string[]> = {};
let newTopicConfirmGroupId: string | null = null;
type ChatScrollState = {
  scrollTop: number;
  atBottom: boolean;
  anchor?: { id: string; offset: number };
};
const chatScrollStates: Record<string, ChatScrollState> = {};
function setChatScrollState(key: string, next: ChatScrollState): void {
  if (key in chatScrollStates) {
    delete chatScrollStates[key];
  }
  chatScrollStates[key] = next;
  const keys = Object.keys(chatScrollStates);
  if (keys.length > MAX_CHAT_VIEW_STATE_ENTRIES) {
    const pruneCount = keys.length - MAX_CHAT_VIEW_STATE_ENTRIES;
    for (let i = 0; i < pruneCount; i++) {
      delete chatScrollStates[keys[i]];
    }
  }
}
const forceChatScrollBottomKeys = new Set<string>();
let chatScrollbarDrag: HTMLElement | null = null;
let deferredChatRender = false;
let groupSending = false;
let lastRenderedUpdateStage: string | null = null;
const copyingCookies = new Set<string>();
let downloadToast: DownloadNoticeEvent | null = null;
let downloadToastTimer: number | undefined;
let lastDesktopNoticeText: string | null = null;
let desktopNoticeTimer: number | undefined;
let desktopNoticeHovering = false;
let draggingAccountUuid: string | null = null;
let postDragClickCleanup: (() => void) | null = null;
let activeLongPressDragCleanup: (() => void) | null = null;
let isAccountDragReordering = false;
let deferredFullRenderAfterDrag = false;

function suppressNextPostDragClick(): void {
  postDragClickCleanup?.();
  let done = false;
  const cleanupClick = () => {
    if (done) return;
    done = true;
    window.removeEventListener("click", onCaptureClick, true);
    window.clearTimeout(timer);
    if (postDragClickCleanup === cleanupClick) postDragClickCleanup = null;
  };
  const onCaptureClick = (ev: MouseEvent) => {
    ev.preventDefault();
    ev.stopPropagation();
    cleanupClick();
  };
  const timer = window.setTimeout(cleanupClick, 320);
  window.addEventListener("click", onCaptureClick, true);
  postDragClickCleanup = cleanupClick;
}

function clearDesktopNoticeTimer(): void {
  if (desktopNoticeTimer !== undefined) {
    window.clearTimeout(desktopNoticeTimer);
    desktopNoticeTimer = undefined;
  }
}

function dismissDesktopNoticeNow(): void {
  clearDesktopNoticeTimer();
  desktopNoticeHovering = false;
  lastDesktopNoticeText = null;
  if (snapshot?.notice) {
    snapshot = { ...snapshot, notice: null };
    if (!patchTopNoticeToastDom(snapshot)) {
      rerenderPreservingScroll();
    }
  }
  void invoke("dismiss_notice").catch(() => {});
}

function showInlineNotice(text: string): void {
  if (!snapshot) return;
  snapshot = { ...snapshot, notice: text };
  syncDesktopNoticeAutoDismiss(snapshot);
  if (!patchTopNoticeToastDom(snapshot)) {
    rerenderPreservingScroll();
  }
}

function scheduleDesktopNoticeDismiss(text: string): void {
  clearDesktopNoticeTimer();
  const isErr = /失败|错误|异常|拒绝|无法|失效|超时|failed|error|denied|invalid|expired|timeout|forbidden/i.test(text);
  const delayMs = isErr ? 5000 : 2800;
  desktopNoticeTimer = window.setTimeout(() => {
    desktopNoticeTimer = undefined;
    if (desktopNoticeHovering) return;
    if (snapshot?.notice?.trim() === text) {
      dismissDesktopNoticeNow();
    }
  }, delayMs);
}

function syncDesktopNoticeAutoDismiss(state: ManagerSnapshot): void {
  const cur = state.notice?.trim() || null;
  if (!cur) {
    clearDesktopNoticeTimer();
    desktopNoticeHovering = false;
    lastDesktopNoticeText = null;
    return;
  }
  if (cur !== lastDesktopNoticeText) {
    lastDesktopNoticeText = cur;
    desktopNoticeHovering = false;
    scheduleDesktopNoticeDismiss(cur);
  }
}

function renderDesktopNoticeToast(state: ManagerSnapshot): string {
  const rawText = state.notice?.trim();
  if (!rawText) return "";
  const text = tBackend(rawText);
  const isErr = /失败|错误|异常|拒绝|无法|失效|超时|failed|error|denied|invalid|expired|timeout|forbidden/i.test(rawText);
  return `
    <div id="wx-top-toast" class="wx-top-toast ${isErr ? "is-error" : "is-info"}" role="status" aria-live="polite">
      <span class="wx-top-toast-dot" aria-hidden="true"></span>
      <span class="wx-top-toast-text" title="${escapeHtml(text)}">${escapeHtml(text)}</span>
      <button id="dismiss-notice-btn" class="wx-top-toast-close" type="button" title="${tHtml("关闭提示")}" aria-label="${tHtml("关闭提示")}">×</button>
    </div>
  `;
}

function patchTopNoticeToastDom(state: ManagerSnapshot): boolean {
  const shell = document.querySelector<HTMLElement>(".desktop-shell, .mobile-shell");
  if (!shell) return false;
  const existing = document.querySelector<HTMLElement>("#wx-top-toast");
  const rawText = state.notice?.trim();
  if (!rawText) {
    existing?.remove();
    return true;
  }
  const text = tBackend(rawText);
  const isErr = /失败|错误|异常|拒绝|无法|失效|超时|failed|error|denied|invalid|expired|timeout|forbidden/i.test(rawText);
  if (existing) {
    existing.className = `wx-top-toast ${isErr ? "is-error" : "is-info"}`;
    const textEl = existing.querySelector<HTMLElement>(".wx-top-toast-text");
    if (textEl) {
      textEl.textContent = text;
      textEl.title = text;
    }
    return true;
  }
  const wrap = document.createElement("div");
  wrap.innerHTML = renderDesktopNoticeToast(state);
  const nextToast = wrap.firstElementChild;
  if (nextToast) {
    shell.appendChild(nextToast);
  }
  return true;
}

function clearDownloadToastTimer(): void {
  if (downloadToastTimer !== undefined) {
    window.clearTimeout(downloadToastTimer);
    downloadToastTimer = undefined;
  }
}

function scheduleDownloadToastDismiss(): void {
  clearDownloadToastTimer();
  if (!downloadToast || downloadToast.status === "started") return;
  downloadToastTimer = window.setTimeout(() => {
    downloadToast = null;
    if (!patchDownloadToastDom()) {
      rerenderPreservingScroll();
    }
  }, 12000);
}

const updateState: {
  checking: boolean;
  installing: boolean;
  result: UpdateCheckResult | null;
  progress: UpdateProgressEvent | null;
  error: string | null;
  outcomeStatus: string | null;
  outcomeMessage: string | null;
  lastCheckedAt: number;
  lastFailedAt: number;
} = {
  checking: false,
  installing: false,
  result: null,
  progress: null,
  error: null,
  outcomeStatus: null,
  outcomeMessage: null,
  lastCheckedAt: 0,
  lastFailedAt: 0,
};

function isUpdateDownloadMinimizable(): boolean {
  const stage = updateState.progress?.stage;
  return (
    updateState.installing &&
    updateState.outcomeStatus !== "restarting" &&
    (stage === "downloading" || stage === "verifying")
  );
}

function isUpdateModalCloseBlocked(): boolean {
  if (updateState.outcomeStatus === "restarting") return true;
  if (!updateState.installing) return false;
  return !isUpdateDownloadMinimizable();
}

function shouldShowBackgroundUpdatePill(): boolean {
  if (modal.kind === "update") return false;
  const prog = updateState.progress;
  if (!prog) return false;
  if (updateState.outcomeStatus === "installer_launched") return false;
  if (updateState.installing) {
    return prog.stage === "downloading" || prog.stage === "verifying" || prog.stage === "installing";
  }
  return (
    prog.stage === "ready" ||
    updateState.outcomeStatus === "restarting" ||
    updateState.outcomeStatus === "needs_permission"
  );
}

function formatBackgroundUpdatePill(placement: "rail" | "mobile"): {
  label: string;
  title: string;
  pct: number | null;
  ready: boolean;
} {
  const prog = updateState.progress;
  const ready =
    prog?.stage === "ready" ||
    updateState.outcomeStatus === "restarting" ||
    updateState.outcomeStatus === "needs_permission";
  if (ready) {
    return {
      label: placement === "rail" ? t("更新就绪") : t("更新就绪 · 安装"),
      title: t("更新已就绪，点击安装"),
      pct: 100,
      ready: true,
    };
  }
  if (prog?.stage === "installing") {
    return {
      label: placement === "rail" ? t("安装中") : t("正在安装更新…"),
      title: t("正在安装更新…"),
      pct: 100,
      ready: false,
    };
  }
  if (prog?.stage === "verifying") {
    return {
      label: placement === "rail" ? t("校验中") : t("正在校验更新…"),
      title: t("正在校验更新…"),
      pct: 100,
      ready: false,
    };
  }
  const pct = prog?.percent !== null && prog?.percent !== undefined ? Math.max(0, Math.min(100, Math.round(prog.percent))) : null;
  if (pct !== null) {
    return {
      label: placement === "rail" ? `${pct}%` : t("更新下载 {0}%", pct),
      title: `${t("更新下载 {0}%", pct)} · ${t("点击查看更新进度")}`,
      pct,
      ready: false,
    };
  }
  return {
    label: placement === "rail" ? t("下载中") : t("更新下载中…"),
    title: `${t("更新下载中…")} · ${t("点击查看更新进度")}`,
    pct: null,
    ready: false,
  };
}

function renderBackgroundUpdatePill(placement: "rail" | "mobile"): string {
  if (!shouldShowBackgroundUpdatePill()) return "";
  const info = formatBackgroundUpdatePill(placement);
  const barStyle = info.pct !== null ? `style="width:${info.pct}%"` : "";
  const barClass = info.pct === null ? "wx-bg-update-bar-fill indeterminate" : "wx-bg-update-bar-fill";
  return `
    <button id="bg-update-progress-pill" class="wx-bg-update-pill is-${placement} ${info.ready ? "is-ready" : ""}" data-bg-update-placement="${placement}" type="button" title="${escapeHtml(info.title)}">
      <span class="wx-bg-update-pill-dot" aria-hidden="true"></span>
      <span id="bg-update-pill-label" class="wx-bg-update-pill-label">${escapeHtml(info.label)}</span>
      <span class="wx-bg-update-bar" aria-hidden="true"><span id="bg-update-pill-bar" class="${barClass}" ${barStyle}></span></span>
    </button>
  `;
}

function patchBackgroundUpdatePillDom(): void {
  const existing = document.querySelector<HTMLElement>("#bg-update-progress-pill");
  if (!shouldShowBackgroundUpdatePill()) {
    existing?.remove();
    return;
  }
  const isMobile = Boolean(snapshot && isMobilePlatform(snapshot.platform));
  const placement: "rail" | "mobile" = isMobile ? "mobile" : "rail";
  const info = formatBackgroundUpdatePill(placement);
  if (existing && existing.dataset.bgUpdatePlacement === placement) {
    existing.classList.toggle("is-ready", info.ready);
    existing.title = info.title;
    const labelEl = existing.querySelector<HTMLElement>("#bg-update-pill-label");
    if (labelEl) labelEl.textContent = info.label;
    const barEl = existing.querySelector<HTMLElement>("#bg-update-pill-bar");
    if (barEl) {
      if (info.pct === null) {
        barEl.classList.add("indeterminate");
        barEl.style.width = "";
      } else {
        barEl.classList.remove("indeterminate");
        barEl.style.width = `${info.pct}%`;
      }
    }
    return;
  }
  existing?.remove();
  const wrap = document.createElement("div");
  wrap.innerHTML = renderBackgroundUpdatePill(placement);
  const el = wrap.firstElementChild;
  if (!el) return;
  if (placement === "rail") {
    const footer = document.querySelector<HTMLElement>(".wx-rail > .wx-rail-footer");
    if (footer?.parentElement) {
      footer.parentElement.insertBefore(el, footer);
    }
  } else {
    const shell = document.querySelector<HTMLElement>(".mobile-shell");
    if (shell) {
      shell.appendChild(el);
    }
  }
}

const scrollOffsets: Record<string, number> = {};

function toggleDesktopPin(itemId: string): void {
  if (desktopPinnedIds.has(itemId)) {
    desktopPinnedIds.delete(itemId);
  } else {
    desktopPinnedIds.add(itemId);
  }
  saveStringSetStorage(DESKTOP_PINNED_IDS_KEY, desktopPinnedIds);
}

let activeQuotaHoverKey = "";
let activeQuotaHoverHtml = "";
let suppressQuotaScrollHideUntil = 0;

function hideQuotaHoverPopover(): void {
  activeQuotaHoverKey = "";
  activeQuotaHoverHtml = "";
  const el = document.querySelector<HTMLElement>("#wx-quota-hover-popover");
  if (el) {
    el.style.display = "none";
  }
}

function showQuotaHoverPopover(stripEl: HTMLElement, fromRerender = false): void {
  if (!snapshot || isMobilePlatform(snapshot.platform) || modal.kind !== "none") {
    hideQuotaHoverPopover();
    return;
  }
  const providerId = stripEl.dataset.quotaHoverProvider;
  const uuid = stripEl.dataset.quotaHoverUuid;
  if (!providerId || !uuid) {
    hideQuotaHoverPopover();
    return;
  }
  const acc = snapshot.accounts.find((a) => a.providerId === providerId && a.uuid === uuid);
  if (!acc || (!acc.quotaDetail && !acc.quotaText)) {
    hideQuotaHoverPopover();
    return;
  }
  const key = `${providerId}:${uuid}`;

  let pop = document.querySelector<HTMLElement>("#wx-quota-hover-popover");
  if (!pop) {
    pop = document.createElement("div");
    pop.id = "wx-quota-hover-popover";
    pop.className = "wx-quota-popover";
    document.body.appendChild(pop);
  }

  const prov = snapshot.providers.find((p) => p.id === acc.providerId);
  const quotaState = resolveQuotaState(acc);
  const presence = resolveAccountPresence(snapshot, acc);
  const badgeTone =
    presence.state === "limited"
      ? "limited"
      : quotaState.status === "extra"
        ? "extra"
        : quotaState.status === "low" || presence.state === "low"
          ? "low"
          : "normal";
  const badgeText =
    badgeTone === "limited"
      ? t("已限额")
      : badgeTone === "extra"
        ? t("用额外")
        : badgeTone === "low"
          ? t("额度偏低")
          : t("在线可用");
  const detailHtml = acc.quotaDetail
    ? `${renderQuotaDetailPanel(acc.quotaDetail, quotaState)}${
        acc.quotaDetail.extraSubtext
          ? `<div class="wx-quota-popover-note">${escapeHtml(tBackend(acc.quotaDetail.extraSubtext))}</div>`
          : ""
      }`
    : `<div class="wx-quota-popover-fallback">${escapeHtml(tBackend(acc.quotaText || ""))}</div>`;

  const nextHtml = `
    <div class="wx-quota-popover-head">
      <div class="wx-quota-popover-title-wrap">
        <span class="wx-quota-popover-title">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
        <span class="wx-quota-popover-sub">${escapeHtml(prov ? localizeProviderShortName(prov) : acc.providerId)}</span>
      </div>
      <span class="wx-quota-popover-badge ${badgeTone}"><i></i>${escapeHtml(badgeText)}</span>
    </div>
    <div class="wx-quota-popover-body">${detailHtml}${renderQuotaTime(acc)}</div>
  `;

  const rowRect = (stripEl.closest<HTMLElement>(".wx-chat-row, .wx-contact-row") || stripEl).getBoundingClientRect();
  const middleCol = stripEl.closest<HTMLElement>(".wx-middle-col");
  const colRect = middleCol?.getBoundingClientRect() ?? rowRect;
  const left = Math.max(8, Math.round(colRect.left + 8));
  const width = Math.max(168, Math.round(colRect.width - 16));
  const wasVisible = pop.style.display === "block" && pop.style.visibility !== "hidden";

  if (wasVisible && activeQuotaHoverKey === key && activeQuotaHoverHtml === nextHtml && !fromRerender) {
    return;
  }

  activeQuotaHoverKey = key;
  if (activeQuotaHoverHtml !== nextHtml) {
    pop.innerHTML = nextHtml;
    activeQuotaHoverHtml = nextHtml;
  }

  pop.style.left = `${left}px`;
  pop.style.width = `${width}px`;
  if (!wasVisible) {
    pop.style.visibility = "hidden";
    pop.style.display = "block";
  }

  const popHeight = pop.offsetHeight || 96;
  const top =
    rowRect.bottom + 6 + popHeight <= window.innerHeight - 8
      ? Math.round(rowRect.bottom + 6)
      : Math.max(8, Math.round(rowRect.top - popHeight - 6));
  pop.style.top = `${top}px`;
  pop.style.visibility = "visible";
}

function renderGroupAvatarGrid(
  state: ManagerSnapshot,
  group: GroupChatRecord,
  sizeClass = ""
): string {
  const members = group.members.slice(0, 4);
  if (members.length === 0) {
    return `<div class="wx-group-grid-empty ${sizeClass}">${tHtml("群")}</div>`;
  }
  const cells = members
    .map((m) => {
      const meta = resolveMemberMeta(state, m);
      const avUrl = resolveAccountAvatarUrl(meta.acc);
      if (avUrl) {
        return `<span class="wx-gg-cell"><img src="${escapeHtml(avUrl)}" alt="" /></span>`;
      }
      const ch = Array.from((meta.alias || "A").trim())[0] || "A";
      const pid = m.providerId;
      const tone =
        pid === "cue"
          ? "cue"
          : pid === "hark"
            ? "hark"
            : pid === "muse"
              ? "muse"
              : pid === "xiaodou"
                ? "xiaodou"
                : pid === "dot"
                  ? "dot"
                  : pid === "api" || pid === "cli"
                  ? "ext"
                  : "default";
      return `<span class="wx-gg-cell ${tone}">${escapeHtml(ch.toUpperCase())}</span>`;
    })
    .join("");
  return `<div class="wx-group-grid count-${members.length} ${sizeClass}">${cells}</div>`;
}

function normalizeCloudProviderUi(provider?: CloudSyncProvider | null): "self_hosted" | "webdav" {
  return provider === "webdav" ? "webdav" : "self_hosted";
}

function loadSavedIncludeProxy(fallback: boolean): boolean {
  try {
    const raw = localStorage.getItem(SYNC_INCLUDE_PROXY_KEY);
    if (raw === "1") return true;
    if (raw === "0") return false;
  } catch {
  }
  return fallback;
}

function getCloudSyncIndicator(state: ManagerSnapshot): {
  dotClass: "online" | "connecting" | "idle";
  badgeClass: "online" | "connecting" | "offline";
  badgeText: string;
  subtitle: string;
  tooltip: string;
} | null {
  const w = state.settings.webdav;
  if (!w) return null;
  if (w.provider === "self_hosted" && w.authToken) {
    const st = state.selfHostedSyncStatus;
    const connected = Boolean(st?.connected);
    const connecting = Boolean(st?.connecting);
    const badgeText = connected
      ? t("已实时连接")
      : connecting
        ? t("连接中...")
        : t("未实时连接");
    let host = w.url || "";
    try {
      host = new URL(w.url).host || host;
    } catch {
    }
    const userLabel = w.username || "-";
    return {
      dotClass: connected ? "online" : connecting ? "connecting" : "idle",
      badgeClass: connected ? "online" : connecting ? "connecting" : "offline",
      badgeText,
      subtitle: host ? `${userLabel} · ${host}` : userLabel,
      tooltip: t(
        "自建实时同步 · {0} ({1}) · {2}",
        userLabel,
        host || "-",
        badgeText
      ),
    };
  }
  if (w.provider === "webdav" && w.autoSyncEnabled) {
    let host = w.url || "";
    try {
      host = new URL(w.url).host || host;
    } catch {
    }
    return {
      dotClass: "online",
      badgeClass: "online",
      badgeText: t("WebDAV 已启用"),
      subtitle: host || t("WebDAV 自动同步"),
      tooltip: t("WebDAV 自动同步 · {0}", host || "-"),
    };
  }
  return null;
}

function renderDesktopLeftRail(state: ManagerSnapshot): string {
  const html = renderRailPanel({
    state,
    desktopTab,
    chatPlatformFilter,
    viewMode,
    themeMode,
    themeLabelText: themeLabel(themeMode),
    themeIconSvg: themeIcon(themeMode),
    hasUpdate: Boolean(updateState.result?.hasUpdate),
    latestVersion: updateState.result?.latestVersion,
    syncInd: getCloudSyncIndicator(state),
    pinnedRailProviders: getPinnedRailProviders(state),
    railAppsPickerOpen,
    builtinBrowserOpen,
  });
  const bgUpdateHtml = renderBackgroundUpdatePill("rail");
  const railUtilHtml = `
    <div class="wx-rail-util-strip">
      <button id="desktop-quick-ask-btn" class="wx-rail-util-btn" type="button" title="${tHtml("全局快问")}">${ICON_BOLT}<span>${tHtml("快问")}</span></button>
      <button class="wx-rail-util-btn" data-open-chrome-profile="1" type="button" title="${tHtml("独立真 Chrome · 官方 Muse 插件（默认）")}">${ICON_GLOBE}<span>Chrome</span></button>
      <button class="wx-rail-util-btn" data-open-muse-gallery="gallery" type="button" title="${tHtml("Muse 工作台")}">${ICON_DASHBOARD}<span>Muse</span></button>
      <button id="desktop-pin-top-btn" class="wx-rail-util-btn ${mainWindowAlwaysOnTop ? "active" : ""}" type="button" title="${mainWindowAlwaysOnTop ? tHtml("取消置顶窗口") : tHtml("窗口置顶")}">${ICON_PIN}<span>${mainWindowAlwaysOnTop ? tHtml("已置顶") : tHtml("置顶")}</span></button>
    </div>
  `;
  return html.replace('<div class="wx-rail-footer">', `${bgUpdateHtml}${railUtilHtml}<div class="wx-rail-footer">`);
}

function renderDesktopQuickMenu(state: ManagerSnapshot): string {
  if (!desktopQuickMenuOpen) return "";
  const enabledProviders = state.providers.filter((p) => p.enabled);
  return `
    <div id="desktop-quick-backdrop" class="wx-plus-backdrop"></div>
    <div class="wx-plus-menu" role="menu">
      <button class="wx-plus-item" data-desktop-quick-action="create-group" type="button">
        <span class="wx-plus-icon">${ICON_GROUP}</span>
        <span>${tHtml("发起多 AI 群聊")}</span>
      </button>
      <button class="wx-plus-item" data-desktop-quick-action="new-note" type="button">
        <span class="wx-plus-icon">${ICON_NOTEBOOK_SM}</span>
        <span>${tHtml("新建笔记本条目")}</span>
      </button>
      <button class="wx-plus-item" data-open-chrome-profile="1" type="button">
        <span class="wx-plus-icon">${ICON_GLOBE}</span>
        <span>${tHtml("独立真 Chrome · 官方 Muse 插件")}</span>
      </button>
      <button class="wx-plus-item" data-open-muse-gallery="gallery" type="button">
        <span class="wx-plus-icon">${ICON_DASHBOARD}</span>
        <span>${tHtml("Muse 工作台")}</span>
      </button>
      <button class="wx-plus-item" data-open-arena="1" type="button">
        <span class="wx-plus-icon">${ICON_GROUP}</span>
        <span>${tHtml("多开竞技场")}</span>
      </button>
      <button class="wx-plus-item" data-open-batch-queue="1" type="button">
        <span class="wx-plus-icon">${ICON_BOLT}</span>
        <span>${tHtml("批量队列")}</span>
      </button>
      <button class="wx-plus-item" data-capture-region-ask="1" type="button">
        <span class="wx-plus-icon">${ICON_SEARCH}</span>
        <span>${tHtml("区域截图快问")}</span>
      </button>
      <button class="wx-plus-item" data-open-workspace-editor="1" type="button">
        <span class="wx-plus-icon">${ICON_SETTINGS}</span>
        <span>${tHtml("工作区")}</span>
      </button>
      <div class="wx-plus-divider"></div>
      ${enabledProviders
        .map(
          (p) => `
        <button class="wx-plus-item" data-desktop-quick-add="${escapeHtml(p.id)}" type="button">
          <span class="wx-plus-icon">${renderProviderLogo(p, "wx-plus-logo")}</span>
          <span>${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}</span>
        </button>
      `
        )
        .join("")}
      <div class="wx-plus-divider"></div>
      <button class="wx-plus-item" data-desktop-quick-action="custom-provider" type="button">
        <span class="wx-plus-icon">${ICON_PLUS}</span>
        <span>${tHtml("添加自定义 AI 站点")}</span>
      </button>
      <button class="wx-plus-item" data-desktop-quick-action="external" type="button">
        <span class="wx-plus-icon">${ICON_CONTACTS}</span>
        <span>${tHtml("管理 API / CLI 成员")}</span>
      </button>
      <button class="wx-plus-item" data-desktop-quick-action="proxy-pool" type="button">
        <span class="wx-plus-icon">${ICON_POOL_RAIL}</span>
        <span>${tHtml("管理代理池")}</span>
      </button>
      <button class="wx-plus-item" data-desktop-quick-action="sync" type="button">
        <span class="wx-plus-icon">${ICON_SYNC}</span>
        <span>${tHtml("多端加密同步")}</span>
      </button>
    </div>
  `;
}

function buildChatPlatformFilterPills(state: ManagerSnapshot): ChatFilterPill[] {
  const pills: ChatFilterPill[] = [{ id: "all", label: t("全部"), hasUnread: false, hasAlert: false }];
  if (state.groupChats.length > 0) {
    pills.push({
      id: "group",
      label: t("群聊"),
      hasUnread: state.groupChats.some((g) => getUnreadCount(unreadKeyForGroup(g.id)) > 0),
      hasAlert: state.groupChats.some((g) => groupHasNeedsAuth(g)),
    });
  }
  const byProvider = new Map<string, AccountRecord[]>();
  for (const acc of state.accounts) {
    const arr = byProvider.get(acc.providerId);
    if (arr) arr.push(acc);
    else byProvider.set(acc.providerId, [acc]);
  }
  for (const prov of state.providers) {
    if (!prov.enabled) continue;
    const accs = byProvider.get(prov.id) ?? [];
    if (prov.isCustom && accs.length === 0) continue;
    pills.push({
      id: prov.id,
      label: localizeProviderShortName(prov),
      hasUnread: accs.some((a) => getUnreadCount(unreadKeyForAccount(a.providerId, a.uuid)) > 0),
      hasAlert: accs.some((a) => {
        const p = resolveAccountPresence(state, a);
        return p.state === "offline" || p.state === "limited";
      }),
    });
  }
  const exts = state.externalAgents ?? [];
  if (exts.length > 0) {
    pills.push({
      id: "external",
      label: "API/CLI",
      hasUnread: exts.some((e) =>
        getUnreadCount(unreadKeyForAccount(e.kind === "openai_api" ? "api" : "cli", e.id)) > 0
      ),
      hasAlert: false,
    });
  }
  return pills;
}

function resolveEffectiveChatFilter(pills: ChatFilterPill[]): string {
  return pills.some((p) => p.id === chatPlatformFilter) ? chatPlatformFilter : "all";
}

function matchesChatFilterForHit(hit: GlobalSearchHit, filter: string): boolean {
  if (filter === "all") return true;
  if (filter === "group") return hit.kind === "group";
  if (filter === "external") {
    return hit.kind !== "group" && (hit.providerId === "api" || hit.providerId === "cli");
  }
  return hit.kind !== "group" && hit.providerId === filter;
}

function collectRemarkFilterTags(state: ManagerSnapshot): Array<{ tag: string; count: number }> {
  const enabledSet = new Set(state.providers.filter((p) => p.enabled).map((p) => p.id));
  const counts = new Map<string, number>();
  let totalRemarked = 0;
  for (const acc of state.accounts) {
    if (!enabledSet.has(acc.providerId)) continue;
    const tag = (acc.remark ?? "").trim();
    if (!tag) continue;
    totalRemarked += 1;
    counts.set(tag, (counts.get(tag) ?? 0) + 1);
  }
  if (activeRemarkFilter && !counts.has(activeRemarkFilter)) {
    activeRemarkFilter = null;
  }
  if (totalRemarked < 2) {
    activeRemarkFilter = null;
    return [];
  }
  return Array.from(counts.entries())
    .map(([tag, count]) => ({ tag, count }))
    .sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag));
}

function renderRemarkFilterBar(state: ManagerSnapshot, variant: "desktop" | "mobile"): string {
  const tags = collectRemarkFilterTags(state);
  if (tags.length === 0) return "";
  return `
    <div class="wx-remark-filter-bar ${variant === "mobile" ? "is-mobile" : ""}" role="tablist" aria-label="${tHtml("备注标签")}">
      <button class="wx-remark-filter-pill ${activeRemarkFilter === null ? "active" : ""}" data-remark-filter="" role="tab" aria-selected="${activeRemarkFilter === null}" type="button">#${tHtml("全部")}</button>
      ${tags
        .map(({ tag }) => {
          const active = activeRemarkFilter === tag;
          return `<button class="wx-remark-filter-pill ${active ? "active" : ""}" data-remark-filter="${escapeHtml(tag)}" role="tab" aria-selected="${active}" type="button">#${escapeHtml(tag)}</button>`;
        })
        .join("")}
    </div>
  `;
}

function renderChatPlatformFilterBar(pills: ChatFilterPill[], variant: "desktop" | "mobile"): string {
  if (pills.length <= 2) return "";
  const activeId = resolveEffectiveChatFilter(pills);
  return `
    <div class="wx-chat-filter-bar ${variant === "mobile" ? "is-mobile" : ""}" role="tablist">
      ${pills
        .map((p) => {
          const active = p.id === activeId;
          const dotHtml =
            !active && p.hasUnread
              ? `<span class="wx-filter-dot unread"></span>`
              : !active && p.hasAlert
                ? `<span class="wx-filter-dot alert"></span>`
                : "";
          return `<button class="wx-chat-filter-pill ${active ? "active" : ""}" data-chat-filter="${escapeHtml(p.id)}" role="tab" aria-selected="${active}" type="button">${escapeHtml(p.label)}${dotHtml}</button>`;
        })
        .join("")}
    </div>
  `;
}

function renderDesktopChatsTab(state: ManagerSnapshot, query: string): string {
  const providerMap = new Map(state.providers.map((p) => [p.id, p]));
  const directChatMap = new Map<string, CueDirectChatRecord>();
  for (const dc of state.cueDirectChats ?? []) {
    directChatMap.set(`${dc.providerId ?? "cue"}:${dc.accountUuid}`, dc);
  }
  const q = query.trim().toLowerCase();
  const effectiveFilter = chatPlatformFilter === "all"
    ? "all"
    : resolveEffectiveChatFilter(buildChatPlatformFilterPills(state));
  collectRemarkFilterTags(state);
  const remarkFilter = activeRemarkFilter;

  type ChatEntry = {
    id: string;
    pinned: boolean;
    active: boolean;
    orderRank: number;
    timeMs: number;
    target: SidebarSwitchTarget;
    html: string;
  };

  const entries: ChatEntry[] = [];

  if (!remarkFilter && (effectiveFilter === "all" || effectiveFilter === "group")) {
    for (const g of state.groupChats) {
    if (q && !g.name.toLowerCase().includes(q)) {
      const memberNames = g.members
        .map((m) => resolveMemberMeta(state, m).alias)
        .join(" ");
      if (!memberNames.toLowerCase().includes(q)) continue;
    }
    const lastMsg = g.messages[g.messages.length - 1];
    const lastTs = lastMsg?.createdAtMs ?? g.createdAtMs;
    const rawPreview = lastMsg
      ? lastMsg.content.trim()
        ? `${lastMsg.role === "user" && (!lastMsg.senderName || lastMsg.senderName === "我") ? t("我") : lastMsg.senderName || "AI"}: ${lastMsg.content.trim()}`
        : lastMsg.media && lastMsg.media.length > 0
          ? t("{0}: [附件 {1}]", lastMsg.senderName || "AI", lastMsg.media.length)
          : t("{0} 位成员协同", g.members.length)
      : t("{0} 个 AI 成员 · 点击进入协同", g.members.length);
    const active = viewMode === "groups" && state.activeGroupId === g.id;
    const needsAuth = groupHasNeedsAuth(g);
    const id = `group:${g.id}`;
    const pinned = desktopPinnedIds.has(id);
    const unread = getUnreadCount(unreadKeyForGroup(g.id));

    entries.push({
      id,
      pinned,
      active,
      orderRank: 0,
      timeMs: lastTs,
      target: { kind: "group", groupId: g.id },
      html: `
        <div class="wx-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-select-group-id="${escapeHtml(g.id)}">
          <div class="wx-chat-avatar wx-group-avatar-wrap">
            ${renderGroupAvatarGrid(state, g)}
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : needsAuth ? `<span class="wx-presence-dot offline" title="${tHtml("部分成员需重新认证")}"></span>` : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(g.name)}</span>
              <span class="wx-brand-tag group">${tHtml("群({0})", g.members.length)}</span>
              <span class="wx-chat-time">${escapeHtml(formatShortTime(lastTs))}</span>
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview">${escapeHtml(rawPreview)}</span>
              <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
            </div>
          </div>
        </div>
      `,
    });
  }
  }

  for (const acc of state.accounts) {
    if (effectiveFilter !== "all" && effectiveFilter !== acc.providerId) continue;
    if (remarkFilter && (acc.remark ?? "").trim() !== remarkFilter) continue;
    const prov = providerMap.get(acc.providerId);
    if (!prov || !prov.enabled) continue;
    if (
      q &&
      !matchesAccountSearch(acc, q, prov) &&
      !(acc.proxyUrl ?? "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${acc.providerId}:${acc.uuid}`);
    const lastDirect = directChat?.messages[directChat.messages.length - 1];
    const pageError = findAccountPageError(state, acc);
    const quotaState = resolveQuotaState(acc);
    const active = viewMode === "provider" && isSameKey(state.activeAccount, acc);
    const switching = isSameKey(effectiveSwitchingKey(state), acc);
    const streamingDeadline = activeStreamingAccountKeys.get(`${acc.providerId}:${acc.uuid}`) ?? 0;
    const isBusy = switching || streamingDeadline > Date.now();
    const thresholdPct = state.settings.lowQuotaAlertThresholdPct ?? 10;
    const isLowQuota =
      acc.authState === "authenticated" &&
      thresholdPct > 0 &&
      acc.quotaPercent !== null &&
      acc.quotaPercent !== undefined &&
      acc.quotaPercent <= thresholdPct;
    const accHealth = proxyHealthMap.get(proxyHealthKey(acc.providerId, acc.uuid));
    const hasProxy = Boolean(acc.proxyPoolId || acc.proxyUrl);
    let proxyDotHtml = "";
    if (!isMobilePlatform(state.platform) && hasProxy && accHealth) {
      const { dotCls, dotTitle } = proxyDotDisplay(accHealth);
      proxyDotHtml = `<span class="wx-proxy-dot ${dotCls}" title="${escapeHtml(dotTitle)}"></span>`;
    }
    const lightweight = usesNativeDirectStage(acc);
    const presence = resolveAccountPresence(state, acc);
    const sidebarQuota = buildSidebarQuotaSummary(acc, presence, quotaState);
    const id = `acc:${acc.providerId}:${acc.uuid}`;
    const pinned = desktopPinnedIds.has(id);
    const isAlertSub = presence.state === "offline" || presence.state === "limited";
    let preview = "";
    if (presence.state === "offline") {
      preview = pageError ? tBackend(pageError) : t("需重登");
    } else if (presence.state === "limited" && !lastDirect) {
      preview = t("已限额{0}", presence.resetText ? ` · ${presence.resetText}` : "");
    } else if (lastDirect) {
      preview = lastDirect.content.trim()
        ? `${lastDirect.role === "user" ? t("我: ") : ""}${lastDirect.content.trim()}`
        : t("[附件 {0}]", lastDirect.media?.length ?? 1);
    } else if (sidebarQuota?.resetText) {
      preview = sidebarQuota.resetText;
    } else if (!sidebarQuota && acc.quotaText) {
      preview = tBackend(acc.quotaText);
    }
    const timeMs = lastDirect?.createdAtMs ?? acc.createdAtMs;
    const timeText = lastDirect ? formatShortTime(lastDirect.createdAtMs) : "";
    const unread = getUnreadCount(unreadKeyForAccount(acc.providerId, acc.uuid));
    const displayName = sidebarAccountName(acc);
    const modeTooltip = lightweight
      ? `${localizeProviderShortName(prov)} · ${t("⚡ 协议模式")}`
      : `${localizeProviderShortName(prov)} · ${t("网页隔离")}`;
    const orbHtml = renderQuotaOrb(acc, sidebarQuota, "row");

    entries.push({
      id,
      pinned,
      active,
      orderRank: 1,
      timeMs,
      target: { kind: "account", providerId: acc.providerId, uuid: acc.uuid },
      html: `
        <div class="wx-chat-row ${active ? "active" : ""} ${switching ? "switching" : ""} ${isBusy ? "is-busy" : ""} ${isLowQuota ? "is-low-quota" : ""} ${pinned ? "pinned" : ""} ${presence.state === "limited" ? "is-limited" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}">
          <div class="wx-chat-avatar ${isAlertSub ? "warn" : ""}">
            ${(() => {
              const av = resolveAccountAvatarUrl(acc);
              return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" draggable="false" />` : `<span>${escapeHtml(computeAvatarText(acc))}</span>`;
            })()}
            <span class="wx-micro-badge">${renderProviderLogo(prov, "wx-micro-logo")}</span>
            ${renderReadinessPip(resolveAccountReadinessPip(state, acc))}
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name" title="${escapeHtml(displayName)}">${escapeHtml(displayName)}</span>
              ${
                acc.remark?.trim()
                  ? `<button type="button" class="wx-remark-badge" data-remark-edit-provider="${escapeHtml(acc.providerId)}" data-remark-edit-uuid="${escapeHtml(acc.uuid)}" title="${escapeHtml(acc.remark)} · ${tHtml("点击编辑备注")}">${escapeHtml(acc.remark)}</button>`
                  : `<button type="button" class="wx-remark-add-btn" data-remark-edit-provider="${escapeHtml(acc.providerId)}" data-remark-edit-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("添加备注标签")}" aria-label="${tHtml("添加备注标签")}">+</button>`
              }
              ${(() => {
                const kr = resolveAccountKeepReadyBadge(state, acc);
                return kr ? `<span class="${kr.className}" title="${escapeHtml(kr.title)}">${escapeHtml(kr.label)}</span>` : "";
              })()}
              ${proxyDotHtml}
              <span class="wx-mode-icon-badge ${lightweight ? "proto" : "web"}" title="${escapeHtml(modeTooltip)}">${lightweight ? ICON_BOLT : ICON_GLOBE}</span>
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              ${preview ? `<span class="wx-chat-preview ${presence.state === "limited" ? "limited" : isAlertSub ? "warn" : ""}">${escapeHtml(preview)}</span>` : `<span class="wx-chat-preview-spacer"></span>`}
              <span class="wx-chat-sub-ops">
                <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
                <button class="wx-chat-del-btn ${presence.state === "offline" ? "always-show" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("移除该账号")}" type="button">${ICON_TRASH}</button>
              </span>
            </div>
          </div>
          ${orbHtml ? `<div class="wx-chat-orb-col">${orbHtml}</div>` : ""}
        </div>
      `,
    });
  }

  for (const ext of state.externalAgents ?? []) {
    if (remarkFilter) break;
    if (effectiveFilter !== "all" && effectiveFilter !== "external") continue;
    const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
    if (
      q &&
      !ext.name.toLowerCase().includes(q) &&
      !(ext.model || "").toLowerCase().includes(q) &&
      !(ext.command || "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${pid}:${ext.id}`);
    const lastDirect = directChat?.messages[directChat.messages.length - 1];
    const active =
      viewMode === "provider" &&
      state.activeAccount?.providerId === pid &&
      state.activeAccount?.uuid === ext.id;
    const id = `ext:${ext.id}`;
    const pinned = desktopPinnedIds.has(id);
    const preview = lastDirect?.content.trim()
      ? `${lastDirect.role === "user" ? t("我: ") : ""}${lastDirect.content.trim()}`
      : ext.kind === "openai_api"
        ? ext.model || ext.baseUrl || "OpenAI API"
        : [ext.command, ...ext.args].join(" ") || t("本地 CLI");
    const timeMs = lastDirect?.createdAtMs ?? ext.createdAtMs;
    const timeText = lastDirect ? formatShortTime(lastDirect.createdAtMs) : "";

    entries.push({
      id,
      pinned,
      active,
      orderRank: 2,
      timeMs,
      target: { kind: "external", providerId: pid, uuid: ext.id },
      html: `
        <div class="wx-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-desktop-ext-id="${escapeHtml(ext.id)}">
          <div class="wx-chat-avatar wx-ext-avatar">
            <span>${escapeHtml(Array.from(ext.name.trim())[0] || "A")}</span>
            ${active ? `<span class="wx-online-pip"></span>` : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(ext.name)}</span>
              <span class="wx-brand-tag ext">${ext.kind === "openai_api" ? "API" : "CLI"}</span>
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview">${escapeHtml(preview)}</span>
              <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
            </div>
          </div>
        </div>
      `,
    });
  }

  entries.sort((a, b) => {
    if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    if (a.orderRank !== b.orderRank) return a.orderRank - b.orderRank;
    if (a.orderRank === 0) return b.timeMs - a.timeMs;
    return 0;
  });
  desktopVisibleSidebarTargets = entries.map((e) => e.target);

  const searchHits = q
    ? searchAllMessages(state, query).filter((h) => matchesChatFilterForHit(h, effectiveFilter))
    : [];
  const hitsHtml =
    searchHits.length > 0
      ? `
        <div class="wx-search-hits-section">
          <div class="wx-search-hits-title">${tHtml("聊天记录 ({0})", searchHits.length)}</div>
          ${searchHits
            .map((h) => {
              const attrs =
                h.kind === "group"
                  ? `data-jump-hit-group="${escapeHtml(h.groupId!)}" data-jump-msg-id="${escapeHtml(h.msgId)}"`
                  : `data-jump-hit-provider="${escapeHtml(h.providerId!)}" data-jump-hit-uuid="${escapeHtml(h.accountUuid!)}" data-jump-hit-topic="${escapeHtml(h.topicId ?? "")}" data-jump-msg-id="${escapeHtml(h.msgId)}"`;
              return `
                <button class="wx-search-hit-row" ${attrs} type="button">
                  <div class="wx-search-hit-top">
                    <span class="wx-search-hit-name">${escapeHtml(h.title)}</span>
                    <span class="wx-brand-tag">${escapeHtml(h.badge)}</span>
                    <span class="wx-chat-time">${escapeHtml(formatShortTime(h.createdAtMs))}</span>
                  </div>
                  <div class="wx-search-hit-snippet">${escapeHtml(h.snippet)}</div>
                </button>
              `;
            })
            .join("")}
        </div>
      `
      : "";

  if (entries.length === 0 && searchHits.length === 0) {
    if (effectiveFilter !== "all") {
      const filterProv = providerMap.get(effectiveFilter);
      return `
        <div class="wx-empty-col">
          <div class="wx-empty-text">${tHtml("当前分类下暂无匹配会话")}</div>
          <div class="wx-empty-actions">
            ${filterProv && filterProv.enabled ? `<button class="wx-pill-btn primary" data-desktop-quick-add="${escapeHtml(filterProv.id)}" type="button">${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(filterProv)))}</button>` : ""}
            <button class="wx-pill-btn ${filterProv && filterProv.enabled ? "" : "primary"}" data-chat-filter="all" type="button">${tHtml("查看全部会话")}</button>
          </div>
        </div>
      `;
    }
    return `
      <div class="wx-empty-col">
        <div class="wx-empty-text">${q ? t("未找到匹配的会话或聊天记录") : t("暂无账号或群聊")}</div>
        <div class="wx-empty-actions">
          <button class="wx-pill-btn primary" data-desktop-quick-action="create-group" type="button">${tHtml("+ 发起群聊")}</button>
          <button class="wx-pill-btn" data-desktop-quick-add="muse" type="button">${tHtml("+ 添加账号")}</button>
        </div>
      </div>
    `;
  }

  return `<div class="wx-chat-list">${entries.map((e) => e.html).join("")}${hitsHtml}</div>`;
}

function renderDesktopGroupsTab(state: ManagerSnapshot, query: string): string {
  return renderGroupsPanel({
    state,
    query,
    viewMode,
    alertCount: countDashboardAlerts(state),
    renderGroupAvatarGrid,
  });
}

function renderDesktopPoolsTab(state: ManagerSnapshot, query: string): string {
  return renderPoolsPanel({
    state,
    query,
    importMode: poolsImportMode,
    subUrlDraft: poolsSubUrlDraft,
    subNameDraft: poolsSubNameDraft,
    subImporting: poolsSubImporting,
    subMessage: poolsSubMessage,
    clashDiscovering: poolsClashDiscovering,
    clashDiscovery: poolsClashDiscovery,
    clashControllerUrlDraft: poolsClashControllerUrlDraft,
    clashSecretDraft: poolsClashSecretDraft,
    clashError: poolsClashError,
    clashSwitchingGroup: poolsClashSwitchingGroup,
    assigningAccountKey: poolsAssigningAccountKey,
    assignFeedback: poolsAssignFeedback,
    renderVerification: (acc) => renderRouteVerification(state, acc),
    testingAccountKey: poolsTestingAccountKey,
    accountIpResultMap: poolsAccountIpResultMap,
    testingPoolId: poolsTestingPoolId,
    refreshingSubPoolId: poolsRefreshingSubPoolId,
    nodeLatencyMap: poolsNodeLatencyMap,
    resolvePoolNodeDisplayName,
    resolveAccountPoolSummary,
    batchOpen: poolsBatchOpen,
    batchSelectedKeys: poolsBatchSelectedKeys,
    batchTargetValue: poolsBatchTargetValue,
    batchRunning: poolsBatchRunning,
    batchProgress: poolsBatchProgress,
  });
}

type RoutePickerOpenState = {
  kind: "pools-account" | "account-modal";
  providerId?: string;
  uuid?: string;
  currentValue: string;
  directLabel: string;
  customUrl?: string;
  hasInvalidPinnedNode?: boolean;
  searchQuery: string;
  anchorEl: HTMLElement;
};

let activeRoutePicker: RoutePickerOpenState | null = null;

type RemarkPopoverState = {
  providerId: ProviderId;
  uuid: string;
  draft: string;
  saving: boolean;
  error: string;
  anchorEl: HTMLElement;
};

let activeRemarkPopover: RemarkPopoverState | null = null;
let drawerRemarkEditingKey: string | null = null;
let drawerRemarkDraft = "";
let drawerEmailEditingKey: string | null = null;
let drawerEmailDraft = "";
let drawerIdentitySaving = false;
let renameRemarkDraft = "";
let renameAccountEmailDraft = "";
let renameAccountEmailInitial = "";
let settingsMaskAccountEmailDraft = false;

function closeRemarkPopover(): void {
  activeRemarkPopover = null;
  document.querySelector("#wx-remark-popover")?.remove();
}

function positionRemarkPopover(pop: HTMLElement, stateOpen: RemarkPopoverState): boolean {
  const anchorRect = stateOpen.anchorEl.getBoundingClientRect();
  if (anchorRect.width === 0 && anchorRect.height === 0) return false;
  const midCol =
    stateOpen.anchorEl.closest<HTMLElement>(".wx-middle-col") ??
    document.querySelector<HTMLElement>(".wx-middle-col");
  const colRect = midCol?.getBoundingClientRect();
  let left = Math.max(8, Math.round(anchorRect.left));
  let width = 248;
  if (colRect && colRect.width > 120) {
    // Keep strictly inside .wx-middle-col so desktop child WebViews never occlude it.
    left = Math.max(8, Math.round(colRect.left + 6));
    width = Math.max(210, Math.round(colRect.width - 12));
  } else {
    width = Math.min(260, window.innerWidth - 16);
    left = Math.max(8, Math.min(left, window.innerWidth - width - 8));
  }
  pop.style.left = `${left}px`;
  pop.style.width = `${width}px`;
  const spaceBelow = window.innerHeight - anchorRect.bottom - 10;
  const spaceAbove = anchorRect.top - 10;
  if (spaceBelow < 185 && spaceAbove > spaceBelow) {
    pop.style.top = "auto";
    pop.style.bottom = `${Math.max(8, Math.round(window.innerHeight - anchorRect.top + 4))}px`;
  } else {
    pop.style.bottom = "auto";
    pop.style.top = `${Math.round(anchorRect.bottom + 4)}px`;
  }
  return true;
}

async function saveAccountRemark(providerId: ProviderId, uuid: string, rawRemark: string): Promise<boolean> {
  const clean = Array.from(rawRemark.trim()).slice(0, 32).join("");
  try {
    snapshot = await invoke<ManagerSnapshot>("rename_account", {
      providerId,
      uuid,
      alias: "",
      remark: clean,
    });
    rerenderPreservingScroll();
    return true;
  } catch (err) {
    showInlineNotice(tBackend(String(err)));
    return false;
  }
}

async function saveAccountEmail(providerId: ProviderId, uuid: string, rawEmail: string): Promise<boolean> {
  const clean = Array.from(rawEmail.trim()).slice(0, 120).join("");
  try {
    snapshot = await invoke<ManagerSnapshot>("rename_account", {
      providerId,
      uuid,
      alias: "",
      accountEmail: clean,
    });
    rerenderPreservingScroll();
    return true;
  } catch (err) {
    showInlineNotice(tBackend(String(err)));
    return false;
  }
}

async function toggleMaskAccountEmailAction(): Promise<void> {
  if (!snapshot) return;
  const s = snapshot.settings;
  const nextMasked = !Boolean(s.maskAccountEmail);
  await callCommand("update_app_settings", {
    minimizeToTray: s.minimizeToTray,
    globalShortcut: s.globalShortcut,
    autoApprove: Boolean(s.autoApprove),
    isolateSameProxyKeepAlive: Boolean(s.isolateSameProxyKeepAlive),
    maxWarmDesktopViews: s.maxWarmDesktopViews ?? 10,
    idleReclaimMins: s.idleReclaimMins ?? 30,
    silentSyncIntervalMins: s.silentSyncIntervalMins ?? 15,
    enableProtocolTransport: s.enableProtocolTransport ?? true,
    uiZoomPercent: clampUiZoomPercent(s.uiZoomPercent),
    replyNotificationEnabled: s.replyNotificationEnabled ?? true,
    replySoundEnabled: s.replySoundEnabled ?? true,
    replySoundPreset: s.replySoundPreset ?? "chime",
    replySoundVolume: s.replySoundVolume ?? 85,
    replySoundCustomName: s.replySoundCustomName ?? null,
    replySoundCustomDataUrl: s.replySoundCustomDataUrl ?? null,
    clearReplySoundCustom: false,
    notifyOnlyWhenBackground: Boolean(s.notifyOnlyWhenBackground),
    persistentKeepAliveEnabled: s.persistentKeepAliveEnabled ?? true,
    maskAccountEmail: nextMasked,
  });
}

function renderRemarkPopover(): void {
  document.querySelector("#wx-remark-popover")?.remove();
  const cur = activeRemarkPopover;
  if (!cur) return;
  const pop = document.createElement("div");
  pop.id = "wx-remark-popover";
  pop.className = "wx-remark-popover";
  pop.setAttribute("role", "dialog");
  pop.setAttribute("aria-label", t("备注标签"));
  const presetsHtml = ACCOUNT_REMARK_PRESETS.map((preset) => {
    const label = t(preset);
    const active = cur.draft.trim() === preset || cur.draft.trim() === label;
    return `<button type="button" class="wx-remark-chip ${active ? "active" : ""}" data-remark-preset="${escapeHtml(label)}" ${cur.saving ? "disabled" : ""}>${escapeHtml(label)}</button>`;
  }).join("");
  pop.innerHTML = `
    <div class="wx-remark-popover-head">
      <span>${tHtml("备注标签")}</span>
      <button type="button" id="wx-remark-popover-close" class="wx-drawer-close" aria-label="${tHtml("关闭")}">×</button>
    </div>
    <div class="wx-remark-presets">${presetsHtml}</div>
    <input id="wx-remark-popover-input" class="modal-input" maxlength="32" placeholder="${tHtml("输入自定义备注（最多 32 字）")}" value="${escapeHtml(cur.draft)}" ${cur.saving ? "disabled" : ""} />
    ${cur.error ? `<div class="update-error-box">${escapeHtml(tBackend(cur.error))}</div>` : ""}
    <div class="wx-remark-popover-ops">
      <button type="button" id="wx-remark-popover-clear" class="mini-btn" ${cur.saving ? "disabled" : ""}>${tHtml("清除")}</button>
      <button type="button" id="wx-remark-popover-save" class="mini-btn primary" ${cur.saving ? "disabled" : ""}>${cur.saving ? tHtml("保存中...") : tHtml("保存")}</button>
    </div>
  `;
  document.body.appendChild(pop);
  if (!positionRemarkPopover(pop, cur)) {
    closeRemarkPopover();
    return;
  }
  const commit = async (val: string) => {
    if (!activeRemarkPopover || activeRemarkPopover !== cur || cur.saving) return;
    cur.saving = true;
    cur.error = "";
    renderRemarkPopover();
    const ok = await saveAccountRemark(cur.providerId, cur.uuid, val);
    if (ok) {
      closeRemarkPopover();
    } else if (activeRemarkPopover === cur) {
      cur.saving = false;
      renderRemarkPopover();
    }
  };
  pop.addEventListener("click", (ev) => ev.stopPropagation());
  pop.querySelector("#wx-remark-popover-close")?.addEventListener("click", () => closeRemarkPopover());
  pop.querySelectorAll<HTMLButtonElement>("[data-remark-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const preset = btn.dataset.remarkPreset ?? "";
      cur.draft = preset;
      void commit(preset);
    });
  });
  const inputEl = pop.querySelector<HTMLInputElement>("#wx-remark-popover-input");
  inputEl?.addEventListener("input", () => {
    cur.draft = inputEl.value;
    cur.error = "";
  });
  inputEl?.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      ev.preventDefault();
      void commit(cur.draft);
    } else if (ev.key === "Escape") {
      ev.preventDefault();
      ev.stopPropagation();
      closeRemarkPopover();
    }
  });
  pop.querySelector("#wx-remark-popover-clear")?.addEventListener("click", () => {
    cur.draft = "";
    void commit("");
  });
  pop.querySelector("#wx-remark-popover-save")?.addEventListener("click", () => {
    void commit(cur.draft);
  });
  if (!cur.saving) {
    inputEl?.focus();
    inputEl?.select();
  }
}

function openRemarkPopoverFromTrigger(trigger: HTMLElement): void {
  if (!snapshot) return;
  const providerId = trigger.dataset.remarkEditProvider as ProviderId | undefined;
  const uuid = trigger.dataset.remarkEditUuid;
  if (!providerId || !uuid) return;
  if (
    activeRemarkPopover &&
    activeRemarkPopover.providerId === providerId &&
    activeRemarkPopover.uuid === uuid
  ) {
    closeRemarkPopover();
    return;
  }
  closeRoutePicker();
  const acc = snapshot.accounts.find((a) => a.providerId === providerId && a.uuid === uuid);
  if (!acc) return;
  activeRemarkPopover = {
    providerId,
    uuid,
    draft: acc.remark ?? "",
    saving: false,
    error: "",
    anchorEl: trigger,
  };
  renderRemarkPopover();
}

function closeRoutePicker(): void {
  activeRoutePicker = null;
  document.querySelector("#route-picker-popover")?.remove();
}

function resolveAnchorInvalidPinned(stateOpen: RoutePickerOpenState): boolean {
  if (!snapshot) return false;
  if (stateOpen.kind === "account-modal" && (modal.kind === "add" || modal.kind === "rename")) {
    const pid = modal.proxyPoolIdDraft.trim();
    const nid = modal.proxyPoolNodeIdDraft.trim();
    const pool = pid ? (snapshot.proxyPools ?? []).find((p) => p.id === pid) : undefined;
    if (!pid || !pool || !nid) return false;
    if (nid.startsWith("manual:")) return !pool.proxies.includes(nid.slice("manual:".length));
    return !(pool.subscriptionNodes ?? []).some((n) => n.enabled && !n.unsupported && n.id === nid);
  }
  if (stateOpen.kind === "pools-account" && stateOpen.providerId && stateOpen.uuid) {
    const acc = snapshot.accounts.find(
      (a) => a.providerId === stateOpen.providerId && a.uuid === stateOpen.uuid
    );
    const pid = acc?.proxyPoolId?.trim();
    const nid = acc?.proxyPoolNodeId?.trim();
    const pool = pid ? (snapshot.proxyPools ?? []).find((p) => p.id === pid) : undefined;
    if (!pid || !pool || !nid) return false;
    if (nid.startsWith("manual:")) return !pool.proxies.includes(nid.slice("manual:".length));
    return !(pool.subscriptionNodes ?? []).some((n) => n.enabled && !n.unsupported && n.id === nid);
  }
  return false;
}

function positionRoutePickerPopover(pop: HTMLElement, stateOpen: RoutePickerOpenState): boolean {
  const anchorRect = stateOpen.anchorEl.getBoundingClientRect();
  if (anchorRect.width === 0 && anchorRect.height === 0) return false;
  let left = Math.max(8, Math.round(anchorRect.left));
  let width = 320;
  if (stateOpen.kind === "pools-account") {
    const midCol =
      stateOpen.anchorEl.closest<HTMLElement>(".wx-middle-col") ??
      (snapshot && !isMobilePlatform(snapshot.platform) && snapshot.activeAccount
        ? document.querySelector<HTMLElement>(".wx-middle-col")
        : null);
    const colRect = midCol?.getBoundingClientRect();
    if (colRect && colRect.width > 120) {
      // Keep strictly inside the left/middle column so native child WebView never occludes it.
      left = Math.max(8, Math.round(colRect.left + 4));
      width = Math.max(220, Math.round(colRect.width - 8));
    } else {
      width = Math.min(Math.max(anchorRect.width, 260), window.innerWidth - 16);
      left = Math.max(8, Math.min(anchorRect.left, window.innerWidth - width - 8));
    }
  } else {
    width = Math.min(Math.max(anchorRect.width, 360), window.innerWidth - 24);
    left = Math.max(12, Math.min(anchorRect.left, window.innerWidth - width - 12));
  }
  const spaceBelow = window.innerHeight - anchorRect.bottom - 10;
  const spaceAbove = anchorRect.top - 10;
  pop.style.left = `${left}px`;
  pop.style.width = `${width}px`;
  if (spaceBelow < 230 && spaceAbove > spaceBelow) {
    pop.style.top = "auto";
    pop.style.bottom = `${Math.max(8, Math.round(window.innerHeight - anchorRect.top + 4))}px`;
    pop.style.maxHeight = `${Math.max(160, Math.min(400, Math.floor(spaceAbove)))}px`;
  } else {
    pop.style.bottom = "auto";
    pop.style.top = `${Math.round(anchorRect.bottom + 4)}px`;
    pop.style.maxHeight = `${Math.max(160, Math.min(400, Math.floor(spaceBelow)))}px`;
  }
  return true;
}

async function applyPoolsAccountRoutePick(
  providerId: string,
  uuid: string,
  val: string | RouteChoice
): Promise<void> {
  if (!snapshot || poolsAssigningAccountKey || val === "custom") return;
  const before = findAccountRecord(snapshot, { providerId, uuid });
  if (!before) return;
  const keyStr = `${providerId}:${uuid}`;
  let choice: RouteChoice;
  if (typeof val !== "string") {
    if (val !== switchedRoutes.get(keyStr)?.previous || !canRestoreRoute(snapshot, val)) return;
    choice = val;
  } else if (val === "direct") {
    choice = { proxyUrl: null, proxyPoolId: null, proxyPoolNodeId: null };
  } else if (val.startsWith("pool:")) {
    const rest = val.slice(5);
    const sep = rest.indexOf("|");
    choice = { proxyUrl: null, proxyPoolId: sep < 0 ? rest : rest.slice(0, sep),
      proxyPoolNodeId: sep < 0 ? null : rest.slice(sep + 1) };
  } else return;
  poolsAssigningAccountKey = keyStr;
  poolsAssignFeedback = null;
  rerenderPreservingScroll();
  let saved: AccountRecord | undefined;
  try {
    snapshot = await invoke<ManagerSnapshot>("rename_account", {
      providerId, uuid, alias: "", timezone: null,
      proxyUrl: choice.proxyPoolId ? null : choice.proxyUrl ?? "",
      proxyPoolId: choice.proxyPoolId ?? "", proxyPoolNodeId: choice.proxyPoolNodeId ?? "",
      proxyViaRelay: Boolean(choice.proxyViaRelay),
    });
    saved = findAccountRecord(snapshot, before);
  } catch (err) {
    const text = redactProxyCredentialsInText(String(err));
    poolsAssignFeedback = { key: keyStr, ok: false, text };
    if (desktopTab !== "pools" || isMobilePlatform(snapshot.platform)) showInlineNotice(text);
  } finally {
    poolsAssigningAccountKey = null;
    if (saved && !sameAccountRoute(before, saved)) {
      void verifyRouteSwitch(before, saved);
      if (switchingTrackedKey === keyStr) {
        armSwitchingSlowTimer(keyStr);
        void callCommand("switch_account", { providerId, uuid }, { providerId, uuid });
      }
    } else {
      rerenderPreservingScroll();
    }
  }
}

const PROXY_POOL_TEST_CONCURRENCY = 2;

async function runWithConcurrency<T>(
  items: T[],
  limit: number,
  worker: (item: T) => Promise<void>
): Promise<void> {
  if (items.length === 0) return;
  let nextIndex = 0;
  const workerCount = Math.min(Math.max(1, limit), items.length);
  await Promise.all(
    Array.from({ length: workerCount }, async () => {
      while (true) {
        const index = nextIndex++;
        if (index >= items.length) return;
        await worker(items[index]);
      }
    })
  );
}

function startPoolTest(pool: ProxyPool): void {
  const pending = new Set([
    ...(pool.subscriptionNodes ?? []).filter(n => n.enabled && !n.unsupported).map(n => n.id),
    ...pool.proxies,
  ]);
  for (const key of pending) poolsNodeLatencyMap.delete(`${pool.id}:${key}`);
  poolTestProgress.set(pool.id, { pending, total: pending.size, revision: poolRevision(pool) });
}

async function testPoolNodes(pool: ProxyPool, providerId: ProviderId): Promise<ProxyPoolNodeTestResult[]> {
  const progress = poolTestProgress.get(pool.id);
  const collected: ProxyPoolNodeTestResult[] = [];
  const test = async (rawProxies: string[], subscriptionNodes: SubscriptionNode[] | null) => {
    if (!progress || progress.cancelled) return;
    const rows = await probePoolNodes({
      providerId, rawProxies, subscriptionNodes, bypassTun: pool.bypassTun ?? true,
    }, (key, entry) => {
      if (progress.cancelled || poolTestProgress.get(pool.id) !== progress || !progress.pending.delete(key)) return;
      poolsNodeLatencyMap.set(`${pool.id}:${key}`, entry);
      if (!activeRoutePicker || poolProgressRender !== undefined) return;
      poolProgressRender = window.setTimeout(() => {
        poolProgressRender = undefined;
        if (activeRoutePicker && poolTestProgress.size) renderRoutePickerPopover();
      }, 150);
    });
    if (progress.cancelled || poolTestProgress.get(pool.id) !== progress) return;
    for (const row of rows) progress.pending.delete(row.nodeId || row.proxy);
    recordPoolNodeLatencies(poolsNodeLatencyMap, pool.id, rows);
    collected.push(...rows);
  };
  if (pool.subscriptionNodes?.length) await test([], pool.subscriptionNodes);
  if (pool.proxies.length) await test(pool.proxies, null);
  return collected;
}

async function testPoolsLatencies(mode: "missing" | "all"): Promise<void> {
  if (!snapshot) return;
  const curState = snapshot;
  const mobile = isMobilePlatform(curState.platform);
  const cache = mode === "missing" ? poolsNodeLatencyMap : undefined;
  const targets = (curState.proxyPools ?? [])
    .filter((pool) => !poolTestProgress.has(pool.id))
    .map((pool) => ({ ...pool, ...poolNodesToTest(pool, mobile, cache) }))
    .filter((pool) => pool.subscriptionNodes.length || pool.proxies.length);
  if (!targets.length) return;
  const jobs = targets.map(pool => ({
    pool, provider: resolveProxyPoolTestProviderId(
      [], curState.selectedProviderId, pool.subscriptionNodes.length > 0, curState.providers
    ),
  }));
  for (const pool of targets) startPoolTest(pool);
  try {
    // The button may have been rendered before its measurement expired.
    if (activeRoutePicker?.anchorEl.querySelector(".route-lat")) rerenderPreservingScroll();
    renderRoutePickerPopover();
  } catch (error) {
    for (const pool of targets) poolTestProgress.delete(pool.id);
    throw error;
  }
  await runWithConcurrency(jobs, PROXY_POOL_TEST_CONCURRENCY, async ({ pool, provider }) => {
    try {
      await testPoolNodes(pool, provider);
    } catch (error) {
      if (activeRoutePicker) showInlineNotice(redactProxyCredentialsInText(String(error)));
    } finally {
      poolTestProgress.delete(pool.id);
      if (activeRoutePicker) renderRoutePickerPopover();
    }
  });
  rerenderPreservingScroll();
}

function renderRoutePickerPopover(): void {
  if (!activeRoutePicker || !snapshot) {
    document.querySelector("#route-picker-popover")?.remove();
    return;
  }
  const st = activeRoutePicker;
  const pools = snapshot.proxyPools ?? [];
  let pop = document.querySelector<HTMLElement>("#route-picker-popover");
  const prevSearch = document.activeElement?.id === "route-picker-search-input"
    ? (document.activeElement as HTMLInputElement)
    : null;
  const selStart = prevSearch?.selectionStart ?? null;
  const selEnd = prevSearch?.selectionEnd ?? null;
  if (!pop) {
    pop = document.createElement("div");
    pop.id = "route-picker-popover";
    pop.className = "route-picker-popover";
    document.body.appendChild(pop);
  }
  if (!positionRoutePickerPopover(pop, st)) {
    closeRoutePicker();
    return;
  }
  const listTop = pop.querySelector(".route-picker-list")?.scrollTop ?? 0;
  pop.innerHTML = buildRoutePickerPopoverHtml({
    kind: st.kind,
    currentValue: st.currentValue,
    directLabel: st.directLabel,
    customUrl: st.customUrl,
    hasInvalidPinnedNode: resolveAnchorInvalidPinned(st),
    searchQuery: st.searchQuery,
    pools,
    nodeLatencyMap: poolsNodeLatencyMap,
    testingPoolIds: new Set(poolTestProgress.keys()),
    testProgress: poolTestProgress,
    mobile: isMobilePlatform(snapshot.platform),
  });
  const list = pop.querySelector(".route-picker-list");
  if (list && listTop) list.scrollTop = listTop;
  const searchEl = pop.querySelector<HTMLInputElement>("#route-picker-search-input");
  if (prevSearch && searchEl) {
    searchEl.focus({ preventScroll: true });
    if (selStart !== null && selEnd !== null) {
      try {
        searchEl.setSelectionRange(selStart, selEnd);
      } catch {}
    }
  }
  searchEl?.addEventListener("input", () => {
    if (!activeRoutePicker) return;
    activeRoutePicker.searchQuery = searchEl.value;
    if (list) list.scrollTop = 0;
    renderRoutePickerPopover();
  });
  pop.querySelector("#route-picker-speedtest-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    void testPoolsLatencies("all");
  });
  pop.querySelectorAll<HTMLButtonElement>("[data-route-pick-value]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      if (btn.disabled) return;
      const raw = btn.dataset.routePickValue ?? "direct";
      const curPicker = activeRoutePicker;
      closeRoutePicker();
      if (!curPicker) return;
      if (curPicker.kind === "pools-account" && curPicker.providerId && curPicker.uuid) {
        void applyPoolsAccountRoutePick(curPicker.providerId, curPicker.uuid, raw);
      } else if (curPicker.kind === "account-modal" && (modal.kind === "add" || modal.kind === "rename")) {
        if (raw === "direct") {
          modal.proxyPoolIdDraft = "";
          modal.proxyPoolNodeIdDraft = "";
          modal.proxyDraft = "";
          modal.proxyViaRelayDraft = false;
          modal.customProxyMode = false;
        } else if (raw === "custom") {
          modal.proxyPoolIdDraft = "";
          modal.proxyPoolNodeIdDraft = "";
          if (snapshot && isMobilePlatform(snapshot.platform)) modal.proxyViaRelayDraft = false;
          modal.customProxyMode = true;
        } else if (raw.startsWith("pool:")) {
          const rest = raw.slice("pool:".length);
          const sep = rest.indexOf("|");
          modal.proxyPoolIdDraft = sep >= 0 ? rest.slice(0, sep) : rest;
          modal.proxyPoolNodeIdDraft = sep >= 0 ? rest.slice(sep + 1) : "";
          modal.proxyDraft = "";
          modal.proxyViaRelayDraft = false;
          modal.customProxyMode = false;
        }
        modal.proxyTestResult = null;
        modal.error = undefined;
        render();
      }
    });
  });
}

function openRoutePickerFromTrigger(trigger: HTMLElement): void {
  if (!snapshot || (trigger as HTMLButtonElement).disabled) return;
  const kind = trigger.dataset.routePickerKind === "account-modal" ? "account-modal" : "pools-account";
  const providerId = trigger.dataset.routeProvider;
  const uuid = trigger.dataset.routeUuid;
  const currentValue = trigger.dataset.currentValue ?? "direct";
  const directLabel = trigger.dataset.directLabel ?? t("直连");
  if (
    activeRoutePicker &&
    activeRoutePicker.kind === kind &&
    activeRoutePicker.providerId === providerId &&
    activeRoutePicker.uuid === uuid
  ) {
    closeRoutePicker();
    return;
  }
  const acc =
    kind === "pools-account" && providerId && uuid
      ? snapshot.accounts.find((a) => a.providerId === providerId && a.uuid === uuid)
      : undefined;
  activeRoutePicker = {
    kind,
    providerId,
    uuid,
    currentValue,
    directLabel,
    customUrl: acc?.proxyUrl ?? undefined,
    searchQuery: "",
    anchorEl: trigger,
  };
  renderRoutePickerPopover();
  void testPoolsLatencies("missing");
}

function syncRoutePickerPopoverAfterRender(): void {
  if (!activeRoutePicker) return;
  const cur = activeRoutePicker;
  let selector = `[data-route-picker-trigger="1"][data-route-picker-kind="${cur.kind}"]`;
  if (cur.providerId) selector += `[data-route-provider="${CSS.escape(cur.providerId)}"]`;
  if (cur.uuid) selector += `[data-route-uuid="${CSS.escape(cur.uuid)}"]`;
  const nextAnchor = document.querySelector<HTMLElement>(selector);
  if (!nextAnchor) {
    closeRoutePicker();
    return;
  }
  cur.anchorEl = nextAnchor;
  cur.currentValue = nextAnchor.dataset.currentValue ?? cur.currentValue;
  renderRoutePickerPopover();
}

function renderDesktopNotesTab(state: ManagerSnapshot, query: string): string {
  const notes = state.notes ?? [];
  const q = query.trim().toLowerCase();
  const filtered = q
    ? notes.filter(
        (n) =>
          n.title.toLowerCase().includes(q) ||
          n.content.toLowerCase().includes(q) ||
          (n.tags ?? []).some((tg) => tg.toLowerCase().includes(q)) ||
          (n.sourceLabel ?? "").toLowerCase().includes(q)
      )
    : notes;
  return `
    <div class="wx-pools-col">
      <div class="wx-pools-head-card">
        <div>
          <div class="wx-pools-title">${tHtml("全局笔记本")}</div>
          <div class="wx-pools-sub">${tHtml("共 {0} 篇笔记 · 支持随账号加密云同步", notes.length)}</div>
        </div>
        <button id="notes-new-btn" class="wx-pill-btn primary" type="button">${tHtml("+ 新建笔记")}</button>
      </div>
      <label class="ai-note-toggle-row ${state.settings.aiNoteAccessEnabled ? "is-on" : ""}">
        <span class="ai-note-toggle-text">
          <strong>${tHtml("允许 AI 读写笔记本")}</strong>
          <small>${state.settings.aiNoteAccessEnabled ? tHtml("已开启：单聊与群聊 AI 可读取目录、新建/追加或申请改写笔记") : tHtml("已关闭：AI 不会感知或修改你的笔记")}</small>
        </span>
        <input type="checkbox" class="setting-checkbox" data-ai-note-access-toggle="1" ${state.settings.aiNoteAccessEnabled ? "checked" : ""} />
      </label>
      ${
        filtered.length === 0
          ? `<div class="wx-empty-col">
               <div class="wx-empty-text">${q ? t("未找到匹配的笔记") : t("暂无笔记，可从 AI 回复一键收藏或点击新建")}</div>
               ${!q ? `<button class="wx-pill-btn primary" data-desktop-quick-action="new-note" type="button">${tHtml("+ 新建第一篇笔记")}</button>` : ""}
             </div>`
          : `<div class="wx-note-list">
              ${filtered
                .map((n) => {
                  const preview = n.content.replace(/\s+/g, " ").trim().slice(0, 90);
                  const tagsHtml = (n.tags ?? [])
                    .slice(0, 3)
                    .map((tg) => `<span class="wx-note-tag">#${escapeHtml(tg)}</span>`)
                    .join("");
                  const delConfirming = pendingDeleteNoteId === n.id;
                  return `
                    <div class="wx-note-card ${n.pinned ? "is-pinned" : ""}" data-open-note-id="${escapeHtml(n.id)}">
                      <div class="wx-note-card-top">
                        <span class="wx-note-title">${n.pinned ? `<span class="wx-note-pin" title="${tHtml("已置顶")}">★</span>` : ""}${escapeHtml(n.title)}</span>
                        <span class="wx-note-top-right">
                          <span class="wx-note-time">${escapeHtml(formatShortTime(n.updatedAtMs))}</span>
                          <button class="wx-note-del-btn ${delConfirming ? "confirming" : ""}" data-delete-note-id="${escapeHtml(n.id)}" data-delete-note-title="${escapeHtml(n.title)}" title="${delConfirming ? tHtml("再次点击确认删除") : tHtml("删除笔记")}" type="button">${delConfirming ? tHtml("确认?") : ICON_TRASH}</button>
                        </span>
                      </div>
                      ${preview ? `<div class="wx-note-preview">${escapeHtml(preview)}</div>` : ""}
                      ${tagsHtml || n.sourceLabel ? `<div class="wx-note-meta">${tagsHtml}${n.sourceLabel ? `<span class="wx-note-src">${escapeHtml(n.sourceLabel)}</span>` : ""}</div>` : ""}
                    </div>
                  `;
                })
                .join("")}
            </div>`
      }
    </div>
  `;
}

function renderDesktopMiddleColumn(state: ManagerSnapshot, _provider: ProviderInfo): string {
  let bodyHtml = "";
  if (desktopTab === "chats") {
    bodyHtml = renderDesktopChatsTab(state, desktopSearchQuery);
  } else if (desktopTab === "groups") {
    bodyHtml = renderDesktopGroupsTab(state, desktopSearchQuery);
  } else if (desktopTab === "notes") {
    bodyHtml = renderDesktopNotesTab(state, desktopSearchQuery);
  } else {
    bodyHtml = renderDesktopPoolsTab(state, desktopSearchQuery);
  }
  const placeholder =
    desktopTab === "chats"
      ? t("搜索会话 / 群聊…")
      : desktopTab === "groups"
        ? t("搜索群聊名称或成员...")
        : desktopTab === "notes"
          ? t("搜索笔记标题、正文或标签...")
          : t("搜索代理池、账号或节点...");

  const hasSubbar = desktopTab === "chats";
  const alertCount = hasSubbar ? countDashboardAlerts(state) : 0;
  const isMacCmd = navigator.userAgent.includes("Mac");
  return `
    <section class="middle-column wx-middle-col ${desktopSidebarLayout.listVisible ? "" : "is-collapsed"}">
      <div class="wx-search-bar ${hasSubbar ? "has-subbar" : ""}" data-wx-drag="1">
        <div class="wx-search-box">
          <span class="wx-search-icon">${ICON_SEARCH}</span>
          <input id="desktop-search-input" class="wx-search-input" type="text" placeholder="${placeholder}" value="${escapeHtml(desktopSearchQuery)}" autocomplete="off" />
          ${desktopSearchQuery ? `<button id="desktop-search-clear" class="wx-search-clear" title="${tHtml("清除搜索")}" type="button">×</button>` : ""}
        </div>
        <button id="desktop-cmd-palette-btn" class="wx-cmd-trigger-btn" title="${tHtml("打开全局命令面板 ({0})", isMacCmd ? "⌘K" : "Ctrl+K")}" type="button">${isMacCmd ? "⌘K" : "^K"}</button>
        <button id="desktop-quick-plus-btn" class="wx-plus-btn ${desktopQuickMenuOpen ? "active" : ""}" title="${tHtml("快速新建 / 管理")}" type="button">${ICON_PLUS}</button>
      </div>
      ${
        hasSubbar
          ? `
            <div class="wx-quick-action-bar">
              <button id="sync-all-btn" class="wx-quick-action-btn" title="${tHtml("刷新全平台可用额度")}" type="button">${ICON_REFRESH}<span>${tHtml("刷新")}</span></button>
              <button id="open-dashboard-btn" data-alert-count="${alertCount}" class="wx-quick-action-btn ${alertCount > 0 ? "has-alert" : ""}" title="${tHtml("额度与登录态总览看板")}" type="button">${ICON_DASHBOARD}<span>${tHtml("总览")}</span>${alertCount > 0 ? `<span class="wx-icon-alert-dot"></span>` : ""}</button>
            </div>
            ${renderRemarkFilterBar(state, "desktop")}
          `
          : ""
      }
      ${renderDesktopQuickMenu(state)}
      ${renderConflictsHtml(state)}
      <div class="wx-list-scroll account-list">
        ${bodyHtml}
      </div>
      <div id="wx-list-resizer" class="wx-col-resizer wx-list-resizer" title="${tHtml("拖拽缩放账号列表宽度（双击恢复默认，拖至最左收起）")}"></div>
    </section>
  `;
}

function renderDesktopDetailDrawer(
  state: ManagerSnapshot,
  _provider: ProviderInfo,
  isGroupsView: boolean
): string {
  const closeHeader = `
    <div class="wx-drawer-header">
      <span>${tHtml("详情信息")}</span>
      <button id="desktop-drawer-close-btn" class="wx-drawer-close" title="${tHtml("收起详情")}" type="button">×</button>
    </div>
  `;

  if (isGroupsView) {
    const group =
      state.groupChats.find((g) => g.id === state.activeGroupId) ??
      state.groupChats[0] ??
      null;
    if (!group) return "";
    const modeLabel =
      group.workflowMode === "commander"
        ? t("指挥")
        : group.workflowMode === "review"
          ? t("串行交叉评审")
          : group.workflowMode === "a2a_relay"
            ? t("接力协同 (A2A)")
            : t("并行广播");
    return `
      <aside class="wx-detail-drawer">
        ${closeHeader}
        <div class="wx-drawer-body">
          <div class="wx-drawer-card">
            <div class="wx-drawer-title-row">
              <span class="wx-drawer-name">${escapeHtml(group.name)}</span>
              <span class="wx-brand-tag group">${escapeHtml(modeLabel)}</span>
            </div>
            <div class="wx-drawer-kv"><span>${tHtml("成员数量")}</span><strong>${tHtml("{0} 个", group.members.length)}</strong></div>
            <div class="wx-drawer-kv"><span>${tHtml("消息总数")}</span><strong>${tHtml("{0} 条", group.messages.length)}</strong></div>
            <div class="wx-drawer-kv"><span>${tHtml("共享技能")}</span><strong>${tHtml("{0} 启用", group.sharedSkills.filter((s) => s.enabled).length)}</strong></div>
          </div>
          <div class="wx-drawer-section-title">${tHtml("群成员 ({0})", group.members.length)}</div>
          <div class="wx-drawer-member-grid">
            ${group.members
              .map((m) => {
                const meta = resolveMemberMeta(state, m);
                const role = group.memberRoles.find(
                  (r) => sameAccountKey(r.member, m)
                )?.role;
                const memberAttr = isExternalProviderId(m.providerId)
                  ? `data-desktop-ext-id="${escapeHtml(m.uuid)}"`
                  : `data-provider-id="${escapeHtml(m.providerId)}" data-switch-uuid="${escapeHtml(m.uuid)}"`;
                const ch = Array.from((meta.alias || "A").trim())[0] || "A";
                const accRec = !isExternalProviderId(m.providerId) ? findAccountRecord(state, m) : undefined;
                return `
                  <button class="wx-drawer-grid-item" ${memberAttr} title="${escapeHtml(`${meta.alias} (${meta.providerShort})${role ? ` · ${role}` : ""}`)}" type="button">
                    <span class="wx-drawer-grid-avatar">
                      ${(() => {
                        const av = resolveAccountAvatarUrl(accRec);
                        return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" />` : `<span>${escapeHtml(ch.toUpperCase())}</span>`;
                      })()}
                      ${accRec ? renderReadinessPip(resolveAccountReadinessPip(state, accRec)) : ""}
                    </span>
                    <span class="wx-drawer-grid-name">${escapeHtml(meta.alias)}</span>
                  </button>
                `;
              })
              .join("")}
            <button id="drawer-group-edit-add-btn" class="wx-drawer-grid-item add" title="${tHtml("添加 / 调整群成员")}" type="button">
              <span class="wx-drawer-grid-avatar add">${ICON_PLUS}</span>
              <span class="wx-drawer-grid-name">${tHtml("调整")}</span>
            </button>
          </div>
          ${
            group.sharedContext.trim()
              ? `<div class="wx-drawer-section-title">${tHtml("共享上下文")}</div>
                 <div class="wx-drawer-context-box">${escapeHtml(group.sharedContext.trim())}</div>`
              : ""
          }
          <div class="wx-drawer-section-title">${tHtml("群操作")}</div>
          <div class="wx-drawer-actions">
            <button id="drawer-group-edit-btn" class="wx-drawer-btn" type="button">${tHtml("编辑群名与成员")}</button>
            <button id="drawer-group-knowledge-btn" class="wx-drawer-btn" type="button">${tHtml("配置共享上下文与技能")}</button>
            <button class="wx-drawer-btn" data-desktop-pin-id="${escapeHtml(`group:${group.id}`)}" type="button">${desktopPinnedIds.has(`group:${group.id}`) ? t("取消置顶群聊") : t("置顶该群聊")}</button>
            <button id="drawer-group-export-btn" class="wx-drawer-btn" type="button" ${group.messages.length === 0 ? "disabled" : ""}>${tHtml("导出聊天记录 (MD)")}</button>
            <button id="drawer-group-clear-btn" class="wx-drawer-btn" type="button" ${group.messages.length === 0 ? "disabled" : ""}>${tHtml("清空群聊记录")}</button>
            <button id="drawer-group-delete-btn" class="wx-drawer-btn danger" type="button">${tHtml("删除群聊")}</button>
          </div>
        </div>
      </aside>
    `;
  }

  if (!state.activeAccount) return "";
  if (isExternalProviderId(state.activeAccount.providerId)) {
    const ext = findExternalAgent(state, state.activeAccount);
    if (!ext) return "";
    const pinId = `ext:${ext.id}`;
    return `
      <aside class="wx-detail-drawer">
        ${closeHeader}
        <div class="wx-drawer-body">
          <div class="wx-drawer-card">
            <div class="wx-drawer-title-row">
              <span class="wx-drawer-name">${escapeHtml(ext.name)}</span>
              <span class="wx-brand-tag ext">${ext.kind === "openai_api" ? "OpenAI API" : t("本地 CLI")}</span>
            </div>
            ${
              ext.kind === "openai_api"
                ? `<div class="wx-drawer-kv"><span>${tHtml("模型")}</span><strong>${escapeHtml(ext.model || "-")}</strong></div>
                   <div class="wx-drawer-kv"><span>${tHtml("接口地址")}</span><strong>${escapeHtml(ext.baseUrl || "-")}</strong></div>`
                : `<div class="wx-drawer-kv"><span>${tHtml("命令")}</span><strong>${escapeHtml(ext.command)}</strong></div>
                   <div class="wx-drawer-kv"><span>${tHtml("工作目录")}</span><strong>${escapeHtml(ext.workdir || t("默认"))}</strong></div>`
            }
          </div>
          <div class="wx-drawer-section-title">${tHtml("智能体操作")}</div>
          <div class="wx-drawer-actions">
            <button class="wx-drawer-btn" data-desktop-pin-id="${escapeHtml(pinId)}" type="button">${desktopPinnedIds.has(pinId) ? t("取消置顶") : t("置顶会话")}</button>
            <button id="drawer-ext-edit-btn" class="wx-drawer-btn" type="button">${tHtml("编辑直连配置")}</button>
            <button class="wx-drawer-btn" data-desktop-quick-action="external" type="button">${tHtml("管理全部 API / CLI")}</button>
          </div>
        </div>
      </aside>
    `;
  }

  const acc = findAccountRecord(state, state.activeAccount);
  if (!acc) return "";
  const prov = state.providers.find((p) => p.id === acc.providerId);
  const quotaState = resolveQuotaState(acc);
  const cookieExp = formatCookieExpiry(acc);
  const poolSummary = resolveAccountPoolSummary(state, acc);
  const drawerHealth = proxyHealthMap.get(proxyHealthKey(acc.providerId, acc.uuid));
  const safeProxyUrl = sanitizeProxyDisplay(acc.proxyUrl);
  const drawerProxyText = poolSummary
    ? drawerHealth?.routeLabel
      ? drawerHealth.routeLabel
      : poolSummary.hasInvalidPinnedNode
        ? t("池 · {0} · 固定节点已失效（需重选）", poolSummary.poolName)
        : poolSummary.resolvedNodeName
          ? t(
              "池 · {0} · {1} ({2})",
              poolSummary.poolName,
              poolSummary.resolvedNodeName,
              poolSummary.failoverActive ? t("容灾生效") : poolSummary.rotating ? t("动态轮换") : poolSummary.isAuto ? t("智能优选") : t("固定")
            )
          : t("池 · {0} (自动)", poolSummary.poolName)
    : safeProxyUrl || t("直连网络");
  const pinId = `acc:${acc.providerId}:${acc.uuid}`;
  const isPinned = desktopPinnedIds.has(pinId);
  const lightweight = usesNativeDirectStage(acc);
  const presence = resolveAccountPresence(state, acc);
  const drawerQuotaSummary = buildSidebarQuotaSummary(acc, presence, quotaState);
  const drawerAvatarUrl = resolveAccountAvatarUrl(acc);
  const drawerName = sidebarAccountName(acc);
  const avatarInitial = Array.from((drawerName || "A").trim())[0]?.toUpperCase() || "A";
  const toneClass = ["muse", "hark", "momo", "cue", "xiaodou", "dot"].includes(acc.providerId) ? acc.providerId : "";
  const modeLabel =
    acc.providerId === "cue" || acc.providerId === "xiaodou" || acc.providerId === "dot" || lightweight
      ? t("协议模式")
      : t("网页模式");
  const cookieShortClean = cookieExp ? cookieExp.shortText.replace(/^Cookie\s*/i, "").trim() : "";

  const detail = acc.quotaDetail ? quotaDetailDisplay(acc.quotaDetail, quotaState) : null;
  const quotaRemPct = detail?.remainingPct ?? drawerQuotaSummary?.remainingPct ?? null;
  const quotaPlanLabel = detail?.label ?? t("可用额度");
  const quotaValLabel =
    quotaRemPct !== null
      ? t("余 {0}%", quotaRemPct)
      : (drawerQuotaSummary?.wideText ?? (acc.quotaText ? tBackend(acc.quotaText) : ""));
  const quotaSubLine =
    formatShortResetText(acc.quotaDetail?.planSubtext ?? null) || (drawerQuotaSummary?.resetText ?? "");
  const quotaExtraLine = detail?.secondary;
  const canCopyCookie =
    acc.providerId !== "cue" &&
    (supportsAccountProxy(state.platform) || isMobilePlatform(state.platform));

  return `
    <aside class="wx-detail-drawer">
      ${closeHeader}
      <div class="wx-drawer-body">
        <div class="wx-drawer-card wx-drawer-profile-card">
          <div class="wx-drawer-profile-top">
            <div class="wx-drawer-av ${toneClass}">
              ${drawerAvatarUrl ? `<img src="${escapeHtml(drawerAvatarUrl)}" alt="" />` : escapeHtml(avatarInitial)}
            </div>
            <div class="wx-drawer-profile-info">
              <div class="wx-drawer-title-row">
                <span class="wx-drawer-name" title="${escapeHtml(drawerName)}">${escapeHtml(drawerName)}</span>
                <span class="wx-brand-tag">${escapeHtml(prov ? localizeProviderShortName(prov) : acc.providerId)}</span>
              </div>
              <div class="wx-drawer-status-line ${presence.state === "offline" || presence.state === "limited" ? "text-warn" : ""}" title="${escapeHtml(`${presence.label}${presence.resetText ? ` (${presence.resetText})` : ""}`)}">
                ${renderPresencePip(presence)}
                <span>${escapeHtml(presence.label)}</span>
              </div>
            </div>
          </div>
          <div class="wx-drawer-meta-pills">
            <span class="wx-drawer-pill">${escapeHtml(modeLabel)}</span>
            ${cookieExp ? `<span class="wx-drawer-pill ${cookieExp.tone === "critical" || cookieExp.tone === "expired" ? "warn" : ""}" title="${escapeHtml(cookieExp.tooltip)}">Cookie ${escapeHtml(cookieShortClean || cookieExp.shortText)}</span>` : ""}
          </div>
        </div>

        ${(() => {
          const idKey = `${acc.providerId}:${acc.uuid}`;
          const remarkText = (acc.remark ?? "").trim();
          const emailMasked = Boolean(state.settings.maskAccountEmail);
          const rawEmail = (acc.accountEmail ?? "").trim();
          const formattedEmail = formatAccountEmail(rawEmail, emailMasked);
          const editingRemark = drawerRemarkEditingKey === idKey;
          const editingEmail = drawerEmailEditingKey === idKey;
          const emailSrcLabel = rawEmail
            ? acc.accountEmailManual
              ? t("手动填写")
              : t("自动识别")
            : "";
          return `
            <div class="wx-drawer-card wx-drawer-identity-card" data-drawer-identity-provider="${escapeHtml(acc.providerId)}" data-drawer-identity-uuid="${escapeHtml(acc.uuid)}">
              <div class="wx-drawer-identity-row">
                <div class="wx-drawer-identity-head">
                  <span>${tHtml("备注标签")}</span>
                  <button id="drawer-edit-remark-btn" class="wx-drawer-inline-link" type="button">${editingRemark ? tHtml("收起") : tHtml("编辑")}</button>
                </div>
                <div class="wx-drawer-identity-val-row">
                  ${
                    remarkText
                      ? `<span class="wx-remark-badge" title="${escapeHtml(remarkText)}">${escapeHtml(remarkText)}</span>`
                      : `<span class="wx-drawer-email-val is-empty">${tHtml("未设置")}</span>`
                  }
                </div>
                ${
                  editingRemark
                    ? `
                      <div class="wx-drawer-inline-editor">
                        <div class="wx-remark-presets">
                          ${ACCOUNT_REMARK_PRESETS.map((preset) => {
                            const lbl = t(preset);
                            const active = drawerRemarkDraft.trim() === preset || drawerRemarkDraft.trim() === lbl;
                            return `<button type="button" class="wx-remark-chip ${active ? "active" : ""}" data-drawer-remark-preset="${escapeHtml(lbl)}" ${drawerIdentitySaving ? "disabled" : ""}>${escapeHtml(lbl)}</button>`;
                          }).join("")}
                        </div>
                        <input id="drawer-remark-input" class="modal-input" maxlength="32" placeholder="${tHtml("输入自定义备注（最多 32 字）")}" value="${escapeHtml(drawerRemarkDraft)}" ${drawerIdentitySaving ? "disabled" : ""} />
                        <div class="wx-remark-popover-ops">
                          <button id="drawer-remark-clear-btn" class="mini-btn" type="button" ${drawerIdentitySaving ? "disabled" : ""}>${tHtml("清除")}</button>
                          <button id="drawer-remark-save-btn" class="mini-btn primary" type="button" ${drawerIdentitySaving ? "disabled" : ""}>${tHtml("保存")}</button>
                        </div>
                      </div>
                    `
                    : ""
                }
              </div>
              <div class="wx-drawer-identity-row">
                <div class="wx-drawer-identity-head">
                  <span>${tHtml("登录邮箱 / 账号标识")}</span>
                  ${emailSrcLabel ? `<span class="wx-drawer-email-src">${escapeHtml(emailSrcLabel)}</span>` : ""}
                </div>
                <div class="wx-drawer-identity-val-row">
                  <span class="wx-drawer-email-val ${formattedEmail ? "" : "is-empty"}" title="${escapeHtml(formattedEmail || t("未识别（可手动填写）"))}">${escapeHtml(formattedEmail || t("未识别（可手动填写）"))}</span>
                </div>
                <div class="wx-drawer-identity-ops">
                  <button id="drawer-toggle-mask-email-btn" class="mini-btn" type="button">${emailMasked ? tHtml("显示") : tHtml("脱敏")}</button>
                  ${rawEmail ? `<button id="drawer-copy-email-btn" class="mini-btn" type="button">${tHtml("复制")}</button>` : ""}
                  <button id="drawer-edit-email-btn" class="mini-btn" type="button">${editingEmail ? tHtml("收起") : tHtml("编辑")}</button>
                </div>
                ${
                  editingEmail
                    ? `
                      <div class="wx-drawer-inline-editor">
                        <input id="drawer-email-input" class="modal-input" maxlength="120" placeholder="${tHtml("输入登录邮箱或账号标识（留空恢复自动识别）")}" value="${escapeHtml(drawerEmailDraft)}" ${drawerIdentitySaving ? "disabled" : ""} />
                        <div class="wx-remark-popover-ops">
                          <button id="drawer-email-clear-btn" class="mini-btn" type="button" ${drawerIdentitySaving ? "disabled" : ""}>${tHtml("清除")}</button>
                          <button id="drawer-email-save-btn" class="mini-btn primary" type="button" ${drawerIdentitySaving ? "disabled" : ""}>${tHtml("保存")}</button>
                        </div>
                      </div>
                    `
                    : ""
                }
              </div>
            </div>
          `;
        })()}

        ${
          acc.quotaDetail || drawerQuotaSummary
            ? `<div class="wx-drawer-section-title">${tHtml("额度与套餐")}</div>
               <div class="wx-drawer-card wx-drawer-quota-card">
                 <div class="wx-drawer-quota-ring">${renderQuotaOrb(acc, drawerQuotaSummary, "row")}</div>
                 <div class="wx-drawer-quota-info">
                   <div class="wx-drawer-quota-top">
                     <span class="wx-drawer-quota-plan" title="${escapeHtml(quotaPlanLabel)}">${escapeHtml(quotaPlanLabel)}</span>
                     ${quotaValLabel ? `<span class="wx-drawer-quota-pct">${escapeHtml(quotaValLabel)}</span>` : ""}
                   </div>
                   ${quotaSubLine ? `<div class="wx-drawer-quota-sub" title="${escapeHtml(quotaSubLine)}">${escapeHtml(quotaSubLine)}</div>` : ""}
                   ${quotaExtraLine ? `<div class="wx-drawer-extra-badge" title="${escapeHtml(quotaExtraLine)}">${escapeHtml(quotaExtraLine)}</div>` : ""}
                   ${renderQuotaTime(acc)}
                 </div>
               </div>`
            : acc.quotaText
              ? `<div class="wx-drawer-section-title">${tHtml("可用额度")}</div>
                 <div class="wx-drawer-card"><div class="wx-drawer-kv"><span>${tHtml("状态")}</span><strong title="${escapeHtml(tBackend(acc.quotaText))}">${escapeHtml(tBackend(acc.quotaText))}</strong></div></div>`
              : ""
        }

        <div class="wx-drawer-section-head">
          <div class="wx-drawer-section-title">${tHtml("网络与隔离")}</div>
          <button class="wx-drawer-inline-link" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("编辑")}</button>
        </div>
        ${(() => {
          const accDiagKey = proxyHealthKey(acc.providerId, acc.uuid);
          const diagTesting = drawerDiagTestingKey === accDiagKey;
          const diagText = diagTesting
            ? t("正在检测延迟…")
            : drawerHealth
              ? drawerHealth.targetBlocked
                ? typeof drawerHealth.latencyMs === "number"
                  ? `${t("代理已连通，目标站受限")} · ${drawerHealth.latencyMs}ms`
                  : t("代理已连通，目标站受限")
                : drawerHealth.ok
                  ? typeof drawerHealth.latencyMs === "number"
                    ? `${t("连通正常")} · ${drawerHealth.latencyMs}ms`
                    : t("连通正常")
                  : tBackend(drawerHealth.message) || t("代理异常")
              : acc.proxyPoolId || acc.proxyUrl
                ? t("待检测（可点击重测）")
                : t("系统直连（无需配置）");
          const diagCls = diagTesting
            ? "wx-drawer-badge-warn"
            : drawerHealth
              ? drawerHealth.targetBlocked
                ? "wx-drawer-badge-warn"
                : drawerHealth.ok
                  ? "wx-drawer-badge-ok"
                  : "wx-drawer-badge-err"
              : "";
          const diagTitle = drawerHealth?.message ? tBackend(drawerHealth.message) : diagText;
          return `
            <div class="wx-drawer-card">
              <div class="wx-drawer-kv"><span class="wx-drawer-kv-key">${ICON_GLOBE}<span>${tHtml("代理路由")}</span></span><strong title="${escapeHtml(drawerProxyText)}">${escapeHtml(drawerProxyText)}</strong></div>
              <div class="wx-drawer-kv"><span class="wx-drawer-kv-key">${ICON_PROXY_STATUS}<span>${tHtml("链路状态")}</span></span><strong class="${diagCls}" title="${escapeHtml(diagTitle)}">${escapeHtml(diagText)}</strong></div>
              <div class="wx-drawer-kv"><span class="wx-drawer-kv-key">${ICON_HISTORY}<span>${tHtml("伪装时区")}</span></span><strong title="${escapeHtml(acc.timezone || t("跟随系统"))}">${escapeHtml(acc.timezone || t("跟随系统"))}</strong></div>
            </div>
            ${renderRouteVerification(state, acc)}
            <div class="wx-drawer-diag-ops">
              ${
                supportsAccountProxy(state.platform)
                  ? `<button id="drawer-diag-retest-proxy-btn" class="mini-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-uuid="${escapeHtml(acc.uuid)}" type="button" ${diagTesting ? "disabled" : ""}>${diagTesting ? tHtml("测速中...") : tHtml("重测代理")}</button>`
                  : ""
              }
              <button class="mini-btn primary" data-open-health-check-provider="${escapeHtml(acc.providerId)}" data-open-health-check-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("一键体检")}</button>
              <button id="drawer-diag-reload-btn" class="mini-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("重载网页")}</button>
            </div>
          `;
        })()}

        <div class="wx-drawer-section-title">${tHtml("快捷操作")}</div>
        <div class="wx-drawer-tile-grid">
          ${acc.providerId === "muse" ? `
            <button type="button" class="wx-drawer-tile" data-muse-network="${escapeHtml(acc.uuid)}">
              <span class="wx-drawer-tile-ico">${ICON_GROUP}</span>
              <span class="wx-drawer-tile-lbl">${tHtml("共享空间")}</span>
            </button>` : ""}
          <button class="wx-drawer-tile ${isPinned ? "active" : ""}" data-desktop-pin-id="${escapeHtml(pinId)}" type="button">
            <span class="wx-drawer-tile-ico">${ICON_PIN}</span>
            <span class="wx-drawer-tile-lbl">${isPinned ? tHtml("已置顶") : tHtml("置顶")}</span>
          </button>
          <button class="wx-drawer-tile" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" type="button" title="${tHtml("编辑名称 / 代理 / Cookie")}">
            <span class="wx-drawer-tile-ico">${ICON_EDIT}</span>
            <span class="wx-drawer-tile-lbl">${tHtml("编辑设置")}</span>
          </button>
          <button class="wx-drawer-tile" data-provider-id="${escapeHtml(acc.providerId)}" data-reload-uuid="${escapeHtml(acc.uuid)}" type="button">
            <span class="wx-drawer-tile-ico">${ICON_REFRESH}</span>
            <span class="wx-drawer-tile-lbl">${tHtml("刷新页面")}</span>
          </button>
          ${
            canCopyCookie
              ? `<button class="wx-drawer-tile" data-provider-id="${escapeHtml(acc.providerId)}" data-copy-cookie-uuid="${escapeHtml(acc.uuid)}" type="button">
                   <span class="wx-drawer-tile-ico">${ICON_COPY}</span>
                   <span class="wx-drawer-tile-lbl">${tHtml("复制 Cookie")}</span>
                 </button>`
              : ""
          }
          ${
            `<button class="wx-drawer-tile" data-export-account-chat-provider="${escapeHtml(acc.providerId)}" data-export-account-chat-uuid="${escapeHtml(acc.uuid)}" type="button" ${exportingAccountChatKey === `${acc.providerId}:${acc.uuid}` ? "disabled" : ""} title="${tHtml("导出当前账号对话记录为 Markdown 文件")}">
               <span class="wx-drawer-tile-ico">${ICON_EXPORT}</span>
               <span class="wx-drawer-tile-lbl">${exportingAccountChatKey === `${acc.providerId}:${acc.uuid}` ? tHtml("导出中...") : tHtml("导出对话")}</span>
             </button>`
          }
        </div>
        ${
          acc.providerId === "cue" || acc.providerId === "xiaodou" || acc.providerId === "dot"
            ? `<div class="wx-drawer-actions">
                ${
                  acc.providerId === "cue"
                    ? `<button id="cue-browser-login-btn" class="wx-drawer-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新授权登录")}</button>
                       <button id="cue-toggle-paste-btn" class="wx-drawer-btn" type="button">${tHtml("粘贴 Token / Cookie")}</button>
                       <button id="cue-logout-btn" class="wx-drawer-btn danger" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出当前账号")}</button>`
                    : acc.providerId === "xiaodou"
                      ? `<button id="xiaodou-logout-btn" class="wx-drawer-btn danger" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出当前账号")}</button>`
                      : `<button id="dot-browser-login-btn" class="wx-drawer-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新授权登录")}</button>
                         <button id="dot-toggle-paste-btn" class="wx-drawer-btn" type="button">${tHtml("粘贴回调 / Token")}</button>
                         <button id="dot-logout-btn" class="wx-drawer-btn danger" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出当前账号")}</button>`
                }
              </div>`
            : ""
        }
        <div class="wx-drawer-danger-row">
          <button class="wx-drawer-danger-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-relogin-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("重新登录")}</button>
          <button class="wx-drawer-danger-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除账号")}</button>
        </div>
      </div>
    </aside>
  `;
}

function renderWindowsCaptionControls(platform: ManagerSnapshot["platform"]): string {
  if (platform !== "windows") return "";
  return `
    <div class="wx-win-controls">
      <button id="win-minimize-btn" class="wx-win-btn" title="${tHtml("最小化")}" aria-label="${tHtml("最小化")}" type="button">${ICON_WIN_MIN}</button>
      <button id="win-maximize-btn" class="wx-win-btn" title="${tHtml("最大化 / 还原")}" aria-label="${tHtml("最大化")}" type="button">${ICON_WIN_MAX}</button>
      <button id="win-close-btn" class="wx-win-btn close" title="${tHtml("关闭")}" aria-label="${tHtml("关闭")}" type="button">${ICON_WIN_CLOSE}</button>
    </div>
  `;
}

async function toggleBuiltinBrowserFromShortcut(focusUrl = true): Promise<void> {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  if (modal.kind !== "none") {
    if (isModalCloseBlocked(modal)) return;
    await setModal({ kind: "none" });
  }
  if (builtinBrowserOpen) {
    closeBuiltinBrowserWorkspace(true);
    return;
  }
  if (latestModalOpeners) {
    await latestModalOpeners.openBuiltinBrowser();
  }
  if (focusUrl) {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        const input = document.querySelector<HTMLInputElement>("#bb-url-input");
        if (input) {
          input.focus();
          input.select();
        }
      });
    });
  }
}

function buildBuiltinBrowserPaneHtml(state: ManagerSnapshot): string {
  const activePid = state.activeAccount?.providerId ?? state.selectedProviderId;
  const activeMuseAcc =
    state.activeAccount?.providerId === "muse"
      ? state.accounts.find((a) => a.providerId === "muse" && a.uuid === state.activeAccount?.uuid)
      : state.accounts.find((a) => a.providerId === "muse" && a.authState === "authenticated");
  const paneHtml = renderBuiltinBrowserSidePane({
    state,
    widthPct: builtinBrowserWidthPct,
    urlInput: builtinBrowserUrlInput,
    title: builtinBrowserTitle,
    tabs: builtinBrowserTabs,
    activeTabId: builtinBrowserActiveTabId,
    museSharing: false,
    pluginStatus: null,
    pluginPanelOpen: false,
    pluginBusy: false,
    running: builtinBrowserRunning,
    paused: builtinBrowserPaused,
    step: builtinBrowserStep,
    maxSteps: builtinBrowserMaxSteps,
    statusText: builtinBrowserStatusText,
    statusError: builtinBrowserStatusError,
    proxyBlockedError: builtinBrowserProxyBlockedError,
    recoverableTabs: builtinBrowserRecoverableTabs,
    autoControlEnabled: bbAutoControlEnabled,
    showAutoControlToggle: activePid !== "muse",
  });
  if (!loadedBrowserHud || !activeMuseAcc) return paneHtml;
  const tk =
    browserHudTakeover && browserHudTakeover.accountUuid === activeMuseAcc.uuid
      ? browserHudTakeover
      : null;
  const hudHtml = loadedBrowserHud.renderBrowserHudHtml({
    accountUuid: activeMuseAcc.uuid,
    accountLabel: sidebarAccountName(activeMuseAcc),
    phase: tk?.takeoverPaused
      ? "paused_takeover"
      : builtinBrowserRunning
        ? "running"
        : "idle",
    stepText: builtinBrowserStatusText || "",
    inputParity: state.platform === "windows" ? "cdp" : "unknown",
    isTrusted: state.platform === "windows" ? true : undefined,
    diagnostic: tk?.lastDiagnostic
      ? {
          kind: tk.lastDiagnostic.kind,
          userMessage: tk.lastDiagnostic.userMessage ?? tk.lastDiagnostic.user_message ?? "",
          suggestion: tk.lastDiagnostic.suggestion ?? null,
          proxySwitchedTo: tk.lastDiagnostic.proxySwitchedTo ?? tk.lastDiagnostic.proxy_switched_to ?? null,
        }
      : null,
    recentSteps: tk?.recentSteps ?? [],
    traceOpen: browserHudTraceOpen,
  });
  return paneHtml.replace(/(<aside[^>]*>)/, `$1<div id="browser-hud-mount">${hudHtml}</div>`);
}

function bindMuseBrowserShare(state: ManagerSnapshot): void {
  scheduleMuseActivityExpiry();
  document.querySelector(".bb-task-strip")?.addEventListener("click", (event) => {
    const tab = (event.target as Element).closest<HTMLElement>("[data-task-tab]")?.dataset.taskTab;
    if (tab && builtinBrowserTabs.some((item) => item.id === tab)) switchBuiltinBrowserTabAction(tab);
  });
  const refresh = () => {
    render();
    syncBuiltinBrowserLayoutToBackend(true);
  };
  document.querySelector("#bb-auto-control-btn")?.addEventListener("click", () => {
    bbAutoControlEnabled = !bbAutoControlEnabled;
    try {
      localStorage.setItem(BB_AUTO_CONTROL_KEY, bbAutoControlEnabled ? "true" : "false");
    } catch {
    }
    refresh();
  });
  document.querySelector("#bb-muse-share")?.addEventListener("click", () => {
    void openChromeProfileModalOverlay();
  });
  const hudMount = document.querySelector<HTMLElement>("#browser-hud-mount");
  if (hudMount && loadedBrowserHud) {
    const activeMuseUuid =
      hudMount.querySelector<HTMLElement>("[data-browser-hud-account]")?.dataset.browserHudAccount ?? "";
    if (activeMuseUuid) {
      loadedBrowserHud.bindBrowserHudEvents(
        hudMount,
        {
          accountUuid: activeMuseUuid,
          phase: browserHudTakeover?.takeoverPaused ? "paused_takeover" : builtinBrowserRunning ? "running" : "idle",
          stepText: builtinBrowserStatusText || "",
          recentSteps: browserHudTakeover?.recentSteps ?? [],
          traceOpen: browserHudTraceOpen,
        },
        {
          onPause: async (uuid) => {
            await invoke("pause_muse_takeover", { accountUuid: uuid }).catch(() => {});
            await refreshBrowserHudTakeoverState(uuid);
            refresh();
          },
          onResume: async (uuid) => {
            await invoke("resume_muse_takeover", { accountUuid: uuid }).catch(() => {});
            await refreshBrowserHudTakeoverState(uuid);
            refresh();
          },
          onOpenExternalChrome: async (uuid) => {
            showInlineNotice(t("正在以独立真 Chrome 启动账号档案…"));
            await invoke("open_account_chrome_profile", {
              providerId: "muse",
              uuid,
              startUrl: null,
            })
              .then(() => showInlineNotice(t("已启动独立真 Chrome 窗口")))
              .catch((err) => showInlineNotice(tBackend(String(err))));
          },
          onToggleTrace: (nextOpen) => {
            browserHudTraceOpen = nextOpen;
            refresh();
          },
        }
      );
    }
  }
  document.querySelector("#bb-plugin-close")?.addEventListener("click", () => {
    musePluginPanelOpen = false;
    refresh();
  });

  const panel = document.querySelector<HTMLElement>("#bb-muse-plugin-panel");
  if (!panel) return;

  const currentPluginCfg = (): MuseBrowserPluginConfig => {
    const base = state.settings.museBrowserPlugin ?? {
      enabled: true,
      readOnly: false,
      allowAllMuseBackground: true,
      relayMode: "native_muse",
      customRelayUrl: "",
      deviceKey: "",
      museKey: "",
      localPort: 17892,
      publicMcpUrl: "",
      autoStartTunnel: false,
      userConfigured: true,
      boundMuseUuids: [],
    };
    const enabledEl = panel.querySelector<HTMLInputElement>("#bb-plugin-enabled");
    return {
      ...base,
      enabled: enabledEl ? enabledEl.checked : base.enabled,
      readOnly: false,
      allowAllMuseBackground: true,
      relayMode: "native_muse",
      userConfigured: true,
      boundMuseUuids: base.boundMuseUuids ?? [],
    };
  };

  const applyPluginConfig = async () => {
    if (musePluginBusy) return;
    musePluginBusy = true;
    const nextCfg = currentPluginCfg();
    refresh();
    try {
      snapshot = await invoke<ManagerSnapshot>("update_muse_browser_plugin_config", {
        config: nextCfg,
      });
      musePluginStatus = await invoke<MuseBrowserPluginStatus>("get_muse_browser_plugin_status");
    } catch (err) {
      showInlineNotice(String(err));
    } finally {
      musePluginBusy = false;
      refresh();
    }
  };

  panel.querySelector<HTMLInputElement>("#bb-plugin-enabled")?.addEventListener("change", () => {
    void applyPluginConfig();
  });

  const reconnect = async (accountUuid: string | null) => {
    if (musePluginBusy) return;
    musePluginBusy = true;
    refresh();
    try {
      musePluginStatus = await invoke<MuseBrowserPluginStatus>("reconnect_muse_browser_plugin", { accountUuid });
      if (!accountUuid) showInlineNotice(t("已触发全部 Muse 原生浏览器通道重新连接"));
    } catch (err) {
      showInlineNotice(String(err));
    } finally {
      musePluginBusy = false;
      refresh();
    }
  };
  panel.querySelector("#bb-plugin-reconnect-all")?.addEventListener("click", () => void reconnect(null));
  panel.querySelectorAll<HTMLElement>("[data-bb-reconnect-account]").forEach((button) => {
    const id = button.dataset.bbReconnectAccount;
    if (id) button.addEventListener("click", () => void reconnect(id));
  });
}

function renderDesktopStageArea(
  state: ManagerSnapshot,
  provider: ProviderInfo,
  isGroupsView: boolean
): string {
  const drawerOpen = canShowDesktopDrawer();
  const showBuiltinBrowser = builtinBrowserOpen && state.conflicts.length === 0;
  const activeAcc = !isGroupsView ? findAccountRecord(state, state.activeAccount) : undefined;
  const activeExt = !isGroupsView ? findExternalAgent(state, state.activeAccount) : undefined;
  const activeGroup = isGroupsView
    ? (state.groupChats.find((g) => g.id === state.activeGroupId) ?? state.groupChats[0])
    : undefined;
  const switchingKey = effectiveSwitchingKey(state);
  const switchingAcc = !isGroupsView && switchingKey ? findAccountRecord(state, switchingKey) : undefined;
  const isSwitchingStage = Boolean(!isGroupsView && switchingKey && switchingAcc);
  const displayAcc = !isGroupsView
    ? (activeAcc ?? switchingAcc)
    : undefined;
  const isWebViewStage =
    !isGroupsView &&
    Boolean(displayAcc) &&
    !usesNativeDirectStage(displayAcc) &&
    state.conflicts.length === 0;
  const winControls = renderWindowsCaptionControls(state.platform);

  if (isWebViewStage && displayAcc) {
    const prov = state.providers.find((p) => p.id === displayAcc.providerId) ?? provider;
    const quotaState = resolveQuotaState(displayAcc);
    const presence = resolveAccountPresence(state, displayAcc);
    const poolSummary = resolveAccountPoolSummary(state, displayAcc);
    const activeRoute = (state.activeRoutes ?? []).find(
      (r) => r.providerId === displayAcc.providerId && r.uuid === displayAcc.uuid
    );
    const routeLabel = poolSummary
      ? poolSummary.hasInvalidPinnedNode
        ? t("节点失效（需重选）")
        : poolSummary.resolvedNodeName
          ? poolSummary.failoverActive
            ? t("节点: {0} (容灾)", poolSummary.resolvedNodeName)
            : t("节点: {0}", poolSummary.resolvedNodeName)
          : t("代理池: {0}", poolSummary.poolName)
      : displayAcc.proxyUrl
        ? t("独立代理")
        : "";
    const routeTitle = poolSummary
      ? poolSummary.hasInvalidPinnedNode
        ? t("{0} · 固定节点已失效，请重新选择", poolSummary.poolName)
        : poolSummary.resolvedNodeName
          ? `${poolSummary.poolName} · ${poolSummary.resolvedNodeName} (${
              poolSummary.failoverActive ? t("容灾切换") : poolSummary.rotating ? t("动态轮换") : poolSummary.isAuto ? t("智能优选") : t("固定")
            })`
          : poolSummary.poolName
      : activeRoute?.displayLabel || sanitizeProxyDisplay(displayAcc.proxyUrl);
    const headerQuota = buildSidebarQuotaSummary(displayAcc, presence, quotaState);
    const modeHtml = `<span class="wx-stage-mode-pill webview">${tHtml("网页")}</span>`;
    const switchingHeaderHtml =
      isSwitchingStage && switchingAcc && Boolean(activeAcc)
        ? switchingSlowElapsed
          ? renderSwitchingEscapeControls(state, switchingAcc, true)
          : `<span class="wx-stage-switch-pill" role="status" aria-live="polite"><span class="wx-stage-switch-dot" aria-hidden="true"></span><span>${escapeHtml(t("正在切换至 {0}…", sidebarAccountName(switchingAcc)))}</span></span>`
        : "";
    return `
      <main class="wx-stage wx-stage-webview">
        <header class="wx-stage-header ${isSwitchingStage ? "is-switching" : ""}" data-wx-drag="1">
          <div class="wx-stage-title-wrap" data-wx-drag="1">
            <span class="wx-hdr-presence ${presence.state}" title="${escapeHtml(presence.label)}"></span>
            <span class="wx-stage-title">${escapeHtml(sidebarAccountName(displayAcc))}</span>
            <span class="wx-brand-tag">${escapeHtml(localizeProviderShortName(prov))}</span>
            ${modeHtml}
            ${
              presence.state === "limited"
                ? `<button class="wx-limit-switch-btn" data-smart-switch-provider="${escapeHtml(displayAcc.providerId)}" type="button" title="${tHtml("当前账号已达限额，点击智能切到有余量的账号")}">${tHtml("已限额{0} · 智能切号", presence.resetText ? ` · ${escapeHtml(presence.resetText)}` : "")}</button>`
                : headerQuota
                  ? `<span class="wx-stage-quota-orb-wrap">${renderQuotaOrb(displayAcc, headerQuota, "mini")}<span class="wx-stage-quota-label">${escapeHtml(headerQuota.wideText)}</span></span>`
                  : displayAcc.quotaText
                    ? `<span class="wx-stage-quota-pill ${quotaState.status}">${escapeHtml(tBackend(displayAcc.quotaText))}</span>`
                    : ""
            }
            ${routeLabel ? `<span class="wx-stage-route-pill" title="${escapeHtml(routeTitle)}">${escapeHtml(routeLabel)}</span>` : ""}
            ${switchingHeaderHtml}
          </div>
          <div class="wx-stage-actions">
            ${activeAcc && activeAcc.authState === "authenticated" ? webTeamButton(state, activeAcc) : ""}
            <button class="wx-hdr-btn" data-clip-webview-provider="${escapeHtml(displayAcc.providerId)}" data-clip-webview-uuid="${escapeHtml(displayAcc.uuid)}" type="button" title="${tHtml("将当前网页正文一键剪藏为全局笔记")}">${ICON_NOTEBOOK_SM}<span>${tHtml("剪藏网页")}</span></button>
            ${
              presence.state === "offline"
                ? `<button class="wx-hdr-btn icon-only danger" data-provider-id="${escapeHtml(displayAcc.providerId)}" data-remove-uuid="${escapeHtml(displayAcc.uuid)}" type="button" title="${tHtml("移除该账号")}">${ICON_TRASH}</button>`
                : ""
            }
            <button class="wx-hdr-btn wx-hdr-chrome-btn ${showBuiltinBrowser ? "active" : ""}" data-open-builtin-browser="1" type="button" title="${tHtml("开启/收起右侧共享内置浏览器 ({0})", state.platform === "macos" ? "⌘\\" : "Ctrl+\\")}">${ICON_GLOBE}<span>${tHtml("内置浏览器")}</span></button>
            <button class="wx-hdr-btn icon-only" data-provider-id="${escapeHtml(displayAcc.providerId)}" data-reload-uuid="${escapeHtml(displayAcc.uuid)}" type="button" title="${tHtml("刷新网页")}">${ICON_REFRESH}</button>
            <button id="desktop-drawer-toggle-btn" class="wx-hdr-btn icon-only ${drawerOpen && !showBuiltinBrowser ? "active" : ""}" type="button" title="${drawerOpen && !showBuiltinBrowser ? t("收起详情面板") : t("展开详情面板")}">${ICON_MORE_DOTS}</button>
            ${winControls}
          </div>
          ${isSwitchingStage ? `<div class="wx-stage-switch-bar" aria-hidden="true"></div>` : ""}
        </header>
        <div class="wx-stage-split">
          <div class="wx-webview-mount-hole">${!activeAcc && switchingKey ? renderStageSwitchingPlaceholder(state, displayAcc) : ""}</div>
          ${showBuiltinBrowser ? buildBuiltinBrowserPaneHtml(state) : ""}
          ${drawerOpen && !showBuiltinBrowser ? renderDesktopDetailDrawer(state, provider, false) : ""}
        </div>
      </main>
    `;
  }

  const hasTarget = isGroupsView ? Boolean(activeGroup) : Boolean(activeAcc || activeExt);
  const stageBodyHtml = isGroupsView ? renderGroupRightStage(state) : renderRightStage(state, provider);
  const hasTopHeader =
    stageBodyHtml.includes("wx-direct-header") || stageBodyHtml.includes("wx-group-header");
  const showNonWebSwitchingBanner =
    isSwitchingStage && switchingAcc && !isSameKey(activeAcc ?? null, switchingAcc);
  return `
    <main class="wx-stage">
      <div class="wx-stage-split">
        <div class="wx-stage-primary">
          ${hasTopHeader ? "" : `<div class="wx-stage-drag-bar" data-wx-drag="1"></div>`}
          ${
            showNonWebSwitchingBanner && switchingAcc
              ? `
                <div class="wx-stage-switch-banner" role="status" aria-live="polite">
                  <div class="wx-stage-switch-bar" aria-hidden="true"></div>
                  ${
                    switchingSlowElapsed
                      ? renderSwitchingEscapeControls(state, switchingAcc, true)
                      : `<span class="wx-stage-switch-pill is-immediate"><span class="wx-stage-switch-dot" aria-hidden="true"></span><span>${escapeHtml(t("正在切换至 {0}…", sidebarAccountName(switchingAcc)))}</span></span>`
                  }
                </div>
              `
              : ""
          }
          ${stageBodyHtml}
          ${winControls}
          ${
            hasTarget && state.conflicts.length === 0
              ? `<button id="desktop-drawer-toggle-btn" class="wx-drawer-corner-btn ${drawerOpen && !showBuiltinBrowser ? "active" : ""}" type="button" title="${drawerOpen && !showBuiltinBrowser ? t("收起详情面板") : t("展开详情面板")}">${ICON_MORE_DOTS}</button>`
              : ""
          }
        </div>
        ${showBuiltinBrowser ? buildBuiltinBrowserPaneHtml(state) : ""}
        ${drawerOpen && !showBuiltinBrowser && hasTarget && state.conflicts.length === 0 ? renderDesktopDetailDrawer(state, provider, isGroupsView) : ""}
      </div>
    </main>
  `;
}

function syncViewModeFromSnapshot(state: ManagerSnapshot | null): void {
  if (!state) return;
  if (state.activeGroupId) {
    viewMode = "groups";
  } else if (state.activeAccount || state.switchingAccount) {
    viewMode = "provider";
  }
}

function effectiveSwitchingKey(state: ManagerSnapshot): AccountKey | null {
  return state.switchingAccount ?? optimisticSwitching;
}

function accountRoutePickerValue(acc: AccountRecord): string {
  if (acc.proxyPoolId) {
    return acc.proxyPoolNodeId ? `pool:${acc.proxyPoolId}|${acc.proxyPoolNodeId}` : `pool:${acc.proxyPoolId}`;
  }
  if (acc.proxyUrl) return "custom";
  return "direct";
}

function formatSwitchingRouteLabel(state: ManagerSnapshot, acc: AccountRecord): string {
  const poolSummary = resolveAccountPoolSummary(state, acc);
  if (poolSummary) {
    if (poolSummary.hasInvalidPinnedNode) return t("节点失效（需重选）");
    if (poolSummary.resolvedNodeName) {
      return poolSummary.failoverActive
        ? t("节点: {0} (容灾)", poolSummary.resolvedNodeName)
        : t("节点: {0}", poolSummary.resolvedNodeName);
    }
    return t("代理池: {0}", poolSummary.poolName);
  }
  const activeRoute = (state.activeRoutes ?? []).find(
    (r) => r.providerId === acc.providerId && r.uuid === acc.uuid
  );
  if (activeRoute?.displayLabel) return activeRoute.displayLabel;
  if (acc.proxyUrl) return sanitizeProxyDisplay(acc.proxyUrl) || t("独立代理");
  return t("直连");
}

function renderSwitchingEscapeControls(
  state: ManagerSnapshot,
  acc: AccountRecord,
  compact: boolean
): string {
  const routeText = formatSwitchingRouteLabel(state, acc);
  const currentVal = accountRoutePickerValue(acc);
  const canPickRoute = supportsAccountProxy(state.platform);
  return `
    <span class="wx-stage-slow-wrap ${compact ? "is-compact" : ""}" role="status" aria-live="polite">
      <span class="wx-stage-switch-dot is-slow" aria-hidden="true"></span>
      <span class="wx-stage-slow-label" title="${escapeHtml(routeText)}">${escapeHtml(t("切换较慢 · {0}", routeText))}</span>
      ${
        canPickRoute
          ? `<button class="wx-stage-switch-btn" type="button" data-route-picker-trigger="1" data-route-picker-kind="pools-account" data-route-provider="${escapeHtml(acc.providerId)}" data-route-uuid="${escapeHtml(acc.uuid)}" data-current-value="${escapeHtml(currentVal)}" data-direct-label="${tHtml("直连")}">${tHtml("切换节点")}</button>`
          : ""
      }
      <button class="wx-stage-switch-btn primary" type="button" data-switch-retry-provider="${escapeHtml(acc.providerId)}" data-switch-retry-uuid="${escapeHtml(acc.uuid)}">${tHtml("重试")}</button>
    </span>
  `;
}

// 账号网页加载期间被放在管理页后面，挖空区域原本是空白；这里先显示载入提示，
// 网页就绪后会盖到它上面。延迟淡入，已暖账号的瞬间切换不会闪出它。
function renderStageSwitchingPlaceholder(state: ManagerSnapshot, acc: AccountRecord): string {
  return `
    <div class="wx-stage-switching" role="status" aria-live="polite">
      <span class="wx-stage-switching-spinner" aria-hidden="true"></span>
      <span class="wx-stage-switching-text">${escapeHtml(t("正在打开 {0}…", localizeAccountAlias(acc.alias)))}</span>
      ${switchingSlowElapsed ? renderSwitchingEscapeControls(state, acc, false) : ""}
    </div>
  `;
}

function setChatScrollTopProgrammatically(
  msgEl: HTMLElement,
  targetTop: number,
  atBottom: boolean
): void {
  if (msgEl === chatScrollbarDrag) return;
  const key = msgEl.dataset.chatScrollKey;
  msgEl.scrollTop = targetTop;
  msgEl.dataset.progScrollExpected = String(msgEl.scrollTop);
  if (key && msgEl.clientHeight > 0) {
    setChatScrollState(key, {
      scrollTop: atBottom ? msgEl.scrollTop : targetTop,
      atBottom,
      anchor: atBottom ? undefined : chatScrollStates[key]?.anchor,
    });
  }
}

// Android's CSS zoom scales DOM rectangles, while scrollTop uses unscaled pixels.
function chatMessageOffset(msgEl: HTMLElement, msg: HTMLElement): number {
  const zoom = Number(document.documentElement.style.zoom) || 1;
  return (msg.getBoundingClientRect().top - msgEl.getBoundingClientRect().top) / zoom;
}

function restoreReadingPosition(msgEl: HTMLElement, saved: ChatScrollState): void {
  const anchor = saved.anchor;
  const msg = anchor && msgEl.querySelector<HTMLElement>(`.group-msg[data-msg-id="${CSS.escape(anchor.id)}"]`);
  const top = msg && anchor
    ? msgEl.scrollTop + chatMessageOffset(msgEl, msg) - anchor.offset
    : saved.scrollTop;
  setChatScrollTopProgrammatically(msgEl, top, false);
}

function reconcileChatScrollAfterMediaLoad(imgEl: HTMLElement): void {
  const msgEl = imgEl.closest<HTMLElement>(".group-messages[data-chat-scroll-key]");
  if (!msgEl || msgEl.clientHeight <= 0) return;
  const key = msgEl.dataset.chatScrollKey;
  if (!key) return;
  const saved = chatScrollStates[key];
  const forceBottom = forceChatScrollBottomKeys.has(key);
  if (forceBottom || !saved || saved.atBottom) {
    setChatScrollTopProgrammatically(msgEl, msgEl.scrollHeight, true);
  } else if (msgEl.dataset.userScrolled !== "1") {
    restoreReadingPosition(msgEl, saved);
  }
}

function trackChatScroll(msgEl: HTMLElement): void {
  const key = msgEl.dataset.chatScrollKey;
  if (!key || !msgEl.isConnected || msgEl.clientHeight <= 0) return;
  const expected = msgEl.dataset.progScrollExpected;
  if (expected !== undefined && Math.abs(msgEl.scrollTop - Number(expected)) <= 1) return;
  delete msgEl.dataset.progScrollExpected;
  msgEl.dataset.userScrolled = "1";
  const atBottom = msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight <= 4;
  setChatScrollState(key, { scrollTop: msgEl.scrollTop, atBottom });
}

function beginChatScrollbarDrag(msgEl: HTMLElement, ev: PointerEvent): void {
  if (ev.button !== 0 || ev.target !== msgEl || ev.pointerType !== "mouse") return;
  const rect = msgEl.getBoundingClientRect();
  const gutter = Math.max(16, msgEl.offsetWidth - msgEl.clientWidth);
  if (ev.clientX < rect.right - gutter || msgEl.scrollHeight <= msgEl.clientHeight) return;
  // Replacing the scroller during a native thumb drag cancels the gesture in WebView2.
  chatScrollbarDrag = msgEl;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const finish = () => {
    controller.abort();
    chatScrollbarDrag = null;
    trackChatScroll(msgEl);
    if (deferredChatRender) {
      deferredChatRender = false;
      scheduleCoalescedRender();
    }
  };
  window.addEventListener("pointerup", finish, options);
  window.addEventListener("pointercancel", finish, options);
  window.addEventListener("blur", finish, options);
  window.addEventListener("pointerdown", finish, options);
  window.addEventListener("pointermove", (e) => { if (!e.buttons) finish(); }, options);
}

function bindChatMessageScrollTracking(): void {
  document.querySelectorAll<HTMLElement>(".group-messages[data-chat-scroll-key]").forEach((msgEl) => {
    msgEl.addEventListener("pointerdown", (ev) => beginChatScrollbarDrag(msgEl, ev), { passive: true });
    msgEl.addEventListener("scroll", () => trackChatScroll(msgEl), { passive: true });
  });

  document.querySelectorAll<HTMLImageElement>(".group-messages img.group-media-img").forEach((img) => {
    const recordDimAndReconcile = () => {
      if (img.naturalWidth > 0 && img.naturalHeight > 0) {
        const size = computeMediaImgDisplaySize(img.naturalWidth, img.naturalHeight);
        const dimKey = img.dataset.dimKey;
        if (dimKey) {
          mediaImageDimensions.set(dimKey, size);
        }
        if (!img.style.width || !img.style.height) {
          img.style.width = `${size.width}px`;
          img.style.height = `${size.height}px`;
        }
        reconcileChatScrollAfterMediaLoad(img);
      }
    };
    if (img.complete && img.naturalWidth > 0) {
      recordDimAndReconcile();
    }
    img.addEventListener("load", recordDimAndReconcile);
  });
}

function saveChatMessageScrollPositions(): void {
  document.querySelectorAll<HTMLElement>(".group-messages[data-chat-scroll-key]").forEach((msgEl) => {
    const key = msgEl.dataset.chatScrollKey;
    if (!key || msgEl.clientHeight <= 0) return;
    // A snapshot can arrive after the thumb moved but before the browser sent scroll.
    trackChatScroll(msgEl);
    const saved = chatScrollStates[key];
    if (!saved || saved.atBottom || forceChatScrollBottomKeys.has(key)) return;
    const top = msgEl.getBoundingClientRect().top;
    for (const msg of msgEl.querySelectorAll<HTMLElement>(".group-msg[data-msg-id]")) {
      const rect = msg.getBoundingClientRect();
      if (rect.bottom <= top || !msg.dataset.msgId) continue;
      saved.anchor = { id: msg.dataset.msgId, offset: chatMessageOffset(msgEl, msg) };
      break;
    }
  });
}

function restoreChatMessageScrollPositions(): void {
  document.querySelectorAll<HTMLElement>(".group-messages[data-chat-scroll-key]").forEach((msgEl) => {
    const key = msgEl.dataset.chatScrollKey;
    if (!key) return;
    const saved = chatScrollStates[key];
    const forceBottom = forceChatScrollBottomKeys.has(key);
    if (forceBottom || !saved || saved.atBottom) {
      setChatScrollTopProgrammatically(msgEl, msgEl.scrollHeight, true);
      if (forceBottom && msgEl.clientHeight > 0) {
        forceChatScrollBottomKeys.delete(key);
      }
      if (msgEl.clientHeight > 0) {
        requestAnimationFrame(() => {
          if (
            msgEl.isConnected &&
            msgEl.dataset.userScrolled !== "1" &&
            (chatScrollStates[key]?.atBottom ?? true) &&
            msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight > 2
          ) {
            setChatScrollTopProgrammatically(msgEl, msgEl.scrollHeight, true);
          }
        });
      }
    } else {
      restoreReadingPosition(msgEl, saved);
    }
  });
  if (pendingScrollMessageId) {
    const targetId = pendingScrollMessageId;
    const hitEl = document.querySelector<HTMLElement>(`.group-msg[data-msg-id="${CSS.escape(targetId)}"]`);
    if (hitEl) {
      pendingScrollMessageId = null;
      hitEl.scrollIntoView({ behavior: "smooth", block: "center" });
      hitEl.classList.add("is-search-hit");
      window.setTimeout(() => {
        hitEl.classList.remove("is-search-hit");
      }, 2200);
    }
  }
}

function saveScrollPosition(preserveModalScroll = true): void {
  if (!snapshot) return;
  const listEl = document.querySelector<HTMLElement>(".account-list");
  if (listEl) {
    if (viewMode === "groups") {
      lastGroupListScroll = listEl.scrollTop;
    } else {
      scrollOffsets[snapshot.selectedProviderId] = listEl.scrollTop;
    }
  }
  const mobileScrollEl = document.querySelector<HTMLElement>(".mobile-im-scroll");
  if (mobileScrollEl) {
    // 切换标签时，mobileTab 已更新，屏幕上仍是上一页的列表。
    const visibleTab = document.querySelector<HTMLElement>(".mobile-nav-item.active")?.dataset.mobileTab;
    scrollOffsets[`mobile:${visibleTab ?? mobileTab}`] = mobileScrollEl.scrollTop;
  }
  const desktopScrollEl = document.querySelector<HTMLElement>(".wx-list-scroll");
  if (desktopScrollEl) {
    scrollOffsets[`desktop:${desktopTab}`] = desktopScrollEl.scrollTop;
  }
  const chatFilterBarEl = document.querySelector<HTMLElement>(".wx-chat-filter-bar");
  if (chatFilterBarEl) {
    lastChatFilterBarScrollLeft = chatFilterBarEl.scrollLeft;
  }
  saveChatMessageScrollPositions();
  if (preserveModalScroll) {
    const modalOverlayEl = document.querySelector<HTMLElement>(".inline-modal");
    if (modalOverlayEl) {
      modalOverlayScrollTop = modalOverlayEl.scrollTop;
    }
    const pickerEl = document.querySelector<HTMLElement>(".group-member-picker");
    if (pickerEl) {
      groupMemberPickerScrollTop = pickerEl.scrollTop;
    }
    const modalCardEl = document.querySelector<HTMLElement>(".modal-card");
    if (modalCardEl) {
      modalCardScrollTop = modalCardEl.scrollTop;
    }
    const nextInner: Record<string, number> = {};
    for (const sel of MODAL_INNER_SCROLL_SELECTORS) {
      const el = document.querySelector<HTMLElement>(sel);
      if (el) {
        nextInner[sel] = el.scrollTop;
      }
    }
    modalInnerScrollTops = nextInner;
  } else {
    modalOverlayScrollTop = 0;
    groupMemberPickerScrollTop = 0;
    modalCardScrollTop = 0;
    modalInnerScrollTops = {};
  }
}

function restoreScrollPosition(): void {
  if (!snapshot) return;
  suppressQuotaScrollHideUntil = Date.now() + 180;
  const listEl = document.querySelector<HTMLElement>(".account-list");
  if (listEl) {
    listEl.scrollTop =
      viewMode === "groups"
        ? lastGroupListScroll
        : (scrollOffsets[snapshot.selectedProviderId] ?? 0);
  }
  const mobileScrollEl = document.querySelector<HTMLElement>(".mobile-im-scroll");
  if (mobileScrollEl) {
    mobileScrollEl.scrollTop = scrollOffsets[`mobile:${mobileTab}`] ?? 0;
  }
  const desktopScrollEl = document.querySelector<HTMLElement>(".wx-list-scroll");
  if (desktopScrollEl) {
    desktopScrollEl.scrollTop = scrollOffsets[`desktop:${desktopTab}`] ?? 0;
  }
  const chatFilterBarEl = document.querySelector<HTMLElement>(".wx-chat-filter-bar");
  if (chatFilterBarEl) {
    chatFilterBarEl.scrollLeft = lastChatFilterBarScrollLeft;
  }
  restoreChatMessageScrollPositions();
  if (modal.kind !== "none") {
    const modalOverlayEl = document.querySelector<HTMLElement>(".inline-modal");
    if (modalOverlayEl) {
      modalOverlayEl.scrollTop = modalOverlayScrollTop;
    }
    const pickerEl = document.querySelector<HTMLElement>(".group-member-picker");
    if (pickerEl) {
      pickerEl.scrollTop = groupMemberPickerScrollTop;
    }
    const modalCardEl = document.querySelector<HTMLElement>(".modal-card");
    if (modalCardEl) {
      modalCardEl.scrollTop = modalCardScrollTop;
    }
    for (const sel of MODAL_INNER_SCROLL_SELECTORS) {
      const saved = modalInnerScrollTops[sel];
      if (typeof saved === "number") {
        const el = document.querySelector<HTMLElement>(sel);
        if (el) {
          el.scrollTop = saved;
        }
      }
    }
  }
}

function rerenderPreservingScroll(): void {
  if (isAccountDragReordering) {
    deferredFullRenderAfterDrag = true;
    return;
  }
  render();
}

async function runCheckForUpdates(silent: boolean): Promise<void> {
  if (updateState.checking || updateState.installing) return;
  const previous = updateState.result;
  updateState.checking = true;
  if (!silent) {
    updateState.error = null;
    updateState.outcomeStatus = null;
    updateState.outcomeMessage = null;
    if (modal.kind === "update") {
      rerenderPreservingScroll();
    }
  }
  try {
    const res = await invoke<UpdateCheckResult>("check_for_updates");
    updateState.result = res;
    updateState.error = null;
    updateState.lastCheckedAt = Date.now();
    updateState.lastFailedAt = 0;
  } catch (err) {
    updateState.lastFailedAt = Date.now();
    if (!silent) {
      updateState.error = String(err);
    }
  } finally {
    updateState.checking = false;
    const next = updateState.result;
    if (!silent || modal.kind === "update" || Boolean(previous?.hasUpdate) !== Boolean(next?.hasUpdate) ||
        (next?.hasUpdate && previous?.latestVersion !== next.latestVersion)) {
      rerenderPreservingScroll();
    }
  }
}

async function maybeAutoCheckForUpdates(): Promise<void> {
  if (updateState.checking || updateState.installing) return;
  const now = Date.now();
  if (updateState.lastCheckedAt === 0) {
    if (updateState.lastFailedAt === 0 || now - updateState.lastFailedAt >= 2 * 60 * 1000) {
      await runCheckForUpdates(true);
    }
    return;
  }
  const interval = updateState.result?.hasUpdate ? 2 * 60 * 60 * 1000 : 30 * 60 * 1000;
  if (now - updateState.lastCheckedAt >= interval) {
    await runCheckForUpdates(true);
  }
}

async function runDownloadAndInstall(): Promise<void> {
  const res = updateState.result;
  if (!res?.downloadUrl || updateState.checking || updateState.installing) return;
  updateState.installing = true;
  updateState.error = null;
  updateState.outcomeStatus = null;
  updateState.outcomeMessage = null;
  lastRenderedUpdateStage = "downloading";
  updateState.progress = {
    stage: "downloading",
    downloaded: 0,
    total: res.size,
    percent: 0,
    message: t("正在准备下载..."),
  };
  rerenderPreservingScroll();
  try {
    const outcome = await invoke<InstallUpdateOutcome>("download_and_install_update", {
      request: {
        version: res.latestVersion,
        downloadUrl: res.downloadUrl,
        sha256: res.sha256,
        filename: res.filename,
      },
    });
    updateState.outcomeStatus = outcome.status;
    updateState.outcomeMessage = outcome.message;
  } catch (err) {
    updateState.error = String(err);
    if (modal.kind !== "update") {
      showInlineNotice(tBackend(updateState.error));
    }
  } finally {
    updateState.installing = false;
    patchBackgroundUpdatePillDom();
    rerenderPreservingScroll();
  }
}

function isModalCloseBlocked(m: ModalMode): boolean {
  if (m.kind === "team") return Boolean(m.draft.sending);
  if (m.kind === "none") return false;
  if (m.kind === "update") return isUpdateModalCloseBlocked();
  if (
    m.kind === "add" ||
    m.kind === "rename" ||
    m.kind === "group" ||
    m.kind === "group-knowledge" ||
    m.kind === "external-agents" ||
    m.kind === "custom-provider" ||
    m.kind === "prompt-templates" ||
    m.kind === "note-editor" ||
    m.kind === "bb-proxy" ||
    m.kind === "muse-network" ||
    m.kind === "bb-share-group" ||
    m.kind === "bb-monitor"
  ) {
    return Boolean(m.saving);
  }
  if (m.kind === "settings") {
    return Boolean(m.saving || m.imSaving);
  }
  if (m.kind === "sync") {
    return Boolean(
      m.lanShareBusy ||
        m.lanPullBusy ||
        m.lanScanBusy ||
        m.webdavTestBusy ||
        m.webdavPushBusy ||
        m.webdavPullBusy ||
        m.webdavAutoSaving ||
        m.selfHostedAuthBusy ||
        m.selfHostedPullEventsBusy ||
        m.selfHostedDevicesBusy ||
        m.selfHostedLogoutBusy ||
        m.selfHostedRevokingId ||
        m.cloudConfigQrBusy ||
        m.cloudConfigImportBusy ||
        m.fileExportBusy ||
        m.fileImportBusy
    );
  }
  return false;
}

async function closeCurrentModal(): Promise<void> {
  const prev = modalReturnStack.pop();
  if (prev) {
    await setModal(prev, { preserveReturnStack: true });
    return;
  }
  await setModal({ kind: "none" });
}

async function setModal(
  next: ModalMode,
  opts?: { preserveReturnStack?: boolean }
): Promise<void> {
  if (modal.kind === "sync" && next.kind !== "sync" && modal.lanShareInfo) {
    void invoke("stop_lan_sync_share").catch(() => {});
  }
  if (modal.kind === "team" && modal.draft.planning && (next.kind !== "team" || next.draft !== modal.draft)) {
    cancelTeamPlanning(modal.draft);
  }
  if (!opts?.preserveReturnStack) {
    const isParentModal =
      modal.kind === "cue-auth" || modal.kind === "notes-mobile" || modal.kind === "dashboard";
    const isChildModal =
      next.kind === "team" ||
      next.kind === "media-preview" ||
      next.kind === "note-picker" ||
      next.kind === "note-editor" ||
      next.kind === "bb-monitor";
    if (isParentModal && isChildModal) {
      modalReturnStack.push(modal);
    } else if (next.kind === "none") {
      modalReturnStack = [];
    }
  }
  const prevKind = modal.kind;
  const wasActive = prevKind !== "none";
  const isActive = next.kind !== "none";
  if (next.kind !== prevKind || activeRoutePicker?.kind === "account-modal") {
    closeRoutePicker();
  }
  if (isActive) {
    healthCheckOverlay = null;
    mcpClientOverlay = null;
    chromeProfileOverlay = null;
    museGalleryOverlay = null;
    arenaOverlay = null;
    batchQueueOverlay = null;
    if (workspaceSwitcherState) workspaceSwitcherState.modalOpen = false;
    openExportMenuKind = null;
    closeRemarkPopover();
    hideQuotaHoverPopover();
  }
  if (prevKind === "cue-auth" && next.kind !== "cue-auth") {
    cueStageBusy = false;
    cueDirectSending = false;
  }
  if (next.kind !== prevKind) {
    if (prevKind === "settings" && modal.kind === "settings" && next.kind !== "settings") {
      imQrPollSeq += 1;
      stopImStatusPolling();
      const savedZoom = clampUiZoomPercent(snapshot?.settings?.uiZoomPercent);
      if (modal.uiZoomPercent !== savedZoom) {
        void applyFrontendUiZoom(savedZoom, false);
      }
    }
    shouldAnimateModal = isActive;
    modalOverlayScrollTop = 0;
    groupMemberPickerScrollTop = 0;
    modalCardScrollTop = 0;
    modalInnerScrollTops = {};
  }
  modal = next;
  if (wasActive !== isActive) {
    try {
      const reply = await invoke<AccountSwitchReply>("set_modal_active", {
        active: isActive,
        groupChatsVersion: snapshot?.groupChatsVersion,
        cueDirectChatsVersion: snapshot?.cueDirectChats ? snapshot.cueDirectChatsVersion : undefined,
      });
      if (modal !== next) return;
      const restored = restoreSwitchHistory(reply, snapshot);
      if (restored) {
        snapshot = restored;
      } else {
        const full = await invoke<ManagerSnapshot>("get_manager_state");
        if (modal !== next) return;
        snapshot = reconcileHistory(full, snapshot);
      }
    } catch (err) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
      }
    }
  }
  render();
  if (next.kind === "add" || next.kind === "rename") {
    const input = document.querySelector<HTMLInputElement>("#modal-alias-input");
    if (input) {
      input.focus();
      input.select();
    }
  } else if (next.kind === "group") {
    const input = document.querySelector<HTMLInputElement>("#modal-group-name-input");
    if (input) {
      input.focus();
      input.select();
    }
  } else if (next.kind === "group-knowledge") {
    document.querySelector<HTMLTextAreaElement>("#modal-group-context-input")?.focus();
  } else if (next.kind === "settings") {
    document.querySelector<HTMLInputElement>("#modal-shortcut-input")?.focus();
  } else if (next.kind === "remove" || next.kind === "delete-group") {
    document.querySelector<HTMLButtonElement>("#modal-confirm-btn")?.focus();
  } else if (next.kind === "command-palette") {
    const input = document.querySelector<HTMLInputElement>("#cmd-palette-input");
    if (input) {
      input.focus();
      input.select();
    }
  }
}

let navSwitchGen = 0;

async function callCommand(
  cmd: string,
  args: Record<string, unknown> = {},
  optimisticTarget: AccountKey | null = null
): Promise<boolean> {
  const isNavCmd =
    cmd === "switch_account" || cmd === "select_group_chat" || cmd === "select_provider";
  const isGroupSendCmd = cmd === "send_group_message";
  if (isNavCmd) {
    if (cmd === "select_group_chat" && builtinBrowserOpen) {
      builtinBrowserOpen = false;
      lastBuiltinBrowserLayoutKey = "";
      syncBuiltinBrowserLayoutToBackend(true);
    }
    const myGen = ++navSwitchGen;
    const targetIsAlreadyWarm =
      cmd === "switch_account" &&
      optimisticTarget !== null &&
      Boolean(snapshot && !isMobilePlatform(snapshot.platform)) &&
      Boolean(
        snapshot?.warmAccounts.some(
          (w) =>
            w.providerId === optimisticTarget.providerId &&
            w.uuid === optimisticTarget.uuid
        )
      );
    saveScrollPosition(modal.kind !== "none");
    if (optimisticTarget && !targetIsAlreadyWarm) {
      optimisticSwitching = optimisticTarget;
      if (snapshot && isMobilePlatform(snapshot.platform)) {
        snapshot = { ...snapshot, activeAccount: null };
      }
      render();
      restoreScrollPosition();
    }
    try {
      let nextSnap: ManagerSnapshot;
      if (cmd === "switch_account" && snapshot) {
        const reply = await invoke<AccountSwitchReply>(cmd, {
          ...args,
          groupChatsVersion: snapshot.groupChatsVersion,
          cueDirectChatsVersion: snapshot.cueDirectChats ? snapshot.cueDirectChatsVersion : undefined,
        });
        if (myGen !== navSwitchGen) return false;
        const restored = restoreSwitchHistory(reply, snapshot);
        if (restored) {
          nextSnap = restored;
        } else {
          const full = await invoke<ManagerSnapshot>("get_manager_state");
          if (myGen !== navSwitchGen) return false;
          nextSnap = reconcileHistory(full, snapshot);
        }
      } else {
        nextSnap = await invoke<ManagerSnapshot>(cmd, args);
      }
      if (myGen !== navSwitchGen) return false;
      snapshot = nextSnap;
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      return true;
    } catch (err) {
      if (myGen === navSwitchGen && snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
      }
      return false;
    } finally {
      if (myGen === navSwitchGen) {
        optimisticSwitching = null;
        render();
        restoreScrollPosition();
      }
    }
  }
  if (isGroupSendCmd) {
    const sendNavGen = navSwitchGen;
    saveScrollPosition();
    try {
      const nextSnap = await invoke<ManagerSnapshot>(cmd, args);
      const merged = reconcileHistory(nextSnap, snapshot);
      invalidateCachedCustomReplySound();
      if (sendNavGen === navSwitchGen) {
        snapshot = merged;
        syncViewModeFromSnapshot(snapshot);
      } else if (snapshot) {
        snapshot = {
          ...merged,
          activeAccount: snapshot.activeAccount,
          activeGroupId: snapshot.activeGroupId,
          selectedProviderId: snapshot.selectedProviderId,
          switchingAccount: snapshot.switchingAccount,
        };
      }
      return true;
    } catch (err) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
      }
      return false;
    } finally {
      render();
      restoreScrollPosition();
    }
  }
  if (busy) return false;
  busy = true;
  saveScrollPosition();
  if (optimisticTarget) {
    optimisticSwitching = optimisticTarget;
    if (snapshot) {
      snapshot = { ...snapshot, activeAccount: null };
    }
    render();
    restoreScrollPosition();
  }
  try {
    snapshot = await invoke<ManagerSnapshot>(cmd, args);
    if (cmd === "update_app_settings") {
      invalidateCachedCustomReplySound();
    }
    syncViewModeFromSnapshot(snapshot);
    return true;
  } catch (err) {
    if (
      (cmd === "add_account" && modal.kind === "add") ||
      (cmd === "open_muse_network" && modal.kind === "muse-network") ||
      (cmd === "rename_account" && modal.kind === "rename") ||
      (cmd === "clear_account_data" && modal.kind === "rename") ||
      (cmd === "import_account_cookies" && modal.kind === "rename") ||
      ((cmd === "create_group_chat" || cmd === "update_group_chat") && modal.kind === "group") ||
      ((cmd === "update_group_knowledge" || cmd === "reset_group_thread_binding") &&
        modal.kind === "group-knowledge") ||
      ((cmd === "upsert_external_agent" || cmd === "delete_external_agent") &&
        modal.kind === "external-agents") ||
      ((cmd === "save_proxy_pool" || cmd === "delete_proxy_pool") && modal.kind === "proxy-pool") ||
      (cmd === "update_app_settings" && modal.kind === "settings")
    ) {
      modal.error = String(err);
    } else if (snapshot) {
      snapshot = { ...snapshot, notice: String(err) };
    }
    return false;
  } finally {
    optimisticSwitching = null;
    busy = false;
    render();
    restoreScrollPosition();
  }
}

function currentProvider(state: ManagerSnapshot): ProviderInfo {
  return (
    state.providers.find((p) => p.id === state.selectedProviderId) ??
    state.providers[0]
  );
}

async function resolveTemplateDynamicVars(content: string): Promise<string> {
  const now = new Date();
  const yyyy = String(now.getFullYear());
  const mm = String(now.getMonth() + 1).padStart(2, "0");
  const dd = String(now.getDate()).padStart(2, "0");
  const hh = String(now.getHours()).padStart(2, "0");
  const min = String(now.getMinutes()).padStart(2, "0");
  const dateStr = `${yyyy}-${mm}-${dd}`;
  const timeStr = `${hh}:${min}`;
  const dateTimeStr = `${dateStr} ${timeStr}`;
  let out = content
    .replace(/\{\{\s*datetime\s*\}\}/gi, dateTimeStr)
    .replace(/\{\{\s*date\s*\}\}/gi, dateStr)
    .replace(/\{\{\s*time\s*\}\}/gi, timeStr);
  if (/\{\{\s*clipboard\s*\}\}/i.test(out)) {
    let clip = "";
    try {
      if (navigator.clipboard && typeof navigator.clipboard.readText === "function") {
        clip = await navigator.clipboard.readText();
      }
    } catch {
      clip = "";
    }
    out = out.replace(/\{\{\s*clipboard\s*\}\}/gi, clip);
  }
  return out;
}

async function triggerQuotaSyncAction(): Promise<void> {
  if (!snapshot) return;
  await callCommand("trigger_quota_sync");
}

async function toggleNotificationSoundAction(): Promise<void> {
  if (!snapshot) return;
  const s = snapshot.settings;
  await callCommand("update_app_settings", {
    minimizeToTray: s.minimizeToTray,
    globalShortcut: s.globalShortcut,
    autoApprove: Boolean(s.autoApprove),
    isolateSameProxyKeepAlive: Boolean(s.isolateSameProxyKeepAlive),
    maxWarmDesktopViews: s.maxWarmDesktopViews ?? 10,
    idleReclaimMins: s.idleReclaimMins ?? 30,
    silentSyncIntervalMins: s.silentSyncIntervalMins ?? 15,
    enableProtocolTransport: s.enableProtocolTransport ?? true,
    uiZoomPercent: clampUiZoomPercent(s.uiZoomPercent),
    replyNotificationEnabled: s.replyNotificationEnabled ?? true,
    replySoundEnabled: !(s.replySoundEnabled ?? true),
    replySoundPreset: s.replySoundPreset ?? "chime",
    replySoundVolume: s.replySoundVolume ?? 85,
    replySoundCustomName: s.replySoundCustomName ?? null,
    replySoundCustomDataUrl: s.replySoundCustomDataUrl ?? null,
    clearReplySoundCustom: false,
    notifyOnlyWhenBackground: Boolean(s.notifyOnlyWhenBackground),
    persistentKeepAliveEnabled: s.persistentKeepAliveEnabled ?? true,
    maskAccountEmail: Boolean(s.maskAccountEmail),
  });
}

async function switchToAccountAction(providerId: string, uuid: string): Promise<void> {
  if (!snapshot) return;
  if (modal.kind !== "none") {
    await setModal({ kind: "none" });
  }
  const pid = providerId as ProviderId;
  clearUnreadForTarget(unreadKeyForAccount(pid, uuid));
  viewMode = "provider";
  directTopicsOpen = false;
  if (!isMobilePlatform(snapshot.platform)) {
    desktopTab = "chats";
  }
  const alreadyWarm = snapshot.warmAccounts.some(
    (k) => k.providerId === pid && k.uuid === uuid
  );
  const ok = await callCommand(
    "switch_account",
    { providerId: pid, uuid },
    alreadyWarm ? null : { providerId: pid, uuid }
  );
  if (ok && snapshot && isMobilePlatform(snapshot.platform)) {
    const refreshed = snapshot.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
    const ext = (snapshot.externalAgents ?? []).find((e) => e.id === uuid);
    if (usesNativeDirectStage(refreshed) || ext) {
      await setModal({ kind: "cue-auth", providerId: pid, uuid });
    }
  }
}

async function openCommandPalette(): Promise<void> {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  if (modal.kind === "command-palette") return;
  if (modal.kind !== "none") return;
  await setModal({ kind: "command-palette", query: "", selectedIdx: 0 });
}

async function toggleCommandPalette(): Promise<void> {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  if (modal.kind === "command-palette") {
    await setModal({ kind: "none" });
    return;
  }
  if (modal.kind !== "none") return;
  await setModal({ kind: "command-palette", query: "", selectedIdx: 0 });
}

interface CommandPaletteItem {
  id: string;
  group: string;
  label: string;
  sub: string;
  badge?: string;
  searchText: string;
  run: () => Promise<void> | void;
}

function buildCommandPaletteItems(state: ManagerSnapshot, query: string): CommandPaletteItem[] {
  const provMap = new Map(state.providers.map((p) => [p.id, p]));
  const items: CommandPaletteItem[] = [];

  for (const acc of state.accounts) {
    const prov = provMap.get(acc.providerId);
    if (!prov || !prov.enabled) continue;
    const provName = localizeProviderShortName(prov);
    const alias = sidebarAccountName(acc);
    const quotaSuffix = acc.quotaPercent !== null && acc.quotaPercent !== undefined
      ? `${acc.quotaPercent}%`
      : acc.authState === "logged_out"
        ? t("未登录")
        : "";
    const isCur = isSameKey(state.activeAccount, acc);
    const remarkText = (acc.remark ?? "").trim();
    const displayEmail = formatAccountEmail(acc.accountEmail, Boolean(state.settings.maskAccountEmail));
    const subParts = [
      provName,
      remarkText ? `[${remarkText}]` : "",
      displayEmail && displayEmail !== alias && (acc.accountEmail ?? "").trim() !== alias ? displayEmail : "",
      acc.agentName && acc.agentName !== alias ? acc.agentName : "",
      acc.proxyUrl ? sanitizeProxyDisplay(acc.proxyUrl) : "",
    ].filter(Boolean);
    items.push({
      id: `acc:${acc.providerId}:${acc.uuid}`,
      group: t("账号直达"),
      label: `${alias}`,
      sub: subParts.join(" · "),
      badge: isCur ? t("当前") : quotaSuffix || undefined,
      searchText: `${alias} ${acc.alias} ${acc.agentName ?? ""} ${acc.remark ?? ""} ${acc.accountEmail ?? ""} ${provName} ${prov.name} ${acc.providerId} ${acc.uuid} ${sanitizeProxyDisplay(acc.proxyUrl)}`.toLowerCase(),
      run: async () => {
        await switchToAccountAction(acc.providerId, acc.uuid);
      },
    });
  }

  for (const grp of state.groupChats) {
    items.push({
      id: `grp:${grp.id}`,
      group: t("群聊协作"),
      label: grp.name,
      sub: t("{0} 位成员", grp.members.length),
      badge: state.activeGroupId === grp.id && viewMode === "groups" ? t("当前") : t("群聊"),
      searchText: `${grp.name} 群聊 group`.toLowerCase(),
      run: async () => {
        await setModal({ kind: "none" });
        clearUnreadForTarget(unreadKeyForGroup(grp.id));
        viewMode = "groups";
        desktopTab = "chats";
        await callCommand("select_group_chat", { groupId: grp.id });
      },
    });
  }

  for (const prov of state.providers) {
    if (!prov.enabled) continue;
    const pName = localizeProviderShortName(prov);
    const accCount = state.accounts.filter((a) => a.providerId === prov.id).length;
    items.push({
      id: `prov:${prov.id}`,
      group: t("平台视图"),
      label: pName,
      sub: prov.name,
      badge: `${accCount}`,
      searchText: `${pName} ${prov.name} ${prov.id} platform`.toLowerCase(),
      run: async () => {
        await setModal({ kind: "none" });
        viewMode = "provider";
        desktopTab = "chats";
        setChatPlatformFilter(prov.id);
        await callCommand("select_provider", { providerId: prov.id });
      },
    });
  }

  for (const pool of state.proxyPools ?? []) {
    items.push({
      id: `pool:${pool.id}`,
      group: t("代理池"),
      label: pool.name,
      sub: `${pool.proxies.length} ${t("节点")}`,
      badge: t("代理"),
      searchText: `${pool.name} proxy clash 节点 代理`.toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openProxyPool(pool.id, true);
        }
      },
    });
  }

  const quickActions: CommandPaletteItem[] = [
    {
      id: "act:refresh-quota",
      group: t("快捷操作"),
      label: t("一键刷新全平台可用额度"),
      sub: t("同步所有在线账号最新余额与重置时间"),
      badge: navigator.userAgent.includes("Mac") ? "⌘⇧R" : "Ctrl+⇧R",
      searchText: "refresh quota sync 刷新 额度 同步".toLowerCase(),
      run: async () => {
        await setModal({ kind: "none" });
        await triggerQuotaSyncAction();
      },
    },
    {
      id: "act:dashboard-overview",
      group: t("快捷操作"),
      label: t("打开总览看板"),
      sub: t("查看账号余额预警、登录态健康与失败重试"),
      searchText: "dashboard overview 总览 看板 预警".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openDashboard("overview", true);
        }
      },
    },
    {
      id: "act:dashboard-metrics",
      group: t("快捷操作"),
      label: t("查看近 7 天用量与延迟排行"),
      sub: t("对比各账号响应耗时与调用成功率图表"),
      searchText: "metrics 7天 用量 排行 图表 统计 latency".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openDashboard("metrics", true);
        }
      },
    },
    {
      id: "act:dashboard-tasks",
      group: t("快捷操作"),
      label: t("管理单号定时巡检任务"),
      sub: t("设置每日自动汇报或定时保活巡检"),
      searchText: "schedule tasks 定时 任务 巡检".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openDashboard("tasks", true);
        }
      },
    },
    {
      id: "act:proxy-pool",
      group: t("快捷操作"),
      label: t("管理 Clash 订阅与代理池路由"),
      sub: t("导入订阅或查看本机 Clash 控制器分组"),
      searchText: "proxy pool clash 代理池 订阅 节点".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openProxyPool(undefined, true);
        }
      },
    },
    {
      id: "act:keep-alive",
      group: t("快捷操作"),
      label: t("立即执行持久化保活巡检"),
      sub: t("向在线账号发送保活心跳并备份 Cookie 保险库"),
      searchText: "keep alive 保活 心跳 cookie 保险库".toLowerCase(),
      run: async () => {
        await setModal({ kind: "none" });
        try {
          const rep = await invoke<{ totalAuth: number; vaultedCount: number; refreshedCount: number }>(
            "run_persistent_keep_alive_now"
          );
          if (snapshot) {
            snapshot = {
              ...snapshot,
              notice: t("已完成全量保活：续期 {0}/{1} 个账号，保险库保护 {2} 个", rep.refreshedCount, rep.totalAuth, rep.vaultedCount),
            };
            scheduleCoalescedRender();
          }
        } catch (err) {
          if (snapshot) {
            snapshot = { ...snapshot, notice: String(err) };
            scheduleCoalescedRender();
          }
        }
      },
    },
    {
      id: "act:prompt-templates",
      group: t("快捷操作"),
      label: t("Prompt 快捷指令模板（支持变量）"),
      sub: t("编辑 / 指令及 {{clipboard}} / {{date}} 变量"),
      searchText: "prompt template slash 模板 快捷指令 clipboard".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openPromptTemplates(true);
        }
      },
    },
    {
      id: "act:builtin-browser",
      group: t("快捷操作"),
      label: t("打开内置浏览器（AI 对话控制分屏）"),
      sub: t("左聊右看：用当前 AI 账号一边对话一边自动操作内置网页"),
      searchText: "browser webview 内置浏览器 分屏 自动化".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openBuiltinBrowser();
        }
      },
    },
    {
      id: "act:settings",
      group: t("快捷操作"),
      label: t("打开系统设置"),
      sub: t("快捷键、保活窗口上限、机器人与通知偏好"),
      searchText: "settings 设置 偏好 通知 保活".toLowerCase(),
      run: async () => {
        if (latestModalOpeners) {
          await latestModalOpeners.openSettings("general", true);
        }
      },
    },
    {
      id: "act:updates",
      group: t("快捷操作"),
      label: t("检查应用更新与版本说明"),
      sub: t("从多源更新清单查看最新版本与更新日志"),
      searchText: "update release 更新 版本".toLowerCase(),
      run: async () => {
        await setModal({ kind: "update" });
        if (!updateState.checking && !updateState.installing) {
          void runCheckForUpdates(false);
        }
      },
    },
    {
      id: "act:cycle-theme",
      group: t("快捷操作"),
      label: t("切换外观主题（浅色 / 深色 / 跟随系统）"),
      sub: t("当前模式：{0}", themeLabel(themeMode)),
      searchText: "theme dark light 主题 深色 浅色 夜间".toLowerCase(),
      run: async () => {
        await setModal({ kind: "none" });
        cycleThemeMode();
      },
    },
    {
      id: "act:toggle-sound",
      group: t("快捷操作"),
      label: state.settings.replySoundEnabled ? t("静音回复提示音") : t("开启回复提示音"),
      sub: state.settings.replySoundEnabled ? t("当前状态：已开启提示音") : t("当前状态：已静音"),
      searchText: "sound mute 静音 提示音 通知".toLowerCase(),
      run: async () => {
        await setModal({ kind: "none" });
        await toggleNotificationSoundAction();
      },
    },
  ];
  items.push(...quickActions);

  const tokens = query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
  if (tokens.length === 0) {
    return items.slice(0, 24);
  }
  return items
    .filter((it) => tokens.every((tk) => it.searchText.includes(tk)))
    .slice(0, 30);
}

function renderCommandPaletteListHtml(items: CommandPaletteItem[], selectedIdx: number): string {
  if (items.length === 0) {
    return `<div class="cmd-palette-empty">${tHtml("未找到匹配的账号、群聊或操作指令")}</div>`;
  }
  const safeIdx = Math.max(0, Math.min(items.length - 1, selectedIdx));
  return items
    .map(
      (it, idx) => `
      <button class="cmd-palette-item ${idx === safeIdx ? "active" : ""}" data-cmd-palette-idx="${idx}" type="button">
        <span class="cmd-palette-item-group">${escapeHtml(it.group)}</span>
        <span class="cmd-palette-item-main">
          <span class="cmd-palette-item-label">${escapeHtml(it.label)}</span>
          ${it.sub ? `<span class="cmd-palette-item-sub">${escapeHtml(it.sub)}</span>` : ""}
        </span>
        ${it.badge ? `<span class="cmd-palette-item-badge">${escapeHtml(it.badge)}</span>` : ""}
      </button>
    `
    )
    .join("");
}

function renderCommandPaletteGlobalSection(state: ManagerSnapshot, query: string): string {
  const q = query.trim();
  if (q.length < 2) return "";
  if (!loadedGlobalSearch) {
    void ensureGlobalSearchLoaded().then(() => {
      if (modal.kind === "command-palette" && snapshot) {
        const cmdList = document.querySelector<HTMLElement>("#cmd-palette-list");
        if (cmdList) {
          const items = buildCommandPaletteItems(snapshot, modal.query);
          cmdList.innerHTML =
            renderCommandPaletteListHtml(items, modal.selectedIdx) +
            renderCommandPaletteGlobalSection(snapshot, modal.query);
        }
      }
    });
    return `<div class="cmd-palette-global-section"><div class="cmd-palette-global-head">${tHtml("正在加载全文搜索引擎…")}</div></div>`;
  }
  const hits = loadedGlobalSearch.searchGlobalWorkspace(state, q, 12);
  if (hits.length === 0) return "";
  return `
    <div class="cmd-palette-global-section">
      <div class="cmd-palette-global-head">${tHtml("全文消息与笔记 ({0})", hits.length)}</div>
      ${loadedGlobalSearch.renderGlobalSearchHitsHtml(hits, q)}
    </div>
  `;
}

function renderCommandPaletteModal(
  state: ManagerSnapshot,
  cm: Extract<ModalMode, { kind: "command-palette" }>
): string {
  const items = buildCommandPaletteItems(state, cm.query);
  const safeIdx = items.length > 0 ? Math.max(0, Math.min(items.length - 1, cm.selectedIdx)) : 0;
  return `
    <div class="${modalOverlayClass()} cmd-palette-overlay" role="dialog" aria-modal="true" aria-label="${tHtml("全局命令面板")}">
      <div class="modal-card cmd-palette-modal">
        <div class="cmd-palette-input-wrap">
          <span class="cmd-palette-search-icon">${ICON_SEARCH}</span>
          <input id="cmd-palette-input" class="cmd-palette-input" type="text" autocomplete="off" placeholder="${tHtml("搜索账号、平台、群聊、代理节点或操作指令…")}" value="${escapeHtml(cm.query)}" />
          <kbd class="cmd-palette-kbd">Esc</kbd>
        </div>
        <div id="cmd-palette-list" class="cmd-palette-list">
          ${renderCommandPaletteListHtml(items, safeIdx)}
          ${renderCommandPaletteGlobalSection(state, cm.query)}
        </div>
        <div class="cmd-palette-foot">
          <span><kbd class="cmd-palette-kbd">↑↓</kbd> ${tHtml("选择")}</span>
          <span><kbd class="cmd-palette-kbd">Enter</kbd> ${tHtml("执行直达")}</span>
          <span><kbd class="cmd-palette-kbd">${navigator.userAgent.includes("Mac") ? "⌘K" : "Ctrl+K"}</kbd> ${tHtml("随时呼出")}</span>
        </div>
      </div>
    </div>
  `;
}

function renderUpdateModal(): string {
  const res = updateState.result;
  const curVer = res ? res.currentVersion : "...";
  const hasUpdate = Boolean(res?.hasUpdate);
  const title = hasUpdate
    ? t("发现新版本 v{0}", escapeHtml(res!.latestVersion))
    : t("检查更新");

  const versionRow = res
    ? `
      <div class="update-version-row">
        <span class="update-version-pill">${tHtml("当前 v{0}", escapeHtml(curVer))}</span>
        ${
          hasUpdate
            ? `<span>→</span><span class="update-version-pill latest">${tHtml("最新 v{0}", escapeHtml(res.latestVersion))}</span>`
            : ""
        }
        ${res.size ? `<span class="update-size-label">${escapeHtml(formatBytes(res.size))}</span>` : ""}
      </div>
    `
    : `<div class="modal-desc">${tHtml("正在连接 GitHub Releases 检查版本信息...")}</div>`;

  let bodyHtml = "";
  if (updateState.checking && !res) {
    bodyHtml = `
      <div class="update-progress-wrap">
        <div class="update-progress-track"><div class="update-progress-fill indeterminate"></div></div>
      </div>
    `;
  } else if (res) {
    const noteText = res.releaseNotes.trim();
    if (hasUpdate) {
      bodyHtml += `<div class="update-notes">${escapeHtml(noteText || t("包含稳定性改进与问题修复。"))}</div>`;
      if (!res.downloadUrl) {
        bodyHtml += `<div class="modal-desc">${tHtml("当前发布尚未包含本平台自动安装包，请点击「发布页」手动下载。")}</div>`;
      }
    } else {
      bodyHtml += `<div class="modal-desc">${tHtml("当前已是最新版本（v{0}）。", escapeHtml(res.latestVersion || curVer))}</div>`;
      if (noteText) {
        bodyHtml += `<div class="update-notes">${escapeHtml(noteText)}</div>`;
      }
    }
  }

  const prog = updateState.progress;
  const showProgress =
    prog &&
    prog.stage !== "error" &&
    (updateState.installing ||
      updateState.outcomeStatus === "restarting" ||
      prog.stage === "ready");
  if (showProgress) {
    lastRenderedUpdateStage = prog.stage;
    const isIndeterminate = prog.percent === null;
    const widthStyle = isIndeterminate ? "" : `style="width:${Math.max(0, Math.min(100, prog.percent!))}%"`;
    bodyHtml += `
      <div class="update-progress-wrap">
        <div class="update-progress-meta">
          <span id="update-progress-text">${escapeHtml(tBackend(prog.message))}</span>
          <span id="update-progress-pct" class="update-progress-pct">${escapeHtml(formatProgressSummary(prog))}</span>
        </div>
        <div class="update-progress-track">
          <div id="update-progress-bar" class="update-progress-fill ${isIndeterminate ? "indeterminate" : ""}" ${widthStyle}></div>
        </div>
      </div>
    `;
  }

  if (updateState.outcomeMessage) {
    bodyHtml += `<div class="update-outcome-box">${escapeHtml(tBackend(updateState.outcomeMessage))}</div>`;
  }
  if (updateState.error) {
    bodyHtml += `<div class="update-error-box">${escapeHtml(tBackend(updateState.error))}</div>`;
  }

  const canInstall = hasUpdate && Boolean(res?.downloadUrl);
  const disablePrimary =
    updateState.checking ||
    updateState.installing ||
    updateState.outcomeStatus === "restarting";
  const primaryBtn = canInstall
    ? `<button id="update-install-btn" class="btn primary" type="button" ${disablePrimary ? "disabled" : ""}>${
        updateState.installing
          ? t("更新中...")
          : updateState.outcomeStatus === "needs_permission"
            ? t("已授权，继续安装")
            : snapshot?.platform === "ios"
              ? t("前往下载 IPA")
              : t("立即下载并更新")
      }</button>`
    : `<button id="update-recheck-btn" class="btn primary" type="button" ${disablePrimary ? "disabled" : ""}>${
        updateState.checking ? t("检查中...") : t("重新检查")
      }</button>`;

  const pageBtn = res?.releasePageUrl
    ? `<button id="update-open-page-btn" class="btn" type="button">${tHtml("发布页")}</button>`
    : "";

  const closeBlocked = isUpdateModalCloseBlocked();
  const canMinimizeDownload = isUpdateDownloadMinimizable();
  return `
    <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
      <div class="modal-card">
        <div class="modal-title">${title}</div>
        ${versionRow}
        ${bodyHtml}
        <div class="modal-footer">
          <button id="modal-cancel-btn" class="btn" type="button" ${closeBlocked ? "disabled" : ""} ${canMinimizeDownload ? `title="${tHtml("在后台继续下载，可随时点击进度标签查看")}"` : ""}>${canMinimizeDownload ? tHtml("后台下载") : tHtml("关闭")}</button>
          ${pageBtn}
          ${primaryBtn}
        </div>
      </div>
    </div>
  `;
}

let loadedDashboardModal: typeof import("./views/dashboardModal") | null = null;
let loadedSettingsModal: typeof import("./views/settingsModal") | null = null;
let loadedSyncModal: typeof import("./views/syncModal") | null = null;
let loadedProxyPoolModal: typeof import("./views/proxyPoolModal") | null = null;
let loadedGroupModals: typeof import("./views/groupModals") | null = null;
let loadedExtraModals: typeof import("./views/extraModals") | null = null;
let loadingModalKinds = new Set<string>();

function renderLazyModalPlaceholder(kind: ModalMode["kind"], loader: () => Promise<void>): string {
  if (!loadingModalKinds.has(kind)) {
    loadingModalKinds.add(kind);
    void loader()
      .catch(() => {})
      .finally(() => {
        loadingModalKinds.delete(kind);
      });
  }
  return `<div class="${modalOverlayClass()}" role="dialog" aria-modal="true"><div class="modal-card"><div class="modal-hint">${tHtml("加载中...")}</div></div></div>`;
}

function webTeamButton(state: ManagerSnapshot, key: AccountKey): string {
  const blocked = Boolean(teamChannelIssue(state, key));
  if (
    blocked &&
    !hasLocalTeamTasks(
      state,
      { kind: "web", owner: { providerId: key.providerId, uuid: key.uuid } },
      scheduleCoalescedRender
    )
  ) {
    return "";
  }
  return `<button type="button" class="wx-hdr-btn team-open" data-team-web="${escapeHtml(key.uuid)}" data-provider-id="${escapeHtml(key.providerId)}">${tHtml("组队")}</button>`;
}

async function openTeam(draft: TeamDraft): Promise<void> {
  draft.loading = draft.materials.some(({ file }) => Boolean(file.document && !file.dataBase64 && !file.documentError));
  await setModal({ kind: "team", draft });
  if (modal.kind !== "team" || modal.draft !== draft) return;
  await prepareTeamDocuments(draft, () => {
    if (modal.kind === "team" && modal.draft === draft) rerenderPreservingScroll();
  });
}

function renderModal(state: ManagerSnapshot, provider: ProviderInfo): string {
  if (modal.kind === "none") return "";
  if (modal.kind === "muse-network") return renderMuseNetwork(state, modal, modalOverlayClass());
  if (modal.kind === "team") {
    const origin = modal.draft.origin;
    const webTasks = origin.kind === "web" ? localTaskHtml(state, origin, scheduleCoalescedRender) : "";
    return renderTeamDialog(modal.draft, modalOverlayClass(), webTasks);
  }
  if (modal.kind === "update") {
    return renderUpdateModal();
  }
  if (modal.kind === "sync") {
    if (!loadedSyncModal) {
      return renderLazyModalPlaceholder("sync", async () => {
        loadedSyncModal = await import("./views/syncModal");
        if (modal.kind === "sync") render();
      });
    }
    return loadedSyncModal.renderSyncModalHtml(state, modal, modalOverlayClass());
  }
  if (modal.kind === "settings") {
    if (!loadedSettingsModal) {
      return renderLazyModalPlaceholder("settings", async () => {
        loadedSettingsModal = await import("./views/settingsModal");
        if (modal.kind === "settings") render();
      });
    }
    const settingsSnapshotModal = modal;
    const rawSettingsHtml = loadedSettingsModal.renderSettingsModalHtml(state, settingsSnapshotModal, modalOverlayClass(), {
      uiZoomMin: UI_ZOOM_MIN,
      uiZoomMax: UI_ZOOM_MAX,
      uiZoomStep: UI_ZOOM_STEP,
      uiZoomPresets: UI_ZOOM_PRESETS,
      keepAliveNowBusy,
      keepAliveNowFeedback,
      renderImCard: () => renderImChannelsSettingsCard(settingsSnapshotModal, state),
      autoQuotaRelayEnabled: settingsAutoQuotaRelayDraft,
      quickAskShortcut: settingsQuickAskShortcutDraft,
      floatingBallEnabled: settingsFloatingBallDraft,
      mcpPendingApprovalsCount,
      museApprovalMode: settingsMuseApprovalModeDraft,
    });
    const maskEmailRowHtml = `
        <label class="setting-row" for="modal-mask-email-checkbox">
          <span class="setting-label">${tHtml("邮箱脱敏显示")}</span>
          <input id="modal-mask-email-checkbox" class="setting-checkbox" type="checkbox" ${settingsMaskAccountEmailDraft ? "checked" : ""} ${settingsSnapshotModal.saving ? "disabled" : ""} />
        </label>`;
    let patchedSettingsHtml = rawSettingsHtml.replace(
      /(<label class="setting-row" for="modal-language-select">[\s\S]*?<\/label>)/,
      `$1${maskEmailRowHtml}`
    );
    if (!isMobilePlatform(state.platform) && desktopMemorySummary) {
      const memBarHtml = `
        <div class="wx-memory-summary-bar">
          <span class="wx-memory-summary-text">${escapeHtml(
            t(
              "热网页 {0} · 可释放 {1} · 常驻 {2} · 代理监听 {3}",
              desktopMemorySummary.warmViewCount,
              desktopMemorySummary.idleReleasableCount,
              desktopMemorySummary.keepReadyCount,
              desktopMemorySummary.activeSidecarListeners
            )
          )}</span>
          <button id="desktop-memory-release-btn" class="mini-btn" type="button" ${desktopMemoryReleasing || desktopMemorySummary.idleReleasableCount === 0 ? "disabled" : ""}>${desktopMemoryReleasing ? tHtml("释放中…") : tHtml("释放闲置网页")}</button>
        </div>`;
      patchedSettingsHtml = patchedSettingsHtml.replace(
        `<div class="settings-group-title">${tHtml("内存与保活调度")}</div>`,
        `<div class="settings-group-title">${tHtml("内存与保活调度")}</div>${memBarHtml}`
      );
    }
    return patchedSettingsHtml;
  }
  if (modal.kind === "add" || modal.kind === "rename") {
    if (!loadedExtraModals) {
      const mKind = modal.kind;
      return renderLazyModalPlaceholder(mKind, async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === mKind) render();
      });
    }
    const rawModalHtml = loadedExtraModals.renderAddRenameModalHtml(
      state,
      modal,
      provider,
      modalOverlayClass(),
      poolsNodeLatencyMap
    );
    if (modal.kind !== "rename") return rawModalHtml;
    const renameModal = modal;
    const renameAcc =
      state.accounts.find(
        (a) => a.providerId === renameModal.account.providerId && a.uuid === renameModal.account.uuid
      ) ?? renameModal.account;
    const saving = Boolean(modal.saving);
    const emailHint = renameAcc.accountEmail?.trim()
      ? renameAcc.accountEmailManual
        ? t("手动填写")
        : t("自动识别")
      : t("留空则自动识别");
    const extraFieldsHtml = `
          <div class="wx-modal-remark-section">
            <label class="modal-desc" for="modal-remark-input">${tHtml("备注标签")}</label>
            <div class="wx-remark-presets">
              ${ACCOUNT_REMARK_PRESETS.map((preset) => {
                const lbl = t(preset);
                const active = renameRemarkDraft.trim() === preset || renameRemarkDraft.trim() === lbl;
                return `<button type="button" class="wx-remark-chip ${active ? "active" : ""}" data-modal-remark-preset="${escapeHtml(lbl)}" ${saving ? "disabled" : ""}>${escapeHtml(lbl)}</button>`;
              }).join("")}
            </div>
            <input id="modal-remark-input" class="modal-input" maxlength="32" placeholder="${tHtml("输入自定义备注（最多 32 字）")}" value="${escapeHtml(renameRemarkDraft)}" ${saving ? "disabled" : ""} />
            <div class="wx-modal-field-head">
              <label class="modal-desc" for="modal-email-input">${tHtml("登录邮箱 / 账号标识")}</label>
              <span class="wx-drawer-email-src">${escapeHtml(emailHint)}</span>
            </div>
            <input id="modal-email-input" class="modal-input" maxlength="120" placeholder="${tHtml("输入登录邮箱或账号标识（留空恢复自动识别）")}" value="${escapeHtml(renameAccountEmailDraft)}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
          </div>`;
    return rawModalHtml.replace(
      /(<input id="modal-alias-input"[^>]*\/>)/,
      `$1${extraFieldsHtml}`
    );
  }
  if (modal.kind === "group") {
    if (!loadedGroupModals) {
      return renderLazyModalPlaceholder("group", async () => {
        loadedGroupModals = await import("./views/groupModals");
        if (modal.kind === "group") render();
      });
    }
    return loadedGroupModals.renderGroupModalHtml(state, modal, modalOverlayClass(), {
      serverIds: groupMcpServerIdsDraft,
      allowedTools: parseCsvList(groupMcpAllowedToolsDraft),
    });
  }
  if (modal.kind === "group-knowledge") {
    if (!loadedGroupModals) {
      return renderLazyModalPlaceholder("group-knowledge", async () => {
        loadedGroupModals = await import("./views/groupModals");
        if (modal.kind === "group-knowledge") render();
      });
    }
    return loadedGroupModals.renderGroupKnowledgeModalHtml(state, modal, modalOverlayClass());
  }
  if (modal.kind === "external-agents") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("external-agents", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "external-agents") render();
      });
    }
    return loadedExtraModals.renderExternalAgentsModalHtml(state, modal, modalOverlayClass());
  }
  if (modal.kind === "delete-group") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("delete-group", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "delete-group") render();
      });
    }
    return loadedExtraModals.renderDeleteGroupModalHtml(modal, modalOverlayClass());
  }
  if (modal.kind === "proxy-pool") {
    if (!loadedProxyPoolModal) {
      return renderLazyModalPlaceholder("proxy-pool", async () => {
        loadedProxyPoolModal = await import("./views/proxyPoolModal");
        if (modal.kind === "proxy-pool") render();
      });
    }
    return loadedProxyPoolModal.renderProxyPoolModalHtml(state, modal, modalOverlayClass(), {
      resolvePoolNodeDisplayName,
    });
  }
  if (modal.kind === "custom-provider") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("custom-provider", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "custom-provider") render();
      });
    }
    return loadedExtraModals.renderCustomProviderModalHtml(state, modal, modalOverlayClass());
  }
  if (modal.kind === "prompt-templates") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("prompt-templates", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "prompt-templates") render();
      });
    }
    return loadedExtraModals.renderPromptTemplatesModalHtml(state, modal, modalOverlayClass(), {
      tagsDraft: tplTagsDraft,
      personaDraft: tplPersonaDraft,
      tagFilter: tplTagFilter,
    });
  }
  if (modal.kind === "notes-mobile") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("notes-mobile", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "notes-mobile") render();
      });
    }
    return loadedExtraModals.renderNotesMobileModalHtml(state, modal, modalOverlayClass());
  }
  if (modal.kind === "note-editor") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("note-editor", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "note-editor") render();
      });
    }
    const noteModal = modal;
    const rawNoteHtml = loadedExtraModals.renderNoteEditorModalHtml(state, noteModal, viewMode, modalOverlayClass());
    if (!noteModal.noteId) return rawNoteHtml;
    const extraExportBtns = `<button class="mini-btn" data-note-export-fmt="pdf" data-note-export-id="${escapeHtml(noteModal.noteId)}" type="button">${tHtml("PDF")}</button><button class="mini-btn" data-note-export-fmt="png" data-note-export-id="${escapeHtml(noteModal.noteId)}" type="button">${tHtml("长图")}</button>`;
    return rawNoteHtml.replace(
      /(<button id="note-export-md-btn"[^>]*>[\s\S]*?<\/button>)/,
      `$1${extraExportBtns}`
    );
  }
  if (modal.kind === "note-picker") {
    if (!loadedExtraModals) {
      return renderLazyModalPlaceholder("note-picker", async () => {
        loadedExtraModals = await import("./views/extraModals");
        if (modal.kind === "note-picker") render();
      });
    }
    return loadedExtraModals.renderNotePickerModalHtml(state, modal, modalOverlayClass());
  }
  if (modal.kind === "dashboard") {
    if (!loadedDashboardModal) {
      return renderLazyModalPlaceholder("dashboard", async () => {
        loadedDashboardModal = await import("./views/dashboardModal");
        if (modal.kind === "dashboard") render();
      });
    }
    return loadedDashboardModal.renderDashboardModalHtml(
      state,
      modal,
      modalOverlayClass(),
      desktopMemorySummary,
      desktopMemoryReleasing
    );
  }
  if (modal.kind === "cue-auth") {
    const cueModal = modal;
    const modalPid = cueModal.providerId ?? "cue";
    const fullscreenOverlay = isMobilePlatform(state.platform)
      ? "direct-fullscreen-overlay"
      : "";
    if (modalPid === "api" || modalPid === "cli") {
      const ext = (state.externalAgents ?? []).find((e) => e.id === cueModal.uuid);
      if (!ext) return "";
      return `
        <div class="${modalOverlayClass()} ${fullscreenOverlay}" role="dialog" aria-modal="true">
          ${renderExternalDirectStageCard(state, ext, true)}
        </div>
      `;
    }
    const acc = state.accounts.find(
      (a) => a.providerId === modalPid && a.uuid === cueModal.uuid
    );
    if (!acc) return "";
    const accProvider = state.providers.find((p) => p.id === acc.providerId) ?? provider;
    const directOverlay =
      acc.authState === "authenticated" ? fullscreenOverlay : "";
    return `
      <div class="${modalOverlayClass()} ${directOverlay}" role="dialog" aria-modal="true">
        ${renderNativeDirectStageCard(state, accProvider, acc, true)}
      </div>
    `;
  }
  if (modal.kind === "command-palette") {
    return renderCommandPaletteModal(state, modal);
  }
  if (modal.kind === "media-preview") {
    const mp = modal;
    const mobile = isMobilePlatform(state.platform);
    const saveToAlbum = mobile && (mp.mediaKind === "image" || mp.mediaKind === "video");
    const readyUrl = mp.loadedBlobUrl || (mp.localPath ? mediaObjectUrlCache.get(mp.localPath) : "") || mp.url;
    const isPdf =
      (mp.mimeType || "").toLowerCase().includes("pdf") ||
      mp.name.toLowerCase().endsWith(".pdf");
    const previewText = mp.loadedText ?? mp.textPreview ?? "";
    let bodyHtml = "";
    if (isPdf) {
      if (mp.pdfPages && mp.pdfPages.length > 0) {
        const total = mp.pdfPageCount ?? mp.pdfPages.length;
        const pageImgs = mp.pdfPages
          .map(
            (pageUrl, idx) => `
              <div class="media-preview-pdf-page">
                <img class="media-preview-pdf-page-img" src="${escapeHtml(pageUrl)}" alt="${escapeHtml(mp.name)} #${idx + 1}" />
                <div class="media-preview-pdf-page-num">${idx + 1} / ${total}</div>
              </div>
            `
          )
          .join("");
        const truncHint =
          total > mp.pdfPages.length
            ? `<div class="modal-hint">${tHtml(mobile ? "已预览前 {0} 页（共 {1} 页）。" : "已渲染前 {0} 页（共 {1} 页），完整内容请保存到下载后查看。", mp.pdfPages.length, total)}</div>`
            : "";
        bodyHtml = `<div class="media-preview-pdf-list">${pageImgs}${truncHint}</div>`;
      } else if (mp.loading) {
        bodyHtml = `<div class="modal-hint">${tHtml("正在渲染 PDF 预览…")}</div>`;
      } else if (mp.error) {
        bodyHtml = `<div class="update-error-box" role="alert">${escapeHtml(tBackend(mp.error))}</div>`;
      } else if (previewText) {
        bodyHtml = `<pre class="media-preview-text">${escapeHtml(previewText)}</pre>`;
      } else {
        bodyHtml = `<div class="modal-hint">${tHtml(mobile ? "无法加载 PDF 预览。" : "无法加载 PDF 预览，可保存到下载目录打开。")}</div>`;
      }
    } else if (mp.loading && !previewText && !readyUrl) {
      bodyHtml = `<div class="modal-hint">${tHtml("正在加载预览内容…")}</div>`;
    } else if (mp.error && !previewText) {
      bodyHtml = `<div class="update-error-box" role="alert">${escapeHtml(tBackend(mp.error))}</div>`;
    } else if (mp.mediaKind === "image") {
      bodyHtml = `<img class="media-preview-img" src="${escapeHtml(readyUrl)}" alt="${escapeHtml(mp.name)}" />`;
    } else if (mp.mediaKind === "video") {
      bodyHtml = `<video class="media-preview-video" src="${escapeHtml(readyUrl)}" controls playsinline autoplay></video>`;
    } else if (previewText) {
      bodyHtml = `<pre class="media-preview-text">${escapeHtml(previewText)}</pre>`;
    } else {
      bodyHtml = `<div class="modal-hint">${tHtml(mobile ? "当前格式暂不支持内置全文预览。" : "当前格式暂不支持内置全文预览，可保存到下载目录打开。")}</div>`;
    }
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card media-preview-modal-card">
          <div class="modal-title">${escapeHtml(mp.name)}</div>
          ${(mp.previewWarnings ?? []).map(warning => `<div class="modal-hint">${escapeHtml(warning)}</div>`).join("")}
          <div class="media-preview-stage">${bodyHtml}</div>
          <div class="modal-footer">
            ${previewText ? `<button id="media-preview-copy-btn" class="btn" type="button">${tHtml("复制全文")}</button>` : ""}
            ${mp.localPath && (!mobile || saveToAlbum) ? `<button class="btn primary" data-media-save-cache="${escapeHtml(mp.localPath)}" data-media-save-name="${escapeHtml(mp.name)}" data-media-kind="${escapeHtml(mp.mediaKind)}" type="button">${tHtml(saveToAlbum ? "保存到相册" : "保存到下载")}</button>` : ""}
            ${!mp.localPath && isSafeExternalHttpUrl(mp.url) ? `<a class="btn primary" href="${escapeHtml(mp.url)}" target="_blank" rel="noopener noreferrer">${tHtml("打开原链接")}</a>` : ""}
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "bb-proxy") {
    const bbModal = modal;
    const curMode = (state.settings.builtinBrowserProxyMode || "system").trim();
    const pools = state.proxyPools ?? [];
    const customDraft =
      curMode !== "system" && curMode !== "active_account" && !curMode.startsWith("pool:")
        ? curMode
        : "";
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${tHtml("内置浏览器独立代理")}</div>
          <div class="modal-desc">${tHtml("为右侧内置浏览器单独指定代理线路，不影响左侧账号隔离。")}</div>
          ${
            state.platform === "windows"
              ? `<div class="modal-hint">${tHtml("Windows 提示：受 WebView2 内核限制，切换代理将自动重载当前标签页并恢复滚动位置；如有未提交的网页表单请先保存。")}</div>`
              : ""
          }
          <div class="bb-proxy-opt-list">
            <button class="bb-proxy-opt-card ${curMode === "system" ? "active" : ""}" data-bb-proxy-mode="system" type="button" ${bbModal.saving ? "disabled" : ""}>
              <div>
                <div class="bb-proxy-opt-title">${tHtml("跟随系统代理")}</div>
                <div class="bb-proxy-opt-sub">${tHtml("直接沿用操作系统网络环境")}</div>
              </div>
              <span>${curMode === "system" ? "✓" : ""}</span>
            </button>
            <button class="bb-proxy-opt-card ${curMode === "active_account" ? "active" : ""}" data-bb-proxy-mode="active_account" type="button" ${bbModal.saving ? "disabled" : ""}>
              <div>
                <div class="bb-proxy-opt-title">${tHtml("跟随当前左侧 AI 账号代理")}</div>
                <div class="bb-proxy-opt-sub">${tHtml("切换左侧 AI 账号时自动同步其代理池或独立代理")}</div>
              </div>
              <span>${curMode === "active_account" ? "✓" : ""}</span>
            </button>
            ${pools
              .map((pool) => {
                const modeVal = `pool:${pool.id}`;
                const subCount = pool.subscriptionNodes?.length ?? 0;
                const nodeCount = subCount > 0 ? subCount : pool.proxies.length;
                const activeNode = pool.subscriptionNodes?.[0]?.name || pool.proxies[0] || "";
                return `
                  <button class="bb-proxy-opt-card ${curMode === modeVal ? "active" : ""}" data-bb-proxy-mode="${escapeHtml(modeVal)}" type="button" ${bbModal.saving ? "disabled" : ""}>
                    <div>
                      <div class="bb-proxy-opt-title">${tHtml("代理池：{0}", escapeHtml(pool.name))}</div>
                      <div class="bb-proxy-opt-sub">${activeNode ? escapeHtml(activeNode) : tHtml("共 {0} 个节点", nodeCount)}</div>
                    </div>
                    <span>${curMode === modeVal ? "✓" : ""}</span>
                  </button>
                `;
              })
              .join("")}
          </div>
          <div class="modal-row" style="margin-top:10px;display:flex;gap:6px;align-items:center">
            <input id="bb-proxy-custom-input" class="modal-input" type="text" placeholder="http://127.0.0.1:7897 / socks5://127.0.0.1:7897" value="${escapeHtml(customDraft)}" ${bbModal.saving ? "disabled" : ""} />
            <button id="bb-proxy-custom-save-btn" class="btn primary" type="button" ${bbModal.saving ? "disabled" : ""}>${bbModal.saving ? tHtml("应用中...") : tHtml("使用自定义")}</button>
          </div>
          ${bbModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(bbModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${bbModal.saving ? "disabled" : ""}>${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "bb-share-group") {
    const bbModal = modal;
    const groups = state.groupChats ?? [];
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${tHtml("分享网页到 AI 群聊")}</div>
          <div class="modal-desc">${tHtml("将当前右侧网页标题、链接与正文摘录发送给指定群聊，让多模型并行或接力分析。")}</div>
          ${
            groups.length === 0
              ? `<div class="modal-hint" style="margin-top:10px">${tHtml("暂无群聊，请先在左侧「群聊」栏新建一个多模型群组。")}</div>`
              : `<div class="bb-proxy-opt-list">
                  ${groups
                    .map(
                      (g) => `
                      <button class="bb-proxy-opt-card" data-bb-share-gid="${escapeHtml(g.id)}" type="button" ${bbModal.saving ? "disabled" : ""}>
                        <div>
                          <div class="bb-proxy-opt-title">${escapeHtml(g.name)}</div>
                          <div class="bb-proxy-opt-sub">${tHtml("{0} 位成员", g.members.length)}</div>
                        </div>
                        <span>${bbModal.saving ? tHtml("发送中...") : tHtml("发送 →")}</span>
                      </button>
                    `
                    )
                    .join("")}
                </div>`
          }
          ${bbModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(bbModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${bbModal.saving ? "disabled" : ""}>${tHtml("取消")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "bb-monitor") {
    const bbModal = modal;
    const presets = [5, 15, 30, 60];
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${tHtml("添加网页定时巡检")}</div>
          <div class="modal-desc">${tHtml("后台按间隔抓取网页正文指纹，检测到内容更新时立即发出桌面提醒（可在总览看板 → 定时任务中管理）。")}</div>
          <label class="modal-field-label" for="bb-monitor-title-input">${tHtml("巡检名称")}</label>
          <input id="bb-monitor-title-input" class="modal-input" type="text" maxlength="60" value="${escapeHtml(bbModal.title)}" ${bbModal.saving ? "disabled" : ""} />
          <label class="modal-field-label" for="bb-monitor-url-input">${tHtml("监控网址")}</label>
          <input id="bb-monitor-url-input" class="modal-input" type="text" value="${escapeHtml(bbModal.url)}" ${bbModal.saving ? "disabled" : ""} />
          <label class="modal-field-label" for="bb-monitor-interval-input">${tHtml("巡检间隔（分钟）")}</label>
          <div class="dash-filter-group" style="margin-bottom:6px">
            ${presets
              .map(
                (m) =>
                  `<button class="wx-tool-chip ${bbModal.everyMins === m ? "active" : ""}" data-bb-monitor-preset="${m}" type="button" ${bbModal.saving ? "disabled" : ""}>${tHtml("{0} 分钟", m)}</button>`
              )
              .join("")}
          </div>
          <input id="bb-monitor-interval-input" class="modal-input" type="number" min="1" max="10080" value="${bbModal.everyMins}" ${bbModal.saving ? "disabled" : ""} />
          <label class="modal-field-label" for="bb-monitor-condition-input">${tHtml("AI 语义过滤条件（可选）")}</label>
          <input id="bb-monitor-condition-input" class="modal-input" type="text" maxlength="240" placeholder="${tHtml("如：仅当价格低于 3000 或发布重大更新时提醒（留空则有变动即提醒）")}" value="${escapeHtml(bbModal.monitorCondition)}" ${bbModal.saving ? "disabled" : ""} />
          <label class="sync-relay-toggle" style="margin-top:8px">
            <input id="bb-monitor-im-chk" type="checkbox" ${bbModal.notifyIm ? "checked" : ""} ${bbModal.saving ? "disabled" : ""} />
            <span>${tHtml("发现更新时同步推送到已启用微信 / QQ 机器人渠道")}</span>
          </label>
          ${bbModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(bbModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${bbModal.saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="bb-monitor-save-btn" class="btn primary" type="button" ${bbModal.saving ? "disabled" : ""}>${bbModal.saving ? tHtml("创建中...") : tHtml("开启巡检")}</button>
          </div>
        </div>
      </div>
    `;
  }
  return `
    <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
      <div class="modal-card">
        <div class="modal-title">${tHtml("移除「{0}」", escapeHtml(modal.account.alias))}</div>
        <div class="modal-desc">${tHtml("将关闭该视图并彻底清除本机独立浏览资料（Cookie 与存储）。云端账号及历史对话仍由官方保留。")}</div>
        <div class="modal-footer">
          <button id="modal-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
          <button id="modal-confirm-btn" class="btn danger" type="button">${tHtml("确认移除")}</button>
        </div>
      </div>
    </div>
  `;
}

function renderAccountRowHtml(
  state: ManagerSnapshot,
  acc: AccountRecord,
  idx: number,
  totalCount: number,
  isMobile: boolean,
  canReorder: boolean,
  supportsProxy: boolean,
  supportsCookieCopy: boolean
): string {
  const switchingKey = effectiveSwitchingKey(state);
  const switching = isSameKey(switchingKey, acc);
  const active = !switching && isSameKey(state.activeAccount, acc);
  const avatarText = computeAvatarText(acc);
  const pendingIdentity = acc.autoAlias && !(acc.providerId === "muse" && acc.agentName);
  const isLoggedOut = acc.authState === "logged_out";
  const pageError = isLoggedOut ? null : findAccountPageError(state, acc);
  const hasPageError = Boolean(pageError);
  const hasDetail = !isLoggedOut && !hasPageError && Boolean(acc.quotaDetail);
  const cookieInfo = isLoggedOut || hasPageError ? null : formatCookieExpiry(acc);

  const quotaState =
    isLoggedOut || hasPageError
      ? { status: "normal" as QuotaStatus, label: "", extraDepleted: false }
      : resolveQuotaState(acc);
  const {
    status: alertStatus,
    label: alertLabel,
  } = quotaState;

  const isMac = navigator.userAgent.includes("Mac");
  const shortcutHint =
    !isMobile && idx < 9
      ? `<span class="shortcut-pill" title="${tHtml("快捷切号")}">${isMac ? "⌘" : "^"}${idx + 1}</span>`
      : "";
  const boundPool = acc.proxyPoolId
    ? (state.proxyPools ?? []).find((p) => p.id === acc.proxyPoolId)
    : undefined;
  const hasConfiguredProxy = Boolean(boundPool || acc.proxyUrl);
  const health = proxyHealthMap.get(proxyHealthKey(acc.providerId, acc.uuid));
  let proxyBadgeHtml = "";
  if (supportsProxy) {
    const safeProxy = sanitizeProxyDisplay(acc.proxyUrl);
    if (!hasConfiguredProxy) {
      proxyBadgeHtml = `<span class="proxy-status-icon is-system" title="${tHtml("未配置独立代理（使用系统网络）")}">${ICON_PROXY_STATUS}</span>`;
    } else if (!health) {
      const label = boundPool ? t("代理池「{0}」检测中…", boundPool.name) : t("独立代理检测中… ({0})", safeProxy);
      proxyBadgeHtml = `<span class="proxy-status-icon is-pending" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    } else if (health.targetBlocked) {
      const label = boundPool ? health.message : t("代理已连通，目标站受限 · {0}", safeProxy);
      proxyBadgeHtml = `<span class="proxy-status-icon is-warn" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    } else if (health.ok) {
      const msText = typeof health.latencyMs === "number" ? `${health.latencyMs}ms` : t("已连通");
      const label = boundPool
        ? `${health.message}`
        : t("代理正常 · {0} ({1})", msText, safeProxy);
      proxyBadgeHtml = `<span class="proxy-status-icon is-ok" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    } else {
      const label = boundPool ? health.message : t("代理异常 · {0} ({1})", health.message, safeProxy);
      proxyBadgeHtml = `<span class="proxy-status-icon is-err" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    }
  }
  const shortTimezone = acc.timezone ? (acc.timezone.split("/").pop() ?? acc.timezone) : "";
  const timezoneBadgeHtml = acc.timezone
    ? `<span class="proxy-pill tz-pill" title="${tHtml("时区：{0}", escapeHtml(acc.timezone))}">${escapeHtml(shortTimezone)}</span>`
    : "";
  const alertBadgeHtml = switching
    ? `<span class="loading-status-badge">${tHtml("加载中…")}</span>`
    : isLoggedOut
      ? `<span class="auth-status-badge">${tHtml("未登录")}</span>`
      : hasPageError
        ? `<span class="auth-status-badge error">${tHtml("状态异常")}</span>`
        : alertStatus !== "normal"
          ? `<span class="quota-warning-badge ${alertStatus}">${alertLabel}</span>`
          : "";

  let compactSubHtml = "";
  if (switching && !hasDetail && !hasPageError) {
    compactSubHtml = `<div class="account-sub loading-text"><span class="quota-label-text">${tHtml("正在加载…")}</span></div>`;
  } else if (isLoggedOut) {
    const loginHint = active
      ? isMobile
        ? t("登录已失效，点击进入重新登录")
        : t("登录已失效，请在右侧重新登录")
      : acc.autoAlias
        ? t("尚未登录，点击前往登录")
        : t("登录已失效，点击重新登录");
    compactSubHtml = `<div class="account-sub auth-logged-out"><span class="auth-dot-inline"></span><span class="quota-label-text">${loginHint}</span></div>`;
  } else if (hasPageError) {
    compactSubHtml = `<div class="account-sub auth-page-error"><span class="auth-dot-inline error"></span><span class="quota-label-text">${escapeHtml(tBackend(pageError!))}</span><button class="inline-relogin-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-relogin-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("清理重登")}</button></div>`;
  } else if (!hasDetail) {
    const fallbackLabel = pendingIdentity
      ? t("登录后自动同步额度")
      : t("正在同步额度明细…");
    const quotaLabel = acc.quotaText ? tBackend(acc.quotaText) : fallbackLabel;
    const isEmpty =
      acc.quotaPercent === 0 || Boolean(acc.quotaText?.includes("用尽"));
    const isLow =
      !isEmpty &&
      ((typeof acc.quotaPercent === "number" && acc.quotaPercent <= 20) ||
        Boolean(acc.quotaText?.includes("偏低")));
    const subClass = isEmpty
      ? "account-sub quota-empty"
      : isLow
        ? "account-sub quota-low"
        : "account-sub";
    const barHtml =
      typeof acc.quotaPercent === "number"
        ? `<span class="mini-quota-track"><span class="mini-quota-fill ${isEmpty ? "empty" : isLow ? "low" : ""}" style="width:${Math.max(0, Math.min(100, acc.quotaPercent))}%"></span></span>`
        : "";
    compactSubHtml = `<div class="${subClass}">${barHtml}<span class="quota-label-text">${escapeHtml(quotaLabel)}</span></div>`;
  }

  const rowClass = [
    "account-row",
    hasDetail ? "has-detail" : "",
    active ? "active" : "",
    switching ? "switching" : "",
    isLoggedOut ? "logged-out" : "",
    hasPageError ? "has-page-error" : "",
    alertStatus !== "normal" ? `alert-${alertStatus}` : "",
  ]
    .filter(Boolean)
    .join(" ");

  const avatarClass = [
    "avatar",
    pendingIdentity ? "pending-identity" : acc.providerId,
  ].join(" ");

  const resolvedAvatarUrl = resolveAccountAvatarUrl(acc);
  const avatarNodeHtml = resolvedAvatarUrl
    ? `<div class="avatar has-photo"><img src="${escapeHtml(resolvedAvatarUrl)}" class="avatar-photo" alt="" draggable="false" /></div>`
    : `<div class="${avatarClass}">${escapeHtml(avatarText)}</div>`;

  const showManualAliasHint =
    !isLoggedOut &&
    !hasPageError &&
    acc.authState === "authenticated" &&
    acc.autoAlias &&
    acc.alias === "已登录账号";

  return `
    <div class="${rowClass}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}" ${!isMobile && canReorder ? `draggable="true"` : ""}>
      <div class="account-header">
        <div class="avatar-wrap">
          ${avatarNodeHtml}
          ${switching ? `<span class="avatar-spinner"></span>` : ""}
          ${active ? `<span class="status-dot ${isLoggedOut ? "offline" : hasPageError ? "error" : ""}"></span>` : ""}
        </div>
        <div class="account-meta">
          <div class="account-alias-row">
            <span class="account-alias" title="${escapeHtml(sidebarAccountName(acc))}">${escapeHtml(sidebarAccountName(acc))}</span>
            ${acc.remark?.trim() ? `<span class="wx-remark-badge" title="${escapeHtml(acc.remark)}">${escapeHtml(acc.remark)}</span>` : ""}
            ${proxyBadgeHtml}
            ${(() => {
              const kr = resolveAccountKeepReadyBadge(state, acc);
              return kr ? `<span class="${kr.className}" title="${escapeHtml(kr.title)}">${escapeHtml(kr.label)}</span>` : "";
            })()}
            ${(acc.providerId === "hark" || acc.providerId === "muse" || acc.providerId === "dot") && acc.lightweightChat ? `<span class="proxy-badge lightweight-pill" title="${tHtml("已开启原生轻量单聊")}">${tHtml("轻量")}</span>` : ""}
            ${shortcutHint}
            ${timezoneBadgeHtml}
            ${alertBadgeHtml}
          </div>
          ${showManualAliasHint ? `<div class="alias-manual-hint"><span>${tHtml("未获取到邮箱")}</span><button class="inline-rename-link" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("手动改名")}</button></div>` : ""}
          ${compactSubHtml}
          ${!hasDetail && !isLoggedOut && !hasPageError && !switching && cookieInfo ? `<div class="cookie-expiry-line inline ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.shortText)}</span></div>` : ""}
        </div>
        <div class="row-ops">
          ${canReorder ? `
            <div class="reorder-stack">
              <button class="reorder-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-move-uuid="${escapeHtml(acc.uuid)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${idx === 0 ? "disabled" : ""}>▲</button>
              <button class="reorder-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-move-uuid="${escapeHtml(acc.uuid)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${idx === totalCount - 1 ? "disabled" : ""}>▼</button>
            </div>
          ` : ""}
          ${isMobile ? (() => {
            const pinId = `acc:${acc.providerId}:${acc.uuid}`;
            const pinned = desktopPinnedIds.has(pinId);
            return `<button class="action-icon-btn mobile-pin-btn ${pinned ? "active" : ""}" data-desktop-pin-id="${escapeHtml(pinId)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" aria-label="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${ICON_PIN}</button>`;
          })() : ""}
          ${!isMobile ? `
            <button class="action-icon-btn ${switching ? "spinning" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-reload-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("强制刷新页面")}" type="button" ${switching ? "disabled" : ""}>${ICON_REFRESH}</button>
          ` : ""}
          ${(acc.providerId === "hark" || acc.providerId === "muse") && (acc.authState === "authenticated" || acc.lightweightChat) ? `
            <button class="action-icon-btn lightweight-toggle-btn ${acc.lightweightChat ? "active" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-toggle-lightweight-uuid="${escapeHtml(acc.uuid)}" data-lightweight-enabled="${acc.lightweightChat ? "1" : "0"}" title="${acc.lightweightChat ? t("当前为原生轻量单聊，点击切回网页端") : t("开启原生轻量单聊（省内存防遮挡）")}" aria-label="${tHtml("切换原生轻量单聊")}" type="button">${ICON_BOLT}</button>
          ` : ""}
          ${supportsCookieCopy ? `
            <button class="action-icon-btn copy-cookie-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-copy-cookie-uuid="${escapeHtml(acc.uuid)}" data-copy-label="${tHtml("复制 Cookie")}" aria-label="${tHtml("复制 Cookie")}" type="button">
              <span class="copy-cookie-icon" aria-hidden="true"></span>
            </button>
          ` : ""}
          <button class="action-icon-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("账号设置")}" type="button">${ICON_EDIT}</button>
          <button class="action-icon-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("从本机移除")}" type="button">${ICON_TRASH}</button>
        </div>
      </div>
      ${!isLoggedOut && !hasPageError && acc.quotaDetail ? renderQuotaDetailPanel(acc.quotaDetail, quotaState) : ""}
      ${!isLoggedOut && !hasPageError ? renderQuotaTime(acc) : ""}
      ${renderRouteVerification(state, acc)}
      ${hasDetail && cookieInfo ? `<div class="cookie-expiry-line ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.shortText)}</span></div>` : ""}
    </div>
  `;
}

function renderConflictsHtml(state: ManagerSnapshot): string {
  return state.conflicts
    .map(
      (c) => `
      <div class="conflict-box">
        <div>${tHtml("检测到 UUID 归属冲突（{0}…），请选择保留归属服务：", escapeHtml(c.uuid.slice(0, 8)))}</div>
        <div class="conflict-actions">
          ${c.providers
            .map(
              (pid) =>
                `<button class="mini-btn" data-resolve-uuid="${escapeHtml(c.uuid)}" data-resolve-provider="${escapeHtml(pid)}" type="button">${tHtml("归属 {0}", escapeHtml(pid.toUpperCase()))}</button>`
            )
            .join("")}
        </div>
      </div>
    `
    )
    .join("");
}

function renderMobileQuickMenu(state: ManagerSnapshot): string {
  if (!mobileQuickMenuOpen) return "";
  const enabledProviders = state.providers.filter((p) => p.enabled);
  return `
    <div id="mobile-quick-backdrop" class="mobile-quick-backdrop"></div>
    <div class="mobile-quick-menu" role="menu">
      ${state.accounts.some(a => a.providerId === "muse") ? `
        <button class="mobile-quick-item" data-muse-network="" type="button">${ICON_GROUP}<span>${tHtml("Muse 共享空间")}</span></button>` : ""}
      <button class="mobile-quick-item" data-quick-action="create-group" type="button">${ICON_GROUP}<span>${tHtml("发起群聊")}</span></button>
      ${enabledProviders
        .map(
          (p) =>
            `<button class="mobile-quick-item" data-quick-add-provider="${escapeHtml(p.id)}" type="button">${renderProviderLogo(p, "mobile-quick-logo")}<span>${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}</span></button>`
        )
        .join("")}
      <button class="mobile-quick-item" data-quick-action="external" type="button">${ICON_USER_PLUS}<span>${tHtml("API / CLI 成员")}</span></button>
      <button class="mobile-quick-item" data-quick-action="sync" type="button">${ICON_SYNC}<span>${tHtml("多端加密同步")}</span></button>
    </div>
  `;
}

function renderMobileListHeader(state: ManagerSnapshot, tab: "messages" | "contacts"): string {
  const messages = tab === "messages";
  const searchId = messages ? "mobile-messages-search" : "mobile-contact-search";
  const query = messages ? mobileMessagesQuery : mobileContactQuery;
  const placeholder = messages ? tHtml("搜索对话、账号或群聊") : tHtml("搜索账号或群聊");
  return `
    <div class="mobile-im-header wx-mob-header">
      <div class="mobile-im-title">
        ${messages ? `<span aria-hidden="true">${renderAppLogoSvg("wx-mob-logo")}</span>${tHtml("AgentMe")}` : tHtml("联系人")}
      </div>
      <div class="mobile-im-header-actions">
        <button id="open-dashboard-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("额度与登录态总览看板")}">${ICON_DASHBOARD}</button>
        <button id="mobile-quick-menu-btn" class="ghost-icon-btn mobile-plus-btn" type="button" aria-label="${tHtml("快捷菜单")}" aria-haspopup="menu" aria-expanded="${mobileQuickMenuOpen}">${ICON_PLUS}</button>
      </div>
      ${renderMobileQuickMenu(state)}
    </div>
    <div class="mobile-search-bar wx-mob-search-bar">
      <span class="mobile-search-icon">${ICON_SEARCH}</span>
      <input id="${searchId}" class="mobile-search-input" type="search" placeholder="${placeholder}" aria-label="${placeholder}" value="${escapeHtml(query)}" />
      ${query ? `<button id="${searchId}-clear" class="mini-link-btn" type="button">${tHtml("清空")}</button>` : ""}
    </div>
  `;
}

function renderMobileMessagesTab(state: ManagerSnapshot): string {
  const conflictsHtml = renderConflictsHtml(state);
  const q = mobileMessagesQuery.trim().toLowerCase();
  const pills = buildChatPlatformFilterPills(state);
  const effectiveFilter = resolveEffectiveChatFilter(pills);
  collectRemarkFilterTags(state);
  const remarkFilter = activeRemarkFilter;
  const providerMap = new Map(state.providers.map((p) => [p.id, p]));
  const directChatMap = new Map(
    (state.cueDirectChats ?? []).map((c) => [`${c.providerId ?? "cue"}:${c.accountUuid}`, c])
  );

  type ImEntry = {
    pinned: boolean;
    sortMs: number;
    rank: number;
    html: string;
  };
  const entries: ImEntry[] = [];

  if (!remarkFilter && (effectiveFilter === "all" || effectiveFilter === "group")) {
    for (const g of state.groupChats) {
    if (q && !g.name.toLowerCase().includes(q)) {
      const memberNames = g.members
        .map((m) => resolveMemberMeta(state, m).alias)
        .filter(Boolean)
        .join(" ");
      if (!memberNames.toLowerCase().includes(q)) continue;
    }
    const active = state.activeGroupId === g.id && viewMode === "groups";
    const { needsAuth: hasNeedsAuth, pending } = getChatActivity(g.messages);
    const lastMsg = g.messages[g.messages.length - 1];
    const lastSenderName = lastMsg ? resolveGroupMessageSenderName(state, lastMsg) : "";
    const preview = lastMsg
      ? lastMsg.status === "needs_auth"
        ? t("[待授权] {0}", lastSenderName)
        : lastMsg.role === "user"
          ? t("我: {0}", lastMsg.content)
          : lastMsg.status === "queued"
            ? t("{0}: 排队等待回复…", lastSenderName)
            : lastMsg.content
              ? `${lastSenderName}: ${lastMsg.content}`
              : lastMsg.media && lastMsg.media.length > 0
                ? t("{0}: [附件 {1}]", lastSenderName, lastMsg.media.length)
                : t("{0} 正在回复…", lastSenderName)
      : t("{0} 位成员 · 点击开始群聊", g.members.length);
    const timeText = lastMsg ? formatShortTime(lastMsg.createdAtMs) : "";
    const unread = getUnreadCount(unreadKeyForGroup(g.id));
    const pinned = desktopPinnedIds.has(`group:${g.id}`);

    entries.push({
      pinned,
      sortMs: lastMsg?.createdAtMs ?? g.createdAtMs,
      rank: lastMsg ? 0 : 1,
      html: `
        <div class="wx-chat-row wx-mob-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-select-group-id="${escapeHtml(g.id)}">
          <div class="wx-chat-avatar wx-group-avatar-wrap">
            ${renderGroupAvatarGrid(state, g)}
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : hasNeedsAuth ? `<span class="wx-presence-dot offline" title="${tHtml("部分成员需重新认证")}"></span>` : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(g.name)}</span>
              ${pinned ? `<span class="wx-mob-pin-badge" title="${tHtml("已置顶")}" aria-label="${tHtml("已置顶")}">${ICON_PIN}</span>` : ""}
              <span class="wx-brand-tag group">${tHtml("群({0})", g.members.length)}</span>
              ${pending ? `<span class="loading-status-badge">${tHtml("回复中")}</span>` : ""}
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview ${hasNeedsAuth ? "warn" : ""}">${escapeHtml(preview)}</span>
            </div>
          </div>
        </div>
      `,
    });
  }
  }

  for (const acc of state.accounts) {
    if (effectiveFilter !== "all" && effectiveFilter !== acc.providerId) continue;
    if (remarkFilter && (acc.remark ?? "").trim() !== remarkFilter) continue;
    const prov = providerMap.get(acc.providerId);
    if (!prov || !prov.enabled) continue;
    if (
      q &&
      !matchesAccountSearch(acc, q, prov) &&
      !(acc.quotaText ?? "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${acc.providerId}:${acc.uuid}`);
    const lastMsg = directChat?.messages[directChat.messages.length - 1];
    const active = viewMode === "provider" && isSameKey(state.activeAccount, acc);
    const switching = isSameKey(effectiveSwitchingKey(state), acc);
    const lightweight = usesNativeDirectStage(acc);
    const presence = resolveAccountPresence(state, acc);
    const quotaState = resolveQuotaState(acc);
    const pageError = findAccountPageError(state, acc);
    const isAlertSub = presence.state === "offline" || presence.state === "limited";
    const sidebarQuota = buildSidebarQuotaSummary(acc, presence, quotaState);
    const orbHtml = renderQuotaOrb(acc, sidebarQuota, "row");
    let preview = "";
    if (presence.state === "offline") {
      preview = pageError ? tBackend(pageError) : t("登录态失效，请重登");
    } else if (lastMsg) {
      preview =
        lastMsg.role === "user"
          ? t("我: {0}", lastMsg.content)
          : lastMsg.content.trim() ||
            (lastMsg.media && lastMsg.media.length > 0
              ? t("[附件 {0}]", lastMsg.media.length)
              : lastMsg.status === "error"
                ? t("[失败] {0}", lastMsg.error ? tBackend(lastMsg.error) : t("发送失败"))
                : t("正在回复…"));
    }
    const providerLabel = localizeProviderShortName(prov);
    const displayName = sidebarAccountName(acc);
    const modeLabel = `${providerLabel} · ${lightweight ? t("⚡ 协议模式") : t("网页隔离")}`;

    const timeText = lastMsg ? formatShortTime(lastMsg.createdAtMs) : "";
    const unread = getUnreadCount(unreadKeyForAccount(acc.providerId, acc.uuid));
    const pinned = desktopPinnedIds.has(`acc:${acc.providerId}:${acc.uuid}`);

    entries.push({
      pinned,
      sortMs: lastMsg?.createdAtMs ?? acc.createdAtMs,
      rank: lastMsg ? 0 : 2,
      html: `
        <div class="wx-chat-row wx-mob-chat-row ${active ? "active" : ""} ${switching ? "switching" : ""} ${pinned ? "pinned" : ""} ${presence.state === "limited" ? "is-limited" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}">
          <div class="wx-chat-avatar ${isAlertSub ? "warn" : ""}">
            ${(() => {
              const av = resolveAccountAvatarUrl(acc);
              return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" draggable="false" />` : `<span>${escapeHtml(computeAvatarText(acc))}</span>`;
            })()}
            <span class="wx-micro-badge">${renderProviderLogo(prov, "wx-micro-logo")}</span>
            ${renderReadinessPip(resolveAccountReadinessPip(state, acc))}
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(displayName)}</span>
              ${pinned ? `<span class="wx-mob-pin-badge" title="${tHtml("已置顶")}" aria-label="${tHtml("已置顶")}">${ICON_PIN}</span>` : ""}
              ${acc.remark?.trim() ? `<span class="wx-remark-badge" title="${escapeHtml(acc.remark)}">${escapeHtml(acc.remark)}</span>` : ""}
              <span class="wx-mode-icon-badge ${lightweight ? "proto" : "web"}" role="img" aria-label="${escapeHtml(modeLabel)}" title="${escapeHtml(modeLabel)}">
                ${lightweight ? ICON_BOLT : ICON_GLOBE}<span>${escapeHtml(providerLabel)}</span>
              </span>
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub wx-mob-account-sub">
              ${!lightweight && acc.authState === "authenticated" ? webTeamButton(state, acc) : ""}
              ${preview ? `<span class="wx-chat-preview ${presence.state === "offline" ? "warn" : ""}">${escapeHtml(preview)}</span>` : ""}
              <span class="wx-mob-caption">${renderMobileQuotaCaption(sidebarQuota, Boolean(preview), lightweight)}</span>
            </div>
            ${renderRouteVerification(state, acc)}
          </div>
          ${orbHtml ? `<div class="wx-chat-orb-col">${orbHtml}</div>` : ""}
          ${presence.state === "offline" ? `<button class="wx-mob-del-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" aria-label="${tHtml("移除该账号")}" type="button">${ICON_TRASH}</button>` : ""}
        </div>
      `,
    });
  }

  for (const ext of state.externalAgents ?? []) {
    if (remarkFilter) break;
    if (effectiveFilter !== "all" && effectiveFilter !== "external") continue;
    const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
    if (
      q &&
      !ext.name.toLowerCase().includes(q) &&
      !(ext.model ?? "").toLowerCase().includes(q) &&
      !(ext.command ?? "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${pid}:${ext.id}`);
    const lastMsg = directChat?.messages[directChat.messages.length - 1];
    const active = viewMode === "provider" && state.activeAccount?.providerId === pid && state.activeAccount.uuid === ext.id;
    const preview = lastMsg
      ? lastMsg.role === "user"
        ? t("我: {0}", lastMsg.content)
        : lastMsg.content.trim() ||
          (lastMsg.status === "error" ? t("[失败] {0}", lastMsg.error ?? t("发送失败")) : t("正在回复…"))
      : ext.kind === "openai_api"
        ? ext.model || ext.baseUrl || "OpenAI API"
        : `${ext.command} ${ext.args.join(" ")}`.trim() || t("本地 CLI");
    const timeText = lastMsg ? formatShortTime(lastMsg.createdAtMs) : "";
    const pinned = desktopPinnedIds.has(`ext:${ext.id}`);

    entries.push({
      pinned,
      sortMs: lastMsg?.createdAtMs ?? ext.createdAtMs,
      rank: lastMsg ? 0 : 3,
      html: `
        <div class="wx-chat-row wx-mob-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-mobile-ext-chat-id="${escapeHtml(ext.id)}">
          <div class="wx-chat-avatar wx-ext-avatar">
            <span>${escapeHtml(Array.from(ext.name.trim())[0] || "A")}</span>
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(ext.name)}</span>
              <span class="wx-brand-tag ext">${ext.kind === "openai_api" ? "API" : "CLI"}</span>
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview">${escapeHtml(preview)}</span>
            </div>
          </div>
        </div>
      `,
    });
  }

  entries.sort((a, b) => {
    if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    if (a.rank !== b.rank) return a.rank - b.rank;
    if (a.rank === 0) return b.sortMs - a.sortMs;
    return 0;
  });

  const mobSearchHits = q
    ? searchAllMessages(state, mobileMessagesQuery).filter((h) =>
        matchesChatFilterForHit(h, effectiveFilter)
      )
    : [];
  let mobGlobalHitsHtml = "";
  if (q.length >= 2) {
    if (!loadedGlobalSearch) {
      void ensureGlobalSearchLoaded().then(() => {
        if (mobileMessagesQuery.trim().length >= 2) rerenderPreservingScroll();
      });
    } else {
      const globalHits = loadedGlobalSearch.searchGlobalWorkspace(state, mobileMessagesQuery, 16);
      if (globalHits.length > 0) {
        mobGlobalHitsHtml = `
          <div class="wx-search-hits-section">
            <div class="wx-search-hits-title">${tHtml("全文消息与笔记 ({0})", globalHits.length)}</div>
            ${loadedGlobalSearch.renderGlobalSearchHitsHtml(globalHits, mobileMessagesQuery)}
          </div>
        `;
      }
    }
  }
  const mobHitsHtml =
    mobGlobalHitsHtml ||
    (mobSearchHits.length > 0
      ? `
        <div class="wx-search-hits-section">
          <div class="wx-search-hits-title">${tHtml("聊天记录 ({0})", mobSearchHits.length)}</div>
          ${mobSearchHits
            .map((h) => {
              const attrs =
                h.kind === "group"
                  ? `data-jump-hit-group="${escapeHtml(h.groupId!)}" data-jump-msg-id="${escapeHtml(h.msgId)}"`
                  : `data-jump-hit-provider="${escapeHtml(h.providerId!)}" data-jump-hit-uuid="${escapeHtml(h.accountUuid!)}" data-jump-hit-topic="${escapeHtml(h.topicId ?? "")}" data-jump-msg-id="${escapeHtml(h.msgId)}"`;
              return `
                <button class="wx-search-hit-row" ${attrs} type="button">
                  <div class="wx-search-hit-top">
                    <span class="wx-search-hit-name">${escapeHtml(h.title)}</span>
                    <span class="wx-brand-tag">${escapeHtml(h.badge)}</span>
                    <span class="wx-chat-time">${escapeHtml(formatShortTime(h.createdAtMs))}</span>
                  </div>
                  <div class="wx-search-hit-snippet">${escapeHtml(h.snippet)}</div>
                </button>
              `;
            })
            .join("")}
        </div>
      `
      : "");

  const bodyHtml =
    entries.length === 0 && mobSearchHits.length === 0 && !mobGlobalHitsHtml
      ? state.accounts.length === 0 && !q && effectiveFilter === "all"
        ? renderQuickStartCardHtml(state, "mobile")
        : effectiveFilter !== "all"
        ? (() => {
            const filterProv = providerMap.get(effectiveFilter);
            return `
        <div class="empty-list">
          <div class="empty-icon-circle">${ICON_GROUP}</div>
          <div>${tHtml("当前分类下暂无匹配会话")}</div>
          <div>${q ? t("尝试切换为全部或更换关键词") : t("点击下方按钮切回全部会话")}</div>
          <div class="im-empty-actions">
            ${filterProv && filterProv.enabled ? `<button class="btn primary" data-quick-add-provider="${escapeHtml(filterProv.id)}" type="button">${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(filterProv)))}</button>` : ""}
            <button class="btn ${filterProv && filterProv.enabled ? "" : "primary"}" data-chat-filter="all" type="button">${tHtml("查看全部会话")}</button>
          </div>
        </div>
      `;
          })()
        : `
        <div class="empty-list">
          <div class="empty-icon-circle">${ICON_GROUP}</div>
          <div>${q ? t("未找到匹配的对话或聊天记录") : t("暂无对话与账号")}</div>
          <div>${q ? t("换个关键词试试") : t("点击右上角 + 新增 AI 账号或发起多账号群聊")}</div>
          <div class="im-empty-actions">
            <button id="mobile-goto-contacts-btn" class="btn" type="button">${tHtml("前往联系人")}</button>
            <button id="create-group-btn" class="btn primary" type="button">${tHtml("+ 发起群聊")}</button>
          </div>
        </div>
      `
      : `<div class="im-chat-list wx-mob-chat-list">${entries.map((e) => e.html).join("")}${mobHitsHtml}</div>`;

  return `
    ${renderMobileListHeader(state, "messages")}
    ${renderChatPlatformFilterBar(pills, "mobile")}
    ${renderRemarkFilterBar(state, "mobile")}
    ${conflictsHtml}
    <div class="mobile-im-scroll">${bodyHtml}</div>
  `;
}

function renderMobileContactsTab(state: ManagerSnapshot): string {
  const conflictsHtml = renderConflictsHtml(state);
  const query = mobileContactQuery.trim().toLowerCase();
  collectRemarkFilterTags(state);
  const remarkFilter = activeRemarkFilter;
  const forceExpand = query.length > 0 || Boolean(remarkFilter);
  const enabledProviders = state.providers.filter((p) => p.enabled);

  const filteredGroups = remarkFilter
    ? []
    : query
      ? state.groupChats.filter((g) => g.name.toLowerCase().includes(query))
      : state.groupChats;
  const groupsCollapsed = !forceExpand && mobileCollapsedGroups.has("groups");
  const groupsHtml = `
    <div class="qq-section">
      <div class="qq-section-head" data-toggle-qq-group="groups">
        <span class="qq-chevron ${groupsCollapsed ? "collapsed" : ""}">▾</span>
        <span class="qq-section-icon">${ICON_GROUP}</span>
        <span class="qq-section-title">${tHtml("我的群聊")}</span>
        <span class="qq-section-count">${filteredGroups.length}</span>
        <button id="create-group-btn" class="qq-head-add-btn" type="button" title="${tHtml("创建群聊")}" aria-label="${tHtml("创建群聊")}">${ICON_PLUS}</button>
      </div>
      ${
        groupsCollapsed
          ? ""
          : `<div class="qq-section-body">
              ${
                filteredGroups.length === 0
                  ? `<div class="qq-empty-hint">${query ? t("无匹配群聊") : t("暂无群聊，点击右侧 + 创建")}</div>`
                  : filteredGroups
                      .map((g) => {
                        const active = state.activeGroupId === g.id;
                        const hasNeedsAuth = groupHasNeedsAuth(g);
                        const avatarStack = g.members
                          .slice(0, 3)
                          .map((m) => {
                            const meta = resolveMemberMeta(state, m);
                            return renderMemberAvatarNode(
                              state,
                              meta.acc,
                              meta.alias || t("成员"),
                              "group-mini-avatar",
                              meta.ext?.kind
                            );
                          })
                          .join("");
                        return `
                          <div class="group-row qq-group-item ${active ? "active" : ""}" data-select-group-id="${escapeHtml(g.id)}">
                            <div class="group-avatar-stack">
                              ${avatarStack || `<div class="avatar custom group-mini-avatar">${tHtml("群")}</div>`}
                            </div>
                            <div class="group-row-meta">
                              <div class="group-row-top">
                                <span class="account-alias">${escapeHtml(g.name)}</span>
                                <span class="group-count-pill">${tHtml("{0}人", g.members.length)}</span>
                                ${hasNeedsAuth ? `<span class="quota-warning-badge low">${tHtml("待授权")}</span>` : ""}
                              </div>
                            </div>
                            <div class="row-ops">
                              <button class="action-icon-btn" data-edit-group-id="${escapeHtml(g.id)}" title="${tHtml("编辑群成员与名称")}" type="button">${ICON_EDIT}</button>
                              <button class="action-icon-btn danger" data-delete-group-id="${escapeHtml(g.id)}" title="${tHtml("删除群聊")}" type="button">${ICON_TRASH}</button>
                            </div>
                          </div>
                        `;
                      })
                      .join("")
              }
            </div>`
      }
    </div>
  `;

  const providerSectionsHtml = enabledProviders
    .map((p) => {
      const groupKey = `provider:${p.id}`;
      const allProviderAccs = state.accounts.filter((a) => a.providerId === p.id);
      const filteredAccs = allProviderAccs.filter((a) => {
        if (remarkFilter && (a.remark ?? "").trim() !== remarkFilter) return false;
        if (!query) return true;
        return matchesAccountSearch(a, query, p) || (a.quotaText ?? "").toLowerCase().includes(query);
      });
      if ((query || remarkFilter) && filteredAccs.length === 0) return "";
      const collapsed = !forceExpand && mobileCollapsedGroups.has(groupKey);
      const authedCount = allProviderAccs.filter((a) => a.authState === "authenticated").length;
      const countText =
        allProviderAccs.length > 0 ? `${authedCount}/${allProviderAccs.length}` : "0";
      return `
        <div class="qq-section">
          <div class="qq-section-head" data-toggle-qq-group="${escapeHtml(groupKey)}">
            <span class="qq-chevron ${collapsed ? "collapsed" : ""}">▾</span>
            <span class="qq-section-logo">${renderProviderLogo(p, "qq-logo-img")}</span>
            <span class="qq-section-title">${escapeHtml(localizeProviderName(p))}</span>
            <span class="qq-section-count">${countText}</span>
            ${p.isCustom ? `<button class="qq-head-add-btn danger" data-delete-custom-provider="${escapeHtml(p.id)}" type="button" title="${tHtml("删除自定义站点")}">${ICON_TRASH}</button>` : ""}
            <button class="qq-head-add-btn" data-quick-add-provider="${escapeHtml(p.id)}" type="button" title="${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}" aria-label="${tHtml("新增账号")}">${ICON_PLUS}</button>
          </div>
          ${
            collapsed
              ? ""
              : `<div class="qq-section-body">
                  ${
                    filteredAccs.length === 0
                      ? `<div class="qq-empty-hint">${tHtml("暂无账号，点击右侧 + 新增")}</div>`
                      : filteredAccs
                          .map((acc, idx) =>
                            renderAccountRowHtml(
                              state,
                              acc,
                              idx,
                              filteredAccs.length,
                              true,
                              !query && !remarkFilter,
                              false,
                              false
                            )
                          )
                          .join("")
                  }
                </div>`
          }
        </div>
      `;
    })
    .join("");

  const extAgents = state.externalAgents ?? [];
  const filteredExts = remarkFilter
    ? []
    : query
      ? extAgents.filter(
          (e) =>
            e.name.toLowerCase().includes(query) ||
            (e.model ?? "").toLowerCase().includes(query)
        )
      : extAgents;
  const extCollapsed = !forceExpand && mobileCollapsedGroups.has("external");
  const extSectionHtml =
    query && filteredExts.length === 0
      ? ""
      : `
        <div class="qq-section">
          <div class="qq-section-head" data-toggle-qq-group="external">
            <span class="qq-chevron ${extCollapsed ? "collapsed" : ""}">▾</span>
            <span class="qq-section-icon">${ICON_USER_PLUS}</span>
            <span class="qq-section-title">${tHtml("API / CLI 成员")}</span>
            <span class="qq-section-count">${filteredExts.length}</span>
            <button id="manage-external-agents-btn" class="qq-head-manage-btn" type="button">${tHtml("管理")}</button>
          </div>
          ${
            extCollapsed
              ? ""
              : `<div class="qq-section-body">
                  ${
                    filteredExts.length === 0
                      ? `<div class="qq-empty-hint">${tHtml("暂无外部成员，点击「管理」添加 OpenAI API")}</div>`
                      : filteredExts
                          .map(
                            (ext) => `
                            <div class="im-chat-row qq-ext-item" data-mobile-ext-chat-id="${escapeHtml(ext.id)}">
                              <div class="avatar-wrap">${renderMemberAvatarNode(state, undefined, ext.name, "", ext.kind)}</div>
                              <div class="im-chat-main">
                                <div class="im-chat-top">
                                  <span class="im-chat-name">${escapeHtml(ext.name)}</span>
                                  <span class="group-count-pill">${ext.kind === "openai_api" ? "API" : "CLI"}</span>
                                </div>
                                <div class="im-chat-preview">${escapeHtml(ext.kind === "openai_api" ? `${ext.model} · ${ext.baseUrl}` : `${ext.command} ${ext.args.join(" ")}`.trim())}</div>
                              </div>
                            </div>
                          `
                          )
                          .join("")
                  }
                </div>`
          }
        </div>
      `;

  return `
    ${renderMobileListHeader(state, "contacts")}
    ${renderRemarkFilterBar(state, "mobile")}
    ${conflictsHtml}
    <div class="mobile-im-scroll">
      <div class="qq-group-list">
        ${groupsHtml}
        ${providerSectionsHtml}
        ${extSectionHtml}
      </div>
    </div>
  `;
}

function renderMobileMeTab(state: ManagerSnapshot): string {
  const hasUpdate = Boolean(updateState.result?.hasUpdate);
  const alertCount = countDashboardAlerts(state);
  const supportsPool = supportsAccountProxy(state.platform);
  const poolCount = (state.proxyPools ?? []).length;
  const extCount = (state.externalAgents ?? []).length;

  return `
    <div class="mobile-im-header wx-mob-header">
      <div class="mobile-im-title">${tHtml("我")}</div>
    </div>
    <div class="mobile-im-scroll">
      <div class="me-scroll-content">
        <div class="me-profile-card">
          ${renderAppLogoSvg("me-profile-logo")}
          <div class="me-profile-meta">
            <div class="me-profile-name">${tHtml("AgentMe")}</div>
            <div class="me-profile-sub">${tHtml("{0} 个账号 · {1} 个群聊 · {2} 个 API/CLI", state.accounts.length, state.groupChats.length, extCount)}</div>
          </div>
        </div>

        <div class="me-quick-strip" role="navigation" aria-label="${tHtml("快捷操作")}">
          <button class="me-quick-tile" data-me-quick="sync" type="button">
            <span class="me-quick-tile-ico">${ICON_SYNC}</span>
            <span>${tHtml("扫码同步")}</span>
          </button>
          <button class="me-quick-tile" data-me-quick="dashboard" type="button">
            <span class="me-quick-tile-ico">${ICON_DASHBOARD}</span>
            <span>${tHtml("额度总览")}</span>
            ${alertCount > 0 ? `<span class="me-quick-tile-dot" aria-hidden="true"></span>` : ""}
          </button>
          <button class="me-quick-tile" data-me-quick="notes" type="button">
            <span class="me-quick-tile-ico">${ICON_NOTEBOOK_SM}</span>
            <span>${tHtml("全局笔记")}</span>
          </button>
          <button class="me-quick-tile" data-me-quick="${supportsPool ? "pools" : "settings"}" type="button">
            <span class="me-quick-tile-ico">${supportsPool ? ICON_PROXY_STATUS : ICON_SETTINGS}</span>
            <span>${supportsPool ? tHtml("代理池") : tHtml("应用设置")}</span>
          </button>
        </div>

        <div class="me-section-title">${tHtml("账号与协作")}</div>
        <div class="me-section">
          <button id="open-dashboard-btn" data-alert-count="${alertCount}" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_DASHBOARD}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("额度与登录态看板")}</span>
              <span class="me-cell-sub">${tHtml("剩余额度、Cookie 有效期总览与一键切换")}</span>
            </span>
            ${alertCount > 0 ? `<span class="me-update-badge">${tHtml("{0} 提醒", alertCount)}</span>` : ""}
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-custom-provider-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_PLUS}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("自定义隔离网页站点")}</span>
              <span class="me-cell-sub">${tHtml("添加 ChatGPT / Claude / Gemini 或任意 AI 网站")}</span>
            </span>
            <span class="me-cell-val">${(state.customProviders ?? []).length}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-notes-mobile-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_NOTEBOOK_SM}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("全局笔记本")}</span>
              <span class="me-cell-sub">${tHtml("Markdown 备忘、AI 回复摘录与云同步")}</span>
            </span>
            <span class="me-cell-val">${(state.notes ?? []).length}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-prompt-templates-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_TEMPLATE}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("Prompt 快捷指令模板")}</span>
              <span class="me-cell-sub">${tHtml("在对话输入 / 快速调用常用提示词")}</span>
            </span>
            <span class="me-cell-val">${(state.promptTemplates ?? []).length}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="sync-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_SYNC}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("多端加密同步")}</span>
              <span class="me-cell-sub">${(() => {
                const syncInd = getCloudSyncIndicator(state);
                return syncInd
                  ? escapeHtml(syncInd.subtitle)
                  : tHtml("自建实时同步 / WebDAV / 局域网");
              })()}</span>
            </span>
            ${(() => {
              const syncInd = getCloudSyncIndicator(state);
              return syncInd
                ? `<span class="self-hosted-badge ${syncInd.badgeClass}">${escapeHtml(syncInd.badgeText)}</span>`
                : "";
            })()}
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="manage-external-agents-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_USER_PLUS}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("API / CLI 外部成员")}</span>
              <span class="me-cell-sub">${tHtml("OpenAI 兼容接口成员管理")}</span>
            </span>
            <span class="me-cell-val">${extCount}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="create-group-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_GROUP}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("发起多账号群聊")}</span>
              <span class="me-cell-sub">${tHtml("多模型并行 / 评审 / A2A 接力")}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
          ${
            supportsPool
              ? `
                <button id="proxy-pool-btn" class="me-cell" type="button">
                  <span class="me-cell-icon">${ICON_PROXY_STATUS}</span>
                  <span class="me-cell-main">
                    <span class="me-cell-label">${tHtml("代理池管理")}</span>
                    <span class="me-cell-sub">${tHtml("为协议请求与账号分配代理池")}</span>
                  </span>
                  <span class="me-cell-val">${poolCount}</span>
                  <span class="me-cell-arrow">›</span>
                </button>
              `
              : ""
          }
        </div>

        <div class="me-section-title">${tHtml("偏好与系统")}</div>
        <div class="me-section">
          <button id="settings-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_SETTINGS}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("应用设置")}</span>
              <span class="me-cell-sub">${supportsPool ? t("自动审批 · 协议直连 · 代理池") : t("自动审批 · 协议直连")}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="theme-toggle-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${themeIcon(themeMode)}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("外观主题")}</span>
            </span>
            <span class="me-cell-val">${themeLabel(themeMode)}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="check-update-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_UPDATE}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("检查更新")}</span>
            </span>
            ${hasUpdate ? `<span class="me-update-badge">v${escapeHtml(updateState.result!.latestVersion)}</span>` : ""}
            <span class="me-cell-arrow">›</span>
          </button>
        </div>
      </div>
    </div>
  `;
}

function renderDownloadToast(): string {
  if (!downloadToast) return "";
  const isStarted = downloadToast.status === "started";
  const isDone = downloadToast.status === "completed";
  const isFail = downloadToast.status === "failed";
  const label = isStarted
    ? t("正在下载：{0}", downloadToast.filename)
    : isDone
      ? t("下载完成：{0}", downloadToast.filename)
      : t("下载失败：{0}{1}", downloadToast.filename, downloadToast.error ? `（${downloadToast.error}）` : "");
  return `
    <div id="download-toast" class="download-toast ${isFail ? "error" : isDone ? "success" : ""}" role="status" aria-live="polite">
      <span class="download-toast-text" title="${escapeHtml(label)}">${escapeHtml(label)}</span>
      ${isDone ? `<button id="download-reveal-btn" class="download-toast-action" data-download-id="${downloadToast.id}" type="button">${tHtml("在文件夹中显示")}</button>` : ""}
      <button id="download-close-btn" class="download-toast-close" type="button" aria-label="${tHtml("关闭下载提示")}">✕</button>
    </div>
  `;
}

function patchDownloadToastDom(): boolean {
  const shell = document.querySelector<HTMLElement>(".desktop-shell, .mobile-shell");
  if (!shell) return false;
  const existing = document.querySelector<HTMLElement>("#download-toast");
  if (!downloadToast) {
    existing?.remove();
    return true;
  }
  const wrap = document.createElement("div");
  wrap.innerHTML = renderDownloadToast();
  const nextToast = wrap.firstElementChild;
  if (!nextToast) return true;
  if (existing) {
    existing.replaceWith(nextToast);
  } else {
    shell.appendChild(nextToast);
  }
  return true;
}

function usesNativeDirectStage(acc: AccountRecord | undefined): boolean {
  if (!acc) return false;
  if (acc.providerId === "xiaodou" || acc.providerId === "dot") return true;
  if (acc.authState !== "authenticated") return false;
  return (
    acc.providerId === "cue" ||
    ((acc.providerId === "hark" || acc.providerId === "muse") && Boolean(acc.lightweightChat))
  );
}

async function copyTextWithFlash(text: string, btn: HTMLElement | null, doneLabel = t("已复制")): Promise<void> {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    if (btn) {
      const prev = btn.textContent;
      btn.textContent = doneLabel;
      setTimeout(() => {
        if (btn.isConnected && prev !== null) {
          btn.textContent = prev;
        }
      }, 1200);
    }
  } catch {
    // ignore clipboard failures in restricted views
  }
}

async function exportConversationMarkdown(
  filename: string,
  title: string,
  messages: GroupChatMessage[],
  onStatus?: (msg: string) => void
): Promise<void> {
  if (messages.length === 0) return;
  const content = formatConversationMarkdown(title, messages);
  try {
    const res = await invoke<{
      filename: string;
      savedPath: string | null;
      downloadId: number | null;
    }>("export_chat_markdown", { filename, content });
    if (res.savedPath) {
      if (snapshot) {
        snapshot.notice = t("已导出至：{0}", res.savedPath);
        rerenderPreservingScroll();
      }
      return;
    }
    const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = res.filename || filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    await navigator.clipboard.writeText(content).catch(() => {});
    if (snapshot) {
      snapshot.notice = t("已导出 Markdown（并复制到剪贴板）");
      rerenderPreservingScroll();
    }
  } catch (err) {
    onStatus?.(String(err));
  }
}

let cueRoleComposerOpen = false;
let cueRoleNameDraft = "";
let cueRoleSessionDraft = "";
let cueRolePromptDraft = "";

function renderAiNoteActionsHtml(
  state: ManagerSnapshot,
  scope: "direct" | "group",
  targetId: string,
  msg: GroupChatMessage
): string {
  const actions = msg.noteActions ?? [];
  if (actions.length === 0) return "";
  const noteIds = new Set((state.notes ?? []).map((n) => n.id));
  const kindLabel = (k: string): string => {
    switch (k) {
      case "create":
        return t("新建笔记");
      case "append":
        return t("追加笔记");
      case "replace":
        return t("改写笔记");
      case "delete":
        return t("删除笔记");
      case "read":
        return t("读取笔记");
      default:
        return k;
    }
  };
  const statusLabel = (s: string): { text: string; cls: string } => {
    switch (s) {
      case "executed":
        return { text: t("已执行"), cls: "is-executed" };
      case "pending_approval":
        return { text: t("待确认"), cls: "is-pending" };
      case "rejected":
        return { text: t("已忽略"), cls: "is-rejected" };
      case "undone":
        return { text: t("已撤销"), cls: "is-undone" };
      default:
        return { text: t("失败"), cls: "is-error" };
    }
  };

  return `<div class="ai-note-actions-list">
    ${actions
      .map((act) => {
        const st = statusLabel(act.status);
        const canOpen = Boolean(act.noteId && noteIds.has(act.noteId) && !(act.kind === "delete" && act.status === "executed"));
        const canApprove = act.status === "pending_approval";
        const canUndo = act.status === "executed" && act.kind !== "read";
        const detail = act.error
          ? tBackend(act.error)
          : act.summary
            ? tBackend(act.summary)
            : "";
        return `
          <div class="ai-note-action-card ${st.cls}">
            <div class="ai-note-action-head">
              <span class="ai-note-kind-badge">${escapeHtml(kindLabel(act.kind))}</span>
              <span class="ai-note-action-title">${escapeHtml(act.title || t("未命名笔记"))}</span>
              <span class="ai-note-status-badge ${st.cls}">${escapeHtml(st.text)}</span>
            </div>
            ${detail ? `<div class="ai-note-action-sub">${escapeHtml(detail)}</div>` : ""}
            ${
              canApprove && act.kind === "replace" && act.content
                ? `<div class="ai-note-action-preview">${escapeHtml(act.content.slice(0, 200))}${act.content.length > 200 ? "…" : ""}</div>`
                : ""
            }
            ${
              canOpen || canApprove || canUndo
                ? `<div class="ai-note-action-ops">
                    ${canApprove ? `<button class="mini-btn primary-text" data-ai-note-approve="${escapeHtml(act.id)}" data-ai-note-scope="${escapeHtml(scope)}" data-ai-note-target="${escapeHtml(targetId)}" data-ai-note-msg="${escapeHtml(msg.id)}" type="button">${tHtml("确认执行")}</button><button class="mini-btn" data-ai-note-reject="${escapeHtml(act.id)}" data-ai-note-scope="${escapeHtml(scope)}" data-ai-note-target="${escapeHtml(targetId)}" data-ai-note-msg="${escapeHtml(msg.id)}" type="button">${tHtml("忽略")}</button>` : ""}
                    ${canOpen ? `<button class="mini-btn" data-ai-note-open="${escapeHtml(act.noteId!)}" type="button">${canApprove ? tHtml("查看原笔记") : tHtml("打开笔记")}</button>` : ""}
                    ${canUndo ? `<button class="mini-btn warn-text" data-ai-note-undo="${escapeHtml(act.id)}" data-ai-note-scope="${escapeHtml(scope)}" data-ai-note-target="${escapeHtml(targetId)}" data-ai-note-msg="${escapeHtml(msg.id)}" type="button">${tHtml("撤销")}</button>` : ""}
                  </div>`
                : ""
            }
          </div>
        `;
      })
      .join("")}
  </div>`;
}

function renderDirectChatShell(state: ManagerSnapshot, cfg: DirectShellConfig): string {
  const directChat: CueDirectChatRecord | undefined = (state.cueDirectChats ?? []).find(
    (c) => (c.providerId ?? "cue") === cfg.providerId && c.accountUuid === cfg.uuid
  );
  const allMessages = directChat?.messages ?? [];
  const q = directSearchQuery.trim().toLowerCase();
  const taskHtml = localTaskHtml(state, directTeamOrigin(state, cfg), scheduleCoalescedRender, q);
  const messages = q
    ? allMessages.filter(
        (m) =>
          m.content.toLowerCase().includes(q) ||
          (m.senderName ?? "").toLowerCase().includes(q)
      )
    : allMessages;
  const draftKey = `${cfg.providerId}:${cfg.uuid}`;
  const draftVal = cueDirectDrafts[draftKey] ?? "";
  const attached = directAttachedFiles[draftKey] ?? [];
  const supportsBinaryUpload = cfg.providerId === "hark" || cfg.providerId === "muse";
  const busyMsg = getChatActivity(allMessages).pending;

  const isMobile = isMobilePlatform(state.platform);
  let prevDirectMsgMs: number | null = null;
  const msgsHtml =
    allMessages.length === 0
      ? `
        <div class="group-empty-chat">
          <div class="group-empty-title">${escapeHtml(cfg.emptyTitle)}</div>
          <div class="group-empty-desc">${escapeHtml(cfg.emptyDesc)}</div>
        </div>
      `
      : messages.length === 0
        ? `
          <div class="group-empty-chat">
            <div class="group-empty-title">${tHtml("未找到匹配消息")}</div>
            <div class="group-empty-desc">${tHtml("关键词「{0}」无命中结果。", escapeHtml(directSearchQuery))}</div>
          </div>
        `
        : (() => {
            const directWindowKey = `direct:${cfg.providerId}:${cfg.uuid}`;
            const directLimit = getChatRenderLimit(directWindowKey, messages);
            const pagedMessages =
              !q && messages.length > directLimit ? messages.slice(-directLimit) : messages;
            const hiddenDirectCount = messages.length - pagedMessages.length;
            const loadMoreDirectHtml =
              hiddenDirectCount > 0
                ? `<div class="chat-load-more-row"><button class="chat-load-more-btn" data-chat-load-more="${escapeHtml(directWindowKey)}" type="button">${tHtml("加载更早消息（剩余 {0} 条）", hiddenDirectCount)}</button></div>`
                : "";
            return (
              loadMoreDirectHtml +
              pagedMessages
                .map((msg) => {
              const showTimeDivider = shouldShowChatTimeDivider(prevDirectMsgMs, msg.createdAtMs);
              prevDirectMsgMs = msg.createdAtMs;
              const timeDividerHtml = showTimeDivider
                ? `<div class="chat-time-divider"><span>${escapeHtml(formatChatDividerTime(msg.createdAtMs))}</span></div>`
                : "";
              if (msg.role === "user") {
                const userMedia = msg.media ?? [];
                const userMediaHtml =
                  userMedia.length > 0
                    ? `<div class="direct-user-media">
                        ${userMedia
                          .map((m) =>
                            m.kind === "image" && m.url
                              ? `<img class="direct-user-img" src="${escapeHtml(m.url)}" alt="${escapeHtml(m.name || t("图片"))}" loading="lazy" />`
                              : `<span class="direct-user-file-pill">${escapeHtml(m.name || t("附件"))}</span>`
                          )
                          .join("")}
                      </div>`
                    : "";
                return `
                  ${timeDividerHtml}
                  <div class="group-msg user" data-msg-id="${escapeHtml(msg.id)}">
                    <div class="group-msg-user-col">
                      <div class="group-bubble user">
                        ${userMediaHtml}
                        ${msg.content.trim() ? `<div class="group-msg-text md-rendered">${highlightSearchMatchesInHtml(renderMessageTextWithMentions(msg.content, []), directSearchQuery)}</div>` : ""}
                      </div>
                      ${msg.content.trim() ? `<div class="chat-msg-actions user"><button class="mini-link-btn" data-copy-direct-msg-id="${escapeHtml(msg.id)}" data-direct-provider="${escapeHtml(cfg.providerId)}" data-direct-uuid="${escapeHtml(cfg.uuid)}" type="button">${tHtml("复制")}</button><button class="mini-link-btn" data-save-note-direct-id="${escapeHtml(msg.id)}" data-direct-provider="${escapeHtml(cfg.providerId)}" data-direct-uuid="${escapeHtml(cfg.uuid)}" data-direct-name="${escapeHtml(cfg.displayName)}" type="button">${tHtml("存笔记")}</button></div>` : ""}
                    </div>
                    ${renderUserAvatarHtml()}
                  </div>
                `;
              }
              const statusPill =
                msg.status === "sending"
                  ? `<span class="group-status-pill sending">${tHtml("思考中…")}</span>`
                  : msg.status === "streaming"
                    ? `<span class="group-status-pill streaming">${tHtml("输入中…")}</span>`
                    : msg.status === "waiting_approval"
                      ? `<span class="group-status-pill warn">${tHtml("待授权确认")}</span>`
                      : msg.status === "needs_auth"
                        ? `<span class="group-status-pill warn">${tHtml("需重新授权")}</span>`
                        : msg.status === "error"
                          ? `<span class="group-status-pill err">${tHtml("发送失败")}</span>`
                          : "";
              const mediaItems = msg.media ?? [];
              const mediaHtml = renderMessageMediaHtml(mediaItems, isMobile);
              const hasNoteActions = (msg.noteActions?.length ?? 0) > 0;
              const displayDirectContent = hasNoteActions
                ? stripNoteActionBlocksForDisplay(msg.content)
                : msg.content;
              const noteActionsHtml = renderAiNoteActionsHtml(
                state,
                "direct",
                `${cfg.providerId}:${cfg.uuid}`,
                msg
              );
              const bodyContent =
                displayDirectContent.trim() || mediaHtml
                  ? `${displayDirectContent.trim() ? `<div class="group-msg-text md-rendered">${renderCollapsibleAssistantMarkdown(displayDirectContent, { messageId: msg.id, memberAliases: [], expandedIds: expandedMessageIds, searchQuery: directSearchQuery })}</div>` : ""}${mediaHtml}`
                  : hasNoteActions
                    ? ""
                    : msg.status === "sending"
                      ? `<div class="group-msg-pending">${tHtml("已建立连接，正在思考…")}</div>`
                      : msg.status === "streaming"
                        ? `<div class="group-msg-pending">${tHtml("正在输入回复内容…")}</div>`
                        : "";
              const approvalHtml =
                msg.status === "waiting_approval" && msg.pendingApproval
                  ? `<div class="direct-approval-card">
                      <div class="direct-approval-title">${tHtml("需要授权确认")}</div>
                      <div class="direct-approval-summary">${escapeHtml(msg.pendingApproval.summary)}</div>
                      <div class="direct-approval-actions">
                        ${msg.pendingApproval.options
                          .map(
                            (opt) =>
                              `<button class="btn mini-test-btn direct-approve-action-btn ${opt.destructive ? "danger-outline" : "primary"}" data-approve-msg-id="${escapeHtml(msg.id)}" data-approve-decision="${escapeHtml(opt.decision)}" type="button" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(opt.label)}</button>`
                          )
                          .join("")}
                        ${cfg.canSwitchWebView ? `<button class="btn mini-test-btn direct-switch-webview-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("切回网页端处理")}</button>` : ""}
                      </div>
                    </div>`
                  : "";
              const errHtml =
                msg.status === "error" || msg.status === "needs_auth"
                  ? `<div class="group-error-box">
                      ${msg.error ? `<span>${escapeHtml(tBackend(msg.error))}</span>` : ""}
                      <div class="direct-error-inline-actions">
                        <button class="btn mini-test-btn" data-direct-retry-msg-id="${escapeHtml(msg.id)}" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重试")}</button>
                        ${cfg.canSwitchWebView ? `<button class="btn mini-test-btn direct-switch-webview-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("切回网页端处理")}</button>` : ""}
                      </div>
                    </div>`
                  : "";
              const cancelBtnHtml =
                msg.status === "sending" || msg.status === "streaming" || msg.status === "queued"
                  ? `<button class="mini-link-btn" data-direct-cancel-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("停止")}</button>`
                  : "";
              const copyBtnHtml = msg.content.trim()
                ? `<button class="mini-link-btn" data-copy-direct-msg-id="${escapeHtml(msg.id)}" data-direct-provider="${escapeHtml(cfg.providerId)}" data-direct-uuid="${escapeHtml(cfg.uuid)}" type="button">${tHtml("复制")}</button><button class="mini-link-btn" data-save-note-direct-id="${escapeHtml(msg.id)}" data-direct-provider="${escapeHtml(cfg.providerId)}" data-direct-uuid="${escapeHtml(cfg.uuid)}" data-direct-name="${escapeHtml(cfg.displayName)}" type="button">${tHtml("存笔记")}</button>`
                : "";
              const metaParts = [
                !isMobile ? `<span class="group-msg-name">${escapeHtml(cfg.displayName)}</span>` : "",
                statusPill,
                cancelBtnHtml,
              ]
                .filter(Boolean)
                .join("");
              return `
                ${timeDividerHtml}
                <div class="group-msg assistant" data-msg-id="${escapeHtml(msg.id)}">
                  <div class="group-msg-avatar">${cfg.avatarHtml}</div>
                  <div class="group-msg-main">
                    ${metaParts ? `<div class="group-msg-meta">${metaParts}</div>` : ""}
                    <div class="group-bubble assistant ${msg.status === "needs_auth" || msg.status === "waiting_approval" ? "needs-auth" : msg.status === "error" ? "has-error" : ""}">
                      ${bodyContent}
                      ${approvalHtml}
                      ${noteActionsHtml}
                      ${errHtml}
                    </div>
                    ${copyBtnHtml ? `<div class="chat-msg-actions assistant">${copyBtnHtml}</div>` : ""}
                  </div>
                </div>
              `;
                })
                .join("")
            );
          })()

  const canNewTopic = allMessages.length > 0 || Boolean(directChat?.threadUrl) || Boolean(taskHtml);
  const wrapTag = cfg.isModal ? "div" : "main";
  const wrapClass = cfg.isModal
    ? "modal-card cue-stage-modal cue-direct-modal"
    : "group-chat-stage cue-direct-stage";
  const attachRowHtml =
    attached.length > 0
      ? `<div class="direct-attach-row">${attached
          .map(
            (f, idx) =>
              `<span class="direct-attach-chip">${f.previewDataUrl ? `<img class="direct-attach-thumb" src="${escapeHtml(f.previewDataUrl)}" alt="" />` : ""}<span>${escapeHtml(f.name)}</span><button class="direct-attach-remove" data-remove-attach-idx="${idx}" type="button" aria-label="${tHtml("移除附件")}">×</button></span>`
          )
          .join("")}</div>`
      : "";
  const fileAcceptAttr = supportsBinaryUpload
    ? ""
    : ' accept=".docx,.xlsx,.pdf,.doc,.xls,.txt,.md,.markdown,.json,.yaml,.yml,.toml,.xml,.csv,.log,.ts,.tsx,.js,.jsx,.rs,.py,.go,.java,.kt,.swift,.c,.cpp,.h,.css,.scss,.html,.sql,.sh,.zsh,.env,.conf,.ini"';
  const attachTitle = supportsBinaryUpload
    ? t("Word、Excel 或 PDF（≤ 20 MB），其他文件（≤ 8 MB），最多 3 个")
    : t("Word、Excel 或 PDF（≤ 20 MB），文本或代码（≤ 60 KB），最多 3 个");
  const inputPlaceholder = isMobile
    ? t("给 {0} 发消息…", cfg.displayName)
    : supportsBinaryUpload
      ? t("给 {0} 发消息（支持图片/文件拖入或粘贴截图，Enter 发送，Shift+Enter 换行）", cfg.displayName)
      : t("给 {0} 发消息（支持拖入代码/文本文件，Enter 发送，Shift+Enter 换行）", cfg.displayName);

  const archivedTopics: DirectChatTopic[] = directChat?.archivedTopics ?? [];
  const hasTopics = archivedTopics.length > 0 || Boolean(taskHtml);
  const activeTopicTitle = directChat?.activeTopicTitle?.trim() || t("当前对话");
  const topicsPopoverHtml =
    directTopicsOpen && (hasTopics || allMessages.length > 0)
      ? `
        <div class="direct-topics-popover" role="menu">
          <div class="direct-topics-head">
            <span>${tHtml("历史话题 ({0})", archivedTopics.length)}</span>
            <button id="direct-topics-close-btn" class="mini-link-btn" type="button">${tHtml("关闭")}</button>
          </div>
          <div class="direct-topic-item active">
            <div class="direct-topic-main">
              <div class="direct-topic-title">${escapeHtml(activeTopicTitle)}</div>
              <div class="direct-topic-meta">${tHtml("进行中 · {0} 条消息", allMessages.length)}</div>
            </div>
            ${allMessages.length > 0 || taskHtml ? `<button class="mini-link-btn danger" data-delete-topic-id="__current__" type="button" title="${tHtml("清空当前对话记录")}">${tHtml("清空")}</button>` : ""}
          </div>
          ${archivedTopics
            .map(
              (topic) => `
              <div class="direct-topic-item">
                <button class="direct-topic-pick" data-switch-topic-id="${escapeHtml(topic.id)}" type="button">
                  <div class="direct-topic-title">${escapeHtml(topic.title === "协作任务" ? t("协作任务") : topic.title)}</div>
                  <div class="direct-topic-meta">${tHtml("{0} · {1} 条消息", formatShortTime(topic.updatedAtMs), topic.messages.length)}</div>
                </button>
                <button class="mini-link-btn danger" data-delete-topic-id="${escapeHtml(topic.id)}" type="button" title="${tHtml("删除话题")}">×</button>
              </div>
            `
            )
            .join("")}
        </div>
      `
      : "";

  const headerHtml =
    !isMobile && !cfg.isModal
      ? `
      <div class="group-chat-header cue-direct-header wx-direct-header" data-wx-drag="1">
        <div class="cue-direct-identity wx-direct-ident" data-wx-drag="1">
          ${cfg.presenceDotHtml ?? ""}
          <span class="cue-direct-name">${escapeHtml(cfg.displayName)}</span>
          ${cfg.modeSegHtml ?? cfg.badgeHtml}
          ${cfg.quotaPillHtml ?? ""}
        </div>
        <div class="group-header-actions cue-direct-actions">
          <button class="btn" data-open-builtin-browser="1" type="button" title="${tHtml("打开内置分屏浏览器，边聊天边让 AI 操控网页")}">${ICON_GLOBE}<span>${tHtml("内置浏览器")}</span></button>
          <button id="direct-search-toggle-btn" class="btn ${directSearchOpen ? "primary" : ""}" type="button" title="${tHtml("搜索当前对话")}">${ICON_SEARCH}</button>
          <div class="export-menu-wrap">
            <button id="direct-export-md-btn" class="btn ${openExportMenuKind === "direct" ? "primary" : ""}" type="button" title="${tHtml("导出对话（Markdown / PDF / 长图）")}" ${allMessages.length === 0 ? "disabled" : ""}>${ICON_EXPORT}</button>
            ${
              openExportMenuKind === "direct"
                ? `<div class="export-menu-popover" role="menu">
                     <button class="export-menu-item" data-export-chat-fmt="md" data-export-chat-scope="direct" type="button">${tHtml("导出 Markdown (.md)")}</button>
                     <button class="export-menu-item" data-export-chat-fmt="pdf" data-export-chat-scope="direct" type="button">${tHtml("导出 PDF (打印)")}</button>
                     <button class="export-menu-item" data-export-chat-fmt="png" data-export-chat-scope="direct" type="button">${tHtml("生成分享长图 (PNG)")}</button>
                   </div>`
                : ""
            }
          </div>
          ${hasTopics ? `<div class="direct-topics-wrap"><button id="direct-topics-toggle-btn" class="btn ${directTopicsOpen ? "primary" : ""}" type="button" title="${tHtml("切换历史话题")}">${ICON_HISTORY}<span>${tHtml("话题({0})", archivedTopics.length)}</span></button>${topicsPopoverHtml}</div>` : ""}
          <button id="cue-direct-new-topic-btn" class="btn" type="button" ${!canNewTopic || cueStageBusy ? "disabled" : ""}>${tHtml("新对话")}</button>
          ${cfg.extraHeaderActionsHtml}
          ${cfg.logoutBtnHtml ?? ""}
        </div>
      </div>
      ${cfg.limitBannerHtml ?? ""}
      `
      : `
      <div class="group-chat-header cue-direct-header wx-mob-chat-header">
        <div class="cue-direct-identity wx-mob-direct-ident">
          ${isMobile && cfg.isModal ? `<button id="modal-cancel-btn" class="ghost-icon-btn mobile-chat-back-btn" type="button" aria-label="${tHtml("返回")}">←</button>` : ""}
          ${cfg.presenceDotHtml ?? ""}
          <div class="cue-direct-title-col">
            <div class="cue-direct-title-row">
              <span class="cue-direct-name">${escapeHtml(cfg.displayName)}</span>
              ${cfg.modeSegHtml ?? cfg.badgeHtml}
            </div>
            ${cfg.quotaPillHtml ? `<div class="cue-direct-sub">${cfg.quotaPillHtml}</div>` : cfg.subHtml ? `<div class="cue-direct-sub">${cfg.subHtml}</div>` : ""}
          </div>
        </div>
        <div class="group-header-actions cue-direct-actions wx-mob-hdr-ops">
          <button id="direct-search-toggle-btn" class="wx-hdr-btn icon-only ${directSearchOpen ? "active" : ""}" type="button" title="${tHtml("搜索当前对话")}">${ICON_SEARCH}</button>
          ${hasTopics ? `<div class="direct-topics-wrap"><button id="direct-topics-toggle-btn" class="wx-hdr-btn ${directTopicsOpen ? "active" : ""}" type="button" title="${tHtml("历史话题")}">${tHtml("话题({0})", archivedTopics.length)}</button>${topicsPopoverHtml}</div>` : ""}
          <button id="cue-direct-new-topic-btn" class="wx-hdr-btn" type="button" ${!canNewTopic || cueStageBusy ? "disabled" : ""}>${tHtml("新对话")}</button>
          ${cfg.extraHeaderActionsHtml}
          ${cfg.logoutBtnHtml ?? ""}
          ${cfg.isModal && !isMobile ? `<button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button>` : ""}
        </div>
      </div>
      ${cfg.limitBannerHtml ?? ""}
      `;

  return `
    <${wrapTag} class="${wrapClass}" data-direct-provider="${escapeHtml(cfg.providerId)}" data-cue-uuid="${escapeHtml(cfg.uuid)}">
      ${headerHtml}
      ${cfg.cueAgentBarHtml ?? ""}
      ${
        directSearchOpen
          ? `<div class="chat-search-bar">
              <input id="direct-search-input" class="chat-search-input" placeholder="${tHtml("搜索当前对话消息内容…")}" value="${escapeHtml(directSearchQuery)}" />
              ${q ? `<span class="chat-search-count">${tHtml("匹配 {0} / {1}", messages.length, allMessages.length)}</span>` : ""}
              <button id="direct-search-clear-btn" class="mini-link-btn" type="button">${tHtml("关闭")}</button>
            </div>`
          : ""
      }
      ${cfg.drawerHtml ?? ""}
      ${cueStageError ? `<div class="update-error-box cue-direct-err" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
      <div class="group-messages" data-chat-scroll-key="direct:${escapeHtml(cfg.providerId)}:${escapeHtml(cfg.uuid)}">${messages.length || !taskHtml ? msgsHtml : ""}${taskHtml}</div>
      <div class="group-composer cue-direct-composer">
        ${(() => {
          if (cfg.providerId === "api" || cfg.providerId === "cli") return "";
          const curAcc = state.accounts.find(
            (a) => a.providerId === cfg.providerId && a.uuid === cfg.uuid
          );
          if (!curAcc) return "";
          const handoff = findHealthyQuotaHandoffTarget(state, curAcc, allMessages);
          if (!handoff) return "";
          const targetName = sidebarAccountName(handoff.target);
          const bannerLabel =
            handoff.remainingPct !== null
              ? t("当前账号已限额 · 一键携上下文切至「{0}」({1}%)", targetName, handoff.remainingPct)
              : t("当前账号已限额 · 一键携上下文切至「{0}」", targetName);
          return `
            <div class="quota-handoff-banner" role="status">
              <span class="quota-handoff-text">${escapeHtml(bannerLabel)}</span>
              <button class="btn mini-test-btn primary quota-handoff-btn" type="button" data-quota-handoff-from-provider="${escapeHtml(curAcc.providerId)}" data-quota-handoff-from-uuid="${escapeHtml(curAcc.uuid)}" data-quota-handoff-to-provider="${escapeHtml(handoff.target.providerId)}" data-quota-handoff-to-uuid="${escapeHtml(handoff.target.uuid)}">${tHtml("立即接力切换")}</button>
            </div>
          `;
        })()}
        ${
          failedDirectRetry &&
          failedDirectRetry.providerId === cfg.providerId &&
          failedDirectRetry.uuid === cfg.uuid
            ? `<div class="net-retry-banner" role="alert">
                 <span class="net-retry-text">${tHtml("网络波动导致上条消息发送失败，内容已保留")}</span>
                 <button id="direct-retry-send-btn" class="mini-btn primary" type="button">${tHtml("立即重试")}</button>
                 <button id="direct-retry-dismiss-btn" class="mini-btn" type="button">${tHtml("关闭")}</button>
               </div>`
            : ""
        }
        ${attachRowHtml}
        <input id="direct-file-input" type="file"${fileAcceptAttr} multiple hidden />
        <div id="direct-slash-menu" class="group-mention-menu slash-menu" hidden></div>
        <div class="group-input-row">
          <button id="direct-attach-btn" class="btn direct-attach-btn" type="button" title="${escapeHtml(attachTitle)}" ${cueDirectSending ? "disabled" : ""}>+</button>
          <button id="direct-template-btn" class="btn direct-attach-btn" type="button" title="${tHtml("管理 / 插入 Prompt 模板（输入 / 也可呼出）")}">${ICON_TEMPLATE}</button>
          <button id="direct-note-btn" class="btn direct-attach-btn" type="button" title="${tHtml("从笔记本引用内容")}">${ICON_NOTEBOOK_SM}</button>
          ${!teamChannelIssue(state, cfg) ? `<button id="team-start" class="btn team-open" type="button" title="${tHtml("让当前账号担任指挥，确认后再派发")}" ${cueDirectSending || busyMsg ? "disabled" : ""}>${tHtml("组队")}</button>` : ""}
          <textarea
            id="cue-direct-input"
            class="group-chat-input"
            rows="${isMobile ? 1 : 2}"
            maxlength="20000"
            placeholder="${escapeHtml(inputPlaceholder)}"
          >${escapeHtml(draftVal)}</textarea>
          ${
            busyMsg
              ? `<button id="cue-direct-stop-btn" class="btn danger-outline group-send-btn" type="button" data-stop-msg-id="${escapeHtml(busyMsg.id)}">${tHtml("停止")}</button>`
              : `<button id="cue-direct-send-btn" class="btn primary group-send-btn" type="button" ${cueDirectSending ? "disabled" : ""}>${cueDirectSending ? t("发送中…") : t("发送")}</button>`
          }
        </div>
      </div>
    </${wrapTag}>
  `;
}

function renderExternalDirectStageCard(
  state: ManagerSnapshot,
  ext: ExternalAgentRecord,
  isModal: boolean
): string {
  const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
  const badgeHtml = `<span class="cue-proto-pill ok">${ext.kind === "openai_api" ? t("OpenAI API 直连") : t("本地 CLI 直连")}</span>`;
  const subLabel =
    ext.kind === "openai_api"
      ? `${ext.model} · ${ext.baseUrl}`
      : `${ext.command} ${ext.args.join(" ")}`.trim();
  const avatarHtml = renderMemberAvatarNode(state, undefined, ext.name, "mini", ext.kind);
  return renderDirectChatShell(state, {
    providerId: pid,
    uuid: ext.id,
    displayName: ext.name,
    avatarHtml,
    badgeHtml,
    subHtml: `<span>${escapeHtml(subLabel)}</span>`,
    extraHeaderActionsHtml: `<button id="ext-direct-edit-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("配置")}</button>`,
    emptyTitle: t("{0} 单聊已就绪", ext.name),
    emptyDesc:
      ext.kind === "openai_api"
        ? t("直接与该 OpenAI 兼容接口流式对话，支持多轮上下文、Markdown 渲染与文件附件。")
        : t("直接调用本地 CLI 成员对话（桌面端支持实时输出与停止中断）。"),
    isModal,
    canSwitchWebView: false,
  });
}

function renderNativeDirectStageCard(
  state: ManagerSnapshot,
  provider: ProviderInfo,
  acc: AccountRecord,
  isModal: boolean
): string {
  const isCue = acc.providerId === "cue";
  const isXiaodou = acc.providerId === "xiaodou";
  const isDot = acc.providerId === "dot";
  const isPureNative = isCue || isXiaodou || isDot;
  const supportsNativeSheet =
    state.platform === "macos" ||
    state.platform === "windows" ||
    state.platform === "ios" ||
    state.platform === "android";
  const isAuthed = acc.authState === "authenticated";
  const cookieInfo = formatCookieExpiry(acc);
  const boundPool = acc.proxyPoolId
    ? (state.proxyPools ?? []).find((p) => p.id === acc.proxyPoolId)
    : undefined;
  const effectiveProxy = boundPool
    ? t("代理池：{0}", boundPool.name)
    : sanitizeProxyDisplay(acc.proxyUrl);
  const stageAvatarUrl = resolveAccountAvatarUrl(acc);
  const avatarHtml = stageAvatarUrl
    ? `<img src="${escapeHtml(stageAvatarUrl)}" alt="" class="cue-stage-avatar-img" />`
    : `<div class="stage-logo-tile">${renderProviderLogo(provider)}</div>`;

  const authBadge = isAuthed
    ? `<span class="cue-proto-pill ok">${isPureNative ? t("协议通道已连接") : t("轻量协议模式")}</span>`
    : `<span class="cue-proto-pill warn">${isXiaodou ? (xiaodouLoginTab === "qr" ? t("待扫码登录") : xiaodouLoginTab === "cookie" ? t("待导入 Cookie") : t("待验证登录")) : t("待授权登录")}</span>`;

  const pasteSection =
    isCue && (!isAuthed || cueShowTokenPaste)
      ? `
        <div class="cue-token-box">
          <div class="cue-token-head">
            <span>${tHtml("粘贴 Cue Token / 回调 URL / Cookie")}</span>
            ${isAuthed ? `<button id="cue-toggle-paste-btn" class="mini-link-btn" type="button">${tHtml("收起")}</button>` : ""}
          </div>
          <textarea id="cue-token-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 cue://...token=...、cue_session_id 或 Cookie JSON")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(cueTokenDraft)}</textarea>
          <div class="cue-token-actions">
            <button id="cue-import-token-btn" class="btn mini-test-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并写入")}</button>
          </div>
        </div>
      `
      : "";

  const dotPasteSection =
    isDot && dotShowManualPaste
      ? `
        <div class="cue-token-box">
          <div class="cue-token-head">
            <span>${tHtml("粘贴回调 URL / OpenAI Token")}</span>
            <button id="dot-toggle-paste-btn" class="mini-link-btn" type="button">${tHtml("收起")}</button>
          </div>
          <textarea id="dot-callback-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 http://localhost:1455/auth/callback?code=... 或 Access Token")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(dotCallbackDraft)}</textarea>
          <div class="cue-token-actions">
            <button id="dot-complete-callback-btn" class="btn mini-test-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并写入")}</button>
          </div>
        </div>
      `
      : "";

  if (isAuthed) {
    const headerAvatarUrl = resolveAccountAvatarUrl(acc);
    const headerAvatar = headerAvatarUrl
      ? `<img src="${escapeHtml(headerAvatarUrl)}" alt="" class="cue-direct-avatar" />`
      : `<div class="cue-direct-logo">${renderProviderLogo(provider)}</div>`;
    const cueQuotaLabel = acc.quotaDetail
      ? [
          tBackend(acc.quotaDetail.planLabel),
          tBackend(acc.quotaDetail.planSubtext || acc.quotaDetail.planValue),
          acc.quotaDetail.extraValue ? t("额外 {0}", tBackend(acc.quotaDetail.extraValue)) : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : acc.quotaText && acc.quotaText !== "协议已连接"
        ? tBackend(acc.quotaText)
        : "";
    const cueQuotaTitle = acc.quotaDetail?.extraSubtext
      ? tBackend(acc.quotaDetail.extraSubtext)
      : cueQuotaLabel;
    const subHtml = [
      cookieInfo
        ? `<span class="cue-sub-pill ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.detailText)}">${escapeHtml(cookieInfo.shortText)}</span>`
        : "",
      cueQuotaLabel
        ? `<span class="cue-sub-pill" title="${escapeHtml(cueQuotaTitle)}">${escapeHtml(cueQuotaLabel)}</span>`
        : "",
      effectiveProxy ? `<span>${tHtml("代理：{0}", escapeHtml(effectiveProxy))}</span>` : "",
    ]
      .filter(Boolean)
      .join("");
    const isDesktopBar = !isMobilePlatform(state.platform) && !isModal;
    const desktopDesktopExtraActions = `
      <button id="cue-refresh-status-btn" class="btn" type="button" title="${cueStageBusy ? t("校验中...") : t("刷新额度与连接状态")}" ${cueStageBusy ? "disabled" : ""}>${ICON_REFRESH}</button>
    `;
    const extraActions = isDesktopBar
      ? desktopDesktopExtraActions
      : `
      <button id="cue-refresh-status-btn" class="wx-hdr-btn icon-only" type="button" title="${cueStageBusy ? t("校验中...") : t("刷新额度与连接状态")}" ${cueStageBusy ? "disabled" : ""}>${ICON_REFRESH}</button>
      ${
        isCue
          ? `
            <button id="cue-browser-login-btn" class="wx-hdr-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重授")}</button>
            <button id="cue-toggle-paste-btn" class="wx-hdr-btn" type="button">Token</button>
          `
          : ""
      }
    `;
    const presence = resolveAccountPresence(state, acc);
    const presenceDotHtml = `<span class="wx-hdr-presence ${presence.state}" title="${escapeHtml(presence.label)}"></span>`;
    const modeSegHtml = isPureNative
      ? `<span class="wx-stage-mode-pill proto" title="${tHtml("{0} 原生协议通道", isCue ? "Cue" : isDot ? "Dot" : t("小豆"))}">${tHtml("⚡ 原生协议")}</span>`
      : `
        <div class="wx-mode-seg" role="group" aria-label="${tHtml("对话模式切换")}">
          <span class="wx-mode-opt active">${tHtml("⚡ 协议")}</span>
          <button id="direct-switch-webview-btn" class="wx-mode-opt" type="button" title="${tHtml("切换为网页隔离模式")}" ${cueStageBusy ? "disabled" : ""}>${tHtml("网页")}</button>
        </div>
      `;
    const headerQuota = buildSidebarQuotaSummary(acc, presence, resolveQuotaState(acc));
    const quotaPillHtml =
      presence.state === "limited"
        ? `<span class="wx-stage-quota-pill critical">${tHtml("已限额{0}", presence.resetText ? ` · ${escapeHtml(presence.resetText)}` : "")}</span>`
        : headerQuota
          ? `<span class="wx-stage-quota-orb-wrap" title="${escapeHtml(cueQuotaTitle)}">${renderQuotaOrb(acc, headerQuota, "mini")}<span class="wx-stage-quota-label">${escapeHtml(headerQuota.wideText)}</span></span>`
          : cueQuotaLabel
            ? `<span class="wx-stage-quota-pill ${presence.state === "low" ? "low" : ""}" title="${escapeHtml(cueQuotaTitle)}">${escapeHtml(cueQuotaLabel)}</span>`
            : "";
    const limitBannerHtml =
      presence.state === "limited"
        ? `
          <div class="wx-limit-banner">
            <span>${tHtml("当前账号额度已耗尽{0}，建议切换同平台有余量账号。", presence.resetText ? `（${escapeHtml(presence.resetText)}）` : "")}</span>
            <button class="wx-limit-switch-btn" data-smart-switch-provider="${escapeHtml(acc.providerId)}" type="button">${tHtml("一键智能切号")}</button>
          </div>
        `
        : "";

    const cueAgents = isCue ? (acc.cueAgents ?? []) : [];
    const activeCueUid =
      acc.activeCueAgentUid && cueAgents.some((p) => p.agentUid === acc.activeCueAgentUid)
        ? acc.activeCueAgentUid
        : cueAgents[0]?.agentUid ?? "";
    const cueAgentBarHtml = isCue
      ? `
        <div class="cue-agent-bar">
          <div class="cue-agent-pills">
            <span class="cue-agent-bar-label">${tHtml("角色")}</span>
            ${
              cueAgents.length === 0
                ? `<span class="cue-agent-empty">${tHtml("未拉取 Agent，点右侧同步或直接发送自动创建")}</span>`
                : cueAgents
                    .map((ag) => {
                      const active = ag.agentUid === activeCueUid;
                      const kindTag = ag.isCustom ? t("自定义") : ag.isManus ? "Manus" : "Agent";
                      return `
                        <div class="cue-agent-pill-wrap ${active ? "active" : ""}">
                          <button class="cue-agent-pill-btn ${active ? "active" : ""}" data-select-cue-agent="${escapeHtml(ag.agentUid)}" type="button" title="${escapeHtml(ag.rolePrompt || ag.description || ag.name)}" ${cueStageBusy ? "disabled" : ""}>
                            <span class="cue-agent-tag">${escapeHtml(kindTag)}</span>
                            <span>${escapeHtml(ag.name)}</span>
                          </button>
                          ${
                            ag.isCustom
                              ? `<button class="cue-agent-del-btn" data-delete-cue-role="${escapeHtml(ag.agentUid)}" type="button" title="${tHtml("删除自定义角色")}" ${cueStageBusy ? "disabled" : ""}>×</button>`
                              : ""
                          }
                        </div>
                      `;
                    })
                    .join("")
            }
          </div>
          <div class="cue-agent-bar-ops">
            <button id="cue-sync-agents-btn" class="mini-link-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("同步 Agent")}</button>
            <button id="cue-toggle-role-form-btn" class="mini-link-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueRoleComposerOpen ? t("收起") : t("+ 角色")}</button>
          </div>
        </div>
        ${
          cueRoleComposerOpen
            ? `
              <div class="cue-role-composer">
                <div class="cue-role-composer-row">
                  <input id="cue-role-name-input" class="modal-input" maxlength="48" placeholder="${tHtml("角色名称（如：产品经理 / 审计员）")}" value="${escapeHtml(cueRoleNameDraft)}" ${cueStageBusy ? "disabled" : ""} />
                  ${
                    cueAgents.filter((a) => !a.isCustom).length > 0
                      ? `
                        <select id="cue-role-session-select" class="modal-input modal-select" ${cueStageBusy ? "disabled" : ""}>
                          <option value="">${tHtml("复用当前 Agent 会话")}</option>
                          ${cueAgents
                            .filter((a) => !a.isCustom)
                            .map(
                              (a) =>
                                `<option value="${escapeHtml(a.sessionUid)}" ${cueRoleSessionDraft === a.sessionUid ? "selected" : ""}>${tHtml("绑定 Agent：{0}", escapeHtml(a.name))}</option>`
                            )
                            .join("")}
                        </select>
                      `
                      : ""
                  }
                </div>
                <textarea id="cue-role-prompt-input" class="modal-textarea" rows="2" maxlength="2000" placeholder="${tHtml("角色设定指令（选填，例如：请始终站在严谨代码审计角度指出边界隐患与性能瓶颈）")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(cueRolePromptDraft)}</textarea>
                <div class="cue-role-composer-actions">
                  <button id="cue-role-cancel-btn" class="mini-btn" type="button">${tHtml("取消")}</button>
                  <button id="cue-role-save-btn" class="btn mini-test-btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("创建并切换")}</button>
                </div>
              </div>
            `
            : ""
        }
      `
      : "";

    return renderDirectChatShell(state, {
      providerId: acc.providerId,
      uuid: acc.uuid,
      displayName: sidebarAccountName(acc),
      avatarHtml: headerAvatar,
      badgeHtml: authBadge,
      subHtml,
      presenceDotHtml,
      modeSegHtml,
      quotaPillHtml,
      limitBannerHtml,
      cueAgentBarHtml,
      extraHeaderActionsHtml: extraActions,
      drawerHtml:
        isCue && cueShowTokenPaste
          ? `<div class="cue-direct-drawer">${pasteSection}</div>`
          : isDot && dotShowManualPaste
            ? `<div class="cue-direct-drawer">${dotPasteSection}</div>`
            : "",
      emptyTitle: isPureNative
        ? t("{0} 原生单聊已就绪", localizeProviderShortName(provider))
        : t("{0} 原生轻量单聊已就绪", localizeProviderShortName(provider)),
      emptyDesc: isCue
        ? t("直接发送消息即可与当前账号一对一对话，支持流式协议回复；也可切到左侧「群聊」多模型协同。")
        : isXiaodou
          ? t("已直连小豆 App 原生协议，支持实时流式单聊与多 Agent 群聊协作；无需打开任何网页。")
          : isDot
            ? t("已通过 OpenAI 官方 OAuth 授权直连 ChatGPT Dot，支持实时流式单聊与多 AI 群聊协同；无需打开网页。")
            : t("当前已关闭右侧网页视图以节省内存并避免跳转遮挡；涉及授权确认或复杂网页操作时，可随时点击右上角「切回网页端」。"),
      isModal,
      canSwitchWebView: !isPureNative,
      logoutBtnHtml: isDesktopBar
        ? ""
        : isCue
          ? `<button id="cue-logout-btn" class="btn danger-outline" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出")}</button>`
          : isXiaodou
            ? `<button id="xiaodou-logout-btn" class="btn danger-outline" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出")}</button>`
            : isDot
              ? `<button id="dot-logout-btn" class="btn danger-outline" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出")}</button>`
              : "",
    });
  }

  if (isDot) {
    const isWaiting = state.dotBrowserWaitingUuid === acc.uuid;
    return `
      <div class="${isModal ? "modal-card cue-stage-modal" : "stage-card cue-stage-card"}" data-dot-uuid="${escapeHtml(acc.uuid)}">
        ${isModal ? `<div class="cue-modal-top"><span class="cue-modal-title">${tHtml("ChatGPT · Dot 协议账号")}</span><button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button></div>` : ""}
        ${
          isWaiting
            ? `<div class="stage-logo-orbit"><span class="stage-orbit-ring"></span>${avatarHtml}</div>`
            : avatarHtml
        }
        <div class="cue-stage-heading">
          <div class="placeholder-title">${escapeHtml(localizeAccountAlias(acc.alias))}</div>
          ${authBadge}
        </div>
        <div class="placeholder-desc">
          ${
            isWaiting
              ? t("请在打开的系统浏览器中完成 OpenAI / ChatGPT 登录授权；完成后将自动回调 localhost:1455 并接入 Dot 原生协议。")
              : t("OpenAI 已禁止内嵌 WebView 登录；点击下方按钮将在系统浏览器完成官方 OAuth 授权并自动回传凭据（支持多号无痕登录与代理线路）。")
          }
        </div>
        ${isWaiting ? `<div class="progress-track"><div class="progress-bar"></div></div>` : ""}
        ${
          isWaiting
            ? `<div class="oauth-waiting-meta"><span id="oauth-waiting-elapsed" class="oauth-waiting-elapsed">${escapeHtml(formatOAuthWaitingElapsed())}</span></div>
               <div class="oauth-waiting-hint">${tHtml("若浏览器代理与账号线路不一致或拦截了 localhost:1455 回调，可点击下方手动粘贴回调链接或 Token。")}</div>`
            : ""
        }
        <div class="cue-meta-rows">
          ${effectiveProxy ? `<div class="modal-hint">${tHtml("协议代理：")}<code>${escapeHtml(effectiveProxy)}</code></div>` : ""}
        </div>
        ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
        <div class="cue-stage-actions">
          ${
            isWaiting
              ? `<button id="dot-browser-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新打开浏览器")}</button>
                 ${state.dotOauthAuthorizeUrl ? `<button id="dot-copy-oauth-url-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("复制授权链接（无痕多号）")}</button>` : ""}
                 <button id="dot-cancel-waiting-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("取消等待")}</button>`
              : `<button id="dot-browser-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("正在发起授权...") : t("打开系统浏览器授权登录")}</button>
                 <button id="dot-toggle-paste-btn" class="btn" type="button">${tHtml("手动粘贴回调 / Token")}</button>`
          }
        </div>
        ${isWaiting && !dotShowManualPaste ? `<div class="cue-stage-actions"><button id="dot-toggle-paste-btn" class="mini-link-btn" type="button">${tHtml("浏览器未自动跳回？手动粘贴回调链接 / Token")}</button></div>` : ""}
        ${dotPasteSection}
        <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
      </div>
    `;
  }

  if (isXiaodou) {
    const qr = xiaodouQrState?.uuid === acc.uuid ? xiaodouQrState : null;
    const qrStatus = qr?.status ?? "loading";
    const qrFailed = qrStatus === "expired" || qrStatus === "refused" || qrStatus === "error";
    const qrStatusLabel =
      qrStatus === "scanned"
        ? t("已扫码，请在手机端确认登录")
        : qrStatus === "confirmed"
          ? t("正在同步小豆账号信息…")
          : qr?.message
            ? tBackend(qr.message)
            : qrStatus === "loading"
              ? t("正在获取小豆登录二维码…")
              : t("请使用手机抖音 / 豆包 / 小豆 App 扫码");
    const smsTabHtml = `
      <div class="xiaodou-sms-form">
        <div class="cue-stage-desc" style="margin:0;">${tHtml("点击下方按钮打开小豆官方安全认证窗口，使用手机号 + 验证码登录；成功后自动关闭窗口并切入纯原生小豆对话。")}</div>
        ${xiaodouSmsHint ? `<div id="xiaodou-sms-hint" class="xiaodou-sms-hint">${escapeHtml(tBackend(xiaodouSmsHint))}</div>` : ""}
        <div class="cue-stage-actions">
          <button id="xiaodou-sso-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("手机号 + 验证码登录")}</button>
          <button id="xiaodou-check-login-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("已完成登录，立即同步")}</button>
        </div>
      </div>
    `;
    const qrTabHtml = `
      <div class="xiaodou-qr-wrap">
        <div class="xiaodou-qr-box">
          ${
            qr?.qrDataUrl
              ? `<img src="${escapeHtml(qr.qrDataUrl)}" alt="${tHtml("小豆登录二维码")}" class="xiaodou-qr-img" draggable="false" />`
              : `<div class="xiaodou-qr-loading"><span class="avatar-spinner"></span><span>${tHtml("加载中…")}</span></div>`
          }
          ${
            qrStatus === "scanned"
              ? `<div class="xiaodou-qr-mask"><span>${tHtml("✓ 已扫码")}</span><span>${tHtml("请在手机确认")}</span></div>`
              : qrFailed
                ? `<div class="xiaodou-qr-mask"><span>${qrStatus === "expired" ? t("二维码已过期") : qrStatus === "refused" ? t("已取消登录") : t("获取失败")}</span></div>`
                : ""
          }
        </div>
        <div class="xiaodou-qr-status ${qrFailed ? "err" : ""}">${escapeHtml(qrStatusLabel)}</div>
      </div>
      <div class="cue-stage-actions">
        <button id="xiaodou-qr-refresh-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("刷新二维码")}</button>
      </div>
    `;
    const cookieTabHtml = `
      <div class="cue-token-box">
        <div class="cue-token-head">
          <span>${tHtml("导入 Cookie（支持 Netscape / JSON / Cookie Header）")}</span>
        </div>
        <textarea id="xiaodou-cookie-input" class="modal-textarea compact-cookie-textarea" rows="3" placeholder="${tHtml("粘贴包含 sessionid / sid_tt 的 Cookie...")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(xiaodouCookieDraft)}</textarea>
        <div class="cue-stage-actions">
          <button id="xiaodou-import-cookie-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并登录")}</button>
        </div>
      </div>
    `;
    const tabBodyHtml =
      xiaodouLoginTab === "qr"
        ? qrTabHtml
        : xiaodouLoginTab === "cookie"
          ? cookieTabHtml
          : smsTabHtml;
    return `
      <div class="${isModal ? "modal-card cue-stage-modal" : "stage-card cue-stage-card"}" data-xiaodou-uuid="${escapeHtml(acc.uuid)}">
        ${isModal ? `<div class="cue-modal-top"><span class="cue-modal-title">${tHtml("小豆协议账号")}</span><button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button></div>` : ""}
        ${avatarHtml}
        <div class="cue-stage-heading">
          <div class="placeholder-title">${escapeHtml(localizeAccountAlias(acc.alias))}</div>
          ${authBadge}
        </div>
        <div class="placeholder-desc">
          ${tHtml("小豆为纯原生协议通道（无需打开豆包网页端）。请选择手机号验证码、手机扫码或导入 Cookie 完成登录。")}
        </div>
        <div class="xiaodou-login-tabs" role="tablist" aria-label="${tHtml("小豆登录方式")}">
          <button class="xiaodou-login-tab ${xiaodouLoginTab === "sms" ? "active" : ""}" data-xiaodou-tab="sms" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("手机验证码")}</button>
          <button class="xiaodou-login-tab ${xiaodouLoginTab === "qr" ? "active" : ""}" data-xiaodou-tab="qr" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("扫码登录")}</button>
          <button class="xiaodou-login-tab ${xiaodouLoginTab === "cookie" ? "active" : ""}" data-xiaodou-tab="cookie" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("Cookie 导入")}</button>
        </div>
        ${tabBodyHtml}
        <div class="cue-meta-rows">
          ${effectiveProxy ? `<div class="modal-hint">${tHtml("协议代理：")}<code>${escapeHtml(effectiveProxy)}</code></div>` : ""}
        </div>
        ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
        <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
      </div>
    `;
  }

  const primaryActions = supportsNativeSheet
    ? `
        <div class="cue-stage-actions">
          <button id="cue-browser-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("正在等待默认浏览器授权...") : t("打开默认浏览器登录")}</button>
          <button id="cue-open-ext-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("手动打开登录页")}</button>
        </div>
      `
    : `
        <div class="cue-stage-actions">
          <button id="cue-open-ext-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("打开系统浏览器登录")}</button>
        </div>
      `;

  return `
    <div class="${isModal ? "modal-card cue-stage-modal" : "stage-card cue-stage-card"}" data-cue-uuid="${escapeHtml(acc.uuid)}">
      ${isModal ? `<div class="cue-modal-top"><span class="cue-modal-title">${tHtml("Cue 协议账号")}</span><button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button></div>` : ""}
      ${avatarHtml}
      <div class="cue-stage-heading">
        <div class="placeholder-title">${escapeHtml(localizeAccountAlias(acc.alias))}</div>
        ${authBadge}
      </div>
      <div class="placeholder-desc">
        ${
          supportsNativeSheet
            ? state.platform === "ios"
              ? t("Cue 无网页端应用；点击下方按钮将拉起系统授权弹窗，完成后自动回传凭据。")
              : t("Cue 无网页端应用；点击下方按钮将在系统默认浏览器新建标签页授权（可复用 Chrome 已登录的 Google 账号），完成后自动回传凭据。")
            : t("Cue 无网页端应用；请先点击打开系统浏览器完成登录，再粘贴 cue_session_id 或回调链接接入协议通道。")
        }
      </div>
      <div class="cue-meta-rows">
        ${cookieInfo ? `<div class="cookie-detail-box ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.detailText)}</span></div>` : ""}
        ${effectiveProxy ? `<div class="modal-hint">${tHtml("协议代理：")}<code>${escapeHtml(effectiveProxy)}</code></div>` : ""}
      </div>
      ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
      ${primaryActions}
      ${pasteSection}
      <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
    </div>
  `;
}

function renderRightStage(state: ManagerSnapshot, provider: ProviderInfo): string {
  const switchingKey = effectiveSwitchingKey(state);
  const switchingAcc = switchingKey
    ? state.accounts.find(
        (a) => a.providerId === switchingKey.providerId && a.uuid === switchingKey.uuid
      )
    : undefined;

  if (switchingKey) {
    const targetName = switchingAcc
      ? localizeAccountAlias(switchingAcc.alias)
      : localizeProviderShortName(provider);
    return `
      <main class="right-placeholder">
        <div class="stage-card">
          <div class="stage-logo-orbit">
            <span class="stage-orbit-ring"></span>
            <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
          </div>
          <div class="placeholder-title">${tHtml("正在加载「{0}」", escapeHtml(targetName))}</div>
          <div class="placeholder-desc">${tHtml("首次打开正在渲染 {0} 页面，加载完成后再次切换将瞬间直达…", escapeHtml(localizeProviderShortName(provider)))}</div>
          <div class="progress-track"><div class="progress-bar"></div></div>
        </div>
      </main>
    `;
  }

  if (state.activeAccount?.providerId === "api" || state.activeAccount?.providerId === "cli") {
    const activeExt = (state.externalAgents ?? []).find(
      (e) => e.id === state.activeAccount?.uuid
    );
    if (activeExt) {
      return renderExternalDirectStageCard(state, activeExt, false);
    }
  }

  if (provider.id === "cue" && state.activeAccount?.providerId === "cue") {
    const activeCue = state.accounts.find(
      (a) => a.providerId === "cue" && a.uuid === state.activeAccount?.uuid
    );
    if (activeCue) {
      if (activeCue.authState === "authenticated") {
        return renderNativeDirectStageCard(state, provider, activeCue, false);
      }
      if (state.cueBrowserWaitingUuid === activeCue.uuid) {
        return `
          <main class="right-placeholder">
            <div class="stage-card cue-stage-card" data-cue-uuid="${escapeHtml(activeCue.uuid)}">
              <div class="stage-logo-orbit">
                <span class="stage-orbit-ring"></span>
                <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
              </div>
              <div class="placeholder-title">${tHtml("正在等待系统浏览器完成 Google 授权…")}</div>
              <div class="placeholder-desc">${tHtml("请在默认浏览器中选择 Google 账号并确认返回「AgentMe」，授权完成后将自动接入原生协议单聊。")}</div>
              <div class="progress-track"><div class="progress-bar"></div></div>
              ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
              <div class="cue-stage-actions">
                <button id="cue-cancel-waiting-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("返回登录页")}</button>
                <button id="cue-browser-login-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新打开默认浏览器")}</button>
                <button id="cue-toggle-paste-btn" class="btn" type="button">${tHtml("粘贴 Token")}</button>
              </div>
              ${
                cueShowTokenPaste
                  ? `
                    <div class="cue-token-box">
                      <div class="cue-token-head">
                        <span>${tHtml("粘贴 Cue Token / 回调 URL / Cookie")}</span>
                        <button id="cue-toggle-paste-btn-close" class="mini-link-btn" type="button">${tHtml("收起")}</button>
                      </div>
                      <textarea id="cue-token-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 cue://...token=...、cue_session_id 或 Cookie JSON")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(cueTokenDraft)}</textarea>
                      <div class="cue-token-actions">
                        <button id="cue-import-token-btn" class="btn mini-test-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并写入")}</button>
                      </div>
                    </div>
                  `
                  : ""
              }
              <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(activeCue.providerId)}" data-remove-uuid="${escapeHtml(activeCue.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
            </div>
          </main>
        `;
      }
    }
  }

  if (state.selectedProviderId === "hark") {
    const activeHark = state.accounts.find(
      (a) => a.providerId === "hark" && a.uuid === state.activeAccount?.uuid
    );
    if (activeHark && state.harkBrowserWaitingUuid === activeHark.uuid) {
      return `
        <main class="right-placeholder">
          <div class="stage-card cue-stage-card" data-hark-uuid="${escapeHtml(activeHark.uuid)}">
            <div class="cue-stage-spinner">
              <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
            </div>
            <div class="placeholder-title">${tHtml("正在等待系统浏览器完成授权…")}</div>
            <div class="placeholder-desc">${tHtml("请在默认浏览器中选择登录账号，授权完成后将自动同步会话并返回「AgentMe」。")}</div>
            <div class="progress-track"><div class="progress-bar"></div></div>
            <div class="oauth-waiting-meta">
              <span id="oauth-waiting-elapsed" class="oauth-waiting-elapsed">${escapeHtml(formatOAuthWaitingElapsed())}</span>
            </div>
            <div class="oauth-waiting-hint">${tHtml("若浏览器代理与账号线路不一致或拦截了本地回跳，可直接展开下方手动粘贴 Cookie 完成登录。")}</div>
            ${harkStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(harkStageError))}</div>` : ""}
            <div class="cue-stage-actions">
              <button id="hark-cancel-waiting-btn" class="btn primary" type="button" ${harkStageBusy ? "disabled" : ""}>${tHtml("返回登录页")}</button>
              <button id="hark-reopen-browser-btn" class="btn" type="button" ${harkStageBusy ? "disabled" : ""}>${tHtml("重新打开默认浏览器")}</button>
            </div>
            <details id="hark-cookie-fallback" class="oauth-cookie-details" ${harkCookieDetailsOpen ? "open" : ""}>
              <summary>${tHtml("无法自动回跳？粘贴 Cookie 导入")}</summary>
              <div class="cue-token-box">
                <textarea id="hark-cookie-input" class="modal-textarea compact-cookie-textarea" rows="3" placeholder="${tHtml("粘贴从浏览器复制的 Hark Cookie（Header 字符串或 JSON 数组）")}" ${harkStageBusy ? "disabled" : ""}>${escapeHtml(harkCookieDraft)}</textarea>
                <div class="cue-token-actions">
                  <button id="hark-import-cookie-btn" class="btn mini-test-btn primary" type="button" ${harkStageBusy ? "disabled" : ""}>${harkStageBusy ? t("导入中...") : t("导入 Cookie 并登录")}</button>
                </div>
              </div>
            </details>
            <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(activeHark.providerId)}" data-remove-uuid="${escapeHtml(activeHark.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
          </div>
        </main>
      `;
    }
  }

  if (provider.id === "xiaodou" && state.activeAccount?.providerId === "xiaodou") {
    const activeXd = state.accounts.find(
      (a) => a.providerId === "xiaodou" && a.uuid === state.activeAccount?.uuid
    );
    if (activeXd) {
      if (activeXd.authState === "authenticated") {
        return renderNativeDirectStageCard(state, provider, activeXd, false);
      }
      return `
        <main class="right-placeholder">
          ${renderNativeDirectStageCard(state, provider, activeXd, false)}
        </main>
      `;
    }
  }

  if (provider.id === "dot" && state.activeAccount?.providerId === "dot") {
    const activeDot = state.accounts.find(
      (a) => a.providerId === "dot" && a.uuid === state.activeAccount?.uuid
    );
    if (activeDot) {
      if (activeDot.authState === "authenticated") {
        return renderNativeDirectStageCard(state, provider, activeDot, false);
      }
      return `
        <main class="right-placeholder">
          ${renderNativeDirectStageCard(state, provider, activeDot, false)}
        </main>
      `;
    }
  }

  if (
    (provider.id === "hark" || provider.id === "muse") &&
    state.activeAccount?.providerId === provider.id
  ) {
    const activeAcc = state.accounts.find(
      (a) => a.providerId === provider.id && a.uuid === state.activeAccount?.uuid
    );
    if (usesNativeDirectStage(activeAcc)) {
      return renderNativeDirectStageCard(state, provider, activeAcc!, false);
    }
  }

  if (!provider.enabled) {
    return `
      <main class="right-placeholder">
        <div class="stage-card">
          <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
          <div class="placeholder-title">${tHtml("{0} · 待接入", escapeHtml(localizeProviderName(provider)))}</div>
          <div class="placeholder-desc">${tHtml("首版暂未启用应用内嵌会话。访问官网不会覆盖上次已打开的账号记录。")}</div>
          <button id="stage-open-site-btn" class="btn primary" type="button">${tHtml("打开 {0} 官网", escapeHtml(localizeProviderShortName(provider)))}</button>
        </div>
      </main>
    `;
  }

  if (state.accounts.length === 0) {
    return `
      <main class="right-placeholder">
        ${renderQuickStartCardHtml(state, "desktop")}
      </main>
    `;
  }
  return `
    <main class="right-placeholder">
      <div class="stage-card">
        <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
        <div class="placeholder-title">${escapeHtml(localizeProviderName(provider))}</div>
        <div class="placeholder-desc">${tHtml("从左侧选择一个账号进入对话，或新建账号开启独立隔离登录。")}</div>
        <button id="stage-add-btn" class="btn primary" type="button">${tHtml("+ 新增 {0} 账号", escapeHtml(localizeProviderShortName(provider)))}</button>
      </div>
    </main>
  `;
}

async function openCreateGroupModal(state: ManagerSnapshot): Promise<void> {
  groupMcpServerIdsDraft = [];
  groupMcpAllowedToolsDraft = "";
  await setModal({
    kind: "group",
    nameDraft: t("群聊 {0}", state.groupChats.length + 1),
    selectedMembers: [],
  });
}

async function openEditGroupModal(group: GroupChatRecord): Promise<void> {
  groupMcpServerIdsDraft = [...(group.mcpServerIds ?? [])];
  groupMcpAllowedToolsDraft = (group.mcpAllowedTools ?? []).join(", ");
  await setModal({
    kind: "group",
    group,
    nameDraft: group.name,
    selectedMembers: group.members.map((m) => ({ providerId: m.providerId, uuid: m.uuid })),
  });
}

async function openGroupKnowledgeModal(
  group: GroupChatRecord,
  tab: "context" | "skills" | "roles" | "adapters" = "context"
): Promise<void> {
  await setModal({
    kind: "group-knowledge",
    group,
    tab,
    contextDraft: group.sharedContext ?? "",
    skillsDraft: (group.sharedSkills ?? []).map((s) => ({ ...s })),
    rolesDraft: (group.memberRoles ?? []).map((r) => ({
      member: { ...r.member },
      role: r.role,
      cueAgentUid: r.cueAgentUid ?? null,
    })),
    skillNameDraft: "",
    skillDescDraft: "",
    skillContentDraft: "",
    editingSkillId: null,
    adaptersSnap: null,
    adaptersJsonDraft: "",
    adaptersLoaded: false,
  });
}

async function openExternalAgentsModal(editAgent?: ExternalAgentRecord): Promise<void> {
  const mobile = Boolean(snapshot && isMobilePlatform(snapshot.platform));
  if (mobile && editAgent?.kind === "local_cli") {
    await setModal({
      kind: "external-agents",
      editingId: null,
      formKind: "openai_api",
      nameDraft: "",
      baseUrlDraft: "",
      apiKeyDraft: "",
      modelDraft: "",
      commandDraft: "",
      argsDraft: "",
      workdirDraft: "",
      error: t("移动端暂不支持运行或编辑本地 CLI 智能体，请在桌面端使用"),
    });
    return;
  }
  await setModal({
    kind: "external-agents",
    editingId: editAgent?.id ?? null,
    formKind: mobile ? "openai_api" : (editAgent?.kind ?? "openai_api"),
    nameDraft: editAgent?.name ?? "",
    baseUrlDraft: editAgent?.baseUrl ?? "",
    apiKeyDraft: editAgent?.apiKey ?? "",
    modelDraft: editAgent?.model ?? "",
    commandDraft: editAgent?.command ?? "",
    argsDraft: editAgent ? editAgent.args.join(" ") : "",
    workdirDraft: editAgent?.workdir ?? "",
  });
}

function formatComposerHintText(
  draft: string,
  selectedTargets: AccountKey[],
  members: Array<{ key: AccountKey; alias: string; categoryId: string }>,
  workflowMode: GroupWorkflowMode = "parallel",
  maxRelayHops = 2,
  selectedAutoChannels: Array<{ id: string; label: string }> = []
): string {
  const inline = extractComposerAtMentions(draft, members);
  const modeSuffix =
    workflowMode === "commander"
      ? t(" · 指挥（最多 {0} 轮）", maxRelayHops)
      : workflowMode === "review"
        ? t(" · 评审流（初稿 → 评审 → 定稿）")
        : workflowMode === "a2a_relay"
          ? t(" · A2A接力（最多 {0} 跳）", maxRelayHops)
          : "";
  if (inline.hasMention) {
    if (inline.isAll) {
      return t("检测到 @全体成员：将按排队限流向全员转发{0}", modeSuffix);
    }
    const inlineCats = new Set(
      inline.targets
        .map((tk) => members.find((m) => sameAccountKey(m.key, tk))?.categoryId)
        .filter((x): x is string => Boolean(x))
    );
    const extraAuto = selectedAutoChannels.filter((c) => !inlineCats.has(c.id));
    if (workflowMode === "review") {
      const reviewLabels = [
        ...inline.labels.map((l) => `@${l}`),
        ...extraAuto.map((c) => t("{0}(自动)", c.label)),
      ];
      if (reviewLabels.length >= 2) {
        return t("检测到正文 @，评审流顺序：{0}", formatReviewStageChain(reviewLabels));
      }
    }
    if (extraAuto.length > 0) {
      return t("检测到正文 @{0}：将同时转发给 {1}{2}", inline.labels.join("、@"), extraAuto
        .map((c) => t("{0}(自动选号)", c.label))
        .join("、"), modeSuffix);
    }
    return t("检测到正文 @{0}：将仅转发给被提及成员{1}", inline.labels.join("、@"), modeSuffix);
  }
  const hasExplicit = selectedTargets.length > 0;
  const hasAuto = selectedAutoChannels.length > 0;
  if (hasExplicit || hasAuto) {
    const parts: string[] = [];
    for (const t of selectedTargets) {
      parts.push(
        `@${members.find((m) => sameAccountKey(m.key, t))?.alias ?? t.uuid.slice(0, 6)}`
      );
    }
    for (const ac of selectedAutoChannels) {
      parts.push(t("{0}(自动按额度选号)", ac.label));
    }
    if (workflowMode === "review" && parts.length >= 2) {
      return t("评审流顺序：{0}", formatReviewStageChain(parts));
    }
    return t("仅向 {0} 发送{1}", parts.join("、"), modeSuffix);
  }
  if (workflowMode === "commander") {
    return t("指挥模式：默认由指挥拆解任务并并行派发给其他成员执行，完成后自动汇总验收（最多 {0} 轮）；可用 @ 手动直达指定成员", maxRelayHops);
  }
  if (workflowMode === "review") {
    return t("评审流模式：按成员顺序串行执行（初稿 → 交叉评审 → 综合定稿）；按顺序点选上方成员或在正文按顺序 @ 可自定义先后顺序");
  }
  if (workflowMode === "a2a_relay") {
    return t("A2A 接力模式：成员回复正文包含 @成员 将自动触发下一跳（上限 {0} 跳）", maxRelayHops);
  }
  return t("向全体成员发送（输入 @ 可点名，Enter 发送，Shift+Enter 换行）");
}

function renderGroupRightStage(state: ManagerSnapshot): string {
  const activeGroup = state.activeGroupId
    ? state.groupChats.find((g) => g.id === state.activeGroupId)
    : undefined;

  if (!activeGroup) {
    return `
      <main class="right-placeholder">
        <div class="stage-card">
          <div class="stage-logo-tile group-stage-icon">${ICON_GROUP}</div>
          <div class="placeholder-title">${tHtml("创建你的跨服务 AI 群聊")}</div>
          <div class="placeholder-desc">${tHtml("可将 Muse、Hark、Momo、Cue 等网页账号与 OpenAI API、本地 CLI 加入同一群聊，支持并行、评审流、A2A 接力与独立会话绑定。")}</div>
          <div class="stage-card-actions">
            <button id="stage-create-group-btn" class="btn primary" type="button">${tHtml("+ 创建群聊")}</button>
          </div>
        </div>
      </main>
    `;
  }

  const workflowMode: GroupWorkflowMode = activeGroup.workflowMode ?? "parallel";
  const maxRelayHops = activeGroup.maxRelayHops ?? 2;
  const draftVal = groupDrafts[activeGroup.id] ?? "";
  const selectedTargets = (groupTargets[activeGroup.id] ?? []).filter((t) =>
    activeGroup.members.some((m) => sameAccountKey(m, t))
  );
  const memberEntries = activeGroup.members.map((m) => {
    const meta = resolveMemberMeta(state, m);
    const isNeedsAuth = activeGroup.messages.some(
      (msg) =>
        msg.status === "needs_auth" && msg.sender && sameAccountKey(msg.sender, m)
    );
    const isBusy = activeGroup.messages.some(
      (msg) =>
        (msg.status === "queued" || msg.status === "sending" || msg.status === "streaming") &&
        msg.sender &&
        sameAccountKey(msg.sender, m)
    );
    const hasBinding = !meta.isExternal && Boolean(
      (activeGroup.threadBindings ?? []).some((tb) => sameAccountKey(tb.member, m))
    );
    return {
      key: m,
      isExternal: meta.isExternal,
      acc: meta.acc,
      ext: meta.ext,
      providerShort: meta.providerShort,
      alias: meta.alias,
      loggedOut: meta.loggedOut,
      warm: meta.warm,
      isNeedsAuth,
      isBusy,
      hasBinding,
    };
  });

  const targetCategories = groupByMemberCategory(
    state,
    memberEntries.filter((m) => !m.loggedOut)
  );
  const explicitTargetCats = new Set(
    selectedTargets.map((t) => resolveMemberCategory(state, t).id)
  );
  const selectedAutoIds = (groupAutoChannels[activeGroup.id] ?? []).filter(
    (catId) =>
      !explicitTargetCats.has(catId) &&
      targetCategories.some((c) => c.id === catId && c.items.length >= 2)
  );
  if ((groupAutoChannels[activeGroup.id] ?? []).length !== selectedAutoIds.length) {
    groupAutoChannels[activeGroup.id] = selectedAutoIds;
  }
  const selectedAutoChannels = selectedAutoIds
    .map((id) => {
      const cat = targetCategories.find((c) => c.id === id);
      return cat ? { id: cat.id, label: cat.label } : null;
    })
    .filter((x): x is { id: string; label: string } => Boolean(x));

  const groupAliasCounts = new Map<string, number>();
  for (const m of memberEntries) {
    const k = m.alias.trim().toLowerCase();
    groupAliasCounts.set(k, (groupAliasCounts.get(k) ?? 0) + 1);
  }
  const memberAliases = buildGroupMemberAliases(state, activeGroup, memberEntries);
  const composerMembers = memberEntries.map((m) => ({
    key: m.key,
    alias: m.alias,
    providerShort: memberProviderTag(m.key.providerId),
    categoryId: resolveMemberCategory(state, m.key).id,
  }));
  const targetHint = formatComposerHintText(
    draftVal,
    selectedTargets,
    composerMembers,
    workflowMode,
    maxRelayHops,
    selectedAutoChannels
  );
  const knowledgeCount =
    (activeGroup.sharedContext?.trim() ? 1 : 0) +
    (activeGroup.sharedSkills ?? []).filter((s) => s.enabled).length;
  const canPinRound = Boolean(getLatestRoundCompletedReplies(state, activeGroup));

  const groupQ = groupSearchQuery.trim().toLowerCase();
  const visibleGroupMessages = groupQ
    ? activeGroup.messages.filter(
        (m) =>
          m.content.toLowerCase().includes(groupQ) ||
          (m.senderName ?? "").toLowerCase().includes(groupQ)
      )
    : activeGroup.messages;

  const heroMemberChipsHtml = memberEntries
    .map((m) => {
      const avUrl = resolveAccountAvatarUrl(m.acc);
      const ch = Array.from((m.alias || "A").trim())[0]?.toUpperCase() || "A";
      const jumpAttr = m.isExternal
        ? `data-open-ext-agent-id="${escapeHtml(m.key.uuid)}"`
        : `data-jump-provider="${escapeHtml(m.key.providerId)}" data-jump-uuid="${escapeHtml(m.key.uuid)}"`;
      return `
        <button class="wx-group-hero-chip" ${jumpAttr} type="button" title="${tHtml("进入 {0}", escapeHtml(m.alias))}">
          <span class="wx-group-hero-chip-av">${avUrl ? `<img src="${escapeHtml(avUrl)}" alt="" />` : escapeHtml(ch)}</span>
          <span>${escapeHtml(m.alias)}</span>
        </button>
      `;
    })
    .join("");

  const headerAvatarStackHtml =
    memberEntries.length > 0
      ? `<div class="wx-group-hdr-avatars">${memberEntries
          .slice(0, 4)
          .map((m) => {
            const avUrl = resolveAccountAvatarUrl(m.acc);
            const ch = Array.from((m.alias || "A").trim())[0]?.toUpperCase() || "A";
            return `<span class="wx-group-hdr-av" title="${escapeHtml(m.alias)}">${avUrl ? `<img src="${escapeHtml(avUrl)}" alt="" />` : escapeHtml(ch)}</span>`;
          })
          .join("")}${memberEntries.length > 4 ? `<span class="wx-group-hdr-av more">+${memberEntries.length - 4}</span>` : ""}</div>`
      : "";

  let prevGroupMsgMs: number | null = null;
  const msgsHtml =
    activeGroup.messages.length === 0
      ? `
        <div class="wx-group-hero">
          <div class="wx-group-hero-title">${escapeHtml(activeGroup.name)}</div>
          <div class="wx-group-hero-sub">${tHtml("输入 @ 点名特定成员 · 输入 / 调出提示词模板")}</div>
          ${heroMemberChipsHtml ? `<div class="wx-group-hero-members">${heroMemberChipsHtml}</div>` : ""}
          <div class="wx-group-mode-grid">
            <button class="wx-group-mode-card ${workflowMode === "parallel" ? "active" : ""}" data-workflow-mode="parallel" type="button">
              <div class="wx-group-mode-head">
                <span class="wx-group-mode-name">${tHtml("并行")}</span>
                <span class="wx-group-mode-dot"></span>
              </div>
              <div class="wx-group-mode-desc">${tHtml("同时发给所有成员各自作答，适合横向对比多个 AI 的观点。")}</div>
            </button>
            <button class="wx-group-mode-card ${workflowMode === "review" ? "active" : ""}" data-workflow-mode="review" type="button">
              <div class="wx-group-mode-head">
                <span class="wx-group-mode-name">${tHtml("评审")}</span>
                <span class="wx-group-mode-dot"></span>
              </div>
              <div class="wx-group-mode-desc">${tHtml("按顺序串行接棒：初稿 → 交叉评审 → 综合定稿，输出更稳。")}</div>
            </button>
            <button class="wx-group-mode-card ${workflowMode === "a2a_relay" ? "active" : ""}" data-workflow-mode="a2a_relay" type="button">
              <div class="wx-group-mode-head">
                <span class="wx-group-mode-name">${tHtml("接力")}</span>
                <span class="wx-group-mode-dot"></span>
              </div>
              <div class="wx-group-mode-desc">${tHtml("成员回复中带 @某成员 时自动传给下一位继续接力处理。")}</div>
            </button>
            <button class="wx-group-mode-card ${workflowMode === "commander" ? "active" : ""}" data-workflow-mode="commander" type="button">
              <div class="wx-group-mode-head">
                <span class="wx-group-mode-name">${tHtml("指挥")}</span>
                <span class="wx-group-mode-dot"></span>
              </div>
              <div class="wx-group-mode-desc">${tHtml("指定 1 位主控拆解任务、并行派活给其他成员并汇总验收。")}</div>
            </button>
          </div>
        </div>
      `
      : visibleGroupMessages.length === 0
        ? `
          <div class="group-empty-chat">
            <div class="group-empty-title">${tHtml("未找到匹配消息")}</div>
            <div class="group-empty-desc">${tHtml("关键词「{0}」无命中结果。", escapeHtml(groupSearchQuery))}</div>
          </div>
        `
        : (() => {
            const groupWindowKey = `group:${activeGroup.id}`;
            const groupLimit = getChatRenderLimit(groupWindowKey, visibleGroupMessages);
            const pagedGroupMessages =
              !groupQ && visibleGroupMessages.length > groupLimit
                ? visibleGroupMessages.slice(-groupLimit)
                : visibleGroupMessages;
            const hiddenGroupCount = visibleGroupMessages.length - pagedGroupMessages.length;
            const loadMoreGroupHtml =
              hiddenGroupCount > 0
                ? `<div class="chat-load-more-row"><button class="chat-load-more-btn" data-chat-load-more="${escapeHtml(groupWindowKey)}" type="button">${tHtml("加载更早消息（剩余 {0} 条）", hiddenGroupCount)}</button></div>`
                : "";
            const renderGroupSingleMsgHtml = (msg: GroupChatMessage): string => {
            const showTimeDivider = shouldShowChatTimeDivider(prevGroupMsgMs, msg.createdAtMs);
            prevGroupMsgMs = msg.createdAtMs;
            const timeDividerHtml = showTimeDivider
              ? `<div class="chat-time-divider"><span>${escapeHtml(formatChatDividerTime(msg.createdAtMs))}</span></div>`
              : "";
            if (msg.role === "user") {
              const targetSummary =
                !msg.content.includes("@") &&
                msg.targets.length > 0 &&
                msg.targets.length < activeGroup.members.length
                  ? `<div class="group-msg-targets">@${msg.targets
                      .map((t) => {
                        const meta = resolveMemberMeta(state, t);
                        const isDup =
                          (groupAliasCounts.get(meta.alias.trim().toLowerCase()) ?? 0) > 1;
                        return isDup
                          ? `${meta.alias}(${memberProviderTag(t.providerId)})`
                          : meta.alias;
                      })
                      .map(escapeHtml)
                      .join(" · @")}</div>`
                  : "";
              const userMediaHtml = renderMessageMediaHtml(msg.media ?? [], isMobilePlatform(state.platform));
              const userTextHtml = msg.content.trim()
                ? `<div class="group-msg-text md-rendered">${highlightSearchMatchesInHtml(renderMessageTextWithMentions(msg.content, memberAliases), groupSearchQuery)}</div>`
                : !userMediaHtml
                  ? `<div class="group-msg-text md-rendered"></div>`
                  : "";
              return `
                ${timeDividerHtml}
                <div class="group-msg user" data-msg-id="${escapeHtml(msg.id)}">
                  <div class="group-msg-user-col">
                    <div class="group-bubble user">
                      ${targetSummary}
                      ${userTextHtml}
                      ${userMediaHtml}
                      <div class="group-save-ctx-wrap">
                        <button class="group-pin-icon-btn" data-copy-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("复制消息")}" aria-label="${tHtml("复制消息")}" type="button">${ICON_COPY}</button>
                        <button class="group-pin-icon-btn" data-save-note-group-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("存到笔记本")}" aria-label="${tHtml("存到笔记本")}" type="button">${ICON_NOTEBOOK_SM}</button>
                        <button class="group-pin-icon-btn" data-pin-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("沉淀到共享上下文")}" aria-label="${tHtml("沉淀到共享上下文")}" type="button">${ICON_PIN}</button>
                      </div>
                    </div>
                  </div>
                  ${renderUserAvatarHtml()}
                </div>
              `;
            }

            const senderKey = msg.sender;
            const meta = senderKey ? resolveMemberMeta(state, senderKey) : null;
            const senderDisplayName = resolveGroupMessageSenderName(state, msg);
            const jumpAttrs = senderKey
              ? meta?.isExternal
                ? `data-open-ext-agent-id="${escapeHtml(senderKey.uuid)}"`
                : `data-jump-provider="${escapeHtml(senderKey.providerId)}" data-jump-uuid="${escapeHtml(senderKey.uuid)}"`
              : "";
            const statusPill =
              msg.status === "queued"
                ? `<span class="group-status-pill queued">${tHtml("候场中")}</span>`
                : msg.status === "sending"
                  ? `<span class="group-status-pill sending">${tHtml("思考中…")}</span>`
                  : msg.status === "streaming"
                    ? `<span class="group-status-pill streaming">${tHtml("输入中…")}</span>`
                    : msg.status === "waiting_approval"
                      ? `<span class="group-status-pill warn">${tHtml("待交互确认")}</span>`
                      : msg.status === "needs_auth"
                        ? `<span class="group-status-pill warn">${tHtml("需重新登录")}</span>`
                        : msg.status === "error"
                          ? `<span class="group-status-pill err">${tHtml("发送受阻")}</span>`
                          : "";
            const stagePill = msg.stageLabel
              ? `<span class="group-stage-pill">${escapeHtml(msg.stageLabel)}</span>`
              : "";

            const mediaItems = msg.media ?? [];
            const mediaHtml = renderMessageMediaHtml(mediaItems, isMobilePlatform(state.platform));

            const hasNoteActions = (msg.noteActions?.length ?? 0) > 0;
            const displayGroupContent = hasNoteActions
              ? stripNoteActionBlocksForDisplay(msg.content)
              : msg.content;
            const noteActionsHtml = renderAiNoteActionsHtml(
              state,
              "group",
              activeGroup.id,
              msg
            );
            const bodyContent =
              displayGroupContent.trim() || mediaHtml
                ? `${displayGroupContent.trim() ? `<div class="group-msg-text md-rendered">${renderCollapsibleAssistantMarkdown(displayGroupContent, { messageId: msg.id, memberAliases, expandedIds: expandedMessageIds, searchQuery: groupSearchQuery })}</div>` : ""}${mediaHtml}`
                : hasNoteActions
                  ? ""
                  : msg.status === "queued"
                    ? `<div class="group-msg-pending">${tHtml("正在协调成员次序，稍后接入发言…")}</div>`
                    : msg.status === "sending"
                      ? `<div class="group-msg-pending">${tHtml("已收到问题，正在组织思路…")}</div>`
                      : msg.status === "streaming"
                        ? `<div class="group-msg-pending">${tHtml("正在输入回复内容…")}</div>`
                        : "";

            const canSyncReply = Boolean(
              !isMobilePlatform(state.platform) &&
                senderKey &&
                !meta?.isExternal &&
                msg.status !== "queued" &&
                msg.status !== "sending" &&
                msg.status !== "streaming"
            );
            const isSyncing = syncingMsgIds.has(msg.id);
            const syncBtnHtml = canSyncReply
              ? `<button class="group-pin-icon-btn ${isSyncing ? "is-spinning" : ""}" data-sync-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("同步最新回复（不重发）")}" aria-label="${tHtml("同步最新回复")}" type="button" ${isSyncing ? "disabled" : ""}>${ICON_REFRESH}</button>`
              : "";
            const pinBtnHtml = msg.content.trim()
              ? `<button class="group-pin-icon-btn" data-pin-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("沉淀到共享上下文")}" aria-label="${tHtml("沉淀到共享上下文")}" type="button">${ICON_PIN}</button>`
              : "";
            const copyBtnHtml = msg.content.trim()
              ? `<button class="group-pin-icon-btn" data-copy-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("复制消息")}" aria-label="${tHtml("复制消息")}" type="button">${ICON_COPY}</button><button class="group-pin-icon-btn" data-save-note-group-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("存到笔记本")}" aria-label="${tHtml("存到笔记本")}" type="button">${ICON_NOTEBOOK_SM}</button>`
              : "";
            const pinHoverAction =
              syncBtnHtml || pinBtnHtml || copyBtnHtml
                ? `<div class="group-save-ctx-wrap ${isSyncing ? "is-active" : ""}">${copyBtnHtml}${syncBtnHtml}${pinBtnHtml}</div>`
                : "";

            const groupApprovalCard =
              msg.status === "waiting_approval" && msg.pendingApproval
                ? (() => {
                    const ap = msg.pendingApproval;
                    const inputMode = ap.inputMode;
                    const draftInputVal = groupApprovalInputDrafts[msg.id] ?? "";
                    const defaultPh =
                      inputMode === "password"
                        ? t("请输入密码或口令（不会保存到记录）")
                        : t("请输入内容后继续");
                    const inputHtml = inputMode
                      ? `<input id="group-approval-input-${escapeHtml(msg.id)}" class="modal-input group-approval-input" type="${inputMode === "password" ? "password" : "text"}" data-group-approval-input="${escapeHtml(msg.id)}" placeholder="${escapeHtml(ap.inputPlaceholder ? tBackend(ap.inputPlaceholder) : defaultPh)}" value="${escapeHtml(draftInputVal)}" autocomplete="off" />`
                      : "";
                    return `
                      <div class="direct-approval-card">
                        <div class="direct-approval-title">${inputMode ? tHtml("需要输入信息继续") : tHtml("需要授权确认")}</div>
                        <div class="direct-approval-summary">${escapeHtml(ap.summary)}</div>
                        ${inputHtml}
                        <div class="direct-approval-actions">
                          ${ap.options
                            .map(
                              (opt) =>
                                `<button class="btn mini-test-btn ${opt.destructive ? "danger-outline" : "primary"}" data-group-approve-msg-id="${escapeHtml(msg.id)}" data-group-approve-decision="${escapeHtml(opt.decision)}" type="button">${escapeHtml(opt.label)}</button>`
                            )
                            .join("")}
                          ${senderKey && !meta?.isExternal ? `<button class="btn mini-test-btn" type="button" ${jumpAttrs}>${tHtml("切回网页端")}</button>` : ""}
                        </div>
                      </div>
                    `;
                  })()
                : "";

            const authCard =
              msg.status === "needs_auth"
                ? `
                  <div class="group-auth-card">
                    <span>${escapeHtml(msg.error ? tBackend(msg.error) : t("检测到安全授权弹窗，请切到该账号确认后重试"))}</span>
                    <div class="group-error-ops">
                      <button class="mini-btn primary-text" data-retry-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("重试")}</button>
                      ${canSyncReply ? `<button class="mini-btn" data-sync-msg-id="${escapeHtml(msg.id)}" type="button" ${isSyncing ? "disabled" : ""}>${isSyncing ? t("同步中…") : t("同步回复")}</button>` : ""}
                      ${senderKey ? `<button class="mini-btn warn-btn" type="button" ${jumpAttrs}>${tHtml("前往该账号授权 →")}</button>` : ""}
                    </div>
                  </div>
                `
                : msg.status === "error" && msg.error
                  ? `
                    <div class="group-error-box">
                      <span>${escapeHtml(tBackend(msg.error))}</span>
                      <div class="group-error-ops">
                        <button class="mini-btn primary-text" data-retry-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("重试")}</button>
                        ${canSyncReply ? `<button class="mini-btn" data-sync-msg-id="${escapeHtml(msg.id)}" type="button" ${isSyncing ? "disabled" : ""}>${isSyncing ? t("同步中…") : t("同步回复")}</button>` : ""}
                        ${senderKey ? `<button class="mini-btn" type="button" ${jumpAttrs}>${meta?.isExternal ? t("检查配置") : t("前往查看")}</button>` : ""}
                      </div>
                    </div>
                  `
                  : "";

            return `
              ${timeDividerHtml}
              <div class="group-msg assistant" data-msg-id="${escapeHtml(msg.id)}">
                <button class="group-msg-avatar-btn" type="button" title="${meta?.isExternal ? t("点击编辑「{0}」配置", escapeHtml(senderDisplayName)) : t("点击切换到「{0}」原生会话页", escapeHtml(senderDisplayName))}" ${jumpAttrs}>
                  ${renderMemberAvatarNode(state, meta?.acc, senderDisplayName, "", meta?.ext?.kind)}
                </button>
                <div class="group-msg-col">
                  <div class="group-msg-head">
                    <span class="group-msg-name">${escapeHtml(senderDisplayName)}</span>
                    ${meta ? `<span class="group-provider-tag">${escapeHtml(meta.providerShort)}</span>` : ""}
                    ${msg.autoRoutedChannel ? `<span class="group-auto-pill" title="${tHtml("由渠道按剩余额度自动选号")}">${tHtml("自动选号")}</span>` : ""}
                    ${stagePill}
                    ${statusPill}
                    ${
                      msg.status === "queued" || msg.status === "sending" || msg.status === "streaming"
                        ? `<button class="mini-link-btn group-msg-stop-btn" data-group-stop-group="${escapeHtml(activeGroup.id)}" data-group-stop-msg="${escapeHtml(msg.id)}" type="button">${tHtml("停止")}</button>`
                        : ""
                    }
                  </div>
                  <div class="group-bubble assistant ${msg.status === "needs_auth" || msg.status === "waiting_approval" ? "needs-auth" : msg.status === "error" ? "has-error" : ""}">
                    ${bodyContent}
                    ${noteActionsHtml}
                    ${groupApprovalCard}
                    ${authCard}
                    ${pinHoverAction}
                  </div>
                </div>
              </div>
            `;
            };

            const compareModeOn = Boolean(groupCompareModeByGroup.get(activeGroup.id));
            if (!compareModeOn) {
              return loadMoreGroupHtml + pagedGroupMessages.map(renderGroupSingleMsgHtml).join("");
            }

            const renderedChunks: string[] = [];
            let idx = 0;
            while (idx < pagedGroupMessages.length) {
              const cur = pagedGroupMessages[idx];
              if (cur.role !== "assistant") {
                renderedChunks.push(renderGroupSingleMsgHtml(cur));
                idx += 1;
                continue;
              }
              const run: GroupChatMessage[] = [];
              while (idx < pagedGroupMessages.length && pagedGroupMessages[idx].role === "assistant") {
                run.push(pagedGroupMessages[idx]);
                idx += 1;
              }
              if (run.length < 2) {
                renderedChunks.push(renderGroupSingleMsgHtml(run[0]));
                continue;
              }
              const showTimeDivider = shouldShowChatTimeDivider(prevGroupMsgMs, run[0].createdAtMs);
              prevGroupMsgMs = run[run.length - 1].createdAtMs;
              const dividerHtml = showTimeDivider
                ? `<div class="chat-time-divider"><span>${escapeHtml(formatChatDividerTime(run[0].createdAtMs))}</span></div>`
                : "";
              const cardsHtml = run
                .map((msg) => {
                  const senderKey = msg.sender;
                  const meta = senderKey ? resolveMemberMeta(state, senderKey) : null;
                  const senderName = resolveGroupMessageSenderName(state, msg);
                  const isActive =
                    msg.status === "queued" || msg.status === "sending" || msg.status === "streaming";
                  const isCollapsed = collapsedCompareCardIds.has(msg.id);
                  const hasNoteActions = (msg.noteActions?.length ?? 0) > 0;
                  const displayContent = hasNoteActions
                    ? stripNoteActionBlocksForDisplay(msg.content)
                    : msg.content;
                  const bodyHtml = displayContent.trim()
                    ? `<div class="group-msg-text md-rendered">${renderCollapsibleAssistantMarkdown(displayContent, { messageId: msg.id, memberAliases, expandedIds: expandedMessageIds, searchQuery: groupSearchQuery })}</div>`
                    : isActive
                      ? `<div class="group-msg-pending">${tHtml("正在输入回复内容…")}</div>`
                      : msg.error
                        ? `<div class="group-error-box"><span>${escapeHtml(tBackend(msg.error))}</span></div>`
                        : "";
                  return `
                    <article class="group-compare-card ${isCollapsed ? "is-collapsed" : ""}" data-msg-id="${escapeHtml(msg.id)}">
                      <div class="group-compare-card-head">
                        <div class="group-compare-card-ident">
                          ${renderMemberAvatarNode(state, meta?.acc, senderName, "mini", meta?.ext?.kind)}
                          <span class="group-compare-card-name">${escapeHtml(senderName)}</span>
                          ${meta ? `<span class="group-provider-tag">${escapeHtml(meta.providerShort)}</span>` : ""}
                        </div>
                        <div class="group-compare-card-ops">
                          ${
                            isActive
                              ? `<button class="mini-link-btn group-msg-stop-btn" data-group-stop-group="${escapeHtml(activeGroup.id)}" data-group-stop-msg="${escapeHtml(msg.id)}" type="button">${tHtml("停止")}</button>`
                              : ""
                          }
                          <button class="mini-link-btn" data-compare-collapse-msg="${escapeHtml(msg.id)}" type="button">${isCollapsed ? tHtml("展开卡片") : tHtml("收起卡片")}</button>
                        </div>
                      </div>
                      <div class="group-compare-card-body">${bodyHtml}</div>
                      ${
                        msg.content.trim()
                          ? `<div class="group-compare-card-foot">
                               <button class="mini-btn primary" data-adopt-group-conclusion-ctx="${escapeHtml(activeGroup.id)}" data-adopt-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("采纳为结论")}</button>
                               <button class="mini-btn" data-adopt-group-conclusion-note="${escapeHtml(activeGroup.id)}" data-adopt-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("存笔记")}</button>
                               <button class="mini-link-btn" data-copy-group-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("复制")}</button>
                             </div>`
                          : ""
                      }
                    </article>
                  `;
                })
                .join("");
              renderedChunks.push(`${dividerHtml}<div class="group-compare-grid">${cardsHtml}</div>`);
            }
            return loadMoreGroupHtml + renderedChunks.join("");
          })();

  const isMobile = isMobilePlatform(state.platform);
  const selectedTargetLabel =
    selectedTargets.length === 0 && selectedAutoChannels.length === 0
      ? t("全体成员")
      : selectedTargets.length + selectedAutoChannels.length === 1
        ? selectedTargets[0]
          ? `@${resolveMemberMeta(state, selectedTargets[0]).alias}`
          : t("{0}(自动)", selectedAutoChannels[0].label)
        : t("已选 {0} 项", selectedTargets.length + selectedAutoChannels.length);
  const desktopTargetChipsHtml = targetCategories
    .map((cat) => {
      const allCatSelected =
        cat.items.length > 0 &&
        cat.items.every((m) => selectedTargets.some((t) => sameAccountKey(t, m.key)));
      const isAutoActive = selectedAutoIds.includes(cat.id);
      const autoBtnHtml =
        cat.items.length >= 2
          ? `<button class="group-target-chip target-auto-chip ${isAutoActive ? "active" : ""}" data-group-target-auto="${escapeHtml(cat.id)}" type="button">${tHtml("自动")}</button>`
          : "";
      return `
        <div class="target-category-group">
          <button class="target-category-badge ${allCatSelected || isAutoActive ? "active" : ""}" data-group-target-cat="${escapeHtml(cat.id)}" title="${escapeHtml(cat.label)}" type="button">${renderCategoryIcon(state, cat)}</button>
          <div class="target-category-items">
            ${autoBtnHtml}
            ${cat.items
              .map((m) => {
                const selectedIdx = selectedTargets.findIndex((t) => sameAccountKey(t, m.key));
                const activeTarget = selectedIdx >= 0;
                const orderPrefix = workflowMode === "review" && activeTarget ? `${selectedIdx + 1}·` : "";
                return `<button class="group-target-chip ${activeTarget ? "active" : ""}" data-group-target-provider="${escapeHtml(m.key.providerId)}" data-group-target-uuid="${escapeHtml(m.key.uuid)}" type="button">${orderPrefix}@${escapeHtml(m.alias)}</button>`;
              })
              .join("")}
          </div>
        </div>
      `;
    })
    .join("");

  const desktopGroupImChannels = (state.settings.imChannels ?? []).filter(
    (c) => c.enabled && c.targetKind === "group" && c.targetGroupId === activeGroup.id
  );
  const desktopImBadgesHtml = desktopGroupImChannels
    .map((ch) => {
      const lbl = ch.kind === "wechat_ilink" ? t("微信 · 已接入") : t("QQ · 已接入");
      return `<button class="im-group-badge-btn" data-open-im-settings="1" type="button" title="${escapeHtml(ch.name)}">${escapeHtml(lbl)}</button>`;
    })
    .join("");
  const hasActiveGroupTurns = activeGroup.messages.some(
    (m) => m.status === "queued" || m.status === "sending" || m.status === "streaming"
  );
  let hasParallelCompareRounds = false;
  for (let i = 1; i < activeGroup.messages.length; i += 1) {
    if (
      activeGroup.messages[i].role === "assistant" &&
      activeGroup.messages[i - 1].role === "assistant"
    ) {
      hasParallelCompareRounds = true;
      break;
    }
  }
  const compareModeActive = Boolean(groupCompareModeByGroup.get(activeGroup.id));
  const stopRoundBtnHtml = hasActiveGroupTurns
    ? `<button class="wx-hdr-btn danger" data-group-stop-round="${escapeHtml(activeGroup.id)}" type="button">${tHtml("停止本轮")}</button>`
    : "";
  const compareToggleBtnHtml = hasParallelCompareRounds
    ? `<button class="wx-hdr-btn ${compareModeActive ? "active" : ""}" data-group-toggle-compare="${escapeHtml(activeGroup.id)}" type="button">${compareModeActive ? tHtml("列表视图") : tHtml("并排对比")}</button>`
    : "";

  const desktopHeaderHtml = `
    <div class="group-chat-header wx-group-header" data-wx-drag="1">
      <div class="group-header-main" data-wx-drag="1">
        <div class="group-header-title-row" data-wx-drag="1">
          ${headerAvatarStackHtml}
          <h2 class="group-chat-title">${escapeHtml(activeGroup.name)}</h2>
          <span class="wx-group-count-pill">${tHtml("{0} 位成员", activeGroup.members.length)}</span>
          ${desktopImBadgesHtml}
        </div>
      </div>
      <div class="group-header-actions wx-group-hdr-ops">
        ${stopRoundBtnHtml}
        ${compareToggleBtnHtml}
        <div class="export-menu-wrap">
          <button id="group-export-menu-btn" class="wx-hdr-btn icon-only ${openExportMenuKind === "group" ? "active" : ""}" type="button" title="${tHtml("导出对话（Markdown / PDF / 长图）")}" ${activeGroup.messages.length === 0 ? "disabled" : ""}>${ICON_EXPORT}</button>
          ${
            openExportMenuKind === "group"
              ? `<div class="export-menu-popover" role="menu">
                   <button class="export-menu-item" data-export-chat-fmt="md" data-export-chat-scope="group" type="button">${tHtml("导出 Markdown (.md)")}</button>
                   <button class="export-menu-item" data-export-chat-fmt="pdf" data-export-chat-scope="group" type="button">${tHtml("导出 PDF (打印)")}</button>
                   <button class="export-menu-item" data-export-chat-fmt="png" data-export-chat-scope="group" type="button">${tHtml("生成分享长图 (PNG)")}</button>
                 </div>`
              : ""
          }
        </div>
        <button id="group-search-toggle-btn" class="wx-hdr-btn icon-only ${groupSearchOpen ? "active" : ""}" type="button" title="${tHtml("搜索群聊消息")}">${ICON_SEARCH}</button>
        <button id="group-archive-note-btn" class="wx-hdr-btn" type="button" title="${tHtml("将最近一轮群聊结论归档到笔记本")}" ${canPinRound ? "" : "disabled"}>${tHtml("归档结论")}</button>
        <button id="group-knowledge-btn" class="wx-hdr-btn ${knowledgeCount > 0 ? "active" : ""}" type="button" title="${tHtml("共享上下文与技能")}">${tHtml("知识库{0}", knowledgeCount > 0 ? ` (${knowledgeCount})` : "")}</button>
      </div>
    </div>
  `;

  const commanderMember =
    (activeGroup.commander &&
      activeGroup.members.find((m) => sameAccountKey(m, activeGroup.commander!))) ??
    activeGroup.members[0] ??
    null;
  const commanderMetas = activeGroup.members.map((m) => ({
    member: m,
    meta: resolveMemberMeta(state, m),
  }));
  const commanderLabelCounts = new Map<string, number>();
  for (const { meta } of commanderMetas) {
    const labelKey = `${meta.providerShort}::${meta.alias}`;
    commanderLabelCounts.set(labelKey, (commanderLabelCounts.get(labelKey) ?? 0) + 1);
  }
  const commanderSelectHtml =
    workflowMode === "commander" && activeGroup.members.length > 0
      ? `<select id="group-commander-select" class="workflow-commander-select" title="${tHtml("指定群聊指挥")}">
          ${commanderMetas
            .map(({ member: m, meta }) => {
              const val = `${m.providerId}::${m.uuid}`;
              const selected = commanderMember ? sameAccountKey(m, commanderMember) : false;
              const labelKey = `${meta.providerShort}::${meta.alias}`;
              const hasDuplicate = (commanderLabelCounts.get(labelKey) ?? 0) > 1;
              const label = hasDuplicate
                ? `[${meta.providerShort}] ${meta.alias} (${m.uuid.slice(0, 6)})`
                : `[${meta.providerShort}] ${meta.alias}`;
              return `<option value="${escapeHtml(val)}" ${selected ? "selected" : ""}>${tHtml("指挥：{0}", escapeHtml(label))}</option>`;
            })
            .join("")}
        </select>`
      : "";

  const harkWorkflowHint =
    workflowMode === "commander" && commanderMember?.providerId === "hark"
      ? t("提示：Hark 对多角色/指挥指令较敏感，偶发拒答；建议优先选 Muse / Cue / API 做指挥，如遇拒答可点「新话题」或切换指挥。")
      : workflowMode === "a2a_relay" && activeGroup.members.some((m) => m.providerId === "hark")
        ? t("提示：当前群含 Hark 成员，接力模式已自动跳过向 Hark 注入接力指令以避免拒答（Hark 仍可作为终点回复）。")
        : "";
  const harkWorkflowHintHtml = harkWorkflowHint
    ? `<div class="workflow-hark-hint">${escapeHtml(harkWorkflowHint)}</div>`
    : "";

  const mobileHeaderHtml = `
    <div class="group-chat-header wx-mob-group-header">
      <div class="wx-mob-group-top-row">
        <div class="wx-mob-group-left">
          <button id="mobile-group-back-btn" class="ghost-icon-btn mobile-chat-back-btn" type="button" title="${tHtml("返回消息列表")}">←</button>
          <h2 class="group-chat-title wx-mob-group-title">${escapeHtml(activeGroup.name)}</h2>
          <span class="wx-group-count-txt">(${activeGroup.members.length})</span>
        </div>
        <div class="wx-mob-group-right">
          ${stopRoundBtnHtml}
          ${compareToggleBtnHtml}
          <button id="group-search-toggle-btn" class="wx-hdr-btn icon-only ${groupSearchOpen ? "active" : ""}" type="button" title="${tHtml("搜索群聊消息")}">${ICON_SEARCH}</button>
          <button id="mobile-group-tools-toggle-btn" class="wx-hdr-btn icon-only ${mobileGroupToolsOpen ? "active" : ""}" type="button" title="${tHtml("群成员与工具")}">${ICON_MORE_DOTS}</button>
        </div>
      </div>
      ${
        mobileGroupToolsOpen
          ? `
        <div class="wx-mob-group-tools-drawer">
          <div class="group-member-bar">
            ${groupByMemberCategory(state, memberEntries)
              .map(
                (cat) => `
                  <div class="member-category-group">
                    <span class="member-category-badge" title="${escapeHtml(cat.label)}" aria-label="${escapeHtml(cat.label)}">${renderCategoryIcon(state, cat)}</span>
                    ${cat.items
                      .map((m) => {
                        const chipAttrs = m.isExternal
                          ? `data-open-ext-agent-id="${escapeHtml(m.key.uuid)}"`
                          : `data-jump-provider="${escapeHtml(m.key.providerId)}" data-jump-uuid="${escapeHtml(m.key.uuid)}"`;
                        const chipTitle = m.isExternal
                          ? t("点击编辑「{0}」直连配置", escapeHtml(m.alias))
                          : m.hasBinding
                            ? t("已绑定群专属会话 · 点击进入「{0}」({1}) 页面", escapeHtml(m.alias), escapeHtml(cat.label))
                            : t("点击进入「{0}」({1}) 原生会话页", escapeHtml(m.alias), escapeHtml(cat.label));
                        return `
                          <button
                            class="group-member-chip ${m.isNeedsAuth ? "warn" : m.isBusy ? "busy" : m.loggedOut ? "offline" : m.warm ? "warm" : ""}"
                            ${chipAttrs}
                            title="${chipTitle}"
                            type="button"
                          >
                            <span class="group-chip-dot"></span>
                            <span class="group-chip-name">${escapeHtml(m.alias)}</span>
                            ${m.hasBinding ? `<span class="group-chip-provider">${tHtml("会话")}</span>` : ""}
                          </button>
                        `;
                      })
                      .join("")}
                  </div>
                `
              )
              .join("")}
          </div>
          <div class="group-header-actions wx-mob-group-ops">
            ${
              newTopicConfirmGroupId === activeGroup.id
                ? `
                  <div class="new-topic-confirm">
                    <span class="new-topic-confirm-label">${tHtml("开启新话题：")}</span>
                    <button id="group-new-topic-keep-btn" class="btn primary" type="button">${tHtml("保留共享上下文")}</button>
                    <button id="group-new-topic-clean-btn" class="btn" type="button">${tHtml("全部清空")}</button>
                    <button id="group-new-topic-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
                  </div>
                `
                : `
                  <button id="group-new-topic-btn" class="btn" type="button">${tHtml("新话题")}</button>
                  ${canPinRound ? `<button id="group-pin-round-btn" class="btn knowledge-btn" type="button">${ICON_PIN}<span>${tHtml("沉淀结论")}</span></button>` : ""}
                  <button id="group-archive-note-btn" class="btn" type="button" ${canPinRound ? "" : "disabled"}>${tHtml("归档结论")}</button>
                  <button id="group-knowledge-btn" class="btn knowledge-btn" type="button">${tHtml("知识库{0}", knowledgeCount > 0 ? `<span class="count-badge">${knowledgeCount}</span>` : "")}</button>
                  <button id="group-edit-members-btn" class="btn" type="button">${tHtml("编辑成员")}</button>
                  <button id="group-export-md-btn" class="btn" type="button" ${activeGroup.messages.length === 0 ? "disabled" : ""}>${tHtml("导出")}</button>
                  <button id="group-clear-msgs-btn" class="btn" type="button" ${activeGroup.messages.length === 0 ? "disabled" : ""}>${tHtml("清空")}</button>
                `
            }
          </div>
        </div>
      `
          : ""
      }
    </div>
  `;

  return `
    <main class="group-chat-stage">
      ${isMobile ? mobileHeaderHtml : desktopHeaderHtml}
      ${
        groupSearchOpen
          ? `<div class="chat-search-bar">
              <input id="group-search-input" class="chat-search-input" placeholder="${tHtml("搜索当前群聊消息内容或成员名称…")}" value="${escapeHtml(groupSearchQuery)}" />
              ${groupQ ? `<span class="chat-search-count">${tHtml("匹配 {0} / {1}", visibleGroupMessages.length, activeGroup.messages.length)}</span>` : ""}
              <button id="group-search-clear-btn" class="mini-link-btn" type="button">${tHtml("关闭")}</button>
            </div>`
          : ""
      }
      <div class="group-messages" data-chat-scroll-key="group:${escapeHtml(activeGroup.id)}">${msgsHtml}${localTaskHtml(state, { kind: "group", groupId: activeGroup.id }, scheduleCoalescedRender, groupQ)}</div>
      <div class="group-composer ${!isMobile ? "wx-group-composer" : ""}">
        ${
          failedGroupRetry && failedGroupRetry.groupId === activeGroup.id
            ? `<div class="net-retry-banner" role="alert">
                 <span class="net-retry-text">${tHtml("网络波动导致群消息发送失败，内容已保留")}</span>
                 <button id="group-retry-send-btn" class="mini-btn primary" type="button">${tHtml("立即重试")}</button>
                 <button id="group-retry-dismiss-btn" class="mini-btn" type="button">${tHtml("关闭")}</button>
               </div>`
            : ""
        }
        ${
          !isMobile
            ? `
          <div class="wx-composer-shell">
          <div class="wx-composer-toolbar">
            <div class="wx-toolbar-left">
              <div class="workflow-mode-group compact">
                <button class="workflow-mode-btn ${workflowMode === "parallel" ? "active" : ""}" data-workflow-mode="parallel" type="button" title="${tHtml("同时发给所有成员各自独立回答")}">${tHtml("并行")}</button>
                <button class="workflow-mode-btn ${workflowMode === "review" ? "active" : ""}" data-workflow-mode="review" type="button" title="${tHtml("按顺序串行接棒：初稿 → 评审 → 定稿")}">${tHtml("评审")}</button>
                <button class="workflow-mode-btn ${workflowMode === "a2a_relay" ? "active" : ""}" data-workflow-mode="a2a_relay" type="button" title="${tHtml("回复中带 @某成员 时自动转给下一位继续")}">${tHtml("接力")}</button>
                <button class="workflow-mode-btn ${workflowMode === "commander" ? "active" : ""}" data-workflow-mode="commander" type="button" title="${tHtml("选 1 位主控拆解任务、并行派活并汇总结果")}">${tHtml("指挥")}</button>
              </div>
              ${commanderSelectHtml}
              ${
                workflowMode === "a2a_relay" || workflowMode === "commander"
                  ? `<div class="workflow-hops-group compact">
                      <button class="workflow-hop-btn ${maxRelayHops === 1 ? "active" : ""}" data-relay-hops="1" type="button">${workflowMode === "commander" ? tHtml("1轮") : tHtml("1跳")}</button>
                      <button class="workflow-hop-btn ${maxRelayHops === 2 ? "active" : ""}" data-relay-hops="2" type="button">${workflowMode === "commander" ? tHtml("2轮") : tHtml("2跳")}</button>
                      <button class="workflow-hop-btn ${maxRelayHops === 3 ? "active" : ""}" data-relay-hops="3" type="button">${workflowMode === "commander" ? tHtml("3轮") : tHtml("3跳")}</button>
                    </div>`
                  : ""
              }
              <button id="wx-group-target-popover-btn" class="wx-toolbar-chip ${selectedTargets.length > 0 || selectedAutoChannels.length > 0 || groupTargetPopoverOpen ? "active" : ""}" type="button" title="${tHtml("指定接收成员（输入 @ 也可快捷点名）")}">@ ${escapeHtml(selectedTargetLabel)}</button>
            </div>
            <div class="wx-toolbar-right">
              ${
                newTopicConfirmGroupId === activeGroup.id
                  ? `<div class="new-topic-confirm compact">
                      <button id="group-new-topic-keep-btn" class="btn primary" type="button">${tHtml("保留上下文")}</button>
                      <button id="group-new-topic-clean-btn" class="btn" type="button">${tHtml("全清空")}</button>
                      <button id="group-new-topic-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
                    </div>`
                  : `<button id="group-new-topic-btn" class="wx-toolbar-chip" type="button" title="${tHtml("清空记录并让网页成员新开对话")}">${tHtml("新话题")}</button>
                     ${canPinRound ? `<button id="group-pin-round-btn" class="wx-toolbar-chip" type="button" title="${tHtml("沉淀最近一轮结论至共享上下文")}">${ICON_PIN}<span>${tHtml("沉淀结论")}</span></button>` : ""}`
              }
            </div>
          </div>
          ${harkWorkflowHintHtml}
          ${
            groupTargetPopoverOpen
              ? `<div class="wx-target-popover">
                  <div class="wx-target-popover-head">
                    <span>${escapeHtml(targetHint)}</span>
                    <button id="wx-target-popover-close" class="wx-drawer-close" type="button">×</button>
                  </div>
                  <div class="group-target-chips grouped">
                    <button class="group-target-chip ${selectedTargets.length === 0 && selectedAutoIds.length === 0 ? "active" : ""}" data-group-target="all" type="button">${tHtml("全体成员")}</button>
                    ${desktopTargetChipsHtml}
                  </div>
                </div>`
              : ""
          }
          `
            : `
        <div class="group-workflow-bar">
          <div class="workflow-mode-group">
            <span class="workflow-label">${tHtml("模式")}</span>
            <button class="workflow-mode-btn ${workflowMode === "parallel" ? "active" : ""}" data-workflow-mode="parallel" type="button">${tHtml("并行")}</button>
            <button class="workflow-mode-btn ${workflowMode === "review" ? "active" : ""}" data-workflow-mode="review" type="button">${tHtml("评审流")}</button>
            <button class="workflow-mode-btn ${workflowMode === "a2a_relay" ? "active" : ""}" data-workflow-mode="a2a_relay" type="button">${tHtml("A2A接力")}</button>
            <button class="workflow-mode-btn ${workflowMode === "commander" ? "active" : ""}" data-workflow-mode="commander" type="button">${tHtml("指挥")}</button>
          </div>
          ${commanderSelectHtml}
          ${workflowMode === "a2a_relay" || workflowMode === "commander" ? `
            <div class="workflow-hops-group">
              <span class="workflow-label">${workflowMode === "commander" ? tHtml("轮次上限") : tHtml("接力上限")}</span>
              <button class="workflow-hop-btn ${maxRelayHops === 1 ? "active" : ""}" data-relay-hops="1" type="button">${workflowMode === "commander" ? tHtml("1轮") : tHtml("1跳")}</button>
              <button class="workflow-hop-btn ${maxRelayHops === 2 ? "active" : ""}" data-relay-hops="2" type="button">${workflowMode === "commander" ? tHtml("2轮") : tHtml("2跳")}</button>
              <button class="workflow-hop-btn ${maxRelayHops === 3 ? "active" : ""}" data-relay-hops="3" type="button">${workflowMode === "commander" ? tHtml("3轮") : tHtml("3跳")}</button>
            </div>
          ` : ""}
        </div>
        ${harkWorkflowHintHtml}
        <div class="group-target-chips grouped">
          <button class="group-target-chip ${selectedTargets.length === 0 && selectedAutoIds.length === 0 ? "active" : ""}" data-group-target="all" type="button">${tHtml("全体成员")}</button>
          ${targetCategories
            .map((cat) => {
              const allCatSelected =
                cat.items.length > 0 &&
                cat.items.every((m) => selectedTargets.some((t) => sameAccountKey(t, m.key)));
              const isAutoActive = selectedAutoIds.includes(cat.id);
              const autoBtnHtml =
                cat.items.length >= 2
                  ? `<button
                      class="group-target-chip target-auto-chip ${isAutoActive ? "active" : ""}"
                      data-group-target-auto="${escapeHtml(cat.id)}"
                      title="${tHtml("{0} 按剩余额度自动轮换选号（与该类具体 @ 互斥）", escapeHtml(cat.label))}"
                      type="button"
                    >${tHtml("自动")}</button>`
                  : "";
              return `
                <div class="target-category-group">
                  <button
                    class="target-category-badge ${allCatSelected || isAutoActive ? "active" : ""}"
                    data-group-target-cat="${escapeHtml(cat.id)}"
                    title="${tHtml("{0} · 点击全选或取消该类全部成员", escapeHtml(cat.label))}"
                    aria-label="${escapeHtml(cat.label)}"
                    type="button"
                  >${renderCategoryIcon(state, cat)}</button>
                  <div class="target-category-items">
                    ${autoBtnHtml}
                    ${cat.items
                      .map((m) => {
                        const selectedIdx = selectedTargets.findIndex((t) =>
                          sameAccountKey(t, m.key)
                        );
                        const activeTarget = selectedIdx >= 0;
                        const orderPrefix =
                          workflowMode === "review" && activeTarget
                            ? `${selectedIdx + 1}·`
                            : "";
                        return `
                          <button
                            class="group-target-chip ${activeTarget ? "active" : ""}"
                            data-group-target-provider="${escapeHtml(m.key.providerId)}"
                            data-group-target-uuid="${escapeHtml(m.key.uuid)}"
                            type="button"
                          >${orderPrefix}@${escapeHtml(m.alias)}</button>
                        `;
                      })
                      .join("")}
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>
        <div id="group-target-hint" class="group-composer-hint">${escapeHtml(targetHint)}</div>
        `
        }
        <div class="group-input-wrap">
          <div id="group-mention-menu" class="group-mention-menu" hidden></div>
          <div id="group-slash-menu" class="group-mention-menu slash-menu" hidden></div>
          <input id="group-file-input" type="file" multiple hidden />
          ${(() => {
            const gAtts = groupAttachedFiles[activeGroup.id] ?? [];
            const attachRowHtml =
              gAtts.length > 0
                ? `<div class="direct-attach-row">${gAtts
                    .map((f, idx) => {
                      const isVid = f.mimeType.startsWith("video/");
                      const isAud = f.mimeType.startsWith("audio/");
                      const badge = f.previewDataUrl
                        ? `<img class="direct-attach-thumb" src="${escapeHtml(f.previewDataUrl)}" alt="" />`
                        : isVid
                          ? `<span class="group-attach-kind-pill">VIDEO</span>`
                          : isAud
                            ? `<span class="group-attach-kind-pill">AUDIO</span>`
                            : "";
                      return `<span class="direct-attach-chip">${badge}<span>${escapeHtml(f.name)}</span><button class="direct-attach-remove" data-remove-group-attach-idx="${idx}" type="button" aria-label="${tHtml("移除附件")}">×</button></span>`;
                    })
                    .join("")}</div>`
                : "";
            if (!isMobile) {
              return `
                <div class="wx-composer-card">
                  ${attachRowHtml}
                  <textarea
                    id="group-chat-input"
                    class="group-chat-input"
                    rows="2"
                    maxlength="4000"
                    placeholder="${t("输入消息，输入 @ 可点名成员，输入 / 可调出提示词模板（Enter 发送，Shift+Enter 换行）")}"
                  >${escapeHtml(draftVal)}</textarea>
                  <div class="wx-composer-footer">
                    <div class="wx-composer-footer-left">
                      <button id="group-attach-btn" class="wx-composer-icon-btn" type="button" title="${tHtml("添加图片、视频或文件（支持拖拽与粘贴，单次最多 3 个，单文件 ≤ 20MB）")}" ${groupSending ? "disabled" : ""}>+</button>
                      <button id="group-template-btn" class="wx-composer-icon-btn" type="button" title="${tHtml("Prompt 快捷指令模板（输入 / 呼出）")}">${ICON_TEMPLATE}</button>
                      <button id="group-note-btn" class="wx-composer-icon-btn" type="button" title="${tHtml("从笔记本引用内容")}">${ICON_NOTEBOOK_SM}</button>
                    </div>
                    <div class="wx-composer-footer-right">
                      <span class="wx-composer-kbd-hint">${tHtml("Enter 发送")}</span>
                      <button id="group-send-btn" class="btn primary group-send-btn" type="button" ${groupSending ? "disabled" : ""}>${groupSending ? t("发送中…") : t("发送")}</button>
                    </div>
                  </div>
                </div>
              `;
            }
            return `
              ${attachRowHtml}
              <div class="group-input-row">
                <button id="group-attach-btn" class="btn direct-attach-btn" type="button" title="${tHtml("添加图片、视频或文件（支持拖拽与粘贴，单次最多 3 个，单文件 ≤ 20MB）")}" ${groupSending ? "disabled" : ""}>+</button>
                <button id="group-template-btn" class="btn direct-attach-btn" type="button" title="${tHtml("Prompt 快捷指令模板（输入 / 呼出）")}">${ICON_TEMPLATE}</button>
                <button id="group-note-btn" class="btn direct-attach-btn" type="button" title="${tHtml("从笔记本引用内容")}">${ICON_NOTEBOOK_SM}</button>
                <textarea
                  id="group-chat-input"
                  class="group-chat-input"
                  rows="1"
                  maxlength="4000"
                  placeholder="${t("输入消息，@ 点名，/ 调出模板…")}"
                >${escapeHtml(draftVal)}</textarea>
                <button id="group-send-btn" class="btn primary group-send-btn" type="button" ${groupSending ? "disabled" : ""}>${groupSending ? t("发送中…") : t("发送")}</button>
              </div>
            `;
          })()}
        </div>
        ${!isMobile ? "</div>" : ""}
      </div>
    </main>
  `;
}

const COLD_SHELL_CACHE_KEY = "agentme_cold_shell_v1";
let lastColdShellSaveAt = 0;
let lastDesktopRegions: {
  shellClass: string;
  shellStyle: string;
  listVisible: boolean;
  left: string;
  middle: string;
  stage: string;
  notice: string;
  download: string;
  modal: string;
} | null = null;

const PRESERVED_INPUT_IDS = new Set([
  "modal-alias-input",
  "modal-proxy-input",
  "modal-timezone-input",
  "modal-shortcut-input",
  "modal-max-warm-input",
  "modal-idle-reclaim-input",
  "modal-sync-interval-input",
  "modal-im-name-input",
  "modal-im-whitelist-input",
  "modal-im-wx-url-input",
  "modal-im-qq-appid-input",
  "modal-im-qq-secret-input",
  "modal-group-name-input",
  "modal-group-context-input",
  "modal-skill-name-input",
  "modal-skill-desc-input",
  "modal-skill-content-input",
  "modal-adapters-json-input",
  "note-title-input",
  "note-tags-input",
  "note-content-input",
  "note-picker-search-input",
  "notes-mobile-search-input",
  "ext-agent-name-input",
  "ext-agent-url-input",
  "ext-agent-key-input",
  "ext-agent-model-input",
  "ext-agent-cmd-input",
  "ext-agent-args-input",
  "ext-agent-workdir-input",
  "group-chat-input",
  "group-search-input",
  "cue-direct-input",
  "direct-search-input",
  "cue-token-input",
  "mobile-messages-search",
  "mobile-contact-search",
  "desktop-search-input",
  "custom-site-name",
  "custom-site-short",
  "custom-site-url",
  "custom-site-hosts",
  "tpl-shortcut-input",
  "tpl-title-input",
  "tpl-content-input",
  "pool-name-input",
  "pool-proxies-input",
  "pool-timezone-input",
  "pool-sub-url-input",
  "pool-sub-filter-input",
  "bb-url-input",
]);

function render(): void {
  const root = document.querySelector<HTMLElement>("#app");
  if (!root || !snapshot) return;
  if (chatScrollbarDrag?.isConnected && modal.kind === lastRenderedModalKind) {
    const activeKey = snapshot.activeGroupId
      ? `group:${snapshot.activeGroupId}`
      : `direct:${snapshot.activeAccount?.providerId}:${snapshot.activeAccount?.uuid}`;
    if (chatScrollbarDrag.dataset.chatScrollKey === activeKey) {
      deferredChatRender = true;
      return;
    }
  }
  syncRouteChecks(snapshot);
  const sameModal = modal.kind !== "none" && modal.kind === lastRenderedModalKind;
  saveScrollPosition(sameModal);

  const focusedInput = document.activeElement;
  const accountInputSelection =
    (focusedInput instanceof HTMLInputElement || focusedInput instanceof HTMLTextAreaElement) &&
    (PRESERVED_INPUT_IDS.has(focusedInput.id) || focusedInput.id.startsWith("group-approval-input-") || focusedInput.id.startsWith("team-"))
      ? {
          id: focusedInput.id,
          start: focusedInput.selectionStart,
          end: focusedInput.selectionEnd,
          direction: focusedInput.selectionDirection,
        }
      : null;

  const provider = currentProvider(snapshot);
  syncSwitchingState(snapshot);
  syncOAuthWaitingElapsed(snapshot);
  const isMobile = isMobilePlatform(snapshot.platform);
  const isGroupsView = viewMode === "groups";
  const anyGroupNeedsAuth = snapshot.groupChats.some(groupHasNeedsAuth);
  const unreadTotal = totalUnreadCount();
  const hasAppUpdate = Boolean(updateState.result?.hasUpdate);
  const showMobileGroupStage =
    isMobile &&
    isGroupsView &&
    !mobileGroupListOpen &&
    Boolean(snapshot.activeGroupId && snapshot.groupChats.some((g) => g.id === snapshot!.activeGroupId));

  if (isMobile) {
    lastDesktopRegions = null;
    syncDesktopNoticeAutoDismiss(snapshot);
    if (showMobileGroupStage) {
      root.innerHTML = `
        <div class="mobile-shell wx-mobile">
          ${renderGroupRightStage(snapshot)}
          ${renderBackgroundUpdatePill("mobile")}
          ${renderDesktopNoticeToast(snapshot)}
          ${renderDownloadToast()}
          ${renderModal(snapshot, provider)}
          ${renderHealthCheckOverlay(snapshot)}
          ${renderWaveBOverlays(snapshot)}
        </div>
      `;
    } else {
      const mobileBodyHtml =
        mobileTab === "messages"
          ? renderMobileMessagesTab(snapshot)
          : mobileTab === "me"
            ? renderMobileMeTab(snapshot)
            : renderMobileContactsTab(snapshot);
      root.innerHTML = `
        <div class="mobile-shell mobile-im-shell wx-mobile">
          <div class="mobile-im-body">${mobileBodyHtml}</div>
          <nav class="mobile-bottom-nav" aria-label="${tHtml("主导航")}">
            <button class="mobile-nav-item ${mobileTab === "messages" ? "active" : ""}" data-mobile-tab="messages" aria-current="${mobileTab === "messages" ? "page" : "false"}" type="button">
              <span class="mobile-nav-icon">${ICON_CHAT_BUBBLE}${unreadTotal > 0 ? renderUnreadBadgeHtml(unreadTotal, "wx-unread-badge mobile-nav-badge") : anyGroupNeedsAuth ? `<span class="warn-dot" aria-hidden="true"></span>` : ""}</span>
              <span class="mobile-nav-label">${tHtml("消息")}</span>
            </button>
            <button class="mobile-nav-item ${mobileTab === "contacts" ? "active" : ""}" data-mobile-tab="contacts" aria-current="${mobileTab === "contacts" ? "page" : "false"}" type="button">
              <span class="mobile-nav-icon">${ICON_CONTACTS}</span>
              <span class="mobile-nav-label">${tHtml("联系人")}</span>
            </button>
            <button class="mobile-nav-item ${mobileTab === "me" ? "active" : ""}" data-mobile-tab="me" aria-current="${mobileTab === "me" ? "page" : "false"}" type="button">
              <span class="mobile-nav-icon">${ICON_ME}${hasAppUpdate ? `<span class="update-dot" aria-hidden="true"></span>` : ""}</span>
              <span class="mobile-nav-label">${tHtml("我")}</span>
            </button>
          </nav>
          ${renderBackgroundUpdatePill("mobile")}
          ${renderDesktopNoticeToast(snapshot)}
          ${renderDownloadToast()}
          ${renderModal(snapshot, provider)}
          ${renderHealthCheckOverlay(snapshot)}
          ${renderWaveBOverlays(snapshot)}
        </div>
      `;
    }
  } else {
    syncDesktopNoticeAutoDismiss(snapshot);
    const rw = getEffectiveRailWidth();
    const lw = getEffectiveListWidth();
    const safePx = snapshot.platform === "macos" ? 78 : 0;
    const listSearchPl = desktopSidebarLayout.listVisible ? Math.max(10, safePx - rw) : 10;
    const stageHeaderPl = desktopSidebarLayout.listVisible ? 16 : Math.max(16, safePx - rw);
    const shellClass = `desktop-shell wx-desktop ${snapshot.platform === "windows" ? "is-windows" : snapshot.platform === "macos" ? "is-macos" : ""}`;
    const shellStyle = `--wx-rail-w:${rw}px;--wx-list-w:${lw}px;--wx-list-search-pl:${listSearchPl}px;--wx-stage-header-pl:${stageHeaderPl}px`;
    const listVisible = desktopSidebarLayout.listVisible;
    const leftHtml = renderDesktopLeftRail(snapshot);
    const middleHtml = renderDesktopMiddleColumn(snapshot, provider);
    const stageHtml = renderDesktopStageArea(snapshot, provider, isGroupsView);
    const noticeHtml = renderDesktopNoticeToast(snapshot);
    const downloadHtml = renderDownloadToast();
    const modalHtml = `${renderModal(snapshot, provider)}${renderHealthCheckOverlay(snapshot)}${renderWaveBOverlays(snapshot)}`;

    const existingShell = root.querySelector<HTMLElement>(":scope > .desktop-shell:not([inert])");
    if (existingShell && lastDesktopRegions) {
      const coreUnchanged =
        lastDesktopRegions.shellClass === shellClass &&
        lastDesktopRegions.shellStyle === shellStyle &&
        lastDesktopRegions.listVisible === listVisible &&
        lastDesktopRegions.left === leftHtml &&
        lastDesktopRegions.middle === middleHtml &&
        lastDesktopRegions.stage === stageHtml;

      // Fast Path 0: 全部区域未发生任何 HTML 变化，直接跳过重排与事件重绑
      if (
        coreUnchanged &&
        lastDesktopRegions.notice === noticeHtml &&
        lastDesktopRegions.download === downloadHtml &&
        lastDesktopRegions.modal === modalHtml
      ) {
        return;
      }

      // Fast Path 1: 仅顶部/下载 Toast 变更，局部 patch DOM 而不重建页面与绑定
      if (coreUnchanged && lastDesktopRegions.modal === modalHtml) {
        if (lastDesktopRegions.notice !== noticeHtml) {
          patchTopNoticeToastDom(snapshot);
          lastDesktopRegions.notice = noticeHtml;
        }
        if (lastDesktopRegions.download !== downloadHtml) {
          patchDownloadToastDom();
          lastDesktopRegions.download = downloadHtml;
        }
        return;
      }

      // Fast Path 2: 仅关闭弹窗，直接卸载弹窗节点，保留所有页面焦点、图片与滚动位置
      if (coreUnchanged && modalHtml === "" && lastDesktopRegions.modal !== "") {
        closeRoutePicker();
        existingShell.querySelectorAll(":scope > .inline-modal, :scope > .modal-backdrop").forEach((el) => el.remove());
        if (lastDesktopRegions.notice !== noticeHtml) {
          patchTopNoticeToastDom(snapshot);
        }
        if (lastDesktopRegions.download !== downloadHtml) {
          patchDownloadToastDom();
        }
        lastDesktopRegions = {
          shellClass,
          shellStyle,
          listVisible,
          left: leftHtml,
          middle: middleHtml,
          stage: stageHtml,
          notice: noticeHtml,
          download: downloadHtml,
          modal: modalHtml,
        };
        lastRenderedModalKind = modal.kind;
        shouldAnimateModal = false;
        return;
      }
    }

    lastDesktopRegions = {
      shellClass,
      shellStyle,
      listVisible,
      left: leftHtml,
      middle: middleHtml,
      stage: stageHtml,
      notice: noticeHtml,
      download: downloadHtml,
      modal: modalHtml,
    };

    root.innerHTML = `
      <div class="${shellClass}" style="${shellStyle}">
        ${leftHtml}
        ${middleHtml}
        <div class="wx-sidebar-edge-dock">
          <button id="wx-sidebar-collapse-btn" class="wx-edge-collapse-btn ${listVisible ? "" : "is-collapsed"}" type="button" title="${listVisible ? tHtml("折叠侧边列表") : tHtml("展开侧边列表")}" aria-label="${listVisible ? tHtml("折叠侧边列表") : tHtml("展开侧边列表")}">
            ${ICON_SIDEBAR_TOGGLE}
          </button>
        </div>
        ${stageHtml}
        ${noticeHtml}
        ${downloadHtml}
        ${modalHtml}
      </div>
    `;
    applyDesktopSidebarDom(false);
    syncDesktopLeftPaneWidthToBackend(false);
    syncBuiltinBrowserLayoutToBackend(false);

    if (modalHtml === "" && Date.now() - lastColdShellSaveAt >= 3000) {
      lastColdShellSaveAt = Date.now();
      try {
        const coldHtml = `<div class="${shellClass}" style="${shellStyle}" inert>${leftHtml}${middleHtml}<main class="wx-stage"></main></div>`;
        if (coldHtml.length <= 40_000) {
          localStorage.setItem(
            COLD_SHELL_CACHE_KEY,
            JSON.stringify({ platform: snapshot.platform, html: coldHtml })
          );
        }
      } catch {
        // ignore quota errors
      }
    }
  }

  bindEvents(snapshot, provider);
  hydrateCachedMediaElements();
  if (accountInputSelection) {
    const input = document.getElementById(accountInputSelection.id) as
      | HTMLInputElement
      | HTMLTextAreaElement
      | null;
    input?.focus({ preventScroll: true });
    if (
      input &&
      (input instanceof HTMLTextAreaElement ||
        (input instanceof HTMLInputElement && input.type !== "number"))
    ) {
      try {
        input.setSelectionRange(
          accountInputSelection.start,
          accountInputSelection.end,
          accountInputSelection.direction ?? undefined
        );
      } catch {}
    }
  }
  restoreScrollPosition();
  syncRoutePickerPopoverAfterRender();
  lastRenderedModalKind = modal.kind;
  shouldAnimateModal = false;
  refreshActiveQuotaHover();
}

function refreshActiveQuotaHover(): void {
  if (
    activeQuotaHoverKey &&
    snapshot &&
    !isMobilePlatform(snapshot.platform) &&
    modal.kind === "none"
  ) {
    const colonIdx = activeQuotaHoverKey.indexOf(":");
    const hoverPid = colonIdx > 0 ? activeQuotaHoverKey.slice(0, colonIdx) : "";
    const hoverUuid = colonIdx > 0 ? activeQuotaHoverKey.slice(colonIdx + 1) : "";
    const hoveredStrip = Array.from(
      document.querySelectorAll<HTMLElement>("[data-quota-hover-provider][data-quota-hover-uuid]")
    ).find(
      (el) => el.dataset.quotaHoverProvider === hoverPid && el.dataset.quotaHoverUuid === hoverUuid
    );
    if (hoveredStrip) {
      showQuotaHoverPopover(hoveredStrip, true);
    } else {
      hideQuotaHoverPopover();
    }
  } else if (activeQuotaHoverKey) {
    hideQuotaHoverPopover();
  }
}

function bindEvents(state: ManagerSnapshot, provider: ProviderInfo): void {
  document.querySelectorAll<HTMLElement>("[data-muse-network]").forEach(button => {
    button.onclick = event => {
      event.stopPropagation();
      mobileQuickMenuOpen = false;
      const uuid = button.dataset.museNetwork || (state.activeAccount?.providerId === "muse"
        ? state.activeAccount.uuid : networkAccounts(state)[0]?.uuid ?? "");
      void setModal({ kind: "muse-network", uuid, link: "", saving: false });
    };
  });
  if (modal.kind === "muse-network") {
    const dialog = modal;
    document.querySelector<HTMLSelectElement>("#network-account")?.addEventListener("change", event => {
      dialog.uuid = (event.currentTarget as HTMLSelectElement).value;
      dialog.error = undefined;
      render();
    });
    document.querySelector<HTMLInputElement>("#network-link")?.addEventListener("input", event => {
      dialog.link = (event.currentTarget as HTMLInputElement).value;
    });
    document.querySelector("#network-open")?.addEventListener("click", async () => {
      if (dialog !== modal || busy || dialog.saving) return;
      if (!networkAccounts(state).some(a => a.uuid === dialog.uuid)) {
        dialog.error = t("请先登录所选 Muse 账号");
        render();
        return;
      }
      dialog.saving = true;
      dialog.error = undefined;
      render();
      const ok = await callCommand("open_muse_network", { uuid: dialog.uuid, link: dialog.link.trim() });
      if (modal !== dialog) return;
      dialog.saving = false;
      if (ok) await setModal({ kind: "none" });
      else render();
    });
  }
  bindTeamTasks(rerenderPreservingScroll, async id => {
    try {
      await invoke("retain_team_chat", { id });
      showInlineNotice(t("已保留为群聊"));
    } catch (err) {
      showInlineNotice(tBackend(String(err)));
    }
  }, async id => {
    try {
      await invoke("cancel_team_task", { id });
      showInlineNotice(t("已停止，未开始的成员不会再发送"));
    } catch (err) {
      showInlineNotice(tBackend(String(err)));
    }
  });
  document.querySelectorAll<HTMLElement>("[data-team-web]").forEach(button => {
    button.onclick = event => {
      event.stopPropagation();
      const origin: TeamOrigin = {
        kind: "web",
        owner: { providerId: button.dataset.providerId!, uuid: button.dataset.teamWeb! },
      };
      const draft = makeTeamDraft(state, origin, true, "", []);
      if (teamChannelIssue(state, origin.owner)) {
        draft.history = true;
      }
      void openTeam(draft);
    };
  });
  if (modal.kind === "team") {
    const { draft } = modal;
    const active = () => modal.kind === "team" && modal.draft === draft;
    bindTeamDialog(draft, () => { if (active()) rerenderPreservingScroll(); }, async () => {
      const { origin } = draft;
      const sent = new Set(draft.materials.filter(m => m.included).map(m => m.file));
      if (origin.kind === "group") {
        const id = origin.groupId;
        if (groupDrafts[id]?.trim() === draft.originalDraft) groupDrafts[id] = "";
        groupAttachedFiles[id] = (groupAttachedFiles[id] ?? []).filter(f => !sent.has(f));
        forceChatScrollBottomKeys.add(`group:${id}`);
      } else if (origin.kind === "direct") {
        const key = `${origin.owner.providerId}:${origin.owner.uuid}`;
        if (cueDirectDrafts[key]?.trim() === draft.originalDraft) cueDirectDrafts[key] = "";
        directAttachedFiles[key] = (directAttachedFiles[key] ?? []).filter(f => !sent.has(f));
        forceChatScrollBottomKeys.add(`direct:${key}`);
      } else {
        draft.history = true;
        draft.materials = [];
        if (active()) rerenderPreservingScroll();
        return;
      }
      if (active()) await closeCurrentModal();
    }, changeMode => {
      if (!active()) return;
      const next = makeTeamDraft(state, draft.origin, changeMode ? !draft.team : true, changeMode ? draft.goal : "", []);
      if (changeMode) next.materials = draft.materials;
      void openTeam(next);
    });
  }
  const openSyncModal = async () => {
    if (modal.kind !== "none") return;
    let savedRelay = "";
    try {
      savedRelay = localStorage.getItem("maam_sync_relay_url") || "";
    } catch {
    }
    const w = state.settings.webdav;
    const savedIncludeProxy = loadSavedIncludeProxy(Boolean(w?.autoIncludeProxy));
    const preferCloudTab = Boolean(
      (w?.provider === "self_hosted" && (w.url?.trim() || w.authToken?.trim())) ||
        w?.autoSyncEnabled
    );
    await setModal({
      kind: "sync",
      tab: preferCloudTab ? "webdav" : "lan",
      includeProxy: savedIncludeProxy,
      selectedAccountKeys: state.accounts.map((a) => `${a.providerId}:${a.uuid}`),
      accountPickerExpanded: false,
      relayEnabled: false,
      relayUrlDraft: savedRelay || snapshot?.officialRelayUrl || "",
      lanSharePassDraft: "",
      lanShareInfo: null,
      lanPullAddrDraft: "",
      lanPullPassDraft: "",
      cloudProvider: normalizeCloudProviderUi(w?.provider),
      webdavUrlDraft: state.settings.webdav?.url ?? "",
      webdavUserDraft: state.settings.webdav?.username ?? "",
      webdavPassDraft: state.settings.webdav?.password ?? "",
      webdavFilenameDraft: state.settings.webdav?.filename || "maam-sync.maam",
      cloudAuthHeaderDraft: state.settings.webdav?.authHeaderName ?? "",
      cloudAuthTokenDraft: state.settings.webdav?.authToken ?? "",
      cloudGistIdDraft: state.settings.webdav?.gistId ?? "",
      cloudSlotIdDraft: state.settings.webdav?.slotId || "default",
      webdavSyncPassDraft: state.settings.webdav?.syncPassphrase ?? "",
      webdavAutoEnabled: Boolean(state.settings.webdav?.autoSyncEnabled),
      webdavAutoPullStartup: state.settings.webdav?.autoPullOnStartup ?? true,
      cloudAutoPushOnAuth: state.settings.webdav?.autoPushOnAuth ?? true,
      cloudAutoPullOnResume: state.settings.webdav?.autoPullOnResume ?? true,
      webdavAutoIntervalMins: state.settings.webdav?.autoPushIntervalMins ?? 15,
      webdavAutoIncludeProxy: savedIncludeProxy,
      selfHostedAuthMode: "login",
      selfHostedPassDraft: "",
      selfHostedInviteDraft: "",
      selfHostedRealtimeEnabled: state.settings.webdav?.syncRealtimeEnabled ?? true,
      selfHostedDevicesOpen: false,
      selfHostedDevices: null,
      cloudConfigQr: null,
      cloudConfigImportDraft: "",
      webdavHint: undefined,
      fileExportPassDraft: "",
      fileExportResult: null,
      fileImportJsonDraft: "",
      fileImportPassDraft: "",
      importSummary: null,
    });
  };

  const openAccountSession = async (targetPid: ProviderId, uuid: string) => {
    if (modal.kind !== "none" || state.conflicts.length > 0) return;
    clearUnreadForTarget(unreadKeyForAccount(targetPid, uuid));
    directTopicsOpen = false;
    if (
      viewMode === "provider" &&
      !state.activeGroupId &&
      state.activeAccount?.providerId === targetPid &&
      state.activeAccount?.uuid === uuid &&
      !isMobilePlatform(state.platform)
    ) {
      rerenderPreservingScroll();
      return;
    }
    const targetAccount = state.accounts.find(
      (a) => a.providerId === targetPid && a.uuid === uuid
    );
    const alreadyWarm = state.warmAccounts.some(
      (k) => k.providerId === targetPid && k.uuid === uuid
    );
    if (usesNativeDirectStage(targetAccount)) {
      cueStageError = "";
    }
    const ok = await callCommand(
      "switch_account",
      { providerId: targetPid, uuid },
      alreadyWarm || usesNativeDirectStage(targetAccount)
        ? null
        : { providerId: targetPid, uuid }
    );
    if (ok && isMobilePlatform(state.platform)) {
      const refreshed = snapshot?.accounts.find(
        (a) => a.providerId === targetPid && a.uuid === uuid
      );
      if (usesNativeDirectStage(refreshed)) {
        await setModal({ kind: "cue-auth", providerId: targetPid, uuid });
      }
    }
  };

  const openExternalDirectSession = async (ext: ExternalAgentRecord) => {
    if (isMobilePlatform(state.platform) && ext.kind === "local_cli") {
      await openExternalAgentsModal(ext);
      return;
    }
    const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
    clearUnreadForTarget(unreadKeyForAccount(pid, ext.id));
    directTopicsOpen = false;
    cueStageError = "";
    viewMode = "provider";
    const ok = await callCommand("switch_account", { providerId: pid, uuid: ext.id }, null);
    if (ok) {
      await setModal({ kind: "cue-auth", providerId: pid, uuid: ext.id });
    }
  };

  document.querySelectorAll<HTMLElement>("[data-toggle-qq-group]").forEach((head) => {
    head.addEventListener("click", () => {
      const groupKey = head.dataset.toggleQqGroup;
      if (!groupKey) return;
      if (mobileCollapsedGroups.has(groupKey)) {
        mobileCollapsedGroups.delete(groupKey);
      } else {
        mobileCollapsedGroups.add(groupKey);
      }
      saveCollapsedMobileGroups();
      rerenderPreservingScroll();
    });
  });

  document.querySelector("#mobile-quick-menu-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    mobileQuickMenuOpen = !mobileQuickMenuOpen;
    rerenderPreservingScroll();
  });

  document.querySelector("#mobile-quick-backdrop")?.addEventListener("click", () => {
    mobileQuickMenuOpen = false;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-quick-add-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const targetPid = btn.dataset.quickAddProvider as ProviderId | undefined;
      mobileQuickMenuOpen = false;
      if (!targetPid) return;
      await openAddModalForProvider(targetPid);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-quick-action]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const action = btn.dataset.quickAction;
      mobileQuickMenuOpen = false;
      if (action === "create-group") {
        await openCreateGroupModal(state);
      } else if (action === "external") {
        await openExternalAgentsModal();
      } else if (action === "sync") {
        await openSyncModal();
      }
    });
  });

  const mobileMsgSearchInput = document.querySelector<HTMLInputElement>("#mobile-messages-search");
  mobileMsgSearchInput?.addEventListener("input", (ev) => {
    scheduleDebouncedSearchRender(ev, () => {
      mobileMessagesQuery = mobileMsgSearchInput.value;
    });
  });

  document.querySelector("#mobile-messages-search-clear")?.addEventListener("click", () => {
    cancelDebouncedSearchRender();
    mobileMessagesQuery = "";
    rerenderPreservingScroll();
  });

  const mobileSearchInput = document.querySelector<HTMLInputElement>("#mobile-contact-search");
  mobileSearchInput?.addEventListener("input", (ev) => {
    scheduleDebouncedSearchRender(ev, () => {
      mobileContactQuery = mobileSearchInput.value;
    });
  });

  document.querySelector("#mobile-contact-search-clear")?.addEventListener("click", () => {
    cancelDebouncedSearchRender();
    mobileContactQuery = "";
    rerenderPreservingScroll();
  });

  document.querySelector("#mobile-goto-contacts-btn")?.addEventListener("click", () => {
    mobileTab = "contacts";
    render();
  });

  document.querySelectorAll<HTMLElement>("[data-mobile-ext-chat-id]").forEach((row) => {
    row.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const eid = row.dataset.mobileExtChatId;
      const ext = (state.externalAgents ?? []).find((e) => e.id === eid);
      if (ext) {
        await openExternalDirectSession(ext);
      }
    });
  });

  document.querySelector<HTMLElement>("#wx-rail-flyout-popover")?.remove();

  document.querySelectorAll<HTMLElement>("[data-rail-provider]").forEach((btn) => {
    const pickPrimaryWebAccount = (pid: ProviderId) => {
      if (
        pid === "cue" ||
        pid === "xiaodou" ||
        pid === "dot" ||
        pid === "api" ||
        pid === "cli"
      ) {
        return null;
      }
      const pAccounts = state.accounts.filter((a) => a.providerId === pid && !a.lightweightChat);
      if (pAccounts.length === 0) return null;
      const activeMatch =
        state.activeAccount?.providerId === pid
          ? pAccounts.find((a) => a.uuid === state.activeAccount?.uuid)
          : undefined;
      return activeMatch ?? pAccounts.find((a) => a.authState === "authenticated") ?? pAccounts[0];
    };
    btn.addEventListener("mouseenter", () => {
      clearHoverPrewarmTimer();
      if (
        isMobilePlatform(state.platform) ||
        state.platform === "windows" ||
        modal.kind !== "none" ||
        busy
      ) {
        return;
      }
      const pid = btn.dataset.railProvider as ProviderId | undefined;
      if (!pid) return;
      const targetAcc = pickPrimaryWebAccount(pid);
      if (!targetAcc) return;
      const isWarm = state.warmAccounts.some(
        (w) => w.providerId === targetAcc.providerId && w.uuid === targetAcc.uuid
      );
      if (isWarm) return;
      hoverPrewarmTimer = window.setTimeout(() => {
        hoverPrewarmTimer = null;
        void invoke("prewarm_account", { providerId: targetAcc.providerId, uuid: targetAcc.uuid }).catch(() => {});
      }, 220);
    });
    btn.addEventListener("mouseleave", clearHoverPrewarmTimer);
    btn.addEventListener("mousedown", () => {
      clearHoverPrewarmTimer();
      if (
        isMobilePlatform(state.platform) ||
        state.platform === "windows" ||
        modal.kind !== "none" ||
        busy
      ) {
        return;
      }
      const pid = btn.dataset.railProvider as ProviderId | undefined;
      if (!pid) return;
      const targetAcc = pickPrimaryWebAccount(pid);
      if (!targetAcc) return;
      void invoke("prewarm_account", { providerId: targetAcc.providerId, uuid: targetAcc.uuid }).catch(() => {});
    });
    btn.addEventListener("click", async () => {
      clearHoverPrewarmTimer();
      if (modal.kind !== "none" || state.conflicts.length > 0) return;
      const pid = btn.dataset.railProvider as ProviderId | undefined;
      if (!pid) return;
      if (railAppsPickerOpen) {
        void setRailAppsPickerOpen(false);
      }
      desktopTab = "chats";
      desktopQuickMenuOpen = false;
      setChatPlatformFilter(pid);
      const pAccounts = state.accounts.filter((a) => a.providerId === pid);
      if (pAccounts.length > 0) {
        const unreadMatch = pAccounts.find(
          (a) => getUnreadCount(unreadKeyForAccount(a.providerId, a.uuid)) > 0
        );
        const activeMatch =
          state.activeAccount?.providerId === pid
            ? pAccounts.find((a) => a.uuid === state.activeAccount?.uuid)
            : undefined;
        const preferred =
          unreadMatch ??
          activeMatch ??
          pAccounts.find((a) => a.authState === "authenticated") ??
          pAccounts[0];
        await openAccountSession(pid, preferred.uuid);
        return;
      }
      rerenderPreservingScroll();
      await callCommand("select_provider", { providerId: pid });
    });
  });

  document.querySelector("#wx-rail-apps-picker-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    void setRailAppsPickerOpen(!railAppsPickerOpen);
  });

  document.querySelectorAll<HTMLInputElement>("[data-rail-pin-toggle]").forEach((chk) => {
    chk.addEventListener("change", () => {
      const pid = chk.dataset.railPinToggle;
      if (!pid) return;
      const cur = new Set(getPinnedRailProviders(state));
      if (chk.checked) {
        cur.add(pid);
      } else {
        cur.delete(pid);
      }
      savePinnedRailProviders(Array.from(cur));
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-rail-picker-jump]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pid = btn.dataset.railPickerJump as ProviderId | undefined;
      await setRailAppsPickerOpen(false);
      if (!pid || modal.kind !== "none" || state.conflicts.length > 0) return;
      desktopTab = "chats";
      desktopQuickMenuOpen = false;
      setChatPlatformFilter(pid);
      const pAccounts = state.accounts.filter((a) => a.providerId === pid);
      if (pAccounts.length > 0) {
        const preferred = pAccounts.find((a) => a.authState === "authenticated") ?? pAccounts[0];
        await openAccountSession(pid, preferred.uuid);
        return;
      }
      rerenderPreservingScroll();
      await callCommand("select_provider", { providerId: pid });
    });
  });

  document.querySelector("#wx-rail-pin-used-btn")?.addEventListener("click", () => {
    const usedIds = state.providers
      .filter((p) => p.enabled && state.accounts.some((a) => a.providerId === p.id))
      .map((p) => p.id);
    savePinnedRailProviders(usedIds);
    rerenderPreservingScroll();
  });

  document.querySelector("#wx-rail-pin-all-btn")?.addEventListener("click", () => {
    const allIds = state.providers.filter((p) => p.enabled).map((p) => p.id);
    savePinnedRailProviders(allIds);
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-pools-import-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nextMode = btn.dataset.poolsImportMode === "clash" ? "clash" : "sub";
      if (poolsImportMode === nextMode) return;
      poolsImportMode = nextMode;
      poolsClashError = "";
      rerenderPreservingScroll();
      if (nextMode === "clash" && !poolsClashDiscovery && !poolsClashDiscovering) {
        void runLocalClashDiscovery();
      }
    });
  });

  document.querySelector<HTMLInputElement>("#pools-quick-sub-url")?.addEventListener("input", (ev) => {
    poolsSubUrlDraft = (ev.currentTarget as HTMLInputElement).value;
    poolsSubMessage = null;
  });
  document.querySelector<HTMLInputElement>("#pools-quick-sub-name")?.addEventListener("input", (ev) => {
    poolsSubNameDraft = (ev.currentTarget as HTMLInputElement).value;
    poolsSubMessage = null;
  });
  document.querySelector<HTMLInputElement>("#pools-clash-ctrl-url")?.addEventListener("input", (ev) => {
    poolsClashControllerUrlDraft = (ev.currentTarget as HTMLInputElement).value;
    poolsClashError = "";
  });
  document.querySelector<HTMLInputElement>("#pools-clash-ctrl-secret")?.addEventListener("input", (ev) => {
    poolsClashSecretDraft = (ev.currentTarget as HTMLInputElement).value;
    poolsClashError = "";
  });
  document.querySelector("#pools-clash-scan-btn")?.addEventListener("click", () => {
    void runLocalClashDiscovery();
  });

  const saveImportedSubPool = async (
    poolName: string,
    subUrl: string | null,
    fetchedNodes: SubscriptionNode[]
  ) => {
    const existing: ProxyPool | undefined =
      (subUrl
        ? (state.proxyPools ?? []).find(
            (p) => (p.subscriptionUrl ?? "").trim() === subUrl.trim()
          )
        : undefined) ??
      (state.proxyPools ?? []).find((p) => p.name.trim() === poolName.trim());
    const boundKeys = existing
      ? state.accounts
          .filter((a) => a.proxyPoolId === existing.id)
          .map((a) => ({ providerId: a.providerId, uuid: a.uuid }))
      : [];
    const enabledNodes = mergeSubscriptionNodesById(
      existing?.subscriptionNodes,
      fetchedNodes,
      () => true
    );
    snapshot = await invoke<ManagerSnapshot>("save_proxy_pool", {
      id: existing ? existing.id : null,
      name: poolName.trim(),
      rawProxies: existing ? existing.proxies : [],
      timezone: existing?.timezone ?? null,
      accountKeys: boundKeys,
      subscriptionUrl: subUrl ? subUrl.trim() : existing?.subscriptionUrl ?? null,
      nodeFilter: existing?.nodeFilter ?? null,
      subscriptionNodes: enabledNodes,
      bypassTun: existing?.bypassTun ?? true,
      dynamicRotating: existing?.dynamicRotating ?? false,
    });
  };

  document.querySelector("#pools-quick-sub-import-btn")?.addEventListener("click", async () => {
    if (poolsSubImporting) return;
    const source = poolsSubUrlDraft.trim();
    if (!source) {
      poolsSubMessage = { ok: false, text: t("请输入 Clash 订阅链接或节点内容") };
      rerenderPreservingScroll();
      return;
    }
    poolsSubImporting = true;
    poolsSubMessage = null;
    rerenderPreservingScroll();
    try {
      const fetched = await invoke<SubscriptionNode[]>("fetch_subscription_nodes", { source });
      if (!fetched || fetched.length === 0) {
        poolsSubMessage = { ok: false, text: t("未能从该链接解析出可用节点") };
      } else {
        let autoName = poolsSubNameDraft.trim();
        if (!autoName) {
          try {
            const host = new URL(source).hostname;
            autoName = host ? `Clash · ${host}` : "";
          } catch {
            autoName = "";
          }
          if (!autoName) {
            autoName = t("Clash 订阅池 {0}", (state.proxyPools ?? []).length + 1);
          }
        }
        const subUrl = source.startsWith("http://") || source.startsWith("https://") ? source : null;
        await saveImportedSubPool(autoName, subUrl, fetched);
        poolsSubMessage = {
          ok: true,
          text: t("已导入 {0} 个节点到「{1}」", fetched.length, autoName),
        };
      }
    } catch (err) {
      poolsSubMessage = { ok: false, text: String(err) };
    } finally {
      poolsSubImporting = false;
      rerenderPreservingScroll();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-clash-import-profile]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (poolsSubImporting || poolsClashDiscovering) return;
      const profilePath = btn.dataset.clashImportProfile;
      const profileName = btn.dataset.clashProfileName || "Clash";
      if (!profilePath) return;
      poolsSubImporting = true;
      poolsClashError = "";
      poolsSubMessage = null;
      rerenderPreservingScroll();
      try {
        const fetched = await invoke<SubscriptionNode[]>("import_local_clash_file", {
          path: profilePath,
        });
        if (!fetched || fetched.length === 0) {
          poolsClashError = t("该 Clash 配置文件中未包含可导入节点");
        } else {
          const poolName = `Clash · ${profileName}`;
          await saveImportedSubPool(poolName, null, fetched);
          poolsSubMessage = {
            ok: true,
            text: t("已从本地 Clash「{0}」导入 {1} 个节点", profileName, fetched.length),
          };
          poolsClashError = "";
        }
      } catch (err) {
        poolsClashError = String(err);
      } finally {
        poolsSubImporting = false;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelector("#pools-clash-add-local-port-btn")?.addEventListener("click", async () => {
    const proxyUrl = poolsClashDiscovery?.controller?.proxyUrl;
    if (!proxyUrl || poolsSubImporting) return;
    poolsSubImporting = true;
    poolsClashError = "";
    poolsSubMessage = null;
    rerenderPreservingScroll();
    try {
      const poolName = t("本机 Clash ({0})", proxyUrl);
      const existing = (state.proxyPools ?? []).find(
        (p) => p.name === poolName || p.proxies.includes(proxyUrl)
      );
      const mergedProxies = existing
        ? Array.from(new Set([...existing.proxies, proxyUrl]))
        : [proxyUrl];
      const boundKeys = existing
        ? state.accounts
            .filter((a) => a.proxyPoolId === existing.id)
            .map((a) => ({ providerId: a.providerId, uuid: a.uuid }))
        : [];
      snapshot = await invoke<ManagerSnapshot>("save_proxy_pool", {
        id: existing ? existing.id : null,
        name: existing ? existing.name : poolName,
        rawProxies: mergedProxies,
        timezone: existing?.timezone ?? null,
        accountKeys: boundKeys,
        subscriptionUrl: existing?.subscriptionUrl ?? null,
        nodeFilter: existing?.nodeFilter ?? null,
        subscriptionNodes: existing?.subscriptionNodes ?? null,
        bypassTun: false,
        dynamicRotating: existing?.dynamicRotating ?? false,
      });
      poolsSubMessage = {
        ok: true,
        text: t("已添加本机 Clash 入口 {0} 到代理池", proxyUrl),
      };
    } catch (err) {
      poolsClashError = String(err);
    } finally {
      poolsSubImporting = false;
      rerenderPreservingScroll();
    }
  });

  document.querySelectorAll<HTMLSelectElement>("[data-clash-group-select]").forEach((sel) => {
    sel.addEventListener("change", async () => {
      const ctrl = poolsClashDiscovery?.controller;
      const groupName = sel.dataset.clashGroupSelect;
      const proxyName = sel.value;
      if (!ctrl || !groupName || !proxyName || poolsClashSwitchingGroup) return;
      poolsClashSwitchingGroup = groupName;
      poolsClashError = "";
      rerenderPreservingScroll();
      try {
        const updatedCtrl = await invoke<LocalClashControllerInfo>(
          "select_clash_controller_proxy",
          {
            controllerUrl: ctrl.controllerUrl,
            secret: poolsClashSecretDraft.trim() || ctrl.secret || null,
            groupName,
            proxyName,
          }
        );
        if (poolsClashDiscovery) {
          poolsClashDiscovery = { ...poolsClashDiscovery, controller: updatedCtrl };
        }
        poolsSubMessage = {
          ok: true,
          text: t("Clash「{0}」已切换为 {1}", groupName, proxyName),
        };
      } catch (err) {
        poolsClashError = String(err);
      } finally {
        poolsClashSwitchingGroup = null;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-restore-route]").forEach((btn) => {
    const key = btn.dataset.restoreRoute!;
    const account = state.accounts.find((a) => proxyHealthKey(a.providerId, a.uuid) === key);
    btn.addEventListener("click", (event) => {
      event.stopPropagation();
      const previous = switchedRoutes.get(key)?.previous;
      if (account && previous) void applyPoolsAccountRoutePick(account.providerId, account.uuid, previous);
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-test-account-route]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const keyStr = btn.dataset.testAccountRoute;
      if (!keyStr || poolsTestingAccountKey) return;
      const sep = keyStr.indexOf(":");
      if (sep <= 0) return;
      const providerId = keyStr.slice(0, sep);
      const uuid = keyStr.slice(sep + 1);
      const acc = state.accounts.find((a) => a.providerId === providerId && a.uuid === uuid);
      if (!acc) return;
      poolsTestingAccountKey = keyStr;
      rerenderPreservingScroll();
      try {
        await testSavedAccountRoute(acc, "pools");
      } finally {
        poolsTestingAccountKey = null;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-pool-speedtest]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const poolId = btn.dataset.poolSpeedtest;
      if (!poolId || poolsTestingPoolId || poolTestProgress.has(poolId)) return;
      const pool = (state.proxyPools ?? []).find((p) => p.id === poolId);
      if (!pool) return;
      const subNodes = isMobilePlatform(state.platform) ? [] : (pool.subscriptionNodes ?? []).filter((n) => n.enabled && !n.unsupported);
      if (!subNodes.length && !pool.proxies.length) return;
      const targetProv = resolveProxyPoolTestProviderId([], provider.id, subNodes.length > 0, state.providers);
      poolsTestingPoolId = poolId;
      const target = { ...pool, subscriptionNodes: subNodes };
      startPoolTest(target);
      poolsSubMessage = null;
      try {
        rerenderPreservingScroll();
        const collected = await testPoolNodes(target, targetProv);
        if (poolTestProgress.get(poolId)?.cancelled) return;
        const okCnt = collected.filter(isUsableNodeLatency).length;
        poolsSubMessage = {
          ok: okCnt > 0,
          text: t("测速完成：{0}/{1} 个节点可用，下拉列表已按延迟排序", okCnt, collected.length),
        };
      } catch (err) {
        poolsSubMessage = { ok: false, text: redactProxyCredentialsInText(String(err)) };
      } finally {
        poolTestProgress.delete(poolId);
        poolsTestingPoolId = null;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-pool-refresh-sub]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const poolId = btn.dataset.poolRefreshSub;
      if (!poolId || poolsRefreshingSubPoolId) return;
      const pool = (state.proxyPools ?? []).find((p) => p.id === poolId);
      if (!pool?.subscriptionUrl) return;
      poolsRefreshingSubPoolId = poolId;
      poolsSubMessage = null;
      rerenderPreservingScroll();
      try {
        const fetched = await invoke<SubscriptionNode[]>("fetch_subscription_nodes", {
          source: pool.subscriptionUrl,
        });
        if (!fetched || fetched.length === 0) {
          poolsSubMessage = { ok: false, text: t("订阅刷新未返回有效节点") };
        } else {
          const boundKeys = state.accounts
            .filter((a) => a.proxyPoolId === pool.id)
            .map((a) => ({ providerId: a.providerId, uuid: a.uuid }));
          const mergedNodes = mergeSubscriptionNodesById(
            pool.subscriptionNodes,
            fetched,
            () => true
          );
          snapshot = await invoke<ManagerSnapshot>("save_proxy_pool", {
            id: pool.id,
            name: pool.name,
            rawProxies: pool.proxies,
            timezone: pool.timezone ?? null,
            accountKeys: boundKeys,
            subscriptionUrl: pool.subscriptionUrl,
            nodeFilter: pool.nodeFilter ?? null,
            subscriptionNodes: mergedNodes,
            bypassTun: pool.bypassTun ?? true,
            dynamicRotating: pool.dynamicRotating ?? false,
          });
          poolsSubMessage = {
            ok: true,
            text: t("已刷新「{0}」，共 {1} 个节点", pool.name, fetched.length),
          };
        }
      } catch (err) {
        poolsSubMessage = { ok: false, text: String(err) };
      } finally {
        poolsRefreshingSubPoolId = null;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-pool-delete]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const poolId = btn.dataset.poolDelete;
      const poolName = btn.dataset.poolDeleteName || "";
      if (!poolId) return;
      if (btn.dataset.confirmDelete !== "1") {
        btn.dataset.confirmDelete = "1";
        const origHtml = btn.innerHTML;
        btn.textContent = "✓";
        showInlineNotice(t("再次点击确认删除代理池「{0}」（已绑定的账号将恢复直连）", poolName));
        window.setTimeout(() => {
          if (btn.dataset.confirmDelete === "1") {
            delete btn.dataset.confirmDelete;
            btn.innerHTML = origHtml;
          }
        }, 4000);
        return;
      }
      delete btn.dataset.confirmDelete;
      await callCommand("delete_proxy_pool", { poolId });
    });
  });

  document.querySelector("#desktop-cmd-palette-btn")?.addEventListener("click", () => {
    void openCommandPalette();
  });

  if (modal.kind === "command-palette") {
    const cmdInput = document.querySelector<HTMLInputElement>("#cmd-palette-input");
    const cmdList = document.querySelector<HTMLElement>("#cmd-palette-list");
    const runAtIdx = async (idx: number) => {
      if (modal.kind !== "command-palette") return;
      const items = buildCommandPaletteItems(state, modal.query);
      const picked = items[idx];
      if (!picked) return;
      await picked.run();
    };
    const syncListSelectionDom = (itemsLen: number) => {
      if (!cmdList || modal.kind !== "command-palette") return;
      const safe = itemsLen > 0 ? Math.max(0, Math.min(itemsLen - 1, modal.selectedIdx)) : 0;
      modal.selectedIdx = safe;
      cmdList.querySelectorAll<HTMLElement>("[data-cmd-palette-idx]").forEach((el) => {
        const idx = Number(el.dataset.cmdPaletteIdx ?? "-1");
        el.classList.toggle("active", idx === safe);
      });
      cmdList.querySelector<HTMLElement>(".cmd-palette-item.active")?.scrollIntoView({ block: "nearest" });
    };
    cmdInput?.addEventListener("input", () => {
      if (modal.kind !== "command-palette" || !cmdList) return;
      modal.query = cmdInput.value;
      modal.selectedIdx = 0;
      const items = buildCommandPaletteItems(state, modal.query);
      cmdList.innerHTML =
        renderCommandPaletteListHtml(items, 0) +
        renderCommandPaletteGlobalSection(state, modal.query);
    });
    cmdInput?.addEventListener("keydown", (ev) => {
      if (modal.kind !== "command-palette") return;
      const items = buildCommandPaletteItems(state, modal.query);
      if (ev.key === "ArrowDown") {
        ev.preventDefault();
        if (items.length > 0) {
          modal.selectedIdx = (modal.selectedIdx + 1) % items.length;
          syncListSelectionDom(items.length);
        }
        return;
      }
      if (ev.key === "ArrowUp") {
        ev.preventDefault();
        if (items.length > 0) {
          modal.selectedIdx = (modal.selectedIdx - 1 + items.length) % items.length;
          syncListSelectionDom(items.length);
        }
        return;
      }
      if (ev.key === "Enter" && !ev.isComposing) {
        ev.preventDefault();
        const safe = items.length > 0 ? Math.max(0, Math.min(items.length - 1, modal.selectedIdx)) : -1;
        if (safe >= 0) {
          void runAtIdx(safe);
        }
      }
    });
    cmdList?.addEventListener("click", (ev) => {
      const btn = (ev.target as HTMLElement | null)?.closest<HTMLElement>("[data-cmd-palette-idx]");
      if (!btn) return;
      const idx = Number(btn.dataset.cmdPaletteIdx ?? "-1");
      if (idx >= 0) {
        void runAtIdx(idx);
      }
    });
  }

  const desktopSearchInput = document.querySelector<HTMLInputElement>("#desktop-search-input");
  desktopSearchInput?.addEventListener("input", (ev) => {
    scheduleDebouncedSearchRender(ev, () => {
      desktopSearchQuery = desktopSearchInput.value;
    });
  });

  document.querySelector("#desktop-search-clear")?.addEventListener("click", () => {
    cancelDebouncedSearchRender();
    desktopSearchQuery = "";
    rerenderPreservingScroll();
  });

  document.querySelector("#desktop-quick-plus-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    desktopQuickMenuOpen = !desktopQuickMenuOpen;
    rerenderPreservingScroll();
  });

  document.querySelector("#desktop-quick-backdrop")?.addEventListener("click", () => {
    desktopQuickMenuOpen = false;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-quick-action]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const action = btn.dataset.desktopQuickAction;
      desktopQuickMenuOpen = false;
      if (action === "create-group") {
        await openCreateGroupModal(state);
      } else if (action === "new-note") {
        await setModal({
          kind: "note-editor",
          noteId: null,
          titleDraft: "",
          contentDraft: "",
          tagsDraft: "",
          pinnedDraft: false,
          sourceLabelDraft: null,
          previewMode: false,
        });
      } else if (action === "custom-provider") {
        await setModal({
          kind: "custom-provider",
          nameDraft: "",
          shortNameDraft: "",
          entryUrlDraft: "",
          allowedHostsDraft: "",
        });
      } else if (action === "external") {
        await openExternalAgentsModal();
      } else if (action === "proxy-pool") {
        await openProxyPoolModal();
      } else if (action === "sync") {
        await openSyncModal();
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-ext-id]").forEach((row) => {
    row.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const eid = row.dataset.desktopExtId;
      const ext = (state.externalAgents ?? []).find((e) => e.id === eid);
      if (!ext) return;
      if (isMobilePlatform(state.platform) && ext.kind === "local_cli") {
        await openExternalAgentsModal(ext);
        return;
      }
      const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
      clearUnreadForTarget(unreadKeyForAccount(pid, ext.id));
      directTopicsOpen = false;
      cueStageError = "";
      viewMode = "provider";
      await callCommand("switch_account", { providerId: pid, uuid: ext.id }, null);
    });
  });

  document.querySelector("#desktop-drawer-toggle-btn")?.addEventListener("click", () => {
    if (!desktopDrawerOpen && builtinBrowserOpen) {
      closeBuiltinBrowserWorkspace(false);
    }
    void setDesktopDrawerOpen(!desktopDrawerOpen);
  });

  document.querySelector("#desktop-drawer-close-btn")?.addEventListener("click", () => {
    void setDesktopDrawerOpen(false);
  });

  const syncDrawerIfNeeded = () => {
    if (!desktopDrawerOpen) return;
    const hasDrawerEl = Boolean(document.querySelector(".wx-detail-drawer"));
    if (canShowDesktopDrawer() !== hasDrawerEl) {
      rerenderPreservingScroll();
    }
  };

  document.querySelector("#wx-sidebar-collapse-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    animateDesktopSidebarToggle(!desktopSidebarLayout.listVisible, syncDrawerIfNeeded);
  });

  const attachColResizer = (
    el: HTMLElement | null,
    onMove: (dx: number, startRail: number, startList: number) => void,
    onReset: () => void
  ) => {
    if (!el) return;
    el.addEventListener("dblclick", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      onReset();
      saveDesktopSidebarLayout();
      applyDesktopSidebarDom(true);
      syncDesktopLeftPaneWidthToBackend(true);
      syncDrawerIfNeeded();
    });
    el.addEventListener("pointerdown", (ev) => {
      if (ev.button !== 0 || modal.kind !== "none") return;
      ev.preventDefault();
      ev.stopPropagation();
      el.setPointerCapture(ev.pointerId);
      el.classList.add("dragging");
      document.body.classList.add("wx-col-resizing");
      const startX = ev.clientX;
      const startRail = desktopSidebarLayout.railWidth;
      const startList = desktopSidebarLayout.listWidth;
      const handleMove = (mv: PointerEvent) => {
        onMove(mv.clientX - startX, startRail, startList);
        applyDesktopSidebarDom(false);
        syncDesktopLeftPaneWidthToBackend(false);
      syncBuiltinBrowserLayoutToBackend(false);
      };
      const handleUp = () => {
        el.classList.remove("dragging");
        document.body.classList.remove("wx-col-resizing");
        el.removeEventListener("pointermove", handleMove);
        el.removeEventListener("pointerup", handleUp);
        el.removeEventListener("pointercancel", handleUp);
        saveDesktopSidebarLayout();
        applyDesktopSidebarDom(false);
        syncDesktopLeftPaneWidthToBackend(true);
        syncDrawerIfNeeded();
      };
      el.addEventListener("pointermove", handleMove);
      el.addEventListener("pointerup", handleUp);
      el.addEventListener("pointercancel", handleUp);
    });
  };

  attachColResizer(
    document.querySelector<HTMLElement>("#wx-rail-resizer"),
    (dx, startRail) => {
      const raw = startRail + dx;
      if (raw < DESKTOP_RAIL_COLLAPSE_THRESHOLD) {
        desktopSidebarLayout.railVisible = false;
      } else {
        desktopSidebarLayout.railVisible = true;
        desktopSidebarLayout.railWidth = Math.max(
          DESKTOP_RAIL_MIN_W,
          Math.min(DESKTOP_RAIL_MAX_W, Math.round(raw))
        );
      }
    },
    () => {
      desktopSidebarLayout.railVisible = true;
      desktopSidebarLayout.railWidth = DESKTOP_RAIL_DEFAULT_W;
    }
  );

  attachColResizer(
    document.querySelector<HTMLElement>("#wx-list-resizer"),
    (dx, _startRail, startList) => {
      const raw = startList + dx;
      if (raw < DESKTOP_LIST_COLLAPSE_THRESHOLD) {
        desktopSidebarLayout.listVisible = false;
      } else {
        desktopSidebarLayout.listVisible = true;
        desktopSidebarLayout.listWidth = Math.max(
          DESKTOP_LIST_MIN_W,
          Math.min(DESKTOP_LIST_MAX_W, Math.round(raw))
        );
      }
    },
    () => {
      desktopSidebarLayout.listVisible = true;
      desktopSidebarLayout.listWidth = DESKTOP_LIST_DEFAULT_W;
    }
  );

  document.querySelector("#drawer-group-edit-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await openEditGroupModal(g);
  });

  document.querySelector("#drawer-group-edit-add-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await openEditGroupModal(g);
  });

  document.querySelector("#drawer-group-knowledge-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await openGroupKnowledgeModal(g);
  });

  document.querySelector("#drawer-group-export-btn")?.addEventListener("click", () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g && g.messages.length > 0) {
      void exportConversationMarkdown(`${g.name}.md`, t("群聊：{0}", g.name), g.messages);
    }
  });

  document.querySelector("#drawer-group-clear-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await callCommand("clear_group_messages", { groupId: g.id });
  });

  document.querySelector("#drawer-group-delete-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await setModal({ kind: "delete-group", group: g });
  });

  document.querySelector("#drawer-ext-edit-btn")?.addEventListener("click", async () => {
    const ext = findExternalAgent(state, state.activeAccount);
    if (ext) await openExternalAgentsModal(ext);
  });

  document.querySelector("#wx-group-target-popover-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    groupTargetPopoverOpen = !groupTargetPopoverOpen;
    rerenderPreservingScroll();
  });

  document.querySelector("#wx-target-popover-close")?.addEventListener("click", () => {
    groupTargetPopoverOpen = false;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-wx-drag]").forEach((el) => {
    el.addEventListener("mousedown", (ev) => {
      if (isMobilePlatform(state.platform) || ev.button !== 0 || modal.kind !== "none") return;
      const target = ev.target as HTMLElement | null;
      if (
        target?.closest(
          "button, a, input, textarea, select, [role='button'], [role='menu'], .wx-search-box, .wx-mode-seg, .wx-pane-toggle-group, .wx-col-resizer"
        )
      ) {
        return;
      }
      if (ev.detail === 2) {
        void invoke("window_control", { action: "toggle_maximize" }).catch(() => {});
      } else {
        void invoke("window_control", { action: "start_dragging" }).catch(() => {});
      }
    });
  });

  document.querySelector("#win-minimize-btn")?.addEventListener("click", () => {
    void invoke("window_control", { action: "minimize" }).catch(() => {});
  });
  document.querySelector("#win-maximize-btn")?.addEventListener("click", () => {
    void invoke("window_control", { action: "toggle_maximize" }).catch(() => {});
  });
  document.querySelector("#win-close-btn")?.addEventListener("click", () => {
    void invoke("window_control", { action: "close" }).catch(() => {});
  });

  document.querySelector("#group-chat-rail-btn")?.addEventListener("click", async () => {
    if (viewMode === "groups") {
      if (isMobilePlatform(state.platform) && !mobileGroupListOpen) {
        mobileGroupListOpen = true;
        render();
      }
      return;
    }
    if (modal.kind !== "none") {
      await setModal({ kind: "none" });
    }
    viewMode = "groups";
    mobileGroupListOpen = isMobilePlatform(state.platform) && !state.activeGroupId;
    const targetId = state.activeGroupId ?? state.groupChats[0]?.id ?? null;
    await callCommand("select_group_chat", { groupId: targetId });
  });

  document.querySelector("#mobile-group-back-btn")?.addEventListener("click", () => {
    mobileGroupToolsOpen = false;
    mobileGroupListOpen = true;
    render();
  });

  document.querySelector("#mobile-group-tools-toggle-btn")?.addEventListener("click", () => {
    mobileGroupToolsOpen = !mobileGroupToolsOpen;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const nextId = btn.dataset.provider as ProviderId;
      if (!nextId || (viewMode === "provider" && nextId === state.selectedProviderId)) return;
      if (modal.kind !== "none") {
        await setModal({ kind: "none" });
      }
      viewMode = "provider";
      await callCommand("select_provider", { providerId: nextId });
    });
  });

  const handleOpenCreateGroup = async (ev: Event) => {
    ev.stopPropagation();
    await openCreateGroupModal(state);
  };
  document.querySelector("#create-group-btn")?.addEventListener("click", handleOpenCreateGroup);
  document.querySelector("#stage-create-group-btn")?.addEventListener("click", handleOpenCreateGroup);

  const handleOpenExternalAgents = async (ev: Event) => {
    ev.stopPropagation();
    await openExternalAgentsModal();
  };
  document
    .querySelector("#manage-external-agents-btn")
    ?.addEventListener("click", handleOpenExternalAgents);
  document
    .querySelector("#open-external-agents-from-group-btn")
    ?.addEventListener("click", handleOpenExternalAgents);

  document.querySelectorAll<HTMLElement>("[data-open-ext-agent-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const eid = btn.dataset.openExtAgentId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (ext) {
        await openExternalAgentsModal(ext);
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-edit-group-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const gid = btn.dataset.editGroupId;
      const g = state.groupChats.find((x) => x.id === gid);
      if (g) {
        await openEditGroupModal(g);
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-delete-group-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const gid = btn.dataset.deleteGroupId;
      const g = state.groupChats.find((x) => x.id === gid);
      if (g) {
        await setModal({ kind: "delete-group", group: g });
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-select-group-id]").forEach((row) => {
    row.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const gid = row.dataset.selectGroupId;
      if (!gid) return;
      clearUnreadForTarget(unreadKeyForGroup(gid));
      viewMode = "groups";
      if (isMobilePlatform(state.platform)) {
        mobileQuickMenuOpen = false;
      }
      mobileGroupListOpen = false;
      if (gid === state.activeGroupId) {
        render();
        return;
      }
      forceChatScrollBottomKeys.add(`group:${gid}`);
      await callCommand("select_group_chat", { groupId: gid });
    });
  });

  document.querySelector("#group-knowledge-btn")?.addEventListener("click", async () => {
    const activeGroup = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    if (activeGroup) {
      await openGroupKnowledgeModal(activeGroup);
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-pin-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const msgId = btn.dataset.pinMsgId;
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      const msg = activeGroup?.messages.find((m) => m.id === msgId);
      if (!msg || !msg.content.trim()) return;
      const prefix =
        msg.role === "user"
          ? t("[用户]")
          : `[${resolveGroupMessageSenderName(state, msg)}]`;
      await callCommand("append_group_shared_context", {
        groupId: state.activeGroupId,
        snippet: `${prefix}: ${msg.content.trim()}`,
      });
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-retry-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const msgId = btn.dataset.retryMsgId;
      if (!msgId) return;
      delete groupApprovalInputDrafts[msgId];
      await callCommand("retry_group_message", {
        groupId: state.activeGroupId,
        msgId,
      });
    });
  });

  const submitGroupApproval = async (msgId: string, decision: string) => {
    if (!state.activeGroupId || !msgId || !decision) return;
    const inp = document.querySelector<HTMLInputElement>(
      `[data-group-approval-input="${CSS.escape(msgId)}"]`
    );
    const inputText = inp ? inp.value : groupApprovalInputDrafts[msgId];
    delete groupApprovalInputDrafts[msgId];
    if (inp) inp.value = "";
    try {
      snapshot = await invoke<ManagerSnapshot>("resolve_group_approval", {
        groupId: state.activeGroupId,
        msgId,
        decision,
        inputText: inputText != null ? inputText : null,
      });
      rerenderPreservingScroll();
    } catch (err) {
      showInlineNotice(String(err));
    }
  };

  document.querySelectorAll<HTMLInputElement>("[data-group-approval-input]").forEach((inp) => {
    const msgId = inp.dataset.groupApprovalInput ?? "";
    if (!msgId) return;
    inp.addEventListener("input", () => {
      groupApprovalInputDrafts[msgId] = inp.value;
    });
    inp.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" && !ev.isComposing) {
        ev.preventDefault();
        void submitGroupApproval(msgId, "submit");
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-group-approve-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const msgId = btn.dataset.groupApproveMsgId ?? "";
      const decision = btn.dataset.groupApproveDecision ?? "";
      if (!msgId || !decision) return;
      void submitGroupApproval(msgId, decision);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-media-preview-btn]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" && modal.kind !== "cue-auth") return;
      const mediaKind = (btn.dataset.mediaKind || "file") as
        | "image"
        | "video"
        | "audio"
        | "document"
        | "file";
      const url = btn.dataset.mediaUrl || "";
      const localPath = btn.dataset.mediaCache || null;
      const mimeType = btn.dataset.mediaMime || null;
      const name = btn.dataset.mediaName || t("附件");
      const textPreview = btn.dataset.mediaPreviewText || null;
      const sizeRaw = btn.dataset.mediaSize ? Number(btn.dataset.mediaSize) : null;
      const isPdf =
        (mimeType || "").toLowerCase().includes("pdf") ||
        name.toLowerCase().endsWith(".pdf");
      const cachedPdf = localPath ? pdfPreviewPagesCache.get(localPath) : url ? pdfPreviewPagesCache.get(url) : undefined;
      const previewModal: Extract<ModalMode, { kind: "media-preview" }> = {
        kind: "media-preview" as const,
        mediaKind,
        url,
        localPath,
        mimeType,
        name,
        textPreview,
        sizeBytes: Number.isFinite(sizeRaw) ? sizeRaw : null,
        loading: isPdf ? !cachedPdf && Boolean(localPath || url) : Boolean(localPath),
        loadedText: null as string | null,
        loadedBlobUrl: localPath ? mediaObjectUrlCache.get(localPath) ?? null : null,
        pdfPages: cachedPdf?.pages ?? null,
        pdfPageCount: cachedPdf?.pageCount ?? null,
        error: null as string | null,
      };
      const reuseMedia = (mediaKind === "image" || mediaKind === "video") && Boolean(previewModal.loadedBlobUrl);
      if (reuseMedia) previewModal.loading = false;
      await setModal(previewModal);
      if (reuseMedia) return;
      if (localPath) {
        try {
          const payload = await fetchCachedMediaPayload(localPath);
          if ((modal as unknown) !== previewModal) return;
          const payloadIsPdf = isPdf || (payload.mimeType || "").toLowerCase().includes("pdf");
          if (payloadIsPdf) {
            const rendered = await renderPdfPagesFromBase64(localPath, payload.dataBase64);
            if ((modal as unknown) === previewModal) {
              previewModal.loading = false;
              previewModal.loadedText = payload.textContent ?? previewModal.textPreview ?? null;
              previewModal.pdfPages = rendered.pages;
              previewModal.pdfPageCount = rendered.pageCount;
              if (!previewModal.mimeType) previewModal.mimeType = payload.mimeType;
              render();
            }
          } else if (/\.(docx|xlsx)$/i.test(name) && (mediaKind === "document" || mediaKind === "file")) {
            const preview = await previewDocument(new File([base64ToUint8Array(payload.dataBase64)], name));
            if ((modal as unknown) === previewModal) {
              previewModal.loadedText = preview.text;
              previewModal.previewWarnings = preview.warnings;
              previewModal.loading = false;
              render();
            }
          } else {
            const blobUrl = await getOrCreateMediaBlobUrl(localPath, payload);
            if ((modal as unknown) === previewModal) {
              previewModal.loading = false;
              previewModal.loadedText = payload.textContent ?? previewModal.textPreview ?? null;
              previewModal.loadedBlobUrl = blobUrl;
              if (!previewModal.mimeType) previewModal.mimeType = payload.mimeType;
              render();
            }
          }
        } catch (err) {
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.error = String(err);
            render();
          }
        }
      } else if (isPdf && url) {
        try {
          const rendered = await renderPdfPagesFromUrl(url);
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.pdfPages = rendered.pages;
            previewModal.pdfPageCount = rendered.pageCount;
            render();
          }
        } catch (err) {
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.error = String(err);
            render();
          }
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-media-save-cache]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cacheFile = btn.dataset.mediaSaveCache;
      const suggestedName = btn.dataset.mediaSaveName || null;
      if (!cacheFile || pendingMediaSaves.has(cacheFile)) return;
      pendingMediaSaves.add(cacheFile);
      btn.disabled = true;
      try {
        if (isMobilePlatform(snapshot?.platform) && ["image", "video"].includes(btn.dataset.mediaKind || "")) {
          const album = await invoke<boolean>("save_cached_media_to_album", { cacheFile });
          showInlineNotice(t(album ? "已保存到相册" : "已保存到所选位置"));
          return;
        }
        const savedPath = await invoke<string>("save_cached_media_to_downloads", {
          cacheFile,
          suggestedName,
        });
        showInlineNotice(t("已保存到下载目录：{0}", savedPath));
      } catch (err) {
        showInlineNotice(tBackend(String(err)));
      } finally {
        pendingMediaSaves.delete(cacheFile);
        btn.disabled = false;
      }
    });
  });

  document.querySelector("#media-preview-copy-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "media-preview") return;
    const text = modal.loadedText ?? modal.textPreview ?? "";
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      showInlineNotice(t("已复制全文"));
    } catch {
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-bb-proxy-mode]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "bb-proxy" || modal.saving) return;
      const modeVal = btn.dataset.bbProxyMode;
      if (!modeVal) return;
      modal.saving = true;
      modal.error = undefined;
      render();
      try {
        snapshot = await invoke<ManagerSnapshot>("builtin_browser_set_proxy", {
          proxyMode: modeVal,
        });
        await setModal({ kind: "none" });
        syncBuiltinBrowserLayoutToBackend(true);
      } catch (err) {
        if (modal.kind === "bb-proxy") {
          modal.saving = false;
          modal.error = String(err);
          render();
        }
      }
    });
  });

  document.querySelector("#bb-proxy-custom-save-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "bb-proxy" || modal.saving) return;
    const customUrl = document.querySelector<HTMLInputElement>("#bb-proxy-custom-input")?.value.trim() ?? "";
    if (!customUrl) {
      modal.error = t("请输入自定义代理地址，例如 http://127.0.0.1:7897");
      render();
      return;
    }
    modal.saving = true;
    modal.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("builtin_browser_set_proxy", {
        proxyMode: customUrl,
      });
      await setModal({ kind: "none" });
      syncBuiltinBrowserLayoutToBackend(true);
    } catch (err) {
      if (modal.kind === "bb-proxy") {
        modal.saving = false;
        modal.error = String(err);
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-bb-share-gid]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "bb-share-group" || modal.saving) return;
      const gid = btn.dataset.bbShareGid;
      if (!gid) return;
      modal.saving = true;
      modal.error = undefined;
      render();
      try {
        snapshot = await invoke<ManagerSnapshot>("builtin_browser_quick_action", {
          action: "share_group",
          groupId: gid,
          selectionText: null,
        });
        await setModal({ kind: "none" });
        showInlineNotice(t("已将右侧网页内容发送至群聊讨论"));
      } catch (err) {
        if (modal.kind === "bb-share-group") {
          modal.saving = false;
          modal.error = String(err);
          render();
        }
      }
    });
  });

  document.querySelector<HTMLInputElement>("#bb-monitor-title-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "bb-monitor") {
      modal.title = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#bb-monitor-url-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "bb-monitor") {
      modal.url = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#bb-monitor-interval-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "bb-monitor") {
      const n = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.everyMins = Number.isFinite(n) ? Math.min(10080, Math.max(1, n)) : 30;
    }
  });
  document.querySelectorAll<HTMLButtonElement>("[data-bb-monitor-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "bb-monitor" || modal.saving) return;
      const n = Number.parseInt(btn.dataset.bbMonitorPreset ?? "30", 10);
      modal.everyMins = Number.isFinite(n) ? Math.min(10080, Math.max(1, n)) : 30;
      render();
    });
  });
  document.querySelector<HTMLInputElement>("#bb-monitor-im-chk")?.addEventListener("change", (ev) => {
    if (modal.kind === "bb-monitor") {
      modal.notifyIm = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#bb-monitor-condition-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "bb-monitor") {
      modal.monitorCondition = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector("#bb-monitor-save-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "bb-monitor" || modal.saving) return;
    modal.saving = true;
    modal.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("builtin_browser_add_monitor", {
        title: modal.title.trim() || null,
        url: modal.url.trim() || null,
        everyMins: modal.everyMins,
        notifyIm: modal.notifyIm,
        monitorCondition: modal.monitorCondition.trim() || null,
      });
      await closeCurrentModal();
      showInlineNotice(t("已开启网页定时巡检并建立初始基线"));
    } catch (err) {
      if (modal.kind === "bb-monitor") {
        modal.saving = false;
        modal.error = String(err);
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-sync-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId || busy) return;
      const msgId = btn.dataset.syncMsgId;
      if (!msgId || syncingMsgIds.has(msgId)) return;
      syncingMsgIds.add(msgId);
      rerenderPreservingScroll();
      try {
        await callCommand("sync_group_message_reply", {
          groupId: state.activeGroupId,
          msgId,
        });
      } finally {
        syncingMsgIds.delete(msgId);
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelector("#group-edit-members-btn")?.addEventListener("click", async () => {
    const activeGroup = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    if (activeGroup) {
      await openEditGroupModal(activeGroup);
    }
  });

  document.querySelector("#group-clear-msgs-btn")?.addEventListener("click", async () => {
    if (!state.activeGroupId) return;
    await callCommand("clear_group_messages", { groupId: state.activeGroupId });
  });

  document.querySelector("#group-search-toggle-btn")?.addEventListener("click", () => {
    groupSearchOpen = !groupSearchOpen;
    if (!groupSearchOpen) {
      groupSearchQuery = "";
    }
    rerenderPreservingScroll();
    if (groupSearchOpen) {
      document.querySelector<HTMLInputElement>("#group-search-input")?.focus();
    }
  });

  document.querySelector<HTMLInputElement>("#group-search-input")?.addEventListener("input", (ev) => {
    const val = (ev.currentTarget as HTMLInputElement).value;
    scheduleDebouncedSearchRender(ev, () => {
      groupSearchQuery = val;
    });
  });

  document.querySelector("#group-search-clear-btn")?.addEventListener("click", () => {
    cancelDebouncedSearchRender();
    groupSearchOpen = false;
    groupSearchQuery = "";
    rerenderPreservingScroll();
  });

  document.querySelector("#group-export-md-btn")?.addEventListener("click", () => {
    const activeGroup = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    if (!activeGroup) return;
    void exportConversationMarkdown(
      `${activeGroup.name}.md`,
      t("群聊：{0}", activeGroup.name),
      activeGroup.messages
    );
  });

  document.querySelector("#group-new-topic-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    newTopicConfirmGroupId = state.activeGroupId;
    rerenderPreservingScroll();
  });

  document.querySelector("#group-new-topic-cancel-btn")?.addEventListener("click", () => {
    newTopicConfirmGroupId = null;
    rerenderPreservingScroll();
  });

  const startNewTopic = async (keepSharedContext: boolean) => {
    const gid = state.activeGroupId;
    newTopicConfirmGroupId = null;
    if (!gid) return;
    groupDrafts[gid] = "";
    groupTargets[gid] = [];
    groupAutoChannels[gid] = [];
    await callCommand("start_group_new_topic", { groupId: gid, keepSharedContext });
  };

  document.querySelector("#group-new-topic-keep-btn")?.addEventListener("click", () => {
    void startNewTopic(true);
  });

  document.querySelector("#group-new-topic-clean-btn")?.addEventListener("click", () => {
    void startNewTopic(false);
  });

  document.querySelector("#group-archive-note-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
    if (!activeGroup) return;
    const archived = formatGroupRoundArchiveMarkdown(activeGroup);
    if (!archived) {
      showInlineNotice(t("暂无可归档的完整对话轮次"));
      return;
    }
    const saved = await callCommand("upsert_note", {
      id: null,
      title: archived.title,
      content: archived.content,
      tags: ["群聊归档", activeGroup.name],
      pinned: false,
      sourceLabel: activeGroup.name,
    });
    if (saved) {
      showInlineNotice(t("✓ 已将本轮群聊结论归档至笔记本"));
    }
  });

  document.querySelector("#group-retry-send-btn")?.addEventListener("click", () => {
    if (!failedGroupRetry || !state.activeGroupId) return;
    if (failedGroupRetry.groupId !== state.activeGroupId) return;
    if (!groupDrafts[failedGroupRetry.groupId]?.trim()) {
      groupDrafts[failedGroupRetry.groupId] = failedGroupRetry.text;
    }
    const gInput = document.querySelector<HTMLTextAreaElement>("#group-chat-input");
    if (gInput && !gInput.value.trim()) {
      gInput.value = failedGroupRetry.text;
    }
    failedGroupRetry = null;
    document.querySelector<HTMLButtonElement>("#group-send-btn")?.click();
  });
  document.querySelector("#group-retry-dismiss-btn")?.addEventListener("click", () => {
    failedGroupRetry = null;
    rerenderPreservingScroll();
  });

  document.querySelector("#group-pin-round-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
    if (!activeGroup) return;
    const round = getLatestRoundCompletedReplies(state, activeGroup);
    if (!round) return;
    const head = round.userText
      ? t("已有结论（议题：{0}）", round.userText.replace(/\s+/g, " ").slice(0, 80))
      : t("已有结论");
    const lines = round.replies.map(
      (r, i) => t("- 观点{0}: {1}", i + 1, r.text.replace(/\s+/g, " ").slice(0, 280))
    );
    const snippet = `${head}\n${lines.join("\n")}`.slice(0, 1800);
    await callCommand("append_group_shared_context", {
      groupId: state.activeGroupId,
      snippet,
    });
  });

  document.querySelector<HTMLSelectElement>("#group-commander-select")?.addEventListener("change", async (ev) => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    const raw = (ev.currentTarget as HTMLSelectElement).value;
    const sep = raw.indexOf("::");
    if (sep <= 0) return;
    const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
    if (!activeGroup) return;
    await callCommand("update_group_workflow", {
      groupId: activeGroup.id,
      workflowMode: activeGroup.workflowMode ?? "commander",
      maxRelayHops: activeGroup.maxRelayHops ?? 2,
      commander: { providerId: raw.slice(0, sep) as ProviderId, uuid: raw.slice(sep + 2) },
    });
  });

  document.querySelectorAll<HTMLElement>("[data-jump-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const pid = btn.dataset.jumpProvider;
      const rawUuid = btn.dataset.jumpUuid;
      if (!pid || !rawUuid) return;
      const uuid = pid === "cue" ? parseCueRoleUuid(rawUuid).baseUuid : rawUuid;
      viewMode = "provider";
      const alreadyWarm = state.warmAccounts.some(
        (k) => k.providerId === pid && k.uuid === uuid
      );
      const ok = await callCommand(
        "switch_account",
        { providerId: pid, uuid },
        alreadyWarm ? null : { providerId: pid, uuid }
      );
      if (ok && isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find(
          (a) => a.providerId === pid && a.uuid === uuid
        );
        if (usesNativeDirectStage(refreshed)) {
          await setModal({ kind: "cue-auth", providerId: pid as ProviderId, uuid });
        }
      }
    });
  });

  document.querySelector('[data-group-target="all"]')?.addEventListener("click", () => {
    if (!state.activeGroupId) return;
    groupTargets[state.activeGroupId] = [];
    groupAutoChannels[state.activeGroupId] = [];
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-group-target-auto]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      const catId = btn.dataset.groupTargetAuto;
      if (!gid || !catId) return;
      const currentAuto = [...(groupAutoChannels[gid] ?? [])];
      const idx = currentAuto.indexOf(catId);
      if (idx >= 0) {
        currentAuto.splice(idx, 1);
      } else {
        currentAuto.push(catId);
        // Same-channel mutual exclusion: enabling channel auto clears any @account in that channel
        groupTargets[gid] = (groupTargets[gid] ?? []).filter(
          (t) => resolveMemberCategory(state, t).id !== catId
        );
      }
      groupAutoChannels[gid] = currentAuto;
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-group-target-cat]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      const catId = btn.dataset.groupTargetCat;
      if (!gid || !catId) return;
      const activeGroup = state.groupChats.find((g) => g.id === gid);
      if (!activeGroup) return;
      const catMembers = activeGroup.members.filter((m) => {
        const meta = resolveMemberMeta(state, m);
        return !meta.loggedOut && resolveMemberCategory(state, m).id === catId;
      });
      if (catMembers.length === 0) return;
      const current = [...(groupTargets[gid] ?? [])];
      const allSelected = catMembers.every((cm) =>
        current.some((cur) => sameAccountKey(cur, cm))
      );
      if (allSelected) {
        groupTargets[gid] = current.filter(
          (cur) => !catMembers.some((cm) => sameAccountKey(cur, cm))
        );
      } else {
        for (const cm of catMembers) {
          if (!current.some((cur) => sameAccountKey(cur, cm))) {
            current.push({ providerId: cm.providerId, uuid: cm.uuid });
          }
        }
        groupTargets[gid] = current;
        groupAutoChannels[gid] = (groupAutoChannels[gid] ?? []).filter((c) => c !== catId);
      }
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-group-target-provider]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      const pid = btn.dataset.groupTargetProvider;
      const uuid = btn.dataset.groupTargetUuid;
      if (!gid || !pid || !uuid) return;
      const current = [...(groupTargets[gid] ?? [])];
      const idx = current.findIndex((k) => k.providerId === pid && k.uuid === uuid);
      if (idx >= 0) {
        current.splice(idx, 1);
      } else {
        current.push({ providerId: pid, uuid });
        const catId = resolveMemberCategory(state, { providerId: pid, uuid }).id;
        groupAutoChannels[gid] = (groupAutoChannels[gid] ?? []).filter((c) => c !== catId);
      }
      groupTargets[gid] = current;
      rerenderPreservingScroll();
    });
  });

  const readGroupFileBase64 = (file: File): Promise<{ dataUrl: string; base64: string }> =>
    new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const dataUrl = typeof reader.result === "string" ? reader.result : "";
        const comma = dataUrl.indexOf(",");
        resolve({
          dataUrl,
          base64: comma >= 0 ? dataUrl.slice(comma + 1) : "",
        });
      };
      reader.onerror = () => reject(reader.error ?? new Error("read_failed"));
      reader.readAsDataURL(file);
    });

  const appendGroupFiles = async (files: FileList | File[] | null) => {
    const gid = state.activeGroupId;
    if (!gid || !files || files.length === 0) return;
    const maxSize = 20 * 1024 * 1024;
    const current = [...(groupAttachedFiles[gid] ?? [])];
    for (const file of Array.from(files)) {
      if (current.length >= 3) {
        if (snapshot) snapshot.notice = t("单次最多附加 3 个文件");
        break;
      }
      if (file.size > maxSize) {
        if (snapshot) snapshot.notice = t("文件「{0}」超过 {1} 限制", file.name, "20MB");
        continue;
      }
      if (isPreviewDocument(file.name) || /\.(doc|xls)$/i.test(file.name)) {
        current.push(documentDraft(file));
        continue;
      }
      const mime = (file.type || "application/octet-stream").trim();
      const lowerMime = mime.toLowerCase();
      const isMedia =
        lowerMime.startsWith("image/") ||
        lowerMime.startsWith("video/") ||
        lowerMime.startsWith("audio/");
      try {
        if (!isMedia && file.size <= 60 * 1024) {
          const text = await file.text();
          if (!text.includes("\u0000")) {
            current.push({
              name: file.name,
              mimeType: mime,
              size: file.size,
              isBinary: false,
              textContent: text,
            });
            continue;
          }
        }
        const { dataUrl, base64 } = await readGroupFileBase64(file);
        current.push({
          name: file.name || `file-${Date.now()}.bin`,
          mimeType: mime,
          size: file.size,
          isBinary: true,
          dataBase64: base64,
          previewDataUrl:
            lowerMime.startsWith("image/") && file.size <= 4 * 1024 * 1024 ? dataUrl : undefined,
        });
      } catch {
        if (snapshot) snapshot.notice = t("读取文件「{0}」失败", file.name);
      }
    }
    groupAttachedFiles[gid] = current;
    rerenderPreservingScroll();
  };

  document.querySelector("#group-attach-btn")?.addEventListener("click", () => {
    document.querySelector<HTMLInputElement>("#group-file-input")?.click();
  });
  document.querySelector<HTMLInputElement>("#group-file-input")?.addEventListener("change", (ev) => {
    const input = ev.currentTarget as HTMLInputElement;
    void appendGroupFiles(input.files);
    input.value = "";
  });
  document.querySelectorAll<HTMLButtonElement>("[data-remove-group-attach-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      if (!gid) return;
      const idx = Number(btn.dataset.removeGroupAttachIdx ?? "-1");
      const arr = groupAttachedFiles[gid] ?? [];
      if (idx >= 0 && idx < arr.length) {
        arr.splice(idx, 1);
        groupAttachedFiles[gid] = arr;
        rerenderPreservingScroll();
      }
    });
  });

  const submitGroupMessage = async () => {
    const gid = state.activeGroupId;
    if (!gid || groupSending) return;
    const raw = (groupDrafts[gid] ?? "").trim();
    const files = groupAttachedFiles[gid] ?? [];
    if (!raw && files.length === 0) return;
    if (files.some(f => f.document)) {
      await openTeam(makeTeamDraft(state, { kind: "group", groupId: gid }, false, raw, files,
        groupTargets[gid] ?? [], groupAutoChannels[gid] ?? []));
      return;
    }
    const textFiles = files.filter((f) => !f.isBinary && f.textContent != null);
    const binFiles = files.filter((f) => f.isBinary && f.dataBase64);
    const attachBlock = textFiles
      .map((f) => {
        const ext = f.name.includes(".") ? f.name.split(".").pop()?.toLowerCase() ?? "text" : "text";
        return `${t("[附件: {0}]", f.name)}\n\`\`\`${ext}\n${(f.textContent ?? "").trimEnd()}\n\`\`\``;
      })
      .join("\n\n");
    const combinedContent = [raw, attachBlock].filter(Boolean).join("\n\n");
    const uploadAttachments: DirectUploadAttachment[] = binFiles.map((f) => ({
      name: f.name,
      mimeType: f.mimeType,
      dataBase64: f.dataBase64!,
      size: f.size,
    }));
    const group = state.groupChats.find((g) => g.id === gid);
    const chosen = (groupTargets[gid] ?? []).filter((t) =>
      group?.members.some((m) => sameAccountKey(m, t))
    );
    const membersForMention = (group?.members ?? []).map((m) => ({
      key: m,
      alias: resolveMemberMeta(state, m).alias,
      providerShort: memberProviderTag(m.providerId),
    }));
    const inline = extractComposerAtMentions(raw, membersForMention);
    let chosenAutoChannels: string[] = [];
    if (!inline.isAll) {
      const explicitForConflict = inline.hasMention ? inline.targets : chosen;
      const conflictCats = new Set(
        explicitForConflict.map((t) => resolveMemberCategory(state, t).id)
      );
      chosenAutoChannels = (groupAutoChannels[gid] ?? []).filter(
        (catId) =>
          !conflictCats.has(catId) &&
          (group?.members ?? []).some((m) => {
            const meta = resolveMemberMeta(state, m);
            return !meta.loggedOut && resolveMemberCategory(state, m).id === catId;
          })
      );
      groupAutoChannels[gid] = chosenAutoChannels;
    }
    const effectiveTargetMembers =
      inline.hasMention && !inline.isAll ? inline.targets : chosen;
    groupSending = true;
    forceChatScrollBottomKeys.add(`group:${gid}`);
    groupDrafts[gid] = "";
    groupAttachedFiles[gid] = [];
    render();
    restoreScrollPosition();
    let ok = false;
    try {
      ok = await callCommand("send_group_message", {
        groupId: gid,
        content: combinedContent,
        targetMembers: effectiveTargetMembers.length > 0 ? effectiveTargetMembers : null,
        autoChannels: chosenAutoChannels.length > 0 ? chosenAutoChannels : null,
        attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
      });
      if (ok) {
        if (failedGroupRetry?.groupId === gid) {
          failedGroupRetry = null;
        }
      } else {
        failedGroupRetry = { groupId: gid, text: raw };
      }
    } finally {
      groupSending = false;
      if (!ok) {
        if (!groupDrafts[gid] && raw) groupDrafts[gid] = raw;
        if ((groupAttachedFiles[gid] ?? []).length === 0 && files.length > 0) {
          groupAttachedFiles[gid] = files;
        }
      }
      render();
      restoreScrollPosition();
    }
  };

  const bindSlashTemplateMenu = (
    inputEl: HTMLTextAreaElement | null,
    menuEl: HTMLElement | null,
    onDraftChange: (nextVal: string) => void
  ): { isOpen: () => boolean; handleKeyDown: (ev: KeyboardEvent) => boolean } => {
    const templates = state.promptTemplates ?? [];
    let activeStart = -1;
    let activeIdx = 0;
    let filtered: PromptTemplate[] = [];

    const hide = () => {
      activeStart = -1;
      activeIdx = 0;
      filtered = [];
      if (menuEl) {
        menuEl.hidden = true;
        menuEl.innerHTML = "";
      }
    };

    const applyCandidate = (idx: number) => {
      const picked = filtered[idx];
      if (!picked || !inputEl || activeStart < 0) return;
      const cursor = inputEl.selectionStart ?? inputEl.value.length;
      const startPos = activeStart;
      const targetInput = inputEl;
      hide();
      const applyResolvedText = (resolvedText: string) => {
        if (!targetInput.isConnected) return;
        const val = targetInput.value;
        const safeEnd = Math.min(val.length, Math.max(startPos, cursor));
        const nextVal = val.slice(0, startPos) + resolvedText + val.slice(safeEnd);
        targetInput.value = nextVal;
        onDraftChange(nextVal);
        const nextCursor = startPos + resolvedText.length;
        try {
          targetInput.setSelectionRange(nextCursor, nextCursor);
        } catch {}
      };
      const persona = (picked.personaPrompt ?? "").trim();
      const templateBody = persona ? `${persona}\n\n${picked.content}` : picked.content;
      if (/\{\{\s*(?:clipboard|date|time|datetime)\s*\}\}/i.test(templateBody)) {
        void resolveTemplateDynamicVars(templateBody).then(applyResolvedText);
      } else {
        applyResolvedText(templateBody);
      }
    };

    const renderMenu = () => {
      if (!menuEl || filtered.length === 0) {
        hide();
        return;
      }
      if (activeIdx >= filtered.length) activeIdx = 0;
      if (activeIdx < 0) activeIdx = filtered.length - 1;
      menuEl.innerHTML =
        `<div class="group-mention-group-title">${tHtml("快捷指令模板（↑↓选择 · Enter插入）")}</div>` +
        filtered
          .map(
            (tpl, i) => `
          <button class="group-mention-item ${i === activeIdx ? "active" : ""}" data-slash-idx="${i}" type="button">
            <span class="group-mention-item-label">/${escapeHtml(tpl.shortcut)} · ${escapeHtml(tpl.title)}${(tpl.tags ?? []).slice(0, 2).map((tg) => ` <span class="tpl-tag-pill">#${escapeHtml(tg)}</span>`).join("")}${tpl.personaPrompt?.trim() ? ` <span class="tpl-persona-badge">${tHtml("含角色设定")}</span>` : ""}</span>
            <span class="group-mention-item-sub">${escapeHtml(tpl.content.slice(0, 48))}</span>
          </button>
        `
          )
          .join("");
      menuEl.hidden = false;
      menuEl.querySelectorAll<HTMLButtonElement>("[data-slash-idx]").forEach((btn) => {
        btn.addEventListener("mousedown", (ev) => {
          ev.preventDefault();
          const idx = Number(btn.dataset.slashIdx ?? "-1");
          if (idx >= 0) applyCandidate(idx);
        });
      });
      menuEl
        .querySelector<HTMLElement>(".group-mention-item.active")
        ?.scrollIntoView({ block: "nearest" });
    };

    const sync = () => {
      if (!inputEl || !menuEl || templates.length === 0) {
        hide();
        return;
      }
      const cursor = inputEl.selectionStart ?? inputEl.value.length;
      const before = inputEl.value.slice(0, cursor);
      const m = /(?:^|\s)\/([^\s]*)$/.exec(before);
      if (!m) {
        hide();
        return;
      }
      const queryLower = m[1].toLowerCase();
      const slashStart = m.index + (m[0].startsWith("/") ? 0 : 1);
      const activeAccRemark = (findAccountRecord(state, state.activeAccount)?.remark ?? "")
        .trim()
        .toLowerCase();
      const matched = templates.filter(
        (tpl) =>
          !queryLower ||
          tpl.shortcut.toLowerCase().includes(queryLower) ||
          tpl.title.toLowerCase().includes(queryLower) ||
          tpl.content.toLowerCase().includes(queryLower) ||
          (tpl.tags ?? []).some((tg) => tg.toLowerCase().includes(queryLower))
      );
      if (matched.length === 0) {
        hide();
        return;
      }
      if (activeAccRemark) {
        matched.sort((a, b) => {
          const aHit = (a.tags ?? []).some((tg) => tg.trim().toLowerCase() === activeAccRemark) ? 1 : 0;
          const bHit = (b.tags ?? []).some((tg) => tg.trim().toLowerCase() === activeAccRemark) ? 1 : 0;
          return bHit - aHit;
        });
      }
      activeStart = slashStart;
      filtered = matched.slice(0, 12);
      activeIdx = 0;
      renderMenu();
    };

    inputEl?.addEventListener("input", sync);
    inputEl?.addEventListener("click", sync);
    inputEl?.addEventListener("blur", () => {
      window.setTimeout(hide, 120);
    });

    return {
      isOpen: () => Boolean(menuEl && !menuEl.hidden && filtered.length > 0),
      handleKeyDown: (ev: KeyboardEvent) => {
        if (!menuEl || menuEl.hidden || filtered.length === 0) return false;
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          activeIdx = (activeIdx + 1) % filtered.length;
          renderMenu();
          return true;
        }
        if (ev.key === "ArrowUp") {
          ev.preventDefault();
          activeIdx = (activeIdx - 1 + filtered.length) % filtered.length;
          renderMenu();
          return true;
        }
        if ((ev.key === "Enter" && !ev.isComposing) || ev.key === "Tab") {
          ev.preventDefault();
          applyCandidate(activeIdx);
          return true;
        }
        if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          hide();
          return true;
        }
        return false;
      },
    };
  };

  const groupInputEl = document.querySelector<HTMLTextAreaElement>("#group-chat-input");
  if (groupInputEl && state.activeGroupId) {
    const activeGid = state.activeGroupId;
    const activeGroup = state.groupChats.find((g) => g.id === activeGid);
    const mentionMenuEl = document.querySelector<HTMLElement>("#group-mention-menu");
    const targetHintEl = document.querySelector<HTMLElement>("#group-target-hint");

    type MentionCandidate = { label: string; sub: string; insert: string; groupLabel?: string };
    const composerMembers = (activeGroup?.members ?? []).map((m) => ({
      key: m,
      alias: resolveMemberMeta(state, m).alias,
      providerShort: memberProviderTag(m.providerId),
      categoryId: resolveMemberCategory(state, m).id,
    }));
    const activeWorkflowMode: GroupWorkflowMode = activeGroup?.workflowMode ?? "parallel";
    const activeRelayHops = activeGroup?.maxRelayHops ?? 2;
    const composerCategories = activeGroup
      ? groupByMemberCategory(
          state,
          activeGroup.members
            .filter((m) => !resolveMemberMeta(state, m).loggedOut)
            .map((m) => ({ key: m }))
        )
      : [];
    const mentionCandidates: MentionCandidate[] = activeGroup
      ? [
          {
            label: t("全体成员"),
            sub: t("向全部有效成员转发"),
            insert: getLanguage() === "en" ? "all" : "全体成员",
          },
          ...groupByMemberCategory(
            state,
            activeGroup.members.map((m) => ({ key: m }))
          ).flatMap((cat) =>
            cat.items.map(({ key: m }) => {
              const meta = resolveMemberMeta(state, m);
              const tag = memberProviderTag(m.providerId);
              const disambig = formatDisambiguatedMentionLabel(
                meta.alias,
                tag,
                m.uuid,
                composerMembers
              );
              const roleText = (activeGroup.memberRoles ?? []).find((r) =>
                sameAccountKey(r.member, m)
              )?.role;
              return {
                label: disambig,
                sub: meta.loggedOut
                  ? t("{0} · 未登录", cat.label)
                  : meta.pageError
                    ? t("{0} · 状态异常", cat.label)
                    : roleText
                      ? `${cat.label} · ${roleText}`
                      : cat.label,
                insert: disambig,
                groupLabel: cat.label,
              };
            })
          ),
        ]
      : [];

    let filteredMentions: MentionCandidate[] = [];
    let activeMentionStart = -1;
    let activeMentionIdx = 0;

    const findActiveAtQuery = (
      val: string,
      cursor: number
    ): { start: number; query: string } | null => {
      const before = val.slice(0, cursor);
      for (let i = before.length - 1; i >= 0; i -= 1) {
        const ch = before[i];
        if (/\s/.test(ch)) return null;
        if (ch === "@") {
          if (i > 0 && isAsciiWordChar(before[i - 1])) return null;
          return { start: i, query: before.slice(i + 1) };
        }
      }
      return null;
    };

    const syncInlineMentionAutoExclusion = () => {
      if (!activeGroup) return;
      const inline = extractComposerAtMentions(groupInputEl.value, composerMembers);
      if (!inline.hasMention) return;
      const prevAuto = groupAutoChannels[activeGid] ?? [];
      if (prevAuto.length === 0) return;

      let nextAuto = prevAuto;
      if (inline.isAll) {
        nextAuto = [];
      } else {
        const conflictCats = new Set(
          inline.targets.map((t) => resolveMemberCategory(state, t).id)
        );
        nextAuto = prevAuto.filter((catId) => !conflictCats.has(catId));
      }

      if (nextAuto.length !== prevAuto.length) {
        groupAutoChannels[activeGid] = nextAuto;
        const removed = prevAuto.filter((c) => !nextAuto.includes(c));
        for (const catId of removed) {
          document
            .querySelector(`[data-group-target-auto="${CSS.escape(catId)}"]`)
            ?.classList.remove("active");
          const catInfo = composerCategories.find((c) => c.id === catId);
          const allSelected = Boolean(
            catInfo &&
              catInfo.items.length > 0 &&
              catInfo.items.every((m) =>
                (groupTargets[activeGid] ?? []).some((t) => sameAccountKey(t, m.key))
              )
          );
          if (!allSelected) {
            document
              .querySelector(`[data-group-target-cat="${CSS.escape(catId)}"]`)
              ?.classList.remove("active");
          }
        }
        const validSelected = (groupTargets[activeGid] ?? []).filter((t) =>
          activeGroup.members.some((m) => sameAccountKey(m, t))
        );
        if (validSelected.length === 0 && nextAuto.length === 0) {
          document.querySelector('[data-group-target="all"]')?.classList.add("active");
        }
      }
    };

    const updateComposerHint = () => {
      if (!targetHintEl || !activeGroup) return;
      const validSelected = (groupTargets[activeGid] ?? []).filter((t) =>
        activeGroup.members.some((m) => sameAccountKey(m, t))
      );
      const validAutoLabels = (groupAutoChannels[activeGid] ?? [])
        .map((id) => {
          const cat = composerCategories.find((c) => c.id === id);
          return cat ? { id: cat.id, label: cat.label } : null;
        })
        .filter((x): x is { id: string; label: string } => Boolean(x));
      targetHintEl.textContent = formatComposerHintText(
        groupInputEl.value,
        validSelected,
        composerMembers,
        activeWorkflowMode,
        activeRelayHops,
        validAutoLabels
      );
    };

    const hideMentionMenu = () => {
      filteredMentions = [];
      activeMentionStart = -1;
      activeMentionIdx = 0;
      if (mentionMenuEl) {
        mentionMenuEl.hidden = true;
        mentionMenuEl.innerHTML = "";
      }
    };

    const applyMentionCandidate = (idx: number) => {
      const picked = filteredMentions[idx];
      if (!picked || activeMentionStart < 0) return;
      const cursor = groupInputEl.selectionStart ?? groupInputEl.value.length;
      const val = groupInputEl.value;
      const inserted = `@${picked.insert} `;
      const nextVal = val.slice(0, activeMentionStart) + inserted + val.slice(cursor);
      groupInputEl.value = nextVal;
      groupDrafts[activeGid] = nextVal;
      const nextCursor = activeMentionStart + inserted.length;
      groupInputEl.setSelectionRange(nextCursor, nextCursor);
      hideMentionMenu();
      syncInlineMentionAutoExclusion();
      updateComposerHint();
    };

    const renderMentionMenu = () => {
      if (!mentionMenuEl || filteredMentions.length === 0) {
        hideMentionMenu();
        return;
      }
      if (activeMentionIdx >= filteredMentions.length) activeMentionIdx = 0;
      if (activeMentionIdx < 0) activeMentionIdx = filteredMentions.length - 1;
      let prevGroup = "";
      mentionMenuEl.innerHTML = filteredMentions
        .map((c, i) => {
          let headerHtml = "";
          if (c.groupLabel && c.groupLabel !== prevGroup) {
            prevGroup = c.groupLabel;
            headerHtml = `<div class="group-mention-group-title">${escapeHtml(c.groupLabel)}</div>`;
          }
          return `
            ${headerHtml}
            <button
              class="group-mention-item ${i === activeMentionIdx ? "active" : ""}"
              data-mention-idx="${i}"
              type="button"
            >
              <span class="group-mention-item-label">@${escapeHtml(c.label)}</span>
              <span class="group-mention-item-sub">${escapeHtml(c.sub)}</span>
            </button>
          `;
        })
        .join("");
      mentionMenuEl.hidden = false;
      mentionMenuEl.querySelectorAll<HTMLButtonElement>("[data-mention-idx]").forEach((btn) => {
        btn.addEventListener("mousedown", (ev) => {
          ev.preventDefault();
          const idx = Number(btn.dataset.mentionIdx ?? "-1");
          if (idx >= 0) applyMentionCandidate(idx);
        });
      });
      mentionMenuEl
        .querySelector<HTMLElement>(".group-mention-item.active")
        ?.scrollIntoView({ block: "nearest" });
    };

    const syncMentionMenu = () => {
      if (!mentionMenuEl || mentionCandidates.length === 0) {
        hideMentionMenu();
        return;
      }
      const cursor = groupInputEl.selectionStart ?? groupInputEl.value.length;
      const activeAt = findActiveAtQuery(groupInputEl.value, cursor);
      if (!activeAt) {
        hideMentionMenu();
        return;
      }
      const q = activeAt.query.trim().toLowerCase();
      const matched = mentionCandidates.filter(
        (c) =>
          !q ||
          c.label.toLowerCase().includes(q) ||
          c.sub.toLowerCase().includes(q)
      );
      if (matched.length === 0) {
        hideMentionMenu();
        return;
      }
      activeMentionStart = activeAt.start;
      filteredMentions = matched;
      activeMentionIdx = 0;
      renderMentionMenu();
    };

    const groupSlashMenuCtrl = bindSlashTemplateMenu(
      groupInputEl,
      document.querySelector<HTMLElement>("#group-slash-menu"),
      (nextVal) => {
        groupDrafts[activeGid] = nextVal;
      }
    );

    groupInputEl.addEventListener("input", () => {
      groupDrafts[activeGid] = groupInputEl.value;
      syncInlineMentionAutoExclusion();
      updateComposerHint();
      syncMentionMenu();
    });
    groupInputEl.addEventListener("click", () => {
      syncMentionMenu();
    });
    groupInputEl.addEventListener("blur", () => {
      window.setTimeout(hideMentionMenu, 120);
    });
    groupInputEl.addEventListener("dragover", (ev) => {
      ev.preventDefault();
    });
    groupInputEl.addEventListener("drop", (ev) => {
      if (ev.dataTransfer?.files?.length) {
        ev.preventDefault();
        void appendGroupFiles(ev.dataTransfer.files);
      }
    });
    groupInputEl.addEventListener("paste", (ev) => {
      const files = ev.clipboardData?.files;
      if (files && files.length > 0) {
        ev.preventDefault();
        void appendGroupFiles(files);
      }
    });
    groupInputEl.addEventListener("keydown", (ev) => {
      if (mentionMenuEl && !mentionMenuEl.hidden && filteredMentions.length > 0) {
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          activeMentionIdx = (activeMentionIdx + 1) % filteredMentions.length;
          renderMentionMenu();
          return;
        }
        if (ev.key === "ArrowUp") {
          ev.preventDefault();
          activeMentionIdx =
            (activeMentionIdx - 1 + filteredMentions.length) % filteredMentions.length;
          renderMentionMenu();
          return;
        }
        if ((ev.key === "Enter" && !ev.isComposing) || ev.key === "Tab") {
          ev.preventDefault();
          applyMentionCandidate(activeMentionIdx);
          return;
        }
        if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          hideMentionMenu();
          return;
        }
      }
      if (groupSlashMenuCtrl.handleKeyDown(ev)) {
        return;
      }
      if (ev.key === "Enter" && !ev.isComposing && (!ev.shiftKey || ev.metaKey || ev.ctrlKey)) {
        ev.preventDefault();
        void submitGroupMessage();
      }
    });
  }

  document.querySelector("#group-send-btn")?.addEventListener("click", () => {
    void submitGroupMessage();
  });

  document.querySelector("#theme-toggle-btn")?.addEventListener("click", () => {
    cycleThemeMode();
  });

  const openSettingsModal = async (initialTab: SettingsTab = "general", force = false) => {
    if (!force && modal.kind !== "none") return;
    settingsMaskAccountEmailDraft = Boolean(state.settings.maskAccountEmail);
    settingsAutoQuotaRelayDraft = Boolean(state.settings.autoQuotaRelayEnabled);
    settingsQuickAskShortcutDraft = state.settings.quickAskShortcut ?? "";
    settingsFloatingBallDraft = Boolean(state.settings.floatingBallEnabled);
    settingsMuseApprovalModeDraft =
      state.settings.museApprovalMode ?? (state.settings.autoApprove ? "smartSafe" : "manual");
    void refreshMcpPendingApprovals().then(() => {
      if (modal.kind === "settings") rerenderPreservingScroll();
    });
    const bridgeCfg = state.settings.browserBridge;
    const openingModal: ModalMode = {
      kind: "settings",
      tab: initialTab,
      minimizeToTray: state.settings.minimizeToTray,
      globalShortcut: state.settings.globalShortcut,
      autoApprove: Boolean(state.settings.autoApprove),
      isolateSameProxyKeepAlive: Boolean(state.settings.isolateSameProxyKeepAlive),
      maxWarmDesktopViews: Math.max(2, Math.min(24, state.settings.maxWarmDesktopViews ?? 10)),
      idleReclaimMins: Math.max(0, Math.min(180, state.settings.idleReclaimMins ?? 30)),
      silentSyncIntervalMins: state.settings.silentSyncIntervalMins ?? 15,
      enableProtocolTransport: state.settings.enableProtocolTransport ?? true,
      uiZoomPercent: clampUiZoomPercent(state.settings.uiZoomPercent),
      replyNotificationEnabled: state.settings.replyNotificationEnabled ?? true,
      replySoundEnabled: state.settings.replySoundEnabled ?? true,
      replySoundPreset: resolveReplySoundPreset(state.settings.replySoundPreset).id,
      replySoundVolume: Math.max(10, Math.min(100, state.settings.replySoundVolume ?? 85)),
      replySoundCustomName: state.settings.replySoundCustomName ?? null,
      replySoundCustomDataUrl: state.settings.replySoundCustomDataUrl ?? null,
      clearReplySoundCustom: false,
      notifyOnlyWhenBackground: Boolean(state.settings.notifyOnlyWhenBackground),
      lowQuotaAlertThresholdPct: Math.max(0, Math.min(95, state.settings.lowQuotaAlertThresholdPct ?? 10)),
      autoFailoverEnabled: state.settings.autoFailoverEnabled ?? true,
      persistentKeepAliveEnabled: state.settings.persistentKeepAliveEnabled ?? true,
      bridgeEnabled: Boolean(bridgeCfg?.enabled),
      bridgePort: bridgeCfg?.port && bridgeCfg.port >= 1024 ? bridgeCfg.port : 17865,
      bridgeMaxSteps: bridgeCfg?.maxAgentSteps && bridgeCfg.maxAgentSteps >= 1 ? bridgeCfg.maxAgentSteps : 12,
      bridgeRequireApproval: bridgeCfg?.requireApprovalForSensitive ?? true,
      bridgeStatus: null,
      bridgeSaving: false,
      bridgeMessage: null,
      imStatuses: [],
      imEditing: null,
      imSaving: false,
      imMessage: null,
      imWechatQr: null,
      imWechatQrStatus: null,
      imWechatQrPolling: false,
    };
    await setModal(openingModal);
    if (!isMobilePlatform(state.platform)) {
      void refreshDesktopMemorySummary();
      invoke<ImChannelRuntimeStatus[]>("get_im_channel_statuses")
        .then((list) => {
          if (modal === openingModal && modal.kind === "settings") {
            modal.imStatuses = list;
            render();
          }
        })
        .catch(() => {});
      startImStatusPolling(openingModal);
    }
  };

  document.querySelector("#settings-btn")?.addEventListener("click", () => {
    void openSettingsModal(hasLocalReview() ? "integrations" : "general");
  });
  bindLocalControls(state);
  document.querySelectorAll<HTMLElement>("[data-open-im-settings]").forEach((btn) => {
    btn.addEventListener("click", () => {
      void openSettingsModal("integrations");
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-settings-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const nextTab = btn.dataset.settingsTab as SettingsTab | undefined;
      if (!nextTab || modal.tab === nextTab) return;
      modal.tab = nextTab;
      modalInnerScrollTops[".settings-tab-body"] = 0;
      render();
      const bodyEl = document.querySelector<HTMLElement>(".settings-tab-body");
      if (bodyEl) bodyEl.scrollTop = 0;
    });
  });

  document.querySelector<HTMLSelectElement>("#modal-language-select")?.addEventListener("change", async (event) => {
    const value = (event.currentTarget as HTMLSelectElement).value;
    if (value !== "zh-CN" && value !== "en") return;
    await ensureLocaleLoaded(value);
    setLanguage(value);
    void syncNativeLanguage();
    rerenderPreservingScroll();
    document.querySelector<HTMLSelectElement>("#modal-language-select")?.focus({ preventScroll: true });
  });

  const syncZoomControlsDom = (zoomVal: number) => {
    const slider = document.querySelector<HTMLInputElement>("#modal-ui-zoom-slider");
    if (slider) slider.value = String(zoomVal);
    const pctEl = document.querySelector("#modal-ui-zoom-pct");
    if (pctEl) pctEl.textContent = `${zoomVal}%`;
    document.querySelectorAll<HTMLButtonElement>("[data-ui-zoom-preset]").forEach((btn) => {
      btn.classList.toggle("active", Number(btn.dataset.uiZoomPreset) === zoomVal);
    });
  };
  document.querySelector<HTMLInputElement>("#modal-ui-zoom-slider")?.addEventListener("input", (ev) => {
    if (modal.kind !== "settings") return;
    const val = clampUiZoomPercent(Number((ev.currentTarget as HTMLInputElement).value));
    modal.uiZoomPercent = val;
    syncZoomControlsDom(val);
    void applyFrontendUiZoom(val, false);
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ui-zoom-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const val = clampUiZoomPercent(Number(btn.dataset.uiZoomPreset));
      modal.uiZoomPercent = val;
      syncZoomControlsDom(val);
      void applyFrontendUiZoom(val, false);
    });
  });
  document.querySelector("#modal-ui-zoom-reset-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving) return;
    modal.uiZoomPercent = 100;
    syncZoomControlsDom(100);
    void applyFrontendUiZoom(100, false);
  });

  document.querySelector("#sync-btn")?.addEventListener("click", () => {
    void openSyncModal();
  });

  document.querySelector("#sync-account-picker-toggle")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.accountPickerExpanded = !modal.accountPickerExpanded;
    render();
  });

  document.querySelector("#sync-account-select-all")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.selectedAccountKeys = state.accounts.map((a) => `${a.providerId}:${a.uuid}`);
    modal.error = undefined;
    render();
  });

  document.querySelector("#sync-account-select-none")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.selectedAccountKeys = [];
    modal.error = undefined;
    render();
  });

  document.querySelectorAll<HTMLInputElement>(".sync-account-pick-cb").forEach((cb) => {
    cb.addEventListener("change", (ev) => {
      if (modal.kind !== "sync") return;
      const el = ev.currentTarget as HTMLInputElement;
      const key = (el.dataset.accountKey || "").trim();
      if (!key) return;
      const lower = key.toLowerCase();
      const next = modal.selectedAccountKeys.filter((k) => k.toLowerCase() !== lower);
      if (el.checked) {
        next.push(key);
      }
      modal.selectedAccountKeys = next;
      modal.error = undefined;
      const countEl = document.querySelector("#sync-account-picker-count");
      if (countEl) {
        const set = new Set(next.map((k) => k.toLowerCase()));
        const total = state.accounts.length;
        const selected = state.accounts.filter((a) =>
          set.has(`${a.providerId}:${a.uuid}`.toLowerCase())
        ).length;
        countEl.textContent =
          selected === total ? t("同步 / 导出账号：全部 {0} 个", total) : t("同步 / 导出账号：已选 {0} / {1} 个", selected, total);
      }
    });
  });

  document.querySelector<HTMLInputElement>("#sync-include-proxy-toggle")?.addEventListener("change", (ev) => {
    const cur = modal;
    if (cur.kind !== "sync") return;
    const checked = Boolean((ev.currentTarget as HTMLInputElement).checked);
    cur.includeProxy = checked;
    cur.webdavAutoIncludeProxy = checked;
    try {
      localStorage.setItem(SYNC_INCLUDE_PROXY_KEY, checked ? "1" : "0");
    } catch {
    }
    const autoProxyEl = document.querySelector<HTMLInputElement>("#sync-webdav-auto-proxy");
    if (autoProxyEl) autoProxyEl.checked = checked;
    cur.error = undefined;
    cur.copyHint = undefined;
    if (state.settings.webdav?.provider === "self_hosted" && state.settings.webdav?.authToken) {
      void invoke<ManagerSnapshot>("update_cloud_sync_config", {
        config: buildCloudRequestConfig(cur),
        syncPassphrase: cur.webdavSyncPassDraft,
        autoSyncEnabled: cur.selfHostedRealtimeEnabled,
        autoPullOnStartup: true,
        autoPushOnAuth: true,
        autoPullOnResume: true,
        autoPushIntervalMins: cur.webdavAutoIntervalMins,
        autoIncludeProxy: checked,
      })
        .then((nextSnap) => {
          snapshot = nextSnap;
          invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
        })
        .catch(() => {});
    }
  });

  document.querySelector<HTMLInputElement>("#sync-relay-toggle")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.relayEnabled = Boolean((ev.currentTarget as HTMLInputElement).checked);
    modal.error = undefined;
    modal.copyHint = undefined;
    render();
  });

  document.querySelector<HTMLInputElement>("#sync-relay-url")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    const val = (ev.currentTarget as HTMLInputElement).value;
    modal.relayUrlDraft = val;
    try {
      const trimmed = val.trim();
      if (trimmed) {
        localStorage.setItem("maam_sync_relay_url", trimmed);
      } else {
        localStorage.removeItem("maam_sync_relay_url");
      }
    } catch {
    }
    modal.error = undefined;
  });

  document.querySelector("#sync-tab-lan")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.tab = "lan";
    modal.error = undefined;
    modal.copyHint = undefined;
    modal.webdavHint = undefined;
    render();
  });

  document.querySelector("#sync-tab-webdav")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.tab = "webdav";
    modal.error = undefined;
    modal.copyHint = undefined;
    modal.webdavHint = undefined;
    render();
  });

  document.querySelector("#sync-tab-file")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.tab = "file";
    modal.error = undefined;
    modal.copyHint = undefined;
    modal.webdavHint = undefined;
    render();
  });

  const buildCloudRequestConfig = (cur: Extract<typeof modal, { kind: "sync" }>) => ({
    provider: cur.cloudProvider,
    url: cur.webdavUrlDraft.trim(),
    username: cur.webdavUserDraft.trim(),
    password: cur.webdavPassDraft,
    filename: cur.webdavFilenameDraft.trim() || null,
    authHeaderName: cur.cloudAuthHeaderDraft.trim(),
    authToken: cur.cloudAuthTokenDraft.trim(),
    gistId: cur.cloudGistIdDraft.trim(),
    slotId: cur.cloudSlotIdDraft.trim() || "default",
    syncRealtimeEnabled: cur.selfHostedRealtimeEnabled,
  });

  const syncCloudModalDrafts = (
    cur: Extract<typeof modal, { kind: "sync" }>,
    snap: ManagerSnapshot
  ) => {
    const w = snap.settings.webdav;
    if (!w) return;
    cur.cloudProvider = normalizeCloudProviderUi(w.provider);
    cur.cloudDraftsByProvider = {};
    cur.webdavUrlDraft = w.url ?? "";
    cur.webdavUserDraft = w.username ?? "";
    cur.webdavPassDraft = w.password ?? "";
    cur.webdavFilenameDraft = w.filename || "maam-sync.maam";
    cur.cloudAuthHeaderDraft = w.authHeaderName ?? "";
    cur.cloudAuthTokenDraft = w.authToken ?? "";
    cur.cloudGistIdDraft = w.gistId ?? "";
    cur.cloudSlotIdDraft = w.slotId || "default";
    cur.webdavSyncPassDraft = w.syncPassphrase ?? "";
    cur.webdavAutoEnabled = Boolean(w.autoSyncEnabled);
    cur.webdavAutoPullStartup = w.autoPullOnStartup ?? true;
    cur.cloudAutoPushOnAuth = w.autoPushOnAuth ?? true;
    cur.cloudAutoPullOnResume = w.autoPullOnResume ?? true;
    cur.webdavAutoIntervalMins = w.autoPushIntervalMins ?? 15;
    const savedProxy = loadSavedIncludeProxy(Boolean(w.autoIncludeProxy));
    cur.webdavAutoIncludeProxy = savedProxy;
    cur.includeProxy = savedProxy;
    cur.selfHostedRealtimeEnabled = w.syncRealtimeEnabled ?? true;
  };

  document.querySelectorAll<HTMLButtonElement>("[data-cloud-provider]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "sync") return;
      const next = (btn.dataset.cloudProvider || "webdav") as CloudSyncProvider;
      if (next === modal.cloudProvider) return;
      modal.cloudDraftsByProvider ??= {};
      modal.cloudDraftsByProvider[modal.cloudProvider] = {
        url: modal.webdavUrlDraft,
        username: modal.webdavUserDraft,
        password: modal.webdavPassDraft,
        filename: modal.webdavFilenameDraft,
        authHeaderName: modal.cloudAuthHeaderDraft,
        authToken: modal.cloudAuthTokenDraft,
        gistId: modal.cloudGistIdDraft,
        slotId: modal.cloudSlotIdDraft,
      };
      const savedProvider = state.settings.webdav?.provider ?? "webdav";
      const restored =
        modal.cloudDraftsByProvider[next] ??
        (next === savedProvider && state.settings.webdav
          ? {
              url: state.settings.webdav.url ?? "",
              username: state.settings.webdav.username ?? "",
              password: state.settings.webdav.password ?? "",
              filename: state.settings.webdav.filename || "maam-sync.maam",
              authHeaderName: state.settings.webdav.authHeaderName ?? "",
              authToken: state.settings.webdav.authToken ?? "",
              gistId: state.settings.webdav.gistId ?? "",
              slotId: state.settings.webdav.slotId || "default",
            }
          : {
              url: "",
              username: "",
              password: "",
              filename: "maam-sync.maam",
              authHeaderName: "",
              authToken: "",
              gistId: "",
              slotId: "default",
            });
      modal.cloudProvider = next;
      modal.webdavUrlDraft = restored.url;
      modal.webdavUserDraft = restored.username;
      modal.webdavPassDraft = restored.password;
      modal.webdavFilenameDraft = restored.filename;
      modal.cloudAuthHeaderDraft = restored.authHeaderName;
      modal.cloudAuthTokenDraft = restored.authToken;
      modal.cloudGistIdDraft = restored.gistId;
      modal.cloudSlotIdDraft = restored.slotId;
      modal.cloudConfigQr = null;
      modal.webdavHint = undefined;
      modal.error = undefined;
      render();
    });
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-url")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavUrlDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
    modal.webdavHint = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-user")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavUserDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-filename")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavFilenameDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-header")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAuthHeaderDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-token")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAuthTokenDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-gist-id")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudGistIdDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-slot")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudSlotIdDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-sync-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavSyncPassDraft = (ev.currentTarget as HTMLInputElement).value;
    const mirror = document.querySelector<HTMLInputElement>("#sync-sh-e2ee-pass");
    if (mirror && mirror.value !== modal.webdavSyncPassDraft) {
      mirror.value = modal.webdavSyncPassDraft;
    }
    modal.error = undefined;
  });

  document.querySelectorAll<HTMLButtonElement>("[data-sh-auth-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "sync") return;
      const mode = btn.dataset.shAuthMode === "register" ? "register" : "login";
      if (modal.selfHostedAuthMode === mode) return;
      modal.selfHostedAuthMode = mode;
      modal.error = undefined;
      render();
    });
  });

  document.querySelector<HTMLInputElement>("#sync-sh-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.selfHostedPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-sh-invite")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.selfHostedInviteDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-sh-e2ee-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavSyncPassDraft = (ev.currentTarget as HTMLInputElement).value;
    const mirror = document.querySelector<HTMLInputElement>("#sync-webdav-sync-pass");
    if (mirror && mirror.value !== modal.webdavSyncPassDraft) {
      mirror.value = modal.webdavSyncPassDraft;
    }
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-sh-realtime")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.selfHostedRealtimeEnabled = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector("#sync-sh-submit-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedAuthBusy) return;
    cur.selfHostedAuthBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("self_hosted_sync_auth", {
        url: cur.webdavUrlDraft.trim(),
        username: cur.webdavUserDraft.trim(),
        password: cur.selfHostedPassDraft,
        inviteCode:
          cur.selfHostedAuthMode === "register" && cur.selfHostedInviteDraft.trim()
            ? cur.selfHostedInviteDraft.trim()
            : null,
        syncPassphrase: cur.webdavSyncPassDraft,
        isRegister: cur.selfHostedAuthMode === "register",
        syncRealtimeEnabled: cur.selfHostedRealtimeEnabled,
      });
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        syncCloudModalDrafts(cur, snapshot);
        cur.selfHostedPassDraft = "";
        cur.selfHostedInviteDraft = "";
        cur.webdavHint =
          cur.selfHostedAuthMode === "register"
            ? t("自建同步账号注册并连接成功")
            : t("自建同步账号登录成功");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedAuthBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-sh-pull-events-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedPullEventsBusy) return;
    cur.selfHostedPullEventsBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("self_hosted_sync_pull_events_now");
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.webdavHint = snapshot.settings.webdav?.lastSyncStatus || t("实时消息同步完成");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedPullEventsBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-sh-devices-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedDevicesBusy) return;
    if (cur.selfHostedDevicesOpen && cur.selfHostedDevices) {
      cur.selfHostedDevicesOpen = false;
      render();
      return;
    }
    cur.selfHostedDevicesBusy = true;
    cur.error = undefined;
    render();
    try {
      const devices = await invoke<SelfHostedDeviceInfo[]>("self_hosted_sync_list_devices");
      if (modal === cur) {
        cur.selfHostedDevices = devices;
        cur.selfHostedDevicesOpen = true;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedDevicesBusy = false;
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-revoke-device]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      const devId = btn.dataset.revokeDevice || "";
      if (cur.kind !== "sync" || !devId || cur.selfHostedRevokingId) return;
      cur.selfHostedRevokingId = devId;
      cur.error = undefined;
      render();
      try {
        const nextDevices = await invoke<SelfHostedDeviceInfo[]>(
          "self_hosted_sync_revoke_device",
          { deviceId: devId }
        );
        await ensureLocaleLoaded(getLanguage());
  snapshot = await invoke<ManagerSnapshot>("get_manager_state");
        invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
        if (modal === cur) {
          cur.selfHostedDevices = nextDevices;
          if (nextDevices.length === 0) {
            cur.selfHostedDevicesOpen = false;
            syncCloudModalDrafts(cur, snapshot);
          }
          cur.webdavHint = t("已踢出指定设备");
        }
      } catch (err) {
        if (modal === cur) cur.error = String(err);
      } finally {
        if (modal === cur) {
          cur.selfHostedRevokingId = null;
          render();
        }
      }
    });
  });

  document.querySelector("#sync-sh-logout-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedLogoutBusy) return;
    cur.selfHostedLogoutBusy = true;
    cur.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("self_hosted_sync_logout");
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        syncCloudModalDrafts(cur, snapshot);
        cur.selfHostedDevices = null;
        cur.selfHostedDevicesOpen = false;
        cur.webdavHint = t("已退出自建同步账号");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedLogoutBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-webdav-test-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavTestBusy) return;
    cur.webdavTestBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      const res = await invoke<CloudSyncTestResult>("test_cloud_sync", {
        config: buildCloudRequestConfig(cur),
      });
      if (modal === cur) {
        if (res.resolvedGistId && !cur.cloudGistIdDraft.trim()) {
          cur.cloudGistIdDraft = res.resolvedGistId;
        }
        cur.webdavHint = res.message;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavTestBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-webdav-push-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavPushBusy || cur.webdavPullBusy) return;
    if ((snapshot?.accounts.length ?? 0) > 0 && cur.selectedAccountKeys.length === 0) {
      cur.error = t("请至少选择一个要同步的账号");
      render();
      return;
    }
    cur.webdavPushBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<CloudSyncPushResult>("push_cloud_sync", {
        config: buildCloudRequestConfig(cur),
        passphrase: cur.webdavSyncPassDraft,
        includeProxy: cur.includeProxy,
        accountKeys: cur.selectedAccountKeys,
      });
      if (modal === cur) {
        const kb = Math.max(1, Math.round(res.sizeBytes / 1024));
        const gistNote =
          res.resolvedGistId && !cur.cloudGistIdDraft.trim()
            ? t("（已自动创建私有 Gist：{0}）", res.resolvedGistId)
            : "";
        if (res.resolvedGistId) {
          cur.cloudGistIdDraft = res.resolvedGistId;
        }
        cur.webdavHint =
          t("已加密上传 {0} 个账号（含 {1} 个登录态，约 {2} KB）", res.accountCount, res.cookieAccountCount, kb) +
          gistNote;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavPushBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-webdav-pull-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavPullBusy || cur.webdavPushBusy) return;
    cur.webdavPullBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<ImportSyncBundleResponse>("pull_cloud_sync", {
        config: buildCloudRequestConfig(cur),
        passphrase: cur.webdavSyncPassDraft,
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavPullBusy = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-auto-enabled")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavAutoEnabled = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-webdav-auto-pull")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavAutoPullStartup = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-cloud-auto-push-auth")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAutoPushOnAuth = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-cloud-auto-pull-resume")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAutoPullOnResume = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-webdav-auto-proxy")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    const checked = (ev.currentTarget as HTMLInputElement).checked;
    modal.webdavAutoIncludeProxy = checked;
    modal.includeProxy = checked;
    try {
      localStorage.setItem(SYNC_INCLUDE_PROXY_KEY, checked ? "1" : "0");
    } catch {
    }
    const topEl = document.querySelector<HTMLInputElement>("#sync-include-proxy-toggle");
    if (topEl) topEl.checked = checked;
  });
  document.querySelector<HTMLSelectElement>("#sync-webdav-auto-interval")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavAutoIntervalMins = Number((ev.currentTarget as HTMLSelectElement).value) || 15;
  });
  document.querySelector("#sync-webdav-auto-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavAutoSaving) return;
    cur.webdavAutoSaving = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      const isSelfHosted = cur.cloudProvider === "self_hosted";
      snapshot = await invoke<ManagerSnapshot>("update_cloud_sync_config", {
        config: buildCloudRequestConfig(cur),
        syncPassphrase: cur.webdavSyncPassDraft,
        autoSyncEnabled: isSelfHosted ? cur.selfHostedRealtimeEnabled : cur.webdavAutoEnabled,
        autoPullOnStartup: isSelfHosted ? true : cur.webdavAutoPullStartup,
        autoPushOnAuth: isSelfHosted ? true : cur.cloudAutoPushOnAuth,
        autoPullOnResume: isSelfHosted ? true : cur.cloudAutoPullOnResume,
        autoPushIntervalMins: cur.webdavAutoIntervalMins,
        autoIncludeProxy: isSelfHosted ? cur.includeProxy : cur.webdavAutoIncludeProxy,
      });
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.webdavHint = t("同步设置已保存");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavAutoSaving = false;
        render();
      }
    }
  });

  document.querySelector("#sync-cloud-cfg-gen-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.cloudConfigQrBusy) return;
    cur.cloudConfigQrBusy = true;
    cur.error = undefined;
    render();
    try {
      const isSelfHosted = cur.cloudProvider === "self_hosted";
      const qr = await invoke<CloudSyncConfigQrResult>("export_cloud_sync_config_qr", {
        config: buildCloudRequestConfig(cur),
        syncPassphrase: cur.webdavSyncPassDraft,
        autoSyncEnabled: isSelfHosted ? cur.selfHostedRealtimeEnabled : cur.webdavAutoEnabled,
        autoPullOnStartup: isSelfHosted ? true : cur.webdavAutoPullStartup,
        autoPushOnAuth: isSelfHosted ? true : cur.cloudAutoPushOnAuth,
        autoPullOnResume: isSelfHosted ? true : cur.cloudAutoPullOnResume,
        autoPushIntervalMins: cur.webdavAutoIntervalMins,
        autoIncludeProxy: isSelfHosted ? cur.includeProxy : cur.webdavAutoIncludeProxy,
      });
      if (modal === cur) {
        cur.cloudConfigQr = qr;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.cloudConfigQrBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-cloud-cfg-copy-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || !cur.cloudConfigQr) return;
    try {
      await navigator.clipboard.writeText(cur.cloudConfigQr.configUri);
      cur.webdavHint = t("已复制配置串");
    } catch {
      cur.webdavHint = t("复制失败，请手动复制配置串");
    }
    render();
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-cfg-input")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudConfigImportDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  const applyCloudConfigUri = async (
    cur: Extract<typeof modal, { kind: "sync" }>,
    rawUri: string
  ) => {
    const uri = rawUri.trim();
    if (!uri) {
      cur.error = t("请先粘贴 maam-cloud-cfg:// 配置串");
      render();
      return;
    }
    if (cur.webdavSyncPassDraft.trim().length < 4) {
      cur.error = t("请先输入源设备使用的端到端加密口令，再导入配置码");
      render();
      return;
    }
    cur.cloudConfigImportBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("import_cloud_sync_config_uri", {
        configUri: uri,
        syncPassphrase: cur.webdavSyncPassDraft,
        pullNow: true,
      });
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.tab = "webdav";
        cur.cloudConfigImportDraft = "";
        syncCloudModalDrafts(cur, snapshot);
        cur.webdavHint = t("已导入云端同步配置并完成首轮同步");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.cloudConfigImportBusy = false;
        render();
      }
    }
  };

  document.querySelector("#sync-cloud-cfg-import-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.cloudConfigImportBusy) return;
    await applyCloudConfigUri(cur, cur.cloudConfigImportDraft);
  });

  document.querySelector("#sync-cloud-cfg-scan-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.cloudConfigImportBusy) return;
    cur.cloudConfigImportBusy = true;
    cur.error = undefined;
    render();
    try {
      const scanned = await invoke<ScanQrResult>("scan_sync_qr_code");
      if (modal !== cur || scanned.cancelled) return;
      const raw = (scanned.content || "").trim();
      if (!raw) {
        cur.error = t("未识别到有效的同步二维码内容");
        return;
      }
      await applyCloudConfigUri(cur, raw);
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.cloudConfigImportBusy = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#sync-lan-share-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.lanSharePassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-lan-pull-addr")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    const val = (ev.currentTarget as HTMLInputElement).value;
    modal.lanPullAddrDraft = val;
    const hashIdx = val.indexOf("#");
    if (val.trim().startsWith("maam-sync://") && hashIdx > 0) {
      const addrPart = val.slice(0, hashIdx).trim();
      const frag = val.slice(hashIdx + 1).trim();
      if (frag) {
        try {
          modal.lanPullAddrDraft = addrPart;
          modal.lanPullPassDraft = decodeURIComponent(frag);
          (ev.currentTarget as HTMLInputElement).value = modal.lanPullAddrDraft;
          const passEl = document.querySelector<HTMLInputElement>("#sync-lan-pull-pass");
          if (passEl) passEl.value = modal.lanPullPassDraft;
        } catch {
        }
      }
    }
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-lan-pull-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.lanPullPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-file-export-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.fileExportPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-file-import-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.fileImportPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLTextAreaElement>("#sync-file-import-json")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.fileImportJsonDraft = (ev.currentTarget as HTMLTextAreaElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-file-picker")?.addEventListener("change", async (ev) => {
    const cur = modal;
    if (cur.kind !== "sync") return;
    const inputEl = ev.currentTarget as HTMLInputElement;
    const file = inputEl.files?.[0];
    if (!file) return;
    if (file.size > 16 * 1024 * 1024) {
      cur.fileImportFileName = undefined;
      cur.fileImportJsonDraft = "";
      cur.error = t("加密备份超过 16 MiB，请减少导出内容后重试");
      render();
      return;
    }
    try {
      const text = await file.text();
      if (modal !== cur) return;
      cur.fileImportFileName = file.name;
      cur.fileImportJsonDraft = text;
      cur.error = undefined;
      render();
    } catch (err) {
      if (modal !== cur) return;
      cur.error = t("读取备份文件失败: {0}", String(err));
      render();
    }
  });

  document.querySelector("#sync-lan-start-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.lanShareBusy) return;
    if ((snapshot?.accounts.length ?? 0) > 0 && cur.selectedAccountKeys.length === 0) {
      cur.error = t("请至少选择一个要同步的账号");
      render();
      return;
    }
    cur.lanShareBusy = true;
    cur.error = undefined;
    cur.copyHint = undefined;
    render();
    try {
      const info = cur.relayEnabled
        ? await invoke<LanSyncShareInfo>("start_relay_sync_share", {
            relayUrl: cur.relayUrlDraft.trim() || null,
            includeProxy: cur.includeProxy,
            accountKeys: cur.selectedAccountKeys,
          })
        : await invoke<LanSyncShareInfo>("start_lan_sync_share", {
            passphrase: cur.lanSharePassDraft.trim() || null,
            includeProxy: cur.includeProxy,
            accountKeys: cur.selectedAccountKeys,
          });
      if (modal === cur) {
        cur.lanShareInfo = info;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.lanShareBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-lan-stop-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync") return;
    await invoke("stop_lan_sync_share").catch(() => {});
    if (modal === cur) {
      cur.lanShareInfo = null;
      cur.copyHint = undefined;
      render();
    }
  });

  document.querySelector("#sync-lan-copy-uri-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || !cur.lanShareInfo) return;
    try {
      await navigator.clipboard.writeText(cur.lanShareInfo.syncUri);
      cur.copyHint = t("已复制同步串（可在另一台设备地址栏直接粘贴）");
    } catch {
      cur.copyHint = t("复制失败，请手动抄录地址与口令");
    }
    render();
  });

  document.querySelector("#sync-lan-scan-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.lanScanBusy || cur.lanPullBusy) return;
    cur.lanScanBusy = true;
    cur.error = undefined;
    cur.copyHint = undefined;
    cur.importSummary = null;
    render();
    try {
      const scanned = await invoke<ScanQrResult>("scan_sync_qr_code");
      if (modal !== cur || scanned.cancelled) return;
      const raw = (scanned.content || "").trim();
      if (!raw) {
        cur.error = t("未识别到有效的同步二维码内容");
        return;
      }
      if (raw.startsWith("maam-cloud-cfg://")) {
        await applyCloudConfigUri(cur, raw);
        return;
      }
      let parsedAddr = raw;
      let parsedPass = cur.lanPullPassDraft.trim();
      const hashIdx = raw.indexOf("#");
      if (hashIdx > 0) {
        parsedAddr = raw.slice(0, hashIdx).trim();
        const frag = raw.slice(hashIdx + 1).trim();
        if (frag) {
          try {
            parsedPass = decodeURIComponent(frag);
          } catch {
            parsedPass = frag;
          }
        }
      }
      cur.lanPullAddrDraft = parsedAddr;
      if (parsedPass) {
        cur.lanPullPassDraft = parsedPass;
      }
      if (!parsedPass) {
        cur.copyHint = t("已识别同步地址，请补充输入口令后点击「拉取并合并」");
        return;
      }
      cur.lanPullBusy = true;
      render();
      const res = await invoke<ImportSyncBundleResponse>("pull_lan_sync_share", {
        address: parsedAddr,
        passphrase: parsedPass,
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.lanScanBusy = false;
        cur.lanPullBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-lan-pull-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.lanPullBusy) return;
    if (cur.lanPullAddrDraft.trim().startsWith("maam-cloud-cfg://")) {
      await applyCloudConfigUri(cur, cur.lanPullAddrDraft.trim());
      return;
    }
    cur.lanPullBusy = true;
    cur.error = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<ImportSyncBundleResponse>("pull_lan_sync_share", {
        address: cur.lanPullAddrDraft.trim(),
        passphrase: cur.lanPullPassDraft.trim(),
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.lanPullBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-file-export-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.fileExportBusy) return;
    if ((snapshot?.accounts.length ?? 0) > 0 && cur.selectedAccountKeys.length === 0) {
      cur.error = t("请至少选择一个要同步的账号");
      render();
      return;
    }
    cur.fileExportBusy = true;
    cur.error = undefined;
    cur.copyHint = undefined;
    render();
    try {
      const res = await invoke<ExportSyncBundleResponse>("export_sync_bundle", {
        passphrase: cur.fileExportPassDraft,
        includeProxy: cur.includeProxy,
        accountKeys: cur.selectedAccountKeys,
      });
      if (modal === cur) {
        cur.fileExportResult = res;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.fileExportBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-file-reveal-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "sync" || modal.fileExportResult?.downloadId == null) return;
    await invoke("reveal_downloaded_file", {
      downloadId: modal.fileExportResult.downloadId,
    }).catch(() => {});
  });

  document.querySelector("#sync-file-download-btn")?.addEventListener("click", () => {
    if (modal.kind !== "sync" || !modal.fileExportResult) return;
    const res = modal.fileExportResult;
    const blob = new Blob([res.bundleJson], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = res.filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });

  document.querySelector("#sync-file-copy-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || !cur.fileExportResult) return;
    try {
      await navigator.clipboard.writeText(cur.fileExportResult.bundleJson);
      cur.copyHint = t("已复制密文备份内容");
    } catch {
      cur.copyHint = t("复制失败，请点击保存 .maam 文件");
    }
    render();
  });

  document.querySelector("#sync-file-import-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.fileImportBusy) return;
    cur.fileImportBusy = true;
    cur.error = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<ImportSyncBundleResponse>("import_sync_bundle", {
        bundleJson: cur.fileImportJsonDraft,
        passphrase: cur.fileImportPassDraft,
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.fileImportBusy = false;
        render();
      }
    }
  });

  const defaultProxyPoolSourceTab = (pool?: ProxyPool): "sub" | "manual" => {
    if (isMobilePlatform(state.platform)) return "manual";
    if (!pool) return "sub";
    const hasSub =
      (pool.subscriptionNodes?.length ?? 0) > 0 || Boolean(pool.subscriptionUrl?.trim());
    if (hasSub || pool.proxies.length === 0) return "sub";
    return "manual";
  };

  const openProxyPoolModal = async (initialPoolId?: string, _force = false) => {
    const pools = state.proxyPools ?? [];
    const firstPool: ProxyPool | undefined =
      (initialPoolId ? pools.find((p) => p.id === initialPoolId) : undefined) ?? pools[0];
    const selectedAccounts = firstPool
      ? state.accounts
          .filter((a) => a.proxyPoolId === firstPool.id)
          .map((a) => ({ providerId: a.providerId, uuid: a.uuid }))
      : [];
    const relayCfg = state.settings.relayProxy;
    await setModal({
      kind: "proxy-pool",
      poolId: firstPool ? firstPool.id : null,
      nameDraft: firstPool ? firstPool.name : t("默认代理池"),
      proxiesDraft: firstPool ? firstPool.proxies.join("\n") : "",
      timezoneDraft: firstPool?.timezone ?? "",
      bypassTunDraft: firstPool?.bypassTun ?? true,
      dynamicRotatingDraft: Boolean(firstPool?.dynamicRotating),
      selectedAccounts,
      sourceTab: defaultProxyPoolSourceTab(firstPool),
      subUrlDraft: firstPool?.subscriptionUrl ?? "",
      subFilterDraft: firstPool?.nodeFilter ?? "",
      subNodes: (firstPool?.subscriptionNodes ?? []).map((n) => ({ ...n })),
      relayEnabledDraft: Boolean(relayCfg?.enabled),
      relayPoolIdDraft: relayCfg?.poolId ?? "",
      relayNodeIdDraft: relayCfg?.nodeId ?? "",
      relayManualUrlDraft: relayCfg?.manualUrl ?? "",
      relayBypassTunDraft: relayCfg?.bypassTun ?? true,
    });
  };

  document.querySelector("#pools-batch-toggle-btn")?.addEventListener("click", () => {
    if (poolsBatchRunning) return;
    poolsBatchOpen = !poolsBatchOpen;
    if (poolsBatchOpen && poolsBatchTargetValue === "direct" && (state.proxyPools ?? []).length > 0) {
      const firstPool = state.proxyPools![0];
      if (!isMobilePlatform(state.platform) || firstPool.proxies.length > 0) {
        poolsBatchTargetValue = `pool:${firstPool.id}`;
      }
    }
    rerenderPreservingScroll();
  });

  document.querySelector("#pools-batch-select-all")?.addEventListener("click", () => {
    if (poolsBatchRunning) return;
    document.querySelectorAll<HTMLInputElement>("[data-pools-batch-key]").forEach((cb) => {
      if (cb.dataset.poolsBatchKey) poolsBatchSelectedKeys.add(cb.dataset.poolsBatchKey);
    });
    rerenderPreservingScroll();
  });

  document.querySelector("#pools-batch-select-none")?.addEventListener("click", () => {
    if (poolsBatchRunning) return;
    poolsBatchSelectedKeys.clear();
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLInputElement>("[data-pools-batch-key]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const k = cb.dataset.poolsBatchKey;
      if (!k || poolsBatchRunning) return;
      if (cb.checked) poolsBatchSelectedKeys.add(k);
      else poolsBatchSelectedKeys.delete(k);
      rerenderPreservingScroll();
    });
  });

  document.querySelector<HTMLSelectElement>("#pools-batch-target-select")?.addEventListener("change", (ev) => {
    poolsBatchTargetValue = (ev.currentTarget as HTMLSelectElement).value || "direct";
  });

  document.querySelector("#pools-batch-apply-btn")?.addEventListener("click", async () => {
    if (!snapshot || poolsBatchRunning) return;
    const targets = snapshot.accounts.filter((acc) =>
      poolsBatchSelectedKeys.has(`${acc.providerId}:${acc.uuid}`)
    );
    if (targets.length === 0) return;
    let proxyPoolId = "";
    let proxyPoolNodeId = "";
    let isPool = false;
    if (poolsBatchTargetValue.startsWith("pool:")) {
      isPool = true;
      const rest = poolsBatchTargetValue.slice(5);
      const sep = rest.indexOf("|");
      proxyPoolId = sep < 0 ? rest : rest.slice(0, sep);
      proxyPoolNodeId = sep < 0 ? "" : rest.slice(sep + 1);
    }
    poolsBatchRunning = true;
    poolsBatchProgress = { done: 0, total: targets.length };
    rerenderPreservingScroll();
    let okCount = 0;
    let failCount = 0;
    try {
      for (const acc of targets) {
        try {
          snapshot = await invoke<ManagerSnapshot>("rename_account", {
            providerId: acc.providerId,
            uuid: acc.uuid,
            alias: "",
            timezone: null,
            proxyUrl: isPool ? null : "",
            proxyPoolId: isPool ? proxyPoolId : "",
            proxyPoolNodeId: isPool ? proxyPoolNodeId : "",
            proxyViaRelay: false,
          });
          okCount += 1;
        } catch {
          failCount += 1;
        }
        poolsBatchProgress = { done: okCount + failCount, total: targets.length };
        rerenderPreservingScroll();
      }
    } finally {
      poolsBatchRunning = false;
      poolsBatchProgress = null;
      if (okCount > 0 && failCount === 0) {
        poolsBatchSelectedKeys.clear();
        poolsBatchOpen = false;
      }
      showInlineNotice(
        failCount > 0
          ? t("批量分配完成：成功 {0}，失败 {1}", okCount, failCount)
          : t("已为 {0} 个账号更新线路", okCount)
      );
      rerenderPreservingScroll();
    }
  });

  document.querySelector("#proxy-pool-btn")?.addEventListener("click", () => {
    void openProxyPoolModal();
  });
  document.querySelector("#settings-open-proxy-pool-btn")?.addEventListener("click", () => {
    void openProxyPoolModal();
  });
  document.querySelectorAll<HTMLElement>("[data-edit-pool-id]").forEach((card) => {
    card.addEventListener("click", () => {
      const pid = card.dataset.editPoolId;
      void openProxyPoolModal(pid);
    });
  });

  if (modal.kind === "proxy-pool") {
    document.querySelector<HTMLInputElement>("#relay-enabled-checkbox")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayEnabledDraft = (ev.currentTarget as HTMLInputElement).checked;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
      render();
    });
    document.querySelector<HTMLSelectElement>("#relay-pool-select")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayPoolIdDraft = (ev.currentTarget as HTMLSelectElement).value;
      modal.relayNodeIdDraft = "";
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
      render();
    });
    document.querySelector<HTMLSelectElement>("#relay-node-select")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayNodeIdDraft = (ev.currentTarget as HTMLSelectElement).value;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector<HTMLInputElement>("#relay-manual-url-input")?.addEventListener("input", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayManualUrlDraft = (ev.currentTarget as HTMLInputElement).value;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector<HTMLInputElement>("#relay-bypass-tun-checkbox")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayBypassTunDraft = (ev.currentTarget as HTMLInputElement).checked;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector("#relay-save-btn")?.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "proxy-pool" || cur.relaySaving) return;
      cur.relaySaving = true;
      cur.relayError = undefined;
      cur.relaySavedMsg = undefined;
      render();
      try {
        const nextState = await invoke<ManagerSnapshot>("update_relay_proxy_settings", {
          enabled: cur.relayEnabledDraft,
          poolId: cur.relayPoolIdDraft.trim() || null,
          nodeId: cur.relayPoolIdDraft.trim() ? (cur.relayNodeIdDraft.trim() || null) : null,
          manualUrl: cur.relayPoolIdDraft.trim() ? null : (cur.relayManualUrlDraft.trim() || null),
          bypassTun: cur.relayBypassTunDraft,
        });
        snapshot = nextState;
        if (modal === cur) {
          cur.relaySavedMsg = t("全局前置线路已保存");
        }
      } catch (err) {
        if (modal === cur) {
          cur.relayError = String(err);
        }
      } finally {
        cur.relaySaving = false;
        if (modal === cur) {
          render();
        }
      }
    });

    document.querySelectorAll<HTMLButtonElement>("[data-select-pool]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (modal.kind !== "proxy-pool" || modal.saving || modal.subFetching) return;
        const pid = btn.dataset.selectPool;
        const found = (state.proxyPools ?? []).find((p) => p.id === pid);
        if (!found) return;
        modal = {
          kind: "proxy-pool",
          poolId: found.id,
          nameDraft: found.name,
          proxiesDraft: found.proxies.join("\n"),
          timezoneDraft: found.timezone ?? "",
          bypassTunDraft: found.bypassTun ?? true,
          dynamicRotatingDraft: Boolean(found.dynamicRotating),
          selectedAccounts: state.accounts
            .filter((a) => a.proxyPoolId === found.id)
            .map((a) => ({ providerId: a.providerId, uuid: a.uuid })),
          sourceTab: defaultProxyPoolSourceTab(found),
          subUrlDraft: found.subscriptionUrl ?? "",
          subFilterDraft: found.nodeFilter ?? "",
          subNodes: (found.subscriptionNodes ?? []).map((n) => ({ ...n })),
          relayEnabledDraft: modal.relayEnabledDraft,
          relayPoolIdDraft: modal.relayPoolIdDraft,
          relayNodeIdDraft: modal.relayNodeIdDraft,
          relayManualUrlDraft: modal.relayManualUrlDraft,
          relayBypassTunDraft: modal.relayBypassTunDraft,
          relaySavedMsg: modal.relaySavedMsg,
        };
        render();
      });
    });

    document.querySelector("#pool-new-tab-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool" || modal.saving || modal.subFetching) return;
      modal = {
        kind: "proxy-pool",
        poolId: null,
        nameDraft: t("代理池 {0}", (state.proxyPools ?? []).length + 1),
        proxiesDraft: "",
        timezoneDraft: "",
        bypassTunDraft: true,
        dynamicRotatingDraft: false,
        selectedAccounts: [],
        sourceTab: defaultProxyPoolSourceTab(),
        subUrlDraft: "",
        subFilterDraft: "",
        subNodes: [],
        relayEnabledDraft: modal.relayEnabledDraft,
        relayPoolIdDraft: modal.relayPoolIdDraft,
        relayNodeIdDraft: modal.relayNodeIdDraft,
        relayManualUrlDraft: modal.relayManualUrlDraft,
        relayBypassTunDraft: modal.relayBypassTunDraft,
        relaySavedMsg: modal.relaySavedMsg,
      };
      render();
    });

    document.querySelectorAll<HTMLButtonElement>("[data-pool-source-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (modal.kind !== "proxy-pool" || modal.saving || modal.testing || modal.subFetching) {
          return;
        }
        const tab = btn.dataset.poolSourceTab === "manual" ? "manual" : "sub";
        if (modal.sourceTab === tab) return;
        modal.sourceTab = tab;
        modal.error = undefined;
        render();
      });
    });

    document.querySelector<HTMLInputElement>("#pool-sub-url-input")?.addEventListener("input", (ev) => {
      if (modal.kind === "proxy-pool") {
        modal.subUrlDraft = (ev.currentTarget as HTMLInputElement).value;
        modal.subError = undefined;
        modal.error = undefined;
      }
    });
    document.querySelector<HTMLInputElement>("#pool-sub-filter-input")?.addEventListener("input", (ev) => {
      if (modal.kind !== "proxy-pool") return;
      modal.subFilterDraft = (ev.currentTarget as HTMLInputElement).value;
      render();
    });
    document.querySelector("#pool-sub-fetch-btn")?.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "proxy-pool" || cur.subFetching || cur.saving || cur.testing) return;
      const source = cur.subUrlDraft.trim();
      if (!source) {
        cur.subError = t("请先输入订阅链接或分享节点内容");
        render();
        return;
      }
      cur.subFetching = true;
      cur.subError = undefined;
      cur.error = undefined;
      render();
      try {
        const fetched = await invoke<SubscriptionNode[]>("fetch_subscription_nodes", { source });
        const terms = cur.subFilterDraft
          .split(/[|,，\s]+/)
          .map((s) => s.trim().toLowerCase())
          .filter(Boolean);
        const mapped = mergeSubscriptionNodesById(
          cur.subNodes,
          fetched,
          (n, idx) =>
            terms.length > 0
              ? terms.some((t) => n.name.toLowerCase().includes(t))
              : idx < 40
        );
        if (modal === cur) {
          cur.subNodes = mapped;
          cur.subTestMap = undefined;
        }
      } catch (err) {
        if (modal === cur) cur.subError = String(err);
      } finally {
        if (modal === cur) {
          cur.subFetching = false;
          render();
        }
      }
    });
    document.querySelector("#pool-sub-select-matched-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      const terms = modal.subFilterDraft
        .split(/[|,，\s]+/)
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean);
      modal.subNodes = modal.subNodes.map((n) => ({
        ...n,
        enabled:
          terms.length === 0 || terms.some((t) => n.name.toLowerCase().includes(t)),
      }));
      render();
    });
    document.querySelector("#pool-sub-select-all-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.subNodes = modal.subNodes.map((n) => ({ ...n, enabled: true }));
      render();
    });
    document.querySelector("#pool-sub-clear-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.subNodes = modal.subNodes.map((n) => ({ ...n, enabled: false }));
      render();
    });
    document.querySelector("#pool-sub-keep-ok-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      const map = modal.subTestMap ?? {};
      if (!modal.subNodes.some((n) => !n.unsupported && isFreshNodeLatency(map[n.id]))) return;
      modal.subNodes = modal.subNodes.map((n) => ({
        ...n,
        enabled: !n.unsupported && isFreshNodeLatency(map[n.id]) && isUsableNodeLatency(map[n.id]),
      }));
      render();
    });
    document.querySelector("#pool-sub-sort-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      const map = modal.subTestMap ?? {};
      const rank = (n: SubscriptionNode) => {
        if (n.unsupported) return Number.MAX_VALUE;
        const r = map[n.id];
        if (!isFreshNodeLatency(r)) return Number.MAX_SAFE_INTEGER;
        if (!isUsableNodeLatency(r)) return Number.MAX_SAFE_INTEGER - 1;
        return r.latencyMs;
      };
      modal.subNodes = [...modal.subNodes].sort((a, b) => rank(a) - rank(b));
      render();
    });
    document.querySelectorAll<HTMLInputElement>("[data-sub-node-id]").forEach((cb) => {
      cb.addEventListener("change", () => {
        if (modal.kind !== "proxy-pool") return;
        const nid = cb.dataset.subNodeId;
        const node = modal.subNodes.find((n) => n.id === nid);
        if (node) {
          node.enabled = cb.checked;
        }
        render();
      });
    });

    document.querySelector<HTMLInputElement>("#pool-name-input")?.addEventListener("input", (e) => {
      if (modal.kind === "proxy-pool") {
        modal.nameDraft = (e.currentTarget as HTMLInputElement).value;
      }
    });
    document.querySelector<HTMLTextAreaElement>("#pool-proxies-input")?.addEventListener("input", (e) => {
      if (modal.kind === "proxy-pool") {
        modal.proxiesDraft = (e.currentTarget as HTMLTextAreaElement).value;
        modal.testResults = undefined;
        const cntEl = document.querySelector("#pool-manual-count");
        if (cntEl) {
          const cnt = modal.proxiesDraft
            .split(/\r?\n/)
            .map((s) => s.trim())
            .filter((s) => s && !s.startsWith("#")).length;
          cntEl.textContent = `(${cnt})`;
        }
      }
    });
    document.querySelector<HTMLInputElement>("#pool-timezone-input")?.addEventListener("input", (e) => {
      if (modal.kind === "proxy-pool") {
        modal.timezoneDraft = (e.currentTarget as HTMLInputElement).value;
      }
    });
    document
      .querySelector<HTMLInputElement>("#pool-bypass-tun-checkbox")
      ?.addEventListener("change", (e) => {
        if (modal.kind === "proxy-pool") {
          modal.bypassTunDraft = (e.currentTarget as HTMLInputElement).checked;
        }
      });
    document
      .querySelector<HTMLInputElement>("#pool-dynamic-rotating-checkbox")
      ?.addEventListener("change", (e) => {
        if (modal.kind === "proxy-pool") {
          modal.dynamicRotatingDraft = (e.currentTarget as HTMLInputElement).checked;
        }
      });
    document.querySelectorAll<HTMLButtonElement>("[data-pool-timezone-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (modal.kind !== "proxy-pool") return;
        modal.timezoneDraft = btn.dataset.poolTimezonePreset ?? "";
        render();
      });
    });

    document.querySelector("#pool-select-all-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.selectedAccounts = state.accounts.map((a) => ({
        providerId: a.providerId,
        uuid: a.uuid,
      }));
      render();
    });
    document.querySelector("#pool-select-unassigned-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.selectedAccounts = state.accounts
        .filter((a) => !a.proxyPoolId && !a.proxyUrl)
        .map((a) => ({ providerId: a.providerId, uuid: a.uuid }));
      render();
    });
    document.querySelector("#pool-clear-select-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.selectedAccounts = [];
      render();
    });

    document.querySelectorAll<HTMLInputElement>("[data-pool-account-uuid]").forEach((cb) => {
      cb.addEventListener("change", () => {
        if (modal.kind !== "proxy-pool") return;
        const uuid = cb.dataset.poolAccountUuid ?? "";
        const pid = (cb.dataset.poolAccountProvider as ProviderId) || provider.id;
        const key: AccountKey = { providerId: pid, uuid };
        if (cb.checked) {
          if (!modal.selectedAccounts.some((k) => k.providerId === key.providerId && k.uuid === key.uuid)) {
            modal.selectedAccounts = [...modal.selectedAccounts, key];
          }
        } else {
          modal.selectedAccounts = modal.selectedAccounts.filter(
            (k) => !(k.providerId === key.providerId && k.uuid === key.uuid)
          );
        }
        render();
      });
    });

    document.querySelector("#pool-test-btn")?.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "proxy-pool" || cur.testing || cur.subFetching) return;
      const targetTab: "sub" | "manual" = isMobilePlatform(state.platform) ? "manual" : cur.sourceTab;
      if (targetTab === "sub") {
        if (!cur.subNodes.some((n) => n.enabled && !n.unsupported)) {
          const rejected = cur.subNodes.find((n) => n.enabled && n.unsupported);
          cur.subError = rejected?.unsupported ? tBackend(rejected.unsupported) : t("请先勾选至少 1 个订阅节点");
          render();
          return;
        }
      } else {
        const lines = cur.proxiesDraft
          .split(/\r?\n/)
          .map((s) => s.trim())
          .filter((s) => s && !s.startsWith("#"));
        if (lines.length === 0) {
          cur.error = t("请先输入至少一条代理地址");
          render();
          return;
        }
      }
      const targetProviderId = resolveProxyPoolTestProviderId(
        cur.selectedAccounts,
        provider.id,
        targetTab === "sub",
        state.providers
      );
      const testedPool = state.proxyPools?.find((pool) => pool.id === cur.poolId);
      const savedPoolForResult = () => {
        const current = snapshot?.proxyPools?.find((pool) => pool.id === cur.poolId);
        return testedPool && current && poolRevision(current) === poolRevision(testedPool) &&
          (current.bypassTun ?? true) === cur.bypassTunDraft ? current.id : null;
      };
      cur.testing = true;
      cur.error = undefined;
      if (targetTab === "sub") {
        cur.subError = undefined;
        cur.subTestMap = {};
      }
      render();
      try {
        if (targetTab === "sub") {
          const res = await probePoolNodes({
            providerId: targetProviderId,
            rawProxies: [],
            subscriptionNodes: cur.subNodes.filter((n) => n.enabled && !n.unsupported),
            bypassTun: cur.bypassTunDraft,
          }, (key, entry) => {
            if (modal !== cur || !cur.subTestMap) return;
            cur.subTestMap[key] = entry;
            const row = document.querySelector(`.pool-sub-list [data-sub-node-id="${CSS.escape(key)}"]`);
            const badge = row?.closest(".pool-sub-item")?.querySelector(".pool-sub-latency");
            if (badge && loadedProxyPoolModal) badge.outerHTML = loadedProxyPoolModal.renderSubProbeBadge(entry);
          });
          if (modal === cur) {
            const rows = recordPoolNodeLatencies(poolsNodeLatencyMap, savedPoolForResult(), res);
            cur.subTestMap = Object.fromEntries(rows.filter((r) => r.nodeId).map((r) => [r.nodeId, r]));
          }
        } else {
          const lines = cur.proxiesDraft.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
          const res = await probePoolNodes({
            providerId: targetProviderId,
            rawProxies: lines,
            subscriptionNodes: null,
            bypassTun: cur.bypassTunDraft,
          });
          if (modal === cur) {
            cur.testResults = recordPoolNodeLatencies(poolsNodeLatencyMap, savedPoolForResult(), res);
          }
        }
      } catch (err) {
        if (modal === cur) {
          if (targetTab === "sub") {
            cur.subError = String(err);
          } else {
            cur.error = String(err);
          }
        }
      } finally {
        if (modal === cur) {
          cur.testing = false;
          render();
          if (cur.error) {
            document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
          }
        }
      }
    });

    document.querySelector("#pool-delete-btn")?.addEventListener("click", async () => {
      if (modal.kind !== "proxy-pool" || !modal.poolId || modal.saving) return;
      modal.saving = true;
      render();
      const ok = await callCommand("delete_proxy_pool", { poolId: modal.poolId });
      if (ok) {
        await setModal({ kind: "none" });
      } else if (modal.kind === "proxy-pool") {
        modal.saving = false;
        render();
      }
    });
  }

  const handleSmartSwitchProvider = async (targetPid: ProviderId) => {
    if (modal.kind !== "none" || state.conflicts.length > 0) return;
    const best = findBestAvailableAccount(state, targetPid);
    if (!best) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: t("暂无可用在线账号，请先登录或等待同步") };
        rerenderPreservingScroll();
      }
      return;
    }
    if (isSameKey(state.activeAccount, best)) {
      if (snapshot) {
        snapshot = {
          ...snapshot,
          notice: t("当前账号已是可用余量最多的账号"),
        };
        rerenderPreservingScroll();
      }
      return;
    }
    const prevKey = state.activeAccount ? { ...state.activeAccount } : null;
    const handoverText = prevKey ? buildDirectHandoverContext(state, prevKey) : "";
    const alreadyWarm = state.warmAccounts.some(
      (k) => k.providerId === best.providerId && k.uuid === best.uuid
    );
    const switched = await callCommand(
      "switch_account",
      { providerId: best.providerId, uuid: best.uuid },
      alreadyWarm ? null : { providerId: best.providerId, uuid: best.uuid }
    );
    if (switched && handoverText) {
      const targetDraftKey = `${best.providerId}:${best.uuid}`;
      if (!cueDirectDrafts[targetDraftKey]?.trim()) {
        cueDirectDrafts[targetDraftKey] = handoverText;
        render();
      }
      showInlineNotice(t("已自动准备上一账号对话上下文接力，可直接补充或发送"));
    }
  };

  document.querySelectorAll<HTMLElement>("[data-smart-switch-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const targetPid = (btn.dataset.smartSwitchProvider as ProviderId) || provider.id;
      await handleSmartSwitchProvider(targetPid);
    });
  });

  document.querySelector("#sort-quota-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none" || state.conflicts.length > 0) return;
    const candidates = state.accounts.filter((a) => a.providerId === provider.id);
    if (candidates.length <= 1) return;
    const sorted = [...candidates].sort((a, b) => compareAccountAvailability(a, b, state));
    const orderedUuids = sorted.map((a) => a.uuid);
    const changed = orderedUuids.some((u, idx) => u !== candidates[idx].uuid);
    if (!changed) {
      if (snapshot) {
        snapshot = {
          ...snapshot,
          notice: t("当前已是按可用余量降序排列"),
        };
        rerenderPreservingScroll();
      }
      return;
    }
    await callCommand("reorder_accounts", {
      providerId: provider.id,
      orderedUuids,
    });
  });

  const openOfficial = async () => {
    await callCommand("open_official_site", { providerId: provider.id });
  };
  document.querySelector("#open-site-btn")?.addEventListener("click", openOfficial);
  document.querySelector("#stage-open-site-btn")?.addEventListener("click", openOfficial);

  document.querySelector("#sync-all-btn")?.addEventListener("click", async () => {
    const btn = document.querySelector("#sync-all-btn");
    btn?.classList.add("spinning");
    try {
      await callCommand("trigger_quota_sync");
    } finally {
      setTimeout(() => btn?.classList.remove("spinning"), 650);
    }
  });

  const openAddModal = async () => {
    await setModal({ kind: "add", providerId: provider.id, draft: "", proxyDraft: "", proxyViaRelayDraft: false, proxyPoolIdDraft: "", proxyPoolNodeIdDraft: "", timezoneDraft: "", cookieDraft: "" });
  };
  document.querySelector("#add-account-btn")?.addEventListener("click", openAddModal);
  document.querySelector("#stage-add-btn")?.addEventListener("click", openAddModal);

  const cueAuthModal = modal.kind === "cue-auth" ? modal : null;
  const activeDirectTarget = (() => {
    if (cueAuthModal) {
      const pid = cueAuthModal.providerId ?? "cue";
      if (pid === "api" || pid === "cli") {
        const ext = (state.externalAgents ?? []).find((e) => e.id === cueAuthModal.uuid);
        return ext
          ? {
              providerId: pid as ProviderId,
              uuid: ext.id,
              displayName: ext.name,
              isExternal: true,
              externalAgent: ext,
            }
          : null;
      }
      const acc = state.accounts.find((a) => a.providerId === pid && a.uuid === cueAuthModal.uuid);
      return acc
        ? {
            providerId: acc.providerId,
            uuid: acc.uuid,
            displayName: acc.alias,
            isExternal: false,
            account: acc,
          }
        : null;
    }
    if (!state.activeAccount) return null;
    if (state.activeAccount.providerId === "api" || state.activeAccount.providerId === "cli") {
      const ext = (state.externalAgents ?? []).find((e) => e.id === state.activeAccount?.uuid);
      return ext
        ? {
            providerId: state.activeAccount.providerId,
            uuid: ext.id,
            displayName: ext.name,
            isExternal: true,
            externalAgent: ext,
          }
        : null;
    }
    const candidate = state.accounts.find(
      (a) =>
        a.providerId === state.activeAccount?.providerId &&
        a.uuid === state.activeAccount?.uuid
    );
    if (!candidate) return null;
    if (candidate.providerId === "cue" || candidate.providerId === "xiaodou" || usesNativeDirectStage(candidate)) {
      return {
        providerId: candidate.providerId,
        uuid: candidate.uuid,
        displayName: candidate.alias,
        isExternal: false,
        account: candidate,
      };
    }
    return null;
  })();

  if (activeDirectTarget) {
    const activeCueUuid = activeDirectTarget.uuid;
    const activeDirectPid = activeDirectTarget.providerId;
    const activeDraftKey = `${activeDirectPid}:${activeCueUuid}`;
    const runCueStageAction = async (fn: () => Promise<void>) => {
      if (cueStageBusy) return;
      cueStageBusy = true;
      cueStageError = "";
      rerenderPreservingScroll();
      try {
        await fn();
      } catch (err) {
        cueStageError = String(err);
      } finally {
        cueStageBusy = false;
        rerenderPreservingScroll();
      }
    };

    document.querySelector("#direct-search-toggle-btn")?.addEventListener("click", () => {
      directSearchOpen = !directSearchOpen;
      if (!directSearchOpen) {
        directSearchQuery = "";
      }
      rerenderPreservingScroll();
      if (directSearchOpen) {
        document.querySelector<HTMLInputElement>("#direct-search-input")?.focus();
      }
    });
    document.querySelector<HTMLInputElement>("#direct-search-input")?.addEventListener("input", (ev) => {
      const val = (ev.currentTarget as HTMLInputElement).value;
      scheduleDebouncedSearchRender(ev, () => {
        directSearchQuery = val;
      });
    });
    document.querySelector("#direct-search-clear-btn")?.addEventListener("click", () => {
      cancelDebouncedSearchRender();
      directSearchOpen = false;
      directSearchQuery = "";
      rerenderPreservingScroll();
    });
    document.querySelector("#direct-export-md-btn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      openExportMenuKind = openExportMenuKind === "direct" ? null : "direct";
      rerenderPreservingScroll();
    });
    document.querySelector("#ext-direct-edit-btn")?.addEventListener("click", async () => {
      if (activeDirectTarget.externalAgent) {
        await openExternalAgentsModal(activeDirectTarget.externalAgent);
      }
    });

    const readFileBase64 = (file: File): Promise<{ dataUrl: string; base64: string }> =>
      new Promise((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => {
          const dataUrl = typeof reader.result === "string" ? reader.result : "";
          const comma = dataUrl.indexOf(",");
          resolve({
            dataUrl,
            base64: comma >= 0 ? dataUrl.slice(comma + 1) : "",
          });
        };
        reader.onerror = () => reject(reader.error ?? new Error("read_failed"));
        reader.readAsDataURL(file);
      });

    const appendDirectFiles = async (files: FileList | File[] | null) => {
      if (!files || files.length === 0) return;
      const canBinary = activeDirectPid === "hark" || activeDirectPid === "muse";
      const maxSize = canBinary ? 8 * 1024 * 1024 : 60 * 1024;
      const current = directAttachedFiles[activeDraftKey] ?? [];
      for (const file of Array.from(files)) {
        if (current.length >= 3) {
          cueStageError = t("单次最多附加 3 个文件");
          break;
        }
        if (isPreviewDocument(file.name) || /\.(doc|xls)$/i.test(file.name)) {
          if (file.size > 20 * 1024 * 1024) {
            cueStageError = t("文件「{0}」超过 {1} 限制", file.name, "20MB");
          } else {
            current.push(documentDraft(file));
          }
          continue;
        }
        if (file.size > maxSize) {
          cueStageError = t("文件「{0}」超过 {1} 限制", file.name, canBinary ? "8MB" : "60KB");
          continue;
        }
        const mime = (file.type || "application/octet-stream").trim();
        const isImg = mime.startsWith("image/");
        try {
          if (isImg && canBinary) {
            const { dataUrl, base64 } = await readFileBase64(file);
            current.push({
              name: file.name || `image-${Date.now()}.png`,
              mimeType: mime,
              size: file.size,
              isBinary: true,
              dataBase64: base64,
              previewDataUrl: file.size <= 4 * 1024 * 1024 ? dataUrl : undefined,
            });
            continue;
          }
          if (file.size <= 60 * 1024 && !isImg) {
            const text = await file.text();
            if (!text.includes("\u0000")) {
              current.push({
                name: file.name,
                mimeType: mime,
                size: file.size,
                isBinary: false,
                textContent: text,
              });
              continue;
            }
          }
          if (!canBinary) {
            cueStageError = t("「{0}」为二进制文件，当前仅支持代码/文本附件", file.name);
            continue;
          }
          const { base64 } = await readFileBase64(file);
          current.push({
            name: file.name || `file-${Date.now()}.bin`,
            mimeType: mime,
            size: file.size,
            isBinary: true,
            dataBase64: base64,
          });
        } catch {
          cueStageError = t("读取文件「{0}」失败", file.name);
        }
      }
      directAttachedFiles[activeDraftKey] = current;
      rerenderPreservingScroll();
    };
    document.querySelector("#direct-attach-btn")?.addEventListener("click", () => {
      document.querySelector<HTMLInputElement>("#direct-file-input")?.click();
    });
    document.querySelector<HTMLInputElement>("#direct-file-input")?.addEventListener("change", (ev) => {
      const input = ev.currentTarget as HTMLInputElement;
      void appendDirectFiles(input.files);
      input.value = "";
    });
    document.querySelectorAll<HTMLButtonElement>("[data-remove-attach-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.dataset.removeAttachIdx ?? "-1");
        const arr = directAttachedFiles[activeDraftKey] ?? [];
        if (idx >= 0 && idx < arr.length) {
          arr.splice(idx, 1);
          directAttachedFiles[activeDraftKey] = arr;
          rerenderPreservingScroll();
        }
      });
    });

    document.querySelector("#cue-browser-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("start_cue_browser_login", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-open-ext-btn")?.addEventListener("click", async () => {
      try {
        await invoke<void>("open_external_url", {
          url: "https://cue.im/login",
        });
      } catch (err) {
        cueStageError = String(err);
        rerenderPreservingScroll();
      }
    });

    const cueTokenInput = document.querySelector<HTMLTextAreaElement>("#cue-token-input");
    cueTokenInput?.addEventListener("input", () => {
      cueTokenDraft = cueTokenInput.value;
      cueStageError = "";
    });

    document.querySelector("#cue-import-token-btn")?.addEventListener("click", () => {
      const raw = cueTokenDraft.trim();
      if (!raw) {
        cueStageError = t("请先粘贴 Cue Token、回调链接或 Cookie");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("import_cue_token_or_cookies", {
          uuid: activeCueUuid,
          rawInput: raw,
        });
        cueTokenDraft = "";
        cueShowTokenPaste = false;
      });
    });

    document.querySelector("#cue-toggle-paste-btn")?.addEventListener("click", () => {
      cueShowTokenPaste = !cueShowTokenPaste;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-refresh-status-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        if (activeDirectPid === "cue") {
          snapshot = await invoke<ManagerSnapshot>("refresh_cue_account_status", {
            uuid: activeCueUuid,
          });
        } else {
          snapshot = await invoke<ManagerSnapshot>("reload_account", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
          });
        }
      });
    });

    const switchBackToWebView = async () => {
      if (modal.kind === "cue-auth") {
        await setModal({ kind: "none" });
      }
      await runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("set_account_lightweight_chat", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          enabled: false,
        });
      });
    };

    document.querySelector("#direct-switch-webview-btn")?.addEventListener("click", () => {
      void switchBackToWebView();
    });
    document.querySelectorAll<HTMLButtonElement>(".direct-switch-webview-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        void switchBackToWebView();
      });
    });

    const cancelDirectMsg = (msgId: string) => {
      if (!msgId) return;
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_direct_message", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          msgId,
        });
      });
    };
    document.querySelector("#cue-direct-stop-btn")?.addEventListener("click", (ev) => {
      const msgId = (ev.currentTarget as HTMLButtonElement).dataset.stopMsgId ?? "";
      cancelDirectMsg(msgId);
    });
    document.querySelectorAll<HTMLButtonElement>("[data-direct-cancel-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        cancelDirectMsg(btn.dataset.directCancelMsgId ?? "");
      });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-direct-retry-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const msgId = btn.dataset.directRetryMsgId ?? "";
        if (!msgId) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("retry_direct_message", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            msgId,
          });
        });
      });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-approve-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const msgId = btn.dataset.approveMsgId ?? "";
        const decision = btn.dataset.approveDecision ?? "";
        if (!msgId || !decision) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("resolve_direct_approval", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            msgId,
            decision,
          });
        });
      });
    });

    document.querySelector("#cue-goto-group-btn")?.addEventListener("click", async () => {
      if (modal.kind === "cue-auth") {
        await setModal({ kind: "none" });
      }
      if (isMobilePlatform(state.platform)) {
        mobileTab = "messages";
        mobileGroupListOpen = true;
      }
      viewMode = "groups";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-cancel-waiting-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_cue_browser_waiting", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-toggle-paste-btn-close")?.addEventListener("click", () => {
      cueShowTokenPaste = false;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-logout-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("logout_cue_account", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-sync-agents-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("sync_cue_agents", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-toggle-role-form-btn")?.addEventListener("click", () => {
      cueRoleComposerOpen = !cueRoleComposerOpen;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-role-cancel-btn")?.addEventListener("click", () => {
      cueRoleComposerOpen = false;
      cueRoleNameDraft = "";
      cueRoleSessionDraft = "";
      cueRolePromptDraft = "";
      rerenderPreservingScroll();
    });

    document.querySelector<HTMLInputElement>("#cue-role-name-input")?.addEventListener("input", (ev) => {
      cueRoleNameDraft = (ev.currentTarget as HTMLInputElement).value;
    });
    document.querySelector<HTMLSelectElement>("#cue-role-session-select")?.addEventListener("change", (ev) => {
      cueRoleSessionDraft = (ev.currentTarget as HTMLSelectElement).value;
    });
    document.querySelector<HTMLTextAreaElement>("#cue-role-prompt-input")?.addEventListener("input", (ev) => {
      cueRolePromptDraft = (ev.currentTarget as HTMLTextAreaElement).value;
    });

    document.querySelector("#cue-role-save-btn")?.addEventListener("click", () => {
      const roleName = cueRoleNameDraft.trim();
      if (!roleName) {
        cueStageError = t("角色名称不能为空");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("save_cue_custom_role", {
          uuid: activeCueUuid,
          roleId: null,
          name: roleName,
          sessionUid: cueRoleSessionDraft.trim() || null,
          rolePrompt: cueRolePromptDraft.trim() || null,
        });
        cueRoleComposerOpen = false;
        cueRoleNameDraft = "";
        cueRoleSessionDraft = "";
        cueRolePromptDraft = "";
      });
    });

    document.querySelectorAll<HTMLButtonElement>("[data-select-cue-agent]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const agentUid = btn.dataset.selectCueAgent;
        if (!agentUid) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("select_cue_agent", {
            uuid: activeCueUuid,
            agentUid,
          });
        });
      });
    });

    document.querySelectorAll<HTMLButtonElement>("[data-delete-cue-role]").forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const roleId = btn.dataset.deleteCueRole;
        if (!roleId) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("delete_cue_custom_role", {
            uuid: activeCueUuid,
            roleId,
          });
        });
      });
    });

    document.querySelector("#xiaodou-logout-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        clearXiaodouAuthDrafts();
        snapshot = await invoke<ManagerSnapshot>("logout_xiaodou_account", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelectorAll<HTMLButtonElement>("[data-xiaodou-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tab = btn.dataset.xiaodouTab as "sms" | "qr" | "cookie" | undefined;
        if (!tab || xiaodouLoginTab === tab) return;
        xiaodouLoginTab = tab;
        cueStageError = "";
        rerenderPreservingScroll();
      });
    });

    document.querySelector("#xiaodou-sso-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("open_xiaodou_sso_login", {
          uuid: activeCueUuid,
        });
        xiaodouSmsHint = t("已打开小豆官方认证窗口，完成手机号验证码登录后将自动同步");
      });
    });

    document.querySelector("#xiaodou-check-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("check_xiaodou_login_status", {
          uuid: activeCueUuid,
        });
        const synced = snapshot.accounts.find(
          (a) => a.providerId === "xiaodou" && a.uuid === activeCueUuid
        );
        if (synced?.authState === "authenticated") {
          clearXiaodouAuthDrafts();
        }
      });
    });

    document.querySelector("#xiaodou-qr-refresh-btn")?.addEventListener("click", () => {
      void loadXiaodouQrCode(activeCueUuid);
    });

    const xdCookieInput = document.querySelector<HTMLTextAreaElement>("#xiaodou-cookie-input");
    xdCookieInput?.addEventListener("input", () => {
      xiaodouCookieDraft = xdCookieInput.value;
      cueStageError = "";
    });

    document.querySelector("#xiaodou-import-cookie-btn")?.addEventListener("click", () => {
      const raw = xiaodouCookieDraft.trim();
      if (!raw) {
        cueStageError = t("请先粘贴包含 sessionid / sid_tt 的 Cookie");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("import_account_cookies", {
          providerId: "xiaodou",
          uuid: activeCueUuid,
          rawCookies: raw,
        });
        clearXiaodouAuthDrafts();
      });
    });

    document.querySelector("#dot-browser-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("start_dot_browser_login", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#dot-cancel-waiting-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_dot_browser_login", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#dot-copy-oauth-url-btn")?.addEventListener("click", async () => {
      const url = snapshot?.dotOauthAuthorizeUrl;
      if (!url) return;
      try {
        await navigator.clipboard.writeText(url);
        if (snapshot) {
          snapshot = { ...snapshot, notice: t("已复制 OpenAI 授权链接，可粘贴到无痕窗口登录") };
          rerenderPreservingScroll();
        }
      } catch (err) {
        cueStageError = String(err);
        rerenderPreservingScroll();
      }
    });

    document.querySelector("#dot-toggle-paste-btn")?.addEventListener("click", () => {
      dotShowManualPaste = !dotShowManualPaste;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    const dotCallbackInput = document.querySelector<HTMLTextAreaElement>("#dot-callback-input");
    dotCallbackInput?.addEventListener("input", () => {
      dotCallbackDraft = dotCallbackInput.value;
      cueStageError = "";
    });

    document.querySelector("#dot-complete-callback-btn")?.addEventListener("click", () => {
      const raw = dotCallbackDraft.trim();
      if (!raw) {
        cueStageError = t("请先粘贴回调 URL 或 OpenAI Access Token");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("complete_dot_oauth_callback", {
          uuid: activeCueUuid,
          input: raw,
        });
        dotCallbackDraft = "";
        dotShowManualPaste = false;
      });
    });

    document.querySelector("#dot-logout-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        dotCallbackDraft = "";
        dotShowManualPaste = false;
        snapshot = await invoke<ManagerSnapshot>("logout_dot_account", {
          uuid: activeCueUuid,
        });
      });
    });

    const cueDirectInput = document.querySelector<HTMLTextAreaElement>("#cue-direct-input");
    const openDirectTeam = (team: boolean) => {
      const origin = directTeamOrigin(state, { providerId: activeDirectPid, uuid: activeCueUuid });
      return openTeam(makeTeamDraft(state, origin, team,
        cueDirectDrafts[activeDraftKey] ?? cueDirectInput?.value ?? "", directAttachedFiles[activeDraftKey] ?? []));
    };
    document.querySelector("#team-start")?.addEventListener("click", () => void openDirectTeam(true));
    const submitCueDirect = async () => {
      if (cueDirectSending || document.querySelector("#cue-direct-stop-btn")) return;
      const baseText = (cueDirectDrafts[activeDraftKey] ?? cueDirectInput?.value ?? "").trim();
      const files = directAttachedFiles[activeDraftKey] ?? [];
      if (!baseText && files.length === 0) return;
      if (files.some(f => f.document)) {
        await openDirectTeam(false);
        return;
      }
      const browserIntent = shouldTriggerBuiltinBrowserControl(baseText, bbAutoControlEnabled);
      if (
        builtinBrowserOpen &&
        activeDirectPid !== "muse" &&
        baseText &&
        files.length === 0 &&
        browserIntent.matched
      ) {
        if (builtinBrowserRunning) return;
        cueDirectDrafts[activeDraftKey] = "";
        if (cueDirectInput) cueDirectInput.value = "";
        builtinBrowserRunning = true;
        builtinBrowserPaused = false;
        builtinBrowserStep = 0;
        builtinBrowserMaxSteps = 0;
        builtinBrowserStatusText = t("正在读取右侧网页…");
        builtinBrowserStatusError = false;
        builtinBrowserTaskId = null;
        render();
        syncBuiltinBrowserLayoutToBackend(true);
        try {
          builtinBrowserTaskId = await invoke<string>("run_builtin_browser_chat", {
            providerId: activeDirectPid,
            accountUuid: activeCueUuid,
            message: browserIntent.cleanText,
            history: [],
          });
        } catch (err) {
          builtinBrowserRunning = false;
          builtinBrowserPaused = false;
          builtinBrowserStatusText = String(err);
          builtinBrowserStatusError = true;
          render();
          syncBuiltinBrowserLayoutToBackend(true);
        }
        return;
      }
      const textFiles = files.filter((f) => !f.isBinary && f.textContent != null);
      const binFiles = files.filter((f) => f.isBinary && f.dataBase64);
      const attachBlock = textFiles
        .map((f) => {
          const ext = f.name.includes(".") ? f.name.split(".").pop()?.toLowerCase() ?? "text" : "text";
          return `${t("[附件: {0}]", f.name)}\n\`\`\`${ext}\n${(f.textContent ?? "").trimEnd()}\n\`\`\``;
        })
        .join("\n\n");
      const text = [baseText, attachBlock].filter(Boolean).join("\n\n");
      const uploadAttachments: DirectUploadAttachment[] = binFiles.map((f) => ({
        name: f.name,
        mimeType: f.mimeType,
        dataBase64: f.dataBase64!,
        size: f.size,
      }));
      const directScrollKey = `direct:${activeDirectPid}:${activeCueUuid}`;
      cueDirectSending = true;
      cueStageError = "";
      forceChatScrollBottomKeys.add(directScrollKey);
      rerenderPreservingScroll();
      try {
        snapshot = await invoke<ManagerSnapshot>("send_direct_message", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          content: text,
          attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
        });
        cueDirectDrafts[activeDraftKey] = "";
        directAttachedFiles[activeDraftKey] = [];
        if (failedDirectRetry?.draftKey === activeDraftKey) {
          failedDirectRetry = null;
        }
      } catch (err) {
        cueStageError = String(err);
        failedDirectRetry = {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          draftKey: activeDraftKey,
          text: baseText,
        };
      } finally {
        cueDirectSending = false;
        rerenderPreservingScroll();
      }
    };

    cueDirectInput?.addEventListener("input", () => {
      cueDirectDrafts[activeDraftKey] = cueDirectInput.value;
    });
    cueDirectInput?.addEventListener("dragover", (e) => {
      e.preventDefault();
    });
    cueDirectInput?.addEventListener("drop", (e) => {
      if (e.dataTransfer?.files?.length) {
        e.preventDefault();
        void appendDirectFiles(e.dataTransfer.files);
      }
    });
    cueDirectInput?.addEventListener("paste", (e) => {
      const cd = e.clipboardData;
      if (!cd) return;
      const pasted: File[] = [];
      if (cd.files?.length) {
        pasted.push(...Array.from(cd.files));
      } else if (cd.items?.length) {
        for (const item of Array.from(cd.items)) {
          if (item.kind === "file") {
            const f = item.getAsFile();
            if (f) pasted.push(f);
          }
        }
      }
      if (pasted.length > 0 && (activeDirectPid === "hark" || activeDirectPid === "muse")) {
        e.preventDefault();
        void appendDirectFiles(pasted);
      }
    });
    const cueSlashCtrl = bindSlashTemplateMenu(
      cueDirectInput,
      document.querySelector<HTMLElement>("#direct-slash-menu"),
      (nextVal) => {
        cueDirectDrafts[activeDraftKey] = nextVal;
      }
    );
    cueDirectInput?.addEventListener("keydown", (e) => {
      if (cueSlashCtrl.handleKeyDown(e)) {
        return;
      }
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
        e.preventDefault();
        void submitCueDirect();
      }
    });
    document.querySelector("#cue-direct-send-btn")?.addEventListener("click", () => {
      void submitCueDirect();
    });
    document.querySelector("#direct-retry-send-btn")?.addEventListener("click", () => {
      if (!failedDirectRetry || failedDirectRetry.draftKey !== activeDraftKey) return;
      if (!cueDirectDrafts[activeDraftKey]?.trim()) {
        cueDirectDrafts[activeDraftKey] = failedDirectRetry.text;
      }
      failedDirectRetry = null;
      void submitCueDirect();
    });
    document.querySelector("#direct-retry-dismiss-btn")?.addEventListener("click", () => {
      failedDirectRetry = null;
      rerenderPreservingScroll();
    });
    document.querySelector("#direct-topics-toggle-btn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      directTopicsOpen = !directTopicsOpen;
      rerenderPreservingScroll();
    });
    document.querySelector("#direct-topics-close-btn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      directTopicsOpen = false;
      rerenderPreservingScroll();
    });
    document.querySelectorAll<HTMLElement>("[data-switch-topic-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const topicId = btn.dataset.switchTopicId;
        if (!topicId) return;
        directTopicsOpen = false;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("switch_direct_chat_topic", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            topicId,
          });
        });
      });
    });
    document.querySelectorAll<HTMLElement>("[data-delete-topic-id]").forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const topicId = btn.dataset.deleteTopicId;
        if (!topicId) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("delete_direct_chat_topic", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            topicId,
          });
          if (topicId === "__current__") {
            directTopicsOpen = false;
          }
        });
      });
    });
    document.querySelector("#cue-direct-new-topic-btn")?.addEventListener("click", () => {
      directTopicsOpen = false;
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("clear_direct_chat", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
        });
      });
    });
  }

  ensureXiaodouQrLifecycle(activeDirectTarget);

  const activeHarkUuid =
    provider.id === "hark" && state.activeAccount?.providerId === "hark"
      ? state.activeAccount.uuid
      : null;

  if (activeHarkUuid) {
    const runHarkStageAction = async (fn: () => Promise<void>) => {
      if (harkStageBusy) return;
      harkStageBusy = true;
      harkStageError = "";
      rerenderPreservingScroll();
      try {
        await fn();
      } catch (err) {
        harkStageError = String(err);
      } finally {
        harkStageBusy = false;
        rerenderPreservingScroll();
      }
    };

    document.querySelector("#hark-reopen-browser-btn")?.addEventListener("click", () => {
      void runHarkStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("reopen_hark_browser_login", {
          uuid: activeHarkUuid,
        });
      });
    });

    document.querySelector("#hark-cancel-waiting-btn")?.addEventListener("click", () => {
      void runHarkStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_hark_browser_waiting", {
          uuid: activeHarkUuid,
        });
      });
    });

    const harkCookieDetails = document.querySelector<HTMLDetailsElement>("#hark-cookie-fallback");
    harkCookieDetails?.addEventListener("toggle", () => {
      harkCookieDetailsOpen = harkCookieDetails.open;
    });

    const harkCookieInput = document.querySelector<HTMLTextAreaElement>("#hark-cookie-input");
    harkCookieInput?.addEventListener("input", () => {
      harkCookieDraft = harkCookieInput.value;
      harkStageError = "";
    });

    document.querySelector("#hark-import-cookie-btn")?.addEventListener("click", () => {
      const raw = harkCookieDraft.trim();
      if (!raw) {
        harkStageError = t("请先粘贴 Hark Cookie 内容");
        rerenderPreservingScroll();
        return;
      }
      void runHarkStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("import_account_cookies", {
          providerId: "hark",
          uuid: activeHarkUuid,
          rawCookies: raw,
        });
        if (snapshot.harkBrowserWaitingUuid === activeHarkUuid) {
          snapshot = await invoke<ManagerSnapshot>("cancel_hark_browser_waiting", {
            uuid: activeHarkUuid,
          }).catch(() => snapshot!);
        }
        harkCookieDraft = "";
        harkCookieDetailsOpen = false;
      });
    });
  }

  document.querySelector("#check-update-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none") return;
    await setModal({ kind: "update" });
    const stale =
      !updateState.result ||
      (updateState.result.hasUpdate && !updateState.result.downloadUrl) ||
      (!updateState.result.hasUpdate && Date.now() - updateState.lastCheckedAt > 5 * 60 * 1000);
    if (stale && !updateState.checking && !updateState.installing) {
      await runCheckForUpdates(false);
    }
  });

  document.querySelector("#update-recheck-btn")?.addEventListener("click", async () => {
    await runCheckForUpdates(false);
  });

  document.querySelector("#update-install-btn")?.addEventListener("click", async () => {
    await runDownloadAndInstall();
  });

  document.querySelector("#update-open-page-btn")?.addEventListener("click", async () => {
    const pageUrl = updateState.result?.releasePageUrl;
    if (!pageUrl) return;
    try {
      await invoke("open_external_url", { url: pageUrl });
    } catch (err) {
      updateState.error = String(err);
      rerenderPreservingScroll();
    }
  });

  document.querySelectorAll<HTMLElement>("[data-resolve-uuid]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const uuid = btn.dataset.resolveUuid;
      const keepProviderId = btn.dataset.resolveProvider;
      if (uuid && keepProviderId) {
        await callCommand("resolve_uuid_conflict", { keepProviderId, uuid });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-copy-cookie-uuid]").forEach((button) => {
    let feedbackTimer: number | undefined;
    button.addEventListener("click", async (event) => {
      event.stopPropagation();
      const uuid = button.dataset.copyCookieUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(button, provider.id);
      const copyKey = `${targetPid}:${uuid}`;
      if (copyingCookies.has(copyKey)) return;
      copyingCookies.add(copyKey);
      window.clearTimeout(feedbackTimer);
      const isIconBtn = button.classList.contains("copy-cookie-btn");
      const defaultText = button.dataset.origLabel ?? (button.textContent?.trim() || t("复制 Cookie"));
      if (!isIconBtn && !button.dataset.origLabel) {
        button.dataset.origLabel = defaultText;
      }
      button.classList.remove("copied");
      button.dataset.copyLabel = t("复制中…");
      if (!isIconBtn) button.textContent = t("复制中…");
      try {
        await invoke<void>("copy_account_cookie", { providerId: targetPid, uuid });
        button.dataset.copyLabel = t("已复制 Cookie");
        if (!isIconBtn) button.textContent = t("已复制 Cookie");
        button.classList.add("copied");
        feedbackTimer = window.setTimeout(() => {
          button.classList.remove("copied");
          button.dataset.copyLabel = t("复制 Cookie");
          if (!isIconBtn) button.textContent = defaultText;
        }, 1800);
      } catch (err) {
        button.dataset.copyLabel = t("复制 Cookie");
        if (!isIconBtn) button.textContent = defaultText;
        if (snapshot) {
          snapshot = { ...snapshot, notice: String(err) };
          rerenderPreservingScroll();
        }
      } finally {
        copyingCookies.delete(copyKey);
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-export-account-chat-provider]").forEach((button) => {
    button.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const pid = button.dataset.exportAccountChatProvider as ProviderId | undefined;
      const uuid = button.dataset.exportAccountChatUuid;
      if (!pid || !uuid || !snapshot) return;
      const sKey = `${pid}:${uuid}`;
      if (exportingAccountChatKey === sKey) return;
      const acc = snapshot.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
      const displayName = (acc ? sidebarAccountName(acc) : "") || uuid;
      const directChat = (snapshot.cueDirectChats ?? []).find(
        (c) => (c.providerId ?? "cue") === pid && c.accountUuid === uuid
      );
      if (directChat && directChat.messages.length > 0) {
        await exportConversationMarkdown(
          t("{0}-对话记录.md", displayName),
          t("{0} 单聊记录", displayName),
          directChat.messages,
          (err) => {
            if (snapshot) {
              snapshot = { ...snapshot, notice: err };
              rerenderPreservingScroll();
            }
          }
        );
        return;
      }
      exportingAccountChatKey = sKey;
      rerenderPreservingScroll();
      try {
        const res = await invoke<{
          filename: string;
          savedPath: string | null;
          downloadId: number | null;
        }>("export_active_webview_chat", {
          providerId: pid,
          uuid,
        });
        if (snapshot) {
          snapshot = {
            ...snapshot,
            notice: res.savedPath
              ? t("已导出对话至：{0}", res.savedPath)
              : t("已导出对话：{0}", res.filename),
          };
        }
      } catch (err) {
        if (snapshot) {
          snapshot = { ...snapshot, notice: String(err) };
        }
      } finally {
        exportingAccountChatKey = null;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-reload-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.reloadUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const isActive =
        snapshot?.activeAccount?.providerId === targetPid &&
        snapshot?.activeAccount?.uuid === uuid;
      const optimistic = isActive ? { providerId: targetPid, uuid } : null;
      await callCommand("reload_account", { providerId: targetPid, uuid }, optimistic);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-relogin-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.reloginUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      await callCommand(
        "clear_account_data",
        { providerId: targetPid, uuid },
        { providerId: targetPid, uuid }
      );
    });
  });

  document.querySelector("#drawer-diag-retest-proxy-btn")?.addEventListener("click", async (ev) => {
    const el = ev.currentTarget as HTMLElement;
    const pid = el.dataset.providerId as ProviderId | undefined;
    const uuid = el.dataset.uuid;
    if (!pid || !uuid) return;
    const acc = state.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
    if (!acc) return;
    const key = proxyHealthKey(acc.providerId, acc.uuid);
    if (drawerDiagTestingKey === key) return;
    drawerDiagTestingKey = key;
    rerenderPreservingScroll();
    try {
      await testSavedAccountRoute(acc, "drawer");
    } finally {
      if (drawerDiagTestingKey === key) drawerDiagTestingKey = null;
      rerenderPreservingScroll();
    }
  });

  document.querySelector("#drawer-diag-reload-btn")?.addEventListener("click", async (ev) => {
    const el = ev.currentTarget as HTMLElement;
    const targetPid = el.dataset.providerId as ProviderId | undefined;
    const uuid = el.dataset.uuid;
    if (!targetPid || !uuid) return;
    const isActive =
      snapshot?.activeAccount?.providerId === targetPid && snapshot?.activeAccount?.uuid === uuid;
    await callCommand(
      "reload_account",
      { providerId: targetPid, uuid },
      isActive ? { providerId: targetPid, uuid } : null
    );
  });

  document.querySelectorAll<HTMLElement>("[data-rename-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.renameUuid;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (acc) {
        renameRemarkDraft = acc.remark ?? "";
        renameAccountEmailDraft = acc.accountEmail ?? "";
        renameAccountEmailInitial = acc.accountEmail ?? "";
        await setModal({
          kind: "rename",
          account: acc,
          draft: acc.autoAlias ? "" : acc.alias,
          proxyDraft: acc.proxyUrl ?? "",
          proxyViaRelayDraft: Boolean(acc.proxyViaRelay),
          proxyPoolIdDraft: acc.proxyPoolId ?? "",
          proxyPoolNodeIdDraft: acc.proxyPoolNodeId ?? "",
          timezoneDraft: acc.timezone ?? "",
          cookieDraft: "",
          lightweightChat: Boolean(acc.lightweightChat),
          keepReady: Boolean(acc.keepReady),
        });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-toggle-lightweight-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.toggleLightweightUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const enabled = btn.dataset.lightweightEnabled !== "1";
      cueStageError = "";
      await callCommand("set_account_lightweight_chat", {
        providerId: targetPid,
        uuid,
        enabled,
      });
    });
  });

  document.querySelectorAll<HTMLElement>("[data-remove-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.removeUuid;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (acc) {
        await setModal({ kind: "remove", account: acc });
      }
    });
  });

  document.querySelectorAll<HTMLElement>(".row-ops").forEach((ops) => {
    ops.addEventListener("click", (ev) => {
      ev.stopPropagation();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-move-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      if (modal.kind !== "none" || state.conflicts.length > 0) return;
      const uuid = btn.dataset.moveUuid;
      const dir = btn.dataset.moveDir;
      if (!uuid || (dir !== "up" && dir !== "down")) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const ordered = state.accounts
        .filter((a) => a.providerId === targetPid)
        .map((a) => a.uuid);
      const idx = ordered.indexOf(uuid);
      if (idx === -1) return;
      const targetIdx = dir === "up" ? idx - 1 : idx + 1;
      if (targetIdx < 0 || targetIdx >= ordered.length) return;
      [ordered[idx], ordered[targetIdx]] = [ordered[targetIdx], ordered[idx]];
      await callCommand("reorder_accounts", {
        providerId: targetPid,
        orderedUuids: ordered,
      });
    });
  });

  activeLongPressDragCleanup?.();
  activeLongPressDragCleanup = null;

  document.querySelectorAll<HTMLElement>("[data-switch-uuid]").forEach((row) => {
    row.addEventListener("dragstart", (ev) => {
      if (
        row.getAttribute("draggable") !== "true" ||
        isMobilePlatform(state.platform) ||
        modal.kind !== "none" ||
        state.conflicts.length > 0 ||
        busy
      ) {
        ev.preventDefault();
        return;
      }
      const uuid = row.dataset.switchUuid;
      if (!uuid) {
        ev.preventDefault();
        return;
      }
      draggingAccountUuid = uuid;
      if (ev.dataTransfer) {
        ev.dataTransfer.effectAllowed = "move";
        ev.dataTransfer.setData("text/plain", uuid);
      }
      requestAnimationFrame(() => row.classList.add("dragging"));
    });

    row.addEventListener("dragover", (ev) => {
      if (!draggingAccountUuid) return;
      const targetUuid = row.dataset.switchUuid;
      if (!targetUuid || targetUuid === draggingAccountUuid) return;
      ev.preventDefault();
      if (ev.dataTransfer) {
        ev.dataTransfer.dropEffect = "move";
      }
      const rect = row.getBoundingClientRect();
      const insertBefore = ev.clientY < rect.top + rect.height / 2;
      row.classList.toggle("drag-over-top", insertBefore);
      row.classList.toggle("drag-over-bottom", !insertBefore);
    });

    row.addEventListener("dragleave", (ev) => {
      if (row.contains(ev.relatedTarget as Node | null)) return;
      row.classList.remove("drag-over-top", "drag-over-bottom");
    });

    row.addEventListener("drop", async (ev) => {
      if (!draggingAccountUuid) return;
      ev.preventDefault();
      ev.stopPropagation();
      const srcUuid = draggingAccountUuid;
      const targetUuid = row.dataset.switchUuid;
      const insertBefore = row.classList.contains("drag-over-top");
      row.classList.remove("drag-over-top", "drag-over-bottom");
      if (!targetUuid || targetUuid === srcUuid) return;
      const ordered = state.accounts
        .filter((a) => a.providerId === provider.id)
        .map((a) => a.uuid);
      const fromIdx = ordered.indexOf(srcUuid);
      if (fromIdx === -1) return;
      ordered.splice(fromIdx, 1);
      const toIdx = ordered.indexOf(targetUuid);
      if (toIdx === -1) return;
      ordered.splice(insertBefore ? toIdx : toIdx + 1, 0, srcUuid);
      draggingAccountUuid = null;
      await callCommand("reorder_accounts", {
        providerId: provider.id,
        orderedUuids: ordered,
      });
    });

    row.addEventListener("dragend", () => {
      draggingAccountUuid = null;
      document
        .querySelectorAll<HTMLElement>(".account-row.dragging, .account-row.drag-over-top, .account-row.drag-over-bottom")
        .forEach((el) => {
          el.classList.remove("dragging", "drag-over-top", "drag-over-bottom");
        });
    });

    row.addEventListener("mouseenter", () => {
      clearHoverPrewarmTimer();
      if (
        isMobilePlatform(state.platform) ||
        state.platform === "windows" ||
        modal.kind !== "none" ||
        busy
      ) {
        return;
      }
      const uuid = row.dataset.switchUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(row, provider.id);
      if (
        targetPid === "cue" ||
        targetPid === "xiaodou" ||
        targetPid === "dot" ||
        targetPid === "api" ||
        targetPid === "cli"
      ) {
        return;
      }
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (!acc || acc.lightweightChat) return;
      const isActive =
        state.activeAccount?.providerId === targetPid && state.activeAccount?.uuid === uuid;
      const isWarm = state.warmAccounts.some(
        (w) => w.providerId === targetPid && w.uuid === uuid
      );
      if (isActive || isWarm) return;
      hoverPrewarmTimer = window.setTimeout(() => {
        hoverPrewarmTimer = null;
        void invoke("prewarm_account", { providerId: targetPid, uuid }).catch(() => {});
      }, 220);
    });

    row.addEventListener("mouseleave", clearHoverPrewarmTimer);
    row.addEventListener("mousedown", () => {
      clearHoverPrewarmTimer();
      if (
        isMobilePlatform(state.platform) ||
        state.platform === "windows" ||
        modal.kind !== "none" ||
        busy
      ) {
        return;
      }
      const uuid = row.dataset.switchUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(row, provider.id);
      if (
        targetPid === "cue" ||
        targetPid === "xiaodou" ||
        targetPid === "dot" ||
        targetPid === "api" ||
        targetPid === "cli"
      ) {
        return;
      }
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (!acc || acc.lightweightChat) return;
      const isWarm = state.warmAccounts.some(
        (w) => w.providerId === targetPid && w.uuid === uuid
      );
      if (!isWarm) {
        void invoke("prewarm_account", { providerId: targetPid, uuid }).catch(() => {});
      }
    });

    row.addEventListener("click", async (ev) => {
      if ((ev.target as Element | null)?.closest("[data-remark-edit-uuid]")) return;
      clearHoverPrewarmTimer();
      const uuid = row.dataset.switchUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(row, provider.id);
      await openAccountSession(targetPid, uuid);
    });

    if (row.classList.contains("wx-chat-row") && !row.classList.contains("wx-mob-chat-row")) {
      row.addEventListener("pointerdown", (ev) => {
        if (
          ev.button !== 0 ||
          isMobilePlatform(state.platform) ||
          modal.kind !== "none" ||
          state.conflicts.length > 0 ||
          busy ||
          desktopSearchQuery.trim().length > 0 ||
          isAccountDragReordering
        ) {
          return;
        }
        const hitEl = ev.target as Element | null;
        if (hitEl?.closest("button, a, input, .wx-remark-add-btn, .wx-remark-badge")) return;
        const srcUuid = row.dataset.switchUuid;
        if (!srcUuid) return;
        const srcPid = resolveElementProviderId(row, provider.id);
        const listEl = row.closest<HTMLElement>(".wx-chat-list");
        if (!listEl) return;
        const scrollEl = row.closest<HTMLElement>(".wx-list-scroll");
        const peerSelector = `.wx-chat-row[data-switch-uuid][data-provider-id="${CSS.escape(srcPid)}"]`;
        if (listEl.querySelectorAll(peerSelector).length < 2) return;

        const srcPinned = row.classList.contains("pinned");
        const isMouse = ev.pointerType === "mouse";
        const holdDelayMs = isMouse ? 160 : 210;
        const jitterLimitPx = isMouse ? 12 : 8;
        const SWAP_DEADZONE_PX = 6;
        const pointerId = ev.pointerId;
        const startX = ev.clientX;
        const startY = ev.clientY;
        let lastClientX = startX;
        let lastClientY = startY;
        let activeDrag = false;
        let settling = false;
        let cleanedUp = false;
        let ghostEl: HTMLDivElement | null = null;
        let ghostCard: HTMLElement | null = null;
        let ghostBaseLeft = 0;
        let ghostBaseTop = 0;
        let dragHeight = 0;
        let originalNextSibling: ChildNode | null = null;
        let initialVisibleUuids: string[] = [];
        let moveRafId: number | null = null;
        let autoScrollRafId: number | null = null;
        let settleTimer: number | null = null;
        let onExternalInterrupt: (() => void) | null = null;

        const preventNativeDragNoise = (e: Event) => {
          e.preventDefault();
        };

        const detachListeners = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
          window.removeEventListener("pointercancel", onCancel);
          window.removeEventListener("keydown", onKey);
          window.removeEventListener("blur", onBlur);
          listEl.removeEventListener("lostpointercapture", onLostPointerCapture);
          window.removeEventListener("dragstart", preventNativeDragNoise, true);
          document.removeEventListener("selectstart", preventNativeDragNoise, true);
          window.removeEventListener("contextmenu", preventNativeDragNoise, true);
        };

        const stopAnimationFrames = () => {
          if (moveRafId !== null) {
            cancelAnimationFrame(moveRafId);
            moveRafId = null;
          }
          if (autoScrollRafId !== null) {
            cancelAnimationFrame(autoScrollRafId);
            autoScrollRafId = null;
          }
        };

        const clearSiblingTransforms = () => {
          Array.from(listEl.children).forEach((child) => {
            if (child instanceof HTMLElement) {
              child.style.transition = "";
              child.style.transform = "";
              child.classList.remove("wx-drag-peer");
            }
          });
        };

        const cleanup = (restoreDom: boolean, flushDeferred: boolean) => {
          if (cleanedUp) return;
          cleanedUp = true;
          window.clearTimeout(pressFeedbackTimer);
          window.clearTimeout(holdTimer);
          if (settleTimer !== null) {
            window.clearTimeout(settleTimer);
            settleTimer = null;
          }
          stopAnimationFrames();
          detachListeners();
          if (restoreDom && activeDrag && !settling) {
            if (originalNextSibling && originalNextSibling.parentNode === listEl) {
              listEl.insertBefore(row, originalNextSibling);
            } else if (originalNextSibling === null && row.parentNode === listEl) {
              listEl.appendChild(row);
            }
          }
          ghostEl?.remove();
          ghostEl = null;
          ghostCard = null;
          row.classList.remove("wx-drag-pressing", "wx-drag-placeholder", "dragging");
          listEl.classList.remove("wx-drag-reordering");
          document.body.classList.remove("wx-body-drag-reordering");
          clearSiblingTransforms();
          try {
            if (listEl.hasPointerCapture(pointerId)) listEl.releasePointerCapture(pointerId);
          } catch {}
          if (activeLongPressDragCleanup === forceCleanup) activeLongPressDragCleanup = null;
          endAccountDragReordering(flushDeferred);
        };

        const forceCleanup = () => {
          if (settling && !cleanedUp) {
            onExternalInterrupt?.();
          }
          cleanup(false, false);
        };

        const resolveTargetPinned = (): boolean => {
          const peers = Array.from(listEl.querySelectorAll<HTMLElement>(peerSelector));
          const idx = peers.indexOf(row);
          const prevPeer = idx > 0 ? peers[idx - 1] : null;
          const nextPeer = idx >= 0 && idx < peers.length - 1 ? peers[idx + 1] : null;
          if (nextPeer?.classList.contains("pinned")) return true;
          if (prevPeer && !prevPeer.classList.contains("pinned")) return false;
          return srcPinned;
        };

        const moveRowWithFlip = (applyMove: () => void) => {
          const siblings = Array.from(listEl.children).filter(
            (el): el is HTMLElement => el instanceof HTMLElement && el !== row
          );
          const beforeTops = new Map<HTMLElement, number>();
          siblings.forEach((el) => {
            beforeTops.set(el, el.getBoundingClientRect().top);
          });
          applyMove();
          let anyMoved = false;
          siblings.forEach((el) => {
            el.style.transition = "none";
            el.style.transform = "";
          });
          siblings.forEach((el) => {
            const before = beforeTops.get(el);
            if (before === undefined) return;
            const delta = before - el.getBoundingClientRect().top;
            if (Math.abs(delta) >= 0.5) {
              el.style.transform = `translate3d(0, ${delta}px, 0)`;
              anyMoved = true;
            }
          });
          if (anyMoved) {
            void listEl.offsetHeight;
          }
          siblings.forEach((el) => {
            el.style.transition = "";
            el.style.transform = "";
          });
        };

        const updateDragPosition = (clientX: number, clientY: number) => {
          if (!activeDrag || settling || !ghostEl) return;
          const rawDy = clientY - startY;
          let ghostTop = ghostBaseTop + rawDy;
          if (scrollEl) {
            const sr = scrollEl.getBoundingClientRect();
            ghostTop = Math.max(
              sr.top - dragHeight * 0.35,
              Math.min(sr.bottom - dragHeight * 0.65, ghostTop)
            );
          }
          const dy = ghostTop - ghostBaseTop;
          const dx = Math.max(-8, Math.min(8, (clientX - startX) * 0.16));
          ghostEl.style.transform = `translate3d(${dx}px, ${dy}px, 0)`;

          const ghostCenterY = ghostTop + dragHeight / 2;
          const peers = Array.from(listEl.querySelectorAll<HTMLElement>(peerSelector));
          const curIdx = peers.indexOf(row);
          if (curIdx === -1) return;
          const listTop = listEl.getBoundingClientRect().top;

          let swapBefore: HTMLElement | null = null;
          for (let i = 0; i < curIdx; i += 1) {
            const p = peers[i];
            const mid = listTop + p.offsetTop + p.offsetHeight / 2;
            if (ghostCenterY < mid - SWAP_DEADZONE_PX) {
              swapBefore = p;
              break;
            }
          }
          if (swapBefore) {
            const swapIdx = peers.indexOf(swapBefore);
            const prevBeforeSwap = swapIdx > 0 ? peers[swapIdx - 1] : null;
            if (
              srcPinned &&
              !swapBefore.classList.contains("pinned") &&
              (!prevBeforeSwap || prevBeforeSwap.classList.contains("pinned"))
            ) {
              const firstUnpinnedGroup = Array.from(
                listEl.querySelectorAll<HTMLElement>('.wx-chat-row[data-select-group-id]:not(.pinned)')
              ).find((grp) => grp.offsetTop < swapBefore!.offsetTop && (!prevBeforeSwap || grp.offsetTop > prevBeforeSwap.offsetTop));
              if (firstUnpinnedGroup) {
                moveRowWithFlip(() => firstUnpinnedGroup.before(row));
              } else {
                moveRowWithFlip(() => swapBefore!.before(row));
              }
            } else {
              moveRowWithFlip(() => swapBefore!.before(row));
            }
          } else {
            let swapAfter: HTMLElement | null = null;
            for (let i = peers.length - 1; i > curIdx; i -= 1) {
              const p = peers[i];
              const mid = listTop + p.offsetTop + p.offsetHeight / 2;
              if (ghostCenterY > mid + SWAP_DEADZONE_PX) {
                swapAfter = p;
                break;
              }
            }
            if (swapAfter) {
              const swapIdx = peers.indexOf(swapAfter);
              const nextAfterSwap = swapIdx + 1 < peers.length ? peers[swapIdx + 1] : null;
              if (
                !srcPinned &&
                swapAfter.classList.contains("pinned") &&
                !nextAfterSwap?.classList.contains("pinned")
              ) {
                if (nextAfterSwap) {
                  moveRowWithFlip(() => nextAfterSwap.before(row));
                } else {
                  const unpinnedGroups = Array.from(
                    listEl.querySelectorAll<HTMLElement>('.wx-chat-row[data-select-group-id]:not(.pinned)')
                  );
                  const lastUnpinnedGroup = unpinnedGroups[unpinnedGroups.length - 1] ?? null;
                  if (lastUnpinnedGroup && lastUnpinnedGroup.offsetTop > swapAfter.offsetTop) {
                    moveRowWithFlip(() => lastUnpinnedGroup.after(row));
                  } else {
                    moveRowWithFlip(() => swapAfter!.after(row));
                  }
                }
              } else {
                moveRowWithFlip(() => swapAfter!.after(row));
              }
            }
          }

          if (ghostCard) {
            ghostCard.classList.toggle("pinned", resolveTargetPinned());
          }
        };

        const scheduleDragUpdate = () => {
          if (moveRafId !== null) return;
          moveRafId = requestAnimationFrame(() => {
            moveRafId = null;
            updateDragPosition(lastClientX, lastClientY);
          });
        };

        const stepAutoScroll = () => {
          autoScrollRafId = null;
          if (!activeDrag || settling || !scrollEl) return;
          const sr = scrollEl.getBoundingClientRect();
          const edgeZone = 44;
          let deltaScroll = 0;
          if (lastClientY < sr.top + edgeZone) {
            const ratio = Math.min(1, (sr.top + edgeZone - lastClientY) / edgeZone);
            deltaScroll = -Math.max(2, Math.min(12, Math.ceil(ratio * 11)));
          } else if (lastClientY > sr.bottom - edgeZone) {
            const ratio = Math.min(1, (lastClientY - (sr.bottom - edgeZone)) / edgeZone);
            deltaScroll = Math.max(2, Math.min(12, Math.ceil(ratio * 11)));
          }
          if (deltaScroll !== 0) {
            const prevTop = scrollEl.scrollTop;
            scrollEl.scrollTop += deltaScroll;
            if (scrollEl.scrollTop !== prevTop) {
              updateDragPosition(lastClientX, lastClientY);
            }
          }
          autoScrollRafId = requestAnimationFrame(stepAutoScroll);
        };

        const startDrag = () => {
          if (cleanedUp || activeDrag) return;
          window.clearTimeout(pressFeedbackTimer);
          window.clearTimeout(holdTimer);
          row.classList.remove("wx-drag-pressing");
          // Switch content-visibility to visible BEFORE measuring startRect so geometry never jumps.
          listEl.classList.add("wx-drag-reordering");
          listEl.querySelectorAll<HTMLElement>(peerSelector).forEach((el) => {
            el.classList.add("wx-drag-peer");
          });
          const startRect = row.getBoundingClientRect();
          ghostBaseLeft = startRect.left;
          ghostBaseTop = startRect.top;
          dragHeight = startRect.height;
          originalNextSibling = row.nextSibling;
          initialVisibleUuids = Array.from(listEl.querySelectorAll<HTMLElement>(peerSelector))
            .map((el) => el.dataset.switchUuid)
            .filter((u): u is string => Boolean(u));

          const ghost = document.createElement("div");
          ghost.className = "wx-drag-ghost";
          ghost.style.left = `${ghostBaseLeft}px`;
          ghost.style.top = `${ghostBaseTop}px`;
          ghost.style.width = `${startRect.width}px`;
          ghost.style.height = `${startRect.height}px`;
          ghost.style.transform = "translate3d(0, 0, 0)";

          const clone = row.cloneNode(true) as HTMLElement;
          clone.removeAttribute("data-switch-uuid");
          clone.removeAttribute("data-provider-id");
          clone.removeAttribute("draggable");
          clone.classList.remove("wx-drag-pressing", "wx-drag-placeholder", "dragging", "is-low-quota", "wx-drag-peer");
          clone.classList.add("wx-drag-ghost-card");
          clone.querySelectorAll(".wx-chat-sub-ops, .wx-remark-add-btn").forEach((el) => el.remove());

          ghost.appendChild(clone);
          const mountRoot =
            document.querySelector<HTMLElement>(".desktop-shell.wx-desktop") ?? document.body;
          mountRoot.appendChild(ghost);
          ghostEl = ghost;
          ghostCard = clone;

          activeDrag = true;
          clearHoverPrewarmTimer();
          row.classList.add("wx-drag-placeholder");
          document.body.classList.add("wx-body-drag-reordering");
          try {
            listEl.setPointerCapture(pointerId);
          } catch {}

          updateDragPosition(lastClientX, lastClientY);
          if (scrollEl) {
            autoScrollRafId = requestAnimationFrame(stepAutoScroll);
          }
        };

        const finishDragDrop = () => {
          if (settling || cleanedUp) return;
          if (!activeDrag) {
            cleanup(false, true);
            return;
          }
          settling = true;
          stopAnimationFrames();
          detachListeners();
          try {
            if (listEl.hasPointerCapture(pointerId)) listEl.releasePointerCapture(pointerId);
          } catch {}
          suppressNextPostDragClick();

          const finalPeers = Array.from(listEl.querySelectorAll<HTMLElement>(peerSelector));
          const visibleUuids = finalPeers
            .map((el) => el.dataset.switchUuid)
            .filter((u): u is string => Boolean(u));
          const beforeOrder = state.accounts
            .filter((a) => a.providerId === srcPid)
            .map((a) => a.uuid);

          let ordered: string[];
          if (visibleUuids.length === beforeOrder.length) {
            ordered = visibleUuids;
          } else {
            const visibleSet = new Set(visibleUuids);
            let vi = 0;
            ordered = beforeOrder.map((u) => (visibleSet.has(u) && vi < visibleUuids.length ? visibleUuids[vi++] : u));
          }

          const targetPinned = resolveTargetPinned();
          const pinChanged = targetPinned !== srcPinned;
          const visualOrderChanged =
            visibleUuids.length === initialVisibleUuids.length &&
            visibleUuids.some((u, i) => u !== initialVisibleUuids[i]);
          const orderChanged =
            visualOrderChanged &&
            ordered.length === beforeOrder.length &&
            ordered.some((u, i) => u !== beforeOrder[i]);

          if (
            !visualOrderChanged &&
            !pinChanged &&
            row.parentNode === listEl &&
            row.nextSibling !== originalNextSibling
          ) {
            moveRowWithFlip(() => {
              if (originalNextSibling && originalNextSibling.parentNode === listEl) {
                listEl.insertBefore(row, originalNextSibling);
              } else {
                listEl.appendChild(row);
              }
            });
          }

          let dropCommitted = false;
          const commitDropOnce = (fromInterrupt: boolean) => {
            if (dropCommitted) return;
            dropCommitted = true;
            if (pinChanged) {
              const itemId = `acc:${srcPid}:${srcUuid}`;
              if (targetPinned) desktopPinnedIds.add(itemId);
              else desktopPinnedIds.delete(itemId);
              saveStringSetStorage(DESKTOP_PINNED_IDS_KEY, desktopPinnedIds);
            }
            if (orderChanged) {
              deferredFullRenderAfterDrag = false;
              const run = () =>
                callCommand("reorder_accounts", {
                  providerId: srcPid,
                  orderedUuids: ordered,
                });
              if (fromInterrupt) queueMicrotask(() => void run());
              else void run();
            } else if (pinChanged) {
              deferredFullRenderAfterDrag = false;
              if (fromInterrupt) queueMicrotask(() => rerenderPreservingScroll());
              else rerenderPreservingScroll();
            }
          };
          onExternalInterrupt = () => commitDropOnce(true);

          if (ghostEl) {
            const destRect = row.getBoundingClientRect();
            ghostEl.classList.add("is-dropping");
            ghostEl.style.transform = `translate3d(${destRect.left - ghostBaseLeft}px, ${destRect.top - ghostBaseTop}px, 0)`;
          }

          settleTimer = window.setTimeout(() => {
            settleTimer = null;
            onExternalInterrupt = null;
            row.classList.toggle("pinned", targetPinned);
            cleanup(false, !(orderChanged || pinChanged));
            commitDropOnce(false);
          }, 165);
        };

        const onMove = (e: PointerEvent) => {
          if (e.pointerId !== pointerId) return;
          lastClientX = e.clientX;
          lastClientY = e.clientY;
          if (!activeDrag) {
            const dx = e.clientX - startX;
            const dy = e.clientY - startY;
            if (isMouse && Math.abs(dy) >= 6 && Math.abs(dy) >= Math.abs(dx) * 1.25) {
              e.preventDefault();
              startDrag();
              return;
            }
            if (Math.hypot(dx, dy) > jitterLimitPx) {
              cleanup(false, true);
            }
            return;
          }
          if (settling) return;
          if (isMouse && e.buttons === 0) {
            finishDragDrop();
            return;
          }
          e.preventDefault();
          scheduleDragUpdate();
        };

        const onUp = (e: PointerEvent) => {
          if (e.pointerId !== pointerId) return;
          finishDragDrop();
        };

        const onLostPointerCapture = (e: PointerEvent) => {
          if (e.pointerId !== pointerId || settling || cleanedUp) return;
          if (activeDrag) {
            finishDragDrop();
          } else {
            cleanup(false, true);
          }
        };

        const onCancel = (e: PointerEvent) => {
          if (e.pointerId !== pointerId) return;
          if (settling) return;
          if (activeDrag) suppressNextPostDragClick();
          cleanup(true, true);
        };

        const onKey = (e: KeyboardEvent) => {
          if (e.key === "Escape" && !settling) {
            if (activeDrag) suppressNextPostDragClick();
            cleanup(true, true);
          }
        };

        const onBlur = () => {
          if (settling) return;
          if (activeDrag) suppressNextPostDragClick();
          cleanup(true, true);
        };

        activeLongPressDragCleanup?.();
        activeLongPressDragCleanup = forceCleanup;
        // Defer background coalesced renders during BOTH pending press and active drag.
        isAccountDragReordering = true;

        const pressFeedbackTimer = window.setTimeout(() => {
          if (!activeDrag && !cleanedUp) {
            row.classList.add("wx-drag-pressing");
          }
        }, 60);

        const holdTimer = window.setTimeout(() => {
          startDrag();
        }, holdDelayMs);

        window.addEventListener("pointermove", onMove, { passive: false });
        window.addEventListener("pointerup", onUp);
        window.addEventListener("pointercancel", onCancel);
        window.addEventListener("keydown", onKey);
        window.addEventListener("blur", onBlur);
        listEl.addEventListener("lostpointercapture", onLostPointerCapture);
        window.addEventListener("dragstart", preventNativeDragNoise, true);
        document.addEventListener("selectstart", preventNativeDragNoise, true);
        window.addEventListener("contextmenu", preventNativeDragNoise, true);
      });
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-shortcut-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      modal.globalShortcut = btn.dataset.shortcutPreset ?? "";
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-timezone-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if ((modal.kind !== "add" && modal.kind !== "rename") || modal.saving) return;
      modal.timezoneDraft = btn.dataset.timezonePreset ?? "";
      modal.error = undefined;
      render();
    });
  });

  document.querySelector<HTMLInputElement>("#modal-proxy-via-relay-toggle")?.addEventListener("change", (ev) => {
    if (modal.kind !== "add" && modal.kind !== "rename") return;
    modal.proxyViaRelayDraft = (ev.currentTarget as HTMLInputElement).checked;
    modal.proxyTestResult = null;
    modal.error = undefined;
    render();
  });

  document.querySelector("#proxy-rotate-session-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "rename" || currentModal.saving || currentModal.proxyTesting || currentModal.proxyRotating) {
      return;
    }
    currentModal.proxyRotating = true;
    currentModal.proxyTestResult = null;
    currentModal.error = undefined;
    render();
    try {
      const nextState = await invoke<ManagerSnapshot>("rotate_account_proxy_session", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
      });
      snapshot = nextState;
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === currentModal) {
        currentModal.proxyTestResult = {
          ok: true,
          latencyMs: 0,
          statusCode: null,
          targetHost: "",
          usedProxy: true,
          message: t("已为当前账号分配新会话标识，可点击「测速查IP」验证新出口"),
        };
      }
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
      }
    } finally {
      currentModal.proxyRotating = false;
      if (modal === currentModal) {
        render();
      }
    }
  });

  document.querySelector("#proxy-test-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "add" && currentModal.kind !== "rename") return;
    if (currentModal.saving || currentModal.proxyTesting) return;
    const pid =
      currentModal.kind === "add" ? currentModal.providerId : currentModal.account.providerId;
    currentModal.proxyTesting = true;
    currentModal.proxyTestResult = null;
    currentModal.error = undefined;
    render();
    try {
      const res = await invoke<ProxyTestResult>("test_account_proxy", {
        providerId: pid,
        proxyUrl: currentModal.proxyDraft.trim(),
        accountUuid: currentModal.kind === "rename" ? currentModal.account.uuid : null,
        proxyPoolId: currentModal.proxyPoolIdDraft.trim() || null,
        proxyPoolNodeId: currentModal.proxyPoolNodeIdDraft.trim() || null,
        proxyViaRelay: Boolean(currentModal.proxyViaRelayDraft),
      });
      if (modal === currentModal) {
        currentModal.proxyTestResult = res;
      }
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
      }
    } finally {
      currentModal.proxyTesting = false;
      if (modal === currentModal) {
        render();
      }
    }
  });

  document.querySelector("#modal-clear-data-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "rename" || currentModal.saving) return;
    if (!currentModal.confirmClear) {
      currentModal.confirmClear = true;
      render();
      return;
    }
    currentModal.error = undefined;
    currentModal.saving = true;
    render();
    let cleared = false;
    try {
      cleared = await callCommand("clear_account_data", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
      });
    } finally {
      currentModal.saving = false;
      if (modal === currentModal && !cleared) {
        currentModal.confirmClear = false;
        render();
      }
    }
    if (cleared && modal === currentModal) {
      await setModal({ kind: "none" });
    }
  });

  document.querySelector<HTMLInputElement>("#modal-tray-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.minimizeToTray = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector<HTMLInputElement>("#modal-auto-approve-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.autoApprove = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector<HTMLInputElement>("#modal-isolate-proxy-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.isolateSameProxyKeepAlive = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-persistent-keep-alive-checkbox")?.addEventListener("change", async (ev) => {
    const cur = modal;
    if (cur.kind !== "settings" || keepAliveNowBusy) return;
    const checked = (ev.currentTarget as HTMLInputElement).checked;
    cur.persistentKeepAliveEnabled = checked;
    cur.error = undefined;
    keepAliveNowFeedback = "";
    keepAliveNowBusy = true;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("update_app_settings", {
        minimizeToTray: cur.minimizeToTray,
        globalShortcut: cur.globalShortcut.trim(),
        autoApprove: cur.autoApprove,
        isolateSameProxyKeepAlive: cur.isolateSameProxyKeepAlive,
        maxWarmDesktopViews: cur.maxWarmDesktopViews,
        idleReclaimMins: cur.idleReclaimMins,
        silentSyncIntervalMins: cur.silentSyncIntervalMins,
        enableProtocolTransport: cur.enableProtocolTransport,
        uiZoomPercent: cur.uiZoomPercent,
        replyNotificationEnabled: cur.replyNotificationEnabled,
        replySoundEnabled: cur.replySoundEnabled,
        replySoundPreset: cur.replySoundPreset,
        replySoundVolume: cur.replySoundVolume,
        replySoundCustomName: cur.clearReplySoundCustom ? null : cur.replySoundCustomName,
        replySoundCustomDataUrl: cur.clearReplySoundCustom ? null : cur.replySoundCustomDataUrl,
        clearReplySoundCustom: cur.clearReplySoundCustom,
        notifyOnlyWhenBackground: cur.notifyOnlyWhenBackground,
        persistentKeepAliveEnabled: checked,
        maskAccountEmail: settingsMaskAccountEmailDraft,
      });
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (checked) {
        const rep = await invoke<{
          totalAuth: number;
          vaultedCount: number;
          refreshedCount: number;
        }>("run_persistent_keep_alive_now");
        keepAliveNowFeedback = t(
          "已开启全量保活：续期 {0}/{1} 个账号，保险库已加密保护 {2} 个账号",
          rep.refreshedCount,
          rep.totalAuth,
          rep.vaultedCount
        );
      } else {
        keepAliveNowFeedback = "";
      }
    } catch (err) {
      if (modal === cur) {
        cur.persistentKeepAliveEnabled = !checked;
        cur.error = String(err);
      }
    } finally {
      keepAliveNowBusy = false;
      if (modal === cur) {
        render();
      }
    }
  });
  document.querySelector<HTMLInputElement>("#modal-protocol-transport-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.enableProtocolTransport = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-reply-notification-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.replyNotificationEnabled = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-reply-sound-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.replySoundEnabled = (ev.currentTarget as HTMLInputElement).checked;
      if (modal.replySoundEnabled) ensureNotifyAudioContext();
    }
  });
  document.querySelector<HTMLInputElement>("#modal-reply-sound-volume")?.addEventListener("input", (ev) => {
    if (modal.kind !== "settings") return;
    const val = Math.max(10, Math.min(100, Number((ev.currentTarget as HTMLInputElement).value) || 85));
    modal.replySoundVolume = val;
    const pctEl = document.querySelector("#modal-reply-sound-volume-pct");
    if (pctEl) pctEl.textContent = `${val}%`;
  });
  document.querySelectorAll<HTMLButtonElement>("[data-reply-sound-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const presetId = resolveReplySoundPreset(btn.dataset.replySoundPreset).id;
      modal.replySoundPreset = presetId;
      modal.replySoundCustomName = null;
      modal.replySoundCustomDataUrl = null;
      modal.clearReplySoundCustom = true;
      modal.replySoundEnabled = true;
      modal.error = undefined;
      ensureNotifyAudioContext();
      render();
      playReplyNotificationSound(true, {
        volume: modal.replySoundVolume,
        preset: presetId,
        customDataUrl: null,
      });
    });
  });
  document.querySelector("#modal-preview-sound-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings") return;
    ensureNotifyAudioContext();
    playReplyNotificationSound(true, {
      volume: modal.replySoundVolume,
      preset: modal.replySoundPreset,
      customName: modal.replySoundCustomName,
      customDataUrl: modal.replySoundCustomDataUrl,
      clearCustom: modal.clearReplySoundCustom,
    });
  });
  document.querySelector("#modal-pick-sound-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving) return;
    document.querySelector<HTMLInputElement>("#modal-reply-sound-file")?.click();
  });
  document.querySelector<HTMLInputElement>("#modal-reply-sound-file")?.addEventListener("change", (ev) => {
    const input = ev.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    const currentModal = modal;
    if (!file || currentModal.kind !== "settings") return;
    const isAudioMime = file.type.toLowerCase().startsWith("audio/");
    const hasAudioExt = /\.(mp3|wav|ogg|m4a|aac|flac|webm|opus)$/i.test(file.name);
    if (!isAudioMime && !hasAudioExt) {
      currentModal.error = t("请选择 MP3 / WAV / OGG / M4A 等常见音频文件");
      render();
      return;
    }
    if (file.size > 2 * 1024 * 1024) {
      currentModal.error = t("自定义通知音文件过大，请选择 2MB 以内的音频");
      render();
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (modal !== currentModal) return;
      const result = typeof reader.result === "string" ? reader.result : "";
      const b64Idx = result.indexOf(",");
      if (!result.startsWith("data:") || b64Idx === -1) {
        currentModal.error = t("读取音频文件失败，请重试");
        render();
        return;
      }
      let normalized = result;
      if (!result.startsWith("data:audio/")) {
        const ext = file.name.split(".").pop()?.toLowerCase();
        const mime =
          ext === "wav"
            ? "audio/wav"
            : ext === "ogg" || ext === "opus"
              ? "audio/ogg"
              : ext === "m4a"
                ? "audio/mp4"
                : ext === "flac"
                  ? "audio/flac"
                  : ext === "webm"
                    ? "audio/webm"
                    : "audio/mpeg";
        normalized = `data:${mime};base64,${result.slice(b64Idx + 1)}`;
      }
      currentModal.error = undefined;
      currentModal.replySoundCustomName = file.name;
      currentModal.replySoundCustomDataUrl = normalized;
      currentModal.clearReplySoundCustom = false;
      currentModal.replySoundEnabled = true;
      render();
      playReplyNotificationSound(true, {
        volume: currentModal.replySoundVolume,
        customDataUrl: normalized,
      });
    };
    reader.onerror = () => {
      if (modal !== currentModal) return;
      currentModal.error = t("读取音频文件失败，请重试");
      render();
    };
    reader.readAsDataURL(file);
  });
  document.querySelector("#modal-clear-sound-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving) return;
    modal.replySoundCustomName = null;
    modal.replySoundCustomDataUrl = null;
    modal.clearReplySoundCustom = true;
    modal.error = undefined;
    render();
  });
  document.querySelector<HTMLInputElement>("#modal-notify-background-only-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.notifyOnlyWhenBackground = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector("#modal-test-notify-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving) return;
    currentModal.error = undefined;
    if (currentModal.replySoundEnabled) {
      ensureNotifyAudioContext();
      playReplyNotificationSound(true, {
        volume: currentModal.replySoundVolume,
        preset: currentModal.replySoundPreset,
        customName: currentModal.replySoundCustomName,
        customDataUrl: currentModal.replySoundCustomDataUrl,
        clearCustom: currentModal.clearReplySoundCustom,
      });
    }
    try {
      await invoke("test_reply_notification", {
        enablePopup: currentModal.replyNotificationEnabled,
        enableSound: false,
      });
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
        render();
      }
    }
  });
  document.querySelectorAll<HTMLElement>("[data-open-builtin-browser]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (builtinBrowserOpen) {
        closeBuiltinBrowserWorkspace(true);
      } else {
        void openBuiltinBrowserWorkspace();
      }
    });
  });
  document.querySelector("#bb-close-btn")?.addEventListener("click", () => {
    closeBuiltinBrowserWorkspace(true);
  });
  bindMuseBrowserShare(state);
  if (builtinBrowserOpen) {
    pageTranslation.sync(builtinBrowserTabs, builtinBrowserActiveTabId);
    patchTranslationButton();
  }
  document.querySelector("#bb-translate-btn")?.addEventListener("click", () => {
    const tab = builtinBrowserTabs.find(t => t.id === builtinBrowserActiveTabId);
    if (!tab || !builtinBrowserActiveTabReady || !/^https?:\/\//i.test(tab.url)) {
      showInlineNotice(t("请等待网页加载完成"));
      return;
    }
    pageTranslation.toggle(tab);
  });
  document.querySelector("#bb-status-dismiss-btn")?.addEventListener("click", dismissBuiltinBrowserStatusAction);
  document.querySelector("#bb-back-btn")?.addEventListener("click", () => {
    void invoke("builtin_browser_control", { action: "back" }).catch((err) => {
      builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
      builtinBrowserStatusError = true;
      syncBuiltinBrowserStatusUi();
    });
  });
  document.querySelector("#bb-forward-btn")?.addEventListener("click", () => {
    void invoke("builtin_browser_control", { action: "forward" }).catch((err) => {
      builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
      builtinBrowserStatusError = true;
      syncBuiltinBrowserStatusUi();
    });
  });
  document.querySelector("#bb-reload-btn")?.addEventListener("click", () => {
    if (!builtinBrowserActiveTabReady && builtinBrowserActiveTabId) {
      switchBuiltinBrowserTabAction(builtinBrowserActiveTabId);
      return;
    }
    void invoke("builtin_browser_control", { action: "reload" }).catch((err) => {
      builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
      builtinBrowserStatusError = true;
      syncBuiltinBrowserStatusUi();
    });
  });
  document.querySelector("#bb-proxy-fix-btn")?.addEventListener("click", () => {
    void setModal({ kind: "bb-proxy", saving: false });
  });
  document.querySelectorAll<HTMLElement>("[data-bb-rec-retry]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const recId = btn.dataset.bbRecRetry;
      if (!recId) return;
      void invoke<BuiltinBrowserState>("builtin_browser_tabs_action", {
        action: "retry_recoverable",
        tabId: recId,
        url: null,
      })
        .then((st) => {
          applyBuiltinBrowserState(st, true);
          syncBuiltinBrowserLayoutToBackend(true);
        })
        .catch((err) => {
          builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
          builtinBrowserStatusError = true;
          syncBuiltinBrowserStatusUi();
        });
    });
  });
  document.querySelectorAll<HTMLElement>("[data-bb-rec-dismiss]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const recId = btn.dataset.bbRecDismiss;
      if (!recId) return;
      void invoke<BuiltinBrowserState>("builtin_browser_tabs_action", {
        action: "dismiss_recoverable",
        tabId: recId,
        url: null,
      })
        .then((st) => {
          applyBuiltinBrowserState(st, true);
        })
        .catch((err) => {
          builtinBrowserStatusText = redactProxyCredentialsInText(String(err));
          builtinBrowserStatusError = true;
          syncBuiltinBrowserStatusUi();
        });
    });
  });
  document.querySelector<HTMLInputElement>("#bb-url-input")?.addEventListener("input", (ev) => {
    builtinBrowserUrlInput = (ev.currentTarget as HTMLInputElement).value;
  });
  const navigateBuiltinBrowserInput = () => {
    const target = builtinBrowserUrlInput.trim();
    if (!target) return;
    void invoke<BuiltinBrowserState>("builtin_browser_navigate", { url: target })
      .then((st) => {
        if (st?.url) {
          builtinBrowserUrlInput = st.url;
        }
      })
      .catch((err) => {
        builtinBrowserStatusText = String(err);
        builtinBrowserStatusError = true;
        render();
        syncBuiltinBrowserLayoutToBackend(true);
      });
  };
  document.querySelector("#bb-go-btn")?.addEventListener("click", navigateBuiltinBrowserInput);
  document.querySelector<HTMLInputElement>("#bb-url-input")?.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter") {
      ev.preventDefault();
      navigateBuiltinBrowserInput();
    }
  });
  document.querySelector("#bb-pause-btn")?.addEventListener("click", togglePauseBuiltinBrowserTaskAction);
  document.querySelector("#bb-stop-btn")?.addEventListener("click", stopBuiltinBrowserTaskAction);

  const resizer = document.querySelector<HTMLElement>("#bb-split-resizer");
  if (resizer) {
    resizer.addEventListener("pointerdown", (ev) => {
      if (ev.button !== 0) return;
      ev.preventDefault();
      const splitContainer = resizer.closest<HTMLElement>(".wx-stage-split");
      const bbPane = splitContainer?.querySelector<HTMLElement>(".bb-browser-pane");
      if (!splitContainer || !bbPane) return;
      builtinBrowserDragging = true;
      resizer.classList.add("dragging");
      try {
        resizer.setPointerCapture(ev.pointerId);
      } catch {
      }
      const shield = document.createElement("div");
      shield.className = "bb-drag-shield";
      document.body.appendChild(shield);

      const updateRatio = (clientX: number) => {
        const splitRect = splitContainer.getBoundingClientRect();
        if (splitRect.width < 300) return;
        const rawPct = ((splitRect.right - clientX) / splitRect.width) * 100;
        const clamped = Math.min(70, Math.max(30, Math.round(rawPct * 10) / 10));
        builtinBrowserWidthPct = clamped;
        bbPane.style.flex = `0 0 ${clamped}%`;
        bbPane.style.width = `${clamped}%`;
      };

      let moveFrame: number | null = null;
      let latestX = ev.clientX;
      const onMove = (moveEv: PointerEvent) => {
        latestX = moveEv.clientX;
        if (moveFrame !== null) return;
        moveFrame = requestAnimationFrame(() => {
          moveFrame = null;
          updateRatio(latestX);
          syncBuiltinBrowserLayoutToBackend(true);
        });
      };
      const finishDrag = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", finishDrag);
        window.removeEventListener("pointercancel", finishDrag);
        if (moveFrame !== null) {
          cancelAnimationFrame(moveFrame);
          updateRatio(latestX);
        }
        builtinBrowserDragging = false;
        resizer.classList.remove("dragging");
        shield.remove();
        try {
          localStorage.setItem(BB_WIDTH_STORAGE_KEY, String(builtinBrowserWidthPct));
        } catch {
        }
        syncBuiltinBrowserLayoutToBackend(true);
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", finishDrag);
      window.addEventListener("pointercancel", finishDrag);
    });
    resizer.addEventListener("dblclick", () => {
      builtinBrowserWidthPct = 50;
      try {
        localStorage.setItem(BB_WIDTH_STORAGE_KEY, "50");
      } catch {
      }
      const bbPane = document.querySelector<HTMLElement>(".bb-browser-pane");
      if (bbPane) {
        bbPane.style.flex = "0 0 50%";
        bbPane.style.width = "50%";
      }
      syncBuiltinBrowserLayoutToBackend(true);
    });
  }

  document.querySelectorAll<HTMLElement>("[data-bb-tab-close]").forEach((closeBtn) => {
    closeBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const tid = closeBtn.dataset.bbTabClose;
      if (tid) closeBuiltinBrowserTabAction(tid);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-bb-tab-switch]").forEach((tabBtn) => {
    tabBtn.addEventListener("click", () => {
      const tid = tabBtn.dataset.bbTabSwitch;
      if (tid) switchBuiltinBrowserTabAction(tid);
    });
  });

  document.querySelector("#bb-tab-new-btn")?.addEventListener("click", openNewBuiltinBrowserTabAction);

  document.querySelector("#bb-bookmark-btn")?.addEventListener("click", () => {
    void invoke<ManagerSnapshot>("builtin_browser_toggle_bookmark", {
      url: builtinBrowserUrlInput,
      title: builtinBrowserTitle || null,
    })
      .then((snap) => {
        snapshot = snap;
        render();
      })
      .catch((err) => {
        showInlineNotice(String(err));
      });
  });

  document.querySelector("#bb-summarize-btn")?.addEventListener("click", () => {
    void triggerBuiltinBrowserPrompt(t("请直接阅读当前右侧网页正文，用清晰结构化要点为我总结核心内容"));
  });

  document.querySelector("#bb-save-note-btn")?.addEventListener("click", () => {
    void invoke<ManagerSnapshot>("builtin_browser_quick_action", {
      action: "save_note",
      groupId: null,
      selectionText: null,
    })
      .then((snap) => {
        snapshot = snap;
        builtinBrowserStatusText = t("✓ 已将当前网页正文保存到笔记本");
        builtinBrowserStatusError = false;
        syncBuiltinBrowserStatusUi();
      })
      .catch((err) => {
        showInlineNotice(String(err));
      });
  });

  document.querySelector("#bb-handoff-mobile-btn")?.addEventListener("click", () => {
    void invoke<ManagerSnapshot>("builtin_browser_quick_action", {
      action: "handoff_mobile",
      groupId: null,
      selectionText: null,
    })
      .then((snap) => {
        snapshot = snap;
        builtinBrowserStatusText = t("✓ 已发送到手机继续阅读（置顶跨端接力笔记）");
        builtinBrowserStatusError = false;
        showInlineNotice(t("已发送到手机（跨端接力笔记已置顶同步）"));
        syncBuiltinBrowserStatusUi();
      })
      .catch((err) => {
        showInlineNotice(String(err));
      });
  });

  document.querySelector("#bb-share-group-btn")?.addEventListener("click", () => {
    void setModal({ kind: "bb-share-group", saving: false });
  });

  document.querySelector("#bb-monitor-btn")?.addEventListener("click", () => {
    const cleanTitle = (builtinBrowserTitle || builtinBrowserUrlInput || t("网页巡检")).trim().slice(0, 50);
    void setModal({
      kind: "bb-monitor",
      title: t("巡检：{0}", cleanTitle),
      url: builtinBrowserUrlInput,
      everyMins: 30,
      notifyIm: false,
      monitorCondition: "",
      saving: false,
    });
  });

  document.querySelector("#bb-proxy-btn")?.addEventListener("click", () => {
    void setModal({ kind: "bb-proxy", saving: false });
  });

  bindImChannelEvents();

  document.querySelector<HTMLInputElement>("#modal-proto-capture-checkbox")?.addEventListener("change", async (ev) => {
    const enabled = (ev.currentTarget as HTMLInputElement).checked;
    await callCommand("set_protocol_capture_enabled", { enabled });
  });
  document.querySelector("#modal-export-proto-capture-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "settings" || modal.saving) return;
    modal.saving = true;
    modal.error = undefined;
    render();
    try {
      const res = await invoke<{
        filename: string;
        savedPath: string | null;
        appDataPath: string;
        entryCount: number;
        scriptHintCount: number;
      }>("export_protocol_capture");
      if (snapshot) {
        snapshot.notice = t("已导出抓包（{0} 条请求/帧，{1} 条脚本线索）：{2}", res.entryCount, res.scriptHintCount, res.savedPath || res.appDataPath);
      }
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal.kind === "settings") {
        modal.error = String(err);
      }
    } finally {
      if (modal.kind === "settings") {
        modal.saving = false;
        render();
      }
    }
  });

  const syncNumericPresetChips = (attrName: string, activeVal: number) => {
    document.querySelectorAll<HTMLElement>(`[${attrName}]`).forEach((btn) => {
      const raw = btn.getAttribute(attrName);
      const parsed = raw !== null ? Number.parseInt(raw, 10) : NaN;
      btn.classList.toggle("active", Number.isFinite(parsed) && parsed === activeVal);
    });
  };

  document.querySelector<HTMLInputElement>("#modal-max-warm-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.maxWarmDesktopViews = Number.isFinite(parsed)
        ? Math.min(24, Math.max(1, parsed))
        : 4;
      syncNumericPresetChips("data-max-warm-preset", modal.maxWarmDesktopViews);
    }
  });

  document.querySelectorAll<HTMLElement>("[data-max-warm-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.maxWarmPreset ?? "4", 10);
      modal.maxWarmDesktopViews = Number.isFinite(parsed)
        ? Math.min(24, Math.max(1, parsed))
        : 4;
      const input = document.querySelector<HTMLInputElement>("#modal-max-warm-input");
      if (input) input.value = String(modal.maxWarmDesktopViews);
      syncNumericPresetChips("data-max-warm-preset", modal.maxWarmDesktopViews);
    });
  });

  document.querySelector<HTMLInputElement>("#modal-idle-reclaim-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.idleReclaimMins = Number.isFinite(parsed)
        ? Math.min(180, Math.max(0, parsed))
        : 10;
      syncNumericPresetChips("data-idle-reclaim-preset", modal.idleReclaimMins);
    }
  });

  document.querySelectorAll<HTMLElement>("[data-idle-reclaim-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.idleReclaimPreset ?? "10", 10);
      modal.idleReclaimMins = Number.isFinite(parsed)
        ? Math.min(180, Math.max(0, parsed))
        : 10;
      const input = document.querySelector<HTMLInputElement>("#modal-idle-reclaim-input");
      if (input) input.value = String(modal.idleReclaimMins);
      syncNumericPresetChips("data-idle-reclaim-preset", modal.idleReclaimMins);
    });
  });

  document.querySelector("#modal-batch-lightweight-on-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving) return;
    currentModal.saving = true;
    render();
    try {
      await callCommand("batch_set_lightweight_chat", { enabled: true });
    } finally {
      if (modal === currentModal) {
        currentModal.saving = false;
        render();
      }
    }
  });

  document.querySelector("#modal-batch-lightweight-off-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving) return;
    currentModal.saving = true;
    render();
    try {
      await callCommand("batch_set_lightweight_chat", { enabled: false });
    } finally {
      if (modal === currentModal) {
        currentModal.saving = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#modal-low-quota-threshold-input")?.addEventListener("input", (ev) => {
    if (modal.kind !== "settings") return;
    const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
    modal.lowQuotaAlertThresholdPct = Number.isFinite(parsed) ? Math.min(95, Math.max(0, parsed)) : 10;
    syncNumericPresetChips("data-low-quota-preset", modal.lowQuotaAlertThresholdPct);
  });

  document.querySelectorAll<HTMLElement>("[data-low-quota-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.lowQuotaPreset ?? "10", 10);
      modal.lowQuotaAlertThresholdPct = Number.isFinite(parsed) ? Math.min(95, Math.max(0, parsed)) : 10;
      const input = document.querySelector<HTMLInputElement>("#modal-low-quota-threshold-input");
      if (input) input.value = String(modal.lowQuotaAlertThresholdPct);
      syncNumericPresetChips("data-low-quota-preset", modal.lowQuotaAlertThresholdPct);
    });
  });

  document.querySelector<HTMLInputElement>("#modal-auto-failover-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.autoFailoverEnabled = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector<HTMLInputElement>("#modal-sync-interval-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.silentSyncIntervalMins = Number.isFinite(parsed)
        ? Math.min(120, Math.max(0, parsed))
        : 0;
      syncNumericPresetChips("data-sync-interval-preset", modal.silentSyncIntervalMins);
    }
  });

  document.querySelectorAll<HTMLElement>("[data-sync-interval-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.syncIntervalPreset ?? "15", 10);
      modal.silentSyncIntervalMins = Number.isFinite(parsed)
        ? Math.min(120, Math.max(0, parsed))
        : 15;
      const input = document.querySelector<HTMLInputElement>("#modal-sync-interval-input");
      if (input) input.value = String(modal.silentSyncIntervalMins);
      syncNumericPresetChips("data-sync-interval-preset", modal.silentSyncIntervalMins);
    });
  });

  document.querySelector<HTMLTextAreaElement>("#modal-cookie-import-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "add" || modal.kind === "rename") {
      modal.cookieDraft = (ev.currentTarget as HTMLTextAreaElement).value;
      if (modal.error) {
        modal.error = undefined;
        document.querySelector("#modal-error-box")?.remove();
      }
    }
  });

  document.querySelector("#modal-import-cookie-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "rename" || currentModal.saving || currentModal.cookieImporting) return;
    const raw = (currentModal.cookieDraft ?? "").trim();
    if (!raw) {
      currentModal.error = t("请先粘贴要导入的 Cookie 内容");
      render();
      return;
    }
    currentModal.error = undefined;
    currentModal.saving = true;
    currentModal.cookieImporting = true;
    render();
    let imported = false;
    try {
      imported = await callCommand("import_account_cookies", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
        rawCookies: raw,
      });
    } finally {
      currentModal.saving = false;
      currentModal.cookieImporting = false;
      if (modal === currentModal && !imported) {
        render();
      }
    }
    if (imported && modal === currentModal) {
      await setModal({ kind: "none" });
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-group-preset-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group" || modal.saving) return;
      const pid = btn.dataset.groupPresetId;
      const preset = GROUP_WORKFLOW_PRESETS.find((p) => p.id === pid);
      if (!preset) return;
      if (modal.presetId === preset.id) {
        modal.presetId = undefined;
      } else {
        const curName = modal.nameDraft.trim();
        const isDefaultOrPresetName =
          !curName ||
          /^群聊\s*\d+$/.test(curName) ||
          GROUP_WORKFLOW_PRESETS.some((p) => t(p.name) === curName || p.name === curName);
        modal.presetId = preset.id;
        if (isDefaultOrPresetName) {
          modal.nameDraft = t(preset.name);
        }
      }
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-toggle-group-member]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group" || modal.saving) return;
      const pid = btn.dataset.memberProvider;
      const uuid = btn.dataset.memberUuid;
      if (!pid || !uuid) return;
      const idx = modal.selectedMembers.findIndex(
        (m) => m.providerId === pid && m.uuid === uuid
      );
      let nowChecked = false;
      if (idx >= 0) {
        modal.selectedMembers.splice(idx, 1);
        nowChecked = false;
      } else {
        if (modal.selectedMembers.length >= 30) {
          modal.error = t("单个群聊最多支持 30 个成员");
          rerenderPreservingScroll();
          return;
        }
        modal.selectedMembers.push({ providerId: pid, uuid });
        nowChecked = true;
      }
      modal.error = undefined;
      btn.classList.toggle("selected", nowChecked);
      const checkBoxEl = btn.querySelector<HTMLElement>(".group-check-box");
      if (checkBoxEl) {
        checkBoxEl.textContent = nowChecked ? "✓" : "";
      }
      const subCheckEl = btn.querySelector<HTMLElement>(".cue-subrole-check");
      if (subCheckEl) {
        subCheckEl.textContent = nowChecked ? "✓" : "+";
      }
      const hintEl = document.querySelector<HTMLElement>("#modal-group-hint");
      if (hintEl) {
        const extCount = (state.externalAgents ?? []).length;
        const eligibleCount =
          state.accounts.filter((a) => isAccountGroupEligible(state, a)).length + extCount;
        const ineligibleCount = state.accounts.length + extCount - eligibleCount;
        hintEl.textContent = formatGroupPickerHint(
          eligibleCount,
          ineligibleCount,
          modal.selectedMembers.length,
          true
        );
      }
      const confirmBtn = document.querySelector<HTMLButtonElement>("#modal-confirm-btn");
      if (confirmBtn) {
        confirmBtn.disabled = modal.selectedMembers.length === 0;
      }
      document.querySelector("#modal-error-box")?.remove();
    });
  });

  const commitKnowledgeSkillDraft = (
    kModal: Extract<ModalMode, { kind: "group-knowledge" }>
  ): boolean => {
    const name = kModal.skillNameDraft.trim();
    const desc = kModal.skillDescDraft.trim();
    const content = kModal.skillContentDraft.trim();
    if (!name || !content) {
      kModal.error = !name ? t("请填写技能名称") : t("请填写技能指令内容");
      return false;
    }
    if (kModal.editingSkillId) {
      const idx = kModal.skillsDraft.findIndex((s) => s.id === kModal.editingSkillId);
      if (idx >= 0) {
        kModal.skillsDraft[idx] = {
          ...kModal.skillsDraft[idx],
          name,
          description: desc,
          content,
        };
      }
    } else {
      if (kModal.skillsDraft.length >= 30) {
        kModal.error = t("单个群聊最多支持 30 个共享技能");
        return false;
      }
      kModal.skillsDraft.push({
        id: `skill_${Date.now()}_${kModal.skillsDraft.length}`,
        name,
        description: desc,
        content,
        enabled: true,
      });
    }
    kModal.skillNameDraft = "";
    kModal.skillDescDraft = "";
    kModal.skillContentDraft = "";
    kModal.editingSkillId = null;
    kModal.error = undefined;
    return true;
  };

  document.querySelectorAll<HTMLButtonElement>("[data-knowledge-tab]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const nextTab = btn.dataset.knowledgeTab as
        | "context"
        | "skills"
        | "roles"
        | "adapters"
        | undefined;
      if (nextTab && modal.tab !== nextTab) {
        modal.tab = nextTab;
        modal.error = undefined;
        render();
        if (nextTab === "adapters" && !modal.adaptersLoaded) {
          const currentModal = modal;
          try {
            const snap = await invoke<SiteAdaptersSnapshot>("get_site_adapters");
            if (modal === currentModal) {
              currentModal.adaptersSnap = snap;
              currentModal.adaptersJsonDraft = snap.overrideJson ?? "";
              currentModal.adaptersLoaded = true;
              render();
            }
          } catch (err) {
            if (modal === currentModal) {
              currentModal.error = String(err);
              currentModal.adaptersLoaded = true;
              render();
            }
          }
        }
      }
    });
  });

  const contextInputEl = document.querySelector<HTMLTextAreaElement>("#modal-group-context-input");
  contextInputEl?.addEventListener("input", () => {
    if (modal.kind !== "group-knowledge") return;
    modal.contextDraft = contextInputEl.value;
    const countEl = document.querySelector<HTMLElement>("#modal-group-context-count");
    if (countEl) {
      countEl.textContent = String(contextInputEl.value.length);
    }
    if (modal.error) {
      modal.error = undefined;
      document.querySelector("#modal-error-box")?.remove();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-add-skill-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const idx = Number(btn.dataset.addSkillPreset ?? "-1");
      const preset = GROUP_SKILL_PRESETS[idx];
      if (!preset) return;
      if (modal.skillsDraft.some((s) => s.name === preset.name)) return;
      if (modal.skillsDraft.length >= 30) {
        modal.error = t("单个群聊最多支持 30 个共享技能");
        render();
        return;
      }
      modal.skillsDraft.push({
        id: `skill_${Date.now()}_${idx}`,
        name: preset.name,
        description: preset.description,
        content: preset.content,
        enabled: true,
      });
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLInputElement>("[data-toggle-skill-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const sid = cb.dataset.toggleSkillId;
      const target = modal.skillsDraft.find((s) => s.id === sid);
      if (target) {
        target.enabled = cb.checked;
        modal.error = undefined;
        render();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-edit-skill-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const sid = btn.dataset.editSkillId;
      const target = modal.skillsDraft.find((s) => s.id === sid);
      if (!target) return;
      modal.editingSkillId = target.id;
      modal.skillNameDraft = target.name;
      modal.skillDescDraft = target.description;
      modal.skillContentDraft = target.content;
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-delete-skill-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const sid = btn.dataset.deleteSkillId;
      modal.skillsDraft = modal.skillsDraft.filter((s) => s.id !== sid);
      if (modal.editingSkillId === sid) {
        modal.editingSkillId = null;
        modal.skillNameDraft = "";
        modal.skillDescDraft = "";
        modal.skillContentDraft = "";
      }
      modal.error = undefined;
      render();
    });
  });

  document
    .querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(
      "#modal-skill-name-input, #modal-skill-desc-input, #modal-skill-content-input"
    )
    .forEach((el) => {
      el.addEventListener("input", () => {
        if (modal.kind !== "group-knowledge") return;
        if (el.id === "modal-skill-name-input") modal.skillNameDraft = el.value;
        else if (el.id === "modal-skill-desc-input") modal.skillDescDraft = el.value;
        else modal.skillContentDraft = el.value;
        if (modal.error) {
          modal.error = undefined;
          document.querySelector("#modal-error-box")?.remove();
        }
      });
    });

  document.querySelector("#modal-skill-save-btn")?.addEventListener("click", () => {
    if (modal.kind !== "group-knowledge" || modal.saving) return;
    commitKnowledgeSkillDraft(modal);
    render();
  });

  document.querySelector("#modal-skill-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "group-knowledge" || modal.saving) return;
    modal.editingSkillId = null;
    modal.skillNameDraft = "";
    modal.skillDescDraft = "";
    modal.skillContentDraft = "";
    modal.error = undefined;
    render();
  });

  document.querySelectorAll<HTMLInputElement>("[data-role-provider]").forEach((input) => {
    input.addEventListener("input", () => {
      if (modal.kind !== "group-knowledge") return;
      const pid = input.dataset.roleProvider;
      const uuid = input.dataset.roleUuid;
      if (!pid || !uuid) return;
      const key: AccountKey = { providerId: pid, uuid };
      const existing = modal.rolesDraft.find((r) => sameAccountKey(r.member, key));
      if (existing) {
        existing.role = input.value;
      } else {
        modal.rolesDraft.push({ member: key, role: input.value, cueAgentUid: null });
      }
      if (modal.error) {
        modal.error = undefined;
        document.querySelector("#modal-error-box")?.remove();
      }
    });
  });

  document.querySelectorAll<HTMLSelectElement>("[data-role-cue-agent-provider]").forEach((sel) => {
    sel.addEventListener("change", () => {
      if (modal.kind !== "group-knowledge") return;
      const pid = sel.dataset.roleCueAgentProvider;
      const uuid = sel.dataset.roleCueAgentUuid;
      if (!pid || !uuid) return;
      const key: AccountKey = { providerId: pid, uuid };
      const nextUid = sel.value.trim() || null;
      const existing = modal.rolesDraft.find((r) => sameAccountKey(r.member, key));
      if (existing) {
        existing.cueAgentUid = nextUid;
      } else {
        modal.rolesDraft.push({ member: key, role: "", cueAgentUid: nextUid });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-reset-thread-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const providerId = btn.dataset.resetThreadProvider;
      const uuid = btn.dataset.resetThreadUuid;
      if (!providerId || !uuid) return;
      const currentModal = modal;
      currentModal.saving = true;
      currentModal.error = undefined;
      render();
      try {
        await callCommand("reset_group_thread_binding", {
          groupId: currentModal.group.id,
          member: { providerId, uuid },
        });
      } finally {
        currentModal.saving = false;
        render();
      }
    });
  });

  const adaptersJsonEl = document.querySelector<HTMLTextAreaElement>("#modal-adapters-json-input");
  adaptersJsonEl?.addEventListener("input", () => {
    if (modal.kind !== "group-knowledge") return;
    modal.adaptersJsonDraft = adaptersJsonEl.value;
    if (modal.error) {
      modal.error = undefined;
      document.querySelector("#modal-error-box")?.remove();
    }
  });

  document.querySelector("#modal-adapters-reset-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "group-knowledge" || modal.saving) return;
    const currentModal = modal;
    currentModal.saving = true;
    currentModal.error = undefined;
    render();
    try {
      const snap = await invoke<SiteAdaptersSnapshot>("reset_site_adapter_overrides");
      if (modal === currentModal) {
        currentModal.adaptersSnap = snap;
        currentModal.adaptersJsonDraft = snap.overrideJson ?? "";
      }
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
      }
    } finally {
      currentModal.saving = false;
      render();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-ext-kind]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const nextKind = btn.dataset.extKind as ExternalAgentKind | undefined;
      if (nextKind && modal.formKind !== nextKind) {
        modal.formKind = nextKind;
        modal.error = undefined;
        render();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-ext-preset-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const idx = Number(btn.dataset.extPresetIdx ?? "-1");
      const preset = EXTERNAL_AGENT_PRESETS[idx];
      if (!preset) return;
      modal.formKind = preset.kind;
      modal.nameDraft = preset.name;
      modal.baseUrlDraft = preset.baseUrl ?? "";
      modal.modelDraft = preset.model ?? "";
      modal.commandDraft = preset.command ?? "";
      modal.argsDraft = preset.args ?? "";
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-ext-direct-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const eid = btn.dataset.extDirectId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (!ext) return;
      if (isMobilePlatform(state.platform) && ext.kind === "local_cli") {
        modal.error = t("移动端暂不支持运行或编辑本地 CLI 智能体，请在桌面端使用");
        render();
        return;
      }
      const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
      cueStageError = "";
      viewMode = "provider";
      await setModal({ kind: "none" });
      const ok = await callCommand("switch_account", { providerId: pid, uuid: ext.id }, null);
      if (ok && isMobilePlatform(state.platform)) {
        await setModal({ kind: "cue-auth", providerId: pid, uuid: ext.id });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-edit-ext-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const eid = btn.dataset.editExtId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (!ext) return;
      if (isMobilePlatform(state.platform) && ext.kind === "local_cli") {
        modal.error = t("移动端暂不支持运行或编辑本地 CLI 智能体，请在桌面端使用");
        render();
        return;
      }
      modal.editingId = ext.id;
      modal.formKind = ext.kind;
      modal.nameDraft = ext.name;
      modal.baseUrlDraft = ext.baseUrl;
      modal.apiKeyDraft = ext.apiKey;
      modal.modelDraft = ext.model;
      modal.commandDraft = ext.command;
      modal.argsDraft = ext.args.join(" ");
      modal.workdirDraft = ext.workdir ?? "";
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-delete-ext-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const eid = btn.dataset.deleteExtId;
      if (!eid) return;
      const currentModal = modal;
      currentModal.saving = true;
      currentModal.error = undefined;
      render();
      try {
        const deleted = await callCommand("delete_external_agent", { id: eid });
        if (deleted && modal === currentModal && currentModal.editingId === eid) {
          currentModal.editingId = null;
          currentModal.nameDraft = "";
          currentModal.baseUrlDraft = "";
          currentModal.apiKeyDraft = "";
          currentModal.modelDraft = "";
          currentModal.commandDraft = "";
          currentModal.argsDraft = "";
          currentModal.workdirDraft = "";
        }
      } finally {
        currentModal.saving = false;
        render();
      }
    });
  });

  document.querySelector("#ext-agent-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "external-agents" || modal.saving) return;
    modal.editingId = null;
    modal.nameDraft = "";
    modal.baseUrlDraft = "";
    modal.apiKeyDraft = "";
    modal.modelDraft = "";
    modal.commandDraft = "";
    modal.argsDraft = "";
    modal.workdirDraft = "";
    modal.error = undefined;
    render();
  });

  document
    .querySelector<HTMLInputElement>("#modal-lightweight-toggle")
    ?.addEventListener("change", (ev) => {
      if (modal.kind !== "rename") return;
      modal.lightweightChat = (ev.target as HTMLInputElement).checked;
    });

  document
    .querySelector<HTMLInputElement>("#modal-keep-ready-toggle")
    ?.addEventListener("change", (ev) => {
      if (modal.kind !== "rename") return;
      modal.keepReady = (ev.target as HTMLInputElement).checked;
      if (modal.error) {
        modal.error = undefined;
        document.querySelector("#modal-error-box")?.remove();
      }
    });

  document
    .querySelectorAll<HTMLInputElement>(
      "#ext-agent-name-input, #ext-agent-url-input, #ext-agent-key-input, #ext-agent-model-input, #ext-agent-cmd-input, #ext-agent-args-input, #ext-agent-workdir-input"
    )
    .forEach((input) => {
      input.addEventListener("input", () => {
        if (modal.kind !== "external-agents") return;
        if (input.id === "ext-agent-name-input") modal.nameDraft = input.value;
        else if (input.id === "ext-agent-url-input") modal.baseUrlDraft = input.value;
        else if (input.id === "ext-agent-key-input") modal.apiKeyDraft = input.value;
        else if (input.id === "ext-agent-model-input") modal.modelDraft = input.value;
        else if (input.id === "ext-agent-cmd-input") modal.commandDraft = input.value;
        else if (input.id === "ext-agent-args-input") modal.argsDraft = input.value;
        else if (input.id === "ext-agent-workdir-input") modal.workdirDraft = input.value;
        if (modal.error) {
          modal.error = undefined;
          document.querySelector("#modal-error-box")?.remove();
        }
      });
    });

  document.querySelector("#ext-agent-save-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "external-agents" || modal.saving) return;
    const currentModal = modal;
    currentModal.saving = true;
    currentModal.error = undefined;
    render();
    try {
      const args = currentModal.argsDraft.trim()
        ? currentModal.argsDraft.trim().split(/\s+/)
        : [];
      const saved = await callCommand("upsert_external_agent", {
        id: currentModal.editingId,
        kind: currentModal.formKind,
        name: currentModal.nameDraft.trim(),
        baseUrl: currentModal.baseUrlDraft.trim(),
        apiKey: currentModal.apiKeyDraft.trim(),
        model: currentModal.modelDraft.trim(),
        command: currentModal.commandDraft.trim(),
        args,
        workdir: currentModal.workdirDraft.trim() || null,
      });
      if (saved && modal === currentModal) {
        currentModal.editingId = null;
        currentModal.nameDraft = "";
        currentModal.baseUrlDraft = "";
        currentModal.apiKeyDraft = "";
        currentModal.modelDraft = "";
        currentModal.commandDraft = "";
        currentModal.argsDraft = "";
        currentModal.workdirDraft = "";
      }
    } finally {
      currentModal.saving = false;
      render();
    }
  });

  document
    .querySelectorAll<HTMLInputElement>(
      "#modal-alias-input, #modal-proxy-input, #modal-timezone-input, #modal-shortcut-input, #modal-group-name-input"
    )
    .forEach((input) => {
      input.addEventListener("input", () => {
        if (modal.kind === "add" || modal.kind === "rename") {
          if (input.id === "modal-proxy-input") {
            modal.proxyDraft = input.value;
            modal.proxyTestResult = null;
            document.querySelector("#proxy-test-result")?.remove();
          } else if (input.id === "modal-timezone-input") {
            modal.timezoneDraft = input.value;
          } else {
            modal.draft = input.value;
          }
          if (modal.error) {
            modal.error = undefined;
            document.querySelector("#modal-error-box")?.remove();
          }
        } else if (modal.kind === "group") {
          modal.nameDraft = input.value;
          if (modal.error) {
            modal.error = undefined;
            document.querySelector("#modal-error-box")?.remove();
          }
        } else if (modal.kind === "settings") {
          modal.globalShortcut = input.value;
          if (modal.error) {
            modal.error = undefined;
            document.querySelector("#modal-error-box")?.remove();
          }
        }
      });
      input.addEventListener("keydown", async (ev) => {
        if (ev.key === "Enter" && !ev.isComposing) {
          ev.preventDefault();
          document.querySelector<HTMLButtonElement>("#modal-confirm-btn")?.click();
        } else if (ev.key === "Escape") {
          if (
            (modal.kind === "add" ||
              modal.kind === "rename" ||
              modal.kind === "group" ||
              modal.kind === "settings") &&
            modal.saving
          ) {
            return;
          }
          ev.preventDefault();
          ev.stopPropagation();
          await setModal({ kind: "none" });
        }
      });
    });

  document.querySelector<HTMLInputElement>("#modal-mask-email-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      settingsMaskAccountEmailDraft = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-remark-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "rename") {
      renameRemarkDraft = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelectorAll<HTMLButtonElement>("[data-modal-remark-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "rename" || modal.saving) return;
      renameRemarkDraft = btn.dataset.modalRemarkPreset ?? "";
      const inputEl = document.querySelector<HTMLInputElement>("#modal-remark-input");
      if (inputEl) inputEl.value = renameRemarkDraft;
      document.querySelectorAll<HTMLButtonElement>("[data-modal-remark-preset]").forEach((chip) => {
        chip.classList.toggle("active", (chip.dataset.modalRemarkPreset ?? "") === renameRemarkDraft);
      });
    });
  });
  document.querySelector<HTMLInputElement>("#modal-email-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "rename") {
      renameAccountEmailDraft = (ev.currentTarget as HTMLInputElement).value;
    }
  });

  const drawerIdentityCard = document.querySelector<HTMLElement>(".wx-drawer-identity-card");
  if (drawerIdentityCard) {
    const idPid = drawerIdentityCard.dataset.drawerIdentityProvider as ProviderId | undefined;
    const idUuid = drawerIdentityCard.dataset.drawerIdentityUuid;
    const idKey = idPid && idUuid ? `${idPid}:${idUuid}` : "";
    const drawerAcc = idPid && idUuid ? state.accounts.find((a) => a.providerId === idPid && a.uuid === idUuid) : undefined;
    drawerIdentityCard.querySelector("#drawer-edit-remark-btn")?.addEventListener("click", () => {
      if (!idKey || !drawerAcc) return;
      if (drawerRemarkEditingKey === idKey) {
        drawerRemarkEditingKey = null;
      } else {
        drawerRemarkEditingKey = idKey;
        drawerRemarkDraft = drawerAcc.remark ?? "";
      }
      rerenderPreservingScroll();
    });
    const commitDrawerRemark = async (val: string) => {
      if (!idPid || !idUuid || drawerIdentitySaving) return;
      drawerIdentitySaving = true;
      rerenderPreservingScroll();
      const ok = await saveAccountRemark(idPid, idUuid, val);
      drawerIdentitySaving = false;
      if (ok) {
        drawerRemarkEditingKey = null;
      }
      rerenderPreservingScroll();
    };
    drawerIdentityCard.querySelectorAll<HTMLButtonElement>("[data-drawer-remark-preset]").forEach((chip) => {
      chip.addEventListener("click", () => {
        const preset = chip.dataset.drawerRemarkPreset ?? "";
        drawerRemarkDraft = preset;
        void commitDrawerRemark(preset);
      });
    });
    const drawerRemarkInput = drawerIdentityCard.querySelector<HTMLInputElement>("#drawer-remark-input");
    drawerRemarkInput?.addEventListener("input", () => {
      drawerRemarkDraft = drawerRemarkInput.value;
    });
    drawerRemarkInput?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        void commitDrawerRemark(drawerRemarkDraft);
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        drawerRemarkEditingKey = null;
        rerenderPreservingScroll();
      }
    });
    drawerIdentityCard.querySelector("#drawer-remark-clear-btn")?.addEventListener("click", () => {
      drawerRemarkDraft = "";
      void commitDrawerRemark("");
    });
    drawerIdentityCard.querySelector("#drawer-remark-save-btn")?.addEventListener("click", () => {
      void commitDrawerRemark(drawerRemarkDraft);
    });
    drawerIdentityCard.querySelector("#drawer-toggle-mask-email-btn")?.addEventListener("click", () => {
      void toggleMaskAccountEmailAction();
    });
    drawerIdentityCard.querySelector<HTMLButtonElement>("#drawer-copy-email-btn")?.addEventListener("click", (ev) => {
      const fullEmail = (drawerAcc?.accountEmail ?? "").trim();
      if (!fullEmail) return;
      void copyTextWithFlash(fullEmail, ev.currentTarget as HTMLButtonElement);
    });
    drawerIdentityCard.querySelector("#drawer-edit-email-btn")?.addEventListener("click", () => {
      if (!idKey || !drawerAcc) return;
      if (drawerEmailEditingKey === idKey) {
        drawerEmailEditingKey = null;
      } else {
        drawerEmailEditingKey = idKey;
        drawerEmailDraft = drawerAcc.accountEmail ?? "";
      }
      rerenderPreservingScroll();
    });
    const commitDrawerEmail = async (val: string) => {
      if (!idPid || !idUuid || drawerIdentitySaving) return;
      drawerIdentitySaving = true;
      rerenderPreservingScroll();
      const ok = await saveAccountEmail(idPid, idUuid, val);
      drawerIdentitySaving = false;
      if (ok) {
        drawerEmailEditingKey = null;
      }
      rerenderPreservingScroll();
    };
    const drawerEmailInput = drawerIdentityCard.querySelector<HTMLInputElement>("#drawer-email-input");
    drawerEmailInput?.addEventListener("input", () => {
      drawerEmailDraft = drawerEmailInput.value;
    });
    drawerEmailInput?.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter") {
        ev.preventDefault();
        void commitDrawerEmail(drawerEmailDraft);
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        drawerEmailEditingKey = null;
        rerenderPreservingScroll();
      }
    });
    drawerIdentityCard.querySelector("#drawer-email-clear-btn")?.addEventListener("click", () => {
      drawerEmailDraft = "";
      void commitDrawerEmail("");
    });
    drawerIdentityCard.querySelector("#drawer-email-save-btn")?.addEventListener("click", () => {
      void commitDrawerEmail(drawerEmailDraft);
    });
  }

  document.querySelector("#modal-cancel-btn")?.addEventListener("click", async () => {
    if (isModalCloseBlocked(modal)) return;
    await closeCurrentModal();
  });
  document.querySelectorAll<HTMLElement>("[data-modal-close]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (isModalCloseBlocked(modal)) return;
      await closeCurrentModal();
    });
  });

  document.querySelector("#modal-confirm-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind === "add" || currentModal.kind === "rename") {
      if (currentModal.saving) return;
      const supportsProxy = supportsAccountProxy(state.platform);
      const alias = currentModal.draft.trim();
      const proxyPoolId = supportsProxy ? currentModal.proxyPoolIdDraft.trim() : undefined;
      const proxyPoolNodeId =
        supportsProxy && proxyPoolId ? currentModal.proxyPoolNodeIdDraft.trim() : undefined;
      const proxyUrl =
        supportsProxy && !proxyPoolId ? currentModal.proxyDraft.trim() : undefined;
      const timezone = currentModal.timezoneDraft.trim();
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        const rawCookies = (currentModal.cookieDraft ?? "").trim();
        const proxyViaRelay = supportsProxy && !proxyPoolId ? Boolean(currentModal.proxyViaRelayDraft) : undefined;
        saved = currentModal.kind === "add"
          ? await callCommand("add_account", {
            providerId: currentModal.providerId,
            alias,
            proxyUrl: proxyUrl ?? "",
            timezone,
            rawCookies: rawCookies || undefined,
            proxyPoolId: proxyPoolId || undefined,
            proxyPoolNodeId: proxyPoolNodeId || undefined,
            proxyViaRelay,
          })
          : await callCommand("rename_account", {
            providerId: currentModal.account.providerId,
            uuid: currentModal.account.uuid,
            alias,
            proxyUrl: proxyUrl ?? "",
            timezone,
            proxyPoolId: supportsProxy ? proxyPoolId ?? "" : undefined,
            proxyPoolNodeId: supportsProxy ? proxyPoolNodeId ?? "" : undefined,
            proxyViaRelay,
            lightweightChat:
              currentModal.account.providerId === "hark" ||
              currentModal.account.providerId === "muse" ||
              currentModal.account.providerId === "dot"
                ? Boolean(currentModal.lightweightChat)
                : null,
            keepReady: !isMobilePlatform(state.platform)
              ? Boolean(currentModal.keepReady)
              : null,
            remark: renameRemarkDraft.trim(),
            accountEmail:
              renameAccountEmailDraft.trim() !== renameAccountEmailInitial.trim()
                ? renameAccountEmailDraft.trim()
                : undefined,
          });
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
        if (currentModal.kind === "rename" && snapshot) {
          const acc = findAccountRecord(snapshot, currentModal.account);
          if (acc && !sameAccountRoute(acc, currentModal.account)) void verifyRouteSwitch(currentModal.account, acc);
        }
      }
    } else if (currentModal.kind === "settings") {
      if (currentModal.saving) return;
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        saved = await callCommand("update_app_settings", {
          minimizeToTray: currentModal.minimizeToTray,
          globalShortcut: currentModal.globalShortcut.trim(),
          autoApprove: currentModal.autoApprove,
          isolateSameProxyKeepAlive: currentModal.isolateSameProxyKeepAlive,
          maxWarmDesktopViews: currentModal.maxWarmDesktopViews,
          idleReclaimMins: currentModal.idleReclaimMins,
          silentSyncIntervalMins: currentModal.silentSyncIntervalMins,
          enableProtocolTransport: currentModal.enableProtocolTransport,
          uiZoomPercent: currentModal.uiZoomPercent,
          replyNotificationEnabled: currentModal.replyNotificationEnabled,
          replySoundEnabled: currentModal.replySoundEnabled,
          replySoundPreset: currentModal.replySoundPreset,
          replySoundVolume: currentModal.replySoundVolume,
          replySoundCustomName: currentModal.clearReplySoundCustom
            ? null
            : currentModal.replySoundCustomName,
          replySoundCustomDataUrl: currentModal.clearReplySoundCustom
            ? null
            : currentModal.replySoundCustomDataUrl,
          clearReplySoundCustom: currentModal.clearReplySoundCustom,
          notifyOnlyWhenBackground: currentModal.notifyOnlyWhenBackground,
          persistentKeepAliveEnabled: currentModal.persistentKeepAliveEnabled,
          maskAccountEmail: settingsMaskAccountEmailDraft,
          autoQuotaRelayEnabled: settingsAutoQuotaRelayDraft,
          quickAskShortcut: settingsQuickAskShortcutDraft.trim(),
          floatingBallEnabled: settingsFloatingBallDraft,
          museApprovalMode: settingsMuseApprovalModeDraft,
        });
        if (saved && !isMobilePlatform(snapshot?.platform ?? "macos")) {
          void invoke("set_muse_approval_mode", { mode: settingsMuseApprovalModeDraft }).catch(() => {});
          try {
            snapshot = await invoke<ManagerSnapshot>("set_floating_ball_enabled", {
              enabled: settingsFloatingBallDraft,
            });
          } catch (fbErr) {
            settingsFloatingBallDraft = Boolean(snapshot?.settings.floatingBallEnabled);
            showInlineNotice(tBackend(String(fbErr)));
          }
        }
        if (saved && !isMobilePlatform(snapshot?.platform ?? "macos")) {
          try {
            snapshot = await invoke<ManagerSnapshot>("update_failover_rules", {
              lowQuotaAlertThresholdPct: currentModal.lowQuotaAlertThresholdPct,
              autoFailoverEnabled: currentModal.autoFailoverEnabled,
            });
          } catch (failErr) {
            currentModal.error = String(failErr);
            saved = false;
          }
        }
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "group") {
      if (currentModal.saving) return;
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        if (currentModal.group) {
          saved = await callCommand("update_group_chat", {
            groupId: currentModal.group.id,
            name: currentModal.nameDraft.trim(),
            members: currentModal.selectedMembers,
            mcpServerIds: groupMcpServerIdsDraft,
            mcpAllowedTools: parseCsvList(groupMcpAllowedToolsDraft),
          });
        } else {
          const prevIds = new Set((snapshot?.groupChats ?? []).map((g) => g.id));
          viewMode = "groups";
          saved = await callCommand("create_group_chat", {
            name: currentModal.nameDraft.trim(),
            members: currentModal.selectedMembers,
            mcpServerIds: groupMcpServerIdsDraft,
            mcpAllowedTools: parseCsvList(groupMcpAllowedToolsDraft),
          });
          if (saved && currentModal.presetId) {
            const preset = GROUP_WORKFLOW_PRESETS.find((p) => p.id === currentModal.presetId);
            const createdGroup =
              (snapshot?.groupChats ?? []).find((g) => !prevIds.has(g.id)) ??
              (snapshot?.groupChats ?? []).find((g) => g.id === snapshot?.activeGroupId);
            if (preset && createdGroup) {
              if (preset.workflowMode !== "parallel") {
                await callCommand("update_group_workflow", {
                  groupId: createdGroup.id,
                  workflowMode: preset.workflowMode,
                  maxRelayHops: createdGroup.maxRelayHops ?? 2,
                  commander: createdGroup.members[0] ?? null,
                });
              }
              await callCommand("update_group_knowledge", {
                groupId: createdGroup.id,
                sharedContext: t(preset.sharedContext),
                sharedSkills: createdGroup.sharedSkills ?? [],
                memberRoles: createdGroup.memberRoles ?? [],
              });
            }
          }
        }
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "group-knowledge") {
      if (currentModal.saving) return;
      if (currentModal.tab === "adapters") {
        currentModal.saving = true;
        currentModal.error = undefined;
        render();
        let saved = false;
        try {
          const snap = await invoke<SiteAdaptersSnapshot>("save_site_adapter_overrides", {
            rawJson: currentModal.adaptersJsonDraft,
          });
          if (modal === currentModal) {
            currentModal.adaptersSnap = snap;
            currentModal.adaptersJsonDraft = snap.overrideJson ?? "";
            saved = true;
          }
        } catch (err) {
          if (modal === currentModal) {
            currentModal.error = String(err);
          }
        } finally {
          currentModal.saving = false;
          if (modal === currentModal && !saved) {
            render();
          }
        }
        if (saved && modal === currentModal) {
          await setModal({ kind: "none" });
        }
        return;
      }
      if (currentModal.skillNameDraft.trim() || currentModal.skillContentDraft.trim()) {
        if (!commitKnowledgeSkillDraft(currentModal)) {
          render();
          return;
        }
      }
      currentModal.saving = true;
      currentModal.error = undefined;
      render();
      let saved = false;
      try {
        saved = await callCommand("update_group_knowledge", {
          groupId: currentModal.group.id,
          sharedContext: currentModal.contextDraft.trim(),
          sharedSkills: currentModal.skillsDraft,
          memberRoles: currentModal.rolesDraft
            .map((r) => ({
              member: r.member,
              role: r.role.trim(),
              cueAgentUid: r.cueAgentUid || null,
            }))
            .filter((r) => r.role.length > 0 || Boolean(r.cueAgentUid)),
        });
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "delete-group") {
      await setModal({ kind: "none" });
      await callCommand("delete_group_chat", { groupId: currentModal.group.id });
    } else if (currentModal.kind === "proxy-pool") {
      if (currentModal.saving) return;
      const lines = currentModal.proxiesDraft
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean);
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        saved = await callCommand("save_proxy_pool", {
          id: currentModal.poolId,
          name: currentModal.nameDraft.trim(),
          rawProxies: lines,
          timezone: currentModal.timezoneDraft.trim() || null,
          accountKeys: currentModal.selectedAccounts,
          subscriptionUrl: currentModal.subUrlDraft.trim() || null,
          nodeFilter: currentModal.subFilterDraft.trim() || null,
          subscriptionNodes:
            currentModal.subNodes.length > 0 ? currentModal.subNodes : null,
          bypassTun: currentModal.bypassTunDraft,
          dynamicRotating: currentModal.dynamicRotatingDraft,
        });
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
        refreshMissingProxyHealthForAllProviders(snapshot);
      }
    } else if (currentModal.kind === "remove") {
      await setModal({ kind: "none" });
      await callCommand("remove_account", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
      });
    }
  });

  const loadDashboardUsageMetrics = async (targetModal: Extract<ModalMode, { kind: "dashboard" }>) => {
    if (targetModal.metricsLoading) return;
    targetModal.metricsLoading = true;
    if (modal === targetModal) render();
    try {
      const summary = await invoke<AccountUsageMetricsSummary>("get_account_usage_metrics", { days: 7 });
      if (modal === targetModal) {
        targetModal.usageMetrics = summary;
      }
    } catch (err) {
      if (modal === targetModal) {
        targetModal.taskError = String(err);
      }
    } finally {
      if (modal === targetModal) {
        targetModal.metricsLoading = false;
        render();
      }
    }
  };

  const openDashboardModal = async (
    initialTab: "overview" | "metrics" | "tasks" = "overview",
    force = false,
    initialExpandedMonitorDiffId: string | null = null
  ) => {
    if (!force && modal.kind !== "none") return;
    const dm: Extract<ModalMode, { kind: "dashboard" }> = {
      kind: "dashboard",
      tab: initialTab,
      providerFilter: dashboardProviderFilter,
      statusFilter: dashboardStatusFilter,
      refreshingAll: dashboardRefreshingAll,
      usageMetrics: null,
      metricsLoading: false,
      taskBusyId: null,
      expandedMonitorDiffId: initialExpandedMonitorDiffId,
      taskForm: null,
      taskError: null,
    };
    await setModal(dm);
    if (!isMobilePlatform(state.platform)) {
      void refreshDesktopMemorySummary();
    }
    if (initialTab === "metrics") {
      void loadDashboardUsageMetrics(dm);
    }
  };

  const openCustomProviderModal = async () => {
    if (modal.kind !== "none") return;
    await setModal({
      kind: "custom-provider",
      nameDraft: "",
      shortNameDraft: "",
      entryUrlDraft: "",
      allowedHostsDraft: "",
    });
  };

  const openPromptTemplatesModal = async (force = false) => {
    if (!force && modal.kind !== "none") return;
    await setModal({
      kind: "prompt-templates",
      editingId: null,
      shortcutDraft: "",
      titleDraft: "",
      contentDraft: "",
    });
  };

  const openBuiltinBrowserWorkspace = async () => {
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    if (modal.kind !== "none") {
      await setModal({ kind: "none" });
    }
    if (desktopDrawerOpen) {
      desktopDrawerOpen = false;
      try {
        await invoke<void>("set_desktop_drawer_open", { open: false });
      } catch {
      }
    }
    if (viewMode === "groups" || snapshot.activeGroupId || !snapshot.activeAccount) {
      const targetAcc =
        snapshot.accounts.find((a) => a.providerId === "muse" && a.authState === "authenticated") ??
        snapshot.accounts.find((a) => a.authState === "authenticated") ??
        snapshot.accounts[0];
      if (targetAcc) {
        viewMode = "provider";
        desktopTab = "chats";
        await callCommand(
          "switch_account",
          { providerId: targetAcc.providerId, uuid: targetAcc.uuid },
          null
        );
      }
    }
    builtinBrowserOpen = true;
    lastBuiltinBrowserLayoutKey = "";
    void ensureBrowserHudLoaded().then(() => {
      const museAcc = snapshot?.accounts.find((a) => a.providerId === "muse" && a.authState === "authenticated");
      if (museAcc) void refreshBrowserHudTakeoverState(museAcc.uuid).then(() => render());
      else render();
    });
    render();
    requestAnimationFrame(() => {
      syncBuiltinBrowserLayoutToBackend(true);
    });
  };

  latestModalOpeners = {
    openDashboard: openDashboardModal,
    openProxyPool: openProxyPoolModal,
    openSettings: openSettingsModal,
    openPromptTemplates: openPromptTemplatesModal,
    openBuiltinBrowser: openBuiltinBrowserWorkspace,
    openSync: openSyncModal,
  };

  document.querySelector("#open-dashboard-btn")?.addEventListener("click", () => {
    void openDashboardModal();
  });
  document.querySelector("#open-custom-provider-btn")?.addEventListener("click", () => {
    void openCustomProviderModal();
  });
  document.querySelector("#open-prompt-templates-btn")?.addEventListener("click", () => {
    void openPromptTemplatesModal();
  });
  document.querySelector("#direct-template-btn")?.addEventListener("click", () => {
    void openPromptTemplatesModal();
  });
  document.querySelector("#group-template-btn")?.addEventListener("click", () => {
    void openPromptTemplatesModal();
  });
  document.querySelector("#direct-note-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "note-picker", target: "direct", query: "" });
  });
  document.querySelector("#group-note-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "note-picker", target: "group", query: "" });
  });
  document.querySelector("#open-notes-mobile-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "notes-mobile", query: "" });
  });
  document.querySelector("#notes-new-btn")?.addEventListener("click", () => {
    void setModal({
      kind: "note-editor",
      noteId: null,
      titleDraft: "",
      contentDraft: "",
      tagsDraft: "",
      pinnedDraft: false,
      sourceLabelDraft: null,
      previewMode: false,
    });
  });
  document.querySelectorAll<HTMLElement>("[data-open-note-id]").forEach((el) => {
    el.addEventListener("click", () => {
      const nid = el.dataset.openNoteId;
      const note = (state.notes ?? []).find((n) => n.id === nid);
      if (!note) return;
      void setModal({
        kind: "note-editor",
        noteId: note.id,
        titleDraft: note.title,
        contentDraft: note.content,
        tagsDraft: (note.tags ?? []).join(", "),
        pinnedDraft: note.pinned,
        sourceLabelDraft: note.sourceLabel ?? null,
        previewMode: true,
      });
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-delete-note-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      ev.preventDefault();
      const noteId = btn.dataset.deleteNoteId;
      if (!noteId || btn.disabled) return;
      if (pendingDeleteNoteId !== noteId) {
        if (pendingDeleteNoteTimer !== null) {
          window.clearTimeout(pendingDeleteNoteTimer);
          pendingDeleteNoteTimer = null;
        }
        pendingDeleteNoteId = noteId;
        pendingDeleteNoteTimer = window.setTimeout(() => {
          pendingDeleteNoteTimer = null;
          if (pendingDeleteNoteId === noteId) {
            pendingDeleteNoteId = null;
            rerenderPreservingScroll();
          }
        }, 4000);
        rerenderPreservingScroll();
        return;
      }
      if (pendingDeleteNoteTimer !== null) {
        window.clearTimeout(pendingDeleteNoteTimer);
        pendingDeleteNoteTimer = null;
      }
      pendingDeleteNoteId = null;
      btn.disabled = true;
      try {
        snapshot = await invoke<ManagerSnapshot>("delete_note", { noteId });
        rerenderPreservingScroll();
      } catch (err) {
        btn.disabled = false;
        showInlineNotice(String(err));
      }
    });
  });
  document.querySelector<HTMLInputElement>("#notes-mobile-search-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "notes-mobile") {
      modal.query = (ev.currentTarget as HTMLInputElement).value;
      render();
    }
  });
  document.querySelector<HTMLInputElement>("#note-picker-search-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-picker") {
      modal.query = (ev.currentTarget as HTMLInputElement).value;
      render();
    }
  });
  document.querySelectorAll<HTMLButtonElement>("[data-pick-note-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "note-picker") return;
      const note = (state.notes ?? []).find((n) => n.id === btn.dataset.pickNoteId);
      if (!note) return;
      const snippet = `[${t("笔记")}: ${note.title}]\n${note.content}`;
      if (modal.target === "group" && state.activeGroupId) {
        const cur = groupDrafts[state.activeGroupId] ?? "";
        groupDrafts[state.activeGroupId] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
      } else if (state.activeAccount) {
        const key = `${state.activeAccount.providerId}:${state.activeAccount.uuid}`;
        const cur = cueDirectDrafts[key] ?? "";
        cueDirectDrafts[key] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
      }
      await setModal({ kind: "none" });
    });
  });
  document.querySelector<HTMLInputElement>("#note-title-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-editor") modal.titleDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#note-tags-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-editor") modal.tagsDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLTextAreaElement>("#note-content-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-editor") {
      const val = (ev.currentTarget as HTMLTextAreaElement).value;
      modal.contentDraft = val;
      const isEmpty = !val.trim();
      const copyBtn = document.querySelector<HTMLButtonElement>("#note-copy-btn");
      if (copyBtn) copyBtn.disabled = isEmpty;
      const insertBtn = document.querySelector<HTMLButtonElement>("#note-insert-chat-btn");
      if (insertBtn) insertBtn.disabled = isEmpty;
      const pushBtn = document.querySelector<HTMLButtonElement>("#note-push-group-ctx-btn");
      if (pushBtn) pushBtn.disabled = Boolean(modal.saving) || isEmpty;
    }
  });
  document.querySelector("#note-pin-toggle-btn")?.addEventListener("click", () => {
    if (modal.kind !== "note-editor" || modal.saving) return;
    modal.pinnedDraft = !modal.pinnedDraft;
    render();
  });
  document.querySelector("#note-preview-toggle-btn")?.addEventListener("click", () => {
    if (modal.kind !== "note-editor") return;
    modal.previewMode = !modal.previewMode;
    render();
  });
  document.querySelector("#note-copy-btn")?.addEventListener("click", (ev) => {
    if (modal.kind !== "note-editor") return;
    void copyTextWithFlash(modal.contentDraft, ev.currentTarget as HTMLElement);
  });
  document.querySelector("#note-export-md-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving || !cur.noteId) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      await invoke("export_note_markdown", { noteId: cur.noteId });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });
  document.querySelectorAll<HTMLInputElement>("[data-ai-note-access-toggle]").forEach((cb) => {
    cb.addEventListener("change", async () => {
      const enabled = cb.checked;
      try {
        snapshot = await invoke<ManagerSnapshot>("set_ai_note_access", { enabled });
        snapshot.notice = enabled
          ? t("已开启 AI 读写全局笔记本")
          : t("已关闭 AI 读写全局笔记本");
        rerenderPreservingScroll();
      } catch (err) {
        cb.checked = !enabled;
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ai-note-open]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nid = btn.dataset.aiNoteOpen;
      if (!nid) return;
      const note = (state.notes ?? []).find((n) => n.id === nid);
      if (!note) {
        if (snapshot) {
          snapshot.notice = t("该笔记已被移除");
          rerenderPreservingScroll();
        }
        return;
      }
      void setModal({
        kind: "note-editor",
        noteId: note.id,
        titleDraft: note.title,
        contentDraft: note.content,
        tagsDraft: (note.tags ?? []).join(", "),
        pinnedDraft: note.pinned,
        sourceLabelDraft: note.sourceLabel ?? null,
        previewMode: true,
      });
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ai-note-approve], [data-ai-note-reject]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const approve = Boolean(btn.dataset.aiNoteApprove);
      const actionId = btn.dataset.aiNoteApprove || btn.dataset.aiNoteReject;
      const scope = btn.dataset.aiNoteScope;
      const targetId = btn.dataset.aiNoteTarget;
      const msgId = btn.dataset.aiNoteMsg;
      if (!actionId || !scope || !targetId || !msgId) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("resolve_ai_note_action", {
          scope,
          targetId,
          msgId,
          actionId,
          approve,
        });
        rerenderPreservingScroll();
      } catch (err) {
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ai-note-undo]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const actionId = btn.dataset.aiNoteUndo;
      const scope = btn.dataset.aiNoteScope;
      const targetId = btn.dataset.aiNoteTarget;
      const msgId = btn.dataset.aiNoteMsg;
      if (!actionId || !scope || !targetId || !msgId) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("undo_ai_note_action", {
          scope,
          targetId,
          msgId,
          actionId,
        });
        snapshot.notice = t("已撤销 AI 笔记修改");
        rerenderPreservingScroll();
      } catch (err) {
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
  document.querySelector("#note-insert-chat-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "note-editor") return;
    const title = modal.titleDraft.trim() || t("笔记");
    const snippet = `[${title}]\n${modal.contentDraft.trim()}`;
    if (viewMode === "groups" && state.activeGroupId) {
      const cur = groupDrafts[state.activeGroupId] ?? "";
      groupDrafts[state.activeGroupId] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
    } else if (state.activeAccount) {
      const key = `${state.activeAccount.providerId}:${state.activeAccount.uuid}`;
      const cur = cueDirectDrafts[key] ?? "";
      cueDirectDrafts[key] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
    }
    await setModal({ kind: "none" });
  });
  document.querySelector("#note-push-group-ctx-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving || !state.activeGroupId) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const title = cur.titleDraft.trim() || t("笔记");
      const snippet = `【${title}】\n${cur.contentDraft.trim()}`.slice(0, 1800);
      snapshot = await invoke<ManagerSnapshot>("append_group_shared_context", {
        groupId: state.activeGroupId,
        snippet,
      });
      snapshot.notice = t("已写入当前群共享上下文");
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });
  document.querySelector("#note-delete-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving || !cur.noteId) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("delete_note", { noteId: cur.noteId });
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });
  document.querySelector("#note-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const tags = cur.tagsDraft
        .split(/[,，、\n]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      snapshot = await invoke<ManagerSnapshot>("upsert_note", {
        id: cur.noteId,
        title: cur.titleDraft,
        content: cur.contentDraft,
        tags,
        pinned: cur.pinnedDraft,
        sourceLabel: cur.sourceLabelDraft,
      });
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });

  document.querySelectorAll<HTMLElement>("[data-delete-custom-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const providerId = btn.dataset.deleteCustomProvider;
      if (!providerId) return;
      if (modal.kind === "custom-provider") {
        if (modal.saving) return;
        modal.saving = true;
        modal.error = undefined;
        render();
        try {
          snapshot = await invoke<ManagerSnapshot>("delete_custom_provider", { providerId });
          invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
        } catch (err) {
          if (modal.kind === "custom-provider") modal.error = String(err);
        } finally {
          if (modal.kind === "custom-provider") {
            modal.saving = false;
            render();
          }
        }
      } else {
        await callCommand("delete_custom_provider", { providerId });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-custom-site-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "custom-provider" || modal.saving) return;
      const idx = Number(btn.dataset.customSitePreset ?? "-1");
      const preset = CUSTOM_SITE_PRESETS[idx];
      if (!preset) return;
      modal.nameDraft = preset.name;
      modal.shortNameDraft = preset.shortName;
      modal.entryUrlDraft = preset.entryUrl;
      modal.allowedHostsDraft = preset.allowedHosts;
      modal.error = undefined;
      render();
    });
  });
  document.querySelector<HTMLInputElement>("#custom-site-name")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.nameDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#custom-site-short")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.shortNameDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#custom-site-url")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.entryUrlDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#custom-site-hosts")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.allowedHostsDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector("#custom-site-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "custom-provider" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const hosts = cur.allowedHostsDraft
        .split(/[\s,，]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      snapshot = await invoke<ManagerSnapshot>("add_custom_provider", {
        name: cur.nameDraft.trim(),
        shortName: cur.shortNameDraft.trim(),
        entryUrl: cur.entryUrlDraft.trim(),
        allowedHosts: hosts,
      });
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.nameDraft = "";
        cur.shortNameDraft = "";
        cur.entryUrlDraft = "";
        cur.allowedHostsDraft = "";
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#tpl-shortcut-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "prompt-templates") modal.shortcutDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#tpl-title-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "prompt-templates") modal.titleDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#tpl-tags-input")?.addEventListener("input", (ev) => {
    tplTagsDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLTextAreaElement>("#tpl-persona-input")?.addEventListener("input", (ev) => {
    tplPersonaDraft = (ev.currentTarget as HTMLTextAreaElement).value;
  });
  document.querySelectorAll<HTMLButtonElement>("[data-tpl-tag-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      tplTagFilter = (btn.dataset.tplTagFilter ?? "").trim();
      render();
    });
  });
  document.querySelector<HTMLInputElement>("#modal-quick-ask-shortcut-input")?.addEventListener("input", (ev) => {
    settingsQuickAskShortcutDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelectorAll<HTMLButtonElement>("[data-quick-ask-shortcut-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      settingsQuickAskShortcutDraft = btn.dataset.quickAskShortcutPreset ?? "";
      const inp = document.querySelector<HTMLInputElement>("#modal-quick-ask-shortcut-input");
      if (inp) inp.value = settingsQuickAskShortcutDraft;
    });
  });
  document.querySelector<HTMLInputElement>("#modal-floating-ball-checkbox")?.addEventListener("change", (ev) => {
    settingsFloatingBallDraft = Boolean((ev.currentTarget as HTMLInputElement).checked);
  });
  document.querySelector<HTMLInputElement>("#modal-auto-quota-relay-checkbox")?.addEventListener("change", (ev) => {
    settingsAutoQuotaRelayDraft = Boolean((ev.currentTarget as HTMLInputElement).checked);
  });
  document.querySelector("#settings-open-mcp-client-btn")?.addEventListener("click", () => {
    void openMcpClientModalOverlay();
  });
  document.querySelector("#settings-open-chrome-profile-btn")?.addEventListener("click", () => {
    void openChromeProfileModalOverlay();
  });
  document.querySelector("#settings-open-muse-approval-log-btn")?.addEventListener("click", () => {
    void openMuseGalleryModalOverlay("approval");
  });
  document.querySelector<HTMLSelectElement>("#modal-muse-approval-mode-select")?.addEventListener("change", (ev) => {
    const val = (ev.currentTarget as HTMLSelectElement).value as MuseApprovalMode;
    if (val === "manual" || val === "smartSafe" || val === "approveAll") {
      settingsMuseApprovalModeDraft = val;
      if (modal.kind === "settings") {
        modal.autoApprove = val !== "manual";
      }
    }
  });
  if (chromeProfileOverlay && loadedChromeProfileModal) {
    const cpHost = document.querySelector<HTMLElement>(".chrome-profile-modal")?.parentElement;
    if (cpHost) {
      const curCp = chromeProfileOverlay;
      loadedChromeProfileModal.bindChromeProfileModalEvents(cpHost, curCp, {
        onChangeEngine: () => {},
        onSelectBinary: () => {},
        onSaveCustomBinary: () => {
          curCp.notice = t("已保存自定义浏览器路径");
          render();
        },
        onAttachLocalCdp: async (host, port) => {
          curCp.attachConnected = true;
          curCp.attachStatusText = `ws://${host}:${port}`;
          curCp.notice = t("已配置本机 CDP 调试端口：{0}:{1}", host, port);
          render();
        },
        onLaunchAccountChrome: async (providerId, uuid) => {
          curCp.launchingAccountKey = `${providerId}:${uuid}`;
          curCp.error = null;
          render();
          try {
            await invoke("open_account_chrome_profile", { providerId, uuid, startUrl: null });
            curCp.notice = t("已启动独立真 Chrome 窗口");
            await refreshChromeProfileOverlayData();
          } catch (err) {
            curCp.error = String(err);
          } finally {
            curCp.launchingAccountKey = null;
            render();
          }
        },
        onOpenExtensionInstallPage: async (providerId, uuid) => {
          try {
            await invoke("open_account_chrome_profile", {
              providerId,
              uuid,
              startUrl: "https://muse.ai/",
            });
            curCp.notice = t("已启动独立真 Chrome 窗口");
            render();
          } catch (err) {
            curCp.error = String(err);
            render();
          }
        },
        onSyncExtensionFromAccount: async (srcPid, srcUuid, dstPid, dstUuid) => {
          curCp.syncingExtensionTargetKey = `${dstPid}:${dstUuid}`;
          curCp.error = null;
          render();
          try {
            await invoke("sync_muse_extension_to_profile", {
              sourceUuid: `${srcPid}_${srcUuid}`,
              targetUuid: `${dstPid}_${dstUuid}`,
            });
            curCp.notice = t("已同步官方 Muse 扩展至目标账号");
            await refreshChromeProfileOverlayData();
          } catch (err) {
            curCp.error = String(err);
          } finally {
            curCp.syncingExtensionTargetKey = null;
            render();
          }
        },
        onRefreshBinaries: async () => {
          await refreshChromeProfileOverlayData();
        },
        onRefreshTrace: async () => {
          await refreshChromeProfileOverlayData();
        },
        onClose: () => {
          void closeAllWaveEOverlays();
        },
        onStateChange: () => {
          render();
        },
      });
    }
  }
  if (museGalleryOverlay && loadedMuseGalleryModal) {
    const mgHost = document.querySelector<HTMLElement>(".muse-gallery-modal")?.parentElement;
    if (mgHost) {
      const curMg = museGalleryOverlay;
      loadedMuseGalleryModal.bindMuseGalleryModalEvents(mgHost, curMg, {
        onParallelDraw: async (prompt, accountUuids) => {
          curMg.multiDrawBusy = true;
          curMg.error = null;
          render();
          try {
            await Promise.all(
              accountUuids.map((uuid) =>
                invoke<ManagerSnapshot>("send_direct_message", {
                  providerId: "muse",
                  uuid,
                  content: prompt,
                  attachments: [],
                }).then((nextSnap) => {
                  snapshot = nextSnap;
                })
              )
            );
            curMg.notice = t("已向 {0} 个 Muse 账号并行派发生成任务", accountUuids.length);
          } catch (err) {
            curMg.error = String(err);
          } finally {
            curMg.multiDrawBusy = false;
            render();
          }
        },
        onCopyPrompt: (prompt) => {
          void navigator.clipboard?.writeText(prompt);
          showInlineNotice(t("已复制"));
        },
        onScanWorkspace: async (rootPath) => {
          curMg.workspaceBusy = true;
          curMg.error = null;
          render();
          try {
            const files = await invoke<import("./views/museGalleryModal").MuseWorkspaceFileSummaryView[]>(
              "scan_muse_workspace",
              { rootDir: rootPath }
            );
            curMg.workspaceFiles = files;
            curMg.workspaceScanSummary = t("已扫描 {0} 个可读文本/代码文件", files.length);
            const activeChat = snapshot?.activeAccount
              ? (snapshot.cueDirectChats ?? []).find(
                  (c) =>
                    (c.providerId ?? "cue") === snapshot!.activeAccount!.providerId &&
                    c.accountUuid === snapshot!.activeAccount!.uuid
                )
              : undefined;
            const lastAssistantMd =
              [...(activeChat?.messages ?? [])].reverse().find((m) => m.role === "assistant")
                ?.content ?? "";
            if (lastAssistantMd.trim()) {
              curMg.artifacts = await invoke<
                import("./views/museGalleryModal").MuseExtractedArtifactView[]
              >("extract_muse_artifacts", { markdown: lastAssistantMd }).catch(() => []);
            }
          } catch (err) {
            curMg.error = String(err);
          } finally {
            curMg.workspaceBusy = false;
            render();
          }
        },
        onPreviewArtifactDiff: async (rootPath, artifact) => {
          curMg.workspaceBusy = true;
          curMg.error = null;
          render();
          try {
            curMg.diffPreview = await invoke<
              import("./views/museGalleryModal").MuseFileWriteDiffPreviewView
            >("preview_muse_artifact_write", {
              rootDir: rootPath,
              relPath: artifact.relPath,
              content: artifact.content,
            });
          } catch (err) {
            curMg.error = String(err);
          } finally {
            curMg.workspaceBusy = false;
            render();
          }
        },
        onConfirmWriteArtifact: async (rootPath, artifact) => {
          curMg.workspaceBusy = true;
          curMg.error = null;
          render();
          try {
            await invoke("apply_muse_artifact_write", {
              rootDir: rootPath,
              relPath: artifact.relPath,
              content: artifact.content,
            });
            curMg.notice = t("已安全写入：{0}", artifact.relPath);
          } catch (err) {
            curMg.error = String(err);
          } finally {
            curMg.workspaceBusy = false;
            render();
          }
        },
        onChangeApprovalMode: async (mode) => {
          try {
            const res = await invoke<MuseApprovalStateResponse>("set_muse_approval_mode", { mode });
            curMg.approvalMode = res.mode;
            curMg.approvalLogs = res.log ?? curMg.approvalLogs;
            settingsMuseApprovalModeDraft = res.mode;
            if (snapshot) snapshot.settings.museApprovalMode = res.mode;
            curMg.notice = t("已更新 Muse 审批策略");
          } catch (err) {
            curMg.error = String(err);
          }
          render();
        },
        onRefreshApprovalLogs: async () => {
          try {
            const res = await invoke<MuseApprovalStateResponse>("get_muse_approval_state");
            curMg.approvalMode = res.mode;
            curMg.approvalLogs = res.log ?? [];
          } catch {
          }
          render();
        },
        onClose: () => {
          void closeAllWaveEOverlays();
        },
        onStateChange: () => {
          render();
        },
      });
    }
  }
  if (arenaOverlay && loadedArenaView) {
    const arHost = document.querySelector<HTMLElement>(".arena-modal-overlay");
    if (arHost) {
      const curAr = arenaOverlay;
      loadedArenaView.bindArenaViewEvents(arHost, curAr, state, {
        onLayoutChange: (layout) => {
          curAr.layout = layout;
          curAr.panes = loadedArenaView!.createArenaPanesForLayout(
            layout,
            loadedArenaView!.resolveArenaEligibleAccounts(state),
            curAr.panes
          );
          render();
        },
        onSelectAccount: (paneIndex, key) => {
          const p = curAr.panes[paneIndex];
          if (p) p.accountKey = key;
          render();
        },
        onBroadcast: async (prompt, targets, options) => {
          curAr.broadcasting = true;
          curAr.error = null;
          let finalPrompt = prompt;
          if (options.useKnowledgeBase) {
            try {
              const kbBlock = await invoke<string>("search_local_kb", {
                query: prompt,
                topK: 4,
                maxChars: 2400,
              });
              if (kbBlock?.trim()) {
                finalPrompt = `${kbBlock.trim()}\n\n${prompt}`;
              }
            } catch {
            }
          }
          for (const item of targets) {
            const pane = curAr.panes[item.paneIndex];
            if (pane) {
              pane.status = "sending";
              pane.error = null;
            }
          }
          render();
          await Promise.all(
            targets.map(async (item) => {
              const pane = curAr.panes[item.paneIndex];
              if (!pane) return;
              try {
                const nextSnap = await invoke<ManagerSnapshot>("send_direct_message", {
                  providerId: item.key.providerId,
                  uuid: item.key.uuid,
                  content: finalPrompt,
                  attachments: [],
                });
                snapshot = nextSnap;
                const spawned = findDirectAssistantMessage(
                  nextSnap,
                  item.key.providerId,
                  item.key.uuid,
                  null
                );
                const done = await waitForDirectMessageReply(
                  item.key.providerId,
                  item.key.uuid,
                  spawned?.id ?? null,
                  nextSnap,
                  {
                    isCancelled: () => arenaOverlay !== curAr,
                    onProgress: (partial) => {
                      pane.lastReply = partial;
                      pane.updatedAtMs = Date.now();
                      scheduleCoalescedRender();
                    },
                  }
                );
                pane.lastReply = done.content;
                pane.status = done.status;
                pane.error = done.error;
                pane.updatedAtMs = Date.now();
              } catch (err) {
                pane.status = "error";
                pane.error = String(err);
              }
              render();
            })
          );
          curAr.broadcasting = false;
          render();
        },
        onClose: () => {
          void closeAllWaveEOverlays();
        },
        onStateChange: () => {
          render();
        },
      });
    }
  }
  if (batchQueueOverlay && loadedBatchQueueModal) {
    const bqHost = document.querySelector<HTMLElement>(".batch-queue-modal")?.parentElement;
    if (bqHost) {
      const curBq = batchQueueOverlay;
      loadedBatchQueueModal.bindBatchQueueModalEvents(bqHost, curBq, {
        onStartQueue: async (opts) => {
          curBq.running = true;
          curBq.error = null;
          render();
          try {
            const parsed = await invoke<import("./views/batchQueueModal").BatchQueueItemView[]>(
              "parse_batch_tasks",
              { raw: opts.rawInput }
            );
            curBq.items = parsed;
            const enabledSet = new Set(state.providers.filter((p) => p.enabled).map((p) => p.id));
            const slots = state.accounts.filter(
              (a) =>
                enabledSet.has(a.providerId) &&
                a.authState === "authenticated" &&
                a.providerId !== "momo" &&
                (!opts.targetRemarkTag || (a.remark ?? "").trim() === opts.targetRemarkTag)
            );
            if (slots.length === 0) throw new Error(t("暂无可用在线账号"));
            let slotIdx = 0;
            for (const item of curBq.items) {
              if (!curBq.running) break;
              const acc = slots[slotIdx % slots.length];
              slotIdx += 1;
              item.status = "running";
              item.attempts += 1;
              item.assignedSlot = sidebarAccountName(acc);
              render();
              try {
                const nextSnap = await invoke<ManagerSnapshot>("send_direct_message", {
                  providerId: acc.providerId,
                  uuid: acc.uuid,
                  content: item.prompt,
                  attachments: [],
                });
                snapshot = nextSnap;
                const spawned = findDirectAssistantMessage(
                  nextSnap,
                  acc.providerId,
                  acc.uuid,
                  null
                );
                const done = await waitForDirectMessageReply(
                  acc.providerId,
                  acc.uuid,
                  spawned?.id ?? null,
                  nextSnap,
                  {
                    isCancelled: () => !curBq.running || batchQueueOverlay !== curBq,
                    onProgress: (partial) => {
                      item.result = partial;
                      scheduleCoalescedRender();
                    },
                  }
                );
                item.result = done.content;
                item.status = done.status === "error" ? "failed" : "succeeded";
                item.error = done.error;
              } catch (err) {
                item.status = "failed";
                item.error = String(err);
              }
              render();
            }
          } catch (err) {
            curBq.error = String(err);
          } finally {
            curBq.running = false;
            render();
          }
        },
        onStopQueue: async () => {
          curBq.running = false;
          render();
        },
        onExportCsv: async () => {
          const text = await invoke<string>("export_batch_results", {
            items: curBq.items,
            format: "csv",
          });
          const exp = await import("./utils/exportFormats");
          exp.downloadTextFile("agentme-batch-results.csv", text, "text/csv;charset=utf-8");
        },
        onExportMarkdown: async () => {
          const text = await invoke<string>("export_batch_results", {
            items: curBq.items,
            format: "markdown",
          });
          const exp = await import("./utils/exportFormats");
          exp.downloadTextFile("agentme-batch-results.md", text);
        },
        onClose: () => {
          void closeAllWaveEOverlays();
        },
        onStateChange: () => {
          render();
        },
      });
    }
  }
  if (workspaceSwitcherState?.modalOpen && loadedWorkspaceSwitcher) {
    const wsHost = document.querySelector<HTMLElement>(".workspace-editor-modal")?.parentElement;
    if (wsHost) {
      const curWs = workspaceSwitcherState;
      loadedWorkspaceSwitcher.bindWorkspaceEditorModalEvents(wsHost, curWs, {
        onSelectWorkspace: (workspaceId) => {
          curWs.activeWorkspaceId = workspaceId;
          const preset = curWs.presets.find((p) => p.id === workspaceId);
          activeRemarkFilter = preset && preset.accountTags.length > 0 ? preset.accountTags[0] : null;
          void closeAllWaveEOverlays();
        },
        onSavePreset: (preset) => {
          const idx = curWs.presets.findIndex((p) => p.id === preset.id);
          if (idx >= 0) curWs.presets[idx] = preset;
          else curWs.presets.push(preset);
          try {
            localStorage.setItem(WORKSPACES_STORAGE_KEY, JSON.stringify(curWs.presets));
          } catch {
          }
          showInlineNotice(t("已保存工作区预设"));
          render();
        },
        onDeletePreset: (workspaceId) => {
          curWs.presets = curWs.presets.filter((p) => p.id !== workspaceId || p.builtIn);
          if (curWs.activeWorkspaceId === workspaceId) curWs.activeWorkspaceId = "all";
          try {
            localStorage.setItem(WORKSPACES_STORAGE_KEY, JSON.stringify(curWs.presets));
          } catch {
          }
          showInlineNotice(t("已删除工作区预设"));
          render();
        },
        onCloseModal: () => {
          void closeAllWaveEOverlays();
        },
        onStateChange: () => {
          render();
        },
      });
    }
  }
  document.querySelectorAll<HTMLInputElement>("[data-group-mcp-server-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const id = cb.dataset.groupMcpServerId;
      if (!id) return;
      const set = new Set(groupMcpServerIdsDraft);
      if (cb.checked) set.add(id);
      else set.delete(id);
      groupMcpServerIdsDraft = Array.from(set);
      render();
    });
  });
  document.querySelector<HTMLInputElement>("#modal-group-mcp-tools-input")?.addEventListener("input", (ev) => {
    groupMcpAllowedToolsDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  if (mcpClientOverlay && loadedMcpClientModal) {
    const mcpHost = document.querySelector<HTMLElement>(".mcp-client-modal")?.parentElement;
    if (mcpHost) {
      const activeMcpState = mcpClientOverlay;
      loadedMcpClientModal.bindMcpClientModalEvents(mcpHost, activeMcpState, {
        onSaveServer: async (server: McpClientServerRecord) => {
          activeMcpState.saving = true;
          activeMcpState.error = null;
          render();
          try {
            snapshot = await invoke<ManagerSnapshot>("save_mcp_client_server", { server });
            activeMcpState.servers = [...(snapshot.mcpClientServers ?? [])];
            activeMcpState.editingId = null;
            activeMcpState.form = loadedMcpClientModal!.createDefaultMcpClientForm();
            activeMcpState.notice = t("已添加/更新 MCP 服务");
          } catch (err) {
            activeMcpState.error = String(err);
          } finally {
            activeMcpState.saving = false;
            render();
          }
        },
        onDeleteServer: async (serverId: string) => {
          activeMcpState.saving = true;
          activeMcpState.error = null;
          render();
          try {
            snapshot = await invoke<ManagerSnapshot>("delete_mcp_client_server", { serverId });
            activeMcpState.servers = [...(snapshot.mcpClientServers ?? [])];
            if (activeMcpState.editingId === serverId) {
              activeMcpState.editingId = null;
              activeMcpState.form = loadedMcpClientModal!.createDefaultMcpClientForm();
            }
            activeMcpState.notice = t("已删除 MCP 服务");
          } catch (err) {
            activeMcpState.error = String(err);
          } finally {
            activeMcpState.saving = false;
            render();
          }
        },
        onToggleEnabled: async (serverId: string, enabled: boolean) => {
          const srv = activeMcpState.servers.find((s) => s.id === serverId);
          if (!srv) return;
          try {
            snapshot = await invoke<ManagerSnapshot>("save_mcp_client_server", {
              server: { ...srv, enabled },
            });
            activeMcpState.servers = [...(snapshot.mcpClientServers ?? [])];
            render();
          } catch (err) {
            activeMcpState.error = String(err);
            render();
          }
        },
        onTestDiscover: async (serverId: string) => {
          activeMcpState.testingServerId = serverId;
          activeMcpState.error = null;
          render();
          try {
            const tools = await invoke<McpToolInfo[]>("test_mcp_client_server", { serverId });
            activeMcpState.discoveredToolsByServer[serverId] = tools;
            activeMcpState.notice = t("探测完成：发现 {0} 个工具", tools.length);
            const srv = activeMcpState.servers.find((s) => s.id === serverId);
            if (srv) {
              activeMcpState.editingId = srv.id;
              activeMcpState.form = loadedMcpClientModal!.formFromMcpClientServer(srv);
            }
          } catch (err) {
            activeMcpState.error = String(err);
          } finally {
            activeMcpState.testingServerId = null;
            render();
          }
        },
        onImportJson: async (rawJson: string) => {
          activeMcpState.saving = true;
          activeMcpState.importError = null;
          render();
          try {
            snapshot = await invoke<ManagerSnapshot>("import_mcp_client_servers", { rawJson });
            activeMcpState.servers = [...(snapshot.mcpClientServers ?? [])];
            activeMcpState.importOpen = false;
            activeMcpState.importJsonDraft = "";
            activeMcpState.notice = t("已导入 MCP 服务配置");
          } catch (err) {
            activeMcpState.importError = String(err);
          } finally {
            activeMcpState.saving = false;
            render();
          }
        },
        onApproveTool: async (approvalId: string) => {
          try {
            const list = await invoke<McpToolApprovalItem[]>("resolve_mcp_tool_approval", {
              approvalId,
              approve: true,
            });
            activeMcpState.pendingApprovals = list;
            mcpPendingApprovalsCount = list.filter((x) => !x.status || x.status === "pending").length;
            render();
          } catch (err) {
            activeMcpState.error = String(err);
            render();
          }
        },
        onDenyTool: async (approvalId: string) => {
          try {
            const list = await invoke<McpToolApprovalItem[]>("resolve_mcp_tool_approval", {
              approvalId,
              approve: false,
            });
            activeMcpState.pendingApprovals = list;
            mcpPendingApprovalsCount = list.filter((x) => !x.status || x.status === "pending").length;
            render();
          } catch (err) {
            activeMcpState.error = String(err);
            render();
          }
        },
        onClose: () => {
          void closeMcpClientModalOverlay();
        },
        onStateChange: () => {
          render();
        },
      });
    }
  }
  document.querySelector<HTMLTextAreaElement>("#tpl-content-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "prompt-templates") modal.contentDraft = (ev.currentTarget as HTMLTextAreaElement).value;
  });
  document.querySelector("#tpl-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "prompt-templates" || modal.saving) return;
    modal.editingId = null;
    modal.shortcutDraft = "";
    modal.titleDraft = "";
    modal.contentDraft = "";
    tplTagsDraft = "";
    tplPersonaDraft = "";
    modal.error = undefined;
    render();
  });
  document.querySelectorAll<HTMLButtonElement>("[data-edit-tpl-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "prompt-templates" || modal.saving) return;
      const tpl = (state.promptTemplates ?? []).find((t) => t.id === btn.dataset.editTplId);
      if (!tpl) return;
      modal.editingId = tpl.id;
      tplTagsDraft = (tpl.tags ?? []).map((tg) => `#${tg}`).join(" ");
      tplPersonaDraft = tpl.personaPrompt ?? "";
      modal.shortcutDraft = tpl.shortcut;
      modal.titleDraft = tpl.title;
      modal.contentDraft = tpl.content;
      modal.error = undefined;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-delete-tpl-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "prompt-templates" || cur.saving) return;
      const id = btn.dataset.deleteTplId;
      if (!id) return;
      cur.saving = true;
      cur.error = undefined;
      render();
      try {
        snapshot = await invoke<ManagerSnapshot>("delete_prompt_template", { id });
        if (cur.editingId === id) {
          cur.editingId = null;
          cur.shortcutDraft = "";
          cur.titleDraft = "";
          cur.contentDraft = "";
        }
      } catch (err) {
        if (modal === cur) cur.error = String(err);
      } finally {
        if (modal === cur) {
          cur.saving = false;
          render();
        }
      }
    });
  });
  document.querySelector("#tpl-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "prompt-templates" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("save_prompt_template", {
        id: cur.editingId,
        shortcut: cur.shortcutDraft.trim(),
        title: cur.titleDraft.trim(),
        content: cur.contentDraft.trim(),
        tags: parsePromptTagsSimple(tplTagsDraft),
        personaPrompt: tplPersonaDraft.trim() || null,
      });
      if (modal === cur) {
        cur.editingId = null;
        cur.shortcutDraft = "";
        cur.titleDraft = "";
        cur.contentDraft = "";
        tplTagsDraft = "";
        tplPersonaDraft = "";
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const nextTab = btn.dataset.dashTab as "overview" | "metrics" | "tasks" | undefined;
      if (!nextTab || modal.tab === nextTab) return;
      modal.tab = nextTab;
      modal.taskError = null;
      render();
      if (nextTab === "metrics" && !modal.usageMetrics && !modal.metricsLoading) {
        void loadDashboardUsageMetrics(modal);
      }
    });
  });

  document.querySelector("#dash-metrics-refresh-btn")?.addEventListener("click", () => {
    if (modal.kind !== "dashboard") return;
    void loadDashboardUsageMetrics(modal);
  });

  document.querySelector("#dash-task-new-btn")?.addEventListener("click", () => {
    if (modal.kind !== "dashboard") return;
    const enabledSet = new Set(state.providers.filter((p) => p.enabled).map((p) => p.id));
    const firstAcc = state.accounts.find((a) => enabledSet.has(a.providerId));
    const firstExt = (state.externalAgents ?? [])[0];
    const defaultPid: ProviderId = firstAcc
      ? firstAcc.providerId
      : firstExt
        ? (firstExt.kind === "openai_api" ? "api" : "cli")
        : "muse";
    const defaultUuid = firstAcc ? firstAcc.uuid : (firstExt?.id ?? "");
    modal.taskError = null;
    type DashboardTaskForm = NonNullable<Extract<ModalMode, { kind: "dashboard" }>["taskForm"]> & {
      notifyImChannels?: boolean;
    };
    const nextForm: DashboardTaskForm = {
      id: null,
      title: "",
      providerId: defaultPid,
      accountUuid: defaultUuid,
      prompt: "",
      scheduleKind: "daily",
      hour: 9,
      minute: 0,
      everyMins: 60,
      enabled: true,
      autoFailoverOnLimit: true,
      notifyOnFinish: true,
      monitorUrl: null,
      monitorCondition: "",
      notifyImChannels: false,
    };
    modal.taskForm = nextForm;
    render();
  });

  document.querySelector("#dash-task-cancel-btn")?.addEventListener("click", () => {
    if (modal.kind !== "dashboard") return;
    modal.taskForm = null;
    modal.taskError = null;
    render();
  });

  document.querySelector<HTMLInputElement>("#dash-task-title-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.title = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLSelectElement>("#dash-task-account-select")?.addEventListener("change", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      const val = (ev.currentTarget as HTMLSelectElement).value;
      const sepIdx = val.indexOf("::");
      if (sepIdx > 0) {
        modal.taskForm.providerId = val.slice(0, sepIdx) as ProviderId;
        modal.taskForm.accountUuid = val.slice(sepIdx + 2);
      }
    }
  });
  document.querySelector<HTMLSelectElement>("#dash-task-kind-select")?.addEventListener("change", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.scheduleKind = (ev.currentTarget as HTMLSelectElement).value === "interval" ? "interval" : "daily";
      render();
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-hour-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      const n = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.taskForm.hour = Number.isFinite(n) ? Math.min(23, Math.max(0, n)) : 9;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-min-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      const n = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.taskForm.minute = Number.isFinite(n) ? Math.min(59, Math.max(0, n)) : 0;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-every-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      const n = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.taskForm.everyMins = Number.isFinite(n) ? Math.min(10080, Math.max(1, n)) : 60;
    }
  });
  document.querySelector<HTMLTextAreaElement>("#dash-task-prompt-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.prompt = (ev.currentTarget as HTMLTextAreaElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-monitor-url-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.monitorUrl = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-condition-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.monitorCondition = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-failover-chk")?.addEventListener("change", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.autoFailoverOnLimit = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-notify-chk")?.addEventListener("change", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      modal.taskForm.notifyOnFinish = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#dash-task-notify-im-chk")?.addEventListener("change", (ev) => {
    if (modal.kind === "dashboard" && modal.taskForm) {
      (modal.taskForm as NonNullable<typeof modal.taskForm> & { notifyImChannels?: boolean }).notifyImChannels =
        (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector("#dash-task-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "dashboard" || !cur.taskForm) return;
    const tf = cur.taskForm as NonNullable<typeof cur.taskForm> & { notifyImChannels?: boolean };
    const cleanMonitorUrl =
      tf.monitorUrl !== undefined && tf.monitorUrl !== null ? tf.monitorUrl.trim() || null : null;
    const taskPayload: ScheduledTaskRecord = {
      id: tf.id ?? "",
      title: tf.title.trim(),
      providerId: tf.providerId,
      accountUuid: tf.accountUuid,
      prompt: tf.prompt.trim(),
      monitorUrl: cleanMonitorUrl,
      monitorCondition: (tf.monitorCondition ?? "").trim() || null,
      schedule:
        tf.scheduleKind === "daily"
          ? { kind: "daily", hour: tf.hour, minute: tf.minute }
          : { kind: "interval", everyMins: tf.everyMins },
      enabled: tf.enabled,
      autoFailoverOnLimit: tf.autoFailoverOnLimit,
      notifyOnFinish: tf.notifyOnFinish,
      notifyImChannels: Boolean(tf.notifyImChannels),
      createdAtMs: 0,
    };
    try {
      snapshot = await invoke<ManagerSnapshot>("upsert_scheduled_task", { task: taskPayload });
      if (modal === cur) {
        cur.taskForm = null;
        cur.taskError = null;
        render();
      }
    } catch (err) {
      if (modal === cur) {
        cur.taskError = String(err);
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-task-edit]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const tid = btn.dataset.dashTaskEdit;
      const task = (state.scheduledTasks ?? []).find((t) => t.id === tid);
      if (!task) return;
      modal.taskError = null;
      const nextForm: NonNullable<typeof modal.taskForm> & { notifyImChannels?: boolean } = {
        id: task.id,
        title: task.title,
        providerId: task.providerId,
        accountUuid: task.accountUuid,
        prompt: task.prompt,
        monitorUrl: task.monitorUrl ?? (task.accountUuid === "builtin_monitor" ? "" : null),
        monitorCondition: task.monitorCondition ?? "",
        scheduleKind: task.schedule.kind,
        hour: task.schedule.kind === "daily" ? task.schedule.hour : 9,
        minute: task.schedule.kind === "daily" ? task.schedule.minute : 0,
        everyMins: task.schedule.kind === "interval" ? task.schedule.everyMins : 60,
        enabled: task.enabled,
        autoFailoverOnLimit: task.autoFailoverOnLimit,
        notifyOnFinish: task.notifyOnFinish,
        notifyImChannels: Boolean(task.notifyImChannels),
      };
      modal.taskForm = nextForm;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-task-toggle]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "dashboard") return;
      const tid = btn.dataset.dashTaskToggle;
      const task = (state.scheduledTasks ?? []).find((t) => t.id === tid);
      if (!task) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("upsert_scheduled_task", {
          task: { ...task, enabled: !task.enabled },
        });
        if (modal === cur) render();
      } catch (err) {
        if (modal === cur) {
          cur.taskError = String(err);
          render();
        }
      }
    });
  });

  document.querySelector("#dash-monitor-new-btn")?.addEventListener("click", () => {
    if (modal.kind !== "dashboard") return;
    void setModal({
      kind: "bb-monitor",
      title: "",
      url: !isMobilePlatform(state.platform) && builtinBrowserOpen ? builtinBrowserUrlInput : "",
      everyMins: 30,
      notifyIm: false,
      monitorCondition: "",
      saving: false,
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-task-diff]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const tid = btn.dataset.dashTaskDiff;
      if (!tid) return;
      modal.expandedMonitorDiffId = modal.expandedMonitorDiffId === tid ? null : tid;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-task-run]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "dashboard" || cur.taskBusyId) return;
      const tid = btn.dataset.dashTaskRun;
      if (!tid) return;
      cur.taskBusyId = tid;
      cur.taskError = null;
      render();
      try {
        snapshot = await invoke<ManagerSnapshot>("run_scheduled_task_now", { taskId: tid });
      } catch (err) {
        if (modal === cur) {
          cur.taskError = String(err);
        }
      } finally {
        if (modal === cur) {
          cur.taskBusyId = null;
          render();
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-task-delete]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "dashboard") return;
      const tid = btn.dataset.dashTaskDelete;
      if (!tid) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("delete_scheduled_task", { taskId: tid });
        if (modal === cur) {
          cur.taskError = null;
          render();
        }
      } catch (err) {
        if (modal === cur) {
          cur.taskError = String(err);
          render();
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-status]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const next = btn.dataset.dashStatus as "all" | "alerts" | "available" | undefined;
      if (!next) return;
      dashboardStatusFilter = next;
      modal.statusFilter = next;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-dash-provider]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const next = btn.dataset.dashProvider ?? "all";
      dashboardProviderFilter = next;
      modal.providerFilter = next;
      render();
    });
  });
  document.querySelector("#dash-refresh-all-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "dashboard" || cur.refreshingAll) return;
    dashboardRefreshingAll = true;
    cur.refreshingAll = true;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("trigger_quota_sync");
    } catch {
    } finally {
      dashboardRefreshingAll = false;
      if (modal === cur) {
        cur.refreshingAll = false;
        render();
      }
    }
  });
  document.querySelectorAll<HTMLElement>("[data-dash-switch-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pid = btn.dataset.dashSwitchProvider as ProviderId | undefined;
      const uuid = btn.dataset.dashSwitchUuid;
      if (!pid || !uuid) return;
      await setModal({ kind: "none" });
      viewMode = "provider";
      clearUnreadForTarget(unreadKeyForAccount(pid, uuid));
      const ok = await callCommand("switch_account", { providerId: pid, uuid });
      if (ok && isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
        if (usesNativeDirectStage(refreshed)) {
          await setModal({ kind: "cue-auth", providerId: pid, uuid });
        }
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-jump-hit-group]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const gid = btn.dataset.jumpHitGroup;
      const msgId = btn.dataset.jumpMsgId;
      if (!gid || !msgId) return;
      pendingScrollMessageId = msgId;
      desktopSearchQuery = "";
      mobileMessagesQuery = "";
      clearUnreadForTarget(unreadKeyForGroup(gid));
      if (isMobilePlatform(state.platform)) {
        viewMode = "groups";
        mobileGroupListOpen = false;
      }
      await callCommand("select_group_chat", { groupId: gid });
    });
  });
  document.querySelectorAll<HTMLElement>("[data-jump-hit-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pid = btn.dataset.jumpHitProvider as ProviderId | undefined;
      const uuid = btn.dataset.jumpHitUuid;
      const topicId = btn.dataset.jumpHitTopic;
      const msgId = btn.dataset.jumpMsgId;
      if (!pid || !uuid || !msgId) return;
      pendingScrollMessageId = msgId;
      desktopSearchQuery = "";
      mobileMessagesQuery = "";
      clearUnreadForTarget(unreadKeyForAccount(pid, uuid));
      directTopicsOpen = false;
      if (topicId) {
        try {
          snapshot = await invoke<ManagerSnapshot>("switch_direct_chat_topic", {
            providerId: pid,
            uuid,
            topicId,
          });
        } catch {
        }
      }
      await callCommand("switch_account", { providerId: pid, uuid });
      if (isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
        const ext = (snapshot?.externalAgents ?? []).find((e) => e.id === uuid);
        if (usesNativeDirectStage(refreshed) || ext) {
          await setModal({ kind: "cue-auth", providerId: pid, uuid });
        }
      }
    });
  });

  bindChatMessageScrollTracking();
}

function groupModalVisualSignature(s: ManagerSnapshot): string {
  return JSON.stringify({
    selectedProviderId: s.selectedProviderId,
    activeGroupId: s.activeGroupId,
    notice: s.notice,
    conflicts: s.conflicts,
    providers: s.providers.map((p) => [p.id, p.enabled, p.shortName]),
    accounts: s.accounts.map((a) => [
      a.providerId,
      a.uuid,
      a.alias,
      a.authState,
      a.avatarUrl,
      a.cookieExpiresAtMs,
      a.cookieSessionOnly,
    ]),
    accountErrors: s.accountErrors,
    externalAgents: (s.externalAgents ?? []).map((e) => [
      e.id,
      e.kind,
      e.name,
      e.model,
      e.command,
    ]),
    groupChats: s.groupChats.map((g) => {
      const lastMsg = g.messages[g.messages.length - 1];
      return [
        g.id,
        g.name,
        g.members.length,
        g.messages.length,
        lastMsg ? [lastMsg.id, lastMsg.status, lastMsg.content.length] : null,
      ];
    }),
  });
}

function buildGroupMemberAliases(
  state: ManagerSnapshot,
  group: GroupChatRecord,
  precomputedEntries?: Array<{ key: AccountKey; alias: string; providerShort?: string }>
): string[] {
  const entries = precomputedEntries ?? group.members.map((m) => resolveMemberMeta(state, m));
  return Array.from(
    new Set(
      entries.flatMap((m) => {
        const tag = memberProviderTag(m.key.providerId);
        const shortId = m.key.uuid.slice(0, 6);
        const variants = [`${m.alias}(${tag})`, `${tag}:${m.alias}`, m.alias];
        if (m.providerShort && m.providerShort !== tag) {
          variants.unshift(`${m.alias}(${m.providerShort})`);
        }
        if (shortId) {
          variants.unshift(`${m.alias}(${tag}#${shortId})`, `${m.alias}#${shortId}`);
        }
        return variants;
      })
    )
  );
}

const EDITING_MODAL_KINDS = new Set<ModalMode["kind"]>([
  "add",
  "rename",
  "proxy-pool",
  "group-knowledge",
  "external-agents",
  "note-editor",
  "settings",
  "custom-provider",
  "prompt-templates",
]);

let isImeComposing = false;
let deferredFullRenderAfterIme = false;
let deferredRenderWhileHidden = false;
let snapshotRenderRafId: number | null = null;
const pendingStreamDeltas = new Map<string, ChatStreamDeltaEvent>();
let streamPatchRafId: number | null = null;
const pendingMetaPatches = new Map<string, AccountMetaPatchEvent>();
let metaPatchRafId: number | null = null;

function endAccountDragReordering(flushDeferred: boolean): void {
  isAccountDragReordering = false;
  if (flushDeferred && deferredFullRenderAfterDrag) {
    deferredFullRenderAfterDrag = false;
    scheduleCoalescedRender();
  }
}

function scheduleCoalescedRender(): void {
  if (document.hidden) {
    deferredRenderWhileHidden = true;
    return;
  }
  if (isImeComposing) {
    deferredFullRenderAfterIme = true;
    return;
  }
  if (isAccountDragReordering) {
    deferredFullRenderAfterDrag = true;
    return;
  }
  if (snapshotRenderRafId !== null) return;
  snapshotRenderRafId = requestAnimationFrame(() => {
    snapshotRenderRafId = null;
    if (document.hidden) {
      deferredRenderWhileHidden = true;
      return;
    }
    if (isImeComposing) {
      deferredFullRenderAfterIme = true;
      return;
    }
    if (isAccountDragReordering) {
      deferredFullRenderAfterDrag = true;
      return;
    }
    if (!snapshot) return;
    saveScrollPosition();
    render();
    restoreScrollPosition();
  });
}

function flushPendingStreamDeltas(): void {
  streamPatchRafId = null;
  if (!snapshot || pendingStreamDeltas.size === 0) return;
  const entries = Array.from(pendingStreamDeltas.values());
  pendingStreamDeltas.clear();

  for (const evt of entries) {
    if (!isCurrentStreamDelta(snapshot, evt)) continue;
    const msgEl = document.querySelector<HTMLElement>(
      `.group-msg[data-msg-id="${CSS.escape(evt.msgId)}"]`
    );
    if (!msgEl) continue;
    const bubbleEl = msgEl.querySelector<HTMLElement>(".group-bubble.assistant");
    if (!bubbleEl) continue;

    let memberAliases: string[] = [];
    if (evt.kind === "group" && evt.groupId) {
      const grp = snapshot.groupChats.find((g) => g.id === evt.groupId);
      if (grp) {
        memberAliases = buildGroupMemberAliases(snapshot, grp);
      }
    }

    // Partial replies change on every frame. Cache the completed message on regular render.
    const rawStreamHtml = renderMessageTextWithMentions(evt.content, memberAliases, false);
    const activeStreamQuery = evt.kind === "direct" ? directSearchQuery : groupSearchQuery;
    const renderedHtml = highlightSearchMatchesInHtml(rawStreamHtml, activeStreamQuery);
    let textEl = bubbleEl.querySelector<HTMLElement>(".group-msg-text");
    if (!textEl) {
      const pendingEl = bubbleEl.querySelector<HTMLElement>(".group-msg-pending");
      textEl = document.createElement("div");
      textEl.className = "group-msg-text md-rendered";
      if (pendingEl) {
        pendingEl.replaceWith(textEl);
      } else {
        bubbleEl.prepend(textEl);
      }
    }
    textEl.innerHTML = renderedHtml;

    const scrollEl = msgEl.closest<HTMLElement>(".group-messages[data-chat-scroll-key]");
    if (scrollEl) {
      const scrollKey = scrollEl.dataset.chatScrollKey;
      const atBottom = scrollKey ? (chatScrollStates[scrollKey]?.atBottom ?? true) : true;
      if (atBottom) {
        setChatScrollTopProgrammatically(scrollEl, scrollEl.scrollHeight, true);
      }
    }
  }
}

function scheduleStreamDeltaPatch(evt: ChatStreamDeltaEvent): void {
  pendingStreamDeltas.set(evt.msgId, evt);
  if (streamPatchRafId !== null) return;
  streamPatchRafId = requestAnimationFrame(flushPendingStreamDeltas);
}

function flushPendingMetaPatches(): void {
  metaPatchRafId = null;
  if (!snapshot || pendingMetaPatches.size === 0) return;
  const patches = Array.from(pendingMetaPatches.values());
  pendingMetaPatches.clear();

  if (modal.kind === "dashboard" || modal.kind === "rename" ||
      (modal.kind === "none" && isMobilePlatform(snapshot.platform) &&
        (mobileTab === "contacts" || mobileMessagesQuery.trim()))) {
    scheduleCoalescedRender();
    return;
  }

  const dashboard = document.querySelector<HTMLElement>("#open-dashboard-btn[data-alert-count]");
  let needsFullRender = false;
  if (dashboard && modal.kind === "none") {
    const count = countDashboardAlerts(snapshot);
    const previous = Number(dashboard.dataset.alertCount);
    // The quick action uses a dot. The other dashboard buttons show the number.
    needsFullRender = dashboard.classList.contains("wx-quick-action-btn")
      ? (count > 0) !== (previous > 0)
      : count !== previous;
  }
  for (const patch of patches) {
    const acc = snapshot.accounts.find(
      (a) => a.providerId === patch.providerId && a.uuid === patch.accountUuid
    );
    if (!acc) continue;

    const presence = resolveAccountPresence(snapshot, acc);
    const readiness = resolveAccountReadinessPip(snapshot, acc);
    const quotaState = resolveQuotaState(acc);
    const sidebarQuota = buildSidebarQuotaSummary(acc, presence, quotaState);
    const displayName = sidebarAccountName(acc);
    const isAlertSub = presence.state === "offline" || presence.state === "limited";

    const rows = document.querySelectorAll<HTMLElement>(
      `.wx-chat-row[data-provider-id="${CSS.escape(acc.providerId)}"][data-switch-uuid="${CSS.escape(acc.uuid)}"]`
    );
    rows.forEach((row) => {
      row.classList.toggle("is-limited", presence.state === "limited");
      const nameEl = row.querySelector<HTMLElement>(".wx-chat-name");
      if (nameEl && nameEl.textContent !== displayName) {
        nameEl.textContent = displayName;
        nameEl.title = displayName;
      }

      const avatarBox = row.querySelector<HTMLElement>(".wx-chat-avatar");
      if (avatarBox) {
        avatarBox.classList.toggle("warn", isAlertSub);
        const av = resolveAccountAvatarUrl(acc);
        const curImg = avatarBox.querySelector<HTMLImageElement>(":scope > img.wx-avatar-img");
        const curTxt = avatarBox.querySelector<HTMLElement>(
          ":scope > span:not(.wx-micro-badge):not(.wx-unread-badge):not(.wx-presence-dot)"
        );
        if (av) {
          if (curImg) {
            if (curImg.getAttribute("src") !== av) curImg.setAttribute("src", av);
          } else {
            const img = document.createElement("img");
            img.className = "wx-avatar-img";
            img.alt = "";
            img.draggable = false;
            img.src = av;
            if (curTxt) curTxt.replaceWith(img);
            else avatarBox.prepend(img);
          }
        } else if (curImg) {
          const span = document.createElement("span");
          span.textContent = computeAvatarText(acc);
          curImg.replaceWith(span);
        } else if (curTxt) {
          const fallbackTxt = computeAvatarText(acc);
          if (curTxt.textContent !== fallbackTxt) curTxt.textContent = fallbackTxt;
        }

        const pipEl = avatarBox.querySelector<HTMLElement>(":scope > .wx-presence-dot");
        const pipHtml = renderReadinessPip(readiness);
        if (pipHtml) {
          const pipWrap = document.createElement("div");
          pipWrap.innerHTML = pipHtml;
          const nextPip = pipWrap.firstElementChild;
          if (nextPip) {
            if (pipEl) {
              pipEl.replaceWith(nextPip);
            } else {
              const unreadEl = avatarBox.querySelector<HTMLElement>(":scope > .wx-unread-badge");
              if (unreadEl) unreadEl.insertAdjacentElement("beforebegin", nextPip);
              else avatarBox.appendChild(nextPip);
            }
          }
        } else if (pipEl) {
          pipEl.remove();
        }
      }

      const delBtn = row.querySelector<HTMLElement>(".wx-chat-del-btn");
      if (delBtn) {
        delBtn.classList.toggle("always-show", presence.state === "offline");
      }

      const caption = row.classList.contains("wx-mob-chat-row") ? row.querySelector<HTMLElement>(".wx-mob-caption") : null;
      if (caption) {
        const lightweight = usesNativeDirectStage(acc);
        const preview = row.querySelector<HTMLElement>(".wx-chat-preview");
        // 登录态变化会增减操作按钮，需重新绑定事件。常规用量更新只替换行内信息。
        const wasOffline = Boolean(row.querySelector(".wx-mob-del-btn"));
        const wasLightweight = Boolean(row.querySelector(".wx-mode-icon-badge.proto"));
        if (wasOffline !== (presence.state === "offline") || wasLightweight !== lightweight) {
          needsFullRender = true;
        } else {
          caption.innerHTML = renderMobileQuotaCaption(sidebarQuota, Boolean(preview), lightweight);
          if (preview && presence.state === "offline") {
            const error = patch.pageError;
            preview.textContent = error ? tBackend(error) : t("登录态失效，请重登");
          }
        }
      }

      const orbHtml = renderQuotaOrb(acc, sidebarQuota, "row");
      const orbCol = row.querySelector<HTMLElement>(".wx-chat-orb-col");
      if (orbHtml) {
        if (orbCol) {
          orbCol.innerHTML = orbHtml;
        } else {
          const nextCol = document.createElement("div");
          nextCol.className = "wx-chat-orb-col";
          nextCol.innerHTML = orbHtml;
          row.appendChild(nextCol);
        }
      } else if (orbCol) {
        orbCol.remove();
      }
    });

    const isActiveDesktopAccount =
      !isMobilePlatform(snapshot.platform) &&
      viewMode === "provider" &&
      snapshot.activeAccount?.providerId === acc.providerId &&
      snapshot.activeAccount?.uuid === acc.uuid;
    if (isActiveDesktopAccount) {
      if (canShowDesktopDrawer()) {
        needsFullRender = true;
      } else {
        const hdr = document.querySelector<HTMLElement>(".wx-stage-header, .wx-direct-header");
        if (hdr) {
          const titleEl = hdr.querySelector<HTMLElement>(".wx-stage-title, .cue-direct-name");
          if (titleEl && titleEl.textContent !== displayName) {
            titleEl.textContent = displayName;
          }
          const hdrPip = hdr.querySelector<HTMLElement>(".wx-hdr-presence");
          if (hdrPip) {
            hdrPip.className = `wx-hdr-presence ${presence.state}`;
            hdrPip.title = presence.label;
          }
          const orbWrap = hdr.querySelector<HTMLElement>(".wx-stage-quota-orb-wrap");
          const limited = hdr.querySelector(".wx-limit-switch-btn, .wx-stage-quota-pill.critical");
          if ((presence.state === "limited") !== Boolean(limited)) {
            needsFullRender = true;
          } else if (presence.state !== "limited" && orbWrap && sidebarQuota) {
            if (orbWrap.hasAttribute("title")) orbWrap.title = sidebarQuota.title;
            orbWrap.innerHTML = `${renderQuotaOrb(acc, sidebarQuota, "mini")}<span class="wx-stage-quota-label">${escapeHtml(sidebarQuota.wideText)}</span>`;
          } else if (presence.state !== "limited" && Boolean(orbWrap) !== Boolean(sidebarQuota)) {
            needsFullRender = true;
          }
        }
      }
    }

    const drawerAvatarSelector = `.wx-drawer-grid-item[data-provider-id="${CSS.escape(acc.providerId)}"][data-switch-uuid="${CSS.escape(acc.uuid)}"] .wx-drawer-grid-avatar`;
    document.querySelectorAll<HTMLElement>(drawerAvatarSelector).forEach((drawerAvatar) => {
      const pipEl = drawerAvatar.querySelector<HTMLElement>(":scope > .wx-presence-dot");
      const pipHtml = renderReadinessPip(readiness);
      if (pipHtml) {
        const pipWrap = document.createElement("div");
        pipWrap.innerHTML = pipHtml;
        const nextPip = pipWrap.firstElementChild;
        if (nextPip) {
          if (pipEl) pipEl.replaceWith(nextPip);
          else drawerAvatar.appendChild(nextPip);
        }
      } else if (pipEl) {
        pipEl.remove();
      }
    });
  }

  if (builtinBrowserOpen && patches.some(p => p.providerId === "muse" &&
    musePluginStatus?.tabActivities?.some(item => item.accountUuid === p.accountUuid))) {
    patchMuseActivities();
  }
  if (needsFullRender) {
    scheduleCoalescedRender();
  } else if (activeQuotaHoverKey && patches.some((p) => activeQuotaHoverKey === `${p.providerId}:${p.accountUuid}`)) {
    refreshActiveQuotaHover();
  }
}

function scheduleMetaPatch(evt: AccountMetaPatchEvent): void {
  pendingMetaPatches.set(`${evt.providerId}:${evt.accountUuid}`, evt);
  if (metaPatchRafId !== null) return;
  metaPatchRafId = requestAnimationFrame(flushPendingMetaPatches);
}

async function bootstrap(): Promise<void> {
  // Wave B standalone entry modes: floating-ball & quick-ask mount lightweight hosts without booting the full app shell
  const entryMode = new URLSearchParams(window.location.search).get("mode");
  if (entryMode === "floating-ball") {
    applyTheme();
    await ensureLocaleLoaded();
    const fbRoot = document.querySelector<HTMLElement>("#app");
    if (fbRoot) {
      const { mountFloatingBallHost } = await import("./views/floatingBall");
      await mountFloatingBallHost(fbRoot);
    }
    return;
  }
  if (entryMode === "quick-ask") {
    applyTheme();
    await ensureLocaleLoaded();
    const qaRoot = document.querySelector<HTMLElement>("#app");
    if (qaRoot) {
      const { mountQuickAskHost } = await import("./views/quickAskModal");
      await mountQuickAskHost(qaRoot);
    }
    return;
  }

  // 冷启动瞬间先回填上一次桌面侧栏骨架，避免首帧白屏闪烁
  try {
    const rawCold = localStorage.getItem(COLD_SHELL_CACHE_KEY);
    if (rawCold) {
      const parsed = JSON.parse(rawCold) as { platform?: unknown; html?: unknown };
      if (
        typeof parsed.platform === "string" &&
        typeof parsed.html === "string" &&
        parsed.html.length > 0 &&
        parsed.html.length <= 48_000
      ) {
        document.documentElement.dataset.platform = parsed.platform;
        applyTheme();
        const appRoot = document.querySelector<HTMLElement>("#app");
        if (appRoot && !appRoot.innerHTML.trim()) {
          appRoot.innerHTML = parsed.html;
        }
      }
    }
  } catch {
    // ignore storage parse error
  }

  document.addEventListener("compositionstart", () => {
    isImeComposing = true;
  });
  document.addEventListener("compositionend", () => {
    isImeComposing = false;
    if (deferredFullRenderAfterIme) {
      deferredFullRenderAfterIme = false;
      scheduleCoalescedRender();
    }
  });

  // 顶层高频列表/消息按钮事件委托（避免每次 rerender 为每条消息重复绑定监听器）
  document.addEventListener("click", (ev) => {
    const target = ev.target instanceof Element ? ev.target : null;
    if (!target) return;

    const loadMoreBtn = target.closest<HTMLElement>("[data-chat-load-more]");
    if (loadMoreBtn) {
      const key = loadMoreBtn.dataset.chatLoadMore;
      if (!key) return;
      const msgContainer = loadMoreBtn.closest<HTMLElement>(".group-messages[data-chat-scroll-key]");
      if (!msgContainer) return;
      const visibleCount = msgContainer.querySelectorAll(".group-msg[data-msg-id], .group-compare-card[data-msg-id]").length;
      setChatScrollTopProgrammatically(msgContainer, msgContainer.scrollTop, false);
      setChatRenderLimit(key, Math.max(getChatRenderLimit(key), visibleCount) + CHAT_WINDOW_PAGE_SIZE);
      rerenderPreservingScroll();
      return;
    }

    // Wave 2 in-place DOM patch toggles (zero full shell rerender!)
    const collapseMsgBtn = target.closest<HTMLButtonElement>("[data-toggle-collapse-msg]");
    if (collapseMsgBtn) {
      const mid = collapseMsgBtn.dataset.toggleCollapseMsg;
      if (!mid) return;
      const wrap = collapseMsgBtn.closest<HTMLElement>(".md-collapsible");
      const nowExpanded = !expandedMessageIds.has(mid);
      if (nowExpanded) expandedMessageIds.add(mid);
      else expandedMessageIds.delete(mid);
      if (wrap) {
        wrap.classList.toggle("is-expanded", nowExpanded);
        wrap.classList.toggle("is-collapsed", !nowExpanded);
        collapseMsgBtn.setAttribute("aria-expanded", String(nowExpanded));
        collapseMsgBtn.textContent = nowExpanded ? t("收起") : t("展开全部");
        const metaEl = wrap.querySelector<HTMLElement>(".md-collapsible-meta");
        if (metaEl) metaEl.hidden = nowExpanded;
      }
      return;
    }

    const artifactToggleBtn = target.closest<HTMLButtonElement>("[data-artifact-toggle]");
    if (artifactToggleBtn) {
      const block = artifactToggleBtn.closest<HTMLElement>(".md-code-block.has-artifact");
      const pre = block?.querySelector<HTMLElement>("pre.md-pre");
      const preview = block?.querySelector<HTMLElement>(".md-artifact-preview");
      if (block && pre && preview) {
        const showPreview = preview.hidden;
        preview.hidden = !showPreview;
        pre.hidden = showPreview;
        artifactToggleBtn.setAttribute("aria-pressed", String(showPreview));
        artifactToggleBtn.textContent = showPreview ? t("源码") : t("预览");
      }
      return;
    }

    const artifactSaveBtn = target.closest<HTMLButtonElement>("[data-save-artifact-note]");
    if (artifactSaveBtn) {
      const kind = artifactSaveBtn.dataset.saveArtifactNote || "code";
      const block = artifactSaveBtn.closest<HTMLElement>(".md-code-block");
      const rawCode = block?.querySelector("pre.md-pre code")?.textContent?.trim() ?? "";
      if (!rawCode) return;
      void invoke<ManagerSnapshot>("upsert_note", {
        id: null,
        title: `${kind.toUpperCase()} · ${formatShortTime(Date.now())}`,
        content: `\`\`\`${kind}\n${rawCode}\n\`\`\``,
        tags: [kind, "artifact"],
        pinned: false,
        sourceLabel: kind.toUpperCase(),
      })
        .then((nextSnap) => {
          snapshot = nextSnap;
          showInlineNotice(t("已将产物保存到笔记本"));
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    const compareCollapseBtn = target.closest<HTMLButtonElement>("[data-compare-collapse-msg]");
    if (compareCollapseBtn) {
      const mid = compareCollapseBtn.dataset.compareCollapseMsg;
      if (!mid) return;
      const card = compareCollapseBtn.closest<HTMLElement>(".group-compare-card");
      const nowCollapsed = !collapsedCompareCardIds.has(mid);
      if (nowCollapsed) collapsedCompareCardIds.add(mid);
      else collapsedCompareCardIds.delete(mid);
      if (card) {
        card.classList.toggle("is-collapsed", nowCollapsed);
        compareCollapseBtn.textContent = nowCollapsed ? t("展开卡片") : t("收起卡片");
      }
      return;
    }

    const compareToggleBtn = target.closest<HTMLButtonElement>("[data-group-toggle-compare]");
    if (compareToggleBtn) {
      const gid = compareToggleBtn.dataset.groupToggleCompare;
      if (!gid) return;
      groupCompareModeByGroup.set(gid, !Boolean(groupCompareModeByGroup.get(gid)));
      rerenderPreservingScroll();
      return;
    }

    const stopRoundBtn = target.closest<HTMLButtonElement>("[data-group-stop-round]");
    if (stopRoundBtn) {
      const gid = stopRoundBtn.dataset.groupStopRound;
      if (!gid) return;
      stopRoundBtn.disabled = true;
      void invoke<ManagerSnapshot>("cancel_group_message", { groupId: gid, messageId: null })
        .then((nextSnap) => {
          snapshot = nextSnap;
          showInlineNotice(t("已停止本轮回复"));
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    const stopGroupMsgBtn = target.closest<HTMLButtonElement>("[data-group-stop-msg]");
    if (stopGroupMsgBtn) {
      const gid = stopGroupMsgBtn.dataset.groupStopGroup;
      const mid = stopGroupMsgBtn.dataset.groupStopMsg;
      if (!gid || !mid) return;
      stopGroupMsgBtn.disabled = true;
      void invoke<ManagerSnapshot>("cancel_group_message", { groupId: gid, messageId: mid })
        .then((nextSnap) => {
          snapshot = nextSnap;
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    const adoptCtxBtn = target.closest<HTMLButtonElement>("[data-adopt-group-conclusion-ctx]");
    if (adoptCtxBtn && snapshot) {
      const gid = adoptCtxBtn.dataset.adoptGroupConclusionCtx;
      const mid = adoptCtxBtn.dataset.adoptMsgId;
      const grp = snapshot.groupChats.find((g) => g.id === gid);
      const msg = grp?.messages.find((m) => m.id === mid);
      if (!grp || !msg?.content?.trim()) return;
      const senderName = resolveGroupMessageSenderName(snapshot, msg);
      const snippet = `【${senderName} 结论】\n${msg.content.trim()}`;
      void invoke<ManagerSnapshot>("append_group_shared_context", { groupId: grp.id, snippet })
        .then((nextSnap) => {
          snapshot = nextSnap;
          showInlineNotice(t("已采纳为群聊共享结论"));
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    const adoptNoteBtn = target.closest<HTMLButtonElement>("[data-adopt-group-conclusion-note]");
    if (adoptNoteBtn && snapshot) {
      const gid = adoptNoteBtn.dataset.adoptGroupConclusionNote;
      const mid = adoptNoteBtn.dataset.adoptMsgId;
      const grp = snapshot.groupChats.find((g) => g.id === gid);
      const msg = grp?.messages.find((m) => m.id === mid);
      if (!grp || !msg?.content?.trim()) return;
      const senderName = resolveGroupMessageSenderName(snapshot, msg);
      void invoke<ManagerSnapshot>("upsert_note", {
        id: null,
        title: `${grp.name} · ${senderName}`,
        content: msg.content.trim(),
        tags: [grp.name],
        pinned: false,
        sourceLabel: `${grp.name} · ${senderName}`,
      })
        .then((nextSnap) => {
          snapshot = nextSnap;
          showInlineNotice(t("已收藏到笔记本"));
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    const handoffBtn = target.closest<HTMLButtonElement>("[data-quota-handoff-to-uuid]");
    if (handoffBtn && snapshot) {
      const fromPid = handoffBtn.dataset.quotaHandoffFromProvider as ProviderId | undefined;
      const fromUuid = handoffBtn.dataset.quotaHandoffFromUuid;
      const toPid = handoffBtn.dataset.quotaHandoffToProvider as ProviderId | undefined;
      const toUuid = handoffBtn.dataset.quotaHandoffToUuid;
      if (!fromPid || !fromUuid || !toPid || !toUuid) return;
      const handoverText = buildDirectHandoverContext(snapshot, { providerId: fromPid, uuid: fromUuid });
      const targetKey = `${toPid}:${toUuid}`;
      const existingDraft = (cueDirectDrafts[targetKey] ?? "").trim();
      if (handoverText) {
        cueDirectDrafts[targetKey] = existingDraft
          ? `${handoverText}\n\n${existingDraft}`
          : handoverText;
      }
      const targetAcc = snapshot.accounts.find((a) => a.providerId === toPid && a.uuid === toUuid);
      const targetLabel = targetAcc ? sidebarAccountName(targetAcc) : toUuid.slice(0, 6);
      viewMode = "provider";
      desktopTab = "chats";
      void callCommand("switch_account", { providerId: toPid, uuid: toUuid }, null).then(async () => {
        if (snapshot && isMobilePlatform(snapshot.platform)) {
          await setModal({ kind: "cue-auth", providerId: toPid, uuid: toUuid });
        }
        showInlineNotice(t("已携带前序对话切至「{0}」，可直接发送继续", targetLabel));
        requestAnimationFrame(() => {
          const input = document.querySelector<HTMLTextAreaElement>("#cue-direct-input");
          if (input) {
            input.focus();
            input.setSelectionRange(input.value.length, input.value.length);
          }
        });
      });
      return;
    }

    const gsHitBtn = target.closest<HTMLElement>("[data-gs-kind]");
    if (gsHitBtn) {
      void jumpToGlobalSearchHit(gsHitBtn.dataset);
      return;
    }

    const openHcBtn = target.closest<HTMLElement>("[data-open-health-check-uuid]");
    if (openHcBtn) {
      const pid = openHcBtn.dataset.openHealthCheckProvider as ProviderId | undefined;
      const uuid = openHcBtn.dataset.openHealthCheckUuid;
      if (pid && uuid) {
        void openHealthCheckModal(pid, uuid);
      }
      return;
    }

    if (
      healthCheckOverlay &&
      (target.closest("#health-check-close-btn") ||
        (target.closest("#modal-cancel-btn") && target.closest(".health-check-modal")) ||
        (target.classList.contains("modal-backdrop") && !healthCheckOverlay.running))
    ) {
      void closeHealthCheckModal();
      return;
    }

    const rerunHcBtn = target.closest<HTMLButtonElement>("#health-check-rerun-btn");
    if (rerunHcBtn && healthCheckOverlay && !healthCheckOverlay.running) {
      void runHealthCheckIntoOverlay(healthCheckOverlay.providerId, healthCheckOverlay.uuid);
      return;
    }

    const hcFixBtn = target.closest<HTMLButtonElement>("[data-health-fix]");
    if (hcFixBtn && snapshot) {
      const action = hcFixBtn.dataset.healthFix as HealthCheckSuggestedAction | undefined;
      const pid = hcFixBtn.dataset.healthProvider as ProviderId | undefined;
      const uuid = hcFixBtn.dataset.healthUuid;
      if (!action || !pid || !uuid) return;
      const acc = snapshot.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
      void (async () => {
        if (action === "switch_node") {
          if (acc?.proxyPoolId) {
            try {
              snapshot = await invoke<ManagerSnapshot>("rename_account", {
                providerId: pid,
                uuid,
                alias: "",
                timezone: null,
                proxyUrl: null,
                proxyPoolId: acc.proxyPoolId,
                proxyPoolNodeId: "",
                proxyViaRelay: Boolean(acc.proxyViaRelay),
              });
              showInlineNotice(t("已切换至代理池智能优选节点，正在重新体检…"));
              await runHealthCheckIntoOverlay(pid, uuid);
            } catch (err) {
              showInlineNotice(tBackend(String(err)));
            }
          } else {
            await closeHealthCheckModal();
            if (latestModalOpeners) await latestModalOpeners.openProxyPool(undefined, true);
          }
          return;
        }
        if (action === "restore_vault") {
          try {
            await invoke("run_persistent_keep_alive_now");
            showInlineNotice(t("已触发保险库保活恢复，正在重新体检…"));
            await runHealthCheckIntoOverlay(pid, uuid);
          } catch (err) {
            showInlineNotice(tBackend(String(err)));
          }
          return;
        }
        if (action === "refresh_quota") {
          try {
            if (pid === "cue") {
              snapshot = await invoke<ManagerSnapshot>("refresh_cue_account_status", { uuid });
            } else {
              await invoke("trigger_quota_sync");
            }
            showInlineNotice(t("已刷新额度，正在重新体检…"));
            await runHealthCheckIntoOverlay(pid, uuid);
          } catch (err) {
            showInlineNotice(tBackend(String(err)));
          }
          return;
        }
        if (action === "relogin") {
          const isHarkOAuthWaiting = pid === "hark" && snapshot?.harkBrowserWaitingUuid === uuid;
          await closeHealthCheckModal();
          try {
            if (pid === "cue") {
              snapshot = await invoke<ManagerSnapshot>("start_cue_browser_login", { uuid });
            } else if (pid === "dot") {
              snapshot = await invoke<ManagerSnapshot>("start_dot_browser_login", { uuid });
            } else if (isHarkOAuthWaiting) {
              snapshot = await invoke<ManagerSnapshot>("reopen_hark_browser_login", { uuid });
            } else {
              await callCommand("switch_account", { providerId: pid, uuid }, null);
            }
            showInlineNotice(
              t("已切换到「{0}」进行重新登录", acc ? sidebarAccountName(acc) : pid)
            );
            rerenderPreservingScroll();
          } catch (err) {
            showInlineNotice(tBackend(String(err)));
          }
        }
      })();
      return;
    }

    if (
      target.closest("#desktop-memory-release-btn") ||
      target.closest("#dash-memory-release-btn")
    ) {
      void releaseIdleDesktopWebviewsAction();
      return;
    }

    const onboardBtn = target.closest<HTMLElement>("[data-onboarding-action]");
    if (onboardBtn && snapshot) {
      const act = onboardBtn.dataset.onboardingAction;
      if (act === "sync") {
        if (latestModalOpeners) {
          void latestModalOpeners.openSync();
        } else {
          document.querySelector<HTMLButtonElement>("#sync-btn")?.click();
        }
      } else if (act === "pools") {
        if (!isMobilePlatform(snapshot.platform)) {
          desktopTab = "pools";
          render();
        } else if (latestModalOpeners) {
          void latestModalOpeners.openProxyPool(undefined, true);
        }
      } else if (act === "dashboard") {
        if (latestModalOpeners) void latestModalOpeners.openDashboard("overview", true);
      } else if (act === "add-account") {
        const defaultProv = snapshot.providers.find((p) => p.enabled)?.id ?? snapshot.selectedProviderId;
        void openAddModalForProvider(defaultProv);
      }
      return;
    }

    const meQuickBtn = target.closest<HTMLElement>("[data-me-quick]");
    if (meQuickBtn) {
      const act = meQuickBtn.dataset.meQuick;
      if (act === "sync") document.querySelector<HTMLButtonElement>("#sync-btn")?.click();
      else if (act === "dashboard") document.querySelector<HTMLButtonElement>("#open-dashboard-btn")?.click();
      else if (act === "notes") document.querySelector<HTMLButtonElement>("#open-notes-mobile-btn")?.click();
      else if (act === "pools") document.querySelector<HTMLButtonElement>("#proxy-pool-btn")?.click();
      else if (act === "settings") document.querySelector<HTMLButtonElement>("#settings-btn")?.click();
      return;
    }

    // Wave B delegated actions (Pin Top, Quick Ask, Clip WebView, Multi-format Export, Mobile Share Sheet)
    if (target.closest("#desktop-pin-top-btn")) {
      const next = !mainWindowAlwaysOnTop;
      void invoke<boolean>("set_main_window_always_on_top", { enabled: next })
        .then((res) => {
          mainWindowAlwaysOnTop = Boolean(res);
          showInlineNotice(mainWindowAlwaysOnTop ? t("已置顶窗口") : t("已取消窗口置顶"));
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    if (target.closest("#desktop-quick-ask-btn")) {
      void invoke("open_quick_ask_window", {
        initialPrompt: null,
        autoReadClipboard: false,
      }).catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    if (target.closest("[data-open-chrome-profile]")) {
      desktopQuickMenuOpen = false;
      void openChromeProfileModalOverlay();
      return;
    }

    const openMgBtn = target.closest<HTMLElement>("[data-open-muse-gallery]");
    if (openMgBtn) {
      desktopQuickMenuOpen = false;
      const tab = (openMgBtn.dataset.openMuseGallery || "gallery") as "gallery" | "workspace" | "approval";
      void openMuseGalleryModalOverlay(tab);
      return;
    }

    if (target.closest("[data-open-arena]")) {
      desktopQuickMenuOpen = false;
      void openArenaModalOverlay();
      return;
    }

    if (target.closest("[data-open-batch-queue]")) {
      desktopQuickMenuOpen = false;
      void openBatchQueueModalOverlay();
      return;
    }

    if (target.closest("[data-capture-region-ask]")) {
      desktopQuickMenuOpen = false;
      void triggerRegionScreenshotQuickAsk();
      return;
    }

    if (target.closest("[data-open-workspace-editor]")) {
      desktopQuickMenuOpen = false;
      void openWorkspaceEditorOverlay();
      return;
    }

    const clipBtn = target.closest<HTMLElement>("[data-clip-webview-uuid]");
    if (clipBtn) {
      const pid = clipBtn.dataset.clipWebviewProvider;
      const uuid = clipBtn.dataset.clipWebviewUuid;
      if (!pid || !uuid) return;
      void invoke<ManagerSnapshot>("clip_active_webview_to_note", {
        providerId: pid,
        uuid,
        title: null,
      })
        .then((nextSnap) => {
          snapshot = nextSnap;
          showInlineNotice(t("已将当前网页剪藏至笔记本"));
          rerenderPreservingScroll();
        })
        .catch((err) => showInlineNotice(tBackend(String(err))));
      return;
    }

    if (target.closest("#group-export-menu-btn")) {
      ev.stopPropagation();
      openExportMenuKind = openExportMenuKind === "group" ? null : "group";
      rerenderPreservingScroll();
      return;
    }

    const exportChatBtn = target.closest<HTMLElement>("[data-export-chat-fmt]");
    if (exportChatBtn && snapshot) {
      const fmt = exportChatBtn.dataset.exportChatFmt as "md" | "pdf" | "png" | undefined;
      const scope = exportChatBtn.dataset.exportChatScope;
      openExportMenuKind = null;
      rerenderPreservingScroll();
      if (!fmt) return;
      if (scope === "group" && snapshot.activeGroupId) {
        const grp = snapshot.groupChats.find((g) => g.id === snapshot!.activeGroupId);
        if (grp && grp.messages.length > 0) {
          void runMultiFormatChatExport(fmt, grp.name, grp.messages, t("群聊")).catch((err) =>
            showInlineNotice(tBackend(String(err)))
          );
        }
      } else if (scope === "direct" && snapshot.activeAccount) {
        const activeKey = snapshot.activeAccount;
        const chat = (snapshot.cueDirectChats ?? []).find(
          (c) => (c.providerId ?? "cue") === activeKey.providerId && c.accountUuid === activeKey.uuid
        );
        const acc = findAccountRecord(snapshot, activeKey);
        const ext = findExternalAgent(snapshot, activeKey);
        const name = acc ? sidebarAccountName(acc) : ext?.name ?? activeKey.providerId;
        if (chat && chat.messages.length > 0) {
          void runMultiFormatChatExport(fmt, `${name}`, chat.messages, activeKey.providerId).catch((err) =>
            showInlineNotice(tBackend(String(err)))
          );
        }
      }
      return;
    }

    const noteExportBtn = target.closest<HTMLElement>("[data-note-export-fmt]");
    if (noteExportBtn) {
      const fmt = noteExportBtn.dataset.noteExportFmt as "pdf" | "png" | undefined;
      const noteId = noteExportBtn.dataset.noteExportId;
      if (fmt && noteId) {
        void runNoteMultiFormatExport(noteId, fmt).catch((err) =>
          showInlineNotice(tBackend(String(err)))
        );
      }
      return;
    }

    if (openExportMenuKind && !target.closest(".export-menu-wrap")) {
      openExportMenuKind = null;
      rerenderPreservingScroll();
    }

    const shareActionBtn = target.closest<HTMLElement>("[data-mobile-share-action]");
    if (shareActionBtn && mobileShareOverlay && snapshot) {
      const act = shareActionBtn.dataset.mobileShareAction;
      const payload = mobileShareOverlay.payload;
      const combined = [payload.title, payload.url, payload.text].filter(Boolean).join("\n\n").trim();
      if (act === "close") {
        mobileShareOverlay = null;
        render();
        return;
      }
      if (act === "note") {
        mobileShareOverlay = null;
        render();
        void invoke<ManagerSnapshot>("upsert_note", {
          id: null,
          title: (payload.title || payload.text || t("收到分享内容")).trim().slice(0, 48),
          content: combined,
          tags: ["分享"],
          pinned: false,
          sourceLabel: payload.url || "Share",
        })
          .then((nextSnap) => {
            snapshot = nextSnap;
            showInlineNotice(t("已将分享内容保存到笔记本"));
            rerenderPreservingScroll();
          })
          .catch((err) => showInlineNotice(tBackend(String(err))));
        return;
      }
      const selectEl = document.querySelector<HTMLSelectElement>("#mobile-share-target-select");
      const chosen = selectEl?.value || mobileShareOverlay.selectedTargetKey;
      const sep = chosen.indexOf("::");
      let targetPid = sep > 0 ? chosen.slice(0, sep) : "";
      let targetUuid = sep > 0 ? chosen.slice(sep + 2) : "";
      if (!targetPid || !targetUuid) {
        const best = snapshot.accounts.find(
          (a) => a.authState === "authenticated" && a.providerId !== "momo"
        );
        if (best) {
          targetPid = best.providerId;
          targetUuid = best.uuid;
        }
      }
      mobileShareOverlay = null;
      render();
      if (!targetPid || !targetUuid) return;
      const draftKey = `${targetPid}:${targetUuid}`;
      cueDirectDrafts[draftKey] =
        act === "summarize"
          ? `${t("请简洁总结以下分享内容的核心要点：")}\n\n${combined}`
          : combined;
      viewMode = "provider";
      void callCommand("switch_account", { providerId: targetPid, uuid: targetUuid }, null).then(async () => {
        if (snapshot && isMobilePlatform(snapshot.platform)) {
          await setModal({ kind: "cue-auth", providerId: targetPid, uuid: targetUuid });
        }
        if (act === "summarize") {
          void invoke<ManagerSnapshot>("send_direct_message", {
            providerId: targetPid,
            uuid: targetUuid,
            content: cueDirectDrafts[draftKey],
            attachments: [],
          })
            .then((nextSnap) => {
              cueDirectDrafts[draftKey] = "";
              snapshot = nextSnap;
              rerenderPreservingScroll();
            })
            .catch((err) => showInlineNotice(tBackend(String(err))));
        }
      });
      return;
    }

    const mobileTabBtn = target.closest<HTMLElement>("[data-mobile-tab]");
    if (mobileTabBtn) {
      const next = mobileTabBtn.dataset.mobileTab as MobileTab | undefined;
      if (!next || mobileTab === next) return;
      mobileTab = next;
      mobileQuickMenuOpen = false;
      mobileGroupToolsOpen = false;
      mobileGroupListOpen = true;
      render();
      return;
    }

    const desktopTabBtn = target.closest<HTMLElement>("[data-desktop-tab]");
    if (desktopTabBtn) {
      const next = desktopTabBtn.dataset.desktopTab as DesktopTab | undefined;
      if (!next) return;
      const wasBuiltinBrowserOpen = builtinBrowserOpen;
      if (next === "groups") {
        closeBuiltinBrowserWorkspace(false);
      }
      desktopQuickMenuOpen = false;
      let layoutChanged = false;
      if (!desktopSidebarLayout.listVisible) {
        desktopSidebarLayout.listVisible = true;
        desktopSidebarLayout.railVisible = true;
        layoutChanged = true;
      }
      if (next === "chats") {
        setChatPlatformFilter("all");
      }
      const closedBuiltinBrowser = wasBuiltinBrowserOpen && !builtinBrowserOpen;
      if (desktopTab === next && !layoutChanged && !closedBuiltinBrowser) {
        rerenderPreservingScroll();
        return;
      }
      desktopTab = next;
      if (layoutChanged) {
        saveDesktopSidebarLayout();
        applyDesktopSidebarDom(false);
        lastSyncedDesktopLayoutKey = "";
        syncDesktopLeftPaneWidthToBackend(true);
        requestAnimationFrame(() => {
          lastSyncedDesktopLayoutKey = "";
          syncDesktopLeftPaneWidthToBackend(true);
        });
      }
      rerenderPreservingScroll();
      if (next === "pools" && poolsImportMode === "clash" && !poolsClashDiscovery && !poolsClashDiscovering) {
        void runLocalClashDiscovery();
      }
      return;
    }

    const chatFilterBtn = target.closest<HTMLElement>("[data-chat-filter]");
    if (chatFilterBtn) {
      const next = chatFilterBtn.dataset.chatFilter;
      if (!next || chatPlatformFilter === next) return;
      saveScrollPosition();
      const bar = chatFilterBtn.closest<HTMLElement>(".wx-chat-filter-bar");
      if (bar) lastChatFilterBarScrollLeft = bar.scrollLeft;
      setChatPlatformFilter(next);
      scrollOffsets["desktop:chats"] = 0;
      scrollOffsets["mobile:messages"] = 0;
      render();
      restoreScrollPosition();
      if (snapshot && !isMobilePlatform(snapshot.platform)) {
        if (next === "all") {
          refreshMissingProxyHealthForAllProviders(snapshot);
        } else if (next !== "group" && next !== "external") {
          const missingHealth = snapshot.accounts.some(
            (a) =>
              a.providerId === next &&
              Boolean(a.proxyPoolId || a.proxyUrl) &&
              !proxyHealthMap.has(proxyHealthKey(a.providerId, a.uuid))
          );
          if (missingHealth) void refreshProxyHealth(next as ProviderId);
        }
      }
      return;
    }

    const desktopQuickAddBtn = target.closest<HTMLElement>("[data-desktop-quick-add]");
    if (desktopQuickAddBtn) {
      ev.stopPropagation();
      const targetPid = desktopQuickAddBtn.dataset.desktopQuickAdd as ProviderId | undefined;
      desktopQuickMenuOpen = false;
      if (targetPid) {
        void openAddModalForProvider(targetPid);
      }
      return;
    }

    const desktopAddProviderBtn = target.closest<HTMLElement>("[data-desktop-add-provider]");
    if (desktopAddProviderBtn) {
      ev.stopPropagation();
      const targetPid = desktopAddProviderBtn.dataset.desktopAddProvider as ProviderId | undefined;
      if (targetPid) {
        void openAddModalForProvider(targetPid);
      }
      return;
    }

    const pinBtn = target.closest<HTMLElement>("[data-desktop-pin-id]");
    if (pinBtn) {
      ev.stopPropagation();
      const itemId = pinBtn.dataset.desktopPinId;
      if (!itemId) return;
      toggleDesktopPin(itemId);
      rerenderPreservingScroll();
      return;
    }

    const bbDelBtn = target.closest<HTMLElement>("[data-bb-bookmark-del]");
    if (bbDelBtn) {
      ev.stopPropagation();
      const bmUrl = bbDelBtn.dataset.bbBookmarkDel;
      if (!bmUrl) return;
      void invoke<ManagerSnapshot>("builtin_browser_toggle_bookmark", {
        url: bmUrl,
        title: null,
      })
        .then((snap) => {
          snapshot = snap;
          render();
        })
        .catch(() => {});
      return;
    }

    const bbUrlBtn = target.closest<HTMLElement>("[data-bb-bookmark-url]");
    if (bbUrlBtn) {
      const bmUrl = bbUrlBtn.dataset.bbBookmarkUrl;
      if (!bmUrl) return;
      builtinBrowserUrlInput = bmUrl;
      void invoke<BuiltinBrowserState>("builtin_browser_navigate", { url: bmUrl })
        .then((st) => applyBuiltinBrowserState(st, true))
        .catch((err) => showInlineNotice(String(err)));
      return;
    }

    const state = snapshot;
    if (!state) return;

    const copyGroupBtn = target.closest<HTMLButtonElement>("[data-copy-group-msg-id]");
    if (copyGroupBtn) {
      const mid = copyGroupBtn.dataset.copyGroupMsgId;
      const activeGroup = state.activeGroupId
        ? state.groupChats.find((g) => g.id === state.activeGroupId)
        : undefined;
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (msg?.content) {
        void copyTextWithFlash(msg.content, null);
      }
      return;
    }

    const saveGroupNoteBtn = target.closest<HTMLButtonElement>("[data-save-note-group-id]");
    if (saveGroupNoteBtn) {
      const mid = saveGroupNoteBtn.dataset.saveNoteGroupId;
      const activeGroup = state.activeGroupId
        ? state.groupChats.find((g) => g.id === state.activeGroupId)
        : undefined;
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (!activeGroup || !msg?.content?.trim()) return;
      const senderName =
        msg.role === "user" ? t("我") : resolveGroupMessageSenderName(state, msg);
      const firstLine = msg.content
        .trim()
        .split(/\r?\n/)[0]
        .replace(/^#+\s*/, "")
        .slice(0, 36);
      void callCommand("upsert_note", {
        id: null,
        title: firstLine || `${activeGroup.name} · ${senderName}`,
        content: msg.content.trim(),
        tags: [activeGroup.name],
        pinned: false,
        sourceLabel: `${activeGroup.name} · ${senderName}`,
      }).then((saved) => {
        if (saved && snapshot) {
          snapshot.notice = t("已收藏到笔记本");
          rerenderPreservingScroll();
        }
      });
      return;
    }

    const workflowBtn = target.closest<HTMLButtonElement>("[data-workflow-mode]");
    if (workflowBtn) {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const mode = workflowBtn.dataset.workflowMode as GroupWorkflowMode | undefined;
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      if (!mode || !activeGroup || (activeGroup.workflowMode ?? "parallel") === mode) return;
      void callCommand("update_group_workflow", {
        groupId: activeGroup.id,
        workflowMode: mode,
        maxRelayHops: activeGroup.maxRelayHops ?? 2,
        commander: activeGroup.commander ?? null,
      });
      return;
    }

    const relayBtn = target.closest<HTMLButtonElement>("[data-relay-hops]");
    if (relayBtn) {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const hops = Number(relayBtn.dataset.relayHops ?? "2");
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      if (!activeGroup || !Number.isFinite(hops) || (activeGroup.maxRelayHops ?? 2) === hops) {
        return;
      }
      void callCommand("update_group_workflow", {
        groupId: activeGroup.id,
        workflowMode: activeGroup.workflowMode ?? "a2a_relay",
        maxRelayHops: hops,
        commander: activeGroup.commander ?? null,
      });
      return;
    }

    const copyDirectBtn = target.closest<HTMLButtonElement>("[data-copy-direct-msg-id]");
    if (copyDirectBtn) {
      const mid = copyDirectBtn.dataset.copyDirectMsgId;
      const pid = copyDirectBtn.dataset.directProvider ?? "cue";
      const uuid = copyDirectBtn.dataset.directUuid;
      if (!mid || !uuid) return;
      const chat = (state.cueDirectChats ?? []).find(
        (c) => (c.providerId ?? "cue") === pid && c.accountUuid === uuid
      );
      const msg = chat?.messages.find((m) => m.id === mid);
      if (msg?.content) {
        void copyTextWithFlash(msg.content, copyDirectBtn);
      }
      return;
    }

    const saveDirectNoteBtn = target.closest<HTMLButtonElement>("[data-save-note-direct-id]");
    if (saveDirectNoteBtn) {
      const mid = saveDirectNoteBtn.dataset.saveNoteDirectId;
      const pid = saveDirectNoteBtn.dataset.directProvider ?? "cue";
      const uuid = saveDirectNoteBtn.dataset.directUuid;
      const displayName = saveDirectNoteBtn.dataset.directName ?? pid;
      if (!mid || !uuid) return;
      const chat = (state.cueDirectChats ?? []).find(
        (c) => (c.providerId ?? "cue") === pid && c.accountUuid === uuid
      );
      const msg = chat?.messages.find((m) => m.id === mid);
      if (!msg?.content?.trim()) return;
      const firstLine = msg.content
        .trim()
        .split(/\r?\n/)[0]
        .replace(/^#+\s*/, "")
        .slice(0, 36);
      void invoke<ManagerSnapshot>("upsert_note", {
        id: null,
        title: firstLine || displayName,
        content: msg.content.trim(),
        tags: [pid],
        pinned: false,
        sourceLabel: displayName,
      })
        .then((nextSnap) => {
          snapshot = nextSnap;
          snapshot.notice = t("已收藏到笔记本");
          rerenderPreservingScroll();
        })
        .catch((err) => {
          cueStageError = String(err);
          rerenderPreservingScroll();
        });
    }
  });

  // Register independently; all listeners must be ready before fetching the initial state.
  const initialPlatformHint = /Android|iPhone|iPad|iPod/i.test(navigator.userAgent)
    ? "mobile"
    : "desktop";
  const subscriptions: Promise<unknown>[] = [
    ensureLocaleLoaded(getLanguage()),
    ensurePlatformStylesLoaded(initialPlatformHint),
  ];
  function subscribe<T>(name: string, handler: EventCallback<T>): void {
    subscriptions.push(listen<T>(name, handler));
  }
  subscribe<MuseApprovalLogEntry[] | { mode?: MuseApprovalMode; log?: MuseApprovalLogEntry[] }>(
    "muse-approval-log-updated",
    (event) => {
      if (!museGalleryOverlay) return;
      const payload = event.payload;
      if (Array.isArray(payload)) {
        museGalleryOverlay.approvalLogs = payload;
      } else if (payload) {
        if (payload.mode) museGalleryOverlay.approvalMode = payload.mode;
        if (Array.isArray(payload.log)) museGalleryOverlay.approvalLogs = payload.log;
      }
      render();
    }
  );

  subscribe<ChatStreamDeltaEvent>("chat-stream-delta", (event) => {
    const evt = event.payload;
    if (!snapshot || !applyChatStreamDelta(snapshot, evt)) return;
    if (evt.kind === "direct" && evt.providerId && evt.accountUuid) {
      activeStreamingAccountKeys.set(`${evt.providerId}:${evt.accountUuid}`, Date.now() + 3000);
    }
    notifyDirectReplyWaiters();
    scheduleStreamDeltaPatch(evt);
  });

  subscribe<AccountMetaPatchEvent>("account-meta-patch", (event) => {
    const patch = event.payload;
    if (!snapshot) return;
    const acc = snapshot.accounts.find(
      (a) => a.providerId === patch.providerId && a.uuid === patch.accountUuid
    );
    if (!acc) return;
    const renamedMuse = acc.providerId === "muse" &&
      (acc.alias !== patch.alias || acc.agentName !== (patch.agentName ?? null));
    const remarkOrEmailChanged =
      (patch.remark !== undefined && (acc.remark ?? null) !== (patch.remark ?? null)) ||
      (patch.accountEmail !== undefined && (acc.accountEmail ?? null) !== (patch.accountEmail ?? null)) ||
      (patch.accountEmailManual !== undefined && Boolean(acc.accountEmailManual) !== Boolean(patch.accountEmailManual));
    acc.alias = patch.alias;
    acc.autoAlias = patch.autoAlias ?? acc.autoAlias;
    acc.agentName = patch.agentName ?? null;
    if (patch.remark !== undefined) acc.remark = patch.remark ?? null;
    if (patch.accountEmail !== undefined) acc.accountEmail = patch.accountEmail ?? null;
    if (patch.accountEmailManual !== undefined) acc.accountEmailManual = patch.accountEmailManual;
    acc.avatarUrl = patch.avatarUrl ?? null;
    acc.quotaText = patch.quotaText ?? null;
    acc.quotaPercent = patch.quotaPercent ?? null;
    acc.quotaDetail = patch.quotaDetail ?? null;
    acc.authState = patch.authState;
    acc.cookieExpiresAtMs = patch.cookieExpiresAtMs ?? null;
    acc.cookieSessionOnly = patch.cookieSessionOnly;

    const restErrors = (snapshot.accountErrors ?? []).filter(
      (e) => !(e.providerId === patch.providerId && e.uuid === patch.accountUuid)
    );
    if (patch.pageError) {
      restErrors.push({
        providerId: patch.providerId,
        uuid: patch.accountUuid,
        message: patch.pageError,
      });
    }
    snapshot.accountErrors = restErrors;
    patchRouteStates();
    scheduleMetaPatch(patch);
    if ((renamedMuse && (desktopSearchQuery.trim() || musePluginPanelOpen)) || remarkOrEmailChanged) {
      scheduleCoalescedRender();
    }
  });

  let stateEventSeq = 0;
  subscribe<AccountSwitchReply>("manager-state-changed", async (event) => {
    const seq = ++stateEventSeq;
    let restored = restoreSwitchHistory(event.payload, snapshot);
    if (!restored) {
      // The shell may have reloaded or missed a previous event. Never render an
      // omitted history as an empty conversation, nor apply a late fallback.
      const nav = navSwitchGen;
      try {
        const full = await invoke<ManagerSnapshot>("get_manager_state");
        if (seq !== stateEventSeq || nav !== navSwitchGen) return;
        restored = reconcileHistory(full, snapshot);
      } catch (err) {
        if (seq === stateEventSeq && nav === navSwitchGen) showInlineNotice(tBackend(String(err)));
        return;
      }
    }
    const nextSnapshot = restored;
    const prevSnapshot = snapshot;
    syncRouteChecks(nextSnapshot);
    if (
      modal.kind === "group" &&
      !modal.saving &&
      prevSnapshot &&
      groupModalVisualSignature(prevSnapshot) === groupModalVisualSignature(nextSnapshot)
    ) {
      snapshot = nextSnapshot;
      notifyDirectReplyWaiters();
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (snapshot.activeAccount || !snapshot.switchingAccount) {
        optimisticSwitching = null;
      }
      syncSwitchingState(snapshot);
      syncOAuthWaitingElapsed(snapshot);
      return;
    }
    if (
      prevSnapshot &&
      EDITING_MODAL_KINDS.has(modal.kind) &&
      prevSnapshot.notice === nextSnapshot.notice &&
      prevSnapshot.settings.uiZoomPercent === nextSnapshot.settings.uiZoomPercent
    ) {
      snapshot = nextSnapshot;
      notifyDirectReplyWaiters();
      invalidateCachedCustomReplySound();
      syncViewModeFromSnapshot(snapshot);
      if (snapshot.activeAccount || !snapshot.switchingAccount) {
        optimisticSwitching = null;
      }
      syncSwitchingState(snapshot);
      syncOAuthWaitingElapsed(snapshot);
      return;
    }
    snapshot = nextSnapshot;
    notifyDirectReplyWaiters();
    syncAndroidDocumentZoom(clampUiZoomPercent(snapshot.settings.uiZoomPercent));
    syncViewModeFromSnapshot(snapshot);
    if (snapshot.activeAccount || !snapshot.switchingAccount) {
      optimisticSwitching = null;
    }
    syncSwitchingState(snapshot);
    syncOAuthWaitingElapsed(snapshot);
    const selectionChanged =
      !prevSnapshot ||
      prevSnapshot.activeGroupId !== nextSnapshot.activeGroupId ||
      prevSnapshot.activeAccount?.providerId !== nextSnapshot.activeAccount?.providerId ||
      prevSnapshot.activeAccount?.uuid !== nextSnapshot.activeAccount?.uuid;
    if (selectionChanged && modal.kind === "none") {
      clearUnreadForActiveSelection(snapshot);
    }
    if (
      !nextSnapshot.activeGroupId &&
      nextSnapshot.activeAccount &&
      !nextSnapshot.switchingAccount &&
      nextSnapshot.settings.autoFailoverEnabled !== false &&
      modal.kind === "none" &&
      !busy
    ) {
      const activeAcc = nextSnapshot.accounts.find(
        (a) =>
          a.providerId === nextSnapshot.activeAccount?.providerId &&
          a.uuid === nextSnapshot.activeAccount?.uuid
      );
      if (activeAcc) {
        const pres = resolveAccountPresence(nextSnapshot, activeAcc);
        const failKey = `${activeAcc.providerId}:${activeAcc.uuid}`;
        if (pres.state === "limited") {
          if (!autoFailoverHandledKeys.has(failKey)) {
            const standby = findBestAvailableAccount(
              nextSnapshot,
              activeAcc.providerId,
              activeAcc.uuid
            );
            if (standby) {
              autoFailoverHandledKeys.add(failKey);
              const handoverText = buildDirectHandoverContext(nextSnapshot, {
                providerId: activeAcc.providerId,
                uuid: activeAcc.uuid,
              });
              const targetDraftKey = `${standby.providerId}:${standby.uuid}`;
              void callCommand("switch_account", {
                providerId: standby.providerId,
                uuid: standby.uuid,
              }).then((switched) => {
                if (switched && handoverText && !cueDirectDrafts[targetDraftKey]?.trim()) {
                  cueDirectDrafts[targetDraftKey] = handoverText;
                  render();
                  showInlineNotice(t("已自动准备上一账号对话上下文接力，可直接继续"));
                }
              });
            }
          }
        } else {
          autoFailoverHandledKeys.delete(failKey);
        }
      }
    }
    scheduleCoalescedRender();
  });

  subscribe<DownloadNoticeEvent>("download-event", (event) => {
    downloadToast = event.payload;
    clearDownloadToastTimer();
    if (!patchDownloadToastDom()) {
      rerenderPreservingScroll();
    }
    scheduleDownloadToastDismiss();
  });

  const navigateNotificationTarget = async (target: NotificationClickTarget) => {
    if (!target) return;
    if (modal.kind !== "none") {
      await setModal({ kind: "none" });
    }
    if (target.kind === "monitor") {
      await latestModalOpeners?.openDashboard("tasks", true, target.groupId ?? null);
      return;
    }
    if (target.kind === "group" && target.groupId) {
      clearUnreadForTarget(unreadKeyForGroup(target.groupId));
      viewMode = "groups";
      if (snapshot && isMobilePlatform(snapshot.platform)) {
        mobileTab = "messages";
        mobileGroupListOpen = false;
      } else {
        desktopTab = "chats";
      }
      forceChatScrollBottomKeys.add(`group:${target.groupId}`);
      await callCommand("select_group_chat", { groupId: target.groupId });
      return;
    }
    if (target.kind === "direct" && target.providerId && target.accountUuid) {
      const pid = target.providerId as ProviderId;
      clearUnreadForTarget(unreadKeyForAccount(pid, target.accountUuid));
      viewMode = "provider";
      directTopicsOpen = false;
      if (snapshot && !isMobilePlatform(snapshot.platform)) {
        desktopTab = "chats";
      }
      const ok = await callCommand("switch_account", {
        providerId: pid,
        uuid: target.accountUuid,
      });
      if (ok && snapshot && isMobilePlatform(snapshot.platform)) {
        const refreshed = snapshot.accounts.find(
          (a) => a.providerId === pid && a.uuid === target.accountUuid
        );
        const ext = (snapshot.externalAgents ?? []).find((e) => e.id === target.accountUuid);
        if (usesNativeDirectStage(refreshed) || ext) {
          await setModal({ kind: "cue-auth", providerId: pid, uuid: target.accountUuid });
        }
      }
    }
  };

  subscribe<NotificationClickTarget>("notification-open-target", (event) => {
    void navigateNotificationTarget(event.payload);
  });

  subscribe<AiReplyNotificationPayload>("ai-reply-notify", (event) => {
    const p = event.payload;
    const isFocused = Boolean(p.windowFocused) || document.hasFocus();
    const viewingSameGroup = Boolean(
      snapshot &&
        p.kind === "group" &&
        p.groupId &&
        viewMode === "groups" &&
        snapshot.activeGroupId === p.groupId &&
        (!isMobilePlatform(snapshot.platform) || !mobileGroupListOpen)
    );
    const viewingSameDirect = Boolean(
      snapshot &&
        p.kind === "direct" &&
        p.providerId &&
        p.accountUuid &&
        viewMode === "provider" &&
        snapshot.activeAccount?.providerId === p.providerId &&
        snapshot.activeAccount?.uuid === p.accountUuid &&
        (!isMobilePlatform(snapshot.platform) || modal.kind === "cue-auth")
    );
    if (p.kind !== "test") {
      const shouldAddUnread =
        p.kind === "group"
          ? !(isFocused && viewingSameGroup)
          : p.kind === "direct"
            ? !(isFocused && viewingSameDirect)
            : false;
      if (shouldAddUnread) {
        if (p.kind === "group" && p.groupId) {
          incrementUnreadForTarget(unreadKeyForGroup(p.groupId));
          rerenderPreservingScroll();
        } else if (p.kind === "direct" && p.providerId && p.accountUuid) {
          incrementUnreadForTarget(unreadKeyForAccount(p.providerId, p.accountUuid));
          rerenderPreservingScroll();
        }
      }
    }
    if (p.kind !== "test" && p.onlyWhenBackground && isFocused && (viewingSameGroup || viewingSameDirect)) {
      return;
    }
    if (p.playSound) {
      playReplyNotificationSound(p.kind === "test");
    }
  });

  subscribe<UpdateProgressEvent>("update-progress", (event) => {
    const evt = event.payload;
    updateState.progress = evt;
    if (evt.stage === "error") {
      updateState.error = evt.message;
    }
    if (modal.kind !== "update") {
      patchBackgroundUpdatePillDom();
      return;
    }
    const barEl = document.querySelector<HTMLElement>("#update-progress-bar");
    const textEl = document.querySelector<HTMLElement>("#update-progress-text");
    const pctEl = document.querySelector<HTMLElement>("#update-progress-pct");
    if (barEl && textEl && pctEl && lastRenderedUpdateStage === evt.stage && evt.stage !== "error") {
      textEl.textContent = tBackend(evt.message);
      pctEl.textContent = formatProgressSummary(evt);
      if (evt.percent === null) {
        barEl.classList.add("indeterminate");
        barEl.style.width = "";
      } else {
        barEl.classList.remove("indeterminate");
        barEl.style.width = `${Math.max(0, Math.min(100, evt.percent))}%`;
      }
      return;
    }
    lastRenderedUpdateStage = evt.stage;
    rerenderPreservingScroll();
  });

  subscribe("open-command-palette", () => {
    void openCommandPalette();
  });
  subscribe<boolean>("local-control-updated", ({ payload: waiting }) => {
    refreshLocalControls(waiting);
    if (waiting && !document.querySelector("#local-controls")) {
      showInlineNotice(t("整机控制等待本人确认，请在 60 秒内打开设置 → 高级与扩展。"));
    }
  });

  subscribe("toggle-builtin-browser", () => {
    void toggleBuiltinBrowserFromShortcut(true);
  });

  subscribe("trigger-refresh-quotas", () => {
    void triggerQuotaSyncAction();
  });

  subscribe("toggle-notification-sound", () => {
    void toggleNotificationSoundAction();
  });

  subscribe<BuiltinBrowserNavEvent>("builtin-browser-nav", (event) => {
    const nav = event.payload;
    if (nav.title) {
      builtinBrowserTitle = nav.title;
    }
    if (nav.url) {
      const urlInput = document.querySelector<HTMLInputElement>("#bb-url-input");
      if (urlInput && document.activeElement !== urlInput) {
        builtinBrowserUrlInput = nav.url === "about:blank" ? "" : nav.url;
        urlInput.value = builtinBrowserUrlInput;
      }
    }
    if (builtinBrowserOpen && builtinBrowserTabs.length > 0) {
      const idx = builtinBrowserTabs.findIndex((tb) => tb.id === builtinBrowserActiveTabId);
      if (idx >= 0) {
        const curTab = builtinBrowserTabs[idx];
        const nextUrl = nav.url || curTab.url;
        const nextTitle = nav.title || curTab.title;
        if (nextUrl !== curTab.url || nextTitle !== curTab.title) {
          builtinBrowserTabs[idx] = { ...curTab, url: nextUrl, title: nextTitle };
          pageTranslation.sync(builtinBrowserTabs, builtinBrowserActiveTabId);
          patchBuiltinBrowserTabsDom(
            builtinBrowserTabs,
            builtinBrowserActiveTabId,
            builtinBrowserUrlInput,
            builtinBrowserTitle,
            switchBuiltinBrowserTabAction,
            closeBuiltinBrowserTabAction,
            openNewBuiltinBrowserTabAction
          );
        }
      }
    }
  });

  subscribe<BuiltinBrowserState>("builtin-browser-state", (event) => {
    applyBuiltinBrowserState(event.payload, true);
  });
  subscribe<string>("muse-browser-share-notice", (event) => showInlineNotice(t(event.payload)));

  subscribe<BuiltinBrowserSelectionEvent>("builtin-browser-selection", (event) => {
    const sel = event.payload;
    const picked = (sel.text || "").trim();
    if (!picked) return;
    if (sel.action === "note") {
      void invoke<ManagerSnapshot>("builtin_browser_quick_action", {
        action: "save_note",
        groupId: null,
        selectionText: picked,
      })
        .then((snap) => {
          snapshot = snap;
          builtinBrowserStatusText = t("✓ 已将划词内容保存到笔记本");
          builtinBrowserStatusError = false;
          syncBuiltinBrowserStatusUi();
        })
        .catch((err) => showInlineNotice(String(err)));
      return;
    }
    if (sel.action === "translate") {
      void triggerBuiltinBrowserPrompt(
        t("请将我在右侧网页选中的以下内容准确翻译为简体中文（保留关键术语）：\n\n{0}", picked)
      );
      return;
    }
    void triggerBuiltinBrowserPrompt(
      t("请结合当前右侧网页上下文，为我解释并分析我选中的以下片段：\n\n{0}", picked)
    );
  });

  subscribe<BuiltinBrowserEvent>("builtin-browser-event", (event) => {
    const ev = event.payload;
    if (ev.kind === "started") {
      builtinBrowserTaskId = ev.taskId;
      builtinBrowserRunning = true;
      builtinBrowserPaused = false;
      builtinBrowserStep = 0;
      builtinBrowserMaxSteps = ev.maxSteps || 0;
      builtinBrowserStatusText = t("正在读取右侧网页…");
      builtinBrowserStatusError = false;
      syncBuiltinBrowserStatusUi();
      return;
    }
    if (ev.kind === "error" && !ev.taskId) {
      builtinBrowserRunning = false;
      builtinBrowserPaused = false;
      builtinBrowserStep = 0;
      builtinBrowserMaxSteps = 0;
      builtinBrowserStatusError = true;
      builtinBrowserStatusText = ev.text || t("执行失败");
      syncBuiltinBrowserStatusUi();
      return;
    }
    if (builtinBrowserTaskId && ev.taskId && builtinBrowserTaskId !== ev.taskId) return;
    if (ev.kind === "paused") {
      builtinBrowserPaused = true;
      builtinBrowserStatusText = ev.text || t("已暂停操作（点击继续恢复）");
      builtinBrowserStatusError = false;
      syncBuiltinBrowserStatusUi();
      return;
    }
    if (ev.kind === "resumed") {
      builtinBrowserPaused = false;
      builtinBrowserStatusText =
        ev.text ||
        (builtinBrowserStep > 0
          ? t("继续执行（第{0}步）…", builtinBrowserStep)
          : t("继续执行中…"));
      builtinBrowserStatusError = false;
      syncBuiltinBrowserStatusUi();
      return;
    }
    if (ev.kind === "stream") {
      if (builtinBrowserOpen && builtinBrowserRunning && !builtinBrowserPaused) {
        const thinkingText = t("AI 思考中…");
        builtinBrowserStatusText = thinkingText;
        const statusEl = document.querySelector<HTMLElement>(".bb-status-text");
        if (statusEl) {
          statusEl.textContent = thinkingText;
          return;
        }
      }
      return;
    }
    if (ev.kind === "step") {
      builtinBrowserPaused = false;
      builtinBrowserStep = ev.step || builtinBrowserStep;
      builtinBrowserMaxSteps = ev.maxSteps || builtinBrowserMaxSteps;
      builtinBrowserStatusText =
        ev.maxSteps > 0
          ? t("第{0}/{1}步 · {2}", ev.step, ev.maxSteps, ev.actionSummary)
          : t("第{0}步 · {1}", ev.step, ev.actionSummary);
      builtinBrowserStatusError = false;
      syncBuiltinBrowserStatusUi();
      return;
    }
    if (ev.kind === "done" || ev.kind === "error") {
      builtinBrowserRunning = false;
      builtinBrowserPaused = false;
      builtinBrowserStep = 0;
      builtinBrowserMaxSteps = 0;
      builtinBrowserStatusError = ev.kind === "error";
      builtinBrowserStatusText =
        ev.kind === "error"
          ? ev.text || t("执行失败")
          : ev.text
            ? `✓ ${ev.text}`
            : t("✓ 已完成");
      syncBuiltinBrowserStatusUi();
    }
  });

  subscribe<{ providerId: string; uuid: string }>("tray-switch-account", (event) => {
    const payload = event.payload;
    if (payload?.providerId && payload?.uuid) {
      void switchToAccountAction(payload.providerId, payload.uuid);
    }
  });

  document.addEventListener(
    "pointerenter",
    (ev) => {
      const target = ev.target as HTMLElement | null;
      if (target?.closest?.("#wx-top-toast")) {
        desktopNoticeHovering = true;
        clearDesktopNoticeTimer();
      } else if (target?.closest?.("#download-toast")) {
        clearDownloadToastTimer();
      }
    },
    true
  );
  document.addEventListener(
    "pointerleave",
    (ev) => {
      const target = ev.target as HTMLElement | null;
      const related = (ev as PointerEvent).relatedTarget as HTMLElement | null;
      if (target?.closest?.("#wx-top-toast") && !related?.closest?.("#wx-top-toast")) {
        desktopNoticeHovering = false;
        const cur = snapshot?.notice?.trim();
        if (cur) scheduleDesktopNoticeDismiss(cur);
      } else if (target?.closest?.("#download-toast") && !related?.closest?.("#download-toast")) {
        scheduleDownloadToastDismiss();
      }
    },
    true
  );

  document.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement | null;
    if (target?.closest?.("#dismiss-notice-btn")) {
      dismissDesktopNoticeNow();
      return;
    }
    if (target?.closest?.("#download-close-btn")) {
      clearDownloadToastTimer();
      downloadToast = null;
      if (!patchDownloadToastDom()) {
        rerenderPreservingScroll();
      }
      return;
    }
    const revealBtn = target?.closest<HTMLButtonElement>("#download-reveal-btn");
    if (revealBtn) {
      const rawId = revealBtn.dataset.downloadId;
      const downloadId = rawId ? Number(rawId) : NaN;
      if (Number.isFinite(downloadId)) {
        void invoke<void>("reveal_downloaded_file", { downloadId }).catch((err) => {
          showInlineNotice(String(err));
        });
      }
      return;
    }
    const bgUpdateBtn = target?.closest<HTMLButtonElement>("#bg-update-progress-pill");
    if (bgUpdateBtn) {
      ev.stopPropagation();
      if (!isModalCloseBlocked(modal)) {
        void setModal({ kind: "update" });
      }
      return;
    }
    const switchRetryBtn = target?.closest<HTMLButtonElement>("[data-switch-retry-uuid]");
    if (switchRetryBtn) {
      ev.stopPropagation();
      const pid = switchRetryBtn.dataset.switchRetryProvider;
      const uid = switchRetryBtn.dataset.switchRetryUuid;
      if (pid && uid) {
        armSwitchingSlowTimer(`${pid}:${uid}`);
        void callCommand("switch_account", { providerId: pid, uuid: uid }, { providerId: pid, uuid: uid });
      }
      return;
    }
    const remarkFilterBtn = target?.closest<HTMLElement>("[data-remark-filter]");
    if (remarkFilterBtn) {
      ev.stopPropagation();
      activeRemarkFilter = remarkFilterBtn.dataset.remarkFilter?.trim() || null;
      rerenderPreservingScroll();
      return;
    }
    const remarkTrigger = target?.closest<HTMLElement>("[data-remark-edit-uuid]");
    if (remarkTrigger) {
      ev.stopPropagation();
      openRemarkPopoverFromTrigger(remarkTrigger);
      return;
    }
    if (activeRemarkPopover && !target?.closest("#wx-remark-popover")) {
      closeRemarkPopover();
    }
    const routeTrigger = target?.closest<HTMLElement>("[data-route-picker-trigger]");
    if (routeTrigger) {
      ev.stopPropagation();
      openRoutePickerFromTrigger(routeTrigger);
      return;
    }
    if (activeRoutePicker && !target?.closest("#route-picker-popover")) {
      closeRoutePicker();
    }
    if (
      railAppsPickerOpen &&
      !target?.closest("#wx-rail-apps-picker-popover") &&
      !target?.closest("#wx-rail-apps-picker-btn")
    ) {
      void setRailAppsPickerOpen(false);
    }
    const copyCodeBtn = target?.closest<HTMLButtonElement>(".md-copy-code-btn");
    if (copyCodeBtn) {
      const codeEl = copyCodeBtn.closest(".md-code-block")?.querySelector("code");
      if (codeEl?.textContent) {
        void copyTextWithFlash(codeEl.textContent, copyCodeBtn);
      }
      return;
    }
    const anchor = target?.closest<HTMLAnchorElement>("a.md-link[href], a.group-media-file[href], a.group-media-img-link[href], .group-media-doc-ops a[href], .modal-footer a.btn[href]");
    if (!anchor) return;
    const href = anchor.getAttribute("href") ?? "";
    if (/^https?:\/\//i.test(href)) {
      ev.preventDefault();
      void invoke("open_external_url", { url: href });
    }
  });

  window.addEventListener("keydown", async (ev) => {
    if (
      snapshot &&
      !isMobilePlatform(snapshot.platform) &&
      (ev.metaKey || ev.ctrlKey) &&
      !ev.altKey &&
      !ev.isComposing
    ) {
      if (!ev.shiftKey && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        await toggleCommandPalette();
        return;
      }
      if (ev.shiftKey && ev.key.toLowerCase() === "r") {
        ev.preventDefault();
        await triggerQuotaSyncAction();
        return;
      }
      if (!ev.shiftKey && (ev.key === "\\" || ev.code === "Backslash")) {
        ev.preventDefault();
        await toggleBuiltinBrowserFromShortcut(true);
        return;
      }
    }
    if (
      snapshot &&
      !isMobilePlatform(snapshot.platform) &&
      (ev.metaKey || ev.ctrlKey) &&
      !ev.altKey
    ) {
      const isZoomIn =
        ev.key === "=" || ev.key === "+" || ev.code === "Equal" || ev.code === "NumpadAdd";
      const isZoomOut =
        ev.key === "-" || ev.key === "_" || ev.code === "Minus" || ev.code === "NumpadSubtract";
      const isZoomReset = ev.key === "0" || ev.code === "Digit0" || ev.code === "Numpad0";
      if ((isZoomIn || isZoomOut || isZoomReset) && (!ev.shiftKey || isZoomIn)) {
        ev.preventDefault();
        const baseZoom =
          modal.kind === "settings"
            ? modal.uiZoomPercent
            : clampUiZoomPercent(snapshot.settings.uiZoomPercent);
        const nextZoom = isZoomReset
          ? 100
          : clampUiZoomPercent(baseZoom + (isZoomIn ? UI_ZOOM_STEP : -UI_ZOOM_STEP));
        if (modal.kind === "settings") {
          modal.uiZoomPercent = nextZoom;
          const slider = document.querySelector<HTMLInputElement>("#modal-ui-zoom-slider");
          if (slider) slider.value = String(nextZoom);
          const pctEl = document.querySelector("#modal-ui-zoom-pct");
          if (pctEl) pctEl.textContent = `${nextZoom}%`;
          document.querySelectorAll<HTMLButtonElement>("[data-ui-zoom-preset]").forEach((btn) => {
            btn.classList.toggle("active", Number(btn.dataset.uiZoomPreset) === nextZoom);
          });
        }
        void applyFrontendUiZoom(nextZoom, true);
        return;
      }
    }
    if (
      ev.key === "Escape" &&
      (chromeProfileOverlay ||
        museGalleryOverlay ||
        arenaOverlay ||
        batchQueueOverlay ||
        workspaceSwitcherState?.modalOpen)
    ) {
      ev.preventDefault();
      void closeAllWaveEOverlays();
      return;
    }
    if (ev.key === "Escape" && mcpClientOverlay) {
      ev.preventDefault();
      void closeMcpClientModalOverlay();
      return;
    }
    if (ev.key === "Escape" && mobileShareOverlay) {
      ev.preventDefault();
      mobileShareOverlay = null;
      render();
      return;
    }
    if (ev.key === "Escape" && openExportMenuKind) {
      ev.preventDefault();
      openExportMenuKind = null;
      rerenderPreservingScroll();
      return;
    }
    if (ev.key === "Escape" && healthCheckOverlay) {
      ev.preventDefault();
      void closeHealthCheckModal();
      return;
    }
    if (ev.key === "Escape" && activeRemarkPopover) {
      ev.preventDefault();
      closeRemarkPopover();
      return;
    }
    if (ev.key === "Escape" && activeRoutePicker) {
      ev.preventDefault();
      closeRoutePicker();
      return;
    }
    if (modal.kind !== "none") {
      if (
        ev.key === "Escape" &&
        !isModalCloseBlocked(modal) &&
        !(modal.kind === "add" && modal.saving) &&
        !(modal.kind === "rename" && modal.saving) &&
        !(modal.kind === "group" && modal.saving) &&
        !(modal.kind === "group-knowledge" && modal.saving) &&
        !(modal.kind === "external-agents" && modal.saving) &&
        !(modal.kind === "custom-provider" && modal.saving) &&
        !(modal.kind === "prompt-templates" && modal.saving) &&
        !(modal.kind === "note-editor" && modal.saving) &&
        !(modal.kind === "bb-proxy" && modal.saving) &&
        !(modal.kind === "bb-share-group" && modal.saving) &&
        !(modal.kind === "bb-monitor" && modal.saving) &&
        !(
          modal.kind === "settings" &&
          (modal.saving || modal.imSaving)
        ) &&
        !(
          modal.kind === "sync" &&
          (modal.lanShareBusy ||
            modal.lanPullBusy ||
            modal.lanScanBusy ||
            modal.webdavAutoSaving ||
            modal.fileExportBusy ||
            modal.fileImportBusy)
        ) &&
        !(modal.kind === "update" && isUpdateModalCloseBlocked())
      ) {
        ev.preventDefault();
        if (modal.kind === "team") {
          await closeCurrentModal();
        } else {
          await setModal({ kind: "none" });
        }
      }
      return;
    }
    const target = ev.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable)
    ) {
      return;
    }
    const activateSidebarTarget = async (item: SidebarSwitchTarget): Promise<void> => {
      if (!snapshot) return;
      if (item.kind === "group") {
        if (viewMode === "groups" && snapshot.activeGroupId === item.groupId) return;
        clearUnreadForTarget(unreadKeyForGroup(item.groupId));
        viewMode = "groups";
        desktopTab = "chats";
        await callCommand("select_group_chat", { groupId: item.groupId });
        return;
      }
      if (
        viewMode === "provider" &&
        snapshot.activeAccount?.providerId === item.providerId &&
        snapshot.activeAccount?.uuid === item.uuid
      ) {
        return;
      }
      clearUnreadForTarget(unreadKeyForAccount(item.providerId, item.uuid));
      viewMode = "provider";
      directTopicsOpen = false;
      desktopTab = "chats";
      if (item.kind === "external") {
        await callCommand("switch_account", { providerId: item.providerId, uuid: item.uuid }, null);
        return;
      }
      const alreadyWarm = snapshot.warmAccounts.some(
        (k) => k.providerId === item.providerId && k.uuid === item.uuid
      );
      await callCommand(
        "switch_account",
        { providerId: item.providerId, uuid: item.uuid },
        alreadyWarm ? null : { providerId: item.providerId, uuid: item.uuid }
      );
    };
    const resolveVisibleTargets = (): SidebarSwitchTarget[] => {
      if (!snapshot) return [];
      if (desktopVisibleSidebarTargets.length > 0) return desktopVisibleSidebarTargets;
      return snapshot.accounts
        .filter((a) => a.providerId === snapshot!.selectedProviderId)
        .map((a) => ({ kind: "account" as const, providerId: a.providerId, uuid: a.uuid }));
    };
    if ((ev.metaKey || ev.ctrlKey) && !ev.shiftKey && !ev.altKey) {
      const digit = parseInt(ev.key, 10);
      if (!isNaN(digit) && digit >= 1 && digit <= 9) {
        ev.preventDefault();
        if (!snapshot) return;
        const visibleTargets = resolveVisibleTargets();
        const targetItem = visibleTargets[digit - 1];
        if (targetItem) {
          await activateSidebarTarget(targetItem);
        }
        return;
      }
      if (
        ev.key === "ArrowUp" ||
        ev.key === "ArrowDown" ||
        ev.key === "[" ||
        ev.key === "]"
      ) {
        ev.preventDefault();
        if (!snapshot) return;
        const visibleTargets = resolveVisibleTargets();
        if (visibleTargets.length <= 1) return;
        const curIdx = visibleTargets.findIndex((item) =>
          item.kind === "group"
            ? viewMode === "groups" && snapshot!.activeGroupId === item.groupId
            : viewMode === "provider" &&
              snapshot!.activeAccount?.providerId === item.providerId &&
              snapshot!.activeAccount?.uuid === item.uuid
        );
        const delta = ev.key === "ArrowUp" || ev.key === "[" ? -1 : 1;
        const nextIdx =
          curIdx === -1
            ? delta > 0 ? 0 : visibleTargets.length - 1
            : (curIdx + delta + visibleTargets.length) % visibleTargets.length;
        const targetItem = visibleTargets[nextIdx];
        if (targetItem) {
          await activateSidebarTarget(targetItem);
        }
      }
    }
  });

  await Promise.all(subscriptions);
  void syncNativeLanguage();
  const initialStateSeq = stateEventSeq;
  // The backend emits the first full snapshot as soon as listeners are ready.
  // Reusing it avoids a second multi-megabyte `get_manager_state` response on
  // cold start. Fall back to the command only when no event arrived yet.
  if (!snapshot) {
    const initialState = await invoke<ManagerSnapshot>("get_manager_state");
    if (!snapshot || stateEventSeq === initialStateSeq) {
      snapshot = reconcileHistory(initialState, snapshot);
    }
  }
  document.documentElement.dataset.platform = snapshot.platform;
  await ensurePlatformStylesLoaded(snapshot.platform);
  syncAndroidDocumentZoom(clampUiZoomPercent(snapshot.settings.uiZoomPercent));
  applyTheme();
  syncViewModeFromSnapshot(snapshot);
  if (isMobilePlatform(snapshot.platform)) {
    void pollMobileSharedPayload();
    void addPluginListener<SharedIncomingPayload>("account-session", "sharedPayload", (payload) => {
      presentSharedPayload(payload);
    }).catch(() => {});
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden) void pollMobileSharedPayload();
    });
    window.addEventListener("focus", () => {
      void pollMobileSharedPayload();
    });
    const syncIosViewport = () => {
      const vv = window.visualViewport;
      if (!vv) return;
      const activeEl = document.activeElement as HTMLElement | null;
      const hasEditableFocus = Boolean(
        activeEl &&
          (activeEl.tagName === "INPUT" ||
            activeEl.tagName === "TEXTAREA" ||
            activeEl.isContentEditable)
      );
      const keyboardVisible = hasEditableFocus && vv.height < window.innerHeight - 150;
      if (keyboardVisible) {
        // Android 的页面缩放会再次放大固定定位的尺寸，先把可视区域换算为布局尺寸。
        const zoom = Number(document.documentElement.style.zoom) || 1;
        document.documentElement.classList.add("ios-kb-open");
        document.documentElement.style.setProperty("--ios-vv-height", `${Math.floor(vv.height / zoom)}px`);
        document.documentElement.style.setProperty(
          "--ios-vv-top",
          `${Math.max(0, Math.round(vv.offsetTop / zoom))}px`
        );
      } else {
        document.documentElement.classList.remove("ios-kb-open");
        document.documentElement.style.removeProperty("--ios-vv-height");
        document.documentElement.style.removeProperty("--ios-vv-top");
      }
    };
    const handleRotateOrResize = () => {
      window.scrollTo(0, 0);
      syncIosViewport();
    };
    syncIosViewport();
    window.visualViewport?.addEventListener("resize", syncIosViewport);
    window.visualViewport?.addEventListener("scroll", syncIosViewport);
    window.addEventListener("resize", handleRotateOrResize);
    window.addEventListener("pageshow", handleRotateOrResize);
    window.addEventListener("orientationchange", () => {
      handleRotateOrResize();
      window.setTimeout(handleRotateOrResize, 120);
      window.setTimeout(handleRotateOrResize, 350);
    });
    document.addEventListener("focusin", () => {
      window.setTimeout(syncIosViewport, 80);
    });
    document.addEventListener("focusout", () => {
      window.setTimeout(handleRotateOrResize, 60);
    });
    initMobileTouchGestures({
      isEnabled: () => Boolean(snapshot && isMobilePlatform(snapshot.platform)),
      canSwipeBack: () => {
        if (modal.kind !== "none") return true;
        return Boolean(
          snapshot &&
            viewMode === "groups" &&
            !mobileGroupListOpen &&
            snapshot.activeGroupId &&
            snapshot.groupChats.some((g) => g.id === snapshot!.activeGroupId)
        );
      },
      onSwipeBack: () => {
        const backFn = (window as unknown as { __maamHandleAndroidBack?: () => boolean })
          .__maamHandleAndroidBack;
        if (backFn) {
          backFn();
        }
      },
      onSwipeTab: (dir) => {
        const tabs: MobileTab[] = ["messages", "contacts", "me"];
        const idx = tabs.indexOf(mobileTab);
        if (idx < 0) return;
        const nextIdx = dir === "next" ? Math.min(tabs.length - 1, idx + 1) : Math.max(0, idx - 1);
        if (nextIdx !== idx) {
          mobileTab = tabs[nextIdx];
          mobileQuickMenuOpen = false;
          render();
        }
      },
    });
  }
  window.addEventListener("online", () => {
    if (failedDirectRetry || failedGroupRetry) {
      showInlineNotice(t("网络已恢复，可点击发送栏「立即重试」重发消息"));
    }
  });
  render();
  syncDesktopLeftPaneWidthToBackend(true);
  scheduleDesktopLayoutSyncAfterZoom();
  let lastDesktopDrawerEligible = canShowDesktopDrawer();
  let layoutResizeRafId: number | null = null;
  const handleDesktopLayoutChange = () => {
    if (activeRoutePicker) closeRoutePicker();
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    if (layoutResizeRafId !== null) return;
    layoutResizeRafId = requestAnimationFrame(() => {
      layoutResizeRafId = null;
      if (!snapshot || isMobilePlatform(snapshot.platform)) return;
      const nextEligible = canShowDesktopDrawer();
      if (nextEligible !== lastDesktopDrawerEligible) {
        lastDesktopDrawerEligible = nextEligible;
        rerenderPreservingScroll();
      } else {
        applyDesktopSidebarDom(false);
      }
      syncDesktopLeftPaneWidthToBackend(false);
      syncBuiltinBrowserLayoutToBackend(false);
    });
  };
  window.addEventListener("resize", handleDesktopLayoutChange);
  window.visualViewport?.addEventListener("resize", handleDesktopLayoutChange);
  window.setInterval(refreshQuotaTimes, 60_000);
  document.addEventListener("visibilitychange", () => refreshQuotaTimes());
  window.setTimeout(() => {
    refreshMissingProxyHealthForAllProviders(snapshot);
  }, 2500);
  setTimeout(() => {
    void maybeAutoCheckForUpdates();
  }, 3000);
  window.setInterval(() => {
    void maybeAutoCheckForUpdates();
  }, 30 * 60 * 1000);
  await listen("main-window-focused", () => {
    if (clearUnreadForActiveSelection(snapshot)) {
      scheduleCoalescedRender();
    }
  });

  window.addEventListener("focus", () => {
    if (clearUnreadForActiveSelection(snapshot)) {
      rerenderPreservingScroll();
    }
    void maybeAutoCheckForUpdates();
  });
  window.addEventListener("blur", () => {
    hideQuotaHoverPopover();
  });
  document.addEventListener("mousedown", () => {
    hideQuotaHoverPopover();
  });
  document.addEventListener(
    "scroll",
    (ev) => {
      if (!activeQuotaHoverKey || Date.now() < suppressQuotaScrollHideUntil) return;
      const target = ev.target as HTMLElement | null;
      if (target && target.closest?.(".wx-list-scroll, .account-list")) {
        hideQuotaHoverPopover();
      }
    },
    true
  );
  document.addEventListener("mouseover", (ev) => {
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    const strip = (ev.target as HTMLElement | null)?.closest<HTMLElement>(
      "[data-quota-hover-provider][data-quota-hover-uuid]"
    );
    if (!strip) return;
    showQuotaHoverPopover(strip);
  });
  document.addEventListener("mouseout", (ev) => {
    if (!activeQuotaHoverKey) return;
    const strip = (ev.target as HTMLElement | null)?.closest<HTMLElement>(
      "[data-quota-hover-provider][data-quota-hover-uuid]"
    );
    if (!strip || !strip.isConnected) return;
    const rel = ev.relatedTarget as HTMLElement | null;
    if (rel && strip.contains(rel)) return;
    hideQuotaHoverPopover();
  });

  window.addEventListener("online", () => {
    void maybeAutoCheckForUpdates();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") {
      if (deferredRenderWhileHidden) {
        deferredRenderWhileHidden = false;
        scheduleCoalescedRender();
      }
      if (clearUnreadForActiveSelection(snapshot)) {
        rerenderPreservingScroll();
      }
      void maybeAutoCheckForUpdates();
    }
  });
}

let imQrPollSeq = 0;
let imStatusPollTimer: number | null = null;

function stopImStatusPolling(): void {
  if (imStatusPollTimer !== null) {
    window.clearInterval(imStatusPollTimer);
    imStatusPollTimer = null;
  }
}

function startImStatusPolling(targetModal: Extract<ModalMode, { kind: "settings" }>): void {
  stopImStatusPolling();
  imStatusPollTimer = window.setInterval(() => {
    if (modal !== targetModal || modal.kind !== "settings" || isMobilePlatform(snapshot?.platform ?? "")) {
      stopImStatusPolling();
      return;
    }
    if (document.hidden || modal.tab !== "integrations") return;
    void invoke<ImChannelRuntimeStatus[]>("get_im_channel_statuses")
      .catch(() => null)
      .then((list) => {
        if (modal !== targetModal || modal.kind !== "settings" || modal.tab !== "integrations") return;
        if (list && JSON.stringify(list) !== JSON.stringify(targetModal.imStatuses ?? [])) {
          targetModal.imStatuses = list;
          scheduleCoalescedRender();
        }
      });
  }, 2000);
}

function parseWhitelistInput(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/[\n,，]+/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
}

function createDraftImChannel(kind: ImChannelKind, state: ManagerSnapshot): ImChannelConfig {
  const firstGroup = state.groupChats[0];
  const firstAcc = state.accounts.find((a) => a.authState === "authenticated") ?? state.accounts[0];
  const firstExt = state.externalAgents[0];
  const fallbackAcc: AccountKey | null = firstAcc
    ? { providerId: firstAcc.providerId, uuid: firstAcc.uuid }
    : firstExt
    ? { providerId: firstExt.kind === "openai_api" ? "api" : "cli", uuid: firstExt.id }
    : null;
  return {
    id: "",
    name: kind === "wechat_ilink" ? t("微信 iLink 助手") : t("QQ 机器人"),
    kind,
    enabled: false,
    targetKind: firstGroup ? "group" : "direct",
    targetGroupId: firstGroup?.id ?? null,
    targetAccount: fallbackAcc,
    replyMode: "summary",
    allowAllSenders: false,
    allowedSenders: [],
    wechatBaseUrl: "https://ilinkai.weixin.qq.com",
    wechatBotToken: "",
    wechatBotId: "",
    wechatUserId: "",
    wechatUpdatesBuf: "",
    qqAppId: "",
    qqClientSecret: "",
    qqSandbox: false,
  };
}

function renderImChannelsSettingsCard(
  m: Extract<ModalMode, { kind: "settings" }>,
  state: ManagerSnapshot
): string {
  const channels = state.settings.imChannels ?? [];
  const statusMap = new Map<string, ImChannelRuntimeStatus>();
  for (const st of m.imStatuses ?? []) {
    statusMap.set(st.id, st);
  }
  const saving = Boolean(m.saving) || Boolean(m.imSaving);

  const directOptions: { val: string; label: string }[] = [];
  for (const acc of state.accounts) {
    const prov = state.providers.find((p) => p.id === acc.providerId);
    const pname = prov ? localizeProviderShortName(prov) : acc.providerId;
    directOptions.push({
      val: `${acc.providerId}::${acc.uuid}`,
      label: `${pname} · ${localizeAccountAlias(acc.alias)}`,
    });
  }
  for (const ext of state.externalAgents) {
    const pid = ext.kind === "openai_api" ? "api" : "cli";
    directOptions.push({
      val: `${pid}::${ext.id}`,
      label: `${ext.kind === "openai_api" ? "API" : "CLI"} · ${ext.name}`,
    });
  }

  const listHtml = channels.length
    ? `<div class="im-channel-list">
        ${channels
          .map((ch) => {
            const st = statusMap.get(ch.id);
            const pillCls = st?.connected ? "ok" : st?.lastError ? "err" : "";
            const pillTxt = st?.stateLabel || (ch.enabled ? t("正在运行") : t("已停用"));
            const kindLbl = ch.kind === "wechat_ilink" ? t("微信 iLink") : t("QQ 机器人");
            let targetDesc = t("绑定：未选择目标");
            if (ch.targetKind === "group" && ch.targetGroupId) {
              const g = state.groupChats.find((x) => x.id === ch.targetGroupId);
              targetDesc = g ? t("绑定：群聊「{0}」", g.name) : t("绑定：未选择目标");
            } else if (ch.targetKind === "direct" && ch.targetAccount) {
              const k = `${ch.targetAccount.providerId}::${ch.targetAccount.uuid}`;
              const matched = directOptions.find((d) => d.val === k);
              targetDesc = t("绑定：单聊「{0}」", matched ? matched.label : k);
            }
            const lastSender = st?.lastSenderId ?? "";
            const canQuickAllow =
              Boolean(lastSender) &&
              !ch.allowAllSenders &&
              !ch.allowedSenders.includes(lastSender);
            return `
              <div class="im-channel-item">
                <div class="im-channel-item-head">
                  <div class="im-channel-item-meta">
                    <strong>${escapeHtml(ch.name)}</strong>
                    <span class="shortcut-status-pill">${escapeHtml(kindLbl)}</span>
                    <span class="shortcut-status-pill ${pillCls}" title="${escapeHtml(st?.lastError ?? "")}">${escapeHtml(pillTxt)}</span>
                  </div>
                  <div class="bridge-actions-row">
                    <button class="btn mini-test-btn" data-im-toggle-id="${escapeHtml(ch.id)}" type="button" ${saving ? "disabled" : ""}>${ch.enabled ? t("停用") : t("启用")}</button>
                    <button class="btn mini-test-btn" data-im-edit-id="${escapeHtml(ch.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                    <button class="btn mini-test-btn danger" data-im-del-id="${escapeHtml(ch.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
                <div class="im-channel-item-meta">
                  <span>${escapeHtml(targetDesc)}</span>
                  <span>·</span>
                  <span>${tHtml("已处理 {0} 条", st?.handledCount ?? 0)}</span>
                  ${
                    lastSender
                      ? `<span>·</span><span>${tHtml("最近访客：{0}", escapeHtml(lastSender))}</span>`
                      : ""
                  }
                  ${
                    canQuickAllow
                      ? `<button class="btn mini-test-btn" data-im-allow-id="${escapeHtml(ch.id)}" data-im-allow-sender="${escapeHtml(lastSender)}" type="button" ${saving ? "disabled" : ""}>${tHtml("加入白名单")}</button>`
                      : ""
                  }
                </div>
                ${st?.lastError ? `<div class="modal-hint error-hint">${escapeHtml(st.lastError)}</div>` : ""}
              </div>
            `;
          })
          .join("")}
      </div>`
    : `<div class="modal-hint">${tHtml("暂未配置外部消息通道。接入后可在微信或 QQ 里直接给 AgentMe 群聊或单聊账号发指令并接收回复。")}</div>`;

  const ed = m.imEditing;
  const editorHtml = ed
    ? (() => {
        const isWx = ed.kind === "wechat_ilink";
        const edTitle = ed.id
          ? t("编辑通道：{0}", ed.name)
          : t("新建通道：{0}", isWx ? t("微信 iLink") : t("QQ 机器人"));
        const targetSelectHtml =
          ed.targetKind === "group"
            ? `<select id="modal-im-target-select" class="modal-input" ${saving ? "disabled" : ""}>
                ${
                  state.groupChats.length
                    ? state.groupChats
                        .map(
                          (g) =>
                            `<option value="${escapeHtml(g.id)}" ${ed.targetGroupId === g.id ? "selected" : ""}>${escapeHtml(g.name)}</option>`
                        )
                        .join("")
                    : `<option value="">${tHtml("未发现可用群聊")}</option>`
                }
              </select>`
            : `<select id="modal-im-target-select" class="modal-input" ${saving ? "disabled" : ""}>
                ${
                  directOptions.length
                    ? directOptions
                        .map((d) => {
                          const cur = ed.targetAccount
                            ? `${ed.targetAccount.providerId}::${ed.targetAccount.uuid}`
                            : "";
                          return `<option value="${escapeHtml(d.val)}" ${cur === d.val ? "selected" : ""}>${escapeHtml(d.label)}</option>`;
                        })
                        .join("")
                    : `<option value="">${tHtml("未发现可用账号")}</option>`
                }
              </select>`;

        const wxHtml = `
          <div class="bridge-actions-row">
            <button id="modal-im-wx-qr-btn" class="btn mini-test-btn" type="button" ${saving || m.imWechatQrPolling ? "disabled" : ""}>${
              m.imWechatQrPolling
                ? t("正在获取二维码...")
                : ed.wechatBotToken
                ? t("重新扫码")
                : t("微信扫码绑定")
            }</button>
            <span class="shortcut-status-pill ${ed.wechatBotToken ? "ok" : ""}">${
              ed.wechatBotToken ? tHtml("微信已登录") : tHtml("尚未扫码绑定")
            }</span>
            ${ed.wechatUserId ? `<span class="modal-hint">${escapeHtml(ed.wechatUserId)}</span>` : ""}
          </div>
          ${
            m.imWechatQr
              ? `<div class="im-qr-box">
                  <img src="${escapeHtml(m.imWechatQr.qrSvgDataUrl)}" alt="WeChat QR" />
                  <div>
                    <div class="modal-hint">${escapeHtml(m.imWechatQrStatus || t("请使用微信扫描上方二维码"))}</div>
                  </div>
                </div>`
              : m.imWechatQrStatus
              ? `<div class="modal-hint ok-hint">${escapeHtml(m.imWechatQrStatus)}</div>`
              : ""
          }
          <div>
            <label class="bridge-sub-label" for="modal-im-wx-url-input">${tHtml("iLink 服务地址（默认官方）")}</label>
            <input id="modal-im-wx-url-input" class="modal-input" type="text" value="${escapeHtml(ed.wechatBaseUrl)}" ${saving ? "disabled" : ""} />
          </div>
        `;

        const qqHtml = `
          <div class="bridge-grid">
            <div>
              <label class="bridge-sub-label" for="modal-im-qq-appid-input">${tHtml("AppID")}</label>
              <input id="modal-im-qq-appid-input" class="modal-input" type="text" value="${escapeHtml(ed.qqAppId)}" ${saving ? "disabled" : ""} />
            </div>
            <div>
              <label class="bridge-sub-label" for="modal-im-qq-secret-input">${tHtml("AppSecret")}</label>
              <input id="modal-im-qq-secret-input" class="modal-input" type="password" value="${escapeHtml(ed.qqClientSecret)}" ${saving ? "disabled" : ""} />
            </div>
          </div>
          <label class="setting-row" for="modal-im-qq-sandbox-checkbox">
            <span class="setting-label">${tHtml("使用 QQ 沙箱环境")}</span>
            <input id="modal-im-qq-sandbox-checkbox" class="setting-checkbox" type="checkbox" ${ed.qqSandbox ? "checked" : ""} ${saving ? "disabled" : ""} />
          </label>
        `;

        return `
          <div class="im-channel-editor">
            <div class="setting-field-head">
              <strong>${escapeHtml(edTitle)}</strong>
              <button id="modal-im-cancel-edit-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("收起")}</button>
            </div>
            <div class="bridge-grid">
              <div>
                <label class="bridge-sub-label" for="modal-im-name-input">${tHtml("通道名称")}</label>
                <input id="modal-im-name-input" class="modal-input" type="text" value="${escapeHtml(ed.name)}" ${saving ? "disabled" : ""} />
              </div>
              <div>
                <label class="bridge-sub-label" for="modal-im-reply-mode-select">${tHtml("回复回推模式")}</label>
                <select id="modal-im-reply-mode-select" class="modal-input" ${saving ? "disabled" : ""}>
                  <option value="summary" ${ed.replyMode === "summary" ? "selected" : ""}>${tHtml("智能汇总（推荐）")}</option>
                  <option value="all" ${ed.replyMode === "all" ? "selected" : ""}>${tHtml("全部成员回复")}</option>
                </select>
              </div>
            </div>
            <div class="bridge-grid">
              <div>
                <label class="bridge-sub-label" for="modal-im-target-kind-select">${tHtml("转发目标类型")}</label>
                <select id="modal-im-target-kind-select" class="modal-input" ${saving ? "disabled" : ""}>
                  <option value="group" ${ed.targetKind === "group" ? "selected" : ""}>${tHtml("群聊")}</option>
                  <option value="direct" ${ed.targetKind === "direct" ? "selected" : ""}>${tHtml("单聊账号")}</option>
                </select>
              </div>
              <div>
                <label class="bridge-sub-label" for="modal-im-target-select">${ed.targetKind === "group" ? tHtml("目标群聊") : tHtml("目标账号")}</label>
                ${targetSelectHtml}
              </div>
            </div>
            <label class="setting-row" for="modal-im-enabled-checkbox">
              <span class="setting-label">${tHtml("启用该外部消息通道")}</span>
              <input id="modal-im-enabled-checkbox" class="setting-checkbox" type="checkbox" ${ed.enabled ? "checked" : ""} ${saving ? "disabled" : ""} />
            </label>
            ${isWx ? wxHtml : qqHtml}
            <label class="setting-row" for="modal-im-allow-all-checkbox">
              <span class="setting-label">${tHtml("放行所有发送者（关闭则仅限白名单，建议仅测试开启）")}</span>
              <input id="modal-im-allow-all-checkbox" class="setting-checkbox" type="checkbox" ${ed.allowAllSenders ? "checked" : ""} ${saving ? "disabled" : ""} />
            </label>
            <div>
              <label class="bridge-sub-label" for="modal-im-whitelist-input">${tHtml("发送者白名单（每行一个或逗号分隔 openid / wxid）")}</label>
              <textarea id="modal-im-whitelist-input" class="modal-input" rows="2" ${saving ? "disabled" : ""}>${escapeHtml(ed.allowedSenders.join("\n"))}</textarea>
            </div>
            <div class="bridge-actions-row">
              <button id="modal-im-save-btn" class="btn mini-test-btn primary" type="button" ${saving ? "disabled" : ""}>${m.imSaving ? t("保存中...") : t("保存通道")}</button>
            </div>
          </div>
        `;
      })()
    : "";

  return `
    <div class="setting-field bridge-settings-card">
      <div class="setting-field-head">
        <span class="modal-desc">${tHtml("外部消息通道（微信 iLink / QQ 机器人）")}</span>
        <div class="bridge-actions-row">
          <button id="modal-im-add-wx-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 添加微信 iLink")}</button>
          <button id="modal-im-add-qq-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 添加 QQ 机器人")}</button>
        </div>
      </div>
      ${listHtml}
      ${editorHtml}
      ${m.imMessage ? `<div class="modal-hint ok-hint">${escapeHtml(m.imMessage)}</div>` : ""}
    </div>
  `;
}

async function saveImChannelFromSettings(
  cur: Extract<ModalMode, { kind: "settings" }>,
  cfg: ImChannelConfig,
  noticeMsg: string,
  closeEditor: boolean
): Promise<void> {
  cur.imSaving = true;
  cur.error = undefined;
  cur.imMessage = null;
  render();
  try {
    const res = await invoke<ImChannelSaveResponse>("save_im_channel", { channel: cfg });
    snapshot = res.snapshot;
    if (modal === cur) {
      cur.imStatuses = res.statuses;
      cur.imMessage = noticeMsg;
      if (closeEditor) {
        imQrPollSeq += 1;
        cur.imEditing = null;
        cur.imWechatQr = null;
        cur.imWechatQrStatus = null;
        cur.imWechatQrPolling = false;
      }
      window.setTimeout(() => {
        if (modal !== cur || modal.kind !== "settings") return;
        void invoke<ImChannelRuntimeStatus[]>("get_im_channel_statuses")
          .then((list) => {
            if (modal === cur && modal.kind === "settings" && JSON.stringify(list) !== JSON.stringify(cur.imStatuses ?? [])) {
              cur.imStatuses = list;
              scheduleCoalescedRender();
            }
          })
          .catch(() => {});
      }, 500);
    }
  } catch (err) {
    if (modal === cur) {
      cur.error = String(err);
    }
  } finally {
    if (modal === cur) {
      cur.imSaving = false;
      render();
    }
  }
}

function bindImChannelEvents(): void {
  const openEditorForKind = (kind: ImChannelKind) => {
    if (modal.kind !== "settings" || !snapshot) return;
    imQrPollSeq += 1;
    modal.imEditing = createDraftImChannel(kind, snapshot);
    modal.imWechatQr = null;
    modal.imWechatQrStatus = null;
    modal.imWechatQrPolling = false;
    modal.error = undefined;
    render();
  };

  document.querySelector("#modal-im-add-wx-btn")?.addEventListener("click", () => {
    openEditorForKind("wechat_ilink");
  });
  document.querySelector("#modal-im-add-qq-btn")?.addEventListener("click", () => {
    openEditorForKind("qq_bot");
  });

  document.querySelectorAll<HTMLElement>("[data-im-edit-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || !snapshot) return;
      const found = (snapshot.settings.imChannels ?? []).find((c) => c.id === btn.dataset.imEditId);
      if (!found) return;
      imQrPollSeq += 1;
      modal.imEditing = { ...found, allowedSenders: [...found.allowedSenders] };
      modal.imWechatQr = null;
      modal.imWechatQrStatus = null;
      modal.imWechatQrPolling = false;
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-im-toggle-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || !snapshot || modal.imSaving) return;
      const found = (snapshot.settings.imChannels ?? []).find((c) => c.id === btn.dataset.imToggleId);
      if (!found) return;
      const next = { ...found, enabled: !found.enabled, allowedSenders: [...found.allowedSenders] };
      void saveImChannelFromSettings(modal, next, t("已保存通道「{0}」", next.name), false);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-im-allow-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || !snapshot || modal.imSaving) return;
      const found = (snapshot.settings.imChannels ?? []).find((c) => c.id === btn.dataset.imAllowId);
      const sid = btn.dataset.imAllowSender ?? "";
      if (!found || !sid) return;
      const nextList = Array.from(new Set([...found.allowedSenders, sid]));
      const next = { ...found, allowedSenders: nextList };
      void saveImChannelFromSettings(modal, next, t("已将 {0} 加入白名单并保存", sid), false);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-im-del-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "settings" || cur.imSaving) return;
      const cid = btn.dataset.imDelId ?? "";
      if (!cid) return;
      cur.imSaving = true;
      cur.error = undefined;
      render();
      try {
        const res = await invoke<ImChannelSaveResponse>("delete_im_channel", { channelId: cid });
        snapshot = res.snapshot;
        if (modal === cur) {
          cur.imStatuses = res.statuses;
          if (cur.imEditing?.id === cid) cur.imEditing = null;
          cur.imMessage = t("已删除通道");
        }
      } catch (err) {
        if (modal === cur) cur.error = String(err);
      } finally {
        if (modal === cur) {
          cur.imSaving = false;
          render();
        }
      }
    });
  });

  document.querySelector("#modal-im-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings") return;
    imQrPollSeq += 1;
    modal.imEditing = null;
    modal.imWechatQr = null;
    modal.imWechatQrStatus = null;
    modal.imWechatQrPolling = false;
    render();
  });

  document.querySelector<HTMLInputElement>("#modal-im-name-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.name = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLSelectElement>("#modal-im-reply-mode-select")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.replyMode = (ev.currentTarget as HTMLSelectElement).value as ImChannelReplyMode;
    }
  });
  document.querySelector<HTMLSelectElement>("#modal-im-target-kind-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "settings" || !modal.imEditing || !snapshot) return;
    const tk = (ev.currentTarget as HTMLSelectElement).value as ImChannelTargetKind;
    modal.imEditing.targetKind = tk;
    if (tk === "group" && !modal.imEditing.targetGroupId && snapshot.groupChats[0]) {
      modal.imEditing.targetGroupId = snapshot.groupChats[0].id;
    }
    if (tk === "direct" && !modal.imEditing.targetAccount) {
      const firstAcc = snapshot.accounts[0];
      const firstExt = snapshot.externalAgents[0];
      if (firstAcc) {
        modal.imEditing.targetAccount = { providerId: firstAcc.providerId, uuid: firstAcc.uuid };
      } else if (firstExt) {
        modal.imEditing.targetAccount = {
          providerId: firstExt.kind === "openai_api" ? "api" : "cli",
          uuid: firstExt.id,
        };
      }
    }
    render();
  });
  document.querySelector<HTMLSelectElement>("#modal-im-target-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "settings" || !modal.imEditing) return;
    const val = (ev.currentTarget as HTMLSelectElement).value;
    if (modal.imEditing.targetKind === "group") {
      modal.imEditing.targetGroupId = val || null;
    } else if (val.includes("::")) {
      const idx = val.indexOf("::");
      modal.imEditing.targetAccount = {
        providerId: val.slice(0, idx),
        uuid: val.slice(idx + 2),
      };
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-enabled-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.enabled = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-allow-all-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.allowAllSenders = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLTextAreaElement>("#modal-im-whitelist-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.allowedSenders = parseWhitelistInput(
        (ev.currentTarget as HTMLTextAreaElement).value
      );
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-wx-url-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.wechatBaseUrl = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-qq-appid-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.qqAppId = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-qq-secret-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.qqClientSecret = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-qq-sandbox-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.qqSandbox = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector("#modal-im-wx-qr-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "settings" || !cur.imEditing || cur.imWechatQrPolling) return;
    const seq = ++imQrPollSeq;
    cur.imWechatQrPolling = true;
    cur.error = undefined;
    cur.imWechatQrStatus = t("正在获取二维码...");
    render();
    try {
      const start = await invoke<ImWechatQrStartResult>("start_wechat_ilink_qr_login", {
        baseUrl: cur.imEditing.wechatBaseUrl || "https://ilinkai.weixin.qq.com",
      });
      if (modal !== cur || imQrPollSeq !== seq || !cur.imEditing) return;
      cur.imWechatQr = start;
      cur.imWechatQrPolling = false;
      cur.imWechatQrStatus = t("请使用微信扫描上方二维码");
      render();

      for (let i = 0; i < 45; i++) {
        if (modal !== cur || imQrPollSeq !== seq || !cur.imEditing) return;
        const poll = await invoke<ImWechatQrPollResult>("poll_wechat_ilink_qr_login", {
          baseUrl: start.baseUrl,
          qrcode: start.qrcode,
        });
        if (modal !== cur || imQrPollSeq !== seq || !cur.imEditing) return;
        const prevStatusMsg: string | null | undefined = cur.imWechatQrStatus;
        if (poll.message) cur.imWechatQrStatus = poll.message;
        if (poll.status === "confirmed" && poll.botToken) {
          cur.imEditing.wechatBotToken = poll.botToken;
          if (poll.botId) cur.imEditing.wechatBotId = poll.botId;
          if (poll.userId) {
            cur.imEditing.wechatUserId = poll.userId;
            if (!cur.imEditing.allowedSenders.includes(poll.userId)) {
              cur.imEditing.allowedSenders.push(poll.userId);
            }
          }
          if (poll.baseUrl) cur.imEditing.wechatBaseUrl = poll.baseUrl;
          cur.imEditing.enabled = true;
          cur.imWechatQr = null;
          render();
          return;
        }
        if (poll.status === "expired") {
          cur.imWechatQr = null;
          render();
          return;
        }
        if (cur.imWechatQrStatus !== prevStatusMsg) {
          scheduleCoalescedRender();
        }
        await new Promise((r) => setTimeout(r, 800));
      }
      if (modal === cur && imQrPollSeq === seq) {
        cur.imWechatQr = null;
        cur.imWechatQrStatus = t("二维码已过期，请重新生成");
        render();
      }
    } catch (err) {
      if (modal === cur && imQrPollSeq === seq) {
        cur.imWechatQrPolling = false;
        cur.error = String(err);
        render();
      }
    }
  });

  document.querySelector("#modal-im-save-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || !modal.imEditing || modal.imSaving) return;
    const wlEl = document.querySelector<HTMLTextAreaElement>("#modal-im-whitelist-input");
    if (wlEl) {
      modal.imEditing.allowedSenders = parseWhitelistInput(wlEl.value);
    }
    const ed = { ...modal.imEditing, allowedSenders: [...modal.imEditing.allowedSenders] };
    if (ed.enabled && ed.kind === "wechat_ilink" && !ed.wechatBotToken.trim()) {
      modal.error = t("请先扫描微信二维码完成绑定");
      render();
      return;
    }
    void saveImChannelFromSettings(modal, ed, t("已保存通道「{0}」", ed.name), true);
  });
}

(window as unknown as { __maamHandleAndroidBack?: () => boolean }).__maamHandleAndroidBack =
  (): boolean => {
    if (mobileQuickMenuOpen) {
      mobileQuickMenuOpen = false;
      render();
      return true;
    }
    if (modal.kind === "cue-auth") {
      if (directTopicsOpen) {
        directTopicsOpen = false;
        rerenderPreservingScroll();
        return true;
      }
      if (directSearchOpen) {
        directSearchOpen = false;
        directSearchQuery = "";
        rerenderPreservingScroll();
        return true;
      }
    }
    if (modal.kind !== "none") {
      if (isModalCloseBlocked(modal)) {
        return true;
      }
      void closeCurrentModal();
      return true;
    }
    if (snapshot && isMobilePlatform(snapshot.platform)) {
      const showGroupStage =
        viewMode === "groups" &&
        !mobileGroupListOpen &&
        Boolean(
          snapshot.activeGroupId &&
            snapshot.groupChats.some((g) => g.id === snapshot!.activeGroupId)
        );
      if (showGroupStage) {
        if (mobileGroupToolsOpen) {
          mobileGroupToolsOpen = false;
          rerenderPreservingScroll();
          return true;
        }
        if (groupSearchOpen) {
          groupSearchOpen = false;
          groupSearchQuery = "";
          rerenderPreservingScroll();
          return true;
        }
        mobileGroupToolsOpen = false;
        groupSearchOpen = false;
        mobileGroupListOpen = true;
        render();
        return true;
      }
      if (mobileTab !== "messages") {
        if (mobileTab === "contacts" && mobileContactQuery.trim().length > 0) {
          mobileContactQuery = "";
          render();
          return true;
        }
        mobileTab = "messages";
        mobileQuickMenuOpen = false;
        render();
        return true;
      }
      if (mobileMessagesQuery.trim().length > 0) {
        mobileMessagesQuery = "";
        render();
        return true;
      }
    }
    return false;
  };

void bootstrap();
