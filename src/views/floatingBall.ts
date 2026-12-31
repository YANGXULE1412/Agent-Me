import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { renderAppLogoSvg } from "../constants/ui";
import {
  ensureLocaleLoaded,
  getLanguage,
  LANGUAGE_STORAGE_KEY,
  setLanguage,
  tHtml,
  type AppLanguage,
} from "../i18n";

export function renderFloatingBallHtml(menuOpen: boolean): string {
  return `
    <div class="floating-ball-root ${menuOpen ? "menu-open" : ""}">
      <button
        id="floating-ball-orb"
        class="floating-ball-orb"
        type="button"
        title="${tHtml("点击打开全局快问，右键更多操作，按住可拖动")}"
        aria-label="${tHtml("全局快问悬浮球")}"
      >
        ${renderAppLogoSvg("floating-ball-logo")}
      </button>
      ${
        menuOpen
          ? `
        <div class="floating-ball-menu" role="menu">
          <button class="floating-ball-menu-item" data-fb-action="quick-ask" type="button">${tHtml("全局快问")}</button>
          <button class="floating-ball-menu-item" data-fb-action="clip-ask" type="button">${tHtml("剪贴板快问")}</button>
          <button class="floating-ball-menu-item" data-fb-action="open-main" type="button">${tHtml("显示主窗口")}</button>
          <button class="floating-ball-menu-item danger" data-fb-action="hide" type="button">${tHtml("隐藏悬浮球")}</button>
        </div>
      `
          : ""
      }
    </div>
  `;
}

export async function mountFloatingBallHost(root: HTMLElement): Promise<void> {
  await ensureLocaleLoaded(getLanguage());
  document.documentElement.classList.add("floating-ball-mode");
  document.body.classList.add("floating-ball-mode");

  let menuOpen = false;

  const paint = () => {
    root.innerHTML = renderFloatingBallHtml(menuOpen);
    const orb = root.querySelector<HTMLButtonElement>("#floating-ball-orb");
    if (orb) {
      let downX = 0;
      let downY = 0;
      let dragged = false;
      orb.addEventListener("pointerdown", (ev) => {
        if (ev.button !== 0) return;
        downX = ev.screenX;
        downY = ev.screenY;
        dragged = false;
        const onMove = (mv: PointerEvent) => {
          if (Math.hypot(mv.screenX - downX, mv.screenY - downY) >= 5) {
            dragged = true;
            window.removeEventListener("pointermove", onMove);
            try {
              void getCurrentWindow().startDragging();
            } catch {
            }
          }
        };
        const onUp = () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onUp);
        };
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp, { once: true });
      });

      orb.addEventListener("click", () => {
        if (dragged) return;
        menuOpen = false;
        paint();
        void invoke("open_quick_ask_window", {
          initialPrompt: null,
          autoReadClipboard: false,
        }).catch(() => {});
      });

      orb.addEventListener("contextmenu", (ev) => {
        ev.preventDefault();
        menuOpen = !menuOpen;
        paint();
      });
    }

    root.querySelectorAll<HTMLButtonElement>("[data-fb-action]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const act = btn.dataset.fbAction;
        menuOpen = false;
        paint();
        if (act === "quick-ask") {
          void invoke("open_quick_ask_window", {
            initialPrompt: null,
            autoReadClipboard: false,
          }).catch(() => {});
        } else if (act === "clip-ask") {
          void invoke("open_quick_ask_window", {
            initialPrompt: null,
            autoReadClipboard: true,
          }).catch(() => {});
        } else if (act === "open-main") {
          void invoke("window_control", { action: "show" }).catch(() => {});
        } else if (act === "hide") {
          void invoke("set_floating_ball_enabled", { enabled: false }).catch(() => {
            try {
              void getCurrentWindow().hide();
            } catch {
            }
          });
        }
      });
    });
  };

  window.addEventListener("storage", (ev) => {
    if (ev.key !== LANGUAGE_STORAGE_KEY) return;
    const next: AppLanguage = ev.newValue === "en" ? "en" : "zh-CN";
    if (next === getLanguage()) return;
    void ensureLocaleLoaded(next)
      .then(() => {
        setLanguage(next);
        paint();
      })
      .catch(() => {});
  });

  window.addEventListener("blur", () => {
    if (menuOpen) {
      menuOpen = false;
      paint();
    }
  });

  paint();
}
