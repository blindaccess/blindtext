#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Exchange the review point and the GTK3 focus in both directions.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
lab="$output/gtk3-lab"
mkdir -p "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        test-application-gtk.py|drive-text.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
export REVIEW_FOCUS_SCREEN="$output/focus.screen"
: >"$REVIEW_FOCUS_SCREEN"

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

window = Gtk.Window(title="Prueba de foco")
window.set_default_size(480, 240)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
view = Gtk.TextView()
view.set_accepts_tab(False)
view.get_accessible().set_name("Texto")
buffer = view.get_buffer()
buffer.set_text("luna sol")
entry = Gtk.Entry()
entry.get_accessible().set_name("Archivo")
box.add(view)
box.add(entry)
window.add(box)


# Record focus owner and caret as the application sees them.
def record(name):
    owner = "text" if view.has_focus() else "entry"
    with open(os.environ["REVIEW_FOCUS_SCREEN"], "a", encoding="utf-8") as screen:
        screen.write(f"{name} {owner} cursor {buffer.props.cursor_position}\n")


buffer.connect("notify::cursor-position", lambda *_: record("change"))
view.connect("focus-in-event", lambda *_: record("focus"))
entry.connect("focus-in-event", lambda *_: record("leave"))
window.connect("destroy", Gtk.main_quit)
window.show_all()
buffer.place_cursor(buffer.get_start_iter())
view.grab_focus()
with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
    steps.write(f"{time.monotonic_ns()} texto-ventana\n")
Gtk.main()
PY

python3 - "$code" "$lab" <<'PY'
from pathlib import Path
import sys

code, lab = map(Path, sys.argv[1:])
driver = (code / "scripts/drive-text.py").read_text()
start = driver.index("def steps(")
end = driver.index("def arrows(", start)
sequence = '''def steps(fifo, file_item, interval_ms):
    wait_until_ready(2000)
    for name, symbol, captured in (
        ("open", ord("r"), True),
        ("next-word", ord("6"), True),
        ("move-focus", 0xFF09, False),
        ("focus-reviewed", ord("h"), True),
        ("move-caret", 0xFF53, False),
        ("review-caret", ord("g"), True),
        ("current-character", ord("2"), True),
        ("close", ord("r"), True),
    ):
        note(file_item, name)
        if captured:
            with_reader(fifo, symbol)
        else:
            transmit_message(fifo, f"tecla {symbol:X}")
        wait_until_ready(1300)


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/focus.speech"
timeout -k 15s 150s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/focus" \
    >"$output/focus.log" 2>&1
# a reader that fails while it closes has said the same
grep -Fxq 0 "$output/focus.estado"

python3 - "$output" "$code/scripts/acceptance/lib" <<'PY'
from pathlib import Path
import sys

output = Path(sys.argv[1])
sys.path.insert(0, sys.argv[2])
from heard import Session, expect_each

screen = (output / "focus.screen").read_text()
# Tab left the text, and the reader brought the focus back to the word
lines = screen.splitlines()
left = next((place for place, line in enumerate(lines) if line.startswith("leave ")), None)
assert left is not None, screen
back = lines[left:]
assert "focus text cursor 5" in back or "change text cursor 5" in back, screen
assert "change text cursor 6" in back, screen
expected = {
    "open": "Revisión plana activada. luna sol",
    "next-word": "sol",
    "move-focus": None,
    "focus-reviewed": "Foco en la revisión.",
    "move-caret": "o",
    "review-caret": "Revisión en el cursor. luna sol",
    "current-character": "o",
    "close": "Revisión plana desactivada.",
}
session = Session.load(output / "focus.speech", output / "focus")
expect_each(session, expected, lambda text: text in expected.values())
print("\n".join(filter(None, expected.values())))
PY
