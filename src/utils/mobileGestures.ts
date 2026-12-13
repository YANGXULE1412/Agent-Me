export interface MobileTouchGestureHooks {
  isEnabled: () => boolean;
  canSwipeBack: () => boolean;
  onSwipeBack: () => void;
  onSwipeTab: (direction: "prev" | "next") => void;
}

let mobileTouchGesturesBound = false;

export function initMobileTouchGestures(hooks: MobileTouchGestureHooks): void {
  if (mobileTouchGesturesBound) return;
  mobileTouchGesturesBound = true;

  let startX = 0;
  let startY = 0;
  let startTime = 0;
  let tracking = false;

  document.addEventListener(
    "touchstart",
    (ev) => {
      if (!hooks.isEnabled() || ev.touches.length !== 1) {
        tracking = false;
        return;
      }
      const target = ev.target as HTMLElement | null;
      if (
        target &&
        target.closest(
          "input, textarea, select, [contenteditable], .wx-chat-filter-bar, .wx-mob-hdr-ops, .group-workflow-bar, .group-target-chips, .bb-bookmarks-bar, .bb-tab-bar-tabs, .dash-table-wrap, pre, code"
        )
      ) {
        tracking = false;
        return;
      }
      const touch = ev.touches[0];
      startX = touch.clientX;
      startY = touch.clientY;
      startTime = Date.now();
      tracking = true;
    },
    { passive: true }
  );

  document.addEventListener(
    "touchend",
    (ev) => {
      if (!tracking || !hooks.isEnabled() || ev.changedTouches.length !== 1) {
        tracking = false;
        return;
      }
      tracking = false;
      const elapsed = Date.now() - startTime;
      if (elapsed > 550) return;

      const touch = ev.changedTouches[0];
      const dx = touch.clientX - startX;
      const dy = touch.clientY - startY;

      if (Math.abs(dy) > 42 || Math.abs(dx) < Math.abs(dy) * 1.45) {
        return;
      }

      if (startX <= 30 && dx >= 68 && hooks.canSwipeBack()) {
        hooks.onSwipeBack();
        return;
      }

      if (!hooks.canSwipeBack() && Math.abs(dx) >= 76) {
        hooks.onSwipeTab(dx < 0 ? "next" : "prev");
      }
    },
    { passive: true }
  );
}
