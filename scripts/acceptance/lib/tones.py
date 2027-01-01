"""Find the tones of the reader in the sound that a check recorded."""

from __future__ import annotations

import math
import sys
from array import array
from pathlib import Path

SAMPLE_RATE = 48_000
WINDOW = 240
MINIMUM_WINDOWS = 8


# Tell whether almost all the energy of a window is in one frequency. The third harmonic also
# repeats the period and inverts the half-period.
def is_at(samples: array[float], start: int, period: int, energy: float) -> bool:
    turn = 2 * math.pi / period
    window = list(enumerate(samples[start : start + WINDOW]))
    sine = sum(value * math.sin(turn * index) for index, value in window)
    cosine = sum(value * math.cos(turn * index) for index, value in window)
    return 2 * (sine**2 + cosine**2) / WINDOW > energy * 0.9


# Recognize a wave when it repeats the period and inverts the half-period.
def has_period(samples: array[float], start: int, period: int) -> bool:
    end = start + WINDOW
    energy = sum(value * value for value in samples[start:end])
    if energy < 0.001:
        return False
    span = range(start, end)
    repeat_error = sum((samples[index] - samples[index - period]) ** 2 for index in span)
    if repeat_error > energy * 0.015:
        return False
    half = period // 2
    reverse_error = sum((samples[index] + samples[index - half]) ** 2 for index in span)
    return reverse_error < energy * 0.015 and is_at(samples, start, period, energy)


# Join the consecutive windows of each tone and leave the short stretches.
def find_tones(samples: array[float], frequencies: tuple[int, ...]) -> list[tuple[int, int]]:
    tones: list[tuple[int, int]] = []
    current, streak = None, 0
    starts = range(WINDOW, len(samples) - WINDOW, WINDOW)
    for start in [*starts, starts.stop]:
        found = None
        if start in starts:
            periods = ((name, SAMPLE_RATE // name) for name in frequencies)
            found = next((name for name, long in periods if has_period(samples, start, long)), None)
        if found == current and start in starts:
            streak += 1
            continue
        if current is not None and streak >= MINIMUM_WINDOWS:
            tones.append((current, start - streak * WINDOW))
        current, streak = found, 1
    return tones


# Read the left channel of a recording and give each tone with its time in nanoseconds.
def recorded_tones(base: Path, frequencies: tuple[int, ...]) -> list[tuple[int, int]]:
    samples = array("f", Path(f"{base}.pcm").read_bytes())[::2]
    if sys.byteorder != "little":
        samples.byteswap()
    zero = int(Path(f"{base}.pcm.inicio").read_text(encoding="utf-8"))
    return [
        (frequency, zero + frame * 1_000_000_000 // SAMPLE_RATE)
        for frequency, frame in find_tones(samples, frequencies)
    ]
