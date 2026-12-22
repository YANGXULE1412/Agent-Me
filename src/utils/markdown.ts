import { escapeHtml, getLanguage, t, tBackend, tHtml } from "../i18n";
import type { AccountKey, GroupChatMessage } from "../types";
import { sameAccountKey } from "./accountHelpers";

export function isAsciiWordChar(ch: string | undefined): boolean {
  return Boolean(ch && /^[A-Za-z0-9_]$/.test(ch));
}

export const ALL_MENTION_KEYWORDS = ["全体成员", "所有人", "全体", "all"];

export function memberProviderTag(providerId: string): string {
  if (providerId === "muse") return "Muse";
  if (providerId === "hark") return "Hark";
  if (providerId === "momo") return "Momo";
  if (providerId === "cue") return "Cue";
  if (providerId === "xiaodou") return t("小豆");
  if (providerId === "dot") return "Dot";
  if (providerId === "api") return "API";
  if (providerId === "cli") return "CLI";
  return providerId;
}

export function scanTextMentions<T extends { alias: string; providerShort?: string; key?: AccountKey }>(
  text: string,
  members: T[]
): Array<{ start: number; end: number; isAll: boolean; member?: T }> {
  const tokenEntries: Array<{ token: string; member: T }> = [];
  for (const m of members) {
    const trimmed = m.alias.trim();
    if (!trimmed) continue;
    const tag = m.providerShort ?? (m.key ? memberProviderTag(m.key.providerId) : "");
    if (tag) {
      if (m.key) {
        const shortId = m.key.uuid.slice(0, 6);
        if (shortId) {
          tokenEntries.push({ token: `${trimmed}(${tag}#${shortId})`, member: m });
          tokenEntries.push({ token: `${trimmed}#${shortId}`, member: m });
        }
      }
      tokenEntries.push({ token: `${trimmed}(${tag})`, member: m });
      tokenEntries.push({ token: `${tag}:${trimmed}`, member: m });
    }
    tokenEntries.push({ token: trimmed, member: m });
  }
  tokenEntries.sort((a, b) => b.token.length - a.token.length);
  const hits: Array<{ start: number; end: number; isAll: boolean; member?: T }> = [];
  let i = 0;
  while (i < text.length) {
    if (text[i] !== "@" || (i > 0 && isAsciiWordChar(text[i - 1]))) {
      i += 1;
      continue;
    }
    const rest = text.slice(i + 1);
    const restLower = rest.toLowerCase();
    let matched = false;
    for (const kw of ALL_MENTION_KEYWORDS) {
      if (restLower.startsWith(kw)) {
        const after = rest[kw.length];
        if (!isAsciiWordChar(after)) {
          hits.push({ start: i, end: i + 1 + kw.length, isAll: true });
          i += 1 + kw.length;
          matched = true;
          break;
        }
      }
    }
    if (matched) continue;
    for (const item of tokenEntries) {
      const alias = item.token;
      if (restLower.startsWith(alias.toLowerCase())) {
        const after = rest[alias.length];
        const lastAliasChar = alias[alias.length - 1];
        if (!(isAsciiWordChar(lastAliasChar) && isAsciiWordChar(after))) {
          hits.push({ start: i, end: i + 1 + alias.length, isAll: false, member: item.member });
          i += 1 + alias.length;
          matched = true;
          break;
        }
      }
    }
    if (!matched) {
      i += 1;
    }
  }
  return hits;
}

export function formatDisambiguatedMentionLabel(
  alias: string,
  tag: string,
  uuid: string | undefined,
  members: Array<{ alias: string; providerShort?: string; key?: AccountKey }>
): string {
  const cleanAlias = alias.trim();
  const aliasLow = cleanAlias.toLowerCase();
  const sameAliasCount = members.filter((m) => m.alias.trim().toLowerCase() === aliasLow).length;
  if (sameAliasCount <= 1 || !tag) {
    return cleanAlias;
  }
  const sameProviderAliasCount = members.filter((m) => {
    const mTag = m.providerShort ?? (m.key ? memberProviderTag(m.key.providerId) : "");
    return m.alias.trim().toLowerCase() === aliasLow && mTag === tag;
  }).length;
  if (sameProviderAliasCount <= 1 || !uuid) {
    return `${cleanAlias}(${tag})`;
  }
  return `${cleanAlias}(${tag}#${uuid.slice(0, 6)})`;
}

