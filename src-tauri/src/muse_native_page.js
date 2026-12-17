// Clean-room DOM inspection & interaction driver injected on-demand into AgentMe WebViews
// for Muse's native browser channel (macOS WKWebView & Windows WebView2).
(function () {
  "use strict";

  function randomHex32() {
    var out = "";
    if (
      typeof crypto !== "undefined" &&
      crypto &&
      typeof crypto.getRandomValues === "function"
    ) {
      var bytes = new Uint8Array(16);
      crypto.getRandomValues(bytes);
      for (var i = 0; i < bytes.length; i++) {
        out += ("0" + bytes[i].toString(16)).slice(-2);
      }
      return out;
    }
    for (var j = 0; j < 4; j++) {
      var chunk = (((Math.random() * 0x100000000) ^ (Date.now() >>> j)) >>> 0).toString(16);
      out += ("00000000" + chunk).slice(-8);
    }
    return out.slice(0, 32);
  }

  if (!window.__agentmeNativePage) {
    window.__agentmeNativePage = {
      docId: "doc_" + randomHex32(),
      vpScope: "vp_" + randomHex32() + "_0000000000000000_0000000000000000",
      nextRef: 1,
      refToEl: new Map(),
      elToRef: new WeakMap(),
    };
  }

  var state = window.__agentmeNativePage;
  if (!/^doc_[0-9a-f]{32}$/.test(String(state.docId || ""))) {
    state.docId = "doc_" + randomHex32();
  }
  if (!/^vp_[0-9a-f]{32}_0{16}_0{16}$/.test(String(state.vpScope || ""))) {
    state.vpScope = "vp_" + randomHex32() + "_0000000000000000_0000000000000000";
  }

  function ensureRef(el) {
    if (!el || !(el instanceof Element)) return null;
    var existing = state.elToRef.get(el);
    if (existing && state.refToEl.get(existing) === el) {
      return existing;
    }
    var ref = "el_" + state.nextRef++;
    state.elToRef.set(el, ref);
    state.refToEl.set(ref, el);
    return ref;
  }

  function isElementVisible(el, rect) {
    if (!el || !(el instanceof Element)) return false;
    rect = rect || el.getBoundingClientRect();
    if (!(rect.width > 0.5 && rect.height > 0.5)) return false;
    var style = window.getComputedStyle(el);
    if (
      !style ||
      style.display === "none" ||
      style.visibility === "hidden" ||
      parseFloat(style.opacity || "1") === 0
    ) {
      return false;
    }
    return true;
  }

  function inferRole(el) {
    var explicit = (el.getAttribute("role") || "").trim().toLowerCase();
    if (explicit) return explicit;
    var tag = el.tagName.toLowerCase();
    if (tag === "a" && el.hasAttribute("href")) return "link";
    if (tag === "button") return "button";
    if (tag === "select") return "combobox";
    if (tag === "textarea") return "textbox";
    if (tag === "input") {
      var type = (el.getAttribute("type") || "text").toLowerCase();
      if (type === "checkbox") return "checkbox";
      if (type === "radio") return "radio";
      if (type === "submit" || type === "button" || type === "reset") {
        return "button";
      }
      if (type === "search") return "searchbox";
      return "textbox";
    }
    if (el.isContentEditable) return "textbox";
    if (el.getAttribute("tabindex") != null || el.hasAttribute("onclick")) {
      return "button";
    }
    return tag;
  }

  function inferLabel(el) {
    var aria = (el.getAttribute("aria-label") || "").trim();
    if (aria) return aria.slice(0, 140);
    var labelledBy = (el.getAttribute("aria-labelledby") || "").trim();
    if (labelledBy) {
      var parts = labelledBy
        .split(/\s+/)
        .map(function (id) {
          var target = document.getElementById(id);
          return target ? (target.innerText || target.textContent || "").trim() : "";
        })
        .filter(Boolean);
      if (parts.length > 0) return parts.join(" ").slice(0, 140);
    }
    if (el.labels && el.labels.length > 0) {
      var labelTexts = [];
      for (var i = 0; i < el.labels.length; i++) {
        var lt = (el.labels[i].innerText || el.labels[i].textContent || "").trim();
        if (lt) labelTexts.push(lt);
      }
      if (labelTexts.length > 0) return labelTexts.join(" ").slice(0, 140);
    }
    var txt = (el.innerText || el.textContent || "").replace(/\s+/g, " ").trim();
    if (txt) return txt.slice(0, 140);
    var ph = (el.getAttribute("placeholder") || "").trim();
    if (ph) return ph.slice(0, 140);
    var title = (el.getAttribute("title") || "").trim();
    if (title) return title.slice(0, 140);
    var alt = (el.getAttribute("alt") || "").trim();
    if (alt) return alt.slice(0, 140);
    var name = (el.getAttribute("name") || "").trim();
    if (name) return name.slice(0, 140);
    return null;
  }

  function buildMetadata(scope) {
    var vw = Math.max(window.innerWidth || 0, 320);
    var vh = Math.max(window.innerHeight || 0, 240);
    var docEl = document.documentElement;
    var scrollH = Math.max(
      docEl ? docEl.scrollHeight : 0,
      document.body ? document.body.scrollHeight : 0,
      vh
    );
    return {
      url: String(window.location.href || ""),
      title: String(document.title || ""),
      viewport: {
        width: vw,
        height: vh,
        deviceScaleFactor: null,
        scope: state.vpScope,
        scrollX: Math.round(window.scrollX || 0),
        scrollY: Math.round(window.scrollY || 0),
        scrollMaxY: Math.max(0, Math.round(scrollH - vh)),
      },
      contentType: String(document.contentType || "text/html"),
    };
  }

  function collectVisibleText(scope) {
    var root = document.body || document.documentElement;
    if (!root) return "";
    if (scope !== "fullPage") {
      // Prioritize text nodes / blocks intersecting viewport, plus page header summary
      var vh = window.innerHeight || 800;
      var blocks = root.querySelectorAll(
        "h1, h2, h3, h4, p, li, td, th, dt, dd, label, button, a, summary, pre, blockquote"
      );
      var out = [];
      var seen = new Set();
      var charBudget = 0;
      for (var i = 0; i < blocks.length && charBudget < 24000; i++) {
        var b = blocks[i];
        var rect = b.getBoundingClientRect();
        if (rect.bottom < -120 || rect.top > vh + 120 || !isElementVisible(b, rect)) continue;
        var t = (b.innerText || "").replace(/\s+/g, " ").trim();
        if (!t || seen.has(t)) continue;
        seen.add(t);
        out.push(t);
        charBudget += t.length + 1;
      }
      if (out.length > 0) {
        return out.join("\n").slice(0, 24000);
      }
    }
    var full = (root.innerText || root.textContent || "").trim();
    return full.slice(0, 32000);
  }

  function collectControlFacts(scope) {
    var selector =
      "a[href], button, input, textarea, select, [role='button'], [role='link'], [role='textbox'], [role='checkbox'], [role='radio'], [role='combobox'], [role='menuitem'], [role='tab'], [contenteditable='true'], [tabindex]:not([tabindex='-1'])";
    var nodes = document.querySelectorAll(selector);
    var vh = window.innerHeight || 800;
    var vw = window.innerWidth || 1280;
    var facts = [];
    // The document may outlive many SPA routes. Release detached nodes between observations.
    state.refToEl.forEach(function (el, ref) {
      if (!el.isConnected) state.refToEl.delete(ref);
    });
    for (var i = 0; i < nodes.length && facts.length < 180; i++) {
      var el = nodes[i];
      var rect = el.getBoundingClientRect();
      if (scope !== "fullPage") {
        if (
          rect.bottom < -40 ||
          rect.top > vh + 40 ||
          rect.right < -40 ||
          rect.left > vw + 40
        ) {
          continue;
        }
      }
      if (!isElementVisible(el, rect)) continue;
      var ref = ensureRef(el);
      if (!ref) continue;
      var lbl = inferLabel(el);
      facts.push({
        reference: ref,
        role: inferRole(el),
        name: lbl || "",
        displayLabel: lbl,
        credentialFillUrl: String(window.location.href || ""),
      });
    }
    return facts;
  }

  function buildObservation(scope) {
    var useScope = scope === "fullPage" ? "fullPage" : "viewport";
    return {
      blockingLocator: null,
      redactions: null,
      viewMotion: null,
      renderFence: null,
      text: collectVisibleText(useScope),
      scope: useScope,
      document: state.docId,
      metadata: buildMetadata(useScope),
      signals: [],
      signalDiagnostics: null,
      controlFacts: collectControlFacts(useScope),
    };
  }

  function resolveElement(target) {
    if (!target) return null;
    if (typeof target === "string") {
      if (state.refToEl.has(target)) {
        var elByStr = state.refToEl.get(target);
        return elByStr && elByStr.isConnected ? elByStr : null;
      }
      if (/^el_\d+$/.test(target)) return null;
      try {
        return document.querySelector(target);
      } catch (_) {
        return null;
      }
    }
    if (typeof target === "object") {
      var ref = target.ref || target.reference || target.id || target.controlId;
      if (typeof ref === "string" && state.refToEl.has(ref)) {
        var el = state.refToEl.get(ref);
        return el && el.isConnected ? el : null;
      }
      if (target.ref || target.reference || target.controlId) return null;
      var sel = target.selector || target.css;
      if (typeof sel === "string" && sel) {
        try {
          return document.querySelector(sel);
        } catch (_) {
          return null;
        }
      }
    }
    return null;
  }

  function elementNotFound(msg) {
    return { ok: false, code: "staleRef", message: msg || "未找到目标页面元素" };
  }

  function editableTarget(el) {
    if (!el || !el.isConnected || el.disabled || el.readOnly ||
        safeAttr(el, "aria-disabled") === "true" || safeAttr(el, "aria-readonly") === "true" ||
        (el.matches && el.matches(":disabled"))) return false;
    if (el.isContentEditable || el.tagName === "TEXTAREA") return true;
    return el.tagName === "INPUT" && !/^(button|checkbox|color|file|hidden|image|radio|reset|submit)$/i.test(el.type);
  }

  function setNativeValue(el, value) {
    var proto =
      el instanceof HTMLTextAreaElement
        ? HTMLTextAreaElement.prototype
        : el instanceof HTMLInputElement
        ? HTMLInputElement.prototype
        : null;
    var desc = proto ? Object.getOwnPropertyDescriptor(proto, "value") : null;
    if (el.isContentEditable) {
      el.textContent = value;
    } else if (desc && typeof desc.set === "function") {
      desc.set.call(el, value);
    } else {
      el.value = value;
    }
    el.dispatchEvent(new Event("input", { bubbles: true, cancelable: true }));
    el.dispatchEvent(new Event("change", { bubbles: true, cancelable: true }));
  }

  function mapKeyToInfo(cmdKey) {
    var table = {
      enter: { key: "Enter", code: "Enter", keyCode: 13 },
      return: { key: "Enter", code: "Enter", keyCode: 13 },
      numpadenter: { key: "Enter", code: "NumpadEnter", keyCode: 13 },
      tab: { key: "Tab", code: "Tab", keyCode: 9 },
      escape: { key: "Escape", code: "Escape", keyCode: 27 },
      esc: { key: "Escape", code: "Escape", keyCode: 27 },
      backspace: { key: "Backspace", code: "Backspace", keyCode: 8 },
      delete: { key: "Delete", code: "Delete", keyCode: 46 },
      arrowup: { key: "ArrowUp", code: "ArrowUp", keyCode: 38 },
      arrowdown: { key: "ArrowDown", code: "ArrowDown", keyCode: 40 },
      arrowleft: { key: "ArrowLeft", code: "ArrowLeft", keyCode: 37 },
      arrowright: { key: "ArrowRight", code: "ArrowRight", keyCode: 39 },
      home: { key: "Home", code: "Home", keyCode: 36 },
      end: { key: "End", code: "End", keyCode: 35 },
      pageup: { key: "PageUp", code: "PageUp", keyCode: 33 },
      pagedown: { key: "PageDown", code: "PageDown", keyCode: 34 },
      space: { key: " ", code: "Space", keyCode: 32 },
      insert: { key: "Insert", code: "Insert", keyCode: 45 },
    };
    if (!cmdKey) return { key: "Enter", code: "Enter", keyCode: 13 };
    if (typeof cmdKey === "string") {
      var low = cmdKey.trim().toLowerCase();
      if (table[low]) return table[low];
      return { key: cmdKey, code: cmdKey, keyCode: cmdKey.charCodeAt(0) || 0 };
    }
    var kind = cmdKey.kind;
    if (kind === "character" && cmdKey.character) {
      var ch = String(cmdKey.character);
      return { key: ch, code: ch, keyCode: ch.charCodeAt(0) || 0 };
    }
    var named = cmdKey.named || cmdKey.key || kind;
    if (typeof named === "string") {
      var namedLow = named.trim().toLowerCase();
      if (table[namedLow]) return table[namedLow];
    }
    var s = typeof named === "string" ? named : "Enter";
    return { key: s, code: s, keyCode: 0 };
  }

  function dispatchKeyPress(targetEl, chordOrKey) {
    var el = targetEl || document.activeElement || document.body || document.documentElement;
    var mods = (chordOrKey && chordOrKey.modifiers) || {};
    var info = mapKeyToInfo(chordOrKey && chordOrKey.key ? chordOrKey.key : chordOrKey);
    var evInit = {
      key: info.key,
      code: info.code,
      keyCode: info.keyCode,
      which: info.keyCode,
      bubbles: true,
      cancelable: true,
      shiftKey: !!mods.shift,
      ctrlKey: !!mods.control,
      altKey: !!mods.alt,
      metaKey: !!mods.meta,
    };
    var notCanceled = el.dispatchEvent(new KeyboardEvent("keydown", evInit));
    el.dispatchEvent(new KeyboardEvent("keypress", evInit));
    el.dispatchEvent(new KeyboardEvent("keyup", evInit));
    if (info.key === "Enter" && notCanceled && el.form && typeof el.form.requestSubmit === "function") {
      try {
        el.form.requestSubmit();
      } catch (_) {}
    }
  }

  function dispatchPointerClickOnTarget(target, x, y, buttonNum, clickCount) {
    if (!target) return false;
    var btn = buttonNum === "right" ? 2 : buttonNum === "middle" ? 1 : 0;
    var opts = {
      bubbles: true,
      cancelable: true,
      view: window,
      clientX: x,
      clientY: y,
      button: btn,
    };
    target.dispatchEvent(new PointerEvent("pointerdown", opts));
    target.dispatchEvent(new MouseEvent("mousedown", opts));
    if (typeof target.focus === "function") {
      try {
        target.focus({ preventScroll: true });
      } catch (_) {}
    }
    target.dispatchEvent(new PointerEvent("pointerup", opts));
    target.dispatchEvent(new MouseEvent("mouseup", opts));
    if (btn === 0 && typeof target.click === "function") {
      target.click();
    } else {
      target.dispatchEvent(new MouseEvent("click", opts));
    }
    if ((clickCount || 1) >= 2) {
      target.dispatchEvent(new MouseEvent("dblclick", opts));
    }
    return true;
  }

  function performClickAt(x, y, buttonNum, clickCount) {
    var target = document.elementFromPoint(x, y) || document.body;
    return dispatchPointerClickOnTarget(target, x, y, buttonNum, clickCount);
  }

  function clickElement(el, buttonNum, clickCount) {
    try {
      el.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    } catch (_) {
      try {
        el.scrollIntoView(false);
      } catch (_) {}
    }
    var rect = typeof el.getBoundingClientRect === "function"
      ? el.getBoundingClientRect()
      : { left: 10, top: 10, width: 20, height: 20 };
    var cx = Math.max(1, Math.min((window.innerWidth || 1280) - 1, rect.left + rect.width / 2));
    var cy = Math.max(1, Math.min((window.innerHeight || 800) - 1, rect.top + rect.height / 2));
    var hit = typeof document.elementFromPoint === "function" ? document.elementFromPoint(cx, cy) : null;
    var target = hit && (hit === el || (typeof el.contains === "function" && el.contains(hit))) ? hit : el;
    dispatchPointerClickOnTarget(target, cx, cy, buttonNum, clickCount);
  }

  function transitionNoNav() {
    var url = String(window.location.href || "");
    return {
      kind: "noNavigation",
      waitedMs: 0,
      before: url,
      after: url,
      documentChanged: false,
      readiness: "ready",
    };
  }

  function safeAttr(el, name) {
    return el && typeof el.getAttribute === "function" ? String(el.getAttribute(name) || "") : "";
  }

  function isSensitiveField(el) {
    if (!el) return false;
    var tag = el.tagName ? String(el.tagName).toLowerCase() : "";
    if (tag === "input") {
      var inpType = String(safeAttr(el, "type") || el.type || "text").toLowerCase().trim();
      if (inpType === "password") return true;
    }
    var ac = safeAttr(el, "autocomplete").toLowerCase();
    if (/\b(one-time-code|current-password|new-password|cc-[a-z0-9-]+)\b/.test(ac)) return true;
    if (tag === "input" || tag === "textarea" || el.isContentEditable) {
      var hints = [
        safeAttr(el, "name"),
        String(el.id || ""),
        safeAttr(el, "aria-label"),
        safeAttr(el, "placeholder"),
        safeAttr(el, "data-testid"),
      ].join(" ");
      if (
        /\b(password|passwd|pwd|otp|totp|2fa|mfa|passcode|one[-_ ]?time[-_ ]?code|verification[-_ ]?code|security[-_ ]?code|cvv|cvc|csc|pan|iban|card[-_ ]?(?:num|number|no|code|exp|expiry|pin)|credit[-_ ]?card|debit[-_ ]?card|routing[-_ ]?num)\b|密码|验证码|校验码|动态码|口令|银行卡|卡号|信用卡|安全码|有效期/i.test(
          hints
        )
      ) {
        return true;
      }
    }
    return false;
  }

  // <input> 的 value 属性宁可多遮：属性值里只要出现这些词就打码。
  var SENSITIVE_INPUT_ATTR_RE =
    /(?:autocomplete\s*=\s*["'][^"']*(?:one-time-code|current-password|new-password|cc-[a-z0-9-]+)[^"']*["']|(?:name|id|aria-label|placeholder|data-testid)\s*=\s*["'][^"']*(?:password|passwd|pwd|otp|totp|2fa|mfa|passcode|one[-_ ]?time[-_ ]?code|verification[-_ ]?code|security[-_ ]?code|cvv|cvc|csc|pan|iban|card[-_ ]?(?:num|number|no|code|exp|expiry|pin)|credit[-_ ]?card|debit[-_ ]?card|routing[-_ ]?num|密码|验证码|校验码|动态码|口令|银行卡|卡号|信用卡|安全码|有效期)[^"']*["'])/i;

  // textarea、contenteditable 是 Muse 要读的正文（聊天输入框、编辑器），只按整词判断：
  // pan、otp、pwd 这类短词前后必须不是字母数字，否则 Expand、company、panel、footprint 都会被整块遮掉。
  var SENSITIVE_HINT_LONG_RE =
    /password|passwd|passcode|one[-_ ]?time[-_ ]?code|verification[-_ ]?code|security[-_ ]?code|credit[-_ ]?card|debit[-_ ]?card|routing[-_ ]?num|密码|验证码|校验码|动态码|口令|银行卡|卡号|信用卡|安全码|有效期/i;
  var SENSITIVE_HINT_WORD_RE =
    /(?:^|[^a-z0-9])(?:pwd|otp|totp|2fa|mfa|cvv|cvc|csc|pan|iban|card[-_ ]?(?:num|number|no|code|exp|expiry|pin))(?:[^a-z0-9]|$)/i;
  var SENSITIVE_HINT_ATTRS = { name: true, id: true, "aria-label": true, placeholder: true, "data-testid": true };

  function hasSensitiveHint(value) {
    // 驼峰拆成词（billingCardNumber → billing Card Number，OTPCode → OTP Code），下划线和连字符本身就是分隔。
    var text = String(value || "")
      .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
      .replace(/([A-Z]+)([A-Z][a-z])/g, "$1 $2");
    return SENSITIVE_HINT_LONG_RE.test(text) || SENSITIVE_HINT_WORD_RE.test(text);
  }

  function editorTagHasSensitiveHint(openTag) {
    var attrRe = /([a-z][a-z0-9-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')/gi;
    var m;
    while ((m = attrRe.exec(openTag))) {
      var attr = m[1].toLowerCase();
      var value = m[2] !== undefined ? m[2] : m[3];
      if (attr === "autocomplete" && /\b(?:one-time-code|current-password|new-password|cc-[a-z0-9-]+)\b/i.test(value)) {
        return true;
      }
      if (SENSITIVE_HINT_ATTRS[attr] === true && hasSensitiveHint(value)) return true;
    }
    return false;
  }

  function redactSensitiveHtml(html) {
    var out = String(html || "").replace(/<input\b[^>]*>/gi, function (tagHtml) {
      if (/type\s*=\s*["']?password["']?/i.test(tagHtml) || SENSITIVE_INPUT_ATTR_RE.test(tagHtml)) {
        return tagHtml
          .replace(/(\bvalue\s*=\s*)"[^"]*"/gi, '$1"[REDACTED]"')
          .replace(/(\bvalue\s*=\s*)'[^']*'/gi, "$1'[REDACTED]'")
          .replace(/(\bvalue\s*=\s*)([^\s"'=<>`]+)/gi, '$1"[REDACTED]"');
      }
      return tagHtml;
    });
    out = out.replace(/(<textarea\b[^>]*>)([\s\S]*?)(<\/textarea>)/gi, function (full, open, _inner, close) {
      return editorTagHasSensitiveHint(open) ? open + "[REDACTED]" + close : full;
    });
    out = out.replace(
      /(<([a-z0-9-]+)\b[^>]*\bcontenteditable\b[^>]*>)([\s\S]*?)(<\/\2>)/gi,
      function (full, open, _tag, _inner, close) {
        return editorTagHasSensitiveHint(open) ? open + "[REDACTED]" + close : full;
      }
    );
    return out;
  }

  function readOneElementField(el, readSpec) {
    var kind =
      typeof readSpec === "string"
        ? readSpec
        : readSpec && typeof readSpec.kind === "string"
        ? readSpec.kind
        : "text";
    var sensitive = isSensitiveField(el);
    if (kind === "html") {
      if (sensitive) return { kind: "html", value: "[REDACTED]" };
      try {
        var clone = el.cloneNode(true);
        var nodes = clone.querySelectorAll ? clone.querySelectorAll("input, textarea, [contenteditable]") : [];
        for (var i = 0; i < nodes.length; i++) {
          var node = nodes[i];
          if (!isSensitiveField(node)) continue;
          if (node.tagName === "INPUT") {
            node.setAttribute("value", "[REDACTED]");
          } else {
            node.textContent = "[REDACTED]";
          }
        }
        return { kind: "html", value: redactSensitiveHtml(String(clone.innerHTML || "")).slice(0, 32000) };
      } catch (_e) {
        return { kind: "html", value: redactSensitiveHtml(String(el.innerHTML || "")).slice(0, 32000) };
      }
    }
    if (kind === "value") {
      var v = "value" in el ? String(el.value || "") : String(el.textContent || "");
      return { kind: "value", value: sensitive && v ? "[REDACTED]" : v };
    }
    if (kind === "checked") {
      var chk = "checked" in el ? !!el.checked : el.getAttribute("aria-checked") === "true";
      return { kind: "checked", value: chk };
    }
    if (kind === "attribute" && readSpec && readSpec.name) {
      var attrName = String(readSpec.name);
      var attrVal = el.getAttribute(attrName);
      if (sensitive && attrName.toLowerCase() === "value" && attrVal) {
        attrVal = "[REDACTED]";
      }
      return {
        kind: "attribute",
        value: attrVal,
      };
    }
    var txt = (el.innerText || el.textContent || "").trim();
    return { kind: "text", value: sensitive && txt ? "[REDACTED]" : txt.slice(0, 32000) };
  }

  function executeScroll(cmd) {
    var op = cmd.operation || cmd;
    var vh = window.innerHeight || 800;
    var amount =
      typeof op.pixels === "number"
        ? op.pixels
        : op.speed === "fast"
        ? Math.round(vh * 1.4)
        : op.speed === "slow"
        ? Math.round(vh * 0.35)
        : Math.round(vh * 0.78);
    if (op.kind === "pageToEdge" || op.edge) {
      if (op.edge === "bottom") {
        var maxH = Math.max(
          document.documentElement ? document.documentElement.scrollHeight : 0,
          document.body ? document.body.scrollHeight : 0
        );
        window.scrollTo({ top: maxH, behavior: "instant" });
      } else {
        window.scrollTo({ top: 0, behavior: "instant" });
      }
      return { kind: "scroll", resolution: "unchanged" };
    }
    if (op.kind === "reveal" && op.element) {
      var el = resolveElement(op.element);
      if (!el) return null;
      el.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
      return { kind: "scroll", resolution: "unchanged" };
    }
    var dir = op.direction || cmd.direction || "down";
    var dy = dir === "up" ? -Math.abs(amount) : Math.abs(amount);
    if (cmd.point && typeof cmd.point.x === "number" && typeof cmd.point.y === "number") {
      var scroller = document.elementFromPoint(cmd.point.x, cmd.point.y);
      while (scroller && scroller !== document.body && scroller !== document.documentElement) {
        if (scroller.scrollHeight > scroller.clientHeight + 2) {
          scroller.scrollTop += dy;
          return { kind: "scroll", resolution: "unchanged" };
        }
        scroller = scroller.parentElement;
      }
    }
    window.scrollBy({ top: dy, behavior: "instant" });
    return { kind: "scroll", resolution: "unchanged" };
  }

  function checkWaitCondition(cond) {
    if (!cond || typeof cond !== "object") return true;
    var kind = cond.kind;
    if (kind === "delay") return true;
    if (kind === "pageTextPresent") {
      var needle = String(cond.expected || cond.text || "");
      var bodyTxt = document.body ? document.body.innerText || "" : "";
      return needle.length === 0 || bodyTxt.indexOf(needle) !== -1;
    }
    if (kind === "pageTextAbsent") {
      var needleA = String(cond.expected || cond.text || "");
      var bodyTxtA = document.body ? document.body.innerText || "" : "";
      return needleA.length === 0 || bodyTxtA.indexOf(needleA) === -1;
    }
    if (kind === "elementState") {
      var el = resolveElement(cond.element);
      var st = cond.state || "visible";
      if (st === "hidden") return !el || !isElementVisible(el);
      if (st === "disabled") return !el || !!el.disabled;
      if (st === "enabled") return !!el && isElementVisible(el) && !el.disabled;
      return !!el && isElementVisible(el);
    }
    return true;
  }

  window.__agentmeNativePageExec = function (envelope) {
    var mutated = false;
    try {
      var req = typeof envelope === "string" ? JSON.parse(envelope) : envelope || {};
      var cmd = req.command || {};
      var kind = String(cmd.kind || "");
      var beforeUrl = String(window.location.href || "");
      if (req.expectedDocument && req.expectedDocument !== state.docId) {
        return elementNotFound("页面已更新，请重新读取后再操作");
      }

      var receipt = null;
      var obs = null;

      if (document.readyState === "loading") {
        return { ok: false, code: "loading", message: "页面仍在加载" };
      }
      if (kind === "info") {
        receipt = {
          kind: "info",
          document: state.docId,
          metadata: buildMetadata("viewport"),
        };
      } else if (kind === "observe") {
        obs = buildObservation(cmd.scope || "viewport");
        receipt = {
          kind: "observed",
          observation: obs,
        };
      } else if (kind === "readPage") {
        var readMode = cmd.read === "html" ? "html" : "text";
        var content =
          readMode === "html"
            ? redactSensitiveHtml(String((document.documentElement && document.documentElement.outerHTML) || "")).slice(0, 48000)
            : String((document.body && (document.body.innerText || document.body.textContent)) || "").slice(0, 48000);
        receipt = {
          kind: "pageRead",
          read: readMode,
          text: content,
          document: state.docId,
        };
      } else if (kind === "readElement") {
        var elRead = resolveElement(cmd.element);
        if (!elRead) return elementNotFound("找不到要读取的页面元素");
        receipt = {
          kind: "elementRead",
          resolution: "unchanged",
          value: readOneElementField(elRead, cmd.read),
        };
      } else if (kind === "readElementFields") {
        var elFields = resolveElement(cmd.element);
        if (!elFields) return elementNotFound("找不到要读取字段的页面元素");
        var reads = Array.isArray(cmd.reads) ? cmd.reads : [];
        receipt = {
          kind: "elementReads",
          resolution: "unchanged",
          values: reads.map(function (r) {
            return readOneElementField(elFields, r);
          }),
        };
      } else if (kind === "click") {
        var elClick = resolveElement(cmd.element);
        if (!elClick) return elementNotFound("找不到要点击的页面元素");
        mutated = true;
        clickElement(elClick, cmd.button, cmd.clickCount);
        receipt = {
          kind: "action",
          resolution: "unchanged",
          transition: transitionNoNav(),
          obscuredBy: null,
        };
      } else if (kind === "clickAt") {
        var pt = cmd.point || {};
        if (typeof pt.x !== "number" || typeof pt.y !== "number") {
          return elementNotFound("缺少点击坐标");
        }
        mutated = true;
        performClickAt(pt.x, pt.y, cmd.button, cmd.clickCount);
        receipt = {
          kind: "action",
          resolution: "unchanged",
          transition: transitionNoNav(),
          obscuredBy: null,
        };
      } else if (kind === "hover") {
        var elHover = resolveElement(cmd.element);
        if (!elHover) return elementNotFound("找不到要悬停的元素");
        mutated = true;
        var hRect = elHover.getBoundingClientRect();
        var hx = hRect.left + hRect.width / 2;
        var hy = hRect.top + hRect.height / 2;
        elHover.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, clientX: hx, clientY: hy }));
        elHover.dispatchEvent(new MouseEvent("mouseover", { bubbles: true, clientX: hx, clientY: hy }));
        elHover.dispatchEvent(new MouseEvent("mouseenter", { bubbles: false, clientX: hx, clientY: hy }));
        receipt = {
          kind: "action",
          resolution: "unchanged",
          transition: transitionNoNav(),
          obscuredBy: null,
        };
      } else if (kind === "focus") {
        var elFocus = resolveElement(cmd.element);
        if (!elFocus) return elementNotFound("找不到要聚焦的元素");
        mutated = true;
        try {
          elFocus.focus();
        } catch (_) {}
        receipt = {
          kind: "focus",
          resolution: "unchanged",
          focused: document.activeElement === elFocus,
        };
      } else if (kind === "fill" || kind === "fillAt") {
        var byPoint = kind === "fillAt";
        var point = cmd.point || {};
        if (byPoint && (!Number.isFinite(point.x) || !Number.isFinite(point.y))) {
          return elementNotFound("缺少输入坐标");
        }
        var elFill = byPoint ? document.elementFromPoint(point.x, point.y) : resolveElement(cmd.element);
        if (!elFill) return elementNotFound("找不到要输入的表单元素");
        if (byPoint && elFill.isContentEditable) {
          while (elFill.parentElement && elFill.parentElement.isContentEditable) elFill = elFill.parentElement;
        }
        if (!editableTarget(elFill)) {
          return { ok: false, code: "unsupported", message: "目标不可编辑" };
        }
        mutated = true;
        if (byPoint) {
          performClickAt(point.x, point.y, "left", 1);
        } else {
          try {
            elFill.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
            elFill.focus();
          } catch (_) {}
        }
        if (!editableTarget(elFill)) return elementNotFound("输入目标已变化");
        var readValue = function () {
          return String(elFill.isContentEditable ? elFill.textContent : elFill.value);
        };
        var sensitiveFill = isSensitiveField(elFill);
        var nextVal = (cmd.mode === "append" ? readValue() : "") + String(cmd.value ?? "");
        setNativeValue(elFill, nextVal);
        var rawObsFill = readValue();
        if (!elFill.isConnected || rawObsFill !== nextVal) {
          return { ok: false, ambiguous: true, code: "unavailable", message: "页面未确认输入内容" };
        }
        if (cmd.submit) dispatchKeyPress(elFill, { named: "enter" });
        receipt = {
          kind: "fill",
          resolution: "unchanged",
          verification: "exact",
          observedValue: sensitiveFill || isSensitiveField(elFill) ? (rawObsFill ? "[REDACTED]" : "") : rawObsFill,
          submit: cmd.submit ? "acknowledged" : "notRequested",
          transition: transitionNoNav(),
          diagnostics: null,
        };
      } else if (kind === "press") {
        var pressTarget = document.activeElement || document.body;
        if (cmd.target && cmd.target.kind === "element") {
          pressTarget = resolveElement(cmd.target.element);
          if (!pressTarget) return elementNotFound("按键目标已失效，请重新读取页面");
        }
        mutated = true;
        dispatchKeyPress(pressTarget, cmd.chord || cmd.key);
        receipt = {
          kind: "action",
          resolution: "unchanged",
          transition: transitionNoNav(),
          obscuredBy: null,
        };
      } else if (kind === "setChecked") {
        var elChk = resolveElement(cmd.element);
        if (!elChk) return elementNotFound("找不到复选框或开关元素");
        var wantChecked = !!cmd.checked;
        var prevChecked = "checked" in elChk ? !!elChk.checked : elChk.getAttribute("aria-checked") === "true";
        if (prevChecked !== wantChecked) {
          mutated = true;
          clickElement(elChk, "left", 1);
          var nowChecked = "checked" in elChk ? !!elChk.checked : elChk.getAttribute("aria-checked") === "true";
          if (nowChecked !== wantChecked && "checked" in elChk) {
            elChk.checked = wantChecked;
            elChk.dispatchEvent(new Event("change", { bubbles: true }));
          }
        }
        receipt = {
          kind: "setChecked",
          resolution: "unchanged",
          changed: prevChecked !== wantChecked,
          checked: "checked" in elChk ? !!elChk.checked : wantChecked,
        };
      } else if (kind === "select") {
        var elSel = resolveElement(cmd.element);
        if (!elSel) return elementNotFound("找不到下拉选择框元素");
        mutated = true;
        var prevSelVal = "value" in elSel ? String(elSel.value || "") : "";
        var want = Array.isArray(cmd.values)
          ? cmd.values.map(String)
          : cmd.value != null
          ? [String(cmd.value)]
          : cmd.option != null
          ? [String(cmd.option)]
          : [];
        var selected = [];
        if (elSel.options) {
          for (var oi = 0; oi < elSel.options.length; oi++) {
            var opt = elSel.options[oi];
            var match = want.indexOf(opt.value) !== -1 || want.indexOf((opt.text || "").trim()) !== -1;
            opt.selected = match;
            if (match) selected.push(opt.value);
          }
          elSel.dispatchEvent(new Event("change", { bubbles: true }));
        }
        var nextSelVal = "value" in elSel ? String(elSel.value || "") : "";
        receipt = {
          kind: "select",
          resolution: "unchanged",
          selected: selected.length > 0,
          changed: prevSelVal !== nextSelVal,
          value: selected.length > 0 ? selected[0] : null,
        };
      } else if (kind === "scroll" || kind === "scrollAt") {
        var scReceipt = executeScroll(cmd);
        if (!scReceipt) return elementNotFound("找不到要滚动显示的元素");
        receipt = scReceipt;
      } else if (kind === "wait") {
        return {
          ok: true,
          waitCheck: true,
          matched: checkWaitCondition(cmd.condition),
          document: state.docId,
          metadata: buildMetadata("viewport"),
          url: beforeUrl,
        };
      } else {
        return {
          ok: false,
          code: "unsupported",
          message: "暂不支持的浏览器指令: " + kind,
        };
      }

      if (obs == null && req.observeAfter && typeof req.observeAfter === "object") {
        obs = buildObservation(req.observeAfter.scope || "viewport");
      }

      return {
        ok: true,
        document: state.docId,
        metadata: kind === "info" ? receipt.metadata : kind === "observe" ? obs.metadata : buildMetadata("viewport"),
        receipt: receipt,
        observation: obs,
        url: beforeUrl,
      };
    } catch (err) {
      return {
        ok: false,
        code: "unavailable",
        ambiguous: mutated,
        message: String((err && err.message) || err || "页面脚本执行失败"),
      };
    }
  };
})();
