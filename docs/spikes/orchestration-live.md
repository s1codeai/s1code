# Live Orchestration Test: Real Claude Code and Codex

Date: 2026-12-01. Branch `t3/research-t3code-agent-orchestration`, daemon build from commit `981a02e`. Started with an isolated `--home` (temporary scratchpad directory) and a separate socket without touching the user's running `~/.s1code` daemon. Local Claude Code 2.1.332 and Codex 0.172.0, both signed in.

## Results

| Scenario | Flow | Conclusion |
| :--- | :--- | :--- |
| Claude calls `orchestrator_capabilities` | Following the injected rules, Claude first loaded the deferred tool via ToolSearch, then called it over HTTP `/mcp` (Bearer) and got `claude, codex` | `initialize`'s `appendSystemPrompt`, `mcp_set_servers` HTTP server registration, and credential verification all work |
| Claude → Codex, `mode: wait` | Following the rules, Claude called capabilities once, then delegated to Codex in wait mode; the Codex child thread replied `PONG`, returned in the same turn; Claude referenced the child thread using its verbatim `link` | Cross-provider delegation, wait blocking, and child-thread links all work as in T3 |
| Claude → Codex, `mode: async` | After delegating, Claude noted "do not poll; completion will wake me" and ended its turn; Codex replied `PING`; the daemon delivered `Delegated task … [completed]:\nPING` as a wake-up message to the parent thread; Claude woke up and replied `GOT PING` | Async delegation, `next` wording, wake-up delivery, and `delivered` delivery state all work |
| Codex → Claude (`haiku`), `mode: wait` | Codex called capabilities via `s1code` and called `delegate_task` via `s1code-direct`; the Claude child thread replied `PANG`; Codex replied `GOT PANG` | Codex `additionalContext` injection, HTTP `mcp_servers` configuration, and direct registration all work |

## Task Table Records

```text
tsk_01M8QWJRHESX8MM70Y6RDFAQVM|completed|always|delivered|codex|PING
tsk_01M8QWJ0QMNHY3993P0SDQK8S6|completed|settled_only|delivered|codex|PONG
```

## Observations

- Both agents strictly followed both rules ("call `orchestrator_capabilities` once before the first delegation in a thread" and "do not poll"), confirming that T3's verbatim rules work identically in s1code.
- Codex reading the user's `AGENTS.md` (including `rtk` instructions) did not interfere with orchestration.
- The UI does not yet render `delegate_task` as a delegation row and currently shows it as a generic tool call; wake-up messages render as user messages. Both will be handled during frontend implementation.
