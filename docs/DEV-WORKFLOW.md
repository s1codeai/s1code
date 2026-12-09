# 开发流程

> 一页说清楚每天怎么开发。细节与全部命令见 [DEVELOPMENT.md](./DEVELOPMENT.md)。

## 一句话

日常只用 `./scripts/dev.sh`：每个 worktree 一个常驻的 Web 预览，固定地址，改代码自动生效，不构建 macOS app。

## 每天怎么用

| 我要 | 做什么 |
| :--- | :--- |
| 打开预览 | `./scripts/dev.sh`，浏览器打开它打印的地址。再跑一次也只会返回同一个地址 |
| 改界面（TSX） | 保存即刷新 |
| 改 Daemon（`crates/` 下的 Rust） | 自动重新编译并重启 Daemon，页面自动重连；编译失败时旧 Daemon 继续服务，错误在 `./scripts/dev.sh status` |
| 看日志 | `./scripts/dev.sh logs -f` |
| 停掉 | `./scripts/dev.sh stop` |
| 数据清零重来 | `./scripts/dev.sh reset` |
| 看所有 worktree 的预览 | `./scripts/dev.sh ls` |
| 清理已删除 worktree 的残留 | `./scripts/dev.sh prune` |

预览里选 Fake Agent 和一个场景就能免费跑对话；本机装了的 Claude、Codex、agy 也在列表里。

## 测试

| 范围 | 命令 |
| :--- | :--- |
| Rust 逻辑 | `cargo test -p <crate>` |
| 界面（无头，中英文） | `cargo xtask test-app app/App.test.tsx` |
| 浏览器回归 | `npm --prefix tests/web test` |
| 静态检查 | `cargo xtask lint` |
| 全量 | 交给 PR 的 CI，本地不跑 |

## 开发版与正式版

| | 开发版（debug） | 正式版 | Demo 版 |
| :--- | :--- | :--- | :--- |
| 怎么来 | `./scripts/dev.sh`、`cargo build`、`nsh run` | `./scripts/package-macos.sh` | `./scripts/package-macos.sh --with-fake` |
| 数据目录 | `dev.sh`：`<worktree>/.s1dev/home`；其余默认 `~/.s1code-dev` | `~/.s1code` | `~/.s1code-demo` |
| Daemon | `target/debug/s1-daemon` | 打包在 app 里 | 打包在 app 里 |
| 网络 | 回环端口 `18000`–`18999`，按 worktree 固定 | 只有本机 socket | 只有本机 socket |

- 开发版代码永远打不开正式版的数据和 socket，不会动到你真实的对话。
- 你在 `8790` 上跑的 `nsh run` 属于开发版，现在默认用 `~/.s1code-dev`，不再连 `~/.s1code`。

## 什么时候才构建 macOS app

只在你明确要求时：

- `./scripts/native.sh <port>`：检查原生窗口、焦点、快捷键、输入法。
- `./scripts/package-macos.sh [--arch arm64|x86_64|universal] [--dmg] [--notarize]`：打正式包，`--dmg` 生成安装包，`--notarize` 用 Developer ID 签名并提交 Apple 公证与装订。

## Worktree

- 每个 worktree 一个预览、一个固定端口、一份数据（`.s1dev/`，不进 Git），互不干扰。
- 仓库根目录的 `t3.json` 给 T3 Code 用：新建 worktree 时自动跑 `scripts/setup-worktree.sh`（检查工具链、预取依赖、登记端口，不编译）；`Dev` 与 `Stop Dev` 两个按钮对应 `./scripts/dev.sh` 和 `./scripts/dev.sh stop`。
- 删掉 worktree 后，它的预览 30 秒内自己退出。
- 编译产物仍是每个 worktree 各一份；磁盘清理见 [DEVELOPMENT.md](./DEVELOPMENT.md) §8。

## 出问题

| 现象 | 处理 |
| :--- | :--- |
| 提示端口被别的程序占用 | 用 `lsof -nP -iTCP:<端口> -sTCP:LISTEN` 查是谁，停掉它再跑 |
| 页面没更新 | 刷新浏览器；还不行就 `./scripts/dev.sh restart` |
| 改了 `locales/app.yml` 没刷新 | NSH 的限制：随便保存一个 TSX 文件，或 `./scripts/dev.sh restart` |
| 日志里出现另一个 `open in a browser` 地址 | 那是 NSH 的内部端口，连不上 Daemon，忽略它 |


