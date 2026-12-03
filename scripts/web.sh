#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ $# -lt 1 ]]; then
  echo "usage: scripts/web.sh <port> [--fixture schema-v7]" >&2
  echo "This is a disposable instance for automated tests. Use scripts/dev.sh for the daily preview." >&2
  exit 2
fi
port="$1"
shift

if [[ "$port" =~ ^0*8790$ ]]; then
  echo "port 8790 belongs to the user's own nsh run session; pick another" >&2
  exit 2
fi

source "$root/scripts/lib/toolchain.sh"
cd "$root"
exec node "$root/scripts/web-daemon.mjs" "$port" "$@"
