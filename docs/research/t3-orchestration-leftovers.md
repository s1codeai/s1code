# M2.2 / M2.5 / M2.7 / M10 对照 T3 实现路径调研

- T3 源码：`pingdotgg/t3code` @ `89ba0007`（下文 `T3:` 前缀均相对该仓库根）。
- s1code：`t3/review-next-roadmap` 分支 @ `6a33140`（下文无前缀路径均相对仓库根）。
- 2026-12-04 复核：初稿怀疑 M2.5 的 fresh 轮次仍会 resume 旧会话，经核对不成立，第 0、2.3、2.4、5 节已改正。
- 标注约定：**[读到]** 为直接读源码确认；**[推断]** 为根据代码结构推断、未跑测试验证。

---

## 0. 结论速览

| 条目 | T3 的真实做法 | s1code 现状 | 关键偏差/风险 |
| :--- | :--- | :--- | :--- |
| M2.2 | 子线程**提问**不在父线程输入框作答：服务端把提问作为一条消息唤醒**父 Agent**（协调者用 `t3_pending_request` 回答）；界面只显示「Subagent needs input · Open question」横幅。全后代聚合的只有**审批**卡片（内联可批） | 已有父 Agent 唤醒（`wake.rs`）；审批停靠只覆盖直接子线程；`ThreadSummary` 不带待回答提问 | 路线图「子线程提问停靠在父输入框并在父线程回答」**不是 T3 行为**，需开发者确认；若照做，必须补「提问已答 → 撤销父队列里的唤醒」 |
| M2.5 | `/clear` 只在客户端「上膛」，下一条消息带 `freshContext: true`；服务端把它变成独立 run、不 steer、不压缩、释放旧会话，时间线渲染「New session」分隔线 | Daemon 已完整支持 fresh 轮次（清空会话 id、写 `ContextReset { UserRequested }`、渲染分隔线），只是 `message.send` 没有该字段、输入框没有 `/clear` | 只补用户入口；照搬三条拒绝文案 |
| M2.7 | 停止：`thread.stop` 默认递归停止所有委派后代（持久化 outbox effect），兄弟继续停、最后返回第一个失败；归档：有运行中委派任务则拒绝，**无类型化码**，只是句子 | 停止已递归（`stop_children`），失败只记日志；归档无拦截 | s1code 必须偏离 T3：Daemon 发类型化码（`ErrorCode::HasRunningChildren` 等），文案进 i18n |
| M10 | `ScheduledTaskService`：SQLite 表 + 单一轮询器；`interval`/`fixed_time`/`once`/`webhook`；最短 60 s；启动时恢复卡住的 `running`；`fixed_time` 错过 >10 分钟**不补跑**而记失败 | 无；`orchestrator_capabilities.features.scheduledTasks = false` | 路线图「停机错过至多补跑一次」与 T3 的 `fixed_time` 宽限期规则不同，需选一；砍掉 webhook |

---

## 1. M2.2 子线程提问上浮与全后代聚合

### 1.1 T3 契约（逐字）

**线程壳上的待处理请求摘要** `T3: packages/contracts/src/orchestrationV2.ts:2483-2491` [读到]

```ts
export const OrchestrationV2PendingRuntimeRequestSummary = Schema.Struct({
  id: RuntimeRequestId,
  kind: OrchestrationV2RuntimeRequest.fields.kind,
  createdAt: Schema.DateTimeUtc,
  blocking: Schema.optional(Schema.Boolean),
  userOnly: Schema.optional(Schema.Boolean),
});
```

T3 源码注释：`blocking` 为假表示异步提问，run 会继续工作，旧服务端不带该字段；`userOnly` 用于密钥与链接卡片，只能由用户回答，协调 Agent 不能代答。

它挂在 `OrchestrationV2ThreadShell.pendingRuntimeRequest` 上，客户端派生 `T3: packages/client-runtime/src/state/models.ts:379-387`：
- `hasPendingApprovals = pending !== null && kind !== "user_input" && kind !== "auth_refresh"`
- `hasPendingUserInput = pending?.kind === "user_input"`

**协调者回答工具** `t3_pending_request`，`T3: apps/server/src/mcp/toolkits/thread/tools.ts:130-148` [读到]：
- 描述：`` "Pending user questions in a thread. Omit `threadId` for this thread. list: their ids; approvals are not listed. read: one by `requestId`. respond: answer one with `answers`; this cannot approve a permission request." ``
- 参数：`action: "list" | "read" | "respond"`、`environmentId`、`threadId?`、`requestId?`、`answers?`。
- `delegate_task` 等待的说明 `T3: packages/contracts/src/orchestratorMcp.ts:248`：`` "A question blocks the child and ends a wait. Answer via `t3_pending_request` on `childThreadId`, or the user does." ``

### 1.2 T3 服务端：`DelegatedTaskQuestionReactor`

文件 `T3: apps/server/src/orchestration-v2/DelegatedTaskQuestionReactor.ts`，在 `T3: apps/server/src/server.ts:777-780` 启动。[读到]

- **唤醒父 Agent** `:35-62`：向父线程派发 `message.dispatch`，`dispatchMode: queue_after_active`，`createdBy: "agent"`，`creationSource: "server"`。幂等键：`commandId = server:delegated-task-question:${parentThreadId}:${requestId}`，`messageId = message:delegated-task-question:${…}`。正文两种开头：
  - 异步提问（`responseCapability.type === "message"`）：`Delegated task ${task.id} asked a question and is still working.`
  - 阻塞提问：`Delegated task ${task.id} is blocked on a question and cannot continue until it is answered.`
  - 共同后缀：`Read it with t3_pending_request action read, threadId ${childThreadId}, and requestId ${request.id}. Answer it with action respond when the answer follows from the task or the user's instructions; otherwise ask the user, then answer it. If it is no longer pending, it was answered or dismissed.`
  - 通知：`summary: Delegated task "<label>" has a question`，`source: { kind: "delegated_task", taskIds, childThreadId }`。
- **撤销排队唤醒** `:64-93`：提问不再 pending（被答或被驳回）时，在父线程 runs 中找 `status === "queued"` 且 `userMessageId` 等于该唤醒 `messageId` 的 run，派发 `queued-run.cancel`。
- **三类事件** `:96-219`：
  1. `runtime-request.updated`（`kind === "user_input"`）：pending → 唤醒；非 pending → 撤销唤醒（`:177-187`）。若父线程正处于阻塞式 `delegate_task` 等待（`completionWake === "settled_only"` 且请求 `live` 且父 run 处于 `preparing/starting/running`），**不唤醒**，因为等待本身会把提问交付（`:206-217`）。父线程已归档/删除则不唤醒（`:199-205`）。
  2. `run.updated`（父 run 进入 `completed/failed/waiting`）：补发此前因阻塞等待而被压下的 `live` 提问（`:98-135`，即「catch-up」）。
  3. `subagent.updated`（任务进入终态）：任务已结束，其未答提问的排队唤醒全部撤销（`:137-176`）。
- **顺序保证** `:231-275`：所有反应按**父线程 id** 加 `KeyedLock`，保证同一提问「先唤醒、后撤销」的顺序，且一个忙碌父线程不会阻塞其他父线程。

