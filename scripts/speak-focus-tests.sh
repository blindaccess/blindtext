#!/bin/sh
# real test of `blindtext diagnostico hablar-foco`: headless gnome, a gtk4 app that moves focus,
# private pipewire with a null sink and the speaking command. Linux only.
#
# Usage: scripts/speak-focus-tests.sh [--eventos N] [--salida FILE] [--binario PATH]
# [--prefijo-atspi DIR] [--prefijo-pipewire DIR] [--cpu-ocioso SEGUNDOS] [--opciones "TEXT"]
# [--segundos N] [--teclear-ms MS] [--intervalo-ms MS] [--activar-cada-ms MS] [--aplicacion
# "COMMAND"] [--min-quantum CUADROS] --opciones passes those options as they are to `hablar-foco`
# (for example "--adelanto 0 --latencia 256 --latencia-base 48000"). The command's output goes to
# FILE (by default ./hablar-foco-salida.txt); pass it through `blindtext diagnostico latencia
# FILE` to see the percentiles. --aplicacion launches that command (with `sh -c`, within the
# deadline) instead of the test gtk4 app: it serves other toolkits, for example "python3
# scripts/test-application-gtk.py 3 20" (gtk3) or "QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1
# QT_QPA_PLATFORM=wayland exec designer6" (qt). --min-quantum (or BLINDTEXT_MIN_QUANTUM) changes
# `default.clock.min-quantum` of the test's private PipeWire, in a temporary copy of its
# configuration: on a VM PipeWire sets it to 1024 and `node.latency` cannot go below that. It never
# touches the system configuration or the prefix's. --segundos sets how long the app lasts (by
# default, just enough for the requested events), and --teclear-ms, if greater than zero, sends
# SIGUSR2 to the virtual keyboard that many milliseconds after activating the window: it types
# letters at 12 per second (see ECO_TECLAS in gnome-virtual-keyboard.py).
#
# steps: scripts/audio-null.sh starts pipewire with its null sink; inside, headless gnome-shell,
# blindtext hablar-foco, the stream link to the sink (there is no session manager) and the app from
# scripts/test-application-gtk.py. Everything is killed at the end.
#
# process CPU (ticks from /proc/PID/stat, utime plus stime): `cpu_serie:` is what is spent while the
# app moves focus, and with --cpu-ocioso `cpu_idle:` is what is spent in those seconds without focus
# changes. The two lines go to FILE.notas.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
events=20
output_result=
binary=
prefix_atspi=
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0
cpu_idle=0
interval_ms=${INTERVALO_MS:-500}
activate_each_ms=0
options_extra=
key_in_mark=
type_ms=0
seconds_app=
application_command=
min_quantum=${BLINDTEXT_MIN_QUANTUM:-}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --eventos) events=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --cpu-ocioso) cpu_idle=$2; shift 2 ;;
    --intervalo-ms) interval_ms=$2; shift 2 ;;
    --activar-cada-ms) activate_each_ms=$2; shift 2 ;;
    --opciones) options_extra=$2; shift 2 ;;
    --tecla-en-marca) key_in_mark=$2; shift 2 ;;
    --segundos) seconds_app=$2; shift 2 ;;
    --aplicacion) application_command=$2; shift 2 ;;
    --teclear-ms) type_ms=$2; shift 2 ;;
    --min-quantum) min_quantum=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
