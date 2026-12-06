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
  - Headless UI behavior: `app/*.test.tsx` via `cargo xtask test-app <file>` with the isolated Fake daemon.
- For purely visual bugs (spacing, alignment, color, truncation), skip writing a UI test and capture a before screenshot instead (see `verify-s1code`).
- Never synchronize tests with real `sleep`, polling loops, or retries; await a concrete event, watch channel, or signal.

## 2. Implement the minimal fix

- Follow `AGENTS.md` §4: reuse the one existing implementation, keep business state in Rust, emit typed codes instead of prose, and never fall back to a default for an unknown value.
- Do not fix bugs by disabling user `~/.claude` / `~/.codex` config or hooks, and do not suppress a lint without asking the developer first.
- If the same class of bug has happened before, add a lint rule for it (`xtask/src/homes.rs` for "this construct belongs in one file", clippy or oxlint otherwise) in the same change.

## 3. Walk the surfaces checklist

Check every item in `AGENTS.md` §3 and note which apply and how each was checked. The list there is authoritative: every agent driver, both locales, each protocol layer, every entry point, both clients, the reverse state and reconnect path, and the docs.

## 4. Verify and commit

- Re-run the reproduction test to confirm it passes, plus `cargo xtask lint`.
- For visual fixes, capture the after screenshot and compare before/after.
- Commit with a conventional English message describing the root cause and fix; report the failing-before / passing-after proof and applicable surfaces.
