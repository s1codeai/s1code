# s1code 多 Agent 编排方案

> **状态**：v4 已于 2026-12-01 确认，按 §14 的顺序实施中；已实现的部分以代码与测试为准。依据见 [research/t3code-orchestration.md](./research/t3code-orchestration.md)。
> **方针**：契约与行为完全对照 T3 Code，T3 有现成做法的地方一律照搬，不自己设计；代码按 Rust 的惯常写法实现（§13）。只替换品牌名；不属于编排、s1code 也还没有的产品功能（PR、浏览器预览、设备等）暂不挂载，上线时同样照搬。
> **工具定义**：33 个工具的完整定义见 [orchestration-tools.json](./orchestration-tools.json)，取自 T3 开源 main `a5031e5e` 的实际下发版本。

---

## 0. 结论

1. **工具照搬，零偏差。** 33 个编排相关工具，描述与 schema 全部是 T3 原样，只把 `t3_` 换成 `s1_`、T3 换成 s1code。
2. **传输照搬。** Daemon 在本机 HTTP 监听上提供 `/mcp`，每个 Agent 会话发一枚 Bearer token（T3 `McpSessionRegistry`）；附件上传走同一监听下的上传地址。Claude 与 Codex 都以 HTTP 方式接入，Codex 另有一个 direct 注册。
3. **多环境照搬。** 一台 Daemon 以 OAuth MCP 客户端身份登录另一台的 `/mcp`（T3 peer link）；所有工具带 `environmentId`，`delegate_task` 可以把子任务派到云端 Daemon。
4. **规则照搬。** 权限四档（含 `auto`）、`async` 与 `wait`、逐个唤醒同批合并、16 KB 内联结果、权限不越级、子线程照常挂工具、不设并发与深度上限、默认对所有线程挂载且不提供关闭开关（T3 #41893）。
5. **prompt 照搬。** 编排规则原文，只去掉未挂载工具的说明（这也是 T3 的规则）。体积：Claude 3,073 字节，Codex 2,774 字节，工具 22,265 字节。
6. **状态照搬。** T3 的任务状态、`workState`、交付状态、唤醒批次、线程整理状态与谱系全部进 Daemon 和界面。
7. **前端照搬。** 输入框用 NSH 的 RichEditor（对应 T3 的 Tiptap 编辑器），`@` 菜单按线程、机器、模型、文件排列，消息里是纯文本 token；子任务的打开方式、审批冒泡、停止与归档规则照 T3。
8. **评测照搬。** 移植 T3 的 `evals/mcp-tool-use`（MIT）及其工作流程。
9. **照搬后与 s1code 既有设计冲突的 4 处**列在 §12：本机 HTTP 监听、Daemon 之间的传输、权限档位数、chip 配色。

---

## 1. 修订记录

| 版本 | 做法 | 问题 |
| :--- | :--- | :--- |
| v1 | 压到 `delegate` 与 `cancel` 两个工具，105 tokens 规则，状态推送代替查询 | 删掉了 T3 已验证的核心能力 |
| v2 | 恢复 13 个编排核心工具 | 仍裁剪参数，去掉 `environmentId`，自加并发与深度上限 |
| v3 | 参数全量、33 个工具、去掉上限 | 仍有自己设计的部分（见下表） |
| v4 | 完全对照 T3 | — |

v3 → v4 改回 T3 的地方：

| v3 自己的做法 | v4（T3 的做法） |
| :--- | :--- |
| `runtimeMode` 去掉 `auto` | 保留；s1code 采用 T3 的四档权限与映射（§5.4） |
| `s1_thread_launch` 去掉 `workflowRun` | 保留原样 |
| 附件改为传本机文件路径；附件工具加了 `environmentId` | 改回 T3 的上传地址流程与原始参数 |
| stdio `mcp-bridge` | 本机 HTTP `/mcp` + 每会话 Bearer token |
| Daemon 之间复用 `s1://pair` 与 Noise_IK | T3 peer link：OAuth 客户端登录对方 `/mcp` |
| 全局关闭开关 `agents.orchestration` | 不提供（T3 #41893 明确拒绝） |
| MCP 超时 120 秒 | 65 分钟（T3 为 `request_secret` 预留，照搬） |
| `depth` 字段、一键全部取消 | 去掉；停止父线程即连带停止子任务（T3） |
| 输入框 MVP 用纯文本 `Input`，只识别末尾的 `@` | RichEditor 内联 chip（对应 T3 的 Tiptap） |
| 「Settings → Environments」 | 照 T3 的「Settings → Labs → Linked environments」，默认关闭 |
| 评测准入「差距超过 5 个百分点」 | T3 的流程：改前必须失败、改后必须通过，`--baseline --stop-on-regression` |

---

## 2. 移植规则

1. **照搬**：工具、参数、描述、返回字段、错误码与文案、注入文本、唤醒与权限规则、传输与凭证、多环境、前端交互、评测流程，全部以 T3 开源 main `a5031e5e` 为准。
2. **只替换品牌名**：`t3_` → `s1_`，T3 Code → s1code，MCP 服务名 `t3-code` / `t3-code-direct` → `s1code` / `s1code-direct`，`t3-context://` → `s1-context://`，`T3-Mode-Limit` → `S1-Mode-Limit`，`t3code-peer-link` → `s1code-peer-link`。
3. **产品功能随上线移植**：s1code 还没有的产品功能，工具和说明都不挂。这本身就是 T3 的规则：「Instructions for unavailable tools would steer the model away」（`CodexDeveloperInstructions.ts`）。功能上线时连同 T3 的说明原样加回。
4. **T3 的做法与 s1code 已定的设计冲突时**，在 §12 列出，不自行折中。

