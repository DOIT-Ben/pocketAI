//! Opt-in timing probes. See tools/bench_dom.py for the matching Chromium fixture.
use super::*;
use std::{hint::black_box, time::Instant};

fn sample<T>(label: &str, batch: usize, mut f: impl FnMut() -> T) {
    let mut times = Vec::new();
    black_box(f());
    for _ in 0..31 {
        let start = Instant::now();
        for _ in 0..batch {
            black_box(f());
        }
        times.push(start.elapsed().as_nanos() / batch as u128);
    }
    times.sort_unstable();
    println!("{label} p50/p95 ns: {} {}", times[15], times[29]);
}

#[test]
fn local_perf_probes() {
    let benchmark = std::env::var_os("POCKETAI_BENCH").is_some();
    if !benchmark {
        let mut settings = Settings::default();
        let previous = settings.client.clone();
        settings.client = "kimi".into();
        let bytes = serde_json::to_vec(&settings).unwrap();
        let restored: Settings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(restored.client, "kimi");
        assert_ne!(previous, restored.client);
        return;
    }
    // Cargo runs a unit test from the package directory, which may differ
    // from the invocation directory for a relative --manifest-path.
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"));
    let exe = std::env::current_exe().unwrap();
    let target = if target.is_absolute() {
        target.as_path()
    } else {
        exe.ancestors()
            .find(|p| p.ends_with(&target))
            .unwrap_or(&target)
    };
    let root = target.join("bench.local");
    fs::create_dir_all(&root).unwrap();
    let client = clients::ClientDef {
        origin: "null",
        ..clients::ALL[0]
    };
    #[cfg(windows)]
    fs::write(root.join("corner.js"), site_corner_clip_script(12)).unwrap();
    let payload = json!({
        "poll": clients::web_query_poll_script(&client, 0, ""),
        "http://tauri.localhost": clients::web_query_poll_script(
            &clients::ClientDef { origin: "http://tauri.localhost", ..client }, 0, ""),
        "https://tauri.localhost": clients::web_query_poll_script(
            &clients::ClientDef { origin: "https://tauri.localhost", ..client }, 0, ""),
        "replace": clients::insert_prompt_script(&client, "different", Some("sample"), false),
        "insert": clients::insert_prompt_script(&client, "sample", None, true),
        "prefix": clients::apply_action_prefix_script(&client, "instruction", None),
        "hotkey": "Ctrl+Shift+F11".parse::<Shortcut>().unwrap().id(),
    });
    fs::write(root.join("scripts.json"), payload.to_string()).unwrap();
    let excluded: Vec<String> = (0..128).map(|i| format!("Editor{i}.EXE")).collect();
    sample("selection list miss", 100, || {
        selection::matches_excluded_app(black_box("Note.EXE"), &excluded)
    });
    let long = "a".repeat(20_000);
    sample("selection 20k", 10, || {
        selection::is_meaningful_selection(black_box(&long))
    });
    let img = feedback::FeedbackImage {
        name: "image".into(),
        mime: "image/png".into(),
        data: "A".repeat(900_000),
    };
    sample("image payload", 1, || {
        feedback::build_payload("2", "问题", &[], "text", None, std::slice::from_ref(&img)).unwrap()
    });
    let settings = Settings {
        client: "kimi".into(),
        ..Settings::default()
    };
    let path = root.join("settings.json");
    sample("save settings", 5, || {
        save_settings_to_path(&path, &settings).unwrap()
    });
    assert!(path.is_file());
    assert_eq!(load_settings_from_path(&path).client, settings.client);
    sample("settings read", 10, || load_settings_from_path(&path));
}

#[test]
fn coalesced_bounds_preserve_manual_resize_and_reset_after_preset() {
    let mut save = BoundsSave::default();
    assert!(save.schedule(true, false));
    for _ in 0..10_000 {
        assert!(!save.schedule(false, false));
    }
    assert!(save.poll().is_err());
    std::thread::sleep(Duration::from_millis(420));
    assert_eq!(save.poll(), Ok(true));
    assert!(save.schedule(true, false));
    assert!(!save.schedule(true, true));
    assert!(!save.schedule(false, true));
    std::thread::sleep(Duration::from_millis(420));
    assert_eq!(save.poll(), Ok(false));
}

#[test]
fn selection_input_edges() {
    assert!(!selection::is_meaningful_selection(&"中".repeat(20_001)));
    assert!(selection::is_meaningful_selection(&"中".repeat(20_000)));
    assert!(selection::is_meaningful_selection("・🙂"));
    assert!(!selection::is_meaningful_selection("…🙂"));
    assert!(selection::is_meaningful_selection("!x"));
    assert!(selection::matches_excluded_app(
        " 编辑.EXE ",
        &["编辑.exe".into()]
    ));
    assert!(!selection::matches_excluded_app(
        "a.exe.exe",
        &["a.exe".into()]
    ));
}

