#!/usr/bin/env bash
set -euo pipefail

usage="usage: scripts/package-macos.sh [--with-fake] [--arch arm64|x86_64|universal] [--dmg]"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
flavor=production
name=s1code
arch="$(uname -m)"
dmg=false
daemon_args=(--no-default-features)
package_args=(--target macos)
while [[ $# -gt 0 ]]; do
  case "$1" in
    --with-fake)
      flavor=demo
      name="s1code Demo"
      daemon_args+=(--features fake-agent)
      package_args+=(--name "$name" --id dev.s1code.app.demo)
      ;;
    --arch) arch="${2:-}"; shift ;;
    --dmg) dmg=true ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  shift
done
case "$arch" in
  arm64) targets=(aarch64-apple-darwin); label=arm64 ;;
  x86_64) targets=(x86_64-apple-darwin); label=x64 ;;
  universal) targets=(aarch64-apple-darwin x86_64-apple-darwin); label=universal ;;
  *) echo "$usage" >&2; exit 2 ;;
esac
if [[ "$(uname -s)" != Darwin ]]; then
  echo "Run scripts/package-macos.sh on macOS" >&2
  exit 2
fi
if [[ "$flavor" == demo && "$dmg" == true ]]; then
  echo "The Fake driver never ships in a disk image" >&2
  exit 2
fi
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
identity="${S1_MACOS_SIGN_IDENTITY:--}"
sign_args=(--force --sign "$identity" --timestamp=none)
if [[ "$identity" != - ]]; then
  sign_args=(--force --sign "$identity" --timestamp --options runtime)
  package_args+=(--sign "$identity")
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
daemons=()
for target in "${targets[@]}"; do
  cargo build --locked --release -p s1-daemon --bin s1-daemon --target "$target" --target-dir "$build" "${daemon_args[@]}"
  daemons+=("$build/$target/release/s1-daemon")
done
lipo -create "${daemons[@]}" -output "$stage/s1-daemon"
CARGO_TARGET_DIR="$build" CARGO_PROFILE_RELEASE_LTO="${CARGO_PROFILE_RELEASE_LTO:-fat}" \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS="${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-1}" CARGO_PROFILE_RELEASE_STRIP=true \
  S1_MACOS_PACKAGE="$flavor" nsh package app --out "$stage" --arch "$arch" \
  --app-version "$version" --build "${S1_APP_BUILD:-1}" "${package_args[@]}"

bundle="$stage/$name.app"
daemon="$bundle/Contents/MacOS/s1-daemon"
install -m 755 "$stage/s1-daemon" "$daemon"
if [[ "$flavor" == production ]] && grep -aq S1_FAKE_AGENT_UPDATE_EXIT_CODE "$daemon"; then
  echo "the production daemon must not contain the Fake driver" >&2
  exit 1
fi
codesign "${sign_args[@]}" "$daemon"
codesign "${sign_args[@]}" --preserve-metadata=entitlements,flags "$bundle"
codesign --verify --deep --strict "$bundle"

if [[ -d "$out/$name.app" ]]; then
  mv "$out/$name.app" "$stage/previous.app"
fi
mv "$bundle" "$out/"
printf '%s\n' "$out/$name.app"
if [[ "$dmg" == true ]]; then
  "$root/scripts/package-dmg.sh" "$out/$name.app" "$out/s1code-macos-$label.dmg"
fi
