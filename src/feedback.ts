import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initMacWindowDrag } from "./drag";
import { segmented } from "./seg";
import { initWinFrame, replayReveal } from "./winframe";

initMacWindowDrag();
initWinFrame({ resizable: true, useDomFocus: true, reveal: true });

type FeedbackMeta = {
  theme: string;
  version: string;
  contact: string;
  issues_url: string;
};

type SubmitFeedbackResult = {
  id: string;
  saved_images: number;
};

type AttachedImage = {
  id: string;
  name: string;
  mime: string;
  dataUrl: string; // single copy: reused for preview and base64 extraction on submit
  bytes: number;
};

const MAX_IMAGES = 3;
const MAX_TAGS = 6;
const MAX_RAW_FILE_BYTES = 25 * 1024 * 1024;
const TARGET_MAX_BYTES = 580 * 1024;
const HARD_MAX_BYTES = 690 * 1024;

const PLACEHOLDERS: Record<string, string> = {
  问题: "描述遇到的问题…",
  建议: "说说你的想法…",
  体验优化: "哪里用起来不够顺手？",
  其他: "写下想说的话…",
};

const CATEGORY_TAGS: Record<string, string[]> = {
  问题: [
    "快捷键冲突",
    "取词/填入失败",
    "网页缩放",
    "窗口定位/置顶",
    "网站登录异常",
    "性能/内存占用",
  ],
  建议: [
    "新增 AI 网站",
    "更多自定义动作",
    "窗口布局/预设",
    "托盘与快捷键",
    "配置导出/备份",
  ],
  体验优化: [
    "界面视觉细节",
    "启动/切换流畅度",
    "深色模式适配",
    "设置项更清晰",
    "提示文案优化",
  ],
  其他: ["使用咨询", "表扬鼓励", "合作/交流", "其他想法"],
};

function applyThemeAttr(mode: string) {
  if (mode === "light" || mode === "dark") {
    document.documentElement.dataset.theme = mode;
  } else {
    delete document.documentElement.dataset.theme;
  }
}

const formView = document.getElementById("form-view")!;
const thanksView = document.getElementById("thanks-view")!;
const tagListEl = document.getElementById("tag-list")!;
const tagCountEl = document.getElementById("tag-count")!;
const textEl = document.getElementById("fb-text") as HTMLTextAreaElement;
const contactEl = document.getElementById("fb-contact") as HTMLInputElement;
const counterEl = document.getElementById("counter")!;
const imgCountEl = document.getElementById("img-count")!;
const fileInput = document.getElementById("fb-files") as HTMLInputElement;
const dropzone = document.getElementById("dropzone") as HTMLButtonElement;
const thumbStrip = document.getElementById("thumb-strip")!;
const sendBtn = document.getElementById("send") as HTMLButtonElement;
const statusBox = document.getElementById("status-box")!;
const statusText = document.getElementById("status-text")!;
const receiptIdEl = document.getElementById("receipt-id")!;
const thanksSubEl = document.getElementById("thanks-sub")!;
const copyReceiptBtn = document.getElementById("copy-receipt") as HTMLButtonElement;
const doneCloseBtn = document.getElementById("done-close") as HTMLButtonElement;

let currentCategory = "问题";
let selectedTags: string[] = [];
let images: AttachedImage[] = [];
let sending = false;
// The in-flight file stays here until decoded. Reserve before the first await
// so drop, paste and file-picker events share one limit and one decoder.
const pendingFiles: File[] = [];
let lastReceiptId = "";
let copyTimer: number | null = null;

function showStatus(msg: string, isErr = false) {
  statusBox.hidden = false;
  statusText.textContent = msg;
  statusText.classList.toggle("err", isErr);
}

function clearStatus() {
  statusBox.hidden = true;
  statusText.textContent = "";
  statusText.classList.remove("err");
}

function formatKB(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function syncSendState() {
  counterEl.textContent = `${textEl.value.length} / 1000`;
  tagCountEl.textContent = "";
  imgCountEl.textContent = `${images.length} / ${MAX_IMAGES}`;
  const hasContent = textEl.value.trim().length > 0 || selectedTags.length > 0;
  sendBtn.disabled = sending || pendingFiles.length > 0 || !hasContent;
  sendBtn.textContent = sending ? "发送中…" : "发送";
}

function renderTags() {
  const candidates = CATEGORY_TAGS[currentCategory] ?? [];
  tagListEl.innerHTML = "";
  for (const tag of candidates) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "tag-chip";
    btn.textContent = tag;
    btn.setAttribute("aria-pressed", String(selectedTags.includes(tag)));
    btn.addEventListener("click", () => {
      if (sending) return;
      clearStatus();
      if (selectedTags.includes(tag)) {
        selectedTags = selectedTags.filter((t) => t !== tag);
      } else if (selectedTags.length < MAX_TAGS) {
        selectedTags = [...selectedTags, tag];
      }
      btn.setAttribute("aria-pressed", String(selectedTags.includes(tag)));
      syncSendState();
    });
    tagListEl.appendChild(btn);
  }
  syncSendState();
}

