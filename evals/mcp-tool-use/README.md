# MCP tool use evals

208 cases that check how an agent uses s1code's tools: when it delegates, when it opens a chat, that it does not poll, links pull requests, and asks for secrets in a private card.

Most cases and both templates come from T3 Code's `evals/mcp-tool-use` at `cbbafdc5` (MIT, see [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md)), with product names changed. `project-clone`, `thread-done` and `machines` are our own.

## Run

```sh
cargo xtask mcp-tool-use --context
cargo xtask mcp-tool-use --dry-run --case review-round-uses-thread-send
cargo xtask mcp-tool-use --case review-round-uses-thread-send --samples 1 --out target/mcp-tool-use/check
```

- `--context` prints the size of our prompts and tools. `--dry-run` prints the request. Neither calls a model.
- A real run needs `ANTHROPIC_API_KEY` and `--out`. All cases with three samples cost roughly $60 on Sonnet and $110 on Opus, so ask first and start with one case.
- `--out` receives `results.jsonl`, one line per sample, and `summary.md`. Samples that failed on a server error are listed apart and count toward no rate.
- `--help` lists the other options.

Run it only after changing the injected instructions or a tool's description or schema. No baseline has been recorded yet.

## How a sample works

- The system prompt and native tools come from `templates/claude.json.gz`. Our instructions and tool definitions come from the daemon's own code, so the eval cannot drift from it.
- `setup.world` describes the repository, pull requests and machines. Default results use the daemon's text. A second model plays the shell and sees the same world.
- `expect` lists required and forbidden calls, order, links and text. An unknown field is an error.
- `--arm raw` leaves out the pull request and issue tools and uses `expectRaw`.

## Limits

- Claude models only. The two Codex cases are skipped.
- A relative file link that does not resolve counts as broken, because the app does not search for it.
- An unmocked `orchestrator_capabilities` returns a fixed provider list, not the daemon's.

`crates/s1-daemon/tests/eval_cases.rs` checks the cases in CI without a model.
