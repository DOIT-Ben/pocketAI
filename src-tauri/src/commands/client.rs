use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager, State};

use crate::actionbar::{close_actionbar_internal, emit_selection_ui};
use crate::bridge_handlers::open_predict_window_inner;
use crate::client_views::{activate_client, show_client, show_sidecar};
use crate::layout::{
    active_webview_label, layout, on_window_thread, schedule_focus_composer, ACTION_BAR_OPEN,
    ACTIVE_SIDECAR,
};
use crate::{bridge, clients, lock, AppState};

#[tauri::command]
pub(crate) async fn set_client(app: AppHandle, id: String) -> Result<(), String> {
    on_window_thread(&app, move |owner| {
        clients::find(&id).ok_or("未知客户端")?;
        close_actionbar_internal(owner, false)?;
        activate_client(owner, &id, false, false, None)?;
        schedule_focus_composer(owner, id);
        Ok(())
    }).await
}

#[tauri::command]
pub(crate) fn reload_client(app: AppHandle, state: State<AppState>) {
    let id = lock(&state.settings).client.clone();
    let label = active_webview_label(&id);
    if let Some(v) = app.get_webview(&label) {
        let _ = v.reload();
    }
}

#[tauri::command]
pub(crate) async fn exit_sidecar_mode(app: AppHandle) -> Result<(), String> {
    on_window_thread(&app, |owner| exit_sidecar_mode_now(owner.clone(), owner.state::<AppState>())).await
}

pub(crate) fn exit_sidecar_mode_now(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    ACTIVE_SIDECAR.store(false, Ordering::SeqCst);
    {
        let mut sel = lock(&state.selection);
        sel.sidecar_mode = false;
    }
    if let Some(w) = app.get_window("main") {
        let active_id = lock(&state.settings).client.clone();
        show_client(&app, &w, &active_id)?;
        layout(&app, &w);
    }
    emit_selection_ui(&app, ACTION_BAR_OPEN.load(Ordering::SeqCst), "已切回主对话", false, false, true);
    Ok(())
}

#[tauri::command]
pub(crate) async fn reset_sidecar_session(app: AppHandle) -> Result<(), String> {
    on_window_thread(&app, |owner| reset_sidecar_session_now(owner.clone(), owner.state::<AppState>())).await
}

pub(crate) fn reset_sidecar_session_now(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let active_id = lock(&state.settings).client.clone();
    if let Some(w) = app.get_window("main") {
        show_sidecar(&app, &w, &active_id, true, None)?;
        layout(&app, &w);
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn get_bridge_status(state: State<AppState>) -> bridge::BridgeStatusView {
    state.bridge.status_view()
}

#[tauri::command]
pub(crate) fn set_bridge_enabled(app: AppHandle, state: State<AppState>, enabled: bool) -> Result<bridge::BridgeStatusView, String> {
    state.bridge.update_config(Some(&app.package_info().version.to_string()), |c| c.enabled = enabled)?;
    Ok(state.bridge.status_view())
}

#[tauri::command]
pub(crate) fn reset_bridge_token(app: AppHandle, state: State<AppState>) -> Result<bridge::BridgeStatusView, String> {
    state.bridge.update_config(Some(&app.package_info().version.to_string()), |c| c.token = bridge::generate_token())?;
    Ok(state.bridge.status_view())
}

#[tauri::command]
pub(crate) fn set_bridge_silent_complete(state: State<AppState>, enabled: bool) -> Result<bridge::BridgeStatusView, String> {
    state.bridge.update_config(None, |c| c.allow_silent_complete = enabled)?;
    Ok(state.bridge.status_view())
}

#[tauri::command]
pub(crate) fn set_bridge_ollama(
    state: State<AppState>,
    url: String,
    model: String,
) -> Result<bridge::BridgeStatusView, String> {
    let clean_url = if url.trim().is_empty() {
        bridge::DEFAULT_OLLAMA_URL.to_string()
    } else {
        let _ = bridge::parse_loopback_base_url(&url)?;
        url.trim().trim_end_matches('/').to_string()
    };
    let clean_model = model.trim().chars().take(128).collect::<String>();
    state.bridge.update_config(None, |c| {
        c.ollama_url = clean_url;
        c.ollama_model = clean_model;
    })?;
    Ok(state.bridge.status_view())
}

#[tauri::command]
pub(crate) async fn probe_ollama(url: String) -> Result<Vec<String>, String> {
    let target = if url.trim().is_empty() {
        bridge::DEFAULT_OLLAMA_URL
    } else {
        url.trim()
    };
    bridge::ollama_list_models(target).await
}

#[tauri::command]
pub(crate) async fn open_predict_window(app: AppHandle, client: Option<String>) -> Result<(), String> {
    let id = client.unwrap_or_else(|| "deepseek".into());
    open_predict_window_inner(&app, &id, true).await.map(|_| ())
}
