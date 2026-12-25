# s1code Agent 指南

本文件用中文。文档语言按读者划分，`cargo xtask check-docs` 强制拦截：

- **中文（给开发者读）**：本文件、`docs/` 下的架构、界面、设置、编排、路线图、开发流程文档，`evals/` 与 `app/assets/` 的 README。评审与讨论也用中文。
- **英文（给 Agent 读或进入代码）**：`docs/DEVELOPMENT.md` 运行手册、`.agents/skills/` 技能、`CLAUDE.md`、PR 模板；代码、标识符、日志、测试名、默认界面文案（`zh-CN` 走 i18n）、提交信息、PR 标题与正文。
- 中文文档里的代码、路径、命令、标识符与产品名保持原文并放进反引号；新增文档先按上面归类。

## 1. 项目与原则

s1code 是极简、轻量的多 Agent 编程工作台，由无头 Rust Daemon（`s1-daemon`）与 Native Shell（NSH）TSX 客户端构成，直接驱动本机已安装的 coding agent。

- **简单优先 & YAGNI**：MVP 优先，不为「架构好看」引入机制；先搞清真正约束，用最小、务实模型兑现开发者意图。
- **规则可覆盖**：本文件是强默认约定；与眼前任务冲突时大声说明，等开发者确认后再破例。
- **机械规则交给 lint**：能机械判断的约定都是 `cargo xtask lint` 与 clippy 的规则，按诊断信息修复，本文件不重复。同类错误再次出现，先判断能否稳定识别。能识别的扩展现有 lint，配一对误用和合法用例。依赖时序或业务语义的，先在最底层复现并加回归测试。文档只记判断依据。Rust 确需豁免 lint 时先征得开发者同意，再写 `#[expect(lint, reason = "…")]`。

## 2. 危险操作

1. **绝不碰 `~/.s1code`**：那是用户正在使用的真实数据，打包版应用 Daemon 也连着它（此前未设 `scene` 的测试曾归档用户真实对话）。debug 构建默认用 `~/.s1code-dev`，只有发布包用 `~/.s1code`。日常预览只用 `./scripts/dev.sh`（数据在本 worktree 的 `.s1dev/`）；手动起 Daemon 用短临时 `S1_HOME`，不要共用固定 `S1_SOCKET`。
2. **绝不按名字或路径匹配杀进程**：禁用 `pkill -f`、`pgrep | kill` 等（会误杀其他会话或用户进程）。只停自己启动并记下 PID 的进程，或自己创建的 socket 的监听进程（`lsof -t -- "$socket"`）。
3. **绝不自己挑端口、绝不占 `8790`**：用户常在 `8790` 运行 `nsh run`。预览端口由 `./scripts/dev.sh` 按 worktree 固定分配，不要手传端口，也不要直接跑 `nsh run`。
4. **绝不跑不带参数的 `nsh test`**：应用测试用 `cargo xtask test-app <file>...`，由它连接临时的 Fake Daemon。

## 3. 改全每个面

最常见缺陷是只改通测试的那一条路径。交付前逐条核对，并在回复中说明哪些适用及验证证据：

- **Agent**：Claude Code、Codex、agy（Gemini）、Grok Build（`grok`）、DeepSeek Harness（`dsh`）、pi、OpenCode、通用 ACP——每个都要有明确结论，哪怕是「不支持」。修一个驱动的缺陷时，在其余驱动里搜同样的写法并逐个给出结论。
- **语言**：`en` 与 `zh-CN` 同步更新；界面布局先看英文（英文通常更长）。
- **分层**：协议改动按 `s1-protocol` → `s1-daemon` → `s1-client-core` → `app/ext/s1-native` → `app/` 核对。
- **入口**：左栏、`⌘K` 搜索、设置页、右键菜单；修一处不等于修全。
- **客户端**：macOS 原生窗口与 Web 两条渲染路径。用到原生对话框、设备能力或后台任务的功能，要说明并测试 Web 路径。
- **反向状态与断线重连**：有进必有出且可见（如归档/取消归档）。凡是由订阅建立的状态，重连或落后之后都要重建：重取快照、重新订阅、重新挂接。
- **文档**：检查本次改动是否让现有文档不再准确。

## 4. 代码写法

lint 管不到、靠判断的部分：

