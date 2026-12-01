# Spike B：ACP 兼容矩阵

> **日期**：2026-11-30
> **范围**：ROADMAP「Spike B」。用自写的原始 JSON-RPC 客户端驱动本机可装的 ACP 适配器，实测协议行为，并录制可回放的报文 Fixture。
> **配套**：MCP 注入与工具呈现见 [spike-c.md](./spike-c.md)。
> **实验归档**：本文中的 `spikes/acp/` 路径指向 Git 提交 `1563bbc5e06b4489dbea648fcc0fc08727351bdc` 中的实验代码与脱敏录制。

---

## 1. 结论摘要

1. **两家都不走客户端终端。** 客户端声明了 `terminal: true`，36 份录制里 `terminal/*` 调用次数为 0。Claude 在 Claude Code 进程内执行 Bash；Codex 在 Codex App Server 内执行。命令输出只能从 Zed 约定的 `_meta.terminal_info / terminal_output(_delta) / terminal_exit` 扩展里拿到。ARCHITECTURE §10.2 设想的「`terminal/create` 硬关口」在这两个 Agent 上不会触发。
2. **会话初始模式都是「由 Agent 自己决定是否询问」。** Claude 是 `auto`，Codex 是 `agent`（Auto review）。Daemon 必须在 `session/new` 之后显式 `session/set_mode`，否则拿不到权限请求。
3. **三档权限只能部分对齐。** Claude 的 `default` / `acceptEdits` / `bypassPermissions` 与三档基本一一对应。Codex 没有「每条命令都询问」的预设：`read-only` 让命令在只读沙箱里直接执行、写操作才询问；`workspace-write` 连工作区内的命令也不询问。
4. **`allow_always` 的作用域各家不同，且部分会落盘。** Claude 对 Shell 命令的 `allow-with-updates` 写入 `<cwd>/.claude/settings.local.json`；对编辑则只在本会话内生效。Codex 同时给出 `allow_session`（本会话）和 `allow_always` / `accept_execpolicy_amendment`（持久）两种选项，它们的 `kind` 都是 `allow_always`，只能靠 `optionId` 区分。
5. **tool_call 的形态差异大，归一化必须是逐 Agent 的增量状态机。** Claude 先发 `rawInput: {}`、标题笼统的骨架，再分多次补全，状态从不经过 `in_progress`。Codex 一上来就是 `in_progress`，编辑与 MCP 调用不带 `name`，删除被报告为 `kind: edit` 加 `diff._meta.kind: "delete"`。
6. **Codex 的「code mode」会让命令对 ACP 完全不可见。** 一次实测中，模型通过自定义 `exec` 工具（在 V8 里写 JS 调 `tools.exec_command`）执行了 `rm scratch.txt`。客户端既没收到 `tool_call` 也没收到权限请求，只能从 Codex 自己的 rollout 日志里看到。
7. `session/load`、`session/cancel`、`session/set_mode` 两家都可用；ACP v2 两家也都能协商，但 v2 已删除 `terminal/*`、`fs/*`、`session/set_mode`、`session/load`。

---

## 2. 测试环境与方法

### 2.1 适配器选型

| Agent | npm 包（本次采用） | 版本 | 底层 CLI | 备注 |
| :--- | :--- | :--- | :--- | :--- |
| Claude | `@agentclientprotocol/claude-agent-acp` | 0.113.0 | 随包的 Claude Code 2.1.331（`@anthropic-ai/claude-agent-sdk-darwin-arm64`） | `@zed-industries/claude-code-acp` 0.16.2 已在 npm 标记 deprecated，提示迁移到本包 |
| Codex | `@agentclientprotocol/codex-acp` | 2.12.1 | 随包的 codex-cli 0.172.0（`@openai/codex-darwin-arm64`） | `@zed-industries/codex-acp` 0.16.0 已 deprecated，提示迁移到本包 |

实验时，两个适配器都装在 `spikes/acp/node_modules`，复用本机已登录的账号（Claude 走 Keychain，Codex 走 `~/.codex/auth.json`）。gemini 与 opencode 未安装，未测。

### 2.2 驱动

- `spikes/acp/driver/acp-client.mjs`：逐行读写原始 JSON-RPC，按收发顺序把每一帧原样写入 `.raw/<agent>-<scenario>.jsonl`。
- 客户端能力声明：`{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":true}`。`execute-termmeta` 场景额外加 `"_meta":{"terminal_output":true}`。
- 客户端实现了 `terminal/create`、`terminal/output`、`terminal/wait_for_exit`、`terminal/kill`、`terminal/release`（子进程执行、按字节上限从头截断）。`fs/*` 回 `-32601`。
- `session/request_permission` 按场景策略作答：`allow_once`、`reject_once`、`allow_always`，或挂起后由取消流程回 `cancelled`。
- 每个场景开始前用 `driver/reset-sandbox.sh` 从 `sandbox-template/` 重建一次性沙盒仓库（`sandbox/<agent>/`，独立 `git init`）。沙盒是一个极小的 JS 项目：`src/math.js`（`mul` 故意写错）、`test/math.test.js`（`node --test`，1 个失败）、`NOTES.md`（两个 TODO）、`scratch.txt`（供删除）。
- 成本控制：Claude 用 `session/set_config_option` 切到 `model=sonnet`、`effort=low`；Codex 用默认模型 `gpt-6.2-sol`、`reasoning_effort=low`。每个场景只发 1 条提示词。

