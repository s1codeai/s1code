#!/usr/bin/env bash
set -euo pipefail

target=()
case "${1:-}" in
  settings|settings-audit|polish|picker|branch-picker|composer|conversation|live-trace|git-fetch|git-pull|git-auto-pull|git-branch-naming|git-submodules|git-sparse|github-app-sign-in|updates|walk|workbench) file="app/visual/$1.test.tsx"; target=(--target macos) ;;
  app/*.test.tsx) file="$1" ;;
  *) echo "usage: scripts/shots.sh <suite> [macos]" >&2; exit 2 ;;
esac
case "${2:-}" in
  "") ;;
  macos) target=(--target macos) ;;
  web) echo "Use the browser suite in tests/web against scripts/web.sh" >&2; exit 2 ;;
  *) exit 2 ;;
esac
source "$(dirname "$0")/lib/daemon.sh"
export S1_TEST_RELEASE_VERSION=""
if [ "$file" = "app/visual/updates.test.tsx" ]; then
  export S1_FAKE_AGENT_UPDATE_EXIT_CODE=7
fi
if [ "$file" = "app/visual/worktree-management.test.tsx" ]; then
  export S1_FAKE_DISK_PRESSURE=1
fi
if [[ "$file" =~ ^app/visual/(pr-(links|panel|row|thread|stack)|issue-links|forge-lists|git-pr|git-states|project-repository|github-app-sign-in)\.test\.tsx$ ]]; then
  cp "$root/scripts/fixtures/fake-github/state.json" "$work/github.json"
  python3 - "$root/scripts/fake-github.py" "$work/github.json" "$file" <<'PYTHON'
import json
import runpy
import sys
from pathlib import Path

path = Path(sys.argv[2])
state = json.loads(path.read_text())
if sys.argv[3].endswith("/github-app-sign-in.test.tsx"):
    state["values"]["device_flow"] = {"mode": "authorization_pending"}
    path.write_text(json.dumps(state))
    sys.exit()
if sys.argv[3].endswith(("/issue-links.test.tsx", "/git-pr.test.tsx", "/project-repository.test.tsx")):
    sys.exit()
repository = runpy.run_path(sys.argv[1])["Repository"](state["values"])
panel = sys.argv[3].endswith(("/pr-panel.test.tsx", "/forge-lists.test.tsx"))
checkout = sys.argv[3].endswith("/pr-thread.test.tsx")
stack = sys.argv[3].endswith("/pr-stack.test.tsx")
states = sys.argv[3].endswith("/git-states.test.tsx")
row = sys.argv[3].endswith("/pr-row.test.tsx")
pull = repository.create({
    "head": "review/parser" if checkout else "with-pr" if states else "main",
    "base": "main" if checkout or states else "alternate",
    "title": "Repair parser whitespace handling around the delimiter" if row else "Repair parser",
    "body": "Trim whitespace on both sides of the delimiter.",
    "draft": panel,
})
if panel or stack:
    repository.set_check("success")
    repository.review("The parser handles empty keys.")
if row:
    repository.set_check("failure")
if stack:
    pull["base"]["ref"] = "review/tokens"
    state["values"]["stacks"] = [{
        "id": 4, "number": 4, "url": "https://api.github.com/repos/s1-test/demo/stacks/4",
        "base": "alternate",
        "pull_requests": [{
            "number": 2, "title": "Normalize parser input", "state": "open", "draft": False,
            "head": {"ref": "review/tokens", "sha": "b" * 40},
        }, pull],
    }]
path.write_text(json.dumps(state))
PYTHON
  mkfifo "$work/github-ready"
  python3 "$root/scripts/fake-github.py" "$work/github.json" >"$work/github-ready" &
  github_pid=$!
  trap 'kill "$github_pid" 2>/dev/null || true; wait "$github_pid" 2>/dev/null || true; cleanup' EXIT
  read -r S1_FAKE_GITHUB_URL <"$work/github-ready"
  export S1_FAKE_GITHUB_URL
fi
if [ "$file" = "app/visual/project-repository.test.tsx" ]; then
  mkdir -p "$work/home"
  printf '{"add_project_base_directory":"%s/clones"}\n' "$work" > "$work/home/settings.json"
  export GIT_CONFIG_GLOBAL="$work/git-config"
  export GIT_CONFIG_NOSYSTEM=1
  git config --global user.name "S1 Fake Agent"
  git config --global user.email fake@example.invalid
  git config --global init.defaultBranch main
  clone_source="$("$root/scripts/sandbox-repo.sh" "$work")"
  clone_origin="$(git -C "$clone_source" remote get-url origin)"
  git config --global "url.file://$clone_origin.insteadOf" git@github.com:s1-test/demo.git
  for locale in en zh-CN; do
    git init -q --bare --initial-branch=main "$work/repo-$locale.git"
    git config --global "url.file://$work/repo-$locale.git.insteadOf" "git@github.com:s1-test/repo-$locale.git"
  done
fi
if [ "$file" = "app/visual/project-clone.test.tsx" ]; then
  export S1_FAKE_CLONE_STALL=1
fi
case "$file" in
  app/App.test.tsx|app/visual/settings.test.tsx|app/visual/commit-writing.test.tsx|app/visual/github-app-sign-in.test.tsx)
    export S1_TEST_ACP_REGISTRY_EXECUTABLE="$root/crates/s1-daemon/tests/fixtures/acp-registry/agent.py"
    export GH_CONFIG_DIR="$work/gh"
    unset GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GITHUB_ENTERPRISE_TOKEN
    export PATH="$root/scripts/fixtures/fake-github/bin:$PATH" ;;
esac
if [ "$file" = "app/visual/settings.test.tsx" ]; then
  mkdir -p "$work/home"
  cp "$root/crates/s1-codex/tests/support/fake_app_server.py" "$work/codex-fixture"
  python3 - "$work/codex-fixture" <<'PYTHON'
import sys
from pathlib import Path
path = Path(sys.argv[1])
source = path.read_text()
source = source.replace('"email": None, "planType": "plus"', '"email": "coder@example.invalid", "planType": "plus"')
source = source.replace('"model": "o9-mini", "isDefault": False', '"model": "gpt-5.5", "isDefault": False')
source = source.replace('"model": "gpt-6-luna", "isDefault": True', '"model": "gpt-6-luna", "isDefault": True, "supportedReasoningEfforts": [{"reasoningEffort": "medium"}, {"reasoningEffort": "high"}], "defaultReasoningEffort": "medium"')
path.write_text(source)
PYTHON
  chmod +x "$work/codex-fixture"
  cat > "$work/home/settings.json" <<EOF
{"providers_migrated":true,"provider_instances":{
  "codex":{"driver":"codex","config":{"binary_path":"$work/codex-fixture","home_path":"$work/codex-home"}},
  "claude":{"driver":"claude","config":{"binary_path":"$work/missing-claude"}},
  "codex-work":{"driver":"codex","display_name":"Codex Work","enabled":false}
}}
EOF
fi
if [ "$file" = "app/visual/picker.test.tsx" ]; then
  mkdir -p "$work/home"
  cp "$root/crates/s1-codex/tests/support/fake_app_server.py" "$work/codex-fixture"
  cat > "$work/claude-fixture" <<'PYTHON'
#!/usr/bin/env python3
import json
import sys

if "--version" in sys.argv:
    print("2.1.332 (Claude Code)")
    sys.exit()
for line in sys.stdin:
    request = json.loads(line)
    if request.get("request", {}).get("subtype") != "initialize":
        continue
    models = [
        {"value": name.lower(), "resolvedModel": "claude-" + name.lower(), "displayName": name,
         "supportsEffort": name != "Haiku", "supportedEffortLevels": ["low", "medium", "high", "max"],
         "supportsFastMode": name != "Haiku"}
        for name in ["Opus", "Sonnet", "Haiku"]
    ]
    print(json.dumps({"type": "control_response", "response": {"subtype": "success",
        "request_id": request["request_id"], "response": {
            "account": {"email": "picker@example.invalid"}, "models": models}}}), flush=True)
PYTHON
  chmod +x "$work/claude-fixture" "$work/codex-fixture"
  cat > "$work/home/settings.json" <<EOF
{"providers_migrated":true,"provider_instances":{
  "claude":{"driver":"claude","config":{"binary_path":"$work/claude-fixture","home_path":"$work/claude-home"}},
  "codex":{"driver":"codex","config":{"binary_path":"$work/codex-fixture","home_path":"$work/codex-home"}}
},"agents":[{"agent_id":"claude","default_model":"opus","service_tier":"fast"}]}
EOF
  start_daemon mixed
else
  start_daemon
fi
case "$file" in
  app/visual/git-states.test.tsx)
    source "$root/scripts/lib/git-states.sh"
    seed_git_states ;;
  app/visual/git-history.test.tsx)
    export GIT_CONFIG_GLOBAL="$work/git-history-config"
    export GIT_CONFIG_NOSYSTEM=1
    git config --global user.name "Morgan Chen"
    git config --global user.email "morgan@example.invalid"
    git config --global commit.gpgsign false
    git config --global core.hooksPath /dev/null
    for state in linear merge diverged dirty; do
      SEED_GIT=1 seed "graph-$state" "Graph $state"
    done
    seed graph-empty "Graph empty"
    seed graph-plain "Graph plain"
    git -C "$work/graph-empty" init -q -b main
    printf '/*\n' >"$work/graph-empty/.git/info/exclude"
    linear="$work/graph-linear"
    git -C "$linear" add -A
    git -C "$linear" commit -qm "Format the parser" --allow-empty
    for number in $(seq 1 45); do
      git -C "$linear" commit -qm "Linear commit $number" --allow-empty
    done
    printf 'changed by the head commit\n' >"$linear/head.txt"
    git -C "$linear" add head.txt
    git -C "$linear" commit -qm "Finish the parser cleanup" -m "The thread now reports the input it could not read."
    graph="$work/graph-merge"
    git -C "$graph" switch -qc feature/retries
    git -C "$graph" commit -qm "Cap retry attempts" --allow-empty
    git -C "$graph" switch -qc topic/metrics
    printf 'retries = "histogram"\n' >"$graph/metrics.toml"
    git -C "$graph" add metrics.toml
    git -C "$graph" commit -qm "Record retry metrics"
    git -C "$graph" switch -q feature/retries
    git -C "$graph" commit -qm "Add jitter to delays" --allow-empty
    git -C "$graph" merge -q --no-ff topic/metrics -m "Merge retry metrics"
    git -C "$graph" tag -am "Retry preview" v0.9.0
    graph="$work/graph-diverged"
    git init -q --bare --initial-branch=main "$work/history-origin.git"
    git -C "$graph" remote add origin "$work/history-origin.git"
    git -C "$graph" push -q --set-upstream origin main
    git -C "$graph" remote set-head origin main
    git -C "$graph" switch -qc history-upstream
    git -C "$graph" commit -qm "Document upstream defaults" --allow-empty
    git -C "$graph" push -q origin HEAD:main
    git -C "$graph" switch -q main
    git -C "$graph" commit -qm "Update local examples" --allow-empty
    graph="$work/graph-dirty"
    printf 'A draft working-tree note.\n' >"$graph/draft.md" ;;
  app/visual/pr-thread.test.tsx)
    SEED_GIT=1 seed sandbox "fix parser"
    git init -q --bare --initial-branch=main "$work/pr-origin.git"
    git -C "$work/sandbox" switch -q --detach
    git -C "$work/sandbox" -c user.name=Test -c user.email=test@example.invalid commit -q --allow-empty -m 'Review parser'
    git -C "$work/sandbox" push -q "$work/pr-origin.git" HEAD:refs/pull/1/head main:main
    python3 - "$work/github.json" "$(git -C "$work/sandbox" rev-parse HEAD)" <<'PYTHON'
import json
import sys
from pathlib import Path

path = Path(sys.argv[1])
state = json.loads(path.read_text())
state["values"]["pull"]["head"]["sha"] = sys.argv[2]
path.write_text(json.dumps(state))
PYTHON
    git -C "$work/sandbox" switch -q main
    git -C "$work/sandbox" remote add origin https://github.com/s1-test/demo.git
    git -C "$work/sandbox" config "url.file://$work/pr-origin.git.insteadOf" https://github.com/s1-test/demo.git ;;
  app/visual/pr-links.test.tsx|app/visual/pr-panel.test.tsx|app/visual/pr-row.test.tsx|app/visual/pr-stack.test.tsx|app/visual/issue-links.test.tsx|app/visual/forge-lists.test.tsx)
    SEED_GIT=1 seed sandbox "fix parser"
    git -C "$work/sandbox" remote add origin https://github.com/s1-test/demo.git ;;
  app/visual/live-trace.test.tsx)
    live_source="$("$root/scripts/sandbox-repo.sh" "$work")"
    "$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$live_source" --approve once "fix parser" >"$work/seed.log" 2>&1 ;;
  app/visual/project-clone.test.tsx)
    clone_source="$("$root/scripts/sandbox-repo.sh" "$work")"
    "$daemon" --home "$work/home" --socket "$socket" chat --agent fake --project "$clone_source" --approve once "Clone sandbox" >"$work/seed.log" 2>&1 ;;
  app/visual/project-repository.test.tsx)
    for locale in en zh-CN; do
      SEED_GIT=1 seed "repo-$locale" "Repository $locale"
    done ;;
  app/visual/settings.test.tsx|app/visual/polish.test.tsx)
    seed polish-alpha "Fix the flaky parser test" "Explain the retry logic in the HTTP client" "Rename the config loader"
    seed polish-beta "Draft release notes for 0.2" "Add a dark theme toggle"
    if [ "$file" = "app/visual/settings.test.tsx" ]; then
      collision_titles=()
      for index in {1..16}; do
        collision_titles+=("git github branch commit conversation $index")
      done
      SEED_GIT=1 seed git-collisions "${collision_titles[@]}"
      stop_daemons
    rm -f "$socket"
      python3 - "$work/home/settings.json" <<'PYTHON'
import json
import sys
from pathlib import Path
path = Path(sys.argv[1])
settings = json.loads(path.read_text())
settings["provider_instances"]["fake"] = {"driver": "fake", "enabled": False}
path.write_text(json.dumps(settings))
PYTHON
      start_daemon
    fi ;;
  app/visual/worktree-setup.test.tsx)
    SEED_GIT=1 seed sandbox "setup"
    mkdir -p "$work/sandbox/.git/hooks"
    mkfifo "$work/gate"
    git -C "$work/sandbox" config core.hooksPath "$work/sandbox/.git/hooks"
    printf '#!/bin/sh\nexec cat "%s"\n' "$work/gate" > "$work/sandbox/.git/hooks/post-checkout"
    chmod +x "$work/sandbox/.git/hooks/post-checkout" ;;
  app/visual/git-diverged.test.tsx)
    SEED_GIT=1 seed sandbox "fix parser"
    git init -q --bare --initial-branch=main "$work/origin.git"
    git -C "$work/sandbox" remote add origin "$work/origin.git"
    git -C "$work/sandbox" push -q -u origin main
    git -C "$work/sandbox" remote set-head origin main
    git -C "$work/sandbox" switch -qc peer
    git -C "$work/sandbox" -c user.name=Test -c user.email=test@example.invalid commit -q --allow-empty -m Peer
    git -C "$work/sandbox" push -q origin peer:main
    git -C "$work/sandbox" switch -q main
    git -C "$work/sandbox" -c user.name=Test -c user.email=test@example.invalid commit -q --allow-empty -m Local ;;
  app/visual/git-pull.test.tsx)
    for locale in en zh-CN; do
      project="pull-$locale"
      checkout="$work/$project"
      upstream="$work/$project.git"
      SEED_GIT=1 seed "$project" "Pull $locale"
      git init -q --bare --initial-branch=release "$upstream"
      git -C "$checkout" remote add origin "$upstream"
      git -C "$checkout" push -q --set-upstream origin main:release
      git -C "$checkout" switch -qc peer
      git -C "$checkout" -c user.name=Test -c user.email=test@example.invalid commit -q --allow-empty -m 'Remote change'
      git -C "$checkout" push -q origin peer:release
      git -C "$checkout" switch -q main
    done ;;
  app/visual/git-auto-pull.test.tsx)
    SEED_GIT=1 seed auto-pull-demo "fix parser" ;;
  app/visual/git-branch-naming.test.tsx)
    SEED_GIT=1 seed branch-naming-demo "fix parser" ;;
  app/visual/git-submodules.test.tsx)
    SEED_GIT=1 seed submodules-demo "fix parser" ;;
  app/visual/git-sparse.test.tsx)
    SEED_GIT=1 seed sparse-demo "fix parser" ;;
  app/visual/git-pr.test.tsx)
    for locale in en zh-CN; do
      checkout="$work/pr-$locale"
      SEED_GIT=1 seed "pr-$locale" "PR $locale"
      git -C "$checkout" config user.name "S1 Fake Agent"
      git -C "$checkout" config user.email fake@example.invalid
      git init -q --bare --initial-branch=main "$work/pr-$locale.git"
      mkdir -p "$checkout/.github"
      printf '## Parser review\n\nDescribe the parser changes.\n' > "$checkout/.github/pull_request_template.md"
      git -C "$checkout" add .github/pull_request_template.md
      git -C "$checkout" commit -qm 'Add the PR template'
      git -C "$checkout" remote add origin https://github.com/s1-test/demo.git
      git -C "$checkout" config "url.file://$work/pr-$locale.git.pushInsteadOf" https://github.com/s1-test/demo.git
      git -C "$checkout" push -q -u origin main
      git -C "$checkout" remote set-head origin main
      git -C "$checkout" switch -qc "fix-parser-$locale"
      git -C "$checkout" commit -q --allow-empty -m 'Prepare parser fix'
      printf 'Review delimiter handling.\n' > "$checkout/notes.md"
      if [ "$locale" = "zh-CN" ]; then
        git -C "$checkout" add notes.md
        git -C "$checkout" commit -qm 'Update parser'
      fi
    done ;;
  app/visual/workbench.test.tsx|app/visual/branch-picker.test.tsx|app/visual/worktree-toolbar.test.tsx|app/visual/git-actions.test.tsx|app/visual/git-push.test.tsx|app/visual/git-push-destination.test.tsx|app/visual/git-push-unknown-default.test.tsx|app/visual/git-merge.test.tsx|app/visual/worktree-management.test.tsx|app/visual/worktree-move.test.tsx|app/visual/worktree-send.test.tsx|app/visual/worktree-recovery.test.tsx|app/visual/worktree-removal-retry.test.tsx)
    if [ "$file" = "app/visual/worktree-recovery.test.tsx" ]; then
      SEED_GIT=1 seed sandbox "Recovery en" "Recovery zh-CN" "Terminal en" "Terminal zh-CN"
    else
      SEED_GIT=1 seed sandbox "fix parser"
    fi
    git -C "$work/sandbox" branch alternate
    git -C "$work/sandbox" config user.name "S1 Fake Agent"
    git -C "$work/sandbox" config user.email fake@example.invalid
    if [ "$file" = "app/visual/git-actions.test.tsx" ]; then
      git -C "$work/sandbox" config core.hooksPath .git/hooks
      mkdir -p "$work/sandbox/.git/hooks"
      printf '#!/bin/sh\nif grep -q "Reject hook progress fixture" "$1"; then\n  printf "Checking commit message\\n" >&2\n  exit 17\nfi\n' >"$work/sandbox/.git/hooks/commit-msg"
      chmod +x "$work/sandbox/.git/hooks/commit-msg"
    fi
    if [ "$file" = "app/visual/git-push.test.tsx" ]; then
      git init -q --bare --initial-branch=main "$work/origin.git"
      git -C "$work/sandbox" remote add origin "$work/origin.git"
      git -C "$work/sandbox" push -q --set-upstream origin main
      printf '#!/bin/sh\nprintf "local pre-push output\\n" >&2\n' >"$work/sandbox/.git/hooks/pre-push"
      chmod +x "$work/sandbox/.git/hooks/pre-push"
    fi
    if [ "$file" = "app/visual/git-push-destination.test.tsx" ]; then
      git init -q --bare --initial-branch=main "$work/origin.git"
      git -C "$work/sandbox" remote add origin "$work/origin.git"
      git -C "$work/sandbox" push -q origin main main:release
      git -C "$work/sandbox" remote set-head origin main
      git -C "$work/sandbox" switch -q -c trunk --track origin/release
      git -C "$work/sandbox" commit -q --allow-empty -m 'Update release'
    fi
    if [ "$file" = "app/visual/worktree-removal-retry.test.tsx" ]; then
      trap 'for dir in "$work"/home/worktrees/*/*/blocked; do if [ -d "$dir" ]; then chmod u+w "$dir"; fi; done; cleanup' EXIT
      printf '\nblocked/\n' >>"$work/sandbox/.git/info/exclude"
      mkdir -p "$work/sandbox/.git/hooks"
      git -C "$work/sandbox" config core.hooksPath "$work/sandbox/.git/hooks"
      printf '#!/bin/sh\nmkdir -p blocked\nprintf fixture > blocked/artifact\nchmod 555 blocked\n' >"$work/sandbox/.git/hooks/post-checkout"
      chmod +x "$work/sandbox/.git/hooks/post-checkout"
    fi
    if [ "$file" = "app/visual/git-push-unknown-default.test.tsx" ]; then
      git init -q --bare --initial-branch=main "$work/origin.git"
      git -C "$work/sandbox" remote add origin "$work/origin.git"
      git -C "$work/sandbox" push -q --set-upstream origin main
      git -C "$work/sandbox" commit -q --allow-empty -m 'Ready to publish'
      git -C "$work/sandbox" remote set-url origin "$work/unreachable.git"
    fi
    if [ "$file" = "app/visual/git-merge.test.tsx" ]; then
      printf 'base\n' >"$work/sandbox/merge.txt"
      git -C "$work/sandbox" add merge.txt
      git -C "$work/sandbox" commit -q -m 'Merge base'
      git -C "$work/sandbox" switch -q -c merge-source
      printf 'source\n' >"$work/sandbox/merge.txt"
      git -C "$work/sandbox" commit -qam 'Source'
      git -C "$work/sandbox" switch -q main
      printf 'main\n' >"$work/sandbox/merge.txt"
      git -C "$work/sandbox" commit -qam 'Main'
      if git -C "$work/sandbox" merge merge-source; then
        exit 1
      fi
      printf 'resolved\n' >"$work/sandbox/merge.txt"
      git -C "$work/sandbox" add merge.txt
    fi
    if [ "$file" = "app/visual/worktree-management.test.tsx" ]; then
      printf '\ntarget/\n' >>"$work/sandbox/.git/info/exclude"
      mkdir -p "$work/sandbox/.git/hooks"
      git -C "$work/sandbox" config core.hooksPath "$work/sandbox/.git/hooks"
      printf '#!/bin/sh\nmkdir -p target\nprintf fixture > target/build-cache\n' >"$work/sandbox/.git/hooks/post-checkout"
      chmod +x "$work/sandbox/.git/hooks/post-checkout"
    fi
    printf '\n#[test]\nfn trims_both_sides() {\n    assert_eq!(parse_line(" a = b "), Some(("a", "b")));\n}\n' >>"$work/sandbox/src/parser.rs" ;;
  app/visual/git-init.test.tsx)
    for locale in en zh-CN; do
      seed "plain-details-$locale" "Plain details $locale"
      seed "plain-search-$locale" "Plain search $locale"
      seed "plain-new-$locale" "Plain new $locale"
    done ;;
  app/Steward.test.tsx)
    SEED_GIT=1 seed sandbox "fix parser"
    git -C "$work/sandbox" branch merged-cleanup-a
    git -C "$work/sandbox" branch merged-cleanup-b
    printf '\npub fn is_empty_line(line: &str) -> bool {\n    line.trim().is_empty()\n}\n' >>"$work/sandbox/src/parser.rs"
    stop_daemons
    rm -f "$socket"
    python3 - "$work/home/s1code.db" <<'PYTHON'
