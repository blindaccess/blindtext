#!/bin/sh
# runs series of `scripts/measure-external-focus.sh` one after another, in the given order, to
# alternate subjects (for example orca blindtext blindtext orca orca blindtext). Linux only.
#
# Usage: scripts/measure-external-focus-series.sh [--eventos N] [--intervalo-ms MS] [--binario RUTA]
# [--escenario foco|eco|corte|flecha] [--opciones "TEXTO"] [--audio-spd pulse|pipewire] DIRECTORIO
# SUJETO... each SUJETO is blindtext or orca. The output of the nth series of a subject goes into
# DIRECTORIO/SUJETO-n.{eventos,teclas,bloques,interno,notas,errores}. A series that fails to start
# (mutter's virtual keyboard sometimes does not open) is repeated up to three times. If any could
# not be measured, the script ends with an error.
#
# then: scripts/analyze-external-measurement.py --escenario foco orca=DIR/orca-1,... blindtext=...

set -u

directory_script=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 2
events=60
interval=3000
binary=
scenario=foco
typing_input=83
key_cutoff=
options_extra=
audio_spd=pipewire

while [ "$#" -gt 0 ]; do
  case "$1" in
    --eventos) events=$2; shift 2 ;;
    --intervalo-ms) interval=$2; shift 2 ;;
    --tecleo-ms) typing_input=$2; shift 2 ;;
    --tecla-corte) key_cutoff=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --escenario) scenario=$2; shift 2 ;;
    --opciones) options_extra=$2; shift 2 ;;
    --audio-spd) audio_spd=$2; shift 2 ;;
    *) break ;;
  esac
done
[ "$#" -ge 2 ] || { sed -n '2,12p' "$0"; exit 2; }
destination=$1
shift
mkdir -p "$destination" || exit 2
destination=$(CDPATH= cd -- "$destination" && pwd)

failed=0
for subject in "$@"; do
  created_state=$(find "$destination" -maxdepth 1 -name "$subject-*.bloques" | wc -l)
  name_prefix="$destination/$subject-$((created_state + 1))"
  attempt=1
  while [ "$attempt" -le 3 ]; do
    if "$directory_script/measure-external-focus.sh" --sujeto "$subject" --salida "$name_prefix" \
      --eventos "$events" --escenario "$scenario" --intervalo-ms "$interval" \
      --tecleo-ms "$typing_input" --tecla-corte "$key_cutoff" \
      --audio-spd "$audio_spd" --opciones "$options_extra" \
      ${binary:+--binario "$binary"} >"$name_prefix.log" 2>&1; then
      echo "listo: $subject -> $name_prefix (intento $attempt)"
      break
    fi
    echo "aviso: $subject falló en el intento $attempt: $(grep '^error' "$name_prefix.log" | head -1)" >&2
    attempt=$((attempt + 1))
  done
  [ "$attempt" -le 3 ] || { echo "error: $subject no se pudo medir" >&2; failed=1; }
done
exit "$failed"
