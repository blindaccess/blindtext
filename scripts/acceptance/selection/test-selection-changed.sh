#!/usr/bin/env bash
set -euo pipefail

# Change the choice of a closed GTK3 combo box with the arrows, and log what the reader says.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
lab="$output/lab"
mkdir -p "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -sf "$source" "$lab/" ;;
    esac
done
export BLINDTEXT_REGISTRAR_DICHOS="$output/selection.speech"
: >"$BLINDTEXT_REGISTRAR_DICHOS"
# Logs the AT-SPI events around the combo box, to see which one carries the new choice.
cat >"$lab/listen.py" <<'PY'
import os
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

out = open(os.environ["SELECTION_EVENTS"], "a", buffering=1)


# Writes one line per event with its source and parent.
def seen(event):
    try:
        source = event.source
        parent = source.get_parent()
        out.write(f"{event.type} {source.get_role_name()} {source.get_name()!r} "
                  f"parent={parent.get_role_name() if parent else None} "
                  f"{parent.get_name() if parent else ''!r} {event.detail1} {event.any_data!r}\n")
    except Exception as error:
        out.write(f"{event.type} error {error}\n")


listener = Atspi.EventListener.new(seen)
for kind in ("object:state-changed", "object:selection-changed", "object:property-change:accessible-name",
             "object:active-descendant-changed", "object:children-changed", "object:visible-data-changed"):
    listener.register(kind)
Atspi.event_main()
PY
export SELECTION_EVENTS="$output/selection.events"

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

# A closed combo box whose choice changes with the arrows while focus stays on it.
window = Gtk.Window(title="Banco de selección")
combo = Gtk.ComboBoxText()
for fruit in ("Pera", "Manzana", "Naranja"):
    combo.append_text(fruit)
combo.set_active(0)
combo.get_accessible().set_name("Fruta")
window.add(combo)
window.connect("destroy", Gtk.main_quit)
window.show_all()
combo.grab_focus()
import subprocess
subprocess.Popen(["/usr/bin/python3", os.path.join(os.path.dirname(__file__), "listen.py")])
time.sleep(2)
with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
Gtk.main()
PY

python3 - "$code" "$lab" <<'PY'
from pathlib import Path
from sys import argv

code, lab = map(Path, argv[1:])
driver = (code / "scripts/drive-text.py").read_text()
start = driver.index("def steps(")
end = driver.index("def arrows(", start)
sequence = '''# Moves the choice down twice and up once.
def steps(fifo, file_item, interval_ms):
    wait_until_ready(4000)
    for name, key in (("down-1", "FF54"), ("down-2", "FF54"), ("up-1", "FF52")):
        note(file_item, name)
        transmit_message(fifo, "tecla " + key)
        wait_until_ready(1500)


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

timeout -k 10s 120s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/selection" >"$output/selection.log" 2>&1
grep -Fxq 0 "$output/selection.estado"

# Prints what the reader said, in order.
cut -f2 "$output/selection.speech"
# Each arrow must name the new choice once.
python3 - "$output/selection.speech" <<'CHECK'
from sys import argv

said = [line.split("\t", 1)[-1] for line in open(argv[1], encoding="utf-8").read().splitlines()]
choices = [line for line in said if line in ("Pera", "Manzana", "Naranja")]
if choices != ["Manzana", "Naranja", "Manzana"]:
    raise SystemExit(f"error: the choices said were {choices}")
print("ok: each arrow named the new choice")
CHECK
