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
- Mention a tool only where it is mounted. Instructions for a missing tool steer the model wrong.
- Expose a field only when a feature stands behind it.
- An optional parameter has no `null` branch in its schema. `s1_queue.beforeRunId` is the exception, where `null` means "to the end".
- An unknown value is an error, never a silent default.
- Before a paid eval run, use `--dry-run`. See [the eval README](../evals/mcp-tool-use/README.md).

## Delegated tasks

`queued → starting → running ⇄ waiting → completed | failed | interrupted | cancelled`

- `async` returns at once, and the child's end wakes the parent. `wait` blocks for up to 45 seconds and then turns into `async`.
- A task whose own children still run is not complete (`workState`).
- Each finished child wakes the parent. Children that finished in the meantime share one message with up to 16 KB of results. The rest is read with `task_status`. A result that was already read is not delivered again.
- A follow-up to a finished child, from the user or another agent, counts as a new task and wakes the parent too.
- Stopping the parent stops its children. A failing stop does not keep the others running.
- A thread with running children cannot be archived.
- `clientRequestId` makes every launch safe to retry.
- There is no limit on depth or number, except in [Projects](./ARCHITECTURE.md#projects).
- A child gets the tools and rules of its parent, except the pull request watch tools. Chats of a Project have their own.
- Marking a thread done takes effect at the end of its turn, and a failed turn or a new watch cancels it. Background work blocks it only when the agent said it waits for that work.

## Waking a Project

- A task wakes the lead when it passes for the first time and when it gets stuck, which includes a pull request closed without a merge. Sending work back, a repeated check and the later merge do not.
- What the lead still has to hear is saved with the stage (`passed`), so a restart loses nothing. Results within eight seconds share one message with up to 3,000 characters each and 12,000 in all. It gets a turn of its own.
- A task that only read needs no second model when the checkpoints of its turns show no change. Without Git, no edit in its chat counts as no change.
- In turns started by finished work the lead goes on three times (`went_on`). Then `project_tasks` refuses until the user writes.

## Work by weight

A Project names a `weight`, `workstream/weight.rs` picks agent, model and effort. Order: a named `target`, the Project's row, its model for chats, the machine's row, the default.

- Missing effort levels: the nearest one, or only the model.
- On `s1_thread_send`, or after a task was sent back twice, a chat goes up, not down. A named model stays.
- At 90 % of a limit, new work starts on the fallback. Agents that report no limits stay.
- Linked machines ignore it.

## How each agent gets the tools

Each agent session gets its own bearer token for `/mcp`, bound to the thread and its capabilities. The daemon stores a hash.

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
- The shell only sees this machine. To look at files elsewhere, delegate to an agent there. A listed project does not prove that a folder is readable.
- Only the user can link machines, choose permissions or approve a handoff. The agent proposes and gets a card.
- A machine that is briefly unreachable keeps its link. Ask for a new one only when it is missing, expired or revoked.
- Without a `projectId` the target is the one checkout of the same repository. With none or several, ask.
- A remote child belongs under the chat that started it. The parent follows it across restarts by machine, thread and run.
- `cloud` is a place of its own and cannot be combined with another machine.

## Tools that talk to the user

- `send_to_user` stores the text as an item, so it survives a reconnect. Its tool row is hidden unless it failed.
- `request_secret` shows a card with a title and fields. The values stay in the daemon's memory or in a one-time file with mode `0600`. They never enter a prompt, a log or the database. A steer or the end of the turn closes the card.
- `html_render` stores the page as an attachment and shows it sandboxed, without network. `path` and local images need full access. A project has `project_files` instead: it keeps a page and shows a card.
- `preview_*` drives a Chromium on the thread's machine with its own profile. The user's browser panel is separate. Page text is untrusted data.
- A pull request opened with `gh pr create` is linked automatically (`crates/s1-daemon/src/forge/created.rs`).
