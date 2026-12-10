import { t } from "../i18n";
import type { AccountKey, ManagerSnapshot } from "../types";

export function buildDirectHandoverContext(
  state: ManagerSnapshot,
  fromKey: AccountKey
): string {
  const chat = (state.cueDirectChats ?? []).find(
    (c) => (c.providerId ?? "cue") === fromKey.providerId && c.accountUuid === fromKey.uuid
  );
  if (!chat || chat.messages.length === 0) return "";

  const recent = chat.messages
    .filter((m) => Boolean(m.content && m.content.trim()))
    .slice(-6);
  if (recent.length === 0) return "";

  const lines: string[] = [];
  let totalChars = 0;
  for (const msg of recent) {
    const roleLabel = msg.role === "user" ? t("我") : t("上个账号");
    const clipped = msg.content.trim().replace(/\s+/g, " ").slice(0, 220);
    const line = `- ${roleLabel}：${clipped}`;
    if (totalChars + line.length > 900 && lines.length > 0) break;
    lines.push(line);
    totalChars += line.length;
  }
  if (lines.length === 0) return "";
  return `${t("【上下文接力 · 从限额账号继续】")}\n${lines.join("\n")}\n\n${t("请基于以上前序对话继续：")}`;
}
