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
mod selbar;
mod selection;
mod startup;
mod updater;

const TITLEBAR_H: f64 = 40.0;
const ACTIONBAR_H: f64 = 40.0;
#[cfg(windows)]
const WIN_GUTTER: f64 = 12.0;
#[cfg(not(windows))]
const WIN_GUTTER: f64 = 0.0;
#[cfg(windows)]
const WIN_BORDER: f64 = 1.0;
#[cfg(not(windows))]
const WIN_BORDER: f64 = 0.0;
#[cfg(windows)]
const SITE_CORNER_RADIUS: u32 = 15;
const WIN_W: f64 = 440.0;
const WIN_H: f64 = 720.0;
const READING_W: f64 = 760.0;
const READING_H: f64 = 780.0;
const QUICKBAR_PILL_W: f64 = 562.0;
const QUICKBAR_PILL_H: f64 = 60.0;
const ORB_DOCKED_W: f64 = 24.0;
const ORB_DOCKED_H: f64 = 64.0;
const ORB_EXPANDED_W: f64 = 64.0;
const ORB_EXPANDED_H: f64 = 64.0;
const ORB_MENU_W: f64 = 240.0;
const ORB_MENU_H: f64 = 180.0;
const ORB_EDGE_SNAP_MARGIN: f64 = 48.0;
const HIDE_SUSPEND_DELAY_SECS: u64 = 30;
const SWITCH_SUSPEND_DELAY_SECS: u64 = 15;

fn outer_size_for_card(w: f64, h: f64) -> (f64, f64) {
    (w + WIN_GUTTER * 2.0, h + WIN_GUTTER * 2.0)
}

#[cfg(windows)]
const WIN_FRAME_INIT_JS: &str = "if(document.documentElement){document.documentElement.dataset.winFrame='true';}else{document.addEventListener('readystatechange',function(){if(document.documentElement)document.documentElement.dataset.winFrame='true';},{once:true});}";

#[cfg(windows)]
fn site_corner_clip_script(initial_radius: u32) -> String {
    format!(
        r#"(function(){{
  if (window !== window.top) return;
  if (window.__pocketaiSetCornerRadius) {{
    window.__pocketaiSetCornerRadius({initial_radius});
    return;
  }}
  var curRadius = {initial_radius};
  var htmlTransEl = null;
  var clipEl = null;
  var bodyBgEl = null;
  var syncScheduled = false;
  var booted = false;
  var inlineStyles = [];

  function findNonce() {{
    var n = document.querySelector('style[nonce],script[nonce]');
    return n ? (n.nonce || n.getAttribute('nonce') || '') : '';
  }}

  function ensureStyle(id) {{
    var el = document.getElementById(id);
    if (!el) {{
      el = document.createElement('style');
      el.id = id;
      var nonce = findNonce();
      if (nonce) el.setAttribute('nonce', nonce);
    }}
    if (!el.isConnected) {{
      var parent = document.head || document.documentElement;
      if (parent) parent.appendChild(el);
    }}
    return el;
  }}

  function isColored(c) {{
    if (!c || c === 'transparent') return false;
    return !/^rgba\([^)]*,\s*0(?:\.0+)?\s*\)$/i.test(c);
  }}

  function syncSiteBg() {{
    syncScheduled = false;
    if (curRadius <= 0 || !document.documentElement) {{
      if (bodyBgEl) bodyBgEl.textContent = '';
      return;
    }}
    htmlTransEl = ensureStyle('__pocketai_html_transparent__');
    bodyBgEl = ensureStyle('__pocketai_body_bg__');
    bodyBgEl.disabled = true;
    htmlTransEl.disabled = true;
    var hBg = '';
    var scheme = '';
    try {{
      var hs = getComputedStyle(document.documentElement);
      hBg = hs.backgroundColor;
      scheme = (hs.colorScheme || '').trim().toLowerCase();
    }} catch (_) {{}}
    htmlTransEl.disabled = false;
    var bBg = '';
    var bOverflow = '';
    try {{
      if (document.body) {{
        var bs = getComputedStyle(document.body);
        bBg = bs.backgroundColor;
        bOverflow = bs.overflowY;
      }}
    }} catch (_) {{}}
    var rules = '';
    if (isColored(hBg) && !isColored(bBg)) {{
      rules = 'body{{background-color:' + hBg + ';}}';
    }} else if (!isColored(hBg) && !isColored(bBg) && scheme.indexOf('dark') !== 0) {{
      rules = 'body{{background-color:#ffffff;}}';
    }}
    if (document.body && bOverflow === 'visible') {{
      rules += 'body{{overflow-y:auto;overflow-x:hidden;}}';
    }}
    if (bodyBgEl.textContent !== rules) bodyBgEl.textContent = rules;
    bodyBgEl.disabled = false;
  }}

  function scheduleSyncBg() {{
    if (syncScheduled) return;
    syncScheduled = true;
    Promise.resolve().then(syncSiteBg);
  }}

  function setInline(el, name, value) {{
    var st = el.style;
    var prev = st.getPropertyValue(name), priority = st.getPropertyPriority(name);
    st.setProperty(name, value, 'important');
    inlineStyles.push([el, name, prev, priority, st.getPropertyValue(name)]);
  }}

  function restoreInline() {{
    for (var [el,name,value,priority,ours] of inlineStyles) {{
      var st = el.style;
      if (st.getPropertyValue(name) === ours && st.getPropertyPriority(name) === 'important') {{
        st.setProperty(name, value, priority);
      }}
    }}
    inlineStyles = [];
  }}

  function applyInlineFallback(r) {{
    var root = document.documentElement;
    setInline(root, 'background-color', 'transparent');
    setInline(root, 'background-image', 'linear-gradient(transparent,transparent)');
    setInline(root, 'height', '100%');
    setInline(root, 'overflow', 'hidden');
    if (document.body) {{
      setInline(document.body, 'height', '100%');
      setInline(document.body, 'clip-path', 'inset(0px round 0px 0px ' + r + 'px ' + r + 'px)');
    }}
  }}

  function applyRadius(r) {{
    var next = Number(r) > 0 ? Math.round(Number(r)) : 0;
    if (next === curRadius && clipEl && clipEl.isConnected && htmlTransEl.isConnected &&
        bodyBgEl.isConnected && (next === 0 || (clipEl.sheet && clipEl.textContent))) return;
    curRadius = next;
    if (!document.documentElement) return;
    restoreInline();
    htmlTransEl = ensureStyle('__pocketai_html_transparent__');
    clipEl = ensureStyle('__pocketai_corner_clip__');
    bodyBgEl = ensureStyle('__pocketai_body_bg__');
    if (curRadius > 0) {{
      htmlTransEl.textContent = 'html{{background-color:transparent!important;background-image:linear-gradient(transparent,transparent)!important;}}';
      clipEl.textContent = 'html{{height:100%!important;overflow:hidden!important;}}body{{height:100%!important;margin:0;clip-path:inset(0px round 0px 0px ' + curRadius + 'px ' + curRadius + 'px)!important;}}';
      if (!clipEl.sheet) applyInlineFallback(curRadius);
      scheduleSyncBg();
    }} else {{
      htmlTransEl.textContent = '';
      clipEl.textContent = '';
      bodyBgEl.textContent = '';
    }}
  }}

  window.__pocketaiSetCornerRadius = applyRadius;

  function boot() {{
    if (!document.documentElement) return;
    applyRadius(curRadius);
    if (booted) return;
    booted = true;
    if (typeof MutationObserver !== 'undefined') {{
      var obs = new MutationObserver(scheduleSyncBg);
      obs.observe(document.documentElement, {{
        attributes: true,
        attributeFilter: ['class', 'style', 'data-theme', 'data-color-mode']
      }});
    }}
    if (typeof window.matchMedia === 'function') {{
      try {{
        var mq = window.matchMedia('(prefers-color-scheme: dark)');
        if (mq.addEventListener) mq.addEventListener('change', scheduleSyncBg);
      }} catch (_) {{}}
    }}
  }}

  if (document.documentElement) {{
    boot();
  }}
  document.addEventListener('DOMContentLoaded', function() {{
    boot();
    scheduleSyncBg();
  }}, {{ once: true }});
  window.addEventListener('load', function() {{
    boot();
    scheduleSyncBg();
  }}, {{ once: true }});
}})();"#
    )
}

static ACTION_BAR_OPEN: AtomicBool = AtomicBool::new(false);
static ACTIVE_SIDECAR: AtomicBool = AtomicBool::new(false);
static MAIN_MAXIMIZED: AtomicBool = AtomicBool::new(false);
static PROGRAMMATIC_RESIZE_GEN: AtomicU64 = AtomicU64::new(0);
static VISIBILITY_GEN: AtomicU64 = AtomicU64::new(0);
static FOCUS_GEN: AtomicU64 = AtomicU64::new(0);
static QUICKBAR_PROGRAMMATIC_MOVE: AtomicBool = AtomicBool::new(false);
static ORB_DRAGGING: AtomicBool = AtomicBool::new(false);
static ORB_DRAG_GEN: AtomicU64 = AtomicU64::new(0);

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
    #[cfg(windows)]
    rounded_corners: Option<bool>,
}

