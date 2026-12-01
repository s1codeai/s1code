# Spike B: ACP Compatibility Matrix

> **Date**: 2026-11-30
> **Scope**: ROADMAP "Spike B". Drive locally installable ACP adapters with a custom raw JSON-RPC client, measure real protocol behavior, and record replayable message fixtures.
> **Companion**: See [spike-c.md](./spike-c.md) for MCP injection and tool presentation.
> **Experiment Archive**: Paths under `spikes/acp/` in this document refer to the experiment code and redacted recordings in Git commit `1563bbc5e06b4489dbea648fcc0fc08727351bdc`.

---

## 1. Executive Summary

1. **Neither agent uses client terminals.** Even though the client declares `terminal: true`, across 36 recordings `terminal/*` was called 0 times. Claude runs Bash inside the Claude Code process; Codex runs commands inside Codex App Server. Command output is only available through the Zed-convention `_meta.terminal_info / terminal_output(_delta) / terminal_exit` extensions. The "`terminal/create` hard gate" envisioned in ARCHITECTURE §10.2 does not trigger on either agent.
2. **Both sessions default to "let the agent decide whether to ask".** Claude defaults to `auto`, Codex to `agent` (Auto review). The daemon must explicitly call `session/set_mode` after `session/new`, otherwise no permission requests arrive.
3. **The three permission tiers only align partially.** Claude's `default` / `acceptEdits` / `bypassPermissions` map roughly one-to-one to the three tiers. Codex has no "ask for every command" preset: `read-only` executes commands directly inside a read-only sandbox and only prompts on write operations; `workspace-write` does not prompt for commands inside the workspace either.
4. **`allow_always` scopes differ by agent, and some persist to disk.** Claude's `allow-with-updates` for shell commands writes to `<cwd>/.claude/settings.local.json`; for edits it is session-only. Codex exposes both `allow_session` (this session) and `allow_always` / `accept_execpolicy_amendment` (persistent) with the same `kind` (`allow_always`), distinguishable only by `optionId`.
5. **`tool_call` shapes diverge widely; normalization must be a per-agent incremental state machine.** Claude first emits a skeleton with `rawInput: {}` and a generic title, then fills it in over multiple updates, and its status never passes through `in_progress`. Codex starts at `in_progress`, omits `name` on edits and MCP calls, and reports deletions as `kind: edit` with `diff._meta.kind: "delete"`.
6. **Codex's "code mode" makes commands completely invisible to ACP.** In one test run, the model used a custom `exec` tool (writing JS in V8 that called `tools.exec_command`) to run `rm scratch.txt`. The client received neither a `tool_call` nor a permission request; it was only visible in Codex's own rollout logs.
7. `session/load`, `session/cancel`, and `session/set_mode` work on both agents; both can also negotiate ACP v2, but v2 drops `terminal/*`, `fs/*`, `session/set_mode`, and `session/load`.

---

## 2. Test Environment and Methodology

### 2.1 Adapter Selection

| Agent | npm Package (Used Here) | Version | Underlying CLI | Notes |
| :--- | :--- | :--- | :--- | :--- |
| Claude | `@agentclientprotocol/claude-agent-acp` | 0.113.0 | Bundled Claude Code 2.1.331 (`@anthropic-ai/claude-agent-sdk-darwin-arm64`) | `@zed-industries/claude-code-acp` 0.16.2 is marked deprecated on npm with a notice to migrate to this package |
| Codex | `@agentclientprotocol/codex-acp` | 2.12.1 | Bundled codex-cli 0.172.0 (`@openai/codex-darwin-arm64`) | `@zed-industries/codex-acp` 0.16.0 is deprecated with a notice to migrate to this package |

During the experiment, both adapters were installed in `spikes/acp/node_modules`, reusing already signed-in local accounts (Keychain for Claude, `~/.codex/auth.json` for Codex). `gemini` and `opencode` were not installed and not tested.

### 2.2 Driver

- `spikes/acp/driver/acp-client.mjs`: reads and writes raw line-delimited JSON-RPC, writing every frame verbatim in send/receive order to `.raw/<agent>-<scenario>.jsonl`.
- Client capabilities declared: `{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":true}`. The `execute-termmeta` scenario additionally adds `"_meta":{"terminal_output":true}`.
- The client implemented `terminal/create`, `terminal/output`, `terminal/wait_for_exit`, `terminal/kill`, and `terminal/release` (child-process execution with head truncation at a byte limit). `fs/*` returned `-32601`.
- `session/request_permission` answered according to each scenario's policy: `allow_once`, `reject_once`, `allow_always`, or held pending and answered `cancelled` during the cancel flow.
- Before each scenario, `driver/reset-sandbox.sh` rebuilt a disposable sandbox repository (`sandbox/<agent>/`, independent `git init`) from `sandbox-template/`. The sandbox is a tiny JS project: `src/math.js` (`mul` intentionally buggy), `test/math.test.js` (`node --test`, 1 failure), `NOTES.md` (two TODOs), and `scratch.txt` (for deletion).
- Cost control: Claude used `session/set_config_option` to switch to `model=sonnet`, `effort=low`; Codex used its default model `gpt-6.2-sol`, `reasoning_effort=low`. Each scenario sent only 1 prompt.

