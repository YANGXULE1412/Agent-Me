import { invoke } from "@tauri-apps/api/core";
import { escapeHtml, t, tHtml } from "../i18n";
import type { CachedMediaPayload } from "../types";

export const mediaObjectUrlCache = new Map<string, string>();
const mediaLoadingPromises = new Map<string, Promise<CachedMediaPayload>>();
export const mediaImageDimensions = new Map<string, { width: number; height: number }>();
export const pdfPreviewPagesCache = new Map<string, { pageCount: number; pages: string[] }>();
const pdfPreviewLoadingPromises = new Map<string, Promise<{ pageCount: number; pages: string[] }>>();
let pdfWorkerConfigured = false;

let activeMediaPreviewKeyProvider: () => string = () => "";

export function setActiveMediaPreviewKeyProvider(provider: () => string): void {
  activeMediaPreviewKeyProvider = provider;
}

export function isSafeExternalHttpUrl(raw: string): boolean {
  return /^https?:\/\//i.test(raw.trim());
}

export function base64ToUint8Array(dataBase64: string): Uint8Array<ArrayBuffer> {
  const binStr = atob(dataBase64);
  const bytes = new Uint8Array(binStr.length);
  for (let i = 0; i < binStr.length; i += 1) {
    bytes[i] = binStr.charCodeAt(i);
  }
  return bytes;
}

export async function renderPdfPagesFromBytes(
  cacheKey: string,
  bytes: Uint8Array
): Promise<{ pageCount: number; pages: string[] }> {
  const cached = pdfPreviewPagesCache.get(cacheKey);
  if (cached) {
    setPdfPreviewCached(cacheKey, cached);
    return cached;
  }
  const inflight = pdfPreviewLoadingPromises.get(cacheKey);
  if (inflight) return inflight;

  const taskPromise = (async () => {
    const [pdfjs, workerMod] = await Promise.all([
      import("pdfjs-dist/build/pdf.min.mjs"),
      import("pdfjs-dist/build/pdf.worker.min.mjs?url"),
    ]);
    if (!pdfWorkerConfigured) {
      pdfjs.GlobalWorkerOptions.workerSrc = workerMod.default;
      pdfWorkerConfigured = true;
    }
    const loadingTask = pdfjs.getDocument({ data: bytes });
    const pages: string[] = [];
    try {
      const pdf = await loadingTask.promise;
      const pageCount = pdf.numPages;
      const limit = Math.min(pageCount, 30);
      for (let pageNum = 1; pageNum <= limit; pageNum += 1) {
        const page = await pdf.getPage(pageNum);
        try {
          const baseVp = page.getViewport({ scale: 1 });
          const scale = Math.min(2.2, Math.max(1.5, 1100 / Math.max(baseVp.width, 1)));
          const viewport = page.getViewport({ scale });
          const canvas = document.createElement("canvas");
          canvas.width = Math.max(1, Math.round(viewport.width));
          canvas.height = Math.max(1, Math.round(viewport.height));
          await page.render({ canvas, viewport }).promise;
          const pageUrl = await new Promise<string>((resolve) => {
            canvas.toBlob(
              (blob) => {
                resolve(blob ? URL.createObjectURL(blob) : canvas.toDataURL("image/png"));
              },
              "image/png"
            );
          });
          pages.push(pageUrl);
        } finally {
          page.cleanup();
        }
      }
      const result = { pageCount, pages };
      setPdfPreviewCached(cacheKey, result);
      return result;
    } catch (err) {
      for (const p of pages) {
        if (p.startsWith("blob:")) URL.revokeObjectURL(p);
      }
      throw err;
    } finally {
      await loadingTask.destroy().catch(() => {});
    }
  })().finally(() => {
    pdfPreviewLoadingPromises.delete(cacheKey);
  });

  pdfPreviewLoadingPromises.set(cacheKey, taskPromise);
  return taskPromise;
}

export async function renderPdfPagesFromBase64(
  cacheKey: string,
  dataBase64: string
): Promise<{ pageCount: number; pages: string[] }> {
  const cached = pdfPreviewPagesCache.get(cacheKey);
  if (cached) return cached;
  return renderPdfPagesFromBytes(cacheKey, base64ToUint8Array(dataBase64));
}

