export type ActionDef = {
  id: string;
  name: string;
  instruction: string;
  builtin: boolean;
  overridden: boolean;
};

export type SettingsPayload = {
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

export type UpdateCheckResult = {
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

export type UpdateDownloadProgress = {
  downloaded: number;
  total: number;
  percent: number;
};

export type BridgeStatusPayload = {
  enabled: boolean;
  running: boolean;
  port: number;
  url: string;
  token: string;
  allow_silent_complete: boolean;
  ollama_url: string;
  ollama_model: string;
};

export type RunningAppEntry = {
  process_name: string;
  display_name: string;
};

export type HotkeySlot = "toggle" | "capture";

export type SettingsWakePayload = {
  version: string;
  settings: SettingsPayload;
  bridge: BridgeStatusPayload;
  cached_update: UpdateCheckResult | null;
  focus_section?: string | null;
  need_ack?: boolean;
};

export const DEFAULT_HINT = "";
export const RECORDING_HINT = "";
export const GITHUB_REPO_URL = "https://github.com/DOIT-Ben/pocketAI";
export const GITHUB_RELEASES_URL = `${GITHUB_REPO_URL}/releases`;
export const GITHUB_ISSUES_URL = `${GITHUB_REPO_URL}/issues`;
export const GITHUB_DISCUSSIONS_URL = `${GITHUB_REPO_URL}/discussions`;
export const GITHUB_README_URL = `${GITHUB_REPO_URL}#readme`;
export const GITHUB_LICENSE_URL = `${GITHUB_REPO_URL}/blob/main/LICENSE`;
export const IS_MAC = /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
export const NEED_MOD_MSG = IS_MAC
  ? "请至少带一个 ⌘ / ⌥ / ⌃ / ⇧ 修饰键"
  : "请至少带一个 Ctrl / Alt / Shift 修饰键";

export const SECTION_IDS: Record<string, string> = {
  appearance: "sec-appearance",
  hotkeys: "sec-hotkeys",
  quickbar: "sec-quickbar",
  general: "sec-general",
  actions: "sec-actions",
  bridge: "sec-bridge",
};
