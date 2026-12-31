# Development

How to build, run and test. Rules are in [AGENTS.md](../AGENTS.md), releases in [RELEASE.md](./RELEASE.md).

## Commands

Run the narrowest command that proves the change. CI runs everything else.

| Task | Command |
| :--- | :--- |
| Preview | `./scripts/dev.sh` |
| Static checks | `cargo xtask lint` |
| Rust | `cargo test -p <crate> --lib <filter>` or `--test <file>`. Without a target every test file is linked |
| App, headless, both languages | `cargo xtask test-app app/App.test.tsx` |
| Browser | `npm --prefix tests/web test -- <spec>` |
| Client and daemon together | `./scripts/live-e2e.sh` |
| Real agent, uses quota | `cargo test -p s1-claude --test live -- --ignored` (also `-p s1-codex`) |
| Project chat with a real agent, uses quota | `cargo test -p s1-daemon --test project_lead -- --ignored --nocapture`, before and after a change to `workstream/prompt.rs` |
| What CI runs | `cargo xtask ci`, `cargo xtask check-app`. Only to reproduce a CI failure |
| Native window, native screenshots, packages | `./scripts/native.sh <port>`, `./scripts/shots.sh <suite> macos`, `./scripts/package-macos.sh`. Only when the developer asks: each builds a full macOS host |

First use in a checkout: `rustup target add wasm32-unknown-unknown`, `rustup component add llvm-tools`, NSH at `NSH_VERSION` from `xtask/src/check_app.rs`, Node.js, Chrome. For browser tests also `npm ci --prefix tests/web` and `npx playwright install chromium` in `tests/web`.

## Preview

`./scripts/dev.sh` starts this worktree's one Web preview or prints its URL again. Subcommands: `status`, `logs -f`, `stop`, `restart`, `reset`, `url`, `ls`, `prune`.

- TSX reloads on save. A Rust edit rebuilds the daemon. If the build fails, the old daemon keeps running and `status` shows the error.
- Data lives in `.s1dev/`. The port is fixed per worktree. Ignore the other port that `dev.log` mentions.
- Pick the Fake agent and a scenario in the model picker to test a turn for free. Real agents in the list use the developer's sign-in and quota.
- After editing `app/locales/app.yml`, save any TSX file.
- If the page does not change, restart the preview. The watcher can stall.
- The preview cannot show the window frame, native menus and dialogs, input methods or native text metrics.

### Screenshots

1. Open the preview with a browser tool at 1200 × 800, set in every capture script.
2. Capture before the edit, then after it. Add the dark theme and `zh-CN` when the change touches them.
3. Wait for a `[data-testid]`, not for a delay. Save to `app/shots/`, which git ignores.

A headless app test draws nothing.

## Lint

`cargo xtask lint` runs all of these. Each message names the rule and the fix.

| Check | Catches | Code |
| :--- | :--- | :--- |
| `check-comments` | Comments in code, config and code blocks | `xtask/src/comments/` |
| `check-i18n` | Literal text, missing or unused keys, wrong placeholders, broken copy rules | `xtask/src/i18n/` |
| `check-deps` | A new edge between crates, versions that disagree | `xtask/src/check_deps.rs` |
| `check-homes` | A second copy of something that has one home, silent storage errors, sleeps and one-shot reads in tests | `xtask/src/homes.rs` |
| `lint-app` | oxlint, colors, control sizes, alignment, test IDs, read keys, tests that expect removed copy | `app/.oxlintrc.json`, `xtask/src/lint_app.rs` |
| `check-docs` | Text that is not English, dead paths and anchors, documents over their size | `xtask/src/docs/` |
| `check-public` | Personal paths, hosts, addresses and keys in the repository, commits signed with a private address | `xtask/src/public.rs` |
| `dev-commands` | Unsafe commands in scripts and workflows | `xtask/src/dev_commands.rs` |
| `agent-context` | Prompts and tools that grew since `main`. Only a note, but CI refuses growth without a label | `xtask/src/context.rs` |
| `check-icons` | Icon format, registry, stale generated files | `xtask/src/icons/` |
| `nsh check app` | Type errors, when `app/` or a crate it uses changed | `xtask/src/check_app.rs` |

- To add a rule, extend the closest check and give it one test that must fail and one that must pass.
- A rule for "this belongs in one file" is a new entry in `HOMES`.
- Checks that compare with `main` use the merge base. Set `S1_LINT_BASE=<commit>` in a checkout without an upstream.
- `cargo xtask icons` regenerates `app/src/ui/icons.ts` and `docs/icons/index.html`. Never edit generated files.

Production code has a second clippy pass, `scripts/clippy-production.sh -p <crate> --lib` (`--bins` for a binary): no function over 100 lines, no `unwrap()`, no `_` arm that hides one variant.

## Before a push

| Changed | Run |
| :--- | :--- |
| Rust | `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate>`, production clippy |
| Behaviour or layout of the app | The affected spec in `tests/web` |
| A label or a layout constant | Search `app/` and `tests/web` for the old value |
| Tool descriptions or prompts | `cargo xtask mcp-tool-use --context` |
| Code behind `#[cfg(windows)]` or `#[cfg(target_os = "linux")]` | Read it again. Only CI compiles it |

