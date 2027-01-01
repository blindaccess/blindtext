#!/bin/sh
# test of degradation under overload (f11.034, decision 0054): it causes real core lag and checks
# that the last focus is always spoken, that the second stage is discarded and counted, and that
# without overload the counter stays at zero. It uses the synthetic bench (private bus, fake
# application and pipewire with a null sink). Linux only.
#
# the lag is real: `--detener-nucleo-ms` puts the core thread to sleep (as in f08.050) while the bus
# loop keeps stamping the receipt time of each event; the lag is measured afterwards, from that time
# to the process's (line `despertar_bus`). With --carga N, N CPU loops pinned to the same processor
# as the core also run.
#
# Usage: scripts/overload-tests.sh [--binario PATH] [--directorio DIR] [--carga N] exit codes: 0
# good, 1 the test did not pass, 2 incorrect usage or something missing.

set -u

directory_script=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd) || exit 2
root=$(CDPATH='' cd -- "$directory_script/.." && pwd) || exit 2
binary="$root/target/debug/blindtext"
directory=
loading=0
pids=

while [ "$#" -gt 0 ]; do
  case "$1" in
    --binario) binary=$2; shift 2 ;;
    --directorio) directory=$2; shift 2 ;;
    --carga) loading=$2; shift 2 ;;
    --ayuda | -h) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = Linux ] || { echo "notice: the test of overload only runs on Linux; it is skipped" >&2; exit 2; }
case "$loading" in '' | *[!0-9]*) echo "error: --carga needs an integer" >&2; exit 2 ;; esac
[ -x "$binary" ] || { echo "error: the program $binary is missing; build it first (cargo build -p startup_layer)" >&2; exit 2; }
signals=$(mktemp -d "${TMPDIR:-/tmp}/sobrecarga-avisos.XXXXXX") || exit 2
erase=
if [ -z "$directory" ]; then
  directory=$(mktemp -d "${TMPDIR:-/tmp}/sobrecarga.XXXXXX") || exit 2
  erase=$directory
fi
clean_up() {
  # shellcheck disable=SC2086 # several processes
  [ -z "$pids" ] || kill $pids 2>/dev/null
  [ -z "$erase" ] || rm -rf "$erase"
  rm -rf -- "$signals"
}
trap clean_up 0
trap 'exit 143' HUP INT TERM
mkdir -p "$directory" || exit 2

# value of a field of the closing line.
input_value() { printf '%s\n' "$1" | tr ' ' '\n' | sed -n "s/^$2=//p" | head -1; }

fail_operation() { echo "error: $1" >&2; exit 1; }

# runs the bench and leaves a summary: focus events, utterances, last utterance, discards and, per
# cause, the core lag and the latency from event to first audible frame; causes with lag greater
# than 50 ms are listed apart from the others.
test_operation() {
  accessible_label=$1; scenario=$2; events=$3; pause=$4; options=$5
  output_result="$directory/$accessible_label.txt"
  # a new file: what had that name may be another name of the reader
  rm -f -- "$directory/$accessible_label.log" || exit 1
  "$directory_script/synthetic-benchmark.sh" --salida "$output_result" --binario "$binary" \
    --eventos "$events" --pausa-ms "$pause" --jitter-ms 0 --escenario "$scenario" \
    --opciones "$options" >"$directory/$accessible_label.log" 2>&1 || {
    echo "error: the synthetic benchmark failed in $accessible_label:" >&2
    tail -15 "$directory/$accessible_label.log" >&2
    exit 1
  }
  end_point=$(grep '^hablar_foco_fin:' "$output_result" | tail -1)
  focuses=$(input_value "$end_point" focos)
  # The ones that another focus replaced before they were read, which happens in a stop.
  replaced=$(input_value "$end_point" reemplazados)
  # A warning of the reader has no cause.
  sayings=$(grep -c '^dicho: causa=[1-9]' "$output_result")
  # The last one in the order in which they were said, and not the greatest.
  last_said=$(sed -n 's/^dicho: causa=\([0-9]*\).*/\1/p' "$output_result" | tail -1)
  drops=$(input_value "$end_point" descartes_sobrecarga)
  seconds=$(input_value "$end_point" segundos_dichos)
  declined_items=$(input_value "$end_point" rechazadas)
  awk -v e="$accessible_label" '
    /^despertar_bus:/ { split($2, a, "="); split($3, b, "="); wait[a[2]] = b[2] }
    /nombre=evento_recibido/ { split($4, a, "="); split($5, b, "="); started[a[2]] = b[2] }
    /nombre=primer_cuadro_audible/ { split($4, a, "="); split($5, b, "="); sounded[a[2]] = b[2] }
    END {
      for (c in wait) {
        class = (wait[c] > 50000000) ? "sobrecarga" : "normal"
        n[class]++; ma[class] += wait[c] / 1e6
        if (wait[c] / 1e6 > mx[class]) mx[class] = wait[c] / 1e6
        if ((c in started) && (c in sounded)) { l[class] += (sounded[c] - started[c]) / 1e6; m[class]++ }
      }
      for (k in n)
        printf "%s: causas_%s=%d atraso_medio_ms=%.1f atraso_max_ms=%.1f audibles=%d latencia_audible_media_ms=%.1f\n", e, k, n[k], ma[k] / n[k], mx[k], m[k], (m[k] ? l[k] / m[k] : 0)
    }' "$output_result"
  echo "$accessible_label: focos=$focuses reemplazados=${replaced:-0} dichos=$sayings ultimo_dicho=$last_said segundos_dichos=$seconds descartes_sobrecarga=$drops rechazadas=$declined_items"
  [ "$((focuses + ${replaced:-0}))" -eq "$events" ] || fail_operation "$accessible_label got $focuses focuses of $events"
  # a phrase that was only prepared is silence for the user
  grep -Eq "^marca: .*nombre=primer_cuadro_audible causa=$last_said( |\$)" "$output_result" ||
    fail_operation "$accessible_label: the last focus was not heard"
  R_LATE=$(sed -n 's/^despertar_bus: causa=\([0-9]*\) nanos=\([0-9]*\).*/\1 \2/p' "$output_result" |
    awk -v last="$last_said" '$2 > 50000000 { late++; if ($1 == last) mine = 1 } END { print late + 0, mine + 0 }')
  R_REPLACED=${replaced:-0}; R_FOCUSES=$focuses; R_SAYINGS=$sayings; R_LAST=$last_said; R_DISCARDED=$drops
}

