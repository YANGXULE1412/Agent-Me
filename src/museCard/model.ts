import type { AccountRecord, ManagerSnapshot } from "../types";
import { getLanguage, t, type AppLanguage } from "../i18n";
import { resolveAccountAvatarUrl, sidebarAccountName } from "../utils/accountHelpers";
import { buildSidebarQuotaSummary, formatShortResetText, quotaFreshness, resolveAccountPresence, resolveQuotaState } from "../utils/quota";

// Only these presentation fields cross the window boundary. No chat history,
// credentials, raw proxy URLs, account settings or other providers.
export interface CardSession {
  uuid: string;
  name: string;
  avatar: string | null;
  value: string;
  percent: number | null;
  extra: boolean;
  observedAt: number | null;
  reset: string;
  resetAt: number | null;
  node: string;
  offline: boolean;
  unread?: number;
  unreadVersion?: string;
}

export interface CardSnapshot {
  language: AppLanguage;
  theme: "light" | "dark";
  activeUuid: string | null;
  widgetTarget?: string;
  sessions: CardSession[];
}

function safeLabel(raw: string | undefined, fallback: string): string {
  const name = raw?.trim().replace(/\s+/g, " ");
  if (!name || name.length > 256) return fallback;
  // Account aliases and subscription labels can contain contact details,
  // proxy addresses or credentials, even after a region prefix.
  const phone = /\d(?:[(). -]*\d){6}/.test(name);
  const address = /@|:\/\/|(?:\d{1,3}\.){3}\d{1,3}|::|(?:[\da-f]{1,4}:){3}|:\d{2,5}\b|[\w.-]+\.[a-z]{2,}\b/i.test(name);
  const credential = /(?:token|password|passwd|secret|api[_-]?key|密码|密钥)\s*[:=：]/i.test(name);
  return phone || address || credential ? fallback : name.slice(0, 80);
}

function nodeLabel(state: ManagerSnapshot, account: AccountRecord): string {
  const poolId = account.proxyPoolId;
  if (!poolId) return account.proxyUrl ? t("独立代理") : t("跟随系统");
  const pool = state.proxyPools?.find(p => p.id === poolId);
  if (!pool) return t("节点不可用");
  const route = state.activeRoutes?.find(r =>
    r.providerId === "muse" && r.uuid === account.uuid && r.poolId === poolId);
  const id = account.proxyPoolNodeId || route?.nodeId;
  // A manual node ID itself contains the URL. Never forward or interpolate it.
  const node = pool.subscriptionNodes?.find(n => n.id === id && n.enabled && !n.unsupported);
  let label = t("代理池");
  if (route?.displayLabel.endsWith(" · 节点不可用")) return t("节点不可用");
  if (id?.startsWith("manual:")) label = t("手动节点");
  else if (node) label = safeLabel(node.name, label);
  else if (id) return t("节点不可用");
  return route?.failoverActive ? t("{0} · 容灾", label) : label;
}

// A stream can update the same account many times per second. Validate a
// cached image only when its source changes, without retaining old accounts.
const avatarMemo = new WeakMap<AccountRecord, {src: string; valid: boolean}>();
function inlineAvatar(account: AccountRecord): string | null {
  const src = resolveAccountAvatarUrl(account);
  if (!src || src.length > 60_000) return null;
  const prior = avatarMemo.get(account);
  if (prior?.src === src) return prior.valid ? src : null;
  const valid = isAvatar(src);
  avatarMemo.set(account, {src, valid});
  return valid ? src : null;
}

function isAvatar(src: string): boolean {
  if (!/^data:image\/(?:png|jpeg|gif|webp);base64,[A-Za-z0-9+/]+={0,2}$/.test(src)) return false;
  // One malformed cached image must not block updates for all sessions.
  const data = src.slice(src.indexOf(",") + 1);
  if (data.length % 4) return false;
  const last = data.replace(/=+$/, "").slice(-1);
  if (data.endsWith("==") && !/[AQgw]/.test(last)) return false;
  if (data.endsWith("=") && !/[AEIMQUYcgkosw048]/.test(last)) return false;
  return true;
}

function remainingAmount(raw: string | null | undefined): string {
  // Accept explicitly remaining balances only. Never treat a used percentage as remaining.
  const text = raw ?? "";
  const balance = /(?:剩余(?:额度)?|余额|remaining)\s*[:：]?\s*(\d[\d,.]*(?:\s*[%％千万亿kmb])?)/i.exec(text)
    ?? /(\d[\d,.]*(?:\s*[%％kmb])?)\s*(?:tokens?|credits?)?\s*(?:remaining|left)\b/i.exec(text);
  return balance?.[1]?.trim().replace(/\s*[%％]/, "%") || "—";
}

