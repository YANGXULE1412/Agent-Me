import { t } from "../i18n";

interface Preview { text: string; warnings: string[] }

export function isPreviewDocument(name: string): boolean {
  return /\.(docx|xlsx|pdf)$/i.test(name);
}

const maxSize = 20 * 1024 * 1024;
const invalid = () => new Error(t("文件损坏、已加密或格式不受支持"));

class PreviewText {
  private parts: string[] = [];
  private length = 0;
  append(value: string) {
    if (!value) return;
    this.length += value.length;
    if (this.length > 200_000) throw new Error(t("正文超过 20 万字，请拆分文档"));
    this.parts.push(value);
  }
  result(warnings: string[]): Preview {
    const text = this.parts.join("").trim();
    if (!text) throw new Error(t("没有可提取的文字，扫描件请使用原件"));
    return { text, warnings };
  }
}

// Read only requested OOXML parts into memory. Never unpack paths or follow external links.
function officeArchive(bytes: Uint8Array<ArrayBuffer>) {
  const data = new DataView(bytes.buffer);
  const u16 = (at: number) => data.getUint16(at, true);
  const u32 = (at: number) => data.getUint32(at, true);
  let end = bytes.length - 22;
  while (end >= Math.max(0, bytes.length - 65557) &&
    (u32(end) !== 0x06054b50 || end + 22 + u16(end + 20) !== bytes.length)) end--;
  if (end < Math.max(0, bytes.length - 65557) || u32(end + 4) || u16(end + 8) !== u16(end + 10)
    || u16(end + 10) > 4096 || u32(end + 16) + u32(end + 12) !== end) throw invalid();
  const decode = new TextDecoder("utf-8", { fatal: true });
  const entries = new Map<string, number>();
  const dir = u32(end + 16);
  let pos = dir;
  for (let i = 0; i < u16(end + 10); i++) {
    if (pos + 46 > end || u32(pos) !== 0x02014b50 || u16(pos + 8) & 1) throw invalid();
    const next = pos + 46 + u16(pos + 28) + u16(pos + 30) + u16(pos + 32);
    if (next > end) throw invalid();
    const name = decode.decode(bytes.subarray(pos + 46, pos + 46 + u16(pos + 28)));
    if (entries.has(name) || name.startsWith("/") || name.includes("\\") || name.split("/").includes("..")) throw invalid();
    entries.set(name, pos);
    pos = next;
  }
  if (pos !== end) throw invalid();

  let remaining = maxSize;
  async function xml(name: string) {
    const p = entries.get(name);
    if (p == null) throw invalid();
    const local = u32(p + 42);
    const method = u16(p + 10);
    if (local + 30 > dir || u32(local) !== 0x04034b50 || u16(local + 8) !== method || u16(local + 6) & 1) throw invalid();
    const nameEnd = local + 30 + u16(local + 26);
    const start = nameEnd + u16(local + 28);
    const size = u32(p + 24);
    const finish = start + u32(p + 20);
    if (finish > dir || decode.decode(bytes.subarray(local + 30, nameEnd)) !== name) throw invalid();
    remaining -= size;
    if (size > 8 * 1024 * 1024 || remaining < 0) throw new Error(t("文档解压后过大，请拆分文件"));
    const source = bytes.subarray(start, finish);
    let body: Uint8Array = source;
    if (method === 8) {
      if (typeof DecompressionStream === "undefined") throw new Error(t("当前系统不支持解压此文档"));
      const stream = new Blob([source]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
      const reader = stream.getReader();
      body = new Uint8Array(size);
      let written = 0;
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        if (written + value.length > size) {
          await reader.cancel();
          throw invalid();
        }
        body.set(value, written);
        written += value.length;
      }
      if (written !== size) throw invalid();
    } else if (method !== 0 || source.length !== size) throw invalid();
    if (crc32(body) !== u32(p + 16)) throw invalid();
    const sourceXml = decode.decode(body);
    if (/<!DOCTYPE|<!ENTITY|<\?xml-stylesheet/i.test(sourceXml) || sourceXml.includes("\0")) throw invalid();
    const doc = new DOMParser().parseFromString(sourceXml, "application/xml");
    if (doc.getElementsByTagNameNS("*", "parsererror").length) throw invalid();
    return doc;
  }
  return { xml, entries };
}

