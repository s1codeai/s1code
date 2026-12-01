# s1code Architecture Design

> **Positioning**: A minimal, lightweight multi-agent coding workbench. A headless daemon runs on any development machine to drive local coding agents, while a native client lets you monitor progress, handle approvals, and send instructions from desktop and mobile.
> For agent development guardrails and integration red lines, see [AGENTS.md](../AGENTS.md). For build and testing instructions, see [DEVELOPMENT.md](./DEVELOPMENT.md). For UI specifications, see [FRONTEND.md](./FRONTEND.md). For settings specifications, see [SETTINGS.md](./SETTINGS.md). For design trade-offs, see [REVIEW.md](./REVIEW.md). For implementation order, see [ROADMAP.md](./ROADMAP.md).

---

## 1. Settled Decisions

| Topic | Decision | Rationale |
| :--- | :--- | :--- |
| Client framework | Native Shell (NSH) mixed template: TSX for views, Rust nshm crate for client core | ~120 ms hot reload for view changes while preserving state; networking, encryption, and sync stay in Rust |
| State ownership | All business state lives in Rust, exposed to TSX via read-only accessors; TSX holds only UI state | Minimal bridge surface; replacing the view layer later does not touch the state machine |
| Component library | Custom styling layer `app/src/ui/` built on top of `nsh/base` (behavior only, no appearance) | NSH officially expects each app to build its own `ui` layer; full control over appearance |
| Visual style | Minimal, text-first style | See FRONTEND.md §1 |
| Internationalization | Use i18n from the first line of UI code; default locale `en`, bundled with `zh-CN` | Separates copy from code; English also serves as the final fallback locale |
| Inner dev loop | NSH Web target + fixed scene data; daily regression on macOS native | Web target iterates fastest, but differs most from native, so it cannot be the only verification target |
| Remote authentication | Unified Noise_IK between client and remote daemon | Single handshake path; no separate signature challenge just for Tailscale |
| Orchestration | Mirror T3 Code's implementation model verbatim: 33 tools, local HTTP `/mcp`, wakeup & permission rules, peer link | Already proven by T3 in real-world usage and evals; see [ORCHESTRATION.md](./ORCHESTRATION.md) |
| Parallel writes | Follow T3: delegated tasks run in the parent checkout by default; use `isolation: "worktree"` when isolation is needed | Forcing serialization would also serialize parallel research tasks |
| Subtask wakeup | Follow T3: wake the parent thread as soon as an async subtask reaches a terminal state, coalescing multiple terminal results arriving together into one message | Lets the parent agent act on early results immediately |
| Concurrency & nesting | No hard cap | Leave orchestration limits to the agent and user |

## 2. Engineering Conventions

For language, zero-comment policy, copy i18n, and component-layer import boundaries, see [AGENTS.md](../AGENTS.md) §4; for visual rules on color tokens and icons, see [FRONTEND.md](./FRONTEND.md) §7 and §8.

## 3. Design Principles and Phase Boundaries

1. **Lightweight**: The server has zero GUI dependencies and ships as a single binary deployable to any Linux / macOS dev machine; the client is rendered by NSH as platform-native views with no Electron or WebView.
2. **Language boundary equals responsibility boundary**: Long-lived connections, encryption, device private keys, local daemon hosting, incremental sync, and state folding all live in Rust; TSX handles only composition and presentation.
3. **Agent integration mirrors T3 Code**: Claude Code and Codex connect directly to the user's installed CLIs via their native protocols, matching T3 Code; the driver layer normalizes messages from both providers into a single item model so upper layers stay provider-agnostic.
4. **Local and remote isomorphism**: Local and remote dev machines share the exact same protocol, state machine, and sync mechanism.
5. **Orchestration mirrors T3**: All threads mount orchestration tools by default (loaded on demand under Claude), child sessions are process-isolated, completion uses event-driven wakeup rather than polling, and new contexts are started explicitly.
6. **Secure by default**: Client connections never expose raw HTTP ports; the daemon exposes `/mcp` only on loopback for its own agents (with per-session Bearer tokens); daemon-to-daemon links follow T3 over HTTPS or Tailscale with OAuth; remote traffic is end-to-end encrypted so the relay never sees plaintext; private keys never leave Rust.

| Phase | Scope |
| :--- | :--- |
| **Phase 1 (MVP)** | Multi-agent integration, autonomous orchestration, remote connectivity (local managed / Tailscale / relay), 4-tier permissions & approvals, macOS desktop client; layout supports narrow viewports from day one |
| **Phase 2** | iOS / Android release, full worktree workflow, interactive terminal, project scripts, direct HTTPS / LAN transport |
| **Phase 3** | PR / Issue monitoring, scheduled tasks, Linux / Windows / TUI targets, dynamic agent UI cards |

---

## 4. Overall Topology

- **Client**: On desktop startup, launches and supervises the local `s1-daemon` (reusing it if already running), while also connecting to any number of remote daemons (called environments). Closing the window does not interrupt any running task.
- **`s1-daemon`**: Single binary responsible for agent process lifecycle, normalization, local orchestration scheduling (§8), permission adjudication, and SQLite persistence.
- **`s1-relay`**: Minimal relay that forwards ciphertext frames solely by `daemon_id`.

Nodes marked "(designed)" in the diagram (Tailscale, `s1-relay`) are not yet implemented; see §6 (and §8 / [ORCHESTRATION.md](./ORCHESTRATION.md) §9 for multi-environment peer links) for their designs.

