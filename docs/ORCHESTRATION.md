# s1code 多 Agent 编排方案

> **状态**：提案 v2（2026-12-01），尚未实现。确认后并入 [ARCHITECTURE.md](./ARCHITECTURE.md) §8 与 [ROADMAP.md](./ROADMAP.md) M2。依据见 [research/t3code-orchestration.md](./research/t3code-orchestration.md)。
> **方针**：以 T3 Code 已验证的编排为基线移植，工具语义、返回字段、唤醒与权限规则、prompt 措辞都照 T3。只删两类东西：s1code 没有的功能，以及不影响 Agent 行为的字节。服务端状态不占上下文，全部保留。
> **v1 → v2**：v1 把编排压到两个工具，删掉了 T3 的核心能力。逐项复盘见 §1。

---

## 0. 结论

1. **T3 的编排核心全部保留。** 一共 13 个工具：4 个编排工具（`orchestrator_capabilities`、`delegate_task`、`task_status`、`task_cancel`），8 个线程工具（列表、读、发、等、打断、新建、批量新建、代答问题），以及 Claude 用的 `s1_background_wait`。`async` 与 `wait`、逐个子任务唤醒（同批合并）、16 KB 内联结果、权限不越级、子任务可按任务要求继续派发，都和 T3 一致。
2. **只做四类精简，都不改变 Agent 的行为：**
   - s1code 没有的功能（PR、浏览器预览、设备、Issue、定时、密钥、关联环境等），连工具带说明一起不挂。
   - 保留的工具里，属于这些功能的参数不带。
   - 所有工具都按 T3 #25423 的规则压缩 schema。T3 自己只压缩了 66 个工具中的 3 个（#25785 的说明里提到）。
   - 注入的说明只写给已挂载的工具。T3 也这么做：「Instructions for unavailable tools would steer the model away」。
3. **体积实测。** 13 个工具的 schema 共 9,178 字节，Claude 注入文本 2,605 字节，合计约 11.8 KB；T3 当前约 63.5 KB（6,245 + 57,321），约为它的 18%。Claude 下 MCP 工具延迟加载，每轮常驻的只有 2.6 KB 注入文本。编排规则的第一段一字未删，只把 `t3_` 换成 `s1_`。
4. **服务端状态全部保留。** T3 的 8 种任务状态、`workState`、交付状态、唤醒策略、批次与代数、待答问题与待批审批、实际运行的模型，都进 Daemon 和界面。它们不进 Agent 的上下文，只通过工具返回值按需露出，而返回值本来就是 T3 的格式。
5. **机制只加不减。** Daemon 在 T3 之外再加三项：嵌套深度上限、超出并发时排队（不报错）、上下文预算棘轮。这些不占上下文，也不收窄 Agent 能做的事。
6. **前端照 T3。** `@模型` 插入 `model:<实例>/<模型>` 纯文本，`@线程` 插入 markdown 链接，服务端都不解析。
7. **评测直接移植 T3 的 `evals/mcp-tool-use`（MIT）。** 约 66 个用例与保留的工具对应，按名称替换后就能跑。

---

## 1. v1 哪里删过头了

| v1 的删减 | 会出的问题 | v2 |
| :--- | :--- | :--- |
| 去掉 `task_status` | 超过 16 KB 的结果只能去读落盘文件；上下文压缩后无法重读结果；唤醒消息排在用户消息后面时，Agent 无法确认任务是否已结束；Stop 之后 T3 的提示就是让 Agent 用 `task_status` 检查；子任务在等提问、等审批的状态也看不到 | 恢复，原文照搬 |
| 去掉 `orchestrator_capabilities`，把模型目录写进参数描述 | 描述随工具每轮常驻，查询工具只在用时付费，反而更费上下文；丢了 options（如 effort 的可选值）、runtimeModes、constraints、继承的设置，跨 provider 时没有判断依据 | 恢复 |
| 去掉 `wait` | 「这一轮就要结果」被迫多走一轮；T3 已经用 `t3-code-direct` 单独注册解决了 Codex 的轮询问题（#30019） | 恢复，并照搬 direct 注册 |
| 线程工具全部去掉 | 用户贴一个线程 id 问情况、「开个新线程做 X」、给另一个线程发消息、看子线程的过程，全都做不到；T3 有 27 个以上的用例在保护这些行为 | 恢复 8 个 |
| 子线程不挂工具 | 任务里明确要求子任务开后续线程或发起异步检查时做不到（`tt-child-authorized-thread`、`child-async-delegate-keeps-working`） | 恢复，Daemon 加深度上限 |
| 去掉 `runtimeMode` | 用户要求「子任务要经过我审批」时无法表达 | 恢复，越级由 Daemon 拒绝 |
| 去掉代答问题 | 子任务的提问只能等人回答，父 Agent 帮不上忙 | 恢复 `s1_pending_request`，仍不能批准权限 |
| 用「状态推送」代替查询 | 每条用户消息都多一段上下文，而且没有经过验证 | 删除这个设计 |
| 超过并发上限就报错 | 「起 20 个 worker」这种请求会失败（`worker-counts-per-model`） | 改为排队 |
| `shared` 写入串行 | 并行调研也被迫串行，因为 Daemon 无法预知子任务会不会写文件 | 删除，照 T3 |
| `@agent/model` 格式 | 偏离 T3 已验证的措辞和用例 | 改回 `model:<实例>/<模型>` |
| 系统块重写为 105 tokens | 丢掉了 T3 用 83 个用例换来的规则 | 改为 T3 原文，按工具裁剪 |

---

## 2. 精简的判断标准

一项内容要删，必须满足下面任一条件：

