import {
  customProviderBadgeColor,
  ICON_ME,
  PROVIDER_LOGOS,
} from "../constants/ui";
import { escapeHtml, t, tBackend } from "../i18n";
import type {
  AccountKey,
  AccountRecord,
  ExternalAgentKind,
  ExternalAgentRecord,
  GroupChatMessage,
  GroupChatRecord,
  ManagerSnapshot,
  ProviderId,
  ProviderInfo,
  UpdateProgressEvent,
} from "../types";

export function localizeProviderName(prov: Pick<ProviderInfo, "name"> | null | undefined): string {
  const raw = prov?.name ?? "";
  return raw ? t(raw) : "";
}

export function localizeProviderShortName(prov: Pick<ProviderInfo, "shortName"> | null | undefined): string {
  const raw = prov?.shortName ?? "";
  return raw ? t(raw) : "";
}

export function localizeAccountAlias(alias: string | null | undefined): string {
  const clean = (alias ?? "").trim();
  if (clean === "已登录账号") return t("已登录账号");
  if (clean === "待登录账号") return t("待登录账号");
  return alias ?? "";
}

const museAction = /^(?:Muse|动态|Feed|文档|Documents|通话|邀请|批准记录|call|invite|approval (?:history|log|records))$/i;
const museStatus = /(?:正在(?:预热|连接|重连|启动|初始化|唤醒|思考|工作)|(?:^|^Muse|[\s·•])(?:(?:预热|连接|重连|启动|初始化|唤醒|工作|思考|休眠)中|空闲中?|已连接|已断开|已休眠|待命|在线|忙碌|warming up|connecting|reconnecting|initializing|starting up|waking up|idle|connected|working|thinking|sleeping|busy))[.…]*$/i;

export function sidebarAccountName(acc: AccountRecord): string {
  const alias = localizeAccountAlias(acc.alias);
  const name = acc.providerId === "muse" ? acc.agentName?.trim().replace(/\s+/g, " ") : "";
  if (!name || museAction.test(name) || museStatus.test(name) ||
      /^(?:(?:.*·\s*)?[(（]\s*\d+\+?\s*[)）]\s*)?(?:聊天|chats?)(?:\s*[(（]\s*\d+\+?\s*[)）])?$/i.test(name)) return alias;
  return name;
}

export function disambiguatedAccountName(acc: AccountRecord, allAccounts: AccountRecord[]): string {
  const baseFor = (item: AccountRecord): string => {
    const primary = sidebarAccountName(item);
    const rawAlias = (item.alias ?? "").trim();
    const localizedRemark = localizeAccountAlias(rawAlias).trim();
    const isPlaceholder = !rawAlias || rawAlias === "已登录账号" || rawAlias === "待登录账号";
    if (!isPlaceholder && localizedRemark && localizedRemark !== primary) {
      return `${primary} (${localizedRemark})`;
    }
    return primary;
  };
  const label = baseFor(acc);
  const dupCount = allAccounts.reduce((cnt, item) => (baseFor(item) === label ? cnt + 1 : cnt), 0);
  if (dupCount > 1) {
    return `${label} #${acc.uuid.slice(0, 6)}`;
  }
  return label;
}

export function isSameKey(a: AccountKey | null, b: AccountRecord): boolean {
  return Boolean(a && a.providerId === b.providerId && a.uuid === b.uuid);
}

export function sameAccountKey(a: AccountKey, b: AccountKey): boolean {
  return a.providerId === b.providerId && a.uuid === b.uuid;
}

export function isMobilePlatform(platform: ManagerSnapshot["platform"] | undefined): boolean {
  return platform === "android" || platform === "ios";
}

export function parseCueRoleUuid(rawUuid: string): { baseUuid: string; roleUid: string | null } {
  const trimmed = (rawUuid ?? "").trim();
  const idx = trimmed.indexOf("#");
  if (idx > 0) {
    const baseUuid = trimmed.slice(0, idx).trim();
    const roleUid = trimmed.slice(idx + 1).trim();
    return { baseUuid, roleUid: roleUid || null };
  }
  return { baseUuid: trimmed, roleUid: null };
}

export function baseMemberKey(key: AccountKey): AccountKey {
  if (key.providerId === "cue") {
    const { baseUuid } = parseCueRoleUuid(key.uuid);
    return { providerId: key.providerId, uuid: baseUuid };
  }
  return key;
}

