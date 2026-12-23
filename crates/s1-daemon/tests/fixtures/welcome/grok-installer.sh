#!/bin/sh
[ "$1 $2" = '-fsSL https://x.ai/cli/unified/install.sh' ] || exit 1
cat <<'INSTALL'
mkdir -p "$HOME/.local/bin"
cp "$HOME/release" "$HOME/.local/bin/grok"
chmod +x "$HOME/.local/bin/grok"
INSTALL
