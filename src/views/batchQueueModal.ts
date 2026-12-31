import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type { ManagerSnapshot } from "../types";

export type BatchQueueInputFormat = "auto" | "multiline" | "csv";
export type BatchQueueItemStatus = "pending" | "running" | "succeeded" | "failed";

export interface BatchQueueItemView {
  id: string;
  index: number;
  label?: string | null;
  prompt: string;
  status: BatchQueueItemStatus;
  attempts: number;
  assignedSlot?: string | null;
  result?: string | null;
  error?: string | null;
}

export interface BatchQueueLaunchOptions {
  rawInput: string;
  format: BatchQueueInputFormat;
  targetRemarkTag: string | null;
  concurrency: number;
  autoFailover: boolean;
  maxRetries: number;
  escapeCsvFormulas: boolean;
}

export interface BatchQueueModalState {
  inputDraft: string;
  inputFormat: BatchQueueInputFormat;
  targetRemarkTag: string | null;
  concurrency: number;
  autoFailover: boolean;
  maxRetries: number;
  escapeCsvFormulas: boolean;
  running: boolean;
  items: BatchQueueItemView[];
  error: string | null;
  notice: string | null;
}

export interface BatchQueueModalCallbacks {
  onStartQueue: (options: BatchQueueLaunchOptions) => Promise<void>;
  onStopQueue?: () => Promise<void>;
  onRetryFailed?: () => Promise<void>;
  onClearItems?: () => void;
  onExportCsv: (escapeFormulas: boolean) => Promise<void> | void;
  onExportMarkdown: () => Promise<void> | void;
  onClose: () => void;
  onStateChange: () => void;
}

export function createInitialBatchQueueModalState(): BatchQueueModalState {
  return {
    inputDraft: "",
    inputFormat: "auto",
    targetRemarkTag: null,
    concurrency: 2,
    autoFailover: true,
    maxRetries: 2,
    escapeCsvFormulas: true,
    running: false,
    items: [],
    error: null,
    notice: null,
  };
}

export function collectBatchRemarkTags(snapshot: ManagerSnapshot): string[] {
  const enabledProviders = new Set(
    snapshot.providers.filter((p) => p.enabled).map((p) => p.id)
  );
  const counts = new Map<string, number>();
  for (const acc of snapshot.accounts) {
    if (!enabledProviders.has(acc.providerId) || acc.authState !== "authenticated") continue;
    const tag = (acc.remark ?? "").trim();
    if (!tag) continue;
    counts.set(tag, (counts.get(tag) ?? 0) + 1);
  }
  return Array.from(counts.entries())
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([tag]) => tag);
}

export function computeBatchProgressSummary(items: BatchQueueItemView[]): {
  total: number;
  pending: number;
  running: number;
  succeeded: number;
  failed: number;
} {
  let pending = 0;
  let running = 0;
  let succeeded = 0;
  let failed = 0;
  for (const item of items) {
    switch (item.status) {
      case "pending":
        pending += 1;
        break;
      case "running":
        running += 1;
        break;
      case "succeeded":
        succeeded += 1;
        break;
      case "failed":
        failed += 1;
        break;
    }
  }
  return { total: items.length, pending, running, succeeded, failed };
}

function itemStatusMeta(status: BatchQueueItemStatus): { cls: string; label: string } {
  switch (status) {
    case "pending":
      return { cls: "is-pending", label: t("待执行") };
    case "running":
      return { cls: "is-running", label: t("执行中") };
    case "succeeded":
      return { cls: "is-succeeded", label: t("已完成") };
    case "failed":
      return { cls: "is-failed", label: t("失败") };
  }
}