1. **它服务的功能 s1code 没有**（PR、预览、设备、Issue、定时、密钥、关联环境、Claude Workflow 管理、结构化输出等）。功能上线时，把对应的 T3 工具和说明一起加回来。
2. **删掉后 Agent 看到的语义不变**：schema 压缩、参数广告只保留一种形式（解码仍兼容两种）、驱动名与实例名重复时去掉一个。

以下内容一律保留：

- 服务端状态与界面状态，它们不占上下文。
- T3 在 eval 里证明有效的规则和措辞，哪怕看上去可以写得更短。T3 的 #24850 就是先有 85 个用例才开始删的。

---

## 3. 结构

```mermaid
flowchart LR
    subgraph CL["客户端"]
        CMP["输入框<br/>@ 菜单：模型 · 线程"]
        TL["时间线 · 工作台子任务<br/>状态与实际模型"]
        DOCK["审批停靠<br/>含子任务的审批与提问"]
    end
    subgraph D["s1-daemon"]
        ORC["编排器<br/>任务状态 · 唤醒批次 · 交付"]
        BR["mcp-bridge（stdio）<br/>13 个工具"]
        LIM["机制加固<br/>深度 · 并发排队 · 档位不越级"]
    end
    subgraph P["任意线程的 Agent"]
        PC["Claude Code<br/>appendSystemPrompt + mcp_set_servers"]
        PX["Codex<br/>additionalContext + s1 / s1-direct"]
    end
    K["子线程<br/>同样挂工具（subagent 标记）"]
    CMP -->|message.send| ORC
    ORC -->|启动并注入| P
    P -->|工具调用| BR
    BR -->|Unix socket + token| ORC
    ORC --> LIM
    ORC -->|新建子线程| K
    K -->|终态 · 提问 · 审批| ORC
    ORC -->|唤醒：结果内联 ≤16KB| P
    ORC --> TL
    ORC --> DOCK
```

---

## 4. 工具

### 4.1 M2 保留的 13 个

名称规则：编排核心 4 个与 `create_threads` 保持 T3 原名，`t3_` 前缀换成 `s1_`。前缀能让模型区分「s1code 的线程」和代码里的 thread，T3 的 `tt-control-*` 用例就在防这种混淆。描述全部照搬 T3，只把 T3 换成 s1code。

| s1code | T3 原名 | 作用 | 相对 T3 去掉的参数 | 字节 |
| :--- | :--- | :--- | :--- | ---: |
| `orchestrator_capabilities` | 同名 | 列出 provider、模型、选项、运行模式；`search` 查其余 | `environmentId` | 327 |
| `delegate_task` | 同名 | 派发一个子任务，`async` 或 `wait`（≤45 秒） | `target.environmentId`、`target.projectId`、`target.driverKind`、`interactionMode`；`runtimeMode` 去掉 s1code 没有的 `auto` | 1,718 |
| `task_status` | 同名 | 读一个子任务的状态与结果，读到即标记已送达 | — | 405 |
| `task_cancel` | 同名 | 级联停止一个子任务 | 描述里删去「its PR watches」 | 364 |
| `s1_thread_list` | `t3_thread_list` | 列线程 | `environmentId`、`settled`、`snoozed` | 544 |
| `s1_thread_read` | `t3_thread_read` | 读任意线程的消息或过程，可分页 | `environmentId` | 909 |
| `s1_thread_send` | `t3_thread_send` | 给任意线程发消息：auto / queue / steer / restart，`freshContext` | `environmentId`、`outputSchema` | 783 |
| `s1_thread_wait` | `t3_thread_wait` | 等某个线程的一轮结束，可连带等它的子任务 | `environmentId`、`untilOutput` | 526 |
| `s1_thread_interrupt` | `t3_thread_interrupt` | 打断顶层线程（子任务用 `task_cancel`） | `environmentId` | 395 |
| `s1_thread_launch` | `t3_thread_launch` | 用户要求时新建一个顶层线程，可带 worktree | `attachments`、`delegatedFrom`、`workflowRun`、`scratch`、`outputSchema`、`interactionMode`、`environmentId`、`workspaceStrategy.repositories` | 1,637 |
| `create_threads` | 同名 | 在当前 checkout 批量新建顶层线程 | `target.environmentId` 等 | 689 |
| `s1_pending_request` | `t3_pending_request` | 列出、读取、代答线程里的提问；不能批准权限 | `environmentId` | 477 |
| `s1_background_wait` | `t3_background_wait` | 让线程在后台命令跑完前保持 Working，结束时唤醒 | — | 404 |
| **合计** | | | | **9,178** |

完整 schema 见附录 A。参数说明照搬 T3。`target.options` 只广告对象形式，解码时仍接受数组形式（T3 两种都收，因为有的 provider 会发数组）。

### 4.2 随功能加回

| 工具 | 随哪一阶段 | 依据 |
| :--- | :--- | :--- |
| `s1_thread_update`（改名）、`s1_thread_organize`（先只做归档）、`s1_thread_search`、`s1_thread_configure`、`s1_queue` | Phase 2，与对应的界面功能同时上线 | 线程管理，不是编排核心 |
| `s1_worktree_status`、`s1_worktree_list`、`s1_worktree_handoff` | Phase 2「完整 Worktree 工作流」 | ROADMAP Phase 2 |
| `t3_thread_transfer`（fork / merge_back）、`t3_workflow_stop`、`t3_submit_output` 与 `outputSchema` | Phase 3 | 自动化与 Claude Workflow 管理 |
| `t3_environment_links/link/unlink`、`t3_thread_handoff`，以及各工具的 `environmentId` | M3 / M4 远程环境 | T3 的关联环境委派（#16719）就是现成的模型 |
| PR 与 CI、Issue、`schedule_task` | Phase 3「PR / Issue 监控、定时任务」 | 加回时连同 T3 的 PR 链接规则（约 1.2 KB） |
| `request_secret`、`send_to_user` | 视需要提前 | 不属于编排，但 T3 有用例证明它们有效（`secrets.ndjson`、`mid-turn-messages.ndjson`） |

