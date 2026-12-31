#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Opens a page whose buttons change their names just after they take the focus.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/renamed.speech"
export LIVE_REGION_PAGE="$fixture/renamed-focus.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Shares the browser launcher already used by the other web benches.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Goes to each button, which changes later than the one before.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# One Tab for each button, with time to hear its last name.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    for name in (f"button-{number}" for number in range(1, 13)):
        driver.note(output, name)
        driver.transmit_message(fifo, f"tecla {driver.TABULATOR:X}")
        driver.wait_until_ready(3500)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Requires the last name of every button.
timeout -k 10s 115s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/renamed" >"$output/renamed.log" 2>&1
grep -Fxq 0 "$output/renamed.estado"
cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" renamed-focus "$BLINDTEXT_REGISTRAR_DICHOS" "$output/renamed"
