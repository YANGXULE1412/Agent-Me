import { invoke } from "@tauri-apps/api/core";
import { escapeHtml, t, tBackend } from "../i18n";
import type { AccountKey, ManagerSnapshot } from "../types";

type Review = {
  id: string;
  account: AccountKey;
  step: { action: string; target: string; text: string };
  fromWeb: boolean;
  before: string;
  remaining: number;
};
type LocalStatus = {
  mcp: {
    command: string;
    args: string[];
    clients: { id: string; account: AccountKey; remaining: number }[];
  } | null;
  desktop: {
    enabled: boolean;
    count: number;
    active: AccountKey | null;
    pending: Review | null;
    last: [AccountKey, string] | null;
  };
};

const html = (text: string, ...args: (string | number)[]) => escapeHtml(t(text, ...args));
let status: LocalStatus | undefined;
let refresh: (() => void) | undefined;
let sequence = 0;
let busy = false;
let error = "";
let pairing = "";
let choice = "";
let confirmation = "";
let timer: number | undefined;
let waitingForReview = false;

function accountLabel(state: ManagerSnapshot, key: AccountKey): string {
  const record = state.accounts.find(a => a.providerId === key.providerId && a.uuid === key.uuid.split("#")[0]);
  return escapeHtml(`${key.providerId} · ${record?.alias || key.uuid.slice(0, 8)} · ${key.uuid.slice(0, 6)}`);
}

function eligible(state: ManagerSnapshot) {
  return state.accounts.filter(a => a.authState === "authenticated"
    && ["hark", "xiaodou"].includes(a.providerId)
    && !state.pendingCleanup?.some(key => key.uuid === a.uuid)
    && !state.conflicts?.some(item => item.uuid === a.uuid)
    && (!a.cookieExpiresAtMs || a.cookieExpiresAtMs > Date.now()));
}

function grantIdentity(account: ManagerSnapshot["accounts"][number]) {
  return {
    key: { providerId: account.providerId, uuid: account.uuid },
    created: account.createdAtMs,
    authenticated: account.authUpdatedAtMs ?? 0,
  };
}

let selectedIdentity = "";

function renderReview(state: ManagerSnapshot, pending: Review): string {
  const { step, id } = pending;
  const names: Record<string, string> = {
    append: t("追加草稿"), replace: t("覆盖草稿"), clear: t("清空草稿"), focus: t("切换应用"),
    minimize: state.platform === "macos" ? t("隐藏应用") : t("最小化窗口"),
    restore: state.platform === "macos" ? t("取消隐藏") : t("恢复窗口"),
  };
  const challenge = id.slice(-4).toUpperCase();
  return `<div class="local-review" role="group" aria-labelledby="local-review-title">
    <strong id="local-review-title">${html("等待本人确认 · 剩余 {0} 秒", pending.remaining)}</strong>
    <div>${accountLabel(state, pending.account)}</div>
    <div>${escapeHtml(names[step.action] || step.action)} · <bdi>${escapeHtml(step.target)}</bdi></div>
    ${pending.fromWeb ? `<div class="modal-hint">${html("来自网页聊天，需逐步核对。")}</div>` : ""}
    ${pending.before ? `<div>${html("原内容")}</div><pre>${escapeHtml(pending.before)}</pre>` : ""}
    ${step.text ? `<div>${html("本次写入")}</div><pre>${escapeHtml(step.text)}</pre>` : ""}
    <label for="local-confirm">${html("核对本次操作后输入 {0}", challenge)}</label>
    <div class="local-actions">
      <input id="local-confirm" type="text" maxlength="4" autocomplete="off" spellcheck="false" class="modal-input" value="${escapeHtml(confirmation)}" />
      <button type="button" class="btn mini-test-btn" data-local="deny" data-id="${escapeHtml(id)}">${html("拒绝")}</button>
      <button type="button" class="btn mini-test-btn" data-local="approve" data-id="${escapeHtml(id)}"
        ${busy || confirmation.toUpperCase() !== challenge ? "disabled" : ""}>${html("仅允许这一步")}</button>
    </div>
  </div>`;
}

