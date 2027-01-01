#!/bin/sh
# installs or uninstalls the reader as a service of the user's graphical session. Linux only.
#
# usage: scripts/install-service.sh [--binario PATH] [--unidad PATH] [--recompilar]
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

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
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

# Sums of the files as this script left them. Without them nobody knows whose files they are: the
# installer of the package uses the same places.
installed_files="${XDG_STATE_HOME:-$HOME/.local/state}/blindtext/service-files"

# Tell whether the record is of both files, and the ones that are there are as it says. A removal that did not
# end may have left only one. A sum that cannot be read is not one.
are_ours() {
  # a pipe would hold whoever reads it
  [ -f "$installed_files" ] || return 1
  recorded=$(sed 's/^[0-9a-f]\{64\} [ *]//' "$installed_files" 2>/dev/null) || return 1
  [ "$recorded" = "$destination_binary
$destination_unit" ] || return 1
  for file_item in "$destination_binary" "$destination_unit"; do
    if [ -e "$file_item" ] || [ -L "$file_item" ]; then
      # a link is of somebody else, and a pipe would hold whoever reads it
      if [ -L "$file_item" ] || [ ! -f "$file_item" ]; then return 1; fi
      grep -F -- " $file_item" "$installed_files" | sha256sum --check --strict --status - 2>/dev/null || return 1
    fi
  done
}

if [ "$uninstall" -eq 1 ]; then
  if ! are_ours; then
    echo "error: estos archivos no los dejó este instalador, o cambiaron; no se borró nada" >&2
    echo "si instalaste el paquete, usá su desinstalar.sh" >&2
    exit 1
  fi
  # A reader that goes on running needs its files. Without its unit it was already stopped.
  if [ -e "$destination_unit" ] && ! administrator disable --now blindtext.service 2>/dev/null; then
    echo "error: no se pudo apagar el servicio; no se borró nada" >&2
    exit 1
  fi
  rm -f -- "$destination_unit" "$destination_binary"
  if [ -e "$destination_unit" ] || [ -e "$destination_binary" ]; then
    echo "error: el servicio quedó apagado, pero no se pudieron borrar sus archivos" >&2
    exit 1
  fi
  # the record stays until the end, so that the same order can be given again
  if ! administrator daemon-reload 2>/dev/null || ! rm -f -- "$installed_files"; then
    echo "error: los archivos se borraron, pero falta un paso; volvé a correrlo" >&2
    exit 1
  fi
  echo "listo: el servicio quedó desinstalado; los archivos de la cuenta se borraron"
  exit 0
fi

[ -f "$unit" ] || { echo "error: falta la unidad $unit" >&2; exit 2; }
if [ "$recompile" -eq 1 ]; then
  (cd "$root" && flock -o "$HOME/verificar.cerrojo" nice -n 19 cargo build --release -p startup_layer \
    --bin blindtext --locked) || { echo "error: falló la compilación" >&2; exit 1; }
fi
[ -f "$binary" ] && [ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo o usá --recompilar" >&2; exit 2; }

mkdir -p "$HOME/.local/bin" "$HOME/.config/systemd/user" "${installed_files%/*}" || exit 1
# Only files and links are backed up: the copy of a pipe would wait for who writes it.
for file_item in "$destination_binary" "$destination_unit" "$installed_files"; do
  if [ -e "$file_item" ] && [ ! -L "$file_item" ] && [ ! -f "$file_item" ]; then
    echo "error: $file_item no es un archivo común; no se cambió nada" >&2
    exit 1
  fi
done
# Both copies are ready before any file changes, and the ones from before stay until the end.
# The names are only of this run: a copy that another one could not put back is the only one that is left.
reserved=$(mktemp -d "$HOME/.local/bin/.blindtext-install.XXXXXXXXXX") || exit 1
suffix=${reserved##*.}
is_updating=0
is_loaded=0
is_kept=0

# Tell whether something has a name, also a link that leads nowhere.
is_there() {
  [ -e "$1" ] || [ -L "$1" ]
}

# Leave each file as it was before, or without it. A copy that cannot go back to its place stays.
restore_files() {
  is_updating=0
  for file_item in "$destination_binary" "$destination_unit" "$installed_files"; do
    if ! is_there "$file_item.old.$suffix"; then
      rm -f -- "$file_item" || is_kept=1
    elif ! mv -fT -- "$file_item.old.$suffix" "$file_item"; then
      is_kept=1
      echo "error: no se pudo devolver $file_item; el de antes quedó en $file_item.old.$suffix" >&2
    fi
  done
  if ! administrator daemon-reload 2>/dev/null && [ "$is_loaded" -eq 1 ]; then
    echo "error: $1; el gestor de la sesión no se recargó y sigue con la unidad nueva" >&2
    echo "antes de arrancar el lector, corré: systemctl --user daemon-reload" >&2
  elif [ "$is_kept" -eq 0 ]; then
    echo "error: $1; quedó lo que había antes" >&2
  else
    echo "error: $1; la vuelta atrás quedó a medias" >&2
  fi
}

# Whatever ends the script, an update that did not end goes back before the copies are removed.
clean_up() {
  trap '' HUP INT TERM
  rmdir -- "$reserved"
  [ "$is_updating" -eq 0 ] || restore_files "la actualización no terminó"
  rm -f -- "$destination_binary.new.$suffix" "$destination_unit.new.$suffix" "$installed_files.new.$suffix"
  [ "$is_kept" -eq 1 ] ||
    rm -f -- "$destination_binary.old.$suffix" "$destination_unit.old.$suffix" "$installed_files.old.$suffix"
}

# Go back at once. A signal in the middle would take the copies for already used.
give_up() {
  trap '' HUP INT TERM
  restore_files "$1"
  exit 1
}
trap clean_up EXIT
trap 'exit 143' HUP INT TERM
install -m 755 "$binary" "$destination_binary.new.$suffix" || exit 1
install -m 644 "$unit" "$destination_unit.new.$suffix" || exit 1
# Without its record the uninstaller would not know the files, so it is ready before them.
: >"$installed_files.new.$suffix" || exit 1
for file_item in "$destination_binary" "$destination_unit"; do
  sum=$(sha256sum <"$file_item.new.$suffix") || exit 1
  printf '%s  %s\n' "${sum%% *}" "$file_item" >>"$installed_files.new.$suffix" || exit 1
done
for file_item in "$destination_binary" "$destination_unit" "$installed_files"; do
  ! is_there "$file_item" || cp -P -p -- "$file_item" "$file_item.old.$suffix" || exit 1
done

is_updating=1
mv -fT -- "$destination_binary.new.$suffix" "$destination_binary" || give_up "no se pudo copiar el lector"
mv -fT -- "$destination_unit.new.$suffix" "$destination_unit" || give_up "no se pudo copiar la unidad"
mv -fT -- "$installed_files.new.$suffix" "$installed_files" || give_up "no se pudo anotar qué archivos se instalaron"
administrator daemon-reload || give_up "no hay gestor de sesión de systemd para el usuario"
is_loaded=1
administrator enable --now blindtext.service || give_up "el servicio no se pudo habilitar"
is_updating=0
echo "listo: blindtext.service habilitado y andando; el binario quedó en $destination_binary"
echo "para desinstalarlo: scripts/install-service.sh --desinstalar"