function renderImages() {
  if (images.length === 0) {
    dropzone.hidden = false;
    thumbStrip.hidden = true;
    thumbStrip.innerHTML = "";
    syncSendState();
    return;
  }
  dropzone.hidden = true;
  thumbStrip.hidden = false;
  thumbStrip.innerHTML = "";

  for (const img of images) {
    const item = document.createElement("div");
    item.className = "thumb-item";
    const imageEl = document.createElement("img");
    imageEl.src = img.dataUrl;
    imageEl.alt = img.name;
    const sizeBadge = document.createElement("span");
    sizeBadge.className = "thumb-size";
    sizeBadge.textContent = formatKB(img.bytes);
    const delBtn = document.createElement("button");
    delBtn.type = "button";
    delBtn.className = "thumb-del";
    delBtn.title = "移除图片";
    delBtn.textContent = "×";
    delBtn.addEventListener("click", () => {
      if (sending) return;
      images = images.filter((x) => x.id !== img.id);
      clearStatus();
      renderImages();
    });
    item.append(imageEl, sizeBadge, delBtn);
    thumbStrip.appendChild(item);
  }

  if (images.length < MAX_IMAGES) {
    const addBtn = document.createElement("button");
    addBtn.type = "button";
    addBtn.className = "thumb-add";
    addBtn.title = "添加截图";
    addBtn.innerHTML = `<span class="plus">+</span><span>添加</span>`;
    addBtn.addEventListener("click", () => {
      if (!sending) fileInput.click();
    });
    wireDragTarget(addBtn);
    thumbStrip.appendChild(addBtn);
  }
  syncSendState();
}

function previewUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reader.onabort = () => reject(new Error("生成截图预览失败"));
    reader.readAsDataURL(blob);
  });
}

function loadImageElement(file: Blob): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      resolve(img);
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error("无法读取该图片"));
    };
    img.src = url;
  });
}

async function compressImage(file: File): Promise<AttachedImage> {
  const img = await loadImageElement(file);
  const maxDims = [1600, 1280, 960];
  const formats: Array<{ mime: "image/webp" | "image/jpeg"; qualities: number[] }> = [
    { mime: "image/webp", qualities: [0.85, 0.72, 0.6] },
    { mime: "image/jpeg", qualities: [0.84, 0.7, 0.58] },
  ];

  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("浏览器画布不可用");

  for (const maxSide of maxDims) {
    const scale = Math.min(1, maxSide / Math.max(img.naturalWidth || 1, img.naturalHeight || 1));
    const w = Math.max(1, Math.round((img.naturalWidth || 1) * scale));
    const h = Math.max(1, Math.round((img.naturalHeight || 1) * scale));
    canvas.width = w;
    canvas.height = h;
    ctx.clearRect(0, 0, w, h);
    ctx.drawImage(img, 0, 0, w, h);

    for (const fmt of formats) {
      for (const q of fmt.qualities) {
        const blob = await new Promise<Blob | null>((resolve) =>
          canvas.toBlob(resolve, fmt.mime, q),
        );
        if (!blob || !blob.size) continue;
        if (blob.type !== fmt.mime) break;
        if (blob.size <= TARGET_MAX_BYTES || (maxSide === 960 && blob.size <= HARD_MAX_BYTES)) {
          // Only the accepted encoding needs a base64 string for Tauri IPC.
          const dataUrl = await previewUrl(blob);
          const baseName = (file.name || "screenshot").replace(/\.[^.]+$/, "");
          const ext = blob.type === "image/webp" ? "webp" : "jpg";
          return {
            id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
            name: `${baseName}.${ext}`,
            mime: blob.type,
            dataUrl,
            bytes: blob.size,
          };
        }
      }
    }
  }
  throw new Error("图片压缩后仍超过限制，请裁剪后重试");
}

async function addFiles(files: FileList | File[]) {
  if (sending) return;
  const list = Array.from(files);
  if (!list.length) return;
  clearStatus();

  const draining = pendingFiles.length > 0;
  let skippedCount = 0;
  for (const file of list) {
    if (!file.type.startsWith("image/")) {
      showStatus("仅支持 PNG、JPEG、WebP 图片文件。", true);
      continue;
    }
    if (file.size > MAX_RAW_FILE_BYTES) {
      showStatus("单张原图不能超过 25 MB。", true);
      continue;
    }
    if (images.length + pendingFiles.length >= MAX_IMAGES) {
      skippedCount += 1;
      continue;
    }
    pendingFiles.push(file);
  }
  if (skippedCount > 0) {
    showStatus(`最多上传 ${MAX_IMAGES} 张截图，已忽略超出部分。`, true);
  }
  if (draining) return;
  syncSendState();
  while (pendingFiles.length) {
    try {
      const compressed = await compressImage(pendingFiles[0]);
      images = [...images, compressed];
      renderImages();
    } catch (err) {
      showStatus(String(err instanceof Error ? err.message : err), true);
    } finally {
      pendingFiles.shift();
      syncSendState();
    }
  }
}

