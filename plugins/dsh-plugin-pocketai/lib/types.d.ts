export interface BridgeConfig {
    bridgeUrl?: string;
    bridgeToken?: string;
    configDir?: string;
    defaultClient?: "deepseek" | "doubao" | "qianwen" | "kimi" | string;
    includeContextDefault?: boolean;
    mountRoutes?: boolean;
}
export interface DiscoveredBridge {
    url: string;
    port: number;
    token: string;
    pid: number;
    version: string;
    enabled: boolean;
}
export interface BridgeAskPayload {
    client?: string;
    action?: string;
    instruction?: string;
    text?: string;
    context?: string;
    include_context?: boolean;
    session_mode?: "sidecar" | "current" | "new";
    source?: string;
    open_url?: string;
}
export interface ChatTurn {
    role: "user" | "assistant" | string;
    content: string;
}
export interface BridgeCompletePayload {
    mode?: "next_prompts" | "ghost_complete";
    conversation?: ChatTurn[];
    draft?: string;
    count?: number;
    provider?: "auto" | "ollama" | "web" | "heuristic";
    client?: string;
    user_initiated?: boolean;
}
export interface BridgeQuickAnswerPayload {
    client?: string;
    action?: string;
    instruction?: string;
    text: string;
    context?: string;
    include_context?: boolean;
    provider?: "auto" | "ollama" | "web";
}
export interface BridgeQuickAnswerResult {
    ok: boolean;
    answer: string;
    provider_used: string;
    latency_ms: number;
    conversation_url?: string;
    needs_user_action?: string;
    hint?: string;
}
export interface BridgeCompleteResult {
    ok: boolean;
    mode: string;
    provider_used: string;
    latency_ms: number;
    suggestions: string[];
    completion: string;
    needs_user_action?: string;
    can_open_sidecar: boolean;
    hint?: string;
}
export interface PocketAIBridgeService {
    readonly defaultClient: string;
    refreshDiscovery(): DiscoveredBridge | null;
    health(): Promise<Record<string, unknown>>;
    actions(): Promise<Record<string, unknown>>;
    ask(payload: BridgeAskPayload): Promise<Record<string, unknown>>;
    complete(payload: BridgeCompletePayload): Promise<BridgeCompleteResult>;
    quickAnswer(payload: BridgeQuickAnswerPayload): Promise<BridgeQuickAnswerResult>;
    openPredict(client?: string): Promise<Record<string, unknown>>;
}
/** Minimal Cordis Context subset compatible with both real DSH Host and standalone tests. */
export interface CordisLikeContext {
    logger?: {
        info?: (msg: string) => void;
        warn?: (msg: string) => void;
    };
    provide?: (name: string, value: unknown) => void;
    get?: (name: string) => unknown;
    effect?: (fn: () => void | (() => void | Promise<void>), label?: string) => void;
}