#[test]
fn concurrent_atomic_writes_never_leave_a_partial_document() {
    let dir = std::env::temp_dir().join(format!("pocketai-atomic-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("item");
    let choices: Vec<_> = (1u8..=4).map(|n| vec![n; 16_384]).collect();
    actions::atomic_write_bytes(&file, &choices[0]).unwrap();
    std::thread::scope(|scope| {
        let file = &file;
        for bytes in &choices {
            scope.spawn(move || {
                for _ in 0..8 {
                    actions::atomic_write_bytes(file, bytes).unwrap();
                }
            });
        }
        for _ in 0..64 {
            assert!(choices.contains(&fs::read(file).unwrap()));
        }
    });
    assert!(choices.contains(&fs::read(&file).unwrap()));
    assert!(actions::atomic_write_bytes(&file.join("invalid"), b"bad").is_err());
    let target_dir = dir.join("cannot-replace");
    fs::create_dir(&target_dir).unwrap();
    assert!(actions::atomic_write_bytes(&target_dir, b"bad").is_err());
    fs::remove_dir(target_dir).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn settings_writer_flushes_the_latest_snapshot_across_threads() {
    let dir = std::env::temp_dir().join(format!("pocketai-writer-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.json");
    let writer = Arc::new(SettingsWriter::new(Some(path.clone())));
    let settings = Mutex::new(Settings::default());
    let io = lock(&writer.io);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..100 {
                    let mut current = lock(&settings);
                    current.zoom_percent += 1;
                    writer.enqueue(&current);
                }
            });
        }
    });
    assert!(!path.exists());
    assert_eq!(lock(&writer.pending).as_ref().unwrap().zoom_percent, 500);
    drop(io);
    writer.flush();
    assert_eq!(load_settings_from_path(&path).zoom_percent, 500);
    for n in 100..=140 {
        let mut current = lock(&settings);
        current.zoom_percent = n;
        writer.enqueue(&current);
    }
    writer.flush();
    assert_eq!(load_settings_from_path(&path).zoom_percent, 140);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn locked_file_retains_latest_dirty_snapshot_for_exit() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("pocketai-winlock-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let writer = Arc::new(SettingsWriter::new(Some(path.clone())));
    let mut settings = Settings::default();
    actions::atomic_write_bytes(&path, b"{}").unwrap();
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    settings.client = "kimi".into();
    *lock(&writer.pending) = Some(settings);
    writer.flush();
    assert_eq!(load_settings_from_path(&path).client, "deepseek");
    drop(reader);
    writer.flush();
    let actual = load_settings_from_path(&path).client;
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
    assert_eq!(
        actual, "kimi",
        "retry after sharing violation lost the dirty settings"
    );
}

#[cfg(windows)]
#[test]
fn transient_rename_contention_recovers_without_another_save() {
    use std::os::windows::fs::OpenOptionsExt;
    let path = std::env::temp_dir().join(format!("pocketai-rename-{}.json", std::process::id()));
    fs::write(&path, b"old").unwrap();
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(25));
        drop(reader);
    });
    let result = actions::atomic_write_bytes(&path, b"new");
    release.join().unwrap();
    let actual = fs::read(&path).unwrap();
    fs::remove_file(path).unwrap();
    result.unwrap();
    assert_eq!(actual, b"new");
}

#[cfg(windows)]
#[test]
fn failed_writer_preserves_newer_snapshot_and_restarts_on_enqueue() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("pocketai-dirty-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.json");
    let writer = Arc::new(SettingsWriter::new(Some(path.clone())));
    actions::atomic_write_bytes(&path, b"{}").unwrap();
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    *lock(&writer.pending) = Some(Settings::default());
    std::thread::scope(|scope| {
        scope.spawn(|| writer.flush());
        let limit = std::time::Instant::now() + Duration::from_secs(2);
        while lock(&writer.pending).is_some() {
            assert!(std::time::Instant::now() < limit);
            std::thread::yield_now();
        }
        *lock(&writer.pending) = Some(Settings {
            client: "kimi".into(),
            ..Default::default()
        });
    });
    assert_eq!(lock(&writer.pending).as_ref().unwrap().client, "kimi");
    drop(reader);
    let latest = Mutex::new(Settings {
        client: "qianwen".into(),
        ..Default::default()
    });
    writer.enqueue(&lock(&latest));
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while load_settings_from_path(&path).client != "qianwen" {
        assert!(
            std::time::Instant::now() < deadline,
            "no worker picked up replacement"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    writer.flush();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
