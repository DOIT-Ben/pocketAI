use std::sync::atomic::Ordering;

use tauri::webview::WebviewBuilder;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Position, Rect, Size, Url,
    WebviewUrl, Window,
};

#[cfg(windows)]
use crate::inject_scripts::site_corner_clip_script;
#[cfg(windows)]
use crate::layout::{MAIN_MAXIMIZED, SITE_CORNER_RADIUS};
use crate::layout::{
    client_index, current_frame_inset, encode_layout_key, logical_size,
    schedule_inactive_client_suspend, top_chrome_height, ACTIVE_CLIENT_IDX, ACTIVE_SIDECAR,
    SIDECAR_LABELS, SITE_LABELS,
};
use crate::settings_store::save_settings;
use crate::{clients, lock, memory, AppState};

pub(crate) fn reconcile_view(app: &AppHandle, window: &Window, id: &str, sidecar: bool) -> Result<(), String> {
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
pub(crate) fn activate_client(app: &AppHandle, id: &str, sidecar: bool, fresh: bool, url: Option<&str>) -> Result<(), String> {
    clients::find(id).ok_or("未知客户端")?;
    let w = app.get_window("main").ok_or("main window missing")?;
    let state = app.state::<AppState>();
    let previous = std::mem::replace(&mut lock(&state.settings).client, id.to_owned());
    ACTIVE_CLIENT_IDX.store(client_index(id), Ordering::SeqCst);
    let result = if sidecar {
        show_sidecar(app, &w, id, fresh, url)
    } else {
        show_client(app, &w, id)
    };
    if let Err(error) = result {
        let mut settings = lock(&state.settings);
        if settings.client == id {
            settings.client = previous.clone();
            ACTIVE_CLIENT_IDX.store(client_index(&previous), Ordering::SeqCst);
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
pub(crate) fn show_client(app: &AppHandle, window: &Window, id: &str) -> Result<(), String> {
    ACTIVE_SIDECAR.store(false, Ordering::SeqCst);
    hide_all_sidecars(app);
    let target = clients::find(id).ok_or_else(|| format!("unknown client: {id}"))?;
    let target_idx = client_index(target.id);
    ACTIVE_CLIENT_IDX.store(target_idx, Ordering::SeqCst);
    let label = SITE_LABELS[target_idx];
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
    if app.get_webview(label).is_none() {
        let url = Url::parse(target.home).map_err(|e| e.to_string())?;
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut wb = WebviewBuilder::new(label, WebviewUrl::External(url))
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
            if let Some(v) = app.get_webview(label) {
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
            if was_visible && let Some(v) = app.get_webview(SITE_LABELS[idx]) {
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

pub(crate) fn hide_all_sidecars(app: &AppHandle) {
    let state = app.state::<AppState>();
    for (idx, _c) in clients::ALL.iter().enumerate() {
        let was_visible = {
            let mut rt = lock(&state.runtime);
            let slot = &mut rt.sidecars[idx];
            let was = slot.visible;
            slot.visible = false;
            was
        };
        if was_visible && let Some(v) = app.get_webview(SIDECAR_LABELS[idx]) {
            let _ = v.hide();
            memory::set_memory_low(&v, true);
        }
    }
}

/// Isolated zero-pollution sidecar webview sharing WebView2 login cookies while
/// leaving the user's main `site-*` conversation and draft completely untouched.
pub(crate) fn show_sidecar(
    app: &AppHandle,
    window: &Window,
    id: &str,
    fresh: bool,
    target_url: Option<&str>,
) -> Result<(), String> {
    let target = clients::find(id).ok_or_else(|| format!("unknown client: {id}"))?;
    let target_idx = client_index(target.id);
    ACTIVE_CLIENT_IDX.store(target_idx, Ordering::SeqCst);
    let label = SIDECAR_LABELS[target_idx];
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
    for (idx, _c) in clients::ALL.iter().enumerate() {
        let was_visible = {
            let mut rt = lock(&state.runtime);
            let was = rt.clients[idx].visible;
            rt.clients[idx].visible = false;
            was
        };
        if was_visible && let Some(v) = app.get_webview(SITE_LABELS[idx]) {
            let _ = v.hide();
        }
    }
    // Hide other sidecar tabs.
    for (idx, _c) in clients::ALL.iter().enumerate() {
        if idx == target_idx {
            continue;
        }
        let was_visible = {
            let mut rt = lock(&state.runtime);
            let was = rt.sidecars[idx].visible;
            rt.sidecars[idx].visible = false;
            was
        };
        if was_visible && let Some(v) = app.get_webview(SIDECAR_LABELS[idx]) {
            let _ = v.hide();
        }
    }

    let mut just_created = false;
    if app.get_webview(label).is_none() {
        let url = Url::parse(initial_url_str).map_err(|e| e.to_string())?;
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut wb = WebviewBuilder::new(label, WebviewUrl::External(url))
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

    if !just_created && let Some(v) = app.get_webview(label) {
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
