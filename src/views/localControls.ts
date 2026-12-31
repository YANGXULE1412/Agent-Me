import { invoke } from "@tauri-apps/api/core";
import { escapeHtml, t, tBackend } from "../i18n";
import type { AccountKey, ManagerSnapshot, McpGrantScopes } from "../types";

type Review = {
  id: string;
  account: AccountKey;
  step: { action: string; target: string; text: string };
  fromWeb: boolean;
  before: string;
  remaining: number;
};

type LocalMcpClient = {
  id: string;
  account: AccountKey;
  remaining: number;
  scopes?: McpGrantScopes;
  groupId?: string | null;
  label?: string | null;
};

type LocalStatus = {
  mcp: {
    command: string;
    args: string[];
    stableArgs?: string[];
    clients: LocalMcpClient[];
  } | null;
  desktop: {
    enabled: boolean;
    count: number;
    active: AccountKey | null;
    pending: Review | null;
    last: [AccountKey, string] | null;
  };
};

type EligibleMcpTarget = {
  optionValue: string;
  key: AccountKey;
  label: string;
  created: number;
  authenticated: number;
};

const ELIGIBLE_ACCOUNT_PROVIDERS = new Set(["hark", "xiaodou", "muse", "dot", "cue"]);
const ALLOWED_GRANT_DURATIONS = [15, 60, 480] as const;

const html = (text: string, ...args: (string | number)[]) => escapeHtml(t(text, ...args));
let status: LocalStatus | undefined;
let refresh: (() => void) | undefined;
let sequence = 0;
let busy = false;
let error = "";
let copiedTarget = "";
let copiedTimer: number | undefined;
let pairing = "";
let choice = "";
let selectedGroupId = "";
let grantDurationMins: number = 15;
let grantScopes: McpGrantScopes = {
  allowQuota: false,
  allowNotesRead: false,
  allowNotesWrite: false,
  allowGroupAsk: false,
};
let confirmation = "";
let timer: number | undefined;
let waitingForReview = false;

function resetGrantDraft(): void {
  pairing = "";
  choice = "";
  selectedIdentity = "";
  selectedGroupId = "";
  grantDurationMins = 15;
  grantScopes = {
    allowQuota: false,
    allowNotesRead: false,
    allowNotesWrite: false,
    allowGroupAsk: false,
  };
}

function accountLabel(state: ManagerSnapshot, key: AccountKey): string {
  if (key.providerId === "api" || key.providerId === "cli") {
    const ext = (state.externalAgents ?? []).find((e) => e.id === key.uuid);
    const name = ext?.name || key.uuid.slice(0, 8);
    return escapeHtml(`${key.providerId.toUpperCase()} · ${name} · ${key.uuid.slice(0, 6)}`);
  }
  const record = state.accounts.find(
    (a) => a.providerId === key.providerId && a.uuid === key.uuid.split("#")[0]
  );
  return escapeHtml(`${key.providerId} · ${record?.alias || key.uuid.slice(0, 8)} · ${key.uuid.slice(0, 6)}`);
}

function eligibleTargets(state: ManagerSnapshot): EligibleMcpTarget[] {
  const out: EligibleMcpTarget[] = [];
  for (const a of state.accounts) {
    if (
      a.authState !== "authenticated" ||
      !ELIGIBLE_ACCOUNT_PROVIDERS.has(a.providerId) ||
      state.pendingCleanup?.some((key) => key.uuid === a.uuid) ||
      state.conflicts?.some((item) => item.uuid === a.uuid) ||
      (a.cookieExpiresAtMs && a.cookieExpiresAtMs <= Date.now())
    ) {
      continue;
    }
    const optionValue =
      a.providerId === "hark" || a.providerId === "xiaodou"
        ? a.uuid
        : `${a.providerId}:${a.uuid}`;
    out.push({
      optionValue,
      key: { providerId: a.providerId, uuid: a.uuid },
      label: `${a.providerId} · ${a.alias || a.uuid.slice(0, 8)} · ${a.uuid.slice(0, 6)}`,
      created: a.createdAtMs,
      authenticated: a.authUpdatedAtMs ?? 0,
    });
  }
  for (const ext of state.externalAgents ?? []) {
    const pid = ext.kind === "openai_api" ? "api" : "cli";
    const valid =
      ext.kind === "openai_api"
        ? Boolean(ext.baseUrl?.trim() && ext.model?.trim())
        : Boolean(ext.command?.trim());
    if (!valid) continue;
    out.push({
      optionValue: `${pid}:${ext.id}`,
      key: { providerId: pid, uuid: ext.id },
      label: `${pid.toUpperCase()} · ${ext.name || ext.id.slice(0, 8)} · ${ext.id.slice(0, 6)}`,
      created: ext.createdAtMs ?? 0,
      authenticated: ext.createdAtMs ?? 0,
    });
  }
  return out;
}

