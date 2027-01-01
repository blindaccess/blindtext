#!/bin/sh
# gate and measurements of the synthetic latency bench (f01.030 to f01.032). Linux only.
#
# Usage: scripts/latency-benchmark.sh [--corridas K] [--eventos N] [--escenario caliente|frio]
# [--binario PATH] [--directorio DIR] [--semilla-inicial N] [--linea-base FILE]
# compares with the baseline (by default) [--dispersion]                            shows the spread
# of p95 and p99 between runs [--escribir-linea FILE --margen-relativo R --margen-absoluto-ns N
# --causas-minimas C]
#
# repeats K times (default 3) scripts/synthetic-benchmark.sh with seed 1, 2, 3... (or from
# --semilla-inicial) and summarizes each run with `blindtext diagnostico latencia --json`. The
# comparison uses the median across runs for each percentile and fails if the p95 or p99 of a stage
# exceeds the baseline plus its margin (docs/mediciones/linea-base.toml). Each run's files stay in
# DIR; without --directorio they go to a temporary folder that is deleted on exit. Exit codes: 0
# good, 1 latency got worse or the run was not usable, 2 incorrect usage or something missing.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
run_instances=3
events=60
scenario=caliente
binary="$root/target/debug/blindtext"
directory=
seed_initial=1
line_base="$root/docs/mediciones/linea-base.toml"
operation_mode=comparar
destination_line=
margin_relative=
margin_absolute=
causes_minimum=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --corridas) run_instances=$2; shift 2 ;;
    --eventos) events=$2; shift 2 ;;
    --escenario) scenario=$2; shift 2 ;;
    --binario) binary=$2; shift 2 ;;
    --directorio) directory=$2; shift 2 ;;
    --semilla-inicial) seed_initial=$2; shift 2 ;;
    --linea-base) line_base=$2; shift 2 ;;
    --dispersion) operation_mode=dispersion; shift ;;
    --escribir-linea) operation_mode=linea; destination_line=$2; shift 2 ;;
    --margen-relativo) margin_relative=$2; shift 2 ;;
    --margen-absoluto-ns) margin_absolute=$2; shift 2 ;;
    --causas-minimas) causes_minimum=$2; shift 2 ;;
    --ayuda | -h) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "notice: the synthetic benchmark only runs on Linux; it is skipped" >&2; exit 2; }
case "$run_instances:$events:$seed_initial" in *[!0-9:]* | :* | *: | *::*) echo "error: --corridas, --eventos and --semilla-inicial need integers" >&2; exit 2 ;; esac
if [ "$operation_mode" = linea ] && { [ -z "$margin_relative" ] || [ -z "$margin_absolute" ] || [ -z "$causes_minimum" ]; }; then
  echo "error: --escribir-linea needs --margen-relativo, --margen-absoluto-ns and --causas-minimas" >&2
  exit 2
fi
[ "$operation_mode" != linea ] || [ ! -d "$destination_line" ] || { echo "error: $destination_line is a folder" >&2; exit 2; }
[ "$run_instances" -ge 1 ] && [ "$events" -ge 1 ] || { echo "error: at least one run and one event are needed" >&2; exit 2; }
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first (cargo build -p startup_layer)" >&2; exit 2; }

if [ -z "$directory" ]; then
  directory=$(mktemp -d "${TMPDIR:-/tmp}/banco-latencia.XXXXXX") || exit 2
  trap 'rm -rf "$directory"' 0
  trap 'exit 143' HUP INT TERM
else
  # a folder of this run, so nobody loses what another one left
  mkdir -p -- "$directory" && directory=$(mktemp -d "$directory/run.XXXXXX") || exit 2
  echo "folder: $directory"
fi

# The positional parameters keep each summary apart, also in a folder with spaces.
set --
number=1
while [ "$number" -le "$run_instances" ]; do
  echo "run $number of $run_instances"
  "$directory_script/synthetic-benchmark.sh" --salida "$directory/run-$number.txt" \
    --binario "$binary" --eventos "$events" --escenario "$scenario" --semilla "$((seed_initial + number - 1))" \
    >"$directory/run-$number.salida" 2>&1 || {
    echo "error: run $number failed:" >&2
    tail -15 "$directory/run-$number.salida" >&2
    exit 1
  }
  "$binary" diagnostico latencia --json "$directory/run-$number.txt" \
    >"$directory/run-$number.json" || {
    echo "error: run $number has no latency that can be worked out" >&2
    exit 1
  }
  set -- "$@" "$directory/run-$number.json"
  number=$((number + 1))
done

case "$operation_mode" in
  comparar) python3 -B "$directory_script/latency_gate.py" comparar --linea-base "$line_base" \
    --escenario "$scenario" "$@" ;;
  dispersion) python3 -B "$directory_script/latency_gate.py" dispersion "$@" ;;
  linea)
    # The previous baseline stays until the new one is complete.
    new_line=$(mktemp "$destination_line.XXXXXX") || exit 2
    [ ! -f "$destination_line" ] || set -- --anterior "$destination_line" "$@"
    # shellcheck disable=SC2015 # any step that fails leaves the baseline of before
    python3 -B "$directory_script/latency_gate.py" linea --escenario "$scenario" --margen-relativo "$margin_relative" \
      --margen-absoluto-ns "$margin_absolute" --causas-minimas "$causes_minimum" "$@" >"$new_line" &&
      chmod 644 "$new_line" && mv -f -- "$new_line" "$destination_line" || {
      rm -f -- "$new_line"
      echo "error: the baseline was not written; the previous one stays" >&2
      exit 1
    }
    echo "baseline written in $destination_line"
    ;;
esac
