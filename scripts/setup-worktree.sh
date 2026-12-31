#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
source "$root/scripts/lib/toolchain.sh"
cargo fetch --locked --manifest-path "$root/Cargo.toml"
if [ "$(uname)" = Darwin ]; then
  node "$root/scripts/lib/build-cache.mjs" seed || echo "s1code build cache: skipped, the first build starts cold" >&2
fi
node "$root/scripts/dev.mjs" url
