use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalSize, Position, Rect, Size,
    Window,
};

use crate::settings_store::save_settings;
use crate::companion_windows::main_is_open;
use crate::{clients, lock, memory, placement, AppState};

pub(crate) const TITLEBAR_H: f64 = 40.0;
pub(crate) const ACTIONBAR_H: f64 = 40.0;
#[cfg(windows)]
pub(crate) const WIN_GUTTER: f64 = 12.0;
#[cfg(not(windows))]
pub(crate) const WIN_GUTTER: f64 = 0.0;
#[cfg(windows)]
pub(crate) const WIN_BORDER: f64 = 1.0;
#[cfg(not(windows))]
pub(crate) const WIN_BORDER: f64 = 0.0;
#[cfg(windows)]
pub(crate) const SITE_CORNER_RADIUS: u32 = 15;
pub(crate) const WIN_W: f64 = 440.0;
pub(crate) const WIN_H: f64 = 720.0;
pub(crate) const READING_W: f64 = 760.0;
pub(crate) const READING_H: f64 = 780.0;
pub(crate) const QUICKBAR_PILL_W: f64 = 562.0;
pub(crate) const QUICKBAR_PILL_H: f64 = 60.0;
pub(crate) const ORB_DOCKED_W: f64 = 24.0;
pub(crate) const ORB_DOCKED_H: f64 = 64.0;
pub(crate) const ORB_EXPANDED_W: f64 = 64.0;
pub(crate) const ORB_EXPANDED_H: f64 = 64.0;
pub(crate) const ORB_MENU_W: f64 = 240.0;
pub(crate) const ORB_MENU_H: f64 = 180.0;
pub(crate) const ORB_EDGE_SNAP_MARGIN: f64 = 48.0;
pub(crate) const HIDE_SUSPEND_DELAY_SECS: u64 = 30;
pub(crate) const SWITCH_SUSPEND_DELAY_SECS: u64 = 15;

pub(crate) fn outer_size_for_card(w: f64, h: f64) -> (f64, f64) {
    (w + WIN_GUTTER * 2.0, h + WIN_GUTTER * 2.0)
}

pub(crate) static ACTION_BAR_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static ACTIVE_SIDECAR: AtomicBool = AtomicBool::new(false);
pub(crate) static ACTIVE_CLIENT_IDX: AtomicUsize = AtomicUsize::new(0);
pub(crate) static MAIN_MAXIMIZED: AtomicBool = AtomicBool::new(false);
pub(crate) static PROGRAMMATIC_RESIZE_GEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static VISIBILITY_GEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static FOCUS_GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) const SITE_LABELS: [&str; 4] = [
    "site-deepseek",
    "site-doubao",
    "site-qianwen",
    "site-kimi",
];
pub(crate) const SIDECAR_LABELS: [&str; 4] = [
    "sidecar-deepseek",
    "sidecar-doubao",
    "sidecar-qianwen",
    "sidecar-kimi",
];

pub(crate) type LayoutKey = (u32, u32, u32, u32);

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClientRuntime {
    pub(crate) visible: bool,
    pub(crate) low_mem: bool,
    pub(crate) suspended: bool,
    pub(crate) zoom_percent: u32,
    pub(crate) suspend_gen: u64,
    pub(crate) layout_key: Option<LayoutKey>,
    #[cfg(windows)]
    pub(crate) rounded_corners: Option<bool>,
}

#[derive(Default)]
pub(crate) struct RuntimeCache {
    pub(crate) bounds_save: BoundsSave,
    pub(crate) hide_timer: Option<tauri::async_runtime::JoinHandle<()>>,
    pub(crate) inactive_timers: [Option<tauri::async_runtime::JoinHandle<()>>; 4],
    pub(crate) ui_layout: Option<LayoutKey>,
    pub(crate) clients: [ClientRuntime; 4],
    pub(crate) sidecars: [ClientRuntime; 4],
}

pub(crate) fn client_index(id: &str) -> usize {
    clients::ALL.iter().position(|c| c.id == id).unwrap_or(0)
}

pub(crate) fn encode_layout_key(x: f64, y: f64, w: f64, h: f64) -> LayoutKey {
    (
        (x.max(0.0) * 2.0).round() as u32,
        (y.max(0.0) * 2.0).round() as u32,
        (w.max(0.0) * 2.0).round() as u32,
        (h.max(0.0) * 2.0).round() as u32,
    )
}

pub(crate) fn logical_size(window: &Window) -> (f64, f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let (def_w, def_h) = outer_size_for_card(WIN_W, WIN_H);
    let s = window
        .inner_size()
        .unwrap_or(PhysicalSize::new((def_w * scale) as u32, (def_h * scale) as u32));
    (s.width as f64 / scale, s.height as f64 / scale)
}

