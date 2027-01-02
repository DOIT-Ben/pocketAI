//! Contextual next-prompt prediction parsing, heuristic fallback, and
//! Ollama / Web-LLM orchestration for `/complete` and `/quick-answer`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::actions;

use super::ollama::ollama_generate;
use super::{
    BridgeCompleteRequest, BridgeCompleteResponse, BridgeHandler, BridgeQuickAnswerRequest,
    BridgeQuickAnswerResponse, BridgeShared, ChatTurn, WEB_PREDICT_COOLDOWN,
};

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

pub(super) async fn process_complete(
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
