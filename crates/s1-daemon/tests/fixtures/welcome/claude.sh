#!/bin/sh
case "$1 $2" in
  "auth login")
    case "$3" in --claudeai|--console|--sso) ;; *) exit 1 ;; esac
    if [ "$BROWSER" != true ]; then
      "$BROWSER" 'https://claude.com/cai/oauth/authorize?state=fixture'
      read -r callback < "$HOME/callback"
    else
      echo 'https://claude.ai/oauth/authorize?state=fixture'
      printf 'Paste code here if prompted > '
      read -r code && [ "$code" = fixture-code ] || exit 1
    fi
    touch "$HOME/connected"
    ;;
  "auth status")
    [ -f "$HOME/connected" ] && echo '{"loggedIn":true}'
    ;;
  *) exit 1 ;;
esac