pub(crate) fn current_frame_inset(is_maximized: bool) -> f64 {
    if is_maximized {
        0.0
    } else {
        WIN_GUTTER + WIN_BORDER
    }
}

pub(crate) fn top_chrome_height() -> f64 {
    TITLEBAR_H
        + if ACTION_BAR_OPEN.load(Ordering::SeqCst) {
            ACTIONBAR_H
        } else {
            0.0
        }
}

pub(crate) fn active_webview_label(client_id: &str) -> &'static str {
    let idx = client_index(client_id);
    if ACTIVE_SIDECAR.load(Ordering::SeqCst) {
        SIDECAR_LABELS[idx]
    } else {
        SITE_LABELS[idx]
    }
}

pub(crate) fn active_webview_label_fast() -> &'static str {
    let idx = ACTIVE_CLIENT_IDX.load(Ordering::SeqCst).min(SITE_LABELS.len() - 1);
    if ACTIVE_SIDECAR.load(Ordering::SeqCst) {
        SIDECAR_LABELS[idx]
    } else {
        SITE_LABELS[idx]
    }
}

pub(crate) fn layout(app: &AppHandle, window: &Window) {
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let (w, h) = logical_size(window);
    let is_max = window.is_maximized().unwrap_or(false);
    if MAIN_MAXIMIZED.swap(is_max, Ordering::SeqCst) != is_max {
        let _ = app.emit_to("ui", "window-maximized", is_max);
    }
    let inset = current_frame_inset(is_max);
    let top_h = top_chrome_height();
    let inner_w = (w - inset * 2.0).max(0.0);
    let site_y = inset + top_h;
    let site_h = (h - inset * 2.0 - top_h).max(0.0);
    #[cfg(windows)]
    let (ui_x, ui_y, ui_w, ui_h) = (0.0, 0.0, w, h);
    #[cfg(not(windows))]
    let (ui_x, ui_y, ui_w, ui_h) = (0.0, 0.0, w, top_h);
    let ui_key = encode_layout_key(ui_x, ui_y, ui_w, ui_h);
    let site_key = encode_layout_key(inset, site_y, inner_w, site_h);

    let state = app.state::<AppState>();
    let active_idx = ACTIVE_CLIENT_IDX.load(Ordering::SeqCst).min(SITE_LABELS.len() - 1);
    let in_sidecar = ACTIVE_SIDECAR.load(Ordering::SeqCst);
    #[cfg(windows)]
    let want_rounded = !is_max;

    let (need_ui, need_site, need_round_sync) = {
        let mut rt = lock(&state.runtime);
        let need_ui = rt.ui_layout != Some(ui_key);
        if need_ui {
            rt.ui_layout = Some(ui_key);
        }
        let slot = if in_sidecar {
            &mut rt.sidecars[active_idx]
        } else {
            &mut rt.clients[active_idx]
        };
        let need_site = slot.layout_key != Some(site_key);
        if need_site {
            slot.layout_key = Some(site_key);
        }
        #[cfg(windows)]
        let need_round_sync = if slot.rounded_corners != Some(want_rounded) {
            slot.rounded_corners = Some(want_rounded);
            true
        } else {
            false
        };
        #[cfg(not(windows))]
        let need_round_sync = false;
        (need_ui, need_site, need_round_sync)
    };

    if need_ui && let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_bounds(Rect {
            position: Position::Logical(LogicalPosition::new(ui_x, ui_y)),
            size: Size::Logical(LogicalSize::new(ui_w, ui_h)),
        });
    }
    // Only resize the currently active webview; hidden/suspended webviews sync lazily on switch.
    let active_label = if in_sidecar {
        SIDECAR_LABELS[active_idx]
    } else {
        SITE_LABELS[active_idx]
    };
    if (need_site || need_round_sync)
        && let Some(site) = app.get_webview(active_label)
    {
        if need_site {
            let _ = site.set_bounds(Rect {
                position: Position::Logical(LogicalPosition::new(inset, site_y)),
                size: Size::Logical(LogicalSize::new(inner_w, site_h)),
            });
        }
        #[cfg(windows)]
        if need_round_sync {
            let r = if want_rounded { SITE_CORNER_RADIUS } else { 0 };
            let _ = site.eval(format!(
                "window.__pocketaiSetCornerRadius&&window.__pocketaiSetCornerRadius({r})"
            ));
        }
    }
}

