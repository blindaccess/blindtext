#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Prepares the local page and the requested browser over the shared bus.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
export LIVE_BROWSER=${4:-firefox}
export ATSPI_DISABLE_P2P=1
case "$LIVE_BROWSER" in
    firefox|chromium) ;;
    *) exit 2 ;;
esac
source_dir=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
export BLINDTEXT_SCRIPTS="$code/scripts"
export LIVE_REGION_PROBE="$source_dir/live-region-probe.py"
export LIVE_REGION_PAGE="$source_dir/live-regions.html"
export LIVE_REGION_BROWSER="$source_dir/live-region-browser.py"
export BLINDTEXT_REGISTRAR_DICHOS="$output/live.speech"

# Chains the browser with the measure-text launcher.
cat >"$lab/test-application-gtk.py" <<'PY'
import os

os.execv("/usr/bin/python3", ["/usr/bin/python3",
        os.environ["LIVE_REGION_BROWSER"],
        os.environ["LIVE_REGION_PAGE"]])
PY

# Changes each region with F8 and then goes through the history with the reader.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Presses F8 per change and the three history keys at the end.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(11000)
    driver.transmit_message(fifo, f"tecla {driver.TABULATOR:X}")
    driver.wait_until_ready(1400)
    for name in ("polite", "duplicate", "urgent", "atomic", "off", "replacement", "removal",
                 "addition", "notice"):
        driver.note(steps_file, name)
        driver.transmit_message(fifo, "tecla FFC5")
        driver.wait_until_ready(1450)
    for name, key in (("last", ord("v")), ("previous", ord(",")), ("next", ord("."))):
        driver.note(steps_file, name)
        driver.with_reader(fifo, key)
        driver.wait_until_ready(1400)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Runs the reader with the requested profile.
timeout -k 10s 160s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/live" >"$output/live.log" 2>&1
grep -Fxq 0 "$output/live.estado"

# Checks courtesy, relevance, atomic context, repeats and history.
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" "$output/live.app.log" <<'PYCODE'
import json
from pathlib import Path
import sys

said = [line.split("\t", 1)[1] for line in Path(sys.argv[1]).read_text().splitlines()]
expected = [
    "Entrega confirmada.", "Pago recibido.", "Atención inmediata.",
    "Saldo disponible: cinco pesos", "Ficha pendiente.", "Este reemplazo no se añade.",
    "Llegó una ficha nueva.", "Aviso explícito del documento.",
    "Llegó una ficha nueva.", "Este reemplazo no se añade.", "Llegó una ficha nueva.",
    "Lector cerrado.",
]
start = said.index("Entrega confirmada.")
assert any("Banco de regiones vivas, documento web" in phrase for phrase in said[:start]), said

# Checks the role of the document containing the first announced region.
log = Path(sys.argv[2])
records = [json.loads(line) for line in log.read_text().splitlines()
           if line.startswith('{"event":')]
documents = [event["web_document"] for event in records
             if event["payload"] == "Entrega confirmada." and event.get("web_document")]
assert documents and all(document["role"] == 95 for document in documents), documents
assert any(document["name"].startswith("Banco de regiones vivas") for document in documents), documents
log.with_name("web-document.json").write_text(
    json.dumps(documents[0], ensure_ascii=False) + "\n", encoding="utf-8")
assert said[start:] == expected, said
assert not any("silencio" in phrase for phrase in said), said
print("\n".join(said))
PYCODE
# The same phrases in other steps would say that some key had no answer.
python3 -I "$code/scripts/acceptance/lib/judge.py" live-regions "$BLINDTEXT_REGISTRAR_DICHOS" "$output/live"