export function findAccountPageError(
  state: ManagerSnapshot | null,
  key: AccountKey
): string | null {
  if (!state?.accountErrors) return null;
  const bk = baseMemberKey(key);
  const hit = state.accountErrors.find(
    (e) => e.providerId === bk.providerId && e.uuid === bk.uuid
  );
  return hit && hit.message.trim() ? hit.message.trim() : null;
}

export function isAccountGroupEligible(state: ManagerSnapshot, acc: AccountRecord): boolean {
  const provider = state.providers.find((p) => p.id === acc.providerId);
  if (!provider || !provider.enabled) return false;
  if (acc.authState !== "authenticated") return false;
  if (typeof acc.cookieExpiresAtMs === "number" && acc.cookieExpiresAtMs <= Date.now()) {
    return false;
  }
  if (findAccountPageError(state, acc)) return false;
  return true;
}

export function formatShortTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatChatDividerTime(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  const timeStr = formatShortTime(ms);
  const sameYear = d.getFullYear() === now.getFullYear();
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const targetStart = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diffDays = Math.round((todayStart - targetStart) / 86_400_000);
  if (diffDays === 0) return timeStr;
  if (diffDays === 1) return t("昨天 {0}", timeStr);
  if (sameYear) return t("{0}月{1}日 {2}", d.getMonth() + 1, d.getDate(), timeStr);
  return t("{0}年{1}月{2}日 {3}", d.getFullYear(), d.getMonth() + 1, d.getDate(), timeStr);
}

export function shouldShowChatTimeDivider(prevMs: number | null, currMs: number): boolean {
  if (prevMs === null) return true;
  if (currMs - prevMs >= 5 * 60 * 1000) return true;
  const p = new Date(prevMs);
  const c = new Date(currMs);
  return (
    p.getFullYear() !== c.getFullYear() ||
    p.getMonth() !== c.getMonth() ||
    p.getDate() !== c.getDate()
  );
}

export function renderUserAvatarHtml(): string {
  return `<div class="chat-user-avatar" aria-hidden="true">${ICON_ME}</div>`;
}

// Status changes arrive as new message arrays. Stream deltas only replace the text.
// A WeakMap lets account switches reuse the summary without retaining old histories.
type ChatActivity = { needsAuth: boolean; pending?: GroupChatMessage };
const activityByMessages = new WeakMap<GroupChatMessage[], ChatActivity>();

export function getChatActivity(messages: GroupChatMessage[]): ChatActivity {
  const cached = activityByMessages.get(messages);
  if (cached) return cached;
  const result: ChatActivity = { needsAuth: false };
  for (let i = messages.length - 1; i >= 0; i--) {
    const msg = messages[i];
    if (msg.status === "needs_auth") result.needsAuth = true;
    if (!result.pending && (msg.status === "sending" || msg.status === "streaming" || msg.status === "queued")) {
      result.pending = msg;
    }
    if (result.needsAuth && result.pending) break;
  }
  activityByMessages.set(messages, result);
  return result;
}

export function groupHasNeedsAuth(group: GroupChatRecord): boolean {
  return getChatActivity(group.messages).needsAuth;
}

export function isExternalProviderId(providerId: ProviderId): boolean {
  return providerId === "api" || providerId === "cli";
}

export function findAccountRecord(state: ManagerSnapshot, key: AccountKey | null): AccountRecord | undefined {
  if (!key || isExternalProviderId(key.providerId)) return undefined;
  const bk = baseMemberKey(key);
  return state.accounts.find((a) => a.providerId === bk.providerId && a.uuid === bk.uuid);
}

export function findExternalAgent(state: ManagerSnapshot, key: AccountKey | null): ExternalAgentRecord | undefined {
  if (!key || !isExternalProviderId(key.providerId)) return undefined;
  return (state.externalAgents ?? []).find((e) => e.id === key.uuid);
}

