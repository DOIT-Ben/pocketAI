import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initMacWindowDrag } from "./drag";

initMacWindowDrag();

type QuickbarAction = {
  id: string;
  name: string;
};

type QuickbarShowPayload = {
  text: string;
  client: string;
  theme: string;
  source_app?: string | null;
  actions?: QuickbarAction[];
};

type QuickAnswerResponse = {
  ok: boolean;
  answer: string;
  provider_used: string;
  latency_ms: number;
  conversation_url?: string | null;
  needs_user_action?: string | null;
  hint?: string | null;
};

type TurnEntry = {
  question?: string;
  answer: string;
  latencyMs?: number;
};

const CLIENTS = [
  { id: "deepseek", name: "DeepSeek" },
  { id: "doubao", name: "豆包" },
  { id: "qianwen", name: "千问" },
  { id: "kimi", name: "Kimi" },
] as const;

const ACTION_LABELS: Record<string, string> = {
  translate: "翻译",
  explain: "解释",
  summarize: "总结",
  polish: "润色",
  question: "随手问",
};

const DEFAULT_ACTIONS: QuickbarAction[] = [
  { id: "translate", name: "翻译" },
  { id: "explain", name: "解释" },
  { id: "summarize", name: "总结" },
  { id: "polish", name: "润色" },
];

const PILL_MAX_ACTIONS = 4;
const PILL_BASE_W = 562;
const PILL_H = 60;
const PILL_MENU_H = 190;
const CARD_W = 464;
const CARD_H = 380;
const CARD_TALL_H = 468;
const HAS_SPEECH = typeof window !== "undefined" && "speechSynthesis" in window;

function clientName(id: string): string {
  return CLIENTS.find((c) => c.id === id)?.name ?? "DeepSeek";
}

