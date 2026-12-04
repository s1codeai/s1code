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
- `./scripts/package-macos.sh`：打正式包。

## Worktree

- 每个 worktree 一个预览、一个固定端口、一份数据（`.s1dev/`，不进 Git），互不干扰。
- 仓库根目录的 `t3.json` 给 T3 Code 用：新建 worktree 时自动跑 `scripts/setup-worktree.sh`（检查工具链、预取依赖、登记端口，不编译）；`Dev` 与 `Stop Dev` 两个按钮对应 `./scripts/dev.sh` 和 `./scripts/dev.sh stop`。
- 删掉 worktree 后，它的预览 30 秒内自己退出。
- 编译产物仍是每个 worktree 各一份；磁盘清理见 [DEVELOPMENT.md](./DEVELOPMENT.md) §2.2。

## 出问题

| 现象 | 处理 |
| :--- | :--- |
| 提示端口被别的程序占用 | 用 `lsof -nP -iTCP:<端口> -sTCP:LISTEN` 查是谁，停掉它再跑 |
| 页面没更新 | 刷新浏览器；还不行就 `./scripts/dev.sh restart` |
| 改了 `locales/app.yml` 没刷新 | NSH 的限制：随便保存一个 TSX 文件，或 `./scripts/dev.sh restart` |
| 日志里出现另一个 `open in a browser` 地址 | 那是 NSH 的内部端口，连不上 Daemon，忽略它 |
