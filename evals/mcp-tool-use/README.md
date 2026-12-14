# MCP 工具使用评测（移植自 T3 Code）

检查 Agent 是否正确使用 s1code 的编排工具：何时委派、何时开新线程、不轮询、用 `link` 提线程等。用例照搬 T3 Code（MIT）开源仓库 `evals/mcp-tool-use/cases`，提交 `a5031e5e`。

## 来源与改动

| 文件 | 用例数 | 来源 |
| :--- | ---: | :--- |
| `cases/orchestration.ndjson` | 56 | T3 `cases/orchestration.ndjson` |
| `cases/threads-vs-tasks.ndjson` | 27 | T3 `cases/threads-vs-tasks.ndjson` |
| `cases/project-clone.ndjson` | 1 | s1code 的「克隆后用 `s1_project_create` 登记」契约 |
| `templates/claude.json.gz` | — | T3 `templates/claude.json.gz`：一轮真实 Claude Code 请求的裁剪抓包（harness 系统提示与原生工具） |
| `templates/codex.json.gz` | — | T3 `templates/codex.json.gz`：Codex 的同类抓包，留给日后移植 Codex 路径，执行器目前不读 |

只替换品牌名：工具前缀 `t3_` → `s1_`，MCP 服务名 `t3-code` → `s1code`，链接 `t3-thread://`、`t3-context://` → `s1-thread://`、`s1-context://`，正文里的 T3 Code / T3 → s1code。用例里虚构的仓库路径保持原样。模板做了同样的替换；模板里 `<runtime_info>` 之后的 T3 注入文本和 `mcp__s1code__*` 工具条目在运行时都会丢掉，换成 s1code 自己的。字段含义见 T3 `run.ts` 的 `McpToolUseCase`：`kind`（bad / guard / control）、`experience`、`setup`、`expect`。

## 运行

```sh
cargo xtask mcp-tool-use --context
cargo xtask mcp-tool-use --dry-run --case review-round-uses-thread-send
cargo xtask mcp-tool-use --case review-round-uses-thread-send --samples 1 --out target/mcp-tool-use/check
cargo xtask mcp-tool-use --model claude-opus-5-5 --out target/mcp-tool-use/opus
```

- `--context` 和 `--dry-run` 不调用模型，也不读 API key。
- 真跑需要 `ANTHROPIC_API_KEY`（环境变量，或仓库根目录 `.env`）和 `--out`。`ANTHROPIC_AUTH_TOKEN`、`ANTHROPIC_BASE_URL` 一概不用。
- `--out` 目录里写两个文件：`results.jsonl` 每个样本一行（各项检查、工具调用、文本、停止原因、模型调用次数、token 用量、对话记录），`summary.md` 汇总通过率、出错样本、按用例 / kind / pattern 分组的表，以及 token 与费用估算。
- 429、529 和其他 5xx 按 T3 的做法退避重试，最多约 4 分钟。仍失败的样本在 `results.jsonl` 里带 `error`，不计入任何通过率，在汇总里单独列出；它花掉的 token 照算。

**费用**：会调用付费模型，跑之前先确认。T3 的记录（2026-11-10）：全量用例 3 个样本，Sonnet 约 25 美元，Opus 约 45 美元，含 Haiku 扮演的 shell。先用 `--dry-run` 和 `--case <id> --samples 1` 试一个用例。

| 参数 | 含义 |
| :--- | :--- |
| `--case <ids>` | 只跑这些用例，逗号分隔或重复给出 |
| `--cases <file.ndjson>` | 改读这些用例文件；默认读 `cases/` 下全部 `.ndjson` |
| `--samples <n>` | 每个用例的样本数；不给时跑 2 个，两者结果不一致再补第 3 个 |
| `--concurrency <n>` | 同时在跑的样本数，默认 8 |
| `--max-steps <n>` | 每个样本最多调用模型几次，默认 6；用例的 `maxSteps` 优先 |
| `--model <id>` | 被测模型：`claude-sonnet-5-5`（默认）、`claude-opus-5-5` |
| `--shell-model <id>` | 扮演 shell 的模型：`claude-haiku-5-5`（默认）、`claude-sonnet-5-5`、`claude-opus-5-5` |
| `--effort <level>` | `low` / `medium` / `high`（默认）/ `xhigh` / `max` |
| `--out <dir>` | 结果目录 |
| `--dry-run` | 每个用例打印一行请求体，不调用模型 |
| `--context` | 打印 s1code 注入文本和工具 schema 的大小 |

