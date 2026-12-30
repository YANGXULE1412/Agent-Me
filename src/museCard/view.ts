import { detailHints, quotaLevel, showFlag } from "./details";
import { resetCountdown } from "./reset";
import { portraitTheme } from "./theme";
import { conversation, type CardService } from "./conversation";
import { isCached, promote, reconcileSlots, type CardSession, type CardSnapshot } from "./model";

type CardAction = "open" | "drag" | "hide" | "pin" | "unpin" | "ready" | "collapse" | "expand" | "viewed";
type Dispatch = (action: CardAction, uuid?: string, unreadVersion?: string) => Promise<void>;

const icon = (path: string, name = "") => `<svg class="${name}" aria-hidden="true" viewBox="0 0 24 24" fill="none"
 stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${path}</svg>`;
const arrow = icon('<path d="M6 18 18 6M6 6h12v12"/>');
const avatarHTML = '<span class="face" aria-hidden="true"></span><span class="unread" aria-hidden="true" hidden></span>';
const collapse = icon('<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16m7-11-3 3 3 3"/>');
const more = icon('<path d="m6 9 6 6 6-6"/>');
const pin = icon('<path d="M8 3h8m-7 0v6l-4 5v1h14v-1l-4-5V3m-3 12v6"/>');
const close = icon('<path d="m6 6 12 12M6 18 18 6"/>');
const clock = icon('<path d="M3 5v5h5"/><path d="M3.5 10A9 9 0 1 1 5 18M12 7v5l3 2"/>');
const node = icon('<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/>', "globe");
const gauge = icon(`<circle class="rim" cx="12" cy="12" r="8.75"/>
  <circle class="remaining" cx="12" cy="12" r="8.75" pathLength="100" transform="rotate(-90 12 12)"/>
  <path class="zero-mark" d="M9 12h6"/>
  <path class="infinity" d="M12 12C8 4 2 6 2 12s6 8 10 0 10-6 10 0-6 8-10 0Z"/>`, "gauge");

function label(el: HTMLElement, text: string) {
  el.title = text;
  el.setAttribute("aria-label", text);
}

function unread(s?: CardSession) {
  const n = s?.unread ?? 0;
  return Number.isSafeInteger(n) && n > 0 ? n : 0;
}

function unreadText(item?: CardSession) {
  const count = unread(item);
  return count > 99 ? "99+" : count ? String(count) : "";
}

function tone(s: CardSession) {
  if (s.offline || s.value === "—") return "muted";
  if (s.percent === 0) return "empty";
  if (s.percent !== null && s.percent <= 25) return "low";
  return "normal";
}

function shortAmount({ value, percent }: CardSession) {
  if (value === "Sign in again") return "Login";
  if (percent !== null && value.endsWith("%") && value.length > 4) {
    return percent > 0 && percent < 1 ? "<1%" : Math.floor(percent) + "%";
  }
  const number = value.replace(/,/g, "");
  if (!/^\d+(?:\.\d+)?$/.test(number)) return value;
  if (number.length <= 4) return number;
  const balance = Number(number);
  // Round a big balance down. Keep the original exact figure on hover.
  for (const [divisor, suffix] of [[1e9, "B"], [1e6, "M"], [1e3, "k"]] as const) {
    if (balance >= divisor) return Math.floor(balance / divisor) + suffix;
  }
  return balance > 0 && balance < 1 ? "<1" : String(Math.floor(balance));
}

function portrait(face: HTMLElement, s: CardSession) {
  const initial = Array.from(s.name)[0]?.toUpperCase() ?? "M";
  const existing = face.querySelector("img");
  if (s.avatar && existing?.getAttribute("src") === s.avatar) return;
  face.replaceChildren(initial);
  if (!s.avatar) return;
  const image = new Image();
  image.alt = "";
  image.draggable = false;
  image.onerror = () => {
    if (image.parentElement === face) face.replaceChildren(initial);
  };
  image.src = s.avatar;
  face.replaceChildren(image);
}

