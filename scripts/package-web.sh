#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ $# -ne 1 ]]; then
  echo "usage: scripts/package-web.sh <output-directory>" >&2
  exit 2
fi
out="$(mkdir -p "$1" && cd "$1" && pwd)"
source "$root/scripts/lib/toolchain.sh"
cd "$root"
export CARGO="$root/scripts/lib/web-cargo.sh"
nsh package app --target web --out "$out"