pub(crate) fn schedule_focus_composer(app: &AppHandle, client_id: String) {
    let should_focus = app.state::<AppState>().settings.lock().unwrap().focus_on_open;
    if !should_focus || !main_is_open(app) {
        return;
    }
    let my_gen = FOCUS_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if FOCUS_GEN.load(Ordering::SeqCst) != my_gen {
            return;
        }
        let client = clients::find_or_default(&client_id);
        let client_idx = client_index(client.id);
        let label = active_webview_label(client.id);
        if let Some(v) = app.get_webview(label) {
            let _ = v.set_focus();
        }
        let script = clients::focus_composer_script(client);
        for delay in [0u64, 80, 180] {
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            if FOCUS_GEN.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let Some(w) = app.get_window("main") else { return };
            if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
                return;
            }
            if ACTIVE_CLIENT_IDX.load(Ordering::SeqCst) != client_idx {
                return;
            }
            let cur_label = active_webview_label(client.id);
            let Some(v) = app.get_webview(cur_label) else { return };
            match memory::eval_script_result(&v, script.clone()).await {
                Ok(res) if matches!(res.as_str(), "focused" | "occupied" | "wrong-host") => return,
                _ => {}
            }
        }
    });
}

pub(crate) fn schedule_hide_suspend(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !lock(&state.settings).suspend_in_background {
        return;
    }
    let my_gen = VISIBILITY_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(old) = lock(&state.runtime).hide_timer.take() {
        old.abort();
    }
    for (idx, client) in clients::ALL.iter().enumerate() {
        let should_lower = {
            let mut rt = lock(&state.runtime);
            if !rt.clients[idx].low_mem {
                rt.clients[idx].low_mem = true;
                true
            } else {
                false
            }
        };
        if should_lower && let Some(v) = app.get_webview(&format!("site-{}", client.id)) {
            memory::set_memory_low(&v, true);
        }
    }
    let owner = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(HIDE_SUSPEND_DELAY_SECS)).await;
        // Cancellation cannot retract a closure already in the event queue.
        // Recheck the generation on the UI thread before changing visibility.
        let app = owner.clone();
        let _ = owner.run_on_main_thread(move || {
            if VISIBILITY_GEN.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let state = app.state::<AppState>();
            if !lock(&state.settings).suspend_in_background {
                return;
            }
            let Some(w) = app.get_window("main") else { return };
            if w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false) {
                return;
            }
            for (idx, client) in clients::ALL.iter().enumerate() {
                let Some(v) = app.get_webview(&format!("site-{}", client.id)) else { continue };
                {
                    let mut rt = lock(&state.runtime);
                    let slot = &mut rt.clients[idx];
                    if slot.suspended {
                        continue;
                    }
                    slot.suspended = true;
                    slot.low_mem = true;
                }
                memory::try_suspend(&v);
            }
        });
    });
    let mut rt = lock(&state.runtime);
    if VISIBILITY_GEN.load(Ordering::SeqCst) == my_gen {
        rt.hide_timer = Some(task);
    } else {
        task.abort();
    }
}

pub(crate) fn schedule_inactive_client_suspend(app: &AppHandle, inactive_idx: usize, inactive_id: String) {
    let state = app.state::<AppState>();
    if !lock(&state.settings).suspend_in_background {
        return;
    }
    let my_gen = {
        let mut rt = lock(&state.runtime);
        if rt.clients[inactive_idx].suspended {
            return;
        }
        rt.clients[inactive_idx].suspend_gen += 1;
        rt.clients[inactive_idx].suspend_gen
    };
    let owner = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(SWITCH_SUSPEND_DELAY_SECS)).await;
        let app = owner.clone();
        let _ = owner.run_on_main_thread(move || {
            let state = app.state::<AppState>();
            {
                let s = lock(&state.settings);
                if !s.suspend_in_background || s.client == inactive_id {
                    return;
                }
            }
            let Some(v) = app.get_webview(&format!("site-{inactive_id}")) else { return };
            {
                let mut rt = lock(&state.runtime);
                let slot = &mut rt.clients[inactive_idx];
                if slot.suspend_gen != my_gen || slot.visible || slot.suspended {
                    return;
                }
                slot.suspended = true;
                slot.low_mem = true;
            }
            memory::try_suspend(&v);
        });
    });
    let mut rt = lock(&state.runtime);
    if rt.clients[inactive_idx].suspend_gen != my_gen {
        task.abort();
    } else if let Some(old) = rt.inactive_timers[inactive_idx].replace(task) {
        old.abort();
    }
}

/// One worker per burst. Move events extend the deadline without discarding
/// the resize intent. A programmatic resize supersedes earlier manual input.
#[derive(Default)]
pub(crate) struct BoundsSave {
    pub(crate) deadline: Option<tokio::time::Instant>,
    pub(crate) manual_resize: bool,
}