### 2.3 对本机用户配置的隔离

两个适配器默认都会继承本机用户配置，实测会污染行为（详见 §3.7）：

- Claude：适配器把 SDK 的 `settingSources` 固定为 `["user","project","local"]`。本机 `~/.claude` 的 PreToolUse hook 把 `grep` 改写成 `rtk grep`，导致本该免询问的只读命令触发了权限请求。录制时在 `session/new` / `session/load` 的 `_meta.claudeCode.options.settingSources` 传 `[]` 关闭。适配器会把 `_meta.claudeCode.options` 合并进 SDK 选项。
- Codex：`~/.codex/hooks.json` 同样有改写命令的 hook。录制时用环境变量 `CODEX_CONFIG={"features":{"codex_hooks":false}}` 关闭。`~/.codex/AGENTS.md` 无法在不动凭据的前提下屏蔽：另设 `CODEX_HOME` 意味着要软链 `auth.json`，而 token 刷新可能顶掉用户本机的登录。因此在 Codex 的提示词末尾追加了一句 `Run plain shell commands; do not use the rtk wrapper.`。部分 Fixture 里仍能看到 Codex 去读 `~/.codex/RTK.md`（已替换为 `/home/user/.codex/RTK.md`）。

### 2.4 场景

| 场景 | 档位 | 权限作答 | 目的 |
| :--- | :--- | :--- | :--- |
| `discover` | — | — | `initialize` + `session/new`，记录能力、modes、configOptions |
| `init-v2` | — | — | 以 `protocolVersion: 2` 握手，观察 v2 协商 |
| `read-search` | approval | 允许一次 | 读文件、搜索 |
| `load` | — | — | 新进程里 `session/load` 上一场景的会话，再问一句 |
| `edit-create` | approval | 允许一次 | 编辑 + 新建文件 |
| `edit-patch` | approval | 允许一次 | 仅 Codex：明确要求用 `apply_patch` 编辑 |
| `patch-create-delete` | acceptEdits | 允许一次 | 仅 Codex：`apply_patch` 新建 + 删除 |
| `execute` / `execute-termmeta` | approval | 允许一次 | 跑测试；后者声明 `_meta.terminal_output` |
| `execute-allow-always` | approval | 总是允许 | 仅 Claude：观察 `allow_always` 的落盘 |
| `delete-reject` | approval | 拒绝 | 删除文件被拒 |
| `plan` | Claude approval / Codex acceptEdits | 允许一次 | 计划更新；Claude 加 `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`、`CLAUDE_CODE_THINKING_DISPLAY=summarized` |
| `plan-mode` | Claude `plan` / Codex `collaboration_mode=plan` | 拒绝 | 计划模式与退出计划的询问 |
| `think` | approval，effort=high | — | 仅 Codex：尝试拿到思考流 |
| `mcp` | approval | 允许一次 | 调用注入的 `s1_probe`（Spike C） |
| `mode-default` | 不设置（会话初始值） | 允许一次 | 编辑 + 跑测试 |
| `mode-accept-edits` | acceptEdits | 允许一次 | 编辑 + 跑测试 |
| `mode-full-access` | fullAccess | 允许一次 | 删除 + `ls` |
| `cancel-streaming` | approval | — | 流式输出中途 `session/cancel` |
| `cancel-permission` | approval | 挂起 | 权限请求挂起时 `session/cancel` |

「approval / acceptEdits / fullAccess」对应的 modeId 见 §3.5。

---

## 3. 兼容矩阵

| Agent | 版本 | 支持的方法（实测） | 会询问的操作（approval 档） | 命令走客户端 terminal | tool_call 字段：kind / locations / content / rawInput | modes ↔ 三档 | `session/load` | 主要怪癖 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Claude | claude-agent-acp 0.113.0 + Claude Code 2.1.331 | `initialize`、`session/new`、`session/prompt`、`session/cancel`、`session/set_mode`、`session/set_config_option`、`session/load`、`session/request_permission`；另发非标准通知 `_auth/status_update`、`auth/status_update` | 编辑与新建（`edit`）、非只读 Shell（`execute`，含 `npm test`、`rm`、`touch`）、MCP 工具（`other`）、退出计划（`switch_mode`）。读文件与 `grep` 不询问 | 否。默认只在 `content` 文本里给结果；声明 `_meta.terminal_output: true` 后改用 `terminal_info/terminal_output/terminal_exit` 扩展，一次性给全量输出 | kind：有，但只出现 `read/edit/execute/other/switch_mode`。locations：Read/Edit/Write 有。content：Edit/Write 为 `diff`，其余为文本。rawInput：首帧恒为 `{}`，随后分多次补全。另有 `name`（Claude 工具名），状态无 `in_progress` | `default`→approval-required，`acceptEdits`→auto-accept-edits，`bypassPermissions`→full-access；另有 `plan`、`auto`（会话初始值） | 可用，按序回放用户消息、终态 tool_call、回复，并恢复上次的 mode | 默认继承用户 `~/.claude` 设置；Shell 的 `allow_always` 写入项目 `.claude/settings.local.json`；MCP 工具是延迟加载的，需先调 `ToolSearch`；默认无 TodoWrite，也没有思考文本 |
| Codex | codex-acp 2.12.1 + codex-cli 0.172.0 | 同左；另发 `$/cancel_request`（取消后针对已答复的权限请求）、`_auth/status_update`、`auth/status_update` | `read-only` 下：Shell 写操作（`execute`）、`apply_patch`（`edit`）、MCP 工具（`execute`，`_meta.is_mcp_tool_approval`）、实施计划（`switch_mode`）。读、搜索、`npm test` 在只读沙箱内直接执行，不询问 | 否。`content` 里放 `{"type":"terminal","terminalId":<toolCallId>}`，但从不调用 `terminal/create`；输出走 `_meta.terminal_output_delta`（默认，流式）或 `terminal_output`（声明后），退出码走 `terminal_exit` | kind：`execute/read/edit/switch_mode`。locations：只有被解析为读文件的命令才有。content：Shell 为 `terminal`，补丁为多条 `diff`（带 `_meta.kind: add/update/delete`）。rawInput：Shell 为 `{command,cwd}`，MCP 为 `{server,tool,arguments}`，补丁与解析后的读文件没有。`name` 只在 Shell 上出现（`exec_command`） | `read-only`≈approval-required（不等价），`workspace-write`≈auto-accept-edits（更宽），`agent-full-access`→full-access；另有 `agent`（会话初始值），计划模式在 configOption `collaboration_mode` | 可用，回放形态同左，终端输出以 `terminal_output_delta` 回放 | code mode 下的命令完全不可见；首帧即 `in_progress`，权限请求里状态回退为 `pending`；权限请求可能不带 `title`；会出现未经 `tool_call` 宣告就直接 `tool_call_update` 的 ID；没有可用的 `update_plan` |

