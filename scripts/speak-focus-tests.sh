#!/bin/sh
# real test of `blindtext diagnostico hablar-foco`: headless gnome, a gtk4 app that moves focus,
# private pipewire with a null sink and the speaking command. Linux only.
#
# Usage: scripts/speak-focus-tests.sh [--eventos N] [--salida ARCHIVO] [--binario RUTA]
# [--prefijo-atspi DIR] [--prefijo-pipewire DIR] [--cpu-ocioso SEGUNDOS] [--opciones "TEXTO"]
# [--segundos N] [--teclear-ms MS] [--intervalo-ms MS] [--activar-cada-ms MS] [--aplicacion
# "COMANDO"] [--min-quantum CUADROS] --opciones passes those options as they are to `hablar-foco`
# (for example "--adelanto 0 --latencia 256 --latencia-base 48000"). The command's output goes to
# ARCHIVO (by default ./hablar-foco-salida.txt); pass it through `blindtext diagnostico latencia
# ARCHIVO` to see the percentiles. --aplicacion launches that command (with `sh -c`, within the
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
# changes. The two lines go to ARCHIVO.notas.

set -u

directory_script=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 2
events=20
output_result=
binary=
prefix_atspi=
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0
cpu_idle=0
interval_ms=500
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
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
case "$events" in '' | *[!0-9]*) echo "error: --eventos pide un entero" >&2; exit 2 ;; esac
case "$cpu_idle" in '' | *[!0-9]*) echo "error: --cpu-ocioso pide un entero" >&2; exit 2 ;; esac
case "$interval_ms" in '' | *[!0-9]*) echo "error: --intervalo-ms pide un entero" >&2; exit 2 ;; esac
case "$activate_each_ms" in '' | *[!0-9]*) echo "error: --activar-cada-ms pide un entero" >&2; exit 2 ;; esac
case "$type_ms" in '' | *[!0-9]*) echo "error: --teclear-ms pide un entero" >&2; exit 2 ;; esac
case "$min_quantum" in '' | *[!0-9]*) [ -z "$min_quantum" ] || { echo "error: --min-quantum pide un entero" >&2; exit 2; } ;; esac
case "$seconds_app" in '' | *[!0-9]*) [ -z "$seconds_app" ] || { echo "error: --segundos pide un entero" >&2; exit 2; } ;; esac
[ -n "$binary" ] || binary="$directory_script/../target/debug/blindtext"
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }
[ -n "$output_result" ] || output_result=$PWD/hablar-foco-salida.txt
output_absolute=$(CDPATH= cd -- "$(dirname -- "$output_result")" && pwd)/$(basename -- "$output_result")
binary_absolute=$(CDPATH= cd -- "$(dirname -- "$binary")" && pwd)/$(basename -- "$binary")

if [ "$internal" -eq 0 ]; then
  [ -d "$prefix_pipewire/lib/spa-0.2" ] || { echo "error: falta el prefijo de pipewire $prefix_pipewire" >&2; exit 2; }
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
    grep -q "default.clock.min-quantum = $min_quantum\$" "$config_temporary/pipewire.conf" || { echo "error: no se encontró min-quantum en pipewire.conf" >&2; exit 2; }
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
unset DISPLAY
mkdir -p "$XDG_RUNTIME_DIR/gtk"
gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>>"$output_result.notas"

