import type {
  AccountKey,
  AccountRecord,
  AccountUsageMetricsSummary,
  BrowserBridgeStatus,
  CloudSyncConfigQrResult,
  CloudSyncProvider,
  ExportSyncBundleResponse,
  ExternalAgentKind,
  GroupChatRecord,
  GroupMemberRole,
  GroupSharedSkill,
  ImChannelConfig,
  ImChannelRuntimeStatus,
  ImWechatQrStartResult,
  LanSyncShareInfo,
  ProviderId,
  ProxyTestResult,
  SelfHostedDeviceInfo,
  SiteAdaptersSnapshot,
  SubscriptionNode,
  SyncImportSummary,
} from "../types";

export type AccountDraft = {
  draft: string;
  proxyDraft: string;
  proxyViaRelayDraft?: boolean;
  proxyPoolIdDraft: string;
  proxyPoolNodeIdDraft: string;
  customProxyMode?: boolean;
  timezoneDraft: string;
  cookieDraft?: string;
  cookieImporting?: boolean;
  error?: string;
  saving?: boolean;
  proxyTesting?: boolean;
  proxyRotating?: boolean;
  proxyTestResult?: ProxyTestResult | null;
  confirmClear?: boolean;
  lightweightChat?: boolean;
  keepReady?: boolean;
};

export type ProxyPoolNodeTestResult = {
  nodeId?: string;
  proxy: string;
  ok: boolean;
  latencyMs: number;
  targetBlocked?: boolean;
  message: string;
};

export type ProxyPoolSubLatency = Omit<ProxyPoolNodeTestResult, "nodeId" | "proxy"> & {
  measuredAt: number;
};

export type AccountProxyHealthResult = {
  providerId: ProviderId;
  uuid: string;
  configured: boolean;
  ok: boolean;
  latencyMs: number | null;
  targetBlocked?: boolean;
  message: string;
  routeLabel?: string;
};

export type SettingsTab = "general" | "automation" | "notifications" | "integrations" | "network";

