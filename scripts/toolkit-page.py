#!/usr/bin/python3
"""Writes the test page of the browsers, to measure round trips by focus (f06.030).

usage: scripts/toolkit-page.py MODE FILE

MODE is controles (12 buttons «Botón 1» to «Botón 12», where the Tab key moves the focus) or lista
(a list of 40 options «Fila 1» to «Fila 40» with the focus, which the down arrow goes through). It
is what `application-toolkit.py` does for GTK and Qt.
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
