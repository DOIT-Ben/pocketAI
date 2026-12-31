//! GitHub Releases update checker, verified installer downloader, and privacy-safe diagnostics.
//! Zero extra HTTP crates: uses WinHTTP (with system proxy) on Windows and `/usr/bin/curl` on macOS.

use std::path::{Path, PathBuf};

use serde::Serialize;

pub const GITHUB_API_HOST: &str = "api.github.com";
pub const GITHUB_LATEST_PATH: &str = "/repos/DOIT-Ben/pocketAI/releases/latest";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/DOIT-Ben/pocketAI/releases";
pub const GITHUB_WEB_HOST: &str = "github.com";
pub const GITHUB_WEB_LATEST_PATH: &str = "/DOIT-Ben/pocketAI/releases/latest";
pub const GITHUB_WEB_ATOM_PATH: &str = "/DOIT-Ben/pocketAI/releases.atom";
const GITHUB_WEB_EXPANDED_ASSETS_PREFIX: &str = "/DOIT-Ben/pocketAI/releases/expanded_assets/";
const GITHUB_WEB_TAG_PREFIX: &str = "https://github.com/DOIT-Ben/pocketAI/releases/tag/";
const GITHUB_WEB_TAG_PATH_PREFIX: &str = "/DOIT-Ben/pocketAI/releases/tag/";
const GITHUB_DOWNLOAD_REL_PREFIX: &str = "/DOIT-Ben/pocketAI/releases/download/";

const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    "https://github.com/DOIT-Ben/pocketAI/releases/download/",
    "https://objects.githubusercontent.com/",
    "https://release-assets.githubusercontent.com/",
];

const MAX_API_BYTES: usize = 256 * 1024;
const MAX_WEB_BYTES: usize = 512 * 1024;
const MAX_ASSET_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct UpdateDownloadProgress {
    pub downloaded: u64,
    pub total: u64,
    pub percent: u8,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn is_allowed_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed != url || trimmed.contains("..") {
        return false;
    }
    let Ok(parsed) = tauri::Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return false;
    }
    let normalized = parsed.as_str();
    ALLOWED_DOWNLOAD_PREFIXES
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
}

pub fn is_safe_asset_filename(name: &str) -> bool {
    if name.is_empty()
        || name != name.trim()
        || name.len() > 128
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.contains("..")
    {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        name.to_ascii_lowercase().ends_with(".exe")
    }
    #[cfg(target_os = "macos")]
    {
        name.to_ascii_lowercase().ends_with(".dmg")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let lower = name.to_ascii_lowercase();
        lower.ends_with(".exe") || lower.ends_with(".dmg")
    }
}

pub fn pick_platform_asset_from_candidates(
    candidates: &[(String, String, u64)],
) -> Option<(String, String, u64)> {
    #[cfg(target_os = "windows")]
    {
        candidates
            .iter()
            .find(|(n, _, _)| n.to_ascii_lowercase().ends_with("_x64-setup.exe"))
            .cloned()
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        candidates
            .iter()
            .find(|(n, _, _)| {
                let lower = n.to_ascii_lowercase();
                lower.ends_with("_aarch64.dmg") || lower.ends_with("_arm64.dmg")
            })
            .cloned()
    }

    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        candidates
            .iter()
            .find(|(n, _, _)| {
                let lower = n.to_ascii_lowercase();
                lower.ends_with("_x64.dmg") || lower.ends_with("_intel.dmg")
            })
            .cloned()
    }

    #[cfg(not(any(
        target_os = "windows",
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64")
    )))]
    {
        let _ = candidates;
        None
    }
}

pub fn pick_platform_asset(assets: &[serde_json::Value]) -> Option<(String, String, u64)> {
    let candidates: Vec<(String, String, u64)> = assets
        .iter()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?.trim().to_string();
            let url = a.get("browser_download_url")?.as_str()?.trim().to_string();
            let size = a.get("size").and_then(|n| n.as_u64()).unwrap_or(0);
            if is_safe_asset_filename(&name) && is_allowed_download_url(&url) {
                Some((name, url, size))
            } else {
                None
            }
        })
        .collect();
    pick_platform_asset_from_candidates(&candidates)
}

pub fn extract_tag_from_release_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix(GITHUB_WEB_TAG_PREFIX)
        .or_else(|| trimmed.strip_prefix(GITHUB_WEB_TAG_PATH_PREFIX))?;
    let clean = rest
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    if clean.is_empty()
        || clean.len() > 64
        || clean.contains("..")
        || clean.contains('/')
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
    {
        return None;
    }
    Some(clean.to_string())
}

