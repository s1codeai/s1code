#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.nsh/bin:$PATH"
work="$(mktemp -d "${TMPDIR:-/tmp}/s1-polish.XXXXXX")"
socket="/tmp/s1polish-$$.sock"
daemon="$root/target/debug/s1-daemon"

cleanup() {
  pkill -9 -f "s1-daemon --home $work/home" 2>/dev/null || true
  rm -f "$socket"
  rm -rf "$work"
}
trap cleanup EXIT

cargo build -q -p s1-daemon --manifest-path "$root/Cargo.toml"
export S1_FAKE_AGENT=1
mkdir -p "$work/home" "$work/polish-alpha" "$work/polish-beta" "$root/app/shots"
("$daemon" --home "$work/home" --socket "$socket" serve >"$work/daemon.log" 2>&1 &)
for _ in $(seq 1 50); do
  [ -S "$socket" ] && break
  sleep 0.1
done
for prompt in "Fix the flaky parser test" "Explain the retry logic in the HTTP client" "Rename the config loader"; do
  "$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/polish-alpha" --approve once "$prompt" >/dev/null 2>&1
done
for prompt in "Draft release notes for 0.2" "Add a dark theme toggle"; do
  "$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/polish-beta" --approve once "$prompt" >/dev/null 2>&1
done

cd "$root/app"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test visual/polish.test.tsx --target macos