### 2.3 Isolation from Local User Configuration

Both adapters inherit local user configuration by default, which empirically alters behavior (see §3.7):

- Claude: the adapter hardcodes the SDK's `settingSources` to `["user","project","local"]`. A local `~/.claude` PreToolUse hook rewrote `grep` to `rtk grep`, causing a read-only command that should not prompt to trigger a permission request. During recording, `_meta.claudeCode.options.settingSources` was passed as `[]` on `session/new` / `session/load` to disable it. The adapter merges `_meta.claudeCode.options` into the SDK options.
- Codex: `~/.codex/hooks.json` similarly has a command-rewriting hook. During recording, `CODEX_CONFIG={"features":{"codex_hooks":false}}` disabled it. `~/.codex/AGENTS.md` could not be masked without touching credentials: setting a different `CODEX_HOME` would require symlinking `auth.json`, and token refresh could overwrite the user's local login. Therefore `Run plain shell commands; do not use the rtk wrapper.` was appended to Codex prompts. Some fixtures still show Codex reading `~/.codex/RTK.md` (redacted to `/home/user/.codex/RTK.md`).

### 2.4 Scenarios

| Scenario | Tier | Permission Reply | Purpose |
| :--- | :--- | :--- | :--- |
| `discover` | — | — | `initialize` + `session/new`; record capabilities, modes, and configOptions |
| `init-v2` | — | — | Handshake with `protocolVersion: 2` to observe v2 negotiation |
| `read-search` | approval | Allow once | Read files and search |
| `load` | — | — | `session/load` the previous scenario's session in a new process, then ask a follow-up |
| `edit-create` | approval | Allow once | Edit + create a file |
| `edit-patch` | approval | Allow once | Codex only: explicitly request editing with `apply_patch` |
| `patch-create-delete` | acceptEdits | Allow once | Codex only: create + delete with `apply_patch` |
| `execute` / `execute-termmeta` | approval | Allow once | Run tests; the latter declares `_meta.terminal_output` |
| `execute-allow-always` | approval | Allow always | Claude only: observe disk persistence of `allow_always` |
| `delete-reject` | approval | Reject | File deletion denied |
| `plan` | Claude approval / Codex acceptEdits | Allow once | Plan updates; Claude adds `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`, `CLAUDE_CODE_THINKING_DISPLAY=summarized` |
| `plan-mode` | Claude `plan` / Codex `collaboration_mode=plan` | Reject | Plan mode and the exit-plan prompt |
| `think` | approval, effort=high | — | Codex only: attempt to capture a thinking stream |
| `mcp` | approval | Allow once | Call the injected `s1_probe` (Spike C) |
| `mode-default` | Unset (session initial value) | Allow once | Edit + run tests |
| `mode-accept-edits` | acceptEdits | Allow once | Edit + run tests |
| `mode-full-access` | fullAccess | Allow once | Delete + `ls` |
| `cancel-streaming` | approval | — | `session/cancel` mid-stream |
| `cancel-permission` | approval | Hold pending | `session/cancel` while a permission request is pending |

See §3.5 for the `modeId` corresponding to "approval / acceptEdits / fullAccess".

---

## 3. Compatibility Matrix

