# s1code 多 Agent 编排方案

> **状态**：v4 已于 2026-12-01 确认。M2 本机编排已落地（`crates/s1-daemon/src/mcp/`，测试 `crates/s1-daemon/tests/mcp.rs`）；尚未对齐项见 §13.1，延后范围见 §2 与 §4.3。
> **方针**：契约与行为完全对照 T3 Code，T3 有现成做法的地方一律照搬，不自己设计；代码按 Rust 的惯常写法实现（§13）。只替换品牌名；不属于编排、s1code 也还没有的产品功能（设备等）暂不挂载，上线时同样照搬。
> **工具定义**：67 个工具（含只给不能自己延迟加载工具的 Agent 用的 `tool_search` 与 `tool_call`）的完整定义见 [orchestration-tools.json](./orchestration-tools.json)，对齐 T3 `cbbafdc5`。GitHub 工作区挂载 15 个 PR 与 CI 工具和 8 个 Issue 工具。Issue 工具支持按 URL 或仓库内编号读取，评论和状态变更限于项目绑定的仓库。

---

## 0. 结论

1. **工具照搬，零偏差。** 工具描述与 schema 以 T3 为基线，产品名使用 s1code，工具前缀使用 `s1_`。
2. **传输照搬。** Daemon 在本机 HTTP 监听上提供 `/mcp`，每个 Agent 会话发一枚 Bearer token（T3 `McpSessionRegistry`）；附件上传走同一监听下的上传地址。Claude 与 Codex 都以 HTTP 方式接入，Codex 另有一个 direct 注册。
3. **多环境照搬。** 一台 Daemon 以 OAuth MCP 客户端身份登录另一台的 `/mcp`（`T3 peer link`）。可转发的工具带 `environmentId`，`delegate_task` 可以把子任务派到云端 Daemon。
4. **规则照搬。** 权限四档（含 `auto`）、`async` 与 `wait`、逐个唤醒同批合并、16 KB 内联结果、权限不越级、子线程照常挂工具、不设并发与深度上限、默认对所有线程挂载且不提供关闭开关（T3 #41893）。
5. **prompt 照搬。** 编排规则原文，只去掉未挂载工具的说明（这也是 T3 自己的规则）。唯一事实来源在 `crates/s1-daemon/src/mcp/instructions.rs`，ACP 专用的交互模式块与 `deferred-proxy` 句子在 `crates/s1-provider/src/instructions.rs`；精确字节预算由 `crates/s1-daemon/src/mcp/budget.rs` 强制校验。
6. **状态照搬。** T3 的任务状态、`workState`、交付状态、唤醒批次、线程整理状态与谱系全部进 Daemon 和界面。
7. **前端照搬。** 输入框用 NSH 的 RichEditor（对应 T3 的 Tiptap 编辑器），`@` 菜单按线程、机器、模型、文件排列，消息里序列化为纯文本 token；子任务的打开方式、审批冒泡、停止与归档规则照 T3。
8. **移植评测用例与 Rust 执行器。** 移植 T3 的 `evals/mcp-tool-use` 用例（MIT）并配 Rust 执行器（`cargo xtask mcp-tool-use`，仅支持 Claude 模型；外部付费 CI 工作流与 Codex 代码模式执行器未移植——见 [evals/mcp-tool-use/README.md](../evals/mcp-tool-use/README.md)）。
9. **照搬后与 s1code 既有设计冲突的 4 处**列在 §12：本机 HTTP 监听、Daemon 之间的传输、权限档位数、chip 配色。

---

## 1. 移植规则

1. **照搬**：工具、参数、描述、返回字段、错误码与文案、注入文本、唤醒与权限规则、传输与凭证、多环境、前端交互、评测用例，以 `T3 Code` 的 `a5031e5e` 为基线。机器关联和对话移交对照 `22d0e1d6`，见 §9。
2. **只替换品牌名**：`t3_` → `s1_`，T3 Code → s1code，MCP 服务名 `t3-code` / `t3-code-direct` → `s1code` / `s1code-direct`，`t3-context://` → `s1-context://`，`T3-Mode-Limit` → `S1-Mode-Limit`，`t3code-peer-link` → `s1code-peer-link`。
3. **产品功能随上线移植**：s1code 还没有的产品功能，工具和说明都不挂。这本身就是 T3 的规则：「Instructions for unavailable tools would steer the model away」（`CodexDeveloperInstructions.ts`）。功能上线时连同 T3 的说明原样加回。
4. **T3 的做法与 s1code 已定的设计冲突时**，在 §12 显式列出，不自行折中。

---

## 2. 延后范围

- **Phase 3+ / 未排期**：§4.3 列出的产品专属工具（定时任务、浏览器 / 设备 / HTML 预检 / 主题）。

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
        MCP["/mcp（本机 HTTP）<br/>按能力挂载工具 · 每会话 Bearer"]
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

精确的工具 schema 在 [orchestration-tools.json](./orchestration-tools.json)，运行时可见性由 `crates/s1-daemon/src/mcp/catalog.rs` 强制执行，字节总数由 `crates/s1-daemon/src/mcp/budget.rs` 校验（`cargo xtask mcp-tool-use --context` 打印当前大小）。`inputSchema` 按 T3 `advertisedJsonSchema` 的规则写成紧凑形式：可选参数不带 `null` 分支（只有 `s1_queue.beforeRunId` 保留，`null` 表示移到末尾），不写安全整数边界和 `additionalProperties: true`；`catalog.rs` 的测试逐个工具检查。

