root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
export PATH="${NSH_INSTALL_DIR:-$HOME/.nsh}/bin:$PATH"
work="$(mktemp -d /tmp/s1.XXXXXX)"
socket="$work/daemon.sock"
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
  rm -rf "$work"
}
trap cleanup EXIT

start_daemon() {
  cargo build -q -p s1-daemon --features dev-ws,fake-agent --manifest-path "$root/Cargo.toml"
  export S1_FAKE_AGENT="${1:-1}"
  mkdir -p "$work/home"
  python3 - "$work/home/settings.json" "$work/projects" <<'PYTHON'
import json
import sys
from pathlib import Path

path = Path(sys.argv[1])
settings = json.loads(path.read_text()) if path.exists() else {}
if "add_project_base_directory" not in settings:
    settings["add_project_base_directory"] = sys.argv[2]
    path.write_text(json.dumps(settings) + "\n")
PYTHON
  "$daemon" --home "$work/home" --socket "$socket" serve >"$work/daemon.log" 2>&1 &
  daemon_pid=$!
  for _ in $(seq 1 50); do
    [ -S "$socket" ] && return 0
    kill -0 "$daemon_pid" 2>/dev/null || break
    sleep 0.1
  done
  echo "$(basename "$0"): the daemon did not open $socket" >&2
  tail -n 40 "$work/daemon.log" >&2 || true
  exit 1
}

seed() {
  local project="$1"
  shift
  mkdir -p "$work/$project/src"
  printf 'fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('\''='\'')?;\n    Some((k.trim(), v.trim()))\n}\n' >"$work/$project/src/parser.rs"
  printf '# %s\n\nSeed project for the fake agent.\n' "$project" >"$work/$project/README.md"
  if [ "${SEED_GIT:-0}" = "1" ]; then
    git -C "$work/$project" init -q -b main
    git -C "$work/$project" add -A
    git -C "$work/$project" -c user.name=s1 -c user.email=s1@example.invalid commit -q -m "Seed"
  fi
  for prompt in "$@"; do
    if ! "$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$work/$project" --approve once "$prompt" >"$work/seed.log" 2>&1; then
      echo "$(basename "$0"): seeding \"$prompt\" failed" >&2
      tail -n 40 "$work/seed.log" "$work/daemon.log" >&2 || true
      exit 1
    fi
  done
}
