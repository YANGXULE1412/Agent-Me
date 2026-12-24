import type { AccountKey, DirectUploadAttachment, GroupReplyStatus, ManagerSnapshot } from "../types";
import type { DirectDraftAttachment } from "../state/uiTypes";
import { isAccountGroupEligible, isMobilePlatform, resolveMemberMeta, sameAccountKey } from "./accountHelpers";
import { t } from "../i18n";

export type TeamOrigin =
  | { kind: "direct"; owner: AccountKey; topicId: string | null }
  | { kind: "web"; owner: AccountKey }
  | { kind: "group"; groupId: string };

export type Assignment = { key: AccountKey; instruction: string };
export type TeamRow = Assignment & { label: string; selected: boolean; blocked: string };
export interface TeamTask {
  id: string;
  origin: TeamOrigin;
  goal: string;
  createdAtMs: number;
  fileNames: string[];
  commander: AccountKey | null;
  members: (Assignment & { label: string; status: GroupReplyStatus; reply: string; error?: string })[];
  savedGroupId?: string;
}

export interface TeamDraft {
  id: string;
  origin: TeamOrigin;
  team: boolean;
  goal: string;
  rows: TeamRow[];
  materials: { file: DirectDraftAttachment; included: boolean; original: boolean }[];
  loading?: boolean;
  planning?: boolean;
  sending?: boolean;
  history?: boolean;
  error?: string;
  originalDraft: string;
}

export function directTeamOrigin(state: ManagerSnapshot, owner: AccountKey): TeamOrigin {
  const chat = state.cueDirectChats?.find(c => (c.providerId ?? "cue") === owner.providerId && c.accountUuid === owner.uuid);
  return { kind: "direct", owner: accountOnly(owner), topicId: chat?.activeTopicId ?? null };
}

function accountOnly({ providerId, uuid }: AccountKey): AccountKey {
  return { providerId, uuid };
}

function taskId(): string {
  if (crypto.randomUUID) return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  return Array.from(bytes, (b, i) => ([4, 6, 8, 10].includes(i) ? "-" : "") + b.toString(16).padStart(2, "0")).join("");
}

export function canReceiveOriginal(key: AccountKey): boolean {
  return key.providerId === "muse" || key.providerId === "hark";
}

export function teamChannelIssue(state: ManagerSnapshot, key: AccountKey): string {
  const { providerId } = key;
  if (!["muse", "hark", "dot", "xiaodou", "cue", "api", "cli", "momo"].includes(providerId)) {
    return t("仅支持手动网页操作");
  }
  if (isMobilePlatform(state.platform) && (providerId === "momo" || providerId === "cli")) {
    return t("手机不支持此通道");
  }
  const meta = resolveMemberMeta(state, key);
  if (meta.isExternal) return meta.ext ? "" : t("成员已移除");
  if (!meta.acc || !isAccountGroupEligible(state, meta.acc)) return t("登录失效或暂不可用");
  if (canReceiveOriginal(key) && !meta.acc.lightweightChat && state.settings.enableProtocolTransport === false) {
    return t("协议通道未开启");
  }
  return "";
}

export function makeTeamDraft(
  state: ManagerSnapshot,
  origin: TeamOrigin,
  team: boolean,
  goal: string,
  files: DirectDraftAttachment[],
  chosen: AccountKey[] = [],
  autoChannels: string[] = [],
): TeamDraft {
  const group = origin.kind === "group" ? state.groupChats.find(g => g.id === origin.groupId) : null;
  const owner = origin.kind === "group" ? null : origin.owner;
  const candidates = group?.members ?? (owner && team
    ? [owner, ...[
        ...state.accounts.map(accountOnly),
        ...state.externalAgents.map(e => ({ providerId: e.kind === "openai_api" ? "api" : "cli", uuid: e.id })),
      ].filter(k => !sameAccountKey(k, owner))]
    : owner ? [owner] : []);
  const rows = candidates.map(key => {
    const meta = resolveMemberMeta(state, key);
    const blocked = teamChannelIssue(state, key);
    const isOwner = owner && sameAccountKey(key, owner);
    const selected = Boolean(isOwner) || Boolean(group && !blocked &&
      (chosen.length || autoChannels.length || goal.includes("@") || goal.includes("＠")
        ? chosen.some(k => sameAccountKey(k, key)) : true));
    return {
      key: accountOnly(key),
      label: `${meta.alias} · ${meta.providerShort}`,
      selected,
      blocked,
      instruction: team && isOwner ? t("核对成员结果，标明分歧与缺失，汇总最终结论") : "",
    };
  });
  const labels = rows.map(r => r.label);
  for (const row of rows) {
    if (labels.indexOf(row.label) !== labels.lastIndexOf(row.label)) row.label += ` #${row.key.uuid.slice(0, 6)}`;
  }
  return {
    id: taskId(),
    team,
    origin,
    goal: goal.trim() || (!team && files.length ? t("请分析所附材料并给出结论。") : ""),
    originalDraft: goal.trim(),
    rows,
    materials: files.map(file => ({ file, included: !team, original: file.isBinary })),
  };
}