function movePortrait(face: HTMLElement, before: DOMRect) {
  const after = face.getBoundingClientRect();
  if (!after.width || !before.width) return;
  // Animate a copy outside the scrolling list so the portrait isn't clipped.
  const copy = face.cloneNode(true) as HTMLElement;
  copy.classList.add("flying-face");
  Object.assign(copy.style, {
    width: after.width + "px", height: after.height + "px",
    left: after.left + "px", top: after.top + "px",
    fontSize: getComputedStyle(face).fontSize, background: getComputedStyle(face).background,
  });
  document.body.append(copy);
  face.style.visibility = "hidden";
  const anim = copy.animate([
    { transform: `translate(${before.left-after.left}px,${before.top-after.top}px) scale(${before.width/after.width})` },
    { transform: "none" },
  ], { duration: 280, easing: "cubic-bezier(.2,.74,.24,1)" });
  const finish = () => { copy.remove(); face.style.visibility = ""; };
  anim.onfinish = anim.oncancel = finish;
  return () => { anim.onfinish = anim.oncancel = null; anim.cancel(); finish(); };
}

const microphone = icon('<rect x="8" y="2.5" width="8" height="13" rx="4"/><path d="M4.5 11a7.5 7.5 0 1 0 15 0M12 19v3"/>');
const refresh = icon('<path d="M20 5v5h-5M4 19v-5h5M19.5 10a7.8 7.8 0 0 0-14-3M4.5 14a7.8 7.8 0 0 0 14 3"/>');

