#!/usr/bin/env bash
set -euo pipefail

# Hold Alt and press Tab over two GTK3 windows to hear the GNOME switcher.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
lab="$output/gtk3-lab"
mkdir -p "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        test-application-gtk.py|drive-text.py|measure-text.sh) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
export SWITCHER_EVENTS="$output/switcher.events"

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import subprocess
import sys
import time

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk

# A second process gives the switcher two applications to show.
child = os.environ.get("SWITCHER_CHILD")
if not child:
    subprocess.Popen([sys.executable, __file__],
                     env=dict(os.environ, SWITCHER_CHILD="Calculadora de prueba"))
title = child or "Editor de prueba"
identifier = "org.blindtext.SwitcherCalc" if child else "org.blindtext.SwitcherEditor"


def open_window(application):
    window = Gtk.ApplicationWindow(application=application, title=title)
    window.set_default_size(320, 200)
    entry = Gtk.Entry()
    entry.get_accessible().set_name("Campo de " + title)
    window.add(entry)
    window.show_all()
    entry.grab_focus()
    if not child:
        time.sleep(1.5)
        with open(os.environ["PASO_ARCHIVO"], "a", encoding="utf-8") as steps:
            steps.write(f"{time.monotonic_ns()} texto-ventana\n")


application = Gtk.Application(application_id=identifier)
application.connect("activate", open_window)
application.run(None)
PY

python3 - "$code" "$lab" <<'PY'
from pathlib import Path
import sys

code, lab = map(Path, sys.argv[1:])

measure = (code / "scripts/measure-text.sh").read_text()
anchor = "setsid gnome-shell --headless"
assert measure.count(anchor) == 1
registration = """export XDG_DATA_HOME="$XDG_RUNTIME_DIR/switcher-data"
mkdir -p "$XDG_DATA_HOME/applications"
cat >"$XDG_DATA_HOME/applications/org.blindtext.SwitcherEditor.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Editor de prueba
Exec=/usr/bin/true
DESKTOP
cat >"$XDG_DATA_HOME/applications/org.blindtext.SwitcherCalc.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Calculadora de prueba
Exec=/usr/bin/true
DESKTOP

"""
session = lab / "measure-text.sh"
session.write_text(measure.replace(anchor, registration + anchor))
session.chmod(0o755)
driver = (code / "scripts/drive-text.py").read_text()
start = driver.index("def steps(")
end = driver.index("def arrows(", start)
sequence = '''def record_events():
    import subprocess
    script = (
        "import gi, os\\n"
        "gi.require_version('Atspi', '2.0')\\n"
        "from gi.repository import Atspi\\n"
        "out = open(os.environ['SWITCHER_EVENTS'], 'a', buffering=1)\\n"
        "def seen(event):\\n"
        "    source = event.source\\n"
        "    try:\\n"
        "        app = source.get_application().get_name()\\n"
        "        out.write(f'{event.type} {app} {source.get_role_name()} {source.get_name()!r} {event.detail1}\\\\n')\\n"
        "        if event.detail1 and source.get_role_name() == 'button':\\n"
        "            def walk(node, depth):\\n"
        "                out.write('  ' * depth + f'{node.get_role_name()} {node.get_name()!r} {node.get_description()!r}\\\\n')\\n"
        "                for index in range(min(node.get_child_count(), 8)):\\n"
        "                    walk(node.get_child_at_index(index), depth + 1)\\n"
        "            walk(source.get_parent().get_parent(), 1)\\n"
        "    except Exception as error:\\n"
        "        out.write(f'{event.type} error {error}\\\\n')\\n"
        "listener = Atspi.EventListener.new(seen)\\n"
        "for kind in ('object:state-changed:focused', 'object:state-changed:selected', 'object:selection-changed', 'object:active-descendant-changed', 'window:activate', 'object:property-change:accessible-name'):\\n"
        "    listener.register(kind)\\n"
        "Atspi.event_main()\\n"
    )
    return subprocess.Popen(["/usr/bin/python3", "-c", script])


def steps(fifo, file_item, interval_ms):
    watcher = record_events()
    wait_until_ready(2500)
    note(file_item, "alt-down")
    transmit_message(fifo, "pulsar FFE9")
    for name in ("tab-1", "tab-2", "tab-3"):
        note(file_item, name)
        transmit_message(fifo, "tecla FF09")
        wait_until_ready(1500)
    note(file_item, "alt-up")
    transmit_message(fifo, "soltar FFE9")
    wait_until_ready(2500)
    watcher.terminate()


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/switcher.speech"
timeout -k 15s 150s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/switcher" \
    >"$output/switcher.log" 2>&1 || true
# Each Tab must identify the application without waiting until Alt is released.
python3 - "$output" <<'PY_END'
from pathlib import Path
from sys import argv

output = Path(argv[1])
assert (output / "switcher.estado").read_text().strip() == "0"
lines = (output / "switcher.speech").read_text().splitlines()
phrases = [line.partition("\t")[2] for line in lines]
expected = {"Editor de prueba", "Calculadora de prueba"}
# Startup may announce an application before Alt is pressed.
picked = [phrase for phrase in phrases if phrase in expected][-3:]
print("\n".join(phrases))
assert len(picked) == 3, picked
assert set(picked) == expected, picked
assert picked[0] == picked[2] != picked[1], picked
PY_END
