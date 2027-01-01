#!/bin/sh
# synthetic latency bench (f01.030): a run of `blindtext diagnostico hablar-foco` against a private
# accessibility bus with a fake app, no desktop, no gtk and no compositor. Linux only.
#
# Usage: scripts/synthetic-benchmark.sh --salida FILE [--binario PATH] [--eventos N] [--escenario
# caliente|frio|relaciones] [--semilla N] [--pausa-ms MS] [--jitter-ms MS] [--prefijo-pipewire DIR]
# [--opciones "TEXT"] FILE receives the output of `hablar-foco` (the raw marks);
# FILE.emitidos receives what the fake app printed when emitting each event, with its
# CLOCK_MONOTONIC time, and FILE.notas the rest. Pass FILE through `blindtext diagnostico
# latencia` to see the percentiles, or use scripts/latency-benchmark.sh, which repeats the run and
# compares with the baseline.
#
# steps: scripts/audio-null.sh starts pipewire with its null sink; inside, a private `dbus-daemon`
# acts as the accessibility bus (AT_SPI_BUS_ADDRESS), scripts/benchmark-fake-application.py
# publishes the registry and the application, `hablar-foco` connects to that bus (no session bus),
# the stream is linked to the null sink (there is no session manager), and only then does the fake
# application start emitting focus events. Everything is killed at the end. Exit codes: 0 good, 1
# the run failed, 2 incorrect usage or something missing.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
events=60
output_result=
binary=
scenario=caliente
seed=1
pause_ms=400
jitter_ms=300
prefix_pipewire=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
internal=0
options_extra=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --eventos) events=$2; shift 2 ;;
    --salida) output_result=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --escenario) scenario=$2; shift 2 ;;
    --semilla) seed=$2; shift 2 ;;
    --pausa-ms) pause_ms=$2; shift 2 ;;
    --jitter-ms) jitter_ms=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --opciones) options_extra=$2; shift 2 ;;
    --interno) internal=1; shift ;;
    --ayuda | -h) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: only Linux" >&2; exit 2; }
for input_value in "$events" "$seed" "$pause_ms" "$jitter_ms"; do
  case "$input_value" in '' | *[!0-9]*) echo "error: the numeric options need integers" >&2; exit 2 ;; esac
done
case "$scenario" in
  caliente | frio | relaciones | grupo-relacion | error-relacion | etiqueta-inversa | control-relacion) ;;
  nivel-logico | raiz-logica | raiz-logica-incompleta | referencia-ausente | ciclo-logico | ambiguo-logico | cancelacion-logica) ;;
  *) echo "error: unknown scenario: $scenario" >&2; exit 2 ;;
esac
[ -n "$output_result" ] || { echo "error: --salida FILE is missing" >&2; exit 2; }
[ -n "$binary" ] || binary="$directory_script/../target/debug/blindtext"
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }
for reader_command in dbus-daemon python3; do
  command -v "$reader_command" >/dev/null 2>&1 || { echo "error: $reader_command is missing" >&2; exit 2; }
done
# A folder that is not there must not leave the name alone, which would be a file of the root.
output_folder=$(CDPATH='' cd -- "$(dirname -- "$output_result")" && pwd) || exit 2
output_absolute=$output_folder/$(basename -- "$output_result")
binary_folder=$(CDPATH='' cd -- "$(dirname -- "$binary")" && pwd) || exit 2
binary_absolute=$binary_folder/$(basename -- "$binary")
# Opening an output empties it, so none may be the program under any name.
for output_file in "$output_result" "$output_result.errores" "$output_result.emitidos" "$output_result.notas"; do
  [ ! "$output_file" -ef "$binary" ] || { echo "error: --salida cannot point to $binary" >&2; exit 2; }
done

if [ "$internal" -eq 0 ]; then
  [ -d "$prefix_pipewire/lib/spa-0.2" ] || { echo "error: the pipewire prefix $prefix_pipewire is missing" >&2; exit 2; }
  PATH="$prefix_pipewire/bin:$PATH"
  LD_LIBRARY_PATH="$prefix_pipewire/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$prefix_pipewire/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$prefix_pipewire/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$prefix_pipewire/share/pipewire"
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  exec "$directory_script/audio-null.sh" -- "$0" --interno --eventos "$events" \
    --salida "$output_absolute" --binario "$binary_absolute" --escenario "$scenario" \
    --semilla "$seed" --pausa-ms "$pause_ms" --jitter-ms "$jitter_ms" \
    --opciones "$options_extra"
