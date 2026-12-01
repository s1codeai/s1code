#!/usr/bin/env bash
set -euo pipefail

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

cargo build -q -p s1-daemon --manifest-path "$root/Cargo.toml"
export S1_FAKE_AGENT=1
mkdir -p "$work/home" "$work/project-a" "$work/project-b" "$root/app/shots"
"$daemon" --home "$work/home" --socket "$socket" serve >"$work/daemon.log" 2>&1 &
daemon_pid=$!
for _ in $(seq 1 50); do
  [ -S "$socket" ] && break
  sleep 0.1
done
"$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/project-a" --approve once "Fix the flaky parser test" >/dev/null 2>&1
"$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/project-b" --approve once "Draft release notes" >/dev/null 2>&1

cd "$root/app"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test visual/settings.test.tsx --target macos
