use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::{fs, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};
use tauri::window::Color;
use tauri::{AppHandle, Manager, Theme, Window};

use crate::layout::{
    ORB_DOCKED_H, ORB_DOCKED_W, ORB_EDGE_SNAP_MARGIN, ORB_EXPANDED_H, ORB_EXPANDED_W, ORB_MENU_H,
    ORB_MENU_W,
};
use crate::{actions, lock, placement, selbar, AppState};

pub(crate) fn default_true() -> bool {
    true
}

pub(crate) fn default_orb_side() -> String {
    "right".into()
}

pub(crate) fn default_orb_y_ratio() -> f64 {
    0.62
}

pub(crate) fn default_excluded_apps() -> Vec<String> {
    [
        "deepseek harness.exe",
        "chatgpt.exe",
        "codex.exe",
        "doubao.exe",
        "yuanbao.exe",
        "kimi.exe",
        "cherry studio.exe",
        "antigravity.exe",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

pub(crate) fn normalize_excluded_app(raw: &str) -> Option<String> {
    let clean: String = raw
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(64)
        .collect();
    if clean.is_empty() {
        return None;
    }
    Some(clean.to_ascii_lowercase())
}

pub(crate) fn quickbar_tray_label(enabled: bool) -> &'static str {
    if enabled {
        "划词悬浮窗：已开启"
    } else {
        "划词悬浮窗：已关闭"
    }
}

pub(crate) fn orb_tray_label(enabled: bool) -> &'static str {
    if enabled {
        "桌面悬浮球：已显示"
    } else {
        "桌面悬浮球：已隐藏"
    }
}

pub(crate) fn compute_orb_rect(
    work: placement::WorkArea,
    side: &str,
    y_ratio: f64,
    width: u32,
    height: u32,
) -> placement::SavedBounds {
    let w = width.clamp(1, work.width());
    let h = height.clamp(1, work.height());
    let x = if side == "left" {
        work.left
    } else {
        (work.right - w as i32).max(work.left)
    };
    let margin_y = 24i32.min(((work.height() as i32 - h as i32) / 2).max(0));
    let min_y = work.top + margin_y;
    let max_y = (work.bottom - h as i32 - margin_y).max(min_y);
    let center_y =
        work.top + ((work.height() as f64) * y_ratio.clamp(0.06, 0.94)).round() as i32;
    let y = (center_y - (h as i32) / 2).clamp(min_y, max_y);
    placement::SavedBounds {
        x,
        y,
        width: w,
        height: h,
    }
}

pub(crate) fn pick_saved_monitor(
    saved: placement::SavedBounds,
    monitors: &[placement::SavedBounds],
) -> Option<usize> {
    if let Some(idx) = monitors.iter().position(|m| *m == saved) {
        return Some(idx);
    }
    let cx = saved.x.saturating_add((saved.width as i32) / 2);
    let cy = saved.y.saturating_add((saved.height as i32) / 2);
    monitors.iter().position(|m| {
        cx >= m.x
            && cx < m.x.saturating_add(m.width as i32)
            && cy >= m.y
            && cy < m.y.saturating_add(m.height as i32)
    })
}

pub(crate) fn monitor_full_bounds(m: &tauri::Monitor) -> placement::SavedBounds {
    let pos = m.position();
    let sz = m.size();
    placement::SavedBounds {
        x: pos.x,
        y: pos.y,
        width: sz.width,
        height: sz.height,
    }
}

