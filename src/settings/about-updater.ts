import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  GITHUB_DISCUSSIONS_URL,
  GITHUB_ISSUES_URL,
  GITHUB_LICENSE_URL,
  GITHUB_README_URL,
  GITHUB_RELEASES_URL,
  GITHUB_REPO_URL,
  IS_MAC,
  type UpdateCheckResult,
  type UpdateDownloadProgress,
} from "./types";
import { bindCardButton, setSwitch } from "./ui-helpers";

function formatBytes(bytes: number): string {
  if (bytes <= 0) return "";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${Math.round(bytes / 1024)} KB`;
}

export function initAboutUpdater(tabAbout: HTMLButtonElement) {
  const aboutVerEl = document.getElementById("about-ver")!;
  const btnReleaseNotes = document.getElementById("btn-release-notes") as HTMLButtonElement;
  const btnCheckUpdate = document.getElementById("btn-check-update") as HTMLButtonElement;
  const btnQuitApp = document.getElementById("btn-quit-app") as HTMLButtonElement;
  const updateBanner = document.getElementById("update-banner")!;
  const updateStatusEl = document.getElementById("update-status")!;
  const btnOpenRelease = document.getElementById("btn-open-release") as HTMLButtonElement;
  const btnInstallUpdate = document.getElementById("btn-install-update") as HTMLButtonElement;
  const updateProgressEl = document.getElementById("update-progress")!;
  const updateProgressBar = document.getElementById("update-progress-bar")!;
  const aboutNotesBox = document.getElementById("about-notes")!;
  const aboutNotesTitle = document.getElementById("about-notes-title")!;
  const aboutNotesBody = document.getElementById("about-notes-body")!;
  const btnCloseNotes = document.getElementById("btn-close-notes") as HTMLButtonElement;
  const autoCheckSwitch = document.getElementById("auto-check-updates") as HTMLButtonElement;
  const btnCopyDiag = document.getElementById("btn-copy-diag") as HTMLButtonElement;

  document.getElementById("open-feedback")!.addEventListener("click", () => {
    void invoke("show_feedback");
  });
  bindCardButton("card-open-feedback", () => {
    void invoke("show_feedback");
  });
  bindCardButton("card-open-github", () => {
    void invoke("open_external_url", { url: GITHUB_REPO_URL });
  });
  document.getElementById("link-releases")!.addEventListener("click", () => {
    void invoke("open_external_url", { url: GITHUB_RELEASES_URL });
  });
  document.getElementById("link-readme")!.addEventListener("click", () => {
    void invoke("open_external_url", { url: GITHUB_README_URL });
  });
  document.getElementById("link-issues")!.addEventListener("click", () => {
    void invoke("open_external_url", { url: GITHUB_ISSUES_URL });
  });
  document.getElementById("link-discussions")!.addEventListener("click", () => {
    void invoke("open_external_url", { url: GITHUB_DISCUSSIONS_URL });
  });
  document.getElementById("link-license")!.addEventListener("click", () => {
    void invoke("open_external_url", { url: GITHUB_LICENSE_URL });
  });
  document.getElementById("open-config")!.addEventListener("click", () => {
    void invoke("open_config_dir");
  });
  document.getElementById("open-config-chip")!.addEventListener("click", () => {
    void invoke("open_config_dir");
  });

  let quitConfirmTimer: number | null = null;
  let quitConfirmArmed = false;

  function disarmQuitConfirm() {
    if (quitConfirmTimer !== null) {
      window.clearTimeout(quitConfirmTimer);
      quitConfirmTimer = null;
    }
    if (!quitConfirmArmed) return;
    quitConfirmArmed = false;
    btnQuitApp.textContent = "退出 pocketAI";
    btnQuitApp.classList.remove("danger-confirm");
  }

  btnQuitApp.addEventListener("click", () => {
    if (!quitConfirmArmed) {
      quitConfirmArmed = true;
      btnQuitApp.textContent = "确认退出？";
      btnQuitApp.classList.add("danger-confirm");
      quitConfirmTimer = window.setTimeout(() => {
        disarmQuitConfirm();
      }, 4000);
      return;
    }
    disarmQuitConfirm();
    void invoke("app_quit");
  });

  let cachedUpdate: UpdateCheckResult | null = null;
  let downloadingUpdate = false;

  function renderUpdateInfo(info: UpdateCheckResult | null, explicitCheck = false) {
    cachedUpdate = info;
    if (!info) return;
    tabAbout.classList.toggle("has-update", info.has_update);

    if (info.has_update) {
      updateBanner.hidden = false;
      updateStatusEl.className = "update-status";
      const sizeTxt = info.asset_size > 0 ? ` (${formatBytes(info.asset_size)})` : "";
      updateStatusEl.textContent = `发现新版本 v${info.latest_version}${sizeTxt}`;
      btnOpenRelease.hidden = false;
      btnInstallUpdate.hidden = !(info.asset_url && info.asset_name);
      if (!downloadingUpdate) {
        btnInstallUpdate.disabled = false;
        btnInstallUpdate.textContent = "立即更新";
      }
      if (info.release_notes) {
        aboutNotesTitle.textContent = `v${info.latest_version} 更新内容${info.published_at ? ` · ${info.published_at}` : ""}`;
        aboutNotesBody.textContent = info.release_notes;
      }
    } else if (explicitCheck) {
      updateBanner.hidden = false;
      updateStatusEl.className = "update-status dim";
      updateStatusEl.textContent = `当前已是最新版本（v${info.current_version}）`;
      btnOpenRelease.hidden = true;
      btnInstallUpdate.hidden = true;
      if (info.release_notes) {
        aboutNotesTitle.textContent = `v${info.latest_version} 更新内容${info.published_at ? ` · ${info.published_at}` : ""}`;
        aboutNotesBody.textContent = info.release_notes;
      }
    }
  }

  async function runUpdateCheck(showNotesOnDone = false) {
    if (downloadingUpdate) return;
    btnCheckUpdate.disabled = true;
    btnCheckUpdate.textContent = "检查中…";
    updateBanner.hidden = false;
    updateStatusEl.className = "update-status dim";
    updateStatusEl.textContent = "正在连接 GitHub 检查最新版本…";
    btnOpenRelease.hidden = true;
    btnInstallUpdate.hidden = true;
    btnInstallUpdate.disabled = false;
    btnInstallUpdate.textContent = "立即更新";
    updateProgressEl.hidden = true;
    try {
      const res = await invoke<UpdateCheckResult>("check_for_updates");
      renderUpdateInfo(res, true);
      if (showNotesOnDone) {
        aboutNotesTitle.textContent = `v${res.latest_version} 更新内容${res.published_at ? ` · ${res.published_at}` : ""}`;
        aboutNotesBody.textContent = res.release_notes || "暂无详细更新说明，可前往 GitHub 发行页查看。";
        aboutNotesBox.hidden = false;
      }
    } catch (err) {
      updateBanner.hidden = false;
      updateStatusEl.className = "update-status err";
      updateStatusEl.textContent = String(err);
      btnOpenRelease.hidden = false;
      btnInstallUpdate.hidden = true;
    } finally {
      btnCheckUpdate.disabled = false;
      btnCheckUpdate.textContent = "检查更新";
    }
  }

  btnCheckUpdate.addEventListener("click", () => void runUpdateCheck(false));

  btnReleaseNotes.addEventListener("click", () => {
    if (!aboutNotesBox.hidden) {
      aboutNotesBox.hidden = true;
      return;
    }
    if (cachedUpdate?.release_notes) {
      aboutNotesTitle.textContent = `v${cachedUpdate.latest_version} 更新内容${cachedUpdate.published_at ? ` · ${cachedUpdate.published_at}` : ""}`;
      aboutNotesBody.textContent = cachedUpdate.release_notes;
      aboutNotesBox.hidden = false;
    } else {
      void runUpdateCheck(true);
    }
  });

  btnCloseNotes.addEventListener("click", () => {
    aboutNotesBox.hidden = true;
  });

  btnOpenRelease.addEventListener("click", () => {
    const url = cachedUpdate?.release_url || GITHUB_RELEASES_URL;
    void invoke("open_external_url", { url });
  });

  btnInstallUpdate.addEventListener("click", async () => {
    if (!cachedUpdate?.asset_url || !cachedUpdate.asset_name || downloadingUpdate) return;
    downloadingUpdate = true;
    btnInstallUpdate.disabled = true;
    btnCheckUpdate.disabled = true;
    btnInstallUpdate.textContent = "下载中…";
    updateProgressEl.hidden = false;
    updateProgressBar.style.width = "6%";
    updateStatusEl.className = "update-status";
    updateStatusEl.textContent = `正在下载 ${cachedUpdate.asset_name}…`;
    try {
      await invoke<string>("download_and_install_update", {
        assetUrl: cachedUpdate.asset_url,
        assetName: cachedUpdate.asset_name,
      });
      updateProgressBar.style.width = "100%";
      updateStatusEl.textContent = IS_MAC
        ? "安装包已打开，请将 pocketAI 拖入「应用程序」完成更新。"
        : "安装程序已启动，即将自动退出并完成覆盖更新…";
      btnInstallUpdate.textContent = "已启动安装";
    } catch (err) {
      updateStatusEl.className = "update-status err";
      updateStatusEl.textContent = String(err);
      btnInstallUpdate.disabled = false;
      btnInstallUpdate.textContent = "立即更新";
    } finally {
      downloadingUpdate = false;
      btnCheckUpdate.disabled = false;
    }
  });

  autoCheckSwitch.addEventListener("click", async () => {
    const next = autoCheckSwitch.getAttribute("aria-checked") !== "true";
    setSwitch(autoCheckSwitch, next);
    await invoke("set_auto_check_updates", { enabled: next });
  });

  btnCopyDiag.addEventListener("click", async () => {
    const txt = await invoke<string>("get_diagnostics_text");
    try {
      await navigator.clipboard.writeText(txt);
    } catch {
      await invoke("quickbar_copy_text", { text: txt });
    }
    const old = btnCopyDiag.textContent;
    btnCopyDiag.textContent = "已复制";
    setTimeout(() => {
      btnCopyDiag.textContent = old || "复制诊断信息";
    }, 1500);
  });

  void listen<UpdateCheckResult>("update-available", (ev) => {
    renderUpdateInfo(ev.payload, false);
  });

  void listen<UpdateDownloadProgress>("update-download-progress", (ev) => {
    const p = ev.payload;
    updateProgressEl.hidden = false;
    const pct = p.total > 0 ? p.percent : 35;
    updateProgressBar.style.width = `${Math.max(4, pct)}%`;
    updateStatusEl.textContent =
      p.total > 0
        ? `正在下载更新… ${p.percent}% (${formatBytes(p.downloaded)} / ${formatBytes(p.total)})`
        : `正在下载更新… ${formatBytes(p.downloaded)}`;
  });

  return {
    renderUpdateInfo,
    setAboutVersion(version: string) {
      aboutVerEl.textContent = `v${version} · 稳定版`;
    },
    setAutoCheckEnabled(enabled: boolean) {
      setSwitch(autoCheckSwitch, enabled);
    },
    disarmQuitConfirm,
    handleOutsideQuitConfirmClick(target: Node | null) {
      if (quitConfirmArmed && !(target && btnQuitApp.contains(target))) {
        disarmQuitConfirm();
      }
    },
  };
}
