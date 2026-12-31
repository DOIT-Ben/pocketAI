import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type OrbInitPayload = {
  side: string;
  theme: string;
  main_open: boolean;
  selection_popup_enabled: boolean;
};

type OrbState = "docked" | "expanded" | "menu";

const stage = document.getElementById("orb-stage")!;
const handle = document.getElementById("orb-handle") as HTMLButtonElement;
const menu = document.getElementById("orb-menu")!;
const mToggle = document.getElementById("m-toggle") as HTMLButtonElement;
const mQuickbar = document.getElementById("m-quickbar") as HTMLButtonElement;
const mSettings = document.getElementById("m-settings") as HTMLButtonElement;
const mHide = document.getElementById("m-hide") as HTMLButtonElement;

let state: OrbState = "docked";
let side: "left" | "right" = "right";
let mainOpen = false;
let selectionPopupEnabled = true;
let dragging = false;
let dockTimer: number | null = null;
let shrinkTimer: number | null = null;

function applyThemeAttr(mode: string) {
  if (mode === "light" || mode === "dark") {
    document.documentElement.dataset.theme = mode;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

function clearTimers() {
  if (dockTimer !== null) {
    clearTimeout(dockTimer);
    dockTimer = null;
  }
  if (shrinkTimer !== null) {
    clearTimeout(shrinkTimer);
    shrinkTimer = null;
  }
}

function syncMenuLabels() {
  mToggle.textContent = mainOpen ? "收起 pocketAI" : "显示 pocketAI";
  mQuickbar.textContent = selectionPopupEnabled ? "关闭划词悬浮窗" : "开启划词悬浮窗";
}

function applyVisualState(next: OrbState) {
  state = next;
  stage.dataset.state = next;
  stage.dataset.side = side;
  stage.dataset.mainOpen = String(mainOpen);
  stage.dataset.dragging = String(dragging);
  menu.hidden = next !== "menu";
}

function expandOrb() {
  clearTimers();
  if (state === "menu") return;
  const needResize = state !== "expanded";
  applyVisualState("expanded");
  if (needResize) {
    void invoke("orb_set_mode", { mode: "expanded" });
  }
}

function scheduleDock(delayMs = 1350) {
  clearTimers();
  if (dragging || state === "menu") return;
  dockTimer = window.setTimeout(() => {
    dockTimer = null;
    if (dragging || state === "menu") return;
    applyVisualState("docked");
    shrinkTimer = window.setTimeout(() => {
      shrinkTimer = null;
      if (state === "docked" && !dragging) {
        void invoke("orb_set_mode", { mode: "docked" });
      }
    }, 170);
  }, delayMs);
}

function openMenu() {
  clearTimers();
  syncMenuLabels();
  applyVisualState("menu");
  void invoke("orb_set_mode", { mode: "menu" });
}

function closeMenu(dockSoon = true) {
  if (state !== "menu") return;
  applyVisualState("expanded");
  void invoke("orb_set_mode", { mode: "expanded" });
  if (dockSoon) {
    scheduleDock(1200);
  }
}

// --------------------------------------------------------- Hover expand / dock

stage.addEventListener("mouseenter", () => {
  if (state === "docked") {
    expandOrb();
  } else {
    clearTimers();
  }
});

stage.addEventListener("mouseleave", () => {
  if (!dragging && state === "expanded") {
    scheduleDock(1350);
  }
});

// ------------------------------------------------- Left-click toggle vs Drag

let mouseHeld = false;
let moved = false;
let suppressNextClick = false;
let startX = 0;
let startY = 0;

handle.addEventListener("mousedown", (ev) => {
  if (ev.button !== 0) return;
  if (state === "menu") {
    closeMenu(false);
    suppressNextClick = true;
    return;
  }
  clearTimers();
  if (state === "docked") {
    expandOrb();
  }
  mouseHeld = true;
  moved = false;
  suppressNextClick = false;
  startX = ev.screenX;
  startY = ev.screenY;
});

window.addEventListener("mousemove", (ev) => {
  if (!mouseHeld) return;
  if ((ev.buttons & 1) === 0) {
    mouseHeld = false;
    return;
  }
  const dist = Math.hypot(ev.screenX - startX, ev.screenY - startY);
  if (dist > 5) {
    moved = true;
    mouseHeld = false;
    suppressNextClick = true;
    dragging = true;
    clearTimers();
    applyVisualState("expanded");
    void invoke("orb_start_drag");
  }
});

window.addEventListener("mouseup", () => {
  mouseHeld = false;
});

handle.addEventListener("click", () => {
  mouseHeld = false;
  if (suppressNextClick || moved || dragging) {
    suppressNextClick = false;
    moved = false;
    return;
  }
  void invoke("orb_toggle_main");
});

// --------------------------------------------------------- Right-click menu

handle.addEventListener("contextmenu", (ev) => {
  ev.preventDefault();
  if (dragging) return;
  if (state === "menu") {
    closeMenu(false);
  } else {
    openMenu();
  }
});

menu.addEventListener("contextmenu", (ev) => {
  ev.preventDefault();
});

mToggle.addEventListener("click", () => {
  closeMenu(true);
  void invoke("orb_toggle_main");
});

mQuickbar.addEventListener("click", async () => {
  closeMenu(true);
  selectionPopupEnabled = await invoke<boolean>("orb_toggle_selection_popup");
  syncMenuLabels();
});

mSettings.addEventListener("click", () => {
  closeMenu(true);
  void invoke("orb_open_settings");
});

mHide.addEventListener("click", () => {
  clearTimers();
  applyVisualState("docked");
  void invoke("set_floating_orb", { enabled: false });
});

window.addEventListener("blur", () => {
  if (state === "menu") {
    closeMenu(true);
  }
});

window.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape" && state === "menu") {
    ev.preventDefault();
    closeMenu(true);
  }
});

// ----------------------------------------------------------------- Tauri IPC

void listen<boolean>("orb-main-state", (ev) => {
  mainOpen = Boolean(ev.payload);
  stage.dataset.mainOpen = String(mainOpen);
  syncMenuLabels();
});

void listen<string>("theme-changed", (ev) => {
  applyThemeAttr(ev.payload);
});

void listen<boolean>("selection-popup-changed", (ev) => {
  selectionPopupEnabled = Boolean(ev.payload);
  syncMenuLabels();
});

void listen<{ side?: string }>("orb-drag-ended", (ev) => {
  if (ev.payload?.side === "left" || ev.payload?.side === "right") {
    side = ev.payload.side;
  }
  dragging = false;
  applyVisualState("expanded");
  scheduleDock(1500);
});

void listen<{ side?: string } | null>("orb-reset", (ev) => {
  if (ev.payload?.side === "left" || ev.payload?.side === "right") {
    side = ev.payload.side;
  }
  clearTimers();
  mouseHeld = false;
  moved = false;
  suppressNextClick = false;
  dragging = false;
  applyVisualState("docked");
});

(async () => {
  const init = await invoke<OrbInitPayload>("orb_ready");
  side = init.side === "left" ? "left" : "right";
  mainOpen = Boolean(init.main_open);
  selectionPopupEnabled = init.selection_popup_enabled !== false;
  applyThemeAttr(init.theme || "system");
  syncMenuLabels();
  applyVisualState("docked");
})();