export async function renderPdfPagesFromUrl(
  url: string
): Promise<{ pageCount: number; pages: string[] }> {
  const cached = pdfPreviewPagesCache.get(url);
  if (cached) return cached;
  if (url.startsWith("data:")) {
    const commaIdx = url.indexOf(",");
    if (commaIdx > 0 && url.slice(0, commaIdx).includes(";base64")) {
      return renderPdfPagesFromBase64(url, url.slice(commaIdx + 1));
    }
  }
  const resp = await fetch(url);
  const buf = await resp.arrayBuffer();
  return renderPdfPagesFromBytes(url, new Uint8Array(buf));
}

export function computeMediaImgDisplaySize(
  naturalWidth: number,
  naturalHeight: number
): { width: number; height: number } {
  if (!naturalWidth || !naturalHeight || naturalWidth <= 0 || naturalHeight <= 0) {
    return { width: 260, height: 180 };
  }
  const scale = Math.min(260 / naturalWidth, 220 / naturalHeight, 1);
  return {
    width: Math.max(1, Math.round(naturalWidth * scale)),
    height: Math.max(1, Math.round(naturalHeight * scale)),
  };
}

export function fetchCachedMediaPayload(cacheFile: string): Promise<CachedMediaPayload> {
  const existing = mediaLoadingPromises.get(cacheFile);
  if (existing) return existing;
  const p = invoke<CachedMediaPayload>("load_cached_media", { cacheFile }).finally(() => {
    mediaLoadingPromises.delete(cacheFile);
  });
  mediaLoadingPromises.set(cacheFile, p);
  return p;
}

export function setMediaObjectUrlCached(cacheFile: string, blobUrl: string): void {
  if (mediaObjectUrlCache.has(cacheFile)) {
    mediaObjectUrlCache.delete(cacheFile);
  }
  mediaObjectUrlCache.set(cacheFile, blobUrl);
  if (mediaObjectUrlCache.size <= 60) return;

  const activeCacheFiles = new Set<string>();
  document.querySelectorAll<HTMLElement>("[data-cache-file]").forEach((el) => {
    const cf = el.dataset.cacheFile;
    if (cf) activeCacheFiles.add(cf);
  });
  const activeKey = activeMediaPreviewKeyProvider();
  if (activeKey) {
    activeCacheFiles.add(activeKey);
  }
  for (const [k, url] of mediaObjectUrlCache) {
    if (mediaObjectUrlCache.size <= 60) break;
    if (k === cacheFile || activeCacheFiles.has(k)) continue;
    mediaObjectUrlCache.delete(k);
    URL.revokeObjectURL(url);
  }
}

export function setPdfPreviewCached(
  cacheKey: string,
  value: { pageCount: number; pages: string[] }
): void {
  if (pdfPreviewPagesCache.has(cacheKey)) {
    pdfPreviewPagesCache.delete(cacheKey);
  }
  pdfPreviewPagesCache.set(cacheKey, value);
  if (pdfPreviewPagesCache.size <= 12) return;

  const activeKey = activeMediaPreviewKeyProvider();
  for (const [k, entry] of pdfPreviewPagesCache) {
    if (pdfPreviewPagesCache.size <= 12) break;
    if (k === cacheKey || k === activeKey) continue;
    pdfPreviewPagesCache.delete(k);
    for (const pageUrl of entry.pages) {
      if (pageUrl.startsWith("blob:")) {
        URL.revokeObjectURL(pageUrl);
      }
    }
  }
}

export async function getOrCreateMediaBlobUrl(
  cacheFile: string,
  loadedPayload?: CachedMediaPayload
): Promise<string> {
  const cached = mediaObjectUrlCache.get(cacheFile);
  if (cached) {
    setMediaObjectUrlCached(cacheFile, cached);
    return cached;
  }
  const payload = loadedPayload ?? await fetchCachedMediaPayload(cacheFile);
  // Concurrent elements await the same payload. Only the first should allocate a Blob.
  const shared = mediaObjectUrlCache.get(cacheFile);
  if (shared) return shared;
  const binStr = atob(payload.dataBase64);
  const bytes = new Uint8Array(binStr.length);
  for (let i = 0; i < binStr.length; i += 1) {
    bytes[i] = binStr.charCodeAt(i);
  }
  const blob = new Blob([bytes], { type: payload.mimeType || "application/octet-stream" });
  const blobUrl = URL.createObjectURL(blob);
  setMediaObjectUrlCached(cacheFile, blobUrl);
  return blobUrl;
}

