// Run with node scripts/test-momo-chat.mjs. Only synthetic DOM nodes are used.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../src-tauri/src/session_manager/momo_chat.js", import.meta.url), "utf8");
const question = "第一行\n第二行 \"test\"";
const element = () => ({ isConnected: true, getClientRects: () => [{}], visibility: "visible" });

function message(id, kind, text) {
  const bubble = { ...element(), innerText: text };
  return {
    dataset: { id }, bubble, sending: false,
    matches(selector) {
      if (selector === ".you, .own-msg") return kind === "user" || kind === "own";
      if (selector === ".you") return kind === "user";
      if (selector === ".sending") return this.sending;
      if (selector === ".msg[data-id]:not(.you):not(.own-msg)") return kind === "assistant";
      throw new Error("Unexpected message selector " + selector);
    },
    querySelector(selector) {
      if (selector === ".bubble.body") return bubble;
      if (selector === ".bubble.body.md" && kind === "assistant") return bubble;
      return null;
    },
  };
}

function fixture() {
  const location = new URL("https://hey-momo.com/app#/chat/momo");
  const window = { addEventListener(name, fn) { this[name] = fn; } };
  window.top = window;
  const p = { window, location, now: 100000, rows: [], clicks: 0, inputs: 0 };
  class HTMLTextAreaElement {
    text = "";
    set value(value) { this.text = value; }
    get value() { return this.text; }
    matches(selector) { return selector === ":disabled" && this.disabled; }
    dispatchEvent(event) {
      assert.equal(event.type, "input");
      assert.ok(event.bubbles);
      p.inputs++;
    }
  }
  const field = p.field = Object.assign(new HTMLTextAreaElement(), element(), { id: "field-momo", maxLength: -1 });
  // A controlled textarea has a per-instance setter. The script must use the native setter.
  Object.defineProperty(field, "value", {
    get() { return this.text; },
    set() { throw new Error("Wrong setter"); },
  });
  const button = p.button = {
    ...element(), disabled: true,
    hasAttribute: name => name === "formaction" && p.otherTarget,
    getAttribute: () => null,
    matches(selector) { return selector === ":disabled" && this.disabled; },
    click() { p.clicks++; field.text = ""; },
  };
  const form = field.form = button.form = {
    hasAttribute: () => false,
    querySelector: selector => selector === '.send[data-mode="stop"]' && p.stop,
    querySelectorAll(selector) {
      if (selector === ".composer-row textarea.field#field-momo") return field.id === "field-momo" ? [field] : [];
      if (selector === "textarea") return p.secondInput ? [field, {}] : [field];
      if (selector === 'button.send[type="submit"]') return p.noSend ? [] : [button];
      if (selector === 'input[type="file"]') return p.hasFile ? [{ files: [{}] }] : [];
      throw new Error("Unexpected form selector " + selector);
    },
  };
  const chat = {
    querySelector: selector => selector === ".msg.working" ? p.working : p.rows.some(row => row.sending),
    querySelectorAll(selector) {
      if (selector === "form.composer") return [form];
      if (selector === ".msg[data-id]") return p.rows;
      throw new Error("Unexpected chat selector " + selector);
    },
  };
  const document = {
    querySelectorAll(selector) {
      if (selector === "main.login.signin") return p.login ? [element()] : [];
      if (selector === ".thread-body .chat-col") return p.twoChats ? [chat, {}] : [chat];
      throw new Error("Unexpected document selector " + selector);
    },
  };
  const env = { window, location, document, Event, HTMLTextAreaElement, Date: { now: () => p.now }, getComputedStyle: el => el };
  const run = runInNewContext("(" + source + ")", env);
  p.run = (action, id = "job", prompt = question) => JSON.parse(run({ action, id, prompt }));
  p.prepare = () => {
    assert.equal(p.run("prepare").state, "prepared");
    assert.equal(p.inputs, 1);
    assert.equal(p.clicks, 0);
    assert.equal(field.text, question);
    button.disabled = false;
  };
  p.send = () => {
    p.prepare();
    assert.equal(p.run("submit").state, "submitted");
    assert.equal(p.clicks, 1);
  };
  return p;
}

test("Only the official chat route and the unique signed-in Momo form accept text", () => {
  for (const change of [
    p => { p.location.host = "hey-momo.com.example.org"; },
    p => { p.location.host = "cdn.hey-momo.com"; },
    p => { p.location.protocol = "http:"; },
    p => { p.location.pathname = "/other"; },
    p => { p.location.search = "?other"; },
    p => { p.location.hash = "#/chat/friend"; },
    p => { p.field.id = "field-friend"; },
    p => { p.window.top = {}; },
    p => { p.field.visibility = "hidden"; },
    p => { p.field.readOnly = true; },
    p => { p.button.form = {}; },
    p => { p.twoChats = true; },
    p => { p.secondInput = true; },
    p => { p.noSend = true; },
    p => { p.otherTarget = true; },
    p => { p.working = true; },
    p => { p.stop = true; },
    p => { p.hasFile = true; },
    p => { p.field.maxLength = 1; },
    p => { p.login = true; },
  ]) {
    const p = fixture();
    change(p);
    assert.equal(p.run("prepare").state, p.login ? "needs_auth" : "error", String(change));
    assert.equal(p.inputs + p.clicks, 0);
  }
});

