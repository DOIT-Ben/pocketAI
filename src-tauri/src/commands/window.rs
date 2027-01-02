use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager, State, Window};

use crate::companion_windows::{
    dismiss_companion_windows, hide_feedback, hide_settings, open_feedback, open_settings,
    reveal_feedback, FEEDBACK_READY, SETTINGS_CURRENT_VIEW,
};
use crate::layout::{flush_pending_bounds_save, schedule_hide_suspend};
use crate::settings_store::save_settings;
use crate::{placement, AppState};

#[tauri::command]
pub(crate) fn toggle_pin(app: AppHandle, state: State<AppState>) -> bool {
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
pub(crate) fn win_minimize(app: AppHandle, window: Window) {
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
pub(crate) fn win_start_dragging(app: AppHandle, window: Window) {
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
pub(crate) fn win_start_resize_dragging(app: AppHandle, window: Window, direction: String) {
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
pub(crate) fn win_is_maximized(window: Window) -> bool {
    window.is_maximized().unwrap_or(false)
}

#[tauri::command]
pub(crate) fn win_toggle_maximize(window: Window) {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
}

/// Main window: CloseRequested hides. Settings & Feedback: hide warm-resident for instant reopen.
#[tauri::command]
pub(crate) fn win_close(app: AppHandle, window: Window) {
    match window.label() {
        "settings" => hide_settings(&app),
        "feedback" => hide_feedback(&app),
        _ => {
            let _ = window.close();
        }
    }
}

#[tauri::command]
pub(crate) fn settings_set_view(view: String) {
    *SETTINGS_CURRENT_VIEW.lock().unwrap() = view;
}

#[tauri::command]
pub(crate) fn show_settings(app: AppHandle) {
    open_settings(&app, None);
}

#[tauri::command]
pub(crate) fn show_settings_section(app: AppHandle, section: String) {
    open_settings(&app, Some(section));
}

#[tauri::command]
pub(crate) fn show_feedback(app: AppHandle) {
    open_feedback(&app);
}

#[tauri::command]
pub(crate) fn feedback_ready(app: AppHandle) -> bool {
    FEEDBACK_READY.store(true, Ordering::SeqCst);
    reveal_feedback(&app);
    true
}
