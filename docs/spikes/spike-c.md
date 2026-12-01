# Spike C：rmcp stdio 连通

> **日期**：2026-11-30
> **范围**：ROADMAP「Spike C」。用 rmcp 写一个最小 stdio MCP server，经 ACP `session/new` 的 `mcpServers` 注入 Claude 与 Codex，确认工具可见、可调用、token 可经环境变量传入，并记录工具调用在 ACP 里的形态。
> **配套**：适配器版本与驱动方式见 [spike-b.md](./spike-b.md) §2。
> **实验归档**：本文中的 `spikes/acp/` 路径指向 Git 提交 `1563bbc5e06b4489dbea648fcc0fc08727351bdc` 中的探针代码与脱敏录制。

---

## 1. 结论

| 问题 | Claude（claude-agent-acp 0.113.0） | Codex（codex-acp 2.12.1） |
| :--- | :--- | :--- |
| server 是否被拉起 | 是。`session/new` 时启动，模型未调用工具也会启动；`session/load` 时重新启动 | 同左 |
| `env` 里的 token 在 server 内可读 | 是 | 是 |
| token 是否出现在任何进程的 argv | 否（`ps -axww` 全量检查） | 否 |
| `args` 是否原样传入 | 是（`--thread spike`） | 是 |
| Agent 能否看到并调用工具 | 能，但要先调用 `ToolSearch` 才能加载这个工具（延迟加载） | 能，直接调用 |
| 工具名呈现 | `name: "mcp__s1__s1_probe"`，`title: "s1: s1_probe"` | 无 `name`；`title: "mcp.s1.s1_probe"`；`rawInput.server/tool` 分开给出 |
| ACP `kind` | `other` | `execute` |
| `rawInput` | 工具参数本身：`{"text":"hello"}` | `{"server":"s1","tool":"s1_probe","arguments":{"text":"hello"}}` |
| 是否询问（approval 档） | 问，`kind: other`，三个选项 | 问，`kind: execute`，`_meta.is_mcp_tool_approval: true`，四个选项，`toolCall` 不带 `title` |
| 结果位置 | `rawOutput` 为文本结果字符串；`content` 为同一文本；`_meta.claudeCode.toolResponse` | `rawOutput: {result:{content, structuredContent, _meta}, error}` |
| server 退出 | Agent 退出时被信号终止，没有走到 server 的正常退出路径 | 同左 |

**对归一化的直接结论**：`kind` 不能用来识别 s1 工具（两家分别是 `other` 与 `execute`）。应当按「server 名 + 工具名」识别：Claude 解析 `name` 的 `mcp__<server>__<tool>`，Codex 读 `_meta.is_mcp_tool_call` 加 `rawInput.server` / `rawInput.tool`，两者都可以再用 `title` 兜底。

---

## 2. 实现

`spikes/acp/mcp-probe/`，独立 crate（带空 `[workspace]`），`src/main.rs` 共 52 行。

- 依赖：`rmcp = 3.12`（`default-features = false`，开启 `base64`、`macros`、`server`、`transport-io`、`schemars`）、`tokio`、`serde`、`serde_json`。
- 写法：`#[tool_router(server_handler)]` 直接生成 `ServerHandler`，`Probe.serve(stdio()).await?.waiting().await?`。
- 工具 `s1_probe`：参数 `{ text: string }`，返回结构化结果 `{ echo, token, pid }`。其中 `token` 读自 `S1_BRIDGE_TOKEN`。rmcp 自动生成 `inputSchema` 与 `outputSchema`，并同时返回 `content`（JSON 文本）与 `structuredContent`。
- 观测：若设置了 `S1_PROBE_LOG`，启动时写一行 `{"event":"start","args":[…],"token_present":true}`，每次调用写一行 `{"event":"call",…}`，正常退出时写 `stop`。
- `serverInfo` 默认是 `{"name":"rmcp","version":"3.12.0"}`。生产实现应通过 `get_info` 填上自己的名字。
- 手工 stdio 冒烟（`initialize` → `tools/list` → `tools/call`）一次通过，协议版本协商为 `2025-06-18`。

---

## 3. 注入方式

`session/new`（以及 `session/load`）的参数：

```json
{
  "cwd": "/work/sandbox",
  "mcpServers": [
    {
      "name": "s1",
      "command": "/work/bin/s1-mcp-probe",
      "args": ["--thread", "spike"],
      "env": [
        { "name": "S1_BRIDGE_TOKEN", "value": "s1tok_fixture" },
        { "name": "S1_PROBE_LOG", "value": "/work/logs/probe.log" }
      ]
    }
  ]
}
```