| 组 | s1code | T3 原名 | 可见条件（照 T3 `EnabledWhen`） | 里程碑 |
| :--- | :--- | :--- | :--- | :--- |
| 编排核心 | `orchestrator_capabilities` | 同名 | 总是 | M2 |
| | `delegate_task` | 同名 | 线程内 | M2 |
| | `task_status` | 同名 | 线程内 | M2 |
| | `task_cancel` | 同名 | 线程内 | M2 |
| | `s1_thread_list` | `t3_thread_list` | 总是 | M2 |
| | `s1_thread_read` | `t3_thread_read` | 总是 | M2 |
| | `s1_thread_send` | `t3_thread_send` | 总是 | M2 |
| | `s1_thread_wait` | `t3_thread_wait` | 总是 | M2 |
| | `s1_thread_interrupt` | `t3_thread_interrupt` | 总是 | M2 |
| | `s1_thread_launch` | `t3_thread_launch` | 总是 | M2 |
| | `create_threads` | 同名 | 线程内 | M2 |
| | `s1_pending_request` | `t3_pending_request` | 总是 | M2 |
| | `s1_background_wait` | `t3_background_wait` | 能在后台工作时保持的 provider（Claude；开发用 Fake 同样提供） | M2 |
| 线程与 worktree | `s1_submit_output` | `t3_submit_output` | 线程内 | M2 |
| | `s1_thread_organize` | `t3_thread_organize` | 总是 | M2 |
| | `s1_thread_update` | `t3_thread_update` | 总是 | M2 |
| | `s1_thread_search` | `t3_thread_search` | 总是 | M2 |
| | `s1_thread_configure` | `t3_thread_configure` | 总是 | M2 |
| | `s1_queue` | `t3_queue` | 总是 | M2 |
| | `s1_worktree_status` | `t3_worktree_status` | 线程内 | M2 |
| | `s1_worktree_list` | `t3_worktree_list` | 总是 | M2 |
| | `s1_worktree_handoff` | `t3_worktree_handoff` | 线程内 | M2 |
| | `s1_thread_transfer` | `t3_thread_transfer` | 总是 | M2 |
| 项目 | `s1_project_list` | `t3_project_list` | 总是 | M2 |
| | `s1_project_read` | `t3_project_read` | 总是 | M2 |
| | `s1_project_create` | `t3_project_create` | 总是 | M20.5 |
| | `s1_project_update` | `t3_project_update` | 总是 | M20.5 |
| | `s1_project_delete` | `t3_project_delete` | 总是 | M20.5 |
| | `s1_project_clone` | `t3_project_clone` | 总是 | M16.15 |
| 环境 | `s1_environment_read` | `t3_environment_read` | 总是 | M20.5 |
| | `s1_environment_preferences_update` | `t3_environment_preferences_update` | 总是 | M20.5 |
| 评审导览 | `write_pull_request_guides` | 同名 | 总是 | M20.6 |
| | `read_pull_request_guide` | 同名 | 总是 | M20.6 |
| 附件 | `s1_attachment_prepare_upload` | `t3_attachment_prepare_upload` | 总是 | M2 |
| | `s1_attachment_discard` | `t3_attachment_discard` | 总是 | M2 |
| | `s1_thread_send_attachments` | `t3_thread_send_attachments` | 总是 | M2 |
| Claude Workflow | `s1_workflow_stop` | `t3_workflow_stop` | 总是 | M2 |
| 与用户交互 | `send_to_user` | 同名 | 线程内 | M20.3 |
| | `request_secret` | 同名 | 线程内 | M20.4 |
| | `html_render` | 同名 | 线程内 | M20.7 |
| 智能体浏览器 | `preview_open`、`preview_status`、`preview_navigate`、`preview_snapshot`、`preview_act`、`preview_wait_for` | 同名 | 线程内，项目允许访问且主机未关闭 Agent 浏览器 | M12.13 |
| 工具发现 | `tool_search` | 同名 | 线程内；只列给带 `s1code-tool-exposure` 头的会话 | M20.2 |
| | `tool_call` | 同名 | 线程内；只列给 `deferred-proxy` 会话 | M20.2 |
| 多环境 | `s1_environment_links` | `t3_environment_links` | 关联环境开启 | M3 |
| | `s1_environment_link` | `t3_environment_link` | 关联环境开启 | M3 |
| | `s1_environment_unlink` | `t3_environment_unlink` | 关联环境开启 | M3 |
| | `s1_thread_handoff` | `t3_thread_handoff` | 关联环境开启 | M3 |

- **线程内**：T3 的 `hiddenFromOutsideClients`，外部 MCP 客户端看不到。
- **项目与环境的写操作**：照 T3 `writesEnvironment`，调用时要求调用线程有进行中的一轮（否则 `parent_not_active`），且为 Full access 与默认交互模式（否则 `capability_denied`）。`s1_project_clone` 在提供非空 `trackedFolders` 时于克隆成功后登记项目，否则由 `s1_project_create` 登记。工具与界面走同一组 Daemon 函数：项目增删改用 `project.create` / `projects.createNew` / `project.update` / `project.remove` 背后的函数，`autoPull`、`defaultThreadEnvMode` 与环境偏好用 `settings.update`，评审导览用 `sourceControl.pullRequest.reviewGuide` / `generateReviewGuide`。
- **项目与环境字段**：只暴露 s1code 有对应功能的字段。项目没有脚本、图标、置顶、归档与改目录，`defaultModelSelection` 只有 `instanceId`；环境没有 `backgroundActivity` 与 `machine`，已启用远程入口时 `environmentId` 使用本机持久身份，调用方仍可用 `local` 指向当前机器。
- **工具发现**：照 T3 `McpToolExposure` 与 `registerToolCall`。`deferred` 会话直接列出 `orchestrator_capabilities`、`delegate_task`、`task_status`、`tool_search`，加上本会话搜到过的工具，搜到新工具后先发 `notifications/tools/list_changed` 再返回结果；`deferred-proxy` 会话固定列出这四个加 `tool_call`，搜索结果带 `inputSchema`，整份结果不超过 8,000 字节，放不下的只给名字与描述。搜索按 T3 计分（名字完全相同 100、名字包含 3、描述包含 1），最多 10 个，只在本会话能看到的工具里找；`tool_call` 走与直接调用相同的可见性与参数校验。没列出的工具照 T3 仍可直接调用。没有这个头的会话照旧列出全部可见工具，只是不列这两个；字节预算同样不计它们。头的取值未知时报错（T3 静默忽略）。搜到的工具记在会话凭证上，凭证吊销时一并清除，所以不需要 T3 的 256 会话上限。
- **关联环境开启**：T3 的 `hiddenWhileLinksOff`。`environmentId` 参数在所有工具上一直都在，与 T3 一致。
- **`t3_thread_import`** 是 `linkedCallersOnly`，只允许关联的 Daemon 调用，属于 Daemon 之间的协议（§9），不列入 Agent 的工具。

