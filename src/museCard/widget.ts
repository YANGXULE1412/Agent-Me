import type { invoke as invokeNative } from "@tauri-apps/api/core";
import type { ManagerSnapshot } from "../types";
import { networkAccounts } from "../views/museNetwork";
import { projectCard, promote } from "./model";
import { cardRegion } from "./region";
import { resetCountdown } from "./reset";

interface WidgetStatus {
  enabled: boolean;
  action?: "select" | "next" | "open" | "expand" | null;
  uuid?: string | null;
  order?: string[];
  page?: number;
  refresh?: boolean;
}

// Keep login versions in the publisher only. Never send them to WidgetKit.
function logins(state: ManagerSnapshot) {
  const keys = new Map<string, string>();
  if (!state.providers.some(p => p.id === "muse" && p.enabled)) return keys;
  const conflicts = new Set(state.conflicts?.map(c => c.uuid));
  for (const a of networkAccounts(state)) {
    if (a.uuid && Number.isSafeInteger(a.createdAtMs) && a.createdAtMs >= 0 && !conflicts.has(a.uuid)) {
      keys.set(a.uuid, a.createdAtMs + "/" + (a.authUpdatedAtMs ?? 0));
    }
  }
  return keys;
}

interface Layout { order: string[]; page: number; fixed: boolean }
const pageCount = (n: number) => Math.max(1, Math.ceil((n - 1) / 3));
function visible({ order, page }: Pick<Layout, "order" | "page">) {
  const start = 1 + 3 * (page - 1);
  return order.slice(0, 1).concat(order.slice(start, start + 3));
}

// Only the host knows the old opaque routes. On cold start it may return
// just the last page; fill the unsaved positions in manager order.
function restore(ids: Set<string>, status?: WidgetStatus): Layout | null {
  const saved = status?.order;
  if (!saved?.length || !ids.has(saved[0])) return null;
  const pages = pageCount(ids.size);
  const requested = status?.page ?? 1;
  const page = Number.isSafeInteger(requested) ? Math.min(pages, Math.max(1, requested)) : 1;
  const known = [...new Set(saved.filter(id => ids.has(id)))];
  if (saved.length > 4) return { order: [...new Set([...known, ...ids])], page, fixed: true };
  const start = 1 + 3 * (page - 1);
  const shown = known.slice(1, 1 + ids.size - start);
  const order = [saved[0], ...[...ids].filter(id => id !== saved[0] && !shown.includes(id))];
  order.splice(start, 0, ...shown);
  return { order, page, fixed: true };
}

// Check the old page before filtering deleted users. Their removal may bring
// a previously hidden button onto this page, but cannot authorize its link.
function wasVisible(clicked: Published | null, status: WidgetStatus) {
  const { uuid, action, order = [], page = 1 } = status;
  const shown = clicked ? visible(clicked.layout) : order.length > 4 ? visible({ order, page }) : order;
  return uuid && (action === "select" ? shown.slice(1).includes(uuid) : shown[0] === uuid);
}

function widgetSlots(
  state: ManagerSnapshot, ids: Set<string>, current: Layout | null, clicked: Published | null, status?: WidgetStatus,
) {
  const restored = clicked ? null : restore(ids, status);
  const source = clicked?.layout ?? restored;
  let base = current ?? restored;
  let selected = false;
  let next = false;
  if (source && status?.uuid && ids.has(status.uuid)) {
    const { action, uuid } = status;
    if (action === "select" && visible(source).slice(1).includes(uuid)) {
      base = { ...source, order: promote(source.order, uuid), fixed: true };
      selected = true;
    } else if (action === "next" && source.order[0] === uuid && source.order.length > 4 && ids.size > 4) {
      base = { ...source, fixed: true };
      next = true;
    }
  }
  const pinned = base?.fixed && ids.has(base.order[0]) ? base : null;
  const preferred = [state.activeAccount, state.lastCommitted]
    .find(k => k?.providerId === "muse" && ids.has(k.uuid));
  const first = pinned?.order ?? (preferred ? [preferred.uuid] : []);
  const order = [...new Set([...first.filter(id => ids.has(id)), ...ids])];
  const pages = pageCount(order.length);
  const page = Math.min(pinned?.page ?? 1, pages);
  const layout = { order, page: next ? page % pages + 1 : page, fixed: !!pinned };
  return { layout, selected };
}

