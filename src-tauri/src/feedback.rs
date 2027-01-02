//! User-initiated private feedback submission.
//! Only the user's selected category/tags, typed text, attached screenshots,
//! optional contact, and app version leave the machine — and only after an
//! explicit click or Ctrl+Enter.

use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::json;

pub const ENDPOINT_HOST: &str = "test.doitbenai.cloud";
pub const ENDPOINT_PATH: &str = "/reflex/feedback";
pub const GITHUB_REPO_URL: &str = "https://github.com/DOIT-Ben/pocketAI";
pub const GITHUB_ISSUES_URL: &str = "https://github.com/DOIT-Ben/pocketAI/issues";
pub const MAX_CHARS: usize = 1000;
pub const CONTACT_MAX_CHARS: usize = 100;
pub const MAX_TAGS: usize = 6;
pub const MAX_TAG_CHARS: usize = 24;
pub const MAX_IMAGES: usize = 3;
/// Base64 length ceiling corresponding to ~700 KiB decoded binary image.
pub const MAX_IMAGE_B64_BYTES: usize = 960_000;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FeedbackImage {
    pub name: String,
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SubmitFeedbackResult {
    pub id: String,
    pub saved_images: usize,
}

pub fn is_allowed_external_url(url: &str) -> bool {
    url == GITHUB_REPO_URL
        || url == GITHUB_ISSUES_URL
        || url.starts_with(&format!("{GITHUB_REPO_URL}/"))
        || url.starts_with(&format!("{GITHUB_REPO_URL}#"))
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in tags {
        let t: String = raw.trim().chars().take(MAX_TAG_CHARS).collect();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
            if out.len() >= MAX_TAGS {
                break;
            }
        }
    }
    out
}

pub fn build_payload(
    version: &str,
    category: &str,
    tags: &[String],
    text: &str,
    contact: Option<&str>,
    images: &[FeedbackImage],
) -> Result<String, String> {
    let cleaned_tags = clean_tags(tags);
    let trimmed = text.trim();
    let body = if trimmed.is_empty() {
        if cleaned_tags.is_empty() {
            return Err("请先选择标签或输入反馈内容".into());
        }
        format!("【快速反馈】{}", cleaned_tags.join("、"))
    } else {
        trimmed.to_string()
    };

    if body.chars().count() > MAX_CHARS {
        return Err(format!("反馈内容不能超过 {MAX_CHARS} 字"));
    }

    let cat = match category.trim() {
        "问题" | "建议" | "体验优化" | "其他" => category.trim(),
        _ => "问题",
    };

    let clean_contact = contact.map(str::trim).filter(|s| !s.is_empty());
    if let Some(c) = clean_contact
        && c.chars().count() > CONTACT_MAX_CHARS
    {
        return Err(format!("联系方式不能超过 {CONTACT_MAX_CHARS} 字"));
    }

    if images.len() > MAX_IMAGES {
        return Err(format!("最多只能上传 {MAX_IMAGES} 张截图"));
    }

    #[derive(Serialize)]
    struct Attachment<'a> {
        name: String,
        mime: &'a str,
        data: &'a str,
    }
    #[derive(Serialize)]
    struct Payload<'a> {
        app: &'static str,
        version: String,
        text: String,
        category: &'a str,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        contact: Option<&'a str>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        images: Vec<Attachment<'a>>,
    }
    let mut clean_images = Vec::with_capacity(images.len());
    for (idx, img) in images.iter().enumerate() {
        let mime = img.mime.trim();
        if !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
            return Err("仅支持 PNG、JPEG、WebP 格式图片".into());
        }
        let raw_b64 = img.data.trim();
        let b64 = match raw_b64.split_once(",") {
            Some((prefix, rest)) if prefix.starts_with("data:") => rest.trim(),
            _ => raw_b64,
        };
        if b64.is_empty() {
            return Err("附件图片数据为空，请重新选择".into());
        }
        if b64.len() > MAX_IMAGE_B64_BYTES {
            return Err("单张图片体积过大，请裁剪或换一张重试".into());
        }
        let name: String = if img.name.trim().is_empty() {
            format!("screenshot-{}.webp", idx + 1)
        } else {
            img.name.trim().chars().take(64).collect()
        };
        clean_images.push(Attachment { name, mime, data: b64 });
    }

    let ver = if version.starts_with('v') {
        version.to_string()
    } else {
        format!("v{version}")
    };

    let obj = Payload {
        app: "pocketAI",
        version: ver,
        text: body,
        category: cat,
        tags: cleaned_tags,
        contact: clean_contact,
        images: clean_images,
    };
    let img_bytes: usize = obj.images.iter().map(|i| i.data.len() + i.name.len() + 48).sum();
    let mut buf = Vec::with_capacity(256 + obj.text.len() + img_bytes);
    serde_json::to_writer(&mut buf, &obj).map_err(|_| "构造反馈内容失败".to_string())?;
    String::from_utf8(buf).map_err(|_| "构造反馈内容失败".into())
}

