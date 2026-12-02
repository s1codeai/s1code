---
name: ship-pr
description: Prepare and open a clean pull request in s1code following repo conventions. Use only when the user explicitly asks to create or prepare a PR.
---

# Ship a pull request

Never open a PR unless the user explicitly asked for one.

## 1. Scope and hygiene

- One problem per PR; split unrelated fixes unless asked to keep them together.
- Verify the diff contains no implementation plans, scratch notes, screenshots (`app/shots/`), or stray edits to `docs/research/`, `docs/spikes/`, `docs/REVIEW.md`, or `docs/ROADMAP.md`.
- If the PR implements a roadmap item, mark it in the same PR: `cargo xtask roadmap status <item> doing --note <branch>` while open, then `done --pr <url>` once the URL exists. Never edit a sealed revision; plan changes go through `cargo xtask roadmap fork`.
- Check every changed surface against `AGENTS.md` §3 and confirm no existing doc became inaccurate.

## 2. Narrow pre-push check

CI owns full verification (`.github/workflows/ci.yml` runs `cargo xtask ci` and conditional `cargo xtask check-app`). Do not run full suites locally or wait for CI before pushing unless reproducing a CI failure or explicitly asked.

Run only the fast local checks covering your change:

```sh
cargo xtask lint
cargo test -p <changed-crate>
cargo xtask test-app app/App.test.tsx
```

If you changed injected orchestration prompts or `docs/orchestration-tools.json`, run `cargo xtask mcp-tool-use --context` and verify `crates/s1-daemon/src/mcp/budget.rs` tests pass. Intentional byte growth requires a maintainer-applied `agent-context-increase` label.

## 3. Title, body, and evidence

- **Title**: conventional English, plain language describing the user-visible outcome, e.g. `fix(daemon): preserve queued messages across reconnect`.
- **Body** (English):
  1. Problem in 1–2 sentences.
  2. Fix in 1–2 sentences.
  3. Verification run and applicable `AGENTS.md` §3 surfaces.
- **UI changes**: attach before/after screenshots (or short video for motion) to the PR description without committing image files to Git.

## 4. After opening

- Link the PR if your harness supports it; hand back the PR URL and concise summary.
- If CI fails, reproduce only the failing job locally (`cargo xtask ci` or `cargo xtask check-app`), fix the root cause, and push.
