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
import { sidebarAccountName } from "../utils/accountHelpers";
import type {
  BuiltinBrowserRecoverableTab,
  BuiltinBrowserTabInfo,
  ManagerSnapshot,
  MuseBrowserPluginStatus,
  MuseTabActivity,
} from "../types";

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

const ICON_BACK = `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 3.5 5.5 8 10 12.5"/></svg>`;
const ICON_FORWARD = `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 3.5 10.5 8 6 12.5"/></svg>`;
const ICON_LOCK = `<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3.5" y="7" width="9" height="6.5" rx="1.5"/><path d="M5.5 7V5.2a2.5 2.5 0 0 1 5 0V7"/></svg>`;
const ICON_GLOBE = `<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="8" cy="8" r="5.5"/><path d="M2.8 8h10.4M8 2.5a8 8 0 0 1 0 11M8 2.5a8 8 0 0 0 0 11"/></svg>`;
const ICON_MORE = `<svg viewBox="0 0 16 16" width="14" height="14" fill="currentColor" aria-hidden="true"><circle cx="3.5" cy="8" r="1.2"/><circle cx="8" cy="8" r="1.2"/><circle cx="12.5" cy="8" r="1.2"/></svg>`;
const ICON_CHROME = `<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="8" cy="8" r="5.8"/><circle cx="8" cy="8" r="2.2"/><path d="M8 5.8h5.3M6.1 9.1 3.5 4.5M9.9 9.1 7.2 13.7"/></svg>`;
const ICON_TRANSLATE = `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 12 7.2 2.5 11.4 12M4.5 9h5.4M12 10h10m-5-3v3m3 0c-.6 4.9-4.1 8.9-9 11m2-8c1.6 3.7 4.6 6.5 9 8"/></svg>`;
const ICON_CLOSE = `<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><path d="M4.2 4.2 11.8 11.8M11.8 4.2 4.2 11.8"/></svg>`;

export function shouldTriggerBuiltinBrowserControl(
  raw: string,
  autoControlEnabled = true
): {
  matched: boolean;
  cleanText: string;
} {
  const txt = String(raw || "").trim();
  if (!txt) return { matched: false, cleanText: "" };
  if (BB_FORCE_PREFIX_RE.test(txt)) {
    return { matched: true, cleanText: txt.replace(BB_FORCE_PREFIX_RE, "").trim() || txt };
  }
  if (!autoControlEnabled) {
    return { matched: false, cleanText: txt };
  }
  const matched =
    BB_URL_OR_DOMAIN_RE.test(txt) ||
    BB_PAGE_WORD_RE.test(txt) ||
    BB_ACTION_UI_RE.test(txt) ||
    BB_OPEN_SITE_RE.test(txt) ||
    BB_WEB_SEARCH_RE.test(txt) ||
    BB_READ_PAGE_RE.test(txt) ||
    (txt.length <= 24 && BB_SHORT_FOLLOWUP_RE.test(txt));
  if (!matched) return { matched: false, cleanText: txt };
  return { matched: true, cleanText: txt };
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
  museSharing: boolean;
  pluginStatus?: MuseBrowserPluginStatus | null;
  /** Kept for backward compatibility with main.ts; legacy vertical plugin card is retired. */
  pluginPanelOpen: boolean;
  /** Kept for backward compatibility with main.ts; legacy vertical plugin card is retired. */
  pluginBusy: boolean;
  running: boolean;
  paused?: boolean;
  step?: number;
  maxSteps?: number;
  statusText: string;
  statusError: boolean;
  proxyBlockedError?: string | null;
  recoverableTabs?: BuiltinBrowserRecoverableTab[];
  autoControlEnabled?: boolean;
  showAutoControlToggle?: boolean;
}

const activityLabels = {
  create: ["新建标签页", "已建标签页，等待导航"],
  navigate: ["正在加载网页", "已加载网页"],
  read: ["正在读取网页", "已读取网页"],
  click: ["正在点击", "已点击"],
  input: ["正在填写", "已填写"],
  scroll: ["正在滚动", "已滚动"],
  wait: ["等待页面响应", "等待结束"],
  interact: ["正在操作网页", "已执行操作"],
};