#[derive(Default)]
struct RuntimeCache {
    bounds_save: BoundsSave,
    hide_timer: Option<tauri::async_runtime::JoinHandle<()>>,
    inactive_timers: [Option<tauri::async_runtime::JoinHandle<()>>; 4],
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

fn default_true() -> bool {
    true
}

fn default_orb_side() -> String {
    "right".into()
}

fn default_orb_y_ratio() -> f64 {
    0.62
}

fn default_excluded_apps() -> Vec<String> {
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

fn normalize_excluded_app(raw: &str) -> Option<String> {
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

fn quickbar_tray_label(enabled: bool) -> &'static str {
    if enabled {
        "划词悬浮窗：已开启"
    } else {
        "划词悬浮窗：已关闭"
    }
}

fn orb_tray_label(enabled: bool) -> &'static str {
    if enabled {
        "桌面悬浮球：已显示"
    } else {
        "桌面悬浮球：已隐藏"
    }
}

fn compute_orb_rect(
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

fn pick_saved_monitor(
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

fn monitor_full_bounds(m: &tauri::Monitor) -> placement::SavedBounds {
    let pos = m.position();
    let sz = m.size();
    placement::SavedBounds {
        x: pos.x,
        y: pos.y,
        width: sz.width,
        height: sz.height,
    }
}

fn monitor_work_area(m: &tauri::Monitor) -> placement::WorkArea {
    let wa = m.work_area();
    placement::WorkArea {
        left: wa.position.x,
        top: wa.position.y,
        right: wa.position.x + wa.size.width as i32,
        bottom: wa.position.y + wa.size.height as i32,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn clamp_grab_ratio(v: Option<f64>) -> f64 {
    v.filter(|x| x.is_finite()).unwrap_or(0.5).clamp(0.22, 0.78)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn compute_orb_drag_bounds(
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
fn interpolate_orb_snap_rect(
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
struct OrbDropDecision {
    side: &'static str,
    docked: bool,
    x_ratio: Option<f64>,
    y_ratio: f64,
    target_rect: placement::SavedBounds,
}

fn compute_orb_mode_rect(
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
fn decide_orb_drop(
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
    hide_to_tray: bool,            // true: hide to tray, false: minimize to taskbar
    suspend_in_background: bool,   // true: lower memory & suspend when hidden/inactive
    #[serde(default = "default_true")]
    floating_orb_enabled: bool,    // true: show edge-docking desktop floating orb
    #[serde(default = "default_orb_side")]
    floating_orb_side: String,     // left | right
    #[serde(default)]
    floating_orb_x_ratio: Option<f64>, // None = edge-docked; Some(0.02..=0.98) = free-floating
    #[serde(default = "default_orb_y_ratio")]
    floating_orb_y_ratio: f64,     // 0.06..=0.94 vertical ratio on docked monitor
    #[serde(default)]
    floating_orb_monitor: Option<placement::SavedBounds>, // full physical monitor rect orb was last dropped on
    #[serde(default = "default_true")]
    selection_popup_enabled: bool, // true: show near-cursor toolbar on mouse selection
    selection_popup_mode: String,  // auto | alt | ctrl
    #[serde(default = "default_excluded_apps")]
    selection_excluded_apps: Vec<String>,
    #[serde(default = "default_true")]
    auto_check_updates: bool,      // true: silently check GitHub releases on startup
    feedback_contact: String,      // remembered optional feedback contact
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

#[derive(Serialize, Clone)]
struct QuickbarShowPayload {
    text: String,
    client: String,
    theme: String,
    source_app: Option<String>,
    actions: Vec<actions::ActionDef>,
}

#[derive(Default)]
struct QuickbarState {
    anchor: Option<selbar::SelectionAnchor>,
    visible: bool,
    card_open: bool,
    pinned: bool,
    user_moved: bool,
    last_programmatic_pos: Option<(i32, i32)>,
    selected_text: String,
    client: String,
    source_app: Option<String>,
}

#[derive(Serialize, Clone)]
struct OrbInitPayload {
    side: String,
    docked: bool,
    theme: String,
    main_open: bool,
    selection_popup_enabled: bool,
}

struct AppState {
    window_tasks: Mutex<WindowTasks>,
    prediction_creation: [tokio::sync::Mutex<()>; 4],
    settings_writer: Arc<SettingsWriter>,
    settings: Mutex<Settings>,
    actions: Mutex<actions::ActionCatalog>,
    selection: Mutex<SelectionState>,
    quickbar: Mutex<QuickbarState>,
    quickbar_create_lock: tokio::sync::Mutex<()>,
    orb_create_lock: tokio::sync::Mutex<()>,
    runtime: Mutex<RuntimeCache>,
    bridge: Arc<bridge::BridgeShared>,
    hotkey_paused: AtomicBool,
    startup_hotkey_error: Mutex<Option<String>>,
    startup_capture_error: Mutex<Option<String>>,
    latest_update: Mutex<Option<updater::UpdateCheckResult>>,
    tray_quickbar_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    tray_orb_item: Mutex<Option<MenuItem<tauri::Wry>>>,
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

fn load_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .map(|p| load_settings_from_path(&p))
        .unwrap_or_default()
}

fn save_settings_to_path(path: &Path, s: &Settings) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(s).map_err(|_| "序列化设置失败")?;
    actions::atomic_write_bytes(path, &bytes)
}

// At most one snapshot waiting behind an active write. Consume the slot only
// AFTER taking the I/O lock: the shutdown flush cannot overtake an older write.
// The worker never touches AppState or a window, including on exit.
struct SettingsWriter {
    path: Option<PathBuf>,
    pending: Mutex<Option<Settings>>,
    scheduled: AtomicBool,
    io: Mutex<()>,
}

impl SettingsWriter {
    fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            pending: Mutex::new(None),
            scheduled: AtomicBool::new(false),
            io: Mutex::new(()),
        }
    }

    fn enqueue(self: &Arc<Self>, settings: &MutexGuard<'_, Settings>) {
        // Dirty and scheduled are separate: a failed write can leave a dirty
        // snapshot with no worker, so the next enqueue must restart the worker.
        *lock(&self.pending) = Some((**settings).clone());
        if !self.scheduled.swap(true, Ordering::AcqRel) {
            let writer = Arc::clone(self);
            tauri::async_runtime::spawn_blocking(move || writer.flush());
        }
    }

    fn flush(&self) {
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
fn save_settings(app: &AppHandle, s: &MutexGuard<'_, Settings>) {
    app.state::<AppState>().settings_writer.enqueue(s);
}

fn theme_of(mode: &str) -> Option<Theme> {
    match mode {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

#[cfg(not(windows))]
fn surface_color_for(theme: Theme) -> Color {
    match theme {
        Theme::Dark => Color(20, 20, 21, 255),
        _ => Color(255, 255, 255, 255),
    }
}

fn sync_window_bg(window: &Window, mode: &str) {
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

// ---------------------------------------------------------------- hotkeys

fn unregister_all_hotkeys(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (toggle, capture) = {
        let s = state.settings.lock().unwrap();
        (s.hotkey.clone(), s.capture_hotkey.clone())
    };
    let gs = app.global_shortcut();
    for raw in [toggle, capture] {
        if let Ok(sc) = raw.parse::<Shortcut>() {
            let _ = gs.unregister(sc);
        }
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
    let (def_w, def_h) = outer_size_for_card(WIN_W, WIN_H);
    let s = window
        .inner_size()
        .unwrap_or(PhysicalSize::new((def_w * scale) as u32, (def_h * scale) as u32));
    (s.width as f64 / scale, s.height as f64 / scale)
}

fn current_frame_inset(is_maximized: bool) -> f64 {
    if is_maximized {
        0.0
    } else {
        WIN_GUTTER + WIN_BORDER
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
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let (w, h) = logical_size(window);
    let is_max = window.is_maximized().unwrap_or(false);
    if MAIN_MAXIMIZED.swap(is_max, Ordering::SeqCst) != is_max {
        let _ = app.emit_to("ui", "window-maximized", is_max);
    }
    let inset = current_frame_inset(is_max);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let site_y = inset + top_h;
    let site_h = (h - inset * 2.0 - top_h).max(0.0);
    #[cfg(windows)]
    let (ui_x, ui_y, ui_w, ui_h) = (0.0, 0.0, w, h);
    #[cfg(not(windows))]
    let (ui_x, ui_y, ui_w, ui_h) = (0.0, 0.0, w, top_h);
    let ui_key = encode_layout_key(ui_x, ui_y, ui_w, ui_h);
    let site_key = encode_layout_key(inset, site_y, inner_w, site_h);

    let state = app.state::<AppState>();
    let active_id = lock(&state.settings).client.clone();
    let active_idx = client_index(&active_id);
    let in_sidecar = ACTIVE_SIDECAR.load(Ordering::SeqCst);
    #[cfg(windows)]
    let want_rounded = !is_max;

    let (need_ui, need_site, need_round_sync) = {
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
        #[cfg(windows)]
        let need_round_sync = if slot.rounded_corners != Some(want_rounded) {
            slot.rounded_corners = Some(want_rounded);
            true
        } else {
            false
        };
        #[cfg(not(windows))]
        let need_round_sync = false;
        (need_ui, need_site, need_round_sync)
    };

    if need_ui && let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_bounds(Rect {
            position: Position::Logical(LogicalPosition::new(ui_x, ui_y)),
            size: Size::Logical(LogicalSize::new(ui_w, ui_h)),
        });
    }
    // Only resize the currently active webview; hidden/suspended webviews sync lazily on switch.
    if (need_site || need_round_sync)
        && let Some(site) = app.get_webview(&active_webview_label(&active_id))
    {
        if need_site {
            let _ = site.set_bounds(Rect {
                position: Position::Logical(LogicalPosition::new(inset, site_y)),
                size: Size::Logical(LogicalSize::new(inner_w, site_h)),
            });
        }
        #[cfg(windows)]
        if need_round_sync {
            let r = if want_rounded { SITE_CORNER_RADIUS } else { 0 };
            let _ = site.eval(format!(
                "window.__pocketaiSetCornerRadius&&window.__pocketaiSetCornerRadius({r})"
            ));
        }
    }
}

fn schedule_focus_composer(app: &AppHandle, client_id: String) {
    let should_focus = app.state::<AppState>().settings.lock().unwrap().focus_on_open;
    if !should_focus || !main_is_open(app) {
        return;
    }
    let my_gen = FOCUS_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if FOCUS_GEN.load(Ordering::SeqCst) != my_gen {
            return;
        }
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
    if let Some(old) = lock(&state.runtime).hide_timer.take() {
        old.abort();
    }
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
    let owner = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(HIDE_SUSPEND_DELAY_SECS)).await;
        // Cancellation cannot retract a closure already in the event queue.
        // Recheck the generation on the UI thread before changing visibility.
        let app = owner.clone();
        let _ = owner.run_on_main_thread(move || {
            if VISIBILITY_GEN.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let state = app.state::<AppState>();
            if !lock(&state.settings).suspend_in_background {
                return;
            }
            let Some(w) = app.get_window("main") else { return };
            if w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false) {
                return;
            }
            for (idx, client) in clients::ALL.iter().enumerate() {
                let Some(v) = app.get_webview(&format!("site-{}", client.id)) else { continue };
                {
                    let mut rt = lock(&state.runtime);
                    let slot = &mut rt.clients[idx];
                    if slot.suspended {
                        continue;
                    }
                    slot.suspended = true;
                    slot.low_mem = true;
                }
                memory::try_suspend(&v);
            }
        });
    });
    let mut rt = lock(&state.runtime);
    if VISIBILITY_GEN.load(Ordering::SeqCst) == my_gen {
        rt.hide_timer = Some(task);
    } else {
        task.abort();
    }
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
    let owner = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(SWITCH_SUSPEND_DELAY_SECS)).await;
        let app = owner.clone();
        let _ = owner.run_on_main_thread(move || {
            let state = app.state::<AppState>();
            {
                let s = lock(&state.settings);
                if !s.suspend_in_background || s.client == inactive_id {
                    return;
                }
            }
            let Some(v) = app.get_webview(&format!("site-{inactive_id}")) else { return };
            {
                let mut rt = lock(&state.runtime);
                let slot = &mut rt.clients[inactive_idx];
                if slot.suspend_gen != my_gen || slot.visible || slot.suspended {
                    return;
                }
                slot.suspended = true;
                slot.low_mem = true;
            }
            memory::try_suspend(&v);
        });
    });
    let mut rt = lock(&state.runtime);
    if rt.clients[inactive_idx].suspend_gen != my_gen {
        task.abort();
    } else if let Some(old) = rt.inactive_timers[inactive_idx].replace(task) {
        old.abort();
    }
}

/// One worker per burst. Move events extend the deadline without discarding
/// the resize intent. A programmatic resize supersedes earlier manual input.
#[derive(Default)]
struct BoundsSave {
    deadline: Option<tokio::time::Instant>,
    manual_resize: bool,
}

impl BoundsSave {
    fn schedule(&mut self, resized: bool, programmatic: bool) -> bool {
        if resized {
            self.manual_resize = !programmatic;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_millis(400);
        self.deadline.replace(deadline).is_none()
    }

    fn poll(&mut self) -> Result<bool, tokio::time::Instant> {
        if let Some(deadline) = self.deadline
            && deadline > tokio::time::Instant::now()
        {
            return Err(deadline);
        }
        self.deadline = None;
        Ok(std::mem::take(&mut self.manual_resize))
    }
}

fn schedule_bounds_save(app: &AppHandle, resized: bool) {
    let state = app.state::<AppState>();
    let programmatic = PROGRAMMATIC_RESIZE_GEN.load(Ordering::SeqCst) != 0;
    if !lock(&state.runtime).bounds_save.schedule(resized, programmatic) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let deadline = lock(&app.state::<AppState>().runtime).bounds_save.deadline;
            let Some(deadline) = deadline else { return };
            tokio::time::sleep_until(deadline).await;
            // Do not consume manual_resize on the worker. Hide/quit may need
            // to settle it before this callback runs on the window thread.
            let ui = app.clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            if app.run_on_main_thread(move || {
                let _ = tx.send(settle_bounds(&ui, false));
            }).is_err() {
                return;
            }
            if !matches!(rx.await, Ok(false)) {
                return;
            }
        }
    });
}

fn flush_pending_bounds_save(app: &AppHandle) {
    settle_bounds(app, true);
}

fn settle_bounds(app: &AppHandle, force: bool) -> bool {
    let Some(state) = app.try_state::<AppState>() else { return true };
    let manual = {
        let mut rt = lock(&state.runtime);
        let pending = &mut rt.bounds_save;
        if pending.deadline.is_none() {
            return true;
        }
        if force {
            pending.deadline = None;
        }
        match pending.poll() {
            Ok(value) => value,
            Err(_) => return false,
        }
    };
    let Some(window) = app.get_window("main") else { return true };
    if !window.is_visible().unwrap_or(false) {
        return true;
    }
    if let Some(bounds) = placement::capture_bounds(&window) {
        let changed = {
            let mut s = lock(&state.settings);
            let changed = manual && PROGRAMMATIC_RESIZE_GEN.load(Ordering::SeqCst) == 0
                && s.window_mode != "custom";
            if changed || s.bounds != Some(bounds) {
                s.bounds = Some(bounds);
                if changed {
                    s.window_mode = "custom".into();
                }
                save_settings(app, &s);
            }
            changed
        };
        if changed {
            let _ = app.emit_to("settings", "window-mode-changed", "custom");
        }
    }
    true
}

// WebView2 creation pumps native events. A synchronous lock around add_child
// deadlocks on re-entry. Nested commands only enqueue and return to the pump.
type WindowTask = Box<dyn FnOnce(&AppHandle) + Send>;

#[derive(Default)]
struct WindowTasks {
    active: bool,
    pending: std::collections::VecDeque<WindowTask>,
}

fn drain_window_tasks(app: &AppHandle) {
    let state = app.state::<AppState>();
    loop {
        let next = {
            let mut tasks = lock(&state.window_tasks);
            match tasks.pending.pop_front() {
                Some(task) => task,
                None => {
                    tasks.active = false;
                    return;
                }
            }
        };
        next(app);
    }
}

fn post_window_task(app: &AppHandle, task: WindowTask) -> Result<(), String> {
    // Never invoke `drain_window_tasks` inline on the caller's main-thread stack:
    // `tauri-runtime-wry`'s `run_on_main_thread` executes synchronously when already
    // on the main thread, which deadlocks WebView2 if called inside `WebMessageReceived`
    // and `add_child` pumps `CreateCoreWebView2Controller`. Hopping through Tokio
    // guarantees `run_on_main_thread` always posts asynchronously via the event loop.
    let should_dispatch = {
        let state = app.state::<AppState>();
        let mut tasks = lock(&state.window_tasks);
        tasks.pending.push_back(task);
        if tasks.active {
            false
        } else {
            tasks.active = true;
            true
        }
    };
    if should_dispatch {
        let owner = app.clone();
        tauri::async_runtime::spawn(async move {
            let ui_owner = owner.clone();
            if owner
                .run_on_main_thread(move || drain_window_tasks(&ui_owner))
                .is_err()
            {
                let state = owner.state::<AppState>();
                let mut tasks = lock(&state.window_tasks);
                tasks.pending.clear();
                tasks.active = false;
            }
        });
    }
    Ok(())
}

async fn on_window_thread<T: Send + 'static>(
    app: &AppHandle,
    task: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    post_window_task(app, Box::new(move |owner| {
        if !tx.is_closed() {
            let _ = tx.send(task(owner));
        }
    }))?;
    rx.await.map_err(|_| "窗口操作已取消".to_owned())?
}

fn reconcile_view(app: &AppHandle, window: &Window, id: &str, sidecar: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let current = lock(&state.settings).client == id;
    let visible = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true);
    if !current || !visible {
        let label = if sidecar { format!("sidecar-{id}") } else { format!("site-{id}") };
        if let Some(view) = app.get_webview(&label) {
            view.hide().map_err(|e| e.to_string())?;
        }
        let mut rt = lock(&state.runtime);
        let slots = if sidecar { &mut rt.sidecars } else { &mut rt.clients };
        slots[client_index(id)].visible = false;
    }
    if current { Ok(()) } else { Err("客户端已切换".into()) }
}

// All changes to settings.client, visibility and the selected tab share the
// same UI task. Roll back the selection if construction failed.
fn activate_client(app: &AppHandle, id: &str, sidecar: bool, fresh: bool, url: Option<&str>) -> Result<(), String> {
    clients::find(id).ok_or("未知客户端")?;
    let w = app.get_window("main").ok_or("main window missing")?;
    let state = app.state::<AppState>();
    let previous = std::mem::replace(&mut lock(&state.settings).client, id.to_owned());
    let result = if sidecar {
        show_sidecar(app, &w, id, fresh, url)
    } else {
        show_client(app, &w, id)
    };
    if let Err(error) = result {
        let mut settings = lock(&state.settings);
        if settings.client == id {
            settings.client = previous.clone();
            save_settings(app, &settings);
            drop(settings);
            let _ = app.emit_to("ui", "client-changed", &previous);
            if let Err(restore) = show_client(app, &w, &previous) {
                return Err(format!("{error}，恢复原客户端失败：{restore}"));
            }
        }
        return Err(error);
    }
    if previous != id {
        save_settings(app, &lock(&state.settings));
    }
    let _ = app.emit_to("ui", "client-changed", id);
    Ok(())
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
    let is_max = window.is_maximized().unwrap_or(false);
    let inset = current_frame_inset(is_max);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let site_y = inset + top_h;
    let site_h = (h - inset * 2.0 - top_h).max(0.0);
    let site_key = encode_layout_key(inset, site_y, inner_w, site_h);
    #[cfg(windows)]
    let want_rounded = !is_max;

    let mut just_created = false;
    if app.get_webview(&label).is_none() {
        let url = Url::parse(target.home).map_err(|e| e.to_string())?;
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut wb = WebviewBuilder::new(&label, WebviewUrl::External(url))
            .zoom_hotkeys_enabled(true)
            .accept_first_mouse(true);
        #[cfg(windows)]
        {
            let init_r = if want_rounded { SITE_CORNER_RADIUS } else { 0 };
            wb = wb
                .transparent(true)
                .initialization_script(site_corner_clip_script(init_r))
                .on_page_load(|webview, _payload| {
                    let r = if MAIN_MAXIMIZED.load(Ordering::SeqCst) {
                        0
                    } else {
                        SITE_CORNER_RADIUS
                    };
                    let _ = webview.eval(format!(
                        "window.__pocketaiSetCornerRadius&&window.__pocketaiSetCornerRadius({r})"
                    ));
                });
        }
        let created = window
            .add_child(
                wb,
                LogicalPosition::new(inset, site_y),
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
        #[cfg(windows)]
        {
            slot.rounded_corners = Some(want_rounded);
        }
        slot.suspend_gen += 1;
        just_created = true;
    }

    for (idx, c) in clients::ALL.iter().enumerate() {
        if idx == target_idx {
            if just_created {
                continue;
            }
            let (need_resume, need_zoom, need_layout, need_show, need_round_sync) = {
                let mut rt = lock(&state.runtime);
                if let Some(timer) = rt.inactive_timers[idx].take() {
                    timer.abort();
                }
                let slot = &mut rt.clients[idx];
                slot.suspend_gen += 1;
                let need_resume = slot.suspended || slot.low_mem;
                let need_zoom = slot.zoom_percent != zoom_percent;
                let need_layout = slot.layout_key != Some(site_key);
                let need_show = !slot.visible;
                #[cfg(windows)]
                let need_round_sync = if slot.rounded_corners != Some(want_rounded) {
                    slot.rounded_corners = Some(want_rounded);
                    true
                } else {
                    false
                };
                #[cfg(not(windows))]
                let need_round_sync = false;
                slot.suspended = false;
                slot.low_mem = false;
                slot.visible = true;
                slot.zoom_percent = zoom_percent;
                slot.layout_key = Some(site_key);
                (need_resume, need_zoom, need_layout, need_show, need_round_sync)
            };
            if let Some(v) = app.get_webview(&label) {
                if need_resume {
                    memory::resume(&v);
                }
                if need_layout {
                    let _ = v.set_bounds(Rect {
                        position: Position::Logical(LogicalPosition::new(inset, site_y)),
                        size: Size::Logical(LogicalSize::new(inner_w, site_h)),
                    });
                }
                #[cfg(windows)]
                if need_round_sync {
                    let r = if want_rounded { SITE_CORNER_RADIUS } else { 0 };
                    let _ = v.eval(format!(
                        "window.__pocketaiSetCornerRadius&&window.__pocketaiSetCornerRadius({r})"
                    ));
                }
                #[cfg(not(windows))]
                let _ = need_round_sync;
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
    reconcile_view(app, window, id, false)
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
    let is_max = window.is_maximized().unwrap_or(false);
    let inset = current_frame_inset(is_max);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let site_y = inset + top_h;
    let site_h = (h - inset * 2.0 - top_h).max(0.0);
    let site_key = encode_layout_key(inset, site_y, inner_w, site_h);
    #[cfg(windows)]
    let want_rounded = !is_max;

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
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut wb = WebviewBuilder::new(&label, WebviewUrl::External(url))
            .zoom_hotkeys_enabled(true)
            .accept_first_mouse(true);
        #[cfg(windows)]
        {
            let init_r = if want_rounded { SITE_CORNER_RADIUS } else { 0 };
            wb = wb
                .transparent(true)
                .initialization_script(site_corner_clip_script(init_r))
                .on_page_load(|webview, _payload| {
                    let r = if MAIN_MAXIMIZED.load(Ordering::SeqCst) {
                        0
                    } else {
                        SITE_CORNER_RADIUS
                    };
                    let _ = webview.eval(format!(
                        "window.__pocketaiSetCornerRadius&&window.__pocketaiSetCornerRadius({r})"
                    ));
                });
        }
        let created = window
            .add_child(
                wb,
                LogicalPosition::new(inset, site_y),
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
        #[cfg(windows)]
        {
            slot.rounded_corners = Some(want_rounded);
        }
        just_created = true;
    }

    ACTIVE_SIDECAR.store(true, Ordering::SeqCst);

    if !just_created && let Some(v) = app.get_webview(&label) {
        let (need_resume, need_zoom, need_layout, need_show, need_round_sync) = {
            let mut rt = lock(&state.runtime);
            let slot = &mut rt.sidecars[target_idx];
            let need_resume = slot.suspended || slot.low_mem;
            let need_zoom = slot.zoom_percent != zoom_percent;
            let need_layout = slot.layout_key != Some(site_key);
            let need_show = !slot.visible;
            #[cfg(windows)]
            let need_round_sync = if slot.rounded_corners != Some(want_rounded) {
                slot.rounded_corners = Some(want_rounded);
                true
            } else {
                false
            };
            #[cfg(not(windows))]
            let need_round_sync = false;
            slot.suspended = false;
            slot.low_mem = false;
            slot.visible = true;
            slot.zoom_percent = zoom_percent;
            slot.layout_key = Some(site_key);
            (need_resume, need_zoom, need_layout, need_show, need_round_sync)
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
                position: Position::Logical(LogicalPosition::new(inset, site_y)),
                size: Size::Logical(LogicalSize::new(inner_w, site_h)),
            });
        }
        #[cfg(windows)]
        if need_round_sync {
            let r = if want_rounded { SITE_CORNER_RADIUS } else { 0 };
            let _ = v.eval(format!(
                "window.__pocketaiSetCornerRadius&&window.__pocketaiSetCornerRadius({r})"
            ));
        }
        #[cfg(not(windows))]
        let _ = need_round_sync;
        if need_zoom {
            memory::set_zoom(&v, zoom_percent);
        }
        if need_show {
            let _ = v.show();
        }
    }
    reconcile_view(app, window, id, true)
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

fn close_actionbar_internal(app: &AppHandle, restore_client: bool) -> Result<(), String> {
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
    if was_sidecar && restore_client
        && let Some(w) = app.get_window("main")
    {
        let active_id = lock(&app.state::<AppState>().settings).client.clone();
        show_client(app, &w, &active_id)?;
    }
    if (was_open || was_sidecar)
        && let Some(w) = app.get_window("main")
    {
        layout(app, &w);
    }
    emit_selection_ui(app, false, "", false, false, false);
    Ok(())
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

    if let Err(error) = on_window_thread(&app, move |owner| {
        if lock(&owner.state::<AppState>().selection).version != version {
            return Err("取词请求已被取代".into());
        }
        ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
        show_main_now(owner, cursor_mon);
        Ok(())
    }).await {
        eprintln!("pocketAI: {error}");
        return;
    }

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
        let (
            selected_text,
            context_text,
            include_context,
            custom_instruction,
            custom_action_name,
            sidecar_mode,
            action_id,
            prev_owned,
            prev_prefix,
        ) = {
            let sel = lock(&state.selection);
            if sel.version != expected_version {
                return;
            }
            (
                sel.selected_text.clone(),
                sel.context_text.clone(),
                sel.include_context,
                sel.custom_instruction.clone(),
                sel.custom_action_name.clone(),
                sel.sidecar_mode,
                sel.action_id.clone(),
                sel.last_owned_prompt.clone(),
                sel.last_prefix_instruction.clone(),
            )
        };
        let action_def = lock(&state.actions).find(&action_id);
        let client_id = lock(&state.settings).client.clone();
        (
            selected_text,
            context_text,
            include_context,
            custom_instruction,
            custom_action_name,
            sidecar_mode,
            action_def,
            prev_owned,
            prev_prefix,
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
    if let Err(error) = post_window_task(app, Box::new(move |owner| {
        show_main_now(owner, target_monitor);
    })) {
        eprintln!("pocketAI: {error}");
    }
}

fn show_main_now(app: &AppHandle, target_monitor: Option<placement::MonitorInfo>) {
    VISIBILITY_GEN.fetch_add(1, Ordering::SeqCst);
    if let Some(w) = app.get_window("main") {
        let state = app.state::<AppState>();
        let active = lock(&state.settings).client.clone();
        let active_idx = client_index(&active);
        let in_sidecar = ACTIVE_SIDECAR.load(Ordering::SeqCst);
        let need_resume = {
            let mut rt = lock(&state.runtime);
            if let Some(timer) = rt.hide_timer.take() {
                timer.abort();
            }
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
        let view = app.get_webview(&label);
        if let Some(v) = &view {
            if need_resume {
                memory::resume(v);
            }
            let _ = v.show();
        }
        placement::position_for_wake(app, &w, target_monitor);
        placement::configure_macos_window(&w);
        let _ = w.show();
        let _ = w.unminimize();
        placement::force_foreground(&w);
        let _ = app.emit_to("ui", "window-focused", true);
        // On a login launch, reveal the local shell before constructing the
        // external page. A bridge request may have opened a sidecar instead.
        if view.is_none() && !in_sidecar
            && let Err(error) = show_client(app, &w, &active)
        {
            ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
            emit_selection_ui(app, true, error, true, false, false);
        }
        layout(app, &w);
        let _ = app.emit_to("orb", "orb-main-state", true);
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

    let cursor_mon = placement::cursor_monitor(&app);
    let cid = target_client_id.clone();
    let url = open_url.clone();
    on_window_thread(&app, move |owner| {
        if lock(&owner.state::<AppState>().selection).version != version {
            return Err("请求已被新操作取消".into());
        }
        ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
        activate_client(owner, &cid, use_sidecar, fresh_sidecar, url.as_deref())?;
        show_main_now(owner, cursor_mon);
        Ok(())
    }).await?;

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

async fn open_predict_window_inner(
    app: &AppHandle,
    client_id: &str,
    visible: bool,
) -> Result<(String, bool), String> {
    let target = clients::find_or_default(client_id);
    let state = app.state::<AppState>();
    // Only async callers acquire this gate. No UI thread waits on a lock.
    let _creation = state.prediction_creation[client_index(target.id)].lock().await;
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
    let (label, freshly_created) = open_predict_window_inner(&app, target.id, false).await?;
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
            if handle_bridge_ask(app, req).await.is_err() {
                eprintln!("pocketAI: 无法处理桥接请求");
            }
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
            if let Err(error) = open_predict_window_inner(&app, &client, true).await {
                eprintln!("pocketAI: {error}");
            }
        });
        Ok(())
    }
}

fn webview_window_hwnd(window: &tauri::WebviewWindow) -> isize {
    #[cfg(windows)]
    {
        window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        0
    }
}

async fn ensure_quickbar_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("quickbar") {
        return Ok(w);
    }
    let state = app.state::<AppState>();
    let _guard = state.quickbar_create_lock.lock().await;
    if let Some(w) = app.get_webview_window("quickbar") {
        return Ok(w);
    }
    let theme_mode = lock(&state.settings).theme.clone();
    let w = WebviewWindowBuilder::new(app, "quickbar", WebviewUrl::App("quickbar.html".into()))
        .title("pocketAI 划词")
        .inner_size(QUICKBAR_PILL_W, QUICKBAR_PILL_H)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = w.set_theme(theme_of(&theme_mode));
    let _ = w.set_background_color(Some(Color(0, 0, 0, 0)));
    selbar::sync_overlay_state(webview_window_hwnd(&w), false, false, false);
    let app_moved = app.clone();
    w.on_window_event(move |ev| {
        if let WindowEvent::Moved(pos) = ev {
            if QUICKBAR_PROGRAMMATIC_MOVE.load(Ordering::SeqCst) {
                return;
            }
            let state = app_moved.state::<AppState>();
            let mut qb = lock(&state.quickbar);
            if qb.visible && qb.last_programmatic_pos != Some((pos.x, pos.y)) {
                qb.user_moved = true;
            }
        }
    });
    Ok(w)
}

fn work_area_and_scale_for_anchor(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    anchor: selbar::SelectionAnchor,
) -> (placement::WorkArea, f64) {
    let scale = app
        .monitor_from_point(anchor.cursor_x as f64, anchor.cursor_y as f64)
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or_else(|| window.scale_factor().unwrap_or(1.0));
    let work = placement::cursor_monitor(app)
        .map(|m| m.work)
        .unwrap_or(placement::WorkArea {
            left: 0,
            top: 0,
            right: (1920.0 * scale) as i32,
            bottom: (1040.0 * scale) as i32,
        });
    (work, scale)
}

fn apply_quickbar_bounds(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    bounds: placement::SavedBounds,
) {
    struct FlagGuard(&'static AtomicBool);
    impl Drop for FlagGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    QUICKBAR_PROGRAMMATIC_MOVE.store(true, Ordering::SeqCst);
    let _guard = FlagGuard(&QUICKBAR_PROGRAMMATIC_MOVE);
    {
        let state = app.state::<AppState>();
        lock(&state.quickbar).last_programmatic_pos = Some((bounds.x, bounds.y));
    }
    placement::apply_webview_bounds_atomic(window, bounds);
}

async fn present_quickbar(
    app: AppHandle,
    text: String,
    anchor: selbar::SelectionAnchor,
    source_app: Option<String>,
    expected_seq: Option<u64>,
) {
    let state = app.state::<AppState>();
    let (client, theme) = {
        let s = lock(&state.settings);
        if !s.selection_popup_enabled {
            return;
        }
        (s.client.clone(), s.theme.clone())
    };
    {
        let mut qb = lock(&state.quickbar);
        qb.anchor = Some(anchor);
        qb.visible = true;
        qb.card_open = false;
        qb.pinned = false;
        qb.user_moved = false;
        qb.selected_text = text.clone();
        qb.client = client.clone();
        qb.source_app = source_app.clone();
    }
    let Ok(w) = ensure_quickbar_window(&app).await else {
        return;
    };
    if let Some(seq) = expected_seq
        && selbar::current_gen() != seq
    {
        return;
    }
    let (work, scale) = work_area_and_scale_for_anchor(&app, &w, anchor);
    let phys_w = (QUICKBAR_PILL_W * scale).round().max(1.0) as u32;
    let phys_h = (QUICKBAR_PILL_H * scale).round().max(1.0) as u32;
    let rect = selbar::compute_popup_rect(anchor, phys_w, phys_h, work, true);
    let actions_list = lock(&state.actions).list();
    let payload = QuickbarShowPayload {
        text,
        client,
        theme,
        source_app,
        actions: actions_list,
    };
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(seq) = expected_seq
            && selbar::current_gen() != seq
        {
            return;
        }
        if let Some(win) = app_ui.get_webview_window("quickbar") {
            apply_quickbar_bounds(&app_ui, &win, rect);
            let _ = app_ui.emit_to("quickbar", "quickbar-show", &payload);
            selbar::show_no_activate(&win);
            selbar::sync_overlay_state(webview_window_hwnd(&win), true, false, false);
        }
    });
}

fn main_is_open(app: &AppHandle) -> bool {
    app.get_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}

fn window_monitor_work_and_scale(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
) -> (placement::WorkArea, f64) {
    if let Ok(Some(m)) = window.current_monitor() {
        return (monitor_work_area(&m), m.scale_factor());
    }
    if let Ok(Some(m)) = app.primary_monitor() {
        return (monitor_work_area(&m), m.scale_factor());
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let work = placement::cursor_monitor(app)
        .map(|m| m.work)
        .unwrap_or(placement::WorkArea {
            left: 0,
            top: 0,
            right: (1920.0 * scale) as i32,
            bottom: (1040.0 * scale) as i32,
        });
    (work, scale)
}

fn orb_monitor_work_and_scale(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
) -> (placement::WorkArea, f64) {
    let saved_mon = {
        let state = app.state::<AppState>();
        lock(&state.settings).floating_orb_monitor
    };
    if let Some(saved) = saved_mon
        && let Ok(monitors) = app.available_monitors()
    {
        let rects: Vec<placement::SavedBounds> =
            monitors.iter().map(monitor_full_bounds).collect();
        if let Some(idx) = pick_saved_monitor(saved, &rects) {
            let m = &monitors[idx];
            return (monitor_work_area(m), m.scale_factor());
        }
    }
    window_monitor_work_and_scale(app, window)
}

fn apply_orb_mode_bounds(app: &AppHandle, window: &tauri::WebviewWindow, mode: &str) {
    let (side, x_ratio, y_ratio) = {
        let state = app.state::<AppState>();
        let s = lock(&state.settings);
        (
            s.floating_orb_side.clone(),
            s.floating_orb_x_ratio,
            s.floating_orb_y_ratio,
        )
    };
    let (work, scale) = orb_monitor_work_and_scale(app, window);
    let before_scale = window.scale_factor().unwrap_or(scale);
    let rect = compute_orb_mode_rect(work, &side, x_ratio, y_ratio, mode, scale);
    placement::apply_webview_bounds_atomic(window, rect);
    let after_scale = window.scale_factor().unwrap_or(before_scale);
    if (after_scale - before_scale).abs() > 0.001 {
        let rect2 = compute_orb_mode_rect(work, &side, x_ratio, y_ratio, mode, scale);
        placement::apply_webview_bounds_atomic(window, rect2);
    }
}

async fn ensure_orb_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("orb") {
        return Ok(w);
    }
    let state = app.state::<AppState>();
    let _guard = state.orb_create_lock.lock().await;
    if let Some(w) = app.get_webview_window("orb") {
        return Ok(w);
    }
    let theme_mode = lock(&state.settings).theme.clone();
    let w = WebviewWindowBuilder::new(app, "orb", WebviewUrl::App("orb.html".into()))
        .title("pocketAI 悬浮球")
        .inner_size(ORB_DOCKED_W, ORB_DOCKED_H)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .accept_first_mouse(true)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = w.set_theme(theme_of(&theme_mode));
    let _ = w.set_background_color(Some(Color(0, 0, 0, 0)));
    let _ = w.set_visible_on_all_workspaces(true);
    selbar::sync_orb_state(webview_window_hwnd(&w), false);
    let app_close = app.clone();
    w.on_window_event(move |ev| {
        if let WindowEvent::CloseRequested { api, .. } = ev {
            api.prevent_close();
            let (side, docked) = {
                let state = app_close.state::<AppState>();
                let s = lock(&state.settings);
                (s.floating_orb_side.clone(), s.floating_orb_x_ratio.is_none())
            };
            if let Some(win) = app_close.get_webview_window("orb") {
                selbar::set_activatable(&win, false);
                apply_orb_mode_bounds(&app_close, &win, if docked { "docked" } else { "expanded" });
            }
            let _ = app_close.emit_to("orb", "orb-reset", json!({ "side": side, "docked": docked }));
        }
    });
    Ok(w)
}

async fn show_floating_orb(app: AppHandle) {
    let Ok(w) = ensure_orb_window(&app).await else {
        return;
    };
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (enabled, side, docked) = {
            let state = app_ui.state::<AppState>();
            let s = lock(&state.settings);
            (
                s.floating_orb_enabled,
                s.floating_orb_side.clone(),
                s.floating_orb_x_ratio.is_none(),
            )
        };
        if !enabled {
            return;
        }
        apply_orb_mode_bounds(&app_ui, &w, if docked { "docked" } else { "expanded" });
        selbar::show_no_activate(&w);
        selbar::sync_orb_state(webview_window_hwnd(&w), true);
        let _ = app_ui.emit_to("orb", "orb-reset", json!({ "side": side, "docked": docked }));
        let _ = app_ui.emit_to("orb", "orb-main-state", main_is_open(&app_ui));
    });
}

#[cfg(windows)]
fn is_primary_mouse_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    let vk = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 {
        VK_RBUTTON.0 as i32
    } else {
        VK_LBUTTON.0 as i32
    };
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

#[cfg(windows)]
fn get_hwnd_dpi_scale(hwnd: windows::Win32::Foundation::HWND) -> f64 {
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 48 {
        dpi as f64 / 96.0
    } else {
        1.0
    }
}

#[cfg(windows)]
fn monitor_work_and_scale_at_point_win(pt_x: i32, pt_y: i32) -> Option<(placement::WorkArea, f64)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let hmon = unsafe { MonitorFromPoint(POINT { x: pt_x, y: pt_y }, MONITOR_DEFAULTTONEAREST) };
    if hmon.0.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        return None;
    }
    let mut dx = 0u32;
    let mut dy = 0u32;
    let scale = if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }.is_ok()
        && dx >= 48
    {
        dx as f64 / 96.0
    } else {
        1.0
    };
    Some((
        placement::WorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        },
        scale,
    ))
}