function applyThemeAttr(mode: string) {
  if (mode === "light" || mode === "dark") {
    document.documentElement.dataset.theme = mode;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

// ------------------------------------------------------------------ DOM refs

const stage = document.getElementById("stage")!;
const pillBar = document.getElementById("pill-bar")!;
const pillMain = document.getElementById("pill-main")!;
const pillActionsEl = document.getElementById("pill-actions")!;
const pillAskForm = document.getElementById("pill-ask-form") as HTMLFormElement;
const askInput = document.getElementById("ask-input") as HTMLInputElement;
const btnCopy = document.getElementById("btn-copy") as HTMLButtonElement;
const btnAsk = document.getElementById("btn-ask") as HTMLButtonElement;
const btnAskClose = document.getElementById("btn-ask-close") as HTMLButtonElement;
const btnPillModel = document.getElementById("btn-pill-model") as HTMLButtonElement;
const pillModelName = document.getElementById("pill-model-name")!;
const pillModelMenu = document.getElementById("pill-model-menu")!;
const btnPillMore = document.getElementById("btn-pill-more") as HTMLButtonElement;
const pillMoreMenu = document.getElementById("pill-more-menu")!;
const btnPillSidecar = document.getElementById("btn-pill-sidecar") as HTMLButtonElement;
const btnPillClose = document.getElementById("btn-pill-close") as HTMLButtonElement;
const btnAskSidecar = document.getElementById("btn-ask-sidecar") as HTMLButtonElement;

const answerCard = document.getElementById("answer-card")!;
const cardTitleText = document.getElementById("card-title-text")!;
const cardLatency = document.getElementById("card-latency")!;
const btnPin = document.getElementById("btn-pin") as HTMLButtonElement;
const btnCardSidecar = document.getElementById("btn-card-sidecar") as HTMLButtonElement;
const btnCardClose = document.getElementById("btn-card-close") as HTMLButtonElement;
const cardQuote = document.getElementById("card-quote")!;
const cardBody = document.getElementById("card-body")!;
const followupForm = document.getElementById("followup-form") as HTMLFormElement;
const followupInput = document.getElementById("followup-input") as HTMLInputElement;
const btnFollowupSend = document.getElementById("btn-followup-send") as HTMLButtonElement;
const btnCardCopy = document.getElementById("btn-card-copy") as HTMLButtonElement;
const btnCardSpeak = document.getElementById("btn-card-speak") as HTMLButtonElement;
const btnCardRetry = document.getElementById("btn-card-retry") as HTMLButtonElement;
const btnCardModel = document.getElementById("btn-card-model") as HTMLButtonElement;
const cardModelMenu = document.getElementById("card-model-menu")!;
const btnCardContinue = document.getElementById("btn-card-continue") as HTMLButtonElement;

// --------------------------------------------------------------------- state

let selectedText = "";
let sourceApp: string | null = null;
let quickbarActions: QuickbarAction[] = [...DEFAULT_ACTIONS];
let activeClient = "deepseek";
let currentAction = "explain";
let currentCustomInstruction: string | null = null;
let cardOpen = false;
let askMode = false;
let pinned = false;
let loading = false;
let reqSeq = 0;
let lastConversationUrl: string | null = null;
let lastAnswerText = "";
let turns: TurnEntry[] = [];
let pillMenuOpen = false;
let pillMoreOpen = false;
let cardMenuOpen = false;
let copyHideTimer: number | null = null;
let speakingSource: "pill" | "card" | null = null;
let speakSeq = 0;

function visibleActions(): QuickbarAction[] {
  const filtered = quickbarActions.filter((a) => a.id !== "question");
  return filtered.length ? filtered : DEFAULT_ACTIONS;
}

function primaryPillActions(): QuickbarAction[] {
  return visibleActions().slice(0, PILL_MAX_ACTIONS);
}

function overflowPillActions(): QuickbarAction[] {
  return visibleActions().slice(PILL_MAX_ACTIONS);
}

function currentPillWidth(): number {
  const top = primaryPillActions();
  const totalVisualUnits = top.reduce((sum, act) => {
    const units = Math.min(6, Math.max(2, [...act.name].length));
    return sum + units;
  }, 0);
  const extraUnits = Math.max(0, totalVisualUnits - 8);
  return Math.min(700, PILL_BASE_W + extraUnits * 13);
}

function currentMoreMenuHeight(): number {
  const overflow = overflowPillActions();
  let items = 2; // 关闭划词悬浮窗 + 更多设置…
  let seps = 1;
  if (sourceApp) items += 1;
  if (HAS_SPEECH) {
    items += 1;
    seps += 1;
  }
  if (overflow.length > 0) {
    items += overflow.length;
    seps += 1;
  }
  return Math.min(380, 60 + 28 + items * 30 + seps * 10);
}

function updateSpeakButtons() {
  if (!HAS_SPEECH) {
    btnCardSpeak.hidden = true;
    return;
  }
  btnCardSpeak.hidden = false;
  const isCardSpeaking = speakingSource === "card";
  btnCardSpeak.textContent = isCardSpeaking ? "停止" : "朗读";
  btnCardSpeak.classList.toggle("speaking", isCardSpeaking);
}

function stopSpeaking() {
  speakSeq += 1;
  if (HAS_SPEECH) {
    try {
      window.speechSynthesis.cancel();
    } catch {
      // Ignore synthesis cancel errors.
    }
  }
  if (speakingSource !== null) {
    speakingSource = null;
    updateSpeakButtons();
    renderMoreMenu();
  }
}

function toggleSpeak(text: string, source: "pill" | "card") {
  if (!HAS_SPEECH) return;
  const clean = text.trim();
  if (!clean) return;
  if (speakingSource === source) {
    stopSpeaking();
    return;
  }
  stopSpeaking();
  const mySpeakSeq = ++speakSeq;
  try {
    const utter = new SpeechSynthesisUtterance(clean.slice(0, 2000));
    utter.lang = /[\u3400-\u9fff]/.test(clean) ? "zh-CN" : "en-US";
    utter.onend = () => {
      if (mySpeakSeq !== speakSeq) return;
      if (speakingSource === source) {
        speakingSource = null;
        updateSpeakButtons();
        renderMoreMenu();
      }
    };
    utter.onerror = () => {
      if (mySpeakSeq !== speakSeq) return;
      if (speakingSource === source) {
        speakingSource = null;
        updateSpeakButtons();
        renderMoreMenu();
      }
    };
    speakingSource = source;
    updateSpeakButtons();
    renderMoreMenu();
    window.speechSynthesis.speak(utter);
  } catch {
    if (mySpeakSeq === speakSeq) {
      speakingSource = null;
      updateSpeakButtons();
    }
  }
}

function renderPillActions() {
  pillActionsEl.replaceChildren();
  for (const act of primaryPillActions()) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "pill-btn";
    btn.dataset.action = act.id;
    btn.textContent = act.name;
    btn.title = act.name;
    btn.addEventListener("click", () => {
      void runQuery(act.id, null, false);
    });
    pillActionsEl.appendChild(btn);
  }
}

// ----------------------------------------------------------- safe Markdown DOM

function appendInlineFormatted(parent: HTMLElement, text: string) {
  // Handle inline `code` and **bold** safely without innerHTML.
  const tokenRe = /(`[^`]+`|\*\*[^*]+\*\*)/g;
  let lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = tokenRe.exec(text)) !== null) {
    if (m.index > lastIndex) {
      parent.appendChild(document.createTextNode(text.slice(lastIndex, m.index)));
    }
    const tok = m[0];
    if (tok.startsWith("`") && tok.endsWith("`")) {
      const code = document.createElement("code");
      code.textContent = tok.slice(1, -1);
      parent.appendChild(code);
    } else if (tok.startsWith("**") && tok.endsWith("**")) {
      const strong = document.createElement("strong");
      strong.textContent = tok.slice(2, -2);
      parent.appendChild(strong);
    }
    lastIndex = m.index + tok.length;
  }
  if (lastIndex < text.length) {
    parent.appendChild(document.createTextNode(text.slice(lastIndex)));
  }
}

function renderMarkdownFragment(raw: string): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "md";
  const lines = raw.replace(/\r\n/g, "\n").split("\n");
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Fenced code block
    if (line.trimStart().startsWith("```")) {
      i += 1;
      const codeLines: string[] = [];
      while (i < lines.length && !lines[i].trimStart().startsWith("```")) {
        codeLines.push(lines[i]);
        i += 1;
      }
      if (i < lines.length) i += 1;
      const pre = document.createElement("pre");
      const code = document.createElement("code");
      code.textContent = codeLines.join("\n");
      pre.appendChild(code);
      wrap.appendChild(pre);
      continue;
    }

    if (!line.trim()) {
      i += 1;
      continue;
    }

    // Heading
    const headingMatch = /^(#{1,3})\s+(.+)$/.exec(line.trim());
    if (headingMatch) {
      const level = Math.min(3, headingMatch[1].length);
      const h = document.createElement(`h${level}`);
      appendInlineFormatted(h, headingMatch[2]);
      wrap.appendChild(h);
      i += 1;
      continue;
    }

    // Unordered list
    if (/^\s*[-*•]\s+/.test(line)) {
      const ul = document.createElement("ul");
      while (i < lines.length && /^\s*[-*•]\s+/.test(lines[i])) {
        const li = document.createElement("li");
        appendInlineFormatted(li, lines[i].replace(/^\s*[-*•]\s+/, ""));
        ul.appendChild(li);
        i += 1;
      }
      wrap.appendChild(ul);
      continue;
    }

    // Ordered list
    if (/^\s*\d+\.\s+/.test(line)) {
      const ol = document.createElement("ol");
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        const li = document.createElement("li");
        appendInlineFormatted(li, lines[i].replace(/^\s*\d+\.\s+/, ""));
        ol.appendChild(li);
        i += 1;
      }
      wrap.appendChild(ol);
      continue;
    }

    // Paragraph (coalesce contiguous plain lines)
    const paraLines: string[] = [line];
    i += 1;
    while (
      i < lines.length &&
      lines[i].trim() &&
      !lines[i].trimStart().startsWith("```") &&
      !/^#{1,3}\s+/.test(lines[i].trim()) &&
      !/^\s*[-*•]\s+/.test(lines[i]) &&
      !/^\s*\d+\.\s+/.test(lines[i])
    ) {
      paraLines.push(lines[i]);
      i += 1;
    }
    const p = document.createElement("p");
    paraLines.forEach((pl, idx) => {
      if (idx > 0) p.appendChild(document.createElement("br"));
      appendInlineFormatted(p, pl);
    });
    wrap.appendChild(p);
  }

  return wrap;
}

