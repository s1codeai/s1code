# s1code

s1code runs coding agents side by side. A headless Rust daemon (`s1-daemon`) owns the business state and drives the agent CLIs installed on the machine. A Native Shell (NSH) client in TSX (`app/`) shows it.

These rules are strong defaults. If one stands in the way of the task, say so and wait for the developer's answer.

## Never

1. **Touch `~/.s1code`.** It is the user's real data and the installed app's daemon is using it. Preview with `./scripts/dev.sh`. A daemon started by hand gets a short temporary `S1_HOME` and no fixed `S1_SOCKET`.
2. **Stop processes by name or path** (`pkill -f`, `pgrep | kill`). Stop only a PID you started, or the listener on a socket you created (`lsof -t -- "$socket"`).
3. **Pick a port, use 8790 or run `nsh run`.** The user's own app may be there. `./scripts/dev.sh` chooses the port.
4. **Run `nsh test` without a file.** Use `cargo xtask test-app <file>...`, which connects to a temporary Fake daemon.
5. **Build a native host** unless the developer asks for it in this task: `./scripts/native.sh`, `./scripts/package-macos.sh`, `./scripts/shots.sh <suite> macos`, anything with `--target macos`. Each compiles a full macOS app.
6. **Publish private data.** The repository, its commits and its pull requests are public. No personal names, addresses, host names, home paths, keys or account details, and none in tests, fixtures or screenshots.

## Cover every surface

The most common defect is a change that fixes only the path its test covers. Before you hand back, go through this list and report what applied and how you checked it.

- **Agents**: Claude Code, Codex, `agy` (Gemini), Grok Build (`grok`), DeepSeek Harness (`dsh`), pi, OpenCode, any other ACP agent. Each needs a conclusion, even "not supported". After fixing one driver, search the others for the same code.
- **Languages**: `en` and `zh-CN` together.
- **Layers**: `s1-protocol` → `s1-daemon` → `s1-client-core` → `app/ext/s1-native` → `app/`.
- **Entry points**: sidebar, `⌘K`, Settings, context menus.
- **Clients**: the macOS window and the Web build. A feature that uses native dialogs, device features or background work needs a tested Web path.
- **The way back**: whatever can be entered can be left, visibly. State that comes from a subscription is rebuilt after a reconnect or a gap.
- **Docs** that the change makes wrong.

## Writing code

Lint covers the mechanical rules and explains each one. These need judgement:

- **Simple first.** Find the real constraint and solve it with the smallest thing that works. No mechanism for the sake of the architecture.
- **One implementation per thing.** Search first and extend what almost fits. Never copy and change two lines. Register a new shared piece in `xtask/src/homes.rs`.
- **Use the framework.** In TSX, loading, listeners, timers and storage go through `app/src/lib/`, not through an `effect` with a counter or a flag. In Rust, prefer std and the crates already here.
- **Be exhaustive.** `Record<Union, …>` in TypeScript and no `_ =>` in Rust, so a new variant stops the build wherever it matters.
- **Unknown is an error.** Never turn an unknown stored or received value into a default. A failed write is returned, or logged with its thread ID.
- **State lives in Rust.** TSX keeps interface state only and never corrects a thread or a turn. Rust sends typed codes and parameters, never sentences.
- **Local first.** The core shows the result of an action at once and the daemon's reply only confirms it or takes it back. Never `await` the reply before you navigate, close something or move a row. See [Local first](docs/ARCHITECTURE.md#local-first).
- **Check again before destroying.** Validate once more right before you delete, revert or remove a worktree, while you hold the reservation.
- **Shell commands** are classified with `s1_protocol::shell::effective_words`, which sees through `rtk`.
- **Fast at full size.** Mount only what is near the visible part. Read again only when something the answer depends on changed, and never while hidden. A change to a list, a panel or subscribed data needs a test that counts its work with far more content than you expect: mounted rows (`tests/web/large-lists.spec.ts`), requests, Git processes (`counting_starts`). Report the numbers.
- **Agents** run through their official interface with the user's own configuration and hooks. Never disable those to fix a bug. The shared ACP layer has no vendor branches. See [Agents](docs/ARCHITECTURE.md#agents).
- **A mistake that comes back becomes a lint rule** if code can recognize it. Otherwise it becomes a regression test at the lowest layer. Never silence a Rust lint without asking, and then only with `#[expect(lint, reason = "…")]`.

## Verifying

CI runs the full checks. Do not run them before a commit or a push, and do not wait for them. The commands are in [DEVELOPMENT.md](docs/DEVELOPMENT.md#commands).

- Run `cargo xtask lint` and the narrowest test that proves the change. Before a push, add what [this table](docs/DEVELOPMENT.md#before-a-push) lists for it.
- `./scripts/dev.sh` is the only preview. It starts or reuses the one of this worktree. Subagents do not open it.
- For a bug in logic, state or protocol, write the failing test first. For a visual change, take screenshots before and after.
- Never wait with a real `sleep`, a poll or a retry. After each action, wait for the state it leads to.
- A test must not depend on the machine: no global Git identity, no upstream branch, no platform key. Select the chat it needs and remove what it created.
- Assert the entries you care about, never the total of a registry.

## Where to start

| Change | Code | Read first |
| :--- | :--- | :--- |
| Protocol, layers | `crates/s1-protocol/src/ops.rs` | [Crates](docs/ARCHITECTURE.md#crates), [Sync](docs/ARCHITECTURE.md#sync) |
| Connections | `crates/s1-client-core/src/net/session.rs`, `crates/s1-daemon/tests/session.rs` | [Connections](docs/ARCHITECTURE.md#connections) |
| Agent drivers, permissions | `crates/s1-daemon/src/agent/launcher.rs` | [Agents](docs/ARCHITECTURE.md#agents), [Permissions](docs/ARCHITECTURE.md#permissions) |
| Orchestration, `/mcp` | `crates/s1-daemon/src/mcp/`, `crates/s1-daemon/tests/mcp.rs` | [ORCHESTRATION.md](docs/ORCHESTRATION.md) |
| Interface | `app/src/features/`, `app/App.test.tsx` | [FRONTEND.md](docs/FRONTEND.md) |
| Icons | `app/assets/icons/icons.toml` | `.agents/skills/design-icon` |
| Settings | `crates/s1-protocol/src/settings.rs`, `app/src/features/settings/` | [SETTINGS.md](docs/SETTINGS.md) |
| Lint, builds, CI | `xtask/src/ci.rs`, `scripts/` | [DEVELOPMENT.md](docs/DEVELOPMENT.md) |
| Releases | `.github/workflows/release.yml` | [RELEASE.md](docs/RELEASE.md) |

Skills for whole tasks are in `.agents/skills/`: `verify-s1code`, `fix-bug`, `ship-pr`, `design-icon`.

## Docs

- Everything is in English: docs, code, logs, test names, commits, pull requests. Chinese appears only in locale files, in test data and in code spans that quote the interface.
- Write down decisions that cross a boundary, with the reason. Leave out what code or lint already says, and history, plans, dates and pull request numbers.
- Rewrite a line that became wrong. Delete a document that became useless. `check-docs` limits the size of each one, so cut before you add.
