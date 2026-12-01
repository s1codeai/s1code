# s1code Agent 指南

本文件用中文；**默认开发语言是英文**——代码、标识符、日志、测试名、默认界面文案全部用英文；文档、提交信息、评审与讨论用中文。

## 1. 项目与原则

s1code 是极简、轻量的多 Agent 编程工作台，由无头 Rust Daemon（`s1-daemon`）与 Native Shell（NSH）TSX 客户端构成，直接驱动本机已安装的 coding agent。

- **简单优先**：MVP 优先，不保留无用复杂度，不为「架构好看」引入机制。先搞清真正约束，再用最小模型让正确行为理所当然。
- **YAGNI**：抵制范围膨胀，以最小、务实的方式兑现开发者意图。
- **规则可覆盖**：把本文件视为强默认约定；如果某条规则与眼前任务冲突，大声说出来，等开发者确认后再破例。

## 2. 危险操作

1. **绝不碰 `~/.s1code`**：那是用户正在使用的真实数据，打包版应用 `~/Applications/s1code.app` 的 Daemon 也连着 `~/.s1code/run/daemon.sock`。测试、预览、调试一律使用临时 `S1_HOME`（socket 默认就在里面；路径要短，macOS socket 路径上限约 104 字节），不要多个会话共用一个固定的 `S1_SOCKET`。此前一个未设 `scene` 的可视测试就曾误连真实数据并归档了用户的真实对话。
2. **绝不按名字或路径匹配杀进程**：禁用 `pkill -f`、`pgrep | kill` 或按路径、工作树字符串搜索 PID 后杀进程；只停自己启动并记下 PID 的进程，或自己创建的 socket 的监听进程（`lsof -t -- "$socket"`，见 `scripts/live-e2e.sh`）。
3. **绝不占 8790 端口**：NSH 开发会话按端口加锁（`~/Library/Caches/nsh/dev-sessions/<port>.lock`），用户常在默认端口 `8790` 运行 `nsh run`。预览请改用其他端口并配合隔离的 `S1_HOME`。
4. **绝不跑不带参数的 `nsh test`**：它会执行全部 `*.test.tsx`，包括连真实数据的可视测试。测试一律显式指定文件（如 `nsh test App.test.tsx`）；连真实 Daemon 的测试（`LIVE_TESTS`，目前只有 `visual/settings.test.tsx`）只通过 `scripts/settings-shots.sh` 这类隔离脚本运行。新测试的 `open()` 必须在调用处以对象字面量写出 `storage: { scene: "final" }`（`live`、`manual`、`final` 之一）；确需连真实 Daemon 的测试要登记到 `xtask/src/live_tests.rs` 的 `LIVE_TESTS`，`cargo xtask lint-app` 会拦未登记的和无法静态确认的。

## 3. 改全每个面

仓库最常见缺陷是只改通了测试的那一条路径。交付前逐条核对下表，并在回复里说明哪些适用、如何处理：

- **Agent**：Claude Code、Codex、agy（Gemini）、通用 ACP Agent——每个都要有明确结论，哪怕是「不支持」。
- **语言**：`en` 与 `zh-CN` 同步更新；界面布局先看英文（英文通常更长）。
- **分层**：线上协议改动从 `s1-protocol` 起步，顺次更新 `s1-daemon`、`s1-client-core`、`app/ext/s1-native`、`app/`。
- **入口**：左栏、`⌘K` 搜索、设置页、右键菜单；修一处不等于修全。
- **客户端**：macOS 原生窗口与 Web 目标两条渲染路径，布局、焦点与快捷键两端都要看（Web 目标只有固定场景）。
- **反向状态**：有进就要有出且可见（如能归档就能取消归档），禁止单行道。
- **断线重连**：Daemon 断开重连后，增量补齐、审批与线程状态依然正确。
- **文档**：检查本次改动是否让现有文档不再准确，见第 7 节。

## 4. 工程约定

- **代码零注释**：涵盖 Rust、TSX、脚本、配置、SQL 以及文档中的代码块（文档注释也不写，仅允许 `// @ts-expect-error` 等工具必须读取的指令）；`cargo xtask check-comments` 强制拦截。
- **文案走 i18n**：用户可见文案一律 `t(key)`，默认语言 `en`，`zh-CN` 同步补齐，不在代码里拼半句话；Rust core 与 Daemon 只发类型化代码与参数，不发句子。
- **状态与复杂度边界**：业务状态全在 Rust（`s1-client-core`），TSX 只管界面状态；复杂度留在适配层，编排保持纯逻辑，视图保持简单。
- **自建 UI 层**：组件基于 `nsh/base` 建在 `app/src/ui/`，业务组件（`app/src/features/`）不直接引 `nsh/base`，全仓不引 `nsh-longbridge`（`cargo xtask lint-app` 强制拦截）。
- **Shell 命令分类**：凡判断 shell 命令类别一律走 `s1_protocol::shell::effective_words`（兼容用户的 `rtk` 改写）。
- **继承用户配置**：Agent 默认继承用户本机 `~/.claude`、`~/.codex` 配置（含 hooks），不要靠禁用用户配置来「修」问题。
- **不压制警告**：禁止用 `#[allow(...)]` 压制 Rust 警告（clippy `allow_attributes` 会拦）；确实需要豁免时先征得开发者同意，再写 `#[expect(lint, reason = "…")]`，没写理由或已不再触发的豁免同样会被 clippy 拦下。

