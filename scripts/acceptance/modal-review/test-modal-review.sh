#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Start the modal fixture with the requested browser and reader key.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
export LIVE_BROWSER=$4
case "$LIVE_BROWSER" in firefox|chromium) ;; *) exit 2 ;; esac
fixture=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in drive-text.py|test-application-gtk.py) ;; *) ln -s "$source" "$lab/" ;; esac
done
export BLINDTEXT_SCRIPTS="$code/scripts" ATSPI_DISABLE_P2P=1
export BLINDTEXT_REGISTRAR_DICHOS="$output/modal.speech"
export LIVE_REGION_PAGE="$fixture/modal-review.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"
export LIVE_REGION_PROBE="$fixture/probe-modal.py"

# Bring up the browser in the private accessibility session.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"], os.environ["LIVE_REGION_PAGE"]])
PY

# Try to move past the dialog's last heading before dismissing it.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Check jumps and the heading list before and after dismissal.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(10000)

    # Send one ordinary key, with a mark before it.
    def press(name, key, wait):
        driver.note(output, name)
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(wait)

    press("open", 0xFF0D, 2600)
    driver.note(output, "browse")
    driver.with_reader(fifo, ord(" "))
    driver.wait_until_ready(2200)
    driver.note(output, "back")
    driver.combination(fifo, 0xFFE1, ord("h"))
    driver.wait_until_ready(1200)
    press("next", ord("h"), 1200)
    press("list", ord("o"), 1800)
    press("list-down", 0xFF54, 1500)
    press("list-close", ord("o"), 1300)
    press("escape", 0xFF1B, 2100)
    press("list-outside", ord("o"), 1500)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Capture the modal heading list and the focus on dismissal.
timeout -k 10s 110s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/modal" \
    >"$output/modal.log" 2>&1
grep -Fxq 0 "$output/modal.estado"

# The modal limits the heading list to its own heading.
cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" modal-review "$BLINDTEXT_REGISTRAR_DICHOS" "$output/modal"
python3 - "$output/modal.app.log" <<'PY'
from pathlib import Path
import json
import sys

events = [json.loads(line) for line in Path(sys.argv[1]).read_text().splitlines()
          if line.startswith("{")]
focus = [event["focus"] for event in events if "focus" in event]
assert focus[-2:] == ["Close review dialog", "Open review dialog"], focus
assert any(event.get("role") == "dialog" and event.get("modal") for event in events), events
PY