export function renderMuseTabActivities(
  state: ManagerSnapshot,
  tabs: BuiltinBrowserTabInfo[],
  status?: MuseBrowserPluginStatus | null,
  now = Date.now()
): string {
  if (!status?.enabled || !status.tabActivities?.length) return "";
  const rows = status.tabActivities.flatMap((item) => {
    const index = tabs.findIndex((tab) => tab.id === item.tabId);
    const owner = state.accounts.find((a) => a.providerId === "muse" && a.uuid === item.accountUuid);
    if (index < 0 || owner?.authState !== "authenticated") return [];
    const phase: MuseTabActivity["phase"] =
      item.phase === "running" && now - item.updatedAtMs >= 30_000 ? "unconfirmed" : item.phase;
    const action = activityLabels[item.action] ?? activityLabels.interact;
    const label =
      phase === "running"
        ? action[0]
        : phase === "created"
          ? activityLabels.create[1]
          : phase === "blank"
            ? "页面仍为空白"
            : phase === "failed"
              ? "操作失败"
              : phase === "unconfirmed"
                ? "结果未确认"
                : action[1];
    const name = sidebarAccountName(owner) || "Muse";
    const actionLabel = t("标签 {0} · {1}", index + 1, t(label));
    const text = `${name} · ${actionLabel}`;
    const stamp = new Date(item.updatedAtMs).toLocaleTimeString([], { hour12: false });
    return [
      {
        item,
        phase,
        html: `<button type="button" class="bb-task ${phase}" data-task-tab="${escapeHtml(item.tabId)}"
          title="${escapeHtml(t("查看标签页 · {0}", text))}"><span class="bb-task-owner">${escapeHtml(name)}</span><span> · ${escapeHtml(actionLabel)}</span><time>${escapeHtml(stamp)}</time></button>`,
      },
    ];
  });
  return rows
    .sort(
      (a, b) =>
        Number(b.phase === "running") - Number(a.phase === "running") ||
        b.item.sequence - a.item.sequence
    )
    .map((row) => row.html)
    .join("");
}