覆盖测试 [读到]：
- `T3: apps/server/src/orchestration-v2/Orchestrator.control-reads.test.ts:1427` `"wakes the parent once when its delegated task asks a question"`（同一测试内断言：只唤醒一次、答复后撤销、审批不唤醒、阻塞等待中不唤醒、父 run 结束后补发、终态任务撤销、follow-up 任务的提问来源）。
- 同文件 `:2237` `"wakes an idle coordinator for its task's question while another's lock is busy"`。
- `T3: apps/server/src/orchestration-v2/runtimeLayer.test.ts:2316` 起：按 `server.ts` 的方式启动反应器，验证事件流驱动。

### 1.3 T3 客户端：全后代聚合，但只有审批内联

- **后代遍历** `T3: packages/client-runtime/src/state/threadShell.ts:591-660` `childThreadInputsAtomFamily`：从当前线程出发 BFS 所有 `relationshipToParent === "subagent"` 或 `sideChat === true` 的子孙（以及委派到远端环境的线程），只收集 `asksParent(thread)` 为真的节点。这就是「全后代」。[读到]
- **谁要用户处理** `:143-226`：
  - `subagentRequest`：原生子任务（provider-native subagent）跳过，子 run 不活跃跳过；`user_input → "user_input"`，其他 → `"approval"`。
  - `sideChatRequest`：侧聊直接问用户，所以提问也上浮。
  - `pendingSubagentRequestsByThread.flag`（`:197-200`）：`if (request === "user_input") return;` 注释 `The coordinator answers child questions; approvals and user-only cards need the user.`——子任务的普通提问**不**沿祖先链标记，审批与 `user_only_input` 才标记。
- **内联审批** `T3: packages/client-runtime/src/state/threadRequests.ts:621-665` `createChildThreadApprovalsAtom`：只对 `hasPendingApprovals` 的后代订阅详情；`T3: apps/web/src/components/chat/ChildThreadApprovals.tsx:21-114` 渲染卡片，标题 `Approval needed from <title>`，aria `Approval from {title}`，provider 已失效时 `Provider process is gone. Interrupt or restart the child thread to respond.`，失败 `Failed to submit approval decision.`。
- **提问只给入口** `T3: apps/web/src/components/chat/ThreadActivityBanners.tsx:52-96` `childInputNowItem`：父线程自身在等用户时不显示；标题来自 `childThreadInputsTitle`（`threadShell.ts:236-258`，ICU 文案如 `Subagent needs input` / `Subagent needs approval` / `Subagent needs you` / `{count} subagents need input` / `Side chat needs input` …），`waitingLabel` 为 `Subagent waiting` / `Side chat waiting`，每个子线程名是可点按钮，动作 `Open approval` / `Open question`。

**结论**：T3 的「子线程提问」路径是「协调者 Agent 回答，用户可点进子线程自己回答」，**没有**把子线程提问停靠在父输入框上作答。[读到，基于 web 中唯一的子线程卡片组件只渲染 approvals]

### 1.4 s1code 现状

- 父 Agent 唤醒已移植：`crates/s1-daemon/src/mcp/wake.rs:28-30` 接 `Notice::QuestionAsked`，`:112-117` `question_text` 逐字对齐 T3 阻塞版文案，`:119-135` `on_question` 以 `s1-wake:question:{request_id}` 作 `client_msg_id` 入父队列并 `wake`。
- `s1_pending_request`：`crates/s1-daemon/src/mcp/tools/queue.rs:362-466`（`list/read/respond`，错误文案 `The pending user-input request was not found.` 等）。
- 审批停靠：`app/src/store/client.ts:363-371` `approvalsFor` 只取 `parentThreadId === threadId` 的**直接子线程**；`app/src/features/composer/ApprovalDock.tsx:22` 在审批来自别的线程时显示子线程名；`app/src/features/workbench/WaitingBanner.tsx` 只看直接子线程且只看审批。
- 环境流：`crates/s1-protocol/src/event.rs:175-202` 只有 `PermissionPending/PermissionResolved`；`ThreadSummary`（`crates/s1-protocol/src/model.rs:154-190`）无待回答提问摘要；`ThreadStatus`（`model.rs:21-29`）无「等待输入」态。提问只存在于线程时间线条目 `ItemBody::Question`（`crates/s1-protocol/src/item.rs:105-110`）。

### 1.5 差距

1. 环境流看不到任何线程的待回答提问 → 父线程、左栏、标签状态点都无从得知子线程在等输入。
2. 聚合只到直接子线程。
3. 提问被答复/驳回、任务结束时，父队列里的 `s1-wake:question:*` 唤醒**不会被撤销**（T3 `cancelQueuedWakes`）。[读到 `wake.rs` 无对应逻辑]
4. 无「阻塞等待中不重复唤醒」与「父 run 结束后补发」（T3 `:206-217`、`:98-135`）。[推断：需看 s1code `delegate_task` 等待是否在提问时返回；`tasks.rs:699` 已有 `has_pending_question` 字段]

### 1.6 推荐实现路径

**先向开发者确认产品语义**（AGENTS.md「规则可覆盖」）：

- 方案 A（照搬 T3）：父线程只显示「子任务需要输入 · 打开提问」横幅，回答在子线程或由协调者 Agent 完成；全后代内联只做审批。
- 方案 B（路线图原文）：在父输入框上方停靠子线程提问（带子线程名），可直接作答。T3 没有该 UI，但 T3 的 `ComposerPendingUserInputPanel` 可作样式参照；作答走已有的 `question.answer`（`answerQuestionFor(envId, threadId, …)`，`app/src/store/client.ts:388`）。
- 建议：采用 A 的数据模型 + B 的展示，但**仅对 `user_only` 或侧聊提问**默认停靠，子任务普通提问显示横幅（与 T3 的「协调者先答」一致）。无论哪种，下列分层改动都需要。

| 层 | 改动 | 照搬/偏离 |
| :--- | :--- | :--- |
| `s1-protocol` | `ThreadSummary` 加 `pending_request: Option<PendingRequestSummary>`，`PendingRequestSummary { request_id, kind: PendingRequestKind, created_at }`，`kind` 为 `Approval \| Question`（typed enum） | 照搬 T3「挂在线程壳上」的形状，省掉 `blocking`（s1code 没有异步提问）与 `userOnly`（尚无 secret/link 卡片）；放在 summary 上而不是新增事件，断线重连时 `EnvSnapshot` 自动补齐 |
| `s1-daemon` | 在 `runtime.rs:1082` 附近（`question_asked`）与答复/取消路径维护该字段并 `publish_env(ThreadUpserted)`；`wake.rs` 增加 `QuestionResolved` notice：按 `s1-wake:question:{request_id}` 从父队列删除尚未开始的唤醒（`store/queue.rs` 已有 `remove_queued`）；任务终态时同理清理 | 照搬 `cancelQueuedWakes` 语义 |
| `s1-client-core` | 派生「后代中需要用户的线程」：BFS 子孙（`parent_thread_id` 链），按 T3 规则过滤：原生子任务跳过、子线程未运行跳过、子任务普通提问不向祖先链传播（方案 A）| 照搬 `pendingSubagentRequestsByThread` 的规则，写成 Rust 纯函数，单测覆盖 |
| `app/ext/s1-native` | 暴露派生结果（线程 id、标题、kind） | — |
| `app/` | `approvalsFor` 改为全后代；`WaitingBanner` 改为全后代且区分审批/提问，文案照 T3 ICU 键（`waiting.subagentInput` / `waiting.subagentApproval` …，`en` 与 `zh-CN`）；方案 B 时新增 `QuestionDock` | — |

