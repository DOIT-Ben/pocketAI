# 签名更新源运维

更新协议见 [ADR-0007](../adr/0007-signed-static-updates.md)。清单和版本包由现有 HK 主机提供。包位于 `/reflex/updates/releases/<version>/`。

| 清单 | 用途 |
| --- | --- |
| `/reflex/updates/stable.json` | DeepSeek-Reflex v1.1.2 获取兼容版 v1.1.4。 |
| `/reflex/updates/stable-pocketai.json` | 兼容版和 pocketAI 获取正式更新。 |

客户端内置 RSA2048 公钥，对原始 payload 做 SHA256/PKCS1 验签。私钥只在发布者本机 `%LOCALAPPDATA%/DeepSeek-Reflex/publishing/`，当前用户和 SYSTEM 专属 ACL；不得上传 HK、GitHub、安装包或日志。保管私钥与其受控备份；丢失或泄漏需更换客户端内置公钥并人工引导更新。清单签名不等于 Windows Authenticode 代码签名。

## 发布及续期

在项目根目录 PowerShell 7 执行。先构建新的唯一版本；不要用同一版本重打包：

```powershell
./packaging/build-release.ps1 -Offline -OutputDirectory <发行目录>
./packaging/sign-update-feed.ps1 -ZipPath <已验证ZIP> -OutputDirectory <新的签名输出目录>
./packaging/publish-update-feed.ps1 -SignedDirectory <签名输出目录>
./packaging/sign-update-feed.ps1 -Status
```

签名脚本校验包文件和摘要。发布脚本用客户端公钥核对签名与收据。服务器在锁内先发布不可变版本包，再原子替换对应清单，拒绝降级、同版不同摘要和过旧续签。GitHub Release 与应用内更新同步发布。HK 最多公开提供六个版本，包含两条当前清单所引用的包，其余按版本从新到旧保留。发版时自动腾出空间，低版本包原样移到 `/opt/reflex-updates/retired/` 供恢复。旧清单备份继续用于核对。已归档版本的 HK 下载地址随之下线。

首次更名时，先发布并用实际客户端验证 pocketAI 正式包和新清单，再发布兼容包及旧清单。兼容版从 Git `v1.1.4` 对应源码构建，使用该版本的签名脚本，然后用当前版本的 `publish-update-feed.ps1 -LegacyBridge` 发布。保持两个通道的已发包和签名有效，直到结束对 v1.1.2 的应用内迁移支持。

签名时从 `docs/releases/<包内版本>.md` 读取该版本的更新说明，客户端会显示同一段文字。缺少说明文件的历史版本显示产品名和版本号。

清单最长有效30天。**负责人：项目维护者或明确受托的发布执行者；每14天续期一次，最迟到期前7天。** 续期使用相同已发布ZIP和原私钥重新执行签名及发布命令，必须保持版本和包摘要，签发时间须递增。无需重打安装包。脚本 `-Status` 返回到期日期，不足7天以非零状态提示维护；客户端也会提示。状态脚本读出的远程字段不代替客户端签名验证。

每次发布或续期后，从最新签名收据的签发时间起计算下一次人工续期时间，并用 `-Status` 核对线上到期日期。

清单过期时续签同版同包即可恢复。客户端分别记住对应入口已见过的最高版本及同版本摘要。线上修复使用更高版本。

若本机 PowerShell 的环境代理出现 TLS EOF，先核对网络；本轮客户端 .NET Framework 路径已真实通过。仅在确认直连可达时，可对这一次状态诊断指定 `Invoke-RestMethod -NoProxy`（例如在独立 PowerShell 进程中设置对应的默认参数），不要修改系统或持久环境代理。状态查询失败必须如实报错，不能据此关闭清单验签。

## HK 路由与恢复

路由由 `/etc/nginx/reflex-updates.conf` 提供。更新已有片段时，向 `server/reflex-updates/install-route.py` 传入 `--expected-snippet-sha256` 和本次待部署片段的 `--source`。脚本备份现有片段，原子替换，经 `nginx -t` 通过后平滑重载。失败时恢复已有片段并重新校验，根代理和反馈配置继续沿用。

静态根 `/var/www/reflex-updates/`；只开放清单与版本包，禁止目录列表，任务暂存和发布脚本不可通过 HTTP 访问。保留原 stable 备份用于核对，但不要向有高水位客户端发布较旧版本；应修复原包或使用更高的新版本。回滚路由必须使用本次 `site-before-*` 精确备份，并检查根页与反馈 GET 状态与变更前一致。