pub(crate) fn monitor_work_area(m: &tauri::Monitor) -> placement::WorkArea {
    let wa = m.work_area();
    placement::WorkArea {
        left: wa.position.x,
        top: wa.position.y,
        right: wa.position.x + wa.size.width as i32,
        bottom: wa.position.y + wa.size.height as i32,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn clamp_grab_ratio(v: Option<f64>) -> f64 {
    v.filter(|x| x.is_finite()).unwrap_or(0.5).clamp(0.22, 0.78)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn compute_orb_drag_bounds(
    cursor: (i32, i32),
    grab: (f64, f64),
    scale: f64,
    work_y: (i32, i32),
    virt_x: (i32, i32),
) -> placement::SavedBounds {
    let s = if scale.is_finite() && scale > 0.25 {
        scale
    } else {
        1.0
    };
    let w = (ORB_EXPANDED_W * s).round().max(1.0) as u32;
    let h = (ORB_EXPANDED_H * s).round().max(1.0) as u32;
    let rx = grab.0.clamp(0.22, 0.78);
    let ry = grab.1.clamp(0.22, 0.78);
    let raw_x = cursor.0 - ((w as f64) * rx).round() as i32;
    let raw_y = cursor.1 - ((h as f64) * ry).round() as i32;
    let max_x = (virt_x.1 - w as i32).max(virt_x.0);
    let max_y = (work_y.1 - h as i32).max(work_y.0);
    let x = raw_x.clamp(virt_x.0, max_x);
    let y = raw_y.clamp(work_y.0, max_y);
    placement::SavedBounds {
        x,
        y,
        width: w,
        height: h,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn interpolate_orb_snap_rect(
    start: placement::SavedBounds,
    target: placement::SavedBounds,
    step: u32,
    total_steps: u32,
) -> placement::SavedBounds {
    if total_steps == 0 || step >= total_steps {
        return target;
    }
    let t = (step as f64) / (total_steps as f64);
    let ease = 1.0 - (1.0 - t).powi(3);
    let x = start.x + (((target.x - start.x) as f64) * ease).round() as i32;
    let y = start.y + (((target.y - start.y) as f64) * ease).round() as i32;
    placement::SavedBounds {
        x,
        y,
        width: target.width,
        height: target.height,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OrbDropDecision {
    pub(crate) side: &'static str,
    pub(crate) docked: bool,
    pub(crate) x_ratio: Option<f64>,
    pub(crate) y_ratio: f64,
    pub(crate) target_rect: placement::SavedBounds,
}

pub(crate) fn compute_orb_mode_rect(
    work: placement::WorkArea,
    side: &str,
    x_ratio: Option<f64>,
    y_ratio: f64,
    mode: &str,
    scale: f64,
) -> placement::SavedBounds {
    let s = if scale.is_finite() && scale > 0.25 {
        scale
    } else {
        1.0
    };
    let Some(xr) = x_ratio else {
        let (lw, lh) = match mode {
            "expanded" => (ORB_EXPANDED_W, ORB_EXPANDED_H),
            "menu" => (ORB_MENU_W, ORB_MENU_H),
            _ => (ORB_DOCKED_W, ORB_DOCKED_H),
        };
        let phys_w = (lw * s).round().max(1.0) as u32;
        let phys_h = (lh * s).round().max(1.0) as u32;
        return compute_orb_rect(work, side, y_ratio, phys_w, phys_h);
    };

    let exp_w = (ORB_EXPANDED_W * s).round().max(1.0) as u32;
    let exp_h = (ORB_EXPANDED_H * s).round().max(1.0) as u32;
    let exp_cx = work.left + ((work.width() as f64) * xr.clamp(0.02, 0.98)).round() as i32;
    let exp_cy = work.top + ((work.height() as f64) * y_ratio.clamp(0.06, 0.94)).round() as i32;
    let exp_rect = placement::fit_rect(
        placement::SavedBounds {
            x: exp_cx - (exp_w as i32) / 2,
            y: exp_cy - (exp_h as i32) / 2,
            width: exp_w,
            height: exp_h,
        },
        work,
    );
    if mode != "menu" {
        return exp_rect;
    }

    let menu_w = (ORB_MENU_W * s).round().max(1.0) as u32;
    let menu_h = (ORB_MENU_H * s).round().max(1.0) as u32;
    let raw_x = if side == "left" {
        exp_rect.x
    } else {
        exp_rect.x + exp_rect.width as i32 - menu_w as i32
    };
    let raw_y = exp_rect.y + (exp_rect.height as i32) / 2 - (menu_h as i32) / 2;
    placement::fit_rect(
        placement::SavedBounds {
            x: raw_x,
            y: raw_y,
            width: menu_w,
            height: menu_h,
        },
        work,
    )
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) fn decide_orb_drop(
    work: placement::WorkArea,
    current_rect: placement::SavedBounds,
    scale: f64,
) -> OrbDropDecision {
    let s = if scale.is_finite() && scale > 0.25 {
        scale
    } else {
        1.0
    };
    let phys_w = (ORB_EXPANDED_W * s).round().max(1.0) as u32;
    let phys_h = (ORB_EXPANDED_H * s).round().max(1.0) as u32;
    let snap_margin = (ORB_EDGE_SNAP_MARGIN * s).round() as i32;
    let orb_left = current_rect.x;
    let orb_right = current_rect.x + current_rect.width as i32;
    let dist_left = orb_left - work.left;
    let dist_right = work.right - orb_right;
    let cy = current_rect.y + (current_rect.height as i32) / 2;
    let y_ratio = ((cy - work.top) as f64 / work.height().max(1) as f64).clamp(0.06, 0.94);

    if dist_left <= snap_margin && dist_left <= dist_right {
        let target_rect = compute_orb_rect(work, "left", y_ratio, phys_w, phys_h);
        return OrbDropDecision {
            side: "left",
            docked: true,
            x_ratio: None,
            y_ratio,
            target_rect,
        };
    }
    if dist_right <= snap_margin {
        let target_rect = compute_orb_rect(work, "right", y_ratio, phys_w, phys_h);
        return OrbDropDecision {
            side: "right",
            docked: true,
            x_ratio: None,
            y_ratio,
            target_rect,
        };
    }

    let target_rect = placement::fit_rect(
        placement::SavedBounds {
            x: current_rect.x,
            y: current_rect.y,
            width: phys_w,
            height: phys_h,
        },
        work,
    );
    let tcx = target_rect.x + (target_rect.width as i32) / 2;
    let tcy = target_rect.y + (target_rect.height as i32) / 2;
    let side = if tcx < (work.left + work.right) / 2 {
        "left"
    } else {
        "right"
    };
    let x_ratio = ((tcx - work.left) as f64 / work.width().max(1) as f64).clamp(0.02, 0.98);
    let clamped_y_ratio = ((tcy - work.top) as f64 / work.height().max(1) as f64).clamp(0.06, 0.94);
    OrbDropDecision {
        side,
        docked: false,
        x_ratio: Some(x_ratio),
        y_ratio: clamped_y_ratio,
        target_rect,
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) theme: String,               // system | light | dark
    pub(crate) hotkey: String,              // e.g. "Ctrl+Space"
    pub(crate) capture_hotkey: String,      // e.g. "Ctrl+Shift+D"
    pub(crate) client: String,              // last used client id
    pub(crate) default_action: String,      // last used action id
    pub(crate) pinned: bool,                // always on top
    pub(crate) focus_on_open: bool,         // auto focus composer on wake
    pub(crate) zoom_percent: u32,           // 70..=150
    pub(crate) window_mode: String,         // custom | compact | reading
    pub(crate) opacity_percent: u8,         // 100 | 85 | 70
    pub(crate) hide_to_tray: bool,            // true: hide to tray, false: minimize to taskbar
    pub(crate) suspend_in_background: bool,   // true: lower memory & suspend when hidden/inactive
    #[serde(default = "default_true")]
    pub(crate) floating_orb_enabled: bool,    // true: show edge-docking desktop floating orb
    #[serde(default = "default_orb_side")]
    pub(crate) floating_orb_side: String,     // left | right
    #[serde(default)]
    pub(crate) floating_orb_x_ratio: Option<f64>, // None = edge-docked; Some(0.02..=0.98) = free-floating
    #[serde(default = "default_orb_y_ratio")]
    pub(crate) floating_orb_y_ratio: f64,     // 0.06..=0.94 vertical ratio on docked monitor
    #[serde(default)]
    pub(crate) floating_orb_monitor: Option<placement::SavedBounds>, // full physical monitor rect orb was last dropped on
    #[serde(default = "default_true")]
    pub(crate) selection_popup_enabled: bool, // true: show near-cursor toolbar on mouse selection
    pub(crate) selection_popup_mode: String,  // auto | alt | ctrl
    #[serde(default = "default_excluded_apps")]
    pub(crate) selection_excluded_apps: Vec<String>,
    #[serde(default = "default_true")]
    pub(crate) auto_check_updates: bool,      // true: silently check GitHub releases on startup
    pub(crate) feedback_contact: String,      // remembered optional feedback contact
    pub(crate) bounds: Option<placement::SavedBounds>,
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
            floating_orb_enabled: true,
            floating_orb_side: default_orb_side(),
            floating_orb_x_ratio: None,
            floating_orb_y_ratio: default_orb_y_ratio(),
            floating_orb_monitor: None,
            selection_popup_enabled: true,
            selection_popup_mode: "auto".into(),
            selection_excluded_apps: default_excluded_apps(),
            auto_check_updates: true,
            feedback_contact: String::new(),
            bounds: None,
        }
    }
}

#[derive(Serialize, Clone)]
pub(crate) struct SettingsView {
    #[serde(flatten)]
    pub(crate) settings: Settings,
    pub(crate) hotkey_error: Option<String>,
    pub(crate) capture_hotkey_error: Option<String>,
    pub(crate) launch_at_startup: bool,
    pub(crate) actions: Vec<actions::ActionDef>,
    pub(crate) actions_error: Option<String>,
}

#[derive(Default)]
pub(crate) struct SelectionState {
    pub(crate) selected_text: Option<String>,
    pub(crate) context_text: Option<String>,
    pub(crate) include_context: bool,
    pub(crate) custom_instruction: Option<String>,
    pub(crate) custom_action_name: Option<String>,
    pub(crate) sidecar_mode: bool,
    pub(crate) source: Option<String>,
    pub(crate) action_id: String,
    pub(crate) last_owned_prompt: Option<String>,
    pub(crate) last_prefix_instruction: Option<String>,
    pub(crate) version: u64,
}

#[derive(Serialize, Clone)]
pub(crate) struct SelectionUiPayload {
    pub(crate) open: bool,
    pub(crate) action_id: String,
    pub(crate) status: String,
    pub(crate) is_error: bool,
    pub(crate) can_copy: bool,
    pub(crate) can_import: bool,
    pub(crate) has_context: bool,
    pub(crate) include_context: bool,
    pub(crate) sidecar_mode: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) actions: Option<Vec<actions::ActionDef>>,
}

#[derive(Serialize, Clone)]
pub(crate) struct QuickbarShowPayload {
    pub(crate) text: String,
    pub(crate) client: String,
    pub(crate) theme: String,
    pub(crate) source_app: Option<String>,
    pub(crate) actions: Vec<actions::ActionDef>,
}

#[derive(Default)]
pub(crate) struct QuickbarState {
    pub(crate) anchor: Option<selbar::SelectionAnchor>,
    pub(crate) visible: bool,
    pub(crate) card_open: bool,
    pub(crate) pinned: bool,
    pub(crate) user_moved: bool,
    pub(crate) last_programmatic_pos: Option<(i32, i32)>,
    pub(crate) selected_text: String,
    pub(crate) client: String,
    pub(crate) source_app: Option<String>,
}

#[derive(Serialize, Clone)]
pub(crate) struct OrbInitPayload {
    pub(crate) side: String,
    pub(crate) docked: bool,
    pub(crate) theme: String,
    pub(crate) main_open: bool,
    pub(crate) selection_popup_enabled: bool,
}

pub(crate) fn config_dir(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("POCKETAI_CONFIG_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    app.path().app_config_dir().ok()
}

pub(crate) fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    config_dir(app).map(|d| d.join("settings.json"))
}

pub(crate) fn actions_path(app: &AppHandle) -> Option<PathBuf> {
    config_dir(app).map(|d| d.join("actions.json"))
}

pub(crate) fn load_settings_from_path(path: &Path) -> Settings {
    let mut s: Settings = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    if !matches!(s.selection_popup_mode.as_str(), "auto" | "alt" | "ctrl") {
        s.selection_popup_mode = "auto".into();
    }
    if s.floating_orb_side != "left" {
        s.floating_orb_side = "right".into();
    }
    s.floating_orb_x_ratio = s
        .floating_orb_x_ratio
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(0.02, 0.98));
    if !s.floating_orb_y_ratio.is_finite() {
        s.floating_orb_y_ratio = default_orb_y_ratio();
    } else {
        s.floating_orb_y_ratio = s.floating_orb_y_ratio.clamp(0.06, 0.94);
    }
    s
}

pub(crate) fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .map(|p| load_settings_from_path(&p))
        .unwrap_or_default()
}

pub(crate) fn save_settings_to_path(path: &Path, s: &Settings) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(s).map_err(|_| "序列化设置失败")?;
    actions::atomic_write_bytes(path, &bytes)
}

// At most one snapshot waiting behind an active write. Consume the slot only
// AFTER taking the I/O lock: the shutdown flush cannot overtake an older write.
// The worker never touches AppState or a window, including on exit.
pub(crate) struct SettingsWriter {
    pub(crate) path: Option<PathBuf>,
    pub(crate) pending: Mutex<Option<Settings>>,
    pub(crate) scheduled: AtomicBool,
    pub(crate) io: Mutex<()>,
}

impl SettingsWriter {
    pub(crate) fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            pending: Mutex::new(None),
            scheduled: AtomicBool::new(false),
            io: Mutex::new(()),
        }
    }

    pub(crate) fn enqueue(self: &Arc<Self>, settings: &MutexGuard<'_, Settings>) {
        // Dirty and scheduled are separate: a failed write can leave a dirty
        // snapshot with no worker, so the next enqueue must restart the worker.
        *lock(&self.pending) = Some((**settings).clone());
        if !self.scheduled.swap(true, Ordering::AcqRel) {
            let writer = Arc::clone(self);
            tauri::async_runtime::spawn_blocking(move || writer.flush());
        }
    }

    pub(crate) fn flush(&self) {
        let _io = lock(&self.io);
        self.scheduled.store(false, Ordering::Release);
        let Some(snapshot) = lock(&self.pending).take() else { return };
        let result = self.path.as_deref()
            .ok_or_else(|| "无法定位设置文件".to_string())
            .and_then(|path| save_settings_to_path(path, &snapshot));
        if let Err(error) = result {
            // Never overwrite a more recent snapshot that arrived during I/O.
            lock(&self.pending).get_or_insert(snapshot);
            eprintln!("pocketAI: {error} 保留未写入的设置以便重试");
        }
    }
}

