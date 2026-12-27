#!/usr/bin/env bash
set -euo pipefail

# Walk GTK3 controls, flipping each state with F8 twice, and log what the reader says.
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
export BLINDTEXT_REGISTRAR_DICHOS="$output/states.speech"
: >"$BLINDTEXT_REGISTRAR_DICHOS"

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gtk

window = Gtk.Window(title="Banco de estados")
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
window.add(box)

readonly = Gtk.Entry(text="42", editable=False)
readonly.get_accessible().set_name("Legajo")
scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 10, 1)
scale.get_accessible().set_name("Volumen")
link = Gtk.LinkButton.new_with_label("https://example.invalid/", "Inicio")
store = Gtk.ListStore(str)
for city in ("Córdoba", "Corrientes"):
    store.append([city])
completion = Gtk.EntryCompletion(model=store, text_column=0)
city = Gtk.Entry()
city.set_completion(completion)
city.get_accessible().set_name("Ciudad")
enter = Gtk.Button(label="Entrar", can_default=True)
cancel = Gtk.Button(label="Cancelar", can_default=True)
opener = Gtk.Button(label="Abrir aviso")
for widget in (readonly, scale, link, city, enter, cancel, opener):
    box.add(widget)
window.set_default(enter)


# Opens a modal dialog with one button, as a real application would.
def open_notice(_button):
    dialog = Gtk.Dialog(title="Aviso", transient_for=window, modal=True)
    dialog.add_button("Aceptar", Gtk.ResponseType.OK)
    dialog.connect("response", lambda d, _r: d.destroy())
    dialog.show_all()


opener.connect("clicked", open_notice)


# F8 flips the state of the focused control.
def flip(_window, event):
    if event.keyval != Gdk.KEY_F8:
        return False
    focus = window.get_focus()
    if focus is readonly:
        readonly.set_editable(not readonly.get_editable())
    elif focus is scale:
        vertical = scale.get_orientation() == Gtk.Orientation.VERTICAL
        scale.set_orientation(Gtk.Orientation.HORIZONTAL if vertical else Gtk.Orientation.VERTICAL)
    elif focus is link:
        link.set_visited(not link.get_visited())
    elif focus is city:
        city.set_completion(None if city.get_completion() else completion)
    elif focus in (enter, cancel):
        window.set_default(cancel if window.get_default_widget() is enter else enter)
    return True


window.connect("key-press-event", flip)
window.connect("destroy", Gtk.main_quit)
window.show_all()
readonly.grab_focus()
time.sleep(1)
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
sequence = '''STATE_STEPS = ["readonly", "scale", "link", "city", "enter"]


# Flips each control twice, then opens the modal dialog.
def steps(fifo, file_item, interval_ms):
    wait_until_ready(4000)
    for index, name in enumerate(STATE_STEPS):
        if index:
            note(file_item, "focus-" + name)
            transmit_message(fifo, "tecla FF09")
            wait_until_ready(1500)
        for turn in ("off-", "on-"):
            note(file_item, turn + name)
            transmit_message(fifo, "tecla FFC5")
            wait_until_ready(1500)
    note(file_item, "modal")
    transmit_message(fifo, "tecla FF09")
    wait_until_ready(1000)
    transmit_message(fifo, "tecla FF09")
    wait_until_ready(1000)
    transmit_message(fifo, "tecla FF0D")
    wait_until_ready(2500)


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

timeout -k 10s 160s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/states" >"$output/states.log" 2>&1 || true

# Prints what the reader said, in order.
cut -f2 "$output/states.speech"

# The slider must announce each new orientation, and the entry its new editable state.
python3 - "$output/states.speech" <<'PY'
from sys import argv

said = [line.split("\t", 1)[-1] for line in open(argv[1], encoding="utf-8").read().splitlines()]
expected = ["editable", "Volumen, control deslizante", "vertical", "horizontal"]
position = 0
for phrase in expected:
    if phrase not in said[position:]:
        raise SystemExit(f"error: missing «{phrase}» after line {position}")
    position = said.index(phrase, position) + 1
print(f"ok: {len(expected)} state changes in order")
PY
