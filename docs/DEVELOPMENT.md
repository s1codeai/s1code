# s1code Development Guide

> Companion to [ARCHITECTURE.md](./ARCHITECTURE.md), documenting how to build, run, and test the current codebase.

## 1. Repository Structure

For crate and frontend directory responsibilities and internal dependency directions, see [ARCHITECTURE.md §5](./ARCHITECTURE.md#5-仓库结构). For day-to-day development guardrails and testing principles, see the root [AGENTS.md](../AGENTS.md).

## 2. Common Commands

The daily loop is fixed: `./scripts/dev.sh` for the browser preview plus the narrowest test that covers the change (owner-facing summary: [DEV-WORKFLOW.md](./DEV-WORKFLOW.md)). Never pick ports, never call `nsh run` directly, and never build the macOS app unless the developer asks for it in the current task. Day-to-day iteration runs only the narrowest command that covers the change; commits and pushes run no full suite and do not wait for CI. Full verification happens in CI (§2.1). Run `cargo xtask ci` or `cargo xtask check-app` locally only to reproduce a CI failure or when the developer asks.

| Task | First-choice command | Touches daemon? | What it proves |
| :--- | :--- | :--- | :--- |
| Daily preview | `./scripts/dev.sh` | Yes (per-worktree `.s1dev/`) | One persistent Web preview per worktree at a fixed URL; TSX hot reload; daemon rebuild and restart on Rust edits |
| Browser regression | `npm --prefix tests/web test` | Yes (disposable `scripts/web.sh`) | Real Chromium, WebSocket, model switching and Tool Trace interactions |
| Fast static checks | `cargo xtask lint` | No | `cargo fmt --check` for the workspace and `app/ext/s1-native`, zero comments, i18n keys, crate deps, `lint-app` (oxlint, color roles, isolated app tests, `items-with-turns`), `dev-commands`, `check-doc-lang`, `roadmap check`, and `check-icons` (needs `oxlint` or `npx`) |
| Rust unit / fixture / core tests | `cargo test -p <crate>` | No | Pure logic, offline driver fixtures, in-process daemon/SQLite/MCP/reconnect, client state folding |
| Headless NSH tests | `cargo xtask test-app app/App.test.tsx` | Yes (isolated) | Real `App.tsx` behavior in `en` and `zh-CN` |
| Visual sweep (live Fake) | `cargo xtask test-app app/visual/walk.test.tsx --target macos` | No | 3 widths × 2 themes × 2 locales captures in `app/shots/walk-*.png` |
| Native macOS dev window (only when the developer asks) | `./scripts/native.sh <port>` | Yes (isolated) | Native window, focus, shortcuts, IME, and real local daemon (fresh `S1_HOME`, private `S1_SOCKET`, rejects `8790`) |
| Local macOS release (only when the developer asks) | `./scripts/package-macos.sh` | Builds the bundled daemon | Ad hoc signed `target/macos/s1code.app` for the current Mac |
| Live client-daemon E2E | `./scripts/live-e2e.sh` | Yes (isolated) | Real daemon + fake agent across connect, approval, and daemon crash/restart recovery |
| Live UI screenshots | `./scripts/shots.sh settings` or `polish` | Yes (isolated) | `LIVE_TESTS` visual regression captures in `app/shots/` |
| Real provider smoke | `cargo test -p s1-claude --test live -- --ignored` | No (direct CLI) | Locally logged-in `claude` (or `s1-codex --test live_codex`) sanity check; uses quota, excluded from CI |
| Full Rust + static CI | `cargo xtask ci` | No | Every `cargo xtask lint` check (including `fmt`), then `clippy --locked -D warnings` and workspace `test --locked` |
| Full App CI | `cargo xtask check-app` | No | `s1-native` fmt/clippy, `nsh check`, `nsh build` (with build-warning gate), and isolated headless tests (needs pinned `NSH_VERSION`) |

Check details:

- `cargo xtask lint` aggregates `cargo fmt --check` (workspace and `app/ext/s1-native`), `check-comments`, `check-i18n`, `check-deps`, `lint-app`, `dev-commands`, `check-doc-lang`, `roadmap check`, and `check-icons`; each individual subcommand remains callable on its own.
- `cargo xtask icons` regenerates `app/src/ui/icons.ts` and the specimen page `docs/icons/index.html` from the registry `app/assets/icons/icons.toml` and the SVG masters (16 grid in `app/assets/icons/`, 12 grid in `micro/`). `cargo xtask icons sheet [name|file.svg]...` rasterizes a contact sheet into `target/icons/sheet-<n>.png` and prints the paths, for looking at icons without a browser. `cargo xtask check-icons` enforces the file format, the 1 px safe margin and a centred ink box (both measured on a resvg rasterization), solid and dot rules, registry and file sync, unique meanings, no duplicate drawings, a call site in `app/src` for every icon, and fresh generated files. Rules are in [ICONS.md](./ICONS.md); the process is `.agents/skills/design-icon`.
- `cargo xtask roadmap` regenerates the milestone section of `docs/ROADMAP.md` and the visual page `docs/roadmap/index.html` from `docs/roadmap/revisions/r<N>.toml` (one full plan per revision) and `docs/roadmap/status.toml` (per-item status). Never hand-edit the generated parts; `roadmap check` fails when they are stale.
  - Mark progress with `cargo xtask roadmap status <item> <todo|doing|done|blocked|dropped> [--pr <url>] [--commit <sha>] [--note <text>]`. `done` requires a PR URL or commit; `blocked` requires a note.
  - Change the plan only through a fork: `cargo xtask roadmap fork "<title>"` copies the newest adopted revision into a draft `r<N+1>.toml`. Edit it and add one `[[changes]]` entry (`added`, `dropped`, `moved`, or `rescoped`, with a `why`) for every milestone, item, or gate whose existence, milestone, track, weeks, dependencies, or gate membership differs from the parent. The owner runs `cargo xtask roadmap adopt`, which seals the revision; editing a sealed revision fails the check.
- `cargo xtask check-doc-lang` enforces the language split in AGENTS.md: owner-facing Markdown (AGENTS.md, `docs/` except this runbook, `evals/` and `app/assets/` READMEs) must not contain English-only prose blocks of eight or more words outside code and quotes, and agent-facing Markdown (this runbook, `.agents/skills/`, `CLAUDE.md`, the PR template) must not contain Chinese outside code.
- `cargo xtask lint-app` runs oxlint (`app/.oxlintrc.json`) on `app/` (excluding `.nsh/`, `ext/`, `shots/`), checks that app-opening tests use the isolated runner (`xtask/src/live_tests.rs`), enforces color-role rules (`xtask/src/colors.rs`, policy in [FRONTEND.md §7](./FRONTEND.md#7-设计令牌)), and checks `items-with-turns` (`xtask/src/item_pages.rs`, ensuring every `s1-protocol` page carrying `Vec<Item>` also carries `Vec<TurnSummary>`). Each diagnostic names the exact rule and fix.
- `cargo xtask dev-commands` rejects obvious unsafe dev commands in `scripts/` and `.github/workflows/`: bare `nsh test`, `nsh run` on `8790` or without `--port`, `pkill -f` / `pgrep`-to-`kill`, literal `~/.s1code`, and fixed `S1_SOCKET`.
- `cargo xtask check-app` checks `nsh build` stderr for leading `warn ` lines (not `nsh check` or `nsh test`). Only the two entries in `EXPECTED_WARNINGS` (`xtask/src/check_app.rs`) are accepted: missing doc comments on exported `s1-native` items (required by zero-comment policy) and missing WebKitGTK 6.0 on Linux build hosts.
- Strict TS options follow T3 Code (`noUncheckedIndexedAccess`, `noImplicitOverride`, `verbatimModuleSyntax`, `erasableSyntaxOnly`). `exactOptionalPropertyTypes` is not enabled yet because optional props in `nsh/base` declarations generated by NSH 0.7.2 omit `| undefined`; enable once upstream declarations include it. `s1-native` clippy shares `app/target` with NSH so dependencies are not compiled twice.

### 2.1 CI

`.github/workflows/ci.yml` runs on pull requests, pushes to `main`, and `workflow_dispatch`. The `main` ruleset requires only the `Check` job, which passes when every other job passed or was skipped by `Changes`, so splitting or adding jobs needs no ruleset change. Newer pushes to a pull request cancel its older run.

| Job | Runner | Runs | Covers |
| :--- | :--- | :--- | :--- |
| `Changes` | Linux | always | Diffs the change and decides whether `App` runs; fails open to running everything |
| `Rust` | Linux | always | `cargo xtask ci`, which also lints docs code blocks, locales, and dev commands, so docs-only changes still need it |
| `App` | Linux | when `app/`, the crates `s1-native` depends on, `check-app` / `live_tests` / `source`, root `Cargo.toml` / `Cargo.lock`, or the workflow changed | `cargo xtask check-app` |

- CI uses no macOS runners. GitHub's hosted macOS arm64 runners repeatedly failed to pick up jobs and cancelled them after 15 minutes in the queue. NSH's headless test runner depends on no platform crate, so `check-app` gives the same result on Linux. The root workspace's platform differences are `cfg!` branches that compile on both. The macOS host itself is verified locally.
- `app/target` is cached with `actions/cache`, keyed by the toolchain, NSH version, and the host and `s1-native` lockfiles. `Swatinem/rust-cache` cannot hold it: it prunes every crate outside the `s1-native` dependency graph, which includes NSH's headless test runner, so the runner was rebuilt from scratch (about nine minutes) on every run.
- NSH and its TypeScript compiler are cached per NSH version; a cache miss downloads them with retries, since GitHub release downloads fail intermittently.
- `.github/workflows/agent-context-budget.yml` checks the committed byte counts of s1code's injected orchestration prompts and MCP tool catalog JSON (`crates/s1-daemon/src/mcp/budget.rs`) against the PR merge base and requires the `agent-context-increase` label on growth. It does not measure repository `AGENTS.md`, `CLAUDE.md`, or `docs/`.

### 2.2 Local Disk Maintenance

Keep cleanup separate from builds, tests, CI, and Git hooks. Reuse incremental artifacts in active worktrees and preserve the existing target paths. The documented daemon commands use `target/debug`, and NSH shares `app/target` with the native extension check. Keep any custom `CARGO_TARGET_DIR` scoped to the command that needs it.

Check free space weekly and before a cold build or several parallel worktree builds. On this Mac, use **50 GiB free** as an early warning and **20 GiB free** as a trigger to reclaim space before starting another large build. Allow more headroom when the expected build output is larger. Run these read-only commands from a worktree root to find the largest candidates.

```sh
df -h .
git worktree list
for dir in target app/target app/ext/s1-native/target; do
  if [ -d "$dir" ]; then du -sh "$dir"; fi
done
```

1. Start with the largest build directories in finished or idle worktrees. Verify that no build, test, dev server, or development daemon is using the selected directory. From that worktree root, preview the root Cargo cleanup with `cargo clean --dry-run --target-dir ./target`. After reviewing the scope, run the same command without `--dry-run`. For a verified NSH build cache, use `./app/target` as the explicit target directory. Keep each worktree and its Git changes intact.
2. Remove temporary data created for a completed test or preview after its processes exit. Let the creating script own that cleanup. Keep fixtures, screenshots, and logs needed for review or debugging. Treat a checkout under `/tmp` as a worktree until its changes have been reviewed, and keep `~/.s1code`, lockfiles, and the tracked files under `app/.nsh` intact.
3. If more space is needed, clear inactive package download caches, reinstallable dependencies backed by a lockfile, and stale app or installer caches. Use each tool's scoped cleanup command when available. For Docker, inspect build-cache usage through the runtime and scope cleanup to build cache. Keep volumes, VM disks, and running sessions intact.

Recheck free space with `df -h .` and stop once there is enough headroom. A scheduled check can report free space, with removal left to a separate maintenance session.

## 3. Running the Daemon

```sh
cargo build -p s1-daemon --features fake-agent
export S1_HOME="$(mktemp -d /tmp/s1dev.XXXXXX)"
S1_FAKE_AGENT=1 ./target/debug/s1-daemon serve
./target/debug/s1-daemon agents
./target/debug/s1-daemon chat --agent fake --approve session "Fix the failing parser test"
./target/debug/s1-daemon chat --agent claude --project ~/code/demo "Explain this repo in one sentence"
```

- `agents` prints id, status, version, and name on each line; see `crates/s1-daemon/src/launcher.rs` for status values.
- Data directories separate builds: a release daemon defaults to `~/.s1code/`, a release built with `fake-agent` (the Demo app) to `~/.s1code-demo/`, and every debug build (any `cargo build` without `--release`, and `nsh run`) to `~/.s1code-dev/`, so development code never opens the packaged app's data or socket. For tests, point `S1_HOME` (equivalent to `--home`) at a short temporary directory first (see AGENTS.md §2). Inside it, the database is `s1code.db` and the socket is `run/daemon.sock`. The daemon CLI does not read `S1_SOCKET`; pass `--socket` explicitly to both `serve` and `chat` if you need a custom socket path (see §6.2 for how the app bridge reads `S1_SOCKET`).
- Control log levels with `S1_LOG`, for example `S1_LOG=s1_daemon=debug,s1_claude=debug,s1_codex=debug`.
- In a daemon built with `fake-agent`, `S1_FAKE_AGENT=1` runs only the Fake agent and `mixed` includes the real agents. Select a scenario such as `sidebar-development` or `approvals` in the model picker or with `chat --model`. Messages are ordinary user input. Set `S1_FAKE_START_FAILURE=1` when launching the daemon to exercise provider startup failure. The fake reports increasing context usage at the end of each turn, useful for verifying the composer's context ring. Sending `/compact` (or pressing Compact in the details card) shrinks it and adds a compaction row.
- `chat` is a debug helper: it creates or reuses a project, creates a thread, sends one message, prints items line by line as `action code + target`, and exits when the turn ends. Approvals prompt in the terminal by default; `--approve once|session|deny` answers automatically.
- On startup, the daemon reads `PATH` from the login shell to discover installed agent CLIs and checks their versions and login states (see ARCHITECTURE §9.1). Log in via each CLI directly (`/login` in `claude`, `codex login`).
- If an executable is not on the login shell's `PATH`, configure its path under Settings › Agents (saved to `~/.s1code/settings.json`) or specify an absolute path in `~/.s1code/agents.toml`; see ARCHITECTURE §9.1 and [SETTINGS.md](./SETTINGS.md).

## 4. Test Layers

Pick the lowest layer that reproduces the issue—lower layers are faster and more deterministic; move up only for cross-process or cross-component behavior. Use the §2 command matrix for exact invocations.

| Layer | Location | Method and Purpose |
| :--- | :--- | :--- |
| Unit | `#[cfg(test)]` in each crate | Pure logic: normalization, command classification, settings validation, state folding |
| Driver | `crates/s1-claude/tests/`, `crates/s1-codex/tests/`, `crates/s1-provider/tests/acp_trace.rs` | Offline fake CLI / app-server scripts and recorded traces verifying wire I/O and process lifecycle (see [evals/tool-trace/README.md](../evals/tool-trace/README.md) for recording real traces) |
| Daemon integration | `crates/s1-daemon/tests/` | In-memory or temp-dir SQLite plus scripted fake driver running real server, engine, runtime, MCP, and client sessions |
| Client core | `crates/s1-client-core` | Independent of NSH; verifies event folding and socket subscriptions |
| Headless frontend | `app/*.test.tsx` | Drives real `App.tsx` and views against a seeded Fake daemon in English and Chinese via `cargo xtask test-app` |
| Client E2E | `scripts/live-e2e.sh` | Real daemon + fake agent in an isolated data directory, headlessly driving `App.tsx` across connection, recovery, and daemon restart |
| Screenshots | `app/visual/walk.test.tsx`, `scripts/shots.sh` | Isolated live-daemon multi-width visual checks |
| Real agents | `s1-claude --test live`, `s1-codex --test live_codex` | Sends one minimal message each to locally logged-in `claude` / `codex` (uses quota, `--ignored`) |

Evidence shortcuts by behavior:

| Behavior | Fastest proof |
| :--- | :--- |
| Archive / restore, nav, i18n | `cargo xtask test-app app/App.test.tsx` |
| Approvals, reconnect, crash recovery | `cargo test -p s1-daemon --test session` and `./scripts/live-e2e.sh` |
| Orchestration & `/mcp` tools | `cargo test -p s1-daemon --test mcp` |
| Settings persistence & hot reload | `cargo test -p s1-daemon --test settings` and `./scripts/shots.sh settings` |
| Responsive layout & themes (`en` / `zh-CN`) | `cargo xtask test-app app/visual/walk.test.tsx --target macos` |

The Fake provider shows four featured scenarios in the picker. Search by name for focused fixtures or select one by ID with the CLI. Pick a scenario in the composer and send ordinary text. For CLI tests, pass `--model tools-rich` to the `chat` command. Protocol recordings for real providers remain in their driver tests.

### 4.1 Daemon Test Fixtures

Use a current-thread Tokio test with `start_paused = true` for monotonic deadlines and backoff. Use `Clock::fixed` with the same paused runtime for UTC deadlines such as upload expiry, attachment cleanup, and snooze comparisons. Advance with `tokio::time::advance` to inspect intermediate states. Persisted event timestamps still use the system clock.

The SQLite migration test opens temporary copies of the version 7, 8, and 9 databases in `crates/s1-daemon/tests/fixtures/`. It checks the schema, preserves the seeded data, and runs migration twice. Version 7 covers the Git snapshot migration. Version 8 covers upgrades with an existing agent session. Update the current fixture when the schema changes.

Run `cargo test -p s1-daemon --test session isolated_daemons_keep_running_across_a_loopback_cut` to start two independent daemons and cut the peer connection while both stores remain available. The harness forwards the existing local protocol through a test-only socket.

Start `scripts/fake-github.py <state-file>` with a writable temporary copy of `scripts/fixtures/fake-github/state.json`. It prints its loopback base URL after binding. Routes match method and path, with an optional GraphQL operation name after `POST /graphql`. Each response can set `status`, provide `body` or read it from `values` with `from`, and update `values` with `set`. Prepend `scripts/fixtures/fake-github/bin` to the test subprocess's `PATH` for fake `gh auth token` and `gh auth status`. Set `S1_FAKE_GH_LOGGED_OUT=1` for the logged-out case.

## 5. Known Issues

- Agents inherit the user's local `~/.claude` and `~/.codex` configurations by default (settled). Hooks like `rtk` rewrite commands into `rtk grep …` / `rtk read …`, causing Claude to request approval for otherwise auto-allowed read-only commands; the daemon strips the wrapper before deciding, recognizes them as read/search, and auto-allows them transparently. Set `S1_LOG=permission=info` to inspect auto-allows.
- Native drivers wire `/mcp`, injected orchestration instructions, and user questions (Claude `AskUserQuestion` and Codex `requestUserInput`); see [ORCHESTRATION.md §13.1](./ORCHESTRATION.md#131-尚未对齐-t3-的地方) for remaining alignment gaps with T3. Driver-level exceptions still in effect: Claude's `ExitPlanMode` is denied, and Codex marks an interrupted turn as cancelled if it has not ended after 10 seconds rather than offering a force-stop.
- Oversized command output keeps only the head and tail; spilling full output to `~/.s1code/artifacts/` is not yet implemented.
- The daemon runs independently of the app process and keeps running after you quit the app so tasks are unaffected; to restart it, use Settings › Environments › Restart daemon. During development, stop only processes you started and recorded the PID for (see AGENTS.md §2).
- System notifications may be unavailable in unsigned dev hosts (NSH reports `unavailable`); verify approval notifications in a packaged app.
- On macOS, adding a project uses the native folder picker, which automated tests cannot drive and must be verified manually. Web has no file dialog, so it asks for a typed path instead (`tests/web/workspace-open.spec.ts`).

## 6. Frontend

`app/` is an NSH mixed project: TSX views live in `src/` (`ui` → `features`, with `store` as the only module importing `s1-native`), Rust glue lives in `ext/s1-native`, and state folding, connection sessions, and socket subscriptions live in `crates/s1-client-core`.

On macOS, the app connects to the local daemon on startup by default: if the socket is unreachable, it launches `s1-daemon serve` (in its own process group, logging to `<data-dir>/logs/daemon.log`), reconnects with backoff on disconnect, and relaunches the daemon if it has exited. Network I/O runs on a dedicated thread's tokio runtime; updates travel over a channel to the engine thread, which coalesces all queued channel updates into a single batch before pushing to TSX. The Web target uses the development WebSocket (§6.2).

### 6.1 Environment Requirements

| Tool | Purpose | Installation |
| :--- | :--- | :--- |
| NSH (version in `NSH_VERSION` of `xtask/src/check_app.rs`) | All `nsh` commands | `curl -fsSL https://nsh.dev/install.sh \| NSH_VERSION=v<version> sh`; installs to `~/.nsh` without sudo |
| rustup stable | Host and nshm crate | — |
| `wasm32-unknown-unknown` | Web target | `rustup target add wasm32-unknown-unknown` |
| `llvm-tools` | Provides `llvm-ar` needed for Web builds | `rustup component add llvm-tools`; set `AR_wasm32_unknown_unknown` when running |
| Node.js | Same-origin Web daemon proxy and its protocol test | — |
| Google Chrome | Headless browser for `--target web` | — |
| Xcode Command Line Tools | macOS host | Full Xcode not required |

The client's wasm dependency graph must not contain `wasm-bindgen` (see ARCHITECTURE §13.5), so `s1-protocol` is imported with `default-features = false`; verify with `cargo tree -p s1-client-core --target wasm32-unknown-unknown`.

There are three lockfiles:

- Root `Cargo.lock`: root workspace.
- `app/ext/s1-native/Cargo.lock`: only for running `cargo check` inside that crate directory.
- `app/.nsh/rust/Cargo.lock`: actually used by the NSH-generated host workspace, governing host and release versions. Because regenerating it resolves to latest versions, it is tracked in version control. Since it lives under ignored `.nsh/` and Git cannot re-include files inside an excluded directory, `app/.gitignore` uses four lines: `.nsh/*`, `!.nsh/rust/`, `.nsh/rust/*`, `!.nsh/rust/Cargo.lock`.

Root `Cargo.lock` triggers the `App` CI job (§2.1), but CI does not compare shared dependency versions across the three lockfiles, so `s1-native` pins `nsh-core`, `serde`, and `serde_json` with `=`; check NSH's version whenever upgrading any of them.

### 6.2 Running

For a standalone local macOS release, run `./scripts/package-macos.sh`. The script compiles the native runner and real-provider daemon, embeds the daemon beside the executable, and signs and verifies the resulting app. The production build excludes the Fake driver even when `S1_FAKE_AGENT` or old Fake entries in `agents.toml` are present. Use `./scripts/package-macos.sh --with-fake` to build `target/macos/s1code Demo.app` for testing. The Demo has its own bundle identifier, defaults to real agents plus Fake, and uses a separate data directory and socket. Both packages honor an explicit `S1_HOME` for isolated checks.

macOS native window, only when the developer asks for a native check (window, focus, shortcuts, IME):

```sh
./scripts/native.sh 8797
```

`scripts/native.sh <port>` rejects missing, invalid, or reserved (`8790`) ports, creates a fresh short `S1_HOME`, and starts a daemon on a private socket and seeds the same development replay as Web before launching NSH so the dev window cannot connect to another daemon. Without `S1_HOME`, a debug `nsh run` would use `~/.s1code-dev/`, never the packaged app's `~/.s1code/`.

| Environment Variable | Read by | Purpose |
| :--- | :--- | :--- |
| `S1_HOME` | App (`s1-native`) and `s1-daemon` CLI | Overrides the build's default data directory; daemon derives `<S1_HOME>/run/daemon.sock` unless `--socket` is passed |
| `S1_SOCKET` | App (`s1-native`) only | Overrides the socket path the client connects to (takes precedence over `S1_HOME` in `app/ext/s1-native/src/live.rs`); ignored by manual `s1-daemon` CLI invocations |
| `S1_DAEMON_BIN` | App (`s1-native`) | Explicit path to `s1-daemon`; if unset, searches beside the app executable, dev `target/debug` and `target/release`, then `PATH` |

Start the daily Web preview for the current worktree.

```sh
./scripts/dev.sh
```

`scripts/dev.sh` is the only daily entry point and it is idempotent.

- The first call checks the toolchain, claims a port for this worktree, starts a detached runner, waits until the daemon and the web client answer, and prints the URL on stdout (progress, data path, and log path go to stderr). Later calls in the same worktree print the same URL in well under a second without starting anything.
- Ports come from a hash of the worktree path in `18000-18999` and are recorded in `~/Library/Caches/s1code-dev/ports/<port>.json`, so a worktree keeps its port across runs and collisions move to the next free slot. If another program holds the registered port, the script fails and names the port instead of picking a new one.
- State lives in `<worktree>/.s1dev/` (ignored by Git): `home/` is the daemon's `S1_HOME`, plus the seeded Git sandbox, `runner.json`, and `dev.log`. The daemon socket is `/tmp/s1dev-<uid>/<id>.sock` to stay under the macOS socket path limit. Data survives restarts; `./scripts/dev.sh reset` wipes it and seeds again.
- The daemon runs with `S1_FAKE_AGENT=mixed`: the Fake agent plus installed Claude, Codex, and agy. A completed `sidebar-development` replay is seeded once. Select a scenario in the model picker and send any message.
- TSX edits patch the open page through NSH. Edits under `crates/`, `Cargo.toml`, or `Cargo.lock` make the runner rebuild `s1-daemon`; on success it restarts the daemon behind the same URL and the page reconnects with a fresh ticket, on failure it keeps the previous daemon and reports the error in `./scripts/dev.sh status`. Edits to `app/ext/s1-native` and the crates it uses are rebuilt by NSH itself.
- The runner stops itself within 30 seconds after its worktree is deleted. `./scripts/dev.sh ls` lists every registered worktree preview and `./scripts/dev.sh prune` stops previews and releases ports of deleted worktrees.
- The NSH lines in `dev.log` mention an internal `open in a browser` port. Ignore it: that page cannot reach the daemon. Always use the URL `dev.sh` prints.

| Command | Effect |
| :--- | :--- |
| `./scripts/dev.sh` | Start or reuse this worktree's preview and print its URL |
| `./scripts/dev.sh status` | JSON health: URL, data path, daemon and web state, last rebuild error |
| `./scripts/dev.sh logs [-f]` | Last 100 lines of `.s1dev/dev.log`, or follow it |
| `./scripts/dev.sh stop` / `restart` | Stop the recorded runner PID (after verifying it is this worktree's runner) / stop then start |
| `./scripts/dev.sh reset` | Stop, delete `.s1dev/home` and the sandbox, start fresh |
| `./scripts/dev.sh url` | Print the URL this worktree will use without starting anything |
| `./scripts/dev.sh ls` / `prune` | List all registered previews / clean up those of deleted worktrees |

`scripts/web.sh <port> [--fixture schema-v7]` is the disposable variant used by `tests/web` (Playwright derives its port from the worktree path in `19000-19999`). It uses a temporary data directory and Git sandbox and removes them on exit. Use `--fixture schema-v7` to inspect the migrated `Migration fixture` project. Send `SIGUSR1` to its printed PID to cut daemon connections while the page and daemon keep running; send it again to resume.

`t3.json` registers `Dev`, `Stop Dev`, and a `Setup Worktree` action that T3 Code runs when it creates a worktree (`scripts/setup-worktree.sh`: toolchain check, `cargo fetch --locked`, port claim). It builds nothing.

Run `cargo build -p s1-daemon --features dev-ws,fake-agent` and `node --test scripts/web-daemon.test.mjs scripts/dev-instance.test.mjs` to check the development WebSocket's origin and ticket checks, cursor catch-up, shutdown during startup, and per-worktree port claims.

- Saving a TSX file hot-reloads immediately; `s1-native` Rust changes trigger an NSH rebuild that resets UI state. Saving `locales/app.yml` does not trigger a reload—save any TSX file or run `./scripts/dev.sh restart` (NSH 0.7.2 limitation).
- Browser `console.log` output appears only in the browser console, not in `.s1dev/dev.log`.
- Every command prints `warn s1-native exports items without a doc comment`; this is expected due to the zero-comment convention and can be ignored.

### 6.3 Scenario models

Select a model in a new or existing Fake chat. The provider resolves the model on each turn. Variants such as `push-rejected`, `attach-demo`, and `context-compact` are separately selectable. The composer preserves the original message.

Locale is stored under `locale` (`en`, `zh-CN`, `system`) and theme under `theme` (`light`, `dark`, `system`); both can be switched in Settings.

### 6.4 Testing and Checks

Install the Web test dependencies with `npm ci --prefix tests/web` and the test browser with `cd tests/web && npx playwright install chromium`. Run `npm --prefix tests/web test` to start Chromium and an isolated Web daemon for the suite.

Use `cargo xtask test-app <file>...` (see §2) instead of invoking `nsh test` directly: it routes UI suites through `scripts/shots.sh` with a fresh temporary home, socket and Fake daemon.

- Live visual tests (such as `app/visual/walk.test.tsx`) run through `cargo xtask test-app`; tests verifying close-window-without-quitting open with `platform: "macos"`.
- `scripts/live-e2e.sh` drives a real connection using `nsh test App.tsx` stdin step mode with steps from `scripts/live-e2e.steps.js`; it launches a daemon in an isolated temporary directory and does not occupy an `nsh run` dev session.
- `app/App.test.tsx` runs once in English and once in Chinese (see ARCHITECTURE §13.7 for how Chinese is pre-seeded) and asserts that no `en.` / `zh-CN.` missing-key prefixes appear in the UI.
- Tests registered in `LIVE_TESTS` (`xtask/src/live_tests.rs`) connect to a real daemon and must only be run via `cargo xtask test-app <file>` or `./scripts/shots.sh <name>`, which prepares an isolated data directory and fake agent; screenshots are written to `app/shots/`.
- `app/visual/walk.test.tsx` sweeps 3 widths × 2 themes × 2 locales on the native host and writes screenshots to `app/shots/walk-*.png` (ignored in `app/.gitignore`). It uses `nsh test`'s window-capture capability to capture only the app window; when running headlessly where capture is unavailable, the test exits cleanly.
