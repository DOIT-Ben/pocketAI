use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::actionbar::close_actionbar_internal;
use crate::client_views::show_client;
use crate::commands::actions::emit_actions_changed;
use crate::companion_windows::{
    build_settings_window, reveal_settings, schedule_settings_reveal, SETTINGS_HYDRATE_GRACE_MS,
    SETTINGS_PAINTED, SETTINGS_PREWARM_TTL_MS, SETTINGS_READY, SETTINGS_REVEALED,
    SETTINGS_WANT_SHOW,
};
use crate::hotkeys::{register_all_hotkeys, resume_paused_hotkeys, unregister_all_hotkeys};
#[cfg(windows)]
use crate::keycap;
use crate::layout::{
    active_webview_label, client_index, layout, on_window_thread, outer_size_for_card,
    ACTIVE_SIDECAR, PROGRAMMATIC_RESIZE_GEN, READING_H, READING_W, VISIBILITY_GEN, WIN_H, WIN_W,
};
use crate::overlays::{
    sync_floating_orb_runtime, sync_selection_popup_runtime, sync_selection_popup_runtime_inner,
    SelectionPopupState,
};
use crate::settings_store::{
    actions_path, default_excluded_apps, normalize_excluded_app, save_settings, sync_window_bg,
    theme_of, Settings, SettingsView,
};
use crate::{clients, lock, memory, placement, selbar, selection, startup, AppState};

/// Front end parsed its markup and styles (first frame is about to paint).
#[tauri::command]
pub(crate) fn settings_painted(app: AppHandle) {
    SETTINGS_PAINTED.store(true, Ordering::SeqCst);
    if SETTINGS_WANT_SHOW.load(Ordering::SeqCst) && !SETTINGS_READY.load(Ordering::SeqCst) {
        schedule_settings_reveal(&app, SETTINGS_HYDRATE_GRACE_MS);
    }
}

/// Front end finished hydrating its controls.
#[tauri::command]
pub(crate) fn settings_ready(app: AppHandle) {
    SETTINGS_READY.store(true, Ordering::SeqCst);
    if SETTINGS_WANT_SHOW.load(Ordering::SeqCst) {
        reveal_settings(&app);
    }
}

/// Pointer is dwelling on the gear button: start building the settings window parked so the click feels instant.
#[tauri::command]
pub(crate) fn prewarm_settings(app: AppHandle) {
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

#[tauri::command]
pub(crate) fn get_settings(state: State<AppState>) -> SettingsView {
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
pub(crate) fn set_theme_mode(app: AppHandle, state: State<AppState>, mode: String) {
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
pub(crate) fn set_zoom_percent(app: AppHandle, state: State<AppState>, percent: u32) -> u32 {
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
pub(crate) fn set_opacity_percent(app: AppHandle, state: State<AppState>, percent: u8) -> u8 {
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
pub(crate) fn set_window_mode(app: AppHandle, state: State<AppState>, mode: String) -> String {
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
pub(crate) fn set_hide_to_tray(app: AppHandle, state: State<AppState>, hide_to_tray: bool) {
    let mut s = state.settings.lock().unwrap();
    s.hide_to_tray = hide_to_tray;
    save_settings(&app, &s);
}

#[tauri::command]
pub(crate) fn set_suspend_in_background(app: AppHandle, state: State<AppState>, enabled: bool) {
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
pub(crate) fn set_default_action(app: AppHandle, state: State<AppState>, id: String) -> String {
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
pub(crate) fn set_focus_on_open(app: AppHandle, state: State<AppState>, enabled: bool) {
    let mut s = state.settings.lock().unwrap();
    s.focus_on_open = enabled;
    save_settings(&app, &s);
}

#[tauri::command]
pub(crate) fn set_floating_orb(app: AppHandle, state: State<AppState>, enabled: bool) -> bool {
    {
        let mut s = lock(&state.settings);
        s.floating_orb_enabled = enabled;
        save_settings(&app, &s);
    }
    sync_floating_orb_runtime(&app, enabled);
    enabled
}

#[tauri::command]
pub(crate) fn set_selection_popup(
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
pub(crate) fn add_excluded_app(app: AppHandle, state: State<AppState>, app_name: String) -> Vec<String> {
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
pub(crate) fn remove_excluded_app(app: AppHandle, state: State<AppState>, app_name: String) -> Vec<String> {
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
pub(crate) fn reset_excluded_apps(app: AppHandle, state: State<AppState>) -> Vec<String> {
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
pub(crate) fn set_launch_at_startup(enabled: bool) -> Result<(), String> {
    startup::set_enabled(enabled)
}

#[tauri::command]
pub(crate) fn hotkey_pause(app: AppHandle, state: State<AppState>) {
    #[cfg(windows)]
    keycap::dbg("cmd hotkey_pause");
    state.hotkey_paused.store(true, Ordering::SeqCst);
    unregister_all_hotkeys(&app);
}

#[tauri::command]
pub(crate) fn hotkey_resume(app: AppHandle) {
    resume_paused_hotkeys(&app);
}

#[tauri::command]
pub(crate) fn hotkey_record(app: AppHandle, state: State<AppState>) -> Result<u32, String> {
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
pub(crate) fn hotkey_record_cancel(session: Option<u32>, reason: Option<String>) {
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
pub(crate) fn set_hotkey(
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
pub(crate) struct ResetHotkeysResult {
    pub(crate) hotkey: String,
    pub(crate) capture_hotkey: String,
    pub(crate) error: Option<String>,
}

#[tauri::command]
pub(crate) fn reset_default_hotkeys(app: AppHandle, state: State<AppState>) -> ResetHotkeysResult {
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
pub(crate) fn list_running_apps() -> Vec<selection::RunningAppEntry> {
    selection::list_running_apps()
}

/// Reset all application preferences & custom actions back to factory defaults
/// while preserving all website cookies / login sessions inside WebView2/WKWebView.
#[tauri::command]
pub(crate) async fn reset_all_settings(app: AppHandle) -> Result<SettingsView, String> {
    on_window_thread(&app, |owner| reset_all_settings_now(owner.clone(), owner.state::<AppState>())).await
}

pub(crate) fn reset_all_settings_now(app: AppHandle, state: State<AppState>) -> Result<SettingsView, String> {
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