pub fn map_http_status(code: u32) -> Result<(), String> {
    if (200..300).contains(&code) {
        return Ok(());
    }
    let msg = match code {
        429 => "提交过于频繁，请稍后再试".to_string(),
        503 | 507 => "反馈服务暂不可用，请稍后重试".to_string(),
        408 => "请求超时，请检查网络后重试".to_string(),
        413 => "反馈内容或截图体积过大，请减少图片后重试".to_string(),
        400 => "反馈内容格式有误，请检查图片或文字后重试".to_string(),
        _ => format!("服务器返回 {code}"),
    };
    Err(msg)
}

pub fn parse_receipt(body: &[u8], expected_images: usize) -> SubmitFeedbackResult {
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(body)
        && let Some(id) = v
            .get("id")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
    {
        let saved = v
            .get("saved_images")
            .and_then(|x| x.as_u64())
            .map(|n| n as usize)
            .unwrap_or(expected_images);
        return SubmitFeedbackResult {
            id: id.to_string(),
            saved_images: saved,
        };
    }
    SubmitFeedbackResult {
        id: "已收件".to_string(),
        saved_images: expected_images,
    }
}

#[cfg(windows)]
pub fn submit_http_post(
    json_body: &str,
    expected_images: usize,
) -> Result<SubmitFeedbackResult, String> {
    use std::ffi::c_void;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };
    use windows_core::{HSTRING, PCWSTR};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    unsafe {
        let agent = HSTRING::from("pocketAI/2.0");
        let session = Handle(WinHttpOpen(
            &agent,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err("无法初始化网络请求，请检查网络或代理设置后重试".into());
        }
        let _ = WinHttpSetTimeouts(session.0, 15000, 15000, 15000, 15000);

        let host = HSTRING::from(ENDPOINT_HOST);
        let conn = Handle(WinHttpConnect(session.0, &host, 443, 0));
        if conn.0.is_null() {
            return Err("无法连接反馈服务器，请检查网络或代理设置后重试".into());
        }

        let verb = HSTRING::from("POST");
        let path = HSTRING::from(ENDPOINT_PATH);
        let req = Handle(WinHttpOpenRequest(
            conn.0,
            &verb,
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err("无法创建反馈请求，请稍后重试".into());
        }

        let headers: Vec<u16> = "Content-Type: application/json; charset=utf-8\r\n"
            .encode_utf16()
            .collect();
        let bytes = json_body.as_bytes();
        let len = bytes.len() as u32;

        if WinHttpSendRequest(
            req.0,
            Some(&headers),
            Some(bytes.as_ptr() as *const c_void),
            len,
            len,
            0,
        )
        .is_err()
        {
            return Err("网络连接失败，请检查网络或代理设置后重试".into());
        }

        if WinHttpReceiveResponse(req.0, std::ptr::null_mut()).is_err() {
            return Err("等待服务器响应失败，请检查网络或代理设置后重试".into());
        }

        let mut status_code: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut index: u32 = 0;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut size,
            &mut index,
        )
        .is_err()
        {
            return Err("读取服务器响应失败，请稍后重试".into());
        }

        map_http_status(status_code)?;

        // Read bounded JSON receipt body (up to 16 KiB).
        let mut resp_body = Vec::new();
        const MAX_RESP_BYTES: usize = 16 * 1024;
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req.0, &mut avail).is_err() || avail == 0 {
                break;
            }
            let remaining = MAX_RESP_BYTES.saturating_sub(resp_body.len());
            if remaining == 0 {
                break;
            }
            let to_read = (avail as usize).min(remaining).min(4096);
            let mut chunk = vec![0u8; to_read];
            let mut read: u32 = 0;
            if WinHttpReadData(
                req.0,
                chunk.as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut read,
            )
            .is_err()
                || read == 0
            {
                break;
            }
            resp_body.extend_from_slice(&chunk[..read as usize]);
        }

        Ok(parse_receipt(&resp_body, expected_images))
    }
}

