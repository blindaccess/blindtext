#!/bin/sh
# starts sway with the headless backend for tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
uso: scripts/session-sway.sh [--ayuda]

levanta sway con backend headless y un bus d-bus descartable.
sway crea una salida de respaldo de 800x600.
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --ayuda | -h)
      usage_text
      exit 0
      ;;
    *) session_error "opción desconocida: $1" ;;
  esac
done

session_isolated_prepare sway
export XDG_CURRENT_DESKTOP=sway
export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
session_isolated_launch sway sway --config /dev/null
