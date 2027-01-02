import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { RunningAppEntry } from "./types";
import { consumeInlineConfirm, flashButtonLabel } from "./ui-helpers";

const FRIENDLY_APP_NAMES: Record<string, { label: string; badge: string }> = {
  "chatgpt.exe": { label: "Codex / ChatGPT", badge: "C" },
  "codex.exe": { label: "Codex", badge: "C" },
  "doubao.exe": { label: "豆包", badge: "豆" },
  "deepseek harness.exe": { label: "DeepSeek Harness", badge: "D" },
  "yuanbao.exe": { label: "腾讯元宝", badge: "元" },
  "kimi.exe": { label: "Kimi", badge: "K" },
  "cherry studio.exe": { label: "Cherry Studio", badge: "C" },
  "antigravity.exe": { label: "Antigravity", badge: "A" },
  "weixin.exe": { label: "微信", badge: "微" },
  "wechat.exe": { label: "微信", badge: "微" },
  "qq.exe": { label: "QQ", badge: "Q" },
  "feishu.exe": { label: "飞书", badge: "飞" },
  "dingtalk.exe": { label: "钉钉", badge: "钉" },
  "code.exe": { label: "VS Code", badge: "V" },
  "cursor.exe": { label: "Cursor", badge: "C" },
  "chrome.exe": { label: "Chrome", badge: "C" },
  "msedge.exe": { label: "Edge", badge: "E" },
  "firefox.exe": { label: "Firefox", badge: "F" },
  "wps.exe": { label: "WPS Office", badge: "W" },
  "winword.exe": { label: "Word", badge: "W" },
  "notepad.exe": { label: "记事本", badge: "记" },
};

function friendlyAppMeta(procName: string): { label: string; badge: string } {
  const key = procName.trim().toLowerCase();
  if (FRIENDLY_APP_NAMES[key]) return FRIENDLY_APP_NAMES[key];
  const stem = procName.replace(/\.exe$/i, "").trim();
  const label = stem ? stem.charAt(0).toUpperCase() + stem.slice(1) : procName;
  const badge = ([...label][0] || "A").toUpperCase();
  return { label, badge };
}

