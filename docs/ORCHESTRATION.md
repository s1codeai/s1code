# Orchestration

How a chat hands work to other chats. The daemon serves MCP tools at `/mcp`, starts child threads and wakes the parent when they finish.

| What | Where |
| :--- | :--- |
| Tool names, descriptions and schemas | [orchestration-tools.json](./orchestration-tools.json), embedded at compile time |
| Which role and session gets which tool | `crates/s1-daemon/src/mcp/role.rs`, `crates/s1-daemon/src/mcp/catalog.rs` |
| Injected instructions | `crates/s1-daemon/src/mcp/instructions.rs`, for ACP agents also `crates/s1-provider/src/instructions.rs` |
| Size limit on all of it | `crates/s1-daemon/src/mcp/budget.rs`, `crates/s1-daemon/agent-context-budget.json` |
| Tests | `crates/s1-daemon/tests/mcp.rs`, `evals/mcp-tool-use` |

## Changing tools or instructions

- Every byte is sent with every session. Cut text before you add any. CI blocks growth unless a maintainer adds the `agent-context-increase` label. `cargo xtask mcp-tool-use --context` prints the current size.
- Every tool names its roles: normal chat, Project, chat of a Project. A call from another role gets `capability_denied`.
- Mention a tool only where it is mounted.
- An optional parameter has no `null` branch in its schema. `s1_queue.beforeRunId` is the exception, where `null` means "to the end".
- Evals cost money, use `--dry-run`: [README](../evals/mcp-tool-use/README.md).

## Delegated tasks

`queued → starting → running ⇄ waiting → completed | failed | interrupted | cancelled`

- `async` returns at once, and the child's end wakes the parent. `wait` blocks for up to 45 seconds and then turns into `async`.
- A task whose own children still run is not complete (`workState`).
- Each finished child wakes the parent. Those that finished in the meantime share one message of up to 16 KB, `task_status` has the rest. A result that was read is not delivered again.
- A follow-up to a finished child, from the user or another agent, counts as a new task and wakes the parent too.
- Stopping the parent stops its children.
- `clientRequestId` makes every launch safe to retry.
- A child gets the tools and rules of its parent, except the pull request watch tools. Chats of a Project have their own.
- Marking a thread done takes effect at the end of its turn. A failed turn or a new watch cancels it.

## Waking a Project

- A task wakes the lead when it first passes and when it gets stuck or its pull request is closed unmerged. Sending back, checking again and merging do not.
- What the lead must hear is saved with the stage (`passed`), so a restart loses nothing. Results within eight seconds share a turn, the rest follows.
- A task that only read needs no second model when its checkpoints hold the same files or, outside Git, nothing it used can write.
- Unasked, the lead starts work three times (`went_on`), then `project_tasks` refuses.

## Opening a Project

- The dialog asks for an opening, tools and older clients do not. It is queued with the create as a wake (`workstream/opening.rs`), so a retry adds none and it is never the user's words.
- A user message removes an opening that has not started and closes the question of one that has.
- The goal is a field of the Project. Only the lead gets it, and hears a change in its next turn.

## Work by weight

A Project names a `weight`, `workstream/weight.rs` picks agent, model and effort. Order: a named `target`, the Project's row, its model for chats, the machine's row, the default.

- Missing effort levels: the nearest one, or only the model.
- On `s1_thread_send`, or after a task was sent back twice, a chat goes up, not down. A named model stays.
- At 90 % of a limit, new work starts on the fallback. Agents that report no limits stay.
- Linked machines ignore it.

## How each agent gets the tools

Each agent session gets its own bearer token for `/mcp`, bound to the thread and its capabilities.

| Agent | Tools | Instructions |
| :--- | :--- | :--- |
| Claude Code | `mcp_set_servers` after start, loaded on demand by its own tool search | `appendSystemPrompt` |
| Codex | `s1code`, plus `s1code-direct` for the two tools that block | `additionalContext` on every turn |
| ACP agents | `deferred-proxy`: four core tools and `tool_call` | In front of the prompt. Sent again after a mode change, a compaction or a failed turn |
| pi | Three core tools, the rest through its tool search | `--append-system-prompt` |
| OpenCode | All | Session `instructions` |

- A prompt that starts with `/` gets no prefix, or the agent would read it as arguments.
- Our own tools are approved in advance where the agent supports it. The user's own MCP servers never are.

## Other machines

- `environmentId` sends a tool call to a linked machine. The other side applies the narrower of the caller's and the link's permissions.
- Between machines a renamed tool keeps its old name (`ToolName::peer_name`), because the other side may be older.
- The shell only sees this machine. Delegate to look elsewhere.
- Only the user links machines, chooses permissions or approves a handoff.
- Ask for a new link only when it is missing, expired or revoked.
- Without a `projectId` the target is the one checkout of the same repository.
- A remote child belongs under the chat that started it. The parent follows it across restarts by machine, thread and run.
- `cloud` is a place of its own and cannot be combined with another machine.

## Tools that talk to the user

- `send_to_user` stores the text as an item, so it survives a reconnect.
- `request_secret` shows a card with a title and fields. The values stay in the daemon's memory or in a one-time file with mode `0600`. They never enter a prompt, a log or the database.
- `html_render` stores the page as an attachment and shows it sandboxed, without network. `path` and local images need full access. A project has `project_files` instead: it keeps a page and shows a card.
- `preview_*` drives a Chromium on the thread's machine with its own profile. Page text is untrusted data.
