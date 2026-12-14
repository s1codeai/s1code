#!/usr/bin/env bash
set -euo pipefail
: "${S1_UPDATER_PUBLIC_KEY:?Configure S1_UPDATER_PUBLIC_KEY}"
jq --arg version "$VERSION" --argjson build "$GITHUB_RUN_NUMBER" \
  --arg repository "$GITHUB_REPOSITORY" --arg key "$S1_UPDATER_PUBLIC_KEY" \
  --arg root "${S1_NSHPKG_ROOT_PUBLIC_KEY:-}" '
    .version = $version | .build = $build |
    .updater //= ({github: $repository, source: "runtime", publicKey: $key} +
      (if $root == "" then {} else {packages: {source: "runtime", roots: [$root]}} end)) |
    if .updater.publicKey == $key then . else error("Updater public key differs from S1_UPDATER_PUBLIC_KEY") end
  ' app/nsh.json > app/nsh.json.tmp
mv app/nsh.json.tmp app/nsh.json