function crc32(data: Uint8Array) {
  let crc = -1;
  for (const byte of data) {
    crc ^= byte;
    for (let n = 0; n < 8; n++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
  }
  return ~crc >>> 0;
}

function nodes(parent: XMLDocument | Element, name: string) {
  return parent.getElementsByTagNameNS("*", name);
}

async function word(archive: ReturnType<typeof officeArchive>) {
  const doc = await archive.xml("word/document.xml");
  if (doc.documentElement.localName !== "document") throw invalid();
  const result = new PreviewText();
  const body = nodes(doc, "body")[0];
  if (!body) throw invalid();
  const walker = doc.createTreeWalker(body, NodeFilter.SHOW_ELEMENT, {
    acceptNode: node => {
      const element = node as Element;
      if (["del", "moveFrom", "drawing", "pict", "object"].includes(element.localName)
        || (element.localName === "r" && nodes(element, "vanish").length)) return NodeFilter.FILTER_REJECT;
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  while (walker.nextNode()) {
    const element = walker.currentNode as Element;
    switch (element.localName) {
      case "p": case "br": case "cr": result.append("\n"); break;
      case "tab": result.append("\t"); break;
      case "t": result.append(element.textContent ?? ""); break;
    }
  }
  return result.result([t("仅提取文档正文，不含页眉、批注和图片")]);
}

function richText(parent: Element): string {
  return Array.from(nodes(parent, "t")).filter(e => e.parentElement?.localName !== "rPh")
    .map(e => e.textContent).join("");
}

async function workbook(archive: ReturnType<typeof officeArchive>) {
  const book = await archive.xml("xl/workbook.xml");
  const rels = await archive.xml("xl/_rels/workbook.xml.rels");
  const targets = new Map(Array.from(nodes(rels, "Relationship")).filter(r => r.getAttribute("TargetMode") !== "External")
    .map(r => [r.getAttribute("Id"), r.getAttribute("Target")]));
  const strings = archive.entries.has("xl/sharedStrings.xml")
    ? Array.from(nodes(await archive.xml("xl/sharedStrings.xml"), "si"), richText) : [];
  const output = new PreviewText();
  let content = false;
  const hidden = (el: Element) => /^(1|true)$/i.test(el.getAttribute("hidden") ?? "");
  for (const sheet of nodes(book, "sheet")) {
    if (["hidden", "veryHidden"].includes(sheet.getAttribute("state") ?? "")) continue;
    const id = Array.from(sheet.attributes).find(attr => attr.localName === "id")?.value;
    const target = id && targets.get(id);
    if (!target) throw invalid();
    if (/^(\/xl\/)?chartsheets\//.test(target)) continue;
    if (!/^(\/xl\/)?worksheets\/[^/]+\.xml$/.test(target)) throw invalid();
    const page = await archive.xml(target.startsWith("/") ? target.slice(1) : "xl/" + target);
    output.append("\n[" + (sheet.getAttribute("name") ?? "") + "]\n");
    const masked = new Uint8Array(16385);
    for (const col of nodes(page, "col")) {
      if (!hidden(col)) continue;
      const lo = Number(col.getAttribute("min")), hi = Number(col.getAttribute("max"));
      if (!Number.isInteger(lo) || !Number.isInteger(hi) || lo < 1 || hi > 16384 || lo > hi) throw invalid();
      masked.fill(1, lo, hi + 1);
    }
    for (const row of nodes(page, "row")) {
      if (hidden(row)) continue;
      let column = 0;
      for (const cell of nodes(row, "c")) {
        const ref = cell.getAttribute("r");
        if (ref) {
          const col = /^([A-Z]{1,3})[1-9]\d*$/.exec(ref)?.[1];
          if (!col) throw invalid();
          column = Array.from(col).reduce((a, ch) => a * 26 + ch.charCodeAt(0) - 64, 0);
        } else column++;
        if (column > 16384) throw invalid();
        if (masked[column]) continue;
        const kind = cell.getAttribute("t");
        const raw = nodes(cell, "v")[0]?.textContent ?? "";
        if (kind === "s" && (!/^\d+$/.test(raw) || strings[Number(raw)] == null)) throw invalid();
        const value = kind === "s" ? strings[Number(raw)] : kind === "inlineStr" ? richText(cell) : raw;
        if (value.trim()) {
          output.append((ref ? ref + " " : "") + value + "\t");
          content = true;
        }
      }
      output.append("\n");
    }
  }
  if (!content) throw new Error(t("表格没有可提取的可见文字或数值"));
  return output.result([t("仅提取可见单元格原始值，公式使用缓存结果，不含图表")]);
}

async function pdf(bytes: Uint8Array<ArrayBuffer>) {
  const [pdfjs, worker] = await Promise.all([
    import("pdfjs-dist/build/pdf.min.mjs"),
    import("pdfjs-dist/build/pdf.worker.min.mjs?url"),
  ]);
  pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
  const task = pdfjs.getDocument({ data: bytes, stopAtErrors: true, useWorkerFetch: false });
  try {
    const doc = await task.promise;
    if (doc.numPages > 500) throw new Error(t("PDF 超过 500 页，请拆分文件"));
    const output = new PreviewText();
    let empty = 0;
    for (let i = 1; i <= doc.numPages; i++) {
      const page = await doc.getPage(i);
      try {
        const items = (await page.getTextContent()).items;
        let hasText = false;
        for (const item of items) {
          if (!("str" in item)) continue;
          if (item.str.trim()) hasText = true;
          output.append(item.str + (item.hasEOL ? "\n" : ""));
        }
        if (!hasText) empty++;
        output.append("\n\n");
      } finally {
        page.cleanup();
      }
    }
    const warnings = [t("仅提取 PDF 文字层，不含图片和手写内容")];
    if (empty) warnings.push(t("{0} 页未提取到文字", empty));
    return output.result(warnings);
  } finally {
    await task.destroy();
  }
}

export async function previewDocument(file: File): Promise<Preview> {
  if (!file.size || file.size > maxSize) throw new Error(t("原件为空或超过 20 MB"));
  if (!isPreviewDocument(file.name)) throw new Error(t("请转换为 DOCX、XLSX 或 PDF"));
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (/\.pdf$/i.test(file.name)) return pdf(bytes);
  const archive = officeArchive(bytes);
  return /\.docx$/i.test(file.name) ? word(archive) : workbook(archive);
}
