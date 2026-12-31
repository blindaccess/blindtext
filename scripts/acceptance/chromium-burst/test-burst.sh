#!/usr/bin/env bash
set -euo pipefail

# Use the shared browser launcher with an isolated local page.
root=$(realpath -e "$1")
output=$(realpath -e "$2")
lab="$output/lab"
mkdir "$lab"
export BLINDTEXT_SCRIPTS="$root/scripts" LIVE_BROWSER=chromium ATSPI_DISABLE_P2P=1
export BLINDTEXT_REGISTRAR_DICHOS="$output/burst.speech"
export LIVE_REGION_BROWSER="$root/scripts/acceptance/live-regions/live-region-browser.py"
export LIVE_REGION_PAGE="$output/burst.html"
for source in "$root"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

# Update two lines while review holds the initial text.
cat >"$LIVE_REGION_PAGE" <<'HTML'
<!doctype html><html lang="en"><title>Travel plan</title>
<button autofocus>Departure</button>
<p id="route">Old route</p><p id="stop">Old stop</p>
<button>Confirm trip</button>
<script>
// Alternate character edits and child replacement across animation frames.
window.addEventListener("keydown", event => {
    if (event.key !== "F8") return;
    const route = document.getElementById("route");
    const stop = document.getElementById("stop");
    let count = 0;
    function update() {
        count += 1;
        route.firstChild.data = count === 20 ? "Forest route" : "Route " + count;
        stop.replaceChildren(count === 20 ? "Lake station" : "Stop " + count);
        stop.setAttribute("aria-label", stop.textContent);
        if (count < 20) requestAnimationFrame(update);
    }
    update();
});
</script></html>
HTML
cat >"$lab/test-application-gtk.py" <<'PY'
import os

# Launch Chromium through the existing accessibility fixture.
os.execv("/usr/bin/python3", ["/usr/bin/python3", os.environ["LIVE_REGION_BROWSER"],
                            os.environ["LIVE_REGION_PAGE"]])
PY

# Navigate before and after the burst and then move keyboard focus.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Refresh the same review without reloading the page.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(9000)
    driver.with_reader(fifo, ord(" "))
    driver.wait_until_ready(2500)
    for name, key in (("line-before", driver.DOWN), ("back", driver.UP), ("burst", 0xFFC5),
                      ("route", driver.DOWN), ("stop", driver.DOWN), ("focus", driver.TABULATOR)):
        driver.note(steps_file, name)
        driver.transmit_message(fifo, f"tecla {key:X}")
        driver.wait_until_ready(1500)
    driver.with_reader(fifo, driver.KEY_Q)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 100s "$lab/measure-text.sh" --modo pasos --tecla-lector "$3" \
    --binario "${READER:-$root/target/debug/blindtext}" --salida "$output/burst" >"$output/burst.log" 2>&1
grep -Fxq 0 "$output/burst.estado"

# Require both final values and the next focus, each one with its own key.
python3 -I "$root/scripts/acceptance/lib/judge.py" chromium-burst "$BLINDTEXT_REGISTRAR_DICHOS" "$output/burst"
