#!/usr/bin/env python3
"""Comprueba Daniela en el monitor del sumidero nulo privado de PipeWire."""

from __future__ import annotations

import argparse
import json
import math
import os
import resource
import shutil
import stat
import struct
import subprocess
import sys
import time
from pathlib import Path
from typing import TextIO

SCRIPTS = Path(__file__).resolve().parent
ROOT = SCRIPTS.parent
SINK = "blindtext.audio.nulo"
# The name of the recorder in the graph, and its program.
RECORDER = "grabador-sumidero"
RECORDER_SCRIPT = SCRIPTS / "recording-sink.py"
CHANNELS = ("FL", "FR")
FREQUENCY = 48_000
FRAME = struct.Struct("=ff")  # f32 crudo en el orden de bytes de la máquina
MAXIMUM_FILE = 64 * 1024 * 1024
TIMEOUT_MONITOR = 15
TIMEOUT_PIPER = 90
REMOTE_VARIABLES = ("PIPEWIRE_RUNTIME_DIR", "PIPEWIRE_REMOTE", "PIPEWIRE_CORE", "PIPEWIRE_PROPS")


def require_session_private() -> None:
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    root = runtime.parent
    object_group = os.getpgrp()
    pid = int(os.environ["BLINDTEXT_PIPEWIRE_PID"])
    procedure = Path(f"/proc/{pid}")
    if (
        any(keycode in os.environ for keycode in REMOTE_VARIABLES)
        or not runtime.is_absolute()
        or not root.name.startswith("blindtext-sesion-audio.")
        or runtime.name != "runtime"
        or runtime.lstat().st_mode != (stat.S_IFDIR | 0o700)
        or runtime.stat().st_uid != os.getuid()
        or not stat.S_ISSOCK((runtime / "pipewire-0").lstat().st_mode)
        or object_group != os.getsid(0)
        or object_group != int((root / "grupo").read_text(encoding="ascii"))
        or pid <= 1
        or os.getpgid(pid) != object_group
        or (procedure / "exe").readlink().name != "pipewire"
        or b"XDG_RUNTIME_DIR=" + os.fsencode(runtime)
        not in (procedure / "environ").read_bytes().split(b"\0")
    ):
        raise RuntimeError("Se requiere el grupo privado de audio-null.sh.")


# El único nodo con ese nombre y esa clase, si hay uno solo.
def only_node(object_graph: list[dict], name: str, media_class: str) -> int | None:
    found = []
    for accessible_object in object_graph:
        properties = accessible_object.get("info", {}).get("props", {})
        described = (properties.get("node.name"), properties.get("media.class"))
        is_node = accessible_object.get("type") == "PipeWire:Interface:Node"
        if is_node and described == (name, media_class):
            found.append(accessible_object["id"])
    return found[0] if len(found) == 1 else None


# El canal de un enlace del monitor al grabador, o nada si une otra cosa.
def channel_of_link(hyperlink: dict, output_sink: int, ports: dict[int, dict]) -> str | None:
    output_result = ports.get(hyperlink.get("output-port-id"), {})
    input_entry = ports.get(hyperlink.get("input-port-id"), {})
    audio_channel = output_result.get("audio.channel")
    is_monitor = (
        hyperlink.get("output-node-id") == output_sink
        and output_result.get("port.monitor") in (True, "true")
        and audio_channel == input_entry.get("audio.channel")
    )
    return audio_channel if is_monitor else None


def links_monitor(object_graph: list[dict]) -> bool:
    output_sink = only_node(object_graph, SINK, "Audio/Sink")
    recorder = only_node(object_graph, RECORDER, "Stream/Input/Audio")
    if output_sink is None or recorder is None:
        return False
    ports = {
        item["id"]: item.get("info", {}).get("props", {})
        for item in object_graph
        if item.get("type") == "PipeWire:Interface:Port"
    }
    links = [
        item.get("info", {})
        for item in object_graph
        if item.get("type") == "PipeWire:Interface:Link"
    ]
    channels = [
        channel_of_link(hyperlink, output_sink, ports)
        for hyperlink in links
        if hyperlink.get("input-node-id") == recorder and hyperlink.get("state") == "active"
    ]
    return len(channels) == len(CHANNELS) and set(channels) == set(CHANNELS)


def verify_links(file_path: Path) -> bool:
    with file_path.open("wb") as file_item:
        subprocess.run(["pw-dump"], stdout=file_item, timeout=3, check=True)
    if file_path.stat().st_size > 4 * 1024 * 1024:
        raise RuntimeError("El volcado del grafo privado excedió 4 MiB.")
    return links_monitor(json.loads(file_path.read_bytes()))


