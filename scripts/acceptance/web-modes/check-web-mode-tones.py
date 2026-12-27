"""Comprueba las señales periódicas en el monitor estéreo de PipeWire."""

from array import array
import json
from pathlib import Path
import sys

SAMPLE_RATE = 48_000
WINDOW = 240
MINIMUM_WINDOWS = 8
FREQUENCIES = (500, 1_000)
MONITOR_TOLERANCE_NS = 100_000_000


# Recognizes a wave when it repeats the period and inverts the half-period.
def has_period(samples, start, period):
    end = start + WINDOW
    energy = sum(value * value for value in samples[start:end])
    if energy < 0.001:
        return False
    repeat_error = sum((samples[index] - samples[index - period]) ** 2
                       for index in range(start, end))
    if repeat_error > energy * 0.015:
        return False
    half = period // 2
    reverse_error = sum((samples[index] + samples[index - half]) ** 2
                        for index in range(start, end))
    return reverse_error < energy * 0.015


# Joins the consecutive windows of each tone and discards short stretches.
def find_tones(samples):
    tones = []
    current = None
    streak = 0
    for start in range(WINDOW, len(samples) - WINDOW, WINDOW):
        found = next((frequency for frequency in FREQUENCIES
                      if has_period(samples, start, SAMPLE_RATE // frequency)), None)
        if found == current:
            streak += 1
            continue
        if current is not None and streak >= MINIMUM_WINDOWS:
            tones.append((current, start - streak * WINDOW))
        current = found
        streak = 1
    if current is not None and streak >= MINIMUM_WINDOWS:
        tones.append((current, start + WINDOW - streak * WINDOW))
    return tones


# Checks the two automatic and the two manual transitions.
def main():
    source = sys.argv[1]
    samples = array("f", Path(f"{source}.pcm").read_bytes())[::2]
    if sys.byteorder != "little":
        samples.byteswap()
    zero = int(Path(f"{source}.pcm.inicio").read_text())
    tones = [(frequency, zero + frame * 1_000_000_000 // SAMPLE_RATE)
             for frequency, frame in find_tones(samples)]
    keys = dict((name, int(when)) for when, name in
                (line.split() for line in Path(f"{source}.pasos").read_text().splitlines()))
    expected = (("link", "browse-arrow", 1000), ("editor", "editor-arrow", 500),
                ("pin-browse", "pinned-browse-arrow", 1000),
                ("pin-focus", "pinned-focus-arrow", 500))
    for step, following, frequency in expected:
        assert any(hertz == frequency
                   and keys[step] - MONITOR_TOLERANCE_NS <= when < keys[following]
                   for hertz, when in tones), (step, tones)
    print(json.dumps({"señales": [{"paso": step, "frecuencia_hz": frequency}
                                  for step, _, frequency in expected]}, ensure_ascii=False))


if __name__ == "__main__":
    main()
