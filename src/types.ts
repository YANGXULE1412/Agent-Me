export type ProviderId = string;
export type AuthState = "unknown" | "authenticated" | "logged_out";
export type ThemeMode = "system" | "light" | "dark";

export interface AccountKey {
  providerId: ProviderId;
  uuid: string;
}

export interface ProviderInfo {
  id: ProviderId;
  name: string;
  shortName: string;
  enabled: boolean;
  statusText: string;
  entryUrl: string;
  homepageUrl: string;
  callbackOrigins: string[];
  verifiedMethods: string[];
  isCustom?: boolean;
}

export type CloudSyncProvider =
  | "webdav"
  | "http"
  | "cloudflare"
  | "github_gist"
  | "self_hosted";

export interface SelfHostedSyncStatus {
  connected: boolean;
  connecting: boolean;
  latestSeq: number;
  lastError: string | null;
}

export interface SelfHostedDeviceInfo {
  deviceId: string;
  deviceName: string;
  platform: string;
  createdAtMs: number;
  lastSeenMs: number;
  current: boolean;
}

export interface BrowserBridgeConfig {
  enabled: boolean;
  port: number;
  token: string;
  maxAgentSteps: number;
  requireApprovalForSensitive: boolean;
}

export interface BrowserBridgeStatus {
  supported: boolean;
  enabled: boolean;
  running: boolean;
  port: number;
  connectedClients: number;
  lastError: string | null;
  extensionDir: string | null;
}

export interface BuiltinBrowserChatTurn {
  role: string;
  content: string;
}

export interface BuiltinBrowserBookmark {
  id: string;
  title: string;
  url: string;
}

export interface BuiltinBrowserTabInfo {
  id: string;
  title: string;
  url: string;
}

export interface BuiltinBrowserRecoverableTab {
  id: string;
  title: string;
  url: string;
  error: string;
}

export interface MuseTabActivity {
  accountUuid: string;
  tabId: string;
  action: "create" | "navigate" | "read" | "click" | "input" | "scroll" | "wait" | "interact";
  phase: "created" | "running" | "confirmed" | "blank" | "unconfirmed" | "failed";
  sequence: number;
  updatedAtMs: number;
}

export interface MuseBrowserPluginStatus {
  enabled: boolean;
  running: boolean;
  connected: boolean;
  readOnly: boolean;
  allowAllMuseBackground: boolean;
  relayMode: string;
  enrolledMuseCount: number;
  activeMuseTabs?: number;
  tabActivities?: MuseTabActivity[];
  nativeConnectedUuids?: string[];
  nativeErrors?: Record<string, string>;
  lastActivity: string | null;
  lastError: string | null;
}

export interface MuseBrowserPluginConfig {
  enabled: boolean;
  readOnly: boolean;
  allowAllMuseBackground: boolean;
  relayMode: "native_muse" | string;
  customRelayUrl: string;
  deviceKey: string;
  museKey: string;
  localPort: number;
  publicMcpUrl: string;
  autoStartTunnel: boolean;
  userConfigured?: boolean;
  boundMuseUuids?: string[];
}

export interface BuiltinBrowserState {
  museSharing: boolean;
  musePluginStatus?: MuseBrowserPluginStatus | null;
  url: string;
  title: string;
  ready: boolean;
  activeTabId: string;
  tabs: BuiltinBrowserTabInfo[];
  proxyMode: string;
  proxyBlockedError?: string | null;
  recoverableTabs?: BuiltinBrowserRecoverableTab[];
}

export interface BuiltinBrowserNavEvent {
  url: string;
  title: string;
}

export interface BuiltinBrowserSelectionEvent {
  action: string;
  text: string;
  pageUrl: string;
  pageTitle: string;
}

export interface BuiltinBrowserEvent {
  taskId: string;
  kind: string;
  step: number;
  maxSteps: number;
  thought: string;
  actionSummary: string;
  pageUrl: string;
  pageTitle: string;
  text: string;
}

export interface BrowserBridgeUpdateResponse {
  snapshot: ManagerSnapshot;
  status: BrowserBridgeStatus;
}

export type ImChannelKind = "wechat_ilink" | "qq_bot";
export type ImChannelTargetKind = "group" | "direct";
export type ImChannelReplyMode = "summary" | "all";