pub fn parse_expanded_assets_html(html: &str) -> Vec<(String, String, u64)> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let needle = format!("href=\"{GITHUB_DOWNLOAD_REL_PREFIX}");
    let mut cursor = html;
    while let Some(pos) = cursor.find(&needle) {
        let after_quote = &cursor[pos + 6..];
        let Some(end) = after_quote.find('"') else {
            break;
        };
        let rel = &after_quote[..end];
        cursor = &after_quote[end + 1..];
        let rel_clean = rel.split(['?', '#']).next().unwrap_or("");
        let Some(name) = rel_clean.rsplit('/').next() else {
            continue;
        };
        let full_url = format!("https://{GITHUB_WEB_HOST}{rel_clean}");
        if is_safe_asset_filename(name)
            && is_allowed_download_url(&full_url)
            && seen.insert(full_url.clone())
        {
            out.push((name.to_string(), full_url, 0));
        }
    }
    out
}

fn decode_xml_entities(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn html_to_plain_notes(html: &str) -> String {
    let mut normalized = html.replace("\r\n", "\n").replace('\r', "\n");
    for block in [
        "</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>", "</p>", "</tr>", "</li>", "<br>",
        "<br/>", "<br />", "</div>", "</blockquote>",
    ] {
        normalized = normalized.replace(block, "\n");
    }
    for cell in ["</td>", "</th>"] {
        normalized = normalized.replace(cell, "  ");
    }
    let mut text = String::with_capacity(normalized.len());
    let mut in_tag = false;
    for ch in normalized.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    let mut lines = Vec::new();
    let mut blank_run = 0usize;
    let unescaped = decode_xml_entities(&text);
    for raw_line in unescaped.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            lines.push(trimmed.to_string());
        }
    }
    lines
        .join("\n")
        .trim()
        .chars()
        .take(4000)
        .collect()
}

pub fn parse_releases_atom_for_tag(atom_xml: &str, tag: &str) -> (String, String) {
    let tag_href_marker = format!("/releases/tag/{tag}\"");
    let tag_id_marker = format!("/{tag}</id>");
    let mut cursor = atom_xml;
    while let Some(start) = cursor.find("<entry>") {
        let rest = &cursor[start..];
        let Some(end) = rest.find("</entry>") else {
            break;
        };
        let entry = &rest[..end + "</entry>".len()];
        cursor = &rest[end + "</entry>".len()..];
        if !entry.contains(&tag_href_marker) && !entry.contains(&tag_id_marker) {
            continue;
        }
        let published_at = entry
            .find("<updated>")
            .and_then(|s| {
                let inner = &entry[s + "<updated>".len()..];
                let e = inner.find("</updated>")?;
                Some(inner[..e].trim().chars().take(10).collect::<String>())
            })
            .unwrap_or_default();
        let release_notes = entry
            .find("<content")
            .and_then(|s| {
                let after = &entry[s..];
                let gt = after.find('>')?;
                let inner = &after[gt + 1..];
                let e = inner.find("</content>")?;
                let decoded = decode_xml_entities(&inner[..e]);
                Some(html_to_plain_notes(&decoded))
            })
            .unwrap_or_default();
        return (published_at, release_notes);
    }
    (String::new(), String::new())
}

pub fn build_web_release_result(
    current_version: &str,
    tag: &str,
    expanded_assets_html: Option<&str>,
    atom_xml: Option<&str>,
) -> Result<UpdateCheckResult, String> {
    let clean_tag = tag.trim();
    if clean_tag.is_empty() {
        return Err("未找到最新版本号".into());
    }
    let latest_version = clean_tag.trim_start_matches(['v', 'V']).to_string();
    let current_clean = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = is_newer_version(&current_clean, &latest_version);
    let release_url = format!("{GITHUB_WEB_TAG_PREFIX}{clean_tag}");
    let (published_at, release_notes) = atom_xml
        .map(|xml| parse_releases_atom_for_tag(xml, clean_tag))
        .unwrap_or_default();
    let (asset_name, asset_url, asset_size) = expanded_assets_html
        .map(parse_expanded_assets_html)
        .and_then(|c| pick_platform_asset_from_candidates(&c))
        .map(|(n, u, s)| (Some(n), Some(u), s))
        .unwrap_or((None, None, 0));

    Ok(UpdateCheckResult {
        current_version: current_clean,
        latest_version,
        has_update,
        release_url,
        release_notes,
        published_at,
        asset_name,
        asset_url,
        asset_size,
    })
}

