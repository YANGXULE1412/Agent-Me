import type { ManagerSnapshot } from "../types";

export const UNREAD_STORAGE_KEY = "maam_unread_counts_v1";
const unreadCountsMap: Record<string, number> = loadUnreadCountsMap();
// A delayed receipt must not clear a newer reply, even when both badges
// read 99+ or a clear and a new reply restore the same count.
const unreadVersions = new Map<string, string>();

export function loadUnreadCountsMap(): Record<string, number> {
  try {
    const raw = localStorage.getItem(UNREAD_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as unknown;
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        const out: Record<string, number> = {};
        for (const [k, v] of Object.entries(parsed)) {
          if (typeof v === "number" && v > 0) {
            out[k] = Math.floor(v);
          }
        }
        return out;
      }
    }
  } catch {
  }
  return {};
}

export function saveUnreadCountsMap(): void {
  try {
    localStorage.setItem(UNREAD_STORAGE_KEY, JSON.stringify(unreadCountsMap));
  } catch {
  }
}

export function unreadKeyForGroup(groupId: string): string {
  return `group:${groupId}`;
}

export function unreadKeyForAccount(providerId: string, uuid: string): string {
  return `acc:${providerId}:${uuid}`;
}

export function getUnreadCount(key: string): number {
  return unreadCountsMap[key] ?? 0;
}

export function getUnreadVersion(key: string): string | undefined {
  if (!getUnreadCount(key)) return;
  let version = unreadVersions.get(key);
  if (!version) {
    version = Array.from(crypto.getRandomValues(new Uint32Array(4)), n => n.toString(16).padStart(8, "0")).join("");
    unreadVersions.set(key, version);
  }
  return version;
}

export function totalUnreadCount(): number {
  let sum = 0;
  for (const v of Object.values(unreadCountsMap)) {
    sum += v;
  }
  return sum;
}

export function clearUnreadForTarget(key: string): boolean {
  if (!unreadCountsMap[key]) return false;
  delete unreadCountsMap[key];
  unreadVersions.delete(key);
  saveUnreadCountsMap();
  return true;
}

export function incrementUnreadForTarget(key: string): void {
  unreadCountsMap[key] = (unreadCountsMap[key] ?? 0) + 1;
  unreadVersions.delete(key);
  saveUnreadCountsMap();
}

export function clearUnreadForActiveSelection(
  state: ManagerSnapshot | null,
  viewMode: "provider" | "groups"
): boolean {
  if (!state) return false;
  if (viewMode === "groups" && state.activeGroupId) {
    return clearUnreadForTarget(unreadKeyForGroup(state.activeGroupId));
  }
  if (viewMode === "provider" && state.activeAccount) {
    return clearUnreadForTarget(
      unreadKeyForAccount(state.activeAccount.providerId, state.activeAccount.uuid)
    );
  }
  return false;
}

export function renderUnreadBadgeHtml(count: number, cls = "wx-unread-badge"): string {
  if (count <= 0) return "";
  return `<span class="${cls}">${count > 99 ? "99+" : count}</span>`;
}
