import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { initMacWindowDrag } from "./drag";
import { segmented } from "./seg";
import { initWinFrame, replayReveal } from "./winframe";
import { initJumpNav } from "./jumpnav";
import {
  IS_MAC,
  SECTION_IDS,
  type BridgeStatusPayload,
  type SettingsPayload,
  type SettingsWakePayload,
  type UpdateCheckResult,
} from "./settings/types";
import {
  applyThemeAttr,
  disarmInlineConfirm,
  handleOutsideInlineConfirmClick,
  setSwitch,
} from "./settings/ui-helpers";
import { initHotkeyRecorder } from "./settings/hotkeys";
import { initExcludedApps } from "./settings/excluded-apps";
import { initAboutUpdater } from "./settings/about-updater";
import { initActionsEditor } from "./settings/actions-editor";
import { initBridgePanel } from "./settings/bridge-panel";

initMacWindowDrag();
initWinFrame({ resizable: true, useDomFocus: true, reveal: true });

const tabSettings = document.getElementById("tab-settings") as HTMLButtonElement;
const tabAbout = document.getElementById("tab-about") as HTMLButtonElement;
const viewSettings = document.getElementById("view-settings")!;
const viewAbout = document.getElementById("view-about")!;
const msg = document.getElementById("msg")!;

const floatingOrbSwitch = document.getElementById("floating-orb") as HTMLButtonElement;
const resetOrbPositionBtn = document.getElementById("reset-orb-position") as HTMLButtonElement;
const startupSwitch = document.getElementById("startup") as HTMLButtonElement;
const focusSwitch = document.getElementById("focus-on-open") as HTMLButtonElement;
const selectionPopupSwitch = document.getElementById("selection-popup") as HTMLButtonElement;
const suspendSwitch = document.getElementById("suspend-bg") as HTMLButtonElement;
const zoomOutBtn = document.getElementById("zoom-out") as HTMLButtonElement;
const zoomInBtn = document.getElementById("zoom-in") as HTMLButtonElement;
const zoomResetBtn = document.getElementById("zoom-reset") as HTMLButtonElement;
const resetAllBtn = document.getElementById("reset-all-settings") as HTMLButtonElement;
const resetAllMsg = document.getElementById("reset-all-msg")!;

const hotkeys = initHotkeyRecorder(msg);
const excludedApps = initExcludedApps();
const aboutUpdater = initAboutUpdater(tabAbout);
const actionsEditor = initActionsEditor();
const bridgePanel = initBridgePanel();

let settingsRevealed = false;
function revealSettingsOnce() {
  settingsRevealed = true;
  replayReveal();
}

function switchTab(tab: "settings" | "about") {
  aboutUpdater.disarmQuitConfirm();
  disarmInlineConfirm();
  const isAbout = tab === "about";
  tabSettings.setAttribute("aria-selected", String(!isAbout));
  tabAbout.setAttribute("aria-selected", String(isAbout));
  viewSettings.hidden = isAbout;
  viewAbout.hidden = !isAbout;
  if (!isAbout) {
    // Re-sync segmented thumbs now that settings tab is visible.
    requestAnimationFrame(() => {
      window.dispatchEvent(new Event("resize"));
    });
  }
}

// First frame: tell the host the static page is in place.
window.setTimeout(() => void invoke("settings_painted").catch(() => {}), 40);
tabSettings.addEventListener("click", () => {
  switchTab("settings");
  void invoke("settings_set_view", { view: "settings" }).catch(() => {});
});
initJumpNav(document.getElementById("jump-nav")!, viewSettings);
tabAbout.addEventListener("click", () => {
  switchTab("about");
  void invoke("settings_set_view", { view: "about" }).catch(() => {});
});

document.getElementById("close")!.addEventListener("click", () => {
  void invoke("win_close");
});
document.getElementById("open-feedback-top")!.addEventListener("click", () => {
  void invoke("show_feedback");
});

document.addEventListener("pointerdown", (e) => {
  const target = e.target as Node | null;
  aboutUpdater.handleOutsideQuitConfirmClick(target);
  handleOutsideInlineConfirmClick(target);
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    aboutUpdater.disarmQuitConfirm();
    disarmInlineConfirm();
  }
});

