# s1code Development Runbook

> How to build, run, and test. Rules are in [AGENTS.md](../AGENTS.md), structure in [ARCHITECTURE.md](./ARCHITECTURE.md), the owner's one-page summary in [DEV-WORKFLOW.md](./DEV-WORKFLOW.md).

## 1. Commands

Run the narrowest command that covers the change. Commits and pushes run no full suite and do not wait for CI.

| Task | Command | What it proves |
| :--- | :--- | :--- |
| Daily preview | `./scripts/dev.sh` | One persistent Web preview per worktree at a fixed URL, TSX hot reload, daemon rebuild on Rust edits (§5.2) |
| Static checks | `cargo xtask lint` | Everything in §2; needs `oxlint` or `npx` |
| Rust logic | `cargo test -p <crate>` | Unit, offline driver fixtures, in-process daemon, client state folding |
| Headless app | `cargo xtask test-app app/App.test.tsx` | Real `App.tsx` against an isolated Fake daemon, in `en` and `zh-CN` |
| Browser regression | `npm --prefix tests/web test -- <spec>` | The affected Chromium spec over the dev WebSocket. CI runs all shards |
| Client-daemon E2E | `./scripts/live-e2e.sh` | Connect, approval, daemon crash and restart recovery |
| Screenshots | `./scripts/dev.sh`, then capture its URL (§5.5) | Pixels from the running preview; builds nothing more |
| Real provider smoke | `cargo test -p s1-claude --test live -- --ignored` | One message to the logged-in CLI (also `-p s1-codex`); uses quota, never in CI |
| Rust CI | `cargo xtask ci` | `lint`, then production clippy, `clippy --locked -D warnings` for all targets, and `test --locked` for the workspace |
| App CI | `cargo xtask check-app [static | tests [K/N]]` | `static`: `nsh check`, `nsh build` with the warning gate, `s1-native` clippy (all targets, then production). `tests K/N`: shard K of N of the headless tests, split by file size. No argument runs both |
| Native window | `./scripts/native.sh <port>` | Window, focus, shortcuts, IME. Only when the developer asks |
| Native screenshots | `./scripts/shots.sh <suite> macos` | `app/visual` captures on the macOS host, representative widths, themes and locales in `walk`. Only when the developer asks |
| Local release | `./scripts/package-macos.sh [--arch arm64|x86_64|universal] [--dmg] [--notarize]` | `target/macos/s1code.app`, plus `s1code-macos-<arm64|x64|universal>.dmg` with `--dmg` (Developer ID signed and notarized with `--notarize`). Only when the developer asks |
| Size and speed | `swift scripts/bench-macos.swift <App.app>...` | On-disk size, launch to first window, idle memory after 10 s. Quit other instances of the app first |

Run `cargo xtask ci` or `cargo xtask check-app` locally only to reproduce a CI failure or when the developer asks.

## 2. What `cargo xtask lint` Enforces

Every diagnostic names its rule and the fix, so this table only says where each rule lives. Each check is also a subcommand of its own.

| Check | Fails on | Source |
| :--- | :--- | :--- |
| `cargo fmt --check` | Unformatted Rust in the workspace or `app/ext/s1-native` | `rustfmt.toml` |
| `check-comments` | Any comment in code, config, or a docs code block | `xtask/src/comments/` |
| `check-i18n` | User-facing literals, non-literal keys, a key missing in `en` or `zh-CN`, unused keys, `{name}` written without `%`, a `t()` or `tn()` call that does not pass every placeholder | `xtask/src/i18n/` |
| `check-deps` | A crate edge outside `ALLOWED` or a mismatch in release versions, native lints, or the `nsh-core` and `nsh-dev` pins | `xtask/src/check_deps.rs` |
| `check-homes` | Code outside its registered owner, missing scan paths, invalid patterns, discarded storage failures and brittle test waits | `xtask/src/homes.rs` |
| `lint-app` | oxlint findings, app tests outside the isolated runner, color-role violations, text or icons aligned by hand, control sizes, corners or heights written outside `app/src/ui/`, constant inline image fit or pointer handling with an NSH class, a missing `testID` (including Playwright’s `id(...)` helper), retired locale text in a test, an item page without its turns | `app/.oxlintrc.json`, `xtask/src/{live_tests,colors,controls,align,test_ids,stale_copy,item_pages}.rs` |
| `dev-commands` | Unsafe commands in `scripts/` and workflows, or an inconsistent workflow `NSH_VERSION` | `xtask/src/dev_commands.rs` |
| `check-docs` | Docs in the wrong language for their reader; a repository path that does not exist | `xtask/src/{doc_lang,doc_paths}.rs` |
| `roadmap check` | Stale generated roadmap, edits to a sealed revision | `xtask/src/roadmap/` |
| `check-icons` | Icon format, margins, registry sync, unused icons, stale generated files | `xtask/src/icons/`, [ICONS.md](./ICONS.md) |
| `nsh check app` | TypeScript errors, run only when `app/` or a crate `s1-native` uses changed since `origin/main`; skipped under `CI`, where `check-app` runs it. The first run in a worktree builds `s1-native` (about 3 minutes) | `xtask/src/check_app.rs` |

