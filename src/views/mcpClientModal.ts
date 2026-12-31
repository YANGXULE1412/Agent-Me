import { escapeHtml, t, tBackend, tHtml } from "../i18n";
import type {
  McpClientServerRecord,
  McpClientTransport,
  McpToolApprovalItem,
  McpToolInfo,
} from "../types";

export interface McpClientFormDraft {
  name: string;
  enabled: boolean;
  transport: McpClientTransport;
  command: string;
  argsText: string;
  envText: string;
  url: string;
  headersText: string;
  allowedTools: string[];
  requireApprovalForWrites: boolean;
}

export interface McpClientModalState {
  servers: McpClientServerRecord[];
  editingId: string | null;
  form: McpClientFormDraft;
  discoveredToolsByServer: Record<string, McpToolInfo[]>;
  testingServerId: string | null;
  importOpen: boolean;
  importJsonDraft: string;
  importError?: string | null;
  pendingApprovals: McpToolApprovalItem[];
  saving?: boolean;
  error?: string | null;
  notice?: string | null;
}

export interface McpClientModalCallbacks {
  onSaveServer: (server: McpClientServerRecord) => Promise<void>;
  onDeleteServer: (serverId: string) => Promise<void>;
  onToggleEnabled: (serverId: string, enabled: boolean) => Promise<void>;
  onTestDiscover: (serverId: string) => Promise<void>;
  onImportJson: (rawJson: string) => Promise<void>;
  onApproveTool: (approvalId: string) => Promise<void>;
  onDenyTool: (approvalId: string) => Promise<void>;
  onClose: () => void;
  onStateChange: () => void;
}

export function createDefaultMcpClientForm(): McpClientFormDraft {
  return {
    name: "",
    enabled: true,
    transport: "stdio",
    command: "",
    argsText: "",
    envText: "",
    url: "",
    headersText: "",
    allowedTools: [],
    requireApprovalForWrites: true,
  };
}

export function formatKeyValueLines(map: Record<string, string> | undefined): string {
  if (!map) return "";
  return Object.entries(map)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
}

export function parseKeyValueLines(raw: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const eq = trimmed.indexOf("=");
    const colon = trimmed.indexOf(":");
    const sep = eq > 0 ? eq : colon > 0 ? colon : -1;
    if (sep <= 0) continue;
    const key = trimmed.slice(0, sep).trim();
    const val = trimmed.slice(sep + 1).trim();
    if (key) out[key] = val;
  }
  return out;
}

export function parseArgsList(raw: string): string[] {
  const trimmed = raw.trim();
  if (!trimmed) return [];
  if (trimmed.startsWith("[")) {
    try {
      const parsed = JSON.parse(trimmed);
      if (Array.isArray(parsed)) {
        return parsed.map((item) => String(item)).filter((item) => item.length > 0);
      }
    } catch {
    }
  }
  const args: string[] = [];
  let cur = "";
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (quote) {
      if (ch === "\\" && i + 1 < trimmed.length) {
        cur += trimmed[i + 1];
        i += 1;
      } else if (ch === quote) {
        quote = null;
      } else {
        cur += ch;
      }
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (cur.length > 0) {
        args.push(cur);
        cur = "";
      }
    } else {
      cur += ch;
    }
  }
  if (cur.length > 0) args.push(cur);
  return args;
}

export function formFromMcpClientServer(server: McpClientServerRecord): McpClientFormDraft {
  return {
    name: server.name,
    enabled: server.enabled,
    transport: server.transport,
    command: server.command,
    argsText: (server.args ?? []).join(" "),
    envText: formatKeyValueLines(server.env),
    url: server.url,
    headersText: formatKeyValueLines(server.headers),
    allowedTools: [...(server.allowedTools ?? [])],
    requireApprovalForWrites: server.requireApprovalForWrites ?? true,
  };
}