export function renderLocalControls(state: ManagerSnapshot, current?: LocalStatus): string {
  if (!["macos", "windows"].includes(state.platform)) return "";
  const dc = current?.desktop;
  const mcp = current?.mcp;
  const disabled = busy || !current ? "disabled" : "";
  const accounts = eligible(state);
  const stopKey = state.platform === "macos" ? "⌘ + ⌥ + ⇧ + F12" : "Ctrl + Alt + Shift + F12";
  const config = mcp && JSON.stringify({ mcpServers: { agentme: { command: mcp.command, args: mcp.args } } }, null, 2);
  return `
    <div class="settings-group-card">
      <label class="setting-row" for="local-desktop">
        <span class="setting-label">${html("整机控制")}</span>
        <input id="local-desktop" type="checkbox" class="setting-checkbox" data-local="desktop" ${dc?.enabled ? "checked" : ""} ${disabled}/>
      </label>
      <div class="modal-hint">${html("开启后，已登录 AI 可在本机单聊和群聊中请求操作，普通任务依次自动执行。网页回复、覆盖或清空草稿需逐步确认。")}</div>
      <div class="modal-hint">${state.platform === "macos"
        ? html("按应用全名切换、隐藏或恢复已运行的应用。")
        : html("按不含 .exe 的程序名切换、最小化或恢复唯一匹配的窗口。")}
        ${html("支持向本机临时草稿追加文字。发送、删除文件、支付、权限变更等操作均拦截。关闭或退出后清空队列和草稿。")}</div>
      ${dc?.enabled ? `
        <div class="local-actions">
          <button type="button" data-local="stop" class="btn mini-test-btn local-stop">${html("紧急停止")}</button>
          <span>${html("托盘或 {0}", stopKey)}</span>
        </div>
        <div role="status">${dc.active ? `${accountLabel(state, dc.active)} · ${html("排队 {0} 项", dc.count - 1)}` : html("空闲")}</div>
        ${dc.pending ? renderReview(state, dc.pending) : ""}
        ${dc.last ? `<div class="modal-hint">${accountLabel(state, dc.last[0])} · ${escapeHtml(tBackend(dc.last[1]))}</div>` : ""}
      ` : ""}
    </div>
    <div class="settings-group-card">
      <label class="setting-row" for="local-mcp">
        <span class="setting-label">${html("本机 MCP")}</span>
        <input id="local-mcp" type="checkbox" class="setting-checkbox" data-local="mcp" ${mcp ? "checked" : ""} ${disabled}/>
      </label>
      <div class="modal-hint">${html("仅供本机外部客户端使用。每个连接只授权一个账号，限本次问答，不提供账号列表、历史、文件或桌面操作。开关即时生效，重启后关闭。")}</div>
      ${mcp ? `
        <div class="modal-hint">${html("将以下 stdio 配置填入可信客户端，每次重新开启后更新配置。调用 agentme_status，2 分钟内输入该连接的编号。")}</div>
        <pre tabindex="0">${escapeHtml(config || "")}</pre>
        <label for="local-code">${html("连接编号")}</label>
        <div class="local-actions">
          <input id="local-code" class="modal-input" type="text" autocomplete="off" spellcheck="false" maxlength="12" value="${escapeHtml(pairing)}" />
          <select id="local-account" class="modal-input" aria-label="${html("授权账号")}">
            <option value="">${html("选择已登录的 Hark 或小豆账号")}</option>
            ${accounts.map(a => `<option value="${escapeHtml(a.uuid)}" ${a.uuid === choice ? "selected" : ""}>${accountLabel(state,a)}</option>`).join("")}
          </select>
          <button type="button" data-local="grant" class="btn mini-test-btn" ${disabled}>${html("授权 15 分钟")}</button>
        </div>
        <div class="modal-hint">${html("会消耗所选账号的额度。Hark 使用主会话，模型可能参考历史内容，建议使用专用账号。小豆请求新会话。断开、撤销或关闭立即失效，已发出的请求无法收回。")}</div>
        ${mcp.clients.map(c => `<div class="local-actions">
          <span>${escapeHtml(c.id)} · ${accountLabel(state,c.account)} · ${html("剩余 {0} 分钟", Math.ceil(c.remaining / 60))}</span>
          <button type="button" class="btn mini-test-btn" data-local="revoke" data-id="${escapeHtml(c.id)}">${html("撤销授权")}</button>
        </div>`).join("")}
      ` : ""}
    </div>
    ${error ? `<div class="modal-hint error-hint" role="alert">${escapeHtml(tBackend(error))}</div>` : ""}`;
}

