#!/usr/bin/env bash
# Say all over a sentence of 9,000 characters in a GTK3 editor, and jump forward and back through its parts.
# Usage: check-long-sentence.sh <repository> <new output folder>
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/sentence.speech"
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
from gi.repository import Gtk

# One sentence that does not fit in a phrase, between two short ones.
words = " ".join(f"dato{number}" for number in range(1, 1101))
window = Gtk.Window(title="Oración larga")
view = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD)
view.get_buffer().set_text(f"Primera oración. Lista de {words}. Última oración.")
view.get_buffer().place_cursor(view.get_buffer().get_start_iter())
window.set_default_size(800, 500)
window.add(view)
window.connect("destroy", Gtk.main_quit)
window.show_all()
view.grab_focus()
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


# Read everything, go to the last part of the sentence, back to the first one, and forward to the end.
def steps(fifo, steps_file, _interval_ms):
    jumps = (("next", driver.RIGHT, 3), ("back", driver.LEFT, 3), ("again", driver.RIGHT, 4))
    keys = [("read", driver.DOWN)]
    keys += [(f"{name}-{turn}", key) for name, key, times in jumps for turn in range(1, times + 1)]
    for name, key in keys:
        driver.wait_until_ready(2500)
        driver.note(steps_file, name)
        driver.with_reader(fifo, key)
    driver.wait_until_ready(3000)
    driver.note(steps_file, "close")
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY
timeout -k 10s 150s "$lab/measure-text.sh" --modo pasos --tecla-lector insert \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$lab/live" >"$lab/live.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -3 "$lab/live.log"; exit "$measured"; }
# Only the ends of each phrase, which are thousands of characters long.
awk -F '\t' '{ text = $2; if (length(text) > 60) text = substr(text, 1, 28) " … " substr(text, length(text) - 28); print $1 "\t" length($2) "\t" text }' "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" long-sentence "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
