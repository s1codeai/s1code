---
name: ship-pr
description: Prepare and open a clean pull request in s1code following repo conventions. Use only when the user explicitly asks to create or prepare a PR.
---

# Ship a pull request

Never open a PR unless the user explicitly asked for one.

## 1. Scope and hygiene

- One problem per PR; split unrelated fixes unless asked to keep them together.
- Verify the diff contains no implementation plans, scratch notes, screenshots (`app/shots/`) or `.s1dev/`.
- Everything in the PR is public for good, including its edit history. Before pushing, read the diff, the commit messages and the PR text once for personal names, addresses, host names, home paths, keys, account details and unfixed security problems. `cargo xtask check-public` finds the mechanical ones.
- Check every changed surface against [Cover every surface](../../../AGENTS.md#cover-every-surface) and confirm no existing doc became inaccurate.

## 2. Narrow pre-push check

CI owns full verification (see [CI](../../../docs/DEVELOPMENT.md#ci)). Do not run full suites locally or wait for CI before pushing unless reproducing a CI failure or explicitly asked.

Run `cargo xtask lint` and the rows of [Before a push](../../../docs/DEVELOPMENT.md#before-a-push) that match your change.

If you changed injected orchestration prompts or `docs/orchestration-tools.json`, run `cargo xtask mcp-tool-use --context` and verify `crates/s1-daemon/src/mcp/budget.rs` tests pass. Intentional byte growth requires a maintainer-applied `agent-context-increase` label.

## 3. Title, body, and evidence

- **Title**: conventional English, plain language describing the user-visible outcome, e.g. `fix(daemon): preserve queued messages across reconnect`. It becomes the commit message on `main`.
- **Body**, in English, about the product and the code. No references to other products, to private conversations or to who asked for it:
  1. Problem in 1–2 sentences.
  2. Fix in 1–2 sentences.
  3. Checks you ran and the surfaces that applied.
- **UI changes**: attach before/after screenshots (or short video for motion) to the PR description without committing image files to Git.

## 4. After opening

- Link the PR if your harness supports it; hand back the PR URL and concise summary.
- If CI fails, reproduce only the failing job locally (the command that job runs, or `cargo xtask ci` / `cargo xtask check-app`), fix the root cause, and push.