export interface ImChannelConfig {
  id: string;
  name: string;
  kind: ImChannelKind;
  enabled: boolean;
  targetKind: ImChannelTargetKind;
  targetGroupId?: string | null;
  targetAccount?: AccountKey | null;
  replyMode: ImChannelReplyMode;
  allowAllSenders: boolean;
  allowedSenders: string[];
  wechatBaseUrl: string;
  wechatBotToken: string;
  wechatBotId: string;
  wechatUserId: string;
  wechatUpdatesBuf: string;
  qqAppId: string;
  qqClientSecret: string;
  qqSandbox: boolean;
}

export interface ImChannelRuntimeStatus {
  id: string;
  running: boolean;
  connected: boolean;
  stateLabel: string;
  lastError: string | null;
  lastInboundAtMs: number | null;
  lastSenderId: string | null;
  handledCount: number;
}

export interface ImChannelSaveResponse {
  snapshot: ManagerSnapshot;
  statuses: ImChannelRuntimeStatus[];
}

export interface ImWechatQrStartResult {
  qrcode: string;
  qrSvgDataUrl: string;
  qrcodeUrl: string;
  baseUrl: string;
}

export interface ImWechatQrPollResult {
  status: string;
  botToken: string | null;
  botId: string | null;
  userId: string | null;
  baseUrl: string | null;
  message: string | null;
}

export interface WebDavConfig {
  provider?: CloudSyncProvider;
  url: string;
  username: string;
  password: string;
  filename: string;
  authHeaderName?: string;
  authToken?: string;
  gistId?: string;
  slotId?: string;
  autoSyncEnabled?: boolean;
  autoPullOnStartup?: boolean;
  autoPushOnAuth?: boolean;
  autoPullOnResume?: boolean;
  autoPushIntervalMins?: number;
  autoIncludeProxy?: boolean;
  syncDeviceId?: string;
  syncEventsCursor?: number;
  syncRealtimeEnabled?: boolean;
  syncPassphrase?: string;
  lastSyncAtMs?: number;
  lastRemoteExportedAtMs?: number;
  lastSyncStatus?: string;
}

export interface DirectChatTopic {
  id: string;
  title: string;
  threadUrl?: string | null;
  lastRemoteEventId?: string | null;
  updatedAtMs: number;
  messages: GroupChatMessage[];
}

export interface PromptTemplate {
  id: string;
  shortcut: string;
  title: string;
  content: string;
  tags?: string[];
  personaPrompt?: string | null;
  updatedAtMs?: number;
}

export interface CustomProviderRecord {
  id: string;
  name: string;
  shortName: string;
  entryUrl: string;
  allowedHosts: string[];
  createdAtMs: number;
}

export interface NotificationClickTarget {
  kind: "direct" | "group" | "test" | string;
  providerId: string | null;
  accountUuid: string | null;
  groupId: string | null;
}

export interface RelayProxyConfig {
  enabled: boolean;
  poolId?: string | null;
  nodeId?: string | null;
  manualUrl?: string | null;
  bypassTun?: boolean;
}

export type MuseApprovalMode = "manual" | "smartSafe" | "approveAll";

export interface MuseApprovalLogEntry {
  timestampMs: number;
  accountUuid: string;
  accountLabel: string;
  actionSummary: string;
  decision: string;
  mode: MuseApprovalMode;
  autoApproved: boolean;
}

export interface MuseApprovalStateResponse {
  mode: MuseApprovalMode;
  log: MuseApprovalLogEntry[];
}

export interface AppSettings {
  minimizeToTray: boolean;
  globalShortcut: string;
  autoApprove: boolean;
  isolateSameProxyKeepAlive: boolean;
  maxWarmDesktopViews?: number;
  idleReclaimMins?: number;
  silentSyncIntervalMins: number;
  enableProtocolTransport?: boolean;
  uiZoomPercent?: number;
  replyNotificationEnabled?: boolean;
  replySoundEnabled?: boolean;
  replySoundPreset?: string;
  replySoundVolume?: number;
  replySoundCustomName?: string | null;
  replySoundCustomDataUrl?: string | null;
  notifyOnlyWhenBackground?: boolean;
  aiNoteAccessEnabled?: boolean;
  lowQuotaAlertThresholdPct?: number;
  autoFailoverEnabled?: boolean;
  persistentKeepAliveEnabled?: boolean;
  relayProxy?: RelayProxyConfig;
  webdav?: WebDavConfig;
  browserBridge?: BrowserBridgeConfig;
  imChannels?: ImChannelConfig[];
  builtinBrowserProxyMode?: string;
  builtinBrowserBookmarks?: BuiltinBrowserBookmark[];
  museBrowserPlugin?: MuseBrowserPluginConfig;
  maskAccountEmail?: boolean;
  autoQuotaRelayEnabled?: boolean;
  quickAskShortcut?: string;
  floatingBallEnabled?: boolean;
  museApprovalMode?: MuseApprovalMode;
}