function wireDragTarget(el: HTMLElement) {
  el.addEventListener("dragover", (e) => {
    e.preventDefault();
    if (!sending) el.classList.add("drag");
  });
  el.addEventListener("dragleave", () => el.classList.remove("drag"));
  el.addEventListener("drop", (e) => {
    e.preventDefault();
    el.classList.remove("drag");
    if (e.dataTransfer?.files?.length) {
      void addFiles(e.dataTransfer.files);
    }
  });
}

wireDragTarget(dropzone);

dropzone.addEventListener("click", () => {
  if (!sending) fileInput.click();
});

fileInput.addEventListener("change", () => {
  if (fileInput.files?.length) {
    void addFiles(fileInput.files);
    fileInput.value = "";
  }
});

window.addEventListener("paste", (e) => {
  if (sending || !thanksView.hidden) return;
  const items = e.clipboardData?.items;
  if (!items) return;
  const imgFiles: File[] = [];
  for (const item of Array.from(items)) {
    if (item.kind === "file" && item.type.startsWith("image/")) {
      const f = item.getAsFile();
      if (f) imgFiles.push(f);
    }
  }
  if (imgFiles.length > 0) {
    e.preventDefault();
    void addFiles(imgFiles);
  }
});

const catSeg = segmented(document.getElementById("category")!, (id) => {
  if (sending) return;
  if (currentCategory !== id) {
    currentCategory = id;
    selectedTags = [];
    textEl.placeholder = PLACEHOLDERS[id] ?? PLACEHOLDERS["问题"];
    renderTags();
  }
});
catSeg.set("问题");
renderTags();

textEl.addEventListener("input", () => {
  if (!sending) clearStatus();
  syncSendState();
});

async function submit() {
  const hasContent = textEl.value.trim().length > 0 || selectedTags.length > 0;
  if (sending || pendingFiles.length > 0 || !hasContent) return;
  sending = true;
  textEl.readOnly = true;
  contactEl.readOnly = true;
  showStatus(images.length > 0 ? "正在上传…" : "发送中…", false);
  syncSendState();

  try {
    const receipt = await invoke<SubmitFeedbackResult>("submit_feedback", {
      category: currentCategory,
      tags: selectedTags,
      text: textEl.value,
      contact: contactEl.value,
      images: images.map((img) => ({
        name: img.name,
        mime: img.mime,
        data: img.dataUrl.slice(img.dataUrl.indexOf(",") + 1),
      })),
    });
    lastReceiptId = receipt.id || "已收件";
    receiptIdEl.textContent = lastReceiptId;
    if (receipt.saved_images > 0) {
      thanksSubEl.textContent = `已保存 ${receipt.saved_images} 张截图`;
      thanksSubEl.hidden = false;
    } else {
      thanksSubEl.hidden = true;
    }
    formView.hidden = true;
    thanksView.hidden = false;
  } catch (err) {
    sending = false;
    textEl.readOnly = false;
    contactEl.readOnly = false;
    showStatus(`发送失败：${String(err).replace(/[。.]$/, "")}。`, true);
    syncSendState();
  }
}

sendBtn.addEventListener("click", () => void submit());
document.getElementById("close")!.addEventListener("click", () => {
  void invoke("win_close");
});
doneCloseBtn.addEventListener("click", () => {
  void invoke("win_close");
});
copyReceiptBtn.addEventListener("click", async () => {
  if (!lastReceiptId) return;
  if (copyTimer !== null) {
    window.clearTimeout(copyTimer);
    copyTimer = null;
  }
  try {
    await navigator.clipboard.writeText(lastReceiptId);
    copyReceiptBtn.textContent = "已复制";
    copyTimer = window.setTimeout(() => {
      copyReceiptBtn.textContent = "复制";
      copyTimer = null;
    }, 1400);
  } catch {
    copyReceiptBtn.textContent = "复制失败";
  }
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.preventDefault();
    void invoke("win_close");
  } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && thanksView.hidden) {
    e.preventDefault();
    void submit();
  }
});

void listen<string>("theme-changed", (ev) => applyThemeAttr(ev.payload));
void listen("feedback-reopen", () => {
  if (!thanksView.hidden) {
    thanksView.hidden = true;
    formView.hidden = false;
    textEl.value = "";
    selectedTags = [];
    images = [];
    lastReceiptId = "";
    clearStatus();
    renderTags();
    renderImages();
  }
  textEl.focus();
});

(async () => {
  const boot = (
    window as unknown as { __POCKETAI_BOOT__?: Partial<FeedbackMeta> }
  ).__POCKETAI_BOOT__;

  if (boot?.version) {
    if (boot.theme) applyThemeAttr(boot.theme);
    if (boot.contact) contactEl.value = boot.contact;
    syncSendState();
  } else {
    try {
      const meta = await invoke<FeedbackMeta>("get_feedback_meta");
      applyThemeAttr(meta.theme);
      if (meta.contact) contactEl.value = meta.contact;
      syncSendState();
    } catch {
      // Still reveal even if metadata fetch fails.
    }
  }
  replayReveal();
  await new Promise<void>((r) => setTimeout(r, 12));
  try {
    await invoke("feedback_ready");
  } catch {
    // Host fallback reveals window on its own.
  }
  textEl.focus();
})();
