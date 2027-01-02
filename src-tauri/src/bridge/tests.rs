use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::actions;

use super::ollama::{loopback_http_request, parse_http_response};
use super::predict::{generate_heuristic_next_prompts, parse_suggestions_from_llm};
use super::server::{ParsedHttpRequest, read_http_request, write_json_response};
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
