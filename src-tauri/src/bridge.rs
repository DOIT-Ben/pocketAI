//! Local Web-LLM Bridge: zero-bloat loopback HTTP/1.1 gateway (`127.0.0.1`),
//! `pocketai://` URI scheme parser/registrar, local Ollama loopback client,
//! and contextual next-prompt heuristic fallback.
//!
//! Security invariants:
//! - Strictly binds `127.0.0.1` only.
//! - Rejects non-loopback `Host` headers with 403 (blocks DNS rebinding).
//! - Reflects CORS only for `chrome-extension://`, `edge-extension://`, `moz-extension://`,
//!   and loopback origins (`http://127.0.0.1*`, `http://localhost*`).
//! - Requires constant-time Bearer / `X-PocketAI-Token` authentication on all routes except
//!   `GET /v1/bridge/health` and `OPTIONS`.
//! - Local Ollama client rejects non-loopback hosts to prevent SSRF.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

use crate::actions;

pub const DEFAULT_BRIDGE_PORT: u16 = 37123;
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
pub const MAX_BODY_BYTES: usize = 256 * 1024;
pub const MAX_TEXT_CHARS: usize = 20_000;
pub const MAX_CONTEXT_CHARS: usize = 12_000;
pub const MAX_INSTRUCTION_CHARS: usize = 2_000;
pub const WEB_PREDICT_COOLDOWN: Duration = Duration::from_secs(4);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct BridgeConfig {
    pub enabled: bool,
    pub port: u16,
    pub token: String,
    pub allow_silent_complete: bool,
    pub ollama_url: String,
    pub ollama_model: String,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: DEFAULT_BRIDGE_PORT,
            token: generate_token(),
            allow_silent_complete: true,
            ollama_url: DEFAULT_OLLAMA_URL.to_string(),
            ollama_model: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BridgeRuntimeState {
    pub url: String,
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub version: String,
    pub enabled: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct BridgeStatusView {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub url: String,
    pub token: String,
    pub allow_silent_complete: bool,
    pub ollama_url: String,
    pub ollama_model: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct BridgeAskRequest {
    pub client: Option<String>,
    pub action: Option<String>,
    pub instruction: Option<String>,
    pub text: String,
    pub context: Option<String>,
    pub include_context: bool,
    pub session_mode: String,
    pub source: Option<String>,
    pub open_url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ChatTurn {
    pub role: String,
    pub content: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct BridgeCompleteRequest {
    pub mode: String,
    pub conversation: Vec<ChatTurn>,
    pub draft: Option<String>,
    pub count: Option<usize>,
    pub provider: Option<String>,
    pub client: Option<String>,
    pub user_initiated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct BridgeQuickAnswerRequest {
    pub client: Option<String>,
    pub action: Option<String>,
    pub instruction: Option<String>,
    pub text: String,
    pub context: Option<String>,
    pub include_context: bool,
    pub provider: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BridgeQuickAnswerResponse {
    pub ok: bool,
    pub answer: String,
    pub provider_used: String,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_user_action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BridgeCompleteResponse {
    pub ok: bool,
    pub mode: String,
    pub provider_used: String,
    pub latency_ms: u64,
    pub suggestions: Vec<String>,
    pub completion: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_user_action: Option<String>,
    pub can_open_sidecar: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Clone, Debug)]
pub struct WebQueryOutcome {
    pub text: String,
    pub conversation_url: Option<String>,
    pub needs_user_action: Option<String>,
    pub hint: Option<String>,
}

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

pub trait BridgeHandler: Send + Sync + 'static {
    fn version(&self) -> String;
    fn actions_payload(&self) -> Value;
    fn resolve_action_instruction(&self, action: Option<&str>, custom_instruction: Option<&str>) -> String;
    fn handle_ask(&self, req: BridgeAskRequest) -> BoxFuture<Result<Value, String>>;
    fn handle_web_query(
        &self,
        client: String,
        prompt: String,
        expected_gen: u64,
    ) -> BoxFuture<Result<WebQueryOutcome, String>>;
    fn open_predict_window(&self, client: String) -> Result<(), String>;
}

pub struct BridgeShared {
    config: std::sync::Mutex<BridgeConfig>,
    pub bound_port: AtomicU16,
    stopped: AtomicBool,
    pub config_dir: Option<PathBuf>,
    pub web_gates: [AsyncMutex<Option<Instant>>; 4],
    pub web_gens: [AtomicU64; 4],
}

impl BridgeShared {
    pub fn new(config: BridgeConfig, config_dir: Option<PathBuf>) -> Self {
        Self {
            config: std::sync::Mutex::new(config),
            bound_port: AtomicU16::new(0),
            stopped: AtomicBool::new(false),
            config_dir,
            web_gates: [
                AsyncMutex::new(None),
                AsyncMutex::new(None),
                AsyncMutex::new(None),
                AsyncMutex::new(None),
            ],
            web_gens: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
        }
    }

    pub fn client_slot_index(client_id: &str) -> usize {
        crate::clients::ALL
            .iter()
            .position(|c| c.id == client_id)
            .unwrap_or(0)
    }

    pub fn bump_client_gen(&self, idx: usize) -> u64 {
        self.web_gens[idx % self.web_gens.len()].fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_client_gen(&self, idx: usize) -> u64 {
        self.web_gens[idx % self.web_gens.len()].load(Ordering::SeqCst)
    }

    pub fn snapshot_config(&self) -> BridgeConfig {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    // One serialization point for both the in-memory state and the files.
    // No caller can pass a detached snapshot or hold this lock across await.
    pub fn update_config(
        &self,
        version: Option<&str>,
        edit: impl FnOnce(&mut BridgeConfig),
    ) -> Result<(), String> {
        let mut current = self.config.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped.load(Ordering::SeqCst) {
            return Err("桥接已停止".into());
        }
        let mut next = current.clone();
        edit(&mut next);
        if let Some(dir) = &self.config_dir {
            save_bridge_config(&dir.join("bridge.json"), &next)?;
        }
        *current = next;
        if let Some(version) = version {
            self.write_runtime_locked(&current, version)?;
        }
        Ok(())
    }

    fn publish_runtime(&self, port: u16, version: &str) -> Result<(), String> {
        let current = self.config.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped.load(Ordering::SeqCst) {
            return Err("桥接已停止".into());
        }
        self.bound_port.store(port, Ordering::SeqCst);
        if let Err(error) = self.write_runtime_locked(&current, version) {
            self.bound_port.store(0, Ordering::SeqCst);
            return Err(error);
        }
        Ok(())
    }

    fn write_runtime_locked(&self, cfg: &BridgeConfig, version: &str) -> Result<(), String> {
        let Some(dir) = &self.config_dir else { return Ok(()) };
        let port = self.bound_port.load(Ordering::SeqCst);
        let state_path = dir.join("bridge-state.json");
        if port == 0 || !cfg.enabled {
            return remove_state_file(&state_path);
        }
        let state = BridgeRuntimeState {
            url: format!("http://127.0.0.1:{port}"),
            port,
            token: cfg.token.clone(),
            pid: std::process::id(),
            version: version.to_string(),
            enabled: cfg.enabled,
        };
        let data = serde_json::to_vec_pretty(&state).map_err(|_| "序列化桥接状态失败")?;
        actions::atomic_write_bytes(&state_path, &data)
    }

    pub fn remove_runtime_state(&self) {
        let _current = self.config.lock().unwrap_or_else(|e| e.into_inner());
        self.stopped.store(true, Ordering::SeqCst);
        self.bound_port.store(0, Ordering::SeqCst);
        if let Some(dir) = &self.config_dir
            && let Err(error) = remove_state_file(&dir.join("bridge-state.json"))
        {
            eprintln!("pocketAI: {error}");
        }
    }

    pub fn status_view(&self) -> BridgeStatusView {
        let cfg = self.snapshot_config();
        let port = self.bound_port.load(Ordering::SeqCst);
        let running = port != 0 && cfg.enabled;
        let effective_port = if port != 0 { port } else { cfg.port };
        BridgeStatusView {
            enabled: cfg.enabled,
            running,
            port: effective_port,
            url: format!("http://127.0.0.1:{effective_port}"),
            token: cfg.token,
            allow_silent_complete: cfg.allow_silent_complete,
            ollama_url: cfg.ollama_url,
            ollama_model: cfg.ollama_model,
        }
    }
}

pub fn load_bridge_config(path: &Path) -> BridgeConfig {
    let mut cfg = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<BridgeConfig>(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    let mut dirty = !path.is_file();
    if cfg.token.trim().len() < 16 {
        cfg.token = generate_token();
        dirty = true;
    }
    if cfg.port == 0 {
        cfg.port = DEFAULT_BRIDGE_PORT;
        dirty = true;
    }
    if cfg.ollama_url.trim().is_empty() {
        cfg.ollama_url = DEFAULT_OLLAMA_URL.to_string();
        dirty = true;
    }
    if dirty && let Err(error) = save_bridge_config(path, &cfg) {
        eprintln!("pocketAI: {error}");
    }
    cfg
}

fn remove_state_file(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("清理桥接状态失败".into()),
    }
}

fn save_bridge_config(path: &Path, cfg: &BridgeConfig) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(cfg).map_err(|_| "序列化桥接配置失败")?;
    actions::atomic_write_bytes(path, &data)
}

pub fn generate_token() -> String {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoCreateGuid;
        let g1 = unsafe { CoCreateGuid() }.ok();
        let g2 = unsafe { CoCreateGuid() }.ok();
        if let (Some(a), Some(b)) = (g1, g2) {
            let mut bytes = [0u8; 16];
            bytes[0..4].copy_from_slice(&a.data1.to_le_bytes());
            bytes[4..6].copy_from_slice(&a.data2.to_le_bytes());
            bytes[6..8].copy_from_slice(&a.data3.to_le_bytes());
            bytes[8..12].copy_from_slice(&b.data1.to_le_bytes());
            bytes[12..14].copy_from_slice(&b.data2.to_le_bytes());
            bytes[14..16].copy_from_slice(&b.data4[0..2]);
            // Mix remaining GUID bytes via XOR so all entropy contributes.
            for i in 0..8 {
                bytes[i] ^= a.data4[i];
                bytes[i + 8] ^= b.data4[i];
            }
            return bytes.iter().map(|x| format!("{x:02x}")).collect();
        }
    }
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut bytes = [0u8; 16];
            if f.read_exact(&mut bytes).is_ok() {
                return bytes.iter().map(|x| format!("{x:02x}")).collect();
            }
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = u128::from(std::process::id());
    let mixed = nanos ^ (pid.rotate_left(41)) ^ 0x9e37_79b9_7f4a_7c15_u128;
    format!("{mixed:032x}")
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn is_valid_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() {
        return false;
    }
    let name = match h.split_once(':') {
        Some((n, port)) => {
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return false;
            }
            n
        }
        None => h.as_str(),
    };
    matches!(name, "127.0.0.1" | "localhost")
}

pub fn is_allowed_cors_origin(origin: &str) -> bool {
    let o = origin.trim();
    if o.is_empty() {
        return false;
    }
    o.starts_with("chrome-extension://")
        || o.starts_with("edge-extension://")
        || o.starts_with("moz-extension://")
        || o == "http://127.0.0.1"
        || o == "http://localhost"
        || o.starts_with("http://127.0.0.1:")
        || o.starts_with("http://localhost:")
}

pub fn is_same_client_origin(client: &crate::clients::ClientDef, raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix(client.origin) else {
        return false;
    };
    rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#')
}

pub fn parse_loopback_base_url(raw: &str) -> Result<(String, u16, String), String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| "仅支持本机 http://127.0.0.1 或 http://localhost 地址".to_string())?;
    let (host_port, base_path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, String::new()),
    };
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => {
            let port_num = p
                .parse::<u16>()
                .map_err(|_| "本机模型端口无效".to_string())?;
            (h.to_ascii_lowercase(), port_num)
        }
        None => (host_port.to_ascii_lowercase(), 80),
    };
    if !matches!(host.as_str(), "127.0.0.1" | "localhost") {
        return Err("安全限制：仅允许连接本机 127.0.0.1 / localhost 地址".into());
    }
    Ok(("127.0.0.1".to_string(), port, base_path))
}

// --------------------------------------------------------- pocketai:// URI

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn parse_bridge_uri(raw: &str) -> Result<BridgeAskRequest, String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("pocketai://")
        .ok_or_else(|| "非 pocketai:// 协议链接".to_string())?;
    let (route, query) = match rest.split_once('?') {
        Some((r, q)) => (r.trim_matches('/'), q),
        None => (rest.trim_matches('/'), ""),
    };
    if !route.is_empty() && !route.eq_ignore_ascii_case("ask") {
        return Err(format!("不支持的协议路径：{route}"));
    }
    let mut params = HashMap::<String, String>::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(pair), String::new()),
        };
        params.insert(k.to_ascii_lowercase(), v);
    }
    let text = params
        .get("text")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        return Err("协议链接缺少 text 参数".into());
    }
    let include_context = params
        .get("include_context")
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
    let session_mode = params
        .get("session_mode")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "sidecar" | "current" | "new"))
        .unwrap_or_else(|| "sidecar".to_string());
    Ok(BridgeAskRequest {
        client: params.get("client").cloned().filter(|s| !s.trim().is_empty()),
        action: params.get("action").cloned().filter(|s| !s.trim().is_empty()),
        instruction: params
            .get("instruction")
            .cloned()
            .filter(|s| !s.trim().is_empty()),
        text,
        context: params
            .get("context")
            .cloned()
            .filter(|s| !s.trim().is_empty()),
        include_context,
        session_mode,
        source: params
            .get("source")
            .cloned()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some("uri".to_string())),
        open_url: None,
    })
}

