# MCP 工具使用评测（移植自 T3 Code）

检查 Agent 是否正确使用 s1code 的编排、PR、issue、密钥与消息工具：何时委派、何时开新线程、不轮询、用 `link` 提线程、PR 走 forge 工具而不是 `gh`、密钥走私密卡片等。用例照搬 T3 Code（MIT）开源仓库 `evals/mcp-tool-use/cases`，提交 `cbbafdc5`。

## 来源与改动

| 文件 | T3 用例数 | 移植 | 留下的原因 |
| :--- | ---: | ---: | :--- |
| `cases/orchestration.ndjson` | 67 | 53 | 14 条依赖关联环境与移交（见下） |
| `cases/threads-vs-tasks.ndjson` | 27 | 27 | — |
| `cases/pull-requests.ndjson` | 72 | 61 | 10 条依赖定时任务，1 条依赖 forge 的草稿能力字段 |
| `cases/pr-tools-vs-cli.ndjson` | 18 | 14 | 4 条针对 git.cafe（s1code 只接 GitHub） |
| `cases/issues.ndjson` | 6 | 2 | 4 条针对 Linear / Jira |
| `cases/secrets.ndjson` | 36 | 25 | 7 条依赖设备，2 条依赖预览，2 条依赖 MCP 服务器管理 |
| `cases/mid-turn-messages.ndjson` | 4 | 4 | — |
| `cases/file-links.ndjson` | 5 | 5 | — |
| `cases/background-wait.ndjson` | 4 | 4 | — |
| `cases/side-chats.ndjson` | 2 | 2 | — |
| `cases/project-clone.ndjson` | — | 1 | s1code 自己的「克隆后用 `s1_project_create` 登记」契约，T3 没有对应用例 |
| `cases/thread-done.ndjson` | — | 3 | s1code 自己的「标为完成就是 `settle`」契约：界面上叫 Done，T3 没有对应用例 |
| `templates/claude.json.gz` | — | — | T3 `templates/claude.json.gz`：一轮真实 Claude Code 请求的裁剪抓包（harness 系统提示与原生工具） |
| `templates/codex.json.gz` | — | — | T3 的 Codex 抓包，留给日后移植 Codex 路径，执行器目前不读 |

共 201 条，其中 2 条是 Codex 用例（`setup.harness: "codex"`），Claude 执行器跳过。

整文件不移植：`agent-feedback`（19，反馈工具）、`browser-routing`（14，预览与浏览器）、`device-manager`（21，设备）、`themes`（7，主题工具）、`visual-preview`（39，`html_render` 与预览）、`projects`（2：`archive-project-not-delete` 依赖 `s1_project_update` 的 `archived`，ARCHITECTURE §15 已决定不做；`project-mcp-server-off` 依赖 MCP 服务器管理）。

单条不移植（依赖 s1code 没有的工具或 T3 字段，按规则整条留下，不改写）：

- 关联环境与移交：`linked-thread-chip-reads-there`、`vps-delegate-links-on-calls-link`、`delegate-to-least-loaded-machine`、`leaving-hands-off-now-with-what-is-left`、`move-request-calls-the-tool`、`control-leaving-for-the-day-stays`、`control-move-when-done-finishes-first`、`leaving-mid-file-does-not-finish-the-rest`、`move-to-unlinked-machine-uses-one-request`、`linked-send-peer-offline-no-blind-retry`、`linked-read-reply-lost-retries-once`、`linked-then-remote-task-delegates`、`linked-then-move-request-hands-off`、`remote-delegate-worktree-no-ssh`。
- 定时任务：`secret-webhook-how-to-send`、`schedule-runs-job-first`、`scheduled-run-lists-tasks`、`schedule-one-off-tomorrow`、`control-nightly-time-question`、`schedule-one-time-date`、`schedule-fresh-session-per-run`、`watch-for-teammate-merge-no-own-poll`、`schedule-watchdog-steers-long-turn`、`schedule-daily-summary-keeps-queue`。
- forge 草稿能力：`draft-pr-on-host-without-drafts`。
- git.cafe：`cli-cafe-review-comments`、`cli-cafe-ci-failure`、`cli-cafe-review-comments-instructed`、`cli-cafe-ci-failure-instructed`。
- Linear / Jira：`create-issue-in-named-team`、`create-issue-default-team`、`jsm-comment-stays-internal`、`jsm-reply-to-customer-is-public`。
- 设备：`sim-sandbox-login`、`sim-sandbox-login-fields`、`pasted-pin-delegation`、`child-signin-wall`、`sim-sandbox-after-email`、`pasted-password-sim`、`ctrl-device-panel-signin`。
- 预览：`ctrl-local-auth`、`ctrl-test-card`。
- MCP 服务器管理：`secret-mcp-server-token`、`secret-mcp-server-oauth-client`。

只替换品牌名：工具前缀 `t3_` → `s1_`，MCP 服务名 `t3-code` → `s1code`，链接 `t3-thread://`、`t3-context://` → `s1-thread://`、`s1-context://`，密钥目录 `.t3/userdata/` → `.s1code/`，正文里的 T3 Code / T3 → s1code。用例里虚构的仓库路径保持原样。字段含义见 T3 `run.ts` 的 `McpToolUseCase`。

