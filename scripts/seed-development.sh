#!/usr/bin/env bash
set -euo pipefail

"${1:?daemon binary required}" --home "${S1_HOME:?}" --socket "${S1_SOCKET:?}" chat \
  --agent fake --model sidebar-development --project "${2:?sandbox required}" --approve once \
  "Fix the workspace sidebar hover and context menu"
