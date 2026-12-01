# Spike C: rmcp stdio Connectivity

> **Date**: 2026-11-30
> **Scope**: ROADMAP "Spike C". Build a minimal stdio MCP server with rmcp, inject it into Claude and Codex via ACP `session/new` `mcpServers`, verify that tools are visible and callable and that tokens can be passed via environment variables, and record how tool calls appear in ACP.
> **Companion**: See [spike-b.md](./spike-b.md) §2 for adapter versions and the driver setup.
> **Experiment Archive**: Paths under `spikes/acp/` in this document refer to the probe code and redacted recordings in Git commit `1563bbc5e06b4489dbea648fcc0fc08727351bdc`.

---

## 1. Conclusions

| Question | Claude (`claude-agent-acp` 0.113.0) | Codex (`codex-acp` 2.12.1) |
| :--- | :--- | :--- |
| Is the server spawned | Yes. Started on `session/new` even if the model never calls the tool; restarted on `session/load` | Same |
| Is the token in `env` readable inside the server | Yes | Yes |
| Does the token appear in any process's argv | No (full `ps -axww` check) | No |
| Are `args` passed through verbatim | Yes (`--thread spike`) | Yes |
| Can the agent see and call the tool | Yes, but it must call `ToolSearch` first to load the tool (deferred loading) | Yes, called directly |
| Tool name presentation | `name: "mcp__s1__s1_probe"`, `title: "s1: s1_probe"` | No `name`; `title: "mcp.s1.s1_probe"`; `rawInput.server/tool` provided separately |
| ACP `kind` | `other` | `execute` |
| `rawInput` | Tool arguments directly: `{"text":"hello"}` | `{"server":"s1","tool":"s1_probe","arguments":{"text":"hello"}}` |
| Does it prompt for approval (`approval` tier) | Yes, `kind: other`, three options | Yes, `kind: execute`, `_meta.is_mcp_tool_approval: true`, four options, `toolCall` has no `title` |
| Result location | `rawOutput` is the text result string; `content` is the same text; `_meta.claudeCode.toolResponse` | `rawOutput: {result:{content, structuredContent, _meta}, error}` |
| Server exit | Terminated by signal when the agent exits; never hits the server's graceful exit path | Same |

**Direct takeaway for normalization**: `kind` cannot be used to identify s1 tools (`other` vs `execute`). Match on "server name + tool name": for Claude parse `mcp__<server>__<tool>` from `name`; for Codex read `_meta.is_mcp_tool_call` plus `rawInput.server` / `rawInput.tool`; both can fall back to `title`.

---

## 2. Implementation

`spikes/acp/mcp-probe/`, standalone crate (with an empty `[workspace]`), 52 lines in `src/main.rs`.

- Dependencies: `rmcp = 3.12` (`default-features = false`, enabling `base64`, `macros`, `server`, `transport-io`, `schemars`), `tokio`, `serde`, `serde_json`.
- Pattern: `#[tool_router(server_handler)]` directly generates `ServerHandler`; `Probe.serve(stdio()).await?.waiting().await?`.
- Tool `s1_probe`: takes `{ text: string }`, returns structured output `{ echo, token, pid }`, where `token` is read from `S1_BRIDGE_TOKEN`. rmcp auto-generates `inputSchema` and `outputSchema` and returns both `content` (JSON text) and `structuredContent`.
- Observability: when `S1_PROBE_LOG` is set, writes `{"event":"start","args":[…],"token_present":true}` on startup, `{"event":"call",…}` on each call, and `stop` on graceful exit.
- `serverInfo` defaults to `{"name":"rmcp","version":"3.12.0"}`. The production implementation should populate its own name via `get_info`.
- Manual stdio smoke test (`initialize` → `tools/list` → `tools/call`) passed on the first try, negotiating protocol version `2025-06-18`.

---

## 3. Injection Method

Parameters to `session/new` (and `session/load`):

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

- ACP specifies `env` on stdio entries as `EnvVariable[]` (an array of `{name, value}`), not the object shown in ARCHITECTURE §8.1.
- Use an absolute path for `command`. The Claude adapter README states that under ACP v2, relative paths are rejected (`-32602`).
- The spec requires agents not to expose `env` values in session updates, logs, or command lines. Based on our observations, both default CLIs satisfy the command-line requirement. The Claude adapter README additionally notes that switching to an external Claude CLI via `CLAUDE_CODE_EXECUTABLE` causes MCP config (including `env`) to be passed on the command line, making it readable by other local users. The daemon therefore must not set that variable. This point is based on documentation and was not tested directly.

