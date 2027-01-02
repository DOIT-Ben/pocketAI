import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { initMacWindowDrag } from "./drag";
import { segmented } from "./seg";
import { initWinFrame, replayReveal } from "./winframe";
import { initJumpNav } from "./jumpnav";

initMacWindowDrag();
initWinFrame({ resizable: true, useDomFocus: true, reveal: true });

type ActionDef = {
  id: string;
  name: string;
  instruction: string;
  builtin: boolean;
  overridden: boolean;
};

type SettingsPayload = {
  theme: string;
  hotkey: string;
  capture_hotkey: string;
  default_action: string;
  focus_on_open: boolean;
  launch_at_startup: boolean;
  zoom_percent: number;
  window_mode: string;
  opacity_percent: number;
  hide_to_tray: boolean;
  suspend_in_background: boolean;
  floating_orb_enabled: boolean;
  selection_popup_enabled: boolean;
  selection_popup_mode: string;
  selection_excluded_apps: string[];
  auto_check_updates: boolean;
  hotkey_error?: string | null;
  capture_hotkey_error?: string | null;
  actions: ActionDef[];
  actions_error?: string | null;
};

type UpdateCheckResult = {
  current_version: string;
  latest_version: string;
  has_update: boolean;
  release_url: string;
  release_notes: string;
  published_at: string;
  asset_name?: string | null;
  asset_url?: string | null;
  asset_size: number;
};

type UpdateDownloadProgress = {
  downloaded: number;
  total: number;
  percent: number;
};

type BridgeStatusPayload = {
  enabled: boolean;
  running: boolean;
  port: number;
  url: string;
  token: string;
  allow_silent_complete: boolean;
  ollama_url: string;
  ollama_model: string;
};

type RunningAppEntry = {
  process_name: string;
  display_name: string;
};

type HotkeySlot = "toggle" | "capture";

const DEFAULT_HINT = "";
const RECORDING_HINT = "";
const GITHUB_REPO_URL = "https://github.com/DOIT-Ben/pocketAI";
const GITHUB_RELEASES_URL = `${GITHUB_REPO_URL}/releases`;
const GITHUB_ISSUES_URL = `${GITHUB_REPO_URL}/issues`;
const GITHUB_DISCUSSIONS_URL = `${GITHUB_REPO_URL}/discussions`;
const GITHUB_README_URL = `${GITHUB_REPO_URL}#readme`;
const GITHUB_LICENSE_URL = `${GITHUB_REPO_URL}/blob/main/LICENSE`;
const IS_MAC = /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
const NEED_MOD_MSG = IS_MAC
  ? "请至少带一个 ⌘ / ⌥ / ⌃ / ⇧ 修饰键"
  : "请至少带一个 Ctrl / Alt / Shift 修饰键";

function formatKeyLabel(key: string): string {
  if (!IS_MAC) return key;
  switch (key) {
    case "Super":
    case "Cmd":
    case "Command":
      return "⌘";
    case "Alt":
    case "Option":
      return "⌥";
    case "Ctrl":
    case "Control":
      return "⌃";
    case "Shift":
      return "⇧";
    default:
      return key;
  }
}

function applyThemeAttr(mode: string) {
  if (mode === "light" || mode === "dark") {
    document.documentElement.dataset.theme = mode;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

const tabSettings = document.getElementById("tab-settings") as HTMLButtonElement;
const tabAbout = document.getElementById("tab-about") as HTMLButtonElement;
const viewSettings = document.getElementById("view-settings")!;
const viewAbout = document.getElementById("view-about")!;

const msg = document.getElementById("msg")!;
const hint = document.getElementById("hotkey-hint")!;
const actionsMsg = document.getElementById("actions-msg")!;
const hotkeyBtn = document.getElementById("hotkey") as HTMLButtonElement;
const captureBtn = document.getElementById("capture-hotkey") as HTMLButtonElement;
const resetHotkeysBtn = document.getElementById("reset-hotkeys") as HTMLButtonElement;
const floatingOrbSwitch = document.getElementById("floating-orb") as HTMLButtonElement;
const resetOrbPositionBtn = document.getElementById("reset-orb-position") as HTMLButtonElement;
const startupSwitch = document.getElementById("startup") as HTMLButtonElement;
const focusSwitch = document.getElementById("focus-on-open") as HTMLButtonElement;
const selectionPopupSwitch = document.getElementById("selection-popup") as HTMLButtonElement;
const excludedAppsToggle = document.getElementById("excluded-apps-toggle") as HTMLButtonElement;
const excludedAppsCount = document.getElementById("excluded-apps-count")!;
const excludedAppsPanel = document.getElementById("excluded-apps-panel")!;
const excludedAppsList = document.getElementById("excluded-apps-list")!;
const excludedAppInput = document.getElementById("excluded-app-input") as HTMLInputElement;
const addExcludedAppBtn = document.getElementById("add-excluded-app") as HTMLButtonElement;
const pickRunningAppBtn = document.getElementById("pick-running-app") as HTMLButtonElement;
const runningAppsPicker = document.getElementById("running-apps-picker")!;
const resetExcludedAppsBtn = document.getElementById("reset-excluded-apps") as HTMLButtonElement;
const suspendSwitch = document.getElementById("suspend-bg") as HTMLButtonElement;
const zoomOutBtn = document.getElementById("zoom-out") as HTMLButtonElement;
const zoomInBtn = document.getElementById("zoom-in") as HTMLButtonElement;
const zoomResetBtn = document.getElementById("zoom-reset") as HTMLButtonElement;
const actionPresetsBar = document.getElementById("action-presets")!;
const actionsCard = document.getElementById("actions-card")!;
const resetAllBtn = document.getElementById("reset-all-settings") as HTMLButtonElement;
const resetAllMsg = document.getElementById("reset-all-msg")!;
const bridgeEnabledSwitch = document.getElementById("bridge-enabled") as HTMLButtonElement;
const bridgeSilentSwitch = document.getElementById("bridge-silent") as HTMLButtonElement;
const bridgeEndpointEl = document.getElementById("bridge-endpoint")!;
const bridgeTokenMaskEl = document.getElementById("bridge-token-mask")!;
const bridgeCopyBtn = document.getElementById("bridge-copy") as HTMLButtonElement;
const bridgeResetBtn = document.getElementById("bridge-reset-token") as HTMLButtonElement;
const ollamaUrlInput = document.getElementById("ollama-url") as HTMLInputElement;
const ollamaModelInput = document.getElementById("ollama-model") as HTMLInputElement;
const ollamaProbeBtn = document.getElementById("ollama-probe") as HTMLButtonElement;
const ollamaSaveBtn = document.getElementById("ollama-save") as HTMLButtonElement;
const ollamaStatusEl = document.getElementById("ollama-status")!;
const bridgeMsg = document.getElementById("bridge-msg")!;

const aboutVerEl = document.getElementById("about-ver")!;
const btnReleaseNotes = document.getElementById("btn-release-notes") as HTMLButtonElement;
const btnCheckUpdate = document.getElementById("btn-check-update") as HTMLButtonElement;
const btnQuitApp = document.getElementById("btn-quit-app") as HTMLButtonElement;
const updateBanner = document.getElementById("update-banner")!;
const updateStatusEl = document.getElementById("update-status")!;
const btnOpenRelease = document.getElementById("btn-open-release") as HTMLButtonElement;
const btnInstallUpdate = document.getElementById("btn-install-update") as HTMLButtonElement;
const updateProgressEl = document.getElementById("update-progress")!;
const updateProgressBar = document.getElementById("update-progress-bar")!;
const aboutNotesBox = document.getElementById("about-notes")!;
const aboutNotesTitle = document.getElementById("about-notes-title")!;
const aboutNotesBody = document.getElementById("about-notes-body")!;
const btnCloseNotes = document.getElementById("btn-close-notes") as HTMLButtonElement;
const autoCheckSwitch = document.getElementById("auto-check-updates") as HTMLButtonElement;
const btnCopyDiag = document.getElementById("btn-copy-diag") as HTMLButtonElement;

type ArmedInlineConfirm = {
  btn: HTMLButtonElement;
  idleLabel: string;
  timer: number;
};

let armedInlineConfirm: ArmedInlineConfirm | null = null;

function disarmInlineConfirm() {
  if (!armedInlineConfirm) return;
  const cur = armedInlineConfirm;
  armedInlineConfirm = null;
  window.clearTimeout(cur.timer);
  if (cur.btn.isConnected) {
    cur.btn.textContent = cur.idleLabel;
    cur.btn.classList.remove("danger-confirm");
  }
}

/**
 * Lightweight two-step inline confirmation for destructive/reset actions.
 * Returns `true` only on the second click while armed; first click arms and auto-reverts.
 */
function consumeInlineConfirm(
  btn: HTMLButtonElement,
  confirmLabel: string,
  idleLabel: string,
  timeoutMs = 3500,
): boolean {
  if (armedInlineConfirm && armedInlineConfirm.btn === btn) {
    disarmInlineConfirm();
    return true;
  }
  disarmInlineConfirm();
  btn.textContent = confirmLabel;
  btn.classList.add("danger-confirm");
  const timer = window.setTimeout(() => {
    if (armedInlineConfirm?.btn === btn) disarmInlineConfirm();
  }, timeoutMs);
  armedInlineConfirm = { btn, idleLabel, timer };
  return false;
}

function flashButtonLabel(btn: HTMLButtonElement, tempLabel: string, idleLabel: string, ms = 1200) {
  btn.textContent = tempLabel;
  window.setTimeout(() => {
    if (btn.isConnected && armedInlineConfirm?.btn !== btn) {
      btn.textContent = idleLabel;
    }
  }, ms);
}

let settingsRevealed = false;
function revealSettingsOnce() {
  settingsRevealed = true;
  replayReveal();
}

function switchTab(tab: "settings" | "about") {
  disarmQuitConfirm();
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
function bindCardButton(id: string, action: () => void) {
  const el = document.getElementById(id)!;
  el.addEventListener("click", action);
  el.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter" || ev.key === " ") {
      ev.preventDefault();
      action();
    }
  });
}

