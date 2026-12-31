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

// ============================================================================
// Lightweight Zero-Dependency Syntax Highlighting (XSS-safe: always escapes)
// ============================================================================

type HighlightTokenKind =
  | "plain"
  | "comment"
  | "string"
  | "keyword"
  | "number"
  | "type"
  | "fn"
  | "tag"
  | "attr"
  | "key"
  | "op";

type HighlightLang =
  | "js"
  | "rust"
  | "py"
  | "json"
  | "bash"
  | "html"
  | "css"
  | "sql"
  | "go"
  | "swift"
  | "kotlin"
  | "mermaid"
  | "plain";

const HIGHLIGHT_MAX_CHARS = 40_000;

function normalizeHighlightLanguage(rawLang: string): HighlightLang {
  const low = rawLang.trim().toLowerCase();
  if (["ts", "tsx", "js", "jsx", "typescript", "javascript", "mjs", "cjs"].includes(low)) return "js";
  if (["rust", "rs"].includes(low)) return "rust";
  if (["py", "python"].includes(low)) return "py";
  if (["json", "jsonc"].includes(low)) return "json";
  if (["bash", "sh", "zsh", "shell"].includes(low)) return "bash";
  if (["html", "htm", "xml", "svg"].includes(low)) return "html";
  if (["css", "scss", "less"].includes(low)) return "css";
  if (low === "sql") return "sql";
  if (["go", "golang"].includes(low)) return "go";
  if (low === "swift") return "swift";
  if (["kotlin", "kt", "kts"].includes(low)) return "kotlin";
  if (["mermaid", "mmd"].includes(low)) return "mermaid";
  return "plain";
}

const LANG_KEYWORDS: Record<Exclude<HighlightLang, "plain" | "html" | "css" | "json">, ReadonlySet<string>> = {
  js: new Set([
    "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger",
    "default", "delete", "do", "else", "enum", "export", "extends", "false", "finally",
    "for", "from", "function", "if", "implements", "import", "in", "instanceof", "interface",
    "let", "new", "null", "of", "private", "protected", "public", "readonly", "return",
    "static", "super", "switch", "this", "throw", "true", "try", "type", "typeof",
    "undefined", "var", "void", "while", "yield", "as", "satisfies",
  ]),
  rust: new Set([
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
    "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
    "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
    "trait", "true", "type", "unsafe", "use", "where", "while",
  ]),
  py: new Set([
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return",
    "True", "try", "while", "with", "yield", "match", "case",
  ]),
  bash: new Set([
    "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "until",
    "case", "esac", "function", "local", "export", "return", "exit", "set", "unset",
    "echo", "printf", "read", "shift", "source", "true", "false",
  ]),
  sql: new Set([
    "select", "from", "where", "join", "left", "right", "inner", "outer", "full", "cross",
    "on", "group", "by", "order", "asc", "desc", "having", "limit", "offset", "insert",
    "into", "values", "update", "set", "delete", "create", "alter", "drop", "table",
    "index", "view", "as", "and", "or", "not", "in", "is", "null", "true", "false",
    "distinct", "union", "all", "case", "when", "then", "else", "end", "primary", "key",
    "foreign", "references", "default", "begin", "commit", "rollback", "exists", "like",
  ]),
  go: new Set([
    "break", "case", "chan", "const", "continue", "default", "defer", "else", "fallthrough",
    "false", "for", "func", "go", "goto", "if", "import", "interface", "iota", "map",
    "nil", "package", "range", "return", "select", "struct", "switch", "true", "type", "var",
  ]),
  swift: new Set([
    "actor", "as", "async", "await", "break", "case", "catch", "class", "continue",
    "default", "defer", "do", "else", "enum", "extension", "false", "for", "func", "guard",
    "if", "import", "in", "init", "internal", "is", "let", "nil", "open", "override",
    "private", "protocol", "public", "repeat", "return", "self", "Self", "static", "struct",
    "super", "switch", "throw", "throws", "true", "try", "typealias", "var", "where", "while",
  ]),
  kotlin: new Set([
    "abstract", "actual", "annotation", "as", "break", "by", "catch", "class", "companion",
    "const", "constructor", "continue", "data", "do", "else", "enum", "expect", "false",
    "final", "finally", "for", "fun", "if", "import", "in", "init", "interface", "internal",
    "is", "lateinit", "null", "object", "open", "operator", "out", "override", "package",
    "private", "protected", "public", "return", "sealed", "super", "suspend", "this",
    "throw", "true", "try", "typealias", "val", "var", "when", "where", "while",
  ]),
  mermaid: new Set([
    "graph", "flowchart", "sequenceDiagram", "participant", "actor", "subgraph", "end",
    "Note", "over", "left", "right", "of", "TD", "TB", "LR", "RL", "BT", "classDef",
    "class", "style", "loop", "alt", "else", "opt",
  ]),
};

function emitToken(kind: HighlightTokenKind, raw: string): string {
  const safe = escapeHtml(raw);
  return kind === "plain" ? safe : `<span class="md-tok-${kind}">${safe}</span>`;
}

function readQuotedString(code: string, start: number, quote: string, multiline: boolean): number {
  let i = start + 1;
  while (i < code.length) {
    const ch = code[i];
    if (ch === "\\" && i + 1 < code.length) {
      i += 2;
      continue;
    }
    if (!multiline && ch === "\n") {
      return i;
    }
    if (ch === quote) {
      return i + 1;
    }
    i += 1;
  }
  return code.length;
}

