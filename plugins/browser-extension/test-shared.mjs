import test from "node:test";
import assert from "node:assert/strict";
import "./shared.js";

const shared = globalThis.PocketAIBridgeShared;

test("parseBridgeConfigPaste parses JSON config and plain hex token", () => {
  const fromJson = shared.parseBridgeConfigPaste(
    '{"url":"http://127.0.0.1:37123","token":"abcdef0123456789abcdef0123456789"}'
  );
  assert.deepEqual(fromJson, {
    bridgeUrl: "http://127.0.0.1:37123",
    bridgeToken: "abcdef0123456789abcdef0123456789",
  });

  const fromHex = shared.parseBridgeConfigPaste("0123456789abcdef0123456789abcdef");
  assert.equal(fromHex.bridgeUrl, shared.DEFAULT_BRIDGE_URL);
  assert.equal(fromHex.bridgeToken, "0123456789abcdef0123456789abcdef");

  assert.equal(shared.parseBridgeConfigPaste("not valid"), null);
});

test("normalizeBridgeUrl restricts to loopback only", () => {
  assert.equal(shared.normalizeBridgeUrl("http://127.0.0.1:40000/"), "http://127.0.0.1:40000");
  assert.equal(shared.normalizeBridgeUrl("http://localhost:37123"), "http://localhost:37123");
  assert.equal(shared.normalizeBridgeUrl("https://evil.example"), shared.DEFAULT_BRIDGE_URL);
});

test("buildBridgeUri encodes text, optional context, and sidecar mode", () => {
  const uri = shared.buildBridgeUri({
    client: "kimi",
    action: "translate",
    text: "zero copy",
    context: "bridge context",
    include_context: true,
    session_mode: "sidecar",
  });
  assert.ok(uri.startsWith("pocketai://ask?"));
  assert.ok(uri.includes("client=kimi"));
  assert.ok(uri.includes("include_context=1"));
  assert.ok(uri.includes("session_mode=sidecar"));

  const withoutCtx = shared.buildBridgeUri({
    text: "hello",
    context: "secret",
    include_context: false,
  });
  assert.ok(!withoutCtx.includes("include_context=1"));
  assert.ok(!withoutCtx.includes("secret"));
});

test("detectChatSite identifies DSH and major web LLM sites", () => {
  assert.equal(shared.detectChatSite("http://127.0.0.1:3080/session/1", false), "dsh");
  assert.equal(shared.detectChatSite("https://chat.deepseek.com/a/chat/s/1", false), "deepseek");
  assert.equal(shared.detectChatSite("https://chatgpt.com/c/123", false), "chatgpt");
  assert.equal(shared.detectChatSite("https://claude.ai/chat/123", false), "claude");
  assert.equal(shared.detectChatSite("https://example.com/docs", false), null);
});

test("dedupSuggestions deduplicates and respects limit", () => {
  assert.deepEqual(shared.dedupSuggestions(["A", "B", "A", "C", "D"], 3), ["A", "B", "C"]);
});
