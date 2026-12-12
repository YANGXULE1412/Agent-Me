(function (command) {
  const stateKey = Symbol.for("agentme.browser.shared-observation");
  const fail = error => JSON.stringify({ error });
  const clean = (value, max = 100) => String(value || "").replace(/\s+/g, " ").trim().slice(0, max);
  const hiddenViewport = innerWidth <= 1 || innerHeight <= 1;
  const inView = rect => hiddenViewport
    ? rect.width > 0 && rect.height > 0
    : rect.width > 1 && rect.height > 1 && rect.right > 0 && rect.bottom > 0
      && rect.left < innerWidth && rect.top < innerHeight;
  const label = el => clean(el.getAttribute("aria-label") || el.labels?.[0]?.innerText
    || el.getAttribute("placeholder") || (el.matches("input,textarea,select,[contenteditable]") ? "" : el.innerText)
    || el.getAttribute("title"));
  const sensitive = el => el.matches('input[type=password],input[type=file],input[type=hidden]')
    || /password|one-time-code|cc-|transaction-/i.test(el.autocomplete || "")
    || /password|passcode|api.?key|token|secret|验证码|密码|密钥|信用卡|银行卡|付款|支付|购买|删除|注销|发送|确认提交|checkout|purchase|payment|delete|sign out|\bsend\b/i.test(
      [label(el), el.name, el.type, el.getAttribute("href")?.split(/[?#]/)[0]].join(" ")
    );
  const searchField = el => el.matches('input[type=search],[role=searchbox]')
    || (el.matches('input:not([type]),input[type=text]') &&
      (/^(q|query|search|wd|keyword)$/i.test(el.name) || /search|搜索/i.test(label(el)) || !!el.closest('[role=search]')));
  const signature = el => [el.tagName, el.type, label(el), el.getAttribute("href"), el.form?.action].join("\n");
  const webURL = url => /^https?:$/.test(url.protocol) && !url.username && !url.password
    && !url.hostname.startsWith("__maam_") && !url.hostname.endsWith(".localhost");
  const searchForm = form => form && webURL(new URL(form.action, location.href))
    && !form.querySelector('input[type=password],input[type=file]')
    && Array.from(form.elements).some(searchField);
  const inThisTab = (el, action) => {
    if (!el) { action(); return; }
    const target = el.getAttribute("target");
    el.setAttribute("target", "_self");
    try { action(); } finally {
      if (target === null) el.removeAttribute("target"); else el.setAttribute("target", target);
    }
  };
  if (!/^https?:$/.test(location.protocol)) return fail("Only HTTP and HTTPS pages can be shared.");

  if (command.action === "read") {
    const readOnly = command.readOnly === true;
    const maxText = readOnly ? 6000 : 4000;
    const refs = new Map();
    const elements = [];
    const links = [];
    const seenLinks = new Set();
    const controls = document.querySelectorAll('a[href],button,input:not([type=hidden]),textarea,select,[role=button],[role=link],[role=tab],[role=searchbox],[contenteditable=true]');
    let optionsBudget = 60;
    for (const el of controls) {
      if (el.disabled || el.closest('[inert],[aria-hidden=true]')) continue;
      if (getComputedStyle(el).visibility !== "visible" || (el.checkVisibility && !el.checkVisibility({ opacityProperty: true }))) continue;
      if (!inView(el.getBoundingClientRect())) continue;
      if (readOnly && el.tagName === "A" && links.length < 40) {
        try {
          const hrefUrl = new URL(el.getAttribute("href"), location.href);
          if (webURL(hrefUrl) && !seenLinks.has(hrefUrl.href)) {
            seenLinks.add(hrefUrl.href);
            links.push({ text: label(el) || hrefUrl.hostname, href: hrefUrl.href });
          }
        } catch {}
      }
      if (refs.size >= 60) continue;
      const ref = "e" + (refs.size + 1);
      const manual = sensitive(el);
      const item = { ref, role: clean(el.getAttribute("role") || el.type || el.localName, 35), label: label(el) };
      if (manual) item.manual = true;
      if (el.tagName === "SELECT" && !manual) {
        item.options = Array.from(el.options).slice(0, Math.min(optionsBudget, 20)).map(o => clean(o.label, 60));
        optionsBudget -= item.options.length;
      }
      elements.push(item);
      refs.set(ref, { el, signature: signature(el) });
    }
    const snippets = [];
    let length = 0;
    const root = document.body;
    if (root) {
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      for (let node, seen = 0; (node = walker.nextNode()) && seen++ < 12000 && length < maxText;) {
        const parent = node.parentElement;
        if (!parent || parent.closest('script,style,noscript,textarea,select,[contenteditable],[hidden],[aria-hidden=true]')) continue;
        const text = clean(node.nodeValue, 500);
        if (!text || getComputedStyle(parent).visibility !== "visible" ||
          (parent.checkVisibility && !parent.checkVisibility({ opacityProperty: true }))) continue;
        range.selectNodeContents(node);
        if (!inView(range.getBoundingClientRect())) continue;
        snippets.push(text);
        length += text.length;
      }
    }
    const snapshots = window[stateKey] instanceof Map ? window[stateKey] : new Map();
    snapshots.delete(command.previous);
    if (snapshots.size >= 64) snapshots.delete(snapshots.keys().next().value);
    snapshots.set(command.next, { href: location.href, refs });
    window[stateKey] = snapshots;
    const payload = {
      observation: command.next,
      title: clean(document.title),
      page: location.origin + location.pathname,
      text: snippets.join(" ").slice(0, maxText),
      elements,
    };
    if (readOnly) {
      payload.url = String(location.href || "");
      payload.links = links;
    }
    return JSON.stringify(payload);
  }

  const args = command.args || {};
  const readOnlySkipObs = command.readOnly === true && ["navigate", "back", "scroll"].includes(command.action);
  const state = readOnlySkipObs ? null : window[stateKey]?.get?.(args.observation);
  if (!readOnlySkipObs && (!state || state.href !== location.href)) return fail("Page changed. Read the tab again.");
  if (!readOnlySkipObs) delete window[stateKey];
  if (command.action === "navigate") {
    const url = new URL(args.url);
    if (!webURL(url)) return fail("Choose a normal web page.");
    location.assign(url.href);
    return JSON.stringify({ acted: true });
  }
  if (command.action === "back") {
    history.back();
    return JSON.stringify({ acted: true });
  }
  if (command.action === "scroll") {
    const direction = args.direction === "up" ? -1 : 1;
    let scrollable = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
    while (scrollable && scrollable !== document.body) {
      if (/(auto|scroll)/.test(getComputedStyle(scrollable).overflowY) && scrollable.scrollHeight > scrollable.clientHeight + 4) break;
      scrollable = scrollable.parentElement;
    }
    const scroller = scrollable && scrollable !== document.body ? scrollable : document.scrollingElement;
    if (!scroller) return fail("No scrollable page.");
    scroller.scrollBy({ top: direction * Math.max(100, Math.round(scroller.clientHeight * 0.8)), behavior: "instant" });
    return JSON.stringify({ acted: true });
  }
  const ref = state.refs.get(args.element);
  const el = ref?.el;
  if (!el?.isConnected || signature(el) !== ref.signature || el.disabled || el.closest('[inert],[aria-disabled=true],[aria-hidden=true]')) {
    return fail("Element changed. Read the tab again.");
  }
  const rect = el.getBoundingClientRect();
  if (!inView(rect)) return fail("Element is outside the viewport. Read or scroll first.");
  const hitX = (Math.max(0, rect.left) + Math.min(innerWidth, rect.right)) / 2;
  const hitY = (Math.max(0, rect.top) + Math.min(innerHeight, rect.bottom)) / 2;
  if (!el.contains(document.elementFromPoint(hitX, hitY))) return fail("Another element covers the target. Read the tab again.");
  if (sensitive(el)) return fail("This control needs manual input in AgentMe.");
  if (command.action === "click") {
    const link = el.closest("a[href]");
    if (link && (!webURL(link) || link.hasAttribute("download"))) return fail("This link needs manual confirmation.");
    const submit = el.form && (el.type === "submit" || el.type === "image");
    if (submit && (!searchForm(el.form) || el.hasAttribute("formaction") || el.hasAttribute("formtarget"))) {
      return fail("Confirm this form manually in AgentMe.");
    }
    inThisTab(link || (submit && el.form), () => el.click());
  } else if (command.action === "type") {
    if (el.readOnly) return fail("Field is read-only.");
    if (el.isContentEditable) {
      el.focus();
      el.textContent = args.text;
    } else {
      if (!el.matches('textarea,input:not([type]),input[type=text],input[type=search],input[type=url]')) return fail("Choose a text field.");
      el.focus();
      const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(el, args.text);
    }
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  } else if (command.action === "select") {
    if (el.tagName !== "SELECT") return fail("Choose a select field.");
    const option = Array.from(el.options).find(o => !o.disabled && clean(o.label, 60) === args.option);
    if (!option) return fail("Option changed. Read the tab again.");
    el.selectedIndex = option.index;
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  } else if (command.action === "search") {
    if (!searchField(el) || !searchForm(el.form)) return fail("Choose a search form.");
    inThisTab(el.form, () => el.form.requestSubmit());
  } else {
    return fail("Unsupported browser action.");
  }
  return JSON.stringify({ acted: true });
})
