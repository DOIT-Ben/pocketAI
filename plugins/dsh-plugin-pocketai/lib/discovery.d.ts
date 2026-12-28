import type { BridgeAskPayload, BridgeCompletePayload, BridgeCompleteResult, BridgeConfig, BridgeQuickAnswerPayload, BridgeQuickAnswerResult, DiscoveredBridge, PocketAIBridgeService } from "./types.js";
export declare const DEFAULT_BRIDGE_URL = "http://127.0.0.1:37123";
export declare function resolvePocketAIConfigDir(custom?: string): string;
export declare function discoverLocalBridge(configDir?: string): DiscoveredBridge | null;
export declare class PocketAIBridgeHostService implements PocketAIBridgeService {
    readonly defaultClient: string;
    private readonly cfg;
    private cached;
    constructor(config?: BridgeConfig);
    refreshDiscovery(): DiscoveredBridge | null;
    private resolveEndpoint;
    private request;
    health(): Promise<Record<string, unknown>>;
    actions(): Promise<Record<string, unknown>>;
    ask(payload: BridgeAskPayload): Promise<Record<string, unknown>>;
    complete(payload: BridgeCompletePayload): Promise<BridgeCompleteResult>;
    quickAnswer(payload: BridgeQuickAnswerPayload): Promise<BridgeQuickAnswerResult>;
    openPredict(client?: string): Promise<Record<string, unknown>>;
}
