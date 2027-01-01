#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Send a desktop notification over a GTK3 text view and watch what gnome-shell exposes.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
export BLINDTEXT_TEST_NOTIFICATION_MODE="${3:-banner}"
here=$(cd "$(dirname "$0")" && pwd)
lab="$output/gtk3-lab"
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
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

# A text view with the caret at the start of two paragraphs.
window = Gtk.Window(title="Prueba de notificación")
view = Gtk.TextView()
view.get_buffer().set_text(
    "El tren sale a las ocho, con todas las ventanas abiertas, y lleva a los pasajeros hasta "
    "Córdoba, donde tienen que pasar por el andén lateral antes de tomar otro tren. "
    "El regreso tarda cuatro horas."
)
view.get_buffer().place_cursor(view.get_buffer().get_start_iter())
window.add(view)
window.set_default_size(700, 200)
window.connect("destroy", Gtk.main_quit)
window.show_all()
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
sequence = '''def notification_call(method, *arguments):
    import subprocess
    result = subprocess.run(["gdbus", "call", "--session", "--dest", "org.freedesktop.Notifications",
                             "--object-path", "/org/freedesktop/Notifications",
                             "--method", "org.freedesktop.Notifications." + method, *arguments],
                            check=True, capture_output=True, timeout=5, text=True)
    return result.stdout


def send_banner(title, body):
    reply = notification_call("Notify", "Prueba", "0", "", title, body, "[]", "{}", "4000")
    identifier = reply.strip().removeprefix("(uint32 ").removesuffix(",)")
    if not identifier.isdecimal():
        raise ValueError(reply)
    return identifier

def steps(fifo, file_item, interval_ms):
    import subprocess
    subprocess.Popen(["/usr/bin/python3", "-B", os.environ["BLINDTEXT_EVENTS_SCRIPT"],
                      os.environ["BLINDTEXT_EVENTS_CODE"], os.environ["BLINDTEXT_EVENTS_OUTPUT"], "32"])
    wait_until_ready(2500)
    mode = os.environ["BLINDTEXT_TEST_NOTIFICATION_MODE"]
    history = mode in {"history", "list"}
    if history:
        note(file_item, "empty-history")
        with_reader(fifo, 0x6E)
        wait_until_ready(1600)

    # Start a long utterance before showing the notification.
    note(file_item, "say-all")
    with_reader(fifo, 0xFF54)
    wait_until_ready(350)
    note(file_item, "notify")
    first_id = send_banner("Descarga terminada", "El archivo está listo")
    if not history:
        wait_until_ready(16000)
        return

    # the reading has to be heard again before anything else speaks
    wait_until_ready(14000)
    note(file_item, "close-notification")
    notification_call("CloseNotification", first_id)
    wait_until_ready(1800)
    note(file_item, "next-notification")
    send_banner("Copia terminada", "El respaldo está listo")
    wait_until_ready(5500)
    for name, key in [("latest", 0x6E), ("previous", 0x6A), ("first-boundary", 0x6A),
                      ("next", 0x6D), ("last-boundary", 0x6D)]:
        note(file_item, name)
        with_reader(fifo, key)
        wait_until_ready(1800)
    if mode == "list":
        for name, key in [("open-list", 0x6C), ("list-older", 0x6A),
                          ("list-newer", 0x6D), ("close-list", 0x6C)]:
            note(file_item, name)
            with_reader(fifo, key)
            wait_until_ready(1800)


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/notification.dichos"
export BLINDTEXT_EVENTS_SCRIPT="$here/listen-events.py" BLINDTEXT_EVENTS_CODE="$code"
export BLINDTEXT_EVENTS_OUTPUT="$output/notification.eventos"
timeout -k 15s 170 "$lab/measure-text.sh" --binario "${READER:-$code/target/debug/blindtext}" \
    --modo pasos --intervalo-ms 700 --salida "$output/notification" >"$output/notification.log" 2>&1
# Check the whole banner and the continuation of the active reading.
python3 - "$output/notification.dichos" "$BLINDTEXT_TEST_NOTIFICATION_MODE" <<'PY_CHECK'
from pathlib import Path
import sys

phrases = Path(sys.argv[1]).read_text().splitlines()
reading = next(i for i, text in enumerate(phrases) if "El tren sale a las ocho," in text)
resumed = next(i for i, text in enumerate(phrases) if "El regreso tarda cuatro horas." in text)
banners = [i for i, text in enumerate(phrases) if "Descarga terminada" in text]
assert banners and "El archivo está listo" in phrases[banners[0]], phrases
assert reading < banners[0] and reading < resumed, phrases
if sys.argv[2] in {"history", "list"}:
    expected = ["Sin notificaciones.", "Descarga terminada", "Copia terminada", "Copia terminada",
                "Descarga terminada", "Primera notificación.", "Copia terminada", "Última notificación."]
    actual = [item for phrase in phrases for item in set(expected) if item in phrase]
    assert actual[:len(expected)] == expected, phrases
    if sys.argv[2] == "list":
        headings = ["Notificaciones. 2 avisos. 1 de 2.", "2 de 2.", "1 de 2.",
                    "Lista de notificaciones cerrada."]
        tail = [phrase.split("\t", 1)[1] for phrase in phrases[-4:]]
        assert all(phrase.startswith(heading) for phrase, heading in zip(tail, headings)), phrases
        assert "Copia terminada" in tail[0] and "Descarga terminada" in tail[1], phrases
        print("passed: list of two notices, positions and close")
    else:
        assert actual == expected, phrases
    print("passed: empty history, last notice, previous, next and limits")
else:
    assert len(banners) == 1, phrases
    print("passed: the whole notice once")
PY_CHECK
python3 -I "$code/scripts/acceptance/lib/judge.py" notification "$output/notification.dichos" "$output/notification"