export interface AiReplyNotificationPayload {
  kind: "direct" | "group" | "test";
  title: string;
  body: string;
  providerId: string | null;
  accountUuid: string | null;
  groupId: string | null;
  playSound: boolean;
  showPopup: boolean;
  onlyWhenBackground: boolean;
  windowFocused?: boolean;
}

export interface ProxyTestResult {
  ok: boolean;
  latencyMs: number;
  statusCode: number | null;
  targetHost: string;
  usedProxy: boolean;
  /** The proxy connected, but the target site rejected or throttled the probe. */
  targetBlocked?: boolean;
  message: string;
  exitIp?: string;
  exitLocation?: string;
  routeLabel?: string;
}

export interface QuotaDetail {
  observedAtMs?: number | null;
  planLabel: string;
  planValue: string;
  planSubtext: string | null;
  planUsedPercent: number | null;
  extraLabel: string | null;
  extraValue: string | null;
  extraSubtext: string | null;
  extraUsedPercent: number | null;
}

export interface SubscriptionNode {
  id: string;
  name: string;
  protocol: string;
  server: string;
  port: number;
  outbound: unknown;
  enabled: boolean;
  /** 当前双内核（Mihomo / Xray）用不了这个节点时的原因。 */
  unsupported?: string | null;
}

export interface ProxyPool {
  id: string;
  name: string;
  proxies: string[];
  timezone: string | null;
  subscriptionUrl?: string | null;
  nodeFilter?: string | null;
  subscriptionNodes?: SubscriptionNode[];
  subscriptionUpdatedAtMs?: number | null;
  updatedAtMs?: number;
  bypassTun?: boolean;
  dynamicRotating?: boolean;
}

export interface LocalClashProfileInfo {
  name: string;
  path: string;
  sourceApp: string;
  nodeCount: number;
  modifiedMs: number;
}

export interface ClashControllerGroupInfo {
  name: string;
  groupType: string;
  now: string;
  all: string[];
}

export interface ClashControllerNodeInfo {
  name: string;
  nodeType: string;
  delayMs?: number | null;
}

export interface LocalClashControllerInfo {
  controllerUrl: string;
  secret?: string | null;
  proxyPort?: number | null;
  socksPort?: number | null;
  mixedPort?: number | null;
  proxyUrl?: string | null;
  groups: ClashControllerGroupInfo[];
  nodes: ClashControllerNodeInfo[];
}

export interface LocalClashDiscoveryResult {
  profiles: LocalClashProfileInfo[];
  controller?: LocalClashControllerInfo | null;
  scannedPaths: number;
}

export interface CueAgentProfile {
  agentUid: string;
  sessionUid: string;
  name: string;
  description?: string | null;
  avatarUrl?: string | null;
  isManus: boolean;
  isCustom?: boolean;
  rolePrompt?: string | null;
}

export interface AccountRecord {
  providerId: ProviderId;
  uuid: string;
  alias: string;
  agentName?: string | null;
  remark?: string | null;
  accountEmail?: string | null;
  accountEmailManual?: boolean;
  createdAtMs: number;
  autoAlias: boolean;
  proxyUrl: string | null;
  proxyViaRelay?: boolean;
  proxyPoolId?: string | null;
  proxyPoolNodeId?: string | null;
  proxySessionNonce?: string | null;
  timezone: string | null;
  avatarUrl: string | null;
  quotaText: string | null;
  quotaPercent: number | null;
  quotaDetail: QuotaDetail | null;
  authState: AuthState;
  authUpdatedAtMs?: number;
  cookieExpiresAtMs: number | null;
  cookieSessionOnly: boolean;
  lightweightChat?: boolean;
  keepReady?: boolean;
  cueAgents?: CueAgentProfile[];
  activeCueAgentUid?: string | null;
}

export interface ConflictItem {
  uuid: string;
  providers: ProviderId[];
}

export type GroupReplyStatus =
  | "queued"
  | "sending"
  | "streaming"
  | "waiting_approval"
  | "done"
  | "needs_auth"
  | "error";

export interface GroupSharedSkill {
  id: string;
  name: string;
  description: string;
  content: string;
  enabled: boolean;
}

