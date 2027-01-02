import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type OrbInitPayload = {
  side: string;
  docked: boolean;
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
let docked = true;
let mainOpen = false;
let selectionPopupEnabled = true;
let dragging = false;
let dockTimer: number | null = null;
let shrinkTimer: number | null = null;
let activePointerId: number | null = null;
let grabRx = 0.5;
let grabRy = 0.5;
let dragEndedAt = 0;

function releaseActivePointer() {
  if (activePointerId === null) return;
  try {
    handle.releasePointerCapture(activePointerId);
  } catch {
    // Ignore if capture was already released.
  }
  activePointerId = null;
}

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

// Synchronously hydrate side/docked/theme/mainOpen before first paint.
const boot = (
  window as unknown as { __POCKETAI_BOOT__?: Partial<OrbInitPayload> }
).__POCKETAI_BOOT__;
if (boot) {
  if (boot.side === "left" || boot.side === "right") side = boot.side;
  if (typeof boot.docked === "boolean") docked = boot.docked;
  if (typeof boot.main_open === "boolean") mainOpen = boot.main_open;
  if (typeof boot.selection_popup_enabled === "boolean") {
    selectionPopupEnabled = boot.selection_popup_enabled;
  }
  if (boot.theme) applyThemeAttr(boot.theme);
  syncMenuLabels();
  applyVisualState(docked ? "docked" : "expanded");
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
  if (!docked || dragging || mouseHeld || state === "menu") return;
  dockTimer = window.setTimeout(() => {
    dockTimer = null;
    if (!docked || dragging || mouseHeld || state === "menu") return;
    applyVisualState("docked");
    shrinkTimer = window.setTimeout(() => {
      shrinkTimer = null;
      if (docked && state === "docked" && !dragging && !mouseHeld) {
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
  if (dockSoon && docked) {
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
  if (docked && !dragging && !mouseHeld && state === "expanded") {
    scheduleDock(1350);
  }
});

// ------------------------------------------------- Left-click toggle vs Drag

let mouseHeld = false;
let moved = false;
let suppressNextClick = false;
let startX = 0;
let startY = 0;

handle.addEventListener("pointerdown", (ev) => {
  if (ev.button !== 0) return;
  if (state === "menu") {
    closeMenu(false);
    suppressNextClick = true;
    return;
  }
  ev.preventDefault();
  clearTimers();
  if (state === "expanded" && window.innerWidth >= 48 && window.innerHeight >= 48) {
    grabRx = Math.min(0.78, Math.max(0.22, ev.clientX / window.innerWidth));
    grabRy = Math.min(0.78, Math.max(0.22, ev.clientY / window.innerHeight));
  } else {
    grabRx = 0.5;
    grabRy = 0.5;
  }
  try {
    handle.setPointerCapture(ev.pointerId);
    activePointerId = ev.pointerId;
  } catch {
    activePointerId = null;
  }
  mouseHeld = true;
  moved = false;
  suppressNextClick = false;
  startX = ev.screenX;
  startY = ev.screenY;
});

handle.addEventListener("pointermove", (ev) => {
  if (!mouseHeld) return;
  if ((ev.buttons & 1) === 0) {
    mouseHeld = false;
    releaseActivePointer();
    return;
  }
  const dist = Math.hypot(ev.screenX - startX, ev.screenY - startY);
  if (dist > 4) {
    moved = true;
    mouseHeld = false;
    suppressNextClick = true;
    dragging = true;
    clearTimers();
    applyVisualState("expanded");
    void invoke("orb_start_drag", { grabRx, grabRy });
  }
});

handle.addEventListener("pointerup", () => {
  mouseHeld = false;
  releaseActivePointer();
});

handle.addEventListener("pointercancel", () => {
  mouseHeld = false;
  releaseActivePointer();
});

handle.addEventListener("click", () => {
  mouseHeld = false;
  releaseActivePointer();
  if (suppressNextClick || moved || dragging || performance.now() - dragEndedAt < 250) {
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

void listen<{ side?: string; docked?: boolean }>("orb-drag-ended", (ev) => {
  if (ev.payload?.side === "left" || ev.payload?.side === "right") {
    side = ev.payload.side;
  }
  if (typeof ev.payload?.docked === "boolean") {
    docked = ev.payload.docked;
  }
  dragging = false;
  mouseHeld = false;
  moved = false;
  suppressNextClick = false;
  dragEndedAt = performance.now();
  releaseActivePointer();
  applyVisualState("expanded");
  if (docked) {
    scheduleDock(1500);
  } else {
    clearTimers();
  }
});

void listen<{ side?: string; docked?: boolean } | null>("orb-reset", (ev) => {
  if (ev.payload?.side === "left" || ev.payload?.side === "right") {
    side = ev.payload.side;
  }
  if (typeof ev.payload?.docked === "boolean") {
    docked = ev.payload.docked;
  }
  clearTimers();
  mouseHeld = false;
  moved = false;
  suppressNextClick = false;
  dragging = false;
  dragEndedAt = 0;
  releaseActivePointer();
  applyVisualState(docked ? "docked" : "expanded");
});

(async () => {
  const init = await invoke<OrbInitPayload>("orb_ready");
  side = init.side === "left" ? "left" : "right";
  docked = init.docked !== false;
  mainOpen = Boolean(init.main_open);
  selectionPopupEnabled = init.selection_popup_enabled !== false;
  applyThemeAttr(init.theme || "system");
  syncMenuLabels();
  applyVisualState(docked ? "docked" : "expanded");
})();
