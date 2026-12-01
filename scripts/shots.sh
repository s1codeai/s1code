#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  settings | polish) name="$1" ;;
  *)
    echo "usage: $0 settings|polish" >&2
    exit 2
    ;;
esac

source "$(dirname "$0")/lib/daemon.sh"

start_daemon
seed polish-alpha "Fix the flaky parser test" "Explain the retry logic in the HTTP client" "Rename the config loader"
seed polish-beta "Draft release notes for 0.2" "Add a dark theme toggle"

mkdir -p "$root/app/shots"
cd "$root/app"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test "visual/$name.test.tsx" --target macos
