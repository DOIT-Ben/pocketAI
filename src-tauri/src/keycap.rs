//! Hotkey recorder that runs below the IME with ZERO per-recording OS thread spawns:
//! - Layer 1: Persistent low-level keyboard hook (`WH_KEYBOARD_LL`) on a dedicated lightweight
//!   message-pump thread (captures all combos including `Esc`, `F1..F24`, symbols).
//! - Layer 2: Temporary kernel-level `RegisterHotKey` bindings on that same message-pump thread
//!   for IME-intercepted Space combos (`Ctrl+Space`, `Alt+Space`, `Shift+Space`, `Ctrl+Shift+Space`,
//!   `Ctrl+Alt+Space`, `Alt+Shift+Space`) while a recording session is active — guarantees
//!   `Ctrl+Space` is intercepted in kernel BEFORE Sogou IME / ChsIME / any hook chain.
//! - Timers: 15s auto-cancel and 350ms key-release swallow both use native Win32 `SetTimer`/`KillTimer`
//!   directly inside the persistent hook thread's `WM_TIMER` loop (zero spawned sleep threads).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::json;
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{GetLastError, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer,
    SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE,
    WH_KEYBOARD_LL, WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER,
};

const WM_KEYCAP_START_SESSION: u32 = WM_APP + 1;
const WM_KEYCAP_STOP_SESSION: u32 = WM_APP + 2;
const WM_KEYCAP_ARM_RELEASE: u32 = WM_APP + 3;

const SESSION_TIMEOUT_MS: u32 = 15_000;
const RELEASE_SWALLOW_MS: u32 = 350;

const TEMP_SPACE_HOTKEYS: &[(i32, HOT_KEY_MODIFIERS, &str)] = &[
    (1, HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_NOREPEAT.0), "Ctrl+Space"),
    (2, HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0), "Alt+Space"),
    (3, HOT_KEY_MODIFIERS(MOD_SHIFT.0 | MOD_NOREPEAT.0), "Shift+Space"),
    (
        4,
        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
        "Ctrl+Shift+Space",
    ),
    (
        5,
        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0 | MOD_NOREPEAT.0),
        "Ctrl+Alt+Space",
    ),
    (
        6,
        HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
        "Alt+Shift+Space",
    ),
];

enum HookMsg {
    Event {
        session: u32,
        payload: serde_json::Value,
    },
    Log(String),
}

static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);
static ACTIVE_SESSION: AtomicU32 = AtomicU32::new(0);
static SWALLOW_SESSION: AtomicU32 = AtomicU32::new(0);
static SWALLOW_VK: AtomicU32 = AtomicU32::new(0);
static TEMP_REGISTERED_MASK: AtomicU32 = AtomicU32::new(0);
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
static ALT_DOWN: AtomicBool = AtomicBool::new(false);
static SHIFT_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static APP: Mutex<Option<AppHandle>> = Mutex::new(None);
static DISPATCH_TX: OnceLock<mpsc::Sender<HookMsg>> = OnceLock::new();
static HOOK_THREAD_TID: OnceLock<Result<u32, String>> = OnceLock::new();

fn write_dbg_file(line: &str) {
    if std::env::var_os("POCKETAI_HOOK_LOG").is_some() {
        use std::io::Write;
        let p = std::env::temp_dir().join("pocketai-hook.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn ensure_dispatcher() -> &'static mpsc::Sender<HookMsg> {
    DISPATCH_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<HookMsg>();
        std::thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                match msg {
                    HookMsg::Log(line) => write_dbg_file(&line),
                    HookMsg::Event { session, payload } => {
                        write_dbg_file(&format!("emit s={session} {payload}"));
                        if let Some(app) = APP.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                            let _ = app.emit_to("settings", "hotkey-capture", payload);
                        }
                    }
                }
            }
        });
        tx
    })
}

/// Must only be called on the hook thread.
unsafe fn reg_temp_hotkeys() {
    let mut mask = TEMP_REGISTERED_MASK.load(Ordering::SeqCst);
    for &(id, mods, combo) in TEMP_SPACE_HOTKEYS {
        let bit = 1u32 << (id as u32);
        if (mask & bit) != 0 {
            continue;
        }
        let mut res = unsafe { RegisterHotKey(None, id, mods, VK_SPACE.0 as u32) };
        if res.is_err() && id == 1 {
            std::thread::sleep(Duration::from_millis(25));
            res = unsafe { RegisterHotKey(None, id, mods, VK_SPACE.0 as u32) };
        }
        let (ok, err) = match res {
            Ok(()) => {
                mask |= bit;
                (1u32, 0u32)
            }
            Err(_) => (0u32, unsafe { GetLastError().0 }),
        };
        dbg(&format!("reg_temp id={id} combo={combo} ok={ok} err={err}"));
    }
    TEMP_REGISTERED_MASK.store(mask, Ordering::SeqCst);
}

