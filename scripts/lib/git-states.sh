gs_repo() {
  printf '%s/gs-%s' "$work" "$1"
}

gs_seed() {
  local repo
  repo="$(gs_repo "$1")"
  SEED_GIT=1 seed "gs-$1" "State $1"
  git -C "$repo" config user.name "S1 Fake Agent"
  git -C "$repo" config user.email fake@example.invalid
  git -C "$repo" config commit.gpgsign false
  git -C "$repo" add -A
  git -C "$repo" commit -q --allow-empty -m "Baseline"
}

gs_remote() {
  local repo bare
  repo="$(gs_repo "$1")"
  bare="$repo.git"
  git init -q --bare --initial-branch=main "$bare"
  if [ "${2:-}" = github ]; then
    git -C "$repo" remote add origin https://github.com/s1-test/demo.git
    git -C "$repo" config "url.file://$bare.insteadOf" https://github.com/s1-test/demo.git
  else
    git -C "$repo" remote add origin "$bare"
  fi
  git -C "$repo" push -q --set-upstream origin main
  git -C "$repo" remote set-head origin main
}

gs_dirty() {
  printf 'pending change\n' >>"$(gs_repo "$1")/README.md"
}

gs_commit() {
  local repo
  repo="$(gs_repo "$1")"
  printf '%s\n' "$2" >>"$repo/NOTES.md"
  git -C "$repo" add NOTES.md
  git -C "$repo" commit -q -m "$2"
}

gs_branch() {
  git -C "$(gs_repo "$1")" switch -qc "$2"
}

gs_publish() {
  local repo
  repo="$(gs_repo "$1")"
  git -C "$repo" push -q --set-upstream origin "$(git -C "$repo" branch --show-current)"
}

gs_remote_commit() {
  local repo branch sha
  repo="$(gs_repo "$1")"
  branch="$(git -C "$repo" branch --show-current)"
  sha="$(git -C "$repo" commit-tree "origin/$branch^{tree}" -p "origin/$branch" -m "Remote change")"
  git -C "$repo" push -q origin "$sha:refs/heads/$branch"
  git -C "$repo" fetch -q origin
}

gs_conflict() {
  local repo
  repo="$(gs_repo "$1")"
  git -C "$repo" switch -qc incoming
  printf '# incoming title\n' >"$repo/README.md"
  git -C "$repo" commit -qam "Incoming title"
  git -C "$repo" switch -q main
  printf '# local title\n' >"$repo/README.md"
  git -C "$repo" commit -qam "Local title"
  git -C "$repo" merge -q incoming >/dev/null 2>&1 || true
}

seed_git_states() {
  local name
  seed gs-plain "State plain"

  seed gs-unborn "State unborn"
  git -C "$(gs_repo unborn)" init -q -b main

  for name in local-clean local-dirty local-untracked local-staged local-slow-hook detached-clean detached-dirty merge-conflict merge-resolved; do
    gs_seed "$name"
  done
  gs_dirty local-dirty
  gs_dirty local-slow-hook
  git -C "$(gs_repo local-slow-hook)" config core.hooksPath .git/hooks
  mkdir -p "$(gs_repo local-slow-hook)/.git/hooks"
  printf '#!/bin/sh\nsleep 3\n' >"$(gs_repo local-slow-hook)/.git/hooks/pre-commit"
  chmod +x "$(gs_repo local-slow-hook)/.git/hooks/pre-commit"
  printf 'scratch\n' >"$(gs_repo local-untracked)/scratch.txt"
  gs_dirty local-staged
  git -C "$(gs_repo local-staged)" add README.md
  git -C "$(gs_repo detached-clean)" switch -q --detach
  git -C "$(gs_repo detached-dirty)" switch -q --detach
  gs_dirty detached-dirty
  gs_conflict merge-conflict
  gs_conflict merge-resolved
  printf '# merged title\n' >"$(gs_repo merge-resolved)/README.md"
  git -C "$(gs_repo merge-resolved)" add README.md

  for name in main-synced main-dirty main-ahead main-behind main-diverged main-dirty-behind main-dirty-ahead \
    feat-new feat-ahead feat-dirty feat-pushed feat-behind; do
    gs_seed "$name"
    gs_remote "$name"
  done
  for name in gh-main-synced gh-main-dirty gh-main-ahead gh-feat-new gh-feat-ahead gh-feat-dirty gh-feat-pushed \
    gh-feat-pushed-ahead gh-feat-level gh-feat-behind gh-feat-diverged gh-pr-synced gh-pr-dirty gh-pr-ahead gh-pr-behind; do
    gs_seed "$name"
    gs_remote "$name" github
  done

  gs_dirty main-dirty
  gs_commit main-ahead "Local work"
  gs_remote_commit main-behind
  gs_remote_commit main-diverged
  gs_commit main-diverged "Local work"
  gs_remote_commit main-dirty-behind
  gs_dirty main-dirty-behind
  gs_commit main-dirty-ahead "Local work"
  gs_dirty main-dirty-ahead
  gs_dirty gh-main-dirty
  gs_commit gh-main-ahead "Local work"

  for name in feat-new feat-ahead feat-dirty feat-pushed feat-behind \
    gh-feat-new gh-feat-ahead gh-feat-dirty gh-feat-pushed gh-feat-pushed-ahead gh-feat-level gh-feat-behind gh-feat-diverged; do
    gs_branch "$name" topic/parser
  done
  for name in feat-ahead gh-feat-ahead; do
    gs_commit "$name" "Topic work"
  done
  for name in feat-dirty gh-feat-dirty; do
    gs_dirty "$name"
  done
  for name in feat-pushed feat-behind gh-feat-pushed gh-feat-pushed-ahead gh-feat-behind gh-feat-diverged; do
    gs_commit "$name" "Topic work"
    gs_publish "$name"
  done
  gs_publish gh-feat-level
  gs_commit gh-feat-pushed-ahead "More topic work"
  gs_remote_commit feat-behind
  gs_remote_commit gh-feat-behind
  gs_remote_commit gh-feat-diverged
  gs_commit gh-feat-diverged "More topic work"

  for name in gh-pr-synced gh-pr-dirty gh-pr-ahead gh-pr-behind; do
    gs_branch "$name" with-pr
    gs_commit "$name" "Proposed work"
    gs_publish "$name"
  done
  gs_dirty gh-pr-dirty
  gs_commit gh-pr-ahead "Follow-up work"
  gs_remote_commit gh-pr-behind
}
