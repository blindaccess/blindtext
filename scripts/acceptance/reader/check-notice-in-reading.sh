#!/usr/bin/env bash
# Say all in a GTK3 editor while the program opens another window by itself, which has no focus to say.
# Usage: check-notice-in-reading.sh <repository> <new output folder> [espeak|daniela|mixta|rhvoice]
set -euo pipefail
measured=0
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
export BLINDTEXT_REGISTRAR_DICHOS="$output/reading.speech"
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
from gi.repository import GLib, Gtk


# Open a window with nothing that can take the focus.
def open_notice():
    notice = Gtk.Window(title="Aviso del programa")
    notice.add(Gtk.Label(label="Nada para enfocar"))
    notice.show_all()
    notice.present()
    return False


names = "uno dos tres cuatro cinco seis siete ocho nueve diez".split()
window = Gtk.Window(title="Lectura")
view = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD)
view.get_buffer().set_text(" ".join(f"Oración número {name}, bastante corta." for name in names))
view.get_buffer().place_cursor(view.get_buffer().get_start_iter())
window.set_default_size(800, 500)
window.add(view)
window.connect("destroy", Gtk.main_quit)
window.show_all()
view.grab_focus()
view.connect("key-press-event", lambda *_: False)
with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
    steps.write(f"{time.monotonic_ns()} texto-ventana\n")
GLib.timeout_add(9000, open_notice)
Gtk.main()
PY
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")


# Start the reading and let the window interrupt it.
def steps(fifo, _steps_file, _interval_ms):
    driver.wait_until_ready(2500)
    driver.with_reader(fifo, driver.DOWN)
    driver.wait_until_ready(32000)
    driver.with_reader(fifo, driver.KEY_Q)
    driver.wait_until_ready(1400)


driver.steps = steps
raise SystemExit(driver.main())
PY
# The isolated session has its own data folder, so the neural voice is linked into it.
export READER_BINARY="${READER:-$code/target/debug/blindtext}"
cat >"$lab/reader" <<'SH'
#!/bin/sh
mkdir -p "$XDG_DATA_HOME/blindtext"
ln -sfn "$HOME/.local/share/blindtext/voces" "$XDG_DATA_HOME/blindtext/voces"
exec "$READER_BINARY" "$@"
SH
chmod +x "$lab/reader"
timeout -k 10s 150s "$lab/measure-text.sh" --modo pasos --tecla-lector insert --voz "${3:-espeak}" \
    --binario "$lab/reader" --salida "$lab/live" >"$lab/live.log" 2>&1 || measured=$?
[ "$measured" -eq 0 ] || { tail -3 "$lab/live.log"; exit "$measured"; }
{ grep -c piper "$lab/live.hilos" || true; } | sed 's/^/threads of the neural voice: /'
cut -f2 "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" notice-in-reading "$BLINDTEXT_REGISTRAR_DICHOS" "$lab/live"
