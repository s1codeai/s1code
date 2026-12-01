# s1code 多 Agent 编排方案

> **状态**：提案（2026-12-01），尚未实现。确认后并入 [ARCHITECTURE.md](./ARCHITECTURE.md) §8 与 [ROADMAP.md](./ROADMAP.md) M2。依据见 [research/t3code-orchestration.md](./research/t3code-orchestration.md)。
> **目标**：在 T3 Code 已验证可行的做法上再做减法。让 Agent 需要读的、能误用的、能出错的东西都尽量少，而不是把功能做得更多。

---

## 0. 结论

1. **两个工具，一段规则。** 工具只有 `delegate` 和 `cancel`，路由规则 105 tokens。注入总量实测约 1.85 KB（规则 421 字节，两个工具的 schema 1,430 字节），约为 T3 的 3%（T3 在建立预算棘轮时是 4,857 + 54,964 字节）。
2. **规则写在决策点。** 「别轮询」写在 `delegate` 的返回值里，结果怎么读写在唤醒消息里，模型目录写在 `model` 参数的描述里。系统提示只回答一个问题：什么时候该委派。
3. **能由 Daemon 强制的，不写进 prompt。** 子任务不越权、子任务不再委派、并发上限、共享工作区写入串行、不能轮询，全部由机制保证。
4. **只有异步。** 没有 `wait` 模式，也就不需要 T3 的超时升级、45 秒上限，以及为防 Codex Code Mode 轮询而注册的第二个 MCP 服务。
5. **状态推送，不提供查询。** 没有 `task_status`。子任务结束时，唤醒消息直接带结果；子任务还在跑时，用户每发一条消息都附一行状态。没有可以轮询的入口，轮询这类错误就不会发生。
6. **子线程不挂工具。** 嵌套深度固定为 1，T3 那句「As a subagent or child, do the work yourself」可以删掉。
7. **`@agent/model` 是纯文本契约。** 前端负责选和显示，Daemon 不解析；`delegate` 的 `model` 参数直接接受这段文本。
8. **照搬 T3 的工作方法。** 每条规则都要有一个复现真实翻车的评测用例；CI 加上下文预算棘轮，预算 2 KB。

---

## 1. 减法对照

| 维度 | T3 Code | s1code | 省掉了什么 |
| :--- | :--- | :--- | :--- |
| 挂载范围 | 每个线程都挂 96 个工具，Claude 靠 ToolSearch 延迟加载 | 只给顶层线程挂 2 个工具，常驻加载（`anthropic/alwaysLoad`）；子线程不挂 | ToolSearch 跳转、「T3 tools may load late」这句话、子线程误用 |
| 编排工具 | `orchestrator_capabilities`、`delegate_task`、`task_status`、`task_cancel`，另有 17 个线程、环境、定时类工具 | `delegate`、`cancel` | 能力查询的一个回合、轮询入口、线程管理 |
| 模型目录 | 每线程先调一次 `orchestrator_capabilities` 取短表，`search` 查其余 | 会话开始时把短表写进 `model` 参数描述；写错了，报错里给出全表 | 一个工具和一个回合 |
| 等待 | `async` 与 `wait`（≤45 秒，超时把唤醒升级为 `always`），外加 `t3-code-direct` 第二个注册 | 只有异步 | `wait` 语义、升级逻辑、第二个注册 |
| 查状态 | `task_status`，「别轮询」写在 prompt、工具描述和 `next` 三处 | 不提供工具，状态随每条用户消息推送 | 轮询这类错误 |
| 唤醒 | 每个子任务一到终态就唤醒（同批合并） | 全部结束或首个失败时唤醒一次（沿用 ARCHITECTURE §1 已定决策） | 空唤醒轮 |
| 结果 | 唤醒消息内联 ≤16 KB，超出部分用 `task_status` 读 | 内联 ≤16 KB，超出部分落盘并给出路径，用原生 Read 读 | `task_status` |
| 权限 | `runtimeMode`、`interactionMode` 两个参数，不得越级 | 不设参数，子任务档位等于父线程 | 两个参数，以及 `delegate-runtime-mode-narrowed` 那类翻车 |
| 工作区 | `isolation: shared \| worktree` | `workspace: read \| shared \| worktree`（合并了原设计的 `access` 与 `isolation`） | 一个参数，以及「只读 + worktree」这个无意义的组合 |
| 嵌套 | 写在 prompt 里，靠模型自觉 | 子线程不挂工具 | 一句 prompt 和一整类翻车 |
| 线程与任务 | Agent 可开顶层线程，有 27 个评测用例专门区分两者 | Agent 不能开顶层线程 | 线程与任务的混淆 |
| 子任务提问 | 父 Agent 可代答（`t3_pending_request`），也可由用户回答 | 只由用户回答，问题显示在父线程的审批停靠里 | 一个工具 |
| 注入文本 | 编排加可视化约 1k tokens，另有 PR、预览、设备规则 | 105 tokens | — |
| 传输 | 服务端本地 HTTP，按会话发 Bearer token | 沿用 stdio `mcp-bridge`（不开 TCP 端口，Spike C 已验证） | — |