function highlightHtmlLike(code: string): string {
  const out: string[] = [];
  let i = 0;
  while (i < code.length) {
    if (code.startsWith("<!--", i)) {
      const end = code.indexOf("-->", i + 4);
      const next = end === -1 ? code.length : end + 3;
      out.push(emitToken("comment", code.slice(i, next)));
      i = next;
      continue;
    }
    if (code[i] === "<" && (code[i + 1] === "/" || code[i + 1] === "!" || /[A-Za-z?]/.test(code[i + 1] ?? ""))) {
      const tagClose = code.indexOf(">", i + 1);
      const end = tagClose === -1 ? code.length : tagClose + 1;
      const chunk = code.slice(i, end);
      let j = 0;
      const headMatch = /^(<\/?[A-Za-z!?][A-Za-z0-9:_-]*)/.exec(chunk);
      if (headMatch) {
        out.push(emitToken("tag", headMatch[1]));
        j = headMatch[1].length;
      }
      while (j < chunk.length) {
        const ch = chunk[j];
        if (ch === '"' || ch === "'") {
          const sEnd = readQuotedString(chunk, j, ch, true);
          out.push(emitToken("string", chunk.slice(j, sEnd)));
          j = sEnd;
        } else if (/[A-Za-z_:@-]/.test(ch)) {
          let k = j + 1;
          while (k < chunk.length && /[A-Za-z0-9_:@.-]/.test(chunk[k])) k += 1;
          out.push(emitToken("attr", chunk.slice(j, k)));
          j = k;
        } else if (ch === ">" || (ch === "/" && chunk[j + 1] === ">")) {
          const closeTok = ch === "/" ? "/>" : ">";
          out.push(emitToken("tag", closeTok));
          j += closeTok.length;
        } else {
          out.push(emitToken("plain", ch));
          j += 1;
        }
      }
      i = end;
      continue;
    }
    const nextLt = code.indexOf("<", i + 1);
    const end = nextLt === -1 ? code.length : nextLt;
    out.push(emitToken("plain", code.slice(i, end)));
    i = end;
  }
  return out.join("");
}