// ------------------------------------------------------------------ UI helpers

function renderModelMenus() {
  pillModelName.textContent = clientName(activeClient);
  for (const menu of [pillModelMenu, cardModelMenu]) {
    menu.replaceChildren();
    for (const c of CLIENTS) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "model-opt";
      btn.role = "menuitemradio";
      btn.setAttribute("aria-checked", String(c.id === activeClient));
      const lab = document.createElement("span");
      lab.textContent = c.name;
      btn.appendChild(lab);
      if (c.id === activeClient) {
        const chk = document.createElement("span");
        chk.className = "check";
        chk.textContent = "✓";
        btn.appendChild(chk);
      }
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const prev = activeClient;
        activeClient = c.id;
        renderModelMenus();
        if (menu === pillModelMenu) {
          closePillModelMenu();
        } else {
          closeCardModelMenu();
          if (cardOpen && (prev !== c.id || !lastAnswerText)) {
            void runQuery(currentAction, currentCustomInstruction, false);
          }
        }
      });
      menu.appendChild(btn);
    }
  }
}

function renderMoreMenu() {
  pillMoreMenu.replaceChildren();

  const overflow = overflowPillActions();
  if (overflow.length > 0) {
    for (const act of overflow) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "model-opt";
      btn.role = "menuitem";
      btn.textContent = act.name;
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        closePillMoreMenu(true);
        void runQuery(act.id, null, false);
      });
      pillMoreMenu.appendChild(btn);
    }
    const sepTop = document.createElement("div");
    sepTop.className = "menu-sep";
    pillMoreMenu.appendChild(sepTop);
  }

  if (HAS_SPEECH) {
    const speakBtn = document.createElement("button");
    speakBtn.type = "button";
    speakBtn.className = "model-opt";
    speakBtn.role = "menuitem";
    speakBtn.textContent = speakingSource === "pill" ? "停止朗读" : "朗读选中文字";
    speakBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      toggleSpeak(selectedText, "pill");
    });
    pillMoreMenu.appendChild(speakBtn);

    const sepSpeak = document.createElement("div");
    sepSpeak.className = "menu-sep";
    pillMoreMenu.appendChild(sepSpeak);
  }

  if (sourceApp) {
    const appLabel = sourceApp.replace(/\.exe$/i, "");
    const exclBtn = document.createElement("button");
    exclBtn.type = "button";
    exclBtn.className = "model-opt";
    exclBtn.role = "menuitem";
    exclBtn.textContent = `在 ${appLabel} 中禁用`;
    exclBtn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      stopSpeaking();
      closePillMoreMenu(true);
      void invoke("quickbar_exclude_current_app");
    });
    pillMoreMenu.appendChild(exclBtn);
  }

  const offBtn = document.createElement("button");
  offBtn.type = "button";
  offBtn.className = "model-opt";
  offBtn.role = "menuitem";
  offBtn.textContent = "关闭划词悬浮窗";
  offBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    stopSpeaking();
    closePillMoreMenu(true);
    void invoke("quickbar_disable_popup");
  });
  pillMoreMenu.appendChild(offBtn);

  const sep = document.createElement("div");
  sep.className = "menu-sep";
  pillMoreMenu.appendChild(sep);

  const settingsBtn = document.createElement("button");
  settingsBtn.type = "button";
  settingsBtn.className = "model-opt";
  settingsBtn.role = "menuitem";
  settingsBtn.textContent = "更多设置…";
  settingsBtn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    stopSpeaking();
    closePillMoreMenu(true);
    void invoke("quickbar_open_settings");
  });
  pillMoreMenu.appendChild(settingsBtn);
}

