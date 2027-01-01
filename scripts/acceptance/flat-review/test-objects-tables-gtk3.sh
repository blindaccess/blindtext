#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Walk GTK3 objects and table cells with the object navigator.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=${3:-insert}
scenario=${4:-objects}
lab="$output/gtk3-lab"
mkdir -p "$lab"
for source in "$code"/scripts/*; do
    case "${source##*/}" in
        test-application-gtk.py|drive-text.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done
export OBJECTS_SCREEN="$output/objects.screen"
export OBJECTS_SCENARIO="$scenario"
: >"$OBJECTS_SCREEN"

cat >"$lab/test-application-gtk.py" <<'PY'
import os
import time

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk


# Record what the application observed, independent from the reader.
def record(line):
    with open(os.environ["OBJECTS_SCREEN"], "a", encoding="utf-8") as screen:
        screen.write(line + "\n")


window = Gtk.Window(title="Prueba de objetos")
window.set_default_size(480, 320)
outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
frame = Gtk.Frame(label="Grupo")
inner = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
buttons = {}
for label in ("Dos", "Tres"):
    button = Gtk.Button(label=label)
    button.connect("clicked", lambda _b, name=label: record(f"click {name}"))
    inner.add(button)
    buttons[label] = button
frame.add(inner)
wrapper = Gtk.Box()
last = Gtk.Button(label="Cuatro")
last.connect("clicked", lambda _b: record("click Cuatro"))
wrapper.add(last)
store = Gtk.ListStore(str, str)
if os.environ["OBJECTS_SCENARIO"] == "dynamic":
    store.append(("Persona", "Años"))
for row in (("Ana", "31"), ("Beto", "42"), ("Carla", "27")):
    store.append(row)
table = Gtk.TreeView(model=store)
for index, title in enumerate(("Nombre", "Edad")):
    table.append_column(Gtk.TreeViewColumn(title, Gtk.CellRendererText(), text=index))
table.get_accessible().set_name("Personas")
outer.add(frame)
outer.add(wrapper)
outer.add(table)
window.add(outer)
window.connect("destroy", Gtk.main_quit)
window.show_all()
if os.environ["OBJECTS_SCENARIO"] in ("tables", "dynamic", "rows"):
    table.grab_focus()
    table.set_cursor(Gtk.TreePath(0), table.get_column(0), False)
else:
    buttons["Dos"].grab_focus()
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
    objects = (
        ("take-focus", 0xFFBE),
        ("next-sibling", 0xFFC4),
        ("previous-sibling", 0xFFC1),
        ("parent", 0xFFBF),
        ("grandparent", 0xFFBF),
        ("next-past-wrapper", 0xFFC4),
        ("activate", 0xFFC7),
        ("previous-past-wrapper", 0xFFC1),
        ("first-child", 0xFFC0),
    )
    tables = (
        ("take-focus", 0xFFBE),
        ("table-on", 0xFFC8),
        ("first-cell", 0xFF53),
        ("cell-right", 0xFF53),
        ("cell-right-edge", 0xFF53),
        ("cell-down", 0xFF54),
        ("headers", 0xFF55),
        ("cell-left", 0xFF51),
        ("cell-up", 0xFF52),
        ("cell-up-edge", 0xFF52),
        ("table-off", 0xFFC8),
    )
    dynamic = (
        ("take-focus", 0xFFBE),
        ("table-on", 0xFFC8),
        ("first-cell", 0xFF53),
        ("fix-column-headers", 0xFF56),
        ("fix-row-headers", 0xFF50),
        ("cell-down", 0xFF54),
        ("cell-down-again", 0xFF54),
        ("cell-right", 0xFF53),
        ("headers", 0xFF55),
        ("table-off", 0xFFC8),
    )
    rows = (
        ("take-focus", 0xFFBE),
        ("table-on", 0xFFC8),
        ("whole-rows", 0xFFC6),
        ("first-cell", 0xFF53),
        ("row-down", 0xFF54),
        ("cell-right", 0xFF53),
        ("row-up", 0xFF52),
        ("cells-again", 0xFFC6),
        ("table-off", 0xFFC8),
    )
    sequence = {"tables": tables, "dynamic": dynamic, "rows": rows}.get(os.environ["OBJECTS_SCENARIO"], objects)
    for name, symbol in sequence:
        note(file_item, name)
        with_reader(fifo, symbol)
        wait_until_ready(1300)


'''
(lab / "drive-text.py").write_text(driver[:start] + sequence + driver[end:])
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/objects.speech"
timeout -k 15s 150s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/objects" \
    >"$output/objects.log" 2>&1
# a reader that fails while it closes has said the same
grep -Fxq 0 "$output/objects.estado"
python3 - "$output" "$scenario" "$code/scripts/acceptance/lib" <<'PY'
from pathlib import Path
import re
import sys

output, scenario = Path(sys.argv[1]), sys.argv[2]
sys.path.insert(0, sys.argv[3])
from heard import Session, expect_each

screen = (output / "objects.screen").read_text()
if scenario == "rows":
    expected = [
        "Navegación de tablas activada.",
        "Lectura de filas enteras.",
        "Ana, celda",
        "Beto, cuarenta y dos",
        "cuarenta y dos, celda",
        "Ana, treinta y uno",
        "Lectura de celdas.",
        "Navegación de tablas desactivada.",
    ]
elif scenario == "dynamic":
    expected = [
        "Navegación de tablas activada.",
        "Persona, celda",
        "Encabezados de columna en la fila 1.",
        "Encabezados de fila en la columna 1.",
        "Ana, celda",
        "Beto, celda",
        "cuarenta y dos, celda",
        "Fila Beto. Columna Años.",
        "Navegación de tablas desactivada.",
    ]
elif scenario == "tables":
    expected = [
        "Navegación de tablas activada.",
        "Ana, celda",
        "treinta y uno, celda",
        "No hay una celda en esa dirección.",
        "cuarenta y dos, celda",
        "Columna Edad.",
        "Beto, celda",
        "Ana, celda",
        "No hay una celda en esa dirección.",
        "Navegación de tablas desactivada.",
    ]
else:
    clicks = [line for line in screen.splitlines() if "click" in line]
    assert clicks == ["click Cuatro"], screen
    expected = [
        "Dos, botón",
        "Tres, botón",
        "Dos, botón",
        "relleno",
        "Grupo, panel",
        "Cuatro, botón",
        "Objeto activado.",
        "Grupo, panel",
        "relleno",
    ]
# a cell or a button that nobody expected counts too
is_place = re.compile(r"[^,.]+, (?:celda|botón)").fullmatch
session = Session.load(output / "objects.speech", output / "objects")
steps = [step.text for step in session.steps if step.text != "texto-ventana"]
# only the objects answer to the first key
if scenario != "objects":
    steps.remove("take-focus")
answers = dict(zip(steps, expected, strict=True))
expect_each(session, answers, lambda text: text in expected or is_place(text))
print("\n".join(expected))
PY
