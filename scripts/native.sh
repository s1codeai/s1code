#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 || ! $1 =~ ^[1-9][0-9]{0,4}$ ]] || (( $1 == 8790 || $1 > 65535 )); then
  echo "usage: scripts/native.sh <port> (1-65535, excluding 8790)" >&2
  exit 2
fi

source "$(dirname "$0")/lib/daemon.sh"
export S1_FAKE_AGENT=1
export S1_HOME="$work"
unset S1_SOCKET
socket="$work/run/daemon.sock"

cd "$root/app"
nsh run --port "$1"
