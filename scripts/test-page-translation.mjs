// Run with node scripts/test-page-translation.mjs. No network or user pages.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../src-tauri/src/session_manager/page_translation.js", import.meta.url), "utf8");
function text(data, options = {}) {
  return {
    nodeType: 3, isConnected: true, data,
    parentElement: {
      closest: (selector) => options.inside && selector.split(",").includes(options.inside),
      checkVisibility: () => !options.hidden,
      isContentEditable: !!options.editable,
    },
  };
}

function fixture(nodes) {
  let change, hide;
  const body = { isConnected: true, nodes };
  const document = {
    body,
    createTreeWalker(root) {
      let i = 0;
      return { nextNode: () => root.nodes[i++] };
    },
  };
  const window = {
    addEventListener(event, listener) { if (event === "pagehide") hide = listener; },
    removeEventListener() { hide = undefined; },
  };
  const location = { href: "https://example.test/article", protocol: "https:" };
  const env = {
    document, window, location, Node: { TEXT_NODE: 3 }, NodeFilter: { SHOW_TEXT: 4 },
    MutationObserver: class {
      constructor(fn) { change = fn; }
      observe() {}
      disconnect() { change = undefined; }
    },
  };
  assert.equal(runInNewContext("("+source+")('test')", env), true);
  const page = window.__agentMeTranslation;
  return {
    page, window, location, document, hide: () => hide(),
    take: () => JSON.parse(runInNewContext("JSON.stringify(window.__agentMeTranslation.take())", env)),
    append(...fresh) {
      nodes.push(...fresh);
      change([{ type: "childList", addedNodes: fresh }]);
    },
    edit(node, value) {
      node.data = value;
      change([{ type: "characterData", target: node }]);
    },
  };
}

{
  const a = text("  Blue sky "), b = text("Blue sky"), c = text("A river");
  const { page, take, append, edit, window } = fixture([
    a, b, c, text("已经是中文"), text("Hidden", { hidden: true }), text("Draft", { editable: true }),
    text("example@example.test"), text("https://example.test/sample"),
    ...["form", "input", "textarea", "select", "code", "[contenteditable]", "[role=textbox]",
      "[data-private]", "[translate=no]"].map(inside => text("Skip", { inside })),
  ]);
  assert.deepEqual(take(), ["Blue sky", "A river"]);
  edit(c, "First day");
  assert.equal(page.apply(["蓝天", "河流"]), true);
  assert.deepEqual([a.data, b.data, c.data], ["  蓝天 ", "蓝天", "First day"]);
  const more = text("Blue sky"), added = text("Green meadow");
  append(more, added);
  assert.deepEqual(take(), ["First day", "Green meadow"]);
  assert.equal(more.data, "蓝天");
  added.parentElement.isContentEditable = true;
  page.apply(["第一天", "草地"]);
  assert.equal(added.data, "Green meadow");
  assert.deepEqual(take(), []);
  edit(b, "Updated by site");
  page.restore();
  assert.equal(window.__agentMeTranslation, undefined);
  assert.deepEqual([a.data, b.data, c.data, more.data], ["  Blue sky ", "Updated by site", "First day", "Blue sky"]);
}

{
  const items = Array.from({ length: 35 }, (_, i) => text("Line " + i));
  const { page, take, hide } = fixture(items);
  const first = take();
  assert.equal(first.length, 32);
  items[32].data = "new@example.test";
  items[33].parentElement.isContentEditable = true;
  page.apply(first.map(() => "文本"));
  assert.deepEqual(take(), ["Line 34"]);
  hide();
  assert.equal(page.apply(["迟到的译文"]), false);
  assert.equal(items[0].data, "Line 0");
  assert.equal(items[34].data, "Line 34");
}

{
  const paragraph = text("A long line of text. ".repeat(260));
  const { page, take, location } = fixture([paragraph]);
  for (let i = 0; i < 5; i++) {
    const parts = take();
    if (!parts.length) break;
    assert.ok(parts.join("\n").length <= 3600);
    assert.equal(page.apply(parts.map(() => "文字")), true);
  }
  assert.match(paragraph.data, /^文字(文字)+ $/);
  location.href += "/next";
  assert.equal(take(), null);
  assert.equal(paragraph.data, "A long line of text. ".repeat(260));
}
console.log("Translation privacy, live updates, deduplication, batching, navigation and restore passed.");
