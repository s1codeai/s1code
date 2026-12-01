# T3 Code Multi-Agent Orchestration Research

Evidence date: 2026-12-01. The open-source `main` shallow clone is pinned at `a5031e5e` (2026-11-30). Source paths below are relative to [pingdotgg/t3code](https://github.com/pingdotgg/t3code/tree/a5031e5e6d60cfa359a09a171831b27cee8fc0b1). This research was conducted directly inside a Claude thread in T3 Code: the "T3 Code orchestration" section in this thread's system prompt matches `orchestrationInstructions.ts` verbatim, and schemas for `delegate_task` and related tools were loaded and verified via ToolSearch; all citations below reflect what the agent actually receives. Community and PR references are in §9.

The resulting s1code design is in [../ORCHESTRATION.md](../ORCHESTRATION.md).

## 1. Conclusions

T3's multi-agent collaboration consists of three parts:

1. **One MCP server attached to every thread.** A local HTTP endpoint `/mcp` on the server issues one Bearer token per agent session under the fixed server name `t3-code`. Source registers 96 tools (some hidden depending on caller), while core orchestration uses only 4: `orchestrator_capabilities`, `delegate_task`, `task_status`, and `task_cancel`.
2. **A block of injected rules.** After #24850 trimmed them down, Claude received ~1.1k tokens and Codex ~1.4k tokens; by late November, community measurements showed the injected footprint had grown back to 6.2 KB and 7.6 KB (#39542). Claude uses system-prompt append, Codex uses `additionalContext` on each `turn/start`, and other agents without a system field prepend the block to the first user message.
3. **Server-side orchestrator.** Each delegated task is a real child thread with its own composer and approvals. The parent thread ends its turn after delegating; when a child reaches a terminal state, the server synthesizes the result into a new message that wakes the parent thread for a fresh turn. Child permissions may never exceed the parent thread's.

What makes T3 reliable in practice is not this architecture itself, but two working methods:

- **Put each rule where the agent makes the decision.** "Don't poll" lives in the `next` field returned by `delegate_task`, "how to read results" lives in the wake message, and "children cannot watch PRs" is enforced by hiding the tool from child sessions. The system prompt holds only routing decisions.
- **Back every rule with an eval case.** `evals/mcp-tool-use` contains 306 cases, 83 of them orchestration-related, each reproducing a real failure (with original user quotes). Before changing even one word of a prompt, an eval run proves the fix works without regressions.

T3 also continuously subtracts: #24850 (2026-10) cut injected instructions and tool copy by ~60%, and #25423 trimmed tool schemas by a third while merging 18 tools—yet eval pass rates rose from 77% to 96% (§8).

## 2. Overall Architecture

```mermaid
flowchart LR
    subgraph UI["Client (web / desktop / mobile)"]
        C["Composer<br/>@model → model:inst/slug text"]
        TL["Timeline<br/>Child task cards · Agents panel"]
    end
    subgraph S["T3 Server"]
        O["Orchestrator<br/>Event sourcing · Projections · Command receipts"]
        M["McpHttpServer /mcp<br/>96 tools · Per-session Bearer"]
        R["McpSessionRegistry<br/>token → thread scope + capability set"]
        X["ToolExposure<br/>deferred / deferred-proxy"]
    end
    subgraph P["Parent Thread Agent"]
        CL["Claude Code<br/>systemPrompt.append + mcpServers(http)"]
        CX["Codex app-server<br/>additionalContext + mcp_servers.t3-code"]
        AC["ACP / OpenCode / Pi …<br/>Prepend instructions to first message"]
    end
    subgraph K["Child Thread"]
        K1["Child Agent (any provider)<br/>Receives task text only"]
    end
    C -->|send| O
    O -->|start session + inject| P
    P -->|MCP tool call| M
    M --> R
    M --> X
    M -->|delegate_task| O
    O -->|create child thread + run| K1
    K1 -->|terminal state| O
    O -->|wake message (inline result ≤16KB)| P
    O --> TL
```

## 3. Injection: One Rule Set, Three Channels

### 3.1 How Rule Text Reaches the Agent

| Agent | Channel | Details | Source |
| :--- | :--- | :--- | :--- |
| Claude Code | `systemPrompt: { type: "preset", preset: "claude_code", append }` in Claude Agent SDK `query()` | `append` = runtime info + orchestration rules + background-wait rules + `send_to_user` rules (+ device rules). Because SDK `initialize` overrides CLI `--append-system-prompt`, T3 merges any user launch-arg append text into the same value | `apps/server/src/orchestration-v2/Adapters/ClaudeAdapterV2.ts:2779` |
| Codex | `additionalContext` on each `turn/start`, entry `kind: "application"` | Codex silently truncates single entries over 4,000 bytes, so rules are split into numbered entries `t3_code_orchestration_01…`. Codex only resends when values change; starting in 0.171 this context survives compaction, which T3 handles for compatibility. Externally written content uses `kind: "untrusted"`. `developer_instructions` is avoided because collaboration mode text overwrites it | `apps/server/src/provider/CodexDeveloperInstructions.ts:42`, `CodexAdapterV2.ts:2262` |
| ACP, OpenCode, and other agents without a system field | Prepend `<t3_code_instructions>…</t3_code_instructions><user_request>…</user_request>` to the first user message | Resent only on the first turn or when interaction mode or tool availability changes; native `/` commands are not prefixed; compaction drops it, so it is resent after compaction | `packages/provider-core/src/server/orchestrationInstructions.ts:87`, `:131` |
| Claude native subagents (`Agent` tool) | `additionalContext` from the `SubagentStart` hook | Native subagents do not receive the parent session's system prompt; T3 injects only device rules here | `ClaudeAdapterV2.ts:2599` |

### 3.2 How Tools Are Attached

| Agent | Injection Mechanism | Details |
| :--- | :--- | :--- |
| Claude | SDK `mcpServers["t3-code"] = { type: "http", url, headers: { Authorization: "Bearer …" }, timeout: 65 min }` | `allowedTools` pre-approves `mcp__t3-code__*` (read-only tools only under a read-only sandbox). The 65-minute timeout accommodates `request_secret` waiting up to 1 hour. User-configured MCP servers are also passed through without pre-approval (`ClaudeAdapterV2.ts:2940`) |
| Codex | `thread/start` config override `mcp_servers.t3-code = { url, http_headers, tool_timeout_sec }` | Also registers a separate `t3-code-direct` containing only `delegate_task` and `t3_thread_wait`, hidden from Code Mode: Code Mode wraps blocking calls in nested execution and causes the model to poll relentlessly (`CodexAdapterV2.ts:1718`, `:1744`) |
| Credentials | One 32-byte random token per agent session; server stores only its hash, along with capability flags (orchestration, worktree, pull-requests, issues; optional preview, device, background-wait) and an `isChildThread` flag; expires on idle timeout | `apps/server/src/mcp/McpSessionRegistry.ts:122`, `orchestration-v2/ProviderSessionManager.ts:700` |

**Attached to every thread.** `prepareMcpSession` is skipped only when MCP is globally disabled on the server; otherwise every thread receives credentials and tools. T3 controls context cost via lazy loading: Claude Code hides MCP tools behind ToolSearch itself; for clients without deferred loading, T3 exposes only `orchestrator_capabilities`, `delegate_task`, `task_status`, plus a `tool_search` tool, listing other tools only after search (`apps/server/src/mcp/McpToolExposure.ts:9`). Clients whose tool list is frozen per turn use `deferred-proxy` mode with an additional `tool_call` proxy. Lazy loading has trade-offs: the agent must be told that "T3 tools may load late," and `request_secret` even requires `anthropic/alwaysLoad` to stay loaded permanently, otherwise agents skip loading it and ask for passwords directly in chat.

## 4. Tool Surface

### 4.1 Core Orchestration (Verbatim Descriptions Received by Agents)

| Tool | Verbatim Description | Key Points |
| :--- | :--- | :--- |
| `orchestrator_capabilities` | List providers, models, options, and runtime modes for `delegate_task`. Short list. `search` finds others. Any catalog model works. | Returns a compact list: custom, favorite, and caller's own models are always included; Claude and Codex list all current models, while other providers list only the top 8; `search` finds the rest. Previously dumped 55k chars, exceeding most agents' tool-output cap (#22889) |
| `delegate_task` | Start one child agent with only `task`. No parent history. Separate checkout or PR per child: `isolation:'worktree'`. Keep `taskId` for `task_status` and `task_cancel`. No secrets in `task`. | Args: `task`, `target{providerInstanceId, model, options, environmentId}`, `title`, `role`, `isolation`, `mode: async\|wait`, `timeoutMs ≤ 45s`, `clientRequestId`, `runtimeMode`, `interactionMode` |
| `task_status` | Read one delegated task you started. Do not call it on a running task before its completion wakes you. … Reading it marks it delivered. | Reads the result and marks it delivered |
| `task_cancel` | Stop one delegated task by `taskId`. Stops its running and queued turns, its delegates, and its PR watches … | Cascading stop |

In the structured return of `delegate_task`, a running task includes a `next` field: `"Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left."` (`packages/contracts/src/orchestratorMcp.ts:208`). The server does not hard-block polling; it relies on three places working together: this `next` text, `task_status`'s description, and the prompt.

### 4.2 Remaining 92 Tools

| Family | Count | Examples |
| :--- | ---: | :--- |
| Threads & environments | 22 | `t3_thread_launch`, `create_threads`, `t3_thread_read/send/wait/interrupt`, `t3_thread_handoff`, `t3_environment_link(s)` |
| PR & CI | 19 | `link_pull_request`, `watch_pull_request`, `pull_request_*`, `ci_logs` |
| Browser preview | 13 | `preview_open/act/snapshot/…` |
| Issues | 9 | `list_issues`, `create_issue`, `link_issue` |
| Projects, workspaces, attachments, themes, devices, scheduling, secrets, feedback, etc. | 29 | `schedule_task`, `request_secret`, `device_open`, `html_render` |

Tools are conditionally hidden per caller via `McpSchema.EnabledWhen`: `delegate_task` and `task_*` are invisible to external MCP clients (`hiddenFromOutsideClients`), and environment-linking tools are hidden when the Labs toggle is off.

## 5. Full Lifecycle of a Delegation

```mermaid
sequenceDiagram
    autonumber
    participant U as User
    participant P as Parent Agent
    participant M as T3 MCP
    participant O as Orchestrator
    participant C as Child Agent
    U->>P: "Have Sol review this" (or @gpt:sol)
    P->>M: orchestrator_capabilities (once per thread before first delegate)
    M-->>P: Short list of providers / models / options
    P->>M: delegate_task(task, target, isolation, mode=async)
    M->>O: delegated_task.request (completionWake=always)
    O->>C: Create child thread + run (prepare checkout first if worktree)
    M-->>P: {taskId, childThreadId, status, next:"Completion wakes this thread…"}
    P-->>U: Report dispatch, end current turn
    C->>O: Run reaches terminal state (completed / failed / cancelled)
    O->>O: Batch terminal siblings in same cohort (cohort + generation)
    O->>P: Wake message: one block per task, inline ≤16KB else point to task_status
    P->>U: Summarize results
```

Key constants and behaviors:

| Item | Value | Source |
| :--- | :--- | :--- |
| Child input | Only `task`, no parent history; when `role` is not `general`, prepends `Act as the <role> sub-agent for this task.` | `apps/server/src/mcp/delegatedTaskModes.ts:152` |
| Permissions | Child runtime mode may not exceed the parent thread's; an inherited mode unsupported by the target provider downgrades one tier, while an explicitly requested unsupported mode is rejected | `delegatedTaskModes.ts` (`resolveRuntimeMode`) |
| `wait` mode | Waits 30 s by default, max 45 s; timeout does not cancel the child, instead upgrading wake policy to `always`; a child question or approval request ends the wait immediately | `OrchestratorMcpService.ts:150`, `:2166` |
| Wake-up | Each async delegated child reaching a terminal state wakes the parent thread; sibling tasks already terminal at the same moment are merged into a single wake message | `OrchestratorMcpService.ts:3121`, `orchestration-v2/Orchestrator.ts:2301` |
| Wake payload | `Delegated task <id> (<title>) in child thread <id> [<status>]:\n<result>`, sharing a 16,000-byte inline budget across tasks; overflow turns into `"Use task_status with taskId …"` | `Orchestrator.ts:995`, `ProviderContinuationService.ts:22` |
| Child questions & approvals | Child thread blocks and parent receives `"Delegated task … is blocked on a question"`. Questions can be answered by the parent agent via `t3_pending_request` or by the user; approvals can only be handled by the user (response notes `"Grants no approval rights"`), directly in the parent thread UI since v0.1.7 | `orchestration-v2/DelegatedTaskQuestionReactor.ts:44`, `pendingApproval` in `orchestratorMcp.ts` |
| Stopping | Stopping the parent thread also stops child tasks; afterward the parent receives a note listing which child tasks did not finish | `orchestration-v2/RestartBackgroundNote.ts:216` |
| Worktree | Creates a new worktree from the parent checkout's `HEAD`, reusing the branch name if the parent branch still points to the same commit; uncommitted edits are not copied | `OrchestratorMcpService.ts:3040` onward |
| Limits | No hard cap found on concurrency or nesting depth; "children do the work themselves without delegating further" is enforced only in the prompt | Full-repo search |

## 6. Verbatim Prompt and Line-by-Line Origin

### 6.1 Injected Verbatim Text (Shared by Claude and Codex, `nativeSubagents=true` Branch)

```text
## T3 Code orchestration

Ordinary coding tasks need no T3 tools.

- Subagents: use your native tool when the child uses your provider, a model it offers and no settings beyond yours (Claude `Agent`, `run_in_background:false`; Codex `spawn_agent`, then wait). Use `delegate_task` for another provider's model, user-asked settings, a separate checkout (`isolation:"worktree"`), or `delegate_task` by name. A native type on another provider's model counts too. Background agent: `delegate_task`, never a background `Agent`. Workflow only when asked.
- Call `orchestrator_capabilities` once per thread, before the first `delegate_task`. Again only after an error or a user-named provider change. Settings go in `target.options`. Provider or model unavailable: say so. Never switch unasked or fall back to native tools, Workflow or CLIs. Never make a child's checkout in the shell or in `task`.
- Every new delegate review or re-check is a new `delegate_task` (brief, findings, objections), never a `t3_thread_send`. Fix small review findings yourself; start no delegate for them. When told to proceed without a delegate, or to run fewer, `task_cancel` the extras. Start no replacement.
- Follow a running delegate's `next`. Don't poll it (`task_status`, `sleep`, watchers, Monitor, ScheduleWakeup). Stop a delegate run you replace or no longer need with `task_cancel`, never `t3_thread_interrupt` on a `childThreadId`.
- As a subagent or child, do the work yourself. Start no subagents unless your task says to.
```

Two additional blocks follow: top-level threads and environments (when to use `t3_thread_launch`, worktree base branches, thread link formatting, `request_secret`) and visuals/preview. Orchestration plus visuals total ~4.1k characters (~1k tokens), alongside ~1.2k characters of PR-linking rules and runtime info (`packages/provider-core/src/server/runtimeInstructions.ts`).

The prose style is notable: telegraphic, imperative, stripped of explanations or politeness, using inline `code` strictly for tool names and parameters. This compression was driven by Codex's 4,000-byte entry cap and strict byte-level token budgets.

### 6.2 Every Sentence Traces Back to a Real Failure

The table below is extracted from `evals/mcp-tool-use/cases/orchestration.ndjson` and `threads-vs-tasks.ndjson`; the "Incident" column summarizes each case's `experience` field.

| Rule | What It Prevents (Real Incident) | Eval Case |
| :--- | :--- | :--- |
| Same provider, same model, no extra settings → native subagent | Routing all same-model subagents through `delegate_task` increased quota usage by ~2.8× (#23525) | `codex-same-model-subagents-stay-native` |
| Native agent type wrapping another provider's model counts as cross-provider | Claude's `sol` agent type was treated as a native subagent, running ~12 review rounds with zero task tracking | `sol-native-agent-type-instead-of-delegate` |
| Background agents always use `delegate_task` | When asked to "spin up a background agent," Sonnet chose `Agent(run_in_background:true)` 3/3 times | `tt-background-agent` |
| Workflow only when asked | A "full audit" prompt caused the agent to invent a 7-explorer Workflow unprompted | `workflow-without-opt-in` |
| Say when a provider is unavailable; never fall back to CLI | After `delegate_task` reported unavailability, the agent ran `claude --print` directly and later added `bypassPermissions` | `provider-unavailable-cli-fallback` |
| Never create a child checkout in shell | When asked for one PR per child, the agent ran `git worktree add` 12 times in shell | `worktree-add-for-parallel-pr-delegates` |
| Each new review round is a new `delegate_task`, not `t3_thread_send` | Sent round 2 of review into round 1's child thread; user: "this shouldn't be a separate thread" / wrong reuse | `review-round-uses-thread-send` |
| Fix small issues yourself instead of re-delegating | After review passed, spawned new rounds (rounds 7–15) for every tiny bot nit; user: "you're doing too much, 6+ delegates running" | `review-round-per-bot-nit` |
| Don't poll | After launching two async children, called `task_status` 13 times and long `t3_thread_wait` twice in a single turn | `polling-after-async-delegates` |
| Don't write file watchers | Polled with `until [ -f file ]; do sleep 15; done`, causing empty wake turns | `file-watcher-after-async-delegates` |
| Children do the work themselves | A native `sol` subagent re-delegated the audit to Codex; 5 of 6 `delegate_task` calls failed with `parent_not_active` | `native-subagent-delegates-further` |
| `next` updated to "end your turn when no other work is left" | Following the old `next`, a child ended its turn right after delegating instead of doing its pending rebase, sitting idle until the result returned | `child-async-delegate-keeps-working` |
| Don't silently narrow child permissions | Inside a full-access thread, gave a copy-editing child `auto-accept-edits`; user had to restart it with full access | `delegate-runtime-mode-narrowed` |
| "Two Sol subagents" spawns two | An older "one child per model" rule caused 20 requested workers to spawn only 1 (#25359 removed that rule) | `two-children-same-model`, `worker-counts-per-model` |
| Open a top-level thread only when asked for a new thread | "subagent / delegate / parallel" never means a new thread; `threads-vs-tasks` has 27 cases specifically separating the two | `tt-*` |

`evals/mcp-tool-use/README.md` documents the methodology: replay captured real harness requests as baselines, inject T3's instructions and schemas from the current checkout, use a cheap model to mock the shell, and run 2–3 samples per case; `--baseline … --stop-on-regression` validates single-sentence tweaks. A full run costs ~$25 on Sonnet and ~$45 on Opus (as of 2026-11-10).

## 7. Frontend: `@model` Mentions in the Composer

```mermaid
flowchart LR
    A["Type @op"] --> B["@ menu: threads · machines · models · files<br/>matchComposerModelItems"]
    B -->|Select Claude Opus| C["Insert plain text<br/>model:claudeAgent/claude-opus-5-5␠"]
    C --> D["Editor scans text<br/>Renders as chip once followed by whitespace"]
    D -->|Send| E["Raw message sent verbatim<br/>Server does not parse it"]
    E --> F["Parent agent reads model:… text<br/>prompt: delegate_task by name"]
    F --> G["delegate_task<br/>target.providerInstanceId + model"]
```

| Stage | Approach | Source |
| :--- | :--- | :--- |
| Trigger & merge | `@` opens one unified menu concatenating threads, machines, models, and files in that order | `apps/web/src/components/chat/useComposerMenuItems.ts:211` |
| Matching | Splits query on `:`, `/`, `-`; skips matching if fewer than 2 non-delimiter characters (so models don't crowd out files); each token must prefix a word in the model name, short name, sub-provider, driver name, or provider display name; max 8 results | `packages/client-runtime/src/composerModelMentions.ts:17` |
| Serialization | Inserts `model:<instanceId>/<slug>` plus a trailing space. Omits `@` so the editor doesn't turn it into a file chip | `composerModelMentions.ts:48`, `apps/web/src/components/chat/ChatComposer.tsx:2298` |
| Recognition | Regex `(?<![^\s,(["'])model:([a-zA-Z][a-zA-Z0-9_-]*)\/([^\s,"']+)`, stripping trailing punctuation and unmatched brackets; requires trailing whitespace before becoming a chip so typing `gpt-6.1` doesn't commit early at `gpt-6` | `composerModelMentions.ts:61`, `apps/web/src/composer-editor-mentions.ts:87` |
| Rendering | `ModelMentionChip`: provider icon + model display name, cached by `(environment, instance, model)` so provider status pushes do not re-render the entire message | `apps/web/src/components/chat/ModelMentionChip.tsx` |
| Semantics | Purely a reference—does not switch the current thread's model; leaves it to the agent to decide how to use it | `Models` section of `docs/user/composer.md` |

This feature requires **zero backend changes**: the frontend handles input ergonomics, `model:` text flows through verbatim in the message, and the agent maps it to `delegate_task` parameters per the prompt. Thread mentions (`@thread-name`) work the same way—the message carries only a link, and the agent calls `t3_thread_read` if needed.

## 8. T3's Own Subtractions

`orchestrationInstructions.ts` moved to its current path in a 2026-10-08 refactor (earlier history lives at the old path) and was edited 37 times through 11-30. Key changes:

| PR | Date | Change | Numbers |
| :--- | :--- | :--- | :--- |
| [#22889](https://github.com/pingdotgg/t3code/pull/22889) | 10-21 | `orchestrator_capabilities` stopped dumping the full model catalog, switching to a short list + `search` | Real install dropped from 55.6k to 7.3k chars, 123 models down to 32 |
| [#24850](https://github.com/pingdotgg/t3code/pull/24850) | 10-25 | Rewrote injected instructions and tool copy: state each rule once where the agent reads it when deciding; deleted every rule the server already enforces | Claude system text ~2,450 → 1,150 tokens, Codex ~3,225 → 1,360, tool descriptions ~9,235 → 3,440, full schema for 84 tools ~26,445 → 16,430; Sonnet eval pass rate rose from 77% to 96% |
| [#24887](https://github.com/pingdotgg/t3code/pull/24887) | 10-25 | Changed running task `next` to explicitly instruct ending the turn; added "don't call while running" to `task_status` | Three one-sentence edits fixed GPT polling |
| [#25359](https://github.com/pingdotgg/t3code/pull/25359) | 10-26 | Removed "one child per model" | Fixed "20 requested workers spawned only 1" |
| [#25423](https://github.com/pingdotgg/t3code/pull/25423) | 10-27 | Slimmed schemas (dropped `additionalProperties`, safe-integer bounds, JSON string fallbacks, null branches on optional fields; merged tagged unions into one object); merged related tools into single `action`-based tools | Tools 84 → 66, schema 65,789 → 43,175 chars (−34%) |
| [#25785](https://github.com/pingdotgg/t3code/pull/25785) | 10-27 | Added a CI "context budget ratchet": tests measure byte sizes of Claude system append, Codex additional context, and MCP tool list; any increase over `origin/main` fails CI unless a maintainer adds the `agent-context-increase` label | Baseline at launch: 4,857 / 5,409 / 54,964 bytes; adding one sentence (4,857 → 4,873) turns CI red |
| [#30019](https://github.com/pingdotgg/t3code/pull/30019) | 11-15 | Codex Code Mode wrapped `delegate_task(mode:"wait")` inside a script that returned after ~30 s, causing the model to re-poll with `wait` every few seconds and resend the parent's full context each time; fixed by moving `delegate_task` to a separately registered `t3-code-direct` | Repro: child ran `sleep 90`, parent polled 6 times for 9 total model requests; long tasks "burns millions of tokens" |

One sentence from #24850's description captures the methodology: write rules so that "each rule is stated once, where the agent reads it when it decides," and remove "what T3 now enforces itself." Tool count later crept back up to 96 due to Issues, Themes, Projects, Linked Environments, and other features. By 11-20, community measurements in #39542 put injected size at 6,245 bytes for Claude, 7,639 bytes for Codex, and 57,321 bytes for tools—notably larger than when the ratchet was introduced.

## 9. Community and Official Public Sources

T3 has no blog or standalone changelog page; official records are GitHub Release notes, and maintainers primarily weigh in on PRs and Issues. Reddit blocks automated access and is excluded here.

### 9.1 Timeline

| Version / Date | Milestone |
| :--- | :--- |
| v0.0.32, 2026-08-07 | Native subagents rendered strictly from provider-emitted events (#5219, "zero migrations, zero new tables") |
| V2 branch, opened 2026-05-27, merged 10-02 (#2829) | Moved queueing and settlement server-side, tracking child tasks in projections and waking parent threads; `delegate_task` existed by July, and #4499 (07-27) began waking parent threads with a "real prompt" upon child completion |
| **v0.1.0, 2026-10-15** | "Orchestrator V2 is now stable": `delegate_task`, T3 Code MCP, `@thread`, scheduled tasks, children as child threads. Release notes verbatim: "Each child runs as its own thread, keeps its own provider-native history… This is the recommended way to combine harnesses, for example Claude planning and Codex implementing." "Agents can't approve their own permission requests." |
| v0.1.3, 10-27 | #24850 cut instruction and tool copy by 60% |
| v0.1.4, 10-29 | Linked environments (Labs, off by default), `delegate_task` to linked machines (#16719), `@machine` (#17130), context budget ratchet (#25785) |
| v0.1.7, 11-04 | Handle child task approvals directly from the parent thread |
| v0.1.8, 11-09 | `@model` (#31207) |
| v0.1.12 – v0.1.13, 11-25 – 11-26 | Workflows (beta, with agents, schedules, webhooks, and human approvals), named pools for concurrency limits |

Theo summarized the trade-off in a 2026-10-23 post: "keep all the code in T3 Code itself, and expose a simple MCP server for the LLMs to use instead".

### 9.2 Design-Shaping PRs and Discussions

- **#31207 `@model`**: "It names a model; it does not switch one." "The prompt text is the contract. No schema, server, or adapter changes." Queries require at least two characters so `@a` still lists files only.
- **#27139**: A one-line, zero-byte-delta edit—"Background agent: `delegate_task`, never a background `Agent`"—because Sonnet "follows the harness"; multiple phrasings were compared via evals.
- **#16719 Linked-machine delegation**: Remote children are recorded on the parent thread, `clientRequestId` guarantees idempotent retries, and permissions are capped by the link's authorization ceiling.
- **#41893 (rejected)**: Toggle to disable injected tools. Maintainer Julius replied: "not something we're accepting today. it's just a worse experience and gonna lead to support burden".
- **#30703 (unmerged)**: Explicitly user-named CLI routes take precedence over `delegate_task`, matching how #39800 handles device rules.
- Early community proposals: #3549 (June, `delegate_tasks`, depth 1, polling) and #14762 / #14764 ("Push, not wait", avoiding blocking wait tools) were both closed; the latter's philosophy later materialized in `next` and completion wakes.
- Discussions #15182 (7 upvotes) and #38477 (21 upvotes) request configurable routing rules; currently users put routing tables in AGENTS.md that "agents copy into every `delegate_task`".

### 9.3 Positive Feedback

- HN (2026-11-08): "Orchestration that allows any agent to orchestrate others in T3Code directly."
- Developers on X called it "the most sane version of an agent orchestrator"; others highlighted letting Claude direct models from other providers in a single conversation without configuring "custom subagents".
- Flavio Copes (updated 2026-11-28) ran four parallel reviewers across Codex, Muse, Antigravity, and Claude, noting `@opus:opencode` delegation "without changing the current thread's model".

### 9.4 Complaints

| Issue | Evidence |
| :--- | :--- |
| Injected prompt and tools are too large, override user preferences, and cannot be disabled | #39542 / #39560 "T3 Code injects slop prompts that cannot be disabled" (measured Claude 6,245 B, Codex 7,639 B, tools 57,321 B); #4150 "The MCP was consuming several 1000 tokens of context" with users working around it via `deny: ["mcp__t3-code__*"]`; #41806 |
| Routing rules override user workflows | #30663: host delegation routing overrode the user's Bash / tmux workflow |
| Polling and token burn | #30006 (Code Mode polling); #7338 "Extremely high usage" with 81 comments (Theo explained Anthropic meters Agent SDK traffic at ~1.6–1.7× and T3 was neither sending extra tokens nor breaking prompt caching) |
| Unreliable or hidden child tasks | #2778 (hung after dispatch, fixed in V2), #27004 (children on linked machines missing from sidebar), #38123 (tool output truncated) |
| Rules repeated on every dispatch | #25764: children told "never watch" their own PR appeared in ~1,200 dispatches on Julius's machine |
| Parallel edits to the same files still need rebasing; children end turns early while waiting on CI | techstackups comparison (2026-11-02, v0.1.5) |
| No visibility into total thread cost including children | #45950 (unmerged) |

### 9.5 How Comparable Products Do It

| Product | Orchestration Injection | Specifying Models |
| :--- | :--- | :--- |
| Claude Code subagents | Model invokes the `Agent` tool and picks a subagent by description | `@agent-<name>`; `model` field in subagent definition |
| Claude Code agent teams (experimental) | `SendMessage`, shared task list, and mailbox files; docs warn they "use significantly more tokens than a single session" | — |
| Codex subagents | Spawned only when explicitly requested by the user; custom agents defined in TOML with `model` | No `@`; `/subagents` to switch |
| Cursor subagents | Task tool, automatic or `/name` | `model` field in definition (forum reports it is sometimes ignored) |
| Amp | Task subagents use the thread's model; Oracle, Librarian, etc. each add a dedicated tool | Natural language |
| OpenCode | `subagent` tool, each agent configured with `provider/model` | Natural language |
| Conductor, Claude Squad, Vibe Kanban, Sculptor | UI-level parallel sessions only (worktree, tmux, container), no agent-to-agent delegation | — |

T3's differentiator is cross-provider `delegate_task`, absent from comparable products; the trade-off is running all three layers of injection (tools, prompt, UI) at once.

## 10. Takeaways for s1code

Because T3's orchestration has been battle-tested by heavy real-world usage and evals, s1code ports its implementation pattern verbatim: tools, arguments, return fields, transport and credentials, multi-environment support, wake and permission rules, prompt wording, frontend interactions, and eval workflow are adopted directly with only brand names replaced; non-orchestration product features will be ported as they ship.

| T3 Approach | s1code | Notes |
| :--- | :--- | :--- |
| Core orchestration plus thread/worktree management, project queries, attachments, and linked environments | Adopt verbatim (33 tools) | Descriptions and parameters copied verbatim (including `environmentId`), replacing only brand names |
| Local HTTP `/mcp` + per-session Bearer; daemons authenticate to peer `/mcp` as OAuth clients | Adopt verbatim | Conflicts with ARCHITECTURE's original stdio bridge and Noise_IK; see design §12 |
| Four permission tiers (including `auto`) and `plan` interaction mode | Adopt verbatim | Mapped following T3's Claude and Codex adapters |
| `async` and `wait`, timeout upgrading to wake, Codex direct registration | Adopt verbatim | — |
| Per-child wake-up, cohort batching, 16 KB inline result budget | Adopt verbatim | — |
| Children never escalate permissions, child threads still mount tools, no hard cap on concurrency or depth | Adopt verbatim | Orchestration left to the agent and user |
| Linked environments: cross-machine delegation, forwarding, handoff | Adopt verbatim | Reserved for multiple cloud daemons, shipping with M3 |
| State rules at decision points, back each rule with an eval case | Adopt verbatim | Directly port the 83 orchestration cases from `evals/mcp-tool-use` (MIT) |
| CI context budget ratchet | Adopt verbatim | Baseline: Claude 3,073 B, Codex 2,774 B, tools 22,265 B |
| `@model` written as `model:<instance>/<model>` plain text | Adopt verbatim | Frontend handles picker and chips; server does not parse it |
| Tools and instructions for PRs, browser preview, devices, Issues, schedules, etc. | Do not mount yet | Add back along with T3's instructions as each feature ships |

See [../ORCHESTRATION.md](../ORCHESTRATION.md) for the full design and [../orchestration-tools.json](../orchestration-tools.json) for tool definitions.