function grantIdentity(target: EligibleMcpTarget) {
  return {
    key: { providerId: target.key.providerId, uuid: target.key.uuid },
    created: target.created,
    authenticated: target.authenticated,
  };
}

let selectedIdentity = "";

export type McpClientSnippetKind = "cursor" | "claude" | "codex" | "antigravity" | "raw";

export function buildMcpClientConfigSnippet(
  mcp: NonNullable<LocalStatus["mcp"]>,
  kind: McpClientSnippetKind
): string {
  const effectiveArgs =
    Array.isArray(mcp.stableArgs) && mcp.stableArgs.length > 0 ? mcp.stableArgs : mcp.args;
  if (kind === "codex") {
    const escapedCmd = JSON.stringify(mcp.command);
    const escapedArgs = effectiveArgs.map((a) => JSON.stringify(a)).join(", ");
    return `[mcp_servers.agentme]\ncommand = ${escapedCmd}\nargs = [${escapedArgs}]`;
  }
  if (kind === "claude") {
    return JSON.stringify(
      {
        mcpServers: {
          agentme: {
            type: "stdio",
            command: mcp.command,
            args: effectiveArgs,
          },
        },
      },
      null,
      2
    );
  }
  if (kind === "raw") {
    return JSON.stringify(
      {
        mcpServers: {
          agentme: {
            command: mcp.command,
            args: mcp.args,
          },
        },
      },
      null,
      2
    );
  }
  // cursor & antigravity both accept standard { mcpServers: { agentme: { command, args } } }
  return JSON.stringify(
    {
      mcpServers: {
        agentme: {
          command: mcp.command,
          args: effectiveArgs,
        },
      },
    },
    null,
    2
  );
}

function renderClientScopeBadges(scopes?: McpGrantScopes): string {
  if (!scopes) return "";
  const labels: string[] = [];
  if (scopes.allowQuota) labels.push(t("额度摘要"));
  if (scopes.allowNotesRead) labels.push(t("检索笔记"));
  if (scopes.allowNotesWrite) labels.push(t("新增笔记"));
  if (scopes.allowGroupAsk) labels.push(t("群聊会诊"));
  if (labels.length === 0) return "";
  return labels
    .map((lbl) => `<span class="local-scope-pill">${escapeHtml(lbl)}</span>`)
    .join("");
}

