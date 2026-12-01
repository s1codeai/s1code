# s1code 多 Agent 编排方案

> **状态**：提案 v3（2026-12-01），尚未实现。确认后并入 [ARCHITECTURE.md](./ARCHITECTURE.md) §8 与 [ROADMAP.md](./ROADMAP.md) M2 / M3。依据见 [research/t3code-orchestration.md](./research/t3code-orchestration.md)。
> **方针**：以 T3 Code 已验证的编排为基线移植。工具、参数、返回字段、唤醒与权限规则、prompt 措辞都照 T3；`environmentId` 全部保留，为之后接入多台云端 Daemon 做准备；不设并发与深度上限，编排交给 Agent 和用户。只有不属于编排的产品功能（PR、浏览器预览、设备等）暂不挂载。
> **工具定义**：33 个工具的完整定义见 [orchestration-tools.json](./orchestration-tools.json)。
> **修订**：v1 把编排压到两个工具；v2 恢复了编排核心，但仍裁剪了参数并加了上限；v3 按用户意见恢复全部参数和 `environmentId`，并去掉上限。变化见 §1。

---

## 0. 结论

1. **编排面照 T3 全量移植。** 共 33 个工具：13 个编排核心，10 个线程与 worktree 管理，2 个项目查询，3 个附件，1 个 Claude Workflow 停止，4 个多环境。每个工具的参数都照 T3 保留，只有 3 处偏差（§4.3），都是因为 s1code 没有对应的概念或机制。
2. **`environmentId` 全部保留。** 每个工具都可以指定在哪台 Daemon 上执行，`delegate_task` 可以把子任务派到另一台机器。没有其他环境时这个参数就不用传，和 T3 关闭「关联环境」时一样。
3. **不设上限。** Daemon 不限制并发数，也不限制嵌套深度。只保留 T3 本来就有的两条：子任务的权限档位不得高于父线程，停止父线程时连带停止子任务。
4. **prompt 照 T3 原文。** 编排规则第一段一字未删，第二段保留线程、整理和多环境的规则，只去掉 PR、预览、设备、定时、密钥这些未挂载工具的说明，`t3_` 换成 `s1_`。
5. **体积。** 33 个工具 21,935 字节，Claude 注入文本 3,064 字节，合计约 25 KB；T3 当前约 63.5 KB，约为它的 39%。Claude 下工具按需加载，每轮常驻的只有约 3 KB 注入文本。
6. **服务端状态全部保留。** T3 的任务状态、`workState`、交付状态、唤醒批次、待答问题与待批审批、实际运行的模型、线程的置顶、稍后、整理、归档状态，都进 Daemon 和界面，不占 Agent 的上下文。
7. **前端照 T3。** `@模型` 插入 `model:<实例>/<模型>`，`@线程` 插入 markdown 链接，接入多环境后加 `@机器`；服务端都不解析。
8. **评测直接移植 T3 的 `evals/mcp-tool-use`（MIT）。** 编排与线程两组共 83 个用例都能对上。

---

## 1. 修订记录

### 1.1 v1 → v2：恢复编排核心

| v1 的删减 | 会出的问题 |
| :--- | :--- |
| 去掉 `task_status` | 超过 16 KB 的结果读不全；上下文压缩后无法重读结果；看不到子任务在等提问还是等审批 |
| 去掉 `orchestrator_capabilities` | 模型目录写进描述反而每轮都占上下文；丢了 options、运行模式、约束信息 |
| 去掉 `wait` | 「这一轮就要结果」被迫多走一轮 |
| 去掉线程工具 | 读用户给的线程、开新线程、给其他线程发消息，都做不到 |
| 子线程不挂工具 | 任务要求子任务继续派发或开线程时做不到 |
| 状态推送代替查询 | 每条消息多一段上下文，而且没有验证过 |
| 改写 prompt、改 `@` 格式 | 丢掉了 T3 用 83 个用例换来的规则和措辞 |

### 1.2 v2 → v3：恢复参数，去掉上限

| v2 的做法 | v3 |
| :--- | :--- |
| 去掉 `environmentId` 与远程相关参数 | 全部恢复；新增多环境一节（§9）与 4 个环境工具 |
| 去掉 `outputSchema`、`untilOutput`、`attachments`、`interactionMode`、`scratch`、`settled`、`snoozed`、`delegatedFrom`、`driverKind`、`repositories` 等参数 | 全部恢复，并补上让这些参数可用的配套工具：`s1_submit_output`、3 个附件工具、`s1_thread_organize`、项目与 worktree 查询 |
| `options` 只广告对象形式 | 恢复 T3 的数组或对象两种形式 |
| 深度上限 2 层、并发上限 4 个（超出排队） | 去掉。编排交给 Agent 和用户 |
| 线程管理类工具推迟到 Phase 2 | 设计上全部纳入，按实现顺序上线（§13） |

---

## 2. 移植规则

