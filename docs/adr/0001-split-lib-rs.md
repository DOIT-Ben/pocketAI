# ADR-0001：拆分 `src-tauri/src/lib.rs` 为职责清晰的后端子模块（只搬家，不改行为）

## 状态与日期

`PROPOSED` · `2027-01-02`

## 1. 背景与原始需求依据

- **来源锚点**：用户在 `pocketAI-v2` 重构任务中的明确指令（基于 `main` @ `a920ea09562da3716d81d6a523228e6925c4334f`，已包含 `3ba9de7` 设置页防闪/预热、`a9f4321` 悬浮球跨屏记忆、`1ea3291` 悬浮球一键复位）。
- **核心问题**：当前 `src-tauri/src/lib.rs` 已增长至 **6,237 行 / 222,080 字节**，包含 **200+ 个函数**、**87 个 `#[tauri::command]`** 与 **14 个模块级 `static`**。单文件远超智能体与开发者的单次有效阅读窗口，修改单点逻辑时容易漏看历史防坑代码、误改邻近流程或产生并发合并冲突。
- **目标**：在不改变任何运行时行为的前提下，将 `src-tauri/src/lib.rs` 拆分为职责清晰的 Rust 子模块，使每个新文件 **≤ 800 行**、`lib.rs` **< 500 行**，并在 `README.md` 补充“后端模块地图”与关键全局状态归属索引。
- **非目标**：
  - 不改变任何业务行为、常量数值、默认设置、注入 JS 脚本文本、错误文案或 `Cargo.toml` 的 `[profile.release]`。
  - 不修改 `src-tauri/tauri.conf.json`、`src-tauri/src/perf_tests.rs` 及仓库内既有 `tools/*.ps1`。
  - 不顺手修复范围外历史问题（发现的问题仅记录到交付汇报中）。
  - 不改动主工作区、不覆盖安装本机 `pocketAI.exe`、不结束用户正在运行的 `pocketAI.exe`、不合并 `main`、不推送远程。

### 需求追踪（`FR` / `TR`）

| 编号 | 可观察要求 | 决策条款 | 验收谓词 |
|---|---|---|---|
| `FR-1` | 所有拆分后的模块文件 ≤ 800 行，`lib.rs` < 500 行 | 第 2 节目标模块布局与 3 处有界微调 | 逐文件行数统计 100% 满足上限 |
| `FR-2` | 纯搬家、零逻辑改动，既有功能与视觉不回退 | 仅搬移代码与调整 `mod`/`use`/`pub(crate)`；逐模块独立 commit | `cargo clippy --all-targets -- -D warnings` 0 告警；`cargo test` 全过；第 4 节 PID 级隔离 PowerShell 5 回归脚本全过；浅/深色本地页面（`settings`/`about`/`feedback`）与主窗本地壳层（顶栏/圆角/边框/主题色）与拆分前无差异 |
| `FR-3` | 对外契约与全局状态完全一致 | 保持 87 个命令名、窗口 label、事件名、14 个 `static` 名称与初值逐字不变 | 拆分前后命令清单、事件名清单、`static` 清单集合对称差集为 0 |
| `TR-1` | 5 项高危防坑机制与跨平台条件编译原样保留 | 第 3 节防坑核对清单与条件 `use` / `#[cfg_attr]` 规范 | 独立子智能体 `code-review` 逐项审查通过，并明示 macOS 分支静态审计结论与未编译风险边界 |
| `TR-2` | 提供后续智能体导航入口并具备无损回滚路径 | `README.md` 后端模块地图 + 隔离 worktree + 第 5 节回滚命令 | `README.md` 准确反映模块与全局状态位置；主工作区与已安装版本零污染 |

---

## 2. 当前架构证据与目标模块结构

### 2.1 检查时代码身份

- 仓库：`E:\desktop\AI\11_Products\lab\pocketAI-v2`
- 基线分支与提交：`main` @ `a920ea09562da3716d81d6a523228e6925c4334f`
- 隔离施工工作树：`E:\desktop\AI\11_Products\lab\pocketAI-v2.worktrees\refactor-split-lib`（分支 `refactor/split-lib`，同盘符上一级并列目录）
- 当前 `src-tauri/src/lib.rs`：6,237 行，87 个 `#[tauri::command]`，14 个 `static`。

### 2.2 针对超 800 行区段的三处有界微调

对照任务原目标结构表，实测 `a920ea0` 的 `lib.rs` 现有分段存在 3 处超过 800 行 / 500 行限制，按职责边界做最小微调：

