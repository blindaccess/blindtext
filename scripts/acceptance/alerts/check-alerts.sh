#!/usr/bin/env bash
# Change the notices of a page with F8 and keep what the reader says.
# Usage: check-alerts.sh <repository> <output folder> [insert|caps] [firefox|chromium] [probe]
set -euo pipefail
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
export LIVE_BROWSER=${4:-firefox}
source_dir=$(cd "$(dirname "$0")" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"
export LIVE_REGION_PAGE="$source_dir/alerts.html"
export BLINDTEXT_REGISTRAR_DICHOS="$output/$LIVE_BROWSER-$profile.speech"
if [[ ${5:-} == probe ]]; then
    export LIVE_REGION_PROBE="$source_dir/probe.py" ATSPI_DISABLE_P2P=1
fi

# Put the browser and the keys of this check in the place of the usual ones.
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"], os.environ["LIVE_REGION_PAGE"]])
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")
STEPS = ("inserted", "embedded", "ordinary", "six-texts", "six-children", "shown", "status", "around")


# Press F8 for each change and close the reader at the end.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(11000)
    driver.transmit_message(fifo, f"tecla {driver.TABULATOR:X}")
    driver.wait_until_ready(1400)
    for name in STEPS:
        driver.note(steps_file, name)
        driver.transmit_message(fifo, "tecla FFC5")
        driver.wait_until_ready(6000 if name.startswith("six") else 2500)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY

timeout -k 10s 160s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$lab/live" >"$lab/live.log" 2>&1
# a reader that fails while it closes has said the same
grep -Fxq 0 "$lab/live.estado"
cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS"

# Every change is said once, in its own step and in the order of the page.
python3 -I "$code/scripts/acceptance/lib/judge.py" "alerts-$LIVE_BROWSER" "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
