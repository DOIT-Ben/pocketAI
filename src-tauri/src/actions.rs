//! Unified AI action catalog (merges legacy chat modes + custom capture prompts).
//! Stored in `<config_dir>/actions.json`. Invalid files fall back to builtins
//! without modifying the original file on disk.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Crash-safe, concurrency-safe atomic file writer (unique temp name per write).
pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "无法创建配置目录。".to_string())?;
    }
    let pid = std::process::id();
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("config");
    // A previous process may have crashed with a reused PID. Never truncate
    // or remove a file we didn't create, including on the failure path.
    let mut attempts = 0;
    let (tmp, mut file) = loop {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".{file_name}.{pid}.{seq}.tmp"));
        match fs::File::create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempts < 8 => {
                attempts += 1;
            }
            Err(_) => return Err("写入配置失败，请重试。".into()),
        }
    };
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("写入配置失败，请重试。".into());
    }
    // A failed rename must not fall back to truncating the live file.
    let mut delays = [6, 12, 24, 48].into_iter();
    loop {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if cfg!(windows)
                && (e.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(5 | 32))) =>
            {
                if let Some(ms) = delays.next() {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    continue;
                }
            }
            Err(_) => {}
        }
        let _ = fs::remove_file(&tmp);
        return Err("保存配置失败，请重试。".into());
    }
}

pub const MAX_CUSTOM_ACTIONS: usize = 10;
pub const MAX_NAME_CHARS: usize = 16;
pub const MAX_INSTRUCTION_CHARS: usize = 2000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ActionDef {
    pub id: String,
    pub name: String,
    pub instruction: String,
    pub builtin: bool,
    pub overridden: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CustomAction {
    pub id: String,
    pub name: String,
    pub instruction: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct ActionsFile {
    version: u32,
    overrides: HashMap<String, String>,
    custom: Vec<CustomAction>,
    order: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ActionCatalog {
    pub overrides: HashMap<String, String>,
    pub custom: Vec<CustomAction>,
    pub order: Vec<String>,
    pub load_error: Option<String>,
}

const DEFAULT_ORDER: [&str; 5] = ["translate", "explain", "summarize", "polish", "question"];

pub const BUILTINS: [(&str, &str, &str); 5] = [
    (
        "translate",
        "翻译",
        "请将以下内容中英互译（中文译为英文，其他语言译为中文），保留原意与术语，直接输出译文。",
    ),
    (
        "explain",
        "解释",
        "请简明解释以下内容的含义与关键点，必要时举一个简短例子。",
    ),
    (
        "question",
        "提问",
        "请结合下文回答或解析以下内容。",
    ),
    (
        "polish",
        "润色",
        "请润色以下文本，保持原意与语种，让表达更自然精炼，直接输出润色结果。",
    ),
    (
        "summarize",
        "总结",
        "请用简洁中文提炼以下内容的核心要点。",
    ),
];

pub fn is_builtin(id: &str) -> bool {
    BUILTINS.iter().any(|(bid, _, _)| *bid == id)
}

pub fn builtin_instruction(id: &str) -> Option<&'static str> {
    BUILTINS.iter().find(|(bid, _, _)| *bid == id).map(|(_, _, ins)| *ins)
}

pub fn validate_name(name: &str, existing_custom: &[CustomAction], self_id: Option<&str>) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("请输入动作名称。".into());
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(format!("名称不超过 {MAX_NAME_CHARS} 个字。"));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("名称不能包含换行或控制字符。".into());
    }
    if BUILTINS
        .iter()
        .any(|(_, bname, _)| bname.eq_ignore_ascii_case(trimmed))
    {
        return Err("与内置动作同名。".into());
    }
    for other in existing_custom {
        if self_id.is_some_and(|sid| sid == other.id) {
            continue;
        }
        if other.name.trim().eq_ignore_ascii_case(trimmed) {
            return Err("已有同名动作。".into());
        }
    }
    Ok(trimmed.to_string())
}