1. **原 `layout` 段（L974–L1800，827 行 > 800）**：拆为 `layout.rs`（窗口布局几何、挂起调度、`BoundsSave` 与 `WindowTasks` 队列，~530 行）+ `client_views.rs`（`site-*` / `sidecar-*` 子 WebView 懒创建、切换与恢复，~405 行）。
2. **原 `Local Bridge Handlers` 段（L2223–L3649，1,427 行 > 800）**：历史提交在桥接处理器后连续追加了划词浮窗 `quickbar`、桌面悬浮球 `orb`（含 125Hz Win32 拖拽与跨屏记忆）以及设置/反馈伴生窗状态机。按职责拆为 `bridge_handlers.rs`（~445 行）+ `overlays.rs`（~755–780 行；若实写接近 800 行则按职责自然再分为 `quickbar.rs` ~200 行 + `orb.rs` ~550 行）+ `companion_windows.rs`（~515 行，含 `show_main`/`hide_main`/`toggle_main`、`build_main_window` 与 `SETTINGS_*`/`open_feedback`；采用 `companion_windows.rs` 而非 `windows.rs` 以避免遮蔽外部 Win32 crate `windows`）。
3. **原 `run` + 内联 `mod tests`（L5366–L6237，872 行 > 500）**：抽离 `tray.rs`（~115 行）与 `companion_windows::build_main_window`（~134 行），并将底部 328 行 `#[cfg(test)] mod tests` 参照既有 `#[cfg(test)] mod perf_tests;` 原样外置为 `src-tauri/src/tests.rs`，使 `lib.rs` 稳定落在 **~425–445 行（< 500 行）**。

### 2.3 目标模块布局与全局状态归属

| 目标文件（`src-tauri/src/`） | 核心职责 | 关键全局 `static`（共 14 个） | 预估行数 | 上限 |
|---|---|---|---:|---|
| `inject_scripts.rs` | `WIN_FRAME_INIT_JS`、`site_corner_clip_script`（在 `lib.rs` 以 `#[cfg(windows)] mod inject_scripts;` 引入，保留注入 JS 原文） | 无 | ~185 | ≤ 800 |
| `settings_store.rs` | `Settings`/`SettingsView`/`SelectionState`/`QuickbarState`/`OrbInitPayload`、悬浮球几何与多屏选择纯函数、排除应用与托盘文案纯函数、UTF-8 BOM 剥离读写、`SettingsWriter`、`theme_of`/`surface_color_for`/`sync_window_bg` | 无 | ~620 | ≤ 800 |
| `hotkeys.rs` | `unregister_all_hotkeys`、`register_all_hotkeys`、`resume_paused_hotkeys` | 无 | ~75 | ≤ 800 |
| `layout.rs` | 窗口尺寸常量与 `outer_size_for_card`、`ClientRuntime`/`RuntimeCache`、`layout`、焦点与挂起调度、`BoundsSave`、`WindowTasks`/`post_window_task`/`on_window_thread` | `ACTION_BAR_OPEN`、`ACTIVE_SIDECAR`、`MAIN_MAXIMIZED`、`PROGRAMMATIC_RESIZE_GEN`、`VISIBILITY_GEN`、`FOCUS_GEN`（6 个） | ~530 | ≤ 800 |
| `client_views.rs` | `reconcile_view`、`activate_client`、`show_client`、`hide_all_sidecars`、`show_sidecar` | 无 | ~405 | ≤ 800 |
| `actionbar.rs` | `emit_selection_ui`、`close_actionbar_internal`、`trigger_capture_selection`、`present_selection`、`apply_selection_action_inner` | 无 | ~380 | ≤ 800 |
| `tray.rs` | `setup_tray`：系统托盘菜单构造与左键/菜单事件分发 | 无 | ~115 | ≤ 800 |
| `bridge_handlers.rs` | `handle_bridge_ask`、`open_predict_window_inner`、`run_web_query`、`dispatch_bridge_uri`、`TauriBridgeHandler` | 无 | ~445 | ≤ 800 |
| `overlays.rs` | `quickbar` 与 `orb` 窗口创建/定位/显隐、125Hz Win32 拖拽贴边、多屏回落、`SelectionPopupState`、`sync_selection_popup_runtime(_inner)`、`sync_floating_orb_runtime`（若接近 800 行可按职责拆为 `quickbar.rs` + `orb.rs`） | `QUICKBAR_PROGRAMMATIC_MOVE`、`ORB_DRAGGING`、`ORB_DRAG_GEN`（3 个） | ~760 | ≤ 800 |
| `companion_windows.rs` | `show_main(_now)`、`main_is_open`、`dismiss_companion_windows`、`is_any_app_window_foreground`、`hide_main`、`toggle_main`、`build_main_window`、设置窗预热/驻留/揭示状态机与 `open_feedback` | `SETTINGS_PAINTED`、`SETTINGS_READY`、`SETTINGS_WANT_SHOW`、`SETTINGS_REVEALED`、`SETTINGS_PENDING_SECTION`（5 个） | ~515 | ≤ 800 |
| `commands/mod.rs` | 子模块声明：`actions`、`client`、`misc`、`overlays`、`settings`、`update`、`window` | 无 | ~10 | ≤ 800 |
| `commands/settings.rs` | 设置、主题、缩放、不透明度、排除应用、自启、热键与 `settings_painted`/`settings_ready`/`prewarm_settings`/`reset_all_settings`（26 个命令） | 无 | ~585 | ≤ 800 |
| `commands/overlays.rs` | `reset_floating_orb_position`、`orb_*` 与 `quickbar_*` 全部命令（19 个命令） | 无 | ~520 | ≤ 800 |
| `commands/client.rs` | 客户端切换/刷新、独立槽退出/重置与本地桥接/Ollama 命令（11 个命令） | 无 | ~155 | ≤ 800 |
| `commands/actions.rs` | 动作栏显隐/切换/复制/导入与内置/自定义动作 CRUD（11 个命令） | 无 | ~230 | ≤ 800 |
| `commands/window.rs` | 置顶、最小化、拖拽、缩放、最大化、关闭与打开设置/反馈窗口（10 个命令） | 无 | ~155 | ≤ 800 |
| `commands/update.rs` | 更新缓存、检查更新、下载安装、自动检查开关与脱敏诊断（5 个命令） | 无 | ~130 | ≤ 800 |
| `commands/misc.rs` | `FeedbackMeta`、意见反馈提交、外链、配置目录与退出（5 个命令） | 无 | ~105 | ≤ 800 |
| `tests.rs` | 原 `lib.rs` 底部 `#[cfg(test)] mod tests` 全部单测外置（与 `perf_tests.rs` 并列） | 无 | ~340 | ≤ 800 |
| `lib.rs` | `mod` 声明、`lock<T>`、`AppState`、`run()`（单实例插件第一顺位 + 全局快捷键插件 + `generate_handler!` + setup 编排 + `RunEvent`）及 `#[cfg(test)]` 重导出 | 无（全部归位至所属职责模块） | ~435 | < 500 |

