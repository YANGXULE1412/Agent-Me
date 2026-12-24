// Run the real UI against synthetic IPC, without a login or a browser profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build } from "vite";

function setup(platform, zoom) {
  Object.defineProperty(window, "localStorage", { value: {
    getItem: () => null, setItem() {}, removeItem() {},
  } });
  const providers = ["muse", "cue", "hark"].map(id => ({ id, name: id, shortName: id, enabled: true }));
  const accounts = providers.map(({ id }, i) => ({
    providerId: id, alias: "成员 " + i, uuid: "test-" + i, createdAtMs: 1, authState: "authenticated",
    lightweightChat: true, cueAgents: [],
  }));
  const members = accounts.map(({ providerId, uuid }) => ({ providerId, uuid }));
  const messages = [];
  function append(role = "assistant", text = "模拟群聊内容。") {
    const i = messages.length;
    const msg = {
      id: "msg-" + i, role, sender: role === "user" ? null : members[i % 3],
      senderName: accounts[i % 3].alias, content: text, createdAtMs: 1700000000000 + i * 1000,
      status: "done", targets: [], error: null,
    };
    messages.push(msg);
    return msg;
  }
  for (let i = 0; i < 65; i++) {
    const msg = append(i % 6 === 0 ? "user" : "assistant", "任务进度。".repeat(6 + i % 15));
    if (i % 7 === 2) msg.media = [1, 2].map(n => ({
      kind: "document", name: "sample-" + n + ".txt", url: "", mimeType: "text/plain",
      sizeBytes: 73510, textPreview: "sample\nexample\npreview",
    }));
  }
  const group = {
    id: "g", name: "测试群", members, messages, createdAtMs: 1, sharedContext: "",
    sharedSkills: [], memberRoles: [], threadBindings: [], workflowMode: "commander", commander: members[0],
  };
  const state = {
    platform, providers, accounts, activeAccount: members[0], selectedProviderId: "muse", activeGroupId: null,
    warmAccounts: [], pendingCleanup: [], conflicts: [], settings: { enableProtocolTransport: true, uiZoomPercent: zoom },
    groupChats: [group], groupChatsVersion: "1", cueDirectChats: [], cueDirectChatsVersion: "1",
    externalAgents: [], proxyPools: [], accountErrors: [], customProviders: [], promptTemplates: [], notes: [], scheduledTasks: [],
  };
  const callbacks = [], listeners = {};
  const refresh = () => {
    state.groupChatsVersion = String(Number(state.groupChatsVersion) + 1);
    listeners["manager-state-changed"]({ payload: structuredClone(state) });
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback(fn) { return callbacks.push(fn); },
    unregisterCallback() {},
    async invoke(cmd, args) {
      if (cmd === "plugin:event|listen") {
        listeners[args.event] = callbacks[args.handler - 1];
        return args.handler;
      }
      if (cmd === "select_group_chat") {
        state.activeGroupId = group.id;
        state.activeAccount = null;
      } else if (cmd === "send_group_message") {
        append("user", args.content);
        append().status = "streaming";
        refresh();
        await new Promise(resolve => { window.completeTask = resolve; });
        messages.at(-1).status = "done";
      } else if (!["get_manager_state", "set_modal_active"].includes(cmd)) return null;
      return structuredClone(state);
    },
  };
  window.addReply = () => { append(); refresh(); };
  window.stream = () => {
    const msg = messages.at(-1);
    msg.content += "增量消息。".repeat(30);
    listeners["chat-stream-delta"]({ payload: { kind: "group", groupId: group.id, msgId: msg.id, content: msg.content } });
  };
  window.list = () => document.querySelector(".group-messages");
  window.position = (id) => {
    const el = list(), rect = el.getBoundingClientRect();
    const first = [...el.querySelectorAll(".group-msg")].find(m =>
      id ? m.dataset.msgId === id : m.getBoundingClientRect().bottom > rect.top);
    return {
      top: el.scrollTop, gap: el.scrollHeight - el.scrollTop - el.clientHeight,
      id: first.dataset.msgId, offset: first.getBoundingClientRect().top - rect.top,
      x: rect.right - (el.offsetWidth - el.clientWidth) / 2,
      y: rect.top + el.clientHeight * (el.scrollTop + el.clientHeight / 2) / el.scrollHeight,
    };
  };
}