### 3.1 握手与会话

| 项 | Claude | Codex |
| :--- | :--- | :--- |
| `initialize` 往返 | 约 0.4–0.7 s | 约 0.4–1.5 s |
| `protocolVersion` | 请求 1 回 1；请求 2 回 2 | 同左 |
| `agentCapabilities` | `loadSession`、`promptCapabilities{image,embeddedContext}`、`mcpCapabilities{http,sse,acp}`、`sessionCapabilities{additionalDirectories,close,delete,fork,list,options,resume,status,systemPrompt{mode.override},title}`、`auth{logout,status}`、`providers`、`_meta.claudeCode.promptQueueing`、`_meta.steering` | `loadSession`、`promptCapabilities{image,embeddedContext}`、`mcpCapabilities{acp,http}`（`sse:false`）、`sessionCapabilities{resume,list,close,delete,fork,options,title,additionalDirectories,systemPrompt}`、`auth{logout,status}`、`providers`、`_meta.steering` |
| `authMethods` | `[]` | `api-key` |
| `session/new` 往返（含 MCP 启动） | 约 0.8 s | 约 1.9 s |
| `session/new` 返回 | `sessionId`、`modes`、`configOptions`（model / effort / fast / ultracode / mode） | `sessionId`、`models`（58 个「模型[推理档]」组合）、`modes`、`configOptions`（model / reasoning_effort / fast-mode / mode / collaboration_mode） |
| 会话后续通知 | `available_commands_update`×2、`session_info_update`（标题）、`usage_update`（含 `cost`） | `available_commands_update`、`session_info_update`（标题为首条提示词全文；`_meta.codex.threadStatus` 为 `idle` / `active` / `waitingOnApproval`）、`usage_update` |
| `session/prompt` 返回 | `stopReason` + `usage` + `_meta.quota` | 同左 |
| `session/set_mode` | 返回 `{}`，随后发 `config_option_update`；不发 `current_mode_update` | 同左 |

两家都在 `session/new` 前后推送 `_auth/status_update` 与 `auth/status_update`，内容含账号邮箱与组织名（Fixture 已脱敏）。Daemon 必须能忽略未知通知，且不应把它们原样落盘或写日志。

### 3.2 `session/update` 类型（实测出现过的）

| 类型 | Claude | Codex |
| :--- | :--- | :--- |
| `agent_message_chunk` | ✓（带 `messageId`） | ✓（带 `messageId`） |
| `user_message_chunk` | 仅 `session/load` 回放 | 仅 `session/load` 回放 |
| `agent_thought_chunk` | 仅在适配器进程设置 `CLAUDE_CODE_THINKING_DISPLAY=summarized` 时出现；否则思考块内容为空，不发 | 早期一次 `read-only` 运行中出现过 2 条（推理摘要标题）；因场景重跑，最终 Fixture 中没有保留。`think` 场景用 `reasoning_effort=high` 也未再出现 |
| `tool_call` / `tool_call_update` | ✓ | ✓ |
| `plan` | 仅在设置 `CLAUDE_CODE_ENABLE_TODO_TOOLS=1` 后出现：由 `TaskCreate/TaskUpdate` 的 hook 生成整表替换，同一内容常连发两次；`Task*` 本身不作为 tool_call 上报 | 未出现：模型报告 `update_plan` 不可用 |
| `available_commands_update` | ✓ | ✓ |
| `config_option_update` | ✓（`set_mode` / `set_config_option` 后） | ✓ |
| `session_info_update` | ✓ | ✓ |
| `usage_update` | ✓ | ✓ |
| `current_mode_update` | 未出现 | 未出现 |

计划模式下的「计划」两家都不走 `plan` 更新，而是作为 `switch_mode` 权限请求的 `rawInput.plan`（Markdown 全文）以及 `content` 文本给出，见 §3.3。

### 3.3 权限询问（按档位 × 操作）

