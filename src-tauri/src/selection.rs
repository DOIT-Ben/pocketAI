//! Safe foreground text selection capture (UI Automation first, guarded Ctrl+C fallback)
//! and clipboard helpers. Never sends Ctrl+C to password fields or terminal windows.

#[cfg(any(windows, target_os = "macos"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(windows, target_os = "macos"))]
use std::time::Duration;

pub const MAX_SELECTION_CHARS: usize = 20_000;

#[cfg(windows)]
static AUTOMATION_BUSY: AtomicBool = AtomicBool::new(false);
#[cfg(any(windows, target_os = "macos"))]
static CLIPBOARD_BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug)]
pub struct SelectionOutcome {
    pub text: Option<String>,
    pub error: Option<String>,
    pub method: &'static str,
}

impl SelectionOutcome {
    pub fn ok(text: String, method: &'static str) -> Self {
        Self {
            text: Some(text),
            error: None,
            method,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            text: None,
            error: Some(msg.into()),
            method: "",
        }
    }
}

fn validate_text(raw: String, method: &'static str) -> SelectionOutcome {
    if raw.trim().is_empty() {
        return SelectionOutcome::err("没有取到文字。请先选中文字，再按取词快捷键。");
    }
    if raw.chars().count() > MAX_SELECTION_CHARS {
        return SelectionOutcome::err(format!(
            "这段文字太长，请选择不超过 {MAX_SELECTION_CHARS} 字的内容。"
        ));
    }
    SelectionOutcome::ok(raw, method)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
    };

    const CF_TEXT: u32 = 1;
    const CF_OEMTEXT: u32 = 7;
    const CF_UNICODETEXT: u32 = 13;
    const CF_LOCALE: u32 = 16;

    fn same_window(source: isize) -> bool {
        if source == 0 {
            return false;
        }
        unsafe { GetForegroundWindow().0 as isize == source }
    }

    fn modifier_down() -> bool {
        unsafe {
            (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0
        }
    }

    fn window_pid(hwnd: HWND) -> u32 {
        let mut pid = 0u32;
        if !hwnd.0.is_null() {
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
        }
        pid
    }

    fn is_terminal_window(hwnd: HWND) -> bool {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len <= 0 {
            return false;
        }
        let cls = OsString::from_wide(&buf[..len as usize])
            .to_string_lossy()
            .to_string();
        cls.eq_ignore_ascii_case("ConsoleWindowClass")
            || cls.eq_ignore_ascii_case("CASCADIA_HOSTING_WINDOW_CLASS")
            || cls.eq_ignore_ascii_case("VirtualConsoleClass")
            || cls.eq_ignore_ascii_case("mintty")
            || cls.eq_ignore_ascii_case("PuTTY")
    }

    fn read_uia_sync() -> Result<Option<SelectionOutcome>, ()> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let need_uninit = hr.is_ok();
            let result = (|| -> Result<Option<SelectionOutcome>, ()> {
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|_| ())?;
                let mut el = match uia.GetFocusedElement() {
                    Ok(e) => e,
                    Err(_) => return Ok(None),
                };
                let walker = uia.ControlViewWalker().map_err(|_| ())?;
                for _ in 0..5 {
                    if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                        return Ok(Some(SelectionOutcome::err("密码输入框不支持取词。")));
                    }
                    if let Ok(pat) = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                        && let Ok(ranges) = pat.GetSelection()
                    {
                        let len = ranges.Length().unwrap_or(0);
                        let mut combined = String::new();
                        for i in 0..len {
                            if let Ok(r) = ranges.GetElement(i)
                                && let Ok(bstr) = r.GetText((MAX_SELECTION_CHARS + 1) as i32)
                            {
                                combined.push_str(&bstr.to_string());
                                if combined.chars().count() > MAX_SELECTION_CHARS {
                                    break;
                                }
                            }
                        }
                        return Ok(Some(validate_text(combined, "UI Automation")));
                    }
                    match walker.GetParentElement(&el) {
                        Ok(parent) => el = parent,
                        Err(_) => break,
                    }
                }
                Ok(None)
            })();
            if need_uninit {
                CoUninitialize();
            }
            result
        }
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    fn open_clipboard_retry() -> Result<ClipboardGuard, ()> {
        for attempt in 0..4 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(ClipboardGuard);
            }
            if attempt < 3 {
                std::thread::sleep(Duration::from_millis(20 * (attempt + 1)));
            }
        }
        Err(())
    }

    unsafe fn read_unicode_unlocked() -> Option<String> {
        let handle = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = unsafe { GlobalLock(hglobal) } as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while unsafe { *ptr.add(len) } != 0 {
            len += 1;
            if len > MAX_SELECTION_CHARS * 4 {
                break;
            }
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
        let text = String::from_utf16_lossy(slice);
        let _ = unsafe { GlobalUnlock(hglobal) };
        Some(text)
    }

    unsafe fn write_unicode_unlocked(text: &str) -> Result<(), String> {
        unsafe { EmptyClipboard() }.map_err(|_| "无法清空剪贴板。".to_string())?;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * std::mem::size_of::<u16>();
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
            .map_err(|_| "分配剪贴板内存失败。".to_string())?;
        let ptr = unsafe { GlobalLock(hmem) } as *mut u16;
        if ptr.is_null() {
            let _ = unsafe { GlobalFree(Some(hmem)) };
            return Err("锁定剪贴板内存失败。".into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
        }
        if unsafe { SetClipboardData(CF_UNICODETEXT, Some(windows::Win32::Foundation::HANDLE(hmem.0))) }
            .is_err()
        {
            let _ = unsafe { GlobalFree(Some(hmem)) };
            return Err("写入剪贴板失败。".into());
        }
        Ok(())
    }

    enum ClipboardBackup {
        Empty,
        Text(String),
    }

    fn snapshot_safe_clipboard() -> Result<ClipboardBackup, String> {
        let _guard = open_clipboard_retry().map_err(|_| "剪贴板正忙，请稍后重试。".to_string())?;
        let mut fmt = 0u32;
        let mut has_unicode = false;
        let mut count = 0usize;
        loop {
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            count += 1;
            if fmt == CF_UNICODETEXT {
                has_unicode = true;
            } else if !matches!(fmt, CF_TEXT | CF_OEMTEXT | CF_LOCALE) {
                return Err(
                    "当前剪贴板含有图片或富格式内容，已避免覆盖；请先手动复制后点「粘贴导入」。".into(),
                );
            }
        }
        if count == 0 {
            return Ok(ClipboardBackup::Empty);
        }
        if has_unicode {
            let text = unsafe { read_unicode_unlocked() }
                .ok_or_else(|| "当前剪贴板内容无法安全读取。".to_string())?;
            return Ok(ClipboardBackup::Text(text));
        }
        Err("当前剪贴板格式无法安全备份，请先手动复制后点「粘贴导入」。".into())
    }

    fn restore_clipboard(backup: &ClipboardBackup) {
        if let Ok(_guard) = open_clipboard_retry() {
            unsafe {
                match backup {
                    ClipboardBackup::Empty => {
                        let _ = EmptyClipboard();
                    }
                    ClipboardBackup::Text(t) => {
                        let _ = write_unicode_unlocked(t);
                    }
                }
            }
        }
    }

    fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    pub fn read_clipboard_text() -> SelectionOutcome {
        let Ok(_guard) = open_clipboard_retry() else {
            return SelectionOutcome::err("剪贴板正忙，请稍后重试。");
        };
        match unsafe { read_unicode_unlocked() } {
            Some(text) => validate_text(text, "剪贴板导入"),
            None => SelectionOutcome::err("剪贴板里没有文字，请先复制后再导入。"),
        }
    }

    pub fn write_clipboard_text(text: &str) -> Result<(), String> {
        let _guard = open_clipboard_retry().map_err(|_| "剪贴板正忙，请重试。".to_string())?;
        unsafe { write_unicode_unlocked(text) }
    }

    pub async fn capture_from_foreground() -> SelectionOutcome {
        let (source, source_pid, is_terminal) = {
            let source_hwnd = unsafe { GetForegroundWindow() };
            (
                source_hwnd.0 as isize,
                window_pid(source_hwnd),
                is_terminal_window(source_hwnd),
            )
        };
        let self_pid = unsafe { GetCurrentProcessId() };
        if source == 0 || source_pid == 0 || source_pid == self_pid {
            return SelectionOutcome::err("请在其他窗口选中文字后，按取词快捷键。");
        }

        for _ in 0..40 {
            if !modifier_down() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        if modifier_down() || !same_window(source) {
            return SelectionOutcome::err("取词已取消，请松开快捷键后重试。");
        }

        if AUTOMATION_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return SelectionOutcome::err("上一次取词还在等待应用响应，请稍后重试。");
        }

        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let res = read_uia_sync();
            AUTOMATION_BUSY.store(false, Ordering::SeqCst);
            let _ = tx.send(res);
        });

        match tokio::time::timeout(Duration::from_millis(900), rx).await {
            Ok(Ok(Ok(Some(outcome)))) => {
                if !same_window(source) {
                    return SelectionOutcome::err("当前窗口已切换，取词已取消。");
                }
                return outcome;
            }
            Ok(Ok(Ok(None))) => {
                // Control does not expose UIA TextPattern: fall through to guarded Ctrl+C.
            }
            Ok(Ok(Err(()))) => {
                return SelectionOutcome::err("无法确认输入框是否可安全取词，请手动复制后点「粘贴导入」。");
            }
            _ => {
                return SelectionOutcome::err("此应用取词响应较慢，请先复制后点「粘贴导入」。");
            }
        }

        if !same_window(source) {
            return SelectionOutcome::err("当前窗口已切换，取词已取消。");
        }
        if is_terminal {
            return SelectionOutcome::err("终端窗口不自动发送 Ctrl+C，请手动复制后点「粘贴导入」。");
        }

        if CLIPBOARD_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return SelectionOutcome::err("上一次剪贴板取词尚未结束，请稍后重试。");
        }

        let result = copy_selection_guarded(source, source_pid).await;
        CLIPBOARD_BUSY.store(false, Ordering::SeqCst);
        result
    }

    async fn copy_selection_guarded(source: isize, source_pid: u32) -> SelectionOutcome {
        let before = unsafe { GetClipboardSequenceNumber() };
        let backup = match snapshot_safe_clipboard() {
            Ok(b) => b,
            Err(e) => return SelectionOutcome::err(e),
        };
        if !same_window(source) || modifier_down() || unsafe { GetClipboardSequenceNumber() } != before {
            return SelectionOutcome::err("取词环境已变化，请重试。");
        }

        let inputs = [
            key_input(VK_CONTROL, false),
            key_input(VIRTUAL_KEY(0x43), false), // C
            key_input(VIRTUAL_KEY(0x43), true),
            key_input(VK_CONTROL, true),
        ];
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent != inputs.len() as u32 {
            return SelectionOutcome::err("此窗口不支持快捷取词，请手动复制后点「粘贴导入」。");
        }

        let mut copied_seq = 0u32;
        for _ in 0..25 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq == before {
                continue;
            }
            let owner_pid = unsafe { GetClipboardOwner() }.map(window_pid).unwrap_or(0);
            if owner_pid != 0 && owner_pid != source_pid {
                return SelectionOutcome::err("剪贴板已被其他应用更新，取词已取消。");
            }
            copied_seq = seq;
            break;
        }

        if copied_seq == 0 {
            return SelectionOutcome::err("没有检测到选中文字，请先选中或手动复制后点「粘贴导入」。");
        }

        let outcome = if !same_window(source) || unsafe { GetClipboardSequenceNumber() } != copied_seq {
            SelectionOutcome::err("取词环境已变化，请重试。")
        } else {
            let text_res = read_clipboard_text();
            if text_res.text.is_some() {
                SelectionOutcome {
                    method: "Ctrl+C",
                    ..text_res
                }
            } else {
                text_res
            }
        };

        if unsafe { GetClipboardSequenceNumber() } == copied_seq {
            restore_clipboard(&backup);
        }
        outcome
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::c_void;
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSWorkspace};
    use objc2_foundation::NSString;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(
            source: *const c_void,
            virtual_key: u16,
            key_down: bool,
        ) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
        fn CFRelease(cf: *const c_void);
    }

    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
    const K_VK_ANSI_C: u16 = 0x08;

    fn read_clipboard_raw() -> Option<String> {
        let pb = NSPasteboard::generalPasteboard();
        let pb_type = unsafe { NSPasteboardTypeString };
        pb.stringForType(pb_type).map(|s| s.to_string())
    }

    pub fn write_clipboard_text(text: &str) -> Result<(), String> {
        let pb = NSPasteboard::generalPasteboard();
        let pb_type = unsafe { NSPasteboardTypeString };
        pb.clearContents();
        let ns = NSString::from_str(text);
        if pb.setString_forType(&ns, pb_type) {
            Ok(())
        } else {
            Err("剪贴板写入失败，请手动复制。".into())
        }
    }

    pub fn read_clipboard_text() -> SelectionOutcome {
        match read_clipboard_raw() {
            Some(s) => validate_text(s, "剪贴板"),
            None => SelectionOutcome::err("剪贴板里没有可用文字，请先复制后再点「粘贴导入」。"),
        }
    }

    fn frontmost_bundle_id() -> Option<String> {
        let ws = NSWorkspace::sharedWorkspace();
        let app = ws.frontmostApplication()?;
        app.bundleIdentifier().map(|s| s.to_string())
    }

    fn is_terminal_bundle(bundle_id: &str) -> bool {
        matches!(
            bundle_id,
            "com.apple.Terminal"
                | "com.googlecode.iterm2"
                | "org.alacritty"
                | "com.github.wez.wezterm"
                | "net.kovidgoyal.kitty"
                | "com.mitchellh.ghostty"
                | "dev.warp.Warp-Stable"
        )
    }

    fn post_cmd_c() -> bool {
        unsafe {
            let down = CGEventCreateKeyboardEvent(std::ptr::null(), K_VK_ANSI_C, true);
            let up = CGEventCreateKeyboardEvent(std::ptr::null(), K_VK_ANSI_C, false);
            if down.is_null() || up.is_null() {
                if !down.is_null() {
                    CFRelease(down);
                }
                if !up.is_null() {
                    CFRelease(up);
                }
                return false;
            }
            CGEventSetFlags(down, K_CG_EVENT_FLAG_MASK_COMMAND);
            CGEventSetFlags(up, K_CG_EVENT_FLAG_MASK_COMMAND);
            CGEventPost(K_CG_HID_EVENT_TAP, down);
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(down);
            CFRelease(up);
            true
        }
    }

    pub async fn capture_from_foreground() -> SelectionOutcome {
        if !unsafe { AXIsProcessTrusted() } {
            return SelectionOutcome::err(
                "请在「系统设置 → 隐私与安全性 → 辅助功能」中允许 pocketAI，或在复制后点击「粘贴导入」。",
            );
        }
        if let Some(bid) = frontmost_bundle_id() {
            if bid == "cloud.doitbenai.pocketai" {
                return SelectionOutcome::err("请先在其他应用中选中文字，再按取词快捷键。");
            }
            if is_terminal_bundle(&bid) {
                return SelectionOutcome::err(
                    "终端窗口不自动发送复制快捷键，请手动复制后点击「粘贴导入」。",
                );
            }
        }
        if CLIPBOARD_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return SelectionOutcome::err("上一次剪贴板取词尚未结束，请稍后重试。");
        }
        let outcome = copy_selection_guarded().await;
        CLIPBOARD_BUSY.store(false, Ordering::SeqCst);
        outcome
    }

    fn pasteboard_change_count() -> isize {
        NSPasteboard::generalPasteboard().changeCount()
    }

    async fn copy_selection_guarded() -> SelectionOutcome {
        let before = pasteboard_change_count();
        let backup = read_clipboard_raw();

        if !post_cmd_c() {
            return SelectionOutcome::err("此窗口不支持快捷取词，请手动复制后点「粘贴导入」。");
        }

        let mut copied_seq = before;
        for _ in 0..25 {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let seq = pasteboard_change_count();
            if seq != before {
                copied_seq = seq;
                break;
            }
        }

        if copied_seq == before {
            return SelectionOutcome::err("没有检测到选中文字，请先选中或手动复制后点「粘贴导入」。");
        }

        let outcome = match read_clipboard_raw() {
            Some(text) => validate_text(text, "Cmd+C"),
            None => SelectionOutcome::err("没有取到文字，请手动复制后点「粘贴导入」。"),
        };

        if pasteboard_change_count() == copied_seq
            && let Some(prev) = backup
        {
            let _ = write_clipboard_text(&prev);
        }
        outcome
    }
}

#[cfg(windows)]
pub use win::{capture_from_foreground, read_clipboard_text, write_clipboard_text};

#[cfg(target_os = "macos")]
pub use mac::{capture_from_foreground, read_clipboard_text, write_clipboard_text};

#[cfg(not(any(windows, target_os = "macos")))]
pub async fn capture_from_foreground() -> SelectionOutcome {
    SelectionOutcome::err("当前平台暂不支持全局取词。")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn read_clipboard_text() -> SelectionOutcome {
    SelectionOutcome::err("当前平台暂不支持剪贴板导入。")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn write_clipboard_text(_text: &str) -> Result<(), String> {
    Err("当前平台暂不支持剪贴板写入。".into())
}
