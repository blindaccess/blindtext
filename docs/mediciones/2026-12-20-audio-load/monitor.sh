#!/usr/bin/env bash
set -euo pipefail

# Observe the private graph while preserving the reader PID used for stream linking.
if [[ ${1:-} == diagnostico ]]; then
    : "${BLINDTEXT_PIPEWIRE_PID:?}"
    output=$(readlink /proc/$$/fd/1)
    timeout -k 2 35 pw-top -b -n 25 >"$output.graph" 2>"$output.graph.log" &
    exec "$READER" "$@"
fi

# Repeat the original load fixture with this script as the reader entry point.
export READER=${READER:-"$PWD/target/release/blindtext"}
test -x "$READER"
export ROOT=$(realpath -e "$0")
fixture=$(dirname "$ROOT")
sed 's|^binary=.*|binary="$ROOT"|' "$fixture/check-load.sh" | bash -s -- "$1"