pub fn validate_instruction(instruction: &str) -> Result<String, String> {
    let trimmed = instruction.trim();
    if trimmed.is_empty() {
        return Err("请输入提示词。".into());
    }
    if trimmed.chars().count() > MAX_INSTRUCTION_CHARS {
        return Err(format!("提示词不超过 {MAX_INSTRUCTION_CHARS} 字。"));
    }
    Ok(trimmed.to_string())
}

fn valid_custom_id(id: &str) -> bool {
    let t = id.trim();
    !t.is_empty() && t.len() <= 64 && !t.chars().any(|c| c.is_control()) && !is_builtin(t)
}

impl ActionCatalog {
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(_) => {
                return Self {
                    load_error: Some("动作文件无法读取，已仅加载内置动作，原文件未改动。".into()),
                    ..Self::default()
                };
            }
        };
        let parsed = match serde_json::from_str::<ActionsFile>(text.trim_start_matches('\u{feff}')) {
            Ok(f) if f.version == 1 => f,
            _ => {
                return Self {
                    load_error: Some("动作文件格式无效，已仅加载内置动作，原文件未改动。".into()),
                    ..Self::default()
                };
            }
        };
        let mut catalog = Self::default();
        for (id, ins) in parsed.overrides {
            if is_builtin(&id)
                && let Ok(clean) = validate_instruction(&ins)
                && builtin_instruction(&id).is_some_and(|def| def.trim() != clean)
            {
                catalog.overrides.insert(id, clean);
            }
        }
        for item in parsed.custom {
            if catalog.custom.len() >= MAX_CUSTOM_ACTIONS {
                break;
            }
            let id = item.id.trim().to_string();
            if !valid_custom_id(&id) || catalog.custom.iter().any(|c| c.id == id) {
                continue;
            }
            if let (Ok(name), Ok(instruction)) = (
                validate_name(&item.name, &catalog.custom, None),
                validate_instruction(&item.instruction),
            ) {
                catalog.custom.push(CustomAction {
                    id,
                    name,
                    instruction,
                });
            }
        }
        if !parsed.order.is_empty() {
            catalog.reorder(&parsed.order);
        }
        catalog
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let file = ActionsFile {
            version: 1,
            overrides: self.overrides.clone(),
            custom: self.custom.clone(),
            order: self.order.clone(),
        };
        let json =
            serde_json::to_string_pretty(&file).map_err(|_| "序列化动作配置失败。".to_string())?;
        atomic_write_bytes(path, json.as_bytes())
    }

    fn resolve_exact(&self, id: &str) -> Option<ActionDef> {
        if let Some(&(bid, name, default_ins)) = BUILTINS.iter().find(|(bid, _, _)| *bid == id) {
            let (instruction, overridden) = match self.overrides.get(bid) {
                Some(ov) => (ov.clone(), true),
                None => (default_ins.to_string(), false),
            };
            return Some(ActionDef {
                id: bid.to_string(),
                name: name.to_string(),
                instruction,
                builtin: true,
                overridden,
            });
        }
        self.custom.iter().find(|c| c.id == id).map(|c| ActionDef {
            id: c.id.clone(),
            name: c.name.clone(),
            instruction: c.instruction.clone(),
            builtin: false,
            overridden: false,
        })
    }

    pub fn list(&self) -> Vec<ActionDef> {
        let mut out = Vec::with_capacity(BUILTINS.len() + self.custom.len());
        let mut seen = std::collections::HashSet::new();
        for id in &self.order {
            if seen.insert(id.clone())
                && let Some(def) = self.resolve_exact(id)
            {
                out.push(def);
            }
        }
        for bid in DEFAULT_ORDER {
            if seen.insert(bid.to_string())
                && let Some(def) = self.resolve_exact(bid)
            {
                out.push(def);
            }
        }
        for (bid, _, _) in BUILTINS {
            if seen.insert(bid.to_string())
                && let Some(def) = self.resolve_exact(bid)
            {
                out.push(def);
            }
        }
        for c in &self.custom {
            if seen.insert(c.id.clone())
                && let Some(def) = self.resolve_exact(&c.id)
            {
                out.push(def);
            }
        }
        out
    }

    pub fn reorder(&mut self, ids: &[String]) {
        let mut next = Vec::with_capacity(BUILTINS.len() + self.custom.len());
        let mut seen = std::collections::HashSet::new();
        for raw in ids {
            let id = raw.trim();
            if self.resolve_exact(id).is_some() && seen.insert(id.to_string()) {
                next.push(id.to_string());
            }
        }
        for item in self.list() {
            if seen.insert(item.id.clone()) {
                next.push(item.id);
            }
        }
        self.order = next;
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
        self.custom.clear();
        self.order.clear();
        self.load_error = None;
    }

    /// Direct O(1) lookup without allocating/cloning the full catalog list.
    pub fn find(&self, id: &str) -> ActionDef {
        if let Some(&(bid, name, default_ins)) = BUILTINS.iter().find(|(bid, _, _)| *bid == id) {
            let (instruction, overridden) = match self.overrides.get(bid) {
                Some(ov) => (ov.clone(), true),
                None => (default_ins.to_string(), false),
            };
            return ActionDef {
                id: bid.to_string(),
                name: name.to_string(),
                instruction,
                builtin: true,
                overridden,
            };
        }
        if let Some(c) = self.custom.iter().find(|c| c.id == id) {
            return ActionDef {
                id: c.id.clone(),
                name: c.name.clone(),
                instruction: c.instruction.clone(),
                builtin: false,
                overridden: false,
            };
        }
        let (bid, name, default_ins) = BUILTINS[0];
        let (instruction, overridden) = match self.overrides.get(bid) {
            Some(ov) => (ov.clone(), true),
            None => (default_ins.to_string(), false),
        };
        ActionDef {
            id: bid.to_string(),
            name: name.to_string(),
            instruction,
            builtin: true,
            overridden,
        }
    }

    pub fn update_builtin(&mut self, id: &str, instruction: &str) -> Result<(), String> {
        let default = builtin_instruction(id).ok_or_else(|| "未知的内置动作。".to_string())?;
        let clean = validate_instruction(instruction)?;
        if clean == default.trim() {
            self.overrides.remove(id);
        } else {
            self.overrides.insert(id.to_string(), clean);
        }
        Ok(())
    }

    pub fn reset_builtin(&mut self, id: &str) -> Result<(), String> {
        if !is_builtin(id) {
            return Err("未知的内置动作。".into());
        }
        self.overrides.remove(id);
        Ok(())
    }

    pub fn upsert_custom(
        &mut self,
        id: Option<&str>,
        name: &str,
        instruction: &str,
    ) -> Result<String, String> {
        let clean_name = validate_name(name, &self.custom, id)?;
        let clean_ins = validate_instruction(instruction)?;
        if let Some(existing_id) = id {
            let item = self
                .custom
                .iter_mut()
                .find(|c| c.id == existing_id)
                .ok_or_else(|| "找不到要编辑的动作。".to_string())?;
            item.name = clean_name;
            item.instruction = clean_ins;
            return Ok(item.id.clone());
        }
        if self.custom.len() >= MAX_CUSTOM_ACTIONS {
            return Err(format!("自定义动作最多 {MAX_CUSTOM_ACTIONS} 个，请先删除再新增。"));
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let new_id = format!("a-{:x}", nanos & 0xffff_ffff_ffff);
        self.custom.push(CustomAction {
            id: new_id.clone(),
            name: clean_name,
            instruction: clean_ins,
        });
        if !self.order.is_empty() {
            self.order.push(new_id.clone());
        }
        Ok(new_id)
    }

    pub fn delete_custom(&mut self, id: &str) -> Result<(), String> {
        let before = self.custom.len();
        self.custom.retain(|c| c.id != id);
        if self.custom.len() == before {
            return Err("找不到要删除的动作。".into());
        }
        self.order.retain(|o| o != id);
        Ok(())
    }
}

