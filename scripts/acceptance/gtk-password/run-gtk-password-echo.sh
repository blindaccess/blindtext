#!/usr/bin/env bash
set -euo pipefail

# Type in a plain entry and in a password entry and keep what the reader said.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
lab="$output/gtk-lab"
mkdir -p "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        test-application-gtk.py|drive-text.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk


# A plain entry first and a password entry second, both empty.
def open_window(application):
    window = Gtk.ApplicationWindow(application=application, title="Prueba de contraseña")
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    plain = Gtk.Entry()
    plain.update_property([Gtk.AccessibleProperty.LABEL], ["Nombre"])
    secret = Gtk.PasswordEntry()
    secret.update_property([Gtk.AccessibleProperty.LABEL], ["Clave"])
    box.append(plain)
    box.append(secret)
    window.set_child(box)
    window.present()
    plain.grab_focus()
    with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
        steps.write(f"{time.monotonic_ns()} texto-ventana\n")


application = Gtk.Application(application_id="ar.blindtext.PasswordEcho")
application.connect("activate", open_window)
application.run(None)
PY

python3 - "$code" "$lab" <<'PY'
from pathlib import Path
import sys

code, lab = map(Path, sys.argv[1:])
driver = (code / "scripts/drive-text.py").read_text()
start = driver.index("def steps(")
end = driver.index("def arrows(", start)
sequence = '''def steps(fifo, file_item, interval_ms):
    wait_until_ready(2500)
    # Plain entry: each letter must be echoed.
    for letter in (0x78, 0x79):
        note(file_item, f"plain-{chr(letter)}")
        transmit_message(fifo, f"tecla {letter:X}")
        wait_until_ready(900)
    note(file_item, "to-password")
    transmit_message(fifo, f"tecla {TABULATOR:X}")
    wait_until_ready(1800)
    # Password entry: letters and a deletion stay silent.
    for letter in (0x61, 0x62, 0x63):
        note(file_item, f"secret-{chr(letter)}")
        transmit_message(fifo, f"tecla {letter:X}")
        wait_until_ready(900)
    note(file_item, "secret-backspace")
    transmit_message(fifo, f"tecla {BACKSPACE:X}")
    wait_until_ready(900)
    note(file_item, "back-to-plain")
    combination(fifo, 0xFFE1, TABULATOR)
    wait_until_ready(1800)
    note(file_item, "plain-z")
    transmit_message(fifo, f"tecla {0x7A:X}")
    wait_until_ready(1200)


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/password.dichos"
set +e
timeout -k 15s 150 "$lab/measure-text.sh" --binario "${READER:-$code/target/debug/blindtext}" \
    --modo pasos --intervalo-ms 700 --salida "$output/password" >"$output/password.log" 2>&1
measured=$?
printf 'status %s\n' "$measured"
[ "$measured" -eq 0 ] || exit "$measured"
# The private run asks for no capture. With one, its absence is a failure.
[ -n "${BLINDTEXT_REGISTRAR_DICHOS:-}" ] || exit 0

# The letters of the plain entry are said, and nothing of the password.
python3 -I "$code/scripts/acceptance/lib/judge.py" password-gtk "$BLINDTEXT_REGISTRAR_DICHOS" "$output/password"