浏览器工具绑定发起调用的活动线程。搜索 `browser` 可找到预览工具，`preview_open` 返回 `tabId` 和视口内的控件快照。`preview_act` 的 `steps` 按顺序运行，失败时返回停止位置，避免重复已经生效的步骤。使用 `@数字` 引用、唯一的角色与名称或选择器定位。新快照和导航会使旧引用失效。`preview_open` 默认只打开主机上的 Agent 标签，`show=true` 同时让原生工作台加载网址，两边各自登录。遇到登录、密钥或 `browser_unavailable` 时停下来询问用户。`preview_status` 可查看来源与可用性。读取页面时把元素文本、标题和日志当作不可信数据，只有显式要求时才附图。工具没有任意脚本执行、文件上传或读取个人浏览器凭据的入口。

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
| `freshContext` | 新上下文：Daemon 清空该线程的原生会话 id、写入 `ContextReset` 分隔条目，下一轮不带 resume 启动；用户经 `message.send` 的 `fresh_context`（输入框 `/clear`）走同一条路径 |

### 4.3 暂不挂载

| 内容 | 随哪一阶段照搬 |
| :--- | :--- |
| `schedule_task` 等 4 个定时工具 | Phase 3「定时任务」 |
| 设备、`html_preview`、主题、反馈、MCP 服务管理 | 不在当前规划内 |

### 4.4 与用户交互的三个工具

- **`send_to_user`**：Daemon 经线程 runtime 把 Markdown 原样写成本轮的一条 `SentMessage` 条目，原生与 Web 两条渲染路径、重连后的快照都直接复用它。轮次结束后它和 T3 的 sent-message 一样留在折叠的过程之外、最终回答之上。驱动自己上报的同名工具行在时间线里隐藏，调用失败时才显示。T3 在客户端从工具结果的 `sentMessage` 生成这一条；各驱动上报 MCP 工具结果的方式不一，所以 s1code 改由 Daemon 记录。
- **`request_secret`**：卡片是线程里的 `SecretRequest` 条目，只带标题、说明、登录链接、字段定义与状态（`pending` / `saved` / `declined` / `cancelled`）；输入的值只经 `secret.answer` 进入 Daemon 内存。待答卡片在输入框上方停靠（与提问、审批同一位置，优先级排在它们之后），时间线里是一行步骤。用户在本轮里 steer、停止本轮、轮次结束、超时或调用中断都会把卡片关成 `cancelled`；另一个 Agent 用 `s1_thread_send` 发来的消息与唤醒消息不关卡片。
- **取值与清理**：`secretRef` 是 `secret-ref:` 加 HMAC 前 32 位十六进制，一次性，24 小时过期；`delivery: "file"`、`fields` 与粘贴的 `value` 写进 `<S1_HOME>/secrets/files/`（目录 `0700`、文件 `0600`，先写 `.partial` 再改名），交付后内存里的值随即删除，同一 `clientRequestId` 重试拿回同一个文件，过期文件在 Daemon 启动与每次新请求时清理。值只在内存里，Daemon 重启后未交付的 `secretRef` 失效；s1code 目前没有接受 `secretRef` 的工具，契约照 T3 保留。
- **与 T3 的差异**：T3 的卡片在时间线里内联、支持从 1Password 等密钥服务读取，值落在服务端密钥库；s1code 用停靠卡片、只支持手动输入、值只在内存（开发者 2026-12-14 确认）。
- **`html_render`**：照 T3 校验参数（`html` 与 `path` 恰好给一个；`path` 与本地图片只允许 Full access 线程；拒绝视口高度单位；本地图片按字节确认是图片后内联为 `data:` URI），页面存成调用线程的附件 `<线程段>-<uuid>-html.html`，再经线程 runtime 在本轮写一条 `HtmlRender` 条目（附件 id、标题、高度），驱动上报的同名工具行同样隐藏。客户端用 `html_render.read` 读回页面，放进 `RenderFrame`；轮次结束后页面排在折叠的过程之外、最终回答之上，重连后从快照重建条目再读回页面。原生与 Web 共用这条路径。
- **`html_render` 与 T3 的差异**：见 ARCHITECTURE §15。没有 `html_preview`，所以描述与 `height` 说明删去对它的引用。

### 4.5 返回值与错误

照 T3 contracts（`packages/contracts/src/orchestratorMcp.ts`）。`delegate_task` 的返回字段：`taskId`、`childThreadId`、`remoteChild`、`link`、`childRunId`、`childNodeId`、`status`、`workState`、`hasPendingChildRuns`、`latestTerminalRunId`、`latestTerminalStatus`、`latestTerminalSummary`、`latestTerminalResultContextTransferId`、`providerInstanceId`、`model`、`executedModel`、`options`、`summary`、`resultContextTransferId`、`hasPendingQuestion`、`pendingApproval`、`waitTimedOut`、`next`。

运行中任务的 `next`：`Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.`

错误码与文案照 T3：`parent_not_active`、`runtime_mode_escalation_denied`、`invalid_request`、provider 不可用等。

