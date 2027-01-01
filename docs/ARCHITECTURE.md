# s1code architecture

Decisions and invariants that span more than one crate. Anything you can read from one file is left out.

Commands are in [DEVELOPMENT.md](./DEVELOPMENT.md), the interface in [FRONTEND.md](./FRONTEND.md), delegation between agents in [ORCHESTRATION.md](./ORCHESTRATION.md).

## Shape

```text
app/ (TSX views)
  └─ app/ext/s1-native (bridge: accessors and actions)
       └─ crates/s1-client-core (connections, sync, folded state)
            │  Unix socket or named pipe on this machine
            │  WebSocket over LAN, Tailscale, SSH or S1 Connect to others
crates/s1-daemon (threads, agents, git, permissions, SQLite, /mcp)
            │  stdio, JSON-RPC or HTTP
claude · codex · agy · grok · dsh · pi · opencode · any ACP agent
```

- The daemon is one binary without a GUI dependency. It owns threads, agent processes, git and the database.
- Business state lives in Rust. TSX keeps view state only: open panels, scroll positions, language, theme.
- A local and a remote machine (an "environment") use the same protocol, state machine and sync.
- A subscription is state. After a reconnect or a gap, fetch a snapshot, subscribe again and reattach.
- HTML written by an agent renders in a sandboxed WebView with no network and no navigation. Markdown never runs HTML.

## Crates

| Path | Owns |
| :--- | :--- |
| `crates/s1-wire`, `crates/s1-transport` | Frames, and how they travel: sockets, WebSocket, splitting, pacing |
| `crates/s1-protocol` | Operations, events, items, error codes, version negotiation |
| `crates/s1-provider` | The `Provider` trait, agent registry, login shell environment, output limits, the Fake agent |
| `crates/s1-claude`, `crates/s1-codex`, `crates/s1-acp`, `crates/s1-pi`, `crates/s1-opencode` | One driver per agent protocol |
| `crates/s1-daemon` | The daemon and its CLI |
| `crates/s1-client-core` | Client state. No NSH dependency, so `cargo test` covers it |
| `app/ext/s1-native` | The bridge. Glue only |
| `app/src/{lib,ui,store,shared,features}` | Reactive helpers, styled components, bridge wrappers, shared view state, screens |
| `infra/relay`, `infra/site` | The S1 Connect relay and s1code.dev |

### Dependencies

```text
features → shared → ui, store → lib
s1-native → s1-client-core → s1-protocol, s1-transport → s1-wire
s1-daemon → drivers → s1-provider → s1-protocol
```

`ALLOWED` in `xtask/src/check_deps.rs` is the full table. `app/ext` is its own Cargo workspace because NSH generates one, so the repository tracks three lockfiles. The WebAssembly client must not link `wasm-bindgen`, which is why ID generation in `s1-protocol` sits behind the `ids` feature.

## Connections

- One machine can be reached in several ways at once, in the order the user set. Every way is probed together and the first gets a short head start. A new route takes over only after it proved the machine's identity and delivered a snapshot, so the old route stays until then and the UI never shows "connecting" during a switch.
- Only bytes received from the peer prove that a connection is alive. Local writes do not. A long upload must not look like a dead peer, and a dead peer must not live forever.
- Large replies are split, compressed and paced so that short control replies can overtake them. A frame being written is always finished. Local sockets do none of this.
- Sends, setting changes and rollbacks for one thread take effect in the order they were sent. Slow background queries have their own queue and cannot block attachments or messages.
- Attachments upload over HTTP in small resumable blocks. The grant binds device, session, type and size, and the token travels in a header only. The local owner can hand a file over by path. A paired device cannot.
- Never subtract clocks of two machines. `logs/connections.log` records routes and timings, without content, paths or tokens.
- SSH uses the system `ssh`. A new or changed host key is confirmed by the user first. Passwords go through `SSH_ASKPASS`, never to a command line or to disk. "Remember" creates a separate key for that machine and removes it on both sides when it is no longer used.

### Identity and pairing

- A machine is identified by a random UUID and an Ed25519 key in its data directory. An address that answers with another identity is a different machine, even under the same name.
- A pairing code works once, expires after five minutes and travels in the URL fragment. The user sees the machine's name and address before confirming.
- Sessions last 30 days and renew directly with the machine, so a relay outage ends nothing. Access tokens last an hour and are bound to the client's key (DPoP). A WebSocket needs a five-minute ticket. Only digests are stored.
- Every RPC entry checks the session's scopes. A session can only pass on scopes it holds.
- The machine keeps one standing per device: waiting, allowed, refused or removed. An allowed device is never asked about again. A refused or removed one has to ask and be allowed, also under a new key. Removing a device ends its sessions and its agents' links.
- Closing the machine to other devices (`sharing_off`) keeps their standing. Closed, waiting, refused and removed are shown as such, never as a lost connection.
- A standard grant follows the current standard permissions after an upgrade. A grant with chosen limits keeps exactly those limits. No migration may widen one.
- Using a machine from this app and letting agents on one machine call another are separate grants, each with a direction. For agents the target has one rule: ask, allow or never.

