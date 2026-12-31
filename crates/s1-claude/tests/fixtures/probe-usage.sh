#!/bin/sh
if [ "$1" = --version ]; then echo '2.1.346 (Claude Code)'; exit; fi
respond() {
  id=$(echo "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
  printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":%s}}\n' "$id" "$1"
}
read -r frame || exit 1
respond '{"account":{"apiProvider":"firstParty","subscriptionType":"Claude Ultra"},"models":[{"value":"opus"}]}'
read -r frame || exit 1
case "$frame" in
  *'"subtype":"get_settings"'*)
    if [ "$CUSTOM" = yes ]; then
      respond '{"effective":{"env":{"ANTHROPIC_BASE_URL":"https://gateway.example.invalid"}}}'
      exit
    fi
    respond '{"effective":{}}'
    read -r frame || exit 1 ;;
esac
case "$frame" in
  *'"subtype":"get_usage"'*) ;;
  *) exit 2 ;;
esac
case "$frame" in
  *'"skip_behaviors":true'*) ;;
  *) exit 2 ;;
esac
respond '{"rate_limits_available":true,"rate_limits":{"five_hour":null,"seven_day":{"utilization":5,"resets_at":"2026-12-19T16:59:59.926741+00:00"},"model_scoped":[{"display_name":"Fable","utilization":0,"resets_at":"2026-12-19T17:00:00Z"}]}}'
