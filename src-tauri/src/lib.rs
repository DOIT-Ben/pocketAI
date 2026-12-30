use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use std::{fs, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::WebviewBuilder;
use tauri::window::{Color, WindowBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalSize, Position, Rect, Size,
    State, Theme, Url, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

mod actions;
mod bridge;
mod clients;
mod feedback;
#[cfg(windows)]
mod keycap;
mod memory;
mod placement;
mod selection;
mod startup;

#[cfg(windows)]
const TITLEBAR_H: f64 = 44.0;
#[cfg(not(windows))]
const TITLEBAR_H: f64 = 40.0;
const ACTIONBAR_H: f64 = 40.0;
#[cfg(windows)]
const RESIZE_INSET: f64 = 4.0;
#[cfg(not(windows))]
const RESIZE_INSET: f64 = 0.0;
const WIN_W: f64 = 440.0;
const WIN_H: f64 = 720.0;
const READING_W: f64 = 760.0;
const READING_H: f64 = 780.0;
const HIDE_SUSPEND_DELAY_SECS: u64 = 30;
const SWITCH_SUSPEND_DELAY_SECS: u64 = 15;

static ACTION_BAR_OPEN: AtomicBool = AtomicBool::new(false);
static ACTIVE_SIDECAR: AtomicBool = AtomicBool::new(false);
static PROGRAMMATIC_RESIZE_GEN: AtomicU64 = AtomicU64::new(0);
static VISIBILITY_GEN: AtomicU64 = AtomicU64::new(0);
static BOUNDS_SAVE_GEN: AtomicU64 = AtomicU64::new(0);
static FOCUS_GEN: AtomicU64 = AtomicU64::new(0);
static SETTINGS_IO_LOCK: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type LayoutKey = (u32, u32, u32, u32);

#[derive(Clone, Copy, Debug, Default)]
struct ClientRuntime {
    visible: bool,
    low_mem: bool,
    suspended: bool,
    zoom_percent: u32,
    suspend_gen: u64,
    layout_key: Option<LayoutKey>,
}

#[derive(Default)]
struct RuntimeCache {
    ui_layout: Option<LayoutKey>,
    clients: [ClientRuntime; 4],
    sidecars: [ClientRuntime; 4],
}

fn client_index(id: &str) -> usize {
    clients::ALL.iter().position(|c| c.id == id).unwrap_or(0)
}

fn encode_layout_key(x: f64, y: f64, w: f64, h: f64) -> LayoutKey {
    (
        (x.max(0.0) * 2.0).round() as u32,
        (y.max(0.0) * 2.0).round() as u32,
        (w.max(0.0) * 2.0).round() as u32,
        (h.max(0.0) * 2.0).round() as u32,
    )
}

// ---------------------------------------------------------------- settings

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    theme: String,               // system | light | dark
    hotkey: String,              // e.g. "Ctrl+Space"
    capture_hotkey: String,      // e.g. "Ctrl+Shift+D"
    client: String,              // last used client id
    default_action: String,      // last used action id
    pinned: bool,                // always on top
    focus_on_open: bool,         // auto focus composer on wake
    zoom_percent: u32,           // 70..=150
    window_mode: String,         // custom | compact | reading
    opacity_percent: u8,         // 100 | 85 | 70
    hide_to_tray: bool,          // true: hide to tray, false: minimize to taskbar
    suspend_in_background: bool, // true: lower memory & suspend when hidden/inactive
    feedback_contact: String,    // remembered optional feedback contact
    bounds: Option<placement::SavedBounds>,
}

impl Default for Settings {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        let (hotkey, capture_hotkey) = ("Alt+Space".into(), "Alt+Shift+D".into());
        #[cfg(not(target_os = "macos"))]
        let (hotkey, capture_hotkey) = ("Ctrl+Space".into(), "Ctrl+Shift+D".into());

        Settings {
            theme: "system".into(),
            hotkey,
            capture_hotkey,
            client: "deepseek".into(),
            default_action: "translate".into(),
            pinned: false,
            focus_on_open: true,
            zoom_percent: 100,
            window_mode: "custom".into(),
            opacity_percent: 100,
            hide_to_tray: true,
            suspend_in_background: true,
            feedback_contact: String::new(),
            bounds: None,
        }
    }
}

#[derive(Serialize, Clone)]
struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    hotkey_error: Option<String>,
    capture_hotkey_error: Option<String>,
    launch_at_startup: bool,
    actions: Vec<actions::ActionDef>,
    actions_error: Option<String>,
}

#[derive(Default)]
struct SelectionState {
    selected_text: Option<String>,
    context_text: Option<String>,
    include_context: bool,
    custom_instruction: Option<String>,
    custom_action_name: Option<String>,
    sidecar_mode: bool,
    source: Option<String>,
    action_id: String,
    last_owned_prompt: Option<String>,
    last_prefix_instruction: Option<String>,
    version: u64,
}

#[derive(Serialize, Clone)]
struct SelectionUiPayload {
    open: bool,
    action_id: String,
    status: String,
    is_error: bool,
    can_copy: bool,
    can_import: bool,
    has_context: bool,
    include_context: bool,
    sidecar_mode: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    actions: Option<Vec<actions::ActionDef>>,
}

struct AppState {
    settings: Mutex<Settings>,
    actions: Mutex<actions::ActionCatalog>,
    selection: Mutex<SelectionState>,
    runtime: Mutex<RuntimeCache>,
    bridge: Arc<bridge::BridgeShared>,
    hotkey_paused: AtomicBool,
    startup_hotkey_error: Mutex<Option<String>>,
    startup_capture_error: Mutex<Option<String>>,
}

fn config_dir(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("POCKETAI_CONFIG_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    app.path().app_config_dir().ok()
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    config_dir(app).map(|d| d.join("settings.json"))
}

fn actions_path(app: &AppHandle) -> Option<PathBuf> {
    config_dir(app).map(|d| d.join("actions.json"))
}

fn load_settings_from_path(path: &Path) -> Settings {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .map(|p| load_settings_from_path(&p))
        .unwrap_or_default()
}

fn save_settings_to_path(path: &Path, s: &Settings) {
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _io = lock(&SETTINGS_IO_LOCK);
        let _ = actions::atomic_write_bytes(path, t.as_bytes());
    }
}

fn save_settings(app: &AppHandle, s: &Settings) {
    if let Some(p) = settings_path(app) {
        save_settings_to_path(&p, s);
    }
}

fn theme_of(mode: &str) -> Option<Theme> {
    match mode {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

fn surface_color_for(theme: Theme) -> Color {
    match theme {
        Theme::Dark => Color(20, 20, 21, 255),
        _ => Color(255, 255, 255, 255),
    }
}

fn sync_window_bg(window: &Window, mode: &str) {
    let resolved = theme_of(mode).unwrap_or_else(|| window.theme().unwrap_or(Theme::Light));
    let _ = window.set_background_color(Some(surface_color_for(resolved)));
}

// ---------------------------------------------------------------- hotkeys

fn unregister_all_hotkeys(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (toggle, capture) = {
        let s = state.settings.lock().unwrap();
        (s.hotkey.clone(), s.capture_hotkey.clone())
    };
    let gs = app.global_shortcut();
    if let Ok(sc) = toggle.parse::<Shortcut>() {
        let _ = gs.unregister(sc);
    }
    if let Ok(sc) = capture.parse::<Shortcut>() {
        let _ = gs.unregister(sc);
    }
}

fn register_all_hotkeys(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (toggle, capture) = {
        let s = state.settings.lock().unwrap();
        (s.hotkey.clone(), s.capture_hotkey.clone())
    };
    let gs = app.global_shortcut();

    let toggle_err = match toggle.parse::<Shortcut>() {
        Ok(sc) => {
            if gs.register(sc).is_err() {
                Some(format!("唤起快捷键 {toggle} 已被其他程序占用，请重新录入"))
            } else {
                None
            }
        }
        Err(_) => Some(format!("唤起快捷键 {toggle} 无效，请重新录入")),
    };
    *state.startup_hotkey_error.lock().unwrap() = toggle_err;

    let capture_err = if capture.trim().is_empty() {
        None
    } else {
        match capture.parse::<Shortcut>() {
            Ok(sc) => {
                if gs.register(sc).is_err() {
                    Some(format!("取词快捷键 {capture} 已被其他程序占用，请重新录入"))
                } else {
                    None
                }
            }
            Err(_) => Some(format!("取词快捷键 {capture} 无效，请重新录入")),
        }
    };
    *state.startup_capture_error.lock().unwrap() = capture_err;
}

fn resume_paused_hotkeys(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.hotkey_paused.swap(false, Ordering::SeqCst) {
        register_all_hotkeys(app);
    }
}

// ------------------------------------------------------------------ layout

fn logical_size(window: &Window) -> (f64, f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let s = window
        .inner_size()
        .unwrap_or(PhysicalSize::new((WIN_W * scale) as u32, (WIN_H * scale) as u32));
    (s.width as f64 / scale, s.height as f64 / scale)
}

fn current_inset(window: &Window) -> f64 {
    if window.is_maximized().unwrap_or(false) {
        0.0
    } else {
        RESIZE_INSET
    }
}

fn top_chrome_height() -> f64 {
    TITLEBAR_H
        + if ACTION_BAR_OPEN.load(Ordering::SeqCst) {
            ACTIONBAR_H
        } else {
            0.0
        }
}

fn active_webview_label(client_id: &str) -> String {
    if ACTIVE_SIDECAR.load(Ordering::SeqCst) {
        format!("sidecar-{client_id}")
    } else {
        format!("site-{client_id}")
    }
}

fn layout(app: &AppHandle, window: &Window) {
    let (w, h) = logical_size(window);
    let inset = current_inset(window);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let ui_h = (top_h - inset).max(0.0);
    let site_h = (h - top_h - inset).max(0.0);
    let ui_key = encode_layout_key(inset, inset, inner_w, ui_h);
    let site_key = encode_layout_key(inset, top_h, inner_w, site_h);

    let state = app.state::<AppState>();
    let active_id = lock(&state.settings).client.clone();
    let active_idx = client_index(&active_id);
    let in_sidecar = ACTIVE_SIDECAR.load(Ordering::SeqCst);

    let (need_ui, need_site) = {
        let mut rt = lock(&state.runtime);
        let need_ui = rt.ui_layout != Some(ui_key);
        if need_ui {
            rt.ui_layout = Some(ui_key);
        }
        let slot = if in_sidecar {
            &mut rt.sidecars[active_idx]
        } else {
            &mut rt.clients[active_idx]
        };
        let need_site = slot.layout_key != Some(site_key);
        if need_site {
            slot.layout_key = Some(site_key);
        }
        (need_ui, need_site)
    };

    if need_ui && let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_bounds(Rect {
            position: Position::Logical(LogicalPosition::new(inset, inset)),
            size: Size::Logical(LogicalSize::new(inner_w, ui_h)),
        });
    }
    // Only resize the currently active webview; hidden/suspended webviews sync lazily on switch.
    let target_label = active_webview_label(&active_id);
    if need_site && let Some(site) = app.get_webview(&target_label) {
        let _ = site.set_bounds(Rect {
            position: Position::Logical(LogicalPosition::new(inset, top_h)),
            size: Size::Logical(LogicalSize::new(inner_w, site_h)),
        });
    }
}

fn schedule_focus_composer(app: &AppHandle, client_id: String) {
    let should_focus = app.state::<AppState>().settings.lock().unwrap().focus_on_open;
    if !should_focus {
        return;
    }
    let my_gen = FOCUS_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let client = clients::find_or_default(&client_id);
        let label = active_webview_label(client.id);
        if let Some(v) = app.get_webview(&label) {
            let _ = v.set_focus();
        }
        let script = clients::focus_composer_script(client);
        for attempt in 0..3 {
            let delay = if attempt == 0 { 100 } else { 180 };
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if FOCUS_GEN.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let Some(w) = app.get_window("main") else { return };
            if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
                return;
            }
            let active = app.state::<AppState>().settings.lock().unwrap().client.clone();
            if active != client.id {
                return;
            }
            let cur_label = active_webview_label(client.id);
            let Some(v) = app.get_webview(&cur_label) else { return };
            match memory::eval_script_result(&v, script.clone()).await {
                Ok(res) if matches!(res.as_str(), "focused" | "occupied" | "wrong-host") => return,
                _ => {}
            }
        }
    });
}

