"""Identify the production CPU configuration without recording private machine data."""

import argparse
import contextlib
import fcntl
import hashlib
import json
import os
import platform
import stat
import tempfile
from collections.abc import Iterator, Mapping
from pathlib import Path
from typing import Any, BinaryIO

from openvino_devices import openvino_devices

VOICE_NAME = "es_AR-daniela-high"
CPU_THREADS = 2
# Longest segment and margin in frames, and the usual duration of the audio.
DECODER_PROFILE = "128,13,100"


# Use the voice package's existing layout for both metadata and inference.
def voice_model_files(voice: Path) -> tuple[Path, Path, Path]:
    return (
        voice / f"{VOICE_NAME}.onnx.json",
        voice / "transmision" / f"{VOICE_NAME}.encoder.onnx",
        voice / "transmision" / f"{VOICE_NAME}.decoder.onnx",
    )


# Open a file without waiting. A pipe without a writer would hold the check of the voice for ever.
def open_regular(path: Path) -> BinaryIO:
    stream = os.fdopen(os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC), "rb")
    if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
        stream.close()
        raise ValueError(f"{path.name} is not a regular file")
    return stream


# Identify model and runtime revisions by content, independently of path names.
def file_identity(paths: tuple[Any, ...]) -> str:
    return hashlib.sha256("\n".join(map(file_digest, paths)).encode()).hexdigest()


def file_digest(path: Path) -> str:
    with open_regular(path) as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


# Read the lines of a record, which may not be there. Nothing else than a file is read.
def read_record(record: Path) -> list[str]:
    try:
        with open_regular(record) as stream:
            return stream.read().decode("utf-8").splitlines()
    except FileNotFoundError:
        return []
    except ValueError as error:
        message = f"No pude leer el registro {record}: no es un archivo de texto."
        raise ValueError(message) from error


# Note the sum of each file for the uninstaller, with the path where it is going to be. What was
# noted before stays, because a file that this version no longer has may still be there.
def record_files(record: Path, contents: Mapping[Path, Path]) -> None:
    record.parent.mkdir(parents=True, exist_ok=True)
    with record_turn(record):
        replace_record(record, contents)


# Two writers of a record go one after the other, or the last one would forget what the first noted.
@contextlib.contextmanager
def record_turn(record: Path) -> Iterator[None]:
    folder = os.open(record.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        fcntl.flock(folder, fcntl.LOCK_EX)
        yield
    finally:
        os.close(folder)


# Add these files to a record, in one step.
def replace_record(record: Path, contents: Mapping[Path, Path]) -> None:
    lines = read_record(record)
    lines += [f"{file_digest(source)}  {path}" for path, source in contents.items()]
    descriptor, name = tempfile.mkstemp(prefix=f"{record.name}.", dir=record.parent)
    copy = Path(name)
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
            stream.write("".join(f"{line}\n" for line in dict.fromkeys(lines)))
        copy.replace(record)
    finally:
        copy.unlink(missing_ok=True)


# Record processor capabilities while ignoring serial, hostname and user data.
def machine_identity() -> str:
    attributes = [platform.system(), platform.machine(), platform.release(), platform.processor()]
    attributes.append(str(os.cpu_count()))
    if hasattr(os, "sched_getaffinity"):
        attributes.append(str(sorted(os.sched_getaffinity(0))))
    if platform.system() == "Linux":
        fields = {"vendor_id", "cpu family", "model", "model name", "stepping", "flags", "Features"}
        cpu_info = Path("/proc/cpuinfo").read_text(encoding="utf-8")
        attributes.extend(
            sorted(
                {
                    line.strip()
                    for line in cpu_info.splitlines()
                    if line.partition(":")[0].strip() in fields
                }
            )
        )
    return hashlib.sha256("\n".join(attributes).encode()).hexdigest()


# Only one process at a time checks, measures and publishes: the installer and the start of a
# session may come together, and each one would leave its mark beside the profile of the other.
@contextlib.contextmanager
def measurement_turn(state: Path) -> Iterator[None]:
    state.mkdir(parents=True, exist_ok=True)
    flags = os.O_RDWR | os.O_CREAT | os.O_CLOEXEC | os.O_NOFOLLOW
    with os.fdopen(os.open(state / "measurement.lock", flags, 0o600), "wb") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("Hay otra medición de Daniela en marcha. Espero a que termine.", flush=True)
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


# List the processor and, with the plugin, each OpenVINO device of this machine.
def candidate_rows(args: argparse.Namespace) -> list[dict[str, Any]]:
    rows = [("cpu", "cpu", "native", file_identity((args.runtime,)))]
    if args.openvino is not None:
        runtime = file_identity((args.runtime, args.openvino))
        rows.extend((name, device, driver, runtime) for name, device, driver in openvino_devices())
    return [
        dict(zip(("id", "device", "driver", "runtime"), row), threads=CPU_THREADS) for row in rows
    ]


# Write the identifiers and one table for each candidate.
def format_metadata(fields: dict[str, str], rows: list[dict[str, str | int]]) -> str:
    lines = [f"{key} = {json.dumps(value)}" for key, value in fields.items()]
    for row in rows:
        lines.extend(
            ["", "[[candidates]]", *(f"{key} = {json.dumps(value)}" for key, value in row.items())]
        )
    return "\n".join(lines) + "\n"


# Describe the settings that the reader uses for Daniela on each device.
def production_metadata(args: argparse.Namespace) -> str:
    program = file_identity((args.benchmark_executable,))
    protocol = f"{program}:{args.repetitions}:{CPU_THREADS}:{DECODER_PROFILE}"
    fields = {
        "voice": VOICE_NAME,
        "model": file_identity(voice_model_files(args.voice_directory)),
        "machine": machine_identity(),
        "benchmark": hashlib.sha256(protocol.encode()).hexdigest(),
    }
    return format_metadata(fields, candidate_rows(args))
