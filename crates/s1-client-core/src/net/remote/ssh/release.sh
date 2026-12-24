expected="$1"
mode="$2"
key="$3"

forget_key() {
  keys="$HOME/.ssh/authorized_keys"
  grep -qxF "$key" "$keys" 2>/dev/null || return 0
  rest="$(grep -vxF "$key" "$keys" || true)"
  if [ -n "$rest" ]; then printf '%s\n' "$rest" >"$keys"; else : >"$keys"; fi
}

answer() {
  "$daemon" --home "$root" devices list 2>/dev/null
}

used_elsewhere() {
  each_daemon || return 1
  if printf '%s\n' "$reply" | cut -f 2 | grep -qx paired; then return 0; fi
  case "$("$daemon" --home "$root" connect status 2>/dev/null || true)" in
    "" | *'"tunnel":"unlinked"'*) return 1 ;;
    *) return 0 ;;
  esac
}

same_process() {
  [ -n "$identity" ] && [ "$(identity "$pid" || true)" = "$identity" ]
}

stop_process() {
  case "$pid" in "" | 0* | *[!0-9]*) fail stop ;; esac
  if same_process; then
    kill "$pid" 2>/dev/null || ! same_process || fail stop
    ticks=0
    while same_process; do
      ticks=$((ticks + 1))
      [ "$ticks" -lt 80 ] || fail stop
      sleep 0.1
    done
  elif kill -0 "$pid" 2>/dev/null; then
    case "$(LC_ALL=C ps -p "$pid" -o state= 2>/dev/null || true)" in
      *Z*) ;;
      *) fail stop ;;
    esac
  fi
}

[ -z "$key" ] || forget_key
if [ "$mode" = keep ]; then say release kept; exit 0; fi
if ! ours; then say release borrowed; exit 0; fi
if [ -n "$expected" ] && [ "$(cat "$root/environment-id" 2>/dev/null || true)" != "$expected" ]; then fail stop; fi
if used_elsewhere; then say release borrowed; exit 0; fi
pid="$(cat "$state/pid" 2>/dev/null || true)"
identity="$(cat "$state/identity" 2>/dev/null || true)"
if [ "$pid" = service ]; then
  "$kept" --home "$root" service uninstall >"$state/service.log" 2>&1 || fail stop
else
  stop_process
fi
rm -f "$state/pid" "$state/launcher" "$state/identity"
rm -rf "$state/versions" "$root/runtime"
say release stopped
exit 0
}