| Agent | Version | Supported Methods (Observed) | Operations Prompting for Approval (`approval` tier) | Commands via Client Terminal | `tool_call` Fields: `kind` / `locations` / `content` / `rawInput` | `modes` ↔ Three Tiers | `session/load` | Major Quirks |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Claude | `claude-agent-acp` 0.113.0 + Claude Code 2.1.331 | `initialize`, `session/new`, `session/prompt`, `session/cancel`, `session/set_mode`, `session/set_config_option`, `session/load`, `session/request_permission`; also sends non-standard notifications `_auth/status_update`, `auth/status_update` | Edits and file creation (`edit`), non-read-only shell (`execute`, including `npm test`, `rm`, `touch`), MCP tools (`other`), exiting plan mode (`switch_mode`). Reading files and `grep` do not prompt | No. By default returns results only in `content` text; after declaring `_meta.terminal_output: true`, switches to `terminal_info/terminal_output/terminal_exit` extensions and delivers full output once at completion | `kind`: present, only `read/edit/execute/other/switch_mode` observed. `locations`: present on Read/Edit/Write. `content`: `diff` for Edit/Write, text for the rest. `rawInput`: always `{}` on the first frame, filled incrementally across updates. Also carries `name` (Claude tool name); status never passes through `in_progress` | `default`→`approval-required`, `acceptEdits`→`auto-accept-edits`, `bypassPermissions`→`full-access`; also `plan`, `auto` (session initial value) | Works; replays user messages, terminal-state `tool_call`s, and replies in order, and restores the previous mode | Inherits `~/.claude` user settings by default; shell `allow_always` writes to project `.claude/settings.local.json`; MCP tools are deferred-loaded and require `ToolSearch` first; no `TodoWrite` and no thinking text by default |
| Codex | `codex-acp` 2.12.1 + `codex-cli` 0.172.0 | Same as Claude; also emits `$/cancel_request` (after cancel, for an already-answered permission request), `_auth/status_update`, `auth/status_update` | Under `read-only`: shell write operations (`execute`), `apply_patch` (`edit`), MCP tools (`execute`, `_meta.is_mcp_tool_approval`), implementing a plan (`switch_mode`). Reads, searches, and `npm test` run directly inside the read-only sandbox without prompting | No. Puts `{"type":"terminal","terminalId":<toolCallId>}` in `content` but never calls `terminal/create`; output arrives via `_meta.terminal_output_delta` (default, streaming) or `terminal_output` (once declared), exit code via `terminal_exit` | `kind`: `execute/read/edit/switch_mode`. `locations`: only on commands parsed as file reads. `content`: `terminal` for shell, multiple `diff` entries for patches (with `_meta.kind: add/update/delete`). `rawInput`: `{command,cwd}` for shell, `{server,tool,arguments}` for MCP, absent on patches and parsed file reads. `name` appears only on shell (`exec_command`) | `read-only`≈`approval-required` (not equivalent), `workspace-write`≈`auto-accept-edits` (broader), `agent-full-access`→`full-access`; also `agent` (session initial value); plan mode lives in configOption `collaboration_mode` | Works; same replay shape, with terminal output replayed via `terminal_output_delta` | Commands in code mode are completely invisible; starts at `in_progress`, drops back to `pending` inside permission requests; permission requests may omit `title`; `tool_call_update` can arrive for IDs never announced by `tool_call`; no usable `update_plan` |

### 3.1 Handshake and Session

| Item | Claude | Codex |
| :--- | :--- | :--- |
| `initialize` round trip | ~0.4–0.7 s | ~0.4–1.5 s |
| `protocolVersion` | Request 1 → returns 1; request 2 → returns 2 | Same |
| `agentCapabilities` | `loadSession`, `promptCapabilities{image,embeddedContext}`, `mcpCapabilities{http,sse,acp}`, `sessionCapabilities{additionalDirectories,close,delete,fork,list,options,resume,status,systemPrompt{mode.override},title}`, `auth{logout,status}`, `providers`, `_meta.claudeCode.promptQueueing`, `_meta.steering` | `loadSession`, `promptCapabilities{image,embeddedContext}`, `mcpCapabilities{acp,http}` (`sse:false`), `sessionCapabilities{resume,list,close,delete,fork,options,title,additionalDirectories,systemPrompt}`, `auth{logout,status}`, `providers`, `_meta.steering` |
| `authMethods` | `[]` | `api-key` |
| `session/new` round trip (including MCP startup) | ~0.8 s | ~1.9 s |
| `session/new` response | `sessionId`, `modes`, `configOptions` (`model` / `effort` / `fast` / `ultracode` / `mode`) | `sessionId`, `models` (58 "model [reasoning tier]" combinations), `modes`, `configOptions` (`model` / `reasoning_effort` / `fast-mode` / `mode` / `collaboration_mode`) |
| Subsequent session notifications | `available_commands_update` × 2, `session_info_update` (title), `usage_update` (with `cost`) | `available_commands_update`, `session_info_update` (title is the full first prompt; `_meta.codex.threadStatus` is `idle` / `active` / `waitingOnApproval`), `usage_update` |
| `session/prompt` response | `stopReason` + `usage` + `_meta.quota` | Same |
| `session/set_mode` | Returns `{}`, then emits `config_option_update`; does not emit `current_mode_update` | Same |

Both agents push `_auth/status_update` and `auth/status_update` around `session/new`, containing account email and organization name (redacted in fixtures). The daemon must ignore unknown notifications and must not persist or log them verbatim.

### 3.2 `session/update` Types (Observed)

