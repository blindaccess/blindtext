#!/bin/bash
# Compare the old and the new pace on the processor, in about two minutes:
# processor.sh BEFORE AFTER RUNTIME VOICE.json ENCODER DECODER OUTPUT
set -eu
before=$1 after=$2 runtime=$3 json=$4 encoder=$5 decoder=$6 output=$7
export ORT_DISABLE_TELEMETRY=1
mkdir -p "$output"

# Run one profile and keep its rows.
measure() {
  local name=$1 program=$2 profile=$3
  "$program" "$runtime" "$json" "$encoder" "$decoder" 10 --perfil "$profile" > "$output/$name.csv"
}

measure before-daniela "$before" 2,2,64,128,16
measure before-mixed "$before" 2,10,16,128,16
measure after "$after" 2,128,13,100
measure after-speed-5 "$after" 2,128,13,62
measure after-four-threads "$after" 4,128,13,100
