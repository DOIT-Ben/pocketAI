//! Native WebView2 memory management (Low target + TrySuspend / Resume),
//! single-call zoom updates, and ExecuteScript with return value — zero IPC for external sites.

use std::time::Duration;

use tauri::Webview;

#[cfg(windows)]
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
#[cfg(windows)]
use webview2_com::{ExecuteScriptCompletedHandler, TrySuspendCompletedHandler};
#[cfg(windows)]
use windows_core::{Interface, HSTRING, PCWSTR};

/// Lower or restore the renderer's memory usage target without dropping DOM/drafts.
pub fn set_memory_low(webview: &Webview, low: bool) {
    #[cfg(windows)]
    {
        let _ = webview.with_webview(move |wv| unsafe {
            if let Ok(core) = wv.controller().CoreWebView2()
                && let Ok(core19) = core.cast::<ICoreWebView2_19>()
            {
                let level = if low {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = core19.SetMemoryUsageTargetLevel(level);
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (webview, low);
    }
}

/// Suspend a hidden webview to cut background CPU and RAM while preserving DOM & drafts.
/// WebView2 requires the controller to be invisible before TrySuspend succeeds.
pub fn try_suspend(webview: &Webview) {
    #[cfg(windows)]
    {
        let _ = webview.with_webview(move |wv| unsafe {
            let ctrl = wv.controller();
            let _ = ctrl.SetIsVisible(false);
            if let Ok(core) = ctrl.CoreWebView2() {
                if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                    let _ = core19
                        .SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                }
                if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                    let handler = TrySuspendCompletedHandler::create(Box::new(|_hr, _ok| Ok(())));
                    let _ = core3.TrySuspend(&handler);
                }
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = webview;
    }
}

/// Resume a suspended webview and restore Normal memory target before showing it.
pub fn resume(webview: &Webview) {
    #[cfg(windows)]
    {
        let _ = webview.with_webview(move |wv| unsafe {
            let ctrl = wv.controller();
            if let Ok(core) = ctrl.CoreWebView2() {
                if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                    let _ = core3.Resume();
                }
                if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                    let _ = core19
                        .SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                }
            }
            let _ = ctrl.SetIsVisible(true);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = webview;
    }
}

/// One-time zoom initialization on webview creation: enable native Ctrl+Wheel/Ctrl+± controls
/// and apply initial zoom factor in a single COM dispatch.
pub fn init_webview_zoom(webview: &Webview, zoom_percent: u32) {
    let factor = zoom_percent.clamp(70, 150) as f64 / 100.0;
    #[cfg(windows)]
    {
        let _ = webview.with_webview(move |wv| unsafe {
            let ctrl = wv.controller();
            if let Ok(core) = ctrl.CoreWebView2()
                && let Ok(settings) = core.Settings()
            {
                let _ = settings.SetIsZoomControlEnabled(true);
            }
            let _ = ctrl.SetZoomFactor(factor);
        });
    }
    #[cfg(not(windows))]
    {
        let _ = webview.set_zoom(factor);
    }
}

/// Fast zoom update for an already-initialized webview (single call, no redundant COM dispatch).
pub fn set_zoom(webview: &Webview, zoom_percent: u32) {
    let factor = zoom_percent.clamp(70, 150) as f64 / 100.0;
    let _ = webview.set_zoom(factor);
}

/// Execute JavaScript inside an external site webview and return the JSON-encoded result
/// (unquoted if it is a JSON string). Does NOT grant Tauri IPC to the webview.
pub async fn eval_script_result(webview: &Webview, script: String) -> Result<String, String> {
    #[cfg(windows)]
    {
        let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
        let tx = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
        let tx_dispatch = tx.clone();

        let dispatch = webview.with_webview(move |wv| unsafe {
            let core = match wv.controller().CoreWebView2() {
                Ok(c) => c,
                Err(e) => {
                    if let Some(sender) = tx_dispatch.lock().unwrap_or_else(|p| p.into_inner()).take() {
                        let _ = sender.send(Err(e.to_string()));
                    }
                    return;
                }
            };
            let hscript = HSTRING::from(script);
            let tx_cb = tx_dispatch.clone();
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, raw| {
                let outcome = match hr {
                    Ok(()) => Ok(raw),
                    Err(e) => Err(e.to_string()),
                };
                if let Some(sender) = tx_cb.lock().unwrap_or_else(|p| p.into_inner()).take() {
                    let _ = sender.send(outcome);
                }
                Ok(())
            }));
            if let Err(e) = core.ExecuteScript(PCWSTR(hscript.as_ptr()), &handler)
                && let Some(sender) = tx_dispatch.lock().unwrap_or_else(|p| p.into_inner()).take()
            {
                let _ = sender.send(Err(e.to_string()));
            }
        });

        if let Err(e) = dispatch {
            return Err(e.to_string());
        }

        match tokio::time::timeout(Duration::from_secs(3), rx).await {
            Ok(Ok(Ok(raw))) => {
                let parsed = serde_json::from_str::<String>(&raw).unwrap_or(raw);
                Ok(parsed)
            }
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_)) => Err("script callback dropped".into()),
            Err(_) => Err("script timeout".into()),
        }
    }
    #[cfg(target_os = "macos")]
    {
        use block2::RcBlock;
        use objc2::runtime::AnyObject;
        use objc2::AllocAnyThread;
        use objc2_foundation::{
            NSError, NSJSONSerialization, NSJSONWritingOptions, NSString, NSUTF8StringEncoding,
        };
        use objc2_web_kit::WKWebView;

        let (tx, rx) = tokio::sync::oneshot::channel::<Result<String, String>>();
        let tx = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
        let tx_dispatch = tx.clone();

        let dispatch = webview.with_webview(move |wv| unsafe {
            let view: &WKWebView = &*wv.inner().cast();
            let js = NSString::from_str(&script);
            let tx_cb = tx_dispatch.clone();
            let handler = RcBlock::new(move |val: *mut AnyObject, err: *mut NSError| {
                let outcome = if !err.is_null() {
                    Err((*err).localizedDescription().to_string())
                } else if val.is_null() {
                    Ok(String::new())
                } else if let Ok(data) = NSJSONSerialization::dataWithJSONObject_options_error(
                    &*val,
                    NSJSONWritingOptions::FragmentsAllowed,
                ) {
                    let s = NSString::initWithData_encoding(
                        NSString::alloc(),
                        &data,
                        NSUTF8StringEncoding,
                    )
                    .map(|ns| ns.to_string())
                    .unwrap_or_default();
                    Ok(s)
                } else {
                    Ok(String::new())
                };
                if let Some(sender) = tx_cb.lock().unwrap_or_else(|p| p.into_inner()).take() {
                    let _ = sender.send(outcome);
                }
            });
            view.evaluateJavaScript_completionHandler(&js, Some(&handler));
        });

        if let Err(e) = dispatch {
            return Err(e.to_string());
        }

        match tokio::time::timeout(Duration::from_secs(3), rx).await {
            Ok(Ok(Ok(raw))) => {
                let parsed = serde_json::from_str::<String>(&raw).unwrap_or(raw);
                Ok(parsed)
            }
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_)) => Err("script callback dropped".into()),
            Err(_) => Err("script timeout".into()),
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (webview, script);
        Err("unsupported platform".into())
    }
}
