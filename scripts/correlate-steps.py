#!/usr/bin/env python3
"""Ubica por correlación la frase esperada en cada paso del guion de la app de prueba.

uso: correlate-steps.py PCM PASOS --esperado PASO=FRASE [--esperado PASO=FRASE ...]
        [--umbral 0.4] [--voz-espeak es-419] [--margen-ms 50]

PCM es el crudo estéreo f32 que deja `recording-sink.py --crudo` y PASOS el archivo que escribe
el guion de la app (`PASO_ARCHIVO`): una línea por paso, con la hora monotónica y el nombre. La
ventana de cada paso va desde su hora menos un segundo hasta la hora del paso siguiente más un
segundo: la frase puede arrancar un poco antes o después del paso, y la ventana deja ver las dos
cosas. La frase se sintetiza con espeak-ng como en las otras mediciones, con la plantilla pedida
(900 ms por omisión, el arranque de la frase), y se correlaciona contra el canal izquierdo; se
informa la hora de inicio relativa al paso y la correlación máxima.

salida: `paso=N frase=TEXTO inicio_ms=X ncc=Y` si pasa el umbral, o `paso=N frase=TEXTO
sin_correlacion ncc=Y`.

Necesita numpy y espeak-ng. Solo para las mediciones.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np
from correlation import FREQUENCY_GRAPH, correlation, read_raw, synthesize, time_start


def read_steps(file_path: str) -> list[tuple[int, str]]:
    """las horas y los nombres de los pasos, en orden."""
    steps: list[tuple[int, str]] = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        parts = text_line.split(maxsplit=1)
        if len(parts) == 2 and parts[0].isdigit():
            steps.append((int(parts[0]), parts[1].strip()))
    return steps


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("pcm")
    parser.add_argument("steps", metavar="pasos")
    parser.add_argument("--esperado", action="append", default=[], dest="anticipated")
    parser.add_argument("--umbral", type=float, default=0.4, dest="threshold")
    parser.add_argument("--voz-espeak", default="es-419", dest="speech_espeak")
    parser.add_argument("--margen-ms", type=float, default=1000.0, dest="margin_ms")
    parser.add_argument("--plantilla-ms", type=float, default=900.0, dest="template_ms")
    options = parser.parse_args()

    steps = read_steps(options.steps)
    if not steps:
        print("error: el archivo de pasos está vacío", file=sys.stderr)
        return 2
    startup_state = time_start(options.pcm, None)
    event_signal = read_raw(options.pcm, FREQUENCY_GRAPH)
    margin = round(options.margin_ms * 1_000_000)
    failures = 0
    for anticipated in options.anticipated:
        if "=" not in anticipated:
            print(f"error: --esperado pide PASO=FRASE, llegó {anticipated!r}", file=sys.stderr)
            return 2
        object_name, phrase = anticipated.split("=", 1)
        item_index = next((i for i, (_, step) in enumerate(steps) if step == object_name), None)
        if item_index is None:
            print(f"paso={object_name} sin_paso")
            failures += 1
            continue
        desde_ns = steps[item_index][0] - margin
        hasta_ns = (
            steps[item_index + 1][0] + margin
            if item_index + 1 < len(steps)
            else steps[item_index][0] + 5_000_000_000
        )
        desde = max(0, round((desde_ns - startup_state) * FREQUENCY_GRAPH / 1_000_000_000))
        hasta = min(
            len(event_signal), round((hasta_ns - startup_state) * FREQUENCY_GRAPH / 1_000_000_000)
        )
        template = synthesize(
            phrase, "espeak-ng", FREQUENCY_GRAPH, options.template_ms, options.speech_espeak
        )
        if hasta <= desde or template.size == 0 or template.size > hasta - desde:
            print(f"paso={object_name} frase={phrase!r} sin_correlacion ncc=0.000")
            failures += 1
            continue
        input_values = correlation(template, event_signal[desde:hasta])
        if input_values.size == 0:
            print(f"paso={object_name} frase={phrase!r} sin_correlacion ncc=0.000")
            failures += 1
            continue
        item_position = int(np.argmax(input_values))
        greatest = float(input_values[item_position])
        when = startup_state + round((desde + item_position) * 1_000_000_000 / FREQUENCY_GRAPH)
        comparative_relation = (when - steps[item_index][0]) / 1e6
        if greatest < options.threshold:
            print(f"paso={object_name} frase={phrase!r} sin_correlacion ncc={greatest:.3f}")
            failures += 1
        else:
            print(
                f"paso={object_name} frase={phrase!r} inicio_ms={comparative_relation:.1f} "
                f"ncc={greatest:.3f}"
            )
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
