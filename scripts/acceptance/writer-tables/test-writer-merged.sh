#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Checks two merged cells in a real Writer table.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
lab="$output/writer-lab"
mkdir -p "$lab"
for source in "$code"/scripts/*; do
    case "$source" in
        */measure-text.sh|*/test-application-gtk.py|*/drive-text.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

python3 - "$code" "$lab" <<'PY'
from pathlib import Path
import sys

code, lab = map(Path, sys.argv[1:])

# Uses the throwaway profile and the cleanup of the Writer test.
fixture = (code / "scripts/acceptance/writer/fixture-lector-writer.py").read_text()
anchor = '''        texto.String = "abc"
        cursor = texto.createTextCursor()
        cursor.gotoStart(False)
        controlador = documento.CurrentController
        controlador.select(cursor)'''
body = '''        table = documento.createInstance("com.sun.star.text.TextTable")
        table.initialize(4, 4)
        texto.insertTextContent(texto.createTextCursor(), table, False)

        for name, content in (
            ("A1", "Puente combinado"),
            ("C1", "Horizonte"),
            ("A2", "Columna alta"),
            ("A4", "Destino inferior"),
        ):
            table.getCellByName(name).String = content
        for first, last in (("A1", "B1"), ("A2", "A3")):
            selection = table.createCursorByCellName(first)
            if not selection.gotoCellByName(last, True) or not selection.mergeRange():
                raise SystemExit(f"the cells {first} and {last} were not merged")
        controlador = documento.CurrentController
        controller_cursor = controlador.getViewCursor()
        controller_cursor.gotoRange(table.getCellByName("A1").getStart(), False)'''
assert fixture.count(anchor) == 1
fixture = fixture.replace(anchor, body)
# The window is shown with its table, because Writer may not tell the cells of a later one.
opening = '"private:factory/swriter", "_blank", 0, ())'
assert fixture.count(opening) == 1
fixture = fixture.replace(opening, '''"private:factory/swriter", "_blank", 0, (hidden,))''')
load = "        documento = escritorio.loadComponentFromURL"
fixture = fixture.replace(load, '''        hidden = uno.createUnoStruct("com.sun.star.beans.PropertyValue")
        hidden.Name, hidden.Value = "Hidden", True
''' + load)
focus = "        controlador.Frame.ComponentWindow.setFocus()"
assert fixture.count(focus) == 1
fixture = fixture.replace(focus, "        controlador.Frame.ContainerWindow.setVisible(True)\n" + focus)
idle = "        while True:\n            time.sleep(1)"
assert fixture.count(idle) == 1
fixture = fixture.replace(idle, '''        focus_request = Path(os.environ["XDG_RUNTIME_DIR"]) / "focus-writer-table"
        while True:
            if focus_request.exists():
                focus_request.unlink()
                controlador.Frame.ComponentWindow.setFocus()
                controller_cursor.gotoRange(table.getCellByName("A1").getStart(), False)
                controller_cursor.goRight(1, False)
            time.sleep(0.12)''')
(lab / "test-application-gtk.py").write_text(fixture)

measure = (code / "scripts/measure-text.sh").read_text()
anchor = 'python3 "$directory_script/test-application-gtk.py" 4 120'
assert measure.count(anchor) == 1
script = lab / "measure-text.sh"
script.write_text(measure.replace(anchor, '/usr/bin/python3 -B "$directory_script/test-application-gtk.py"'))
script.chmod(0o755)

# Leaves the cell extensions to the right and downward.
driver = (code / "scripts/drive-text.py").read_text()
start = driver.index("def steps(")
end = driver.index("def arrows(", start)
steps = '''def steps(fifo, file_item, interval_ms):
    from pathlib import Path
    request = Path(os.environ["XDG_RUNTIME_DIR"]) / "focus-writer-table"
    wait_until_ready(3500)
    transmit_message(fifo, f"tecla {ESCAPE:X}")
    wait_until_ready(450)
    note(file_item, "take-focus")
    # Writer may still be opening its window the first time.
    for _ in range(3):
        request.touch()
        wait_until_ready(600)
    with_reader(fifo, 0xFFBE)
    wait_until_ready(900)
    for name, symbol in (
        ("table-on", 0xFFC8),
        ("move-right-past-merge", 0xFF53),
        ("move-left-into-merge", 0xFF51),
        ("move-down-into-merge", 0xFF54),
        ("move-down-past-merge", 0xFF54),
        ("table-off", 0xFFC8),
    ):
        note(file_item, name)
        with_reader(fifo, symbol)
        wait_until_ready(1900)


'''
(lab / "drive-text.py").write_text(driver[:start] + steps + driver[end:])
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/merged.speech"
timeout -k 15s 150 "$lab/measure-text.sh" --binario "${READER:-$code/target/debug/blindtext}" \
    --modo pasos --tecla-lector "$profile" --salida "$output/merged" >"$output/merged.log" 2>&1

python3 - "$output" <<'PY'
from pathlib import Path
import sys

output = Path(sys.argv[1])
assert (output / "merged.estado").read_text().strip() == "0"
spoken = [line.partition("\t")[2] for line in (output / "merged.speech").read_text().splitlines()]
print("\n".join(spoken))
start = spoken.index("Navegación de tablas activada.")
end = spoken.index("Navegación de tablas desactivada.", start)
expected = ("horizonte", "puente combinado", "columna alta", "destino inferior")
results = [line.casefold() for line in spoken[start + 1:end]]
assert len(results) == len(expected), results
assert all(name in result for name, result in zip(expected, results)), results
PY