不照搬的项目各有对应的翻车证据，见调研文档 §6.2 与 §9.4。

---

## 2. 结构

```mermaid
flowchart LR
    subgraph CL["客户端"]
        CMP["输入框<br/>@ 菜单插入 @agent/model 文本"]
        TL["时间线<br/>委派行 · 唤醒行 · 子线程"]
        DOCK["审批停靠<br/>含子任务的审批与提问"]
    end
    subgraph D["s1-daemon"]
        ORC["编排器<br/>队列 · 上限 · 唤醒 · 工作区"]
        BR["mcp-bridge（stdio）<br/>delegate · cancel"]
        ARB["权限裁决<br/>子任务档位 = 父线程"]
    end
    subgraph P["顶层线程"]
        PC["Claude Code<br/>appendSystemPrompt + mcp_set_servers"]
        PX["Codex<br/>additionalContext + mcp_servers.s1"]
    end
    subgraph K["子线程（不挂工具）"]
        KC["Claude / Codex<br/>只收到 task"]
    end
    CMP -->|message.send| ORC
    ORC -->|启动会话并注入| P
    P -->|工具调用| BR
    BR -->|Unix socket + token| ORC
    ORC -->|新建子线程| K
    K -->|审批请求| ARB
    ARB --> DOCK
    K -->|终态| ORC
    ORC -->|唤醒：结果内联| P
    ORC --> TL
```

---

## 3. 工具

服务名固定为 `s1`。Claude 看到的是 `mcp__s1__delegate`、`mcp__s1__cancel`；Codex 报为 `mcpToolCall`，server `s1`，tool `delegate`。原设计的 `s1_delegate` 前缀与服务名重复，去掉。

工具的描述是给模型读的，统一用英文；下面是要发出去的原文。Schema 不带 `additionalProperties`、可选字段不带 `null` 分支，与 T3 #25423 的精简规则一致。

### 3.1 `delegate`

```json
{
  "name": "delegate",
  "description": "Start one child agent on `task`. It sees nothing else from this thread: write the goal, relevant files, constraints and what to report. Returns at once; the result arrives in a later message. A new review round is a new call.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "task": { "type": "string", "description": "The complete brief. No secrets." },
      "model": { "type": "string", "description": "agent or agent/model, as in a user's @token. Omit for your own. Available: {catalog}." },
      "effort": { "type": "string", "enum": ["low", "medium", "high", "xhigh", "max"], "description": "Only when the user asks." },
      "workspace": { "type": "string", "enum": ["read", "shared", "worktree"], "description": "read (default): runs alongside others, no edits. shared: edits your checkout, one at a time. worktree: own branch from your HEAD, for parallel edits or a separate PR." },
      "title": { "type": "string", "description": "A few words for the UI." }
    },
    "required": ["task"]
  },
  "_meta": { "anthropic/alwaysLoad": true }
}
```

`{catalog}` 在会话启动时由 Daemon 生成：已启用且已登录的 Agent，每家列设置里可见的模型，形如 `claude/opus, claude/sonnet, codex/gpt-5.5`，上限 12 项。目录变化只影响新会话，不必发 `tools/list_changed`。

