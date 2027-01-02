use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::client_views::show_client;
use crate::layout::{
    active_webview_label, layout, on_window_thread, ACTION_BAR_OPEN, ACTIVE_SIDECAR,
};
use crate::settings_store::SelectionUiPayload;
use crate::companion_windows::show_main_now;
use crate::{actions, clients, lock, memory, placement, selection, AppState};

pub(crate) fn emit_selection_ui(
    app: &AppHandle,
    open: bool,
    status: impl Into<String>,
    is_error: bool,
    can_copy: bool,
    can_import: bool,
) {
    let state = app.state::<AppState>();
    let (action_id, has_context, include_context, sidecar_mode, source) = {
        let sel = lock(&state.selection);
        (
            sel.action_id.clone(),
            sel.context_text.as_deref().is_some_and(|c| !c.is_empty()),
            sel.include_context,
            sel.sidecar_mode,
            sel.source.clone(),
        )
    };
    let payload = SelectionUiPayload {
        open,
        action_id,
        status: status.into(),
        is_error,
        can_copy,
        can_import,
        has_context,
        include_context,
        sidecar_mode,
        source,
        actions: None,
    };
    let _ = app.emit_to("ui", "selection-state", payload);
}

pub(crate) fn close_actionbar_internal(app: &AppHandle, restore_client: bool) -> Result<(), String> {
    let was_open = ACTION_BAR_OPEN.swap(false, Ordering::SeqCst);
    let was_sidecar = ACTIVE_SIDECAR.swap(false, Ordering::SeqCst);
    {
        let state = app.state::<AppState>();
        let mut sel = lock(&state.selection);
        sel.version += 1;
        sel.selected_text = None;
        sel.context_text = None;
        sel.include_context = false;
        sel.custom_instruction = None;
        sel.custom_action_name = None;
        sel.sidecar_mode = false;
        sel.source = None;
        sel.last_owned_prompt = None;
        sel.last_prefix_instruction = None;
    }
    if was_sidecar && restore_client
        && let Some(w) = app.get_window("main")
    {
        let active_id = lock(&app.state::<AppState>().settings).client.clone();
        show_client(app, &w, &active_id)?;
    }
    if (was_open || was_sidecar)
        && let Some(w) = app.get_window("main")
    {
        layout(app, &w);
    }
    emit_selection_ui(app, false, "", false, false, false);
    Ok(())
}

pub(crate) fn trigger_capture_selection(app: &AppHandle) {
    let app = app.clone();
    let cursor_mon = placement::cursor_monitor(&app);
    tauri::async_runtime::spawn(async move {
        let outcome = selection::capture_from_foreground().await;
        present_selection(app, outcome, cursor_mon).await;
    });
}

pub(crate) async fn present_selection(
    app: AppHandle,
    outcome: selection::SelectionOutcome,
    cursor_mon: Option<placement::MonitorInfo>,
) {
    let version = {
        let state = app.state::<AppState>();
        let default_action = state.settings.lock().unwrap().default_action.clone();
        let resolved_action = state.actions.lock().unwrap().find(&default_action).id;
        let mut sel = state.selection.lock().unwrap();
        sel.version += 1;
        sel.selected_text = outcome.text.clone();
        sel.context_text = None;
        sel.include_context = false;
        sel.custom_instruction = None;
        sel.custom_action_name = None;
        sel.source = None;
        sel.action_id = resolved_action;
        sel.last_owned_prompt = None;
        sel.last_prefix_instruction = None;
        sel.version
    };

    if let Err(error) = on_window_thread(&app, move |owner| {
        if lock(&owner.state::<AppState>().selection).version != version {
            return Err("取词请求已被取代".into());
        }
        ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
        show_main_now(owner, cursor_mon);
        Ok(())
    }).await {
        eprintln!("pocketAI: {error}");
        return;
    }

    match outcome.text {
        Some(text) => {
            let chars = text.chars().count();
            let via = if outcome.method.is_empty() {
                String::new()
            } else {
                format!("（{}）", outcome.method)
            };
            emit_selection_ui(
                &app,
                true,
                format!("已取词 {chars} 字{via}，正在填入…"),
                false,
                false,
                false,
            );
            apply_selection_action_inner(app, version).await;
        }
        None => {
            let err = outcome
                .error
                .unwrap_or_else(|| "未能取到选中文字，可手动复制后导入。".into());
            emit_selection_ui(&app, true, err, true, false, true);
        }
    }
}