#[cfg(windows)]
fn virtual_screen_x_bounds_win() -> (i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    };
    let left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    (left, left.saturating_add(width))
}

#[cfg(windows)]
fn set_orb_drag_pos_win(
    hwnd: windows::Win32::Foundation::HWND,
    bounds: placement::SavedBounds,
    ensure_topmost: bool,
) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE,
        SWP_NOZORDER,
    };
    let mut r = RECT::default();
    let same_size = unsafe { GetWindowRect(hwnd, &mut r) }.is_ok()
        && (r.right - r.left) == bounds.width as i32
        && (r.bottom - r.top) == bounds.height as i32;
    unsafe {
        if same_size && !ensure_topmost {
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.x,
                bounds.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        } else if ensure_topmost {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                bounds.x,
                bounds.y,
                bounds.width as i32,
                bounds.height as i32,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        } else {
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.x,
                bounds.y,
                bounds.width as i32,
                bounds.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

#[cfg(windows)]
fn position_orb_at_cursor_win(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    cx: i32,
    cy: i32,
    grab_rx: f64,
    grab_ry: f64,
    ensure_topmost: bool,
) {
    use windows::Win32::Foundation::HWND;
    let Ok(raw) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(raw.0);
    let before_scale = get_hwnd_dpi_scale(hwnd);
    let (work, _) = monitor_work_and_scale_at_point_win(cx, cy)
        .unwrap_or_else(|| window_monitor_work_and_scale(app, window));
    let (virt_left, virt_right) = virtual_screen_x_bounds_win();
    let b1 = compute_orb_drag_bounds(
        (cx, cy),
        (grab_rx, grab_ry),
        before_scale,
        (work.top, work.bottom),
        (virt_left, virt_right),
    );
    set_orb_drag_pos_win(hwnd, b1, ensure_topmost);
    let after_scale = get_hwnd_dpi_scale(hwnd);
    if (after_scale - before_scale).abs() > 0.001 {
        let b2 = compute_orb_drag_bounds(
            (cx, cy),
            (grab_rx, grab_ry),
            after_scale,
            (work.top, work.bottom),
            (virt_left, virt_right),
        );
        set_orb_drag_pos_win(hwnd, b2, false);
    }
}

#[cfg(windows)]
fn finish_orb_drag_win(app: &AppHandle, release_pt: (i32, i32), my_gen: u64) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    if ORB_DRAG_GEN.load(Ordering::SeqCst) != my_gen {
        return;
    }
    let Some(w) = app.get_webview_window("orb") else {
        return;
    };
    let (work, scale) = monitor_work_and_scale_at_point_win(release_pt.0, release_pt.1)
        .unwrap_or_else(|| window_monitor_work_and_scale(app, &w));
    let phys_w = (ORB_EXPANDED_W * scale).round().max(1.0) as u32;
    let phys_h = (ORB_EXPANDED_H * scale).round().max(1.0) as u32;

    let start_rect = w
        .hwnd()
        .ok()
        .and_then(|raw| {
            let mut r = RECT::default();
            unsafe { GetWindowRect(HWND(raw.0), &mut r) }.ok()?;
            Some(placement::SavedBounds {
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(1) as u32,
                height: (r.bottom - r.top).max(1) as u32,
            })
        })
        .or_else(|| {
            let pos = w.outer_position().ok()?;
            let sz = w.outer_size().ok()?;
            Some(placement::SavedBounds {
                x: pos.x,
                y: pos.y,
                width: sz.width.max(1),
                height: sz.height.max(1),
            })
        })
        .unwrap_or_else(|| {
            let state = app.state::<AppState>();
            let s = lock(&state.settings);
            compute_orb_rect(work, &s.floating_orb_side, s.floating_orb_y_ratio, phys_w, phys_h)
        });

    let decision = decide_orb_drop(work, start_rect, scale);
    let new_side = decision.side.to_string();
    let docked = decision.docked;
    let tcx = (decision.target_rect.x + (decision.target_rect.width as i32) / 2) as f64;
    let tcy = (decision.target_rect.y + (decision.target_rect.height as i32) / 2) as f64;
    let home_mon = app
        .monitor_from_point(tcx, tcy)
        .ok()
        .flatten()
        .or_else(|| w.current_monitor().ok().flatten())
        .map(|m| monitor_full_bounds(&m));

    {
        let state = app.state::<AppState>();
        let mut s = lock(&state.settings);
        s.floating_orb_side = new_side.clone();
        s.floating_orb_x_ratio = decision.x_ratio;
        s.floating_orb_y_ratio = decision.y_ratio;
        s.floating_orb_monitor = home_mon;
        save_settings(app, &s);
    }

    let target_rect = decision.target_rect;
    let dist = (target_rect.x - start_rect.x)
        .abs()
        .max((target_rect.y - start_rect.y).abs());
    if !docked || dist <= 24 {
        placement::apply_webview_bounds_atomic(&w, target_rect);
        selbar::set_activatable(&w, false);
        let _ = app.emit_to(
            "orb",
            "orb-drag-ended",
            json!({ "side": new_side, "docked": docked }),
        );
        return;
    }

    let app_anim = app.clone();
    tauri::async_runtime::spawn(async move {
        const TOTAL_STEPS: u32 = 10;
        for step in 1..=TOTAL_STEPS {
            tokio::time::sleep(Duration::from_millis(11)).await;
            if ORB_DRAG_GEN.load(Ordering::SeqCst) != my_gen
                || ORB_DRAGGING.load(Ordering::SeqCst)
            {
                break;
            }
            let rect = interpolate_orb_snap_rect(start_rect, target_rect, step, TOTAL_STEPS);
            let is_final = step == TOTAL_STEPS;
            let side_final = new_side.clone();
            let app_ui = app_anim.clone();
            let _ = app_anim.run_on_main_thread(move || {
                if ORB_DRAG_GEN.load(Ordering::SeqCst) != my_gen
                    || ORB_DRAGGING.load(Ordering::SeqCst)
                {
                    return;
                }
                if let Some(win) = app_ui.get_webview_window("orb") {
                    placement::apply_webview_bounds_atomic(&win, rect);
                    if is_final {
                        selbar::set_activatable(&win, false);
                        let _ = app_ui.emit_to(
                            "orb",
                            "orb-drag-ended",
                            json!({ "side": side_final, "docked": true }),
                        );
                    }
                }
            });
        }
    });
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn snap_orb_to_edge(app: &AppHandle) {
    let Some(w) = app.get_webview_window("orb") else {
        ORB_DRAGGING.store(false, Ordering::SeqCst);
        return;
    };
    let (work, scale) = window_monitor_work_and_scale(app, &w);
    let phys_w = (ORB_EXPANDED_W * scale).round().max(1.0) as u32;
    let phys_h = (ORB_EXPANDED_H * scale).round().max(1.0) as u32;
    let current_rect = if let (Ok(pos), Ok(sz)) = (w.outer_position(), w.outer_size()) {
        placement::SavedBounds {
            x: pos.x,
            y: pos.y,
            width: sz.width.max(1),
            height: sz.height.max(1),
        }
    } else {
        let state = app.state::<AppState>();
        let s = lock(&state.settings);
        compute_orb_mode_rect(
            work,
            &s.floating_orb_side,
            s.floating_orb_x_ratio,
            s.floating_orb_y_ratio,
            "expanded",
            scale,
        )
    };
    let _ = (phys_w, phys_h);
    let decision = decide_orb_drop(work, current_rect, scale);
    let new_side = decision.side.to_string();
    let home_mon = w
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| monitor_full_bounds(&m));
    {
        let state = app.state::<AppState>();
        let mut s = lock(&state.settings);
        s.floating_orb_side = new_side.clone();
        s.floating_orb_x_ratio = decision.x_ratio;
        s.floating_orb_y_ratio = decision.y_ratio;
        s.floating_orb_monitor = home_mon;
        save_settings(app, &s);
    }

    placement::apply_webview_bounds_atomic(&w, decision.target_rect);
    selbar::set_activatable(&w, false);
    ORB_DRAGGING.store(false, Ordering::SeqCst);
    let _ = app.emit_to(
        "orb",
        "orb-drag-ended",
        json!({ "side": new_side, "docked": decision.docked }),
    );
}

fn sync_floating_orb_runtime(app: &AppHandle, enabled: bool) {
    let state = app.state::<AppState>();
    if let Some(item) = lock(&state.tray_orb_item).as_ref() {
        let _ = item.set_text(orb_tray_label(enabled));
    }
    let _ = app.emit_to("settings", "floating-orb-changed", enabled);
    if enabled {
        let app_show = app.clone();
        tauri::async_runtime::spawn(async move {
            show_floating_orb(app_show).await;
        });
    } else if let Some(w) = app.get_webview_window("orb") {
        let app_ui = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(win) = app_ui.get_webview_window("orb") {
                selbar::hide_overlay(&win);
                selbar::sync_orb_state(webview_window_hwnd(&win), false);
            }
        });
        let _ = w;
    } else {
        selbar::sync_orb_state(0, false);
    }
}