export interface GroupMemberRole {
  member: AccountKey;
  role: string;
  cueAgentUid?: string | null;
}

export type GroupWorkflowMode = "parallel" | "review" | "a2a_relay" | "commander";

export interface GroupThreadBinding {
  member: AccountKey;
  threadUrl: string;
  updatedAtMs: number;
}

export type ExternalAgentKind = "openai_api" | "local_cli";

export interface ExternalAgentRecord {
  id: string;
  kind: ExternalAgentKind;
  name: string;
  baseUrl: string;
  apiKey: string;
  model: string;
  command: string;
  args: string[];
  workdir: string | null;
  createdAtMs: number;
}

export interface SiteAdapterConfig {
  id: string;
  name: string;
  hostPatterns: string[];
  composerSelectors: string[];
  sendButtonSelectors: string[];
  stopButtonSelectors: string[];
  messageListSelectors: string[];
  assistantMessageSelectors: string[];
  newChatSelectors: string[];
  newChatUrl: string | null;
  threadUrlPatterns: string[];
  transientStatusWords: string[];
  chatApiPatterns: string[];
  preferEnterSubmit: boolean;
  asyncAgent?: boolean;
}

export interface SiteAdaptersSnapshot {
  adapters: SiteAdapterConfig[];
  overridePath: string;
  hasOverrides: boolean;
  overrideJson: string;
}

export interface GroupMediaAttachment {
  kind: "image" | "video" | "audio" | "document" | "file" | string;
  url: string;
  mimeType?: string | null;
  name?: string | null;
  localPath?: string | null;
  textPreview?: string | null;
  sizeBytes?: number | null;
  syncBlobSha256?: string | null;
}

export interface CachedMediaPayload {
  filename: string;
  mimeType: string;
  sizeBytes: number;
  dataBase64: string;
  textContent?: string | null;
}

export interface DirectApprovalOption {
  label: string;
  decision: string;
  destructive: boolean;
}

export interface DirectApprovalRequest {
  provider: string;
  approvalId: string;
  conversationId?: string | null;
  dispatchId?: string | null;
  displayHint?: string | null;
  messageRevision?: number | null;
  inputMode?: "password" | "text" | string | null;
  inputPlaceholder?: string | null;
  summary: string;
  options: DirectApprovalOption[];
}

export interface DirectUploadAttachment {
  name: string;
  mimeType: string;
  dataBase64: string;
  size: number;
}

export type AiNoteActionKind = "create" | "append" | "replace" | "delete" | "read";

export type AiNoteActionStatus =
  | "executed"
  | "pending_approval"
  | "rejected"
  | "undone"
  | "error";

export interface AiNoteActionRecord {
  id: string;
  kind: AiNoteActionKind;
  status: AiNoteActionStatus;
  noteId?: string | null;
  title: string;
  content?: string;
  tags?: string[];
  pinned?: boolean | null;
  summary?: string | null;
  error?: string | null;
}

export interface GroupChatMessage {
  id: string;
  role: "user" | "assistant" | string;
  sender: AccountKey | null;
  senderName: string;
  content: string;
  createdAtMs: number;
  status: GroupReplyStatus;
  targets: AccountKey[];
  error: string | null;
  stageLabel?: string | null;
  hopDepth?: number;
  autoRoutedChannel?: string | null;
  media?: GroupMediaAttachment[];
  pendingApproval?: DirectApprovalRequest | null;
  noteActions?: AiNoteActionRecord[];
}

export interface GroupChatRecord {
  id: string;
  name: string;
  members: AccountKey[];
  createdAtMs: number;
  messages: GroupChatMessage[];
  sharedContext: string;
  sharedSkills: GroupSharedSkill[];
  memberRoles: GroupMemberRole[];
  workflowMode?: GroupWorkflowMode;
  maxRelayHops?: number;
  commander?: AccountKey | null;
  threadBindings?: GroupThreadBinding[];
  mcpServerIds?: string[];
  mcpAllowedTools?: string[];
}

export interface NoteRecord {
  id: string;
  title: string;
  content: string;
  tags?: string[];
  pinned: boolean;
  sourceLabel?: string | null;
  createdAtMs: number;
  updatedAtMs: number;
}

export interface CueDirectChatRecord {
  providerId?: ProviderId | null;
  accountUuid: string;
  threadUrl?: string | null;
  activeTopicId?: string | null;
  activeTopicTitle?: string | null;
  archivedTopics?: DirectChatTopic[];
  messages: GroupChatMessage[];
}