### S1 Connect

- The relay (`infra/relay`) links accounts to machines and assigns Cloudflare tunnels. Sessions never pass through it, but Cloudflare ends TLS at its edge, so traffic is not end-to-end encrypted. Do not claim otherwise.
- Signed in, machine linked, tunnel ready and first snapshot received are four states. Never derive one from another.
- Refresh tokens rotate and only the newest is valid. The app, the daemon and the CLI take `secrets/connect-renewal.lock` (a browser tab takes an IndexedDB lease), read the credentials again and renew only if nobody else did. A renewal without an answer is retried at once, while the old token still works.
- Unlinking takes effect on this machine first and then tells the relay. Discovery never adds back a machine or a route the user removed.
- Release builds embed the production endpoints and debug builds the development stage. Packaging rejects a release that contains a development endpoint.

### Between machines

- A link credential reaches a restricted `/mcp`, pairing on behalf of a client, a read-only timeline and handoff, nothing else.
- An agent calling another machine gets the narrower of its thread's and the link's permissions. It cannot borrow a stronger thread there or go on to a third machine.
- A plain-text link is allowed only for a private IPv4 address, after the user confirms it, and never while a protected route exists.
- Handoff moves a thread with its uncommitted work. The source stops accepting writes, the target commits thread, history, first message and receipt in one transaction, and a retry uses the same request ID. Hooks do not run on import. `.env*` and `node_modules` stay behind.

## Sync

```json
{ "id": "r_01J", "op": "message.send", "params": {} }
{ "id": "r_01J", "ok": false, "error": { "code": "thread_busy", "params": {} } }
{ "stream": "thread:thr_01J", "seq": 143, "event": {} }
```

| Stream | Carries |
| :--- | :--- |
| Environment | Projects, thread summaries, approvals, agents, settings. The sidebar needs nothing else |
| Thread | Items and git progress for one thread |

- `hello` negotiates the version and lists capabilities. Check the capability, never the version, and say what happens on an older machine.
- When major versions differ, a maintenance connection can still read the daemon's info and update it. Its header, query parameter, ticket and three operations are frozen across major versions.
- `seq` only grows but has gaps. Fold by item ID. Sort by `ordinal`, the sequence number of an item's first event, never by arrival.
- A client that is too far behind gets a new snapshot instead of a replay. Every page of history carries the turn summaries of its items.
- Creating a thread and sending a message carry a command ID, stored in the same transaction as the result, so a retry is safe. Changed text, attachments or target need a new ID. A message with an unknown outcome stays pending until the machine answers.
- A send carries the thread's settings revision. A change made on another device in between rejects it. A model sent with a message steers or queues. It never stops the running turn.
- Stop carries the turn ID, so a late request cannot stop the next turn.
- Approvals are first come, first served. A later answer gets `already_resolved`.
- Wire names outlive UI names. The UI says "Done" and the wire still says `settled`, because older machines know only that word.

### Local first

The client core shows the result of an action at once and the daemon's receipt confirms it or takes it back. A remote machine takes hundreds of milliseconds, which local tests hide.

- Thread edits go through `Edit::show`. Client and daemon share the code of each rule, as in `Organization::mark_done`.
- Wait only where the machine decides: marking a running chat as done, creating or deleting a chat, docked approvals, merge, commit, push, worktree removal, pairing.
- Changes to one object go out in order (`inTurn`), never lock its controls and wait for a lost connection.
- `thread_cache` keeps chats and project pages on the device until their machine is removed or the user signs out.
- Test it by holding the reply with `tests/web/held.ts`.

## Workspaces and git

- `workspace.*` takes relative paths and checks the resolved path. Absolute paths and `~/` are readable with `filesystem:read`, except network shares and the data directory, where only `worktrees`, `scratch`, `attachments` and the thread's own folder are open.
- Files are served from a separate loopback port with signed URLs that expire after an hour and are bound to path, device and purpose. The client keeps a URL while `revision` is unchanged, because image caches key on it.
- Git runs only through `GitCommand`. Reads never write the index. A directory is "not a repository" only when git says so. A broken checkout is an error, not an offer to run `git init`.
- Every write to a pull request rechecks the commit the user saw. A missing page, an unknown version or an unclear review means "cannot merge".
- "Merge when checks pass" uses GitHub's auto-merge where the repository allows it, otherwise a row in the daemon. A new commit, a failed check, a conflict or a requested change cancels it.
- After a squash merge the branch still looks ahead of its base. It counts as merged when the checkout stands at the pull request's last commit.
- GitHub credentials stay in daemon memory. Requests that carry them never follow redirects.