export function resolveMemberMeta(
  state: ManagerSnapshot,
  key: AccountKey
): {
  key: AccountKey;
  isExternal: boolean;
  acc?: AccountRecord;
  ext?: ExternalAgentRecord;
  alias: string;
  providerShort: string;
  loggedOut: boolean;
  pageError: string | null;
  warm: boolean;
} {
  if (isExternalProviderId(key.providerId)) {
    const ext = findExternalAgent(state, key);
    return {
      key,
      isExternal: true,
      ext,
      alias: ext?.name ?? key.uuid.slice(0, 6),
      providerShort: key.providerId === "api" ? "API" : "CLI",
      loggedOut: !ext,
      pageError: null,
      warm: Boolean(ext),
    };
  }
  const acc = findAccountRecord(state, key);
  const pInfo = state.providers.find((p) => p.id === key.providerId);
  const loggedOut = !acc || acc.authState === "logged_out";
  const { roleUid } = key.providerId === "cue" ? parseCueRoleUuid(key.uuid) : { roleUid: null };
  const cueRole = roleUid ? (acc?.cueAgents ?? []).find((p) => p.agentUid === roleUid) : undefined;
  const baseAlias = acc ? sidebarAccountName(acc) : key.uuid.slice(0, 6);
  const displayAlias = cueRole?.name ? `${cueRole.name}·${baseAlias}` : baseAlias;
  return {
    key,
    isExternal: false,
    acc,
    alias: displayAlias,
    providerShort: pInfo?.shortName ?? key.providerId.toUpperCase(),
    loggedOut,
    pageError: loggedOut ? null : findAccountPageError(state, key),
    warm: state.warmAccounts.some((w) => sameAccountKey(w, baseMemberKey(key))),
  };
}

export function resolveMemberCategory(
  state: ManagerSnapshot,
  key: AccountKey
): { id: string; label: string } {
  if (key.providerId === "api") {
    return { id: "api", label: "OpenAI API" };
  }
  if (key.providerId === "cli") {
    return { id: "cli", label: t("本地 CLI") };
  }
  const pInfo = state.providers.find((p) => p.id === key.providerId);
  return {
    id: pInfo?.id ?? key.providerId,
    label: pInfo?.shortName ?? key.providerId.toUpperCase(),
  };
}

export function groupByMemberCategory<T extends { key: AccountKey }>(
  state: ManagerSnapshot,
  items: T[]
): Array<{ id: string; label: string; items: T[] }> {
  const buckets = new Map<string, { id: string; label: string; items: T[] }>();
  for (const item of items) {
    const cat = resolveMemberCategory(state, item.key);
    let bucket = buckets.get(cat.id);
    if (!bucket) {
      bucket = { ...cat, items: [] };
      buckets.set(cat.id, bucket);
    }
    bucket.items.push(item);
  }
  const orderedIds: string[] = [
    ...state.providers.map((p) => p.id),
    "api",
    "cli",
  ];
  const result: Array<{ id: string; label: string; items: T[] }> = [];
  for (const id of orderedIds) {
    const b = buckets.get(id);
    if (b && b.items.length > 0) {
      result.push(b);
      buckets.delete(id);
    }
  }
  for (const b of buckets.values()) {
    if (b.items.length > 0) {
      result.push(b);
    }
  }
  return result;
}

export function resolveGroupMessageSenderName(state: ManagerSnapshot, msg: GroupChatMessage): string {
  if (msg.role === "user" && (!msg.senderName || msg.senderName === "我")) {
    return t("我");
  }
  if (msg.sender && isExternalProviderId(msg.sender.providerId)) {
    return findExternalAgent(state, msg.sender)?.name || msg.senderName;
  }
  if (msg.sender) {
    const meta = resolveMemberMeta(state, msg.sender);
    if (meta.acc) return meta.alias;
  }
  return msg.senderName;
}

export function resolveAccountAvatarUrl(
  acc?: { providerId?: string; avatarUrl?: string | null } | null
): string | undefined {
  if (acc?.avatarUrl) return acc.avatarUrl;
  if (acc?.providerId === "dot") return "/logos/dot.png";
  return undefined;
}

export function renderMemberAvatarNode(
  _state: ManagerSnapshot,
  acc: AccountRecord | undefined,
  fallbackName: string,
  extraClass = "",
  externalKind?: ExternalAgentKind
): string {
  if (externalKind) {
    const extCls = externalKind === "openai_api" ? "ext-api" : "ext-cli";
    const badge = externalKind === "openai_api" ? "API" : "CLI";
    return `<div class="avatar ${extCls} ${escapeHtml(extraClass)}">${badge}</div>`;
  }
  const avUrl = resolveAccountAvatarUrl(acc);
  if (avUrl) {
    return `<div class="avatar has-photo ${escapeHtml(extraClass)}"><img src="${escapeHtml(avUrl)}" class="avatar-photo" alt="" draggable="false" /></div>`;
  }
  const cls = acc ? acc.providerId : "custom";
  const initial = Array.from((acc ? sidebarAccountName(acc) : fallbackName).trim())[0]?.toUpperCase() || "#";
  return `<div class="avatar ${cls} ${escapeHtml(extraClass)}">${escapeHtml(initial)}</div>`;
}