fn schedule_hide_suspend(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !lock(&state.settings).suspend_in_background {
        return;
    }
    let my_gen = VISIBILITY_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    for (idx, client) in clients::ALL.iter().enumerate() {
        let should_lower = {
            let mut rt = lock(&state.runtime);
            if !rt.clients[idx].low_mem {
                rt.clients[idx].low_mem = true;
                true
            } else {
                false
            }
        };
        if should_lower && let Some(v) = app.get_webview(&format!("site-{}", client.id)) {
            memory::set_memory_low(&v, true);
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(HIDE_SUSPEND_DELAY_SECS)).await;
        if VISIBILITY_GEN.load(Ordering::SeqCst) != my_gen {
            return;
        }
        let state = app.state::<AppState>();
        if !lock(&state.settings).suspend_in_background {
            return;
        }
        let Some(w) = app.get_window("main") else { return };
        let hidden = !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false);
        if !hidden {
            return;
        }
        for (idx, client) in clients::ALL.iter().enumerate() {
            let need_suspend = {
                let mut rt = lock(&state.runtime);
                if !rt.clients[idx].suspended {
                    rt.clients[idx].suspended = true;
                    rt.clients[idx].low_mem = true;
                    true
                } else {
                    false
                }
            };
            if need_suspend && let Some(v) = app.get_webview(&format!("site-{}", client.id)) {
                memory::try_suspend(&v);
            }
        }
    });
}

fn schedule_inactive_client_suspend(app: &AppHandle, inactive_idx: usize, inactive_id: String) {
    let state = app.state::<AppState>();
    if !lock(&state.settings).suspend_in_background {
        return;
    }
    let my_gen = {
        let mut rt = lock(&state.runtime);
        if rt.clients[inactive_idx].suspended {
            return;
        }
        rt.clients[inactive_idx].suspend_gen += 1;
        rt.clients[inactive_idx].suspend_gen
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(SWITCH_SUSPEND_DELAY_SECS)).await;
        let state = app.state::<AppState>();
        let (active, suspend_on) = {
            let s = lock(&state.settings);
            (s.client.clone(), s.suspend_in_background)
        };
        if !suspend_on || active == inactive_id {
            return;
        }
        let should_suspend = {
            let mut rt = lock(&state.runtime);
            let slot = &mut rt.clients[inactive_idx];
            if slot.suspend_gen == my_gen && !slot.suspended {
                slot.suspended = true;
                slot.low_mem = true;
                true
            } else {
                false
            }
        };
        if should_suspend && let Some(v) = app.get_webview(&format!("site-{inactive_id}")) {
            memory::try_suspend(&v);
        }
    });
}

fn schedule_bounds_save(app: &AppHandle, mark_custom_mode: bool) {
    let my_gen = BOUNDS_SAVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if BOUNDS_SAVE_GEN.load(Ordering::SeqCst) != my_gen {
            return;
        }
        let Some(w) = app.get_window("main") else { return };
        if !w.is_visible().unwrap_or(false) {
            return;
        }
        if let Some(bounds) = placement::capture_bounds(&w) {
            let mut mode_changed = false;
            let snapshot = {
                let state = app.state::<AppState>();
                let mut s = lock(&state.settings);
                let mut dirty = false;
                if s.bounds != Some(bounds) {
                    s.bounds = Some(bounds);
                    dirty = true;
                }
                if mark_custom_mode
                    && PROGRAMMATIC_RESIZE_GEN.load(Ordering::SeqCst) == 0
                    && s.window_mode != "custom"
                {
                    s.window_mode = "custom".into();
                    dirty = true;
                    mode_changed = true;
                }
                if dirty { Some(s.clone()) } else { None }
            };
            if let Some(s) = snapshot {
                save_settings(&app, &s);
            }
            if mode_changed {
                let _ = app.emit_to("settings", "window-mode-changed", "custom");
            }
        }
    });
}

/// Each client gets its own webview, created lazily and kept alive, so
/// switching clients never reloads a page or loses a draft.
fn show_client(app: &AppHandle, window: &Window, id: &str) -> Result<(), String> {
    ACTIVE_SIDECAR.store(false, Ordering::SeqCst);
    hide_all_sidecars(app);
    let target = clients::find(id).ok_or_else(|| format!("unknown client: {id}"))?;
    let target_idx = client_index(target.id);
    let label = format!("site-{}", target.id);
    let state = app.state::<AppState>();
    let (zoom_percent, suspend_bg) = {
        let s = lock(&state.settings);
        (s.zoom_percent.clamp(70, 150), s.suspend_in_background)
    };
    let (w, h) = logical_size(window);
    let inset = current_inset(window);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let site_h = (h - top_h - inset).max(0.0);
    let site_key = encode_layout_key(inset, top_h, inner_w, site_h);

    let mut just_created = false;
    if app.get_webview(&label).is_none() {
        let url = Url::parse(target.home).map_err(|e| e.to_string())?;
        let created = window
            .add_child(
                WebviewBuilder::new(&label, WebviewUrl::External(url))
                    .zoom_hotkeys_enabled(true),
                LogicalPosition::new(inset, top_h),
                LogicalSize::new(inner_w, site_h),
            )
            .map_err(|e| e.to_string())?;
        memory::init_webview_zoom(&created, zoom_percent);
        let mut rt = lock(&state.runtime);
        let slot = &mut rt.clients[target_idx];
        slot.visible = true;
        slot.low_mem = false;
        slot.suspended = false;
        slot.zoom_percent = zoom_percent;
        slot.layout_key = Some(site_key);
        slot.suspend_gen += 1;
        just_created = true;
    }

    for (idx, c) in clients::ALL.iter().enumerate() {
        if idx == target_idx {
            if just_created {
                continue;
            }
            let (need_resume, need_zoom, need_layout, need_show) = {
                let mut rt = lock(&state.runtime);
                let slot = &mut rt.clients[idx];
                slot.suspend_gen += 1;
                let need_resume = slot.suspended || slot.low_mem;
                let need_zoom = slot.zoom_percent != zoom_percent;
                let need_layout = slot.layout_key != Some(site_key);
                let need_show = !slot.visible;
                slot.suspended = false;
                slot.low_mem = false;
                slot.visible = true;
                slot.zoom_percent = zoom_percent;
                slot.layout_key = Some(site_key);
                (need_resume, need_zoom, need_layout, need_show)
            };
            if let Some(v) = app.get_webview(&label) {
                if need_resume {
                    memory::resume(&v);
                }
                if need_layout {
                    let _ = v.set_bounds(Rect {
                        position: Position::Logical(LogicalPosition::new(inset, top_h)),
                        size: Size::Logical(LogicalSize::new(inner_w, site_h)),
                    });
                }
                if need_zoom {
                    memory::set_zoom(&v, zoom_percent);
                }
                if need_show {
                    let _ = v.show();
                }
            }
        } else {
            let (was_visible, need_low) = {
                let mut rt = lock(&state.runtime);
                let slot = &mut rt.clients[idx];
                let was_visible = slot.visible;
                let need_low = suspend_bg && was_visible && !slot.low_mem;
                if was_visible {
                    slot.visible = false;
                    if suspend_bg {
                        slot.low_mem = true;
                    }
                }
                (was_visible, need_low)
            };
            if was_visible && let Some(v) = app.get_webview(&format!("site-{}", c.id)) {
                let _ = v.hide();
                if need_low {
                    memory::set_memory_low(&v, true);
                }
                if suspend_bg {
                    schedule_inactive_client_suspend(app, idx, c.id.to_string());
                }
            }
        }
    }
    Ok(())
}

fn hide_all_sidecars(app: &AppHandle) {
    let state = app.state::<AppState>();
    for (idx, c) in clients::ALL.iter().enumerate() {
        let was_visible = {
            let mut rt = lock(&state.runtime);
            let slot = &mut rt.sidecars[idx];
            let was = slot.visible;
            slot.visible = false;
            was
        };
        if was_visible && let Some(v) = app.get_webview(&format!("sidecar-{}", c.id)) {
            let _ = v.hide();
            memory::set_memory_low(&v, true);
        }
    }
}

