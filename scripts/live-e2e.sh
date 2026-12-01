#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.nsh/bin:$PATH"
work="$(mktemp -d "${TMPDIR:-/tmp}/s1-e2e.XXXXXX")"
socket="/tmp/s1e2e-$$.sock"
log="$work/run.log"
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
mkdir -p "$work/home" "$work/project"
"$daemon" --home "$work/home" --socket "$socket" serve >"$work/daemon.log" 2>&1 &
daemon_pid=$!
for _ in $(seq 1 50); do
  [ -S "$socket" ] && break
  sleep 0.1
done
"$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/project" --approve once "seed thread" >/dev/null 2>&1

cd "$root/app"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test App.tsx <"$root/scripts/live-e2e.steps.js" >"$log" 2>&1 &
runner=$!
for _ in $(seq 1 900); do
  grep -q READY_TO_KILL "$log" && break
  kill -0 "$runner" 2>/dev/null || break
  sleep 0.2
done
if ! grep -q READY_TO_KILL "$log"; then
  echo "live-e2e: the steps never reached READY_TO_KILL" >&2
  kill "$runner" 2>/dev/null || true
  for _ in $(seq 1 50); do
    kill -0 "$runner" 2>/dev/null || break
    sleep 0.1
  done
  kill -9 "$runner" 2>/dev/null || true
  wait "$runner" 2>/dev/null || true
  tail -n 40 "$log" >&2 || true
  exit 1
fi
{ kill -9 "$daemon_pid" && wait "$daemon_pid"; } 2>/dev/null || true
daemon_pid=""
status=0
wait "$runner" || status=$?
grep -E '^STEP|✓|✗|^    ' "$log" | cut -c1-300 || true
exit "$status"
