#!/usr/bin/env python3
"""Mide los atajos del lector sobre el audio del sumidero y las horas de las teclas.

uso: analyze-shortcuts.py PASOS TECLAS (--tramos ARCHIVO | --pcm ARCHIVO) --modo donde-estoy|corte
        [--voz-espeak es-419]

PASOS es el archivo de pasos del guion (`PASO_ARCHIVO`) y TECLAS el que deja el teclado virtual
(`TECLADO_EVENTOS`), con una línea `tecla n=N ns=... simbolo=HEX` por pulsación.

`donde-estoy` empareja cada paso `donde-estoy-N` con la pulsación del tabulador que le sigue y mide
de esa tecla al arranque del primer tramo con señal en TRAMOS. Lo que suena después de la tecla
siguiente ya no es su respuesta.

`corte` empareja cada paso `cortar-decirtodo` o `cortar-N` con la pulsación de la flecha abajo
que le
sigue y mide de esa tecla a la última muestra distinta de cero del PCM crudo: lo que tarda la voz
vieja en
callarse.

Imprime una línea por muestra y el resumen `n=N p50_ms=X p95_ms=Y`.
"""

from __future__ import annotations

import argparse
import re
import struct
import sys
from pathlib import Path
from typing import Any

SYMBOL_TABULATOR = 0xFF09
SYMBOL_ARROW_DOWN = 0xFF54
# the only cut of the general script, and the ones of the script that repeats it
CUT_STEP = re.compile(r"cortar-(decirtodo|\d+)")
FREQUENCY = 48_000
NS_PER_SECOND = 1_000_000_000
FRAME = struct.Struct("<ff")


def read_steps(file_path: str) -> list[tuple[int, str]]:
    """las horas y los nombres de los pasos, en orden."""
    steps = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        parts = text_line.split(maxsplit=1)
        if len(parts) == 2 and parts[0].isdigit():
            steps.append((int(parts[0]), parts[1].strip()))
    return steps


def read_keys(file_path: str) -> list[tuple[int, int]]:
    """por cada pulsación, `(hora monotónica, keysym)`."""
    keycaps = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if not text_line.startswith("tecla "):
            continue
        data_fields = dict(couple.split("=", 1) for couple in text_line.split()[1:])
        keycaps.append((int(data_fields["ns"]), int(data_fields["simbolo"])))
    return keycaps


def read_segments(file_path: str) -> list[tuple[int, int]]:
    """los tramos con señal, como `(inicio, fin)` en nanosegundos monotónicos."""
    spans = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if not text_line.startswith("tramo "):
            continue
        data_fields = dict(couple.split("=", 1) for couple in text_line.split()[1:])
        spans.append((int(data_fields["ns_inicio"]), int(data_fields["ns_fin"])))
    return spans


def key_of_step(
    keycaps: list[tuple[int, int]],
    steps: list[tuple[int, str]],
    position: int,
    symbol: int,
    timeout_ms: int = 500,
) -> int | None:
    """la primera pulsación de `simbolo` de un paso, que termina cuando empieza el siguiente."""
    desde = steps[position][0]
    upper_bound = min(
        [desde + timeout_ms * 1_000_000, *(hour for hour, _ in steps if hour > desde)]
    )
    for hour, what in keycaps:
        if desde <= hour < upper_bound and what == symbol:
            return hour
    return None