/// Isolated zero-pollution sidecar webview sharing WebView2 login cookies while
/// leaving the user's main `site-*` conversation and draft completely untouched.
fn show_sidecar(
    app: &AppHandle,
    window: &Window,
    id: &str,
    fresh: bool,
    target_url: Option<&str>,
) -> Result<(), String> {
    let target = clients::find(id).ok_or_else(|| format!("unknown client: {id}"))?;
    let target_idx = client_index(target.id);
    let label = format!("sidecar-{}", target.id);
    let initial_url_str = target_url.unwrap_or(target.home);
    let state = app.state::<AppState>();
    let zoom_percent = lock(&state.settings).zoom_percent.clamp(70, 150);
    let (w, h) = logical_size(window);
    let inset = current_inset(window);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let site_h = (h - top_h - inset).max(0.0);
    let site_key = encode_layout_key(inset, top_h, inner_w, site_h);

    // Hide all main `site-*` tabs without disturbing their drafts or DOM.
    for (idx, c) in clients::ALL.iter().enumerate() {
        let was_visible = {
            let mut rt = lock(&state.runtime);
            let was = rt.clients[idx].visible;
            rt.clients[idx].visible = false;
            was
        };
        if was_visible && let Some(v) = app.get_webview(&format!("site-{}", c.id)) {
            let _ = v.hide();
        }
    }
    // Hide other sidecar tabs.
    for (idx, c) in clients::ALL.iter().enumerate() {
        if idx == target_idx {
            continue;
        }
        let was_visible = {
            let mut rt = lock(&state.runtime);
            let was = rt.sidecars[idx].visible;
            rt.sidecars[idx].visible = false;
            was
        };
        if was_visible && let Some(v) = app.get_webview(&format!("sidecar-{}", c.id)) {
            let _ = v.hide();
        }
    }

    let mut just_created = false;
    if app.get_webview(&label).is_none() {
        let url = Url::parse(initial_url_str).map_err(|e| e.to_string())?;
        let created = window
            .add_child(
                WebviewBuilder::new(&label, WebviewUrl::External(url))
                    .zoom_hotkeys_enabled(true),
                LogicalPosition::new(inset, top_h),
                LogicalSize::new(inner_w, site_h),
            )
            .map_err(|e| e.to_string())?;
        memory::init_webview_zoom(&created, zoom_percent);
        let mut rt = lock(&state.runtime);
        let slot = &mut rt.sidecars[target_idx];
        slot.visible = true;
        slot.low_mem = false;
        slot.suspended = false;
        slot.zoom_percent = zoom_percent;
        slot.layout_key = Some(site_key);
        just_created = true;
    }

    ACTIVE_SIDECAR.store(true, Ordering::SeqCst);

    if !just_created && let Some(v) = app.get_webview(&label) {
        let (need_resume, need_zoom, need_layout, need_show) = {
            let mut rt = lock(&state.runtime);
            let slot = &mut rt.sidecars[target_idx];
            let need_resume = slot.suspended || slot.low_mem;
            let need_zoom = slot.zoom_percent != zoom_percent;
            let need_layout = slot.layout_key != Some(site_key);
            let need_show = !slot.visible;
            slot.suspended = false;
            slot.low_mem = false;
            slot.visible = true;
            slot.zoom_percent = zoom_percent;
            slot.layout_key = Some(site_key);
            (need_resume, need_zoom, need_layout, need_show)
        };
        if need_resume {
            memory::resume(&v);
        }
        if let Some(u) = target_url {
            if let Ok(url) = Url::parse(u) {
                let _ = v.navigate(url);
            }
        } else if fresh && let Ok(url) = Url::parse(target.home) {
            let _ = v.navigate(url);
        }
        if need_layout {
            let _ = v.set_bounds(Rect {
                position: Position::Logical(LogicalPosition::new(inset, top_h)),
                size: Size::Logical(LogicalSize::new(inner_w, site_h)),
            });
        }
        if need_zoom {
            memory::set_zoom(&v, zoom_percent);
        }
        if need_show {
            let _ = v.show();
        }
    }
    Ok(())
}

// --------------------------------------------------- selection & actionbar

fn emit_selection_ui(
    app: &AppHandle,
    open: bool,
    status: impl Into<String>,
    is_error: bool,
    can_copy: bool,
    can_import: bool,
) {
    let state = app.state::<AppState>();
    let (action_id, has_context, include_context, sidecar_mode, source) = {
        let sel = lock(&state.selection);
        (
            sel.action_id.clone(),
            sel.context_text.as_deref().is_some_and(|c| !c.is_empty()),
            sel.include_context,
            sel.sidecar_mode,
            sel.source.clone(),
        )
    };
    let payload = SelectionUiPayload {
        open,
        action_id,
        status: status.into(),
        is_error,
        can_copy,
        can_import,
        has_context,
        include_context,
        sidecar_mode,
        source,
        actions: None,
    };
    let _ = app.emit_to("ui", "selection-state", payload);
}

fn close_actionbar_internal(app: &AppHandle) {
    let was_open = ACTION_BAR_OPEN.swap(false, Ordering::SeqCst);
    let was_sidecar = ACTIVE_SIDECAR.swap(false, Ordering::SeqCst);
    {
        let state = app.state::<AppState>();
        let mut sel = lock(&state.selection);
        sel.version += 1;
        sel.selected_text = None;
        sel.context_text = None;
        sel.include_context = false;
        sel.custom_instruction = None;
        sel.custom_action_name = None;
        sel.sidecar_mode = false;
        sel.source = None;
        sel.last_owned_prompt = None;
        sel.last_prefix_instruction = None;
    }
    if was_sidecar
        && let Some(w) = app.get_window("main")
    {
        let active_id = lock(&app.state::<AppState>().settings).client.clone();
        let _ = show_client(app, &w, &active_id);
    }
    if (was_open || was_sidecar)
        && let Some(w) = app.get_window("main")
    {
        layout(app, &w);
    }
    emit_selection_ui(app, false, "", false, false, false);
}

fn trigger_capture_selection(app: &AppHandle) {
    let app = app.clone();
    let cursor_mon = placement::cursor_monitor(&app);
    tauri::async_runtime::spawn(async move {
        let outcome = selection::capture_from_foreground().await;
        present_selection(app, outcome, cursor_mon).await;
    });
}

async fn present_selection(
    app: AppHandle,
    outcome: selection::SelectionOutcome,
    cursor_mon: Option<placement::MonitorInfo>,
) {
    let version = {
        let state = app.state::<AppState>();
        let default_action = state.settings.lock().unwrap().default_action.clone();
        let resolved_action = state.actions.lock().unwrap().find(&default_action).id;
        let mut sel = state.selection.lock().unwrap();
        sel.version += 1;
        sel.selected_text = outcome.text.clone();
        sel.context_text = None;
        sel.include_context = false;
        sel.custom_instruction = None;
        sel.custom_action_name = None;
        sel.source = None;
        sel.action_id = resolved_action;
        sel.last_owned_prompt = None;
        sel.last_prefix_instruction = None;
        sel.version
    };

    ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
    show_main(&app, cursor_mon);

    match outcome.text {
        Some(text) => {
            let chars = text.chars().count();
            let via = if outcome.method.is_empty() {
                String::new()
            } else {
                format!("（{}）", outcome.method)
            };
            emit_selection_ui(
                &app,
                true,
                format!("已取词 {chars} 字{via}，正在填入…"),
                false,
                false,
                false,
            );
            apply_selection_action_inner(app, version).await;
        }
        None => {
            let err = outcome
                .error
                .unwrap_or_else(|| "未能取到选中文字，可手动复制后导入。".into());
            emit_selection_ui(&app, true, err, true, false, true);
        }
    }
}

async fn apply_selection_action_inner(app: AppHandle, expected_version: u64) {
    let (
        text_opt,
        context_opt,
        include_context,
        custom_instruction,
        custom_action_name,
        sidecar_mode,
        action_def,
        prev_owned,
        prev_prefix,
        client_id,
    ) = {
        let state = app.state::<AppState>();
        let sel = lock(&state.selection);
        if sel.version != expected_version {
            return;
        }
        let action_def = lock(&state.actions).find(&sel.action_id);
        let client_id = lock(&state.settings).client.clone();
        (
            sel.selected_text.clone(),
            sel.context_text.clone(),
            sel.include_context,
            sel.custom_instruction.clone(),
            sel.custom_action_name.clone(),
            sel.sidecar_mode,
            action_def,
            sel.last_owned_prompt.clone(),
            sel.last_prefix_instruction.clone(),
            client_id,
        )
    };

    let client = clients::find_or_default(&client_id);
    let label = active_webview_label(client.id);
    let Some(webview) = app.get_webview(&label) else {
        emit_selection_ui(&app, true, "页面尚未就绪，可点击「复制」", true, true, false);
        return;
    };

    if let Some(text) = text_opt {
        let action_name = custom_action_name
            .as_deref()
            .unwrap_or(&action_def.name);
        let instruction = custom_instruction
            .as_deref()
            .unwrap_or(&action_def.instruction);
        let prompt = actions::compose_prompt_with_context(
            action_name,
            instruction,
            &text,
            context_opt.as_deref(),
            include_context,
        );
        let script =
            clients::insert_prompt_script(client, &prompt, prev_owned.as_deref(), sidecar_mode);
        let char_count = text.chars().count();

        let mut result = String::from("failed");
        for attempt in 0..8 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if lock(&app.state::<AppState>().selection).version != expected_version {
                return;
            }
            match memory::eval_script_result(&webview, script.clone()).await {
                Ok(res) => {
                    result = res;
                    if result != "no-editor" {
                        break;
                    }
                }
                Err(_) => {
                    result = "failed".into();
                }
            }
        }

        if lock(&app.state::<AppState>().selection).version != expected_version {
            return;
        }

        match result.as_str() {
            "filled" => {
                {
                    let state = app.state::<AppState>();
                    let mut sel = lock(&state.selection);
                    if sel.version == expected_version {
                        sel.last_owned_prompt = Some(prompt);
                    }
                }
                let _ = webview.set_focus();
                let ctx_tag = if include_context && context_opt.is_some() {
                    "（含上下文）"
                } else {
                    ""
                };
                emit_selection_ui(
                    &app,
                    true,
                    format!("已填入 {char_count} 字{ctx_tag}，请确认后发送"),
                    false,
                    false,
                    false,
                );
            }
            "draft" => {
                emit_selection_ui(
                    &app,
                    true,
                    "输入框已有草稿，未覆盖；可清空后重试或复制",
                    true,
                    true,
                    false,
                );
            }
            "no-editor" | "ambiguous" | "wrong-host" => {
                emit_selection_ui(
                    &app,
                    true,
                    "请先登录并打开官网对话页，再点击动作填入",
                    true,
                    true,
                    false,
                );
            }
            _ => {
                emit_selection_ui(
                    &app,
                    true,
                    "未能确认填入，可点「复制请求」手动粘贴",
                    true,
                    true,
                    false,
                );
            }
        }
        return;
    }

    // Direct action-bar mode (no external selection): prepend/swap action instruction
    // while preserving 100% of any existing user text and never auto-sending.
    let script = clients::apply_action_prefix_script(
        client,
        &action_def.instruction,
        prev_prefix.as_deref(),
    );
    let result = match memory::eval_script_result(&webview, script).await {
        Ok(res) => res,
        Err(_) => "failed".into(),
    };
    if app.state::<AppState>().selection.lock().unwrap().version != expected_version {
        return;
    }
    match result.as_str() {
        "filled" => {
            {
                let state = app.state::<AppState>();
                let mut sel = state.selection.lock().unwrap();
                if sel.version == expected_version {
                    sel.last_prefix_instruction = Some(action_def.instruction.clone());
                }
            }
            let _ = webview.set_focus();
            emit_selection_ui(
                &app,
                true,
                format!("已套用「{}」提示词，请确认后发送", action_def.name),
                false,
                false,
                true,
            );
        }
        "no-editor" | "ambiguous" | "wrong-host" => {
            emit_selection_ui(
                &app,
                true,
                "请先登录并打开官网对话页，再点动作填入",
                true,
                true,
                true,
            );
        }
        _ => {
            emit_selection_ui(
                &app,
                true,
                "未能确认填入，可点「复制提示词」手动粘贴",
                true,
                true,
                true,
            );
        }
    }
}

