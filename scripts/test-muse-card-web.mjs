// Offline Chromium fixture. The probe runs unmodified against a real DOM;
// its location argument is synthetic. Never navigate to a Muse page.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runCardFixture } from "./muse-card-browser.mjs";

const probe = readFileSync(new URL("../src-tauri/src/session_manager/muse_card_web.js", import.meta.url), "utf8");
const send = readFileSync(new URL("../src-tauri/src/session_manager/muse_card_web_send.js", import.meta.url), "utf8");
assert.doesNotMatch(probe + send, /\b(?:fetch|XMLHttpRequest|WebSocket|localStorage|sessionStorage|postMessage|sendBeacon|innerHTML|href|cookieStore|KeyboardEvent|setTimeout|setInterval)\b/);
assert.doesNotMatch(probe, /document\.(?:body|cookie)|\.(?:click|focus|scrollIntoView|dispatchEvent|setAttribute|appendChild|remove)\s*\(/);

const source = readFileSync(new URL("../src-tauri/src/session_manager/webview_scripts.rs", import.meta.url), "utf8");
const trackerStart = source.indexOf("    if (!window.__maamWebReplyTracker)");
const watcher = source.slice(trackerStart, source.indexOf('\n  } catch (_) {}\n})();"#;', trackerStart));
assert.ok(watcher.includes("window.__maamPopWebReply"));

async function check(read, submit, preview, install) {
  let checks = 0;
  const equal = (got, want, label) => {
    if (JSON.stringify(got) !== JSON.stringify(want)) {
      throw Error(label + " got " + JSON.stringify(got).slice(0, 200));
    }
    checks++;
  };
  const empty = { messages: [], truncated: false };
  const user = content => ({ role: "user", content });
  const bot = content => ({ role: "assistant", content });
  const unknown = content => ({ role: "unknown", content });
  const bubble = (content, role = "assistant") => '<div data-message-author-role="' + role + '">' + content + "</div>";
  const main = html => "<main>" + html + "</main>";
  const list = html => '<section data-testid="message-list">' + html + "</section>";
  const run = (html, url = "https://muse.ai/chat") => {
    const root = document.getElementById("fixture");
    root.innerHTML = html;
    const mutations = new MutationObserver(() => {});
    mutations.observe(root, { attributes: true, subtree: true, childList: true, characterData: true });
    const result = JSON.parse(read(new URL(url)));
    equal(mutations.takeRecords().length, 0, "must never mutate page");
    mutations.disconnect();
    equal(result.canSend, false, "no composer");
    return { messages: result.messages, truncated: result.truncated };
  };
  const transcript = main(list(bubble("问", "user") + bubble("答")));
  for (const url of ["https://muse.ai/", "https://www.muse.ai/thread/a-B.1", "https://muse.ai/chat/123/",
    "https://muse.ai/thread/main", "https://muse.ai/chat"]) {
    equal(run(transcript, url), { messages: [user("问"), bot("答")], truncated: false }, url);
  }
  for (const url of ["http://muse.ai/", "https://muse.ai:8443/", "https://muse.ai.example.invalid/chat",
    "https://notmuse.ai/chat", "https://muse.ai/login", "https://muse.ai/chat/settings",
    "https://muse.ai/c/a-B.1", "https://app.muse.ai/hatch/abc", "https://muse.ai/hatch",
    "https://muse.ai/settings/usage", "https://muse.ai/network", "https://muse.ai/share/abc"]) {
    equal(run(transcript, url), empty, url);
  }
  const nested = '<div data-testid="conversation-turn-1"><div data-message-id="x" data-role="user">' +
    '<span data-testid="message-bubble"><span data-testid="message-text">重复</span></span></div>' +
    '<div data-hatch-message="assistant"><div class="markdown"><p>甲<b>乙</b></p><p>丙<br>丁</p></div></div></div>';
  equal(run(main(nested + bubble("重复", "user"))), {
    messages: [user("重复"), bot("甲乙\n丙\n丁"), user("重复")], truncated: false,
  }, "nested bubbles, repeated rows and order");
  equal(run(main('<div role="log"><article class="human"><div class="message-content">Hi</div></article>' +
    '<article class="prose">?</article><div data-testid="assistant-message">好</div></div>')).messages,
    [user("Hi"), unknown("?"), bot("好")], "list fallback and unknown roles");
  equal(run(main('<article>outside</article><div class="prose">generic</div>') + "page text"), empty, "no catch-all");
  equal(run(main(bubble('<span class="message-bubble user-label">A</span>') +
    '<div data-testid="assistant-response">B</div><div data-message-id="c" class="self-start">C</div>')).messages,
    [bot("A"), bot("B"), unknown("C")], "explicit author takes precedence over styling");
  equal(run(main(bubble("tool output", "tool") + bubble("system text", "system") +
    '<div data-message-id="hidden" style="height:0;overflow:hidden">not displayed</div>')), empty, "non-chat and collapsed rows");
  const excluded = ["aside", "nav", "form", "header", "footer", "button", "dialog", "a"].map(tag =>
    "<" + tag + ">" + bubble("never") + "</" + tag + ">").join("") +
    ["hidden", "inert", 'aria-hidden="true"', 'style="display:none"', 'style="opacity:0"',
      'style="visibility:hidden"', "data-private", "data-sensitive", 'class="draft"', 'role="textbox"',
      'data-testid="settings-panel"', "contenteditable", 'class="composer"', 'class="sidebar"',
      'role="status"', 'role="alert"', 'class="sr-only"'].map(attr =>
      "<div " + attr + ">" + bubble("never") + "</div>").join("");
  equal(run(main(list(excluded))), empty, "hidden, controls and sidebars");
  const inner = '可见<a href="#fragment">link</a><textarea>draft</textarea><button>action</button>' +
    '<div hidden>hidden</div><span data-sensitive>secret</span><span role="link">url</span>';
  equal(run(main(list(bubble(inner) + bubble("password=fixture-secret") + bubble("https://example.invalid/key") +
    bubble("验证码 1234") + bubble("person@example.invalid") + bubble("ok")))).messages,
    [bot("可见"), bot("ok")], "links, hidden descendants, drafts and secrets");
  const many = n => main(Array.from({length:n}, (_, i) => bubble(String(i))).join(""));
  equal(run(many(80)).truncated, false, "exact row limit");
  const recent = run(many(82));
  equal([recent.messages.length, recent.messages[0].content, recent.messages.at(-1).content, recent.truncated],
    [80, "2", "81", true], "retain latest rows");
  const full = "甲".repeat(16000);
  equal(run(main(bubble(full))).truncated, false, "exact text limit");
  const clipped = run(main(bubble(full.slice(1) + "🙂")));
  equal([clipped.truncated, clipped.messages[0].content === full.slice(1)], [true, true], "avoid split surrogate");
  const big = run(main(bubble(full).repeat(12)));
  equal([big.truncated, big.messages.reduce((sum, m) => sum + m.content.length, 0), big.messages.at(-1).content.length],
    [true, 180000, 16000], "total limit favors newest messages");

  function chat({ url = "https://muse.ai/chat/1", extra = "", before = "", after = "", label = "发送消息",
    hint = "Message Muse", editor = "textarea", initial = "", disabled = false, duringInput = null } = {}) {
    const f = document.getElementById("fixture");
    f.innerHTML = main(list(bubble("问题", "user") + bubble("请选择") + extra) + before + '<form>' +
      '<' + editor + (editor === "div" ? ' contenteditable="true"' : "") +
      ' aria-label="' + hint + '">' + initial + '</' + editor + '>' +
      '<button type="button" aria-label="' + label + '"' + (disabled ? " disabled" : "") + '> </button>' +
      after + "</form>");
    const location = new URL(url);
    const readHere = () => read(location);
    const current = () => JSON.parse(readHere());
    const box = f.querySelector("form").firstElementChild;
    const button = box.nextElementSibling;
    const events = [];
    const value = () => editor === "textarea" ? box.value : box.textContent;
    box.addEventListener("input", e => {
      events.push([e.inputType, e.data, value()]);
      duringInput?.({ f, box, button, location });
    });
    button.addEventListener("click", () => events.push("click"));
    const result = (revision, text = "收到") => JSON.parse(submit(readHere, revision, text));
    const attempt = (revision, text) => result(revision, text).sent;
    return { current, events, value, box, button, attempt, result, location, f };
  }
  const options = "请选择？\nA. 继续\nB. 返回";
  const introduction = "先比较两种构图的留白和光线。".repeat(220);
  const longAnswer = "B. " + "先拍自然光版本，保留左侧的留白。".repeat(6);
  const longHtml = "<p>" + introduction + "</p><p>先拍哪组？</p><p>A. 先拍正面照</p><p>" + longAnswer + "</p>";
  const longChat = chat({url:"https://muse.ai/chat/photo",extra:bubble(longHtml)});
  const longState = longChat.current();
  equal([longState.allowChoices,longState.messages.at(-1).content],
    [true,introduction+"\n先拍哪组？\nA. 先拍正面照\n"+longAnswer],"multiline prompt and complete long label");
  equal(longChat.attempt(longState.revision,longAnswer),true,"submit long option in verified mock composer");
  equal(longChat.events,[["insertText",longAnswer,longAnswer],"click"],"exact long option, once");
  const shortBox = chat({url:"https://muse.ai/chat/narrow",extra:bubble(longHtml)});
  shortBox.box.maxLength=40;
  equal([shortBox.attempt(shortBox.current().revision,longAnswer),shortBox.events,shortBox.value()],
    [false,[],""],"never truncate a choice to fit a smaller editor");
  const clippedQuestion = chat({extra:bubble(full+"更多内容\n"+options)}).current();
  equal([clippedQuestion.truncated,clippedQuestion.allowChoices],[true,false],"no actions on a clipped web question");
  // A clipped trailing newline can be trimmed by the web reader. Only
  // allowChoices, not the history-wide truncation flag, asserts completeness.
  equal(chat({extra:bubble(full+"\n"+options)}).current().allowChoices,false,"line break at the exact read boundary");
  const partial = chat({ extra: bubble("密码重置后将删除所有文件\n" + options) }).current();
  equal(partial.messages.at(-1).content, options, "warning was filtered");
  for (const marker of ["pending-attachment", "pending-upload", "upload-progress", "attachment-preview"]) {
    const file = '<div class="' + marker + '">待上传</div>';
    const queued = chat({extra:'<div data-sender="assistant">' + file + '</div>' + bubble(options)});
    const state = queued.current();
    equal([state.canSend, state.allowChoices, queued.attempt(state.revision), queued.events.length],
      [false, false, false, 0], "a sender label cannot identify a historical file " + marker);
    if (marker !== "attachment-preview") {
      const active = chat({extra:bubble(file) + bubble(options)});
      equal(active.current().canSend, false, "pending upload takes precedence over a message marker " + marker);
    }
  }
  const pendingFile = chat({ before: '<div class="attachment-preview">queued document</div>' });
  const blocked = pendingFile.attempt(pendingFile.current().revision);
  const disabled = chat({ url: "https://muse.ai/chat/off", disabled: true });
  const failed = disabled.result(disabled.current().revision);
  equal([partial.allowChoices, blocked, failed.sent, disabled.value()], [false, false, false, ""],
    "filtered warning, adjacent attachment and disabled send");
  for (const content of [
    '密码重置后将删除所有文件\n', '<a href="#warning">重要风险</a>', '<code>rm</code>',
    '<pre>样例</pre>', '<span data-private>私密前缀</span>', '<span hidden>条件</span>',
    '<div class="attachment-preview">file</div>', '<img alt="说明">', 'https://example.invalid/risk ',
    'A. ' + "文".repeat(16001), String.fromCharCode(96) + "示例" + String.fromCharCode(96),
  ]) {
    const state = chat({ extra: bubble(content + options) }).current();
    equal([state.canSend, state.allowChoices], [true, false], "partial or non-plain assistant message");
  }
  const ambiguous = chat({ extra: '<div data-message-id="m" class="assistant">' + options + '</div>' });
  equal(ambiguous.current().allowChoices, false, "role inferred from CSS alone");
  const clean = chat({ extra: bubble(options) });
  const cleanState = clean.current();
  equal(cleanState.allowChoices, true, "complete assistant message");
  clean.f.querySelector("section").lastElementChild.insertAdjacentHTML("afterbegin", '<a>风险</a>');
  equal(clean.attempt(cleanState.revision), false, "lossy rendering invalidates previous choices");
  equal(clean.events, [], "no input for stale choices");
  for (const marker of ['data-status="streaming"', 'data-state="generating"', 'data-status="waiting_approval"']) {
    const pending = chat({ extra: '<div ' + marker + '>' + bubble(options) + '</div>' }).current();
    equal([pending.messages.at(-1).content, pending.canSend, pending.allowChoices],
      [options, false, false], "unfinished reply remains readable without actions " + marker);
  }
  const unrelated = '<section role="log"><article data-role="assistant">你选哪个？<br>A. 周报<br>B. 新闻</article></section>';
  const mixed = chat();
  const prior = mixed.current();
  mixed.f.insertAdjacentHTML("beforeend", unrelated);
  const mixedState = mixed.current();
  equal(mixedState.messages, prior.messages, "unrelated log is never appended to the chat");
  equal([mixedState.canSend, mixedState.allowChoices, mixed.attempt(prior.revision, "A. 周报"), mixed.events],
    [false, false, false, []], "ambiguous log cannot target original composer");
  equal(run(unrelated), empty, "a standalone activity log is not a chat");
  equal(run(list(bubble("仅供查看"))).messages, [bot("仅供查看")], "standalone dedicated feed is read-only");
  equal(chat({ before: unrelated }).current().canSend, false, "sibling logs are ambiguous");
  equal(chat({ before: list(bubble("another thread")) }).current().canSend, false, "second chat list");
  const multiple = chat();
  multiple.f.insertAdjacentHTML("beforeend", main(list(bubble("另一窗口"))));
  equal([multiple.current().messages, multiple.current().canSend], [[], false], "multiple visible main panes");
  const detached = chat();
  detached.f.append(detached.f.querySelector("form"));
  equal(detached.current().canSend, false, "editor outside active main");
  const inline = chat();
  inline.f.querySelector("section").append(inline.f.querySelector("form"));
  equal(inline.current().canSend, false, "editor inside transcript");
  const unmarked = chat({ before: unrelated });
  unmarked.f.querySelector("section").removeAttribute("data-testid");
  equal(unmarked.current().canSend, false, "a generic log cannot take over an unmarked transcript");
  equal(chat({ before: "<div hidden>" + unrelated + "</div>" }).current().canSend, true, "hidden logs do not interfere");
  let page = chat({ disabled: true, duringInput: ({ button }) => { button.disabled = false; } });
  const ready = page.current();
  equal(ready.canSend, true, "empty editor with exact disabled button");
  equal(ready.revision.includes("muse.ai"), false, "no URL in revision");
  equal(ready.revision, page.current().revision, "stable revision");
  for (const invalid of ["", "  ", "a\nb", "a".repeat(2001), null]) {
    equal(page.attempt(ready.revision, invalid), false, "invalid text");
  }
  equal(page.events, [], "invalid input leaves editor untouched");
  equal(page.attempt(ready.revision), true, "send after synchronous activation");
  equal(page.events, [["insertText", "收到", "收到"], "click"], "one input and one click");
  page.box.value = "";
  equal(page.attempt(ready.revision), false, "same revision cannot resend even when page clears input");

  for (const config of [
    { initial: "draft" }, { initial: " " }, { editor: "div", initial: "<b>draft</b>" },
    { before: "<textarea></textarea>" }, { after: '<button aria-label="Send"></button>' },
    { before: '<button>确认</button>' }, { after: '<button aria-label="Stop generating"></button>' },
    { before: '<span role="button">Allow once</span>' }, { before: '<div class="permission-prompt">请批准</div>' },
    { before: '<button aria-label="Send message"></button>' }, { before: '<input autocomplete="one-time-code">' },
    { after: '<div class="attachment">已上传</div>' }, { extra: bubble("等待回复", "user") },
    { before: '<div data-testid="upload-progress">进度</div>' }, { before: '<span class="file-chip">文档</span>' },
    { extra: bubble('<a href="#ref">link only</a>') }, { extra: bubble("验证码 9999") },
    { after: '<div data-testid="attachment-preview">file</div>' }, { before: '<div aria-busy="true">工作中</div>' },
    { before: '<dialog open>审批</dialog>' }, { before: '<div data-testid="approval">Approve</div>' },
    { url: "https://muse.ai/settings" }, { url: "https://muse.ai.invalid/chat" },
    { hint: "Search messages" }, { label: "Send approval" }, { label: "Submit" }, { label: "语音" },
  ]) {
    page = chat({ url: "https://muse.ai/chat/2", ...config });
    const state = page.current(), old = page.value();
    equal(state.canSend, false, "not sendable " + JSON.stringify(config));
    equal(page.attempt(state.revision), false, "refuse before input");
    equal([page.events.length, page.value()], [0, old], "no edits to draft or unsafe form");
  }
  page = chat({ url: "https://muse.ai/chat/3", editor: "div", label: "Send message" });
  const editable = page.current();
  equal(page.attempt(editable.revision, "<b>原样</b>"), true, "plain-text contenteditable");
  equal(page.box.children.length, 0, "literal text only");
  page = chat({ url: "https://muse.ai/chat/4" });
  const old = page.current();
  page.location.pathname = "/chat/5";
  equal(page.attempt(old.revision), false, "stale URL");
  const changedPage = page.current();
  page.f.querySelector('[data-message-author-role="assistant"]').textContent = "新消息";
  equal(page.attempt(changedPage.revision), false, "stale messages");
  const changedText = page.current();
  page.f.querySelector('[data-message-author-role="assistant"]').setAttribute("data-message-id", "new-id");
  equal(page.attempt(changedText.revision), false, "same text in a new turn");
  page.button.setAttribute("title", "Delete");
  equal(page.current().canSend, false, "conflicting button labels");
  page.button.removeAttribute("title");
  page.button.setAttribute("formaction", "about:blank");
  equal(page.current().canSend, false, "form action cannot redirect");
  equal(page.events, [], "stale form remains untouched");
  for (const duringInput of [
    ({ location }) => { location.pathname = "/chat/new"; },
    ({ button }) => { button.setAttribute("aria-label", "Approve"); },
    ({ button }) => { button.replaceWith(button.cloneNode(true)); },
    ({ box }) => { box.value = "changed"; },
    ({ f }) => { f.querySelector("main").setAttribute("aria-busy", "true"); },
    ({ f }) => { f.insertAdjacentHTML("beforeend", unrelated); },
    ({ f }) => { f.insertAdjacentHTML("beforeend", '<div class="attachment-preview">queued file</div>'); },
  ]) {
    page = chat({ url: "https://muse.ai/chat/6", duringInput });
    equal(page.result(page.current().revision), { sent: false, draft: true }, "unsafe cleanup reports possible draft");
    equal(page.events, [["insertText", "收到", "收到"]], "never click after context changes");
  }
  for (const editor of ["textarea", "div"]) {
    page = chat({ editor, disabled: true, initial: editor === "div" ? "<br>" : "" });
    equal(page.result(page.current().revision), { sent: false }, "safe rollback");
    equal(page.value(), "", "empty editor restored");
    equal(page.events, [["insertText", "收到", "收到"], ["deleteContentBackward", null, ""]], "framework notified");
    if (editor === "div") equal(page.box.firstChild.nodeName, "BR", "contenteditable placeholder restored");
  }
  page = chat({ duringInput: ({ box }) => { box.value = "user edit"; } });
  equal(page.result(page.current().revision), { sent: false, draft: true }, "edited input reported");
  equal(page.value(), "user edit", "never overwrite changed input");
  page = chat();
  const originalDispatch = page.box.dispatchEvent.bind(page.box);
  page.box.dispatchEvent = e => {
    if (e.inputType === "insertText") throw Error("input exception");
    return originalDispatch(e);
  };
  equal(page.result(page.current().revision), { sent: false }, "input exception rolls back when safe");
  equal(page.value(), "", "exception leaves no draft");
  page = chat({ url: "https://muse.ai/chat/throw" });
  const pending = page.current().revision;
  page.button.click = () => { throw Error("click exception"); };
  equal(page.result(pending), { sent: false, draft: true }, "uncertain submission warns of draft");
  page.box.value = "";
  equal(page.attempt(pending), false, "never retry after click exception");

  // The desktop summary can read a completed reply even when the card cannot send.
  // It must never inspect a draft or return an earlier turn as the latest one.
  const fixture = document.getElementById("fixture");
  const summary = (html, url = "https://muse.ai/chat/1") => {
    fixture.innerHTML = html;
    const mutations = new MutationObserver(() => {});
    mutations.observe(fixture, { attributes: true, subtree: true, childList: true, characterData: true });
    const result = JSON.parse(preview(new URL(url)));
    equal(mutations.takeRecords().length, 0, "widget never changes the page");
    mutations.disconnect();
    return result;
  };
  // Muse's chat region can be a standalone live log. Mounted messages have
  // multiple rich-text blocks, sibling action menus, and no main landmark.
  const hatch = body => '<div role="region" class="overflow-y-auto hatch-chat-scrollbar">' +
    '<div role="log" class="flex flex-col">' + body + '</div></div>';
  const mine = body => '<div class="hatch-chat-groupable-bubble bg-chat-user-bubble text-chat-user-text">' +
    '<span class="sr-only">我</span><div class="text-start whitespace-pre-wrap">' + body + '</div></div>';
  const para = text => '<div class="whitespace-pre-line">' + text + '</div>';
  const answer = blocks => '<div class="flex flex-col"><div><div>' + blocks +
    '<button>复制</button><button aria-label="更多">更多</button></div></div></div>';
  const second = answer(para("第一段") + para("第二段<b>！</b>") + '<button>选项</button>');
  const rows = '<div class="text-center">昨天</div>' + mine("新问题") + second;
  const both = [user("新问题"), bot("第一段\n第二段！")];
  const rootUrl = "https://muse.ai/";
  // A layout class mentioning the sidebar can sit above the entire chat.
  // Exclude the actual sidebar, including logs nested within it.
  const layout = (body, attrs = "") => '<div class="flex group/sidebar-wrapper" ' + attrs + '>' + body + '</div>';
  const rail = '<div class="chat-sidebar">' + hatch(answer(para("侧栏内容"))) + '</div>';
  const editor = '<form><textarea>未发出的草稿</textarea><button>发送</button></form>';
  const workspace = layout(rail + hatch(rows) + editor);
  equal(run(workspace, rootUrl).messages, both, "the shell must not hide the actual transcript");
  equal(summary(workspace, rootUrl), both[1], "widget must see the same reply, not the sidebar");
  equal(summary(layout(hatch(rows), 'aria-busy="true"'), rootUrl), null, "wait for the current reply");
  equal(summary(layout(hatch(rows), 'aria-busy="false"'), rootUrl), both[1], "resume when the page settles");
  for (const hidden of [
    layout(transcript + '<div hidden>' + hatch(rows) + '</div>'),
    '<div class="group/sidebar-wrapper mobile-Sidebar">' + hatch(rows) + '</div>',
    layout(rail), layout(hatch(rows), 'data-testid="sidebar"'), layout(hatch(rows), 'role="complementary"'),
    layout(hatch(rows), "data-private"), layout(hatch(rows), 'aria-hidden="true"'),
    '<div class="group/sidebar-wrapper sidebar">' + hatch(rows) + "</div>",
    '<aside>' + workspace + "</aside>", layout(hatch(rows) + hatch(rows)),
  ]) {
    equal(run(hidden, rootUrl), empty, "hidden, private, ambiguous or sidebar transcript");
    equal(summary(hidden, rootUrl), null, "no preview from a non-chat pane");
  }
  const annotated = chat({ extra: bubble(options) });
  const annotatedFeed = annotated.f.querySelector('[data-testid="message-list"]');
  annotatedFeed.className = "hatch-chat-scrollbar";
  annotatedFeed.setAttribute("role", "log");
  equal(annotated.current().allowChoices, true, "styling a verified feed must not remove verified options");
  const explicit = bubble(para("同一条") + para("两段"));
  equal(run(hatch(explicit), rootUrl).messages, [bot("同一条\n两段")], "explicit author without a column wrapper");
  equal(summary(hatch(explicit), rootUrl), bot("同一条\n两段"), "explicit author in standalone log");
  equal(run(hatch(rows), rootUrl).messages, both, "standalone Muse chat region, multiple paragraphs");
  equal(summary(hatch(rows), rootUrl), both[1], "native preview from the same chat region");
  for (const path of ["thread/main", "thread/abc_34", "thread/task%3A%20%E7%94%B2", "thread/a-b/?a=1"]) {
    equal(run(hatch(rows), rootUrl + path).messages, both, "Muse thread " + path);
    equal(summary(hatch(rows), rootUrl + path), both[1], "thread widget " + path);
    equal(run(transcript, rootUrl + path).messages.at(-1), bot("答"), "standard markup on thread " + path);
  }
  for (const path of ["thread/new", "thread/new/", "thread/%6Eew", "thread/", "thread/a/b", "thread/a%2Fb",
    "thread/%00", "thread/%20", "thread/%GG", "thread/settings", "c/connector", "hatch", "login"]) {
    equal(run(hatch(rows), rootUrl + path), empty, "not an active thread " + path);
    equal(summary(hatch(rows), rootUrl + path), null, "no preview outside thread " + path);
  }
  const quote = '<div class="hatch-chat-reply-context-bubble hatch-chat-reply-context-bubble-user">' +
    para("引用的问题") + '</div>';
  const enriched = mine("第一问") + answer(quote + para("我先看一下。") + para("收到。")) +
    '<div role="status">' + para("已读") + '</div><div class="text-center">刚刚</div>';
  equal(run(hatch(enriched), rootUrl).messages, [user("第一问"),bot("我先看一下。\n收到。")], "skip context, controls and dates");
  equal(summary(hatch(enriched), rootUrl), bot("我先看一下。\n收到。"), "do not quote a previous user");
  const extras = '<div class="flex flex-col"><div class="whitespace-pre-line">菜单</div></div>' +
    '<div role="textbox" contenteditable="true">未发送</div>';
  equal(run(hatch(rows) + extras, rootUrl).messages, both, "stay inside log");
  equal(run(hatch(rows) + hatch(enriched), rootUrl), empty, "ambiguous Muse panes");
  equal(summary(hatch(rows) + hatch(enriched), rootUrl), null, "ambiguous preview");
  equal(run('<div role="log">' + rows + '</div>', rootUrl), empty, "unscoped log is not a transcript");
  equal(run(hatch(para("未知区域") + '<button>' + para("隐藏按钮") + '</button>'), rootUrl), empty, "no loose text in timeline");
  equal(run(hatch(rows + '<form><textarea>未发送</textarea></form>') +
    '<form><textarea aria-label="Message Muse"></textarea><button>发送</button></form>', rootUrl).messages, both, "display-only, no editor binding");
  equal(summary(hatch(rows + mine("还在等")), rootUrl), null, "never show the user or old reply as latest");
  equal(summary(hatch(rows + '<div data-private>' + second + '</div>'), rootUrl), null, "private last message");
  equal(summary(hatch(rows + '<div data-streaming="true">' + second + '</div>'), rootUrl), null, "unfinished native block");
  equal(run(hatch(rows + answer(para("验证码") + para("示例数字"))), rootUrl).messages, both,
    "a sensitive reply can be split across blocks");
  for (const role of ["tool", "system"]) {
    const attr = 'data-sender="' + role + '"';
    equal(run(hatch(rows + '<div ' + attr + '>' + second + '</div>'), rootUrl).messages, both, "omit non-chat messages " + role);
    equal(run(list('<div ' + attr + '>内部事件</div>')), empty, "a sender marker cannot expose " + role);
  }
  equal(summary(hatch(rows + answer(para("密码：") + para("12345"))), rootUrl), null, "no partial sensitive preview");
  equal(summary(hatch(rows + '<div data-hatch-approval-surface="panel">' + second + '</div>'), rootUrl), null, "approval panel");
  // Closed choices remain mounted in the same log after later messages arrive.
  // Their text must not decide whether the latest reply can be previewed.
  const closedChoice = '<button type="button" disabled class="rounded-10 flex w-full text-start cursor-default">' +
    '把初稿先保存，等客户确认颜色再安排打样</button>';
  const earlier = '<div data-message-id="earlier" class="flex flex-col">' +
    '<div class="hatch-chat-groupable-bubble">' + para("如何安排？") + closedChoice + '</div></div>';
  const newest = mine("还有哪些步骤？") + answer(para("先量尺寸。") + para("再打样。") + para("核对效果。") + para("最后交付。"));
  const latestText = bot("先量尺寸。\n再打样。\n核对效果。\n最后交付。");
  equal(summary(hatch(earlier + newest), rootUrl), latestText, "a closed past choice is not a pending approval");
  equal(summary(hatch(newest + answer(para("待处理") + closedChoice)), rootUrl), null,
    "a disabled control in the latest turn still blocks");
  equal(summary(hatch(earlier.replace(" disabled", "") + newest), rootUrl), null,
    "a live confirmation still blocks");
  equal(summary(hatch(earlier.replace(" disabled", ' aria-disabled="true"') + newest), rootUrl), null,
    "an aria label alone does not disable a live action");
  equal(summary(hatch(earlier.replace(" disabled", ' disabled data-testid="approve"') + newest), rootUrl), null,
    "an explicit approval control takes precedence");
  equal(summary(hatch(earlier.replace(" disabled", ' disabled data-state="waiting_approval"') + newest), rootUrl), null,
    "a pending approval inside a disabled control is not a settled choice");
  equal(summary(hatch(earlier.replace(" disabled", ' disabled aria-label="批准"') + newest), rootUrl), null,
    "a named approval action is not an old choice");
  equal(summary(hatch(earlier.replace("等客户确认颜色", "停止生成") + newest), rootUrl), null, "stop is not a choice");
  equal(summary(hatch(closedChoice + newest), rootUrl), null, "unrelated controls in the chat are not old options");
  equal(summary(hatch(mine("说明" + closedChoice) + newest), rootUrl), null, "do not infer options in a user message");
  equal(summary(hatch(earlier + newest) + closedChoice, rootUrl), null, "an action outside the log still blocks");
  equal(summary(hatch(earlier + newest + '<button>允许</button>'), rootUrl), null, "live permission after old options");
  equal(summary(hatch(earlier + newest + mine("再等等")), rootUrl), null, "new question supersedes previous answer");
  // A published document is a separate, non-text item after the reply. Its
  // visual preview contains a long excerpt, which can include action words.
  const documentTile = '<div data-message-id="result"><div class="flex flex-col">' +
    '<div role="button" tabindex="0" data-testid="file-card" class="block max-w-full w-80 cursor-pointer">' +
    '<div class="pointer-events-none overflow-hidden"><div class="aspect-video"><img alt="封面"></div>' +
    '<span class="truncate">交付说明</span><p>文件里提及确认时间和授权范围。</p></div></div>' +
    '<button>更多</button></div></div>';
  const result = earlier + newest + documentTile;
  // A historical options group can occupy its own envelope with no marked
  // paragraph. Unlike a normal text reply this has no inferred sender.
  const disabledOption = closedChoice.replace(" disabled", ' disabled aria-disabled="true"');
  const alternative = disabledOption.replace(/>[^<]+</, ">使用其他颜色<");
  const separate = '<div data-message-id="choices"><div class="hatch-chat-groupable-bubble">' +
    '<div>上次的方案</div><div>' + disabledOption + alternative + '</div></div></div>';
  const archive = separate + newest + documentTile;
  equal(summary(layout(hatch(archive)), rootUrl), latestText, "a retired standalone options group before a file");
  equal(summary(hatch(archive + mine("稍后回复")), rootUrl), null, "wait for a new answer after a file");
  equal(summary(hatch(archive + mine("再问") + answer(para("已更新"))), rootUrl), bot("已更新"),
    "old choices and file cards do not suppress a subsequent reply");
  equal(summary(hatch(newest + separate), rootUrl), null, "a standalone group at the end is not a text reply");
  for (const change of [
    [" disabled", ""], ['aria-disabled="true"', 'aria-disabled="false"'], ["cursor-default", "cursor-pointer"],
    ['type="button"', 'type="submit"'], ["data-message-id", 'data-sender="user" data-message-id'],
    ["data-message-id", 'data-role="other" data-message-id'], ["data-message-id", "data-testid"],
    [' disabled', ' disabled title="确认"'], [' disabled', ' disabled data-testid="permission"'],
    ["等客户确认颜色", "停止生成"], [alternative, ""], [alternative, alternative + '<button type="button">继续</button>'],
  ]) {
    const stale = separate.replace(...change);
    equal(summary(hatch(stale + newest + documentTile), rootUrl), null, "an unrecognized former action remains gated " + change[1]);
  }
  equal(summary(hatch(result), rootUrl), latestText, "the native preview contains only the text sent with a document");
  equal(run(hatch(result), rootUrl).messages.at(-1), latestText, "no document caption in card text");
  equal(summary(hatch(result + mine("继续")), rootUrl), null, "document is not a fallback for a pending question");
  equal(summary(hatch(result + mine("继续") + answer(para("好了"))), rootUrl), bot("好了"),
    "an earlier document does not suppress future replies");
  equal(summary(hatch(newest + mine("补充资料") + documentTile), rootUrl), null, "a user followed by a document");
  equal(summary(hatch(documentTile), rootUrl), null, "a document alone has no reply");
  const nextReply = mine("继续") + answer(para("新答复"));
  for (const [body, expected] of [
    [result, latestText], [result + nextReply, bot("新答复")],
    [result.replace("w-80", "w-auto") + nextReply, null],
    [result.replace('tabindex="0"', "") + nextReply, null],
  ]) {
    fixture.innerHTML = hatch(body);
    let reads = 0;
    const tile = fixture.querySelector('[data-testid="file-card"]');
    for (const node of [tile, tile.querySelector("p")]) {
      for (const key of ["innerText", "textContent", "childNodes"]) {
        Object.defineProperty(node, key, { get() { reads++; throw Error("document body accessed"); } });
      }
    }
    equal(JSON.parse(preview(new URL(rootUrl))), expected, "omit document excerpt");
    equal(reads, 0, "no document body reads");
  }
  for (const change of [
    ['data-message-id', 'data-sender="user" data-message-id'],
    ['data-message-id', 'data-sender="tool" data-message-id'],
    ['data-message-id', 'data-private data-message-id'],
    ['data-message-id', 'data-state="streaming" data-message-id'],
    ['data-message-id', 'data-hatch-approval-surface="dialog" data-message-id'],
    ['data-testid', 'data-state="waiting_approval" data-testid'],
    ['data-testid', 'aria-label="授权" data-testid'],
    ['data-testid', 'title="确认" data-testid'],
    ['file-card', 'approval'],
    ['file-card', 'confirm'],
    ['file-card', 'generic-card'],
    ['file-card', 'profile-card'],
    ['<img alt="封面">', ''],
    ['<p>', '<button type="button">确认</button><p>'],
    ['<p>', '<span role="checkbox" tabindex="0">确认授权</span><p>'],
    ['<p>', '<select><option>允许</option></select><p>'],
    ['<p>', '<textarea>草稿</textarea><p>'],
    ['<p>', '<span data-sensitive>私密</span><p>'],
    ['<button>更多', '<div data-sender="user">又问</div><button>更多'],
    ['<button>更多', '<div data-sender="tool">工具播报</div><button>更多'],
    ['<button>更多', '<div data-role="assistant">新内容</div><button>更多'],
    ['<button>更多', '<div>未识别的新内容</div><button>更多'],
    ['更多', '拒绝'],
  ]) equal(summary(hatch(newest + documentTile.replace(...change)), rootUrl), null,
    "an ambiguous, private or actionable item still blocks " + change[1]);
  // Keep the same live log mounted, as in a WebView after the user sends.
  fixture.innerHTML = layout(hatch(rows));
  const log = fixture.querySelector('[role="log"]');
  const loc = new URL(rootUrl);
  log.insertAdjacentHTML("beforeend", mine("新发的一句"));
  equal(JSON.parse(read(loc)).messages.at(-1), user("新发的一句"), "new question in the same view");
  equal(JSON.parse(preview(loc)), null, "do not cache a question");
  log.insertAdjacentHTML("beforeend", answer(para("新回复") + para("下一段")));
  const current = JSON.parse(read(loc));
  equal(current.messages.at(-1), bot("新回复\n下一段"), "new response in the same view");
  equal([current.canSend,current.allowChoices], [false,false], "a log does not authorize a click");
  equal(JSON.parse(preview(loc)), bot("新回复\n下一段"), "new reply in native preview");

  const attributed = (attr, text) => '<div ' + attr + '>' + answer(para(text)) + '</div>';
  for (const attr of ['data-sender="human"', 'data-sender="self"', 'data-role="user"', 'data-hatch-message="me"']) {
    equal(summary(hatch(rows + attributed(attr, "我的话")), rootUrl), null, "never infer a user as Muse " + attr);
    equal(run(hatch(attributed(attr, "我的话")), rootUrl).messages, [user("我的话")], "one user row " + attr);
  }
  for (const tag of ["tool", "system", "unknown"]) {
    equal(summary(hatch(rows + attributed('data-sender="' + tag + '"', "日志")), rootUrl), null, "not a Muse answer");
  }
  const quoted = '<div class="hatch-chat-reply-context-bubble-user">' + mine("旧提问") + '</div>';
  equal(summary(hatch(answer(quoted + para("回复"))), rootUrl), bot("回复"), "quoted question before reply");
  equal(run(hatch(answer(para("回复<blockquote>引用</blockquote>"))), rootUrl).messages, [bot("回复")], "quoted text nested in paragraph");
  equal(summary(hatch(answer(para("开头") + '<div data-private>' + para("隐藏") + '</div>' + para("结尾"))), rootUrl),
    null, "never reassemble an incomplete private reply");
  for (const sender of ["assistant","human","unknown"]) {
    const supplemental = '<div data-sender="' + sender + '">提示</div>';
    const pending = chat({extra:bubble("提问", "user") + supplemental}).current();
    equal([pending.canSend, pending.allowChoices], [false,false], "new role-only rows do not grant send " + sender);
  }

  for (const attr of ['data-sender="assistant"', 'data-role="bot"', 'data-sender="self"']) {
    const envelope = '<div ' + attr + '><span data-testid="message-bubble">' + options + '</span></div>';
    const candidate = chat({extra:envelope});
    const result = candidate.current();
    equal([result.canSend, result.allowChoices, candidate.attempt(result.revision), candidate.events.length],
      [false,false,false,0], "a sender-only parent must not enable actions " + attr);
  }
  const thread = (html, controls = "") => main(list(bubble("旧消息") + bubble("问", "user") + html) + controls);
  equal(summary(transcript), bot("答"), "read-only reply without a composer");
  equal(summary(list(bubble("仅供查看"))), bot("仅供查看"), "dedicated feed without a main");
  equal(summary(main(nested)), bot("甲乙\n丙\n丁"), "last bubble in a multi-author turn");
  equal(summary(thread(bubble("答<button>复制</button><time>12:20</time>"))), bot("答"), "skip controls");
  for (const row of [
    '<div data-sender="assistant">答</div>',
    '<div data-message-id="a" data-sender="assistant">答</div>',
    '<div data-message-id="a"><span data-sender="assistant">答</span></div>',
    '<div data-role="model" data-status="done">答</div>',
    '<div data-state="completed" data-sender="muse">答</div>',
    '<div data-sender="assistant"><span data-testid="message-bubble">答</span></div>',
  ]) equal(summary(thread(row)), bot("答"), "explicit widget speaker " + row);
  equal(summary('<div data-sender="assistant">答</div>'), null, "a speaker alone does not identify a transcript");
  equal(run(thread('<div data-sender="assistant">答</div>')).messages.at(-1), bot("答"),
    "the card must also see a sender-only reply in a dedicated feed");
  for (const tail of [
    '<div data-sender="user">提问</div>', '<div data-sender="self">提问</div>',
    '<div data-sender="unknown">未知来源</div>', '<div data-state="streaming">生成中</div>',
  ]) equal(summary(thread(bubble("旧答") + tail)), null, "do not fall back to a stale reply " + tail);
  for (const status of ["streaming", "generating", "waiting_approval", "waiting-approval"]) {
    for (const attr of ["data-status", "data-state"]) {
      const busy = '<div ' + attr + '="' + status + '">';
      equal(summary(thread(busy + bubble("答") + "</div>")), null, "unfinished container " + busy);
      equal(summary(thread(bubble(busy + "答</div>"))), null, "unfinished fragment " + busy);
    }
  }
  const choices = '<div class="choices"><button type="button">确认</button><button type="button">换一个</button></div>';
  equal(summary(thread(bubble("哪个标题更合适？" + choices))), bot("哪个标题更合适？"), "inline answer choices");
  equal(summary(thread(bubble("答"), choices)), null, "a confirm button outside the reply still blocks");
  equal(summary(thread(bubble("请求授权访问目录" + choices))), null, "an authorization prompt is not an answer choice");
  equal(summary(thread(bubble("确认删除文件？" + choices))), null, "destructive confirmation");
  equal(summary(thread(bubble("答" + choices.replace("确认", "确认授权")))), null, "permission action in choices");
  equal(summary(thread(bubble("答" + choices.replace("button\"", "submit\"")))), null, "submit action in choices");
  equal(summary(thread(bubble("答" + choices.replace("换一个", "取消")))), null, "confirm and cancel pair");
  equal(summary(thread(bubble("答<button>确认</button>"))), null, "ambiguous confirmation");
  equal(chat({ extra: bubble("哪个标题更合适？" + choices) }).current().canSend, false, "card send remains locked");
  equal(summary(thread(bubble('<p>参考<a href="https://example.invalid/">这本书</a></p>' +
    '<pre><code>not shared</code></pre><p>明天再看</p>'))), bot("参考这本书\n[代码]\n明天再看"),
    "keep the surrounding paragraphs, never the link address or code");
  equal(summary(thread(bubble('普通<a href="#ref">https://example.invalid/</a><a>无地址</a>' +
    '<span hidden>不要显示</span><script type="text/plain">private<\/script>'))), bot("普通无地址"), "visible anchor text only");
  equal(summary(thread(bubble("请读 [资料](https://example.invalid/read) 再答"))), bot("请读 资料 再答"), "Markdown link");
  equal(summary(thread(bubble("请读 <a>https://<span>example.invalid/read</span></a> 再答"))),
    bot("请读  再答"), "a formatted address is still an address");
  equal(summary(thread(bubble("开头\n~~~js\nredacted()\n~~~\n结尾"))),
    bot("开头\n[代码]\n结尾"), "literal Markdown code block");
  equal(summary(thread(bubble("🙂".repeat(550)))), bot("🙂".repeat(512)), "bound the widget payload by code point");
  equal(summary(main(list(bubble("旧回复") + '<div data-role="assistant" data-private>不显示</div>'))), null,
    "do not fall back when the last turn is private");
  for (const text of ["密码：\nDemo-Only!", "<p>API key:</p><p>fixture-value</p>",
    "前文<br>验证码<br>1234", "示例\npassword=fixture-value\n后文"]) {
    equal(summary(thread(bubble(text))), null, "a sensitive line suppresses the whole widget reply");
  }
  for (const editor of ["textarea", "div"]) {
    const draft = chat({ initial: "private draft", editor });
    let reads = 0;
    for (const key of ["value", "childNodes", "innerText", "textContent"]) {
      Object.defineProperty(draft.box, key, { get() { reads++; throw Error("draft accessed"); } });
    }
    equal([JSON.parse(preview(draft.location)), reads, draft.events], [bot("请选择"), 0, []], "ignore draft " + editor);
  }
  for (const config of [
    [bubble("等待", "user")], [bubble("未知", "other")], ['<div class="assistant message-bubble">猜测</div>'],
    [bubble('<span data-private>私密内容</span>')], [bubble("https://example.invalid/")],
    [bubble('<div data-streaming="true">未完成</div>')], [bubble("中间态"), '<button aria-label="Stop generating"></button>'],
    [bubble("中间态"), '<div data-testid="approval">审批</div>'], [bubble("中间态"), '<button>允许</button>'],
    [bubble("中间态"), '<div aria-busy="true">生成中</div>'], [bubble("中间态"), '<dialog open>确认</dialog>'],
    [bubble("中间态"), list(bubble("另一窗口"))], [bubble("中间态"), unrelated],
    ['<div data-role="user">' + bubble("歧义") + "</div>"],
    ['<div data-role="user" data-message-author-role="assistant">歧义</div>'],
    ['<div data-sender="assistant">答<span data-sender="user">提问</span></div>'],
    [bubble('答<a data-sender="user">提问</a>')],
    [bubble('答<a><span data-role="human">提问</span></a>')],
    ['<div data-sender="user"><div data-sender="assistant">答</div></div>'],
  ]) equal(summary(thread(...config)), null, "unavailable widget tail " + JSON.stringify(config));
  equal(summary(transcript + main(list(bubble("另一窗口")))), null, "widget rejects multiple main panes");
  equal(summary(transcript, "https://muse.ai/settings"), null, "never read a settings page");
  equal(summary(transcript, "https://muse.ai.invalid/chat"), null, "never read an untrusted origin");
  for (const [name, value] of [["__maamWebReplyTracker", { pending: true }], ["__maamGroupJobs", { busy: true }]]) {
    window[name] = value;
    equal(summary(transcript), null, "pending chat " + name);
    delete window[name];
  }
  // Invoke the actual page watcher as Rust does. The timer never fires in
  // this fixture, modelling a background tab where WebKit suspends timers.
  fixture.innerHTML = layout(hatch(rows) + rail + '<textarea aria-label="Message Muse"></textarea>');
  const watcherUrl = new URL("https://muse.ai/thread/main");
  let now = 10000;
  const waitForMutation = async () => { await Promise.resolve(); now += 3000; };
  install(watcherUrl, { now: () => now }, () => 1, () => {});
  const pop = () => window.__maamPopWebReply();
  const start = () => {
    const field = fixture.querySelector("textarea");
    field.value = "再来一条";
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    field.value = "";
    equal(window.__maamWebReplyTracker.pending, true, "watcher armed");
    equal(window.__maamWebReplyTracker.sentNorm, "", "Hatch watcher does not store the sent text");
  };
  const activeFeed = fixture.querySelector('[role="log"]');
  for (let seq = 1; seq <= 2; seq++) {
    start();
    activeFeed.insertAdjacentHTML("beforeend", mine("再来一条"));
    await waitForMutation();
    equal(pop(), null, "a posted question is not a reply");
    activeFeed.insertAdjacentHTML("beforeend", '<div data-state="streaming">' + answer(para("内容相同")) + '</div>');
    await waitForMutation();
    equal(pop(), null, "wait for the end of a streamed response");
    activeFeed.lastElementChild.removeAttribute("data-state");
    activeFeed.lastElementChild.querySelector(".whitespace-pre-line").textContent = "内容相同";
    await waitForMutation();
    equal(pop(), {seq,snippet:"网页会话收到新回复"}, "fresh web turn wakes the card without polling the transcript");
    equal(pop(), null, "one completion per reply");
    equal(JSON.parse(preview(watcherUrl)), bot("内容相同"), "pending cleared before preview");
  }
  start();
  activeFeed.insertAdjacentHTML("beforeend", mine("等待完整回复"));
  for (const attr of ['data-hatch-chat-idea-row', 'data-sender="human"', 'data-role="tool"', 'data-sender="unknown"', 'contenteditable', 'inert',
    'role="menuitem"', 'role="alert"', 'class="attachment"', 'class="draft"']) {
    activeFeed.insertAdjacentHTML("beforeend", '<div ' + attr + '>' + answer(para("非回复")) + '</div>');
    await waitForMutation();
    equal(pop(), null, "not an assistant update " + attr);
    activeFeed.lastElementChild.remove();
  }
  activeFeed.insertAdjacentHTML("beforeend", para("列表外的提示"));
  await waitForMutation();
  equal(pop(), null, "loose text is not a new turn");
  activeFeed.lastElementChild.remove();
  activeFeed.insertAdjacentHTML("beforeend", answer(para("未完成")));
  const evolving = activeFeed.lastElementChild;
  for (const attr of ['data-streaming="true"', 'data-status="sending"', 'data-state="queued"', 'aria-busy="true"']) {
    activeFeed.insertAdjacentHTML("beforeend", "<div " + attr + ">等待中</div>");
    await waitForMutation();
    equal(pop(), null, "do not consume the completion before a busy sibling settles " + attr);
    activeFeed.lastElementChild.remove();
  }
  evolving.querySelector(".whitespace-pre-line").textContent = "最终文字";
  await waitForMutation();
  equal(pop(), {seq:3,snippet:"网页会话收到新回复"}, "the actual completion still wakes the card");
  equal(JSON.parse(preview(watcherUrl)), bot("最终文字"), "final text available at wake-up");
  fixture.insertAdjacentHTML("beforeend", '<div aria-hidden="true">' + hatch(rows) +
    '<div aria-busy="true">隐藏</div></div>');
  for (const path of ["/", "/chat", "/chat/current", "/thread/main"]) {
    watcherUrl.pathname = path;
    start();
    activeFeed.insertAdjacentHTML("beforeend", mine("下一问") + answer(para("新回复")));
    fixture.insertAdjacentHTML("beforeend", '<div data-streaming="true">生成中</div>');
    await waitForMutation();
    equal(pop(), null, "external busy indicator " + path);
    fixture.lastElementChild.remove();
    await waitForMutation();
    equal(pop()?.snippet, "网页会话收到新回复", "ignore a hidden duplicate chat " + path);
    equal(JSON.parse(preview(watcherUrl)), bot("新回复"), "active log only " + path);
  }
  start();
  watcherUrl.pathname = "/thread/another";
  activeFeed.insertAdjacentHTML("beforeend", answer(para("另一个话题")));
  await waitForMutation();
  equal(pop(), null, "no cross-thread completion");
  equal(window.__maamWebReplyTracker.pending, false, "navigation does not strand pending state");
  return checks;
}

const html = '<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" ' +
  'content="default-src \'none\'; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'">' +
  '<div id="fixture"></div><output></output><script>try {' +
  'const read = function(location){return (\n' + probe + '\n(false))};' +
  'const widget = function(location){return (\n' + probe + '\n(true))};' +
  'const install = function(location,Date,setInterval,clearInterval){const initHost=location.hostname;\n' + watcher + '\n};' +
  '(' + check.toString() + ')(read,' + send + ',widget,install).then(' +
  'n=>document.querySelector("output").textContent="passed "+n,' +
  'e=>document.querySelector("output").textContent="failed "+e.message);' +
  '} catch(e) {document.querySelector("output").textContent="failed "+e.message;}</script>';
await runCardFixture("Muse card web transcript", html);