| Type | Claude | Codex |
| :--- | :--- | :--- |
| `agent_message_chunk` | ✓ (with `messageId`) | ✓ (with `messageId`) |
| `user_message_chunk` | Only during `session/load` replay | Only during `session/load` replay |
| `agent_thought_chunk` | Only appears when `CLAUDE_CODE_THINKING_DISPLAY=summarized` is set on the adapter process; otherwise thinking blocks are empty and omitted | Appeared twice in an early `read-only` run (reasoning summary headings); not preserved in the final fixtures after re-running scenarios. Did not reappear in the `think` scenario with `reasoning_effort=high` |
| `tool_call` / `tool_call_update` | ✓ | ✓ |
| `plan` | Only appears with `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`: generated as full-list replacements by `TaskCreate/TaskUpdate` hooks, often emitted twice in a row with identical content; `Task*` itself is not reported as a `tool_call` | Did not appear: model reported `update_plan` unavailable |
| `available_commands_update` | ✓ | ✓ |
| `config_option_update` | ✓ (after `set_mode` / `set_config_option`) | ✓ |
| `session_info_update` | ✓ | ✓ |
| `usage_update` | ✓ | ✓ |
| `current_mode_update` | Not observed | Not observed |

Neither agent sends plan-mode "plans" via `plan` updates; instead they arrive as `rawInput.plan` (full Markdown) and `content` text on a `switch_mode` permission request (see §3.3).

### 3.3 Permission Prompts (Tier × Operation)

"Prompts" means `session/request_permission` was received; parentheses list `toolCall.kind` and options (`optionId:kind`).

**Claude**

| Operation | `default` (`approval`) | `auto` (initial) | `acceptEdits` | `bypassPermissions` | `plan` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Read file (`Read`) | No | No | Not directly observed | — | — |
| Read-only shell (`grep`, `cat`, `git ls-files`) | No | — | No | — | No |
| Edit (`Edit`) / Create (`Write`) | Prompts (`edit`; `allow-once:allow_once`, `allow-with-updates:allow_always` "allow all edits during this session", `reject:reject_once`) | No | Not directly observed: model used Bash + python to edit instead | — | Plan file written to `~/.claude/plans/`, no prompt |
| Run command (`npm test`) | Prompts (`execute`; three options, `allow_always` labeled "don't ask again for npm test * commands") | No | Prompts (combined in one command with python edit) | — | — |
| Delete (`rm`) / Create empty file (`touch`) | Prompts (`execute`; only `allow-once` and `reject`, no `allow_always`) | — | — | No | — |
| MCP tool | Prompts (`other`; three options, `allow_always` labeled "don't ask again for S1 Probe commands") | — | — | — | — |
| Exit plan (`ExitPlanMode`) | — | — | — | — | Prompts (`switch_mode`; `exit-plan-default:allow_once`, `exit-plan-auto:allow_always`, `exit-plan-bypass:allow_always`, `reject:reject_once`) |

- Rejecting `ExitPlanMode` ends `session/prompt` with `stopReason: "cancelled"`, not `end_turn`.
- `allow_always` (shell) wrote `sandbox/claude/.claude/settings.local.json`: `{"permissions":{"allow":["Bash(npm test *)"]}}`. That is a persistent project-level rule, exceeding s1code's "allow for this session" semantics. Because `localSettings` was disabled during recording, whether subsequent calls in the same session skip prompting was not tested.
- `allow_always` on edits maps to an internal `setMode acceptEdits` (`destination: "session"`), effective only for this session (determined by reading adapter source `permissions/effects.js`, not separately tested).

**Codex**

| Operation | `read-only` (`approval`) | `agent` (initial) | `workspace-write` | `agent-full-access` | `collaboration_mode=plan` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Read / search (`cat`, `rg`, `sed -n`) | No | No | No | — | No |
| `apply_patch` edit | Prompts (`edit`, title "Edit files" with `locations`; `allow_once:allow_once`, `allow_for_session:allow_always` "don't ask again for these files", `cancel:reject_once`) | No | No (create + delete) | — | — |
| Shell file write (`python` / `perl`) | Prompts (`execute`; `allow_once`, `cancel`) | — | No | — | — |
| `touch` | Prompts (`execute`; `allow_once`, `accept_execpolicy_amendment:allow_always`, `cancel`) | — | — | — | — |
| Run command (`npm test`) | No (runs inside read-only sandbox) | No | No | — | — |
| Delete | Ran `rm` via code mode: neither `tool_call` nor prompt, rejected by sandbox | — | No (`apply_patch` delete) | No (`rm -- scratch.txt && ls`) | — |
| MCP tool | Prompts (`execute`, `_meta.is_mcp_tool_approval: true`, `toolCall` has no `title`; `allow_once`, `allow_session:allow_always`, `allow_always:allow_always`, `cancel:reject_once`) | — | — | — | — |
| Implement plan | — | — | — | — | Prompts (`switch_mode`, title "Implement this plan?"; `implement_plan:allow_once`, `revise_plan:reject_once`) |

- In Codex's `edit-create` scenario, the model ignored the instruction "do not use Shell" and wrote both files at once with `python3 -c`, so the permission request was `execute` rather than `edit`.
- Codex's `cancel` option is labeled "No, and tell Codex what to do differently" with `kind: "reject_once"`.

### 3.4 Command Execution and Terminals

