// Injected only into the specific document whose translation button was pressed.
// The host takes text batches. The page cannot initiate a network translation.
((id) => {
  if (!document.body || !/^https?:$/.test(location.protocol) || document.designMode === "on") return false;
  window.__agentMeTranslation?.restore?.();
  const page = location.href;
  const skip = [
    "script", "style", "template", "noscript", "iframe", "object", "svg", "math",
    "form", "input", "textarea", "select", "option", "datalist", "pre", "code", "kbd", "samp",
    "[hidden]", "[inert]", "[aria-hidden=true]", "[translate=no]", ".notranslate", "[data-private]",
    "[contenteditable]", "[role=textbox]", "[role=searchbox]", "[role=combobox]", "[role=spinbutton]"
  ].join(",");
  const translated = new WeakMap();
  const cache = new Map();
  const dirty = new Set([document.body]);
  const queue = new Set();
  let batch = null;

  function visit(root, fn) {
    if (!root) return;
    if (root.nodeType === Node.TEXT_NODE) return fn(root);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) fn(node);
  }

  function readable(node) {
    const el = node.parentElement;
    if (!el || !node.isConnected || document.designMode === "on" || el.isContentEditable) return false;
    if (translated.get(node)?.output === node.data) return false;
    const text = node.data.trim();
    if (!text || !/\p{L}/u.test(text.replace(/\p{Script=Han}/gu, ""))) return false;
    if (/(?:https?:\/\/|www\.|@|(?:password|passcode|api[_ -]?key|token|验证码|密码)\s*[=:：]|\b[A-Za-z0-9_-]{36,}\b)/i.test(text)) return false;
    if (el.closest(skip)) return false;
    if (el.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) === false) return false;
    if (!el.checkVisibility && (!el.getClientRects().length || getComputedStyle(el).visibility === "hidden")) return false;
    return true;
  }

  function replace(node, raw, parts) {
    if (node.data !== raw || !readable(node) || !parts.every(part => cache.has(part))) return;
    const output = raw.replace(/\S[\s\S]*\S|\S/u, () => parts.map(part => cache.get(part)).join(""));
    translated.set(node, { raw, output });
    if (output !== raw) node.data = output;
    queue.delete(node);
  }

  const observer = new MutationObserver(records => {
    for (const record of records) {
      if (record.type === "childList") {
        for (const node of record.addedNodes) dirty.add(node);
      } else if (translated.get(record.target)?.output !== record.target.data || record.type === "attributes") {
        dirty.add(record.target);
      }
    }
    if (dirty.size > 500) {
      dirty.clear();
      dirty.add(document.body);
    }
  });

  function restore() {
    observer.disconnect();
    window.removeEventListener("pagehide", restore);
    visit(document.body, node => {
      const prev = translated.get(node);
      if (prev && prev.output === node.data) node.data = prev.raw;
    });
    batch = null;
    cache.clear();
    dirty.clear();
    queue.clear();
    delete window.__agentMeTranslation;
  }

  function current() {
    if (page === location.href && document.body) return true;
    restore();
    return false;
  }

  function take() {
    if (!current()) return null;
    if (batch) return [];
    for (const root of dirty) if (root?.isConnected) visit(root, node => queue.add(node));
    dirty.clear();
    const texts = new Set();
    const nodes = [];
    let size = 0;
    for (const node of queue) {
      // A queued node can become private or editable while the last batch is in flight.
      if (!readable(node)) { queue.delete(node); continue; }
      const raw = node.data;
      // Split long paragraphs without cutting surrogate pairs. One line per item.
      const parts = raw.trim().replace(/\s+/gu, " ").match(/.{1,1600}/gu) || [];
      if (parts.every(part => cache.has(part))) {
        replace(node, raw, parts);
        continue;
      }
      nodes.push({ node, raw, parts });
      for (const part of parts) {
        if (cache.has(part) || texts.has(part)) continue;
        if (size + part.length + 1 > 3600 || texts.size >= 32) break;
        texts.add(part);
        size += part.length + 1;
      }
      if (size >= 2000 || texts.size >= 32) break;
    }
    if (!texts.size) return [];
    batch = { nodes, texts: [...texts] };
    return batch.texts;
  }

  function apply(values) {
    if (!current() || !batch || batch.texts.length !== values.length) return false;
    batch.texts.forEach((key, i) => cache.set(key, values[i]));
    for (const {node, raw, parts} of batch.nodes) replace(node, raw, parts);
    batch = null;
    while (cache.size > 1500) cache.delete(cache.keys().next().value);
    return true;
  }

  window.__agentMeTranslation = { id, take, apply, restore };
  observer.observe(document.body, {
    childList: true, characterData: true, subtree: true,
    attributes: true, attributeFilter: ["hidden", "aria-hidden", "translate", "contenteditable", "inert", "data-private"]
  });
  window.addEventListener("pagehide", restore, {once:true});
  return true;
})
