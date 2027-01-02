//! Zero-bloat loopback HTTP/1.1 server (`127.0.0.1`) with strict RFC framing,
//! DNS-rebinding protection, CORS allowlist, and constant-time Bearer auth.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use super::predict::{process_complete, process_quick_answer};
use super::{
    BridgeAskRequest, BridgeCompleteRequest, BridgeHandler, BridgeQuickAnswerRequest, BridgeShared,
    MAX_BODY_BYTES, MAX_CONTEXT_CHARS, MAX_INSTRUCTION_CHARS, MAX_TEXT_CHARS, constant_time_eq,
    is_allowed_cors_origin, is_valid_loopback_host,
};
// -------------------------------------------------- Loopback HTTP/1.1 Server

pub(super) struct ParsedHttpRequest {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) host: Option<String>,
    pub(super) origin: Option<String>,
    pub(super) authorization: Option<String>,
    pub(super) x_pocketai_token: Option<String>,
    pub(super) body: Vec<u8>,
}

pub(super) async fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttpRequest, (u16, &'static str)> {
    tokio::time::timeout(Duration::from_secs(5), read_http_frame(stream))
        .await
        .map_err(|_| (408, "request_timeout"))?
}

async fn read_http_frame(stream: &mut TcpStream) -> Result<ParsedHttpRequest, (u16, &'static str)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if buf.len() >= 32 * 1024 {
            return Err((431, "headers_too_large"));
        }
        let n = stream.read(&mut chunk).await.map_err(|_| (400, "read_error"))?;
        if n == 0 {
            return Err((400, "empty_request"));
        }
        // Only three old bytes can participate in a split delimiter.
        let start = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(offset) = buf[start..].windows(4).position(|w| w == b"\r\n\r\n") {
            let pos = start + offset;
            if pos + 4 > 32 * 1024 {
                return Err((431, "headers_too_large"));
            }
            break pos;
        }
    };

    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let req_line = lines.next().ok_or((400, "bad_request_line"))?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().ok_or((400, "missing_method"))?.to_string();
    let raw_target = parts.next().ok_or((400, "missing_target"))?;
    let path = raw_target.split('?').next().unwrap_or(raw_target).to_string();

    let mut host: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut authorization: Option<String> = None;
    let mut x_pocketai_token: Option<String> = None;
    let mut seen_content_len = false;
    let mut content_len = 0;

    for line in lines {
        let (name, value) = line.split_once(':').ok_or((400, "bad_header"))?;
        if name.is_empty() || name.trim() != name {
            return Err((400, "bad_header"));
        }
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err((400, "ambiguous_header"));
        }
        if name.eq_ignore_ascii_case("host") {
            if host.is_some() {
                return Err((400, "ambiguous_header"));
            }
            host = Some(value.trim().to_string());
        } else if name.eq_ignore_ascii_case("content-length") {
            if seen_content_len {
                return Err((400, "ambiguous_header"));
            }
            seen_content_len = true;
            // Allow the normal single separator after ':', never trim a signed
            // or whitespace-padded value into a different framing decision.
            let digits = value.strip_prefix(' ').unwrap_or(value);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err((400, "bad_content_length"));
            }
            content_len = digits.parse::<usize>().map_err(|_| (400, "bad_content_length"))?;
        } else if name.eq_ignore_ascii_case("origin") {
            origin = Some(value.trim().to_string());
        } else if name.eq_ignore_ascii_case("authorization") {
            authorization = Some(value.trim().to_string());
        } else if name.eq_ignore_ascii_case("x-pocketai-token") {
            x_pocketai_token = Some(value.trim().to_string());
        }
    }

    if content_len > MAX_BODY_BYTES {
        return Err((413, "payload_too_large"));
    }

    let initial = &buf[header_end + 4..];
    let received = initial.len().min(content_len);
    let mut body = Vec::with_capacity(content_len);
    body.extend_from_slice(&initial[..received]);
    if received < content_len {
        body.resize(content_len, 0);
        stream.read_exact(&mut body[received..]).await.map_err(|_| (400, "body_read_error"))?;
    }

    Ok(ParsedHttpRequest {
        method,
        path,
        host,
        origin,
        authorization,
        x_pocketai_token,
        body,
    })
}

async fn write_raw_json_response(
    stream: &mut TcpStream,
    status: u16,
    cors_origin: Option<&str>,
    payload: &str,
) {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nVary: Origin\r\nConnection: close\r\n",
        payload.len()
    );
    if let Some(origin) = cors_origin {
        head.push_str(&format!(
            "Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-PocketAI-Token\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Max-Age: 600\r\n"
        ));
    }
    head.push_str("\r\n");
    if payload.len() <= 4096 {
        head.push_str(payload);
        let _ = stream.write_all(head.as_bytes()).await;
    } else {
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(payload.as_bytes()).await;
    }
    let _ = stream.shutdown().await;
}