不在 s1code 规划内的：浏览器预览、设备、HTML 渲染、主题、项目管理、附件、反馈。

### 4.3 返回值

照 T3 的 `OrchestratorMcpDelegateTaskResult`（`packages/contracts/src/orchestratorMcp.ts:219`），去掉远程字段：

`taskId`、`childThreadId`、`link`、`childRunId`、`status`（queued / starting / running / waiting / completed / failed / cancelled / interrupted）、`workState`（working / waiting_for_children / result_available）、`hasPendingChildRuns`、`latestTerminalRunId`、`latestTerminalStatus`、`latestTerminalSummary`、`providerInstanceId`、`model`、`executedModel`、`options`、`summary`、`hasPendingQuestion`、`pendingApproval`、`waitTimedOut`、`next`。

运行中任务的 `next` 用 T3 原文：

```text
Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.
```

报错照 T3 的错误码与文案：`parent_not_active`、`runtime_mode_escalation_denied`、`invalid_request`、provider 不可用等。s1code 只新增一个 `depth_limit`，文案为 `Delegation depth limit reached. Do this task yourself.`。

---

## 5. 状态模型（全部保留）

这些状态都在 Daemon 与界面里，不进 Agent 的上下文。

### 5.1 子任务

```mermaid
stateDiagram-v2
    [*] --> queued: delegate_task（超出并发时排队）
    [*] --> starting: delegate_task
    queued --> starting
    starting --> running: provider 开始本轮
    running --> waiting: 提问或审批
    waiting --> running: 父 Agent 代答问题 / 用户回答或批准
    running --> completed
    running --> failed
    running --> interrupted: 停止父线程
    queued --> cancelled: task_cancel
    starting --> cancelled: task_cancel
    running --> cancelled: task_cancel
    waiting --> cancelled: task_cancel
    completed --> [*]
    failed --> [*]
    interrupted --> [*]
    cancelled --> [*]
```

| 字段 | 取值 | 用途 |
| :--- | :--- | :--- |
| `status` | 上图 8 种 | 界面状态、唤醒判断 |
| `workState` | working / waiting_for_children / result_available | 一轮结束但它自己的子任务还在跑时不算完成 |
| `completionWake` | always / settled_only | `async` 为 always；`wait` 为 settled_only，等待超时后升级为 always |
| `completionDelivery` | pending / claimed / delivered | 结果已经被 `task_status` 或 `s1_thread_read` 读过的，唤醒时不再重复投递 |
| `pendingQuestion`、`pendingApproval` | 请求 id、类别、所属 run | 父线程审批停靠显示；`wait` 遇到时结束等待 |
| `model`、`executedModel` | 请求的模型 / provider 报告实际运行的模型 | 界面同时显示两者，不一致时提示 |
| `role`、`isolation`、`runtimeMode`、`title` | 派发参数 | 界面标签与审计 |
| `clientRequestId` 回执 | 命令 id | 重试幂等 |
| `depth` | 1、2 | 深度上限 |
| `worktreePath`、`branch` | worktree 子任务 | 回报与清理 |

### 5.2 父线程的唤醒批次

每个父 run 维护一个 `delegatedCompletion`：`disposition`（open / closed）、`nextGeneration`，以及 `delivery { generation, messageId, taskIds }`。一个子任务到达终态时，如果当前没有在途的投递，就分配新一代 id，把所有已终态且未送达的兄弟任务一起放进同一条唤醒消息。provider 确认收到后，标记为已送达，再为这段时间里新完成的任务预留下一代。这一套照 `Orchestrator.ts:2301` 实现。

### 5.3 线程状态

`ThreadStatus` 从现有的 8 种（`crates/s1-protocol/src/model.rs:18`）扩展为 T3 的集合：idle、queued、starting、running、waiting、completed、interrupted、failed、cancelled，另加 s1code 已有的 `waiting_children`、`waiting_approval` 两个细分状态，供界面使用。`DelegationStatus` 从 5 种扩展为 8 种。

### 5.4 数据模型改动

M2 还没有实现，schema 尚未发布，可以直接改：

- `delegations`：补齐 §5.1 的字段；`access` 列删除（见 §11 第 2 条），`isolation` 保留。
- 新增 `delegation_deliveries`（或作为父 run 的 JSON 列）保存 §5.2 的批次。
- `ItemBody::Delegation` 增加 `model`、`executed_model`、`role`、`isolation`、`work_state`、`title`。

---

## 6. Prompt

### 6.1 与 T3 原文逐句对照

| T3 原文（摘要） | v2 | 原因 |
| :--- | :--- | :--- |
| 第一段五条：原生子 Agent 与 `delegate_task` 的分工、先调能力、新一轮审查要新派发、不轮询、子任务自己干活 | **原样保留** | 编排核心，每句都有对应用例（调研文档 §6.2） |
| `t3_thread_launch` 与 `create_threads` 只在用户要求新线程时使用，worktree 基准分支规则 | 保留，改名 | 两个工具都保留 |
| 给了线程 id 先读再答 | 保留前半句 | 后半句的 `t3_thread_organize` 不挂 |
| 回复里用 `link` 提线程 | 保留 | — |
| T3 tools may load late | 保留，改名 | Claude 下工具延迟加载 |
| 关联环境、跨机器 handoff、链接请求 | 删除 | M3 再加 |
| `request_secret` 与 sudo、`schedule_task`、`t3_mcp_server_update` | 删除 | 工具不挂 |
| Visuals and preview 整节、设备、浏览器 | 删除 | 不在规划内 |
| PR 链接规则（约 1.2 KB） | 删除 | Phase 3 随 PR 工具加回 |
| Claude：Background work you wait on | 保留，改名，删去 PR 半句 | `s1_background_wait` 保留 |
| Claude：send_to_user | 删除 | 工具不挂；见 §4.2 |
| `<runtime_info>` | 不在本方案范围 | 不属于编排；s1code 需要时单独加 |

