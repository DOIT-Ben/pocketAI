use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::path::PathBuf;

#[cfg(test)]
use serde_json::json;
use tauri::menu::MenuItem;
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{Shortcut, ShortcutState};

mod actions;
pub(crate) mod actionbar;
mod bridge;
pub(crate) mod bridge_handlers;
mod clients;
pub(crate) mod client_views;
pub(crate) mod commands;
mod feedback;
pub(crate) mod hotkeys;
pub(crate) mod inject_scripts;
#[cfg(windows)]
mod keycap;
pub(crate) mod layout;
mod memory;
pub(crate) mod overlays;
mod placement;
mod selbar;
mod selection;
pub(crate) mod settings_store;
mod startup;
pub(crate) mod tray;
mod updater;
pub(crate) mod companion_windows;

#[cfg(all(test, windows))]
use inject_scripts::site_corner_clip_script;
use settings_store::{actions_path, config_dir, load_settings, settings_path, QuickbarState, SelectionState, Settings, SettingsWriter};
#[cfg(test)]
use settings_store::{clamp_grab_ratio, compute_orb_drag_bounds, compute_orb_mode_rect, compute_orb_rect, compute_quickbar_pill_width, decide_orb_drop, interpolate_orb_snap_rect, load_settings_from_path, pick_saved_monitor, save_settings_to_path};
use hotkeys::register_all_hotkeys;
use layout::{drain_window_tasks, flush_pending_bounds_save, schedule_focus_composer, RuntimeCache, WindowTasks};
#[cfg(test)]
use layout::{outer_size_for_card, BoundsSave};
use actionbar::trigger_capture_selection;
use bridge_handlers::{dispatch_bridge_uri, TauriBridgeHandler};
use overlays::{ensure_quickbar_window, hide_quickbar, present_quickbar, show_floating_orb};
#[cfg(target_os = "macos")]
use companion_windows::main_is_open;
use companion_windows::{
    open_feedback, open_settings, prewarm_settings_resident, show_main, toggle_main,
};


pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) struct AppState {
    pub(crate) window_tasks: Mutex<WindowTasks>,
    pub(crate) prediction_creation: [tokio::sync::Mutex<()>; 4],
    pub(crate) settings_writer: Arc<SettingsWriter>,
    pub(crate) settings: Mutex<Settings>,
    pub(crate) actions: Mutex<actions::ActionCatalog>,
    pub(crate) selection: Mutex<SelectionState>,
    pub(crate) quickbar: Mutex<QuickbarState>,
    pub(crate) quickbar_create_lock: tokio::sync::Mutex<()>,
    pub(crate) orb_create_lock: tokio::sync::Mutex<()>,
    pub(crate) runtime: Mutex<RuntimeCache>,
    pub(crate) bridge: Arc<bridge::BridgeShared>,
    pub(crate) hotkey_paused: AtomicBool,
    pub(crate) startup_hotkey_error: Mutex<Option<String>>,
    pub(crate) startup_capture_error: Mutex<Option<String>>,
    pub(crate) latest_update: Mutex<Option<updater::UpdateCheckResult>>,
    pub(crate) tray_quickbar_item: Mutex<Option<MenuItem<tauri::Wry>>>,
    pub(crate) tray_orb_item: Mutex<Option<MenuItem<tauri::Wry>>>,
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
            commands::settings::get_settings,
            commands::settings::settings_painted,
            commands::settings::settings_ready,
            commands::settings::prewarm_settings,
            commands::client::set_client,
            commands::client::reload_client,
            commands::settings::set_theme_mode,
            commands::settings::set_zoom_percent,
            commands::settings::set_opacity_percent,
            commands::settings::set_window_mode,
            commands::settings::set_hide_to_tray,
            commands::settings::set_suspend_in_background,
            commands::settings::set_default_action,
            commands::settings::set_focus_on_open,
            commands::settings::set_floating_orb,
            commands::overlays::reset_floating_orb_position,
            commands::overlays::orb_ready,
            commands::overlays::orb_set_mode,
            commands::overlays::orb_toggle_main,
            commands::overlays::orb_start_drag,
            commands::overlays::orb_toggle_selection_popup,
            commands::overlays::orb_open_settings,
            commands::settings::set_selection_popup,
            commands::settings::add_excluded_app,
            commands::settings::remove_excluded_app,
            commands::settings::reset_excluded_apps,
            commands::overlays::quickbar_exclude_current_app,
            commands::overlays::quickbar_disable_popup,
            commands::overlays::quickbar_open_settings,
            commands::overlays::quickbar_ready,
            commands::overlays::quickbar_hide,
            commands::overlays::quickbar_resize,
            commands::overlays::quickbar_activate_input,
            commands::overlays::quickbar_set_pinned,
            commands::overlays::quickbar_copy_text,
            commands::overlays::quickbar_answer,
            commands::overlays::quickbar_open_sidecar,
            commands::overlays::quickbar_open_login,
            commands::settings::set_launch_at_startup,
            commands::settings::set_hotkey,
            commands::settings::reset_default_hotkeys,
            commands::settings::hotkey_pause,
            commands::settings::hotkey_resume,
            commands::settings::hotkey_record,
            commands::settings::hotkey_record_cancel,
            commands::actions::toggle_actionbar,
            commands::actions::select_action,
            commands::actions::toggle_selection_context,
            commands::client::exit_sidecar_mode,
            commands::client::reset_sidecar_session,
            commands::actions::dismiss_actionbar,
            commands::actions::copy_selection_prompt,
            commands::actions::import_clipboard_selection,
            commands::client::get_bridge_status,
            commands::client::set_bridge_enabled,
            commands::client::reset_bridge_token,
            commands::client::set_bridge_silent_complete,
            commands::client::set_bridge_ollama,
            commands::client::probe_ollama,
            commands::client::open_predict_window,
            commands::actions::save_builtin_action,
            commands::actions::reset_builtin_action,
            commands::actions::upsert_custom_action,
            commands::actions::delete_custom_action,
            commands::actions::reorder_actions,
            commands::settings::list_running_apps,
            commands::settings::reset_all_settings,
            commands::window::toggle_pin,
            commands::window::win_minimize,
            commands::window::win_start_dragging,
            commands::window::win_start_resize_dragging,
            commands::window::win_is_maximized,
            commands::window::win_toggle_maximize,
            commands::window::win_close,
            commands::window::show_settings,
            commands::window::show_settings_section,
            commands::window::settings_set_view,
            commands::window::show_feedback,
            commands::window::feedback_ready,
            commands::misc::get_feedback_meta,
            commands::misc::submit_feedback,
            commands::misc::open_external_url,
            commands::misc::open_config_dir,
            commands::update::get_cached_update,
            commands::update::check_for_updates,
            commands::update::download_and_install_update,
            commands::update::set_auto_check_updates,
            commands::update::get_diagnostics_text,
            commands::misc::app_quit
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

            layout::ACTIVE_CLIENT_IDX.store(
                layout::client_index(&settings.client),
                std::sync::atomic::Ordering::SeqCst,
            );
            let client_id = companion_windows::build_main_window(app, handle.clone(), &settings, start_background)?;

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
                                source_app.as_deref(),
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

            if !start_background
                && !open_settings_about_arg
                && !open_settings_bridge_arg
                && !open_settings_arg
            {
                let app_warm_settings = handle.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    prewarm_settings_resident(&app_warm_settings);
                });
            }

            tray::setup_tray(app, &handle, &settings)?;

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
                schedule_focus_composer(&handle, client_id.to_string());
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
mod tests;

#[cfg(test)]
mod perf_tests;
