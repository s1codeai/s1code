#!/bin/sh
if [ "$1" = acp ] && [ "$#" = 1 ]; then
  read -r initialize
  echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}'
  read -r new
  echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"fixture"}}'
  exit
fi
[ "$1 $2" = 'acp --login' ] || exit 1
echo 'https://accounts.google.com/o/oauth2/auth?state=fixture&response_type=code&redirect_uri=https%3A%2F%2Fantigravity.google%2Foauth-callback'
read -r code && [ "$code" = fixture-code ]
