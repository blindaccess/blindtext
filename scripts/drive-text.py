#!/usr/bin/env python3
"""Manda por la fifo del teclado virtual la secuencia de teclas del escenario de texto.

uso: drive-text.py FIFO PASOS [--modo pasos|flecha] [--repeticiones N] [--intervalo-ms MS]
        [--tecla-lector insert|caps]

escribe una orden por línea en la fifo (`tecla HEX`, `pulsar HEX` o `soltar HEX`) y anota en PASOS
la hora monotónica y el nombre de cada paso, para que la medición sepa qué se esperaba oír.

`pasos` recorre: bajar a la línea vacía, bajar a la tercera, subir dos veces, ir al principio de la
línea, avanzar y retroceder por carácter, avanzar y retroceder por palabra con control, escribir
una letra, borrarla con retroceso, escribir otra y borrarla con suprimir, y en la entrada de una
línea escribir una letra y pulsar Enter; Escape y F1 van al final para comprobar que no hacen eco.

`flecha` baja de línea `--repeticiones` veces, una cada `--intervalo-ms`, para medir la latencia de
la tecla al primer cuadro audible.

`atajos` recorre los atajos del lector: lector+flecha abajo dice todo desde el cursor, una flecha
sola lo corta, lector+Tab dice dónde estoy en el campo, en una fila de la lista y en la casilla,
un espacio sobre la casilla la marca y otro la desmarca (el lector dice «marcada» y «no marcada»),
y lector+Q cierra el lector; después del cierre manda una flecha sola para comprobar que el
teclado vuelve a funcionar.

con `--tecla-lector caps` el modificador del lector es Bloq Mayús (f08.013) y el modo `atajos` suma,
antes de salir, un toque simple de esa tecla y una letra escrita después: la letra tiene que salir
en minúscula, porque el toque simple no cambia las mayúsculas.

`atajos-orca` es el mismo recorrido con las teclas del perfil de escritorio de orca: KP_Add para
decir todo, KP_Enter para dónde estoy e Insert+Q para salir.

`donde-estoy` repite lector+Tab `--repeticiones` veces para medir la latencia del atajo.

`corte-decirtodo` repite `--repeticiones` veces: lector+flecha abajo para decir todo, una pausa
corta para que suene la primera línea, una flecha sola que lo corta y otra pausa. cada corte deja
sus marcas internas (tecla, generación subida y primer cuadro tras el corte) en el interno.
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
    """escribe una orden completa en la fifo; el teclado virtual la lee sin bloquear."""
    send_order(fifo, order)


def combination(fifo: str, modifier: int, key_button: int) -> None:
    """manda una combinación: aprieta el modificador, pulsa y suelta la tecla, y lo suelta.

    la fifo del teclado virtual acepta `pulsar HEX` y `soltar HEX`, que es lo que permite
    combinaciones como Ctrl+L (Control_L = 0xFFE3, l = 0x6C) sin las teclas sueltas de siempre.
    """
    for order in (
        f"pulsar {modifier:X}",
        f"tecla {key_button:X}",
        f"soltar {modifier:X}",
    ):
        transmit_message(fifo, order)


def note(file_item: Path, object_name: str) -> None:
    """anota la hora monotónica y el nombre del paso, si se pidió archivo."""
    if file_item is None:
        return
    with Path(file_item).open("a", encoding="utf-8") as output_result:
        output_result.write(f"{time.monotonic_ns()} {object_name}\n")


def wait_until_ready(ms: int) -> None:
    time.sleep(ms / 1000)


def steps(fifo: str, file_item: Path, interval_ms: int) -> None:
    """la secuencia del escenario de pasos, con una pausa entre teclas."""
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
    """baja de línea varias veces, una por repetición, para medir la latencia."""
    for number in range(1, repetitions + 1):
        note(file_item, f"flecha-{number}")
        transmit_message(fifo, "tecla FF54")
        wait_until_ready(interval_ms)


def with_reader(fifo: str, key_button: int) -> None:
    """pulsa la tecla del lector, la tecla pedida y suelta todo."""
    transmit_message(fifo, f"pulsar {READER:X}")
    wait_until_ready(40)
    transmit_message(fifo, f"tecla {key_button:02X}")
    wait_until_ready(40)
    transmit_message(fifo, f"soltar {READER:X}")


def touch_simple(fifo: str) -> None:
    """aprieta y suelta la tecla del lector sola, sin otra tecla en el medio."""
    transmit_message(fifo, f"pulsar {READER:X}")
    wait_until_ready(60)
    transmit_message(fifo, f"soltar {READER:X}")


def shortcuts(fifo: str, file_item: Path, interval_ms: int, reader: int = 0) -> None:
    """el guion de los atajos del lector, con una pausa entre pasos."""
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


# Espera a que un proceso termine, también si nadie lo recogió todavía.
def wait_end(process: int, limit_s: float = 10.0) -> None:
    upper_bound = time.monotonic() + limit_s
    while time.monotonic() < upper_bound:
        try:
            with Path(f"/proc/{process}/stat").open(encoding="utf-8") as stat:
                if stat.read().rpartition(")")[2].split()[0] == "Z":
                    return
        except FileNotFoundError:
            return
        time.sleep(0.05)
    raise RuntimeError("el lector no cerró a tiempo")


def shortcuts_orca(fifo: str, file_item: Path, interval_ms: int) -> None:
    """el mismo guion de atajos, con la distribución de portátil de orca.

    las teclas sin modificador del perfil de escritorio (KP_Add para decir todo,
    KP_Enter para dónde estoy) no consiguen captura en esta sesión: la a11y
    devuelve id 0. con la distribución de portátil, y el modificador de orca en
    Insert, decir todo es Insert + punto y coma y dónde estoy es Insert + Enter,
    que son capturas con modificador como la de salir (Insert + Q), que sí anda.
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
        ("volver-al-texto", lambda: transmit_message(fifo, "tecla FF09")),
        ("salir", lambda: with_reader(fifo, KEY_Q)),
    ]
    for object_name, action_event in steps:
        note(file_item, object_name)
        action_event()
        wait_until_ready(interval_ms)
    note(file_item, "tecla-despues-de-salir")
    transmit_message(fifo, "tecla FF54")
    wait_until_ready(interval_ms)


