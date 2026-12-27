#!/usr/bin/env bash
set -euo pipefail

# Connect the fixture to the common Wayland keyboard and speech harness.
root=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
fixture=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$root"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
ln -s "$fixture/popup-application.py" "$lab/test-application-gtk.py"
export BLINDTEXT_SCRIPTS="$root/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/popup.speech"
export POPUP_EVENT_PROBE="$root/scripts/acceptance/completion/listen-events.py"
export POPUP_WORKTREE="$root" POPUP_EVENT_LOG="$output/popup.events"

# Show help, describe focus and navigate the native tree.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import subprocess
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Give each key its own speech window.
def navigate(fifo, steps_file):
    driver.wait_until_ready(1500)
    for name, key in (("show-popup", 0xFFC5), ("show-plain-panel", 0xFFC6)):
        driver.note(steps_file, name)
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(1600)
    driver.note(steps_file, "describe-entry")
    driver.with_reader(fifo, driver.TABULATOR)
    driver.wait_until_ready(1600)
    for name, key in (("focus-tree", driver.TABULATOR), ("second-row", driver.DOWN),
                      ("third-row", driver.DOWN)):
        driver.note(steps_file, name)
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(1600)
    driver.with_reader(fifo, driver.KEY_Q)


# Capture the provider events without changing its GTK settings.
def steps(fifo, steps_file, _interval_ms):
    with subprocess.Popen([
        sys.executable, os.environ["POPUP_EVENT_PROBE"], os.environ["POPUP_WORKTREE"],
        os.environ["POPUP_EVENT_LOG"], "25",
    ]) as probe:
        try:
            navigate(fifo, steps_file)
        finally:
            probe.terminate()


driver.steps = steps
raise SystemExit(driver.main())
PY

# Keep the speech and provider checks for each reader modifier.
timeout -k 10s 140s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$root/target/debug/blindtext}" --salida "$output/popup" >"$output/popup.log" 2>&1
grep -Fxq 0 "$output/popup.estado"
grep '^popup role=.* related=1 focused=1$' "$output/popup.app.log"
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS" >"$output/popup.spoken"
cat "$output/popup.spoken"
grep -Fxq 'Lector cerrado.' "$output/popup.spoken"
grep -Fq 'Código de entrega' "$output/popup.spoken"
if [[ ${4:-verify} == verify ]]; then
    test "$(grep -Fc 'Usá el código del recibo' "$output/popup.spoken")" -eq 1
    if grep -Fq 'Detalles internos' "$output/popup.spoken"; then exit 1; fi
    grep -Fq 'Código de entrega, texto, editable' "$output/popup.spoken"
    grep -Fq 'Entrega sur' "$output/popup.spoken"
    grep -Fq 'Entrega oeste' "$output/popup.spoken"
fi