// ---------------------------------------------------------------- appearance

const theme = segmented(document.getElementById("theme")!, (mode) => {
  applyThemeAttr(mode);
  void invoke("set_theme_mode", { mode });
});

const windowMode = segmented(document.getElementById("window-mode")!, (mode) => {
  void invoke<string>("set_window_mode", { mode });
});

const opacitySeg = segmented(document.getElementById("opacity")!, (val) => {
  void invoke<number>("set_opacity_percent", { percent: Number(val) });
});

const hideModeSeg = segmented(document.getElementById("hide-mode")!, (val) => {
  void invoke("set_hide_to_tray", { hideToTray: val === "tray" });
});

let selectionPopupOps: Promise<void> = Promise.resolve();
let selectionPopupPending = 0;
let confirmedSelectionEnabled = true;
let confirmedSelectionMode = "auto";

function updateSelectionPopup(patch: { enabled?: boolean; mode?: string }) {
  selectionPopupPending += 1;
  selectionPopupOps = selectionPopupOps
    .then(async () => {
      const saved = await invoke<{ enabled: boolean; mode: string }>(
        "set_selection_popup",
        patch,
      );
      confirmedSelectionEnabled = saved.enabled;
      confirmedSelectionMode = saved.mode || "auto";
      if (selectionPopupPending === 1) {
        setSwitch(selectionPopupSwitch, confirmedSelectionEnabled);
        selectionPopupModeSeg.set(confirmedSelectionMode, true);
      }
    })
    .catch((err) => {
      msg.textContent = String(err);
      if (selectionPopupPending === 1) {
        setSwitch(selectionPopupSwitch, confirmedSelectionEnabled);
        selectionPopupModeSeg.set(confirmedSelectionMode, true);
      }
    })
    .finally(() => {
      selectionPopupPending = Math.max(0, selectionPopupPending - 1);
    });
}

const selectionPopupModeSeg = segmented(
  document.getElementById("selection-popup-mode")!,
  (val) => {
    updateSelectionPopup({ mode: val });
  },
);

let currentZoom = 100;
function renderZoom(percent: number) {
  currentZoom = Math.max(70, Math.min(150, percent));
  zoomResetBtn.textContent = `${currentZoom}%`;
  zoomOutBtn.disabled = currentZoom <= 70;
  zoomInBtn.disabled = currentZoom >= 150;
}

async function applyZoom(next: number) {
  const saved = await invoke<number>("set_zoom_percent", { percent: next });
  renderZoom(saved);
}

zoomOutBtn.addEventListener("click", () => void applyZoom(currentZoom - 10));
zoomInBtn.addEventListener("click", () => void applyZoom(currentZoom + 10));
zoomResetBtn.addEventListener("click", () => void applyZoom(100));

void listen<string>("theme-changed", (ev) => applyThemeAttr(ev.payload));
void listen<string>("window-mode-changed", (ev) => windowMode.set(ev.payload, true));

function focusSection(sec: string, smooth = settingsRevealed) {
  if (sec === "about") {
    switchTab("about");
    return;
  }
  switchTab("settings");
  if (sec === "settings") {
    if (!smooth) viewSettings.scrollTop = 0;
    return;
  }
  const targetId = SECTION_IDS[sec];
  if (targetId) {
    document
      .getElementById(targetId)
      ?.scrollIntoView({ behavior: smooth ? "smooth" : "instant", block: "start" });
  }
}
void listen<string>("settings-focus-section", (ev) => focusSection(ev.payload, settingsRevealed));

// ---------------------------------------------------------------- switches

floatingOrbSwitch.addEventListener("click", async () => {
  const next = floatingOrbSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(floatingOrbSwitch, next);
  await invoke("set_floating_orb", { enabled: next });
});

void listen<boolean>("floating-orb-changed", (ev) => {
  setSwitch(floatingOrbSwitch, Boolean(ev.payload));
});

let resetOrbLabelTimer: number | undefined;
resetOrbPositionBtn.addEventListener("click", async () => {
  resetOrbPositionBtn.disabled = true;
  try {
    await invoke("reset_floating_orb_position");
    resetOrbPositionBtn.textContent = "已重置";
    window.clearTimeout(resetOrbLabelTimer);
    resetOrbLabelTimer = window.setTimeout(() => {
      resetOrbPositionBtn.textContent = "重置";
    }, 1200);
  } finally {
    resetOrbPositionBtn.disabled = false;
  }
});