#[cfg(target_os = "macos")]
pub fn submit_http_post(
    json_body: &str,
    expected_images: usize,
) -> Result<SubmitFeedbackResult, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let url = format!("https://{ENDPOINT_HOST}{ENDPOINT_PATH}");
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--silent",
            "--show-error",
            "--max-time",
            "15",
            "--connect-timeout",
            "15",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json; charset=utf-8",
            "--data-binary",
            "@-",
            "-w",
            "\n%{http_code}",
            &url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "无法初始化网络请求，请检查网络或代理设置后重试".to_string())?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(json_body.as_bytes())
            .map_err(|_| "发送反馈数据失败，请稍后重试".to_string())?;
    }

    let output = child
        .wait_with_output()
        .map_err(|_| "等待服务器响应失败，请检查网络或代理设置后重试".to_string())?;
    if !output.status.success() {
        return Err("网络连接失败，请检查网络或代理设置后重试".into());
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let (body_part, code_part) = match raw.rsplit_once('\n') {
        Some((b, c)) => (b, c.trim()),
        None => ("", raw.trim()),
    };
    let status_code = code_part
        .parse::<u32>()
        .map_err(|_| "读取服务器响应失败，请稍后重试".to_string())?;
    map_http_status(status_code)?;
    Ok(parse_receipt(body_part.as_bytes(), expected_images))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn submit_http_post(
    _json_body: &str,
    _expected_images: usize,
) -> Result<SubmitFeedbackResult, String> {
    Err("当前平台暂不支持直连提交".into())
}

#[cfg(windows)]
pub fn open_with_shell(target: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows_core::{HSTRING, PCWSTR};
    let op = HSTRING::from("open");
    let file = HSTRING::from(target);
    let res = unsafe {
        ShellExecuteW(
            None,
            &op,
            &file,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        Err("无法打开目标位置".into())
    } else {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub fn open_with_shell(target: &str) -> Result<(), String> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg(target)
        .status()
        .map_err(|_| "无法打开目标位置".to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("无法打开目标位置".into())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn open_with_shell(_target: &str) -> Result<(), String> {
    Err("unsupported platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_feedback_json_with_tags_images_and_four_categories() {
        let tags = vec!["快捷键冲突".into(), "网页缩放".into(), "快捷键冲突".into()];
        let imgs = vec![FeedbackImage {
            name: "shot.png".into(),
            mime: "image/png".into(),
            data: "data:image/png;base64,AAAA".into(),
        }];
        let raw = build_payload("0.1.0", "体验优化", &tags, "  希望增加缩放  ", Some("  "), &imgs)
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["app"], "pocketAI");
        assert_eq!(v["version"], "v0.1.0");
        assert_eq!(v["category"], "体验优化");
        assert_eq!(v["text"], "希望增加缩放");
        assert_eq!(v["tags"], json!(["快捷键冲突", "网页缩放"]));
        assert_eq!(v["images"][0]["data"], "AAAA");
        assert!(v.get("contact").is_none());
    }

    #[test]
    fn allows_tags_only_quick_feedback_and_validates_limits() {
        let tags = vec!["取词/填入失败".into()];
        let raw = build_payload("v0.1.0", "问题", &tags, "   ", Some("a@b.com"), &[]).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["text"], "【快速反馈】取词/填入失败");
        assert_eq!(v["contact"], "a@b.com");

        assert!(build_payload("0.1.0", "问题", &[], "   ", None, &[]).is_err());

        let too_many: Vec<FeedbackImage> = (0..4)
            .map(|i| FeedbackImage {
                name: format!("{i}.png"),
                mime: "image/png".into(),
                data: "AAAA".into(),
            })
            .collect();
        assert!(build_payload("0.1.0", "问题", &[], "hi", None, &too_many).is_err());

        let bad_mime = vec![FeedbackImage {
            name: "x.svg".into(),
            mime: "image/svg+xml".into(),
            data: "AAAA".into(),
        }];
        assert!(build_payload("0.1.0", "问题", &[], "hi", None, &bad_mime).is_err());
    }

    #[test]
    fn parses_receipt_and_validates_status_and_urls() {
        let r = parse_receipt(
            br#"{"ok":true,"id":"FB-20261227-1A2B3C","saved_images":2}"#,
            2,
        );
        assert_eq!(
            r,
            SubmitFeedbackResult {
                id: "FB-20261227-1A2B3C".into(),
                saved_images: 2
            }
        );

        let fallback = parse_receipt(b"", 1);
        assert_eq!(fallback.id, "已收件");
        assert_eq!(fallback.saved_images, 1);

        assert!(map_http_status(201).is_ok());
        assert!(map_http_status(429).unwrap_err().contains("频繁"));
        assert!(is_allowed_external_url(GITHUB_REPO_URL));
        assert!(is_allowed_external_url(GITHUB_ISSUES_URL));
        assert!(is_allowed_external_url("https://github.com/DOIT-Ben/pocketAI#readme"));
        assert!(!is_allowed_external_url("https://evil.example.com/"));
    }
}
