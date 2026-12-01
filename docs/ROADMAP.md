# s1code Implementation Roadmap

> **Historical snapshot note**: M0/M1 acceptance records below reflect their 2026-11-30 checkpoints, and M2 checkboxes lag implemented daemon/orchestration work; see [ARCHITECTURE.md](./ARCHITECTURE.md) and [ORCHESTRATION.md](./ORCHESTRATION.md) for current shipped behavior.
> **Status**: Finalized v2 (2026-11-30), companion to [ARCHITECTURE.md](./ARCHITECTURE.md).
> Frontend and backend run in parallel starting from M0: backend advances from M0 → M4, while frontend develops first on NSH's Web target with fixed fixture scenes and connects to the real Daemon in M1.
>
> **Progress (2026-11-30)**: All three Spikes are complete, continuing with the `mixed` approach; M0 frontend and backend are complete and accepted; M1 pipeline is wired end-to-end with the client connected to the local Daemon, and all acceptance items except a few requiring manual confirmation are verified automatically (see M1 Acceptance). Next up is M2. See [DEVELOPMENT.md](./DEVELOPMENT.md) for development and run instructions.

---

## Pre-Work Spikes

Validate the true boundaries of three external dependencies with minimal demos before building the skeleton.

### Spike A: NSH `mixed` Validation (2–3 days) ✅ [Report](./spikes/spike-a.md) (Items 5, 6, and feel pending manual confirmation; see Report §6)

Create an `nsh init --template mixed` project with one screen: streaming Markdown, a Diff, a multiline input box, and a 500-item variable-height list. Record results item by item.

| # | Verification Item | Pass Criteria |
| :--- | :--- | :--- |
| 1 | Rust background thread pushes 60 batches/sec to UI | No frame drops during scrolling or typing |
| 2 | Whether a self-owned thread can push directly back to UI | Record conclusion; if not, follow the `background` + `spawn` model |
| 3 | `List` with 500 variable-height rows, stick-to-bottom, upward history load | No scroll position jump |
| 4 | `TextView` streaming Markdown, including code blocks | Streams incrementally without full reflow |
| 5 | `DiffView` with 2,000 lines | Smooth scrolling |
| 6 | Multiline `Input` with macOS Chinese IME | Candidate window and composition state work normally |
| 7 | nshm under `ext/` depends on crates in root workspace; whether it can be a workspace member | Builds cleanly; document lockfile approach |
| 8 | Same project runs with `--target web`, networking code gated via `cfg` | Fixture scene works in browser; TSX hot reload works |
| 9 | `locales/app.yml` hot reload, runtime language switching, missing key rendering | Matches ARCHITECTURE §13.7 |
| 10 | Custom `ui/Button`, `ui/Menu`, `ui/Dialog` | Sufficient state variants and per-part class name entry points |
| 11 | Text fade mask, opacity pulse | Record support across targets |
| 12 | Edit one TSX line to seeing result; edit one Rust line to seeing result | Record both timings |

**Fallback if failed**: If any of items 1, 3, 4, or 6 cannot pass without a workaround, re-test the same screen with NSH's pure Rust template; if still unacceptable, evaluate GPUI. Because all business state lives in `s1-client-core`, only the view layer changes.

### Spike B: ACP Compatibility Matrix (1–2 days) ✅ [Report](./spikes/spike-b.md)

Against 2–3 locally installable ACP CLIs, empirically test `initialize`, `session/new` (with stdio `mcpServers`), `session/prompt`, `session/update`, `session/request_permission`, `session/set_mode`, and `session/load`.

- Deliverable 1: One-row-per-Agent compatibility matrix (which operations prompt, whether commands go through client terminal, which methods are supported).
- Deliverable 2: Raw message transcripts saved as test fixtures for `s1-fake-agent` replay.

### Spike C: `rmcp` stdio Connectivity (0.5 day) ✅ [Report](./spikes/spike-c.md)

Write a 50-line stdio tool server using `rmcp`, inject it via `session/new`'s `mcpServers`, verify the Agent discovers and calls it, and verify tokens can be passed via environment variables.

---

## Phase 1: MVP

### M0: Skeleton, Protocol Core, Headless Single Agent

**Backend**