export function hydrateCachedMediaElements(): void {
  document.querySelectorAll<HTMLElement>("[data-cache-file]").forEach((el) => {
    const cacheFile = el.dataset.cacheFile;
    if (!cacheFile) return;
    if (
      (el instanceof HTMLImageElement ||
        el instanceof HTMLVideoElement ||
        el instanceof HTMLAudioElement) &&
      !el.getAttribute("src")
    ) {
      const readyUrl = mediaObjectUrlCache.get(cacheFile);
      if (readyUrl) {
        el.src = readyUrl;
        return;
      }
      if (el.dataset.cacheLoading === "1") return;
      el.dataset.cacheLoading = "1";
      void getOrCreateMediaBlobUrl(cacheFile)
        .then((blobUrl) => {
          if (el.isConnected) {
            el.src = blobUrl;
          }
        })
        .catch((err) => {
          console.warn("[media-cache] hydrate failed:", cacheFile, err);
        })
        .finally(() => {
          if (el.isConnected) {
            delete el.dataset.cacheLoading;
          }
        });
    }
  });
}

export function formatFileBytes(bytes?: number | null): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function mediaFileExtBadge(item: { name?: string | null; url: string; mimeType?: string | null; kind: string }): string {
  const raw = (item.name || item.url.split("?")[0] || "").trim();
  const dot = raw.lastIndexOf(".");
  if (dot >= 0 && dot < raw.length - 1 && raw.length - dot <= 10) {
    return raw.slice(dot + 1).toUpperCase();
  }
  const mime = (item.mimeType || "").toLowerCase();
  if (mime.includes("pdf")) return "PDF";
  if (mime.includes("json")) return "JSON";
  if (mime.includes("markdown")) return "MD";
  if (mime.includes("csv")) return "CSV";
  if (mime.startsWith("text/")) return "TXT";
  return item.kind === "document" ? "DOC" : "FILE";
}