export function buildMcpClientServerFromForm(
  form: McpClientFormDraft,
  editingId: string | null,
  existingCreatedAtMs?: number
): { ok: true; server: McpClientServerRecord } | { ok: false; error: string } {
  const name = form.name.trim();
  if (!name) return { ok: false, error: t("请输入 MCP 服务名称") };
  if (form.transport === "stdio") {
    const cmd = form.command.trim();
    if (!cmd) return { ok: false, error: t("请输入 stdio 启动命令（如 npx / uvx / node）") };
    if (/[\r\n\0]/.test(cmd)) return { ok: false, error: t("启动命令包含非法控制字符") };
  } else {
    const url = form.url.trim();
    if (!/^https?:\/\/\S+$/i.test(url)) {
      return { ok: false, error: t("请输入有效的 http:// 或 https:// MCP 服务地址") };
    }
  }
  const id =
    editingId ||
    `mcp_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 8)}`;
  return {
    ok: true,
    server: {
      id,
      name,
      enabled: Boolean(form.enabled),
      transport: form.transport,
      command: form.transport === "stdio" ? form.command.trim() : "",
      args: form.transport === "stdio" ? parseArgsList(form.argsText) : [],
      env: form.transport === "stdio" ? parseKeyValueLines(form.envText) : {},
      url: form.transport === "http" ? form.url.trim() : "",
      headers: form.transport === "http" ? parseKeyValueLines(form.headersText) : {},
      allowedTools: Array.from(new Set(form.allowedTools.map((x) => x.trim()).filter(Boolean))),
      requireApprovalForWrites: Boolean(form.requireApprovalForWrites),
      createdAtMs: existingCreatedAtMs ?? Date.now(),
    },
  };
}

