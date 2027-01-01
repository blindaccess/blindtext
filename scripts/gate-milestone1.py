#!/usr/bin/env python3
"""Gate of milestone 1 (f11.033): blindtext has to beat Orca in p50 and p95 in the three base
scenarios (cut, echo of a character and arrow in a list).

usage: gate-milestone1.py [--directorio DIR] [--json]

It reads the analyses that `scripts/analyze-external-measurement.py --json` saved, one for each
scenario, in DIR (./compuerta-hito1 by default): DIR/corte.json, DIR/eco.json and DIR/flecha.json.
It compares the raw figures of the external tool, which is the same for both readers in the three
scenarios. For each scenario it prints the p50 and the p95 of each reader, and if blindtext wins in
both. The gate only passes if it wins in the three scenarios and each reader answered almost every
key that could be measured. If an analysis is missing, the gate does not pass and says so. It is not
part of `verify_project.sh`: these are long measurements that need a desktop.

JSON output with --json:
  {"pasa": bool, "escenarios": {"corte": {"blindtext": {...}, "orca": {...}, "gana": bool}, ...},
   "faltan": ["flecha", ...]}
"""

from __future__ import annotations

import json
import math
import sys
from pathlib import Path
from typing import Any

SCENARIOS = ("corte", "eco", "flecha")
COUNTERS = ("n", "sin_audio", "descartados")
# Of the keys that could be measured, how many have to be answered; and of all, how many measured.
ANSWERED, MEASURED = 0.9, 0.5


def is_measured(subject: dict[str, Any]) -> bool:
    """Figures with samples, finite and in order."""
    # the marks inside one reader are not the sound that is heard from the other one
    if subject.get("fuente") == "marcas_internas":
        return False
    p50, p95 = subject.get("p50_ms"), subject.get("p95_ms")
    counters = [subject.get(name) for name in COUNTERS]
    return (
        all(type(count) is int and count >= 0 for count in counters)
        and counters[0] > 0
        and all(type(value) in (int, float) and math.isfinite(value) for value in (p50, p95))
        and 0 < p50 <= p95
    )


# Tell whether the figures speak for the series, and not for the few keys that had an answer.
def is_covered(subject: dict) -> bool:
    answered, silent, discarded = (subject[name] for name in COUNTERS)
    measured = answered + silent
    return answered >= ANSWERED * measured and measured >= MEASURED * (measured + discarded)


def read_from(directory: Path, scenario: str) -> dict[str, Any] | None:
    file_path = directory / f"{scenario}.json"
    if not file_path.exists():
        return None
    with file_path.open(encoding="utf-8") as file_item:
        data = json.load(file_item)
    # The name of the file does not say what was measured.
    subjects = data.get("sujetos", {})
    if data.get("escenario") != scenario or not all(
        is_measured(subjects.get(name, {})) for name in ("blindtext", "orca")
    ):
        return None
    return data


def evaluate(directory: Path) -> dict[str, Any]:
    scenarios, missing = {}, []
    for scenario in SCENARIOS:
        data = read_from(directory, scenario)
        if data is None:
            missing.append(scenario)
            continue
        blindtext = data["sujetos"]["blindtext"]
        orca = data["sujetos"]["orca"]
        wins = blindtext["p50_ms"] < orca["p50_ms"] and blindtext["p95_ms"] < orca["p95_ms"]
        kept = (*COUNTERS, "p50_ms", "p95_ms")
        covered = is_covered(blindtext) and is_covered(orca)
        scenarios[scenario] = {
            "blindtext": {name: blindtext[name] for name in kept},
            "orca": {name: orca[name] for name in kept},
            "calibracion_ms": data.get("calibracion_ms"),
            "cobertura": covered,
            "gana": wins and covered,
        }
    return {
        "pasa": not missing and all(e["gana"] for e in scenarios.values()),
        "escenarios": scenarios,
        "faltan": missing,
    }


def spoken_text(outcome: dict[str, Any]) -> None:
    print("gate of milestone 1: blindtext against orca, raw figures of the external tool")
    print("escenario lector n sin_audio descartados p50_ms p95_ms")
    for scenario in SCENARIOS:
        data = outcome["escenarios"].get(scenario)
        if data is None:
            print(f"{scenario} (the analysis is missing or cannot be used)")
            continue
        for screen_reader in ("blindtext", "orca"):
            digits = data[screen_reader]
            print(
                f"{scenario} {screen_reader} {digits['n']} {digits['sin_audio']} "
                f"{digits['descartados']} {digits['p50_ms']:.2f} {digits['p95_ms']:.2f}"
            )
        if not data["cobertura"]:
            print(f"{scenario} cannot be compared: too many keys have no answer")
        print(f"{scenario} blindtext wins in p50 and p95: {'yes' if data['gana'] else 'no'}")
    if outcome["faltan"]:
        print("missing analyses: " + ", ".join(outcome["faltan"]))
    print("gate: " + ("passes" if outcome["pasa"] else "does not pass"))


def main(call_arguments: list[str]) -> int:
    directory = Path("compuerta-hito1")
    output_json = False
    i = 0
    while i < len(call_arguments):
        if call_arguments[i] == "--directorio":
            directory = Path(call_arguments[i + 1])
            i += 2
            continue
        if call_arguments[i] == "--json":
            output_json = True
            i += 1
            continue
        print(__doc__, file=sys.stderr)
        return 2
    outcome = evaluate(directory)
    if output_json:
        print(json.dumps(outcome, ensure_ascii=False))
    else:
        spoken_text(outcome)
    return 0 if outcome["pasa"] else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
