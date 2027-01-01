#!/usr/bin/python3
"""Records the monitor of the null sink with the monotonic time of each block and notes its signal.

usage: recording-sink.py FILE [--objetivo NODE] [--cuadros N] [--tramos FILE]

It runs `pw-cat --record` on the monitor of the sink (`blindtext.audio.nulo` by default), in `f32`
stereo at 48 kHz, and asks for a latency of N frames (1024 by default, the least of PipeWire in this
VM, so the recorder does not change the cycle of the graph). It reads the pipe and, at each reading,
takes `time.monotonic_ns()` (CLOCK_MONOTONIC, the same time as the observer of focus).

For each block with some sample that is not zero it writes in FILE:

    bloque ns=T cuadros=F primera=J ultima=L

`T` is the time of the first frame of the block, `F` the frames of the block, `J` the place of the
first frame with signal in the block and `L` that of the last. The time of that frame is `T +
J/48000`. The reading comes when its last frame was written, and the time of the others is counted
back from there. Until 2026-12-26 `T` was the time of the reading, a cycle later than in the spans.
A reading with several cycles together (the reader came late) is split into blocks of `--cuadros`.

With --tramos it also writes, for each span with signal apart from the previous one by a silence of
at least `--silencio-ms` (5 ms by default), `tramo ns_inicio=T ns_fin=T`: the time of the first and
the last frame with signal of the span. The blocks are cycles of 1024 frames, but the span does not
depend on the cycle: it finds the start of a phrase when the previous one was cut in the middle of
the cycle and the new one starts right away.

At the end (SIGTERM or SIGINT) it writes `resumen lecturas=N cuadros=N tamanos={size: times}`: the
histogram of the sizes of the readings, to check that each cycle came in its own reading. It writes
`listo` on the standard output with the first block.

Only for the private session of the tests. It needs a session manager (wireplumber) that links the
monitor of the sink with this stream. See docs/mediciones/2026-11-16-orca-foco.md.
"""

from __future__ import annotations

import argparse
import math
import os
import select
import signal
import subprocess
import sys
import time
from array import array
from collections import Counter
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any, TextIO

FREQUENCY = 48000
CHANNELS = 2
BYTES_PER_SAMPLE = 4  # f32
BYTES_PER_FRAME = CHANNELS * BYTES_PER_SAMPLE
NS_PER_SECOND = 1_000_000_000
# The bytes of a sample of -0.0.
NEGATIVE_ZERO = array("f", [-0.0]).tobytes()
# How much two readings may overlap by the noise of the clock.
MAXIMUM_OVERLAP_NS = 5_000_000
FRAME_IN_ZERO = b"\0" * BYTES_PER_FRAME


def frames_ns(frames: int) -> int:
    """How long those frames last, in nanoseconds."""
    return frames * NS_PER_SECOND // FREQUENCY


def reading_origin(ns: int, pictures: int) -> int:
    """The time of the first frame of a reading that ended at `ns`."""
    return ns - frames_ns(max(0, pictures - 1))


def blocks_of_reading(data: bytes, ns: int, size: int) -> Iterator[Any]:
    """The blocks with signal of a reading: time of the first frame, frames and places with
    signal."""
    pictures = len(data) // BYTES_PER_FRAME
    origin = reading_origin(ns, pictures)
    for first_frame in range(0, pictures, size):
        audio_chunk = data[first_frame * BYTES_PER_FRAME : (first_frame + size) * BYTES_PER_FRAME]
        places = first_and_last_with_signal(audio_chunk)
        if places is not None:
            yield origin + frames_ns(first_frame), len(audio_chunk) // BYTES_PER_FRAME, *places


def without_negative_zeros(data: bytes) -> bytes:
    """A negative zero does not sound, even with a bit set. What is not finite is not audio."""
    samples = array("f", data)
    if not math.isfinite(math.fsum(map(abs, samples))):
        raise ValueError("the capture has samples that are not finite")
    if NEGATIVE_ZERO not in data:
        return data
    return array("f", (sample or 0.0 for sample in samples)).tobytes()


