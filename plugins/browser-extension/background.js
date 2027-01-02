"use strict";

const DEFAULT_URL = "http://127.0.0.1:37123";

let cachedCfg = null;

async function loadBridgeCfg() {
  if (cachedCfg) return cachedCfg;
  const stored = await chrome.storage.local.get({
    bridgeUrl: DEFAULT_URL,
    bridgeToken: "",
  });
  const url = String(stored.bridgeUrl || DEFAULT_URL).trim().replace(/\/+$/, "");
  const token = String(stored.bridgeToken || "").trim();
  cachedCfg = { url, token };
  return cachedCfg;
}

chrome.storage?.onChanged?.addListener((changes, area) => {
  if (area === "local" && (changes.bridgeUrl || changes.bridgeToken)) {
    cachedCfg = null;
  }
});

async function callBridge(path, method, body, needAuth) {
  const { url, token } = await loadBridgeCfg();
  if (needAuth && !token) {
    return { ok: false, error: "missing_token", message: "请先在扩展弹窗粘贴 pocketAI 桥接配置" };
  }
  const headers = {};
  if (needAuth) {
    headers["Authorization"] = `Bearer ${token}`;
  }
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 22000);
  try {
    const res = await fetch(`${url}${path}`, {
      method,
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
      signal: ctrl.signal,
    });
    const data = await res.json().catch(() => ({ ok: false, error: `http_${res.status}` }));
    if (!res.ok) {
      return {
        ok: false,
        status: res.status,
        error: data.error || `http_${res.status}`,
        message:
          res.status === 401
            ? "桥接密钥不匹配，请在 pocketAI 设置页重新复制配置"
            : data.error || `HTTP ${res.status}`,
      };
    }
    return data;
  } catch (err) {
    return {
      ok: false,
      error: "bridge_unreachable",
      message: "未连接到本机 pocketAI，请确认 pocketAI 已运行且已开启本地桥接",
      detail: String(err && err.message ? err.message : err),
    };
  } finally {
    clearTimeout(timer);
  }
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || typeof msg.type !== "string") return false;
  (async () => {
    switch (msg.type) {
      case "BRIDGE_HEALTH":
        return await callBridge("/v1/bridge/health", "GET", undefined, false);
      case "BRIDGE_ACTIONS":
        return await callBridge("/v1/bridge/actions", "GET", undefined, true);
      case "BRIDGE_ASK":
        return await callBridge("/v1/bridge/ask", "POST", msg.payload || {}, true);
      case "BRIDGE_COMPLETE":
        return await callBridge("/v1/bridge/complete", "POST", msg.payload || {}, true);
      case "BRIDGE_QUICK_ANSWER":
        return await callBridge("/v1/bridge/quick-answer", "POST", msg.payload || {}, true);
      case "BRIDGE_OPEN_PREDICT":
        return await callBridge("/v1/bridge/open-predict", "POST", msg.payload || {}, true);
      default:
        return { ok: false, error: "unknown_message" };
    }
  })().then(sendResponse);
  return true;
});
