// Keep a single scroll surface. These controls only move the viewport, never
// select or submit an answer. Geometry comes from the real fonts and window.
export function compactReader(
  root: HTMLElement, feed: HTMLElement, say: (zh: string, en: string) => string,
) {
  const nav = root.querySelector<HTMLElement>(".read-nav")!;
  const jump = nav.querySelector<HTMLButtonElement>(".read-jump")!;
  const more = nav.querySelector<HTMLButtonElement>(".read-more")!;
  let group: HTMLElement | null = null;
  let choices: HTMLElement[] = [];
  let bookmark = 0;
  let target = 0;
  let further = 0;
  let leadingFragment = 0;

  // Leave a line of context on consecutive pages, even for a single answer
  // taller than the viewport. Scroll ordinary answers as a whole.
  function nextPage() {
    return feed.scrollTop + Math.max(1, feed.clientHeight - 20);
  }
  function sync() {
    const height = feed.clientHeight;
    const max = feed.scrollHeight - height;
    const enabled = root.classList.contains("compact") && height > 0 && max > 1;
    nav.hidden = jump.hidden = !enabled;
    const top = Math.max(0, feed.scrollTop);
    const end = top >= max - 1;
    feed.classList.toggle("above", enabled && top > 1);
    feed.classList.toggle("below", enabled && !end);
    feed.classList.toggle("trim-first-line", enabled && end && leadingFragment > 0);
    if (!enabled) {
      more.hidden = true;
      feed.classList.remove("at-list");
      return;
    }

    let label: string;
    let returning = false;
    let aligned = false;
    further = 0;
    if (group) {
      const edge = feed.getBoundingClientRect().top;
      const start = group.getBoundingClientRect().top - edge + top;
      aligned = start - top < 4;
      const destination = Math.min(max, Math.max(0, start - 2));
      returning = top >= destination - 1 || end;
      if (returning) {
        target = bookmark < destination - 1 ? bookmark : 0;
        label = say("回到正文", "Back to text");
        if (!end) {
          const firstUnread = choices.find(c => c.getBoundingClientRect().bottom > edge + height + .5);
          if (firstUnread) {
            const offset = firstUnread.getBoundingClientRect().top - edge;
            further = offset > 2 ? top + offset - 1 : nextPage();
            label = say("正文", "Text");
          }
        }
      } else {
        target = destination;
        label = say(choices.length + " 个选项", choices.length + " choices");
      }
    } else {
      returning = end;
      target = end ? 0 : nextPage();
      label = end ? say("回到开头", "Top") : say("看下文", "Read on");
    }
    feed.classList.toggle("at-list", aligned);
    if (jump.textContent !== label) jump.textContent = label;
    jump.classList.toggle("return", returning);
    jump.title = group && !returning ? say("跳到选项，不会发送", "Go to choices without sending") : label;
    more.hidden = !further;
    if (further) {
      more.textContent = say("更多", "More");
      more.title = say("查看后面的选项", "Show more choices");
    }
  }

  function layout(reset: boolean) {
    if (reset) bookmark = 0;
    const compact = root.classList.contains("compact");
    const bubble = compact ? feed.querySelector<HTMLElement>(".bubble") : null;
    if (bubble) bubble.classList.toggle("prose", bubble.clientHeight > 24);
    group = compact ? feed.querySelector<HTMLElement>(".choices") : null;
    choices = group ? Array.from(group.querySelectorAll<HTMLElement>(".choice")) : [];
    leadingFragment = 0;
    if (group) {
      // Size single- and double-line rows by their content. Do not clip longer
      // labels or reduce the font to force the whole list onto the screen.
      group.classList.remove("snug");
      if (choices.length <= 3 && group.offsetHeight > feed.clientHeight - 3) {
        group.classList.add("snug");
        if (group.offsetHeight > feed.clientHeight - 3) group.classList.remove("snug");
      }
      // At the last scroll position, show whole lines of context above the
      // choices. Avoid a fragment of the previous line just below the title.
      if (bubble && feed.scrollHeight > feed.clientHeight && group.offsetHeight < feed.clientHeight) {
        const line = parseFloat(getComputedStyle(bubble).lineHeight);
        const lastTop = feed.getBoundingClientRect().top + feed.scrollHeight - feed.clientHeight - feed.scrollTop;
        const remaining = bubble.getBoundingClientRect().bottom - lastTop;
        if (remaining > 0 && line > 0) {
          const partial = remaining % line;
          if (partial < line - 1) leadingFragment = Math.round(partial);
        }
      }
    }
    feed.style.setProperty("--fragment", leadingFragment + "px");
    sync();
  }
  function move(offset: number, keyboard: boolean) {
    feed.scrollTop = offset;
    sync();
    if (keyboard) feed.focus({preventScroll:true});
  }
  jump.onclick = event => {
    if (group && target > feed.scrollTop) bookmark = feed.scrollTop;
    move(target, !event.detail);
  };
  more.onclick = event => { if (further) move(further, !event.detail); };
  return { layout, sync };
}
