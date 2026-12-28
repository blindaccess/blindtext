#!/bin/sh
# starts an isolated Wayland session of kwin for tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
uso: scripts/session-kwin.sh [--resolucion ANCHOxALTO] [--ayuda]

levanta kwin_wayland con backend virtual en un bus d-bus descartable.
la resolución predeterminada es 1024x768.
EOF
}

resolution=1024x768
while [ "$#" -gt 0 ]; do
  case "$1" in
    --resolucion)
      [ "$#" -ge 2 ] || session_error "falta la resolución después de --resolucion"
      resolution=$2
      shift 2
      ;;
    --ayuda | -h)
      usage_text
      exit 0
      ;;
    *) session_error "opción desconocida: $1" ;;
  esac
done

session_validate_resolution "$resolution"
width=${resolution%x*}
high=${resolution#*x}
session_isolated_prepare kwin
export XDG_CURRENT_DESKTOP=KDE
session_isolated_launch kwin kwin_wayland --virtual --width "$width" --height "$high"