document.getElementById("open-feedback")!.addEventListener("click", () => {
  void invoke("show_feedback");
});
bindCardButton("card-open-feedback", () => {
  void invoke("show_feedback");
});
bindCardButton("card-open-github", () => {
  void invoke("open_external_url", { url: GITHUB_REPO_URL });
});
document.getElementById("link-releases")!.addEventListener("click", () => {
  void invoke("open_external_url", { url: GITHUB_RELEASES_URL });
});
document.getElementById("link-readme")!.addEventListener("click", () => {
  void invoke("open_external_url", { url: GITHUB_README_URL });
});
document.getElementById("link-issues")!.addEventListener("click", () => {
  void invoke("open_external_url", { url: GITHUB_ISSUES_URL });
});
document.getElementById("link-discussions")!.addEventListener("click", () => {
  void invoke("open_external_url", { url: GITHUB_DISCUSSIONS_URL });
});
document.getElementById("link-license")!.addEventListener("click", () => {
  void invoke("open_external_url", { url: GITHUB_LICENSE_URL });
});
document.getElementById("open-config")!.addEventListener("click", () => {
  void invoke("open_config_dir");
});
document.getElementById("open-config-chip")!.addEventListener("click", () => {
  void invoke("open_config_dir");
});
let quitConfirmTimer: number | null = null;
let quitConfirmArmed = false;

function disarmQuitConfirm() {
  if (quitConfirmTimer !== null) {
    window.clearTimeout(quitConfirmTimer);
    quitConfirmTimer = null;
  }
  if (!quitConfirmArmed) return;
  quitConfirmArmed = false;
  btnQuitApp.textContent = "退出 pocketAI";
  btnQuitApp.classList.remove("danger-confirm");
}

btnQuitApp.addEventListener("click", () => {
  if (!quitConfirmArmed) {
    quitConfirmArmed = true;
    btnQuitApp.textContent = "确认退出？";
    btnQuitApp.classList.add("danger-confirm");
    quitConfirmTimer = window.setTimeout(() => {
      disarmQuitConfirm();
    }, 4000);
    return;
  }
  disarmQuitConfirm();
  void invoke("app_quit");
});