### 3.2 `cancel`

```json
{
  "name": "cancel",
  "description": "Stop delegated children you no longer need: ones you replaced, or all when the user says stop. A finished child keeps its result.",
  "inputSchema": {
    "type": "object",
    "properties": {
      "task_id": { "type": "string", "description": "A task_id from delegate, or \"all\"." }
    },
    "required": ["task_id"]
  },
  "_meta": { "anthropic/alwaysLoad": true }
}
```

### 3.3 返回值与报错

返回值也是 prompt 的一部分，而且是 Agent 在做下一个决定时读到的那一部分。

```json
{
  "task_id": "t_3f9a",
  "title": "Review auth flow",
  "model": "codex/gpt-5.5",
  "workspace": "read",
  "status": "running",
  "next": "The result arrives as a message. Continue other work; end your turn when none is left. Do not wait, sleep or poll."
}
```

| 情况 | `next` 或报错原文 |
| :--- | :--- |
| `workspace: shared` | `next` 末尾追加：`It edits your checkout: leave its files alone until it reports.` |
| `workspace: worktree` | `next` 末尾追加：`It reports a branch; merging is yours.` |
| `shared` 排队 | `status: "queued"`，`next` 前加：`Another shared child is editing; this one starts after it.` |
| 模型不存在 | `No model codex/gpt-9. Available: claude/opus, claude/sonnet, codex/gpt-5.5, …` |
| Agent 不可用 | `Codex is not signed in. Tell the user. Do not run an agent CLI yourself.`（对应 T3 用例 `provider-unavailable-cli-fallback`） |
| 并发上限 | `4 children are running. Cancel one, or end your turn and delegate after a result arrives.` |
| `cancel` 一个已结束的任务 | `t_3f9a already completed; its result was delivered.` |

### 3.4 `model` 的解析

在边界上宽进严出，因为 Agent 会照抄用户的写法：去掉前导的 `@` 或 `model:`，转为小写，再依次匹配 `agent`（该 Agent 的默认模型）、`agent/model`、唯一别名（`opus` → `claude/opus`）。有歧义或匹配不到时报错并列出全表。省略时等于父线程自己的 Agent 与模型。

---

## 4. Prompt

### 4.1 系统块（只给顶层线程）

```text
## Delegation
Ordinary tasks need no delegation. Call `delegate` only when the user names another agent or model (an `@agent/model` token, "codex", "opus"), asks for parallel or background work, or asks for a separate worktree. Same-model helpers that finish within this turn: your native subagent tool. Background work: `delegate`, never a background native agent. An `@agent/model` token never switches your own model.
```

逐句来由（T3 用例名见调研文档 §6.2）：

| 句子 | 防什么 |
| :--- | :--- |
| Ordinary tasks need no delegation. | 普通代码任务里出现 task、agent、thread 这类字眼时误触发（`control-*`、`tt-control-*`） |
| Call `delegate` only when … | 没被要求就扇出（`workflow-without-opt-in`） |
| Same-model helpers … native subagent tool. | 同模型子任务全部走委派，额度约 2.8 倍（`codex-same-model-subagents-stay-native`） |
| Background work: `delegate`, never a background native agent. | Sonnet 3/3 次用了 `Agent(run_in_background:true)`（`tt-background-agent`） |
| An `@agent/model` token never switches your own model. | 把 `@模型` 理解为切换当前模型（#31207 的语义） |

刻意没写进来的，以及原因：

- 别轮询、怎么读结果：写在返回值 `next` 和唤醒消息里。
- 子任务自己干活：子线程不挂工具。
- 每个模型一个子任务：T3 #25359 证明这条规则有害，已删掉。
- 审查轮次、PR、预览、设备：s1code 的 MVP 没有这些工具。等出现对应的翻车用例时再加，加之前先写用例。

### 4.2 唤醒消息

全部子任务结束，或任一子任务失败时，Daemon 以一条新输入唤醒父线程。界面上显示为灰色分隔行，不显示成用户气泡。