### 6.2 注入全文

第一段（1,512 字节；Codex 作为 `additionalContext` 的第 1 条）：

```text
## s1code orchestration

Ordinary coding tasks need no s1code tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. A native type on another provider's model counts too. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `s1_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `s1_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to.
```

第二段（801 字节；Codex 的第 2 条）：

```text
- `s1_thread_launch` and `create_threads` make new top-level threads, only when the user asks for a new thread. "Subagent", "delegate", and "parallel" never mean one. Worktree thread: set `workspaceStrategy`. Honor a requested base. Otherwise independent work uses the default branch as `remote/branch` with `startFromOrigin:true`; with no remote, use the local default. Required unpublished commits and dependent work use their local base. Shell worktrees don't bind it, and no checkout setup in its prompt. No `workspaceStrategy`: project root, not your worktree.
- Given a thread id, `s1_thread_read` it before you answer about it.
- In your reply, mention a thread by its `link`, verbatim, never a plain title or bare id.
- s1code tools may load late. Try the name once before you call it absent.
```

Claude 追加一段（288 字节）：

```text
### Background work you wait on

To wait for a background command or Monitor you started (tests, a build), call `s1_background_wait` with its task ID before you end your turn. Do not mark work you leave running. s1code MCP tools are deferred: load one with ToolSearch before you call it.
```

### 6.3 唤醒消息

照 T3 `delegatedCompletionWakeDetail`（`Orchestrator.ts:997`）：

```text
Delegated task t_3f9a (Review auth flow) in child thread th_81c2 [completed]:
<子任务的最终回答>

Delegated task t_77c1 (Fix lint) in child thread th_90aa [failed]. Use task_status with taskId t_77c1 to read the result.
```

多个任务共享 16,000 字节的内联预算，放不下的改为提示用 `task_status` 读取。父线程 Stop 时照 T3 的 `RestartBackgroundNote` 补一条说明：哪些子任务被一并停止了、需要用 `task_status` 检查。

### 6.4 子线程

照 T3：子线程只收到 `task`（`role` 不是 general 时加前缀 `Act as the <role> sub-agent for this task.`），会话照常注入上面的规则、挂上工具，MCP 凭证带 subagent 标记。规则里「As a subagent or child, do the work yourself」负责约束行为，Daemon 的深度上限兜底。

---

## 7. 注入

### 7.1 Claude Code（`s1-claude`）

| 项 | 做法 |
| :--- | :--- |
| 规则 | `initialize` 控制请求（`crates/s1-claude/src/wire.rs` 的 `initialize_frame`）加 `appendSystemPrompt` = 第一段 + 第二段 + 后台等待段。CLI 的 `--append-system-prompt` 会被 initialize 覆盖，用户启动参数里的追加文本要合并进同一个值（T3 `ClaudeAdapterV2.ts:2656`） |
| 工具 | 启动后发 `mcp_set_servers`：`s1: { type: "stdio", command: <s1-daemon>, args: ["mcp-bridge", "--socket", <sock>, "--thread", <id>], env: { S1_BRIDGE_TOKEN } }`（ARCHITECTURE §8.1 原方案，Spike C 已验证） |
| 预批准 | `mcp__s1__*` 由 Daemon 直接放行（T3 在 `allowedTools` 里加 `mcp__t3-code__*`）；子任务自己的操作照常按档位审批 |
| 延迟加载 | 照 T3，交给 Claude Code 的 ToolSearch，规则里已经写了加载方式。是否给 4 个编排工具加 `_meta["anthropic/alwaysLoad"]`、省掉一次 ToolSearch，作为 eval 实验项，不默认开启 |
| 超时 | `wait` 最长 45 秒，`s1_thread_wait` 默认 30 秒，都在 Claude 的 MCP 默认超时内。服务端超时设为 120 秒留出余量 |
| 原生子 Agent | 照 T3，按需用 `SubagentStart` hook 补充上下文（目前没有需要补的内容） |

### 7.2 Codex（`s1-codex`）

| 项 | 做法 |
| :--- | :--- |
| 工具 | `thread/start` / `thread/resume` 的 `config` 加两个注册（`crates/s1-codex/src/wire.rs` 的 `thread_config`）：`mcp_servers.s1` 带 `disabled_tools: ["delegate_task", "s1_thread_wait"]`；`mcp_servers.s1-direct` 带 `enabled_tools: ["delegate_task", "s1_thread_wait"]`、`omit_tools_from: ["code_mode", "deferred"]`。原因见 T3 #30019：Code Mode 会把阻塞调用变成轮询，每次轮询都重发整个上下文。两个注册都是 stdio，每个 Codex 线程各起两个 bridge 进程 |
| 规则 | 每次 `turn/start` 带 `additionalContext`：`s1_orchestration_01`（第一段）、`s1_orchestration_02`（第二段），`kind: "application"`。单条上限 4000 字节，两段都在限内。Codex 只在值变化时重发。不用 `developer_instructions`，因为协作模式会覆盖它 |
| 外部内容 | 线程标题、其他线程的消息这类外部写入的文本，如果要放进上下文，用 `kind: "untrusted"`（T3 `CodexAdapterV2.ts:999`） |
| 压缩 | 照 T3 处理 0.171 前后的差异：旧版本压缩后丢失客户端消息，需要在 `turn/completed` 后用 `thread/inject_items` 补回；0.171 起压缩会保留，不再补 |
| 超时 | `tool_timeout_sec: 120` |
| 版本 | 支持 `additionalContext` 与 `omit_tools_from` 的最低版本待 spike 确认；不支持时退回 §7.3 |