/// Must only be called on the hook thread.
unsafe fn unreg_temp_hotkeys() {
    let mask = TEMP_REGISTERED_MASK.swap(0, Ordering::SeqCst);
    if mask == 0 {
        return;
    }
    for &(id, _, _) in TEMP_SPACE_HOTKEYS {
        let bit = 1u32 << (id as u32);
        if (mask & bit) != 0 {
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
    }
    dbg(&format!("unreg_temp mask={mask:#x}"));
}

unsafe fn kill_opt_timer(slot: &mut Option<usize>) {
    if let Some(id) = slot.take() {
        let _ = unsafe { KillTimer(None, id) };
    }
}

fn post_hook_ctrl(msg: u32, wparam: usize) {
    let Some(Ok(tid)) = HOOK_THREAD_TID.get() else {
        return;
    };
    // Never self-post-and-wait if invoked from inside LowLevelKeyboardProc on the hook thread.
    if unsafe { GetCurrentThreadId() } == *tid {
        unsafe {
            if msg == WM_KEYCAP_STOP_SESSION {
                unreg_temp_hotkeys();
                // Queue a non-blocking stop so timers are killed once control returns to GetMessageW.
                let _ = PostThreadMessageW(*tid, WM_KEYCAP_STOP_SESSION, WPARAM(0), LPARAM(0));
            } else if msg == WM_KEYCAP_START_SESSION {
                reg_temp_hotkeys();
            }
        }
        return;
    }
    let (tx, rx) = mpsc::sync_channel::<()>(1);
    let ptr = Box::into_raw(Box::new(tx)) as isize;
    if unsafe { PostThreadMessageW(*tid, msg, WPARAM(wparam), LPARAM(ptr)) }.is_err() {
        unsafe {
            drop(Box::from_raw(ptr as *mut mpsc::SyncSender<()>));
        }
        return;
    }
    let _ = rx.recv_timeout(Duration::from_millis(250));
}

fn ensure_hook_thread() -> Result<u32, String> {
    HOOK_THREAD_TID
        .get_or_init(|| {
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);
            std::thread::spawn(move || unsafe {
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let tid = GetCurrentThreadId();
                let hmod = GetModuleHandleW(None).ok();
                let hook_res = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(hook),
                    hmod.map(Into::into),
                    0,
                );
                let h = match hook_res {
                    Ok(h) => {
                        dbg(&format!("hook installed persistent tid={tid} h={h:?} err=0"));
                        h
                    }
                    Err(e) => {
                        dbg(&format!("hook install failed tid={tid} err={e}"));
                        let _ = ready_tx.send(Err("无法安装键盘监听钩子".into()));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(tid));

                let mut timeout_timer: Option<usize> = None;
                let mut timeout_session: u32 = 0;
                let mut release_timer: Option<usize> = None;
                let mut release_target: (u32, u32) = (0, 0);

                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    match msg.message {
                        WM_KEYCAP_START_SESSION => {
                            kill_opt_timer(&mut timeout_timer);
                            kill_opt_timer(&mut release_timer);
                            reg_temp_hotkeys();
                            timeout_session = msg.wParam.0 as u32;
                            let id = SetTimer(None, 0, SESSION_TIMEOUT_MS, None);
                            if id != 0 {
                                timeout_timer = Some(id);
                            }
                            if msg.lParam.0 != 0 {
                                let tx = Box::from_raw(msg.lParam.0 as *mut mpsc::SyncSender<()>);
                                let _ = tx.send(());
                            }
                        }
                        WM_KEYCAP_STOP_SESSION => {
                            kill_opt_timer(&mut timeout_timer);
                            kill_opt_timer(&mut release_timer);
                            unreg_temp_hotkeys();
                            if msg.lParam.0 != 0 {
                                let tx = Box::from_raw(msg.lParam.0 as *mut mpsc::SyncSender<()>);
                                let _ = tx.send(());
                            }
                        }
                        WM_KEYCAP_ARM_RELEASE => {
                            kill_opt_timer(&mut release_timer);
                            release_target = (msg.wParam.0 as u32, msg.lParam.0 as u32);
                            let id = SetTimer(None, 0, RELEASE_SWALLOW_MS, None);
                            if id != 0 {
                                release_timer = Some(id);
                            }
                        }
                        WM_TIMER => {
                            let fired = msg.wParam.0;
                            if timeout_timer == Some(fired) {
                                kill_opt_timer(&mut timeout_timer);
                                let s = timeout_session;
                                if s != 0
                                    && ACTIVE_SESSION.load(Ordering::SeqCst) == s
                                    && SWALLOW_SESSION.load(Ordering::SeqCst) != s
                                {
                                    send_msg(HookMsg::Event {
                                        session: s,
                                        payload: json!({ "kind": "cancel" }),
                                    });
                                    clear_if_matches(&ACTIVE_SESSION, s);
                                    unreg_temp_hotkeys();
                                }
                            } else if release_timer == Some(fired) {
                                kill_opt_timer(&mut release_timer);
                                let (s, vk) = release_target;
                                if s != 0
                                    && ACTIVE_SESSION.load(Ordering::SeqCst) == s
                                    && SWALLOW_SESSION.load(Ordering::SeqCst) == s
                                    && SWALLOW_VK.load(Ordering::SeqCst) == vk
                                {
                                    if clear_if_matches(&SWALLOW_SESSION, s) {
                                        SWALLOW_VK.store(0, Ordering::SeqCst);
                                    }
                                    clear_if_matches(&ACTIVE_SESSION, s);
                                    unreg_temp_hotkeys();
                                }
                            }
                        }
                        WM_HOTKEY => {
                            let id = msg.wParam.0 as i32;
                            kill_opt_timer(&mut timeout_timer);
                            kill_opt_timer(&mut release_timer);
                            unreg_temp_hotkeys();
                            let session = ACTIVE_SESSION.swap(0, Ordering::SeqCst);
                            SWALLOW_SESSION.store(0, Ordering::SeqCst);
                            SWALLOW_VK.store(0, Ordering::SeqCst);
                            if session != 0
                                && let Some(&(_, _, combo)) =
                                    TEMP_SPACE_HOTKEYS.iter().find(|&&(hid, _, _)| hid == id)
                            {
                                dbg(&format!("wm_hotkey s={session} id={id} combo={combo}"));
                                send_msg(HookMsg::Event {
                                    session,
                                    payload: json!({ "kind": "combo", "combo": combo }),
                                });
                            }
                        }
                        _ => {}
                    }
                }
                kill_opt_timer(&mut timeout_timer);
                kill_opt_timer(&mut release_timer);
                unreg_temp_hotkeys();
                let ok = UnhookWindowsHookEx(h).is_ok();
                dbg(&format!("hook shutdown tid={tid} h={h:?} ok={ok}"));
            });
            match ready_rx.recv_timeout(Duration::from_millis(800)) {
                Ok(res) => res,
                Err(_) => Err("启动键盘监听超时，请重试".into()),
            }
        })
        .clone()
}

