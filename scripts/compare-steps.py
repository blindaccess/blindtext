#!/usr/bin/env python3
"""Makes the side by side report of a run of scripts/compare-with-orca.sh.

It reads what Orca presented from its `--debug-file`, and what blindtext said from the file of times
that `BLINDTEXT_REGISTRAR_DICHOS` leaves (`FILE.times`: monotonic time and phrase). It joins each
phrase with the step where it was said: the last one that started before. `drive-text.py` notes the
time of each step. Orca writes the time of the day, which becomes monotonic with `--reloj-ns`, the
difference between both clocks during the run.
"""

from __future__ import annotations

import argparse
import re
import sys
from bisect import bisect_right
from datetime import datetime, time, timedelta
from pathlib import Path

# An Orca announcement in its debug output: `HH:MM:SS.micro - SPEECH OUTPUT: '<text>'{...}`
PRESENTATION = re.compile(r"(\d\d:\d\d:\d\d(?:\.\d+)?) - SPEECH OUTPUT: '(.*)'\{")
BEFORE = "before the path"
Timed = list[tuple[int, str]]


# The steps of a run, or the phrases of blindtext: a monotonic time and a text in each line.
def read_timed(path: str, separator: str) -> Timed:
    timed = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        moment, _, text = line.partition(separator)
        if text.strip():
            timed.append((int(moment), text.strip()))
    return timed


# The monotonic time of an hour of the day, on the day that leaves it next to this other time.
def monotonic_of(hour: str, near_ns: int, clock_ns: int) -> int:
    near = datetime.fromtimestamp((near_ns + clock_ns) / 1e9)
    found = datetime.combine(near.date(), time.fromisoformat(hour))
    if found - near > timedelta(hours=12):
        found -= timedelta(days=1)
    elif near - found > timedelta(hours=12):
        found += timedelta(days=1)
    return near_ns + round((found - near).total_seconds() * 1e9)


# What Orca presented, with its monotonic time.
def read_orca(path: str, near_ns: int, clock_ns: int) -> Timed:
    said = []
    for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        match = PRESENTATION.search(line)
        if match and match[2].strip():
            said.append((monotonic_of(match[1], near_ns, clock_ns), match[2].strip()))
    return said


# The phrases of each step, by the time at which they were said and not by their words.
def by_step(steps: Timed, said: Timed) -> dict[str, list[str]]:
    groups: dict[str, list[str]] = {BEFORE: []}
    groups.update((name, []) for _, name in steps)
    starts = [start for start, _ in steps]
    for moment, phrase in said:
        place = bisect_right(starts, moment)
        groups[steps[place - 1][1] if place else BEFORE].append(phrase)
    return groups


# Both sides of each step. A reader that said nothing is not one that never took the step.
def report(orca: dict[str, list[str]], blindtext: dict[str, list[str]]) -> str:
    lines = ["# what orca presented and what blindtext said, by step", ""]
    for name in dict.fromkeys([*blindtext, *orca]):
        lines += [f"## {name}", ""]
        for label, groups in (("orca", orca), ("blindtext", blindtext)):
            phrases = groups.get(name) or []
            lines += [f"{label}:", *(f"  - {phrase}" for phrase in phrases)]
            silence = "nothing" if name in groups else "not done"
            lines += [] if phrases else [f"  ({silence})"]
            lines.append("")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--orca-debug", required=True, help="the --debug-file of orca")
    parser.add_argument("--pasos-orca", required=True, dest="orca_steps")
    parser.add_argument("--reloj-ns", required=True, type=int, dest="clock_ns")
    parser.add_argument("--dichos", required=True, dest="sayings")
    parser.add_argument("--pasos", required=True, dest="steps")
    parser.add_argument("--salida", required=True, dest="output")
    options = parser.parse_args()
    # An empty file is a reader that said nothing. A missing one is a run that did not end.
    try:
        orca_steps, steps = (read_timed(path, " ") for path in (options.orca_steps, options.steps))
        if not orca_steps or not steps:
            print("error: a path has no steps", file=sys.stderr)
            return 1
        orca = read_orca(options.orca_debug, orca_steps[0][0], options.clock_ns)
        blindtext = read_timed(f"{options.sayings}.times", "\t")
    except FileNotFoundError as error:
        print(f"error: {error.filename} is missing: that run did not end", file=sys.stderr)
        return 1
    text = report(by_step(orca_steps, orca), by_step(steps, blindtext))
    Path(options.output).write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