Production clippy is a second pass over library and binary targets only, so tests stay free to use `unwrap()` and long scenarios. Its lints live in `scripts/clippy-production.sh`, which `xtask` and CI both call: no function over 100 lines, no `unwrap()`, and no `_` arm that stands for a single enum variant. Select the targets the package has. Run `scripts/clippy-production.sh -p xtask --bins` for the runner, `scripts/clippy-production.sh -p s1-client-core --lib` for a library or both flags for a package with both targets. For the bridge use `scripts/clippy-production.sh --manifest-path app/ext/s1-native/Cargo.toml --target-dir app/target --lib`.

The copy check uses the merge base with `origin/main` locally. On a pull request, `Lint` uses the checked-out merge commit’s first parent as `S1_LINT_BASE`, matching `Changes`. If the base branch advances while the job queues, the event’s original SHA can be absent from the shallow checkout. A missing explicit base fails the check. In a checkout without an upstream, use `S1_LINT_BASE=<commit-sha> cargo xtask lint-app` to check a specific change.

Generated files are never edited by hand:

- `cargo xtask icons` regenerates `app/src/ui/icons.ts` and the specimen page from `app/assets/icons/icons.toml`. `cargo xtask icons sheet [name]...` rasterizes a contact sheet into `target/icons/` for looking at icons without a browser.
- `cargo xtask roadmap` regenerates the milestone section of `docs/ROADMAP.md` and `docs/roadmap/index.html`. Mark progress with `cargo xtask roadmap status <item> <todo|doing|done|blocked|dropped> [--pr <url>] [--commit <sha>] [--note <text>]`. Change the plan with `cargo xtask roadmap fork "<title>"`, add one `[[changes]]` entry per difference from the parent, and let the owner run `cargo xtask roadmap adopt`.

Standing exceptions:

- `check-app` accepts two `nsh build` warnings, listed in `EXPECTED_WARNINGS`: exported `s1-native` items without doc comments (the zero-comment rule wins) and missing WebKitGTK on Linux build hosts.
- `exactOptionalPropertyTypes` stays off until NSH's generated `nsh/base` declarations add `| undefined` to optional props.

## 3. CI

`.github/workflows/ci.yml` runs on pull requests, pushes to `main`, and `workflow_dispatch`. The `main` ruleset requires only the `Check` job, which fails when `Changes` or `Lint` does not succeed or any other job fails or is cancelled, so adding, splitting, or resharding jobs needs no ruleset change. The split follows T3 Code: many short jobs on free 4-vCPU runners instead of one long one, and every job compiles only what it runs.

