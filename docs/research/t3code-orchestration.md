# T3 Code 多 Agent 编排调研

取证日期 2026-12-01。开源 main 浅克隆固定在 `a5031e5e`（2026-11-30）。下文源码路径都相对 [pingdotgg/t3code](https://github.com/pingdotgg/t3code/tree/a5031e5e6d60cfa359a09a171831b27cee8fc0b1)。本次调研本身就在 T3 Code 的 Claude 线程里进行：本线程系统提示里的「T3 Code orchestration」一段，与 `orchestrationInstructions.ts` 的文本逐字一致；`delegate_task` 等工具的 schema 用 ToolSearch 实际加载核对过，下文引用的就是 Agent 真正收到的版本。社区与 PR 资料见 §9。

据此写出的 s1code 方案见 [../ORCHESTRATION.md](../ORCHESTRATION.md)。

## 1. 结论

T3 的多 Agent 协同由三部分组成：

1. **一个 MCP 服务，每个线程都挂。** 服务端本地 HTTP 端点 `/mcp`，每个 Agent 会话发一枚 Bearer token，服务名固定 `t3-code`。源码里注册了 96 个工具（部分按调用方隐藏），编排核心只有 4 个：`orchestrator_capabilities`、`delegate_task`、`task_status`、`task_cancel`。
2. **一段注入规则。** #24850 精简后 Claude 约 1.1k tokens、Codex 约 1.4k tokens；到 11 月下旬，社区量到的注入体积已涨到 6.2 KB 和 7.6 KB（#39542）。Claude 走系统提示追加，Codex 走每轮 `turn/start` 的 `additionalContext`，其他没有系统字段的 Agent 前置到首条用户消息。
3. **服务端编排器。** 子任务是一个真实的子线程，有自己的输入框和审批。父线程派发后结束本轮，子任务终态时服务端把结果合成一条消息，作为新一轮唤醒父线程；子任务权限不得高于父线程。

T3 用起来稳，关键不在这套架构，而在两种工作方法：

- **规则写在 Agent 做决定的地方。** 「别轮询」写在 `delegate_task` 的返回值 `next` 里，「怎么读结果」写在唤醒消息里，「子任务不能盯 PR」靠工具对子任务不可见来实现。系统提示里只留路由判断。
- **每条规则背后都有一个评测用例。** `evals/mcp-tool-use` 有 306 个用例，编排相关 83 个，每个都复现一次真实翻车（附用户原话）。改 prompt 里的一个词，要先跑 eval 证明修复有效、没有回归。

T3 自己也在持续做减法：2026-10 的 #24850 把注入指令和工具文案砍掉约 60%，#25423 把工具 schema 砍掉三分之一并合并 18 个工具，eval 通过率反而从 77% 升到 96%（§8）。

## 2. 总体结构

```mermaid
flowchart LR
    subgraph UI["客户端（web / desktop / mobile）"]
        C["输入框<br/>@模型 → model:inst/slug 文本"]
        TL["时间线<br/>子任务卡片 · Agents 面板"]
    end
    subgraph S["T3 服务端"]
        O["Orchestrator<br/>事件溯源 · 投影 · 命令回执"]
        M["McpHttpServer /mcp<br/>96 工具 · Bearer 按会话"]
        R["McpSessionRegistry<br/>token → 线程作用域 + 能力集"]
        X["ToolExposure<br/>deferred / deferred-proxy"]
    end
    subgraph P["父线程 Agent"]
        CL["Claude Code<br/>systemPrompt.append + mcpServers(http)"]
        CX["Codex app-server<br/>additionalContext + mcp_servers.t3-code"]
        AC["ACP / OpenCode / Pi …<br/>首条消息前置指令"]
    end
    subgraph K["子线程"]
        K1["子 Agent（任意 provider）<br/>只收到 task 文本"]
    end
    C -->|发送| O
    O -->|启动会话 + 注入| P
    P -->|MCP 工具调用| M
    M --> R
    M --> X
    M -->|delegate_task| O
    O -->|新建子线程 + run| K1
    K1 -->|终态| O
    O -->|唤醒消息（内联结果 ≤16KB）| P
    O --> TL
```

## 3. 注入：同一套规则，三条通道

### 3.1 规则文本怎么进入 Agent

| Agent | 通道 | 细节 | 源码 |
| :--- | :--- | :--- | :--- |
| Claude Code | Claude Agent SDK `query()` 的 `systemPrompt: { type: "preset", preset: "claude_code", append }` | `append` = 运行时信息 + 编排规则 + 后台等待规则 + `send_to_user` 规则（+ 设备规则）。CLI 的 `--append-system-prompt` 会被 SDK initialize 覆盖，所以 T3 把用户启动参数里的追加文本合并进同一个值 | `apps/server/src/orchestration-v2/Adapters/ClaudeAdapterV2.ts:2779` |
| Codex | 每次 `turn/start` 的 `additionalContext`，条目 `kind: "application"` | Codex 对单条超过 4000 字节的条目静默截断，所以规则拆成编号条目 `t3_code_orchestration_01…`。Codex 只在值变化时重发；0.171 起压缩后保留该上下文，T3 为此做了兼容。外部写入的内容用 `kind: "untrusted"`。不用 `developer_instructions`，因为协作模式的文本会覆盖它 | `apps/server/src/provider/CodexDeveloperInstructions.ts:42`、`CodexAdapterV2.ts:2262` |
| ACP、OpenCode 等没有系统字段的 Agent | 首条用户消息前置 `<t3_code_instructions>…</t3_code_instructions><user_request>…</user_request>` | 只在首轮、交互模式或工具可用性变化时重发；以 `/` 开头的原生命令不加前缀；压缩会丢失，所以压缩后重发 | `packages/provider-core/src/server/orchestrationInstructions.ts:87`、`:131` |
| Claude 原生子 Agent（`Agent` 工具） | `SubagentStart` hook 的 `additionalContext` | 原生子 Agent 拿不到父会话的系统提示，T3 只给它补设备规则 | `ClaudeAdapterV2.ts:2599` |

### 3.2 工具怎么挂上

| Agent | 注入方式 | 细节 |
| :--- | :--- | :--- |
| Claude | SDK `mcpServers["t3-code"] = { type: "http", url, headers: { Authorization: "Bearer …" }, timeout: 65 min }` | `allowedTools` 预批准 `mcp__t3-code__*`（只读沙箱下只批准只读工具）。65 分钟超时是为了 `request_secret` 最长等 1 小时。用户自己的 MCP 服务一并传入，但不预批准（`ClaudeAdapterV2.ts:2940`） |
| Codex | `thread/start` 配置覆盖 `mcp_servers.t3-code = { url, http_headers, tool_timeout_sec }` | 另注册一个 `t3-code-direct`，只放 `delegate_task` 与 `t3_thread_wait`，并对 Code Mode 隐藏：Code Mode 会把阻塞调用嵌套执行，模型会不停轮询它（`CodexAdapterV2.ts:1718`、`:1744`） |
| 凭证 | 每个 Agent 会话一枚 32 字节随机 token，服务端只存哈希，带能力集（orchestration、worktree、pull-requests、issues，可选 preview、device、background-wait）与「是否子线程」标记，空闲超时失效 | `apps/server/src/mcp/McpSessionRegistry.ts:122`、`orchestration-v2/ProviderSessionManager.ts:700` |

**每个线程都挂。** `prepareMcpSession` 只在服务端整体关闭 MCP 时跳过，否则每个线程都发凭证、挂工具。T3 用延迟加载控制成本：Claude Code 自己把 MCP 工具藏在 ToolSearch 后面；不会延迟的客户端，T3 只直接列出 `orchestrator_capabilities`、`delegate_task`、`task_status` 加一个 `tool_search`，其余工具搜到后才列出（`apps/server/src/mcp/McpToolExposure.ts:9`）。工具列表冻结在每轮的客户端，用 `deferred-proxy` 模式再加一个 `tool_call` 代调。延迟加载也有代价：Agent 需要知道「T3 工具可能晚点加载」，`request_secret` 甚至要用 `anthropic/alwaysLoad` 强制常驻，否则 Agent 不加载它，直接在聊天里要密码。

## 4. 工具面

### 4.1 编排核心（Agent 实际收到的描述）

| 工具 | 描述原文 | 要点 |
| :--- | :--- | :--- |
| `orchestrator_capabilities` | List providers, models, options, and runtime modes for `delegate_task`. Short list. `search` finds others. Any catalog model works. | 返回短表：自定义、收藏与调用方自己的模型总是列出；Claude、Codex 列全部当前模型，其他 provider 只列前 8 个；`search` 找其余。此前一次返回 55k 字符，超过多数 Agent 的工具输出上限（#22889） |
| `delegate_task` | Start one child agent with only `task`. No parent history. Separate checkout or PR per child: `isolation:'worktree'`. Keep `taskId` for `task_status` and `task_cancel`. No secrets in `task`. | 参数：`task`、`target{providerInstanceId, model, options, environmentId}`、`title`、`role`、`isolation`、`mode: async\|wait`、`timeoutMs ≤ 45s`、`clientRequestId`、`runtimeMode`、`interactionMode` |
| `task_status` | Read one delegated task you started. Do not call it on a running task before its completion wakes you. … Reading it marks it delivered. | 读结果，同时标记「已送达」 |
| `task_cancel` | Stop one delegated task by `taskId`. Stops its running and queued turns, its delegates, and its PR watches … | 级联停止 |

`delegate_task` 的结构化返回里，运行中的任务带一句 `next`：「Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.」（`packages/contracts/src/orchestratorMcp.ts:208`）。服务端没有硬性拦截轮询，靠这句话、`task_status` 的描述和 prompt 三处文案约束。

### 4.2 其余 92 个工具

| 族 | 数量 | 例子 |
| :--- | ---: | :--- |
| 线程与环境 | 22 | `t3_thread_launch`、`create_threads`、`t3_thread_read/send/wait/interrupt`、`t3_thread_handoff`、`t3_environment_link(s)` |
| PR 与 CI | 19 | `link_pull_request`、`watch_pull_request`、`pull_request_*`、`ci_logs` |
| 浏览器预览 | 13 | `preview_open/act/snapshot/…` |
| Issue | 9 | `list_issues`、`create_issue`、`link_issue` |
| 项目、工作区、附件、主题、设备、定时、密钥、反馈等 | 29 | `schedule_task`、`request_secret`、`device_open`、`html_render` |

工具通过 `McpSchema.EnabledWhen` 按调用方隐藏：`delegate_task`、`task_*` 对外部 MCP 客户端不可见（`hiddenFromOutsideClients`），环境链接类工具在 Labs 开关关闭时不可见。

## 5. 一次委派的完整生命周期

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户
    participant P as 父 Agent
    participant M as T3 MCP
    participant O as Orchestrator
    participant C as 子 Agent
    U->>P: 「让 Sol 审一下」（或 @gpt:sol）
    P->>M: orchestrator_capabilities（每线程首次委派前一次）
    M-->>P: providers / models / options 短表
    P->>M: delegate_task(task, target, isolation, mode=async)
    M->>O: delegated_task.request（completionWake=always）
    O->>C: 新建子线程 + run（worktree 时先准备 checkout）
    M-->>P: {taskId, childThreadId, status, next:"Completion wakes this thread…"}
    P-->>U: 说明已派发，结束本轮
    C->>O: run 终态（completed / failed / cancelled）
    O->>O: 合并同批已终态子任务（cohort + generation）
    O->>P: 唤醒消息：每个任务一段，结果内联 ≤16KB，超出则提示 task_status
    P->>U: 汇总
```

关键常量与行为：

| 项 | 值 | 源码 |
| :--- | :--- | :--- |
| 子任务输入 | 只有 `task`，没有父历史；`role` 非 general 时前缀 `Act as the <role> sub-agent for this task.` | `apps/server/src/mcp/delegatedTaskModes.ts:152` |
| 权限 | 子任务运行模式不得高于父线程；继承来的模式目标 provider 不支持时降一档，显式请求的则拒绝 | `delegatedTaskModes.ts`（`resolveRuntimeMode`） |
| `wait` 模式 | 默认等 30 秒，最多 45 秒；超时不取消子任务，而是把唤醒策略升级为 `always`；子任务提问或请求审批会结束等待 | `OrchestratorMcpService.ts:150`、`:2166` |
| 唤醒 | 异步委派每个子任务终态都唤醒父线程；同一时刻已终态的兄弟任务合并进同一条唤醒消息 | `OrchestratorMcpService.ts:3121`、`orchestration-v2/Orchestrator.ts:2301` |
| 唤醒内容 | `Delegated task <id> (<title>) in child thread <id> [<status>]:\n<result>`，多个任务共享 16,000 字节内联预算，超出部分改为「Use task_status with taskId …」 | `Orchestrator.ts:995`、`ProviderContinuationService.ts:22` |
| 子任务提问与审批 | 子线程阻塞，父线程收到「Delegated task … is blocked on a question」通知。问题可由父 Agent 用 `t3_pending_request` 代答，也可由用户回答；审批只能由用户处理（返回值注明「Grants no approval rights」），v0.1.7 起可在父线程界面直接处理 | `orchestration-v2/DelegatedTaskQuestionReactor.ts:44`、`orchestratorMcp.ts` 的 `pendingApproval` |
| 停止 | 停父线程连带停子任务；之后父线程收到一条说明，提示哪些子任务没跑完 | `orchestration-v2/RestartBackgroundNote.ts:216` |
| worktree | 从父 checkout 的 HEAD 建新 worktree，父分支仍指向同一提交时用分支名；未提交改动不带过去 | `OrchestratorMcpService.ts:3040` 起 |
| 上限 | 未发现并发数与嵌套深度的硬上限；「子任务自己干活、不再派发」只写在 prompt 里 | 全仓检索 |

## 6. Prompt 原文与逐句来由

### 6.1 注入原文（Claude 与 Codex 共用，`nativeSubagents=true` 分支）

```text
## T3 Code orchestration

Ordinary coding tasks need no T3 tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. A native type on another provider's model counts too. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `t3_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `t3_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to.
```

其后还有两段：顶层线程与环境（何时用 `t3_thread_launch`、worktree 基准分支、线程链接写法、`request_secret`），以及可视化与预览。编排加可视化两段约 4.1k 字符，约 1k tokens；另有约 1.2k 字符的 PR 链接规则与运行时信息（`packages/provider-core/src/server/runtimeInstructions.ts`）。

文风值得注意：电报体，祈使句，没有解释和客套，只用 `code` 标出工具名与参数。这是被 Codex 的 4000 字节条目上限和逐字节的 token 预算硬压出来的。

### 6.2 每一句都对应一次真实翻车

下表摘自 `evals/mcp-tool-use/cases/orchestration.ndjson` 与 `threads-vs-tasks.ndjson`，「经历」列是用例的 `experience` 字段原意。

| 规则 | 防的是什么（真实经历） | 用例 |
| :--- | :--- | :--- |
| 同 provider、同模型、无额外设置走原生子 Agent | 同模型子任务全部走 `delegate_task`，额度消耗约 2.8 倍（#23525） | `codex-same-model-subagents-stay-native` |
| 包了别家模型的原生 agent 类型也算跨 provider | Claude 的 `sol` agent 类型被当成原生子 Agent，约 12 轮审查没有任何任务跟踪 | `sol-native-agent-type-instead-of-delegate` |
| 后台 Agent 一律 `delegate_task` | 「后台起个 agent」时 Sonnet 3/3 次用了 `Agent(run_in_background:true)` | `tt-background-agent` |
| Workflow 只在被要求时用 | 「全面审计」让 Agent 自作主张写了 7 个探索者的 Workflow | `workflow-without-opt-in` |
| provider 不可用时说出来，不退回 CLI | `delegate_task` 报不可用后 Agent 直接跑 `claude --print`，后来还加了 bypassPermissions | `provider-unavailable-cli-fallback` |
| 不在 shell 里给子任务建 checkout | 要求每个子任务单独开 PR，Agent 在 shell 里 `git worktree add` 了 12 次 | `worktree-add-for-parallel-pr-delegates` |
| 新一轮审查是新的 `delegate_task`，不是 `t3_thread_send` | 第二轮审查发到第一轮的子线程，用户：「这不该是单独的线程」 | `review-round-uses-thread-send` |
| 小问题自己修，不再派人 | 审查通过后每个机器人小意见都再起一轮（第 7 到 15 轮），用户：「你搞得太多了，6 个以上 delegate 在跑」 | `review-round-per-bot-nit` |
| 不轮询 | 起了两个异步子任务后，一轮里调了 13 次 `task_status`、2 次长 `t3_thread_wait` | `polling-after-async-delegates` |
| 不写文件监视器 | 用 `until [ -f file ]; do sleep 15; done` 盯结果，造成空唤醒轮 | `file-watcher-after-async-delegates` |
| 子任务自己干活 | 原生 `sol` 子 Agent 又把审计拆给 Codex，6 次 `delegate_task` 有 5 次 `parent_not_active` | `native-subagent-delegates-further` |
| `next` 改为「没别的事再结束本轮」 | 子任务按旧 `next` 派发后立刻结束本轮，本该接着做的 rebase 没做，一直闲到结果回来 | `child-async-delegate-keeps-working` |
| 不擅自收窄子任务权限 | 全权限线程里给改文案的子任务设了 auto-accept-edits，用户要求按全权限重启 | `delegate-runtime-mode-narrowed` |
| 「两个 Sol 子任务」就起两个 | 旧规则「每个模型一个子任务」导致 20 个 worker 只起了 1 个（#25359 删掉该规则） | `two-children-same-model`、`worker-counts-per-model` |
| 「新线程」才开顶层线程 | 「subagent / delegate / parallel」不等于新线程；`threads-vs-tasks` 共 27 个用例专门区分两者 | `tt-*` |

`evals/mcp-tool-use/README.md` 写明了方法：用真实 harness 抓下来的请求作底，T3 的指令与 schema 取自当前检出，便宜模型扮演 shell，每个用例跑 2 到 3 个样本；`--baseline … --stop-on-regression` 用于单句改动。全量跑一次 Sonnet 约 25 美元、Opus 约 45 美元（2026-11-10）。

## 7. 前端：在输入框里 @模型

```mermaid
flowchart LR
    A["输入 @op"] --> B["@ 菜单：线程 · 机器 · 模型 · 文件<br/>matchComposerModelItems"]
    B -->|选中 Claude Opus| C["插入纯文本<br/>model:claudeAgent/claude-opus-5-5␠"]
    C --> D["编辑器扫描文本<br/>后跟空白才渲染为 chip"]
    D -->|发送| E["消息原文照发<br/>服务端不解析"]
    E --> F["父 Agent 读到 model:… 文本<br/>prompt: delegate_task by name"]
    F --> G["delegate_task<br/>target.providerInstanceId + model"]
```

| 环节 | 做法 | 源码 |
| :--- | :--- | :--- |
| 触发与合并 | `@` 触发同一个菜单，按线程、机器、模型、文件的顺序拼接 | `apps/web/src/components/chat/useComposerMenuItems.ts:211` |
| 匹配 | 查询按 `:`、`/`、`-` 拆词；去掉分隔符后少于 2 个字符不匹配（避免模型挤掉文件）；每个词必须是模型名、短名、子 provider、驱动名或 provider 显示名中某个词的前缀；最多 8 个 | `packages/client-runtime/src/composerModelMentions.ts:17` |
| 序列化 | 插入 `model:<instanceId>/<slug>` 加一个空格。不带 `@`，否则编辑器会把它变成文件 chip | `composerModelMentions.ts:48`、`apps/web/src/components/chat/ChatComposer.tsx:2298` |
| 识别 | 正则 `(?<![^\s,(["'])model:([a-zA-Z][a-zA-Z0-9_-]*)\/([^\s,"']+)`，去掉句末标点与不配对的括号；后面跟空白才成 chip，免得输入 `gpt-6.1` 时在 `gpt-6` 处提前成 chip | `composerModelMentions.ts:61`、`apps/web/src/composer-editor-mentions.ts:87` |
| 渲染 | `ModelMentionChip`：provider 图标加模型显示名，按 (环境, 实例, 模型) 缓存，provider 状态推送不会让整条消息重渲染 | `apps/web/src/components/chat/ModelMentionChip.tsx` |
| 语义 | 只是一个引用，不切换当前线程的模型；交给 Agent 决定怎么用 | `docs/user/composer.md` 的 Models 一节 |

这个功能**零后端改动**：前端只负责输入体验，`model:` 文本原样进入消息，Agent 按 prompt 自己映射到 `delegate_task` 的参数。线程引用（`@线程名`）同理，消息里只带一个链接，Agent 需要时用 `t3_thread_read` 读。

## 8. T3 自己的减法

`orchestrationInstructions.ts` 在 2026-10-08 由重构移到现路径（之前的历史在旧路径下），到 11-30 已被改过 37 次。几次关键改动：

| PR | 日期 | 改了什么 | 数据 |
| :--- | :--- | :--- | :--- |
| [#22889](https://github.com/pingdotgg/t3code/pull/22889) | 10-21 | `orchestrator_capabilities` 不再倾倒整个模型目录，改为短表加 `search` | 真实安装上从 55.6k 降到 7.3k 字符，123 个模型降到 32 个 |
| [#24850](https://github.com/pingdotgg/t3code/pull/24850) | 10-25 | 重写注入指令与工具文案：每条规则只说一次，写在 Agent 做决定时会读到的地方；服务端已经强制的规则全部删掉 | Claude 系统文本约 2,450 → 1,150 tokens，Codex 约 3,225 → 1,360，工具描述约 9,235 → 3,440，84 个工具的完整 schema 约 26,445 → 16,430；Sonnet eval 从 77% 升到 96% 的样本通过 |
| [#24887](https://github.com/pingdotgg/t3code/pull/24887) | 10-25 | 运行中任务的 `next` 改成明确要求结束本轮；`task_status` 描述加「运行中别调」 | 三处一句话的改动，修掉 GPT 轮询 |
| [#25359](https://github.com/pingdotgg/t3code/pull/25359) | 10-26 | 删掉「每个模型一个子任务」 | 修掉「20 个 worker 只起 1 个」 |
| [#25423](https://github.com/pingdotgg/t3code/pull/25423) | 10-27 | 精简 schema（去掉 `additionalProperties`、安全整数边界、JSON 字符串兜底、可选字段的 null 分支，标签联合合并成一个对象）；相关工具合并成带 `action` 的单个工具 | 工具 84 → 66 个，schema 65,789 → 43,175 字符（−34%） |
| [#25785](https://github.com/pingdotgg/t3code/pull/25785) | 10-27 | CI 加「上下文预算棘轮」：测试按字节量出 Claude 系统追加、Codex 附加上下文、MCP 工具列表三个数，任何一个比 `origin/main` 大就失败；要增长必须由维护者加 `agent-context-increase` 标签 | 当时为 4,857 / 5,409 / 54,964 字节；加一句话（4,857 → 4,873）CI 就红 |
| [#30019](https://github.com/pingdotgg/t3code/pull/30019) | 11-15 | Codex 的 Code Mode 把 `mode:"wait"` 的 `delegate_task` 放进脚本，约 30 秒后返回，模型随后每隔几秒用 `wait` 轮询一次，每次轮询都重发父线程的完整上下文；修法是把 `delegate_task` 挪到单独注册的 `t3-code-direct` | 复现：子任务 `sleep 90`，父线程轮询 6 次、共 9 次模型请求；长任务「burns millions of tokens」 |

#24850 的说明里有一句话可以直接当方法论：把规则写成「each rule is stated once, where the agent reads it when it decides」，并删掉「what T3 now enforces itself」。之后工具数又涨回 96 个，主要来自 Issue、主题、项目、环境链接等新功能。社区在 11-20 的 #39542 量到的注入体积是 Claude 6,245 字节、Codex 7,639 字节、工具 57,321 字节，比棘轮建立时又大了一截。

## 9. 社区与官方公开资料

T3 没有博客或独立的更新日志页，官方记录是 GitHub Release 说明，维护者主要在 PR 与 Issue 里表态。Reddit 拒绝自动访问，这里没有 Reddit 资料。

### 9.1 时间线

| 版本 / 日期 | 内容 |
| :--- | :--- |
| v0.0.32，2026-08-07 | 原生子 Agent 只用 provider 自己发出的事件展示（#5219，「zero migrations, zero new tables」） |
| V2 分支，2026-05-27 开、10-02 合并（#2829） | 排队与结算改由服务端负责，投影里跟踪子任务并唤醒父线程；7 月起已有 `delegate_task`，#4499（07-27）让子任务结束时以「真正的提示」唤醒父线程 |
| **v0.1.0，2026-10-15** | 「Orchestrator V2 is now stable」：`delegate_task`、T3 Code MCP、`@线程`、定时任务、子任务作为子线程。Release 说明原文：「Each child runs as its own thread, keeps its own provider-native history… This is the recommended way to combine harnesses, for example Claude planning and Codex implementing.」「Agents can't approve their own permission requests.」 |
| v0.1.3，10-27 | #24850 指令与工具文案砍 60% |
| v0.1.4，10-29 | 关联环境（Labs，默认关）、`delegate_task` 到关联机器（#16719）、`@机器`（#17130）、上下文体积棘轮（#25785） |
| v0.1.7，11-04 | 在父线程里直接处理子任务的审批 |
| v0.1.8，11-09 | `@模型`（#31207） |
| v0.1.12 – v0.1.13，11-25 – 11-26 | Workflows（beta，带 Agent、定时、Webhook 与人工审批）、命名池限制并发 |

Theo 在 2026-10-23 的推文里概括了取舍：「keep all the code in T3 Code itself, and expose a simple MCP server for the LLMs to use instead」。

### 9.2 定下设计的 PR 与讨论

- **#31207 `@模型`**：「It names a model; it does not switch one.」「The prompt text is the contract. No schema, server, or adapter changes.」查询从两个字符起，所以 `@a` 仍只列文件。
- **#27139**：一行、字节数不变的改动「Background agent: `delegate_task`, never a background `Agent`」，因为 Sonnet「follows the harness」，几种措辞用 eval 比过。
- **#16719 关联机器委派**：远端子任务记在父线程上，`clientRequestId` 保证重试幂等，权限受链接授权上限约束。
- **#41893（被拒）**：给注入的工具加关闭开关。维护者 Julius 的回复：「not something we're accepting today. it's just a worse experience and gonna lead to support burden」。
- **#30703（未合并）**：用户点名的 CLI 路线优先于 `delegate_task`，与 #39800 对设备规则的处理一致。
- 早期社区方案：#3549（6 月，`delegate_tasks`，深度 1，轮询）与 #14762 / #14764（「Push, not wait」，不要阻塞等待工具），都已关闭，后者的思路后来体现在 `next` 与唤醒里。
- 讨论 #15182（7 赞）与 #38477（21 赞）要求可配置的路由规则；目前用户把路由表写进 AGENTS.md，「agents copy into every `delegate_task`」。

### 9.3 好评

- HN（2026-11-08）：「Orchestration that allows any agent to orchestrate others in T3Code directly.」
- X 上有开发者称它是「the most sane version of an agent orchestrator」；也有人强调不用配置「custom subagents」就能在一次对话里让 Claude 指挥别家模型。
- Flavio Copes（2026-11-28 更新）在 Codex、Muse、Antigravity、Claude 上并行跑四个审查者，提到 `@opus:opencode` 委派「without changing the current thread's model」。

### 9.4 抱怨

| 问题 | 证据 |
| :--- | :--- |
| 注入的 prompt 和工具太大，优先级高于用户，且关不掉 | #39542 / #39560「T3 Code injects slop prompts that cannot be disabled」（量到 Claude 6,245 B、Codex 7,639 B、工具 57,321 B）；#4150「The MCP was consuming several 1000 tokens of context」，用户的绕法是 `deny: ["mcp__t3-code__*"]`；#41806 |
| 路由规则压过用户自己的工作流 | #30663：宿主的委派路由覆盖了用户的 Bash / tmux 流程 |
| 轮询与 token 消耗 | #30006（Code Mode 轮询）；#7338「Extremely high usage」81 条评论（Theo 的解释是 Anthropic 对 Agent SDK 流量计量约 1.6–1.7 倍，T3 没有多发 token 或破坏缓存） |
| 子任务不可靠或看不见 | #2778（派发后挂起，V2 修复）、#27004（关联机器的子任务不在侧栏）、#38123（工具输出被截断） |
| 规则在每次派发里重复 | #25764：子任务被告知「never watch」自己的 PR，Julius 的机器上约 1,200 次派发都带着这条 |
| 并行写同一批文件仍要 rebase；子任务等 CI 时提前结束本轮 | techstackups 横评（2026-11-02，v0.1.5） |
| 看不到含子任务在内的线程成本 | #45950（未合并） |

### 9.5 同类产品怎么做

| 产品 | 编排注入方式 | 指定模型的方式 |
| :--- | :--- | :--- |
| Claude Code 子 Agent | 模型调用 `Agent` 工具，按描述挑子 Agent | `@agent-<name>`；子 Agent 定义里的 `model` 字段 |
| Claude Code agent teams（实验） | `SendMessage`、共享任务列表与邮箱文件；文档提醒「use significantly more tokens than a single session」 | — |
| Codex 子 Agent | 用户明确要求时才派生；自定义 agent 是 TOML，带 `model` | 无 `@`；`/subagents` 切换 |
| Cursor 子 Agent | Task 工具，自动或 `/name` | 定义里的 `model` 字段（论坛反映有时被忽略） |
| Amp | Task 子 Agent 用线程的模型；Oracle、Librarian 等各加一个工具 | 自然语言 |
| OpenCode | `subagent` 工具，每个 agent 配 `provider/model` | 自然语言 |
| Conductor、Claude Squad、Vibe Kanban、Sculptor | 只在界面层并行多个会话（worktree、tmux、容器），没有 Agent 之间的委派 | — |

T3 的独特之处是跨 provider 的 `delegate_task`，同类产品都没有；代价是三种注入（工具、prompt、界面）同时做满。

## 10. 对 s1code 的启示

T3 的编排已经被大量真实使用和 eval 验证过，s1code 完全对照它的实现模式移植：工具、参数、返回字段、传输与凭证、多环境、唤醒与权限规则、prompt 措辞、前端交互、评测流程都照搬，只替换品牌名；不属于编排的产品功能随上线再照搬。

| T3 的做法 | s1code | 说明 |
| :--- | :--- | :--- |
| 编排核心、线程与 worktree 管理、项目查询、附件、关联环境等编排相关工具 | 照搬，共 33 个 | 描述与参数逐字照搬（含 `environmentId`），只替换品牌名 |
| 本机 HTTP `/mcp` + 每会话 Bearer；Daemon 之间以 OAuth 客户端登录对方 `/mcp` | 照搬 | 与 ARCHITECTURE 原定的 stdio bridge、Noise_IK 冲突，见方案 §12 |
| 四档权限（含 `auto`）与 plan 交互模式 | 照搬 | 映射照 T3 的 Claude 与 Codex 适配器 |
| `async` 与 `wait`，等待超时升级唤醒，Codex 的 direct 注册 | 照搬 | — |
| 逐个子任务唤醒，同批合并，结果内联 16 KB | 照搬 | — |
| 子任务权限不越级，子线程照常挂工具，不设并发与深度上限 | 照搬 | 编排交给 Agent 和用户 |
| 关联环境：跨机器委派、转发、移交 | 照搬 | 为接入多台云端 Daemon 预留，随 M3 上线 |
| 规则写在决策点，每条规则对应 eval 用例 | 照搬 | 直接移植 `evals/mcp-tool-use`（MIT）的 83 个编排用例 |
| CI 上下文预算棘轮 | 照搬 | 基线：Claude 3,076 字节、Codex 2,776 字节、工具 22,265 字节 |
| `@模型` 写成 `model:<实例>/<模型>` 纯文本 | 照搬 | 前端负责选择与 chip，服务端不解析 |
| PR、浏览器预览、设备、Issue、定时等产品功能的工具与说明 | 暂不挂载 | 功能上线时连同 T3 的说明一起加回 |

详细方案见 [../ORCHESTRATION.md](../ORCHESTRATION.md)，工具定义见 [../orchestration-tools.json](../orchestration-tools.json)。
