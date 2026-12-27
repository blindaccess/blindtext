#!/usr/bin/env bash
# Go from one GTK3 window to another with quick Alt+Tab, come back to the only one that there is,
# or let six windows open by themselves.
# The recorded sound tells whether each window is heard whole: the journal also has the phrases
# that the desktop cut.
# Usage: check-window-switch.sh <repository> <new output folder> [insert|caps] [switch|single|open]
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/switch.speech"
export WINDOW_MODE="${4:-switch}"
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/test-application-gtk.py" <<'PY'
import os
import subprocess
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk


# Open another window from its own process.
def open_window(name):
    with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
        steps.write(f"{time.monotonic_ns()} tap-{name}\n")
    subprocess.Popen([sys.executable, __file__], env=dict(os.environ, OTHER_WINDOW=name))
    return False


# One more window from the start, or six that come later.
other = os.environ.get("OTHER_WINDOW")
if not other and os.environ["WINDOW_MODE"] == "switch":
    subprocess.Popen([sys.executable, __file__], env=dict(os.environ, OTHER_WINDOW="Agenda"))
elif not other and os.environ["WINDOW_MODE"] == "open":
    for number, name in enumerate(("Agenda", "Buzones", "Cuentas", "Deberes", "Escritos", "Facturas")):
        GLib.timeout_add(6000 + 4000 * number, open_window, name)
window = Gtk.Window(title=other or "Cartas")
entry = Gtk.Entry()
entry.get_accessible().set_name("Campo largo de " + (other or "Cartas"))
window.add(entry)
window.connect("destroy", Gtk.main_quit)
window.show_all()
entry.grab_focus()
if not other:
    with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
        steps.write(f"{time.monotonic_ns()} texto-ventana\n")
Gtk.main()
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Tap Alt+Tab six times, with room to hear each window.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(6000)
    if os.environ["WINDOW_MODE"] == "open":
        driver.wait_until_ready(25000)
        return
    for tap in range(6):
        driver.note(steps_file, f"tap-{tap}")
        for order in ("pulsar FFE9", "tecla FF09", "soltar FFE9"):
            driver.transmit_message(fifo, order)
        driver.wait_until_ready(4000)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 120s "$lab/measure-text.sh" --modo pasos --tecla-lector "${3:-insert}" --voz espeak \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$lab/live" >"$lab/live.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -n 3 "$lab/live.log"; exit "$measured"; }
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS"
# After each window there must be one long stretch: the title, the name, the role and the state.
python3 -I - "$lab" <<'PY'
from pathlib import Path
import re
import sys

lab = Path(sys.argv[1])
sounds = [tuple(map(int, re.findall(r"=(\d+)", line))) for line in (lab / "live.tramos").open()]
taps = [int(line.split()[0]) for line in (lab / "live.pasos").open() if "tap-" in line]
lengths = []
for start in taps:
    inside = [(first, last) for first, last in sounds if start < first < start + 4_000_000_000]
    lengths.append((inside[-1][1] - inside[0][0]) / 1e9 if inside else 0.0)
print("seconds heard for each window:", " ".join(f"{length:.2f}" for length in lengths))
heard = sum(length > 2.5 for length in lengths)
print(f"windows heard whole: {heard} of {len(taps)}")
raise SystemExit(0 if taps and heard == len(taps) else 1)
PY