export function renderBatchQueueModalHtml(
  state: BatchQueueModalState,
  snapshot: ManagerSnapshot,
  overlayClass = "modal-overlay"
): string {
  const tags = collectBatchRemarkTags(snapshot);
  const summary = computeBatchProgressSummary(state.items);
  const pct = summary.total > 0 ? Math.round(((summary.succeeded + summary.failed) / summary.total) * 100) : 0;
  const hasItems = state.items.length > 0;
  const concurrency = Math.max(1, Math.min(5, Math.round(state.concurrency || 2)));

  const tagOptionsHtml = [
    `<option value="">${tHtml("全部已登录健康账号")}</option>`,
    ...tags.map(
      (tag) =>
        `<option value="${escapeHtml(tag)}" ${state.targetRemarkTag === tag ? "selected" : ""}>#${escapeHtml(tag)}</option>`
    ),
  ].join("");

  const rowsHtml = state.items
    .map((item) => {
      const meta = itemStatusMeta(item.status);
      const outcome = item.result || item.error || "";
      return `
        <tr class="batch-row ${meta.cls}" data-batch-item-id="${escapeHtml(item.id)}">
          <td class="batch-col-idx">${item.index + 1}</td>
          <td class="batch-col-label">${escapeHtml(item.label?.trim() || "-")}</td>
          <td class="batch-col-prompt" title="${escapeHtml(item.prompt)}">${escapeHtml(item.prompt)}</td>
          <td class="batch-col-slot">${escapeHtml(item.assignedSlot?.trim() || "-")}</td>
          <td class="batch-col-retries">${item.attempts}</td>
          <td class="batch-col-status"><span class="batch-status-pill ${meta.cls}">${escapeHtml(meta.label)}</span></td>
          <td class="batch-col-result" title="${escapeHtml(outcome)}">${escapeHtml(outcome || "-")}</td>
        </tr>
      `;
    })
    .join("");

  return `
    <div class="${escapeHtml(overlayClass)}" role="dialog" aria-modal="true" aria-label="${tHtml("批量任务队列")}">
      <div class="modal-card batch-queue-modal">
        <div class="modal-header">
          <h3>${tHtml("批量任务队列与配额调度")}</h3>
          <button id="batch-close-icon-btn" class="mini-btn" type="button" aria-label="${tHtml("关闭")}">${tHtml("关闭")}</button>
        </div>

        <div class="batch-config-grid">
          <label class="batch-field">
            <span>${tHtml("输入格式")}</span>
            <select id="batch-format-select" ${state.running ? "disabled" : ""}>
              <option value="auto" ${state.inputFormat === "auto" ? "selected" : ""}>${tHtml("自动识别")}</option>
              <option value="multiline" ${state.inputFormat === "multiline" ? "selected" : ""}>${tHtml("多行文本（每行一条）")}</option>
              <option value="csv" ${state.inputFormat === "csv" ? "selected" : ""}>${tHtml("CSV（支持表头与引号）")}</option>
            </select>
          </label>

          <label class="batch-field">
            <span>${tHtml("目标分组 (#tag)")}</span>
            <select id="batch-tag-select" ${state.running ? "disabled" : ""}>
              ${tagOptionsHtml}
            </select>
          </label>

          <label class="batch-field">
            <span>${tHtml("并发数 (1-5)")}</span>
            <select id="batch-concurrency-select" ${state.running ? "disabled" : ""}>
              ${[1, 2, 3, 4, 5]
                .map((n) => `<option value="${n}" ${concurrency === n ? "selected" : ""}>${n}</option>`)
                .join("")}
            </select>
          </label>

          <label class="batch-field batch-checkbox-field">
            <input id="batch-failover-checkbox" type="checkbox" ${state.autoFailover ? "checked" : ""} ${state.running ? "disabled" : ""} />
            <span>${tHtml("配额耗尽/超时自动切换槽位")}</span>
          </label>
        </div>

        <div class="batch-input-section">
          <label class="batch-field-label" for="batch-raw-input">${tHtml("粘贴多行任务或 CSV 内容")}</label>
          <textarea
            id="batch-raw-input"
            class="batch-raw-textarea"
            rows="5"
            placeholder="${tHtml("示例：每行输入一条问题，或粘贴 label,prompt 格式的 CSV…")}"
            ${state.running ? "disabled" : ""}
          >${escapeHtml(state.inputDraft)}</textarea>
        </div>

        <div class="batch-progress-bar-wrap">
          <div class="batch-progress-meta">
            <span>${tHtml("进度：{0}/{1}（{2}%）", summary.succeeded + summary.failed, summary.total, pct)}</span>
            <span>${tHtml("执行中 {0} · 成功 {1} · 失败 {2}", summary.running, summary.succeeded, summary.failed)}</span>
          </div>
          <div class="batch-progress-track" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}">
            <div class="batch-progress-fill" style="width:${pct}%;"></div>
          </div>
        </div>

        <div class="batch-table-wrap">
          ${
            hasItems
              ? `
                <table class="batch-table">
                  <thead>
                    <tr>
                      <th>#</th>
                      <th>${tHtml("标签")}</th>
                      <th>${tHtml("任务")}</th>
                      <th>${tHtml("槽位")}</th>
                      <th>${tHtml("重试")}</th>
                      <th>${tHtml("状态")}</th>
                      <th>${tHtml("结果 / 错误")}</th>
                    </tr>
                  </thead>
                  <tbody>${rowsHtml}</tbody>
                </table>
              `
              : `<div class="modal-hint">${tHtml("尚未导入任务。粘贴内容后点击“开始执行”。")}</div>`
          }
        </div>

        ${state.notice ? `<div class="modal-hint ok-hint">${escapeHtml(tBackend(state.notice))}</div>` : ""}
        ${state.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}

        <div class="modal-footer batch-footer">
          <div class="batch-export-group">
            <label class="batch-csv-guard">
              <input id="batch-csv-guard-checkbox" type="checkbox" ${state.escapeCsvFormulas ? "checked" : ""} />
              <span>${tHtml("CSV 防公式注入")}</span>
            </label>
            <button id="batch-export-csv-btn" class="mini-btn" type="button" ${hasItems ? "" : "disabled"}>${tHtml("导出 CSV")}</button>
            <button id="batch-export-md-btn" class="mini-btn" type="button" ${hasItems ? "" : "disabled"}>${tHtml("导出 Markdown")}</button>
          </div>
          <div class="batch-action-group">
            ${summary.failed > 0 && !state.running ? `<button id="batch-retry-failed-btn" class="mini-btn" type="button">${tHtml("重试失败项")}</button>` : ""}
            ${hasItems && !state.running ? `<button id="batch-clear-btn" class="mini-btn" type="button">${tHtml("清空")}</button>` : ""}
            ${
              state.running
                ? `<button id="batch-stop-btn" class="btn danger" type="button">${tHtml("停止队列")}</button>`
                : `<button id="batch-start-btn" class="btn primary" type="button">${tHtml("开始执行")}</button>`
            }
          </div>
        </div>
      </div>
    </div>
  `;
}

