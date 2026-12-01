# s1code 开发说明

> 与 [ARCHITECTURE.md](./ARCHITECTURE.md) 配套，记录怎么构建、运行与测试当前代码。

## 1. 仓库现状

| 路径 | 状态 | 说明 |
| :--- | :--- | :--- |
| `crates/s1-wire` | 完成 | 帧格式：4 字节长度 + 版本 + 类型 + 会话号 + 载荷，上限 4 MB |
| `crates/s1-protocol` | 完成 | RPC 信封、错误码、op 定义、条目与事件、权限档位与本会话范围键 |
| `crates/s1-transport` | Local 完成 | `Connection` 收发 JSON 帧；`LocalListener` 绑定 Unix Socket（socket 0600；所在目录由它新建时设为 0700，已存在的目录不改） |
| `crates/s1-provider` | 完成 | `Provider` trait 与驱动事件、Agent 注册表、`shell_env`（照 T3 的 `fixPath` 读取登录 shell 的 `PATH` 等变量）、输出截断、行级 Diff、假驱动 `FakeProvider` |
| `crates/s1-claude` | 完成 | Claude Code 驱动，照 T3 v0.1.13：`/bin/sh` 看护脚本、stream-json、`can_use_tool` 审批、`--resume` 恢复 |
| `crates/s1-codex` | 完成 | Codex 驱动，照 T3 v0.1.13：共享 `codex app-server`、JSON-RPC、服务端审批请求、`thread/resume` 恢复 |
| `crates/s1-daemon` | M1 完成 | SQLite、事件流、线程运行时、权限、恢复（中断的轮次里未结束的条目标为已取消）、本地 socket 服务与调试命令行；先占住 socket 再做恢复，避免第二个实例误判 |
| `crates/s1-client-core` | M1 完成 | `ClientStore` 把快照与事件折叠成界面状态，`FrameChange` 报告「列表变了」还是「某个条目追加了文字」，合并多批时仍能区分；`replay.rs` 回放固定场景；`net`（feature）：`DaemonClient`、连接会话 `session`（拉起 Daemon、握手、订阅、按序转发、断线重连并补齐）、`launch`（找到并拉起 `s1-daemon`） |
| `app/` | M1 完成 | NSH mixed 工程：默认连接本机 Daemon；新对话页、打开工作区、对话页、Cursor 式左栏（工作区分组、悬停操作、右键菜单、`⌘K` 搜索）、审批停靠、连接状态、关窗不退出、审批系统通知；固定场景仍可用，见 §6 |
| `xtask` | 完成 | `check-comments`、`check-i18n`、`ci` |
| `spikes/` | 一次性 | Spike 的实验代码，不进 workspace |

## 2. 常用命令

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
./scripts/settings-shots.sh
cargo xtask check-comments
cargo xtask check-i18n
cargo xtask ci
```

## 3. 运行 Daemon

```sh
cargo build -p s1-daemon
S1_FAKE_AGENT=1 ./target/debug/s1-daemon serve
./target/debug/s1-daemon agents
./target/debug/s1-daemon chat --agent fake --approve session "Fix the failing parser test"
./target/debug/s1-daemon chat --agent claude --project ~/code/demo "Explain this repo in one sentence"
```

- `agents` 每行打印 id、状态（`ready` / `not_installed` / `unauthenticated`）、版本、名称。
- 数据目录默认 `~/.s1code/`，可用 `--home` 或环境变量 `S1_HOME` 改；数据库是其中的 `s1code.db`，socket 是 `run/daemon.sock`。macOS 的 socket 路径上限约 104 字节，数据目录不要放得太深，或用 `--socket` 指定短路径。
- 日志级别用 `S1_LOG` 控制，例如 `S1_LOG=s1_daemon=debug,s1_claude=debug,s1_codex=debug`。
- `S1_FAKE_AGENT=1` 时多注册一个 `fake` Agent（不联网的假驱动），调试命令行、联调脚本与演示用它，不消耗额度。它每轮结束时报告递增的上下文用量（上限 200k），可用来看输入框的上下文用量环。
- `chat` 是调试工具：创建或复用项目，新建 Thread，发送一条消息，按「动作代码 + 对象」逐行打印条目，一轮结束即退出。审批默认在终端里询问，`--approve once|session|deny` 可自动回答。
- 只支持 Claude Code 与 Codex，直接用本机安装的 `claude`、`codex`（照 T3 Code 的方式），Daemon 启动时从登录 shell 读取 `PATH` 来找它们，并检查版本与登录状态。登录用各自的 CLI 完成（`claude` 里 `/login`，`codex login`）。
- 可执行文件不在登录 shell 的 `PATH` 里时，在设置的 Agents 页填写路径（写入 `~/.s1code/settings.json`），或在 `~/.s1code/agents.toml` 里写绝对路径，见 ARCHITECTURE §9.1 与 [SETTINGS.md](./SETTINGS.md)。

## 4. 测试分层

| 层 | 位置 | 依赖 |
| :--- | :--- | :--- |
| 单元 | 各 crate 的 `#[cfg(test)]` | 无 |
| 端到端 | `crates/s1-daemon/tests/e2e.rs` | 内存 SQLite + `FakeProvider`，走真实的 server、engine、runtime 与 client |
| 驱动 | `crates/s1-claude/tests/fake_cli.rs`、`crates/s1-codex/tests/fake_app_server.rs` | python3 写的假 CLI / 假 app-server，覆盖启动、流式、审批、打断、关闭与进程退出 |
| 运行时审批 | `crates/s1-daemon/tests/native.rs` | 脚本化的假驱动走真实的 server、engine 与 runtime：审批路由、本会话允许（前缀与按类别）、拒绝 |
| 真实 Agent | `cargo test -p s1-claude --test live -- --ignored`、`cargo test -p s1-codex --test live_codex -- --ignored` | 本机已登录的 `claude` / `codex`，各发一条极短的消息（会消耗额度，不进 CI） |
| 连接会话 | `crates/s1-daemon/tests/session.rs` | 临时目录里的真实 socket 与 SQLite；客户端会话连上后，中途结束 Daemon 再启动，断言重连、补齐、审批过期、中断提示与排队消息 |
| 客户端联调 | `scripts/live-e2e.sh` | 隔离的数据目录 + 假 Agent；无头运行真实 `App.tsx`：恢复已有 Thread、新建 Thread、审批、允许、强杀 Daemon 后由客户端拉起并恢复 |
| 手动冒烟 | `s1-daemon serve` + `chat` | `fake` 或本机的 `claude` / `codex` |