## 5. Agent 接入规则

当前直连 Claude Code（stream-json）与 Codex（`codex app-server`），计划接入 agy（Gemini，`agy acp`）与通用 ACP Agent。

- **走官方接口，严格遵守 ACP**：通用 ACP Agent 严格遵循 ACP 规范（https://agentclientprotocol.com/）。共用 ACP 适配层不按 Agent 名字写分支、不加厂商私有扩展或绕过补丁；对方不合规或缺失能力时通过能力声明自然降级，并向 Agent 上游提 issue（附最小协议记录与规范章节）。
- **诚实声明能力**：只声明 Agent 真正支持的能力，不支持的关闭并让编排与界面降级；声明支持却在运行时失败算 s1code 的 bug。
- **不模拟缺失权限档位**：只暴露 Agent 原生支持的权限模式，不靠自动点「同意」假装拥有某档位。既定的「只读命令自动放行」决策保留，前提是界面不承诺 Agent 做不到的保证。
- **被动探测**：后台检查安装、登录状态与模型目录时，不开会话、不启动 MCP server、不触发 hooks 或登录流程。
- **真实录制验证**：驱动行为用从真实 Agent 录制的固定场景回放验证；单元测试覆盖纯逻辑与真实 Agent 无法按需触发的失败路径。

## 6. 验证

本地按改动跑对应检查，CI 跑全量：

- `cargo xtask ci`：fmt 检查、`clippy --locked -D warnings`、`test --locked`、`check-comments`、`check-i18n`、`check-deps`、`lint-app`。
- `cargo xtask check-deps`：校验 crate 依赖方向（允许表在 `xtask`，见 `docs/ARCHITECTURE.md` §5）。
- `cargo xtask lint-app`：用 oxlint 检查 `app/` 的 TSX（配置 `app/.oxlintrc.json`，规则照 T3 Code 选：correctness / suspicious / perf 与导入边界），并拦截没有 `scene` 的测试；范围是 `app/` 下除 `.nsh/`、`ext/`、`shots/` 外的 TS/TSX；需本机安装 `oxlint` 或 Node 的 `npx`。TSX 里不能写 lint 豁免注释，报错就改代码。
- `cargo xtask check-app`：按 NSH 官方验证流程运行 `s1-native` 的 fmt 与 clippy、`nsh check app`（TS 严格选项与 T3 Code 相同，`exactOptionalPropertyTypes` 除外）、`nsh build app`（任何 `warn` 都算失败）和 `app/` 下除 `visual/` 与 `LIVE_TESTS` 外的无头测试；需本机安装 NSH 0.7.2，macOS CI 同步运行。
- 局部迭代：`cargo test -p <crate>`；前端无头行为 `cd app && nsh test App.test.tsx`；真实桥接 `./scripts/live-e2e.sh`。

测试原则：

- 只测会坏的行为（协议转换、编排、权限、持久化、竞态），不重复测类型已保证的事；在能复现的最低层测，优先扩展已有用例。
- 修逻辑、状态、协议 bug 先写复现失败的测试再修；纯视觉问题用前后截图验证，不为微调补 UI 测试。
- 不用真实 `sleep` 或轮询等异步完成，改等具体事件或信号；flaky 测试直接修根因，不加 retry。

## 7. 文档

改代码前先读对应章节：

| 改什么 | 先读 |
| :--- | :--- |
| 仓库分层、依赖方向、锁文件 | `docs/ARCHITECTURE.md` §5 |
| 传输、配对、加密与中继 | `docs/ARCHITECTURE.md` §6 |
| 同步协议、事件流与数据模型 | `docs/ARCHITECTURE.md` §7、§11 |
| 多 Agent 编排与 MCP 桥 | `docs/ARCHITECTURE.md` §8 |
| Agent 驱动、归一化与权限 | `docs/ARCHITECTURE.md` §9、§10 |
| 客户端桥接、线程模型与 i18n | `docs/ARCHITECTURE.md` §13 |
| 构建、Daemon 运行、测试分层、已知问题 | `docs/DEVELOPMENT.md` |
| 界面规格、令牌、组件层与状态 | `docs/FRONTEND.md` |
| 设置项与配置热更新 | `docs/SETTINGS.md` |

写文档原则：

- 大多数代码改动不需要改文档；能从代码直接看出来的内容（字段清单、常量、控制流、进度表）不写，会漂移的一定会漂移。
- 文档只记录跨边界决策、理由与代码里看不出的约束；决策变了直接改写原文，不在文末追加变更记录。
- 不提交实现计划与临时笔记（已有的 `docs/research/`、`docs/spikes/`、`docs/REVIEW.md`、`docs/ROADMAP.md` 是用户留存资料，不要删）。
