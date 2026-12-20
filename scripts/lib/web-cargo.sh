#!/usr/bin/env bash
set -euo pipefail
export CARGO="${S1_NSH_REAL_CARGO:-cargo}"
if [[ "${1:-}" == build && " $* " == *" --target wasm32-unknown-unknown "* ]]; then
  paths="$(node "$(dirname "$0")/web-runtime.mjs" "$@")"
  exec "$CARGO" "$@" --config "paths=$paths"
fi
exec "$CARGO" "$@"
