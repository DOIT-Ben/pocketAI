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
#[cfg(windows)]
mod inject_scripts;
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
use settings_store::{clamp_grab_ratio, compute_orb_drag_bounds, compute_orb_mode_rect, compute_orb_rect, decide_orb_drop, interpolate_orb_snap_rect, load_settings_from_path, pick_saved_monitor, save_settings_to_path};
use hotkeys::register_all_hotkeys;
use layout::{drain_window_tasks, flush_pending_bounds_save, schedule_focus_composer, RuntimeCache, WindowTasks};
#[cfg(test)]
use layout::{outer_size_for_card, BoundsSave};
use actionbar::trigger_capture_selection;
use bridge_handlers::{dispatch_bridge_uri, TauriBridgeHandler};
use overlays::{ensure_quickbar_window, hide_quickbar, present_quickbar, show_floating_orb};
#[cfg(target_os = "macos")]
use companion_windows::main_is_open;
use companion_windows::{open_feedback, open_settings, show_main, toggle_main};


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
            commands::window::show_feedback,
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