1. **编排相关的工具全部移植**，参数、描述、返回字段照 T3（开源 main `a5031e5e`）。判断标准是：Agent 用它来派发、跟踪、协调其他 Agent 或线程，或者它是这些工具参数的配套。
2. **不属于编排的产品功能暂不挂载**：PR 与 CI、Issue、浏览器预览、设备、HTML 渲染、主题、项目的增删改与克隆、反馈、MCP 服务管理、定时任务、密钥请求。功能上线时，连同 T3 的说明一起加回（§4.4）。
3. **文字替换**：`t3_` 换成 `s1_`，T3 Code 换成 s1code，T3 的 Labs 设置路径换成 s1code 的设置路径。
4. **只有 s1code 没有对应概念或机制时才偏离 T3**，并在 §4.3 逐条列出。
5. **服务端状态与界面状态全部保留**，它们不占上下文。

---

## 3. 结构

```mermaid
flowchart LR
    subgraph CL["客户端"]
        CMP["输入框<br/>@ 模型 · 线程 · 机器"]
        TL["时间线 · 工作台子任务"]
        DOCK["审批停靠<br/>含子任务的审批与提问"]
    end
    subgraph D["s1-daemon（本机）"]
        ORC["编排器<br/>任务状态 · 唤醒批次 · 交付"]
        BR["mcp-bridge（stdio）<br/>33 个工具"]
        PEER["环境链接<br/>转发 · 远程子任务"]
    end
    subgraph P["线程里的 Agent"]
        PC["Claude Code<br/>appendSystemPrompt + mcp_set_servers"]
        PX["Codex<br/>additionalContext + s1 / s1-direct"]
    end
    K["子线程<br/>同样挂工具"]
    R["云端 Daemon<br/>同一套工具"]
    CMP -->|message.send| ORC
    ORC -->|启动并注入| P
    P -->|工具调用| BR
    BR -->|Unix socket + token| ORC
    ORC -->|新建子线程| K
    K -->|终态 · 提问 · 审批| ORC
    ORC -->|唤醒：结果内联 ≤16KB| P
    ORC --> PEER
    PEER <-->|Noise_IK · environmentId| R
    ORC --> TL
    ORC --> DOCK
```

---

## 4. 工具

### 4.1 清单

| 组 | s1code | T3 原名 | 字节 | 可见条件 | 实现 |
| :--- | :--- | :--- | ---: | :--- | :--- |
| 编排核心 | `orchestrator_capabilities` | 同名 | 292 | 总是 | M2 |
| | `delegate_task` | 同名 | 1,920 | 线程内 | M2 |
| | `task_status` | 同名 | 405 | 线程内 | M2 |
| | `task_cancel` | 同名 | 398 | 线程内 | M2 |
| | `s1_thread_list` | `t3_thread_list` | 676 | 总是 | M2 |
| | `s1_thread_read` | `t3_thread_read` | 943 | 总是 | M2 |
| | `s1_thread_send` | `t3_thread_send` | 983 | 总是 | M2 |
| | `s1_thread_wait` | `t3_thread_wait` | 690 | 总是 | M2 |
| | `s1_thread_interrupt` | `t3_thread_interrupt` | 446 | 总是 | M2 |
| | `s1_thread_launch` | `t3_thread_launch` | 2,909 | 总是 | M2 |
| | `create_threads` | 同名 | 1,225 | 线程内 | M2 |
| | `s1_pending_request` | `t3_pending_request` | 511 | 总是 | M2 |
| | `s1_background_wait` | `t3_background_wait` | 404 | Claude 线程 | M2 |
| 线程与 worktree | `s1_submit_output` | `t3_submit_output` | 326 | 线程内 | M2 |
| | `s1_thread_organize` | `t3_thread_organize` | 547 | 总是 | M2 |
| | `s1_thread_update` | `t3_thread_update` | 449 | 总是 | M2 |
| | `s1_thread_search` | `t3_thread_search` | 430 | 总是 | M2 |
| | `s1_thread_configure` | `t3_thread_configure` | 485 | 总是 | M2 |
| | `s1_queue` | `t3_queue` | 852 | 总是 | M2 |
| | `s1_worktree_status` | `t3_worktree_status` | 240 | 线程内 | M2 |
| | `s1_worktree_list` | `t3_worktree_list` | 522 | 总是 | M2 |
| | `s1_worktree_handoff` | `t3_worktree_handoff` | 811 | 线程内 | M2 后半 |
| | `s1_thread_transfer` | `t3_thread_transfer` | 803 | 总是 | M2 后半 |
| 项目 | `s1_project_list` | `t3_project_list` | 248 | 总是 | M2 |
| | `s1_project_read` | `t3_project_read` | 225 | 总是 | M2 |
| 附件 | `s1_attachment_prepare_upload` | `t3_attachment_prepare_upload` | 560 | 总是 | M2 |
| | `s1_attachment_discard` | `t3_attachment_discard` | 240 | 总是 | M2 |
| | `s1_thread_send_attachments` | `t3_thread_send_attachments` | 721 | 总是 | M2 |
| Claude Workflow | `s1_workflow_stop` | `t3_workflow_stop` | 366 | 总是 | M2 后半 |
| 多环境 | `s1_environment_links` | `t3_environment_links` | 326 | 已开启多环境 | M3 |
| | `s1_environment_link` | `t3_environment_link` | 941 | 已开启多环境 | M3 |
| | `s1_environment_unlink` | `t3_environment_unlink` | 327 | 已开启多环境 | M3 |
| | `s1_thread_handoff` | `t3_thread_handoff` | 714 | 已开启多环境 | M3 |
| **合计** | **33** | | **21,935** | | |

