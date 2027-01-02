use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use serde_json::json;
use tauri::webview::WebviewBuilder;
#[cfg(windows)]
use tauri::window::Color;
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalSize, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};

use crate::actionbar::emit_selection_ui;
use crate::client_views::show_client;
use crate::hotkeys::resume_paused_hotkeys;
use crate::inject_scripts::boot_init_script;
#[cfg(windows)]
use crate::keycap;
#[cfg(not(windows))]
use crate::layout::top_chrome_height;
use crate::layout::{
    active_webview_label, client_index, flush_pending_bounds_save, layout, logical_size,
    outer_size_for_card, post_window_task, schedule_bounds_save, schedule_focus_composer,
    schedule_hide_suspend, ACTION_BAR_OPEN, ACTIVE_SIDECAR, FOCUS_GEN, VISIBILITY_GEN, WIN_H,
    WIN_W,
};
use crate::overlays::hide_quickbar;
#[cfg(not(windows))]
use crate::settings_store::surface_color_for;
use crate::settings_store::{sync_window_bg, theme_of, Settings, SettingsView};
use crate::{bridge, clients, feedback, lock, memory, placement, startup, updater, AppState};

pub(crate) fn show_main(app: &AppHandle, target_monitor: Option<placement::MonitorInfo>) {
    if let Err(error) = post_window_task(app, Box::new(move |owner| {
        show_main_now(owner, target_monitor);
    })) {
        eprintln!("pocketAI: {error}");
    }
}