---

## 3. 结构

```mermaid
flowchart LR
    subgraph CL["客户端"]
        CMP["RichEditor 输入框<br/>@ 线程 · 机器 · 模型"]
        TL["时间线 · 右侧子任务标签"]
        DOCK["审批停靠<br/>子任务审批带名字冒泡"]
    end
    subgraph D["s1-daemon"]
        ORC["编排器<br/>任务状态 · 唤醒批次 · 交付"]
        MCP["/mcp（本机 HTTP）<br/>33 工具 · 每会话 Bearer"]
        PEER["peer link<br/>OAuth 客户端 · S1-Mode-Limit"]
    end
    subgraph P["线程里的 Agent"]
        PC["Claude Code<br/>appendSystemPrompt + mcp_set_servers(http)"]
        PX["Codex<br/>additionalContext + s1code / s1code-direct"]
    end
    K["子线程<br/>同样挂工具（subagent 标记）"]
    R["云端 Daemon 的 /mcp"]
    CMP -->|message.send| ORC
    ORC -->|启动并注入| P
    P -->|HTTP + Bearer| MCP
    MCP --> ORC
    ORC -->|新建子线程| K
    K -->|终态 · 提问 · 审批| ORC
    ORC -->|唤醒：结果内联 ≤16KB| P
    ORC --> PEER
    PEER -->|HTTPS / Tailscale + OAuth token| R
    ORC --> TL
    ORC --> DOCK
```

---

## 4. 工具

### 4.1 清单

| 组 | s1code | T3 原名 | 字节 | 可见条件（照 T3 `EnabledWhen`） | 实现 |
| :--- | :--- | :--- | ---: | :--- | :--- |
| 编排核心 | `orchestrator_capabilities` | 同名 | 292 | 总是 | M2 |
| | `delegate_task` | 同名 | 1,927 | 线程内 | M2 |
| | `task_status` | 同名 | 405 | 线程内 | M2 |
| | `task_cancel` | 同名 | 398 | 线程内 | M2 |
| | `s1_thread_list` | `t3_thread_list` | 676 | 总是 | M2 |
| | `s1_thread_read` | `t3_thread_read` | 943 | 总是 | M2 |
| | `s1_thread_send` | `t3_thread_send` | 983 | 总是 | M2 |
| | `s1_thread_wait` | `t3_thread_wait` | 690 | 总是 | M2 |
| | `s1_thread_interrupt` | `t3_thread_interrupt` | 446 | 总是 | M2 |
| | `s1_thread_launch` | `t3_thread_launch` | 3,132 | 总是 | M2 |
| | `create_threads` | 同名 | 1,232 | 线程内 | M2 |
| | `s1_pending_request` | `t3_pending_request` | 511 | 总是 | M2 |
| | `s1_background_wait` | `t3_background_wait` | 404 | 能在后台工作时保持的 provider（Claude） | M2 |
| 线程与 worktree | `s1_submit_output` | `t3_submit_output` | 326 | 线程内 | M2 |
| | `s1_thread_organize` | `t3_thread_organize` | 547 | 总是 | M2 |
| | `s1_thread_update` | `t3_thread_update` | 449 | 总是 | M2 |
| | `s1_thread_search` | `t3_thread_search` | 430 | 总是 | M2 |
| | `s1_thread_configure` | `t3_thread_configure` | 485 | 总是 | M2 |
| | `s1_queue` | `t3_queue` | 852 | 总是 | M2 |
| | `s1_worktree_status` | `t3_worktree_status` | 240 | 线程内 | M2 |
| | `s1_worktree_list` | `t3_worktree_list` | 522 | 总是 | M2 |
| | `s1_worktree_handoff` | `t3_worktree_handoff` | 811 | 线程内 | M2 |
| | `s1_thread_transfer` | `t3_thread_transfer` | 803 | 总是 | M2 |
| 项目 | `s1_project_list` | `t3_project_list` | 248 | 总是 | M2 |
| | `s1_project_read` | `t3_project_read` | 225 | 总是 | M2 |
| 附件 | `s1_attachment_prepare_upload` | `t3_attachment_prepare_upload` | 530 | 总是 | M2 |
| | `s1_attachment_discard` | `t3_attachment_discard` | 206 | 总是 | M2 |
| | `s1_thread_send_attachments` | `t3_thread_send_attachments` | 878 | 总是 | M2 |
| Claude Workflow | `s1_workflow_stop` | `t3_workflow_stop` | 366 | 总是 | M2 |
| 多环境 | `s1_environment_links` | `t3_environment_links` | 326 | 关联环境开启 | M3 |
| | `s1_environment_link` | `t3_environment_link` | 941 | 关联环境开启 | M3 |
| | `s1_environment_unlink` | `t3_environment_unlink` | 327 | 关联环境开启 | M3 |
| | `s1_thread_handoff` | `t3_thread_handoff` | 714 | 关联环境开启 | M3 |
| **合计** | **33** | | **22,265** | | |

