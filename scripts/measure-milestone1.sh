#!/bin/sh
# runs the milestone 1 measurements (f01.037 and f11.033) of blindtext against orca, scenario by
# scenario, in alternating series, and leaves the text analysis and the JSON of each one. Linux
# only.
#
# uso: scripts/measure-milestone1.sh DIRECTORIO [--binario RUTA] [--series N]
#        [--escenarios "corte eco12 eco15 flecha"] [--calibracion-ms MS]
#
# for each scenario it runs `scripts/measure-external-focus-series.sh` with the alternating series
# orca blindtext blindtext orca orca blindtext (--series for each reader, three by default), in a
# new folder DIRECTORIO/series-ESCENARIO.XXXXXX, and then `scripts/analyze-external-measurement.py`
# only with those. What was there from a previous run is deleted before starting. The text analysis
# goes to DIRECTORIO/analisis-ESCENARIO.txt and the JSON (for scripts/gate-milestone1.py) to
# DIRECTORIO/ESCENARIO.json.
#
# eco12 is the scenario's real rhythm (12 characters per second, one key every 83 ms), where the
# previous letter is cut and no silence remains: onset is measured by correlation with the
# synthesized letter, with a 45 ms template and the search limited to the next key, and from there
# the gate's echo comes out. eco15 is the comparison at 1,5 per second, where each letter ends and
# the onset is seen by segments. For the arrow, blindtext is measured by correlation (its new row
# starts right at the cut) and orca by segments (it leaves silence and its voice could not be
# matched with espeak-ng). Without --calibracion-ms, the observation path calibration is computed
# per scenario against blindtext's internal marks and remains as validation; the gate uses the raw
# figures, which are those of the same tool for both readers.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
directory=${1:-}
[ -n "$directory" ] || { sed -n '2,23p' "$0"; exit 2; }
shift || true
binary=
series=3
scenarios="corte eco12 eco15 flecha"
calibration=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) binary=$2; shift 2 ;;
    --series) series=$2; shift 2 ;;
    --escenarios) scenarios=$2; shift 2 ;;
    --calibracion-ms) calibration=$2; shift 2 ;;
    *) echo "error: opción desconocida: $1" >&2; exit 2 ;;
  esac
done
[ "$(uname -s)" = Linux ] || { echo "error: solo linux" >&2; exit 2; }
if [ -z "$binary" ]; then
  binary="$directory_script/../target/release/blindtext"
fi
[ -x "$binary" ] || { echo "error: falta el binario $binary; compilalo antes" >&2; exit 2; }
case "$series" in '' | *[!0-9]*) series=0 ;; esac
[ "$series" -gt 0 ] || { echo "error: --series pide un entero mayor que cero" >&2; exit 2; }
# The whole list is known before anything is deleted. Its words are names and never patterns.
set -f
complete=" corte eco12 flecha "
[ -n "$(printf '%s' "$scenarios" | tr -d '[:space:]')" ] || { echo "error: --escenarios pide al menos uno" >&2; exit 2; }
for scenario in $scenarios; do
  case "$scenario" in
    foco | eco12 | eco15 | corte | flecha) complete=$(printf '%s' "$complete" | sed "s/ $scenario / /") ;;
    *) echo "error: escenario desconocido: $scenario" >&2; exit 2 ;;
  esac
done
# The shell takes the last newlines out of a name, and it would be the one of another folder.
newline='
'
case "$directory" in
  *"$newline"*) echo "error: el nombre del directorio tiene un salto de línea" >&2; exit 2 ;;
esac
mkdir -p "$directory" || exit 2
# The dot keeps the newlines of the folders above, and only the one of `pwd` goes away.
directory=$(CDPATH='' cd -- "$directory" && pwd && printf .) || exit 2
directory=${directory%"$newline".}
case "$directory" in
  '' | *"$newline"*) echo "error: la ruta del directorio tiene un salto de línea" >&2; exit 2 ;;
  # The analysis separates the series of a reader with commas.
  *,*) echo "error: la carpeta no puede tener comas: $directory" >&2; exit 2 ;;
esac

# Each pair starts with the reader that ended the one before.
order=
number=1
while [ "$number" -le "$series" ]; do
  if [ $((number % 2)) -eq 1 ]; then order="$order orca blindtext"; else order="$order blindtext orca"; fi
  number=$((number + 1))