async function openPillModelMenu() {
  if (pillMenuOpen) return;
  if (pillMoreOpen) {
    pillMoreOpen = false;
    pillMoreMenu.hidden = true;
    btnPillMore.setAttribute("aria-expanded", "false");
  }
  pillMenuOpen = true;
  btnPillModel.setAttribute("aria-expanded", "true");
  await invoke("quickbar_resize", {
    width: currentPillWidth(),
    height: PILL_MENU_H,
    cardOpen: false,
    activate: false,
  });
  if (pillMenuOpen && !cardOpen) {
    pillModelMenu.hidden = false;
  }
}

function closePillModelMenu(skipResize = false) {
  if (!pillMenuOpen) return;
  pillMenuOpen = false;
  pillModelMenu.hidden = true;
  btnPillModel.setAttribute("aria-expanded", "false");
  if (!skipResize && !cardOpen && !pillMoreOpen) {
    void invoke("quickbar_resize", {
      width: currentPillWidth(),
      height: PILL_H,
      cardOpen: false,
      activate: false,
    });
  }
}

async function openPillMoreMenu() {
  if (pillMoreOpen) return;
  if (pillMenuOpen) {
    pillMenuOpen = false;
    pillModelMenu.hidden = true;
    btnPillModel.setAttribute("aria-expanded", "false");
  }
  pillMoreOpen = true;
  btnPillMore.setAttribute("aria-expanded", "true");
  await invoke("quickbar_resize", {
    width: currentPillWidth(),
    height: currentMoreMenuHeight(),
    cardOpen: false,
    activate: false,
  });
  if (pillMoreOpen && !cardOpen) {
    pillMoreMenu.hidden = false;
  }
}

