#!/bin/sh
home=${0%/*}
case "$*" in
--version) echo 'grok 2.0.25' ;;
'agent stdio')
  read -r initialize
  method=grok.com
  [ -f "$home/signed-in" ] && method=cached_token
  printf '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[{"id":"%s"}],"_meta":{"agentVersion":"2.0.25"}}}\n' "$method"
  ;;
'login --device-auth')
  if [ ! -f "$home/unprompted" ]; then
    printf '\nTo sign in, open this URL in your browser:\n\n  https://accounts.x.ai/oauth2/device?user_code=G2RN-ZHSQ\n\nWaiting for authorization...\n' >&2
    read -r approved < "$home/callback"
  fi
  touch "$home/signed-in"
  [ ! -f "$home/crashes" ]
  ;;
*) exit 1 ;;
esac
