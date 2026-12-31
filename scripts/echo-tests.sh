#!/bin/sh
# Measurement of the character echo of `blindtext diagnostico hablar-foco` (f08.052): with the test
# GTK4 app focused on its input and mutter's virtual keyboard typing letters at 12 per second, it
# compares the `inmediato` and `confirmado` modes in alternating series.
#
# uso: scripts/echo-tests.sh [--series N] [--teclas N] [--binario RUTA] [--directorio DIR]
#        [--prefijo-atspi DIR] [--prefijo-pipewire DIR]
#
# For each series it runs scripts/speak-focus-tests.sh with SOLO_ENTRADA=1: the input keeps focus
# and is not written to by the application, so the only keys are those of the virtual keyboard. From
# the raw output it takes, for the total key→first audible frame of the echo, p50, p95 and p99 (at
# the marks), and counts how many echoes started sounding after the next key (one key every 83 ms).
# It prints one line per series and a summary per mode. It saves each series' raw output in DIR (by
# default ./eco-caracter). Linux only.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
series=3
keycaps=24
binary="$directory_script/../target/debug/blindtext"
directory=$PWD/eco-caracter
prefix_atspi=
prefix_pipewire=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --series) series=$2; shift 2 ;;
    --teclas) keycaps=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --directorio) directory=$2; shift 2 ;;
    --prefijo-atspi) prefix_atspi=$2; shift 2 ;;
    --prefijo-pipewire) prefix_pipewire=$2; shift 2 ;;
    --ayuda | -h) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
case "$series" in '' | 0* | *[!0-9]*) echo "error: --series pide un entero desde 1" >&2; exit 2 ;; esac
case "$keycaps" in '' | 0* | *[!0-9]*) echo "error: --teclas pide un entero desde 1" >&2; exit 2 ;; esac
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }
mkdir -p "$directory" || exit 2
# What the keys take at 12 per second, after the wait for the window and before its end.
seconds=$((keycaps / 12 + 7))

