#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 || ! -d "$1" ]]; then
  echo "usage: scripts/package-dmg.sh <app-bundle> <output.dmg>" >&2
  exit 2
fi
root="$(cd "$(dirname "$0")/.." && pwd)"
app="$(cd "$1" && pwd)"
out="$2"
art="$root/app/assets/installer"
tools="$root/target/macos/.dmgbuild"
if [[ ! -x "$tools/bin/dmgbuild" ]]; then
  python3 -m venv "$tools"
  "$tools/bin/pip" install --quiet --disable-pip-version-check dmgbuild==1.6.5
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
tiffutil -cathidpicheck "$art/background.png" "$art/background@2x.png" -out "$work/background.tiff" >/dev/null
icon="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIconFile' "$app/Contents/Info.plist")"
icon="$app/Contents/Resources/${icon%.icns}.icns"
rm -f "$out"
"$tools/bin/dmgbuild" -s "$root/scripts/dmg/settings.py" \
  -D app="$app" -D icon="$icon" -D background="$work/background.tiff" \
  "$(basename "$app" .app)" "$out"
hdiutil verify "$out" >/dev/null
printf '%s\n' "$out"