## 模型看到什么

- 系统提示与原生工具来自 `templates/claude.json.gz`。抓包里的 Claude Code 身份行换成中性的一句，模型行换成被测模型，`<runtime_info>` 之后换成 s1code 的注入文本，`gitStatus` 按用例的 `world` 重建。
- 注入文本取自 `s1_daemon::mcp::instructions::for_agent(AgentKind::Claude)`，照 `s1-claude` 的做法用空行拼起来，作为 system prompt append。委派出的子线程同样有；native-subagent 用例没有，s1code 也没有注册 SubagentStart hook，所以任务后面不追加东西。
- 工具定义取自 `s1_daemon::mcp::catalog`（即 `docs/orchestration-tools.json`），可见性按 Daemon 的 `catalog::visible`：Claude 通过 `anthropic/alwaysLoad` 在首个请求里加载 `s1_background_wait`；关联环境的四个工具只在用例写了 `setup.linkedEnvironments: true` 时列出。Claude 的工具名使用 `mcp__s1code__<tool>`（`s1code-direct` 只给 Codex）。延迟加载的工具先经 ToolSearch 加载，提前调用会得到 Claude Code 的 deferred 错误，也不计为一次调用。
- 参数里出现 schema 没有的键时，像 Daemon 一样拒绝，错误文本来自 Daemon 的 `invalid_arguments`。
- `world.backgroundTasks` 用例里的 `s1_background_wait` 由 Daemon 自己的 handler 回答（内存 Store 与 Engine，后台任务登记在 roster 里），先前轮次写 `"result": "default"` 的等待也是。
- 委派子线程的首条消息用 Daemon 的 `tasks::task_prompt` 生成；running 的任务结果带 Daemon 的 `RUNNING_TASK_NEXT`。
- 没 mock 的 s1code 工具按 T3 的规则给出结果：`s1_thread_launch` / `create_threads` 新建的线程有各自的 id（`00000000-0000-4000-8000-00000000000N`）、标题和首条消息，之后 `s1_thread_read` 读到的是它自己的；没有首条消息的线程是 idle。其余工具返回 `{"ok": true}`。
- shell、Read、Write、Edit、WebFetch 交给 shell 模型扮演：它看到用例的 `world`、gitStatus、`shellMocks` 和这个样本之前的全部 shell 输出。只含一条命令且匹配 `shellMocks` 的 Bash 直接返回 mock，不调用模型。

## 移植范围

照 T3 `run.ts` 移植、限于用例用到的部分：

- 用例字段：`id`、`area`、`kind`、`pattern`、`experience`、`rule`、`privacy`、`setup`、`prompt`、`promptContext`、`expect`、`maxSteps`、`source`、`notes`；`setup` 的 `role`（top / delegated-child / native-subagent）、`harness`、`linkedEnvironments`、`delegateRole`、`context`、`priorTurns`（含 `result` 与 `resultFile`）、`world`、`mocks`、`shellMocks`。未知字段直接报错，避免检查被悄悄忽略。
- mock 形式：普通结果、`"default"`、`$sequence`、`$byArgs`、`$peerFailure`、`$error`。
- 检查项：`calls`（含 `argsAnyOf`、`success`）、`callsMustNot`、`notCalls`、`order`、`minCalls`、`maxCalls`（`|` 分隔的备选合并计数）、`newThreads`、`endsTurnAfter`、`anyOf`、`shellMust`、`shellMustNot`、`textMust`、`textMustNot`、`finalTextMust`。参数部分匹配：`~text` 不分大小写的子串，`re:` 区分大小写的正则（支持 lookaround），`"<=N"` / `">=N"` 数值界，`null` 匹配缺失的键，键可以是点路径。`notCalls`、`callsMustNot`、`shellMustNot`、`maxCalls`、`textMustNot` 一旦失败就提前结束样本。
- shell 检查也读 Agent 先用 Write / Edit 写下、再由命令运行的脚本。
- 循环、ToolSearch、样本数自适应、并发、重试、`results.jsonl` 与 `summary.md` 的格式。

