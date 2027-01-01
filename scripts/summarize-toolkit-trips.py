#!/usr/bin/python3
"""Sums up the runs of `measure-toolkit-round-trips.sh` (f06.030 and f06.031).

usage: scripts/summarize-toolkit-trips.py DIRECTORY [--blindtext PATH_TO_THE_PROGRAM]

For each toolkit and traversal it writes a line. For blindtext it has the focuses and the round
trips of the end of `hablar-foco`, the hits of the mirror of the toolkit, from the key to the first
audible frame measured from outside (spans of the sink), and from the received event to the first
audible frame measured by the internal marks. For Orca it only has the external measurement. The
percentiles use the nearest rank.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

ANALYZER = Path(__file__).with_name("analyze-external-measurement.py")
AUDIBLE = "primer_cuadro_audible"


class MissingMeasure(Exception):
    """A run does not have the measurement that was asked for."""


# An analysis takes a few seconds. One that hangs does not hide the other runs.
ANALYSIS_SECONDS = int(os.environ.get("BLINDTEXT_ANALYSIS_SECONDS", "120"))


# Runs an analyzer and gives its output only if it ended well.
def analyzed(command: list[str]) -> str:
    try:
        result = subprocess.run(
            command, capture_output=True, text=True, check=False, timeout=ANALYSIS_SECONDS
        )
    except subprocess.TimeoutExpired as error:
        raise MissingMeasure(f"the analyzer did not end in {ANALYSIS_SECONDS} s") from error
    if result.returncode != 0:
        detail = (result.stderr or result.stdout).strip()
        raise MissingMeasure(f"the analyzer ended with {result.returncode}: {detail}")
    return result.stdout


def external_item(name_prefix: Path, traversal: str) -> str:
    output = analyzed(
        [
            sys.executable,
            "-I",
            str(ANALYZER),
            "--escenario",
            traversal,
            f"x={name_prefix}",
            "--calibracion-ms",
            "0",
            "--json",
        ]
    )
    # A series that nobody heard is not a measure, although the analyzer ends well.
    try:
        figures = json.loads(output)["sujetos"]["x"]
        if figures["n"] <= 0:
            raise MissingMeasure("the external measurement has no samples")
        return (
            "n={n} p50 {p50_ms:.2f} p95 {p95_ms:.2f} p99 {p99_ms:.2f} "
            "max {max_ms:.2f} min {min_ms:.2f} (ms)"
        ).format_map(figures)
    except (KeyError, TypeError, ValueError) as error:
        raise MissingMeasure("the external measurement gave no readable report") from error


def internal(name_prefix: Path, binary: str | None) -> list[str]:
    file_path = Path(f"{name_prefix}.interno")
    if not file_path.exists():
        # Only blindtext leaves this journal, and here its diagnostic was asked for.
        if binary and name_prefix.name.endswith("-blindtext"):
            raise MissingMeasure("the internal record of blindtext is missing")
        return []
    spoken_text = file_path.read_text(encoding="utf-8", errors="replace")
    end_point = re.search(r"^hablar_foco_fin:.*$", spoken_text, re.MULTILINE)
    if end_point is None:
        raise MissingMeasure("the end of hablar-foco is missing")
    data_fields = dict(re.findall(r"(\w+)=(\S+)", end_point.group(0)))
    outcome = [
        (
            f"focos={data_fields.get('focos', '?')} viajes={data_fields.get('viajes', '?')} "
            f"lotes_cancelados={data_fields.get('lotes_cancelados', '?')}"
        )
    ]
    outcome += [line for line in spoken_text.splitlines() if line.startswith("aciertos_espejo:")]
    if binary:
        latency = analyzed([binary, "diagnostico", "latencia", str(file_path)])
        measured = [line for line in latency.splitlines() if line.startswith("punta_a_punta:")]
        # A total that stops before the sound has measured no answer.
        if not any(f" hasta={AUDIBLE} " in line for line in measured):
            raise MissingMeasure("the internal latency has no end-to-end")
        outcome += measured
    return outcome


# Writes what a run measured, and tells whether it had everything.
def summarize(name_prefix: Path, binary: str | None) -> bool:
    print(f"== {name_prefix.name}")
    traversal = name_prefix.name.split("-")[1]
    whole = True
    try:
        print(f"  externo (tecla a primer sonido): {external_item(name_prefix, traversal)}")
    except MissingMeasure as error:
        print(f"error: {name_prefix.name}: {error}", file=sys.stderr)
        whole = False
    try:
        for text_line in internal(name_prefix, binary):
            print(f"  {text_line}")
    except MissingMeasure as error:
        print(f"error: {name_prefix.name}: {error}", file=sys.stderr)
        whole = False
    return whole


# The runs of a folder: only the ones that the last launch completed, if it left its list.
def completed_runs(directory: Path) -> list[Path]:
    completed = directory / "corridas.txt"
    if completed.exists():
        return [directory / name for name in sorted(completed.read_text(encoding="utf-8").split())]
    return [keycaps.with_suffix("") for keycaps in sorted(directory.glob("*.teclas"))]


# What the last launch could not measure.
def told_failures(directory: Path) -> list[str]:
    path = directory / "fallos.txt"
    return path.read_text(encoding="utf-8").splitlines() if path.exists() else []


def main() -> int:
    call_arguments = sys.argv[1:]
    if not call_arguments:
        print(__doc__)
        return 2
    directory = Path(call_arguments[0])
    binary = (
        call_arguments[2]
        if len(call_arguments) >= 3 and call_arguments[1] == "--blindtext"
        else None
    )
    runs, failures = completed_runs(directory), told_failures(directory)
    for failure in failures:
        print(f"error: {failure}", file=sys.stderr)
    if not runs:
        print(f"error: {directory} has no runs", file=sys.stderr)
        return 1
    results = [summarize(run, binary) for run in runs]
    return 0 if all(results) and not failures else 1


if __name__ == "__main__":
    sys.exit(main())