- **字节**：按 `tools/list` 里的名称、描述、`inputSchema` 计，取自 [orchestration-tools.json](./orchestration-tools.json)。
- **可见条件**：照 T3 的 `McpSchema.EnabledWhen`。「线程内」指只对线程里的 Agent 可见（T3 的 `hiddenFromOutsideClients`），为以后开放给外部 MCP 客户端留出区分。「已开启多环境」对应 T3 的 `hiddenWhileLinksOff`。
- **实现**：工具在 Daemon 完整实现之后才挂上，不挂空壳。
- **`environmentId`**：从 M2 起就在所有工具的参数里。没有其他环境时可以不传，传了别的环境就返回「未关联」的错误，引导 Agent 使用 `s1_environment_links`。

### 4.2 参数与配套工具

保留的参数都要真的能用，所以每个依赖其他工具或功能的参数都有对应的配套：

| 参数 | 所在工具 | 配套 |
| :--- | :--- | :--- |
| `outputSchema`、`untilOutput` | `s1_thread_send`、`s1_thread_launch`、`s1_thread_wait` | 目标线程用 `s1_submit_output` 返回结构化结果 |
| `attachments` | `s1_thread_launch`、`s1_thread_send_attachments` | 3 个附件工具 |
| `projectId`、`allProjects` | 多个工具 | `s1_project_list`、`s1_project_read` |
| `workspaceStrategy.type: "existing_worktree"` | `s1_thread_launch` | `s1_worktree_list` 给出可绑定的路径 |
| `settled`、`snoozed` | `s1_thread_list` | `s1_thread_organize` 与线程整理状态（§5.3） |
| `interactionMode` | `delegate_task`、`s1_thread_launch`、`create_threads` | s1code 新增 plan 交互模式：Claude 用 `--permission-mode plan`，Codex 用协作模式 plan |
| `scratch` | `s1_thread_launch` | Daemon 在 `~/.s1code/scratch/<id>` 建临时目录 |
| `environmentId`、`target.environmentId`、`target.projectId`、`delegatedFrom` | 全部 | 多环境（§9） |
| `freshContext` | `s1_thread_send` | 已在 M2 计划内的「新上下文」 |

### 4.3 与 T3 的偏差（仅 3 处）

| 偏差 | 原因 | 何时消除 |
| :--- | :--- | :--- |
| `runtimeMode` 的枚举没有 `auto` | s1code 只有 3 档权限（`approval-required`、`auto-accept-edits`、`full-access`），传 `auto` 只会出错 | s1code 加入 `auto` 档时同步加入 |
| `s1_thread_launch` 没有 `workflowRun` | 它把线程挂到 T3 自己的持久化 Workflow 运行上，s1code 没有这个功能 | s1code 做工作流时再加 |
| `s1_attachment_prepare_upload` 接收本机文件路径 `upload.path`，直接返回 `attachmentId` | T3 让 Agent 把文件 POST 到一个上传 URL；s1code 的 Daemon 不开 HTTP 端口，而 Agent 与 Daemon 在同一台机器上，读路径更直接。跨环境时由 Daemon 通过环境链接转发文件 | 不打算消除 |

`task_cancel` 描述里的「its PR watches」照原文保留，PR 监控上线后自然成立。

### 4.4 暂不挂载的产品功能

| 工具 | 随哪一阶段加回 |
| :--- | :--- |
| PR 与 CI（19 个）、Issue（9 个），以及 T3 的 PR 链接规则（约 1.2 KB） | Phase 3「PR / Issue 监控」 |
| `schedule_task`、`list_scheduled_tasks`、`delete_scheduled_task`、`run_scheduled_task_now` | Phase 3「定时任务」 |
| `request_secret`、`send_to_user` | 按需提前，它们有 T3 用例支撑（`secrets.ndjson`、`mid-turn-messages.ndjson`） |
| 浏览器预览、设备、HTML 渲染、主题、项目增删改与克隆、反馈、MCP 服务管理 | 不在当前规划内 |

### 4.5 示例：`delegate_task`

下面是 T3 实际下发的 `delegate_task` 定义（本次调研在 T3 线程里用 ToolSearch 取得），s1code 版只把 `runtimeMode` 的 `auto` 去掉：

