(function (root) {
  "use strict";

  const DEFAULT_BRIDGE_URL = "http://127.0.0.1:37123";
  const CLIENTS = [
    { id: "deepseek", name: "DeepSeek" },
    { id: "doubao", name: "豆包" },
    { id: "qianwen", name: "千问" },
    { id: "kimi", name: "Kimi" },
  ];

  const DEFAULT_SETTINGS = {
    bridgeUrl: DEFAULT_BRIDGE_URL,
    bridgeToken: "",
    client: "deepseek",
    selectionBarEnabled: true,
    includeContextDefault: true,
    sidecarDefault: true,
    autoPredictEnabled: true,
  };

  function normalizeBridgeUrl(raw) {
    const t = String(raw || "").trim().replace(/\/+$/, "");
    if (!t) return DEFAULT_BRIDGE_URL;
    if (/^http:\/\/(127\.0\.0\.1|localhost)(:\d+)?$/i.test(t)) return t;
    return DEFAULT_BRIDGE_URL;
  }

  function parseBridgeConfigPaste(raw) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return null;
    try {
      const obj = JSON.parse(trimmed);
      if (obj && typeof obj === "object" && typeof obj.token === "string") {
        return {
          bridgeUrl: normalizeBridgeUrl(obj.url || obj.bridgeUrl || DEFAULT_BRIDGE_URL),
          bridgeToken: obj.token.trim(),
        };
      }
    } catch (_) {
      // Fall through to plain token detection.
    }
    if (/^[0-9a-f]{16,64}$/i.test(trimmed)) {
      return { bridgeUrl: DEFAULT_BRIDGE_URL, bridgeToken: trimmed };
    }
    return null;
  }

  function truncateText(text, maxChars) {
    const s = String(text || "").replace(/\s+\n/g, "\n").trim();
    if (s.length <= maxChars) return s;
    return s.slice(0, maxChars - 1) + "…";
  }

  function buildBridgeUri(req) {
    const params = new URLSearchParams();
    if (req.client) params.set("client", req.client);
    if (req.action) params.set("action", req.action);
    if (req.instruction) params.set("instruction", truncateText(req.instruction, 800));
    if (req.text) params.set("text", truncateText(req.text, 1800));
    if (req.include_context && req.context) {
      params.set("include_context", "1");
      params.set("context", truncateText(req.context, 900));
    }
    params.set("session_mode", req.session_mode || "sidecar");
    params.set("source", req.source || "browser");
    return `pocketai://ask?${params.toString()}`;
  }

  function detectChatSite(href, hasDshMarker) {
    const u = String(href || "").toLowerCase();
    if (hasDshMarker || /^http:\/\/(127\.0\.0\.1|localhost):308\d/.test(u)) return "dsh";
    if (u.includes("chatgpt.com") || u.includes("chat.openai.com")) return "chatgpt";
    if (u.includes("chat.deepseek.com")) return "deepseek";
    if (u.includes("claude.ai")) return "claude";
    if (u.includes("gemini.google.com")) return "gemini";
    if (u.includes("kimi.com") || u.includes("kimi.moonshot.cn")) return "kimi";
    if (u.includes("doubao.com")) return "doubao";
    if (u.includes("qianwen.com") || u.includes("tongyi.aliyun.com")) return "qianwen";
    return null;
  }

  function dedupSuggestions(items, limit) {
    const max = Math.max(1, Math.min(5, limit || 3));
    const seen = new Set();
    const out = [];
    for (const raw of items || []) {
      const s = String(raw || "").trim();
      if (!s || seen.has(s)) continue;
      seen.add(s);
      out.push(s);
      if (out.length >= max) break;
    }
    return out;
  }

  function buildNextPromptsSidecarText(conversation) {
    const turns = (conversation || []).slice(-4);
    const lines = turns
      .map((t) => `${t.role === "assistant" ? "助手" : "用户"}：${truncateText(t.content, 450)}`)
      .join("\n");
    return lines || "请结合当前对话给出 3 条最值得继续追问的下一步指令。";
  }

  const api = {
    DEFAULT_BRIDGE_URL,
    CLIENTS,
    DEFAULT_SETTINGS,
    normalizeBridgeUrl,
    parseBridgeConfigPaste,
    truncateText,
    buildBridgeUri,
    detectChatSite,
    dedupSuggestions,
    buildNextPromptsSidecarText,
  };

  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  }
  root.PocketAIBridgeShared = api;
})(typeof globalThis !== "undefined" ? globalThis : this);
