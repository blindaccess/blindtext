#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Prepares Chromium and the event channel in the reader's session.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
source_dir=$(cd "$(dirname "$0")" && pwd)
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
ln -s "$source_dir/minimized-window-browser.py" "$lab/test-application-gtk.py"
export BLINDTEXT_SCRIPTS="$code/scripts"
export WINDOW_DEVTOOLS="$code/docs/mediciones/2026-11-30-eventos-de-ventana/sonda-estados-chromium.py"
export BLINDTEXT_REGISTRAR_DICHOS="$output/minimized.speech"

# Keeps the browser's focus and requests both changes.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
from pathlib import Path
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Requests minimize and restore separately.
def steps(fifo, steps_file, _interval_ms):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    driver.wait_until_ready(7000)
    for state in ("minimized", "normal"):
        driver.note(steps_file, state)
        (runtime / ("request-" + state)).touch()
        driver.wait_until_ready(2600)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Verifies the browser signals and the order of the utterances.
timeout -k 10s 130s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/minimized" >"$output/minimized.log" 2>&1
grep -Fxq 0 "$output/minimized.estado"
grep -Fxq 'window minimized' "$output/minimized.app.log"
grep -Fxq 'window normal' "$output/minimized.app.log"
grep -Eq '^atspi .* Minimize ' "$output/minimized.app.log"
grep -Eq '^atspi .* Restore ' "$output/minimized.app.log"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
import sys

said = [line.split("\t", 1)[1] for line in Path(sys.argv[1]).read_text().splitlines()]
expected = ("Resultado visible", "ventana minimizada", "ventana restaurada", "Lector cerrado.")
start = 0
for phrase in expected:
    start = next(index + 1 for index, line in enumerate(said[start:], start) if phrase in line)
assert sum("ventana minimizada" in line for line in said) == 1, said
assert sum("ventana restaurada" in line for line in said) == 1, said
print("\n".join(said))
PY
