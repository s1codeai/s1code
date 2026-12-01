# s1code Design Review

> **Historical snapshot (2026-11-30)**: Pre-implementation v1 review; its original assumptions (ACP, 3-tool orchestration, missing sync pieces, unverified NSH) are superseded—use [ARCHITECTURE.md](./ARCHITECTURE.md) and [DEVELOPMENT.md](./DEVELOPMENT.md) for current architecture and commands.
> Subject: v1 ARCHITECTURE.md and ROADMAP.md · Date: 2026-11-30
> NSH-related conclusions are based on the official v0.7.2 documentation and skill docs in the repository, **not verified locally** (`nsh` is not yet installed on this machine).
> This document is a review record. All decisions have been incorporated into the v2 specification; [ARCHITECTURE.md](./ARCHITECTURE.md), [ROADMAP.md](./ROADMAP.md), and [FRONTEND.md](./FRONTEND.md) are authoritative.

## Decisions (2026-11-30)

| Topic | Decision | Recorded in |
| :--- | :--- | :--- |
| 1.1 Pure Rust vs. TSX | **TSX + Rust** (NSH mixed). All business state lives in Rust; views are read-only | ARCHITECTURE §1, §13 |
| 1.2 Web-first development | Use NSH's Web target as the inner dev loop with fixed fixture scenes; daily macOS native regression | ARCHITECTURE §13.5 |
| Component library | Do not use `nsh-longbridge`; build a custom styling layer on top of `nsh/base` | ARCHITECTURE §13.6, FRONTEND §8 |
| Internationalization | Built-in i18n by default, English as the default language, bundled with Simplified Chinese | ARCHITECTURE §13.7, FRONTEND §9 |
| Engineering conventions | Chinese for documentation and collaboration; zero comments in code | ARCHITECTURE §2 |
| P0-1 Client section | Rewrite against real NSH APIs: project layout, bridge contract, threading model | ARCHITECTURE §5, §13 |
| P0-2 Event stream | Coalesced delta persistence, materialized items, snapshot + tail, history pagination | ARCHITECTURE §7, §11 |
| P0-3 Environment-level event stream | Add `env.subscribe` | ARCHITECTURE §7.2 |
| P0-4 Permission wording | Change to "consistent within the scope the Agent asks about"; terminal gate; session allow keyed by scope | ARCHITECTURE §10 |
| P0-5 Concurrent writes | Serialize writable subtasks in a shared workspace; pull minimal Worktree into M2 | ARCHITECTURE §8.2, ROADMAP M2 |
| P0-6 Crash recovery | Startup reconciliation; add `interrupted` and related statuses | ARCHITECTURE §12 |
| P1-1 Authentication | Standardize on Noise_IK, drop Ed25519 | ARCHITECTURE §6.1 |
| P1-2 Relay & pairing | Authenticate registration handshakes; use pairing code as PSK with rate limiting | ARCHITECTURE §6.2, §6.3 |
| P1-3 Bridge token | Pass via environment variable | ARCHITECTURE §8.1 |
| P1-4 Wakeup semantics | Wake only when all finish or on first failure; cap `wait`; rate-limit polling in Daemon | ARCHITECTURE §8.3 |
| P1-5 RPC details | Envelope, error codes, idempotency, persistent queue, first-wins across multiple clients | ARCHITECTURE §7 |
| P1-6 Switching Agents | Treat as a new context; source model list from Agent declarations | ARCHITECTURE §8.3, §9.1 |
| P1-7 Spike & M1 | Turn Spike A into a checklist with pass criteria; start frontend in parallel from M0 | ROADMAP |
| P1-8 Testing | Move fake ACP Agent up to M0 | ROADMAP M0 |
| P1-9 UI gaps | Dedicated placements for plan, thought, history pagination, notifications, and error states | FRONTEND §4, §6 |
| P2 items | Split frame definitions into `s1-wire`; schedule Keychain for M4; complete the data model | ARCHITECTURE §5, §6.4, §11 |

In Section 1.1 I initially leaned toward pure Rust, judged by the turnaround time from editing one UI line to seeing the result. The final decision is TSX + Rust, while still recording that timing in Spike A as a fallback reference.

## Overall Assessment

The core direction is sound: headless Daemon separated from clients, protocol converged on ACP, `seq`-based event stream, 3-tool orchestration, and Noise end-to-end encryption all reinforce one another and do not need to be overturned.

Risks are concentrated in three areas—all places written with certainty that have not yet been verified or defined:

1. **The client section does not match NSH's actual API** (project structure, bridge primitives, threading model).
2. **The sync protocol is only half-defined**: it has `after_seq` catch-up, but no snapshots, no environment-level event stream, and no idempotency.
3. **The "100% consistent" permission promise exceeds what ACP can guarantee**.

