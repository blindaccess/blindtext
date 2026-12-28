#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Run the category fixture on a local HTTP server in the browser session.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
export LIVE_BROWSER=$4 LIVE_REGION_HTTP=1
case "$LIVE_BROWSER" in firefox|chromium) ;; *) exit 2 ;; esac
fixture=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in drive-text.py|test-application-gtk.py) ;; *) ln -s "$source" "$lab/" ;; esac
done
export BLINDTEXT_SCRIPTS="$code/scripts" ATSPI_DISABLE_P2P=1
export BLINDTEXT_REGISTRAR_DICHOS="$output/categories.speech"
export LIVE_REGION_PAGE="$fixture/structural-categories.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Launch the server and the real browser provider together.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"], os.environ["LIVE_REGION_PAGE"]])
PY

# Exercise the forward, backward, and list commands of each category.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Begin each category after the last element of the preceding one.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(10000)
    driver.with_reader(fifo, ord(" "))
    driver.wait_until_ready(2700)
    for category, key, list_moves in (
        ("heading", "h", 1), ("link", "k", 1), ("form", "f", 2), ("table", "t", 1)
    ):
        driver.note(output, category)
        for _ in range(2):
            driver.transmit_message(fifo, f"tecla {ord(key):X}")
            driver.wait_until_ready(1100)
        driver.combination(fifo, 0xFFE1, ord(key))
        driver.wait_until_ready(1100)
        driver.transmit_message(fifo, "tecla 6F")
        driver.wait_until_ready(1200)
        for _ in range(list_moves):
            driver.transmit_message(fifo, "tecla FF54")
            driver.wait_until_ready(1100)
        driver.transmit_message(fifo, "tecla 6F")
        driver.wait_until_ready(1000)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Record the browser output and the reader's structural announcements.
timeout -k 10s 150s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/categories" \
    >"$output/categories.log" 2>&1
grep -Fxq 0 "$output/categories.estado"
grep -Fq '"GET /structural-categories.html HTTP/1.1" 200' "$output/categories.app.log"

# Require individual jumps and ordered list positions for each category.
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
import sys

said = [line.split("\t", 1)[1] for line in Path(sys.argv[1]).read_text().splitlines()]
remaining = iter(said)
for first, second, count in (
    ("First heading, título", "Second heading, título", 2),
    ("First link, enlace", "Second link, enlace", 2),
    ("First field, campo de texto", "Second field, campo de texto", 3),
    ("First timetable, tabla", "Second timetable, tabla", 2),
):
    for expected in (first, second, first, f"{first}, {count - 1} de {count}",
                     f"{second}, {count} de {count}", "Lista del documento cerrada."):
        assert any(phrase == expected for phrase in remaining), (expected, said)
assert said[-1] == "Lector cerrado.", said
print("\n".join(said))
PY
