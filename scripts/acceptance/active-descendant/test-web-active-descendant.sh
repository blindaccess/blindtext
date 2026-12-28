#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Opens an ARIA list and two images in the browser.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
export LIVE_BROWSER=$4
case "$LIVE_BROWSER" in firefox|chromium) ;; *) exit 2 ;; esac
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
export BLINDTEXT_SCRIPTS="$code/scripts" ATSPI_DISABLE_P2P=1
export BLINDTEXT_REGISTRAR_DICHOS="$output/document.speech"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"
fixture=$(cd "$(dirname "$0")" && pwd)
export LIVE_REGION_PAGE="$fixture/active-descendant.html"
export LIVE_REGION_PROBE="$fixture/probe-active-descendant.py"

cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Walks the list and then focuses the image by keyboard.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Changes the descendant three times and leaves the list with Tab.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    for number in range(3):
        driver.note(output, f"descendant-{number + 1}")
        driver.transmit_message(fifo, f"tecla {driver.DOWN:X}")
        driver.wait_until_ready(1450)
    for item in ("image", "exit-button"):
        driver.note(output, item)
        driver.transmit_message(fifo, f"tecla {driver.TABULATOR:X}")
        driver.wait_until_ready(1450)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1800)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Checks the announced descendant and the image's alternative text.
timeout -k 10s 140s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/document" >"$output/document.log" 2>&1
grep -Fxq 0 "$output/document.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PYCODE'
from pathlib import Path
from sys import argv

said = [line.split("\t", 1)[1] for line in Path(argv[1]).read_text().splitlines()]
expected = ["Naranjo", "Olivo", "Sauce", "Mapa del estuario, imagen", "Salir del recorrido"]
pending = iter(said)
for item in expected:
    assert any(item in phrase for phrase in pending), (item, said)
assert all("Adorno oculto" not in phrase for phrase in said), said
print("\n".join(said))
PYCODE