| Item | Claude | Codex |
| :--- | :--- | :--- |
| Calls `terminal/create`, etc. | Never | Never |
| Without `_meta.terminal_output` declared | `content` starts as Bash's `description` text and ends with the full output text; `rawOutput` is the output string, prefixed with `Exit code N` on failure; status `failed` indicates non-zero exit | `content: [{type:"terminal", terminalId:<toolCallId>}]` + `_meta.terminal_info{cwd,terminal_id}`; output streams in chunks via `_meta.terminal_output_delta{data,terminal_id}`; finishes with `_meta.terminal_exit{exit_code,signal}` |
| With `_meta.terminal_output: true` declared | First frame already carries `terminal` content and `terminal_info`; pushes full `_meta.terminal_output` once at completion along with `terminal_exit`; `content` no longer holds text | Switches to `_meta.terminal_output`, still streamed in chunks |
| Real-time streaming | Non-streaming: output only arrives at completion | Streaming |
| Long commands | Claude Code blocks foreground `sleep` ("Blocked: sleep 30 followed by…"); the model switches to `run_in_background` and then reads `/tmp/...tasks/<id>.output` via `Read` | Not specifically tested |

Conclusion: `terminal: true` has no effect on either agent. To receive live command output, the client should declare `terminal_output_delta: true` in `clientCapabilities._meta` (adapter source shows both support append-style deltas) or `terminal_output: true`, and treat `terminalId` as a display-only ID rather than expecting a matching `terminal/create`.

### 3.5 Modes and the Three Permission Tiers

| s1code Tier | Claude `modeId` | Codex `modeId` | Notes |
| :--- | :--- | :--- | :--- |
| `approval-required` | `default` (Manual) | No equivalent; closest is `read-only` | Codex `read-only` = `approval_policy: on-request` + read-only sandbox: commands run inside the sandbox first and only request elevation when write access is needed; commands like `npm test` do not prompt |
| `auto-accept-edits` | `acceptEdits` | Closest is `workspace-write` | Codex also skips prompting for commands inside the workspace, broader than §10.1's "`execute` and `delete` wait for the user" |
| `full-access` | `bypassPermissions` | `agent-full-access` | Neither prompted in testing |
| — (session initial) | `auto` (Claude decides) | `agent` (Auto review) | Outside the three tiers; the daemon must set mode immediately after `session/new` |
| — (plan) | `plan` | configOption `collaboration_mode=plan` | Both exit plan mode via a `switch_mode` permission request |

Both agents also expose a `category: "mode"` entry in `configOptions` whose values match `availableModes`; ACP v2 removes `session/set_mode`, at which point `session/set_config_option` (`configId: "mode"`) replaces it. Codex's README mentions selecting "permission profiles" via `session/options`, which was not tested here.

### 3.6 `session/load` and `session/cancel`

**`session/load`** (`load` scenario: loading the `read-search` session in a fresh process):

- Both replay in order before responding to `session/load`: `user_message_chunk` → one terminal-state `tool_call` (with full `rawInput`) and one `tool_call_update` per tool (Codex replays terminal output via `terminal_output_delta`) → `agent_message_chunk`.
- Claude's response includes `modes` and `configOptions`, with `currentModeId` restored to the previously set `default`. Codex's response includes `models`, `modes`, and `configOptions`.
- Asking a follow-up after loading showed both agents remembered the files read in the prior turn.
- `mcpServers` passed to `session/load` are restarted (confirmed by `start` in the probe log).
- Both adapters also advertise `sessionCapabilities.resume` (without replay), not tested here.

**`session/cancel`**:

| Scenario | Claude | Codex |
| :--- | :--- | :--- |
| Cancel mid-stream | Ends within ~10 ms with `stopReason: "cancelled"`; emits only one extra `usage_update` beforehand | Ends within ~14 ms with `stopReason: "cancelled"`, `usage: null` |
| Cancel while a permission request is pending (client sends `session/cancel`, then replies `cancelled` to the pending request) | Tool finishes with `status: "failed"` and `_meta.claudeCode.nonExecutionKind: "user-rejected"`; `stopReason: "cancelled"` | First sends `$/cancel_request{requestId}` (targeting the already-answered request); tool finishes with `status: "failed"` and `terminal_exit.exit_code: null`; `stopReason: "cancelled"` |

ACP v1 has no `cancelled` tool status; both agents report cancelled tools as `failed`.

### 3.7 Other Quirks

