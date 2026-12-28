#!/usr/bin/env python3
"""Arma el informe lado a lado de una corrida de scripts/compare-with-orca.sh.

Lee lo que presentó Orca de su `--debug-file` y lo que dijo blindtext del archivo de horas que deja
`BLINDTEXT_REGISTRAR_DICHOS` (`ARCHIVO.times`: hora monotónica y frase), y junta cada frase con el
paso del recorrido en el que se dijo: el último que empezó antes. La hora de cada paso la anota
`drive-text.py`. Orca escribe la hora del día, que se pasa a la monotónica con `--reloj-ns`, la
diferencia entre los dos relojes durante la corrida.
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
BEFORE = "antes del recorrido"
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


# Both sides of each step. One that only a reader has is empty in the other one.
def report(orca: dict[str, list[str]], blindtext: dict[str, list[str]]) -> str:
    lines = ["# lo presentado por orca y lo dicho por blindtext, por paso", ""]
    for name in dict.fromkeys([*blindtext, *orca]):
        lines += [f"## {name}", ""]
        for label, groups in (("orca", orca), ("blindtext", blindtext)):
            phrases = groups.get(name) or []
            lines += [f"{label}:", *(f"  - {phrase}" for phrase in phrases)]
            lines += [] if phrases else ["  (nada)"]
            lines.append("")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--orca-debug", required=True, help="el --debug-file de orca")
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
            print("error: un recorrido no tiene pasos", file=sys.stderr)
            return 1
        orca = read_orca(options.orca_debug, orca_steps[0][0], options.clock_ns)
        blindtext = read_timed(f"{options.sayings}.times", "\t")
    except FileNotFoundError as error:
        print(f"error: falta {error.filename}: esa corrida no terminó", file=sys.stderr)
        return 1
    text = report(by_step(orca_steps, orca), by_step(steps, blindtext))
    Path(options.output).write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
