/**
 * Native DeepSeek Harness (DSH 0.2.x) Host Cordis plugin for pocketAI Local Bridge.
 *
 * - Auto-discovers the running local pocketAI Bridge via `bridge-state.json`
 *   so DSH users never have to paste API keys or bridge tokens manually.
 * - Exposes the `pocketaiBridge` Cordis service to any other DSH plugin.
 * - Registers `/api/pocketai-bridge` prefix routes on real DSH `ctx.webServer`
 *   using `webServer.register({ kind: 'prefix', path, handler })` and enforces
 *   local loopback, `x-pocketai-dsh: 1` CSRF header, same-origin check, and
 *   DSH `ctx.connection.requestRejection(req)` signed-cookie authentication.
 */

import type { IncomingMessage, ServerResponse } from "node:http";
import { PocketAIBridgeHostService } from "./discovery.js";
import type {
  BridgeAskPayload,
  BridgeCompletePayload,
  BridgeConfig,
  BridgeQuickAnswerPayload,
  CordisLikeContext,
  PocketAIBridgeService,
} from "./types.js";

export type {
  BridgeAskPayload,
  BridgeCompletePayload,
  BridgeCompleteResult,
  BridgeConfig,
  BridgeQuickAnswerPayload,
  BridgeQuickAnswerResult,
  ChatTurn,
  DiscoveredBridge,
  PocketAIBridgeService,
} from "./types.js";
export { PocketAIBridgeHostService, discoverLocalBridge, resolvePocketAIConfigDir } from "./discovery.js";

export const name = "pocketai-bridge";
export const inject = ["webServer", "connection"];

export type RouteHandler = (req: IncomingMessage, res: ServerResponse) => Promise<void> | void;

interface DshWebRoute {
  kind: "exact" | "prefix";
  path: string;
  handler: RouteHandler;
}

interface WebServerLike {
  register?: (route: DshWebRoute) => () => void;
  get?: (path: string, handler: RouteHandler) => (() => void) | void;
  post?: (path: string, handler: RouteHandler) => (() => void) | void;
}

interface ConnectionLike {
  requestRejection?: (req: IncomingMessage) => number | undefined;
}

function headerStr(req: IncomingMessage, key: string): string | undefined {
  const val = req.headers?.[key];
  return Array.isArray(val) ? val[0] : val;
}

export function requestRejection(
  req: IncomingMessage,
  authorize?: (req: IncomingMessage) => number | undefined,
): number | undefined {
  const remote = (req.socket?.remoteAddress || "").toLowerCase();
  if (remote && !["127.0.0.1", "::1", "::ffff:127.0.0.1"].includes(remote)) {
    return 403;
  }
  if (headerStr(req, "x-pocketai-dsh") !== "1") {
    return 403;
  }
  const hostHdr = headerStr(req, "host");
  if (typeof hostHdr !== "string" || !hostHdr.trim()) {
    return 403;
  }
  try {
    const hostUrl = new URL(`http://${hostHdr}`);
    if (
      !["localhost", "127.0.0.1", "[::1]"].includes(hostUrl.hostname) ||
      hostUrl.host !== hostHdr.toLowerCase()
    ) {
      return 403;
    }
    const originHdr = headerStr(req, "origin");
    const fetchSite = headerStr(req, "sec-fetch-site");
    if (originHdr !== undefined) {
      const originUrl = new URL(originHdr);
      if (
        (fetchSite !== undefined && fetchSite !== "same-origin") ||
        originUrl.protocol !== "http:" ||
        originUrl.origin !== originHdr ||
        originUrl.host !== hostUrl.host
      ) {
        return 403;
      }
    }
    if (typeof authorize === "function") {
      const rej = authorize(req);
      if (rej !== undefined) return rej === 401 ? 401 : 403;
    }
    return undefined;
  } catch {
    return 403;
  }
}

async function readJsonBody(req: IncomingMessage): Promise<Record<string, unknown>> {
  const chunks: Uint8Array[] = [];
  let total = 0;
  for await (const chunk of req) {
    const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    total += buf.length;
    if (total > 256 * 1024) throw new Error("payload_too_large");
    chunks.push(buf);
  }
  if (!chunks.length) return {};
  return JSON.parse(Buffer.concat(chunks).toString("utf8")) as Record<string, unknown>;
}

