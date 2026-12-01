#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  settings | polish) name="$1" ;;
  *)
    echo "usage: $0 settings|polish" >&2
    exit 2
    ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.nsh/bin:$PATH"
work="$(mktemp -d "${TMPDIR:-/tmp}/s1-shots.XXXXXX")"
socket="/tmp/s1shots-$$.sock"
daemon="$root/target/debug/s1-daemon"

daemon_pid=""

stop_daemons() {
  if [ -n "$daemon_pid" ]; then
    { kill -9 "$daemon_pid" && wait "$daemon_pid"; } 2>/dev/null || true
    daemon_pid=""
  fi
  for pid in $(lsof -t -- "$socket" 2>/dev/null || true); do
    kill -9 "$pid" 2>/dev/null || true
  done
}

cleanup() {
  stop_daemons
  rm -f "$socket"
  rm -rf "$work"
}
trap cleanup EXIT

seed() {
  local project="$1"
  shift
  for prompt in "$@"; do
    "$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/$project" --approve once "$prompt" >/dev/null 2>&1
  done
}

cargo build -q -p s1-daemon --manifest-path "$root/Cargo.toml"
export S1_FAKE_AGENT=1
mkdir -p "$work/home" "$work/polish-alpha" "$work/polish-beta" "$root/app/shots"
"$daemon" --home "$work/home" --socket "$socket" serve >"$work/daemon.log" 2>&1 &
daemon_pid=$!
for _ in $(seq 1 50); do
  [ -S "$socket" ] && break
  sleep 0.1
done
seed polish-alpha "Fix the flaky parser test" "Explain the retry logic in the HTTP client" "Rename the config loader"
seed polish-beta "Draft release notes for 0.2" "Add a dark theme toggle"

cd "$root/app"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test "visual/$name.test.tsx" --target macos