function closePillMoreMenu(skipResize = false) {
  if (!pillMoreOpen) return;
  pillMoreOpen = false;
  pillMoreMenu.hidden = true;
  btnPillMore.setAttribute("aria-expanded", "false");
  if (!skipResize && !cardOpen && !pillMenuOpen) {
    void invoke("quickbar_resize", {
      width: currentPillWidth(),
      height: PILL_H,
      cardOpen: false,
      activate: false,
    });
  }
}

function openCardModelMenu() {
  cardMenuOpen = true;
  cardModelMenu.hidden = false;
  btnCardModel.setAttribute("aria-expanded", "true");
}

function closeCardModelMenu() {
  cardMenuOpen = false;
  cardModelMenu.hidden = true;
  btnCardModel.setAttribute("aria-expanded", "false");
}

function setAskMode(on: boolean) {
  askMode = on;
  pillMain.hidden = on;
  pillAskForm.hidden = !on;
  if (on) {
    closePillModelMenu();
    closePillMoreMenu();
    askInput.value = "";
    void invoke("quickbar_activate_input").then(() => {
      askInput.focus();
    });
  }
}

function renderLoadingInCard(pendingQuestion?: string) {
  const frag = document.createDocumentFragment();
  clearTransient();
  if (pendingQuestion) {
    const q = document.createElement("div");
    q.className = "turn-q";
    q.textContent = pendingQuestion;
    frag.appendChild(q);
  }
  const label = document.createElement("div");
  label.className = "loading-label";
  label.textContent = `正在调用 ${clientName(activeClient)}…`;
  const s1 = document.createElement("div");
  s1.className = "shimmer";
  const s2 = document.createElement("div");
  s2.className = "shimmer short";
  frag.append(label, s1, s2);
  cardBody.appendChild(frag);
  cardBody.scrollTop = cardBody.scrollHeight;
}

// Completed turns are append-only. Only the pending question, loading
// indicator or error notice at the end is transient.
let renderedTurns = 0;
let historyEnd: ChildNode | null = null;
function clearHistory() {
  turns = [];
  renderedTurns = 0;
  historyEnd = null;
  cardBody.replaceChildren();
}

function clearTransient() {
  if (!turns.length && renderedTurns) clearHistory();
  while (cardBody.lastChild !== historyEnd && cardBody.lastChild) {
    cardBody.lastChild.remove();
  }
}

function renderTurnsInCard() {
  clearTransient();
  const frag = document.createDocumentFragment();
  for (let i = renderedTurns; i < turns.length; i++) {
    const t = turns[i];
    if (t.question) {
      const q = document.createElement("div");
      q.className = "turn-q";
      q.textContent = t.question;
      frag.appendChild(q);
    }
    frag.appendChild(renderMarkdownFragment(t.answer));
  }
  cardBody.appendChild(frag);
  historyEnd = cardBody.lastChild;
  renderedTurns = turns.length;
  cardBody.scrollTop = cardBody.scrollHeight;
}

function renderNoticeInCard(
  text: string,
  opts: { showLogin?: boolean; showRetry?: boolean },
) {
  const frag = document.createDocumentFragment();
  clearTransient();

  const box = document.createElement("div");
  box.className = "notice-box";
  const p = document.createElement("div");
  p.className = "notice-text";
  p.textContent = text;
  const ops = document.createElement("div");
  ops.className = "notice-ops";

  if (opts.showLogin) {
    const loginBtn = document.createElement("button");
    loginBtn.type = "button";
    loginBtn.className = "notice-btn primary";
    loginBtn.textContent = `打开 ${clientName(activeClient)} 登录`;
    loginBtn.addEventListener("click", () => {
      void invoke("quickbar_open_login", { client: activeClient });
    });
    ops.appendChild(loginBtn);
  }

  if (opts.showRetry) {
    const retryBtn = document.createElement("button");
    retryBtn.type = "button";
    retryBtn.className = "notice-btn primary";
    retryBtn.textContent = "重试";
    retryBtn.addEventListener("click", () => {
      void runQuery(currentAction, currentCustomInstruction, false);
    });
    ops.appendChild(retryBtn);
  }

  const sidecarBtn = document.createElement("button");
  sidecarBtn.type = "button";
  sidecarBtn.className = "notice-btn";
  sidecarBtn.textContent = "在 pocketAI 小窗打开";
  sidecarBtn.addEventListener("click", () => {
    void handoffToSidecar(false);
  });
  ops.appendChild(sidecarBtn);

  box.append(p, ops);
  frag.appendChild(box);
  cardBody.appendChild(frag);
  cardBody.scrollTop = cardBody.scrollHeight;
}