pub(super) async fn write_json_response(
    stream: &mut TcpStream,
    status: u16,
    cors_origin: Option<&str>,
    body: &Value,
) {
    if status == 204 {
        write_raw_json_response(stream, status, cors_origin, "").await;
    } else {
        let payload = body.to_string();
        write_raw_json_response(stream, status, cors_origin, &payload).await;
    }
}

fn extract_auth_token(req: &ParsedHttpRequest) -> Option<&str> {
    if let Some(auth) = req.authorization.as_deref()
        && let Some(rest) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer "))
    {
        return Some(rest.trim());
    }
    req.x_pocketai_token.as_deref()
}

const STATIC_CLIENTS_JSON: &str = r#"[{"id":"deepseek","name":"DeepSeek"},{"id":"doubao","name":"豆包"},{"id":"qianwen","name":"千问"},{"id":"kimi","name":"Kimi"}]"#;

async fn handle_connection(
    mut stream: TcpStream,
    shared: Arc<BridgeShared>,
    handler: Arc<dyn BridgeHandler>,
) {
    let req = match read_http_request(&mut stream).await {
        Ok(r) => r,
        Err((code, msg)) => {
            write_json_response(&mut stream, code, None, &json!({ "ok": false, "error": msg }))
                .await;
            return;
        }
    };

    let host = req.host.as_deref().unwrap_or("");
    if !is_valid_loopback_host(host) {
        write_json_response(
            &mut stream,
            403,
            None,
            &json!({ "ok": false, "error": "dns_rebinding_blocked" }),
        )
        .await;
        return;
    }

    let origin_hdr = req.origin.as_deref();
    let cors_origin = origin_hdr.filter(|o| is_allowed_cors_origin(o));
    if origin_hdr.is_some() && cors_origin.is_none() {
        write_json_response(
            &mut stream,
            403,
            None,
            &json!({ "ok": false, "error": "origin_not_allowed" }),
        )
        .await;
        return;
    }

    if req.method.eq_ignore_ascii_case("OPTIONS") {
        write_json_response(&mut stream, 204, cors_origin, &Value::Null).await;
        return;
    }

    let cfg = shared.snapshot_config();
    if !cfg.enabled {
        write_json_response(
            &mut stream,
            503,
            cors_origin,
            &json!({ "ok": false, "error": "bridge_disabled" }),
        )
        .await;
        return;
    }

    if req.method == "GET" && req.path == "/v1/bridge/health" {
        let port = shared.bound_port.load(Ordering::SeqCst);
        let version_json =
            serde_json::to_string(&handler.version()).unwrap_or_else(|_| "\"\"".to_string());
        let ollama_configured = !cfg.ollama_model.trim().is_empty();
        let payload = format!(
            r#"{{"ok":true,"app":"pocketAI","version":{version_json},"bridge_enabled":{},"port":{port},"silent_complete_enabled":{},"ollama_configured":{ollama_configured},"clients":{STATIC_CLIENTS_JSON}}}"#,
            cfg.enabled, cfg.allow_silent_complete
        );
        write_raw_json_response(&mut stream, 200, cors_origin, &payload).await;
        return;
    }

    let provided = extract_auth_token(&req).unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), cfg.token.as_bytes()) {
        write_json_response(
            &mut stream,
            401,
            cors_origin,
            &json!({ "ok": false, "error": "unauthorized" }),
        )
        .await;
        return;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/bridge/actions") => {
            write_json_response(&mut stream, 200, cors_origin, &handler.actions_payload()).await;
        }
        ("POST", "/v1/bridge/ask") => {
            let parsed: BridgeAskRequest = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(_) => {
                    write_json_response(
                        &mut stream,
                        400,
                        cors_origin,
                        &json!({ "ok": false, "error": "invalid_json" }),
                    )
                    .await;
                    return;
                }
            };
            let clean_text = parsed.text.trim().to_string();
            let clean_open_url = parsed
                .open_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            if clean_text.is_empty() && clean_open_url.is_none() {
                write_json_response(
                    &mut stream,
                    400,
                    cors_origin,
                    &json!({ "ok": false, "error": "text_required" }),
                )
                .await;
                return;
            }
            if clean_text.chars().count() > MAX_TEXT_CHARS {
                write_json_response(
                    &mut stream,
                    400,
                    cors_origin,
                    &json!({ "ok": false, "error": "text_too_long" }),
                )
                .await;
                return;
            }
            let mut clean = parsed;
            clean.text = clean_text;
            clean.open_url = clean_open_url;
            clean.context = clean.context.and_then(|c| {
                let t = c.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.chars().take(MAX_CONTEXT_CHARS).collect())
                }
            });
            clean.instruction = clean.instruction.and_then(|ins| {
                let t = ins.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.chars().take(MAX_INSTRUCTION_CHARS).collect())
                }
            });
            if !matches!(clean.session_mode.as_str(), "sidecar" | "current" | "new") {
                clean.session_mode = "sidecar".to_string();
            }
            match handler.handle_ask(clean).await {
                Ok(payload) => write_json_response(&mut stream, 200, cors_origin, &payload).await,
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        cors_origin,
                        &json!({ "ok": false, "error": e }),
                    )
                    .await;
                }
            }
        }
        ("POST", "/v1/bridge/complete") => {
            let parsed: BridgeCompleteRequest = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(_) => {
                    write_json_response(
                        &mut stream,
                        400,
                        cors_origin,
                        &json!({ "ok": false, "error": "invalid_json" }),
                    )
                    .await;
                    return;
                }
            };
            let resp = process_complete(&shared, &handler, parsed).await;
            let val = serde_json::to_value(resp).unwrap_or_else(|_| json!({ "ok": false }));
            write_json_response(&mut stream, 200, cors_origin, &val).await;
        }
        ("POST", "/v1/bridge/quick-answer") => {
            let parsed: BridgeQuickAnswerRequest = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(_) => {
                    write_json_response(
                        &mut stream,
                        400,
                        cors_origin,
                        &json!({ "ok": false, "error": "invalid_json" }),
                    )
                    .await;
                    return;
                }
            };
            let clean_text = parsed.text.trim().to_string();
            if clean_text.is_empty() {
                write_json_response(
                    &mut stream,
                    400,
                    cors_origin,
                    &json!({ "ok": false, "error": "text_required" }),
                )
                .await;
                return;
            }
            if clean_text.chars().count() > MAX_TEXT_CHARS {
                write_json_response(
                    &mut stream,
                    400,
                    cors_origin,
                    &json!({ "ok": false, "error": "text_too_long" }),
                )
                .await;
                return;
            }
            let mut clean = parsed;
            clean.text = clean_text;
            clean.context = clean.context.and_then(|c| {
                let t = c.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.chars().take(MAX_CONTEXT_CHARS).collect())
                }
            });
            clean.instruction = clean.instruction.and_then(|ins| {
                let t = ins.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.chars().take(MAX_INSTRUCTION_CHARS).collect())
                }
            });
            let resp = process_quick_answer(&shared, &handler, clean).await;
            let val = serde_json::to_value(resp).unwrap_or_else(|_| json!({ "ok": false }));
            write_json_response(&mut stream, 200, cors_origin, &val).await;
        }
        ("POST", "/v1/bridge/open-predict") => {
            let body: Value = serde_json::from_slice(&req.body).unwrap_or_else(|_| json!({}));
            let client = body
                .get("client")
                .and_then(|v| v.as_str())
                .unwrap_or("deepseek")
                .to_string();
            match handler.open_predict_window(client) {
                Ok(()) => {
                    write_json_response(&mut stream, 200, cors_origin, &json!({ "ok": true }))
                        .await;
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        cors_origin,
                        &json!({ "ok": false, "error": e }),
                    )
                    .await;
                }
            }
        }
        _ => {
            write_json_response(
                &mut stream,
                404,
                cors_origin,
                &json!({ "ok": false, "error": "not_found" }),
            )
            .await;
        }
    }
}

/// Bind `127.0.0.1:<preferred_port>` (falling back to ephemeral `127.0.0.1:0` if busy)
/// and spawn the background connection accept loop.
pub async fn start_server(
    shared: Arc<BridgeShared>,
    handler: Arc<dyn BridgeHandler>,
) -> Result<u16, String> {
    let preferred = shared.snapshot_config().port;
    let listener = match TcpListener::bind(("127.0.0.1", preferred)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("无法监听本机桥接端口：{e}"))?,
    };
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    shared.publish_runtime(port, &handler.version())?;

    let sem = Arc::new(Semaphore::new(16));
    tokio::spawn(async move {
        loop {
            let Ok((stream, _addr)) = listener.accept().await else {
                continue;
            };
            let _ = stream.set_nodelay(true);
            let Ok(permit) = sem.clone().acquire_owned().await else {
                continue;
            };
            let s = shared.clone();
            let h = handler.clone();
            tokio::spawn(async move {
                let _permit = permit;
                handle_connection(stream, s, h).await;
            });
        }
    });
    Ok(port)
}