- [x] Cargo workspace and crate directories with unified lints and logging.
- [x] `xtask`: zero-comment check and i18n key completeness check, wired into CI.
- [x] `s1-protocol`: RPC envelope, error codes, normalized items (including action codes), 3-tier permission enum, version negotiation.
- [x] `s1-acp`: single-Agent subprocess launch, handshake, new session, streaming receive, cancel; Tool Normalizer; headless terminal. (Later removed entirely in favor of connecting directly to Claude Code and Codex following T3 Code's approach.)
- [x] `s1-fake-agent`: scripted replay of Spike B transcripts. (Replaced by `FakeProvider` in `s1-provider`.)
- [x] `s1-daemon`: SQLite init and migrations; event persistence, delta coalescing, materialized items; `LocalTransport`; debug CLI chat.
- [x] Completed early (originally M1): snapshot + tail and catch-up, history pagination, message idempotency, persistent queue, 3-tier permission evaluation and per-session allowlist, `pending_permissions`, restart reconciliation.

**Frontend (in parallel)**

- [x] `app/` project, `theme.json` tokens, `locales/app.yml`, language settings.
- [x] `ui/` shared components: `Icon`, `Button`, `IconButton`, `Input`, `Menu`, `Dialog`, `Sheet`, `Tabs`, `Toast`, `ListItem`.
- [x] Fixed fixture scene data source in `s1-client-core` and accessor interface in `s1-native`.
- [x] Conversation page: step rows with 3-level expansion, detail box, file list, composer; two languages, light/dark themes, three width breakpoints.

**Acceptance**

- ✅ (2026-11-30 snapshot; `s1-acp` later removed per M0 above in favor of direct Claude/Codex drivers) Sending a command from CLI to Daemon launches a real ACP CLI (tested with both Claude and Codex), streams normalized items, and persists strictly increasing `seq` with coalesced deltas in SQLite (compaction leaves gaps; see ARCHITECTURE §11).
- ✅ Fake Agent runs the same flow with tests independent of real CLIs (`s1-daemon` E2E tests).
- ✅ Browser shows a conversation page matching the prototype using fixture scenes, complete in both English and Chinese with no untranslated keys (verified in ego-browser; 15 headless and 15 Web test cases passing in `nsh test`).
- ✅ (2026-11-30 snapshot; `nsh test` now runs in the conditional `App` CI job via `cargo xtask check-app`) CI zero-comment check and i18n key check pass. `nsh test` is not yet in CI (CI runners do not have NSH installed).

### M1: Client Connected to Local Daemon, Permissions & Approvals

- [x] `s1-native`: spawn and supervise local Daemon, `LocalTransport`, batch coalescing (replacing timed 16 ms coalescing).
- [x] Environment stream and Thread stream: snapshot + tail, reconnect catch-up, upward history pagination, message idempotency (fresh `client_msg_id` per send), persistent queue.
- [x] 3-tier permission engine: `session/set_mode` mapping, permission request evaluation, `terminal/create` gate, per-session allow scope keys, `pending_permissions` (completed in M0).
- [x] UI: sidebar (new Thread, add project), new-thread screen, approval dock and approval list, status bar (connecting / online / offline with reason). Settings page carries over M0 (language, theme); Environments and Agents sections are deferred to M2.
- [x] Restart and crash recovery reconciliation; unfinished items from the interrupted turn are marked cancelled.
- [x] System notifications for approvals; close window without quitting.

**Acceptance**

- ✅ `nsh run` launches the macOS client, auto-connects to the local Daemon (spawning it if not running), and creates multiple Threads. Adding a project uses the native folder picker and requires one manual confirmation.
- ✅ Under `approval-required`, triggering a Shell command surfaces an approval above the composer; approving it shows execution and output (verified with both fake Agent and real Claude).
- ✅ Force-killing the Daemon mid-run: client auto-restarts it, Thread shows interrupted, pending approvals expire, and queued messages execute normally after recovery (`tests/session.rs` and `scripts/live-e2e.sh`).
- ✅ Closing and reopening the client restores conversations from snapshots without replaying full history.
- ✅ Closing the window does not quit; `reopen` brings the window back (`App.test.tsx`). System notifications require manual confirmation in the packaged app.

### M2: Multi-Agent, Orchestration, Write Isolation

- [ ] `agents.toml` and `PATH` probing; Agent and model selection, with model lists sourced from Agent declarations. (Completed early: Claude Code and Codex connect directly to installed CLIs following T3 Code's approach, with login-shell environment probing and installation/login status checks; model and reasoning-effort selection and the Agent configuration settings page were completed on 2026-12-01, see SETTINGS.md.)
- [ ] Orchestration (ported from T3; see ORCHESTRATION.md §13): local HTTP `/mcp` with per-session credentials, 29 tools (4 multi-environment tools ship with M3), wakeup batches and delivery, 4-tier permissions and plan mode, Claude and Codex injection, budget tests, ported T3 orchestration evals.
- [ ] Worktree: following T3's `isolation: "worktree"` and `workspaceStrategy`, created from the parent checkout's commit.
- [ ] New context; switching Agents is equivalent to a new context.
- [ ] UI: delegation rows, child Threads, workbench Changes and Subtasks tabs.

**Acceptance**

- In a Thread with orchestration enabled, ask Agent A to delegate two subtasks concurrently (one read-only audit, one writable); subtask approvals can be handled above the parent Thread's composer; once both complete, the parent Thread wakes up once and summarizes.
- Two writable subtasks run concurrently with `isolation: "worktree"` without interfering with each other; in a Claude thread, typing `@` to pick a Codex model and requesting a review causes the parent Agent to delegate to that model via `delegate_task`.
- After starting a new context, the Agent no longer remembers prior turns while the UI stays in the same Thread.

### M3: Remote Connections (Part 1) — Pairing, Noise, Tailscale

- [ ] X25519 identity keys; `s1://pair` URL encoding/decoding; pairing handshake (`code` as PSK) with failure rate limiting.
- [ ] `s1-daemon pair`, `devices list`, `devices revoke`.
- [ ] Linked environments (following T3 peer link): OAuth pairing login to peer `/mcp`, credential store, `S1-Mode-Limit`, forwarding, remote subtasks, handoff and `thread_import`, `@machine`, and the 4 environment tools.
- [ ] Noise_IK wrapper layer; `TailscaleTransport`; exponential-backoff reconnect.
- [ ] Messages, item updates, subtask completions, and pending approvals occurring during disconnect all catch up cleanly.
- [ ] UI: pairing modal, multi-environment sidebar, connection status and reconnect prompts.

**Acceptance**

- Running `pair` on a remote Linux host and pasting the link into the macOS client connects immediately; revoking the device disconnects immediately.
- While a long-running orchestration runs remotely, quitting the client or dropping the network for 30 seconds and reconnecting catches up all events and pending approvals automatically.

### M4: Remote Connections (Part 2) — Relay, Packaging

- [ ] `s1-relay`: registration handshake, tunneling by `daemon_id`, ciphertext passthrough, frame size cap, bounded queues, optional admission key.
- [ ] `RelayTransport`; prefer direct connection when both Tailscale and Relay are configured, fail over automatically when direct is unreachable, show active path in UI.
- [ ] Move private key storage on macOS and iOS to Keychain.
- [ ] Integration tests: network drop/reconnect, tampered ciphertext rejected at relay, device revocation, subprocess reclamation.
- [ ] Packaging: macOS app; static Linux `s1-daemon` and `s1-relay`.

**Acceptance**

- Relay deployed on a small public VPS; remote and local machines on different private networks without Tailscale maintain a stable connection via the relay; packet captures show only ciphertext; restarting the relay lets both sides recover automatically without losing state.

---

## Phase 2: Multi-Platform & Deep Workflows

1. **iOS / Android**: reuse the same TSX and `s1-native` (mobile does not supervise a local Daemon; connects only over Tailscale and Relay); QR-code pairing; touch targets at least 44pt.
2. **Full Worktree workflow**: UI for merging, conflict indicators, and cleanup.
3. **Interactive terminal & project Scripts**: integrate PTY and configure project Dev / Test scripts.
4. **More transports**: direct HTTPS (with certificate fingerprint pinning) and LAN discovery.
5. **Workbench expansion**: file browser, full Diff review, commit and push.

## Phase 3: Ecosystem & Automation

- TUI target, plus Linux / Windows desktop packaging.
- PR / Issue linking, with CI failures and review comments waking the corresponding Thread.
- Scheduled tasks and Webhook triggers.
- Dynamic Agent UI: load TSX modules inside the NSH sandbox so Agents can render controlled interactive cards.
