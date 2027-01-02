use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

use crate::actionbar::{apply_selection_action_inner, emit_selection_ui};
use crate::client_views::activate_client;
use crate::layout::{client_index, on_window_thread, ACTION_BAR_OPEN};
use crate::companion_windows::show_main_now;
use crate::{bridge, clients, lock, memory, placement, AppState};

pub(crate) async fn handle_bridge_ask(app: AppHandle, req: bridge::BridgeAskRequest) -> Result<serde_json::Value, String> {
    let state = app.state::<AppState>();
    let target_client_id = {
        let s = lock(&state.settings);
        req.client
            .as_deref()
            .and_then(clients::find)
            .map(|c| c.id.to_string())
            .unwrap_or_else(|| s.client.clone())
    };
    let target_def = clients::find_or_default(&target_client_id);
    let open_url = match req.open_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(u) => {
            if !bridge::is_same_client_origin(target_def, u) {
                return Err("open_url 必须与目标客户端官网同源".into());
            }
            Some(u.to_string())
        }
        None => None,
    };
    let action_id = {
        let default_act = lock(&state.settings).default_action.clone();
        let wanted = req.action.as_deref().unwrap_or(&default_act);
        lock(&state.actions).find(wanted).id
    };
    let use_sidecar = open_url.is_some() || matches!(req.session_mode.as_str(), "sidecar" | "new");
    let fresh_sidecar = req.session_mode == "new";
    let include_context = req.include_context && req.context.is_some();

    let version = {
        let mut sel = lock(&state.selection);
        sel.version += 1;
        sel.selected_text = if open_url.is_some() || req.text.is_empty() {
            None
        } else {
            Some(req.text.clone())
        };
        sel.context_text = req.context.clone();
        sel.include_context = include_context;
        sel.custom_instruction = req.instruction.clone();
        sel.custom_action_name = req.instruction.as_ref().map(|_| "随手问".to_string());
        sel.sidecar_mode = use_sidecar;
        sel.source = req.source.clone();
        sel.action_id = action_id.clone();
        sel.last_owned_prompt = None;
        sel.last_prefix_instruction = None;
        sel.version
    };

    let cursor_mon = placement::cursor_monitor(&app);
    let cid = target_client_id.clone();
    let url = open_url.clone();
    on_window_thread(&app, move |owner| {
        if lock(&owner.state::<AppState>().selection).version != version {
            return Err("请求已被新操作取消".into());
        }
        ACTION_BAR_OPEN.store(true, Ordering::SeqCst);
        activate_client(owner, &cid, use_sidecar, fresh_sidecar, url.as_deref())?;
        show_main_now(owner, cursor_mon);
        Ok(())
    }).await?;

    if let Some(url_opened) = open_url {
        emit_selection_ui(&app, true, "已打开对话，可继续追问", false, false, false);
        return Ok(json!({
            "ok": true,
            "client": target_client_id,
            "session_mode": "sidecar",
            "open_url": url_opened,
            "status": "opened"
        }));
    }

    let chars = req.text.chars().count();
    let mode_tag = if use_sidecar { "独立槽" } else { "当前对话" };
    emit_selection_ui(
        &app,
        true,
        format!("已接入 {chars} 字（{mode_tag}），正在填入…"),
        false,
        false,
        false,
    );

    let app_apply = app.clone();
    tauri::async_runtime::spawn(async move {
        apply_selection_action_inner(app_apply, version).await;
    });

    Ok(json!({
        "ok": true,
        "client": target_client_id,
        "action_id": action_id,
        "session_mode": req.session_mode,
        "include_context": include_context,
        "has_context": req.context.is_some(),
        "status": "dispatched"
    }))
}