# 1. Without overload the counter stays at zero and all focus events are spoken.
test_operation sin-carga frio 40 100 ""
[ "$R_DISCARDED" = 0 ] || fail_operation "without overload there were $R_DISCARDED discards"
[ "$R_REPLACED" = 0 ] || fail_operation "without overload $R_REPLACED focuses were replaced"
[ "$R_SAYINGS" = "$R_FOCUSES" ] || fail_operation "without overload $R_SAYINGS phrases of $R_FOCUSES focuses"
sed -n 's/^dicho: causa=\([1-9][0-9]*\).*/\1/p' "$directory/sin-carga.txt" | awk '$1 != NR { exit 1 }' ||
  fail_operation "without overload some focus was not said, or was said out of its place"

# 2. Core stopped for 400 ms with the first stage having text (hot mirror): the second stage of the
#    lagged focus is discarded and counted, and the last focus is spoken.
test_operation pausa-caliente caliente 40 150 "--detener-nucleo-ms 400"
[ "$R_DISCARDED" -ge 1 ] || fail_operation "with the core stopped the counter of discards did not go up"
[ "$R_LAST" = "$R_FOCUSES" ] || fail_operation "the last focus was not said under overload"
[ "${R_LATE% *}" -ge 1 ] || fail_operation "with the core stopped no focus came late"

# 3. Core stopped with the last focus lagged and the first stage empty (cold mirror): its second
#    stage is the only announcement and is not discarded; the last focus is spoken.
test_operation ultimo-atrasado-frio frio 3 150 "--detener-nucleo-ms 400"
[ "$R_LAST" = "$R_FOCUSES" ] || fail_operation "the last late focus was silent (last one said $R_LAST of $R_FOCUSES)"
[ "${R_LATE#* }" = 1 ] || fail_operation "the last focus did not come late, and the test says nothing about it"
[ "$R_DISCARDED" = 0 ] || fail_operation "the only announcement of a focus was discarded ($R_DISCARDED discards)"

# 4. CPU load on the same processor as the core, if requested.
if [ "$loading" -gt 0 ]; then
  # The core of the reader goes to the processor of the loads, and not to the one it would choose.
  cpu_core=$(python3 -c 'import os; print(max(os.sched_getaffinity(0)))') || exit 1
  taskset -c "$cpu_core" true 2>/dev/null || fail_operation "processor $cpu_core cannot be used for the load"
  i=0
  while [ "$i" -lt "$loading" ]; do
    taskset -c "$cpu_core" sh -c ': >"$1"; while :; do :; done' carga "$signals/$i" &
    pids="$pids $!"
    i=$((i + 1))
  done
  # Without every load from the start to the end, the run says nothing about them.
  i=0
  waited=0
  while [ "$i" -lt "$loading" ]; do
    if [ -e "$signals/$i" ]; then i=$((i + 1)); continue; fi
    [ "$waited" -lt 100 ] || fail_operation "load $i did not start"
    sleep 0.1
    waited=$((waited + 1))
  done
  test_operation con-carga caliente 40 100 "--core-cpu $cpu_core"
  grep -q "^afinidad: fijada=1 cpu=$cpu_core " "$directory/con-carga.txt" ||
    fail_operation "the core is not on processor $cpu_core, that of the load"
  for pid in $pids; do
    kill -0 "$pid" 2>/dev/null || fail_operation "a load ended before the measurement"
  done
  # shellcheck disable=SC2086 # several processes
  kill $pids 2>/dev/null
  pids=
  [ "$R_LAST" = "$R_FOCUSES" ] || fail_operation "with a load on the CPU the last focus was not said"
fi
echo "passed: under overload the last focus is said, and the second part is discarded and counted"