document.addEventListener("pointerdown", (e) => {
  const target = e.target as Node | null;
  if (quitConfirmArmed && !(target && btnQuitApp.contains(target))) {
    disarmQuitConfirm();
  }
  if (armedInlineConfirm && !(target && armedInlineConfirm.btn.contains(target))) {
    disarmInlineConfirm();
  }
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    if (quitConfirmArmed) disarmQuitConfirm();
    if (armedInlineConfirm) disarmInlineConfirm();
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

const SECTION_IDS: Record<string, string> = {
  appearance: "sec-appearance",
  hotkeys: "sec-hotkeys",
  quickbar: "sec-quickbar",
  general: "sec-general",
  actions: "sec-actions",
  bridge: "sec-bridge",
};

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

// ----------------------------------------------------------- hotkey recorder

function showKeys(btn: HTMLButtonElement, combo: string) {
  if (!combo) {
    btn.textContent = "未设置";
    return;
  }
  btn.replaceChildren(
    ...combo.split("+").map((k) => {
      const el = document.createElement("kbd");
      el.textContent = formatKeyLabel(k);
      return el;
    }),
  );
}

const savedCombos: Record<HotkeySlot, string> = { toggle: "", capture: "" };
const slotButtons: Record<HotkeySlot, HTMLButtonElement> = {
  toggle: hotkeyBtn,
  capture: captureBtn,
};
let recordingSlot: HotkeySlot | null = null;
let recordingSeq = 0;
let lastFinishAt = 0;
let activeHookSession: number | null = null;
let hotkeyOps: Promise<void> = Promise.resolve();

function enqueueHotkeyOp(fn: () => Promise<void>): Promise<void> {
  const next = hotkeyOps.then(fn, fn);
  hotkeyOps = next.catch(() => {});
  return next;
}

function restoreRecordingUi(slot: HotkeySlot) {
  const btn = slotButtons[slot];
  btn.dataset.rec = "false";
  showKeys(btn, savedCombos[slot]);
  btn.blur();
  hint.textContent = DEFAULT_HINT;
  hint.classList.remove("active");
}

function cancelRecord(resume = true, reason = "user") {
  const slot = recordingSlot;
  if (!slot) return;
  recordingSeq += 1;
  recordingSlot = null;
  lastFinishAt = Date.now();
  const sessionToCancel = activeHookSession;
  activeHookSession = null;
  restoreRecordingUi(slot);
  void enqueueHotkeyOp(async () => {
    await invoke("hotkey_record_cancel", { session: sessionToCancel, reason });
    if (resume && recordingSlot === null) {
      await invoke("hotkey_resume");
    }
  });
}

async function commitRecordedCombo(
  seq: number,
  slot: HotkeySlot,
  combo: string,
  fromHook: boolean,
) {
  if (seq !== recordingSeq || recordingSlot !== slot) return;
  // Lock this session immediately so Rust hook + DOM keydown fallback can never double-commit.
  recordingSeq += 1;
  recordingSlot = null;
  lastFinishAt = Date.now();
  const sessionToCancel = activeHookSession;
  activeHookSession = null;
  await enqueueHotkeyOp(async () => {
    // When captured by the Rust hook, let keycap's SWALLOW_VK drain the trailing KEYUP
    // (e.g. Space release) automatically; only cancel explicitly on DOM fallback.
    if (!fromHook && sessionToCancel !== null) {
      await invoke("hotkey_record_cancel", { session: sessionToCancel, reason: "committed-dom" });
    }
    try {
      savedCombos[slot] = await invoke<string>("set_hotkey", {
        hotkey: combo,
        target: slot,
      });
      msg.textContent = "";
      restoreRecordingUi(slot);
    } catch (err) {
      msg.textContent = String(err);
      restoreRecordingUi(slot);
      if (recordingSlot === null) {
        await invoke("hotkey_resume");
      }
    }
  });
}

// Primary path: Rust low-level hook (runs below Chinese IME, catches Ctrl+Space / Alt+Space).
void listen<{ kind: string; combo?: string; msg?: string }>("hotkey-capture", async (ev) => {
  const slot = recordingSlot;
  if (!slot) return;
  const seq = recordingSeq;
  const p = ev.payload;
  if (p.kind === "need_mod") {
    msg.textContent = NEED_MOD_MSG;
  } else if (p.kind === "error") {
    msg.textContent = p.msg ?? "";
  } else if (p.kind === "cancel") {
    cancelRecord(true, "hook-cancel");
  } else if (p.kind === "combo" && p.combo) {
    await commitRecordedCombo(seq, slot, p.combo, true);
  }
});

// Map DOM KeyboardEvent.code to the same canonical key name used by Rust keycap/global-shortcut.
function domCodeToKeyName(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  const map: Record<string, string> = {
    Space: "Space",
    Enter: "Enter",
    Tab: "Tab",
    Semicolon: "Semicolon",
    Equal: "Equal",
    Comma: "Comma",
    Minus: "Minus",
    Period: "Period",
    Slash: "Slash",
    Backquote: "Backquote",
    BracketLeft: "BracketLeft",
    Backslash: "Backslash",
    BracketRight: "BracketRight",
    Quote: "Quote",
  };
  return map[code] ?? null;
}

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);

// Secondary fallback path: guarantees Esc ALWAYS cancels and normal combos work even if
// any OS security tool or elevated window interferes with the low-level hook.
window.addEventListener(
  "keydown",
  (e) => {
    const slot = recordingSlot;
    if (!slot) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      cancelRecord(true, "esc-dom");
      return;
    }
    if (MODIFIER_KEYS.has(e.key)) return;
    if (e.key === "Process" && !e.code) return;
    const key = domCodeToKeyName(e.code);
    if (!key) {
      msg.textContent = "暂不支持这个按键，请换一个";
      return;
    }
    const mods: string[] = [];
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
    if (e.metaKey) mods.push("Super");
    const isFn = /^F\d+$/.test(key);
    if (!mods.length && !isFn) {
      msg.textContent = NEED_MOD_MSG;
      return;
    }
    const seq = recordingSeq;
    void commitRecordedCombo(seq, slot, [...mods, key].join("+"), false);
  },
  true,
);

// Clicking ANY blank area or other control outside the active hotkey button cancels immediately.
document.addEventListener(
  "pointerdown",
  (e) => {
    const slot = recordingSlot;
    if (!slot) return;
    const target = e.target as Node | null;
    if (
      target &&
      (hotkeyBtn.contains(target) ||
        captureBtn.contains(target) ||
        resetHotkeysBtn.contains(target))
    ) {
      return;
    }
    cancelRecord(true, "outside-click");
  },
  true,
);

window.addEventListener("blur", () => {
  if (recordingSlot) cancelRecord(true, "blur");
});

function startRecord(slot: HotkeySlot) {
  if (recordingSlot === slot) {
    cancelRecord(true, "toggle-self");
    return;
  }
  if (recordingSlot) {
    cancelRecord(false, "switch-slot");
  } else if (Date.now() - lastFinishAt < 250) {
    return;
  }
  const seq = ++recordingSeq;
  recordingSlot = slot;
  msg.textContent = "";
  const btn = slotButtons[slot];
  btn.blur();
  btn.dataset.rec = "true";
  btn.textContent = "按下组合键…";
  hint.textContent = RECORDING_HINT;
  hint.classList.toggle("active", Boolean(RECORDING_HINT));

  void enqueueHotkeyOp(async () => {
    if (seq !== recordingSeq || recordingSlot !== slot) return;
    await invoke("hotkey_pause");
    if (seq !== recordingSeq || recordingSlot !== slot) {
      if (recordingSlot === null) await invoke("hotkey_resume");
      return;
    }
    try {
      const session = await invoke<number>("hotkey_record");
      if (seq !== recordingSeq || recordingSlot !== slot) {
        await invoke("hotkey_record_cancel", { session, reason: "aborted-before-ready" });
        if (recordingSlot === null) await invoke("hotkey_resume");
        return;
      }
      activeHookSession = session;
    } catch (err) {
      if (seq !== recordingSeq || recordingSlot !== slot) return;
      msg.textContent = String(err);
      cancelRecord(true, "record-error");
    }
  });
}

hotkeyBtn.addEventListener("click", () => startRecord("toggle"));
captureBtn.addEventListener("click", () => startRecord("capture"));

