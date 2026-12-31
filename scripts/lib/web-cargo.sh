#!/usr/bin/env bash
set -euo pipefail
export CARGO="${S1_NSH_REAL_CARGO:-cargo}"
if [[ "${1:-}" == build && " $* " == *" --target wasm32-unknown-unknown "* ]] ||
   [[ "${1:-}" == metadata && " $* " == *" --filter-platform wasm32-unknown-unknown "* ]]; then
  paths="$(node "$(dirname "$0")/web-runtime.mjs" "$@")"
  export CARGO_PROFILE_WEB_DEV_STRIP="${CARGO_PROFILE_WEB_DEV_STRIP:-debuginfo}"
  export CARGO_PROFILE_WEB_DEV_BUILD_OVERRIDE_STRIP=none
  exec "$CARGO" "$@" --config "paths=$paths"
fi
exec "$CARGO" "$@"
