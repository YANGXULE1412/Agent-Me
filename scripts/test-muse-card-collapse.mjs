// Real card entry point, with an isolated in-memory Tauri bridge and no accounts.
import { build } from "vite";
import { runCardFixture } from "./muse-card-browser.mjs";

function fixture() {
  const events = new Map();
  const calls = [];
  const sessions = ["小芽", "橘子", "阿蓝", "桃桃", "青团", "芋圆"].map((name, i) => ({
    uuid: String(i), name, avatar: null, unread: [2, 12, undefined, 0, 100, 0][i],
    unreadVersion: String(i).padStart(32, "0"),
    value: "60%", percent: 60, reset: "—", node: "日本", observedAt: Date.now(), offline: false,
  }));
  const state = { language: "zh-CN", theme: "light", sessions, activeUuid: "0" };
  const emit = (event, payload) => events.get("muse-card-" + event)({payload});
  const resize = collapsed => Object.assign(document.querySelector("main").style,
    collapsed ? {width: "60px", height: "184px"} : {width: "344px", height: "164px"});
  const history = uuid => ({uuid, source: "direct", revision: "v1", topic: "周末", messages: [
    {role: "assistant", status: "done", content: "去哪儿？\nA. 花园\nB. 书店"},
  ]});
  const api = { calls, state, emit, resize, read: history, history };
  window.__TAURI_INTERNALS__ = {
    transformCallback: callback => callback,
    async invoke(command, args) {
      if (command === "plugin:event|listen") return events.set(args.event, args.handler);
      const key = args.action || command;
      calls.push([key, args.uuid, args.unreadVersion]);
      if (key === api.fail) throw new Error("fake failure");
      if (key === "ready") emit("state", state);
      if (key === "collapse" || key === "expand") resize(key === "collapse");
      if (key === "read_muse_card_history") return api.read(args.uuid);
      if (key === "dictate_muse_card") return new Promise(resolve => { api.finish = resolve; });
      if (key === "send_muse_card_reply") return new Promise(resolve => { api.sent = resolve; });
    },
  };
  return api;
}