/// Opt-in diagnostics: set POCKETAI_HOOK_LOG=1 to append to %TEMP%\pocketai-hook.log.
pub fn dbg(line: &str) {
    if std::env::var_os("POCKETAI_HOOK_LOG").is_some() {
        if let Some(tx) = DISPATCH_TX.get() {
            let _ = tx.send(HookMsg::Log(line.to_string()));
        } else {
            write_dbg_file(line);
        }
    }
}

fn send_msg(msg: HookMsg) {
    if let Some(tx) = DISPATCH_TX.get() {
        let _ = tx.send(msg);
    }
}

fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0 }
}

fn ctrl_active() -> bool {
    CTRL_DOWN.load(Ordering::SeqCst) || down(VK_CONTROL) || down(VK_LCONTROL) || down(VK_RCONTROL)
}

fn alt_active() -> bool {
    ALT_DOWN.load(Ordering::SeqCst) || down(VK_MENU) || down(VK_LMENU) || down(VK_RMENU)
}

fn shift_active() -> bool {
    SHIFT_DOWN.load(Ordering::SeqCst) || down(VK_SHIFT) || down(VK_LSHIFT) || down(VK_RSHIFT)
}

fn win_active() -> bool {
    WIN_DOWN.load(Ordering::SeqCst) || down(VK_LWIN) || down(VK_RWIN)
}

