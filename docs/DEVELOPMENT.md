# s1code 开发说明

> 与 [ARCHITECTURE.md](./ARCHITECTURE.md) 配套，记录怎么构建、运行与测试当前代码。

## 1. 仓库现状

| 路径 | 状态 | 说明 |
| :--- | :--- | :--- |
| `crates/s1-wire` | 完成 | 帧格式：4 字节长度 + 版本 + 类型 + 会话号 + 载荷，上限 4 MB |
| `crates/s1-protocol` | 完成 | RPC 信封、错误码、op 定义、条目与事件、权限档位与本会话范围键 |
| `crates/s1-transport` | Local 完成 | `Connection` 收发 JSON 帧；`LocalListener` 绑定 Unix Socket（目录 0700、socket 0600） |
| `crates/s1-acp` | 完成 | JSON-RPC 行协议、Agent 进程、无头终端、Tool Normalizer、Agent 注册表 |
| `crates/s1-fake-agent` | 完成 | 按 JSONL 回放原始 ACP 报文；`fixtures/basic.jsonl` 是手写的演示场景，`fixtures/recorded/` 是 Spike B 录制的 36 份真实报文 |
| `crates/s1-daemon` | M0 完成 | SQLite、事件流、线程运行时、权限、恢复、本地 socket 服务与调试命令行 |
| `crates/s1-client-core` | M0 完成 | `EnvState` / `ThreadState` 把快照与事件折叠成界面状态，并报告「列表变了」还是「某个条目变了」；`replay.rs` 逐帧回放固定场景；`fixtures/approval.jsonl` 是 Daemon 实录的一轮对话（含时间轴）。连接管理在 M1 |
| `app/` | M0 完成 | NSH mixed 工程：对话页、左栏、审批停靠与列表、设置、最小工作台，三档宽度、深浅主题、中英文，见 §6 |
| `xtask` | 完成 | `check-comments`、`check-i18n`、`ci` |
| `spikes/` | 一次性 | Spike 的实验代码，不进 workspace |

## 2. 常用命令

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask check-comments
cargo xtask check-i18n
cargo xtask ci
```

## 3. 运行 Daemon

```sh
cargo build -p s1-daemon -p s1-fake-agent
./target/debug/s1-daemon serve
./target/debug/s1-daemon agents
./target/debug/s1-daemon chat --agent fake --approve session "Fix the failing parser test"
./target/debug/s1-daemon chat --agent claude --project ~/code/demo "Explain this repo in one sentence"
```

- 数据目录默认 `~/.s1code/`，可用 `--home` 或环境变量 `S1_HOME` 改；数据库是其中的 `s1code.db`，socket 是 `run/daemon.sock`。macOS 的 socket 路径上限约 104 字节，数据目录不要放得太深，或用 `--socket` 指定短路径。
- 日志级别用 `S1_LOG` 控制，例如 `S1_LOG=s1_daemon=debug,acp=debug`。
- `chat` 是调试工具：创建或复用项目，新建 Thread，发送一条消息，按「动作代码 + 对象」逐行打印条目，一轮结束即退出。审批默认在终端里询问，`--approve once|session|deny` 可自动回答。
- 真实 Agent 需要 ACP 适配器在 `PATH` 里，或在 `~/.s1code/agents.toml` 里写绝对路径：

```toml
[[agents]]
id = "claude"
name = "Claude Code"
command = "/abs/path/to/claude-agent-acp"
[agents.env]
CLAUDE_CODE_THINKING_DISPLAY = "summarized"
```

## 4. 测试分层

| 层 | 位置 | 依赖 |
| :--- | :--- | :--- |
| 单元 | 各 crate 的 `#[cfg(test)]` | 无 |
| 归一化回归 | `crates/s1-acp/tests/recorded.rs` | 逐份回放 `fixtures/recorded/` |
| 端到端 | `crates/s1-daemon/tests/e2e.rs` | 内存 SQLite + 进程内假 Agent，走真实的 server 与 client |
| 手动冒烟 | `s1-daemon serve` + `chat` | 假 Agent 二进制或真实适配器 |

新增 Agent 行为时，先用 `spikes/acp/driver` 录一份报文，脱敏后放进 `fixtures/recorded/`，再在 `recorded.rs` 里加断言。

重新生成客户端固定场景：

```sh
cargo test -p s1-daemon --test e2e record_client_fixture -- --include-ignored
```

## 5. 已知问题

- Agent 默认继承用户本机的 `~/.claude`、`~/.codex` 配置（已定）。rtk 这类 hook 会把命令改写成 `rtk grep …` / `rtk read …`，Claude 会因此对本来免询问的只读命令发起审批；Daemon 先剥掉代理再判断，把它们识别为读或搜并自动放行，用户无感知。`S1_LOG=permission=info` 可以看到每次自动放行。
- Codex 的 code mode 执行的命令对 ACP 不可见，Daemon 无法审批也无法展示。
- 消息与思考按 75 ms 合并落盘，工具输出按 250 ms 合并；长时间运行的命令输出只保留头 8 KB、尾 24 KB，完整内容落盘到 `~/.s1code/artifacts/` 尚未实现。
- `--dev-ws`（Web 目标连接真实 Daemon）尚未实现。
- NSH 0.7.2 同一时间只允许一个 `nsh run` 开发会话：即使端口不同，后启动的也会结束前一个。多人或多个 Agent 同时开发前端时要错开。

## 6. 前端

`app/` 是 NSH 0.7.2 的 mixed 工程：TSX 视图在 `src/`（`ui` → `features`，`store` 是唯一引用 `s1-native` 的地方），Rust 胶水在 `ext/s1-native`，状态折叠与固定场景回放在 `crates/s1-client-core`。M0 不联网，应用启动后在引擎线程上按时间轴回放 `fixtures/approval.jsonl`。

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

macOS 原生窗口：

```sh
cd app
nsh run
```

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

回放由 `Storage` 里的 `scene` 键选择模式，界面里也可以从顶栏右上角的「更多」菜单切换：

| 值 | 行为 |
| :--- | :--- |
| 不设置（`live`） | 按录制的时间轴回放，约 2.3 秒结束，审批在约 1.2 秒后自动获批 |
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
```

- `App.test.tsx` 是无头用例，英文与中文各跑一遍（中文用 `open("./App.tsx", { storage: { locale: "zh-CN" } })`），覆盖回放结束后的条目与审批状态、三层展开、审批停靠、手动场景、三个宽度、语言切换，并断言没有 `en.` / `zh-CN.` 前缀的缺键文案。
- `visual/walk.test.tsx` 在 macOS 与 Web 宿主上走一遍三个宽度、两种主题、两种语言并截图，文件写到 `app/shots/walk-*.png`（已在 `app/.gitignore` 里忽略）。截图用 `nsh test` 的窗口截图能力，只截应用自己的窗口；无头运行时截图不可用，用例直接结束。
- 宿主实际使用的锁文件是 `app/.nsh/rust/Cargo.lock`，已纳入版本控制；`app/ext/s1-native/Cargo.lock` 只供在 crate 目录里 `cargo check`。
