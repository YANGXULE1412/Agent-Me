import { escapeHtml, t, tHtml } from "../i18n";

export function splitDiffTokens(raw: string): string[] {
  const s = String(raw || "").trim();
  if (!s) return [];
  return s.match(/[\u4e00-\u9fff]|[A-Za-z0-9_.-]+|\s+|[^\sA-Za-z0-9_\u4e00-\u9fff]+/g) ?? [];
}

export function renderMonitorDiffHtml(prevRaw: string, nextRaw: string): string {
  const a = splitDiffTokens(prevRaw);
  const b = splitDiffTokens(nextRaw);
  if (a.length === 0) {
    return `<div class="dash-diff-col"><div class="dash-diff-col-title">${tHtml("当前基线快照")}</div><div class="dash-diff-body">${escapeHtml(nextRaw || t("暂无内容"))}</div></div>`;
  }
  const n = a.length;
  const m = b.length;
  if (n * m > 35_000) {
    return `
      <div class="dash-diff-grid">
        <div class="dash-diff-col">
          <div class="dash-diff-col-title">${tHtml("上次快照")}</div>
          <div class="dash-diff-body">${escapeHtml(prevRaw)}</div>
        </div>
        <div class="dash-diff-col">
          <div class="dash-diff-col-title">${tHtml("最新快照")}</div>
          <div class="dash-diff-body">${escapeHtml(nextRaw)}</div>
        </div>
      </div>
    `;
  }
  const dp: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    const row = dp[i];
    const nextRow = dp[i + 1];
    for (let j = m - 1; j >= 0; j--) {
      row[j] = a[i] === b[j] ? nextRow[j + 1] + 1 : Math.max(nextRow[j], row[j + 1]);
    }
  }
  let leftHtml = "";
  let rightHtml = "";
  let delBuf = "";
  let insBuf = "";
  const flushDel = () => {
    if (delBuf) {
      leftHtml += `<del class="dash-diff-del">${escapeHtml(delBuf)}</del>`;
      delBuf = "";
    }
  };
  const flushIns = () => {
    if (insBuf) {
      rightHtml += `<mark class="dash-diff-ins">${escapeHtml(insBuf)}</mark>`;
      insBuf = "";
    }
  };
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (a[i] === b[j]) {
      flushDel();
      flushIns();
      const esc = escapeHtml(a[i]);
      leftHtml += esc;
      rightHtml += esc;
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      delBuf += a[i++];
    } else {
      insBuf += b[j++];
    }
  }
  while (i < n) delBuf += a[i++];
  while (j < m) insBuf += b[j++];
  flushDel();
  flushIns();
  return `
    <div class="dash-diff-grid">
      <div class="dash-diff-col">
        <div class="dash-diff-col-title">${tHtml("上次快照（删除标红）")}</div>
        <div class="dash-diff-body">${leftHtml || escapeHtml(prevRaw)}</div>
      </div>
      <div class="dash-diff-col">
        <div class="dash-diff-col-title">${tHtml("最新快照（新增标绿）")}</div>
        <div class="dash-diff-body">${rightHtml || escapeHtml(nextRaw)}</div>
      </div>
    </div>
  `;
}
