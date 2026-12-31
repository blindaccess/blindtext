#!/usr/bin/python3
"""Escribe la página de prueba de los navegadores para medir viajes por foco (f06.030).

uso: scripts/toolkit-page.py MODO ARCHIVO

MODO es controles (12 botones «Botón 1» a «Botón 12», el foco lo mueve la tecla Tab) o lista (una
lista de 40 opciones «Fila 1» a «Fila 40» con el foco, que la flecha abajo recorre). Es lo mismo que
`application-toolkit.py` hace para GTK y Qt.
"""

from __future__ import annotations

import sys
from pathlib import Path


def page(operation_mode: str) -> str:
    if operation_mode == "controles":
        message_body = "".join(f"<button>Botón {n}</button><br>\n" for n in range(1, 13))
    else:
        options = "".join(f"<option>Fila {n}</option>\n" for n in range(1, 41))
        message_body = (
            f'<select size="40" autofocus aria-label="lista de prueba">\n{options}</select>\n'
            '<script>document.querySelector("select").focus()</script>\n'
        )
    return (
        '<!doctype html><html lang="es"><meta charset="utf-8"><title>prueba '
        f"toolkit</title><body>\n{message_body}</body></html>\n"
    )


def main() -> int:
    if len(sys.argv) != 3 or sys.argv[1] not in ("controles", "lista"):
        print(__doc__)
        return 2
    with Path(sys.argv[2]).open("w", encoding="utf-8") as file_item:
        file_item.write(page(sys.argv[1]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
