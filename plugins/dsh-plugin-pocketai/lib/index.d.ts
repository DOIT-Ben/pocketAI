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
import type { BridgeConfig, CordisLikeContext, PocketAIBridgeService } from "./types.js";
export type { BridgeAskPayload, BridgeCompletePayload, BridgeCompleteResult, BridgeConfig, BridgeQuickAnswerPayload, BridgeQuickAnswerResult, ChatTurn, DiscoveredBridge, PocketAIBridgeService, } from "./types.js";
export { PocketAIBridgeHostService, discoverLocalBridge, resolvePocketAIConfigDir } from "./discovery.js";
export declare const name = "pocketai-bridge";
export declare const inject: string[];
export type RouteHandler = (req: IncomingMessage, res: ServerResponse) => Promise<void> | void;
export declare function requestRejection(req: IncomingMessage, authorize?: (req: IncomingMessage) => number | undefined): number | undefined;
/** Single prefix handler compatible with real DSH `ctx.webServer.register({ kind: 'prefix', path, handler })`. */
export declare function createPrefixHandler(service: PocketAIBridgeService, options?: {
    authorize?: (req: IncomingMessage) => number | undefined;
}): RouteHandler;
export declare function apply(ctx: CordisLikeContext, config?: BridgeConfig): PocketAIBridgeService;
