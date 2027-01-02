import { invoke } from "@tauri-apps/api/core";
import type { BridgeStatusPayload } from "./types";
import { consumeInlineConfirm, flashButtonLabel, setSwitch } from "./ui-helpers";

function maskToken(t: string): string {
  if (!t || t.length < 10) return "已生成本地密钥";
  return `密钥 ${t.slice(0, 6)}…${t.slice(-4)}`;
}

export function initBridgePanel() {
  const bridgeEnabledSwitch = document.getElementById("bridge-enabled") as HTMLButtonElement;
  const bridgeSilentSwitch = document.getElementById("bridge-silent") as HTMLButtonElement;
  const bridgeEndpointEl = document.getElementById("bridge-endpoint")!;
  const bridgeTokenMaskEl = document.getElementById("bridge-token-mask")!;
  const bridgeCopyBtn = document.getElementById("bridge-copy") as HTMLButtonElement;
  const bridgeResetBtn = document.getElementById("bridge-reset-token") as HTMLButtonElement;
  const ollamaUrlInput = document.getElementById("ollama-url") as HTMLInputElement;
  const ollamaModelInput = document.getElementById("ollama-model") as HTMLInputElement;
  const ollamaProbeBtn = document.getElementById("ollama-probe") as HTMLButtonElement;
  const ollamaSaveBtn = document.getElementById("ollama-save") as HTMLButtonElement;
  const ollamaStatusEl = document.getElementById("ollama-status")!;
  const bridgeMsg = document.getElementById("bridge-msg")!;

  let bridgeState: BridgeStatusPayload | null = null;
  let bridgeTokenHintTimer: number | null = null;

  function renderBridge(b: BridgeStatusPayload) {
    bridgeState = b;
    setSwitch(bridgeEnabledSwitch, b.enabled);
    setSwitch(bridgeSilentSwitch, b.allow_silent_complete);
    bridgeEndpointEl.textContent = b.enabled ? `127.0.0.1:${b.port}` : "已停用";
    bridgeTokenMaskEl.textContent = maskToken(b.token);
    ollamaUrlInput.value = b.ollama_url || "http://127.0.0.1:11434";
    ollamaModelInput.value = b.ollama_model || "";
    ollamaStatusEl.textContent = b.ollama_model
      ? `已配置 ${b.ollama_model}`
      : "可选 · 用于按键级灰字补全";
  }

  bridgeEnabledSwitch.addEventListener("click", async () => {
    const next = bridgeEnabledSwitch.getAttribute("aria-checked") !== "true";
    const updated = await invoke<BridgeStatusPayload>("set_bridge_enabled", { enabled: next });
    renderBridge(updated);
  });

  bridgeSilentSwitch.addEventListener("click", async () => {
    const next = bridgeSilentSwitch.getAttribute("aria-checked") !== "true";
    const updated = await invoke<BridgeStatusPayload>("set_bridge_silent_complete", {
      enabled: next,
    });
    renderBridge(updated);
  });

  bridgeCopyBtn.addEventListener("click", async () => {
    if (!bridgeState) return;
    const payload = JSON.stringify({ url: bridgeState.url, token: bridgeState.token });
    try {
      await navigator.clipboard.writeText(payload);
      const old = bridgeCopyBtn.textContent;
      bridgeCopyBtn.textContent = "已复制";
      bridgeMsg.textContent = "";
      setTimeout(() => {
        bridgeCopyBtn.textContent = old || "复制配置";
      }, 1500);
    } catch (err) {
      bridgeMsg.textContent = String(err);
    }
  });

  bridgeResetBtn.addEventListener("click", async () => {
    if (!consumeInlineConfirm(bridgeResetBtn, "确认重置？", "重置密钥")) {
      return;
    }
    const updated = await invoke<BridgeStatusPayload>("reset_bridge_token");
    renderBridge(updated);
    bridgeMsg.textContent = "";
    flashButtonLabel(bridgeResetBtn, "已重置", "重置密钥", 1500);
    bridgeTokenMaskEl.textContent = "密钥已更新，请重新复制配置";
    if (bridgeTokenHintTimer !== null) window.clearTimeout(bridgeTokenHintTimer);
    bridgeTokenHintTimer = window.setTimeout(() => {
      bridgeTokenHintTimer = null;
      if (bridgeState) bridgeTokenMaskEl.textContent = maskToken(bridgeState.token);
    }, 3000);
  });

  ollamaProbeBtn.addEventListener("click", async () => {
    ollamaStatusEl.textContent = "正在检测…";
    bridgeMsg.textContent = "";
    try {
      const models = await invoke<string[]>("probe_ollama", { url: ollamaUrlInput.value });
      if (models.length > 0) {
        if (!ollamaModelInput.value.trim()) {
          ollamaModelInput.value = models[0];
        }
        ollamaStatusEl.textContent = `已检测到 ${models.length} 个模型（${models[0]}）`;
      } else {
        ollamaStatusEl.textContent = "已连接，但尚未拉取模型";
      }
    } catch (err) {
      ollamaStatusEl.textContent = "未检测到本地 Ollama";
      bridgeMsg.textContent = String(err);
    }
  });

  ollamaSaveBtn.addEventListener("click", async () => {
    bridgeMsg.textContent = "";
    try {
      const updated = await invoke<BridgeStatusPayload>("set_bridge_ollama", {
        url: ollamaUrlInput.value,
        model: ollamaModelInput.value,
      });
      renderBridge(updated);
      const old = ollamaSaveBtn.textContent;
      ollamaSaveBtn.textContent = "已保存";
      setTimeout(() => {
        ollamaSaveBtn.textContent = old || "保存";
      }, 1200);
    } catch (err) {
      bridgeMsg.textContent = String(err);
    }
  });

  return { renderBridge };
}
