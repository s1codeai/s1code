# s1code Multi-Agent Orchestration Design

> **Status**: v4 confirmed on 2026-12-01; M2 local orchestration is shipped in `crates/s1-daemon/src/mcp/` and tested in `crates/s1-daemon/tests/mcp.rs` (remaining gaps in §13.1, deferred scope in §2 and §4.3). Research basis: [research/t3code-orchestration.md](./research/t3code-orchestration.md).
> **Policy**: Contracts and behavior match T3 Code verbatim—wherever T3 has an established approach, copy it directly rather than inventing our own; write the code in idiomatic Rust (§13). Replace branding only; product features outside orchestration that s1code does not yet have (PRs, browser preview, devices, etc.) are omitted for now and will be copied the same way when they ship.
> **Tool definitions**: Full definitions of all 33 tools live in [orchestration-tools.json](./orchestration-tools.json), taken from the actual definitions shipped on T3 open-source `main` `a5031e5e`.

---

## 0. Summary

1. **Copy tools with zero deviation.** All 33 orchestration-related tools keep T3's descriptions and schemas verbatim, replacing only `t3_` with `s1_` and T3 with s1code.
2. **Copy transport.** The Daemon serves `/mcp` on a local HTTP listener and issues one Bearer token per Agent session (T3 `McpSessionRegistry`); attachment uploads use upload URLs on the same listener. Both Claude and Codex connect over HTTP, with Codex adding a separate direct registration.
3. **Copy multi-environment.** One Daemon logs into another's `/mcp` as an OAuth MCP client (T3 peer link, deferred to M3); every tool carries `environmentId`, and `delegate_task` can dispatch subtasks to a cloud Daemon.
4. **Copy rules.** Four permission tiers (including `auto`), `async` and `wait`, per-completion wakeup coalesced into batches, 16 KB inline results, no permission escalation, child threads also receive tools, no concurrency or depth caps, enabled by default on all threads with no opt-out toggle (T3 #41893).
5. **Copy prompts.** Verbatim orchestration instructions, omitting only instructions for unmounted tools (T3's own rule). Source of truth lives in `crates/s1-daemon/src/mcp/instructions.rs`, with exact byte budgets enforced by `crates/s1-daemon/src/mcp/budget.rs`.
6. **Copy state.** T3's task statuses, `workState`, delivery states, wakeup batches, thread organization states, and lineage all go into the Daemon and UI.
7. **Copy frontend.** Composer uses NSH's RichEditor (matching T3's Tiptap editor), `@` menu orders threads, machines, models, and files, serialized into plain-text tokens in messages; subtask opening behavior, approval bubbling, stop, and archive rules match T3.
8. **Port eval cases & Rust runner.** Port T3's 83 `evals/mcp-tool-use` cases (MIT) with a Rust runner (`cargo xtask mcp-tool-use`, Claude models only; external paid CI workflow and Codex code-mode runner are not ported—see [evals/mcp-tool-use/README.md](../evals/mcp-tool-use/README.md)).
9. **The 4 conflicts with prior s1code design** caused by copying T3 are listed in §12: local HTTP listener, Daemon-to-Daemon transport, permission tier count, and chip colors.

---

## 1. Porting Rules

1. **Copy verbatim**: tools, parameters, descriptions, return fields, error codes and copy, injected prompts, wakeup and permission rules, transport and credentials, multi-environment, frontend interactions, and eval cases all follow T3 open-source `main` `a5031e5e`.
2. **Replace branding only**: `t3_` → `s1_`, T3 Code → s1code, MCP server names `t3-code` / `t3-code-direct` → `s1code` / `s1code-direct`, `t3-context://` → `s1-context://`, `T3-Mode-Limit` → `S1-Mode-Limit`, `t3code-peer-link` → `s1code-peer-link`.
3. **Port product features as they ship**: product features that s1code does not yet have omit both their tools and instructions. This is T3's own rule: "Instructions for unavailable tools would steer the model away" (`CodexDeveloperInstructions.ts`). When a feature ships, add T3's instructions back verbatim.
4. **Where T3 conflicts with prior s1code design**, list it explicitly in §12 rather than compromising silently.

---

## 2. Shipped vs. Deferred

- **Shipped (M2 local orchestration)**: SQLite task/thread/queue schema (`crates/s1-daemon/src/db.rs`), local HTTP `/mcp` server and per-session Bearer credentials (`crates/s1-daemon/src/mcp/server.rs`, `registry.rs`), 29 local tools dispatched in `crates/s1-daemon/src/mcp/tools/` with scope-based visibility in `catalog.rs`, wakeup batch coalescing (`wake.rs`), worktree isolation (`worktree.rs`), Claude/Codex prompt and MCP injection, context-byte budget tests (`budget.rs`), RichEditor `@` mentions, and the 83 ported eval cases + Rust runner (`xtask/src/eval/`). See §13.1 for small remaining gaps within M2.
- **Deferred (M3)**: peer link (OAuth pairing, secret store, `S1-Mode-Limit`, forwarding, remote subtasks, `s1_thread_handoff` / `thread_import`, `@machine`), the 4 linked-environment tools (hidden by `catalog.rs`), and cloud traversal.
- **Deferred (Phase 3+ / unscheduled)**: product-specific tools listed in §4.3 (PR/CI, issues, scheduling, `request_secret`, `send_to_user`, browser/devices/HTML/themes).

---

## 3. Architecture

```mermaid
flowchart LR
    subgraph CL["Client"]
        CMP["RichEditor Composer<br/>@ threads · machines · models"]
        TL["Timeline · Right Subtasks Tab"]
        DOCK["Approval Dock<br/>Subtask approvals bubble with name"]
    end
    subgraph D["s1-daemon"]
        ORC["Orchestrator<br/>Task state · Wakeup batches · Delivery"]
        MCP["/mcp (Local HTTP)<br/>33 tools · Per-session Bearer"]
        PEER["peer link<br/>OAuth client · S1-Mode-Limit"]
    end
    subgraph P["Thread Agent"]
        PC["Claude Code<br/>appendSystemPrompt + mcp_set_servers(http)"]
        PX["Codex<br/>additionalContext + s1code / s1code-direct"]
    end
    K["Child Thread<br/>Also mounted with tools (subagent flag)"]
    R["Cloud Daemon /mcp"]
    CMP -->|message.send| ORC
    ORC -->|launch & inject| P
    P -->|HTTP + Bearer| MCP
    MCP --> ORC
    ORC -->|create child thread| K
    K -->|terminal · question · approval| ORC
    ORC -->|wake: inline result ≤16KB| P
    ORC --> PEER
    PEER -->|HTTPS / Tailscale + OAuth token| R
    ORC --> TL
    ORC --> DOCK
```

---

## 4. Tools

### 4.1 Catalog

Exact tool schemas live in [orchestration-tools.json](./orchestration-tools.json), runtime visibility is enforced in `crates/s1-daemon/src/mcp/catalog.rs`, and byte totals are checked by `crates/s1-daemon/src/mcp/budget.rs` (`cargo xtask mcp-tool-use --context` prints current sizes).

| Group | s1code | T3 Original | Visibility (per T3 `EnabledWhen`) | Milestone |
| :--- | :--- | :--- | :--- | :--- |
| Orchestration core | `orchestrator_capabilities` | same | Always | M2 |
| | `delegate_task` | same | In-thread | M2 |
| | `task_status` | same | In-thread | M2 |
| | `task_cancel` | same | In-thread | M2 |
| | `s1_thread_list` | `t3_thread_list` | Always | M2 |
| | `s1_thread_read` | `t3_thread_read` | Always | M2 |
| | `s1_thread_send` | `t3_thread_send` | Always | M2 |
| | `s1_thread_wait` | `t3_thread_wait` | Always | M2 |
| | `s1_thread_interrupt` | `t3_thread_interrupt` | Always | M2 |
| | `s1_thread_launch` | `t3_thread_launch` | Always | M2 |
| | `create_threads` | same | In-thread | M2 |
| | `s1_pending_request` | `t3_pending_request` | Always | M2 |
| | `s1_background_wait` | `t3_background_wait` | Providers that can hold open on background work (Claude) | M2 |
| Thread & worktree | `s1_submit_output` | `t3_submit_output` | In-thread | M2 |
| | `s1_thread_organize` | `t3_thread_organize` | Always | M2 |
| | `s1_thread_update` | `t3_thread_update` | Always | M2 |
| | `s1_thread_search` | `t3_thread_search` | Always | M2 |
| | `s1_thread_configure` | `t3_thread_configure` | Always | M2 |
| | `s1_queue` | `t3_queue` | Always | M2 |
| | `s1_worktree_status` | `t3_worktree_status` | In-thread | M2 |
| | `s1_worktree_list` | `t3_worktree_list` | Always | M2 |
| | `s1_worktree_handoff` | `t3_worktree_handoff` | In-thread | M2 |
| | `s1_thread_transfer` | `t3_thread_transfer` | Always | M2 |
| Projects | `s1_project_list` | `t3_project_list` | Always | M2 |
| | `s1_project_read` | `t3_project_read` | Always | M2 |
| Attachments | `s1_attachment_prepare_upload` | `t3_attachment_prepare_upload` | Always | M2 |
| | `s1_attachment_discard` | `t3_attachment_discard` | Always | M2 |
| | `s1_thread_send_attachments` | `t3_thread_send_attachments` | Always | M2 |
| Claude Workflow | `s1_workflow_stop` | `t3_workflow_stop` | Always | M2 |
| Multi-environment | `s1_environment_links` | `t3_environment_links` | Linked environments enabled | M3 |
| | `s1_environment_link` | `t3_environment_link` | Linked environments enabled | M3 |
| | `s1_environment_unlink` | `t3_environment_unlink` | Linked environments enabled | M3 |
| | `s1_thread_handoff` | `t3_thread_handoff` | Linked environments enabled | M3 |

- **In-thread**: T3's `hiddenFromOutsideClients`; hidden from external MCP clients.
- **Linked environments enabled**: T3's `hiddenWhileLinksOff`. The `environmentId` parameter remains present on all tools at all times, matching T3.
- **`t3_thread_import`** is `linkedCallersOnly`, callable only by linked Daemons; it belongs to the Daemon-to-Daemon protocol (§9) and is not listed as an Agent tool.

### 4.2 Capabilities Required by Parameters

All parameters are preserved verbatim from T3. The following require corresponding capabilities in s1code, implemented verbatim from T3:

| Parameter | Required Capability |
| :--- | :--- |
| `outputSchema`, `untilOutput` | Target thread returns structured output via `s1_submit_output` |
| `attachments` | Attachment upload flow: `s1_attachment_prepare_upload` returns an upload URL, the Agent POSTs file bytes, then sends via `attachmentId` (T3 `AttachmentUpload.ts`, path prefix `/api/attachments/upload`) |
| `interactionMode` | Plan interaction mode: Claude `permissionMode: "plan"`, Codex per-turn `collaborationMode.mode` (§5.4) |
| `runtimeMode: "auto"` | Fourth permission tier (§5.4) |
| `scratch` | T3's projectless Scratch folder, including its cleanup rules |
| `settled`, `snoozed` | Thread organization state (§5.3) |
| `workflowRun` | T3 Workflows feature (v0.1.12 beta). Until ported, calls supplying this parameter return T3's error |
| `environmentId`, `target.environmentId`, `target.projectId`, `delegatedFrom` | Linked environments (§9) |
| `freshContext` | New context (already planned in M2) |

### 4.3 Deferred (Not Mounted Yet)

| Scope | Milestone to Port |
| :--- | :--- |
| PR & CI (19 tools), Issue (9 tools), and PR-linking instructions | Phase 3 "PR / Issue monitoring" |
| `schedule_task` and 3 other scheduling tools | Phase 3 "Scheduled tasks" |
| `request_secret`, `send_to_user`, and their instructions | When the corresponding features ship |
| `<runtime_info>` (tells the Agent its harness, file-link format, and media embedding) | When the UI supports clickable file links and embedded media |
| Browser preview, devices, HTML rendering, themes, project create/update/delete/clone, feedback, MCP server management | Not currently planned |

### 4.4 Tool Schemas

Complete JSON schemas for `delegate_task` and all other tools live in [orchestration-tools.json](./orchestration-tools.json) (embedded at compile time by `crates/s1-daemon/src/mcp/catalog.rs`). Do not duplicate schema payloads here.

### 4.5 Return Values & Errors

Follows T3 contracts (`packages/contracts/src/orchestratorMcp.ts`). Return fields of `delegate_task`: `taskId`, `childThreadId`, `remoteChild`, `link`, `childRunId`, `childNodeId`, `status`, `workState`, `hasPendingChildRuns`, `latestTerminalRunId`, `latestTerminalStatus`, `latestTerminalSummary`, `latestTerminalResultContextTransferId`, `providerInstanceId`, `model`, `executedModel`, `options`, `summary`, `resultContextTransferId`, `hasPendingQuestion`, `pendingApproval`, `waitTimedOut`, `next`.

`next` for a running task: `Completion wakes this thread. Do not wait on it or poll it. Continue other work, and end your turn when none is left.`

Error codes and copy follow T3: `parent_not_active`, `runtime_mode_escalation_denied`, `invalid_request`, provider unavailable, etc.

---

## 5. State

All state lives in the Daemon and UI, never in the Agent's context.

### 5.1 Subtasks

```mermaid
stateDiagram-v2
    [*] --> queued: Thread queue occupied or workspace preparing
    [*] --> starting: delegate_task
    queued --> starting
    starting --> running: Provider starts turn
    running --> waiting: Question or approval
    waiting --> running: Parent Agent answers / user answers or approves
    running --> completed
    running --> failed
    running --> interrupted: Parent thread stopped
    queued --> cancelled: task_cancel
    starting --> cancelled: task_cancel
    running --> cancelled: task_cancel
    waiting --> cancelled: task_cancel
    completed --> [*]
    failed --> [*]
    interrupted --> [*]
    cancelled --> [*]
```

| Field | Values | Purpose |
| :--- | :--- | :--- |
| `status` | The 8 states above | UI state and wakeup decisions |
| `workState` | `working` / `waiting_for_children` / `result_available` | A finished turn whose own subtasks are still running is not yet done |
| `completionWake` | `always` / `settled_only` | `always` for `async`; `settled_only` for `wait`, upgraded to `always` on wait timeout |
| `completionDelivery` | `pending` / `claimed` / `delivered` | Results already read via `task_status` or `s1_thread_read` are not delivered again |
| `pendingQuestion`, `pendingApproval` | Request ID, kind, owning run | Approvals bubble to the parent thread; ends a `wait` immediately when hit |
| `model`, `executedModel`, `options` | Requested / reported by provider | UI display |
| `role`, `isolation`, `runtimeMode`, `interactionMode`, `title` | Dispatch parameters | UI and auditing |
| `remoteChild` | `{ environmentId, threadId, label }` | Subtask dispatched to another environment |
| `resultContextTransferId` | Context transfer ID for the result | Works with `s1_thread_transfer` |
| `clientRequestId` receipt | Command ID | Retry idempotency |

### 5.2 Parent Thread Wakeup Batches

Each parent run maintains `delegatedCompletion`: `disposition`, `nextGeneration`, `delivery { generation, messageId, taskIds }`. Implemented per T3 `Orchestrator.ts:2301`: when a subtask reaches a terminal state and no delivery is in flight, allocate a new generation and pack all terminal, undelivered sibling tasks into one wakeup message; once the provider acknowledges receipt, mark delivered and reserve the next generation for any tasks that finished in the meantime.

### 5.3 Threads

- **Run states**: `idle`, `preparing`, `queued`, `starting`, `running`, `waiting`, `completed`, `interrupted`, `failed`, `cancelled`, `rolled_back` (full T3 set).
- **Organization state**: pinned, `snoozedUntil`, `settled`, `archived`, unread—backing `s1_thread_organize`. T3 rule: settling the current thread takes effect at turn end; a failed turn or queued messages keep it active.
- **Lineage**: parent thread, `relationshipToParent` (`subagent`, etc.), `delegatedFrom`.
- **Archiving**: a parent thread cannot be archived while subtasks are in progress; wait or cancel first (T3 `docs/user/subagents.md`).

### 5.4 Permissions & Interaction Modes

Matches T3's four tiers and mappings (`ClaudeAdapterV2.ts:3866`, `CodexAdapterV2.ts:875`):

| Tier | Claude `permissionMode` | Codex `approvalPolicy` / `approvalsReviewer` / `sandboxPolicy` |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `user` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `user` / `workspaceWrite` |
| `auto` | `auto` | `on-request` / `auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions` | granular (MCP prompts only) / `user` / `dangerFullAccess` |

Under `interactionMode: "plan"`, Claude uses `permissionMode: "plan"`; Codex passes `collaborationMode: { mode, settings }` on every `turn/start`, and must pass `default` when exiting plan mode to clear it.

### 5.5 Data Model

Implemented in `crates/s1-daemon/src/db.rs`, `crates/s1-daemon/src/store/tasks.rs`, and `crates/s1-protocol/src/task.rs`: `delegated_tasks` stores the §5.1 fields (no `access` column), parent runs track wakeup batches, `threads` stores the full run-state set, organization state, and lineage (no `orchestration_enabled` toggle), permissions use all four tiers including `auto`, `DelegationStatus` has all 8 variants, and `ItemBody::Delegation` carries `model`, `executed_model`, `role`, `isolation`, `work_state`, `title`, and `remote_child`.

---

## 6. Prompts

### 6.1 Mapping Against T3 Source Text

| T3 Source Text | v4 |
| :--- | :--- |
| Orchestration paragraph 1 (5 bullets) | Verbatim |
| New threads only when requested by the user; worktree base-branch rules | Verbatim |
| Read a given thread ID before answering; call organize when asked to settle | Verbatim |
| Other machines, continuing this thread via handoff; unlinked machines via link without asking for pairing codes in chat; when link tools are absent, tell user to enable "Settings → Labs → Linked environments" | Verbatim |
| Reference threads by `link` in replies; tools may load late | Verbatim |
| `request_secret` & sudo, `schedule_task`, MCP server management | Tools not mounted; instructions omitted |
| Visuals & preview, devices, browser | Same as above |
| PR-linking rules, `<runtime_info>` | Same as above (§4.3) |
| Claude: Background work you wait on | Verbatim |
| Claude: `send_to_user` | Tool not mounted; instructions omitted |

### 6.2 Source and Byte Budget

The injected instruction sections live in `crates/s1-daemon/src/mcp/instructions.rs` (Paragraph 1 + Paragraph 2 for both providers, plus the background-wait addendum for Claude). Exact UTF-8 byte counts for Claude append text, Codex `additionalContext` sections, and the compact MCP tool catalog JSON are enforced against the committed baseline in `crates/s1-daemon/src/mcp/budget.rs` and checked for growth by `.github/workflows/agent-context-budget.yml`; run `cargo xtask mcp-tool-use --context` to inspect current totals.

### 6.3 Wakeup Messages, Stop Notes, Child Threads

- **Wakeup**: per T3 `delegatedCompletionWakeDetail` (`Orchestrator.ts:997`), one section per task: `Delegated task <id> (<title>) in child thread <id> [<status>]:\n<result>`. Multiple tasks share a 16,000-byte inline budget; any that do not fit emit `Use task_status with taskId <id> to read the result.`
- **Stop**: after stopping a parent thread, append a note per `RestartBackgroundNote` listing the subtasks that were stopped along with it.
- **Child thread**: receives only `task` (prefixed with `Act as the <role> sub-agent for this task.` when `role` is not `general`), gets the same injected instructions and mounted tools, and carries the `subagent` flag on its credential.

---

## 7. Transport & Injection

### 7.1 `/mcp` & Credentials (per T3 `McpSessionRegistry`, `ProviderSessionManager`)

- The Daemon serves `/mcp` on its HTTP listener. When no listen address is specified, the endpoint issued to Agents is `http://127.0.0.1:<port>/mcp`.
- Preparing a provider session issues a credential: `providerSessionId` (UUID) and a 32-byte random token sent as `Authorization: Bearer …`; the Daemon stores only the SHA-256 hash. Its scope records `environmentId`, `threadId`, `providerInstanceId`, whether it is a child thread, and the capability set (`orchestration`, `worktree`, plus `background-wait` when enabled, etc.).
- Credentials have an active window and expire after idle timeout; when re-preparing the same thread, reuse the credential if its scope still matches, otherwise revoke the old one and issue a new one.
- Attachment uploads share the same listener at `/api/attachments/upload/<id>`, with URLs issued by `s1_attachment_prepare_upload`.

### 7.2 Claude Code (`s1-claude`)

| Item | Behavior (per T3 `ClaudeAdapterV2.ts`) |
| :--- | :--- |
| Instructions | `initialize` control request sets `appendSystemPrompt` = Paragraph 1 + Paragraph 2 + Background-wait addendum; any append text from user launch args is merged into the same value (`:2656`) |
| Tools | After launch, register `s1code: { type: "http", url, headers: { Authorization }, timeout: 65 min }` via the `mcp_set_servers` control request, alongside the user's own MCP servers (T3 calls `setMcpServers` at `:1950`, likewise without CLI flags) |
| Pre-approval | Add `mcp__s1code__*` to `allowedTools`; under a read-only sandbox, pre-approve read-only tools only (`:2940`). User-configured servers are not pre-approved |
| Deferred loading | Handled by Claude Code's ToolSearch |
| Permissions | Mapping in §5.4 |

### 7.3 Codex (`s1-codex`)

| Item | Behavior (per T3 `CodexAdapterV2.ts`) |
| :--- | :--- |
| Tools | `config` on `thread/start` / `thread/resume`: `mcp_servers.s1code = { url, http_headers: { Authorization }, tool_timeout_sec: 3900, disabled_tools: ["s1_thread_wait", "delegate_task"] }`; `mcp_servers.s1code-direct` uses the same URL and credential with `enabled_tools: ["s1_thread_wait", "delegate_task"]` and `omit_tools_from: ["code_mode", "deferred"]` (`:1718`, `:1744`; see T3 #30019 for rationale) |
| Instructions | Every `turn/start` attaches `additionalContext`: `s1code_orchestration_01`, `s1code_orchestration_02` with `kind: "application"`; externally authored content uses `kind: "untrusted"`; each entry is at most 4,000 bytes |
| Compaction | Matches T3's handling of pre/post-0.171 differences (`:2262`) |
| Permissions & mode | Mapping in §5.4; pass `collaborationMode` on every turn |

### 7.4 Future Agents

Following T3: Agents without a system-prompt field wrap instructions in `<s1code_instructions>` prepended to the first message (`orchestrationInstructions.ts:87`); clients that cannot defer tool loading natively use the `s1code-tool-exposure` header to select `deferred` or `deferred-proxy` (`McpToolExposure.ts`).

---

## 8. A Delegation Flow

```mermaid
sequenceDiagram
    autonumber
    participant U as User
    participant P as Parent Agent
    participant O as Orchestrator (/mcp)
    participant K as Child Agent
    U->>P: model:codex/gpt-5.5 review auth
    P->>O: orchestrator_capabilities (first in thread)
    O-->>P: short list of providers · models · options
    P->>O: delegate_task(task, target, mode=async)
    O->>O: resolve target · enforce mode ceiling · prepare workspace
    O->>K: create child thread
    O-->>P: taskId · status · next
    P-->>U: Dispatched; end turn
    K->>O: question
    O-->>U: Shown in parent approval dock (with subtask name)
    U->>O: answer (parent Agent may also answer via s1_pending_request)
    K->>O: completed
    O->>O: coalesce terminal sibling tasks in batch
    O->>P: wake: inline result ≤16KB
    P->>U: summarize
```

No concurrency or depth caps are imposed. The Daemon enforces only T3's existing rules: a child task's permission tier cannot exceed its parent thread's; stopping a parent thread stops its subtasks; a parent thread cannot be archived while subtasks are in progress.

---

## 9. Multi-Environment (per T3 peer link)

Based on T3 `apps/server/src/peer/*` and `docs/internals/05_remote.md`:

| Capability | Behavior |
| :--- | :--- |
| Toggle | "Settings → Labs → Linked environments", off by default; when off, environment tools are hidden while the `environmentId` parameter remains |
| Linking | Local Daemon logs into the peer's `/mcp` as an OAuth MCP client (`s1code-peer-link`), authorizing with the peer's pairing code without a browser. The peer's session token is stored in the local secret store. The peer lists and revokes it as a normal session under "Sharing & access" and manages expiration and renewal |
| Addressing | Peer base URLs normalize to origin. Because pairing codes and tokens are transmitted, only `https` is accepted; plaintext `http` is allowed only for loopback and Tailscale addresses. Routes are hints only; verify the peer is the expected environment before sending credentials |
| Forwarding | Tool calls specifying another `environmentId` invoke the same tool on the peer via `PeerMcpClient` as an external Agent, attaching the `S1-Mode-Limit` header; the peer applies the narrower of that header and the link's granted permission |
| Remote subtasks | When `delegate_task` sets `target.environmentId`, the peer creates a normal thread (with `delegatedFrom`); the local Daemon keeps a task row with `remoteChild`, tracks it to completion, and wakes the parent thread as usual; `clientRequestId` guarantees retry idempotency (`RemoteDelegation.ts`) |
| Handoff | `s1_thread_handoff` shows a confirmation card; once approved, moves the thread together with code and changes: git bundle goes via attachment, history goes via the peer's `thread_import` (`linkedCallersOnly`), and `continuationPrompt` becomes the first message on the peer |
| Reading/writing peer threads | All thread tools accept `environmentId`; the local client can watch running remote subtasks read-only |
| Cloud traversal | T3 uses T3 Connect tunnels for external access to an environment's `/mcp`; s1code needs an equivalent tunnel (see §12 item 4) |

---

## 10. Frontend

### 10.1 Composer & `@` Menu (per T3 `ChatComposer.tsx`, `useComposerMenuItems.ts`, `composerModelMentions.ts`, `docs/user/composer.md`)

| Area | Behavior |
| :--- | :--- |
| Editor | NSH `nsh/base` RichEditor, matching T3's Tiptap editor: `suggestion` plugin handles `@`, atomic nodes render chips, and text extraction serializes to tokens (`nsh-base` 0.7.2 source `src/rich_editor/js/mod.rs:1688`, `:1700`, `js/extension_api.rs`) |
| Menu | `@` opens a single menu ordered by threads, machines (when linked environments are enabled), models, and files |
| Models | Query splits on `:`, `/`, `-`; does not match when fewer than 2 non-separator characters remain; each token must prefix a word in the model name, short name, sub-provider, driver name, or provider display name; capped at 8 items. Inserts `model:<instanceId>/<model>` plus a trailing space, becoming a chip once followed by whitespace; only names a model without switching the current thread's model |
| Threads | Matches substrings of the title; threads can also be dragged from the sidebar into the composer or pasted as thread links. Messages carry only the `[Title](s1-context://v1/thread/<id>)` reference, read by the Agent on demand |
| Machines | `[Name](s1-context://v1/environment/<id>)`, carrying identity only and no address (#17130) |
| Chips | Provider icon plus model display name; clicking shows name, provider, and full reference. T3 tints chips by the hue of the provider logo (see §12 item 6) |

### 10.2 Subtasks & Approvals (per T3 `docs/user/subagents.md`, `permission-modes.md`)

| Scenario | Behavior |
| :--- | :--- |
| In conversation | A subtask appears as a timeline item; clicking opens it as a tab in the right panel by default, while ⌘/Ctrl-click or middle-click opens it in the main view; the "Open subagents and side chats in" setting changes the default |
| Inside a thread | "Agents" lists the thread's subtasks |
| Native sub-Agents | Sub-Agents spawned natively by Claude or Codex are displayed read-only; their approvals bubble to the parent thread with the sub-Agent's name |
| Approvals | Subtask approvals appear in the parent thread with the subtask name and can be handled directly there; replying in the composer while Claude has a pending approval denies it and sends the reply as feedback to that Agent |
| Stop & archive | Stopping the parent thread cascades to stop subtasks; a parent thread cannot be archived while subtasks are in progress |
| Remote subtasks | Can be watched live read-only on the remote machine |
| Link & handoff | Confirmation cards for `s1_environment_link` and `s1_thread_handoff` |

Visual appearance retains the text-first style from [FRONTEND.md](./FRONTEND.md) §1; interactions and information architecture match T3.

---

## 11. Evals & Budget (per T3)

- **Evals**: 83 cases (56 `orchestration.ndjson` + 27 `threads-vs-tasks.ndjson`) ported from T3 `evals/mcp-tool-use` (MIT) with `t3_` → `s1_` brand substitution and executed by the Rust runner `cargo xtask mcp-tool-use` (Claude models only; see [evals/mcp-tool-use/README.md](../evals/mcp-tool-use/README.md)). CI runs offline case validation (`crates/s1-daemon/tests/eval_cases.rs`), not paid model runs; run targeted paid samples manually only when editing injected orchestration text or tool schemas (always `--dry-run` first).
- **Budget ratchet**: per T3 #25785, `crates/s1-daemon/src/mcp/budget.rs` asserts exact equality against the committed baseline JSON, and `.github/workflows/agent-context-budget.yml` fails PRs on growth unless labeled `agent-context-increase`. Run `cargo xtask mcp-tool-use --context` to inspect current byte counts.

---

## 12. Decisions

Confirmed on 2026-12-01: follow T3 across the board.

- No concurrency or depth caps; `environmentId` and all parameters match T3.
- Wakeup strategy, dropping `access` and serialized `shared` writes, 33 tools, mounted by default on all threads with no opt-out toggle, 45-second `wait` cap.
- Daemon serves `/mcp` on loopback (replacing stdio `mcp-bridge`).
- Daemon-to-Daemon follows T3 peer link over HTTPS or Tailscale with OAuth; when a cloud Daemon sits behind NAT, `s1-relay` fills the role of T3 Connect.
- Four permission tiers, adding `auto`.
- Model chips are tinted by the hue of the model provider's logo (the sole exception to FRONTEND §1).

ARCHITECTURE, ROADMAP, FRONTEND, and SETTINGS have been synced.

---

## 13. Rust Port

T3 is TypeScript + Effect; s1code is Rust. What we copy is T3's contract and behavior, not its code: tool names, parameters, return fields, error codes, state values, copy, and injected prompts match verbatim, and behavior follows T3's source; the code itself is organized idiomatically in Rust rather than translated line-by-line from TS.

| T3 | s1code |
| :--- | :--- |
| `effect/ai` `Tool.make` + Schema | [orchestration-tools.json](./orchestration-tools.json) as single source of truth, embedded at compile time and parsed once into `rmcp::model::Tool` |
| Input schemas in `packages/contracts/src/orchestratorMcp.ts` | One `#[derive(Deserialize)]` struct per tool; T3's boundary rules modeled as types: `Text<MAX>` (trimmed, non-empty, max length), `Limit<MAX>` (positive integer, clamped at max), `Options` (array or object form), `json_or_text` (`target` accepts JSON string), `Inheritable<T>` (`"inherit"` or concrete value) |
| Return schemas | One `#[derive(Serialize)]` struct per result with field order matching T3; timestamps serialize via `IsoTime` in `toISOString` format |
| String literal unions | Enums: `DelegationStatus`, `CompletionWake`, `CompletionDelivery`, `Isolation`, `DelegationMode`, `InteractionMode`, `WorkState` (`s1-protocol::task`), generated via `string_enum!` for serde names, `as_str`, and `parse` so all three stay aligned |
| `OrchestratorMcpFailure` | `ToolError { code: FailureCode, message }` (`thiserror`), with all 16 T3 error codes as enum variants; `StoreError` and serde errors convert via `From` so tools use `?` directly |
| `McpHttpServer` (Effect HTTP) | `rmcp`'s `StreamableHttpService` (stateless, JSON responses) mounted on `hyper` at `/mcp` |
| `McpSessionRegistry` | `mcp/registry.rs`: 32-byte random token keyed by SHA-256 digest (`[u8; 32]`), session ID via `uuid` |
| `McpToolExposure`, `EnabledWhen` | `ToolName` enum is the implemented tool set; `catalog::resolve` determines visibility and callability from scope |
| `OrchestratorMcpService` | `mcp/tools/`: one module each for `capabilities`, `tasks`, `threads`, and `projects`, uniformly taking `Context { engine, scope }` |
| `DelegatedCompletionDelivery` | `mcp/wake.rs`: child turn completions serialize through a `Notices` channel to coalesce wakeups; explicit cancellation and parent stop mark delivery `disposed` without waking |
| Waiting (`wait` mode) | `tokio::sync::watch` subscribes to state changes, upgrading wakeup at `timeout_at` with no missed-notification window |
| Worktree preparation | `mcp/worktree.rs` invokes `git` via `tokio::process` without blocking the runtime |
| Subtasks table | `store/tasks.rs`: all `DelegatedTask` fields are typed, unknown values error on read rather than silently falling back; partial updates use `TaskUpdate` |
| `ClaudeAdapterV2` injection | `s1-claude`: `initialize` adds `appendSystemPrompt`, sends `mcp_set_servers` after session start; Claude settings parsed via structs |
| `CodexAdapterV2` injection | `s1-codex`: `mcp_servers.*` in `thread/start` config serialized from structs; `turn/start` attaches `additionalContext` |
| `evals/mcp-tool-use` | Rust runner in `xtask/src/eval/` (`cargo xtask mcp-tool-use`), reading s1code's injected text and tool definitions |

### 13.1 Remaining Gaps vs. T3

The following items have been completed and match T3 behavior:

- **Attachments**: `s1_attachment_prepare_upload` issues an HMAC token, `POST /api/attachments/upload/<token>` writes to `<home>/attachments`; `s1_attachment_discard` allows only the issuer to discard; `s1_thread_send_attachments` and `s1_thread_launch` copy pending attachments into the target thread's numbering. Saved paths are listed at the end of the message body; Claude receives image and PDF document blocks (28 MiB / 100-page session budget), and Codex receives data-URL images.
- **Title generation**: `regenerate_title` and launch `generateTitle` call the agent CLI in the background (`claude -p --json-schema`, `codex exec --output-schema`), with prompts, context truncation, title sanitization, and error messages matching T3; renaming or archiving cancels in-flight generation.
- **User questions**: Claude's `AskUserQuestion` and Codex's `item/tool/requestUserInput` become question items answered above the composer; once woken, the parent thread can also answer via `s1_pending_request`.
- **Background commands**: tracks Claude's background commands and Monitor, with `s1_background_wait` and thread states matching T3.
- **Search**: typo tolerance, compound words, NFKD diacritic stripping, and two-pass ranking are ported.
- **Thread links**: `[Title](s1-thread://v2/local/<id>)`, matching T3's `formatThreadLink`; `@` thread chips are projected into `<s1_context>` envelopes before reaching the agent.
- **Composer**: RichEditor, with `@` mentions rendered as inline chips (models carry a provider color dot) while drafts remain plain text.
- **Eval runner**: `cargo xtask mcp-tool-use` (Rust), supporting `--dry-run` and `--context`; live runs require `ANTHROPIC_API_KEY` and cost ~$25–45 for a full run.

Still unaligned:

- **Workflow & setup scripts**: there is no Claude workflow or project setup script; `s1_workflow_stop` and handoff's `setupScript` reply with T3's "not running" / `no-script` responses.
- **Document text extraction**: T3 generates `.txt` sidecars for docx, xlsx, pptx, odt, epub, ipynb, etc. and notes them in the prompt; s1code provides only the saved path for the agent to read directly.
- **Codex models in evals**: T3's Codex evals run through a code-mode sandbox (the model writes JavaScript executed by T3); the Rust runner does not yet support `gpt-*` models.
- **Title generation settings**: T3 lets settings specify the title-generation model and instructions; s1code always uses the thread agent's lightweight model (Claude `claude-haiku-5-5`, Codex `gpt-6-luna`) with no custom instructions.
- **M3**: linked environments, handoff, and PR tools are not yet implemented; their eval cases will pass once those features ship.
