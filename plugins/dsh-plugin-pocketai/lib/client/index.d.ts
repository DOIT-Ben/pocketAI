/**
 * Native DSH Client Cordis plugin for pocketAI Local Bridge.
 *
 * Mounts an isolated Shadow DOM companion overlay inside the DSH Web UI:
 * - Highlight any text in a DSH session -> pop a minimal pill ("问 pocketAI",
 *   "翻译", "解释", "[附带本会话上下文]") that dispatches straight into
 *   pocketAI's isolated sidecar slot without polluting the DSH main session.
 * - Turn-end Next-Prompt suggestion chips above the DSH composer via same-origin
 *   `/api/pocketai-bridge/complete`.
 * - Disposes 100% of DOM nodes, observers, and event listeners on `ctx.effect` cleanup.
 */
import type { CordisLikeContext } from "../types.js";
export declare const name = "dsh-plugin-pocketai-client";
export declare const inject: string[];
export interface DshClientBridgeConfig {
    apiBase?: string;
    defaultClient?: string;
    includeContextDefault?: boolean;
    autoPredict?: boolean;
}
export declare function mountDshPocketAIOverlay(config?: DshClientBridgeConfig): () => void;
export declare function apply(ctx: CordisLikeContext, config?: DshClientBridgeConfig): void;