```json
{
  "name": "delegate_task",
  "description": "Start one child agent with only `task`. No parent history. Separate checkout or PR per child: `isolation:'worktree'`. Keep `taskId` for `task_status` and `task_cancel`. No secrets in `task`.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "clientRequestId": { "type": "string" },
      "interactionMode": { "enum": ["inherit", "default", "plan"], "type": "string" },
      "isolation": { "description": "'shared' (default): parent checkout. 'worktree': new prepared checkout from the parent commit, for a separate checkout or PR per child. Uncommitted edits stay out.", "enum": ["shared", "worktree"], "type": "string" },
      "mode": { "description": "Default 'async'. 'wait' only if this turn needs the result. A question or approval ends the wait.", "enum": ["async", "wait"], "type": "string" },
      "role": { "enum": ["implementation", "research", "review", "design", "test", "general"], "type": "string" },
      "runtimeMode": { "description": "Omit unless the user asks for a supervised child. Narrow modes pause for human approval, not read-only. Above yours is rejected.", "enum": ["inherit", "approval-required", "auto-accept-edits", "full-access"], "type": "string" },
      "target": {
        "type": "object",
        "properties": {
          "driverKind": { "type": "string" },
          "environmentId": { "type": "string" },
          "model": { "type": "string" },
          "options": { "anyOf": [ { "type": "array", "items": { "type": "object", "properties": { "id": { "type": "string" }, "value": { "anyOf": [ { "type": "string" }, { "type": "boolean" } ] } }, "required": ["id", "value"] } }, { "type": "object", "additionalProperties": { "anyOf": [ { "type": "string" }, { "type": "boolean" } ] } } ], "description": "Ids vary by provider; see `orchestrator_capabilities`. Given values override inherited. [] or {} clears." },
          "projectId": { "type": "string" },
          "providerInstanceId": { "type": "string" }
        }
      },
      "task": { "type": "string" },
      "timeoutMs": { "description": "Mode 'wait' only. At most 45 s. A timeout does not cancel the child.", "type": "number" },
      "title": { "type": "string" }
    },
    "required": ["task"]
  }
}
```

### 4.6 返回值

照 T3 的 `OrchestratorMcpDelegateTaskResult`（`packages/contracts/src/orchestratorMcp.ts:219`），字段一个不少：`taskId`、`childThreadId`、`remoteChild`、`link`、`childRunId`、`childNodeId`、`status`、`workState`、`hasPendingChildRuns`、`latestTerminalRunId`、`latestTerminalStatus`、`latestTerminalSummary`、`latestTerminalResultContextTransferId`、`providerInstanceId`、`model`、`executedModel`、`options`、`summary`、`resultContextTransferId`、`hasPendingQuestion`、`pendingApproval`、`waitTimedOut`、`next`。其他工具的返回值同样照 T3 的 contracts。

运行中任务的 `next` 用 T3 原文：`Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.`

报错照 T3 的错误码与文案（`parent_not_active`、`runtime_mode_escalation_denied`、`invalid_request`、provider 不可用等）。

---

## 5. 状态模型

这些状态都在 Daemon 与界面里，不进 Agent 的上下文。

### 5.1 子任务

```mermaid
stateDiagram-v2
    [*] --> queued: 线程队列被占用或工作区准备中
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
| `workState` | working / waiting_for_children / result_available | 一轮结束但它的子任务还在跑时不算完成 |
| `completionWake` | always / settled_only | `async` 为 always；`wait` 为 settled_only，等待超时后升级为 always |
| `completionDelivery` | pending / claimed / delivered | 已被 `task_status` 或 `s1_thread_read` 读过的结果，唤醒时不重复投递 |
| `pendingQuestion`、`pendingApproval` | 请求 id、类别、所属 run | 父线程审批停靠显示；`wait` 遇到时结束等待 |
| `model`、`executedModel`、`options` | 请求的模型与选项 / provider 报告的实际模型 | 界面同时显示，不一致时提示 |
| `role`、`isolation`、`runtimeMode`、`interactionMode`、`title` | 派发参数 | 界面标签与审计 |
| `remoteChild` | `{ environmentId, threadId, label }` | 派到其他环境的子任务（§9） |
| `resultContextTransferId` | 结果的上下文转移 id | 配合 `s1_thread_transfer` |
| `depth` | 1、2、3… | 只用于界面展示谱系，不设上限 |
| `clientRequestId` 回执 | 命令 id | 重试幂等 |
| `worktreePath`、`branch` | worktree 子任务 | 回报与清理 |

### 5.2 父线程的唤醒批次

每个父 run 维护 `delegatedCompletion`：`disposition`（open / closed）、`nextGeneration`、`delivery { generation, messageId, taskIds }`。子任务到达终态时，如果没有在途的投递，就分配新一代，把所有已终态且未送达的兄弟任务放进同一条唤醒消息；provider 确认收到后标记为已送达，再为期间新完成的任务预留下一代。照 `Orchestrator.ts:2301` 实现。

### 5.3 线程

- **运行状态**：`ThreadStatus` 扩展为 T3 的全集：idle、preparing、queued、starting、running、waiting、completed、interrupted、failed、cancelled、rolled_back。s1code 已有的 `waiting_children`、`waiting_approval` 作为细分状态保留，供界面使用。
- **整理状态**：`pinned`、`snoozedUntil`、`settledAt`、`archivedAt`、`unread`，对应 `s1_thread_organize` 的各个动作与 `s1_thread_list` 的过滤参数。界面先只露出归档，其余以后按需露出，状态从一开始就存。
- **谱系**：`parentThreadId`、`relationshipToParent`（subagent / launched / forked）、`delegatedFrom`（来自其他环境的委派）。

### 5.4 数据模型改动

M2 还没有实现，schema 尚未发布，可以直接改：

- `delegations`：补齐 §5.1 的字段；`access` 列删除（§12 第 2 条），`depth` 只用于展示。
- 父 run 增加唤醒批次（JSON 列或单独的表）。
- `threads`：增加整理状态与谱系字段；`orchestration_enabled` 改为全局设置（§12 第 4 条）。
- `DelegationStatus` 从 5 种扩展为 8 种；`ItemBody::Delegation` 增加 `model`、`executed_model`、`role`、`isolation`、`work_state`、`title`、`remote_child`。

---

## 6. Prompt

### 6.1 与 T3 原文对照

| T3 原文 | v3 | 原因 |
| :--- | :--- | :--- |
| 第一段五条（原生子 Agent 与委派的分工、先查能力、新一轮审查要新派发、不轮询、子任务自己干活） | 原样保留 | 编排核心 |
| 新线程只在用户要求时开，worktree 基准分支规则 | 保留 | — |
| 给了线程 id 先读再答；要求整理线程时调用 organize | 保留 | `s1_thread_organize` 已挂载 |
| 其他机器用 environment links，继续本线程用 handoff | 保留 | 多环境工具已纳入；未开启多环境时，链接类工具不可见 |
| 未关联的机器用 environment link，不在聊天里要配对码；没有链接工具时提示去设置 | 保留，设置路径换成 s1code 的「设置 → 环境」 | — |
| 回复里用 `link` 提线程；工具可能晚点加载 | 保留 | — |
| `request_secret` 与 sudo、`schedule_task`、`t3_mcp_server_update` | 去掉 | 工具未挂载（§4.4） |
| Visuals and preview、设备、浏览器整节 | 去掉 | 工具未挂载 |
| PR 链接规则 | 去掉 | Phase 3 随 PR 工具加回 |
| Claude：Background work you wait on | 保留，去掉 PR 半句 | — |
| Claude：send_to_user | 去掉 | 工具未挂载 |

### 6.2 注入全文

第一段（1,512 字节，Codex 的第 1 条 `additionalContext`）：

```text
## s1code orchestration

