#!/usr/bin/python3
"""Graba el monitor del sumidero nulo con la hora monotónica de cada bloque y anota los que tienen señal.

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

FREQUENCY = 48000
CHANNELS = 2
BYTES_PER_SAMPLE = 4  # f32
BYTES_PER_FRAME = CHANNELS * BYTES_PER_SAMPLE
NS_PER_SECOND = 1_000_000_000
# The bytes of a sample of -0.0.
NEGATIVE_ZERO = array("f", [-0.0]).tobytes()
FRAME_IN_ZERO = b"\0" * BYTES_PER_FRAME


def frames_ns(frames: int) -> int:
    """Lo que duran esos cuadros, en nanosegundos."""
    return frames * NS_PER_SECOND // FREQUENCY


def reading_origin(ns: int, pictures: int) -> int:
    """La hora del primer cuadro de una lectura que terminó a las `ns`."""
    return ns - frames_ns(max(0, pictures - 1))


def blocks_of_reading(data: bytes, ns: int, size: int):
    """Los bloques con señal de una lectura: hora del primer cuadro, cuadros y lugares con señal."""
    pictures = len(data) // BYTES_PER_FRAME
    origin = reading_origin(ns, pictures)
    for first_frame in range(0, pictures, size):
        audio_chunk = data[first_frame * BYTES_PER_FRAME:(first_frame + size) * BYTES_PER_FRAME]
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


def first_and_last_with_signal(block_segment: bytes):
    """Lugares (en cuadros) del primer y del último cuadro con algún byte distinto de cero."""
    without_zeros_to_the_start = block_segment.lstrip(b"\0")
    if not without_zeros_to_the_start:
        return None
    first_element = (len(block_segment) - len(without_zeros_to_the_start)) // BYTES_PER_FRAME
    last_entry = (len(block_segment.rstrip(b"\0")) - 1) // BYTES_PER_FRAME
    return first_element, last_entry


def traverse_segments(data: bytes, ns: int, pictures: int, current_status: dict, silence_frames: int, output_result) -> None:
    """sigue los tramos con señal a través de las lecturas y escribe el que cierra cada silencio
    de al menos `silencio_cuadros`. la hora de un cuadro es la de la lectura menos lo que le falta."""
    reading_start = reading_origin(ns, pictures)
    for item_position in range(pictures):
        window_frame = data[item_position * BYTES_PER_FRAME:(item_position + 1) * BYTES_PER_FRAME]
        hour = reading_start + frames_ns(item_position)
        if window_frame != FRAME_IN_ZERO:
            if current_status["inicio"] is None:
                current_status["inicio"] = hour
            current_status["silencio"] = 0
            current_status["fin"] = hour + frames_ns(1)
        elif current_status["inicio"] is not None:
            current_status["silencio"] += 1
            if current_status["silencio"] >= silence_frames:
                output_result.write(f"tramo ns_inicio={current_status['inicio']} ns_fin={current_status['fin']}\n")
                current_status["inicio"] = None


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


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("file_item", metavar='archivo')
    parser.add_argument("--objetivo", default="blindtext.audio.nulo", dest='goal')
    parser.add_argument("--cuadros", type=int, default=1024, dest='pictures')
    parser.add_argument("--tramos", dest='spans')
    parser.add_argument("--silencio-ms", type=float, default=5.0, dest='silence_ms')
    parser.add_argument("--crudo", dest='raw_bytes')
    parser.add_argument(
        "--cierre-estricto", action="store_true",
        help="falla si termina sin una señal de cierre, sin haber recibido audio o porque pw-cat se fue "
             "antes; los bytes de un cuadro a medias se descartan sin fallar",
     dest='shutdown_strict')
    args = parser.parse_args()
    silence_frames = max(1, round(args.silence_ms * FREQUENCY / 1000))
    order = [
        "pw-cat", "--record", "--raw", "--target", args.goal,
        "-P", "stream.capture.sink=true", "-P", "node.name=grabador-sumidero",
        "--rate", str(FREQUENCY), "--channels", str(CHANNELS), "--format", "f32",
        "--latency", str(args.pictures), "-",
    ]
    stop_operation = {"si": False}

    def complete(*_):
        stop_operation["si"] = True

    signal.signal(signal.SIGTERM, complete)
    signal.signal(signal.SIGINT, complete)
    sizes: Counter = Counter()
    readings = 0
    frames_totals = 0
    notified = False
    # leftover bytes of a read that did not fall on a frame multiple.
    remainder = b""
    # every destination is opened before the child, so that a failure to open leaves nothing behind
    spans = open(args.spans, "w", buffering=1, encoding="utf-8") if args.spans else None
    state_segments = {"inicio": None, "fin": 0, "silencio": 0}
    raw_bytes = open(args.raw_bytes, "wb") if args.raw_bytes else None
    start_raw = False
    with (
        open(args.file_item, "w", buffering=1, encoding="utf-8") as output_result,
        running(order) as child,
    ):
        fd = child.stdout.fileno()
        while not stop_operation["si"]:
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
                break
            data = remainder + data
            usable = len(data) - len(data) % BYTES_PER_FRAME
            data, remainder = without_negative_zeros(data[:usable]), data[usable:]
            pictures = len(data) // BYTES_PER_FRAME
            readings += 1
            frames_totals += pictures
            sizes[pictures] += 1
            if spans is not None:
                traverse_segments(data, ns, pictures, state_segments, silence_frames, spans)
            if raw_bytes is not None:
                # the raw data goes as it arrives: interleaved f32 stereo at the graph's frequency.
                raw_bytes.write(data)
                if not start_raw and pictures:
                    start_raw = True
                    with open(args.raw_bytes + ".inicio", "w", encoding="utf-8") as hour:
                        hour.write(f"{reading_origin(ns, pictures)}\n")
            if not notified and pictures:
                print("listo", flush=True)
                notified = True
            for hour, extent, first_place, last_place in blocks_of_reading(data, ns, args.pictures):
                output_result.write(
                    f"bloque ns={hour} cuadros={extent} primera={first_place} ultima={last_place}\n")
        output_result.write(
            f"resumen lecturas={readings} cuadros={frames_totals} tamano_resto={len(remainder)} "
            f"tamanos={dict(sizes)}\n"
        )
    if spans is not None:
        # the sound that was there when the recording ended has a beginning
        if state_segments["inicio"] is not None:
            first, last = state_segments["inicio"], state_segments["fin"]
            spans.write(f"tramo ns_inicio={first} ns_fin={last} incompleto=1\n")
        spans.close()
    if raw_bytes is not None:
        raw_bytes.close()
    # a remainder smaller than a frame is normal when cutting a live capture: it is discarded and
    # does not invalidate the close. What does invalidate it is not having received the signal, not
    # having warned, pw-cat not having closed on TERM, or it having exited on its own before.
    if not child.closed_in_time and args.shutdown_strict:
        print("Error: pw-cat no cerró en el plazo.", file=sys.stderr)
        return 1
    if args.shutdown_strict and (
        not stop_operation["si"] or not child.was_recording or not notified
        or child.returncode not in (0, -signal.SIGTERM)
    ):
        print("Error: el grabador terminó sin un cierre completo.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