## 发布

`release.yml` 在推送 `vX.Y.Z` 标签时发布稳定版（标签必须等于 `Cargo.toml` 的工作区版本），在默认分支每日定时或手动触发时发布 `X.Y.Z-nightly.YYYYMMDD.N` 预发行版；定时触发时若自上一个夜间版以来没有新提交则跳过，发布后只保留最近三个夜间版。发布不重跑测试：开始构建前等待这个提交在 `ci.yml` 上的运行，没有成功的就不发。

每个版本的产物：

- `s1code-macos-arm64.dmg`、`s1code-macos-x64.dmg`：Apple 芯片与 Intel 各一个经 Developer ID 签名与 Apple 公证装订的安装包，在两台 macOS runner 上并行由 `./scripts/package-macos.sh --arch arm64|x86_64 --dmg --notarize` 生成。最新稳定版的固定下载地址是 `https://github.com/s1codeai/s1code/releases/latest/download/<文件名>`。
- `s1-daemon-linux-x64.tar.gz`、`s1-daemon-linux-arm64.tar.gz`、`s1-daemon-macos-arm64.tar.gz`、`s1-daemon-macos-x64.tar.gz`：无头 Daemon，只含二进制，给远端机器安装与自更新用（更新器按 `release.rs` 的 `asset_for` 拼文件名）。Linux 为静态 `musl` 链接，macOS 二进制使用同一 Developer ID 签名。
- `SHA256SUMS` 与 `SHA256SUMS.sig`：覆盖以上全部文件。

稳定版用 fat LTO 加 `codegen-units = 1`，体积最小；夜间版用 thin LTO 加并行代码生成，构建更快、体积略大。发布产物从不包含 Fake Agent（打包脚本与工作流都会检查二进制），也不包含 Web 静态资源：Web 只服务开发环境。

在 `s1codeai/s1code` 的 GitHub Actions 中配置以下值后才能发布：

- Secret `S1_RELEASE_SIGNING_KEY` 保存专用于发布的 Ed25519 私钥，格式为未加密的 PKCS#8 PEM。
- Variable `S1_RELEASE_PUBLIC_KEY` 保存对应的原始 32 字节公钥，编码为 64 位小写十六进制。工作流在编译时把公钥嵌入二进制，并在签名之前核对密钥是否匹配。
- 允许发布 job 的 `GITHUB_TOKEN` 使用 `contents: write` 创建标签和 GitHub Release。

Apple 签名与公证（`release.yml` 必需，缺任何一项直接失败）：

| Secret | 内容 |
| :--- | :--- |
| `APPLE_DEVELOPER_ID_P12` | Developer ID Application 证书与私钥导出的传统 PKCS#12 `.p12`，base64 编码 |
| `APPLE_DEVELOPER_ID_P12_PASSWORD` | `.p12` 的密码 |
| `APPLE_SIGNING_IDENTITY` | 签名身份全名，如 `Developer ID Application: … (TEAMID)` |
| `APPLE_ID`、`APPLE_TEAM_ID`、`APPLE_APP_PASSWORD` | `notarytool` 的 Apple ID、团队 ID 与 App 专用密码 |

本机试装：`./scripts/package-macos.sh --dmg` 在 `target/macos/` 生成本机架构的 DMG，与发布的同名文件一致；加 `--notarize` 自动使用钥匙串里的 Developer ID 与 `s1code-notary`（可用 `S1_NOTARY_PROFILE` 覆盖）完成签名、公证、装订与 `spctl` 校验。打开 DMG 把 `s1code` 拖进「应用程序」即可，正式版用 `~/.s1code`。

`SHA256SUMS.sig` 是对 `SHA256SUMS` 的 64 字节二进制 Ed25519 签名。已有主机信任安装时嵌入的公钥。轮换签名密钥需要先让主机获得信任新公钥的版本。服务主机首次启用自更新时，用签名发布归档中的二进制运行 `service install`。
