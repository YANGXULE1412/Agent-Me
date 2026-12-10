import { t } from "../i18n";
import type { GroupChatRecord, GroupWorkflowMode } from "../types";

export interface GroupWorkflowPreset {
  id: string;
  name: string;
  workflowMode: GroupWorkflowMode;
  sharedContext: string;
}

export const GROUP_WORKFLOW_PRESETS: GroupWorkflowPreset[] = [
  {
    id: "code_review",
    name: "代码审查团",
    workflowMode: "review",
    sharedContext:
      "协作流程：先由前端/后端视角指出正确性、并发与边界风险，再由审查员做最终把关与重构建议。",
  },
  {
    id: "research_write",
    name: "深度调研写作流",
    workflowMode: "a2a_relay",
    sharedContext:
      "协作流程：第1位负责检索事实与核心论据，第2位组织大纲并撰写成稿，第3位负责润色、核实逻辑与精简表达。",
  },
  {
    id: "brainstorm",
    name: "方案头脑风暴",
    workflowMode: "parallel",
    sharedContext:
      "协作目标：每位成员从不同技术或产品维度独立给出高价值方案、利弊对比与落地步骤。",
  },
  {
    id: "product_review",
    name: "产品需求评审",
    workflowMode: "commander",
    sharedContext:
      "协作目标：由指挥官拆解需求为设计、工程与风险评估子任务，并汇总形成可执行 PRD 结论。",
  },
];

export function formatGroupRoundArchiveMarkdown(
  group: GroupChatRecord
): { title: string; content: string } | null {
  if (!group || group.messages.length === 0) return null;
  let lastUserIdx = -1;
  for (let i = group.messages.length - 1; i >= 0; i--) {
    if (group.messages[i].role === "user") {
      lastUserIdx = i;
      break;
    }
  }
  const slice = lastUserIdx >= 0 ? group.messages.slice(lastUserIdx) : group.messages.slice(-8);
  const doneMsgs = slice.filter(
    (m) => m.role === "user" || (m.status === "done" && m.content.trim().length > 0)
  );
  if (doneMsgs.length === 0) return null;

  const userPrompt = doneMsgs.find((m) => m.role === "user")?.content.trim() ?? "";
  const titleSeed = userPrompt
    .replace(/\s+/g, " ")
    .slice(0, 36);
  const title = titleSeed ? `${group.name} · ${titleSeed}` : `${group.name} · ${t("群聊结论归档")}`;

  const sections = doneMsgs.map((m) => {
    const heading =
      m.role === "user"
        ? `### ${t("议题 / 提问")}`
        : `### ${m.senderName || m.sender?.providerId || "AI"}`;
    return `${heading}\n\n${m.content.trim()}`;
  });
  return {
    title: title.slice(0, 80),
    content: sections.join("\n\n---\n\n").slice(0, 12_000),
  };
}
