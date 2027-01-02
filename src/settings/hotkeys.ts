import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { DEFAULT_HINT, NEED_MOD_MSG, RECORDING_HINT, type HotkeySlot } from "./types";
import { consumeInlineConfirm, flashButtonLabel, formatKeyLabel } from "./ui-helpers";

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta"]);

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

export function initHotkeyRecorder(msg: HTMLElement) {
  const hint = document.getElementById("hotkey-hint")!;
  const hotkeyBtn = document.getElementById("hotkey") as HTMLButtonElement;
  const captureBtn = document.getElementById("capture-hotkey") as HTMLButtonElement;
  const resetHotkeysBtn = document.getElementById("reset-hotkeys") as HTMLButtonElement;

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

  return {
    hydrateHotkeys(hotkey: string, captureHotkey: string) {
      savedCombos.toggle = hotkey;
      savedCombos.capture = captureHotkey;
      showKeys(hotkeyBtn, hotkey);
      showKeys(captureBtn, captureHotkey);
    },
    cancelIfRecording(reason: string) {
      if (recordingSlot) cancelRecord(true, reason);
    },
  };
}