export function isMediaPreviewableDoc(item: {
  localPath?: string | null;
  textPreview?: string | null;
  mimeType?: string | null;
  name?: string | null;
  url: string;
}): boolean {
  if (item.textPreview) return true;
  if (/\.(docx|xlsx)$/i.test(item.name ?? "")) return Boolean(item.localPath);
  const mime = (item.mimeType || "").toLowerCase();
  if (
    mime.startsWith("text/") ||
    mime.includes("pdf") ||
    mime.includes("json") ||
    mime.includes("xml") ||
    mime.includes("yaml") ||
    mime.includes("csv")
  ) {
    return true;
  }
  const readable = /\.(txt|md|markdown|pdf|csv|tsv|json|xml|ya?ml|log|html?|py|rs|tsx?|jsx?|css|sql|sh|toml|ini|conf)$/i;
  return readable.test(item.name?.trim() ?? "") || readable.test(item.url.split(/[?#]/)[0]);
}

export function renderMessageMediaHtml(
  mediaItems: Array<{
    kind: string;
    url: string;
    mimeType?: string | null;
    name?: string | null;
    localPath?: string | null;
    textPreview?: string | null;
    sizeBytes?: number | null;
  }>,
  mobile = false
): string {
  if (!mediaItems || mediaItems.length === 0) return "";
  const cards = mediaItems
    .map((m) => {
      const displayName = m.name?.trim() || t("附件");
      const safeName = escapeHtml(displayName);
      const safeUrl = escapeHtml(m.url);
      const safeCache = m.localPath ? escapeHtml(m.localPath) : "";
      const safeMime = m.mimeType ? escapeHtml(m.mimeType) : "";
      const safePreview = m.textPreview ? escapeHtml(m.textPreview) : "";
      const sizeStr = formatFileBytes(m.sizeBytes);
      const readyBlob = m.localPath ? mediaObjectUrlCache.get(m.localPath) ?? "" : "";
      const imgSrc = readyBlob || m.url;
      const dimKey = m.localPath || m.url;
      const cachedDim = dimKey ? mediaImageDimensions.get(dimKey) : undefined;
      const dimAttrs = cachedDim
        ? ` width="${cachedDim.width}" height="${cachedDim.height}" style="width:${cachedDim.width}px;height:${cachedDim.height}px"`
        : "";

      if (m.kind === "image") {
        const imgTag = m.localPath
          ? `<img class="group-media-img" ${imgSrc ? `src="${escapeHtml(imgSrc)}"` : ""} data-cache-file="${safeCache}" data-dim-key="${escapeHtml(dimKey)}"${dimAttrs} alt="${escapeHtml(m.name || t("生成图片"))}" />`
          : `<img class="group-media-img" src="${safeUrl}" data-dim-key="${escapeHtml(dimKey)}"${dimAttrs} alt="${escapeHtml(m.name || t("生成图片"))}" />`;
        return `
          <div class="group-media-thumb-wrap">
            <button
              class="group-media-img-btn"
              type="button"
              data-media-preview-btn="1"
              data-media-kind="image"
              data-media-url="${safeUrl}"
              data-media-cache="${safeCache}"
              data-media-mime="${safeMime}"
              data-media-name="${safeName}"
              title="${escapeHtml(m.name || t("点击查看大图"))}"
            >${imgTag}</button>
            ${
              m.localPath
                ? `<div class="group-media-doc-ops"><button class="mini-link-btn" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}" data-media-kind="image" type="button">${tHtml(mobile ? "保存到相册" : "保存")}</button></div>`
                : ""
            }
          </div>
        `;
      }

      if (m.kind === "video") {
        const srcAttr = m.localPath
          ? `${readyBlob ? `src="${escapeHtml(readyBlob)}" ` : ""}data-cache-file="${safeCache}"`
          : `src="${safeUrl}"`;
        return `
          <div class="group-media-video-wrap">
            <video class="group-media-video" ${srcAttr} controls playsinline preload="metadata"></video>
            <div class="group-media-doc-ops">
              ${m.localPath && mobile ? `<button class="mini-btn" type="button" data-media-preview-btn="1" data-media-kind="video" data-media-cache="${safeCache}" data-media-mime="${safeMime}" data-media-name="${safeName}">${tHtml("预览")}</button>` : ""}
              ${m.localPath ? `<button class="mini-btn" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}" data-media-kind="video" type="button">${tHtml(mobile ? "保存到相册" : "保存到下载")}</button>` : ""}
              ${!m.localPath && isSafeExternalHttpUrl(m.url) ? `<a class="mini-btn" href="${safeUrl}" target="_blank" rel="noopener noreferrer">${tHtml("打开链接")}</a>` : ""}
            </div>
          </div>
        `;
      }

      if (m.kind === "audio") {
        const srcAttr = m.localPath
          ? `${readyBlob ? `src="${escapeHtml(readyBlob)}" ` : ""}data-cache-file="${safeCache}"`
          : `src="${safeUrl}"`;
        return `
          <div class="group-media-audio-wrap">
            <audio class="group-media-audio" ${srcAttr} controls preload="metadata"></audio>
            ${m.localPath && !mobile ? `<button class="mini-btn" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}" type="button">${tHtml("保存")}</button>` : ""}
          </div>
        `;
      }

      const extBadge = mediaFileExtBadge(m);
      const canPreview = isMediaPreviewableDoc(m);
      const snippet = m.textPreview
        ? m.textPreview.trim().slice(0, 140)
        : "";
      const previewUrl = m.localPath && m.url.startsWith("data:") ? "" : safeUrl;
      return `
        <div class="group-media-doc-card">
          <div class="group-media-doc-head">
            <span class="group-media-ext-badge">${escapeHtml(extBadge)}</span>
            <div class="group-media-doc-meta">
              <span class="group-media-doc-name" title="${safeName}">${safeName}</span>
              ${sizeStr ? `<span class="group-media-doc-size">${escapeHtml(sizeStr)}</span>` : ""}
            </div>
          </div>
          ${snippet ? `<div class="group-media-doc-snippet">${escapeHtml(snippet)}</div>` : ""}
          <div class="group-media-doc-ops">
            ${
              canPreview
                ? `<button class="mini-btn primary-text" type="button" data-media-preview-btn="1" data-media-kind="${escapeHtml(m.kind === "document" ? "document" : "file")}" data-media-url="${previewUrl}" data-media-cache="${safeCache}" data-media-mime="${safeMime}" data-media-name="${safeName}" data-media-preview-text="${safePreview}" data-media-size="${m.sizeBytes ?? ""}">${tHtml("预览")}</button>`
                : ""
            }
            ${
              m.localPath && !mobile
                ? `<button class="mini-btn" type="button" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}">${tHtml("保存")}</button>`
                : ""
            }
            ${
              !m.localPath && isSafeExternalHttpUrl(m.url)
                ? `<a class="mini-btn" href="${safeUrl}" target="_blank" rel="noopener noreferrer">${tHtml("打开")}</a>`
                : ""
            }
          </div>
        </div>
      `;
    })
    .join("");
  return `<div class="group-msg-media">${cards}</div>`;
}
