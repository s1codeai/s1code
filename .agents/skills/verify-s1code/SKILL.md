---
name: verify-s1code
description: Verify changes in s1code using the cheapest isolated route that proves the behavior. Use after code or UI edits, before handing work back, or when checking visual/live-daemon flows.
---

# Verify s1code

Pick the lowest step in the ladder below that actually proves the changed behavior. Do not run full CI (`cargo xtask ci` / `cargo xtask check-app`) locally unless reproducing a CI failure or explicitly asked.

## 1. Pick the cheapest evidence route

| Change | Command | Proves |
| :--- | :--- | :--- |
| Rust logic, protocol, fixtures, daemon, client-core | `cargo test -p <crate> <filter>` | Unit, driver replay, SQLite/MCP/reconnect, state folding |
| Headless UI behavior & i18n (`en` + `zh-CN`) | `cargo xtask test-app app/App.test.tsx` | Real `App.tsx` against an isolated Fake daemon |
| Daily UI iteration (layout, styles, copy) | `./scripts/dev.sh` | This worktree's one persistent preview at a fixed URL; TSX hot reload, daemon auto-restart on Rust edits, Fake turns and MCP |
| Browser interactions as a regression test | `npm --prefix tests/web test` | Real Chromium against a disposable `scripts/web.sh` instance |
| Multi-width / theme / locale screenshots | `cargo xtask test-app app/visual/walk.test.tsx --target macos` | 3 widths × 2 themes × 2 locales in `app/shots/walk-*.png` |
| Isolated live daemon screenshots | `./scripts/shots.sh settings` or `polish` | `LIVE_TESTS` captures in `app/shots/` with fake agent |
| Client-daemon bridge & crash recovery | `./scripts/live-e2e.sh` | Real daemon + fake agent connect, approval, restart catch-up |
| Only when the developer asks in this task: native window, focus, shortcuts, IME | `./scripts/native.sh <port>` | Real macOS host against an isolated daemon |

Run `cargo xtask lint` for fast static checks (rustfmt for the workspace and `s1-native`, comments, i18n, deps, `lint-app`, `dev-commands`).

## 2. Preview and isolation rules

- The preview is `./scripts/dev.sh` and nothing else. Run it, open the URL it prints, and reuse it: a second call returns the same URL. Do not pass ports, do not run `nsh run`, `scripts/web.sh`, or a hand-made daemon for previewing, and do not open the internal NSH port that appears in `.s1dev/dev.log`.
- After editing daemon Rust code, check `./scripts/dev.sh status` until `daemon` is `online` again; a failed rebuild shows in `error` while the previous daemon keeps serving. If the page looks stale, reload it; if state is broken, `./scripts/dev.sh reset`.
- Subagents never start a preview; they run targeted tests. The parent agent may use the worktree's preview.
- Never build the macOS app (`scripts/native.sh`, `scripts/package-macos.sh`, `nsh run --target macos`, `nsh package`) unless the developer asked for it in the current task.
- Never touch `~/.s1code`; never run bare `nsh test`; never bind port `8790`.
- Always use `cargo xtask test-app <file>...` for isolated tests.
- To drive live turns for free in the preview, pick the Fake agent and a scenario in the model picker before sending ordinary text. Reserve real-provider tests (`--ignored`) for driver changes that genuinely require a live CLI.

## 3. Language, visual inspection, and cleanup

- Check English first (longer strings expose truncation), then `zh-CN`. For layout or visual changes, inspect the rendered result or captured screenshots across affected widths and light/dark themes; iterate until clean.
- Never commit temporary screenshots (`app/shots/`).
- Leave the `dev.sh` preview running when you hand back so the developer can look at it; it stops with `./scripts/dev.sh stop` or when the worktree is deleted. Stop other processes only if you started them, using recorded PIDs or the listener on a socket you created (`lsof -t -- "$socket"`). Never use `pkill -f` or `pgrep | kill`.

## 4. What to hand back

Report:
- The preview URL from `./scripts/dev.sh` when the change is visible in the UI.
- Exact verification commands run and their outcomes.
- Observed behavior and, for visual changes, before/after screenshot paths.
- Which `AGENTS.md` §3 surfaces applied and how each was checked.
