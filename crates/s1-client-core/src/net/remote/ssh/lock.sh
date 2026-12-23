set -eu
{
launcher="$1"
shift
root="${S1_HOME:-$HOME/.s1code}"
state="$root/ssh"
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
  flock -w 360 9 || fail lock
elif command -v perl >/dev/null 2>&1; then
  perl -e 'alarm 360; flock(STDOUT, 2) or die' >&9 || fail lock
else
  fail lock
fi

identity() {
  case "$1" in ""|0*|*[!0-9]*) return 1 ;; esac
  record="$(LC_ALL=C ps -ww -p "$1" -o uid=,ruid=,state=,lstart=,command= 2>/dev/null)" || return 1
  set -f
  set -- $record
  set +f
  [ "$1" = "$(id -u)" ] && [ "$2" = "$1" ] || return 1
  case "$3" in Z*) return 1 ;; esac
  case "$record" in
    *"s1-daemon --home $root serve") printf '%s\n' "${record#*"$3"}" ;;
    *) return 1 ;;
  esac
}
