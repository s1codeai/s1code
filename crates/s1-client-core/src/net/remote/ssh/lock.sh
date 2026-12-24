set -eu
{
launcher="$1"
shift
root="${S1_HOME:-$HOME/.s1code}"
state="$root/ssh"
kept="$root/runtime/s1-launcher"
say() { printf 's1-attach %s %s\n' "$1" "$2"; }
fail() { say error "$1"; exit 0; }
case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) fail platform ;;
esac
mkdir -p "$state"
chmod 700 "$state"
exec 9>>"$state/launch.lock"
if command -v flock >/dev/null 2>&1; then
  turn=0
  until flock -n 9; do
    turn=$((turn + 1))
    [ "$turn" -lt 1800 ] || fail lock
    sleep 0.2
  done
elif command -v perl >/dev/null 2>&1; then
  perl -e 'alarm 360; flock(STDOUT, 2) or die' >&9 || fail lock
else
  fail lock
fi

process() {
  LC_ALL=C ps -ww -p "$1" -o uid=,ruid=,state=,lstart=,command= 2>/dev/null && return
  [ -r "/proc/$1/stat" ] || return 1
  printf '%s %s %s\n' "$(awk '$1 == "Uid:" { print $3, $2 }' "/proc/$1/status")" \
    "$(sed 's/.*) //' "/proc/$1/stat" | awk '{ print $1, $20 }')" \
    "$(tr '\0' ' ' <"/proc/$1/cmdline" | sed 's/ $//')"
}

identity() {
  case "$1" in ""|0*|*[!0-9]*) return 1 ;; esac
  record="$(process "$1")" || return 1
  set -f
  set -- $record
  set +f
  [ "$1" = "$(id -u)" ] && [ "$2" = "$1" ] || return 1
  case "$3" in Z*) return 1 ;; esac
  case "$record" in
    *"s1-daemon --home $root serve" | *"s1-daemon --home $root serve --supervised" | \
      *"s1-launcher --home $root service-launcher")
      printf '%s\n' "${record#*"$3"}"
      ;;
    *) return 1 ;;
  esac
}

ours() {
  [ "$(cat "$state/launcher" 2>/dev/null || true)" = "$launcher" ]
}

each_daemon() {
  for daemon in "$@" "$root"/runtime/versions/*/s1-daemon "$kept" "$state"/versions/*/s1-daemon; do
    if [ -n "$daemon" ] && [ -x "$daemon" ] && reply="$(answer)"; then return 0; fi
  done
  return 1
}