**测试**（路线图「Daemon 测试与 App 测试均在父线程回答子线程提问」）：
- Daemon：Fake 子线程 `/ask` → 父 `EnvSnapshot`/`ThreadUpserted` 带 `pending_request`；答复后字段清空、父队列唤醒被删；孙线程提问在祖父处可见。
- App：`App.test.tsx` 中父线程看到孙线程审批与提问横幅，点击作答。

### 1.7 不要照搬

- `KeyedLock` 按父线程串行：s1code 的 `wake.rs` 单接收循环天然串行，不需要。
- 远端委派（`delegatedFrom`、`delegated_task.remote.*`）、`auth_refresh`、`responseCapability: "message"`（异步提问）：s1code 无这些概念。

---

## 2. M2.5 用户主动开启新上下文（T3 `/clear`）

### 2.1 T3 端到端流程

1. **解析** `T3: packages/shared/src/composerTrigger.ts:176-179`：`/^\/clear\s*$/i`，整条消息只有 `/clear` 才算。[读到]
2. **菜单** `T3: apps/web/src/components/chat/useComposerMenuItems.ts:283-293`：内建 `slash:clear`，描述 `Start a fresh session; earlier messages stay visible`；`:322-327` 当 T3 的 `/clear` 可用时**隐藏 provider 自带的 `/clear`**（注释：provider 的 `/clear` 会清掉 T3 仍认为存活的会话）。
3. **可用条件** `T3: apps/web/src/components/ChatView.tsx:2712-2715`：`activeMessageCount > 0 && capabilities.freshContext === true`；`:2754-2758` 另需无待审批、无待答提问、不在编辑排队消息。**没有**排除子任务线程。[读到；是否有意允许子线程 `/clear` 为推断]
4. **上膛而非发送** `T3: apps/web/src/components/chat/useComposerSend.ts:964-972`：命中 `/clear` 且输入框只有文本时，`armFreshSession(threadKey)` 并清空草稿，**不发请求**。上膛状态 `T3: apps/web/src/components/chat/freshSessionArms.ts:6-30`，以时间戳为值，按线程 key 存在客户端内存（不持久化）。
5. **横幅** `T3: apps/web/src/components/chat/ComposerFreshSession.tsx:9-22`：标题 `Your next message starts a fresh session`，描述 `The agent won't see earlier messages in this thread.`，撤销按钮 `Keep the current session`。
6. **下一次发送** `useComposerSend.ts:973-974` 只读一次 arm（`Read once: an arm made while this send is in flight belongs to the next message.`）；`:1650` 带上 `freshContext: true`；`:1700` 成功后 `disarmFreshSession(threadKey, arm)`，只清这一枚 arm。`T3: apps/web/src/components/ChatView.logic.ts:1467-1484`：fresh 消息不先压缩、`steer/restart` 降级为 `queue`。
7. **契约**：
   - 能力位 `T3: packages/contracts/src/environment.ts:215-216` `freshContext`（`` Server honors `freshContext` on sends; older servers ignore it and keep the old context. ``）。
   - `message.dispatch.freshContext` `T3: packages/contracts/src/orchestrationV2.ts:3732-3733`（`Start a new provider session without the thread's earlier context. Never steers.`）。
   - `OrchestrationV2Run.freshContext` `:913-914`（`Starts a new provider conversation; earlier runs stay visible but never reach the provider.`）；`user_message` 条目同名字段 `:2011`。
   - MCP `t3_thread_send.freshContext` `T3: packages/contracts/src/orchestratorMcp.ts:560-565`（`Start a new provider session without the thread's earlier context, like /clear. Never steers.`）。
8. **服务端** `T3: apps/server/src/orchestration-v2/Orchestrator.ts`：
   - `:7931`、`:7956-7961`：fresh 或带 `outputSchema` 的消息遇到 `steer_active/restart_active` 改为 `queue_after_active`。
   - `:8402`：fresh 的排队 run 不绑定已有 provider 线程（`targetProviderThread = undefined`）。
   - `:8781-8794`：有待应用的 fork/merge 上下文转移时拒绝，文案：`Send a message without /clear to apply the merged context first.` / `A fresh session can't start while a fork or merge is still being applied.`
   - `:8796`：`contextBoundary = freshContext ? ordinal : contextBoundaryOrdinal(projection)`。
   - `:8830-8854`：旧会话仍有后台 Agent/命令时拒绝（定时任务例外），文案：`The current session is still running background agents or commands, and a fresh session would end them. Wait for them to finish, or press Stop, then send the message again.`
   - `:1644-1658` `sessionsReleasedByFreshContext`：释放不支持多 provider 线程的旧会话，分离原因 `Started a fresh session.`
   - `:1604-1629` `dispatchProviderThread`：唤醒与 fresh 作用于活动会话；委派完成回到其派发 run 的会话，除非该会话早于边界（则回当前会话）。
   - `T3: apps/server/src/orchestration-v2/contextBoundary.ts:26-56`：边界 = 最近一个已开始（非排队、非「开始前取消」）且非定时任务产生的 fresh run 的序号；边界前的条目永不再进 provider（也用于 handoff 历史与 MCP App 笔记）。
9. **时间线** `T3: apps/web/src/components/chat/TimelineUserMessageRow.tsx:279`：`user_message.freshContext` 时在该消息上方渲染 `FreshSessionRow`（`T3: apps/web/src/components/chat/V2LifecycleRow.tsx:666-669`，分隔线文案 `New session`，橡皮擦图标）。排队区 `T3: apps/web/src/components/chat/QueuedRunsControl.tsx:131-135`：fresh 排队消息不能被提升为 steer。

覆盖测试 [读到]：
- `T3: apps/server/src/orchestration-v2/ThreadFork.execution.test.ts:940` `"a fresh send in a fork that has not run yet starts without the fork's context"`。
- `T3: apps/server/src/orchestration-v2/testkit/ProviderSwitch.integration.test.ts:5966` `"keeps the post-clear conversation when the pre-clear session's background task settles"`；`:5475`、`:5626`、`:5791`（定时 fresh run 不吞掉用户会话、委派唤醒回自己的会话）。
- `T3: apps/server/src/orchestration-v2/runtimeLayer.test.ts:11197` `"starts a fresh scheduled delivery on a new provider thread after a provider switch"`。
- `T3: apps/server/src/mcpApps/McpAppModelContext.test.ts:66` `"drops pre-/clear MCP app notes, but not for a restarted scheduled fresh run"`。
- `T3: apps/web/src/components/ChatView.logic.test.ts:1480` 起（fresh 不 steer、不压缩）。

### 2.2 s1code 现状