- **字节**：按 `tools/list` 里的名称、描述、`inputSchema` 计。
- **线程内**：T3 的 `hiddenFromOutsideClients`，外部 MCP 客户端看不到。
- **关联环境开启**：T3 的 `hiddenWhileLinksOff`。`environmentId` 参数在所有工具上一直都在，与 T3 一致。
- **`t3_thread_import`** 是 `linkedCallersOnly`，只允许关联的 Daemon 调用，属于 Daemon 之间的协议（§9），不列入 Agent 的工具。

### 4.2 参数依赖的能力

参数照 T3 全量保留，下面这些需要 s1code 具备对应能力，全部照 T3 实现：

| 参数 | 需要的能力 |
| :--- | :--- |
| `outputSchema`、`untilOutput` | 目标线程用 `s1_submit_output` 返回结构化结果 |
| `attachments` | 附件上传流程：`s1_attachment_prepare_upload` 返回上传地址，Agent POST 文件字节，再用 `attachmentId` 发送（T3 `AttachmentUpload.ts`，路径前缀 `/api/attachments/upload`） |
| `interactionMode` | plan 交互模式：Claude `permissionMode: "plan"`，Codex 每轮 `collaborationMode.mode`（§5.4） |
| `runtimeMode: "auto"` | 第四档权限（§5.4） |
| `scratch` | T3 的无项目 Scratch 文件夹，含其清理规则 |
| `settled`、`snoozed` | 线程整理状态（§5.3） |
| `workflowRun` | T3 的 Workflows 功能（v0.1.12 beta）。移植该功能之前，带这个参数的调用按 T3 的错误返回 |
| `environmentId`、`target.environmentId`、`target.projectId`、`delegatedFrom` | 关联环境（§9） |
| `freshContext` | 新上下文（M2 原计划内） |

### 4.3 暂不挂载

| 内容 | 随哪一阶段照搬 |
| :--- | :--- |
| PR 与 CI（19 个工具）、Issue（9 个），以及 PR 链接规则 | Phase 3「PR / Issue 监控」 |
| `schedule_task` 等 4 个定时工具 | Phase 3「定时任务」 |
| `request_secret`、`send_to_user` 及其说明 | 对应能力上线时 |
| `<runtime_info>`（告诉 Agent 运行在哪个 harness、文件链接与媒体嵌入格式） | 界面支持点击文件链接与嵌入媒体时 |
| 浏览器预览、设备、HTML 渲染、主题、项目增删改与克隆、反馈、MCP 服务管理 | 不在当前规划内 |

### 4.4 示例：`delegate_task`

下面是 `delegate_task` 的定义，与 T3 实际下发的版本（本次调研在 T3 线程里用 ToolSearch 取得）逐字一致：

```json
{
  "name": "delegate_task",
  "description": "Start one child agent with only `task`. No parent history. Separate checkout or PR per child: `isolation:'worktree'`. Keep `taskId` for `task_status` and `task_cancel`. No secrets in `task`.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "clientRequestId": {
        "type": "string"
      },
      "interactionMode": {
        "enum": [
          "inherit",
          "default",
          "plan"
        ],
        "type": "string"
      },
      "isolation": {
        "description": "'shared' (default): parent checkout. 'worktree': new prepared checkout from the parent commit, for a separate checkout or PR per child. Uncommitted edits stay out.",
        "enum": [
          "shared",
          "worktree"
        ],
        "type": "string"
      },
      "mode": {
        "description": "Default 'async'. 'wait' only if this turn needs the result. A question or approval ends the wait.",
        "enum": [
          "async",
          "wait"
        ],
        "type": "string"
      },
      "role": {
        "enum": [
          "implementation",
          "research",
          "review",
          "design",
          "test",
          "general"
        ],
        "type": "string"
      },
      "runtimeMode": {
        "description": "Omit unless the user asks for a supervised child. Narrow modes pause for human approval, not read-only. Above yours is rejected.",
        "enum": [
          "inherit",
          "approval-required",
          "auto-accept-edits",
          "auto",
          "full-access"
        ],
        "type": "string"
      },
      "target": {
        "properties": {
          "driverKind": {
            "type": "string"
          },
          "environmentId": {
            "type": "string"
          },
          "model": {
            "type": "string"
          },
          "options": {
            "anyOf": [
              {
                "items": {
                  "properties": {
                    "id": {
                      "type": "string"
                    },
                    "value": {
                      "anyOf": [
                        {
                          "type": "string"
                        },
                        {
                          "type": "boolean"
                        }
                      ]
                    }
                  },
                  "required": [
                    "id",
                    "value"
                  ],
                  "type": "object"
                },
                "type": "array"
              },
              {
                "additionalProperties": {
                  "anyOf": [
                    {
                      "type": "string"
                    },
                    {
                      "type": "boolean"
                    }
                  ]
                },
                "type": "object"
              }
            ],
            "description": "Ids vary by provider; see `orchestrator_capabilities`. Given values override inherited. [] or {} clears."
          },
          "projectId": {
            "type": "string"
          },
          "providerInstanceId": {
            "type": "string"
          }
        },
        "type": "object"
      },
      "task": {
        "type": "string"
      },
      "timeoutMs": {
        "description": "Mode 'wait' only. At most 45 s. A timeout does not cancel the child.",
        "type": "number"
      },
      "title": {
        "type": "string"
      }
    },
    "required": [
      "task"
    ]
  }
}
```