resetHotkeysBtn.addEventListener("click", async () => {
  if (recordingSlot) {
    cancelRecord(true, "reset-arm");
  }
  if (!consumeInlineConfirm(resetHotkeysBtn, "确认恢复？", "恢复默认")) {
    return;
  }
  await enqueueHotkeyOp(async () => {
    const res = await invoke<{
      hotkey: string;
      capture_hotkey: string;
      error?: string | null;
    }>("reset_default_hotkeys");
    savedCombos.toggle = res.hotkey;
    savedCombos.capture = res.capture_hotkey;
    showKeys(hotkeyBtn, res.hotkey);
    showKeys(captureBtn, res.capture_hotkey);
    msg.textContent = res.error ?? "";
    if (!res.error) flashButtonLabel(resetHotkeysBtn, "已恢复", "恢复默认", 1200);
  });
});

// ---------------------------------------------------------------- switches

function setSwitch(el: HTMLButtonElement, checked: boolean) {
  el.setAttribute("aria-checked", String(checked));
}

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

const FRIENDLY_APP_NAMES: Record<string, { label: string; badge: string }> = {
  "chatgpt.exe": { label: "Codex / ChatGPT", badge: "C" },
  "codex.exe": { label: "Codex", badge: "C" },
  "doubao.exe": { label: "豆包", badge: "豆" },
  "deepseek harness.exe": { label: "DeepSeek Harness", badge: "D" },
  "yuanbao.exe": { label: "腾讯元宝", badge: "元" },
  "kimi.exe": { label: "Kimi", badge: "K" },
  "cherry studio.exe": { label: "Cherry Studio", badge: "C" },
  "antigravity.exe": { label: "Antigravity", badge: "A" },
  "weixin.exe": { label: "微信", badge: "微" },
  "wechat.exe": { label: "微信", badge: "微" },
  "qq.exe": { label: "QQ", badge: "Q" },
  "feishu.exe": { label: "飞书", badge: "飞" },
  "dingtalk.exe": { label: "钉钉", badge: "钉" },
  "code.exe": { label: "VS Code", badge: "V" },
  "cursor.exe": { label: "Cursor", badge: "C" },
  "chrome.exe": { label: "Chrome", badge: "C" },
  "msedge.exe": { label: "Edge", badge: "E" },
  "firefox.exe": { label: "Firefox", badge: "F" },
  "wps.exe": { label: "WPS Office", badge: "W" },
  "winword.exe": { label: "Word", badge: "W" },
  "notepad.exe": { label: "记事本", badge: "记" },
};

function friendlyAppMeta(procName: string): { label: string; badge: string } {
  const key = procName.trim().toLowerCase();
  if (FRIENDLY_APP_NAMES[key]) return FRIENDLY_APP_NAMES[key];
  const stem = procName.replace(/\.exe$/i, "").trim();
  const label = stem ? stem.charAt(0).toUpperCase() + stem.slice(1) : procName;
  const badge = ([...label][0] || "A").toUpperCase();
  return { label, badge };
}

let currentExcludedApps: string[] = [];
let lastExcludedAppsKey = "";
function renderExcludedApps(apps: string[]) {
  currentExcludedApps = apps;
  excludedAppsCount.textContent = apps.length ? `已屏蔽 ${apps.length} 个` : "未屏蔽";
  const key = apps.join("\u0000");
  if (key === lastExcludedAppsKey && excludedAppsList.childElementCount > 0) {
    return;
  }
  lastExcludedAppsKey = key;
  excludedAppsList.replaceChildren();
  if (!apps.length) {
    const empty = document.createElement("span");
    empty.className = "excl-empty";
    empty.textContent = "暂无屏蔽应用";
    excludedAppsList.appendChild(empty);
    return;
  }
  for (const app of apps) {
    const meta = friendlyAppMeta(app);
    const card = document.createElement("div");
    card.className = "excl-card";

    const avatar = document.createElement("span");
    avatar.className = "excl-avatar";
    avatar.textContent = meta.badge;

    const info = document.createElement("div");
    info.className = "excl-meta";
    const nameEl = document.createElement("span");
    nameEl.className = "excl-name";
    nameEl.textContent = meta.label;
    nameEl.title = `${meta.label} (${app})`;
    const procEl = document.createElement("span");
    procEl.className = "excl-proc";
    procEl.textContent = app;
    info.append(nameEl, procEl);

    const del = document.createElement("button");
    del.type = "button";
    del.className = "excl-del";
    del.title = `移出 ${meta.label}`;
    del.setAttribute("aria-label", `移出 ${meta.label}`);
    del.innerHTML =
      '<svg viewBox="0 0 24 24"><path d="M3 6h18M9 6V4h6v2M6 6l1 14h10l1-14M10 11v6M14 11v6"/></svg>';
    del.addEventListener("click", async () => {
      const updated = await invoke<string[]>("remove_excluded_app", { appName: app });
      renderExcludedApps(updated);
      if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
    });

    card.append(avatar, info, del);
    excludedAppsList.appendChild(card);
  }
}

async function refreshRunningAppsPicker() {
  runningAppsPicker.replaceChildren();
  const loading = document.createElement("span");
  loading.className = "running-empty";
  loading.textContent = "正在扫描已打开的应用…";
  runningAppsPicker.appendChild(loading);

  try {
    const running = await invoke<RunningAppEntry[]>("list_running_apps");
    const blocked = new Set(currentExcludedApps.map((a) => a.toLowerCase()));
    const available = running.filter((r) => !blocked.has(r.process_name.toLowerCase()));
    runningAppsPicker.replaceChildren();
    if (!available.length) {
      const empty = document.createElement("span");
      empty.className = "running-empty";
      empty.textContent = "当前没有可添加的其他运行中应用";
      runningAppsPicker.appendChild(empty);
      return;
    }
    for (const item of available) {
      const meta = friendlyAppMeta(item.process_name);
      const label = FRIENDLY_APP_NAMES[item.process_name.toLowerCase()]
        ? meta.label
        : item.display_name || meta.label;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "running-pick-btn";
      btn.textContent = `+ ${label}`;
      const sub = document.createElement("span");
      sub.textContent = item.process_name;
      btn.appendChild(sub);
      btn.addEventListener("click", async () => {
        const updated = await invoke<string[]>("add_excluded_app", {
          appName: item.process_name,
        });
        renderExcludedApps(updated);
        void refreshRunningAppsPicker();
      });
      runningAppsPicker.appendChild(btn);
    }
  } catch {
    runningAppsPicker.replaceChildren();
    const err = document.createElement("span");
    err.className = "running-empty";
    err.textContent = "读取运行中的应用失败，可直接手动输入进程名";
    runningAppsPicker.appendChild(err);
  }
}

async function submitAddExcludedApp() {
  const val = excludedAppInput.value.trim();
  if (!val) return;
  const updated = await invoke<string[]>("add_excluded_app", { appName: val });
  excludedAppInput.value = "";
  renderExcludedApps(updated);
  if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
}

excludedAppsToggle.addEventListener("click", () => {
  const opening = excludedAppsPanel.hidden;
  excludedAppsPanel.hidden = !opening;
  excludedAppsToggle.setAttribute("aria-expanded", String(opening));
  if (!opening) {
    runningAppsPicker.hidden = true;
    pickRunningAppBtn.textContent = "从运行中选择";
  }
});