fn hide_quickbar(app: &AppHandle) {
    let state = app.state::<AppState>();
    {
        let mut qb = lock(&state.quickbar);
        qb.visible = false;
        qb.card_open = false;
        qb.pinned = false;
        qb.user_moved = false;
    }
    if let Some(w) = app.get_webview_window("quickbar") {
        let _ = app.emit_to("quickbar", "quickbar-hidden", ());
        selbar::hide_overlay(&w);
        selbar::sync_overlay_state(webview_window_hwnd(&w), false, false, false);
    } else {
        selbar::sync_overlay_state(0, false, false, false);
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
    let should_hide_qb = {
        let state = app.state::<AppState>();
        let qb = lock(&state.quickbar);
        qb.visible && !qb.pinned
    };
    if should_hide_qb {
        hide_quickbar(app);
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
    flush_pending_bounds_save(app);
    FOCUS_GEN.fetch_add(1, Ordering::SeqCst);
    dismiss_companion_windows(app);
    let hide_to_tray = app.state::<AppState>().settings.lock().unwrap().hide_to_tray;
    if let Some(w) = app.get_window("main") {
        if hide_to_tray {
            let _ = w.hide();
        } else {
            let _ = w.minimize();
        }
        let _ = app.emit_to("orb", "orb-main-state", false);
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

/// Settings window lifecycle. WebView2 does not load pages in a hidden window, so the window is instead built
/// "parked": fully transparent (layered alpha 0), click-through and without a taskbar button, while still loading and
/// rendering normally. It is brought on-screen once its front end has painted (and, if quick enough, hydrated), so
/// users never see an empty frame pop in. `prewarm_settings` lets the title bar start building it while the pointer is
/// still dwelling on the gear button, which makes the click feel instant.
static SETTINGS_PAINTED: AtomicBool = AtomicBool::new(false);
static SETTINGS_READY: AtomicBool = AtomicBool::new(false);
static SETTINGS_WANT_SHOW: AtomicBool = AtomicBool::new(false);
static SETTINGS_REVEALED: AtomicBool = AtomicBool::new(false);
static SETTINGS_PENDING_SECTION: Mutex<Option<String>> = Mutex::new(None);
/// How long a painted-but-still-hydrating window may wait for its data before it is shown anyway.
const SETTINGS_HYDRATE_GRACE_MS: u64 = 120;
const SETTINGS_REVEAL_FALLBACK_MS: u64 = 2500;
const SETTINGS_PREWARM_TTL_MS: u64 = 8000;

fn reveal_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        if !SETTINGS_REVEALED.swap(true, Ordering::SeqCst) {
            // Same spot it was built at (centred); just make it visible and clickable again.
            let _ = w.set_skip_taskbar(false);
            placement::set_window_invisible(&w, false);
        }
        let _ = w.show();
        let _ = w.set_focus();
        let pending = SETTINGS_PENDING_SECTION.lock().unwrap().take();
        if let Some(sec) = pending {
            let _ = app.emit_to("settings", "settings-focus-section", sec);
        }
    }
}

/// Show the window after `ms` if somebody still wants it and it is still parked.
fn schedule_settings_reveal(app: &AppHandle, ms: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if SETTINGS_WANT_SHOW.load(Ordering::SeqCst)
            && !SETTINGS_REVEALED.load(Ordering::SeqCst)
            && app.get_webview_window("settings").is_some()
        {
            reveal_settings(&app);
        }
    });
}

