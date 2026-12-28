#!/bin/sh
# opens niri as a nested compositor for development tests.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh"

usage_text() {
  cat <<'EOF'
uso: scripts/session-niri.sh [--ayuda]

abre niri en una ventana anidada dentro de la sesión wayland actual.
no es un compositor headless y sus atajos pueden estar limitados.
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

runtime_host=${XDG_RUNTIME_DIR:-}
display_host=${WAYLAND_DISPLAY:-}
[ -n "$runtime_host" ] || session_error "niri anidado necesita XDG_RUNTIME_DIR de una sesión wayland anfitriona"
[ -n "$display_host" ] || session_error "niri anidado necesita WAYLAND_DISPLAY de una sesión wayland anfitriona"
case "$display_host" in
  /*) socket_host=$display_host ;;
  */*) session_error "WAYLAND_DISPLAY debe ser un nombre de socket o una ruta absoluta" ;;
  *) socket_host=$runtime_host/$display_host ;;
esac
[ -S "$socket_host" ] || session_error "no existe el socket wayland anfitrión: $socket_host"
command -v ln >/dev/null 2>&1 || session_error "falta el comando requerido: ln"

session_isolated_prepare niri
ln -s "$socket_host" "$XDG_RUNTIME_DIR/niri-anfitrion" || session_error "no se pudo enlazar el socket wayland anfitrión dentro del runtime aislado"
export WAYLAND_DISPLAY=niri-anfitrion
export XDG_CURRENT_DESKTOP=niri
mkdir "$XDG_CONFIG_HOME/niri" || session_error "no se pudo crear la configuración aislada de niri"
config_niri=$XDG_CONFIG_HOME/niri/pruebas.kdl
printf '%s\n' '// configuración vacía para no cargar la del usuario ni la del sistema' > "$config_niri" || session_error "no se pudo crear la configuración aislada de niri"
session_isolated_launch niri niri --config "$config_niri"
