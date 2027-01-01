#!/bin/sh
# starts sway with the headless backend for tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
usage: scripts/session-sway.sh [--ayuda]

starts sway with a headless backend and a throwaway d-bus bus.
sway creates a fallback output of 800x600.
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --ayuda | -h)
      usage_text
      exit 0
      ;;
    *) session_error "unknown option: $1" ;;
  esac
done

session_isolated_prepare sway
export XDG_CURRENT_DESKTOP=sway
export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
session_isolated_launch sway sway --config /dev/null