def percentiles(samples: list[float]) -> tuple[float, float, float]:
    """p50, p95 y el máximo de una lista de milisegundos."""
    ordered = sorted(samples)
    p50 = ordered[len(ordered) // 2]
    p95 = ordered[min(len(ordered) - 1, round(0.95 * (len(ordered) - 1)))]
    return p50, p95, ordered[-1]


def where_i_am(
    steps: list[tuple[int, str]], keycaps: list[tuple[int, int]], spans: list[tuple[int, int]]
) -> int:
    """tecla del atajo al primer tramo con señal de cada paso."""
    samples = []
    for position, (_, object_name) in enumerate(steps):
        if not object_name.startswith("donde-estoy-"):
            continue
        key_button = key_of_step(keycaps, steps, position, SYMBOL_TABULATOR)
        if key_button is None:
            print(f"paso={object_name} sin_tecla")
            continue
        startup_layer = next(
            (startup_state for startup_state, _ in spans if startup_state >= key_button), None
        )
        following = next((hour for hour, _ in keycaps if hour > key_button), None)
        if startup_layer is None or (following is not None and startup_layer >= following):
            print(f"paso={object_name} sin_audio")
            continue
        latency = (startup_layer - key_button) / 1e6
        samples.append(latency)
        print(f"paso={object_name} tecla_a_audible_ms={latency:.2f}")
    if not samples:
        print("sin muestras")
        return 1
    p50, p95, greatest = percentiles(samples)
    print(f"n={len(samples)} p50_ms={p50:.2f} p95_ms={p95:.2f} maximo_ms={greatest:.2f}")
    return 0


def cutoff(steps: list[tuple[int, str]], keycaps: list[tuple[int, int]], pcm: str) -> int:
    """tecla a la última muestra con señal: lo que tarda en callarse la voz vieja."""
    with Path(pcm + ".inicio").open(encoding="utf-8") as hour:
        start_pcm = int(hour.readline().strip())
    cuts = [position for position, step in enumerate(steps) if CUT_STEP.fullmatch(step[1])]
    samples = []
    for position in cuts:
        object_name = steps[position][1]
        latency = one_cutoff(
            key_of_step(keycaps, steps, position, SYMBOL_ARROW_DOWN), start_pcm, pcm
        )
        if isinstance(latency, str):
            print(f"paso={object_name} {latency}")
            continue
        samples.append(latency)
        print(f"paso={object_name} tecla_a_ultima_ms={latency:.2f}")
    if not cuts:
        print("sin pasos de corte")
        return 1
    if len(samples) > 1:
        p50, p95, greatest = percentiles(samples)
        print(f"n={len(samples)} p50_ms={p50:.2f} p95_ms={p95:.2f} maximo_ms={greatest:.2f}")
    return 0 if len(samples) == len(cuts) else 1


# A voice that sounds has no silence as long as this one.
WINDOW_BEFORE_MS = 10


def one_cutoff(key_button: int | None, start_pcm: int, pcm: str) -> float | str:
    """los milisegundos que tarda un corte en callar la voz, o por qué no se pudo medir."""
    if key_button is None:
        return "sin_tecla"
    desde = round((key_button - start_pcm) * FREQUENCY / NS_PER_SECOND)
    before = FREQUENCY * WINDOW_BEFORE_MS // 1000
    if desde < before:
        return "sin_grabacion_previa"
    # Without a voice when the key comes, what sounds later is its answer and not a cut.
    if not any(left_channel(pcm, desde - before, before)):
        return "sin_voz_previa"
    # The old voice goes silent before the new phrase starts: the first 10 ms silence after the key
    # is searched and the last sample with signal before that gap is taken.
    last_signal, silence = None, 0
    for item_position, sample in enumerate(left_channel(pcm, desde, FREQUENCY // 2)):
        silence = 0 if sample else silence + 1
        if sample:
            last_signal = item_position
        elif silence == FREQUENCY // 100:
            break
    else:
        return "sin_silencio"
    if last_signal is None:
        return "sin_audio"
    return (start_pcm + (desde + last_signal) * NS_PER_SECOND // FREQUENCY - key_button) / 1e6


def left_channel(pcm: str, desde: int, pictures: int) -> list[Any]:
    """el canal izquierdo de esos cuadros del crudo, que es estéreo f32 entrelazado."""
    with Path(pcm).open("rb") as raw_bytes:
        raw_bytes.seek(desde * FRAME.size)
        data = raw_bytes.read(pictures * FRAME.size)
    usable = len(data) - len(data) % FRAME.size
    return [left_value for left_value, _ in FRAME.iter_unpack(data[:usable])]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("steps", metavar="pasos")
    parser.add_argument("keycaps", metavar="teclas")
    parser.add_argument("--tramos", dest="spans")
    parser.add_argument("--pcm")
    parser.add_argument(
        "--modo", choices=("donde-estoy", "corte"), required=True, dest="operation_mode"
    )
    options = parser.parse_args()
    steps = read_steps(options.steps)
    keycaps = read_keys(options.keycaps)
    if options.operation_mode == "donde-estoy":
        if options.spans is None:
            print("error: --modo donde-estoy pide --tramos", file=sys.stderr)
            return 2
        return where_i_am(steps, keycaps, read_segments(options.spans))
    if options.pcm is None:
        print("error: --modo corte pide --pcm", file=sys.stderr)
        return 2
    return cutoff(steps, keycaps, options.pcm)


if __name__ == "__main__":
    sys.exit(main())