重新生成客户端固定场景（录完要把 `s1-client-core` 里 `approval_seed` 的项目 id 改成新录的值）：

```sh
cargo test -p s1-daemon --test e2e record_client_fixture -- --include-ignored
```

## 5. 已知问题

- Agent 默认继承用户本机的 `~/.claude`、`~/.codex` 配置（已定）。rtk 这类 hook 会把命令改写成 `rtk grep …` / `rtk read …`，Claude 会因此对本来免询问的只读命令发起审批；Daemon 先剥掉代理再判断，把它们识别为读或搜并自动放行，用户无感知。`S1_LOG=permission=info` 可以看到每次自动放行。
- 原生驱动与 T3 的差异（都是 T3 产品自有的功能或我们暂时没有对应界面）：不注入 T3 自己的 MCP 工具与系统提示；Claude 的 `AskUserQuestion` 与 Codex 的 `requestUserInput` 还没有提问界面，前者被拒绝、后者回答空；Claude 的 `ExitPlanMode` 被拒绝；Codex 打断后 10 秒没结束就按已取消处理，不提供「强制停止」。完整清单见两个 crate 的实现说明（提交信息）。
- 消息与思考按 75 ms 合并落盘，工具输出按 250 ms 合并；长时间运行的命令输出只保留头 8 KB、尾 24 KB，完整内容落盘到 `~/.s1code/artifacts/` 尚未实现。
- `--dev-ws`（Web 目标连接真实 Daemon）尚未实现，Web 目标只用固定场景。
- 客户端拉起的 Daemon 独立于应用进程：退出应用后它继续运行，任务不受影响。要停掉它：`pkill -f "s1-daemon --home $HOME/.s1code"`。
- 从 Finder 或 Dock 启动的 macOS 应用拿到的 `PATH` 很短，Daemon 可能找不到 `PATH` 里的 Agent 适配器；打包（M4）前用 `nsh run` 从终端启动，或在 `agents.toml` 里写绝对路径。
- 系统通知在未签名的开发宿主上可能不可用（NSH 报告 `unavailable`），审批通知要在打包后的应用里确认。
- 添加项目用系统的文件夹选择框，测试驱动不了，只能手动验证。
- NSH 0.7.2 同一时间只允许一个 `nsh run` 开发会话：即使端口不同，后启动的也会结束前一个。多人或多个 Agent 同时开发前端时要错开。

## 6. 前端

`app/` 是 NSH 0.7.2 的 mixed 工程：TSX 视图在 `src/`（`ui` → `features`，`store` 是唯一引用 `s1-native` 的地方），Rust 胶水在 `ext/s1-native`，状态折叠、连接会话与固定场景回放在 `crates/s1-client-core`。

macOS 上应用启动后默认连接本机 Daemon：socket 连不上就拉起 `s1-daemon serve`（独立进程组，日志写到 `<数据目录>/logs/daemon.log`），断线后按 150 ms 起、最长 5 s 的间隔重连，Daemon 不在了就重新拉起。网络 I/O 跑在独立线程的 tokio 运行时上，更新经通道交给引擎线程，每次把通道里积压的更新合并成一批再推给 TSX。Web 目标与测试仍用固定场景（见 §6.3）。

### 6.1 环境要求

| 工具 | 用途 | 安装 |
| :--- | :--- | :--- |
| NSH 0.7.2 | 所有 `nsh` 命令 | 见 [Spike A §4.1](./spikes/spike-a.md)，装到 `~/.nsh`，不需要 sudo |
| rustup stable | 宿主与 nshm crate | — |
| `wasm32-unknown-unknown` | Web 目标 | `rustup target add wasm32-unknown-unknown` |
| `llvm-tools` | 提供 Web 构建需要的 `llvm-ar` | `rustup component add llvm-tools`，运行时设置 `AR_wasm32_unknown_unknown` |
| Google Chrome | `nsh test --target web` 的无头浏览器 | — |
| Xcode Command Line Tools | macOS 宿主 | 不需要完整 Xcode |