done
# The gate takes what is here, so nothing of an earlier run stays.
rm -f -- "$directory/eco.json" || exit 1
for scenario in $scenarios; do
  rm -f -- "$directory/$scenario.json" "$directory/analisis-$scenario.txt" || exit 1
done

for scenario in $scenarios; do
  typing_input=
  cutoff_key=
  correlation=
  # eco15 is the same eco scenario with a different typing rhythm; the measurement script only knows
  # eco.
  scenario_harness=$scenario
  case "$scenario" in
    foco) events=60 ;;
    eco12)
      # the scenario's real rhythm: 12 characters per second. The previous letter (0,54 s with
      # espeak) is cut and the audio leaves no silence; onset is attempted by correlation, but the
      # cut letter leaves a few milliseconds of ambiguity (see the measurement document).
      scenario_harness=eco
      events=24
      typing_input="--tecleo-ms 83"
      correlation="--correlacion blindtext=es-419 --correlacion orca=en"
      ;;
    eco15)
      # the comparison at 1,5 per second: each letter ends and the onset is observable by segments.
      scenario_harness=eco
      events=24
      typing_input="--tecleo-ms 667"
      ;;
    corte)
      # Ctrl and Escape do not interrupt orca in this configuration; a letter does (it says it in
      # the echo).
      events=20
      cutoff_key="--tecla-corte 61"
      ;;
    flecha)
      # blindtext's new voice starts right at the cut of the previous one: by correlation. Orca's
      # changes the phrase according to the row, so only the onset (200 ms) is correlated.
      events=12
      correlation="--correlacion blindtext=es-419 --correlacion orca=en:200"
      ;;
  esac
  options=
  if [ "$scenario" = eco12 ] || [ "$scenario" = eco15 ]; then
    options="--eco confirmado"
  fi
  echo "== $scenario: $series series por lector, $events eventos por serie"
  measured=$(mktemp -d "$directory/series-$scenario.XXXXXX") || exit 1
  # shellcheck disable=SC2086 # the options are split by words on purpose
  "$directory_script/measure-external-focus-series.sh" --escenario "$scenario_harness" --eventos "$events" \
    $typing_input $cutoff_key --binario "$binary" --opciones "$options" "$measured" $order || {
    echo "error: fallaron series de $scenario" >&2
    exit 1
  }
  set --
  for subject in orca blindtext; do
    prefixes=
    number=1
    while [ "$number" -le "$series" ]; do
      name_prefix="$measured/$subject-$number"
      [ -f "$name_prefix.bloques" ] || { echo "error: falta la serie $name_prefix" >&2; exit 1; }
      prefixes="${prefixes:+$prefixes,}$name_prefix"
      number=$((number + 1))
    done
    set -- "$@" "$subject=$prefixes"
  done
  # shellcheck disable=SC2086 # the options are split by words
  python3 "$directory_script/analyze-external-measurement.py" --escenario "$scenario_harness" \
    ${calibration:+--calibracion-ms "$calibration"} $correlation "$@" \
    >"$directory/analisis-$scenario.txt" 2>&1 || {
    echo "error: falló el análisis de $scenario" >&2
    cat "$directory/analisis-$scenario.txt" >&2
    exit 1
  }
  # shellcheck disable=SC2086,SC2015 # the options are split by words, and any failure ends the measurement
  python3 "$directory_script/analyze-external-measurement.py" --escenario "$scenario_harness" --json \
    ${calibration:+--calibracion-ms "$calibration"} $correlation "$@" >"$measured/analisis.json" &&
    mv -f -- "$measured/analisis.json" "$directory/$scenario.json" || {
    echo "error: falló el análisis de $scenario" >&2
    exit 1
  }
  echo "listo: $scenario -> $directory/analisis-$scenario.txt y $directory/$scenario.json"
done

# the gate uses the echo at 12 characters per second, the scenario's real rhythm; eco15 stays as a
# comparison. Only a run that measured all three scenarios leaves a complete gate.
if [ "$complete" = " " ]; then
  cp "$directory/eco12.json" "$directory/eco.json" || exit 1
fi
echo "listo: compuerta con scripts/gate-milestone1.py --directorio $directory"
