#!/bin/sh
# runs the ancestors scenario of the gtk4 app against the real reader (or the diagnostic) and leaves
# the sink audio, the time of each step and what the reader said. Linux only.
#
# usage: scripts/measure-ancestors.sh --salida PREFIX [--comando lector|hablar-foco]
#        [--binario PATH] [--espera-ms MS] [--prefijo-atspi DIR] [--prefijo-pipewire DIR]
#
# the app's script goes through: the first row of the «Opciones» group in window one, the second and
# third rows, opening and closing a dialog, moving to window two, focusing and checking the
# checkbox, going back to the already checked checkbox, and opening a window with nothing focusable.
# Each step records its monotonic time in PREFIX.pasos.
#
# files: PREFIX.pasos, .pcm (raw sink audio and its .inicio), .bloques, .tramos, .interno (output
# of the reader or diagnostic), .hilos and .notas.
#
# with --comando hablar-foco it runs the diagnostic with --eventos 300: its internal output has the
# `dicho` lines with the exact phrase of each cause, which is the measurement's textual reference.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
. "$directory_script/lib/session_processes.sh" || exit 2
output_result=
reader_command=lector
binary=
wait_interval_ms=1500
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --salida) output_result=$2; shift 2 ;;
    --comando) reader_command=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --espera-ms) wait_interval_ms=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
[ -n "$output_result" ] || { echo "error: --salida PREFIX is missing" >&2; exit 2; }
case "$reader_command" in lector | hablar-foco) ;; *) echo "error: --comando needs lector or hablar-foco" >&2; exit 2 ;; esac
if [ -z "$binary" ]; then
  binary="$directory_script/../target/release/blindtext"
fi
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }
binary=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary")
mkdir -p "$(dirname -- "$output_result")" || exit 2
output_result=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd)/$(basename -- "$output_result")

if [ "$internal" -eq 0 ]; then
  PATH="$prefix_pipewire/bin:$PATH"
  LD_LIBRARY_PATH="$prefix_pipewire/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$prefix_pipewire/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$prefix_pipewire/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$prefix_pipewire/share/pipewire"
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  export LD_LIBRARY_PATH="$prefix_atspi/lib:$LD_LIBRARY_PATH"
  export XDG_DATA_DIRS="$prefix_atspi/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
  exec "$directory_script/audio-null.sh" -- "$0" --interno --salida "$output_result" \
    --comando "$reader_command" --binario "$binary" --espera-ms "$wait_interval_ms" --prefijo-atspi "$prefix_atspi"
fi

# From here it runs inside the session bus and the PipeWire of audio-null.sh.
groups=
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

wait_file() { # wait_file ARCHIVO PATRON DECIMAS
  wait_period=0
  until grep -q "$2" "$1" 2>/dev/null; do
    [ "$wait_period" -lt "$3" ] || return 1
    sleep 0.1
    wait_period=$((wait_period + 1))
  done
}

export XDG_CURRENT_DESKTOP=GNOME GDK_BACKEND=wayland
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null

setsid wireplumber >"$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
groups="$groups $!"
wait_period=0
until pw-metadata -n default 2>/dev/null | grep -q 'default.audio.sink'; do
  [ "$wait_period" -lt 100 ] || { echo "error: wireplumber did not set the default sink" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done

setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
wait_period=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$wait_period" -lt 200 ]; do
  sleep 0.1
  wait_period=$((wait_period + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 6

# headless gnome has no keyboard: without a virtual one no window receives focus. The portal's
# RemoteDesktop session sometimes fails; it is retried with a new process.
stop_in_session pipewire-pulse
sleep 1
keyboard=""
attempt=1
while [ "$attempt" -le 4 ]; do
  rm -f "$XDG_RUNTIME_DIR/teclado-virtual.log"
  setsid python3 "$directory_script/gnome-virtual-keyboard.py" \
    >"$XDG_RUNTIME_DIR/teclado-virtual.log" 2>&1 &
  keyboard=$!
  groups="$groups $keyboard"
  if wait_file "$XDG_RUNTIME_DIR/teclado-virtual.log" '^listo' 300; then
    break
  fi
  end_child "$keyboard" 50
  keyboard=""
  sleep 1
  attempt=$((attempt + 1))
done
[ -n "$keyboard" ] || {
  echo "error: the virtual keyboard could not be opened" >&2
  cat "$XDG_RUNTIME_DIR/teclado-virtual.log" >&2
  exit 1
}

: >"$output_result.pasos"
setsid python3 "$directory_script/recording-sink.py" "$output_result.bloques" \
  --tramos "$output_result.tramos" --crudo "$output_result.pcm" --silencio-ms 1 --cierre-estricto \
  >"$XDG_RUNTIME_DIR/grabador.out" 2>"$XDG_RUNTIME_DIR/grabador.err" &
recorder=$!
groups="$groups $recorder"
wait_file "$XDG_RUNTIME_DIR/grabador.out" '^listo' 150 || {
  echo "error: the recorder got no audio from the sink" >&2
  cat "$XDG_RUNTIME_DIR/grabador.err" >&2
  exit 1
}

if [ "$reader_command" = hablar-foco ]; then
  setsid "$binary" diagnostico hablar-foco --eventos 300 >"$output_result.interno" 2>&1 &
else
  setsid "$binary" >"$output_result.interno" 2>&1 &
fi
screen_reader=$!
groups="$groups $screen_reader"
sleep "$(LC_ALL=C awk -v ms="$wait_interval_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
kill -0 "$screen_reader" 2>/dev/null || {
  echo "error: the reader ended before the application" >&2
  cat "$output_result.interno" >&2
  exit 1
}
for task in /proc/"$screen_reader"/task/*/comm; do
  cat "$task"
done | sort >"$output_result.hilos"

# the app runs the twenty-four second script; it is given some margin and terminated just in case.
PASO_ARCHIVO="$output_result.pasos" ESCENARIO=ancestros SIN_TEXTO=1 setsid \
  python3 "$directory_script/test-application-gtk.py" 4 30 >"$output_result.app.log" 2>&1 &
application_layer=$!
groups="$groups $application_layer"
# with the window already open, the virtual keyboard activates it if the compositor did not.
sleep 2
kill -USR1 "$keyboard" 2>/dev/null
wait_period=0
until grep -q ' fin$' "$output_result.pasos" 2>/dev/null; do
  [ "$wait_period" -lt 400 ] || { echo "error: the application did not finish the script" >&2; cat "$output_result.app.log" >&2; exit 1; }
  sleep 0.1
  wait_period=$((wait_period + 1))
done
failed=0
close_child "$application_layer" 100 "the application" || failed=1
sleep 1
close_child "$screen_reader" 100 "the reader" || failed=1
echo "$child_status" >"$output_result.estado"
close_recorder "$recorder" "$XDG_RUNTIME_DIR/grabador.err" || failed=1
[ "$failed" -eq 0 ] || exit 1

echo "done: steps in $output_result.pasos, audio in $output_result.pcm"
cat "$output_result.pasos"
