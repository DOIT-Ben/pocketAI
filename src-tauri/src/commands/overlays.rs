#[cfg(windows)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
#[cfg(windows)]
use std::sync::Mutex;
use std::sync::Arc;
#[cfg(any(windows, target_os = "macos"))]
use std::time::Duration;

use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, PhysicalSize, Size, State};

use crate::bridge_handlers::{
    handle_bridge_ask, open_predict_window_inner, TauriBridgeHandler,
};
use crate::commands::settings::add_excluded_app;
use crate::companion_windows::{main_is_open, open_settings, toggle_main};
#[cfg(target_os = "macos")]
use crate::layout::ORB_EXPANDED_W;
#[cfg(windows)]
use crate::overlays::{
    finish_orb_drag_win, is_primary_mouse_button_down, position_orb_at_cursor_win,
};
#[cfg(target_os = "macos")]
use crate::overlays::snap_orb_to_edge;
use crate::overlays::{
    apply_orb_mode_bounds, apply_quickbar_bounds, hide_quickbar, reveal_orb_if_enabled,
    sync_selection_popup_runtime, webview_window_hwnd, work_area_and_scale_for_anchor,
    ORB_DRAGGING, ORB_DRAG_GEN, ORB_READY,
};
#[cfg(windows)]
use crate::settings_store::clamp_grab_ratio;
use crate::settings_store::{
    compute_orb_mode_rect, default_orb_side, default_orb_y_ratio, monitor_work_area,
    save_settings, OrbInitPayload, QuickbarShowPayload,
};
use crate::{bridge, lock, placement, selbar, selection, AppState};

#[tauri::command]
pub(crate) async fn reset_floating_orb_position(app: AppHandle) {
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
            selbar::update_orb_rect(rect);
        } else {
            apply_orb_mode_bounds(&app_ui, &w, "docked");
        }
        let _ = app_ui.emit_to("orb", "orb-reset", json!({ "side": "right", "docked": true }));
    });
}

#[tauri::command]
pub(crate) fn orb_ready(app: AppHandle, state: State<AppState>) -> OrbInitPayload {
    let (enabled, payload) = {
        let s = lock(&state.settings);
        (
            s.floating_orb_enabled,
            OrbInitPayload {
                side: s.floating_orb_side.clone(),
                docked: s.floating_orb_x_ratio.is_none(),
                theme: s.theme.clone(),
                main_open: main_is_open(&app),
                selection_popup_enabled: s.selection_popup_enabled,
            },
        )
    };
    ORB_READY.store(true, Ordering::SeqCst);
    if enabled {
        reveal_orb_if_enabled(&app);
    }
    payload
}

#[tauri::command]
pub(crate) async fn orb_set_mode(app: AppHandle, mode: String) {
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
pub(crate) async fn orb_toggle_main(app: AppHandle) {
    let app_ui = app.clone();
    let _ = app.run_on_main_thread(move || {
        toggle_main(&app_ui, false);
    });
}

#[tauri::command]
pub(crate) async fn orb_start_drag(app: AppHandle, grab_rx: Option<f64>, grab_ry: Option<f64>) {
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
pub(crate) fn orb_toggle_selection_popup(app: AppHandle, state: State<AppState>) -> bool {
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
pub(crate) fn orb_open_settings(app: AppHandle) {
    open_settings(&app, None);
}

#[tauri::command]
pub(crate) fn quickbar_exclude_current_app(app: AppHandle, state: State<AppState>) -> Vec<String> {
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
pub(crate) fn quickbar_disable_popup(app: AppHandle, state: State<AppState>) {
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
pub(crate) fn quickbar_open_settings(app: AppHandle) {
    selbar::bump_gen();
    hide_quickbar(&app);
    open_settings(&app, Some("quickbar".into()));
}

#[tauri::command]
pub(crate) fn quickbar_ready(state: State<AppState>) -> Option<QuickbarShowPayload> {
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
pub(crate) fn quickbar_hide(app: AppHandle) {
    selbar::bump_gen();
    hide_quickbar(&app);
}

#[tauri::command]
pub(crate) fn quickbar_resize(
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
pub(crate) fn quickbar_activate_input(app: AppHandle) {
    if let Some(w) = app.get_webview_window("quickbar") {
        selbar::set_activatable(&w, true);
    }
}

#[tauri::command]
pub(crate) fn quickbar_set_pinned(app: AppHandle, state: State<AppState>, pinned: bool) {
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
pub(crate) fn quickbar_copy_text(text: String) -> Result<(), String> {
    selection::write_clipboard_text(&text)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn quickbar_answer(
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
pub(crate) async fn quickbar_open_sidecar(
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
pub(crate) async fn quickbar_open_login(app: AppHandle, client: Option<String>) -> Result<(), String> {
    let id = client.unwrap_or_else(|| "deepseek".into());
    open_predict_window_inner(&app, &id, true).await.map(|_| ())
}