test("Preserves drafts, including whitespace, and rechecks the page immediately before clicking", () => {
  const draft = fixture();
  draft.field.text = "   ";
  assert.match(draft.run("prepare").error, /草稿/);
  assert.equal(draft.field.text, "   ");
  for (const change of [
    p => { p.location.hash = "#/chat/friend"; },
    p => { p.window.hashchange(); },
    p => { p.login = true; },
    p => { p.field.id = "field-friend"; },
    p => { p.field.text = "new draft"; },
    p => { p.button.disabled = true; },
    p => { p.stop = true; },
    p => { p.hasFile = true; },
  ]) {
    const p = fixture();
    p.prepare();
    change(p);
    const before = p.field.text;
    assert.ok(p.run("submit").error, String(change));
    assert.equal(p.field.text, before);
    assert.equal(p.clicks, 0);
  }
});

test("Clicks once and waits for an acknowledged echo and a stable, finished reply", () => {
  const p = fixture();
  p.rows.push(message("old-q", "user", question), message("old-a", "assistant", "历史回复"));
  p.send();
  assert.ok(p.run("submit").error);
  assert.ok(p.run("prepare").error);
  assert.equal(p.clicks, 1);
  p.rows.unshift(message("older-q", "user", question), message("older-a", "assistant", "更早回复"));
  assert.deepEqual(p.run("poll"), { state: "streaming" });
  p.rows.push(Object.assign(message("tmp", "user", question), { sending: true }));
  assert.deepEqual(p.run("poll"), { state: "streaming" });
  p.rows.pop();
  const reply = message("new-a", "assistant", "开头");
  p.rows.push(message("new-q", "user", question), reply);
  p.working = true;
  assert.deepEqual(p.run("poll"), { state: "streaming", text: "开头" });
  p.now += 5000;
  p.working = false;
  p.stop = true;
  assert.equal(p.run("poll").state, "streaming");
  p.stop = false;
  reply.bubble.innerText = "完整的新回复";
  assert.equal(p.run("poll").state, "streaming");
  p.now += 900;
  assert.deepEqual(p.run("poll"), { state: "done", text: "完整的新回复" });
  assert.ok(p.run("poll", "other-job").error);
  p.rows.push(message("another-q", "user", "别的问题"), message("another-a", "assistant", "别的回复"));
  assert.ok(p.run("poll").error);
  assert.equal(p.clicks, 1);
});

test("Never guesses from old replies, a lost job, a different session, or an unconfirmed send", () => {
  for (const change of [
    p => { p.location.hash = "#/chat/friend"; },
    p => { p.field.id = "field-friend"; },
    p => { p.login = true; },
    p => { p.window.pagehide(); },
    p => { p.rows.push(message("q", "user", "不同的问题")); },
    p => { p.rows.push(message("q", "own", question)); },
    p => { p.rows = [message("q", "user", question)]; },
    p => { p.now += 16000; },
  ]) {
    const p = fixture();
    p.rows.push(message("old", "assistant", "旧回复"));
    p.send();
    change(p);
    p.rows.push(message("a", "assistant", "无关回复"));
    const result = p.run("poll");
    assert.ok(result.error && !result.text, String(change));
    assert.equal(p.clicks, 1);
  }
});

test("Momo does not install general-purpose capture or browser controls and keeps hotkeys and notifications", () => {
  const scripts = readFileSync(new URL("../src-tauri/src/session_manager/webview_scripts.rs", import.meta.url), "utf8");
  const adapters = readFileSync(new URL("../src-tauri/src/site_adapters.rs", import.meta.url), "utf8");
  const init = (file, name) => file.split("const " + name + ': &str = r#"')[1].split('"#;')[0];
  for (const hostname of ["hey-momo.com", "cdn.hey-momo.com"]) {
    const location = new URL("https://" + hostname + "/app#/chat/momo");
    const listeners = new Map();
    const document = { addEventListener: (event, fn) => listeners.set(event, fn) };
    const window = { addEventListener: (event, fn) => listeners.set("window-" + event, fn) };
    window.top = window;
    const env = { location, window, document };
    for (const name of ["LOGIN_CAPTURE_INIT_JS", "WEBVIEW_BROWSER_DIRECT_CONTROL_JS", "PROTOCOL_CAPTURE_INIT_JS"]) {
      runInNewContext(init(scripts, name), env);
    }
    runInNewContext(init(adapters, "NET_HOOK_INIT_JS"), env);
    assert.equal(window.__maamProtoCaptureInstalled, undefined);
    assert.equal(window.__maamNet, undefined);
    assert.equal(window.__maamBrowserDirectHooked, undefined);
    assert.equal(typeof window.__maamSetSuspended, "function");
    assert.equal(typeof window.__maamPopWebReply, "function");
    listeners.get("window-keydown")({ ctrlKey: true, key: "3" });
    assert.equal(window.__maamPendingHotkey, 3);
    for (const event of ["input", "change", "blur", "submit"]) assert.ok(!listeners.has(event));
    for (const [name, expected] of [
      ["build_new_chat_click_js", { clicked: false }],
      ["build_group_attach_file_js", { dispatched: false }],
      ["build_group_attach_binary_file_js", { dispatched: false }],
      ["build_group_check_attached_js", { ready: false }],
      ["build_group_send_js", { ok: false }],
      ["build_group_poll_js", { state: "error" }],
      ["build_group_sync_latest_js", {}],
    ]) {
      const js = scripts.split("fn " + name + "(")[1].split('r#"')[1].split('"#\n')[0];
      const result = JSON.parse(runInNewContext(js, env));
      if (name.includes("send") || name.includes("poll") || name.includes("sync")) {
        assert.match(result.error, /Momo/);
        delete result.error;
      }
      assert.deepEqual(result, expected, name);
    }
  }
});
