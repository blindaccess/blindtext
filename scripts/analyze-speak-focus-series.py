#!/usr/bin/env python3
"""Junta series de `blindtext diagnostico hablar-foco`: percentiles por tramo y por frase.

uso: scripts/analyze-speak-focus-series.py SERIE1.txt SERIE2.txt ...
usa el rango más cercano, igual que `banco_latencia`; imprime microsegundos y las cuentas del
cierre.
si las series traen líneas `despertar_bus` (f11.029), imprime también sus percentiles: lo que tardó
el núcleo en tomar cada foco desde que el hilo del bus lo publicó.
"""

import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any


def range_extent(sequence_set: list[Any], p: int) -> float:
    s = sorted(sequence_set)
    r = max(1, -(-p * len(s) // 100))
    return s[r - 1]


def read_wakeups(file_path: str) -> list[Any]:
    """microsegundos de cada línea `despertar_bus` de la serie."""
    output_result = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("despertar_bus"):
            m = re.search(r"nanos=(\d+)", text_line)
            if m:
                output_result.append(int(m.group(1)) / 1000.0)
    return output_result


def read_from(file_path: str) -> tuple[Any, Any, Any, Any]:
    marks = defaultdict(dict)
    phrases = {}
    end_point = {}
    audio = {}
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if text_line.startswith("marca: "):
            data_fields = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(data_fields["causa"])][data_fields["nombre"]] = int(data_fields["nanos"])
        elif text_line.startswith("dicho: "):
            m = re.search(r"causa=(\d+) frase=(.*)$", text_line)
            if m:
                phrases[int(m.group(1))] = m.group(2).strip().strip('"')
        elif text_line.startswith("hablar_foco_fin"):
            end_point = {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)", text_line)}
        elif text_line.startswith(("audio_callback", "cuanto_efectivo", "audio_cortes")):
            audio.update((k, int(v)) for k, v in re.findall(r"(\w+)=(-?\d+)", text_line))
    return marks, phrases, end_point, audio


SEGMENTS = [
    ("evento->foco resuelto", "evento_recibido", "foco_resuelto"),
    ("foco resuelto->orden a voz", "foco_resuelto", "orden_a_voz"),
    ("orden a voz->primer pcm", "orden_a_voz", "primer_pcm_escrito"),
    ("primer pcm->primer cuadro entregado", "primer_pcm_escrito", "primer_cuadro_entregado"),
    ("orden a voz->primer cuadro entregado", "orden_a_voz", "primer_cuadro_entregado"),
    (
        "primer cuadro entregado->primer cuadro audible",
        "primer_cuadro_entregado",
        "primer_cuadro_audible",
    ),
    ("orden a voz->primer cuadro audible", "orden_a_voz", "primer_cuadro_audible"),
    ("punta a punta (a primer pcm escrito)", "evento_recibido", "primer_pcm_escrito"),
    ("punta a punta (a primer cuadro entregado)", "evento_recibido", "primer_cuadro_entregado"),
    ("punta a punta (a primer cuadro audible)", "evento_recibido", "primer_cuadro_audible"),
]


class Series:
    """Lo que se junta de todas las series: duraciones por tramo y por frase, y lo que faltó."""

    def __init__(self) -> None:
        self.spans: dict[str, list[float]] = defaultdict(list)
        self.per_phrase: dict[str, list[float]] = defaultdict(list)
        self.audible_per_phrase: dict[str, list[float]] = defaultdict(list)
        self.unfinished_items = 0
        self.without_frame = 0
        self.without_audible = 0

    # Suma las marcas de una causa. Dice si estaba completa.
    def add(self, phrase: str, m: dict[str, int]) -> bool:
        if "primer_pcm_escrito" not in m or "evento_recibido" not in m:
            self.unfinished_items += 1
            return False
        for object_name, a, b in SEGMENTS:
            if a in m and b in m:
                self.spans[object_name].append((m[b] - m[a]) / 1000.0)
        self.per_phrase[phrase].append((m["primer_pcm_escrito"] - m["evento_recibido"]) / 1000.0)
        if "primer_cuadro_audible" in m and "orden_a_voz" in m:
            self.audible_per_phrase[phrase].append(
                (m["primer_cuadro_audible"] - m["orden_a_voz"]) / 1000.0
            )
        self.without_frame += "primer_cuadro_entregado" not in m
        self.without_audible += "primer_cuadro_audible" not in m
        return True

    # Imprime los percentiles de cada tramo.
    def print_spans(self) -> None:
        for object_name, _, _ in SEGMENTS:
            if s := self.spans[object_name]:
                print(f"{object_name}: {tail_figures(s)}")

    # Imprime los percentiles de cada frase.
    def print_phrases(self) -> None:
        for phrase, s in sorted(self.per_phrase.items()):
            print(
                f"  frase {phrase!r}: n={len(s)} min {min(s):.1f} p50 {range_extent(s, 50):.1f} "
                f"p95 {range_extent(s, 95):.1f} max {max(s):.1f} (us)"
            )
        for phrase, s in sorted(self.audible_per_phrase.items()):
            print(
                f"  frase {phrase!r}, orden a voz->primer cuadro audible: n={len(s)} p50 "
                f"{range_extent(s, 50):.1f} p95 {range_extent(s, 95):.1f} p99 "
                f"{range_extent(s, 99):.1f} (us)"
            )


# La cantidad, los percentiles y el máximo de una lista de duraciones.
def tail_figures(s: list[float]) -> str:
    return (
        f"n={len(s)} p50 {range_extent(s, 50):.1f} p95 {range_extent(s, 95):.1f} "
        f"p99 {range_extent(s, 99):.1f} max {max(s):.1f} (us)"
    )


def main(routes: list[str]) -> None:
    series = Series()
    wakeups = []
    for file_path in routes:
        wakeups.extend(read_wakeups(file_path))
        marks, phrases, end_point, audio = read_from(file_path)
        complete_items = sum(series.add(phrases.get(cause, "?"), m) for cause, m in marks.items())
        print(f"{file_path}: causas completas {complete_items}; fin {end_point}")
        if audio:
            print(f"  audio y cuanto: {audio}")
    print(
        f"causas incompletas (todas las series): {series.unfinished_items}; completas sin primer "
        f"cuadro entregado: {series.without_frame}, sin primer cuadro audible: "
        f"{series.without_audible}"
    )
    series.print_spans()
    if wakeups:
        print(f"despertar del núcleo por el bus: {tail_figures(wakeups)}")
    series.print_phrases()


if __name__ == "__main__":
    main(sys.argv[1:])
