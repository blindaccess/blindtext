#!/bin/sh
# tests five monitor-availability failures on a private bus. Usage: missing-monitor-tests.sh
# --binario RUTA

set -u

error() {
  printf 'error: %s\n' "$1" >&2
  exit 2
}

[ "$(uname -s 2>/dev/null || true)" = Linux ] || error "esta prueba solo se ejecuta en linux"

binary=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario)
      [ "$#" -ge 2 ] || error "falta la ruta después de --binario"
      binary=$2
      shift 2
      ;;
    --ayuda | -h)
      sed -n '2,3p' "$0"
      exit 0
      ;;
    *) error "opción desconocida: $1" ;;
  esac
done

[ -n "$binary" ] || error "falta --binario RUTA"
[ -x "$binary" ] && [ -f "$binary" ] || error "el binario no existe o no es ejecutable: $binary"
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary") || error "no se pudo resolver el binario"

python=$(command -v python3 2>/dev/null || true)
[ -n "$python" ] || error "falta python3"
python=$(CDPATH='' cd -- "$(dirname -- "$python")" && pwd)/$(basename -- "$python") || error "no se pudo resolver python3"
command -v timeout >/dev/null 2>&1 || error "falta timeout"

script_dir=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || error "no se pudo resolver el directorio del script"
script_python=$script_dir/probe-monitor-missing.py
[ -f "$script_python" ] || error "falta probe-monitor-missing.py junto al lanzador"

lib_session=$script_dir/lib/session-isolated.sh
[ -r "$lib_session" ] || error "no se encontró scripts/lib/session-isolated.sh"
# shellcheck source=lib/session-isolated.sh
. "$lib_session"

session_isolated_prepare monitor-teclado
session_isolated_launch monitor-teclado timeout 40 "$python" "$script_python" --binario "$binary"