pub fn parse_github_release(
    current_version: &str,
    body: &[u8],
) -> Result<UpdateCheckResult, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "解析 GitHub 版本信息失败".to_string())?;
    let tag = v
        .get("tag_name")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "未找到最新版本号".to_string())?;
    let latest_version = tag.trim_start_matches(['v', 'V']).to_string();
    let current_clean = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = is_newer_version(&current_clean, &latest_version);

    let release_url = v
        .get("html_url")
        .and_then(|s| s.as_str())
        .filter(|u| u.starts_with(GITHUB_RELEASES_URL))
        .unwrap_or(GITHUB_RELEASES_URL)
        .to_string();
    let release_notes = v
        .get("body")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(4000)
        .collect();
    let published_at = v
        .get("published_at")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .chars()
        .take(10)
        .collect();
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|a| a.as_slice())
        .unwrap_or(&[]);
    let (asset_name, asset_url, asset_size) = match pick_platform_asset(assets) {
        Some((n, u, s)) => (Some(n), Some(u), s),
        None => (None, None, 0),
    };

    Ok(UpdateCheckResult {
        current_version: current_clean,
        latest_version,
        has_update,
        release_url,
        release_notes,
        published_at,
        asset_name,
        asset_url,
        asset_size,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn build_diagnostics(
    version: &str,
    theme: &str,
    window_mode: &str,
    selection_enabled: bool,
    selection_mode: &str,
    excluded_count: usize,
    bridge_running: bool,
    bridge_port: u16,
    active_client: &str,
) -> String {
    format!(
        "pocketAI Diagnostics\n\
         Version: v{version}\n\
         Platform: {} / {}\n\
         Client: {active_client}\n\
         Theme: {theme} | Window: {window_mode}\n\
         Quickbar: enabled={selection_enabled}, mode={selection_mode}, excluded_apps={excluded_count}\n\
         LocalBridge: running={bridge_running}, port={bridge_port}",
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::fs::{self, File};
    use std::io::Write;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_URL, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    };
    use windows_core::{HSTRING, PCWSTR};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    unsafe fn query_header_string(req: *mut c_void, query_flag: u32) -> Option<String> {
        let mut len: u32 = 0;
        let mut index: u32 = 0;
        let _ = unsafe {
            WinHttpQueryHeaders(req, query_flag, PCWSTR::null(), None, &mut len, &mut index)
        };
        if len == 0 || len > 4096 {
            return None;
        }
        let mut buf = vec![0u16; (len as usize / 2) + 1];
        let mut index2: u32 = 0;
        if unsafe {
            WinHttpQueryHeaders(
                req,
                query_flag,
                PCWSTR::null(),
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut len,
                &mut index2,
            )
        }
        .is_err()
        {
            return None;
        }
        let chars = (len as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..chars]);
        let trimmed = s.trim_end_matches('\0').trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    unsafe fn query_final_url(req: *mut c_void) -> Option<String> {
        let mut len: u32 = 0;
        let _ = unsafe { WinHttpQueryOption(req, WINHTTP_OPTION_URL, None, &mut len) };
        if len == 0 || len > 4096 {
            return None;
        }
        let mut buf = vec![0u16; (len as usize / 2) + 1];
        if unsafe {
            WinHttpQueryOption(
                req,
                WINHTTP_OPTION_URL,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut len,
            )
        }
        .is_err()
        {
            return None;
        }
        let chars = (len as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..chars]);
        let trimmed = s.trim_end_matches('\0').trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    unsafe fn winhttp_get(
        session: *mut c_void,
        host_str: &str,
        path_str: &str,
        accept_header: Option<&str>,
        follow_redirects: bool,
        max_bytes: usize,
    ) -> Result<(u32, Option<String>, Vec<u8>), String> {
        unsafe {
            let host = HSTRING::from(host_str);
            let conn = Handle(WinHttpConnect(session, &host, 443, 0));
            if conn.0.is_null() {
                return Err("无法连接 GitHub，请检查网络或代理设置".into());
            }

            let verb = HSTRING::from("GET");
            let path = HSTRING::from(path_str);
            let req = Handle(WinHttpOpenRequest(
                conn.0,
                &verb,
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            if req.0.is_null() {
                return Err("无法创建版本检查请求".into());
            }

            if !follow_redirects {
                let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
                let _ = WinHttpSetOption(
                    Some(req.0 as *const c_void),
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    Some(&policy),
                );
            }

            let hdr_buf: Option<Vec<u16>> = accept_header.map(|h| h.encode_utf16().collect());
            if WinHttpSendRequest(req.0, hdr_buf.as_deref(), None, 0, 0, 0).is_err() {
                return Err("连接 GitHub 失败，请检查网络或代理设置".into());
            }
            if WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err() {
                return Err("等待 GitHub 响应超时，请稍后重试".into());
            }

            let mut status_code: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            let mut index: u32 = 0;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut c_void),
                &mut size,
                &mut index,
            )
            .is_err()
            {
                return Err("读取 GitHub 响应状态失败".into());
            }

            let location = if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
                query_header_string(req.0, WINHTTP_QUERY_LOCATION)
            } else if status_code == 200 {
                query_final_url(req.0)
            } else {
                None
            };

            let mut body = Vec::new();
            if max_bytes > 0 && (200..300).contains(&status_code) {
                loop {
                    let mut avail: u32 = 0;
                    if WinHttpQueryDataAvailable(req.0, &mut avail).is_err() || avail == 0 {
                        break;
                    }
                    let remaining = max_bytes.saturating_sub(body.len());
                    if remaining == 0 {
                        break;
                    }
                    let to_read = (avail as usize).min(remaining).min(8192);
                    let mut chunk = vec![0u8; to_read];
                    let mut read: u32 = 0;
                    if WinHttpReadData(
                        req.0,
                        chunk.as_mut_ptr() as *mut c_void,
                        to_read as u32,
                        &mut read,
                    )
                    .is_err()
                        || read == 0
                    {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read as usize]);
                }
            }
            Ok((status_code, location, body))
        }
    }

    unsafe fn check_latest_release_via_web(
        session: *mut c_void,
        current_version: &str,
    ) -> Result<UpdateCheckResult, String> {
        let (status, location, _) = unsafe {
            winhttp_get(
                session,
                GITHUB_WEB_HOST,
                GITHUB_WEB_LATEST_PATH,
                Some("Accept: text/html\r\n"),
                false,
                0,
            )?
        };
        let tag = location
            .as_deref()
            .and_then(extract_tag_from_release_url)
            .ok_or_else(|| {
                if status == 404 {
                    "未找到已发布的版本，请稍后再试".to_string()
                } else {
                    format!("检查更新失败（网页回退 HTTP {status}）")
                }
            })?;

        let assets_path = format!("{GITHUB_WEB_EXPANDED_ASSETS_PREFIX}{tag}");
        let assets_html = unsafe {
            winhttp_get(
                session,
                GITHUB_WEB_HOST,
                &assets_path,
                Some("Accept: text/html\r\n"),
                true,
                MAX_WEB_BYTES,
            )
        }
        .ok()
        .filter(|(c, _, _)| (200..300).contains(c))
        .map(|(_, _, b)| String::from_utf8_lossy(&b).into_owned());

        let atom_xml = unsafe {
            winhttp_get(
                session,
                GITHUB_WEB_HOST,
                GITHUB_WEB_ATOM_PATH,
                Some("Accept: application/atom+xml\r\n"),
                true,
                MAX_WEB_BYTES,
            )
        }
        .ok()
        .filter(|(c, _, _)| (200..300).contains(c))
        .map(|(_, _, b)| String::from_utf8_lossy(&b).into_owned());

        build_web_release_result(
            current_version,
            &tag,
            assets_html.as_deref(),
            atom_xml.as_deref(),
        )
    }

    pub fn check_latest_release(current_version: &str) -> Result<UpdateCheckResult, String> {
        unsafe {
            let agent = HSTRING::from(format!("pocketAI/{current_version}"));
            let session = Handle(WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ));
            if session.0.is_null() {
                return Err("无法初始化网络请求，请检查网络或代理设置".into());
            }
            let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000);

            let (status_code, _, body) = winhttp_get(
                session.0,
                GITHUB_API_HOST,
                GITHUB_LATEST_PATH,
                Some("Accept: application/vnd.github+json\r\n"),
                true,
                MAX_API_BYTES,
            )?;

            if status_code == 403 || status_code == 429 || status_code >= 500 {
                return check_latest_release_via_web(session.0, current_version);
            }
            if !(200..300).contains(&status_code) {
                return Err(format!("检查更新失败（HTTP {status_code}）"));
            }
            parse_github_release(current_version, &body)
        }
    }

    pub fn download_update_asset<F>(
        url: &str,
        asset_name: &str,
        on_progress: F,
    ) -> Result<PathBuf, String>
    where
        F: Fn(u64, u64),
    {
        if !is_allowed_download_url(url) {
            return Err("不支持从非官方发行地址下载更新".into());
        }
        if !is_safe_asset_filename(asset_name) {
            return Err("安装包文件名无效".into());
        }
        let parsed = tauri::Url::parse(url).map_err(|_| "无效的下载地址".to_string())?;
        let host_str = parsed
            .host_str()
            .ok_or_else(|| "下载地址缺少主机名".to_string())?;
        let port = parsed.port_or_known_default().unwrap_or(443);
        let mut path_q = parsed.path().to_string();
        if let Some(q) = parsed.query() {
            path_q.push('?');
            path_q.push_str(q);
        }

        let dir = std::env::temp_dir().join("pocketAI-updates");
        fs::create_dir_all(&dir).map_err(|_| "无法创建临时更新目录".to_string())?;
        let final_path = dir.join(asset_name);
        let part_path = dir.join(format!("{asset_name}.part"));
        let _ = fs::remove_file(&part_path);

        unsafe {
            let agent = HSTRING::from("pocketAI-updater/2");
            let session = Handle(WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ));
            if session.0.is_null() {
                return Err("无法初始化下载会话".into());
            }
            let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 120_000);

            let host = HSTRING::from(host_str);
            let conn = Handle(WinHttpConnect(session.0, &host, port, 0));
            if conn.0.is_null() {
                return Err("无法连接下载服务器".into());
            }

            let verb = HSTRING::from("GET");
            let path = HSTRING::from(path_q);
            let req = Handle(WinHttpOpenRequest(
                conn.0,
                &verb,
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            if req.0.is_null() {
                return Err("无法创建下载请求".into());
            }

            if WinHttpSendRequest(req.0, None, None, 0, 0, 0).is_err() {
                return Err("下载连接失败，请检查网络或代理设置".into());
            }
            if WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err() {
                return Err("等待下载服务器响应失败".into());
            }

            let mut status_code: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            let mut index: u32 = 0;
            if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut c_void),
                &mut size,
                &mut index,
            )
            .is_err()
                || !(200..300).contains(&status_code)
            {
                return Err(format!("下载安装包失败（HTTP {status_code}）"));
            }

            let mut total_u32: u32 = 0;
            let mut len_sz = std::mem::size_of::<u32>() as u32;
            let mut len_idx: u32 = 0;
            let total_bytes = if WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut total_u32 as *mut u32 as *mut c_void),
                &mut len_sz,
                &mut len_idx,
            )
            .is_ok()
            {
                total_u32 as u64
            } else {
                0
            };

            let mut file =
                File::create(&part_path).map_err(|_| "无法写入临时安装包文件".to_string())?;
            let mut downloaded = 0u64;
            let mut last_report = 0u64;
            let mut buf = vec![0u8; 32 * 1024];

            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(req.0, &mut avail).is_err() {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    return Err("下载连接中断，请重试".into());
                }
                if avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(buf.len());
                let mut read: u32 = 0;
                if WinHttpReadData(
                    req.0,
                    buf.as_mut_ptr() as *mut c_void,
                    to_read as u32,
                    &mut read,
                )
                .is_err()
                {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    return Err("读取安装包数据时连接中断，请重试".into());
                }
                if read == 0 {
                    break;
                }
                downloaded = downloaded.saturating_add(read as u64);
                if downloaded > MAX_ASSET_BYTES {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    return Err("安装包体积超出安全限制".into());
                }
                if file.write_all(&buf[..read as usize]).is_err() {
                    drop(file);
                    let _ = fs::remove_file(&part_path);
                    return Err("写入安装包失败，请检查磁盘空间".into());
                }
                if downloaded.saturating_sub(last_report) >= 64 * 1024 || downloaded == total_bytes
                {
                    last_report = downloaded;
                    on_progress(downloaded, total_bytes);
                }
            }
            if downloaded == 0 || (total_bytes > 0 && downloaded != total_bytes) {
                drop(file);
                let _ = fs::remove_file(&part_path);
                return Err("安装包下载不完整，请重试".into());
            }
            let _ = file.flush();
            drop(file);
            on_progress(downloaded, total_bytes.max(downloaded));
        }

        let _ = fs::remove_file(&final_path);
        fs::rename(&part_path, &final_path).map_err(|_| "保存安装包失败".to_string())?;
        Ok(final_path)
    }

    pub fn launch_installer(path: &Path) -> Result<(), String> {
        std::process::Command::new(path)
            .spawn()
            .map_err(|e| format!("无法启动安装程序：{e}"))?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn check_latest_release_via_web(current_version: &str) -> Result<UpdateCheckResult, String> {
        let ua = format!("pocketAI/{current_version}");
        let latest_url = format!("https://{GITHUB_WEB_HOST}{GITHUB_WEB_LATEST_PATH}");
        let out = Command::new("/usr/bin/curl")
            .args([
                "-sS",
                "-I",
                "-L",
                "--max-time",
                "15",
                "-A",
                &ua,
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}\n%{url_effective}",
                &latest_url,
            ])
            .output()
            .map_err(|_| "无法初始化网络请求，请检查网络或代理设置".to_string())?;
        if !out.status.success() {
            return Err("连接 GitHub 失败，请检查网络或代理设置".into());
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let mut lines = raw.lines();
        let code = lines.next().unwrap_or("").trim().parse::<u32>().unwrap_or(0);
        let final_url = lines.next().unwrap_or("").trim();
        let tag = extract_tag_from_release_url(final_url).ok_or_else(|| {
            if code == 404 {
                "未找到已发布的版本，请稍后再试".to_string()
            } else {
                format!("检查更新失败（网页回退 HTTP {code}）")
            }
        })?;

        let fetch_text = |url: &str| -> Option<String> {
            let res = Command::new("/usr/bin/curl")
                .args(["-fsSL", "--max-time", "15", "-A", &ua, url])
                .output()
                .ok()?;
            if !res.status.success() {
                return None;
            }
            let bounded = &res.stdout[..res.stdout.len().min(MAX_WEB_BYTES)];
            Some(String::from_utf8_lossy(bounded).into_owned())
        };

        let assets_url = format!("https://{GITHUB_WEB_HOST}{GITHUB_WEB_EXPANDED_ASSETS_PREFIX}{tag}");
        let atom_url = format!("https://{GITHUB_WEB_HOST}{GITHUB_WEB_ATOM_PATH}");
        let assets_html = fetch_text(&assets_url);
        let atom_xml = fetch_text(&atom_url);
        build_web_release_result(
            current_version,
            &tag,
            assets_html.as_deref(),
            atom_xml.as_deref(),
        )
    }

    pub fn check_latest_release(current_version: &str) -> Result<UpdateCheckResult, String> {
        let url = format!("https://{GITHUB_API_HOST}{GITHUB_LATEST_PATH}");
        let out = Command::new("/usr/bin/curl")
            .args([
                "-sS",
                "-L",
                "--max-time",
                "15",
                "-H",
                "Accept: application/vnd.github+json",
                "-A",
                &format!("pocketAI/{current_version}"),
                "-w",
                "\n%{http_code}",
                &url,
            ])
            .output()
            .map_err(|_| "无法初始化网络请求，请检查网络或代理设置".to_string())?;
        if !out.status.success() {
            return Err("连接 GitHub 失败，请检查网络或代理设置".into());
        }
        let raw = String::from_utf8_lossy(&out.stdout);
        let (body_part, code_part) = match raw.rsplit_once('\n') {
            Some((b, c)) => (b, c.trim()),
            None => ("", raw.trim()),
        };
        let code = code_part.parse::<u32>().unwrap_or(0);
        if code == 403 || code == 429 || code >= 500 {
            return check_latest_release_via_web(current_version);
        }
        if !(200..300).contains(&code) {
            return Err(format!("检查更新失败（HTTP {code}）"));
        }
        let bounded = &body_part.as_bytes()[..body_part.len().min(MAX_API_BYTES)];
        parse_github_release(current_version, bounded)
    }

    pub fn download_update_asset<F>(
        url: &str,
        asset_name: &str,
        on_progress: F,
    ) -> Result<PathBuf, String>
    where
        F: Fn(u64, u64),
    {
        if !is_allowed_download_url(url) {
            return Err("不支持从非官方发行地址下载更新".into());
        }
        if !is_safe_asset_filename(asset_name) {
            return Err("安装包文件名无效".into());
        }
        let dir = std::env::temp_dir().join("pocketAI-updates");
        fs::create_dir_all(&dir).map_err(|_| "无法创建临时更新目录".to_string())?;
        let final_path = dir.join(asset_name);
        let part_path = dir.join(format!("{asset_name}.part"));
        let _ = fs::remove_file(&part_path);
        on_progress(0, 0);

        let status = Command::new("/usr/bin/curl")
            .args([
                "-fSL",
                "--max-time",
                "300",
                "--max-filesize",
                "209715200",
                "-o",
                &part_path.to_string_lossy(),
                url,
            ])
            .status()
            .map_err(|_| "启动下载失败，请检查网络".to_string())?;
        if !status.success() {
            let _ = fs::remove_file(&part_path);
            return Err("下载安装包失败，请检查网络或代理设置".into());
        }
        let meta = fs::metadata(&part_path).map_err(|_| "读取安装包失败".to_string())?;
        if meta.len() == 0 || meta.len() > MAX_ASSET_BYTES {
            let _ = fs::remove_file(&part_path);
            return Err("安装包体积异常，请重新下载".into());
        }
        on_progress(meta.len(), meta.len());
        let _ = fs::remove_file(&final_path);
        fs::rename(&part_path, &final_path).map_err(|_| "保存安装包失败".to_string())?;
        Ok(final_path)
    }

    pub fn launch_installer(path: &Path) -> Result<(), String> {
        Command::new("/usr/bin/open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("无法打开安装包：{e}"))?;
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;

    pub fn check_latest_release(_current_version: &str) -> Result<UpdateCheckResult, String> {
        Err("当前平台请直接前往 GitHub Releases 获取更新".into())
    }

    pub fn download_update_asset<F>(
        _url: &str,
        _asset_name: &str,
        _on_progress: F,
    ) -> Result<PathBuf, String>
    where
        F: Fn(u64, u64),
    {
        Err("当前平台请直接前往 GitHub Releases 下载安装包".into())
    }

    pub fn launch_installer(_path: &Path) -> Result<(), String> {
        Err("当前平台暂不支持自动启动安装程序".into())
    }
}

pub use platform::{check_latest_release, download_update_asset, launch_installer};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert!(is_newer_version("2.1.0", "v2.2.0"));
        assert!(is_newer_version("2.1.0", "2.1.1"));
        assert!(is_newer_version("2.1.9", "2.10.0"));
        assert!(!is_newer_version("2.1.0", "v2.1.0"));
        assert!(!is_newer_version("2.2.0", "v2.1.9"));
        assert!(!is_newer_version("2.1.0", "invalid"));
    }

    #[test]
    fn download_url_and_filename_allowlists_block_untrusted_inputs() {
        assert!(is_allowed_download_url(
            "https://github.com/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_x64-setup.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://evil.example.com/pocketAI_2.2.0_x64-setup.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/DOIT-Ben/pocketAI/releases/download/../../../../attacker/repo/releases/download/v1/evil.exe"
        ));
        #[cfg(target_os = "windows")]
        {
            assert!(is_safe_asset_filename("pocketAI_2.2.0_x64-setup.exe"));
            assert!(!is_safe_asset_filename("pocketAI_2.2.0_aarch64.dmg"));
        }
        #[cfg(target_os = "macos")]
        {
            assert!(is_safe_asset_filename("pocketAI_2.2.0_aarch64.dmg"));
            assert!(!is_safe_asset_filename("pocketAI_2.2.0_x64-setup.exe"));
        }
        assert!(!is_safe_asset_filename(" pocketAI_2.2.0_x64-setup.exe "));
        assert!(!is_safe_asset_filename("../evil.exe"));
        assert!(!is_safe_asset_filename("script.ps1"));
    }

    #[test]
    fn parse_github_release_picks_platform_asset_and_detects_update() {
        let raw = serde_json::json!({
            "tag_name": "v2.2.0",
            "html_url": "https://github.com/DOIT-Ben/pocketAI/releases/tag/v2.2.0",
            "body": "### What's New\n- Quickbar",
            "published_at": "2026-12-31T02:00:00Z",
            "assets": [
                {
                    "name": "pocketAI_2.2.0_x64-setup.exe",
                    "browser_download_url": "https://github.com/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_x64-setup.exe",
                    "size": 1500000
                },
                {
                    "name": "pocketAI_2.2.0_aarch64.dmg",
                    "browser_download_url": "https://github.com/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_aarch64.dmg",
                    "size": 4500000
                },
                {
                    "name": "pocketAI_2.2.0_x64.dmg",
                    "browser_download_url": "https://github.com/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_x64.dmg",
                    "size": 4600000
                }
            ]
        });
        let res = parse_github_release("2.1.0", raw.to_string().as_bytes()).unwrap();
        assert!(res.has_update);
        assert_eq!(res.latest_version, "2.2.0");
        assert_eq!(res.published_at, "2026-12-31");
        assert!(res.asset_name.is_some());
        assert!(res.asset_url.is_some());
    }

    #[test]
    fn extract_tag_from_release_url_validates_and_rejects_bad_paths() {
        assert_eq!(
            extract_tag_from_release_url("https://github.com/DOIT-Ben/pocketAI/releases/tag/v2.2.0"),
            Some("v2.2.0".to_string())
        );
        assert_eq!(
            extract_tag_from_release_url("/DOIT-Ben/pocketAI/releases/tag/v2.3.0-rc.1/?ref=1#top"),
            Some("v2.3.0-rc.1".to_string())
        );
        assert_eq!(
            extract_tag_from_release_url("https://github.com/DOIT-Ben/pocketAI/releases"),
            None
        );
        assert_eq!(
            extract_tag_from_release_url("https://github.com/DOIT-Ben/pocketAI/releases/tag/../../evil"),
            None
        );
        assert_eq!(
            extract_tag_from_release_url("https://evil.example.com/DOIT-Ben/pocketAI/releases/tag/v2.2.0"),
            None
        );
    }

    #[test]
    fn parse_expanded_assets_html_extracts_verified_assets_only() {
        let html = r#"
            <ul>
              <li><a href="/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_x64-setup.exe">setup</a></li>
              <li><a href="/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_x64-setup.exe">dup</a></li>
              <li><a href="/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_aarch64.dmg">mac</a></li>
              <li><a href="/DOIT-Ben/pocketAI/releases/download/v2.2.0/SHA256SUMS.txt">sums</a></li>
              <li><a href="/DOIT-Ben/pocketAI/releases/download/../../attacker/evil.exe">bad</a></li>
            </ul>
        "#;
        let assets = parse_expanded_assets_html(html);
        #[cfg(target_os = "windows")]
        {
            assert_eq!(assets.len(), 1);
            assert_eq!(assets[0].0, "pocketAI_2.2.0_x64-setup.exe");
            assert_eq!(
                assets[0].1,
                "https://github.com/DOIT-Ben/pocketAI/releases/download/v2.2.0/pocketAI_2.2.0_x64-setup.exe"
            );
        }
        #[cfg(target_os = "macos")]
        {
            assert_eq!(assets.len(), 1);
            assert_eq!(assets[0].0, "pocketAI_2.2.0_aarch64.dmg");
        }
    }

    #[test]
    fn parse_releases_atom_extracts_date_and_plain_notes() {
        let atom = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>tag:github.com,2008:Repository/1404008507/v2.2.0</id>
    <updated>2026-12-31T05:08:23Z</updated>
    <link rel="alternate" type="text/html" href="https://github.com/DOIT-Ben/pocketAI/releases/tag/v2.2.0"/>
    <content type="html">&lt;h1&gt;pocketAI v2.2.0&lt;/h1&gt;&lt;p&gt;支持划词 &amp;amp; 悬浮球&lt;/p&gt;</content>
  </entry>
</feed>"#;
        let (date, notes) = parse_releases_atom_for_tag(atom, "v2.2.0");
        assert_eq!(date, "2026-12-31");
        assert!(notes.contains("pocketAI v2.2.0"));
        assert!(notes.contains("支持划词 & 悬浮球"));
        assert!(!notes.contains("<h1>"));
    }

    #[test]
    fn build_web_release_result_detects_update_and_current() {
        let html = r#"<a href="/DOIT-Ben/pocketAI/releases/download/v2.3.0/pocketAI_2.3.0_x64-setup.exe">win</a>
                      <a href="/DOIT-Ben/pocketAI/releases/download/v2.3.0/pocketAI_2.3.0_aarch64.dmg">mac-arm</a>
                      <a href="/DOIT-Ben/pocketAI/releases/download/v2.3.0/pocketAI_2.3.0_x64.dmg">mac-x64</a>"#;
        let atom = r#"<feed><entry>
            <id>tag:github.com,2008:Repository/1/v2.3.0</id>
            <updated>2027-01-02T10:00:00Z</updated>
            <link href="https://github.com/DOIT-Ben/pocketAI/releases/tag/v2.3.0"/>
            <content type="html">&lt;p&gt;New release&lt;/p&gt;</content>
        </entry></feed>"#;
        let upd = build_web_release_result("2.2.0", "v2.3.0", Some(html), Some(atom)).unwrap();
        assert!(upd.has_update);
        assert_eq!(upd.latest_version, "2.3.0");
        assert_eq!(upd.published_at, "2027-01-02");
        assert_eq!(upd.release_notes, "New release");
        assert!(upd.asset_url.is_some());

        let cur = build_web_release_result("2.3.0", "v2.3.0", Some(html), Some(atom)).unwrap();
        assert!(!cur.has_update);

        // Portable .exe alone or wrong-arch .dmg must not be chosen as auto-update installer
        let wrong_only = r#"<a href="/DOIT-Ben/pocketAI/releases/download/v2.3.0/pocketAI.exe">portable</a>"#;
        let portable_only = build_web_release_result("2.2.0", "v2.3.0", Some(wrong_only), None).unwrap();
        assert!(portable_only.asset_name.is_none());
        assert!(portable_only.asset_url.is_none());

        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        {
            let arm_only = r#"<a href="/DOIT-Ben/pocketAI/releases/download/v2.3.0/pocketAI_2.3.0_aarch64.dmg">mac-arm</a>"#;
            let mismatched = build_web_release_result("2.2.0", "v2.3.0", Some(arm_only), None).unwrap();
            assert!(mismatched.asset_url.is_none());
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            let x64_only = r#"<a href="/DOIT-Ben/pocketAI/releases/download/v2.3.0/pocketAI_2.3.0_x64.dmg">mac-x64</a>"#;
            let mismatched = build_web_release_result("2.2.0", "v2.3.0", Some(x64_only), None).unwrap();
            assert!(mismatched.asset_url.is_none());
        }
    }

    #[test]
    #[ignore = "hits live GitHub over network"]
    fn live_check_latest_release_succeeds_under_rate_limit() {
        let cur = check_latest_release("2.2.1").expect("live check_latest_release(2.2.1) failed");
        println!(
            "LIVE 2.2.1 => latest={} has_update={} published={} asset={:?} notes_len={}",
            cur.latest_version,
            cur.has_update,
            cur.published_at,
            cur.asset_name,
            cur.release_notes.len()
        );
        assert!(parse_semver(&cur.latest_version).is_some());
        assert!(cur.asset_name.is_some());
        assert!(cur.asset_url.is_some());
        assert!(!cur.release_notes.is_empty());

        let old = check_latest_release("2.1.0").expect("live check_latest_release(2.1.0) failed");
        assert!(old.has_update);
    }
}