```mermaid
flowchart LR
    subgraph Client["Client (NSH mixed)"]
        V["TSX Views<br/>features → ui → nsh/base"]
        N["s1-native (nshm)<br/>Accessors + Actions"]
        C["s1-client-core<br/>Connection · Sync · State Folding · Fixed Scenes"]
        V <--> N
        N --- C
    end

    subgraph Net["Transport (Unified Transport + Noise_IK)"]
        L["Local<br/>Unix Socket"]
        TS["Tailscale (designed)<br/>WebSocket"]
        R["s1-relay (designed)<br/>WSS Ciphertext Relay"]
    end

    subgraph Host["Dev Machine (Linux / macOS)"]
        D["s1-daemon<br/>SQLite · Orchestrator · Normalization · Permissions"]
        B["/mcp<br/>Local HTTP · Per-session Bearer"]
        A1["claude<br/>stream-json"]
        A2["codex app-server<br/>JSON-RPC"]
        D <-->|"stdio"| A1
        D <-->|"stdio"| A2
        A1 -.->|"HTTP"| B
        A2 -.->|"HTTP"| B
        B <--> D
    end

    C <--> L
    C <--> TS
    C <--> R
    L <--> D
    TS <--> D
    R <--> D
```

---

## 5. Repository Structure

| Path | Responsibility |
| :--- | :--- |
| `crates/s1-wire` | Frame format and routing header. The relay depends only on this crate so it stays insulated from business protocol changes |
| `crates/s1-protocol` | RPC envelopes, normalized events and items, DTOs, error codes, version negotiation |
| `crates/s1-transport` | Framed connections and local Unix Socket listener/connector; the `Transport` abstraction, remote transports, pairing, and Noise_IK designed in §6 will live here |
| `crates/s1-provider` | Shared driver interface (`Provider` trait, session config, emitted events, issued commands, status), agent registry, login-shell environment probing, output truncation and line-level diffs, plus offline `FakeProvider` |
| `crates/s1-claude` | Claude Code driver: spawns `claude` following T3, stream-json I/O, normalization, and approvals |
| `crates/s1-codex` | Codex driver: shared `codex app-server`, JSON-RPC I/O, normalization, and approvals |
| `crates/s1-daemon` | Headless daemon (`serve` / `agents` / `chat` CLI; `pair` / `devices` planned in §6), SQLite, orchestrator, and `/mcp` |
| `crates/s1-relay` | Zero-knowledge relay |
| `crates/s1-client-core` | Client core: connection management, sync, folding events into UI-readable state, fixed scene data source. Does not depend on NSH and can be tested standalone with `cargo test` |
| `app/` | NSH mixed project. `App.tsx` is the entry point, `theme.json` holds design tokens, `locales/` holds copy |
| `app/src/ui` | Custom styling layer: adds appearance on top of `nsh/base` behavior, see §13.6 |
| `app/src/features` | Domain UI, composing only `ui` and `store` |
| `app/src/store` | Thin wrapper over nshm accessors and actions; signals stay internal, exporting only reader functions and actions |
| `app/src/i18n` | Formatting helpers for durations, relative times, and plurals |
| `app/ext/s1-native` | nshm crate containing only `#[module]` glue; all logic lives in `s1-client-core` |
| `xtask` | Repository verification tasks; see `xtask/src/main.rs` for subcommands |

NSH's mixed template builds crates under `ext/` independently with an empty `[workspace]`, so the root workspace excludes `app/ext`, and `s1-native` depends on `s1-client-core` and `s1-protocol` via path dependencies. The trade-off is having three lockfiles in the repository, where NSH's generated `app/.nsh/rust/Cargo.lock` determines the versions used by the host and release builds; see [DEVELOPMENT.md](./DEVELOPMENT.md) §6.1 for lockfile management.

Internal crate dependencies flow strictly downward:

```text
UI                  app/src/features → app/src/ui, app/src/store
Client              app/ext/s1-native → s1-client-core
Daemon              s1-daemon → s1-claude, s1-codex → s1-provider
Protocol & Network  s1-protocol; s1-transport → s1-wire
```

`cargo xtask check-deps` enforces this (covering both the root workspace and `app/ext/s1-native`). The allowlist `ALLOWED` in `xtask/src/check_deps.rs` is the single source of truth; adding an internal dependency requires updating it with a rationale. `s1-daemon → s1-client-core` is an intentional dependency so the debug subcommand `chat` can use `DaemonClient`. `xtask mcp-tool-use` uses the daemon's tool definitions, protocol, and drivers to run orchestration evaluations.

### 5.1 Third-Party Choices

| Area | Choice | Notes |
| :--- | :--- | :--- |
| Client framework | Native Shell (`nsh.dev`) mixed | Rust engine + native platform views; TSX hot reload; one codebase targeting macOS / iOS / Android / Web |
| UI behavior layer | `nsh/base` | Behavior for virtualized lists, Markdown, diffs, inputs, overlays, etc., without styling |
| Agent integration | Hand-written stream-json and JSON-RPC line-protocol layers | Implements T3 Code's wire messages and flows without depending on any Agent SDK; see §9 |
| MCP orchestration bridge | `rmcp` | Official Rust MCP SDK, Streamable HTTP at `/mcp` (`crates/s1-daemon/src/mcp/server.rs`) |
| Async & networking | `tokio`; `axum` and `tokio-tungstenite` for remote transport (designed) | Shared across daemon, relay, and native client |
| Cryptography | `snow`, `x25519-dalek` (designed) | Noise handshakes and static keys; no Ed25519 signatures |
| Persistence | `rusqlite` (bundled, WAL) | Single file, zero external dependencies |
| Serialization & config | `serde`, `serde_json`, `toml`, `ulid` | — |

