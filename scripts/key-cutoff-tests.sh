#!/bin/sh
# test and measurement of the key cutoff (f08.049, f08.050): headless gnome with the keyboard
# monitor, a gtk4 app that moves focus, private pipewire with a null sink, and `hablar-foco` with a
# deliberate pause of the loop after the first phrase. During that pause a key is sent with mutter's
# virtual keyboard and it checks that:
# - the cut happened in the input thread (cuts_key=1),
# - the callback discarded the old phrase (descartadas > 0) and marked its first frame after the
#   cut,
# - key to raised generation stays within the target (50 µs at p99, f08.049). Linux only. Each
#   series takes about twenty seconds.
#
# Usage: scripts/key-cutoff-tests.sh [--series N] [--pausa-ms MS] [--binario PATH] [--directorio
# DIR] exit codes: 0 good, 1 the test did not pass, 2 incorrect usage or something missing.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
series=3
pause_ms=2000
binary="$root/target/debug/blindtext"
directory=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --series) series=$2; shift 2 ;;
    --pausa-ms) pause_ms=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --directorio) directory=$2; shift 2 ;;
    --ayuda | -h) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "notice: the cut by a key is only tested on Linux; it is skipped" >&2; exit 2; }
case "$series" in '' | *[!0-9]*) echo "error: --series needs an integer" >&2; exit 2 ;; esac
[ "$series" -ge 1 ] || { echo "error: at least one series is needed" >&2; exit 2; }
case "$pause_ms" in '' | *[!0-9]*) pause_ms=0 ;; esac
[ "$pause_ms" -gt 0 ] || { echo "error: --pausa-ms needs an integer above zero" >&2; exit 2; }
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first" >&2; exit 2; }

if [ -z "$directory" ]; then
  directory=$(mktemp -d "${TMPDIR:-/tmp}/corte-tecla.XXXXXX") || exit 2
  trap 'rm -rf "$directory"' 0
  trap 'exit 143' HUP INT TERM
else
  # a folder of this run, so nobody loses what another one left
  mkdir -p -- "$directory" && directory=$(mktemp -d "$directory/run.XXXXXX") || exit 2
  echo "folder: $directory"
fi

# From the key to the raised generation there is a goal, in nanoseconds.
GOAL_NS=50000
check_goal() { # FILE
  python3 -c '
import json, sys

stages = [data for data in map(json.loads, open(sys.argv[1], encoding="utf-8"))
          if data.get("tipo") == "etapa_corte"
          and (data["desde"], data["hasta"]) == ("tecla_llegada", "generacion_subida")]
if len(stages) != 1:
    sys.exit("error: the figure from the key to the raised generation is missing")
if stages[0]["p99_ns"] > int(sys.argv[2]):
    sys.exit("error: from the key to the raised generation took %d ns in p99, and the target is %s" % (stages[0]["p99_ns"], sys.argv[2]))
' "$1" "$GOAL_NS"
}

# A key and its cut have to be inside the pause: any other key was cut with the core awake.
check_pause() { # SERIES
  python3 -c '
import re, sys
from collections import defaultdict

errors = open(sys.argv[1] + ".errores", encoding="utf-8", errors="replace").read()
start = re.search(r"^pausa_nucleo: .*desde_ns=(\d+)", errors, re.MULTILINE)
end = re.search(r"^pausa_nucleo_fin: hasta_ns=(\d+)", errors, re.MULTILINE)
if not start or not end:
    sys.exit("error: when the core was stopped is not known")
start, end = int(start[1]), int(end[1])
marks = defaultdict(dict)
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    if line.startswith("marca: "):
        fields = dict(re.findall(r"(\w+)=(\S+)", line))
        marks[fields["causa"]][fields["nombre"]] = int(fields["nanos"])
if not any(start <= m.get("tecla_llegada", 0) <= m.get("generacion_subida", 0) <= end
           for m in marks.values()):
    sys.exit("error: no key made a cut with the core stopped")
' "$1"
}

number=1
while [ "$number" -le "$series" ]; do
  output_result="$directory/serie-$number.txt"
  echo "series $number of $series"
  "$directory_script/speak-focus-tests.sh" --eventos 1 --salida "$output_result" \
    --binario "$binary" --tecla-en-marca pausa_nucleo \
    --opciones "--detener-nucleo-ms $pause_ms" >"$directory/serie-$number.log" 2>&1 || {
    echo "error: series $number failed:" >&2
    tail -20 "$directory/serie-$number.log" >&2
    exit 1
  }
  end_point=$(grep '^hablar_foco_fin:' "$output_result" | tail -1)
  input_value() { printf '%s\n' "$end_point" | tr ' ' '\n' | sed -n "s/^$1=//p" | head -1; }
  cuts=$(input_value cortes_tecla)
  failed_items=$(input_value cortes_fallidos)
  dropped_items=$(grep '^audio_callback:' "$output_result" | tail -1 | tr ' ' '\n' | sed -n 's/^descartadas=//p')
  marks_cutoff=$(grep -c 'nombre=generacion_subida' "$output_result")
  first_frame=$(grep -c 'nombre=primer_cuadro_tras_corte' "$output_result")
  echo "serie=$number cortes_tecla=$cuts cortes_fallidos=$failed_items descartadas=$dropped_items marcas_generacion=$marks_cutoff primer_cuadro_tras_corte=$first_frame"
  [ "$cuts" -ge 1 ] || { echo "error: series $number did not record the cut by a key" >&2; exit 1; }
  [ "$failed_items" = "0" ] || { echo "error: series $number had failed cuts" >&2; exit 1; }
  [ "$marks_cutoff" -ge 1 ] || { echo "error: series $number did not mark the raised generation" >&2; exit 1; }
  [ -n "$dropped_items" ] && [ "$dropped_items" -gt 0 ] || {
    echo "error: series $number did not discard old audio in the callback" >&2
    exit 1
  }
  [ "$first_frame" -ge 1 ] || { echo "error: series $number did not mark the first frame after the cut" >&2; exit 1; }
  check_pause "$output_result" || exit 1
  echo "--- percentiles of the cut, series $number"
  "$binary" diagnostico latencia --json "$output_result" >"$directory/serie-$number.json" || {
    echo "error: series $number has no latency that can be worked out" >&2
    exit 1
  }
  grep -E '"tipo":"(latencia_corte|etapa_corte|corte_total)"' "$directory/serie-$number.json"
  check_goal "$directory/serie-$number.json" || exit 1
  number=$((number + 1))
done

echo "passed: the input thread made the cut in all $series series, and the callback changed its frame"