import sqlite3
import sys

conn = sqlite3.connect(sys.argv[1])
conn.execute("UPDATE turns SET started_at = started_at - 3600000, ended_at = ended_at - 3600000 WHERE ended_at IS NOT NULL")
conn.execute("UPDATE threads SET created_at = created_at - 3600000, updated_at = updated_at - 3600000")
conn.commit()
conn.close()
PYTHON
    start_daemon
    python3 - "$socket" <<'PYTHON'
import json, socket, struct, sys, time

for _ in range(100):
    try:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.connect(sys.argv[1])
        payload = json.dumps({"id": "ping", "op": "hello", "params": {"version": {"major": 1, "minor": 0}, "client_name": "shots-wait", "client_version": "0"}}).encode("utf-8")
        sock.sendall(struct.pack(">IBBQ", 10 + len(payload), 1, 2, 0) + payload)
        sock.settimeout(5.0)
        sock.recv(4)
        sock.close()
        break
    except Exception:
        time.sleep(0.1)
PYTHON
    ;;
  app/Automations.test.tsx)
    seed sandbox "fix parser"
    python3 - "$socket" <<'PYTHON'
import json
import socket
import struct
import sys

sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
sock.connect(sys.argv[1])

def recv_exact(n):
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise RuntimeError("daemon closed")
        buf.extend(chunk)
    return bytes(buf)

