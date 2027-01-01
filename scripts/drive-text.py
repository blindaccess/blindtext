#!/usr/bin/env python3
"""Sends the sequence of keys of the scenario of text through the fifo of the virtual keyboard.

usage: drive-text.py FIFO STEPS [--modo pasos|flecha] [--repeticiones N] [--intervalo-ms MS]
        [--tecla-lector insert|caps]

It writes an order on each line of the fifo (`tecla HEX`, `pulsar HEX` or `soltar HEX`) and notes in
STEPS the monotonic time and the name of each step, so the measurement knows what should be heard.

`pasos` goes down to the empty line, down to the third one, up twice, to the start of the line,
forward and back by character, forward and back by word with Control, writes a letter, deletes it
with Backspace, writes another and deletes it with Delete, and in the entry of one line writes a
letter and presses Enter. Escape and F1 go at the end, to check that they make no echo.

`flecha` goes down a line `--repeticiones` times, one each `--intervalo-ms`, to measure the latency
from the key to the first audible frame.

`atajos` goes through the shortcuts of the reader: reader+down says all from the cursor, an arrow
alone cuts it, reader+Tab says where I am in the field, in a row of the list and in the check box, a
space on the check box checks it and another one clears it (the reader says «marcada» and «no
marcada»), and reader+Q closes the reader. After that it sends an arrow alone, to check that the
keyboard works again.

With `--tecla-lector caps` the modifier of the reader is Caps Lock (f08.013), and the `atajos` mode
adds, before the end, a single tap of that key and a letter typed later: the letter has to come in
lower case, because the single tap does not change the capitals.

`atajos-orca` is the same with the keys of the desktop profile of Orca: KP_Add to say all, KP_Enter
for where I am and Insert+Q to quit.

`donde-estoy` repeats reader+Tab `--repeticiones` times, to measure the latency of the shortcut.

`corte-decirtodo` repeats `--repeticiones` times: reader+down to say all, a short pause so the first
line sounds, an arrow alone that cuts it and another pause. Each cut leaves its internal marks (key,
raised generation and first frame after the cut) in the internal file.
"""

from __future__ import annotations

import argparse
import os
import time
from pathlib import Path

from fifo_orders import send_order

# keysyms of the xkb map
DOWN = 0xFF54
UP = 0xFF52
RIGHT = 0xFF53
LEFT = 0xFF51
CONTROL = 0xFFE3
BACKSPACE = 0xFF08
SUPPRESS_ACTION = 0xFFFF
KEY_TO = 0x61
KEY_B = 0x62
KEY_C = 0x63
KEY_Q = 0x71
START = 0xFF50
INSERT = 0xFF63
TABULATOR = 0xFF09
RETURN = 0xFF0D
ESCAPE = 0xFF1B
F1 = 0xFFBE
POINT_AND_COMMA = 0x3B
LOCK_UPPERCASE = 0xFFE5
# the reader key of the run; it is set by `--tecla-lector`.
READER = INSERT


def transmit_message(fifo: str, order: str) -> None:
    """Writes a whole order in the fifo, which the virtual keyboard reads without blocking."""
    send_order(fifo, order)


def combination(fifo: str, modifier: int, key_button: int) -> None:
    """Sends a combination: holds the modifier, presses and releases the key, and releases it.

    The fifo of the virtual keyboard accepts `pulsar HEX` and `soltar HEX`, which allow combinations
    such as Ctrl+L (Control_L = 0xFFE3, l = 0x6C), and not only the usual single keys.

    """
    for order in (
        f"pulsar {modifier:X}",
        f"tecla {key_button:X}",
        f"soltar {modifier:X}",
    ):
        transmit_message(fifo, order)


def note(file_item: Path, object_name: str) -> None:
    """Notes the monotonic time and the name of the step, if a file was given."""
    if file_item is None:
        return
    with Path(file_item).open("a", encoding="utf-8") as output_result:
        output_result.write(f"{time.monotonic_ns()} {object_name}\n")


def wait_until_ready(ms: int) -> None:
    time.sleep(ms / 1000)


def steps(fifo: str, file_item: Path, interval_ms: int) -> None:
    """The sequence of the scenario of steps, with a pause between keys."""
    sequence_chain = [
        ("bajar-a-vacia", ["tecla FF54"]),
        ("bajar-a-tres", ["tecla FF54"]),
        ("subir-a-vacia", ["tecla FF52"]),
        ("subir-a-uno", ["tecla FF52"]),
        ("inicio", ["tecla FF50"]),
        ("caracter-derecha", ["tecla FF53"]),
        ("caracter-derecha-2", ["tecla FF53"]),
        ("palabra-derecha", ["pulsar FFE3", "pulsar FF53", "soltar FF53", "soltar FFE3"]),
        ("palabra-izquierda", ["pulsar FFE3", "pulsar FF51", "soltar FF51", "soltar FFE3"]),
        ("escribir-a", ["tecla 61"]),
        ("borrar-retroceso", ["tecla FF08"]),
        ("escribir-b", ["tecla 62"]),
        ("borrar-suprimir", ["tecla FFFF"]),
        ("ir-a-entrada", ["tecla FF09"]),
        ("escribir-entrada", ["tecla 63"]),
        ("enter-entrada", ["tecla FF0D"]),
        ("escape", ["tecla FF1B"]),
        ("f1", ["tecla FFBE"]),
    ]
    for object_name, orders in sequence_chain:
        note(file_item, object_name)
        for order in orders:
            transmit_message(fifo, order)
            if order.startswith("pulsar"):
                wait_until_ready(30)
        wait_until_ready(interval_ms)