// ----------------------------------------------------------------- windows

fn show_main(app: &AppHandle, target_monitor: Option<placement::MonitorInfo>) {
    VISIBILITY_GEN.fetch_add(1, Ordering::SeqCst);
    if let Some(w) = app.get_window("main") {
        let state = app.state::<AppState>();
        let active = lock(&state.settings).client.clone();
        let active_idx = client_index(&active);
        let in_sidecar = ACTIVE_SIDECAR.load(Ordering::SeqCst);
        let need_resume = {
            let mut rt = lock(&state.runtime);
            let slot = if in_sidecar {
                &mut rt.sidecars[active_idx]
            } else {
                &mut rt.clients[active_idx]
            };
            let was = slot.suspended || slot.low_mem;
            slot.suspended = false;
            slot.low_mem = false;
            slot.visible = true;
            was
        };
        let label = active_webview_label(&active);
        if let Some(v) = app.get_webview(&label) {
            if need_resume {
                memory::resume(&v);
            }
            let _ = v.show();
        }
        placement::position_for_wake(app, &w, target_monitor);
        let _ = w.show();
        let _ = w.unminimize();
        placement::force_foreground(&w);
        layout(app, &w);
        schedule_focus_composer(app, active);
    }
}

// --------------------------------------------------- Local Bridge Handlers

async fn handle_bridge_ask(app: AppHandle, req: bridge::BridgeAskRequest) -> Result<serde_json::Value, String> {
    let state = app.state::<AppState>();
    let target_client_id = {
        let s = lock(&state.settings);
        req.client
            .as_deref()
            .and_then(clients::find)
            .map(|c| c.id.to_string())
            .unwrap_or_else(|| s.client.clone())
    };
    let target_def = clients::find_or_default(&target_client_id);
    let open_url = match req.open_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => {
            if !bridge::is_same_client_origin(target_def, u) {
                return Err("open_url 必须与目标客户端官网同源".into());
            }
            Some(u.to_string())
        }
        None => None,
    };
    let action_id = {
        let default_act = lock(&state.settings).default_action.clone();
        let wanted = req.action.as_deref().unwrap_or(&default_act);
        lock(&state.actions).find(wanted).id
    };
    let use_sidecar = open_url.is_some() || matches!(req.session_mode.as_str(), "sidecar" | "new");
    let fresh_sidecar = req.session_mode == "new";
    let include_context = req.include_context && req.context.is_some();

    let version = {
        let mut s = lock(&state.settings);
        if s.client != target_client_id {
            s.client = target_client_id.clone();
            save_settings(&app, &s);
        }
        let mut sel = lock(&state.selection);
        sel.version += 1;
        sel.selected_text = if open_url.is_some() || req.text.is_empty() {
            None
        } else {
            Some(req.text.clone())
        };
        sel.context_text = req.context.clone();
        sel.include_context = include_context;
        sel.custom_instruction = req.instruction.clone();
        sel.custom_action_name = req.instruction.as_ref().map(|_| "随手问".to_string());
        sel.sidecar_mode = use_sidecar;
        sel.source = req.source.clone();
        sel.action_id = action_id.clone();
        sel.last_owned_prompt = None;
        sel.last_prefix_instruction = None;
        sel.version
    };

    ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
    let cursor_mon = placement::cursor_monitor(&app);
    let app_ui = app.clone();
    let cid_ui = target_client_id.clone();
    let open_url_ui = open_url.clone();
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    let _ = app.run_on_main_thread(move || {
        let res = (|| -> Result<(), String> {
            let w = app_ui.get_window("main").ok_or("main window missing")?;
            if use_sidecar {
                show_sidecar(&app_ui, &w, &cid_ui, fresh_sidecar, open_url_ui.as_deref())?;
            } else {
                show_client(&app_ui, &w, &cid_ui)?;
            }
            let _ = app_ui.emit_to("ui", "client-changed", &cid_ui);
            show_main(&app_ui, cursor_mon);
            Ok(())
        })();
        let _ = tx.send(res);
    });
    match rx.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(e),
        Err(_) => return Err("主线程切换窗口失败".into()),
    }

    if let Some(url_opened) = open_url {
        emit_selection_ui(&app, true, "已打开对话，可继续追问", false, false, false);
        return Ok(json!({
            "ok": true,
            "client": target_client_id,
            "session_mode": "sidecar",
            "open_url": url_opened,
            "status": "opened"
        }));
    }

    let chars = req.text.chars().count();
    let mode_tag = if use_sidecar { "独立槽" } else { "当前对话" };
    emit_selection_ui(
        &app,
        true,
        format!("已接入 {chars} 字（{mode_tag}），正在填入…"),
        false,
        false,
        false,
    );

    let app_apply = app.clone();
    tauri::async_runtime::spawn(async move {
        apply_selection_action_inner(app_apply, version).await;
    });

    Ok(json!({
        "ok": true,
        "client": target_client_id,
        "action_id": action_id,
        "session_mode": req.session_mode,
        "include_context": include_context,
        "has_context": req.context.is_some(),
        "status": "dispatched"
    }))
}

fn open_predict_window_inner(
    app: &AppHandle,
    client_id: &str,
    visible: bool,
) -> Result<(String, bool), String> {
    let target = clients::find_or_default(client_id);
    let label = format!("bridge-predict-{}", target.id);
    if let Some(w) = app.get_webview_window(&label) {
        if visible {
            let _ = w.set_skip_taskbar(false);
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        return Ok((label, false));
    }
    let url = Url::parse(target.home).map_err(|e| e.to_string())?;
    let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title(format!("pocketAI 网页算力 · {}", target.name))
        .inner_size(520.0, 720.0)
        .visible(visible)
        .skip_taskbar(!visible)
        .center()
        .build()
        .map_err(|e| e.to_string())?;
    if visible {
        let _ = w.set_focus();
    }
    Ok((label, true))
}

async fn run_web_query(
    app: AppHandle,
    client_id: String,
    prompt: String,
    my_gen: u64,
) -> Result<bridge::WebQueryOutcome, String> {
    let target = clients::find_or_default(&client_id);
    let slot_idx = bridge::BridgeShared::client_slot_index(target.id);
    let is_stale = || app.state::<AppState>().bridge.current_client_gen(slot_idx) != my_gen;
    if is_stale() {
        return Err("请求已被新操作取消".into());
    }
    let (label, freshly_created) = open_predict_window_inner(&app, target.id, false)?;
    let Some(webview) = app.get_webview(&label) else {
        return Err("网页算力窗口不可用".into());
    };
    memory::resume(&webview);
    memory::set_memory_low(&webview, false);

    // Guarantee a fresh clean chat thread when reusing an existing worker window
    // that previously navigated into a conversation URL (e.g. /a/chat/s/...).
    if !freshly_created {
        let on_home = webview
            .url()
            .ok()
            .is_some_and(|u| u.as_str().trim_end_matches('/') == target.home.trim_end_matches('/'));
        if !on_home
            && let Ok(url) = Url::parse(target.home)
        {
            let _ = webview.navigate(url);
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
    } else {
        tokio::time::sleep(Duration::from_millis(700)).await;
    }

    let fill_script = clients::web_query_fill_script(target, &prompt);
    let mut before_count = 0usize;
    let mut before_text = String::new();
    let mut filled = false;
    for attempt in 0..28 {
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        if let Ok(raw) = memory::eval_script_result(&webview, fill_script.clone()).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            match v.get("status").and_then(|s| s.as_str()).unwrap_or("") {
                "needs-auth" => {
                    return Ok(bridge::WebQueryOutcome {
                        text: String::new(),
                        conversation_url: None,
                        needs_user_action: Some("login_or_verify".into()),
                        hint: Some(format!("需要登录 {}", target.name)),
                    });
                }
                "filled" => {
                    before_count = v.get("before").and_then(|n| n.as_u64()).unwrap_or(0) as usize;
                    before_text = v
                        .get("before_text")
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    filled = true;
                    break;
                }
                _ => {}
            }
        }
    }
    if !filled {
        return Err(format!("{} 尚未就绪，请检查网络或打开登录窗口", target.name));
    }

    // Give React time to process the input event and enable the Send button.
    tokio::time::sleep(Duration::from_millis(180)).await;
    if is_stale() {
        return Err("请求已被新操作取消".into());
    }
    let submit_script = clients::web_query_submit_script(target);
    let mut submitted = false;
    for attempt in 0..3 {
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if let Ok(raw) = memory::eval_script_result(&webview, submit_script.clone()).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            match v.get("status").and_then(|s| s.as_str()).unwrap_or("") {
                "needs-auth" => {
                    return Ok(bridge::WebQueryOutcome {
                        text: String::new(),
                        conversation_url: None,
                        needs_user_action: Some("login_or_verify".into()),
                        hint: Some(format!("需要登录 {}", target.name)),
                    });
                }
                "sent" => {
                    submitted = true;
                    break;
                }
                _ => {}
            }
        }
    }
    if !submitted {
        return Err(format!("未能向 {} 触发发送", target.name));
    }

    let poll_script = clients::web_query_poll_script(target, before_count, &before_text);
    let mut stable_ticks = 0u8;
    let mut last_text = String::new();
    let prompt_trim = prompt.trim();
    for tick in 0..88 {
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        if let Ok(raw) = memory::eval_script_result(&webview, poll_script.clone()).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
            if status == "needs-auth" {
                return Ok(bridge::WebQueryOutcome {
                    text: String::new(),
                    conversation_url: None,
                    needs_user_action: Some("login_or_verify".into()),
                    hint: Some(format!("需要登录或验证 {}", target.name)),
                });
            }
            let txt = v
                .get("text")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if txt.is_empty() || txt == prompt_trim {
                if tick >= 35 && last_text.is_empty() {
                    break;
                }
                continue;
            }
            if status == "done" {
                if txt == last_text {
                    stable_ticks += 1;
                } else {
                    last_text = txt;
                    stable_ticks = 1;
                }
                if stable_ticks >= 2 {
                    break;
                }
            } else {
                last_text = txt;
                stable_ticks = 0;
            }
        } else if tick >= 35 && last_text.is_empty() {
            break;
        }
    }

    let conversation_url = webview
        .url()
        .ok()
        .map(|u| u.to_string())
        .filter(|u| {
            bridge::is_same_client_origin(target, u)
                && u.trim_end_matches('/') != target.home.trim_end_matches('/')
        });

    // Generation-guarded background pre-warm: ONLY navigate back to home or lower memory
    // if no newer query for this client has started since `my_gen`!
    let app_bg = app.clone();
    let label_bg = label.clone();
    let home_bg = target.home.to_string();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if app_bg.state::<AppState>().bridge.current_client_gen(slot_idx) != my_gen {
            return;
        }
        if let Some(wv) = app_bg.get_webview(&label_bg) {
            if let Ok(url) = Url::parse(&home_bg) {
                let _ = wv.navigate(url);
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            if app_bg.state::<AppState>().bridge.current_client_gen(slot_idx) != my_gen {
                return;
            }
            if let Some(wv2) = app_bg.get_webview(&label_bg) {
                memory::set_memory_low(&wv2, true);
            }
        }
    });

    if last_text.is_empty() {
        return Err(format!("等待 {} 响应超时", target.name));
    }
    Ok(bridge::WebQueryOutcome {
        text: last_text,
        conversation_url,
        needs_user_action: None,
        hint: None,
    })
}

