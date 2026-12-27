#!/usr/bin/env bash
set -euo pipefail

# Reuse the private browser and its application-side arrow counters.
fixture=$(cd "$(dirname "$0")/../web-modes" && pwd)
output=$(realpath -e "$2")
python3 - "$fixture/test-web-mode-policy.sh" "$output/browser.sh" <<'PY'
from pathlib import Path
import shlex
import sys

# Replace the navigation plan while retaining the existing launcher.
source = Path(sys.argv[1]).read_text()
source = source.replace('fixture=$(cd "$(dirname "$0")" && pwd)', "fixture=" + shlex.quote(str(Path(sys.argv[1]).parent)))
start = source.index("    plan = (")
end = source.index("    driver.with_reader(fifo, driver.KEY_Q)", start)
source = source[:start] + '''    driver.transmit_message(fifo, "tecla FFC5")
    driver.wait_until_ready(3800)
    driver.with_reader(fifo, 0xFF08)
    driver.wait_until_ready(2000)
    # A modifier alone must leave the next ordinary key available.
    driver.transmit_message(fifo, "tecla FFE1")
    driver.wait_until_ready(600)
    for _ in range(2):
        driver.transmit_message(fifo, "tecla FF54")
        driver.wait_until_ready(1700)
    driver.transmit_message(fifo, "tecla FFC6")
    driver.wait_until_ready(2500)
''' + source[end:]
Path(sys.argv[2]).write_text(source[:source.index('python3 - "$BLINDTEXT_REGISTRAR_DICHOS"')])
PY
bash "$output/browser.sh" "$1" "$2" "$3" "${4:-firefox}"

# The browser handles one Down and the reader handles the other.
awk '
    /La próxima tecla va a la aplicación\./ { count++ }
    /La corriente baja despacio\./ && count == 1 { read = 1 }
    /Flechas de la página 1, 0, 0, 0\./ && read { found = 1 }
    /Lector cerrado\./ && found { result = 1 }
    END { exit count != 1 || !result }
' "$output/modes.speech"