Ordinary coding tasks need no s1code tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. A native type on another provider's model counts too. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `s1_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `s1_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to.
```

第二段（1,260 字节，Codex 的第 2 条）：

```text
- `s1_thread_launch` and `create_threads` make new top-level threads, only when the user asks for a new thread. "Subagent", "delegate", and "parallel" never mean one. Worktree thread: set `workspaceStrategy`. Honor a requested base. Otherwise independent work uses the default branch as `remote/branch` with `startFromOrigin:true`; with no remote, use the local default. Required unpublished commits and dependent work use their local base. Shell worktrees don't bind it, and no checkout setup in its prompt. No `workspaceStrategy`: project root, not your worktree.
- Given a thread id, `s1_thread_read` it before you answer about it. Asked to settle a thread, this one too: `s1_thread_organize`.
- Another machine: `s1_environment_links` lists linked ones. Pass its `environmentId` and that machine's `threadId` to s1code tools. Continuing this thread there: `s1_thread_handoff`, not a delegate.
- Unlinked ("delegate this to my vps"): `s1_environment_link` with a `hint` from the user's words, never a pairing code in chat. No link tools: say to add the machine in Settings → Environments.
- In your reply, mention a thread by its `link`, verbatim, never a plain title or bare id.
- s1code tools may load late. Try the name once before you call it absent.
```

Claude 追加一段（288 字节）：

```text
### Background work you wait on

To wait for a background command or Monitor you started (tests, a build), call `s1_background_wait` with its task ID before you end your turn. Do not mark work you leave running. s1code MCP tools are deferred: load one with ToolSearch before you call it.
```

合计：Claude 3,064 字节，Codex 2,772 字节。

### 6.3 唤醒消息与停止说明

照 T3 `delegatedCompletionWakeDetail`（`Orchestrator.ts:997`）：

```text
Delegated task t_3f9a (Review auth flow) in child thread th_81c2 [completed]:
<子任务的最终回答>