export type KeepReadyState = "idle" | "waiting" | "ready" | "failed";

export interface AccountKeepReadyStatus {
  providerId: ProviderId;
  uuid: string;
  enabled: boolean;
  state: KeepReadyState;
  detail?: string | null;
}

export interface AccountActiveRoute {
  providerId: ProviderId;
  uuid: string;
  displayLabel: string;
  actualProxy?: string | null;
  failoverActive: boolean;
  poolId?: string | null;
  nodeId?: string | null;
}

export interface AccountPageError {
  providerId: ProviderId;
  uuid: string;
  message: string;
}

export interface ManagerSnapshot {
  platform: string;
  providers: ProviderInfo[];
  accounts: AccountRecord[];
  selectedProviderId: ProviderId;
  activeAccount: AccountKey | null;
  switchingAccount: AccountKey | null;
  warmAccounts: AccountKey[];
  lastCommitted: AccountKey | null;
  pendingCleanup: AccountKey[];
  conflicts: ConflictItem[];
  notice: string | null;
  modalActive: boolean;
  settings: AppSettings;
  globalShortcutActive: boolean;
  globalShortcutError: string | null;
  groupChats: GroupChatRecord[];
  localTeamTasksVersion?: string;
  groupChatsVersion?: string;
  cueDirectChatsVersion?: string;
  activeGroupId: string | null;
  externalAgents: ExternalAgentRecord[];
  cueDirectChats?: CueDirectChatRecord[];
  proxyPools?: ProxyPool[];
  accountErrors?: AccountPageError[];
  cueBrowserWaitingUuid?: string | null;
  harkBrowserWaitingUuid?: string | null;
  dotBrowserWaitingUuid?: string | null;
  dotOauthAuthorizeUrl?: string | null;
  officialRelayUrl?: string | null;
  protocolCaptureEnabled?: boolean;
  customProviders?: CustomProviderRecord[];
  promptTemplates?: PromptTemplate[];
  notes?: NoteRecord[];
  scheduledTasks?: ScheduledTaskRecord[];
  selfHostedSyncStatus?: SelfHostedSyncStatus;
  keepReadyStatuses?: AccountKeepReadyStatus[];
  activeRoutes?: AccountActiveRoute[];
  mcpClientServers?: McpClientServerRecord[];
}

export type ScheduledTaskSchedule =
  | { kind: "daily"; hour: number; minute: number }
  | { kind: "interval"; everyMins: number };

export interface ScheduledTaskRecord {
  id: string;
  title: string;
  providerId: ProviderId;
  accountUuid: string;
  prompt: string;
  schedule: ScheduledTaskSchedule;
  enabled: boolean;
  autoFailoverOnLimit: boolean;
  notifyOnFinish: boolean;
  lastRunAtMs?: number | null;
  lastStatus?: string | null;
  lastSummary?: string | null;
  monitorUrl?: string | null;
  monitorCondition?: string | null;
  lastContentHash?: string | null;
  lastExcerpt?: string | null;
  prevExcerpt?: string | null;
  notifyImChannels?: boolean;
  mcpServerIds?: string[];
  mcpAllowedTools?: string[];
  createdAtMs: number;
}

export interface AccountUsageStat {
  providerId: ProviderId;
  accountUuid: string;
  alias: string;
  callCount: number;
  successCount: number;
  avgLatencyMs: number;
  maxLatencyMs: number;
  lastUsedAtMs: number;
}

export interface AccountUsageMetricsSummary {
  days: number;
  totalCalls: number;
  totalSuccess: number;
  avgLatencyMs: number;
  rows: AccountUsageStat[];
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseNotes: string;
  pubDate: string | null;
  downloadUrl: string | null;
  sha256: string | null;
  filename: string | null;
  size: number | null;
  releasePageUrl: string;
}

export interface UpdateProgressEvent {
  stage: string;
  downloaded: number;
  total: number | null;
  percent: number | null;
  message: string;
}

export interface InstallUpdateOutcome {
  status: string;
  message: string;
}

export interface DownloadNoticeEvent {
  id: number;
  filename: string;
  status: "started" | "completed" | "failed";
  error?: string | null;
}

export interface ExportSyncBundleResponse {
  filename: string;
  savedPath: string | null;
  downloadId: number | null;
  bundleJson: string;
  accountCount: number;
  cookieAccountCount: number;
}