def first_and_last_with_signal(block_segment: bytes) -> tuple[Any, Any] | None:
    """Places (in frames) of the first and the last frame with some byte that is not zero."""
    without_zeros_to_the_start = block_segment.lstrip(b"\0")
    if not without_zeros_to_the_start:
        return None
    first_element = (len(block_segment) - len(without_zeros_to_the_start)) // BYTES_PER_FRAME
    last_entry = (len(block_segment.rstrip(b"\0")) - 1) // BYTES_PER_FRAME
    return first_element, last_entry


class Segments:
    """The spans with signal, across the readings. Each one is written when a silence of at least
    `silence_frames` closes it."""

    def __init__(self, silence_frames: int, output_result: TextIO) -> None:
        self.silence_frames = silence_frames
        self.output_result = output_result
        self.start: int | None = None
        self.end = 0
        self.silence = 0
        self.last_hour = 0
        self.is_doubtful = False

    # the time of a frame is that of the reading minus what is left
    def traverse(self, data: bytes, ns: int, pictures: int) -> None:
        reading_start = reading_origin(ns, pictures)
        # A recorder that fell behind reads two pieces at once, and the second would go back.
        is_late = self.last_hour - reading_start > MAXIMUM_OVERLAP_NS
        self.is_doubtful |= is_late and self.start is not None
        for position in range(pictures):
            window_frame = data[position * BYTES_PER_FRAME : (position + 1) * BYTES_PER_FRAME]
            hour = max(self.last_hour, reading_start + frames_ns(position))
            self.last_hour = hour
            if window_frame != FRAME_IN_ZERO:
                if self.start is None:
                    self.start, self.is_doubtful = hour, is_late
                self.silence = 0
                self.end = hour + frames_ns(1)
            elif self.start is not None:
                self.silence += 1
                if self.silence >= self.silence_frames:
                    self.write()

    # the sound that was there when the recording ended has a beginning
    def close(self) -> None:
        if self.start is not None:
            self.write(" incompleto=1")
        self.output_result.close()

    def write(self, note: str = "") -> None:
        doubt = " dudoso=1" if self.is_doubtful else ""
        self.output_result.write(f"tramo ns_inicio={self.start} ns_fin={self.end}{note}{doubt}\n")
        self.start = None


class Recorder(subprocess.Popen):
    """A pw-cat that tells how it ended."""

    was_recording = False
    closed_in_time = True


# Runs pw-cat and collects it in time whatever happens, even after an exception.
@contextmanager
def running(order: list[str]) -> Iterator[Recorder]:
    child = Recorder(order, stdout=subprocess.PIPE, stderr=sys.stderr, bufsize=0)
    try:
        yield child
    finally:
        child.was_recording = child.poll() is None
        if child.was_recording:
            child.terminate()
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=1)
                child.closed_in_time = False
        child.stdout.close()


def parse_arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("file_item", metavar="file")
    parser.add_argument("--objetivo", default="blindtext.audio.nulo", dest="goal")
    parser.add_argument("--cuadros", type=int, default=1024, dest="pictures")
    parser.add_argument("--tramos", dest="spans")
    parser.add_argument("--silencio-ms", type=float, default=5.0, dest="silence_ms")
    parser.add_argument("--crudo", dest="raw_bytes")
    parser.add_argument(
        "--cierre-estricto",
        action="store_true",
        help="it fails if it ends without a signal to close, without audio, or because "
        "pw-cat went away first; the bytes of a partial frame are thrown away without failing",
        dest="shutdown_strict",
    )
    return parser.parse_args()


# the command that records the monitor of that sink
def recording_order(goal: str, pictures: int) -> list[str]:
    return [
        *("pw-cat", "--record", "--raw", "--target", goal),
        *("-P", "stream.capture.sink=true", "-P", "node.name=grabador-sumidero"),
        *("--rate", str(FREQUENCY), "--channels", str(CHANNELS), "--format", "f32"),
        *("--latency", str(pictures), "-"),
    ]


