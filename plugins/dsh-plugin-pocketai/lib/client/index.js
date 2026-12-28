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
export const name = "dsh-plugin-pocketai-client";
export const inject = [];
function truncate(text, max) {
    const s = text.replace(/\s+\n/g, "\n").trim();
    return s.length <= max ? s : s.slice(0, max - 1) + "…";
}
function collectDshTurns() {
    const nodes = document.querySelectorAll('[data-message-author-role], [data-role="user"], [data-role="assistant"], article, [class*="message"]');
    const turns = [];
    for (const el of nodes) {
        const content = (el instanceof HTMLElement ? el.innerText : el.textContent || "").trim();
        if (content.length < 4)
            continue;
        const rawRole = el.getAttribute("data-message-author-role") ||
            el.getAttribute("data-role") ||
            ((el.className || "").toString().toLowerCase().includes("user") ? "user" : "assistant");
        turns.push({
            role: rawRole.toLowerCase().includes("user") ? "user" : "assistant",
            content: truncate(content, 900),
        });
    }
    return turns.slice(-6);
}
function findDshComposer() {
    const list = Array.from(document.querySelectorAll('textarea:not([disabled]), [contenteditable="true"][role="textbox"]')).filter((el) => {
        const r = el.getBoundingClientRect();
        return r.width > 120 && r.height >= 20;
    });
    return list.length ? list[list.length - 1] : null;
}
function fillDshComposer(el, text) {
    el.focus({ preventScroll: true });
    if (el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement) {
        const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")?.set;
        if (setter)
            setter.call(el, text);
        else
            el.value = text;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return;
    }
    const sel = window.getSelection();
    const range = document.createRange();
    range.selectNodeContents(el);
    sel?.removeAllRanges();
    sel?.addRange(range);
    document.execCommand("insertText", false, text);
    el.dispatchEvent(new Event("input", { bubbles: true }));
}
export function mountDshPocketAIOverlay(config = {}) {
    if (typeof document === "undefined")
        return () => { };
    const apiBase = (config.apiBase || "/api/pocketai-bridge").replace(/\/+$/, "");
    let includeCtx = config.includeContextDefault !== false;
    const targetClient = config.defaultClient || "deepseek";
    let selectedText = "";
    let lastHash = "";
    const host = document.createElement("div");
    host.dataset.pocketaiDsh = "1";
    host.style.cssText = "position:fixed;inset:0;pointer-events:none;z-index:2147483640;";
    const shadow = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = `
    * { box-sizing: border-box; font-family: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif; }
    .bar, .strip {
      position: fixed; display: none; align-items: center; gap: 4px; padding: 4px 6px;
      border-radius: 999px; background: #fff; color: #18181b;
      border: 1px solid rgba(0,0,0,0.10); box-shadow: 0 6px 22px rgba(0,0,0,0.10);
      pointer-events: auto; user-select: none;
    }
    .bar.open, .strip.open { display: flex; }
    .strip { left: 50%; bottom: 14px; transform: translateX(-50%); max-width: min(92vw, 760px); overflow-x: auto; }
    .btn {
      height: 26px; padding: 0 9px; border: 0; border-radius: 999px; background: transparent;
      color: #52525b; font-size: 12px; cursor: pointer; white-space: nowrap;
    }
    .btn:hover { background: rgba(0,0,0,0.05); color: #18181b; }
    .btn.primary { background: rgba(0,0,0,0.07); color: #18181b; }
    .btn.toggle { border: 1px solid rgba(0,0,0,0.10); height: 24px; font-size: 11.5px; }
    .btn.toggle[aria-pressed="true"] { background: rgba(0,0,0,0.08); border-color: transparent; color: #18181b; }
    .chip {
      height: 26px; padding: 0 10px; border-radius: 999px; border: 1px solid rgba(0,0,0,0.09);
      background: #fff; color: #18181b; font-size: 12px; cursor: pointer; white-space: nowrap;
      max-width: 240px; overflow: hidden; text-overflow: ellipsis;
    }
    .chip:hover { background: rgba(0,0,0,0.05); }
    @media (prefers-color-scheme: dark) {
      .bar, .strip { background: #141415; color: #f2f2f5; border-color: rgba(255,255,255,0.12); }
      .btn { color: #a1a1aa; } .btn:hover { background: rgba(255,255,255,0.08); color: #f2f2f5; }
      .btn.primary, .btn.toggle[aria-pressed="true"] { background: rgba(255,255,255,0.13); color: #f2f2f5; }
      .chip { background: #141415; color: #f2f2f5; border-color: rgba(255,255,255,0.12); }
    }
  `;
    const bar = document.createElement("div");
    bar.className = "bar";
    bar.innerHTML = `
    <button class="btn primary" data-action="question">问 pocketAI</button>
    <button class="btn" data-action="translate">翻译</button>
    <button class="btn" data-action="explain">解释</button>
    <button class="btn toggle" id="dsh-ctx" aria-pressed="${includeCtx}">附带上下文</button>
  `;
    const strip = document.createElement("div");
    strip.className = "strip";
    shadow.append(style, bar, strip);
    document.documentElement.appendChild(host);
    const ctxBtn = bar.querySelector("#dsh-ctx");
    async function askPocketAI(action) {
        if (!selectedText)
            return;
        const turns = collectDshTurns();
        const context = turns
            .slice(-2)
            .map((t) => `${t.role === "assistant" ? "助手" : "用户"}：${t.content}`)
            .join("\n\n");
        const payload = {
            client: targetClient,
            action,
            text: selectedText,
            context: context || undefined,
            include_context: includeCtx && Boolean(context),
            session_mode: "sidecar",
            source: "dsh",
        };
        bar.classList.remove("open");
        await fetch(`${apiBase}/ask`, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(payload),
        }).catch(() => { });
    }
    bar.addEventListener("mousedown", (e) => e.preventDefault());
    bar.addEventListener("click", (e) => {
        const btn = e.target?.closest("button");
        if (!btn)
            return;
        if (btn.id === "dsh-ctx") {
            includeCtx = !includeCtx;
            ctxBtn.setAttribute("aria-pressed", String(includeCtx));
            return;
        }
        const action = btn.getAttribute("data-action");
        if (action)
            void askPocketAI(action);
    });
    const onMouseUp = () => {
        setTimeout(() => {
            const sel = window.getSelection();
            if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
                bar.classList.remove("open");
                return;
            }
            const txt = sel.toString().trim();
            if (txt.length < 2 || txt.length > 12000) {
                bar.classList.remove("open");
                return;
            }
            const rect = sel.getRangeAt(0).getBoundingClientRect();
            if (!rect.width && !rect.height)
                return;
            selectedText = txt;
            bar.classList.add("open");
            bar.style.left = `${Math.max(10, Math.min(window.innerWidth - 300, Math.round(rect.left)))}px`;
            bar.style.top = `${Math.max(10, Math.round(rect.top - 42))}px`;
        }, 15);
    };
    const onMouseDown = (e) => {
        if (!host.contains(e.target))
            bar.classList.remove("open");
    };
    document.addEventListener("mouseup", onMouseUp);
    document.addEventListener("mousedown", onMouseDown);
    async function refreshPredictions() {
        const turns = collectDshTurns();
        if (!turns.length)
            return;
        try {
            const res = await fetch(`${apiBase}/complete`, {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ mode: "next_prompts", conversation: turns, count: 3, client: targetClient }),
            });
            const data = (await res.json());
            if (!data.ok || !data.suggestions?.length)
                return;
            strip.replaceChildren();
            const head = document.createElement("button");
            head.className = "btn primary";
            head.textContent = "✦ 预测下一步";
            head.addEventListener("click", () => void refreshPredictions());
            strip.appendChild(head);
            for (const s of data.suggestions) {
                const chip = document.createElement("button");
                chip.className = "chip";
                chip.textContent = s;
                chip.addEventListener("click", () => {
                    const comp = findDshComposer();
                    if (comp)
                        fillDshComposer(comp, s);
                });
                strip.appendChild(chip);
            }
            strip.classList.add("open");
        }
        catch {
            // Quietly ignore when host bridge is offline.
        }
    }
    let timer = null;
    const observer = config.autoPredict !== false
        ? new MutationObserver(() => {
            if (timer)
                clearTimeout(timer);
            timer = setTimeout(() => {
                const turns = collectDshTurns();
                const last = turns[turns.length - 1];
                if (!last || last.role !== "assistant" || last.content.length < 24)
                    return;
                const hash = `${last.content.length}:${last.content.slice(0, 64)}`;
                if (hash === lastHash)
                    return;
                lastHash = hash;
                void refreshPredictions();
            }, 1500);
        })
        : null;
    observer?.observe(document.body, { childList: true, subtree: true, characterData: true });
    return () => {
        if (timer)
            clearTimeout(timer);
        observer?.disconnect();
        document.removeEventListener("mouseup", onMouseUp);
        document.removeEventListener("mousedown", onMouseDown);
        host.remove();
    };
}
export function apply(ctx, config = {}) {
    ctx.effect?.(() => mountDshPocketAIOverlay(config), "dsh-plugin-pocketai: client overlay");
}