function highlightJson(code: string): string {
  const out: string[] = [];
  let i = 0;
  while (i < code.length) {
    const ch = code[i];
    if (ch === "/" && code[i + 1] === "/") {
      const nl = code.indexOf("\n", i + 2);
      const end = nl === -1 ? code.length : nl;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if (ch === "/" && code[i + 1] === "*") {
      const close = code.indexOf("*/", i + 2);
      const end = close === -1 ? code.length : close + 2;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if (ch === '"') {
      const end = readQuotedString(code, i, '"', false);
      let look = end;
      while (look < code.length && (code[look] === " " || code[look] === "\t")) look += 1;
      const isKey = code[look] === ":";
      out.push(emitToken(isKey ? "key" : "string", code.slice(i, end)));
      i = end;
      continue;
    }
    if ((ch === "-" && /[0-9]/.test(code[i + 1] ?? "")) || /[0-9]/.test(ch)) {
      const m = /^-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/.exec(code.slice(i));
      if (m) {
        out.push(emitToken("number", m[0]));
        i += m[0].length;
        continue;
      }
    }
    if (/[a-z]/.test(ch)) {
      const m = /^(?:true|false|null)\b/.exec(code.slice(i));
      if (m) {
        out.push(emitToken("keyword", m[0]));
        i += m[0].length;
        continue;
      }
    }
    out.push(emitToken("plain", ch));
    i += 1;
  }
  return out.join("");
}

function highlightCss(code: string): string {
  const out: string[] = [];
  let i = 0;
  let braceDepth = 0;
  while (i < code.length) {
    const ch = code[i];
    if (ch === "/" && code[i + 1] === "*") {
      const close = code.indexOf("*/", i + 2);
      const end = close === -1 ? code.length : close + 2;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const end = readQuotedString(code, i, ch, false);
      out.push(emitToken("string", code.slice(i, end)));
      i = end;
      continue;
    }
    if (ch === "{") {
      braceDepth += 1;
      out.push(emitToken("plain", ch));
      i += 1;
      continue;
    }
    if (ch === "}") {
      braceDepth = Math.max(0, braceDepth - 1);
      out.push(emitToken("plain", ch));
      i += 1;
      continue;
    }
    if (ch === "@") {
      const m = /^@[A-Za-z-]+/.exec(code.slice(i));
      if (m) {
        out.push(emitToken("keyword", m[0]));
        i += m[0].length;
        continue;
      }
    }
    if (ch === "#" && /[0-9a-fA-F]{3,8}\b/.test(code.slice(i + 1))) {
      const m = /^#[0-9a-fA-F]{3,8}/.exec(code.slice(i));
      if (m) {
        out.push(emitToken(braceDepth > 0 ? "number" : "tag", m[0]));
        i += m[0].length;
        continue;
      }
    }
    if (/[0-9]/.test(ch)) {
      const m = /^\d+(?:\.\d+)?(?:px|rem|em|vh|vw|%|ms|s|deg|fr)?/.exec(code.slice(i));
      if (m) {
        out.push(emitToken("number", m[0]));
        i += m[0].length;
        continue;
      }
    }
    if (/[A-Za-z_-]/.test(ch)) {
      const m = /^[A-Za-z_-][A-Za-z0-9_-]*/.exec(code.slice(i));
      if (m) {
        const after = code[i + m[0].length];
        if (braceDepth > 0 && after === ":") {
          out.push(emitToken("key", m[0]));
        } else if (after === "(") {
          out.push(emitToken("fn", m[0]));
        } else if (braceDepth === 0) {
          out.push(emitToken("tag", m[0]));
        } else {
          out.push(emitToken("plain", m[0]));
        }
        i += m[0].length;
        continue;
      }
    }
    out.push(emitToken("plain", ch));
    i += 1;
  }
  return out.join("");
}

function highlightCodeGeneral(
  code: string,
  lang: Exclude<HighlightLang, "plain" | "html" | "css" | "json">
): string {
  const keywords = LANG_KEYWORDS[lang];
  const out: string[] = [];
  let i = 0;
  const hashComment = lang === "py" || lang === "bash";
  const dashComment = lang === "sql";
  const pctComment = lang === "mermaid";
  const slashComment = !hashComment && !dashComment && !pctComment;

  while (i < code.length) {
    const ch = code[i];
    const next = code[i + 1] ?? "";

    // Comments
    if (slashComment && ch === "/" && next === "/") {
      const nl = code.indexOf("\n", i + 2);
      const end = nl === -1 ? code.length : nl;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if ((slashComment || dashComment) && ch === "/" && next === "*") {
      const close = code.indexOf("*/", i + 2);
      const end = close === -1 ? code.length : close + 2;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if (hashComment && ch === "#") {
      const nl = code.indexOf("\n", i + 1);
      const end = nl === -1 ? code.length : nl;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if (dashComment && ch === "-" && next === "-") {
      const nl = code.indexOf("\n", i + 2);
      const end = nl === -1 ? code.length : nl;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }
    if (pctComment && ch === "%" && next === "%") {
      const nl = code.indexOf("\n", i + 2);
      const end = nl === -1 ? code.length : nl;
      out.push(emitToken("comment", code.slice(i, end)));
      i = end;
      continue;
    }

    // Python triple quotes
    if (lang === "py" && (code.startsWith('"""', i) || code.startsWith("'''", i))) {
      const delim = code.slice(i, i + 3);
      const close = code.indexOf(delim, i + 3);
      const end = close === -1 ? code.length : close + 3;
      out.push(emitToken("string", code.slice(i, end)));
      i = end;
      continue;
    }

    // Strings
    if (ch === '"' || (ch === "`" && (lang === "js" || lang === "go" || lang === "bash"))) {
      const end = readQuotedString(code, i, ch, ch === "`");
      out.push(emitToken("string", code.slice(i, end)));
      i = end;
      continue;
    }
    if (ch === "'") {
      if (lang === "rust") {
        // Distinguish Rust lifetimes ('a, 'static) from char literals ('x', '\n')
        const charMatch = /^'(?:\\.|[^'\\\n])'/.exec(code.slice(i));
        if (charMatch) {
          out.push(emitToken("string", charMatch[0]));
          i += charMatch[0].length;
          continue;
        }
        const lifeMatch = /^'[A-Za-z_][A-Za-z0-9_]*/.exec(code.slice(i));
        if (lifeMatch) {
          out.push(emitToken("attr", lifeMatch[0]));
          i += lifeMatch[0].length;
          continue;
        }
      } else {
        const end = readQuotedString(code, i, "'", false);
        out.push(emitToken("string", code.slice(i, end)));
        i = end;
        continue;
      }
    }

    // Attributes / decorators / shell variables
    if (lang === "bash" && ch === "$") {
      const m = /^\$(?:\{[^}\n]+\}|[A-Za-z_][A-Za-z0-9_]*|[0-9@#?*!-])/.exec(code.slice(i));
      if (m) {
        out.push(emitToken("attr", m[0]));
        i += m[0].length;
        continue;
      }
    }
    if ((lang === "py" || lang === "swift" || lang === "kotlin" || lang === "js") && ch === "@") {
      const m = /^@[A-Za-z_][A-Za-z0-9_.]*/.exec(code.slice(i));
      if (m) {
        out.push(emitToken("attr", m[0]));
        i += m[0].length;
        continue;
      }
    }
    if (lang === "rust" && ch === "#" && (next === "[" || (next === "!" && code[i + 2] === "["))) {
      const close = code.indexOf("]", i + 2);
      if (close !== -1 && close - i < 80) {
        out.push(emitToken("attr", code.slice(i, close + 1)));
        i = close + 1;
        continue;
      }
    }

    // Mermaid arrows
    if (lang === "mermaid") {
      const arrowMatch = /^(?:-\.->|==>|-->|-->>|->>|->|---|--x|-x)/.exec(code.slice(i));
      if (arrowMatch) {
        out.push(emitToken("op", arrowMatch[0]));
        i += arrowMatch[0].length;
        continue;
      }
    }

    // Numbers
    if (/[0-9]/.test(ch)) {
      const m = /^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?(?:u8|u16|u32|u64|usize|i8|i16|i32|i64|isize|f32|f64)?)/.exec(
        code.slice(i)
      );
      if (m) {
        out.push(emitToken("number", m[0]));
        i += m[0].length;
        continue;
      }
    }

    // Identifiers / keywords / types / function calls
    if (/[A-Za-z_]/.test(ch)) {
      const m = /^[A-Za-z_][A-Za-z0-9_]*/.exec(code.slice(i));
      if (m) {
        const word = m[0];
        const afterPos = i + word.length;
        const lookup = lang === "sql" ? word.toLowerCase() : word;
        if (keywords.has(lookup)) {
          out.push(emitToken("keyword", word));
        } else if (lang === "rust" && code[afterPos] === "!") {
          out.push(emitToken("fn", `${word}!`));
          i = afterPos + 1;
          continue;
        } else if (code[afterPos] === "(") {
          out.push(emitToken("fn", word));
        } else if (/^[A-Z][A-Za-z0-9_]*$/.test(word) && lang !== "sql" && lang !== "bash") {
          out.push(emitToken("type", word));
        } else {
          out.push(emitToken("plain", word));
        }
        i = afterPos;
        continue;
      }
    }

    out.push(emitToken("plain", ch));
    i += 1;
  }
  return out.join("");
}

export function highlightCodeToHtml(code: string, rawLang: string): string {
  if (!code || code.length > HIGHLIGHT_MAX_CHARS) {
    return escapeHtml(code);
  }
  const lang = normalizeHighlightLanguage(rawLang);
  if (lang === "plain") return escapeHtml(code);
  if (lang === "html") return highlightHtmlLike(code);
  if (lang === "json") return highlightJson(code);
  if (lang === "css") return highlightCss(code);
  return highlightCodeGeneral(code, lang);
}

// ============================================================================
// Sandboxed Artifact Preview (SVG / HTML / Built-in CSP-safe Mermaid SVG)
// ============================================================================

export type ArtifactKind = "svg" | "html" | "mermaid";

export function isArtifactLanguage(rawLang: string): ArtifactKind | null {
  const low = rawLang.trim().toLowerCase();
  if (low === "svg") return "svg";
  if (low === "html" || low === "htm") return "html";
  if (low === "mermaid" || low === "mmd") return "mermaid";
  return null;
}

/**
 * Defense-in-depth sanitizer before placing HTML/SVG into `<iframe sandbox="" srcdoc="...">`.
 * The iframe itself has `sandbox=""` (zero scripts, zero same-origin, zero forms/popups),
 * and we also strip script tags and inline event handlers defensively.
 */
function stripScriptsForStaticPreview(raw: string): string {
  return raw
    .replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, "")
    .replace(/<script\b[^>]*\/?>/gi, "")
    .replace(/\son[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, "");
}

export function buildSandboxedArtifactSrcdoc(kind: "svg" | "html", source: string): string {
  const cleaned = stripScriptsForStaticPreview(source).trim();
  if (kind === "svg") {
    return [
      "<!doctype html>",
      "<html><head><meta charset=\"utf-8\"><style>",
      "html,body{margin:0;padding:14px;background:#ffffff;color:#0f172a;display:flex;align-items:center;justify-content:center;min-height:100%;box-sizing:border-box;font-family:system-ui,-apple-system,sans-serif;}",
      "svg{max-width:100%;height:auto;display:block;}",
      "</style></head><body>",
      cleaned,
      "</body></html>",
    ].join("");
  }
  if (/^\s*(?:<!doctype\s+html|<html[\s>])/i.test(cleaned)) {
    return cleaned;
  }
  return [
    "<!doctype html>",
    "<html><head><meta charset=\"utf-8\"><style>",
    "html,body{margin:0;padding:14px;background:#ffffff;color:#0f172a;font-family:system-ui,-apple-system,sans-serif;line-height:1.5;box-sizing:border-box;}",
    "img,svg,table{max-width:100%;}",
    "</style></head><body>",
    cleaned,
    "</body></html>",
  ].join("");
}

export interface MermaidRenderResult {
  ok: boolean;
  svg: string;
  diagramKind?: "flowchart" | "sequence";
}

function estimateLabelPixelWidth(label: string): number {
  let units = 0;
  for (const ch of label) {
    units += /[\u3000-\u9fff\uff00-\uffef]/.test(ch) ? 13 : 7.6;
  }
  return Math.max(76, Math.min(240, Math.ceil(units + 28)));
}

function truncateSvgLabel(label: string, maxChars = 28): string {
  const clean = label.replace(/\s+/g, " ").trim();
  const chars = Array.from(clean);
  if (chars.length <= maxChars) return clean;
  return `${chars.slice(0, maxChars - 1).join("")}…`;
}

type FlowNodeShape = "rect" | "round" | "diamond" | "circle";

interface FlowNode {
  id: string;
  label: string;
  shape: FlowNodeShape;
  order: number;
}

interface FlowEdge {
  from: string;
  to: string;
  label: string;
  dashed: boolean;
  thick: boolean;
  noArrow: boolean;
}

function parseFlowNodeToken(raw: string): { id: string; label: string; shape: FlowNodeShape } | null {
  const s = raw.trim().replace(/;$/, "").trim();
  if (!s) return null;
  const patterns: Array<[RegExp, FlowNodeShape]> = [
    [/^([A-Za-z0-9_.-]+)\s*\(\((.+)\)\)$/, "circle"],
    [/^([A-Za-z0-9_.-]+)\s*\(\[(.+)\]\)$/, "round"],
    [/^([A-Za-z0-9_.-]+)\s*\[\[(.+)\]\]$/, "rect"],
    [/^([A-Za-z0-9_.-]+)\s*\[\((.+)\)\]$/, "round"],
    [/^([A-Za-z0-9_.-]+)\s*\{(.+)\}$/, "diamond"],
    [/^([A-Za-z0-9_.-]+)\s*\((.+)\)$/, "round"],
    [/^([A-Za-z0-9_.-]+)\s*\[(.+)\]$/, "rect"],
    [/^([A-Za-z0-9_.-]+)$/, "rect"],
  ];
  for (const [re, shape] of patterns) {
    const m = re.exec(s);
    if (m) {
      const id = m[1];
      const rawLabel = (m[2] ?? id).trim().replace(/^["'](.*)["']$/, "$1");
      return { id, label: rawLabel || id, shape };
    }
  }
  return null;
}

function renderFlowchartMermaid(lines: string[], direction: string): MermaidRenderResult {
  const nodes = new Map<string, FlowNode>();
  const edges: FlowEdge[] = [];
  let order = 0;

  const upsertNode = (token: string): string | null => {
    const parsed = parseFlowNodeToken(token);
    if (!parsed) return null;
    const existing = nodes.get(parsed.id);
    if (!existing) {
      nodes.set(parsed.id, { ...parsed, order: order++ });
    } else if (parsed.label !== parsed.id && existing.label === existing.id) {
      existing.label = parsed.label;
      existing.shape = parsed.shape;
    }
    return parsed.id;
  };

  const edgeRe =
    /\s*(-->\s*\|([^|]*)\||-\.->\s*\|([^|]*)\||==>\s*\|([^|]*)\||--\s+([^->\n]+?)\s+-->|-\.\s+([^->\n]+?)\s+\.->|-->|-\.->|==>|---)\s*/g;

  for (const rawLine of lines) {
    const line = rawLine.replace(/%%.*$/, "").trim();
    if (
      !line ||
      /^(?:subgraph|end|style|classDef|class|click|linkStyle|direction)\b/i.test(line)
    ) {
      continue;
    }
    edgeRe.lastIndex = 0;
    const matches = Array.from(line.matchAll(edgeRe));
    if (matches.length === 0) {
      upsertNode(line);
      continue;
    }
    let prevEnd = 0;
    const segments: string[] = [];
    for (const m of matches) {
      segments.push(line.slice(prevEnd, m.index ?? 0));
      prevEnd = (m.index ?? 0) + m[0].length;
    }
    segments.push(line.slice(prevEnd));

    for (let idx = 0; idx < matches.length; idx += 1) {
      const m = matches[idx];
      const op = m[1];
      const label = (m[2] ?? m[3] ?? m[4] ?? m[5] ?? m[6] ?? "").trim().replace(/^["'](.*)["']$/, "$1");
      const fromParts = segments[idx].split("&");
      const toParts = segments[idx + 1].split("&");
      for (const fp of fromParts) {
        const fromId = upsertNode(fp);
        if (!fromId) continue;
        for (const tp of toParts) {
          const toId = upsertNode(tp);
          if (!toId) continue;
          edges.push({
            from: fromId,
            to: toId,
            label,
            dashed: op.includes("-."),
            thick: op.includes("=="),
            noArrow: op === "---",
          });
        }
      }
    }
  }

  if (nodes.size === 0 || nodes.size > 40) {
    return { ok: false, svg: "" };
  }

  // Topological longest-path layering with cycle protection
  const inDegree = new Map<string, number>();
  const outgoing = new Map<string, string[]>();
  for (const id of nodes.keys()) {
    inDegree.set(id, 0);
    outgoing.set(id, []);
  }
  for (const e of edges) {
    if (e.from === e.to) continue;
    outgoing.get(e.from)?.push(e.to);
    inDegree.set(e.to, (inDegree.get(e.to) ?? 0) + 1);
  }

  const layerOf = new Map<string, number>();
  const queue: string[] = Array.from(nodes.values())
    .sort((a, b) => a.order - b.order)
    .filter((n) => (inDegree.get(n.id) ?? 0) === 0)
    .map((n) => n.id);
  if (queue.length === 0) {
    const first = Array.from(nodes.values()).sort((a, b) => a.order - b.order)[0];
    if (first) queue.push(first.id);
  }
  for (const id of queue) layerOf.set(id, 0);

  let steps = 0;
  const maxSteps = nodes.size * (edges.length + 2) + 8;
  while (queue.length > 0 && steps < maxSteps) {
    steps += 1;
    const cur = queue.shift()!;
    const curLayer = layerOf.get(cur) ?? 0;
    for (const nxt of outgoing.get(cur) ?? []) {
      const nextLayer = curLayer + 1;
      const existing = layerOf.get(nxt);
      if (existing === undefined || (nextLayer > existing && nextLayer < nodes.size)) {
        layerOf.set(nxt, nextLayer);
        queue.push(nxt);
      }
    }
  }
  for (const n of nodes.values()) {
    if (!layerOf.has(n.id)) layerOf.set(n.id, 0);
  }

  const dir = direction.toUpperCase();
  const horizontal = dir === "LR" || dir === "RL";
  const reversed = dir === "RL" || dir === "BT";

  const maxLayer = Math.max(0, ...Array.from(layerOf.values()));
  const layers: FlowNode[][] = Array.from({ length: maxLayer + 1 }, () => []);
  for (const n of Array.from(nodes.values()).sort((a, b) => a.order - b.order)) {
    const rawL = layerOf.get(n.id) ?? 0;
    const l = reversed ? maxLayer - rawL : rawL;
    layers[l].push(n);
  }

  const nodeH = 42;
  const padX = 28;
  const padY = 24;
  const gapMain = horizontal ? 62 : 52;
  const gapCross = horizontal ? 26 : 30;

  const boxMap = new Map<string, { x: number; y: number; w: number; h: number; node: FlowNode }>();
  const widthOf = (n: FlowNode) =>
    n.shape === "diamond" ? Math.max(108, estimateLabelPixelWidth(n.label) + 18) : estimateLabelPixelWidth(n.label);
  const heightOf = (n: FlowNode) => (n.shape === "diamond" ? 56 : nodeH);

  let totalW = 0;
  let totalH = 0;

  if (horizontal) {
    const colWidths = layers.map((col) => Math.max(90, ...col.map(widthOf)));
    const colHeights = layers.map(
      (col) => col.reduce((sum, n) => sum + heightOf(n), 0) + Math.max(0, col.length - 1) * gapCross
    );
    const maxColH = Math.max(nodeH, ...colHeights);
    let curX = padX;
    for (let c = 0; c < layers.length; c += 1) {
      const col = layers[c];
      const colW = colWidths[c];
      let curY = padY + Math.round((maxColH - colHeights[c]) / 2);
      for (const n of col) {
        const w = widthOf(n);
        const h = heightOf(n);
        boxMap.set(n.id, { x: curX + Math.round((colW - w) / 2), y: curY, w, h, node: n });
        curY += h + gapCross;
      }
      curX += colW + gapMain;
    }
    totalW = curX - gapMain + padX;
    totalH = maxColH + padY * 2;
  } else {
    const rowWidths = layers.map(
      (row) => row.reduce((sum, n) => sum + widthOf(n), 0) + Math.max(0, row.length - 1) * gapCross
    );
    const rowHeights = layers.map((row) => Math.max(nodeH, ...row.map(heightOf)));
    const maxRowW = Math.max(120, ...rowWidths);
    let curY = padY;
    for (let r = 0; r < layers.length; r += 1) {
      const row = layers[r];
      const rowH = rowHeights[r];
      let curX = padX + Math.round((maxRowW - rowWidths[r]) / 2);
      for (const n of row) {
        const w = widthOf(n);
        const h = heightOf(n);
        boxMap.set(n.id, { x: curX, y: curY + Math.round((rowH - h) / 2), w, h, node: n });
        curX += w + gapCross;
      }
      curY += rowH + gapMain;
    }
    totalW = maxRowW + padX * 2;
    totalH = curY - gapMain + padY;
  }

  const markerId = "md-mmd-arrow";
  const edgeSvg: string[] = [];
  for (const e of edges) {
    const a = boxMap.get(e.from);
    const b = boxMap.get(e.to);
    if (!a || !b) continue;
    let x1: number;
    let y1: number;
    let x2: number;
    let y2: number;
    if (horizontal) {
      const forward = b.x >= a.x;
      x1 = forward ? a.x + a.w : a.x;
      y1 = a.y + a.h / 2;
      x2 = forward ? b.x : b.x + b.w;
      y2 = b.y + b.h / 2;
    } else {
      const down = b.y >= a.y;
      x1 = a.x + a.w / 2;
      y1 = down ? a.y + a.h : a.y;
      x2 = b.x + b.w / 2;
      y2 = down ? b.y : b.y + b.h;
    }
    const mx = (x1 + x2) / 2;
    const my = (y1 + y2) / 2;
    const d = horizontal
      ? `M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`
      : `M ${x1} ${y1} C ${x1} ${my}, ${x2} ${my}, ${x2} ${y2}`;
    const strokeW = e.thick ? 2.4 : 1.5;
    const dashAttr = e.dashed ? ` stroke-dasharray="5 4"` : "";
    const markerAttr = e.noArrow ? "" : ` marker-end="url(#${markerId})"`;
    edgeSvg.push(
      `<path d="${d}" fill="none" stroke="currentColor" stroke-opacity="0.65" stroke-width="${strokeW}"${dashAttr}${markerAttr} />`
    );
    if (e.label) {
      const txt = truncateSvgLabel(e.label, 20);
      const pillW = Math.max(32, Math.min(140, estimateLabelPixelWidth(txt) - 10));
      edgeSvg.push(
        `<rect x="${Math.round(mx - pillW / 2)}" y="${Math.round(my - 10)}" width="${pillW}" height="20" rx="10" class="md-mmd-edge-pill" />`,
        `<text x="${Math.round(mx)}" y="${Math.round(my + 4)}" text-anchor="middle" class="md-mmd-edge-label">${escapeHtml(txt)}</text>`
      );
    }
  }

  const nodeSvg: string[] = [];
  for (const { x, y, w, h, node } of boxMap.values()) {
    const cx = Math.round(x + w / 2);
    const cy = Math.round(y + h / 2);
    const safeLabel = escapeHtml(truncateSvgLabel(node.label, 26));
    if (node.shape === "diamond") {
      const pts = `${cx},${y} ${x + w},${cy} ${cx},${y + h} ${x},${cy}`;
      nodeSvg.push(
        `<polygon points="${pts}" class="md-mmd-node md-mmd-diamond" />`,
        `<text x="${cx}" y="${cy + 4}" text-anchor="middle" class="md-mmd-node-label">${safeLabel}</text>`
      );
    } else if (node.shape === "circle") {
      const rx = Math.round(w / 2);
      const ry = Math.round(h / 2);
      nodeSvg.push(
        `<ellipse cx="${cx}" cy="${cy}" rx="${rx}" ry="${ry}" class="md-mmd-node md-mmd-circle" />`,
        `<text x="${cx}" y="${cy + 4}" text-anchor="middle" class="md-mmd-node-label">${safeLabel}</text>`
      );
    } else {
      const radius = node.shape === "round" ? 18 : 8;
      nodeSvg.push(
        `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${radius}" class="md-mmd-node" />`,
        `<text x="${cx}" y="${cy + 4}" text-anchor="middle" class="md-mmd-node-label">${safeLabel}</text>`
      );
    }
  }

  const svg = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${totalW} ${totalH}" width="${totalW}" height="${totalH}" class="md-mermaid-diagram">`,
    `<defs><marker id="${markerId}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M 0 1 L 10 5 L 0 9 z" fill="currentColor" fill-opacity="0.72" /></marker></defs>`,
    ...edgeSvg,
    ...nodeSvg,
    `</svg>`,
  ].join("");

  return { ok: true, svg, diagramKind: "flowchart" };
}

function renderSequenceMermaid(lines: string[]): MermaidRenderResult {
  const participants: Array<{ id: string; label: string }> = [];
  const pIndex = new Map<string, number>();
  const ensureParticipant = (id: string, label?: string): number => {
    const cleanId = id.trim();
    const existing = pIndex.get(cleanId);
    if (existing !== undefined) {
      if (label && participants[existing].label === cleanId) {
        participants[existing].label = label.trim();
      }
      return existing;
    }
    const idx = participants.length;
    pIndex.set(cleanId, idx);
    participants.push({ id: cleanId, label: (label || cleanId).trim() });
    return idx;
  };

  type SeqEvent =
    | { kind: "msg"; from: number; to: number; text: string; dashed: boolean }
    | { kind: "note"; from: number; to: number; text: string };
  const events: SeqEvent[] = [];

  for (const rawLine of lines) {
    const line = rawLine.replace(/%%.*$/, "").trim();
    if (!line) continue;
    const pMatch = /^(?:participant|actor)\s+([A-Za-z0-9_.-]+)(?:\s+as\s+(.+))?$/i.exec(line);
    if (pMatch) {
      ensureParticipant(pMatch[1], pMatch[2]);
      continue;
    }
    const noteMatch = /^Note\s+(?:over|left of|right of)\s+([A-Za-z0-9_.-]+)(?:\s*,\s*([A-Za-z0-9_.-]+))?\s*:\s*(.+)$/i.exec(
      line
    );
    if (noteMatch) {
      const a = ensureParticipant(noteMatch[1]);
      const b = noteMatch[2] ? ensureParticipant(noteMatch[2]) : a;
      events.push({ kind: "note", from: Math.min(a, b), to: Math.max(a, b), text: noteMatch[3].trim() });
      continue;
    }
    const msgMatch =
      /^([A-Za-z0-9_.-]+)\s*(-->>|->>|-->|->|--x|-x|--\)|-\))[+-]?\s*([A-Za-z0-9_.-]+)\s*:\s*(.*)$/.exec(
        line
      );
    if (msgMatch) {
      const from = ensureParticipant(msgMatch[1]);
      const to = ensureParticipant(msgMatch[3]);
      events.push({
        kind: "msg",
        from,
        to,
        text: msgMatch[4].trim(),
        dashed: msgMatch[2].startsWith("--"),
      });
    }
  }

  if (participants.length === 0 || events.length === 0 || participants.length > 12) {
    return { ok: false, svg: "" };
  }

  const colW = 152;
  const padX = 28;
  const headH = 36;
  const topY = 20;
  const rowStep = 44;
  const totalW = padX * 2 + participants.length * colW;
  const bodyH = events.length * rowStep + 26;
  const bottomBoxY = topY + headH + bodyH;
  const totalH = bottomBoxY + headH + 20;
  const colCenter = (idx: number) => Math.round(padX + idx * colW + colW / 2);

  const markerId = "md-mmd-seq-arrow";
  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${totalW} ${totalH}" width="${totalW}" height="${totalH}" class="md-mermaid-diagram">`,
    `<defs><marker id="${markerId}" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M 0 1 L 10 5 L 0 9 z" fill="currentColor" fill-opacity="0.78" /></marker></defs>`,
  ];

  // Lifelines + participant headers/footers
  participants.forEach((p, idx) => {
    const cx = colCenter(idx);
    const boxW = Math.min(colW - 18, Math.max(82, estimateLabelPixelWidth(p.label)));
    const bx = Math.round(cx - boxW / 2);
    const safeLabel = escapeHtml(truncateSvgLabel(p.label, 18));
    parts.push(
      `<line x1="${cx}" y1="${topY + headH}" x2="${cx}" y2="${bottomBoxY}" stroke="currentColor" stroke-opacity="0.28" stroke-dasharray="4 4" />`,
      `<rect x="${bx}" y="${topY}" width="${boxW}" height="${headH}" rx="8" class="md-mmd-node" />`,
      `<text x="${cx}" y="${topY + 22}" text-anchor="middle" class="md-mmd-node-label">${safeLabel}</text>`,
      `<rect x="${bx}" y="${bottomBoxY}" width="${boxW}" height="${headH}" rx="8" class="md-mmd-node" />`,
      `<text x="${cx}" y="${bottomBoxY + 22}" text-anchor="middle" class="md-mmd-node-label">${safeLabel}</text>`
    );
  });

  // Messages & notes
  events.forEach((ev, idx) => {
    const y = topY + headH + 28 + idx * rowStep;
    if (ev.kind === "note") {
      const x1 = colCenter(ev.from) - 54;
      const x2 = colCenter(ev.to) + 54;
      const w = Math.max(108, x2 - x1);
      const safe = escapeHtml(truncateSvgLabel(ev.text, 30));
      parts.push(
        `<rect x="${x1}" y="${y - 14}" width="${w}" height="26" rx="6" class="md-mmd-note" />`,
        `<text x="${Math.round(x1 + w / 2)}" y="${y + 3}" text-anchor="middle" class="md-mmd-edge-label">${safe}</text>`
      );
      return;
    }
    const x1 = colCenter(ev.from);
    const x2 = colCenter(ev.to);
    const dashAttr = ev.dashed ? ` stroke-dasharray="5 4"` : "";
    const safeText = escapeHtml(truncateSvgLabel(ev.text, 28));
    if (ev.from === ev.to) {
      parts.push(
        `<path d="M ${x1} ${y - 8} L ${x1 + 36} ${y - 8} L ${x1 + 36} ${y + 10} L ${x1 + 2} ${y + 10}" fill="none" stroke="currentColor" stroke-opacity="0.72" stroke-width="1.5"${dashAttr} marker-end="url(#${markerId})" />`,
        `<text x="${x1 + 42}" y="${y + 4}" text-anchor="start" class="md-mmd-edge-label">${safeText}</text>`
      );
    } else {
      const mx = Math.round((x1 + x2) / 2);
      parts.push(
        `<line x1="${x1}" y1="${y}" x2="${x2}" y2="${y}" stroke="currentColor" stroke-opacity="0.72" stroke-width="1.5"${dashAttr} marker-end="url(#${markerId})" />`,
        `<text x="${mx}" y="${y - 7}" text-anchor="middle" class="md-mmd-edge-label">${safeText}</text>`
      );
    }
  });

  parts.push("</svg>");
  return { ok: true, svg: parts.join(""), diagramKind: "sequence" };
}

export function renderMermaidToSvg(source: string): MermaidRenderResult {
  const lines = source
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l.length > 0 && !l.startsWith("%%"));
  if (lines.length === 0) return { ok: false, svg: "" };
  const head = lines[0];
  const flowMatch = /^(?:graph|flowchart)\s+(TD|TB|LR|RL|BT)\b/i.exec(head);
  if (flowMatch) {
    return renderFlowchartMermaid(lines.slice(1), flowMatch[1]);
  }
  if (/^sequenceDiagram\b/i.test(head)) {
    return renderSequenceMermaid(lines.slice(1));
  }
  return { ok: false, svg: "" };
}

function renderCodeBlockHtml(lang: string, code: string, closedFence: boolean): string {
  const highlighted = highlightCodeToHtml(code, lang);
  const artifactKind = closedFence ? isArtifactLanguage(lang) : null;
  if (!artifactKind) {
    return `<div class="md-code-block"><div class="md-code-head"><span class="md-code-lang">${escapeHtml(lang)}</span><button class="md-copy-code-btn" type="button">${tHtml("复制代码")}</button></div><pre class="md-pre"><code>${highlighted}</code></pre></div>`;
  }

  let previewInner = "";
  if (artifactKind === "mermaid") {
    const rendered = renderMermaidToSvg(code);
    previewInner = rendered.ok
      ? `<div class="md-mermaid-svg" role="img" aria-label="${tHtml("Mermaid 图表预览")}">${rendered.svg}</div>`
      : `<div class="md-artifact-fallback">${tHtml("暂不支持该 Mermaid 语法的轻量渲染，已显示源码")}</div>`;
  } else {
    const srcdoc = buildSandboxedArtifactSrcdoc(artifactKind, code);
    const title =
      artifactKind === "svg"
        ? tHtml("SVG 沙盒预览（已禁用脚本）")
        : tHtml("HTML 沙盒预览（已禁用脚本）");
    previewInner = `<iframe class="md-artifact-iframe" sandbox="" loading="lazy" title="${title}" srcdoc="${escapeHtml(srcdoc)}"></iframe>`;
  }

  return [
    `<div class="md-code-block has-artifact" data-artifact-kind="${artifactKind}">`,
    `<div class="md-code-head">`,
    `<span class="md-code-lang">${escapeHtml(lang)}</span>`,
    `<div class="md-code-actions">`,
    `<button class="md-artifact-toggle-btn" type="button" data-artifact-toggle="${artifactKind}" aria-pressed="false">${tHtml("预览")}</button>`,
    `<button class="md-artifact-save-btn" type="button" data-save-artifact-note="${artifactKind}">${tHtml("存为笔记")}</button>`,
    `<button class="md-copy-code-btn" type="button">${tHtml("复制代码")}</button>`,
    `</div>`,
    `</div>`,
    `<pre class="md-pre"><code>${highlighted}</code></pre>`,
    `<div class="md-artifact-preview" data-artifact-preview="${artifactKind}" hidden>${previewInner}</div>`,
    `</div>`,
  ].join("");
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
  const langKey = getLanguage();
  const cacheKey = skipCache
    ? ""
    : memberAliases.length > 0
      ? `${langKey}\u0002${memberAliases.join("\u0001")}\u0000${content}`
      : `${langKey}\u0002${content}`;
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
    out += renderCodeBlockHtml(lang, code, true);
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
    out += renderCodeBlockHtml(lang, code, false);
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

export const DEFAULT_LONG_REPLY_COLLAPSE_CHARS = 1200;

export interface CollapsibleMarkdownOptions {
  messageId: string;
  memberAliases?: string[];
  expandedIds?: ReadonlySet<string> | null;
  thresholdChars?: number;
  cacheResult?: boolean;
  searchQuery?: string;
}

export function renderCollapsibleAssistantMarkdown(
  content: string,
  opts: CollapsibleMarkdownOptions
): string {
  const rendered = renderMessageTextWithMentions(
    content,
    opts.memberAliases ?? [],
    opts.cacheResult ?? true
  );
  const html = opts.searchQuery?.trim()
    ? highlightSearchMatchesInHtml(rendered, opts.searchQuery)
    : rendered;
  const threshold = opts.thresholdChars ?? DEFAULT_LONG_REPLY_COLLAPSE_CHARS;
  const charCount = Array.from(content).length;
  if (charCount <= threshold) {
    return html;
  }
  const expanded =
    Boolean(opts.expandedIds?.has(opts.messageId)) || Boolean(opts.searchQuery?.trim());
  const safeMsgId = escapeHtml(opts.messageId);
  return [
    `<div class="md-collapsible ${expanded ? "is-expanded" : "is-collapsed"}" data-collapse-msg-id="${safeMsgId}">`,
    `<div class="md-collapsible-body">${html}</div>`,
    `<div class="md-collapsible-bar">`,
    expanded ? "" : `<span class="md-collapsible-meta">${tHtml("已折叠 {0} 字", charCount)}</span>`,
    `<button class="md-collapsible-toggle-btn" type="button" data-toggle-collapse-msg="${safeMsgId}" aria-expanded="${expanded}">${expanded ? tHtml("收起") : tHtml("展开全部")}</button>`,
    `</div>`,
    `</div>`,
  ].join("");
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
