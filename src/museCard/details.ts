import * as flags from "country-flag-icons/string/3x2";
import type { CardSession } from "./model";
import { cardRegion } from "./region";

// The card runs offline too. Only look up artwork shipped in the app.
export function showFlag(image: HTMLImageElement, node: string) {
  const code = cardRegion(node);
  if (code && Object.hasOwn(flags, code)) {
    if (image.dataset.region !== code) {
      image.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(flags[code as keyof typeof flags]);
      image.dataset.region = code;
    }
    image.hidden = false;
  } else {
    image.hidden = true;
    delete image.dataset.region;
    image.removeAttribute("src");
  }
}

export function quotaLevel(s: CardSession) {
  if (s.offline) return "unknown";
  if (s.value === "∞") return "unlimited";
  if (s.percent === null || !Number.isFinite(s.percent)) return "unknown";
  if (s.percent <= 0) return "empty";
  if (s.percent <= 25) return "low";
  if (s.percent <= 50) return "medium";
  return "high";
}

// Use the full row as a hit target. Briefly crossing the rail on the way to
// a reply should not cover the reply, and only one hint may be open at once.
export function detailHints(root: HTMLElement) {
  let active: HTMLElement | undefined;
  let pending: number | undefined;
  function dismiss() {
    window.clearTimeout(pending);
    const visible = active && !active.hidden;
    if (active) active.hidden = true;
    active = undefined;
    return visible;
  }
  for (const row of root.querySelectorAll<HTMLElement>(".details > div")) {
    const tip = document.createElement("div");
    tip.className = "detail-tip";
    tip.hidden = true;
    // The row's accessible name already contains all three fields.
    tip.setAttribute("aria-hidden", "true");
    tip.innerHTML = "<span></span><b></b><small></small>";
    row.append(tip);
    function reveal(delay: boolean) {
      if (!root.classList.contains("compact")) return;
      dismiss();
      active = tip;
      if (delay) pending = window.setTimeout(() => { tip.hidden = false; }, 170);
      else tip.hidden = false;
    }
    const leave = () => { if (active === tip) dismiss(); };
    row.onpointerenter = () => reveal(true);
    row.onpointerleave = leave;
    row.onpointerdown = () => reveal(false);
    row.onfocus = () => reveal(false);
    row.onblur = leave;
  }
  window.addEventListener("blur", dismiss);
  // A long node name can cover a keyboard-focused reply. The first keyboard
  // activation then dismisses the overlay instead of sending a hidden action.
  root.addEventListener("click", event => {
    if (event.detail || !active || active.hidden || !(event.target instanceof Element)) return;
    const button = event.target.closest(".chat button");
    if (!button) return;
    const hint = active.getBoundingClientRect(), target = button.getBoundingClientRect();
    if (hint.left < target.right && hint.right > target.left && hint.top < target.bottom && hint.bottom > target.top) {
      dismiss();
      event.preventDefault();
      event.stopPropagation();
    }
  }, true);
  return {
    dismiss,
    set(row: HTMLElement, name: string, value: string, extra = "") {
      const caption = [name, value, extra].filter(Boolean).join(" · ");
      row.setAttribute("aria-label", caption);
      if (!root.classList.contains("compact")) {
        row.removeAttribute("tabindex");
        row.title = caption;
        return;
      }
      row.removeAttribute("title");
      row.tabIndex = 0;
      const tip = row.querySelector<HTMLElement>(".detail-tip")!;
      tip.children[0].textContent = name;
      tip.children[1].textContent = value;
      tip.children[2].textContent = extra;
    },
  };
}
