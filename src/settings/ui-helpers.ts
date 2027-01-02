import { IS_MAC } from "./types";

export function formatKeyLabel(key: string): string {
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

export function applyThemeAttr(mode: string) {
  if (mode === "light" || mode === "dark") {
    document.documentElement.dataset.theme = mode;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

export function setSwitch(el: HTMLButtonElement, checked: boolean) {
  el.setAttribute("aria-checked", String(checked));
}

export function bindCardButton(id: string, action: () => void) {
  const el = document.getElementById(id)!;
  el.addEventListener("click", action);
  el.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter" || ev.key === " ") {
      ev.preventDefault();
      action();
    }
  });
}

type ArmedInlineConfirm = {
  btn: HTMLButtonElement;
  idleLabel: string;
  timer: number;
};

let armedInlineConfirm: ArmedInlineConfirm | null = null;

export function disarmInlineConfirm() {
  if (!armedInlineConfirm) return;
  const cur = armedInlineConfirm;
  armedInlineConfirm = null;
  window.clearTimeout(cur.timer);
  if (cur.btn.isConnected) {
    cur.btn.textContent = cur.idleLabel;
    cur.btn.classList.remove("danger-confirm");
  }
}

export function handleOutsideInlineConfirmClick(target: Node | null) {
  if (armedInlineConfirm && !(target && armedInlineConfirm.btn.contains(target))) {
    disarmInlineConfirm();
  }
}

/**
 * Lightweight two-step inline confirmation for destructive/reset actions.
 * Returns `true` only on the second click while armed; first click arms and auto-reverts.
 */
export function consumeInlineConfirm(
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

export function flashButtonLabel(
  btn: HTMLButtonElement,
  tempLabel: string,
  idleLabel: string,
  ms = 1200,
) {
  btn.textContent = tempLabel;
  window.setTimeout(() => {
    if (btn.isConnected && armedInlineConfirm?.btn !== btn) {
      btn.textContent = idleLabel;
    }
  }, ms);
}