startupSwitch.addEventListener("click", async () => {
  const next = startupSwitch.getAttribute("aria-checked") !== "true";
  try {
    await invoke("set_launch_at_startup", { enabled: next });
    setSwitch(startupSwitch, next);
    msg.textContent = "";
  } catch (err) {
    msg.textContent = String(err);
  }
});

focusSwitch.addEventListener("click", async () => {
  const next = focusSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(focusSwitch, next);
  await invoke("set_focus_on_open", { enabled: next });
});

selectionPopupSwitch.addEventListener("click", () => {
  const next = selectionPopupSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(selectionPopupSwitch, next);
  updateSelectionPopup({ enabled: next });
});

suspendSwitch.addEventListener("click", async () => {
  const next = suspendSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(suspendSwitch, next);
  await invoke("set_suspend_in_background", { enabled: next });
});

void listen<{ enabled: boolean; mode: string }>("selection-popup-changed", (ev) => {
  confirmedSelectionEnabled = ev.payload.enabled;
  confirmedSelectionMode = ev.payload.mode || "auto";
  if (selectionPopupPending > 0) return;
  setSwitch(selectionPopupSwitch, confirmedSelectionEnabled);
  selectionPopupModeSeg.set(confirmedSelectionMode, true);
});

// Make every switch row full-row clickable (matching collapsible rows below).
document.querySelectorAll<HTMLButtonElement>(".row > button.switch").forEach((sw) => {
  const row = sw.closest<HTMLElement>(".row");
  if (!row) return;
  row.classList.add("row-switch");
  row.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement | null;
    if (!target || target === sw || sw.contains(target)) return;
    if (target.closest("button, a, input, select, textarea, nav")) return;
    sw.click();
  });
});

// ------------------------------------------------------------ hydration & boot

function hydrateSettings(s: SettingsPayload) {
  applyThemeAttr(s.theme);
  hotkeys.hydrateHotkeys(s.hotkey, s.capture_hotkey);
  theme.set(s.theme);
  renderZoom(s.zoom_percent ?? 100);
  windowMode.set(s.window_mode || "custom");
  opacitySeg.set(String(s.opacity_percent || 100));
  hideModeSeg.set(s.hide_to_tray === false ? "taskbar" : "tray");
  setSwitch(floatingOrbSwitch, s.floating_orb_enabled !== false);
  setSwitch(startupSwitch, s.launch_at_startup);
  setSwitch(focusSwitch, s.focus_on_open);
  const validEnabled = s.selection_popup_enabled !== false;
  const validMode = ["auto", "alt", "ctrl"].includes(s.selection_popup_mode)
    ? s.selection_popup_mode
    : "auto";
  confirmedSelectionEnabled = validEnabled;
  confirmedSelectionMode = validMode;
  setSwitch(selectionPopupSwitch, validEnabled);
  selectionPopupModeSeg.set(validMode);
  excludedApps.hydrateExcludedApps(s.selection_excluded_apps ?? []);
  setSwitch(suspendSwitch, s.suspend_in_background !== false);
  aboutUpdater.setAutoCheckEnabled(s.auto_check_updates !== false);
  actionsEditor.hydrateActions(s.actions ?? [], s.default_action || "translate", s.actions_error);
  const errors = [s.hotkey_error, s.capture_hotkey_error].filter(Boolean);
  msg.textContent = errors.join("；");
}

let resetConfirmTimer: number | null = null;
let resetConfirmArmed = false;

function disarmResetConfirm() {
  if (resetConfirmTimer !== null) {
    clearTimeout(resetConfirmTimer);
    resetConfirmTimer = null;
  }
  resetConfirmArmed = false;
  resetAllBtn.textContent = "还原";
  resetAllBtn.classList.remove("danger-confirm");
}