### Checkpoints

- Each turn stores the whole worktree under `refs/s1/checkpoints/<thread>/ordinal/<n>` through a temporary index. The user's index, stash, branches and hooks are never touched.
- A snapshot that cannot include a file fails. It is never published incomplete.
- Files are restored only in a worktree the thread has to itself, after a backup ref is written.
- Old refs are removed from recorded rows only. Never delete refs because "no thread knows them": a development and a release daemon can share a repository.

### Worktrees

- Creating one records the intent and a lock first and releases them after thread, branch and path are stored, so a crash leaves a visible leftover.
- Removing one keeps the thread on its old path. A later message never runs in the project's own checkout instead.
- Just before any removal, check again: managed root, git registration, running sessions, local changes, commits that exist nowhere else.
- Automatic cleanup removes only worktrees s1code created and never follows symbolic links.

## Agents

Rules for every driver:

- Use the vendor's official interface. ACP agents follow the [ACP specification](https://agentclientprotocol.com/). The shared ACP session code has no vendor branches; vendor extensions live in their own module.
- Declare only capabilities that work. A declared capability that fails at runtime is our bug.
- Background probes are passive: no model request, no user MCP servers, no hooks, no sign-in.
- Prove behaviour with recorded sessions ([evals/tool-trace](../evals/tool-trace/README.md)).

| Agent | Process | Worth knowing |
| :--- | :--- | :--- |
| Claude Code | One `claude` per thread, stream-json | Closes after two idle minutes unless background work runs. On Unix a wrapper script ends the process group when the daemon dies. Changing the permission mode restarts it with `--resume` |
| Codex | One `codex app-server` per account | JSON-RPC without the `jsonrpc` field. Setting changes apply on the next turn |
| Gemini | `agy acp` per thread | Forwards only subagent calls that need approval, so the driver reads its session files for the rest |
| Grok Build | `grok agent stdio` per thread | `_x.ai/*` extensions are translated in `crates/s1-acp/src/grok/`. It can start a turn by itself |
| DeepSeek Harness | `dsh --profile acp` per thread | Take the version from `dsh --version`. The one in ACP is a constant |
| pi | `pi --mode rpc` per thread | An extension bridges `/mcp` and approvals. 0.73 still works |
| OpenCode | One `opencode serve` per launch configuration | 2.x only, HTTP and SSE with a random password |
| Other ACP agents | The registered command | Everything comes from the handshake |

- **Environment.** Agents run with the login shell's variables, including API keys. Claude Code would bill an `ANTHROPIC_API_KEY` even for a subscriber, so the daemon removes the key unless the user approved it in the terminal or set it in Settings.
- **Accounts.** Each account of an agent is a provider instance with a stable ID, its own configuration directory, probe cache and process. The app never switches accounts by itself.
- **Questions** become `Question` items on every agent that can ask. Some arrive as a message and stay open after the turn ends.
- **Steering.** A message that misses the running turn comes back as `SteerRejected` and opens the next one. It is never dropped.
- **Tool calls** go through `s1_provider::tool::mcp_body`, which also sees through the `tool_call` proxy. The daemon shortens arguments and hides secrets before storing them.
- **Items** carry codes and data. Status comes from structured fields, never from words in the output.

### Subagents and cloud agents

- A subagent an agent starts by itself gets a child thread. Its approvals appear on the child and are answered through the parent's driver.
- Vendor subagents cannot be continued from outside. A follow-up opens a new session with the child's history, and its result wakes the parent. While the parent still drives the child, messages queue.
- `isolation: "cloud"` runs a child on the vendor's machine (Grok Build only). Leaving is not stopping: closing the session or the sending process normally ends the cloud task, so the driver detaches in a specific order. Read `crates/s1-acp/src/grok/cloud.rs` before you change it.
- A cloud child starts from the parent's checkout, which must be on a branch the remote has. Folder trust is waived for that one call only: `--trust` would trust the project for good and load its hooks in later local runs.
- `cloud_agent_not_started` carries the vendor's own words to the parent agent. Once the vendor said it is creating the agent, a failure is an ordinary error, because the task may exist.
- Paths in a cloud child refer to copies in `<S1_HOME>/cloud-files/<thread>/`, never to a local file of the same name.

## Permissions

| Mode | The daemon's answer | Claude | Codex |
| :--- | :--- | :--- | :--- |
| `approval-required` | Reads pass, the rest asks | `default` | `untrusted`, `readOnly` |
| `auto-accept-edits` | Reads and edits pass. Commands and deletions ask | `acceptEdits` | `on-request`, `workspaceWrite` |
| `auto` | The vendor's own review decides. What it sends on asks | `auto` | `on-request` with `auto_review`, `workspaceWrite` |
| `full-access` | Everything passes, except requests the vendor always asks about | `bypassPermissions` | `granular`, `dangerFullAccess` |