impl BoundsSave {
    pub(crate) fn schedule(&mut self, resized: bool, programmatic: bool) -> bool {
        if resized {
            self.manual_resize = !programmatic;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_millis(400);
        self.deadline.replace(deadline).is_none()
    }

    pub(crate) fn poll(&mut self) -> Result<bool, tokio::time::Instant> {
        if let Some(deadline) = self.deadline
            && deadline > tokio::time::Instant::now()
        {
            return Err(deadline);
        }
        self.deadline = None;
        Ok(std::mem::take(&mut self.manual_resize))
    }
}

pub(crate) fn schedule_bounds_save(app: &AppHandle, resized: bool) {
    let state = app.state::<AppState>();
    let programmatic = PROGRAMMATIC_RESIZE_GEN.load(Ordering::SeqCst) != 0;
    if !lock(&state.runtime).bounds_save.schedule(resized, programmatic) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let deadline = lock(&app.state::<AppState>().runtime).bounds_save.deadline;
            let Some(deadline) = deadline else { return };
            tokio::time::sleep_until(deadline).await;
            // Do not consume manual_resize on the worker. Hide/quit may need
            // to settle it before this callback runs on the window thread.
            let ui = app.clone();
            let (tx, rx) = tokio::sync::oneshot::channel();
            if app.run_on_main_thread(move || {
                let _ = tx.send(settle_bounds(&ui, false));
            }).is_err() {
                return;
            }
            if !matches!(rx.await, Ok(false)) {
                return;
            }
        }
    });
}

pub(crate) fn flush_pending_bounds_save(app: &AppHandle) {
    settle_bounds(app, true);
}

pub(crate) fn settle_bounds(app: &AppHandle, force: bool) -> bool {
    let Some(state) = app.try_state::<AppState>() else { return true };
    let manual = {
        let mut rt = lock(&state.runtime);
        let pending = &mut rt.bounds_save;
        if pending.deadline.is_none() {
            return true;
        }
        if force {
            pending.deadline = None;
        }
        match pending.poll() {
            Ok(value) => value,
            Err(_) => return false,
        }
    };
    let Some(window) = app.get_window("main") else { return true };
    if !window.is_visible().unwrap_or(false) {
        return true;
    }
    if let Some(bounds) = placement::capture_bounds(&window) {
        let changed = {
            let mut s = lock(&state.settings);
            let changed = manual && PROGRAMMATIC_RESIZE_GEN.load(Ordering::SeqCst) == 0
                && s.window_mode != "custom";
            if changed || s.bounds != Some(bounds) {
                s.bounds = Some(bounds);
                if changed {
                    s.window_mode = "custom".into();
                }
                save_settings(app, &s);
            }
            changed
        };
        if changed {
            let _ = app.emit_to("settings", "window-mode-changed", "custom");
        }
    }
    true
}

// WebView2 creation pumps native events. A synchronous lock around add_child
// deadlocks on re-entry. Nested commands only enqueue and return to the pump.
pub(crate) type WindowTask = Box<dyn FnOnce(&AppHandle) + Send>;

#[derive(Default)]
pub(crate) struct WindowTasks {
    pub(crate) active: bool,
    pub(crate) pending: std::collections::VecDeque<WindowTask>,
}

pub(crate) fn drain_window_tasks(app: &AppHandle) {
    let state = app.state::<AppState>();
    loop {
        let next = {
            let mut tasks = lock(&state.window_tasks);
            match tasks.pending.pop_front() {
                Some(task) => task,
                None => {
                    tasks.active = false;
                    return;
                }
            }
        };
        next(app);
    }
}

pub(crate) fn post_window_task(app: &AppHandle, task: WindowTask) -> Result<(), String> {
    // Never invoke `drain_window_tasks` inline on the caller's main-thread stack:
    // `tauri-runtime-wry`'s `run_on_main_thread` executes synchronously when already
    // on the main thread, which deadlocks WebView2 if called inside `WebMessageReceived`
    // and `add_child` pumps `CreateCoreWebView2Controller`. Hopping through Tokio
    // guarantees `run_on_main_thread` always posts asynchronously via the event loop.
    let should_dispatch = {
        let state = app.state::<AppState>();
        let mut tasks = lock(&state.window_tasks);
        tasks.pending.push_back(task);
        if tasks.active {
            false
        } else {
            tasks.active = true;
            true
        }
    };
    if should_dispatch {
        let owner = app.clone();
        tauri::async_runtime::spawn(async move {
            let ui_owner = owner.clone();
            if owner
                .run_on_main_thread(move || drain_window_tasks(&ui_owner))
                .is_err()
            {
                let state = owner.state::<AppState>();
                let mut tasks = lock(&state.window_tasks);
                tasks.pending.clear();
                tasks.active = false;
            }
        });
    }
    Ok(())
}

pub(crate) async fn on_window_thread<T: Send + 'static>(
    app: &AppHandle,
    task: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    post_window_task(app, Box::new(move |owner| {
        if !tx.is_closed() {
            let _ = tx.send(task(owner));
        }
    }))?;
    rx.await.map_err(|_| "窗口操作已取消".to_owned())?
}
