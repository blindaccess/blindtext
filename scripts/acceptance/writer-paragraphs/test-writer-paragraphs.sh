#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Move the caret through the paragraphs of a real Writer document. Each paragraph is another object.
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
import sys
from pathlib import Path

code, lab = map(Path, sys.argv[1:])
# The document is the one that the judge compares with.
sys.dont_write_bytecode = True
sys.path.insert(0, str(code / "scripts/acceptance/lib"))
from judge_desktop import WRITER_PARAGRAPHS


# Change a piece of a script that has to be there once.
def change(text, old, new):
    if text.count(old) != 1:
        raise SystemExit(f"it is not there once: {old}")
    return text.replace(old, new)


# The document has a blank paragraph, and one that takes two lines.
fixture = (code / "scripts/acceptance/writer/fixture-lector-writer.py").read_text(encoding="utf-8")
fixture = change(fixture, '        texto.String = "abc"\n', f'        texto.String = {chr(13).join(WRITER_PARAGRAPHS)!r}\n')
# The start window takes the focus for a moment, so the document takes it back when it is asked.
fixture = change(fixture, "        while True:\n            time.sleep(1)", '''        request = Path(os.environ["XDG_RUNTIME_DIR"]) / "focus-writer"
        while True:
            if request.exists():
                request.unlink()
                controlador.Frame.ComponentWindow.setFocus()
            time.sleep(0.1)''')
(lab / "test-application-gtk.py").write_text(fixture, encoding="utf-8")

measure = (code / "scripts/measure-text.sh").read_text(encoding="utf-8")
measure = change(measure, 'python3 "$directory_script/test-application-gtk.py" 4 120',
                 '/usr/bin/python3 -B "$directory_script/test-application-gtk.py"')
script = lab / "measure-text.sh"
script.write_text(measure, encoding="utf-8")
script.chmod(0o755)

# Go down and up line by line, by letters over the end of a paragraph, and type.
driver = (code / "scripts/drive-text.py").read_text(encoding="utf-8")
start = driver.index("def steps(")
end = driver.index("def arrows(", start)
steps = '''def steps(fifo, file_item, interval_ms):
    wait_until_ready(3500)
    transmit_message(fifo, f"tecla {ESCAPE:X}")
    wait_until_ready(600)
    from pathlib import Path
    note(file_item, "take-focus")
    (Path(os.environ["XDG_RUNTIME_DIR"]) / "focus-writer").touch()
    wait_until_ready(1000)
    for name, symbol in (
        ("down-second", 0xFF54), ("down-blank", 0xFF54), ("down-long", 0xFF54), ("down-wrapped", 0xFF54),
        ("up-long", 0xFF52), ("up-blank", 0xFF52), ("up-second", 0xFF52), ("end", 0xFF57),
        ("right-next", 0xFF53), ("left-back", 0xFF51), ("enter", 0xFF0D), ("letter", ord("x")),
        ("backspace", 0xFF08), ("join", 0xFF08), ("first", (0xFFE3, 0xFF50)), ("last", (0xFFE3, 0xFF57)),
        ("up-again", 0xFF52), ("where", None), ("select", (0xFFE1, 0xFF54)),
    ):
        note(file_item, name)
        if symbol is None:
            with_reader(fifo, TABULATOR)
            wait_until_ready(3000)
        elif isinstance(symbol, tuple):
            combination(fifo, *symbol)
        else:
            transmit_message(fifo, f"tecla {symbol:X}")
        wait_until_ready(1300)


'''
(lab / "drive-text.py").write_text(driver[:start] + steps + driver[end:], encoding="utf-8")
PY

export BLINDTEXT_REGISTRAR_DICHOS="$output/paragraphs.speech"
timeout -k 15s 150 "$lab/measure-text.sh" --binario "${READER:-$code/target/debug/blindtext}" \
    --modo pasos --tecla-lector "$profile" --salida "$output/paragraphs" >"$output/paragraphs.log" 2>&1
grep -Fxq 0 "$output/paragraphs.estado"
cut -f2- "$BLINDTEXT_REGISTRAR_DICHOS"
python3 -I "$code/scripts/acceptance/lib/judge.py" writer-paragraphs "$BLINDTEXT_REGISTRAR_DICHOS" "$output/paragraphs"
