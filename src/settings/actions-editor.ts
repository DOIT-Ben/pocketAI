import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ActionDef } from "./types";
import { consumeInlineConfirm } from "./ui-helpers";

const ACTION_PRESETS = [
  {
    name: "逐行代码解释",
    instruction: "请逐行解释以下代码的功能、关键逻辑与潜在边界问题，语言简明清晰。",
  },
  {
    name: "语法修正",
    instruction: "请修正以下文本的语法、拼写与标点错误，保持原意不变，直接输出修正后的文本。",
  },
  {
    name: "总结优缺点",
    instruction: "请客观提炼以下内容的优点、不足与适用场景，用分点简明列出。",
  },
] as const;

export function initActionsEditor() {
  const actionPresetsBar = document.getElementById("action-presets")!;
  const actionsCard = document.getElementById("actions-card")!;
  const actionsMsg = document.getElementById("actions-msg")!;

  let actions: ActionDef[] = [];
  let defaultActionId = "translate";
  let expandedId: string | null = null; // "__new__" for adding a custom action
  let suppressSummaryClickUntil = 0;
  let lastActionsRenderKey = "";

  function renderActionPresets() {
    actionPresetsBar.replaceChildren();
    const existing = new Set(actions.map((a) => a.name.trim().toLowerCase()));
    for (const preset of ACTION_PRESETS) {
      if (existing.has(preset.name.toLowerCase())) continue;
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "preset-chip";
      chip.textContent = `+ ${preset.name}`;
      chip.addEventListener("click", async () => {
        actionsMsg.textContent = "";
        try {
          actions = await invoke<ActionDef[]>("upsert_custom_action", {
            id: null,
            name: preset.name,
            instruction: preset.instruction,
          });
          renderActions();
        } catch (err) {
          actionsMsg.textContent = String(err);
        }
      });
      actionPresetsBar.appendChild(chip);
    }
  }

  function startActionReorder(ev: PointerEvent, dragId: string, rowEl: HTMLElement) {
    if (ev.button !== 0) return;
    if (expandedId !== null) {
      actionsMsg.textContent = "请先保存或收起当前编辑项，再拖动调整顺序";
      return;
    }
    ev.preventDefault();
    ev.stopPropagation();
    const gripEl = ev.currentTarget as HTMLElement | null;
    const pid = ev.pointerId;
    try {
      gripEl?.setPointerCapture(pid);
    } catch {
      // Ignore if pointer capture is unsupported.
    }
    rowEl.classList.add("dragging");

    let dropIndex = actions.findIndex((a) => a.id === dragId);
    const rows = () =>
      Array.from(actionsCard.querySelectorAll<HTMLElement>(".action-item[data-id]"));

    const clearIndicators = () => {
      for (const r of rows()) {
        r.classList.remove("drop-before", "drop-after");
      }
    };

    let finished = false;
    const cleanup = () => {
      if (finished) return false;
      finished = true;
      suppressSummaryClickUntil = Date.now() + 260;
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("blur", onCancel);
      try {
        if (gripEl?.hasPointerCapture(pid)) gripEl.releasePointerCapture(pid);
      } catch {
        // Ignore capture release errors.
      }
      rowEl.classList.remove("dragging");
      clearIndicators();
      return true;
    };

    const onMove = (me: PointerEvent) => {
      if (me.pointerId !== pid) return;
      clearIndicators();
      const list = rows();
      let targetIdx = list.length - 1;
      let after = true;
      for (let i = 0; i < list.length; i++) {
        const rect = list[i].getBoundingClientRect();
        const mid = rect.top + rect.height / 2;
        if (me.clientY < mid) {
          targetIdx = i;
          after = false;
          break;
        }
      }
      const targetRow = list[targetIdx];
      if (targetRow) {
        targetRow.classList.add(after ? "drop-after" : "drop-before");
      }
      dropIndex = after ? targetIdx + 1 : targetIdx;
    };

    const onCancel = () => {
      cleanup();
    };

    const onUp = async (ue: PointerEvent) => {
      if (ue.pointerId !== pid) return;
      if (!cleanup()) return;

      const fromIndex = actions.findIndex((a) => a.id === dragId);
      if (fromIndex < 0) return;
      let toIndex = dropIndex;
      if (toIndex > fromIndex) toIndex -= 1;
      toIndex = Math.max(0, Math.min(actions.length - 1, toIndex));
      if (toIndex === fromIndex) return;

      const previous = [...actions];
      const reordered = [...actions];
      const [movedItem] = reordered.splice(fromIndex, 1);
      reordered.splice(toIndex, 0, movedItem);
      actions = reordered;
      renderActions();
      try {
        actions = await invoke<ActionDef[]>("reorder_actions", {
          ids: reordered.map((a) => a.id),
        });
        actionsMsg.textContent = "";
        renderActions();
      } catch (err) {
        actions = previous;
        actionsMsg.textContent = String(err);
        renderActions();
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("blur", onCancel);
  }

  function renderActions(force = false) {
    const key =
      expandedId === null ? `${defaultActionId}\u0000${JSON.stringify(actions)}` : "";
    if (!force && key && key === lastActionsRenderKey && actionsCard.childElementCount > 0) {
      return;
    }
    lastActionsRenderKey = key;
    renderActionPresets();
    actionsCard.replaceChildren();

    let quickbarRank = 0;
    for (const item of actions) {
      const isQuickbarItem = item.id !== "question";
      const slotRank = isQuickbarItem ? ++quickbarRank : -1;

      const wrap = document.createElement("div");
      wrap.className = "action-item";
      wrap.dataset.id = item.id;

      const summary = document.createElement("div");
      summary.className = "action-summary";

      const left = document.createElement("div");
      left.className = "action-left";

      const grip = document.createElement("span");
      grip.className = "action-grip";
      grip.title = "拖动调整顺序";
      grip.setAttribute("aria-hidden", "true");
      grip.innerHTML =
        '<svg viewBox="0 0 12 18"><circle cx="4" cy="4" r="1.15"/><circle cx="8" cy="4" r="1.15"/><circle cx="4" cy="9" r="1.15"/><circle cx="8" cy="9" r="1.15"/><circle cx="4" cy="14" r="1.15"/><circle cx="8" cy="14" r="1.15"/></svg>';
      grip.addEventListener("click", (ev) => ev.stopPropagation());
      grip.addEventListener("pointerdown", (ev) => startActionReorder(ev, item.id, wrap));

      const title = document.createElement("div");
      title.className = "action-title";
      const b = document.createElement("b");
      b.textContent = item.name;
      title.appendChild(b);
      if (isQuickbarItem) {
        const slotTag = document.createElement("span");
        slotTag.className = slotRank <= 4 ? "tag slot-bar" : "tag";
        slotTag.textContent = slotRank <= 4 ? "工具栏" : "⋯ 菜单";
        title.appendChild(slotTag);
      }
      if (item.id === defaultActionId) {
        const defTag = document.createElement("span");
        defTag.className = "tag default";
        defTag.textContent = "默认";
        title.appendChild(defTag);
      }
      if (item.builtin) {
        const tag = document.createElement("span");
        tag.className = "tag";
        tag.textContent = item.overridden ? "内置 · 已修改" : "内置";
        title.appendChild(tag);
      }
      left.append(grip, title);

      const rowOps = document.createElement("div");
      rowOps.className = "action-ops";
      if (item.id !== defaultActionId) {
        const setDefBtn = document.createElement("button");
        setDefBtn.className = "text-btn muted";
        setDefBtn.textContent = "设为默认";
        setDefBtn.addEventListener("click", async (ev) => {
          ev.stopPropagation();
          defaultActionId = await invoke<string>("set_default_action", { id: item.id });
          renderActions();
        });
        rowOps.appendChild(setDefBtn);
      }

      const editBtn = document.createElement("button");
      editBtn.className = "text-btn muted";
      editBtn.textContent = expandedId === item.id ? "收起" : "编辑";
      const toggle = () => {
        if (Date.now() < suppressSummaryClickUntil) return;
        actionsMsg.textContent = "";
        expandedId = expandedId === item.id ? null : item.id;
        renderActions();
      };
      summary.addEventListener("click", toggle);
      rowOps.appendChild(editBtn);
      summary.append(left, rowOps);
      wrap.appendChild(summary);

      if (expandedId === item.id) {
        const editor = document.createElement("div");
        editor.className = "action-editor";

        const nameInput = document.createElement("input");
        nameInput.className = "field";
        nameInput.value = item.name;
        nameInput.maxLength = 16;
        nameInput.disabled = item.builtin;
        nameInput.placeholder = "动作名称";

        const bodyInput = document.createElement("textarea");
        bodyInput.className = "field";
        bodyInput.value = item.instruction;
        bodyInput.maxLength = 2000;
        bodyInput.placeholder = "提示词";

        const ops = document.createElement("div");
        ops.className = "editor-ops";

        if (item.builtin && item.overridden) {
          const resetBtn = document.createElement("button");
          resetBtn.className = "text-btn muted";
          resetBtn.textContent = "恢复默认";
          resetBtn.addEventListener("click", async () => {
            if (!consumeInlineConfirm(resetBtn, "确认恢复？", "恢复默认")) return;
            try {
              actions = await invoke<ActionDef[]>("reset_builtin_action", { id: item.id });
              actionsMsg.textContent = "";
              renderActions();
            } catch (err) {
              actionsMsg.textContent = String(err);
            }
          });
          ops.appendChild(resetBtn);
        }

        if (!item.builtin) {
          const delBtn = document.createElement("button");
          delBtn.className = "text-btn danger";
          delBtn.textContent = "删除";
          delBtn.addEventListener("click", async () => {
            if (!consumeInlineConfirm(delBtn, "确认删除？", "删除")) return;
            try {
              actions = await invoke<ActionDef[]>("delete_custom_action", { id: item.id });
              expandedId = null;
              if (!actions.some((a) => a.id === defaultActionId)) {
                defaultActionId = "translate";
              }
              actionsMsg.textContent = "";
              renderActions();
            } catch (err) {
              actionsMsg.textContent = String(err);
            }
          });
          ops.appendChild(delBtn);
        }

        const saveBtn = document.createElement("button");
        saveBtn.className = "btn-primary";
        saveBtn.textContent = "保存";
        saveBtn.addEventListener("click", async () => {
          try {
            if (item.builtin) {
              actions = await invoke<ActionDef[]>("save_builtin_action", {
                id: item.id,
                instruction: bodyInput.value,
              });
            } else {
              actions = await invoke<ActionDef[]>("upsert_custom_action", {
                id: item.id,
                name: nameInput.value,
                instruction: bodyInput.value,
              });
            }
            expandedId = null;
            actionsMsg.textContent = "";
            renderActions();
          } catch (err) {
            actionsMsg.textContent = String(err);
          }
        });
        ops.appendChild(saveBtn);

        editor.append(nameInput, bodyInput, ops);
        wrap.appendChild(editor);
      }

      actionsCard.appendChild(wrap);
    }

    if (expandedId === "__new__") {
      const wrap = document.createElement("div");
      wrap.className = "action-item";
      const editor = document.createElement("div");
      editor.className = "action-editor";
      editor.style.paddingTop = "12px";

      const nameInput = document.createElement("input");
      nameInput.className = "field";
      nameInput.maxLength = 16;
      nameInput.placeholder = "动作名称";

      const bodyInput = document.createElement("textarea");
      bodyInput.className = "field";
      bodyInput.maxLength = 2000;
      bodyInput.placeholder = "提示词";

      const ops = document.createElement("div");
      ops.className = "editor-ops";

      const cancelBtn = document.createElement("button");
      cancelBtn.className = "text-btn muted";
      cancelBtn.textContent = "取消";
      cancelBtn.addEventListener("click", () => {
        expandedId = null;
        actionsMsg.textContent = "";
        renderActions();
      });

      const saveBtn = document.createElement("button");
      saveBtn.className = "btn-primary";
      saveBtn.textContent = "添加";
      saveBtn.addEventListener("click", async () => {
        try {
          actions = await invoke<ActionDef[]>("upsert_custom_action", {
            id: null,
            name: nameInput.value,
            instruction: bodyInput.value,
          });
          expandedId = null;
          actionsMsg.textContent = "";
          renderActions();
        } catch (err) {
          actionsMsg.textContent = String(err);
        }
      });

      ops.append(cancelBtn, saveBtn);
      editor.append(nameInput, bodyInput, ops);
      wrap.appendChild(editor);
      actionsCard.appendChild(wrap);
      queueMicrotask(() => nameInput.focus());
    }
  }

  document.getElementById("add-action")!.addEventListener("click", () => {
    actionsMsg.textContent = "";
    expandedId = expandedId === "__new__" ? null : "__new__";
    renderActions();
  });

  void listen<ActionDef[]>("actions-changed", (ev) => {
    if (Array.isArray(ev.payload)) {
      actions = ev.payload;
      renderActions();
    }
  });

  return {
    hydrateActions(nextActions: ActionDef[], defaultAction: string, actionsError?: string | null) {
      defaultActionId = defaultAction || "translate";
      actions = nextActions;
      expandedId = null;
      renderActions();
      actionsMsg.textContent = actionsError ?? "";
    },
  };
}
