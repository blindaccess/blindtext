#!/bin/sh
# opens niri as a nested compositor for development tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
usage: scripts/session-niri.sh [--ayuda]

opens niri in a nested window of the current wayland session.
It is not a headless compositor, and its shortcuts may be limited.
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

runtime_host=${XDG_RUNTIME_DIR:-}
display_host=${WAYLAND_DISPLAY:-}
[ -n "$runtime_host" ] || session_error "a nested niri needs XDG_RUNTIME_DIR of a host wayland session"
[ -n "$display_host" ] || session_error "a nested niri needs WAYLAND_DISPLAY of a host wayland session"
case "$display_host" in
  /*) socket_host=$display_host ;;
  */*) session_error "WAYLAND_DISPLAY has to be the name of a socket or an absolute path" ;;
  *) socket_host=$runtime_host/$display_host ;;
esac
[ -S "$socket_host" ] || session_error "the host wayland socket does not exist: $socket_host"
command -v ln >/dev/null 2>&1 || session_error "missing command: ln"

session_isolated_prepare niri
ln -s "$socket_host" "$XDG_RUNTIME_DIR/niri-anfitrion" || session_error "the host wayland socket could not be linked inside the isolated runtime"
export WAYLAND_DISPLAY=niri-anfitrion
export XDG_CURRENT_DESKTOP=niri
mkdir "$XDG_CONFIG_HOME/niri" || session_error "the isolated configuration of niri could not be created"
config_niri=$XDG_CONFIG_HOME/niri/pruebas.kdl
printf '%s\n' '// empty configuration, so that neither that of the user nor that of the system is loaded' > "$config_niri" || session_error "the isolated configuration of niri could not be created"
session_isolated_launch niri niri --config "$config_niri"
