#!/bin/sh
# installs or uninstalls the reader as a service of the user's graphical session. Linux only.
#
# uso: scripts/install-service.sh [--binario RUTA] [--unidad RUTA] [--recompilar]
#        scripts/install-service.sh --desinstalar
#
# copies the binary to ~/.local/bin/blindtext and the unit to
# ~/.config/systemd/user/blindtext.service, reloads the session manager and leaves the service
# enabled and running. It touches nothing outside the user's account and asks for no password. With
# --recompilar it builds the release binary first.
#
# the unit carries `--compatibilidad orca`, which announces to applications the way Orca does. This
# script copies it again every time. To remove it, pass your own copy with --unidad, or run
# `systemctl --user edit blindtext.service` and set ExecStart= empty and then the new one.

set -u

directory_script=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH= cd -- "$directory_script/.." && pwd) || exit 2
binary="$root/target/release/blindtext"
unit="$root/project_data/systemd/blindtext.service"
uninstall=0
recompile=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) binary=$2; shift 2 ;;
    --unidad) unit=$2; shift 2 ;;
    --desinstalar) uninstall=1; shift ;;
    --recompilar) recompile=1; shift ;;
    --ayuda | -h) sed -n '2,14p' "$0"; exit 0 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
destination_binary="$HOME/.local/bin/blindtext"
destination_unit="$HOME/.config/systemd/user/blindtext.service"

# The session manager may be in the login's XDG_RUNTIME_DIR and not in this shell's.
administrator() {
  if XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" systemctl --user "$@" 2>/dev/null; then
    return 0
  fi
  XDG_RUNTIME_DIR="/run/user/$(id -u)" systemctl --user "$@"
}

if [ "$uninstall" -eq 1 ]; then
  # A reader that goes on running needs its files.
  if [ -e "$destination_unit" ] && ! administrator disable --now blindtext.service 2>/dev/null; then
    echo "error: no se pudo apagar el servicio; no se borró nada" >&2
    exit 1
  fi
  rm -f -- "$destination_unit" "$destination_binary"
  if [ -e "$destination_unit" ] || [ -e "$destination_binary" ]; then
    echo "error: el servicio quedó apagado, pero no se pudieron borrar sus archivos" >&2
    exit 1
  fi
  administrator daemon-reload 2>/dev/null || {
    echo "error: los archivos se borraron, pero el gestor de la sesión no se recargó" >&2
    exit 1
  }
  echo "listo: el servicio quedó desinstalado; los archivos de la cuenta se borraron"
  exit 0
fi

[ -f "$unit" ] || { echo "error: falta la unidad $unit" >&2; exit 2; }
if [ "$recompile" -eq 1 ]; then
  (cd "$root" && flock -o "$HOME/verificar.cerrojo" nice -n 19 cargo build --release -p startup_layer \
    --bin blindtext --locked) || { echo "error: falló la compilación" >&2; exit 1; }
fi
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo o usá --recompilar" >&2; exit 2; }

mkdir -p "$HOME/.local/bin" "$HOME/.config/systemd/user" || exit 1
install -m 755 "$binary" "$destination_binary" || exit 1
install -m 644 "$unit" "$destination_unit" || exit 1
administrator daemon-reload || { echo "error: no hay gestor de sesión de systemd para el usuario" >&2; exit 1; }
administrator enable --now blindtext.service || exit 1
echo "listo: blindtext.service habilitado y andando; el binario quedó en $destination_binary"
echo "para desinstalarlo: scripts/install-service.sh --desinstalar"