### 4.5 返回值与错误

照 T3 contracts（`packages/contracts/src/orchestratorMcp.ts`）。`delegate_task` 的返回字段：`taskId`、`childThreadId`、`remoteChild`、`link`、`childRunId`、`childNodeId`、`status`、`workState`、`hasPendingChildRuns`、`latestTerminalRunId`、`latestTerminalStatus`、`latestTerminalSummary`、`latestTerminalResultContextTransferId`、`providerInstanceId`、`model`、`executedModel`、`options`、`summary`、`resultContextTransferId`、`hasPendingQuestion`、`pendingApproval`、`waitTimedOut`、`next`。

运行中任务的 `next`：`Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.`

错误码与文案照 T3：`parent_not_active`、`runtime_mode_escalation_denied`、`invalid_request`、provider 不可用等。

---

## 5. 状态

都在 Daemon 与界面里，不进 Agent 的上下文。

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
| `completionDelivery` | pending / claimed / delivered | 已被 `task_status` 或 `s1_thread_read` 读过的结果不重复投递 |
| `pendingQuestion`、`pendingApproval` | 请求 id、类别、所属 run | 审批冒泡到父线程；`wait` 遇到时结束等待 |
| `model`、`executedModel`、`options` | 请求的 / provider 报告的 | 界面显示 |
| `role`、`isolation`、`runtimeMode`、`interactionMode`、`title` | 派发参数 | 界面与审计 |
| `remoteChild` | `{ environmentId, threadId, label }` | 派到其他环境的子任务 |
| `resultContextTransferId` | 结果的上下文转移 id | 配合 `s1_thread_transfer` |
| `clientRequestId` 回执 | 命令 id | 重试幂等 |

### 5.2 父线程的唤醒批次

每个父 run 维护 `delegatedCompletion`：`disposition`、`nextGeneration`、`delivery { generation, messageId, taskIds }`。照 T3 `Orchestrator.ts:2301` 实现：子任务到终态时，若无在途投递就分配新一代，把所有已终态且未送达的兄弟任务放进同一条唤醒消息；provider 确认收到后标记送达，再为期间新完成的任务预留下一代。

### 5.3 线程

- **运行状态**：idle、preparing、queued、starting、running、waiting、completed、interrupted、failed、cancelled、rolled_back（T3 全集）。
- **整理状态**：置顶、`snoozedUntil`、settled、archived、未读，对应 `s1_thread_organize`。T3 的规则：整理本线程在本轮结束时生效；失败的一轮或有排队消息时保持活跃。
- **谱系**：父线程、`relationshipToParent`（subagent 等）、`delegatedFrom`。
- **归档**：父线程还有进行中的子任务时不能归档，需要先等待或取消（T3 `docs/user/subagents.md`）。

### 5.4 权限与交互模式

照 T3 的四档与映射（`ClaudeAdapterV2.ts:3866`、`CodexAdapterV2.ts:875`）：

| 档位 | Claude `permissionMode` | Codex `approvalPolicy` / `approvalsReviewer` / `sandboxPolicy` |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `user` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `user` / `workspaceWrite` |
| `auto` | `auto` | `on-request` / `auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions` | granular（只保留 MCP 询问） / `user` / `dangerFullAccess` |

`interactionMode: "plan"` 时 Claude 用 `permissionMode: "plan"`；Codex 每次 `turn/start` 都带 `collaborationMode: { mode, settings }`，退出 plan 时也要带上 default 来清除。

### 5.5 数据模型改动

M2 还没有实现，schema 尚未发布，可以直接改：`delegations` 补齐 §5.1 字段并删除 `access`；父 run 增加唤醒批次；`threads` 增加运行状态全集、整理状态与谱系，删除 `orchestration_enabled`；权限档位增加 `auto`；`DelegationStatus` 扩展为 8 种；`ItemBody::Delegation` 增加 `model`、`executed_model`、`role`、`isolation`、`work_state`、`title`、`remote_child`。

---

## 6. Prompt

### 6.1 与 T3 原文对照

| T3 原文 | v4 |
| :--- | :--- |
| 编排第一段五条 | 原样 |
| 新线程只在用户要求时开，worktree 基准分支规则 | 原样 |
| 给了线程 id 先读再答；要求整理线程时调用 organize | 原样 |
| 其他机器、继续本线程用 handoff；未关联的机器用 link，不在聊天里要配对码；没有链接工具时提示开启「Settings → Labs → Linked environments」 | 原样 |
| 回复里用 `link` 提线程；工具可能晚点加载 | 原样 |
| `request_secret` 与 sudo、`schedule_task`、MCP 服务管理 | 工具未挂载，说明不注入 |
| 可视化与预览、设备、浏览器 | 同上 |
| PR 链接规则、`<runtime_info>` | 同上（§4.3） |
| Claude：Background work you wait on | 原样 |
| Claude：send_to_user | 工具未挂载，说明不注入 |

### 6.2 注入全文

第一段（1,511 字节，Codex 的 `s1code_orchestration_01`）：

