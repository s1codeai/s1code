# s1code Agent 指南

本文件用中文。语言规范按读者划分，`cargo xtask check-doc-lang` 强制拦截：

- **中文（给开发者读）**：本文件、`docs/` 下的架构、界面、设置、编排、路线图、评审、`research/`、`spikes/` 文档，`evals/` 与 `app/assets/` 的 README。评审与讨论也用中文。
- **英文（给 Agent 读或进入代码）**：`docs/DEVELOPMENT.md` 运行手册、`.agents/skills/` 技能、`CLAUDE.md`、PR 模板；代码、标识符、日志、测试名、默认界面文案（`zh-CN` 走 i18n）、提交信息、PR 标题与正文。
- 中文文档里的代码、路径、命令、标识符与产品名保持原文并放进反引号；新增文档先按上面归类。

## 1. 项目与原则

s1code 是极简、轻量的多 Agent 编程工作台，由无头 Rust Daemon（`s1-daemon`）与 Native Shell（NSH）TSX 客户端构成，直接驱动本机已安装的 coding agent。

- **简单优先 & YAGNI**：MVP 优先，不为「架构好看」引入机制；先搞清真正约束，用最小、务实模型兑现开发者意图。
- **规则可覆盖**：本文件是强默认约定；与眼前任务冲突时大声说明，等开发者确认后再破例。

## 2. 危险操作

1. **绝不碰 `~/.s1code`**：那是用户正在使用的真实数据，打包版应用 Daemon 也连着它（此前未设 `scene` 的测试曾归档用户真实对话）。原生窗口用 `./scripts/native.sh <port>`，真实截图用 `./scripts/shots.sh <name>`；手动起 Daemon 用短临时 `S1_HOME`（macOS socket 路径上限约 104 字节），不要共用固定 `S1_SOCKET`。
2. **绝不按名字或路径匹配杀进程**：禁用 `pkill -f`、`pgrep | kill` 等（会误杀其他会话或用户进程）。只停自己启动并记下 PID 的进程，或自己创建的 socket 的监听进程（`lsof -t -- "$socket"`）。
3. **绝不占 `8790` 端口**：NSH 开发会话按端口加锁，用户常在 `8790` 运行 `nsh run`。Web 预览用 `./scripts/web.sh [port]`，原生用 `./scripts/native.sh <port>`。
4. **绝不跑不带参数的 `nsh test`**：它会执行全部 `*.test.tsx` 含连真实数据的测试。无头场景测试一律用 `cargo xtask test-app <file>...`；新测试的 `open()` 须在调用处以对象字面量写出 `storage: { scene: "final" }`（`live`、`manual`、`final` 之一），确需连真实 Daemon 的登记到 `xtask/src/live_tests.rs` 的 `LIVE_TESTS` 并只走 `./scripts/shots.sh`。

## 3. 改全每个面

最常见缺陷是只改通测试的那一条路径。交付前逐条核对，并在回复中说明哪些适用及验证证据：

- **Agent**：Claude Code、Codex、agy（Gemini）、通用 ACP——每个都要有明确结论，哪怕是「不支持」。
- **语言**：`en` 与 `zh-CN` 同步更新；界面布局先看英文（英文通常更长）。
- **分层**：协议改动按 `s1-protocol` → `s1-daemon` → `s1-client-core` → `app/ext/s1-native` → `app/` 核对。
- **入口**：左栏、`⌘K` 搜索、设置页、右键菜单；修一处不等于修全。
- **客户端**：macOS 原生窗口与 Web 两条渲染路径，布局、焦点与快捷键按需核对（Web 只有固定场景）。
- **反向状态与断线重连**：有进必有出且可见（如归档/取消归档）；Daemon 断线重连后补齐、审批、线程状态正确。
- **文档**：检查本次改动是否让现有文档不再准确。

## 4. 工程约定

- **机械检查**：代码零注释（含文档代码块）、文案走 `t(key)` 与 `en`/`zh-CN` 同步、crate 依赖方向、UI 仅在 `app/src/ui/` 引 `nsh/base` 且禁用 `nsh-longbridge`、颜色角色、`open()` 场景校验、危险命令拦截均由 `cargo xtask lint` 与 CI（含 `clippy -D warnings`、`allow_attributes`）拦截，按诊断信息修复。Rust 确需豁免 lint 时先征得开发者同意，再写 `#[expect(lint, reason = "…")]`。
- **状态与协议边界**：业务状态全在 Rust（`s1-client-core`），TSX 只管界面状态；复杂度留在适配层，编排保持纯逻辑，视图保持简单；Rust core 与 Daemon 只发类型化代码与参数，不发句子。
- **Shell 分类与用户配置**：判断 shell 命令类别一律走 `s1_protocol::shell::effective_words`（兼容 `rtk` 改写）；Agent 默认继承本机 `~/.claude`、`~/.codex` 配置（含 hooks），不靠禁用用户配置来「修」问题。
- **Agent 接入**：走官方接口并严格遵守 ACP（共用 ACP 层不按厂商分支），诚实声明能力、只暴露原生权限档位（保留只读自动放行）、后台探测保持被动、行为靠真实录制回放验证；细则见 `docs/ARCHITECTURE.md` §9–10。

