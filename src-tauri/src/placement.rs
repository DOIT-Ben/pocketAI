//! Multi-monitor cursor-aware wake placement and persisted window geometry.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, PhysicalPosition, PhysicalSize, Position, Size, Window};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WorkArea {
    pub fn width(self) -> u32 {
        (self.right - self.left).max(1) as u32
    }

    pub fn height(self) -> u32 {
        (self.bottom - self.top).max(1) as u32
    }
}

/// Clamp `bounds` so it fits completely inside `area` while preserving size when possible.
pub fn fit_rect(bounds: SavedBounds, area: WorkArea) -> SavedBounds {
    let w = bounds.width.clamp(1, area.width());
    let h = bounds.height.clamp(1, area.height());
    let max_x = area.right - w as i32;
    let max_y = area.bottom - h as i32;
    let x = bounds.x.clamp(area.left, max_x.max(area.left));
    let y = bounds.y.clamp(area.top, max_y.max(area.top));
    SavedBounds {
        x,
        y,
        width: w,
        height: h,
    }
}

/// Center a rectangle of `(width, height)` inside `area`, shrinking only if larger than `area`.
pub fn center_rect(width: u32, height: u32, area: WorkArea) -> SavedBounds {
    let w = width.clamp(1, area.width());
    let h = height.clamp(1, area.height());
    let x = area.left + (area.width() as i32 - w as i32) / 2;
    let y = area.top + (area.height() as i32 - h as i32) / 2;
    SavedBounds {
        x,
        y,
        width: w,
        height: h,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MonitorInfo {
    pub id: isize,
    pub work: WorkArea,
}

#[cfg(windows)]
fn monitor_info(hmon: windows::Win32::Graphics::Gdi::HMONITOR) -> Option<MonitorInfo> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    if hmon.0.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool();
    if !ok {
        return None;
    }
    Some(MonitorInfo {
        id: hmon.0 as isize,
        work: WorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        },
    })
}

#[cfg(windows)]
pub fn cursor_monitor(_app: &AppHandle) -> Option<MonitorInfo> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return None;
    }
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    monitor_info(hmon)
}

#[cfg(windows)]
pub fn window_monitor(window: &Window) -> Option<MonitorInfo> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    let raw = window.hwnd().ok()?;
    let hmon = unsafe { MonitorFromWindow(HWND(raw.0), MONITOR_DEFAULTTONEAREST) };
    monitor_info(hmon)
}

#[cfg(windows)]
pub fn rect_monitor(_window: &Window, bounds: SavedBounds) -> Option<MonitorInfo> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONEAREST};
    let rect = RECT {
        left: bounds.x,
        top: bounds.y,
        right: bounds.x.saturating_add(bounds.width as i32),
        bottom: bounds.y.saturating_add(bounds.height as i32),
    };
    let hmon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    monitor_info(hmon)
}

#[cfg(not(windows))]
fn monitor_from_tauri(monitor: tauri::Monitor) -> MonitorInfo {
    let area = monitor.work_area();
    let left = area.position.x;
    let top = area.position.y;
    let right = left.saturating_add(area.size.width as i32);
    let bottom = top.saturating_add(area.size.height as i32);
    // Stable deterministic display identifier derived from monitor work-area geometry.
    let id = ((left as i64).wrapping_mul(73856093)
        ^ (top as i64).wrapping_mul(19349663)
        ^ (area.size.width as i64).wrapping_mul(83492791)
        ^ (area.size.height as i64).wrapping_mul(2971215073)) as isize;
    MonitorInfo {
        id,
        work: WorkArea {
            left,
            top,
            right,
            bottom,
        },
    }
}

#[cfg(not(windows))]
pub fn cursor_monitor(app: &AppHandle) -> Option<MonitorInfo> {
    let pos = app.cursor_position().ok()?;
    app.monitor_from_point(pos.x, pos.y)
        .ok()
        .flatten()
        .map(monitor_from_tauri)
}

#[cfg(not(windows))]
pub fn window_monitor(window: &Window) -> Option<MonitorInfo> {
    window
        .current_monitor()
        .ok()
        .flatten()
        .map(monitor_from_tauri)
}

#[cfg(not(windows))]
pub fn rect_monitor(window: &Window, bounds: SavedBounds) -> Option<MonitorInfo> {
    let cx = bounds.x as f64 + bounds.width as f64 / 2.0;
    let cy = bounds.y as f64 + bounds.height as f64 / 2.0;
    window
        .monitor_from_point(cx, cy)
        .ok()
        .flatten()
        .map(monitor_from_tauri)
}