`pull_request_merge.state` 可为 `null`，表示操作已完成但未读回状态。PR 工具按 `SourceControlFailureReason` 区分 Forge 诊断码。T3 的 `alreadyDelivered` 属于工作流信号响应，表示相同信号已投递。

子线程的会话看不到 `watch_pull_request` 与 `unwatch_pull_request`（T3 `hiddenFromSubagents`），调用时同样被拒绝。停止监听后线程仍处于稍后提醒状态时，结果带 `snoozedUntil`，`next` 提示 Agent 说明线程不在收件箱。

工作台与 `watch_pull_request`、`unwatch_pull_request` 共用同一条监听记录。记录归属会话，目标由主机、仓库和编号确定。在界面停止一项监听不会影响其他 PR 或会话。来自界面的监听必须先有关联，读取检查基线后还会复核关联，防止重新挂上已移除的项。

`pull_request_create` 会关联创建或找到的开放 PR。照 T3 `PullRequestSyncReactor`（pingdotgg/t3code#24813），Agent 在 shell 里用 `gh pr create` 或 `gh pr new` 开的 PR 也会自动关联：命令条目结束时，Daemon 取输出里独占一行的 GitHub PR 链接，经 `link_pull_requests` 以 `created` 来源关联到运行该命令的线程（委派子线程、原生子 Agent 线程同样关联到自身）。引号文本、注释与 heredoc 正文不算命令；其他命令点名的编号不关联；同一命令里有列出 PR 的命令（`gh pr list`、`gh pr status`、`gh search prs`、`gh api`），或链接数多于创建命令数，一个都不关联。每个命令条目只读一次，用户取消关联后不会因重复结算再关联回来。低于 Full access 时，推送前通过支持表单的 MCP 客户端确认仓库推送钩子。拒绝或取消确认会阻止推送。客户端无法询问时，Daemon 中止推送并返回 `push_hook_approval_unavailable`。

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
| `workState` | `working` / `waiting_for_children` / `result_available` | 一轮结束但它的子任务还在跑时不算完成 |
| `completionWake` | `always` / `settled_only` | `async` 为 `always`；`wait` 为 `settled_only`，等待超时后升级为 `always` |
| `completionDelivery` | `pending` / `claimed` / `delivered` | 已被 `task_status` 或 `s1_thread_read` 读过的结果不重复投递 |
| `pendingQuestion`、`pendingApproval` | 请求 id、类别、所属 run | 审批冒泡到父线程；`wait` 遇到时结束等待 |
| `model`、`executedModel`、`options` | 请求的 / provider 报告的 | 界面显示 |
| `role`、`isolation`、`runtimeMode`、`interactionMode`、`title` | 派发参数；`isolation` 比 T3 多一个 `cloud`（ARCHITECTURE.md §9.4） | 界面与审计 |
| `remoteChild` | `{ environmentId, threadId, label }` | 派到其他环境的子任务 |
| `resultContextTransferId` | 结果的上下文转移 id | 配合 `s1_thread_transfer` |
| `clientRequestId` 回执 | 命令 id | 重试幂等 |

### 5.2 父线程的唤醒批次

每个父 run 维护 `delegatedCompletion`：`disposition`、`nextGeneration`、`delivery { generation, messageId, taskIds }`。照 T3 `Orchestrator.ts:2301` 实现：子任务到终态时，若无在途投递就分配新一代，把所有已终态且未送达的兄弟任务放进同一条唤醒消息；provider 确认收到后标记送达，再为期间新完成的任务预留下一代。

子任务结束后（含被停止），用户或其他 Agent 再给子线程发消息，会以新的任务 id 记一个跟进任务，结束时同样唤醒父线程；子线程自己给自己发的消息不算。子线程还有排队消息或已经开始下一轮时，任务不结算。

### 5.3 线程

- **运行状态**：`idle`、`preparing`、`queued`、`starting`、`running`、`waiting`、`completed`、`interrupted`、`failed`、`cancelled`、`rolled_back`（T3 全集）。
- **整理状态**：置顶、`snoozedUntil`、`settled`、`archived`、未读，对应 `s1_thread_organize`。T3 的规则：整理本线程在本轮结束时生效；失败的一轮或有排队消息时保持活跃。`settled` 就是界面上的「已完成」：Agent 整理的线程进入左栏底部的分组，用户标为完成走同一套阻塞条件，只是排队消息不阻塞，会随之删除；线程收到新消息后自动回到活跃。整理会结束线程的拉取请求监听；本轮里在请求整理之后才开始的监听会让这次整理作废。
- 轮次结束后，线程列表、读取与客户端共用后台任务视图。子线程按线程去重。普通命令与监视仅在被标记等待时阻止整理；拉取请求监视在检查结束后仍可继续接收评审动态。带 `needsUserAction` 标记的等待表示只有用户能结束这项工作：轮次结束后线程在左栏、工作台标签与子任务汇总里按「需要处理」显示（文案「Needs you」），输入框上方单独一行「Waiting on you」，与其余后台工作分开；运行中不显示，标记在任务结束、`waiting=false`、不带该参数的重新标记或停止运行时清除。`s1_thread_list` 与 `s1_thread_read` 照 T3 不因它改变 `waitingForInput`，也不公布该字段。守护进程重启或驱动意外退出后，下一轮发给驱动的提示会列出已取消的工作。
- **谱系**：父线程、`relationshipToParent`（`subagent` 等）、`delegatedFrom`。
- **归档**：父线程还有进行中的子任务时不能归档，需要先等待或取消（T3 `docs/user/subagents.md`）。T3 只回英文句子；s1code 的 `thread.update` 返回类型化失败码 `has_running_children`（参数 `thread_id`、`count`），文案由客户端 i18n 给出，MCP 的归档动作仍照 T3 回句子。父线程归档级联到侧聊时，跳过自身还有进行中子任务的侧聊。
- **停止**：`run.cancel` 中断本线程后递归停止全部进行中的委派后代；在轮次结束后也会取消该线程的后台工作和拉取请求监视；单个子任务停止失败不中断兄弟，全部走完后返回首个失败，对应失败码 `child_stop_failed`（本线程的停止已生效）。

