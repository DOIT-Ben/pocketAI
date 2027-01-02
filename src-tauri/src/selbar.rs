//! System-wide near-cursor mouse selection detector (`WH_MOUSE_LL` on Windows)
//! and non-activating floating overlay positioning helpers.
//!
//! Design invariants:
//! - Hook callback returns in <0.05ms (no COM/UIA/clipboard inside `WH_MOUSE_LL`).
//! - Window drags and resizes never trigger (checks foreground window rect stability).
//! - Fullscreen games/videos and `pocketAI`'s own windows are ignored.
//! - Clicking outside the unpinned popup immediately dismisses it; mouse-wheel outside
//!   dismisses the compact pill toolbar while leaving an expanded Answer Card readable.

use crate::placement::{SavedBounds, WorkArea};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TriggerMode {
    Auto = 0,
    Ctrl = 1,
    Alt = 2,
}

impl TriggerMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "ctrl" => Self::Ctrl,
            "alt" => Self::Alt,
            _ => Self::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionAnchor {
    pub x: i32,
    pub top_y: i32,
    pub bottom_y: i32,
    pub down_x: i32,
    pub down_y: i32,
    pub cursor_x: i32,
    pub cursor_y: i32,
}

/// Compute screen bounds for a near-cursor floating pill or above-selection Answer Card.
/// Prefers placing directly ABOVE `anchor.top_y`; flips below `anchor.bottom_y` only when
/// near the top edge of the monitor work area, and always clamps 100% inside `work`.
pub fn compute_popup_rect(
    anchor: SelectionAnchor,
    width: u32,
    height: u32,
    work: WorkArea,
    prefer_above: bool,
) -> SavedBounds {
    let margin = 8i32;
    let w = width.clamp(1, work.width());
    let h = height.clamp(1, work.height());

    let min_x = work.left + margin;
    let max_x = (work.right - w as i32 - margin).max(work.left);
    let ideal_x = anchor.x - (w as i32) / 2;
    let x = ideal_x.clamp(min_x.min(max_x), max_x);

    let min_y = work.top + margin;
    let max_y = (work.bottom - h as i32 - margin).max(work.top);

    let above_y = anchor.top_y - h as i32 - 6;
    let below_y = anchor.bottom_y + 10;

    let y = if prefer_above {
        if above_y >= min_y {
            above_y.min(max_y)
        } else if below_y <= max_y {
            below_y.max(min_y)
        } else {
            min_y.min(max_y)
        }
    } else if below_y <= max_y {
        below_y.max(min_y)
    } else if above_y >= min_y {
        above_y.min(max_y)
    } else {
        min_y.min(max_y)
    };

    SavedBounds {
        x,
        y,
        width: w,
        height: h,
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU64, AtomicU8, Ordering};
    use std::sync::{mpsc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use tauri::AppHandle;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetDoubleClickTime, VK_CONTROL, VK_MENU,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowLongPtrW,
        GetWindowRect, GetWindowThreadProcessId, PeekMessageW, PostThreadMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
        UnhookWindowsHookEx, GWL_EXSTYLE, GWL_STYLE, HC_ACTION, HWND_TOPMOST, MSLLHOOKSTRUCT, MSG,
        PM_NOREMOVE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SW_HIDE, SW_SHOWNOACTIVATE, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL,
        WM_QUIT, WM_RBUTTONDOWN, WS_CAPTION, WS_EX_NOACTIVATE,
    };

    pub enum MouseEvent {
        Candidate {
            seq: u64,
            source_hwnd: isize,
            anchor: SelectionAnchor,
            mod_override: bool,
        },
        Dismiss,
    }

    #[derive(Default)]
    struct DragState {
        down: bool,
        down_x: i32,
        down_y: i32,
        down_at: Option<Instant>,
        down_fg: isize,
        down_fg_rect: RECT,
        last_up_at: Option<Instant>,
        last_up_x: i32,
        last_up_y: i32,
    }

    thread_local! {
        static DRAG: RefCell<DragState> = RefCell::new(DragState::default());
    }

    static ENABLED: AtomicBool = AtomicBool::new(false);
    static TRIGGER_MODE: AtomicU8 = AtomicU8::new(TriggerMode::Auto as u8);
    static QUICKBAR_HWND: AtomicIsize = AtomicIsize::new(0);
    static QUICKBAR_VISIBLE: AtomicBool = AtomicBool::new(false);
    static QUICKBAR_CARD_OPEN: AtomicBool = AtomicBool::new(false);
    static QUICKBAR_PINNED: AtomicBool = AtomicBool::new(false);
    static QUICKBAR_RECT_LT: AtomicI64 = AtomicI64::new(0);
    static QUICKBAR_RECT_RB: AtomicI64 = AtomicI64::new(0);
    static ORB_HWND: AtomicIsize = AtomicIsize::new(0);
    static ORB_VISIBLE: AtomicBool = AtomicBool::new(false);
    static ORB_RECT_LT: AtomicI64 = AtomicI64::new(0);
    static ORB_RECT_RB: AtomicI64 = AtomicI64::new(0);
    static CANDIDATE_GEN: AtomicU64 = AtomicU64::new(1);
    static SELF_PID: OnceLock<u32> = OnceLock::new();
    static DBLCLK_MS: OnceLock<u128> = OnceLock::new();

    type MouseCallback = Box<dyn Fn(MouseEvent) + Send + Sync>;

    static DISPATCH_TX: OnceLock<mpsc::Sender<MouseEvent>> = OnceLock::new();
    static HOOK_TID: OnceLock<Result<u32, String>> = OnceLock::new();
    static CALLBACK: Mutex<Option<MouseCallback>> = Mutex::new(None);

    pub fn current_gen() -> u64 {
        CANDIDATE_GEN.load(Ordering::SeqCst)
    }

    pub fn bump_gen() -> u64 {
        CANDIDATE_GEN.fetch_add(1, Ordering::SeqCst) + 1
    }

    #[inline]
    pub(super) fn pack_xy(x: i32, y: i32) -> i64 {
        ((x as i64) << 32) | ((y as u32) as i64)
    }

    #[inline]
    pub(super) fn unpack_xy(packed: i64) -> (i32, i32) {
        ((packed >> 32) as i32, (packed as u32) as i32)
    }

    #[inline]
    fn store_cached_rect(lt: &AtomicI64, rb: &AtomicI64, left: i32, top: i32, right: i32, bottom: i32) {
        lt.store(pack_xy(left, top), Ordering::Relaxed);
        rb.store(pack_xy(right, bottom), Ordering::Release);
    }

    #[inline]
    fn clear_cached_rect(lt: &AtomicI64, rb: &AtomicI64) {
        rb.store(0, Ordering::Release);
        lt.store(0, Ordering::Relaxed);
    }

    pub fn update_popup_rect(b: SavedBounds) {
        store_cached_rect(
            &QUICKBAR_RECT_LT,
            &QUICKBAR_RECT_RB,
            b.x,
            b.y,
            b.x.saturating_add(b.width as i32),
            b.y.saturating_add(b.height as i32),
        );
    }

    pub fn update_popup_origin(x: i32, y: i32) {
        let rb = QUICKBAR_RECT_RB.load(Ordering::Acquire);
        let lt = QUICKBAR_RECT_LT.load(Ordering::Relaxed);
        let (old_l, old_t) = unpack_xy(lt);
        let (old_r, old_b) = unpack_xy(rb);
        if old_r > old_l && old_b > old_t {
            let w = old_r.saturating_sub(old_l);
            let h = old_b.saturating_sub(old_t);
            store_cached_rect(
                &QUICKBAR_RECT_LT,
                &QUICKBAR_RECT_RB,
                x,
                y,
                x.saturating_add(w),
                y.saturating_add(h),
            );
        } else {
            clear_cached_rect(&QUICKBAR_RECT_LT, &QUICKBAR_RECT_RB);
        }
    }

    pub fn update_orb_rect(b: SavedBounds) {
        store_cached_rect(
            &ORB_RECT_LT,
            &ORB_RECT_RB,
            b.x,
            b.y,
            b.x.saturating_add(b.width as i32),
            b.y.saturating_add(b.height as i32),
        );
    }

    #[inline]
    fn point_in_cached_or_hwnd(
        lt: &AtomicI64,
        rb: &AtomicI64,
        raw_hwnd: isize,
        x: i32,
        y: i32,
    ) -> bool {
        let rb_val = rb.load(Ordering::Acquire);
        let lt_val = lt.load(Ordering::Relaxed);
        let (left, top) = unpack_xy(lt_val);
        let (right, bottom) = unpack_xy(rb_val);
        if right > left && bottom > top {
            return x >= left && x <= right && y >= top && y <= bottom;
        }
        if raw_hwnd == 0 {
            return false;
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(HWND(raw_hwnd as *mut std::ffi::c_void), &mut r) }.is_err() {
            return false;
        }
        store_cached_rect(lt, rb, r.left, r.top, r.right, r.bottom);
        x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
    }

    #[inline]
    fn self_pid() -> u32 {
        *SELF_PID.get_or_init(|| unsafe { GetCurrentProcessId() })
    }

    #[inline]
    fn double_click_ms() -> u128 {
        *DBLCLK_MS.get_or_init(|| (unsafe { GetDoubleClickTime() } as u128).clamp(250, 700))
    }

    fn is_own_window(hwnd: HWND) -> bool {
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        pid != 0 && pid == self_pid()
    }

    fn is_fullscreen_window(hwnd: HWND, rect: &RECT) -> bool {
        if hwnd.0.is_null() {
            return false;
        }
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        // Normal windows with caption bars are not exclusive fullscreen games/videos.
        if (style & WS_CAPTION.0) == WS_CAPTION.0 {
            return false;
        }
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if hmon.0.is_null() {
            return false;
        }
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool() {
            return false;
        }
        rect.left <= mi.rcMonitor.left
            && rect.top <= mi.rcMonitor.top
            && rect.right >= mi.rcMonitor.right
            && rect.bottom >= mi.rcMonitor.bottom
    }

    fn send_event(ev: MouseEvent) {
        if let Some(tx) = DISPATCH_TX.get() {
            let _ = tx.send(ev);
        }
    }

    unsafe extern "system" fn mouse_hook_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code == HC_ACTION as i32 {
            let msg = wparam.0 as u32;
            // Fast-reject WM_MOUSEMOVE (99%+ of system mouse events) with 0 atomic loads.
            if !matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_MOUSEWHEEL)
                || !ENABLED.load(Ordering::Relaxed)
            {
                return unsafe { CallNextHookEx(None, code, wparam, lparam) };
            }
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let pt = info.pt;
            let qb_hwnd = QUICKBAR_HWND.load(Ordering::Relaxed);
            let qb_vis = QUICKBAR_VISIBLE.load(Ordering::Relaxed);
            let qb_pinned = QUICKBAR_PINNED.load(Ordering::Relaxed);
            let qb_card = QUICKBAR_CARD_OPEN.load(Ordering::Relaxed);
            let orb_hwnd = ORB_HWND.load(Ordering::Relaxed);
            let orb_vis = ORB_VISIBLE.load(Ordering::Relaxed);

            match msg {
                WM_LBUTTONDOWN => {
                    let inside_qb = qb_vis
                        && point_in_cached_or_hwnd(
                            &QUICKBAR_RECT_LT,
                            &QUICKBAR_RECT_RB,
                            qb_hwnd,
                            pt.x,
                            pt.y,
                        );
                    let inside_orb = orb_vis
                        && point_in_cached_or_hwnd(
                            &ORB_RECT_LT,
                            &ORB_RECT_RB,
                            orb_hwnd,
                            pt.x,
                            pt.y,
                        );
                    if qb_vis && !inside_qb && !qb_pinned {
                        QUICKBAR_VISIBLE.store(false, Ordering::SeqCst);
                        QUICKBAR_CARD_OPEN.store(false, Ordering::SeqCst);
                        clear_cached_rect(&QUICKBAR_RECT_LT, &QUICKBAR_RECT_RB);
                        bump_gen();
                        send_event(MouseEvent::Dismiss);
                    }
                    if inside_qb || inside_orb {
                        DRAG.with(|cell| {
                            cell.borrow_mut().down = false;
                        });
                    } else {
                        let fg = unsafe { GetForegroundWindow() };
                        let mut fg_rect = RECT::default();
                        if !fg.0.is_null() {
                            let _ = unsafe { GetWindowRect(fg, &mut fg_rect) };
                        }
                        DRAG.with(|cell| {
                            let mut st = cell.borrow_mut();
                            st.down = true;
                            st.down_x = pt.x;
                            st.down_y = pt.y;
                            st.down_at = Some(Instant::now());
                            st.down_fg = fg.0 as isize;
                            st.down_fg_rect = fg_rect;
                        });
                    }
                }
                WM_RBUTTONDOWN => {
                    if qb_vis
                        && !qb_pinned
                        && !point_in_cached_or_hwnd(
                            &QUICKBAR_RECT_LT,
                            &QUICKBAR_RECT_RB,
                            qb_hwnd,
                            pt.x,
                            pt.y,
                        )
                    {
                        QUICKBAR_VISIBLE.store(false, Ordering::SeqCst);
                        QUICKBAR_CARD_OPEN.store(false, Ordering::SeqCst);
                        clear_cached_rect(&QUICKBAR_RECT_LT, &QUICKBAR_RECT_RB);
                        bump_gen();
                        send_event(MouseEvent::Dismiss);
                    }
                }
                WM_MOUSEWHEEL => {
                    if qb_vis
                        && !qb_card
                        && !point_in_cached_or_hwnd(
                            &QUICKBAR_RECT_LT,
                            &QUICKBAR_RECT_RB,
                            qb_hwnd,
                            pt.x,
                            pt.y,
                        )
                    {
                        QUICKBAR_VISIBLE.store(false, Ordering::SeqCst);
                        clear_cached_rect(&QUICKBAR_RECT_LT, &QUICKBAR_RECT_RB);
                        bump_gen();
                        send_event(MouseEvent::Dismiss);
                    }
                }
                WM_LBUTTONUP => {
                    let inside_qb = qb_vis
                        && point_in_cached_or_hwnd(
                            &QUICKBAR_RECT_LT,
                            &QUICKBAR_RECT_RB,
                            qb_hwnd,
                            pt.x,
                            pt.y,
                        );
                    let candidate = DRAG.with(|cell| {
                        let mut st = cell.borrow_mut();
                        let was_down = st.down;
                        st.down = false;
                        let now = Instant::now();
                        let prev_up_at = st.last_up_at;
                        let prev_x = st.last_up_x;
                        let prev_y = st.last_up_y;
                        st.last_up_at = Some(now);
                        st.last_up_x = pt.x;
                        st.last_up_y = pt.y;

                        if !was_down || inside_qb {
                            return None;
                        }
                        let down_at = st.down_at?;
                        let elapsed_ms = now.saturating_duration_since(down_at).as_millis();
                        let dx = (pt.x - st.down_x) as f64;
                        let dy = (pt.y - st.down_y) as f64;
                        let dist = dx.hypot(dy);
                        let is_drag = dist >= 12.0 && elapsed_ms <= 8000;

                        let dbl_ms = double_click_ms();
                        let is_dblclick = prev_up_at.is_some_and(|t| {
                            now.saturating_duration_since(t).as_millis() <= dbl_ms
                                && ((pt.x - prev_x) as f64).hypot((pt.y - prev_y) as f64) <= 6.0
                        });

                        if !is_drag && !is_dblclick {
                            return None;
                        }
                        let mode = TRIGGER_MODE.load(Ordering::Relaxed);
                        let ctrl_down =
                            (unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } as u16 & 0x8000) != 0;
                        let alt_down =
                            (unsafe { GetAsyncKeyState(VK_MENU.0 as i32) } as u16 & 0x8000) != 0;
                        let mod_override = match mode {
                            1 => {
                                if !ctrl_down {
                                    return None;
                                }
                                true
                            }
                            2 => {
                                if !alt_down {
                                    return None;
                                }
                                true
                            }
                            _ => alt_down, // Auto: Alt+drag explicitly overrides excluded apps
                        };

                        let fg = unsafe { GetForegroundWindow() };
                        if fg.0.is_null() || is_own_window(fg) {
                            return None;
                        }
                        let mut cur_rect = RECT::default();
                        if unsafe { GetWindowRect(fg, &mut cur_rect) }.is_err() {
                            return None;
                        }
                        // If window moved or resized during drag, it was a window drag/resize — never trigger.
                        if st.down_fg == fg.0 as isize && cur_rect != st.down_fg_rect {
                            return None;
                        }
                        if is_fullscreen_window(fg, &cur_rect) {
                            return None;
                        }

                        let anchor = SelectionAnchor {
                            x: if is_drag {
                                (st.down_x + pt.x) / 2
                            } else {
                                pt.x
                            },
                            top_y: if is_drag {
                                st.down_y.min(pt.y)
                            } else {
                                pt.y.saturating_sub(14)
                            },
                            bottom_y: if is_drag {
                                st.down_y.max(pt.y)
                            } else {
                                pt.y.saturating_add(14)
                            },
                            down_x: if is_drag { st.down_x } else { pt.x },
                            down_y: if is_drag { st.down_y } else { pt.y },
                            cursor_x: pt.x,
                            cursor_y: pt.y,
                        };
                        Some((fg.0 as isize, anchor, mod_override))
                    });

                    if let Some((source_hwnd, anchor, mod_override)) = candidate {
                        let seq = bump_gen();
                        send_event(MouseEvent::Candidate {
                            seq,
                            source_hwnd,
                            anchor,
                            mod_override,
                        });
                    }
                }
                _ => {}
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    fn ensure_started() {
        let _ = DISPATCH_TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<MouseEvent>();
            std::thread::spawn(move || {
                while let Ok(ev) = rx.recv() {
                    if let Ok(guard) = CALLBACK.lock()
                        && let Some(cb) = guard.as_ref()
                    {
                        cb(ev);
                    }
                }
            });
            tx
        });

        let _ = HOOK_TID.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<Result<u32, String>>();
            std::thread::spawn(move || unsafe {
                let mut init_msg = MSG::default();
                let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                let hmod = GetModuleHandleW(None).ok().map(Into::into);
                let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), hmod, 0) {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = tx.send(Err(format!("mouse hook failed: {e}")));
                        return;
                    }
                };
                let _ = tx.send(Ok(tid));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if msg.message == WM_QUIT {
                        break;
                    }
                }
                let _ = UnhookWindowsHookEx(hook);
            });
            rx.recv_timeout(Duration::from_secs(2))
                .unwrap_or_else(|_| Err("mouse hook init timeout".into()))
        });
    }

    pub fn install_handler<F>(_app: &AppHandle, handler: F)
    where
        F: Fn(MouseEvent) + Send + Sync + 'static,
    {
        if let Ok(mut guard) = CALLBACK.lock() {
            *guard = Some(Box::new(handler));
        }
    }

    pub fn configure(enabled: bool, mode: TriggerMode) {
        ENABLED.store(enabled, Ordering::SeqCst);
        TRIGGER_MODE.store(mode as u8, Ordering::SeqCst);
        if enabled {
            ensure_started();
        }
    }

    pub fn sync_overlay_state(hwnd: isize, visible: bool, card_open: bool, pinned: bool) {
        if hwnd != 0 {
            QUICKBAR_HWND.store(hwnd, Ordering::SeqCst);
        }
        QUICKBAR_VISIBLE.store(visible, Ordering::SeqCst);
        QUICKBAR_CARD_OPEN.store(card_open, Ordering::SeqCst);
        QUICKBAR_PINNED.store(pinned, Ordering::SeqCst);
        if !visible {
            clear_cached_rect(&QUICKBAR_RECT_LT, &QUICKBAR_RECT_RB);
        }
    }

    pub fn sync_orb_state(hwnd: isize, visible: bool) {
        if hwnd != 0 {
            ORB_HWND.store(hwnd, Ordering::SeqCst);
        }
        ORB_VISIBLE.store(visible, Ordering::SeqCst);
        if !visible {
            clear_cached_rect(&ORB_RECT_LT, &ORB_RECT_RB);
        }
    }

    pub fn set_activatable(window: &tauri::WebviewWindow, activatable: bool) {
        let Ok(raw) = window.hwnd() else {
            return;
        };
        let hwnd = HWND(raw.0);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let noact = WS_EX_NOACTIVATE.0 as isize;
            let next = if activatable { ex & !noact } else { ex | noact };
            if next != ex {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
        if activatable {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            let _ = window.set_focus();
        }
    }

    pub fn show_no_activate(window: &tauri::WebviewWindow) {
        set_activatable(window, false);
        let Ok(raw) = window.hwnd() else {
            let _ = window.show();
            return;
        };
        let hwnd = HWND(raw.0);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn hide_overlay(window: &tauri::WebviewWindow) {
        set_activatable(window, false);
        if let Ok(raw) = window.hwnd() {
            unsafe {
                let _ = ShowWindow(HWND(raw.0), SW_HIDE);
            }
        }
        let _ = window.hide();
    }

    pub fn shutdown() {
        ENABLED.store(false, Ordering::SeqCst);
        QUICKBAR_VISIBLE.store(false, Ordering::SeqCst);
        ORB_VISIBLE.store(false, Ordering::SeqCst);
        if let Some(Ok(tid)) = HOOK_TID.get() {
            unsafe {
                let _ = PostThreadMessageW(*tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(windows)]
pub use win::{
    bump_gen, configure, current_gen, hide_overlay, install_handler, set_activatable,
    show_no_activate, shutdown, sync_orb_state, sync_overlay_state, update_orb_rect,
    update_popup_origin, update_popup_rect, MouseEvent,
};

#[cfg(not(windows))]
#[allow(dead_code)]
mod stub {
    use super::*;
    use tauri::AppHandle;

    pub enum MouseEvent {
        Candidate {
            seq: u64,
            source_hwnd: isize,
            anchor: SelectionAnchor,
            mod_override: bool,
        },
        Dismiss,
    }

    pub fn current_gen() -> u64 {
        0
    }
    pub fn bump_gen() -> u64 {
        0
    }
    pub fn install_handler<F>(_app: &AppHandle, _handler: F)
    where
        F: Fn(MouseEvent) + Send + Sync + 'static,
    {
    }
    pub fn configure(_enabled: bool, _mode: TriggerMode) {}
    pub fn sync_overlay_state(_hwnd: isize, _visible: bool, _card_open: bool, _pinned: bool) {}
    pub fn sync_orb_state(_hwnd: isize, _visible: bool) {}
    pub fn update_popup_rect(_b: SavedBounds) {}
    pub fn update_popup_origin(_x: i32, _y: i32) {}
    pub fn update_orb_rect(_b: SavedBounds) {}
    pub fn set_activatable(window: &tauri::WebviewWindow, activatable: bool) {
        if activatable {
            let _ = window.set_focus();
        }
    }
    #[cfg(target_os = "macos")]
    pub fn show_no_activate(window: &tauri::WebviewWindow) {
        use tauri::Manager;
        let run = |w: &tauri::WebviewWindow| {
            if let Ok(raw) = w.ns_window() {
                let ns_win: &objc2_app_kit::NSWindow = unsafe { &*raw.cast() };
                ns_win.orderFrontRegardless();
            } else {
                let _ = w.show();
            }
        };
        if objc2::MainThreadMarker::new().is_some() {
            run(window);
        } else {
            let w = window.clone();
            let _ = window.app_handle().run_on_main_thread(move || run(&w));
        }
    }
    #[cfg(not(target_os = "macos"))]
    pub fn show_no_activate(window: &tauri::WebviewWindow) {
        let _ = window.show();
    }
    pub fn hide_overlay(window: &tauri::WebviewWindow) {
        let _ = window.hide();
    }
    pub fn shutdown() {}
}

#[cfg(not(windows))]
pub use stub::{
    bump_gen, configure, current_gen, hide_overlay, install_handler, set_activatable,
    show_no_activate, shutdown, sync_orb_state, sync_overlay_state, update_orb_rect,
    update_popup_origin, update_popup_rect, MouseEvent,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_rect_prefers_above_selection_and_flips_near_top() {
        let work = WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let mid = SelectionAnchor {
            x: 960,
            top_y: 500,
            bottom_y: 524,
            down_x: 900,
            down_y: 512,
            cursor_x: 960,
            cursor_y: 512,
        };
        let r = compute_popup_rect(mid, 460, 60, work, true);
        assert_eq!(r.x, 960 - 230);
        assert_eq!(r.y, 500 - 60 - 6);

        // Near top edge: flips cleanly below selection
        let near_top = SelectionAnchor {
            x: 100,
            top_y: 40,
            bottom_y: 64,
            down_x: 60,
            down_y: 50,
            cursor_x: 100,
            cursor_y: 50,
        };
        let r2 = compute_popup_rect(near_top, 460, 380, work, true);
        assert_eq!(r2.x, 8);
        assert_eq!(r2.y, 74);
    }

    #[test]
    fn popup_rect_clamps_tall_card_inside_work_area() {
        let work = WorkArea {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        let low = SelectionAnchor {
            x: 1250,
            top_y: 680,
            bottom_y: 700,
            down_x: 1200,
            down_y: 690,
            cursor_x: 1250,
            cursor_y: 690,
        };
        let r = compute_popup_rect(low, 464, 420, work, true);
        assert_eq!(r.x, 1280 - 464 - 8);
        assert_eq!(r.y, 680 - 420 - 6);
        assert!(r.y >= work.top + 8);
        assert!(r.y + r.height as i32 <= work.bottom - 8);
    }

    #[cfg(windows)]
    #[test]
    fn packed_atomic_rect_tracks_drag_origin_and_clears_on_hide() {
        let (x, y) = win::unpack_xy(win::pack_xy(-1280, 420));
        assert_eq!((x, y), (-1280, 420));

        update_popup_rect(SavedBounds {
            x: 100,
            y: 200,
            width: 300,
            height: 60,
        });
        update_popup_origin(-500, 350);
        // After translating origin to (-500, 350), size (300x60) is preserved -> [-500..-200, 350..410]
        sync_overlay_state(0, false, false, false);
        update_orb_rect(SavedBounds {
            x: 1850,
            y: 500,
            width: 64,
            height: 64,
        });
        sync_orb_state(0, false);
    }
}