/// True if `raw_hwnd` OR any of its child WebView2 HWNDs owns the OS foreground focus.
#[cfg(windows)]
pub fn is_hwnd_foreground(raw_hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, IsChild, GA_ROOT,
    };
    let target = HWND(raw_hwnd as *mut std::ffi::c_void);
    if target.0.is_null() {
        return false;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        fg == target || IsChild(target, fg).as_bool() || GetAncestor(fg, GA_ROOT) == target
    }
}

/// True if `window` OR any of its child WebView2 HWNDs owns the OS foreground focus.
/// Needed because `Window::is_focused()` on Windows multi-webview can report false
/// when keyboard focus sits inside a child WebView2 HWND.
#[cfg(windows)]
pub fn is_window_foreground(window: &Window) -> bool {
    let Ok(raw) = window.hwnd() else {
        return window.is_focused().unwrap_or(false);
    };
    is_hwnd_foreground(raw.0 as isize)
}

#[cfg(target_os = "macos")]
pub fn is_window_foreground(window: &Window) -> bool {
    if let Ok(raw) = window.ns_window() {
        let ns_win: &objc2_app_kit::NSWindow = unsafe { &*raw.cast() };
        return ns_win.isKeyWindow();
    }
    window.is_focused().unwrap_or(false)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn is_window_foreground(window: &Window) -> bool {
    window.is_focused().unwrap_or(false)
}

/// Reliably bring `window` to the foreground over any active Windows 11 app,
/// bypassing the background-thread foreground lock after global hotkey wake.
#[cfg(windows)]
pub fn force_foreground(window: &Window) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, VK_MENU,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };
    let Ok(raw) = window.hwnd() else {
        let _ = window.set_focus();
        return;
    };
    let target = HWND(raw.0);
    unsafe {
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        } else {
            let _ = ShowWindow(target, SW_SHOW);
        }
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let my_tid = GetCurrentThreadId();
        let attached =
            fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(fg_tid, my_tid, true).as_bool();
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
        if attached {
            let _ = AttachThreadInput(fg_tid, my_tid, false);
        }
        // Fallback for MSIX / AppContainer foreground windows (e.g. Store/Codex apps)
        // where AttachThreadInput is denied and ForegroundLockTimeout blocks SetForegroundWindow.
        if !is_hwnd_foreground(target.0 as isize) {
            let alt_down = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_MENU,
                        wScan: 0,
                        dwFlags: KEYEVENTF_EXTENDEDKEY,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let alt_up = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_MENU,
                        wScan: 0,
                        dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let _ = SendInput(&[alt_down], std::mem::size_of::<INPUT>() as i32);
            let _ = BringWindowToTop(target);
            let _ = SetForegroundWindow(target);
            let _ = SendInput(&[alt_up], std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(target_os = "macos")]
pub fn force_foreground(window: &Window) {
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn force_foreground(window: &Window) {
    let _ = window.set_focus();
}

/// Normalize window opacity percent to one of the supported presets (100, 85, 70).
pub fn normalize_opacity(percent: u8) -> u8 {
    match percent {
        70 => 70,
        85 => 85,
        _ => 100,
    }
}

/// Park/unpark a window without hiding it: a layered window at alpha 0 keeps loading and rendering (a hidden WebView2
/// window does not) while showing nothing. Used to pre-build the settings window off-screen.
#[cfg(windows)]
pub fn set_window_invisible(window: &tauri::WebviewWindow, invisible: bool) {
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    let Ok(raw) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(raw.0);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED.0 as isize;
        // Click-through while parked so the invisible window never swallows mouse input.
        let through = WS_EX_TRANSPARENT.0 as isize;
        if invisible {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | layered | through);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        } else if (ex & (layered | through)) != 0 {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(layered | through));
        }
    }
}

#[cfg(not(windows))]
pub fn set_window_invisible(_window: &tauri::WebviewWindow, _invisible: bool) {}

/// Apply window opacity via Win32 WS_EX_LAYERED + SetLayeredWindowAttributes.
/// Removes WS_EX_LAYERED at 100% so there is zero composition overhead when opaque.
#[cfg(windows)]
pub fn apply_opacity(window: &Window, percent: u8) {
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };
    let Ok(raw) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(raw.0);
    let norm = normalize_opacity(percent);
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED.0 as isize;
        if norm >= 100 {
            if (ex & layered) != 0 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !layered);
            }
        } else {
            if (ex & layered) == 0 {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | layered);
            }
            let alpha = ((norm as u16 * 255 + 50) / 100).clamp(120, 255) as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        }
    }
}