def arrows(fifo: str, file_item: Path, repetitions: int, interval_ms: int) -> None:
    """Goes down a line several times, to measure the latency."""
    for number in range(1, repetitions + 1):
        note(file_item, f"flecha-{number}")
        transmit_message(fifo, "tecla FF54")
        wait_until_ready(interval_ms)


def with_reader(fifo: str, key_button: int) -> None:
    """Presses the key of the reader and the given key, and releases everything."""
    transmit_message(fifo, f"pulsar {READER:X}")
    wait_until_ready(40)
    transmit_message(fifo, f"tecla {key_button:02X}")
    wait_until_ready(40)
    transmit_message(fifo, f"soltar {READER:X}")


def touch_simple(fifo: str) -> None:
    """Presses and releases the key of the reader alone, without another key in between."""
    transmit_message(fifo, f"pulsar {READER:X}")
    wait_until_ready(60)
    transmit_message(fifo, f"soltar {READER:X}")


def shortcuts(fifo: str, file_item: Path, interval_ms: int, reader: int = 0) -> None:
    """The script of the shortcuts of the reader, with a pause between steps."""
    steps = [
        ("decir-todo", lambda: with_reader(fifo, DOWN)),
        ("cortar-decirtodo", lambda: transmit_message(fifo, "tecla FF54")),
        ("donde-estoy-texto", lambda: with_reader(fifo, TABULATOR)),
        ("ir-a-entrada", lambda: transmit_message(fifo, "tecla FF09")),
        ("ir-a-lista", lambda: transmit_message(fifo, "tecla FF09")),
        ("donde-estoy-lista", lambda: with_reader(fifo, TABULATOR)),
        ("ir-a-casilla", lambda: transmit_message(fifo, "tecla FF09")),
        ("ir-a-casilla-2", lambda: transmit_message(fifo, "tecla FF09")),
        ("ir-a-casilla-3", lambda: transmit_message(fifo, "tecla FF09")),
        ("donde-estoy-casilla", lambda: with_reader(fifo, TABULATOR)),
        # With the checkbox focused, one space checks it and another unchecks it: the reader says
        # the change.
        ("marcar-casilla", lambda: transmit_message(fifo, "tecla 20")),
        ("desmarcar-casilla", lambda: transmit_message(fifo, "tecla 20")),
        ("volver-al-texto", lambda: transmit_message(fifo, "tecla FF09")),
    ]
    if READER == LOCK_UPPERCASE:
        steps += [
            ("toque-simple-del-lector", lambda: touch_simple(fifo)),
            ("escribir-a-despues-del-toque", lambda: transmit_message(fifo, "tecla 61")),
            ("borrar-despues-del-toque", lambda: transmit_message(fifo, "tecla FF08")),
        ]
    steps.append(("salir", lambda: with_reader(fifo, KEY_Q)))
    for object_name, action_event in steps:
        note(file_item, object_name)
        action_event()
        wait_until_ready(interval_ms)
    # With the reader closed, a single arrow must still reach the application.
    if reader:
        wait_end(reader)
    note(file_item, "tecla-despues-de-salir")
    transmit_message(fifo, "tecla FF54")
    wait_until_ready(interval_ms)


# Tells if a process ended, even if nobody collected it yet.
def has_ended(process: int) -> bool:
    try:
        stat = Path(f"/proc/{process}/stat").read_text(encoding="utf-8")
    except (FileNotFoundError, ProcessLookupError):
        return True
    return stat.rpartition(")")[2].split()[0] == "Z"


# Waits for a process to end.
def wait_end(process: int, limit_s: float = 10.0) -> None:
    upper_bound = time.monotonic() + limit_s
    while time.monotonic() < upper_bound:
        if has_ended(process):
            return
        time.sleep(0.05)
    raise RuntimeError("the reader did not close in time")