- **User configuration inheritance**: Claude loads `~/.claude` settings, hooks, and `CLAUDE.md` by default; Codex loads `~/.codex` config, hooks, and `AGENTS.md`. In practice, hooks rewrote commands and changed prompting behavior: `rtk grep` is not on Claude's read-only allowlist so it triggered a prompt; after Codex rewrote file reads to `rtk read …`, they were no longer parsed as `kind: read`.
- **Claude deferred MCP tool loading**: MCP tools are absent from the initial tool list; the model must call `ToolSearch` first (reported as `kind: other`, `name: ToolSearch`). The same applies to `TaskCreate` / `ExitPlanMode`.
- **No `Grep` / `Glob` / `TodoWrite` in this Claude version**: `ToolSearch` does not find them; search runs via Bash `grep`. Setting `CLAUDE_CODE_ENABLE_TODO_TOOLS=1` surfaces `TaskCreate/TaskUpdate`.
- **Claude plan mode writes outside the workspace**: `Write` to `~/.claude/plans/<slug>.md`, without prompting, reported as `kind: edit`.
- **Claude `Edit` diffs are fragments**: `diff.oldText/newText` equal `old_string/new_string`, not the whole file. Full line-level hunks are in `_meta.claudeCode.toolResponse.structuredPatch`.
- **Claude background calls**: `_meta.quota.model_usage` includes `claude-haiku-5-5` (for title generation, etc.) even when the session model is `sonnet`.
- **Codex code mode**: rollout logs show the model has access to a custom `exec` tool (JS orchestrating `tools.exec_command`). Commands run through it produce neither ACP `tool_call` frames nor permission requests. One `rm` only failed to modify the workspace because of the `read-only` sandbox; under `agent-full-access` the same path would delete silently (not reproduced, inferred). Whether `CODEX_CONFIG` can disable code mode was not tested.
- **Codex status ordering**: MCP calls emit `tool_call(in_progress)`, then send a permission request (with `status: "pending"`), and after approval emit `in_progress` again.
- **Codex unannounced IDs**: plan-review uses `toolCallId` `plan-review:<uuid>`, which appears only in the permission request and subsequent `tool_call_update`, never in a `tool_call`.
- **Codex parsed file reads**: title is `Read file '<abs path>'`, `kind: read`, with `locations`, and without `rawInput` or `content`; the original command is lost, output appears only in `terminal_output_delta`, and `rawOutput` is `{exit_code}`. Compound commands (`cat … && rg …`) are not parsed and stay `execute`.
- **ACP v2**: both agents negotiate v2, changing `initialize` to `info` + `capabilities`. v2 drops client terminals, filesystem, `session/set_mode`, and `session/load` (replaced by `session/resume` + `replayFrom`), and the `session/prompt` response no longer marks end of turn. Only the v2 handshake was tested here.

---

## 4. Implications for the Tool Normalizer

### 4.1 General Rules

1. **Upsert by `toolCallId`**: create an entry on the first sighting of `tool_call`, `tool_call_update`, or `toolCall` inside a permission request. Codex has IDs that only appear in `tool_call_update`. Subsequent frames overwrite only the fields they include; `content` is replaced as a whole.
2. **Do not trust the first frame alone**: Claude's first frame carries placeholder titles like `Read File` / `Terminal` / `Edit` / `Preparing file…` and always has `rawInput: {}`. Real paths and commands arrive in later updates. An entry should not be displayed as a concrete action before the first non-empty `rawInput` or permission request arrives.
3. **Status normalization**: Claude only emits `pending → completed | failed`; "approved, running" must be inferred by the daemon from "permission granted" or "`rawInput` complete with no permission request". Codex starts at `in_progress` and temporarily drops back to `pending` inside permission requests. Under v1, `failed` may represent cancellation; disambiguate using `stopReason: "cancelled"` or Claude's `_meta.claudeCode.nonExecutionKind`.
4. **Precedence**: `name` (when present) > `kind` > `_meta` flags > `title` / `rawInput` parsing. Neither agent's `kind` ever reports `delete`, `move`, or `search`.
5. **Exit code and output**: for Codex, read `_meta.terminal_exit.exit_code` and `terminal_output(_delta)`; for Claude, do the same once `terminal_output` is declared, otherwise take output from `rawOutput`, parse `^Exit code (\d+)`, and fall back to `status`. Duration is computed by the daemon from frame arrival timestamps.
6. **Line-level diffs**: Codex's `diff` already provides per-file old/new text fragments with `_meta.kind`; for Claude's `Edit`, prefer `_meta.claudeCode.toolResponse.structuredPatch` (which includes `oldStart/oldLines/newStart/newLines`), falling back to computing from the `diff` fragment when absent.

### 4.2 Mapping Table

