#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Open the fixture with the browser's own accessibility provider.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/context.speech"
export LIVE_REGION_PAGE="$fixture/web-containers.html"
export LIVE_REGION_PROBE="$fixture/probe-web-context.py"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Start the browser from the private session launcher.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Traverse the document in flat review, then focus the virtual option.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Cross the five containers and inspect the focused virtual index.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    driver.with_reader(fifo, ord("r"))
    driver.wait_until_ready(3000)
    for index in range(20):
        driver.note(output, f"context-line-{index}")
        driver.with_reader(fifo, ord("9"))
        driver.wait_until_ready(1500)
    driver.note(output, "virtual-option")
    driver.transmit_message(fifo, "tecla FFC6")
    driver.wait_until_ready(3000)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1600)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Check the announcements and save the provider attributes.
timeout -k 10s 155s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/context" >"$output/context.log" 2>&1
grep -Fxq 0 "$output/context.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" "$output/context.app.log" <<'PY'
import json
from pathlib import Path
from sys import argv

said = [line.split("\t", 1)[1] for line in Path(argv[1]).read_text().splitlines()]
expected = ("Entrada a navegación", "Entrada a lista", "Salida de lista", "Salida de navegación",
            "Entrada a cita", "Salida de cita", "Entrada a tabla, Horarios del tren. Nombre Salida", "Fila 18, columna 3. Regional Trece", "Salida de tabla",
            "Entrada a formulario", "Salida de formulario", "Valle virtual", "Lector cerrado.")
remaining = iter(said)
for item in expected:
    assert any(item in phrase for phrase in remaining), (item, said)
review = "\n".join(said)
for item in ("Servicios en la costa.", "Servicios en el valle.", "Nombre Salida", "Regional Trece"):
    assert review.count(item) == 1, (item, said)
log = Path(argv[2])
attributes = next(json.loads(line)["virtual"] for line in log.read_text().splitlines()
                  if line.startswith('{"virtual":'))
assert (attributes.get("posinset"), attributes.get("setsize")) == ("23", "90"), attributes
log.with_name("position.json").write_text(json.dumps(attributes, ensure_ascii=False) + "\n")
print("\n".join(said))
PY
python3 -I "$code/scripts/acceptance/lib/judge.py" web-context "$BLINDTEXT_REGISTRAR_DICHOS" "$output/context"
