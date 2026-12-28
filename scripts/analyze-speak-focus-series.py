#!/usr/bin/env python3
"""Junta series de `blindtext diagnostico hablar-foco`: percentiles por tramo y por frase.

uso: scripts/analyze-speak-focus-series.py SERIE1.txt SERIE2.txt ...
usa el rango más cercano, igual que `banco_latencia`; imprime microsegundos y las cuentas del cierre.
si las series traen líneas `despertar_bus` (f11.029), imprime también sus percentiles: lo que tardó
el núcleo en tomar cada foco desde que el hilo del bus lo publicó.
"""
import re
import sys
from collections import defaultdict


def range_extent(sequence_set, p):
    s = sorted(sequence_set)
    r = max(1, -(-p * len(s) // 100))
    return s[r - 1]

def read_wakeups(file_path):
    """microsegundos de cada línea `despertar_bus` de la serie."""
    output_result = []
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("despertar_bus"):
            m = re.search(r"nanos=(\d+)", text_line)
            if m:
                output_result.append(int(m.group(1)) / 1000.0)
    return output_result

def read_from(file_path):
    marks = defaultdict(dict)
    phrases = {}
    end_point = {}
    audio = {}
    for text_line in open(file_path, encoding="utf-8"):
        if text_line.startswith("marca: "):
            data_fields = dict(re.findall(r"(\w+)=(\S+)", text_line))
            marks[int(data_fields["causa"])][data_fields["nombre"]] = int(data_fields["nanos"])
        elif text_line.startswith("dicho: "):
            m = re.search(r"causa=(\d+) frase=(.*)$", text_line)
            if m:
                phrases[int(m.group(1))] = m.group(2).strip().strip('"')
        elif text_line.startswith("hablar_foco_fin"):
            end_point = dict((k, int(v)) for k, v in re.findall(r"(\w+)=(\d+)", text_line))
        elif text_line.startswith(("audio_callback", "cuanto_efectivo", "audio_cortes")):
            audio.update((k, int(v)) for k, v in re.findall(r"(\w+)=(-?\d+)", text_line))
    return marks, phrases, end_point, audio

SEGMENTS = [
    ("evento->foco resuelto", "evento_recibido", "foco_resuelto"),
    ("foco resuelto->orden a voz", "foco_resuelto", "orden_a_voz"),
    ("orden a voz->primer pcm", "orden_a_voz", "primer_pcm_escrito"),
    ("primer pcm->primer cuadro entregado", "primer_pcm_escrito", "primer_cuadro_entregado"),
    ("orden a voz->primer cuadro entregado", "orden_a_voz", "primer_cuadro_entregado"),
    ("primer cuadro entregado->primer cuadro audible", "primer_cuadro_entregado", "primer_cuadro_audible"),
    ("orden a voz->primer cuadro audible", "orden_a_voz", "primer_cuadro_audible"),
    ("punta a punta (a primer pcm escrito)", "evento_recibido", "primer_pcm_escrito"),
    ("punta a punta (a primer cuadro entregado)", "evento_recibido", "primer_cuadro_entregado"),
    ("punta a punta (a primer cuadro audible)", "evento_recibido", "primer_cuadro_audible"),
]

def main(routes):
    spans = defaultdict(list)
    per_phrase = defaultdict(list)
    audible_per_phrase = defaultdict(list)
    unfinished_items = 0
    without_frame = 0
    without_audible = 0
    wakeups = []
    for file_path in routes:
        wakeups.extend(read_wakeups(file_path))
        marks, phrases, end_point, audio = read_from(file_path)
        complete_items = 0
        for cause, m in marks.items():
            if "primer_pcm_escrito" not in m or "evento_recibido" not in m:
                unfinished_items += 1
                continue
            complete_items += 1
            for object_name, a, b in SEGMENTS:
                if a in m and b in m:
                    spans[object_name].append((m[b] - m[a]) / 1000.0)
            per_phrase[phrases.get(cause, "?")].append((m["primer_pcm_escrito"] - m["evento_recibido"]) / 1000.0)
            if "primer_cuadro_audible" in m and "orden_a_voz" in m:
                audible_per_phrase[phrases.get(cause, "?")].append(
                    (m["primer_cuadro_audible"] - m["orden_a_voz"]) / 1000.0)
            if "primer_cuadro_entregado" not in m:
                without_frame += 1
            if "primer_cuadro_audible" not in m:
                without_audible += 1
        print(f"{file_path}: causas completas {complete_items}; fin {end_point}")
        if audio:
            print(f"  audio y cuanto: {audio}")
    print(f"causas incompletas (todas las series): {unfinished_items}; completas sin primer cuadro entregado: {without_frame}, sin primer cuadro audible: {without_audible}")
    for object_name, _, _ in SEGMENTS:
        s = spans[object_name]
        if s:
            print(f"{object_name}: n={len(s)} p50 {range_extent(s,50):.1f} p95 {range_extent(s,95):.1f} p99 {range_extent(s,99):.1f} max {max(s):.1f} (us)")
    if wakeups:
        s = wakeups
        print(f"despertar del núcleo por el bus: n={len(s)} p50 {range_extent(s,50):.1f} p95 {range_extent(s,95):.1f} p99 {range_extent(s,99):.1f} max {max(s):.1f} (us)")
    for phrase, s in sorted(per_phrase.items()):
        print(f"  frase {phrase!r}: n={len(s)} min {min(s):.1f} p50 {range_extent(s,50):.1f} p95 {range_extent(s,95):.1f} max {max(s):.1f} (us)")
    for phrase, s in sorted(audible_per_phrase.items()):
        print(f"  frase {phrase!r}, orden a voz->primer cuadro audible: n={len(s)} p50 {range_extent(s,50):.1f} p95 {range_extent(s,95):.1f} p99 {range_extent(s,99):.1f} (us)")


if __name__ == "__main__":
    main(sys.argv[1:])