export function hasLocalReview(): boolean {
  return waitingForReview;
}

export function refreshLocalControls(waiting: boolean): void {
  waitingForReview = waiting;
  refresh?.();
}

export function bindLocalControls(state: ManagerSnapshot): void {
  const root = document.querySelector<HTMLElement>("#local-controls");
  window.clearInterval(timer);
  refresh = undefined;
  if (!root || !["macos", "windows"].includes(state.platform)) {
    pairing = choice = selectedIdentity = confirmation = error = "";
    status = undefined;
    return;
  }
  const draw = () => {
    if (!root.isConnected) return;
    const before = document.activeElement;
    const focus = before instanceof HTMLInputElement && root.contains(before) ? before.id : "";
    const cursor = before instanceof HTMLInputElement ? before.selectionStart : null;
    root.innerHTML = renderLocalControls(state, status);
    if (focus) {
      const field = root.querySelector<HTMLInputElement>(`#${focus}`);
      field?.focus({ preventScroll:true });
      if (cursor !== null) field?.setSelectionRange(cursor, cursor);
    }
  };
  const update = async (request: Record<string, unknown>) => {
    const change = request.kind !== "status";
    if (busy && request.kind !== "stop") return;
    const version = ++sequence;
    if (change) { busy = true; error = ""; draw(); }
    try {
      const next = await invoke<LocalStatus>("local_control", { request });
      if (version !== sequence) return;
      waitingForReview = !!next.desktop.pending;
      const changedReview = next.desktop.pending?.id !== status?.desktop.pending?.id;
      if (changedReview) confirmation = "";
      if (!next.mcp || request.kind === "grant") pairing = choice = selectedIdentity = "";
      if (change || JSON.stringify(next) !== JSON.stringify(status)) {
        status = next;
        draw();
        if (changedReview && next.desktop.pending && root.isConnected) {
          root.querySelector(".local-review")?.scrollIntoView({ block: "nearest" });
        }
      }
    } catch (err) {
      if (version === sequence) {
        error = String(err);
        if (!change) status = undefined;
        draw();
      }
    } finally {
      if (change && version === sequence) {
        busy = false;
        if (root.isConnected) draw(); else refresh?.();
      }
    }
  };
  root.oninput = (event) => {
    if (!event.isTrusted) return;
    const field = event.target as HTMLInputElement;
    if (field.id === "local-code") pairing = field.value;
    if (field.id === "local-account") {
      choice = field.value;
      const account = eligible(state).find(a => a.uuid === choice);
      selectedIdentity = account ? JSON.stringify(grantIdentity(account)) : "";
    }
    if (field.id === "local-confirm") {
      confirmation = field.value;
      const approve = root.querySelector<HTMLButtonElement>('[data-local="approve"]');
      if (approve) approve.disabled = busy || confirmation.toLowerCase() !== approve.dataset.id?.slice(-4);
    }
  };
  root.onclick = (event) => {
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-local]");
    if (!button || !event.isTrusted || !document.hasFocus() || !root.contains(button)) return;
    const { local, id } = button.dataset;
    if (local === "stop") void update({ kind: "stop" });
    if (local === "mcp") void update({ kind: "setMcp", enabled: !status?.mcp });
    if (local === "desktop") void update({ kind: "setDesktop", enabled: !status?.desktop.enabled });
    if (local === "revoke") void update({ kind: "revoke", id });
    if (local === "grant") {
      const account = eligible(state).find(a => a.uuid === choice);
      if (!account || JSON.stringify(grantIdentity(account)) !== selectedIdentity || !/^[A-F0-9]{12}$/i.test(pairing)) {
        choice = selectedIdentity = "";
        error = t("请核对连接编号并选择账号");
        draw();
        return;
      }
      void update({ kind: "grant", id: pairing, account: grantIdentity(account) });
    }
    if (local === "approve" || local === "deny") {
      void update({ kind: "decide", id, approve:local === "approve", confirmation });
    }
  };
  refresh = () => { if (root.isConnected) void update({ kind:"status" }); };
  draw();
  refresh();
  timer = window.setInterval(() => {
    if (document.hidden || document.activeElement?.id === "local-account") return;
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && root.contains(selection.anchorNode)) return;
    if (status?.mcp || status?.desktop.enabled) refresh?.();
  }, 2000);
}