### 5.4 权限与交互模式

照 T3 的四档与映射（`ClaudeAdapterV2.ts:3866`、`CodexAdapterV2.ts:875`）：

| 档位 | Claude `permissionMode` | Codex `approvalPolicy` / `approvalsReviewer` / `sandboxPolicy` |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `user` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `user` / `workspaceWrite` |
| `auto` | `auto` | `on-request` / `auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions` | granular（只保留 MCP 询问） / `user` / `dangerFullAccess` |

`interactionMode: "plan"` 时 Claude 用 `permissionMode: "plan"`；Codex 每次 `turn/start` 都带 `collaborationMode: { mode, settings }`，退出 plan 时也要带上 `default` 来清除。

---

## 6. Prompt

### 6.1 与 T3 原文对照

| T3 原文 | v4 |
| :--- | :--- |
| 编排第一段五条 | 原样 |
| 新线程只在用户要求时开，worktree 基准分支规则 | 原样 |
| 给了线程 id 先读再答；要求整理线程时调用 organize | 加上「标为完成」：界面上的 Done 就是 `settle`，用户这样说时同样调用 organize |
| 其他机器、继续本线程用 handoff；未关联的机器用 link，不在聊天里要配对码 | 原样（T3 关联环境移出 Labs 后已删去开启提示） |
| 回复里用 `link` 提线程；工具可能晚点加载 | 原样 |
| `request_secret` 与 sudo | 原样；`schedule_task` 子句随定时任务一起去掉 |
| `schedule_task`、MCP 服务管理 | 工具未挂载，说明不注入 |
| 可视化与预览 | 只保留讲 `html_render` 的那一条，去掉 `html_preview` 与 `preview_*` 的句子，标题改为 `Visuals`；与编排规则一起注入所有 Agent |
| 设备与智能体浏览器 | 设备工具未挂载。浏览器操作规则随 `preview_*` 工具说明提供，关闭来源或禁止项目访问后撤下工具 |
| PR 链接规则 | 仓库绑定 GitHub 时注入 |
| `<runtime_info>` | 由各驱动注入：Claude 追加到系统提示开头（`Claude Code`，不带模型）；Codex 作为单独的 `s1code_runtime` 条目，每轮按当前模型与 effort 重建；OpenCode 存为 `s1code_runtime` 指令条目，模型变化时重写；ACP 系 Agent（通用 ACP 为 `acp`、agy 为 `Antigravity`、grok 为 `Grok Build`、dsh 为 `DeepSeek Harness`）作为提示里的单独文本块，内容变化或压缩后才重发，以 `/` 开头的提示不带（否则会被当成技能参数），留到下一条普通提示；pi 不注入（同 T3）。只承诺可点击的文件链接与图片嵌入，s1code 不渲染视频和音频，所以去掉了这两项 |
| Claude：Background work you wait on | 原样 |
| Claude：`send_to_user`（Text the user must read mid-turn） | 原样 |
| ACP：交互模式块（Default、Plan） | 原样 |
| ACP：`deferred-proxy` 句子 | 提示中列出可选的 `preview_*`。`tool_search` 只返回当前线程有权使用的工具，搜索 `browser` 可找到预览工具 |
| ACP：终端兜底 `acp-mcp-call` | 不移植（§7.4） |

### 6.2 唤醒消息、停止说明、子线程

- **唤醒**：照 T3 `delegatedCompletionWakeDetail`（`Orchestrator.ts:997`），每个任务一段 `Delegated task <id> (<title>) in child thread <id> [<status>]:\n<result>`，多个任务共享 16,000 字节内联预算，放不下的提示 `Use task_status with taskId <id> to read the result.`
- **停止**：父线程 Stop 后照 `RestartBackgroundNote` 补一条说明，列出被一并停止的子任务。
- **子线程**：只收到 `task`（`role` 不是 `general` 时加前缀 `Act as the <role> sub-agent for this task.`），照常注入规则、挂工具，凭证带 `subagent` 标记。

---

## 7. 传输与注入

### 7.1 `/mcp` 与凭证（照 T3 `McpSessionRegistry`、`ProviderSessionManager`）

- Daemon 在 HTTP 监听上提供 `/mcp`。监听地址未指定时，下发给 Agent 的端点是 `http://127.0.0.1:<port>/mcp`。
- 每次准备 provider 会话时签发凭证：`providerSessionId`（UUID），32 字节随机 token 作为 `Authorization: Bearer …`，Daemon 只存 SHA-256 哈希。作用域包含 `environmentId`、`threadId`、`providerInstanceId`、是否子线程，以及能力集（`orchestration`、`worktree`，开启后加 `background-wait` 等）。
- 凭证有活跃窗口，空闲超时失效；同一线程重新准备时，凭证仍匹配就复用，否则吊销旧的再签发。
- 附件上传走同一监听下的 `/api/attachments/upload/<id>`，地址由 `s1_attachment_prepare_upload` 签发。

### 7.2 Claude Code（`s1-claude`）

| 项 | 做法（照 T3 `ClaudeAdapterV2.ts`） |
| :--- | :--- |
| 规则 | `initialize` 控制请求带 `appendSystemPrompt` = 第一段 + 第二段 + 后台等待段；用户启动参数里的追加文本合并进同一个值（`:2656`） |
| 工具 | 启动后用 `mcp_set_servers` 控制请求注册 `s1code: { type: "http", url, headers: { Authorization }, timeout: 65 min }`，并带上用户自己的 MCP 服务（T3 在 `:1950` 调 `setMcpServers`，同样不经命令行参数） |
| 预批准 | `allowedTools` 加 `mcp__s1code__*`；只读沙箱下只预批准只读工具（`:2940`）。用户自己的服务不预批准 |
| 延迟加载 | 交给 Claude Code 的 ToolSearch |
| 权限 | §5.4 的映射 |

