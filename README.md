<div align="center">

# pocketAI

**极轻、克制的跨平台（Windows / macOS）桌面常驻 AI 侧窗 · 本地零 API 网页算力桥接器**

直连 DeepSeek / 豆包 / 千问 / Kimi 官方网页 · 不引入 API Key · 不覆盖草稿 · 永不自动发送

`Windows 10 / 11` · `macOS 11+ (Apple Silicon / Intel)` · `1.50 MiB 安装包` · `后台静置 < 2 MB` · `Tauri 2 + Rust + 原生 TS/CSS`

[后台负载实测](#后台负载与性能实测) · [界面一览](#界面一览) · [1 分钟安装](#1-分钟快速开始) · [本地桥接与插件生态](#本地零-api-桥接器与插件生态) · [快捷键与交互](#快捷键与交互速查) · [源码构建](#从源码构建与测试)

</div>

---

## 为什么做 pocketAI？

- **极致轻量，后台真正“睡死”**：告别动辄上 GB 的 Electron 私有 Chromium 与常驻 Node 服务。基于 **Tauri 2 + Rust + 纯原生 TS/CSS（零前端框架）**，Windows 安装包仅 **`1.55 MiB`**，后台隐藏 30 秒休眠后物理内存可压至 **`< 2 MB`**、静置 CPU **`0.0%`**，虚拟内存提交量不到重型 Electron AI 客户端的 **1/8**。
- **零 API 成本，四端草稿不丢**：直接复用已登录的 DeepSeek、豆包、千问、Kimi 官方网页端算力，四端独立 WebView 实例保活，切换标签不刷新、不丢草稿。
- **系统级划词浮窗 & 自由悬停 / 靠边弱化悬浮球**：
  - **随处划词原地快答**：在文档、PDF、微信、网页选中文本即就近弹出浮窗（支持拖动、关闭、`⋯` 一键按应用禁用，剪贴板截图/文件全格式无损保护，内置 Codex / 豆包等防冲突屏蔽名单）。
  - **自由悬停 / 靠边弱化桌面悬浮球**：默认贴边收起为极简半露品牌标耳片（零视觉打扰），悬停平滑展开为圆形悬浮球；可拖到屏幕任意位置自由停放，拖到距左右屏边 `48px` 内松手自动吸附收起，多屏环境自动记住所在屏幕；主窗打开时品牌标记点亮蓝紫渐变，右键菜单与设置页可随时隐藏或一键重置位置。
- **不污染主上下文的本地桥接器**：内置极薄的 **Local Web-LLM Bridge（`127.0.0.1:37123`）** 与**独立对话槽（Sidecar）**，可供 DSH、浏览器扩展及任意外部智能体零 API 调用。
- **真正克制的体验**：纯白/纯暗发丝线界面、macOS 原生连续圆角与冷启动防吞拖动、内置 GitHub 自动更新检查、中文输入法穿透级 `Ctrl+Space` 唤起/收起、永不替用户私自发送消息。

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

### 设置、关于与自动更新、本地桥接及意见反馈

<table align="center">
  <tr>
    <td align="center"><img src="docs/images/settings-light.png" alt="pocketAI 设置页面浅色模式" width="320" /><br /><sub>设置 · 外观、快捷键、划词防冲突与桌面悬浮球</sub></td>
    <td align="center"><img src="docs/images/about-light.png" alt="pocketAI 关于与自动更新页面" width="320" /><br /><sub>关于 · GitHub 自动更新检查、更新日志与脱敏诊断</sub></td>
  </tr>
  <tr>
    <td align="center"><img src="docs/images/settings-bridge-light.png" alt="pocketAI 设置页面本地桥接管理" width="320" /><br /><sub>设置 · 本地桥接（一键复制配置、网页预测与 Ollama 路由）</sub></td>
    <td align="center"><img src="docs/images/settings-dark.png" alt="pocketAI 设置页面深色模式" width="320" /><br /><sub>设置 · 深色模式</sub></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><img src="docs/images/feedback-light.png" alt="pocketAI 意见反馈窗口" width="320" /><br /><sub>意见反馈（多选标签 + 剪贴板/拖拽压缩截图）</sub></td>
  </tr>
</table>

---

## 1 分钟快速开始

### 1. 安装桌面端（Windows 10 / 11 & macOS 11+）

- **Windows 安装包（推荐）**：下载并运行 [Release](https://github.com/DOIT-Ben/pocketAI/releases/latest) 中的 `pocketAI_*_x64-setup.exe`（约 `1.50 MiB`）。
- **Windows 单文件便携版**：下载 `pocketAI.exe`（约 `4.24 MB`），直接双击运行。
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
| 桌面悬浮球 | 屏边品牌标耳片悬停展开 / 单击弹收 | 默认贴边收起为半露品牌标耳片；可拖到屏幕任意位置自由停放，距左右屏边 `48px` 内松手自动吸附收起；多屏记住所在屏幕；主窗打开时标记点亮蓝紫渐变；设置里可一键重置位置 |
| 系统级划词浮窗 | 文档/PDF/微信/网页拖选文字 | 就近弹出工具栏与原地快答卡片；支持拖动、关闭与 `⋯` 一键按应用禁用；可选「自动 / 按住 Alt / 按住 Ctrl」 |
| 全局划词取词 | `Ctrl + Shift + D`（macOS: `⌥ + ⇧ + D`） | 捕获前台选中文本并套用默认动作填入主窗输入框（不自动发送） |
| 展开 / 收起动作栏 | 点击顶栏 `⚡` | 直接套用指令前缀或从剪贴板「粘贴导入」 |
| 窗口置顶 | 点击顶栏 `📌` | 切换主窗 Always-on-Top |
| 网页缩放 | `Ctrl + 滚轮` / `Ctrl + ±` | 或在设置中精确调节 `70%–150%` |
| 最大化 / 还原 | 双击顶栏空白处 | 还原后保持上次窗口尺寸与屏幕位置 |
| 刷新 / 设置 / 更新 | 点击顶栏 `↻` / `⚙` | 刷新当前激活网页；打开设置与关于（有新版本时齿轮亮克制绿点） |
| 系统托盘 | 左键点击 / 右键菜单 | 左键显示/收起；右键一键开关「划词悬浮窗」「桌面悬浮球」、粘贴导入、设置、反馈与退出 |

---

## 后台负载与性能实测

<p align="center">
  <img src="docs/images/benchmark-compare.svg" alt="pocketAI 与典型重型 Electron AI 客户端多维度性能与后台负载实测对比" width="880" />
</p>

### 多维度实测对比（速度 · 内存 · CPU · 磁盘 · 网络，Windows 11 同机同测）

> 对比说明：豆包桌面端内置语音通话、截图 OCR、云同步等重型全家桶能力，本表聚焦**同样开启划词浮窗 + 桌面悬浮球常驻后台**时的响应速度与系统负载实测（统计口径包含完整进程树及所有子渲染/WebView/Node 进程，耗时取多次实测中位数）。

| 维度分类 | 对比指标 | pocketAI（Tauri 2 + Rust + 原生前端） | 典型重型 Electron 客户端（实测：豆包） | 实测优势 |
| --- | --- | ---: | ---: | --- |
| **速度响应** | **冷启动到首窗可见** | **`45.3 ms`**（3 次实测：`32.7–107.8 ms`） | —（常驻私有运行时） | **瞬开** |
| **速度响应** | **后台唤起主窗（Warm Wake）** | **`31.7 ms`**（5 次稳定 `30.5–32.2 ms`） | `46.4 ms`（换出后首唤 `110.5 ms`） | **快 1.5× ~ 3.5×** |
| **速度响应** | **本地桥接 HTTP 往返（RTT）** | **`0.74 ms`**（20 次中位，最低 `0.63 ms`） | 无公开本地免 Key 桥接 | **亚毫秒级** |
| **内存占用** | **后台静置物理内存（Private WS）** | **`1.8 MB`**（30s 自动休眠；打开单窗 `~159 MB`） | `82.8 MB`（刚切后台 `222.7 MB`） | 省 **46×** |
| **内存占用** | **后台总虚拟内存（Commit）** | **`313.7 MB`** | `2,564.0 MB`（`2.56 GB`） | 省 **8.2×**（省 `2.25 GB`） |
| **功耗与开销** | **静置 6 秒后台 CPU 消耗** | **`0.0 ms`（`0.00%`）** | `265.6 ms`（单核 `4.26%`） | **零后台唤醒** |
| **功耗与开销** | **常驻进程数** | **`11` 个**（1 Rust + 10 系统 WebView2） | `27` 个（21 私有 Chromium + 2 Node + 2 cmd 等） | 少 **59%** |
| **功耗与开销** | **系统线程 / 内核句柄** | **`364` 线程 / `5,397` 句柄** | `839` 线程 / `12,561` 句柄 | 少 **57%** |
| **网络开销** | **常驻 TCP 连接 / 端口** | **`7` 条**（仅本机回环桥接与当前页） | `48` 条（含推送与多路长连接） | 少 **85%** |
| **磁盘体量** | **程序安装目录 & 文件数** | **`5.45 MB`**（安装包 `1.50 MiB` · `22` 文件） | `1,781.8 MB`（`1.78 GB` · `4,501` 文件） | 轻 **327×** · 少 **205×** |
| **磁盘体量** | **总磁盘占用（程序 + AppData）** | **`277.5 MB`** | `3,271.4 MB`（`3.27 GB`） | 省 **3.0 GB（11.8×）** |

### 工程与质量验收基线（历史发布版）

| 指标 | 实测结果 | 说明 |
| --- | --- | --- |
| 可执行文件体量 (`pocketAI.exe`) | `4.38 MB` (`4,588,544 B`) | 含本地 HTTP 桥接、划词钩子、悬浮球、自动更新与四端逻辑 |
| Windows 安装包 (`NSIS`) | `1.55 MiB` (`1,625,488 B`) | `lto = true`, `opt-level = "s"`, `strip = true` |
| 前端全量构建产物 (`dist/`) | `~26 KB gzip`（5 个完整窗口） | 纯原生 TypeScript + 单源 CSS (`src/ui.css`)，零外部 UI 框架 |
| Rust 原生宿主进程常驻内存 | `~6.4 MB`（休眠态 `< 1 MB`） | 网页由系统共享 WebView2 / WKWebView 承载，后台自动挂起 |
| Rust 严格静态检查 | `0 warnings` | `cargo clippy --all-targets -- -D warnings` |
| 自动化与真机验收 | `58` Rust + `7` Node + `10` Python | 另含悬浮球 6/6 E2E（自由停放 / 靠边吸附 / 零偏移拖动）、划词浮窗 8/8 E2E（含剪贴板图片无损保护）、桥接/热键及 DSH 实机回归 |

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

### Windows 性能回归

先完成依赖安装，并确保 Cargo 缓存完整。额外测试依赖为 PowerShell 7、Python 3.10+、psutil、pywin32、Playwright Python 和本机 Chrome。在仓库根运行以下命令。脚本离线构建独立应用标识，不运行安装包。

~~~powershell
pwsh -NoProfile -File tools/check-performance.ps1 -Starts 5
~~~

使用私有桌面和临时 WebView2 目录，外部网页请求在测试进程内被阻断。程序通过真实 WM_HOTKEY 消息唤起，时间从消息投递到窗口可见。启动指标包含 CDP 接入与页面就绪探测。网页脚本使用本地合成 DOM，反馈收件箱使用临时目录与真实回环 HTTP。数值以同一机器、相同构建参数、相同样本比较，不能代表在线模型耗时。

| 场景 | 回归预算 |
| --- | --- |
| 热唤起及收起 20 次 | 两项 P95 均小于 50 ms |
| 100 次并发设置 IPC | 9 批 P50 小于 120 ms，正常退出保留最后值 |
| 1,000 个嵌套回答轮询 | P50 小于 30 ms，编辑与删除后结果正确 |
| 80 至 95 轮快答追加 | P50 小于 30 ms，历史首节点保持不变 |
| 五次并发选择反馈截图 | 最多三张，发送在处理中锁定，10 ms 定时器最大间隔小于 250 ms |
| 5,000 条反馈列表 | 单页不超过 50 张卡片，重绘及布局 P50 小于 50 ms |

设置变更先存入内存，再由后台任务合并尚未写入的快照并原子替换文件。正常退出会等待写入，强制终止可能丢失最后一笔尚未持久化的变更。登录自启时首次唤起才创建外部聊天页。已打开的会话仍保留原网页和草稿。

### 配置目录与隔离测试

- 默认数据目录：`%APPDATA%\cloud.doitbenai.pocketai\`（`settings.json`、`actions.json`、`bridge.json`、`bridge-state.json`，全部原子落盘）。
- 隔离测试：设置环境变量 `POCKETAI_CONFIG_DIR=<临时目录>` 即可完全隔离真实配置、开机自启与注册表协议。
- 实机验收脚本位于 `tools\`（`test-bridge-e2e.ps1`、`test-dsh-live-e2e.mjs`、`test-hotkey-toggle.ps1`、`test-hotkey-recorder.ps1`、`capture-windows.ps1`、`relaunch-installed.ps1`）。

---

## 项目结构

```text
pocketAI/
├── index.html                        # 主窗口顶栏、AI 动作栏与桥接状态条
├── settings.html                     # 设置与关于窗口（含划词防冲突、悬浮球与自动更新）
├── feedback.html                     # 意见反馈窗口
├── quickbar.html                     # 系统级划词浮窗与原地快答卡片
├── orb.html                          # 桌面悬浮球（自由停放 / 靠边收起）与右键菜单
├── src/
│   ├── ui.css                        # 唯一设计令牌与共享基础组件样式
│   ├── styles.css / main.ts / seg.ts # 主窗口交互、更新角标与胶囊分段选择器
│   ├── drag.ts                       # macOS 首次冷启动拖动防吞适配
│   ├── settings.css / settings.ts + settings/ # 设置入口与按面板拆分的 7 个子模块（热键、屏蔽应用、关于更新、技能编辑、本地桥接）
│   ├── feedback.css / feedback.ts    # 意见反馈（标签、压缩截图、提交回执）
│   ├── quickbar.css / quickbar.ts    # 划词浮窗、⋯ 更多菜单与纯 DOM Markdown 渲染
│   └── orb.css / orb.ts              # 耳片 / 圆球展开 / 自由停放与靠边吸附状态机
├── src-tauri/src/
│   ├── lib.rs                        # 应用入口、mod 声明、AppState、单实例/热键插件注册与 generate_handler!
│   ├── inject_scripts.rs             # Windows 网页圆角裁剪与窗口边框标记 JS 注入脚本
│   ├── settings_store.rs             # Settings/视图状态结构、悬浮球几何纯函数、UTF-8 BOM 读写与异步落盘器
│   ├── hotkeys.rs                    # 全局唤起/取词热键注册、注销与录键恢复
│   ├── layout.rs                     # 主窗布局几何、焦点/后台挂起定时器、BoundsSave 与防重入 WindowTasks 队列
│   ├── client_views.rs               # 四端 site-* 与独立槽 sidecar-* 子 WebView 懒创建、切换与恢复
│   ├── actionbar.rs                  # 全局取词/剪贴板导入与 AI 动作栏提示词填入协调
│   ├── tray.rs                       # 系统托盘菜单构造与左键/菜单事件分发
│   ├── bridge_handlers.rs            # 本地桥接 ask / web-query / URI 协议处理与 TauriBridgeHandler
│   ├── overlays.rs                   # 划词浮窗 quickbar 与桌面悬浮球 orb 窗口生命周期及 125Hz Win32 拖拽贴边
│   ├── companion_windows.rs          # 主窗构筑/显隐、设置窗预热/驻留/揭示状态机与反馈伴生窗管理
│   ├── commands/                     # 全部 89 个 #[tauri::command] 按领域拆分为 settings/overlays/client/actions/window/update/misc
│   ├── tests.rs / perf_tests.rs      # 核心逻辑单测与本地性能/原子写入/并发落盘回归测试
│   ├── bridge/                       # 零依赖 127.0.0.1 HTTP 桥接按职责拆分为 mod/uri/ollama/predict/server/tests
│   ├── clients.rs                    # 四端官方网页定义、草稿安全填入与预测脚本
│   ├── actions.rs                    # AI 动作目录、上下文提示词封装与原子写入
│   ├── selbar.rs                     # 低层鼠标划词检测（WH_MOUSE_LL）与无抢焦浮窗管理
│   ├── selection.rs                  # UIA / 剪贴板全格式二进制无损备份与按应用屏蔽
│   ├── updater.rs                    # GitHub Releases 自动更新检查、安全下载与脱敏诊断
│   ├── keycap.rs                     # Win32 底层键盘钩子与内核热键录制
│   ├── memory.rs                     # WebView2 / WKWebView 缩放、低内存提示与挂起/恢复
│   ├── placement.rs                  # 多屏唤醒定位、原子 SetWindowPos 与 macOS 原生圆角
│   ├── feedback.rs                   # 反馈载荷构造与 WinHTTP / curl 上报
│   └── startup.rs                    # 开机自启管理（Windows 快捷方式 / macOS LaunchAgent）
├── plugins/
│   ├── browser-extension/            # Chrome / Edge MV3 通用浏览器插件（零构建）
│   ├── dsh-plugin-pocketai/          # 原生 DeepSeek Harness (DSH 0.2.x–0.4.x) Cordis 插件
│   └── sdk/                          # 零依赖 JS/TS 与 Python 本地桥接 SDK
├── server/reflex-feedback/           # 可选私有反馈接收端（Python 标准库，无硬编码地址/密钥）
├── tools/                            # Windows 实机悬浮球/划词/桥接/热键/截图验收脚本
└── docs/images/                      # README 全部实拍界面截图与后台负载对比矢量图
```

### 后端模块地图

供后续开发与智能体按职责快速定位小文件（无需通读大文件）：

| 模块路径（`src-tauri/src/`） | 一句话职责 | 关键全局状态归属 |
| --- | --- | --- |
| `lib.rs` | 仅保留模块声明、`lock<T>`、`AppState` 与 `run()`（单实例插件第一顺位 + 全局快捷键 + 89 个命令注册 + 生命周期事件） | `AppState`（经 `app.manage` 托管全部共享 `Mutex`/`Arc` 状态） |
| `inject_scripts.rs` | 存放 Windows 端注入本地/官网 WebView 的 JS 常量与圆角裁剪脚本生成函数 | — |
| `settings_store.rs` | 管理 `Settings` 与各窗口状态结构、悬浮球几何/多屏计算、UTF-8 BOM 容错读写与合并落盘 `SettingsWriter` | — |
| `hotkeys.rs` | 统一封装全局唤起与取词快捷键的注册、注销与暂停恢复 | — |
| `layout.rs` | 负责窗口尺寸常量、主窗与子 WebView 布局、自动聚焦/后台挂起调度、`BoundsSave` 与防 WebView2 重入死锁的 `WindowTasks` 队列 | `ACTION_BAR_OPEN`、`ACTIVE_SIDECAR`、`MAIN_MAXIMIZED`、`PROGRAMMATIC_RESIZE_GEN`、`VISIBILITY_GEN`、`FOCUS_GEN` |
| `client_views.rs` | 管理四家官网 `site-*` 与独立槽 `sidecar-*` 子 WebView 的懒创建、切换、缩放与圆角同步 | — |
| `actionbar.rs` | 编排全局取词/剪贴板导入、动作栏 UI 状态推送及草稿安全的提示词注入流程 | — |
| `tray.rs` | 构建系统托盘菜单并分发左键显隐与右键快捷开关事件 | — |
| `bridge_handlers.rs` | 实现本地桥接 `ask` / 后台网页快答 `run_web_query` / `pocketai://` URI 派发与 `TauriBridgeHandler` | — |
| `overlays.rs` | 管理划词浮窗 `quickbar` 与桌面悬浮球 `orb` 的窗口创建、多屏定位、显隐同步与 125Hz Win32 拖拽贴边 | `QUICKBAR_PROGRAMMATIC_MOVE`、`ORB_DRAGGING`、`ORB_DRAG_GEN` |
| `companion_windows.rs` | 编排主窗构建与显示/隐藏切换、设置窗透明驻留预热与两阶段揭示状态机以及反馈弹窗异步创建 | `SETTINGS_PAINTED`、`SETTINGS_READY`、`SETTINGS_WANT_SHOW`、`SETTINGS_REVEALED`、`SETTINGS_PENDING_SECTION` |
| `commands/mod.rs` + `commands/*.rs` | 按领域承载全部 89 个 Tauri IPC 命令：`settings`（26）、`overlays`（19）、`client`（11）、`actions`（11）、`window`（12）、`update`（5）、`misc`（5） | — |
| `tests.rs` / `perf_tests.rs` | 集中存放核心几何/配置单测与原子落盘/性能探测回归测试 | — |
| `bridge/`（`mod.rs` / `uri.rs` / `ollama.rs` / `predict.rs` / `server.rs` / `tests.rs`） | 本地 127.0.0.1 HTTP/1.1 桥接服务、`pocketai://` URI 协议、本地 Ollama 客户端与下一条指令预测路由 | `BridgeShared`（经 `AppState` 托管） |
| `clients.rs` / `actions.rs` / `selbar.rs` / `selection.rs` / `updater.rs` / `keycap.rs` / `memory.rs` / `placement.rs` / `feedback.rs` / `startup.rs` | 各独立底层领域能力实现（四端脚本、动作目录、底层鼠键钩子、划词采集、更新、内存挂起、多屏定位、反馈上报、开机自启） | 各模块内部独立私有状态 |

---

## 坚守的五条设计底线

1. **仅直连官方网页**：不代理、不劫持账号会话，登录态完全留存在本机 WebView2。
2. **不引入 API Key**：零密钥配置负担，直接复用网页端算力与可选本机 Ollama 小模型。
3. **不覆盖用户草稿**：划词与桥接填入前严格校验输入框归属，保护未发送内容。
4. **默认永不自动发送**：所有主窗与独立槽填入均由人确认发送；回合级网页预测默认关闭且遇验证交由人工处理。
5. **原子写入与隐私隔离**：配置落盘使用临时文件原子替换，测试与日常配置完全隔离。

---

## 开源协议（MIT + No Claude）

本项目基于 **[MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)**（`SPDX-License-Identifier: LicenseRef-MITNC-1.0`）发布：

- 对除被排除方以外的所有个人、社区、科研机构与企业：**完全免费、宽松开放**，可按 MIT 条款自由使用、复制、修改、合并、发布、分发与商用；
- **No Claude 排除条款**：明确禁止 Anthropic, PBC 及其关联方、产品、模型与爬虫（包括但不限于 Claude、Claude Code、ClaudeBot）访问、抓取、训练、蒸馏、评测或以任何形式使用本仓库源码及衍生作品。