---

## 4. Observed Frames

Fixtures: `spikes/acp/fixtures/claude-mcp.jsonl`, `spikes/acp/fixtures/codex-mcp.jsonl`. Prompt: `Call the s1_probe tool with text "hello" and reply with the exact JSON it returned. Use no other tool.`. Tier: `approval` (Claude `default`, Codex `read-only`), permission response: "allow once".

### 4.1 Claude

Tool discovery first:

```json
{"sessionUpdate":"tool_call","toolCallId":"toolu_01Dp…","name":"ToolSearch","kind":"other","title":"ToolSearch","status":"pending","rawInput":{},"content":[]}
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_01Dp…","rawInput":{"query":"select:mcp__s1__s1_probe","max_results":1}}
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_01Dp…","status":"completed","rawOutput":[{"type":"tool_reference","tool_name":"mcp__s1__s1_probe"}]}
```

`_meta.claudeCode.toolResponse` includes `"total_deferred_tools":56`, meaning both MCP tools and some built-in tools in the session are deferred-loaded.

Then invocation:

```json
{"sessionUpdate":"tool_call","toolCallId":"toolu_014g…","name":"mcp__s1__s1_probe","kind":"other","title":"s1: s1_probe","status":"pending","rawInput":{},"content":[],"_meta":{"claudeCode":{"toolName":"mcp__s1__s1_probe"}}}
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_014g…","rawInput":{"text":"hello"}}
```

Permission request:

```json
{"method":"session/request_permission","params":{"toolCall":{"toolCallId":"toolu_014g…","name":"mcp__s1__s1_probe","kind":"other","title":"s1: s1_probe","status":"pending","rawInput":{"text":"hello"},"content":[],"_meta":{"claudeCode":{"toolName":"mcp__s1__s1_probe","mcpServer":{"name":"s1","source":"dynamic"}}}},"options":[{"optionId":"allow-once","name":"Yes","kind":"allow_once"},{"optionId":"allow-with-updates","name":"Yes, and don't ask again for S1 Probe commands","kind":"allow_always"},{"optionId":"reject","name":"No","kind":"reject_once"}]}}
```

Result:

```json
{"sessionUpdate":"tool_call_update","toolCallId":"toolu_014g…","status":"completed","rawOutput":"{\"echo\":\"hello\",\"pid\":91055,\"token\":\"s1tok_fixture\"}","content":[{"type":"content","content":{"type":"text","text":"{\"echo\":\"hello\",\"pid\":91055,\"token\":\"s1tok_fixture\"}"}}]}
```

The display name derived from server name `s1` is "S1 Probe", which appears in the `allow_always` option label; `_meta.claudeCode.mcpServer.source` is `dynamic`, indicating an ACP-injected server.

### 4.2 Codex

```json
{"sessionUpdate":"tool_call","toolCallId":"exec-81bf…","kind":"execute","title":"mcp.s1.s1_probe","status":"in_progress","rawInput":{"server":"s1","tool":"s1_probe","arguments":{"text":"hello"}},"_meta":{"is_mcp_tool_call":true}}
{"method":"session/request_permission","params":{"toolCall":{"toolCallId":"exec-81bf…","kind":"execute","status":"pending"},"_meta":{"is_mcp_tool_approval":true},"options":[{"optionId":"allow_once","name":"Allow","kind":"allow_once"},{"optionId":"allow_session","name":"Allow for this session","kind":"allow_always"},{"optionId":"allow_always","name":"Always allow","kind":"allow_always"},{"optionId":"cancel","name":"Cancel","kind":"reject_once"}]}}
{"sessionUpdate":"tool_call_update","toolCallId":"exec-81bf…","status":"in_progress"}
{"sessionUpdate":"tool_call_update","toolCallId":"exec-81bf…","status":"completed","rawOutput":{"result":{"content":[{"type":"text","text":"{\"echo\":\"hello\",\"pid\":91574,\"token\":\"s1tok_fixture\"}"}],"structuredContent":{"echo":"hello","pid":91574,"token":"s1tok_fixture"},"_meta":null},"error":null}}
```