「问」表示收到 `session/request_permission`；括号里是 `toolCall.kind` 与 options（`optionId:kind`）。

**Claude**

| 操作 | `default`（approval） | `auto`（初始值） | `acceptEdits` | `bypassPermissions` | `plan` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 读文件（Read） | 不问 | 不问 | 未直接观测 | — | — |
| 只读 Shell（`grep`、`cat`、`git ls-files`） | 不问 | — | 不问 | — | 不问 |
| 编辑（Edit）/ 新建（Write） | 问（`edit`；`allow-once:allow_once`、`allow-with-updates:allow_always`「allow all edits during this session」、`reject:reject_once`） | 不问 | 未直接观测：模型改用 Bash + python 编辑 | — | 计划文件写到 `~/.claude/plans/`，不问 |
| 跑命令（`npm test`） | 问（`execute`；三项，`allow_always` 名为「don't ask again for npm test * commands」） | 不问 | 问（与 python 编辑合在一条命令里） | — | — |
| 删除（`rm`）/ 新建空文件（`touch`） | 问（`execute`；只有 `allow-once`、`reject` 两项，不提供 `allow_always`） | — | — | 不问 | — |
| MCP 工具 | 问（`other`；三项，`allow_always` 名为「don't ask again for S1 Probe commands」） | — | — | — | — |
| 退出计划（ExitPlanMode） | — | — | — | — | 问（`switch_mode`；`exit-plan-default:allow_once`、`exit-plan-auto:allow_always`、`exit-plan-bypass:allow_always`、`reject:reject_once`） |

- 拒绝 ExitPlanMode 后，`session/prompt` 以 `stopReason: "cancelled"` 结束，不是 `end_turn`。
- `allow_always`（Shell）实测写入 `sandbox/claude/.claude/settings.local.json`：`{"permissions":{"allow":["Bash(npm test *)"]}}`。这是项目级的持久规则，超出 s1code「本会话允许」的语义。由于录制时关闭了 `localSettings`，同一会话内后续是否免询问未测。
- 编辑的 `allow_always` 对应适配器内部的 `setMode acceptEdits`（`destination: "session"`），只在本会话生效（读适配器源码 `permissions/effects.js` 得出，未单独实测）。

**Codex**

| 操作 | `read-only`（approval） | `agent`（初始值） | `workspace-write` | `agent-full-access` | `collaboration_mode=plan` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 读 / 搜索（`cat`、`rg`、`sed -n`） | 不问 | 不问 | 不问 | — | 不问 |
| `apply_patch` 编辑 | 问（`edit`，标题「Edit files」带 locations；`allow_once:allow_once`、`allow_for_session:allow_always`「don't ask again for these files」、`cancel:reject_once`） | 不问 | 不问（新建 + 删除） | — | — |
| Shell 写文件（python / perl） | 问（`execute`；`allow_once`、`cancel` 两项） | — | 不问 | — | — |
| `touch` | 问（`execute`；`allow_once`、`accept_execpolicy_amendment:allow_always`、`cancel`） | — | — | — | — |
| 跑命令（`npm test`） | 不问（只读沙箱内执行） | 不问 | 不问 | — | — |
| 删除 | 经 code mode 执行 `rm`，既无 tool_call 也无询问，被沙箱拒绝 | — | 不问（`apply_patch` 删除） | 不问（`rm -- scratch.txt && ls`） | — |
| MCP 工具 | 问（`execute`，`_meta.is_mcp_tool_approval: true`，`toolCall` 不带 `title`；`allow_once`、`allow_session:allow_always`、`allow_always:allow_always`、`cancel:reject_once`） | — | — | — | — |
| 实施计划 | — | — | — | — | 问（`switch_mode`，标题「Implement this plan?」；`implement_plan:allow_once`、`revise_plan:reject_once`） |

- Codex 的 `edit-create` 场景里，模型无视「不要用 Shell」的要求，用 `python3 -c` 一次写两个文件，因此权限请求是 `execute` 而不是 `edit`。
- Codex 的 `cancel` 选项名是「No, and tell Codex what to do differently」，`kind` 为 `reject_once`。

### 3.4 命令执行与终端

| 项 | Claude | Codex |
| :--- | :--- | :--- |
| 是否调用 `terminal/create` 等 | 从不 | 从不 |
| 未声明 `_meta.terminal_output` 时 | `content` 先是 Bash 的 `description` 文本，结束时为完整输出文本；`rawOutput` 为输出字符串，失败时以 `Exit code N` 开头；状态 `failed` 表示非零退出 | `content: [{type:"terminal", terminalId:<toolCallId>}]` + `_meta.terminal_info{cwd,terminal_id}`；输出按块推送 `_meta.terminal_output_delta{data,terminal_id}`；结束时推送 `_meta.terminal_exit{exit_code,signal}` |
| 声明 `_meta.terminal_output: true` 后 | 首帧即带 `terminal` content 与 `terminal_info`；结束时一次性推送 `_meta.terminal_output`（全量）与 `terminal_exit`，`content` 不再有文本 | 改发 `_meta.terminal_output`，仍按块推送 |
| 实时性 | 非流式：结束时才有输出 | 流式 |
| 长命令 | Claude Code 拦截前台 `sleep`（「Blocked: sleep 30 followed by…」），模型改用 `run_in_background`，再用 Read 读 `/tmp/...tasks/<id>.output` | 未专门测 |