# A series: the run and its analysis. It leaves one line with the numbers on standard output.
a_series() {
  operation_mode=$1
  processing_round=$2
  file_item="$directory/$operation_mode-$processing_round.txt"
  extras=
  if [ -n "$prefix_atspi" ]; then
    extras="--prefijo-atspi $prefix_atspi"
  fi
  if [ -n "$prefix_pipewire" ]; then
    extras="$extras --prefijo-pipewire $prefix_pipewire"
  fi
  # A freshly started mutter sometimes does not create the RemoteDesktop session and the script
  # cannot type; the whole series is retried a couple of times before being marked as failed.
  attempt=1
  while :; do
    # shellcheck disable=SC2086 # the script's options are split by words on purpose
    if SOLO_ENTRADA=1 ECO_TECLAS="$keycaps" "$directory_script/speak-focus-tests.sh" \
      --eventos 300 --segundos "$seconds" --teclear-ms 1500 --opciones "--eco $operation_mode" \
      --salida "$file_item" --binario "$binary" $extras \
      >"$file_item.guion" 2>&1; then
      break
    fi
    if [ "$attempt" -ge 3 ]; then
      echo "error: falló la serie $operation_mode $processing_round; mirá $file_item.guion" >&2
      return 1
    fi
    attempt=$((attempt + 1))
    echo "aviso: se reintenta la serie $operation_mode $processing_round (intento $attempt)" >&2
    sleep 3
  done
  # A series without figures is not a fast one: the comparison ends there.
  "$binary" diagnostico latencia "$file_item" >"$file_item.latencia" 2>/dev/null || {
    echo "error: la serie $operation_mode $processing_round no tiene latencia calculable" >&2
    return 1
  }
  summary=$(grep '^latencia_eco:' "$file_item.latencia")
  cases=$(printf '%s\n' "$summary" | tr ' ' '\n' | sed -n 's/^completas=//p')
  cases=${cases:-0}
  # Some echo may be lost, but a field that was closed before the last key loses many.
  if [ "$((cases * 10))" -lt "$((keycaps * 9))" ]; then
    echo "error: la serie $operation_mode $processing_round tiene $cases ecos de $keycaps teclas" >&2
    return 1
  fi
  total=$(grep '^eco_total:' "$file_item.latencia") || {
    echo "error: la serie $operation_mode $processing_round no tiene ningún eco completo" >&2
    return 1
  }
  p50=$(printf '%s\n' "$total" | tr ' ' '\n' | sed -n 's/^p50_ns=//p')
  p95=$(printf '%s\n' "$total" | tr ' ' '\n' | sed -n 's/^p95_ns=//p')
  p99=$(printf '%s\n' "$total" | tr ' ' '\n' | sed -n 's/^p99_ns=//p')
  afternoons=$(awk '
    /^marca:/ {
      etapa = 0; causa = 0; nanos = 0
      for (i = 2; i <= NF; i++) {
        split($i, par, "=")
        if (par[1] == "etapa") etapa = par[2] + 0
        else if (par[1] == "causa") causa = par[2] + 0
        else if (par[1] == "nanos") nanos = par[2] + 0
      }
      if (etapa == 111) tecla[causa] = nanos
      else if (etapa == 114) audible[causa] = nanos
    }
    END {
      for (c in audible) {
        siguiente = 0
        for (m in tecla) {
          if ((m + 0) > (c + 0) && (siguiente == 0 || (tecla[m] + 0) < (siguiente + 0))) {
            siguiente = tecla[m] + 0
          }
        }
        if (siguiente != 0 && (siguiente + 0) < (audible[c] + 0)) tarde++
        mirados++
      }
      printf "%d %d", tarde + 0, mirados + 0
    }' "$file_item")
  late=${afternoons% *}
  inspected=${afternoons#* }
  echo "$processing_round $operation_mode $cases $p50 $p95 $p99 $late $inspected"
}

# nanosegundos a milisegundos con un decimal
ms() {
  LC_ALL=C awk -v ns="${1:-0}" 'BEGIN { printf "%.1f", ns / 1000000 }'
}

echo "eco de carácter: series alternadas de inmediato y confirmado, $keycaps teclas a 12 por segundo"
echo "serie modo completas p50_ms p95_ms p99_ms ecos_tarde ecos_mirados"
results="$directory/resultados.txt"
: >"$results" || exit 1
processing_round=1
while [ "$processing_round" -le "$series" ]; do
  for operation_mode in inmediato confirmado; do
    text_line=$(a_series "$operation_mode" "$processing_round") || exit 1
    echo "$text_line" >>"$results" || exit 1
    echo "$text_line" | while read -r r m c p50 p95 p99 late inspected; do
      echo "$r $m $c $(ms "$p50") $(ms "$p95") $(ms "$p99") $late $inspected"
    done
  done
  processing_round=$((processing_round + 1))
done

# Summary per mode: median of the series for each percentile and the worst case; late echoes are
# added up.
for operation_mode in inmediato confirmado; do
  rows=$(grep " $operation_mode " "$results")
  [ "$(printf '%s\n' "$rows" | grep -c .)" -eq "$series" ] || {
    echo "error: faltan series de $operation_mode" >&2
    exit 1
  }
  echo "resumen $operation_mode:"
  for table_column in 4 5 6; do
    input_values=$(printf '%s\n' "$rows" | awk -v columna="$table_column" '{ print $columna }' | sort -n)
    middle_value=$(printf '%s\n' "$input_values" | awk '{ v[NR] = $1 } END { printf "%d", v[int((NR + 1) / 2)] }')
    worse=$(printf '%s\n' "$input_values" | tail -1)
    case "$table_column" in
      4) object_name=p50 ;;
      5) object_name=p95 ;;
      6) object_name=p99 ;;
    esac
    echo "  $object_name: mediana_ms=$(ms "$middle_value") peor_ms=$(ms "$worse")"
  done
  late=$(printf '%s\n' "$rows" | awk '{ suma += $7 } END { print suma + 0 }')
  inspected=$(printf '%s\n' "$rows" | awk '{ suma += $8 } END { print suma + 0 }')
  echo "  ecos después de la tecla siguiente: $late de $inspected"
done
