#!/usr/bin/env bash
set -euo pipefail

# Run the GTK3 form with the common Wayland fixture.
worktree=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
fixture=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$worktree"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
ln -s "$fixture/ancestor-focus.py" "$lab/test-application-gtk.py"
export BLINDTEXT_SCRIPTS="$worktree/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/focus.speech"

# Ask where focus is after the redundant claim and then move it.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Allow each phrase to finish before issuing the next key.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(1000)
    driver.note(steps_file, "show-alert")
    driver.transmit_message(fifo, "tecla FFC7")
    driver.wait_until_ready(1500)
    driver.note(steps_file, "parent-claim")
    driver.transmit_message(fifo, "tecla FFC5")
    driver.wait_until_ready(1400)
    driver.note(steps_file, "describe-focus")
    driver.with_reader(fifo, driver.TABULATOR)
    driver.wait_until_ready(1500)
    driver.note(steps_file, "parent-grab")
    driver.transmit_message(fifo, "tecla FFC6")
    driver.wait_until_ready(1400)
    driver.with_reader(fifo, driver.KEY_Q)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Assert the provider's focus transitions and record the speech.
timeout -k 10s 140s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$worktree/target/debug/blindtext}" --salida "$output/focus" >"$output/focus.log" 2>&1
grep -Fxq 0 "$output/focus.estado"
grep -Fx 'parent-claim child-focused=1' "$output/focus.app.log"
grep -Fx 'parent-grab child-focused=0' "$output/focus.app.log"
grep -Fx 'alert-shown child-focused=1' "$output/focus.app.log"
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS" >"$output/focus.spoken"
grep -Fxq 'Lector cerrado.' "$output/focus.spoken"
cat "$output/focus.spoken"
if [[ ${4:-verify} == verify ]]; then
    test "$(grep -Fc 'Título de la nota' "$output/focus.spoken")" -ge 2
    test "$(grep -Ec 'Grupo de edición, panel$' "$output/focus.spoken")" -eq 1
    test "$(grep -Fc 'Guardado sin errores' "$output/focus.spoken")" -eq 1
    python3 -I "$worktree/scripts/acceptance/lib/judge.py" ancestor-focus "$BLINDTEXT_REGISTRAR_DICHOS" "$output/focus"
fi