- ACP 规定 stdio 条目的 `env` 是 `EnvVariable[]`（`{name, value}` 数组），不是 ARCHITECTURE §8.1 示例里的对象。
- `command` 用绝对路径。Claude 适配器的 README 写明：在 ACP v2 下，相对路径会被拒（`-32602`）。
- 规范要求 Agent 不在 session update、日志、命令行中暴露 `env` 值。按本次观测，两家的默认 CLI 都满足命令行这一条。Claude 适配器的 README 另外说明：如果用 `CLAUDE_CODE_EXECUTABLE` 换成外部 Claude CLI，MCP 配置（含 `env`）会改走命令行，其他本机用户可以读到。因此 Daemon 不应设置这个变量。这一条依据文档，未实测。

---

## 4. 实测报文

Fixture：`spikes/acp/fixtures/claude-mcp.jsonl`、`spikes/acp/fixtures/codex-mcp.jsonl`。提示词：`Call the s1_probe tool with text "hello" and reply with the exact JSON it returned. Use no other tool.`。档位为 approval（Claude `default`，Codex `read-only`），权限作答为「允许一次」。

### 4.1 Claude

先发现工具：

```json
{"sessionUpdate":"tool_call","toolCallId":"toolu_01Dp…","name":"ToolSearch","kind":"other","title":"ToolSearch","status":"pending","rawInput":{},"content":[]}
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_01Dp…","rawInput":{"query":"select:mcp__s1__s1_probe","max_results":1}}
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_01Dp…","status":"completed","rawOutput":[{"type":"tool_reference","tool_name":"mcp__s1__s1_probe"}]}
```

`_meta.claudeCode.toolResponse` 里有 `"total_deferred_tools":56`。也就是说，会话里的 MCP 工具与部分内置工具都是延迟加载的。

再调用：

```json
{"sessionUpdate":"tool_call","toolCallId":"toolu_014g…","name":"mcp__s1__s1_probe","kind":"other","title":"s1: s1_probe","status":"pending","rawInput":{},"content":[],"_meta":{"claudeCode":{"toolName":"mcp__s1__s1_probe"}}}
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_014g…","rawInput":{"text":"hello"}}
```

权限请求：

```json
{"method":"session/request_permission","params":{"toolCall":{"toolCallId":"toolu_014g…","name":"mcp__s1__s1_probe","kind":"other","title":"s1: s1_probe","status":"pending","rawInput":{"text":"hello"},"content":[],"_meta":{"claudeCode":{"toolName":"mcp__s1__s1_probe","mcpServer":{"name":"s1","source":"dynamic"}}}},"options":[{"optionId":"allow-once","name":"Yes","kind":"allow_once"},{"optionId":"allow-with-updates","name":"Yes, and don't ask again for S1 Probe commands","kind":"allow_always"},{"optionId":"reject","name":"No","kind":"reject_once"}]}}
```

结果：

```json
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_014g…","status":"completed","rawOutput":"{\"echo\":\"hello\",\"pid\":91055,\"token\":\"s1tok_fixture\"}","content":[{"type":"content","content":{"type":"text","text":"{\"echo\":\"hello\",\"pid\":91055,\"token\":\"s1tok_fixture\"}"}}]}
```

从 server 名 `s1` 派生出的展示名是「S1 Probe」，出现在 `allow_always` 选项名里；`_meta.claudeCode.mcpServer.source` 为 `dynamic`，表示这是 ACP 注入的 server。

### 4.2 Codex

```json
{"sessionUpdate":"tool_call","toolCallId":"exec-81bf…","kind":"execute","title":"mcp.s1.s1_probe","status":"in_progress","rawInput":{"server":"s1","tool":"s1_probe","arguments":{"text":"hello"}},"_meta":{"is_mcp_tool_call":true}}
{"method":"session/request_permission","params":{"toolCall":{"toolCallId":"exec-81bf…","kind":"execute","status":"pending"},"_meta":{"is_mcp_tool_approval":true},"options":[{"optionId":"allow_once","name":"Allow","kind":"allow_once"},{"optionId":"allow_session","name":"Allow for this session","kind":"allow_always"},{"optionId":"allow_always","name":"Always allow","kind":"allow_always"},{"optionId":"cancel","name":"Cancel","kind":"reject_once"}]}}
{"sessionUpdate":"tool_call_update","toolCallId":"exec-81bf…","status":"in_progress"}
{"sessionUpdate":"tool_call_update","toolCallId":"exec-81bf…","status":"completed","rawOutput":{"result":{"content":[{"type":"text","text":"{\"echo\":\"hello\",\"pid\":91574,\"token\":\"s1tok_fixture\"}"}],"structuredContent":{"echo":"hello","pid":91574,"token":"s1tok_fixture"},"_meta":null},"error":null}}
```

