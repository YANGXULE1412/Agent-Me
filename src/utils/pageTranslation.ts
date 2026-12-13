import type { BuiltinBrowserTabInfo } from "../types";

type TranslationAction = "translate_start" | "translate_next" | "translate_restore";
type TranslationResult = "more" | "idle" | "paused" | "gone";
type Translate = (action: TranslationAction, tabId: string, translationId: string, pageUrl?: string) => Promise<TranslationResult>;

interface PageSession {
  id: string;
  url: string;
  busy: boolean;
  ready: boolean;
}

// Only the foreground tab requests batches. A switch never starts translation
// for a new document and never redirects a late response to the active tab.
export class PageTranslation {
  private sessions = new Map<string, PageSession>();
  private current = "";
  private timer?: number;

  constructor(
    private send: Translate,
    private changed: () => void,
    private error: (message: string) => void,
  ) {}

  get state(): "off" | "translating" | "translated" {
    const page = this.sessions.get(this.current);
    return !page ? "off" : page.ready ? "translated" : "translating";
  }

  sync(tabs: BuiltinBrowserTabInfo[], current: string): void {
    const switched = this.current !== current;
    this.current = current;
    if (switched) window.clearTimeout(this.timer);
    for (const [tab, page] of this.sessions) {
      const live = tabs.find(t => t.id === tab);
      if (!live) this.sessions.delete(tab);
      else if (live.url !== page.url) this.stop(tab, page);
    }
    if (switched) {
      this.changed();
      const page = this.sessions.get(current);
      if (page && !page.busy) void this.pump(current, page);
    }
  }

  toggle(tab: BuiltinBrowserTabInfo): void {
    if (tab.id !== this.current) return;
    const active = this.sessions.get(tab.id);
    if (active) {
      this.stop(tab.id, active);
      return;
    }
    // Custom WebView schemes may lack randomUUID. Rust also accepts 32 hex digits.
    const id = crypto.randomUUID?.() ?? Array.from(crypto.getRandomValues(new Uint8Array(16)),
      byte => byte.toString(16).padStart(2, "0")).join("");
    const page = { id, url: tab.url, busy: false, ready: false };
    this.sessions.set(tab.id, page);
    this.changed();
    void this.pump(tab.id, page, true);
  }

  private stop(tab: string, page: PageSession): void {
    this.sessions.delete(tab);
    if (this.current === tab) {
      window.clearTimeout(this.timer);
      this.changed();
    }
    void this.send("translate_restore", tab, page.id).catch(() => {
      if (this.current === tab) this.error("恢复原文失败，请刷新页面");
    });
  }

  private async pump(tab: string, page: PageSession, start = false): Promise<void> {
    if (page.busy || this.sessions.get(tab) !== page || this.current !== tab) return;
    page.busy = true;
    try {
      const result = start ? await this.send("translate_start", tab, page.id, page.url)
        : await this.send("translate_next", tab, page.id);
      if (this.sessions.get(tab) !== page) {
        if (start && result === "more") await this.send("translate_restore", tab, page.id);
        return;
      }
      if (result === "gone" || (start && result === "paused")) {
        this.stop(tab, page);
        return;
      }
      if (!start && result !== "paused" && !page.ready) {
        page.ready = true;
        this.changed();
      }
      if (this.current === tab) {
        this.timer = window.setTimeout(() => void this.pump(tab, page), result === "more" ? 80 : 1400);
      }
    } catch (err) {
      if (this.sessions.get(tab) !== page) return;
      this.stop(tab, page);
      if (this.current === tab) this.error(String(err));
    } finally {
      page.busy = false;
    }
  }
}
