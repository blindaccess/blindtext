"""Collect paired inference measurements of each device and publish a hardware profile."""

import argparse
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

from hardware_profile import PROFILE_IDENTIFIERS, load_hardware_metadata
from openvino_devices import PREFERENCES
from piper_profile_metadata import (
    DECODER_PROFILE,
    VOICE_NAME,
    format_metadata,
    production_metadata,
    voice_model_files,
)

SCRIPT_DIRECTORY = Path(__file__).resolve().parent
IDLE_SECONDS = 10


# Use the same decoder settings as the production Daniela engine.
def benchmark_command(args: argparse.Namespace, candidate: dict[str, Any]) -> tuple[Any, list[Any]]:
    voice = args.voice_directory.resolve()
    command = [
        str(args.benchmark_executable.resolve()),
        str(args.runtime.resolve()),
        *map(str, voice_model_files(voice)),
        str(args.repetitions),
        "--profile",
        f"{candidate['threads']},{DECODER_PROFILE}",
    ]
    device = PREFERENCES.get(candidate["id"])
    return command, [] if device is None else ["--openvino", device, str(args.openvino.resolve())]


# Capture each complete run and leave its diagnostics available on failure.
def capture_series(
    command: tuple[list[str], list[str]], output: Path, idle: bool, repetitions: int
) -> None:
    options, device = command
    command = [*options, *(["--rest-seconds", str(IDLE_SECONDS)] if idle else []), *device]
    timeout_seconds = 60 + repetitions * 3 * (IDLE_SECONDS * idle + 30)
    with (
        output.open("x", encoding="utf-8") as csv_stream,
        output.with_suffix(".log").open("x") as log,
    ):
        subprocess.run(
            command,
            stdout=csv_stream,
            stderr=log,
            check=True,
            timeout=timeout_seconds,
            env={**os.environ, "ORT_DISABLE_TELEMETRY": "1"},
        )


# Restrict the existing executable to the devices it actually supports.
def usable_candidates(args: argparse.Namespace, metadata_path: Path) -> tuple[Any, list[Any]]:
    metadata, devices = load_hardware_metadata(metadata_path)
    if metadata["voice"] != VOICE_NAME:
        raise ValueError("metadata must identify the Daniela High voice")
    if args.openvino is None and devices.keys() & PREFERENCES.keys():
        raise ValueError("an OpenVINO candidate needs --openvino")
    native = [row for row in devices.values() if row["id"] not in PREFERENCES]
    if any(row["device"] != "cpu" for row in native) or any(
        row["threads"] > 32 for row in devices.values()
    ):
        raise ValueError("the benchmark supports CPU candidates with one to 32 threads")
    if len({(row["driver"], row["runtime"]) for row in native}) != 1:
        raise ValueError("all CPU candidates must use the same driver and runtime")
    return metadata, list(devices.values())


# Measure one candidate; an accelerator that fails is left out instead of ending the run.
def measure_candidate(args: argparse.Namespace, index: int, candidate: dict[str, Any]) -> list[Any]:
    command = benchmark_command(args, candidate)
    warm, idle = (args.output / f"{index}-{state}.csv" for state in ("warm", "idle"))
    try:
        print(f"Mido {candidate['id']} ya en marcha.", file=sys.stderr, flush=True)
        capture_series(command, warm, False, args.repetitions)
        print(f"Mido {candidate['id']} después de un descanso.", file=sys.stderr, flush=True)
        capture_series(command, idle, True, args.repetitions)
    except subprocess.SubprocessError:
        if candidate["id"] not in PREFERENCES:
            raise
        print(f"{candidate['id']} falló y queda afuera.", file=sys.stderr, flush=True)
        return []
    return ["--candidate", candidate["id"], str(warm), str(idle)]


# Retain the exact metadata and paired CSVs for the selected profile.
def collect_profile(args: argparse.Namespace) -> int:
    args.output.mkdir(mode=0o700)
    metadata = args.output / "metadata.toml"
    initial_metadata = production_metadata(args)
    if args.profile_metadata is None:
        metadata.write_text(initial_metadata, encoding="utf-8")
    else:
        metadata.write_bytes(args.profile_metadata.read_bytes())
    (args.output / "measured.toml").write_text(initial_metadata, encoding="utf-8")
    identifiers, candidates = usable_candidates(args, metadata)
    summary_command = [
        sys.executable,
        "-E",
        "-B",
        str(SCRIPT_DIRECTORY / "summarize-piper-benchmark.py"),
        "--max-rtf-ppm",
        str(args.max_rtf_ppm),
        "--profile-metadata",
        str(metadata),
        "--repetitions",
        str(args.repetitions),
        "--report",
        str(args.output / "comparison.json"),
    ]
    measured = [measure_candidate(args, index, row) for index, row in enumerate(candidates)]
    remaining = [row for row, options in zip(candidates, measured) if options]
    if len(remaining) != len(candidates):
        fields = {key: identifiers[key] for key in PROFILE_IDENTIFIERS}
        metadata.write_text(format_metadata(fields, remaining), encoding="utf-8")
    summary_command.extend(option for options in measured for option in options)
    # Publish only after all the measurements have passed comparison.
    if initial_metadata != production_metadata(args):
        # the installer shows this one to the user
        raise ValueError("La voz, sus bibliotecas o el equipo cambiaron durante la medición.")
    result = subprocess.run(summary_command, stdout=subprocess.PIPE, check=False)
    if result.returncode == 0:
        temporary_profile = args.output / "hardware_profile.tmp"
        temporary_profile.write_bytes(result.stdout)
        temporary_profile.replace(args.output / "hardware_profile.toml")
    return result.returncode


# Validate limits before starting inference or creating output files.
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--benchmark-executable", type=Path, required=True)
    parser.add_argument("--runtime", type=Path, required=True)
    parser.add_argument("--voice-directory", type=Path, required=True)
    parser.add_argument(
        "--openvino", type=Path, help="also measure each OpenVINO device with this plugin library"
    )
    parser.add_argument(
        "--profile-metadata",
        type=Path,
        help="use explicit metadata instead of measuring the devices of this machine",
    )
    parser.add_argument(
        "--output", type=Path, required=True, help="new directory for the complete run"
    )
    parser.add_argument("--repetitions", type=int, required=True)
    parser.add_argument("--max-rtf-ppm", type=int, required=True)
    args = parser.parse_args()
    if not 1 <= args.repetitions <= 100 or not 0 < args.max_rtf_ppm < 1_000_000:
        parser.error("invalid repetitions or real-time threshold")
    try:
        return collect_profile(args)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