export function projectCard(
  state: ManagerSnapshot, theme: CardSnapshot["theme"], unread?: (uuid: string) => number,
  unreadVersion?: (uuid: string) => string | undefined,
): CardSnapshot {
  const enabled = state.providers.some(p => p.id === "muse" && p.enabled);
  const accounts = enabled ? state.accounts.filter(a => a.providerId === "muse") : [];
  const names = accounts.map((a, i) => safeLabel(sidebarAccountName(a), "Muse " + (i + 1)));
  const counts = new Map<string, number>();
  for (const name of names) counts.set(name, (counts.get(name) || 0) + 1);
  const sessions = accounts.map((a, i): CardSession => {
    const presence = resolveAccountPresence(state, a);
    const offline = presence.state === "offline";
    const quota = resolveQuotaState(a);
    const summary = buildSidebarQuotaSummary(a, presence, quota);
    const extra = !offline && Boolean(quota.usingExtra);
    const d = a.quotaDetail;
    const fallback = remainingAmount(extra ? d?.extraValue : d?.planValue || a.quotaText);
    const pct = fallback.endsWith("%") ? Number(fallback.slice(0, -1)) : NaN;
    const percent = offline ? null : summary?.remainingPct ?? (pct >= 0 && pct <= 100 ? pct : null);
    const value = offline ? presence.label : summary?.narrowText === "∞" ? "∞"
      : percent !== null ? percent + "%" : fallback;
    // Even when drawing from a top-up, show when the regular plan resets.
    const reset = offline ? "" : formatShortResetText(d?.planSubtext ?? null)
      .replace(/^resets?\s+/i, "").replace(/(.+?)\s*重置$/u, "$1").trim();
    const name = names[i];
    const count = offline ? 0 : unread?.(a.uuid) ?? 0;
    return {
      uuid: a.uuid, name: counts.get(name)! > 1 ? name + " " + (i + 1) : name,
      avatar: inlineAvatar(a), value, percent, extra, offline,
      // Cap at the largest value needed for a 99+ badge.
      unread: Number.isSafeInteger(count) && count > 0 ? Math.min(count, 100) : 0,
      unreadVersion: count > 0 ? unreadVersion?.(a.uuid) : undefined,
      observedAt: d?.observedAtMs ?? null,
      resetAt: !offline && d?.planResetAtMs && Number.isSafeInteger(d.planResetAtMs)
        && d.planResetAtMs > 1e12 && d.planResetAtMs < 8.64e15 ? d.planResetAtMs : null,
      reset: reset || "—", node: nodeLabel(state, a),
    };
  });
  const key = state.activeAccount;
  const activeUuid = key?.providerId === "muse" && sessions.some(s => s.uuid === key.uuid) ? key.uuid : null;
  return { language: getLanguage(), theme, activeUuid, sessions };
}

export function isCached(session: CardSession, now = Date.now()): boolean {
  return !session.offline && session.value !== "—" && quotaFreshness(session.observedAt, now).stale;
}

// Slot zero is the card selection. Never reorder the manager's accounts.
export function promote(slots: string[], uuid: string): string[] {
  const index = slots.indexOf(uuid);
  if (index <= 0) return slots;
  const next = [...slots];
  [next[0], next[index]] = [next[index], next[0]];
  return next;
}

export function reconcileSlots(previous: string[], state: CardSnapshot): string[] {
  const added = new Set(state.sessions.map(s => s.uuid));
  const slots = previous.filter(id => added.delete(id));
  slots.push(...added);
  if (slots.includes(previous[0]) || !state.activeUuid) return slots;
  return promote(slots, state.activeUuid);
}

// Avoid re-encoding every inline portrait just to detect a quota change.
function sameCard(a: CardSnapshot | null, b: CardSnapshot) {
  return !!a && a.language === b.language && a.theme === b.theme && a.activeUuid === b.activeUuid
    && a.sessions.length === b.sessions.length && a.sessions.every((item, i) => {
      const next = b.sessions[i];
      return (Object.keys(item) as (keyof CardSession)[]).every(key => item[key] === next[key]);
    });
}

// Do no work until the card subscribes. Coalesce renders, serialize IPC, and
// never replay an old snapshot into a newly opened card.
export function cardPublisher(
  read: () => CardSnapshot | null,
  send: (state: CardSnapshot) => Promise<unknown>,
) {
  let subscribed = false;
  let sending = false;
  let pending = false;
  let last: CardSnapshot | null = null;
  let generation = 0;
  async function flush() {
    if (sending || !subscribed || !pending) return;
    pending = false;
    const state = read();
    if (!state) return;
    if (sameCard(last, state)) return;
    const current = generation;
    sending = true;
    try {
      await send(state);
      if (generation === current) last = state;
    } catch {
      // A closed or reloading webview will request a fresh snapshot on ready.
      last = null;
    } finally {
      sending = false;
      if (pending) void flush();
    }
  }
  function refresh() {
    if (!subscribed || pending) return;
    pending = true;
    queueMicrotask(flush);
  }
  function closed() {
    ++generation;
    pending = subscribed = false;
    last = null;
  }
  return { refresh, closed, ready() { closed(); subscribed = true; refresh(); } };
}