case "$events" in '' | *[!0-9]*) echo "error: --eventos needs an integer" >&2; exit 2 ;; esac
case "$cpu_idle" in '' | *[!0-9]*) echo "error: --cpu-ocioso needs an integer" >&2; exit 2 ;; esac
case "$interval_ms" in '' | *[!0-9]*) echo "error: --intervalo-ms needs an integer" >&2; exit 2 ;; esac
case "$activate_each_ms" in '' | *[!0-9]*) echo "error: --activar-cada-ms needs an integer" >&2; exit 2 ;; esac
case "$type_ms" in '' | *[!0-9]*) echo "error: --teclear-ms needs an integer" >&2; exit 2 ;; esac
case "$min_quantum" in '' | *[!0-9]*) [ -z "$min_quantum" ] || { echo "error: --min-quantum needs an integer" >&2; exit 2; } ;; esac
# `timeout 0` would never end, and an interval of zero has no events.
[ "$interval_ms" -gt 0 ] || { echo "error: --intervalo-ms needs at least 1" >&2; exit 2; }
case "$seconds_app" in *[1-9]* | '') ;; *) echo "error: --segundos needs at least 1" >&2; exit 2 ;; esac
case "$seconds_app" in '' | *[!0-9]*) [ -z "$seconds_app" ] || { echo "error: --segundos needs an integer" >&2; exit 2; } ;; esac
# A product that goes round gives a time of zero too. Nobody waits for more than this.
[ "$events" -le 100000 ] 2>/dev/null && [ "$interval_ms" -le 3600000 ] 2>/dev/null || {
  echo "error: --eventos goes up to 100000 and --intervalo-ms up to 3600000" >&2
  exit 2
}
[ -n "$binary" ] || binary="$directory_script/../target/debug/blindtext"
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }
[ -n "$output_result" ] || output_result=$PWD/hablar-foco-salida.txt
# A folder that is not there must not leave the name alone, which would be a file of the root.
output_folder=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd) || exit 2
output_absolute=$output_folder/$(basename -- "$output_result")
binary_folder=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd) || exit 2
binary_absolute=$binary_folder/$(basename -- "$binary")
# Opening an output empties it, so none can be the program under any name.
for file_item in "$output_absolute" "$output_absolute.notas" "$output_absolute.errores"; do
  [ ! "$file_item" -ef "$binary_absolute" ] || { echo "error: $file_item is the program" >&2; exit 2; }
done

if [ "$internal" -eq 0 ]; then
  [ -d "$prefix_pipewire/lib/spa-0.2" ] || { echo "error: the pipewire prefix $prefix_pipewire is missing" >&2; exit 2; }
  PATH="$prefix_pipewire/bin:$PATH"
  LD_LIBRARY_PATH="$prefix_pipewire/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$prefix_pipewire/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$prefix_pipewire/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$prefix_pipewire/share/pipewire"
  # Only a folder that this run makes is removed.
  config_temporary=
  trap '[ -z "$config_temporary" ] || rm -rf -- "$config_temporary"' 0
  trap 'exit 143' HUP INT TERM
  if [ -n "$min_quantum" ]; then
    config_temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-config-pw.XXXXXX") || exit 2
    cp -R "$prefix_pipewire/share/pipewire/." "$config_temporary/" || exit 2
    sed -i "s/default.clock.min-quantum = 1024/default.clock.min-quantum = $min_quantum/" "$config_temporary/pipewire.conf" || exit 2
    grep -q "default.clock.min-quantum = $min_quantum\$" "$config_temporary/pipewire.conf" || { echo "error: pipewire.conf has no min-quantum" >&2; exit 2; }
    PIPEWIRE_CONFIG_DIR=$config_temporary
  fi
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  if [ -n "$prefix_atspi" ]; then
    export LD_LIBRARY_PATH="$prefix_atspi/lib:$LD_LIBRARY_PATH"
    export XDG_DATA_DIRS="$prefix_atspi/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
  fi
  "$directory_script/audio-null.sh" -- "$0" --interno --eventos "$events" \
    --salida "$output_absolute" --binario "$binary_absolute" --cpu-ocioso "$cpu_idle" \
    --intervalo-ms "$interval_ms" --activar-cada-ms "$activate_each_ms" \
    --tecla-en-marca "$key_in_mark" --teclear-ms "$type_ms" \
    --segundos "$seconds_app" --aplicacion "$application_command" --opciones "$options_extra"
  exit "$?"
fi