---

## 6. Remote Connectivity, Pairing, and Encryption

> Except for local Unix Socket connections (`crates/s1-transport/src/local.rs`), this section describes the design and is not yet implemented.

### 6.1 Transport

All business communication runs over a unified bidirectional framed stream `Transport`:

| Implementation | Channel | Purpose |
| :--- | :--- | :--- |
| `LocalTransport` | Unix Domain Socket (`~/.s1code/run/daemon.sock`), authorized by file permissions | Desktop client connecting to its managed local daemon |
| `TailscaleTransport` | `ws://<host>.ts.net:<port>/ws` | Direct connection inside a Tailscale tailnet |
| `RelayTransport` | Both sides dial outbound to `wss://<relay>/v1/tunnel` | NAT traversal when Tailscale is unavailable |

Both Tailscale and Relay wrap traffic in **`Noise_IK_25519_ChaChaPoly_BLAKE2s`**. Authentication uses this single path: the daemon checks the peer's static public key against its allowlist. Handshake failure and an unlisted key return the same error so pairing state is not leaked.

When Phase 2 adds direct HTTPS or LAN transports, only a new implementation in `s1-transport` is needed; the business protocol and client stay unchanged.

**Local WebSocket for Web-target development only**: Browsers cannot connect to Unix sockets. Follow [T3 Code's same-origin development proxy](https://github.com/pingdotgg/t3code/blob/main/apps/web/vite.config.ts#L1740-L1767) so the browser can use one local origin for the NSH page and the daemon connection. The planned daemon listener binds to loopback, is opt-in through `--dev-ws`, and verifies a one-time token and `Origin` before accepting a connection. The browser uses the same protocol and state reducer as the native client. The development daemon uses an isolated data directory and can register Fake Agent alongside installed providers. Release builds exclude the development listener.

### 6.2 Identity and Pairing

Each daemon and each client device holds a long-term X25519 static keypair, with `daemon_id` / `device_id` derived from the public-key fingerprint.

1. On the remote machine, run `s1-daemon pair` to print a one-time link valid for 10 minutes:
   ```text
   s1://pair?v=1&did=<daemon_id>&pk=<x25519_pub>&ep=ts:devbox.tailnet.ts.net:7420&relay=wss://relay.example.com&code=<one_time_secret>
   ```
2. On the client, paste the link or let the OS open the app via the `s1://` scheme. The view layer passes only the raw string to `pairEnvironment`; parsing and handshake run entirely in Rust.
3. The pairing handshake uses `Noise_IKpsk2`, mixing the one-time `code` as the pre-shared key. A wrong `code` fails the handshake immediately, and the daemon rate-limits failed attempts.
4. The client displays the peer fingerprint for the user to verify against the remote terminal before confirming.
5. The daemon records the device public key in `trusted_devices`; subsequent reconnects use standard `Noise_IK`, establishing a session in one round trip.

```mermaid
sequenceDiagram
    participant App as Client (s1-client-core)
    participant Net as Tailscale or s1-relay
    participant Daemon as s1-daemon

    App->>Net: Noise_IKpsk2 initial packet (psk = one-time code)
    Net->>Daemon: Forward ciphertext
    Daemon->>Daemon: Verify code is unexpired and unused
    Daemon-->>App: Handshake complete + daemon name
    App->>App: Display fingerprint for user confirmation
    App->>Daemon: PairConfirm { device_name }
    Daemon->>Daemon: Write to trusted_devices
    Daemon-->>App: PairAccepted
```

Device revocation: run `s1-daemon devices revoke <device_id>` on the remote machine to disconnect the device immediately and reject future handshakes.

### 6.3 Relay

- When a daemon registers with the relay, it first completes a `Noise_XX` handshake so the relay verifies possession of the static private key matching `daemon_id`. Hijacking another daemon's `daemon_id` is therefore impossible.
- The relay sees only the routing header (`daemon_id`, `session_id`) and ciphertext.
- Max frame size is 4 MB per connection with bounded send queues; if a queue fills, the connection is dropped and the client reconnects to catch up. Optional `relay_access_key` gates admission.

### 6.4 Daemon-to-Daemon

Follows T3's peer link ([ORCHESTRATION.md](./ORCHESTRATION.md) §9): one daemon authenticates as an OAuth MCP client against another daemon's `/mcp` endpoint, accepting HTTPS only (plaintext HTTP is allowed only for loopback and Tailscale addresses). When a cloud daemon sits behind NAT, `s1-relay` plays T3 Connect's role by forwarding `/mcp` HTTPS traffic. Client-to-daemon links still follow §6.1–§6.3.

### 6.5 Private Key Storage

Private keys exist only on the Rust side. During MVP they are stored in `~/.s1code/keys/` (`0600` permissions); before packaged release they move to the system Keychain on macOS and iOS. NSH's built-in `Storage` is plaintext key-value storage and is never used for keys.

---

## 7. Sync Protocol

### 7.1 Envelopes

```json
{ "id": "r_01J", "op": "message.send", "params": { } }
```

```json
{ "id": "r_01J", "ok": false, "error": { "code": "thread_busy", "params": { } } }
```

```json
{ "stream": "thread:thr_01J", "seq": 143, "event": { } }
```

- Immediately after connecting, both sides exchange `hello` to negotiate the protocol version. A major-version mismatch rejects the connection, and the client prompts an upgrade based on the error code.
- Errors carry only `code` and `params`, never human-readable sentences.

### 7.2 Two Event Streams

| Stream | Subscription | Contents |
| :--- | :--- | :--- |
| Environment stream | `env.subscribe` | Starts with a full environment snapshot for the sidebar and settings (`EnvSnapshot`, see `crates/s1-protocol/src/ops.rs`), then pushes incremental updates with cursor `env_seq` |
| Thread stream | `thread.subscribe { thread_id, after_seq? }` | Item-level events with cursor `seq` |

Sidebar status dots, approval counts, and subtask completion indicators all come from the environment stream, so clients do not need to subscribe to every thread.

Thread stream subscription rules:

- With `after_seq` and not far behind: replay missing events, then transition to live tailing.
- Without `after_seq`, or behind beyond the threshold: return a snapshot of the most recent N items plus `snapshot_seq`, then tail from that `seq`.
- Earlier history is paged upward via `thread.history { before_item, limit }`. Like a snapshot, each page carries the summaries of the turns its items belong to, so older turns collapse into `Worked for` the same way recent ones do.

### 7.3 Events and Items

- `thread_events` is an append-only log with strictly increasing `seq` within each thread.
- `thread_items` is a materialized view: one row per item storing its latest state along with its first and last `seq`. Snapshots read directly from it instead of replaying the log.
- Streaming text is briefly coalesced on the daemon side before hitting disk to avoid a write per delta. When a message finishes, the complete `agent_msg` is written and its delta events are purged.
- Terminal output is similarly coalesced before entering the event stream. Oversized output keeps only the head and tail with a truncation marker; spilling full output to `~/.s1code/artifacts/` is designed but not yet implemented.

### 7.4 Idempotency and Queuing

- `message.send` carries a client-generated `client_msg_id`; the daemon deduplicates on it so retries after a disconnect never duplicate a prompt.
- Messages arriving while a thread is running enter a persistent queue. User messages and subtask wakeup notifications share the same queue in FIFO order.
- The client core does not run timer-based coalescing on the engine thread; instead, each time it wakes, it drains and merges all queued updates in the channel before crossing the bridge (see §13.3).

### 7.5 Multi-Client

Multiple devices can connect to the same daemon concurrently. Approvals are first-come, first-served, and the resolution is broadcast to all devices over the environment stream; later responses receive `already_resolved`.

---

## 8. Multi-Agent Orchestration

Mirrors T3 Code's implementation model verbatim. See [ORCHESTRATION.md](./ORCHESTRATION.md) for the specification and [orchestration-tools.json](./orchestration-tools.json) for tool definitions. Highlights:

- **Tools**: 33 tool definitions are embedded in [orchestration-tools.json](./orchestration-tools.json) (matching T3 word-for-word except brand name replacement; non-orchestration product features not yet built are omitted). Runtime visibility is narrower and resolved per session in `crates/s1-daemon/src/mcp/catalog.rs`: the 4 linked-environment tools remain hidden until M3, `s1_background_wait` is scoped to providers that support it (Claude), and in-thread tools are hidden from outside clients. Mounted by default on all threads with no disable toggle.
- **Transport**: The daemon serves `/mcp` on a local HTTP listener with one Bearer token per agent session; Claude registers the HTTP server via `mcp_set_servers`, while Codex registers `s1code` and a blocking-only `s1code-direct` in `thread/start` config.
- **Rules**: `async` and `wait` (≤45 s, upgrading to wakeup on timeout), per-completion wakeup for async subtasks with batch coalescing, up to 16 KB inline results, no permission escalation for subtasks, child threads mount tools as usual, and no concurrency or nesting caps.
- **Prompt injection**: Claude uses `appendSystemPrompt` in `initialize`, and Codex uses `additionalContext` on every `turn/start`, taking T3's verbatim text minus guidance for unmounted tools.
- **Multi-environment**: Every tool accepts `environmentId`, and daemon-to-daemon communication follows T3 peer links (§6.4).

---

## 9. Agent Integration and Normalization

### 9.1 Integration and Registry

Currently connects directly to two locally installed CLIs, Claude Code and Codex, implemented line-for-line against T3 Code v0.1.13 (MIT license, `github.com/pingdotgg/t3code`) source code (flags, environment variables, wire messages, timeouts, mode mapping, and approval responses all match the source rather than guesswork). Integration of agy (Gemini, `agy acp`) and generic ACP agents is planned.

Integration rules for all drivers:

- **Official interfaces and strict ACP**: generic ACP agents follow the ACP specification (`https://agentclientprotocol.com/`). The shared ACP adapter must not branch on vendor names or add proprietary extensions or workarounds; when an agent is non-compliant or lacks a capability, downgrade via capability declarations and file an upstream issue with a minimal protocol transcript and spec section.
- **Honest capabilities**: advertise only capabilities the agent genuinely supports and let orchestration and UI downgrade for the rest; advertising a capability that fails at runtime is an s1code bug.
- **Native permission modes only**: expose only permission tiers natively supported by the agent rather than simulating missing tiers by auto-approving requests (the settled read-only auto-allow policy remains, provided the UI never promises guarantees the agent cannot enforce).
- **Passive probing**: background checks for installation, login status, and model catalogs must not open sessions, start user MCP servers, trigger hooks, or launch sign-in flows.
- **Recorded-trace verification**: verify driver behavior by replaying traces recorded from real agents (see [evals/tool-trace/README.md](../evals/tool-trace/README.md)); use unit tests for pure logic and failure paths that real agents cannot trigger on demand.

| Agent | Crate | Process | Protocol |
| :--- | :--- | :--- | :--- |
| Claude Code | `s1-claude` | One resident `claude` process per thread, wrapped in T3's `/bin/sh` supervisor script: waits for `ready` on fd 4, and terminates the entire process group when fd 3 closes (daemon exit or crash) | stream-json with the same flags, env, and control messages as Claude Agent SDK 0.3.321; approvals arrive as `can_use_tool` control requests from the CLI |
| Codex | `s1-codex` | One shared `codex app-server -c thread_unload_delay_secs=0` across all threads, released after 2 minutes idle and automatically restarted with `thread/resume` on the next message | Line-delimited JSON-RPC (without the `jsonrpc` field): `initialize`, `thread/start` / `thread/resume`, `turn/start`, `turn/interrupt`; approvals arrive as server requests |

Both drivers and the fake driver implement the `Provider` trait in `s1-provider`: the daemon issues "send turn / interrupt / change mode / answer approval / close", and drivers report "session ready / streaming text / tool item / plan / approval request / turn finished / process exited". The rest of the runtime (delta coalescing, persistence, session allowlists, turns, and state) is provider-agnostic.

**Never lose follow-up steers.** If a follow-up message arrives mid-turn or right after Stop and the driver cannot deliver it into the active turn, it bounces back as `DriverEvent::SteerRejected`, and the runtime merges it into the next turn's prompt ahead of queued messages.

**Environment and discovery.** On startup, the daemon reads the login shell once following T3 server's `fixPath`: tries `$SHELL`, the account login shell, and `/bin/zsh` in order, running `-ilc` to print `PATH` and other variables (5 s timeout, then an additional 20 s on first timeout; falls back to `launchctl getenv PATH` on macOS if all fail), placing the shell's `PATH` ahead of the inherited one. All agent processes inherit this environment, so launching from the Dock still finds CLIs under `~/.local/bin`.

**Status.** Claude runs `claude --version` followed by a handshake-only startup probe (no model request) to read account info; the probe always passes `--strict-mcp-config` with only managed MCP config so passive probing never starts the user's MCP servers. Codex launches a short-lived app-server and calls `account/read` after `initialize`. Checks run once at startup and thereafter on a configurable refresh interval (default 5 minutes; see `crates/s1-daemon/src/engine.rs`, `crates/s1-protocol/src/settings.rs`, and [SETTINGS.md](./SETTINGS.md)), retrying after 30 s if any agent is still checking. Results ship in `AgentInfo.status` (see `crates/s1-daemon/src/launcher.rs` for values).

**Permission mode mapping:**

| s1code | Claude `--permission-mode` | Codex `approvalPolicy` / `sandboxPolicy` (sent on every `turn/start`) |
| :--- | :--- | :--- |
| `approval-required` | `default` | `untrusted` / `readOnly` |
| `auto-accept-edits` | `acceptEdits` | `on-request` / `workspaceWrite` |
| `auto` | `auto` | `on-request` + `approvalsReviewer: auto_review` / `workspaceWrite` |
| `full-access` | `bypassPermissions` (plus `--allow-dangerously-skip-permissions`) | `granular` (prompts only for MCP) / `dangerFullAccess` |

Switching modes on Claude restarts the process with `--resume` (as in T3); on Codex it takes effect on the next turn. Native session IDs (Claude session ID, Codex thread ID) are persisted in `threads.agent_session_id` and used to resume after reconnects or crashes.

**Allow for session.** Claude allows by command prefix (§10.3). Codex mirrors T3 by memorizing per category: choosing "Allow for session" on a command or file edit causes subsequent requests of that kind in the same thread to automatically answer `acceptForSession`; the daemon records it as `kind:<action>` and clears it on mode change or session end.

Settings are saved to `~/.s1code/settings.json`. The launcher merges `agents.toml` → settings file to compute each agent's effective command, args, and environment, shared between probing and actual launches. Each thread persists its own model and reasoning effort. For setting semantics and hot-reload timing, see [SETTINGS.md](./SETTINGS.md).

`~/.s1code/agents.toml` can still override an agent's executable path or environment variables, with values in the settings file taking precedence:

```toml
[[agents]]
id = "claude"
name = "Claude Code"
kind = "claude"
command = "/opt/homebrew/bin/claude"
[agents.env]
CLAUDE_CONFIG_DIR = "/Users/me/.claude-work"
```

Agents inherit the user's local `~/.claude` and `~/.codex` configurations (including hooks) by default; command-rewriting hooks (such as `rtk`) do not alter s1code's classification or adjudication (see §9.2). Starting the daemon with `S1_FAKE_AGENT=1` registers an additional `fake` agent (`FakeProvider`, which plays prompt-selected scripts and defaults to the parser repair turn) for testing, integration, and demos without spending quota.

### 9.2 Normalization

Each driver normalizes CLI messages into the same item model:

1. Claude builds items from `tool_use` and subsequent `tool_result` blocks in assistant messages: Bash output comes from `stdout` / `stderr` in the result, Edit / Write diffs come from result patches, and TodoWrite becomes a plan. Only top-level text and thinking deltas are streamed.
2. Codex builds items from `item/started`, output deltas, and `item/completed`: command output appends as it runs and settles on `aggregatedOutput` and exit code at completion; multi-file changes split into separate items with key `<itemId>_<n>` from the second file onward; `/bin/zsh -lc '…'` wrappers are stripped for display.
3. Shell command classification (read, search, list, delete) uniformly goes through `s1_protocol::shell::effective_words`: environment assignments and transparent wrappers like `time`, `nice`, `timeout`, `env`, and `rtk` are stripped first (`rtk read` is treated as `cat`), so commands rewritten by `rtk` get the exact same classification, decision, and allowlist scope as the originals.
4. Items appear initially as `pending` (awaiting approval), transition to `running` once approved or auto-allowed, settle as `completed` / `failed`, or become `cancelled` if denied.

Normalized items fall into a small fixed set of kinds and **carry only typed codes and data, never sentences**: see `ItemBody` and `ActionCode` in `crates/s1-protocol/src/item.rs`. Mapping action codes to localized verbs like `"Read"` / `"读取"` happens in the view layer (see FRONTEND.md §4).

---

## 10. Permissions

### 10.1 Four Tiers

| Mode | Daemon decision on agent approval requests |
| :--- | :--- |
| `approval-required` | Auto-allow read-only; prompt the user for everything else |
| `auto-accept-edits` | Auto-allow `read` / `search` / `list` / `edit` / `create` / `move`; prompt for `execute` and `delete` |
| `auto` | Follow T3: routine actions are allowed by the provider's auto-reviewer (Claude `auto`, Codex `auto_review`), while requests reaching the daemon prompt the user; falls back to per-request approval if unsupported by the provider |
| `full-access` | Auto-allow all; Codex requests that T3 always prompts on (such as network access) still prompt |

See §9.1 for each tier's corresponding Claude `--permission-mode` and Codex approval/sandbox policies.

### 10.2 Guarantee Scope

- The four tiers are consistent **within the scope of approval requests the agent sends**: Claude's `can_use_tool` and Codex's server approval requests only appear when the agent decides to ask; commands run inside the agent's own process, so the daemon cannot intercept calls the agent never asks about.
- Real enforcement comes from the agent's own mode plus sandboxing (Codex's `readOnly` / `workspaceWrite`) or worktrees.

