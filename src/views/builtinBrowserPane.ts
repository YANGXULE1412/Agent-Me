import {
  ICON_BOLT,
  ICON_EXPORT,
  ICON_GROUP,
  ICON_HISTORY,
  ICON_NOTEBOOK_SM,
  ICON_PROXY_STATUS,
  ICON_REFRESH,
} from "../constants/ui";
import { escapeHtml, t, tHtml } from "../i18n";
import type { BuiltinBrowserTabInfo, ManagerSnapshot } from "../types";

const BB_FORCE_PREFIX_RE = /^(?:\/(?:web|browser|浏览器)\s+|@浏览器\s*|浏览器[:：]\s*)/i;
const BB_URL_OR_DOMAIN_RE =
  /(?:https?:\/\/|www\.|[a-z0-9-]+\.(?:com|cn|org|net|io|dev|ai|app|gov|edu|tv|me|co)\b)/i;
const BB_PAGE_WORD_RE =
  /(?:浏览器|网页|页面|网站|网址|链接|标签页|右边|右侧|当前页|这个页|这页|上一页|下一页|刷新页面|刷新一下|返回上一页|后退|前进|滚动|往下滑|往上滑|向下滚|向上滚|滑到底|回顶部|填表|表单|热搜|browser|webpage|website)/i;
const BB_ACTION_UI_RE =
  /(?:点击|点一下|点开|点进|点第|选第|输入到|填入|勾选|提交表单|切换标签|\bclick\b|\bscroll\b|\bgo\s+back\b|\breload\b|\brefresh\b)/i;
const BB_OPEN_SITE_RE =
  /(?:打开|访问|前往|跳转|进一下|去看看|帮我打开|帮我进|上一下)\s*(?:百度|必应|谷歌|知乎|小红书|微博|淘宝|京东|拼多多|b站|哔哩哔哩|抖音|豆瓣|掘金|csdn|github|youtube|twitter|维基|百科|官网|首页|新闻|网页|网站|链接|google|bing)/i;
const BB_WEB_SEARCH_RE =
  /(?:网上搜|上网搜|百度搜|谷歌搜|必应搜|去搜|搜一下|搜一搜|搜索一下|帮我搜|查一下今天|查一下今日|查一下最新|查实时|查天气)/i;
const BB_READ_PAGE_RE =
  /(?:总结|概括|翻译|提取|分析|读一下|看一下|解释一下).{0,10}(?:网页|页面|文章|内容|右边|右侧|当前|这个|这页|上面)/i;
const BB_SHORT_FOLLOWUP_RE =
  /^(?:点第?[一二三四五六七八九十\d]+个?|打开第[一二三四五六七八九十\d]+个?|看第[一二三四五六七八九十\d]+个?|下一页|上一页|往下翻|往上翻|往下滑|往上滑|再往下|继续往下|继续翻|返回|后退|刷新|搜.+|打开.+|点击.+)$/;

export function shouldTriggerBuiltinBrowserControl(raw: string): {
  matched: boolean;
  cleanText: string;
} {
  const txt = String(raw || "").trim();
  if (!txt) return { matched: false, cleanText: "" };
  const matched =
    BB_FORCE_PREFIX_RE.test(txt) ||
    BB_URL_OR_DOMAIN_RE.test(txt) ||
    BB_PAGE_WORD_RE.test(txt) ||
    BB_ACTION_UI_RE.test(txt) ||
    BB_OPEN_SITE_RE.test(txt) ||
    BB_WEB_SEARCH_RE.test(txt) ||
    BB_READ_PAGE_RE.test(txt) ||
    (txt.length <= 24 && BB_SHORT_FOLLOWUP_RE.test(txt));
  if (!matched) return { matched: false, cleanText: txt };
  return { matched: true, cleanText: txt.replace(BB_FORCE_PREFIX_RE, "").trim() || txt };
}

export function normalizeBbUrlForCompare(raw: string): string {
  return raw.trim().replace(/\/+$/, "");
}

export interface BuiltinBrowserPaneRenderOpts {
  state: ManagerSnapshot;
  widthPct: number;
  urlInput: string;
  title: string;
  tabs: BuiltinBrowserTabInfo[];
  activeTabId: string;
  directControl: boolean;
  running: boolean;
  paused?: boolean;
  step?: number;
  maxSteps?: number;
  statusText: string;
  statusError: boolean;
}