fn build_settings_window(app: &AppHandle, url: String) {
    let theme_mode = app.state::<AppState>().settings.lock().unwrap().theme.clone();
    let theme = theme_of(&theme_mode);
    let (sw, sh) = outer_size_for_card(540.0, 680.0);
    let (min_sw, min_sh) = outer_size_for_card(480.0, 520.0);
    let mut builder = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App(url.into()))
        .title("pocketAI 设置")
        .inner_size(sw, sh)
        .min_inner_size(min_sw, min_sh)
        .resizable(true)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .accept_first_mouse(true)
        .focused(false)
        .skip_taskbar(true)
        .center();
    #[cfg(target_os = "macos")]
    {
        builder = builder
            .decorations(true)
            .shadow(true)
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }
    #[cfg(windows)]
    {
        builder = builder
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .initialization_script(WIN_FRAME_INIT_JS);
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        builder = builder.decorations(false).shadow(true);
    }
    if let Ok(w) = builder.build() {
        // Park it before anything can paint: invisible, click-through, no taskbar button (see reveal_settings).
        placement::set_window_invisible(&w, true);
        let _ = w.set_skip_taskbar(true);
        placement::configure_macos_webview_window(&w);
        let _ = w.set_theme(theme);
        #[cfg(windows)]
        let _ = w.set_background_color(Some(Color(0, 0, 0, 0)));
        let app_on_destroy = app.clone();
        w.on_window_event(move |ev| {
            if let WindowEvent::Destroyed = ev {
                SETTINGS_PAINTED.store(false, Ordering::SeqCst);
                SETTINGS_READY.store(false, Ordering::SeqCst);
                SETTINGS_WANT_SHOW.store(false, Ordering::SeqCst);
                SETTINGS_REVEALED.store(false, Ordering::SeqCst);
                *SETTINGS_PENDING_SECTION.lock().unwrap() = None;
                #[cfg(windows)]
                keycap::cancel();
                resume_paused_hotkeys(&app_on_destroy);
            }
        });
    }
}

fn open_settings(app: &AppHandle, focus_section: Option<String>) {
    let app = app.clone();
    // Window creation must not run on the event loop thread on Windows.
    tauri::async_runtime::spawn(async move {
        SETTINGS_WANT_SHOW.store(true, Ordering::SeqCst);
        if app.get_webview_window("settings").is_some() {
            if SETTINGS_READY.load(Ordering::SeqCst) {
                let _ = SETTINGS_PENDING_SECTION.lock().unwrap().take();
                reveal_settings(&app);
                if let Some(sec) = focus_section {
                    let _ = app.emit_to("settings", "settings-focus-section", sec);
                }
            } else {
                // Prewarmed or just created and still loading: `settings_painted` / `settings_ready` reveal it.
                if focus_section.is_some() {
                    *SETTINGS_PENDING_SECTION.lock().unwrap() = focus_section;
                }
                if SETTINGS_PAINTED.load(Ordering::SeqCst) {
                    schedule_settings_reveal(&app, SETTINGS_HYDRATE_GRACE_MS);
                }
                schedule_settings_reveal(&app, SETTINGS_REVEAL_FALLBACK_MS);
            }
            return;
        }
        let url = match focus_section.as_deref() {
            Some(sec) if !sec.is_empty() => format!("settings.html#{sec}"),
            _ => "settings.html".to_string(),
        };
        build_settings_window(&app, url);
        schedule_settings_reveal(&app, SETTINGS_REVEAL_FALLBACK_MS);
    });
}

/// Front end parsed its markup and styles (first frame is about to paint).
#[tauri::command]
fn settings_painted(app: AppHandle) {
    SETTINGS_PAINTED.store(true, Ordering::SeqCst);
    if SETTINGS_WANT_SHOW.load(Ordering::SeqCst) && !SETTINGS_READY.load(Ordering::SeqCst) {
        schedule_settings_reveal(&app, SETTINGS_HYDRATE_GRACE_MS);
    }
}

/// Front end finished hydrating its controls.
#[tauri::command]
fn settings_ready(app: AppHandle) {
    SETTINGS_READY.store(true, Ordering::SeqCst);
    if SETTINGS_WANT_SHOW.load(Ordering::SeqCst) {
        reveal_settings(&app);
    }
}

/// Pointer is dwelling on the gear button: start building the settings window parked so the click feels instant.
#[tauri::command]
fn prewarm_settings(app: AppHandle) {
    if app.get_webview_window("settings").is_some() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        if app.get_webview_window("settings").is_some() {
            return;
        }
        build_settings_window(&app, "settings.html".to_string());
        tokio::time::sleep(Duration::from_millis(SETTINGS_PREWARM_TTL_MS)).await;
        // Never opened: drop it again so the idle footprint stays tiny.
        if !SETTINGS_WANT_SHOW.load(Ordering::SeqCst)
            && !SETTINGS_REVEALED.load(Ordering::SeqCst)
            && let Some(w) = app.get_webview_window("settings")
        {
            let _ = w.close();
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
        let (fw, fh) = outer_size_for_card(460.0, 540.0);
        let (min_fw, min_fh) = outer_size_for_card(420.0, 460.0);
        let mut builder = WebviewWindowBuilder::new(
            &app,
            "feedback",
            WebviewUrl::App("feedback.html".into()),
        )
        .title("pocketAI 反馈")
        .inner_size(fw, fh)
        .min_inner_size(min_fw, min_fh)
        .resizable(true)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .accept_first_mouse(true)
        .center();
        #[cfg(target_os = "macos")]
        {
            builder = builder
                .decorations(true)
                .shadow(true)
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true);
        }
        #[cfg(windows)]
        {
            builder = builder
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .initialization_script(WIN_FRAME_INIT_JS);
        }
        #[cfg(all(not(target_os = "macos"), not(windows)))]
        {
            builder = builder.decorations(false).shadow(true);
        }
        if let Ok(w) = builder.build() {
            placement::configure_macos_webview_window(&w);
            let _ = w.set_theme(theme);
            #[cfg(windows)]
            let _ = w.set_background_color(Some(Color(0, 0, 0, 0)));
        }
    });
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn get_settings(state: State<AppState>) -> SettingsView {
    let (actions, actions_error) = {
        let catalog = lock(&state.actions);
        (catalog.list(), catalog.load_error.clone())
    };
    let settings = lock(&state.settings).clone();
    let hotkey_error = lock(&state.startup_hotkey_error).clone();
    let capture_hotkey_error = lock(&state.startup_capture_error).clone();
    SettingsView {
        settings,
        hotkey_error,
        capture_hotkey_error,
        launch_at_startup: startup::is_enabled(),
        actions,
        actions_error,
    }
}

#[tauri::command]
async fn set_client(app: AppHandle, id: String) -> Result<(), String> {
    on_window_thread(&app, move |owner| {
        clients::find(&id).ok_or("未知客户端")?;
        close_actionbar_internal(owner, false)?;
        activate_client(owner, &id, false, false, None)?;
        schedule_focus_composer(owner, id);
        Ok(())
    }).await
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
    let _ = app.emit_to("quickbar", "theme-changed", &mode);
    let _ = app.emit_to("orb", "theme-changed", &mode);
    let mut s = state.settings.lock().unwrap();
    s.theme = mode;
    save_settings(&app, &s);
}

#[tauri::command]
fn set_zoom_percent(app: AppHandle, state: State<AppState>, percent: u32) -> u32 {
    let clamped = percent.clamp(70, 150);
    let active_id = {
        let mut s = lock(&state.settings);
        s.zoom_percent = clamped;
        save_settings(&app, &s);
        s.client.clone()
    };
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
    {
        let mut s = lock(&state.settings);
        s.opacity_percent = norm;
        save_settings(&app, &s);
    }
    if let Some(w) = app.get_window("main") {
        placement::apply_opacity(&w, norm);
    }
    norm
}

#[tauri::command]
fn set_window_mode(app: AppHandle, state: State<AppState>, mode: String) -> String {
    lock(&state.runtime).bounds_save.manual_resize = false;
    let norm = match mode.as_str() {
        "compact" | "reading" => mode,
        _ => "custom".to_string(),
    };
    {
        let mut s = lock(&state.settings);
        s.window_mode = norm.clone();
        save_settings(&app, &s);
    }
    if norm != "custom"
        && let Some(w) = app.get_window("main")
    {
        let scale = w.scale_factor().unwrap_or(1.0);
        let (lw, lh) = if norm == "reading" {
            outer_size_for_card(READING_W, READING_H)
        } else {
            outer_size_for_card(WIN_W, WIN_H)
        };
        let pw = (lw * scale).round() as u32;
        let ph = (lh * scale).round() as u32;
        if let Some(mon) = placement::window_monitor(&w).or_else(|| placement::cursor_monitor(&app)) {
            let target = placement::center_rect(pw, ph, mon.work);
            let resize_gen = PROGRAMMATIC_RESIZE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = w.unmaximize();
            placement::apply_bounds(&w, target);
            layout(&app, &w);
            {
                let mut s = lock(&state.settings);
                s.bounds = Some(target);
                save_settings(&app, &s);
            }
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
        VISIBILITY_GEN.fetch_add(1, Ordering::SeqCst);
        {
            let mut rt = lock(&state.runtime);
            if let Some(timer) = rt.hide_timer.take() {
                timer.abort();
            }
            for timer in &mut rt.inactive_timers {
                if let Some(task) = timer.take() {
                    task.abort();
                }
            }
            for slot in &mut rt.clients {
                slot.suspend_gen += 1;
                slot.low_mem = false;
            }
        }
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

#[derive(Serialize, Clone)]
struct SelectionPopupState {
    enabled: bool,
    mode: String,
}

fn sync_selection_popup_runtime(app: &AppHandle, enabled: bool, mode_str: &str) {
    sync_selection_popup_runtime_inner(app, enabled, mode_str, true);
}

fn sync_selection_popup_runtime_inner(
    app: &AppHandle,
    enabled: bool,
    mode_str: &str,
    notify_settings: bool,
) {
    let mode = selbar::TriggerMode::parse(mode_str);
    selbar::configure(enabled, mode);
    if !enabled {
        hide_quickbar(app);
    } else if app.get_webview_window("quickbar").is_none() {
        let app_warm = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = ensure_quickbar_window(&app_warm).await;
        });
    }
    let state = app.state::<AppState>();
    if let Some(item) = lock(&state.tray_quickbar_item).as_ref() {
        let _ = item.set_text(quickbar_tray_label(enabled));
    }
    if notify_settings {
        let _ = app.emit_to(
            "settings",
            "selection-popup-changed",
            SelectionPopupState {
                enabled,
                mode: mode_str.to_string(),
            },
        );
    }
    let _ = app.emit_to("orb", "selection-popup-changed", enabled);
}

#[tauri::command]
fn set_floating_orb(app: AppHandle, state: State<AppState>, enabled: bool) -> bool {
    {
        let mut s = lock(&state.settings);
        s.floating_orb_enabled = enabled;
        save_settings(&app, &s);
    }
    sync_floating_orb_runtime(&app, enabled);
    enabled
}

#[tauri::command]
async fn reset_floating_orb_position(app: AppHandle) {
    ORB_DRAG_GEN.fetch_add(1, Ordering::SeqCst);
    ORB_DRAGGING.store(false, Ordering::SeqCst);
    let enabled = {
        let state = app.state::<AppState>();
        let mut s = lock(&state.settings);
        s.floating_orb_side = default_orb_side();
        s.floating_orb_x_ratio = None;
        s.floating_orb_y_ratio = default_orb_y_ratio();
        s.floating_orb_monitor = None;
        save_settings(&app, &s);
        s.floating_orb_enabled
    };
    if !enabled {
        return;
    }
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(w) = app_ui.get_webview_window("orb") else {
            return;
        };
        selbar::set_activatable(&w, false);
        if let Ok(Some(primary)) = app_ui.primary_monitor() {
            let work = monitor_work_area(&primary);
            let scale = primary.scale_factor();
            let before_scale = w.scale_factor().unwrap_or(scale);
            let rect = compute_orb_mode_rect(
                work,
                "right",
                None,
                default_orb_y_ratio(),
                "docked",
                scale,
            );
            placement::apply_webview_bounds_atomic(&w, rect);
            let after_scale = w.scale_factor().unwrap_or(before_scale);
            if (after_scale - before_scale).abs() > 0.001 {
                placement::apply_webview_bounds_atomic(&w, rect);
            }
        } else {
            apply_orb_mode_bounds(&app_ui, &w, "docked");
        }
        let _ = app_ui.emit_to("orb", "orb-reset", json!({ "side": "right", "docked": true }));
    });
}

#[tauri::command]
fn orb_ready(app: AppHandle, state: State<AppState>) -> OrbInitPayload {
    let s = lock(&state.settings);
    OrbInitPayload {
        side: s.floating_orb_side.clone(),
        docked: s.floating_orb_x_ratio.is_none(),
        theme: s.theme.clone(),
        main_open: main_is_open(&app),
        selection_popup_enabled: s.selection_popup_enabled,
    }
}

#[tauri::command]
async fn orb_set_mode(app: AppHandle, mode: String) {
    let drag_gen = ORB_DRAG_GEN.load(Ordering::SeqCst);
    if ORB_DRAGGING.load(Ordering::SeqCst) {
        return;
    }
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        if ORB_DRAGGING.load(Ordering::SeqCst) || ORB_DRAG_GEN.load(Ordering::SeqCst) != drag_gen {
            return;
        }
        let Some(w) = app_ui.get_webview_window("orb") else {
            return;
        };
        apply_orb_mode_bounds(&app_ui, &w, &mode);
        if mode == "menu" {
            selbar::set_activatable(&w, true);
            let _ = w.set_focus();
        } else {
            selbar::set_activatable(&w, false);
        }
    });
}

#[tauri::command]
async fn orb_toggle_main(app: AppHandle) {
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        toggle_main(&app_ui, false);
    });
}

