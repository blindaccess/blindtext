#!/usr/bin/env python3
"""Measures the normalization in three new processes and checks the E4 budget."""

import argparse
import subprocess
import sys
from hashlib import file_digest
from pathlib import Path
from typing import Any

from normalization_gate import PROCESSES
from normalization_gate import main as compare

TIMEOUT_SECONDS = 30


def measure_process(binary: Path, csv: Path, widened: bool) -> None:
    path_record = csv.with_suffix(".log")
    call_arguments = [str(binary), str(csv)]
    if widened:
        call_arguments.append("--extended")
    with path_record.open("xb") as registration:
        output_result = subprocess.run(
            call_arguments,
            cwd=csv.parent,
            stdin=subprocess.DEVNULL,
            stdout=registration,
            stderr=subprocess.STDOUT,
            timeout=TIMEOUT_SECONDS,
            check=False,
        )
    if output_result.returncode:
        raise RuntimeError(f"process {csv.stem} failed. Record in {path_record}")


def measure(binary: Path, destination: Path, widened: bool) -> list[Any]:
    destination.mkdir()
    with binary.open("rb") as file_item:
        fingerprint = file_digest(file_item, "sha256").hexdigest()
    (destination / "binario.sha256").write_text(fingerprint + "\n", encoding="ascii")
    routes = [destination / f"corrida-{i}.csv" for i in range(1, PROCESSES + 1)]
    for csv in routes:
        measure_process(binary, csv, widened)
    return routes


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, metavar="program")
    parser.add_argument(
        "destination", type=Path, help="new directory inside one that exists", metavar="destination"
    )
    parser.add_argument(
        "--historico",
        action="store_true",
        help="measure only the three original phrases",
        dest="historic",
    )
    parser.add_argument(
        "--solo-e4",
        action="store_true",
        help="tell historical deviations without failing",
        dest="only_e4",
    )
    options = parser.parse_args()
    try:
        binary = options.binary.resolve(strict=True)
        routes = measure(binary, options.destination.resolve(), not options.historic)
    except (RuntimeError, subprocess.TimeoutExpired) as error:
        print(f"Normalization benchmark: {error}", file=sys.stderr)
        return 1
    except OSError as error:
        print(f"Normalization benchmark: {error}", file=sys.stderr)
        return 2
    operation_mode = [] if options.historic else ["--extended"]
    if options.only_e4:
        operation_mode.append("--solo-e4")
    return compare(["comparar", *operation_mode, *map(str, routes)])


if __name__ == "__main__":
    sys.exit(main())