```text
## s1code orchestration

Ordinary coding tasks need no s1code tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. A native type on another provider's model counts too. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `s1_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `s1_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to.
```

第二段（1,263 字节，Codex 的 `s1code_orchestration_02`）：

```text
- `s1_thread_launch` and `create_threads` make new top-level threads, only when the user asks for a new thread. "Subagent", "delegate", and "parallel" never mean one. Worktree thread: set `workspaceStrategy`. Honor a requested base. Otherwise independent work uses the default branch as `remote/branch` with `startFromOrigin:true`; with no remote, use the local default. Required unpublished commits and dependent work use their local base. Shell worktrees don't bind it, and no checkout setup in its prompt. No `workspaceStrategy`: project root, not your worktree.
- Given a thread id, `s1_thread_read` it before you answer about it. Asked to settle a thread, this one too: `s1_thread_organize`.
- Another machine: `s1_environment_links` lists linked ones. Pass its `environmentId` and that machine's `threadId` to s1code tools. Continuing this thread there: `s1_thread_handoff`, not a delegate.
- Unlinked ("delegate this to my vps"): `s1_environment_link` with a `hint` from the user's words, never a pairing code in chat. No link tools: say to enable Settings → Labs → Linked environments.
- In your reply, mention a thread by its `link`, verbatim, never a plain title or bare id.
- s1code tools may load late. Try the name once before you call it absent.
```

Claude 追加（295 字节）：

```text
### Background work you wait on

To wait for a background command or Monitor you started (tests, a build), call `s1_background_wait` with its task ID before you end your turn. Do not mark work you leave running, or PRs. s1code MCP tools are deferred: load one with ToolSearch before you call it.
```

合计：Claude 3,073 字节，Codex 2,774 字节。

### 6.3 唤醒消息、停止说明、子线程

- **唤醒**：照 T3 `delegatedCompletionWakeDetail`（`Orchestrator.ts:997`），每个任务一段 `Delegated task <id> (<title>) in child thread <id> [<status>]:\n<结果>`，多个任务共享 16,000 字节内联预算，放不下的提示 `Use task_status with taskId <id> to read the result.`
- **停止**：父线程 Stop 后照 `RestartBackgroundNote` 补一条说明，列出被一并停止的子任务。
- **子线程**：只收到 `task`（`role` 不是 general 时加前缀 `Act as the <role> sub-agent for this task.`），照常注入规则、挂工具，凭证带 subagent 标记。

---

## 7. 传输与注入

### 7.1 `/mcp` 与凭证（照 T3 `McpSessionRegistry`、`ProviderSessionManager`）

- Daemon 在 HTTP 监听上提供 `/mcp`。监听地址未指定时，下发给 Agent 的端点是 `http://127.0.0.1:<port>/mcp`。
- 每次准备 provider 会话时签发凭证：`providerSessionId`（UUID），32 字节随机 token 作为 `Authorization: Bearer …`，Daemon 只存 SHA-256 哈希。作用域包含 environmentId、threadId、providerInstanceId、是否子线程，以及能力集（orchestration、worktree，开启后加 background-wait 等）。
- 凭证有活跃窗口，空闲超时失效；同一线程重新准备时，凭证仍匹配就复用，否则吊销旧的再签发。
- 附件上传走同一监听下的 `/api/attachments/upload/<id>`，地址由 `s1_attachment_prepare_upload` 签发。

### 7.2 Claude Code（`s1-claude`）

| 项 | 做法（照 T3 `ClaudeAdapterV2.ts`） |
| :--- | :--- |
| 规则 | `initialize` 控制请求带 `appendSystemPrompt` = 第一段 + 第二段 + 后台等待段；用户启动参数里的追加文本合并进同一个值（`:2656`） |
| 工具 | 启动后用 `mcp_set_servers` 控制请求注册 `s1code: { type: "http", url, headers: { Authorization }, timeout: 65 分钟 }`，并带上用户自己的 MCP 服务（T3 在 `:1950` 调 `setMcpServers`，同样不经命令行参数） |
| 预批准 | `allowedTools` 加 `mcp__s1code__*`；只读沙箱下只预批准只读工具（`:2940`）。用户自己的服务不预批准 |
| 延迟加载 | 交给 Claude Code 的 ToolSearch |
| 权限 | §5.4 的映射 |

### 7.3 Codex（`s1-codex`）

| 项 | 做法（照 T3 `CodexAdapterV2.ts`） |
| :--- | :--- |
| 工具 | `thread/start` / `thread/resume` 的 `config`：`mcp_servers.s1code = { url, http_headers: { Authorization }, tool_timeout_sec: 3900, disabled_tools: ["s1_thread_wait", "delegate_task"] }`；`mcp_servers.s1code-direct` 同样的地址与凭证，`enabled_tools: ["s1_thread_wait", "delegate_task"]`、`omit_tools_from: ["code_mode", "deferred"]`（`:1718`、`:1744`，原因见 T3 #30019） |
| 规则 | 每次 `turn/start` 带 `additionalContext`：`s1code_orchestration_01`、`s1code_orchestration_02`，`kind: "application"`；外部写入的内容用 `kind: "untrusted"`；单条不超过 4000 字节 |
| 压缩 | 照 T3 处理 0.171 前后差异（`:2262`） |
| 权限与模式 | §5.4 的映射；每轮带 `collaborationMode` |

