#!/usr/bin/env bash
# Select the text of a field whose cursor event comes just before the answer with that text.
# The question that the event raises must not leave the selection unsaid.
# Usage: check-late-cursor.sh <repository> <new output folder> [insert|caps]
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/cursor.speech"
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py | test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Atk", "1.0")
from gi.repository import Atk, Gtk


# Leave the time of what happens beside the steps of the check.
def note(name):
    with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
        steps.write(f"{time.monotonic_ns()} {name}\n")


class LateCursor(Gtk.EntryAccessible, Atk.Text):
    """The accessible of an entry that tells once more where the cursor is before giving a text."""

    __gtype_name__ = "LateCursor"

    def do_get_text(self, start, end):
        entry = self.get_widget()
        if entry.get_selection_bounds():
            self.emit("text-caret-moved", entry.get_position())
            note("late-cursor")
        text = entry.get_text()
        return text[start:] if end < 0 else text[start:end]


class Field(Gtk.Entry):
    __gtype_name__ = "Field"


Field.set_accessible_type(LateCursor)
window = Gtk.Window(title="Notas")
entry = Field(text="hola mundo")
window.add(entry)
window.connect("destroy", Gtk.main_quit)
window.show_all()
note("texto-ventana")
Gtk.main()
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Select the whole text and leave it, ten times.
def steps(fifo, steps_file, _interval_ms):
    driver.wait_until_ready(6000)
    for turn in range(10):
        driver.note(steps_file, f"leave-{turn}")
        driver.transmit_message(fifo, "tecla FF57")
        driver.wait_until_ready(900)
        driver.note(steps_file, f"select-{turn}")
        for order in ("pulsar FFE1", "tecla FF50", "soltar FFE1"):
            driver.transmit_message(fifo, order)
        driver.wait_until_ready(1500)
    driver.note(steps_file, "close")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1500)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 120s "$lab/measure-text.sh" --modo pasos --tecla-lector "${3:-insert}" --voz espeak \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$lab/live" >"$lab/live.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -n 3 "$lab/live.log"; exit "$measured"; }
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" late-cursor "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