pub(crate) async fn open_predict_window_inner(
    app: &AppHandle,
    client_id: &str,
    visible: bool,
) -> Result<(String, bool), String> {
    let target = clients::find_or_default(client_id);
    let state = app.state::<AppState>();
    // Only async callers acquire this gate. No UI thread waits on a lock.
    let _creation = state.prediction_creation[client_index(target.id)].lock().await;
    let label = format!("bridge-predict-{}", target.id);
    if let Some(w) = app.get_webview_window(&label) {
        if visible {
            let _ = w.set_skip_taskbar(false);
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        return Ok((label, false));
    }
    let theme_mode = lock(&state.settings).theme.clone();
    let url = Url::parse(target.home).map_err(|e| e.to_string())?;
    let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title(format!("pocketAI 网页算力 · {}", target.name))
        .inner_size(520.0, 720.0)
        .visible(visible)
        .skip_taskbar(!visible)
        .center()
        .build()
        .map_err(|e| e.to_string())?;
    let _ = w.set_theme(crate::settings_store::theme_of(&theme_mode));
    if visible {
        let _ = w.set_focus();
    }
    Ok((label, true))
}

pub(crate) async fn run_web_query(
    app: AppHandle,
    client_id: String,
    prompt: String,
    my_gen: u64,
) -> Result<bridge::WebQueryOutcome, String> {
    let target = clients::find_or_default(&client_id);
    let slot_idx = bridge::BridgeShared::client_slot_index(target.id);
    let is_stale = || app.state::<AppState>().bridge.current_client_gen(slot_idx) != my_gen;
    if is_stale() {
        return Err("请求已被新操作取消".into());
    }
    let (label, freshly_created) = open_predict_window_inner(&app, target.id, false).await?;
    let Some(webview) = app.get_webview(&label) else {
        return Err("网页算力窗口不可用".into());
    };
    memory::resume(&webview);
    memory::set_memory_low(&webview, false);

    // Guarantee a fresh clean chat thread when reusing an existing worker window
    // that previously navigated into a conversation URL (e.g. /a/chat/s/...).
    if !freshly_created {
        let on_home = webview
            .url()
            .ok()
            .is_some_and(|u| u.as_str().trim_end_matches('/') == target.home.trim_end_matches('/'));
        if !on_home
            && let Ok(url) = Url::parse(target.home)
        {
            let _ = webview.navigate(url);
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    } else {
        tokio::time::sleep(Duration::from_millis(120)).await;
    }

    let fill_script = clients::web_query_fill_script(target, &prompt);
    let mut before_count = 0usize;
    let mut before_text = String::new();
    let mut filled = false;
    for attempt in 0..36 {
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        if attempt > 0 {
            let delay_ms = if attempt <= 5 {
                80
            } else if attempt <= 15 {
                180
            } else {
                320
            };
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
        if let Ok(raw) = memory::eval_script_result(&webview, fill_script.clone()).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            match v.get("status").and_then(|s| s.as_str()).unwrap_or("") {
                "needs-auth" => {
                    return Ok(bridge::WebQueryOutcome {
                        text: String::new(),
                        conversation_url: None,
                        needs_user_action: Some("login_or_verify".into()),
                        hint: Some(format!("需要登录 {}", target.name)),
                    });
                }
                "filled" => {
                    before_count = v.get("before").and_then(|n| n.as_u64()).unwrap_or(0) as usize;
                    before_text = v
                        .get("before_text")
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    filled = true;
                    break;
                }
                _ => {}
            }
        }
    }
    if !filled {
        return Err(format!("{} 尚未就绪，请检查网络或打开登录窗口", target.name));
    }

    // Give React one micro-turn to process the input event and enable the Send button.
    tokio::time::sleep(Duration::from_millis(65)).await;
    if is_stale() {
        return Err("请求已被新操作取消".into());
    }
    let submit_script = clients::web_query_submit_script(target);
    let mut submitted = false;
    for attempt in 0..4 {
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(110)).await;
        }
        if let Ok(raw) = memory::eval_script_result(&webview, submit_script.clone()).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            match v.get("status").and_then(|s| s.as_str()).unwrap_or("") {
                "needs-auth" => {
                    return Ok(bridge::WebQueryOutcome {
                        text: String::new(),
                        conversation_url: None,
                        needs_user_action: Some("login_or_verify".into()),
                        hint: Some(format!("需要登录 {}", target.name)),
                    });
                }
                "sent" => {
                    submitted = true;
                    break;
                }
                _ => {}
            }
        }
    }
    if !submitted {
        return Err(format!("未能向 {} 触发发送", target.name));
    }

    let poll_script = clients::web_query_poll_script(target, before_count, &before_text);
    let mut stable_ticks = 0u8;
    let mut last_text = String::new();
    let prompt_trim = prompt.trim();
    for tick in 0..200 {
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        let poll_ms = if tick < 80 { 110 } else { 220 };
        tokio::time::sleep(Duration::from_millis(poll_ms)).await;
        if is_stale() {
            return Err("请求已被新操作取消".into());
        }
        if let Ok(raw) = memory::eval_script_result(&webview, poll_script.clone()).await
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw)
        {
            let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
            if status == "needs-auth" {
                return Ok(bridge::WebQueryOutcome {
                    text: String::new(),
                    conversation_url: None,
                    needs_user_action: Some("login_or_verify".into()),
                    hint: Some(format!("需要登录或验证 {}", target.name)),
                });
            }
            let txt = v
                .get("text")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if txt.is_empty() || txt == prompt_trim {
                if tick >= 105 && last_text.is_empty() {
                    break;
                }
                continue;
            }
            if status == "done" {
                if txt == last_text {
                    stable_ticks += 1;
                } else {
                    last_text = txt;
                    stable_ticks = 1;
                }
                if stable_ticks >= 2 {
                    break;
                }
            } else {
                last_text = txt;
                stable_ticks = 0;
            }
        } else if tick >= 105 && last_text.is_empty() {
            break;
        }
    }

    let conversation_url = webview
        .url()
        .ok()
        .map(|u| u.to_string())
        .filter(|u| {
            bridge::is_same_client_origin(target, u)
                && u.trim_end_matches('/') != target.home.trim_end_matches('/')
        });

    // Generation-guarded background pre-warm: ONLY navigate back to home or lower memory
    // if no newer query for this client has started since `my_gen`!
    let app_bg = app.clone();
    let label_bg = label.clone();
    let home_bg = target.home.to_string();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        if app_bg.state::<AppState>().bridge.current_client_gen(slot_idx) != my_gen {
            return;
        }
        if let Some(wv) = app_bg.get_webview(&label_bg) {
            if let Ok(url) = Url::parse(&home_bg) {
                let _ = wv.navigate(url);
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
            if app_bg.state::<AppState>().bridge.current_client_gen(slot_idx) != my_gen {
                return;
            }
            if let Some(wv2) = app_bg.get_webview(&label_bg) {
                memory::set_memory_low(&wv2, true);
            }
        }
    });

    if last_text.is_empty() {
        return Err(format!("等待 {} 响应超时", target.name));
    }
    Ok(bridge::WebQueryOutcome {
        text: last_text,
        conversation_url,
        needs_user_action: None,
        hint: None,
    })
}

