#!/usr/bin/env bash
set -euo pipefail

usage="usage: scripts/package-macos.sh [--with-fake] [--arch arm64|x86_64|universal] [--dmg] [--notarize] [--update-archive]"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
flavor=production
name=s1code
arch="$(uname -m)"
dmg=false
notarize=false
update_archive=false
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
    --notarize) notarize=true ;;
    --update-archive) update_archive=true ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
  shift
done
case "$arch" in
  arm64) targets=(aarch64-apple-darwin); label=arm64; platforms=(macos-aarch64) ;;
  x86_64) targets=(x86_64-apple-darwin); label=x64; platforms=(macos-x86_64) ;;
  universal) targets=(aarch64-apple-darwin x86_64-apple-darwin); label=universal; platforms=(macos-aarch64 macos-x86_64) ;;
  *) echo "$usage" >&2; exit 2 ;;
esac
if [[ "$(uname -s)" != Darwin ]]; then
  echo "Run scripts/package-macos.sh on macOS" >&2
  exit 2
fi
if [[ "$dmg" == true ]]; then
  update_archive=true
fi
if [[ "$flavor" == demo && "$update_archive" == true ]]; then
  echo "The Fake driver never ships in a disk image or updater archive" >&2
  exit 2
fi
if [[ "$notarize" == true && "$dmg" != true ]]; then
  echo "--notarize requires --dmg" >&2
  exit 2
fi
version="${S1_APP_VERSION:-${S1_DAEMON_VERSION:-$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)}}"
identity="${S1_MACOS_SIGN_IDENTITY:--}"
if [[ "$notarize" == true && "$identity" == - ]]; then
  found=()
  while IFS= read -r line; do
    [[ -n "$line" ]] && found+=("$line")
  done < <(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | awk '!seen[$0]++')
  if [[ "${#found[@]}" -eq 1 ]]; then
    identity="${found[0]}"
  fi
fi
if [[ "$notarize" == true && "$identity" == - ]]; then
  echo "--notarize requires S1_MACOS_SIGN_IDENTITY (or one Developer ID Application identity in Keychain)" >&2
  exit 2
fi
sign_args=(--force --sign "$identity" --timestamp=none)
package_args+=(--sign "$identity")
if [[ "$identity" != - ]]; then
  sign_args=(--force --sign "$identity" --timestamp --options runtime)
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
install -m 644 LICENSE "$bundle/Contents/Resources/LICENSE.txt"
install -m 644 THIRD_PARTY_NOTICES.md "$bundle/Contents/Resources/THIRD_PARTY_NOTICES.txt"
if [[ "$flavor" == demo ]]; then
  rm -f "$bundle/Contents/Resources/assets/nsh-updater.json"
  python3 - "$bundle/Contents" <<'PYTHON'
import json
import plistlib
import sys
from pathlib import Path

root = Path(sys.argv[1])
info = root / "Info.plist"
manifest = root / "Resources/nsh/app.json"
data = plistlib.loads(info.read_bytes())
app = json.loads(manifest.read_text(encoding="utf-8"))
data.pop("CFBundleURLTypes", None)
app.pop("schemes", None)
info.write_bytes(plistlib.dumps(data, sort_keys=False))
manifest.write_text(json.dumps(app, separators=(",", ":")), encoding="utf-8")
PYTHON
fi
if [[ "$flavor" == production ]] && grep -aq S1_FAKE_AGENT_UPDATE_EXIT_CODE "$daemon"; then
  echo "the production daemon must not contain the Fake driver" >&2
  exit 1
fi
if [[ "$flavor" == production ]]; then
  python3 scripts/check-release-endpoints.py "$bundle/Contents/MacOS/s1code" "$daemon"
fi
codesign "${sign_args[@]}" "$daemon"
codesign "${sign_args[@]}" --preserve-metadata=entitlements,flags "$bundle"
codesign --verify --deep --strict "$bundle"
if [[ "$identity" != - ]]; then
  daemon_sig="$(codesign -dvv "$daemon" 2>&1)"
  bundle_sig="$(codesign -dvv "$bundle" 2>&1)"
  [[ "$daemon_sig" == *"runtime)"* ]]
  [[ "$bundle_sig" == *"runtime)"* ]]
  [[ "$bundle_sig" != *"TeamIdentifier=not set"* ]]
fi

if [[ -d "$out/$name.app" ]]; then
  mv "$out/$name.app" "$stage/previous.app"
fi
mv "$bundle" "$out/"
printf '%s\n' "$out/$name.app"
if [[ "$dmg" == true ]]; then
  dmg_path="$out/s1code-macos-$label.dmg"
  "$root/scripts/package-dmg.sh" "$out/$name.app" "$dmg_path"
  if [[ "$identity" != - ]]; then
    codesign --force --sign "$identity" --timestamp "$dmg_path"
    codesign --verify --strict "$dmg_path"
  fi
  if [[ "$notarize" == true ]]; then
    if [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
      notary_auth=(--apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD")
    else
      notary_auth=(--keychain-profile "${S1_NOTARY_PROFILE:-s1code-notary}")
    fi
    notary_out="$stage/notary.json"
    if ! xcrun notarytool submit "$dmg_path" "${notary_auth[@]}" --wait --output-format json > "$notary_out"; then
      sub_id="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1])).get("id", ""))' "$notary_out" 2>/dev/null || true)"
      if [[ -n "$sub_id" ]]; then
        xcrun notarytool log "$sub_id" "${notary_auth[@]}" >&2 || true
      fi
      exit 1
    fi
    read -r sub_status sub_id < <(python3 -c 'import json, sys; d = json.load(open(sys.argv[1])); print(d.get("status", "unknown"), d.get("id", ""))' "$notary_out")
    if [[ "$sub_status" != "Accepted" ]]; then
      echo "notarization failed with status $sub_status ($sub_id)" >&2
      if [[ -n "$sub_id" ]]; then
        xcrun notarytool log "$sub_id" "${notary_auth[@]}" >&2 || true
      fi
      exit 1
    fi
    xcrun stapler staple "$dmg_path"
    xcrun stapler validate "$dmg_path"
    xcrun stapler staple "$out/$name.app"
    xcrun stapler validate "$out/$name.app"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg_path"
    if [[ "$arch" == "universal" || "$arch" == "$(uname -m)" ]]; then
      spctl --assess --type exec --verbose=2 "$out/$name.app"
    fi
  fi
fi
if [[ "$update_archive" == true ]]; then
  archive="$stage/s1code-$version-${platforms[0]}.tar.gz"
  COPYFILE_DISABLE=1 tar -czf "$archive" -C "$out" "$name.app"
  COPYFILE_DISABLE=1 tar -tf "$archive" > "$stage/archive-entries"
  if grep -E '(^|/)\._' "$stage/archive-entries"; then
    echo "The updater archive must not contain AppleDouble entries" >&2
    exit 1
  fi
  for platform in "${platforms[@]}"; do
    cp "$archive" "$out/s1code-$version-$platform.tar.gz"
    printf '%s\n' "$out/s1code-$version-$platform.tar.gz"
  done
fi
