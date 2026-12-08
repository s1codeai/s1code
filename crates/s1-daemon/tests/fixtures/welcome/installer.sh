#!/bin/sh
[ "$1 $2" = '-fsSL https://claude.ai/install.sh' ] || exit 1
cat <<'INSTALL'
mkdir -p "$HOME/.local/bin"
printf '%s\n' '#!/bin/sh' 'echo "fixture 1.2.3"' > "$HOME/.local/bin/claude"
chmod +x "$HOME/.local/bin/claude"
INSTALL