pub(crate) fn show_main_now(app: &AppHandle, target_monitor: Option<placement::MonitorInfo>) {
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
        let view = app.get_webview(label);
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

pub(crate) fn main_is_open(app: &AppHandle) -> bool {
    app.get_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}

pub(crate) fn dismiss_companion_windows(app: &AppHandle) {
    hide_settings(app);
    hide_feedback(app);
    let should_hide_qb = {
        let state = app.state::<AppState>();
        let qb = lock(&state.quickbar);
        qb.visible && !qb.pinned
    };
    if should_hide_qb {
        hide_quickbar(app);
    }
}

pub(crate) fn is_any_app_window_foreground(app: &AppHandle) -> bool {
    if let Some(w) = app.get_window("main")
        && placement::is_window_foreground(&w)
    {
        return true;
    }
    for (label, revealed) in [
        ("settings", SETTINGS_REVEALED.load(Ordering::SeqCst)),
        ("feedback", FEEDBACK_REVEALED.load(Ordering::SeqCst)),
    ] {
        if !revealed {
            continue;
        }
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

pub(crate) fn hide_main(app: &AppHandle) {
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
pub(crate) fn toggle_main(app: &AppHandle, strict: bool) {
    if let Some(w) = app.get_window("main") {
        let main_visible = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
        let companion_visible = [
            ("settings", SETTINGS_REVEALED.load(Ordering::SeqCst)),
            ("feedback", FEEDBACK_REVEALED.load(Ordering::SeqCst)),
        ]
        .iter()
        .any(|(label, revealed)| {
            *revealed
                && app
                    .get_webview_window(label)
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

/// Warm-resident Settings window lifecycle.
/// Built once parked (alpha 0, click-through) with full settings/bridge/update snapshot embedded
/// synchronously in `window.__POCKETAI_BOOT__`, then kept hidden in low-memory mode on close so
/// every subsequent open wakes in a single frame (<20ms) instead of rebuilding WebView2 (~500ms).
pub(crate) static SETTINGS_PAINTED: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS_READY: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS_WANT_SHOW: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS_REVEALED: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS_PENDING_SECTION: Mutex<Option<String>> = Mutex::new(None);
pub(crate) static SETTINGS_CURRENT_VIEW: Mutex<String> = Mutex::new(String::new());
pub(crate) const SETTINGS_REVEAL_FALLBACK_MS: u64 = 800;

#[derive(Serialize, Clone)]
pub(crate) struct SettingsWakePayload {
    pub(crate) version: String,
    pub(crate) settings: SettingsView,
    pub(crate) bridge: bridge::BridgeStatusView,
    pub(crate) cached_update: Option<updater::UpdateCheckResult>,
    pub(crate) focus_section: Option<String>,
    pub(crate) need_ack: bool,
}

pub(crate) fn collect_settings_view(state: &AppState) -> SettingsView {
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

pub(crate) fn build_settings_wake_payload(
    app: &AppHandle,
    focus_section: Option<String>,
    need_ack: bool,
) -> SettingsWakePayload {
    let state = app.state::<AppState>();
    let settings = collect_settings_view(&state);
    let bridge = state.bridge.status_view();
    let cached_update = lock(&state.latest_update).clone();
    SettingsWakePayload {
        version: app.package_info().version.to_string(),
        settings,
        bridge,
        cached_update,
        focus_section,
        need_ack,
    }
}

fn center_webview_on_cursor_monitor(app: &AppHandle, w: &tauri::WebviewWindow) {
    if let (Ok(sz), Some(mon)) = (w.outer_size(), placement::cursor_monitor(app)) {
        placement::apply_webview_bounds_atomic(w, placement::center_rect(sz.width, sz.height, mon.work));
    }
}

pub(crate) fn hide_settings(app: &AppHandle) {
    SETTINGS_WANT_SHOW.store(false, Ordering::SeqCst);
    SETTINGS_REVEALED.store(false, Ordering::SeqCst);
    #[cfg(windows)]
    keycap::cancel();
    resume_paused_hotkeys(app);
    if let Some(w) = app.get_webview_window("settings") {
        let _ = app.emit_to("settings", "settings-hidden", ());
        placement::set_window_invisible(&w, false);
        let _ = w.set_skip_taskbar(true);
        let _ = w.hide();
    }
    if let Some(wv) = app.get_webview("settings") {
        memory::set_memory_low(&wv, true);
    }
}

pub(crate) fn reveal_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        if let Some(wv) = app.get_webview("settings") {
            memory::set_memory_low(&wv, false);
        }
        let first_show = !SETTINGS_REVEALED.swap(true, Ordering::SeqCst);
        if first_show {
            center_webview_on_cursor_monitor(app, &w);
            let _ = w.set_skip_taskbar(false);
            placement::set_window_invisible(&w, false);
        }
        let _ = w.show();
        if let Some(win) = app.get_window("settings") {
            placement::force_foreground(&win);
        } else {
            let _ = w.set_focus();
        }
        let pending = SETTINGS_PENDING_SECTION.lock().unwrap().take();
        if let Some(sec) = pending {
            let _ = app.emit_to("settings", "settings-focus-section", sec);
        }
    }
}

/// Show the window after `ms` if somebody still wants it and it is still parked.
pub(crate) fn schedule_settings_reveal(app: &AppHandle, ms: u64) {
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

pub(crate) fn build_settings_window(app: &AppHandle, url: String) {
    let snapshot = build_settings_wake_payload(app, None, false);
    let theme_mode = snapshot.settings.settings.theme.clone();
    let theme = theme_of(&theme_mode);
    let initial_view = url
        .split_once('#')
        .map(|(_, h)| h)
        .filter(|h| !h.is_empty())
        .unwrap_or("settings")
        .to_string();
    *SETTINGS_CURRENT_VIEW.lock().unwrap() = initial_view;
    let boot_payload = json!({
        "theme": theme_mode,
        "version": snapshot.version,
        "settings": snapshot.settings,
        "bridge": snapshot.bridge,
        "cached_update": snapshot.cached_update,
    });
    let boot_js = boot_init_script(&theme_mode, &boot_payload.to_string(), cfg!(windows));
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
        .initialization_script(boot_js)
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
            .shadow(false);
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
        let app_on_event = app.clone();
        w.on_window_event(move |ev| match ev {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                hide_settings(&app_on_event);
            }
            WindowEvent::Destroyed => {
                SETTINGS_PAINTED.store(false, Ordering::SeqCst);
                SETTINGS_READY.store(false, Ordering::SeqCst);
                SETTINGS_WANT_SHOW.store(false, Ordering::SeqCst);
                SETTINGS_REVEALED.store(false, Ordering::SeqCst);
                *SETTINGS_PENDING_SECTION.lock().unwrap() = None;
                *SETTINGS_CURRENT_VIEW.lock().unwrap() = String::new();
                #[cfg(windows)]
                keycap::cancel();
                resume_paused_hotkeys(&app_on_event);
            }
            _ => {}
        });
    }
}

pub(crate) fn prewarm_settings_resident(app: &AppHandle) {
    if app.get_webview_window("settings").is_some() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if app.get_webview_window("settings").is_some() {
            return;
        }
        build_settings_window(&app, "settings.html".to_string());
    });
}

pub(crate) fn open_settings(app: &AppHandle, focus_section: Option<String>) {
    let app = app.clone();
    let target_view = focus_section
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("settings")
        .to_string();
    // Window creation must not run on the event loop thread on Windows.
    tauri::async_runtime::spawn(async move {
        SETTINGS_WANT_SHOW.store(true, Ordering::SeqCst);
        if let Some(w) = app.get_webview_window("settings") {
            if SETTINGS_READY.load(Ordering::SeqCst) {
                let _ = SETTINGS_PENDING_SECTION.lock().unwrap().take();
                let cur_view = {
                    let mut v = SETTINGS_CURRENT_VIEW.lock().unwrap();
                    let prev = v.clone();
                    *v = target_view.clone();
                    prev
                };
                let was_revealed = SETTINGS_REVEALED.load(Ordering::SeqCst);
                if was_revealed || cur_view == target_view {
                    // Same view already painted in backing surface: 0ms wait instant wake!
                    let payload = build_settings_wake_payload(&app, Some(target_view), false);
                    let _ = app.emit_to("settings", "settings-wake", &payload);
                    reveal_settings(&app);
                } else {
                    // Hidden on a different tab/section: repaint 1 frame while alpha=0 so zero wrong-tab flash.
                    if let Some(wv) = app.get_webview("settings") {
                        memory::set_memory_low(&wv, false);
                    }
                    placement::set_window_invisible(&w, true);
                    let _ = w.show();
                    let payload = build_settings_wake_payload(&app, Some(target_view), true);
                    let _ = app.emit_to("settings", "settings-wake", &payload);
                    schedule_settings_reveal(&app, 90);
                }
            } else {
                // Prewarmed or just created and still loading: `settings_ready` reveals it once hydrated.
                *SETTINGS_PENDING_SECTION.lock().unwrap() = Some(target_view.clone());
                *SETTINGS_CURRENT_VIEW.lock().unwrap() = target_view;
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

pub(crate) static FEEDBACK_READY: AtomicBool = AtomicBool::new(false);
pub(crate) static FEEDBACK_REVEALED: AtomicBool = AtomicBool::new(false);
const FEEDBACK_REVEAL_FALLBACK_MS: u64 = 800;

pub(crate) fn hide_feedback(app: &AppHandle) {
    FEEDBACK_REVEALED.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("feedback") {
        placement::set_window_invisible(&w, false);
        let _ = w.set_skip_taskbar(true);
        let _ = w.hide();
    }
    if let Some(wv) = app.get_webview("feedback") {
        memory::set_memory_low(&wv, true);
    }
}

pub(crate) fn reveal_feedback(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("feedback") {
        if let Some(wv) = app.get_webview("feedback") {
            memory::set_memory_low(&wv, false);
        }
        let first_show = !FEEDBACK_REVEALED.swap(true, Ordering::SeqCst);
        if first_show {
            center_webview_on_cursor_monitor(app, &w);
            let _ = w.set_skip_taskbar(false);
            placement::set_window_invisible(&w, false);
        }
        let _ = w.show();
        if let Some(win) = app.get_window("feedback") {
            placement::force_foreground(&win);
        } else {
            let _ = w.set_focus();
        }
    }
}

fn schedule_feedback_reveal(app: &AppHandle, ms: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(ms)).await;
        if !FEEDBACK_REVEALED.load(Ordering::SeqCst) && app.get_webview_window("feedback").is_some()
        {
            reveal_feedback(&app);
        }
    });
}

pub(crate) fn open_feedback(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if app.get_webview_window("feedback").is_some() {
            let _ = app.emit_to("feedback", "feedback-reopen", ());
            if FEEDBACK_READY.load(Ordering::SeqCst) {
                reveal_feedback(&app);
            } else {
                schedule_feedback_reveal(&app, FEEDBACK_REVEAL_FALLBACK_MS);
            }
            return;
        }
        let (theme_mode, contact) = {
            let state = app.state::<AppState>();
            let s = lock(&state.settings);
            (s.theme.clone(), s.feedback_contact.clone())
        };
        let theme = theme_of(&theme_mode);
        let boot_js = boot_init_script(
            &theme_mode,
            &json!({
                "theme": theme_mode,
                "version": app.package_info().version.to_string(),
                "contact": contact,
                "issues_url": feedback::GITHUB_ISSUES_URL,
            })
            .to_string(),
            cfg!(windows),
        );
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
        .focused(false)
        .skip_taskbar(true)
        .initialization_script(boot_js)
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
                .shadow(false);
        }
        #[cfg(all(not(target_os = "macos"), not(windows)))]
        {
            builder = builder.decorations(false).shadow(true);
        }
        if let Ok(w) = builder.build() {
            placement::set_window_invisible(&w, true);
            let _ = w.set_skip_taskbar(true);
            placement::configure_macos_webview_window(&w);
            let _ = w.set_theme(theme);
            #[cfg(windows)]
            let _ = w.set_background_color(Some(Color(0, 0, 0, 0)));
            let app_on_event = app.clone();
            w.on_window_event(move |ev| match ev {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    hide_feedback(&app_on_event);
                }
                WindowEvent::Destroyed => {
                    FEEDBACK_READY.store(false, Ordering::SeqCst);
                    FEEDBACK_REVEALED.store(false, Ordering::SeqCst);
                }
                _ => {}
            });
            schedule_feedback_reveal(&app, FEEDBACK_REVEAL_FALLBACK_MS);
        }
    });
}

pub(crate) fn build_main_window(
    app: &tauri::App,
    handle: AppHandle,
    settings: &Settings,
    start_background: bool,
) -> tauri::Result<&'static str> {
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

    let client = clients::find_or_default(&settings.client);
    let ui_boot_js = boot_init_script(
        &settings.theme,
        &json!({
            "theme": settings.theme,
            "client": client.id,
            "pinned": settings.pinned,
        })
        .to_string(),
        cfg!(windows),
    );
    let (w, h) = logical_size(&window);
    #[cfg(windows)]
    let ui_builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()))
        .transparent(true)
        .initialization_script(ui_boot_js)
        .accept_first_mouse(true);
    #[cfg(not(windows))]
    let ui_builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()))
        .initialization_script(ui_boot_js)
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
            let suspend_bg = lock(&state.settings).suspend_in_background;
            if suspend_bg {
                let idx = crate::layout::ACTIVE_CLIENT_IDX
                    .load(Ordering::SeqCst)
                    .min(crate::layout::SITE_LABELS.len() - 1);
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
                if changed && let Some(v) = h2.get_webview(crate::layout::SITE_LABELS[idx]) {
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
    Ok(client.id)
}