export function renderBuiltinBrowserSidePane(opts: BuiltinBrowserPaneRenderOpts): string {
  const {
    state,
    widthPct,
    urlInput,
    title,
    tabs: rawTabs,
    activeTabId: rawActiveTabId,
    directControl,
    running,
    paused = false,
    step = 0,
    maxSteps = 0,
    statusText,
    statusError,
  } = opts;
  const progressPct =
    running && maxSteps > 0 ? Math.max(4, Math.min(100, Math.round((step / maxSteps) * 100))) : 0;
  const showStatus = running || statusText.trim().length > 0;
  const statusDisplay = statusText.trim() || t("正在读取右侧网页…");
  const bookmarks = state.settings.builtinBrowserBookmarks ?? [];
  const curNorm = normalizeBbUrlForCompare(urlInput);
  const isBookmarked = bookmarks.some((b) => normalizeBbUrlForCompare(b.url) === curNorm);
  const proxyMode = (state.settings.builtinBrowserProxyMode || "system").trim();
  const proxyCustomActive = proxyMode !== "" && proxyMode !== "system";
  const tabs: BuiltinBrowserTabInfo[] =
    rawTabs.length > 0
      ? rawTabs
      : [
          {
            id: rawActiveTabId || "tab_1",
            title: title || urlInput || t("新标签页"),
            url: urlInput,
          },
        ];
  const activeTabId = rawActiveTabId || tabs[0]?.id || "tab_1";

  return `
    <div id="bb-split-resizer" class="bb-split-resizer" role="separator" aria-orientation="vertical" title="${tHtml("左右拖拽调整分屏宽度 · 双击恢复 50/50")}"></div>
    <section class="bb-browser-pane" style="flex:0 0 ${widthPct}%;width:${widthPct}%" aria-label="${tHtml("内置浏览器")}">
      <div class="bb-tab-bar" role="tablist" aria-label="${tHtml("浏览器标签页")}">
        <div class="bb-tab-bar-tabs">
          ${tabs
            .map((tab) => {
              const isActive = tab.id === activeTabId;
              const rawTitle = (tab.title || tab.url || t("新标签页")).trim();
              const label = rawTitle.replace(/^https?:\/\//i, "");
              return `
                <button class="bb-tab ${isActive ? "active" : ""}" data-bb-tab-switch="${escapeHtml(tab.id)}" type="button" title="${escapeHtml(rawTitle)}">
                  <span class="bb-tab-title">${escapeHtml(label)}</span>
                  ${tabs.length > 1 ? `<span class="bb-tab-close" data-bb-tab-close="${escapeHtml(tab.id)}" role="button" aria-label="${tHtml("关闭标签页")}">×</span>` : ""}
                </button>
              `;
            })
            .join("")}
          <button id="bb-tab-new-btn" class="bb-tab-add" type="button" title="${tHtml("新建标签页")}" ${tabs.length >= 8 ? "disabled" : ""}>+</button>
        </div>
        <div class="bb-tab-bar-actions">
          <button id="bb-direct-ctrl-btn" class="wx-hdr-btn bb-direct-toggle ${directControl ? "active" : ""}" type="button" title="${tHtml("自动识别模式：日常闲聊正常对话，提到打开/搜索/点击/总结右侧网页等指令时自动操控右侧浏览器；点此可随时暂停")}">${directControl ? tHtml("智能控网页") : tHtml("控网页已关")}</button>
          ${running ? `<button id="bb-pause-btn" class="mini-btn bb-pause-btn ${paused ? "is-paused" : ""}" type="button">${paused ? tHtml("继续") : tHtml("暂停")}</button>` : ""}
          ${running ? `<button id="bb-stop-btn" class="btn danger mini-test-btn" type="button">${tHtml("停止")}</button>` : ""}
          <button id="bb-close-btn" class="wx-hdr-btn icon-only" type="button" title="${tHtml("收起内置浏览器")}">×</button>
        </div>
      </div>
      <header class="bb-toolbar" data-wx-drag="1">
        <button id="bb-back-btn" class="wx-hdr-btn icon-only" type="button" title="${tHtml("后退")}">←</button>
        <button id="bb-forward-btn" class="wx-hdr-btn icon-only" type="button" title="${tHtml("前进")}">→</button>
        <button id="bb-reload-btn" class="wx-hdr-btn icon-only" type="button" title="${tHtml("刷新")}">${ICON_REFRESH}</button>
        <input id="bb-url-input" class="bb-url-input" type="text" placeholder="${tHtml("输入网址或搜索词，Enter 打开…")}" value="${escapeHtml(urlInput)}" autocomplete="off" spellcheck="false" />
        <button id="bb-bookmark-btn" class="wx-hdr-btn bb-icon-btn bb-star-btn ${isBookmarked ? "active" : ""}" type="button" title="${isBookmarked ? tHtml("取消书签收藏") : tHtml("收藏当前网页到书签栏")}">${isBookmarked ? "★" : "☆"}</button>
        <button id="bb-summarize-btn" class="wx-hdr-btn bb-icon-btn" type="button" title="${tHtml("让当前 AI 总结右侧网页核心内容")}">${ICON_BOLT}</button>
        <button id="bb-save-note-btn" class="wx-hdr-btn bb-icon-btn" type="button" title="${tHtml("保存当前网页正文到笔记本")}">${ICON_NOTEBOOK_SM}</button>
        <button id="bb-handoff-mobile-btn" class="wx-hdr-btn bb-icon-btn" type="button" title="${tHtml("发送到手机继续阅读（置顶跨端接力笔记）")}">${ICON_EXPORT}</button>
        <button id="bb-share-group-btn" class="wx-hdr-btn bb-icon-btn" type="button" title="${tHtml("一键分享当前网页到群聊")}">${ICON_GROUP}</button>
        <button id="bb-monitor-btn" class="wx-hdr-btn bb-icon-btn" type="button" title="${tHtml("定时巡检网页内容变化并提醒")}">${ICON_HISTORY}</button>
        <button id="bb-proxy-btn" class="wx-hdr-btn bb-icon-btn bb-proxy-btn ${proxyCustomActive ? "active" : ""}" type="button" title="${tHtml("切换内置浏览器代理（当前：{0}）", escapeHtml(proxyMode === "active_account" ? t("跟随当前账号") : proxyMode === "system" ? t("跟随系统") : proxyMode))}">${ICON_PROXY_STATUS}</button>
      </header>
      ${
        bookmarks.length > 0
          ? `<div class="bb-bookmarks-bar">
              ${bookmarks
                .map(
                  (bm) => `
                  <button class="bb-bookmark-chip" data-bb-bookmark-url="${escapeHtml(bm.url)}" type="button" title="${escapeHtml(bm.url)}">
                    <span class="bb-bookmark-title">${escapeHtml(bm.title || bm.url)}</span>
                    <span class="bb-bookmark-del" data-bb-bookmark-del="${escapeHtml(bm.url)}" role="button" title="${tHtml("移除书签")}">×</span>
                  </button>
                `
                )
                .join("")}
            </div>`
          : ""
      }
      <div id="builtin-browser-mount-hole" class="bb-mount-hole"></div>
      ${
        showStatus
          ? `<div class="bb-status-bar${statusError ? " is-error" : ""}">
               <span class="bb-status-text" title="${escapeHtml(statusDisplay)}">${escapeHtml(statusDisplay)}</span>
               ${
                 running && progressPct > 0
                   ? `<div class="bb-progress-track" title="${progressPct}%"><div class="bb-progress-fill" style="width:${progressPct}%"></div></div>`
                   : ""
               }
               ${
                 running
                   ? ""
                   : `<button id="bb-status-dismiss-btn" class="bb-status-dismiss" type="button" title="${tHtml("清除提示")}">×</button>`
               }
             </div>`
          : ""
      }
    </section>
  `;
}

