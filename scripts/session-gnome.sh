#!/bin/sh
# starts an isolated Wayland session of gnome shell for tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
usage: scripts/session-gnome.sh [--resolucion WIDTHxHEIGHT] [--ayuda]

starts a headless gnome shell on a throwaway d-bus bus.
The default resolution of the virtual monitor is 1280x720.
EOF
}

resolution=1280x720
while [ "$#" -gt 0 ]; do
  case "$1" in
    --resolucion)
      [ "$#" -ge 2 ] || session_error "the resolution after --resolucion is missing"
      resolution=$2
      shift 2
      ;;
    --ayuda | -h)
      usage_text
      exit 0
      ;;
    *) session_error "unknown option: $1" ;;
  esac
done

session_validate_resolution "$resolution"
session_isolated_prepare gnome
export XDG_CURRENT_DESKTOP=GNOME
session_isolated_launch gnome gnome-shell --headless --wayland --virtual-monitor "$resolution"
