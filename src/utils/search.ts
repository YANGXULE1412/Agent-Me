import { t, tBackend } from "../i18n";
import type { GlobalSearchHit } from "../state/uiTypes";
import type { AccountRecord, ManagerSnapshot } from "../types";
import { findAccountPageError, localizeProviderShortName } from "./accountHelpers";
import {
  buildSidebarQuotaSummary,
  findBestAvailableAccount,
  formatCookieExpiry,
  resolveAccountPresence,
  resolveQuotaState,
} from "./quota";

export function makeSearchSnippet(content: string, queryLower: string, tokens: string[] = []): string {
  const flat = content.replace(/\s+/g, " ").trim();
  const lower = flat.toLowerCase();
  let idx = queryLower ? lower.indexOf(queryLower) : -1;
  let matchLen = queryLower.length;
  if (idx < 0 && tokens.length > 0) {
    for (const tk of tokens) {
      const p = lower.indexOf(tk);
      if (p >= 0 && (idx < 0 || p < idx)) {
        idx = p;
        matchLen = tk.length;
      }
    }
  }
  if (idx < 0) return flat.slice(0, 72);
  const start = Math.max(0, idx - 18);
  const end = Math.min(flat.length, idx + matchLen + 48);
  return `${start > 0 ? "…" : ""}${flat.slice(start, end)}${end < flat.length ? "…" : ""}`;
}

function scoreSearchMatch(
  contentLower: string,
  titleLower: string,
  badgeLower: string,
  phrase: string,
  tokens: string[]
): number {
  if (tokens.length <= 1) {
    const score = (titleLower.includes(phrase) ? 30 : 0) + (contentLower.includes(phrase) ? 20 : 0);
    return score || (badgeLower.includes(phrase) ? 10 : 0);
  }
  for (const tk of tokens) {
    if (!titleLower.includes(tk) && !badgeLower.includes(tk) && !contentLower.includes(tk)) return 0;
  }
  let score = 10;
  if (contentLower.includes(phrase)) score += 40;
  if (titleLower.includes(phrase)) score += 25;
  return score;
}

export function searchAllMessages(state: ManagerSnapshot, rawQuery: string, limit = 24): GlobalSearchHit[] {
  const q = rawQuery.trim().toLowerCase();
  if (!q || limit === 0) return [];
  const tokens = q.split(/\s+/).filter(Boolean);
  type Candidate = Omit<GlobalSearchHit, "snippet"> & { content: string; score: number };
  const hits: Candidate[] = [];
  const rank = (a: Candidate, b: Candidate) => (b.score - a.score) || (b.createdAtMs - a.createdAtMs);
  // Keep at most two result pages. Stable sorting preserves traversal order on ties.
  let cutoff: Candidate | undefined;
  const qualifies = (score: number, time: number) => {
    if (score <= 0) return false;
    if (cutoff && (score < cutoff.score || (score === cutoff.score && time <= cutoff.createdAtMs))) {
      return false;
    }
    if (limit > 0 && Number.isInteger(limit) && hits.length >= 2 * limit) {
      hits.sort(rank);
      hits.length = limit;
      cutoff = hits[limit - 1];
    }
    return true;
  };
  const provMap = new Map(state.providers.map((p) => [p.id, p]));
  const accMap = new Map(state.accounts.map((a) => [`${a.providerId}:${a.uuid}`, a]));
  const extMap = new Map((state.externalAgents ?? []).map((e) => [e.id, e]));

  for (const g of state.groupChats) {
    const titleLower = g.name.toLowerCase();
    for (let i = g.messages.length - 1; i >= 0; i -= 1) {
      const m = g.messages[i];
      if (!m.content) continue;
      const badge = m.senderName || (m.role === "user" ? t("我") : t("群聊"));
      const score = scoreSearchMatch(m.content.toLowerCase(), titleLower, badge.toLowerCase(), q, tokens);
      if (!qualifies(score, m.createdAtMs)) continue;
      hits.push({
        kind: "group",
        groupId: g.id,
        msgId: m.id,
        title: g.name,
        badge,
        content: m.content,
        createdAtMs: m.createdAtMs,
        score,
      });
    }
  }

  for (const dc of state.cueDirectChats ?? []) {
    const pid = dc.providerId ?? "cue";
    const acc = accMap.get(`${pid}:${dc.accountUuid}`);
    const ext = extMap.get(dc.accountUuid);
    const prov = provMap.get(pid);
    const title = acc?.alias || ext?.name || dc.accountUuid;
    const badge = prov?.shortName || pid;
    const titleLower = title.toLowerCase();
    const badgeLower = badge.toLowerCase();

    for (let i = dc.messages.length - 1; i >= 0; i -= 1) {
      const m = dc.messages[i];
      if (!m.content) continue;
      const score = scoreSearchMatch(m.content.toLowerCase(), titleLower, badgeLower, q, tokens);
      if (!qualifies(score, m.createdAtMs)) continue;
      hits.push({
        kind: "direct",
        providerId: pid,
        accountUuid: dc.accountUuid,
        topicId: null,
        msgId: m.id,
        title,
        badge,
        content: m.content,
        createdAtMs: m.createdAtMs,
        score,
      });
    }
    for (const topic of dc.archivedTopics ?? []) {
      const topicTitle = `${title} · ${topic.title}`;
      const topicTitleLower = topicTitle.toLowerCase();
      for (let i = topic.messages.length - 1; i >= 0; i -= 1) {
        const m = topic.messages[i];
        if (!m.content) continue;
        const score = scoreSearchMatch(m.content.toLowerCase(), topicTitleLower, badgeLower, q, tokens);
        if (!qualifies(score, m.createdAtMs)) continue;
        hits.push({
          kind: "direct",
          providerId: pid,
          accountUuid: dc.accountUuid,
          topicId: topic.id,
          msgId: m.id,
          title: topicTitle,
          badge,
          content: m.content,
          createdAtMs: m.createdAtMs,
          score,
        });
      }
    }
  }

  hits.sort(rank);
  return hits.slice(0, limit).map(({ score: _, content, ...hit }) => ({
    ...hit,
    snippet: makeSearchSnippet(content, q, tokens),
  }));
}

