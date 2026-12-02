#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
mode=fixture
if [ "${1:-}" = "--daemon" ]; then
  mode=daemon
  shift
fi
port="${1:-8798}"
if [ "$mode" = daemon ] && [ "$port" = "--fixture" ]; then
  port=8798
elif [ "$#" -gt 0 ]; then
  shift
fi

if [[ "$port" =~ ^0*8790$ ]]; then
  echo "port 8790 belongs to the user's own nsh run session; pick another" >&2
  exit 2
fi

export PATH="$HOME/.nsh/bin:$PATH"
host="$(rustc -vV | sed -n 's/^host: //p')"
export AR_wasm32_unknown_unknown="$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-ar"
if [ ! -x "$AR_wasm32_unknown_unknown" ]; then
  echo "llvm-ar is missing: rustup component add llvm-tools" >&2
  exit 1
fi
if ! rustup target list --installed | grep -qx wasm32-unknown-unknown; then
  echo "the wasm target is missing: rustup target add wasm32-unknown-unknown" >&2
  exit 1
fi

if [ "$mode" = daemon ]; then
  cd "$root"
  exec node "$root/scripts/web-daemon.mjs" "$port" "$@"
fi

cd "$root/app"
exec nsh run --target web --port "$port"