export function draftCommander(draft: TeamDraft): AccountKey | null {
  return draft.team && draft.origin.kind !== "group" ? draft.origin.owner : null;
}

export function recommendationInput(draft: TeamDraft) {
  const candidates = draft.rows.filter(r => !r.blocked && draft.origin.kind !== "group"
    && !sameAccountKey(r.key, draft.origin.owner)).slice(0, 29).map(r => accountOnly(r.key));
  return { origin: draft.origin, goal: draft.goal.trim(), candidates };
}

export function applyRecommendation(draft: TeamDraft, proposals: Assignment[]) {
  const commander = draftCommander(draft);
  for (const row of draft.rows) {
    if (row.blocked || (commander && sameAccountKey(row.key, commander))) continue;
    const proposal = proposals.find(p => sameAccountKey(p.key, row.key));
    row.selected = Boolean(proposal?.instruction.trim());
    row.instruction = proposal?.instruction.trim() ?? "";
  }
}

export function materialDelivery(draft: TeamDraft, key: AccountKey) {
  return draft.materials.filter(item => item.included).map(({ file, original }) => {
    if (canReceiveOriginal(key) && original && file.dataBase64) return { file, mode: "original" as const };
    if (file.textContent?.trim()) return { file, mode: "text" as const };
    return { file, mode: "blocked" as const };
  });
}

// Build on demand so a large document isn't copied once per recipient into the DOM.
export function memberPreview(draft: TeamDraft, row: TeamRow): string {
  if (!row.selected) return "";
  const parts = [draft.goal.trim()];
  const lead = draftCommander(draft);
  if (lead && sameAccountKey(row.key, lead)) {
    parts.push(...draft.rows.filter(r => r.selected).map(r => r.instruction.trim()));
    parts.push(t("指挥核对每位成员回复的前 2800 字，可在分工中查看完整回复。"));
  } else if (draft.team) {
    parts.push(row.instruction.trim());
  }
  for (const { file, mode } of materialDelivery(draft, row.key)) {
    parts.push(mode === "text" ? `[附件正文 · ${file.name}]\n${file.textContent}`
      : `${file.name} · ${mode === "original" ? t("原件") : t("无法接收")}`);
  }
  return parts.join("\n\n");
}

export function draftIssue(draft: TeamDraft): string {
  const selected = draft.rows.filter(r => r.selected);
  const goal = draft.goal.trim();
  if (!goal) return t("请填写本次任务");
  if ([...goal].length > (draft.team ? 1000 : 20000)) return t("任务过长，请缩短后再确认");
  if (!selected.length) return t("请选择接收账号");
  if (draft.team && (selected.length < 2 || selected.length > 7)) return t("请选择 1 至 6 名协作者");
  if (!draft.team && !draft.materials.some(m => m.included)) return t("请选择本次要发送的材料");
  for (const row of selected) {
    if (row.blocked) return `${row.label} · ${row.blocked}`;
    if (draft.team && (!row.instruction.trim() || [...row.instruction].length > 3000)) {
      return t("请为所选成员填写 1 至 3000 字的分工");
    }
    let length = [...goal].length + (draft.team ? [...row.instruction.trim()].length + 100 : 0);
    for (const { file, mode } of materialDelivery(draft, row.key)) {
      if (mode === "blocked") return t("{0} 无法接收「{1}」，请取消该成员或更换文件", row.label, file.name);
      if (mode === "text") length += [...`\n\n[附件正文 · ${file.name}]\n${file.textContent}`].length;
    }
    if (length > 20000) return t("{0} 的正文与任务共 {1} 字，超过 20000 字，请缩短或改用原件通道", row.label, length);
  }
  return "";
}

export function confirmedPayload(draft: TeamDraft) {
  const issue = draftIssue(draft);
  if (issue || draft.loading || draft.planning) throw new Error(issue || t("请等待材料和分工准备完成"));
  const members = draft.rows.filter(row => row.selected)
    .map(({ key, instruction }) => ({ key: accountOnly(key), instruction: instruction.trim() }));
  const materials = draft.materials.filter(m => m.included).map(({ file, original }) => {
    const upload: DirectUploadAttachment | null = original && file.dataBase64 && members.some(m => canReceiveOriginal(m.key))
      ? { name: file.name, mimeType: file.mimeType, dataBase64: file.dataBase64, size: file.size }
      : null;
    return {
      name: file.name,
      original: upload,
      text: members.every(m => upload && canReceiveOriginal(m.key)) ? null : file.textContent ?? null,
    };
  });
  return { id: draft.id, origin: draft.origin, goal: draft.goal.trim(), commander: draftCommander(draft), members, materials };
}