export function extractComposerAtMentions(
  text: string,
  members: Array<{ key: AccountKey; alias: string; providerShort?: string }>
): { hasMention: boolean; isAll: boolean; targets: AccountKey[]; labels: string[] } {
  const hits = scanTextMentions(text, members);
  if (hits.length === 0) {
    return { hasMention: false, isAll: false, targets: [], labels: [] };
  }
  if (hits.some((h) => h.isAll)) {
    return { hasMention: true, isAll: true, targets: [], labels: [t("全体成员")] };
  }
  const targets: AccountKey[] = [];
  const labels: string[] = [];
  for (const h of hits) {
    if (h.member && !targets.some((tk) => sameAccountKey(tk, h.member!.key))) {
      targets.push(h.member.key);
      const tag = h.member.providerShort ?? memberProviderTag(h.member.key.providerId);
      labels.push(
        formatDisambiguatedMentionLabel(h.member.alias, tag, h.member.key.uuid, members)
      );
    }
  }
  return { hasMention: targets.length > 0, isAll: false, targets, labels };
}

export function renderPlainTextWithMentions(content: string, memberAliases: string[]): string {
  const hits = scanTextMentions(
    content,
    memberAliases.map((alias) => ({ alias }))
  );
  if (hits.length === 0) {
    return escapeHtml(content);
  }
  let out = "";
  let cursor = 0;
  for (const hit of hits) {
    if (hit.start > cursor) {
      out += escapeHtml(content.slice(cursor, hit.start));
    }
    out += `<span class="group-mention-tag">${escapeHtml(content.slice(hit.start, hit.end))}</span>`;
    cursor = hit.end;
  }
  if (cursor < content.length) {
    out += escapeHtml(content.slice(cursor));
  }
  return out;
}

