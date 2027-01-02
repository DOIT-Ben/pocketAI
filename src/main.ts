import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initMacWindowDrag } from "./drag";
import { segmented } from "./seg";
import { initWinFrame } from "./winframe";

initMacWindowDrag();
initWinFrame({ resizable: true, useDomFocus: false });

type ActionDef = {
  id: string;
  name: string;
  instruction: string;
  builtin: boolean;
  overridden: boolean;
};

type SettingsPayload = {
  theme: string;
  client: string;
  default_action: string;
  pinned: boolean;
  actions: ActionDef[];
};

type SelectionUiPayload = {
  open: boolean;
  action_id: string;
  status: string;
  is_error: boolean;
  can_copy: boolean;
  can_import: boolean;
  has_context?: boolean;
  include_context?: boolean;
  sidecar_mode?: boolean;
  source?: string | null;
  actions?: ActionDef[] | null;
};

function applyThemeAttr(mode: string) {
  if (mode === "light" || mode === "dark") {
    document.documentElement.dataset.theme = mode;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

const seg = segmented(document.getElementById("seg")!, (id) => {
  void invoke("set_client", { id });
});

const pin = document.getElementById("pin")!;
function renderPin(on: boolean) {
  pin.classList.toggle("on", on);
  pin.setAttribute("aria-pressed", String(on));
}

// Synchronously hydrate theme, active client pill, and pin icon before first paint.
const boot = (
  window as unknown as {
    __POCKETAI_BOOT__?: { theme?: string; client?: string; pinned?: boolean };
  }
).__POCKETAI_BOOT__;
if (boot) {
  if (boot.theme) applyThemeAttr(boot.theme);
  if (boot.client) seg.set(boot.client);
  if (typeof boot.pinned === "boolean") renderPin(boot.pinned);
}

const toggleActionsBtn = document.getElementById("toggle-actions")!;
function renderActionsOpen(open: boolean) {
  toggleActionsBtn.classList.toggle("on", open);
  toggleActionsBtn.setAttribute("aria-pressed", String(open));
  actionBar.classList.toggle("open", open);
}

const actionBar = document.getElementById("actionbar")!;
const chipsEl = document.getElementById("action-chips")!;
const statusEl = document.getElementById("action-status")!;
const contextBtn = document.getElementById("action-context") as HTMLButtonElement;
const sidecarBtn = document.getElementById("action-sidecar") as HTMLButtonElement;
const copyBtn = document.getElementById("action-copy") as HTMLButtonElement;
const importBtn = document.getElementById("action-import") as HTMLButtonElement;
const manageBtn = document.getElementById("action-manage") as HTMLButtonElement;

let activeActionId = "translate";
const chipButtons = new Map<string, HTMLButtonElement>();

function setActiveChip(selectedId: string) {
  activeActionId = selectedId;
  for (const [id, btn] of chipButtons) {
    btn.setAttribute("aria-pressed", String(id === selectedId));
  }
}

function renderChips(actions: ActionDef[], selectedId: string) {
  activeActionId = selectedId;
  chipButtons.clear();
  chipsEl.replaceChildren(
    ...actions.map((a) => {
      const btn = document.createElement("button");
      btn.className = "chip";
      btn.textContent = a.name;
      btn.title = a.instruction;
      btn.setAttribute("aria-pressed", String(a.id === selectedId));
      btn.addEventListener("click", () => {
        setActiveChip(a.id);
        void invoke("select_action", { id: a.id });
      });
      chipButtons.set(a.id, btn);
      return btn;
    }),
  );
}

chipsEl.addEventListener(
  "wheel",
  (e) => {
    if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      chipsEl.scrollLeft += e.deltaY;
      e.preventDefault();
    }
  },
  { passive: false },
);

void invoke<SettingsPayload>("get_settings").then((s) => {
  applyThemeAttr(s.theme);
  seg.set(s.client);
  renderPin(!!s.pinned);
  if (s.default_action) activeActionId = s.default_action;
  if (s.actions) renderChips(s.actions, activeActionId);
});

void listen<string>("theme-changed", (ev) => applyThemeAttr(ev.payload));

void listen<string>("client-changed", (ev) => {
  seg.set(ev.payload, true);
});

void listen<boolean>("pin-changed", (ev) => {
  renderPin(Boolean(ev.payload));
});

void listen<ActionDef[]>("actions-changed", (ev) => {
  renderChips(ev.payload, activeActionId);
});

void listen<string>("default-action-changed", (ev) => {
  setActiveChip(ev.payload);
});

void listen<SelectionUiPayload>("selection-state", (ev) => {
  const p = ev.payload;
  renderActionsOpen(p.open);
  if (p.actions) {
    renderChips(p.actions, p.action_id);
  } else {
    setActiveChip(p.action_id);
  }
  statusEl.textContent = p.status;
  statusEl.title = p.status;
  statusEl.classList.toggle("err", p.is_error);
  const hasCtx = !!p.has_context;
  const inSidecar = !!p.sidecar_mode;
  const bridgePills = hasCtx || inSidecar;
  actionBar.classList.toggle("bridge-mode", bridgePills);
  actionBar.title = p.status || "";
  statusEl.hidden = bridgePills && !p.is_error;
  contextBtn.hidden = !hasCtx;
  contextBtn.setAttribute("aria-pressed", String(!!p.include_context));
  sidecarBtn.hidden = !inSidecar;
  manageBtn.hidden = bridgePills && !p.is_error;
  copyBtn.hidden = !p.can_copy;
  importBtn.hidden = !p.can_import;
});

toggleActionsBtn.addEventListener("click", () => {
  void invoke("toggle_actionbar");
});

contextBtn.addEventListener("click", () => {
  void invoke("toggle_selection_context");
});

sidecarBtn.addEventListener("click", () => {
  void invoke("exit_sidecar_mode");
});

copyBtn.addEventListener("click", async () => {
  try {
    await invoke("copy_selection_prompt");
    statusEl.textContent = "已复制，可粘贴发送";
    statusEl.classList.remove("err");
  } catch (err) {
    statusEl.textContent = String(err);
    statusEl.classList.add("err");
  }
});

importBtn.addEventListener("click", () => {
  void invoke("import_clipboard_selection");
});

document.getElementById("action-manage")!.addEventListener("click", () => {
  void invoke("show_settings_section", { section: "actions" });
});

document.getElementById("action-close")!.addEventListener("click", () => {
  void invoke("dismiss_actionbar");
});

pin.addEventListener("click", async () => {
  const on = await invoke<boolean>("toggle_pin");
  renderPin(on);
});

type UpdateCheckPayload = {
  latest_version: string;
  has_update: boolean;
};

const settingsBtn = document.getElementById("settings") as HTMLButtonElement;
let updateAvailableVersion: string | null = null;

function applyUpdateBadge(info: UpdateCheckPayload | null) {
  if (info && info.has_update) {
    updateAvailableVersion = info.latest_version;
    settingsBtn.classList.add("has-update");
    settingsBtn.title = `发现新版本 v${info.latest_version}，点击查看更新`;
  } else {
    updateAvailableVersion = null;
    settingsBtn.classList.remove("has-update");
    settingsBtn.title = "设置";
  }
}

void invoke<UpdateCheckPayload | null>("get_cached_update").then(applyUpdateBadge);
void listen<UpdateCheckPayload>("update-available", (ev) => applyUpdateBadge(ev.payload));

document.getElementById("reload")!.addEventListener("click", () => {
  void invoke("reload_client");
});
// Build the settings window hidden while the pointer dwells on the gear, so the click feels instant.
let prewarmTimer: number | undefined;
let lastPrewarm = 0;
settingsBtn.addEventListener("pointerenter", () => {
  window.clearTimeout(prewarmTimer);
  prewarmTimer = window.setTimeout(() => {
    const now = Date.now();
    if (now - lastPrewarm < 6000) return;
    lastPrewarm = now;
    void invoke("prewarm_settings");
  }, 120);
});
settingsBtn.addEventListener("pointerleave", () => window.clearTimeout(prewarmTimer));

settingsBtn.addEventListener("click", () => {
  if (updateAvailableVersion) {
    void invoke("show_settings_section", { section: "about" });
  } else {
    void invoke("show_settings");
  }
});
document.getElementById("min")!.addEventListener("click", () => {
  void invoke("win_minimize");
});
document.getElementById("close")!.addEventListener("click", () => {
  void invoke("win_close");
});