/// Compose the single-shot prompt following ADR-0005 directive framing.
/// Selected material stays wrapped in `<选中文字>` and is NEVER sent automatically.
#[cfg(test)]
pub fn compose_prompt(action: &ActionDef, selected_text: &str) -> String {
    compose_prompt_with_context(&action.name, &action.instruction, selected_text, None, false)
}

/// Compose a concise, human-readable prompt with optional `<参考上下文>` framing.
/// Selected material stays right at the top inside `<选中文字>` and is NEVER sent automatically.
pub fn compose_prompt_with_context(
    _action_name: &str,
    instruction: &str,
    selected_text: &str,
    context: Option<&str>,
    include_context: bool,
) -> String {
    let inst = instruction.trim();
    let ctx = context.map(str::trim).filter(|s| !s.is_empty());
    if include_context && let Some(ctx_text) = ctx {
        format!(
            "{inst}\n\n<选中文字>\n{selected_text}\n</选中文字>\n\n<参考上下文>\n{ctx_text}\n</参考上下文>"
        )
    } else {
        format!("{inst}\n\n<选中文字>\n{selected_text}\n</选中文字>")
    }
}

/// Compose a concise prompt for in-place quick answers (translate / explain / custom follow-up).
pub fn compose_quick_answer_prompt(
    instruction: &str,
    selected_text: &str,
    context: Option<&str>,
    include_context: bool,
) -> String {
    let inst = instruction.trim();
    let has_strict_fmt = inst.contains("只输出") || inst.contains("直接输出");
    let header = if has_strict_fmt {
        inst.to_string()
    } else {
        format!("{inst}\n请直接简洁作答，控制在 300 字以内，不要客套。")
    };
    let ctx = context.map(str::trim).filter(|s| !s.is_empty());
    if include_context && let Some(ctx_text) = ctx {
        format!(
            "{header}\n\n<选中文字>\n{selected_text}\n</选中文字>\n\n<参考上下文>\n{ctx_text}\n</参考上下文>"
        )
    } else {
        format!("{header}\n\n<选中文字>\n{selected_text}\n</选中文字>")
    }
}