`s1-native` 用 `=` 钉住了 `nsh-core`、`serde`、`serde_json`；升级其中任何一个要同时核对 NSH 版本。客户端的 wasm 依赖图里不能出现 `wasm-bindgen`（否则 NSH 会要求装 `wasm-bindgen-cli`），所以 `s1-protocol` 以 `default-features = false` 引用，不带 id 生成；可用 `cargo tree -p s1-client-core --target wasm32-unknown-unknown` 检查。

### 6.2 运行

macOS 原生窗口（先编出 Daemon，开发构建会在 `target/debug/` 里找它）：

```sh
cargo build -p s1-daemon
cd app
nsh run
```

| 环境变量 | 作用 |
| :--- | :--- |
| `S1_HOME` | 数据目录，默认 `~/.s1code`；客户端与它拉起的 Daemon 共用 |
| `S1_SOCKET` | socket 路径，默认 `<数据目录>/run/daemon.sock`；数据目录较深时用它缩短路径 |
| `S1_DAEMON_BIN` | 指定 `s1-daemon` 的位置；不设时依次找应用可执行文件旁边、开发构建的 `target/debug` 与 `target/release`、`PATH` |

不想动自己的 `~/.s1code` 时，用临时目录启动：`S1_HOME=/tmp/s1dev nsh run`。

Web 目标，浏览器打开 `http://127.0.0.1:8790/`：

```sh
cd app
export AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar
nsh run --target web
```

- 首次编译：`nsh check` 约 1 分钟，无头测试运行器约 3 分钟，macOS 开发宿主约 1 分 40 秒，Web 运行时约 1 分 40 秒；之后增量都在几秒内。
- TSX 保存即热更新；Rust 改动会重新编译并重启，界面状态丢失。保存 `locales/app.yml` 不会触发更新，要再保存任一 TSX 文件或重启（NSH 0.7.2 的限制）。
- 浏览器端的 `console.log` 只在浏览器控制台，不在 `nsh run` 的终端。
- 每条命令都会打印 `warn s1-native exports items without a doc comment`，这是项目「不写注释」的约定造成的，忽略即可。

### 6.3 固定场景

`Storage` 里有 `scene` 键时进入回放；macOS 上不设置就连接本机 Daemon，Web 目标不设置时按 `live` 回放。回放期间可以从顶栏右上角的「更多」菜单切换模式：

| 值 | 行为 |
| :--- | :--- |
| `live` | 按录制的时间轴回放，约 2.3 秒结束，审批在约 1.2 秒后自动获批 |
| `manual` | 回放到审批处停住，点 Allow once 或本会话允许后继续；Deny 会提示实录里没有拒绝分支 |
| `final` | 直接显示回放结束后的状态 |

语言存在 `locale` 键（`en`、`zh-CN`、`system`），主题存在 `theme` 键（`light`、`dark`、`system`），都可以在左栏底部的设置里切换。

### 6.4 测试与检查

```sh
cd app
nsh check
nsh test
nsh test --target web
nsh test visual/walk.test.tsx --target macos
nsh test visual/walk.test.tsx --target web
cd ..
cargo test -p s1-client-core
cargo xtask check-comments
cargo xtask check-i18n
./scripts/live-e2e.sh
```

- 所有无头用例都显式设置 `scene`，不会连接真实 Daemon；关窗不退出的用例以 `platform: "macos"` 打开。
- `scripts/live-e2e.sh` 用 `nsh test App.tsx` 的标准输入步骤模式驱动真实连接，步骤在 `scripts/live-e2e.steps.js`；它在隔离的临时目录里起 Daemon，不碰 `~/.s1code`，也不占用 `nsh run` 的开发会话。
- `App.test.tsx` 是无头用例，英文与中文各跑一遍（中文用 `open("./App.tsx", { storage: { locale: "zh-CN" } })`），覆盖回放结束后的条目与审批状态、三层展开、审批停靠、手动场景、三个宽度、语言切换，并断言没有 `en.` / `zh-CN.` 前缀的缺键文案。
- `visual/settings.test.tsx` 连接真实 Daemon 截设置页，只能用 `scripts/settings-shots.sh` 运行（隔离的数据目录与假 Agent）；裸跑 `nsh test` 时它截不到图就直接返回，也不做任何修改操作。
- `visual/walk.test.tsx` 在 macOS 与 Web 宿主上走一遍三个宽度、两种主题、两种语言并截图，文件写到 `app/shots/walk-*.png`（已在 `app/.gitignore` 里忽略）。截图用 `nsh test` 的窗口截图能力，只截应用自己的窗口；无头运行时截图不可用，用例直接结束。
- 宿主实际使用的锁文件是 `app/.nsh/rust/Cargo.lock`，已纳入版本控制；`app/ext/s1-native/Cargo.lock` 只供在 crate 目录里 `cargo check`。
