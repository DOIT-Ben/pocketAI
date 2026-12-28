import fs from "node:fs";
import path from "node:path";
import os from "node:os";

export const DEFAULT_BRIDGE_URL = "http://127.0.0.1:37123";

export function defaultConfigDir() {
  if (process.env.POCKETAI_CONFIG_DIR && process.env.POCKETAI_CONFIG_DIR.trim()) {
    return process.env.POCKETAI_CONFIG_DIR.trim();
  }
  if (process.platform === "win32") {
    const appData = process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
    return path.join(appData, "cloud.doitbenai.pocketai");
  }
  if (process.platform === "darwin") {
    return path.join(os.homedir(), "Library", "Application Support", "cloud.doitbenai.pocketai");
  }
  return path.join(
    process.env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config"),
    "cloud.doitbenai.pocketai",
  );
}

export function discoverBridge(configDir = defaultConfigDir()) {
  const stateFile = path.join(configDir, "bridge-state.json");
  if (!fs.existsSync(stateFile)) return null;
  try {
    const raw = fs.readFileSync(stateFile, "utf8").replace(/^\uFEFF/, "");
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed.url !== "string" || typeof parsed.token !== "string") {
      return null;
    }
    return {
      url: parsed.url.replace(/\/+$/, ""),
      port: Number(parsed.port || 0),
      token: parsed.token.trim(),
      pid: Number(parsed.pid || 0),
      version: String(parsed.version || ""),
      enabled: parsed.enabled !== false,
    };
  } catch {
    return null;
  }
}

export class PocketAIBridge {
  constructor(options = {}) {
    const discovered = !options.url || !options.token ? discoverBridge(options.configDir) : null;
    this.url = String(options.url || discovered?.url || DEFAULT_BRIDGE_URL).replace(/\/+$/, "");
    this.token = String(options.token || discovered?.token || "").trim();
    this.timeoutMs = Number(options.timeoutMs || 22000);
  }

  static fromLocal(configDir) {
    const state = discoverBridge(configDir);
    if (!state) {
      throw new Error("未找到运行中的 pocketAI 本地桥接状态文件（bridge-state.json）");
    }
    return new PocketAIBridge({ url: state.url, token: state.token });
  }

  static buildUri(req) {
    const params = new URLSearchParams();
    if (req.client) params.set("client", req.client);
    if (req.action) params.set("action", req.action);
    if (req.instruction) params.set("instruction", req.instruction);
    if (req.text) params.set("text", req.text);
    if (req.include_context && req.context) {
      params.set("include_context", "1");
      params.set("context", req.context);
    }
    params.set("session_mode", req.session_mode || "sidecar");
    if (req.source) params.set("source", req.source);
    return `pocketai://ask?${params.toString()}`;
  }

  async _request(pathname, method, body, needAuth = true) {
    const headers = {};
    if (needAuth) {
      if (!this.token) throw new Error("缺少 pocketAI Bridge Token");
      headers.Authorization = `Bearer ${this.token}`;
    }
    if (body !== undefined) {
      headers["Content-Type"] = "application/json";
    }
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), this.timeoutMs);
    try {
      const res = await fetch(`${this.url}${pathname}`, {
        method,
        headers,
        body: body !== undefined ? JSON.stringify(body) : undefined,
        signal: ctrl.signal,
      });
      const json = await res.json().catch(() => ({ ok: false, error: `http_${res.status}` }));
      if (!res.ok) {
        const err = new Error(json?.error || `HTTP ${res.status}`);
        err.status = res.status;
        err.payload = json;
        throw err;
      }
      return json;
    } finally {
      clearTimeout(timer);
    }
  }

  health() {
    return this._request("/v1/bridge/health", "GET", undefined, false);
  }

  actions() {
    return this._request("/v1/bridge/actions", "GET", undefined, true);
  }

  ask(req) {
    return this._request(
      "/v1/bridge/ask",
      "POST",
      {
        session_mode: "sidecar",
        include_context: false,
        ...req,
      },
      true,
    );
  }

  complete(req) {
    return this._request(
      "/v1/bridge/complete",
      "POST",
      {
        mode: "next_prompts",
        provider: "auto",
        count: 3,
        ...req,
      },
      true,
    );
  }

  quickAnswer(req) {
    return this._request(
      "/v1/bridge/quick-answer",
      "POST",
      {
        provider: "auto",
        include_context: false,
        ...req,
      },
      true,
    );
  }

  openPredict(client = "deepseek") {
    return this._request("/v1/bridge/open-predict", "POST", { client }, true);
  }
}
