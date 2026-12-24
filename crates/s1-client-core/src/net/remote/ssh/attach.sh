version="$1"
releases="$2"
applications="$3"
purpose="$4"
key="$5"
installed="$state/versions/$version/s1-daemon"
work=""
trap '[ -z "$work" ] || rm -rf "$work"' EXIT
trap 'exit 1' HUP INT PIPE TERM
say step check

first_runnable() {
  for candidate in "$@"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then
      printf '%s\n' "$candidate"
      return
    fi
  done
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --max-time 240 --retry 1 --connect-timeout 15 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -t 2 -T 30 -O "$2" "$1"
  else
    fail downloader
  fi
}

digest() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1"
  else
    shasum -a 256 "$1"
  fi | awk '{ print $1 }'
}

released_for_this_machine() {
  case "$(uname -m)" in
    aarch64 | arm64) arch=arm64 ;;
    x86_64 | amd64) arch=x64 ;;
    *) fail platform ;;
  esac
  asset="s1-daemon-$os-$arch.tar.gz"
}

install_daemon() {
  say step install
  mkdir -p "$state/versions"
  chmod 700 "$state"
  work="$(mktemp -d "$state/versions/.new.XXXXXX")"
  if ! fetch "$1/SHA256SUMS" "$work/sums"; then
    rm -rf "$work"
    work=""
    return 1
  fi
  fetch "$1/$asset" "$work/archive" || fail download
  expected="$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1; exit }' "$work/sums")"
  [ -n "$expected" ] && [ "$(digest "$work/archive")" = "$expected" ] || fail checksum
  tar -xzf "$work/archive" -C "$work" || fail download
  rm -f "$work/archive" "$work/sums"
  chmod 755 "$work/s1-daemon"
  daemon="$state/versions/$2/s1-daemon"
  if [ ! -x "$daemon" ]; then
    rm -rf "$state/versions/$2"
    mv "$work" "$state/versions/$2"
    work=""
  fi
}

answer() {
  case "$purpose" in
    pair)
      "$daemon" --home "$root" pair --owner 2>/dev/null ||
        "$daemon" --home "$root" pair 2>/dev/null
      ;;
    *) "$daemon" --home "$root" devices list >/dev/null 2>&1 ;;
  esac
}

running() {
  each_daemon "$bundled" "$onpath" "$installed"
}

try_launch_lock() {
  if command -v flock >/dev/null 2>&1; then
    flock -n 0
  else
    perl -e 'flock(STDIN, 6) or exit 1'
  fi
}

can_launch() {
  for file in "$root/runtime/@service-lock@" "$root/@daemon-lock@"; do
    [ ! -f "$file" ] || try_launch_lock <"$file" || return 1
  done
  try_launch_lock <&8
}

resume_daemon() {
  exec 8>>"$root/@client-lock@"
  existing="$(cat "$state/pid" 2>/dev/null || true)"
  saved="$(cat "$state/identity" 2>/dev/null || true)"
  tries=0
  deadline=$(($(date +%s) + 60))
  while { [ -n "$saved" ] && [ "$(identity "$existing" || true)" = "$saved" ]; } || ! can_launch; do
    if running; then return 0; fi
    tries=$((tries + 1))
    [ "$tries" -lt 300 ] && [ "$(date +%s)" -lt "$deadline" ] || fail start
    sleep 0.2
  done
  return 1
}

launch() {
  if [ -n "$bundled" ]; then
    set -- serve --supervised
  elif "$daemon" --home "$root" service install 8>&- 9>&- >"$state/service.log" 2>&1; then
    pid=service
    return
  elif "$daemon" service-launcher --help 2>/dev/null | grep -q -e --detached; then
    set -- service-launcher --detached
  else
    set -- serve
  fi
  mkdir -p "$root/logs"
  nohup "$daemon" --home "$root" "$@" 8>&- 9>&- >>"$root/logs/daemon.log" 2>&1 </dev/null &
  pid=$!
}

started() {
  if [ "$pid" = service ]; then
    printf 'service\n' >"$state/identity"
  elif process="$(identity "$pid")"; then
    printf '%s\n' "$process" >"$state/identity"
  else
    return 0
  fi
  printf '%s\n' "$pid" >"$state/pid"
  printf '%s\n' "$launcher" >"$state/launcher"
}

start_daemon() {
  say step start
  owned=""
  if [ ! -e "$kept" ] || ours; then owned=yes; fi
  rm -f "$state/legacy-listener" "$state/pid" "$state/identity"
  launch
  waited=0
  while [ "$waited" -lt 300 ]; do
    if running; then
      [ -z "$owned" ] || started
      return
    fi
    [ "$pid" = service ] || kill -0 "$pid" 2>/dev/null || fail start
    waited=$((waited + 1))
    sleep 0.2
  done
  fail start
}

keep_key() {
  keys="$HOME/.ssh/authorized_keys"
  mkdir -p "$HOME/.ssh" && chmod 700 "$HOME/.ssh" || return 0
  if ! grep -qxF "$key" "$keys" 2>/dev/null; then
    (
      umask 077
      if [ -s "$keys" ] && [ -n "$(tail -c 1 "$keys")" ]; then echo >>"$keys"; fi
      printf '%s\n' "$key" >>"$keys"
    ) || return 0
    chmod 600 "$keys"
  fi
  say key saved
}

bundled="$(first_runnable "$applications/s1code.app/Contents/MacOS/s1-daemon" \
  "$HOME/Applications/s1code.app/Contents/MacOS/s1-daemon")"
onpath="$(command -v s1-daemon || true)"
if ! running; then
  daemon="$(first_runnable "$bundled" "$kept" "$onpath" "$installed")"
  if [ -z "$daemon" ]; then
    released_for_this_machine
    install_daemon "$releases/download/v$version" "$version" ||
      daemon="$(first_runnable "$state"/versions/*/s1-daemon)"
    [ -n "$daemon" ] || install_daemon "$releases/latest/download" latest || fail download
  fi
  resume_daemon || start_daemon
fi
[ -z "$key" ] || keep_key
listener="$(cat "$root/remote-listener" 2>/dev/null || true)"
if [ -z "$listener" ]; then
  if [ "$purpose" = pair ]; then
    printf '%s\n' "$reply" | sed -n 's|^Origin: http://\([^/]*\).*|\1|p' >"$state/legacy-listener"
  fi
  listener="$(cat "$state/legacy-listener" 2>/dev/null || true)"
fi
if [ -n "$listener" ]; then
  say listener "$listener"
else
  say port "$(cat "$root/remote-port" 2>/dev/null || true)"
fi
say environment "$(cat "$root/environment-id" 2>/dev/null || true)"
[ "$purpose" != pair ] || say code "$(printf '%s\n' "$reply" | sed -n 's/^Token: //p')"
exit 0
}
