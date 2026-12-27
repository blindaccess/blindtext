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
cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS"

# The six texts and the six lines must all be said once, in the order of the page.
python3 -I - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
import sys

said = [line.partition("\t")[2] for line in Path(sys.argv[1]).read_text().splitlines()]
for start, end in (("Falta el ", " dato."), ("Llegó el ", " mensaje.")):
    found = [phrase[len(start):-len(end)] for phrase in said if phrase.startswith(start) and phrase.endswith(end)]
    if found != ["primer", "segundo", "tercer", "cuarto", "quinto", "sexto"]:
        raise SystemExit(f"wrong order of «{start}»: {found}")
# The words on both sides of the link belong to one change, so all of them are said.
places = " ".join(phrase for phrase in said if "Quedan" in phrase or "lugares" in phrase)
if places.count("Quedan") != 1 or places.count("tres") != 1 or places.count("lugares libres") != 1:
    raise SystemExit(f"the words around the link: {places!r}")
PY
