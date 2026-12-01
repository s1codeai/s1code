---
name: fix-bug
description: Fix a logic, state, protocol, permission, reconnect, or UI bug in s1code with a failing reproduction first and full surface coverage. Use whenever diagnosing and fixing a defect.
---

# Fix a bug in s1code

## 1. Reproduce at the lowest layer first

- Identify the owning layer (`s1-protocol`, `s1-provider` / driver, `s1-daemon`, `s1-client-core`, `app/ext/s1-native`, or `app/`).
- For logic, data, state, permission, reconnect, or protocol bugs, write the smallest failing test first before changing production code. Extend an existing test or table where one fits:
  - Protocol / shell classification: `crates/s1-protocol/src/` (test both plain and `rtk`-wrapped commands via `effective_words`).
  - Provider wire behavior: fake CLI / app-server fixtures in `crates/s1-claude/tests/` or `crates/s1-codex/tests/`.
  - Daemon / MCP / reconnect / settings: `crates/s1-daemon/tests/{session,mcp,settings,e2e}.rs`.
  - Client state folding: `crates/s1-client-core`.
  - Headless UI behavior: `app/*.test.tsx` via `cargo xtask test-app <file>` (literal `storage: { scene: "final" }`).
- For purely visual bugs (spacing, alignment, color, truncation), skip writing a UI test and capture a before screenshot instead (see `verify-s1code`).
- Never synchronize tests with real `sleep`, polling loops, or retries; await a concrete event, watch channel, or signal.

## 2. Implement the minimal fix

- Respect layer boundaries: business state stays in Rust (`s1-client-core`), TSX holds UI state only, Rust/Daemon emits typed codes and parameters (never prose), user-visible copy uses `t(key)` in both `en` and `zh-CN`, and features import UI primitives from `app/src/ui/`.
- Do not fix bugs by disabling user `~/.claude` / `~/.codex` config or hooks, and do not suppress warnings with `#[allow(...)]` (ask the developer before adding `#[expect(lint, reason = "...")]`).
- Zero comments anywhere in code, tests, scripts, or Markdown code blocks.

## 3. Walk the surfaces checklist

Check every item from `AGENTS.md` §3 and note which apply:
- **Agents**: Claude Code, Codex, agy (Gemini), generic ACP (explicitly state "unsupported" where applicable).
- **Locales & entry points**: `en` and `zh-CN` in sync (check English layout first); sidebar, `⌘K` search, Settings, context menus.
- **Layers & clients**: protocol → daemon → client-core → native bridge → app; macOS native vs Web target.
- **Reversibility, reconnect & docs**: every state transition has a visible inverse; reconnect catch-up, approvals, and thread state survive disconnect; update docs only if cross-boundary decisions changed.

## 4. Verify and commit

- Re-run the reproduction test to confirm it passes, plus `cargo xtask lint`.
- For visual fixes, capture the after screenshot and compare before/after.
- Commit with a conventional English message describing the root cause and fix; report the failing-before / passing-after proof and applicable surfaces.