Delegated task t_77c1 (Fix lint) in child thread th_90aa [failed]. Use task_status with taskId t_77c1 to read the result.
```

多个任务共享 16,000 字节的内联预算，放不下的提示用 `task_status` 读取。父线程 Stop 时照 T3 的 `RestartBackgroundNote` 补一条说明：哪些子任务被一并停止了、需要用 `task_status` 检查。

### 6.4 子线程

照 T3：子线程只收到 `task`（`role` 不是 general 时加前缀 `Act as the <role> sub-agent for this task.`），会话照常注入上面的规则、挂上工具，MCP 凭证带 subagent 标记。

---

## 7. 注入

### 7.1 Claude Code（`s1-claude`）

| 项 | 做法 |
| :--- | :--- |
| 规则 | `initialize` 控制请求（`crates/s1-claude/src/wire.rs` 的 `initialize_frame`）加 `appendSystemPrompt` = 第一段 + 第二段 + 后台等待段。CLI 的 `--append-system-prompt` 会被 initialize 覆盖，用户启动参数里的追加文本要合并进同一个值（T3 `ClaudeAdapterV2.ts:2656`） |
| 工具 | 启动后发 `mcp_set_servers`：`s1: { type: "stdio", command: <s1-daemon>, args: ["mcp-bridge", "--socket", <sock>, "--thread", <id>], env: { S1_BRIDGE_TOKEN } }`（ARCHITECTURE §8.1 原方案，Spike C 已验证） |
| 预批准 | `mcp__s1__*` 由 Daemon 直接放行（T3 在 `allowedTools` 里加 `mcp__t3-code__*`）；子任务自己的操作照常按档位审批 |
| 延迟加载 | 照 T3，交给 Claude Code 的 ToolSearch，规则里已写明加载方式 |
| 超时 | `wait` 最长 45 秒，`s1_thread_wait` 默认 30 秒。服务端超时设为 120 秒留出余量；以后加回 `request_secret` 时照 T3 调到 65 分钟 |
| plan 模式 | `interactionMode: "plan"` 映射为 `--permission-mode plan` |

### 7.2 Codex（`s1-codex`）

| 项 | 做法 |
| :--- | :--- |
| 工具 | `thread/start` / `thread/resume` 的 `config` 加两个注册（`crates/s1-codex/src/wire.rs` 的 `thread_config`）：`mcp_servers.s1` 带 `disabled_tools: ["delegate_task", "s1_thread_wait"]`；`mcp_servers.s1-direct` 带 `enabled_tools: ["delegate_task", "s1_thread_wait"]`、`omit_tools_from: ["code_mode", "deferred"]`。原因见 T3 #30019：Code Mode 会把阻塞调用变成轮询，每次轮询都重发整个上下文 |
| 规则 | 每次 `turn/start` 带 `additionalContext`：`s1_orchestration_01`（第一段）、`s1_orchestration_02`（第二段），`kind: "application"`。单条上限 4000 字节，两段都在限内；Codex 只在值变化时重发。不用 `developer_instructions`，因为协作模式会覆盖它 |
| 外部内容 | 其他线程的消息等外部写入的文本放进上下文时，用 `kind: "untrusted"`（T3 `CodexAdapterV2.ts:999`） |
| 压缩 | 照 T3 处理 0.171 前后的差异：旧版本压缩后需要用 `thread/inject_items` 补回，0.171 起不再补 |
| 超时 | `tool_timeout_sec: 120` |
| plan 模式 | `interactionMode: "plan"` 映射为 Codex 的 plan 协作模式 |
| 版本 | 支持 `additionalContext` 与 `omit_tools_from` 的最低版本待 spike 确认，不支持时退回 §7.3 |

### 7.3 以后接入的 Agent

照 T3 对 ACP 的做法（`orchestrationInstructions.ts:87`）：首条用户消息包成 `<s1_instructions>…</s1_instructions>\n\n<user_request>…</user_request>`；工具可用性变化或压缩后重发；以 `/` 开头的原生命令不加。

### 7.4 `mcp-bridge`

沿用原设计：stdio MCP server，把工具调用转成 Daemon socket 上的请求，token 从环境变量读取，同时带上线程 id 与 subagent 标记。阻塞类调用（`wait`、`s1_thread_wait`）由 Daemon 等待，bridge 只转发。为守住「不暴露裸 HTTP 端口」的原则，没有改用 T3 的本地 HTTP，代价是每个线程多一到两个小进程。

---

## 8. 一次委派

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant P as 父 Agent
    participant O as 编排器
    participant K as 子 Agent
    U->>P: model:codex/gpt-5.5 审一下 auth
    P->>O: orchestrator_capabilities（本线程首次）
    O-->>P: providers · models · options 短表
    P->>O: delegate_task(task, target, mode=async)
    O->>O: 解析目标 · 档位不越级 · 准备工作区
    O->>K: 新建子线程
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

**不设上限。** Daemon 不限制同时运行的子任务数，也不限制嵌套深度。子线程照常挂工具，「子任务自己干活，除非任务要求」由 prompt 约束，和 T3 一致。Daemon 只执行 T3 本来就有的两条：子任务档位不得高于父线程，停止父线程时连带停止子任务；界面另提供一键全部取消。

---

## 9. 多环境（为云端 Daemon 预留）

s1code 之后会接入多台云端 Daemon，编排照 T3 的「关联环境」实现（#16684、#16719、#17129、#44774）。

| 能力 | 做法 |
| :--- | :--- |
| 关联 | 一台 Daemon 以设备身份配对到另一台，复用 M3 的 `s1://pair` 与 Noise_IK。链接带访问级别（只读、受监督、完全）与过期时间，状态为 reachable / unreachable / expired |
| 发现 | `s1_environment_links` 列出已关联的环境及其当前可达性；用户点名一台未关联的机器时，`s1_environment_link` 弹出关联卡片，结果以消息回到线程 |
| 转发 | 任何工具带上别的 `environmentId`，本机 Daemon 就通过链接把调用转发过去，在对方以链接的访问级别执行（T3 `PeerForwarding`） |
| 远程子任务 | `delegate_task` 带 `target.environmentId` 时，对方用 `s1_thread_launch`（带 `delegatedFrom`）开一个普通线程；本机保留任务行与 `remoteChild`，跟随对方线程直到结束，再照常唤醒父线程。`clientRequestId` 保证重试幂等，档位受链接访问级别约束 |
| 移交 | `s1_thread_handoff` 由用户在卡片里确认后，把当前线程连同代码与改动移到另一台：git bundle 走附件，对话历史走 Daemon 之间的 `thread_import`（T3 中它只允许关联的 Daemon 调用，不对线程里的 Agent 开放），`continuationPrompt` 作为对方的第一条消息 |
| 读写其他环境的线程 | `s1_thread_read`、`s1_thread_send` 等带 `environmentId` 即可 |
| 中继 | 两台 Daemon 不能直连时，经 `s1-relay` 转发密文（M4） |