### 10.3 Approvals

- Three responses: Deny, Allow once, Allow for session.
- **Allow-for-session scope** is "tool category + executable name or command prefix", stored in that thread's in-memory allowlist without broadening to other commands in the same category. Delete operations do not offer Allow for session.
- Responses back to the agent follow T3's payloads: Claude `can_use_tool` receives `allow` / `deny` control responses; Codex receives `accept` / `acceptForSession` / `decline`. For Claude, session allows live only in the daemon's allowlist; for Codex, `acceptForSession` is also forwarded to Codex as in T3.
- Requests needing human confirmation are persisted to `pending_permissions` and emitted on both the thread stream and environment stream. Client disconnects do not cancel pending approvals; reconnecting displays them immediately.

### 10.4 Child Threads

Follows T3: child threads inherit the parent thread's permission mode by default; delegation may narrow it but never broaden it. If the target provider does not support the inherited mode, it downgrades to the highest mode the provider supports; explicitly requesting a broader mode than the parent is rejected with `runtime_mode_escalation_denied`.

---

## 11. Data Model

Single file `~/.s1code/s1code.db` in WAL mode with foreign keys enabled; schema version is tracked in `PRAGMA user_version`. See `crates/s1-daemon/src/db.rs` for full DDL and migrations.

| Table | Responsibility |
| :--- | :--- |
| `trusted_devices` | Paired client devices (§6.2, designed) |
| `projects` | Workspaces |
| `threads` | Thread metadata and native session ID |
| `thread_events` | Append-only event log |
| `thread_items` | Materialized item view; snapshots read directly from here |
| `turns` | Per-turn source, completion reason, and usage |
| `thread_queue` | Persistent message queue (user messages and wakeup notifications) |
| `delegated_tasks` | Orchestration delegated tasks (§8) |
| `pending_permissions` | Approval requests so they survive disconnects and reconnects |

