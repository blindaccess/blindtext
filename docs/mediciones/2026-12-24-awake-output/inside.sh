#!/bin/bash
# Alternate the reader's silent output between running and stopped: inside.sh CHECKOUT OUTPUT BINARY PAIRS SECONDS
code=$1; out=$2; binary=$3; pairs=$4; seconds=$5
"$binary" >"$out/reader.log" 2>&1 & reader=$!
python3 "$code/scripts/link-null-stream.py" $reader >"$out/link.log" 2>&1 || exit 1
sleep 4

# Keep the ports to break and restore the same links.
from=$(pw-link -o | grep "^blindtext:"); mapfile -t to < <(pw-link -i | grep "^blindtext.audio.nulo:")
ticks() { awk '{sub(/.*\) /,""); print $12+$13}' "/proc/$1/stat"; }
note() { echo "$(date +%s.%N) $1 $(ticks $reader) $(ticks "$BLINDTEXT_PIPEWIRE_PID") $(pw-link -l | grep -c '|->')" >>"$out/states"; }
running() { for port in "${to[@]}"; do pw-link "$from" "$port"; done; }
stopped() { for port in "${to[@]}"; do pw-link -d "$from" "$port"; done; }

# Change the order in each pair, so that a slow drift does not favor one state.
running 2>/dev/null
for ((pair = 0; pair < pairs; pair++)); do
  order="running stopped"; ((pair % 2)) && order="stopped running"
  for state in $order; do $state 2>/dev/null; note $state; sleep "$seconds"; note "$state-end"; done
done
kill -TERM $reader; wait $reader; echo "reader exit $?" >>"$out/reader.log"