---

## 1. Two Open Decisions

### 1.1 Pure Rust vs. TSX for the Frontend

All three NSH templates are first-class citizens (`ts` / `mixed` / `rust`), and both paths work. The differences are:

| Dimension | TSX (`mixed` template, current plan) | Pure Rust (`rust` template) |
| :--- | :--- | :--- |
| Change turnaround | Hot reload ~120 ms; unmodified components keep state | Recompile and restart the app, losing state; Rust has no hot reload |
| UI authoring | JSX + Tailwind v4 utility classes | Plain functions + chained typed styles (`.px_5()`, `.rounded(px(10.0))`), no macros; `Signal` is `Copy` |
| Boundary with core | Via nshm: `#[module]` functions, `Callback`, read-only `Accessor`; `.d.ts` auto-generated | No boundary; protocol types enter views directly, non-exhaustive `match` fails to compile |
| Runtime | Native target bundles QuickJS | No JS VM |
| Memory (macOS, official numbers) | ~20 MB | ~19 MB |
| Bundle size (macOS binary / zip) | 19.8 / 9.5 MB | 12.4 / 6.0 MB |
| Web target | TSX runs on the browser JS engine with hot reload | Entire app compiles to wasm; every change requires a rebuild |
| Testing | `nsh test` (headless `*.test.tsx`) | `cargo test` + `nsh_testing::Headless` |
| Official positioning | "TSX suits most apps" | "business logic is large and demanding: trading, editors, data-heavy tools" |
| Phase 3 dynamic cards | Supported natively | Can still layer TSX screens onto a Rust app, bundling QuickJS then |

**Conclusion: Pure Rust is viable and I lean toward it—for "unification," not "performance."**

- The memory and size gap is tiny (1 MB RAM, 7 MB bundle) and not a deciding factor.
- The real gain is deleting an entire layer: the §9.2 bridge contract, JSON round-trips, and dual builds all disappear; when adding a new card type, the compiler points to every place across protocol enums, normalization, and views in one language. The hottest paths (streaming text, terminal output) wire signals straight into views without designing a cross-boundary delta protocol.
- There is only one cost, but it is real: **no hot reload**. Tweaking spacing or card styles goes from 120 ms to "compile + restart + navigate back to that screen."
- "The UI does not involve complex interactions" mostly holds: heavy interactions (streaming Markdown, Diff, virtual lists, IME) are handled by NSH components, leaving composition to the app layer. Still, visual polish has a sizable surface area, which must be compensated by the two points below.

**Decide by one number**: measure the time from editing one UI line to seeing the result in Spike A. Under 5 seconds, choose pure Rust; noticeably slower, choose `mixed`. Official docs do not publish this figure.

**Either way, two things hold true**:

- **Keep all state in Rust** (thread list, timeline items, approval queue are all Rust-side Signals), with views strictly rendering. Switching between the two paths then means rewriting a dozen views rather than the state machine; `app/src/stores/` from the proposal is unnecessary.
- `nsh_base` provides behavior only, with zero styling, so a custom styling layer is unavoidable. We can evaluate the `nsh-longbridge` component library (one Rust implementation shared by TSX and Rust, requires NSH 0.7, currently "web and desktop first").

### 1.2 Should We "Develop on Web First, Compile Other Targets Later"?

Depends on the choice in Section 1.1.

**If TSX: yes, using NSH's own Web target.**

- `nsh run App.tsx --target web` starts a dev server, compiles the Rust engine to wasm, renders UI as HTML / CSS, and hot-reloads TSX edits. The same codebase later builds macOS / iOS / Android packages directly.
- **Do not spin up a separate React / Vue web frontend to "port" later**. NSH's TSX is not the DOM: there is no `window` / `document`, npm UI libraries cannot be used, and reactivity is Solid-style signals. That code would not carry over.
- Web is the NSH target that diverges most from native (Taffy computes layout then applies absolute positioning, text is measured by the browser, native components are no-ops on Web). So the workflow should be "Web for the inner loop + daily macOS regression," not "compile native later."
- Client core cannot run unchanged in a browser: wasm is single-threaded with no `background` / `blocking`, and cannot use tokio networking, Unix sockets, or subprocesses. The Web stage can only bind to fixed fixture scenes; connecting to a real Daemon requires a dev-only loopback WebSocket **that validates `Origin` and token**, otherwise any web page could drive local Agents.

**If pure Rust: do not go Web-first; go macOS native-first instead.**

- The Web target's advantage (hot reload) does not exist in pure Rust, and it adds wasm compatibility constraints.
- "Rapidly finalize design in the browser" is covered by the [HTML prototype](./prototype/index.html): lock down visuals and interactions in the prototype, then transcribe during Rust implementation to minimize the cost of having no hot reload.
- iOS / Android compile the same Rust directly in Phase 2; Web / TUI are not committed and can add `cfg` networking gates later if needed.

