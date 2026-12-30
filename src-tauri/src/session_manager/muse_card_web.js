// Read only the mounted chat transcript. A background WebView may be hidden
// at the window level while its conversation is still laid out normally.
((widget) => {
  const empty = widget ? "null" : '{"messages":[],"truncated":false,"canSend":false,"allowChoices":false,"revision":""}';
  try {
    if (window !== window.top || location.protocol !== "https:" || location.port ||
        location.username || location.password || !/^(?:www\.)?muse\.ai$/i.test(location.hostname)) return empty;
    // /c/ identifies a connector, /hatch closes an OAuth flow. Neither is a chat.
    const route = /^\/(?:chat(?:\/([^/]+))?|thread\/([^/]+))?\/?$/.exec(location.pathname);
    if (!route || location.pathname.startsWith("//")) return empty;
    if (route[1] || route[2]) {
      const id = decodeURIComponent(route[1] || route[2]).trim();
      if (!id || /[\/\\\u0000-\u001f\u007f]/.test(id) ||
          /^(?:login|settings|account|profile|auth|network|share)$/i.test(id) ||
          (route[2] && id === "new")) return empty;
    }

    const quote = ".hatch-chat-reply-context-bubble,.hatch-chat-reply-context-bubble-agent,.hatch-chat-reply-context-bubble-user";
    const nonChat = '[data-sender="system" i],[data-sender="tool" i],[data-hatch-message="system" i],[data-hatch-message="tool" i]';
    const excluded = [
      "nav", "aside", "header", "footer", "dialog", "form", "button", "input", "textarea", "select",
      ...(widget ? [] : ["a"]), "script", "style", "noscript", "template", "svg", "iframe", "time", "audio", "video",
      "[hidden]", "[inert]", "[aria-hidden=true]", "[aria-modal=true]", "[contenteditable]:not([contenteditable=false])",
      '[role="button"]', widget ? '[role="link"]:not(a)' : '[role="link"]', '[role="textbox"]', '[role="search"]', '[role="navigation"]',
      '[role="complementary"]', '[role="dialog"]', '[role="menu"]', '[role="toolbar"]',
      quote,
      "[data-hatch-approval-surface]", "[data-hatch-chat-idea-row]", '[role="menuitem"]',
      "[data-hatch-avatar-host]", '[data-hatch-media-owner]', '[data-sensitive]', '[data-private]',
      '[role="status"]', '[role="alert"]', '.sr-only', '.visually-hidden', 'details:not([open])',
      '[data-message-author-role="system" i]', '[data-message-author-role="tool" i]', '[data-role="system" i]', '[data-role="tool" i]',
      '[data-testid*="sidebar" i]',
      ...["side-panel", "settings", "login", "composer", "draft", "password", "sensitive",
          "attachment", "tool-call", "reasoning", "message-actions", "message-preview"].flatMap(name =>
        ['[data-testid*="' + name + '" i]', '[class*="' + name + '" i]']),
    ].join(",");
    // The outer Muse layout names its sidebar even when wrapping the main
    // chat. Keep side panels, controls and every other exclusion in force.
    const layoutClass = "group/sidebar-wrapper";
    function isSidebar(el) {
      if (!el.matches('[class*="sidebar" i]')) return false;
      return !el.matches("div") || !el.classList.contains(layoutClass) ||
        Array.from(el.classList).some(c => /sidebar/i.test(c) && c !== layoutClass);
    }
    const visible = new WeakMap();
    function allowed(el) {
      if (!el) return true;
      if (visible.has(el)) return visible.get(el);
      let ok = !el.matches(excluded) && !isSidebar(el) && allowed(el.parentElement);
      if (ok) {
        const css = getComputedStyle(el);
        ok = css.display !== "none" && css.visibility === "visible" &&
          css.contentVisibility !== "hidden" && Number(css.opacity) > 0;
      }
      visible.set(el, ok);
      return ok;
    }

    const feed = '[data-testid="message-list"],[data-testid*="chat-messages" i],[data-testid*="message-feed" i],[data-hatch-message-list]';
    const list = feed + ',[role="log"]';
    const mounted = el => {
      if (!allowed(el)) return false;
      const rect = el.getBoundingClientRect();
      return (rect.width > 0 && rect.height > 0) || getComputedStyle(el).display === "contents";
    };
    // Never concatenate separate panes. A lone dedicated feed without a main
    // landmark is readable, but it cannot establish ownership of an editor.
    const hatchLog = el => el.matches('[role="log"]') && !!el.closest(".hatch-chat-scrollbar");
    const mains = Array.from(document.querySelectorAll('main,[role="main"]')).filter(mounted);
    const lists = Array.from(document.querySelectorAll(list)).filter(mounted);
    if (mains.length > 1) return empty;
    const main = mains[0];
    if (!main && (lists.length !== 1 || !(lists[0].matches(feed) || hatchLog(lists[0])))) return empty;
    const localLists = main ? lists.filter(el => main.contains(el)) : lists;
    if (localLists.length > 1) return empty;
    const root = localLists[0] || main;
    const mine = ".bg-chat-user-bubble,.text-chat-user-text";
    const paragraph = ".whitespace-pre-line";
    const hatch = hatchLog(root) && !!root.querySelector(mine + "," + paragraph);
    // A separate (possibly hidden) log elsewhere in the layout cannot
    // vouch for an unrelated list of rows.
    if (!hatch && root.closest('[class~="' + layoutClass + '"]')) return empty;
    const standard = [
      "[data-message-id]", "[data-message-author-role]", "[data-hatch-message-id]", "[data-hatch-message]",
      '[data-role="assistant"]', '[data-role="user"]', '[data-testid="message-bubble"]',
      '[data-testid="assistant-message" i]', '[data-testid="user-message" i]', '[data-testid="assistant-response" i]',
      '[class~="message-bubble" i]', '[class*="message-bubble-" i]',
    ].join(",");
    // Supplemental sender markers can identify a row inside a feed, but
    // must not grant permission to type into an editor.
    const supplemental = ['[data-testid="assistant" i]', '[data-testid="user" i]', '[data-sender]',
      ...["assistant", "model", "bot", "ai", "muse", "user", "human", "self", "me"]
        .map(role => '[data-role="' + role + '" i]')].join(",");
    const message = widget || localLists.length ? standard + "," + supplemental : standard;
    const turn = '[data-testid*="conversation-turn" i],[data-testid="message-text"],[class*="message-content" i],[class~="chat-message" i],[class*="chat-message-" i]';
    const fallback = 'article,[class*="markdown" i],[class~="prose" i],[data-testid="assistant"],[data-testid="response"]';
    // A log alongside unwrapped message rows is not necessarily the chat.
    if (main && root !== main) {
      for (const el of main.querySelectorAll(message + "," + turn)) {
        if (!root.contains(el) && !el.contains(root) && mounted(el)) return empty;
      }
    }
    const rows = new Set();
    const turns = new Map();
    const hatchQuote = quote + ",blockquote";
    // A Hatch reply consists of several text blocks in the same column.
    // Never include the surrounding menus, quoted messages or date labels.
    // An explicit sender on any ancestor takes priority over this layout.
    function hatchRole(el) {
      let result = "assistant";
      for (let p = el; p && p !== root; p = p.parentElement) {
        if (p.matches(mine + ',[data-testid="user" i],[data-testid="user-message" i]')) return "user";
        for (const attr of ["data-message-author-role", "data-role", "data-sender", "data-hatch-message"]) {
          const value = p.getAttribute(attr);
          if (value === null) continue;
          if (/^(user|human|self|me)$/i.test(value)) return "user";
          if (!/^(assistant|model|bot|ai|muse)$/i.test(value)) result = "unknown";
        }
      }
      return result;
    }

    function collectHatch() {
      const candidates = [mine, paragraph, message].join(",");
      for (const el of root.querySelectorAll(candidates)) {
        if (el.closest(hatchQuote + ",a,pre,code")) continue;
        if (widget && el.closest("[data-sensitive],[data-private]")) {
          rows.clear();
          continue;
        }
        if (!mounted(el)) continue;
        const own = el.closest(mine);
        if (own && own !== el) continue;
        const block = el.matches(paragraph);
        // A data-message-id on an envelope must not duplicate its children.
        if (!own && !block && el.querySelector(candidates)) continue;
        if (!own && el.parentElement?.closest(paragraph)) continue;
        const boundary = el.closest(".hatch-chat-groupable-bubble,[data-hatch-message-id],[data-message-id]");
        const row = own || boundary || (block ? el.closest(message) || el.parentElement?.closest(".flex.flex-col") : el);
        if (!row || row === root || !root.contains(row) || !mounted(row)) continue;
        const role = own ? "user" : block ? hatchRole(el) : speaker(el);
        const item = turns.get(row) || { role, parts: [] };
        if (item.role !== role) item.role = "unknown";
        if (own) {
          item.parts = Array.from(own.querySelectorAll(".whitespace-pre-wrap")).filter(node =>
            !node.closest(hatchQuote) && mounted(node));
          if (!item.parts.length) item.parts.push(own);
        } else {
          item.parts.push(el);
        }
        turns.set(row, item);
        rows.add(row);
      }
    }

    // Keep one boundary per bubble; two replies can have identical text.
    if (hatch) collectHatch();
    else for (const el of root.querySelectorAll([message, turn, fallback].join(","))) {
      const inList = el.closest(list);
      const explicit = el.matches(message);
      if (!inList && (!el.closest('main,[role="main"]') || (!explicit && !el.matches(turn)))) continue;
      if (widget && explicit && el.closest("[data-sensitive],[data-private]")) {
        // A private final turn must not expose the preceding reply in its place.
        rows.clear();
        continue;
      }
      if (inList === el || !allowed(el) || (widget && el.closest("a"))) continue;
      const parent = el.parentElement;
      if (!explicit && parent?.closest(message)) continue;
      if (!explicit && !el.matches(turn) && parent?.closest(turn + "," + fallback)) continue;
      for (let p = parent; p; p = p.parentElement) rows.delete(p);
      rows.add(el);
    }

    function speaker(el) {
      if (turns.has(el)) return turns.get(el).role;
      let inferred = "unknown";
      for (let p = el; p && !p.matches(list + ',main,[role="main"]'); p = p.parentElement) {
        const role = p.getAttribute("data-message-author-role") || p.getAttribute("data-role") ||
          p.getAttribute("data-sender") || p.getAttribute("data-hatch-message");
        if (/^(user|human|self|me)$/i.test(role)) return "user";
        if (/^(assistant|model|bot|ai|muse)$/i.test(role)) return "assistant";
        const marker = (p.getAttribute("data-testid") || "") + " " + (p.getAttribute("class") || "");
        if (inferred !== "unknown") continue;
        if (/(?:^|[\s_-])(?:user|human)(?:$|[\s_-])/i.test(marker)) inferred = "user";
        if (/(?:^|[\s_-])(?:assistant|bot|reply)(?:$|[\s_-])/i.test(marker)) inferred = "assistant";
      }
      return inferred;
    }

    const addresses = /(?:(?:https?|ftp|file|blob|data|mailto|javascript):|www\.)\S+/gi;

    function readText(row) {
      // Keep excluded turns as boundaries. Skipping them in row selection
      // could make a previous answer appear current or actionable.
      if (row.closest(nonChat)) return { content: "", complete: false };
      // Read text nodes only after pruning controls and hidden branches.
      let text = "";
      let complete = true;
      function walk(el) {
        if (widget && el.matches("pre,code,kbd,samp")) {
          text += "[代码]";
          return;
        }
        if (el.matches('pre,code,kbd,samp,img,picture,canvas,object,embed,figure,table,[data-attachment-id],[data-upload-id]')) {
          complete = false;
        }
        for (const child of el.childNodes) {
          if (text.length > 16000) { complete = false; break; }
          if (child.nodeType === 3) {
            text += child.nodeValue.slice(0, 16001 - text.length);
          } else if (child.nodeType === 1) {
            if ((hatch && child.matches("blockquote")) || child.matches(nonChat) || !allowed(child)) { complete = false; continue; }
            const block = /^(BR|P|DIV|PRE|BLOCKQUOTE|LI|TR|H[1-6])$/.test(child.tagName);
            if (block && text && !text.endsWith("\n")) text += "\n";
            const start = text.length;
            walk(child);
            if (widget && child.tagName === "A") {
              // A displayed address can span several styled nodes. Process
              // the full visible label without ever reading the destination.
              const label = text.slice(start).replace(addresses, "");
              const domain = /^(?:\/\/|(?:[\w-]+\.)+[a-z]{2,}(?:[/:?#]|$))/i;
              text = text.slice(0, start) + (domain.test(label.trim()) ? "" : label);
            }
            if (block && text && !text.endsWith("\n")) text += "\n";
          }
        }
      }
      const parts = turns.get(row)?.parts;
      if (parts?.length) {
        for (const part of parts) {
          if (text && !text.endsWith("\n")) text += "\n";
          walk(part);
        }
      } else walk(row);
      if (/-----BEGIN [A-Z ]*PRIVATE KEY/i.test(text)) return { content: "", complete: false };
      if (widget) {
        text = text.replace(/(?:\x60{3}|~~~)[\s\S]*?(?:\x60{3}|~~~|$)|\x60[^\x60\n]*(?:\x60|$)/g, "[代码]")
          .replace(/!?\[([^\]\n]*)\]\([^)\n]*\)/g, "$1");
      }
      const sensitive = /(?:\b(?:bearer|authorization|password|cookie|api[_ -]?key|(?:access[_ -]?|refresh[_ -]?)?token|secret)\b|\bsk-[\w-]{12,}|\beyJ[\w-]+\.[\w-]+\.[\w-]+|密码|验证码|密钥)/i;
      // A credential can follow its label on the next line. Never archive a partial reply.
      if ((widget || hatch) && sensitive.test(text)) return { content: "", complete: false };
      const safe = text.split(/\r?\n/).filter(line => !sensitive.test(line)).join("\n").replace(addresses, "");
      const content = (safe.includes("@") ? safe.replace(/[^\s@]{1,80}@[^\s@.]+\.[^\s@]+/g, "") : safe).trim();
      complete = complete && text.length <= 16000 && content === text.trim() && !/[\x60]|\]\s*\(|~~~/u.test(content);
      return { content, complete };
    }

    function conflictingSpeaker(el) {
      return el.matches('[data-testid="user" i],[data-testid="user-message" i]') ||
        ["data-message-author-role", "data-role", "data-sender", "data-hatch-message"].some(attr =>
          /^(user|human|self|me|tool|system)$/i.test(el.getAttribute(attr)));
    }

    function explicitAssistant(row, content) {
      // A nested bubble must represent the entire turn. An omitted sibling
      // might contain a warning that changes the meaning of a suggested reply.
      let confirmed = false;
      for (let p = row; p && !p.matches(list + ',main,[role="main"]'); p = p.parentElement) {
        if (p.matches("code,pre")) return false;
        if (!widget && !p.matches(standard + "," + turn)) continue;
        if (!widget && p !== row) {
          const outer = readText(p);
          if (!outer.complete || outer.content !== content) return false;
        }
        const role = p.getAttribute("data-message-author-role") || p.getAttribute("data-role") ||
          p.getAttribute("data-sender") || p.getAttribute("data-hatch-message");
        if (role && !/^(assistant|model|bot|ai|muse)$/i.test(role)) return false;
        if (widget && conflictingSpeaker(p)) return false;
        if (role || p.matches('[data-testid="assistant-message" i],[data-testid="assistant-response" i]') ||
            (widget && p.matches('[data-testid="assistant" i]'))) confirmed = true;
      }
      return confirmed;
    }

    const shown = el => {
      const rect = el.getBoundingClientRect();
      if (!rect.width || !rect.height || el.closest('[hidden],[inert],[aria-hidden="true"]')) return false;
      for (let p = el; p; p = p.parentElement) {
        const s = getComputedStyle(p);
        if (s.visibility !== "visible" || Number(s.opacity) === 0 || s.contentVisibility === "hidden") return false;
      }
      return true;
    };
    const blocked = [
      '[data-hatch-approval-surface]', 'dialog[open]', '[role="dialog"]', '[role="alertdialog"]', '[aria-modal="true"]',
      '[aria-busy="true"]', '[data-streaming="true"]', '[data-testid*="approv" i]',
      '[class*="approval" i]', '[data-testid*="confirm" i]', '[data-testid*="stop" i]',
      '[class*="permission" i]', '[class*="authorize" i]', '[class*="consent" i]', '[data-testid*="permiss" i]',
      '[data-testid*="streaming" i]', 'input[type="password"]', 'input[type="email"]', 'input[autocomplete="one-time-code"]',
    ].join(",");
    const blockingAction = /stop|cancel generation|approv|confirm|allow|reject|permission|decline|authorize|deny|停止|批准|审批|确认|同意|拒绝|允许|授权|中止/i;
    const unfinished = ["streaming", "generating", "sending", "queued", "waiting_approval", "waiting-approval"]
      .flatMap(s => ['[data-state="' + s + '" i]', '[data-status="' + s + '" i]']).join(",");
    const latestRow = Array.from(rows).at(-1);
    const inProgress = latestRow?.closest(unfinished) ||
      Array.from(root.querySelectorAll(unfinished)).some(el => mounted(el) || (widget && shown(el)));

    // Only the current completed answer may be published. Do not walk back
    // through unanswered questions or expose an editor or document's contents.
    if (widget) {
      const editable = 'input,textarea,[contenteditable],[role="textbox"],[class*="draft" i],[data-testid*="draft" i]';
      const documentTiles = new Set();
      let row = latestRow;
      if (hatch) {
        // Muse mounts a generated document as its own non-text envelope. Its
        // thumbnail and excerpt have a button role, even for a read-only view.
        // Recognize the rendered structure, never the words in the excerpt.
        const tile = '[role="button"][data-testid*="file" i][data-testid*="card" i]';
        function hasOtherText(node) {
          return Array.from(node.childNodes).some(child => child.nodeType === 3 ? !!child.nodeValue.trim() :
            child.nodeType === 1 && allowed(child) && hasOtherText(child));
        }
        for (const el of root.querySelectorAll(tile)) {
          if (!shown(el)) continue;
          const owner = el.closest("[data-message-id],[data-hatch-message-id]");
          const parts = turns.get(owner)?.parts;
          // Reject an unfamiliar tile before the generic button check can
          // read its excerpt. A profile-card is not a file card.
          const kind = el.getAttribute("data-testid").replace(/([a-z])([A-Z])/g, "$1-$2");
          if (!/(?:^|[^a-z])file/i.test(kind) || !el.matches("[tabindex].block.max-w-full.w-80.cursor-pointer") ||
              parts?.length !== 1 || parts[0] !== owner || hatchRole(el) !== "assistant" ||
              el.matches("button,a,[aria-label],[title],[aria-haspopup],[aria-pressed],[aria-expanded]") ||
              el.closest("form,dialog,[form],[formaction],[commandfor],[popovertarget]") ||
              el.querySelector('button,a,select,summary,[tabindex],[role]:not([role="img"]):not([role="presentation"]),iframe,object,embed') ||
              owner.querySelector([paragraph, mine, editable, unfinished, "[data-private],[data-sensitive]"].join(",")) ||
              owner.querySelectorAll(tile).length !== 1 || hasOtherText(owner) ||
              !el.querySelector("img") || !el.querySelector(".pointer-events-none") ||
              !el.querySelector(".truncate") || !el.querySelector("p")) return empty;
          documentTiles.add(el);
          if (owner === latestRow) {
            const text = Array.from(rows).at(-2);
            if (!text || !turns.get(text)?.parts.some(part => part.matches(paragraph))) return empty;
            row = text;
          }
        }
      }
      if (!row || !mounted(row) || lists.length > 1 || (main && lists.length !== localLists.length) ||
          speaker(row) !== "assistant" || (!hatch && !explicitAssistant(row)) ||
          (hatch && (hatchRole(row) !== "assistant" || row.querySelector("[data-private],[data-sensitive]"))) ||
          Array.from(row.querySelectorAll(message)).some(el => allowed(el) && conflictingSpeaker(el)) ||
          inProgress ||
          window.__maamWebReplyTracker?.pending || Object.keys(window.__maamGroupJobs || {}).length ||
          Array.from(document.querySelectorAll(blocked)).some(shown)) return empty;
      const { content } = readText(row);
      if (!content) return empty;
      function closedChoice(btn) {
        if (!hatch || !root.contains(btn) || !btn.matches('button[type="button"]:disabled') ||
            !btn.closest(".hatch-chat-groupable-bubble") || hatchRole(btn) !== "assistant" || btn.closest("form,dialog") ||
            btn.matches("[aria-label],[title],[form],[formaction],[commandfor],[popovertarget]")) return false;
        // A previous assistant turn can keep its answered options mounted.
        // Keep the current turn and any unrelated or still enabled actions gated.
        for (let p = btn.parentElement; p && p !== root; p = p.parentElement) {
          const item = turns.get(p);
          if (!item) continue;
          if (p.contains(row) || row.contains(p) || !(p.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING)) return false;
          if (item.role === "assistant") return true;
          // Muse can mount answered options in a separate envelope without
          // a text paragraph. Recognize only its inactive option group. Do
          // not infer an author for this row or make it readable as a reply.
          return item.role === "unknown" && item.parts.length === 1 && item.parts[0] === p &&
            p.matches("[data-message-id]") && btn.matches('[aria-disabled="true"]') &&
            !!btn.closest(".rounded-10.flex.w-full.text-start.cursor-default") &&
            btn.parentElement.querySelectorAll("button:disabled").length > 1 &&
            !btn.parentElement.querySelector('button:enabled,[role="button"]:not(button)');
        }
        return false;
      }
      // A literal “确认” in a reply's own answer choices is not by itself
      // an approval. Ambiguous controls, dialogs and permissions still block.
      function inlineChoice(btn, labels) {
        if (!labels.every(s => /^(确认|confirm)$/i.test(s.trim())) ||
            !btn.matches('button[type="button"]') || btn.closest("form,dialog") ||
            btn.matches("[form],[formaction],[formtarget],[popovertarget],[commandfor]")) return false;
        const group = btn.closest('.choices,[role="group"][aria-label="选项"],[role="group"][aria-label="choices" i]');
        if (!group || !row.contains(group) || group.querySelector(editable) ||
            /授权|审批|批准|权限|允许|请求|执行|访问|删除|支付|购买|转账|重置|approve|permission|authorize|allow|delete|purchase|payment|reset/i.test(content)) return false;
        const buttons = Array.from(group.querySelectorAll('button,[role="button"]')).filter(shown);
        return buttons.length > 1 && buttons.every(other => other.matches('button[type="button"]') &&
          !/取消|暂不|拒绝|cancel|deny|reject|decline/i.test([other.innerText, other.getAttribute("aria-label")].join(" ")));
      }
      for (const btn of document.querySelectorAll('button,[role="button"]')) {
        if (!shown(btn) || btn.closest(editable) || btn.querySelector(editable)) continue;
        if (blockingAction.test(btn.getAttribute("data-testid"))) return empty;
        if (documentTiles.has(btn)) continue;
        const labels = [btn.getAttribute("aria-label"), btn.getAttribute("title"), btn.innerText].filter(Boolean);
        if (!labels.some(s => blockingAction.test(s))) continue;
        if (closedChoice(btn) && !/stop|cancel generation|停止|中止/i.test(btn.innerText)) continue;
        if (!inlineChoice(btn, labels)) return empty;
      }
      return JSON.stringify({ role: "assistant", content: Array.from(content).slice(0, 512).join("") });
    }

    const messages = [];
    const recentIds = [];
    let latestOmitted = false;
    let cleanAssistant = false;
    let remaining = 180000;
    let truncated = false;
    for (const row of Array.from(rows).reverse()) {
      const rect = row.getBoundingClientRect();
      if ((!rect.width || !rect.height) && getComputedStyle(row).display !== "contents") continue;
      let { content, complete } = readText(row);
      if (!content) {
        if (!messages.length) latestOmitted = true;
        continue;
      }
      if (messages.length === 80 || remaining <= 0) {
        truncated = true;
        break;
      }
      const limit = Math.min(16000, remaining);
      if (!messages.length && !latestOmitted && complete && content.length <= limit && speaker(row) === "assistant") {
        cleanAssistant = explicitAssistant(row, content);
      }
      if (content.length > limit) {
        content = content.slice(0, limit).replace(/[\uD800-\uDBFF]$/, "");
        truncated = true;
      }
      if (!content) break;
      if (recentIds.length < 4) {
        const source = row.closest("[data-message-id],[data-hatch-message-id]");
        recentIds.push(source?.getAttribute("data-message-id") || source?.getAttribute("data-hatch-message-id"));
      }
      messages.push({ role: speaker(row), content });
      remaining -= content.length;
    }
    if (!messages.length) return empty;
    messages.reverse();

    // Keep ordinary messages visible even while another action blocks replies.
    // Inspect control state only. Never include a draft, attachment or URL in IPC.
    // Inferred layout and a sender-only wrapper are evidence for display
    // only, even when the wrapper also contains a generic message-bubble.
    let readOnly = hatch;
    for (let el = latestRow; !readOnly && el && el !== root; el = el.parentElement) {
      readOnly = el.matches(supplemental) && !el.matches(standard);
    }
    if (readOnly) {
      return JSON.stringify({ messages, truncated, canSend: false, allowChoices: false, revision: "" });
    }
    const editors = Array.from(document.querySelectorAll('textarea,[contenteditable="true"],[role="textbox"]'));
    const buttons = Array.from(document.querySelectorAll("button"));
    const visibleEditors = editors.filter(shown);
    const editor = visibleEditors.length === 1 ? visibleEditors[0] : null;
    const pendingUpload = ["pending-attachment", "pending-upload", "upload-progress"].flatMap(name =>
      ['[data-testid*="' + name + '" i]', '[class*="' + name + '" i]']).join(",");
    const attachments = [
      '[data-attachment-id]', '[data-upload-id]', '[data-testid*="attachment-preview" i]',
      '[data-testid*="file-chip" i]', '[class*="attachment-preview" i]', '[class*="file-chip" i]',
      '[data-testid="attachment"]', '[class~="attachment"]', pendingUpload,
    ].join(",");
    function composer() {
      if (!editor || !main || !main.contains(editor) || lists.length !== 1 || localLists.length !== 1 ||
          root.contains(editor) || latestOmitted || inProgress || messages.at(-1).role === "user" ||
          window.__maamWebReplyTracker?.pending || Object.keys(window.__maamGroupJobs || {}).length ||
          editor.readOnly || editor.matches(':disabled,[aria-disabled=true],[aria-readonly=true]') ||
          editor.closest('nav,aside,header,[role="search"],[role="navigation"],[role="complementary"],' +
            '[data-message-id],[data-message-author-role],[data-testid*="settings" i],[class*="sidebar" i],[class*="settings" i]') ||
          Array.from(document.querySelectorAll(blocked)).some(shown)) return null;
      const hint = [editor.getAttribute("aria-label"), editor.getAttribute("placeholder"),
        editor.getAttribute("data-placeholder"), editor.getAttribute("data-testid")].join(" ");
      if (!/message|composer|消息|訊息|发给\s*Muse|发送给\s*Muse/i.test(hint) ||
          /search|filter|comment|edit|login|搜索|筛选|编辑|评论|登录/i.test(hint)) return null;
      if (!(editor instanceof HTMLTextAreaElement) && !editor.isContentEditable) return null;
      const scope = editor.closest("form") || editor.parentElement?.closest('[data-testid*="composer" i],[class~="composer"]') || editor.parentElement;
      if (!scope || scope.matches('main,[role="main"],body,html') ||
          scope.matches("form[action],form[target]") ||
          Array.from(document.querySelectorAll('input[type="file"]')).some(input => input.files?.length) ||
          scope.querySelector(attachments + ",img,video,audio")) return null;
      // The pending-file tray may be a sibling of the form or a portal. Only
      // ignore file previews already scoped to a mounted transcript bubble.
      for (const item of document.querySelectorAll(attachments)) {
        if (!shown(item)) continue;
        if (item.matches(pendingUpload)) return null;
        const row = item.parentElement?.closest(standard);
        if (!row || !rows.has(row)) return null;
      }
      let send = null;
      const sendName = /^(?:send(?:[ _-]message)?(?:[ _-]button)?|发送(?:消息)?|發送(?:訊息)?|傳送(?:訊息)?)$/i;
      for (const btn of document.querySelectorAll('button,[role="button"]')) {
        if (!shown(btn) || btn.closest('nav,aside,header,a,[contenteditable]')) continue;
        const labels = [btn.getAttribute("aria-label"), btn.getAttribute("title"), btn.innerText]
          .map(s => (s || "").trim()).filter(Boolean);
        const testId = btn.getAttribute("data-testid") || "";
        if ([...labels, testId].some(s => blockingAction.test(s))) return null;
        if (!labels.some(s => sendName.test(s)) && !sendName.test(testId)) continue;
        if (send || !scope.contains(btn) || !btn.matches("button") || labels.some(s => !sendName.test(s)) ||
            btn.matches('[formaction],[form],[formtarget],[popovertarget],[commandfor]') ||
            /delete|remove|pay|upload|voice|record|attach|purchase|submit|删除|支付|提交|上传|语音|录音|附件/i.test(testId)) return null;
        send = btn;
      }
      return send;
    }
    const send = composer();
    const occupied = send && (editor instanceof HTMLTextAreaElement ? editor.value.length > 0 :
      editor.childNodes.length > 0 && !(editor.childNodes.length === 1 && editor.firstChild.nodeName === "BR"));
    // Index the exact pair in this document so the sender never guesses or
    // searches for a substitute. A draft changes the phase, not the topic.
    const pair = send ? editors.indexOf(editor) + "." + buttons.indexOf(send) : "-";
    const context = JSON.stringify([location.origin, location.pathname, location.search, location.hash,
      performance.timeOrigin, messages.length, recentIds, messages.slice(-4), cleanAssistant, pair]);
    let hash = 2166136261;
    for (let i = 0; i < context.length; i++) hash = Math.imul(hash ^ context.charCodeAt(i), 16777619);
    const revision = (occupied ? "d" : "e") + pair + "." + (hash >>> 0).toString(36);
    const canSend = Boolean(send && !occupied && window.__maamMuseCardSent !== revision);
    return JSON.stringify({ messages, truncated, canSend, allowChoices: canSend && cleanAssistant, revision });
  } catch {
    return empty;
  }
})