fi

# From here it runs inside audio-null.sh's pipewire.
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

notes="$output_result.notas"
: >"$notes"
: >"$output_result"
# the accessibility bus is its own: audio-null.sh's session does not see it.
bus="unix:path=$XDG_RUNTIME_DIR/banco-a11y.sock"
setsid dbus-daemon --session --nofork --address="$bus" >>"$notes" 2>&1 &
groups="$groups $!"
anticipated=0
while [ ! -S "$XDG_RUNTIME_DIR/banco-a11y.sock" ] && [ "$anticipated" -lt 100 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
[ -S "$XDG_RUNTIME_DIR/banco-a11y.sock" ] || { echo "error: dbus-daemon did not open its socket" >&2; exit 1; }
unset DBUS_SESSION_BUS_ADDRESS
export AT_SPI_BUS_ADDRESS="$bus"
# no direct connections between processes: the fake app only serves through the bus.
export ATSPI_DISABLE_P2P=1

dispatched="$output_result.emitidos"
: >"$dispatched"
setsid python3 "$directory_script/benchmark-fake-application.py" --eventos "$events" \
  --escenario "$scenario" --semilla "$seed" --pausa-ms "$pause_ms" --jitter-ms "$jitter_ms" \
  >"$dispatched" 2>>"$notes" &
false_flag=$!
groups="$groups $false_flag"
anticipated=0
until grep -q '^listo:' "$dispatched" 2>/dev/null; do
  kill -0 "$false_flag" 2>/dev/null || { echo "error: the fake application ended before it was ready" >&2; cat "$notes" >&2; exit 1; }
  [ "$anticipated" -lt 100 ] || { echo "error: the fake application was not ready in 10 seconds" >&2; exit 1; }
  sleep 0.1
  anticipated=$((anticipated + 1))
done

# shellcheck disable=SC2086 # the extra options are split by words on purpose
setsid "$binary_absolute" diagnostico hablar-foco --eventos "$events" $options_extra >"$output_result" 2>"$output_result.errores" &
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
python3 "$directory_script/link-null-stream.py" "$screen_reader" >>"$notes" 2>&1 || {
  echo "error: the stream could not be linked to the null sink" >&2
  cat "$notes" >&2
  exit 1
}

kill -USR1 "$false_flag"
# hablar-foco ends after saying the last focus.
anticipated=0
upper_bound=$(( (events * (pause_ms + jitter_ms)) / 100 + 300 ))
while kill -0 "$screen_reader" 2>/dev/null; do
  # The groups are stopped on the way out, also a reader that does not end by itself.
  [ "$anticipated" -lt "$upper_bound" ] || { echo "error: hablar-foco did not end in time" >&2; cat "$output_result.errores" >&2; exit 1; }
  sleep 0.1
  anticipated=$((anticipated + 1))
done
wait "$screen_reader"
current_status=$?
# The application goes on answering until the reader has ended. One that left before did not answer the end.
grep -q '^fin:' "$dispatched" && {
  echo "error: the fake application ended before the reader" >&2
  current_status=1
}
kill -TERM "$false_flag" 2>/dev/null
anticipated=0
while kill -0 "$false_flag" 2>/dev/null && [ "$anticipated" -lt 100 ]; do
  sleep 0.1
  anticipated=$((anticipated + 1))
done
if kill -0 "$false_flag" 2>/dev/null; then
  echo "error: the fake application did not end in time" >&2
  current_status=1
else
  wait "$false_flag" || { echo "error: the fake application failed" >&2; current_status=1; }
fi
focuses=$(sed -n 's/^hablar_foco_fin:.* focos=\([0-9][0-9]*\).*/\1/p' "$output_result" | tail -1)
# A focus that another one replaced before it was read is counted apart.
replaced=$(sed -n 's/^hablar_foco_fin:.* reemplazados=\([0-9][0-9]*\).*/\1/p' "$output_result" | tail -1)
[ "$((${focuses:-0} + ${replaced:-0}))" -ge "$events" ] || {
  echo "error: hablar-foco told ${focuses:-0} focuses and $events were needed" >&2
  current_status=1
}
grep -q "^fin: eventos=$events\$" "$dispatched" || { echo "error: the fake application did not finish emitting" >&2; current_status=1; }
if [ "$current_status" -ne 0 ]; then
  cat "$output_result.errores" >&2
fi
exit "$current_status"
