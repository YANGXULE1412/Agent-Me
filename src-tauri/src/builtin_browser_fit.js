// Desktop sites with a minimum width can overflow a split pane. Leave fluid layouts alone.
(() => {
  if (window !== window.top || !/^https?:$/.test(location.protocol)) return;

  let applied = "";
  let widthLimit = "";
  let timer;
  const widths = new WeakMap();
  // Follow only overflowing layout containers. A closed drawer can extend the
  // document's scrollWidth, while a wide table inside the same app still needs fitting.
  const clippedLayoutWidth = (body, available) => {
    let required = body.offsetWidth;
    let budget = 48;
    const measure = (parent) => {
      for (let i = 0; i < parent.children.length && budget > 0; i++) {
        budget--;
        const child = parent.children[i];
        const rect = child.getBoundingClientRect();
        if (rect.width <= 0 || rect.right <= 0 || rect.left >= available) continue;
        const style = getComputedStyle(child);
        if (style.visibility === "hidden" || /^(absolute|fixed)$/.test(style.position)) continue;
        if (rect.width > available) required = Math.max(required, rect.right);
        if (child.scrollWidth > child.clientWidth + 1 && style.overflowX === "visible") measure(child);
      }
    };
    measure(body);
    return required;
  };
  const fit = () => {
    const root = document.documentElement;
    const body = document.body;
    if (!root || !body || root.tagName !== "HTML") return;

    // Always measure at the site's own scale. Never overwrite a site's zoom setting.
    if (widthLimit && root.style.maxWidth === widthLimit) root.style.removeProperty("max-width");
    widthLimit = "";
    if (root.style.zoom && root.style.zoom !== applied) return;
    if (applied) root.style.removeProperty("zoom");
    applied = "";
    const available = root.clientWidth;
    let required = Math.max(root.scrollWidth, body.offsetWidth);
    // Skip hidden panes and oversized canvases that are intended to scroll.
    if (document.fullscreenElement || available < 200 || required <= available + 1) return;
    // A fluid 100vw element can include the scrollbar gutter even when the body fits.
    if (required === window.innerWidth && body.offsetWidth <= available) return;
    const rootStyle = getComputedStyle(root);
    const bodyStyle = getComputedStyle(body);
    if (parseFloat(rootStyle.zoom) !== 1 || parseFloat(bodyStyle.zoom) !== 1) return;
    // Ignore off-canvas menus hidden by the page.
    if ([rootStyle, bodyStyle].some(style => /^(hidden|clip)$/.test(style.overflowX))) {
      required = clippedLayoutWidth(body, available);
    }
    if (required <= available + 1 || required > 2400) return;

    // A tiny rounding margin avoids a horizontal scrollbar at fractional display scales.
    const scale = Math.max(0.2, Math.floor((available - 2) * 1000 / required) / 1000);
    root.style.zoom = String(scale);
    applied = root.style.zoom;
    // In very narrow panes a native control can retain its minimum font size.
    // Use the measured layout width if it still pushes past the right edge.
    if (root.scrollWidth > root.clientWidth &&
        !root.style.maxWidth && getComputedStyle(root).maxWidth === "none") {
      root.style.maxWidth = required + "px";
      widthLimit = root.style.maxWidth;
    }
  };
  const schedule = () => {
    if (timer) return;
    timer = setTimeout(() => {
      timer = null;
      fit();
    }, 60);
  };
  const start = () => {
    fit();
    const body = document.body;
    if (!body || typeof ResizeObserver !== "function") return;
    // ResizeObserver handles changes to the page shell without scanning the tree.
    const observer = new ResizeObserver(entries => {
      for (const entry of entries) {
        const width = Math.round(entry.contentRect.width);
        if (widths.has(entry.target) && widths.get(entry.target) !== width) schedule();
        widths.set(entry.target, width);
      }
    });
    observer.observe(body);
    for (let i = 0; i < Math.min(body.children.length, 8); i++) {
      observer.observe(body.children[i]);
    }
    if (typeof MutationObserver === "function") {
      // A nested view can overflow a fixed-size container without resizing it.
      // Batch mutations separately so a busy feed never delays a window resize.
      let contentTimer;
      new MutationObserver(() => {
        if (contentTimer || timer) return;
        contentTimer = setTimeout(() => {
          contentTimer = null;
          const root = document.documentElement;
          if (!timer && (applied || root.scrollWidth > root.clientWidth + 1)) fit();
        }, 200);
      }).observe(body, {
        attributeFilter: ["class", "style"], childList: true, subtree: true,
      });
    }
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start, { once: true });
  } else {
    start();
  }
  document.addEventListener("fullscreenchange", schedule);
  window.addEventListener("resize", schedule);
  window.addEventListener("pageshow", schedule);
  window.addEventListener("load", schedule);
  window.addEventListener("popstate", schedule);
  window.addEventListener("hashchange", schedule);
})();