function sendJson(res: ServerResponse, status: number, payload: unknown): void {
  const body = JSON.stringify(payload);
  res.statusCode = status;
  res.setHeader("Content-Type", "application/json; charset=utf-8");
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.end(body);
}

/** Single prefix handler compatible with real DSH `ctx.webServer.register({ kind: 'prefix', path, handler })`. */
export function createPrefixHandler(
  service: PocketAIBridgeService,
  options: { authorize?: (req: IncomingMessage) => number | undefined } = {},
): RouteHandler {
  return async (req, res) => {
    const rej = requestRejection(req, options.authorize);
    if (rej !== undefined) {
      req.resume?.();
      sendJson(res, rej, {
        ok: false,
        error: rej === 401 ? "authentication-required" : "local-origin-required",
      });
      return;
    }

    const pathname = (req.url || "/").split("?")[0];
    const method = (req.method || "GET").toUpperCase();

    try {
      if (pathname === "/api/pocketai-bridge/health") {
        if (method !== "GET") return sendJson(res, 405, { ok: false, error: "method_not_allowed" });
        return sendJson(res, 200, await service.health());
      }
      if (pathname === "/api/pocketai-bridge/actions") {
        if (method !== "GET") return sendJson(res, 405, { ok: false, error: "method_not_allowed" });
        return sendJson(res, 200, await service.actions());
      }
      if (pathname === "/api/pocketai-bridge/ask") {
        if (method !== "POST") return sendJson(res, 405, { ok: false, error: "method_not_allowed" });
        const body = (await readJsonBody(req)) as unknown as BridgeAskPayload;
        return sendJson(res, 200, await service.ask(body));
      }
      if (pathname === "/api/pocketai-bridge/complete") {
        if (method !== "POST") return sendJson(res, 405, { ok: false, error: "method_not_allowed" });
        const body = (await readJsonBody(req)) as unknown as BridgeCompletePayload;
        return sendJson(res, 200, await service.complete(body));
      }
      if (pathname === "/api/pocketai-bridge/quick-answer") {
        if (method !== "POST") return sendJson(res, 405, { ok: false, error: "method_not_allowed" });
        const body = (await readJsonBody(req)) as unknown as BridgeQuickAnswerPayload;
        return sendJson(res, 200, await service.quickAnswer(body));
      }
      if (pathname === "/api/pocketai-bridge/open-predict") {
        if (method !== "POST") return sendJson(res, 405, { ok: false, error: "method_not_allowed" });
        const body = await readJsonBody(req);
        const client = typeof body.client === "string" ? body.client : undefined;
        return sendJson(res, 200, await service.openPredict(client));
      }
      sendJson(res, 404, { ok: false, error: "not_found" });
    } catch (err) {
      const msg = String(err instanceof Error ? err.message : err);
      const status = pathname.endsWith("/health") || pathname.endsWith("/actions") ? 503 : 400;
      sendJson(res, status, { ok: false, error: msg });
    }
  };
}

export function apply(ctx: CordisLikeContext, config: BridgeConfig = {}): PocketAIBridgeService {
  const service = new PocketAIBridgeHostService(config);
  ctx.provide?.("pocketaiBridge", service);
  ctx.logger?.info?.("[dsh-plugin-pocketai] pocketaiBridge service registered");

  if (config.mountRoutes !== false) {
    const webServer = (typeof ctx.get === "function"
      ? (ctx.get("webServer") as WebServerLike | undefined)
      : (ctx as unknown as { webServer?: WebServerLike }).webServer);
    const connection = (typeof ctx.get === "function"
      ? (ctx.get("connection") as ConnectionLike | undefined)
      : (ctx as unknown as { connection?: ConnectionLike }).connection);
    const authorize =
      connection && typeof connection.requestRejection === "function"
        ? (req: IncomingMessage) => connection.requestRejection!(req)
        : undefined;

    if (webServer && typeof webServer.register === "function") {
      const handler = createPrefixHandler(service, { authorize });
      if (typeof ctx.effect === "function") {
        ctx.effect(
          () => webServer.register!({ kind: "prefix", path: "/api/pocketai-bridge", handler }),
          "pocketai-bridge: webServer prefix routes",
        );
      } else {
        webServer.register({ kind: "prefix", path: "/api/pocketai-bridge", handler });
      }
    }
  }

  return service;
}
