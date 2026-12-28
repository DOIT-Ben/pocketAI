"use strict";

(function () {
  const S = globalThis.PocketAIBridgeShared;
  const dotEl = document.getElementById("dot");
  const statusTextEl = document.getElementById("status-text");
  const pasteBox = document.getElementById("paste-box");
  const urlInput = document.getElementById("bridge-url");
  const tokenInput = document.getElementById("bridge-token");
  const clientSeg = document.getElementById("client-seg");
  const swSelection = document.getElementById("sw-selection");
  const swContext = document.getElementById("sw-context");
  const swSidecar = document.getElementById("sw-sidecar");
  const swPredict = document.getElementById("sw-predict");
  const msgEl = document.getElementById("msg");

  function setMsg(text, isErr) {
    msgEl.textContent = text || "";
    msgEl.classList.toggle("err", !!isErr);
  }

  function setSwitch(el, on) {
    el.setAttribute("aria-checked", String(!!on));
  }

  function setClient(id) {
    for (const b of clientSeg.querySelectorAll("button")) {
      b.setAttribute("aria-current", String(b.dataset.id === id));
    }
  }

  async function save(patch) {
    await chrome.storage.local.set(patch);
  }

  async function checkHealth() {
    statusTextEl.textContent = "检测中…";
    dotEl.classList.remove("ok");
    const res = await chrome.runtime.sendMessage({ type: "BRIDGE_HEALTH" });
    if (res && res.ok) {
      dotEl.classList.add("ok");
      const extra = res.ollama_configured ? " · Ollama" : res.silent_complete_enabled ? " · 网页预测" : "";
      statusTextEl.textContent = `已连接 :${res.port}${extra}`;
      const act = await chrome.runtime.sendMessage({ type: "BRIDGE_ACTIONS" });
      if (act && !act.ok && act.error === "missing_token") {
        setMsg("请粘贴 pocketAI 桥接配置以完成密钥配对", false);
      } else if (act && !act.ok) {
        setMsg(act.message || "密钥校验失败", true);
      } else {
        setMsg("", false);
      }
    } else {
      statusTextEl.textContent = "未连接";
      setMsg(res?.message || "请先启动 pocketAI", true);
    }
  }

  document.getElementById("recheck").addEventListener("click", () => void checkHealth());

  document.getElementById("apply-paste").addEventListener("click", async () => {
    const parsed = S.parseBridgeConfigPaste(pasteBox.value);
    if (!parsed) {
      setMsg("未能识别配置 JSON，请从 pocketAI 设置页点「复制配置」", true);
      return;
    }
    urlInput.value = parsed.bridgeUrl;
    tokenInput.value = parsed.bridgeToken;
    pasteBox.value = "";
    await save(parsed);
    setMsg("配置已导入", false);
    await checkHealth();
  });

  const saveManual = async () => {
    const bridgeUrl = S.normalizeBridgeUrl(urlInput.value);
    const bridgeToken = tokenInput.value.trim();
    urlInput.value = bridgeUrl;
    await save({ bridgeUrl, bridgeToken });
    await checkHealth();
  };
  urlInput.addEventListener("change", () => void saveManual());
  tokenInput.addEventListener("change", () => void saveManual());

  clientSeg.addEventListener("click", (e) => {
    const btn = e.target.closest("button");
    if (!btn) return;
    setClient(btn.dataset.id);
    void save({ client: btn.dataset.id });
  });

  for (const [el, key] of [
    [swSelection, "selectionBarEnabled"],
    [swContext, "includeContextDefault"],
    [swSidecar, "sidecarDefault"],
    [swPredict, "autoPredictEnabled"],
  ]) {
    el.addEventListener("click", () => {
      const next = el.getAttribute("aria-checked") !== "true";
      setSwitch(el, next);
      void save({ [key]: next });
    });
  }

  chrome.storage.local.get(S.DEFAULT_SETTINGS, (cfg) => {
    urlInput.value = cfg.bridgeUrl || S.DEFAULT_BRIDGE_URL;
    tokenInput.value = cfg.bridgeToken || "";
    setClient(cfg.client || "deepseek");
    setSwitch(swSelection, cfg.selectionBarEnabled !== false);
    setSwitch(swContext, cfg.includeContextDefault !== false);
    setSwitch(swSidecar, cfg.sidecarDefault !== false);
    setSwitch(swPredict, cfg.autoPredictEnabled !== false);
    void checkHealth();
  });
})();
