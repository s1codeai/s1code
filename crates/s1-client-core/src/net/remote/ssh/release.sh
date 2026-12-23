if [ "$(cat "$state/launcher" 2>/dev/null || true)" != "$launcher" ]; then say release borrowed; exit 0; fi
if [ -n "$1" ] && [ "$(cat "$root/environment-id" 2>/dev/null || true)" != "$1" ]; then fail stop; fi
pid="$(cat "$state/pid" 2>/dev/null || true)"
expected="$(cat "$state/identity" 2>/dev/null || true)"
case "$pid" in ""|0*|*[!0-9]*) fail stop ;; esac
ours() {
  [ -n "$expected" ] && [ "$(identity "$pid" || true)" = "$expected" ]
}
if ours; then
  kill "$pid" 2>/dev/null || ! ours || fail stop
  ticks=0
  while ours; do
    ticks=$((ticks+1))
    [ "$ticks" -lt 20 ] || fail stop
    sleep 0.1
  done
elif kill -0 "$pid" 2>/dev/null; then
  case "$(LC_ALL=C ps -p "$pid" -o state= 2>/dev/null || true)" in
    *Z*) ;;
    *) fail stop ;;
  esac
fi
rm -f "$state/pid" "$state/launcher" "$state/identity"
say release stopped
exit 0
}