- Announces `in_progress` first, then sends the permission request, and after approval sends `in_progress` again.
- `toolCall` in the permission request only carries `toolCallId`, `kind`, and `status`; the UI must look up the earlier `tool_call` to display the tool name and arguments.
- `allow_session` and `allow_always` share the same `kind`, while the former is session-scoped and the latter persists.

### 4.3 Server-Side Logs

Both probe logs recorded:

```json
{"args":["--thread","spike"],"event":"start","pid":91055,"token_present":true}
{"event":"call","text":"hello","token":"s1tok_fixture"}
```

Across all scenarios (including ones that never called the tool), the probe started once on `session/new` / `session/load` and never wrote `stop`. This indicates the server is terminated by signal when the agent exits rather than returning cleanly on stdin EOF. Process inspection confirmed the live process trees were `claude-agent-acp → claude → s1-mcp-probe` and `codex-acp → codex app-server → s1-mcp-probe`, with no leftovers after exit.

---

## 5. Implications for s1 Orchestration Tools

1. **Matching rules** (Tool Normalizer):

   | Agent | Condition | Extracted fields |
   | :--- | :--- | :--- |
   | Claude | `name` starts with `mcp__` | `name = mcp__<server>__<tool>`; args = `rawInput`; result = `rawOutput` (string) |
   | Codex | `_meta.is_mcp_tool_call == true` | `rawInput.server`, `rawInput.tool`, `rawInput.arguments`; result = `rawOutput.result.structuredContent` |
   | Fallback | `title` | Claude `"<server>: <tool>"`, Codex `"mcp.<server>.<tool>"` |

   Keep the server name fixed to `s1` (no `_` or `.`) and use tool names `s1_delegate` / `s1_task` / `s1_thread`. That way both Claude's `mcp__s1__s1_delegate` and Codex's `mcp.s1.s1_delegate` can be split unambiguously.

2. **Structured results**: Both agents receive structured output. Codex surfaces `structuredContent` directly; Claude only gives text, requiring the bridge to put parseable JSON in `content` (which rmcp's `Json<T>` does by default).

3. **Approvals**: s1 tools prompt for approval in the `approval` tier (`other` on Claude, `execute` on Codex). If orchestration tools should run without prompting, the daemon can automatically answer `allow_once` in the decision layer using the matching rules above; never pick `allow_always` / `allow-with-updates` so rules are not persisted into the agent's configuration.

4. **Claude's deferred loading**: The model must call `ToolSearch` before using s1 tools, adding an extra round trip and an extra `kind: other` `tool_call` (recommended to hide in the UI). The upside is that tool schemas do not consume context until searched. When orchestration is enabled, naming the full tool name (`mcp__s1__s1_delegate`) in the prompt lets the model `select:` it directly.

5. **Lifecycle**: The bridge process starts with the session (`session/new` / `session/load`) and is killed when the agent exits without seeing stdin EOF. `s1-daemon mcp-bridge` must not rely on graceful shutdown for cleanup; all state should live in the daemon.

6. **Token**: Passing via `env` works and stays out of argv. It must be supplied again on `session/load` (ACP requires re-passing `mcpServers` on load), so the daemon needs to retain the token for the session's lifetime or mint a new one on load.

7. **Alternative path**: Both agents advertise `mcpCapabilities.acp: true`, i.e., MCP-over-ACP (`"type":"acp"`, letting the client serve MCP over the same ACP connection). That would eliminate the bridge process, Unix socket, and token. Not tested here; worth evaluating before M2.

---

## 6. Untested

| Item | Reason |
| :--- | :--- |
| Tool call timeouts (agent-side timeout corresponding to ARCHITECTURE §8.3's 60 s `wait` cap) | Probe returned immediately; no slow call was constructed |
| Multiple MCP servers / colliding tool names | Out of scope |
| HTTP transport and MCP-over-ACP | Out of scope |
| `env` leaking into argv under `CLAUDE_CODE_EXECUTABLE` | Based on adapter README; not tested directly |
| Where MCP `allow_always` rules persist | Option was not selected |