function renderReview(state: ManagerSnapshot, pending: Review): string {
  const { step, id } = pending;
  const names: Record<string, string> = {
    append: t("追加草稿"),
    replace: t("覆盖草稿"),
    clear: t("清空草稿"),
    focus: t("切换应用"),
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
  const targets = eligibleTargets(state);
  const groups = state.groupChats ?? [];
  const stopKey = state.platform === "macos" ? "⌘ + ⌥ + ⇧ + F12" : "Ctrl + Alt + Shift + F12";
  const hasStableArgs = Boolean(mcp && Array.isArray(mcp.stableArgs) && mcp.stableArgs.length > 0);
  const config = mcp ? buildMcpClientConfigSnippet(mcp, "cursor") : "";
  const copyBtn = (kind: McpClientSnippetKind, label: string) =>
    `<button type="button" class="btn mini-test-btn" data-local-copy-mcp="${kind}">${escapeHtml(copiedTarget === kind ? t("已复制") : label)}</button>`;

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
      <div class="modal-hint">${html("仅供本机外部客户端使用。每个连接按所选账号与勾选权限精细授权，默认不提供账号列表、历史、文件或桌面操作。开关即时生效，重启后关闭。")}</div>
      ${mcp ? `
        <div class="modal-hint">${hasStableArgs
          ? html("已启用固定参数入口（--agentme-mcp），外部客户端配置一次即可长期复用。调用 agentme_status，2 分钟内输入该连接的编号。")
          : html("将以下 stdio 配置填入可信客户端，每次重新开启后更新配置。调用 agentme_status，2 分钟内输入该连接的编号。")}</div>
        <div class="local-actions local-mcp-copy-row">
          ${copyBtn("cursor", "Cursor")}
          ${copyBtn("claude", "Claude Code")}
          ${copyBtn("codex", "Codex")}
          ${copyBtn("antigravity", "Antigravity")}
          ${hasStableArgs ? copyBtn("raw", t("原始动态配置")) : ""}
        </div>
        <pre tabindex="0">${escapeHtml(config)}</pre>
        <label for="local-code">${html("连接编号")}</label>
        <div class="local-actions">
          <input id="local-code" class="modal-input" type="text" autocomplete="off" spellcheck="false" maxlength="12" value="${escapeHtml(pairing)}" />
          <select id="local-account" class="modal-input" aria-label="${html("授权账号")}">
            <option value="">${html("选择已登录账号或 API / CLI 成员")}</option>
            ${targets.map((item) => `<option value="${escapeHtml(item.optionValue)}" ${item.optionValue === choice ? "selected" : ""}>${escapeHtml(item.label)}</option>`).join("")}
          </select>
          <select id="local-duration" class="modal-input" aria-label="${html("授权时长")}">
            ${ALLOWED_GRANT_DURATIONS.map((mins) => `<option value="${mins}" ${grantDurationMins === mins ? "selected" : ""}>${html("{0} 分钟", mins)}</option>`).join("")}
          </select>
          <button type="button" data-local="grant" class="btn mini-test-btn" ${disabled}>${html("授权 {0} 分钟", grantDurationMins)}</button>
        </div>
        ${groups.length > 0 ? `
          <div class="local-actions">
            <select id="local-group" class="modal-input" aria-label="${html("关联群聊（可选）")}">
              <option value="">${html("不指定群聊（仅单账号问答）")}</option>
              ${groups.map((g) => `<option value="${escapeHtml(g.id)}" ${g.id === selectedGroupId ? "selected" : ""}>${escapeHtml(g.name)}</option>`).join("")}
            </select>
          </div>
        ` : ""}
        <div class="local-mcp-scopes" role="group" aria-label="${html("扩展权限范围")}">
          <label class="local-scope-check"><input id="local-scope-quota" type="checkbox" data-local-scope="allowQuota" ${grantScopes.allowQuota ? "checked" : ""} ${disabled}/><span>${html("额度摘要")}</span></label>
          <label class="local-scope-check"><input id="local-scope-notes-read" type="checkbox" data-local-scope="allowNotesRead" ${grantScopes.allowNotesRead ? "checked" : ""} ${disabled}/><span>${html("检索笔记")}</span></label>
          <label class="local-scope-check"><input id="local-scope-notes-write" type="checkbox" data-local-scope="allowNotesWrite" ${grantScopes.allowNotesWrite ? "checked" : ""} ${disabled}/><span>${html("新增笔记")}</span></label>
          <label class="local-scope-check"><input id="local-scope-group-ask" type="checkbox" data-local-scope="allowGroupAsk" ${grantScopes.allowGroupAsk ? "checked" : ""} ${disabled}/><span>${html("群聊会诊")}</span></label>
        </div>
        <div class="modal-hint">${html("会消耗所选账号的额度。扩展权限默认全部关闭，仅在勾选后开放对应只读/追加工具。断开、撤销或关闭立即失效，已发出的请求无法收回。")}</div>
        ${mcp.clients.map((c) => {
          const grpName = c.groupId ? groups.find((g) => g.id === c.groupId)?.name : "";
          const scopeHtml = renderClientScopeBadges(c.scopes);
          return `<div class="local-actions local-mcp-client-row">
            <span>${escapeHtml(c.id)} · ${c.label ? escapeHtml(c.label) : accountLabel(state, c.account)}${grpName ? ` · ${html("群聊: {0}", grpName)}` : ""} · ${html("剩余 {0} 分钟", Math.ceil(c.remaining / 60))}</span>
            ${scopeHtml ? `<span class="local-scope-pills">${scopeHtml}</span>` : ""}
            <button type="button" class="btn mini-test-btn" data-local="revoke" data-id="${escapeHtml(c.id)}">${html("撤销授权")}</button>
          </div>`;
        }).join("")}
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
  window.clearTimeout(copiedTimer);
  refresh = undefined;
  if (!root || !["macos", "windows"].includes(state.platform)) {
    resetGrantDraft();
    confirmation = error = copiedTarget = "";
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
      field?.focus({ preventScroll: true });
      if (cursor !== null) field?.setSelectionRange(cursor, cursor);
    }
  };
  const update = async (request: Record<string, unknown>) => {
    const change = request.kind !== "status";
    if (busy && request.kind !== "stop") return;
    const version = ++sequence;
    if (change) {
      busy = true;
      error = "";
      draw();
    }
    try {
      const next = await invoke<LocalStatus>("local_control", { request });
      if (version !== sequence) return;
      waitingForReview = !!next.desktop.pending;
      const changedReview = next.desktop.pending?.id !== status?.desktop.pending?.id;
      if (changedReview) confirmation = "";
      if (!next.mcp || request.kind === "grant") resetGrantDraft();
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
        if (root.isConnected) draw();
        else refresh?.();
      }
    }
  };
  root.oninput = (event) => {
    if (!event.isTrusted) return;
    const field = event.target as HTMLInputElement | HTMLSelectElement;
    if (field.id === "local-code") pairing = field.value;
    if (field.id === "local-account") {
      choice = field.value;
      const target = eligibleTargets(state).find((item) => item.optionValue === choice);
      selectedIdentity = target ? JSON.stringify(grantIdentity(target)) : "";
    }
    if (field.id === "local-group") {
      selectedGroupId = field.value;
    }
    if (field.id === "local-duration") {
      const mins = Number(field.value);
      grantDurationMins = ALLOWED_GRANT_DURATIONS.includes(mins as 15 | 60 | 480) ? mins : 15;
      draw();
    }
    if (field.id === "local-confirm") {
      confirmation = field.value;
      const approve = root.querySelector<HTMLButtonElement>('[data-local="approve"]');
      if (approve) approve.disabled = busy || confirmation.toLowerCase() !== approve.dataset.id?.slice(-4);
    }
  };
  root.onchange = (event) => {
    if (!event.isTrusted) return;
    const el = event.target as HTMLInputElement;
    const scopeKey = el.dataset?.localScope as keyof McpGrantScopes | undefined;
    if (scopeKey && scopeKey in grantScopes) {
      grantScopes = { ...grantScopes, [scopeKey]: Boolean(el.checked) };
    }
  };
  root.onclick = (event) => {
    if (!event.isTrusted || !document.hasFocus()) return;
    const copyBtnEl = (event.target as HTMLElement).closest<HTMLElement>("[data-local-copy-mcp]");
    if (copyBtnEl && root.contains(copyBtnEl) && status?.mcp) {
      const kind = copyBtnEl.dataset.localCopyMcp as McpClientSnippetKind;
      const snippet = buildMcpClientConfigSnippet(status.mcp, kind);
      void navigator.clipboard?.writeText(snippet).then(() => {
        copiedTarget = kind;
        draw();
        window.clearTimeout(copiedTimer);
        copiedTimer = window.setTimeout(() => {
          copiedTarget = "";
          if (root.isConnected) draw();
        }, 1600);
      });
      return;
    }
    const button = (event.target as HTMLElement).closest<HTMLElement>("[data-local]");
    if (!button || !root.contains(button)) return;
    const { local, id } = button.dataset;
    if (local === "stop") void update({ kind: "stop" });
    if (local === "mcp") void update({ kind: "setMcp", enabled: !status?.mcp });
    if (local === "desktop") void update({ kind: "setDesktop", enabled: !status?.desktop.enabled });
    if (local === "revoke") void update({ kind: "revoke", id });
    if (local === "grant") {
      const target = eligibleTargets(state).find((item) => item.optionValue === choice);
      if (
        !target ||
        JSON.stringify(grantIdentity(target)) !== selectedIdentity ||
        !/^[A-F0-9]{12}$/i.test(pairing)
      ) {
        choice = selectedIdentity = "";
        error = t("请核对连接编号并选择账号");
        draw();
        return;
      }
      const validGroupId =
        selectedGroupId && (state.groupChats ?? []).some((g) => g.id === selectedGroupId)
          ? selectedGroupId
          : null;
      void update({
        kind: "grant",
        id: pairing,
        account: grantIdentity(target),
        scopes: { ...grantScopes },
        durationMins: grantDurationMins,
        groupId: validGroupId,
      });
    }
    if (local === "approve" || local === "deny") {
      void update({ kind: "decide", id, approve: local === "approve", confirmation });
    }
  };
  refresh = () => {
    if (root.isConnected) void update({ kind: "status" });
  };
  draw();
  refresh();
  timer = window.setInterval(() => {
    if (
      document.hidden ||
      document.activeElement?.id === "local-account" ||
      document.activeElement?.id === "local-group" ||
      document.activeElement?.id === "local-duration"
    ) {
      return;
    }
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && root.contains(selection.anchorNode)) return;
    if (status?.mcp || status?.desktop.enabled) refresh?.();
  }, 2000);
}
