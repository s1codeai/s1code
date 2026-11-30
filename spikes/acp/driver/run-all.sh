#!/bin/sh
set -u
here=$(cd "$(dirname "$0")" && pwd)

run() {
  node "$here/run.mjs" "$@"
}

common() {
  agent="$1"
  run --agent "$agent" --scenario discover
  run --agent "$agent" --scenario init-only --protocol 2 --tag init-v2 --keep-sandbox
  run --agent "$agent" --scenario read-search
  run --agent "$agent" --scenario load
  run --agent "$agent" --scenario edit-create
  run --agent "$agent" --scenario execute
  run --agent "$agent" --scenario execute --tag execute-termmeta --term-meta
  run --agent "$agent" --scenario delete-reject
  run --agent "$agent" --scenario mcp
  run --agent "$agent" --scenario mode-default
  run --agent "$agent" --scenario mode-accept-edits
  run --agent "$agent" --scenario mode-full-access
  run --agent "$agent" --scenario cancel-streaming
  run --agent "$agent" --scenario cancel-permission
}

claude_only() {
  run --agent claude --scenario plan --env CLAUDE_CODE_ENABLE_TODO_TOOLS=1 --env CLAUDE_CODE_THINKING_DISPLAY=summarized
  run --agent claude --scenario plan-mode --env CLAUDE_CODE_THINKING_DISPLAY=summarized
  run --agent claude --scenario execute-allow-always
}

codex_only() {
  run --agent codex --scenario plan
  run --agent codex --scenario plan-mode
  run --agent codex --scenario edit-patch
  run --agent codex --scenario patch-create-delete
  run --agent codex --scenario think
}

case "${1:-all}" in
  claude) common claude; claude_only ;;
  codex) common codex; codex_only ;;
  all) (common claude; claude_only) & (common codex; codex_only) & wait ;;
  *) echo "usage: run-all.sh [claude|codex|all]" >&2; exit 2 ;;
esac
node "$here/redact.mjs"
node "$here/check-fixtures.mjs"
