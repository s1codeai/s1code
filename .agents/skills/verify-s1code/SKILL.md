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
| Headless UI behavior & i18n (`en` + `zh-CN`) | `cargo xtask test-app app/App.test.tsx` | Real `App.tsx` on fixed scenes (add `--target web` for Chrome) |
| Daily UI iteration (layout, styles, copy) | `./scripts/web.sh [port]` | TSX hot reload on fixed scenes in the browser; live agents and the fake agent through an isolated dev daemon once the `--dev-ws` link lands |
| Multi-width / theme / locale screenshots | `cargo xtask test-app app/visual/walk.test.tsx --target macos` | 3 widths × 2 themes × 2 locales in `app/shots/walk-*.png` |
| Isolated live daemon screenshots | `./scripts/shots.sh settings` or `polish` | `LIVE_TESTS` captures in `app/shots/` with fake agent |
| Client-daemon bridge & crash recovery | `./scripts/live-e2e.sh` | Real daemon + fake agent connect, approval, restart catch-up |
| macOS-specific only: native window, focus, shortcuts, IME | `cargo build -p s1-daemon && ./scripts/native.sh <port>` | Real macOS host against an isolated daemon; never for routine work |

Run `cargo xtask lint` for fast static checks (comments, i18n, deps, `lint-app`, `dev-commands`).

## 2. Isolation rules

- Never touch `~/.s1code`; never run bare `nsh test`; never bind port `8790`.
- Always use `cargo xtask test-app <file>...` for scene tests and `./scripts/native.sh <port>` for the rare macOS-specific check (it creates a fresh short `S1_HOME`, clears inherited `S1_SOCKET`, and rejects `8790`).
- When driving live turns for free, start the daemon with `S1_FAKE_AGENT=1` and send `/help` to the fake agent for its scenario catalog (`/tour` runs many in sequence). Reserve real-provider tests (`--ignored`) for driver changes that genuinely require a live CLI.

## 3. Language, visual inspection, and cleanup

- Check English first (longer strings expose truncation), then `zh-CN`. For layout or visual changes, inspect the rendered result or captured screenshots across affected widths and light/dark themes; iterate until clean.
- Never commit temporary screenshots (`app/shots/`).
- Stop only processes you started, using recorded PIDs or the listener on a socket you created (`lsof -t -- "$socket"`). Never use `pkill -f` or `pgrep | kill`. If the user is actively inspecting a running preview, leave it up until they finish.

## 4. What to hand back

Report:
- Exact verification commands run and their outcomes.
- Observed behavior and, for visual changes, before/after screenshot paths.
- Which `AGENTS.md` §3 surfaces applied and how each was checked.