export function bindBatchQueueModalEvents(
  container: HTMLElement,
  state: BatchQueueModalState,
  callbacks: BatchQueueModalCallbacks
): void {
  container.querySelector<HTMLTextAreaElement>("#batch-raw-input")?.addEventListener("input", (ev) => {
    state.inputDraft = (ev.currentTarget as HTMLTextAreaElement).value;
  });

  container.querySelector<HTMLSelectElement>("#batch-format-select")?.addEventListener("change", (ev) => {
    const val = (ev.currentTarget as HTMLSelectElement).value;
    if (val === "auto" || val === "multiline" || val === "csv") {
      state.inputFormat = val;
    }
  });

  container.querySelector<HTMLSelectElement>("#batch-tag-select")?.addEventListener("change", (ev) => {
    const val = (ev.currentTarget as HTMLSelectElement).value.trim();
    state.targetRemarkTag = val || null;
  });

  container.querySelector<HTMLSelectElement>("#batch-concurrency-select")?.addEventListener("change", (ev) => {
    const num = Number((ev.currentTarget as HTMLSelectElement).value);
    state.concurrency = Math.max(1, Math.min(5, Number.isFinite(num) ? Math.round(num) : 2));
  });

  container.querySelector<HTMLInputElement>("#batch-failover-checkbox")?.addEventListener("change", (ev) => {
    state.autoFailover = Boolean((ev.currentTarget as HTMLInputElement).checked);
  });

  container.querySelector<HTMLInputElement>("#batch-csv-guard-checkbox")?.addEventListener("change", (ev) => {
    state.escapeCsvFormulas = Boolean((ev.currentTarget as HTMLInputElement).checked);
  });

  container.querySelector("#batch-start-btn")?.addEventListener("click", () => {
    if (!state.inputDraft.trim()) {
      state.error = t("请先粘贴多行任务或 CSV 内容");
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    void callbacks.onStartQueue({
      rawInput: state.inputDraft,
      format: state.inputFormat,
      targetRemarkTag: state.targetRemarkTag,
      concurrency: Math.max(1, Math.min(5, Math.round(state.concurrency || 2))),
      autoFailover: state.autoFailover,
      maxRetries: state.maxRetries,
      escapeCsvFormulas: state.escapeCsvFormulas,
    });
  });

  container.querySelector("#batch-stop-btn")?.addEventListener("click", () => {
    void callbacks.onStopQueue?.();
  });

  container.querySelector("#batch-retry-failed-btn")?.addEventListener("click", () => {
    void callbacks.onRetryFailed?.();
  });

  container.querySelector("#batch-clear-btn")?.addEventListener("click", () => {
    state.items = [];
    state.error = null;
    state.notice = null;
    callbacks.onClearItems?.();
    callbacks.onStateChange();
  });

  container.querySelector("#batch-export-csv-btn")?.addEventListener("click", () => {
    void callbacks.onExportCsv(state.escapeCsvFormulas);
  });

  container.querySelector("#batch-export-md-btn")?.addEventListener("click", () => {
    void callbacks.onExportMarkdown();
  });

  container.querySelector("#batch-close-icon-btn")?.addEventListener("click", () => {
    callbacks.onClose();
  });
}