def wait_recorder(
    destination: Path, recorder: subprocess.Popen[bytes], wireplumber: subprocess.Popen[bytes]
) -> None:
    upper_bound = time.monotonic() + TIMEOUT_MONITOR
    while time.monotonic() < upper_bound:
        if recorder.poll() is not None or wireplumber.poll() is not None:
            raise RuntimeError("El grabador o WirePlumber terminó durante la preparación.")
        if (destination / "monitor.pcm.inicio").is_file() and verify_links(
            destination / "grafo-antes.json"
        ):
            return
        time.sleep(0.1)
    raise RuntimeError(f"El monitor estéreo no quedó listo en {TIMEOUT_MONITOR} segundos.")


def measure_monitor(file_path: Path) -> dict:
    extent = file_path.stat().st_size
    if not extent or extent > MAXIMUM_FILE or extent % FRAME.size:
        raise RuntimeError("El PCM está vacío, excede el límite o contiene un cuadro incompleto.")
    no_null = dict.fromkeys(CHANNELS, 0)
    peaks = dict.fromkeys(CHANNELS, 0.0)
    with file_path.open("rb") as source_object:
        for block_segment in iter(lambda: source_object.read(8192 * FRAME.size), b""):
            for frame_state in FRAME.iter_unpack(block_segment):
                for audio_channel, demonstration in zip(CHANNELS, frame_state):
                    if not math.isfinite(demonstration):
                        raise RuntimeError(f"PCM no finito en el canal {audio_channel}.")
                    if demonstration != 0:
                        no_null[audio_channel] += 1
                        peaks[audio_channel] = max(peaks[audio_channel], abs(demonstration))
    if not all(no_null.values()):
        raise RuntimeError("La captura requiere señal distinta de cero en los dos canales.")
    return {
        "sumidero": SINK,
        "frecuencia_hz": FREQUENCY,
        "formato": "f32",
        "muestras_finitas": True,
        "orden_bytes": sys.byteorder,
        "cuadros": extent // FRAME.size,
        "muestras_no_nulas": no_null,
        "pico_absoluto": peaks,
    }


def halt(procedure: subprocess.Popen[bytes]) -> int:
    procedure.terminate()
    try:
        return procedure.wait(timeout=4)
    except subprocess.TimeoutExpired:
        procedure.kill()
        procedure.wait(timeout=1)
        raise


def capture_record(destination: Path, order: list[str], current_status: TextIO) -> dict:
    raw_bytes = destination / "monitor.pcm"
    with (destination / "reloj.log").open("xb") as clock:
        subprocess.run(
            ["pw-metadata", "-n", "settings", "0", "clock.force-rate", str(FREQUENCY)],
            stdout=clock,
            stderr=subprocess.STDOUT,
            timeout=3,
            check=True,
        )
    with (destination / "wireplumber.log").open("xb") as registration:
        wireplumber = subprocess.Popen(
            ["wireplumber", "--profile=policy"],
            stdout=registration,
            stderr=subprocess.STDOUT,
        )
    try:
        with (destination / "grabador.log").open("xb") as registration:
            recorder = subprocess.Popen(
                [
                    sys.executable,
                    "-B",
                    str(RECORDER_SCRIPT),
                    str(destination / "monitor.bloques"),
                    "--crudo",
                    str(raw_bytes),
                    "--cierre-estricto",
                ],
                stdout=registration,
                stderr=subprocess.STDOUT,
            )
        try:
            current_status.write("esperando_monitor\n")
            wait_recorder(destination, recorder, wireplumber)
            current_status.write("monitor_listo\n")
            with (destination / "piper.log").open("xb") as registration:
                piper = subprocess.run(
                    order,
                    stdout=registration,
                    stderr=subprocess.STDOUT,
                    timeout=TIMEOUT_PIPER,
                    check=False,
                    # The producer keeps the manual link of its two channels.
                    env=dict(os.environ, PIPEWIRE_AUTOCONNECT="0"),
                )
            current_status.write(f"piper_estado={piper.returncode}\n")
            piper.check_returncode()
            if not verify_links(destination / "grafo-despues.json"):
                raise RuntimeError("No quedaron activos los dos enlaces del monitor.")
            if recorder.poll() is not None or wireplumber.poll() is not None:
                raise RuntimeError("El grabador o WirePlumber terminó antes del cierre.")
        finally:
            current_status.write(f"grabador_estado={halt(recorder)}\n")
    finally:
        current_status.write(f"wireplumber_estado={halt(wireplumber)}\n")
    if recorder.returncode != 0:
        raise RuntimeError("El grabador terminó sin confirmar un cierre completo.")
    return measure_monitor(raw_bytes)