- These modes answer the requests an agent makes. A command it never asks about runs in its own process and cannot be stopped here. Real isolation comes from the vendor's sandbox.
- For generic ACP and `dsh` the client answers by the same table. `auto-accept-edits` passes an edit only when every path resolves inside the working or tracked folders.
- "Allow for this session" covers one tool category plus one command prefix, in memory only. Deletions never offer it.
- Requests are stored, so they survive a disconnect and appear on every device.
- A child thread cannot have more permission than its parent. An explicit request for more is refused.
- A project may change its own notes, posts, watches and schedules without asking (`UNASKED_TOOLS`), because every change can be undone.

## Projects

A project is a long-lived thread that leads other threads. In code it is a `workstream` (`crates/s1-daemon/src/workstream/`). `project_id` and `s1_workspace_*` always mean a workspace folder.

- Threads it sends out are delegated children. Stopping the project stops only its own turn. Its settings limit their permissions and number.
- Normal chats, a project and its chats are three roles (`mcp/role.rs`) with their own tools and rules. A project gets no vendor subagents or schedulers. Its chats send out no work, since it would not queue or count.
- The daemon supplies facts: a note before each message, marked as s1code's, results to a waiting successor and failed checks to the thread that opened the pull request. The project hears of them after three.
- What it or its chats ask the user is an `ask` item in its chat that follows its source. Answers go to the source, without a turn.
- Failures, questions and stalls wake it at once. Other results are grouped: each wake rereads the chat.
- Instructions, memory and files live in `<S1_HOME>/workstreams/<thread_id>/`. The agent reads them and writes through `project_*` tools. A file has its own id, so cards survive a new name. A line the user wrote is never rewritten, a removed one is gone.
- Text from outside (GitHub) is data. The model that filters it has no tools and answers in a fixed format.

## Data

One SQLite file in WAL mode. Tables and migrations are in `crates/s1-daemon/src/store/schema.rs`.

- `thread_events` is the append-only log. `thread_items` holds the latest state of each item, and snapshots read it without replaying the log.
- Deltas of a finished message and intermediate states of a finished tool are deleted. That is why `seq` has gaps.
- A migration can be interrupted at any step and must continue on the next start. Test it from every released schema version.
- Chats without a workspace belong to the built-in `scratch` project, so sorting, approvals and delegation need no special case.
- "Done" is the user-facing state. Only the user marks a project done. Done chats are archived after 30 days, and deletion of archived chats is off by default. Before any of this writes, it rechecks queue, approvals, turns and delegated work in the same transaction. Any new message brings a chat back.
- Deleting rows does not shrink the file. Rewriting it needs an idle daemon, no local client and room for two copies.
- Token counts and output speed come only from what an agent reports. Unknown stays empty. Never estimate it.

## Recovery

| Before the restart | After it |
| :--- | :--- |
| A running thread | `interrupted`. The next turn resumes the vendor's session |
| Background work | Listed as lost in the next prompt. A turn that was waiting for it may continue once |
| Delegated tasks | Children resume and finished results are delivered |
| A cloud child | Reattached in the same turn |
| Pending approvals | `expired`, and the UI says so |
| Queued messages | Kept |

- When the database cannot be written, turns still end. Unsaved events are kept in order and retried, and no new turn starts until the end of the last one is stored.
- `daemon.restart` exits with code `75` and the supervisor starts it again. `daemon.stop` exits with `0` and nothing does. A daemon installed as a service refuses the second.
- A service updates through its launcher: verify the signed archive, snapshot the database, start the new version, and commit only when it is ready. Anything else restores the snapshot and the old version.
- After the app quits, the daemon stays only for work in progress or while other devices may connect. If the app itself is gone, it exits.

## Client

- Actions return `{ ok, code, id }`, where `code` is a `FailureCode`. Status, category and permission values cross the bridge as typed enums.
- `app/src/store` is the only importer of `s1-native`. Start subscriptions at module level or in `watch`, never in an event handler: they end with the scope that started them.
- A thread of your own must not touch a `Signal`. It compiles and panics at runtime. Send data through a channel to an engine task. A module function that spawns takes `&mut ModuleCx`.
- Reopening a panel shows the old value and reads again. A denied or failed read never counts as "unchanged".
- A chat seen in this run is back in one frame, with its rows, pictures and reading position. Memory is limited by size and recency, never by time.
- Drafts are one stored snapshot. If it cannot be read, keep the new text in memory and stop writing, so an empty set never replaces real drafts.
- `t(key, params)` is reactive. Call it where the text is shown. Agent answers, file names and commands are content and stay untranslated.
- Web is for development only.