- 队列：`crates/s1-daemon/src/store/queue.rs:178-179` `own_turn = … || fresh_context || output_schema.is_some()`，`fresh_context` 持久化在 payload；`crates/s1-daemon/src/db.rs:45` `turns.fresh_context`。
- 运行：`crates/s1-daemon/src/runtime.rs:362-373` fresh 轮次调用 `reset_driver()`（`:1412-1415`，断开连接、清会话级放行）。
- MCP：`crates/s1-daemon/src/mcp/tools/messaging.rs:122,175,235` 已支持 `freshContext`（steer 降为 queue，`tests/mcp.rs:1062` 断言 `delivery == "queued"`）。
- 条目与渲染：`ItemBody::ContextReset { reason }`（`crates/s1-protocol/src/item.rs:164-166`），`ContextResetReason::{UserRequested, ResumeFailed}`（`:297-300`）；只有 `ResumeFailed` 由 Daemon 发出（`runtime.rs:727-738`）；`app/src/features/thread/rows.ts:92,182` 把 `contextReset` 渲染成分隔线（`rule`），`Steps.tsx:215` 有原因文案。Fake `/context reset` 会自己发 `UserRequested`（`crates/s1-provider/src/fake/display.rs:64-75`）。
- 用户入口：`MessageSendParams`（`crates/s1-protocol/src/ops.rs:144-148`）只有 `thread_id/client_msg_id/text`；输入框内建命令 `app/src/features/composer/ComposerBar.tsx:183-193` 无 `/clear`。

### 2.3 差距与疑似缺陷

1. **[已核对，不是缺陷] fresh 轮次不会恢复旧会话**：`start_turn`（`runtime.rs:362`）先调用 `deliver_message` → `Store::deliver_queued`（`store/queue.rs:303`），后者在 `fresh_context` 为真时把 `agent_session_id` 置空，并写入 `ContextReset { UserRequested }` 条目；之后的 `ensure_conn` 读到的 `resume` 为空。建议补一条 Daemon 测试明确断言「fresh 后驱动启动时不带 resume」，目前只有排队语义的断言。
2. 分隔线已有：MCP 或用户触发的 fresh 轮次都会由上述路径写入 `ContextReset { UserRequested }`。
3. 无用户 op 字段、无 `/clear` 命令、无上膛横幅。
4. 无 T3 的两条拒绝：待应用的 fork/merge 转移（s1code 有 `store/transfers.rs`，适用）；旧会话仍有后台任务（s1code 有 `mcp/tools/background.rs`，适用）。
5. `prompt.rs`/`transfer.rs` 的 handoff 历史是否尊重边界未核查 [推断需核]。

### 2.4 推荐实现路径

| 层 | 改动 |
| :--- | :--- |
| `s1-protocol` | `MessageSendParams` 加 `#[serde(default, skip_serializing_if = "std::ops::Not::not")] fresh_context: bool`；Hello/`DaemonInfo` 能力位可省（s1code 客户端与 Daemon 同版本发布）[偏离：T3 的能力位是为了兼容旧服务端] |
| `s1-daemon` | `message.send` 透传到 `NewMessage.fresh_context`（入队即独占一轮，与 MCP 一致）；fresh 轮次的会话清空与分隔条目已由 `deliver_queued` 完成，只需加拒绝条件照 T3（待应用转移、后台任务），失败码见下；`ErrorCode` 新增 `ContextTransferPending`、`BackgroundWorkRunning`（Daemon 只发码，文案进 i18n，照译 T3 两句） |
| `s1-client-core` | 发送路径带 `fresh_context`；「上膛」属于界面状态，**不进 Rust core**（照 T3：客户端内存，按线程 key，带 arm 令牌防止在途发送误消费） |
| `app/ext/s1-native` | `send_message` 增加参数 |
| `app/` | `ComposerBar` 内建 `{ name: "clear", atStartOnly: true }`，仅在线程已有消息、无待审批/提问时出现；整条为 `/clear` 时上膛不发送；横幅三句照译 T3（`composer.fresh.title` 等，`en`/`zh-CN`）；分隔线复用现有 `contextReset` 渲染，`UserRequested` 文案用 `New session` / `新会话`；隐藏 Agent 目录里同名 `/clear`（照 T3 `:322-327`） |

- **子线程锁定**（路线图验收「子线程保持锁定」）：T3 没有针对 `/clear` 的子线程锁 [读到 `ChatView.tsx:2712` 无此判断]。s1code 已在 `engine.rs:866-869` 拒绝子线程切换 Agent。建议解读为「父线程 `/clear` 不影响子线程，子线程的 Agent 仍锁定」；子线程本身能否 `/clear` 请开发者确认（T3 允许）。
- **Agent 覆盖**：fresh 由 Daemon 断连 + 不 resume 实现，对 Claude Code、Codex、agy、通用 ACP 一致；需各跑一次「fresh 后不再 resume 旧 id」的驱动测试（Fake 先行，Fake 需在新会话时上报新的 `SessionStarted` id，满足路线图「Fake 上报新会话」）。
- **验证**：Daemon 测试 `message.send { fresh_context: true }` → 时间线出现 `ContextReset{UserRequested}`、Fake 收到无 resume 的启动；App 测试 `/clear` → 横幅 → 发送 → 分隔线。

### 2.5 不要照搬

- `contextBoundary` 的序号推导、`isScheduledFreshRun`、provider 线程/会话多对多（`supportsMultipleProviderThreadsPerSession`）、fork 未运行时的边界特例：s1code 一线程一原生会话，`fresh` 只需「清 session id + 写条目」。
- 定时任务 fresh run 作为「旁路会话」不推进边界（T3 `contextBoundary.ts:6-23`）：M10 若做 `fresh_session` 模式再议，MVP 不做。

---

## 3. M2.7 停止级联与归档拦截失败码

### 3.1 T3 停止级联

- 契约 `T3: packages/contracts/src/orchestrationV2.ts:3417-3427` [读到]：

```text
type: "thread.stop", commandId, threadId,
reason: Schema.optional(Schema.String),
stopDelegatedTasks: Schema.optional(Schema.Boolean),
```

T3 源码注释：`stopDelegatedTasks` 为假表示调用方自己停止委派任务（服务端树遍历在调用方的派发限额下就是这样做的）；否则 Stop 会连带停止该线程下的所有任务。

- 服务端 `T3: apps/server/src/orchestration-v2/Orchestrator.ts:15238-15246`：线程有 app-owned 子任务时，Stop 在中断之后**入队一个持久化 effect** `delegated-tasks.stop`（outbox，重启后仍会执行），由 `T3: apps/server/src/orchestration-v2/EffectWorker.ts:749-762` 执行 `stopDelegatedTasks`。
- 递归遍历 `T3: apps/server/src/orchestration-v2/ThreadManagementService.ts:1835-1924`：
  - 活动子任务或仍有运行中工具/子代理的子线程 → 派发 `thread.stop { stopDelegatedTasks: false, reason }`，然后对其子孙递归。
  - 同一子线程（follow-up 复用）只走一次。
  - 远端子任务结果文案：`Stopped with its parent.` / `Stopped with its parent: ${reason}`。
  - **单个失败不中断**：记录到 `failures`，兄弟继续停，最后 `return yield* failures[0]`。
- 委派任务取消 `Orchestrator.ts:18090-18150` `cancelDelegatedTask`：先停后代，再在父、子两把锁下提交取消标记与 Stop 回执（`Hold intake closed until descendants stop and this thread's Stop commits.`）。
- 测试 `T3: apps/server/src/orchestration-v2/ThreadStop.test.ts` [读到]：
  - `:518` `"Stop still stops the thread when a delegated child cannot be read"`
  - `:619` `"stopDelegatedTasks skips idle completed children while still stopping active follow-ups and grandchildren"`
  - `:732` `"a repeated Stop that changes nothing still stops the delegated tasks"`
  - `:1391` `"a delegated task that cannot be stopped fails the walk after its siblings stop"`
  - `:1962` `"Stop settles a delegated row whose finished child still records a running native subagent"`
  - `:2366` `"a child the user resumes after the parent's Stop wakes the parent when it finishes"`

