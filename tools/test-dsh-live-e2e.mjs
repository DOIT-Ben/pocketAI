import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const DSH_BIN = process.env.DSH_BIN || "dsh";
const DSH_HOME = process.env.DSH_TEST_HOME || path.join(os.tmpdir(), "dsh-pocketai-e2e");
const DSH_PORT = Number(process.env.DSH_TEST_PORT || 3188);
const DSH_URL = `http://127.0.0.1:${DSH_PORT}`;
const PLUGIN_DIR = path.resolve(
  path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")),
  "..",
  "plugins",
  "dsh-plugin-pocketai",
);
const PW_PATH = process.env.PLAYWRIGHT_PATH || "playwright";
const pwSpecifier =
  path.isAbsolute(PW_PATH) || PW_PATH.startsWith(".")
    ? pathToFileURL(path.resolve(PW_PATH)).href
    : PW_PATH;
const { chromium } = await import(pwSpecifier);

// Ensure isolated DSH_HOME/profiles/web has dsh-plugin-pocketai symlinked & enabled in bundles
function ensureIsolatedPluginInstalled() {
  const profDir = path.join(DSH_HOME, "profiles", "web");
  fs.mkdirSync(path.join(profDir, "node_modules"), { recursive: true });
  const linkPath = path.join(profDir, "node_modules", "dsh-plugin-pocketai");
  if (!fs.existsSync(linkPath)) {
    fs.symlinkSync(PLUGIN_DIR, linkPath, "junction");
  }
  const pkgPath = path.join(profDir, "package.json");
  let pkg = {
    name: "dsh-profile-web",
    private: true,
    dependencies: {},
    dsh: { profile: { bundles: ["@deepseek-ai/dsh-base", "@deepseek-ai/dsh-web-app"] } },
  };
  if (fs.existsSync(pkgPath)) {
    try {
      pkg = JSON.parse(fs.readFileSync(pkgPath, "utf8"));
    } catch {}
  }
  pkg.dependencies = pkg.dependencies || {};
  pkg.dependencies["dsh-plugin-pocketai"] = "file:" + PLUGIN_DIR.replace(/\\/g, "/");
  pkg.dsh = pkg.dsh || {};
  pkg.dsh.profile = pkg.dsh.profile || {};
  pkg.dsh.profile.bundles = Array.isArray(pkg.dsh.profile.bundles)
    ? pkg.dsh.profile.bundles
    : ["@deepseek-ai/dsh-base", "@deepseek-ai/dsh-web-app"];
  if (!pkg.dsh.profile.bundles.includes("dsh-plugin-pocketai")) {
    pkg.dsh.profile.bundles.push("dsh-plugin-pocketai");
  }
  fs.writeFileSync(pkgPath, JSON.stringify(pkg, null, 2));
}
ensureIsolatedPluginInstalled();

function sleep(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function waitForServer(url, timeoutMs = 45000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.status >= 200 && res.status < 500) return res.status;
    } catch {}
    await sleep(400);
  }
  throw new Error(`Timed out waiting for DSH Web server at ${url}`);
}

function killTree(pid) {
  if (!pid) return;
  try {
    execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" });
  } catch {}
}

console.log(`Starting real DSH web server on ${DSH_URL} with DSH_HOME=${DSH_HOME}`);
const dshProc = spawn("cmd.exe", ["/c", DSH_BIN, "web", "--host", "127.0.0.1", "--port", String(DSH_PORT), "--no-open"], {
  env: { ...process.env, DSH_HOME },
  stdio: ["ignore", "pipe", "pipe"],
});

const serverLogs = [];
let bootUrl = null;
const captureLog = (chunk) => {
  const s = chunk.toString();
  serverLogs.push(s);
  const m = s.match(/https?:\/\/127\.0\.0\.1:\d+\/\?token=[^\s\r\n]+/);
  if (m && !bootUrl) bootUrl = m[0];
};
dshProc.stdout.on("data", captureLog);
dshProc.stderr.on("data", captureLog);

