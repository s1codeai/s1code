#!/usr/bin/env bash
set -euo pipefail

source "$(dirname "$0")/lib/daemon.sh"
log="$work/run.log"

start_daemon
seed project "seed thread"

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
