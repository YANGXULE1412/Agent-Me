// Rust supplies the fixed read-only probe and two JSON-encoded strings.
// One synchronous attempt. A rejected or stale action never falls back to Enter.
((read, expected, text) => {
  const refused = '{"sent":false}';
  const draft = '{"sent":false,"draft":true}';
  let undo = null;
  const failed = () => {
    try {
      return !undo || undo() ? refused : draft;
    } catch {
      return draft;
    }
  };
  try {
    if (typeof text !== "string" || !text.trim() || text.length > 2000 ||
        /[\u0000-\u001f\u007f]/.test(text) || typeof expected !== "string") return refused;
    const pair = /^e(\d+)\.(\d+)\.[a-z0-9]+$/.exec(expected);
    if (!pair) return refused;
    const initial = JSON.parse(read());
    if (initial.revision !== expected || !initial.canSend || window.__maamMuseCardSent === expected) return refused;
    const getEditor = () => document.querySelectorAll('textarea,[contenteditable="true"],[role="textbox"]')[Number(pair[1])];
    const getButton = () => document.querySelectorAll("button")[Number(pair[2])];
    const editor = getEditor();
    const button = getButton();
    if (!editor || !button || editor.disabled || editor.readOnly) return refused;
    const textarea = editor instanceof HTMLTextAreaElement;
    const original = textarea ? [] : Array.from(editor.childNodes);
    const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set;
    const inserted = textarea ? null : document.createTextNode(text);
    const owned = () => textarea ? editor.value === text :
      editor.childNodes.length === 1 && editor.firstChild === inserted && inserted.data === text;
    const unchanged = () => editor.isConnected && button.isConnected &&
      getEditor() === editor && getButton() === button && window.__maamMuseCardSent !== expected &&
      JSON.parse(read()).revision === "d" + expected.slice(1);
    const restore = () => {
      // The input event can navigate, replace the composer or add a file. If
      // anything changed, leave the editor alone and tell the user to check it.
      if (!unchanged() || !owned()) return false;
      if (textarea) setter.call(editor, "");
      else editor.replaceChildren(...original);
      editor.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "deleteContentBackward", data: null }));
      return getEditor() === editor && JSON.parse(read()).revision === expected;
    };
    if (textarea) {
      if (editor.value !== "" || (editor.maxLength >= 0 && text.length > editor.maxLength)) return refused;
      undo = restore;
      setter.call(editor, text);
    } else {
      if (!editor.isContentEditable || (editor.childNodes.length &&
          !(editor.childNodes.length === 1 && editor.firstChild.nodeName === "BR"))) return refused;
      undo = restore;
      editor.replaceChildren(inserted);
    }
    editor.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }));
    // An input handler may have changed the route, editor, pending actions,
    // attachment state or send button. Never queue a later click or retry.
    if (!unchanged() || !owned() || button.matches(':disabled,[aria-disabled=true]') ||
        getComputedStyle(button).pointerEvents === "none") return failed();
    window.__maamMuseCardSent = expected;
    // Once click dispatch begins the page may already have submitted the text.
    // Never attempt a second action in that case, even if the call throws.
    undo = () => false;
    button.click();
    return '{"sent":true}';
  } catch {
    return failed();
  }
})
