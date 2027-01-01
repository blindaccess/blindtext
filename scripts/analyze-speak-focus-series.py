#!/usr/bin/env python3
"""Joins series of `blindtext diagnostico hablar-foco`: percentiles by span and by phrase.

usage: scripts/analyze-speak-focus-series.py SERIES1.txt SERIES2.txt ...
It uses the nearest rank, like `latency_benchmark`, and prints microseconds and the counts of the
end.
If the series have `despertar_bus` lines (f11.029), it also prints their percentiles: how long the
core took to take each focus since the thread of the bus published it.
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
    """The microseconds of each `despertar_bus` line of the series."""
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
    ("event->resolved focus", "evento_recibido", "foco_resuelto"),
    ("resolved focus->order to the voice", "foco_resuelto", "orden_a_voz"),
    ("order to the voice->first pcm", "orden_a_voz", "primer_pcm_escrito"),
    ("first pcm->first delivered frame", "primer_pcm_escrito", "primer_cuadro_entregado"),
    ("order to the voice->first delivered frame", "orden_a_voz", "primer_cuadro_entregado"),
    (
        "first delivered frame->first audible frame",
        "primer_cuadro_entregado",
        "primer_cuadro_audible",
    ),
    ("order to the voice->first audible frame", "orden_a_voz", "primer_cuadro_audible"),
    ("end to end (to the first written pcm)", "evento_recibido", "primer_pcm_escrito"),
    ("end to end (to the first delivered frame)", "evento_recibido", "primer_cuadro_entregado"),
    ("end to end (to the first audible frame)", "evento_recibido", "primer_cuadro_audible"),
]


class Series:
    """What is joined from every series: durations by span and by phrase, and what was missing."""

    def __init__(self) -> None:
        self.spans: dict[str, list[float]] = defaultdict(list)
        self.per_phrase: dict[str, list[float]] = defaultdict(list)
        self.audible_per_phrase: dict[str, list[float]] = defaultdict(list)
        self.unfinished_items = 0
        self.without_frame = 0
        self.without_audible = 0

    # Adds the marks of a cause. Tells if it was complete.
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

    # Prints the percentiles of each span.
    def print_spans(self) -> None:
        for object_name, _, _ in SEGMENTS:
            if s := self.spans[object_name]:
                print(f"{object_name}: {tail_figures(s)}")

    # Prints the percentiles of each phrase.
    def print_phrases(self) -> None:
        for phrase, s in sorted(self.per_phrase.items()):
            print(
                f"  phrase {phrase!r}: n={len(s)} min {min(s):.1f} p50 {range_extent(s, 50):.1f} "
                f"p95 {range_extent(s, 95):.1f} max {max(s):.1f} (us)"
            )
        for phrase, s in sorted(self.audible_per_phrase.items()):
            print(
                f"  phrase {phrase!r}, order to the voice->first audible frame: n={len(s)} p50 "
                f"{range_extent(s, 50):.1f} p95 {range_extent(s, 95):.1f} p99 "
                f"{range_extent(s, 99):.1f} (us)"
            )


# The number, the percentiles and the maximum of a list of durations.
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
        print(f"{file_path}: complete causes {complete_items}; end {end_point}")
        if audio:
            print(f"  audio and quantum: {audio}")
    print(
        f"incomplete causes (all series): {series.unfinished_items}; complete without a first "
        f"delivered frame: {series.without_frame}, without a first audible frame: "
        f"{series.without_audible}"
    )
    series.print_spans()
    if wakeups:
        print(f"wake-up of the core by the bus: {tail_figures(wakeups)}")
    series.print_phrases()


if __name__ == "__main__":
    main(sys.argv[1:])
