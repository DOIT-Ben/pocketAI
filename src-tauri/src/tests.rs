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

#[test]
fn quickbar_pill_width_matches_action_name_lengths() {
    let default_actions = vec![
        actions::ActionDef { id: "translate".into(), name: "翻译".into(), instruction: String::new(), builtin: true, overridden: false },
        actions::ActionDef { id: "explain".into(), name: "解释".into(), instruction: String::new(), builtin: true, overridden: false },
        actions::ActionDef { id: "summarize".into(), name: "总结".into(), instruction: String::new(), builtin: true, overridden: false },
        actions::ActionDef { id: "polish".into(), name: "润色".into(), instruction: String::new(), builtin: true, overridden: false },
    ];
    assert_eq!(compute_quickbar_pill_width(&default_actions), 562.0);

    let longer = vec![
        actions::ActionDef { id: "question".into(), name: "随手问".into(), instruction: String::new(), builtin: true, overridden: false },
        actions::ActionDef { id: "code".into(), name: "逐行代码解释".into(), instruction: String::new(), builtin: false, overridden: false },
        actions::ActionDef { id: "pros".into(), name: "总结优缺点".into(), instruction: String::new(), builtin: false, overridden: false },
        actions::ActionDef { id: "translate".into(), name: "翻译".into(), instruction: String::new(), builtin: true, overridden: false },
        actions::ActionDef { id: "explain".into(), name: "解释".into(), instruction: String::new(), builtin: true, overridden: false },
    ];
    // 6 + 5 + 2 + 2 = 15 units -> extra 7 -> 562 + 91 = 653
    assert_eq!(compute_quickbar_pill_width(&longer), 653.0);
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