# From here it runs inside the session bus and the PipeWire of audio-null.sh.
groups=
helpers=
# Start a helper that signals the keyboard, in a group of its own with whatever it waits for.
start_helper() { # PROGRAM ARGUMENT...
  setsid sh -c "$@" &
  helpers="$helpers $!"
}
# shellcheck disable=SC2329 # the trap calls it
clean_up() {
  trap '' HUP INT TERM
  # the helpers end before the keyboard, whose number may be of another process later
  for helper in $helpers; do
    /bin/kill -KILL -- "-$helper" "$helper" 2>/dev/null
    wait "$helper" 2>/dev/null
  done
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
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
: >"$output_result.notas" || exit 1
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>>"$output_result.notas"

setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
anticipated=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$anticipated" -lt 200 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell did not open wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 3

# headless gnome has no keyboard: without a virtual one no window receives focus.
setsid python3 "$directory_script/gnome-virtual-keyboard.py" >"$XDG_RUNTIME_DIR/teclado-virtual.log" 2>&1 &
keyboard=$!
groups="$groups $keyboard"
anticipated=0
until grep -q '^listo' "$XDG_RUNTIME_DIR/teclado-virtual.log" 2>/dev/null; do
  if ! kill -0 "$keyboard" 2>/dev/null || [ "$anticipated" -ge 400 ]; then
    echo "error: the virtual keyboard could not be opened" >&2
    cat "$XDG_RUNTIME_DIR/teclado-virtual.log" "$XDG_RUNTIME_DIR/gnome-shell.log" >&2
    exit 1
  fi
  sleep 0.1
  anticipated=$((anticipated + 1))
done

: >"$output_result"
# shellcheck disable=SC2086 # the extra options are split by words on purpose
setsid "$binary" diagnostico hablar-foco --eventos "$events" $options_extra >"$output_result" 2>"$output_result.errores" &
screen_reader=$!
groups="$groups $screen_reader"
anticipated=0
until grep -q '^listo:' "$output_result" 2>/dev/null; do
  # it may have been ready and ended since the last look
  kill -0 "$screen_reader" 2>/dev/null || grep -q '^listo:' "$output_result" || { echo "error: hablar-foco ended before it was ready" >&2; cat "$output_result.errores" >&2; exit 1; }
  [ "$anticipated" -lt 300 ] || { echo "error: hablar-foco was not ready in 30 seconds" >&2; exit 1; }
  sleep 0.1
  anticipated=$((anticipated + 1))
done
python3 "$directory_script/link-null-stream.py" "$screen_reader" >>"$output_result.notas" 2>&1 || {
  echo "error: the stream could not be linked to the null sink" >&2
  cat "$output_result.notas" >&2
  exit 1
}

# CPU ticks (user plus system) of the whole process, from /proc/PID/stat.
ticks_process() {
  awk '{ sub(/^.*\) /, ""); print $12 + $13 }' "/proc/$1/stat"
}

is_number() {
  case "$1" in "" | *[!0-9]*) return 1 ;; esac
}

if [ "$cpu_idle" -gt 0 ]; then
  sleep 2
  before=$(ticks_process "$screen_reader" 2>/dev/null)
  sleep "$cpu_idle"
  after=$(ticks_process "$screen_reader" 2>/dev/null)
  # the reader may end during the rest, and a missing reading is not a cost
  if is_number "$before" && is_number "$after" && [ "$after" -ge "$before" ]; then
    echo "cpu_ocioso: ticks=$((after - before)) segundos=$cpu_idle clk_tck=$(getconf CLK_TCK)" >>"$output_result.notas"
  else
    echo "cpu_ocioso: no measurement" >>"$output_result.notas"
  fi
fi

# the app moves focus once in each interval; it lasts just long enough for the requested events,
# unless the script requests another duration with --segundos.
INTERVALO_MS=$interval_ms
export INTERVALO_MS
seconds=${seconds_app:-$(( (events * interval_ms + 999) / 1000 + 8 ))}
running_command=$application_command
[ -n "$running_command" ] ||
  running_command="exec python3 \"$directory_script/test-application-gtk.py\" 4 $seconds"
# what timeout tells goes to its own file, because the application may run another timeout inside
setsid timeout -v -k 2 "$seconds" sh -c 'exec >"$1" 2>&1; eval "$2"' sh "$XDG_RUNTIME_DIR/gtk4.log" \
  "$running_command" 2>"$XDG_RUNTIME_DIR/timeout.log" &
