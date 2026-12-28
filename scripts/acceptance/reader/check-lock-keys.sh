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
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(2500)
    caps, num = driver.LOCK_UPPERCASE, NUM_LOCK
    for name, key in (("caps-on", caps), ("caps-off", caps), ("num-on", num), ("num-off", num)):
        driver.note(steps_file, name)
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(1800)
    driver.note(steps_file, "close")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 100s "$lab/measure-text.sh" --modo pasos --tecla-lector insert \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$lab/live" >"$lab/live.log" 2>&1 ||
    { tail -5 "$lab/live.log"; exit 1; }
cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS"
# A reader that fails while it closes has said the same.
grep -Fxq 0 "$lab/live.estado"
python3 -I "$code/scripts/acceptance/lib/judge.py" lock-keys "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
