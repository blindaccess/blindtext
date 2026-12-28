#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Opens the case of suggestions, insertions and deletions in a real browser.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/edits.speech"
export LIVE_REGION_PAGE="$fixture/web-edit-semantics.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Shares the browser launcher already used by the other web benches.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Advances the native focus through the three types and returns to an ordinary control.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Repeats Tab over the page without changing any label.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    for name in ("suggestion", "insertion", "deletion", "end"):
        driver.note(output, name)
        driver.transmit_message(fifo, f"tecla {driver.TABULATOR:X}")
        driver.wait_until_ready(2300)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Requires the reader to name both the change and its role.
timeout -k 10s 115s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/edits" >"$output/edits.log" 2>&1
grep -Fxq 0 "$output/edits.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
from sys import argv

said = [line.split("\t", 1)[1].lower() for line in Path(argv[1]).read_text().splitlines()]
expected = (
    ("sugerencia del itinerario", "sugerencia"),
    ("agregado el tren expreso", "texto insertado"),
    ("suprimido el viaje nocturno", "texto eliminado"),
)
remaining = iter(said)
for name, role in expected:
    assert any(name + ", " + role in phrase for phrase in remaining), (role, said)
assert said[-1] == "lector cerrado.", said
print("\n".join(said))
PY