application_layer=$!
start_series=$(date +%s.%N)
ticks_start=$(ticks_process "$screen_reader" 2>/dev/null)
# the command ends on its own after saying the requested events: a sampling keeps the last reading.
sampling="$XDG_RUNTIME_DIR/muestra.ticks"
rm -f -- "$sampling" "$sampling.nuevo"
(
  while kill -0 "$screen_reader" 2>/dev/null; do
    # the reader may end between the question and the reading, and then there is no sample
    ticks=$(ticks_process "$screen_reader" 2>/dev/null)
    [ -z "$ticks" ] || { echo "$ticks $(date +%s.%N)" >"$sampling.nuevo" && mv "$sampling.nuevo" "$sampling"; }
    sleep 0.25
  done
) &
sampler=$!
groups="$groups $application_layer"
# with the window already open, the virtual keyboard activates it if the compositor did not.
sleep 2
kill -USR1 "$keyboard" 2>/dev/null
# with --activar-cada-ms, Alt+Tab is repeated so there are window activations during the series.
if [ "$activate_each_ms" -gt 0 ]; then
  # shellcheck disable=SC2016 # the helper expands it
  start_helper 'while kill -0 "$1" 2>/dev/null; do
    sleep "$2"
    kill -USR1 "$1" 2>/dev/null
  done' activation "$keyboard" "$(LC_ALL=C awk -v ms="$activate_each_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
fi
# the key cutoff test sends a key when hablar-foco announces that its pause starts.
if [ -n "$key_in_mark" ]; then
  # shellcheck disable=SC2016 # the helper expands it
  start_helper 'rounds=0
  while [ "$rounds" -lt 300 ]; do
    if grep -q "^$2:" "$3" 2>/dev/null; then
      kill -USR1 "$1" 2>/dev/null
      break
    fi
    sleep 0.05
    rounds=$((rounds + 1))
  done' mark "$keyboard" "$key_in_mark" "$output_result.errores"
fi
# the echo measurement sends letters at 12 per second a while after activating the window.
if [ "$type_ms" -gt 0 ]; then
  # shellcheck disable=SC2016 # the helper expands it
  start_helper 'sleep "$2"
  kill -USR2 "$1" 2>/dev/null' typing "$keyboard" \
    "$(LC_ALL=C awk -v ms="$type_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
fi

# if the app ends before the requested events, an orderly close is requested (it prints the
# summary).
wait "$application_layer"
status_app=$?
sleep 2
kill -TERM "$screen_reader" 2>/dev/null
anticipated=0
while kill -0 "$screen_reader" 2>/dev/null && [ "$anticipated" -lt 150 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
if kill -0 "$screen_reader" 2>/dev/null; then
  echo "error: hablar-foco did not end when it was asked to" >&2
  /bin/kill -KILL -- "-$screen_reader" 2>/dev/null
  wait "$screen_reader"
  current_status=1
else
  wait "$screen_reader"
  current_status=$?
fi
wait "$sampler"
# An application without an end of its own finishes at the end of its time, which timeout tells. It may
# also end with that same number by itself.
[ "$status_app" -ne 124 ] || ! grep -q '^timeout: .*TERM' "$XDG_RUNTIME_DIR/timeout.log" || status_app=0
case "$status_app" in
  0) ;;
  *) echo "error: the application ended with status $status_app" >&2; [ "$current_status" -ne 0 ] || current_status=1 ;;
esac
# Only the test application with its own duration has time for every event.
needed=1
[ -n "$seconds_app$application_command" ] || needed=$events
focuses=$(sed -n 's/^hablar_foco_fin:.* focos=\([0-9][0-9]*\).*/\1/p' "$output_result" | tail -1)
[ "${focuses:-0}" -ge "$needed" ] || {
  echo "error: ${focuses:-0} focuses came and $needed were needed" >&2
  [ "$current_status" -ne 0 ] || current_status=1
}
if [ -z "$ticks_start" ] || [ ! -s "$sampling" ]; then
  echo "cpu_serie: no measurement" >>"$output_result.notas"
else
  echo "cpu_serie: ticks=$(LC_ALL=C awk -v start="$ticks_start" '{ print $1 - start }' "$sampling") segundos=$(LC_ALL=C awk -v start="$start_series" '{ printf "%.1f", $2 - start }' "$sampling") clk_tck=$(getconf CLK_TCK)" >>"$output_result.notas"
fi
for registration in gnome-shell gtk4; do
  if [ -s "$XDG_RUNTIME_DIR/$registration.log" ]; then
    echo "--- $registration.log (final)" >>"$output_result.notas"
    tail -8 "$XDG_RUNTIME_DIR/$registration.log" >>"$output_result.notas"
  fi
done
exit "$current_status"