结论：`terminal: true` 对这两个 Agent 没有作用。要实时看到命令输出，客户端应在 `clientCapabilities._meta` 声明 `terminal_output_delta: true`（适配器源码表明两家都支持「追加式」）或 `terminal_output: true`，并把 `terminalId` 当作只用于展示的 ID，不要期待对应的 `terminal/create`。

### 3.5 Modes 与三档权限

| s1code 档位 | Claude modeId | Codex modeId | 说明 |
| :--- | :--- | :--- | :--- |
| `approval-required` | `default`（Manual） | 无等价；最接近 `read-only` | Codex `read-only` = `approval_policy: on-request` + 只读沙箱：命令先在沙箱里跑，需要写权限时才申请提权；`npm test` 这类命令不会询问 |
| `auto-accept-edits` | `acceptEdits` | 最接近 `workspace-write` | Codex 在工作区内的命令也不询问，比 §10.1 定义的「`execute` 与 `delete` 等待用户」宽 |
| `full-access` | `bypassPermissions` | `agent-full-access` | 实测都不询问 |
| —（会话初始值） | `auto`（Claude 自行判断） | `agent`（Auto review） | 不在三档里；Daemon 必须在 `session/new` 后立即设置 |
| —（计划） | `plan` | configOption `collaboration_mode=plan` | 退出计划都通过 `switch_mode` 权限请求 |

两家都在 `configOptions` 里提供 `category: "mode"` 的同名选项，值与 `availableModes` 一致；ACP v2 删除了 `session/set_mode`，届时改用 `session/set_config_option`（`configId: "mode"`）。Codex 的 README 提到可通过 `session/options` 选择「permission profiles」，本次未测。

### 3.6 `session/load` 与 `session/cancel`

**`session/load`**（`load` 场景，新进程加载 `read-search` 的会话）：

- 两家都在回应 `session/load` 之前按序回放：`user_message_chunk` → 每个工具一条终态 `tool_call`（`rawInput` 完整）与一条 `tool_call_update`（Codex 的终端输出以 `terminal_output_delta` 回放）→ `agent_message_chunk`。
- Claude 的回应带 `modes`、`configOptions`，`currentModeId` 恢复为上次设置的 `default`。Codex 的回应带 `models`、`modes`、`configOptions`。
- 加载后继续提问，两家都记得上一轮读过的文件。
- `session/load` 时传入的 `mcpServers` 会被重新启动（probe 日志可见 `start`）。
- 适配器同时声明了 `sessionCapabilities.resume`（不回放），本次未测。

**`session/cancel`**：

| 场景 | Claude | Codex |
| :--- | :--- | :--- |
| 流式输出中途取消 | 约 10 ms 内以 `stopReason: "cancelled"` 结束；之前只多发一条 `usage_update` | 约 14 ms 内结束，`stopReason: "cancelled"`，`usage: null` |
| 权限请求挂起时取消（客户端先发 `session/cancel`，再对挂起请求回 `cancelled`） | 工具以 `status: "failed"` 收尾，`_meta.claudeCode.nonExecutionKind: "user-rejected"`；`stopReason: "cancelled"` | 先发 `$/cancel_request{requestId}`（针对已答复的请求），工具 `status: "failed"` 且 `terminal_exit.exit_code: null`，`stopReason: "cancelled"` |

v1 没有 `cancelled` 状态，两家都用 `failed` 表示被取消的工具。

### 3.7 其他怪癖

- **用户配置继承**：Claude 默认加载 `~/.claude` 的 settings、hooks、CLAUDE.md，Codex 默认加载 `~/.codex` 的 config、hooks、AGENTS.md。实测中，hook 改写了命令，询问行为随之改变：`rtk grep` 不在 Claude 的只读白名单里，于是触发了询问；Codex 把读文件改写成 `rtk read …` 后，就不再被解析为 `kind: read`。
- **Claude MCP 工具延迟加载**：MCP 工具不在初始工具表里，模型要先调用 `ToolSearch`（上报为 `kind: other`，`name: ToolSearch`）。`TaskCreate` / `ExitPlanMode` 同样如此。
- **Claude 本版本没有 Grep / Glob / TodoWrite**：`ToolSearch` 查不到，搜索走 Bash `grep`。`CLAUDE_CODE_ENABLE_TODO_TOOLS=1` 后出现 `TaskCreate/TaskUpdate`。
- **Claude 计划模式会写工作区外的文件**：`Write` 到 `~/.claude/plans/<slug>.md`，不询问，上报为 `kind: edit`。
- **Claude 的 Edit diff 是片段**：`diff.oldText/newText` 等于 `old_string/new_string`，不是整文件。完整的行级 hunk 在 `_meta.claudeCode.toolResponse.structuredPatch`。
- **Claude 后台调用**：`_meta.quota.model_usage` 里出现 `claude-haiku-5-5`（标题生成等），即使会话模型是 sonnet。
- **Codex code mode**：rollout 显示模型可用的是自定义工具 `exec`（JS 编排 `tools.exec_command`）。通过它执行的命令不产生 ACP `tool_call`，也不触发权限请求。一次 `rm` 因 `read-only` 沙箱失败才没有造成修改；在 `agent-full-access` 下同样路径会无痕删除（未复现，推断）。是否能用 `CODEX_CONFIG` 关闭 code mode 未测。
- **Codex 状态顺序**：MCP 调用先 `tool_call(in_progress)`，再发权限请求（其中 `status: "pending"`），批准后再发一次 `in_progress`。
- **Codex 未宣告的 ID**：计划审阅的 `toolCallId` 为 `plan-review:<uuid>`，只出现在权限请求和后续 `tool_call_update` 里，没有 `tool_call`。
- **Codex 解析后的读文件**：标题为 `Read file '<abs path>'`，`kind: read`，有 `locations`，没有 `rawInput` 和 `content`；原始命令丢失，输出只在 `terminal_output_delta` 里，`rawOutput` 为 `{exit_code}`。复合命令（`cat … && rg …`）不被解析，仍是 `execute`。
- **ACP v2**：两家都能协商 v2，`initialize` 结构变为 `info` + `capabilities`。v2 删除了客户端终端、文件系统、`session/set_mode` 与 `session/load`（改为 `session/resume` + `replayFrom`），`session/prompt` 的响应不再代表回合结束。本次只测了 v2 握手。