pub fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x41..=0x5A | 0x30..=0x39 => Some((vk as u8 as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0x20 => Some("Space".into()),
        0x0D => Some("Enter".into()),
        0x09 => Some("Tab".into()),
        0xBA => Some("Semicolon".into()),
        0xBB => Some("Equal".into()),
        0xBC => Some("Comma".into()),
        0xBD => Some("Minus".into()),
        0xBE => Some("Period".into()),
        0xBF => Some("Slash".into()),
        0xC0 => Some("Backquote".into()),
        0xDB => Some("BracketLeft".into()),
        0xDC => Some("Backslash".into()),
        0xDD => Some("BracketRight".into()),
        0xDE => Some("Quote".into()),
        _ => None,
    }
}

/// Synchronously unregister any temporary kernel recording hotkeys before global_shortcut binds.
pub fn release_temp_hotkeys() {
    if TEMP_REGISTERED_MASK.load(Ordering::SeqCst) != 0 {
        post_hook_ctrl(WM_KEYCAP_STOP_SESSION, 0);
    }
}

fn clear_if_matches(slot: &AtomicU32, expected: u32) -> bool {
    slot.compare_exchange(expected, 0, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub fn cancel_session(session: u32) {
    let cur = ACTIVE_SESSION.load(Ordering::SeqCst);
    if clear_if_matches(&SWALLOW_SESSION, session) {
        SWALLOW_VK.store(0, Ordering::SeqCst);
    }
    let cleared = clear_if_matches(&ACTIVE_SESSION, session);
    if cleared {
        post_hook_ctrl(WM_KEYCAP_STOP_SESSION, 0);
    }
    dbg(&format!(
        "cancel_session target={session} active={cur} cleared={cleared}"
    ));
}

pub fn cancel() {
    SWALLOW_SESSION.store(0, Ordering::SeqCst);
    SWALLOW_VK.store(0, Ordering::SeqCst);
    let prev = ACTIVE_SESSION.swap(0, Ordering::SeqCst);
    if prev != 0 || TEMP_REGISTERED_MASK.load(Ordering::SeqCst) != 0 {
        post_hook_ctrl(WM_KEYCAP_STOP_SESSION, 0);
    }
    if prev != 0 {
        dbg(&format!("cancel prev={prev}"));
    }
}

pub fn shutdown() {
    cancel();
    if let Some(Ok(tid)) = HOOK_THREAD_TID.get() {
        unsafe {
            let _ = PostThreadMessageW(*tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn arm_release_timer_async(session: u32, vk: u32) {
    if let Some(Ok(tid)) = HOOK_THREAD_TID.get() {
        unsafe {
            let _ = PostThreadMessageW(
                *tid,
                WM_KEYCAP_ARM_RELEASE,
                WPARAM(session as usize),
                LPARAM(vk as isize),
            );
        }
    }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let session = ACTIVE_SESSION.load(Ordering::Relaxed);
        if session == 0 {
            return unsafe { CallNextHookEx(None, code, wp, lp) };
        }

        let kb = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let vk = kb.vkCode;
        let msg = wp.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        dbg(&format!("hook s={session} vk={vk:#x} wp={msg:#x}"));

        match VIRTUAL_KEY(vk as u16) {
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => {
                if is_down {
                    CTRL_DOWN.store(true, Ordering::SeqCst);
                } else if is_up {
                    CTRL_DOWN.store(false, Ordering::SeqCst);
                }
                return unsafe { CallNextHookEx(None, code, wp, lp) };
            }
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => {
                if is_down {
                    SHIFT_DOWN.store(true, Ordering::SeqCst);
                } else if is_up {
                    SHIFT_DOWN.store(false, Ordering::SeqCst);
                }
                return unsafe { CallNextHookEx(None, code, wp, lp) };
            }
            VK_MENU | VK_LMENU | VK_RMENU => {
                if is_down {
                    ALT_DOWN.store(true, Ordering::SeqCst);
                } else if is_up {
                    ALT_DOWN.store(false, Ordering::SeqCst);
                }
                return unsafe { CallNextHookEx(None, code, wp, lp) };
            }
            VK_LWIN | VK_RWIN => {
                if is_down {
                    WIN_DOWN.store(true, Ordering::SeqCst);
                } else if is_up {
                    WIN_DOWN.store(false, Ordering::SeqCst);
                }
                return unsafe { CallNextHookEx(None, code, wp, lp) };
            }
            _ => {}
        }

        if SWALLOW_SESSION.load(Ordering::SeqCst) == session {
            let pending_up = SWALLOW_VK.load(Ordering::SeqCst);
            if vk == pending_up && is_up {
                cancel_session(session);
            }
            return LRESULT(1);
        }

        if is_down {
            if VIRTUAL_KEY(vk as u16) == VK_ESCAPE {
                SWALLOW_VK.store(vk, Ordering::SeqCst);
                SWALLOW_SESSION.store(session, Ordering::SeqCst);
                send_msg(HookMsg::Event {
                    session,
                    payload: json!({ "kind": "cancel" }),
                });
                arm_release_timer_async(session, vk);
            } else if let Some(key) = key_name(vk) {
                let mut mods: Vec<&str> = Vec::new();
                if ctrl_active() {
                    mods.push("Ctrl");
                }
                if alt_active() {
                    mods.push("Alt");
                }
                if shift_active() {
                    mods.push("Shift");
                }
                if win_active() {
                    mods.push("Super");
                }
                let is_f = (0x70..=0x87).contains(&vk);
                if mods.is_empty() && !is_f {
                    send_msg(HookMsg::Event {
                        session,
                        payload: json!({ "kind": "need_mod" }),
                    });
                } else {
                    mods.push(&key);
                    SWALLOW_VK.store(vk, Ordering::SeqCst);
                    SWALLOW_SESSION.store(session, Ordering::SeqCst);
                    send_msg(HookMsg::Event {
                        session,
                        payload: json!({ "kind": "combo", "combo": mods.join("+") }),
                    });
                    arm_release_timer_async(session, vk);
                }
            } else {
                send_msg(HookMsg::Event {
                    session,
                    payload: json!({ "kind": "error", "msg": "暂不支持这个按键，请换一个" }),
                });
            }
        }
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

pub fn start(app: AppHandle) -> Result<u32, String> {
    let _ = ensure_dispatcher();
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
    ensure_hook_thread()?;

    let session = NEXT_SESSION.fetch_add(1, Ordering::SeqCst);
    SWALLOW_SESSION.store(0, Ordering::SeqCst);
    SWALLOW_VK.store(0, Ordering::SeqCst);
    CTRL_DOWN.store(
        down(VK_CONTROL) || down(VK_LCONTROL) || down(VK_RCONTROL),
        Ordering::SeqCst,
    );
    ALT_DOWN.store(
        down(VK_MENU) || down(VK_LMENU) || down(VK_RMENU),
        Ordering::SeqCst,
    );
    SHIFT_DOWN.store(
        down(VK_SHIFT) || down(VK_LSHIFT) || down(VK_RSHIFT),
        Ordering::SeqCst,
    );
    WIN_DOWN.store(down(VK_LWIN) || down(VK_RWIN), Ordering::SeqCst);
    post_hook_ctrl(WM_KEYCAP_START_SESSION, session as usize);
    ACTIVE_SESSION.store(session, Ordering::SeqCst);
    dbg(&format!("session started s={session}"));
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_space_letters_fn_and_common_symbols() {
        assert_eq!(key_name(0x20).as_deref(), Some("Space"));
        assert_eq!(key_name(0x44).as_deref(), Some("D"));
        assert_eq!(key_name(0x70).as_deref(), Some("F1"));
        assert_eq!(key_name(0xBF).as_deref(), Some("Slash"));
        assert_eq!(key_name(0xC0).as_deref(), Some("Backquote"));
    }

    #[test]
    fn exiting_old_session_never_clobbers_newer_session() {
        let slot = AtomicU32::new(2);
        assert!(!clear_if_matches(&slot, 1));
        assert_eq!(slot.load(Ordering::SeqCst), 2);
        assert!(clear_if_matches(&slot, 2));
        assert_eq!(slot.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn temp_space_hotkeys_have_unique_ids_and_cover_ctrl_space() {
        assert!(TEMP_SPACE_HOTKEYS
            .iter()
            .any(|&(_, _, combo)| combo == "Ctrl+Space"));
        let mut ids: Vec<i32> = TEMP_SPACE_HOTKEYS.iter().map(|&(id, _, _)| id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TEMP_SPACE_HOTKEYS.len());
    }
}