type ResetAnchor = { createdAtMs: number; reset: string; at: number };

function projectWidget(state: ManagerSnapshot, layout: Layout, firstSeen: Map<string, ResetAnchor>) {
  const slots = visible(layout);
  // Preserve account order for duplicate-name suffixes, even after a swap.
  const accounts = state.accounts.filter(a => a.providerId === "muse" && slots.includes(a.uuid));
  const card = projectCard({ ...state, accounts }, "light");
  const now = Date.now();
  for (const id of firstSeen.keys()) if (!layout.order.includes(id)) firstSeen.delete(id);
  const sessions = slots.map(id => {
    const { createdAtMs } = accounts.find(a => a.uuid === id)!;
    const { uuid, name, avatar, percent, value, extra, reset, resetAt, observedAt, node } =
      card.sessions.find(s => s.uuid === id)!;
    // Legacy relative times need a stable start. This local fallback does not
    // make the quota fresher and must not survive an account replacement.
    const anchor = firstSeen.get(uuid);
    if (observedAt || resetAt) firstSeen.delete(uuid);
    else if (anchor?.createdAtMs !== createdAtMs || anchor.reset !== reset) {
      firstSeen.set(uuid, { createdAtMs, reset, at: now });
    }
    const clock = resetCountdown({
      reset, resetAt, observedAt: observedAt || firstSeen.get(uuid)?.at || now,
    }, now, card.language === "en");
    return { uuid, createdAtMs, name, avatar, percent, value, extra, reset: clock.text,
      resetAt, observedAt, region: cardRegion(node) };
  });
  return { language: card.language, page: layout.page, pages: pageCount(layout.order.length), sessions };
}

// Compare only the current completed reply by string value, never serialize
// the text into a key or the IPC payload. Rust independently reads the reply.
function previewKey(state: ManagerSnapshot, uuid: string | undefined) {
  if (!uuid) return;
  const chat = state.cueDirectChats?.find(c => c.providerId === "muse" && c.accountUuid === uuid);
  if (!chat) return;
  const tail = chat.messages.at(-1);
  const done = tail?.role === "assistant" && tail.status === "done" && !tail.pendingApproval
    && (!tail.sender || (tail.sender.providerId === "muse" && tail.sender.uuid === uuid));
  return { key: JSON.stringify([chat.activeTopicId, tail?.id, tail?.role, tail?.status]),
    text: done ? tail.content : undefined };
}

type Snapshot = ReturnType<typeof projectWidget>;
interface Published { layout: Layout; snapshot: Snapshot; logins: Map<string, string> }
function unchanged(last: Snapshot, next: Snapshot) {
  return last.language === next.language && last.page === next.page && last.pages === next.pages
    && last.sessions.length === next.sessions.length
    && last.sessions.every((s, i) =>
      (Object.keys(s) as (keyof typeof s)[]).every(key => s[key] === next.sessions[i][key]));
}