---

## 4. 对 Tool Normalizer 的启示

### 4.1 通用规则

1. **按 `toolCallId` 做 upsert**：以第一次出现的 `tool_call`、`tool_call_update` 或权限请求里的 `toolCall` 为起点建条目。Codex 存在只有 `tool_call_update` 的 ID。之后每帧只覆盖出现的字段。`content` 是整体替换。
2. **不要只看首帧**：Claude 首帧的 `title` 是 `Read File` / `Terminal` / `Edit` / `Preparing file…` 这类占位，`rawInput` 恒为 `{}`。真实路径与命令要等后续更新。条目在第一个非空 `rawInput` 或权限请求到来前不应展示为确定的动作。
3. **状态归一**：Claude 只有 `pending → completed | failed`，「已批准、执行中」需要 Daemon 从「权限已允许」或「`rawInput` 已完整且无权限请求」推断。Codex 首帧即 `in_progress`，权限请求里会临时回到 `pending`。v1 下 `failed` 可能是取消，应结合 `stopReason: "cancelled"` 或 Claude 的 `_meta.claudeCode.nonExecutionKind` 区分。
4. **优先级**：`name`（若有）> `kind` > `_meta` 标记 > `title` / `rawInput` 解析。两家的 `kind` 都不会给出 `delete`、`move`、`search`。
5. **退出码与输出**：Codex 取 `_meta.terminal_exit.exit_code` 与 `terminal_output(_delta)`；Claude 在声明 `terminal_output` 后同样可取，否则从 `rawOutput` 取输出并解析 `^Exit code (\d+)`，`status` 兜底。用时由 Daemon 依据收帧时间计算。
6. **行级 Diff**：Codex 的 `diff` 已是每个文件的旧/新文本片段，带 `_meta.kind`；Claude 的 Edit 优先用 `_meta.claudeCode.toolResponse.structuredPatch`（自带 `oldStart/oldLines/newStart/newLines`），没有时再用 `diff` 片段自行计算。

### 4.2 映射表

| Agent | 识别条件 | 类别 / 动作 | 数据来源 |
| :--- | :--- | :--- | :--- |
| Claude | `name=Read`（`kind=read`） | `read_search` / `read` | `rawInput.file_path` 或 `locations[0]`；行数从 `rawOutput` 的行号前缀 |
| Claude | `name=Bash`（`kind=execute`） | 默认 `exec_command` / `execute`；按 `rawInput.command` 兜底：`grep/rg` → `read_search/search`，`cat/head/tail/sed -n` → `read_search/read`，`ls/find/git ls-files` → `read_search/list`，单独的 `rm` → `edit_diff/delete`，单独的 `mv` → `edit_diff/move` | `rawInput.command`、`rawInput.description`、输出见 §4.1 |
| Claude | `name=Edit`（`kind=edit`） | `edit_diff` / `edit` | `diff` + `toolResponse.structuredPatch` |
| Claude | `name=Write` 且 `diff.oldText == null` | `edit_diff` / `create` | `diff.newText`；覆盖已有文件时 `oldText` 是否非空未测 |
| Claude | `name=ToolSearch`（`kind=other`） | 建议隐藏，或 `generic` / `call` | 这是工具发现的内部步骤 |
| Claude | `name` 形如 `mcp__<server>__<tool>`（`kind=other`） | `server` 为 s1 bridge 且 `tool ∈ {s1_delegate,s1_task,s1_thread}` → `delegation` / `delegate`；否则 `generic` / `call` | `rawInput` 即工具参数；结果在 `rawOutput` |
| Claude | `name=ExitPlanMode`（`kind=switch_mode`） | `plan` | `rawInput.plan`、`rawInput.planFilePath` |
| Claude | `plan` 更新 | `plan` | `entries[].content/status/priority`；去重相邻重复帧 |
| Claude | `agent_thought_chunk` | `thought` | 需 `CLAUDE_CODE_THINKING_DISPLAY=summarized` |
| Codex | `name=exec_command` 且 `kind=read` | `read_search` / `read` | `locations[0].path`；标题 `Read file '<path>'` |
| Codex | `name=exec_command` 且 `kind=execute` | 默认 `exec_command` / `execute`；对 `rawInput.command` 做与 Claude 相同的兜底解析（只对单条简单命令；复合命令保持 `execute`） | `rawInput.command`、`rawInput.cwd`、`terminal_*` 元数据 |
| Codex | `kind=edit`、无 `name`、`content` 为 `diff` | 每个 diff 一条：`_meta.kind=add` → `create`，`update` → `edit`，`delete` → `delete`（`move` 未观测） | `diff.path/oldText/newText` |
| Codex | `_meta.is_mcp_tool_call=true`（`kind=execute`，标题 `mcp.<server>.<tool>`） | 同 Claude 的 MCP 规则 | `rawInput.server/tool/arguments`；结果在 `rawOutput.result.structuredContent` |
| Codex | `kind=switch_mode` 或 ID 前缀 `plan-review:` | `plan` | 权限请求的 `rawInput.plan` |
| Codex | code mode 的 `exec` | 无法归一化：没有帧 | 只能在提示或配置层面避免 |

