//! Minimal loopback-only HTTP/1.1 client for local Ollama inference.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::parse_loopback_base_url;

pub(super) async fn loopback_http_request(
    host: &str,
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
    req_timeout: Duration,
) -> Result<(u16, String), String> {
    let fut = async move {
        let mut stream = TcpStream::connect((host, port))
            .await
            .map_err(|_| format!("无法连接本机服务 {host}:{port}"))?;
        let _ = stream.set_nodelay(true);
        let payload = body.unwrap_or("");
        let req = if body.is_some() {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
        } else {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
            )
        };
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|_| "写入本机请求失败".to_string())?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .await
            .map_err(|_| "读取本机响应失败".to_string())?;
        parse_http_response(&raw)
    };
    tokio::time::timeout(req_timeout, fut)
        .await
        .map_err(|_| "本机模型请求超时".to_string())?
}

pub(super) fn parse_http_response(raw: &[u8]) -> Result<(u16, String), String> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "响应格式无效".to_string())?;
    let head = String::from_utf8_lossy(&raw[..sep]);
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| "响应状态行无效".to_string())?;
    let is_chunked = lines.any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    let body_bytes = &raw[sep + 4..];
    let body = if is_chunked {
        decode_chunked(body_bytes)
    } else {
        String::from_utf8_lossy(body_bytes).into_owned()
    };
    Ok((status, body))
}

fn decode_chunked(mut data: &[u8]) -> String {
    let mut out = Vec::new();
    while let Some(pos) = data.windows(2).position(|w| w == b"\r\n") {
        let size_str = String::from_utf8_lossy(&data[..pos]);
        let hex = size_str.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex, 16) else {
            break;
        };
        data = &data[pos + 2..];
        if len == 0 || data.len() < len {
            break;
        }
        out.extend_from_slice(&data[..len]);
        data = &data[len..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub async fn ollama_list_models(base_url: &str) -> Result<Vec<String>, String> {
    let (host, port, base_path) = parse_loopback_base_url(base_url)?;
    let path = format!("{base_path}/api/tags");
    let (status, body) =
        loopback_http_request(&host, port, "GET", &path, None, Duration::from_secs(2)).await?;
    if !(200..300).contains(&status) {
        return Err(format!("Ollama 返回状态码 {status}"));
    }
    let val: Value = serde_json::from_str(&body).map_err(|_| "无法解析 Ollama 模型列表".to_string())?;
    let models = val
        .get("models")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(ToString::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(models)
}

pub async fn ollama_generate(
    base_url: &str,
    model: &str,
    prompt: &str,
    num_predict: u32,
    req_timeout: Duration,
) -> Result<String, String> {
    let (host, port, base_path) = parse_loopback_base_url(base_url)?;
    let path = format!("{base_path}/api/generate");
    let payload = json!({
        "model": model,
        "prompt": prompt,
        "stream": false,
        "options": {
            "temperature": 0.4,
            "num_predict": num_predict
        }
    })
    .to_string();
    let (status, body) =
        loopback_http_request(&host, port, "POST", &path, Some(&payload), req_timeout).await?;
    if !(200..300).contains(&status) {
        return Err(format!("Ollama 推理返回 {status}"));
    }
    let val: Value = serde_json::from_str(&body).map_err(|_| "无法解析 Ollama 输出".to_string())?;
    val.get("response")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .ok_or_else(|| "Ollama 返回空响应".to_string())
}