function updateCardHeader(latencyMs?: number) {
  const actionLabel = currentCustomInstruction
    ? "随手问"
    : quickbarActions.find((a) => a.id === currentAction)?.name ??
      ACTION_LABELS[currentAction] ??
      "解释";
  cardTitleText.textContent = `${actionLabel} · ${clientName(activeClient)}`;
  if (typeof latencyMs === "number" && latencyMs > 0) {
    cardLatency.textContent = `${(latencyMs / 1000).toFixed(1)}s`;
    cardLatency.hidden = false;
  } else {
    cardLatency.hidden = true;
  }
}

function buildConversationContext(): string | null {
  if (!turns.length) return null;
  return turns
    .map((t) => (t.question ? `追问：${t.question}\n回复：${t.answer}` : `上一轮回复：${t.answer}`))
    .join("\n\n");
}

// ------------------------------------------------------------------- actions

async function runQuery(
  action: string,
  customInstruction: string | null,
  isFollowup: boolean,
) {
  stopSpeaking();
  const mySeq = ++reqSeq;
  closePillModelMenu(true);
  closePillMoreMenu(true);
  closeCardModelMenu();

  if (!isFollowup) {
    currentAction = action;
    currentCustomInstruction = customInstruction;
    clearHistory();
    lastAnswerText = "";
    lastConversationUrl = null;
  }

  cardOpen = true;
  askMode = false;
  loading = true;
  stage.dataset.view = "card";
  pillBar.hidden = true;
  answerCard.hidden = false;
  btnCardRetry.hidden = true;
  btnFollowupSend.disabled = true;

  const compactQuote = selectedText.replace(/\s+/g, " ").trim();
  cardQuote.textContent = `「${compactQuote}」`;
  updateCardHeader();
  renderLoadingInCard(isFollowup ? customInstruction ?? undefined : undefined);

  const desiredHeight = turns.length > 0 ? CARD_TALL_H : CARD_H;
  try {
    await invoke("quickbar_resize", {
      width: CARD_W,
      height: desiredHeight,
      cardOpen: true,
      activate: false,
    });
    if (mySeq !== reqSeq) return;
    const ctx = isFollowup ? buildConversationContext() : null;
    const res = await invoke<QuickAnswerResponse>("quickbar_answer", {
      client: activeClient,
      action: isFollowup ? "question" : action,
      instruction: customInstruction,
      text: selectedText,
      context: ctx,
      includeContext: Boolean(ctx),
    });
    if (mySeq !== reqSeq) return;
    loading = false;
    btnFollowupSend.disabled = false;

    if (res.needs_user_action) {
      updateCardHeader();
      renderNoticeInCard(
        res.hint || `请先登录或完成 ${clientName(activeClient)} 验证后再试`,
        { showLogin: true, showRetry: true },
      );
      return;
    }

    if (!res.ok || !res.answer.trim()) {
      btnCardRetry.hidden = false;
      updateCardHeader();
      renderNoticeInCard(res.hint || `${clientName(activeClient)} 暂时没有返回内容`, {
        showRetry: true,
      });
      return;
    }

    lastAnswerText = res.answer.trim();
    if (res.conversation_url) {
      lastConversationUrl = res.conversation_url;
    }
    turns.push({
      question: isFollowup ? customInstruction ?? undefined : undefined,
      answer: lastAnswerText,
      latencyMs: res.latency_ms,
    });
    updateCardHeader(res.latency_ms);
    renderTurnsInCard();

    if (desiredHeight !== CARD_TALL_H && (lastAnswerText.length > 260 || turns.length > 1)) {
      void invoke("quickbar_resize", {
        width: CARD_W,
        height: CARD_TALL_H,
        cardOpen: true,
        activate: false,
      });
    }
  } catch (err) {
    if (mySeq !== reqSeq) return;
    loading = false;
    btnFollowupSend.disabled = false;
    btnCardRetry.hidden = false;
    updateCardHeader();
    renderNoticeInCard(String(err || "请求失败，请重试"), { showRetry: true });
  }
}

async function handoffToSidecar(preferConversationUrl: boolean) {
  stopSpeaking();
  const ctx = buildConversationContext();
  await invoke("quickbar_open_sidecar", {
    client: activeClient,
    action: currentAction,
    instruction: currentCustomInstruction,
    text: selectedText,
    context: ctx,
    includeContext: Boolean(ctx),
    openUrl: preferConversationUrl ? lastConversationUrl : null,
  });
}