fn dispatch_bridge_uri(app: AppHandle, uri: String) {
    if let Ok(req) = bridge::parse_bridge_uri(&uri) {
        tauri::async_runtime::spawn(async move {
            let _ = handle_bridge_ask(app, req).await;
        });
    }
}

struct TauriBridgeHandler {
    app: AppHandle,
}

impl bridge::BridgeHandler for TauriBridgeHandler {
    fn version(&self) -> String {
        self.app.package_info().version.to_string()
    }

    fn actions_payload(&self) -> serde_json::Value {
        let state = self.app.state::<AppState>();
        let (active_client, default_action) = {
            let s = lock(&state.settings);
            (s.client.clone(), s.default_action.clone())
        };
        let actions = lock(&state.actions).list();
        let clients: Vec<serde_json::Value> = clients::ALL
            .iter()
            .map(|c| json!({ "id": c.id, "name": c.name }))
            .collect();
        json!({
            "ok": true,
            "active_client": active_client,
            "default_action": default_action,
            "clients": clients,
            "actions": actions
        })
    }

    fn resolve_action_instruction(
        &self,
        action: Option<&str>,
        custom_instruction: Option<&str>,
    ) -> String {
        if let Some(ins) = custom_instruction.map(str::trim).filter(|s| !s.is_empty()) {
            return ins.to_string();
        }
        let state = self.app.state::<AppState>();
        let wanted = action.unwrap_or("question");
        lock(&state.actions).find(wanted).instruction
    }

    fn handle_ask(&self, req: bridge::BridgeAskRequest) -> bridge::BoxFuture<Result<serde_json::Value, String>> {
        let app = self.app.clone();
        Box::pin(async move { handle_bridge_ask(app, req).await })
    }

    fn handle_web_query(
        &self,
        client: String,
        prompt: String,
        expected_gen: u64,
    ) -> bridge::BoxFuture<Result<bridge::WebQueryOutcome, String>> {
        let app = self.app.clone();
        Box::pin(async move { run_web_query(app, client, prompt, expected_gen).await })
    }

    fn open_predict_window(&self, client: String) -> Result<(), String> {
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = open_predict_window_inner(&app, &client, true);
        });
        Ok(())
    }
}

fn dismiss_companion_windows(app: &AppHandle) {
    if let Some(sw) = app.get_webview_window("settings") {
        #[cfg(windows)]
        keycap::cancel();
        resume_paused_hotkeys(app);
        let _ = sw.close();
    }
    if let Some(fw) = app.get_webview_window("feedback") {
        let _ = fw.hide();
    }
}

fn is_any_app_window_foreground(app: &AppHandle) -> bool {
    if let Some(w) = app.get_window("main")
        && placement::is_window_foreground(&w)
    {
        return true;
    }
    for label in ["settings", "feedback"] {
        if let Some(w) = app.get_webview_window(label) {
            #[cfg(windows)]
            if let Ok(raw) = w.hwnd()
                && placement::is_hwnd_foreground(raw.0 as isize)
            {
                return true;
            }
            if w.is_focused().unwrap_or(false) {
                return true;
            }
        }
    }
    false
}

fn hide_main(app: &AppHandle) {
    FOCUS_GEN.fetch_add(1, Ordering::SeqCst);
    dismiss_companion_windows(app);
    let hide_to_tray = app.state::<AppState>().settings.lock().unwrap().hide_to_tray;
    if let Some(w) = app.get_window("main") {
        if hide_to_tray {
            let _ = w.hide();
        } else {
            let _ = w.minimize();
        }
        schedule_hide_suspend(app);
    }
}

/// `strict`: hotkey semantics (visible on same screen & focused -> hide;
/// if cursor moved to another screen -> move & wake there instead of hiding).
/// Tray click steals focus first, so it uses plain visibility on the same screen.
fn toggle_main(app: &AppHandle, strict: bool) {
    if let Some(w) = app.get_window("main") {
        let main_visible = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
        let companion_visible = ["settings", "feedback"].iter().any(|label| {
            app.get_webview_window(label)
                .is_some_and(|cw| cw.is_visible().unwrap_or(false) && !cw.is_minimized().unwrap_or(false))
        });
        let any_visible = main_visible || companion_visible;
        if main_visible
            && !companion_visible
            && let Some(other_mon) = placement::cursor_differs_from_window(app, &w)
        {
            show_main(app, Some(other_mon));
            return;
        }
        let focused = !strict || is_any_app_window_foreground(app);
        if any_visible && focused {
            hide_main(app);
        } else {
            show_main(app, None);
        }
    }
}

fn open_settings(app: &AppHandle, focus_section: Option<String>) {
    let app = app.clone();
    // Window creation must not run on the event loop thread on Windows.
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("settings") {
            let _ = w.show();
            let _ = w.set_focus();
            if let Some(sec) = focus_section {
                let _ = app.emit_to("settings", "settings-focus-section", sec);
            }
            return;
        }
        let theme_mode = app.state::<AppState>().settings.lock().unwrap().theme.clone();
        let theme = theme_of(&theme_mode);
        let url = match focus_section.as_deref() {
            Some(sec) if !sec.is_empty() => format!("settings.html#{sec}"),
            _ => "settings.html".to_string(),
        };
        if let Ok(w) = WebviewWindowBuilder::new(&app, "settings", WebviewUrl::App(url.into()))
            .title("pocketAI 设置")
            .inner_size(476.0, 640.0)
            .min_inner_size(440.0, 480.0)
            .resizable(true)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            .shadow(true)
            .always_on_top(true)
            .center()
            .build()
        {
            let _ = w.set_theme(theme);
            let app_on_destroy = app.clone();
            w.on_window_event(move |ev| {
                if let WindowEvent::Destroyed = ev {
                    #[cfg(windows)]
                    keycap::cancel();
                    resume_paused_hotkeys(&app_on_destroy);
                }
            });
        }
    });
}

fn open_feedback(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("feedback") {
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let theme_mode = app.state::<AppState>().settings.lock().unwrap().theme.clone();
        let theme = theme_of(&theme_mode);
        if let Ok(w) = WebviewWindowBuilder::new(
            &app,
            "feedback",
            WebviewUrl::App("feedback.html".into()),
        )
        .title("pocketAI 反馈")
        .inner_size(460.0, 540.0)
        .min_inner_size(420.0, 460.0)
        .resizable(true)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(true)
        .always_on_top(true)
        .center()
        .build()
        {
            let _ = w.set_theme(theme);
        }
    });
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn get_settings(state: State<AppState>) -> SettingsView {
    let actions = state.actions.lock().unwrap();
    SettingsView {
        settings: state.settings.lock().unwrap().clone(),
        hotkey_error: state.startup_hotkey_error.lock().unwrap().clone(),
        capture_hotkey_error: state.startup_capture_error.lock().unwrap().clone(),
        launch_at_startup: startup::is_enabled(),
        actions: actions.list(),
        actions_error: actions.load_error.clone(),
    }
}

#[tauri::command]
async fn set_client(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let window = app.get_window("main").ok_or("main window missing")?;
    close_actionbar_internal(&app);
    show_client(&app, &window, &id)?;
    {
        let mut s = state.settings.lock().unwrap();
        s.client = id.clone();
        save_settings(&app, &s);
    }
    schedule_focus_composer(&app, id);
    Ok(())
}

#[tauri::command]
fn reload_client(app: AppHandle, state: State<AppState>) {
    let id = lock(&state.settings).client.clone();
    let label = active_webview_label(&id);
    if let Some(v) = app.get_webview(&label) {
        let _ = v.reload();
    }
}