export function mountCard(root: HTMLElement, dispatch: Dispatch, service: CardService, logo = "/logos/muse.png") {
  root.classList.add("muse-card");
  root.innerHTML = `
    <header>
      <div class="drag"><img alt="" draggable="false"/><span class="brand">Muse</span>
        <b class="selected-name"></b><span class="subject"></span><time class="last-time"></time></div>
      <button type="button" class="refresh">${refresh}</button>
      <button type="button" class="collapse">${collapse}</button>
      <button type="button" class="pin" aria-pressed="false">${pin}</button>
      <button type="button" class="close">${close}</button>
    </header>
    <section class="chat" hidden>
      <div class="feed" role="region" tabindex="0"></div>
      <button type="button" class="jump" hidden></button>
      <div class="quick">
        <button type="button" class="mic" disabled aria-pressed="false">
          <span class="mic-on">${microphone}</span><span class="mic-off">${close}</span>
          <span class="mic-label"></span>
        </button>
        <span class="voice-hint" role="status"></span>
        <div class="send-mode" role="group" hidden>
          <button type="button" class="instant"></button>
          <button type="button" class="confirm"></button>
        </div>
        <div class="read-nav" hidden>
          <button type="button" class="read-jump" hidden></button>
          <button type="button" class="read-more" hidden></button>
        </div>
      </div>
      <section class="review" hidden>
        <div class="review-body" tabindex="0">
          <div class="recipient"></div>
          <div class="review-text"></div>
        </div>
        <div class="review-actions">
          <button type="button" class="discard"></button>
          <button type="button" class="send"></button>
        </div>
      </section>
    </section>
    <div class="empty"><strong>…</strong><button type="button" hidden></button></div>
    <div class="content" hidden>
      <button type="button" class="hero">
        <span class="sky" aria-hidden="true"><i></i><i></i><i></i></span>
        ${avatarHTML}
        <span class="caption"><b></b>${arrow}</span>
      </button>
      <div class="body">
        <nav class="others"></nav>
        <section class="details" aria-live="polite" aria-atomic="true">
          <div class="quota" role="group">
            <div class="label"><span></span><small class="cached" hidden></small></div>
            <strong class="amount"></strong>
            <div class="track" aria-hidden="true"><i></i>${gauge}</div>
          </div>
          <div class="reset" role="group"><div class="label">${clock}<span></span></div><strong></strong></div>
          <div class="node" role="group"><div class="label">${node}<img class="region-flag" alt="" draggable="false" hidden><span></span></div><strong></strong></div>
        </section>
      </div>
      <button type="button" class="more" hidden>${more}</button>
    </div>
    <div class="feedback" role="status" hidden></div>`;
  const get = <T extends HTMLElement = HTMLElement>(selector: string) => root.querySelector<T>(selector)!;
  get<HTMLImageElement>(".drag img").src = logo;
  const hints = detailHints(root);
  const content = get(".content");
  const empty = get(".empty");
  const emptyButton = get<HTMLButtonElement>(".empty button");
  const hero = get<HTMLButtonElement>(".hero");
  const large = get(".hero .face");
  const syncTheme = portraitTheme(root);
  const pinButton = get<HTMLButtonElement>(".pin");
  const collapseButton = get<HTMLButtonElement>(".collapse");
  const moreButton = get<HTMLButtonElement>(".more");
  const nav = get("nav");
  // Measure the list itself, excluding padding and the main portrait. Each
  // additional complete 30pt row makes another session reachable at a glance.
  new ResizeObserver(([entry]) => {
    const capacity = Math.max(3, Math.floor(entry.contentRect.height / 30));
    nav.style.setProperty("--capacity", String(capacity));
  }).observe(nav);
  const note = get(".feedback");
  let selected: string[] = [];
  let sessions = new Map<string, CardSession>();
  let english = document.documentElement.lang === "en";
  let pinned = false;
  // A reload can happen while the native window still has its folded size.
  let collapsed = root.clientWidth > 0 && root.clientWidth < 100;
  let resizing = false;
  root.classList.toggle("collapsed", collapsed);
  let anims: Array<(() => void) | undefined> = [];
  let timer: number | undefined;
  const say = (zh: string, en: string) => english ? en : zh;
  function feedback(text: string) {
    note.textContent = text;
    note.hidden = false;
    window.clearTimeout(timer);
    timer = window.setTimeout(() => { note.hidden = true; }, 2300);
  }
  const chat = conversation(root, service, say, feedback, portrait);
  async function action(...args: Parameters<Dispatch>) {
    const [kind] = args;
    if (kind === "open" || kind === "hide") {
      hints.dismiss();
      chat.cancelInput();
    }
    try {
      await dispatch(...args);
      return true;
    } catch {
      feedback(say("操作失败，请重试", "Try again"));
      return false;
    }
  }
  function buttons() {
    label(collapseButton, say("收起为置顶头像栏", "Collapse to always-on-top portraits"));
    label(pinButton, pinned ? say("取消置顶", "Unpin") : say("窗口置顶", "Keep on top"));
    pinButton.setAttribute("aria-pressed", String(pinned));
    label(get(".close"), say("关闭卡片", "Close card"));
    get(".drag").title = say("拖动卡片", "Drag card");
  }
  buttons();
  get(".drag").onmousedown = (e) => {
    if (e.button === 0) { e.preventDefault(); void action("drag"); }
  };
  get(".close").onclick = () => void action("hide");
  pinButton.onclick = async () => {
    if (collapsed || resizing) return;
    pinButton.disabled = true;
    if (await action(pinned ? "unpin" : "pin")) pinned = !pinned;
    pinButton.disabled = false;
    buttons();
  };
  // Speech can finish while the user is still pressing the button. Revoke
  // the recording ticket immediately and consume the corresponding click.
  let skipCollapseClick = false;
  collapseButton.onpointerdown = event => {
    if (event.button === 0) skipCollapseClick = !chat.canCollapse();
  };
  collapseButton.onpointercancel = () => { skipCollapseClick = false; };
  collapseButton.onkeydown = event => {
    if (event.key !== " " && event.key !== "Enter") return;
    skipCollapseClick = false;
    if (event.repeat || !chat.canCollapse()) event.preventDefault();
  };
  collapseButton.onclick = async () => {
    if (skipCollapseClick) { skipCollapseClick = false; return; }
    if (collapsed || resizing || pinButton.disabled || !chat.canCollapse()) return;
    resizing = true;
    stopMotion();
    note.hidden = true;
    collapsed = true;
    root.classList.add("collapsed");
    // Deselect now to invalidate late history and cancel every poll/prewarm
    // before native resizing or focus changes can trigger another request.
    refreshAge();
    nav.scrollTop = 0;
    showMore();
    if (!await action("collapse")) expand();
    resizing = false;
  };
  function expand(uuid?: string) {
    if (!collapsed) return;
    collapsed = false;
    root.classList.remove("collapsed");
    if (uuid) selected = promote(selected, uuid);
    measure();
    refreshAge(uuid);
  }
  async function requestExpand(uuid?: string) {
    if (resizing) return;
    resizing = true;
    const keyboard = content.querySelector("button:focus-visible");
    note.hidden = true;
    if (await action("expand")) {
      expand(uuid);
      if (keyboard) get(".feed").focus({preventScroll:true});
    }
    resizing = false;
  }
  hero.onclick = () => {
    if (collapsed) void requestExpand(selected[0]);
    else if (selected[0]) void action("open", selected[0]);
  };
  content.onclick = event => {
    if (collapsed && event.target === content) void requestExpand();
  };
  root.ownerDocument.addEventListener("keydown", e => {
    if (e.key !== "Escape" || root.hidden || e.repeat) return;
    const dismissed = hints.dismiss();
    if (!chat.cancelInput() && !dismissed) void action("hide");
  });

  function stopMotion() {
    hints.dismiss();
    anims.forEach(stop => stop?.());
    anims = [];
  }
  function select(index: number) {
    if (!selected[index]) return;
    if (collapsed) { void requestExpand(selected[index]); return; }
    note.hidden = true;
    stopMotion();
    const small = nav.children[index - 1].querySelector<HTMLElement>(".face")!;
    const from = small.getBoundingClientRect();
    const to = large.getBoundingClientRect();
    selected = promote(selected, selected[index]);
    render();
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      anims = [movePortrait(large, from), movePortrait(small, to)];
    }
  }
  let tick: number | undefined;
  const firstSeen = new Map<string, number>();
  function updateCountdown() {
    window.clearTimeout(tick);
    if (collapsed) return;
    const s = sessions.get(selected[0]);
    if (!s) return;
    const now = Date.now();
    const {text, brief, next} = resetCountdown({
      reset: s.reset, resetAt: s.resetAt, observedAt: s.observedAt ?? firstSeen.get(s.uuid) ?? now,
    }, now, english);
    const display = get(".reset strong");
    const value = (root.classList.contains("compact") && brief) || text;
    display.classList.toggle("wide-date", value.length >= 4);
    if (display.textContent !== value) {
      const parts = /^([<≈]?)(\d+)([DH])$/.exec(value);
      if (parts) {
        const prefix = document.createElement("span"), unit = document.createElement("span");
        prefix.className = "bound";
        prefix.textContent = parts[1];
        unit.className = "unit";
        unit.textContent = parts[3];
        display.replaceChildren(prefix, parts[2], unit);
      } else display.textContent = value;
    }
    const exact = s.resetAt ? new Date(s.resetAt).toLocaleString(english ? "en-US" : "zh-CN", {
      year:"numeric", month:"numeric", day:"numeric", hour:"2-digit", minute:"2-digit", hour12:false,
    }) : s.reset;
    const countdown = text.replace(/^0D(?=\d+H$)/, "");
    hints.set(get(".reset"), get(".reset .label span").textContent!, countdown, exact === text || exact === "—" ? "" : exact);
    // Only the selected account needs a timer. No extra network or IPC traffic.
    if (Number.isFinite(next)) tick = window.setTimeout(updateCountdown, Math.max(50,next-now+20));
  }
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) updateCountdown();
    else hints.dismiss();
  });
  function foldedLabel(button: HTMLButtonElement, item?: CardSession) {
    const n = unreadText(item);
    const badge = button.querySelector<HTMLElement>(".unread")!;
    badge.hidden = !n;
    badge.textContent = n;
    label(button, [say("展开卡片", "Expand card"), item?.name,
      n ? say(n + " 条未读", n + " unread") : ""].filter(Boolean).join(" · "));
  }

  function showMore() {
    const count = selected.length - 1;
    moreButton.hidden = !collapsed || count <= 3;
    if (moreButton.hidden) return;
    const row = nav.clientHeight / 3;
    const top = row ? Math.round(nav.scrollTop / row) : 0;
    let outside = selected.findIndex((id, i) => i > top + 3 && unread(sessions.get(id)));
    if (outside < 0) outside = selected.findIndex((id, i) => i > 0 && i <= top && unread(sessions.get(id)));
    const target = outside > 0 ? sessions.get(selected[outside]) : undefined;
    const next = outside > 0 ? outside - 1 : top + 3 >= count ? 0 : top + 3;
    moreButton.classList.toggle("above", next < top);
    moreButton.classList.toggle("has-unread", !!target);
    label(moreButton, target
      ? say("定位未读 · ", "Show unread · ") + target.name + " · " + unreadText(target)
      : next ? say("更多会话", "More sessions") : say("回到顶部", "Back to top"));
    moreButton.onclick = () => { nav.scrollTop = row * next; showMore(); };
  }
  nav.onscroll = showMore;

  function render(opened?: string) {
    const s = sessions.get(selected[0]);
    const compact = root.classList.contains("compact");
    root.classList.toggle("single", selected.length < 2);
    get(".selected-name").textContent = s?.name ?? "Muse";
    empty.hidden = collapsed || Boolean(s);
    content.hidden = !collapsed && !s;
    get(".chat").hidden = get(".refresh").hidden = collapsed || !s;
    get(".feed").setAttribute("aria-label", say("最新消息", "Recent messages"));
    const version = s?.unreadVersion;
    chat.select(collapsed ? undefined : s, english, opened && opened === s?.uuid && unread(s) && version ? () => {
      if (sessions.get(opened)?.unreadVersion === version) void action("viewed", opened, version);
    } : undefined);
    if (collapsed) {
      window.clearTimeout(tick);
      if (s) portrait(large, s);
      else large.replaceChildren("M");
      syncTheme(large.querySelector("img"));
      foldedLabel(hero, s);
      renderPeers();
      return;
    }
    moreButton.hidden = true;
    if (!s) {
      window.clearTimeout(tick);
      get(".empty strong").textContent = say("暂无 Muse 会话", "No Muse sessions");
      emptyButton.hidden = false;
      emptyButton.textContent = say("打开 AgentMe", "Open AgentMe");
      emptyButton.onclick = () => void action("open");
      nav.replaceChildren();
      large.replaceChildren();
      syncTheme(null);
      get(".caption b").textContent = "";
      return;
    }
    portrait(large, s);
    syncTheme(large.querySelector("img"));
    get(".caption b").textContent = s.name;
    label(hero, say("进入会话 · ", "Open session · ") + s.name);
    const cached = isCached(s);
    get(".quota").classList.toggle("stale", cached);
    const cache = get(".cached");
    cache.hidden = !cached;
    cache.textContent = say("缓存", "Cached");
    cache.title = s.observedAt ? new Date(s.observedAt).toLocaleString(english ? "en" : "zh-CN") : say("更新时间未知", "Update time unknown");
    const quota = get(".quota");
    quota.dataset.tone = tone(s);
    get(".details").setAttribute("aria-label", s.name + say(" 的会话信息", " · session details"));
    const quotaLabel = s.extra ? say("额外剩余", "Extra left") : say("剩余额度", "Quota left");
    get(".quota .label span").textContent = quotaLabel;
    const amount = get(".amount");
    const balance = shortAmount(s);
    if (amount.textContent !== balance) {
      if (balance.endsWith("%")) {
        const percent = document.createElement("span");
        percent.className = "unit";
        percent.textContent = "%";
        amount.replaceChildren(balance.slice(0,-1), percent);
      } else amount.textContent = balance;
    }
    amount.classList.toggle("wide-value", amount.textContent.length >= 4);
    amount.classList.toggle("is-text", !s.value.endsWith("%") && s.value !== "∞" && s.value !== "—");
    hints.set(quota, quotaLabel, s.value, cached ? cache.textContent + " · " + cache.title : "");
    const level = quotaLevel(s);
    quota.dataset.level = level;
    const track = get(".track");
    track.hidden = !compact && (level === "unknown" || level === "unlimited");
    const remaining = Math.max(0, Math.min(100, s.percent || 0));
    get(".track i").style.width = remaining + "%";
    get(".track .remaining").setAttribute("stroke-dasharray", remaining + " 100");
    get(".reset .label span").textContent = s.extra ? say("周额度重置", "Plan reset") : say("重置", "Resets");
    get(".node .label span").textContent = say("节点", "Node");
    updateCountdown();
    hints.set(get(".node"), get(".node .label span").textContent!, s.node);
    get(".node strong").textContent = s.node;
    if (compact) showFlag(get<HTMLImageElement>(".region-flag"), s.node);
    renderPeers();
  }
  function renderPeers() {
    const count = Math.max(0, selected.length - 1);
    nav.hidden = selected.length < 2;
    nav.classList.toggle("packed", selected.length > 3);
    nav.style.setProperty("--peers", String(count));
    nav.setAttribute("aria-label", say("其他会话", "Other sessions"));
    while (nav.children.length > count) nav.lastElementChild?.remove();
    for (let i = 1; i < selected.length; i++) {
      const item = sessions.get(selected[i])!;
      let row = nav.children[i - 1] as HTMLButtonElement | undefined;
      if (!row) {
        row = document.createElement("button");
        row.type = "button";
        row.innerHTML = avatarHTML + '<span class="mini" aria-hidden="true"><i></i></span>';
        row.onclick = () => select(i);
        nav.append(row);
      }
      portrait(row.querySelector<HTMLElement>(".face")!, item);
      if (collapsed) {
        foldedLabel(row, item);
        continue;
      }
      row.dataset.tone = tone(item);
      const stale = isCached(item);
      const hint = [item.name, item.extra ? say("额外", "Extra") : "", item.value, stale ? say("缓存", "Cached") : ""].filter(Boolean).join(" · ");
      label(row, say("查看 ", "Preview ") + hint);
      row.classList.toggle("stale", stale);
      const bar = row.querySelector<HTMLElement>(".mini")!;
      bar.classList.toggle("unknown", item.percent === null && item.value !== "∞");
      bar.classList.toggle("unlimited", item.value === "∞");
      bar.querySelector("i")!.style.width = (item.percent ?? 0) + "%";
    }
    showMore();
  }
  function measure() {
    const old = root.classList.contains("compact");
    root.classList.toggle("short", root.clientHeight < 184);
    return root.classList.toggle("compact", root.clientWidth < 600 || root.clientHeight < 365) !== old;
  }
  function fit() {
    if (!root.clientWidth || !root.clientHeight) return;
    if (collapsed) { showMore(); return; }
    if (measure()) {
      stopMotion();
      if (selected.length) render();
      chat.resize();
    } else {
      chat.keepReadingPosition();
    }
  }
  fit();
  new ResizeObserver(fit).observe(root);
  // Only repaint when a live sample becomes stale, even if the manager is hidden.
  let nextExpiry: number | undefined;
  function refreshAge(opened?: string) {
    window.clearTimeout(nextExpiry);
    render(opened);
    if (collapsed) return;
    let next = Infinity;
    const now = Date.now();
    for (const s of sessions.values()) {
      if (s.observedAt && !isCached(s, now) && s.observedAt + 900000 > now)
        next = Math.min(next, s.observedAt + 900000);
    }
    if (Number.isFinite(next)) nextExpiry = window.setTimeout(refreshAge, next - now + 10);
  }
  return {
    expand,
    update(data: CardSnapshot) {
      english = data.language === "en";
      root.lang = data.language;
      root.dataset.theme = data.theme;
      buttons();
      // Some older saved accounts lack an observation time. Anchor relative
      // descriptions once instead of restarting them with every snapshot.
      for (const item of data.sessions) {
        if (item.observedAt || item.resetAt) firstSeen.delete(item.uuid);
        else if (!firstSeen.has(item.uuid) || sessions.get(item.uuid)?.reset !== item.reset)
          firstSeen.set(item.uuid, Date.now());
      }
      sessions = new Map(data.sessions.map(s => [s.uuid, s]));
      for (const uuid of firstSeen.keys()) if (!sessions.has(uuid)) firstSeen.delete(uuid);
      const slots = reconcileSlots(selected, data);
      const next = data.widgetTarget ? promote(slots, data.widgetTarget) : slots;
      const reopen = !collapsed && data.widgetTarget && data.widgetTarget === selected[0];
      if (next[0] !== selected[0]) stopMotion();
      selected = next;
      if (collapsed && data.widgetTarget) {
        expand(); // The promotion above does not acknowledge a hidden message.
        return;
      }
      refreshAge();
      if (reopen) chat.refresh();
    },
    invalidate: chat.invalidate,
    listening: chat.listening,
    unavailable() {
      get(".empty strong").textContent = say("暂时无法连接主窗口", "Manager unavailable");
      emptyButton.hidden = false;
      emptyButton.textContent = say("重试", "Try again");
      emptyButton.onclick = () => location.reload();
    },
    feedback,
  };
}
