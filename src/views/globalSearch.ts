import { escapeHtml, t, tHtml } from "../i18n";
import type { ManagerSnapshot, ProviderId } from "../types";
import {
  formatChatDividerTime,
  localizeProviderShortName,
  sidebarAccountName,
} from "../utils/accountHelpers";

export type GlobalSearchSourceKind = "direct" | "direct_topic" | "group" | "note";

export type GlobalSearchJumpTarget =
  | { kind: "direct"; providerId: ProviderId; accountUuid: string; messageId: string }
  | {
      kind: "direct_topic";
      providerId: ProviderId;
      accountUuid: string;
      topicId: string;
      messageId: string;
    }
  | { kind: "group"; groupId: string; messageId: string }
  | { kind: "note"; noteId: string };

export interface GlobalSearchHit {
  id: string;
  kind: GlobalSearchSourceKind;
  title: string;
  sourceBadge: string;
  topicTitle?: string | null;
  senderLabel?: string | null;
  snippet: string;
  matchedTerms: string[];
  timestampMs: number;
  score: number;
  jump: GlobalSearchJumpTarget;
}

export interface GlobalSearchOptions {
  kinds?: ReadonlyArray<GlobalSearchSourceKind>;
}

function normalizeSearchBody(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

function buildMatchSnippet(rawText: string, terms: string[], maxLen = 144): string {
  const clean = normalizeSearchBody(rawText);
  if (!clean) return "";
  if (clean.length <= maxLen) return clean;

  const lower = clean.toLowerCase();
  let firstPos = -1;
  for (const term of terms) {
    const idx = lower.indexOf(term);
    if (idx !== -1 && (firstPos === -1 || idx < firstPos)) {
      firstPos = idx;
    }
  }
  if (firstPos === -1) {
    return `${clean.slice(0, maxLen - 1)}…`;
  }
  const lead = Math.min(36, Math.floor(maxLen / 4));
  const start = Math.max(0, firstPos - lead);
  const end = Math.min(clean.length, start + maxLen);
  const prefix = start > 0 ? "…" : "";
  const suffix = end < clean.length ? "…" : "";
  return `${prefix}${clean.slice(start, end)}${suffix}`;
}

function scoreCandidate(
  phrase: string,
  terms: string[],
  titleText: string,
  bodyText: string,
  timestampMs: number,
  extraBonus = 0
): number | null {
  const titleLow = titleText.toLowerCase();
  const bodyLow = bodyText.toLowerCase();
  const combined = `${titleLow}\n${bodyLow}`;

  for (const term of terms) {
    if (!combined.includes(term)) return null;
  }

  let score = extraBonus;
  if (phrase && titleLow.includes(phrase)) score += 120;
  if (phrase && bodyLow.includes(phrase)) score += 80;

  for (const term of terms) {
    if (titleLow.includes(term)) score += 32;
    let idx = bodyLow.indexOf(term);
    let hits = 0;
    while (idx !== -1 && hits < 4) {
      hits += 1;
      idx = bodyLow.indexOf(term, idx + term.length);
    }
    score += hits * 12;
  }

  // Smooth recency tie-breaker (0..20 points, monotonic in timestampMs)
  if (timestampMs > 0) {
    const daysSinceEpoch = timestampMs / 86_400_000;
    score += Math.min(20, Math.max(0, (daysSinceEpoch - 19_000) / 1000));
  }
  return score;
}

export function highlightGlobalSearchTerms(text: string, terms: string[]): string {
  if (!text) return "";
  const cleanTerms = Array.from(
    new Set(terms.map((item) => item.trim()).filter(Boolean))
  ).sort((a, b) => b.length - a.length);
  if (cleanTerms.length === 0) return escapeHtml(text);

  const escapedRegex = cleanTerms
    .map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
    .join("|");
  const re = new RegExp(`(${escapedRegex})`, "gi");
  const parts = text.split(re);
  return parts
    .map((part, idx) =>
      idx % 2 === 1
        ? `<mark class="gs-mark">${escapeHtml(part)}</mark>`
        : escapeHtml(part)
    )
    .join("");
}

export function searchGlobalWorkspace(
  state: ManagerSnapshot,
  query: string,
  limit = 40,
  options?: GlobalSearchOptions
): GlobalSearchHit[] {
  const phrase = query.trim().toLowerCase();
  const terms = phrase.split(/\s+/).filter(Boolean);
  if (terms.length === 0 || limit <= 0) return [];

  const allowedKinds = options?.kinds ? new Set(options.kinds) : null;
  const allow = (k: GlobalSearchSourceKind) => !allowedKinds || allowedKinds.has(k);

  const providerMap = new Map(state.providers.map((p) => [p.id, p]));
  const accountMap = new Map(state.accounts.map((a) => [`${a.providerId}:${a.uuid}`, a]));
  const externalMap = new Map(
    (state.externalAgents ?? []).map((e) => [
      `${e.kind === "openai_api" ? "api" : "cli"}:${e.id}`,
      e,
    ])
  );

  const resolveAccountBadge = (providerId: ProviderId, uuid: string): string => {
    const acc = accountMap.get(`${providerId}:${uuid}`);
    if (acc) {
      const prov = providerMap.get(acc.providerId);
      const provShort = localizeProviderShortName(prov) || acc.providerId;
      const remark = acc.remark?.trim();
      return `${sidebarAccountName(acc)} · ${provShort}${remark ? ` · #${remark}` : ""}`;
    }
    const ext = externalMap.get(`${providerId}:${uuid}`);
    if (ext) return `${ext.name} · ${providerId.toUpperCase()}`;
    return `${providerId}:${uuid.slice(0, 6)}`;
  };

  const hits: GlobalSearchHit[] = [];

  // 1. Direct chats (active thread + archived topics)
  if (allow("direct") || allow("direct_topic")) {
    for (const chat of state.cueDirectChats ?? []) {
      const providerId: ProviderId = chat.providerId || "cue";
      const badge = resolveAccountBadge(providerId, chat.accountUuid);

      if (allow("direct")) {
        const activeTopic = chat.activeTopicTitle?.trim() || null;
        for (const msg of chat.messages ?? []) {
          const body = msg.content ?? "";
          if (!body.trim()) continue;
          const titleMeta = [badge, activeTopic ?? "", msg.senderName ?? ""].join(" ");
          const score = scoreCandidate(phrase, terms, titleMeta, body, msg.createdAtMs ?? 0);
          if (score === null) continue;
          hits.push({
            id: `direct:${providerId}:${chat.accountUuid}:${msg.id}`,
            kind: "direct",
            title: activeTopic || badge,
            sourceBadge: badge,
            topicTitle: activeTopic,
            senderLabel: msg.role === "user" ? t("我") : msg.senderName || null,
            snippet: buildMatchSnippet(body, terms),
            matchedTerms: terms,
            timestampMs: msg.createdAtMs ?? 0,
            score,
            jump: {
              kind: "direct",
              providerId,
              accountUuid: chat.accountUuid,
              messageId: msg.id,
            },
          });
        }
      }

      if (allow("direct_topic")) {
        for (const topic of chat.archivedTopics ?? []) {
          const topicTitle = topic.title?.trim() || t("未命名话题");
          for (const msg of topic.messages ?? []) {
            const body = msg.content ?? "";
            if (!body.trim()) continue;
            const titleMeta = [badge, topicTitle, msg.senderName ?? ""].join(" ");
            const score = scoreCandidate(
              phrase,
              terms,
              titleMeta,
              body,
              msg.createdAtMs ?? topic.updatedAtMs ?? 0
            );
            if (score === null) continue;
            hits.push({
              id: `topic:${providerId}:${chat.accountUuid}:${topic.id}:${msg.id}`,
              kind: "direct_topic",
              title: topicTitle,
              sourceBadge: badge,
              topicTitle,
              senderLabel: msg.role === "user" ? t("我") : msg.senderName || null,
              snippet: buildMatchSnippet(body, terms),
              matchedTerms: terms,
              timestampMs: msg.createdAtMs ?? topic.updatedAtMs ?? 0,
              score,
              jump: {
                kind: "direct_topic",
                providerId,
                accountUuid: chat.accountUuid,
                topicId: topic.id,
                messageId: msg.id,
              },
            });
          }
        }
      }
    }
  }

  // 2. Group chats
  if (allow("group")) {
    for (const group of state.groupChats ?? []) {
      const groupName = group.name?.trim() || t("群聊");
      for (const msg of group.messages ?? []) {
        const body = msg.content ?? "";
        if (!body.trim()) continue;
        const sender = msg.role === "user" ? t("我") : msg.senderName || "";
        const titleMeta = [groupName, sender].join(" ");
        const score = scoreCandidate(phrase, terms, titleMeta, body, msg.createdAtMs ?? 0);
        if (score === null) continue;
        hits.push({
          id: `group:${group.id}:${msg.id}`,
          kind: "group",
          title: groupName,
          sourceBadge: groupName,
          senderLabel: sender || null,
          snippet: buildMatchSnippet(body, terms),
          matchedTerms: terms,
          timestampMs: msg.createdAtMs ?? 0,
          score,
          jump: {
            kind: "group",
            groupId: group.id,
            messageId: msg.id,
          },
        });
      }
    }
  }

  // 3. Global notes
  if (allow("note")) {
    for (const note of state.notes ?? []) {
      const title = note.title?.trim() || t("未命名笔记");
      const tagsText = (note.tags ?? []).join(" ");
      const body = note.content ?? "";
      const titleMeta = [title, tagsText, note.sourceLabel ?? ""].join(" ");
      const ts = note.updatedAtMs || note.createdAtMs || 0;
      const score = scoreCandidate(phrase, terms, titleMeta, body, ts, note.pinned ? 15 : 0);
      if (score === null) continue;
      hits.push({
        id: `note:${note.id}`,
        kind: "note",
        title,
        sourceBadge: title,
        topicTitle: (note.tags ?? []).length > 0 ? (note.tags ?? []).map((tg) => `#${tg}`).join(" ") : null,
        senderLabel: note.sourceLabel || null,
        snippet: buildMatchSnippet(body || title, terms),
        matchedTerms: terms,
        timestampMs: ts,
        score,
        jump: {
          kind: "note",
          noteId: note.id,
        },
      });
    }
  }

  hits.sort((a, b) => b.score - a.score || b.timestampMs - a.timestampMs);
  return hits.slice(0, limit);
}

function kindLabel(kind: GlobalSearchSourceKind): string {
  switch (kind) {
    case "direct":
      return t("单聊");
    case "direct_topic":
      return t("归档话题");
    case "group":
      return t("群聊");
    case "note":
      return t("笔记");
  }
}

function buildJumpDataAttrs(jump: GlobalSearchJumpTarget): string {
  switch (jump.kind) {
    case "direct":
      return `data-gs-kind="direct" data-gs-provider="${escapeHtml(jump.providerId)}" data-gs-uuid="${escapeHtml(jump.accountUuid)}" data-gs-msg="${escapeHtml(jump.messageId)}"`;
    case "direct_topic":
      return `data-gs-kind="direct_topic" data-gs-provider="${escapeHtml(jump.providerId)}" data-gs-uuid="${escapeHtml(jump.accountUuid)}" data-gs-topic="${escapeHtml(jump.topicId)}" data-gs-msg="${escapeHtml(jump.messageId)}"`;
    case "group":
      return `data-gs-kind="group" data-gs-group="${escapeHtml(jump.groupId)}" data-gs-msg="${escapeHtml(jump.messageId)}"`;
    case "note":
      return `data-gs-kind="note" data-gs-note="${escapeHtml(jump.noteId)}"`;
  }
}

export function renderGlobalSearchHitsHtml(
  hits: GlobalSearchHit[],
  query: string,
  options?: { emptyHint?: string }
): string {
  const trimmed = query.trim();
  if (!trimmed) {
    return `<div class="gs-empty">${escapeHtml(
      options?.emptyHint ?? t("输入关键词以跨账号单聊、归档话题、群聊与笔记全文检索")
    )}</div>`;
  }
  if (hits.length === 0) {
    return `<div class="gs-empty">${tHtml("未找到匹配的历史消息或笔记")}</div>`;
  }
  const terms = trimmed.toLowerCase().split(/\s+/).filter(Boolean);
  const rowsHtml = hits
    .map((hit) => {
      const timeStr = hit.timestampMs > 0 ? formatChatDividerTime(hit.timestampMs) : "";
      const actionHint = hit.kind === "note" ? t("打开笔记") : t("定位到消息");
      return `
        <button type="button" class="gs-hit-item is-${hit.kind}" ${buildJumpDataAttrs(hit.jump)} title="${escapeHtml(actionHint)}">
          <div class="gs-hit-top">
            <span class="gs-kind-badge is-${hit.kind}">${escapeHtml(kindLabel(hit.kind))}</span>
            <span class="gs-source-badge">${highlightGlobalSearchTerms(hit.sourceBadge, terms)}</span>
            ${
              hit.topicTitle && hit.topicTitle !== hit.sourceBadge
                ? `<span class="gs-topic-pill">${highlightGlobalSearchTerms(hit.topicTitle, terms)}</span>`
                : ""
            }
            ${timeStr ? `<span class="gs-hit-time">${escapeHtml(timeStr)}</span>` : ""}
          </div>
          <div class="gs-snippet">
            ${hit.senderLabel ? `<span class="gs-sender">${escapeHtml(hit.senderLabel)}: </span>` : ""}
            <span>${highlightGlobalSearchTerms(hit.snippet, terms)}</span>
          </div>
        </button>
      `;
    })
    .join("");

  return `
    <div class="gs-results">
      <div class="gs-summary">${tHtml("共 {0} 条命中", hits.length)}</div>
      <div class="gs-hit-list" role="listbox" aria-label="${tHtml("全局全文搜索")}">
        ${rowsHtml}
      </div>
    </div>
  `;
}