class Recording:
    """What is read from the monitor and the files where it goes."""

    # every destination is opened before the child, so that a failure to open leaves nothing behind
    def __init__(self, args: argparse.Namespace) -> None:
        self.pictures_per_block = args.pictures
        self.raw_path = args.raw_bytes
        self.stopped = False
        self.sizes: Counter = Counter()
        self.readings = 0
        self.frames_totals = 0
        # leftover bytes of a read that did not fall on a frame multiple.
        self.remainder = b""
        self.segments = None
        if args.spans:
            silence_frames = max(1, round(args.silence_ms * FREQUENCY / 1000))
            spans = Path(args.spans).open("w", buffering=1, encoding="utf-8")  # noqa: SIM115 # it stays open while it records
            self.segments = Segments(silence_frames, spans)
        self.raw_bytes = Path(args.raw_bytes).open("wb") if args.raw_bytes else None  # noqa: SIM115 # it stays open while it records

    def stop(self, *_: object) -> None:
        self.stopped = True

    # reads until the signal to close, or until the recorder goes away
    def follow(self, fd: int, output_result: TextIO) -> None:
        while not self.stopped:
            # The signal must also close if the monitor stopped sending data.
            readable, _, _ = select.select([fd], [], [], 0.1)
            if not readable:
                continue
            try:
                data = os.read(fd, 1 << 20)
            except InterruptedError:
                continue
            ns = time.monotonic_ns()
            if not data:
                return
            self.take(data, ns, output_result)

    # shares a reading between the spans, the raw audio and the blocks
    def take(self, data: bytes, ns: int, output_result: TextIO) -> None:
        data = self.remainder + data
        usable = len(data) - len(data) % BYTES_PER_FRAME
        data, self.remainder = without_negative_zeros(data[:usable]), data[usable:]
        pictures = len(data) // BYTES_PER_FRAME
        is_first = not self.frames_totals and pictures > 0
        self.readings += 1
        self.frames_totals += pictures
        self.sizes[pictures] += 1
        if self.segments is not None:
            self.segments.traverse(data, ns, pictures)
        if self.raw_bytes is not None:
            # the raw data goes as it arrives: interleaved f32 stereo at the graph's frequency.
            self.raw_bytes.write(data)
            if is_first:
                start = f"{reading_origin(ns, pictures)}\n"
                Path(self.raw_path + ".inicio").write_text(start, encoding="utf-8")
        if is_first:
            print("listo", flush=True)
        output_result.writelines(
            f"bloque ns={hour} cuadros={extent} primera={first} ultima={last}\n"
            for hour, extent, first, last in blocks_of_reading(data, ns, self.pictures_per_block)
        )

    def summary(self) -> str:
        return (
            f"resumen lecturas={self.readings} cuadros={self.frames_totals} "
            f"tamano_resto={len(self.remainder)} tamanos={dict(self.sizes)}\n"
        )

    def close(self) -> None:
        if self.segments is not None:
            self.segments.close()
        if self.raw_bytes is not None:
            self.raw_bytes.close()


def main() -> int:
    args = parse_arguments()
    recording = Recording(args)
    signal.signal(signal.SIGTERM, recording.stop)
    signal.signal(signal.SIGINT, recording.stop)
    with (
        Path(args.file_item).open("w", buffering=1, encoding="utf-8") as output_result,
        running(recording_order(args.goal, args.pictures)) as child,
    ):
        recording.follow(child.stdout.fileno(), output_result)
        output_result.write(recording.summary())
    recording.close()
    if not args.shutdown_strict:
        return 0
    # a remainder smaller than a frame is normal when cutting a live capture: it is discarded and
    # does not invalidate the close. What does invalidate it is not having received the signal, not
    # having warned, pw-cat not having closed on TERM, or it having exited on its own before.
    if not child.closed_in_time:
        print("Error: pw-cat did not close in time.", file=sys.stderr)
        return 1
    is_whole = recording.stopped and child.was_recording and recording.frames_totals > 0
    # a recording never plays to its end, so pw-cat gives 1 when it is asked to stop
    if not is_whole or child.returncode not in (0, 1, -signal.SIGTERM):
        print("Error: the recorder ended without a complete close.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