#[cfg(target_os = "macos")]
pub fn apply_opacity(window: &Window, percent: u8) {
    use tauri::Manager;
    let norm = normalize_opacity(percent);
    let alpha = (norm as f64 / 100.0).clamp(0.5, 1.0);
    if objc2::MainThreadMarker::new().is_some() {
        if let Ok(raw) = window.ns_window() {
            let ns_win: &objc2_app_kit::NSWindow = unsafe { &*raw.cast() };
            ns_win.setAlphaValue(alpha);
        }
    } else {
        let w = window.clone();
        let _ = window.app_handle().run_on_main_thread(move || {
            if let Ok(raw) = w.ns_window() {
                let ns_win: &objc2_app_kit::NSWindow = unsafe { &*raw.cast() };
                ns_win.setAlphaValue(alpha);
            }
        });
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn apply_opacity(_window: &Window, _percent: u8) {}

/// Apply native macOS chrome polish on Overlay-style titled windows:
/// - Keep NSWindowStyleMask::Titled so macOS renders native continuous squircle rounded corners,
///   hairline border, drop shadow, and edge resize cursors.
/// - Hide the 3 native traffic light buttons (so they never collide with our custom top bar)
///   and hide the macOS 11+ titlebar separator hairline.
#[cfg(target_os = "macos")]
fn configure_macos_ns_window(raw_ns_window: *mut std::ffi::c_void) {
    use objc2_app_kit::{NSTitlebarSeparatorStyle, NSWindow, NSWindowButton};
    if raw_ns_window.is_null() {
        return;
    }
    let ns_win: &NSWindow = unsafe { &*raw_ns_window.cast() };
    for btn in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(view) = ns_win.standardWindowButton(btn) {
            view.setHidden(true);
        }
    }
    ns_win.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
}

#[cfg(target_os = "macos")]
pub fn configure_macos_window(window: &Window) {
    use tauri::Manager;
    if objc2::MainThreadMarker::new().is_some() {
        if let Ok(raw) = window.ns_window() {
            configure_macos_ns_window(raw);
        }
    } else {
        let w = window.clone();
        let _ = window.app_handle().run_on_main_thread(move || {
            if let Ok(raw) = w.ns_window() {
                configure_macos_ns_window(raw);
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
pub fn configure_macos_window(_window: &Window) {}

#[cfg(target_os = "macos")]
pub fn configure_macos_webview_window(window: &tauri::WebviewWindow) {
    use tauri::Manager;
    if objc2::MainThreadMarker::new().is_some() {
        if let Ok(raw) = window.ns_window() {
            configure_macos_ns_window(raw);
        }
    } else {
        let w = window.clone();
        let _ = window.app_handle().run_on_main_thread(move || {
            if let Ok(raw) = w.ns_window() {
                configure_macos_ns_window(raw);
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
pub fn configure_macos_webview_window(_window: &tauri::WebviewWindow) {}

#[cfg(target_os = "macos")]
fn start_ns_window_drag(raw: *mut std::ffi::c_void) -> bool {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow,
    };
    use objc2_foundation::NSPoint;

    if raw.is_null() {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let ns_win: &NSWindow = unsafe { &*raw.cast() };
    let app = NSApplication::sharedApplication(mtm);
    let current = app.currentEvent();
    if let Some(ref ev) = current
        && ev.r#type() == NSEventType::LeftMouseDown
    {
        ns_win.performWindowDragWithEvent(ev);
        return true;
    }
    if (NSEvent::pressedMouseButtons() & 1) != 0 {
        let screen_pt = NSEvent::mouseLocation();
        let frame = ns_win.frame();
        let local_pt = NSPoint::new(screen_pt.x - frame.origin.x, screen_pt.y - frame.origin.y);
        let mods = current
            .as_ref()
            .map(|e| e.modifierFlags())
            .unwrap_or_else(NSEventModifierFlags::empty);
        let ts = current.as_ref().map(|e| e.timestamp()).unwrap_or(0.0);
        if let Some(synth) = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::LeftMouseDown,
            local_pt,
            mods,
            ts,
            ns_win.windowNumber(),
            None,
            0,
            1,
            1.0,
        ) {
            ns_win.performWindowDragWithEvent(&synth);
            return true;
        }
    }
    false
}

/// Start native window drag reliably even on the very first cold WKWebView click-and-drag.
/// On macOS, async WKWebView IPC can arrive after `NSApp.currentEvent()` becomes `None` or
/// transitions to `LeftMouseDragged`; when the left mouse button is still physically held down,
/// synthesize a valid `LeftMouseDown` event so `performWindowDragWithEvent:` never silently no-ops.
#[cfg(target_os = "macos")]
pub fn start_window_drag(window: &Window) {
    if let Ok(raw) = window.ns_window()
        && start_ns_window_drag(raw)
    {
        return;
    }
    let _ = window.start_dragging();
}

#[cfg(not(target_os = "macos"))]
pub fn start_window_drag(window: &Window) {
    let _ = window.start_dragging();
}

#[cfg(target_os = "macos")]
pub fn start_webview_window_drag(window: &tauri::WebviewWindow) {
    if let Ok(raw) = window.ns_window()
        && start_ns_window_drag(raw)
    {
        return;
    }
    let _ = window.start_dragging();
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
pub fn start_webview_window_drag(window: &tauri::WebviewWindow) {
    let _ = window.start_dragging();
}

pub fn capture_bounds(window: &Window) -> Option<SavedBounds> {
    if window.is_minimized().unwrap_or(false) || window.is_maximized().unwrap_or(false) {
        return None;
    }
    let pos = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    if size.width < 200 || size.height < 200 {
        return None;
    }
    Some(SavedBounds {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    })
}

pub fn apply_bounds(window: &Window, bounds: SavedBounds) {
    let _ = window.set_size(Size::Physical(PhysicalSize::new(bounds.width, bounds.height)));
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(bounds.x, bounds.y)));
}

/// Update both position and size of an overlay `WebviewWindow` in a single atomic
/// Win32 `SetWindowPos` call so expanding upward or leftward never jumps for a frame.
#[cfg(windows)]
pub fn apply_webview_bounds_atomic(window: &tauri::WebviewWindow, bounds: SavedBounds) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
    };
    if let Ok(raw) = window.hwnd() {
        unsafe {
            let _ = SetWindowPos(
                HWND(raw.0),
                None,
                bounds.x,
                bounds.y,
                bounds.width as i32,
                bounds.height as i32,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        return;
    }
    let _ = window.set_size(Size::Physical(PhysicalSize::new(bounds.width, bounds.height)));
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(bounds.x, bounds.y)));
}

#[cfg(not(windows))]
pub fn apply_webview_bounds_atomic(window: &tauri::WebviewWindow, bounds: SavedBounds) {
    let _ = window.set_size(Size::Physical(PhysicalSize::new(bounds.width, bounds.height)));
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(bounds.x, bounds.y)));
}

/// Returns true if the cursor currently sits on a different display from `window`.
pub fn cursor_differs_from_window(app: &AppHandle, window: &Window) -> Option<MonitorInfo> {
    let cur = cursor_monitor(app)?;
    let win = window_monitor(window)?;
    if cur.id != win.id {
        Some(cur)
    } else {
        None
    }
}

/// Position `window` before showing:
/// - If cursor is on another display, center on the cursor's work area.
/// - Otherwise ensure the window stays fitted inside its display's work area.
pub fn position_for_wake(app: &AppHandle, window: &Window, target_override: Option<MonitorInfo>) {
    let target = target_override.or_else(|| cursor_monitor(app));
    let current = window_monitor(window);
    let size = window
        .inner_size()
        .unwrap_or(PhysicalSize::new(440, 720));

    match (target, current) {
        (Some(cur), Some(win)) if cur.id != win.id => {
            let next = center_rect(size.width, size.height, cur.work);
            apply_bounds(window, next);
        }
        (Some(cur), None) => {
            let next = center_rect(size.width, size.height, cur.work);
            apply_bounds(window, next);
        }
        (_, Some(win)) => {
            if let Ok(pos) = window.outer_position() {
                let current_rect = SavedBounds {
                    x: pos.x,
                    y: pos.y,
                    width: size.width,
                    height: size.height,
                };
                let fitted = fit_rect(current_rect, win.work);
                if fitted != current_rect {
                    apply_bounds(window, fitted);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_rect_clamps_offscreen_window_and_oversize() {
        let area = WorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let offscreen = SavedBounds {
            x: 2500,
            y: -200,
            width: 500,
            height: 700,
        };
        assert_eq!(
            fit_rect(offscreen, area),
            SavedBounds {
                x: 1420,
                y: 0,
                width: 500,
                height: 700,
            }
        );

        let huge = SavedBounds {
            x: 10,
            y: 10,
            width: 3000,
            height: 2000,
        };
        assert_eq!(
            fit_rect(huge, area),
            SavedBounds {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            }
        );
    }

    #[test]
    fn center_rect_handles_secondary_monitor_with_negative_origin() {
        let left_screen = WorkArea {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let centered = center_rect(500, 700, left_screen);
        assert_eq!(centered.x, -1920 + (1920 - 500) / 2);
        assert_eq!(centered.y, (1040 - 700) / 2);
        assert_eq!(centered.width, 500);
        assert_eq!(centered.height, 700);
    }
}
