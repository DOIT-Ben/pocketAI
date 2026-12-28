# dsh-plugin-pocketai

DeepSeek Harness（`dsh` 0.2.x–0.4.x）/ DSH Desktop 原生 Cordis 插件。自动发现本机运行中的 `pocketAI` 桥接服务（零手动复制密钥、零 API Key），为 DSH 提供：

1. **Host 服务 `ctx.pocketaiBridge`**：遵循 DSH `cordis.patch.yml` Bundle 声明，向其他插件暴露 `ask()` / `complete()` / `health()`。
2. **同源 Web 代理路由 `/api/pocketai-bridge/*`**：通过标准 `ctx.webServer.register({ kind: 'prefix', path, handler })` 挂载，强制校验本机回环、`x-pocketai-dsh: 1` 请求头、同源 Origin 与 DSH `ctx.connection.requestRejection(req)` 签名 Cookie 围栏；桥接密钥仅留存在本机 Host 进程，浏览器端零泄漏。
3. **Client 端划词随手问 + 回合预测（`client.js`）**：按 DSH `window.__ModuleLoader__.load({ id: 'dsh-plugin-pocketai' })` 规范封装（零外部运行时依赖），支持：
   - 划选任意内容弹出极简悬浮条（`复制 | ✦ 随手问 / 翻译 / 解释 / 总结 / 润色` + 上下文开关 + 一键模型下拉 + `↗ 小窗`），支持原地浮卡快答、卡内「继续追问…」与「↗ 在 pocketAI 继续聊」原会话接力，也可直接送入 `pocketAI` **独立对话槽**，绝不污染 DSH 主对话；
   - 回合结束或点击右下角 `✦ 预测下一步` 弹出 3 条候选追问，点击填入 DSH 输入框，`Shift+点击` 直接送入 `pocketAI` 独立槽，并支持 `↗ 网页深测`。

## 安装到 DSH / DSH Desktop

确保本机已启动 `pocketAI`，然后执行（将 `<pocketAI-repo>` 替换为本地仓库路径）：

```powershell
# 安装到 DSH Desktop 默认 profile（desktop）
dsh plugin --profile desktop add "link:<pocketAI-repo>/plugins/dsh-plugin-pocketai"

# 或安装到 DSH Web profile（web）
dsh plugin --profile web add "link:<pocketAI-repo>/plugins/dsh-plugin-pocketai"
```

重启 DSH Desktop / DSH Web 后，右下角出现绿点 `● ✦ 预测下一步` 即表示自动连通成功。

## 本地开发与测试

```powershell
# 编译 Host TypeScript 并跑单元测试
pnpm exec tsc -p plugins/dsh-plugin-pocketai/tsconfig.json
node --check plugins/dsh-plugin-pocketai/client.js
node --test plugins/dsh-plugin-pocketai/tests/plugin.test.mjs
```