export function patchBuiltinBrowserStatusDom(
  running: boolean,
  statusText: string,
  statusError: boolean,
  onDismiss: () => void,
  onStop: () => void,
  onLayoutSync: () => void,
  paused = false,
  onTogglePause?: () => void,
  progressPct = 0
): boolean {
  const pane = document.querySelector<HTMLElement>(".bb-browser-pane");
  if (!pane) return false;
  const hadBar = Boolean(pane.querySelector(".bb-status-bar"));
  const showStatus = running || statusText.trim().length > 0;
  if (hadBar !== showStatus) {
    return false;
  }

  const actions = pane.querySelector<HTMLElement>(".bb-tab-bar-actions");
  if (actions) {
    const existingPause = actions.querySelector<HTMLButtonElement>("#bb-pause-btn");
    if (running && onTogglePause) {
      if (!existingPause) {
        const pauseBtn = document.createElement("button");
        pauseBtn.id = "bb-pause-btn";
        pauseBtn.className = `mini-btn bb-pause-btn${paused ? " is-paused" : ""}`;
        pauseBtn.type = "button";
        pauseBtn.textContent = paused ? t("继续") : t("暂停");
        pauseBtn.addEventListener("click", onTogglePause);
        const stopAnchor = actions.querySelector("#bb-stop-btn") ?? actions.querySelector("#bb-close-btn");
        actions.insertBefore(pauseBtn, stopAnchor);
      } else {
        existingPause.classList.toggle("is-paused", paused);
        existingPause.textContent = paused ? t("继续") : t("暂停");
      }
    } else if (!running && existingPause) {
      existingPause.remove();
    }

    const existingStop = actions.querySelector<HTMLButtonElement>("#bb-stop-btn");
    if (running && !existingStop) {
      const stopBtn = document.createElement("button");
      stopBtn.id = "bb-stop-btn";
      stopBtn.className = "btn danger mini-test-btn";
      stopBtn.type = "button";
      stopBtn.textContent = t("停止");
      stopBtn.addEventListener("click", onStop);
      const closeBtn = actions.querySelector("#bb-close-btn");
      actions.insertBefore(stopBtn, closeBtn);
    } else if (!running && existingStop) {
      existingStop.remove();
    }
  }

  if (!showStatus) return true;

  const statusDisplay = statusText.trim() || t("正在读取右侧网页…");
  const bar = pane.querySelector<HTMLElement>(".bb-status-bar");
  if (!bar) return false;
  bar.classList.toggle("is-error", statusError);
  const textEl = bar.querySelector<HTMLElement>(".bb-status-text");
  if (textEl) {
    textEl.textContent = statusDisplay;
    textEl.title = statusDisplay;
  }
  const existingTrack = bar.querySelector<HTMLElement>(".bb-progress-track");
  if (running && progressPct > 0) {
    const pct = Math.max(4, Math.min(100, Math.round(progressPct)));
    if (!existingTrack) {
      const track = document.createElement("div");
      track.className = "bb-progress-track";
      track.title = `${pct}%`;
      const fill = document.createElement("div");
      fill.className = "bb-progress-fill";
      fill.style.width = `${pct}%`;
      track.appendChild(fill);
      bar.appendChild(track);
    } else {
      existingTrack.title = `${pct}%`;
      const fill = existingTrack.querySelector<HTMLElement>(".bb-progress-fill");
      if (fill) fill.style.width = `${pct}%`;
    }
  } else if (existingTrack) {
    existingTrack.remove();
  }
  const dismissBtn = bar.querySelector<HTMLButtonElement>("#bb-status-dismiss-btn");
  if (running && dismissBtn) {
    dismissBtn.remove();
  } else if (!running && !dismissBtn) {
    const btn = document.createElement("button");
    btn.id = "bb-status-dismiss-btn";
    btn.className = "bb-status-dismiss";
    btn.type = "button";
    btn.title = t("清除提示");
    btn.textContent = "×";
    btn.addEventListener("click", onDismiss);
    bar.appendChild(btn);
  }
  onLayoutSync();
  return true;
}