Invariants and retention policies:

- When a message finishes, its delta events are purged; when a tool item reaches a terminal state, its earlier intermediate `item` events are purged; after a thread is archived, events older than materialized items can be compacted altogether. Thus `seq` increases strictly but may have gaps; clients fold by upserting on item ID without assuming contiguous `seq`.
- After a turn ends, the thread state is `completed` (normal completion), `cancelled`, or `failed`; `idle` is reserved for threads that have never run.
- Pinning is set or cleared via `pinned` in `thread.update`, touching only the pin flag without changing `updated_at`; archiving does not clear pinning.
- `input_tokens` / `output_tokens` are cumulative for the turn; `context_tokens` is the context token count on the turn's last model request, and `context_window` is the model's context limit (present only when reported by the agent). Claude uses `input_tokens + cache_creation_input_tokens + cache_read_input_tokens` from the last top-level request and `result.modelUsage[<model>].contextWindow` for the limit; Codex uses `tokenUsage.last.inputTokens` and `modelContextWindow` from `thread/tokenUsage/updated`.

---

## 12. Restart and Crash Recovery

Agent processes terminate alongside the daemon (for Claude, the supervisor script terminates the entire process group when the daemon exits). On startup, the daemon reconciles state:

| Pre-restart state | Handling |
| :--- | :--- |
| `running` thread | Mark `interrupted`, append a system event, mark unfinished items as cancelled; the next message resumes using the saved session ID (Claude `--resume`, Codex `thread/resume`) |
| `running` or `queued` delegation | Follow T3 recovery: child sessions resume by native ID; terminal results not yet delivered fire wakeup notifications on startup (ORCHESTRATION.md §5.2) |
| `pending` permission request | Mark `expired` and surface clearly in the UI |
| Queued messages | Preserved and sent once the thread becomes available again |

