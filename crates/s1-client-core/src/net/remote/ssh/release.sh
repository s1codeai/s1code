if [ "$(cat "$state/launcher" 2>/dev/null || true)" != "$launcher" ]; then exit 0; fi
if [ -n "$1" ] && [ "$(cat "$root/environment-id" 2>/dev/null || true)" != "$1" ]; then exit 0; fi
pid="$(cat "$state/pid" 2>/dev/null || true)"
expected="$(cat "$state/identity" 2>/dev/null || true)"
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
fi
rm -f "$state/pid" "$state/launcher" "$state/identity"
exit 0
}
