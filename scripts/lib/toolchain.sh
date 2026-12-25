export PATH="${NSH_INSTALL_DIR:-$HOME/.nsh}/bin:$PATH"
host="$(rustc -vV | sed -n 's/^host: //p')"
export AR_wasm32_unknown_unknown="$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-ar"
if [ ! -x "$AR_wasm32_unknown_unknown" ]; then
  echo "llvm-ar is missing: rustup component add llvm-tools" >&2
  exit 1
fi
if ! rustup target list --installed | grep -qx wasm32-unknown-unknown; then
  echo "the wasm target is missing: rustup target add wasm32-unknown-unknown" >&2
  exit 1
fi
if ! command -v nsh >/dev/null; then
  echo "nsh is missing: install the version pinned in xtask/src/check_app.rs (see docs/DEVELOPMENT.md)" >&2
  exit 1
fi
export S1_NSH_REAL_CARGO="${CARGO:-cargo}"
web_patch="$(git hash-object --no-filters "$root"/scripts/lib/{nsh-web.patch,web-cargo.sh,web-runtime.mjs} "$root/app/ext/s1-native/Cargo.toml" | git hash-object --stdin)"
export CARGO_S1_WEB_PATCH="$web_patch"
if [ -z "${CI:-}" ]; then
  node "$root/scripts/lib/build-cache.mjs" configure
fi
