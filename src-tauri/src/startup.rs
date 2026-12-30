//! Launch-at-startup registration via Windows Startup folder shortcut (`pocketAI.lnk`).
//! Honors `POCKETAI_CONFIG_DIR` in isolated test runs so real startup entries are untouched.

use std::fs;
use std::path::{Path, PathBuf};

fn startup_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("POCKETAI_CONFIG_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("startup-isolated"));
        }
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|a| {
            PathBuf::from(a)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup")
        })
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("LaunchAgents"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

fn shortcut_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        startup_dir().map(|d| d.join("cloud.doitbenai.pocketai.plist"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        startup_dir().map(|d| d.join("pocketAI.lnk"))
    }
}

pub fn is_enabled() -> bool {
    shortcut_path().is_some_and(|p| p.is_file())
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let path = shortcut_path().ok_or_else(|| "无法定位系统启动目录。".to_string())?;
    if !enabled {
        if path.exists() {
            fs::remove_file(&path).map_err(|_| "移除开机自启动失败，请检查权限后重试。".to_string())?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|_| "未能定位当前程序路径。".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "无法创建启动目录。".to_string())?;
    }
    #[cfg(windows)]
    {
        create_shortcut_win(&path, &exe)
    }
    #[cfg(target_os = "macos")]
    {
        create_launch_agent_plist(&path, &exe)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = exe;
        Err("当前平台暂不支持开机自启动。".into())
    }
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn create_launch_agent_plist(plist_path: &Path, exe_path: &Path) -> Result<(), String> {
    let exe_escaped = xml_escape(&exe_path.to_string_lossy());
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
  <key>Label</key>\n\
  <string>cloud.doitbenai.pocketai</string>\n\
  <key>ProgramArguments</key>\n\
  <array>\n\
    <string>{exe_escaped}</string>\n\
    <string>--background</string>\n\
  </array>\n\
  <key>RunAtLoad</key>\n\
  <true/>\n\
</dict>\n\
</plist>\n"
    );
    fs::write(plist_path, content).map_err(|_| "写入开机自启动配置失败，请检查权限后重试。".to_string())
}

#[cfg(windows)]
fn create_shortcut_win(lnk_path: &Path, exe_path: &Path) -> Result<(), String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows_core::{Interface, HSTRING, PCWSTR};

    let lnk = lnk_path.to_path_buf();
    let exe = exe_path.to_path_buf();
    let handle = std::thread::spawn(move || -> Result<(), String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let res = (|| -> Result<(), String> {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                    .map_err(|_| "创建快捷方式组件失败。".to_string())?;
                let exe_h = HSTRING::from(exe.as_os_str());
                link.SetPath(PCWSTR(exe_h.as_ptr()))
                    .map_err(|_| "写入启动目标失败。".to_string())?;
                if let Some(dir) = exe.parent() {
                    let dir_h = HSTRING::from(dir.as_os_str());
                    let _ = link.SetWorkingDirectory(PCWSTR(dir_h.as_ptr()));
                }
                let args = HSTRING::from("--background");
                let _ = link.SetArguments(PCWSTR(args.as_ptr()));
                let desc = HSTRING::from("pocketAI：快捷键唤出 / 收起");
                let _ = link.SetDescription(PCWSTR(desc.as_ptr()));
                let persist: IPersistFile = link
                    .cast()
                    .map_err(|_| "保存快捷方式接口不可用。".to_string())?;
                let lnk_h = HSTRING::from(lnk.as_os_str());
                persist
                    .Save(PCWSTR(lnk_h.as_ptr()), true)
                    .map_err(|_| "保存开机自启动快捷方式失败。".to_string())?;
                Ok(())
            })();
            if need_uninit {
                CoUninitialize();
            }
            res
        }
    });
    handle
        .join()
        .map_err(|_| "创建开机自启动快捷方式线程异常。".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_startup_toggle_creates_and_removes_shortcut() {
        let dir = std::env::temp_dir().join("pocketai-startup-isolated-test");
        let _ = fs::remove_dir_all(&dir);
        // SAFETY: unit test runs isolated config dir check in single test scope
        unsafe {
            std::env::set_var("POCKETAI_CONFIG_DIR", &dir);
        }
        assert!(!is_enabled());
        set_enabled(true).unwrap();
        assert!(is_enabled());
        #[cfg(target_os = "macos")]
        let expected_name = "cloud.doitbenai.pocketai.plist";
        #[cfg(not(target_os = "macos"))]
        let expected_name = "pocketAI.lnk";
        assert!(dir.join("startup-isolated").join(expected_name).is_file());
        set_enabled(false).unwrap();
        assert!(!is_enabled());
        unsafe {
            std::env::remove_var("POCKETAI_CONFIG_DIR");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