setsid gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x720 >"$XDG_RUNTIME_DIR/gnome-shell.log" 2>&1 &
groups="$groups $!"
anticipated=0
while [ ! -S "$XDG_RUNTIME_DIR/wayland-0" ] && [ "$anticipated" -lt 200 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
[ -S "$XDG_RUNTIME_DIR/wayland-0" ] || { echo "error: gnome-shell no abrió wayland-0" >&2; exit 1; }
export WAYLAND_DISPLAY=wayland-0
sleep 3

# headless gnome has no keyboard: without a virtual one no window receives focus.
setsid python3 "$directory_script/gnome-virtual-keyboard.py" >"$XDG_RUNTIME_DIR/teclado-virtual.log" 2>&1 &
keyboard=$!
groups="$groups $keyboard"
anticipated=0
until grep -q '^listo' "$XDG_RUNTIME_DIR/teclado-virtual.log" 2>/dev/null; do
  if ! kill -0 "$keyboard" 2>/dev/null || [ "$anticipated" -ge 400 ]; then
    echo "error: no se pudo abrir el teclado virtual" >&2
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
  kill -0 "$screen_reader" 2>/dev/null || { echo "error: hablar-foco terminó antes de estar listo" >&2; cat "$output_result.errores" >&2; exit 1; }
  [ "$anticipated" -lt 300 ] || { echo "error: hablar-foco no estuvo listo en 30 segundos" >&2; exit 1; }
  sleep 0.1
  anticipated=$((anticipated + 1))
done
python3 "$directory_script/link-null-stream.py" "$screen_reader" >>"$output_result.notas" 2>&1 || {
  echo "error: no se pudo enlazar el flujo al sumidero nulo" >&2
  cat "$output_result.notas" >&2
  exit 1
}

# CPU ticks (user plus system) of the whole process, from /proc/PID/stat.
ticks_process() {
  awk '{ sub(/^.*\) /, ""); print $12 + $13 }' "/proc/$1/stat"
}

if [ "$cpu_idle" -gt 0 ]; then
  sleep 2
  before=$(ticks_process "$screen_reader")
  sleep "$cpu_idle"
  after=$(ticks_process "$screen_reader")
  echo "cpu_ocioso: ticks=$((after - before)) segundos=$cpu_idle clk_tck=$(getconf CLK_TCK)" >>"$output_result.notas"
fi

# the app moves focus every half second; it lasts just long enough for the requested events, unless
# the script requests another duration with --segundos.
seconds=${seconds_app:-$(( events / 2 + 8 ))}
if [ -n "$application_command" ]; then
  setsid timeout "$seconds" sh -c "$application_command" >"$XDG_RUNTIME_DIR/gtk4.log" 2>&1 &
else
  setsid timeout "$seconds" python3 "$directory_script/test-application-gtk.py" 4 "$seconds" >"$XDG_RUNTIME_DIR/gtk4.log" 2>&1 &
fi
application_layer=$!
start_series=$(date +%s.%N)
ticks_start=$(ticks_process "$screen_reader")
# the command ends on its own after saying the requested events: a sampling keeps the last reading.
sampling="$output_result.ticks"
(
  while kill -0 "$screen_reader" 2>/dev/null; do
    echo "$(ticks_process "$screen_reader") $(date +%s.%N)" >"$sampling.nuevo" 2>/dev/null && mv "$sampling.nuevo" "$sampling"
    sleep 0.25
  done
) &
groups="$groups $application_layer"
# with the window already open, the virtual keyboard activates it if the compositor did not.
sleep 2
kill -USR1 "$keyboard" 2>/dev/null
# with --activar-cada-ms, Alt+Tab is repeated so there are window activations during the series.
if [ "$activate_each_ms" -gt 0 ]; then
  (
    while kill -0 "$keyboard" 2>/dev/null; do
      sleep "$(LC_ALL=C awk -v ms="$activate_each_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
      kill -USR1 "$keyboard" 2>/dev/null
    done
  ) &
  groups="$groups $!"
fi
# the key cutoff test sends a key when hablar-foco announces that its pause starts.
if [ -n "$key_in_mark" ]; then
  (
    rounds=0
    while [ "$rounds" -lt 300 ]; do
      if grep -q "^$key_in_mark:" "$output_result.errores" 2>/dev/null; then
        kill -USR1 "$keyboard" 2>/dev/null
        break
      fi
      sleep 0.05
      rounds=$((rounds + 1))
    done
  ) &
fi
# the echo measurement sends letters at 12 per second a while after activating the window.
if [ "$type_ms" -gt 0 ]; then
  (
    sleep "$(LC_ALL=C awk -v ms="$type_ms" 'BEGIN { printf "%.3f", ms / 1000 }')"
    kill -USR2 "$keyboard" 2>/dev/null
  ) &
fi

# if the app ends before the requested events, an orderly close is requested (it prints the
# summary).
wait "$application_layer"
sleep 2
kill -TERM "$screen_reader" 2>/dev/null
wait "$screen_reader"
current_status=$?
sleep 0.5
if [ -s "$sampling" ]; then
  echo "cpu_serie: ticks=$(LC_ALL=C awk -v inicio="$ticks_start" '{ print $1 - inicio }' "$sampling") segundos=$(LC_ALL=C awk -v inicio="$start_series" '{ printf "%.1f", $2 - inicio }' "$sampling") clk_tck=$(getconf CLK_TCK)" >>"$output_result.notas"
fi
for registration in gnome-shell gtk4; do
  if [ -s "$XDG_RUNTIME_DIR/$registration.log" ]; then
    echo "--- $registration.log (final)" >>"$output_result.notas"
    tail -8 "$XDG_RUNTIME_DIR/$registration.log" >>"$output_result.notas"
  fi
done
exit "$current_status"
