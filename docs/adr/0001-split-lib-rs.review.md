# ADR-0001 独立方案审查记录

- **治理对象**：`docs/adr/0001-split-lib-rs.md`
- **受检代码身份**：`refactor/split-lib` @ `a920ea09562da3716d81d6a523228e6925c4334f`
- **当前实施门禁状态**：`READY_FOR_IMPLEMENTATION`（第 2 轮独立复审 `PASS`）

---

## 第 1 轮独立方案审查

- **日期**：`2027-01-02`
- **审查者**：独立只读子智能体 `ADR Architecture Reviewer`（`ca71a5f7-f0c8-44ef-b7fb-d5a1847bae50`）
- **受检输入指纹**：
  ```text
  ADR=docs/adr/0001-split-lib-rs.md@sha256:3827a507be4010e57b2d33251fb006f2b8a0209fa9ba8916e5d728cce9db5aa8
  PHASE=embedded-in-ADR
  TEST=embedded-in-ADR
  ```
- **第 1 轮快照留存**：会话工作区 `scratch/adr-round1.md`（SHA-256 与上一致）
- **结论**：`REQUEST_CHANGES`
- **意见与处置**：
  1. **[High] 隔离回归合同存在误杀/干扰用户运行中 `pocketAI.exe` 与 `Ctrl+Space` 冲突风险**：已修订 ADR 第 4.1 节与第 6 节，明确复用 `tools/check-performance.ps1:L30` 的 `--config '{"identifier":"..."}'` 隔离构建、使用仓库外 PID 级 PowerShell 5 脚本（仅 `Stop-Process -Id $proc.Id`）、采用非冲突测试热键并最后还原标准 `pnpm tauri build --no-bundle`。
  2. **[Medium] `perf_tests.rs` 零改动兼容缺少字段可见性与 `#[cfg(test)]` 重导出契约**：已修订 ADR 第 2.4 节，明确 `SettingsWriter::{path, pending, scheduled, io}` 与 `BoundsSave::{deadline, manual_resize, schedule, poll}` 提升为 `pub(crate)`，并在 `lib.rs` 仅通过 `#[cfg(test)] use` 重导出测试所需符号，确保双目标 `clippy -D warnings` 零告警。
  3. **[Medium] 送审前未建立独立审查记录文件**：已建立本文件 `docs/adr/0001-split-lib-rs.review.md` 记录跨轮指纹与处置。
  4. **可选建议**：一并采纳并写入修订稿（校准行数预估并预留 `overlays.rs` 拆缝、补全防坑 #1/#4 与全部 `#[cfg*]` / `#[cfg_attr]` 审计项、声明 `#[cfg(windows)] mod inject_scripts;`、细化 `main` 截图本地壳层 vs 外部动态网页对比口径）。

---

## 第 2 轮独立方案复审

- **日期**：`2027-01-02`
- **审查者**：独立只读子智能体 `ADR Architecture Reviewer`（`ca71a5f7-f0c8-44ef-b7fb-d5a1847bae50`）
- **受检输入指纹**：
  ```text
  ADR=docs/adr/0001-split-lib-rs.md@sha256:c243c3510bd972a02b802ccb754be23b225a25ed3c10a22933334db7d23c832a
  PHASE=embedded-in-ADR
  TEST=embedded-in-ADR
  ```
- **结论**：`PASS`
- **核验摘要**：第 1 轮 3 项必修项与可选建议全部闭合，第 1 轮快照与 R1→R2 差异核对吻合，无新增必修项。
- **非阻断实施提醒**：事件数比对保持同一扫描口径（`lib.rs` 内 20 个或 `src-tauri/src/` 全仓 21 个，前后对称差集为 0）；纯本地窗口截图对比在隔离配置设置 `auto_check_updates: false`（已配置）。
- **实施门禁核对值**：`ADR=docs/adr/0001-split-lib-rs.md@sha256:c243c3510bd972a02b802ccb754be23b225a25ed3c10a22933334db7d23c832a`（用户 `/goal` 明确授权直接实施，满足门禁进入实施阶段）。

---

## 实施期模块名机械同步记录

- **原因**：在 `lib.rs` 根模块声明 `mod windows;` 会遮蔽 `Cargo.toml` 外部 Win32 crate `windows`（导致 `use windows::Win32::...` 解析失败），故按任务目标表备选名采用 `companion_windows.rs`（原设计边界与约束零变化）。
- **同步前指纹（第 2 轮 PASS）**：`ADR=docs/adr/0001-split-lib-rs.md@sha256:c243c3510bd972a02b802ccb754be23b225a25ed3c10a22933334db7d23c832a`
- **同步后指纹**：`ADR=docs/adr/0001-split-lib-rs.md@sha256:8422413b8fa329d4fc9536ad1060857675901f666def17f36d8926d3b2875539`
