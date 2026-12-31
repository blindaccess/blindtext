"""Write a measured version-one hardware profile with explicit device metadata."""

import json
import re
import tomllib
from pathlib import Path
from typing import Any

from openvino_devices import KINDS

PROFILE_IDENTIFIERS = ("voice", "model", "machine", "benchmark")
CANDIDATE_IDENTIFIERS = ("id", "device", "driver", "runtime")
HARDWARE_DEVICES = {"cpu", "integrated-gpu", "npu", "discrete-gpu"}


# Validate opaque identifiers before placing them in the profile.
def is_identifier(value: object) -> bool:
    return isinstance(value, str) and re.fullmatch(r"[A-Za-z0-9._-]{1,96}", value) is not None


# Read the device identities before starting the benchmark.
def load_hardware_metadata(path: Path) -> tuple[Any, Any]:
    with path.open("rb") as stream:
        metadata = tomllib.load(stream)
    if set(metadata) != {*PROFILE_IDENTIFIERS, "candidates"} or not all(
        is_identifier(metadata[key]) for key in PROFILE_IDENTIFIERS
    ):
        raise ValueError("invalid hardware profile identifiers")
    rows = metadata["candidates"]
    if not isinstance(rows, list) or not 1 <= len(rows) <= 64:
        raise ValueError("metadata must describe one to 64 candidates")
    devices = {}
    for row in rows:
        if (
            not isinstance(row, dict)
            or set(row) != {*CANDIDATE_IDENTIFIERS, "threads"}
            or not all(is_identifier(row[key]) for key in CANDIDATE_IDENTIFIERS)
        ):
            raise ValueError("invalid candidate identifiers")
        if (
            row["device"] not in HARDWARE_DEVICES
            or type(row["threads"]) is not int
            or not (0 < row["threads"] < 2**63)
        ):
            raise ValueError("invalid candidate device or thread count")
        if row["device"] not in KINDS.get(row["id"], (row["device"],)):
            raise ValueError("a reserved name with another kind of device")
        if row["id"] in devices:
            raise ValueError("duplicate candidate metadata")
        devices[row["id"]] = row
    return metadata, devices


# Match device identities to the benchmark results by ID.
def read_hardware_metadata(path: Path, candidates: list[dict[str, Any]]) -> tuple[Any, Any]:
    metadata, devices = load_hardware_metadata(path)
    if devices.keys() != {candidate["id"] for candidate in candidates}:
        raise ValueError("candidate metadata IDs differ from the measurements")
    return metadata, devices


# Render a full profile in benchmark order so ties keep the same winner.
def format_hardware_profile(path: Path, report: dict[str, Any]) -> str:
    if report["winner"] is None:
        raise ValueError("no eligible device for a hardware profile")
    metadata, devices = read_hardware_metadata(path, report["candidates"])
    pairs = [
        ("version", 1),
        *((key, metadata[key]) for key in PROFILE_IDENTIFIERS),
        *((key, report[key]) for key in ("idle_seconds", "max_rtf_ppm", "winner")),
    ]
    lines = [f"{key} = {json.dumps(value)}" for key, value in pairs]
    for candidate in report["candidates"]:
        lines.extend(["", "[[candidates]]"])
        lines.extend(
            f"{key} = {json.dumps(value)}" for key, value in devices[candidate["id"]].items()
        )
        for key, value in candidate.items():
            if key != "id":
                if not 0 < value < 2**63:
                    raise ValueError("measurement is outside the hardware profile integer range")
                lines.append(f"{key} = {value}")
    return "\n".join(lines)
