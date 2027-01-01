#!/usr/bin/env python3
"""Measures the shortcuts of the reader on the audio of the sink and the times of the keys.

usage: analyze-shortcuts.py STEPS KEYS (--tramos FILE | --pcm FILE) --modo donde-estoy|corte
        [--voz-espeak es-419]

STEPS is the file of steps of the script (`PASO_ARCHIVO`) and KEYS the one that the virtual keyboard
leaves (`TECLADO_EVENTOS`), with a line `tecla n=N ns=... simbolo=HEX` for each press.

`donde-estoy` pairs each step `donde-estoy-N` with the press of Tab that follows it and measures
from that key to the start of the first span with signal. What sounds after the next key is no
longer its answer.

`corte` pairs each step `cortar-decirtodo` or `cortar-N` with the press of the down arrow that
follows it and measures from that key to the last sample of the raw PCM that is not zero: how long
the old voice takes to be silent.

Prints a line for each sample and the summary `n=N p50_ms=X p95_ms=Y`.
"""

from __future__ import annotations

import argparse
import re
import struct
import sys
from pathlib import Path
from typing import Any

from sample_statistics import percentile_range_nearest

SYMBOL_TABULATOR = 0xFF09
SYMBOL_ARROW_DOWN = 0xFF54
# the only cut of the general script, and the ones of the script that repeats it
CUT_STEP = re.compile(r"cortar-(decirtodo|\d+)")
FREQUENCY = 48_000
NS_PER_SECOND = 1_000_000_000
FRAME = struct.Struct("<ff")


def read_steps(file_path: str) -> list[tuple[int, str]]:
    """The times and the names of the steps, in order."""
    steps = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        parts = text_line.split(maxsplit=1)
        if len(parts) == 2 and parts[0].isdigit():
            steps.append((int(parts[0]), parts[1].strip()))
    return steps


def read_keys(file_path: str) -> list[tuple[int, int]]:
    """For each press, `(monotonic time, keysym)`."""
    keycaps = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        if not text_line.startswith("tecla "):
            continue
        data_fields = dict(couple.split("=", 1) for couple in text_line.split()[1:])
        keycaps.append((int(data_fields["ns"]), int(data_fields["simbolo"])))
    return keycaps


def read_segments(file_path: str) -> list[tuple[int, int]]:
    """The spans with signal, as `(start, end)` in monotonic nanoseconds."""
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
    """The first press of that symbol in a step, which ends when the next one starts."""
    since = steps[position][0]
    upper_bound = min(
        [since + timeout_ms * 1_000_000, *(hour for hour, _ in steps if hour > since)]
    )
    for hour, what in keycaps:
        if since <= hour < upper_bound and what == symbol:
            return hour
    return None


def percentiles(samples: list[float]) -> tuple[float, float, float]:
    """p50, p95 and the maximum of a list of milliseconds."""
    p50, p95 = (percentile_range_nearest(samples, rank) for rank in (50, 95))
    return p50, p95, max(samples)


def where_i_am(
    steps: list[tuple[int, str]], keycaps: list[tuple[int, int]], spans: list[tuple[int, int]]
) -> int:
    """From the key of the shortcut to the first span with signal of each step."""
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
        print("no samples")
        return 1
    p50, p95, greatest = percentiles(samples)
    print(f"n={len(samples)} p50_ms={p50:.2f} p95_ms={p95:.2f} maximo_ms={greatest:.2f}")
    return 0


def cutoff(steps: list[tuple[int, str]], keycaps: list[tuple[int, int]], pcm: str) -> int:
    """From the key to the last sample with signal: how long the old voice takes to be silent."""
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
        print("no steps of a cut")
        return 1
    if len(samples) > 1:
        p50, p95, greatest = percentiles(samples)
        print(f"n={len(samples)} p50_ms={p50:.2f} p95_ms={p95:.2f} maximo_ms={greatest:.2f}")
    return 0 if len(samples) == len(cuts) else 1


# A voice that sounds has no silence as long as this one.
WINDOW_BEFORE_MS = 10


def one_cutoff(key_button: int | None, start_pcm: int, pcm: str) -> float | str:
    """The milliseconds that a cut takes to silence the voice, or why it was not measured."""
    if key_button is None:
        return "sin_tecla"
    since = round((key_button - start_pcm) * FREQUENCY / NS_PER_SECOND)
    before = FREQUENCY * WINDOW_BEFORE_MS // 1000
    if since < before:
        return "sin_grabacion_previa"
    # Without a voice when the key comes, what sounds later is its answer and not a cut.
    if not any(left_channel(pcm, since - before, before)):
        return "sin_voz_previa"
    # The old voice goes silent before the new phrase starts: the first 10 ms silence after the key
    # is searched and the last sample with signal before that gap is taken.
    last_signal, silence = None, 0
    for item_position, sample in enumerate(left_channel(pcm, since, FREQUENCY // 2)):
        silence = 0 if sample else silence + 1
        if sample:
            last_signal = item_position
        elif silence == FREQUENCY // 100:
            break
    else:
        return "sin_silencio"
    if last_signal is None:
        return "sin_audio"
    return (start_pcm + (since + last_signal) * NS_PER_SECOND // FREQUENCY - key_button) / 1e6


def left_channel(pcm: str, since: int, pictures: int) -> list[Any]:
    """The left channel of those frames of the raw audio, which is interleaved f32 stereo."""
    with Path(pcm).open("rb") as raw_bytes:
        raw_bytes.seek(since * FRAME.size)
        data = raw_bytes.read(pictures * FRAME.size)
    usable = len(data) - len(data) % FRAME.size
    return [left_value for left_value, _ in FRAME.iter_unpack(data[:usable])]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("steps", metavar="steps")
    parser.add_argument("keycaps", metavar="keys")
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
            print("error: --modo donde-estoy needs --tramos", file=sys.stderr)
            return 2
        return where_i_am(steps, keycaps, read_segments(options.spans))
    if options.pcm is None:
        print("error: --modo corte needs --pcm", file=sys.stderr)
        return 2
    return cutoff(steps, keycaps, options.pcm)


if __name__ == "__main__":
    sys.exit(main())