export function initExcludedApps() {
  const excludedAppsToggle = document.getElementById("excluded-apps-toggle") as HTMLButtonElement;
  const excludedAppsCount = document.getElementById("excluded-apps-count")!;
  const excludedAppsPanel = document.getElementById("excluded-apps-panel")!;
  const excludedAppsList = document.getElementById("excluded-apps-list")!;
  const excludedAppInput = document.getElementById("excluded-app-input") as HTMLInputElement;
  const addExcludedAppBtn = document.getElementById("add-excluded-app") as HTMLButtonElement;
  const pickRunningAppBtn = document.getElementById("pick-running-app") as HTMLButtonElement;
  const runningAppsPicker = document.getElementById("running-apps-picker")!;
  const resetExcludedAppsBtn = document.getElementById("reset-excluded-apps") as HTMLButtonElement;

  let currentExcludedApps: string[] = [];
  let lastExcludedAppsKey = "";

  function renderExcludedApps(apps: string[]) {
    currentExcludedApps = apps;
    excludedAppsCount.textContent = apps.length ? `已屏蔽 ${apps.length} 个` : "未屏蔽";
    const key = apps.join("\u0000");
    if (key === lastExcludedAppsKey && excludedAppsList.childElementCount > 0) {
      return;
    }
    lastExcludedAppsKey = key;
    excludedAppsList.replaceChildren();
    if (!apps.length) {
      const empty = document.createElement("span");
      empty.className = "excl-empty";
      empty.textContent = "暂无屏蔽应用";
      excludedAppsList.appendChild(empty);
      return;
    }
    for (const app of apps) {
      const meta = friendlyAppMeta(app);
      const card = document.createElement("div");
      card.className = "excl-card";

      const avatar = document.createElement("span");
      avatar.className = "excl-avatar";
      avatar.textContent = meta.badge;

      const info = document.createElement("div");
      info.className = "excl-meta";
      const nameEl = document.createElement("span");
      nameEl.className = "excl-name";
      nameEl.textContent = meta.label;
      nameEl.title = `${meta.label} (${app})`;
      const procEl = document.createElement("span");
      procEl.className = "excl-proc";
      procEl.textContent = app;
      info.append(nameEl, procEl);

      const del = document.createElement("button");
      del.type = "button";
      del.className = "excl-del";
      del.title = `移出 ${meta.label}`;
      del.setAttribute("aria-label", `移出 ${meta.label}`);
      del.innerHTML =
        '<svg viewBox="0 0 24 24"><path d="M3 6h18M9 6V4h6v2M6 6l1 14h10l1-14M10 11v6M14 11v6"/></svg>';
      del.addEventListener("click", async () => {
        const updated = await invoke<string[]>("remove_excluded_app", { appName: app });
        renderExcludedApps(updated);
        if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
      });

      card.append(avatar, info, del);
      excludedAppsList.appendChild(card);
    }
  }

  async function refreshRunningAppsPicker() {
    runningAppsPicker.replaceChildren();
    const loading = document.createElement("span");
    loading.className = "running-empty";
    loading.textContent = "正在扫描已打开的应用…";
    runningAppsPicker.appendChild(loading);

    try {
      const running = await invoke<RunningAppEntry[]>("list_running_apps");
      const blocked = new Set(currentExcludedApps.map((a) => a.toLowerCase()));
      const available = running.filter((r) => !blocked.has(r.process_name.toLowerCase()));
      runningAppsPicker.replaceChildren();
      if (!available.length) {
        const empty = document.createElement("span");
        empty.className = "running-empty";
        empty.textContent = "当前没有可添加的其他运行中应用";
        runningAppsPicker.appendChild(empty);
        return;
      }
      for (const item of available) {
        const meta = friendlyAppMeta(item.process_name);
        const label = FRIENDLY_APP_NAMES[item.process_name.toLowerCase()]
          ? meta.label
          : item.display_name || meta.label;
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "running-pick-btn";
        btn.textContent = `+ ${label}`;
        const sub = document.createElement("span");
        sub.textContent = item.process_name;
        btn.appendChild(sub);
        btn.addEventListener("click", async () => {
          const updated = await invoke<string[]>("add_excluded_app", {
            appName: item.process_name,
          });
          renderExcludedApps(updated);
          void refreshRunningAppsPicker();
        });
        runningAppsPicker.appendChild(btn);
      }
    } catch {
      runningAppsPicker.replaceChildren();
      const err = document.createElement("span");
      err.className = "running-empty";
      err.textContent = "读取运行中的应用失败，可直接手动输入进程名";
      runningAppsPicker.appendChild(err);
    }
  }

  async function submitAddExcludedApp() {
    const val = excludedAppInput.value.trim();
    if (!val) return;
    const updated = await invoke<string[]>("add_excluded_app", { appName: val });
    excludedAppInput.value = "";
    renderExcludedApps(updated);
    if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
  }

  function collapseRunningAppsPicker() {
    runningAppsPicker.hidden = true;
    pickRunningAppBtn.textContent = "从运行中选择";
  }

  excludedAppsToggle.addEventListener("click", () => {
    const opening = excludedAppsPanel.hidden;
    excludedAppsPanel.hidden = !opening;
    excludedAppsToggle.setAttribute("aria-expanded", String(opening));
    if (!opening) collapseRunningAppsPicker();
  });

  addExcludedAppBtn.addEventListener("click", () => void submitAddExcludedApp());
  pickRunningAppBtn.addEventListener("click", () => {
    const opening = runningAppsPicker.hidden;
    runningAppsPicker.hidden = !opening;
    pickRunningAppBtn.textContent = opening ? "收起列表" : "从运行中选择";
    if (opening) void refreshRunningAppsPicker();
  });
  excludedAppInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      void submitAddExcludedApp();
    }
  });
  resetExcludedAppsBtn.addEventListener("click", async () => {
    if (!consumeInlineConfirm(resetExcludedAppsBtn, "确认恢复？", "恢复默认")) {
      return;
    }
    const updated = await invoke<string[]>("reset_excluded_apps");
    renderExcludedApps(updated);
    if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
    flashButtonLabel(resetExcludedAppsBtn, "已恢复", "恢复默认", 1200);
  });

  void listen<string[]>("excluded-apps-changed", (ev) => {
    renderExcludedApps(ev.payload);
    if (!runningAppsPicker.hidden) void refreshRunningAppsPicker();
  });

  return {
    hydrateExcludedApps(apps: string[]) {
      lastExcludedAppsKey = "";
      renderExcludedApps(apps);
    },
    collapseRunningAppsPicker,
  };
}
