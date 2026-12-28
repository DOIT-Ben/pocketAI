export const DEFAULT_BRIDGE_URL: string;

export interface BridgeState {
  url: string;
  port: number;
  token: string;
  pid: number;
  version: string;
  enabled: boolean;
}

export interface BridgeAskRequest {
  client?: "deepseek" | "doubao" | "qianwen" | "kimi" | string;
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

export interface BridgeCompleteRequest {
  mode?: "next_prompts" | "ghost_complete";
  conversation?: ChatTurn[];
  draft?: string;
  count?: number;
  provider?: "auto" | "ollama" | "web" | "heuristic";
  client?: string;
  user_initiated?: boolean;
}

export interface BridgeQuickAnswerRequest {
  client?: string;
  action?: string;
  instruction?: string;
  text: string;
  context?: string;
  include_context?: boolean;
  provider?: "auto" | "ollama" | "web";
}

export interface BridgeQuickAnswerResponse {
  ok: boolean;
  answer: string;
  provider_used: string;
  latency_ms: number;
  conversation_url?: string;
  needs_user_action?: string;
  hint?: string;
}

export interface BridgeCompleteResponse {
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

export function defaultConfigDir(): string;
export function discoverBridge(configDir?: string): BridgeState | null;

export class PocketAIBridge {
  url: string;
  token: string;
  timeoutMs: number;
  constructor(options?: { url?: string; token?: string; configDir?: string; timeoutMs?: number });
  static fromLocal(configDir?: string): PocketAIBridge;
  static buildUri(req: BridgeAskRequest): string;
  health(): Promise<Record<string, unknown>>;
  actions(): Promise<Record<string, unknown>>;
  ask(req: BridgeAskRequest): Promise<Record<string, unknown>>;
  complete(req: BridgeCompleteRequest): Promise<BridgeCompleteResponse>;
  quickAnswer(req: BridgeQuickAnswerRequest): Promise<BridgeQuickAnswerResponse>;
  openPredict(client?: string): Promise<Record<string, unknown>>;
}