#[tauri::command]
fn set_theme_mode(app: AppHandle, state: State<AppState>, mode: String) {
    let t = theme_of(&mode);
    for (_, w) in app.windows() {
        let _ = w.set_theme(t);
        if w.label() == "main" {
            sync_window_bg(&w, &mode);
        }
    }
    let _ = app.emit_to("ui", "theme-changed", &mode);
    let _ = app.emit_to("settings", "theme-changed", &mode);
    let _ = app.emit_to("feedback", "theme-changed", &mode);
    let mut s = state.settings.lock().unwrap();
    s.theme = mode;
    save_settings(&app, &s);
}

#[tauri::command]
fn set_zoom_percent(app: AppHandle, state: State<AppState>, percent: u32) -> u32 {
    let clamped = percent.clamp(70, 150);
    let (active_id, snapshot) = {
        let mut s = lock(&state.settings);
        s.zoom_percent = clamped;
        (s.client.clone(), s.clone())
    };
    save_settings(&app, &snapshot);
    let active_idx = client_index(&active_id);
    let in_sidecar = ACTIVE_SIDECAR.load(Ordering::SeqCst);
    {
        let mut rt = lock(&state.runtime);
        if in_sidecar {
            rt.sidecars[active_idx].zoom_percent = clamped;
        } else {
            rt.clients[active_idx].zoom_percent = clamped;
        }
    }
    let label = active_webview_label(&active_id);
    if let Some(v) = app.get_webview(&label) {
        memory::set_zoom(&v, clamped);
    }
    clamped
}

#[tauri::command]
fn set_opacity_percent(app: AppHandle, state: State<AppState>, percent: u8) -> u8 {
    let norm = placement::normalize_opacity(percent);
    let snapshot = {
        let mut s = lock(&state.settings);
        s.opacity_percent = norm;
        s.clone()
    };
    save_settings(&app, &snapshot);
    if let Some(w) = app.get_window("main") {
        placement::apply_opacity(&w, norm);
    }
    norm
}

#[tauri::command]
fn set_window_mode(app: AppHandle, state: State<AppState>, mode: String) -> String {
    let norm = match mode.as_str() {
        "compact" | "reading" => mode,
        _ => "custom".to_string(),
    };
    let snapshot = {
        let mut s = lock(&state.settings);
        s.window_mode = norm.clone();
        s.clone()
    };
    save_settings(&app, &snapshot);
    if norm != "custom"
        && let Some(w) = app.get_window("main")
    {
        let scale = w.scale_factor().unwrap_or(1.0);
        let (lw, lh) = if norm == "reading" {
            (READING_W, READING_H)
        } else {
            (WIN_W, WIN_H)
        };
        let pw = (lw * scale).round() as u32;
        let ph = (lh * scale).round() as u32;
        if let Some(mon) = placement::window_monitor(&w).or_else(|| placement::cursor_monitor(&app)) {
            let target = placement::center_rect(pw, ph, mon.work);
            let resize_gen = PROGRAMMATIC_RESIZE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = w.unmaximize();
            placement::apply_bounds(&w, target);
            layout(&app, &w);
            let snap = {
                let mut s = lock(&state.settings);
                s.bounds = Some(target);
                s.clone()
            };
            save_settings(&app, &snap);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(600)).await;
                let _ = PROGRAMMATIC_RESIZE_GEN.compare_exchange(
                    resize_gen,
                    0,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                );
            });
        }
    }
    norm
}

#[tauri::command]
fn set_hide_to_tray(app: AppHandle, state: State<AppState>, hide_to_tray: bool) {
    let mut s = state.settings.lock().unwrap();
    s.hide_to_tray = hide_to_tray;
    save_settings(&app, &s);
}

#[tauri::command]
fn set_suspend_in_background(app: AppHandle, state: State<AppState>, enabled: bool) {
    {
        let mut s = state.settings.lock().unwrap();
        s.suspend_in_background = enabled;
        save_settings(&app, &s);
    }
    if !enabled {
        for c in clients::ALL {
            if let Some(v) = app.get_webview(&format!("site-{}", c.id)) {
                memory::set_memory_low(&v, false);
            }
        }
    }
}

#[tauri::command]
fn set_default_action(app: AppHandle, state: State<AppState>, id: String) -> String {
    let resolved = state.actions.lock().unwrap().find(&id).id;
    {
        let mut s = state.settings.lock().unwrap();
        s.default_action = resolved.clone();
        save_settings(&app, &s);
    }
    let _ = app.emit_to("ui", "default-action-changed", &resolved);
    resolved
}

#[tauri::command]
fn set_focus_on_open(app: AppHandle, state: State<AppState>, enabled: bool) {
    let mut s = state.settings.lock().unwrap();
    s.focus_on_open = enabled;
    save_settings(&app, &s);
}

#[tauri::command]
fn set_launch_at_startup(enabled: bool) -> Result<(), String> {
    startup::set_enabled(enabled)
}

#[tauri::command]
fn hotkey_pause(app: AppHandle, state: State<AppState>) {
    #[cfg(windows)]
    keycap::dbg("cmd hotkey_pause");
    state.hotkey_paused.store(true, Ordering::SeqCst);
    unregister_all_hotkeys(&app);
}

#[tauri::command]
fn hotkey_resume(app: AppHandle) {
    resume_paused_hotkeys(&app);
}

#[tauri::command]
fn hotkey_record(app: AppHandle, state: State<AppState>) -> Result<u32, String> {
    #[cfg(windows)]
    keycap::dbg("cmd hotkey_record");
    // Ensure global shortcuts (e.g. existing Ctrl+Space) are unregistered synchronously
    // before keycap registers temporary recording hotkeys.
    state.hotkey_paused.store(true, Ordering::SeqCst);
    unregister_all_hotkeys(&app);
    #[cfg(windows)]
    {
        keycap::start(app)
    }
    #[cfg(not(windows))]
    {
        // Non-Windows platforms record shortcuts via the settings window's DOM keydown listener
        // after global shortcuts have been paused above (requires zero Input Monitoring prompts).
        let _ = app;
        Ok(0)
    }
}