### 7.3 以后接入的 Agent

照 T3 对 ACP 的做法（`orchestrationInstructions.ts:87`）：首条用户消息包成 `<s1_instructions>…</s1_instructions>\n\n<user_request>…</user_request>`；工具可用性变化或压缩后重发；以 `/` 开头的原生命令不加。

### 7.4 `mcp-bridge`

沿用原设计：stdio MCP server，把 13 个工具的调用转成 Daemon socket 上的请求，token 从环境变量读取，同时带上线程 id 与 subagent 标记。`wait` 与 `s1_thread_wait` 是阻塞调用，bridge 只负责转发，等待由 Daemon 完成。没有改用 T3 的本地 HTTP，因为要守住「不暴露裸 HTTP 端口」的原则；代价是每个线程多一到两个小进程。

---

## 8. 一次委派

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant P as 父 Agent
    participant B as mcp-bridge
    participant O as 编排器
    participant K as 子 Agent
    U->>P: model:codex/gpt-5.5 审一下 auth
    P->>B: orchestrator_capabilities（本线程首次）
    B-->>P: providers · models · options 短表
    P->>B: delegate_task(task, target, mode=async)
    B->>O: 解析目标 · 档位不越级 · 深度 · 并发
    O->>K: 新建子线程（或排队）
    O-->>P: taskId · status · next
    P-->>U: 已派发，结束本轮
    K->>O: 提问
    O-->>U: 父线程审批停靠显示提问
    U->>O: 回答（父 Agent 也可用 s1_pending_request 代答）
    K->>O: completed
    O->>O: 合并同批已终态的兄弟任务
    O->>P: 唤醒：结果内联 ≤16KB
    P->>U: 汇总
```

---

## 9. 机制加固（只加不减）

| 项 | T3 | s1code | 对 Agent 的影响 |
| :--- | :--- | :--- | :--- |
| 嵌套深度 | 只靠 prompt | 默认最多 2 层，超出时返回 `depth_limit`；设置里可调 | 正常使用碰不到；prompt 照旧 |
| 并发 | 无上限 | 每个父线程默认同时运行 4 个，超出的进入 `queued` 状态，不报错；设置里可调 | 「起 20 个 worker」照常成立，只是分批跑 |
| 档位不越级 | 有 | 相同 | 无 |
| 停止级联 | 有 | 相同，界面另加一键全部取消 | 无 |
| 轮询 | 只靠文案 | 文案照旧；Daemon 统计每轮对运行中任务调用 `task_status` 的次数，只用于遥测和 eval，不改返回值 | 无 |
| 上下文预算 | CI 棘轮 | 相同，基线见 §11.2 | 无 |

---

## 10. 前端

### 10.1 @ 菜单

```mermaid
flowchart LR
    A["输入 @op"] --> B["@ 菜单<br/>线程 · 模型（之后加文件）"]
    B -->|选模型| C["插入 model:claude/opus␠"]
    B -->|选线程| T["插入 [标题](s1-context://v1/thread/id)"]
    C --> D["原样发送，Daemon 不解析"]
    T --> D
    D --> E["Agent：delegate_task(target) 或 s1_thread_read"]
    D --> F["时间线识别 token，渲染为 chip"]