客户端本身已经能同时连接多台 Daemon，但 Agent 之间的跨环境委派必须走 Daemon 之间的链接：手机或桌面离线时，任务也要能继续跑完并唤醒父线程。

---

## 10. 前端

### 10.1 @ 菜单

```mermaid
flowchart LR
    A["输入 @op"] --> B["@ 菜单<br/>线程 · 机器 · 模型（之后加文件）"]
    B -->|模型| C["model:claude/opus␠"]
    B -->|线程| T["[标题](s1-context://v1/thread/id)"]
    B -->|机器| M["[名称](s1-context://v1/environment/id)"]
    C --> D["原样发送，Daemon 不解析"]
    T --> D
    M --> D
    D --> E["Agent：delegate_task / s1_thread_read / environmentId"]
    D --> F["时间线识别 token，渲染为 chip"]
```

| 环节 | 做法（照 T3） |
| :--- | :--- |
| 菜单 | `@` 打开同一个菜单，按线程、机器、模型、文件的顺序（T3 `useComposerMenuItems.ts:211`）；机器在开启多环境后出现 |
| 匹配 | 查询按 `:`、`/`、`-` 拆词；去掉分隔符后少于 2 个字符不匹配模型；每个词都必须是模型名、短名、Agent 名中某个词的前缀；最多 8 项（`composerModelMentions.ts:17`） |
| 模型 token | `model:<instanceId>/<model>` 加一个空格，`instanceId` 与 `orchestrator_capabilities` 返回的 `providerInstanceId` 一致。语义是指名一个模型，不切换当前线程的模型（#31207） |
| 线程与机器 token | markdown 链接，只带身份不带地址（#17130：「Only identity travels, never an address」）；Agent 需要时用工具去读 |
| 识别 | 照 T3 的正则（`composerModelMentions.ts:61`），后面跟空白才成 chip |
| 数据 | 模型来自现有的 `agents()` 与 `visibleModels()`，线程来自 `ClientStore`，机器来自已连接的环境列表 |

### 10.2 NSH 实现路径

| 阶段 | 做法 | 依据 |
| :--- | :--- | :--- |
| MVP | 沿用 `app/src/ui/Input.tsx`（`nsh/base` 的 `Input`）。由 `Composer` 根据 `value` 判断触发，暂时只识别位于文本末尾的 `@`。菜单用现有的 `Menu`（`placement="top"`）；菜单打开时把 `submitBehavior` 切到 `newline`，用 `keymap.bind` 接管 ↑↓、Enter、Tab、Esc。输入框里 token 显示为纯文本，chip 只在时间线里出现 | 现有组件 |
| 阶段二 | 输入框换成 `nsh/base` 的 RichEditor：用 `suggestion` 插件处理 `@`，新增原子节点 `modelRef`、`threadRef`、`environmentRef`，用 `addNodeView` 渲染 chip；取文本时序列化成同样的 token | nsh-base 0.7.2 源码 `src/rich_editor/js/mod.rs:1688`、`:1700`、`js/extension_api.rs`；TSX 入口与 macOS 中文输入法需先 spike |

### 10.3 状态在界面上的呈现

文字优先，不做卡片（[FRONTEND.md](./FRONTEND.md) §1）：

| 位置 | 显示 |
| :--- | :--- |
| 委派行 | 一行灰字：`Delegated · Codex gpt-5.5 · Review auth flow · running 3m`；远程子任务加环境名；`executedModel` 与请求不一致时并列显示 |
| 工作台「子任务」标签 | 名下所有子任务：状态、`workState`、耗时、模型、环境、隔离方式、是否已送达；点击打开子线程 |
| 唤醒行 | 分隔线样式：`2 subtasks finished`，展开看每个结果的前几行 |
| 审批停靠 | 子任务的审批与提问停在父线程输入框上方，来源写成 `Codex · Review auth flow` |
| 状态行 | `2 subtasks running · Stop all` |
| 子线程 | 普通 Thread，有自己的输入框，标题前标出父线程 |
| 关联与移交 | `s1_environment_link`、`s1_thread_handoff` 弹出的确认卡片 |

i18n 键（`en` 与 `zh-CN`）：`composer.mention.{threads,environments,models,empty}`、`delegation.row`、`delegation.status.{queued,starting,running,waiting,completed,failed,cancelled,interrupted}`、`delegation.workState.{working,waitingForChildren,resultAvailable}`、`delegation.executedModel`、`delegation.remote`、`delegation.wake`、`delegation.runningCount`、`delegation.stopAll`、`delegation.source`、`delegation.isolation.{shared,worktree}`、`delegation.delivered`、`environment.link.card`、`environment.handoff.card`。

---

## 11. 评测与预算

### 11.1 移植 T3 的评测

