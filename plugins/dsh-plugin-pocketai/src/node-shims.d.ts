declare module "node:fs" {
  export interface StatsLike {
    mtimeMs: number;
    size: number;
  }
  export function existsSync(path: string): boolean;
  export function readFileSync(path: string, encoding: "utf8"): string;
  export function statSync(path: string): StatsLike;
  const fsDefault: {
    existsSync: typeof existsSync;
    readFileSync: typeof readFileSync;
    statSync: typeof statSync;
  };
  export default fsDefault;
}

declare module "node:os" {
  export function homedir(): string;
  const osDefault: { homedir: typeof homedir };
  export default osDefault;
}

declare module "node:path" {
  export function join(...paths: string[]): string;
  const pathDefault: { join: typeof join };
  export default pathDefault;
}

declare module "node:http" {
  export interface IncomingMessage extends AsyncIterable<Uint8Array | string> {
    url?: string;
    method?: string;
    headers: Record<string, string | string[] | undefined>;
    socket?: { remoteAddress?: string };
    resume?: () => void;
  }
  export interface ServerResponse {
    statusCode: number;
    setHeader(name: string, value: string): void;
    end(chunk?: string | Uint8Array): void;
  }
}

declare const process: {
  platform: string;
  env: Record<string, string | undefined>;
};

declare const Buffer: {
  isBuffer(obj: unknown): obj is Uint8Array;
  from(input: string | Uint8Array): Uint8Array;
  concat(list: Uint8Array[]): { toString(encoding?: string): string };
};