| Job | Runs | Covers |
| :--- | :--- | :--- |
| `Changes` | always | Path filters per area for pull requests; pushes and manual runs enable everything; fails open |
| `Lint` | always | `cargo xtask lint`, and that the static daemon links no OpenSSL |
| `Rust clippy` | Rust changed | All-target clippy, then production clippy |
| `Rust test 1/2`, `2/2` | Rust changed | `--lib --bins` / every `tests/*.rs` plus doc tests, which link the same non-test libraries |
| `Dev scripts` | `scripts/`, `tests/connect/`, or crates changed | The `dev-ws` session test, the Node script and Connect tests, the fake GitHub test |
| `App static` | the app or crates it runs changed | `xtask check-app static` |
| `App test 1/3`–`3/3` | same as `App static` | `xtask check-app tests K/3`, files spread by size; keep each live file to a few hundred lines so no shard waits on one file |
| `Browser test 1/3`–`3/3` | the app, `tests/web`, or its scripts changed | `playwright test --shard K/3` |
| `Windows clippy`, `Windows test 1/3`–`3/3` | Rust crates, `s1-native`, `xtask`, `app/nsh.json` or Windows packaging scripts changed | Windows clippy, installer and protocol metadata checks, workspace tests split `--lib --bins` / `--test 'f*'` / `--test '[!f]*'`, since `fake_live` alone runs for 90 s |
| `Warm cache Linux`, `Warm cache Windows` | pushes and manual runs | Build every unit the other jobs build and save the shared caches |