def shortcuts_orca(fifo: str, file_item: Path, interval_ms: int, orca: int = 0) -> None:
    """The same script of shortcuts, with the laptop layout of Orca.

    The keys without a modifier of the desktop profile (KP_Add to say all, KP_Enter for where I am)
    get no grab in this session: the a11y gives back id 0. With the laptop layout and the modifier
    of Orca on Insert, say all is Insert+semicolon and where I am is Insert+Enter, which are grabs
    with a modifier like that of quitting (Insert+Q), which does work.

    """
    steps = [
        ("decir-todo", lambda: with_reader(fifo, POINT_AND_COMMA)),
        ("cortar-decirtodo", lambda: transmit_message(fifo, "tecla FF54")),
        ("donde-estoy-texto", lambda: with_reader(fifo, RETURN)),
        ("ir-a-entrada", lambda: transmit_message(fifo, "tecla FF09")),
        ("ir-a-lista", lambda: transmit_message(fifo, "tecla FF09")),
        ("donde-estoy-lista", lambda: with_reader(fifo, RETURN)),
        ("ir-a-casilla", lambda: transmit_message(fifo, "tecla FF09")),
        ("ir-a-casilla-2", lambda: transmit_message(fifo, "tecla FF09")),
        ("ir-a-casilla-3", lambda: transmit_message(fifo, "tecla FF09")),
        ("donde-estoy-casilla", lambda: with_reader(fifo, RETURN)),
        ("marcar-casilla", lambda: transmit_message(fifo, "tecla 20")),
        ("desmarcar-casilla", lambda: transmit_message(fifo, "tecla 20")),
        ("volver-al-texto", lambda: transmit_message(fifo, "tecla FF09")),
        ("salir", lambda: with_reader(fifo, KEY_Q)),
    ]
    for object_name, action_event in steps:
        # the silence of a reader that is gone says nothing of what it would have said
        if orca and has_ended(orca):
            raise RuntimeError(f"orca ended before step {object_name}")
        note(file_item, object_name)
        action_event()
        wait_until_ready(interval_ms)
    note(file_item, "tecla-despues-de-salir")
    transmit_message(fifo, "tecla FF54")
    wait_until_ready(interval_ms)


def where_i_am(fifo: str, file_item: Path, repetitions: int, interval_ms: int) -> None:
    """Repeats reader+Tab, to measure the latency of the shortcut."""
    for number in range(1, repetitions + 1):
        note(file_item, f"donde-estoy-{number}")
        with_reader(fifo, TABULATOR)
        wait_until_ready(interval_ms)


def cutoff_say_all(fifo: str, file_item: Path, repetitions: int, interval_ms: int) -> None:
    """Starts to say all, lets it sound for a moment and cuts it with an arrow alone."""
    for number in range(1, repetitions + 1):
        note(file_item, f"decir-todo-{number}")
        with_reader(fifo, DOWN)
        wait_until_ready(interval_ms)
        note(file_item, f"cortar-{number}")
        transmit_message(fifo, "tecla FF54")
        wait_until_ready(interval_ms)


def query_relations(fifo: str, file_item: Path, provider: str) -> None:
    """Asks where I am after each focus, and lets the fourth one close the reader."""
    for number in range(1, 5):
        name_prefix = f"emitido: causa={number} "
        for _ in range(150):
            with Path(provider).open(encoding="utf-8") as events:
                if any(text_line.startswith(name_prefix) for text_line in events):
                    break
            wait_until_ready(50)
        else:
            raise RuntimeError(f"the provider did not emit focus {number}")
        wait_until_ready(425)
        if number < 4:
            note(file_item, f"donde-estoy-{number}")
            with_reader(fifo, TABULATOR)


def read_repetitions(text: str) -> int:
    """How many times a key is sent, which is once at least."""
    if not text.isdecimal() or int(text) < 1:
        raise argparse.ArgumentTypeError(f"needs an integer above zero, got {text!r}")
    return int(text)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("fifo")
    parser.add_argument("steps", nargs="?", default=None, metavar="steps")
    parser.add_argument(
        "--modo",
        choices=(
            "pasos",
            "flecha",
            "atajos",
            "atajos-orca",
            "donde-estoy",
            "corte-decirtodo",
            "flujo",
            "control-relacion",
            "salir",
        ),
        default="pasos",
        dest="operation_mode",
    )
    parser.add_argument(
        "--tecla-lector", choices=("insert", "caps"), default="insert", dest="key_reader"
    )
    parser.add_argument("--repeticiones", type=read_repetitions, default=32, dest="repetitions")
    parser.add_argument("--intervalo-ms", type=int, default=700, dest="interval_ms")
    parser.add_argument("--lector-pid", type=int, default=0, dest="reader")
    options = parser.parse_args()
    global READER
    READER = LOCK_UPPERCASE if options.key_reader == "caps" else INSERT
    if options.operation_mode == "flecha":
        arrows(options.fifo, options.steps, options.repetitions, options.interval_ms)
    elif options.operation_mode == "salir":
        with_reader(options.fifo, KEY_Q)
    elif options.operation_mode == "atajos":
        shortcuts(options.fifo, options.steps, options.interval_ms, options.reader)
    elif options.operation_mode == "atajos-orca":
        shortcuts_orca(options.fifo, options.steps, options.interval_ms, options.reader)
    elif options.operation_mode == "donde-estoy":
        where_i_am(options.fifo, options.steps, options.repetitions, options.interval_ms)
    elif options.operation_mode == "control-relacion":
        query_relations(options.fifo, options.steps, os.environ["BLINDTEXT_FOCOS_BANCO"])
    elif options.operation_mode == "flujo":
        note(options.steps, "decir-todo")
        with_reader(options.fifo, DOWN)
        wait_until_ready(options.interval_ms)
    elif options.operation_mode == "corte-decirtodo":
        cutoff_say_all(options.fifo, options.steps, options.repetitions, options.interval_ms)
    else:
        steps(options.fifo, options.steps, options.interval_ms)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