function resetToPill(payload: QuickbarShowPayload) {
  stopSpeaking();
  if (copyHideTimer !== null) {
    clearTimeout(copyHideTimer);
    copyHideTimer = null;
  }
  reqSeq += 1;
  selectedText = payload.text || "";
  sourceApp = payload.source_app || null;
  if (Array.isArray(payload.actions) && payload.actions.length > 0) {
    quickbarActions = payload.actions;
  }
  activeClient = payload.client || "deepseek";
  applyThemeAttr(payload.theme || "system");

  cardOpen = false;
  askMode = false;
  loading = false;
  pinned = false;
  clearHistory();
  lastAnswerText = "";
  lastConversationUrl = null;
  currentCustomInstruction = null;
  pillMenuOpen = false;
  pillMoreOpen = false;
  cardMenuOpen = false;

  stage.dataset.view = "pill";
  pillBar.hidden = false;
  pillMain.hidden = false;
  pillAskForm.hidden = true;
  answerCard.hidden = true;
  pillModelMenu.hidden = true;
  pillMoreMenu.hidden = true;
  cardModelMenu.hidden = true;
  btnPin.setAttribute("aria-pressed", "false");
  btnPillModel.setAttribute("aria-expanded", "false");
  btnPillMore.setAttribute("aria-expanded", "false");
  btnCardModel.setAttribute("aria-expanded", "false");
  followupInput.value = "";
  btnCopy.textContent = "复制";
  btnCopy.classList.remove("copied");
  renderPillActions();
  renderModelMenus();
  renderMoreMenu();
  updateSpeakButtons();

  const desiredW = currentPillWidth();
  if (Math.abs(window.innerWidth - desiredW) > 2) {
    void invoke("quickbar_resize", {
      width: desiredW,
      height: PILL_H,
      cardOpen: false,
      activate: false,
    });
  }
}

// ------------------------------------------------------------------ bindings

btnCopy.addEventListener("click", async () => {
  if (!selectedText) return;
  const seq = reqSeq;
  try {
    await invoke("quickbar_copy_text", { text: selectedText });
    if (seq !== reqSeq) return;
    btnCopy.textContent = "已复制";
    btnCopy.classList.add("copied");
    if (copyHideTimer !== null) clearTimeout(copyHideTimer);
    copyHideTimer = window.setTimeout(() => {
      copyHideTimer = null;
      if (seq !== reqSeq) return;
      stopSpeaking();
      void invoke("quickbar_hide");
    }, 320);
  } catch {
    if (seq === reqSeq) btnCopy.textContent = "失败";
  }
});

btnAsk.addEventListener("click", () => setAskMode(true));
btnAskClose.addEventListener("click", () => setAskMode(false));

askInput.addEventListener("pointerdown", () => {
  void invoke("quickbar_activate_input");
});

pillAskForm.addEventListener("submit", (ev) => {
  ev.preventDefault();
  const q = askInput.value.trim();
  if (!q) return;
  void runQuery("question", q, false);
});

btnPillModel.addEventListener("click", (ev) => {
  ev.stopPropagation();
  if (pillMenuOpen) closePillModelMenu();
  else void openPillModelMenu();
});

btnPillMore.addEventListener("click", (ev) => {
  ev.stopPropagation();
  if (pillMoreOpen) closePillMoreMenu();
  else void openPillMoreMenu();
});

btnPillSidecar.addEventListener("click", () => {
  void handoffToSidecar(false);
});
btnPillClose.addEventListener("click", () => {
  stopSpeaking();
  void invoke("quickbar_hide");
});
btnAskSidecar.addEventListener("click", () => {
  const q = askInput.value.trim();
  currentCustomInstruction = q || null;
  void handoffToSidecar(false);
});

btnPin.addEventListener("click", async () => {
  pinned = !pinned;
  btnPin.setAttribute("aria-pressed", String(pinned));
  await invoke("quickbar_set_pinned", { pinned });
});

btnCardSidecar.addEventListener("click", () => {
  void handoffToSidecar(Boolean(lastConversationUrl));
});

btnCardContinue.addEventListener("click", () => {
  void handoffToSidecar(Boolean(lastConversationUrl));
});

btnCardClose.addEventListener("click", () => {
  stopSpeaking();
  void invoke("quickbar_hide");
});