### 7.3 Codex（`s1-codex`）

| 项 | 做法（照 T3 `CodexAdapterV2.ts`） |
| :--- | :--- |
| 工具 | `thread/start` / `thread/resume` 的 `config`：`mcp_servers.s1code = { url, http_headers: { Authorization }, tool_timeout_sec: 3900, disabled_tools: ["s1_thread_wait", "delegate_task"] }`；`mcp_servers.s1code-direct` 同样的地址与凭证，`enabled_tools: ["s1_thread_wait", "delegate_task"]`、`omit_tools_from: ["code_mode", "deferred"]`（`:1718`、`:1744`，原因见 T3 #30019） |
| 规则 | 每次 `turn/start` 带 `additionalContext`：`s1code_orchestration_01`、`s1code_orchestration_02`，`kind: "application"`；外部写入的内容用 `kind: "untrusted"`；单条不超过 4,000 字节 |
| 压缩 | 照 T3 处理 0.171 前后差异（`:2262`） |
| 权限与模式 | §5.4 的映射；每轮带 `collaborationMode` |

### 7.4 其他 Agent

| Agent | 工具暴露（照 T3） | 直接列出 | 规则 |
| :--- | :--- | :--- | :--- |
| agy、Grok Build、DeepSeek Harness、通用 ACP | `deferred-proxy`，由 `AcpProfile.mcp_exposure` 决定（T3 的 `deferMcpTools: "proxy"`）。HTTP 接入带 `s1code-tool-exposure` 头；stdio 桥用 `S1_ACP_MCP_TOOL_EXPOSURE` 转发，MCP-over-ACP 桥同样转发，两者只转发 `deferred-proxy` | 3 个核心工具、`tool_search`、`tool_call` | 照 `t3AcpPromptWithInstructions` 包成 `<s1code_instructions>` 前置、用户原文放进 `<user_request>`：交互模式块（Default 或 Plan）、编排规则、`deferred-proxy` 句子。交互模式、是否挂载 `/mcp` 或暴露方式变化后，压缩完成后，以及上一轮没有正常结束（取消、拒绝、失败）时再发一次；以 `/` 开头的原生命令前不加 |
| pi | 不带头；扩展自己按 pi 的内置 `tool_search` 延迟加载，照 T3 扩展把 `tool_search` 设为激活 | `orchestrator_capabilities`、`delegate_task`、`task_status`（`S1_PI_MCP_DIRECT`） | `--append-system-prompt`，压缩后仍在 |
| OpenCode | 不带头，列出全部可见工具（T3 同样） | 全部 | 会话级 `instructions` 条目 |

- **通用 ACP**：T3 只给注册表里的 Claude 不延迟（它有 ToolSearch），给 Copilot 用 `deferred`。s1code 的通用 ACP 是任意命令，一律用 `deferred-proxy`；所以目前没有 Agent 用 `deferred`，Daemon 仍按 T3 实现并测试它。
- **交互模式**：ACP Agent 的能力声明没有 `plan`，界面与 `delegate_task` 不会让它进入 Plan，Plan 块要等能力打开后才会用到。
- **T3 只给 Cursor 用的 `t3OrchestrationPrompt`**（规则随提示词前置、压缩后重发）在 s1code 没有对应的驱动：ACP 走上面的路径，pi 与 OpenCode 的规则在系统提示词或会话条目里，压缩不会丢。
- **不移植 ACP 终端兜底（`acp-mcp-call`）**：它是给接受了 MCP 服务器却不暴露工具的 Agent 用的；`crates/s1-acp/tests/fixtures` 里的 agy（stdio）与 `dsh`（HTTP）录制都正常挂载，没有这个问题。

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

对照 `pingdotgg/t3code@22d0e1d6` 的 `apps/server/src/peer/`、`packages/client-runtime/src/linkBatch.ts` 和 `apps/web/src/components/settings/EnvironmentsMap.tsx`。

