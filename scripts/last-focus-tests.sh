#!/bin/sh
# last-focus test (f11.030): 30 focus changes per second against the synthetic bus.
#
# measures whether syntheses pile up when focus events arrive faster than the voice can speak: each
# focus cuts the previous one, and only what gets to sound leaves first-audible-frame marks. It uses
# the synthetic bench (private bus, fake application and pipewire with a null sink). Linux only.
#
# Usage: scripts/last-focus-tests.sh [--binario PATH] [--eventos N] [--directorio DIR] exit codes: 0
# good, 1 the test did not pass, 2 incorrect usage or something missing.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
events=60
binary="$root/target/debug/blindtext"
directory=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) binary=$2; shift 2 ;;
    --eventos) events=$2; shift 2 ;;
    --directorio) directory=$2; shift 2 ;;
    --ayuda | -h) sed -n '2,11p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "notice: the test of the last focus only runs on Linux; it is skipped" >&2; exit 2; }
case "$events" in '' | *[!0-9]*) echo "error: --eventos needs an integer" >&2; exit 2 ;; esac
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first (cargo build -p startup_layer)" >&2; exit 2; }

if [ -z "$directory" ]; then
  directory=$(mktemp -d "${TMPDIR:-/tmp}/ultimo-foco.XXXXXX") || exit 2
  trap 'rm -rf "$directory"' 0
  trap 'exit 143' HUP INT TERM
else
  # a folder of this run, so nobody loses what another one left
  mkdir -p -- "$directory" && directory=$(mktemp -d "$directory/run.XXXXXX") || exit 2
  echo "folder: $directory"
fi
# three rhythms: 30 per second, and two bursts faster than the voice (200 and 1000 per second). In
# the bursts the scenario is cold: the mirror does not know the objects and each focus requests its
# batch.
test_operation() {
  pause=$1
  scenario=$2
  accessible_label=$3
  output_result="$directory/$accessible_label.txt"
  "$directory_script/synthetic-benchmark.sh" --salida "$output_result" --binario "$binary" \
    --eventos "$events" --pausa-ms "$pause" --jitter-ms 0 --escenario "$scenario" \
    >"$directory/$accessible_label.log" 2>&1 || {
    echo "error: the synthetic benchmark failed in $accessible_label:" >&2
    tail -15 "$directory/$accessible_label.log" >&2
    exit 1
  }
  end_point=$(grep '^hablar_foco_fin:' "$output_result" | tail -1)
  input_value() { printf '%s\n' "$end_point" | tr ' ' '\n' | sed -n "s/^$1=//p" | head -1; }
  focuses=$(input_value focos)
  # The ones that another focus replaced before they were read.
  replaced=$(input_value reemplazados)
  # A warning of the reader has no cause.
  sayings=$(grep -c '^dicho: causa=[1-9]' "$output_result")
  audible_events=$(grep -c 'nombre=primer_cuadro_audible' "$output_result")
  # The last one in the order in which they were said, and not the greatest.
  last_said=$(sed -n 's/^dicho: causa=\([0-9]*\).*/\1/p' "$output_result" | tail -1)
  seconds=$(input_value segundos_dichos)
  discarded_items=$(input_value segundos_descartados)
  lots=$(input_value lotes_iniciados)
  cancelled_items=$(input_value lotes_cancelados)
  failed_items=$(input_value lotes_fallidos)
  declined_items=$(input_value rechazadas)
  rejections_queue=$(input_value rechazos_cola)
  retries=$(input_value reintentos_ok)
  overload=$(input_value descartes_sobrecarga)
  echo "$accessible_label: focos=$focuses reemplazados=${replaced:-0} dichos=$sayings audibles=$audible_events ultimo_dicho=$last_said segundos_dichos=$seconds segundos_descartados=$discarded_items lotes_iniciados=$lots lotes_cancelados=$cancelled_items lotes_fallidos=$failed_items rechazadas=$declined_items rechazos_cola=$rejections_queue reintentos_ok=$retries descartes_sobrecarga=$overload"
  [ "$((focuses + ${replaced:-0}))" -eq "$events" ] || { echo "error: $accessible_label: $events focuses were expected and there were $focuses" >&2; exit 1; }
  # at most one synthesis started per focus: the new focus cuts the previous one, it does not queue
  # it.
  [ "$sayings" -le "$focuses" ] || { echo "error: $accessible_label: dichos=$sayings is over focos=$focuses" >&2; exit 1; }
  # and never two for the same one, which would hide a focus that was not said.
  repeated=$(sed -n 's/^dicho: causa=\([1-9][0-9]*\).*/\1/p' "$output_result" | sort | uniq -d | tr '\n' ' ')
  [ -z "$repeated" ] || { echo "error: $accessible_label: focuses said twice: $repeated" >&2; exit 1; }
  [ "$declined_items" = "0" ] || { echo "error: $accessible_label: the engine refused $declined_items phrases" >&2; exit 1; }
  [ "$failed_items" = "0" ] || { echo "error: $accessible_label: $failed_items batches failed" >&2; exit 1; }
  [ "$audible_events" -le "$sayings" ] || { echo "error: $accessible_label: audibles=$audible_events is over dichos=$sayings" >&2; exit 1; }
  seconds_totals=$((seconds + discarded_items))
  [ "$seconds_totals" -le "$lots" ] || {
    echo "error: $accessible_label: there are more second parts ($seconds_totals) than batches ($lots)" >&2
    exit 1
  }
  # the last focus of the burst is always spoken, even if the engine has rejected texts.
  [ "$last_said" = "$focuses" ] || {
    echo "error: $accessible_label: the last focus ($focuses) was not said (last one said: $last_said)" >&2
    exit 1
  }
  # and reaches sound: without its own mark it was only prepared.
  grep -Eq "^marca: .*nombre=primer_cuadro_audible causa=$focuses( |\$)" "$output_result" || {
    echo "error: $accessible_label: the last focus ($focuses) was not heard" >&2
    exit 1
  }
  # and nothing of a focus from before begins to sound after it.
  late=$(sed -n 's/^marca: .*nombre=primer_cuadro_audible causa=\([0-9]*\) nanos=\([0-9]*\).*/\1 \2/p' "$output_result" |
    awk -v last="$focuses" '
      !($1 in first) || $2 < first[$1] { first[$1] = $2 }
      END { for (cause in first) if (cause != last && first[cause] > first[last]) print cause }' | tr '\n' ' ')
  [ -z "$late" ] || { echo "error: $accessible_label: after the last focus these started to sound: $late" >&2; exit 1; }
}

test_operation 33 caliente 30-por-segundo
test_operation 5 frio 200-por-segundo
test_operation 1 frio 1000-por-segundo
echo "passed: the last focus wins at the three rhythms, and no refusal silenced it"
