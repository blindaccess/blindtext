#!/usr/bin/env bash
set -euo pipefail

# Use a fresh browser profile with a local synthetic password form.
root=$(realpath -e "$1")
output=$(realpath -e "$2")
profile=$3
export LIVE_BROWSER=$4 ATSPI_DISABLE_P2P=1
case "$LIVE_BROWSER" in firefox|chromium) ;; *) exit 2 ;; esac
export BLINDTEXT_SCRIPTS="$root/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/reader.speech"
export LIVE_REGION_BROWSER="$root/scripts/acceptance/live-regions/live-region-browser.py"
lab="$output/lab"
mkdir "$lab"
for source in "$root"/scripts/*; do
    case ${source##*/} in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

# Confirm edits by exposing a fixed label only after the expected sequence.
cat >"$lab/form.html" <<'HTML'
<!doctype html>
<html lang="en">
<title>Private input</title>
<input aria-label="Before" autofocus>
<input id="secret" type="password" autocomplete="new-password" aria-label="Access code">
<input id="after" aria-label="Incomplete">
<script>
const secret = document.getElementById("secret");
const after = document.getElementById("after");
const lengths = [];
secret.addEventListener("input", () => {
    lengths.push(secret.value.length);
    if (lengths.join() === "1,2,3,2") after.setAttribute("aria-label", "Complete");
});
</script>
</html>
HTML

# Open the page with the shared offline browser launcher.
cat >"$lab/test-application-gtk.py" <<'PY'
import os
from pathlib import Path

page = Path(__file__).with_name("form.html").resolve()
os.execv("/usr/bin/python3", ["python3", os.environ["LIVE_REGION_BROWSER"], str(page)])
PY

# Exercise echo in the adjacent entries and deletion in the protected entry.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Keep every change separate and exit through the selected reader shortcut.
def steps(fifo, stream, interval_ms):
    driver.wait_until_ready(11000)
    for key in (ord("x"), driver.TABULATOR, ord("a"), ord("b"), ord("c"),
                driver.BACKSPACE, driver.TABULATOR, ord("z")):
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(interval_ms)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1200)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Require the password role, actual input, silent editing and working plain echo.
timeout -k 10s 100s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --intervalo-ms 1400 --binario "${READER:-$root/target/debug/blindtext}" --salida "$output/run" >"$output/driver.log" 2>&1
grep -Fxq 0 "$output/run.estado"
python3 - "$BLINDTEXT_REGISTRAR_DICHOS" <<'PY'
from pathlib import Path
import sys

speech = [line.split("\t", 1)[1] for line in Path(sys.argv[1]).read_text().splitlines()]
index = next(i for i, text in enumerate(speech) if "Access code" in text and "contraseña" in text)
assert "x" in speech[:index], speech
assert "Complete" in speech[index + 1], speech
assert "z" in speech[index + 2:], speech
assert speech[-1] == "Lector cerrado.", speech
PY
