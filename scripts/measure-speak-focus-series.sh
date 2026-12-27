#!/bin/sh
# runs series of `scripts/speak-focus-tests.sh` one after another, in the given order, to compare
# binaries or options by alternating them (for example A B B A A B). Linux only.
#
# Usage: scripts/measure-speak-focus-series.sh [--eventos N] DIRECTORIO SERIE... each SERIE is
# ETIQUETA@BINARIO@OPCIONES; the options may be empty and are passed to `hablar-foco` as they are
# (for example "--adelanto 0 --latencia 256 --latencia-base 48000"). The output of the nth series of
# a label goes into DIRECTORIO/ETIQUETA-n.txt, with its .notas and .errores beside it. A series that
# fails to start (mutter's virtual keyboard sometimes does not open) is repeated up to three times.
# If any could not be measured, the script ends with an error.
#
# then: scripts/analyze-speak-focus-series.py DIRECTORIO/ETIQUETA-*.txt

set -u

directory_script=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 2
events=60

if [ "${1:-}" = "--eventos" ]; then
  events=$2
  shift 2
fi
[ "$#" -ge 2 ] || { sed -n '2,13p' "$0"; exit 2; }
destination=$1
shift
mkdir -p "$destination" || exit 2
destination=$(CDPATH= cd -- "$destination" && pwd)
prefix_atspi=${BLINDTEXT_PREFIJO_ATSPI:-$HOME/.local/opt/blindtext}

failed=0
for sequence_set in "$@"; do
  accessible_label=${sequence_set%%@*}
  remainder=${sequence_set#*@}
  binary=${remainder%%@*}
  options=${remainder#*@}
  created_state=$(find "$destination" -maxdepth 1 -name "$accessible_label-*.txt" | wc -l)
  output_result="$destination/$accessible_label-$((created_state + 1)).txt"
  attempt=1
  while [ "$attempt" -le 3 ]; do
    if "$directory_script/speak-focus-tests.sh" --eventos "$events" --salida "$output_result" \
      --binario "$binary" --prefijo-atspi "$prefix_atspi" --opciones "$options" \
      >"$output_result.log" 2>&1; then
      echo "listo: $accessible_label -> $output_result (intento $attempt)"
      break
    fi
    echo "aviso: $accessible_label falló en el intento $attempt" >&2
    attempt=$((attempt + 1))
  done
  [ "$attempt" -le 3 ] || { echo "error: $accessible_label no se pudo medir" >&2; failed=1; }
done
exit "$failed"