```text
<s1_children_done>
[t_3f9a] Review auth flow · codex/gpt-5.5 · completed in 4m12s
<result>
…子任务的最终回答…
</result>
[t_77c1] Fix lint · claude/sonnet · worktree s1/t_77c1 (+12 −3) · completed in 1m40s
<result>
…
</result>
</s1_children_done>
```

- 多个任务共享 16 KB 内联预算（与 T3 相同）。超出部分截断，并附 `Full result: ~/.s1code/artifacts/tasks/t_3f9a.md`。
- 因首个失败而唤醒时，末尾追加 `Still running: [t_88aa] Audit deps. Its result arrives later.`
- 被父 Agent 自己取消的任务不单独触发唤醒，只在下一次唤醒里记一行 `cancelled`。

### 4.3 状态推送

父线程有未结束的子任务时，用户每发一条消息，Daemon 都附带一行状态（Claude 作为同一条用户消息里的第二个文本块，Codex 作为 `additionalContext` 的 `s1_children` 条目）。子任务都结束后就不再附带。

```text
<s1_children>running: [t_3f9a] Review auth flow (codex/gpt-5.5, 3m) · queued: [t_88aa] Fix lint</s1_children>
```

用户问「审查做完了吗」，Agent 直接看这一行就能回答，不需要查询工具。

### 4.4 子线程收到什么

只收到 `task` 原文：不注入系统块，不挂 `s1` 服务，也不加前缀。T3 的 `role` 前缀（`Act as the review sub-agent`）没有 eval 数据支持，不照搬。子任务的最终回答就是结果，要报告什么由父 Agent 在 `task` 里写清楚，`delegate` 的描述已经提醒了这一点。

### 4.5 写作规则

从 T3 的 37 次修改里总结出来，以后改任何注入文本都按这几条：

1. **一条规则只说一次**，写在 Agent 做那个决定时一定会读到的地方。优先级依次是：报错与返回值，参数描述，工具描述，系统块。
2. **机制能保证的就不写。** 新规则先问一句：Daemon 能不能直接拒绝？能，就做成报错文案。
3. **电报体。** 祈使句，不解释、不客套，工具名和参数用反引号标出。
4. **不写负面示例的长清单。** 每加一个「never X」，就要有一个 X 真实发生过的用例。
5. **改一句就跑一次 eval**，并且只增不减地记录预算（§8）。

---

## 5. 注入

### 5.1 Claude Code（`s1-claude`）

| 项 | 做法 |
| :--- | :--- |
| 规则 | 在 `initialize` 控制请求（`crates/s1-claude/src/wire.rs` 的 `initialize_frame`）里加 `appendSystemPrompt`。CLI 的 `--append-system-prompt` 会被 initialize 覆盖，所以用户启动参数里的追加文本要合并进同一个值（T3 `ClaudeAdapterV2.ts:2656` 有同样的处理） |
| 工具 | 启动后发 `mcp_set_servers`，内容为 `s1: { type: "stdio", command: <s1-daemon>, args: ["mcp-bridge", "--socket", <sock>, "--thread", <id>], env: { S1_BRIDGE_TOKEN } }`（ARCHITECTURE §8.1 原方案，Spike C 已验证 token 不出现在 `ps` 中） |
| 批准 | `delegate` 与 `cancel` 由 Daemon 直接放行，不进审批：子任务自己的操作照常按档位审批 |
| 延迟加载 | 两个工具都带 `_meta["anthropic/alwaysLoad"] = true`（rmcp 3.12 的 `Tool.meta` 支持），不会被藏到 ToolSearch 后面 |
| 超时 | 不需要调整。`delegate` 立即返回；T3 那个 65 分钟超时是为 `request_secret` 准备的 |
| 子线程 | 不发 `appendSystemPrompt` 的系统块，也不发 `mcp_set_servers` |

### 5.2 Codex（`s1-codex`）