### 2.4 备选方案、取舍与 `perf_tests.rs` 零改动兼容契约

- **备选方案**：完全按 10 文件粗拆（不拆出 `client_views.rs`、`overlays.rs`、`commands/overlays.rs`、`tests.rs`）。
  - **否决理由**：`layout.rs`（> 830 行）、`companion_windows.rs`/`bridge_handlers.rs`（> 1,100 行）与 `lib.rs`（> 500 行）均违反“单文件 ≤ 800 行、`lib.rs` < 500 行”硬指标。
- **采用方案**：以上 19 个新文件 + `lib.rs`，保持清晰职责边界与零逻辑改动。
- **`perf_tests.rs` 与 `tests.rs` 零改动兼容契约**：
  - `src-tauri/src/perf_tests.rs` 通过 `use super::*;` 直接访问 `SettingsWriter` 的字段 `writer.io`、`writer.pending`，以及 `BoundsSave::{schedule, poll}`、`Settings`、`load_settings_from_path`、`save_settings_to_path`、`lock`、`#[cfg(windows)] site_corner_clip_script` 和标准/三方项（`fs`、`PathBuf`、`Duration`、`Arc`、`Mutex`、`json`、`Shortcut`）。
  - 因此搬迁时明确约定：
    1. `settings_store::SettingsWriter` 的 `path`、`pending`、`scheduled`、`io` 字段及 `new`/`enqueue`/`flush` 方法均声明为 `pub(crate)`；
    2. `layout::BoundsSave` 的 `deadline`、`manual_resize` 字段及 `schedule`/`poll` 方法均声明为 `pub(crate)`；
    3. `lib.rs` 仅在 `#[cfg(test)]` 下精确重导出 `perf_tests.rs` 与 `tests.rs` 所需符号（含 `#[cfg(all(test, windows))] use inject_scripts::site_corner_clip_script;`、`#[cfg(test)] use std::{fs, path::PathBuf};`、`#[cfg(test)] use serde_json::json;` 等），既保证 `perf_tests.rs` **零改动**，又保证非测试与测试双目标 `cargo clippy --all-targets -- -D warnings` 均零 `unused_imports` 告警。

---

