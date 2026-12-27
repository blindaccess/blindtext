#!/usr/bin/env python3
"""Arma el informe lado a lado de una corrida de scripts/compare-with-orca.sh.

Lee el jsonl de `output_recorder.py` de orca (un registro por presentación
de voz) y el volcado de `BLINDTEXT_REGISTRAR_DICHOS` de blindtext (una frase
por línea, causa y texto separados por tabulación), y escribe un informe de
texto con los dos lados ordenados y agrupados por paso del recorrido.
"""

from __future__ import annotations

import argparse
import json
import re
import sys

# An Orca announcement in its debug output: `HH:MM:SS.micro - SPEECH OUTPUT: '<texto>'{...}`
_PRESENTATION = re.compile(r" - SPEECH OUTPUT: '(.*)'\{")


def read_orca_debug(file_path: str) -> list[str]:
    """Devuelve los textos presentados por orca, en orden, leídos de su --debug-file."""
    texts = []
    with open(file_path, encoding="utf-8", errors="replace") as file_item:
        for text_line in file_item:
            match_result = _PRESENTATION.search(text_line)
            if match_result is None:
                continue
            spoken_text = match_result.group(1).strip()
            if spoken_text:
                texts.append(spoken_text)
    return texts


def read_orca(file_path: str) -> list[str]:
    """Devuelve los textos de voz del jsonl de orca, en orden.

    Los registros con `kind` distinto de `speech` (por ejemplo `interrupt`)
    no dicen nada: se descartan.
    """
    texts = []
    with open(file_path, encoding="utf-8") as file_item:
        for text_line in file_item:
            text_line = text_line.strip()
            if not text_line:
                continue
            try:
                registration = json.loads(text_line)
            except json.JSONDecodeError:
                continue
            if registration.get("kind") != "speech":
                continue
            spoken_text = (registration.get("text") or "").strip()
            if spoken_text:
                texts.append(spoken_text)
    return texts


def read_blindtext(file_path: str) -> list[str]:
    """Devuelve las frases dichas por blindtext, en orden."""
    phrases = []
    with open(file_path, encoding="utf-8") as file_item:
        for text_line in file_item:
            text_line = text_line.rstrip("\n")
            if not text_line:
                continue
            _, _, phrase = text_line.partition("\t")
            if phrase:
                phrases.append(phrase)
    return phrases


def is_output(spoken_text: str) -> bool:
    """El cierre del lector."""
    return "Lector cerrado" in spoken_text


def is_say_all(spoken_text: str) -> bool:
    """Una línea del texto de la app que lee decir todo."""
    return bool(
        re.match(
            r"^(linea uno|linea tres|linea de relleno (uno|dos|tres)|en blanco)$",
            spoken_text.strip(" .;,"),
        )
    )


def is_where_i_am(spoken_text: str) -> bool:
    """Un dónde estoy del campo de texto, la lista o la casilla."""
    bajo = spoken_text.lower()
    return (
        ("texto de prueba" in bajo or "editable" in bajo)
        and ("editable" in bajo or "seleccionado" in bajo or "casilla" in bajo or "marcada" in bajo)
    )


def group_items(phrases: list[str]) -> list[tuple[str, list[str]]]:
    """Agrupa por paso: ventana y foco, decir todo, dónde estoy, recorrido, salida."""
    steps: dict[str, list[str]] = {
        "ventana y foco": [],
        "decir todo": [],
        "dónde estoy": [],
        "recorrido con Tab": [],
        "salida": [],
    }
    for phrase in phrases:
        if is_output(phrase):
            steps["salida"].append(phrase)
        elif is_say_all(phrase):
            steps["decir todo"].append(phrase)
        elif is_where_i_am(phrase):
            steps["dónde estoy"].append(phrase)
        elif steps["decir todo"]:
            steps["recorrido con Tab"].append(phrase)
        else:
            steps["ventana y foco"].append(phrase)
    return list(steps.items())


def write_report(orca: list[str], blindtext: list[str], output_result: str) -> None:
    """Escribe el informe agrupado de los dos lados."""
    line_count = ["# lo presentado por orca y lo dicho por blindtext, por paso", ""]
    sides = [("orca", group_items(orca)), ("blindtext", group_items(blindtext))]
    names = [object_name for object_name, _ in sides[0][1]]
    for item_index, object_name in enumerate(names):
        line_count.append(f"## {object_name}")
        line_count.append("")
        for accessible_label, groups in sides:
            line_count.append(f"{accessible_label}:")
            phrases = groups[item_index][1]
            if not phrases:
                line_count.append("  (nada)")
            for phrase in phrases:
                line_count.append(f"  - {phrase}")
            line_count.append("")
    with open(output_result, "w", encoding="utf-8") as file_item:
        file_item.write("\n".join(line_count) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--orca", default=None, help="jsonl del output_recorder")
    parser.add_argument("--orca-debug", dest="orca_debug", default=None,
                        help="debug de orca; de ahí salen las líneas SPEECH OUTPUT")
    parser.add_argument("--dichos", required=True, dest='sayings')
    parser.add_argument("--salida", required=True, dest='output_result')
    options = parser.parse_args()
    if not options.orca_debug and not options.orca:
        parser.error("falta --orca o --orca-debug")
    # An empty file is a reader that said nothing. A missing one is a run that did not end.
    try:
        orca = read_orca_debug(options.orca_debug) if options.orca_debug else read_orca(options.orca)
        blindtext = read_blindtext(options.sayings)
    except FileNotFoundError as error:
        print(f"error: falta {error.filename}: esa corrida no terminó", file=sys.stderr)
        return 1
    write_report(orca, blindtext, options.output_result)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
