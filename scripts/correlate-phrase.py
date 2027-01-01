#!/usr/bin/env python3
"""Finds a synthesized phrase in the raw audio of the sink, by normalized cross-correlation.

usage: correlate-phrase.py PCM PHRASE --desde-ns N --hasta-ns N [--umbral 0.5] [--voz TEXT]
        [--frecuencia HZ] [--espeak PATH] [--crudo-inicio-ns N] [--plantilla-ms MS]

PCM is the file that `recording-sink.py --crudo` leaves: interleaved f32 stereo at the rate of the
graph (48 kHz), as it comes. The monotonic time of the first frame is read from `PCM.inicio` (which
the same recorder writes) or given with `--crudo-inicio-ns`.

PHRASE is the text that should be heard. `espeak-ng` synthesizes it with the default voice and
speed, which are those of the engine of the reader. It becomes mono at the rate of the graph, and
the silence at its start is cut as blindtext does. That template is correlated with the left channel
in the given window, and the time of the maximum is told if it goes over the threshold.

output: `inicio_ns=N correlacion=X` with a correlation, or `sin_correlacion correlacion=X`.

It needs numpy and espeak-ng. Only for the measurements: the reader does not use it.
"""

from __future__ import annotations

import argparse
import sys

import numpy as np
from correlation import FREQUENCY_GRAPH, correlation, read_raw, synthesize, time_start


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("pcm")
    parser.add_argument("phrase", metavar="phrase")
    parser.add_argument("--desde-ns", type=int, required=True)
    parser.add_argument("--hasta-ns", type=int, required=True)
    parser.add_argument("--umbral", type=float, default=0.5, dest="threshold")
    parser.add_argument(
        "--voz", default=None, help="other text to synthesize (the template)", dest="voice"
    )
    parser.add_argument("--frecuencia", type=int, default=FREQUENCY_GRAPH, dest="frequency")
    parser.add_argument("--espeak", default="espeak-ng")
    parser.add_argument("--crudo-inicio-ns", type=int, default=None, dest="raw_start_ns")
    parser.add_argument("--plantilla-ms", type=float, default=1000, dest="template_ms")
    parser.add_argument(
        "--voz-espeak",
        default="es-419",
        help="voice of espeak-ng that synthesizes",
        dest="speech_espeak",
    )
    parser.add_argument(
        "--completa",
        action="store_true",
        help="the recording has to reach the end of the window",
        dest="whole",
    )
    args = parser.parse_args()
    startup_state = time_start(args.pcm, args.raw_start_ns)
    event_signal = read_raw(args.pcm, args.frequency)
    first = round((args.desde_ns - startup_state) * args.frequency / 1_000_000_000)
    last = round((args.hasta_ns - startup_state) * args.frequency / 1_000_000_000)
    # Without the sound of that time nobody knows if the phrase was there.
    if first < 0 or (args.whole and last > len(event_signal)):
        print("sin_datos (the recording does not cover the window)")
        return 2
    last = min(len(event_signal), last)
    if last <= first:
        print("sin_datos (window outside the audio)")
        return 2
    template = synthesize(
        args.voice or args.phrase, args.espeak, args.frequency, args.template_ms, args.speech_espeak
    )
    if template.size == 0 or template.size > last - first:
        print("sin_datos (template empty or longer than the window)")
        return 2
    input_values = correlation(template, event_signal[first:last])
    if input_values.size == 0:
        print("sin_correlacion correlacion=0.000")
        return 1
    item_position = int(np.argmax(input_values))
    greatest = float(input_values[item_position])
    when = startup_state + round((first + item_position) * 1_000_000_000 / args.frequency)
    if greatest < args.threshold:
        print(f"sin_correlacion correlacion={greatest:.3f}")
        return 1
    print(f"inicio_ns={when} correlacion={greatest:.3f}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