## 5. 验证

全量核验由 CI 完成（PR、推送 `main`、`workflow_dispatch`）；commit 与 push 前不跑全量检查，也不等 CI。本地只跑最小相关检查（完整矩阵见 `docs/DEVELOPMENT.md` §2）：

- **静态快检**：`cargo xtask lint`（聚合 `check-comments`、`check-i18n`、`check-deps`、`lint-app`、`dev-commands`、`check-doc-lang`）。
- **日常用 Web**：日常开发在浏览器里做，允许构建 Web WASM，不构建或安装 macOS 原生 app。`./scripts/web.sh` 当前支持固定场景与 TSX 热更新；真实 Agent 与 Fake Agent（`S1_FAKE_AGENT=1`，发 `/help` 看场景目录）都应通过隔离的开发 Daemon 在浏览器里验证，Web 直连（`--dev-ws`）尚未实现。仅 macOS 专属改动（原生窗口、焦点、快捷键、IME）才用 `./scripts/native.sh <port>`。
- **局部迭代**：`cargo test -p <crate>` · `cargo xtask test-app app/App.test.tsx` · `./scripts/live-e2e.sh` · `./scripts/shots.sh <name>`。
- **CI 等价**：`cargo xtask ci`、`cargo xtask check-app`（检查 `nsh build` 警告，两项豁免见 `docs/DEVELOPMENT.md` §2）；只在复现 CI 失败或开发者要求时本地跑。
- **测试原则**：在最低层测会坏的行为，优先扩展已有用例；修逻辑、状态、协议 bug 先写失败复现再修；纯视觉问题用前后截图验证；不用真实 `sleep`/轮询/retry，改等具体事件或信号。

## 6. 从哪开始与文档

| 改什么 | 起点代码 | 先读文档 |
| :--- | :--- | :--- |
| 仓库分层与协议 | `crates/s1-protocol/src/ops.rs` + daemon/bridge | `docs/ARCHITECTURE.md` §5、§7、§11 |
| 断线重连与传输 | `crates/s1-client-core/src/net/session.rs`、`crates/s1-daemon/tests/session.rs` | `docs/ARCHITECTURE.md` §6–7 |
| Agent 驱动、探测与权限 | `crates/s1-daemon/src/launcher.rs` + provider 探测与 fixture | `docs/ARCHITECTURE.md` §9–10 |
| 多 Agent 编排与 `/mcp` | `crates/s1-daemon/src/mcp/{catalog.rs,tools/}`、`tests/mcp.rs` | `docs/ARCHITECTURE.md` §8、`docs/ORCHESTRATION.md` |
| 界面与固定场景 | `app/src/features/`、`app/App.test.tsx`、`./scripts/web.sh` | `docs/FRONTEND.md`、`docs/ARCHITECTURE.md` §13 |
| 设置与热更新 | `crates/s1-protocol/src/settings.rs`、`app/src/features/settings/` | `docs/SETTINGS.md` |
| 构建、测试矩阵与 CI | `xtask/src/main.rs`、`scripts/` | `docs/DEVELOPMENT.md` |

- **写文档**：多数改动不需改文档，不抄代码里能直接看出的字段、常量或流程；只记跨边界决策与理由，变了直接改写原文；不提交实现计划与临时笔记，保留 `docs/research/`、`docs/spikes/`、`docs/REVIEW.md`、`docs/ROADMAP.md`。
- **路线图**：数据在 `docs/roadmap/`，`docs/ROADMAP.md` 的里程碑一节与 `docs/roadmap/index.html` 由 `cargo xtask roadmap` 生成，不手改。PR 完成某条目时跑 `cargo xtask roadmap status <条目> done --pr <url>`；调整计划先 `cargo xtask roadmap fork "<标题>"`，在新修订里改并写 `[[changes]]`，由开发者 `adopt`。已采纳修订带封印，lint 拦截改动。
- **流程技能**：按需阅读 `.agents/skills/`（`verify-s1code`、`fix-bug`、`ship-pr`）。