// Enforce enqueue order at compile time: detached snapshots can arrive late
// and overwrite a newer client, hotkey, or window preset.
pub(crate) fn save_settings(app: &AppHandle, s: &MutexGuard<'_, Settings>) {
    app.state::<AppState>().settings_writer.enqueue(s);
}

pub(crate) fn compute_quickbar_pill_width(actions: &[crate::actions::ActionDef]) -> f64 {
    const PILL_MAX_ACTIONS: usize = 4;
    const PILL_BASE_W: f64 = 562.0;
    let units: usize = actions
        .iter()
        .filter(|a| a.id != "question")
        .take(PILL_MAX_ACTIONS)
        .map(|a| a.name.chars().count().clamp(2, 6))
        .sum();
    let total_units = if units == 0 { 8 } else { units };
    let extra = total_units.saturating_sub(8) as f64;
    (PILL_BASE_W + extra * 13.0).min(700.0)
}

pub(crate) fn theme_of(mode: &str) -> Option<Theme> {
    match mode {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

#[cfg(not(windows))]
pub(crate) fn surface_color_for(theme: Theme) -> Color {
    match theme {
        Theme::Dark => Color(20, 20, 21, 255),
        _ => Color(255, 255, 255, 255),
    }
}

pub(crate) fn sync_window_bg(window: &Window, mode: &str) {
    #[cfg(windows)]
    {
        let _ = mode;
        let _ = window.set_background_color(Some(Color(0, 0, 0, 0)));
    }
    #[cfg(not(windows))]
    {
        let resolved = theme_of(mode).unwrap_or_else(|| window.theme().unwrap_or(Theme::Light));
        let _ = window.set_background_color(Some(surface_color_for(resolved)));
    }
}
