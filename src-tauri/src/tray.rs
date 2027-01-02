use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::actionbar::present_selection;
use crate::overlays::{sync_floating_orb_runtime, sync_selection_popup_runtime};
use crate::settings_store::{orb_tray_label, quickbar_tray_label, save_settings, Settings};
use crate::commands::misc::app_quit;
use crate::companion_windows::{open_feedback, open_settings, toggle_main};
use crate::{lock, placement, selection, AppState};

pub(crate) fn setup_tray(app: &tauri::App, handle: &AppHandle, settings: &Settings) -> tauri::Result<()> {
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
    Ok(())
}