export type ModalMode =
  | { kind: "none" }
  | ({ kind: "add"; providerId: ProviderId } & AccountDraft)
  | ({ kind: "rename"; account: AccountRecord } & AccountDraft)
  | { kind: "remove"; account: AccountRecord }
  | {
      kind: "proxy-pool";
      poolId: string | null;
      nameDraft: string;
      proxiesDraft: string;
      timezoneDraft: string;
      bypassTunDraft: boolean;
      dynamicRotatingDraft: boolean;
      selectedAccounts: AccountKey[];
      sourceTab: "sub" | "manual";
      subUrlDraft: string;
      subFilterDraft: string;
      subNodes: SubscriptionNode[];
      subFetching?: boolean;
      subError?: string;
      subTestMap?: Record<string, ProxyPoolSubLatency>;
      testing?: boolean;
      testResults?: (ProxyPoolSubLatency & { proxy: string })[];
      saving?: boolean;
      error?: string;
      relayEnabledDraft: boolean;
      relayPoolIdDraft: string;
      relayNodeIdDraft: string;
      relayManualUrlDraft: string;
      relayBypassTunDraft: boolean;
      relaySaving?: boolean;
      relayError?: string;
      relaySavedMsg?: string;
    }
  | {
      kind: "group";
      group?: GroupChatRecord;
      nameDraft: string;
      selectedMembers: AccountKey[];
      presetId?: string;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "group-knowledge";
      group: GroupChatRecord;
      tab: "context" | "skills" | "roles" | "adapters";
      contextDraft: string;
      skillsDraft: GroupSharedSkill[];
      rolesDraft: GroupMemberRole[];
      skillNameDraft: string;
      skillDescDraft: string;
      skillContentDraft: string;
      editingSkillId: string | null;
      adaptersSnap?: SiteAdaptersSnapshot | null;
      adaptersJsonDraft: string;
      adaptersLoaded?: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "external-agents";
      editingId: string | null;
      formKind: ExternalAgentKind;
      nameDraft: string;
      baseUrlDraft: string;
      apiKeyDraft: string;
      modelDraft: string;
      commandDraft: string;
      argsDraft: string;
      workdirDraft: string;
      error?: string;
      saving?: boolean;
    }
  | { kind: "delete-group"; group: GroupChatRecord }
  | { kind: "notes-mobile"; query: string }
  | {
      kind: "note-editor";
      noteId: string | null;
      titleDraft: string;
      contentDraft: string;
      tagsDraft: string;
      pinnedDraft: boolean;
      sourceLabelDraft: string | null;
      previewMode: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "note-picker";
      target: "direct" | "group";
      query: string;
    }
  | {
      kind: "settings";
      tab: SettingsTab;
      minimizeToTray: boolean;
      globalShortcut: string;
      autoApprove: boolean;
      isolateSameProxyKeepAlive: boolean;
      maxWarmDesktopViews: number;
      idleReclaimMins: number;
      silentSyncIntervalMins: number;
      enableProtocolTransport: boolean;
      uiZoomPercent: number;
      replyNotificationEnabled: boolean;
      replySoundEnabled: boolean;
      replySoundPreset: string;
      replySoundVolume: number;
      replySoundCustomName: string | null;
      replySoundCustomDataUrl: string | null;
      clearReplySoundCustom: boolean;
      notifyOnlyWhenBackground: boolean;
      lowQuotaAlertThresholdPct: number;
      autoFailoverEnabled: boolean;
      persistentKeepAliveEnabled: boolean;
      bridgeEnabled: boolean;
      bridgePort: number;
      bridgeMaxSteps: number;
      bridgeRequireApproval: boolean;
      bridgeStatus?: BrowserBridgeStatus | null;
      bridgeSaving?: boolean;
      bridgeMessage?: string | null;
      imStatuses?: ImChannelRuntimeStatus[];
      imEditing?: ImChannelConfig | null;
      imSaving?: boolean;
      imMessage?: string | null;
      imWechatQr?: ImWechatQrStartResult | null;
      imWechatQrStatus?: string | null;
      imWechatQrPolling?: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "sync";
      tab: "lan" | "webdav" | "file";
      includeProxy: boolean;
      selectedAccountKeys: string[];
      accountPickerExpanded: boolean;
      relayEnabled: boolean;
      relayUrlDraft: string;
      lanSharePassDraft: string;
      lanShareInfo?: LanSyncShareInfo | null;
      lanShareBusy?: boolean;
      lanPullAddrDraft: string;
      lanPullPassDraft: string;
      lanPullBusy?: boolean;
      lanScanBusy?: boolean;
      cloudProvider: CloudSyncProvider;
      cloudDraftsByProvider?: Partial<
        Record<
          CloudSyncProvider,
          {
            url: string;
            username: string;
            password: string;
            filename: string;
            authHeaderName: string;
            authToken: string;
            gistId: string;
            slotId: string;
          }
        >
      >;
      webdavUrlDraft: string;
      webdavUserDraft: string;
      webdavPassDraft: string;
      webdavFilenameDraft: string;
      cloudAuthHeaderDraft: string;
      cloudAuthTokenDraft: string;
      cloudGistIdDraft: string;
      cloudSlotIdDraft: string;
      webdavSyncPassDraft: string;
      webdavAutoEnabled: boolean;
      webdavAutoPullStartup: boolean;
      cloudAutoPushOnAuth: boolean;
      cloudAutoPullOnResume: boolean;
      webdavAutoIntervalMins: number;
      webdavAutoIncludeProxy: boolean;
      selfHostedAuthMode: "login" | "register";
      selfHostedPassDraft: string;
      selfHostedInviteDraft: string;
      selfHostedRealtimeEnabled: boolean;
      selfHostedAuthBusy?: boolean;
      selfHostedPullEventsBusy?: boolean;
      selfHostedDevicesBusy?: boolean;
      selfHostedDevicesOpen?: boolean;
      selfHostedDevices?: SelfHostedDeviceInfo[] | null;
      selfHostedRevokingId?: string | null;
      selfHostedLogoutBusy?: boolean;
      webdavTestBusy?: boolean;
      webdavPushBusy?: boolean;
      webdavPullBusy?: boolean;
      webdavAutoSaving?: boolean;
      cloudConfigQr?: CloudSyncConfigQrResult | null;
      cloudConfigQrBusy?: boolean;
      cloudConfigImportDraft: string;
      cloudConfigImportBusy?: boolean;
      webdavHint?: string;
      fileExportPassDraft: string;
      fileExportResult?: ExportSyncBundleResponse | null;
      fileExportBusy?: boolean;
      fileImportJsonDraft: string;
      fileImportFileName?: string;
      fileImportPassDraft: string;
      fileImportBusy?: boolean;
      importSummary?: SyncImportSummary | null;
      copyHint?: string;
      error?: string;
    }
  | { kind: "update" }
  | { kind: "cue-auth"; providerId?: ProviderId; uuid: string }
  | { kind: "team"; draft: import("../utils/teamwork").TeamDraft }
  | {
      kind: "custom-provider";
      nameDraft: string;
      shortNameDraft: string;
      entryUrlDraft: string;
      allowedHostsDraft: string;
      saving?: boolean;
      error?: string;
    }
  | {
      kind: "prompt-templates";
      editingId: string | null;
      shortcutDraft: string;
      titleDraft: string;
      contentDraft: string;
      saving?: boolean;
      error?: string;
    }
  | {
      kind: "dashboard";
      tab: "overview" | "metrics" | "tasks";
      providerFilter: string;
      statusFilter: "all" | "alerts" | "available";
      refreshingAll?: boolean;
      usageMetrics?: AccountUsageMetricsSummary | null;
      metricsLoading?: boolean;
      taskBusyId?: string | null;
      expandedMonitorDiffId?: string | null;
      taskForm?: {
        id: string | null;
        title: string;
        providerId: ProviderId;
        accountUuid: string;
        prompt: string;
        monitorUrl?: string | null;
        monitorCondition?: string;
        scheduleKind: "daily" | "interval";
        hour: number;
        minute: number;
        everyMins: number;
        enabled: boolean;
        autoFailoverOnLimit: boolean;
        notifyOnFinish: boolean;
      } | null;
      taskError?: string | null;
    }
  | {
      kind: "command-palette";
      query: string;
      selectedIdx: number;
    }
  | {
      kind: "media-preview";
      mediaKind: "image" | "video" | "audio" | "document" | "file";
      url: string;
      localPath?: string | null;
      mimeType?: string | null;
      name: string;
      textPreview?: string | null;
      sizeBytes?: number | null;
      loading?: boolean;
      loadedText?: string | null;
      previewWarnings?: string[];
      loadedBlobUrl?: string | null;
      pdfPages?: string[] | null;
      pdfPageCount?: number | null;
      error?: string | null;
    }
  | { kind: "bb-proxy"; saving: boolean; error?: string }
  | { kind: "muse-network"; uuid: string; link: string; saving: boolean; error?: string }
  | { kind: "bb-share-group"; saving: boolean; error?: string }
  | {
      kind: "bb-monitor";
      title: string;
      url: string;
      everyMins: number;
      notifyIm: boolean;
      monitorCondition: string;
      saving: boolean;
      error?: string;
    };