### 4.3 需要从 title / rawInput 兜底的情况

- Claude 的删除、移动、搜索、列目录全部是 `Bash`，必须解析 `rawInput.command`。
- Codex 的编辑与 MCP 调用没有 `name`，要靠 `kind` + `content` 类型或 `_meta.is_mcp_tool_call`。
- Codex 的权限请求可能不带 `title`（MCP），也可能不带 `rawInput`（`apply_patch`），审批界面要回查同 ID 的 tool_call 条目来展示。
- Codex 的 `title` 对 Shell 就是命令原文（可能含换行与长脚本），界面需截断；对解析后的读文件是一句英文，不能直接展示，要转成动作代码加路径。

---

## 5. 对 Daemon 设计的影响

| ARCHITECTURE 位置 | 现状 | 建议 |
| :--- | :--- | :--- |
| §9.1 Agent 注册表 | `command = "claude-code-acp"` / `"codex-acp"` | 改为 `claude-agent-acp`（`@agentclientprotocol/claude-agent-acp`）与 `codex-acp`（`@agentclientprotocol/codex-acp`）；旧的 `@zed-industries/*` 已 deprecated |
| §9.2 客户端能力 | 只声明 `terminal: true` | `terminal: true` 对两家无效。额外声明 `_meta.terminal_output_delta: true` 以拿到流式输出；思考流需要给 Claude 适配器进程设 `CLAUDE_CODE_THINKING_DISPLAY=summarized` |
| §10.1 三档 | 假定 `set_mode` 能一一映射 | 按 §3.5 维护逐 Agent 映射；`session/new` 后立即 `set_mode`；Codex 的 approval 档语义弱于定义，需在界面说明 |
| §10.2 硬关口 | 依赖 `terminal/create` | 两家都不调用；硬保证只能靠 Agent 自身模式 + 沙箱 / Worktree。Codex 的 code mode 连权限请求都可能绕过 |
| §10.3 本会话允许 | 「Daemon 保存 options，按 optionId 回应」 | 可行，但不能按 `kind=allow_always` 盲选：Claude Shell 的 `allow-with-updates` 与 Codex 的 `allow_always` / `accept_execpolicy_amendment` 都会持久化。建议 Daemon 自己维护「本会话允许」白名单，对 Agent 一律回 `allow_once`；只有确认是会话级的 optionId（Codex 的 `allow_session` / `allow_for_session`，Claude 编辑的 `allow-with-updates`）才透传 |
| §8.1 env | 示例为对象 `{ "S1_BRIDGE_TOKEN": … }` | ACP 的 `env` 是 `[{name, value}]` 数组；详见 spike-c |
| §9.3 归一化 | 「优先用 ACP 标准字段」 | 补充 §4 的 upsert 与逐 Agent 规则；`name` 字段比 `kind` 可靠 |
| 用户配置 | 未提及 | 需要决定是否继承用户的 `~/.claude` / `~/.codex` 配置。继承更贴近用户习惯，但 hooks 会改变询问与归一化行为。Claude 可用 `_meta.claudeCode.options.settingSources` 控制，Codex 只能部分控制（`CODEX_CONFIG`） |
| 协议版本 | 未提及 | 先固定 v1：v2 删除了 Daemon 依赖的 `set_mode` / `load` / 终端。抽象层按「模式即 config option」「加载即 resume+replay」来设计，便于后续切换 |

---

## 6. Fixture

### 6.1 位置与格式

归档提交中的录制路径为 `spikes/acp/fixtures/<agent>-<scenario>.jsonl`，每行一个对象：

```json
{"dir":"c2a","t_ms":0,"msg":{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}}
```

- `dir`：`c2a` 为客户端发往 Agent，`a2c` 为 Agent 发往客户端。
- `t_ms`：相对首帧的毫秒数。
- `msg`：原始 JSON-RPC 对象，字段顺序与内容保持原样（仅做 §6.3 的替换）。
- 每份都从 `initialize` 开始，到最后一条更新结束；所有请求都有对应响应（`driver/check-fixtures.mjs` 校验）。

### 6.2 清单（36 份）