addExcludedAppBtn.addEventListener("click", () => void submitAddExcludedApp());
pickRunningAppBtn.addEventListener("click", () => {
  const opening = runningAppsPicker.hidden;
  runningAppsPicker.hidden = !opening;
  pickRunningAppBtn.textContent = opening ? "收起列表" : "从运行中选择";
  if (opening) void refreshRunningAppsPicker();
});
excludedAppInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    void submitAddExcludedApp();
  }
});
resetExcludedAppsBtn.addEventListener("click", async () => {
  if (!consumeInlineConfirm(resetExcludedAppsBtn, "确认恢复？", "恢复默认")) {
    return;
  }
  const updated = await invoke<string[]>("reset_excluded_apps");
  renderExcludedApps(updated);
  if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
  flashButtonLabel(resetExcludedAppsBtn, "已恢复", "恢复默认", 1200);
});

void listen<{ enabled: boolean; mode: string }>("selection-popup-changed", (ev) => {
  confirmedSelectionEnabled = ev.payload.enabled;
  confirmedSelectionMode = ev.payload.mode || "auto";
  if (selectionPopupPending > 0) return;
  setSwitch(selectionPopupSwitch, confirmedSelectionEnabled);
  selectionPopupModeSeg.set(confirmedSelectionMode, true);
});
void listen<string[]>("excluded-apps-changed", (ev) => {
  renderExcludedApps(ev.payload);
  if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
});

// -------------------------------------------------------- About & Auto-Update

