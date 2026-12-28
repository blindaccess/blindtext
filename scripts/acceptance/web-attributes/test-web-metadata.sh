#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Opens the ARIA controls in a throwaway browser session.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/metadata.speech"
export LIVE_REGION_PAGE="$fixture/web-metadata.html"
export LIVE_REGION_BROWSER="$code/scripts/acceptance/live-regions/live-region-browser.py"

# Uses the shared Firefox and Chromium launcher.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Walks the controls and queries the details of the last relation.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Alternates approaches to check notices without changing the content.
def steps(fifo, output, _interval_ms):
    driver.wait_until_ready(12000)
    for name in ("current", "popup", "invalid", "details"):
        driver.note(output, name)
        driver.transmit_message(fifo, "tecla FFC5")
        driver.wait_until_ready(3400)
    driver.note(output, "where-am-i")
    driver.with_reader(fifo, driver.TABULATOR)
    driver.wait_until_ready(3200)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1500)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Checks the announced meaning and the names of the targets.
timeout -k 10s 115s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/metadata" >"$output/metadata.log" 2>&1
grep -Fxq 0 "$output/metadata.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
from sys import argv

said = [line.split("\t", 1)[1] for line in Path(argv[1]).read_text().splitlines()]
joined = "\n".join(said).lower()
expected = ("viaje vigente", "página actual", "descripción del rol ruta del mes", "atajo alt+t",
            "abrir ayuda", "abre diálogo", "código de reserva", "inválid",
            "el código debe tener seis letras", "condiciones del viaje",
            "el pasaje permite un cambio gratuito", "lector cerrado")
position = 0
for phrase in expected:
    location = joined.find(phrase, position)
    assert location >= 0, (phrase, said)
    position = location + len(phrase)
print("\n".join(said))
PY