#[tauri::command]
fn hotkey_record_cancel(session: Option<u32>, reason: Option<String>) {
    #[cfg(windows)]
    {
        keycap::dbg(&format!(
            "cmd hotkey_record_cancel session={session:?} reason={reason:?}"
        ));
        match session {
            Some(s) => keycap::cancel_session(s),
            None => keycap::cancel(),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (session, reason);
    }
}

#[tauri::command]
fn set_hotkey(
    app: AppHandle,
    state: State<AppState>,
    hotkey: String,
    target: Option<String>,
) -> Result<String, String> {
    let slot = target.as_deref().unwrap_or("toggle");
    let new: Shortcut = hotkey
        .parse()
        .map_err(|_| format!("无法识别的快捷键：{hotkey}"))?;

    let (old_str, other_str) = {
        let s = state.settings.lock().unwrap();
        if slot == "capture" {
            (s.capture_hotkey.clone(), s.hotkey.clone())
        } else {
            (s.hotkey.clone(), s.capture_hotkey.clone())
        }
    };

    if other_str
        .parse::<Shortcut>()
        .is_ok_and(|other| other == new)
    {
        resume_paused_hotkeys(&app);
        return Err("唤起快捷键与取词快捷键不能相同，请换一个".into());
    }

    #[cfg(windows)]
    keycap::release_temp_hotkeys();
    unregister_all_hotkeys(&app);
    let gs = app.global_shortcut();
    if gs.register(new).is_err() {
        // Occupied by another program: restore both existing hotkeys.
        state.hotkey_paused.store(false, Ordering::SeqCst);
        register_all_hotkeys(&app);
        return Err(format!("{hotkey} 已被其他程序占用，请换一个"));
    }

    {
        let mut s = state.settings.lock().unwrap();
        if slot == "capture" {
            s.capture_hotkey = hotkey.clone();
            *state.startup_capture_error.lock().unwrap() = None;
        } else {
            s.hotkey = hotkey.clone();
            *state.startup_hotkey_error.lock().unwrap() = None;
        }
        save_settings(&app, &s);
    }

    // Re-register the sibling hotkey (already unregistered during pause).
    let _ = old_str;
    if let Ok(other_sc) = other_str.parse::<Shortcut>() {
        let _ = gs.register(other_sc);
    }
    state.hotkey_paused.store(false, Ordering::SeqCst);
    Ok(hotkey)
}

#[derive(Serialize)]
struct ResetHotkeysResult {
    hotkey: String,
    capture_hotkey: String,
    error: Option<String>,
}

#[tauri::command]
fn reset_default_hotkeys(app: AppHandle, state: State<AppState>) -> ResetHotkeysResult {
    #[cfg(windows)]
    keycap::cancel();
    unregister_all_hotkeys(&app);
    let defaults = Settings::default();
    {
        let mut s = state.settings.lock().unwrap();
        s.hotkey = defaults.hotkey.clone();
        s.capture_hotkey = defaults.capture_hotkey.clone();
        save_settings(&app, &s);
    }
    state.hotkey_paused.store(false, Ordering::SeqCst);
    register_all_hotkeys(&app);
    let mut errs = Vec::new();
    if let Some(e) = state.startup_hotkey_error.lock().unwrap().clone() {
        errs.push(e);
    }
    if let Some(e) = state.startup_capture_error.lock().unwrap().clone() {
        errs.push(e);
    }
    ResetHotkeysResult {
        hotkey: defaults.hotkey,
        capture_hotkey: defaults.capture_hotkey,
        error: if errs.is_empty() {
            None
        } else {
            Some(errs.join("；"))
        },
    }
}

#[tauri::command]
async fn select_action(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let version = {
        let resolved = state.actions.lock().unwrap().find(&id).id;
        {
            let mut s = state.settings.lock().unwrap();
            s.default_action = resolved.clone();
            save_settings(&app, &s);
        }
        let mut sel = state.selection.lock().unwrap();
        sel.action_id = resolved;
        sel.custom_instruction = None;
        sel.custom_action_name = None;
        sel.version += 1;
        sel.version
    };
    emit_selection_ui(&app, true, "正在切换动作…", false, false, false);
    apply_selection_action_inner(app, version).await;
    Ok(())
}

#[tauri::command]
async fn toggle_selection_context(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let (next, version, has_text) = {
        let mut sel = lock(&state.selection);
        if sel.context_text.as_deref().is_none_or(|c| c.is_empty()) {
            return Ok(false);
        }
        sel.include_context = !sel.include_context;
        sel.version += 1;
        (sel.include_context, sel.version, sel.selected_text.is_some())
    };
    emit_selection_ui(
        &app,
        true,
        if next { "已附带上下文，更新草稿…" } else { "已隐藏上下文，更新草稿…" },
        false,
        false,
        !has_text,
    );
    if has_text {
        apply_selection_action_inner(app, version).await;
    }
    Ok(next)
}

#[tauri::command]
fn exit_sidecar_mode(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    ACTIVE_SIDECAR.store(false, Ordering::SeqCst);
    {
        let mut sel = lock(&state.selection);
        sel.sidecar_mode = false;
    }
    if let Some(w) = app.get_window("main") {
        let active_id = lock(&state.settings).client.clone();
        show_client(&app, &w, &active_id)?;
        layout(&app, &w);
    }
    emit_selection_ui(&app, ACTION_BAR_OPEN.load(Ordering::SeqCst), "已切回主对话", false, false, true);
    Ok(())
}

#[tauri::command]
fn reset_sidecar_session(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let active_id = lock(&state.settings).client.clone();
    if let Some(w) = app.get_window("main") {
        show_sidecar(&app, &w, &active_id, true, None)?;
        layout(&app, &w);
    }
    Ok(())
}

#[tauri::command]
fn get_bridge_status(state: State<AppState>) -> bridge::BridgeStatusView {
    state.bridge.status_view()
}

#[tauri::command]
fn set_bridge_enabled(app: AppHandle, state: State<AppState>, enabled: bool) -> bridge::BridgeStatusView {
    let cfg = {
        let mut c = lock(&state.bridge.config);
        c.enabled = enabled;
        c.clone()
    };
    state.bridge.save_config(&cfg);
    state.bridge.write_runtime_state(&app.package_info().version.to_string());
    state.bridge.status_view()
}

#[tauri::command]
fn reset_bridge_token(app: AppHandle, state: State<AppState>) -> bridge::BridgeStatusView {
    let cfg = {
        let mut c = lock(&state.bridge.config);
        c.token = bridge::generate_token();
        c.clone()
    };
    state.bridge.save_config(&cfg);
    state.bridge.write_runtime_state(&app.package_info().version.to_string());
    state.bridge.status_view()
}

#[tauri::command]
fn set_bridge_silent_complete(state: State<AppState>, enabled: bool) -> bridge::BridgeStatusView {
    let cfg = {
        let mut c = lock(&state.bridge.config);
        c.allow_silent_complete = enabled;
        c.clone()
    };
    state.bridge.save_config(&cfg);
    state.bridge.status_view()
}

#[tauri::command]
fn set_bridge_ollama(
    state: State<AppState>,
    url: String,
    model: String,
) -> Result<bridge::BridgeStatusView, String> {
    let clean_url = if url.trim().is_empty() {
        bridge::DEFAULT_OLLAMA_URL.to_string()
    } else {
        let _ = bridge::parse_loopback_base_url(&url)?;
        url.trim().trim_end_matches('/').to_string()
    };
    let clean_model = model.trim().chars().take(128).collect::<String>();
    let cfg = {
        let mut c = lock(&state.bridge.config);
        c.ollama_url = clean_url;
        c.ollama_model = clean_model;
        c.clone()
    };
    state.bridge.save_config(&cfg);
    Ok(state.bridge.status_view())
}

#[tauri::command]
async fn probe_ollama(url: String) -> Result<Vec<String>, String> {
    let target = if url.trim().is_empty() {
        bridge::DEFAULT_OLLAMA_URL
    } else {
        url.trim()
    };
    bridge::ollama_list_models(target).await
}

#[tauri::command]
async fn open_predict_window(app: AppHandle, client: Option<String>) -> Result<(), String> {
    let id = client.unwrap_or_else(|| "deepseek".into());
    open_predict_window_inner(&app, &id, true).map(|_| ())
}

#[tauri::command]
fn toggle_actionbar(app: AppHandle, state: State<AppState>) -> bool {
    if ACTION_BAR_OPEN.load(Ordering::SeqCst) {
        close_actionbar_internal(&app);
        return false;
    }
    ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
    let default_action = state.settings.lock().unwrap().default_action.clone();
    let resolved = state.actions.lock().unwrap().find(&default_action).id;
    {
        let mut sel = state.selection.lock().unwrap();
        sel.action_id = resolved;
        sel.last_prefix_instruction = None;
    }
    if let Some(w) = app.get_window("main") {
        layout(&app, &w);
    }
    emit_selection_ui(&app, true, "", false, false, true);
    true
}

#[tauri::command]
fn dismiss_actionbar(app: AppHandle) {
    close_actionbar_internal(&app);
}

#[tauri::command]
fn copy_selection_prompt(state: State<AppState>) -> Result<(), String> {
    let (text_opt, context_opt, include_context, custom_ins, custom_name, action_def) = {
        let sel = lock(&state.selection);
        let action_def = lock(&state.actions).find(&sel.action_id);
        (
            sel.selected_text.clone(),
            sel.context_text.clone(),
            sel.include_context,
            sel.custom_instruction.clone(),
            sel.custom_action_name.clone(),
            action_def,
        )
    };
    let prompt = match text_opt {
        Some(text) => actions::compose_prompt_with_context(
            custom_name.as_deref().unwrap_or(&action_def.name),
            custom_ins.as_deref().unwrap_or(&action_def.instruction),
            &text,
            context_opt.as_deref(),
            include_context,
        ),
        None => custom_ins.unwrap_or(action_def.instruction),
    };
    selection::write_clipboard_text(&prompt)
}

#[tauri::command]
async fn import_clipboard_selection(app: AppHandle) {
    let cursor_mon = placement::cursor_monitor(&app);
    let outcome = selection::read_clipboard_text();
    present_selection(app, outcome, cursor_mon).await;
}

#[tauri::command]
fn save_builtin_action(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    instruction: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.update_builtin(&id, &instruction)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    let _ = app.emit_to("ui", "actions-changed", &list);
    Ok(list)
}

#[tauri::command]
fn reset_builtin_action(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.reset_builtin(&id)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    let _ = app.emit_to("ui", "actions-changed", &list);
    Ok(list)
}

#[tauri::command]
fn upsert_custom_action(
    app: AppHandle,
    state: State<AppState>,
    id: Option<String>,
    name: String,
    instruction: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.upsert_custom(id.as_deref(), &name, &instruction)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    let _ = app.emit_to("ui", "actions-changed", &list);
    Ok(list)
}

#[tauri::command]
fn delete_custom_action(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.delete_custom(&id)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    let _ = app.emit_to("ui", "actions-changed", &list);
    Ok(list)
}

#[tauri::command]
fn toggle_pin(app: AppHandle, state: State<AppState>) -> bool {
    let next = {
        let mut s = state.settings.lock().unwrap();
        s.pinned = !s.pinned;
        save_settings(&app, &s);
        s.pinned
    };
    if let Some(w) = app.get_window("main") {
        let _ = w.set_always_on_top(next);
    }
    next
}

#[tauri::command]
fn win_minimize(app: AppHandle, window: Window) {
    if window.label() == "main" {
        dismiss_companion_windows(&app);
    }
    let _ = window.minimize();
    if window.label() == "main" {
        schedule_hide_suspend(&app);
    }
}

#[tauri::command]
fn win_toggle_maximize(window: Window) {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
}

/// Main window: CloseRequested is intercepted and only hides. Settings: really closes.
#[tauri::command]
fn win_close(window: Window) {
    let _ = window.close();
}

#[tauri::command]
fn show_settings(app: AppHandle) {
    open_settings(&app, None);
}

#[tauri::command]
fn show_settings_section(app: AppHandle, section: String) {
    open_settings(&app, Some(section));
}

#[tauri::command]
fn show_feedback(app: AppHandle) {
    open_feedback(&app);
}

#[derive(Serialize)]
struct FeedbackMeta {
    theme: String,
    version: String,
    contact: String,
    issues_url: String,
}

#[tauri::command]
fn get_feedback_meta(app: AppHandle, state: State<AppState>) -> FeedbackMeta {
    let s = state.settings.lock().unwrap();
    FeedbackMeta {
        theme: s.theme.clone(),
        version: app.package_info().version.to_string(),
        contact: s.feedback_contact.clone(),
        issues_url: feedback::GITHUB_ISSUES_URL.to_string(),
    }
}

#[tauri::command]
async fn submit_feedback(
    app: AppHandle,
    category: String,
    tags: Vec<String>,
    text: String,
    contact: String,
    images: Vec<feedback::FeedbackImage>,
) -> Result<feedback::SubmitFeedbackResult, String> {
    let version = app.package_info().version.to_string();
    let clean_contact = contact.trim().to_string();
    let expected_images = images.len();
    let payload = feedback::build_payload(
        &version,
        &category,
        &tags,
        &text,
        Some(&clean_contact),
        &images,
    )?;
    let res =
        tokio::task::spawn_blocking(move || feedback::submit_http_post(&payload, expected_images))
            .await
            .map_err(|_| "发送过程出现异常，请稍后重试".to_string())?;
    let receipt = res?;
    {
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        if s.feedback_contact != clean_contact {
            s.feedback_contact = clean_contact;
            save_settings(&app, &s);
        }
    }
    Ok(receipt)
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !feedback::is_allowed_external_url(&url) {
        return Err("不支持打开该链接".into());
    }
    feedback::open_with_shell(&url)
}

#[tauri::command]
fn open_config_dir(app: AppHandle) -> Result<(), String> {
    let dir = config_dir(&app).ok_or_else(|| "无法定位配置目录".to_string())?;
    let _ = fs::create_dir_all(&dir);
    feedback::open_with_shell(&dir.to_string_lossy())
}

// --------------------------------------------------------------------- run

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch (start menu, autostart, pocketai:// URI) reuses this instance.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(uri) = args.iter().find(|a| a.starts_with("pocketai://")) {
                dispatch_bridge_uri(app.clone(), uri.clone());
            } else if args.iter().any(|a| a == "--settings-bridge") {
                open_settings(app, Some("bridge".into()));
            } else if args.iter().any(|a| a == "--settings") {
                open_settings(app, None);
            } else if args.iter().any(|a| a == "--feedback") {
                open_feedback(app);
            } else {
                show_main(app, None);
            }
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, sc, ev| {
                    if ev.state() == ShortcutState::Pressed {
                        let state = app.state::<AppState>();
                        let (toggle_sc, capture_sc) = {
                            let s = state.settings.lock().unwrap();
                            (
                                s.hotkey.parse::<Shortcut>().ok(),
                                s.capture_hotkey.parse::<Shortcut>().ok(),
                            )
                        };
                        if toggle_sc.is_some_and(|t| t == *sc) {
                            let app_ui = app.clone();
                            let _ = app.run_on_main_thread(move || {
                                toggle_main(&app_ui, true);
                            });
                        } else if capture_sc.is_some_and(|c| c == *sc) {
                            trigger_capture_selection(app);
                        }
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_client,
            reload_client,
            set_theme_mode,
            set_zoom_percent,
            set_opacity_percent,
            set_window_mode,
            set_hide_to_tray,
            set_suspend_in_background,
            set_default_action,
            set_focus_on_open,
            set_launch_at_startup,
            set_hotkey,
            reset_default_hotkeys,
            hotkey_pause,
            hotkey_resume,
            hotkey_record,
            hotkey_record_cancel,
            toggle_actionbar,
            select_action,
            toggle_selection_context,
            exit_sidecar_mode,
            reset_sidecar_session,
            dismiss_actionbar,
            copy_selection_prompt,
            import_clipboard_selection,
            get_bridge_status,
            set_bridge_enabled,
            reset_bridge_token,
            set_bridge_silent_complete,
            set_bridge_ollama,
            probe_ollama,
            open_predict_window,
            save_builtin_action,
            reset_builtin_action,
            upsert_custom_action,
            delete_custom_action,
            toggle_pin,
            win_minimize,
            win_toggle_maximize,
            win_close,
            show_settings,
            show_settings_section,
            show_feedback,
            get_feedback_meta,
            submit_feedback,
            open_external_url,
            open_config_dir
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let settings = load_settings(&handle);
            let catalog = actions_path(&handle)
                .map(|p| actions::ActionCatalog::load(&p))
                .unwrap_or_default();
            let cfg_dir = config_dir(&handle);
            let bridge_cfg = cfg_dir
                .as_ref()
                .map(|d| bridge::load_bridge_config(&d.join("bridge.json")))
                .unwrap_or_default();
            let bridge_shared = Arc::new(bridge::BridgeShared::new(bridge_cfg, cfg_dir));
            let start_background = std::env::args().any(|a| a == "--background");
            let open_settings_bridge_arg = std::env::args().any(|a| a == "--settings-bridge");
            let open_settings_arg = std::env::args().any(|a| a == "--settings");
            let open_feedback_arg = std::env::args().any(|a| a == "--feedback");
            let startup_uri = std::env::args().find(|a| a.starts_with("pocketai://"));

            app.manage(AppState {
                settings: Mutex::new(settings.clone()),
                actions: Mutex::new(catalog),
                selection: Mutex::new(SelectionState {
                    action_id: settings.default_action.clone(),
                    ..SelectionState::default()
                }),
                runtime: Mutex::new(RuntimeCache::default()),
                bridge: bridge_shared.clone(),
                hotkey_paused: AtomicBool::new(false),
                startup_hotkey_error: Mutex::new(None),
                startup_capture_error: Mutex::new(None),
            });

            bridge::register_uri_scheme_windows();
            {
                let shared = bridge_shared.clone();
                let handler: Arc<dyn bridge::BridgeHandler> = Arc::new(TauriBridgeHandler {
                    app: handle.clone(),
                });
                tauri::async_runtime::spawn(async move {
                    let _ = bridge::start_server(shared, handler).await;
                });
            }

            let window = WindowBuilder::new(app, "main")
                .title("pocketAI")
                .inner_size(WIN_W, WIN_H)
                .min_inner_size(400.0, 480.0)
                .decorations(false)
                .shadow(true)
                .always_on_top(settings.pinned)
                .visible(!start_background)
                .center()
                .build()?;
            let _ = window.set_theme(theme_of(&settings.theme));
            sync_window_bg(&window, &settings.theme);
            placement::apply_opacity(&window, settings.opacity_percent);

            if let Some(saved) = settings.bounds {
                let area = placement::rect_monitor(&window, saved)
                    .or_else(|| placement::cursor_monitor(&handle))
                    .map(|m| m.work);
                let fitted = area
                    .map(|a| placement::fit_rect(saved, a))
                    .unwrap_or(saved);
                placement::apply_bounds(&window, fitted);
            } else if let Some(cur) = placement::cursor_monitor(&handle) {
                let size = window
                    .inner_size()
                    .unwrap_or(PhysicalSize::new(WIN_W as u32, WIN_H as u32));
                placement::apply_bounds(
                    &window,
                    placement::center_rect(size.width, size.height, cur.work),
                );
            }

            // Opaque titlebar page inset by RESIZE_INSET so the borderless window edges stay resizable.
            let (w, _) = logical_size(&window);
            let inset = current_inset(&window);
            let top_h = top_chrome_height();
            window.add_child(
                WebviewBuilder::new("ui", WebviewUrl::App("index.html".into())),
                LogicalPosition::new(inset, inset),
                LogicalSize::new((w - inset * 2.0).max(0.0), (top_h - inset).max(0.0)),
            )?;
            let client = clients::find_or_default(&settings.client);
            let _ = show_client(&handle, &window, client.id);
            if start_background {
                schedule_hide_suspend(&handle);
            }

            let (h2, w2) = (handle.clone(), window.clone());
            window.on_window_event(move |ev| match ev {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    layout(&h2, &w2);
                    schedule_bounds_save(&h2, true);
                }
                WindowEvent::Moved(_) => {
                    schedule_bounds_save(&h2, false);
                }
                WindowEvent::Focused(focused) => {
                    let state = h2.state::<AppState>();
                    let (active, suspend_bg) = {
                        let s = lock(&state.settings);
                        (s.client.clone(), s.suspend_in_background)
                    };
                    if suspend_bg {
                        let idx = client_index(&active);
                        let want_low = !focused;
                        let changed = {
                            let mut rt = lock(&state.runtime);
                            if rt.clients[idx].low_mem != want_low {
                                rt.clients[idx].low_mem = want_low;
                                true
                            } else {
                                false
                            }
                        };
                        if changed && let Some(v) = h2.get_webview(&format!("site-{active}")) {
                            memory::set_memory_low(&v, want_low);
                        }
                    }
                }
                WindowEvent::ThemeChanged(t) => {
                    let mode = h2.state::<AppState>().settings.lock().unwrap().theme.clone();
                    if mode == "system" {
                        let _ = w2.set_background_color(Some(surface_color_for(*t)));
                    }
                }
                // Closing only hides: the hotkey brings the same session back.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_main(&h2);
                }
                _ => {}
            });

            register_all_hotkeys(&handle);

            let toggle = MenuItem::with_id(app, "toggle", "显示 / 收起", true, None::<&str>)?;
            let paste = MenuItem::with_id(app, "paste", "粘贴导入剪贴板", true, None::<&str>)?;
            let prefs = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
            let fb = MenuItem::with_id(app, "feedback", "意见反馈…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出 pocketAI", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle, &paste, &prefs, &fb, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("pocketAI")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "toggle" => toggle_main(app, false),
                    "paste" => {
                        let app_clone = app.clone();
                        let cursor_mon = placement::cursor_monitor(app);
                        tauri::async_runtime::spawn(async move {
                            let outcome = selection::read_clipboard_text();
                            present_selection(app_clone, outcome, cursor_mon).await;
                        });
                    }
                    "settings" => open_settings(app, None),
                    "feedback" => open_feedback(app),
                    "quit" => {
                        app.state::<AppState>().bridge.remove_runtime_state();
                        #[cfg(windows)]
                        keycap::shutdown();
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = ev
                    {
                        toggle_main(tray.app_handle(), false);
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if let Some(uri) = startup_uri {
                dispatch_bridge_uri(handle.clone(), uri);
            } else if open_settings_bridge_arg {
                open_settings(&handle, Some("bridge".into()));
            } else if open_settings_arg {
                open_settings(&handle, None);
            } else if open_feedback_arg {
                open_feedback(&handle);
            } else if !start_background {
                schedule_focus_composer(&handle, client.id.to_string());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building pocketAI")
        .run(|app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Opened { urls } => {
                for u in urls {
                    let s = u.to_string();
                    if s.starts_with("pocketai://") {
                        dispatch_bridge_uri(app.clone(), s);
                    }
                }
            }
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } => {
                if !has_visible_windows {
                    show_main(app, None);
                }
            }
            _ => {
                let _ = app;
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkeys_use_ctrl_space_and_ctrl_shift_d() {
        let s = Settings::default();
        #[cfg(target_os = "macos")]
        {
            assert_eq!(s.hotkey, "Alt+Space");
            assert_eq!(s.capture_hotkey, "Alt+Shift+D");
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(s.hotkey, "Ctrl+Space");
            assert_eq!(s.capture_hotkey, "Ctrl+Shift+D");
        }
    }

    #[test]
    fn atomic_settings_save_and_bom_load_roundtrip() {
        let dir = std::env::temp_dir().join("pocketai-settings-atomic-test");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");

        let s = Settings {
            theme: "dark".into(),
            zoom_percent: 120,
            feedback_contact: "test@example.com".into(),
            ..Default::default()
        };
        save_settings_to_path(&path, &s);

        let loaded = load_settings_from_path(&path);
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.zoom_percent, 120);
        assert_eq!(loaded.feedback_contact, "test@example.com");

        // Verify UTF-8 BOM tolerance
        let raw = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("\u{feff}{raw}")).unwrap();
        let bom_loaded = load_settings_from_path(&path);
        assert_eq!(bom_loaded.zoom_percent, 120);

        // Verify no leftover temp files
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn direct_action_find_matches_list_for_all_cases() {
        let mut cat = actions::ActionCatalog::default();
        cat.update_builtin("explain", "简短解释").unwrap();
        let cid = cat.upsert_custom(None, "审校", "检查漏洞").unwrap();

        assert_eq!(cat.find("explain").instruction, "简短解释");
        assert!(cat.find("explain").overridden);
        assert_eq!(cat.find(&cid).name, "审校");
        assert!(!cat.find(&cid).builtin);
        assert_eq!(cat.find("nonexistent").id, "translate");
    }
}
