#!/usr/bin/env bash
set -euo pipefail
exec cargo clippy --locked "$@" -- \
  -D warnings \
  -D clippy::too_many_lines \
  -D clippy::unwrap_used \
  -D clippy::match_wildcard_for_single_variants