/// Register `pocketai://` under HKCU\Software\Classes\pocketai (no admin required).
/// Skipped when `POCKETAI_CONFIG_DIR` is set so isolated tests never mutate real HKCU.
#[cfg(windows)]
pub fn register_uri_scheme_windows() {
    if std::env::var("POCKETAI_CONFIG_DIR")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let cmd = format!("\"{}\" \"%1\"", exe.display());
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, REG_SZ, RegCloseKey, RegCreateKeyW, RegSetValueExW,
    };
    use windows_core::{HSTRING, PCWSTR};

    unsafe fn set_reg_sz(subkey: &str, name: Option<&str>, val: &str) {
        let mut hkey = HKEY::default();
        let sk = HSTRING::from(subkey);
        let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()), &mut hkey) };
        if status.is_ok() {
            let wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = unsafe {
                std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2)
            };
            let name_h = name.map(HSTRING::from);
            let name_ptr = match &name_h {
                Some(h) => PCWSTR(h.as_ptr()),
                None => PCWSTR::null(),
            };
            let _ = unsafe { RegSetValueExW(hkey, name_ptr, Some(0), REG_SZ, Some(bytes)) };
            let _ = unsafe { RegCloseKey(hkey) };
        }
    }

    unsafe {
        set_reg_sz(
            "Software\\Classes\\pocketai",
            None,
            "URL:pocketAI Bridge Protocol",
        );
        set_reg_sz("Software\\Classes\\pocketai", Some("URL Protocol"), "");
        set_reg_sz(
            "Software\\Classes\\pocketai\\shell\\open\\command",
            None,
            &cmd,
        );
    }
}