- 先宣告 `in_progress`，再发权限请求，批准后又发一次 `in_progress`。
- 权限请求的 `toolCall` 只有 `toolCallId`、`kind`、`status`，界面要回查前面的 tool_call 才能显示工具名与参数。
- `allow_session` 与 `allow_always` 的 `kind` 相同，前者只在本会话有效，后者持久。

### 4.3 server 侧日志

两家的 probe 日志都是：

```json
{"args":["--thread","spike"],"event":"start","pid":91055,"token_present":true}
{"event":"call","text":"hello","token":"s1tok_fixture"}
```

在所有场景里（包括未调用工具的场景），probe 都在 `session/new` / `session/load` 时启动一次，且都没有写出 `stop`。这说明 Agent 退出时 server 是被信号终止的，不是因为 stdin 关闭而正常返回。进程检查也确认：会话期间进程树为 `claude-agent-acp → claude → s1-mcp-probe` 与 `codex-acp → codex app-server → s1-mcp-probe`，结束后没有残留。

---

## 5. 对 s1 编排工具的启示

1. **识别规则**（Tool Normalizer）：

   | Agent | 条件 | 取值 |
   | :--- | :--- | :--- |
   | Claude | `name` 以 `mcp__` 开头 | `name = mcp__<server>__<tool>`；参数 = `rawInput`；结果 = `rawOutput`（字符串） |
   | Codex | `_meta.is_mcp_tool_call == true` | `rawInput.server`、`rawInput.tool`、`rawInput.arguments`；结果 = `rawOutput.result.structuredContent` |
   | 兜底 | `title` | Claude `"<server>: <tool>"`，Codex `"mcp.<server>.<tool>"` |

   server 名建议固定为不含 `_` 与 `.` 的 `s1`，工具名用 `s1_delegate` / `s1_task` / `s1_thread`。这样 Claude 的 `mcp__s1__s1_delegate` 与 Codex 的 `mcp.s1.s1_delegate` 都可以无歧义地拆分。

2. **结构化结果**：两家都能拿到结构化结果。Codex 直接给 `structuredContent`；Claude 只给文本，要求 bridge 在 `content` 里放可解析的 JSON（rmcp 的 `Json<T>` 默认如此）。

3. **审批**：s1 工具在 approval 档下会被询问（Claude 为 `other`，Codex 为 `execute`）。如果编排工具希望免询问，Daemon 可以在裁决层按上面的识别规则自动回 `allow_once`；不要选 `allow_always` / `allow-with-updates`，以免把规则写进 Agent 的持久配置。

4. **Claude 的延迟加载**：模型必须先 `ToolSearch` 才能用 s1 工具，多一个来回，也多一条 `kind: other` 的 tool_call（建议在界面隐藏）。好处是工具 Schema 在被搜索前不占上下文。开启编排时，最好在提示里点名工具全名（`mcp__s1__s1_delegate`），让模型直接 `select:`。

5. **生命周期**：bridge 进程随会话启动（`session/new` / `session/load`），随 Agent 进程结束被终止，不会收到 stdin EOF。`s1-daemon mcp-bridge` 不能依赖正常退出来做清理，所有状态应在 Daemon 一侧。

6. **token**：`env` 传入可行，且不出现在 argv。`session/load` 时需要再次提供（ACP 要求 load 重新传 `mcpServers`），因此 Daemon 需要在会话存续期间持有这个 token，或在 load 时签发新 token。

7. **另一条路径**：两家都声明了 `mcpCapabilities.acp: true`，即支持 MCP-over-ACP（`"type":"acp"`，由客户端在同一条 ACP 连接上提供 MCP 服务）。这样可以省掉 bridge 进程、Unix socket 与 token。本次未测，建议在 M2 前评估。

---

## 6. 未测

| 项 | 原因 |
| :--- | :--- |
| 工具调用超时（ARCHITECTURE §8.3 的 60 s `wait` 上限对应的 Agent 侧超时） | probe 立即返回，未构造慢调用 |
| 多个 MCP server / 同名工具冲突 | 超出范围 |
| HTTP 传输与 MCP-over-ACP | 超出范围 |
| `CLAUDE_CODE_EXECUTABLE` 下 env 进入命令行 | 依据适配器 README，未实测 |
| 选择 `allow_always` 后 MCP 工具的持久化位置 | 未选该项 |
