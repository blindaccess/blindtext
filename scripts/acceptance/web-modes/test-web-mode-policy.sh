#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Opens a document with links and an editable region in the private session.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
export LIVE_BROWSER=$4
case "$LIVE_BROWSER" in firefox|chromium) ;; *) exit 2 ;; esac
fixture=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
export BLINDTEXT_SCRIPTS="$code/scripts" ATSPI_DISABLE_P2P=1
export BLINDTEXT_REGISTRAR_DICHOS="$output/modes.speech"
export LIVE_REGION_PAGE="$fixture/web-mode-controls.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Uses the same isolated launcher as the live-region tests.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Operates the browser and the reader from the virtual keyboard.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Changes the focus, checks the editing and sets both modes.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    plan = (
        ("link", 0xFFC5, 3800),
        ("browse-arrow", driver.DOWN, 1700),
        ("editor", 0xFFC5, 2500),
        ("editor-arrow", driver.DOWN, 600),
        ("editor-caret", driver.LEFT, 750),
        ("insert-text", ord("x"), 1700),
        ("pin-browse", "toggle", 4000),
        ("pinned-browse-arrow", driver.DOWN, 1700),
        ("second-link", 0xFFC5, 2400),
        ("pinned-link-arrow", driver.DOWN, 1700),
        ("pin-focus", "toggle", 2500),
        ("pinned-focus-arrow", driver.DOWN, 1100),
        ("third-link", 0xFFC5, 2500),
        ("pinned-next-arrow", driver.DOWN, 1100),
        ("report", 0xFFC6, 3000),
    )
    for name, key, delay in plan:
        driver.note(output, name)
        if key == "toggle":
            driver.with_reader(fifo, ord(" "))
        else:
            driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(delay)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1700)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Requires the edited text, the arrows' target and the audible signals.
timeout -k 10s 140s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/modes" >"$output/modes.log" 2>&1
grep -Fxq 0 "$output/modes.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
from sys import argv

said = [line.split("\t", 1)[1] for line in Path(argv[1]).read_text().splitlines()]
assert "La corriente baja despacio." in said, said
# the notice of the debug mode is not a change of mode
assert [phrase for phrase in said if phrase in ("Modo navegación.", "Modo foco.")] == [
    "Modo navegación.", "Modo foco.",
], said
assert any("Texto abxc. Flechas de la página 0, 1, 1, 1. Con foco fijado." in phrase for phrase in said), said
assert said[-1] == "Lector cerrado.", said
print("\n".join(said))
PY
python3 "$fixture/check-web-mode-tones.py" "$output/modes" >"$output/tonos.json"
