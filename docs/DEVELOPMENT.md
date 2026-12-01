# s1code 开发说明

> 与 [ARCHITECTURE.md](./ARCHITECTURE.md) 配套，记录怎么构建、运行与测试当前代码。

## 1. 仓库结构

各 crate、前端目录的职责与内部依赖方向见 [ARCHITECTURE.md §5](./ARCHITECTURE.md#5-仓库结构)，日常开发护栏与测试原则见根目录 [AGENTS.md](../AGENTS.md)。前端与 Agent 接入的技术验证报告在 `docs/spikes/`，实验代码可从 Git 历史查阅。

## 2. 常用命令

```sh
cargo xtask ci
cargo xtask check-deps
cargo xtask lint-app
cargo xtask check-app
cargo test -p s1-daemon
./scripts/live-e2e.sh
./scripts/shots.sh settings
```

- `cargo xtask ci`：全量检查，包含 fmt、`clippy --locked -D warnings`、`test --locked`、`check-comments`、`check-i18n`、`check-deps`、`lint-app`。
- `cargo xtask check-deps`：校验内部 crate 依赖方向（允许表在 `xtask`，见 ARCHITECTURE §5）。
- `cargo xtask lint-app`：用 oxlint 检查 `app/` 下除 `.nsh/`、`ext/`、`shots/` 外的 TS/TSX（配置 `app/.oxlintrc.json`，规则照 T3 Code 选：correctness / suspicious / perf 与导入边界），并拦截没有字面量 `scene` 的测试 `open()`；需本机有 `oxlint` 或 Node 的 `npx`。
- `cargo xtask check-app`：依次运行 `s1-native` 的 `cargo fmt --check`、`nsh check app`、`nsh build app`、`s1-native` 的 clippy，以及 `app/` 下除 `visual/` 与 `LIVE_TESTS` 外的 `nsh test`；需本机安装固定版本的 NSH（`xtask/src/check_app.rs` 的 `NSH_VERSION`），macOS CI 同步运行。
  - `nsh build` 的 `warn`（未知 class、在参数里解构 props 等）按 NSH 文档一律算失败；唯一放行的是「导出缺少文档注释」，因为本仓库不写注释，代价是 TSX 声明里没有说明文字。
  - TS 严格选项照 T3 Code：`noUncheckedIndexedAccess`、`noImplicitOverride`、`verbatimModuleSyntax`、`erasableSyntaxOnly`。`exactOptionalPropertyTypes` 暂不开启：NSH 0.7.2 生成的 `nsh/base` 声明里可选属性不带 `| undefined`，透传 `testID={props.testID}` 这类惯用写法会整片报错；等上游声明补齐再开。
  - `s1-native` 的 clippy 与 NSH 共用 `app/target`，避免同一份依赖编译两遍。
- 局部迭代：`cargo test -p <crate>`；前端无头行为测试在 `app/` 下运行 `nsh test App.test.tsx`（测试一律显式指定文件，见 AGENTS.md §2）。

## 3. 运行 Daemon

```sh
cargo build -p s1-daemon
export S1_HOME="$(mktemp -d /tmp/s1dev.XXXXXX)"
S1_FAKE_AGENT=1 ./target/debug/s1-daemon serve
./target/debug/s1-daemon agents
./target/debug/s1-daemon chat --agent fake --approve session "Fix the failing parser test"
./target/debug/s1-daemon chat --agent claude --project ~/code/demo "Explain this repo in one sentence"
```

- `agents` 每行打印 id、状态、版本、名称；状态取值见 `crates/s1-daemon/src/launcher.rs`。
- 数据目录默认 `~/.s1code/`，所以上面的命令先把 `S1_HOME`（等同 `--home`）指到临时目录（见 AGENTS.md §2）；数据库是其中的 `s1code.db`，socket 是 `run/daemon.sock`，路径太长时用 `--socket` 指定短路径。
- 日志级别用 `S1_LOG` 控制，例如 `S1_LOG=s1_daemon=debug,s1_claude=debug,s1_codex=debug`。
- `S1_FAKE_AGENT=1` 时多注册一个 `fake` Agent（不联网的假驱动），调试命令行、联调脚本与演示用它，不消耗额度。它每轮结束时报告递增的上下文用量，可用来看输入框的上下文用量环。
- `chat` 是调试工具：创建或复用项目，新建 Thread，发送一条消息，按「动作代码 + 对象」逐行打印条目，一轮结束即退出。审批默认在终端里询问，`--approve once|session|deny` 可自动回答。
- Daemon 启动时从登录 shell 读取 `PATH` 来找本机安装的 Agent CLI，并检查版本与登录状态（接入范围见 AGENTS.md §5）。登录用各自的 CLI 完成（`claude` 里 `/login`，`codex login`）。
- 可执行文件不在登录 shell 的 `PATH` 里时，在设置的 Agents 页填写路径（写入 `~/.s1code/settings.json`），或在 `~/.s1code/agents.toml` 里写绝对路径，见 ARCHITECTURE §9.1 与 [SETTINGS.md](./SETTINGS.md)。

## 4. 测试分层

按「能复现问题的最低层」选层，越往下越快、越确定；只有跨进程、跨组件的行为才往上走。

| 层 | 位置 | 做法与目的 |
| :--- | :--- | :--- |
| 单元 | 各 crate 的 `#[cfg(test)]` | 纯逻辑：归一化、命令分类、设置校验、状态折叠 |
| 驱动 | `crates/s1-claude/tests/`、`crates/s1-codex/tests/` | python3 写的假 CLI / 假 app-server，验证协议收发与进程生命周期，不联网 |
| Daemon 集成 | `crates/s1-daemon/tests/` | 内存或临时目录里的 SQLite 加脚本化假驱动，走真实的 server、engine、runtime 与客户端会话，验证审批路由、断线重连补齐、设置广播这类跨组件行为 |
| 客户端核心 | `cargo test -p s1-client-core` | 不依赖 NSH，验证事件折叠与固定场景回放 |
| 前端无头 | `app/App.test.tsx` | 固定场景驱动真实 `App.tsx`，英文与中文各一遍 |
| 客户端联调 | `scripts/live-e2e.sh` | 隔离数据目录里的真实 Daemon + 假 Agent，无头驱动真实 `App.tsx` 的连接、恢复与 Daemon 重启 |
| 截图 | `scripts/shots.sh <名字>` | 隔离数据目录里连真实 Daemon 截图，供视觉回归 |
| 真实 Agent | `cargo test -p s1-claude --test live -- --ignored`、`cargo test -p s1-codex --test live_codex -- --ignored` | 本机已登录的 `claude` / `codex`，各发一条极短的消息（消耗额度，不进 CI） |
| 手动冒烟 | `s1-daemon serve` + `chat` | `fake` 或本机的 `claude` / `codex` |

重新生成客户端固定场景（录完要把 `s1-client-core` 里 `approval_seed` 的项目 id 改成新录的值）：

```sh
cargo test -p s1-daemon --test e2e record_client_fixture -- --include-ignored
```

## 5. 已知问题

- Agent 默认继承用户本机的 `~/.claude`、`~/.codex` 配置（已定）。rtk 这类 hook 会把命令改写成 `rtk grep …` / `rtk read …`，Claude 会因此对本来免询问的只读命令发起审批；Daemon 先剥掉代理再判断，把它们识别为读或搜并自动放行，用户无感知。`S1_LOG=permission=info` 可以看到每次自动放行。
- 原生驱动与 T3 的差异（都是 T3 产品自有的功能或我们暂时没有对应界面）：不注入 T3 自己的 MCP 工具与系统提示；Claude 的 `AskUserQuestion` 与 Codex 的 `requestUserInput` 还没有提问界面，前者被拒绝、后者回答空；Claude 的 `ExitPlanMode` 被拒绝；Codex 打断后 10 秒没结束就按已取消处理，不提供「强制停止」。完整清单见两个 crate 的实现说明（提交信息）。
- 超长命令输出只保留头尾；完整内容落盘到 `~/.s1code/artifacts/` 尚未实现。
- `--dev-ws`（Web 目标连接真实 Daemon）尚未实现，Web 目标只用固定场景。
- Daemon 独立于应用进程，退出应用后继续运行，任务不受影响；要重启它，用设置 › 环境里的 Restart daemon。开发调试时只停自己启动并记下 PID 的进程（见 AGENTS.md §2）。
- 系统通知在未签名的开发宿主上可能不可用（NSH 报告 `unavailable`），审批通知要在打包后的应用里确认。
- 添加项目用系统的文件夹选择框，测试驱动不了，只能手动验证。

## 6. 前端

`app/` 是 NSH 的 mixed 工程：TSX 视图在 `src/`（`ui` → `features`，`store` 是唯一引用 `s1-native` 的地方），Rust 胶水在 `ext/s1-native`，状态折叠、连接会话与固定场景回放在 `crates/s1-client-core`。

macOS 上应用启动后默认连接本机 Daemon：socket 连不上就拉起 `s1-daemon serve`（独立进程组，日志写到 `<数据目录>/logs/daemon.log`），断线后按退避间隔重连，Daemon 不在了就重新拉起。网络 I/O 跑在独立线程的 tokio 运行时上，更新经通道交给引擎线程，每次把通道里积压的更新合并成一批再推给 TSX。Web 目标与测试仍用固定场景（见 §6.3）。

### 6.1 环境要求

| 工具 | 用途 | 安装 |
| :--- | :--- | :--- |
| NSH（版本见 `xtask/src/check_app.rs` 的 `NSH_VERSION`） | 所有 `nsh` 命令 | 见 [Spike A §4.1](./spikes/spike-a.md)，装到 `~/.nsh`，不需要 sudo |
| rustup stable | 宿主与 nshm crate | — |
| `wasm32-unknown-unknown` | Web 目标 | `rustup target add wasm32-unknown-unknown` |
| `llvm-tools` | 提供 Web 构建需要的 `llvm-ar` | `rustup component add llvm-tools`，运行时设置 `AR_wasm32_unknown_unknown` |
| Google Chrome | `nsh test --target web` 的无头浏览器 | — |
| Xcode Command Line Tools | macOS 宿主 | 不需要完整 Xcode |

客户端的 wasm 依赖图里不能出现 `wasm-bindgen`（原因见 ARCHITECTURE §13.5），所以 `s1-protocol` 以 `default-features = false` 引用；可用 `cargo tree -p s1-client-core --target wasm32-unknown-unknown` 检查。

锁文件有三份：

- 根 `Cargo.lock`：根 workspace。
- `app/ext/s1-native/Cargo.lock`：只供在 crate 目录里 `cargo check`。
- `app/.nsh/rust/Cargo.lock`：NSH 生成的宿主 workspace 实际使用，决定宿主与发布包的版本，重新生成时按最新版本解析，所以纳入版本控制。它在被忽略的 `.nsh/` 里，而 git 不能重新包含已排除目录下的文件，所以 `app/.gitignore` 要写四行：`.nsh/*`、`!.nsh/rust/`、`.nsh/rust/*`、`!.nsh/rust/Cargo.lock`。

CI 比对宿主锁与根锁的共享依赖版本尚未实现，所以 `s1-native` 用 `=` 钉住了 `nsh-core`、`serde`、`serde_json`；升级其中任何一个要同时核对 NSH 版本。

### 6.2 运行

macOS 原生窗口（先编出 Daemon，开发构建会在 `target/debug/` 里找它）：

```sh
cargo build -p s1-daemon
cd app
export S1_HOME="$(mktemp -d /tmp/s1dev.XXXXXX)"
nsh run --port 8797
```

| 环境变量 | 作用 |
| :--- | :--- |
| `S1_HOME` | 数据目录，默认 `~/.s1code`；客户端与它拉起的 Daemon 共用 |
| `S1_SOCKET` | socket 路径，默认 `<数据目录>/run/daemon.sock`；数据目录较深时用它缩短路径 |
| `S1_DAEMON_BIN` | 指定 `s1-daemon` 的位置；不设时依次找应用可执行文件旁边、开发构建的 `target/debug` 与 `target/release`、`PATH` |

示例都用临时数据目录和非默认端口，原因见 AGENTS.md §2；NSH 开发会话按端口加锁，不同端口可以共存。

Web 目标（只用固定场景，不连 Daemon）：

```sh
cd app
export AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar
nsh run --target web --port 8798
```

- TSX 保存即热更新；Rust 改动会重新编译并重启，界面状态丢失。保存 `locales/app.yml` 不会触发更新，要再保存任一 TSX 文件或重启（NSH 0.7.2 的限制）。
- 浏览器端的 `console.log` 只在浏览器控制台，不在 `nsh run` 的终端。
- 每条命令都会打印 `warn s1-native exports items without a doc comment`，这是项目「不写注释」的约定造成的，忽略即可。

### 6.3 固定场景

`Storage` 里有 `scene` 键时进入回放；macOS 上不设置就连接本机 Daemon，Web 目标不设置时按 `live` 回放。回放期间可以从顶栏右上角的「更多」菜单切换模式：

| 值 | 行为 |
| :--- | :--- |
| `live` | 按录制的时间轴回放，审批在短暂停顿后自动获批 |
| `manual` | 回放到审批处停住，点 Allow once 或本会话允许后继续；Deny 会提示实录里没有拒绝分支 |
| `final` | 直接显示回放结束后的状态 |

语言存在 `locale` 键（`en`、`zh-CN`、`system`），主题存在 `theme` 键（`light`、`dark`、`system`），都可以在设置里切换。

### 6.4 测试与检查

```sh
cd app
nsh test App.test.tsx
nsh test App.test.tsx --target web
nsh test visual/walk.test.tsx --target macos
nsh test visual/walk.test.tsx --target web
cd ..
cargo test -p s1-client-core
cargo xtask check-app
cargo xtask lint-app
./scripts/live-e2e.sh
./scripts/shots.sh settings
```

- 测试一律显式指定文件，`scene` 与 `LIVE_TESTS` 的规则见 AGENTS.md §2。只用固定场景的可视测试（如 `visual/walk.test.tsx`）可以像上面那样直接运行；关窗不退出的用例以 `platform: "macos"` 打开。
- `scripts/live-e2e.sh` 用 `nsh test App.tsx` 的标准输入步骤模式驱动真实连接，步骤在 `scripts/live-e2e.steps.js`；它在隔离的临时目录里起 Daemon，也不占用 `nsh run` 的开发会话。
- `App.test.tsx` 英文与中文各跑一遍（中文的预置方式见 ARCHITECTURE §13.7），并断言界面上没有 `en.` / `zh-CN.` 前缀的缺键文案。
- 登记在 `LIVE_TESTS` 的可视用例（如设置页、对话界面截图）连接真实 Daemon，只能用 `scripts/shots.sh <名字>` 运行，它会准备隔离的数据目录与假 Agent；图片写到 `app/shots/`。
- `visual/walk.test.tsx` 在 macOS 与 Web 宿主上走一遍三个宽度、两种主题、两种语言并截图，文件写到 `app/shots/walk-*.png`（已在 `app/.gitignore` 里忽略）。截图用 `nsh test` 的窗口截图能力，只截应用自己的窗口；无头运行时截图不可用，用例直接结束。