## 3. 硬性约束与必保防坑清单

1. **禁止改动的契约**：87 个 Tauri 命令名、全部窗口 label（`main`/`settings`/`feedback`/`quickbar`/`orb`/`ui`/`site-*`/`sidecar-*`/`bridge-predict-*`）、全部 `emit_to`/`listen` 事件名（21 个）、14 个 `static` 语义与初值、全部常量与 JS 注入脚本文本、`Cargo.toml` 的 `[profile.release]`。
2. **Tauri 2 子模块命令可见性**：`pub(crate) mod commands;` 与各领域子模块均为 `pub(crate)`，每个 `#[tauri::command]` 函数均为 `pub(crate)`，并在 `lib.rs` 的 `tauri::generate_handler![commands::<domain>::<cmd>, ...]` 中以完整路径注册。
3. **5 项必须原样保留的历史防坑点**：
   - **Windows 异步建窗（不得在事件循环线程创建）**：原样保留 `open_settings`、`prewarm_settings`、`open_feedback` 中的 `tauri::async_runtime::spawn`，并同时核对 `open_predict_window_inner`、`ensure_quickbar_window`、`ensure_orb_window` 均维持异步建窗语义。
   - **WebView2 `WebMessageReceived` 重入死锁修复**：原样保留 `layout::post_window_task` 经 Tokio 异步跳回 `run_on_main_thread`（绝不栈内同步 `drain_window_tasks`）。
   - **单实例插件顺位**：`tauri_plugin_single_instance::init` 保持 `tauri::Builder::default()` 第一个 `.plugin(...)`。
   - **挂起/恢复与生成代号守卫**：原样保留 `memory.rs` 中 `TrySuspend` 前先 `SetIsVisible(false)`、`Resume` 后再 `SetIsVisible(true)`，并核对跨模块调用链（`layout.rs`、`client_views.rs`、`companion_windows.rs::show_main_now`、`bridge_handlers.rs::run_web_query`、`commands/settings.rs::set_suspend_in_background`）对 `VISIBILITY_GEN` 与 `memory::resume` / `try_suspend` 的读写完全等价。
   - **跨平台条件编译与 lint 护栏**：原样保留全部 `#[cfg(windows)]`、`#[cfg(target_os = "windows")]`、`#[cfg(target_os = "macos")]`、`#[cfg(not(windows))]`、`#[cfg(not(target_os = "macos"))]`、`#[cfg(all(not(target_os = "macos"), not(windows)))]`、`#[cfg(not(any(windows, target_os = "macos")))]` 分支，以及既有 7 处跨平台 `#[cfg_attr(..., allow(dead_code))]` / `#[cfg_attr(not(windows), allow(unused_mut))]` 属性；`inject_scripts` 模块在 `lib.rs` 声明为 `#[cfg(windows)] mod inject_scripts;`，避免非 Windows 目标产生未使用模块/导入告警。

---

## 4. 实施顺序、隔离测试合同与交叉审查

### 4.1 隔离构建与不杀主进程回归合同（复用 `tools/check-performance.ps1:L30` 隔离模式）

由于仓库内既有 `tools/capture-windows.ps1`、`tools/test-hotkey-toggle.ps1`、`tools/test-hotkey-recorder.ps1` 均硬编码了 `Stop-Process -Name pocketAI, pocketai-v2 -Force`，且 `tools/measure-open-time.ps1` 按窗口标题 `FindWindowW` 查找未按 PID 过滤，直接运行会违反“不结束用户正在运行的 `pocketAI.exe`”硬约束；同时 Windows `RegisterHotKey` 为会话级独占，用户运行中的 `pocketAI.exe` 已占用 `Ctrl+Space`。本 ADR 明确测试合同如下：

1. **隔离构建（严禁修改 `tauri.conf.json`）**：
   - 复用 `tools/check-performance.ps1:L30` 机制，通过 CLI 覆盖构建隔离单实例标识二进制：
     `pnpm tauri build --no-bundle --config '{"identifier":"local.pocketsplit.verify20270102"}'`
   - 拆分前将生成的 `src-tauri\target\release\pocketai-v2.exe` 拷贝至 `%TEMP%\pocketsplit-bin\pocketsplit-baseline.exe`；拆分后拷贝至 `%TEMP%\pocketsplit-bin\pocketsplit-split.exe`。
   - **全部回归完成后**，必须重新运行无 `--config` 覆盖的标准命令 `pnpm tauri build --no-bundle`，确保工作树中最终留存的 `src-tauri\target\release\pocketai-v2.exe` 为正宗 `cloud.doitbenai.pocketai` 生产构建，且不残留临时副本。