---

## 13. Client Architecture

### 13.1 Layers

```text
features  →  ui  →  nsh/base  →  nsh
features  →  store  →  s1-native (nshm)  →  s1-client-core
```

Dependencies flow strictly downward; see [AGENTS.md](../AGENTS.md) §4 for import boundaries.

### 13.2 Bridge Contract

`s1-native` is an nshm module exposing state and action APIs to TSX (see `app/ext/s1-native/src/client.rs` for exported functions). In NSH 0.7.2, the available primitives are `#[module]` functions (sync or Promise-returning) and `Callback<T>` parameters; the documented pattern of returning a Rust `Signal` as a read-only TSX `Accessor` does not compile in 0.7.2, so state reads use a "sync snapshot + change listener" pattern:

- **Environment and list state**: Fetched once as a snapshot at startup, then pushed by Rust on changes (environments, workspaces, thread summaries, agents, pending approvals, settings, etc.). Each subscription returns a `Stop` handle automatically released with its owner.
- **On-demand thread item subscriptions**: Two-tier subscription. Tier 1 pushes only a thread's list of item IDs (changing on add/remove). Tier 2 pushes per-item `ItemUpdate` (`full` or `append`): if a batch only appends text to an item, only the appended chunk crosses the bridge; other changes (creation, status/field updates, completion, reconnect catch-up) push the full item, avoiding high-frequency full transfers across the bridge. The first item-list listener on a thread triggers daemon subscription, and the last stop unsubscribes; re-subscribing passes the known `seq` to catch up on missed events.
- **Actions**: State-mutating actions are Promises in TSX returning `{ ok, code, id }`, reporting only typed failure codes on error rather than prose; in fixed-scene mode, actions other than approvals return a read-only playback failure code. `code` is typed as `s1-native`'s `FailureCode` (`PropEnum`, a string union in TSX): protocol `ErrorCode` maps into it via an exhaustive `From`, and the UI maps every code to copy via `Record<FailureCode, …>`, so adding a new code makes both Rust compilation and `nsh check` require updates on both sides. Statuses, kinds, actions, and permission modes in view fields and action params likewise use `PropEnum` (mostly generated in `codes.rs` from protocol enums with exhaustive bidirectional mappings), so TSX never handles raw protocol strings and unknown values are rejected at the bridge boundary. Thread status is computed uniformly by `s1-client-core`: when all known turns have finished before the environment stream's status update arrives, it derives the settled status from the last turn's finish reason so the UI never guesses. Local OS operations like `revealPath` return a boolean synchronously; queries like `pickFolder` and `daemonInfo` return a value or empty.