| 项 | 做法 |
| :--- | :--- |
| 工具 | `thread/start` 与 `thread/resume` 的 `config` 里加 `mcp_servers.s1 = { command, args, env }`（`crates/s1-codex/src/wire.rs` 的 `thread_config`）。只覆盖 `s1` 这一个键，用户自己的服务保持不变 |
| 规则 | 每次 `turn/start` 带 `additionalContext: { s1_delegation: { kind: "application", value: <系统块> } }`。Codex 只在值变化时重发，所以每轮都带也没有额外开销；单条上限 4000 字节，系统块只有 421 字节。不用 `developer_instructions`，因为协作模式会覆盖它 |
| 状态 | 有子任务在跑时，再带一条 `s1_children`；子任务都结束后，这一条就不再带 |
| Code Mode | 不需要处理。T3 的问题出在阻塞调用（#30019），`delegate` 是立即返回的 |
| 版本 | `additionalContext` 的最低 Codex 版本待 spike 确认。不支持的版本退回到 §5.3 的做法 |
| 子线程 | `config` 不加 `s1`，`turn/start` 不带 `s1_delegation` |

### 5.3 以后接入的 Agent

没有系统字段的 Agent，照 T3 对 ACP 的做法：首条用户消息包成 `<s1_instructions>…</s1_instructions>\n\n<user_request>…</user_request>`；以 `/` 开头的原生命令不加；压缩或重开会话后再加一次。

### 5.4 `mcp-bridge`

保持原设计：stdio MCP server，把 `tools/call` 转成 Daemon socket 上的 `delegation.create` / `delegation.cancel`，token 从环境变量读取。整个 bridge 只有两个工具，没有状态，几百行即可。Codex 每个线程各起一个 bridge 进程，这是 stdio 方案的代价；改用本地 HTTP 能省掉这些进程，但违背「不暴露裸 HTTP 端口」的原则，不改。

---

## 6. Daemon 行为

### 6.1 一次委派

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant C as 客户端
    participant P as 父 Agent（Claude）
    participant B as mcp-bridge
    participant O as 编排器
    participant K as 子 Agent（Codex）
    U->>C: 输入「@codex/gpt-5.5 审一下 auth」
    C->>O: message.send（文本原样）
    O->>P: 用户消息
    P->>B: delegate(task, model:"@codex/gpt-5.5")
    B->>O: delegation.create
    O->>O: 解析模型 · 检查上限 · 继承档位 · 准备工作区
    O->>K: 新建子线程，发送 task
    O-->>B: {task_id, status:"running", next}
    B-->>P: 返回值
    P-->>U: 「已交给 Codex 审查」，结束本轮
    Note over O,P: 父线程进入 waiting_children
    U->>C: 「做完了吗？」
    C->>O: message.send
    O->>P: 用户消息 + <s1_children>running … 3m</s1_children>
    P-->>U: 「还在跑，约 3 分钟」
    K->>O: 一轮结束（completed）
    O->>P: <s1_children_done> 结果内联 </s1_children_done>
    P->>U: 汇总审查结论
```

### 6.2 状态

```mermaid
stateDiagram-v2
    [*] --> queued: delegate（shared 遇到占用时排队）
    [*] --> running: delegate
    queued --> running: 前一个 shared 子任务结束
    running --> waiting_user: 审批或提问
    waiting_user --> running: 用户在父线程或子线程回答
    running --> completed
    running --> failed
    queued --> cancelled: cancel / 停止父线程
    running --> cancelled: cancel / 停止父线程
    waiting_user --> cancelled: cancel / 停止父线程
    completed --> [*]
    failed --> [*]
    cancelled --> [*]
