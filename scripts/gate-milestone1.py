#!/usr/bin/env python3
"""Compuerta del hito 1 (f11.033): blindtext tiene que ganarle a orca en p50 y p95 en los tres
escenarios base (corte, eco de carácter y flecha en lista).

uso: gate-milestone1.py [--directorio DIR] [--json]

Lee los análisis guardados por `scripts/analyze-external-measurement.py --json`, uno por
escenario, en
DIR (por omisión ./compuerta-hito1): DIR/corte.json, DIR/eco.json y DIR/flecha.json. Compara las
cifras crudas de la herramienta externa, que es la misma para los dos lectores en los tres
escenarios. Imprime, por escenario, el p50 y el p95 de cada lector y si blindtext gana en los
dos. La
compuerta pasa solo si gana en los tres escenarios y cada lector contestó casi todas las teclas que
se pudieron medir; si falta un análisis, la compuerta no pasa y lo dice. No se suma a
`verify_project.sh`: son mediciones largas que necesitan escritorio.

Salida JSON con --json:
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
    """Cifras con muestras, finitas y en orden."""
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
    print("compuerta del hito 1: blindtext contra orca, cifras crudas de la herramienta externa")
    print("escenario lector n sin_audio descartados p50_ms p95_ms")
    for scenario in SCENARIOS:
        data = outcome["escenarios"].get(scenario)
        if data is None:
            print(f"{scenario} (falta el análisis o no sirve)")
            continue
        for screen_reader in ("blindtext", "orca"):
            digits = data[screen_reader]
            print(
                f"{scenario} {screen_reader} {digits['n']} {digits['sin_audio']} "
                f"{digits['descartados']} {digits['p50_ms']:.2f} {digits['p95_ms']:.2f}"
            )
        if not data["cobertura"]:
            print(f"{scenario} no se puede comparar: faltan respuestas de demasiadas teclas")
        print(f"{scenario} gana blindtext en p50 y p95: {'sí' if data['gana'] else 'no'}")
    if outcome["faltan"]:
        print("faltan análisis de: " + ", ".join(outcome["faltan"]))
    print("compuerta: " + ("pasa" if outcome["pasa"] else "no pasa"))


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
