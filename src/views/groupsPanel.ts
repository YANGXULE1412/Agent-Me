import { escapeHtml, t, tHtml } from "../i18n";
import { ICON_DASHBOARD, ICON_EDIT, ICON_PLUS, ICON_TRASH } from "../constants/ui";
import type { GroupChatRecord, ManagerSnapshot } from "../types";
import { formatShortTime, groupHasNeedsAuth, resolveMemberMeta } from "../utils/accountHelpers";
import { getUnreadCount, unreadKeyForGroup } from "../utils/unread";

export interface GroupsPanelParams {
  state: ManagerSnapshot;
  query: string;
  viewMode: "provider" | "groups";
  alertCount: number;
  renderGroupAvatarGrid: (state: ManagerSnapshot, g: GroupChatRecord, size: "mini" | "normal") => string;
}

function workflowModeLabel(mode?: string): string {
  switch (mode) {
    case "parallel":
      return t("并行");
    case "sequential":
    case "a2a_relay":
      return t("接力");
    case "review":
      return t("审校");
    case "router":
    case "commander":
      return t("指挥");
    default:
      return t("群聊");
  }
}

export function renderGroupsPanel(params: GroupsPanelParams): string {
  const { state, query, viewMode, alertCount, renderGroupAvatarGrid } = params;
  const q = query.trim().toLowerCase();
  const matchedGroups = [...state.groupChats]
    .filter((g) => {
      if (!q) return true;
      if (g.name.toLowerCase().includes(q)) return true;
      return g.members.some((m) => resolveMemberMeta(state, m).alias.toLowerCase().includes(q));
    })
    .sort((a, b) => {
      const aLast = a.messages[a.messages.length - 1]?.createdAtMs ?? a.createdAtMs;
      const bLast = b.messages[b.messages.length - 1]?.createdAtMs ?? b.createdAtMs;
      return bLast - aLast;
    });

  const listHtml =
    matchedGroups.length === 0
      ? `
        <div class="wx-empty-col">
          <div class="wx-empty-text">
            ${q ? tHtml("未找到匹配的群聊") : tHtml("尚未建立群聊，点击下方创建多 AI 协同群组")}
          </div>
          <div class="wx-empty-actions">
            <button class="wx-pill-btn primary" data-desktop-quick-action="create-group" type="button">${tHtml("+ 新建群聊")}</button>
          </div>
        </div>
      `
      : `
        <div class="wx-groups-list">
          ${matchedGroups
            .map((g) => {
              const active = viewMode === "groups" && state.activeGroupId === g.id;
              const unread = getUnreadCount(unreadKeyForGroup(g.id));
              const needsAuth = groupHasNeedsAuth(g);
              const lastMsg = g.messages[g.messages.length - 1];
              const lastTs = lastMsg?.createdAtMs ?? g.createdAtMs;
              const preview = lastMsg
                ? lastMsg.content.trim()
                  ? `${lastMsg.role === "user" && (!lastMsg.senderName || lastMsg.senderName === "我") ? t("我") : lastMsg.senderName || "AI"}: ${lastMsg.content.trim()}`
                  : lastMsg.media && lastMsg.media.length > 0
                    ? t("{0}: [附件 {1}]", lastMsg.senderName || "AI", lastMsg.media.length)
                    : t("{0} 位成员", g.members.length)
                : "";
              const memberNames = g.members
                .slice(0, 3)
                .map((m) => resolveMemberMeta(state, m).alias)
                .join("、");
              return `
                <div class="wx-chat-row wx-group-list-row ${active ? "active" : ""}" data-select-group-id="${escapeHtml(g.id)}">
                  <div class="wx-chat-avatar wx-group-avatar-wrap">
                    ${renderGroupAvatarGrid(state, g, "mini")}
                    ${unread > 0 ? `<span class="wx-row-unread">${unread > 99 ? "99+" : unread}</span>` : ""}
                  </div>
                  <div class="wx-chat-body">
                    <div class="wx-chat-top">
                      <span class="wx-chat-name">${escapeHtml(g.name)}</span>
                      <span class="wx-brand-tag">${escapeHtml(workflowModeLabel(g.workflowMode))}</span>
                      ${lastTs ? `<span class="wx-chat-time">${escapeHtml(formatShortTime(lastTs))}</span>` : ""}
                    </div>
                    <div class="wx-chat-sub">
                      <span class="wx-chat-preview ${needsAuth ? "warn" : ""}">${escapeHtml(preview || (memberNames ? `${g.members.length} · ${memberNames}` : `${g.members.length}`))}</span>
                      <div class="wx-row-ops row-ops">
                        <button class="wx-row-op-btn" data-edit-group-id="${escapeHtml(g.id)}" title="${tHtml("编辑群成员与名称")}" type="button">${ICON_EDIT}</button>
                        <button class="wx-row-op-btn danger" data-delete-group-id="${escapeHtml(g.id)}" title="${tHtml("删除群聊")}" type="button">${ICON_TRASH}</button>
                      </div>
                    </div>
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>
      `;

  return `
    <div class="wx-groups-toolbar">
      <button class="wx-tool-chip primary" data-desktop-quick-action="create-group" title="${tHtml("发起新的多 AI 协同群聊")}" type="button">${ICON_PLUS}<span>${tHtml("新建")}</span></button>
      <button id="open-dashboard-btn" data-alert-count="${alertCount}" class="wx-tool-chip ${alertCount > 0 ? "has-alert" : ""}" title="${tHtml("额度与登录态总览看板")}" type="button">${ICON_DASHBOARD}${alertCount > 0 ? `<span class="wx-tool-alert-dot">${alertCount > 99 ? "99+" : alertCount}</span>` : ""}</button>
      <button class="wx-tool-chip" data-desktop-quick-action="external" title="${tHtml("管理 API / CLI 智能体")}" type="button"><span>API/CLI</span></button>
    </div>
    <div class="wx-contacts-scroll-body">
      ${listHtml}
    </div>
  `;
}
