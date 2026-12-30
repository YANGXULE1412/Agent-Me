import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { mountCard } from "./view";
import type { History } from "./conversation";
import type { CardSnapshot } from "./model";
import "./style.css";

const send = (action: string, uuid?: string, unreadVersion?: string) =>
  invoke<void>("muse_card_action", { action, uuid, unreadVersion });
const root = document.querySelector<HTMLElement>("#muse-card")!;
if ("__MUSE_CARD_APPKIT__" in window) root.dataset.material = "appkit";
const card = mountCard(root, send, {
  read: (uuid, latestOnly) => invoke<History>("read_muse_card_history", {uuid, latestOnly}),
  prewarm: uuid => invoke<void>("prewarm_muse_card", {uuid}),
  reply: request => invoke<void>("send_muse_card_reply", request),
  listen: (ticket, english) => invoke<string>("dictate_muse_card", {ticket, english}),
  cancel: ticket => invoke<void>("cancel_muse_card_dictation", {ticket}),
});
document.title = "Muse · AgentMe";

// Subscribe before announcing readiness. A tray click may precede manager startup.
let received = false;
async function connect() {
  await listen("muse-card-expand", () => card.expand());
  await listen<string>("muse-card-listening", ({payload}) => card.listening(payload));
  await listen<string | null>("muse-card-history-changed", ({payload}) => card.invalidate(payload));
  await listen<CardSnapshot>("muse-card-state", ({ payload }) => {
    received = true;
    card.update(payload);
  });
  for (const delay of [0, 500, 1500, 4000]) {
    if (delay) await new Promise(resolve => window.setTimeout(resolve, delay));
    if (received) return;
    await send("ready");
  }
  window.setTimeout(() => { if (!received) card.unavailable(); }, 3000);
}
void connect().catch(card.unavailable);
