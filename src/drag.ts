import { invoke } from "@tauri-apps/api/core";

const IS_MAC = /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);

const CLICKABLE_TAGS = new Set([
  "A",
  "BUTTON",
  "INPUT",
  "SELECT",
  "TEXTAREA",
  "LABEL",
  "SUMMARY",
]);

const INTERACTIVE_ROLES = new Set([
  "button",
  "link",
  "menuitem",
  "tab",
  "checkbox",
  "radio",
  "switch",
  "option",
]);

function isClickableElement(el: HTMLElement): boolean {
  return (
    CLICKABLE_TAGS.has(el.tagName) ||
    (el.hasAttribute("contenteditable") && el.getAttribute("contenteditable") !== "false") ||
    (el.hasAttribute("tabindex") && el.getAttribute("tabindex") !== "-1") ||
    INTERACTIVE_ROLES.has(el.getAttribute("role") ?? "")
  );
}

function isDragRegion(path: EventTarget[]): boolean {
  for (const node of path) {
    if (!(node instanceof HTMLElement)) continue;
    const attr = node.getAttribute("data-tauri-drag-region");
    if (isClickableElement(node) && attr === null) return false;
    if (attr === null) continue;
    if (attr === "false") return false;
    if (attr === "deep") return true;
    if (attr === "" || attr === "true") return node === path[0];
  }
  return false;
}

/**
 * On macOS, intercept single left-button mousedown on drag regions in capture phase and
 * call our native `win_start_dragging` command (which synthesizes a LeftMouseDown fallback
 * if `NSApp.currentEvent` transitioned during cold WKWebView IPC), eliminating first-drag drops.
 */
export function initMacWindowDrag(): void {
  if (!IS_MAC) return;
  document.addEventListener(
    "mousedown",
    (e) => {
      if (e.button !== 0 || e.detail !== 1) return;
      if (!isDragRegion(e.composedPath())) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      void invoke("win_start_dragging");
    },
    true,
  );
}
