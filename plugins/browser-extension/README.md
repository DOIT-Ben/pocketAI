# pocketAI Bridge 浏览器扩展（Chrome / Edge MV3）

零构建、开箱即用，在任意网页以及 DSH Web (`127.0.0.1:3080`)、ChatGPT、DeepSeek、Claude、Gemini、Kimi、豆包等网页端智能体中直接桥接本机 `pocketAI` 网页算力（零 API Key）。

## 1 分钟安装

1. 打开 `chrome://extensions`（Chrome）或 `edge://extensions`（Edge）。
2. 开启右上角「开发者模式」。
3. 点击「加载已解压的扩展程序」，选择本目录 `plugins\browser-extension`。
4. 打开 `pocketAI` → 设置 →「本地桥接」→ 点击「复制配置」。
5. 点击浏览器右上角 `pocketAI Bridge` 图标，粘贴进「快速粘贴配置」并点「导入」，看到绿点「已连接」即可。

## 核心功能

- **划词随手问 / 随手翻译（零污染主上下文）**：在任意网页或智能体对话中划选文字，弹出极简悬浮条，支持一键切换「上下文」开关与目标模型，默认送入 `pocketAI` **独立对话槽**，不污染当前对话历史。
- **回合结束预测下一条指令**：在 DSH / ChatGPT / DeepSeek / Claude / Kimi / 豆包等网页对话中，AI 回复结束后自动弹出 3 条候选追问；点击填入输入框，`Shift+点击` 直接送入 `pocketAI` 独立槽；支持「↗ 网页深测」或启用本地 Ollama / 网页算力预测。
- **可选按键级灰字补全**：若在 `pocketAI` 设置中配置了本机 Ollama 小模型（如 `qwen2.5:1.5b`），打字停顿 `360ms` 自动显示续写建议，按 `Tab` 采纳、`Esc` 取消。
