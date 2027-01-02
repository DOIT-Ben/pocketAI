//! Safe foreground text selection capture (UI Automation first, guarded Ctrl+C fallback)
//! and clipboard helpers. Never sends Ctrl+C to password fields or terminal windows.

use serde::Serialize;
#[cfg(any(windows, target_os = "macos"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(windows, target_os = "macos"))]
use std::time::Duration;

pub const MAX_SELECTION_CHARS: usize = 20_000;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct RunningAppEntry {
    pub process_name: String,
    pub display_name: String,
}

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

#[cfg(any(windows, target_os = "macos"))]
struct BusyGuard(&'static AtomicBool);
#[cfg(any(windows, target_os = "macos"))]
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn matches_excluded_app(basename: &str, excluded_apps: &[String]) -> bool {
    fn stem(name: &str) -> &str {
        if let Some((stem, ext)) = name.rsplit_once('.')
            && ext.eq_ignore_ascii_case("exe")
        {
            return stem;
        }
        name
    }
    let basename = basename.trim();
    if basename.is_empty() {
        return false;
    }
    let target = stem(basename);
    excluded_apps.iter().any(|entry| {
        let entry = entry.trim();
        !entry.is_empty() && stem(entry).eq_ignore_ascii_case(target)
    })
}

#[inline]
fn is_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF
    )
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_meaningful_selection(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SELECTION_CHARS * 4 {
        return false;
    }
    if trimmed.len() <= MAX_SELECTION_CHARS {
        let mut chars = trimmed.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        let Some(second) = chars.next() else {
            return is_cjk_char(first);
        };
        return is_cjk_char(first)
            || first.is_alphanumeric()
            || is_cjk_char(second)
            || second.is_alphanumeric()
            || chars.any(|c| is_cjk_char(c) || c.is_alphanumeric());
    }
    // Byte length > MAX_SELECTION_CHARS: count UTF-8 scalar leading bytes (SIMD-friendly).
    let char_count = trimmed
        .as_bytes()
        .iter()
        .filter(|&&b| (b & 0xC0) != 0x80)
        .count();
    if char_count > MAX_SELECTION_CHARS {
        return false;
    }
    trimmed
        .chars()
        .any(|c| is_cjk_char(c) || (char_count >= 2 && c.is_alphanumeric()))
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
    use std::sync::{mpsc, Mutex, OnceLock};
    use windows::Win32::Foundation::{
        CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINT, WPARAM,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
        GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationTreeWalker,
        UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId,
        UIA_HeaderControlTypeId, UIA_HeaderItemControlTypeId, UIA_MenuBarControlTypeId,
        UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId, UIA_ScrollBarControlTypeId,
        UIA_SliderControlTypeId, UIA_SplitButtonControlTypeId, UIA_StatusBarControlTypeId,
        UIA_TabControlTypeId, UIA_TabItemControlTypeId, UIA_TextPatternId, UIA_ThumbControlTypeId,
        UIA_TitleBarControlTypeId, UIA_ToolBarControlTypeId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, SendMessageTimeoutW, HTCLIENT, SMTO_ABORTIFHUNG,
        WM_NCHITTEST,
    };
    use windows_core::{BOOL, PWSTR};

    const CF_UNICODETEXT: u32 = 13;
    const MAX_BACKUP_TOTAL_BYTES: usize = 24 * 1024 * 1024;
    const PROC_CACHE_CAP: usize = 16;

    struct ProcCache {
        entries: Vec<(isize, u32, String)>,
        next_evict: usize,
    }

    static PROC_NAME_CACHE: OnceLock<Mutex<ProcCache>> = OnceLock::new();
    static SELF_PID: OnceLock<u32> = OnceLock::new();

    #[inline]
    fn self_pid() -> u32 {
        *SELF_PID.get_or_init(|| unsafe { GetCurrentProcessId() })
    }

    type UiaJob = Box<dyn FnOnce(Option<(&IUIAutomation, &IUIAutomationTreeWalker)>) + Send>;
    static UIA_WORKER_TX: OnceLock<mpsc::Sender<UiaJob>> = OnceLock::new();

    /// Single persistent MTA COM thread holding a warm `IUIAutomation` + `ControlViewWalker`.
    /// Eliminates per-selection OS thread spawn + cold COM proxy instantiation (~15-45ms/drag).
    fn dispatch_uia_job(job: UiaJob) {
        let tx = UIA_WORKER_TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<UiaJob>();
            let _ = std::thread::Builder::new()
                .name("pocketai-uia".into())
                .spawn(move || unsafe {
                    let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let need_uninit = hr.is_ok();
                    let uia_pair: Option<(IUIAutomation, IUIAutomationTreeWalker)> =
                        CoCreateInstance::<_, IUIAutomation>(
                            &CUIAutomation,
                            None,
                            CLSCTX_INPROC_SERVER,
                        )
                        .ok()
                        .and_then(|u| u.ControlViewWalker().ok().map(|w| (u, w)));
                    while let Ok(task) = rx.recv() {
                        let arg = uia_pair.as_ref().map(|(u, w)| (u, w));
                        task(arg);
                    }
                    drop(uia_pair);
                    if need_uninit {
                        CoUninitialize();
                    }
                });
            tx
        });
        let _ = tx.send(job);
    }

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

    fn process_basename_for_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        let proc_h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut path_buf = [0u16; 512];
        let mut size = path_buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(
                proc_h,
                PROCESS_NAME_FORMAT(0),
                PWSTR(path_buf.as_mut_ptr()),
                &mut size,
            )
        }
        .is_ok();
        unsafe {
            let _ = CloseHandle(proc_h);
        }
        if !ok || size == 0 {
            return None;
        }
        let full = OsString::from_wide(&path_buf[..size as usize])
            .to_string_lossy()
            .to_string();
        full.rsplit(['\\', '/'])
            .next()
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    }

    pub fn process_basename(hwnd_raw: isize) -> Option<String> {
        if hwnd_raw == 0 {
            return None;
        }
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        let pid = window_pid(hwnd);
        if pid == 0 {
            return None;
        }
        let cache = PROC_NAME_CACHE.get_or_init(|| {
            Mutex::new(ProcCache {
                entries: Vec::with_capacity(PROC_CACHE_CAP),
                next_evict: 0,
            })
        });
        if let Ok(guard) = cache.lock()
            && let Some((_, _, name)) = guard.entries.iter().find(|(h, p, _)| *h == hwnd_raw && *p == pid)
        {
            return Some(name.clone());
        }
        let resolved = process_basename_for_pid(pid)?;
        if let Ok(mut guard) = cache.lock() {
            if let Some(slot) = guard.entries.iter_mut().find(|(h, _, _)| *h == hwnd_raw) {
                *slot = (hwnd_raw, pid, resolved.clone());
            } else if guard.entries.len() < PROC_CACHE_CAP {
                guard.entries.push((hwnd_raw, pid, resolved.clone()));
            } else {
                let idx = guard.next_evict % PROC_CACHE_CAP;
                guard.entries[idx] = (hwnd_raw, pid, resolved.clone());
                guard.next_evict = (idx + 1) % PROC_CACHE_CAP;
            }
        }
        Some(resolved)
    }

    pub fn list_running_apps() -> Vec<RunningAppEntry> {
        use std::collections::BTreeMap;

        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
                return BOOL(1);
            }
            let title_len = unsafe { GetWindowTextLengthW(hwnd) };
            if title_len <= 0 {
                return BOOL(1);
            }
            let pid = window_pid(hwnd);
            if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
                return BOOL(1);
            }
            let Some(proc_name) = process_basename_for_pid(pid) else {
                return BOOL(1);
            };
            if matches!(
                proc_name.as_str(),
                "pocketai.exe"
                    | "pocketai-v2.exe"
                    | "explorer.exe"
                    | "applicationframehost.exe"
                    | "textinputhost.exe"
                    | "searchhost.exe"
                    | "shellexperiencehost.exe"
                    | "startmenuexperiencehost.exe"
                    | "systemsettings.exe"
                    | "lockapp.exe"
                    | "nvidia overlay.exe"
            ) {
                return BOOL(1);
            }
            let map = unsafe { &mut *(lparam.0 as *mut BTreeMap<String, String>) };
            let fallback = proc_name.strip_suffix(".exe").unwrap_or(&proc_name).to_string();
            map.entry(proc_name).or_insert_with(|| {
                let mut buf = vec![0u16; (title_len as usize + 1).min(128)];
                let got = unsafe { GetWindowTextW(hwnd, &mut buf) };
                let title = if got > 0 {
                    let n = (got as usize).min(buf.len());
                    String::from_utf16_lossy(&buf[..n]).trim().to_string()
                } else {
                    String::new()
                };
                title
                    .rsplit(" - ")
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.chars().count() <= 32)
                    .map(String::from)
                    .unwrap_or(fallback)
            });
            BOOL(1)
        }

        let mut map: BTreeMap<String, String> = BTreeMap::new();
        let ptr = &mut map as *mut BTreeMap<String, String>;
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(ptr as isize));
        }
        map.into_iter()
            .take(40)
            .map(|(process_name, display_name)| RunningAppEntry {
                process_name,
                display_name,
            })
            .collect()
    }

    fn is_desktop_shell_window(hwnd: HWND) -> bool {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len > 0 {
            let cls = OsString::from_wide(&buf[..len as usize])
                .to_string_lossy()
                .to_string();
            if cls.eq_ignore_ascii_case("Progman")
                || cls.eq_ignore_ascii_case("WorkerW")
                || cls.eq_ignore_ascii_case("Shell_TrayWnd")
                || cls.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
            {
                return true;
            }
        }
        false
    }

    fn is_excluded_popup_window(
        hwnd: HWND,
        pid: u32,
        pre_resolved_app: Option<&str>,
        excluded_apps: &[String],
        bypass_exclusions: bool,
    ) -> bool {
        if is_desktop_shell_window(hwnd) {
            return true;
        }
        if bypass_exclusions {
            return false;
        }
        if let Some(name) = pre_resolved_app {
            return matches_excluded_app(name, excluded_apps);
        }
        process_basename_for_pid(pid)
            .is_some_and(|name| matches_excluded_app(&name, excluded_apps))
    }

    enum UiaPopupProbe {
        Selected(String),
        TryCopyFallback,
        Skip,
    }

    fn is_client_area_point(hwnd: HWND, x: i32, y: i32) -> bool {
        let lp = LPARAM((((y & 0xFFFF) << 16) | (x & 0xFFFF)) as isize);
        let mut hit = 0usize;
        let ok = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_NCHITTEST,
                WPARAM(0),
                lp,
                SMTO_ABORTIFHUNG,
                50,
                Some(&mut hit),
            )
        };
        !(ok.0 != 0 && hit != HTCLIENT as usize)
    }

    fn extract_text_from_uia_chain(
        walker: &IUIAutomationTreeWalker,
        start: windows::Win32::UI::Accessibility::IUIAutomationElement,
        max_depth: usize,
        check_chrome_ancestors: bool,
    ) -> UiaPopupProbe {
        let mut el = start;
        for depth in 0..max_depth {
            if unsafe { el.CurrentIsPassword() }
                .map(|b| b.as_bool())
                .unwrap_or(false)
            {
                return UiaPopupProbe::Skip;
            }
            if check_chrome_ancestors
                && let Ok(ct) = unsafe { el.CurrentControlType() }
            {
                let is_structural_chrome = [
                    UIA_TitleBarControlTypeId,
                    UIA_ScrollBarControlTypeId,
                    UIA_ThumbControlTypeId,
                    UIA_MenuBarControlTypeId,
                    UIA_MenuItemControlTypeId,
                    UIA_TabControlTypeId,
                    UIA_TabItemControlTypeId,
                    UIA_ToolBarControlTypeId,
                    UIA_SliderControlTypeId,
                    UIA_HeaderControlTypeId,
                    UIA_HeaderItemControlTypeId,
                    UIA_StatusBarControlTypeId,
                ]
                .contains(&ct);
                let is_leaf_control = depth <= 1
                    && [
                        UIA_ButtonControlTypeId,
                        UIA_CheckBoxControlTypeId,
                        UIA_RadioButtonControlTypeId,
                        UIA_SplitButtonControlTypeId,
                        UIA_ComboBoxControlTypeId,
                    ]
                    .contains(&ct);
                if is_structural_chrome || is_leaf_control {
                    return UiaPopupProbe::Skip;
                }
            }
            if let Ok(pat) =
                unsafe { el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }
                && let Ok(ranges) = unsafe { pat.GetSelection() }
            {
                let len = unsafe { ranges.Length() }.unwrap_or(0);
                let mut combined = String::new();
                let mut total_chars = 0;
                for i in 0..len {
                    if let Ok(r) = unsafe { ranges.GetElement(i) }
                        && let Ok(bstr) = unsafe { r.GetText((MAX_SELECTION_CHARS + 1) as i32) }
                    {
                        let part = bstr.to_string();
                        total_chars += part.chars().count();
                        combined.push_str(&part);
                        if total_chars > MAX_SELECTION_CHARS {
                            break;
                        }
                    }
                }
                if !combined.trim().is_empty() {
                    return UiaPopupProbe::Selected(combined);
                }
            }
            match unsafe { walker.GetParentElement(&el) } {
                Ok(parent) => el = parent,
                Err(_) => break,
            }
        }
        UiaPopupProbe::TryCopyFallback
    }

    fn read_uia_for_mouse_popup_with(
        uia: &IUIAutomation,
        walker: &IUIAutomationTreeWalker,
        source_hwnd: isize,
        down_x: i32,
        down_y: i32,
        cursor_x: i32,
        cursor_y: i32,
    ) -> UiaPopupProbe {
        let hwnd = HWND(source_hwnd as *mut std::ffi::c_void);
        if !is_client_area_point(hwnd, down_x, down_y)
            || !is_client_area_point(hwnd, cursor_x, cursor_y)
        {
            return UiaPopupProbe::Skip;
        }
        unsafe {
            if let Ok(down_el) = uia.ElementFromPoint(POINT {
                x: down_x,
                y: down_y,
            }) && matches!(
                extract_text_from_uia_chain(walker, down_el, 6, true),
                UiaPopupProbe::Skip
            ) {
                return UiaPopupProbe::Skip;
            }
            if let Ok(pt_el) = uia.ElementFromPoint(POINT {
                x: cursor_x,
                y: cursor_y,
            }) {
                match extract_text_from_uia_chain(walker, pt_el, 6, true) {
                    UiaPopupProbe::Selected(s) => return UiaPopupProbe::Selected(s),
                    UiaPopupProbe::Skip => return UiaPopupProbe::Skip,
                    UiaPopupProbe::TryCopyFallback => {}
                }
            }
            if let Ok(focused) = uia.GetFocusedElement() {
                match extract_text_from_uia_chain(walker, focused, 5, false) {
                    UiaPopupProbe::Selected(s) => return UiaPopupProbe::Selected(s),
                    UiaPopupProbe::Skip => return UiaPopupProbe::Skip,
                    UiaPopupProbe::TryCopyFallback => {}
                }
            }
            UiaPopupProbe::TryCopyFallback
        }
    }

    fn read_uia_with(
        uia: &IUIAutomation,
        walker: &IUIAutomationTreeWalker,
    ) -> Result<Option<SelectionOutcome>, ()> {
        unsafe {
            let mut el = match uia.GetFocusedElement() {
                Ok(e) => e,
                Err(_) => return Ok(None),
            };
            for _ in 0..5 {
                if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                    return Ok(Some(SelectionOutcome::err("密码输入框不支持取词。")));
                }
                if let Ok(pat) = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    && let Ok(ranges) = pat.GetSelection()
                {
                    let len = ranges.Length().unwrap_or(0);
                    let mut combined = String::new();
                    let mut total_chars = 0;
                    for i in 0..len {
                        if let Ok(r) = ranges.GetElement(i)
                            && let Ok(bstr) = r.GetText((MAX_SELECTION_CHARS + 1) as i32)
                        {
                            let part = bstr.to_string();
                            total_chars += part.chars().count();
                            combined.push_str(&part);
                            if total_chars > MAX_SELECTION_CHARS {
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
        let max_u16 = (unsafe { GlobalSize(hglobal) } / 2).min(MAX_SELECTION_CHARS * 4);
        if max_u16 == 0 {
            return None;
        }
        let ptr = unsafe { GlobalLock(hglobal) } as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while len < max_u16 && unsafe { *ptr.add(len) } != 0 {
            len += 1;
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
        Formats(Vec<(u32, Vec<u8>)>),
    }

    fn is_non_hglobal_gdi_format(fmt: u32) -> bool {
        matches!(
            fmt,
            2 | 3 | 9 | 14 | 0x80 | 0x81..=0x8E | 0x0200..=0x02FF | 0x0300..=0x03FF
        )
    }

    fn snapshot_safe_clipboard() -> Result<ClipboardBackup, String> {
        let _guard = open_clipboard_retry().map_err(|_| "剪贴板正忙，请稍后重试。".to_string())?;
        let mut fmt = 0u32;
        let mut count = 0usize;
        let mut total_bytes = 0usize;
        let mut saved: Vec<(u32, Vec<u8>)> = Vec::new();
        loop {
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            count += 1;
            if is_non_hglobal_gdi_format(fmt) {
                // Skip raw GDI handles (e.g. CF_BITMAP); Windows synthesizes CF_BITMAP from CF_DIB.
                continue;
            }
            let Ok(handle) = (unsafe { GetClipboardData(fmt) }) else {
                continue;
            };
            let hglobal = HGLOBAL(handle.0);
            let sz = unsafe { GlobalSize(hglobal) };
            if sz == 0 {
                continue;
            }
            if total_bytes.saturating_add(sz) > MAX_BACKUP_TOTAL_BYTES {
                return Err(
                    "当前剪贴板内容体积过大，已避免覆盖；请先手动复制后点「粘贴导入」。".into(),
                );
            }
            let ptr = unsafe { GlobalLock(hglobal) } as *const u8;
            if ptr.is_null() {
                continue;
            }
            let bytes = unsafe { std::slice::from_raw_parts(ptr, sz) }.to_vec();
            let _ = unsafe { GlobalUnlock(hglobal) };
            total_bytes += bytes.len();
            saved.push((fmt, bytes));
        }
        if count == 0 {
            return Ok(ClipboardBackup::Empty);
        }
        if saved.is_empty() {
            return Err("当前剪贴板格式无法安全备份，请先手动复制后点「粘贴导入」。".into());
        }
        Ok(ClipboardBackup::Formats(saved))
    }

    fn restore_clipboard(backup: &ClipboardBackup) {
        if let Ok(_guard) = open_clipboard_retry() {
            unsafe {
                match backup {
                    ClipboardBackup::Empty => {
                        let _ = EmptyClipboard();
                    }
                    ClipboardBackup::Formats(entries) => {
                        if EmptyClipboard().is_err() {
                            return;
                        }
                        for (fmt, bytes) in entries {
                            if bytes.is_empty() {
                                continue;
                            }
                            let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else {
                                continue;
                            };
                            let ptr = GlobalLock(hmem) as *mut u8;
                            if ptr.is_null() {
                                let _ = GlobalFree(Some(hmem));
                                continue;
                            }
                            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                            let _ = GlobalUnlock(hmem);
                            if SetClipboardData(*fmt, Some(HANDLE(hmem.0))).is_err() {
                                let _ = GlobalFree(Some(hmem));
                            }
                        }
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
        let self_pid = self_pid();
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
        dispatch_uia_job(Box::new(move |uia_pair| {
            let _auto_guard = BusyGuard(&AUTOMATION_BUSY);
            let res = match uia_pair {
                Some((uia, walker)) => read_uia_with(uia, walker),
                None => Err(()),
            };
            let _ = tx.send(res);
        }));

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

        let _clip_guard = BusyGuard(&CLIPBOARD_BUSY);
        copy_selection_guarded(source, source_pid).await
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
        for _ in 0..125 {
            tokio::time::sleep(Duration::from_millis(4)).await;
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

    /// Fast, document-friendly selection capture triggered right after a mouse drag or double-click.
    /// Layer 1: UI Automation (ElementFromPoint + FocusedElement) — zero clipboard touch (Word/Notepad/web).
    /// Layer 2: Fast guarded Ctrl+C + full multi-format clipboard restore (WeChat/Chrome PDF/WPS/Adobe/Electron).
    #[allow(clippy::too_many_arguments)]
    pub async fn capture_for_mouse_popup(
        source_hwnd: isize,
        pre_resolved_app: Option<&str>,
        down_x: i32,
        down_y: i32,
        cursor_x: i32,
        cursor_y: i32,
        excluded_apps: &[String],
        bypass_exclusions: bool,
    ) -> Option<String> {
        if source_hwnd == 0 {
            return None;
        }
        let hwnd = HWND(source_hwnd as *mut std::ffi::c_void);
        let source_pid = window_pid(hwnd);
        let my_pid = self_pid();
        if source_pid == 0
            || source_pid == my_pid
            || !same_window(source_hwnd)
            || is_terminal_window(hwnd)
            || is_excluded_popup_window(
                hwnd,
                source_pid,
                pre_resolved_app,
                excluded_apps,
                bypass_exclusions,
            )
        {
            return None;
        }

        // Wait one frame (18ms) for target app to finalize selection before probing warm UIA.
        tokio::time::sleep(Duration::from_millis(18)).await;
        if !same_window(source_hwnd) {
            return None;
        }

        let mut uia_fallback = false;
        if AUTOMATION_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let (tx, rx) = tokio::sync::oneshot::channel();
            dispatch_uia_job(Box::new(move |uia_pair| {
                let _guard = BusyGuard(&AUTOMATION_BUSY);
                let probe = match uia_pair {
                    Some((uia, walker)) => read_uia_for_mouse_popup_with(
                        uia,
                        walker,
                        source_hwnd,
                        down_x,
                        down_y,
                        cursor_x,
                        cursor_y,
                    ),
                    None => UiaPopupProbe::TryCopyFallback,
                };
                let _ = tx.send(probe);
            }));
            match tokio::time::timeout(Duration::from_millis(280), rx).await {
                Ok(Ok(UiaPopupProbe::Selected(text))) => {
                    if !same_window(source_hwnd) {
                        return None;
                    }
                    let clean = text.trim().to_string();
                    return is_meaningful_selection(&clean).then_some(clean);
                }
                Ok(Ok(UiaPopupProbe::Skip)) => return None,
                _ => {
                    uia_fallback = true;
                }
            }
        }

        if uia_fallback {
            // Give non-UIA apps (PDF/Electron/WeChat) an extra frame to finalize before Ctrl+C.
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        if !same_window(source_hwnd) {
            return None;
        }
        // Wait briefly if Ctrl/Alt/Shift is still pressed (e.g. Alt+drag or Ctrl+drag mode).
        for _ in 0..40 {
            if !modifier_down() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        if modifier_down() || !same_window(source_hwnd) {
            return None;
        }

        if CLIPBOARD_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return None;
        }
        let _clip_guard = BusyGuard(&CLIPBOARD_BUSY);
        copy_selection_for_mouse_popup(source_hwnd, my_pid).await
    }

    async fn copy_selection_for_mouse_popup(source: isize, my_pid: u32) -> Option<String> {
        let before = unsafe { GetClipboardSequenceNumber() };
        let backup = snapshot_safe_clipboard().ok()?;
        if !same_window(source)
            || modifier_down()
            || unsafe { GetClipboardSequenceNumber() } != before
        {
            return None;
        }

        let inputs = [
            key_input(VK_CONTROL, false),
            key_input(VIRTUAL_KEY(0x43), false),
            key_input(VIRTUAL_KEY(0x43), true),
            key_input(VK_CONTROL, true),
        ];
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent != inputs.len() as u32 {
            return None;
        }

        let mut copied_seq = 0u32;
        for _ in 0..80 {
            tokio::time::sleep(Duration::from_millis(4)).await;
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq == before {
                continue;
            }
            let owner_pid = unsafe { GetClipboardOwner() }.map(window_pid).unwrap_or(0);
            if owner_pid != 0 && owner_pid == my_pid {
                return None;
            }
            copied_seq = seq;
            break;
        }

        if copied_seq == 0 {
            return None;
        }

        let picked = if same_window(source) && unsafe { GetClipboardSequenceNumber() } == copied_seq
        {
            read_clipboard_text().text.map(|s| s.trim().to_string())
        } else {
            None
        };

        if unsafe { GetClipboardSequenceNumber() } == copied_seq {
            restore_clipboard(&backup);
        }

        picked.filter(|s| is_meaningful_selection(s))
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
        let _clip_guard = BusyGuard(&CLIPBOARD_BUSY);
        copy_selection_guarded().await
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

    pub fn list_running_apps() -> Vec<RunningAppEntry> {
        use objc2_app_kit::NSApplicationActivationPolicy;
        use std::collections::BTreeMap;

        let ws = NSWorkspace::sharedWorkspace();
        let apps = ws.runningApplications();
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        for app in apps.iter() {
            if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
                continue;
            }
            if app
                .bundleIdentifier()
                .is_some_and(|b| b.to_string() == "cloud.doitbenai.pocketai")
            {
                continue;
            }
            if let Some(name) = app.localizedName().map(|s| s.to_string()) {
                let clean = name.trim().to_string();
                if !clean.is_empty() {
                    map.entry(clean.to_ascii_lowercase()).or_insert(clean);
                }
            }
        }
        map.into_iter()
            .take(40)
            .map(|(process_name, display_name)| RunningAppEntry {
                process_name,
                display_name,
            })
            .collect()
    }
}

#[cfg(windows)]
pub use win::{
    capture_for_mouse_popup, capture_from_foreground, list_running_apps, process_basename,
    read_clipboard_text, write_clipboard_text,
};

#[cfg(target_os = "macos")]
pub use mac::{capture_from_foreground, list_running_apps, read_clipboard_text, write_clipboard_text};

#[cfg(not(any(windows, target_os = "macos")))]
pub fn list_running_apps() -> Vec<RunningAppEntry> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn process_basename(_hwnd_raw: isize) -> Option<String> {
    None
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
pub async fn capture_for_mouse_popup(
    _source_hwnd: isize,
    _pre_resolved_app: Option<&str>,
    _down_x: i32,
    _down_y: i32,
    _cursor_x: i32,
    _cursor_y: i32,
    _excluded_apps: &[String],
    _bypass_exclusions: bool,
) -> Option<String> {
    None
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meaningful_selection_filters_noise_and_allows_cjk_and_words() {
        assert!(!is_meaningful_selection(""));
        assert!(!is_meaningful_selection("   \n\t "));
        assert!(!is_meaningful_selection("a"));
        assert!(!is_meaningful_selection("..."));
        assert!(is_meaningful_selection("字"));
        assert!(is_meaningful_selection("AI"));
        assert!(is_meaningful_selection("Transformer attention mechanism"));
        assert!(is_meaningful_selection(&"a".repeat(MAX_SELECTION_CHARS)));
        assert!(!is_meaningful_selection(&"a".repeat(MAX_SELECTION_CHARS + 1)));
        assert!(is_meaningful_selection(&"中".repeat(MAX_SELECTION_CHARS)));
        assert!(!is_meaningful_selection(&"中".repeat(MAX_SELECTION_CHARS + 1)));
        assert!(is_meaningful_selection(&format!("{}x", ".".repeat(19_999))));
        assert!(!is_meaningful_selection(&".".repeat(20_000)));
        assert!(!is_meaningful_selection(&"中".repeat(MAX_SELECTION_CHARS * 2)));
    }

    #[test]
    fn excluded_app_matcher_handles_case_and_optional_exe_suffix() {
        let list = vec![
            "ChatGPT.exe".to_string(),
            "deepseek harness.exe".to_string(),
            "doubao".to_string(),
        ];
        assert!(matches_excluded_app("chatgpt.exe", &list));
        assert!(matches_excluded_app("ChatGPT", &list));
        assert!(matches_excluded_app("DeepSeek Harness.exe", &list));
        assert!(matches_excluded_app("Doubao.exe", &list));
        assert!(!matches_excluded_app("weixin.exe", &list));
        assert!(!matches_excluded_app("notepad.exe", &list));
    }
}