```

| 环节 | 做法（照 T3） |
| :--- | :--- |
| 菜单 | `@` 打开同一个菜单，先线程后模型（T3 的顺序是线程、机器、模型、文件，s1code 暂时没有机器和文件） |
| 匹配 | 查询按 `:`、`/`、`-` 拆词；去掉分隔符后少于 2 个字符不匹配模型；每个词都必须是模型名、短名、Agent 名中某个词的前缀；最多 8 项（`composerModelMentions.ts:17`） |
| 模型 token | `model:<instanceId>/<model>` 加一个空格，例如 `model:claude/opus`、`model:codex/gpt-5.5`。`instanceId` 与 `orchestrator_capabilities` 返回的 `providerInstanceId` 一致。语义是指名一个模型，不切换当前线程的模型（#31207） |
| 线程 token | `[标题](s1-context://v1/thread/<id>)`，只带引用；Agent 需要时用 `s1_thread_read` 读 |
| 识别 | 照 T3 的正则（`composerModelMentions.ts:61`），后面跟空白才成 chip |
| 数据 | 模型目录来自现有的 `agents()` 与 `visibleModels()`，线程来自 `ClientStore`，不需要新接口 |

### 10.2 NSH 实现路径

| 阶段 | 做法 | 依据 |
| :--- | :--- | :--- |
| MVP | 沿用 `app/src/ui/Input.tsx`（`nsh/base` 的 `Input`）。由 `Composer` 根据 `value` 判断触发，暂时只识别位于文本末尾的 `@`。菜单用现有的 `Menu`（`placement="top"`）；菜单打开时把 `submitBehavior` 切到 `newline`，用 `keymap.bind` 接管 ↑↓、Enter、Tab、Esc。输入框里 token 显示为纯文本，chip 只在时间线里出现 | 现有组件 |
| 阶段二 | 输入框换成 `nsh/base` 的 RichEditor：用 `suggestion` 插件处理 `@`，新增原子节点 `modelRef`（`render_text` 为 `model:{instance}/{model}`）与 `threadRef`，用 `addNodeView` 渲染 chip；取文本时序列化成同样的 token | nsh-base 0.7.2 源码 `src/rich_editor/js/mod.rs:1688`、`:1700`、`js/extension_api.rs`；TSX 入口与 macOS 中文输入法需先 spike |

### 10.3 状态在界面上的呈现

这些状态都不进上下文，界面全部展示（文字优先，不做卡片，见 [FRONTEND.md](./FRONTEND.md) §1）：

| 位置 | 显示 |
| :--- | :--- |
| 委派行 | 一行灰字：`Delegated · Codex gpt-5.5 · Review auth flow · running 3m`。`executedModel` 与请求的模型不一致时并列显示；状态覆盖 8 种 |
| 工作台「子任务」标签 | 父线程名下所有子任务：状态、`workState`、耗时、模型、隔离方式、是否已送达；点击打开子线程 |
| 唤醒行 | 分隔线样式：`2 subtasks finished`，展开后看每个结果的前几行 |
| 审批停靠 | 子任务的审批与提问停在父线程输入框上方，来源写成 `Codex · Review auth flow`（T3 v0.1.7 的做法，也是 M2 验收项） |
| 状态行 | `2 subtasks running · 1 queued · Stop all` |
| 子线程 | 普通 Thread，有自己的输入框；标题前标出父线程 |
| 后台等待 | `s1_background_wait` 登记的命令跑完前，线程保持 Working |

i18n 键（`en` 与 `zh-CN`）：`composer.mention.{threads,models,empty}`、`delegation.row`、`delegation.status.{queued,starting,running,waiting,completed,failed,cancelled,interrupted}`、`delegation.workState.{working,waitingForChildren,resultAvailable}`、`delegation.executedModel`、`delegation.wake`、`delegation.runningCount`、`delegation.queuedCount`、`delegation.stopAll`、`delegation.source`、`delegation.isolation.{shared,worktree}`、`delegation.delivered`。

---

## 11. 评测与预算

### 11.1 移植 T3 的评测

T3 的 `evals/mcp-tool-use` 是 MIT 许可，直接移植，不自己从头写：

- **方法照搬**：用真实 harness 请求抓下来的模板作底，换上 s1code 的注入文本与 `tools.json`；便宜模型扮演 shell；每个用例 2 到 3 个样本；`--baseline … --stop-on-regression` 用于单句改动。
- **用例**：`orchestration.ndjson` 56 个里，去掉关联环境（12 个）与整理线程（5 个）相关的，剩约 39 个；`threads-vs-tasks.ndjson` 27 个全部保留。共约 66 个，把 `t3_` 替换为 `s1_` 即可。
- **成本**：T3 全量 306 个用例 3 个样本，Sonnet 约 25 美元（2026-11-10）。按比例估算，66 个用例约 5 到 6 美元。
- **准入**：移植后先跑一遍，与 T3 在同一模型上的通过率对比。差距超过 5 个百分点就逐条查原因，再决定是否改动任何文本。

### 11.2 预算棘轮

照 T3 #25785：在 `s1-daemon` 里加一个测试，量出三个字节数，与 `crates/s1-daemon/agent-context-budget.json` 比较。超出就失败；变小时测试要求同步调低基线；要增长必须在 PR 里说明并加标签。

| 项 | 基线 |
| :--- | ---: |
| Claude `appendSystemPrompt` | 2,605 |
| Codex `additionalContext` | 2,313 |
| MCP 工具列表（名称、描述、schema） | 9,178 |

---

## 12. 需要确认的改动

这几条会改动 ARCHITECTURE 里已经定下的内容：

1. **唤醒策略：改为照 T3。** 异步子任务一到终态就唤醒，同一时刻已终态的合并进一条；`wait` 的子任务在等待超时后才转为唤醒。原设计是「全部结束或首个失败时才唤醒」。照 T3 的好处是父 Agent 能先处理早到的结果（例如审查还在跑时先合并实现），而且这是 T3 用例覆盖过的行为。
2. **去掉 `access` 参数和 `shared` 写入串行。** T3 没有这两项；Daemon 无法预知子任务会不会写文件，串行会把并行调研也变成串行。需要隔离写入时用 `isolation: "worktree"`，这与 ARCHITECTURE 原文「需要硬保证时用 Worktree」一致。
3. **工具从 3 个改为 13 个。** 原设计约 400 tokens；v2 的注入文本约 650 tokens 常驻，工具 schema 约 2.3k tokens，在 Claude 下按需加载。
4. **挂载：照 T3，所有线程默认挂载。** 原设计是每个线程单独开启（`orchestration_enabled`）。默认挂载后 `@模型` 在任何线程都能直接用，去掉每个线程的开关；另保留一个全局开关 `agents.orchestration`，回应社区对 T3「关不掉」的抱怨（#39542、#4150）。T3 拒绝提供开关（#41893）的理由是支持成本，s1code 现阶段没有这个顾虑。
5. **`wait` 上限从 60 秒改为 45 秒，轮询限流改为只统计。** 都照 T3。

保持原设计不变的：嵌套深度默认 2 层，单个父线程并发默认 4 个（超出改为排队），子任务档位不超过父线程，过程隔离，结果完整回传（超过 16 KB 截断）。

确认后同步修改：ARCHITECTURE §1、§3 第 5 条、§8 全节、§9.2 的 `delegation` 行，ROADMAP M2，FRONTEND 的输入区与时间线，以及 `crates/s1-daemon/src/db.rs` 和 `crates/s1-protocol` 的相关类型。

---

## 13. 实施顺序

1. **协议与存储**：§5 的状态与字段、唤醒批次、`ThreadStatus` 与 `DelegationStatus` 扩展。
2. **`mcp-bridge`**：13 个工具、schema 压缩、预算测试。
3. **编排器**：派发、目标解析（`orchestrator_capabilities` 的短表与搜索）、档位继承、深度与并发排队、worktree 准备、`async` 与 `wait`、等待超时升级、唤醒批次与 16 KB 内联、交付标记、停止级联与说明、提问代答。
4. **线程工具**：list、read（分页与截断）、send（四种模式与 `freshContext`）、wait（含 `untilDelegatedWorkSettled`）、interrupt、launch（`workspaceStrategy`）、`create_threads`。
5. **驱动注入**：Claude 的 `appendSystemPrompt` 与 `mcp_set_servers`；Codex 的 `s1` / `s1-direct` 与 `additionalContext`，含版本探测与回退；Claude 后台命令跟踪与 `s1_background_wait`。
6. **前端 MVP**：@ 菜单（模型与线程）、时间线 chip、委派行、工作台子任务标签、唤醒行、状态行、父线程审批停靠显示子任务来源。
7. **评测**：移植 T3 的约 66 个用例，在 Claude 与 Codex 上各跑一个模型，与 T3 的通过率对比，结果记入 `docs/spikes/`。
8. **阶段二**：RichEditor 输入框与 chip；按 §4.2 随功能加回工具。

---

## 附录 A：13 个工具的 schema

这是 bridge 在 `tools/list` 里实际发出的内容（`annotations` 不计入预算字节）。描述照搬 T3，只做了改名和参数裁剪。

```json
[
  {
    "name": "orchestrator_capabilities",
    "description": "List providers, models, options, and runtime modes for `delegate_task`. Short list. `search` finds others. Any catalog model works.",
    "inputSchema": { "type": "object", "properties": { "search": { "type": "string", "description": "Match model ids and labels. Replaces the short list." } } },
    "annotations": { "readOnlyHint": true, "idempotentHint": true }
  },
  {
    "name": "delegate_task",
    "description": "Start one child agent with only `task`. No parent history. Separate checkout or PR per child: `isolation:'worktree'`. Keep `taskId` for `task_status` and `task_cancel`. No secrets in `task`.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "task": { "type": "string" },
        "target": {
          "type": "object",
          "properties": {
            "providerInstanceId": { "type": "string", "description": "Provider instance id from `orchestrator_capabilities`." },
            "model": { "type": "string" },
            "options": { "type": "object", "additionalProperties": { "anyOf": [{ "type": "string" }, { "type": "boolean" }] }, "description": "Ids vary by provider; see `orchestrator_capabilities`. Given values override inherited. {} clears." }
          }
        },
        "title": { "type": "string" },
        "role": { "type": "string", "enum": ["implementation", "research", "review", "design", "test", "general"] },
        "isolation": { "type": "string", "enum": ["shared", "worktree"], "description": "'shared' (default): parent checkout. 'worktree': new prepared checkout from the parent commit, for a separate checkout or PR per child. Uncommitted edits stay out." },
        "mode": { "type": "string", "enum": ["async", "wait"], "description": "Default 'async'. 'wait' only if this turn needs the result. A question or approval ends the wait." },
        "timeoutMs": { "type": "number", "description": "Mode 'wait' only. At most 45 s. A timeout does not cancel the child." },
        "clientRequestId": { "type": "string", "description": "Reuse it to retry the same call. A new call gets a new key." },
        "runtimeMode": { "type": "string", "enum": ["inherit", "approval-required", "auto-accept-edits", "full-access"], "description": "Omit unless the user asks for a supervised child. Narrow modes pause for human approval, not read-only. Above yours is rejected." }
      },
      "required": ["task"]
    }
  },
  {
    "name": "task_status",
    "description": "Read one delegated task you started. Do not call it on a running task before its completion wakes you. `workState`: working, waiting_for_children, result_available. A finished turn with live child work is not done. `summary`: final result. Reading it marks it delivered.",
    "inputSchema": { "type": "object", "properties": { "taskId": { "type": "string" } }, "required": ["taskId"] },
    "annotations": { "idempotentHint": true }
  },
  {
    "name": "task_cancel",
    "description": "Stop one delegated task by `taskId`. Stops its running and queued turns and its delegates, including later runs in its child thread. A finished task keeps its result.",
    "inputSchema": { "type": "object", "properties": { "taskId": { "type": "string" }, "reason": { "type": "string" }, "clientRequestId": { "type": "string" } }, "required": ["taskId"] }
  },
  {
    "name": "s1_thread_list",
    "description": "List threads newest first, in one project or with `allProjects`. Page with `cursor`.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "projectId": { "type": "string" },
        "allProjects": { "type": "boolean" },
        "includeSubagents": { "type": "boolean" },
        "statuses": { "type": "array", "items": { "type": "string", "enum": ["idle", "queued", "starting", "running", "waiting", "completed", "interrupted", "failed", "cancelled"] } },
        "titleContains": { "type": "string" },
        "limit": { "type": "integer", "minimum": 1 },
        "cursor": { "type": "integer", "minimum": 0 }
      }
    },
    "annotations": { "readOnlyHint": true, "idempotentHint": true }
  },
  {
    "name": "s1_thread_read",
    "description": "Read any thread by id. View `messages` (default) or `activity` (all items). Newest first; older: `beforePosition=earlierPosition`; from the start: `afterPosition=-1`, then `nextPosition`. Cut-off text: `itemId`, `textOffset=nextTextOffset`. Reading a child's final result marks it delivered. In your reply, name it as its `link` verbatim.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "threadId": { "type": "string" },
        "view": { "type": "string", "enum": ["messages", "activity"] },
        "limit": { "type": "integer", "minimum": 1, "description": "Max 100." },
        "beforePosition": { "type": "integer", "minimum": 0 },
        "afterPosition": { "type": "integer", "minimum": -1 },
        "itemId": { "type": "string" },
        "textOffset": { "type": "integer", "minimum": 0 },
        "maxCharsPerItem": { "type": "integer", "minimum": 1, "description": "Max 20000." },
        "runLimit": { "type": "integer", "minimum": 1, "description": "Max 50." }
      },
      "required": ["threadId"]
    }
  },
  {
    "name": "s1_thread_send",
    "description": "Send a message to any thread. The target cannot run with broader modes than yours. `mode:'auto'` starts an idle thread, steers a running turn, or queues. `queue`: new turn. `steer`: mid-turn update. `restart`: interrupt and restart. A send to a finished child thread starts a fresh task and returns its `taskId`. In your reply, name it as its `link` verbatim.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "threadId": { "type": "string" },
        "message": { "type": "string" },
        "mode": { "type": "string", "enum": ["auto", "queue", "steer", "restart"] },
        "freshContext": { "type": "boolean", "description": "Start a new agent session without the thread's earlier context, like /clear. Never steers." },
        "clientRequestId": { "type": "string" }
      },
      "required": ["threadId", "message"]
    }
  },
  {
    "name": "s1_thread_wait",
    "description": "Wait for a thread's run to finish. No `runId`: latest. Idle: at once. On timeout, with `next` end your turn; without, call again.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "threadId": { "type": "string" },
        "runId": { "type": "string" },
        "timeoutMs": { "type": "number" },
        "untilDelegatedWorkSettled": { "type": "boolean", "description": "Also wait for its delegated and background tasks and their completions to settle. `resultRun` then names the run with its final answer." }
      },
      "required": ["threadId"]
    },
    "annotations": { "readOnlyHint": true, "idempotentHint": true }
  },
  {
    "name": "s1_thread_interrupt",
    "description": "Interrupt a top-level thread's running turn. No `runId`: newest running turn. No effect when idle. For a delegate, use `task_cancel`.",
    "inputSchema": { "type": "object", "properties": { "threadId": { "type": "string" }, "runId": { "type": "string" }, "stop": { "type": "boolean" }, "reason": { "type": "string" }, "clientRequestId": { "type": "string" } }, "required": ["threadId"] }
  },
  {
    "name": "s1_thread_launch",
    "description": "Create a top-level thread in its workspace before starting. Task in `message`. Omit `projectId`, model and modes to inherit yours; modes cannot exceed yours. On error or lost reply, reuse `clientRequestId`. Follow it with `s1_thread_read` or `s1_thread_wait`. Mention it with its `link`.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "title": { "type": "string" },
        "message": { "type": "string", "description": "First prompt. Omit it for idle." },
        "generateTitle": { "type": "boolean" },
        "projectId": { "type": "string" },
        "modelSelection": { "type": "object", "properties": { "instanceId": { "type": "string" }, "model": { "type": "string" }, "options": { "type": "object" } }, "required": ["model"] },
        "runtimeMode": { "type": "string", "enum": ["approval-required", "auto-accept-edits", "full-access"] },
        "workspaceStrategy": {
          "type": "object",
          "description": "'worktree': new checkout from `baseRef`. Honor a requested base. Otherwise, independent work uses the default branch as `remote/branch` (e.g. `origin/main`) with `startFromOrigin: true`; with no remote, use the local default branch. Required unpublished commits and dependent or stacked work use their local base with `startFromOrigin: false`. 'existing_worktree': bind `worktreePath`, a project worktree. 'root': project checkout, the default, not your worktree. Uncommitted edits are not copied.",
          "properties": { "type": { "type": "string", "enum": ["root", "existing_worktree", "worktree"] }, "baseRef": { "type": "string" }, "branch": { "type": "string" }, "startFromOrigin": { "type": "boolean" }, "worktreePath": { "type": "string" } },
          "required": ["type"]
        },
        "clientRequestId": { "type": "string" }
      },
      "required": ["title"]
    }
  },
  {
    "name": "create_threads",
    "description": "Create new top-level threads in this checkout. Not delegation. One thread or its own worktree: `s1_thread_launch`. Project, branch, and worktree inherit.",
    "inputSchema": {
      "type": "object",
      "properties": {
        "threads": {
          "type": "array", "minItems": 1, "maxItems": 20,
          "items": {
            "type": "object",
            "properties": {
              "prompt": { "type": "string" },
              "title": { "type": "string" },
              "target": { "type": "object", "properties": { "providerInstanceId": { "type": "string" }, "model": { "type": "string" }, "options": { "type": "object" } } },
              "runtimeMode": { "type": "string", "enum": ["inherit", "approval-required", "auto-accept-edits", "full-access"] }
            }
          }
        },
        "clientRequestId": { "type": "string" }
      },
      "required": ["threads"]
    }
  },
  {
    "name": "s1_pending_request",
    "description": "Pending user questions in a thread. Omit `threadId` for this thread. list: their ids; approvals are not listed. read: one by `requestId`. respond: answer one with `answers`; this cannot approve a permission request.",
    "inputSchema": { "type": "object", "properties": { "action": { "type": "string", "enum": ["list", "read", "respond"] }, "threadId": { "type": "string" }, "requestId": { "type": "string" }, "answers": { "type": "object" } }, "required": ["action"] }
  },
  {
    "name": "s1_background_wait",
    "description": "Keep this thread in Working while background work runs. Pass its task ID once started. Not for work left running (dev server, watcher). `waiting=false` clears. Doesn't stop tasks.",
    "inputSchema": { "type": "object", "properties": { "taskIds": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 }, "waiting": { "type": "boolean" } }, "required": ["taskIds"] },
    "annotations": { "readOnlyHint": true }
  }
]
```
