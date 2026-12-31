#!/bin/sh
# Real test of `blindtext diagnostico eventos` against a headless GNOME session on Wayland. Linux
# only. It brings everything up on a throwaway session bus, with a deadline, and kills it on exit.
#
# Usage: scripts/atspi-event-tests.sh [--segundos N] [--salida ARCHIVO] [--binario RUTA]
# [--prefijo-atspi DIR]. With --reregistrar N, blindtext re-registers the events N seconds after
# starting. With --preactivar it turns on gsettings toolkit-accessibility in the throwaway session
# before gnome-shell. With --opcion-toolkit it preactivates nothing: blindtext writes
# toolkit-accessibility itself (--activar-toolkit, f04.005). With --prefijo-atspi it uses the AT-SPI
# installed there (lib and share) instead of the system's.
#
# Steps: dbus-run-session, headless gnome-shell, blindtext diagnostico eventos, a GTK4 application
# and a GTK3 one from scripts/test-application-gtk.py. No DISPLAY.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session-isolated.sh" || exit 2
seconds=15
output_result=
binary=
name_prefix=
preactivate=0
option_toolkit=0
reregister=
internal=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --segundos) seconds=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --prefijo-atspi) name_prefix=$2; shift 2 ;;
    --reregistrar) reregister=$2; shift 2 ;;
    --preactivar) preactivate=1; shift ;;
    --opcion-toolkit) option_toolkit=1; shift ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,11p' "$0"; exit 0 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
case "$seconds" in '' | *[!0-9]*) echo "error: --segundos pide un entero" >&2; exit 2 ;; esac
[ -n "$binary" ] || binary="$directory_script/../target/debug/blindtext"
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }

if [ "$internal" -eq 0 ]; then
  # The folder of the session is removed at the end, so the output is not there.
  [ -n "$output_result" ] || output_result="$PWD/eventos-atspi-salida.txt"
  # without its folder the name would be one of the root
  output_folder=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd) || exit 2
  output_absolute="$output_folder/$(basename -- "$output_result")"
  binary_folder=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd) || exit 2
  binary_absolute="$binary_folder/$(basename -- "$binary")"
  for written in "$output_absolute" "$output_absolute.notas"; do
    session_output_apart "$written" "$binary_absolute" "$0" "$directory_script/test-application-gtk.py" \
      "$directory_script/lib/session-isolated.sh"
  done
  session_output_apart "$output_absolute.notas" "$output_absolute"
  base=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-atspi.XXXXXXXX") || exit 2
  chmod 700 "$base"
  mkdir "$base/runtime" && chmod 700 "$base/runtime"
  # The notes are only the ones of this run.
  : >"$output_absolute.notas" || exit 2
  if [ -n "$name_prefix" ]; then
    export LD_LIBRARY_PATH="$name_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export XDG_DATA_DIRS="$name_prefix/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
  fi
  # dconf-service is activated by the bus and inherits this environment: without XDG_CONFIG_HOME
  # here, gsettings would write to the user's real dconf (fixed 2026-11-06).
  # An option goes only when it is asked for.
  set --
  [ "$preactivate" -ne 1 ] || set -- "$@" --preactivar
  [ "$option_toolkit" -ne 1 ] || set -- "$@" --opcion-toolkit
  [ -z "$reregister" ] || set -- "$@" --reregistrar "$reregister"
  env -u DISPLAY -u AT_SPI_BUS_ADDRESS XDG_RUNTIME_DIR="$base/runtime" XDG_CONFIG_HOME="$base/runtime/config" \
    XDG_CACHE_HOME="$base/runtime/cache" GSETTINGS_BACKEND=dconf \
    timeout $((seconds + 60)) dbus-run-session -- "$0" --interno --segundos "$seconds" \
    --salida "$output_absolute" --binario "$binary_absolute" "$@"
  current_status=$?
  rm -rf "$base"
  echo "salida guardada en $output_absolute (código $current_status)"
  exit "$current_status"
fi

# From here it runs inside dbus-run-session.
groups=
# shellcheck disable=SC2329 # the trap calls it
clean_up() {
  trap '' HUP INT TERM
  for object_group in $groups; do
    /bin/kill -TERM -- "-$object_group" 2>/dev/null
  done
  sleep 1
  for object_group in $groups; do
    /bin/kill -KILL -- "-$object_group" 2>/dev/null
  done
}
trap clean_up 0
trap 'exit 143' HUP INT TERM

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
# The configuration (dconf) stays inside the throwaway session: it does not touch the user's.
mkdir -p "$XDG_RUNTIME_DIR/config" "$XDG_RUNTIME_DIR/cache" "$XDG_RUNTIME_DIR/data"
export XDG_CONFIG_HOME="$XDG_RUNTIME_DIR/config" XDG_CACHE_HOME="$XDG_RUNTIME_DIR/cache"
unset DISPLAY
if [ "$preactivate" -eq 1 ]; then
  gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>>"$XDG_RUNTIME_DIR/gsettings.log"
fi

setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"

anticipated=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$anticipated" -lt 200 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell no abrió wayland-0" >&2; tail -5 "$XDG_RUNTIME_DIR/gnome-shell.log" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 3
{
  echo "--- at-spi en uso"
  pgrep -a -f 'at-spi' | while read -r pid remainder; do
    echo "$remainder -> $(readlink "/proc/$pid/exe" 2>/dev/null)"
  done
} >>"$output_result.notas"

# An option goes only when it is asked for.
set --
[ "$option_toolkit" -ne 1 ] || set -- "$@" --activar-toolkit
setsid timeout $((seconds + 10)) "$binary" diagnostico eventos --segundos "$seconds" ${reregister:+--reregistrar "$reregister"} "$@" >"$output_result" 2>&1 &
diagnostics=$!
groups="$groups $diagnostics"
sleep 3

setsid timeout $((seconds - 4)) python3 "$directory_script/test-application-gtk.py" 4 $(((seconds - 5) / 2)) >"$XDG_RUNTIME_DIR/gtk4.log" 2>&1 &
groups="$groups $!"
sleep 2
setsid timeout $((seconds - 6)) python3 "$directory_script/test-application-gtk.py" 3 $(((seconds - 7) / 2)) >"$XDG_RUNTIME_DIR/gtk3.log" 2>&1 &
groups="$groups $!"

wait "$diagnostics"
current_status=$?
for registration in gnome-shell gtk4 gtk3; do
  if [ -s "$XDG_RUNTIME_DIR/$registration.log" ]; then
    echo "--- $registration.log (final)" >>"$output_result.notas"
    tail -8 "$XDG_RUNTIME_DIR/$registration.log" >>"$output_result.notas"
  fi
done
exit "$current_status"