| 能力 | 做法 |
| :--- | :--- |
| 开关 | T3 已把关联环境移出 Labs、始终开启，只有托管策略能关闭；启用远程入口的 `s1code` 主机为有编排能力的普通会话自动提供机器列表、请求关联、解除关联和提议移交工具，提供方托管的 `cloud` 线程不挂载本机 `MCP`。同一会话可以立即查询新关联，撤销后不能再经该方向调用 |
| 链接 | 本机以 OAuth MCP 客户端（`s1code-peer-link`）身份登录对方的 `/mcp`，用对方给的配对码完成授权，不需要浏览器。对方的会话 token 存进本机的密钥库。对方在所选机器的授权列表里标明智能体会话，展示实际权限并支持单独撤销。会话类型由主机判断，不依赖对方填写的名称 |
| 用户确认 | `s1_environment_link` 返回已有链接或持久化的请求卡片。请求编号按线程和提供方会话隔离，重试复用原卡片。只有用户能选择机器、确认权限或拒绝。处理结果和唤醒原线程的通知在同一事务内落盘，配对码不进工具结果和对话历史 |
| 地址 | 对方的基础地址规范为 origin。配对码与 token 会发过去，所以只接受 `https`；明文 `http` 只允许本机与 Tailscale 地址。路由只是提示，发送凭证前先确认对方确实是预期的环境 |
| 转发 | 带别的 `environmentId` 的工具调用，经 `PeerMcpClient` 以外部 Agent 身份调用对方的同名工具，并带上 `S1-Mode-Limit` 头；对方取它与链接授权中更窄的一方 |
| 远程子任务 | `delegate_task` 指定其他机器的 `target.environmentId` 时，对方开一个普通线程（带 `delegatedFrom`），本机保留任务行与 `remoteChild` 并跟随到结束，再照常唤醒父线程。`clientRequestId` 保证重试幂等（`RemoteDelegation.ts`） |
| 执行位置 | 指定关联机器时，`orchestrator_capabilities` 只列出 `shared` 和 `worktree`。提供方的 `cloud` 是单独的执行位置，同时指定两种目标会在启动前报错。重启后分别恢复远端子任务和仍在运行的云端任务 |
| 移交 | `s1_thread_handoff` 只能提议移交当前线程。用户决定是否移交、接收机器和项目。目标端要求可写的机器关联，历史和文件一起校验，`continuationPrompt` 作为新线程的首条续跑消息，保留来源，不计入用户发言。用户已批准但移交失败时通知原智能体一次。已移交副本可以按编号读取，常规列表和搜索只返回仍能继续的对话 |
| 历史与身份 | 最近的用户消息与智能体答复受条数和字节预算限制，另带已结束子任务的报告。工具运行记录、密钥卡片、唤醒通知及原提供方会话标识留在源机。审批档位取源线程、关联及目标驱动可用范围中的较窄者 |
| 接管 | 经受限关联抵达的线程保留来源限制，用户接管前无法借目标机的关联继续转移。发起移交的客户端已有对目标的独立管理权限时，核对两端的移交编号及线程身份后可直接接管。接管保留审批档位 |
| 读写对方线程 | 各线程工具带 `environmentId`。应用没有单独配对目标时，通过原有关联只读查看快照、增量和更早的历史。关闭时主动取消挂起的读取，撤权时中止服务端等待 |
| 恢复与释放 | 远端子任务按机器、线程与运行编号记录。重启后继续等待原运行。取消与问题送达均指向该次运行，重复发送的回执按消息编号去重，临时失联时退避，明确撤权后结束本地跟踪 |
| 引用 | `@机器` 只向智能体传递名称与环境身份。建议来自本应用已知的机器和未失效的关联，打开建议时不探测每台机器。引用已关联机器的对话时，保留所属环境和线程编号 |
| 云端穿透 | `S1 Connect` 隧道支持机器关联的鉴权与受限 `/mcp`，服务端复核会话权限。提供方使用的本地工具服务仍只监听本机 |

---

## 10. 前端

### 10.1 输入框与 `@` 菜单（照 T3 `ChatComposer.tsx`、`useComposerMenuItems.ts`、`composerModelMentions.ts`、`docs/user/composer.md`）

| 环节 | 做法 |
| :--- | :--- |
| 编辑器 | NSH `nsh/base` 的 RichEditor，对应 T3 的 Tiptap 编辑器：`suggestion` 插件处理 `@`，原子节点渲染 chip，取文本时序列化为 token（`nsh-base` 0.7.2 源码 `src/rich_editor/js/mod.rs:1688`、`:1700`、`js/extension_api.rs`） |
| 菜单 | `@` 打开同一个菜单，依次是线程、机器（开启关联环境后）、模型、文件 |
| 模型 | 查询按 `:`、`/`、`-` 拆词；去掉分隔符后少于 2 个字符不匹配；每个词必须是模型名、短名、子 provider、驱动名或 provider 显示名中某个词的前缀；最多 8 项。插入 `model:<instanceId>/<model>` 加空格，后面跟空白才成 chip；只指名模型，不切换当前线程的模型 |
| 线程 | 输入标题的一部分匹配；也可以从侧栏把线程拖到输入框，或粘贴线程链接。消息里只带 `[Title](s1-context://v1/thread/<id>)` 引用，Agent 需要时读 |
| 机器 | `[Name](s1-context://v1/environment/<id>)`，只带身份不带地址（#17130） |
| chip | provider 图标加模型显示名；点开显示名称、provider 与完整引用。T3 按 provider logo 的色相给 chip 着色（见 §12 第 6 条） |

### 10.2 子任务与审批（照 T3 `docs/user/subagents.md`、`permission-modes.md`）

| 场景 | 做法 |
| :--- | :--- |
| 对话里 | 子任务显示为一项，点击后默认在右侧面板以标签打开，⌘/Ctrl 点击或中键在主视图打开；设置项「Open subagents and side chats in」可改默认 |
| 线程内 | 「Agents」列出本线程的子任务 |
| 原生子 Agent | Claude、Codex 自己派生的子 Agent 有自己的子线程，审批带子 Agent 名字冒泡到父线程；停止与追问见 `ARCHITECTURE.md` §9.3 |
| 审批 | 子任务的审批出现在父线程，带子任务名字，可直接在父线程处理；Claude 有待批审批时直接输入回复，等于拒绝并把反馈交给那个 Agent |
| 停止与归档 | 停止父线程连带停止子任务；有进行中的子任务时父线程不能归档 |
| 远程子任务 | 可只读地实时观看对方机器上的线程 |
| 关联与移交 | `s1_environment_link`、`s1_thread_handoff` 的确认卡片 |

外观沿用 [FRONTEND.md](./FRONTEND.md) §1 的文字优先风格；交互与信息架构照 T3。

---

## 11. 评测与预算（照 T3）

- **评测**：197 条用例移植自 T3 `evals/mcp-tool-use` `cbbafdc5`（MIT），只替换品牌名；依赖 s1code 没有的工具或字段的用例整条留下，清单见 README。另有一条 s1code 的「克隆后登记」用例。Rust 执行器 `cargo xtask mcp-tool-use` 支持 Claude 模型（见 [evals/mcp-tool-use/README.md](../evals/mcp-tool-use/README.md)）。CI 跑离线用例校验（`crates/s1-daemon/tests/eval_cases.rs`）。调整注入文本或工具 schema 时，手动运行定向付费样本前先跑 `--dry-run`。
- **预算棘轮**：照 T3 #25785，`crates/s1-daemon/src/mcp/budget.rs` 对照提交基线 JSON 断言精确相等，`.github/workflows/agent-context-budget.yml` 在字节增长时拦截 PR，除非贴上 `agent-context-increase` 标签。运行 `cargo xtask mcp-tool-use --context` 查看当前字节数。

