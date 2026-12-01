# MCP 工具使用评测（移植自 T3 Code）

检查 Agent 是否正确使用 s1code 的编排工具：何时委派、何时开新线程、不轮询、用 `link` 提线程等。用例照搬 T3 Code（MIT）开源仓库 `evals/mcp-tool-use/cases`，提交 `a5031e5e`。

## 来源与改动

| 文件 | 用例数 | 来源 |
| :--- | ---: | :--- |
| `cases/orchestration.ndjson` | 56 | T3 `cases/orchestration.ndjson` |
| `cases/threads-vs-tasks.ndjson` | 27 | T3 `cases/threads-vs-tasks.ndjson` |

只替换品牌名：工具前缀 `t3_` → `s1_`，MCP 服务名 `t3-code` → `s1code`，链接 `t3-thread://`、`t3-context://` → `s1-thread://`、`s1-context://`，正文里的 T3 Code / T3 → s1code。用例里虚构的仓库路径保持原样。字段含义见 T3 `run.ts` 的 `McpToolUseCase`：`kind`（bad / guard / control）、`experience`、`setup`、`expect`。

## 现状

- `crates/s1-daemon/tests/eval_cases.rs` 在 CI 里检查：用例齐全、不再出现 `t3_` 工具名、点到的工具要么在 [orchestration-tools.json](../../docs/orchestration-tools.json) 里，要么是尚未挂载的工具（关联环境、移交、PR 工具），要么是 Agent 自带的工具。
- 依赖尚未挂载工具的用例，要等对应功能（M3 关联环境、PR 工具）上线后才能跑通。
- 跑真实模型的执行器还没有移植。T3 的执行器是 TypeScript（3,579 行），要用付费模型与 API key；s1code 不引入 Node 工程，执行器计划用 Rust 写在 `xtask` 里，读取本目录的用例、Daemon 编译时嵌入的注入文本与工具定义。跑一次全量的成本照 T3 的记录：3 个样本时 Sonnet 约 25 美元、Opus 约 45 美元，执行前需要确认。
