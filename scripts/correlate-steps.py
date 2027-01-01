#!/usr/bin/env python3
"""Finds by correlation the expected phrase of each step of the script of the test application.

usage: correlate-steps.py PCM STEPS --esperado STEP=PHRASE [--esperado STEP=PHRASE ...]
        [--umbral 0.4] [--voz-espeak es-419] [--margen-ms 50]

PCM is the raw f32 stereo that `recording-sink.py --crudo` leaves, and STEPS the file that the
script of the application writes (`PASO_ARCHIVO`): a line for each step, with the monotonic time and
the name. The window of each step goes from a second before its time to a second after the time of
the next step: the phrase may start a little before or after the step, and the window shows both.
espeak-ng synthesizes the phrase as in the other measurements, with the given template (900 ms by
default, the start of the phrase), and it is correlated with the left channel. The start time
relative to the step and the highest correlation are told. A name that is repeated in --esperado is
the next step with that name, and each sound counts for only one step.

output: `paso=N frase=TEXT inicio_ms=X ncc=Y` over the threshold, or `paso=N frase=TEXT
sin_correlacion ncc=Y`.

It needs numpy and espeak-ng. Only for the measurements.
"""

from __future__ import annotations

import argparse
import dataclasses
import sys
from collections.abc import Iterator
from pathlib import Path

import numpy as np
from correlation import FREQUENCY_GRAPH, correlation, read_raw, synthesize, time_start


def read_steps(file_path: str) -> list[tuple[int, str]]:
    """The times and the names of the steps, in order."""
    steps: list[tuple[int, str]] = []
    for text_line in Path(file_path).read_text(encoding="utf-8").splitlines():
        parts = text_line.split(maxsplit=1)
        if len(parts) == 2 and parts[0].isdigit():
            steps.append((int(parts[0]), parts[1].strip()))
    return steps


def read_expected(text: str) -> tuple[str, str]:
    """The step and the phrase of `STEP=PHRASE`, and neither of them empty."""
    step, _, phrase = text.partition("=")
    if not step.strip() or not phrase.strip():
        raise argparse.ArgumentTypeError(f"needs STEP=PHRASE, got {text!r}")
    return step, phrase


@dataclasses.dataclass(frozen=True)
class Wanted:
    """A phrase and the step that it belongs to, or none if the script never took it."""

    step: str
    phrase: str
    place: int | None


def place_expected(steps: list[tuple[int, str]], expected: list[tuple[str, str]]) -> list[Wanted]:
    """Each phrase with its step, in order. A name that comes again is the next step with it."""
    places: dict[str, Iterator[int]] = {}
    for name, _ in expected:
        places.setdefault(name, iter([i for i, (_, step) in enumerate(steps) if step == name]))
    wanted = [Wanted(name, phrase, next(places[name], None)) for name, phrase in expected]
    return sorted(wanted, key=lambda one: len(steps) if one.place is None else one.place)


class Recording:
    """The sound, and the stretches that already answered to a step."""

    def __init__(self, signal: np.ndarray, start: int) -> None:
        self.signal, self.start = signal, start
        self.taken: list[tuple[int, int]] = []

    def sample(self, at: int) -> int:
        """The sample of a monotonic time."""
        return round((at - self.start) * FREQUENCY_GRAPH / 1_000_000_000)

    def find(
        self, template: np.ndarray, span: tuple[int, int], threshold: float
    ) -> tuple[float, int]:
        """The best correlation in a span and its time. What is found answers to no other step."""
        first = max(0, self.sample(span[0]))
        last = min(len(self.signal), self.sample(span[1]))
        if template.size == 0 or template.size > last - first:
            return 0.0, 0
        values = correlation(template, self.signal[first:last])
        if values.size == 0:
            return 0.0, 0
        for begin, end in self.taken:
            values[max(0, begin - first - template.size + 1) : max(0, end - first)] = 0.0
        place = int(np.argmax(values))
        greatest = float(values[place])
        if greatest >= threshold:
            self.taken.append((first + place, first + place + template.size))
        at = self.start + round((first + place) * 1_000_000_000 / FREQUENCY_GRAPH)
        return greatest, at


def read_options() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("pcm")
    parser.add_argument("steps", metavar="steps")
    parser.add_argument(
        "--esperado", action="append", required=True, type=read_expected, dest="anticipated"
    )
    parser.add_argument("--umbral", type=float, default=0.4, dest="threshold")
    parser.add_argument("--voz-espeak", default="es-419", dest="speech_espeak")
    parser.add_argument("--margen-ms", type=float, default=1000.0, dest="margin_ms")
    parser.add_argument("--plantilla-ms", type=float, default=900.0, dest="template_ms")
    return parser.parse_args()


def main() -> int:
    options = read_options()
    steps = read_steps(options.steps)
    if not steps:
        print("error: the file of steps is empty", file=sys.stderr)
        return 2
    recording = Recording(read_raw(options.pcm, FREQUENCY_GRAPH), time_start(options.pcm, None))
    margin = round(options.margin_ms * 1_000_000)
    ends = [at + margin for at, _ in steps[1:]] + [steps[-1][0] + 5_000_000_000]
    failures = 0
    for wanted in place_expected(steps, options.anticipated):
        if wanted.place is None:
            print(f"paso={wanted.step} sin_paso")
            failures += 1
            continue
        at = steps[wanted.place][0]
        template = synthesize(
            wanted.phrase, "espeak-ng", FREQUENCY_GRAPH, options.template_ms, options.speech_espeak
        )
        span = (at - margin, ends[wanted.place])
        greatest, when = recording.find(template, span, options.threshold)
        found = f"paso={wanted.step} frase={wanted.phrase!r}"
        if greatest < options.threshold:
            print(f"{found} sin_correlacion ncc={greatest:.3f}")
            failures += 1
        else:
            print(f"{found} inicio_ms={(when - at) / 1e6:.1f} ncc={greatest:.3f}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
