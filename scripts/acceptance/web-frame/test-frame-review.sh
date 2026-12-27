#!/usr/bin/env bash
set -euo pipefail

# Launch the frame fixture with the selected browser.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/frames.speech"
export LIVE_REGION_PAGE="$fixture/frame-page.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Reuse the private browser session.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"], os.environ["LIVE_REGION_PAGE"]])
PY

# Review through an iframe with no focusable children.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Move through every line surrounding the frame.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(10000)
    driver.with_reader(fifo, ord("r"))
    driver.wait_until_ready(2500)
    for index in range(7):
        driver.note(output, f"frame-line-{index}")
        driver.with_reader(fifo, ord("9"))
        driver.wait_until_ready(1100)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Capture speech on the browser's real accessibility bus.
timeout -k 10s 110s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/frames" \
    >"$output/frames.log" 2>&1
grep -Fxq 0 "$output/frames.estado"

# Require the frame's lines once each, between the surrounding paragraphs.
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
import sys

said = [line.split("\t", 1)[1] for line in Path(sys.argv[1]).read_text().splitlines()]
expected = [
    "Before the embedded document.",
    "The river rises on Tuesday.",
    "The harbor reopens on Friday.",
    "After the embedded document.",
]
observed = [line for phrase in said for line in expected if line in phrase]
assert observed == expected, said
assert any("Entrada a marco, River forecast." in phrase for phrase in said), said
assert any("Salida de marco, River forecast." in phrase for phrase in said), said
assert all(phrase.count("River forecast") <= 1 for phrase in said), said
assert said[-1] == "Lector cerrado.", said
print("\n".join(said))
PY