const [bundle] = await build({
  configFile: false, logLevel: "error",
  build: {
    write: false, minify: false, target: "es2022",
    lib: { entry: "src/main.ts", formats: ["iife"], name: "Fixture" },
    rollupOptions: { output: { inlineDynamicImports: true } },
  },
});
const app = bundle.output.find(f => f.type === "chunk").code;
const css = bundle.output.find(f => f.fileName.endsWith(".css")).source;
const chrome = process.env.CHROME_BIN || (process.platform === "darwin" ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" : "chromium");
const browser = spawn(chrome, [
  "--headless=new", "--no-first-run", "--disable-sync", "--disable-extensions", "--disable-component-update",
  "--disable-background-networking", "--no-default-browser-check", "--host-resolver-rules=MAP * ~NOTFOUND",
  "--user-data-dir=" + mkdtempSync(join(tmpdir(), "agentme-scroll-")), "--remote-debugging-pipe", "about:blank",
], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });
let seq = 0, buffer = "";
const pending = new Map();
function send(method, params, sessionId) {
  return new Promise((resolve, reject) => {
    const id = ++seq;
    pending.set(id, { resolve, reject });
    browser.stdio[3].write(JSON.stringify({ id, method, params, sessionId }) + "\0");
  });
}
browser.stdio[4].setEncoding("utf8").on("data", chunk => {
  const responses = (buffer + chunk).split("\0");
  buffer = responses.pop();
  for (const raw of responses) {
    const { id, error, result } = JSON.parse(raw);
    const call = pending.get(id);
    if (!call) continue;
    pending.delete(id);
    if (error) call.reject(new Error(error.message));
    else call.resolve(result);
  }
});
async function test(platform, width, height, zoom = 100) {
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const call = (method, params) => send(method, params, sessionId);
  const run = async expression => {
    const value = await call("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (value.exceptionDetails) throw new Error(value.exceptionDetails.exception?.description || value.exceptionDetails.text);
    return value.result.value;
  };
  const step = async expression => {
    await run(expression);
    await run("new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>requestAnimationFrame(()=>r()))))");
    return run("position()");
  };
  const sameMessage = (a, b) => {
    assert.equal(b.id, a.id);
    assert.ok(Math.abs(b.offset - a.offset) <= 1, JSON.stringify({ a, b }));
  };
  await call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width < 500 });
  await run('document.body.innerHTML = \'<div id="app"></div>\'; (' + setup + ')(' + JSON.stringify(platform) + ',' + zoom + ')');
  await run('document.head.appendChild(document.createElement("style")).textContent=' + JSON.stringify(css));
  await run(app);
  const initial = await step("document.querySelector('[data-select-group-id]').click()");
  const atBottom = pos => assert.ok(Math.abs(pos.gap) <= 1, "distance from bottom = " + pos.gap);
  atBottom(initial);
  assert.equal(await run("list().querySelectorAll('.group-msg').length"), 40);
  assert.ok(await run("!!list().querySelector('[data-media-preview-btn]')"));
  const sent = await step('var input=document.querySelector("#group-chat-input");input.value="测试任务";input.dispatchEvent(new Event("input"));document.querySelector("#group-send-btn").click()');
  atBottom(sent);
  atBottom(await step("stream()"));
  const reading = await step("list().scrollTop = 800");
  sameMessage(reading, await step("stream()"));
  sameMessage(reading, await step("completeTask()"));
  sameMessage(reading, await step("addReply()"));

  if (width > 500) {
    const thumb = await step("list().scrollTop = 800; window.oldList = list()");
    const mouse = (type, dy) => call("Input.dispatchMouseEvent", {
      type, x: thumb.x, y: thumb.y + dy, button: "left", buttons: type === "mouseReleased" ? 0 : 1,
    });
    await mouse("mousePressed", 0);
    await mouse("mouseMoved", 45);
    const moved = await step("addReply()");
    assert.ok(moved.top > 800 && await run("oldList === list()"), "refresh interrupted scrollbar drag");
    await mouse("mouseMoved", 145);
    const dragged = await step("addReply()");
    assert.ok(dragged.top > moved.top + 100);
    await mouse("mouseReleased", 145);
    sameMessage(dragged, await step("void 0"));
    assert.ok(await run("oldList !== list()"), "deferred render did not resume");
  }
  const oldest = await step("list().scrollTop = 0");
  sameMessage(oldest, await step("addReply()"));
  await step("list().querySelector('[data-chat-load-more]').click()");
  // An earlier message can occupy the space where the button was.
  sameMessage(oldest, await run("position(" + JSON.stringify(oldest.id) + ")"));
  assert.equal(await run("list().querySelectorAll('.group-msg').length"), width > 500 ? 71 : 69);
  await step("list().scrollTop = list().scrollHeight");
  atBottom(await step("addReply()"));
  await send("Target.closeTarget", { targetId });
  console.log("Chat scroll passed", platform, width, height, zoom + "%");
}
let timer;
try {
  await Promise.race([
    (async () => {
      await test("windows", 1240, 800);
      await test("macos", 1280, 800);
      await test("android", 392, 810);
      await test("android", 392, 810, 125);
      await test("ios", 375, 812);
    })(),
    new Promise((_, reject) => {
      browser.once("error", reject);
      browser.once("exit", () => reject(new Error("Browser exited during scroll check")));
      timer = setTimeout(() => reject(new Error("Chat scroll test timed out")), 40000);
    }),
  ]);
} finally {
  clearTimeout(timer);
  browser.kill();
}
