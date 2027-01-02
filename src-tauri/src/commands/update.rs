#[cfg(target_os = "windows")]
use std::time::Duration;

use tauri::{AppHandle, Emitter, State};

#[cfg(target_os = "windows")]
use crate::commands::misc::app_quit;
use crate::settings_store::save_settings;
use crate::{lock, updater, AppState};

#[tauri::command]
pub(crate) fn get_cached_update(state: State<AppState>) -> Option<updater::UpdateCheckResult> {
    lock(&state.latest_update).clone()
}

#[tauri::command]
pub(crate) async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<updater::UpdateCheckResult, String> {
    let version = app.package_info().version.to_string();
    let res = tokio::task::spawn_blocking(move || updater::check_latest_release(&version))
        .await
        .map_err(|_| "检查更新异常，请稍后重试".to_string())??;
    *lock(&state.latest_update) = Some(res.clone());
    if res.has_update {
        let _ = app.emit_to("ui", "update-available", &res);
        let _ = app.emit_to("settings", "update-available", &res);
    }
    Ok(res)
}

#[tauri::command]
pub(crate) async fn download_and_install_update(
    app: AppHandle,
    state: State<'_, AppState>,
    asset_url: String,
    asset_name: String,
) -> Result<String, String> {
    let verified = {
        let cached = lock(&state.latest_update);
        matches!(
            cached.as_ref(),
            Some(u)
                if u.asset_url.as_deref() == Some(asset_url.as_str())
                    && u.asset_name.as_deref() == Some(asset_name.as_str())
        )
    };
    if !verified {
        return Err("请先检查更新后再下载安装包".into());
    }
    let app_prog = app.clone();
    let path = tokio::task::spawn_blocking(move || {
        updater::download_update_asset(&asset_url, &asset_name, move |downloaded, total| {
            let percent = downloaded
                .saturating_mul(100)
                .checked_div(total)
                .map(|p| p.min(100) as u8)
                .unwrap_or(0);
            let _ = app_prog.emit_to(
                "settings",
                "update-download-progress",
                updater::UpdateDownloadProgress {
                    downloaded,
                    total,
                    percent,
                },
            );
        })
    })
    .await
    .map_err(|_| "下载线程异常".to_string())??;

    updater::launch_installer(&path)?;

    #[cfg(target_os = "windows")]
    {
        let app_exit = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            let owner = app_exit.clone();
            if app_exit.run_on_main_thread(move || app_quit(owner)).is_err() {
                eprintln!("pocketAI: 无法调度更新退出");
            }
        });
    }

    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub(crate) fn set_auto_check_updates(app: AppHandle, state: State<AppState>, enabled: bool) {
    let mut s = lock(&state.settings);
    s.auto_check_updates = enabled;
    save_settings(&app, &s);
}

#[tauri::command]
pub(crate) fn get_diagnostics_text(app: AppHandle, state: State<AppState>) -> String {
    let version = app.package_info().version.to_string();
    let s = lock(&state.settings).clone();
    let b = state.bridge.status_view();
    updater::build_diagnostics(
        &version,
        &s.theme,
        &s.window_mode,
        s.selection_popup_enabled,
        &s.selection_popup_mode,
        s.selection_excluded_apps.len(),
        b.running,
        b.port,
        &s.client,
    )
}