let cachedUpdate: UpdateCheckResult | null = null;
let downloadingUpdate = false;

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${Math.round(bytes / 1024)} KB`;
}

function renderUpdateInfo(info: UpdateCheckResult | null, explicitCheck = false) {
  cachedUpdate = info;
  if (!info) return;
  tabAbout.classList.toggle("has-update", info.has_update);

  if (info.has_update) {
    updateBanner.hidden = false;
    updateStatusEl.className = "update-status";
    const sizeTxt = info.asset_size > 0 ? ` (${formatBytes(info.asset_size)})` : "";
    updateStatusEl.textContent = `发现新版本 v${info.latest_version}${sizeTxt}`;
    btnOpenRelease.hidden = false;
    btnInstallUpdate.hidden = !(info.asset_url && info.asset_name);
    if (!downloadingUpdate) {
      btnInstallUpdate.disabled = false;
      btnInstallUpdate.textContent = "立即更新";
    }
    if (info.release_notes) {
      aboutNotesTitle.textContent = `v${info.latest_version} 更新内容${info.published_at ? ` · ${info.published_at}` : ""}`;
      aboutNotesBody.textContent = info.release_notes;
    }
  } else if (explicitCheck) {
    updateBanner.hidden = false;
    updateStatusEl.className = "update-status dim";
    updateStatusEl.textContent = `当前已是最新版本（v${info.current_version}）`;
    btnOpenRelease.hidden = true;
    btnInstallUpdate.hidden = true;
    if (info.release_notes) {
      aboutNotesTitle.textContent = `v${info.latest_version} 更新内容${info.published_at ? ` · ${info.published_at}` : ""}`;
      aboutNotesBody.textContent = info.release_notes;
    }
  }
}

async function runUpdateCheck(showNotesOnDone = false) {
  if (downloadingUpdate) return;
  btnCheckUpdate.disabled = true;
  btnCheckUpdate.textContent = "检查中…";
  updateBanner.hidden = false;
  updateStatusEl.className = "update-status dim";
  updateStatusEl.textContent = "正在连接 GitHub 检查最新版本…";
  btnOpenRelease.hidden = true;
  btnInstallUpdate.hidden = true;
  btnInstallUpdate.disabled = false;
  btnInstallUpdate.textContent = "立即更新";
  updateProgressEl.hidden = true;
  try {
    const res = await invoke<UpdateCheckResult>("check_for_updates");
    renderUpdateInfo(res, true);
    if (showNotesOnDone) {
      aboutNotesTitle.textContent = `v${res.latest_version} 更新内容${res.published_at ? ` · ${res.published_at}` : ""}`;
      aboutNotesBody.textContent = res.release_notes || "暂无详细更新说明，可前往 GitHub 发行页查看。";
      aboutNotesBox.hidden = false;
    }
  } catch (err) {
    updateBanner.hidden = false;
    updateStatusEl.className = "update-status err";
    updateStatusEl.textContent = String(err);
    btnOpenRelease.hidden = false;
    btnInstallUpdate.hidden = true;
  } finally {
    btnCheckUpdate.disabled = false;
    btnCheckUpdate.textContent = "检查更新";
  }
}

btnCheckUpdate.addEventListener("click", () => void runUpdateCheck(false));

btnReleaseNotes.addEventListener("click", () => {
  if (!aboutNotesBox.hidden) {
    aboutNotesBox.hidden = true;
    return;
  }
  if (cachedUpdate?.release_notes) {
    aboutNotesTitle.textContent = `v${cachedUpdate.latest_version} 更新内容${cachedUpdate.published_at ? ` · ${cachedUpdate.published_at}` : ""}`;
    aboutNotesBody.textContent = cachedUpdate.release_notes;
    aboutNotesBox.hidden = false;
  } else {
    void runUpdateCheck(true);
  }
});

btnCloseNotes.addEventListener("click", () => {
  aboutNotesBox.hidden = true;
});

btnOpenRelease.addEventListener("click", () => {
  const url = cachedUpdate?.release_url || GITHUB_RELEASES_URL;
  void invoke("open_external_url", { url });
});

btnInstallUpdate.addEventListener("click", async () => {
  if (!cachedUpdate?.asset_url || !cachedUpdate.asset_name || downloadingUpdate) return;
  downloadingUpdate = true;
  btnInstallUpdate.disabled = true;
  btnCheckUpdate.disabled = true;
  btnInstallUpdate.textContent = "下载中…";
  updateProgressEl.hidden = false;
  updateProgressBar.style.width = "6%";
  updateStatusEl.className = "update-status";
  updateStatusEl.textContent = `正在下载 ${cachedUpdate.asset_name}…`;
  try {
    await invoke<string>("download_and_install_update", {
      assetUrl: cachedUpdate.asset_url,
      assetName: cachedUpdate.asset_name,
    });
    updateProgressBar.style.width = "100%";
    updateStatusEl.textContent = IS_MAC
      ? "安装包已打开，请将 pocketAI 拖入「应用程序」完成更新。"
      : "安装程序已启动，即将自动退出并完成覆盖更新…";
    btnInstallUpdate.textContent = "已启动安装";
  } catch (err) {
    updateStatusEl.className = "update-status err";
    updateStatusEl.textContent = String(err);
    btnInstallUpdate.disabled = false;
    btnInstallUpdate.textContent = "立即更新";
  } finally {
    downloadingUpdate = false;
    btnCheckUpdate.disabled = false;
  }
});

autoCheckSwitch.addEventListener("click", async () => {
  const next = autoCheckSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(autoCheckSwitch, next);
  await invoke("set_auto_check_updates", { enabled: next });
});

btnCopyDiag.addEventListener("click", async () => {
  const txt = await invoke<string>("get_diagnostics_text");
  try {
    await navigator.clipboard.writeText(txt);
  } catch {
    await invoke("quickbar_copy_text", { text: txt });
  }
  const old = btnCopyDiag.textContent;
  btnCopyDiag.textContent = "已复制";
  setTimeout(() => {
    btnCopyDiag.textContent = old || "复制诊断信息";
  }, 1500);
});

void listen<UpdateCheckResult>("update-available", (ev) => {
  renderUpdateInfo(ev.payload, false);
});

void listen<UpdateDownloadProgress>("update-download-progress", (ev) => {
  const p = ev.payload;
  updateProgressEl.hidden = false;
  const pct = p.total > 0 ? p.percent : 35;
  updateProgressBar.style.width = `${Math.max(4, pct)}%`;
  updateStatusEl.textContent =
    p.total > 0
      ? `正在下载更新… ${p.percent}% (${formatBytes(p.downloaded)} / ${formatBytes(p.total)})`
      : `正在下载更新… ${formatBytes(p.downloaded)}`;
});

suspendSwitch.addEventListener("click", async () => {
  const next = suspendSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(suspendSwitch, next);
  await invoke("set_suspend_in_background", { enabled: next });
});

// --------------------------------------------------------------- AI actions

const ACTION_PRESETS = [
  {
    name: "逐行代码解释",
    instruction: "请逐行解释以下代码的功能、关键逻辑与潜在边界问题，语言简明清晰。",
  },
  {
    name: "语法修正",
    instruction: "请修正以下文本的语法、拼写与标点错误，保持原意不变，直接输出修正后的文本。",
  },
  {
    name: "总结优缺点",
    instruction: "请客观提炼以下内容的优点、不足与适用场景，用分点简明列出。",
  },
] as const;

let actions: ActionDef[] = [];
let defaultActionId = "translate";
let expandedId: string | null = null; // "__new__" for adding a custom action

function renderActionPresets() {
  actionPresetsBar.replaceChildren();
  const existing = new Set(actions.map((a) => a.name.trim().toLowerCase()));
  for (const preset of ACTION_PRESETS) {
    if (existing.has(preset.name.toLowerCase())) continue;
    const chip = document.createElement("button");
    chip.type = "button";
    chip.className = "preset-chip";
    chip.textContent = `+ ${preset.name}`;
    chip.addEventListener("click", async () => {
      actionsMsg.textContent = "";
      try {
        actions = await invoke<ActionDef[]>("upsert_custom_action", {
          id: null,
          name: preset.name,
          instruction: preset.instruction,
        });
        renderActions();
      } catch (err) {
        actionsMsg.textContent = String(err);
      }
    });
    actionPresetsBar.appendChild(chip);
  }
}

let suppressSummaryClickUntil = 0;

function startActionReorder(
  ev: PointerEvent,
  dragId: string,
  rowEl: HTMLElement,
) {
  if (ev.button !== 0) return;
  if (expandedId !== null) {
    actionsMsg.textContent = "请先保存或收起当前编辑项，再拖动调整顺序";
    return;
  }
  ev.preventDefault();
  ev.stopPropagation();
  const gripEl = ev.currentTarget as HTMLElement | null;
  const pid = ev.pointerId;
  try {
    gripEl?.setPointerCapture(pid);
  } catch {
    // Ignore if pointer capture is unsupported.
  }
  rowEl.classList.add("dragging");

  let dropIndex = actions.findIndex((a) => a.id === dragId);
  const rows = () =>
    Array.from(actionsCard.querySelectorAll<HTMLElement>(".action-item[data-id]"));

  const clearIndicators = () => {
    for (const r of rows()) {
      r.classList.remove("drop-before", "drop-after");
    }
  };

  let finished = false;
  const cleanup = () => {
    if (finished) return false;
    finished = true;
    suppressSummaryClickUntil = Date.now() + 260;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("blur", onCancel);
    try {
      if (gripEl?.hasPointerCapture(pid)) gripEl.releasePointerCapture(pid);
    } catch {
      // Ignore capture release errors.
    }
    rowEl.classList.remove("dragging");
    clearIndicators();
    return true;
  };

  const onMove = (me: PointerEvent) => {
    if (me.pointerId !== pid) return;
    clearIndicators();
    const list = rows();
    let targetIdx = list.length - 1;
    let after = true;
    for (let i = 0; i < list.length; i++) {
      const rect = list[i].getBoundingClientRect();
      const mid = rect.top + rect.height / 2;
      if (me.clientY < mid) {
        targetIdx = i;
        after = false;
        break;
      }
    }
    const targetRow = list[targetIdx];
    if (targetRow) {
      targetRow.classList.add(after ? "drop-after" : "drop-before");
    }
    dropIndex = after ? targetIdx + 1 : targetIdx;
  };

  const onCancel = () => {
    cleanup();
  };

  const onUp = async (ue: PointerEvent) => {
    if (ue.pointerId !== pid) return;
    if (!cleanup()) return;

    const fromIndex = actions.findIndex((a) => a.id === dragId);
    if (fromIndex < 0) return;
    let toIndex = dropIndex;
    if (toIndex > fromIndex) toIndex -= 1;
    toIndex = Math.max(0, Math.min(actions.length - 1, toIndex));
    if (toIndex === fromIndex) return;

    const previous = [...actions];
    const reordered = [...actions];
    const [movedItem] = reordered.splice(fromIndex, 1);
    reordered.splice(toIndex, 0, movedItem);
    actions = reordered;
    renderActions();
    try {
      actions = await invoke<ActionDef[]>("reorder_actions", {
        ids: reordered.map((a) => a.id),
      });
      actionsMsg.textContent = "";
      renderActions();
    } catch (err) {
      actions = previous;
      actionsMsg.textContent = String(err);
      renderActions();
    }
  };

  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
  window.addEventListener("blur", onCancel);
}

let lastActionsRenderKey = "";
function renderActions(force = false) {
  const key =
    expandedId === null ? `${defaultActionId}\u0000${JSON.stringify(actions)}` : "";
  if (!force && key && key === lastActionsRenderKey && actionsCard.childElementCount > 0) {
    return;
  }
  lastActionsRenderKey = key;
  renderActionPresets();
  actionsCard.replaceChildren();

  let quickbarRank = 0;
  for (const item of actions) {
    const isQuickbarItem = item.id !== "question";
    const slotRank = isQuickbarItem ? ++quickbarRank : -1;

    const wrap = document.createElement("div");
    wrap.className = "action-item";
    wrap.dataset.id = item.id;

    const summary = document.createElement("div");
    summary.className = "action-summary";

    const left = document.createElement("div");
    left.className = "action-left";

    const grip = document.createElement("span");
    grip.className = "action-grip";
    grip.title = "拖动调整顺序";
    grip.setAttribute("aria-hidden", "true");
    grip.innerHTML =
      '<svg viewBox="0 0 12 18"><circle cx="4" cy="4" r="1.15"/><circle cx="8" cy="4" r="1.15"/><circle cx="4" cy="9" r="1.15"/><circle cx="8" cy="9" r="1.15"/><circle cx="4" cy="14" r="1.15"/><circle cx="8" cy="14" r="1.15"/></svg>';
    grip.addEventListener("click", (ev) => ev.stopPropagation());
    grip.addEventListener("pointerdown", (ev) => startActionReorder(ev, item.id, wrap));

    const title = document.createElement("div");
    title.className = "action-title";
    const b = document.createElement("b");
    b.textContent = item.name;
    title.appendChild(b);
    if (isQuickbarItem) {
      const slotTag = document.createElement("span");
      slotTag.className = slotRank <= 4 ? "tag slot-bar" : "tag";
      slotTag.textContent = slotRank <= 4 ? "工具栏" : "⋯ 菜单";
      title.appendChild(slotTag);
    }
    if (item.id === defaultActionId) {
      const defTag = document.createElement("span");
      defTag.className = "tag default";
      defTag.textContent = "默认";
      title.appendChild(defTag);
    }
    if (item.builtin) {
      const tag = document.createElement("span");
      tag.className = "tag";
      tag.textContent = item.overridden ? "内置 · 已修改" : "内置";
      title.appendChild(tag);
    }
    left.append(grip, title);

    const rowOps = document.createElement("div");
    rowOps.className = "action-ops";
    if (item.id !== defaultActionId) {
      const setDefBtn = document.createElement("button");
      setDefBtn.className = "text-btn muted";
      setDefBtn.textContent = "设为默认";
      setDefBtn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        defaultActionId = await invoke<string>("set_default_action", { id: item.id });
        renderActions();
      });
      rowOps.appendChild(setDefBtn);
    }

    const editBtn = document.createElement("button");
    editBtn.className = "text-btn muted";
    editBtn.textContent = expandedId === item.id ? "收起" : "编辑";
    const toggle = () => {
      if (Date.now() < suppressSummaryClickUntil) return;
      actionsMsg.textContent = "";
      expandedId = expandedId === item.id ? null : item.id;
      renderActions();
    };
    summary.addEventListener("click", toggle);
    rowOps.appendChild(editBtn);
    summary.append(left, rowOps);
    wrap.appendChild(summary);

    if (expandedId === item.id) {
      const editor = document.createElement("div");
      editor.className = "action-editor";

      const nameInput = document.createElement("input");
      nameInput.className = "field";
      nameInput.value = item.name;
      nameInput.maxLength = 16;
      nameInput.disabled = item.builtin;
      nameInput.placeholder = "动作名称";

      const bodyInput = document.createElement("textarea");
      bodyInput.className = "field";
      bodyInput.value = item.instruction;
      bodyInput.maxLength = 2000;
      bodyInput.placeholder = "提示词";

      const ops = document.createElement("div");
      ops.className = "editor-ops";

      if (item.builtin && item.overridden) {
        const resetBtn = document.createElement("button");
        resetBtn.className = "text-btn muted";
        resetBtn.textContent = "恢复默认";
        resetBtn.addEventListener("click", async () => {
          if (!consumeInlineConfirm(resetBtn, "确认恢复？", "恢复默认")) return;
          try {
            actions = await invoke<ActionDef[]>("reset_builtin_action", { id: item.id });
            actionsMsg.textContent = "";
            renderActions();
          } catch (err) {
            actionsMsg.textContent = String(err);
          }
        });
        ops.appendChild(resetBtn);
      }

      if (!item.builtin) {
        const delBtn = document.createElement("button");
        delBtn.className = "text-btn danger";
        delBtn.textContent = "删除";
        delBtn.addEventListener("click", async () => {
          if (!consumeInlineConfirm(delBtn, "确认删除？", "删除")) return;
          try {
            actions = await invoke<ActionDef[]>("delete_custom_action", { id: item.id });
            expandedId = null;
            if (!actions.some((a) => a.id === defaultActionId)) {
              defaultActionId = "translate";
            }
            actionsMsg.textContent = "";
            renderActions();
          } catch (err) {
            actionsMsg.textContent = String(err);
          }
        });
        ops.appendChild(delBtn);
      }

      const saveBtn = document.createElement("button");
      saveBtn.className = "btn-primary";
      saveBtn.textContent = "保存";
      saveBtn.addEventListener("click", async () => {
        try {
          if (item.builtin) {
            actions = await invoke<ActionDef[]>("save_builtin_action", {
              id: item.id,
              instruction: bodyInput.value,
            });
          } else {
            actions = await invoke<ActionDef[]>("upsert_custom_action", {
              id: item.id,
              name: nameInput.value,
              instruction: bodyInput.value,
            });
          }
          expandedId = null;
          actionsMsg.textContent = "";
          renderActions();
        } catch (err) {
          actionsMsg.textContent = String(err);
        }
      });
      ops.appendChild(saveBtn);

      editor.append(nameInput, bodyInput, ops);
      wrap.appendChild(editor);
    }

    actionsCard.appendChild(wrap);
  }

  if (expandedId === "__new__") {
    const wrap = document.createElement("div");
    wrap.className = "action-item";
    const editor = document.createElement("div");
    editor.className = "action-editor";
    editor.style.paddingTop = "12px";

    const nameInput = document.createElement("input");
    nameInput.className = "field";
    nameInput.maxLength = 16;
    nameInput.placeholder = "动作名称";

    const bodyInput = document.createElement("textarea");
    bodyInput.className = "field";
    bodyInput.maxLength = 2000;
    bodyInput.placeholder = "提示词";

    const ops = document.createElement("div");
    ops.className = "editor-ops";

    const cancelBtn = document.createElement("button");
    cancelBtn.className = "text-btn muted";
    cancelBtn.textContent = "取消";
    cancelBtn.addEventListener("click", () => {
      expandedId = null;
      actionsMsg.textContent = "";
      renderActions();
    });

    const saveBtn = document.createElement("button");
    saveBtn.className = "btn-primary";
    saveBtn.textContent = "添加";
    saveBtn.addEventListener("click", async () => {
      try {
        actions = await invoke<ActionDef[]>("upsert_custom_action", {
          id: null,
          name: nameInput.value,
          instruction: bodyInput.value,
        });
        expandedId = null;
        actionsMsg.textContent = "";
        renderActions();
      } catch (err) {
        actionsMsg.textContent = String(err);
      }
    });

    ops.append(cancelBtn, saveBtn);
    editor.append(nameInput, bodyInput, ops);
    wrap.appendChild(editor);
    actionsCard.appendChild(wrap);
    queueMicrotask(() => nameInput.focus());
  }
}

document.getElementById("add-action")!.addEventListener("click", () => {
  actionsMsg.textContent = "";
  expandedId = expandedId === "__new__" ? null : "__new__";
  renderActions();
});

// ------------------------------------------------------------ Local Bridge

let bridgeState: BridgeStatusPayload | null = null;

function maskToken(t: string): string {
  if (!t || t.length < 10) return "已生成本地密钥";
  return `密钥 ${t.slice(0, 6)}…${t.slice(-4)}`;
}

function renderBridge(b: BridgeStatusPayload) {
  bridgeState = b;
  setSwitch(bridgeEnabledSwitch, b.enabled);
  setSwitch(bridgeSilentSwitch, b.allow_silent_complete);
  bridgeEndpointEl.textContent = b.enabled ? `127.0.0.1:${b.port}` : "已停用";
  bridgeTokenMaskEl.textContent = maskToken(b.token);
  ollamaUrlInput.value = b.ollama_url || "http://127.0.0.1:11434";
  ollamaModelInput.value = b.ollama_model || "";
  ollamaStatusEl.textContent = b.ollama_model
    ? `已配置 ${b.ollama_model}`
    : "可选 · 用于按键级灰字补全";
}

bridgeEnabledSwitch.addEventListener("click", async () => {
  const next = bridgeEnabledSwitch.getAttribute("aria-checked") !== "true";
  const updated = await invoke<BridgeStatusPayload>("set_bridge_enabled", { enabled: next });
  renderBridge(updated);
});

bridgeSilentSwitch.addEventListener("click", async () => {
  const next = bridgeSilentSwitch.getAttribute("aria-checked") !== "true";
  const updated = await invoke<BridgeStatusPayload>("set_bridge_silent_complete", { enabled: next });
  renderBridge(updated);
});

bridgeCopyBtn.addEventListener("click", async () => {
  if (!bridgeState) return;
  const payload = JSON.stringify({ url: bridgeState.url, token: bridgeState.token });
  try {
    await navigator.clipboard.writeText(payload);
    const old = bridgeCopyBtn.textContent;
    bridgeCopyBtn.textContent = "已复制";
    bridgeMsg.textContent = "";
    setTimeout(() => {
      bridgeCopyBtn.textContent = old || "复制配置";
    }, 1500);
  } catch (err) {
    bridgeMsg.textContent = String(err);
  }
});

let bridgeTokenHintTimer: number | null = null;
bridgeResetBtn.addEventListener("click", async () => {
  if (!consumeInlineConfirm(bridgeResetBtn, "确认重置？", "重置密钥")) {
    return;
  }
  const updated = await invoke<BridgeStatusPayload>("reset_bridge_token");
  renderBridge(updated);
  bridgeMsg.textContent = "";
  flashButtonLabel(bridgeResetBtn, "已重置", "重置密钥", 1500);
  bridgeTokenMaskEl.textContent = "密钥已更新，请重新复制配置";
  if (bridgeTokenHintTimer !== null) window.clearTimeout(bridgeTokenHintTimer);
  bridgeTokenHintTimer = window.setTimeout(() => {
    bridgeTokenHintTimer = null;
    if (bridgeState) bridgeTokenMaskEl.textContent = maskToken(bridgeState.token);
  }, 3000);
});

ollamaProbeBtn.addEventListener("click", async () => {
  ollamaStatusEl.textContent = "正在检测…";
  bridgeMsg.textContent = "";
  try {
    const models = await invoke<string[]>("probe_ollama", { url: ollamaUrlInput.value });
    if (models.length > 0) {
      if (!ollamaModelInput.value.trim()) {
        ollamaModelInput.value = models[0];
      }
      ollamaStatusEl.textContent = `已检测到 ${models.length} 个模型（${models[0]}）`;
    } else {
      ollamaStatusEl.textContent = "已连接，但尚未拉取模型";
    }
  } catch (err) {
    ollamaStatusEl.textContent = "未检测到本地 Ollama";
    bridgeMsg.textContent = String(err);
  }
});

ollamaSaveBtn.addEventListener("click", async () => {
  bridgeMsg.textContent = "";
  try {
    const updated = await invoke<BridgeStatusPayload>("set_bridge_ollama", {
      url: ollamaUrlInput.value,
      model: ollamaModelInput.value,
    });
    renderBridge(updated);
    const old = ollamaSaveBtn.textContent;
    ollamaSaveBtn.textContent = "已保存";
    setTimeout(() => {
      ollamaSaveBtn.textContent = old || "保存";
    }, 1200);
  } catch (err) {
    bridgeMsg.textContent = String(err);
  }
});

function hydrateSettings(s: SettingsPayload) {
  applyThemeAttr(s.theme);
  savedCombos.toggle = s.hotkey;
  savedCombos.capture = s.capture_hotkey;
  defaultActionId = s.default_action || "translate";
  showKeys(hotkeyBtn, s.hotkey);
  showKeys(captureBtn, s.capture_hotkey);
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
  lastExcludedAppsKey = "";
  renderExcludedApps(s.selection_excluded_apps ?? []);
  setSwitch(suspendSwitch, s.suspend_in_background !== false);
  setSwitch(autoCheckSwitch, s.auto_check_updates !== false);
  actions = s.actions ?? [];
  expandedId = null;
  renderActions();
  const errors = [s.hotkey_error, s.capture_hotkey_error].filter(Boolean);
  msg.textContent = errors.join("；");
  actionsMsg.textContent = s.actions_error ?? "";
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
    runningAppsPicker.hidden = true;
    pickRunningAppBtn.textContent = "从运行中选择";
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

void listen<ActionDef[]>("actions-changed", (ev) => {
  if (Array.isArray(ev.payload)) {
    actions = ev.payload;
    renderActions();
  }
});

type SettingsWakePayload = {
  version: string;
  settings: SettingsPayload;
  bridge: BridgeStatusPayload;
  cached_update: UpdateCheckResult | null;
  focus_section?: string | null;
  need_ack?: boolean;
};

void listen("settings-hidden", () => {
  if (recordingSlot) cancelRecord(true, "window-hide");
  disarmQuitConfirm();
  disarmInlineConfirm();
  disarmResetConfirm();
  runningAppsPicker.hidden = true;
  pickRunningAppBtn.textContent = "从运行中选择";
});

void listen<SettingsWakePayload>("settings-wake", (ev) => {
  const p = ev.payload;
  hydrateSettings(p.settings);
  renderBridge(p.bridge);
  renderUpdateInfo(p.cached_update ?? null, false);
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
    renderBridge(boot.bridge);
    renderUpdateInfo(boot.cached_update ?? null, false);
    if (boot.version) {
      aboutVerEl.textContent = `v${boot.version} · 稳定版`;
    }
  } else {
    const [s, b, upd] = await Promise.all([
      invoke<SettingsPayload>("get_settings"),
      invoke<BridgeStatusPayload>("get_bridge_status"),
      invoke<UpdateCheckResult | null>("get_cached_update"),
    ]);
    hydrateSettings(s);
    renderBridge(b);
    renderUpdateInfo(upd, false);
    aboutVerEl.textContent = `v${await getVersion()} · 稳定版`;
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