2. **仓库外 PID 级 PowerShell 5（`powershell`）回归脚本**：
   - 将仅终止自身 `$proc.Id`、所有窗口查找按 `[uint32]$proc.Id` 过滤、使用临时 `POCKETAI_CONFIG_DIR` 的安全回归脚本置于会话 `scratch\` 目录（不进入 Git 仓库，不改 `tools\*.ps1`）。
   - **截图对比（浅/深色）**：用 `powershell` 运行安全版截图脚本采集 `baseline-light/dark` 与 `split-light/dark`（`main`/`settings`/`about`/`feedback` 共 8 组）；对纯本地窗口（`settings`/`about`/`feedback`）做逐像素比对（误差率须为 0%），对 `main` 核对本地壳层（顶栏、圆角、边框与主题底色，排除外部网站 `site-deepseek` 动态网络内容）并人工目视复核。
   - **热键切换与伴生窗隐藏、热键录制与打开耗时**：因用户 `pocketAI.exe` 正在运行并占用 `Ctrl+Space`，隔离配置使用不冲突的测试热键（`Ctrl+Alt+F11` / `Ctrl+Alt+F12` / `Ctrl+Shift+F9` → `Ctrl+Alt+F9` / `Ctrl+Alt+K`）实测唤起/收起、设置伴生窗联动隐藏、6 场景热键录制与冷开/预热打开耗时；**严禁向 `Ctrl+Space` 发送会触发用户实机窗口的全局按键**，并在回归前后校验用户 `pocketAI.exe` 原 PID 存活不变。
   - 如本机 Python/Playwright 依赖齐全，可补充运行 `tools/check-performance.ps1 -Starts 3`（其在私有非输入桌面运行，零干扰用户桌面）。

### 4.2 分步实施与交叉审查流程

1. **拆分前基线**：导出 87 命令 / 21 事件 / 14 `static` 基线清单；通过 `clippy -D warnings`、`cargo test`（58/58）、隔离构建与 8 张基线截图。
2. **12 步逐模块提交 + README 更新**：按 `inject_scripts` → `settings_store` → `hotkeys` → `layout` → `client_views` → `actionbar` → `tray` → `bridge_handlers` → `overlays` → `companion_windows` → `commands/*` → `tests.rs` 顺序每次只拆一块，每步跑通 `cargo clippy --all-targets -- -D warnings` 与 `cargo test` 后单独 `commit`（格式 `refactor(split): move <区段> into <文件>`）；最后更新 `README.md` 后端模块地图并提交。
3. **收尾验证与独立交叉审查**：
   - 执行 4.1 全部回归与标准 `pnpm tauri build --no-bundle`；
   - 自动比对拆分前后命令（87）、事件（21）、`static`（14）三项集合对称差集为 0，核查全部文件 ≤ 800 行且 `lib.rs` < 500 行；
   - 委派独立只读子智能体执行完整 `code-review` 交叉审查（核对零逻辑改动、第 3 节 5 项防坑点与 macOS `#[cfg]` 静态符号/导入可达性）。

---

## 5. 回滚方式

- **单步回滚**：在 `E:\desktop\AI\11_Products\lab\pocketAI-v2.worktrees\refactor-split-lib` 内 `git revert <commit>` 或 `git reset --hard <prev-commit>`。
- **整批放弃回滚**：主工作区 `main` 全程零改动，直接执行：
  ```powershell
  git -C "E:\desktop\AI\11_Products\lab\pocketAI-v2" worktree remove "E:\desktop\AI\11_Products\lab\pocketAI-v2.worktrees\refactor-split-lib"
  git -C "E:\desktop\AI\11_Products\lab\pocketAI-v2" branch -D refactor/split-lib
  ```

---

## 6. 审查与开放事项

- **独立方案审查记录**：`docs/adr/0001-split-lib-rs.review.md`（由独立只读子智能体按 `adr-review` 复算 SHA-256 指纹审查并登记结论）。
- **已知验证边界**：
  1. 本机为 Windows 环境，无法编译 macOS 目标；所有 `#[cfg(target_os = "macos")]` 分支通过源码级静态导入与符号交叉审查核对，最终需在 GitHub Actions CI 或 macOS 实机补齐编译验证。
  2. 为严格遵守“不结束用户正在运行的 `pocketAI.exe`”，隔离回归中热键切换与录键使用非冲突测试热键（`Ctrl+Alt+F11` / `Ctrl+Alt+F9` 等）而非已被用户进程占用的 `Ctrl+Space`，该验证边界将在最终交付汇报中明确标出。