async function test(api) {
  let checks = 0;
  function check(ok, name) {
    if (!ok) throw Error(name);
    checks++;
  }
  const wait = (ms = 0) => new Promise(done => setTimeout(done, ms));
  const find = selector => document.querySelector(selector);
  const click = async selector => { find(selector).click(); await wait(); };
  const visible = selector => Boolean(find(selector)?.offsetHeight);
  const calls = key => api.calls.filter(([name]) => name === key).map(([, uuid]) => uuid);
  const reads = () => calls("read_muse_card_history");
  const paused = () => find("main").classList.contains("collapsed");
  const nav = find("nav");
  const current = () => find(".selected-name").textContent;
  const { state, emit } = api;
  await wait();
  check(visible(".collapse") && visible(".choice"), "missing collapse button on expanded card");
  check(find(".drag").offsetWidth > 100 && find(".chat").offsetWidth === 286, "preserve drag and chat widths");
  await click(".pin");
  const oldChoice = find(".choice");
  await click(".collapse");
  check(paused() && calls("collapse").length === 1 && !visible(".chat") && !visible(".details")
    && !visible(".mini") && !visible(".pin") && !visible(".close"), "avatars only");
  check(find(".drag").offsetHeight >= 12 && find(".hero .face").offsetWidth > find("nav .face").offsetWidth, "drag grip and larger main avatar");
  check(find(".hero .unread").textContent === "2" && find("nav .unread").textContent === "12"
    && !visible("nav button:nth-child(3) .unread") && !visible("nav button:nth-child(2) .unread"), "use only positive unread counts");
  check(visible(".more") && find(".more").title.includes("未读")
    && find(".more").getBoundingClientRect().bottom <= find("main").getBoundingClientRect().bottom, "offscreen unread hint fits inside the card");
  const visibleRows = () => [...nav.children].filter(row => {
    const r = row.getBoundingClientRect(), n = nav.getBoundingClientRect();
    return r.top >= n.top - .5 && r.bottom <= n.bottom + .5 && r.width > 0;
  });
  check(visibleRows().length === 3 && visibleRows()[0] === nav.firstElementChild, "three whole alternate avatars");
  emit("state", {...state, sessions: state.sessions.slice(0, 1)});
  const solo = find(".hero").getBoundingClientRect();
  check(!visible("nav") && Math.abs(solo.top + solo.height / 2 - 92) < 5, "center a single portrait");
  await click(".content");
  check(!paused() && current() === "小芽" && !calls("viewed").length, "blank space expands without acknowledging a reply");
  await click(".collapse");
  emit("state", state);
  await click(".more");
  check(visibleRows().length === 3 && visibleRows().includes(nav.children[3])
    && nav.children[3].title.includes("99+") && nav.children[3].querySelector(".unread").textContent === "99+", "locate hidden unread without claiming an exact count above the cap");
  const before = api.calls.length;
  oldChoice.click();
  find(".mic").click();
  find(".refresh").click();
  emit("history-changed", "0");
  emit("state", {...state, theme:"dark"});
  window.dispatchEvent(new Event("focus"));
  document.dispatchEvent(new Event("visibilitychange"));
  await wait(210);
  check(api.calls.length === before && !visible(".bubble"), "no hidden reads, sends, prewarming or recording");
  await click("nav button:nth-child(4)");
  check(!paused() && current() === "青团" && reads().at(-1) === "4" && !calls("open").length
    && calls("expand").length === 2 && calls("viewed").join() === "4", "expand only selected session and mark that read");
  check(find(".pin").getAttribute("aria-pressed") === "true", "keep previous pin on expansion");
  await click(".hero");
  check(calls("open").join() === "4", "expanded hero opens manager");

  api.read = uuid => ({uuid, source: "unloaded", messages: []});
  await click(".collapse");
  await click(".hero");
  check(!paused() && calls("viewed").length === 1 && calls("open").length === 1, "unloaded hero expands without marking read");
  await click(".collapse");
  await wait(450);
  check(!calls("prewarm_muse_card").length, "cancel delayed prewarm");
  api.read = api.history;
  for (const order of ["before", "after"]) {
    const widgetTarget = order === "before" ? "2" : "3";
    const count = calls("expand").length;
    const readStart = reads().length;
    if (order === "before") emit("state", {...state, widgetTarget});
    api.resize(false);
    // A widget waits for the targeted snapshot. Only tray / regular
    // reopen events perform a separate, untargeted expansion.
    if (order === "after") emit("state", {...state, widgetTarget});
    await wait();
    check(!paused() && current() === state.sessions[widgetTarget].name && calls("expand").length === count
      && calls("viewed").length === 1, "external expand and selection " + order);
    check(reads().slice(readStart).length > 0 && reads().slice(readStart).every(id => id === widgetTarget),
      "never request a previous session during widget expansion");
    if (order === "before") await click(".collapse");
  }
  await click(".mic");
  await click(".collapse");
  api.finish("迟到的录音");
  await wait();
  check(!paused() && calls("cancel_muse_card_dictation").length === 1 && !calls("send_muse_card_reply").length,
    "recording cancellation cannot send");
  await click(".confirm");
  await click(".mic");
  api.finish("待确认内容");
  await wait();
  await click(".collapse");
  check(!paused() && visible(".review") && find(".review-text").textContent === "待确认内容", "preserve pending transcript");
  await click(".send");
  await click(".collapse");
  check(!paused() && calls("send_muse_card_reply").length === 1, "wait for send completion");
  api.sent();
  await wait();
  api.fail = "collapse";
  await click(".collapse");
  check(!paused() && visible(".bubble"), "failed native collapse leaves readable card");
  api.fail = "expand";
  await click(".collapse");
  await click(".hero");
  check(paused() && visible(".hero") && !visible(".chat"), "failed expansion stays folded");
  api.fail = undefined;
  let finishRead;
  api.read = uuid => new Promise(resolve => { finishRead = () => resolve(api.history(uuid)); });
  await click("nav button:nth-child(4)");
  const pendingRead = reads().length;
  await click(".collapse");
  finishRead();
  await wait();
  check(paused() && calls("viewed").length === 1 && reads().length === pendingRead && !visible(".choice"),
    "late history cannot acknowledge or expose a folded conversation");
  api.read = api.history;
  const many = Array.from({length: 10}, (_, n) => ({...state.sessions[0], uuid: String(n), name: String(n)}));
  emit("state", {...state, sessions: many});
  await click(".more");
  await click(".more");
  check(visibleRows().includes(nav.lastElementChild), "advance past earlier unread accounts to reach the last page");
  // WKWebView can report a just-unfolded, nonactivating card as occluded.
  // It should still do the explicit read, but never acknowledge unseen text.
  const totalViewed = calls("viewed").length;
  Object.defineProperty(document, "hidden", {configurable: true, value: true});
  const previous = reads().length;
  await click(".hero");
  check(reads().length > previous && visible(".bubble") && calls("viewed").length === totalViewed,
    "read a requested session even before WebKit reports the new visibility");
  const beforeRefresh = reads().length;
  await click(".refresh");
  check(reads().length > beforeRefresh, "manual refresh must not be dropped on a nonactivating window");
  const beforeWidget = reads().length;
  emit("state", {...state, sessions: many, widgetTarget: current()});
  await wait();
  check(reads().length === beforeWidget + 1 && calls("viewed").length === totalViewed,
    "reopening the current session from a widget refreshes its hidden view once");
  // With foreground notifications suppressed, only the account-specific
  // completion reaches this occluded card, with no unread update.
  const selected = current();
  emit("state", {...state, sessions: many, activeUuid: selected});
  api.read = uuid => ({uuid, source: "web", messages: []});
  await click(".refresh");
  const emptyReads = reads().length;
  emit("history-changed", null);
  emit("history-changed", "another-account");
  await wait(200);
  check(reads().length === emptyReads && !visible(".bubble"), "ignore unrelated web updates");
  api.read = uuid => ({uuid, source: "web", messages: [{role:"assistant", content:"新网页回复"}]});
  emit("history-changed", selected);
  emit("history-changed", selected);
  check(reads().length === emptyReads + 1, "web completion must not wait for a suspended page timer");
  await wait(200);
  check(reads().length === emptyReads + 1 && reads().at(-1) === selected
    && find(".bubble")?.textContent === "新网页回复", "read a selected web reply once while occluded");
  api.read = uuid => new Promise(resolve => { finishRead = () => resolve({uuid, source: "web", messages: []}); });
  await click(".refresh");
  const pendingWebReads = reads().length;
  emit("history-changed", selected);
  check(reads().length === pendingWebReads, "never overlap reads of the same page");
  api.read = uuid => ({uuid, source: "web", messages: [{role:"assistant", content:"第二条网页回复"}]});
  finishRead();
  await wait();
  check(reads().length === pendingWebReads + 1 && find(".bubble")?.textContent === "第二条网页回复",
    "resume one occluded completion queued during an older read");
  check(calls("viewed").length === totalViewed && !calls("prewarm_muse_card").length,
    "web completion cannot acknowledge or prewarm an occluded card");
  await click(".collapse");
  api.read = uuid => new Promise(resolve => { finishRead = () => resolve({uuid, source:"web", messages:[]}); });
  await click(".hero");
  const initialWebReads = reads().length;
  emit("history-changed", selected);
  api.read = uuid => ({uuid, source:"web", messages:[{role:"assistant",content:"展开时收到网页回复"}]});
  finishRead();
  await wait();
  check(reads().length === initialWebReads + 1 && find(".bubble")?.textContent === "展开时收到网页回复"
    && calls("viewed").length === totalViewed, "completion during a hidden first read survives the empty result");
  for (const previous of ["unloaded", "failure", "offline"]) {
    await click(".collapse");
    api.read = uuid => previous === "failure" ? Promise.reject(Error("transient"))
      : {uuid, source:previous, messages:[]};
    await click(".hero");
    const initial = reads().length;
    api.read = uuid => ({uuid, source:"web", messages:[{role:"assistant",content:"网页已就绪"}]});
    emit("history-changed", selected);
    await wait();
    const retry = previous !== "offline";
    check(reads().length === initial + Number(retry) && (!retry || find(".bubble")?.textContent === "网页已就绪")
      && calls("viewed").length === totalViewed && !calls("prewarm_muse_card").length,
      "occluded completion after " + previous);
  }
  api.read = api.history;
  delete document.hidden;
  check(api.calls.find(([key]) => key === "viewed")?.[2] === state.sessions[4].unreadVersion,
    "missing unread version on receipt");
  await click(".collapse");
  api.read = uuid => new Promise(resolve => { finishRead = () => resolve(api.history(uuid)); });
  await click(".hero");
  emit("state", {...state, sessions:many.map(s => ({...s, unreadVersion:"f".repeat(32)}))});
  finishRead();
  await wait();
  check(calls("viewed").length === totalViewed, "same badge with a new version invalidates a pending read");
  for (const allowChoices of [undefined, false, true]) {
    api.read = uuid => ({uuid, source:"web", revision:"w1", allowChoices,
      messages:[{role:"assistant", content:"网页回复"}]});
    await click(".collapse");
    const initial = calls("viewed").length;
    await click(".hero");
    check(calls("viewed").length === initial + Number(allowChoices === true),
      "web receipt with allowChoices=" + allowChoices);
  }
  api.read = api.history;
  await click(".collapse");
  await click(".hero");
  await click(".instant");
  for (const event of [new PointerEvent("pointerdown", {button:0, isPrimary:true}),
    new KeyboardEvent("keydown", {key:" ", cancelable:true}),
    new KeyboardEvent("keydown", {key:"Enter", cancelable:true})]) {
    const sent = calls("send_muse_card_reply").length;
    const canceled = calls("cancel_muse_card_dictation").length;
    await click(".mic");
    find(".collapse").dispatchEvent(event);
    api.finish("按下收起与松开之间返回的语音");
    await wait();
    if (!event.defaultPrevented) await click(".collapse");
    check(!paused() && calls("cancel_muse_card_dictation").length === canceled + 1 &&
      calls("send_muse_card_reply").length === sent, "speech sent after " + event.type);
  }
  await click(".collapse");
  emit("state", {...state, sessions: []});
  await click(".hero");
  check(!paused() && visible(".empty button"), "can expand even when all accounts disappear");
  return checks;
}

const [bundle] = await build({
  configFile: false, logLevel: "error", build: { write: false,
    lib: { entry: "src/museCard/main.ts", formats: ["iife"], name: "Card" },
    rollupOptions: {output: {inlineDynamicImports: true}},
  },
});
const source = bundle.output.find(o => o.isEntry).code;
const css = bundle.output.find(o => o.fileName.endsWith(".css")).source;
const html = '<!doctype html><html lang="zh-CN"><meta charset="utf-8">' +
  '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; img-src data:; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'">' +
  '<style>' + css + '#muse-card{width:344px;height:164px}</style><main id="muse-card"></main><output></output>' +
  '<script>const api = (' + fixture + ')();</script><script>' + source.replace(/<\/script/gi, "<\\/script") +
  '</script><script>(' + test + ')(api).then(n => document.querySelector("output").textContent="passed "+n,' +
  'e => document.querySelector("output").textContent="failed "+e.message)</script></html>';
await runCardFixture("Muse card folding", html);
