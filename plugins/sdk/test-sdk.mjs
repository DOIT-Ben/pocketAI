import test from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { PocketAIBridge, discoverBridge } from "./pocketai-bridge.mjs";

test("discoverBridge reads bridge-state.json and PocketAIBridge calls health/ask/complete", async () => {
  const token = "deadbeef0123456789abcdef01234567";
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const body = chunks.length ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : null;
      if (req.url === "/v1/bridge/health") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ ok: true, app: "pocketAI" }));
        return;
      }
      if (req.headers.authorization !== `Bearer ${token}`) {
        res.writeHead(401, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ ok: false, error: "unauthorized" }));
        return;
      }
      if (req.url === "/v1/bridge/ask") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ ok: true, echo: body }));
        return;
      }
      if (req.url === "/v1/bridge/complete") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(
          JSON.stringify({
            ok: true,
            mode: body.mode,
            provider_used: "heuristic",
            latency_ms: 1,
            suggestions: ["建议 1", "建议 2"],
            completion: "",
            can_open_sidecar: true,
          }),
        );
        return;
      }
      res.writeHead(404);
      res.end();
    });
  });

  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "pocketai-sdk-test-"));
  fs.writeFileSync(
    path.join(tmpDir, "bridge-state.json"),
    JSON.stringify({
      url: `http://127.0.0.1:${port}`,
      port,
      token,
      pid: process.pid,
      version: "0.1.0",
      enabled: true,
    }),
  );

  try {
    const state = discoverBridge(tmpDir);
    assert.equal(state.port, port);
    assert.equal(state.token, token);

    const client = PocketAIBridge.fromLocal(tmpDir);
    const h = await client.health();
    assert.equal(h.ok, true);

    const asked = await client.ask({
      text: "Cordis",
      context: "DSH plugin architecture",
      include_context: true,
      action: "explain",
    });
    assert.equal(asked.ok, true);
    assert.equal(asked.echo.session_mode, "sidecar");
    assert.equal(asked.echo.include_context, true);

    const comp = await client.complete({
      conversation: [{ role: "assistant", content: "测试对话" }],
    });
    assert.equal(comp.ok, true);
    assert.deepEqual(comp.suggestions, ["建议 1", "建议 2"]);

    const uri = PocketAIBridge.buildUri({ text: "hello", action: "translate", include_context: true, context: "ctx" });
    assert.ok(uri.startsWith("pocketai://ask?"));
    assert.ok(uri.includes("include_context=1"));
  } finally {
    server.close();
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
