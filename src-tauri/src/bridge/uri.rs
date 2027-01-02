//! `pocketai://` URI scheme parser and Windows HKCU protocol registration.

use std::collections::HashMap;

use super::BridgeAskRequest;
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn parse_bridge_uri(raw: &str) -> Result<BridgeAskRequest, String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("pocketai://")
        .ok_or_else(|| "非 pocketai:// 协议链接".to_string())?;
    let (route, query) = match rest.split_once('?') {
        Some((r, q)) => (r.trim_matches('/'), q),
        None => (rest.trim_matches('/'), ""),
    };
    if !route.is_empty() && !route.eq_ignore_ascii_case("ask") {
        return Err(format!("不支持的协议路径：{route}"));
    }
    let mut params = HashMap::<String, String>::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(pair), String::new()),
        };
        params.insert(k.to_ascii_lowercase(), v);
    }
    let text = params
        .get("text")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        return Err("协议链接缺少 text 参数".into());
    }
    let include_context = params
        .get("include_context")
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    let session_mode = params
        .get("session_mode")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "sidecar" | "current" | "new"))
        .unwrap_or_else(|| "sidecar".to_string());
    Ok(BridgeAskRequest {
        client: params.get("client").cloned().filter(|s| !s.trim().is_empty()),
        action: params.get("action").cloned().filter(|s| !s.trim().is_empty()),
        instruction: params
            .get("instruction")
            .cloned()
            .filter(|s| !s.trim().is_empty()),
        text,
        context: params
            .get("context")
            .cloned()
            .filter(|s| !s.trim().is_empty()),
        include_context,
        session_mode,
        source: params
            .get("source")
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some("uri".to_string())),
        open_url: None,
    })
}

/// Register `pocketai://` under HKCU\Software\Classes\pocketai (no admin required).
/// Skipped when `POCKETAI_CONFIG_DIR` is set so isolated tests never mutate real HKCU.
#[cfg(windows)]
pub fn register_uri_scheme_windows() {
    if std::env::var("POCKETAI_CONFIG_DIR")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let cmd = format!("\"{}\" \"%1\"", exe.display());
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, REG_SZ, RegCloseKey, RegCreateKeyW, RegSetValueExW,
    };
    use windows_core::{HSTRING, PCWSTR};

    unsafe fn set_reg_sz(subkey: &str, name: Option<&str>, val: &str) {
        let mut hkey = HKEY::default();
        let sk = HSTRING::from(subkey);
        let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), &mut hkey) };
        if status.is_ok() {
            let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = unsafe {
                std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
            };
            let name_h = name.map(HSTRING::from);
            let name_ptr = match &name_h {
                Some(h) => PCWSTR(h.as_ptr()),
                None => PCWSTR::null(),
            };
            let _ = unsafe { RegSetValueExW(hkey, name_ptr, Some(0), REG_SZ, Some(bytes)) };
            let _ = unsafe { RegCloseKey(hkey) };
        }
    }

    unsafe {
        set_reg_sz(
            "Software\\Classes\\pocketai",
            None,
            "URL:pocketAI Bridge Protocol",
        );
        set_reg_sz("Software\\Classes\\pocketai", Some("URL Protocol"), "");
        set_reg_sz(
            "Software\\Classes\\pocketai\\shell\\open\\command",
            None,
            &cmd,
        );
    }
}

#[cfg(not(windows))]
pub fn register_uri_scheme_windows() {}

