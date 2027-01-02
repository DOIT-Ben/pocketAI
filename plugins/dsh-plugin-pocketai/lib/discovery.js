import fs from "node:fs";
import os from "node:os";
import path from "node:path";
export const DEFAULT_BRIDGE_URL = "http://127.0.0.1:37123";
export function resolvePocketAIConfigDir(custom) {
    if (custom && custom.trim())
        return custom.trim();
    const envDir = process.env.POCKETAI_CONFIG_DIR?.trim();
    if (envDir)
        return envDir;
    if (process.platform === "win32") {
        const appData = process.env.APPDATA || path.join(os.homedir(), "AppData", "Roaming");
        return path.join(appData, "cloud.doitbenai.pocketai");
    }
    if (process.platform === "darwin") {
        return path.join(os.homedir(), "Library", "Application Support", "cloud.doitbenai.pocketai");
    }
    return path.join(process.env.XDG_CONFIG_HOME || path.join(os.homedir(), ".config"), "cloud.doitbenai.pocketai");
}
let discoveryCache = null;
export function discoverLocalBridge(configDir) {
    const file = path.join(resolvePocketAIConfigDir(configDir), "bridge-state.json");
    let stat;
    try {
        stat = fs.statSync(file);
    }
    catch {
        if (discoveryCache?.file === file)
            discoveryCache = null;
        return null;
    }
    if (discoveryCache &&
        discoveryCache.file === file &&
        discoveryCache.mtimeMs === stat.mtimeMs &&
        discoveryCache.size === stat.size) {
        return discoveryCache.value;
    }
    try {
        const raw = fs.readFileSync(file, "utf8").replace(/^\uFEFF/, "");
        const obj = JSON.parse(raw);
        if (!obj || typeof obj.url !== "string" || typeof obj.token !== "string") {
            discoveryCache = { file, mtimeMs: stat.mtimeMs, size: stat.size, value: null };
            return null;
        }
        const parsed = {
            url: obj.url.replace(/\/+$/, ""),
            port: Number(obj.port || 0),
            token: obj.token.trim(),
            pid: Number(obj.pid || 0),
            version: String(obj.version || ""),
            enabled: obj.enabled !== false,
        };
        discoveryCache = { file, mtimeMs: stat.mtimeMs, size: stat.size, value: parsed };
        return parsed;
    }
    catch {
        discoveryCache = { file, mtimeMs: stat.mtimeMs, size: stat.size, value: null };
        return null;
    }
}
export class PocketAIBridgeHostService {
    defaultClient;
    cfg;
    cached = null;
    constructor(config = {}) {
        this.cfg = config;
        this.defaultClient = config.defaultClient || "deepseek";
        this.cached = discoverLocalBridge(config.configDir);
    }
    refreshDiscovery() {
        this.cached = discoverLocalBridge(this.cfg.configDir);
        return this.cached;
    }
    resolveEndpoint() {
        const live = this.refreshDiscovery();
        const url = (this.cfg.bridgeUrl || live?.url || DEFAULT_BRIDGE_URL).replace(/\/+$/, "");
        const token = (this.cfg.bridgeToken || live?.token || "").trim();
        return { url, token };
    }
    async request(pathname, method, body, needAuth, timeoutMs = 22_000) {
        const { url, token } = this.resolveEndpoint();
        const headers = {};
        if (needAuth) {
            if (!token) {
                throw new Error("pocketAI Bridge 未运行或未找到本机密钥（bridge-state.json）");
            }
            headers.Authorization = `Bearer ${token}`;
        }
        if (body !== undefined) {
            headers["Content-Type"] = "application/json";
        }
        const ctrl = new AbortController();
        const timer = setTimeout(() => ctrl.abort(), timeoutMs);
        try {
            const res = await fetch(`${url}${pathname}`, {
                method,
                headers,
                body: body !== undefined ? JSON.stringify(body) : undefined,
                signal: ctrl.signal,
            });
            const data = (await res.json().catch(() => ({ ok: false, error: `http_${res.status}` })));
            if (!res.ok) {
                throw new Error(data.error || `HTTP ${res.status}`);
            }
            return data;
        }
        finally {
            clearTimeout(timer);
        }
    }
    health() {
        return this.request("/v1/bridge/health", "GET", undefined, false);
    }
    actions() {
        return this.request("/v1/bridge/actions", "GET", undefined, true);
    }
    ask(payload) {
        return this.request("/v1/bridge/ask", "POST", {
            client: this.defaultClient,
            session_mode: "sidecar",
            source: "dsh",
            ...payload,
        }, true);
    }
    complete(payload) {
        return this.request("/v1/bridge/complete", "POST", {
            mode: "next_prompts",
            provider: "auto",
            count: 3,
            client: this.defaultClient,
            ...payload,
        }, true, 40_000);
    }
    quickAnswer(payload) {
        return this.request("/v1/bridge/quick-answer", "POST", {
            provider: "auto",
            client: this.defaultClient,
            ...payload,
        }, true, 45_000);
    }
    openPredict(client) {
        return this.request("/v1/bridge/open-predict", "POST", { client: client || this.defaultClient }, true);
    }
}
