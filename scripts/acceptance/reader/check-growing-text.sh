#!/usr/bin/env bash
# Say only what is new in the texts of a page that grow, and the whole text when it is replaced.
# Usage: check-growing-text.sh <repository> <new output folder> [chromium|firefox] [insert|caps]
set -euo pipefail
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export LIVE_BROWSER=${3:-chromium}
profile=${4:-insert}
here=$(cd "$(dirname "$0")" && pwd)
# The page changes from the ninth second on, for forty-two seconds.
export GROWING_WAIT=${GROWING_WAIT:-58000}
export BLINDTEXT_PREFIJO_ATSPI=/usr ATSPI_DISABLE_P2P=1
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/document.speech"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"
export LIVE_REGION_PROBE="$code/scripts/acceptance/web-lines/probe-document-tree.py"
export LIVE_REGION_PAGE=${GROWING_PAGE:-$here/growing-text.html}

# Use the scripts of the project with this page and without any key.
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                              os.environ["LIVE_REGION_PAGE"]])
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Wait for the page to end, and close the reader.
def steps(fifo, _output, _interval_ms):
    driver.wait_until_ready(int(os.environ["GROWING_WAIT"]))
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1800)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 170s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/document" >"$output/document.log" 2>&1 ||
    { tail -5 "$output/document.log"; exit 1; }
# a reader that fails while it closes has said the same
grep -Fxq 0 "$output/document.estado" || { echo "the reader did not end well"; exit 1; }

python3 - "$BLINDTEXT_REGISTRAR_DICHOS" "$output/document.app.log" <<'PY'
from pathlib import Path
import sys

said = [line.split("\t", 1)[1].lstrip("• ") for line in Path(sys.argv[1]).read_text().splitlines()]
numbers = ("one", "two", "three")
expected = [f"{kind} {number}" for kind in ("List", "Clean", "Block", "Line") for number in numbers]
expected += ["The tra", "train leaves", "at", "nine and", "arrives at mid", "midday.", "Free se", "seats left."]
expected += ["Seats: 1", "Seats: 10", "Seats: 10 left"]
start = said.index(expected[0]) if expected[0] in said else 0
heard = [phrase.strip() for phrase in said[start:] if phrase != "Lector cerrado."]
print("\n".join(heard))
raise SystemExit(0 if heard == expected else f"error: the expected phrases were {expected}")
PY
