#!/bin/sh
set -eu

say() { printf '%s\n' "$*"; }
stop() {
  printf 's1code: %s\n' "$*" >&2
  exit 1
}

usage() {
  say "Usage: install.sh [--for EMAIL] [--version VERSION] [--uninstall]"
  say ""
  say "  --for EMAIL        add this machine to the S1 Connect account with this email"
  say "  --version VERSION  install this version instead of the latest"
  say "  --uninstall        stop s1code and remove it, keeping your chats"
}

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 2 --connect-timeout 15 --max-time 600 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -t 3 -T 30 -O "$2" "$1"
  else
    stop "install curl or wget first, then run this again."
  fi
}

digest() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1"
  else
    shasum -a 256 "$1"
  fi | awk '{ print $1 }'
}

answers() {
  [ -x "$launcher" ] && "$launcher" --home "$root" devices list >/dev/null 2>&1
}

download() {
  case "$(uname -s)" in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) stop "this installer is for Linux and macOS. On Windows, install the s1code app." ;;
  esac
  case "$(uname -m)" in
    aarch64 | arm64) arch=arm64 ;;
    x86_64 | amd64) arch=x64 ;;
    *) stop "there is no s1code build for $(uname -m) yet." ;;
  esac
  asset="s1-daemon-$os-$arch.tar.gz"
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  trap 'exit 1' HUP INT TERM
  say "Downloading s1code..."
  if ! fetch "$releases/$from/SHA256SUMS" "$work/sums" || ! fetch "$releases/$from/$asset" "$work/archive"; then
    stop "the download failed. Check that this machine can reach $releases, then run this again."
  fi
  expected="$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1; exit }' "$work/sums")"
  if [ -z "$expected" ] || [ "$(digest "$work/archive")" != "$expected" ]; then
    stop "the download is damaged. Run this again."
  fi
  tar -xzf "$work/archive" -C "$work"
  chmod 755 "$work/s1-daemon"
  daemon="$work/s1-daemon"
}

start() {
  say "Starting s1code..."
  mkdir -p "$root/logs"
  if ! "$daemon" --home "$root" service install >"$root/logs/service.log" 2>&1; then
    nohup "$daemon" --home "$root" service-launcher --detached >>"$root/logs/daemon.log" 2>&1 </dev/null &
    mkdir -p "$root/runtime"
    printf '%s\n' "$!" >"$root/runtime/install.pid"
    say "This system has no user services, so s1code stops when the machine restarts."
    say "Run this installer again after a restart."
  fi
  waited=0
  until answers; do
    waited=$((waited + 1))
    [ "$waited" -lt 150 ] || stop "s1code did not start. The reason is in $root/logs."
    sleep 0.2
  done
}

link_command() {
  mkdir -p "$HOME/.local/bin"
  if [ -L "$link" ] || [ ! -e "$link" ]; then ln -sf "$launcher" "$link"; fi
}

install_here() {
  if [ "$(uname -s)" = Darwin ] && [ -d "$applications/s1code.app" ]; then
    stop "the s1code app is already on this Mac. Open it instead."
  fi
  if [ "$from" != "$newest" ] && [ -x "$launcher" ]; then
    stop "s1code is already installed here. Update it from the s1code app, or run this with --uninstall first."
  fi
  if answers; then
    say "s1code is already running here."
  else
    daemon="$launcher"
    [ -x "$daemon" ] || download
    start
  fi
  link_command
  if [ -n "$account" ]; then
    say ""
    "$launcher" --home "$root" connect --for "$account"
    return
  fi
  say ""
  say "s1code is running. On your computer, open s1code, choose Add machine, then:"
  say "  SSH         enter this machine's address and your login"
  say "  S1 Connect  run here: $link connect --for you@example.com"
}

command_of() {
  ps -ww -p "$1" -o command= 2>/dev/null || tr '\0' ' ' 2>/dev/null <"/proc/$1/cmdline"
}

stop_started() {
  pid="$(cat "$1" 2>/dev/null || true)"
  case "$pid" in "" | 0* | *[!0-9]*) return ;; esac
  case "$(command_of "$pid" 2>/dev/null || true)" in
    *"s1-launcher --home $root service-launcher"* | *"s1-daemon --home $root serve"*) kill "$pid" ;;
    *) return ;;
  esac
  waited=0
  while kill -0 "$pid" 2>/dev/null; do
    waited=$((waited + 1))
    [ "$waited" -lt 150 ] || stop "s1code is still busy. Run this again in a moment."
    sleep 0.2
  done
}

uninstall_here() {
  [ -x "$launcher" ] || stop "s1code was not installed here with this installer."
  left="$("$launcher" --home "$root" connect unlink 2>/dev/null || true)"
  "$launcher" --home "$root" connect request cancel >/dev/null 2>&1 || true
  "$launcher" --home "$root" service uninstall >/dev/null 2>&1 || true
  stop_started "$root/runtime/install.pid"
  stop_started "$root/ssh/pid"
  ! answers || stop "s1code is still running. Stop it, then run this again."
  if [ -L "$link" ] && [ "$(readlink "$link")" = "$launcher" ]; then rm -f "$link"; fi
  rm -rf "$root/runtime" "$root/ssh"
  say "s1code is removed. Your chats stay in $root. Delete that folder to remove them too."
  case "$left" in
    *'"tunnel":"unlink_pending"'*) say "This machine stays in your S1 Connect account until you remove it in s1code on your computer." ;;
  esac
}

main() {
  releases="${S1CODE_RELEASES_URL:-https://github.com/s1codeai/s1code/releases}"
  applications="${S1CODE_APPLICATIONS:-/Applications}"
  root="${S1_HOME:-$HOME/.s1code}"
  launcher="$root/runtime/s1-launcher"
  link="$HOME/.local/bin/s1-daemon"
  newest="latest/download"
  from="$newest"
  account=""
  action=install_here
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --for)
        [ "$#" -gt 1 ] || stop "--for needs the email of your S1 Connect account."
        account="$2"
        shift 2
        ;;
      --version)
        [ "$#" -gt 1 ] || stop "--version needs a version, such as 0.1.4."
        from="download/v${2#v}"
        shift 2
        ;;
      --uninstall)
        action=uninstall_here
        shift
        ;;
      -h | --help)
        usage
        return
        ;;
      *)
        usage >&2
        exit 2
        ;;
    esac
  done
  "$action"
}

main "$@"