- **一件事只有一个实现**：动手前先找现成的，找到就用，差一点就扩展它；不复制粘贴后改两行。新的共享构造落地后，在 `xtask/src/homes.rs` 登记它的唯一归属，让 lint 拦住第二份。
- **用框架原语，不手写等价物**：TSX 的异步加载、监听、定时、持久化都走 `app/src/lib/` 里的规范写法，不在组件里直接拼 `effect` 加计数器或标志位；Rust 同理，优先标准库与已引入的 crate。
- **穷举用表，不用兜底分支**：TS 用 `Record<联合类型, …>`，Rust 的 `match` 不写 `_ =>`。新增一个变体时编译器必须能指出所有要改的地方。
- **未知值不兜底、错误不吞**：存储或线上读到未知取值时报错，不静默换成默认值；持久化失败要返回或带线程 ID 记日志。
- **状态与协议边界**：业务状态全在 Rust（`s1-client-core`），TSX 只管界面状态，线程与轮次状态不在 TSX 里修正；Rust core 与 Daemon 只发类型化代码与参数，不发句子。
- **本地先行**：用户操作的结果先由 Rust 核心在本机显示，Daemon 回执只用来确认或撤回；不要 `await` 回执之后才跳转、关闭或移走行，界面跟着核心状态动。新增可编辑字段要同时决定它如何先显示。原因、例外与验证写法见 `docs/ARCHITECTURE.md` §7.7。
- **破坏性步骤前复核**：删除、移除、回退检出与 worktree 之前，在持有保留标记的前提下重新校验状态。
- **Shell 分类与用户配置**：判断 shell 命令类别一律走 `s1_protocol::shell::effective_words`（兼容 `rtk` 改写）；Agent 默认继承本机 `~/.claude`、`~/.codex` 配置（含 hooks），不靠禁用用户配置来「修」问题。
- **Agent 接入**：走官方接口并严格遵守 ACP（共用 ACP 层不按厂商分支），诚实声明能力，后台探测保持被动，行为靠真实录制回放验证；细则见 `docs/ARCHITECTURE.md` §9–10。
- **对照 T3**：每个阶段开工前先读 T3 源码（`pingdotgg/t3code`）里对应的实现，照它已验证的契约与行为实现。与 T3 不一致的设计先由开发者拍板，记入 `docs/ARCHITECTURE.md` §15，再改路线图。

## 5. 验证

全量核验由 CI 完成；commit 与 push 前不跑全量检查，也不等 CI。本地只跑最小相关检查，命令矩阵见 `docs/DEVELOPMENT.md` §1：

- **静态快检**：`cargo xtask lint`。
- **日常预览只有一条命令**：`./scripts/dev.sh`。它在本 worktree 启动（或复用）唯一的 Web 预览并打印固定 URL，重复运行不会开新端口，用完 `./scripts/dev.sh stop`。子 Agent 不开预览，只跑定向测试。
- **不构建原生宿主**：不跑 `./scripts/native.sh`、`./scripts/package-macos.sh`、`nsh run --target macos`、`cargo xtask test-app <file> --target macos`、`./scripts/shots.sh <套件> macos`，除非开发者在当前任务里明确要求。每一条都会在本 worktree 再编一份完整的 macOS 宿主。
- **局部迭代**：只编受影响的目标，`cargo test -p <crate> --lib <用例>` 或 `--test <文件>`；不带目标会链接全部测试文件（`s1-daemon` 有 20 多个）。`cargo test -p <crate>` 留到 push 前 · `cargo xtask test-app app/App.test.tsx` · `./scripts/live-e2e.sh`。
- **CI 等价**：`cargo xtask ci`、`cargo xtask check-app`，只在复现 CI 失败或开发者要求时本地跑。

push 前按改动补跑 lint 管不到的项（每条都打红过 CI）：