export function widgetPublisher(
  read: () => ManagerSnapshot | null,
  invoke: typeof invokeNative,
  open: (uuid: string) => Promise<void>,
  expand: (uuid: string) => Promise<void>,
) {
  let started = false;
  let delay: ReturnType<typeof setTimeout> | undefined;
  let generation = 0;
  let busy = false;
  let pending: "check" | "refresh" | null = null;
  let enabled = false;
  let layout: Layout | null = null;
  let last: Published | null = null;
  let requested: Published | null = null;
  let coldPage: Pick<WidgetStatus, "order" | "page"> | undefined;
  let lastPreview: ReturnType<typeof previewKey>;
  const firstSeen = new Map<string, ResetAnchor>();

  function clearView() {
    layout = last = requested = null;
    coldPage = undefined;
    lastPreview = undefined;
    firstSeen.clear();
  }

  function stop() {
    ++generation;
    started = false;
    clearTimeout(delay);
    delay = undefined;
    pending = null;
    clearView();
    enabled = false;
  }

  function current(token: number) {
    if (token !== generation) return null;
    const state = read();
    if (state?.platform === "macos") return state;
    stop();
    return null;
  }

  // Serialize status, actions and publication. Queue only intent, never a
  // manager snapshot: the account may have logged out during the last IPC.
  async function flush() {
    if (busy || !pending) return;
    const check = pending === "check";
    const clicked = requested;
    const token = generation;
    requested = null;
    pending = null;
    busy = true;
    try {
      let status: WidgetStatus | undefined;
      if (check) {
        const before = current(token);
        if (!before) return;
        const shown = clicked?.logins ?? logins(before);
        enabled = false;
        status = await invoke<WidgetStatus>("muse_widget_status");
        const state = current(token);
        if (!state) return;
        enabled = status?.enabled === true;
        if (!enabled) {
          clearView();
          return;
        }
        // A second wake can arrive before the first status returns. Keep its
        // recovery data, but let the queued action run before publishing.
        if (!layout && status.order?.length) coldPage ??= { order: status.order, page: status.page };
        if (!status.action && pending === "check") return;
        if (coldPage) {
          status = { ...status, ...coldPage };
          coldPage = undefined;
        }
        const { action, uuid } = status;
        if (uuid && (!wasVisible(clicked, status) || !shown.has(uuid) || shown.get(uuid) !== logins(state).get(uuid))) {
          status = { ...status, action: null, uuid: null };
        } else if (uuid && (action === "open" || action === "expand")) {
          await (action === "open" ? open : expand)(uuid);
        }
      }
      const state = current(token);
      if (!state || !enabled) return;
      const currentLogins = logins(state);
      const slots = widgetSlots(state, new Set(currentLogins.keys()), layout, clicked, status);
      layout = slots.layout;
      const snapshot = projectWidget(state, layout, firstSeen);
      const preview = previewKey(state, layout.order[0]);
      // Periodic checks also refresh the native preview when only chat changed.
      if (!check && last && lastPreview?.key === preview?.key && lastPreview?.text === preview?.text
          && unchanged(last.snapshot, snapshot)
          && snapshot.sessions.every(s => currentLogins.get(s.uuid) === last?.logins.get(s.uuid))) return;
      await invoke("publish_muse_widget", slots.selected ? { snapshot, selected: true } : { snapshot });
      if (token === generation) {
        last = { layout, snapshot, logins: currentLogins };
        lastPreview = preview;
      }
    } catch {
      // A failed status pauses writes but leaves the last displayed page intact.
      // Retry a failed write on the next refresh without replaying the action.
      if (token === generation && enabled) {
        last = null;
        lastPreview = undefined;
      }
    } finally {
      busy = false;
      if (pending) void flush();
    }
  }

  function wake() {
    if (!started) return;
    clearTimeout(delay);
    delay = undefined;
    // A click may arrive while a manager refresh is still being published.
    // Validate against the page shown at receipt, not the in-flight update.
    if (pending !== "check") requested = last;
    pending = "check";
    void flush();
  }
  function refresh() {
    if (!enabled || delay !== undefined || pending) return;
    // Keep the first deadline even if streaming keeps the renderer busy.
    delay = setTimeout(() => {
      delay = undefined;
      pending = "refresh";
      void flush();
    }, 500);
  }
  function start() {
    if (started || read()?.platform !== "macos") return;
    started = true;
    wake();
  }
  return { start, refresh, wake, stop };
}
