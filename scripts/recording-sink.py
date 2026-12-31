#!/usr/bin/python3
"""Graba el monitor del sumidero nulo con la hora monotónica de cada bloque y anota su señal.

uso: recording-sink.py ARCHIVO [--objetivo NODO] [--cuadros N] [--tramos ARCHIVO]

Lanza `pw-cat --record` sobre el monitor del sumidero (por omisión `blindtext.audio.nulo`), en
estéreo `f32` a 48 kHz, con un pedido de latencia de N cuadros (por omisión 1024, el mínimo de
PipeWire en esta VM, así que el grabador no cambia el ciclo del grafo). Lee la tubería y, por cada
lectura, toma `time.monotonic_ns()` (CLOCK_MONOTONIC, la misma hora que el observador de foco).

Por cada bloque con alguna muestra distinta de cero escribe en ARCHIVO:

    bloque ns=T cuadros=F primera=J ultima=L

`T` es la hora del primer cuadro del bloque, `F` los cuadros del bloque, `J` el lugar del primer
cuadro con señal dentro del bloque y `L` el del último. La hora de ese cuadro es `T + J/48000`. La
lectura llega cuando se escribió su último cuadro, y de ahí hacia atrás se cuenta la hora de los
demás. Hasta el 2026-12-26 `T` era la hora de la lectura, un ciclo más tarde que en los tramos. Si
una lectura trae varios ciclos juntos (el lector llegó tarde), se reparte en bloques de `--cuadros`.

Con --tramos también escribe, por cada tramo con señal separado del anterior por un silencio de al
menos `--silencio-ms` (5 ms por omisión), `tramo ns_inicio=T ns_fin=T`: la hora del primer y del
último cuadro con señal del tramo. A diferencia de los bloques (que son ciclos de 1024 cuadros), el
tramo no depende del ciclo: sirve para encontrar el arranque de una frase cuando la anterior se
cortó en el medio del ciclo y la nueva empieza enseguida.

Al terminar (SIGTERM o SIGINT) escribe `resumen lecturas=N cuadros=N tamanos={tamaño: veces}`:
el histograma de tamaños de lectura, para comprobar que cada ciclo llegó en su propia lectura.
Escribe `listo` en la salida estándar con el primer bloque recibido.

Solo para la sesión privada de pruebas. Necesita un administrador de sesión (wireplumber) que enlace
el monitor del sumidero con este flujo. Ver docs/mediciones/2026-11-16-orca-foco.md.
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
    """Lo que duran esos cuadros, en nanosegundos."""
    return frames * NS_PER_SECOND // FREQUENCY


def reading_origin(ns: int, pictures: int) -> int:
    """La hora del primer cuadro de una lectura que terminó a las `ns`."""
    return ns - frames_ns(max(0, pictures - 1))


def blocks_of_reading(data: bytes, ns: int, size: int) -> Iterator[Any]:
    """Los bloques con señal de una lectura: hora del primer cuadro, cuadros y lugares con señal."""
    pictures = len(data) // BYTES_PER_FRAME
    origin = reading_origin(ns, pictures)
    for first_frame in range(0, pictures, size):
        audio_chunk = data[first_frame * BYTES_PER_FRAME : (first_frame + size) * BYTES_PER_FRAME]
        places = first_and_last_with_signal(audio_chunk)
        if places is not None:
            yield origin + frames_ns(first_frame), len(audio_chunk) // BYTES_PER_FRAME, *places


def without_negative_zeros(data: bytes) -> bytes:
    """El cero negativo no suena, aunque tenga un bit. Lo que no es un número finito no es audio."""
    samples = array("f", data)
    if not math.isfinite(math.fsum(map(abs, samples))):
        raise ValueError("la captura tiene muestras que no son finitas")
    if NEGATIVE_ZERO not in data:
        return data
    return array("f", (sample or 0.0 for sample in samples)).tobytes()


def first_and_last_with_signal(block_segment: bytes) -> tuple[Any, Any] | None:
    """Lugares (en cuadros) del primer y del último cuadro con algún byte distinto de cero."""
    without_zeros_to_the_start = block_segment.lstrip(b"\0")
    if not without_zeros_to_the_start:
        return None
    first_element = (len(block_segment) - len(without_zeros_to_the_start)) // BYTES_PER_FRAME
    last_entry = (len(block_segment.rstrip(b"\0")) - 1) // BYTES_PER_FRAME
    return first_element, last_entry


class Segments:
    """los tramos con señal, a través de las lecturas. cada uno se escribe cuando lo cierra un
    silencio de al menos `silence_frames`."""

    def __init__(self, silence_frames: int, output_result: TextIO) -> None:
        self.silence_frames = silence_frames
        self.output_result = output_result
        self.start: int | None = None
        self.end = 0
        self.silence = 0
        self.last_hour = 0
        self.is_doubtful = False

    # la hora de un cuadro es la de la lectura menos lo que le falta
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
    """Un pw-cat que dice cómo terminó."""

    was_recording = False
    closed_in_time = True


# Lanza pw-cat y lo recoge con plazo por cualquier salida, también con una excepción.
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
    parser.add_argument("file_item", metavar="archivo")
    parser.add_argument("--objetivo", default="blindtext.audio.nulo", dest="goal")
    parser.add_argument("--cuadros", type=int, default=1024, dest="pictures")
    parser.add_argument("--tramos", dest="spans")
    parser.add_argument("--silencio-ms", type=float, default=5.0, dest="silence_ms")
    parser.add_argument("--crudo", dest="raw_bytes")
    parser.add_argument(
        "--cierre-estricto",
        action="store_true",
        help="falla si termina sin una señal de cierre, sin haber recibido audio o porque "
        "pw-cat se fue antes; los bytes de un cuadro a medias se descartan sin fallar",
        dest="shutdown_strict",
    )
    return parser.parse_args()


# la orden que graba el monitor de ese sumidero
def recording_order(goal: str, pictures: int) -> list[str]:
    return [
        *("pw-cat", "--record", "--raw", "--target", goal),
        *("-P", "stream.capture.sink=true", "-P", "node.name=grabador-sumidero"),
        *("--rate", str(FREQUENCY), "--channels", str(CHANNELS), "--format", "f32"),
        *("--latency", str(pictures), "-"),
    ]


class Recording:
    """lo que se lee del monitor y los archivos adonde va."""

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

    # lee hasta la señal de cierre, o hasta que el grabador se va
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

    # reparte una lectura entre los tramos, el crudo y los bloques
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
        print("Error: pw-cat no cerró en el plazo.", file=sys.stderr)
        return 1
    is_whole = recording.stopped and child.was_recording and recording.frames_totals > 0
    if not is_whole or child.returncode not in (0, -signal.SIGTERM):
        print("Error: el grabador terminó sin un cierre completo.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
