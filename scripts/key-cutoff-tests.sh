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
# Usage: scripts/key-cutoff-tests.sh [--series N] [--pausa-ms MS] [--binario RUTA] [--directorio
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
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "aviso: el corte por tecla solo se prueba en linux; se saltea" >&2; exit 2; }
case "$series" in '' | *[!0-9]*) echo "error: --series pide un entero" >&2; exit 2 ;; esac
[ "$series" -ge 1 ] || { echo "error: hace falta al menos una serie" >&2; exit 2; }
case "$pause_ms" in '' | *[!0-9]*) pause_ms=0 ;; esac
[ "$pause_ms" -gt 0 ] || { echo "error: --pausa-ms pide un entero mayor que cero" >&2; exit 2; }
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }

if [ -z "$directory" ]; then
  directory=$(mktemp -d "${TMPDIR:-/tmp}/corte-tecla.XXXXXX") || exit 2
  trap 'rm -rf "$directory"' 0
  trap 'exit 143' HUP INT TERM
fi
mkdir -p "$directory" || exit 2

# From the key to the raised generation there is a goal, in nanoseconds.
GOAL_NS=50000
check_goal() { # FILE
  python3 -c '
import json, sys

stages = [data for data in map(json.loads, open(sys.argv[1], encoding="utf-8"))
          if data.get("tipo") == "etapa_corte"
          and (data["desde"], data["hasta"]) == ("tecla_llegada", "generacion_subida")]
if len(stages) != 1:
    sys.exit("error: falta la cifra de tecla a generación subida")
if stages[0]["p99_ns"] > int(sys.argv[2]):
    sys.exit("error: tecla a generación subida tardó %d ns en p99 y el objetivo es %s" % (stages[0]["p99_ns"], sys.argv[2]))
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
    sys.exit("error: no se sabe cuándo estuvo detenido el núcleo")
start, end = int(start[1]), int(end[1])
marks = defaultdict(dict)
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    if line.startswith("marca: "):
        fields = dict(re.findall(r"(\w+)=(\S+)", line))
        marks[fields["causa"]][fields["nombre"]] = int(fields["nanos"])
if not any(start <= m.get("tecla_llegada", 0) <= m.get("generacion_subida", 0) <= end
           for m in marks.values()):
    sys.exit("error: ninguna tecla se cortó con el núcleo detenido")
' "$1"
}

number=1
while [ "$number" -le "$series" ]; do
  output_result="$directory/serie-$number.txt"
  echo "serie $number de $series"
  "$directory_script/speak-focus-tests.sh" --eventos 1 --salida "$output_result" \
    --binario "$binary" --tecla-en-marca pausa_nucleo \
    --opciones "--detener-nucleo-ms $pause_ms" >"$directory/serie-$number.log" 2>&1 || {
    echo "error: la serie $number falló:" >&2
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
  [ "$cuts" -ge 1 ] || { echo "error: la serie $number no registró el corte por tecla" >&2; exit 1; }
  [ "$failed_items" = "0" ] || { echo "error: la serie $number tuvo cortes fallidos" >&2; exit 1; }
  [ "$marks_cutoff" -ge 1 ] || { echo "error: la serie $number no marcó la generación subida" >&2; exit 1; }
  [ -n "$dropped_items" ] && [ "$dropped_items" -gt 0 ] || {
    echo "error: la serie $number no descartó audio viejo en el callback" >&2
    exit 1
  }
  [ "$first_frame" -ge 1 ] || { echo "error: la serie $number no marcó el primer cuadro tras el corte" >&2; exit 1; }
  check_pause "$output_result" || exit 1
  echo "--- percentiles del corte, serie $number"
  "$binary" diagnostico latencia --json "$output_result" >"$directory/serie-$number.json" || {
    echo "error: la serie $number no tiene latencia calculable" >&2
    exit 1
  }
  grep -E '"tipo":"(latencia_corte|etapa_corte|corte_total)"' "$directory/serie-$number.json"
  check_goal "$directory/serie-$number.json" || exit 1
  number=$((number + 1))
done

echo "listo: se cortó en el hilo de entrada en las $series series y el callback cambió de cuadro"