/// Build a sharp meta-prompt for predicting the user's next `count` context-grounded follow-up prompts.
pub fn compose_next_prompts_meta_prompt(conversation: &[(String, String)], count: usize) -> String {
    let n = count.clamp(1, 5);
    let mut transcript = String::new();
    for (role, content) in conversation {
        let label = if role.eq_ignore_ascii_case("assistant") {
            "助手"
        } else {
            "用户"
        };
        let snippet: String = content.trim().chars().take(600).collect();
        if !snippet.is_empty() {
            transcript.push_str(label);
            transcript.push('：');
            transcript.push_str(&snippet);
            transcript.push('\n');
        }
    }
    format!(
        "根据下面最近对话内容，预测用户接下来最可能发送的 {n} 条具体指令。\n要求：严格紧扣当前对话主题与语种，每条 8–28 字（或简短英文短语），分别覆盖追问细节、深化方案、立刻落地等不同角度，禁止空泛套话。\n只输出合法 JSON 字符串数组，例如 [\"...\", \"...\", \"...\"]，不要输出任何额外文字或代码块标记。\n\n<对话上下文>\n{transcript}</对话上下文>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_prompt_with_and_without_context_frames_correctly() {
        let with_ctx = compose_prompt_with_context(
            "解释",
            "请简明解释。",
            "Cordis",
            Some("DeepSeek Harness 基于 Cordis 构建。"),
            true,
        );
        assert!(with_ctx.contains("<参考上下文>\nDeepSeek Harness 基于 Cordis 构建。\n</参考上下文>"));
        assert!(with_ctx.contains("<选中文字>\nCordis\n</选中文字>"));

        let without_ctx = compose_prompt_with_context(
            "解释",
            "请简明解释。",
            "Cordis",
            Some("DeepSeek Harness 基于 Cordis 构建。"),
            false,
        );
        assert!(!without_ctx.contains("<参考上下文>"));
        assert!(without_ctx.contains("<选中文字>\nCordis\n</选中文字>"));

        let meta = compose_next_prompts_meta_prompt(
            &[
                ("user".into(), "解释 Tauri WebView2 挂起机制".into()),
                ("assistant".into(), "可通过 TrySuspend 和低内存目标实现。".into()),
            ],
            3,
        );
        assert!(meta.contains("3 条具体指令"));
        assert!(meta.contains("TrySuspend"));

        let qa = compose_quick_answer_prompt("这是什么意思？", "Cordis", Some("DSH 插件架构"), true);
        assert!(qa.contains("控制在 300 字以内"));
        assert!(qa.contains("<选中文字>\nCordis\n</选中文字>"));
        assert!(qa.contains("<参考上下文>\nDSH 插件架构\n</参考上下文>"));
    }

    #[test]
    fn corrupt_file_falls_back_to_builtins_without_modifying_file() {
        let dir = std::env::temp_dir().join("pocketai-actions-corrupt-test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("actions.json");
        fs::write(&path, "{ not valid json").unwrap();
        let catalog = ActionCatalog::load(&path);
        assert!(catalog.load_error.is_some());
        assert_eq!(catalog.list().len(), BUILTINS.len());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not valid json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_action_validation_and_persistence_roundtrip() {
        let dir = std::env::temp_dir().join("pocketai-actions-roundtrip-test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("actions.json");
        let _ = fs::remove_file(&path);

        let mut catalog = ActionCatalog::default();
        assert!(catalog.upsert_custom(None, "翻译", "abc").is_err());
        assert!(catalog.upsert_custom(None, "换行\n名", "abc").is_err());
        assert!(catalog.upsert_custom(None, "", "abc").is_err());
        let id = catalog
            .upsert_custom(None, "代码审查", "请指出潜在 bug 和边界问题。")
            .unwrap();
        catalog.update_builtin("translate", "只翻成英文。").unwrap();
        catalog.save(&path).unwrap();

        let loaded = ActionCatalog::load(&path);
        assert!(loaded.load_error.is_none());
        assert_eq!(loaded.list().len(), BUILTINS.len() + 1);
        assert_eq!(loaded.find("translate").instruction, "只翻成英文。");
        assert_eq!(loaded.find(&id).name, "代码审查");

        let prompt = compose_prompt(&loaded.find("translate"), "你好世界");
        assert!(prompt.starts_with("只翻成英文。"));
        assert!(prompt.contains("<选中文字>\n你好世界\n</选中文字>"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn action_reorder_persists_and_preserves_missing_ids() {
        let dir = std::env::temp_dir().join("pocketai-actions-reorder-test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("actions.json");
        let _ = fs::remove_file(&path);

        let mut catalog = ActionCatalog::default();
        let cid = catalog
            .upsert_custom(None, "逐行代码解释", "逐行解释代码")
            .unwrap();
        catalog.reorder(&[cid.clone(), "polish".into(), "bogus".into(), cid.clone()]);
        catalog.save(&path).unwrap();

        let loaded = ActionCatalog::load(&path);
        let ids: Vec<String> = loaded.list().into_iter().map(|a| a.id).collect();
        assert_eq!(ids[0], cid);
        assert_eq!(ids[1], "polish");
        assert_eq!(ids.len(), BUILTINS.len() + 1);
        assert!(ids.contains(&"translate".to_string()));
        assert!(ids.contains(&"explain".to_string()));

        let _ = fs::remove_dir_all(&dir);
    }
}