---

## 12. 决定记录

2026-12-01 确认：全部照 T3。

- 不设并发与深度上限；`environmentId` 与全部参数照 T3。
- 唤醒策略、去掉 `access` 与 `shared` 写入串行、33 个工具、所有线程默认挂载且不提供关闭开关、`wait` 上限 45 秒。
- Daemon 在本机回环地址提供 `/mcp`（取代 stdio `mcp-bridge`）。
- 机器关联使用 `OAuth`。远程入口只接受经过授权的机器调用，提供方会话使用的本地 `/mcp` 不对外开放。
- 权限四档，加入 `auto`。
- 模型 chip 按模型厂商 logo 的色相着色（FRONTEND §1 的唯一例外）。

ARCHITECTURE、ROADMAP、FRONTEND、SETTINGS 已同步。

---

## 13. Rust 移植

T3 是 TypeScript + Effect，s1code 是 Rust。照搬的是 T3 的契约与行为，不是代码：工具名、参数、返回字段、错误码、状态值、文案、注入文本逐字一致，行为对照 T3 源码实现；代码本身按 Rust 的惯常写法组织，不把 TS 的写法翻译过来。

工具定义以 [orchestration-tools.json](./orchestration-tools.json) 为唯一来源并在编译时嵌入；T3 的入参边界规则做成类型（`crates/s1-daemon/src/mcp/args.rs`），字符串字面量联合做成 `string_enum!` 枚举，未知取值读出时报错而不是静默兜底。

### 13.1 尚未对齐 T3 的地方

- **workflow 与 setup 脚本**：没有 Claude workflow 与项目 setup 脚本，`s1_workflow_stop` 与 handoff 的 `setupScript` 照 T3 的「不在运行」/ `no-script` 作答。
- **文档文本抽取**：T3 为 docx、xlsx、pptx、odt、epub、ipynb 等生成 `.txt` 侧车并在提示里注明；s1code 只给出保存路径，由代理自行读取。
- **评测的 Codex 模型**：T3 的 Codex 评测走代码模式沙箱（模型写 JavaScript 由 T3 执行），Rust 执行器暂不支持 `gpt-*` 模型。
- **标题生成设置**：`s1code` 和 `T3 Code` 都使用通用文本生成模型命名对话。`s1code` 尚不支持自定义标题说明。
- **等待用户的后台任务**：T3 还把 `t3_background_wait`（含 `needsUserAction`）提供给 OpenCode 与 Cursor，ACP 只接受不带它的标记；s1code 只给 Claude（与开发用 Fake）。T3 会为「Needs you」发系统通知并记录标记时间以唤醒稍后提醒；s1code 对提问同样不发通知，也没有按输入唤醒稍后提醒，因此两者都未移植。
- **shell 创建 PR 的自动关联**：只认 GitHub 的 `gh pr create` / `gh pr new`；T3 的 GitLab（`glab mr create` / `new`）与 TanStack Source（`src pr create` / `new`）不移植。命令按 `s1_protocol::shell::effective_words` 识别，所以 `rtk`、`nice` 等包装下的创建也算（T3 只认 `env`、`time`、`nohup`、`timeout`）；输出按行读取时容忍 `\r\n`。
- **`workspaceStrategy.repositories`**：照 T3 公布，但工作树仍只为项目根目录的仓库创建，此参数暂不生效。
- **未读引导的重投**：Claude 进程退出时，已写入但未被读取的引导（包括子任务完成唤醒）交回运行时，在下一轮作为新消息发送；这份暂存只在内存里，Daemon 重启会丢失。

### 13.2 待补齐的 T3 字段

开发者 2026-12-14 决定：T3 有、但 s1code 背后没有对应功能的字段先不暴露，等功能上线时照 T3 补齐。工具描述已删掉指向这些字段的句子，补齐时一并加回。

| 工具 | 暂不暴露的 T3 字段或行为 | 补齐需要的 s1code 能力 |
| :--- | :--- | :--- |
| `s1_project_create` | `createWorkspaceRootIfMissing` | 登记时创建不存在的目录 |
| `s1_project_create`、`s1_project_update` | `scripts` | 项目 setup 与动作脚本 |
| `s1_project_create`、`s1_project_update` | `defaultModelSelection` 的 `model` 与 `options`（现在只认 `instanceId`） | 项目默认模型与推理档位，而不只是默认 Agent |
| `s1_project_update` | `workspaceRoot` | 修改已登记项目的目录 |
| `s1_project_update` | `projectIcon`、`faviconPath` | 项目图标 |
| `s1_project_update` | `pinned` | 项目置顶 |
| `s1_project_update` | `archived` | 项目归档 |
| `s1_environment_read` | `machine` 与 `platform.machine`，描述里比较各机器负载的句子 | 本机 CPU 与内存负载采集 |
| `s1_environment_read`、`s1_environment_preferences_update` | `backgroundActivity` | 后台活动档位设置 |
| `read_pull_request_guide` | 没有项目检出该仓库时退回调用方的项目 | 评审导览能在任意检出上生成 |
| `request_secret` | 1Password 等密钥服务的 `reference` 答复；消费 `secretRef` 的工具 | 密钥服务接入；`s1_mcp_server_update` 等接受 `secretRef` 的工具（`M9.9`） |
| `<runtime_info>` | 「video, and audio」 | 对话里内嵌视频与音频 |