TSX type declarations are auto-generated by NSH from Rust signatures, never hand-written. `app/src/store/` mirrors snapshots and pushes into TSX signals and exports only reader functions and actions to `features`; upgrading to a future NSH release with Rust Accessors will touch only `src/store`.

### 13.3 Threading Model

- Custom threads must not write to `Signal` or hold `Callback`: `Callback` contains `Rc` so the compiler rejects it; `Signal<T>` implements `Send` and compiles, but calling `set()` from a custom thread panics at runtime (`no reactive runtime`). Because the compiler cannot catch this, it is on the review checklist and covered by tests.
- Network I/O runs on the engine's tokio threads (`background`) or dedicated threads, sending data over a cross-thread channel to a `spawn` task on the engine thread, which updates state and `post`s to TSX. Spike A measured 0.02–0.05 ms average per channel hop, holding 56–61 fps at 60 batches/sec.
- No fixed 16 ms coalescing timer: whenever the engine-thread task wakes, it drains all pending updates from the channel and merges them into a single `FrameChange` before pushing. If an item only received text appends in that batch, it pushes the combined chunk; otherwise it pushes the full item.
- Each connection session runs on a single-threaded tokio runtime (`enable_all`) on its own thread, independent of NSH's internal runtime driver config; it processes responses and events in arrival order so a subscription snapshot always reaches the engine thread ahead of subsequent events for that thread.
- Any synchronous module function that calls `spawn` must take `&mut ModuleCx` (making it return a Promise in TSX); omitting it panics at runtime with `no reactive runtime`, which the compiler also cannot catch.

### 13.4 Fixed Scenes

`s1-client-core` embeds an offline data source that replays event sequences recorded from the daemon using the fake driver. The scene is selected via the `scene` key in `Storage` rather than CLI flags because the test runner cannot read environment variables; once selected, the app enters the corresponding state directly. UI development, screenshot comparison, and demos all rely on it so frontend work is not blocked on backend progress. See [DEVELOPMENT.md](./DEVELOPMENT.md) §6.3 for values and usage.

### 13.5 Inner Development Loop