def where_i_am(fifo: str, file_item: Path, repetitions: int, interval_ms: int) -> None:
    """repite lector+Tab para medir la latencia del atajo."""
    for number in range(1, repetitions + 1):
        note(file_item, f"donde-estoy-{number}")
        with_reader(fifo, TABULATOR)
        wait_until_ready(interval_ms)


def cutoff_say_all(fifo: str, file_item: Path, repetitions: int, interval_ms: int) -> None:
    """arranca decir todo, lo deja sonar un momento y lo corta con una flecha sola."""
    for number in range(1, repetitions + 1):
        note(file_item, f"decir-todo-{number}")
        with_reader(fifo, DOWN)
        wait_until_ready(interval_ms)
        note(file_item, f"cortar-{number}")
        transmit_message(fifo, "tecla FF54")
        wait_until_ready(interval_ms)


def query_relations(fifo: str, file_item: Path, provider: str) -> None:
    """Pide Dónde estoy después de cada foco y deja que el cuarto cierre el lector."""
    for number in range(1, 5):
        name_prefix = f"emitido: causa={number} "
        for _ in range(150):
            with Path(provider).open(encoding="utf-8") as events:
                if any(text_line.startswith(name_prefix) for text_line in events):
                    break
            wait_until_ready(50)
        else:
            raise RuntimeError(f"el proveedor no emitió el foco {number}")
        wait_until_ready(425)
        if number < 4:
            note(file_item, f"donde-estoy-{number}")
            with_reader(fifo, TABULATOR)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("fifo")
    parser.add_argument("steps", nargs="?", default=None, metavar="pasos")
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
    parser.add_argument("--repeticiones", type=int, default=32, dest="repetitions")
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
        shortcuts_orca(options.fifo, options.steps, options.interval_ms)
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