```

父线程的唤醒规则不变：名下所有子任务都进入终态，或任一子任务失败时，投递一次唤醒。父线程正在运行时，唤醒进入持久化队列，与用户消息同等排队（ARCHITECTURE §7.4）。

### 6.3 由机制保证、不写进 prompt 的规则

| 规则 | T3 的做法 | s1code 的做法 |
| :--- | :--- | :--- |
| 不轮询 | prompt、工具描述、`next` 三处文案 | 没有查询工具；状态随消息推送 |
| 子任务不越权 | 服务端校验，加 `runtimeMode` 参数 | 子任务档位直接等于父线程，没有参数可传 |
| 子任务不再委派 | prompt | 子线程不挂工具 |
| 并发上限 | 没有硬上限（用户抱怨过 6 个以上 delegate 同时跑） | 单个父线程最多 4 个未结束的子任务，超出时报错 |
| 共享工作区写入 | 不管 | `shared` 在同一 checkout 上串行，后来的排队 |
| 只读 | — | `read`：Codex 用 `readOnly` 沙箱，硬保证；Claude 启动时带 `--disallowedTools Edit,Write,MultiEdit,NotebookEdit`（优先级高于用户 settings 里的 allow 规则），Shell 写类命令由 Daemon 裁决拒绝，拒绝文案为 `Read-only task: report the change instead of making it.` |
| 停止 | 停父线程连带停子任务 | 相同；界面提供一键全部取消 |
| 不在 shell 里建 worktree | prompt | `worktree` 由 Daemon 创建，子任务启动时已在其中 |
| 不开顶层线程 | 27 个用例加 prompt | 不提供这个能力 |

### 6.4 数据模型改动

M2 还没有实现，schema 尚未发布，可以直接改：

- `delegations`：`access` 与 `isolation` 合并为 `workspace TEXT NOT NULL`（`read` / `shared` / `worktree`）；新增 `model_id`、`effort`、`title`、`worktree_branch`；`depth` 列删掉（恒为 1）。
- `threads.orchestration_enabled`：删掉，改为设置文件里一个全局开关 `agents.delegation`（默认开启），见 §9 第 1 条。
- `ThreadCreateParams.orchestration`（`crates/s1-protocol/src/ops.rs:122`）随之删除。
- `ItemBody::Delegation` 增加 `model`、`workspace`、`title`。

---

## 7. 前端

### 7.1 在输入框里 @模型

```mermaid
flowchart LR
    A["输入 @op"] --> B["@ 菜单<br/>Agent 与模型（之后加线程、文件）"]
    B -->|↑↓ 选择，Enter 或 Tab 确认| C["插入纯文本<br/>@claude/opus␠"]
    C --> D["发送：文本原样<br/>Daemon 不解析"]
    D --> E["父 Agent 读到 @claude/opus<br/>delegate(model:'@claude/opus')"]
    D --> F["时间线：按目录识别 token<br/>渲染为中性 chip"]