#[cfg(not(windows))]
pub fn register_uri_scheme_windows() {}

// -------------------------------------------------- Local Ollama HTTP/1.1

async fn loopback_http_request(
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

fn parse_http_response(raw: &[u8]) -> Result<(u16, String), String> {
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

// ------------------------------------------- Prediction Parsing & Fallback

pub fn parse_suggestions_from_llm(raw: &str, count: usize) -> Vec<String> {
    let n = count.clamp(1, 5);
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    // 1. Direct JSON array or {"suggestions": [...]}
    let candidates_json = extract_json_fragment(trimmed).unwrap_or(trimmed);
    if let Ok(val) = serde_json::from_str::<Value>(candidates_json) {
        let arr_opt = val
            .as_array()
            .or_else(|| val.get("suggestions").and_then(|v| v.as_array()));
        if let Some(arr) = arr_opt {
            let mut out = Vec::new();
            for item in arr {
                if let Some(s) = item.as_str() {
                    let clean = clean_suggestion(s);
                    if !clean.is_empty() && !out.contains(&clean) {
                        out.push(clean);
                        if out.len() >= n {
                            break;
                        }
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    // 2. Fallback: numbered / bullet lines
    let mut out = Vec::new();
    for line in trimmed.lines() {
        let mut s = line.trim();
        if s.is_empty() || s.starts_with("```") {
            continue;
        }
        s = s
            .trim_start_matches(['-', '*', '•', '·', ' '])
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .trim_start_matches(['.', '、', ')', '）', ':', '：', ' ']);
        let clean = clean_suggestion(s);
        if clean.chars().count() >= 4 && !out.contains(&clean) {
            out.push(clean);
            if out.len() >= n {
                break;
            }
        }
    }
    out
}

fn extract_json_fragment(s: &str) -> Option<&str> {
    if let (Some(a), Some(b)) = (s.find('['), s.rfind(']'))
        && b > a
    {
        return Some(&s[a..=b]);
    }
    if let (Some(a), Some(b)) = (s.find('{'), s.rfind('}'))
        && b > a
    {
        return Some(&s[a..=b]);
    }
    None
}

fn clean_suggestion(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim_matches('「')
        .trim_matches('」')
        .trim()
        .chars()
        .take(80)
        .collect()
}

pub fn generate_heuristic_next_prompts(conversation: &[ChatTurn], count: usize) -> Vec<String> {
    let n = count.clamp(1, 5);
    let combined: String = conversation
        .iter()
        .rev()
        .take(4)
        .map(|t| t.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let lower = combined.to_ascii_lowercase();
    let is_cjk = combined.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));

    let has_error = lower.contains("error")
        || lower.contains("exception")
        || lower.contains("traceback")
        || lower.contains("failed")
        || combined.contains("报错")
        || combined.contains("失败")
        || combined.contains("异常");
    let has_code = combined.contains("```")
        || lower.contains("fn ")
        || lower.contains("function ")
        || lower.contains("class ")
        || lower.contains("import ")
        || combined.contains("代码")
        || combined.contains("接口");
    let has_plan = combined.contains("方案")
        || combined.contains("架构")
        || combined.contains("设计")
        || lower.contains("architecture")
        || lower.contains("design");

    let pool: Vec<&str> = if is_cjk {
        if has_error {
            vec![
                "给出最小复现步骤与最可能的根因排序",
                "直接给出修复补丁和回归验证用例",
                "排查是否还有同类边界隐患需要一并修复",
                "总结这次报错的排查清单，避免后续复发",
                "帮我写一段验证修复生效的测试命令",
            ]
        } else if has_code {
            vec![
                "帮我补充这段实现的边界条件和单元测试",
                "审查性能瓶颈和潜在并发/资源泄漏问题",
                "把它重构得更精简，并给出最小改动 diff",
                "举一个完整端到端调用示例说明用法",
                "列出上线前必须核对的兼容性检查项",
            ]
        } else if has_plan {
            vec![
                "按优先级拆出最小可行闭环（Phase 1）落地步骤",
                "列出这个方案最容易踩坑的 3 个边界与取舍",
                "画出核心数据流和模块接口契约",
                "对比替代方案的成本与长期维护代价",
                "给出可量化的验收标准与测试清单",
            ]
        } else {
            vec![
                "用更通俗的例子把核心原理再讲透一点",
                "把上面的结论整理成可直接执行的步骤清单",
                "指出这里最容易被忽略的反例或局限性",
                "给出下一步最值得深入追问的 2 个方向",
                "浓缩成 3 句话的核心摘要方便记录",
            ]
        }
    } else if has_error {
        vec![
            "Rank the most likely root causes and minimal repro steps",
            "Provide a minimal fix diff plus a regression test",
            "Check if similar edge cases exist elsewhere in this flow",
            "Give a verification command to confirm the fix works",
            "Summarize what to guard against to prevent recurrence",
        ]
    } else if has_code {
        vec![
            "Add focused unit tests covering edge cases for this code",
            "Review for performance bottlenecks, leaks, or race conditions",
            "Simplify this implementation while keeping behavior identical",
            "Show a concise end-to-end usage example",
            "List compatibility risks to verify before shipping",
        ]
    } else {
        vec![
            "Walk through a concrete example to make this clearer",
            "Turn this into a concise step-by-step action checklist",
            "What are the main trade-offs or failure modes here?",
            "Summarize the key takeaways in three bullet points",
            "What should we verify next to de-risk this?",
        ]
    };

    pool.into_iter().take(n).map(ToString::to_string).collect()
}

// -------------------------------------------------- Loopback HTTP/1.1 Server

struct ParsedHttpRequest {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    authorization: Option<String>,
    x_pocketai_token: Option<String>,
    body: Vec<u8>,
}

async fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttpRequest, (u16, &'static str)> {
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

async fn write_json_response(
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

async fn process_complete(
    shared: &Arc<BridgeShared>,
    handler: &Arc<dyn BridgeHandler>,
    req: BridgeCompleteRequest,
) -> BridgeCompleteResponse {
    let started = Instant::now();
    let cfg = shared.snapshot_config();
    let mode = if req.mode.eq_ignore_ascii_case("ghost_complete") {
        "ghost_complete".to_string()
    } else {
        "next_prompts".to_string()
    };
    let count = req.count.unwrap_or(3).clamp(1, 5);
    let provider = req
        .provider
        .as_deref()
        .unwrap_or("auto")
        .trim()
        .to_ascii_lowercase();
    let turns: Vec<ChatTurn> = req
        .conversation
        .into_iter()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|t| ChatTurn {
            role: t.role,
            content: t.content.chars().take(1200).collect(),
        })
        .collect();
    let turn_pairs: Vec<(String, String)> = turns
        .iter()
        .map(|t| (t.role.clone(), t.content.clone()))
        .collect();

    // Keystroke-level ghost completion ONLY routes to local Ollama — NEVER web chat!
    if mode == "ghost_complete" {
        let draft = req.draft.unwrap_or_default();
        let draft_trimmed = draft.trim();
        if draft_trimmed.is_empty() || cfg.ollama_model.trim().is_empty() {
            return BridgeCompleteResponse {
                ok: true,
                mode,
                provider_used: "none".into(),
                latency_ms: started.elapsed().as_millis() as u64,
                suggestions: Vec::new(),
                completion: String::new(),
                needs_user_action: None,
                can_open_sidecar: false,
                hint: Some("configure_ollama_for_ghost_complete".into()),
            };
        }
        let mut ctx_lines = String::new();
        for t in turns.iter().rev().take(3).rev() {
            let role = if t.role.eq_ignore_ascii_case("assistant") {
                "Assistant"
            } else {
                "User"
            };
            ctx_lines.push_str(&format!("{role}: {}\n", t.content.chars().take(300).collect::<String>()));
        }
        let prompt = format!(
            "Continue the user's partial input concisely (at most 18 words, output ONLY the continuation suffix without repeating the prefix, no quotes).\nContext:\n{ctx_lines}Partial input: {draft_trimmed}\nContinuation:"
        );
        match ollama_generate(
            &cfg.ollama_url,
            cfg.ollama_model.trim(),
            &prompt,
            40,
            Duration::from_millis(2500),
        )
        .await
        {
            Ok(suffix) => {
                let clean = suffix
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim_matches('"')
                    .to_string();
                let completion = clean
                    .strip_prefix(draft_trimmed)
                    .unwrap_or(&clean)
                    .to_string();
                return BridgeCompleteResponse {
                    ok: true,
                    mode,
                    provider_used: format!("ollama:{}", cfg.ollama_model.trim()),
                    latency_ms: started.elapsed().as_millis() as u64,
                    suggestions: Vec::new(),
                    completion,
                    needs_user_action: None,
                    can_open_sidecar: false,
                    hint: None,
                };
            }
            Err(e) => {
                return BridgeCompleteResponse {
                    ok: true,
                    mode,
                    provider_used: "none".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                    suggestions: Vec::new(),
                    completion: String::new(),
                    needs_user_action: None,
                    can_open_sidecar: false,
                    hint: Some(e),
                };
            }
        }
    }

    // Mode: next_prompts (turn-end 3 candidate follow-ups)
    let meta_prompt = actions::compose_next_prompts_meta_prompt(&turn_pairs, count);

    // 1. Local Ollama if configured & allowed by provider selector
    if (provider == "ollama" || (provider == "auto" && !cfg.ollama_model.trim().is_empty()))
        && !cfg.ollama_model.trim().is_empty()
    {
        if let Ok(raw) = ollama_generate(
            &cfg.ollama_url,
            cfg.ollama_model.trim(),
            &meta_prompt,
            180,
            Duration::from_secs(6),
        )
        .await
        {
            let parsed = parse_suggestions_from_llm(&raw, count);
            if !parsed.is_empty() {
                return BridgeCompleteResponse {
                    ok: true,
                    mode,
                    provider_used: format!("ollama:{}", cfg.ollama_model.trim()),
                    latency_ms: started.elapsed().as_millis() as u64,
                    suggestions: parsed,
                    completion: String::new(),
                    needs_user_action: None,
                    can_open_sidecar: true,
                    hint: None,
                };
            }
        }
        if provider == "ollama" {
            return BridgeCompleteResponse {
                ok: true,
                mode,
                provider_used: "heuristic".into(),
                latency_ms: started.elapsed().as_millis() as u64,
                suggestions: generate_heuristic_next_prompts(&turns, count),
                completion: String::new(),
                needs_user_action: None,
                can_open_sidecar: true,
                hint: Some("ollama_unreachable_fallback".into()),
            };
        }
    }

    // 2. Real Web-LLM prediction (per-client independent lock + generation cancellation)
    if (provider == "web" || provider == "auto") && (req.user_initiated || cfg.allow_silent_complete)
    {
        let client_id = req
            .client
            .as_deref()
            .and_then(crate::clients::find)
            .map(|c| c.id.to_string())
            .unwrap_or_else(|| "deepseek".to_string());
        let slot_idx = BridgeShared::client_slot_index(&client_id);
        let req_gen = shared.bump_client_gen(slot_idx);
        let mut gate = shared.web_gates[slot_idx].lock().await;
        if shared.current_client_gen(slot_idx) != req_gen {
            return BridgeCompleteResponse {
                ok: true,
                mode,
                provider_used: "cancelled".into(),
                latency_ms: started.elapsed().as_millis() as u64,
                suggestions: Vec::new(),
                completion: String::new(),
                needs_user_action: None,
                can_open_sidecar: true,
                hint: Some("superseded".into()),
            };
        }
        let cooled = req.user_initiated
            || gate.is_none_or(|last| last.elapsed() >= WEB_PREDICT_COOLDOWN);
        if cooled {
            *gate = Some(Instant::now());
            match handler
                .handle_web_query(client_id.clone(), meta_prompt, req_gen)
                .await
            {
                Ok(out) => {
                    if out.needs_user_action.is_some() {
                        return BridgeCompleteResponse {
                            ok: true,
                            mode,
                            provider_used: "needs_auth".into(),
                            latency_ms: started.elapsed().as_millis() as u64,
                            suggestions: Vec::new(),
                            completion: String::new(),
                            needs_user_action: out.needs_user_action,
                            can_open_sidecar: true,
                            hint: out.hint,
                        };
                    }
                    let parsed = parse_suggestions_from_llm(&out.text, count);
                    if !parsed.is_empty() {
                        return BridgeCompleteResponse {
                            ok: true,
                            mode,
                            provider_used: format!("web:{client_id}"),
                            latency_ms: started.elapsed().as_millis() as u64,
                            suggestions: parsed,
                            completion: String::new(),
                            needs_user_action: None,
                            can_open_sidecar: true,
                            hint: out.hint,
                        };
                    }
                    return BridgeCompleteResponse {
                        ok: true,
                        mode,
                        provider_used: "heuristic".into(),
                        latency_ms: started.elapsed().as_millis() as u64,
                        suggestions: generate_heuristic_next_prompts(&turns, count),
                        completion: String::new(),
                        needs_user_action: None,
                        can_open_sidecar: true,
                        hint: Some("网页预测未解析到有效建议，已回退本地建议".into()),
                    };
                }
                Err(e) => {
                    return BridgeCompleteResponse {
                        ok: true,
                        mode,
                        provider_used: "heuristic".into(),
                        latency_ms: started.elapsed().as_millis() as u64,
                        suggestions: generate_heuristic_next_prompts(&turns, count),
                        completion: String::new(),
                        needs_user_action: None,
                        can_open_sidecar: true,
                        hint: Some(e),
                    };
                }
            }
        } else {
            return BridgeCompleteResponse {
                ok: true,
                mode,
                provider_used: "cooldown".into(),
                latency_ms: started.elapsed().as_millis() as u64,
                suggestions: Vec::new(),
                completion: String::new(),
                needs_user_action: None,
                can_open_sidecar: true,
                hint: Some("web_predict_cooldown".into()),
            };
        }
    }

    // 3. When auto turn-end web compute is disabled and caller did not explicitly ask for heuristic,
    //    do NOT spam fake generic boilerplate — let the UI show a clean 1-click trigger.
    if provider != "heuristic" && !req.user_initiated && !cfg.allow_silent_complete {
        return BridgeCompleteResponse {
            ok: true,
            mode,
            provider_used: "disabled".into(),
            latency_ms: started.elapsed().as_millis() as u64,
            suggestions: Vec::new(),
            completion: String::new(),
            needs_user_action: None,
            can_open_sidecar: true,
            hint: Some("silent_complete_disabled".into()),
        };
    }

    // 4. Explicit heuristic fallback
    BridgeCompleteResponse {
        ok: true,
        mode,
        provider_used: "heuristic".into(),
        latency_ms: started.elapsed().as_millis() as u64,
        suggestions: generate_heuristic_next_prompts(&turns, count),
        completion: String::new(),
        needs_user_action: None,
        can_open_sidecar: true,
        hint: None,
    }
}

pub async fn process_quick_answer(
    shared: &Arc<BridgeShared>,
    handler: &Arc<dyn BridgeHandler>,
    req: BridgeQuickAnswerRequest,
) -> BridgeQuickAnswerResponse {
    let started = Instant::now();
    let cfg = shared.snapshot_config();
    let provider = req
        .provider
        .as_deref()
        .unwrap_or("auto")
        .trim()
        .to_ascii_lowercase();
    let instruction =
        handler.resolve_action_instruction(req.action.as_deref(), req.instruction.as_deref());
    let prompt = actions::compose_quick_answer_prompt(
        &instruction,
        &req.text,
        req.context.as_deref(),
        req.include_context && req.context.is_some(),
    );

    if (provider == "ollama" || (provider == "auto" && !cfg.ollama_model.trim().is_empty()))
        && !cfg.ollama_model.trim().is_empty()
    {
        match ollama_generate(
            &cfg.ollama_url,
            cfg.ollama_model.trim(),
            &prompt,
            420,
            Duration::from_secs(18),
        )
        .await
        {
            Ok(ans) if !ans.trim().is_empty() => {
                return BridgeQuickAnswerResponse {
                    ok: true,
                    answer: ans.trim().to_string(),
                    provider_used: format!("ollama:{}", cfg.ollama_model.trim()),
                    latency_ms: started.elapsed().as_millis() as u64,
                    conversation_url: None,
                    needs_user_action: None,
                    hint: None,
                };
            }
            Err(e) if provider == "ollama" => {
                return BridgeQuickAnswerResponse {
                    ok: false,
                    answer: String::new(),
                    provider_used: "none".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                    conversation_url: None,
                    needs_user_action: None,
                    hint: Some(e),
                };
            }
            _ => {}
        }
    }

    let client_id = req
        .client
        .as_deref()
        .and_then(crate::clients::find)
        .map(|c| c.id.to_string())
        .unwrap_or_else(|| "deepseek".to_string());
    let slot_idx = BridgeShared::client_slot_index(&client_id);
    let req_gen = shared.bump_client_gen(slot_idx);
    let mut gate = shared.web_gates[slot_idx].lock().await;
    if shared.current_client_gen(slot_idx) != req_gen {
        return BridgeQuickAnswerResponse {
            ok: false,
            answer: String::new(),
            provider_used: "cancelled".into(),
            latency_ms: started.elapsed().as_millis() as u64,
            conversation_url: None,
            needs_user_action: None,
            hint: Some("请求已被新操作取消".into()),
        };
    }
    *gate = Some(Instant::now());
    match handler
        .handle_web_query(client_id.clone(), prompt, req_gen)
        .await
    {
        Ok(out) => {
            if out.needs_user_action.is_some() {
                return BridgeQuickAnswerResponse {
                    ok: true,
                    answer: String::new(),
                    provider_used: "needs_auth".into(),
                    latency_ms: started.elapsed().as_millis() as u64,
                    conversation_url: None,
                    needs_user_action: out.needs_user_action,
                    hint: out.hint,
                };
            }
            let ans = out.text.trim().to_string();
            BridgeQuickAnswerResponse {
                ok: !ans.is_empty(),
                answer: ans,
                provider_used: format!("web:{client_id}"),
                latency_ms: started.elapsed().as_millis() as u64,
                conversation_url: out.conversation_url,
                needs_user_action: None,
                hint: out.hint,
            }
        }
        Err(e) => BridgeQuickAnswerResponse {
            ok: false,
            answer: String::new(),
            provider_used: "none".into(),
            latency_ms: started.elapsed().as_millis() as u64,
            conversation_url: None,
            needs_user_action: None,
            hint: Some(e),
        },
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

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHandler;
    impl BridgeHandler for MockHandler {
        fn version(&self) -> String {
            "0.1.0-test".into()
        }
        fn actions_payload(&self) -> Value {
            json!({
                "ok": true,
                "active_client": "deepseek",
                "default_action": "translate",
                "actions": [{"id": "translate", "name": "翻译"}]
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
            actions::builtin_instruction(action.unwrap_or("question"))
                .unwrap_or("请简明解释以下内容。")
                .to_string()
        }
        fn handle_ask(&self, req: BridgeAskRequest) -> BoxFuture<Result<Value, String>> {
            Box::pin(async move {
                Ok(json!({
                    "ok": true,
                    "client": req.client.unwrap_or_else(|| "deepseek".into()),
                    "action_id": req.action.unwrap_or_else(|| "translate".into()),
                    "session_mode": req.session_mode,
                    "include_context": req.include_context,
                    "has_context": req.context.is_some()
                }))
            })
        }
        fn handle_web_query(
            &self,
            _client: String,
            prompt: String,
            _expected_gen: u64,
        ) -> BoxFuture<Result<WebQueryOutcome, String>> {
            Box::pin(async move {
                if prompt.contains("NEEDS_AUTH_TEST") {
                    return Ok(WebQueryOutcome {
                        text: String::new(),
                        conversation_url: None,
                        needs_user_action: Some("login_or_verify".into()),
                        hint: Some("请先登录 DeepSeek".into()),
                    });
                }
                if prompt.contains("<对话上下文>") {
                    return Ok(WebQueryOutcome {
                        text: r#"["基于网页算力的预测1","基于网页算力的预测2","基于网页算力的预测3"]"#.into(),
                        conversation_url: Some("https://chat.deepseek.com/a/chat/s/pred123".into()),
                        needs_user_action: None,
                        hint: None,
                    });
                }
                Ok(WebQueryOutcome {
                    text: "这是来自网页算力的简明实时解答。".into(),
                    conversation_url: Some("https://chat.deepseek.com/a/chat/s/qa456".into()),
                    needs_user_action: None,
                    hint: None,
                })
            })
        }
        fn open_predict_window(&self, _client: String) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn token_generation_and_security_validators_work() {
        let t1 = generate_token();
        let t2 = generate_token();
        assert_eq!(t1.len(), 32);
        assert_eq!(t2.len(), 32);
        assert_ne!(t1, t2);
        assert!(constant_time_eq(t1.as_bytes(), t1.as_bytes()));
        assert!(!constant_time_eq(t1.as_bytes(), t2.as_bytes()));

        assert!(is_valid_loopback_host("127.0.0.1:37123"));
        assert!(is_valid_loopback_host("localhost:37123"));
        assert!(is_valid_loopback_host("localhost"));
        assert!(!is_valid_loopback_host("evil.com"));
        assert!(!is_valid_loopback_host("127.0.0.1.evil.com:37123"));

        assert!(is_allowed_cors_origin("chrome-extension://abcdefghijklmnop"));
        assert!(is_allowed_cors_origin("http://127.0.0.1:3080"));
        assert!(is_allowed_cors_origin("http://localhost:3080"));
        assert!(!is_allowed_cors_origin("https://evil.example"));
        assert!(!is_allowed_cors_origin("http://127.0.0.1.evil.com"));

        assert!(parse_loopback_base_url("http://127.0.0.1:11434").is_ok());
        assert!(parse_loopback_base_url("http://192.168.1.5:11434").is_err());
        assert!(parse_loopback_base_url("https://example.com").is_err());

        let ds = &crate::clients::ALL[0];
        assert!(is_same_client_origin(ds, "https://chat.deepseek.com/a/chat/s/abc"));
        assert!(!is_same_client_origin(ds, "https://chat.deepseek.com.evil.com/a"));
        assert!(!is_same_client_origin(ds, "https://evil.example/chat"));
    }

    #[test]
    fn uri_parser_decodes_utf8_and_flags() {
        let req = parse_bridge_uri(
            "pocketai://ask?client=kimi&action=explain&include_context=1&session_mode=sidecar&text=%E4%BD%A0%E5%A5%BD+Rust&context=%E8%BF%99%E6%98%AF%E4%B8%8A%E4%B8%8B%E6%96%87",
        )
        .unwrap();
        assert_eq!(req.client.as_deref(), Some("kimi"));
        assert_eq!(req.action.as_deref(), Some("explain"));
        assert!(req.include_context);
        assert_eq!(req.session_mode, "sidecar");
        assert_eq!(req.text, "你好 Rust");
        assert_eq!(req.context.as_deref(), Some("这是上下文"));
        assert!(parse_bridge_uri("pocketai://ask?action=translate").is_err());
    }

    #[test]
    fn llm_suggestion_parser_handles_json_fenced_and_numbered_lists() {
        let a = parse_suggestions_from_llm(r#"["继续深入源码", "补充单元测试", "对比性能差异"]"#, 3);
        assert_eq!(a, vec!["继续深入源码", "补充单元测试", "对比性能差异"]);

        let b = parse_suggestions_from_llm("```json\n{\"suggestions\":[\"A项建议\",\"B项建议\"]}\n```", 3);
        assert_eq!(b, vec!["A项建议", "B项建议"]);

        let c = parse_suggestions_from_llm("1. 检查错误日志\n2. 验证并发锁\n3. 跑回归测试", 2);
        assert_eq!(c, vec!["检查错误日志", "验证并发锁"]);
    }

    #[test]
    fn heuristic_next_prompts_adapts_to_language_and_topic() {
        let zh_err = generate_heuristic_next_prompts(
            &[ChatTurn {
                role: "assistant".into(),
                content: "这里报错 Exception 导致连接失败".into(),
            }],
            3,
        );
        assert_eq!(zh_err.len(), 3);
        assert!(zh_err[0].contains("根因"));

        let en_code = generate_heuristic_next_prompts(
            &[ChatTurn {
                role: "assistant".into(),
                content: "Here is the Rust fn sample:\n```rust\nfn main(){}\n```".into(),
            }],
            3,
        );
        assert_eq!(en_code.len(), 3);
        assert!(en_code[0].contains("unit tests"));
    }

    #[test]
    fn late_bridge_write_never_reverts_a_newer_value() {
        let dir = std::env::temp_dir().join(format!("pocketai-stale-{}", std::process::id()));
        let shared = BridgeShared::new(BridgeConfig::default(), Some(dir.clone()));
        shared.publish_runtime(12345, "fixture").unwrap();
        assert!(dir.join("bridge-state.json").exists());
        let old = shared.snapshot_config();
        shared.update_config(Some("fixture"), |c| c.enabled = !old.enabled).unwrap();
        assert!(!dir.join("bridge-state.json").exists());
        // A later writer can only edit the current value; the stale snapshot
        // the caller acquired before the update is not accepted as input.
        shared.update_config(None, |c| c.allow_silent_complete = !old.allow_silent_complete).unwrap();
        let path = dir.join("bridge.json");
        let persisted = load_bridge_config(&path);
        assert_eq!(persisted.enabled, !old.enabled);
        assert_eq!(persisted.allow_silent_complete, !old.allow_silent_complete);
        std::thread::scope(|scope| {
            for i in 0..12 {
                let shared = &shared;
                scope.spawn(move || shared.update_config(Some("test"), |c| {
                    c.ollama_model = format!("fixture-{i}");
                }).unwrap());
            }
        });
        assert_eq!(load_bridge_config(&path).ollama_model, shared.snapshot_config().ollama_model);
        shared.remove_runtime_state();
        assert!(shared.publish_runtime(12345, "fixture").is_err());
        assert!(shared.update_config(Some("fixture"), |cfg| cfg.enabled = true).is_err());
        assert!(!dir.join("bridge-state.json").exists());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    async fn tcp_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        let (server, _) = listener.accept().await.unwrap();
        (client, server)
    }

    #[test]
    fn slow_headers_and_body_share_one_deadline() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let mut readers = vec![];
            for header_only in [true, false] {
                let (mut client, mut server) = tcp_pair().await;
                tokio::spawn(async move {
                    if header_only {
                        for byte in b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n" {
                            if client.write_all(&[*byte]).await.is_err() { break; }
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    } else {
                        client.write_all(b"POST / HTTP/1.1\r\n").await.unwrap();
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        client.write_all(b"Content-Length: 3\r\n\r\nab").await.unwrap();
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        let _ = client.write_all(b"c").await;
                    }
                });
                readers.push(tokio::spawn(async move {
                    tokio::time::timeout(Duration::from_millis(5700), read_http_request(&mut server)).await
                }));
            }
            for reader in readers {
                assert!(matches!(reader.await.unwrap(), Ok(Err((408, _)))), "exceeded shared read deadline");
            }
        });
    }

    #[test]
    fn rejects_ambiguous_loopback_framing() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            for headers in [
                "Content-Length: +0", "Content-Length: -0", "Content-Length: ０",
                "Content-Length: 0 0", "Content-Length: 0 ", "Content-Length:  0",
                "Content-Length: 0\r\ncontent-length: 0",
                "Host: localhost\r\nHOST: localhost", "Transfer-Encoding: identity",
                "Content-Length: 0\r\nTransfer-Encoding: chunked",
            ] {
                let (mut client, mut server) = tcp_pair().await;
                client.write_all(format!("POST / HTTP/1.1\r\n{headers}\r\n\r\n").as_bytes()).await.unwrap();
                client.shutdown().await.unwrap();
                assert!(matches!(read_http_request(&mut server).await, Err((400, _))), "accepted {headers}");
            }
        });
    }

    #[test]
    fn fragmented_http_frames_and_early_eof() {
        async fn parse(parts: Vec<Vec<u8>>) -> Result<ParsedHttpRequest, (u16, &'static str)> {
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let addr = listener.local_addr().unwrap();
            let sender = tokio::spawn(async move {
                let mut socket = TcpStream::connect(addr).await.unwrap();
                for part in parts {
                    socket.write_all(&part).await.unwrap();
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                socket.shutdown().await.unwrap();
            });
            let (mut stream, _) = listener.accept().await.unwrap();
            let result = read_http_request(&mut stream).await;
            sender.await.unwrap();
            result
        }
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let head = b"POST /v1/bridge/ask HTTP/1.1\r\nContent-Length: 6\r\n\r\n";
            for split in 1..=4 {
                let req = parse(vec![
                    head[..head.len() - split].to_vec(),
                    head[head.len() - split..].to_vec(),
                    b"abc".to_vec(),
                    b"def".to_vec(),
                ]).await.unwrap();
                assert_eq!(req.body, b"abcdef");
            }
            let result = parse(vec![head.to_vec(), b"abc".to_vec()]).await;
            assert!(matches!(result, Err((400, _))), "truncated body accepted");
            let oversized = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "x".repeat(32768));
            assert!(matches!(parse(vec![oversized.into_bytes()]).await, Err((431, _))));

            // Case-insensitive headers + large ignored probe header without allocating HashMap
            let probe_hdr = format!(
                "GET /v1/bridge/health HTTP/1.1\r\nhOsT: 127.0.0.1:37123\r\nOrIgIn: http://localhost:3080\r\nX-Local-Probe: {}\r\nx-pOcKeTaI-tOkEn: tok123\r\n\r\n",
                "a".repeat(20_000)
            );
            let parsed = parse(vec![probe_hdr.into_bytes()]).await.unwrap();
            assert_eq!(parsed.host.as_deref(), Some("127.0.0.1:37123"));
            assert_eq!(parsed.origin.as_deref(), Some("http://localhost:3080"));
            assert_eq!(parsed.x_pocketai_token.as_deref(), Some("tok123"));
        });
    }

    #[test]
    fn live_loopback_bridge_auth_cors_dns_rebinding_and_ollama_routing() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            // Spin up mock local Ollama server
            let ollama_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let ollama_port = ollama_listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                loop {
                    let Ok((mut s, _)) = ollama_listener.accept().await else {
                        break;
                    };
                    tokio::spawn(async move {
                        let req = read_http_request(&mut s).await.unwrap();
                        let resp = if req.path == "/api/tags" {
                            json!({"models": [{"name": "qwen2.5:1.5b"}]})
                        } else {
                            let body_str = String::from_utf8_lossy(&req.body);
                            if body_str.contains("Continuation:") {
                                json!({"response": "with zero-copy sidecar buffers"})
                            } else {
                                json!({"response": "[\"补充回归测试\",\"压测并发延迟\",\"检查边界错误\"]"})
                            }
                        };
                        write_json_response(&mut s, 200, None, &resp).await;
                    });
                }
            });

            let cfg = BridgeConfig {
                enabled: true,
                port: 0,
                token: "0123456789abcdef0123456789abcdef".into(),
                allow_silent_complete: false,
                ollama_url: format!("http://127.0.0.1:{ollama_port}"),
                ollama_model: "qwen2.5:1.5b".into(),
            };
            let shared = Arc::new(BridgeShared::new(cfg.clone(), None));
            let handler: Arc<dyn BridgeHandler> = Arc::new(MockHandler);
            let port = start_server(shared, handler).await.unwrap();

            // 1. Health check (no auth required, never exposes token)
            let (code, body) = loopback_http_request(
                "127.0.0.1",
                port,
                "GET",
                "/v1/bridge/health",
                None,
                Duration::from_secs(2),
            )
            .await
            .unwrap();
            assert_eq!(code, 200);
            assert!(body.contains("\"ok\":true"));
            assert!(!body.contains(&cfg.token));

            // 2. Unauthorized ask -> 401
            let (code401, _) = loopback_http_request(
                "127.0.0.1",
                port,
                "POST",
                "/v1/bridge/ask",
                Some(r#"{"text":"hello"}"#),
                Duration::from_secs(2),
            )
            .await
            .unwrap();
            assert_eq!(code401, 401);

            // 3. DNS rebinding Host: evil.com -> 403
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(b"GET /v1/bridge/health HTTP/1.1\r\nHost: evil.com\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let mut raw = Vec::new();
            s.read_to_end(&mut raw).await.unwrap();
            let (code403, _) = parse_http_response(&raw).unwrap();
            assert_eq!(code403, 403);

            // 4. Authenticated /ask with context + sidecar
            let mut s2 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let ask_body = r#"{"text":"Cordis","context":"DSH architecture","include_context":true,"session_mode":"sidecar","action":"explain"}"#;
            let raw_req = format!(
                "POST /v1/bridge/ask HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:3080\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{ask_body}",
                cfg.token,
                ask_body.len()
            );
            s2.write_all(raw_req.as_bytes()).await.unwrap();
            let mut raw2 = Vec::new();
            s2.read_to_end(&mut raw2).await.unwrap();
            let (code200, b2) = parse_http_response(&raw2).unwrap();
            assert_eq!(code200, 200);
            assert!(b2.contains("\"include_context\":true"));
            assert!(b2.contains("\"session_mode\":\"sidecar\""));

            // 5. Authenticated /complete next_prompts via mock Ollama
            let mut s3 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let comp_body = r#"{"mode":"next_prompts","conversation":[{"role":"user","content":"讲下桥接设计"}]}"#;
            let req3 = format!(
                "POST /v1/bridge/complete HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{comp_body}",
                cfg.token,
                comp_body.len()
            );
            s3.write_all(req3.as_bytes()).await.unwrap();
            let mut raw3 = Vec::new();
            s3.read_to_end(&mut raw3).await.unwrap();
            let (c3, b3) = parse_http_response(&raw3).unwrap();
            assert_eq!(c3, 200);
            assert!(b3.contains("ollama:qwen2.5:1.5b"));
            assert!(b3.contains("补充回归测试"));

            // 6. Authenticated /complete ghost_complete via mock Ollama
            let mut s4 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let ghost_body = r#"{"mode":"ghost_complete","draft":"Implement local bridge"}"#;
            let req4 = format!(
                "POST /v1/bridge/complete HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{ghost_body}",
                cfg.token,
                ghost_body.len()
            );
            s4.write_all(req4.as_bytes()).await.unwrap();
            let mut raw4 = Vec::new();
            s4.read_to_end(&mut raw4).await.unwrap();
            let (c4, b4) = parse_http_response(&raw4).unwrap();
            assert_eq!(c4, 200);
            assert!(b4.contains("zero-copy sidecar buffers"));

            // 7. Authenticated /complete with user_initiated=true routes to web even if allow_silent_complete=false
            let mut s5 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let web_comp_body = r#"{"mode":"next_prompts","provider":"web","user_initiated":true,"conversation":[{"role":"user","content":"聊聊 Cordis 插件"}]}"#;
            let req5 = format!(
                "POST /v1/bridge/complete HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{web_comp_body}",
                cfg.token,
                web_comp_body.len()
            );
            s5.write_all(req5.as_bytes()).await.unwrap();
            let mut raw5 = Vec::new();
            s5.read_to_end(&mut raw5).await.unwrap();
            let (c5, b5) = parse_http_response(&raw5).unwrap();
            assert_eq!(c5, 200);
            assert!(b5.contains("\"provider_used\":\"web:deepseek\""));
            assert!(b5.contains("基于网页算力的预测1"));

            // 8. Authenticated /complete returns needs_auth cleanly without fake heuristic boilerplate
            let mut s6 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let auth_body = r#"{"mode":"next_prompts","provider":"web","user_initiated":true,"conversation":[{"role":"user","content":"NEEDS_AUTH_TEST"}]}"#;
            let req6 = format!(
                "POST /v1/bridge/complete HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{auth_body}",
                cfg.token,
                auth_body.len()
            );
            s6.write_all(req6.as_bytes()).await.unwrap();
            let mut raw6 = Vec::new();
            s6.read_to_end(&mut raw6).await.unwrap();
            let (c6, b6) = parse_http_response(&raw6).unwrap();
            assert_eq!(c6, 200);
            assert!(b6.contains("\"provider_used\":\"needs_auth\""));
            assert!(b6.contains("\"suggestions\":[]"));

            // 9. Authenticated /quick-answer routes to web worker and returns concise answer
            let mut s7 = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let qa_body = r#"{"provider":"web","action":"explain","text":"Cordis","context":"DSH plugin","include_context":true}"#;
            let req7 = format!(
                "POST /v1/bridge/quick-answer HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{qa_body}",
                cfg.token,
                qa_body.len()
            );
            s7.write_all(req7.as_bytes()).await.unwrap();
            let mut raw7 = Vec::new();
            s7.read_to_end(&mut raw7).await.unwrap();
            let (c7, b7) = parse_http_response(&raw7).unwrap();
            assert_eq!(c7, 200);
            assert!(b7.contains("\"provider_used\":\"web:deepseek\""));
            assert!(b7.contains("来自网页算力的简明实时解答"));
            assert!(b7.contains("https://chat.deepseek.com/a/chat/s/qa456"));
        });
    }
}
