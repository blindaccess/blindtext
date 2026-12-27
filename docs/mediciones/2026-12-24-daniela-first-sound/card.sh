#!/bin/bash
# Compare the old and the new pace on the graphics card, inside the container:
# card.sh idle|busy BEFORE AFTER RUNTIME PLUGIN VOICE.json ENCODER DECODER OUTPUT
set -eu
mode=$1 before=$2 after=$3 runtime=$4 plugin=$5 json=$6 encoder=$7 decoder=$8 output=$9
export ORT_DISABLE_TELEMETRY=1
mkdir -p "$output"

# Run one profile on a device and keep its rows.
measure() {
  local name=$1 program=$2 profile=$3
  shift 3
  "$program" "$runtime" "$json" "$encoder" "$decoder" 10 --perfil "$profile" "$@" > "$output/$name.csv"
}

card=(--openvino gpu "$plugin")
if [ "$mode" = idle ]; then
  measure card-before "$before" 2,2,64,128,16 "${card[@]}"
  measure card-after "$after" 2,128,13,100 "${card[@]}"
  measure card-after-speed-5 "$after" 2,128,13,62 "${card[@]}"
  exit
fi

# Four programs that never leave the processor, until the end of the series.
touch "$output/busy"
for _ in 1 2 3 4; do (while [ -e "$output/busy" ]; do :; done) & done
trap 'rm -f "$output/busy"; wait' EXIT
measure card-busy-before "$before" 2,2,64,128,16 "${card[@]}"
measure card-busy-after "$after" 2,128,13,100 "${card[@]}"
measure processor-busy-before "$before" 2,2,64,128,16
measure processor-busy-after "$after" 2,128,13,100
cat /proc/loadavg > "$output/busy-load.txt"
