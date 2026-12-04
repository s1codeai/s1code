#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
source "$root/scripts/lib/toolchain.sh"
cargo fetch --locked --manifest-path "$root/Cargo.toml"
node "$root/scripts/dev.mjs" url
