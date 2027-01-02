#!/usr/bin/env python3
"""Time this reader against the previous version, in turns, and fail if this one is slower.

Usage: compare-with-previous.py PREVIOUS CURRENT [--rounds N] [--events N] [--first-seed N]

Each round moves the focus in a false application with both readers, one after the other, so a slow
moment of the machine does not fall on one of them.

Exit codes: 0 as fast, 1 a run failed, 2 something is missing, 3 slower. Only the last one may be
repeated, because a reader that failed once is not one that was slow.
"""

import argparse
import re
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from math import ceil
from pathlib import Path

HERE = Path(__file__).resolve().parent
MARK = re.compile(r"^marca: .*", re.MULTILINE)
# The first and the last stage of what is timed, by the numbers that the reader writes in its marks.
WORK = ("event to order", 1, 5)
SOUND = ("event to first sound", 1, 8)
# A run with fewer answers than these says nothing.
ENOUGH = 0.9


@dataclass(frozen=True)
class Limit:
    """How much longer a percentile may be: a part of the old one, and a fixed time."""

    fraction: float
    share: float
    fixed_ns: int

    def highest(self, old: float) -> float:
        """The longest time that is not a loss."""
        return old * (1 + self.share) + self.fixed_ns


# Two rounds of one reader differ less: docs/mediciones/2026-12-29-second-half-of-the-loop.
LIMITS = {
    WORK: (Limit(0.5, 0.25, 5_000), Limit(0.95, 0.4, 15_000)),
    SOUND: (Limit(0.5, 0.15, 2_000_000), Limit(0.95, 0.2, 4_000_000)),
}


def rank(values: list[int], fraction: float) -> int:
    """Take the nearest-rank percentile."""
    return sorted(values)[ceil(fraction * len(values)) - 1]


def stage_times(text: str, first: int, last: int) -> list[int]:
    """The time between two stages of each cause, in the marks that a reader wrote."""
    found: dict[str, dict[int, int]] = {}
    for line in MARK.findall(text):
        mark = dict(pair.split("=", 1) for pair in line.split()[1:] if "=" in pair)
        found.setdefault(mark["causa"], {})[int(mark["etapa"])] = int(mark["nanos"])
    return [
        marks[last] - marks[first] for marks in found.values() if first in marks and last in marks
    ]


class RunError(Exception):
    """A reader left too few answers to say anything about it."""


def losses(old: str, new: str, events: int) -> list[str]:
    """What the new reader does slower, in lines."""
    found = []
    for (name, first, last), limits in LIMITS.items():
        before, now = stage_times(old, first, last), stage_times(new, first, last)
        if min(len(before), len(now)) < events * ENOUGH:
            raise RunError(f"{name}: {len(before)} and {len(now)} answers of {events}")
        for limit in limits:
            was, is_now = rank(before, limit.fraction), rank(now, limit.fraction)
            times = f"{was / 1000:.1f} us before, {is_now / 1000:.1f} us now"
            line = f"{name} p{round(limit.fraction * 100)}: {times}"
            print(line)
            if is_now > limit.highest(was):
                found.append(f"{line}, at most {limit.highest(was) / 1000:.1f}")
    return found


def run(reader: Path, output: Path, events: int, seed: int) -> str:
    """Move the focus with one reader and return its marks."""
    command = [HERE / "synthetic-benchmark.sh", "--salida", output, "--binario", reader]
    options = [
        "--eventos",
        str(events),
        "--semilla",
        str(seed),
        "--pausa-ms",
        "150",
        "--jitter-ms",
        "100",
    ]
    done = subprocess.run([*command, *options], capture_output=True, text=True, check=False)
    if done.returncode:
        sys.stderr.write(done.stdout[-1500:] + done.stderr[-1500:])
        raise SystemExit(done.returncode if done.returncode == 2 else 1)
    return output.read_text(encoding="utf-8", errors="replace")


def renumbered(text: str, turn: int) -> str:
    """Keep the causes of each run apart, because each reader counts them from one."""
    return re.sub(r"\bcausa=(\d+)", rf"causa={turn}-\1", text)


def main() -> int:
    """Run the rounds in turns and say what got slower."""
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("previous", type=Path)
    parser.add_argument("current", type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--events", type=int, default=40)
    parser.add_argument("--first-seed", type=int, default=1)
    options = parser.parse_args()
    for reader in (options.previous, options.current):
        if not reader.is_file():
            print(f"missing: {reader}", file=sys.stderr)
            return 2
    if options.previous.samefile(options.current):
        print("both are the same program, so there is nothing to compare", file=sys.stderr)
        return 2
    marks = {options.previous: "", options.current: ""}
    with tempfile.TemporaryDirectory(prefix="blindtext-speed.") as folder:
        for turn in range(options.rounds):
            order = [options.previous, options.current]
            for reader in order if turn % 2 == 0 else reversed(order):
                output = Path(folder) / f"{turn}-{order.index(reader)}.txt"
                text = run(reader.resolve(), output, options.events, options.first_seed + turn)
                marks[reader] += renumbered(text, turn)
    events = options.rounds * options.events
    try:
        found = losses(marks[options.previous], marks[options.current], events)
    except RunError as error:
        print(f"failed: {error}", file=sys.stderr)
        return 1
    for line in found:
        print(f"slower: {line}", file=sys.stderr)
    return 3 if found else 0


if __name__ == "__main__":
    sys.exit(main())
