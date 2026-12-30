import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { segmented } from "./seg";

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
  hotkey_error?: string | null;
  capture_hotkey_error?: string | null;
  actions: ActionDef[];
  actions_error?: string | null;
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

type HotkeySlot = "toggle" | "capture";

const DEFAULT_HINT = "";
const RECORDING_HINT = "";
const GITHUB_REPO_URL = "https://github.com/DOIT-Ben/pocketAI";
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

const msg = document.getElementById("msg")!;
const hint = document.getElementById("hotkey-hint")!;
const actionsMsg = document.getElementById("actions-msg")!;
const hotkeyBtn = document.getElementById("hotkey") as HTMLButtonElement;
const captureBtn = document.getElementById("capture-hotkey") as HTMLButtonElement;
const resetHotkeysBtn = document.getElementById("reset-hotkeys") as HTMLButtonElement;
const startupSwitch = document.getElementById("startup") as HTMLButtonElement;
const focusSwitch = document.getElementById("focus-on-open") as HTMLButtonElement;
const suspendSwitch = document.getElementById("suspend-bg") as HTMLButtonElement;
const zoomOutBtn = document.getElementById("zoom-out") as HTMLButtonElement;
const zoomInBtn = document.getElementById("zoom-in") as HTMLButtonElement;
const zoomResetBtn = document.getElementById("zoom-reset") as HTMLButtonElement;
const actionsCard = document.getElementById("actions-card")!;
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

document.getElementById("close")!.addEventListener("click", () => {
  void invoke("win_close");
});
document.getElementById("open-feedback-top")!.addEventListener("click", () => {
  void invoke("show_feedback");
});
document.getElementById("open-feedback")!.addEventListener("click", () => {
  void invoke("show_feedback");
});
document.getElementById("open-github")!.addEventListener("click", () => {
  void invoke("open_external_url", { url: GITHUB_REPO_URL });
});
document.getElementById("open-config")!.addEventListener("click", () => {
  void invoke("open_config_dir");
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
void listen<string>("window-mode-changed", (ev) => windowMode.set(ev.payload));

function focusSection(sec: string) {
  if (sec === "actions") {
    document.getElementById("sec-actions")?.scrollIntoView({ behavior: "smooth", block: "start" });
  } else if (sec === "bridge") {
    document.getElementById("sec-bridge")?.scrollIntoView({ behavior: "smooth", block: "start" });
  }
}
void listen<string>("settings-focus-section", (ev) => focusSection(ev.payload));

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
    const activeBtn = slotButtons[slot];
    const otherBtn = slotButtons[slot === "toggle" ? "capture" : "toggle"];
    if (
      target &&
      (activeBtn.contains(target) || otherBtn.contains(target) || resetHotkeysBtn.contains(target))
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
    cancelRecord(false, "reset");
  }
  await enqueueHotkeyOp(async () => {
    const res = await invoke<{ hotkey: string; capture_hotkey: string; error?: string | null }>(
      "reset_default_hotkeys",
    );
    savedCombos.toggle = res.hotkey;
    savedCombos.capture = res.capture_hotkey;
    showKeys(hotkeyBtn, res.hotkey);
    showKeys(captureBtn, res.capture_hotkey);
    msg.textContent = res.error ?? "";
  });
});

// ---------------------------------------------------------------- switches

function setSwitch(el: HTMLButtonElement, checked: boolean) {
  el.setAttribute("aria-checked", String(checked));
}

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

suspendSwitch.addEventListener("click", async () => {
  const next = suspendSwitch.getAttribute("aria-checked") !== "true";
  setSwitch(suspendSwitch, next);
  await invoke("set_suspend_in_background", { enabled: next });
});

// --------------------------------------------------------------- AI actions

let actions: ActionDef[] = [];
let defaultActionId = "translate";
let expandedId: string | null = null; // "__new__" for adding a custom action

function renderActions() {
  actionsCard.replaceChildren();

  for (const item of actions) {
    const wrap = document.createElement("div");
    wrap.className = "action-item";

    const summary = document.createElement("div");
    summary.className = "action-summary";
    const title = document.createElement("div");
    title.className = "action-title";
    const b = document.createElement("b");
    b.textContent = item.name;
    title.appendChild(b);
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
      actionsMsg.textContent = "";
      expandedId = expandedId === item.id ? null : item.id;
      renderActions();
    };
    summary.addEventListener("click", toggle);
    rowOps.appendChild(editBtn);
    summary.append(title, rowOps);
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

bridgeResetBtn.addEventListener("click", async () => {
  const updated = await invoke<BridgeStatusPayload>("reset_bridge_token");
  renderBridge(updated);
  bridgeMsg.textContent = "";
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

(async () => {
  if (IS_MAC) {
    const trayBtn = document.querySelector('#hide-mode button[data-id="tray"]');
    const taskbarBtn = document.querySelector('#hide-mode button[data-id="taskbar"]');
    const startupSub = startupSwitch.closest(".row")?.querySelector(".lab span");
    if (trayBtn) trayBtn.textContent = "菜单栏";
    if (taskbarBtn) taskbarBtn.textContent = "程序坞";
    if (startupSub) startupSub.textContent = "登录后驻留菜单栏";
  }

  const [s, b] = await Promise.all([
    invoke<SettingsPayload>("get_settings"),
    invoke<BridgeStatusPayload>("get_bridge_status"),
  ]);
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
  setSwitch(startupSwitch, s.launch_at_startup);
  setSwitch(focusSwitch, s.focus_on_open);
  setSwitch(suspendSwitch, s.suspend_in_background !== false);
  actions = s.actions ?? [];
  renderActions();
  renderBridge(b);

  const errors = [s.hotkey_error, s.capture_hotkey_error].filter(Boolean);
  if (errors.length) msg.textContent = errors.join("；");
  if (s.actions_error) actionsMsg.textContent = s.actions_error;
  document.getElementById("ver")!.textContent = "v" + (await getVersion());

  if (location.hash === "#actions") {
    focusSection("actions");
  } else if (location.hash === "#bridge") {
    focusSection("bridge");
  }
})();
