#!/usr/bin/env bash
set -euo pipefail

# Run from the repository root inside the VM verification lock.
output=$(realpath -e "$1")
binary=$PWD/target/release/blindtext
test -x "$binary"
workers=()

# Reap only the load generators started by this run.
cleanup() {
    for pid in "${workers[@]}"; do
        kill "$pid" 2>/dev/null || true
        wait "$pid" || true
    done
}
trap cleanup EXIT

# Keep the default graph settings and exercise real GTK focus transitions.
capture() {
    timeout -k 10s 110s scripts/speak-focus-tests.sh --eventos 60 \
        --binario "$binary" --prefijo-atspi "$HOME/.local/opt/blindtext" \
        --salida "$output/$1.txt" > "$output/$1.log" 2>&1
    grep -E '^(audio_cortes|cuanto_efectivo|focos):' "$output/$1.txt"
}

# Saturate each guest CPU with a bounded job at the reader's priority.
capture idle
for ((index=0; index<$(nproc); index++)); do
    timeout 130s bash -c 'while :; do :; done' &
    workers+=("$!")
done
capture loaded
for pid in "${workers[@]}"; do
    kill -0 "$pid"
done

# Both callback counters must remain zero.
for series in idle loaded; do
    grep -Eq '^audio_cortes: subcorridas=0 tardios=0 .*defecto=no$' "$output/$series.txt"
done
