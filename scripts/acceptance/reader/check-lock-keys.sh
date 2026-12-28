#!/usr/bin/env bash
# Press Caps Lock and Num Lock twice each, and hear the new state of each one.
# Usage: check-lock-keys.sh <repository> <new output folder>
set -euo pipefail
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/locks.speech"
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")
NUM_LOCK = 0xFF7F


# Change each lock and leave it as it was.
def steps(fifo, _steps_file, _interval_ms):
    driver.wait_until_ready(2500)
    for key in (driver.LOCK_UPPERCASE, driver.LOCK_UPPERCASE, NUM_LOCK, NUM_LOCK):
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(1800)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 100s "$lab/measure-text.sh" --modo pasos --tecla-lector insert \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$lab/live" >"$lab/live.log" 2>&1 ||
    { tail -5 "$lab/live.log"; exit 1; }
heard=$(cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS" | grep '^Bloq')
echo "$heard"
[ "$heard" = "Bloq Mayús activado.
Bloq Mayús desactivado.
Bloq Num activado.
Bloq Num desactivado." ]
