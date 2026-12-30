<div align="center">

# pocketAI

**极轻、克制的跨平台（Windows / macOS）桌面常驻 AI 侧窗 · 本地零 API 网页算力桥接器**

直连 DeepSeek / 豆包 / 千问 / Kimi 官方网页 · 不引入 API Key · 不覆盖草稿 · 永不自动发送

`Windows 10 / 11` · `macOS 11+ (Apple Silicon / Intel)` · `~3.95 MB 便携单文件` · `~5 MB 宿主内存` · `Tauri 2 + Rust + 原生 TS/CSS`

[界面一览](#界面一览) · [1 分钟安装](#1-分钟快速开始) · [本地桥接与插件生态](#本地零-api-桥接器与插件生态) · [快捷键](#快捷键与交互速查) · [常见问题](#常见问题) · [源码构建](#从源码构建与测试)

</div>

---

## 为什么做 pocketAI？

- **快且轻**：告别动辄几百 MB 的 Electron 壳子。宿主进程由纯 Rust + 原生 TS/CSS 构建，单文件仅 `3.91 MB`，常驻工作集约 `5 MB`，后台标签 `15s` / 隐藏 `30s` 自动低内存挂起省电。
- **零 API 成本**：直接复用你已登录的 DeepSeek、豆包、千问、Kimi 官方网页端算力，四端独立 WebView2 实例保活，切换标签不刷新、不丢草稿。
- **不污染主上下文**：内置极薄的 **Local Web-LLM Bridge（本地桥接器）** 与**独立对话槽（Sidecar）**。无论在 DeepSeek Harness（DSH）、ChatGPT、Claude 还是文档网页里，划选文字即可「随手问 / 随手翻译」（可选附带或剥离上下文），零污染主会话。
- **真正克制的体验**：纯白/纯暗发丝线界面、中文输入法穿透级 `Ctrl+Space` 唤起/收起、Windows 11 MSIX 前台抢焦兼容、收起联动隐藏伴生窗、草稿保护且永不自动发送。

---

## 界面一览

### 主窗口（浅色 / 深色）

<table align="center">
  <tr>
    <td align="center"><img src="docs/images/main-light.png" alt="pocketAI 主窗口浅色模式" width="320" /><br /><sub>主窗口 · 浅色模式</sub></td>
    <td align="center"><img src="docs/images/main-dark.png" alt="pocketAI 主窗口深色模式" width="320" /><br /><sub>主窗口 · 深色模式</sub></td>
  </tr>
</table>

### AI 动作栏与独立对话槽桥接（随手问 · 不污染主上下文）

<table align="center">
  <tr>
    <td align="center"><img src="docs/images/main-actionbar.png" alt="pocketAI AI 动作栏展开态" width="320" /><br /><sub>AI 动作栏（翻译 / 解释 / 提问 / 润色 / 总结 / 粘贴导入）</sub></td>
    <td align="center"><img src="docs/images/main-bridge-sidecar.png" alt="pocketAI 本地桥接独立槽与带上下文切换" width="320" /><br /><sub>本地桥接独立槽（实时切换「带上下文」与「独立槽」，零污染主对话）</sub></td>
  </tr>
</table>

### DeepSeek Harness（DSH）原生插件实拍联动

<p align="center">
  <img src="docs/images/dsh-plugin-live.png" alt="pocketAI 原生 DSH 插件实拍：划词随手问悬浮条与底部下一条指令预测条" width="760" /><br />
  <sub>在真实 DSH 0.2.x–0.4.x / DSH Desktop 中划词呼出「复制 | ✦ 随手问  翻译  解释  总结  润色 | 上下文  模型下拉  ↗ 小窗」悬浮条，支持原地浮卡快答、卡内「继续追问…」及「↗ 在 pocketAI 继续聊」原会话续聊；回合结束自动弹出下一步建议，按 <code>Tab</code> 一键采用（<code>↑</code>/<code>↓</code> 切选，<code>Alt+P</code> 随时召回，界面平时零占位）</sub>
</p>

### 设置、本地桥接管理与意见反馈

<table align="center">
  <tr>
    <td align="center"><img src="docs/images/settings-light.png" alt="pocketAI 设置页面浅色模式" width="320" /><br /><sub>设置 · 外观、缩放、快捷键与常规</sub></td>
    <td align="center"><img src="docs/images/settings-bridge-light.png" alt="pocketAI 设置页面本地桥接管理" width="320" /><br /><sub>设置 · 本地桥接（一键复制配置、网页预测开关与 Ollama 路由）</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/settings-dark.png" alt="pocketAI 设置页面深色模式" width="320" /><br /><sub>设置 · 深色模式</sub></td>
    <td align="center"><img src="docs/images/feedback-light.png" alt="pocketAI 意见反馈窗口" width="320" /><br /><sub>意见反馈（多选标签 + 剪贴板/拖拽压缩截图）</sub></td>
  </tr>
</table>

---

## 1 分钟快速开始

### 1. 安装桌面端（Windows 10 / 11 & macOS 11+）

- **Windows 安装包（推荐）**：下载并运行 [Release](https://github.com/DOIT-Ben/pocketAI/releases/latest) 中的 `pocketAI_*_x64-setup.exe`（约 `1.41 MiB`）。
- **Windows 单文件便携版**：下载 `pocketAI.exe`（约 `3.95 MB`），直接双击运行。
- **macOS（Apple Silicon M 系列 / Intel）**：下载对应的 `pocketAI_*_aarch64.dmg`（M 芯片）或 `pocketAI_*_x64.dmg`（Intel），拖入「应用程序」文件夹即可。
  > 首次打开若 macOS 提示“无法验证开发者”或“已损坏”（开源版暂未购买 Apple 开发者公证证书），在终端执行一次：
  > ```bash
  > xattr -cr /Applications/pocketAI.app
  > ```
  > 若需在 macOS 使用全局划词取词（默认 `⌥ + ⇧ + D`），在「系统设置 → 隐私与安全性 → 辅助功能」勾选 `pocketAI` 即可。

首次打开在窗口内登录你想用的官方网页即可长期保持登录态。

### 2. 安装通用浏览器扩展（Chrome / Edge，零构建）

覆盖 DSH Web、ChatGPT、DeepSeek、Claude、Gemini、Kimi、豆包及任意网页（详见 [浏览器扩展说明](plugins/browser-extension/README.md)）：

1. 浏览器打开 `chrome://extensions` 或 `edge://extensions`，开启右上角「开发者模式」；
2. 点击「加载已解压的扩展程序」，选择仓库中的 `plugins/browser-extension` 目录；
3. 打开 `pocketAI` → 设置 →「本地桥接」→ 点击「**复制配置**」；
4. 点击浏览器扩展图标，粘贴到「快速粘贴配置」点「**导入**」，看到绿点「已连接」即可开用。

### 3. 安装 DeepSeek Harness（DSH）原生插件

支持 DSH 0.2.x–0.4.x / DSH Desktop，自动发现本机 `pocketAI`（无需手动复制密钥，详见 [DSH 插件说明](plugins/dsh-plugin-pocketai/README.md)）：

```powershell
# 将 <pocketAI-repo> 替换为本地仓库路径
dsh plugin --profile desktop add "link:<pocketAI-repo>/plugins/dsh-plugin-pocketai"
```

---

## 本地零 API 桥接器与插件生态

`pocketAI` 坚持极薄的「本地网页算力桥接网关」定位，不往本体里塞臃肿业务，而是通过统一本地协议服务所有外部智能体与插件：

### 安全边界

- **严格回环监听**：仅绑定 `127.0.0.1:<port>`（默认 `37123`，端口被占时自动切换空闲端口）。
- **防 DNS 重绑定与跨域隔离**：强制校验 `Host` 头（非 `127.0.0.1` / `localhost` 直接返回 `403`）；CORS 仅放行浏览器扩展与本机回环来源，拒绝外部网页访问。
- **随机密钥与自动发现**：启动时通过系统加密随机源生成 32 位密钥，除 `/v1/bridge/health`（不回显密钥）外全路由强制常量时间 Bearer 校验；同机写入 `%APPDATA%\cloud.doitbenai.pocketai\bridge-state.json` 供 DSH / SDK 自动发现。
- **独立对话槽（`session_mode: "sidecar"`）**：桥接提问默认在独立 `sidecar-*` WebView2 中展开，共享登录态但与主对话完全隔离，动作栏可一键实时切换「带上下文」与「独立槽」。

### 协议与接口速查

- **自定义 URI 协议**：
  `pocketai://ask?client=deepseek&action=explain&include_context=1&session_mode=sidecar&text=...&context=...`
- **本地 HTTP/1.1 API**：
  - `GET /v1/bridge/health`：存活与能力探测（`port`、`ollama_configured`、`silent_complete_enabled`、`clients`）
  - `GET /v1/bridge/actions`：读取内置与自定义 AI 动作列表
  - `POST /v1/bridge/ask`：划词随手问 / 随手翻译（`text`、`context`、`include_context`、`session_mode: sidecar|current|new`、`open_url`）
  - `POST /v1/bridge/quick-answer`：划词原地快答（后台按端独立并发队列调用已登录官方网页，返回回答与原始对话链接，支持在浮卡内多轮追问或一键在 pocketAI 原会话继续聊）
  - `POST /v1/bridge/complete`：统一上下文补全 / 回合级下一条指令预测路由：
    - `mode: "next_prompts"`：`本机 Ollama` → `显式开启的限流网页预测（遇验证交人工处理，绝不绕过）` → `瞬时上下文启发式 + 一键「↗ 网页深测」`
    - `mode: "ghost_complete"`：仅路由本机 Ollama 小模型（如 `qwen2.5:1.5b`），绝不用网页端刷按键级请求
  - `POST /v1/bridge/open-predict`：弹出预测窗口供人工完成登录或验证

### 零依赖 JS / TS / Python SDK

位于 `plugins/sdk/`（`pocketai-bridge.mjs` / `pocketai-bridge.d.ts` / `pocketai-bridge.py`），一行即可接入任意智能体或脚本：

```js
import { PocketAIBridge } from "./plugins/sdk/pocketai-bridge.mjs";

const bridge = PocketAIBridge.fromLocal();
await bridge.ask({
  client: "deepseek",
  action: "explain",
  text: "Cordis",
  context: "DeepSeek Harness 基于 Cordis 组合插件",
  include_context: true,
  session_mode: "sidecar",
});
```

---

## 快捷键与交互速查

| 操作 | 默认方式 | 说明 |
| --- | --- | --- |
| 唤起 / 收起主窗 | `Ctrl + Space`（macOS: `⌥ + Space`） | 输入法兼容；收起时联动关闭设置/反馈伴生窗 |
| 全局划词取词 | `Ctrl + Shift + D`（macOS: `⌥ + ⇧ + D`） | 捕获前台选中文本并套用默认动作填入输入框（不自动发送） |
| 展开 / 收起动作栏 | 点击顶栏 `⚡` | 直接套用指令前缀或从剪贴板「粘贴导入」 |
| 窗口置顶 | 点击顶栏 `📌` | 切换主窗 Always-on-Top |
| 网页缩放 | `Ctrl + 滚轮` / `Ctrl + ±` | 或在设置中精确调节 `70%–150%` |
| 最大化 / 还原 | 双击顶栏空白处 | 还原后保持上次窗口尺寸与屏幕位置 |
| 刷新 / 设置 | 点击顶栏 `↻` / `⚙` | 刷新当前激活网页；打开设置（外观/热键/动作/本地桥接） |
| 系统托盘 | 左键点击 / 右键菜单 | 左键显示/收起；右键支持粘贴导入、设置、意见反馈、退出 |

---

## 实测性能指标

以下数据均来自 Windows Release 构建与实机验收测试：

| 指标 | 实测结果 | 说明 |
| --- | --- | --- |
| 可执行文件体量 (`pocketAI.exe`) | `3.91 MB` (`4,098,560 B`) | 含完整本地 HTTP 桥接、Ollama 客户端、URI 协议与独立槽 |
| Windows 安装包 (`NSIS`) | `1.40 MiB` | `lto = true`, `opt-level = "s"`, `strip = true` |
| 前端全量构建产物 (`dist/`) | `~58 KB` | 原生 TypeScript + 单源 CSS (`src/ui.css`)，零外部 UI 框架 |
| 主进程常驻内存（工作集） | `~5 MB` | 网页由系统共享 WebView2 承载，后台自动低内存挂起 |
| 热键录制额外 OS 线程 | `0` | 基于原生 Win32 `SetTimer` / `KillTimer` 实现 |
| Rust 严格静态检查 | `0 warnings` | `cargo clippy --all-targets -- -D warnings` |
| 自动化与真机验收 | `25` Rust + `7` Node + `4` Python | 另含 9 项桥接 E2E、6 项热键录制回归及真实 DSH 0.2.x–0.4.x 全链路 E2E |

---

## 常见问题

- **需要自己填 API Key 吗？**
  不需要。`pocketAI` 直连四大官方网页端，首次在侧窗内像普通浏览器一样登录一次即可长期保活；本地桥接与插件直接复用该登录态。
- **中文输入法下 `Ctrl+Space` 被占用怎么办？**
  内置底层键盘钩子与临时内核 `RegisterHotKey` 录制机制，已在搜狗/微软拼音环境下实测通过；也可在设置中随时重录其他组合键（点空白处或按 `Esc` 取消）。
- **为什么默认不自动发送消息？**
  为了防止划词或插件误触发消耗额度或发出错误内容，所有主窗与独立槽填入都停留在草稿态，交由你确认后按回车发送；回合级网页预测同样默认关闭，仅在你手动开启后按最低 4 秒限流运行。
- **按键级灰字补全怎么开启？**
  在设置 →「本地桥接」→「本地模型（Ollama）」填入本机地址（默认 `http://127.0.0.1:11434`）并点「检测」保存即可（推荐 `qwen2.5:1.5b`），延迟 `<150ms`、零 API 费用且无平台风控。

---

## 从源码构建与测试

### 环境要求

- Windows 10 / 11（内置 WebView2 Runtime）或 macOS 11+（Xcode Command Line Tools，内置 WKWebView）
- Node.js 22+ 与 `pnpm`
- Rust Toolchain（Edition 2024）

### 常用命令

> **注意**：正式打包请务必运行 `pnpm tauri build`。直接运行 `cargo build` 不会内嵌前端静态产物，会导致顶栏为空白。

```powershell
# 安装前端依赖
pnpm install

# 前端构建与完整 Windows Release 打包
pnpm build
pnpm tauri build

# Rust 单元测试与严格 Clippy 检查
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# 浏览器扩展 / SDK / DSH 插件编译与单测
pnpm exec tsc -p plugins/dsh-plugin-pocketai/tsconfig.json
node --check plugins/dsh-plugin-pocketai/client.js
node --test plugins/browser-extension/test-shared.mjs plugins/sdk/test-sdk.mjs plugins/dsh-plugin-pocketai/tests/plugin.test.mjs

# 可选反馈服务端单测
python -m unittest discover -s server/reflex-feedback -p "test_*.py"
```

### 配置目录与隔离测试

- 默认数据目录：`%APPDATA%\cloud.doitbenai.pocketai\`（`settings.json`、`actions.json`、`bridge.json`、`bridge-state.json`，全部原子落盘）。
- 隔离测试：设置环境变量 `POCKETAI_CONFIG_DIR=<临时目录>` 即可完全隔离真实配置、开机自启与注册表协议。
- 实机验收脚本位于 `tools\`（`test-bridge-e2e.ps1`、`test-dsh-live-e2e.mjs`、`test-hotkey-toggle.ps1`、`test-hotkey-recorder.ps1`、`capture-windows.ps1`、`relaunch-installed.ps1`）。

---

## 项目结构

```text
pocketAI/
├── index.html                        # 主窗口顶栏、AI 动作栏与桥接状态条
├── settings.html                     # 设置窗口（含本地桥接面板）
├── feedback.html                     # 意见反馈窗口
├── src/
│   ├── ui.css                        # 唯一设计令牌与共享基础组件样式
│   ├── styles.css / main.ts / seg.ts # 主窗口交互与胶囊分段选择器
│   ├── settings.css / settings.ts    # 设置与本地桥接管理
│   └── feedback.css / feedback.ts    # 意见反馈（标签、压缩截图、提交回执）
├── src-tauri/src/
│   ├── lib.rs                        # 窗口编排、托盘、O(1) 布局、独立槽与桥接接入
│   ├── bridge.rs                     # 零依赖 127.0.0.1 HTTP 桥接、URI 协议与 Ollama 路由
│   ├── clients.rs                    # 四端官方网页定义、草稿安全填入与预测脚本
│   ├── actions.rs                    # AI 动作目录、上下文提示词封装与原子写入
│   ├── keycap.rs                     # Win32 底层键盘钩子与内核热键录制
│   ├── memory.rs                     # WebView2 缩放、低内存提示与挂起/恢复
│   ├── placement.rs                  # 多屏唤醒定位、透明度和 MSIX 抢焦兼容
│   ├── selection.rs                  # 前台划词捕获与剪贴板读写
│   ├── feedback.rs                   # 反馈载荷构造与 WinHTTP 上报
│   └── startup.rs                    # Windows 开机自启快捷方式管理
├── plugins/
│   ├── browser-extension/            # Chrome / Edge MV3 通用浏览器插件（零构建）
│   ├── dsh-plugin-pocketai/          # 原生 DeepSeek Harness (DSH 0.2.x–0.4.x) Cordis 插件
│   └── sdk/                          # 零依赖 JS/TS 与 Python 本地桥接 SDK
├── server/reflex-feedback/           # 可选私有反馈接收端（Python 标准库，无硬编码地址/密钥）
├── tools/                            # Windows 实机桥接/热键/DSH 回归与截图脚本
└── docs/images/                      # README 全部实拍界面截图
```

---

## 坚守的五条设计底线

1. **仅直连官方网页**：不代理、不劫持账号会话，登录态完全留存在本机 WebView2。
2. **不引入 API Key**：零密钥配置负担，直接复用网页端算力与可选本机 Ollama 小模型。
3. **不覆盖用户草稿**：划词与桥接填入前严格校验输入框归属，保护未发送内容。
4. **默认永不自动发送**：所有主窗与独立槽填入均由人确认发送；回合级网页预测默认关闭且遇验证交由人工处理。
5. **原子写入与隐私隔离**：配置落盘使用临时文件原子替换，测试与日常配置完全隔离。