export interface SyncImportSummary {
  addedAccounts: number;
  updatedAccounts: number;
  importedCookieAccounts: number;
  skippedCookieAccounts: number;
  mergedGroups: number;
  mergedExternalAgents: number;
  mergedProxyPools?: number;
  keepReadyConflicts?: string[];
}

export interface ImportSyncBundleResponse {
  snapshot: ManagerSnapshot;
  summary: SyncImportSummary;
}

export interface LanSyncShareInfo {
  mode?: "lan" | "relay";
  relayUrl?: string | null;
  address: string;
  passphrase: string;
  syncUri: string;
  qrSvg: string;
  expiresAtMs: number;
  maxDownloads: number;
  accountCount: number;
  cookieAccountCount: number;
}

export interface ScanQrResult {
  content: string;
  cancelled: boolean;
}

export interface CloudSyncTestResult {
  ok: boolean;
  remoteUrl: string;
  fileExists: boolean;
  resolvedGistId?: string | null;
  message: string;
}

export interface CloudSyncPushResult {
  remoteUrl: string;
  resolvedGistId?: string | null;
  accountCount: number;
  cookieAccountCount: number;
  sizeBytes: number;
}

export interface CloudSyncConfigQrResult {
  configUri: string;
  qrSvg: string;
}

export interface WebDavTestResult {
  ok: boolean;
  remoteUrl: string;
  fileExists: boolean;
  message: string;
}

export interface WebDavPushResult {
  remoteUrl: string;
  accountCount: number;
  cookieAccountCount: number;
  sizeBytes: number;
}

export interface AccountMetaPatchEvent {
  providerId: ProviderId;
  accountUuid: string;
  alias: string;
  autoAlias?: boolean;
  agentName?: string | null;
  remark?: string | null;
  accountEmail?: string | null;
  accountEmailManual?: boolean;
  avatarUrl?: string | null;
  quotaText?: string | null;
  quotaPercent?: number | null;
  quotaDetail?: QuotaDetail | null;
  authState: AuthState;
  cookieExpiresAtMs?: number | null;
  cookieSessionOnly: boolean;
  pageError?: string | null;
}

export interface ChatStreamDeltaEvent {
  kind: "direct" | "group";
  providerId?: string | null;
  accountUuid?: string | null;
  groupId?: string | null;
  msgId: string;
  content: string;
  historyVersion?: string;
}

export type HealthCheckStageId =
  | "proxy_tunnel"
  | "target_reachability"
  | "cookie_vault"
  | "protocol_quota";

export type HealthCheckStageStatus = "ok" | "warn" | "error" | "skipped";

export type HealthCheckSuggestedAction =
  | "switch_node"
  | "restore_vault"
  | "relogin"
  | "refresh_quota";

export interface HealthCheckStage {
  id: HealthCheckStageId;
  title: string;
  status: HealthCheckStageStatus;
  detail: string;
  latencyMs?: number | null;
  suggestedAction?: HealthCheckSuggestedAction | null;
}

export interface AccountHealthCheckReport {
  providerId: string;
  uuid: string;
  checkedAtMs: number;
  overall: "ok" | "warn" | "error";
  stages: HealthCheckStage[];
}

export interface DesktopMemorySummary {
  warmViewCount: number;
  idleReleasableCount: number;
  keepReadyCount: number;
  activeSidecarListeners: number;
  releasedCount: number;
}

export interface McpGrantScopes {
  allowQuota: boolean;
  allowNotesRead: boolean;
  allowNotesWrite: boolean;
  allowGroupAsk: boolean;
}

export type McpClientTransport = "stdio" | "http";

export interface McpClientServerRecord {
  id: string;
  name: string;
  enabled: boolean;
  transport: McpClientTransport;
  command: string;
  args: string[];
  env: Record<string, string>;
  url: string;
  headers: Record<string, string>;
  allowedTools: string[];
  requireApprovalForWrites: boolean;
  createdAtMs: number;
}

export interface McpToolInfo {
  serverId: string;
  serverName: string;
  name: string;
  description: string;
  inputSchema: unknown;
  isWriteLike: boolean;
}

export interface McpToolApprovalItem {
  id: string;
  serverId: string;
  serverName: string;
  toolName: string;
  argumentsJson: string;
  requestedBy?: string | null;
  createdAtMs: number;
  status?: "pending" | "approved" | "denied";
}

export interface SharedIncomingPayload {
  text: string;
  url?: string | null;
  title?: string | null;
  receivedAtMs: number;
}
