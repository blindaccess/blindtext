#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Prepare the browser fixture and a private keyboard session.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/fragments.speech"
export LIVE_REGION_PAGE="$fixture/fragment-links.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Open the test page with the browser's real accessibility provider.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"], os.environ["LIVE_REGION_PAGE"]])
PY

# Use browser focus and activation, then read the line at each destination.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Follow two links without leaving the document.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(10000)
    for destination in ("river", "harbor"):
        driver.note(output, destination)
        driver.transmit_message(fifo, "tecla FF09")
        driver.wait_until_ready(1300)
        driver.transmit_message(fifo, "tecla FF0D")
        driver.wait_until_ready(2200)
        driver.with_reader(fifo, 0xFF57)
        driver.wait_until_ready(1300)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Capture the focus announcements and the lines read on request.
timeout -k 10s 105s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/fragments" \
    >"$output/fragments.log" 2>&1
grep -Fxq 0 "$output/fragments.estado"

# Require focus and review to land on each target in activation order.
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
import sys

said = [line.split("\t", 1)[1] for line in Path(sys.argv[1]).read_text().splitlines()]
remaining = iter(said)
for target in ("River destination", "Harbor destination"):
    assert any(target in phrase and "título" in phrase for phrase in remaining), said
    assert any(phrase == target for phrase in remaining), said
assert said[-1] == "Lector cerrado.", said
print("\n".join(said))
PY
