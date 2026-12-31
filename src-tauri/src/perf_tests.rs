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
    let root = Path::new("target").join("bench.local");
    fs::create_dir_all(&root).unwrap();
    let client = clients::ClientDef {
        origin: "null",
        ..clients::ALL[0]
    };
    let payload = json!({
        "poll": clients::web_query_poll_script(&client, 0, ""),
        "insert": clients::insert_prompt_script(&client, "sample", None, true),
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
    let settings = Settings::default();
    let path = root.join("settings.json");
    sample("save settings", 5, || {
        save_settings_to_path(&path, &settings)
    });
    assert_eq!(load_settings_from_path(&path).client, settings.client);
    sample("settings read", 10, || load_settings_from_path(&path));
}