---

## 2. Must Fix (P0)

### P0-1 Client Section Does Not Match NSH's Real API

Affects ARCHITECTURE §2, §3, §9.2.

- **Project structure**: The real `mixed` template puts `App.tsx` at the project root and Rust under `ext/<name>-native/`, with that crate carrying an empty `[workspace]` to build independently. The proposal wrote `crates/s1-client-nshm` + `app/src/App.tsx`. `nsh.json` dependency paths can point outside the project and the entry point can be changed, but the docs do not state whether it can be a member of a parent Cargo workspace.
- **Bridge**: There is no "batch Signal push" primitive. There are only three primitives: `#[module]` functions (sync or returning a Promise), `Callback<T>` parameters, and read-only `Accessor`s returned from `Signal` / `Memo`.
- **Threading**: `Signal` is not `Send`. The documented pattern uses `background(fut)` to compute on the engine's built-in tokio threads, then writes to `Signal` back inside a `spawn` task on the engine thread. The proposal's "own Tokio pool + 16 ms batch push" must be rewritten around this model; whether pushing back to the UI from a self-owned thread is supported is undocumented and is the first item to verify in Spike A.

**Recommendation**: Rewrite §9.2 in full; if pure Rust is chosen, delete this layer entirely.

### P0-2 Event Stream Lacks "Snapshot + Tail" and Compaction

Affects §4.3, §8.

- Every event (including `agent_delta`) is persisted individually, and subscriptions replay everything via `after_seq`. Per-token DB writes cause write amplification, and opening a long Thread for the first time would replay tens of thousands of deltas.
- How in-place updates for `tool_card` collapse in an append-only log is undefined.
- The 64 KB ring buffer for terminal output lives only in memory; catching up on output produced during disconnects is undefined.

**Recommendation**:

1. Coalesce deltas on the Daemon side every 50–100 ms before persisting; when a message completes, write the full `agent_msg` and allow its deltas to be pruned.
2. Add a materialized table `thread_items(item_id, kind, payload, first_seq, last_seq)`.
3. Have `thread.subscribe` return a snapshot of the latest N items + `snapshot_seq` first, then tail by `seq`; paginate older history upward.
4. Coalesce terminal output into the event stream as well.

### P0-3 Missing Environment-Level Event Stream

Sidebar status indicators, the global approval overlay, and subtask completion notices all depend on changes in **unsubscribed** Threads, yet the protocol only defines `thread.subscribe`. §7.2 mentions "bundled global event broadcasts" without defining them.

**Recommendation**: Add `env.subscribe`. On connect, send an environment snapshot (projects, Thread list and statuses, all pending approvals), then stream deltas using an independent cursor.

### P0-4 "100% Consistent Behavior" for Permissions Overpromises

Affects §7.1.

- `session/request_permission` only fires when the Agent **chooses to ask**. With `fs` capability declared as `false`, file reads and writes happen through the Agent's own tools; the Daemon can neither see nor block calls that do not ask.
- What the Daemon can truly enforce is `terminal/create`, which it owns. It should put a gate there as well rather than relying solely on the Agent asking.
- What an "Allow for Session" allowlist matches against is undefined. Matching by "tool type" would mean allowing `cargo test` once allows every Shell command.

**Recommendation**:

1. Reframe the guarantee as "consistent within the scope the Agent asks about," and have Spike B produce a per-Agent compatibility matrix (which operations prompt, whether commands go through client terminal, whether `set_mode` is supported).
2. Key session-level allow rules by "tool type + executable name or command prefix"; do not offer session-level allow for destructive delete operations. The prototype already follows this design.
3. Persist the `options` supplied by the Agent in the ACP request and respond with its `optionId`.

### P0-5 Concurrent Sub-Agents Sharing One Working Directory

M2 allows 4 concurrent sub-Agents, while Worktree isolation is scheduled for Phase 2. Two writable sub-Agents editing the same tree concurrently will overwrite each other—a problem that will hit on day one of orchestration.

**Recommendation** (pick one): pull minimal Worktree support (create, then merge or discard on completion) into M2; or specify in M2 that concurrent subtasks are read-only by default and write tasks run serially.

### P0-6 Daemon Restart and Crash Recovery Are Undefined

ACP subprocesses terminate with the Daemon. How running Threads, running delegations, and parent Threads waiting on subtasks wrap up is unspecified beyond marking pending approvals as `expired`.

**Recommendation**: Reconcile on startup: mark running Threads as `interrupted`, mark their delegations failed, and wake parent Threads; for Agents supporting `session/load`, attempt recovery. `threads.status` is also currently missing `completed` / `cancelled` / `interrupted`.