btnCardSpeak.addEventListener("click", () => {
  const toRead = lastAnswerText || selectedText;
  if (!toRead) return;
  toggleSpeak(toRead, "card");
});

btnCardCopy.addEventListener("click", async () => {
  const toCopy = lastAnswerText || selectedText;
  if (!toCopy) return;
  try {
    await invoke("quickbar_copy_text", { text: toCopy });
    btnCardCopy.textContent = "已复制";
    btnCardCopy.classList.add("copied");
    setTimeout(() => {
      btnCardCopy.textContent = "复制";
      btnCardCopy.classList.remove("copied");
    }, 1400);
  } catch {
    btnCardCopy.textContent = "失败";
  }
});

btnCardRetry.addEventListener("click", () => {
  void runQuery(currentAction, currentCustomInstruction, false);
});

btnCardModel.addEventListener("click", (ev) => {
  ev.stopPropagation();
  if (cardMenuOpen) closeCardModelMenu();
  else openCardModelMenu();
});

followupInput.addEventListener("pointerdown", () => {
  void invoke("quickbar_activate_input").then(() => {
    followupInput.focus();
  });
});

followupForm.addEventListener("submit", (ev) => {
  ev.preventDefault();
  if (loading) return;
  const q = followupInput.value.trim();
  if (!q) return;
  followupInput.value = "";
  void runQuery("question", q, true);
});

document.addEventListener("click", (ev) => {
  const target = ev.target as Node | null;
  if (pillMenuOpen && target && !pillModelMenu.contains(target) && !btnPillModel.contains(target)) {
    closePillModelMenu();
  }
  if (pillMoreOpen && target && !pillMoreMenu.contains(target) && !btnPillMore.contains(target)) {
    closePillMoreMenu();
  }
  if (cardMenuOpen && target && !cardModelMenu.contains(target) && !btnCardModel.contains(target)) {
    closeCardModelMenu();
  }
});

window.addEventListener("keydown", (ev) => {
  if (ev.key !== "Escape") return;
  ev.preventDefault();
  if (pillMenuOpen) {
    closePillModelMenu();
  } else if (pillMoreOpen) {
    closePillMoreMenu();
  } else if (cardMenuOpen) {
    closeCardModelMenu();
  } else if (askMode) {
    setAskMode(false);
  } else {
    stopSpeaking();
    void invoke("quickbar_hide");
  }
});

window.addEventListener("beforeunload", () => {
  stopSpeaking();
});

// ----------------------------------------------------------------- Tauri IPC

void listen<QuickbarShowPayload>("quickbar-show", (ev) => {
  resetToPill(ev.payload);
});

void listen("quickbar-hidden", () => {
  reqSeq += 1;
  clearHistory();
  lastAnswerText = "";
  selectedText = "";
  cardQuote.textContent = "";
  lastConversationUrl = null;
  currentCustomInstruction = null;
  cardOpen = false;
  askMode = false;
  loading = false;
  pinned = false;
  pillMenuOpen = false;
  pillMoreOpen = false;
  cardMenuOpen = false;
  // Reset DOM shell back to clean pill while hidden so the next show never flashes an old Answer Card.
  stage.dataset.view = "pill";
  pillBar.hidden = false;
  pillMain.hidden = false;
  pillAskForm.hidden = true;
  answerCard.hidden = true;
  pillModelMenu.hidden = true;
  pillMoreMenu.hidden = true;
  cardModelMenu.hidden = true;
  btnPin.setAttribute("aria-pressed", "false");
  btnPillModel.setAttribute("aria-expanded", "false");
  btnPillMore.setAttribute("aria-expanded", "false");
  btnCardModel.setAttribute("aria-expanded", "false");
  btnCopy.textContent = "复制";
  btnCopy.classList.remove("copied");
  if (copyHideTimer !== null) clearTimeout(copyHideTimer);
  copyHideTimer = null;
  stopSpeaking();
});

void listen<QuickbarAction[]>("actions-changed", (ev) => {
  if (Array.isArray(ev.payload) && ev.payload.length > 0) {
    quickbarActions = ev.payload;
    renderPillActions();
    renderMoreMenu();
  }
});

void listen<string>("theme-changed", (ev) => {
  applyThemeAttr(ev.payload);
});

(async () => {
  renderPillActions();
  renderModelMenus();
  renderMoreMenu();
  updateSpeakButtons();
  const initial = await invoke<QuickbarShowPayload | null>("quickbar_ready");
  if (initial && initial.text) {
    resetToPill(initial);
  }
})();
