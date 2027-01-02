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

mod ollama;
mod predict;
mod server;
mod uri;
#[cfg(test)]
mod tests;

pub use ollama::ollama_list_models;
pub use predict::process_quick_answer;
pub use server::start_server;
pub use uri::{parse_bridge_uri, register_uri_scheme_windows};

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;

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

    pub(super) fn publish_runtime(&self, port: u16, version: &str) -> Result<(), String> {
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
