import test from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import vm from "node:vm";
import { apply, createPrefixHandler, discoverLocalBridge } from "../lib/index.js";

test("dsh-plugin-pocketai integrates with real DSH webServer.register(prefix), connection fence, and client ModuleLoader", async () => {
  const token = "11223344556677889900aabbccddeeff";
  const fakePocketAI = http.createServer((req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const body = chunks.length ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : null;
      if (req.url === "/v1/bridge/health") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ ok: true, app: "pocketAI", version: "0.1.0", port: 37123 }));
        return;
      }
      if (req.headers.authorization !== `Bearer ${token}`) {
        res.writeHead(401, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ ok: false, error: "unauthorized" }));
        return;
      }
      if (req.url === "/v1/bridge/ask") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(JSON.stringify({ ok: true, received: body }));
        return;
      }
      if (req.url === "/v1/bridge/complete") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(
          JSON.stringify({
            ok: true,
            mode: "next_prompts",
            provider_used: "web:deepseek",
            latency_ms: 420,
            suggestions: ["继续验证边界", "补充单测", "输出总结"],
            completion: "",
            can_open_sidecar: true,
          }),
        );
        return;
      }
      if (req.url === "/v1/bridge/quick-answer") {
        res.writeHead(200, { "Content-Type": "application/json" });
        res.end(
          JSON.stringify({
            ok: true,
            answer: "Cordis 是 DSH 使用的轻量级插件与依赖注入框架。",
            provider_used: "web:deepseek",
            latency_ms: 380,
          }),
        );
        return;
      }
      res.writeHead(404);
      res.end();
    });
  });

  await new Promise((r) => fakePocketAI.listen(0, "127.0.0.1", r));
  const { port } = fakePocketAI.address();

  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "dsh-pocketai-test-"));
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

  const provided = new Map();
  let registeredRoute = null;
  const disposers = [];
  const fakeCtx = {
    provide: (k, v) => provided.set(k, v),
    webServer: {
      register: (route) => {
        registeredRoute = route;
        return () => {
          registeredRoute = null;
        };
      },
    },
    connection: {
      requestRejection: (req) => (req.headers["cookie"] === "dsh=ok" ? undefined : 401),
    },
    effect: (fn) => {
      const d = fn();
      if (typeof d === "function") disposers.push(d);
    },
  };

  try {
    const discovered = discoverLocalBridge(tmpDir);
    assert.equal(discovered.port, port);

    const svc = apply(fakeCtx, { configDir: tmpDir, defaultClient: "deepseek" });
    assert.equal(provided.get("pocketaiBridge"), svc);
    assert.ok(registeredRoute);
    assert.equal(registeredRoute.kind, "prefix");
    assert.equal(registeredRoute.path, "/api/pocketai-bridge");

    // 1. Missing CSRF header -> 403
    const makeRes = () => ({
      statusCode: 0,
      headers: {},
      body: "",
      setHeader(k, v) {
        this.headers[k.toLowerCase()] = v;
      },
      end(s) {
        this.body = s;
      },
    });
    const r403 = makeRes();
    await registeredRoute.handler(
      { url: "/api/pocketai-bridge/health", method: "GET", headers: { host: "127.0.0.1:3080" }, socket: { remoteAddress: "127.0.0.1" } },
      r403,
    );
    assert.equal(r403.statusCode, 403);

    // 2. Missing DSH signed cookie -> 401 via connection.requestRejection
    const r401 = makeRes();
    await registeredRoute.handler(
      {
        url: "/api/pocketai-bridge/health",
        method: "GET",
        headers: { host: "127.0.0.1:3080", "x-pocketai-dsh": "1" },
        socket: { remoteAddress: "127.0.0.1" },
      },
      r401,
    );
    assert.equal(r401.statusCode, 401);

    // 3. Valid same-origin + DSH cookie + CSRF header -> 200 without leaking token
    const r200 = makeRes();
    await registeredRoute.handler(
      {
        url: "/api/pocketai-bridge/health",
        method: "GET",
        headers: {
          host: "127.0.0.1:3080",
          origin: "http://127.0.0.1:3080",
          "sec-fetch-site": "same-origin",
          "x-pocketai-dsh": "1",
          cookie: "dsh=ok",
        },
        socket: { remoteAddress: "127.0.0.1" },
      },
      r200,
    );
    assert.equal(r200.statusCode, 200);
    assert.ok(r200.body.includes("pocketAI"));
    assert.ok(!r200.body.includes(token));

    // 4. Direct service ask & complete contract
    const askRes = await svc.ask({
      text: "Cordis",
      context: "DSH host plugin",
      include_context: true,
      action: "explain",
    });
    assert.equal(askRes.ok, true);
    assert.equal(askRes.received.source, "dsh");
    assert.equal(askRes.received.session_mode, "sidecar");

    const compRes = await svc.complete({
      conversation: [{ role: "assistant", content: "已完成实现" }],
      user_initiated: true,
    });
    assert.equal(compRes.ok, true);
    assert.equal(compRes.suggestions.length, 3);

    const qaRes = await svc.quickAnswer({
      action: "explain",
      text: "Cordis",
      context: "DSH host plugin",
      include_context: true,
    });
    assert.equal(qaRes.ok, true);
    assert.ok(qaRes.answer.includes("Cordis"));

    // Verify /api/pocketai-bridge/quick-answer route enforces CSRF/cookie and proxies cleanly
    const rQa = makeRes();
    const qaReqBody = JSON.stringify({ action: "explain", text: "Cordis", include_context: false });
    await registeredRoute.handler(
      {
        url: "/api/pocketai-bridge/quick-answer",
        method: "POST",
        headers: {
          host: "127.0.0.1:3080",
          origin: "http://127.0.0.1:3080",
          "sec-fetch-site": "same-origin",
          "x-pocketai-dsh": "1",
          cookie: "dsh=ok",
        },
        socket: { remoteAddress: "127.0.0.1" },
        async *[Symbol.asyncIterator]() {
          yield Buffer.from(qaReqBody, "utf8");
        },
      },
      rQa,
    );
    assert.equal(rQa.statusCode, 200);
    assert.ok(rQa.body.includes("Cordis"));

    // 5. Verify client.js registers itself under exact package id in window.__ModuleLoader__
    const clientCode = fs.readFileSync(
      path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "..", "client.js"),
      "utf8",
    );
    let loadedModule = null;
    const sandbox = {
      window: {
        __ModuleLoader__: {
          load(entry) {
            loadedModule = entry;
          },
        },
      },
    };
    vm.runInNewContext(clientCode, sandbox);
    assert.equal(loadedModule.id, "dsh-plugin-pocketai");
    const mod = loadedModule.factory(() => {});
    assert.equal(mod.name, "dsh-plugin-pocketai");
    assert.equal(typeof mod.apply, "function");

    // 6. Verify prefix handler standalone factory + Cordis effect disposal
    assert.equal(typeof createPrefixHandler(svc), "function");
    for (const d of disposers) d();
    assert.equal(registeredRoute, null);
  } finally {
    fakePocketAI.close();
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