- The Web target iterates fastest, but differs the most from native in NSH (layout computed by Taffy with absolute positioning, browser text measurement, no native widgets), so every feature must be verified on the macOS native target before completion. See [DEVELOPMENT.md](./DEVELOPMENT.md) §6 for commands and setup.
- Rust in the browser compiles to single-threaded wasm without `background`, tokio networking, Unix sockets, or subprocesses. `s1-native` gates networking behind `cfg(not(target_arch = "wasm32"))`; the Web target defaults to fixed scenes and will use the dev WebSocket from §6.1 when connecting to a real daemon.
- The client's wasm dependency graph must not pull in `wasm-bindgen`, otherwise NSH requires a matching `wasm-bindgen-cli`. ID generation in `s1-protocol` (`ulid` pulls in `web-time` → `wasm-bindgen` on wasm) is therefore gated behind the default `ids` feature, and the client depends on it with `default-features = false`.

### 13.6 Custom Component Layer

`nsh/base` provides only behavior; the application supplies all appearance. NSH's own design guide recommends this: every app builds its own `ui` layer and domain screens compose only that layer.

- Location: `app/src/ui/`, one file per component or component family; domain components live in `app/src/features/` (see [AGENTS.md](../AGENTS.md) §4 for import boundaries).
- Styling entry points: `class` for the root part, `<part>Class` for subparts (e.g., `popupClass`, `backdropClass`, `itemClass`); states use Tailwind variants (`hover:`, `active:`, `focus-visible:`, `selected:`, `checked:`, `aria-expanded:`, `disabled:`).
- Tokens: all defined in `app/theme.json`, each with light and dark values; custom tokens (e.g., `success`, `warning`) automatically become utility class names.
- Icons: the `Icon` component renders monochrome SVGs from `assets/icons/` using `tintColor` to follow text color.

See [FRONTEND.md](./FRONTEND.md) §7 and §8 for visual rules and component conventions.

### 13.7 国际化

- 文案文件：`app/locales/app.yml`，rust-i18n 格式，一个文件里每个键同时列出 `en` 与 `zh-CN`。构建自动打包。
  ```yaml
  _version: 2

  approval.run:
    en: "%{agent} wants to run a command"
    zh-CN: "%{agent} 请求运行命令"
  ```
- 取用：`t("approval.run", { agent })`，来自 `nsh/i18n`。它是响应式的，切换语言后界面自动更新；必须在显示处调用，不能提前存进常量。
- 默认语言：NSH 默认跟随系统语言，本项目启动时同步 `setLocale("en")`，再异步读 `Storage` 里保存的选择覆盖。设置页提供 English、简体中文、跟随系统三个选项，选择存入 `Storage`。冷启动保存为中文时可能先闪一帧英文，若明显，把语言选择改由 Rust 侧同步读取。
- 回退：键在当前语言缺失时回退到 `en`；`en` 也没有时界面显示 `<语言>.<键>`，缺口一眼可见。
- 单复数：NSH 没有复数规则。需要区分的键拆成 `.one` 与 `.other`，由 `src/i18n` 的辅助函数按数量选择；中文两者相同。
- 时长与相对时间：NSH 没有相对时间格式化，由 `src/i18n` 用文案键拼出（如 `2m 08s` 与 `2 分 08 秒`）。数字与日期用 `Intl`，`nsh.json` 的 `locales` 声明 `en` 与 `zh-CN`。
- 来自 Rust 与 Daemon 的一切面向用户的信息都是代码加参数：动作代码、状态、错误码、通知。翻译只发生在 TSX。
- 检查：`cargo xtask check-i18n` 校验代码里用到的键在 `app.yml` 中存在、两种语言齐全、没有无人使用的键。`App.test.tsx` 对两种语言各跑一遍，并断言界面上没有 `en.` / `zh-CN.` 前缀的缺键文案；中文用 `storage: { locale: "zh-CN" }` 预置保存的选择，因为启动时强制的 `en` 会覆盖 `locale` 选项。

### 13.8 System Integration

| Capability | Approach |
| :--- | :--- |
| `s1://` links | Planned: declare `schemes` in `nsh.json` so clicking a link opens pairing directly (not yet declared) |
| Approval notifications | When the window is not frontmost, new approvals fire OS notifications via `Notifications.show` (ID `approval:<requestId>`) and retract once resolved; clicking opens the window and jumps to the thread |
| Close window without quitting | Calls `Application.setQuitMode("explicit")` at startup with controlled window `open`; Dock `reopen` reopens the window. Tray support is deferred to packaging |
| Single instance | Planned: declare `singleInstance` in `nsh.json` (not yet declared) |
| Hidden title bar | Sidebar top reserves space for the window control buttons |

---

## 14. Risks and Mitigations

| Risk | Impact | Mitigation |
| :--- | :--- | :--- |
| NSH is very new (v0.7) | Potential unknown issues in bridge, virtualized lists, IME, diff views, etc. | Verified via Spike A; all state lives in Rust so the view layer can be swapped wholesale; fallback order is NSH pure-Rust template, then GPUI |
| Claude / Codex CLI protocol drift | Renamed fields, new request types | Track T3 Code upstream; reply `-32601` or cancel unknown requests as T3 does; probe versions and refuse versions T3 flags as unsupported |
| Runaway subagents | Resource and billing blowup | Concurrency and depth caps; one-click cancel all; poll throttling |
| Parallel write conflicts | Files overwriting each other | Serialize writable subtasks in shared workspaces; worktree isolation |
| Private key leak | Impersonation of remote machines | Keys never leave Rust; Keychain storage; revocable devices |
| Relay abuse | Memory and bandwidth exhaustion | Frame size cap, bounded queues, authenticated registration, optional access key |
| Copy key drift | Untranslated keys in UI | `xtask` validation; tests cover both locales |
| Web vs. native divergence | Bugs discovered late on one platform | Daily macOS regression; native target is the acceptance bar |