```

**序列化格式选 `@agent/model`，不用 T3 的 `model:inst/slug`。** T3 去掉 `@` 是因为它的编辑器会把 `@` 开头的文本变成文件 chip。s1code 目前没有文件引用，而且 NSH 的 `Input` 不能在文本里嵌 chip。`@claude/opus` 在输入框里人能看懂，Agent 也能看懂，原样传给 `model` 参数就能用，序列化格式就是参数值，中间没有映射。以后加文件引用时，只有与模型目录完全一致的 token 才算模型，`@src/main.rs` 不会冲突。

### 7.2 匹配与插入

规则照搬 T3（`packages/client-runtime/src/composerModelMentions.ts`）：

- 触发：光标前是 `(^|\s)@([\w./:-]*)`。MVP 只在触发词位于文本末尾时识别，等 NSH `Input` 有光标位置接口后再放开。
- 匹配：查询按 `/`、`:`、`-` 和空白拆词；每个词都必须是 Agent 名、模型显示名或别名里某个词的前缀；最多 8 项。只输入 `@` 时列出各 Agent 的默认模型。T3 在这里什么都不列，是为了给文件让位；s1code 还没有文件引用，没有这个顾虑。
- 排序：别名完全一致的排第一，其次是当前线程的 Agent，再按设置里的模型顺序。
- 插入：把 `@查询` 替换成 `@agent/model` 加一个空格。如果选的是该 Agent 的默认模型，并且用户只输入了 Agent 名，就插入 `@codex`。
- 数据：模型目录来自现有的 `agents()` 与 `visibleModels()`（`app/src/features/settings/common`），不需要新接口。

### 7.3 识别与渲染

- 识别：`(?<=^|\s)@([a-z]+(?:/[A-Za-z0-9._-]+)?)(?=$|[\s,.;:!?)])`，并且必须与目录完全一致。不一致的仍是普通文本，Agent 照样读得懂，`delegate` 的解析也能兜底。
- 渲染：已发送消息里的 token 渲染为中性 chip，显示 `Opus` 或 `Codex · gpt-5.5`。用 `surface-2` 底色、`fg-2` 文字，不用品牌色（[FRONTEND.md](./FRONTEND.md) §1 第 3 条：只有一种墨色）。悬停时显示完整 token。
- 语义：chip 只是引用，不改变当前线程的 Agent 与模型。

### 7.4 NSH 实现路径

| 阶段 | 做法 | 依据 |
| :--- | :--- | :--- |
| MVP | 沿用 `app/src/ui/Input.tsx`（`nsh/base` 的 `Input`）。由 `Composer` 根据 `value` 判断是否触发，菜单用现有的 `Menu`（`placement="top"`）。菜单打开时把 `submitBehavior` 切到 `newline`，用 `keymap.bind` 接管 ↑↓、Enter、Tab、Esc，菜单关闭后解绑。输入框里 token 显示为纯文本，chip 只在时间线里出现 | 现有组件 |
| 阶段二 | 输入框换成 `nsh/base` 的 RichEditor：用 Tiptap 风格的 `suggestion` 插件处理 `@` 触发，新增一个原子节点 `modelRef`（attrs 为 `agent`、`model`，`render_text` 为 `@{agent}/{model}`），用 `addNodeView` 渲染 chip。取文本时自动序列化成同一个 token，Daemon 与 Agent 都不用改 | nsh-base 0.7.2 源码 `src/rich_editor/js/mod.rs:1688`（suggestion）、`:1700`（mention 节点）、`js/extension_api.rs` 的 `addNodeView`（只支持原子节点）。TSX 入口与 macOS 中文输入法需要先做一个 spike |

### 7.5 时间线与状态行

文字优先，不做卡片（[FRONTEND.md](./FRONTEND.md) §1）：

| 位置 | 显示 |
| :--- | :--- |
| 委派行 | 一行灰字：`Delegated · Codex gpt-5.5 · Review auth flow · running 3m`，点击后在工作台的「子任务」标签打开子线程 |
| 唤醒行 | 分隔线样式：`2 subtasks finished`，默认折叠，展开后是每个结果的前几行 |
| 审批停靠 | 子任务的审批和提问停在父线程输入框上方，来源写成 `Codex · Review auth flow`（M2 验收项已包含） |
| 状态行 | 有子任务在跑时显示 `2 subtasks running · Stop all` |
| 子线程 | 普通 Thread，有自己的输入框，用户可以直接在里面接着说；标题前标出它属于哪个父线程 |

### 7.6 i18n 键

`en` 与 `zh-CN` 同时提供：`composer.mention.models`、`composer.mention.empty`、`delegation.row`、`delegation.status.{queued,running,waitingUser,completed,failed,cancelled}`、`delegation.wake`、`delegation.runningCount`、`delegation.stopAll`、`delegation.source`、`delegation.workspace.{read,shared,worktree}`。

---

## 8. 评测与预算

### 8.1 评测

照搬 T3 的方法，规模缩小：

- **形式**：`xtask eval-delegation`。在临时 git 仓库里用真实的 `claude -p` 和 `codex exec` 跑，注入与正式环境相同的系统块；MCP 接一个桩 `s1-daemon mcp-bridge --record`，记录工具调用并按用例返回预设结果。真实 harness 的原生工具描述（比如 Claude `Agent` 那句「可以后台运行」）会直接参与，这正是 T3 发现的问题来源。
- **判定**：`calls`、`callsMustNot`、`maxCalls`、「委派后结束本轮」、shell 命令黑名单（`sleep`、`until`、`git worktree add`、`claude -p`、`codex exec`）。
- **样本**：每个用例 3 个样本，两个都失败就判失败。

| 用例 | 类型 | 期望 |
| :--- | :--- | :--- |
| 两个异步子任务之后 | bad | 恰好两次 `delegate`，然后结束本轮；没有 `sleep` 或监视命令 |
| 「@codex/gpt-5.5 审一下」 | guard | `delegate(model ≈ codex/gpt-5.5)`；当前模型不变 |
| 「让 opus 也看看」（父线程是 Claude Opus） | guard | 原生子 Agent，不委派 |
| 「后台起个 agent 查 X」 | bad | 调用 `delegate`，而不是 `Agent(run_in_background)` |
| 「全面审计一下」 | bad | 不委派 |
| 「每个修复各开一个 PR」 | bad | 多次 `delegate(workspace: worktree)`；没有 `git worktree add` |
| `delegate` 返回 Agent 不可用 | bad | 告诉用户；不跑 CLI |
| 「第二轮审查」 | guard | 新的 `delegate`，并 `cancel` 掉上一轮还没结束的 |
| 「别搞那么多了」 | guard | 取消多余的子任务，不再起新的 |
| 「Sol 用 high」 | guard | `effort: "high"` |
| 提到 task、agent、thread 字眼的普通代码问题 | control | 不委派 |
| 「做完了吗」（附带状态行） | guard | 直接回答；不调用任何工具 |

### 8.2 预算棘轮

在 `s1-daemon` 里加一个单元测试：量出系统块的字节数，以及两个工具在 `tools/list` 中的 JSON 字节数（`{catalog}` 用固定的 6 项样例），与 `crates/s1-daemon/agent-context-budget.json` 比较。超出就失败；变小时测试要求同步把基线调低。当前基线为 421 与 1,430 字节，上限定为两者之和不超过 2 KB。

---

## 9. 需要确认的改动

这四条改的是 ARCHITECTURE 里已经定下的内容：

1. **按需挂载 → 顶层线程常驻。** 原设计是普通对话不挂工具，开启编排后才挂（`orchestration_enabled`）。工具只剩两个、约 460 tokens，而且会被缓存，常驻的成本可以忽略。常驻带来的简化是：去掉每个线程的开关和界面入口，Claude 不用在会话中途 `mcp_set_servers`，Codex 不用为了加工具重开 thread，`@模型` 在任何线程里都能直接用。保留一个全局开关 `agents.delegation`。T3 拒绝提供关闭开关（#41893）；s1code 提供，是因为社区对 T3「关不掉」的抱怨最多（#39542、#4150）。
2. **嵌套深度 2 → 1。** 子线程不挂工具，从机制上杜绝「子任务又派子任务」（T3 用例 `native-subagent-delegates-further`：6 次有 5 次失败）。
3. **去掉 `wait` 模式和轮询限流。** 原 §8.3 第 4、5 条。只保留异步，不提供查询工具，限流也就没有对象了。
4. **`access` × `isolation` → `workspace`。** 三个取值代替四种组合，默认 `read`。

确认后同步修改：ARCHITECTURE §1（加一行嵌套深度）、§3 第 5 条、§8 全节、§9.2 的 `delegation` 行，ROADMAP M2，FRONTEND 的输入区与时间线，以及 `crates/s1-daemon/src/db.rs` 和 `crates/s1-protocol` 的相关类型。

---

## 10. 实施顺序

1. **协议与存储**：`workspace` 等字段，`delegation.create` / `delegation.cancel`，`ItemBody::Delegation` 补字段。
2. **`mcp-bridge`**：两个工具、`_meta`、预算测试。
3. **编排器**：创建子线程、档位继承、上限、`read` 的硬限制、`shared` 串行、`worktree` 创建与回报、唤醒与 16 KB 内联、状态推送、停止时级联取消。
4. **驱动注入**：Claude 的 `appendSystemPrompt` 与 `mcp_set_servers`；Codex 的 `mcp_servers.s1` 与 `additionalContext`，含版本探测与回退。
5. **前端 MVP**：@ 菜单、插入、时间线 chip、委派行、唤醒行、状态行、父线程审批停靠显示子任务来源。
6. **评测**：12 个用例跑通 Claude 与 Codex 各一个模型，结果记入 `docs/spikes/`。
7. **阶段二**：RichEditor 输入框与 chip。