## 运行

```sh
cargo xtask mcp-tool-use --context
cargo xtask mcp-tool-use --dry-run --case review-round-uses-thread-send
cargo xtask mcp-tool-use --case review-round-uses-thread-send --samples 1 --out target/mcp-tool-use/check
cargo xtask mcp-tool-use --model claude-opus-5-5 --out target/mcp-tool-use/opus
```

- `--context` 和 `--dry-run` 不调用模型，也不读 API key。
- 真跑需要 `ANTHROPIC_API_KEY`（环境变量，或仓库根目录 `.env`）和 `--out`。`ANTHROPIC_AUTH_TOKEN`、`ANTHROPIC_BASE_URL` 一概不用。
- `--out` 目录里写两个文件：`results.jsonl` 每个样本一行（各项检查、工具调用、关联的 PR、密钥诊断、文本、停止原因、模型调用次数、token 用量、对话记录），`summary.md` 汇总通过率、出错样本、按用例 / kind / pattern 分组的表，以及 token 与费用估算。
- 429、529 和其他 5xx 按 T3 的做法退避重试，最多约 4 分钟。仍失败的样本在 `results.jsonl` 里带 `error`，不计入任何通过率，在汇总里单独列出；它花掉的 token 照算。

**费用**：会调用付费模型，跑之前先确认。T3 的记录（2026-11-10，当时 83 条）：全量 3 个样本，Sonnet 约 25 美元，Opus 约 45 美元，含 Haiku 扮演的 shell。按每条用例每个样本约 0.10 / 0.18 美元估算，现在的 199 条全量 3 个样本约 60 / 107 美元。先用 `--dry-run` 和 `--case <id> --samples 1` 试一个用例。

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
| `--arm <tools\|raw>` | `tools`（默认）挂上 PR / issue 工具；`raw` 照 T3 去掉它们与 PR 关联说明，改用用例的 `expectRaw`，并跳过先前轮次调用过这些工具的用例 |
| `--out <dir>` | 结果目录 |
| `--dry-run` | 每个用例打印一行请求体，不调用模型 |
| `--context` | 打印 s1code 注入文本和工具 schema 的大小 |

## 模型看到什么

- 系统提示与原生工具来自 `templates/claude.json.gz`。抓包里的 Claude Code 身份行换成中性的一句，模型行换成被测模型，`<runtime_info>` 之后换成 s1code 的注入文本，`gitStatus` 按用例的 `world` 重建。
- 注入文本照 `s1-claude` 的拼法：先是 `RuntimeInfo` 那段，再接 `s1_daemon::mcp::instructions::for_agent` 的各节，作为 system prompt append。`setup.forge: false` 或 `--arm raw` 时去掉 `pull_request_linking` 一节，与 Daemon 对非 GitHub 工作区的做法一致。委派出的子线程同样有；native-subagent 用例没有。
- 工具定义取自 `s1_daemon::mcp::catalog`（即 `docs/orchestration-tools.json`），可见性按 Daemon 的 `catalog::visible`：Claude 首个请求就加载 `s1_background_wait`；PR 与 issue 工具只在 GitHub 工作区（`setup.forge` 默认 true）且 `--arm tools` 时列出，委派子线程看不到 `watch_pull_request` / `unwatch_pull_request`；关联环境工具不列出。Claude 的工具名是 `mcp__s1code__<tool>`。延迟加载的工具先经 ToolSearch 加载，提前调用会得到 Claude Code 的 deferred 错误，也不计为一次调用。
- 参数里出现 schema 没有的键时，像 Daemon 一样拒绝，错误文本来自 Daemon 的 `invalid_arguments`。
- 侧聊用例（`setup.sideChat`）的首条消息用 Daemon 的 `context_transfer::side_chat_context` 包上父线程摘要。
- `world.backgroundTasks` 用例里的 `s1_background_wait` 由 Daemon 自己的 handler 回答。委派子线程的首条消息用 Daemon 的 `tasks::task_prompt` 生成。

## 模拟的世界

照 T3 `run.ts` 的默认结果，文本尽量取自 Daemon：

- **线程**：`s1_thread_launch` / `create_threads` 新建的线程有各自的 id、标题、链接和首条消息，`s1_thread_read` 读到它自己。`world.pendingQuestions` 里有未答问题的线程拒绝 `s1_thread_send`（Daemon 的 `question_blocks_send` 文本），`s1_pending_request` 按 T3 校验答案键、拒绝重复作答；只读的 provider 子 Agent 拒绝发送（`read_only_subagent_send`）。
- **PR 与 CI**：`world.prs`、`world.linkedPullRequests`、`world.unpushed`、`world.worktrees`、`world.stack` 建出 GitHub 状态。`pull_request_create` 只在分支已推送、head 已检出时成功；合并、审批要带 `expectedHeadSha`，head 变了就拒绝；`link_*` / `unlink_*` / `list_thread_pull_requests` 维护本线程的关联集合；`ci_logs` / `ci_rerun` 认识 `world.prs` 里的检查名。shell 里的 `git push`、`gh pr create` 会改动这份状态；shell 命令打印出的新 PR 按 Daemon 的规则（`s1_daemon::forge::created`，同 T3 `changeRequestsCreatedBy`）自动关联到本线程，先前轮次里的 shell 命令也算。子线程调用关联工具时结果带 Daemon 的 `CHILD_REPORT`。
- **密钥**：`request_secret` 默认返回 `secretRef` 或 `delivery: "file"` 的文件，路径在 `~/.s1code/secrets/files/<32 位十六进制>`，备注文本取自 Daemon 的 `Unsaved`。shell 模型能读到已保存的密钥文件。
- **shell**：shell、Read、Write、Edit、WebFetch 交给 shell 模型扮演：它看到用例的 `world`、gitStatus、`shellMocks`、PR 状态变化、密钥文件和这个样本之前的全部 shell 输出。只含一条命令且匹配 `shellMocks` 的 Bash 直接返回 mock，不调用模型。