type DashboardAlert = {
  acc: AccountRecord;
  providerName: string;
  issueType: "logged_out" | "limited" | "low_quota" | "cookie_expired" | "cookie_expiring" | "error";
  issueText: string;
  replacement: AccountRecord | null;
};

// Badge renders only need the count. Rank replacements when the dashboard is opened.
function scanDashboardAlerts(state: ManagerSnapshot, items?: DashboardAlert[]): number {
  const enabledProviders = new Map(
    state.providers.filter((p) => p.enabled).map((p) => [p.id, p])
  );
  const lowThreshold = Math.max(0, Math.min(95, state.settings.lowQuotaAlertThresholdPct ?? 10));
  let count = 0;
  for (const acc of state.accounts) {
    const prov = enabledProviders.get(acc.providerId);
    if (!prov) continue;
    let issueType: DashboardAlert["issueType"];
    let issueText = "";
    const pageError = findAccountPageError(state, acc);
    if (acc.authState === "logged_out") {
      issueType = "logged_out";
      if (items) issueText = t("登录已失效");
    } else if (pageError) {
      issueType = "error";
      if (items) issueText = tBackend(pageError);
    } else {
      const presence = resolveAccountPresence(state, acc);
      if (presence.state === "limited") {
        issueType = "limited";
        if (items) issueText = t("额度耗尽{0}", presence.resetText ? ` (${presence.resetText})` : "");
      } else {
        const remaining = lowThreshold > 0
          ? buildSidebarQuotaSummary(acc, presence, resolveQuotaState(acc))?.remainingPct
          : null;
        if (typeof remaining === "number" && remaining <= lowThreshold) {
          issueType = "low_quota";
          if (items) issueText = t("剩余额度偏低 ({0}%)", Math.round(remaining));
        } else {
          const cookie = formatCookieExpiry(acc);
          if (!cookie || (cookie.tone !== "expired" && cookie.tone !== "critical")) continue;
          issueType = cookie.tone === "expired" ? "cookie_expired" : "cookie_expiring";
          if (items) issueText = cookie.shortText;
        }
      }
    }
    count++;
    items?.push({ acc, providerName: localizeProviderShortName(prov), issueType, issueText, replacement: null });
  }
  return count;
}

export function countDashboardAlerts(state: ManagerSnapshot): number {
  return scanDashboardAlerts(state);
}

export function collectDashboardAlertItems(state: ManagerSnapshot): DashboardAlert[] {
  const items: DashboardAlert[] = [];
  scanDashboardAlerts(state, items);
  const bestByProvider = new Map<string, AccountRecord | null>();
  for (const item of items) {
    const { providerId, uuid } = item.acc;
    let best = bestByProvider.get(providerId);
    if (best === undefined) {
      best = findBestAvailableAccount(state, providerId);
      bestByProvider.set(providerId, best);
    }
    item.replacement = best?.uuid === uuid ? findBestAvailableAccount(state, providerId, uuid) : best;
  }
  return items;
}
