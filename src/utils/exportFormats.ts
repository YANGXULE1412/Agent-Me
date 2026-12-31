import { escapeHtml, getLanguage, t, tBackend } from "../i18n";
import type { GroupChatMessage, NoteRecord } from "../types";

export interface ExportMeta {
  subtitle?: string;
  providerLabel?: string;
  exportedAtMs?: number;
  tags?: string[];
  sourceUrl?: string | null;
}

export function sanitizeExportFilename(raw: string, ext: string): string {
  const base = raw
    .trim()
    .replace(/[\\/:*?"<>|\r\n]+/g, "_")
    .replace(/\s+/g, "-")
    .slice(0, 64);
  const cleanExt = ext.replace(/^\.+/, "");
  return `${base || "agentme-export"}.${cleanExt}`;
}

export function formatMessagesAsMarkdown(
  title: string,
  messages: readonly GroupChatMessage[],
  meta?: ExportMeta
): string {
  const lang = getLanguage();
  const exportedAt = new Date(meta?.exportedAtMs ?? Date.now()).toLocaleString(lang);
  const lines: string[] = [`# ${title.trim() || "AgentMe"}`, ""];
  if (meta?.subtitle?.trim()) {
    lines.push(`> ${meta.subtitle.trim()}`);
  }
  if (meta?.providerLabel?.trim()) {
    lines.push(`> ${t("来源：{0}", meta.providerLabel.trim())}`);
  }
  if (meta?.sourceUrl?.trim()) {
    lines.push(`> URL: ${meta.sourceUrl.trim()}`);
  }
  if (meta?.tags && meta.tags.length > 0) {
    lines.push(`> ${meta.tags.map((tg) => `#${tg.trim()}`).join(" ")}`);
  }
  lines.push(t("> 导出时间：{0}", exportedAt), "");

  for (const m of messages) {
    const timeStr = m.createdAtMs ? new Date(m.createdAtMs).toLocaleString(lang) : "";
    const who = m.role === "user" ? t("我") : m.senderName || t("助手");
    lines.push(timeStr ? `### ${who}（${timeStr}）` : `### ${who}`, "");
    if (m.content.trim()) {
      lines.push(m.content.trim(), "");
    }
    for (const att of m.media ?? []) {
      lines.push(t("- 附件：{0} ({1})", att.name || att.kind, att.url));
    }
    if ((m.media ?? []).length > 0) lines.push("");
    if (m.error) {
      lines.push(t("> 状态说明：{0}", tBackend(m.error)), "");
    }
    lines.push("---", "");
  }
  return lines.join("\n");
}

export function formatNoteAsMarkdown(note: NoteRecord): string {
  const synthetic: GroupChatMessage[] = [
    {
      id: note.id,
      role: "assistant",
      sender: null,
      senderName: note.sourceLabel || "AgentMe Note",
      content: note.content,
      createdAtMs: note.updatedAtMs || note.createdAtMs,
      status: "done",
      targets: [],
      error: null,
    },
  ];
  return formatMessagesAsMarkdown(note.title || t("未命名笔记"), synthetic, {
    providerLabel: note.sourceLabel ?? undefined,
    tags: note.tags,
    exportedAtMs: Date.now(),
  });
}

export function downloadBlob(filename: string, blob: Blob): void {
  if (typeof document === "undefined" || typeof URL === "undefined") return;
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  a.rel = "noopener";
  a.style.display = "none";
  document.body.appendChild(a);
  a.click();
  window.setTimeout(() => {
    a.remove();
    URL.revokeObjectURL(url);
  }, 2000);
}

export function downloadTextFile(
  filename: string,
  content: string,
  mime = "text/markdown;charset=utf-8"
): void {
  const blob = new Blob([content], { type: mime });
  downloadBlob(filename, blob);
}

function renderSafePrintableBodyHtml(raw: string): string {
  const normalized = raw.replace(/\r\n/g, "\n");
  const fenceRe = /```([a-zA-Z0-9_.+-]*)[ \t]*\n([\s\S]*?)```/g;
  let out = "";
  let cursor = 0;
  let m: RegExpExecArray | null;
  while ((m = fenceRe.exec(normalized)) !== null) {
    if (m.index > cursor) {
      out += renderPlainParagraphsHtml(normalized.slice(cursor, m.index));
    }
    const lang = m[1]?.trim() || "";
    const code = m[2].replace(/\n$/, "");
    out += `<pre class="export-code">${lang ? `<div class="export-code-lang">${escapeHtml(lang)}</div>` : ""}<code>${escapeHtml(code)}</code></pre>`;
    cursor = m.index + m[0].length;
  }
  if (cursor < normalized.length) {
    out += renderPlainParagraphsHtml(normalized.slice(cursor));
  }
  return out;
}

function renderPlainParagraphsHtml(text: string): string {
  return text
    .split(/\n{2,}/)
    .map((block) => block.trim())
    .filter(Boolean)
    .map((block) => {
      const h = /^(#{1,4})\s+(.+)$/.exec(block);
      if (h) {
        const lvl = Math.min(4, h[1].length + 1);
        return `<h${lvl}>${escapeHtml(h[2])}</h${lvl}>`;
      }
      return `<p>${escapeHtml(block).replace(/\n/g, "<br />")}</p>`;
    })
    .join("");
}

export function buildPrintableHtmlDocument(
  title: string,
  messages: readonly GroupChatMessage[],
  meta?: ExportMeta
): string {
  const lang = getLanguage();
  const exportedAt = new Date(meta?.exportedAtMs ?? Date.now()).toLocaleString(lang);
  const safeTitle = escapeHtml(title.trim() || "AgentMe");
  const metaPills: string[] = [];
  if (meta?.providerLabel?.trim()) metaPills.push(escapeHtml(meta.providerLabel.trim()));
  if (meta?.tags && meta.tags.length > 0) {
    metaPills.push(...meta.tags.map((tg) => `#${escapeHtml(tg.trim())}`));
  }
  metaPills.push(escapeHtml(t("导出时间：{0}", exportedAt)));

  const itemsHtml = messages
    .map((msg) => {
      const who = msg.role === "user" ? t("我") : msg.senderName || t("助手");
      const ts = msg.createdAtMs ? new Date(msg.createdAtMs).toLocaleString(lang) : "";
      const roleCls = msg.role === "user" ? "is-user" : "is-assistant";
      return `
        <section class="export-msg ${roleCls}">
          <div class="export-msg-head">
            <span class="export-msg-who">${escapeHtml(who)}</span>
            ${ts ? `<span class="export-msg-time">${escapeHtml(ts)}</span>` : ""}
          </div>
          <div class="export-msg-body">${renderSafePrintableBodyHtml(msg.content || "")}</div>
          ${msg.error ? `<div class="export-msg-err">${escapeHtml(tBackend(msg.error))}</div>` : ""}
        </section>
      `;
    })
    .join("");

  return `<!doctype html>
<html lang="${escapeHtml(lang)}">
<head>
  <meta charset="utf-8" />
  <title>${safeTitle}</title>
  <style>
    * { box-sizing: border-box; }
    body {
      margin: 0;
      padding: 28px 32px;
      font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", "Segoe UI", sans-serif;
      color: #0f172a;
      background: #ffffff;
      line-height: 1.65;
      font-size: 14px;
    }
    .export-wrap { max-width: 820px; margin: 0 auto; }
    .export-header { border-bottom: 2px solid #e2e8f0; padding-bottom: 14px; margin-bottom: 20px; }
    .export-header h1 { margin: 0 0 8px; font-size: 22px; line-height: 1.3; }
    .export-meta { display: flex; flex-wrap: wrap; gap: 8px; font-size: 12px; color: #475569; }
    .export-pill { padding: 2px 8px; border-radius: 999px; background: #f1f5f9; }
    .export-msg { margin-bottom: 16px; padding: 14px 16px; border-radius: 10px; border: 1px solid #e2e8f0; page-break-inside: avoid; }
    .export-msg.is-user { background: #eff6ff; border-color: #bfdbfe; }
    .export-msg.is-assistant { background: #f8fafc; }
    .export-msg-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; font-size: 12px; color: #475569; }
    .export-msg-who { font-weight: 700; color: #0f172a; }
    .export-msg-body p { margin: 0 0 8px; white-space: pre-wrap; word-break: break-word; }
    .export-msg-body p:last-child { margin-bottom: 0; }
    .export-code { margin: 10px 0; padding: 10px 12px; border-radius: 8px; background: #0f172a; color: #f8fafc; overflow-x: auto; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 12px; line-height: 1.5; }
    .export-code-lang { font-size: 10px; text-transform: uppercase; color: #94a3b8; margin-bottom: 4px; }
    .export-msg-err { margin-top: 8px; color: #b91c1c; font-size: 12px; }
    .export-footer { margin-top: 24px; padding-top: 12px; border-top: 1px solid #e2e8f0; font-size: 11px; color: #64748b; text-align: right; }
    @media print {
      body { padding: 0; }
      .export-msg { break-inside: avoid; }
    }
  </style>
</head>
<body>
  <div class="export-wrap">
    <header class="export-header">
      <h1>${safeTitle}</h1>
      ${meta?.subtitle ? `<div class="export-meta" style="margin-bottom:6px">${escapeHtml(meta.subtitle)}</div>` : ""}
      <div class="export-meta">${metaPills.map((p) => `<span class="export-pill">${p}</span>`).join("")}</div>
    </header>
    <main>${itemsHtml}</main>
    <footer class="export-footer">AgentMe · ${escapeHtml(exportedAt)}</footer>
  </div>
</body>
</html>`;
}

export function buildPrintableNoteHtmlDocument(note: NoteRecord): string {
  const synthetic: GroupChatMessage[] = [
    {
      id: note.id,
      role: "assistant",
      sender: null,
      senderName: note.sourceLabel || "AgentMe",
      content: note.content,
      createdAtMs: note.updatedAtMs || note.createdAtMs,
      status: "done",
      targets: [],
      error: null,
    },
  ];
  return buildPrintableHtmlDocument(note.title || t("未命名笔记"), synthetic, {
    providerLabel: note.sourceLabel ?? undefined,
    tags: note.tags,
  });
}

export function exportViaPrintDialog(html: string): Promise<boolean> {
  if (typeof document === "undefined" || typeof window === "undefined") {
    return Promise.resolve(false);
  }
  return new Promise((resolve) => {
    const iframe = document.createElement("iframe");
    iframe.style.position = "fixed";
    iframe.style.right = "0";
    iframe.style.bottom = "0";
    iframe.style.width = "0";
    iframe.style.height = "0";
    iframe.style.border = "0";
    iframe.setAttribute("aria-hidden", "true");
    let settled = false;
    const cleanup = (ok: boolean) => {
      if (settled) return;
      settled = true;
      window.setTimeout(() => iframe.remove(), 1200);
      resolve(ok);
    };
    iframe.onload = () => {
      try {
        const win = iframe.contentWindow;
        if (!win) {
          cleanup(false);
          return;
        }
        win.focus();
        win.print();
        cleanup(true);
      } catch {
        cleanup(false);
      }
    };
    document.body.appendChild(iframe);
    iframe.srcdoc = html;
    window.setTimeout(() => cleanup(false), 6000);
  });
}

interface CanvasBlock {
  kind: "text" | "code";
  lines: string[];
}

function wrapCanvasText(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number
): string[] {
  const out: string[] = [];
  for (const rawLine of text.replace(/\r\n/g, "\n").split("\n")) {
    if (!rawLine) {
      out.push("");
      continue;
    }
    let current = "";
    for (const ch of rawLine) {
      const candidate = current + ch;
      if (current && ctx.measureText(candidate).width > maxWidth) {
        out.push(current);
        current = ch;
      } else {
        current = candidate;
      }
    }
    if (current) out.push(current);
  }
  return out;
}

function parseContentToCanvasBlocks(
  ctx: CanvasRenderingContext2D,
  content: string,
  textFont: string,
  codeFont: string,
  maxWidth: number
): CanvasBlock[] {
  const blocks: CanvasBlock[] = [];
  const normalized = content.replace(/\r\n/g, "\n");
  const fenceRe = /```[a-zA-Z0-9_.+-]*[ \t]*\n([\s\S]*?)```/g;
  let cursor = 0;
  let m: RegExpExecArray | null;
  while ((m = fenceRe.exec(normalized)) !== null) {
    const before = normalized.slice(cursor, m.index).trim();
    if (before) {
      ctx.font = textFont;
      blocks.push({ kind: "text", lines: wrapCanvasText(ctx, before, maxWidth) });
    }
    const code = m[1].replace(/\n$/, "");
    if (code) {
      ctx.font = codeFont;
      blocks.push({ kind: "code", lines: wrapCanvasText(ctx, code, maxWidth - 20) });
    }
    cursor = m.index + m[0].length;
  }
  const tail = normalized.slice(cursor).trim();
  if (tail) {
    ctx.font = textFont;
    blocks.push({ kind: "text", lines: wrapCanvasText(ctx, tail, maxWidth) });
  }
  return blocks;
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
): void {
  const rad = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.arcTo(x + w, y, x + w, y + h, rad);
  ctx.arcTo(x + w, y + h, x, y + h, rad);
  ctx.arcTo(x, y + h, x, y, rad);
  ctx.arcTo(x, y, x + w, y, rad);
  ctx.closePath();
}

const MAX_SHARE_CARD_CSS_HEIGHT = 11_000;

export async function renderShareCardPngBlob(
  title: string,
  messages: readonly GroupChatMessage[],
  meta?: ExportMeta
): Promise<Blob> {
  if (typeof document === "undefined") {
    throw new Error("Canvas export requires a browser environment");
  }
  const width = 760;
  const padX = 32;
  const cardPad = 16;
  const innerW = width - padX * 2 - cardPad * 2;
  const dpr = 2;

  const titleFont = '700 22px -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", sans-serif';
  const metaFont = '500 12px -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", sans-serif';
  const whoFont = '700 13px -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", sans-serif';
  const textFont = '400 14px -apple-system, BlinkMacSystemFont, "PingFang SC", "Microsoft YaHei", sans-serif';
  const codeFont = '400 12px ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';

  const measureCanvas = document.createElement("canvas");
  const mctx = measureCanvas.getContext("2d");
  if (!mctx) throw new Error("Failed to acquire 2D canvas context");

  mctx.font = titleFont;
  const titleLines = wrapCanvasText(mctx, title.trim() || "AgentMe", width - padX * 2);

  type LayoutCard = {
    isUser: boolean;
    who: string;
    time: string;
    blocks: CanvasBlock[];
    height: number;
  };
  const lang = getLanguage();
  const cards: LayoutCard[] = [];
  let runningY = 34 + titleLines.length * 30 + 34;
  let truncated = false;

  for (const msg of messages) {
    if (!msg.content.trim()) continue;
    const blocks = parseContentToCanvasBlocks(mctx, msg.content, textFont, codeFont, innerW);
    let h = cardPad * 2 + 22;
    for (const blk of blocks) {
      h += blk.kind === "code" ? blk.lines.length * 19 + 18 : blk.lines.length * 22 + 8;
    }
    if (runningY + h + 84 > MAX_SHARE_CARD_CSS_HEIGHT) {
      truncated = true;
      break;
    }
    cards.push({
      isUser: msg.role === "user",
      who: msg.role === "user" ? t("我") : msg.senderName || t("助手"),
      time: msg.createdAtMs ? new Date(msg.createdAtMs).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" }) : "",
      blocks,
      height: h,
    });
    runningY += h + 14;
  }

  const footerH = truncated ? 68 : 48;
  const totalHeight = Math.min(MAX_SHARE_CARD_CSS_HEIGHT, Math.max(240, runningY + footerH));

  const canvas = document.createElement("canvas");
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(totalHeight * dpr);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Failed to acquire 2D render context");
  ctx.scale(dpr, dpr);

  // Background
  ctx.fillStyle = "#f1f5f9";
  ctx.fillRect(0, 0, width, totalHeight);

  // Header
  let y = 34;
  ctx.fillStyle = "#0f172a";
  ctx.font = titleFont;
  for (const line of titleLines) {
    ctx.fillText(line, padX, y);
    y += 30;
  }
  const exportedStr = new Date(meta?.exportedAtMs ?? Date.now()).toLocaleString(lang);
  const headerMeta = [meta?.providerLabel, ...(meta?.tags ?? []).map((tg) => `#${tg}`), exportedStr]
    .filter(Boolean)
    .join(" · ");
  ctx.fillStyle = "#64748b";
  ctx.font = metaFont;
  ctx.fillText(headerMeta, padX, y + 4);
  y += 28;

  // Cards
  for (const card of cards) {
    drawRoundedRect(ctx, padX, y, width - padX * 2, card.height, 12);
    ctx.fillStyle = card.isUser ? "#eff6ff" : "#ffffff";
    ctx.fill();
    ctx.strokeStyle = card.isUser ? "#bfdbfe" : "#e2e8f0";
    ctx.lineWidth = 1;
    ctx.stroke();

    let cy = y + cardPad + 12;
    ctx.font = whoFont;
    ctx.fillStyle = card.isUser ? "#1d4ed8" : "#0f172a";
    ctx.fillText(card.who, padX + cardPad, cy);
    if (card.time) {
      ctx.font = metaFont;
      ctx.fillStyle = "#94a3b8";
      const tw = ctx.measureText(card.time).width;
      ctx.fillText(card.time, width - padX - cardPad - tw, cy);
    }
    cy += 18;

    for (const blk of card.blocks) {
      if (blk.kind === "code") {
        const boxH = blk.lines.length * 19 + 14;
        drawRoundedRect(ctx, padX + cardPad, cy - 6, innerW, boxH, 8);
        ctx.fillStyle = "#0f172a";
        ctx.fill();
        ctx.font = codeFont;
        ctx.fillStyle = "#e2e8f0";
        let codeY = cy + 10;
        for (const cl of blk.lines) {
          ctx.fillText(cl, padX + cardPad + 10, codeY);
          codeY += 19;
        }
        cy += boxH + 8;
      } else {
        ctx.font = textFont;
        ctx.fillStyle = "#1e293b";
        for (const tl of blk.lines) {
          ctx.fillText(tl, padX + cardPad, cy + 6);
          cy += 22;
        }
        cy += 6;
      }
    }
    y += card.height + 14;
  }

  if (truncated) {
    ctx.font = metaFont;
    ctx.fillStyle = "#b45309";
    ctx.fillText(t("内容较长，长图已按最大安全高度截断，完整版请导出 Markdown 或 PDF。"), padX, y + 8);
    y += 22;
  }

  ctx.font = metaFont;
  ctx.fillStyle = "#64748b";
  ctx.fillText(`AgentMe · ${exportedStr}`, padX, totalHeight - 18);

  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((blob) => {
      if (blob) resolve(blob);
      else reject(new Error("Failed to encode share card PNG"));
    }, "image/png");
  });
}

export async function renderNoteShareCardPngBlob(note: NoteRecord): Promise<Blob> {
  const synthetic: GroupChatMessage[] = [
    {
      id: note.id,
      role: "assistant",
      sender: null,
      senderName: note.sourceLabel || "AgentMe",
      content: note.content,
      createdAtMs: note.updatedAtMs || note.createdAtMs,
      status: "done",
      targets: [],
      error: null,
    },
  ];
  return renderShareCardPngBlob(note.title || t("未命名笔记"), synthetic, {
    providerLabel: note.sourceLabel ?? undefined,
    tags: note.tags,
  });
}