## CI

`.github/workflows/ci.yml` runs on pull requests and on `main`. Only `Check` is required, and it fails when any other job fails.

- `Changes` selects jobs by path. App tests, browser tests and Windows tests run in three shards.
- `Rust test 2/2` runs every `tests/*.rs`. Windows runs the same tests.
- Only `main` saves caches. Two jobs share a cache only if they call Cargo with the same packages and features.
- There are no macOS runners. App tests run on the Linux GTK host.
- `agent-context-budget.yml` compares the size of the injected prompts and tools with `main`.

### When a job fails

1. Open the failing job, not `Check`, and find the first assertion or compiler error.
2. Look at the snapshot: which chat, checkout, agent and focus did the test have? Specs in one shard share a daemon, so run the spec together with the one before it.
3. A timing failure usually shows with a slower CPU. Use `Emulation.setCPUThrottlingRate` through CDP.
4. A rerun that passes proves nothing. Keep the log and say that the cause is open.

| Symptom | Usual cause |
| :--- | :--- |
| Wrong chat or turn | Lists recycle rows, so DOM order is not screen order and hidden copies stay. Select by content or position (`tests/web/checkout.ts`, `tests/web/scenarios.ts`) |
| Focus is lost right after the page opened | It shows a new chat for a moment, then the recent one. Start with `openSeededThread` (`tests/web/checkout.ts`) |
| A row is never found | It is below the fold of a virtual list. Scroll to it or ask the daemon |
| A control ignores the press after a reconnect | Old text is still on screen. Wait until the control is enabled |
| Works on macOS, fails on Linux | `Escape` does not reach a modal dialog under GTK. Use `id:dialog-close` |
| Works here, fails on Windows | Unix-only code without `#[cfg(unix)]`, or `/` against `\` |
| `AddrInUse`, `WouldBlock`, `ExecutableFileBusy` | A child process holds the port, lock or script, or another test took the port of a daemon that restarts. Give the test a file of its own, or use `install_script` or `keepOwnPorts` |

## Tests

Use the lowest layer that shows the problem.

| Layer | Place |
| :--- | :--- |
| Unit | In each crate |
| Driver | `crates/s1-*/tests/`, with fake CLIs and recorded sessions |
| Daemon | `crates/s1-daemon/tests/`, with the scripted Fake agent |
| Client state | `crates/s1-client-core` |
| App | `app/*.test.tsx` |
| Browser | `tests/web/` |

- Time: `start_paused = true` and `tokio::time::advance`, or `Clock::fixed`. Never a real sleep.
- A new schema version needs a fixture of the previous one in `crates/s1-daemon/tests/fixtures/`.
- GitHub: `scripts/fake-github.py` serves a copy of `scripts/fixtures/fake-github/state.json`. A fake `gh` is in `scripts/fixtures/fake-github/bin`.
- Several machines: `machine-access.spec.ts` starts its own daemons. The fake relay must answer `offline` like the real one for a machine that is not ready yet.
- SSH against a real host: `S1_SSH_TARGET=<alias> S1_SSH_TEST_HOME=<new name> cargo test -p s1-client-core --features net --lib a_real_machine_is_set_up -- --ignored --nocapture`. Use a disposable host.
- Speed: count rows, requests or processes, not time.
- A state that lasts one frame: record it with `changesTo` from `tests/web/changes.ts`.

## Running the daemon by hand

```sh
cargo build -p s1-daemon --features dev-ws,fake-agent
export S1_HOME="$(mktemp -d /tmp/s1dev.XXXXXX)"
S1_FAKE_AGENT=1 ./target/debug/s1-daemon serve
./target/debug/s1-daemon chat --agent fake --approve session "Fix the failing parser test"
```

- Data directories: release `~/.s1code`, demo `~/.s1code-demo`, debug `~/.s1code-dev`. Keep `S1_HOME` short, because macOS limits socket paths to 104 bytes.
- Always build with the features above. Another set compiles the daemon again.
- `S1_FAKE_AGENT=mixed` adds the real agents. `S1_LOG=s1_daemon=debug` raises the log level.

## NSH

- `app/` has three lockfiles. Pin `nsh-core`, `nsh-dev` and `nsh-platform-macos` to the CLI version with `=`.
- Web builds go through `scripts/lib/web-cargo.sh`, which applies `scripts/lib/nsh-web.patch` to copies of the crates.
- When you upgrade, drop the patches the release covers. Then check editor and diff row recycling, `Tab` in both directions, masked fields, and that a failed first read of storage never leads to a write.

## Builds and disk space

- At most four `rustc` processes run on the machine and one builds `s1-daemon`. A build that seems stuck may be waiting for another worktree.
- `scripts/setup-worktree.sh` clones finished dependencies into a new worktree on macOS. Run it first in a fresh one.
- Keep 20 GB free. Clean finished worktrees with `cargo clean --target-dir ./target` and the same for `./app/target`.
- Never delete `~/.s1code`, lockfiles or tracked files in `app/.nsh`. Never share one target directory between two checkouts.
