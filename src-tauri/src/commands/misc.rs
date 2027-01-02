use std::fs;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

#[cfg(windows)]
use crate::keycap;
use crate::layout::flush_pending_bounds_save;
use crate::settings_store::{config_dir, save_settings};
use crate::{feedback, selbar, AppState};

#[derive(Serialize)]
pub(crate) struct FeedbackMeta {
    pub(crate) theme: String,
    pub(crate) version: String,
    pub(crate) contact: String,
    pub(crate) issues_url: String,
}

#[tauri::command]
pub(crate) fn get_feedback_meta(app: AppHandle, state: State<AppState>) -> FeedbackMeta {
    let s = state.settings.lock().unwrap();
    FeedbackMeta {
        theme: s.theme.clone(),
        version: app.package_info().version.to_string(),
        contact: s.feedback_contact.clone(),
        issues_url: feedback::GITHUB_ISSUES_URL.to_string(),
    }
}

#[tauri::command]
pub(crate) async fn submit_feedback(
    app: AppHandle,
    category: String,
    tags: Vec<String>,
    text: String,
    contact: String,
    images: Vec<feedback::FeedbackImage>,
) -> Result<feedback::SubmitFeedbackResult, String> {
    let version = app.package_info().version.to_string();
    let clean_contact = contact.trim().to_string();
    let expected_images = images.len();
    let receipt = tokio::task::spawn_blocking({
        let contact = clean_contact.clone();
        move || {
            let payload = feedback::build_payload(
                &version, &category, &tags, &text, Some(&contact), &images,
            )?;
            drop(images);
            feedback::submit_http_post(&payload, expected_images)
        }
    })
    .await
    .map_err(|_| "发送过程出现异常，请稍后重试".to_string())??;
    {
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        if s.feedback_contact != clean_contact {
            s.feedback_contact = clean_contact;
            save_settings(&app, &s);
        }
    }
    Ok(receipt)
}

#[tauri::command]
pub(crate) fn open_external_url(url: String) -> Result<(), String> {
    if !feedback::is_allowed_external_url(&url) {
        return Err("不支持打开该链接".into());
    }
    feedback::open_with_shell(&url)
}

#[tauri::command]
pub(crate) fn open_config_dir(app: AppHandle) -> Result<(), String> {
    let dir = config_dir(&app).ok_or_else(|| "无法定位配置目录".to_string())?;
    let _ = fs::create_dir_all(&dir);
    feedback::open_with_shell(&dir.to_string_lossy())
}

#[tauri::command]
pub(crate) fn app_quit(app: AppHandle) {
    flush_pending_bounds_save(&app);
    app.state::<AppState>().bridge.remove_runtime_state();
    selbar::shutdown();
    #[cfg(windows)]
    keycap::shutdown();
    app.exit(0);
}
