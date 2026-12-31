//! GitHub Releases update checker, verified installer downloader, and privacy-safe diagnostics.
//! Zero extra HTTP crates: uses WinHTTP (with system proxy) on Windows and `/usr/bin/curl` on macOS.

use std::path::{Path, PathBuf};

use serde::Serialize;

pub const GITHUB_API_HOST: &str = "api.github.com";
pub const GITHUB_LATEST_PATH: &str = "/repos/DOIT-Ben/pocketAI/releases/latest";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/DOIT-Ben/pocketAI/releases";

const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    "https://github.com/DOIT-Ben/pocketAI/releases/download/",
    "https://objects.githubusercontent.com/",
    "https://release-assets.githubusercontent.com/",
];

const MAX_API_BYTES: usize = 256 * 1024;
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

    #[cfg(target_os = "windows")]
    {
        candidates
            .iter()
            .find(|(n, _, _)| n.to_ascii_lowercase().ends_with("_x64-setup.exe"))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(n, _, _)| n.to_ascii_lowercase().ends_with(".exe"))
            })
            .cloned()
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        candidates
            .iter()
            .find(|(n, _, _)| n.to_ascii_lowercase().ends_with("_aarch64.dmg"))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(n, _, _)| n.to_ascii_lowercase().ends_with(".dmg"))
            })
            .cloned()
    }

    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        candidates
            .iter()
            .find(|(n, _, _)| n.to_ascii_lowercase().ends_with("_x64.dmg"))
            .or_else(|| {
                candidates
                    .iter()
                    .find(|(n, _, _)| n.to_ascii_lowercase().ends_with(".dmg"))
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
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE,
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

            let host = HSTRING::from(GITHUB_API_HOST);
            let conn = Handle(WinHttpConnect(session.0, &host, 443, 0));
            if conn.0.is_null() {
                return Err("无法连接 GitHub，请检查网络或代理设置".into());
            }

            let verb = HSTRING::from("GET");
            let path = HSTRING::from(GITHUB_LATEST_PATH);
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

            let headers: Vec<u16> = "Accept: application/vnd.github+json\r\n"
                .encode_utf16()
                .collect();
            if WinHttpSendRequest(req.0, Some(&headers), None, 0, 0, 0).is_err() {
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
            if status_code == 403 || status_code == 429 {
                return Err("GitHub API 请求受限，请稍后再试或直接前往发行页".into());
            }
            if !(200..300).contains(&status_code) {
                return Err(format!("检查更新失败（HTTP {status_code}）"));
            }

            let mut body = Vec::new();
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(req.0, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let remaining = MAX_API_BYTES.saturating_sub(body.len());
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
        if code == 403 || code == 429 {
            return Err("GitHub API 请求受限，请稍后再试或直接前往发行页".into());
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
}
