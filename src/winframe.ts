import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const IS_WINDOWS = /Win/i.test(navigator.platform || navigator.userAgent);

const RESIZE_DIRS = ["n", "s", "e", "w", "nw", "ne", "sw", "se"] as const;

export type WinFrameOptions = {
  resizable?: boolean;
  useDomFocus?: boolean;
  /** Soft pop-in of the window shell on creation and whenever the window becomes visible again. */
  reveal?: boolean;
};

function initReveal(): void {
  const root = document.documentElement;
  let played = false;
  let cleanupTimer: number | null = null;
  root.classList.add("reveal-armed");

  play = () => {
    if (played) return;
    played = true;
    root.classList.remove("reveal-armed");
    root.classList.add("reveal");

    const finish = () => {
      if (cleanupTimer !== null) {
        window.clearTimeout(cleanupTimer);
        cleanupTimer = null;
      }
      root.classList.remove("reveal");
    };

    const shell = document.querySelector(".shell");
    if (shell) {
      const onEnd = (ev: Event) => {
        if (ev.target === shell) {
          shell.removeEventListener("animationend", onEnd);
          finish();
        }
      };
      shell.addEventListener("animationend", onEnd);
    }
    cleanupTimer = window.setTimeout(finish, 220);
  };
}

let play: () => void = () => {};

/** Re-run the soft pop-in, e.g. right after a hidden window was revealed. */
export function replayReveal(): void {
  play();
}

/**
 * Enables the smooth 16px CSS rounded window shell, soft drop shadow,
 * maximize/focus visual state, and native 8-direction resize strips on Windows.
 * Completely no-ops on macOS/Linux so native OS chrome remains untouched.
 */
export function initWinFrame(opts: WinFrameOptions = {}): void {
  if (opts.reveal) initReveal();
  if (!IS_WINDOWS) return;

  const root = document.documentElement;
  root.dataset.winFrame = "true";

  const applyMaximized = (max: boolean) => {
    if (max) {
      root.dataset.maximized = "true";
    } else {
      delete root.dataset.maximized;
    }
  };

  const applyFocused = (focused: boolean) => {
    if (focused) {
      delete root.dataset.unfocused;
    } else {
      root.dataset.unfocused = "true";
    }
  };

  void invoke<boolean>("win_is_maximized")
    .then(applyMaximized)
    .catch(() => {});
  void listen<boolean>("window-maximized", (ev) => applyMaximized(Boolean(ev.payload)));
  void listen<boolean>("window-focused", (ev) => applyFocused(Boolean(ev.payload)));

  if (opts.useDomFocus) {
    window.addEventListener("focus", () => applyFocused(true));
    window.addEventListener("blur", () => applyFocused(false));
  }

  if (opts.resizable !== false) {
    const mountHandles = () => {
      if (!document.body || document.querySelector(".win-resize")) return;
      for (const dir of RESIZE_DIRS) {
        const el = document.createElement("div");
        el.className = "win-resize";
        el.dataset.dir = dir;
        el.setAttribute("aria-hidden", "true");
        el.addEventListener("mousedown", (e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          e.stopPropagation();
          void invoke("win_start_resize_dragging", { direction: dir });
        });
        document.body.appendChild(el);
      }
    };
    if (document.body) {
      mountHandles();
    } else {
      document.addEventListener("DOMContentLoaded", mountHandles, { once: true });
    }
  }
}