export function renderInlineMarkdown(text: string, memberAliases: string[]): string {
  const codeSegments = text.split(/(`[^`\n]+`)/g);
  return codeSegments
    .map((seg) => {
      if (seg.startsWith("`") && seg.endsWith("`") && seg.length >= 2) {
        return `<code class="md-inline-code">${escapeHtml(seg.slice(1, -1))}</code>`;
      }
      const linkSegments = seg.split(/(\[[^\]\n]+\]\(https?:\/\/[^\s)]+\))/g);
      return linkSegments
        .map((part) => {
          const lm = /^\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)$/.exec(part);
          if (lm) {
            return `<a class="md-link" href="${escapeHtml(lm[2])}" target="_blank" rel="noopener noreferrer">${renderPlainTextWithMentions(lm[1], memberAliases)}</a>`;
          }
          const urlSegments = part.split(/(https?:\/\/[^\s<>\]"']+)/g);
          return urlSegments
            .map((uSeg) => {
              if (/^https?:\/\//i.test(uSeg)) {
                let cleanUrl = uSeg;
                let tail = "";
                const punctMatch = /([.,;:!?。，；：！？】）》」』>]+)$/.exec(cleanUrl);
                if (punctMatch) {
                  cleanUrl = cleanUrl.slice(0, -punctMatch[1].length);
                  tail = punctMatch[1];
                }
                while (cleanUrl.endsWith(")")) {
                  const opens = (cleanUrl.match(/\(/g) ?? []).length;
                  const closes = (cleanUrl.match(/\)/g) ?? []).length;
                  if (closes > opens) {
                    cleanUrl = cleanUrl.slice(0, -1);
                    tail = ")" + tail;
                  } else {
                    break;
                  }
                }
                if (/^https?:\/\/\S+$/i.test(cleanUrl)) {
                  return `<a class="md-link" href="${escapeHtml(cleanUrl)}" target="_blank" rel="noopener noreferrer">${escapeHtml(cleanUrl)}</a>${escapeHtml(tail)}`;
                }
              }
              let html = renderPlainTextWithMentions(uSeg, memberAliases);
              html = html.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>");
              html = html.replace(/~~([^~\n]+)~~/g, "<del>$1</del>");
              html = html.replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, "$1<em>$2</em>");
              return html;
            })
            .join("");
        })
        .join("");
    })
    .join("");
}

export function renderMarkdownBlocks(segment: string, memberAliases: string[]): string {
  const lines = segment.split("\n");
  const out: string[] = [];
  let i = 0;
  const isTableRow = (s: string) => /^\s*\|.+\|\s*$/.test(s);
  const isTableSep = (s: string) => /^\s*\|?[\s:|-]+\|\s*$/.test(s);

  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }
    if (/^\s*(?:-{3,}|_{3,}|\*{3,})\s*$/.test(line)) {
      out.push(`<hr class="md-hr" />`);
      i++;
      continue;
    }
    const hm = /^\s*(#{1,6})\s+(.+?)\s*$/.exec(line);
    if (hm) {
      const level = hm[1].length;
      out.push(`<h${level} class="md-h md-h${level}">${renderInlineMarkdown(hm[2], memberAliases)}</h${level}>`);
      i++;
      continue;
    }
    if (i + 1 < lines.length && isTableRow(line) && isTableSep(lines[i + 1])) {
      const parseRow = (r: string) =>
        r
          .trim()
          .replace(/^\|/, "")
          .replace(/\|$/, "")
          .split("|")
          .map((c) => c.trim());
      const headers = parseRow(line);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && isTableRow(lines[i])) {
        rows.push(parseRow(lines[i]));
        i++;
      }
      out.push(
        `<div class="md-table-wrap"><table class="md-table"><thead><tr>${headers
          .map((h) => `<th>${renderInlineMarkdown(h, memberAliases)}</th>`)
          .join("")}</tr></thead><tbody>${rows
          .map(
            (r) =>
              `<tr>${headers
                .map((_, idx) => `<td>${renderInlineMarkdown(r[idx] ?? "", memberAliases)}</td>`)
                .join("")}</tr>`
          )
          .join("")}</tbody></table></div>`
      );
      continue;
    }
    if (/^\s*>\s?/.test(line)) {
      const qLines: string[] = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        qLines.push(lines[i].replace(/^\s*>\s?/, ""));
        i++;
      }
      out.push(`<blockquote class="md-quote">${renderInlineMarkdown(qLines.join("\n"), memberAliases)}</blockquote>`);
      continue;
    }
    if (/^\s*[-*+]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*+]\s+/, ""));
        i++;
      }
      out.push(
        `<ul class="md-list">${items
          .map((it) => `<li>${renderInlineMarkdown(it, memberAliases)}</li>`)
          .join("")}</ul>`
      );
      continue;
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ""));
        i++;
      }
      out.push(
        `<ol class="md-list">${items
          .map((it) => `<li>${renderInlineMarkdown(it, memberAliases)}</li>`)
          .join("")}</ol>`
      );
      continue;
    }
    const pLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^\s*(?:#{1,6}\s+|>\s?|[-*+]\s+|\d+\.\s+|(?:-{3,}|_{3,}|\*{3,})\s*$)/.test(lines[i]) &&
      !(i + 1 < lines.length && isTableRow(lines[i]) && isTableSep(lines[i + 1]))
    ) {
      pLines.push(lines[i]);
      i++;
    }
    out.push(`<p class="md-p">${renderInlineMarkdown(pLines.join("\n"), memberAliases)}</p>`);
  }
  return out.join("");
}

const MD_RENDER_CACHE_MAX = 500;
// Bound both input and rendered HTML. Long replies can otherwise dominate the cache.
const MD_RENDER_CACHE_MAX_CHARS = 2 * 1024 * 1024;
const mdRenderCache = new Map<string, string>();
let mdRenderCacheChars = 0;

export function renderMessageTextWithMentions(
  content: string,
  memberAliases: string[],
  cacheResult = true
): string {
  const skipCache = !cacheResult || content.length > 24_000;
  const cacheKey = skipCache
    ? ""
    : memberAliases.length > 0
      ? `${memberAliases.join("\u0001")}\u0000${content}`
      : content;
  if (!skipCache) {
    const cached = mdRenderCache.get(cacheKey);
    if (cached !== undefined) {
      // 刷新 LRU 访问顺序
      mdRenderCache.delete(cacheKey);
      mdRenderCache.set(cacheKey, cached);
      return cached;
    }
  }

  const normalized = content.replace(/\r\n/g, "\n");
  const fenceRegex = /```([a-zA-Z0-9_.+-]*)[ \t]*\n([\s\S]*?)```/g;
  let out = "";
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = fenceRegex.exec(normalized)) !== null) {
    if (match.index > cursor) {
      out += renderMarkdownBlocks(normalized.slice(cursor, match.index), memberAliases);
    }
    const lang = match[1]?.trim() || "text";
    const code = match[2].replace(/\n$/, "");
    out += `<div class="md-code-block"><div class="md-code-head"><span class="md-code-lang">${escapeHtml(lang)}</span><button class="md-copy-code-btn" type="button">${tHtml("复制代码")}</button></div><pre class="md-pre"><code>${escapeHtml(code)}</code></pre></div>`;
    cursor = match.index + match[0].length;
  }
  const tail = normalized.slice(cursor);
  const openMatch = /```([a-zA-Z0-9_.+-]*)[ \t]*\n([\s\S]*)$/.exec(tail);
  if (openMatch) {
    const before = tail.slice(0, openMatch.index);
    if (before) {
      out += renderMarkdownBlocks(before, memberAliases);
    }
    const lang = openMatch[1]?.trim() || "text";
    const code = openMatch[2];
    out += `<div class="md-code-block"><div class="md-code-head"><span class="md-code-lang">${escapeHtml(lang)}</span><button class="md-copy-code-btn" type="button">${tHtml("复制代码")}</button></div><pre class="md-pre"><code>${escapeHtml(code)}</code></pre></div>`;
  } else if (tail) {
    out += renderMarkdownBlocks(tail, memberAliases);
  }
  const result = out || renderPlainTextWithMentions(content, memberAliases);
  const chars = cacheKey.length + result.length;
  if (!skipCache && chars <= MD_RENDER_CACHE_MAX_CHARS) {
    for (const [key, html] of mdRenderCache) {
      if (mdRenderCache.size < MD_RENDER_CACHE_MAX && mdRenderCacheChars + chars <= MD_RENDER_CACHE_MAX_CHARS) break;
      mdRenderCache.delete(key);
      mdRenderCacheChars -= key.length + html.length;
    }
    mdRenderCache.set(cacheKey, result);
    mdRenderCacheChars += chars;
  }
  return result;
}

export function formatConversationMarkdown(title: string, messages: GroupChatMessage[]): string {
  const exportedAt = new Date().toLocaleString(getLanguage());
  const lines: string[] = [`# ${title}`, "", t("> 导出时间：{0}", exportedAt), ""];
  for (const m of messages) {
    const timeStr = new Date(m.createdAtMs).toLocaleString(getLanguage());
    const who = m.role === "user" ? t("我") : m.senderName || t("助手");
    lines.push(`### ${who}（${timeStr}）`, "");
    if (m.content.trim()) {
      lines.push(m.content.trim(), "");
    }
    if ((m.media ?? []).length > 0) {
      for (const att of m.media ?? []) {
        lines.push(t("- 附件：{0} ({1})", att.name || att.kind, att.url));
      }
      lines.push("");
    }
    if (m.error) {
      lines.push(t("> 状态说明：{0}", tBackend(m.error)), "");
    }
    lines.push("---", "");
  }
  return lines.join("\n");
}

export function stripNoteActionBlocksForDisplay(text: string): string {
  return text
    .replace(/```\s*(?:note_action|note-action|noteaction)\b[^\n]*\r?\n[\s\S]*?```/gi, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

export function highlightSearchMatchesInHtml(html: string, query: string): string {
  const clean = query.trim();
  if (!clean || !html) return html;
  const escapedQuery = clean.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const re = new RegExp(`(${escapedQuery})`, "gi");
  const segments = html.split(/(<[^>]+>)/g);
  return segments
    .map((seg) => {
      if (!seg || seg.startsWith("<")) return seg;
      return seg.replace(re, '<mark class="chat-search-mark">$1</mark>');
    })
    .join("");
}
