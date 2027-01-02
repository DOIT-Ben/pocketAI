use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::companion_windows::main_is_open;
use crate::inject_scripts::boot_init_script;
use crate::layout::{
    ORB_DOCKED_H, ORB_DOCKED_W, ORB_EXPANDED_H, ORB_EXPANDED_W, QUICKBAR_PILL_H,
    QUICKBAR_PILL_W,
};
#[cfg(windows)]
use crate::settings_store::{compute_orb_drag_bounds, compute_orb_rect, interpolate_orb_snap_rect};
use crate::settings_store::{
    compute_orb_mode_rect, compute_quickbar_pill_width, decide_orb_drop, monitor_full_bounds,
    monitor_work_area, orb_tray_label, pick_saved_monitor, quickbar_tray_label, save_settings,
    theme_of, QuickbarShowPayload,
};
use crate::{lock, placement, selbar, AppState};

pub(crate) static QUICKBAR_PROGRAMMATIC_MOVE: AtomicBool = AtomicBool::new(false);
pub(crate) static ORB_DRAGGING: AtomicBool = AtomicBool::new(false);
pub(crate) static ORB_DRAG_GEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static ORB_READY: AtomicBool = AtomicBool::new(false);

pub(crate) fn webview_window_hwnd(window: &tauri::WebviewWindow) -> isize {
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

pub(crate) async fn ensure_quickbar_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("quickbar") {
        return Ok(w);
    }
    let state = app.state::<AppState>();
    let _guard = state.quickbar_create_lock.lock().await;
    if let Some(w) = app.get_webview_window("quickbar") {
        return Ok(w);
    }
    let theme_mode = lock(&state.settings).theme.clone();
    let boot_js = boot_init_script(&theme_mode, &json!({ "theme": theme_mode }).to_string(), false);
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
        .initialization_script(boot_js)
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

pub(crate) fn work_area_and_scale_for_anchor(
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

pub(crate) fn apply_quickbar_bounds(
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

pub(crate) async fn present_quickbar(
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
    let actions_list = lock(&state.actions).list();
    let (work, scale) = work_area_and_scale_for_anchor(&app, &w, anchor);
    let pill_w = compute_quickbar_pill_width(&actions_list);
    let phys_w = (pill_w * scale).round().max(1.0) as u32;
    let phys_h = (QUICKBAR_PILL_H * scale).round().max(1.0) as u32;
    let rect = selbar::compute_popup_rect(anchor, phys_w, phys_h, work, true);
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

pub(crate) fn window_monitor_work_and_scale(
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

pub(crate) fn orb_monitor_work_and_scale(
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

pub(crate) fn apply_orb_mode_bounds(app: &AppHandle, window: &tauri::WebviewWindow, mode: &str) {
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

pub(crate) async fn ensure_orb_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    if let Some(w) = app.get_webview_window("orb") {
        return Ok(w);
    }
    let state = app.state::<AppState>();
    let _guard = state.orb_create_lock.lock().await;
    if let Some(w) = app.get_webview_window("orb") {
        return Ok(w);
    }
    let (theme_mode, side, docked, sel_en) = {
        let s = lock(&state.settings);
        (
            s.theme.clone(),
            s.floating_orb_side.clone(),
            s.floating_orb_x_ratio.is_none(),
            s.selection_popup_enabled,
        )
    };
    let boot_js = boot_init_script(
        &theme_mode,
        &json!({
            "theme": theme_mode,
            "side": side,
            "docked": docked,
            "main_open": main_is_open(app),
            "selection_popup_enabled": sel_en,
        })
        .to_string(),
        false,
    );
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
        .initialization_script(boot_js)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = w.set_theme(theme_of(&theme_mode));
    let _ = w.set_background_color(Some(Color(0, 0, 0, 0)));
    let _ = w.set_visible_on_all_workspaces(true);
    selbar::sync_orb_state(webview_window_hwnd(&w), false);
    let app_close = app.clone();
    w.on_window_event(move |ev| match ev {
        WindowEvent::CloseRequested { api, .. } => {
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
        WindowEvent::Destroyed => {
            ORB_READY.store(false, Ordering::SeqCst);
        }
        _ => {}
    });
    Ok(w)
}

pub(crate) fn reveal_orb_if_enabled(app: &AppHandle) {
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(w) = app_ui.get_webview_window("orb") else {
            return;
        };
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

pub(crate) async fn show_floating_orb(app: AppHandle) {
    if ensure_orb_window(&app).await.is_err() {
        return;
    }
    if ORB_READY.load(Ordering::SeqCst) {
        reveal_orb_if_enabled(&app);
        return;
    }
    // Wait for `orb_ready` so first paint already reflects saved side/docked/theme; fallback after 700ms.
    let app_fb = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(700)).await;
        if !ORB_READY.load(Ordering::SeqCst) {
            reveal_orb_if_enabled(&app_fb);
        }
    });
}

#[cfg(windows)]
pub(crate) fn is_primary_mouse_button_down() -> bool {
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
pub(crate) fn get_hwnd_dpi_scale(hwnd: windows::Win32::Foundation::HWND) -> f64 {
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 48 {
        dpi as f64 / 96.0
    } else {
        1.0
    }
}

#[cfg(windows)]
pub(crate) fn monitor_work_and_scale_at_point_win(pt_x: i32, pt_y: i32) -> Option<(placement::WorkArea, f64)> {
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
pub(crate) fn virtual_screen_x_bounds_win() -> (i32, i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    };
    let left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    (left, left.saturating_add(width))
}

#[cfg(windows)]
pub(crate) fn set_orb_drag_pos_win(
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
pub(crate) fn position_orb_at_cursor_win(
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
pub(crate) fn finish_orb_drag_win(app: &AppHandle, release_pt: (i32, i32), my_gen: u64) {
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
pub(crate) fn snap_orb_to_edge(app: &AppHandle) {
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

pub(crate) fn sync_floating_orb_runtime(app: &AppHandle, enabled: bool) {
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

pub(crate) fn hide_quickbar(app: &AppHandle) {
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

#[derive(Serialize, Clone)]
pub(crate) struct SelectionPopupState {
    pub(crate) enabled: bool,
    pub(crate) mode: String,
}

pub(crate) fn sync_selection_popup_runtime(app: &AppHandle, enabled: bool, mode_str: &str) {
    sync_selection_popup_runtime_inner(app, enabled, mode_str, true);
}

pub(crate) fn sync_selection_popup_runtime_inner(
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
