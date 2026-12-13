import type { ChatStreamDeltaEvent, ManagerSnapshot } from "../types";

export type AccountSwitchReply = Omit<ManagerSnapshot, "groupChats"> & {
  groupChats?: ManagerSnapshot["groupChats"];
};

// A delta contains just one message. It cannot advance the version of the whole
// list, since another message's update may still be in transit.
const streamPatches = new WeakMap<object, Map<string, ChatStreamDeltaEvent>>();

function newer(a?: string, b?: string): boolean {
  return !!a && !!b && BigInt(a) > BigInt(b);
}

// A completed snapshot can land between scheduling a stream frame and drawing it.
export function isCurrentStreamDelta(state: ManagerSnapshot, evt: ChatStreamDeltaEvent): boolean {
  const list = evt.kind === "direct" ? state.cueDirectChats : state.groupChats;
  return !evt.historyVersion || (!!list && streamPatches.get(list)?.get(evt.msgId) === evt);
}

export function applyChatStreamDelta(state: ManagerSnapshot, evt: ChatStreamDeltaEvent): boolean {
  const direct = evt.kind === "direct";
  const list = direct ? state.cueDirectChats : state.groupChats;
  if (!list) return false;
  const version = direct ? state.cueDirectChatsVersion : state.groupChatsVersion;
  const patches = streamPatches.get(list);
  const last = patches?.get(evt.msgId)?.historyVersion;
  if (evt.historyVersion && ((version && !newer(evt.historyVersion, version)) ||
      (last && !newer(evt.historyVersion, last)))) return false;
  const chat = direct
    ? state.cueDirectChats?.find((c) => (c.providerId ?? "cue") === evt.providerId && c.accountUuid === evt.accountUuid)
    : state.groupChats.find((g) => g.id === evt.groupId);
  const msg = chat?.messages.find((m) => m.id === evt.msgId);
  if (!msg) return false;
  msg.content = evt.content;
  if (evt.historyVersion) {
    if (patches) patches.set(evt.msgId, evt);
    else streamPatches.set(list, new Map([[evt.msgId, evt]]));
  } else if (direct) {
    state.cueDirectChatsVersion = undefined;
  } else {
    state.groupChatsVersion = undefined;
  }
  return true;
}

// Keep the navigation result, but reconcile each history independently, including
// when a full get_manager_state reply races a newer event.
export function reconcileHistory(next: ManagerSnapshot, current: ManagerSnapshot | null): ManagerSnapshot {
  if (!current) return next;
  for (const field of ["groupChats", "cueDirectChats"] as const) {
    const list = current[field];
    if (!list || list === next[field]) continue;
    const key = field === "groupChats" ? "groupChatsVersion" : "cueDirectChatsVersion";
    if (newer(current[key], next[key])) {
      next = { ...next, [field]: list, [key]: current[key] };
    } else {
      streamPatches.get(list)?.forEach((evt) => applyChatStreamDelta(next, evt));
    }
  }
  return next;
}

// A streaming update or another full snapshot may have arrived while the switch was in flight.
// Reuse only a matching list. An explicit empty array is an authoritative clear.
export function restoreSwitchHistory(
  reply: AccountSwitchReply,
  current: ManagerSnapshot | null
): ManagerSnapshot | null {
  let { groupChats, cueDirectChats } = reply;
  if (groupChats === undefined) {
    if (!reply.groupChatsVersion || reply.groupChatsVersion !== current?.groupChatsVersion || !current.groupChats) return null;
    groupChats = current.groupChats;
  }
  if (cueDirectChats === undefined && reply.cueDirectChatsVersion) {
    if (reply.cueDirectChatsVersion !== current?.cueDirectChatsVersion || !current.cueDirectChats) return null;
    cueDirectChats = current.cueDirectChats;
  }
  return reconcileHistory({ ...reply, groupChats, cueDirectChats }, current);
}