export type XiaodouQrState = {
  uuid: string;
  token: string;
  qrDataUrl: string;
  status: "loading" | "new" | "scanned" | "confirmed" | "expired" | "refused" | "error";
  message?: string;
};

export type DirectDraftAttachment = {
  name: string;
  mimeType: string;
  size: number;
  isBinary: boolean;
  textContent?: string;
  dataBase64?: string;
  previewDataUrl?: string;
  document?: File;
  documentWarnings?: string[];
  documentError?: string;
};

export type ProviderLogoSpec = { src: string; fullBleed: boolean; monoDark?: boolean };

export interface GlobalSearchHit {
  kind: "group" | "direct";
  groupId?: string;
  providerId?: string;
  accountUuid?: string;
  topicId?: string | null;
  msgId: string;
  title: string;
  badge: string;
  snippet: string;
  createdAtMs: number;
}

export type MobileTab = "messages" | "contacts" | "me";

export type DesktopSidebarLayout = {
  railVisible: boolean;
  listVisible: boolean;
  railWidth: number;
  listWidth: number;
};

export type ChatFilterPill = {
  id: string;
  label: string;
  hasUnread: boolean;
  hasAlert: boolean;
};

export type AccountPresenceState = "online" | "low" | "limited" | "offline" | "unknown";

export type SidebarQuotaTone = "normal" | "extra" | "low" | "limited";

export interface SidebarQuotaSummary {
  tone: SidebarQuotaTone;
  barPct: number | null;
  remainingPct: number | null;
  wideText: string;
  narrowText: string;
  resetText: string;
  title: string;
}

export type QuotaStatus = "normal" | "extra" | "low" | "critical";

export type CookieExpiryTone = "normal" | "warn" | "critical" | "expired" | "session";

export interface CookieExpiryDisplay {
  tone: CookieExpiryTone;
  shortText: string;
  detailText: string;
  tooltip: string;
}

export type DirectShellConfig = {
  providerId: ProviderId;
  uuid: string;
  displayName: string;
  avatarHtml: string;
  badgeHtml: string;
  subHtml: string;
  presenceDotHtml?: string;
  modeSegHtml?: string;
  quotaPillHtml?: string;
  limitBannerHtml?: string;
  cueAgentBarHtml?: string;
  extraHeaderActionsHtml: string;
  drawerHtml?: string;
  emptyTitle: string;
  emptyDesc: string;
  isModal: boolean;
  canSwitchWebView: boolean;
  logoutBtnHtml?: string;
};