| Agent | Match Condition | Category / Action | Data Source |
| :--- | :--- | :--- | :--- |
| Claude | `name=Read` (`kind=read`) | `read_search` / `read` | `rawInput.file_path` or `locations[0]`; line count from `rawOutput` line-number prefixes |
| Claude | `name=Bash` (`kind=execute`) | Default `exec_command` / `execute`; fallback by parsing `rawInput.command`: `grep/rg` → `read_search/search`, `cat/head/tail/sed -n` → `read_search/read`, `ls/find/git ls-files` → `read_search/list`, standalone `rm` → `edit_diff/delete`, standalone `mv` → `edit_diff/move` | `rawInput.command`, `rawInput.description`; output per §4.1 |
| Claude | `name=Edit` (`kind=edit`) | `edit_diff` / `edit` | `diff` + `toolResponse.structuredPatch` |
| Claude | `name=Write` and `diff.oldText == null` | `edit_diff` / `create` | `diff.newText`; whether `oldText` is non-null when overwriting an existing file was not tested |
| Claude | `name=ToolSearch` (`kind=other`) | Recommend hiding, or `generic` / `call` | Internal tool-discovery step |
| Claude | `name` matching `mcp__<server>__<tool>` (`kind=other`) | If `server` is the s1 bridge and `tool ∈ {s1_delegate,s1_task,s1_thread}` → `delegation` / `delegate`; otherwise `generic` / `call` | `rawInput` holds tool arguments; result in `rawOutput` |
| Claude | `name=ExitPlanMode` (`kind=switch_mode`) | `plan` | `rawInput.plan`, `rawInput.planFilePath` |
| Claude | `plan` update | `plan` | `entries[].content/status/priority`; deduplicate adjacent identical frames |
| Claude | `agent_thought_chunk` | `thought` | Requires `CLAUDE_CODE_THINKING_DISPLAY=summarized` |
| Codex | `name=exec_command` and `kind=read` | `read_search` / `read` | `locations[0].path`; title `Read file '<path>'` |
| Codex | `name=exec_command` and `kind=execute` | Default `exec_command` / `execute`; apply the same `rawInput.command` fallback parsing as Claude (single simple commands only; compound commands stay `execute`) | `rawInput.command`, `rawInput.cwd`, `terminal_*` metadata |
| Codex | `kind=edit`, no `name`, `content` is `diff` | One entry per diff: `_meta.kind=add` → `create`, `update` → `edit`, `delete` → `delete` (`move` not observed) | `diff.path/oldText/newText` |
| Codex | `_meta.is_mcp_tool_call=true` (`kind=execute`, title `mcp.<server>.<tool>`) | Same MCP rules as Claude | `rawInput.server/tool/arguments`; result in `rawOutput.result.structuredContent` |
| Codex | `kind=switch_mode` or ID prefix `plan-review:` | `plan` | `rawInput.plan` from the permission request |
| Codex | code mode `exec` | Cannot be normalized: no frames emitted | Can only be avoided via prompt or configuration |

### 4.3 Cases Requiring Fallback to `title` / `rawInput`

- Claude's delete, move, search, and directory listing all run through `Bash`, requiring `rawInput.command` parsing.
- Codex's edits and MCP calls carry no `name` and must rely on `kind` + `content` type or `_meta.is_mcp_tool_call`.
- Codex's permission requests may omit `title` (MCP) or `rawInput` (`apply_patch`), so the approval UI must look up the matching `tool_call` entry by ID.
- Codex's `title` for shell is the raw command text (which may contain newlines and long scripts) and must be truncated in the UI; for parsed file reads it is an English sentence that should not be displayed directly, and should instead be converted to an action code plus path.

---

## 5. Impact on Daemon Design

| ARCHITECTURE Section | Current Spec | Recommendation |
| :--- | :--- | :--- |
| §9.1 Agent Registry | `command = "claude-code-acp"` / `"codex-acp"` | Update to `claude-agent-acp` (`@agentclientprotocol/claude-agent-acp`) and `codex-acp` (`@agentclientprotocol/codex-acp`); the old `@zed-industries/*` packages are deprecated |
| §9.2 Client Capabilities | Only declares `terminal: true` | `terminal: true` has no effect on either agent. Additionally declare `_meta.terminal_output_delta: true` to receive streaming output; thinking streams require setting `CLAUDE_CODE_THINKING_DISPLAY=summarized` on the Claude adapter process |
| §10.1 Three Tiers | Assumes `set_mode` maps one-to-one | Maintain per-agent mappings per §3.5; call `set_mode` immediately after `session/new`; document in the UI that Codex's `approval` tier is weaker than the spec definition |
| §10.2 Hard Gate | Relies on `terminal/create` | Neither agent calls it; hard guarantees can only rely on the agent's own mode plus sandbox / worktree. Codex's code mode can even bypass permission requests |
| §10.3 Allow for Session | "Daemon stores options and replies by `optionId`" | Viable, but do not blindly select by `kind=allow_always`: Claude shell's `allow-with-updates` and Codex's `allow_always` / `accept_execpolicy_amendment` persist to disk. Have the daemon maintain its own session allowlist and always reply `allow_once` to the agent; pass through only optionIds confirmed to be session-scoped (Codex `allow_session` / `allow_for_session`, Claude edit `allow-with-updates`) |
| §8.1 `env` | Example uses object `{ "S1_BRIDGE_TOKEN": … }` | ACP `env` is an array `[{name, value}]`; see spike-c |
| §9.3 Normalization | "Prefer standard ACP fields" | Add §4's upsert and per-agent rules; `name` is more reliable than `kind` |
| User configuration | Not mentioned | Decide whether to inherit the user's `~/.claude` / `~/.codex` config. Inheriting matches user expectations better, but hooks alter prompting and normalization. Claude can control this via `_meta.claudeCode.options.settingSources`; Codex only offers partial control (`CODEX_CONFIG`) |
| Protocol version | Not mentioned | Pin to v1 for now: v2 removes `set_mode` / `load` / terminal that the daemon relies on. Design the abstraction around "mode as config option" and "load as resume+replay" to ease a future switch |