- Cargo output is cached with `.github/actions/cargo-cache`, workspace crates included, keyed by the commit that built it. Cargo judges path crates by mtime and checkout stamps every file with the current time, so after a restore the action sets every tracked file to an old time and touches only the files that differ from the cached commit. A second family restored in the same job adds its own diff, and if any diff fails every file keeps the current time and Cargo rebuilds all workspace crates.
- Only pushes and manual runs save, never pull requests. Families: `rust` (root `target`: workspace tests, `xtask`, the daemon feature builds; saved by `Warm cache Linux`), `clippy`, `app-static`, `app-test`, `browser` (`app/target` and NSH's generated crates), and `windows`. Each save keeps the family's two newest entries and deletes the rest, which keeps the repository under the 10 GB cache limit; the previous entry survives because jobs of the same run may still be downloading it.
- The app jobs run `target/debug/xtask` instead of `cargo xtask`: `cargo run` changes the environment its child inherits (on Linux it prepends Cargo's library directories to `LD_LIBRARY_PATH`), and every Cargo build that `xtask` then starts misses the cache (the first daemon build in a shard took 50 s).
- CI builds without debug info (`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`): smaller caches and faster links.
- Every job that builds the same units must invoke Cargo with the same package selection and features as the warm job, or the cache misses: `-p` versus `--workspace` changes feature unification.
- The `Browser test` shards start the daemon build alongside `npm ci` and the Playwright browser install. `scripts/web-daemon.mjs` then waits on Cargo's lock. Playwright drives the Web client and isolated picker fixtures with its cached shell. CI checks the runner's sandboxed Chrome and sets `S1_BROWSER_EXECUTABLE` for daemon-side agent browser discovery.
- No macOS runners: hosted macOS arm64 runners repeatedly failed to pick up jobs. NSH's headless test runner depends on no platform crate, so `check-app` gives the same result on Linux.
- `.github/workflows/agent-context-budget.yml` compares the byte counts of the injected orchestration prompts and tool catalog with the merge base and requires the `agent-context-increase` label on growth.

## 4. Running the Daemon by Hand

```sh
cargo build -p s1-daemon --features dev-ws,fake-agent
export S1_HOME="$(mktemp -d /tmp/s1dev.XXXXXX)"
S1_FAKE_AGENT=1 ./target/debug/s1-daemon serve
./target/debug/s1-daemon agents
./target/debug/s1-daemon chat --agent fake --approve session "Fix the failing parser test"
```

- Data directories separate builds: release `~/.s1code/`, release with `fake-agent` (Demo) `~/.s1code-demo/`, every debug build `~/.s1code-dev/`. Tests point `S1_HOME` at a short temporary directory first; macOS socket paths cap near 104 bytes.
- The daemon CLI ignores `S1_SOCKET`; pass `--socket` to both `serve` and `chat` for a custom path.
- `s1-daemon [--home DIR] [--socket PATH] stop` stops the daemon serving that data home, cancels its local tasks, and returns once it has released the home. The Windows uninstaller runs it. A daemon running as a user service refuses; use `service uninstall`.
- `s1-daemon [--home DIR] [--socket PATH] service install|status|uninstall` manages one service per user. Install from the binary you intend to keep. The unit records its absolute path and data home. Status prints the unit path and the installed, loaded, and running states. Use the same data home to update or uninstall it.
- The macOS LaunchAgent starts at GUI login. The Linux systemd user service starts with the user manager. Install checks the user manager and enables lingering where logind permits it. Set `S1_REMOTE_BIND` when installing to persist an explicit listener address. Reinstalling without the variable retains the owned unit’s bind. `service status` reports the bind, listener reachability, Linux lingering, allocated bytes under the runtime directory, and retained release versions.
- `S1_LOG=s1_daemon=debug,s1_claude=debug` sets log levels. `S1_LOG=permission=info` shows auto-allowed approvals.
- With `fake-agent`, `S1_FAKE_AGENT=1` registers only the Fake agent and `mixed` adds the real ones. Pick a scenario in the model picker or with `chat --model <id>`; messages are ordinary input. `S1_FAKE_START_FAILURE=1` exercises a provider start failure.
- `chat` creates a thread, sends one message, prints items as `action code + target`, and exits when the turn ends. `--approve once|session|deny` answers approvals.

## 5. Frontend

`app/` is an NSH mixed project. The app connects to the local daemon on macOS and to the development WebSocket in a Web preview. Both clients can also pair with remote environments. The Web bridge uses NSH HTTP, browser WebSockets, and origin-scoped storage.

### 5.1 Toolchain

| Tool | Purpose | Install |
| :--- | :--- | :--- |
| NSH, version `NSH_VERSION` in `xtask/src/check_app.rs` | All `nsh` commands | `curl -fsSL https://nsh.dev/install.sh \| NSH_VERSION=v<version> sh`. Scripts take `nsh` from `${NSH_INSTALL_DIR:-~/.nsh}/bin`, so a second release unpacked elsewhere can be tried without replacing the installed one |
| `wasm32-unknown-unknown` | Web target | `rustup target add wasm32-unknown-unknown` |
| `llvm-tools` | `llvm-ar` for Web builds | `rustup component add llvm-tools` |
| Node.js | Same-origin Web daemon proxy | — |
| Google Chrome | `--target web` | — |

The repository tracks three lockfiles. The root `Cargo.lock` serves the workspace, `app/ext/s1-native/Cargo.lock` serves the bridge, and `app/.nsh/rust/Cargo.lock` serves the generated host workspace. The bridge pins `nsh-core` and `serde_json` with `=`. Compare their resolved versions and `serde` across the three lockfiles after an upgrade.

NSH resolves the Web development runtime in a separate generated workspace under `app/.nsh/rust-describe`. A fresh checkout can pick up a newer `nsh-dev` with protocol variants the installed `nsh-testing` cannot handle. Keep the bridge's regular `wasm32` dependency on `nsh-dev` pinned to the exact NSH version. A dev-dependency or an inactive optional dependency leaves the generated workspace free to resolve a different version.

The Web client is a development surface only: release archives and the macOS app do not ship it. A QR invitation opens the daemon’s `/pair` page, which offers the installed app. To make a development daemon also serve the Web client, run `./scripts/package-web.sh target/site` and set `S1_WEB_ROOT` to `target/site/s1code` as an absolute path.

The Web preview, browser tests and Web package use `scripts/lib/web-cargo.sh` for NSH's Cargo calls. Only the WebAssembly build uses `scripts/lib/nsh-web.patch`. Cargo resolves the locked sources, and the Web build applies the patch to copies under `app/target`. The installed SDK, Cargo registry and native build keep their original sources. When upgrading NSH, recheck the browser's accessibility fields, masked input measurement, the editor and diff row windows, explicit scroll targets when a pinned document grows in the same frame, and storage recovery. Measure a masked input with bullets and remeasure whenever masking changes. The Web runtime retains its last measurement in a hidden DOM span. A failed initial storage read must reject and remain retryable. A write must never replace unread values with an empty map. Remove the corresponding patch once the upstream runtime covers it. Keep the extra Cargo config after the build subcommand alongside NSH's own target config.

On macOS, `app/ext/s1-native/src/popup/Focus.swift` sets `initialFirstResponder` on NSH's `NshPopupPanel`. NSH 0.10.1 leaves it unset, so AppKit focuses the first control of every overlay as its panel opens. The fix is upstream as [longbridge/nsh#7259](https://github.com/longbridge/nsh/pull/7259): remove the file when upgrading to a release that includes it. Until then a one-line input focused with `focus()` in the update that opens its overlay gets no keys, so use `autoFocus` there.

The client's wasm dependency graph must not contain `wasm-bindgen` (ARCHITECTURE §13.5). Verify with `cargo tree -p s1-client-core --target wasm32-unknown-unknown`.

### 5.2 The Daily Preview

`./scripts/dev.sh` is the only daily entry point and it is idempotent.

| Command | Effect |
| :--- | :--- |
| `./scripts/dev.sh` | Start or reuse this worktree's preview and print its URL |
| `./scripts/dev.sh status` | JSON health: URL, data path, daemon and web state, last rebuild error |
| `./scripts/dev.sh logs [-f]` | Tail `.s1dev/dev.log` |
| `./scripts/dev.sh stop` / `restart` | Stop the recorded runner PID / stop then start |
| `./scripts/dev.sh reset` | Stop, wipe `.s1dev/home` and the sandbox, start fresh |
| `./scripts/dev.sh url` | Print the URL without starting anything |
| `./scripts/dev.sh ls` / `prune` | List all registered previews / clean up those of deleted worktrees |

- The port is a hash of the worktree path in `18000-18999`, recorded under `~/Library/Caches/s1code-dev/ports/`. If another program holds it, the script fails and names the port.
- State lives in `<worktree>/.s1dev/` and survives restarts. The daemon runs with `S1_FAKE_AGENT=mixed` and one seeded `sidebar-development` replay.
- TSX edits patch the open page. Edits under `crates/`, `Cargo.toml`, or `Cargo.lock` rebuild `s1-daemon`; on failure the previous daemon keeps serving and the error shows in `status`. Saving `locales/app.yml` does not reload: save any TSX file.
- `dev.log` mentions an internal `open in a browser` port. Ignore it; that page cannot reach the daemon.
- `scripts/web.sh <port> [--fixture schema-v7]` is the disposable variant that `tests/web` uses. Send `SIGUSR1` to its printed PID to cut daemon connections; send it again to resume.
- `t3.json` registers `Dev`, `Stop Dev`, and a `Setup Worktree` action (`scripts/setup-worktree.sh`: toolchain check, `cargo fetch --locked`, port claim, dependency output cloned from the shared cache on macOS; it builds nothing).

The native workbench loads URLs in a local NSH WebView. On macOS, `s1-native` uses `xcrun swiftc` from the Xcode command line tools to build the WebKit snapshot and appearance bridge and the popup focus fix. The Web client omits the panel. Agent previews run on the thread host. Automatic discovery checks `S1_BROWSER_EXECUTABLE` and installed browsers. The optional managed download uses pinned SHA-256 checksums in `crates/s1-daemon/src/browser/runtime.rs`. Change the version and all archive checksums together. On macOS a full browser app may briefly appear in the Dock. Use an installed `chrome-headless-shell` for isolated tests. The Fake `browser` scenario accepts `probe=http://127.0.0.1:<port>` for an existing local site. Add `open` to request local display through MCP.

Run `cargo test -p s1-daemon --test browser` for loopback forwarding, `cargo test -p s1-daemon --test mcp browser:: -- --include-ignored` for live agent automation, and `cargo test -p s1-daemon --lib browser::cdp::tests -- --ignored` for private and attached Chromium sessions. The live tests need a browser executable. `npm --prefix tests/web test -- browser.spec.ts` exercises the injected picker and network hooks in a fixture, settings and the Web client's entry points.

On macOS, the isolated WebKit fixture verifies element picking, appearance, and a cropped snapshot in a nonpersistent page. It needs a graphical session and leaves the NSH host out of the build.

```sh
fixture=$(mktemp -d)
xcrun swiftc app/ext/s1-native/src/browser/Capture.swift app/ext/s1-native/tests/WebKitPreview.swift -o "$fixture/preview"
node --input-type=module -e 'import {preload} from "./app/src/features/workbench/browser/inject.ts"; process.stdout.write(preload(null))' | "$fixture/preview"
```

### 5.3 Native Builds

Only when the developer asks. `./scripts/native.sh <port>` rejects `8790`, creates a fresh `S1_HOME` and a private socket, and seeds the same replay as Web. `./scripts/package-macos.sh` builds the production app without the Fake driver and fails if the bundled daemon contains it or if the app or daemon contains a development S1 Connect endpoint (`scripts/check-release-endpoints.py`; `release.yml` runs the same check on every platform); `--dmg` also writes the installer from `app/assets/installer/`; `--with-fake` builds `s1code Demo.app` with its own bundle identifier and data directory.

| Variable | Read by | Purpose |
| :--- | :--- | :--- |
| `S1_HOME` | App and daemon CLI | Overrides the build's default data directory |
| `S1_SOCKET` | App only | Overrides the socket the client connects to |
| `S1_DAEMON_BIN` | App | Explicit path to `s1-daemon` |
| `S1CODE_RELAY_URL`, `S1CODE_CLERK_URL`, `S1CODE_CLERK_CLIENT_ID` | Daemon CLI and tests | Override the S1 Connect endpoints; release builds embed `relay.s1code.dev` and the Clerk production instance, debug builds and the Web client embed `dev-owner` |

### 5.4 App Tests

- Use `cargo xtask test-app <file>...`, never bare `nsh test`: it gives every UI suite a fresh home, socket, and Fake daemon.
- `tests/web` needs `npm ci --prefix tests/web` and `cd tests/web && npx playwright install chromium` once.
- `app/App.test.tsx`, `app/Settings.test.tsx`, and `app/Workbench.test.tsx` run in English and Chinese and assert that no `en.` or `zh-CN.` missing-key prefix appears.
- Screenshots land in `app/shots/`, which Git ignores.
- `app/visual` suites capture only on a native host: a headless run draws nothing, so `scripts/shots.sh <suite>` refuses to run without `macos`. They are a native check, not part of the daily loop.

### 5.5 Build Cost and Screenshots

Every worktree compiles its own copy of whatever it runs, so the daily loop stays on the two builds the preview already needs.

| Tier | Commands | Builds in this worktree |
| :--- | :--- | :--- |
| Preview | `./scripts/dev.sh`, `tests/web` | `s1-daemon` and the wasm client, once |
| Headless | `cargo xtask test-app <file>`, `./scripts/live-e2e.sh` | Adds the NSH headless runner; reuses the same daemon |
| Native | `./scripts/shots.sh <suite> macos`, `cargo xtask test-app <file> --target macos`, `./scripts/native.sh` | Adds a full macOS host. Only when the developer asks |

Capture layout, style, and copy changes from the preview:

1. Run `./scripts/dev.sh` and open its URL with the browser tool the session has (`ego-browser` on the owner's machine).
2. Fix the viewport in every capture script, 1200 × 800 like `tests/web`, so a pair compares. A browser tool drops the override when its script ends.
3. Capture the before image first. A TSX edit patches the same page, so the after image needs no rebuild.
4. Repeat for dark theme and `zh-CN` when the change touches them, and save under `app/shots/`.

The preview reaches every scene the Fake scenarios in the model picker can drive. A scene that depends on a fixture only `scripts/shots.sh` sets up (fake GitHub state, seeded repositories) has no Web capture yet; say so instead of building the native tier for it.

The Web target cannot show the window frame, native menus and dialogs, IME, or native text metrics (ARCHITECTURE §13.5). Those are the only reasons for the native tier.

## 6. Test Layers

Pick the lowest layer that reproduces the issue.

| Layer | Location |
| :--- | :--- |
| Unit | `#[cfg(test)]` in each crate |
| Driver | `crates/s1-*/tests/`: offline fake CLIs and recorded traces ([evals/tool-trace/README.md](../evals/tool-trace/README.md)) |
| Daemon integration | `crates/s1-daemon/tests/`: real server, engine, runtime, and MCP over a scripted Fake driver |
| Client core | `crates/s1-client-core`: event folding and socket subscriptions, no NSH |
| Headless app | `app/*.test.tsx` |
| Client E2E | `scripts/live-e2e.sh` |
| Browser | `tests/web/` |

| Behavior | Fastest proof |
| :--- | :--- |
| Done section, navigation, i18n | `cargo xtask test-app app/App.test.tsx` |
| Approvals, reconnect, crash recovery | `cargo test -p s1-daemon --test session` and `./scripts/live-e2e.sh` |
| Orchestration and `/mcp` tools | `cargo test -p s1-daemon --test mcp` |
| Settings persistence and hot reload | `cargo test -p s1-daemon --test settings` |
| Machine grants and revocation | `cargo test -p s1-daemon --features dev-ws,fake-agent --test session peers::` |
| Remote work, lost handoff receipts and restart | `cargo test -p s1-daemon --features dev-ws,fake-agent --test mcp links::` |
| Settings, search, and first run | `npm --prefix tests/web test -- settings-navigation.spec.ts device-settings.spec.ts machine-preferences.spec.ts welcome.spec.ts` |
| Pairing, delegation, approvals, and link expiry | `npm --prefix tests/web test -- machine-access.spec.ts connect.spec.ts` |
| Machine map, linking and handoff | `npm --prefix tests/web test -- remote-settings.spec.ts peer-request.spec.ts handoff.spec.ts` |
| Layout, styles, and themes | `./scripts/dev.sh` and a capture of the preview (§5.5) |
| Window, focus, shortcuts, IME, native controls | `./scripts/shots.sh <suite> macos` or `./scripts/native.sh <port>`, only when the developer asks |

### Device and machine access

After building the daemon with `dev-ws,fake-agent`, run `node --test tests/connect/agent-access.test.mjs` to launch a scripted ACP agent through the normal chat command. Two isolated daemons verify discovery, read-only project access, and revocation using the injected MCP server. The test uses no model account.

`machine-access.spec.ts` creates disposable daemons on ephemeral ports. On loopback it advertises test addresses for peer discovery and maps those addresses back to the fixtures for linking. Pairing, authorization, revocation, and the device lists use the running daemons. To exercise direct discovery on a private test network, set `S1_WEB_TEST_PEER_IP` to the test host’s own Tailscale IPv4 address for that run. This binds the disposable listeners to that address. The Connect suite uses a local relay and connector fixtures. The fake relay answers like the real one while a machine is not reachable yet: `status` reports `offline` and `connect` fails with `environment_endpoint_unavailable`. Keep it that way, because the client retries those and stops on `auth_invalid`.

To catch a control that flips back or a row that appears twice, record what the page showed with `changesTo` in `tests/web/changes.ts` and assert the whole sequence. An `expect` on the final text passes over a state that lasted one frame.

### SSH lifecycle

Run `cargo test -p s1-client-core --features net --lib net::remote::ssh::tests` on macOS or Linux. With `pwsh` on the path, `cargo test -p s1-client-core --features net --lib powershell_waits_for_an_external -- --ignored` also runs the encoded PowerShell commands against an isolated service fixture.

For a live test, use a disposable host with a verified host key and a key-based SSH alias. Set `S1_SSH_TARGET` to the alias. Give each run a fresh directory name, including after a failed attempt.

```sh
S1_SSH_TEST_HOME="s1t-$(uuidgen)" cargo test -p s1-client-core --features net --lib a_real_machine_is_set_up -- --ignored --nocapture
```

The test can download a daemon, pair, upload, reconnect, leave so that the daemon stops, and set it up again. Set `S1CODE_RELEASES_URL` to serve a build that is not published yet. A container with an SSH server works as the host, including Alpine, where `ps` and `flock` come from BusyBox. The test launcher puts its remote data in the named directory under `/tmp` on Unix or the SSH user's profile on Windows. Setup registers a user service there, or a detached launcher when the host has no service manager, and it must keep running after the client quits. Forgetting the last device stops it, so check that final shutdown even after the last forward is gone. A failed test can leave the service running. Verify the launcher, process and directory before removing any test data. Discard the disposable host when finished.

`a_real_machine_moves_to_ssh` takes the same variables. It pairs the machine a second time through a separate forward, puts SSH first in the order, and checks that the live connection moves over without going offline. It leaves the daemon running on the host.

### Diagnosing a failed shard

1. Match the failing job and attempt to the PR commit, then start from the first failed assertion or compiler diagnostic because the `Check` job only summarizes its dependencies.
2. Check the failure snapshot for the active chat, checkout, selected provider, and focus. A standalone pass can miss a fixture left by an earlier test, so reproduce the affected spec alongside its predecessor when order matters.
3. Use `openSeededThread` from `tests/web/checkout.ts` when a spec needs the seeded chat, and use `selectSeededThread` after navigation. Match a full title by its accessible name, and inspect the selected row ID when looking up a checkout. Because virtualized turns can mount out of order, use `topmostWorked` from `tests/web/scenarios.ts` only when the test needs the first visible turn.
4. Wait for the effect that matters. A connected socket can precede the first snapshot, and cached text can appear before a control accepts input. Assert the restore or undo path as well. Note a passing rerun as unconfirmed until the original failure has a reproducer.

### Daemon fixtures

- Time: use a current-thread Tokio test with `start_paused = true` and `tokio::time::advance` for monotonic deadlines, and `Clock::fixed` for UTC deadlines.
- Migrations: open copies of the synthetic databases in `crates/s1-daemon/tests/fixtures/`. Add a fixture from the previous schema when the schema changes. For machine links, test reopening between migration steps with existing local work and device grants.
- GitHub: copy `scripts/fixtures/fake-github/state.json` into a temporary directory and pass the copy to `scripts/fake-github.py <state-file>`. The fixture prints its loopback URL. Give that URL to the Fake Agent through the daemon's `S1_FAKE_GITHUB_URL` environment variable, open a project from `scripts/sandbox-repo.sh`, and use `git-switch` to select its alternate branch. Send `/pr`, `/ci fail`, `/ci pass`, `/review`, `/issue`, or `/merge` to Fake, or select `pr-open`, `pr-failed`, or `pr-merged` and send ordinary text. These scenarios drive the fixture directly. The M7 GitHub handlers will use its GraphQL and REST routes when mounted.
- Fake `gh`: put `scripts/fixtures/fake-github/bin` first on the isolated test process's `PATH`. It supports the passive version, login status, and token queries. Set `S1_FAKE_GH_LOGGED_OUT=1` for the signed-out case.

## 7. Known Issues

- Hooks such as `rtk` rewrite agent commands into `rtk grep …`. The daemon strips the wrapper before classifying, so read-only commands stay auto-allowed.
- Driver exceptions still in effect: Claude's `ExitPlanMode` is denied, and Codex marks an interrupted turn as cancelled after 10 seconds instead of offering a force-stop. Remaining gaps with T3 are in [ORCHESTRATION.md §13.1](./ORCHESTRATION.md).
- Oversized command output keeps only the head and tail; spilling to disk is not implemented.
- System notifications are unavailable in unsigned dev hosts. Verify them in a packaged app.
- The macOS folder picker cannot be driven by tests. Web asks for a typed path instead (`tests/web/workspace-open.spec.ts`).

## 8. Disk Space

Each worktree has its own `target/` and `app/target/`. Check `df -h .` before a cold build; below 20 GiB free, reclaim space first.

- The dev profile keeps line tables for workspace crates and no debug info for dependencies, which is what keeps `target/` small. Backtraces still show workspace file and line.
- Every local script builds the same daemon variant, `dev-ws,fake-agent`. Build that one by hand too: another feature set compiles the daemon a second time.

- Clean finished worktrees first: from the worktree root, `cargo clean --target-dir ./target` (add `--dry-run` to preview), then the same for `./app/target`.
- Never delete `~/.s1code`, lockfiles, or tracked files under `app/.nsh`.
- Stop only processes you started and recorded the PID for.

### 8.1 Build Limits and the Shared Cache

`scripts/lib/toolchain.sh` writes the ignored `.cargo/local.toml`, which `.cargo/config.toml` includes when it exists. CI and Windows never write it, so they build without limits.

- **Machine-wide slots**: every `rustc` runs through `scripts/lib/rustc-slot`, which holds one of four locks in the `slots` directory beside the port registry, plus a lock of its own for `s1_daemon`. The compiler process owns the locks, so a killed build frees them. A build that seems stuck may be waiting for another worktree.
- **Dependency cache**: `scripts/setup-worktree.sh` collects finished units of published packages from worktrees with the same locked dependencies and clones them into a new worktree with APFS copy-on-write. Workspace crates never enter the cache: Cargo gives them the same hash in every worktree and would accept another branch's output as fresh. The Web build's patched `nsh-*` crates stay out too, because their path differs per worktree.
- A checkout that predates its first `setup-worktree.sh`, `dev.sh` or browser test has no limits. Run `node scripts/lib/build-cache.mjs configure` once.