- **方法照搬**：T3 的 `evals/mcp-tool-use` 是 MIT 许可。用真实 harness 请求抓下来的模板作底，换上 s1code 的注入文本与 [orchestration-tools.json](./orchestration-tools.json)；便宜模型扮演 shell；每个用例 2 到 3 个样本；`--baseline … --stop-on-regression` 用于单句改动。
- **用例**：`orchestration.ndjson` 56 个与 `threads-vs-tasks.ndjson` 27 个全部移植，共 83 个，把 `t3_` 替换为 `s1_`。关联环境相关的 12 个在 M3 前用模拟的环境链接跑。
- **成本**：T3 全量 306 个用例 3 个样本，Sonnet 约 25 美元（2026-11-10）；按比例估算，83 个用例约 7 美元。
- **准入**：移植后与 T3 在同一模型上的通过率对比，差距超过 5 个百分点就逐条查原因，再决定是否改动任何文本。

### 11.2 预算棘轮

照 T3 #25785：测试量出三个字节数，与 `crates/s1-daemon/agent-context-budget.json` 比较，超出就失败，变小时同步调低基线。目的是防止无意的增长；有意增长时在 PR 里说明并加标签即可。

| 项 | 基线 |
| :--- | ---: |
| Claude `appendSystemPrompt` | 3,064 |
| Codex `additionalContext` | 2,772 |
| MCP 工具列表（33 个） | 21,935 |

---

## 12. 需要确认的改动

**已由你决定、本版已按此修改：** 不设并发与深度上限；保留 `environmentId` 与全部参数。

**还需要确认的。** 这几条会改动 ARCHITECTURE 里已经定下的内容：

1. **唤醒策略照 T3。** 异步子任务一到终态就唤醒，同一时刻已终态的合并进一条；`wait` 的子任务在等待超时后才转为唤醒。原设计是「全部结束或首个失败时才唤醒」。
2. **去掉 `access` 参数和 `shared` 写入串行。** T3 没有这两项；串行会把并行调研也拖成串行。需要隔离写入时用 `isolation: "worktree"`。
3. **工具从 3 个改为 33 个**（M2 实现 29 个，多环境 4 个随 M3）。
4. **所有线程默认挂载**，去掉每个线程的 `orchestration_enabled` 开关，另保留一个全局开关 `agents.orchestration`。
5. **`wait` 上限从 60 秒改为 45 秒**，去掉原设计的轮询限流，都照 T3。

**保留全部参数带来的新实现项**，列出来以便评估工作量：plan 交互模式（Claude `--permission-mode plan`、Codex plan 协作模式）、线程整理状态（置顶、稍后、整理、归档、未读）、临时目录线程（`scratch`）、结构化输出（`outputSchema` 与 `s1_submit_output`）、附件暂存。

确认后同步修改：ARCHITECTURE §1（删除并发与深度上限）、§3 第 5 条、§8 全节、§9.2 的 `delegation` 行，ROADMAP M2 与 M3，FRONTEND 的输入区与时间线，SETTINGS 的环境一节，以及 `crates/s1-daemon/src/db.rs` 和 `crates/s1-protocol` 的相关类型。

---

## 13. 实施顺序

1. **协议与存储**：§5 的状态、唤醒批次、线程整理状态与谱系，`ThreadStatus` 与 `DelegationStatus` 扩展。所有请求从一开始就带 `environmentId`。
2. **`mcp-bridge`**：按 [orchestration-tools.json](./orchestration-tools.json) 注册工具（实现一个挂一个），可见条件，预算测试。
3. **编排器**：`orchestrator_capabilities`（短表与搜索）、`delegate_task`（`async` 与 `wait`、等待超时升级、worktree 准备、档位继承）、唤醒批次与 16 KB 内联、交付标记、`task_status`、`task_cancel`、停止级联与说明、`s1_pending_request`。
4. **线程工具**：list、read、send（四种模式、`freshContext`、`outputSchema`）、wait（`untilDelegatedWorkSettled`、`untilOutput`）、interrupt、launch（`workspaceStrategy`、`scratch`、附件）、`create_threads`、`s1_submit_output`、organize、update、search、configure、queue、项目与 worktree 查询、附件三件套。
5. **驱动注入**：Claude 的 `appendSystemPrompt`、`mcp_set_servers`、plan 模式与后台命令跟踪；Codex 的 `s1` / `s1-direct`、`additionalContext`、plan 协作模式，含版本探测与回退。
6. **前端 MVP**：@ 菜单（模型与线程）、时间线 chip、委派行、工作台子任务标签、唤醒行、状态行、父线程审批停靠显示子任务来源。
7. **评测**：移植 T3 的 83 个用例，在 Claude 与 Codex 上各跑一个模型，结果记入 `docs/spikes/`。
8. **M2 后半**：`s1_worktree_handoff`、`s1_thread_transfer`、`s1_workflow_stop`。
9. **M3**：环境链接（配对、访问级别、过期）、转发、远程子任务、`s1_thread_handoff` 与 `thread_import`、`@机器`、4 个环境工具上线。
10. **阶段二**：RichEditor 输入框与 chip；按 §4.4 随功能加回产品工具。
