#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
flavor=production
name=s1code
daemon_args=(--no-default-features)
package_args=(--target macos)
case "${1:-}" in
  "") ;;
  --with-fake)
    flavor=demo
    name="s1code Demo"
    daemon_args+=(--features fake-agent)
    package_args+=(--name "$name" --id dev.s1code.app.demo)
    ;;
  *) echo "usage: scripts/package-macos.sh [--with-fake]" >&2; exit 2 ;;
esac
if [[ $# -gt 1 || "$(uname -s)" != Darwin ]]; then
  echo "Run scripts/package-macos.sh [--with-fake] on macOS" >&2
  exit 2
fi

out="$root/target/macos"
build="$out/$flavor"
mkdir -p "$out"
stage="$(mktemp -d "$out/.package.XXXXXX")"
cleanup() {
  if [[ -d "$stage/previous.app" && ! -e "$out/$name.app" ]]; then
    mv "$stage/previous.app" "$out/$name.app"
  fi
  rm -rf "$stage"
}
trap cleanup EXIT
cargo build --locked --release -p s1-daemon --bin s1-daemon --target-dir "$build" "${daemon_args[@]}"
CARGO_TARGET_DIR="$build" S1_MACOS_PACKAGE="$flavor" nsh package app --out "$stage" "${package_args[@]}"

bundle="$stage/$name.app"
daemon="$bundle/Contents/MacOS/s1-daemon"
install -m 755 "$build/release/s1-daemon" "$daemon"
CARGO_TARGET_DIR="$build" ./scripts/package-web.sh "$stage/site"
mv "$stage/site/s1code" "$bundle/Contents/Resources/web"
codesign --force --sign - "$daemon"
codesign --force --sign - --preserve-metadata=entitlements,flags "$bundle"
codesign --verify --deep --strict "$bundle"

if [[ -d "$out/$name.app" ]]; then
  mv "$out/$name.app" "$stage/previous.app"
fi
mv "$bundle" "$out/"
printf '%s\n' "$out/$name.app"