resetAllBtn.addEventListener("click", async () => {
  if (!resetConfirmArmed) {
    resetConfirmArmed = true;
    resetAllBtn.textContent = "确认还原？";
    resetAllBtn.classList.add("danger-confirm");
    resetAllMsg.textContent = "再次点击将还原所有设置（不影响 DeepSeek / 豆包等网页登录态）";
    resetConfirmTimer = window.setTimeout(() => {
      disarmResetConfirm();
      resetAllMsg.textContent = "";
    }, 4000);
    return;
  }
  disarmResetConfirm();
  resetAllBtn.disabled = true;
  try {
    await selectionPopupOps;
    const fresh = await invoke<SettingsPayload>("reset_all_settings");
    hydrateSettings(fresh);
    excludedApps.collapseRunningAppsPicker();
    resetAllMsg.textContent = "已还原为初始设置，网页登录态均已保留";
    setTimeout(() => {
      if (resetAllMsg.textContent?.startsWith("已还原")) {
        resetAllMsg.textContent = "";
      }
    }, 3000);
  } catch (err) {
    resetAllMsg.textContent = String(err);
  } finally {
    resetAllBtn.disabled = false;
  }
});

void listen("settings-hidden", () => {
  hotkeys.cancelIfRecording("window-hide");
  aboutUpdater.disarmQuitConfirm();
  disarmInlineConfirm();
  disarmResetConfirm();
  excludedApps.collapseRunningAppsPicker();
});

void listen<SettingsWakePayload>("settings-wake", (ev) => {
  const p = ev.payload;
  hydrateSettings(p.settings);
  bridgePanel.renderBridge(p.bridge);
  aboutUpdater.renderUpdateInfo(p.cached_update ?? null, false);
  const target = p.focus_section || "settings";
  focusSection(target, false);
  if (p.need_ack) {
    requestAnimationFrame(() => {
      void invoke("settings_ready").catch(() => {});
    });
  }
});

(async () => {
  if (IS_MAC) {
    const trayBtn = document.querySelector('#hide-mode button[data-id="tray"]');
    const taskbarBtn = document.querySelector('#hide-mode button[data-id="taskbar"]');
    const startupSub = startupSwitch.closest(".row")?.querySelector(".lab span");
    const altModeBtn = document.querySelector('#selection-popup-mode button[data-id="alt"]');
    const ctrlModeBtn = document.querySelector('#selection-popup-mode button[data-id="ctrl"]');
    if (trayBtn) trayBtn.textContent = "菜单栏";
    if (taskbarBtn) taskbarBtn.textContent = "程序坞";
    if (startupSub) startupSub.textContent = "登录后驻留菜单栏";
    if (altModeBtn) altModeBtn.textContent = "按住 ⌥";
    if (ctrlModeBtn) ctrlModeBtn.textContent = "按住 ⌃";
  }

  const boot = (
    window as unknown as {
      __POCKETAI_BOOT__?: {
        version?: string;
        settings?: SettingsPayload;
        bridge?: BridgeStatusPayload;
        cached_update?: UpdateCheckResult | null;
      };
    }
  ).__POCKETAI_BOOT__;

  if (boot?.settings && boot?.bridge) {
    // Zero-IPC synchronous hydration before first paint!
    hydrateSettings(boot.settings);
    bridgePanel.renderBridge(boot.bridge);
    aboutUpdater.renderUpdateInfo(boot.cached_update ?? null, false);
    if (boot.version) {
      aboutUpdater.setAboutVersion(boot.version);
    }
  } else {
    const [s, b, upd] = await Promise.all([
      invoke<SettingsPayload>("get_settings"),
      invoke<BridgeStatusPayload>("get_bridge_status"),
      invoke<UpdateCheckResult | null>("get_cached_update"),
    ]);
    hydrateSettings(s);
    bridgePanel.renderBridge(b);
    aboutUpdater.renderUpdateInfo(upd, false);
    aboutUpdater.setAboutVersion(await getVersion());
  }

  const initialHash = location.hash.replace(/^#/, "");
  if (initialHash === "about" || initialHash in SECTION_IDS) {
    focusSection(initialHash, false);
  }
  revealSettingsOnce();

  // Give WebView2 one compositor frame to commit the synchronously hydrated layout, then notify host.
  await new Promise<void>((r) => setTimeout(r, 12));
  try {
    await invoke<boolean>("settings_ready");
  } catch {
    /* host falls back to revealing the window on its own */
  }
})();