pub(crate) async fn apply_selection_action_inner(app: AppHandle, expected_version: u64) {
    let (
        text_opt,
        context_opt,
        include_context,
        custom_instruction,
        custom_action_name,
        sidecar_mode,
        action_def,
        prev_owned,
        prev_prefix,
        client_id,
    ) = {
        let state = app.state::<AppState>();
        let (
            selected_text,
            context_text,
            include_context,
            custom_instruction,
            custom_action_name,
            sidecar_mode,
            action_id,
            prev_owned,
            prev_prefix,
        ) = {
            let sel = lock(&state.selection);
            if sel.version != expected_version {
                return;
            }
            (
                sel.selected_text.clone(),
                sel.context_text.clone(),
                sel.include_context,
                sel.custom_instruction.clone(),
                sel.custom_action_name.clone(),
                sel.sidecar_mode,
                sel.action_id.clone(),
                sel.last_owned_prompt.clone(),
                sel.last_prefix_instruction.clone(),
            )
        };
        let action_def = lock(&state.actions).find(&action_id);
        let client_id = lock(&state.settings).client.clone();
        (
            selected_text,
            context_text,
            include_context,
            custom_instruction,
            custom_action_name,
            sidecar_mode,
            action_def,
            prev_owned,
            prev_prefix,
            client_id,
        )
    };

    let client = clients::find_or_default(&client_id);
    let label = active_webview_label(client.id);
    let Some(webview) = app.get_webview(&label) else {
        emit_selection_ui(&app, true, "页面尚未就绪，可点击「复制」", true, true, false);
        return;
    };

    if let Some(text) = text_opt {
        let action_name = custom_action_name
            .as_deref()
            .unwrap_or(&action_def.name);
        let instruction = custom_instruction
            .as_deref()
            .unwrap_or(&action_def.instruction);
        let prompt = actions::compose_prompt_with_context(
            action_name,
            instruction,
            &text,
            context_opt.as_deref(),
            include_context,
        );
        let script =
            clients::insert_prompt_script(client, &prompt, prev_owned.as_deref(), sidecar_mode);
        let char_count = text.chars().count();

        let mut result = String::from("failed");
        for attempt in 0..8 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if lock(&app.state::<AppState>().selection).version != expected_version {
                return;
            }
            match memory::eval_script_result(&webview, script.clone()).await {
                Ok(res) => {
                    result = res;
                    if result != "no-editor" {
                        break;
                    }
                }
                Err(_) => {
                    result = "failed".into();
                }
            }
        }

        if lock(&app.state::<AppState>().selection).version != expected_version {
            return;
        }

        match result.as_str() {
            "filled" => {
                {
                    let state = app.state::<AppState>();
                    let mut sel = lock(&state.selection);
                    if sel.version == expected_version {
                        sel.last_owned_prompt = Some(prompt);
                    }
                }
                let _ = webview.set_focus();
                let ctx_tag = if include_context && context_opt.is_some() {
                    "（含上下文）"
                } else {
                    ""
                };
                emit_selection_ui(
                    &app,
                    true,
                    format!("已填入 {char_count} 字{ctx_tag}，请确认后发送"),
                    false,
                    false,
                    false,
                );
            }
            "draft" => {
                emit_selection_ui(
                    &app,
                    true,
                    "输入框已有草稿，未覆盖；可清空后重试或复制",
                    true,
                    true,
                    false,
                );
            }
            "no-editor" | "ambiguous" | "wrong-host" => {
                emit_selection_ui(
                    &app,
                    true,
                    "请先登录并打开官网对话页，再点击动作填入",
                    true,
                    true,
                    false,
                );
            }
            _ => {
                emit_selection_ui(
                    &app,
                    true,
                    "未能确认填入，可点「复制请求」手动粘贴",
                    true,
                    true,
                    false,
                );
            }
        }
        return;
    }

    // Direct action-bar mode (no external selection): prepend/swap action instruction
    // while preserving 100% of any existing user text and never auto-sending.
    let script = clients::apply_action_prefix_script(
        client,
        &action_def.instruction,
        prev_prefix.as_deref(),
    );
    let result = match memory::eval_script_result(&webview, script).await {
        Ok(res) => res,
        Err(_) => "failed".into(),
    };
    if app.state::<AppState>().selection.lock().unwrap().version != expected_version {
        return;
    }
    match result.as_str() {
        "filled" => {
            {
                let state = app.state::<AppState>();
                let mut sel = state.selection.lock().unwrap();
                if sel.version == expected_version {
                    sel.last_prefix_instruction = Some(action_def.instruction.clone());
                }
            }
            let _ = webview.set_focus();
            emit_selection_ui(
                &app,
                true,
                format!("已套用「{}」提示词，请确认后发送", action_def.name),
                false,
                false,
                true,
            );
        }
        "no-editor" | "ambiguous" | "wrong-host" => {
            emit_selection_ui(
                &app,
                true,
                "请先登录并打开官网对话页，再点动作填入",
                true,
                true,
                true,
            );
        }
        _ => {
            emit_selection_ui(
                &app,
                true,
                "未能确认填入，可点「复制提示词」手动粘贴",
                true,
                true,
                true,
            );
        }
    }
}
