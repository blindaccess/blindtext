#!/usr/bin/env bash
set -euo pipefail

# Use the common private Wayland and keyboard fixture.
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
ln -s "$fixture/information-bar.py" "$lab/test-application-gtk.py"
export BLINDTEXT_SCRIPTS="$worktree/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/banner.speech"

# Show, hide and show again, then close the reader from the entry.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Drive the banner without moving the application focus.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(800)
    for action in ("show", "hide", "show-again"):
        driver.note(steps_file, action)
        driver.transmit_message(fifo, "tecla FFC5")
        driver.wait_until_ready(1200)
    driver.with_reader(fifo, driver.KEY_Q)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Check the real provider's visibility and preserve the reader's phrases.
timeout -k 10s 130s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$worktree/target/debug/blindtext}" --salida "$output/banner" >"$output/banner.log" 2>&1
grep -Fxq 0 "$output/banner.estado"
test "$(grep -Fxc 'visible=1 entry-focused=1' "$output/banner.app.log")" -eq 2
grep -Fxq 'visible=0 entry-focused=1' "$output/banner.app.log"
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS" >"$output/banner.spoken"
grep -Fxq 'Lector cerrado.' "$output/banner.spoken"
cat "$output/banner.spoken"
if [[ ${4:-verify} == verify ]]; then
    python3 -I "$worktree/scripts/acceptance/lib/judge.py" information-bar "$BLINDTEXT_REGISTRAR_DICHOS" "$output/banner"
fi