let browser;
try {
  const status = await waitForServer(DSH_URL);
  for (let i = 0; i < 20 && !bootUrl; i++) await sleep(200);
  const targetUrl = bootUrl || DSH_URL;
  console.log(`DSH_WEB_READY status=${status} hasTokenUrl=${Boolean(bootUrl)}`);

  browser = await chromium.launch({
    headless: true,
    channel: "msedge",
  });
  const context = await browser.newContext({ viewport: { width: 1280, height: 820 } });
  const page = await context.newPage();

  const consoleErrors = [];
  const pageErrors = [];
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("pageerror", (err) => pageErrors.push(String(err)));

  await page.goto(targetUrl, { waitUntil: "domcontentloaded", timeout: 30000 });

  // Wait for real DSH ModuleLoader to load and mount dsh-plugin-pocketai
  await page.waitForFunction(() => window.__pocketaiDshStatus && window.__pocketaiDshStatus.mounted === true, {
    timeout: 25000,
  });
  const pluginStatus = await page.evaluate(() => window.__pocketaiDshStatus);
  console.log("CLIENT_PLUGIN_MOUNTED:", JSON.stringify(pluginStatus));

  // Wait briefly for DSH session cookie + plugin health check to settle
  await sleep(1500);

  // 1. CSRF fence check: missing x-pocketai-dsh header must return 403
  const csrfCheck = await page.evaluate(async () => {
    const r = await fetch("/api/pocketai-bridge/health", { credentials: "same-origin" });
    return { status: r.status, body: await r.text() };
  });
  console.log("CHECK_CSRF_403:", JSON.stringify(csrfCheck));
  if (csrfCheck.status !== 403) throw new Error(`Expected 403 without CSRF header, got ${csrfCheck.status}`);

  // 2. Real same-origin health check through DSH Host -> real running pocketAI.exe
  const healthCheck = await page.evaluate(async () => {
    const r = await fetch("/api/pocketai-bridge/health", {
      credentials: "same-origin",
      headers: { "x-pocketai-dsh": "1" },
    });
    return { status: r.status, data: await r.json() };
  });
  console.log("CHECK_DSH_HEALTH:", JSON.stringify(healthCheck));
  if (healthCheck.status !== 200 || !healthCheck.data.ok) {
    throw new Error(`DSH host -> pocketAI health failed: ${JSON.stringify(healthCheck)}`);
  }

  // 3. Real same-origin /complete (heuristic check to verify fast host-to-bridge roundtrip)
  const compCheck = await page.evaluate(async () => {
    const r = await fetch("/api/pocketai-bridge/complete", {
      method: "POST",
      credentials: "same-origin",
      headers: { "x-pocketai-dsh": "1", "content-type": "application/json" },
      body: JSON.stringify({
        mode: "next_prompts",
        provider: "heuristic",
        conversation: [
          { role: "user", content: "如何在 DeepSeek Harness 中实现不污染主上下文的侧窗问答？" },
          { role: "assistant", content: "通过本地桥接器将划选内容与可选上下文转发至 pocketAI 独立对话槽。" },
        ],
        count: 3,
      }),
    });
    return { status: r.status, data: await r.json() };
  });
  console.log("CHECK_DSH_COMPLETE:", JSON.stringify(compCheck));
  if (compCheck.status !== 200 || !compCheck.data.ok || compCheck.data.suggestions.length < 3) {
    throw new Error(`DSH host -> pocketAI complete failed: ${JSON.stringify(compCheck)}`);
  }

  // Dismiss DSH preview welcome & initial sign-in modals if present so the canvas is spotless
  await page.evaluate(() => {
    const btns = Array.from(document.querySelectorAll("button"));
    const cont = btns.find((b) => (b.textContent || "").trim() === "继续");
    if (cont) cont.click();
  });
  await sleep(500);
  await page.keyboard.press("Escape");
  await sleep(300);
  await page.evaluate(() => {
    const closeBtns = Array.from(document.querySelectorAll('[role="dialog"] button, button[aria-label*="关闭"], button[aria-label*="Close"]'));
    for (const b of closeBtns) {
      if ((b.textContent || "").trim() === "" || (b.textContent || "").trim() === "×") {
        b.click();
      }
    }
  });
  await sleep(400);

  // 4. Inject a realistic DSH 0.4.x conversation message flow so we can verify turn scraping, shelf, & selection bar
  await page.evaluate(() => {
    const flow = document.createElement("div");
    flow.setAttribute("data-chat-flow", "");
    flow.id = "pocketai-live-test-flow";
    flow.style.cssText =
      "position:fixed;left:420px;top:68px;width:680px;display:flex;flex-direction:column;gap:56px;z-index:9999;";

    const uRow = document.createElement("div");
    uRow.setAttribute("data-chat-flow-kind", "user");
    uRow.style.cssText = "display:flex;justify-content:flex-end;";
    const uBubble = document.createElement("div");
    uBubble.className = "bubble";
    uBubble.style.cssText =
      "padding:9px 15px;border-radius:14px;background:#eef2ff;color:#18181b;font-size:14px;";
    uBubble.textContent = "介绍一下 Cordis 插件架构";
    uRow.appendChild(uBubble);

    const aRow = document.createElement("div");
    aRow.setAttribute("data-chat-flow-kind", "assistant-step");
    aRow.id = "pocketai-live-test-row";
    aRow.style.cssText =
      "padding:14px 18px;background:#ffffff;color:#18181b;border:1px solid rgba(0,0,0,0.08);border-radius:14px;font-size:14px;line-height:1.65;box-shadow:0 2px 12px rgba(0,0,0,0.04);";
    aRow.textContent =
      "DeepSeek Harness uses Cordis Spatiotemporal Composability so plugins compose cleanly without polluting the main agent session.";

    flow.append(uRow, aRow);
    document.body.appendChild(flow);

    const textNode = aRow.firstChild;
    const range = document.createRange();
    range.setStart(textNode, 22);
    range.setEnd(textNode, 56); // "Cordis Spatiotemporal Composability"
    const sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
    document.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
  });
  await sleep(600);

  // Trigger prediction shelf via zero-footprint Alt+P shortcut and wait for populated suggestions
  await page.keyboard.press("Alt+p");
  await page.waitForFunction(
    () => (document.querySelector('[data-pocketai-dsh="1"]')?.shadowRoot?.querySelectorAll(".sugg-row").length || 0) >= 3,
    { timeout: 15000 },
  );
  await sleep(250);

  const uiState = await page.evaluate(() => {
    const host = document.querySelector('[data-pocketai-dsh="1"]');
    const sr = host.shadowRoot;
    const rows = Array.from(sr.querySelectorAll(".sugg-row"));
    const turns = window.__pocketaiDshStatus?.collectTurns?.() || [];
    return {
      dockAbsent: sr.querySelector(".dock") === null,
      barOpen: sr.querySelector(".bar")?.classList.contains("open") || false,
      shelfOpen: sr.querySelector(".shelf")?.classList.contains("open") || false,
      suggCount: rows.length,
      firstRowActive: rows[0]?.classList.contains("active") || false,
      firstRowKbd: rows[0]?.querySelector(".sugg-kbd")?.textContent?.trim() || "",
      secondSuggestion: rows[1]?.querySelector(".sugg-text")?.textContent?.trim() || "",
      connected: Boolean(window.__pocketaiDshStatus?.connected?.()),
      turnsCount: turns.length,
    };
  });
  console.log("LIVE_UI_STATE:", JSON.stringify(uiState));
  if (
    !uiState.dockAbsent ||
    !uiState.barOpen ||
    !uiState.shelfOpen ||
    uiState.suggCount < 3 ||
    !uiState.firstRowActive ||
    uiState.firstRowKbd !== "Tab" ||
    !uiState.connected ||
    uiState.turnsCount < 2
  ) {
    throw new Error(`Expected dockAbsent+barOpen+shelfOpen+sugg>=3+TabBadge+connected+turns>=2, got ${JSON.stringify(uiState)}`);
  }

  const dshShot = process.env.DSH_SHOT_PATH || path.join(os.tmpdir(), "dsh-live-ui-check.png");
  await page.screenshot({ path: dshShot });
  console.log("DSH_SHOT_SAVED=" + dshShot);

  // 5. Click "↗ 小窗" button inside Shadow DOM and verify real POST /api/pocketai-bridge/ask -> real pocketAI.exe sidecar!
  const askRespPromise = page.waitForResponse(
    (r) => r.url().includes("/api/pocketai-bridge/ask") && r.request().method() === "POST",
    { timeout: 10000 },
  );
  await page.evaluate(() => {
    const host = document.querySelector('[data-pocketai-dsh="1"]');
    const sidecarBtn = host.shadowRoot.querySelector('button[data-sidecar="1"]');
    sidecarBtn.click();
  });
  const askResp = await askRespPromise;
  const askJson = await askResp.json();
  console.log("CHECK_DSH_ASK_SIDECAR:", askResp.status(), JSON.stringify(askJson));
  if (askResp.status() !== 200 || !askJson.ok || askJson.session_mode !== "sidecar" || !askJson.include_context) {
    throw new Error(`Live DSH -> pocketAI ask failed: ${JSON.stringify(askJson)}`);
  }

  // 6. Verify Shift+Tab is NOT intercepted, then ArrowDown -> Tab adopts suggestion #2 into the real DSH composer!
  await page.evaluate(() => {
    const sel = window.getSelection();
    if (sel) sel.removeAllRanges();
    const comp = document.querySelector('[data-composer-input][contenteditable="true"]');
    if (comp) comp.focus();
  });
  await sleep(150);

  await page.keyboard.press("Shift+Tab");
  await sleep(120);
  const afterShiftTab = await page.evaluate(() => {
    const sr = document.querySelector('[data-pocketai-dsh="1"]')?.shadowRoot;
    const comp = document.querySelector('[data-composer-input][contenteditable="true"]');
    return {
      shelfOpen: sr?.querySelector(".shelf")?.classList.contains("open") || false,
      composerText: (comp?.innerText || comp?.textContent || "").replace(/\u200b/g, "").trim(),
    };
  });
  console.log("CHECK_SHIFT_TAB_SAFE:", JSON.stringify(afterShiftTab));
  if (!afterShiftTab.shelfOpen || afterShiftTab.composerText.length > 0) {
    throw new Error(`Shift+Tab must not adopt suggestion, got ${JSON.stringify(afterShiftTab)}`);
  }

  await page.keyboard.press("ArrowDown");
  await sleep(100);
  const afterArrowDown = await page.evaluate(() => {
    const rows = Array.from(document.querySelector('[data-pocketai-dsh="1"]')?.shadowRoot?.querySelectorAll(".sugg-row") || []);
    return { activeIdx: rows.findIndex((r) => r.classList.contains("active")) };
  });
  if (afterArrowDown.activeIdx !== 1) {
    throw new Error(`Expected ArrowDown to select row 1, got ${JSON.stringify(afterArrowDown)}`);
  }

  await page.keyboard.press("Tab");
  await sleep(250);
  const afterTab = await page.evaluate(() => {
    const sr = document.querySelector('[data-pocketai-dsh="1"]')?.shadowRoot;
    const comp = document.querySelector('[data-composer-input][contenteditable="true"]');
    return {
      shelfOpen: sr?.querySelector(".shelf")?.classList.contains("open") || false,
      composerText: (comp?.innerText || comp?.textContent || "").replace(/\u200b/g, "").trim(),
    };
  });
  console.log("CHECK_TAB_ADOPT:", JSON.stringify(afterTab));
  if (afterTab.shelfOpen || !afterTab.composerText.includes(uiState.secondSuggestion.slice(0, Math.min(10, uiState.secondSuggestion.length)))) {
    throw new Error(`Expected Tab to close shelf and fill composer with "${uiState.secondSuggestion}", got ${JSON.stringify(afterTab)}`);
  }

  // Filter console errors specifically from our plugin
  const pluginErrors = [...consoleErrors, ...pageErrors].filter((e) =>
    /pocketai|ModuleLoader/i.test(e),
  );
  console.log("PLUGIN_CONSOLE_ERRORS:", JSON.stringify(pluginErrors));
  if (pluginErrors.length > 0) {
    throw new Error(`Plugin console errors detected: ${pluginErrors.join(" | ")}`);
  }

  console.log("REAL_DSH_LIVE_E2E_PASSED");
} catch (err) {
  console.error("E2E_FAILED:", err);
  console.error("DSH_SERVER_LOG_TAIL:\n" + serverLogs.join("").slice(-2000));
  process.exitCode = 1;
} finally {
  if (browser) await browser.close().catch(() => {});
  killTree(dshProc.pid);
}
