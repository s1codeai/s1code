#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
box="$1"
case "$box" in
  "$here"/sandbox/*) ;;
  *) echo "refusing to reset $box" >&2; exit 1 ;;
esac
rm -rf "$box"
mkdir -p "$box"
cp -R "$here/sandbox-template/." "$box/"
cd "$box"
git init -q -b main
git -c user.name=sandbox -c user.email=sandbox@example.invalid add -A
git -c user.name=sandbox -c user.email=sandbox@example.invalid commit -q -m init
