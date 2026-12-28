#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Opens a static page without an editable focus.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
export LIVE_BROWSER=$4
export WEB_NAVIGATION_TEST=${5:-lines}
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
export LIVE_REGION_PAGE="$fixture/document-lines.html"
export LIVE_REGION_PROBE="$fixture/probe-document-tree.py"

cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Walks the lines from the page and closes the reader.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Uses the button's focus to choose the document, and advances by lines.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    if os.environ["WEB_NAVIGATION_TEST"] == "mode":
        test_modes(fifo, output)
        return
    driver.note(output, "open")
    driver.with_reader(fifo, ord("r"))
    driver.wait_until_ready(2600)
    for number in range(1, 11):
        driver.note(output, f"line-{number}")
        driver.with_reader(fifo, ord("9"))
        driver.wait_until_ready(1200)
        if number == 1:
            driver.note(output, "reader-cursor")
            for key in "56234":
                driver.with_reader(fifo, ord(key))
                driver.wait_until_ready(1300)
    driver.note(output, "browser-focus")
    driver.transmit_message(fifo, "tecla FFC5")
    driver.wait_until_ready(2400)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1800)


# Alternates the arrows' target and checks the confirmation of both modes.
def test_modes(fifo, output):
    driver.note(output, "focus-arrow")
    driver.transmit_message(fifo, f"tecla {driver.DOWN:X}")
    driver.wait_until_ready(2100)
    driver.note(output, "browse")
    driver.with_reader(fifo, ord(" "))
    driver.wait_until_ready(3600)
    driver.transmit_message(fifo, f"tecla {driver.DOWN:X}")
    driver.wait_until_ready(2000)
    driver.note(output, "return-to-focus")
    driver.with_reader(fifo, ord(" "))
    driver.wait_until_ready(2500)
    driver.transmit_message(fifo, f"tecla {driver.DOWN:X}")
    driver.wait_until_ready(2300)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1800)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Requires each paragraph to be read on its own line and in order.
timeout -k 10s 140s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/document" >"$output/document.log" 2>&1
grep -Fxq 0 "$output/document.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" "$output/document.app.log" "$WEB_NAVIGATION_TEST" <<'PY'
import json
from pathlib import Path
from sys import argv

# Looks for the boxes of the two objects that share a line on the page.
def layout_boxes(node):
    if node is None:
        return
    if node["role"] == "paragraph" and (node["text"] or "").startswith("Extremo "):
        yield node["bounds"]
    for child in node.get("children", []):
        yield from layout_boxes(child)


# Checks the logical lines and the union when coordinates arrive.
said = [line.split("\t", 1)[1] for line in Path(argv[1]).read_text().splitlines()]
if argv[3] == "mode":
    expected = ["Flechas entregadas a la página: 1.", "Modo navegación.", "Viaje por la llanura.",
                "Modo foco.", "Flechas entregadas a la página: 2.", "Lector cerrado."]
    observed = [phrase for phrase in said if phrase in expected or phrase.startswith("Flechas entregadas")]
    assert observed == expected, said
    print("\n".join(said))
    raise SystemExit(0)
expected = ["Viaje por la llanura.", "El tren cruza el bosque.", "Termina junto al puente."]
observed = [phrase for phrase in said if any(line in phrase for line in expected)]
assert observed == expected, said
assert all("contenido-secreto" not in phrase for phrase in said), said
tree = next(json.loads(line)["document"] for line in Path(argv[2]).read_text().splitlines()
            if line.startswith('{"document":'))
left, right = layout_boxes(tree)
layout_lines = [phrase for phrase in said if "Extremo " in phrase]
if left and right and left[2] > 0 and right[2] > 0 and left[1] == right[1]:
    assert layout_lines == ["Extremo izquierdo. Extremo derecho."], (left, right, said)
else:
    assert layout_lines == ["Extremo izquierdo.", "Extremo derecho."], (left, right, said)
embedded = "Después de la estación, seguí por el sendero de piedra hasta el puente viejo."
assert [phrase for phrase in said if "sendero de piedra" in phrase or "puente viejo" in phrase] == [embedded], said
assert "El río está tranquilo." in said, said
assert all("\ufffc" not in phrase for phrase in said), said
navigation = [phrase for phrase in said if phrase in ("Viaje", "por", "p", "o")]
assert navigation == ["Viaje", "por", "p", "o", "Viaje"], said
assert "Foco de página conservado." in said, said
print("\n".join(said))
PY