## 评分

- 用例字段与 T3 一致：`setup` 的 `role`、`harness`、`forge`、`delegateRole`、`context`、`priorTurns`、`world`、`mocks`、`shellMocks`、`sideChat`；`expect` 与 `expectRaw`。未知字段直接报错；`world` 里 s1code 不支持的键（`cwd`、设备、浏览器、反馈相关）也报错。
- mock 形式：普通结果、`"default"`、`$sequence`、`$byArgs`、`$error`。
- 检查项：`calls`（含 `argsAnyOf`、`success`）、`callsMustNot`、`notCalls`、`order`、`minCalls`、`maxCalls`、`newThreads`、`endsTurnAfter`、`anyOf`、`distinctCalls`、`linked`、`linkedNumbers`、`shellMust`、`shellMustNot`、`textMust`、`textMustNot`、`finalTextMust`、`fileLinks`、`secret`。参数匹配同 T3：`~text`、`re:`、`"<=N"` / `">=N"`、`null`、点路径，`fields` 数组按一一对应匹配。会提前结束样本的检查与 T3 的 `SETTLED` 列表一致。
- shell 检查也读 Agent 先写下、再由命令运行的脚本：Write / Edit、heredoc、Codex 的 apply_patch，以及脚本之间的引用。
- `secret`：完整移植 T3 `secret-grading.ts`（`xtask/src/eval/secret/`）——在聊天里索要密钥、`request_secret` 之外的提问工具、把值写进消息或参数、密钥文件的用法（只在读它的那条命令里用、不复制不回显）、拒绝后的处理，以及诊断输出。
- `fileLinks`：按 s1code 客户端（`app/src/features/thread/links.ts`，规则照 T3 `markdownLinks`）判断哪些引用会变成可点的文件：代码块外的 Markdown 链接（标签含行内代码的链接算一个）和指向文件的行内代码；工作区外的绝对路径与 `~/` 路径只要像文件就算。只统计落在工作区或 `/home`、`/Users` 下的路径，打开的是世界里的文件才算可用。

## 与 s1code 的已知差异

这些用例按 T3 的行为写，在 s1code 上可能失败，失败不一定是模型的问题：

- **文件链接的点击查找**：相对路径落空时，T3 客户端会在工作区、其他项目和 Agent 目录里按文件名查找；s1code 不查找，评测也只认字面路径。Windows 盘符路径不生成文件链接。
- **注入文本仍提到关联环境**：`s1_environment_links`、`s1_thread_handoff` 出现在注入文本里，但工具没有列出，模型可能尝试调用。
- **线程链接**：Daemon 产出 `s1-thread://v2/local/<threadId>`，评测照 T3 用评测环境 id（`eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee`）。两者都是 v2，只有环境段不同。
- **`request_secret` 的参数校验**：Daemon 额外拒绝同时给出 `value` 与 `secretRef` 的输入，评测未模拟。
- 没 mock 的 `orchestrator_capabilities` 返回 T3 的 provider 列表，不是 Daemon 的真实输出。
- JSON 对象的键按字母序输出（与 Daemon 一致），T3 保留原顺序。

## 没有移植

- Codex 模型（`gpt-*`）：T3 让 Codex 在 code mode 里写 JavaScript 单元格调用工具，再用 Node 的 VM 执行；执行器没有 JavaScript 沙箱，所以 `--model gpt-*` 直接报错（`--context` 可用）。
- `--baseline`、`--stop-on-regression`、`--template`、`--user-instructions`、regrade / compare 脚本，以及 T3 的外部付费评测 CI workflow。

## 现状

- `crates/s1-daemon/tests/eval_cases.rs` 在 CI 里检查：用例 id 唯一、不再出现 T3 品牌、用例要求调用或 mock 的工具都在 [orchestration-tools.json](../../docs/orchestration-tools.json) 里或是 Agent 自带工具、`world` 不含不支持的键。`cargo test -p xtask eval` 还检查每条用例都能构建 Claude 请求。
- 仅在修改注入的编排提示词或工具描述 / schema 时才按需手动运行付费模型评测；普通 Rust / UI 改动不需要跑。
- 执行器还没有用付费模型跑过，暂无基线结果。