pub(crate) fn dispatch_bridge_uri(app: AppHandle, uri: String) {
    if let Ok(req) = bridge::parse_bridge_uri(&uri) {
        tauri::async_runtime::spawn(async move {
            if handle_bridge_ask(app, req).await.is_err() {
                eprintln!("pocketAI: 无法处理桥接请求");
            }
        });
    }
}

pub(crate) struct TauriBridgeHandler {
    pub(crate) app: AppHandle,
}

impl bridge::BridgeHandler for TauriBridgeHandler {
    fn version(&self) -> String {
        self.app.package_info().version.to_string()
    }

    fn actions_payload(&self) -> serde_json::Value {
        let state = self.app.state::<AppState>();
        let (active_client, default_action) = {
            let s = lock(&state.settings);
            (s.client.clone(), s.default_action.clone())
        };
        let actions = lock(&state.actions).list();
        let clients: Vec<serde_json::Value> = clients::ALL
            .iter()
            .map(|c| json!({ "id": c.id, "name": c.name }))
            .collect();
        json!({
            "ok": true,
            "active_client": active_client,
            "default_action": default_action,
            "clients": clients,
            "actions": actions
        })
    }

    fn resolve_action_instruction(
        &self,
        action: Option<&str>,
        custom_instruction: Option<&str>,
    ) -> String {
        if let Some(ins) = custom_instruction.map(str::trim).filter(|s| !s.is_empty()) {
            return ins.to_string();
        }
        let state = self.app.state::<AppState>();
        let wanted = action.unwrap_or("question");
        lock(&state.actions).find(wanted).instruction
    }

    fn handle_ask(&self, req: bridge::BridgeAskRequest) -> bridge::BoxFuture<Result<serde_json::Value, String>> {
        let app = self.app.clone();
        Box::pin(async move { handle_bridge_ask(app, req).await })
    }

    fn handle_web_query(
        &self,
        client: String,
        prompt: String,
        expected_gen: u64,
    ) -> bridge::BoxFuture<Result<bridge::WebQueryOutcome, String>> {
        let app = self.app.clone();
        Box::pin(async move { run_web_query(app, client, prompt, expected_gen).await })
    }

    fn open_predict_window(&self, client: String) -> Result<(), String> {
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = open_predict_window_inner(&app, &client, true).await {
                eprintln!("pocketAI: {error}");
            }
        });
        Ok(())
    }
}