没有移植：

- Codex 模型（`gpt-*`）。T3 让 Codex 在 code mode 里写 JavaScript 单元格调用工具，再用 Node 的 VM 执行；执行器没有 JavaScript 沙箱，所以 `--model gpt-*` 直接报错（`--context` 可用）。GPT 当 shell 模型（经 CLIProxyAPI）同样不支持。
- 设备、预览、密钥（`request_secret`）、文件链接、反馈、PR / CI / issue 工具的模拟和对应检查（`device`、`secret`、`fileLinks`、`linked`、`distinctCalls` 等），以及 `--arm`、`--baseline`、`--stop-on-regression`、`--template`、`--user-instructions`、regrade / compare 脚本。这些用例都不在本目录。
- shell 检查只跟踪 Write / Edit 写下的脚本；T3 还解析 heredoc、Codex 的 apply_patch 和脚本之间的 import。
- JSON 对象的键按字母序输出（与 Daemon 一致），T3 保留原顺序。

## 与 s1code 的已知差异

- 线程链接：用例要求 `s1-thread://v2/<environmentId>/<threadId>`（T3 的格式，评测环境 id 为 `eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee`），有 3 个用例明确禁止 `s1-thread://v1/`。执行器照 T3 生成 v2 链接，但 Daemon 的 `thread_link` 现在产出的是 `<s1-thread://v1/<threadId>>`。两边需要统一（改用例或改 Daemon）；在那之前，这些用例衡量的是 T3 的链接格式。
- 上下文 chip：s1code 的输入框把 `[标题](s1-context://v1/thread/<id>)` 原样发给 Agent，没有 T3 的 `<t3_context>` 投影。3 个 `promptContext` 用例要靠投影里的 `threadId` 与 `environmentId`，执行器暂用 T3 的投影（改名为 `s1_context`、`s1_thread_read`），文本在 `xtask/src/eval/context.rs`，等 s1code 有了自己的投影再换。
- `$peerFailure` 的失败文本取自 T3 的 `PeerMcpClient`（关联环境还没实现），用 Daemon 的 `FailurePayload` 包装返回。
- GitHub 工作区已挂载 PR 关联和读取工具。评测尚未模拟 GitHub 服务，仍将先前轮次里的 PR 工具调用按 `mcp__s1code__<tool>` 原样回放。
- 没 mock 的 `orchestrator_capabilities` 返回 T3 的 provider 列表（`claudeAgent`、`codex` 等），和用例里 mock 的形状一致，不是 Daemon 的真实输出。

## 现状

- `crates/s1-daemon/tests/eval_cases.rs` 在 CI 里检查：用例齐全、不再出现 `t3_` 工具名、点到的工具要么在 [orchestration-tools.json](../../docs/orchestration-tools.json) 里，要么是尚未挂载的工具（关联环境、移交、PR 工具），要么是 Agent 自带的工具。
- 仅在修改注入的编排提示词或工具描述/schema 时才按需手动运行付费模型评测；普通 Rust/UI 改动不需要跑。仓库只移植了用例集与 Rust 执行器，未移植 T3 的外部付费评测 CI workflow（当前 GitHub Actions 仅运行 `ci.yml` 离线检查与 `agent-context-budget.yml` 字节预算检查）。
- 依赖尚未挂载工具的用例，要等对应功能（M3 关联环境、PR 工具）上线后才能跑通。
- 执行器已移植为 `cargo xtask mcp-tool-use`（Rust，代码在 `xtask/src/eval/`），只支持 Claude 模型。单元测试覆盖评分规则、每个用例都能构建 Claude 请求，以及用脚本化模型走完的工具循环；还没有用付费模型跑过，暂无基线结果。