- **改 Rust**：对改动的 crate 跑 `cargo clippy -p <crate> --all-targets -- -D warnings` 与 `cargo test -p <crate>`，再跑 `docs/DEVELOPMENT.md` §2 的生产 clippy（函数不超 100 行、无 `unwrap()`）。`#[cfg(target_os = …)]` 下的代码本机不编译，只有 CI 查，提交前重读一遍。
- **改界面行为或布局**：本地用 `npm --prefix tests/web test -- <spec>` 跑受影响的用例，完整浏览器套件交给 CI。样式、布局与截图一律走预览：`./scripts/dev.sh` 加浏览器工具截图（`docs/DEVELOPMENT.md` §5.5），不为截图构建原生宿主。`app/visual` 只在原生宿主上出图，只用于开发者要求的原生核对。
- **改 MCP 工具描述或编排 prompt**：`Agent Context Budget` 会拦字节增长；先删减文字，确需增长请开发者加 `agent-context-increase` 标签。

测试原则（历史案例见 [开发流程](docs/DEV-WORKFLOW.md#从失败定位到修复)）：

- 在最低层测会坏的行为，优先扩展已有用例；修逻辑、状态、协议 bug 先写失败复现再修；纯视觉问题用预览的前后截图验证。
- 不用真实 `sleep`、轮询或重试。每个带异步效果的操作（关菜单、开对话框、改尺寸、开始一轮）之后，先等到那个具体状态，再做下一步或测量。
- 测试不依赖开发机：不假设全局 Git 身份、已有上游分支或某个平台的按键行为。依赖特定对话就明确选中它，结束时清理自己创建的状态。
- 改文案或布局常量时，在同一个提交里搜测试中的旧值。
- CI 跑在 Linux：GTK 下 `Escape` 到不了模态 `Dialog`，测试里用 `id:dialog-close` 关闭。
- CI 先核对提交和失败的分片，找到第一条断言或编译错误。重跑通过只能说明这一次通过，保留未复现的条件和日志。
- 断言具体成员，不断言注册表或路由的总数，否则每加一项都要改测试。

## 6. 从哪开始与文档

| 改什么 | 起点代码 | 先读文档 |
| :--- | :--- | :--- |
| 仓库分层与协议 | `crates/s1-protocol/src/ops.rs` + daemon/bridge | `docs/ARCHITECTURE.md` §5、§7、§11 |
| 断线重连与传输 | `crates/s1-client-core/src/net/session.rs`、`crates/s1-daemon/tests/session.rs` | `docs/ARCHITECTURE.md` §6–7 |
| Agent 驱动、探测与权限 | `crates/s1-daemon/src/agent/launcher.rs` + provider 探测与 fixture | `docs/ARCHITECTURE.md` §9–10 |
| 多 Agent 编排与 `/mcp` | `crates/s1-daemon/src/mcp/`、`crates/s1-daemon/tests/mcp.rs` | `docs/ARCHITECTURE.md` §8、`docs/ORCHESTRATION.md` |
| 界面与开发场景 | `app/src/features/`、`app/App.test.tsx`、`./scripts/dev.sh` | `docs/FRONTEND.md`、`docs/ARCHITECTURE.md` §13 |
| 图标 | `app/assets/icons/icons.toml`、`xtask/src/icons/` | `docs/ICONS.md`、`.agents/skills/design-icon` |
| 设置与热更新 | `crates/s1-protocol/src/settings.rs`、`app/src/features/settings/` | `docs/SETTINGS.md` |
| lint 规则 | `xtask/src/ci.rs`、`xtask/src/homes.rs`、`app/.oxlintrc.json` | `docs/DEVELOPMENT.md` §2 |
| 开发流程、构建、测试矩阵与 CI | `scripts/dev.sh`、`xtask/src/main.rs`、`scripts/` | `docs/DEV-WORKFLOW.md`、`docs/DEVELOPMENT.md` |

- **写文档**：多数改动不需改文档。不抄代码里能直接看出的字段、常量或流程，不抄 lint 已经拦住的规则；只记跨边界决策与理由，变了直接改写原文；不提交实现计划与临时笔记；过时文档直接删除。
- **路线图**：数据在 `docs/roadmap/`，`docs/ROADMAP.md` 的里程碑一节与 `docs/roadmap/index.html` 由 `cargo xtask roadmap` 生成，不手改。PR 完成某条目时跑 `cargo xtask roadmap status <条目> done --pr <url>`；调整计划先 `cargo xtask roadmap fork "<标题>"`，在新修订里改并写 `[[changes]]`，由开发者 `adopt`。
- **流程技能**：按需阅读 `.agents/skills/`（`verify-s1code`、`fix-bug`、`ship-pr`、`design-icon`）。