export function renderProviderLogo(provider: ProviderInfo, extraClass = ""): string {
  const cfg = PROVIDER_LOGOS[provider.id];
  if (cfg) {
    const cls = `${extraClass} ${cfg.fullBleed ? "full-bleed" : ""} ${cfg.monoDark ? "mono-dark-logo" : ""}`.trim();
    return `<img src="${cfg.src}" alt="${escapeHtml(provider.shortName)}" class="${cls}" draggable="false" />`;
  }
  const initial = Array.from(provider.shortName.trim())[0]?.toUpperCase() || "A";
  const color = provider.isCustom ? customProviderBadgeColor(provider.id) : "";
  const styleAttr = color ? ` style="background:${color};color:#fff"` : "";
  return `<span class="group-provider-tag ${escapeHtml(extraClass)}"${styleAttr}>${escapeHtml(initial)}</span>`;
}

export function renderCategoryIcon(
  state: ManagerSnapshot,
  cat: { id: string; label: string }
): string {
  if (cat.id === "api") {
    return `<span class="cat-ext-icon ext-api" aria-hidden="true">API</span>`;
  }
  if (cat.id === "cli") {
    return `<span class="cat-ext-icon ext-cli" aria-hidden="true">&gt;_</span>`;
  }
  const provider = state.providers.find((p) => p.id === cat.id);
  if (provider) {
    return renderProviderLogo(provider, "cat-logo-img");
  }
  const initial = Array.from(cat.label.trim())[0]?.toUpperCase() || "A";
  return `<span class="group-provider-tag">${escapeHtml(initial)}</span>`;
}

export function computeAvatarText(acc: AccountRecord): string {
  if (acc.autoAlias && !acc.agentName) {
    return "@";
  }
  const clean = sidebarAccountName(acc).trim();
  const first = Array.from(clean)[0];
  return first ? first.toUpperCase() : "#";
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return idx === 0 ? `${Math.round(val)} B` : `${val.toFixed(1)} ${units[idx]}`;
}

export function formatProgressSummary(evt: UpdateProgressEvent): string {
  if (evt.stage === "verifying") return t("校验中");
  if (evt.stage === "installing") return t("正在替换");
  if (evt.stage === "ready") return t("完成");
  if (evt.stage === "needs_permission") return t("待授权");
  const pct = typeof evt.percent === "number" ? `${evt.percent}%` : "";
  const transferred = evt.total
    ? `${formatBytes(evt.downloaded)} / ${formatBytes(evt.total)}`
    : evt.downloaded > 0
      ? formatBytes(evt.downloaded)
      : "";
  if (pct && transferred) return `${pct} · ${transferred}`;
  return pct || transferred;
}

export function sanitizeProxyDisplay(raw: string | null | undefined): string {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return "";
  try {
    const parsed = new URL(trimmed);
    const host = parsed.hostname.includes(":") ? `[${parsed.hostname}]` : parsed.hostname;
    if (parsed.port) {
      return `${parsed.protocol}//${host}:${parsed.port}`;
    }
    return `${parsed.protocol}//${host}`;
  } catch {
    const atIdx = trimmed.lastIndexOf("@");
    if (atIdx >= 0) {
      const schemeMatch = /^([a-zA-Z0-9+.-]+:\/\/)/.exec(trimmed);
      return `${schemeMatch ? schemeMatch[1] : ""}${trimmed.slice(atIdx + 1)}`;
    }
    return trimmed;
  }
}

