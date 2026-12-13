#!/bin/sh
case "$*" in
  --version)
    case "$STATE" in
      old) echo 1.5.21 ;;
      quota) echo 1.5.22 ;;
      *) echo 1.5.30 ;;
    esac ;;
  "login --status")
    case "$STATE" in
      out) echo 'Not signed in.' >&2; exit 1 ;;
      old|quota) exit 1 ;;
      *) echo 'Signed in as test@example.invalid (Google OAuth).' ;;
    esac ;;
  models) printf 'gemini-4-neon-high\tGemini 4 Neon (High)\n' ;;
  "usage --json")
    [ -z "$STATE" ] || [ "$STATE" = quota ] || exit 1
    echo '{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.8,"reset_time":"2026-12-13T18:46:43Z"},{"id":"gemini-weekly","window":"weekly","remaining_fraction":0}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-5h","window":"5h","remaining_fraction":1,"reset_time":"1970-01-01T00:00:00Z"},{"id":"3p-weekly","window":"weekly","remaining_fraction":0.5}]}]}}}' ;;
  *) exit 2 ;;
esac