| 文件 | 帧数 | stopReason |
| :--- | ---: | :--- |
| `claude-discover.jsonl` | 9 | — |
| `claude-init-v2.jsonl` | 4 | — |
| `claude-read-search.jsonl` | 48 | end_turn |
| `claude-load.jsonl` | 27 | end_turn |
| `claude-edit-create.jsonl` | 53 | end_turn |
| `claude-execute.jsonl` | 40 | end_turn |
| `claude-execute-termmeta.jsonl` | 44 | end_turn |
| `claude-execute-allow-always.jsonl` | 42 | end_turn |
| `claude-delete-reject.jsonl` | 39 | end_turn |
| `claude-plan.jsonl` | 110 | end_turn |
| `claude-plan-mode.jsonl` | 67 | cancelled |
| `claude-mcp.jsonl` | 47 | end_turn |
| `claude-mode-default.jsonl` | 49 | end_turn |
| `claude-mode-accept-edits.jsonl` | 46 | end_turn |
| `claude-mode-full-access.jsonl` | 36 | end_turn |
| `claude-cancel-streaming.jsonl` | 65 | cancelled |
| `claude-cancel-permission.jsonl` | 33 | cancelled |
| `codex-discover.jsonl` | 7 | — |
| `codex-init-v2.jsonl` | 4 | — |
| `codex-read-search.jsonl` | 65 | end_turn |
| `codex-load.jsonl` | 23 | end_turn |
| `codex-edit-create.jsonl` | 63 | end_turn |
| `codex-edit-patch.jsonl` | 86 | end_turn |
| `codex-patch-create-delete.jsonl` | 58 | end_turn |
| `codex-execute.jsonl` | 48 | end_turn |
| `codex-execute-termmeta.jsonl` | 48 | end_turn |
| `codex-delete-reject.jsonl` | 39 | end_turn |
| `codex-plan.jsonl` | 65 | end_turn |
| `codex-plan-mode.jsonl` | 53 | end_turn |
| `codex-think.jsonl` | 82 | end_turn |
| `codex-mcp.jsonl` | 67 | end_turn |
| `codex-mode-default.jsonl` | 77 | end_turn |
| `codex-mode-accept-edits.jsonl` | 71 | end_turn |
| `codex-mode-full-access.jsonl` | 42 | end_turn |
| `codex-cancel-streaming.jsonl` | 95 | cancelled |
| `codex-cancel-permission.jsonl` | 36 | cancelled |

`codex-delete-reject.jsonl` 是 code mode 不可见问题的实例：只有文字回复，没有 tool_call。

### 6.3 脱敏规则

`driver/redact.mjs` 对每行原文按顺序做字符串替换，替换后逐行 `JSON.parse` 校验，并扫描残留：

| 原文 | 替换为 |
| :--- | :--- |
| 沙盒绝对路径 `…/spikes/acp/sandbox/<agent>` | `/work/sandbox` |
| 上述路径的连字符形式（Claude 的项目目录名） | `-work-sandbox` |
| probe 日志路径 `…/spikes/acp/.raw/*.probe.log` | `/work/logs/probe.log` |
| probe 二进制 `…/mcp-probe/target/release/s1-mcp-probe` | `/work/bin/s1-mcp-probe` |
| `spikes/acp` 目录 | `/work/spike` |
| 仓库根目录及其连字符形式 | `/work/repo`、`-work-repo` |
| 系统临时目录（含 `/private` 前缀） | `/tmp/agent` |
| 用户主目录及其连字符形式 | `/home/user`、`-home-user` |
| 注入的测试 token `s1tok_spike_7f3a9c` | `s1tok_fixture` |
| 任意邮箱地址 | `user@example.com` |
| 主机名、电脑名 | `host` |
| 被引号、斜杠或空格包围的本机用户名 | `user` |

保留未改：会话 ID、消息 ID、工具调用 ID（随机值）、模型名、订阅档位标签（如 `Claude Ultra`、`ChatGPT Pro`）、用户安装的 skills 列表（`available_commands_update`）、Codex 读取的 `~/.codex/RTK.md` 正文。

### 6.4 回放注意

- 回放器按 `dir` 区分：`a2c` 帧由假 Agent 发出，`c2a` 帧用于校验被测客户端的输出。客户端生成的请求 ID 若与录制不同，需要按顺序映射，而不是逐字比对。
- `session/request_permission` 的作答（`c2a` 响应）体现了录制时的策略。测试新的裁决逻辑时，应只校验 `optionId` 属于 `options`，不必与录制一致。
- `t_ms` 可用于模拟时序（例如取消要在流式中途发出）。

### 6.5 复现

在归档提交的检出目录中运行。

```sh
cd spikes/acp
npm install
cargo build --release --manifest-path mcp-probe/Cargo.toml
driver/run-all.sh
```

脚本会把未脱敏的原始录制写入 `spikes/acp/.raw/`，该路径由实验工程的 `.gitignore` 排除。

---

## 7. 未测与局限

| 项 | 原因 |
| :--- | :--- |
| gemini、opencode | 本机未安装，且需要登录 |
| Claude `acceptEdits` 下 Edit 工具是否免询问 | 模型选择了 Bash 编辑，没有走 Edit；未重跑 |
| Claude Write 覆盖已有文件时的 diff 形态 | 场景未覆盖 |
| `move` 动作 | 两家都未出现 |
| `session/resume`、`session/close`、`session/list`、`session/fork`、`session/options` | 超出本 Spike 要求的方法清单 |
| 选择 `allow_always` 后同一会话是否不再询问 | 录制时关闭了 Claude 的 localSettings；Codex 未选该项 |
| Codex code mode 能否通过配置关闭 | 未找到确定的配置项，未测 |
| Codex 稳定产生 `agent_thought_chunk` 的条件 | 仅偶发一次，未复现 |
| 两家的 ACP v2 会话流程 | 只测了握手 |
| MCP-over-ACP（两家都声明 `mcpCapabilities.acp`） | 超出范围，见 spike-c |
| 每家只录了一次 | 模型行为有随机性，同一提示词再跑可能选择不同工具 |