---

## 6. Fixtures

### 6.1 Location and Format

Recordings in the archive commit live at `spikes/acp/fixtures/<agent>-<scenario>.jsonl`, one JSON object per line:

```json
{"dir":"c2a","t_ms":0,"msg":{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}}
```

- `dir`: `c2a` for client-to-agent, `a2c` for agent-to-client.
- `t_ms`: milliseconds relative to the first frame.
- `msg`: raw JSON-RPC object, keeping field order and content verbatim (aside from the §6.3 redactions).
- Each file starts at `initialize` and runs through the final update; every request has a matching response (verified by `driver/check-fixtures.mjs`).

### 6.2 Inventory (36 Files)

| File | Frames | `stopReason` |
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

`codex-delete-reject.jsonl` captures the code-mode invisibility issue: text reply only, no `tool_call`.

### 6.3 Redaction Rules

`driver/redact.mjs` runs ordered string replacements on each raw line, validates every line with `JSON.parse`, and scans for leftovers:

| Original | Replaced With |
| :--- | :--- |
| Sandbox absolute path `…/spikes/acp/sandbox/<agent>` | `/work/sandbox` |
| Hyphenated form of the path above (Claude project directory name) | `-work-sandbox` |
| Probe log path `…/spikes/acp/.raw/*.probe.log` | `/work/logs/probe.log` |
| Probe binary `…/mcp-probe/target/release/s1-mcp-probe` | `/work/bin/s1-mcp-probe` |
| `spikes/acp` directory | `/work/spike` |
| Repository root and its hyphenated form | `/work/repo`, `-work-repo` |
| System temporary directory (including `/private` prefix) | `/tmp/agent` |
| User home directory and its hyphenated form | `/home/user`, `-home-user` |
| Injected test token `s1tok_spike_7f3a9c` | `s1tok_fixture` |
| Any email address | `user@example.com` |
| Hostname, computer name | `host` |
| Local username surrounded by quotes, slashes, or spaces | `user` |

Preserved unchanged: session IDs, message IDs, tool call IDs (random values), model names, subscription tier labels (such as `Claude Ultra`, `ChatGPT Pro`), installed user skills list (`available_commands_update`), and the contents of `~/.codex/RTK.md` read by Codex.

### 6.4 Replay Notes

- The replayer branches on `dir`: `a2c` frames are emitted by the fake agent, and `c2a` frames assert against the client under test. If client-generated request IDs differ from the recording, map them sequentially rather than matching literally.
- Replies to `session/request_permission` (`c2a` responses) reflect the policy used during recording. When testing new decision logic, assert only that `optionId` is in `options` rather than matching the recorded choice.
- `t_ms` can be used to simulate timing (e.g., issuing cancellation mid-stream).

### 6.5 Reproduction

Run in a checkout of the archive commit.

```sh
cd spikes/acp
npm install
cargo build --release --manifest-path mcp-probe/Cargo.toml
driver/run-all.sh
```

The script writes unredacted raw recordings to `spikes/acp/.raw/`, which is excluded by the experiment project's `.gitignore`.

---

## 7. Untested and Limitations

| Item | Reason |
| :--- | :--- |
| `gemini`, `opencode` | Not installed locally and require sign-in |
| Whether Claude's `Edit` tool skips prompting under `acceptEdits` | Model chose Bash to edit instead of `Edit`; not re-run |
| Diff shape when Claude `Write` overwrites an existing file | Not covered by scenarios |
| `move` action | Never emitted by either agent |
| `session/resume`, `session/close`, `session/list`, `session/fork`, `session/options` | Outside the method list required for this spike |
| Whether subsequent prompts are skipped in the same session after `allow_always` | Claude `localSettings` was disabled during recording; Codex option was not selected |
| Whether Codex code mode can be disabled via config | No confirmed config key found; not tested |
| Conditions for Codex to reliably emit `agent_thought_chunk` | Observed only once sporadically; not reproduced |
| ACP v2 session flows for both agents | Only the handshake was tested |
| MCP-over-ACP (both advertise `mcpCapabilities.acp`) | Out of scope; see spike-c |
| Single recording per agent per scenario | Model behavior is nondeterministic; re-running the same prompt may choose different tools |