export function redactProxyCredentialsInText(raw: string | null | undefined): string {
  const txt = raw ?? "";
  if (!txt) return "";
  return txt.replace(/\b([a-zA-Z0-9+.-]+:\/\/)[^\s/@"'<>]+@/g, "$1***@");
}

export function resolveAccountKeepReadyBadge(
  state: ManagerSnapshot,
  acc: AccountRecord
): { label: string; title: string; className: string } | null {
  if (!acc.keepReady) return null;
  const st = (state.keepReadyStatuses ?? []).find(
    (s) => s.providerId === acc.providerId && s.uuid === acc.uuid
  );
  if (st?.state === "failed") {
    return {
      label: t("常驻异常"),
      title: st.detail ? t("常驻预热失败：{0}", tBackend(st.detail)) : t("常驻预热失败，请检查代理或手动点击账号"),
      className: "proxy-badge keep-ready-failed",
    };
  }
  if (st?.state === "waiting") {
    return {
      label: t("常驻待命"),
      title: st.detail ? t("等待预热：{0}", tBackend(st.detail)) : t("已加入常驻名单，等待窗口或代理空闲后自动预热"),
      className: "proxy-badge keep-ready-waiting",
    };
  }
  return {
    label: t("常驻"),
    title: t("已开启「保持就绪」，切换免重载"),
    className: "proxy-badge lightweight-pill",
  };
}

export function supportsAccountProxy(platform: ManagerSnapshot["platform"]): boolean {
  return (
    platform === "macos" ||
    platform === "windows" ||
    platform === "ios" ||
    platform === "android"
  );
}

export function formatGroupPickerHint(
  eligibleCount: number,
  ineligibleCount: number,
  selectedCount: number,
  hasPickerContent: boolean
): string {
  if (eligibleCount === 0 && !hasPickerContent) {
    return t("暂无可用成员，请先登录网页账号或添加 API / CLI 成员。");
  }
  if (ineligibleCount > 0) {
    return t("已自动过滤 {0} 个未登录或登录失效网页账号（已选 {1}/30）。", ineligibleCount, selectedCount);
  }
  return t("支持网页账号与 API / CLI 混合协同（已选 {0}/30）。", selectedCount);
}

export function formatReviewStageChain(labels: string[]): string {
  if (labels.length < 2) return "";
  return labels
    .map((label, idx) => {
      const stage =
        idx === 0
          ? t("初稿")
          : idx === labels.length - 1 && labels.length >= 3
            ? t("综合定稿")
            : t("交叉评审");
      return `${label}（${stage}）`;
    })
    .join(" → ");
}

export const ACCOUNT_REMARK_PRESETS = ["主力号", "备用号", "生图", "生文字", "代码", "人设"] as const;

export function formatAccountEmail(raw: string | null | undefined, masked: boolean): string {
  const trimmed = (raw ?? "").trim();
  if (!trimmed) return "";
  if (!masked) return trimmed;
  const at = trimmed.indexOf("@");
  if (at > 0 && at < trimmed.length - 1) {
    const local = trimmed.slice(0, at);
    const domain = trimmed.slice(at + 1);
    if (domain.includes(".")) {
      const localChars = Array.from(local);
      const keep = localChars.length <= 2 ? 1 : 2;
      return `${localChars.slice(0, keep).join("")}***@${domain}`;
    }
  }
  const chars = Array.from(trimmed);
  if (chars.length >= 6) {
    return `${chars.slice(0, 3).join("")}****${chars.slice(-2).join("")}`;
  }
  if (chars.length >= 3) {
    return `${chars.slice(0, 2).join("")}***`;
  }
  return `${chars.slice(0, 1).join("")}***`;
}

export function matchesAccountSearch(
  acc: AccountRecord,
  queryLower: string,
  prov?: Pick<ProviderInfo, "name" | "shortName"> | null
): boolean {
  if (!queryLower) return true;
  if (acc.alias.toLowerCase().includes(queryLower)) return true;
  if (acc.agentName?.toLowerCase().includes(queryLower)) return true;
  if (sidebarAccountName(acc).toLowerCase().includes(queryLower)) return true;
  if (acc.remark?.toLowerCase().includes(queryLower)) return true;
  if (acc.accountEmail?.toLowerCase().includes(queryLower)) return true;
  if (prov?.name.toLowerCase().includes(queryLower)) return true;
  if (prov?.shortName.toLowerCase().includes(queryLower)) return true;
  return false;
}

export function getLatestRoundCompletedReplies(
  state: ManagerSnapshot,
  group: GroupChatRecord
): { userText: string; replies: Array<{ speaker: string; text: string }> } | null {
  let lastUserIdx = -1;
  for (let i = group.messages.length - 1; i >= 0; i -= 1) {
    if (group.messages[i].role === "user") {
      lastUserIdx = i;
      break;
    }
  }
  if (lastUserIdx < 0) return null;
  const replies = group.messages
    .slice(lastUserIdx + 1)
    .filter((m) => m.role === "assistant" && m.status === "done" && m.content.trim().length > 0)
    .map((m) => ({
      speaker: resolveGroupMessageSenderName(state, m),
      text: m.content.trim(),
    }));
  if (replies.length === 0) return null;
  return { userText: group.messages[lastUserIdx].content.trim(), replies };
}