#[tauri::command]
async fn orb_start_drag(app: AppHandle, grab_rx: Option<f64>, grab_ry: Option<f64>) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

        let rx = clamp_grab_ratio(grab_rx);
        let ry = clamp_grab_ratio(grab_ry);
        if !is_primary_mouse_button_down() {
            ORB_DRAGGING.store(false, Ordering::SeqCst);
            let (side, docked) = {
                let state = app.state::<AppState>();
                let s = lock(&state.settings);
                (s.floating_orb_side.clone(), s.floating_orb_x_ratio.is_none())
            };
            let _ = app.emit_to("orb", "orb-drag-ended", json!({ "side": side, "docked": docked }));
            return;
        }
        if ORB_DRAGGING.swap(true, Ordering::SeqCst) {
            return;
        }
        let my_gen = ORB_DRAG_GEN.fetch_add(1, Ordering::SeqCst) + 1;

        let app_drag = app.clone();
        let spawn_res = std::thread::Builder::new()
            .name("orb-drag".into())
            .spawn(move || {
                let latest_cursor: Arc<Mutex<Option<(i32, i32)>>> = Arc::new(Mutex::new(None));
                let move_scheduled = Arc::new(AtomicBool::new(false));
                let first_frame_applied = Arc::new(AtomicBool::new(false));
                let mut last_pt = POINT::default();
                let mut first_tick = true;

                loop {
                    if ORB_DRAG_GEN.load(Ordering::SeqCst) != my_gen
                        || !is_primary_mouse_button_down()
                    {
                        break;
                    }
                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt) }.is_ok()
                        && (first_tick || pt.x != last_pt.x || pt.y != last_pt.y)
                    {
                        last_pt = pt;
                        first_tick = false;
                        *lock(&latest_cursor) = Some((pt.x, pt.y));
                        if !move_scheduled.swap(true, Ordering::AcqRel) {
                            let app_ui = app_drag.clone();
                            let latest_ui = Arc::clone(&latest_cursor);
                            let sched_ui = Arc::clone(&move_scheduled);
                            let first_ui = Arc::clone(&first_frame_applied);
                            let _ = app_drag.run_on_main_thread(move || {
                                sched_ui.store(false, Ordering::Release);
                                if ORB_DRAG_GEN.load(Ordering::SeqCst) != my_gen
                                    || !ORB_DRAGGING.load(Ordering::SeqCst)
                                {
                                    return;
                                }
                                let Some((cx, cy)) = lock(&latest_ui).take() else {
                                    return;
                                };
                                let ensure_topmost = !first_ui.swap(true, Ordering::AcqRel);
                                if let Some(w) = app_ui.get_webview_window("orb") {
                                    position_orb_at_cursor_win(
                                        &app_ui,
                                        &w,
                                        cx,
                                        cy,
                                        rx,
                                        ry,
                                        ensure_topmost,
                                    );
                                }
                            });
                        }
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }

                ORB_DRAGGING.store(false, Ordering::SeqCst);
                if ORB_DRAG_GEN.load(Ordering::SeqCst) == my_gen {
                    let mut rel_pt = last_pt;
                    let _ = unsafe { GetCursorPos(&mut rel_pt) };
                    let app_snap = app_drag.clone();
                    let _ = app_drag.run_on_main_thread(move || {
                        finish_orb_drag_win(&app_snap, (rel_pt.x, rel_pt.y), my_gen);
                    });
                }
            });

        if spawn_res.is_err() {
            ORB_DRAGGING.store(false, Ordering::SeqCst);
            let (side, docked) = {
                let state = app.state::<AppState>();
                let s = lock(&state.settings);
                (s.floating_orb_side.clone(), s.floating_orb_x_ratio.is_none())
            };
            let _ = app.emit_to("orb", "orb-drag-ended", json!({ "side": side, "docked": docked }));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (grab_rx, grab_ry);
        if ORB_DRAGGING.swap(true, Ordering::SeqCst) {
            return;
        }
        ORB_DRAG_GEN.fetch_add(1, Ordering::SeqCst);
        let app_ui = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(w) = app_ui.get_webview_window("orb") {
                let scale = w.scale_factor().unwrap_or(1.0);
                let exp_w = (ORB_EXPANDED_W * scale).round() as u32;
                let cur_w = w.outer_size().map(|s| s.width).unwrap_or(0);
                if cur_w + 4 < exp_w {
                    apply_orb_mode_bounds(&app_ui, &w, "expanded");
                }
                placement::start_webview_window_drag(&w);
            } else {
                ORB_DRAGGING.store(false, Ordering::SeqCst);
            }
        });
        let app_poll = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(45)).await;
            for _ in 0..1500 {
                let held = (objc2_app_kit::NSEvent::pressedMouseButtons() & 1) != 0;
                if !held {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
            let app_snap = app_poll.clone();
            let _ = app_poll.run_on_main_thread(move || {
                snap_orb_to_edge(&app_snap);
            });
        });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (grab_rx, grab_ry);
        if ORB_DRAGGING.swap(true, Ordering::SeqCst) {
            return;
        }
        ORB_DRAG_GEN.fetch_add(1, Ordering::SeqCst);
        ORB_DRAGGING.store(false, Ordering::SeqCst);
        let (side, docked) = {
            let state = app.state::<AppState>();
            let s = lock(&state.settings);
            (s.floating_orb_side.clone(), s.floating_orb_x_ratio.is_none())
        };
        let _ = app.emit_to("orb", "orb-drag-ended", json!({ "side": side, "docked": docked }));
    }
}

#[tauri::command]
fn orb_toggle_selection_popup(app: AppHandle, state: State<AppState>) -> bool {
    let (next_en, mode) = {
        let mut s = lock(&state.settings);
        s.selection_popup_enabled = !s.selection_popup_enabled;
        save_settings(&app, &s);
        (s.selection_popup_enabled, s.selection_popup_mode.clone())
    };
    sync_selection_popup_runtime(&app, next_en, &mode);
    next_en
}

#[tauri::command]
fn orb_open_settings(app: AppHandle) {
    open_settings(&app, None);
}

#[tauri::command]
fn set_selection_popup(
    app: AppHandle,
    state: State<AppState>,
    enabled: Option<bool>,
    mode: Option<String>,
) -> SelectionPopupState {
    let (prev_enabled, next_enabled, next_mode) = {
        let mut s = lock(&state.settings);
        let prev = s.selection_popup_enabled;
        if let Some(en) = enabled {
            s.selection_popup_enabled = en;
        }
        if let Some(m) = mode {
            s.selection_popup_mode = match m.as_str() {
                "alt" | "ctrl" => m,
                _ => "auto".into(),
            };
        }
        save_settings(&app, &s);
        (prev, s.selection_popup_enabled, s.selection_popup_mode.clone())
    };
    if prev_enabled != next_enabled {
        sync_selection_popup_runtime_inner(&app, next_enabled, &next_mode, false);
    } else {
        selbar::configure(next_enabled, selbar::TriggerMode::parse(&next_mode));
    }
    SelectionPopupState {
        enabled: next_enabled,
        mode: next_mode,
    }
}

#[tauri::command]
fn add_excluded_app(app: AppHandle, state: State<AppState>, app_name: String) -> Vec<String> {
    let list = {
        let mut s = lock(&state.settings);
        if let Some(norm) = normalize_excluded_app(&app_name)
            && !s
                .selection_excluded_apps
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&norm))
            && s.selection_excluded_apps.len() < 64
        {
            s.selection_excluded_apps.push(norm);
            save_settings(&app, &s);
        }
        s.selection_excluded_apps.clone()
    };
    let _ = app.emit_to("settings", "excluded-apps-changed", &list);
    list
}

#[tauri::command]
fn remove_excluded_app(app: AppHandle, state: State<AppState>, app_name: String) -> Vec<String> {
    let list = {
        let mut s = lock(&state.settings);
        let needle = app_name.trim().to_ascii_lowercase();
        let before = s.selection_excluded_apps.len();
        s.selection_excluded_apps
            .retain(|e| e.to_ascii_lowercase() != needle);
        if s.selection_excluded_apps.len() != before {
            save_settings(&app, &s);
        }
        s.selection_excluded_apps.clone()
    };
    let _ = app.emit_to("settings", "excluded-apps-changed", &list);
    list
}

#[tauri::command]
fn reset_excluded_apps(app: AppHandle, state: State<AppState>) -> Vec<String> {
    let list = {
        let mut s = lock(&state.settings);
        s.selection_excluded_apps = default_excluded_apps();
        save_settings(&app, &s);
        s.selection_excluded_apps.clone()
    };
    let _ = app.emit_to("settings", "excluded-apps-changed", &list);
    list
}

#[tauri::command]
fn quickbar_exclude_current_app(app: AppHandle, state: State<AppState>) -> Vec<String> {
    let current = lock(&state.quickbar).source_app.clone();
    selbar::bump_gen();
    hide_quickbar(&app);
    if let Some(name) = current {
        add_excluded_app(app, state, name)
    } else {
        lock(&state.settings).selection_excluded_apps.clone()
    }
}

#[tauri::command]
fn quickbar_disable_popup(app: AppHandle, state: State<AppState>) {
    selbar::bump_gen();
    let mode = {
        let mut s = lock(&state.settings);
        s.selection_popup_enabled = false;
        save_settings(&app, &s);
        s.selection_popup_mode.clone()
    };
    sync_selection_popup_runtime(&app, false, &mode);
}

#[tauri::command]
fn quickbar_open_settings(app: AppHandle) {
    selbar::bump_gen();
    hide_quickbar(&app);
    open_settings(&app, Some("quickbar".into()));
}

#[tauri::command]
fn quickbar_ready(state: State<AppState>) -> Option<QuickbarShowPayload> {
    let theme = lock(&state.settings).theme.clone();
    let actions_list = lock(&state.actions).list();
    let qb = lock(&state.quickbar);
    if qb.visible && !qb.selected_text.is_empty() {
        Some(QuickbarShowPayload {
            text: qb.selected_text.clone(),
            client: qb.client.clone(),
            theme,
            source_app: qb.source_app.clone(),
            actions: actions_list,
        })
    } else {
        None
    }
}

#[tauri::command]
fn quickbar_hide(app: AppHandle) {
    selbar::bump_gen();
    hide_quickbar(&app);
}

#[tauri::command]
fn quickbar_resize(
    app: AppHandle,
    state: State<AppState>,
    width: f64,
    height: f64,
    card_open: bool,
    activate: bool,
) {
    let (anchor, prev_card_open, user_moved, pinned) = {
        let mut qb = lock(&state.quickbar);
        if !qb.visible {
            return;
        }
        let prev = qb.card_open;
        qb.card_open = card_open;
        (qb.anchor, prev, qb.user_moved, qb.pinned)
    };
    let Some(w) = app.get_webview_window("quickbar") else {
        return;
    };
    let clamped_w = width.clamp(240.0, 720.0);
    let clamped_h = height.clamp(48.0, 600.0);
    let current_mon = if user_moved {
        w.current_monitor().ok().flatten()
    } else {
        None
    };
    let scale = current_mon
        .as_ref()
        .map(|m| m.scale_factor())
        .or_else(|| {
            anchor.and_then(|a| {
                app.monitor_from_point(a.cursor_x as f64, a.cursor_y as f64)
                    .ok()
                    .flatten()
                    .map(|m| m.scale_factor())
            })
        })
        .unwrap_or_else(|| w.scale_factor().unwrap_or(1.0));
    let phys_w = (clamped_w * scale).round().max(1.0) as u32;
    let phys_h = (clamped_h * scale).round().max(1.0) as u32;

    if let Some(a) = anchor {
        let work = current_mon
            .as_ref()
            .map(|m| {
                let wa = m.work_area();
                placement::WorkArea {
                    left: wa.position.x,
                    top: wa.position.y,
                    right: wa.position.x + wa.size.width as i32,
                    bottom: wa.position.y + wa.size.height as i32,
                }
            })
            .unwrap_or_else(|| work_area_and_scale_for_anchor(&app, &w, a).0);
        let rect = if user_moved || (prev_card_open && card_open) {
            // Preserve user-dragged position (pill or card) while keeping bottom edge anchored.
            if let (Ok(pos), Ok(sz)) = (w.outer_position(), w.inner_size()) {
                let desired = placement::SavedBounds {
                    x: pos.x,
                    y: pos.y + sz.height as i32 - phys_h as i32,
                    width: phys_w,
                    height: phys_h,
                };
                placement::fit_rect(desired, work)
            } else {
                selbar::compute_popup_rect(a, phys_w, phys_h, work, true)
            }
        } else {
            selbar::compute_popup_rect(a, phys_w, phys_h, work, true)
        };
        apply_quickbar_bounds(&app, &w, rect);
    } else {
        let _ = w.set_size(Size::Physical(PhysicalSize::new(phys_w, phys_h)));
    }
    selbar::set_activatable(&w, activate);
    selbar::sync_overlay_state(webview_window_hwnd(&w), true, card_open, pinned);
}

#[tauri::command]
fn quickbar_activate_input(app: AppHandle) {
    if let Some(w) = app.get_webview_window("quickbar") {
        selbar::set_activatable(&w, true);
    }
}

#[tauri::command]
fn quickbar_set_pinned(app: AppHandle, state: State<AppState>, pinned: bool) {
    let (visible, card_open) = {
        let mut qb = lock(&state.quickbar);
        qb.pinned = pinned;
        (qb.visible, qb.card_open)
    };
    let hwnd = app
        .get_webview_window("quickbar")
        .map(|w| webview_window_hwnd(&w))
        .unwrap_or(0);
    selbar::sync_overlay_state(hwnd, visible, card_open, pinned);
}

#[tauri::command]
fn quickbar_copy_text(text: String) -> Result<(), String> {
    selection::write_clipboard_text(&text)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn quickbar_answer(
    app: AppHandle,
    state: State<'_, AppState>,
    client: Option<String>,
    action: Option<String>,
    instruction: Option<String>,
    text: String,
    context: Option<String>,
    include_context: bool,
) -> Result<bridge::BridgeQuickAnswerResponse, String> {
    let clean_text: String = text.trim().chars().take(bridge::MAX_TEXT_CHARS).collect();
    let clean_ctx = context.and_then(|c| {
        let t = c.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.chars().take(bridge::MAX_CONTEXT_CHARS).collect())
        }
    });
    let clean_ins = instruction.and_then(|ins| {
        let t = ins.trim();
        if t.is_empty() {
            None
        } else {
            Some(t.chars().take(bridge::MAX_INSTRUCTION_CHARS).collect())
        }
    });
    let req = bridge::BridgeQuickAnswerRequest {
        client,
        action,
        instruction: clean_ins,
        text: clean_text,
        context: clean_ctx,
        include_context,
        provider: Some("web".into()),
    };
    let handler: Arc<dyn bridge::BridgeHandler> = Arc::new(TauriBridgeHandler { app });
    Ok(bridge::process_quick_answer(&state.bridge, &handler, req).await)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn quickbar_open_sidecar(
    app: AppHandle,
    client: Option<String>,
    action: Option<String>,
    instruction: Option<String>,
    text: String,
    context: Option<String>,
    include_context: bool,
    open_url: Option<String>,
) -> Result<serde_json::Value, String> {
    selbar::bump_gen();
    hide_quickbar(&app);
    let req = bridge::BridgeAskRequest {
        client,
        action,
        instruction,
        text,
        context,
        include_context,
        session_mode: "sidecar".into(),
        source: Some("quickbar".into()),
        open_url,
    };
    handle_bridge_ask(app, req).await
}

