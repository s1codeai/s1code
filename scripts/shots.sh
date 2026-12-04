#!/usr/bin/env bash
set -euo pipefail

target=()
case "${1:-}" in
  settings|polish|picker|composer|conversation|walk|workbench) file="app/visual/$1.test.tsx"; target=(--target macos) ;;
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
start_daemon
case "$file" in
  app/visual/settings.test.tsx|app/visual/polish.test.tsx)
    seed polish-alpha "Fix the flaky parser test" "Explain the retry logic in the HTTP client" "Rename the config loader"
    seed polish-beta "Draft release notes for 0.2" "Add a dark theme toggle" ;;
  app/visual/workbench.test.tsx|app/visual/worktree-toolbar.test.tsx|app/visual/git-actions.test.tsx|app/visual/git-push.test.tsx|app/visual/worktree-management.test.tsx|app/visual/worktree-move.test.tsx|app/visual/worktree-recovery.test.tsx)
    SEED_GIT=1 seed sandbox "fix parser"
    git -C "$work/sandbox" branch alternate
    git -C "$work/sandbox" config user.name "S1 Fake Agent"
    git -C "$work/sandbox" config user.email fake@example.invalid
    if [ "$file" = "app/visual/git-push.test.tsx" ]; then
      git init -q --bare --initial-branch=main "$work/origin.git"
      git -C "$work/sandbox" remote add origin "$work/origin.git"
      git -C "$work/sandbox" push -q --set-upstream origin main
      printf '#!/bin/sh\nprintf "local pre-push output\\n" >&2\n' >"$work/sandbox/.git/hooks/pre-push"
      chmod +x "$work/sandbox/.git/hooks/pre-push"
    fi
    printf '\n#[test]\nfn trims_both_sides() {\n    assert_eq!(parse_line(" a = b "), Some(("a", "b")));\n}\n' >>"$work/sandbox/src/parser.rs" ;;
  *) seed sandbox "fix parser" ;;
esac
mkdir -p "$root/app/shots"
cd "$root"
S1_HOME="$work/home" S1_SOCKET="$socket" nsh test "$file" "${target[@]+"${target[@]}"}"
