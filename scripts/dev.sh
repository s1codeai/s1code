#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
case "${1:-start}" in
  start|restart|reset) source "$root/scripts/lib/toolchain.sh" ;;
esac
cd "$root"
exec node "$root/scripts/dev.mjs" "$@"
