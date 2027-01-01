#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Review a window of its own in GTK 4, or a page in Chromium, and check what the reader says.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
lab="$output/scripts"
mkdir "$lab"
for file in "$code"/scripts/*; do
    name=${file##*/}
    case "$name" in
        test-application-gtk.py|drive-text.py) ;;
        *) ln -s "$file" "$lab/$name" ;;
    esac
done
export BLINDTEXT_REGISTRAR_DICHOS="$output/review.dichos"
export REVIEW_SCRIPTS="$code/scripts"
export REVIEW_SCREEN="$output/review.screen"
export REVIEW_CHROMIUM=${4:-}

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time
from pathlib import Path

fixture = os.environ["REVIEW_CHROMIUM"]
if fixture:
    profile = Path(os.environ["XDG_RUNTIME_DIR"]) / "chromium-profile"
    with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
        steps.write(f"{time.monotonic_ns()} texto-ventana\n")
    os.execvp("chromium", [
        "chromium", "--ozone-platform=wayland", "--force-renderer-accessibility",
        "--disable-gpu", "--kiosk", "--no-first-run", "--no-default-browser-check",
        f"--user-data-dir={profile}", Path(fixture).as_uri(),
    ])

import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk

steps = Path(os.environ["PASO_ARCHIVO"])
screen = Path(os.environ["REVIEW_SCREEN"])

def write(file, line):
    with file.open("a", encoding="utf-8") as output:
        print(line, file=output)

def open_window(application):
    window = Gtk.ApplicationWindow(application=application, title="Prueba de revisión")
    window.set_default_size(480, 220)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    frame = Gtk.ScrolledWindow(vexpand=True)
    view = Gtk.TextView(accepts_tab=False, left_margin=24)
    buffer = view.get_buffer()
    lines = [f"Renglón {n:02d} faro" for n in range(1, 71)]
    lines[1] = ""
    buffer.set_text("\n".join(lines))
    buffer.place_cursor(buffer.get_start_iter())
    frame.set_child(view)
    password = Gtk.PasswordEntry()
    password.set_text("clave privada de ensayo")
    box.append(frame)
    box.append(password)
    window.set_child(box)

    def scroll(row):
        exists, place = buffer.get_iter_at_line(row - 1)
        assert exists
        adjustment = frame.get_vadjustment()
        adjustment.set_value(view.get_iter_location(place).y)
        visible, _y = view.get_line_at_y(view.get_visible_rect().y)
        write(screen, f"view {visible.get_line() + 1} cursor {buffer.props.cursor_position}")

    def keys(_controller, key, _code, _state):
        if key in (Gdk.KEY_F6, Gdk.KEY_F7):
            view.grab_focus()
            GLib.timeout_add(200, lambda: (scroll(36 if key == Gdk.KEY_F6 else 2), False)[1])
            return True
        if key in (Gdk.KEY_r, Gdk.KEY_End):
            write(screen, "shortcut that reached the application")
        return False

    def note_focus(_controller, name):
        write(screen, f"focus {name} cursor {buffer.props.cursor_position}")

    controller = Gtk.EventControllerKey()
    controller.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
    controller.connect("key-pressed", keys)
    window.add_controller(controller)
    for widget, name in ((view, "text"), (password, "password")):
        focus = Gtk.EventControllerFocus()
        focus.connect("enter", note_focus, name)
        widget.add_controller(focus)
    window.present()
    view.grab_focus()
    write(steps, f"{time.monotonic_ns()} texto-ventana")

app = Gtk.Application(application_id="ar.blindtext.ReaderReviewTest")
app.connect("activate", open_window)
app.run(None)
PY

cat >"$lab/drive-text.py" <<'PY'
import argparse
import os
import sys

sys.path.insert(0, os.environ["REVIEW_SCRIPTS"])
import importlib

keyboard = importlib.import_module("drive-text")
parser = argparse.ArgumentParser()
parser.add_argument("fifo")
parser.add_argument("steps")
parser.add_argument("--tecla-lector")
options, _ = parser.parse_known_args()
keyboard.READER = keyboard.INSERT if options.tecla_lector == "insert" else keyboard.LOCK_UPPERCASE

steps_gtk = (
    ("scroll", 0xFFC3, False),
    ("open", 0x72, True),
    ("move-focus", 0xFF09, False),
    ("read-with-another-focus", 0xFF57, True),
    ("close", 0x72, True),
    ("refuse-the-password", 0x72, True),
    ("back-to-the-text", 0xFFC4, False),
    ("open-with-an-empty-edge", 0x72, True),
    ("read-the-empty-edge", 0xFF57, True),
)
steps_chromium = (
    ("dismiss-notices", 0xFF1B, False),
    ("scroll", 0xFFC5, False),
    ("open", 0x72, True),
    ("read-the-row", 0xFF57, True),
    ("close", 0x72, True),
)
steps = steps_chromium if os.environ["REVIEW_CHROMIUM"] else steps_gtk
for step, symbol, with_reader in steps:
    keyboard.note(options.steps, step)
    if with_reader:
        keyboard.with_reader(options.fifo, symbol)
    else:
        keyboard.transmit_message(options.fifo, f"tecla {symbol:X}")
    keyboard.wait_until_ready(2600)
keyboard.note(options.steps, "fin")
PY

timeout -k 10s 135s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/review" >"$output/run.log" 2>&1

python3 - "$output" <<'PY'
import os
import re
import sys
from pathlib import Path

output = Path(sys.argv[1])
assert (output / "review.estado").read_text().strip() == "0"
speech = (output / "review.dichos").read_text()
phrases = [line.split("\t", 1)[1] for line in speech.splitlines() if "\t" in line]
if os.environ["REVIEW_CHROMIUM"]:
    row = "cero segmento cero cero גדהוזחטיכלמנסעפצקרשת"
    for phrase in ("Revisión plana activada. " + row, row, "Revisión plana desactivada."):
        assert phrase in phrases, phrases
    intervals = (("open", "read-the-row"), ("read-the-row", "close"), ("close", "fin"))
else:
    screen = (output / "review.screen").read_text().splitlines()
    assert "view 36 cursor 0" in screen, screen
    assert "view 2 cursor 0" in screen, screen
    assert "focus password cursor 0" in screen, screen
    assert "shortcut that reached the application" not in screen, screen
    assert "clave privada de ensayo" not in speech, speech
    assert [phrase for phrase in phrases if phrase.startswith(
        ("Revisión plana", "No hay texto visible", "Renglón"))] == [
        "Revisión plana activada. Renglón treinta y seis faro",
        "Renglón treinta y seis faro",
        "Revisión plana desactivada.",
        "No hay texto visible para revisar.",
        "Revisión plana activada. Vista parcial. Renglón cero tres faro",
        "Renglón cero tres faro",
    ], phrases
    intervals = (
        ("open", "move-focus"),
        ("read-with-another-focus", "close"),
        ("close", "refuse-the-password"),
        ("refuse-the-password", "back-to-the-text"),
        ("open-with-an-empty-edge", "read-the-empty-edge"),
        ("read-the-empty-edge", "fin"),
    )


def steps():
    for line in (output / "review.pasos").read_text().splitlines():
        moment, name = line.split(" ", 1)
        yield name, int(moment)

moments = dict(steps())
spans = [int(start) for start in re.findall(
    r"^tramo ns_inicio=(\d+)", (output / "review.tramos").read_text(), re.M)]
for name, following in intervals:
    assert any(moments[name] <= t < moments[following] for t in spans), name
    print(f"{name}: sound recorded")
PY
