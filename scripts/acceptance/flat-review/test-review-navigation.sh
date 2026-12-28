#!/usr/bin/env bash
set -euo pipefail
# This variable would leave out the assertions of the checks.
unset PYTHONOPTIMIZE

# Reuses the review window and checks the traversal without moving its cursor.
code=$(cd "$1" && pwd)
output=$(cd "$2" && pwd)
profile=$3
lab="$output/lab"
mkdir "$lab"
for source in "$code"/scripts/*; do
    case "$source" in
        */drive-text.py|*/test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

export BLINDTEXT_REVISION_CHROMIUM=""
export BLINDTEXT_REVIEW_TEST="${4:-navigation}"
export BLINDTEXT_PANTALLA="$output/review.screen"
export BLINDTEXT_REGISTRAR_DICHOS="$output/review.speech"

python3 - "$code" "$lab" <<'PY'
from pathlib import Path
from sys import argv

code, lab = map(Path, argv[1:])
fixture = code / "scripts/acceptance/flat-review-base/probar-revision-lector.sh"
source = fixture.read_text()
marker = 'cat >"$laboratorio/prueba-aplicacion-gtk.py" <<\'PY\'\n'
body = source.split(marker, 1)[1].split("\nPY\n", 1)[0]
old = '    renglones[1] = ""'
assert old in body
body = body.replace(old, '    renglones[:3] = ["luna sol", "", "día mar"]', 1)
old = "(Gdk.KEY_r, Gdk.KEY_End)"
assert old in body
body = body.replace(
    old,
    "(Gdk.KEY_r, Gdk.KEY_End, Gdk.KEY_1, Gdk.KEY_2, Gdk.KEY_3, "
    "Gdk.KEY_4, Gdk.KEY_5, Gdk.KEY_6, Gdk.KEY_7, Gdk.KEY_9, Gdk.KEY_g, Gdk.KEY_h)",
    1,
)
needle = '    buffer.place_cursor(buffer.get_start_iter())'
assert needle in body
body = body.replace(
    needle,
    needle + '\n    buffer.connect("notify::cursor-position", lambda obj, _: '
    'escribir(pantalla, f"cursor {obj.props.cursor_position}"))',
    1,
)
(lab / "test-application-gtk.py").write_text(body + "\n")

source = (code / "scripts/drive-text.py").read_text()
start = source.index("def steps(")
end = source.index("def arrows(", start)
steps = '''def steps(fifo, file_item, interval_ms):
    wait_until_ready(2000)
    navigation = (
        ("open", ord("r"), True),
        ("next-word", ord("6"), True),
        ("current-character", ord("2"), True),
        ("next-character", ord("3"), True),
        ("previous-character", ord("1"), True),
        ("previous-word", ord("4"), True),
        ("current-word", ord("5"), True),
        ("next-line", ord("9"), True),
        ("next-nonempty-line", ord("9"), True),
        ("move-focus", 0xFF09, False),
        ("current-line", 0xFF57, True),
        ("previous-line", ord("7"), True),
        ("close", ord("r"), True),
    )
    focus = (
        ("open", ord("r"), True),
        ("next-word", ord("6"), True),
        ("move-focus", 0xFF09, False),
        ("focus-reviewed", ord("h"), True),
        ("move-caret", 0xFF53, False),
        ("review-caret", ord("g"), True),
        ("current-character", ord("2"), True),
        ("close", ord("r"), True),
    )
    sequence = focus if os.environ["BLINDTEXT_REVIEW_TEST"] == "focus" else navigation
    for name, symbol, captured in sequence:
        note(file_item, name)
        if captured:
            with_reader(fifo, symbol)
        else:
            transmit_message(fifo, f"tecla {symbol:X}")
        wait_until_ready(1300)


'''
(lab / "drive-text.py").write_text(source[:start] + steps + source[end:])
PY

timeout -k 10s 125s "$lab/measure-text.sh" --modo pasos --tecla-lector "$profile" \
    --binario "${READER:-$code/target/debug/blindtext}" --salida "$output/review" \
    >"$output/review.log" 2>&1

python3 - "$output" <<'PY'
import os
from pathlib import Path
from sys import argv

output = Path(argv[1])
assert (output / "review.estado").read_text().strip() == "0"
screen = (output / "review.screen").read_text()
places = [int(line.split()[-1]) for line in screen.splitlines() if "cursor" in line]
before = places[:screen[:screen.index("foco protegido")].count("cursor")]
assert "atajo entregado a la aplicación" not in screen, screen
speech = (output / "review.speech").read_text()
assert "clave privada de ensayo" not in speech, speech
expected = [
    "Revisión plana activada. luna sol",
    "sol",
    "s",
    "o",
    "s",
    "luna",
    "luna",
    "Línea vacía.",
    "día mar",
    "día mar",
    "Línea vacía.",
    "Revisión plana desactivada.",
]
if os.environ["BLINDTEXT_REVIEW_TEST"] != "focus":
    # reading moves no cursor, not even for a moment
    assert before and not any(places), screen
else:
    moved = [place for place, last in zip(places, [0, *places]) if place != last]
    assert moved[:2] == [5, 6], screen
    expected = [
        "Revisión plana activada. luna sol",
        "sol",
        "Foco en la revisión.",
        "Revisión en el cursor. luna sol",
        "o",
        "Revisión plana desactivada.",
    ]
spoken = [line.partition("\t")[2] for line in speech.splitlines()]
assert [line for line in spoken if line in expected] == expected, spoken
print("\n".join(expected))
PY