def prepare(args: argparse.Namespace) -> None:
    tools = ("timeout", "wireplumber", "pw-cat", "pw-cli", "pw-dump", "pw-link", "pw-metadata")
    for tool in tools:
        if shutil.which(tool) is None:
            raise RuntimeError(f"Falta la herramienta {tool}.")
    destination = args.evidence.resolve()
    binary = args.binary.resolve(strict=True)
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise RuntimeError(f"Compilá la sonda ejecutable: {binary}")
    models = [file_path.resolve(strict=True) for file_path in args.models]
    for file_path in models:
        if not file_path.is_file() or not os.access(file_path, os.R_OK):
            raise RuntimeError(f"No se puede leer {file_path}.")
    destination.mkdir(mode=0o700)
    os.chdir(ROOT)
    soft, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    upper_bound = MAXIMUM_FILE if soft == resource.RLIM_INFINITY else min(soft, MAXIMUM_FILE)
    resource.setrlimit(resource.RLIMIT_FSIZE, (upper_bound, hard))
    environment = dict(os.environ, ORT_DISABLE_TELEMETRY="1")
    for keycode in (
        *REMOTE_VARIABLES,
        "PIPEWIRE_CONFIG_DIR",
        "PIPEWIRE_CONFIG_NAME",
        "PIPEWIRE_CONFIG_PREFIX",
        "PIPEWIRE_DEBUG",
        "PIPEWIRE_NODE",
        "PIPEWIRE_AUTOCONNECT",
        "PIPEWIRE_QUANTUM",
        "PIPEWIRE_RATE",
        "PIPEWIRE_LATENCY",
        "WIREPLUMBER_CONFIG_DIR",
        "WIREPLUMBER_DEBUG",
        "XDG_CONFIG_DIRS",
        "LISTEN_PID",
        "LISTEN_FDS",
        "LISTEN_FDNAMES",
    ):
        environment.pop(keycode, None)
    order = [
        "timeout",
        "--foreground",
        "-k",
        "10s",
        "135s",
        str(SCRIPTS / "audio-null.sh"),
        "--",
        sys.executable,
        "-B",
        str(Path(__file__).resolve()),
        "--interno",
        "--binario",
        str(binary),
        "--",
        str(destination),
        *(str(file_path) for file_path in models),
    ]
    if args.spoken_text is not None:
        order.append(args.spoken_text)
    os.execvpe(order[0], order, environment)  # noqa: S606 # this program becomes the other one


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", metavar="DIRECTORIO_NUEVO", type=Path)
    parser.add_argument("library", type=Path, help="biblioteca ONNX Runtime", metavar="biblioteca")
    parser.add_argument("json", type=Path, help="configuración de Daniela High")
    parser.add_argument("serializer", type=Path, help="codificador ONNX", metavar="codificador")
    parser.add_argument(
        "message_decoder", type=Path, help="decodificador ONNX", metavar="decodificador"
    )
    parser.add_argument("spoken_text", nargs="?", metavar="texto")
    parser.add_argument(
        "--binario",
        type=Path,
        default=ROOT / "target/release/examples/piper_output_null",
        help="ejecutable de la sonda piper_output_null",
        dest="binary",
    )
    parser.add_argument("--interno", action="store_true", help=argparse.SUPPRESS, dest="internal")
    args = parser.parse_args()
    args.models = (args.library, args.json, args.serializer, args.message_decoder)
    if sys.platform != "linux":
        parser.error("La sonda requiere Linux.")
    try:
        if not args.internal:
            prepare(args)
        require_session_private()
        order = [str(args.binary), *(str(file_path) for file_path in args.models)]
        if args.spoken_text is not None:
            order.append(args.spoken_text)
        with (args.evidence / "estados.log").open(
            "x", buffering=1, encoding="utf-8"
        ) as current_status:
            try:
                summary = capture_record(args.evidence, order, current_status)
                spoken_text = json.dumps(summary, ensure_ascii=False, allow_nan=False)
                with (args.evidence / "resumen.json").open("x", encoding="utf-8") as file_item:
                    file_item.write(spoken_text + "\n")
                current_status.write("captura_aprobada\n")
            except (RuntimeError, OSError, subprocess.SubprocessError, ValueError) as error:
                current_status.write(f"error: {error}\n")
                raise
    except (RuntimeError, OSError, subprocess.SubprocessError, ValueError, KeyError) as error:
        print(f"Error en la sonda de audio: {error}", file=sys.stderr)
        return 1
    print(spoken_text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
