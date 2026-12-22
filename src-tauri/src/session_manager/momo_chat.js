// Momo 和私人联系人共用同一页。每次执行都重新核对路由和收件人，不能退回通用选择器。
function momoChat({ action, id, prompt }) {
  const fail = (error, state = "error") => JSON.stringify({ state, error });
  const wrongChat = "请在该账号中打开 Momo 本人的对话，再使用群聊";
  const unconfirmed = "无法确认本次 Momo 消息，请在原网页核对，未自动重发";
  try {
    if (window.top !== window || location.origin !== "https://hey-momo.com" ||
        location.pathname !== "/app" || location.search || location.hash !== "#/chat/momo") {
      return fail(wrongChat);
    }
    const visible = el => el?.isConnected && el.getClientRects().length &&
      getComputedStyle(el).visibility === "visible";
    const unique = (root, selector) => {
      const elements = root?.querySelectorAll(selector);
      return elements?.length === 1 ? elements[0] : null;
    };
    if (Array.from(document.querySelectorAll("main.login.signin")).some(visible)) {
      return fail("请先在该账号中登录 Momo", "needs_auth");
    }
    const chat = unique(document, ".thread-body .chat-col");
    const form = unique(chat, "form.composer");
    const field = unique(form, ".composer-row textarea.field#field-momo");
    if (!visible(field) || field.form !== form || unique(form, "textarea") !== field) {
      return fail(wrongChat);
    }
    const job = window.__maamMomoTurn;
    const busy = chat.querySelector(".msg.working") || form.querySelector('.send[data-mode="stop"]');
    const rows = () => Array.from(chat.querySelectorAll(".msg[data-id]")).filter(el => el.dataset.id);
    if (action === "prepare" || action === "submit") {
      if (job?.id === id && job.submitted) return fail(unconfirmed);
      if (busy || chat.querySelector(".msg.you.sending")) return fail("Momo 正在处理消息，本次未发送");
      const button = unique(form, 'button.send[type="submit"]');
      if (!button || button.form !== form || button.hasAttribute("formaction") ||
          (form.hasAttribute("action") && form.action !== location.href) ||
          field.matches(":disabled") || field.readOnly) {
        return fail("Momo 输入框或发送按钮不可用，本次未发送");
      }
      if (Array.from(form.querySelectorAll('input[type="file"]')).some(input => input.files?.length)) {
        return fail("Momo 输入框已有附件，本次未发送");
      }
      if (action === "prepare") {
        if (field.value) return fail("Momo 输入框中已有草稿，请先处理草稿");
        const text = prompt.replace(/\r\n?/g, "\n");
        if (!text.trim() || (field.maxLength >= 0 && text.length > field.maxLength)) {
          return fail("Momo 消息为空或超出输入框长度限制");
        }
        if (!window.__maamMomoWatching) {
          const clear = () => { delete window.__maamMomoTurn; };
          window.addEventListener("hashchange", clear);
          window.addEventListener("pagehide", clear);
          window.__maamMomoWatching = true;
        }
        const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set;
        window.__maamMomoTurn = { id, field, text };
        setter.call(field, text);
        field.dispatchEvent(new Event("input", { bubbles: true }));
        return JSON.stringify({ state: "prepared" });
      }
      // 受控表单会在 input 后更新按钮状态。只有第二次检查通过才允许单击一次。
      if (job?.id !== id || field !== job.field || field.value !== job.text ||
          !visible(button) || button.matches(":disabled") || button.getAttribute("aria-disabled") === "true") {
        return fail("Momo 输入框已变化或发送按钮不可用，本次未点击发送");
      }
      job.history = new Set(rows().map(el => el.dataset.id));
      job.submitted = Date.now();
      delete job.field;
      button.click();
      return JSON.stringify({ state: "submitted" });
    }

    if (action !== "poll" || job?.id !== id || !job.submitted) return fail(unconfirmed);
    const messages = rows();
    // 翻页补载的旧记录可能与本次问题相同。只接受原末条消息之后的新回显。
    const boundary = messages.findLastIndex(el => job.history.has(el.dataset.id));
    if (job.history.size && boundary < 0) return fail(unconfirmed);
    const fresh = messages.slice(boundary + 1);
    const own = fresh.filter(el => el.matches(".you, .own-msg"));
    if (own.length > 1) return fail(unconfirmed);
    const user = own[0];
    if (!user || user.matches(".sending")) {
      if (job.userId || Date.now() - job.submitted >= 15000) return fail(unconfirmed);
      return JSON.stringify({ state: "streaming" });
    }
    const echo = user.querySelector(".bubble.body");
    if (!user.matches(".you") || !visible(echo) || echo.innerText.trim() !== job.text.trim() ||
        (job.userId && job.userId !== user.dataset.id)) return fail(unconfirmed);
    job.userId = user.dataset.id;
    const reply = fresh.slice(fresh.indexOf(user) + 1).find(el =>
      el.matches(".msg[data-id]:not(.you):not(.own-msg)") && visible(el.querySelector(".bubble.body.md")));
    const text = reply?.querySelector(".bubble.body.md").innerText.trim() || "";
    if (busy || !text || text !== job.last || reply.dataset.id !== job.replyId) {
      job.last = text;
      job.replyId = reply?.dataset.id;
      job.stableSince = Date.now();
    }
    const done = !busy && text && Date.now() - job.stableSince >= 800;
    return JSON.stringify({ state: done ? "done" : "streaming", text });
  } catch (_) {
    return fail(unconfirmed);
  }
}