### 7.4 以后接入的 Agent

照 T3：没有系统字段的 Agent 把规则包成 `<s1code_instructions>` 前置到首条消息（`orchestrationInstructions.ts:87`）；不能自己延迟加载工具的客户端用 `s1code-tool-exposure` 头选择 `deferred` 或 `deferred-proxy`（`McpToolExposure.ts`）。

---

## 8. 一次委派

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant P as 父 Agent
    participant O as 编排器（/mcp）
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
    O-->>U: 父线程审批停靠显示（带子任务名）
    U->>O: 回答（父 Agent 也可用 s1_pending_request 代答）
    K->>O: completed
    O->>O: 合并同批已终态的兄弟任务
    O->>P: 唤醒：结果内联 ≤16KB
    P->>U: 汇总
```

不设并发与深度上限。Daemon 只执行 T3 本来就有的规则：子任务档位不得高于父线程；停止父线程连带停止子任务；父线程有进行中的子任务时不能归档。

---

## 9. 多环境（照 T3 peer link）

依据 T3 `apps/server/src/peer/*` 与 `docs/internals/05_remote.md`：

| 能力 | 做法 |
| :--- | :--- |
| 开关 | 「Settings → Labs → Linked environments」，默认关闭；关闭时环境工具不可见，`environmentId` 参数仍在 |
| 链接 | 本机以 OAuth MCP 客户端（`s1code-peer-link`）身份登录对方的 `/mcp`，用对方给的配对码完成授权，不需要浏览器。对方的会话 token 存进本机的密钥库。对方在「Sharing & access」里把它当作一个普通会话列出和吊销，并负责到期与续期 |
| 地址 | 对方的基础地址规范为 origin。配对码与 token 会发过去，所以只接受 https；明文 http 只允许本机与 Tailscale 地址。路由只是提示，发送凭证前先确认对方确实是预期的环境 |
| 转发 | 带别的 `environmentId` 的工具调用，经 `PeerMcpClient` 以外部 Agent 身份调用对方的同名工具，并带上 `S1-Mode-Limit` 头；对方取它与链接授权中更窄的一方 |
| 远程子任务 | `delegate_task` 带 `target.environmentId` 时，对方开一个普通线程（带 `delegatedFrom`），本机保留任务行与 `remoteChild` 并跟随到结束，再照常唤醒父线程；`clientRequestId` 保证重试幂等（`RemoteDelegation.ts`） |
| 移交 | `s1_thread_handoff` 弹出卡片，用户确认后把线程连同代码与改动移过去：git bundle 走附件，历史走对方的 `thread_import`（`linkedCallersOnly`），`continuationPrompt` 作为对方的第一条消息 |
| 读写对方线程 | 各线程工具带 `environmentId`；本机可只读地观看对方运行的子任务 |
| 云端穿透 | T3 用 T3 Connect 隧道让外部访问环境的 `/mcp`；s1code 需要对应的隧道（见 §12 第 2 条） |

---

## 10. 前端

### 10.1 输入框与 @ 菜单（照 T3 `ChatComposer.tsx`、`useComposerMenuItems.ts`、`composerModelMentions.ts`、`docs/user/composer.md`）

| 环节 | 做法 |
| :--- | :--- |
| 编辑器 | NSH `nsh/base` 的 RichEditor，对应 T3 的 Tiptap 编辑器：`suggestion` 插件处理 `@`，原子节点渲染 chip，取文本时序列化为 token（nsh-base 0.7.2 源码 `src/rich_editor/js/mod.rs:1688`、`:1700`、`js/extension_api.rs`） |
| 菜单 | `@` 打开同一个菜单，依次是线程、机器（开启关联环境后）、模型、文件 |
| 模型 | 查询按 `:`、`/`、`-` 拆词；去掉分隔符后少于 2 个字符不匹配；每个词必须是模型名、短名、子 provider、驱动名或 provider 显示名中某个词的前缀；最多 8 项。插入 `model:<instanceId>/<model>` 加空格，后面跟空白才成 chip；只指名模型，不切换当前线程的模型 |
| 线程 | 输入标题的一部分匹配；也可以从侧栏把线程拖到输入框，或粘贴线程链接。消息里只带 `[标题](s1-context://v1/thread/<id>)` 引用，Agent 需要时读 |
| 机器 | `[名称](s1-context://v1/environment/<id>)`，只带身份不带地址（#17130） |
| chip | provider 图标加模型显示名；点开显示名称、provider 与完整引用。T3 按 provider logo 的色相给 chip 着色（见 §12 第 4 条） |

### 10.2 子任务与审批（照 T3 `docs/user/subagents.md`、`permission-modes.md`）

| 场景 | 做法 |
| :--- | :--- |
| 对话里 | 子任务显示为一项，点击后默认在右侧面板以标签打开，⌘/Ctrl 点击或中键在主视图打开；设置项「Open subagents and side chats in」可改默认 |
| 线程内 | 「Agents」列出本线程的子任务 |
| 原生子 Agent | Claude、Codex 自己派生的子 Agent 只读展示，审批带子 Agent 名字冒泡到父线程 |
| 审批 | 子任务的审批出现在父线程，带子任务名字，可直接在父线程处理；Claude 有待批审批时直接输入回复，等于拒绝并把反馈交给那个 Agent |
| 停止与归档 | 停止父线程连带停止子任务；有进行中的子任务时父线程不能归档 |
| 远程子任务 | 可只读地实时观看对方机器上的线程 |
| 关联与移交 | `s1_environment_link`、`s1_thread_handoff` 的确认卡片 |

外观沿用 [FRONTEND.md](./FRONTEND.md) §1 的文字优先风格；交互与信息照 T3。

---

## 11. 评测与预算（照 T3）

- **评测**：移植 `evals/mcp-tool-use`（MIT）。用真实 harness 请求抓下来的模板作底，换上 s1code 的注入文本与 [orchestration-tools.json](./orchestration-tools.json)；便宜模型扮演 shell；`orchestration.ndjson` 56 个与 `threads-vs-tasks.ndjson` 27 个用例全部移植，`t3_` 换成 `s1_`。默认每个用例 2 个样本，两者不一致时加跑第 3 个。改任何注入文本都按 T3 的流程：先用 `--dry-run` 确认用例能构建，在改前的文本上必须失败、改后必须通过；单句改动用 `--baseline <results.jsonl> --stop-on-regression`。
- **预算棘轮**：照 T3 #25785，测试量出三个字节数，与基线文件比较，任何一个比主分支大就失败；要增长由维护者加 `agent-context-increase` 标签。当前基线：Claude 追加 3,073，Codex 附加上下文 2,774，工具列表 22,265。

---

## 12. 决定记录

2026-12-01 确认：全部照 T3。

- 不设并发与深度上限；`environmentId` 与全部参数照 T3。
- 唤醒策略、去掉 `access` 与 `shared` 写入串行、33 个工具、所有线程默认挂载且不提供关闭开关、`wait` 上限 45 秒。
- Daemon 在本机回环地址提供 `/mcp`（取代 stdio `mcp-bridge`）。
- Daemon 之间照 T3 peer link 走 HTTPS 或 Tailscale 上的 OAuth；云端 Daemon 在 NAT 后面时由 `s1-relay` 承担 T3 Connect 的角色。
- 权限四档，加入 `auto`。
- 模型 chip 按模型厂商 logo 的色相着色（FRONTEND §1 的唯一例外）。

ARCHITECTURE、ROADMAP、FRONTEND、SETTINGS 已同步。

---

## 13. Rust 移植

T3 是 TypeScript + Effect，s1code 是 Rust。照搬的是 T3 的契约与行为，不是代码：工具名、参数、返回字段、错误码、状态值、文案、注入文本逐字一致，行为对照 T3 源码实现；代码本身按 Rust 的惯常写法组织，不把 TS 的写法翻译过来。

| T3 | s1code |
| :--- | :--- |
| `effect/ai` 的 `Tool.make` + Schema | [orchestration-tools.json](./orchestration-tools.json) 作为唯一来源，编译时嵌入并一次解析成 `rmcp::model::Tool` |
| `packages/contracts/src/orchestratorMcp.ts` 的入参 Schema | 每个工具一个 `#[derive(Deserialize)]` 结构体；T3 的边界规则做成类型：`Text<MAX>`（去空白、非空、长度上限）、`Limit<MAX>`（正整数，超过上限截断）、`Options`（数组或对象两种写法）、`json_or_text`（`target` 接受 JSON 字符串）、`Inheritable<T>`（`"inherit"` 或具体值） |
| 返回值 Schema | 每个结果一个 `#[derive(Serialize)]` 结构体，字段顺序照 T3；时间用 `IsoTime` 序列化成 `toISOString` 的格式 |
| 字符串字面量联合 | 枚举：`DelegationStatus`、`CompletionWake`、`CompletionDelivery`、`Isolation`、`DelegationMode`、`InteractionMode`、`WorkState`（`s1-protocol::task`），由 `string_enum!` 生成 serde 名、`as_str`、`parse`，保证三者一致 |
| `OrchestratorMcpFailure` | `ToolError { code: FailureCode, message }`（`thiserror`），T3 的 16 个错误码全部是枚举成员；`StoreError` 与 serde 错误经 `From` 转换，工具里直接用 `?` |
| `McpHttpServer`（Effect HTTP） | `rmcp` 的 `StreamableHttpService`（无状态、JSON 响应）挂在 `hyper` 上，路由 `/mcp` |
| `McpSessionRegistry` | `mcp/registry.rs`：32 字节随机 token，以 SHA-256 摘要（`[u8; 32]`）为键，会话 id 用 `uuid` |
| `McpToolExposure`、`EnabledWhen` | `ToolName` 枚举即已实现的工具集；`catalog::resolve` 按作用域决定可见与可调 |
| `OrchestratorMcpService` | `mcp/tools/`：`capabilities`、`tasks`、`threads`、`projects` 各一个模块，统一接收 `Context { engine, scope }` |
| `DelegatedCompletionDelivery` | `mcp/wake.rs`：子线程一轮结束经 `Notices` 的通道串行处理，合并唤醒；显式取消与停止父线程把交付标为 `disposed`，不唤醒 |
| 等待（`wait` 模式） | `tokio::sync::watch` 订阅状态变化，`timeout_at` 到期即升级唤醒，不存在漏通知的窗口 |
| worktree 准备 | `mcp/worktree.rs` 用 `tokio::process` 调 git，不阻塞运行时 |
| 子任务表 | `store/tasks.rs`：`DelegatedTask` 全部字段带类型，未知取值读出时报错而不是静默兜底；部分更新用 `TaskUpdate` |
| `ClaudeAdapterV2` 的注入 | `s1-claude`：`initialize` 加 `appendSystemPrompt`，会话开始后发 `mcp_set_servers`；Claude 设置用结构体解析 |
| `CodexAdapterV2` 的注入 | `s1-codex`：`thread/start` 配置的 `mcp_servers.*` 用结构体序列化，`turn/start` 加 `additionalContext` |
| `evals/mcp-tool-use` | 保持 TypeScript，放在仓库的 `evals/` 下，读取 s1code 的注入文本与工具定义 |

### 13.1 尚未对齐 T3 的地方

下列各项已补齐，行为照 T3：

- **附件**：`s1_attachment_prepare_upload` 签发 HMAC 令牌，`POST /api/attachments/upload/<token>` 落盘到 `<home>/attachments`；`s1_attachment_discard` 只许签发者丢弃；`s1_thread_send_attachments` 与 `s1_thread_launch` 把待传附件复制进目标线程的编号。消息正文末尾列出保存路径；Claude 收到图片与 PDF 文档块（会话 28 MiB / 100 页预算），Codex 收到 data URL 图片。
- **标题生成**：`regenerate_title` 与 launch 的 `generateTitle` 在后台调用代理 CLI（`claude -p --json-schema`、`codex exec --output-schema`），提示词、上下文截取、标题清洗与失败信息照 T3；改名或归档撤销进行中的生成。
- **向用户提问**：Claude 的 AskUserQuestion 与 Codex 的 `item/tool/requestUserInput` 成为提问条目，界面在输入框上方作答，父线程被唤醒后可用 `s1_pending_request` 代答。
- **后台命令**：跟踪 Claude 的后台命令与 Monitor，`s1_background_wait` 与线程状态照 T3。
- **搜索**：拼写容错、连写词、NFKD 去重音与两轮排序已移植。
- **线程链接**：`[标题](s1-thread://v2/local/<id>)`，与 T3 的 `formatThreadLink` 一致；`@` 线程芯片送给代理前投影成 `<s1_context>` 信封。
- **输入框**：RichEditor，`@` 提及是行内芯片（模型带厂商色点），草稿仍以文本保存。
- **评测执行器**：`cargo xtask mcp-tool-use`（Rust），支持 `--dry-run` 与 `--context`；真实运行需 `ANTHROPIC_API_KEY`，全量约 25–45 美元。

仍未对齐：

- **workflow 与 setup 脚本**：没有 Claude workflow 与项目 setup 脚本，`s1_workflow_stop` 与 handoff 的 `setupScript` 照 T3 的「不在运行」「no-script」作答。
- **文档文本抽取**：T3 为 docx、xlsx、pptx、odt、epub、ipynb 等生成 `.txt` 侧车并在提示里注明；s1code 只给出保存路径，由代理自行读取。
- **评测的 Codex 模型**：T3 的 Codex 评测走代码模式沙箱（模型写 JavaScript 由 T3 执行），Rust 执行器暂不支持 `gpt-*` 模型。
- **标题生成设置**：T3 可在设置里指定生成标题的模型与标题说明；s1code 固定用线程所属代理的轻量模型（Claude `claude-haiku-5-5`、Codex `gpt-6-luna`），不带标题说明。
- **M3**：关联环境、移交与 PR 工具未实现，相关用例待功能上线后才能跑通。

---

## 14. 实施顺序

1. **协议与存储**：§5 的全部状态、四档权限与 plan 模式、唤醒批次。
2. **`/mcp`**：HTTP 监听、凭证签发与校验、可见条件、预算测试；附件上传地址。
3. **编排器**：`orchestrator_capabilities`、`delegate_task`（`async` 与 `wait`、超时升级、worktree、档位继承）、唤醒批次与 16 KB 内联、交付标记、`task_status`、`task_cancel`、停止级联与说明、`s1_pending_request`。
4. **线程与 worktree 工具**：list、read、send、wait、interrupt、launch（含 `scratch`、附件、`outputSchema`）、`create_threads`、`s1_submit_output`、organize、update、search、configure、queue、transfer、worktree 三件、项目查询、附件三件、`s1_workflow_stop`。
5. **驱动注入**：Claude 的 `appendSystemPrompt`、`mcp_set_servers`、`allowedTools`、权限映射与后台命令跟踪；Codex 的 `s1code` / `s1code-direct`、`additionalContext`、`collaborationMode`、权限映射。
6. **前端**：RichEditor 输入框与 `@` 菜单（先做 TSX 入口与中文输入法的 spike）、子任务与审批交互。
7. **评测**：移植 T3 的 83 个用例，在 Claude 与 Codex 上各跑一个模型，结果记入 `docs/spikes/`。
8. **M3**：peer link（OAuth 配对、密钥库、`S1-Mode-Limit`、到期续期）、转发、远程子任务、移交与 `thread_import`、`@机器`、4 个环境工具、云端穿透。
9. **随功能照搬**：§4.3 的产品工具与说明。