---

## 3. Should Fix (P1)

| # | Issue | Recommendation |
| :--- | :--- | :--- |
| P1-1 | Two auth schemes coexist: Ed25519 challenge on Tailscale, Noise_IK on Relay | Standardize all remote transports on Noise_IK, using the X25519 static public key fingerprint as device identity. Drops `ed25519-dalek` and one handshake path; move Noise up to M3 so M4 only adds the relay |
| P1-2 | Relay `daemon_id` registration is unauthenticated; anyone can squat an ID and cause DoS | Require the Daemon to prove key possession on registration; mix the pairing code into the handshake as a PSK with rate limiting to block online guessing |
| P1-3 | `mcp-bridge --token` is passed as a CLI argument, readable from process lists by other local users | Pass via an environment variable or inherited file descriptor |
| P1-4 | Every subtask completion wakes an idle parent Thread; two subtasks finishing minutes apart trigger an extra turn | Default to waking when "all complete or first fails"; cap `wait` mode with a timeout that transitions to async; rate-limit `s1_task status` ("no polling") on the Daemon side |
| P1-5 | Missing RPC details | Add request IDs, error model, and version negotiation; add `client_msg_id` to `sendMessage` for idempotency; make approvals "first-wins and broadcast result" across multiple online clients; persist the message queue on the Daemon and define its ordering relative to auto-wakeup |
| P1-6 | Switching Agents actually switches ACP sessions and clears context, which neither protocol nor UI expresses | Make it explicit as a "new context" in both protocol and UI; take the model list from Agent handshake capabilities instead of static strings in `agents.toml` |
| P1-7 | M1 is overloaded; Spike A is only 1–2 days with no pass criteria and no fallback | See Section 5 |
| P1-8 | Integration testing is pushed to M4 | Build a scripted fake ACP Agent in M0 that replays transcripts recorded in Spike B; serves unit tests, UI fixture scenes, and demos simultaneously |
| P1-9 | MVP is missing several UI capabilities | No slot for Agent plan or thought; missing history pagination, system notifications for approvals, error states for uninstalled / unauthenticated / crashed Agents, and Thread rename / archive. See [FRONTEND.md](./FRONTEND.md) |

---

## 4. Can Defer (P2)

- `s1-relay` depends on `s1-protocol`: the relay should only know frame headers; depending on the business protocol couples it to business-version churn. Split out a minimal frame definition crate.
- Private key storage: NSH only provides plaintext `Storage`, with no Keychain API. Keychain integration must be wired up in Rust ourselves—budget time for it in the plan.
- Data model: missing schema version number, `options` field on `pending_permissions`, permission and depth fields on `delegations`, and token usage; `thread_events` lacks a retention policy.
- Built-in NSH system capabilities can be used directly: registering the `s1://` URL scheme (clicking a link launches pairing), system notifications, tray icon, close-window-without-quitting (`quitMode: "explicit"`), and launch at login.

---

## 5. Roadmap Adjustment Recommendations

1. **Change Spike A to "build the same screen twice"**: streaming Markdown + one Diff card + input box + 500-item variable-height list, half a day each in `rust` and `mixed` templates. Record edit-to-visual turnaround time, LOC, whether streaming drops frames, Chinese IME behavior, and memory. Document explicit pass criteria and the fallback (GPUI) if it fails.
2. **Parallelize frontend and backend**: During M0, build the frontend against fake-Agent fixture scenes instead of waiting for M1.
3. **Split M1 into two stages**: M1a builds the shell, timeline, and 5 card types (fixture data); M1b connects the real Daemon and permissions.
4. **Pull forward**: fake ACP Agent, snapshot subscriptions, and crash recovery into M0–M1; minimal Worktree into M2; Noise into M3.

---

## 6. Unverified Items

- `nsh` is not installed on this machine, so none of the NSH findings have been empirically verified.
- Official docs do not provide rebuild times after Rust edits.
- Whether `Callback` can be invoked from another thread and whether an nshm crate can live inside a parent Cargo workspace are undocumented.
- Actual behavior of each ACP CLI has not been tested locally. This machine has `claude` and `codex` installed, but not the `claude-code-acp` / `codex-acp` adapters, nor `gemini` / `opencode`.

## References

- NSH docs: <https://nsh.dev/docs> (platforms, Web, nshm, Rust, performance report, comparisons)
- NSH repository and skill docs: <https://github.com/longbridge/nsh> (`mixed.md`, `rust.md`, `rust-ui.md`, `tsx.md`, `tooling.md` under `skills/nsh/references/`)
- Component library: <https://github.com/longbridge/nsh-longbridge>
