use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::actionbar::{
    apply_selection_action_inner, close_actionbar_internal, emit_selection_ui, present_selection,
};
use crate::layout::{layout, on_window_thread, ACTION_BAR_OPEN};
use crate::settings_store::{actions_path, save_settings};
use crate::{actions, lock, placement, selection, AppState};

#[tauri::command]
pub(crate) async fn select_action(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<(), String> {
    let version = {
        let resolved = state.actions.lock().unwrap().find(&id).id;
        {
            let mut s = state.settings.lock().unwrap();
            s.default_action = resolved.clone();
            save_settings(&app, &s);
        }
        let mut sel = state.selection.lock().unwrap();
        sel.action_id = resolved;
        sel.custom_instruction = None;
        sel.custom_action_name = None;
        sel.version += 1;
        sel.version
    };
    emit_selection_ui(&app, true, "正在切换动作…", false, false, false);
    apply_selection_action_inner(app, version).await;
    Ok(())
}

#[tauri::command]
pub(crate) async fn toggle_selection_context(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let (next, version, has_text) = {
        let mut sel = lock(&state.selection);
        if sel.context_text.as_deref().is_none_or(|c| c.is_empty()) {
            return Ok(false);
        }
        sel.include_context = !sel.include_context;
        sel.version += 1;
        (sel.include_context, sel.version, sel.selected_text.is_some())
    };
    emit_selection_ui(
        &app,
        true,
        if next { "已附带上下文，更新草稿…" } else { "已隐藏上下文，更新草稿…" },
        false,
        false,
        !has_text,
    );
    if has_text {
        apply_selection_action_inner(app, version).await;
    }
    Ok(next)
}

#[tauri::command]
pub(crate) async fn toggle_actionbar(app: AppHandle) -> Result<bool, String> {
    on_window_thread(&app, |owner| toggle_actionbar_now(owner.clone(), owner.state::<AppState>())).await
}

pub(crate) fn toggle_actionbar_now(app: AppHandle, state: State<AppState>) -> Result<bool, String> {
    if ACTION_BAR_OPEN.load(Ordering::SeqCst) {
        close_actionbar_internal(&app, true)?;
        return Ok(false);
    }
    ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
    let default_action = state.settings.lock().unwrap().default_action.clone();
    let resolved = state.actions.lock().unwrap().find(&default_action).id;
    {
        let mut sel = state.selection.lock().unwrap();
        sel.action_id = resolved;
        sel.last_prefix_instruction = None;
    }
    if let Some(w) = app.get_window("main") {
        layout(&app, &w);
    }
    emit_selection_ui(&app, true, "", false, false, true);
    Ok(true)
}

#[tauri::command]
pub(crate) async fn dismiss_actionbar(app: AppHandle) -> Result<(), String> {
    on_window_thread(&app, |owner| close_actionbar_internal(owner, true)).await
}

#[tauri::command]
pub(crate) fn copy_selection_prompt(state: State<AppState>) -> Result<(), String> {
    let (text_opt, context_opt, include_context, custom_ins, custom_name, action_def) = {
        let sel = lock(&state.selection);
        let action_def = lock(&state.actions).find(&sel.action_id);
        (
            sel.selected_text.clone(),
            sel.context_text.clone(),
            sel.include_context,
            sel.custom_instruction.clone(),
            sel.custom_action_name.clone(),
            action_def,
        )
    };
    let prompt = match text_opt {
        Some(text) => actions::compose_prompt_with_context(
            custom_name.as_deref().unwrap_or(&action_def.name),
            custom_ins.as_deref().unwrap_or(&action_def.instruction),
            &text,
            context_opt.as_deref(),
            include_context,
        ),
        None => custom_ins.unwrap_or(action_def.instruction),
    };
    selection::write_clipboard_text(&prompt)
}

#[tauri::command]
pub(crate) async fn import_clipboard_selection(app: AppHandle) {
    let cursor_mon = placement::cursor_monitor(&app);
    let outcome = selection::read_clipboard_text();
    present_selection(app, outcome, cursor_mon).await;
}

pub(crate) fn emit_actions_changed(app: &AppHandle, list: &[actions::ActionDef]) {
    let _ = app.emit_to("ui", "actions-changed", list);
    let _ = app.emit_to("quickbar", "actions-changed", list);
    let _ = app.emit_to("settings", "actions-changed", list);
}

#[tauri::command]
pub(crate) fn save_builtin_action(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    instruction: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.update_builtin(&id, &instruction)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}

#[tauri::command]
pub(crate) fn reset_builtin_action(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.reset_builtin(&id)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}

#[tauri::command]
pub(crate) fn upsert_custom_action(
    app: AppHandle,
    state: State<AppState>,
    id: Option<String>,
    name: String,
    instruction: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.upsert_custom(id.as_deref(), &name, &instruction)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}

#[tauri::command]
pub(crate) fn delete_custom_action(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.delete_custom(&id)?;
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}

#[tauri::command]
pub(crate) fn reorder_actions(
    app: AppHandle,
    state: State<AppState>,
    ids: Vec<String>,
) -> Result<Vec<actions::ActionDef>, String> {
    let path = actions_path(&app).ok_or_else(|| "无法定位配置目录。".to_string())?;
    let mut catalog = state.actions.lock().unwrap();
    let mut next = catalog.clone();
    next.reorder(&ids);
    next.save(&path)?;
    *catalog = next;
    let list = catalog.list();
    drop(catalog);
    emit_actions_changed(&app, &list);
    Ok(list)
}
