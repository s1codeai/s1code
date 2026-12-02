# 编排实测：真实 Claude Code 与 Codex

日期 2026-12-01。分支 `t3/research-t3code-agent-orchestration`，提交 `981a02e` 的 Daemon 构建。用隔离的 `--home`（scratchpad 临时目录）与单独的 socket 启动，不触碰用户正在运行的 `~/.s1code` Daemon。本机 Claude Code 2.1.332、Codex 0.172.0，均已登录。

## 结果

| 场景 | 过程 | 结论 |
| :--- | :--- | :--- |
| Claude 调用 `orchestrator_capabilities` | Claude 按注入的规则先用 ToolSearch 加载延迟工具，再通过 HTTP `/mcp`（Bearer）调用，返回 `claude, codex` | `initialize` 的 `appendSystemPrompt`、`mcp_set_servers` 注册 HTTP 服务、凭证校验都生效 |
| Claude → Codex，`mode: wait` | Claude 照规则先调一次能力，再以 wait 模式派给 Codex；Codex 子线程回复 PONG，结果在同一轮返回；Claude 用原样的 `link` 提到子线程 | 跨 provider 委派、wait 等待、子线程链接都照 T3 工作 |
| Claude → Codex，`mode: async` | Claude 派发后说明「不轮询，完成会唤醒」并结束本轮；Codex 回复 PING；Daemon 把 `Delegated task … [completed]:\nPING` 作为唤醒消息投给父线程；Claude 被唤醒后回复 `GOT PING` | 异步委派、`next` 文案、唤醒投递、交付状态 `delivered` 全部生效 |
| Codex → Claude（haiku），`mode: wait` | Codex 通过 `s1code` 调能力，通过 `s1code-direct` 调 `delegate_task`；Claude 子线程回复 PANG；Codex 回复 `GOT PANG` | Codex 的 `additionalContext` 注入、HTTP `mcp_servers` 配置、direct 注册都生效 |

## 任务表记录

```text
tsk_01M8QWJRHESX8MM70Y6RDFAQVM|completed|always|delivered|codex|PING
tsk_01M8QWJ0QMNHY3993P0SDQK8S6|completed|settled_only|delivered|codex|PONG
```

## 观察

- 两个 Agent 都严格遵守了「每线程首次委派前先调一次 `orchestrator_capabilities`」与「不轮询」两条规则，说明 T3 的原文规则在 s1code 上同样有效。
- Codex 读取用户的 AGENTS.md（含 rtk 说明）不影响编排。
- 界面还没有把 `delegate_task` 渲染成委派行，目前显示为通用工具调用；唤醒消息显示为用户消息。这两项在前端实现时处理。