export function patchBuiltinBrowserTabsDom(
  rawTabs: BuiltinBrowserTabInfo[],
  rawActiveTabId: string,
  urlInput: string,
  title: string,
  onSwitch: (id: string) => void,
  onClose: (id: string) => void,
  onNew: () => void
): boolean {
  const container = document.querySelector<HTMLElement>(".bb-tab-bar-tabs");
  if (!container) return false;
  const tabs: BuiltinBrowserTabInfo[] =
    rawTabs.length > 0
      ? rawTabs
      : [
          {
            id: rawActiveTabId || "tab_1",
            title: title || urlInput || t("新标签页"),
            url: urlInput,
          },
        ];
  const activeTabId = rawActiveTabId || tabs[0]?.id || "tab_1";

  container.innerHTML = `
    ${tabs
      .map((tab) => {
        const isActive = tab.id === activeTabId;
        const rawTitle = (tab.title || tab.url || t("新标签页")).trim();
        const label = rawTitle.replace(/^https?:\/\//i, "");
        return `
          <button class="bb-tab ${isActive ? "active" : ""}" data-bb-tab-switch="${escapeHtml(tab.id)}" type="button" title="${escapeHtml(rawTitle)}">
            <span class="bb-tab-title">${escapeHtml(label)}</span>
            ${tabs.length > 1 ? `<span class="bb-tab-close" data-bb-tab-close="${escapeHtml(tab.id)}" role="button" aria-label="${tHtml("关闭标签页")}">×</span>` : ""}
          </button>
        `;
      })
      .join("")}
    <button id="bb-tab-new-btn" class="bb-tab-add" type="button" title="${tHtml("新建标签页")}" ${tabs.length >= 8 ? "disabled" : ""}>+</button>
  `;

  container.querySelectorAll<HTMLElement>("[data-bb-tab-close]").forEach((closeBtn) => {
    closeBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const tid = closeBtn.dataset.bbTabClose;
      if (tid) onClose(tid);
    });
  });
  container.querySelectorAll<HTMLElement>("[data-bb-tab-switch]").forEach((tabBtn) => {
    tabBtn.addEventListener("click", () => {
      const tid = tabBtn.dataset.bbTabSwitch;
      if (tid) onSwitch(tid);
    });
  });
  container.querySelector("#bb-tab-new-btn")?.addEventListener("click", onNew);
  return true;
}