export function renderMcpClientModalHtml(
  state: McpClientModalState,
  overlayClass: string
): string {
  const saving = Boolean(state.saving);
  const f = state.form;
  const activeTools: McpToolInfo[] = state.editingId
    ? state.discoveredToolsByServer[state.editingId] ?? []
    : [];
  const allowedSet = new Set(f.allowedTools);
  const pendingList = state.pendingApprovals.filter(
    (item) => !item.status || item.status === "pending"
  );

  const approvalsHtml =
    pendingList.length > 0
      ? `
        <div class="mcp-approval-section" role="region" aria-label="${tHtml("待审批工具调用")}">
          <div class="mcp-section-title">${tHtml("待审批写操作工具调用 ({0})", pendingList.length)}</div>
          ${pendingList
            .map(
              (item) => `
              <div class="mcp-approval-card" data-mcp-approval-id="${escapeHtml(item.id)}">
                <div class="mcp-approval-head">
                  <strong>${escapeHtml(item.serverName)} · <code>${escapeHtml(item.toolName)}</code></strong>
                  ${item.requestedBy ? `<span class="mcp-approval-by">${escapeHtml(item.requestedBy)}</span>` : ""}
                </div>
                <pre class="mcp-approval-args">${escapeHtml(item.argumentsJson || "{}")}</pre>
                <div class="mcp-approval-ops">
                  <button class="mini-btn primary" data-mcp-approve-id="${escapeHtml(item.id)}" type="button">${tHtml("允许这一次")}</button>
                  <button class="mini-btn danger" data-mcp-deny-id="${escapeHtml(item.id)}" type="button">${tHtml("拒绝")}</button>
                </div>
              </div>
            `
            )
            .join("")}
        </div>
      `
      : "";

  const serversListHtml =
    state.servers.length === 0
      ? `<div class="modal-hint">${tHtml("暂未配置外部 MCP 工具服务。可在下方手动添加，或粘贴 Cursor / Claude 的 mcpServers JSON 一键导入。")}</div>`
      : state.servers
          .map((srv) => {
            const tools = state.discoveredToolsByServer[srv.id] ?? [];
            const testing = state.testingServerId === srv.id;
            const endpointSummary =
              srv.transport === "stdio"
                ? `${srv.command} ${(srv.args ?? []).join(" ")}`.trim()
                : srv.url;
            const toolCountText =
              tools.length > 0
                ? t("已发现 {0} 个工具", tools.length)
                : srv.allowedTools.length > 0
                  ? t("已放行 {0} 个工具", srv.allowedTools.length)
                  : t("全部工具可用");
            return `
              <div class="mcp-server-row ${srv.enabled ? "" : "is-disabled"} ${state.editingId === srv.id ? "is-editing" : ""}">
                <div class="mcp-server-main">
                  <div class="mcp-server-head">
                    <label class="mcp-server-toggle">
                      <input type="checkbox" data-mcp-toggle-id="${escapeHtml(srv.id)}" ${srv.enabled ? "checked" : ""} ${saving ? "disabled" : ""} />
                      <span class="mcp-server-name">${escapeHtml(srv.name)}</span>
                    </label>
                    <span class="wx-brand-tag">${srv.transport === "stdio" ? "STDIO" : "HTTP/SSE"}</span>
                    <span class="mcp-tool-count">${escapeHtml(toolCountText)}</span>
                    ${srv.requireApprovalForWrites ? `<span class="mcp-guard-pill">${tHtml("写操作需确认")}</span>` : ""}
                  </div>
                  <div class="mcp-server-endpoint" title="${escapeHtml(endpointSummary)}">${escapeHtml(endpointSummary)}</div>
                </div>
                <div class="mcp-server-ops">
                  <button class="mini-btn" data-mcp-test-id="${escapeHtml(srv.id)}" type="button" ${testing || saving ? "disabled" : ""}>${testing ? tHtml("探测中…") : tHtml("探测工具")}</button>
                  <button class="mini-btn" data-mcp-edit-id="${escapeHtml(srv.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                  <button class="mini-btn danger" data-mcp-delete-id="${escapeHtml(srv.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                </div>
              </div>
            `;
          })
          .join("");

  const discoveredToolsHtml =
    activeTools.length > 0
      ? `
        <div class="mcp-tools-whitelist">
          <div class="mcp-section-title">${tHtml("工具白名单（留空表示允许该服务的全部工具）")}</div>
          <div class="mcp-tools-grid">
            ${activeTools
              .map(
                (tool) => `
                <label class="mcp-tool-check">
                  <input type="checkbox" data-mcp-allow-tool="${escapeHtml(tool.name)}" ${allowedSet.has(tool.name) ? "checked" : ""} ${saving ? "disabled" : ""} />
                  <span class="mcp-tool-meta">
                    <span class="mcp-tool-name-row">
                      <code>${escapeHtml(tool.name)}</code>
                      <span class="mcp-risk-badge ${tool.isWriteLike ? "is-write" : "is-read"}">${tool.isWriteLike ? tHtml("写操作") : tHtml("只读")}</span>
                    </span>
                    ${tool.description ? `<span class="mcp-tool-desc">${escapeHtml(tool.description)}</span>` : ""}
                  </span>
                </label>
              `
              )
              .join("")}
          </div>
        </div>
      `
      : "";

  return `
    <div class="${overlayClass}" role="dialog" aria-modal="true" aria-labelledby="mcp-client-modal-title">
      <div class="modal-card group-knowledge-modal-card mcp-client-modal">
        <div class="ext-form-head">
          <div>
            <div id="mcp-client-modal-title" class="modal-title">${tHtml("MCP 外部工具服务（MCP Client）")}</div>
            <div class="modal-desc">${tHtml("接入本机 stdio 或远程 HTTP/SSE MCP Server，让群聊、API 助手与定时任务调用外部工具。")}</div>
          </div>
          <button id="mcp-toggle-import-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${state.importOpen ? tHtml("收起导入") : tHtml("粘贴 JSON 导入")}</button>
        </div>

        ${approvalsHtml}

        ${
          state.importOpen
            ? `
          <div class="skill-editor-box mcp-import-box">
            <div class="ext-form-head">
              <span class="skill-editor-title">${tHtml("批量导入 mcpServers JSON")}</span>
            </div>
            <textarea id="mcp-import-json-input" class="modal-textarea" rows="4" placeholder="${escapeHtml('{\n  "mcpServers": {\n    "filesystem": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "."] }\n  }\n}')}" ${saving ? "disabled" : ""}>${escapeHtml(state.importJsonDraft)}</textarea>
            ${state.importError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(state.importError))}</div>` : ""}
            <div class="skill-editor-actions">
              <button id="mcp-import-apply-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("解析并导入")}</button>
            </div>
          </div>
        `
            : ""
        }

        <div class="mcp-server-list">${serversListHtml}</div>

        <div class="skill-editor-box mcp-server-form">
          <div class="ext-form-head">
            <span class="skill-editor-title">${state.editingId ? tHtml("编辑 MCP 服务") : tHtml("新增 MCP 服务")}</span>
            <div class="mcp-transport-seg" role="radiogroup" aria-label="${tHtml("传输方式")}">
              <button type="button" class="mini-btn ${f.transport === "stdio" ? "primary" : ""}" data-mcp-transport="stdio" ${saving ? "disabled" : ""}>stdio</button>
              <button type="button" class="mini-btn ${f.transport === "http" ? "primary" : ""}" data-mcp-transport="http" ${saving ? "disabled" : ""}>HTTP / SSE</button>
            </div>
          </div>
          <div class="sync-inline-row">
            <input id="mcp-name-input" class="modal-input" maxlength="48" placeholder="${tHtml("服务名称（如 filesystem / github / notion）")}" value="${escapeHtml(f.name)}" ${saving ? "disabled" : ""} />
            <label class="mcp-inline-check"><input id="mcp-enabled-checkbox" type="checkbox" ${f.enabled ? "checked" : ""} ${saving ? "disabled" : ""} /><span>${tHtml("启用")}</span></label>
          </div>
          ${
            f.transport === "stdio"
              ? `
            <div class="sync-inline-row">
              <input id="mcp-command-input" class="modal-input" placeholder="${tHtml("命令（如 npx / uvx / python3）")}" value="${escapeHtml(f.command)}" ${saving ? "disabled" : ""} />
              <input id="mcp-args-input" class="modal-input" placeholder="${tHtml("参数（空格分隔或 JSON 数组）")}" value="${escapeHtml(f.argsText)}" ${saving ? "disabled" : ""} />
            </div>
            <textarea id="mcp-env-input" class="modal-textarea" rows="2" placeholder="${tHtml("环境变量（可选，每行 KEY=VALUE）")}" ${saving ? "disabled" : ""}>${escapeHtml(f.envText)}</textarea>
          `
              : `
            <input id="mcp-url-input" class="modal-input" placeholder="${tHtml("MCP HTTP/SSE 端点地址（https://...）")}" value="${escapeHtml(f.url)}" ${saving ? "disabled" : ""} />
            <textarea id="mcp-headers-input" class="modal-textarea" rows="2" placeholder="${tHtml("自定义请求头（可选，每行 Header=Value，如 Authorization=Bearer ...）")}" ${saving ? "disabled" : ""}>${escapeHtml(f.headersText)}</textarea>
          `
          }
          <label class="setting-row" for="mcp-require-approval-checkbox">
            <span class="setting-label">${tHtml("执行写操作或高风险工具前要求本人审批")}</span>
            <input id="mcp-require-approval-checkbox" class="setting-checkbox" type="checkbox" ${f.requireApprovalForWrites ? "checked" : ""} ${saving ? "disabled" : ""} />
          </label>
          ${discoveredToolsHtml}
          <div class="skill-editor-actions">
            ${state.editingId ? `<button id="mcp-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
            <button id="mcp-save-server-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? tHtml("保存中…") : state.editingId ? tHtml("保存修改") : tHtml("+ 添加服务")}</button>
          </div>
        </div>

        ${state.notice ? `<div class="modal-hint ok-hint">${escapeHtml(tBackend(state.notice))}</div>` : ""}
        ${state.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(state.error))}</div>` : ""}

        <div class="modal-footer">
          <button id="mcp-client-close-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
        </div>
      </div>
    </div>
  `;
}

export function bindMcpClientModalEvents(
  container: HTMLElement,
  state: McpClientModalState,
  callbacks: McpClientModalCallbacks
): void {
  const bindInput = (selector: string, setter: (val: string) => void) => {
    container.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector)?.addEventListener("input", (ev) => {
      setter((ev.currentTarget as HTMLInputElement | HTMLTextAreaElement).value);
    });
  };
  bindInput("#mcp-name-input", (v) => { state.form.name = v; });
  bindInput("#mcp-command-input", (v) => { state.form.command = v; });
  bindInput("#mcp-args-input", (v) => { state.form.argsText = v; });
  bindInput("#mcp-env-input", (v) => { state.form.envText = v; });
  bindInput("#mcp-url-input", (v) => { state.form.url = v; });
  bindInput("#mcp-headers-input", (v) => { state.form.headersText = v; });
  bindInput("#mcp-import-json-input", (v) => { state.importJsonDraft = v; });

  container.querySelector<HTMLInputElement>("#mcp-enabled-checkbox")?.addEventListener("change", (ev) => {
    state.form.enabled = Boolean((ev.currentTarget as HTMLInputElement).checked);
  });
  container.querySelector<HTMLInputElement>("#mcp-require-approval-checkbox")?.addEventListener("change", (ev) => {
    state.form.requireApprovalForWrites = Boolean((ev.currentTarget as HTMLInputElement).checked);
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mcp-transport]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.mcpTransport as McpClientTransport;
      if (next === "stdio" || next === "http") {
        state.form.transport = next;
        callbacks.onStateChange();
      }
    });
  });

  container.querySelectorAll<HTMLInputElement>("[data-mcp-allow-tool]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const toolName = cb.dataset.mcpAllowTool;
      if (!toolName) return;
      const set = new Set(state.form.allowedTools);
      if (cb.checked) set.add(toolName);
      else set.delete(toolName);
      state.form.allowedTools = Array.from(set);
    });
  });

  container.querySelector("#mcp-toggle-import-btn")?.addEventListener("click", () => {
    state.importOpen = !state.importOpen;
    state.importError = null;
    callbacks.onStateChange();
  });

  container.querySelector("#mcp-import-apply-btn")?.addEventListener("click", () => {
    void callbacks.onImportJson(state.importJsonDraft);
  });

  container.querySelector("#mcp-cancel-edit-btn")?.addEventListener("click", () => {
    state.editingId = null;
    state.form = createDefaultMcpClientForm();
    state.error = null;
    callbacks.onStateChange();
  });

  container.querySelector("#mcp-save-server-btn")?.addEventListener("click", () => {
    const existing = state.editingId
      ? state.servers.find((s) => s.id === state.editingId)
      : undefined;
    const built = buildMcpClientServerFromForm(state.form, state.editingId, existing?.createdAtMs);
    if (!built.ok) {
      state.error = built.error;
      callbacks.onStateChange();
      return;
    }
    state.error = null;
    void callbacks.onSaveServer(built.server);
  });

  container.querySelectorAll<HTMLInputElement>("[data-mcp-toggle-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const id = cb.dataset.mcpToggleId;
      if (id) void callbacks.onToggleEnabled(id, Boolean(cb.checked));
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mcp-test-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.mcpTestId;
      if (id) void callbacks.onTestDiscover(id);
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mcp-edit-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.mcpEditId;
      const srv = state.servers.find((s) => s.id === id);
      if (!srv) return;
      state.editingId = srv.id;
      state.form = formFromMcpClientServer(srv);
      state.error = null;
      callbacks.onStateChange();
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mcp-delete-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.mcpDeleteId;
      if (id) void callbacks.onDeleteServer(id);
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mcp-approve-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.mcpApproveId;
      if (id) void callbacks.onApproveTool(id);
    });
  });

  container.querySelectorAll<HTMLButtonElement>("[data-mcp-deny-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.mcpDenyId;
      if (id) void callbacks.onDenyTool(id);
    });
  });

  container.querySelector("#mcp-client-close-btn")?.addEventListener("click", () => {
    callbacks.onClose();
  });
}
