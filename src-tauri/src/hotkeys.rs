use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

use crate::AppState;

pub(crate) fn unregister_all_hotkeys(app: &AppHandle) {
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

pub(crate) fn register_all_hotkeys(app: &AppHandle) {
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

pub(crate) fn resume_paused_hotkeys(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.hotkey_paused.swap(false, Ordering::SeqCst) {
        register_all_hotkeys(app);
    }
}