def call(req_id, op, params):
    payload = json.dumps({"id": req_id, "op": op, "params": params}).encode("utf-8")
    frame = struct.pack(">IBBQ", 10 + len(payload), 1, 2, 0) + payload
    sock.sendall(frame)
    while True:
        header = recv_exact(4)
        body_len = struct.unpack(">I", header)[0]
        body = recv_exact(body_len)
        _version, kind, _session = struct.unpack(">BBQ", body[:10])
        if kind != 2:
            continue
        msg = json.loads(body[10:].decode("utf-8"))
        if msg.get("id") == req_id:
            if not msg.get("ok"):
                raise RuntimeError(f"{op} failed: {msg}")
            return msg["result"]

call("1", "hello", {"version": {"major": 1, "minor": 0}, "client_name": "shots-seed", "client_version": "0"})
snap = call("2", "env.subscribe", {})
project_id = next(p["project_id"] for p in snap["projects"] if p["name"] == "sandbox")
thread_id = next(t["thread_id"] for t in snap["threads"] if t["title"] == "fix parser")
call("3", "thread.update", {
    "thread_id": thread_id,
    "model_id": "profile",
})
call("4", "schedule.upsert", {
    "project_id": project_id,
    "thread_id": thread_id,
    "title": "Check parser regressions",
    "prompt": "Run parser tests and report any regressions.",
    "schedule": {"type": "interval", "every_ms": 900000},
    "timezone": "UTC",
    "enabled": True,
    "fresh_session": False,
})
call("5", "schedule.upsert", {
    "project_id": project_id,
    "title": "Morning triage",
    "prompt": "Summarize open parser tasks.",
    "schedule": {"type": "fixed_time", "time_of_day": "09:30", "weekdays": [1, 3, 5]},
    "timezone": "UTC",
    "enabled": True,
    "fresh_session": True,
})
sock.close()
PYTHON
    ;;
  *) seed sandbox "fix parser" ;;
esac
mkdir -p "$root/app/shots"
cd "$root"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test "$file" "${target[@]+"${target[@]}"}"
if [ "$file" = "app/visual/project-repository.test.tsx" ]; then
  for locale in en zh-CN; do
    git --git-dir="$work/repo-$locale.git" rev-parse --verify refs/heads/main >/dev/null
    suffix="$(printf '%s' "$locale" | tr '[:upper:]' '[:lower:]')"
    [ "$(git -C "$work/home/projects/parser-$suffix" log -1 --format=%s)" = "Initial commit" ]
    git -C "$work/clones/demo-$suffix" rev-parse --verify HEAD >/dev/null
  done
fi
