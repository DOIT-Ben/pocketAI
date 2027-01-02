(function () {
  "use strict";

  const S = globalThis.PocketAIBridgeShared;
  if (!S) return;
  if (globalThis.__POCKETAI_BRIDGE_EXT_MOUNTED__) return;
  globalThis.__POCKETAI_BRIDGE_EXT_MOUNTED__ = true;

  let settings = Object.assign({}, S.DEFAULT_SETTINGS);
  let bridgeHealth = { ok: false, ollama_configured: false, silent_complete_enabled: false };
  let activeSelectionText = "";
  let activeSelectionContext = "";
  let lastAssistantHash = "";
  let predictBusy = false;
  let lastPredictSuggestions = [];
  let activePredictIdx = 0;
  let ghostTimer = null;
  let currentGhost = "";
  let activeComposer = null;

  function loadSettings() {
    if (!chrome?.storage?.local) return Promise.resolve();
    return new Promise((resolve) => {
      chrome.storage.local.get(S.DEFAULT_SETTINGS, (items) => {
        settings = Object.assign({}, S.DEFAULT_SETTINGS, items || {});
        resolve();
      });
    });
  }

  function saveSetting(patch) {
    settings = Object.assign({}, settings, patch);
    if (chrome?.storage?.local) {
      chrome.storage.local.set(patch);
    }
  }

  function sendMsg(type, payload) {
    return new Promise((resolve) => {
      try {
        chrome.runtime.sendMessage({ type, payload }, (res) => {
          if (chrome.runtime.lastError) {
            resolve({ ok: false, error: "runtime_error", message: chrome.runtime.lastError.message });
          } else {
            resolve(res || { ok: false, error: "empty_response" });
          }
        });
      } catch (err) {
        resolve({ ok: false, error: "runtime_error", message: String(err) });
      }
    });
  }

  // ------------------------------------------------ Isolated Shadow DOM Host

  const host = document.createElement("div");
  host.id = "pocketai-bridge-ext-host";
  host.style.cssText = "position:fixed;inset:0;pointer-events:none;z-index:2147483645;";
  const shadow = host.attachShadow({ mode: "closed" });

  const style = document.createElement("style");
  style.textContent = `
    :host { all: initial; }
    * { box-sizing: border-box; font-family: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif; }
    .pill-bar {
      position: fixed;
      display: none;
      align-items: center;
      gap: 3px;
      padding: 4px 5px;
      border-radius: 999px;
      background: #ffffff;
      color: #18181b;
      border: 1px solid rgba(0,0,0,0.10);
      box-shadow: 0 6px 22px rgba(0,0,0,0.10), 0 1px 3px rgba(0,0,0,0.06);
      pointer-events: auto;
      user-select: none;
      max-width: min(94vw, 660px);
    }
    .pill-bar.open { display: flex; }
    .btn {
      height: 26px;
      padding: 0 9px;
      border: 0;
      border-radius: 999px;
      background: transparent;
      color: #52525b;
      font-size: 12px;
      font-weight: 400;
      cursor: pointer;
      white-space: nowrap;
      display: inline-flex;
      align-items: center;
      gap: 4px;
      transition: background 120ms ease, color 120ms ease;
    }
    .btn:hover { background: rgba(0,0,0,0.05); color: #18181b; }
    .btn.primary { color: #18181b; background: rgba(0,0,0,0.065); }
    .btn.primary:hover { background: rgba(0,0,0,0.10); }
    .btn.toggle { border: 1px solid rgba(0,0,0,0.10); color: #71717a; height: 24px; padding: 0 8px; font-size: 11.5px; }
    .btn.toggle[aria-pressed="true"] { background: rgba(0,0,0,0.075); border-color: transparent; color: #18181b; }
    .sep { width: 1px; height: 14px; background: rgba(0,0,0,0.08); margin: 0 2px; flex-shrink: 0; }
    .toast {
      position: fixed;
      right: 18px;
      bottom: 18px;
      padding: 8px 13px;
      border-radius: 999px;
      background: #18181b;
      color: #ffffff;
      font-size: 12px;
      box-shadow: 0 6px 20px rgba(0,0,0,0.18);
      pointer-events: auto;
      display: none;
      align-items: center;
      gap: 8px;
    }
    .toast.open { display: flex; }
    .toast a { color: #a1a1aa; text-decoration: underline; cursor: pointer; }

    /* Turn-end next-prompt floating strip */
    .predict-bar {
      position: fixed;
      left: 50%;
      bottom: 14px;
      transform: translateX(-50%);
      display: none;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
      border-radius: 999px;
      background: rgba(255,255,255,0.96);
      color: #18181b;
      border: 1px solid rgba(0,0,0,0.10);
      box-shadow: 0 6px 24px rgba(0,0,0,0.08);
      pointer-events: auto;
      max-width: min(92vw, 760px);
      overflow-x: auto;
      scrollbar-width: none;
    }
    .predict-bar.open { display: flex; }
    .predict-bar::-webkit-scrollbar { display: none; }
    .chip {
      height: 26px;
      padding: 0 10px;
      border-radius: 999px;
      border: 1px solid rgba(0,0,0,0.09);
      background: #ffffff;
      color: #18181b;
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
      max-width: 260px;
      overflow: hidden;
      text-overflow: ellipsis;
      display: inline-flex;
      align-items: center;
      gap: 6px;
      transition: background 120ms ease, border-color 120ms ease;
    }
    .chip:hover, .chip.active { background: rgba(0,0,0,0.06); border-color: rgba(0,0,0,0.18); }
    .chip-text { overflow: hidden; text-overflow: ellipsis; }
    .chip .kbd { display: none; flex-shrink: 0; }
    .chip.active .kbd { display: inline-block; }
    .badge {
      font-size: 10.5px;
      color: #71717a;
      padding: 2px 6px;
      border-radius: 999px;
      border: 1px solid rgba(0,0,0,0.07);
      white-space: nowrap;
      flex-shrink: 0;
    }
    .ghost-tip {
      position: fixed;
      display: none;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      border-radius: 999px;
      background: rgba(255,255,255,0.96);
      color: #52525b;
      border: 1px solid rgba(0,0,0,0.10);
      box-shadow: 0 4px 14px rgba(0,0,0,0.08);
      font-size: 12px;
      pointer-events: auto;
      max-width: 420px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .ghost-tip.open { display: flex; }
    .kbd {
      font-size: 10.5px;
      padding: 1px 5px;
      border-radius: 4px;
      border: 1px solid rgba(0,0,0,0.12);
      color: #18181b;
    }

    @media (prefers-color-scheme: dark) {
      .pill-bar, .predict-bar, .ghost-tip {
        background: rgba(20,20,21,0.96);
        color: #f2f2f5;
        border-color: rgba(255,255,255,0.12);
        box-shadow: 0 8px 28px rgba(0,0,0,0.45);
      }
      .btn { color: #a1a1aa; }
      .btn:hover { background: rgba(255,255,255,0.08); color: #f2f2f5; }
      .btn.primary { color: #f2f2f5; background: rgba(255,255,255,0.12); }
      .btn.toggle { border-color: rgba(255,255,255,0.14); color: #92949d; }
      .btn.toggle[aria-pressed="true"] { background: rgba(255,255,255,0.14); color: #f2f2f5; }
      .sep { background: rgba(255,255,255,0.10); }
      .chip { background: #141415; color: #f2f2f5; border-color: rgba(255,255,255,0.12); }
      .chip:hover, .chip.active { background: rgba(255,255,255,0.10); border-color: rgba(255,255,255,0.24); }
      .badge, .kbd { color: #a1a1aa; border-color: rgba(255,255,255,0.12); }
    }
  `;

  // Selection floating bar
  const selBar = document.createElement("div");
  selBar.className = "pill-bar";
  selBar.innerHTML = `
    <button class="btn" data-copy="1" title="复制选中内容">复制</button>
    <span class="sep"></span>
    <button class="btn primary" data-action="question">问 pocketAI</button>
    <button class="btn" data-action="translate">翻译</button>
    <button class="btn" data-action="explain">解释</button>
    <button class="btn" data-action="summarize">总结</button>
    <button class="btn" data-action="polish">润色</button>
    <span class="sep"></span>
    <button class="btn toggle" id="ctx-toggle" aria-pressed="true" title="是否附带附近对话或段落上下文">上下文</button>
    <button class="btn toggle" id="client-cycle" title="切换目标模型"></button>
  `;

  // Turn-end next-prompt bar
  const predictBar = document.createElement("div");
  predictBar.className = "predict-bar";

  // Ghost text preview chip (Ollama only)
  const ghostTip = document.createElement("div");
  ghostTip.className = "ghost-tip";

  // Status toast
  const toast = document.createElement("div");
  toast.className = "toast";

  shadow.append(style, selBar, predictBar, ghostTip, toast);
  (document.documentElement || document.body).appendChild(host);

  const ctxToggleBtn = selBar.querySelector("#ctx-toggle");
  const clientCycleBtn = selBar.querySelector("#client-cycle");

  let toastTimer = null;
  function showToast(text, fallbackUri) {
    toast.replaceChildren();
    const span = document.createElement("span");
    span.textContent = text;
    toast.appendChild(span);
    if (fallbackUri) {
      const link = document.createElement("a");
      link.textContent = "改用协议唤起";
      link.addEventListener("click", () => {
        window.location.href = fallbackUri;
      });
      toast.appendChild(link);
    }
    toast.classList.add("open");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toast.classList.remove("open"), 2800);
  }

  function renderSelBarState() {
    ctxToggleBtn.setAttribute("aria-pressed", String(!!settings.includeContextDefault));
    const clientObj = S.CLIENTS.find((c) => c.id === settings.client) || S.CLIENTS[0];
    clientCycleBtn.textContent = clientObj.name;
  }

  // ------------------------------------------------ Smart Context Extraction

  function extractConversationTurns() {
    const turns = [];
    const roleNodes = document.querySelectorAll(
      '[data-message-author-role], [data-role="user"], [data-role="assistant"], article'
    );
    for (const node of roleNodes) {
      const text = (node.innerText || "").trim();
      if (!text || text.length < 2) continue;
      let role = node.getAttribute("data-message-author-role") || node.getAttribute("data-role") || "";
      if (!role) {
        const cls = (node.className || "").toString().toLowerCase();
        role = cls.includes("user") ? "user" : "assistant";
      }
      role = role.toLowerCase().includes("user") ? "user" : "assistant";
      turns.push({ role, content: S.truncateText(text, 900) });
    }
    if (turns.length >= 2) return turns.slice(-6);

    const mdBlocks = Array.from(
      document.querySelectorAll('.markdown, [class*="markdown"], [class*="message-content"], [class*="chat-message"]')
    )
      .map((n) => (n.innerText || "").trim())
      .filter((t) => t.length >= 6);
    return mdBlocks.slice(-4).map((content, idx, arr) => ({
      role: idx === arr.length - 1 ? "assistant" : idx % 2 === 0 ? "user" : "assistant",
      content: S.truncateText(content, 900),
    }));
  }

  function extractSelectionContext(sel) {
    const turns = extractConversationTurns();
    if (turns.length > 0) {
      return S.truncateText(
        turns
          .slice(-2)
          .map((t) => `${t.role === "assistant" ? "助手" : "用户"}：${t.content}`)
          .join("\n\n"),
        1500
      );
    }
    const anchor = sel && sel.anchorNode ? sel.anchorNode : null;
    const el = anchor && anchor.nodeType === 1 ? anchor : anchor?.parentElement;
    const block = el ? el.closest("article, section, p, li, pre, blockquote, main, div") : null;
    const blockText = block ? (block.innerText || "").trim() : "";
    const title = (document.title || "").trim();
    const parts = [];
    if (title) parts.push(`页面：${title}`);
    if (blockText && blockText !== activeSelectionText) {
      parts.push(S.truncateText(blockText, 1100));
    }
    return S.truncateText(parts.join("\n"), 1300);
  }

  // ------------------------------------------------ Selection Floating Bar

  function hideSelBar() {
    selBar.classList.remove("open");
  }

  function showSelBarAt(rect) {
    renderSelBarState();
    selBar.classList.add("open");
    const barW = selBar.offsetWidth || 340;
    const barH = selBar.offsetHeight || 36;
    const left = Math.max(10, Math.min(window.innerWidth - barW - 10, rect.left + rect.width / 2 - barW / 2));
    let top = rect.top - barH - 8;
    if (top < 10) top = rect.bottom + 8;
    top = Math.max(10, Math.min(window.innerHeight - barH - 10, top));
    selBar.style.left = `${Math.round(left)}px`;
    selBar.style.top = `${Math.round(top)}px`;
  }

  async function dispatchAsk(actionId, customInstruction) {
    const text = activeSelectionText;
    if (!text) return;
    const payload = {
      client: settings.client || "deepseek",
      action: actionId || "question",
      instruction: customInstruction || undefined,
      text,
      context: activeSelectionContext || undefined,
      include_context: !!settings.includeContextDefault && !!activeSelectionContext,
      session_mode: settings.sidecarDefault !== false ? "sidecar" : "current",
      source: S.detectChatSite(location.href, !!document.querySelector("[data-dsh]")) || "browser",
    };
    hideSelBar();
    const res = await sendMsg("BRIDGE_ASK", payload);
    if (res && res.ok) {
      showToast(payload.session_mode === "sidecar" ? "已送入 pocketAI 独立槽" : "已送入 pocketAI");
    } else {
      const uri = S.buildBridgeUri(payload);
      showToast(res?.message || "未连接到 pocketAI", uri);
    }
  }

  selBar.addEventListener("mousedown", (e) => {
    // Keep text selection alive while clicking floating pills.
    e.preventDefault();
  });

  async function copySelectionText(text) {
    if (!text) return false;
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      try {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        ta.style.cssText = "position:fixed;left:-9999px;top:-9999px;opacity:0;";
        (document.body || document.documentElement).appendChild(ta);
        ta.focus();
        ta.select();
        const ok = document.execCommand("copy");
        ta.remove();
        return ok;
      } catch {
        return false;
      }
    }
  }

  selBar.addEventListener("click", (e) => {
    const btn = e.target.closest("button");
    if (!btn) return;
    if (btn.getAttribute("data-copy") === "1") {
      const text = activeSelectionText;
      hideSelBar();
      void copySelectionText(text).then((ok) => showToast(ok ? "已复制" : "复制失败"));
      return;
    }
    if (btn.id === "ctx-toggle") {
      saveSetting({ includeContextDefault: !settings.includeContextDefault });
      renderSelBarState();
      return;
    }
    if (btn.id === "client-cycle") {
      const idx = S.CLIENTS.findIndex((c) => c.id === settings.client);
      const next = S.CLIENTS[(idx + 1) % S.CLIENTS.length];
      saveSetting({ client: next.id });
      renderSelBarState();
      return;
    }
    const act = btn.getAttribute("data-action");
    if (act) void dispatchAsk(act);
  });

  function isPasswordTarget(node) {
    const el = node && node.nodeType === 1 ? node : node?.parentElement;
    return !!(el && el.closest && el.closest('input[type="password"]'));
  }

  function handleSelectionChange() {
    if (!settings.selectionBarEnabled) {
      hideSelBar();
      return;
    }
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      hideSelBar();
      return;
    }
    if (isPasswordTarget(sel.anchorNode)) {
      hideSelBar();
      return;
    }
    const text = sel.toString().trim();
    if (text.length < 2 || text.length > 12000) {
      hideSelBar();
      return;
    }
    const range = sel.getRangeAt(0);
    const rect = range.getBoundingClientRect();
    if (!rect || (rect.width === 0 && rect.height === 0)) {
      hideSelBar();
      return;
    }
    activeSelectionText = text;
    activeSelectionContext = extractSelectionContext(sel);
    showSelBarAt(rect);
  }

  document.addEventListener("mouseup", () => setTimeout(handleSelectionChange, 15));
  document.addEventListener("keyup", (e) => {
    if (e.key === "Escape") {
      hideSelBar();
      hideGhost();
      return;
    }
    if (e.shiftKey) setTimeout(handleSelectionChange, 15);
  });
  document.addEventListener("mousedown", (e) => {
    if (!host.contains(e.target)) hideSelBar();
  });

  // ----------------------------------------- Chat Composer & Next-Prompt Bar

  function findChatComposer() {
    const candidates = Array.from(
      document.querySelectorAll(
        'textarea:not([disabled]):not([readonly]), [contenteditable="true"][role="textbox"], div[contenteditable="true"].ProseMirror'
      )
    ).filter((el) => {
      const r = el.getBoundingClientRect();
      return r.width > 120 && r.height >= 20 && r.bottom <= window.innerHeight + 80;
    });
    return candidates.length ? candidates[candidates.length - 1] : null;
  }

  function fillComposer(el, text, append) {
    if (!el) return false;
    el.focus({ preventScroll: true });
    if (el.tagName === "TEXTAREA" || el.tagName === "INPUT") {
      const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")?.set;
      const next = append ? el.value + text : text;
      if (setter) setter.call(el, next);
      else el.value = next;
      el.dispatchEvent(new Event("input", { bubbles: true }));
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return true;
    }
    const sel = window.getSelection();
    const range = document.createRange();
    range.selectNodeContents(el);
    if (append) range.collapse(false);
    sel.removeAllRanges();
    sel.addRange(range);
    document.execCommand("insertText", false, text);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  }

  function readComposerText(el) {
    if (!el) return "";
    if (el.tagName === "TEXTAREA" || el.tagName === "INPUT") return el.value || "";
    return el.innerText || "";
  }

  function syncActivePredictChip() {
    const chips = predictBar.querySelectorAll(".chip");
    chips.forEach((chip, idx) => chip.classList.toggle("active", idx === activePredictIdx));
  }

  function adoptPredictSuggestion(idx, shiftToSidecar) {
    const s = lastPredictSuggestions[idx];
    if (!s) return;
    if (shiftToSidecar) {
      activeSelectionText = s;
      activeSelectionContext = S.buildNextPromptsSidecarText(extractConversationTurns());
      void dispatchAsk("question");
      return;
    }
    const comp = findChatComposer();
    if (comp && fillComposer(comp, s, false)) {
      predictBar.classList.remove("open");
      showToast("已填入输入框，按回车发送");
    } else {
      navigator.clipboard?.writeText(s).catch(() => {});
      showToast("已复制到剪贴板");
    }
  }

  function hasOpenAutocompletePopup() {
    const nodes = document.querySelectorAll('[role="listbox"], [role="menu"]');
    for (const n of nodes) {
      const r = n.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) return true;
    }
    return false;
  }

  function isOtherEditableFocused() {
    const ae = document.activeElement;
    if (!ae || ae === document.body || ae === document.documentElement || ae === host) return false;
    const comp = findChatComposer();
    if (ae === comp) return false;
    return ae.tagName === "INPUT" || ae.tagName === "TEXTAREA" || ae.isContentEditable;
  }

  function renderPredictBar(suggestions, meta) {
    lastPredictSuggestions = Array.isArray(suggestions) ? suggestions.slice() : [];
    activePredictIdx = 0;
    predictBar.replaceChildren();
    const triggerBtn = document.createElement("button");
    triggerBtn.className = "btn primary";
    triggerBtn.textContent = predictBusy ? "预测中…" : "✦ 预测下一步";
    triggerBtn.addEventListener("click", () => void runNextPrompts("auto", true));
    predictBar.appendChild(triggerBtn);

    lastPredictSuggestions.forEach((s, idx) => {
      const chip = document.createElement("button");
      chip.className = "chip" + (idx === 0 ? " active" : "");
      chip.title = `${s}\n（Tab 或点击填入输入框 · Shift+点击送入 pocketAI 独立槽）`;
      const txt = document.createElement("span");
      txt.className = "chip-text";
      txt.textContent = s;
      const kbd = document.createElement("span");
      kbd.className = "kbd";
      kbd.textContent = "Tab";
      chip.append(txt, kbd);
      chip.addEventListener("mouseenter", () => {
        activePredictIdx = idx;
        syncActivePredictChip();
      });
      chip.addEventListener("click", (ev) => {
        adoptPredictSuggestion(idx, !!ev.shiftKey);
      });
      predictBar.appendChild(chip);
    });

    if (meta?.needs_user_action === "login_or_verify") {
      const authBtn = document.createElement("button");
      authBtn.className = "btn toggle";
      authBtn.textContent = "去验证网页";
      authBtn.addEventListener("click", () => {
        void sendMsg("BRIDGE_OPEN_PREDICT", { client: settings.client || "deepseek" });
      });
      predictBar.appendChild(authBtn);
    } else if (meta?.can_open_sidecar && (!meta.provider_used || meta.provider_used === "heuristic")) {
      const deepBtn = document.createElement("button");
      deepBtn.className = "btn";
      deepBtn.textContent = "↗ 网页深测";
      deepBtn.title = "用 pocketAI 独立槽结合网页大模型深度预测下一条指令";
      deepBtn.addEventListener("click", () => {
        const turns = extractConversationTurns();
        activeSelectionText = S.buildNextPromptsSidecarText(turns);
        activeSelectionContext = "";
        void dispatchAsk(
          "question",
          "请根据以下最近对话，预测我接下来最可能问的 3 条高质量追问或指令（每条简洁直接、附简短理由）。"
        );
      });
      predictBar.appendChild(deepBtn);
    }

    if (meta?.provider_used && meta.provider_used !== "none") {
      const badge = document.createElement("span");
      badge.className = "badge";
      badge.textContent = meta.provider_used.startsWith("ollama")
        ? "Ollama"
        : meta.provider_used.startsWith("web")
          ? "Web"
          : "本地";
      predictBar.appendChild(badge);
    }

    const closeBtn = document.createElement("button");
    closeBtn.className = "btn";
    closeBtn.textContent = "×";
    closeBtn.title = "隐藏预测条";
    closeBtn.addEventListener("click", () => predictBar.classList.remove("open"));
    predictBar.appendChild(closeBtn);

    predictBar.classList.add("open");
  }

  async function runNextPrompts(provider, userInitiated) {
    if (predictBusy) return;
    const turns = extractConversationTurns();
    if (!turns.length) return;
    predictBusy = true;
    renderPredictBar([], { provider_used: "" });
    const res = await sendMsg("BRIDGE_COMPLETE", {
      mode: "next_prompts",
      conversation: turns,
      count: 3,
      provider: provider || "auto",
      client: settings.client || "deepseek",
      user_initiated: !!userInitiated,
    });
    predictBusy = false;
    if (res && res.ok) {
      const list = S.dedupSuggestions(res.suggestions, 3);
      renderPredictBar(list, res);
    } else {
      renderPredictBar([], { can_open_sidecar: true, provider_used: "heuristic" });
      showToast(res?.message || "预测服务暂不可用");
    }
  }

  document.addEventListener(
    "keydown",
    (e) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === "Escape" && predictBar.classList.contains("open")) {
        predictBar.classList.remove("open");
        return;
      }
      if (
        !currentGhost &&
        predictBar.classList.contains("open") &&
        lastPredictSuggestions.length > 0 &&
        !predictBusy &&
        !selBar.classList.contains("open") &&
        !e.shiftKey &&
        !e.ctrlKey &&
        !e.altKey &&
        !e.metaKey &&
        !isOtherEditableFocused() &&
        !hasOpenAutocompletePopup() &&
        readComposerText(findChatComposer()).replace(/\u200b/g, "").trim().length === 0
      ) {
        if (e.key === "Tab") {
          e.preventDefault();
          e.stopPropagation();
          adoptPredictSuggestion(activePredictIdx, false);
        }
      }
    },
    true
  );

  // -------------------------------------- Optional Ollama Inline Ghost Text

  function hideGhost() {
    currentGhost = "";
    ghostTip.classList.remove("open");
  }

  function showGhostNear(el, suffix) {
    if (!el || !suffix) {
      hideGhost();
      return;
    }
    currentGhost = suffix;
    ghostTip.replaceChildren();
    const kbd = document.createElement("span");
    kbd.className = "kbd";
    kbd.textContent = "Tab";
    const span = document.createElement("span");
    span.textContent = suffix;
    ghostTip.append(kbd, span);
    const r = el.getBoundingClientRect();
    ghostTip.style.left = `${Math.max(12, Math.round(r.left))}px`;
    ghostTip.style.top = `${Math.max(12, Math.round(r.top - 34))}px`;
    ghostTip.classList.add("open");
  }

  function wireComposerGhost(el) {
    if (!el || el.dataset.pocketaiGhostBound) return;
    el.dataset.pocketaiGhostBound = "1";
    el.addEventListener("input", () => {
      activeComposer = el;
      hideGhost();
      if (!bridgeHealth.ollama_configured) return;
      const draft = readComposerText(el).trim();
      if (draft.length < 4) return;
      clearTimeout(ghostTimer);
      ghostTimer = setTimeout(async () => {
        if (readComposerText(el).trim() !== draft) return;
        const res = await sendMsg("BRIDGE_COMPLETE", {
          mode: "ghost_complete",
          conversation: extractConversationTurns().slice(-3),
          draft,
          provider: "ollama",
        });
        if (res && res.ok && res.completion && readComposerText(el).trim() === draft) {
          showGhostNear(el, res.completion);
        }
      }, 360);
    });
    el.addEventListener("keydown", (e) => {
      if (e.key === "Tab" && currentGhost && activeComposer === el) {
        e.preventDefault();
        const suffix = currentGhost;
        hideGhost();
        fillComposer(el, suffix, true);
      } else if (e.key === "Escape" && currentGhost) {
        hideGhost();
      }
    });
  }

  // ------------------------------------------------ Chat Site Auto-Observer

  function initChatAssist() {
    const site = S.detectChatSite(location.href, !!document.querySelector("[data-dsh]"));
    if (!site) return;

    let settleTimer = null;
    let composerProbePending = false;
    const probeComposer = () => {
      composerProbePending = false;
      const comp = findChatComposer();
      if (comp) {
        activeComposer = comp;
        wireComposerGhost(comp);
      }
    };
    const observer = new MutationObserver((records) => {
      if (!activeComposer || !activeComposer.isConnected) {
        if (!composerProbePending && records.some((r) => r.type === "childList")) {
          composerProbePending = true;
          requestAnimationFrame(probeComposer);
        }
      }
      if (!settings.autoPredictEnabled) return;
      clearTimeout(settleTimer);
      settleTimer = setTimeout(() => {
        const turns = extractConversationTurns();
        if (!turns.length) return;
        const last = turns[turns.length - 1];
        if (last.role !== "assistant" || last.content.length < 24) return;
        const hash = `${last.content.length}:${last.content.slice(0, 64)}:${last.content.slice(-32)}`;
        if (hash === lastAssistantHash) return;
        lastAssistantHash = hash;
        void runNextPrompts("auto");
      }, 1500);
    });
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });

    setTimeout(probeComposer, 1200);
  }

  chrome?.storage?.onChanged?.addListener((changes) => {
    for (const [k, v] of Object.entries(changes)) {
      settings[k] = v.newValue;
    }
    renderSelBarState();
  });

  (async () => {
    await loadSettings();
    renderSelBarState();
    const h = await sendMsg("BRIDGE_HEALTH");
    if (h && h.ok) bridgeHealth = h;
    initChatAssist();
  })();
})();
