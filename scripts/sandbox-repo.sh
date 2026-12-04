#!/usr/bin/env bash
set -euo pipefail

root="$(mktemp -d "${1:-${TMPDIR:-/tmp}}/s1sandbox.XXXXXX")"
root="$(cd "$root" && pwd -P)"
repo="$root/repo"
fixtures="$(cd "$(dirname "${BASH_SOURCE[0]}")/sandbox-project" && pwd -P)"
sandbox_git() {
  env -i PATH="$PATH" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null \
    git -c core.hooksPath=/dev/null -c user.name="S1 Fake Agent" \
    -c user.email=fake@example.invalid "$@"
}

sandbox_git init --quiet --bare --initial-branch=main --template= "$root/origin.git"
sandbox_git init --quiet --initial-branch=main --template= "$repo"
cp -R "$fixtures"/{.gitignore,Cargo.toml,README.md,app,docs,fixture,src,tests,tools} "$repo/"
printf 's1-fake-sandbox-v1\n' > "$repo/.s1-fake-sandbox"
printf 'Original text\n' > "$repo/fixture/modify.txt"
printf 'Delete this\n' > "$repo/fixture/delete.txt"
printf 'Rename this\n' > "$repo/fixture/before.txt"
sandbox_git -C "$repo" config core.hooksPath /dev/null
sandbox_git -C "$repo" config core.fsmonitor false
sandbox_git -C "$repo" add -- .
sandbox_git -C "$repo" commit --quiet -m "Initialize fake sandbox"
sandbox_git -C "$repo" branch alternate
sandbox_git -C "$repo" remote add origin "$root/origin.git"
sandbox_git -C "$repo" push --quiet origin main alternate
printf '%s\n' "$repo"