### 3.2 T3 归档拦截

- `T3: apps/server/src/orchestration-v2/Orchestrator.ts:1729-1735` `hasRunningDelegatedTasks`：`origin === "app_owned" && childThreadId !== null && isOrchestrationV2WorkActive(status)`。
- `:4760-4771` 归档时命中即抛 `OrchestratorDispatchError`，`cause` 为句子：`Thread ${threadId} has running delegated tasks. Wait for them or cancel them before archiving.`（另有 `is already archived.` / `is not archived.`）。
- `:16768-16800` 父线程归档级联侧聊；侧聊自身有运行中委派任务则**跳过不归档**（不报错）。取消归档只恢复「随父归档」的侧聊（时间戳不早于父）。
- `:17548-17569` 归档/取消归档/删除在父线程锁 + 侧聊锁下执行，祖先先锁。
- 客户端预检 `T3: apps/web/src/hooks/useThreadActions.ts:418-431`：`threadRuntimeCanArchive`（`T3: packages/client-runtime/src/state/models.ts:165-172`，运行中不可归档）失败时本地抛 `ThreadArchiveBlockedError`，文案 `Cannot archive while the provider is active.`（`useThreadActions.ts:68-78`）；服务端拒绝时 toast 标题 `Failed to archive thread`，正文为服务端句子（`T3: apps/web/src/hooks/useThreadActionMenu.ts:336-347`）。
- 测试 `T3: apps/server/src/orchestration-v2/runtimeLayer.test.ts:8921` `"rejects archiving an idle parent until its delegated child completes"`。
- **T3 没有类型化失败码**：MCP 的 `OrchestratorMcpFailure.code`（`T3: packages/contracts/src/orchestratorMcp.ts:1084-1107`）里无归档相关码，UI 直接显示英文句子。[读到]

### 3.3 s1code 现状

- 停止：`run.cancel` → `Engine::stop_run`（`crates/s1-daemon/src/engine.rs:816-821`、`:958-967`）先 `interrupt` 再 `stop_children(…, Interrupted)`；`crates/s1-daemon/src/mcp/tools/tasks.rs:757-797` 递归 `stop_task`（清子队列、中断、递归、`completion_delivery = Disposed`）。失败只 `tracing::warn!`，且第一个 `?` 会中断兄弟遍历。[读到]
- 归档：`engine.rs:895-905` 归档后关终端、`cascade_archive`（`:907-929`）同步侧聊；**无运行中子线程拦截**。
- 错误码：`crates/s1-protocol/src/error.rs` `ErrorCode`；客户端镜像 `app/ext/s1-native/src/failure.rs`；文案映射 `app/src/features/shell/failures.ts`。

### 3.4 推荐实现路径（必须偏离 T3：发码不发句子）

| 层 | 改动 |
| :--- | :--- |
| `s1-protocol` | `ErrorCode` 新增 `HasRunningChildren`（归档拦截，`params: { thread_id, count }`）与 `ChildStopFailed`（级联失败，`params: { thread_id }`）。命名照 T3 语义（`has running delegated tasks`），不照抄句子 |
| `s1-daemon` | `thread.update { archived: Some(true) }` 先查 `tasks_for_parent` 中非终态且有 `child_thread_id` 的任务，命中返回 `HasRunningChildren`（对齐 `hasRunningDelegatedTasks`）；`cascade_archive` 对侧聊照 T3「有运行中任务则跳过」；`stop_children` 改为遍历全部、收集首个错误后返回（对齐 `:1391` 测试）；`run.cancel` 把该错误作为 RPC 错误返回（Stop 本身仍已生效）。MCP `s1_thread_*` 的归档动作同样映射为 `FailureCode`（如 `OrchestrationError` + 照 T3 英文句子，因为 MCP 面向 Agent 用英文句子是 T3 契约）|
| `s1-client-core` / `app/ext/s1-native` | `FailureCode` 镜像两个新码（`failure.rs` 的 `From<ErrorCode>`）|
| `app/` | `failures.ts` 加映射；文案（`en` 照 T3）：`failure.hasRunningChildren` = `This thread has running subagents. Wait for them or stop them before archiving.`，`failure.childStopFailed` = `Stopped this thread, but some subagents could not be stopped.`；`zh-CN` 同步。入口核对：左栏右键归档、`⌘K`、详情卡、侧聊标签关闭 |

- 可选：客户端预检「运行中不可归档」（T3 `Cannot archive while the provider is active.`）。s1code 是否允许归档运行中线程目前未拦截，建议一并加 `ThreadBusy` 预检（Daemon 已有该码）。
- 停止持久化：T3 用 outbox 保证重启后仍停子孙。s1code 停止是同步递归，Daemon 重启时运行时本来就全部终止，**不需要 outbox**；但需确认重启后子任务状态被结算（现有 `deliver_pending`）。
- 测试：Daemon 测试覆盖「父有运行中子任务 → 归档返回 `has_running_children`」「子任务结束后归档成功」「孙线程中断失败时兄弟仍被停止」；App 测试双语断言两条文案。

### 3.5 不要照搬

- 远端委派停止（`delegated_task.remote.*`）、`cancelDelegatedTask` 双锁提交、`stopDelegatedTasks: false` 参数（只服务于服务端树遍历的派发限额）、Force stop。

---

## 4. M10 定时任务

### 4.1 T3 契约（逐字摘录）

`T3: packages/contracts/src/scheduledTask.ts` [读到]

- `TimeOfDay`（`:21-23`）：`/^([01]?\d|2[0-3]):([0-5]\d)$/`，`Local time as HH:MM, such as 09:30.`
- `MIN_SCHEDULED_TASK_INTERVAL_MS = 60_000`（`:25`）。
- 调度（`:29-74`、`:200-222`）：
  - `{ type: "interval", everyMs: Int > 0 }`；写入时 `everyMs >= 60000`（`Min 60000.`），读出接受旧的亚分钟值。
  - `{ type: "fixed_time", timeOfDay, weekdays?: Int[0..6] }`（`0 is Sunday, 6 is Saturday.`，`Default: every day.`）。
  - `{ type: "once", runAt }`：必须带时区偏移的 ISO（`Expected an ISO date and time with an offset.`），校验真实日期。
  - `{ type: "webhook", … }`（s1code 砍掉）。
- `ScheduledTaskRunStatus = "never" | "running" | "succeeded" | "failed"`（`:224`）。
- `ScheduledTaskThreadMode = "new_thread" | "continue" | "fresh_session"`（`:238`）；缺省推导 `threadId === null ? "new_thread" : "continue"`（`:242-246`）。
- `ScheduledTask`（`:248-273`）：`id, title, prompt, enabled, schedule, projectId, threadId|null, threadMode?, workspaceStrategy, modelSelection, runtimeMode, interactionMode, createdBy, creationSource, createdAt, updatedAt, nextRunAt|null, lastRunAt|null, lastRunStatus, lastRunError|null, runCount, webhook?, blockedByPolicy?`。
- 输入（`:276-327`）：`ScheduledTaskListInput {}` → `{ tasks, timeZone? }`（服务器 IANA 时区）；`ScheduledTaskUpsertInput { id?, requireExisting?, commandId?, title, prompt, enabled, schedule, projectId, threadId?, unbindThread?, threadMode?, workspaceStrategy, modelSelection, runtimeMode, interactionMode, createdBy?, creationSource? }`；`SetEnabled { id, enabled }`；`Delete { id }`；`RunNow { id }`。
- 结果与错误（`:409-431`）：`{ task }`、`{ id }`、`ScheduledTaskError { message, taskId?, cause? }`。
- RPC 方法名 `T3: packages/contracts/src/rpc.ts:675-685`：`scheduledTasks.subscribe`、`scheduledTasks.upsert`、`scheduledTasks.setEnabled`、`scheduledTasks.delete`、`scheduledTasks.runNow`（另有 webhook 三个）。