#[tauri::command]
async fn quickbar_open_login(app: AppHandle, client: Option<String>) -> Result<(), String> {
    let id = client.unwrap_or_else(|| "deepseek".into());
    open_predict_window_inner(&app, &id, true).await.map(|_| ())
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

    let other_raw: String = {
        let s = state.settings.lock().unwrap();
        if slot == "capture" {
            s.hotkey.clone()
        } else {
            s.capture_hotkey.clone()
        }
    };

    if other_raw.parse::<Shortcut>().is_ok_and(|other| other == new) {
        resume_paused_hotkeys(&app);
        return Err("与其他快捷键重复，请换一个组合键".into());
    }

    #[cfg(windows)]
    keycap::release_temp_hotkeys();
    unregister_all_hotkeys(&app);
    let gs = app.global_shortcut();
    if gs.register(new).is_err() {
        // Occupied by another program: restore all existing hotkeys.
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

    if let Ok(other_sc) = other_raw.parse::<Shortcut>() {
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
async fn exit_sidecar_mode(app: AppHandle) -> Result<(), String> {
    on_window_thread(&app, |owner| exit_sidecar_mode_now(owner.clone(), owner.state::<AppState>())).await
}

fn exit_sidecar_mode_now(app: AppHandle, state: State<AppState>) -> Result<(), String> {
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
async fn reset_sidecar_session(app: AppHandle) -> Result<(), String> {
    on_window_thread(&app, |owner| reset_sidecar_session_now(owner.clone(), owner.state::<AppState>())).await
}

fn reset_sidecar_session_now(app: AppHandle, state: State<AppState>) -> Result<(), String> {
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
fn set_bridge_enabled(app: AppHandle, state: State<AppState>, enabled: bool) -> Result<bridge::BridgeStatusView, String> {
    state.bridge.update_config(Some(&app.package_info().version.to_string()), |c| c.enabled = enabled)?;
    Ok(state.bridge.status_view())
}

#[tauri::command]
fn reset_bridge_token(app: AppHandle, state: State<AppState>) -> Result<bridge::BridgeStatusView, String> {
    state.bridge.update_config(Some(&app.package_info().version.to_string()), |c| c.token = bridge::generate_token())?;
    Ok(state.bridge.status_view())
}

#[tauri::command]
fn set_bridge_silent_complete(state: State<AppState>, enabled: bool) -> Result<bridge::BridgeStatusView, String> {
    state.bridge.update_config(None, |c| c.allow_silent_complete = enabled)?;
    Ok(state.bridge.status_view())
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
    state.bridge.update_config(None, |c| {
        c.ollama_url = clean_url;
        c.ollama_model = clean_model;
    })?;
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
    open_predict_window_inner(&app, &id, true).await.map(|_| ())
}

#[tauri::command]
async fn toggle_actionbar(app: AppHandle) -> Result<bool, String> {
    on_window_thread(&app, |owner| toggle_actionbar_now(owner.clone(), owner.state::<AppState>())).await
}

fn toggle_actionbar_now(app: AppHandle, state: State<AppState>) -> Result<bool, String> {
    if ACTION_BAR_OPEN.load(Ordering::SeqCst) {
        close_actionbar_internal(&app, true)?;
        return Ok(false);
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
    Ok(true)
}

#[tauri::command]
async fn dismiss_actionbar(app: AppHandle) -> Result<(), String> {
    on_window_thread(&app, |owner| close_actionbar_internal(owner, true)).await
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

fn emit_actions_changed(app: &AppHandle, list: &[actions::ActionDef]) {
    let _ = app.emit_to("ui", "actions-changed", list);
    let _ = app.emit_to("quickbar", "actions-changed", list);
    let _ = app.emit_to("settings", "actions-changed", list);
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
    drop(catalog);
    emit_actions_changed(&app, &list);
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
    drop(catalog);
    emit_actions_changed(&app, &list);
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
    drop(catalog);
    emit_actions_changed(&app, &list);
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
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}

#[tauri::command]
fn reorder_actions(
    app: AppHandle,
    state: State<AppState>,
    ids: Vec<String>,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.reorder(&ids);
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}

#[tauri::command]
fn list_running_apps() -> Vec<selection::RunningAppEntry> {
    selection::list_running_apps()
}

/// Reset all application preferences & custom actions back to factory defaults
/// while preserving all website cookies / login sessions inside WebView2/WKWebView.
#[tauri::command]
async fn reset_all_settings(app: AppHandle) -> Result<SettingsView, String> {
    on_window_thread(&app, |owner| reset_all_settings_now(owner.clone(), owner.state::<AppState>())).await
}

fn reset_all_settings_now(app: AppHandle, state: State<AppState>) -> Result<SettingsView, String> {
    #[cfg(windows)]
    keycap::cancel();
    unregister_all_hotkeys(&app);

    let defaults = Settings::default();
    {
        let mut s = lock(&state.settings);
        *s = defaults.clone();
        save_settings(&app, &s);
    }

    let (fresh_actions, actions_error) = {
        let mut cat = lock(&state.actions);
        cat.reset_all();
        if let Some(p) = actions_path(&app)
            && let Err(error) = cat.save(&p)
        {
            cat.load_error = Some(error);
        }
        (cat.list(), cat.load_error.clone())
    };

    state.hotkey_paused.store(false, Ordering::SeqCst);
    register_all_hotkeys(&app);

    let t = theme_of(&defaults.theme);
    for (_, w) in app.windows() {
        let _ = w.set_theme(t);
        if w.label() == "main" {
            sync_window_bg(&w, &defaults.theme);
            let _ = w.set_always_on_top(defaults.pinned);
            placement::apply_opacity(&w, defaults.opacity_percent);
            if ACTIVE_SIDECAR.load(Ordering::SeqCst) {
                close_actionbar_internal(&app, false)?;
            }
            show_client(&app, &w, &defaults.client)?;
            layout(&app, &w);
        }
    }
    for c in clients::ALL {
        if let Some(v) = app.get_webview(&format!("site-{}", c.id)) {
            memory::set_zoom(&v, defaults.zoom_percent);
        }
        if let Some(v) = app.get_webview(&format!("sidecar-{}", c.id)) {
            memory::set_zoom(&v, defaults.zoom_percent);
        }
    }
    {
        let mut rt = lock(&state.runtime);
        for slot in &mut rt.clients {
            slot.zoom_percent = defaults.zoom_percent;
        }
        for slot in &mut rt.sidecars {
            slot.zoom_percent = defaults.zoom_percent;
        }
    }

    for target in ["ui", "settings", "feedback", "quickbar", "orb"] {
        let _ = app.emit_to(target, "theme-changed", &defaults.theme);
    }
    let _ = app.emit_to("ui", "client-changed", &defaults.client);
    let _ = app.emit_to("ui", "pin-changed", defaults.pinned);
    let _ = app.emit_to("settings", "window-mode-changed", &defaults.window_mode);
    let _ = app.emit_to("ui", "default-action-changed", &defaults.default_action);
    let _ = app.emit_to(
        "settings",
        "excluded-apps-changed",
        &defaults.selection_excluded_apps,
    );
    emit_actions_changed(&app, &fresh_actions);
    sync_selection_popup_runtime(
        &app,
        defaults.selection_popup_enabled,
        &defaults.selection_popup_mode,
    );
    sync_floating_orb_runtime(&app, defaults.floating_orb_enabled);

    let hotkey_error = lock(&state.startup_hotkey_error).clone();
    let capture_hotkey_error = lock(&state.startup_capture_error).clone();
    Ok(SettingsView {
        settings: defaults,
        hotkey_error,
        capture_hotkey_error,
        launch_at_startup: startup::is_enabled(),
        actions: fresh_actions,
        actions_error,
    })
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
        flush_pending_bounds_save(&app);
        dismiss_companion_windows(&app);
    }
    let _ = window.minimize();
    if window.label() == "main" {
        let _ = app.emit_to("orb", "orb-main-state", false);
        schedule_hide_suspend(&app);
    }
}

#[tauri::command]
fn win_start_dragging(app: AppHandle, window: Window) {
    #[cfg(target_os = "macos")]
    {
        if objc2::MainThreadMarker::new().is_some() {
            placement::start_window_drag(&window);
        } else {
            let w = window.clone();
            let _ = app.run_on_main_thread(move || {
                placement::start_window_drag(&w);
            });
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        placement::start_window_drag(&window);
    }
}

#[tauri::command]
fn win_start_resize_dragging(app: AppHandle, window: Window, direction: String) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, ReleaseCapture, VK_LBUTTON,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, PostMessageW, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT,
            HTTOP, HTTOPLEFT, HTTOPRIGHT, WM_NCLBUTTONDOWN,
        };
        let ht = match direction.as_str() {
            "n" => HTTOP,
            "s" => HTBOTTOM,
            "e" => HTRIGHT,
            "w" => HTLEFT,
            "nw" => HTTOPLEFT,
            "ne" => HTTOPRIGHT,
            "sw" => HTBOTTOMLEFT,
            "se" => HTBOTTOMRIGHT,
            _ => return,
        };
        let w = window.clone();
        let _ = app.run_on_main_thread(move || {
            if let Ok(raw) = w.hwnd() {
                unsafe {
                    if (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) == 0 {
                        return;
                    }
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = ReleaseCapture();
                    let lparam =
                        (((pt.y as u16 as u32) << 16) | (pt.x as u16 as u32)) as usize as isize;
                    let _ = PostMessageW(
                        Some(HWND(raw.0)),
                        WM_NCLBUTTONDOWN,
                        WPARAM(ht as usize),
                        LPARAM(lparam),
                    );
                }
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (app, window, direction);
    }
}

#[tauri::command]
fn win_is_maximized(window: Window) -> bool {
    window.is_maximized().unwrap_or(false)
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
    let receipt = tokio::task::spawn_blocking({
        let contact = clean_contact.clone();
        move || {
            let payload = feedback::build_payload(
                &version, &category, &tags, &text, Some(&contact), &images,
            )?;
            drop(images);
            feedback::submit_http_post(&payload, expected_images)
        }
    })
    .await
    .map_err(|_| "发送过程出现异常，请稍后重试".to_string())??;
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

#[tauri::command]
fn get_cached_update(state: State<AppState>) -> Option<updater::UpdateCheckResult> {
    lock(&state.latest_update).clone()
}

#[tauri::command]
async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<updater::UpdateCheckResult, String> {
    let version = app.package_info().version.to_string();
    let res = tokio::task::spawn_blocking(move || updater::check_latest_release(&version))
        .await
        .map_err(|_| "检查更新异常，请稍后重试".to_string())??;
    *lock(&state.latest_update) = Some(res.clone());
    if res.has_update {
        let _ = app.emit_to("ui", "update-available", &res);
        let _ = app.emit_to("settings", "update-available", &res);
    }
    Ok(res)
}

#[tauri::command]
async fn download_and_install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    asset_url: String,
    asset_name: String,
) -> Result<String, String> {
    let verified = {
        let cached = lock(&state.latest_update);
        matches!(
            cached.as_ref(),
            Some(u)
                if u.asset_url.as_deref() == Some(asset_url.as_str())
                    && u.asset_name.as_deref() == Some(asset_name.as_str())
        )
    };
    if !verified {
        return Err("请先检查更新后再下载安装包".into());
    }
    let app_prog = app.clone();
    let path = tokio::task::spawn_blocking(move || {
        updater::download_update_asset(&asset_url, &asset_name, move |downloaded, total| {
            let percent = downloaded
                .saturating_mul(100)
                .checked_div(total)
                .map(|p| p.min(100) as u8)
                .unwrap_or(0);
            let _ = app_prog.emit_to(
                "settings",
                "update-download-progress",
                updater::UpdateDownloadProgress {
                    downloaded,
                    total,
                    percent,
                },
            );
        })
    })
    .await
    .map_err(|_| "下载线程异常".to_string())??;

    updater::launch_installer(&path)?;

    #[cfg(target_os = "windows")]
    {
        let app_exit = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            let owner = app_exit.clone();
            if app_exit.run_on_main_thread(move || app_quit(owner)).is_err() {
                eprintln!("pocketAI: 无法调度更新退出");
            }
        });
    }

    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
fn set_auto_check_updates(app: AppHandle, state: State<AppState>, enabled: bool) {
    let mut s = lock(&state.settings);
    s.auto_check_updates = enabled;
    save_settings(&app, &s);
}

#[tauri::command]
fn get_diagnostics_text(app: AppHandle, state: State<AppState>) -> String {
    let version = app.package_info().version.to_string();
    let s = lock(&state.settings).clone();
    let b = state.bridge.status_view();
    updater::build_diagnostics(
        &version,
        &s.theme,
        &s.window_mode,
        s.selection_popup_enabled,
        &s.selection_popup_mode,
        s.selection_excluded_apps.len(),
        b.running,
        b.port,
        &s.client,
    )
}

#[tauri::command]
fn app_quit(app: AppHandle) {
    flush_pending_bounds_save(&app);
    app.state::<AppState>().bridge.remove_runtime_state();
    selbar::shutdown();
    #[cfg(windows)]
    keycap::shutdown();
    app.exit(0);
}

// --------------------------------------------------------------------- run

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch (start menu, autostart, pocketai:// URI) reuses this instance.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(uri) = args.iter().find(|a| a.starts_with("pocketai://")) {
                dispatch_bridge_uri(app.clone(), uri.clone());
            } else if args.iter().any(|a| a == "--settings-about") {
                open_settings(app, Some("about".into()));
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
            settings_painted,
            settings_ready,
            prewarm_settings,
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
            set_floating_orb,
            reset_floating_orb_position,
            orb_ready,
            orb_set_mode,
            orb_toggle_main,
            orb_start_drag,
            orb_toggle_selection_popup,
            orb_open_settings,
            set_selection_popup,
            add_excluded_app,
            remove_excluded_app,
            reset_excluded_apps,
            quickbar_exclude_current_app,
            quickbar_disable_popup,
            quickbar_open_settings,
            quickbar_ready,
            quickbar_hide,
            quickbar_resize,
            quickbar_activate_input,
            quickbar_set_pinned,
            quickbar_copy_text,
            quickbar_answer,
            quickbar_open_sidecar,
            quickbar_open_login,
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
            reorder_actions,
            list_running_apps,
            reset_all_settings,
            toggle_pin,
            win_minimize,
            win_start_dragging,
            win_start_resize_dragging,
            win_is_maximized,
            win_toggle_maximize,
            win_close,
            show_settings,
            show_settings_section,
            show_feedback,
            get_feedback_meta,
            submit_feedback,
            open_external_url,
            open_config_dir,
            get_cached_update,
            check_for_updates,
            download_and_install_update,
            set_auto_check_updates,
            get_diagnostics_text,
            app_quit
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
            let open_settings_about_arg = std::env::args().any(|a| a == "--settings-about");
            let open_settings_bridge_arg = std::env::args().any(|a| a == "--settings-bridge");
            let open_settings_arg = std::env::args().any(|a| a == "--settings");
            let open_feedback_arg = std::env::args().any(|a| a == "--feedback");
            let startup_uri = std::env::args().find(|a| a.starts_with("pocketai://"));

            app.manage(AppState {
                window_tasks: Mutex::new(WindowTasks { active: true, ..Default::default() }),
                prediction_creation: std::array::from_fn(|_| tokio::sync::Mutex::new(())),
                settings_writer: Arc::new(SettingsWriter::new(settings_path(&handle))),
                settings: Mutex::new(settings.clone()),
                actions: Mutex::new(catalog),
                selection: Mutex::new(SelectionState {
                    action_id: settings.default_action.clone(),
                    ..SelectionState::default()
                }),
                quickbar: Mutex::new(QuickbarState::default()),
                quickbar_create_lock: tokio::sync::Mutex::new(()),
                orb_create_lock: tokio::sync::Mutex::new(()),
                runtime: Mutex::new(RuntimeCache::default()),
                bridge: bridge_shared.clone(),
                hotkey_paused: AtomicBool::new(false),
                startup_hotkey_error: Mutex::new(None),
                startup_capture_error: Mutex::new(None),
                latest_update: Mutex::new(None),
                tray_quickbar_item: Mutex::new(None),
                tray_orb_item: Mutex::new(None),
            });

            bridge::register_uri_scheme_windows();
            {
                let shared = bridge_shared.clone();
                let handler: Arc<dyn bridge::BridgeHandler> = Arc::new(TauriBridgeHandler {
                    app: handle.clone(),
                });
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = bridge::start_server(shared, handler).await {
                        eprintln!("pocketAI: {error}");
                    }
                });
            }

            let (init_w, init_h) = outer_size_for_card(WIN_W, WIN_H);
            let (min_w, min_h) = outer_size_for_card(432.0, 480.0);
            let mut main_builder = WindowBuilder::new(app, "main")
                .title("pocketAI")
                .inner_size(init_w, init_h)
                .min_inner_size(min_w, min_h)
                .always_on_top(settings.pinned)
                .visible(!start_background)
                .center();
            #[cfg(target_os = "macos")]
            {
                main_builder = main_builder
                    .decorations(true)
                    .shadow(true)
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true);
            }
            #[cfg(windows)]
            {
                main_builder = main_builder.decorations(false).transparent(true).shadow(false);
            }
            #[cfg(all(not(target_os = "macos"), not(windows)))]
            {
                main_builder = main_builder.decorations(false).shadow(true);
            }
            let window = main_builder.build()?;
            placement::configure_macos_window(&window);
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
                    .unwrap_or(PhysicalSize::new(init_w as u32, init_h as u32));
                placement::apply_bounds(
                    &window,
                    placement::center_rect(size.width, size.height, cur.work),
                );
            }

            let (w, h) = logical_size(&window);
            #[cfg(windows)]
            let ui_builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()))
                .transparent(true)
                .initialization_script(WIN_FRAME_INIT_JS)
                .accept_first_mouse(true);
            #[cfg(not(windows))]
            let ui_builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()))
                .accept_first_mouse(true);
            #[cfg(windows)]
            let (ui_w, ui_h) = (w, h);
            #[cfg(not(windows))]
            let (ui_w, ui_h) = {
                let _ = h;
                (w, top_chrome_height())
            };
            window.add_child(
                ui_builder,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(ui_w, ui_h),
            )?;
            let client = clients::find_or_default(&settings.client);
            if !start_background
                && let Err(error) = show_client(&handle, &window, client.id)
            {
                ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
                layout(&handle, &window);
                emit_selection_ui(&handle, true, error, true, false, false);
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
                    let active_focused = *focused || placement::is_window_foreground(&w2);
                    let _ = h2.emit_to("ui", "window-focused", active_focused);
                    let state = h2.state::<AppState>();
                    let (active, suspend_bg) = {
                        let s = lock(&state.settings);
                        (s.client.clone(), s.suspend_in_background)
                    };
                    if suspend_bg {
                        let idx = client_index(&active);
                        let want_low = !active_focused;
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
                    #[cfg(not(windows))]
                    {
                        let mode = h2.state::<AppState>().settings.lock().unwrap().theme.clone();
                        if mode == "system" {
                            let _ = w2.set_background_color(Some(surface_color_for(*t)));
                        }
                    }
                    #[cfg(windows)]
                    let _ = t;
                }
                // Closing only hides: the hotkey brings the same session back.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_main(&h2);
                }
                _ => {}
            });

            drain_window_tasks(&handle);
            register_all_hotkeys(&handle);

            {
                let app_sel = handle.clone();
                selbar::install_handler(&handle, move |ev| match ev {
                    selbar::MouseEvent::Dismiss => {
                        let app_ui = app_sel.clone();
                        let _ = app_sel.run_on_main_thread(move || {
                            hide_quickbar(&app_ui);
                        });
                    }
                    selbar::MouseEvent::Candidate {
                        seq,
                        source_hwnd,
                        anchor,
                        mod_override,
                    } => {
                        let app_task = app_sel.clone();
                        tauri::async_runtime::spawn(async move {
                            let excluded = {
                                let state = app_task.state::<AppState>();
                                lock(&state.settings).selection_excluded_apps.clone()
                            };
                            let source_app = selection::process_basename(source_hwnd);
                            if let Some(text) = selection::capture_for_mouse_popup(
                                source_hwnd,
                                anchor.down_x,
                                anchor.down_y,
                                anchor.cursor_x,
                                anchor.cursor_y,
                                &excluded,
                                mod_override,
                            )
                            .await
                                && selbar::current_gen() == seq
                            {
                                present_quickbar(
                                    app_task,
                                    text,
                                    anchor,
                                    source_app,
                                    Some(seq),
                                )
                                .await;
                            }
                        });
                    }
                });
                selbar::configure(
                    settings.selection_popup_enabled,
                    selbar::TriggerMode::parse(&settings.selection_popup_mode),
                );
                if settings.selection_popup_enabled {
                    let app_warm = handle.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(1800)).await;
                        let _ = ensure_quickbar_window(&app_warm).await;
                    });
                }
            }

            if settings.floating_orb_enabled {
                let app_orb = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(450)).await;
                    if lock(&app_orb.state::<AppState>().settings).floating_orb_enabled {
                        show_floating_orb(app_orb).await;
                    }
                });
            }

            if settings.auto_check_updates {
                let app_upd = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(6)).await;
                    let version = app_upd.package_info().version.to_string();
                    if let Ok(Ok(res)) = tokio::task::spawn_blocking(move || {
                        updater::check_latest_release(&version)
                    })
                    .await
                    {
                        *lock(&app_upd.state::<AppState>().latest_update) = Some(res.clone());
                        if res.has_update {
                            let _ = app_upd.emit_to("ui", "update-available", &res);
                            let _ = app_upd.emit_to("settings", "update-available", &res);
                        }
                    }
                });
            }

            let toggle = MenuItem::with_id(app, "toggle", "显示 / 收起", true, None::<&str>)?;
            let toggle_qb = MenuItem::with_id(
                app,
                "toggle_quickbar",
                quickbar_tray_label(settings.selection_popup_enabled),
                true,
                None::<&str>,
            )?;
            *lock(&handle.state::<AppState>().tray_quickbar_item) = Some(toggle_qb.clone());
            let toggle_orb = MenuItem::with_id(
                app,
                "toggle_orb",
                orb_tray_label(settings.floating_orb_enabled),
                true,
                None::<&str>,
            )?;
            *lock(&handle.state::<AppState>().tray_orb_item) = Some(toggle_orb.clone());
            let paste = MenuItem::with_id(app, "paste", "粘贴导入剪贴板", true, None::<&str>)?;
            let prefs = MenuItem::with_id(app, "settings", "设置…", true, None::<&str>)?;
            let fb = MenuItem::with_id(app, "feedback", "意见反馈…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出 pocketAI", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&toggle, &toggle_qb, &toggle_orb, &paste, &prefs, &fb, &quit],
            )?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("pocketAI")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "toggle" => toggle_main(app, false),
                    "toggle_quickbar" => {
                        let (next_en, mode) = {
                            let state = app.state::<AppState>();
                            let mut s = lock(&state.settings);
                            s.selection_popup_enabled = !s.selection_popup_enabled;
                            save_settings(app, &s);
                            (s.selection_popup_enabled, s.selection_popup_mode.clone())
                        };
                        sync_selection_popup_runtime(app, next_en, &mode);
                    }
                    "toggle_orb" => {
                        let next_en = {
                            let state = app.state::<AppState>();
                            let mut s = lock(&state.settings);
                            s.floating_orb_enabled = !s.floating_orb_enabled;
                            save_settings(app, &s);
                            s.floating_orb_enabled
                        };
                        sync_floating_orb_runtime(app, next_en);
                    }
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
                        app_quit(app.clone());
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
            } else if open_settings_about_arg {
                open_settings(&handle, Some("about".into()));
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
            tauri::RunEvent::ExitRequested { .. } => flush_pending_bounds_save(app),
            tauri::RunEvent::Exit => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.settings_writer.flush();
                }
            }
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
                if !has_visible_windows || !main_is_open(app) {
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
        save_settings_to_path(&path, &s).unwrap();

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

    #[test]
    fn compute_orb_rect_docks_left_and_right_and_preserves_vertical_center() {
        let work = placement::WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let docked = compute_orb_rect(work, "right", 0.62, 24, 96);
        let expanded = compute_orb_rect(work, "right", 0.62, 96, 96);
        let menu = compute_orb_rect(work, "right", 0.62, 336, 240);
        assert_eq!(docked.x + docked.width as i32, work.right);
        assert_eq!(expanded.x + expanded.width as i32, work.right);
        assert_eq!(menu.x + menu.width as i32, work.right);
        assert_eq!(docked.y + (docked.height as i32) / 2, expanded.y + (expanded.height as i32) / 2);
        assert_eq!(expanded.y + (expanded.height as i32) / 2, menu.y + (menu.height as i32) / 2);

        let left = compute_orb_rect(work, "left", 0.0, 24, 96);
        assert_eq!(left.x, work.left);
        assert!(left.y >= work.top + 24);
    }

    #[test]
    fn orb_drag_bounds_locks_cursor_and_clamps_grab_ratio() {
        assert!((clamp_grab_ratio(None) - 0.5).abs() < 1e-9);
        assert!((clamp_grab_ratio(Some(f64::NAN)) - 0.5).abs() < 1e-9);
        assert!((clamp_grab_ratio(Some(-2.0)) - 0.22).abs() < 1e-9);
        assert!((clamp_grab_ratio(Some(9.0)) - 0.78).abs() < 1e-9);

        let b1 = compute_orb_drag_bounds((1200, 500), (0.5, 0.5), 1.5, (0, 1368), (0, 2560));
        assert_eq!((b1.width, b1.height), (96, 96));
        assert_eq!((b1.x, b1.y), (1200 - 48, 500 - 48));

        // 1:1 cursor tracking with custom grab ratio
        let b2 = compute_orb_drag_bounds((1140, 530), (0.625, 0.375), 1.5, (0, 1368), (0, 2560));
        assert_eq!((b2.x, b2.y), (1140 - 60, 530 - 36));
    }

    #[test]
    fn orb_drag_bounds_handles_mixed_dpi_and_negative_secondary_monitor() {
        // Primary (150% DPI) -> Secondary left monitor (175% DPI, negative X)
        let mon1 = compute_orb_drag_bounds((100, 400), (0.5, 0.5), 1.5, (0, 1368), (-2560, 2560));
        assert_eq!((mon1.width, mon1.height), (96, 96));
        assert_eq!(mon1.x, 52);

        let mon2 = compute_orb_drag_bounds((-400, 400), (0.5, 0.5), 1.75, (0, 1516), (-2560, 2560));
        assert_eq!((mon2.width, mon2.height), (112, 112));
        assert_eq!((mon2.x, mon2.y), (-400 - 56, 400 - 56));

        // Clamps inside virtual screen outer left edge and vertical taskbar work area
        let clamped =
            compute_orb_drag_bounds((-2555, 1550), (0.5, 0.5), 1.75, (0, 1516), (-2560, 2560));
        assert_eq!(clamped.x, -2560);
        assert_eq!(clamped.y, 1516 - 112);
    }

    #[test]
    fn orb_snap_interpolation_eases_monotonically_to_target() {
        let start = placement::SavedBounds {
            x: 1200,
            y: 420,
            width: 96,
            height: 96,
        };
        let target = placement::SavedBounds {
            x: 0,
            y: 420,
            width: 96,
            height: 96,
        };
        let mut prev_x = start.x;
        for step in 1..=10 {
            let cur = interpolate_orb_snap_rect(start, target, step, 10);
            assert!(cur.x <= prev_x, "step {step} regressed: {} > {prev_x}", cur.x);
            assert_eq!((cur.width, cur.height), (target.width, target.height));
            prev_x = cur.x;
        }
        assert_eq!(interpolate_orb_snap_rect(start, target, 10, 10), target);
    }

    #[test]
    fn orb_drop_decision_stays_floating_in_middle_and_docks_near_edges() {
        let primary = placement::WorkArea {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1368,
        };
        // Middle of primary monitor @ 150% DPI (snap margin = 72px) -> stays floating
        let mid = decide_orb_drop(
            primary,
            placement::SavedBounds {
                x: 1200,
                y: 500,
                width: 96,
                height: 96,
            },
            1.5,
        );
        assert!(!mid.docked);
        assert!(mid.x_ratio.is_some());
        assert_eq!(mid.target_rect.x, 1200);
        assert_eq!(mid.target_rect.y, 500);
        assert_eq!(mid.side, "left"); // center 1248 < 1280

        // Near left edge (dist_left = 40 <= 72) -> snaps & docks left
        let near_l = decide_orb_drop(
            primary,
            placement::SavedBounds {
                x: 40,
                y: 500,
                width: 96,
                height: 96,
            },
            1.5,
        );
        assert!(near_l.docked);
        assert_eq!(near_l.side, "left");
        assert!(near_l.x_ratio.is_none());
        assert_eq!(near_l.target_rect.x, 0);

        // Near right edge (dist_right = 44 <= 72) -> snaps & docks right
        let near_r = decide_orb_drop(
            primary,
            placement::SavedBounds {
                x: 2420,
                y: 500,
                width: 96,
                height: 96,
            },
            1.5,
        );
        assert!(near_r.docked);
        assert_eq!(near_r.side, "right");
        assert!(near_r.x_ratio.is_none());
        assert_eq!(near_r.target_rect.x + near_r.target_rect.width as i32, 2560);

        // Secondary monitor with negative X @ 175% DPI (snap margin = 84px)
        let secondary = placement::WorkArea {
            left: -2560,
            top: 0,
            right: 0,
            bottom: 1516,
        };
        let sec_mid = decide_orb_drop(
            secondary,
            placement::SavedBounds {
                x: -1300,
                y: 600,
                width: 112,
                height: 112,
            },
            1.75,
        );
        assert!(!sec_mid.docked);
        assert!(sec_mid.x_ratio.is_some());
        assert_eq!(sec_mid.target_rect.x, -1300);

        let sec_right = decide_orb_drop(
            secondary,
            placement::SavedBounds {
                x: -150,
                y: 600,
                width: 112,
                height: 112,
            },
            1.75,
        );
        assert!(sec_right.docked);
        assert_eq!(sec_right.side, "right");
        assert_eq!(sec_right.target_rect.x + sec_right.target_rect.width as i32, 0);
    }

    #[test]
    fn orb_mode_rect_keeps_handle_anchored_for_floating_menu() {
        let work = placement::WorkArea {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1368,
        };
        // Right half free-floating: right edge of menu matches right edge of expanded orb
        let exp_r = compute_orb_mode_rect(work, "right", Some(0.65), 0.5, "expanded", 1.5);
        let menu_r = compute_orb_mode_rect(work, "right", Some(0.65), 0.5, "menu", 1.5);
        assert_eq!(
            exp_r.x + exp_r.width as i32,
            menu_r.x + menu_r.width as i32
        );
        // Requesting "docked" while free-floating stays expanded (never shrinks to 24px ear-tab)
        let dock_ignored = compute_orb_mode_rect(work, "right", Some(0.65), 0.5, "docked", 1.5);
        assert_eq!(dock_ignored, exp_r);

        // Left half free-floating: left edge of menu matches left edge of expanded orb
        let exp_l = compute_orb_mode_rect(work, "left", Some(0.35), 0.5, "expanded", 1.5);
        let menu_l = compute_orb_mode_rect(work, "left", Some(0.35), 0.5, "menu", 1.5);
        assert_eq!(exp_l.x, menu_l.x);
    }

    #[test]
    fn pick_saved_monitor_prefers_exact_then_containing_center() {
        let primary = placement::SavedBounds {
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
        };
        let secondary = placement::SavedBounds {
            x: -2560,
            y: 0,
            width: 2560,
            height: 1600,
        };
        let monitors = [primary, secondary];

        // Exact rect match
        assert_eq!(pick_saved_monitor(secondary, &monitors), Some(1));
        assert_eq!(pick_saved_monitor(primary, &monitors), Some(0));

        // Shifted/resized slightly but centre still inside secondary monitor
        let shifted = placement::SavedBounds {
            x: -2400,
            y: 100,
            width: 1920,
            height: 1200,
        };
        assert_eq!(pick_saved_monitor(shifted, &monitors), Some(1));

        // Disconnected monitor far outside all current monitors
        let gone = placement::SavedBounds {
            x: 9999,
            y: 0,
            width: 100,
            height: 100,
        };
        assert_eq!(pick_saved_monitor(gone, &monitors), None);
    }

    #[test]
    fn outer_size_for_card_adds_double_gutter() {
        let (w, h) = outer_size_for_card(440.0, 720.0);
        #[cfg(windows)]
        {
            assert_eq!((w, h), (464.0, 744.0));
        }
        #[cfg(not(windows))]
        {
            assert_eq!((w, h), (440.0, 720.0));
        }
    }

    #[cfg(windows)]
    #[test]
    fn site_corner_clip_script_embeds_radius_and_hook() {
        let js = site_corner_clip_script(15);
        assert!(js.contains("window.__pocketaiSetCornerRadius"));
        assert!(js.contains("var curRadius = 15;"));
        assert!(js.contains("linear-gradient(transparent,transparent)"));
        assert!(js.contains("clip-path:inset(0px round 0px 0px "));
    }
}

#[cfg(test)]
mod perf_tests;