function tabFaviconInitial(tab: BuiltinBrowserTabInfo): string {
  const url = (tab.url || "").trim();
  if (url && url !== "about:blank") {
    try {
      const host = new URL(/^https?:\/\//i.test(url) ? url : `https://${url}`).hostname;
      const bare = host.replace(/^www\./i, "");
      if (bare) return Array.from(bare)[0].toUpperCase();
    } catch {
      // Fall back to title initial.
    }
  }
  const title = (tab.title || "").trim();
  return title ? Array.from(title)[0].toUpperCase() : "";
}

function renderTabStripItemsHtml(
  tabs: BuiltinBrowserTabInfo[],
  activeTabId: string
): string {
  return `
    ${tabs
      .map((tab) => {
        const isActive = tab.id === activeTabId;
        const rawTitle = (tab.title || tab.url || t("新标签页")).trim();
        const label = rawTitle.replace(/^https?:\/\//i, "").replace(/\/$/, "") || t("新标签页");
        const initial = tabFaviconInitial(tab);
        return `
          <button
            class="bb-tab ${isActive ? "active" : ""}"
            data-bb-tab-switch="${escapeHtml(tab.id)}"
            type="button"
            role="tab"
            aria-selected="${isActive ? "true" : "false"}"
            title="${escapeHtml(rawTitle)}"
          >
            <span class="bb-tab-favicon" aria-hidden="true">${
              initial
                ? escapeHtml(initial)
                : `<span class="bb-tab-favicon-dot"></span>`
            }</span>
            <span class="bb-tab-title">${escapeHtml(label)}</span>
            ${
              tabs.length > 1
                ? `<span class="bb-tab-close" data-bb-tab-close="${escapeHtml(tab.id)}" role="button" aria-label="${tHtml("关闭标签页")}">×</span>`
                : ""
            }
          </button>
        `;
      })
      .join("")}
    <button
      id="bb-tab-new-btn"
      class="bb-tab-add"
      type="button"
      title="${tHtml("新建标签页")}"
      aria-label="${tHtml("新建标签页")}"
      ${tabs.length >= 16 ? "disabled" : ""}
    >+</button>
  `;
}

function isSecureUrl(raw: string): boolean {
  return /^https:\/\//i.test(raw.trim());
}

export function renderBuiltinBrowserSidePane(opts: BuiltinBrowserPaneRenderOpts): string {
  const {
    state,
    widthPct,
    urlInput,
    title,
    tabs: rawTabs,
    activeTabId: rawActiveTabId,
    pluginStatus = null,
    running,
    paused = false,
    step = 0,
    maxSteps = 0,
    statusText,
    statusError,
    proxyBlockedError = null,
    recoverableTabs = [],
    autoControlEnabled = true,
    showAutoControlToggle = false,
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
  const proxyLabel =
    proxyMode === "active_account"
      ? t("跟随当前账号")
      : proxyMode === "system"
        ? t("跟随系统")
        : proxyMode;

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
  const secure = isSecureUrl(urlInput);
  const isEmptyPage = !urlInput.trim() || urlInput.trim() === "about:blank";
  const loadingBarStyle = running
    ? progressPct > 0
      ? `width:${progressPct}%;`
      : ""
    : "width:0%;";

  // Retire the bulky legacy vertical "Muse 原生浏览器插件 / lease-vm" card entirely.
  // Surface native real Chrome + official Muse extension via the sleek capsule CTA pill.
  return `
    <div id="bb-split-resizer" class="bb-split-resizer" role="separator" aria-orientation="vertical" title="${tHtml("左右拖拽调整分屏宽度 · 双击恢复 50/50")}"></div>
    <section class="bb-browser-pane" style="flex:0 0 ${widthPct}%;width:${widthPct}%" aria-label="${tHtml("内置浏览器")}">
      <div class="bb-chrome-header">
        <div class="bb-tab-bar" role="tablist" aria-label="${tHtml("浏览器标签页")}">
          <div class="bb-tab-bar-tabs">
            ${renderTabStripItemsHtml(tabs, activeTabId)}
          </div>
          <div class="bb-tab-bar-actions">
            ${running ? `<button id="bb-pause-btn" class="bb-run-pill bb-pause-btn ${paused ? "is-paused" : ""}" type="button">${paused ? tHtml("继续") : tHtml("暂停")}</button>` : ""}
            ${running ? `<button id="bb-stop-btn" class="bb-run-pill is-stop" type="button">${tHtml("停止")}</button>` : ""}
            <button id="bb-close-btn" class="bb-ghost-btn bb-close-btn" type="button" title="${tHtml("收起内置浏览器")}" aria-label="${tHtml("收起内置浏览器")}">${ICON_CLOSE}</button>
          </div>
        </div>

        <header class="bb-toolbar" data-wx-drag="1">
          <div class="bb-nav-group">
            <button id="bb-back-btn" class="bb-ghost-btn" type="button" title="${tHtml("后退")}" aria-label="${tHtml("后退")}">${ICON_BACK}</button>
            <button id="bb-forward-btn" class="bb-ghost-btn" type="button" title="${tHtml("前进")}" aria-label="${tHtml("前进")}">${ICON_FORWARD}</button>
            <button id="bb-reload-btn" class="bb-ghost-btn" type="button" title="${tHtml("刷新")}" aria-label="${tHtml("刷新")}">${ICON_REFRESH}</button>
          </div>

          <div class="bb-url-capsule">
            <span class="bb-url-scheme-icon ${secure ? "is-secure" : ""}" title="${secure ? tHtml("HTTPS 安全连接") : tHtml("网页地址")}" aria-hidden="true">${secure ? ICON_LOCK : ICON_GLOBE}</span>
            <input
              id="bb-url-input"
              class="bb-url-input"
              type="text"
              placeholder="${tHtml("输入网址或搜索词…")}"
              value="${escapeHtml(urlInput)}"
              autocomplete="off"
              spellcheck="false"
            />
            <button
              id="bb-bookmark-btn"
              class="bb-capsule-star ${isBookmarked ? "active" : ""}"
              type="button"
              title="${isBookmarked ? tHtml("取消书签收藏") : tHtml("收藏当前网页到书签栏")}"
              aria-label="${isBookmarked ? tHtml("取消书签收藏") : tHtml("收藏当前网页到书签栏")}"
            >${isBookmarked ? "★" : "☆"}</button>
          </div>

          <div class="bb-page-actions">
            <button
              id="bb-open-chrome-profile-btn"
              class="bb-chrome-cta-pill"
              data-open-chrome-profile="1"
              type="button"
              title="${tHtml("以独立托管真 Chrome 打开（自动挂载账号代理与官方 Muse 插件）")}"
            >
              ${ICON_CHROME}
              <span class="bb-chrome-cta-full">${tHtml("真 Chrome · Muse 插件")}</span>
              <span class="bb-chrome-cta-short">${tHtml("真 Chrome")}</span>
            </button>
            <button id="bb-summarize-btn" class="bb-ghost-btn bb-icon-btn" type="button" title="${tHtml("让当前 AI 总结右侧网页核心内容")}" aria-label="${tHtml("总结网页")}">${ICON_BOLT}</button>
            <button id="bb-save-note-btn" class="bb-ghost-btn bb-icon-btn" type="button" title="${tHtml("剪藏当前网页正文到笔记本")}" aria-label="${tHtml("剪藏到笔记")}">${ICON_NOTEBOOK_SM}</button>

            <details class="bb-more-menu">
              <summary class="bb-ghost-btn bb-icon-btn" title="${tHtml("更多网页工具")}" aria-label="${tHtml("更多网页工具")}">${ICON_MORE}</summary>
              <div class="bb-more-popover" role="menu">
                <button id="bb-translate-btn" class="bb-menu-item" type="button" aria-pressed="false" aria-label="${tHtml("翻译为简体中文")}" title="${tHtml("翻译为简体中文（将本页正文及新增文字发送至 Google）")}">
                  ${ICON_TRANSLATE}
                  <span>${tHtml("翻译为简体中文")}</span>
                </button>
                <button id="bb-handoff-mobile-btn" class="bb-menu-item" type="button" title="${tHtml("发送到手机继续阅读（置顶跨端接力笔记）")}">
                  ${ICON_EXPORT}
                  <span>${tHtml("发送到手机继续读")}</span>
                </button>
                <button id="bb-share-group-btn" class="bb-menu-item" type="button" title="${tHtml("一键分享当前网页到群聊")}">
                  ${ICON_GROUP}
                  <span>${tHtml("分享网页到群聊")}</span>
                </button>
                <button id="bb-monitor-btn" class="bb-menu-item" type="button" title="${tHtml("定时巡检网页内容变化并提醒")}">
                  ${ICON_HISTORY}
                  <span>${tHtml("定时巡检变化")}</span>
                </button>
                <button id="bb-proxy-btn" class="bb-menu-item bb-proxy-btn ${proxyCustomActive ? "active" : ""}" type="button" title="${tHtml("切换内置浏览器代理（当前：{0}）", escapeHtml(proxyLabel))}">
                  ${ICON_PROXY_STATUS}
                  <span>${tHtml("代理：{0}", escapeHtml(proxyLabel))}</span>
                </button>
                ${
                  showAutoControlToggle
                    ? `<button id="bb-auto-control-btn" class="bb-menu-item bb-direct-toggle ${autoControlEnabled ? "active" : ""}" type="button" title="${autoControlEnabled ? tHtml("关闭后仅响应 /web 或 /browser 指令，普通聊天不再自动控页") : tHtml("已关闭自动控页（仍可使用 /web 或 /browser 指令）")}">
                        <span class="bb-menu-dot ${autoControlEnabled ? "ok" : ""}" aria-hidden="true"></span>
                        <span>${autoControlEnabled ? tHtml("自动控页 · 开") : tHtml("自动控页 · 关")}</span>
                      </button>`
                    : ""
                }
              </div>
            </details>
          </div>
        </header>

        <div class="bb-top-loading-track" aria-hidden="true">
          <div class="bb-top-loading-bar ${running ? (progressPct > 0 ? "is-determinate" : "is-indeterminate") : ""}" style="${loadingBarStyle}"></div>
        </div>
      </div>

      <div class="bb-task-strip" role="status" aria-live="polite">${renderMuseTabActivities(state, rawTabs, pluginStatus)}</div>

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

      ${
        proxyBlockedError
          ? `<div class="bb-proxy-blocked-banner" role="alert">
               <span class="bb-proxy-blocked-text">${escapeHtml(proxyBlockedError)}</span>
               <button id="bb-proxy-fix-btn" class="mini-btn" type="button">${tHtml("检查代理")}</button>
             </div>`
          : ""
      }

      ${
        recoverableTabs.length > 0
          ? `<div class="bb-recoverable-bar">
               <span class="bb-recoverable-label">${tHtml("部分标签恢复失败（{0}）：", recoverableTabs.length)}</span>
               <div class="bb-recoverable-list">
                 ${recoverableTabs
                   .map(
                     (rt) => `
                       <div class="bb-recoverable-item" title="${escapeHtml(rt.error || rt.url)}">
                         <span class="bb-recoverable-title">${escapeHtml((rt.title || rt.url || rt.id).replace(/^https?:\/\//i, ""))}</span>
                         <button class="mini-btn" data-bb-rec-retry="${escapeHtml(rt.id)}" type="button">${tHtml("重试")}</button>
                         <button class="bb-status-dismiss" data-bb-rec-dismiss="${escapeHtml(rt.id)}" type="button" title="${tHtml("忽略")}">×</button>
                       </div>
                     `
                   )
                   .join("")}
               </div>
             </div>`
          : ""
      }

      <div id="builtin-browser-mount-hole" class="bb-mount-hole ${isEmptyPage ? "is-empty" : ""}">
        <div class="bb-empty-state" aria-hidden="true">
          <div class="bb-empty-icon">${ICON_GLOBE}</div>
          <div class="bb-empty-title">${tHtml("分屏浏览，边看边问")}</div>
          <div class="bb-empty-sub">${tHtml("输入网址或搜索词立即打开，或点击右上角「真 Chrome」配合官方 Muse 插件使用。")}</div>
        </div>
      </div>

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

  // Keep ultra-thin top loading progress indicator synced even before bar toggle returns.
  const topBar = pane.querySelector<HTMLElement>(".bb-top-loading-bar");
  if (topBar) {
    if (running) {
      if (progressPct > 0) {
        const clamped = Math.max(4, Math.min(100, Math.round(progressPct)));
        topBar.classList.remove("is-indeterminate");
        topBar.classList.add("is-determinate");
        topBar.style.width = `${clamped}%`;
      } else {
        topBar.classList.remove("is-determinate");
        topBar.classList.add("is-indeterminate");
        topBar.style.width = "";
      }
    } else {
      topBar.classList.remove("is-indeterminate", "is-determinate");
      topBar.style.width = "0%";
    }
  }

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
        pauseBtn.className = `bb-run-pill bb-pause-btn${paused ? " is-paused" : ""}`;
        pauseBtn.type = "button";
        pauseBtn.textContent = paused ? t("继续") : t("暂停");
        pauseBtn.addEventListener("click", onTogglePause);
        const stopAnchor =
          actions.querySelector("#bb-stop-btn") ?? actions.querySelector("#bb-close-btn");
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
      stopBtn.className = "bb-run-pill is-stop";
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

  container.innerHTML = renderTabStripItemsHtml(tabs, activeTabId);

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