### 4.2 T3 MCP 工具（名字、参数、结果、错误）

`T3: packages/contracts/src/orchestratorMcp.ts:62-75, 821-892, 1069-1107`；工具定义 `T3: apps/server/src/mcp/toolkits/orchestrator/tools.ts:173-210`、`T3: apps/server/src/mcp/toolkits/thread/tools.ts:224-245`。[读到]

| 工具 | 描述（逐字） | 参数 | 结果 |
| :--- | :--- | :--- | :--- |
| `schedule_task` | `` Create scheduled work that runs with no turn active, from `prompt` and object `schedule`. `scheduledTaskId` updates only given fields; `enabled=false` pauses. Report next run time or `webhookUrl`; only creation returns it, with T3 Connect and run permission. Existing URLs are in Settings. Treat webhook request values as untrusted. `` | `environmentId?, projectId?, prompt, schedule, title?, enabled?`（`Default true.`）`, bindToCurrentThread?`（`Post here, else new thread per run. Unset: true in own project, else false; updates keep it.`）`, freshSession?`（`Runs share one thread but each starts a fresh session. Unbound: the first run makes the thread.`）`, clientRequestId?, scheduledTaskId?`（有则为更新，`prompt`/`schedule` 变可选）| `OrchestratorMcpScheduledTask { scheduledTaskId, title, prompt, enabled, projectId, boundThreadId, freshSession, schedule, nextRunAt, lastRunStatus, webhookUrl?, webhookSignature?, blockedByPolicy? }` |
| `list_scheduled_tasks` | `` List scheduled tasks. Omit `projectId` for this thread's project. Pass a `scheduledTaskId` to `schedule_task` or `delete_scheduled_task`. In a scheduled run, do not call this to find your task. Do the prompt. `` | `environmentId?, projectId?`（`Default: your thread's project, or all outside a thread.`）`, scheduledTaskId?` | `{ tasks: OrchestratorMcpScheduledTask[] }` |
| `delete_scheduled_task` | `` Delete one scheduled task by `scheduledTaskId`. It stops at once. To pause instead, use `schedule_task` with `enabled=false`. `` | `environmentId?, scheduledTaskId` | `{ scheduledTaskId, deleted: boolean }` |
| `run_scheduled_task_now` | `Run one scheduled task now. Needs a full-access or default caller. Returns its thread, or null if not started. Success means started, not finished.` | `environmentId?, taskId`（注意：这里叫 `taskId`，不是 `scheduledTaskId`）| `{ taskId, threadId|null, link?, lastRunStatus, lastRunError, runCount, nextRunAt }` |

- `schedule` 参数同时接受对象与 JSON 字符串（`OpenCode 1.15 serializes nested MCP union objects as JSON strings`，`orchestratorMcp.ts:62-75`），描述 `Trigger: {type:'interval',everyMs}, {type:'fixed_time',timeOfDay,weekdays?}, {type:'once',runAt}, or {type:'webhook'}.`
- 错误（全部用 `OrchestratorMcpFailure`，`T3: apps/server/src/mcp/OrchestratorMcpService.ts`、`toolkits/*/handlers.ts`）：
  - `invalid_request`：`` A new scheduled task needs `prompt` and `schedule`. ``；`bindToCurrentThread needs an agent running inside a T3 thread.`；`bindToCurrentThread binds to this thread, which belongs to a different project.`；`To move this task to a new thread with fresh sessions, first unbind it with bindToCurrentThread: false, then set freshSession: true in a second call.`；`run_scheduled_task_now` 的 `The scheduled task was not found.`
  - `task_not_found`：`Scheduled task ${id} was not found.`（`OrchestratorMcpService.ts:2509-2511`）。
  - `orchestration_error`：`Could not schedule task: …` / `Could not list scheduled tasks: …` / `Could not update scheduled task: …` / `Could not delete scheduled task: …`。
  - 权限：`runtime_mode_escalation_denied` / `interaction_mode_escalation_denied`——修改或删除的任务其运行模式不得宽于调用者（`requireScheduledTaskWithinLimits`，`:2475-2489`）。
- 创建语义（`:2518-2590`）：继承调用线程的模型（无线程用项目默认）、`runtimeMode/interactionMode` = 调用者上限、`createdBy: "agent"`、`creationSource: "mcp"`；标题 = `title` 首行 ?? 提示词派生 ?? `Scheduled task`；`clientRequestId` → 按调用会话作用域的稳定 `commandId`，任务 id 由 `scheduledTaskIdForCommand` 派生，重放即更新同一行（幂等）。
- 指令文本：`T3: packages/provider-core/src/server/orchestrationInstructions.ts:24` 末句 `` Asked only to schedule: `schedule_task` without running its prompt. ``；工具搜索把 `remind/reminder` 映射到 `schedule_task`（`T3: apps/server/src/mcp/McpToolExposure.ts:95-103`）；`schedule_task` 与 `run_scheduled_task_now` 记为 handoff 工具（`T3: apps/server/src/mcp/McpHttpServer.ts:1050-1061`）。

### 4.3 T3 调度器

`T3: apps/server/src/scheduledTasks/Schedule.ts` 与 `ScheduledTaskService.ts`。[读到]

- 存储：表 `scheduled_tasks`（`T3: apps/server/src/persistence/Migrations/OrchestrationV2/ScheduledTasks.ts:8-36`），列见 4.1 字段，时间存 UTC ISO 文本；索引 `idx_scheduled_tasks_due ON (enabled, next_run_at) WHERE enabled = 1 AND next_run_at IS NOT NULL`。
- 下次运行（`Schedule.ts:17-49`）：
  - `once`：`runAt > from` 才有，否则 `null`。
  - `interval`：`from + max(everyMs, 60000)`（按流逝时间，跨夏令时不漂）。`from` 为本次**完成**时间（`ScheduledTaskService.ts:1195-1198`），所以间隔不对齐、不累计。
  - `fixed_time`：从 `from` 起 0..7 天找第一个大于 `from` 且命中 `weekdays` 的本地 `HH:MM`；每次重新解析墙钟时间以免秋季回拨重复。时区为服务器本地（`localNow`，`:336`）。
- 轮询（`:1330-1380` `runDueTasks`，经 `scheduler.register("scheduled-tasks", …)` `:1442`）：先查 `MIN(next_run_at)`，未到期则记录下次唤醒点（`DueHint`）；到期任务逐个（`concurrency: 1`）执行；`fixed_time` 若 `now - dueAt > 10 分钟`（`MISSED_FIXED_TIME_GRACE_MS`，`Schedule.ts:78-87`）**不执行**，改为重排并记失败 `Missed a scheduled run because the server was not running at that time.`。`interval` 与 `once` 过期一律执行一次（因为执行后下次从当前时间重算，天然「至多补一次」）。
- 启动恢复（`:1383-1440`）：所有 `last_run_status = 'running'` 的行改为 `failed`，`last_run_error = 'Run was interrupted by a server restart.'`，按 `nextRunAfterRun` 重排（`once` 从 `lastRunAt` 算，手动提前运行不耗掉一次性任务）。
- 执行（`runTask`，`:990-1288`）：
  - 内存 `activeRuns` 集合保证同一任务不并发；手动触发撞车报 `Schedule task is already running.`，定时触发静默跳过。
  - 执行前重读行：已删/已暂停/被推迟则不跑（`Schedule task not found.` 仅对手动）。
  - 绑定线程的循环任务若上一次的提示词还在该线程队列里，不再追加，重排；若被「held」，记 `A previous occurrence is held in the thread queue. Resume or remove it to run this task again.`（`:1036-1057`、`:328-329`）。
  - 幂等键 `fireKey = ${id}:${startedAtMs}:${trigger}`，`commandId = scheduled-task:${fireKey}`，`messageId = scheduled-task-message:${fireKey}`。
  - 未绑定 → `threadLaunch.launch`（标题 = 任务标题，`initialMessage.scheduledTaskId`）；`continue/fresh_session` 首次运行后绑定线程（`bindThread`）；已绑定 → `sendToThread { mode: "queue", scheduledTaskId, freshContext: threadMode === "fresh_session" }`。
  - 记录在**单事务**里重读当前行再写 `markCompleted`（守卫 `startedAtIso`，防止运行中删除并以同 id 重建的行被写入）。
  - 异步 `recordRunOutcome`（`:929-988`）：等该 run 结束（最长 24 h）；成功且为过期的 `once` 任务则**删除任务**；失败则把 `succeeded` 改写为 `failed` 并写失败原因（`The run failed.` / `The run was stopped.` / `The run was cancelled.` / `The run was rolled back.`）。
  - 线程删除时 `deleteForThread` 删掉绑定任务（UI 提示 `Deleting the thread also deletes this task.`）。
- 拒绝过去的一次性时间：`The run time has passed. Pick a time in the future.`（`:371-379`）。

覆盖测试 [读到]：
- `T3: apps/server/src/scheduledTasks/Schedule.test.ts:7` `"skips to the next matching fixed-time weekday"`、`:41` `"compares schedules structurally"`。
- `T3: apps/server/src/scheduledTasks/ScheduledTaskService.interval.test.ts:149` `"runs a one-time schedule once and rejects past times"`、`:263` `"keeps a one-time run after a restart interrupts an earlier manual run"`、`:287` `"reports the stored task when the row was replaced during the run"`。
- `T3: apps/server/src/scheduledTasks/ScheduledTaskService.schedule.test.ts:30` `"rejects a stale form save after deletion while preserving creation source"`、`:84` `"preserves a due run when a save only pads the scheduled hour"`、`:196` `"keeps one queued occurrence of a recurring task while its bound thread is busy"`、`:391` `"idle polls still wake for tasks saved later, recorded due times, and beside far-future tasks"`、`:453` `"a fixed-time slot missed while the server was off shows on the task"`、`:526` `"a run made while the scheduler was busy is not overwritten by its stale missed slot"`。
- `T3: apps/server/src/scheduledTasks/ScheduledTaskService.test.ts:173` `"releases interrupted runs on startup and still executes due tasks, skipping corrupt rows"`、`:353` `"thread cleanup notifies subscribers and a finishing run cannot recreate the task"`、`:519` `"a one-time task is removed once its turn completes"`、`:590` `"a paused one-time task run by hand before its time is kept"`、`:729` `"a fresh-session task launches one thread, then starts each later run fresh in it"`、`:880` `"a refused dispatch records its refusal, and opaque causes stay generic"`、`:941` `"a first run whose thread was deleted before it bound removes the task"`、`:1215` `"a run interrupted right after it reserves the task does not block the next run"`。
- `T3: apps/server/src/mcp/OrchestratorMcpService.schedules.test.ts:73` `"an MCP edit cannot recreate a concurrently deleted schedule"`。

### 4.4 T3 界面

- 设置页 `T3: apps/web/src/routes/_chat.settings.scheduled-tasks.tsx` → `T3: apps/web/src/components/settings/ScheduledTasksSettings.tsx`（2421 行，含 webhook 与表单）。主要文案：`No scheduled tasks`、`New task`、`Run now`、`Edit`、`Enabled`、`Disabled tasks stay saved but do not run.`、`Every interval` / `At a time` / `Once` / `On webhook`、`Enter an interval of at least one minute.`、目的地三选一说明 `Each run starts a new thread with the workspace and model below.` / `Each run continues this conversation, in its workspace and with its current model.` / `Each run starts a fresh session in this thread, without earlier runs' context.`、`Could not save scheduled task`。
- 调度标签 `T3: apps/web/src/components/settings/scheduledTasksSettings.logic.ts:50-89`：`Once, {time}`、`Every {minutes} min`、`Daily at {time} {zone}`、`Weekdays at {time}`、`{days} at {time}`。
- 线程入口 `T3: apps/web/src/components/chat/ThreadAutomationsPanel.tsx:46-288`，挂在**线程详情面板**（`ThreadDetailsPanel.tsx:296`），不是线程右键菜单：列出 `threadId` 等于当前线程的任务，行内 `next <relative>` / `paused`、状态点（`never/running/succeeded/failed` 四色）、`Run now`、`Pause/Resume`、`Edit automation`、`Manage scheduled tasks`；失败 toast `Could not update automation` / `Could not run automation`。
- 时间线：定时触发的用户消息显示 `Open automation` 链接（`TimelineUserMessageRow.tsx:412-419`）。

### 4.5 s1code 现状

- 无任何定时代码；`crates/s1-daemon/src/mcp/tools/capabilities.rs:75,128` `scheduled_tasks: false`；`docs/ORCHESTRATION.md:142,242` 标注未挂载。
- 可复用：`crates/s1-daemon/src/clock.rs` 的 `Clock::fixed`（虚拟时钟基础）；`Engine::send_message` / `enqueue_message` 与 `thread_queue`（投递）；`mcp/tools/launch.rs`（建线程）；`store/receipts.rs`（幂等回执）[推断可复用]。
- 路线图依赖 M7.4「PR 唤醒源轮询器」（`docs/roadmap/revisions/r3.toml:625-628`），尚未完成；M10.1 说「复用 M7 唤醒源」。

### 4.6 推荐实现路径

**M10.1 存储与调度器（P、D）**

- `s1-protocol` 新增 `schedule.rs`：

```rust
#[serde(tag = "type", rename_all = "snake_case")]
enum Schedule { Interval { every_ms: u64 }, FixedTime { time_of_day: String, weekdays: Option<Vec<u8>> }, Once { run_at: String } }
enum ThreadMode { NewThread, Continue }
enum RunStatus { Never, Running, Succeeded, Failed }
struct ScheduledTask { task_id, title, prompt, enabled, schedule, project_id, thread_id: Option<ThreadId>, thread_mode, agent_id, model_id, effort, permission_mode, interaction_mode, created_by, creation_source, created_at, updated_at, next_run_at: Option<Timestamp>, last_run_at, last_run_status, last_run_error: Option<RunErrorCode>, run_count }
```

  - 照搬：三种调度的字段名（wire 上 `everyMs`/`timeOfDay`/`weekdays`/`runAt` 由 MCP 层 camelCase 输出）、`MIN_INTERVAL_MS = 60_000`、`RunStatus` 四值、`ThreadMode` 中的 `new_thread`/`continue`。
  - 偏离：时间戳用 s1code 的 `Timestamp`（毫秒）而非 ISO 文本；`last_run_error` 用类型化 `RunErrorCode { Missed, InterruptedByRestart, PreviousQueued, DispatchFailed, RunFailed, RunStopped }`（Daemon 不发句子），文案进 i18n；`modelSelection` 换成 s1code 的 `agent_id/model_id/effort`；`fresh_session` 模式与 webhook 砍掉（路线图砍掉清单含 Webhook；`fresh_session` 依赖 M2.5，可作为后续）。
  - ops：`schedule.list` / `schedule.upsert` / `schedule.set_enabled` / `schedule.delete` / `schedule.run_now`，`EnvEvent::ScheduleUpserted/ScheduleRemoved`（对应 T3 `scheduledTasks.subscribe` 的推送，走已有环境流，重连靠 `EnvSnapshot` 补齐）。
- `s1-daemon` 新增 `schedule.rs`：一张 `scheduled_tasks` 表（加 `(enabled, next_run_at)` 部分索引）；单个 tokio 任务循环：取 `MIN(next_run_at)` → `sleep_until`（注入 `Clock`，测试用虚拟时钟，**不用真实 sleep**），upsert/删除/启用通过 `Notify` 打断睡眠（等价 T3 `DueHint.invalidate`）。执行逻辑逐条照搬 4.3：
  1. 启动恢复卡住的 `running` → `failed` + `InterruptedByRestart`；
  2. 到期执行前重读行；
  3. 内存 `HashSet<TaskId>` 防并发，手动撞车返回 `ErrorCode::ThreadBusy`（或新码 `ScheduleRunning`）；
  4. 绑定线程已有上一次未开始的提示词则重排、记 `PreviousQueued`（`client_msg_id = s1-schedule:{task}:{at}` 便于检测）；
  5. 未绑定 → 走 `launch` 新建线程；`continue` 首跑后绑定；
  6. 完成写入用 `WHERE task_id = ? AND last_run_at = ?` 守卫；
  7. 轮次结束后（复用 `Notice::TurnEnded`）回写 `Failed` 原因，`once` 成功即删除。
- **错过补跑的抉择**（需开发者确认）：路线图写「错过的触发在启动时至多补跑一次」，T3 是「`interval`/`once` 补一次，`fixed_time` 超 10 分钟宽限不补、记 Missed」。建议**照搬 T3**（每日定时在半夜醒来补跑通常不是用户想要的），并在路线图 `fork` 中写明；若坚持路线图，则对 `fixed_time` 也补一次。
- 线程删除时删除绑定任务（T3 `deleteForThread`）；项目删除同理。
- 测试（虚拟时钟）：每种调度的下次时间、夏令时与周几、重启恢复、停机后 `interval` 只补一次、`fixed_time` 错过宽限、运行中删除不复活、绑定线程忙时不堆积、一次性过去时间拒绝。

**M10.2 挂载 MCP 工具（D）**

- 工具名与描述**逐字照搬** 4.2 表格，`T3` 字样换成 `s1code`（与已挂载工具同惯例，如 `s1_pending_request`），去掉 webhook 与 T3 Connect 相关句子：`schedule_task` 描述改为 `` Create scheduled work that runs with no turn active, from `prompt` and object `schedule`. `scheduledTaskId` updates only given fields; `enabled=false` pauses. Report the next run time. ``。参数保留 `bindToCurrentThread` 语义与默认值，`freshSession` 待 M2.5 后再开；`schedule` 同样接受 JSON 字符串形式（OpenCode 兼容）。`run_scheduled_task_now` 保留 `taskId` 参数名（与 T3 一致，哪怕不对称）。
- 错误码与文案照搬 4.2（`invalid_request`、`task_not_found`、`orchestration_error`、两种 escalation）——MCP 面向 Agent，英文句子是 T3 契约。`clientRequestId` 幂等照 T3 按调用会话作用域派生任务 id（s1code 已有 `store/receipts.rs` 模式）。
- `orchestrator_capabilities.features.scheduledTasks = true`；`instructions.rs` 追加 `` Asked only to schedule: `schedule_task` without running its prompt. ``；更新 `docs/ORCHESTRATION.md:142,242`。
- 测试：`tests/mcp.rs` Fake `/schedule` 经 `/mcp` 创建三种调度、立即运行、删除；编辑不能复活并发删除的任务（对齐 T3 `schedules.test.ts:73`）。

**M10.3 自动化列表与线程入口（C、N、A）**

- 设置 › 自动化：列表行 = 标题、调度标签（照 T3 `scheduleLabel` 的 ICU 结构翻成 `en`/`zh-CN`）、`next …` 或「已暂停」、上次结果状态点 + 失败原因、立即运行、启用开关、删除。MVP 不做 T3 的完整编辑表单（工作区策略、模型选择、webhook），创建主要经 Agent；是否要「新建任务」表单请开发者定。
- 线程入口：路线图写「线程菜单入口」，T3 实际是**线程详情面板的 Automations 区块**。s1code 已有详情卡（`app/src/features/workbench/DetailsCard.tsx`），建议照 T3 放在详情卡，再在线程右键菜单加一项「自动化…」跳到设置页筛选该线程。
- 时间线：定时触发的消息带「打开自动化」链接（T3 `Open automation`），需要在用户消息条目上带 `schedule_task_id`（协议字段，可选）。

### 4.7 不要照搬

- Webhook 全家（签名、去重、过滤、模板、中继投递证明、速率限制、投递日志）——路线图明确砍掉。
- 管理策略 `blockedByPolicy`、`requireExisting`/`unbindThread` 这类表单并发字段（MVP 无编辑表单时不需要）、跨项目移动线程时跟随（`moveThreadTasks`、`sendBound` 重试；s1code 单根工作区、线程不跨项目移动）、`workspaceStrategy` 的多仓库选择。
- `fresh_session` 定时 run 作为不推进上下文边界的「旁路会话」：复杂且依赖 T3 的多 provider 线程模型。
- 不需要持久化工作流引擎：T3 `workflows/triggers.ts` 只是另一套触发器，与定时任务无关。

---

## 5. 横向提醒

- **Agent 覆盖**：M2.2/M2.7/M10 与 provider 无关（Daemon 编排）；M2.5 依赖「不 resume 即新会话」，Claude Code、Codex、agy、通用 ACP 都按此实现，需各自的录制回放或 Fake 验证。
- **断线重连**：M2.2 的待处理摘要放在 `ThreadSummary` 上即可随快照补齐；M10 的任务列表同理用 `EnvSnapshot` + 增量事件。
- **文档**：M2.7 与 M10 落地时需同步 `docs/ORCHESTRATION.md` 的「未挂载」表格；M10 的补跑规则若与路线图不同，走 `cargo xtask roadmap fork`。
- **M2.5**：Daemon 侧已就绪，先补「fresh 后不带 resume」的断言，再做用户入口。
