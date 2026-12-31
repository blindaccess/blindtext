#!/usr/bin/env python3
"""compuerta de latencia (f01.031): compara las corridas del banco sintético con la línea base.

una corrida es la salida de `blindtext diagnostico latencia --json` (una línea json por dato). la
línea base es `docs/mediciones/linea-base.toml`. con varias corridas, cada cifra es la mediana de
las corridas: baja el ruido del medidor sin esconder una regresión.

uso:
  latency_gate.py comparar --linea-base TOML CORRIDA...   falla si p95 o p99 de una etapa
                                                                 pasan de la línea más el margen
  latency_gate.py linea --margen-relativo R --margen-absoluto-ns N --causas-minimas C CORRIDA...
                                                                 escribe una línea base (toml)
  latency_gate.py dispersion CORRIDA...                    dispersión de p95 y p99 por etapa

códigos de salida: 0 todo bien, 1 una etapa empeoró más que el margen o la corrida no sirve, 2 falta
un archivo o el uso es incorrecto.
"""

import argparse
import json
import math
import statistics
import sys
from pathlib import Path
from typing import Any

PERCENTILES = ("p50_ns", "p95_ns", "p99_ns")
# percentiles the gate watches; p50 is only stored to read the baseline.
MONITORED = ("p95_ns", "p99_ns")
TIP_TO_TIP = "punta_a_punta"
# the one of a baseline that does not say its own.
USUAL_SCENARIO = "caliente"


class ErrorGate(Exception):
    """la corrida o la línea base no sirven para comparar."""


def check_amounts(name: str, record: dict[str, Any], fields: tuple[str, ...]) -> None:
    """cada campo es un entero que no baja de cero; un verdadero o falso no es una cantidad."""
    for field in fields:
        if type(record.get(field)) is not int or record[field] < 0:
            raise ErrorGate(f"{name}: {field} no es una cantidad: {record.get(field)!r}")


def read_percentiles(name: str, record: dict[str, Any]) -> dict[str, int]:
    """las cifras de una etapa, que van de menor a mayor."""
    check_amounts(name, record, PERCENTILES)
    figures = [record[k] for k in PERCENTILES]
    if figures != sorted(figures):
        raise ErrorGate(f"{name}: los percentiles no van de menor a mayor: {figures}")
    return dict(zip(PERCENTILES, figures, strict=True))


def read_run(spoken_text: str) -> dict[str, Any]:
    """de las líneas json de `diagnostico latencia` saca el resumen y las cifras por etapa."""
    summary = None
    stages = {}

    def keep(object_name: str, data_record: dict[str, Any]) -> None:
        if object_name in stages:
            raise ErrorGate(f"la corrida trae dos veces {object_name}")
        stages[object_name] = read_percentiles(object_name, data_record)

    for text_line in spoken_text.splitlines():
        text_line = text_line.strip()
        if not text_line.startswith("{"):
            continue
        data_record = json.loads(text_line)
        value_type = data_record.get("tipo")
        if value_type == "latencia":
            if summary is not None:
                raise ErrorGate("la corrida trae dos resúmenes de latencia")
            check_amounts("resumen", data_record, ("completas", "marcas_perdidas"))
            summary = data_record
        elif value_type == "etapa":
            keep(f"{data_record['desde']}->{data_record['hasta']}", data_record)
        elif value_type == TIP_TO_TIP:
            keep(TIP_TO_TIP, data_record)
    if summary is None or not stages:
        raise ErrorGate("la corrida no trae resumen de latencia ni etapas")
    return {"resumen": summary, "etapas": stages}


def read_files(routes: list[str]) -> list[Any]:
    run_instances = []
    for file_path in routes:
        try:
            run_instances.append(read_run(Path(file_path).read_text(encoding="utf-8")))
        except OSError as error:
            raise ErrorGate(f"no se pudo leer {file_path}: {error}") from error
    if not run_instances:
        raise ErrorGate("no se indicó ninguna corrida")
    return run_instances


def median_of_runs(run_instances: list[Any]) -> dict[Any, Any]:
    """cada cifra de cada etapa es la mediana entre corridas; las etapas son las de todas."""
    outcome = {}
    for object_name in dict.fromkeys(name for run in run_instances for name in run["etapas"]):
        present_items = [
            c["etapas"][object_name] for c in run_instances if object_name in c["etapas"]
        ]
        outcome[object_name] = {
            k: int(statistics.median(p[k] for p in present_items)) for k in PERCENTILES
        }
    return outcome


def limit(base_ns: float, margin: dict[str, Any]) -> float:
    """lo más que puede valer una cifra con su línea base: margen relativo más margen absoluto."""
    return base_ns * (1 + margin["relativo"]) + margin["absoluto_ns"]


def ms(nanos: int) -> str:
    """lo bajo un milisegundo se dice en microsegundos: ahí vive casi toda la ruta del lector."""
    if nanos < 1_000_000:
        return f"{nanos / 1000:.0f} µs"
    return f"{nanos / 1_000_000:.2f} ms"


# --- baseline: a minimal subset of TOML (tables, arrays of tables and simple values)


def parse_value(spoken_text: str) -> str | int | float:
    spoken_text = spoken_text.strip()
    if spoken_text.startswith('"') and spoken_text.endswith('"'):
        return spoken_text[1:-1]
    try:
        return int(spoken_text)
    except ValueError:
        return float(spoken_text)


def read_toml(spoken_text: str) -> dict[str, Any]:
    data = {"meta": {}, "etapa": []}
    current_item = None
    for raw_bytes in spoken_text.splitlines():
        text_line = raw_bytes.strip()
        if not text_line or text_line.startswith("#"):
            continue
        if text_line == "[meta]":
            current_item = data["meta"]
        elif text_line == "[[etapa]]":
            current_item = {}
            data["etapa"].append(current_item)
        elif "=" in text_line and current_item is not None:
            keycode, input_value = text_line.split("=", 1)
            current_item[keycode.strip()] = parse_value(input_value)
        else:
            raise ErrorGate(f"línea inválida en la línea base: {raw_bytes!r}")
    return data


def validate_margins(relative: float, absolute_ns: float, minimum: int) -> None:
    """un margen que no es un número finito deja pasar cualquier cifra."""
    values = (relative, absolute_ns, minimum)
    numbers = all(type(value) in (int, float) and math.isfinite(value) for value in values)
    if not numbers or relative < 0 or absolute_ns < 0 or minimum < 1:
        raise ErrorGate(
            "los márgenes tienen que ser finitos y no negativos, y el mínimo de causas positivo"
        )


def read_line_base(file_path: str | Path) -> dict[str, Any]:
    try:
        data = read_toml(Path(file_path).read_text(encoding="utf-8"))
    except OSError as error:
        raise ErrorGate(f"no se pudo leer la línea base {file_path}: {error}") from error
    meta = data["meta"]
    for keycode in ("margen_relativo", "margen_absoluto_ns", "causas_minimas"):
        if keycode not in meta:
            raise ErrorGate(f"a la línea base le falta meta.{keycode}")
    validate_margins(meta["margen_relativo"], meta["margen_absoluto_ns"], meta["causas_minimas"])
    if not data["etapa"]:
        raise ErrorGate("la línea base no tiene etapas")
    return data


# --- comparar


def validate_run(
    run_instances: list[Any], minimum_values: int, stages: list[Any] | dict[Any, Any]
) -> list[Any]:
    """una corrida con marcas perdidas, con pocas causas completas o sin una etapa no es
    confiable."""
    problems = []
    for number, run_instance in enumerate(run_instances, start=1):
        summary = run_instance["resumen"]
        if summary["marcas_perdidas"] > 0:
            problems.append(f"la corrida {number} perdió {summary['marcas_perdidas']} marcas")
        if summary["completas"] < minimum_values:
            problems.append(
                f"la corrida {number} tiene {summary['completas']} causas completas "
                f"y hacen falta {minimum_values}"
            )
        problems.extend(
            f"falta la etapa {stage} en la corrida {number}"
            for stage in stages
            if stage not in run_instance["etapas"]
        )
    return problems


def compare(run_instances: list[Any], line_base: dict[str, Any]) -> tuple[Any, int]:
    """devuelve (lineas de informe, cantidad de fallas)."""
    meta = line_base["meta"]
    margin = {"relativo": meta["margen_relativo"], "absoluto_ns": meta["margen_absoluto_ns"]}
    report = [f"corridas: {len(run_instances)}, cifras: mediana entre corridas"]
    stages = [base["nombre"] for base in line_base["etapa"]]
    issues = validate_run(run_instances, meta["causas_minimas"], stages)
    report.extend(f"falla: {problem}" for problem in issues)
    current_items = median_of_runs(run_instances)
    for base in line_base["etapa"]:
        object_name = base["nombre"]
        if object_name not in current_items:
            continue
        for percentile in MONITORED:
            measured = current_items[object_name][percentile]
            passes, line = report_percentile(percentile, base, measured, margin)
            report.append(line)
            if not passes:
                issues.append(f"{object_name} {percentile.removesuffix('_ns')}")
    return report, len(issues)


def report_percentile(
    percentile: str, base: dict[str, Any], current_item: float, margin: dict[str, Any]
) -> tuple[bool, str]:
    """si una cifra entra en el tope, y la línea del informe que lo dice."""
    upper_bound = limit(base[percentile], margin)
    accessible_label = percentile.removesuffix("_ns")
    digits = (
        f"{accessible_label} {ms(current_item)} contra {ms(base[percentile])} de la "
        f"línea, tope {ms(int(upper_bound))}"
    )
    passes = current_item <= upper_bound
    return passes, f"{'bien' if passes else 'falla'}: {base['nombre']}: {digits}"


# --- baseline and spread


def write_line(
    run_instances: list[Any],
    margin_relative: float,
    margin_absolute_ns: float,
    causes_minimum: int,
    details: str,
) -> str:
    medians = median_of_runs(run_instances)
    line_count = [
        (
            "# línea base de latencia del banco sintético (f01.031). la compuerta falla si el "
            "p95 o el p99"
        ),
        "# de una etapa pasan de la cifra de acá más el margen. se regenera con",
        "# `scripts/latency-benchmark.sh --escribir-linea` y se explica en",
        "# `docs/mediciones/2026-11-16-banco-sintetico.md`.",
        "",
        "[meta]",
        f'descripcion = "{details}"',
        f"corridas = {len(run_instances)}",
        f"margen_relativo = {margin_relative}",
        f"margen_absoluto_ns = {margin_absolute_ns}",
        f"causas_minimas = {causes_minimum}",
    ]
    for object_name, digits in medians.items():
        line_count += ["", "[[etapa]]", f'nombre = "{object_name}"']
        line_count += [f"{k} = {digits[k]}" for k in PERCENTILES]
    return "\n".join(line_count) + "\n"


def line_of(scenario: str, *figures: object) -> str:
    """la línea base con el escenario que se midió, que también dice la descripción por omisión."""
    line = write_line(*figures)
    return line.replace("\ncorridas = ", f'\nescenario = "{scenario}"\ncorridas = ', 1)


def dispersion(run_instances: list[Any]) -> list[Any]:
    """por etapa y percentil vigilado: mínimo, mediana, máximo y la separación relativa."""
    line_count = []
    for object_name in run_instances[0]["etapas"]:
        for percentile in MONITORED:
            input_values = [
                c["etapas"][object_name][percentile]
                for c in run_instances
                if object_name in c["etapas"]
            ]
            middle_value = statistics.median(input_values)
            separation = (
                (max(input_values) - min(input_values)) / middle_value if middle_value else 0.0
            )
            line_count.append(
                f"{object_name} {percentile.removesuffix('_ns')}: mínimo {ms(min(input_values))}, "
                f"mediana {ms(int(middle_value))}, máximo {ms(max(input_values))}, "
                f"separación {separation * 100:.0f} %, "
                f"desvío {ms(int(statistics.pstdev(input_values)))}"
            )
    return line_count


def read_arguments(call_arguments: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    orders = parser.add_subparsers(dest="order", required=True)
    comparing = orders.add_parser("comparar")
    comparing.add_argument("--linea-base", required=True, dest="line_base")
    writing_text = orders.add_parser("linea")
    writing_text.add_argument(
        "--margen-relativo", type=float, required=True, dest="margin_relative"
    )
    writing_text.add_argument(
        "--margen-absoluto-ns", type=int, required=True, dest="margin_absolute_ns"
    )
    writing_text.add_argument("--causas-minimas", type=int, required=True, dest="causes_minimum")
    writing_text.add_argument("--descripcion", dest="details")
    writing_text.add_argument(
        "--anterior", dest="previous", help="línea cuyas etapas tienen que seguir"
    )
    orders.add_parser("dispersion")
    for order in (comparing, writing_text):
        order.add_argument("--escenario", default=USUAL_SCENARIO, dest="scenario")
    for sub in orders.choices.values():
        sub.add_argument("run_instances", nargs="+", metavar="corridas")
    return parser.parse_args(call_arguments)


def execute(options: argparse.Namespace) -> int:
    run_instances = read_files(options.run_instances)
    if options.order == "dispersion":
        print("\n".join(dispersion(run_instances)))
        return 0
    if options.order == "linea":
        validate_margins(
            options.margin_relative, options.margin_absolute_ns, options.causes_minimum
        )
        stages = dict.fromkeys(stage for run in run_instances for stage in run["etapas"])
        if options.previous:
            stages |= dict.fromkeys(
                base["nombre"] for base in read_line_base(options.previous)["etapa"]
            )
        problems = validate_run(run_instances, options.causes_minimum, stages)
        if problems:
            print("\n".join(f"falla: {problem}" for problem in problems), file=sys.stderr)
            return 1
        print(
            line_of(
                options.scenario,
                run_instances,
                options.margin_relative,
                options.margin_absolute_ns,
                options.causes_minimum,
                options.details or f"banco sintético {options.scenario}",
            ),
            end="",
        )
        return 0
    line_base = read_line_base(options.line_base)
    measured = line_base["meta"].get("escenario", USUAL_SCENARIO)
    if measured != options.scenario:
        raise ErrorGate(
            f"la línea base es del escenario {measured} y las corridas, de {options.scenario}"
        )
    report, issues = compare(run_instances, line_base)
    print("\n".join(report))
    print(
        f"resultado: {issues} fallas" if issues else "resultado: la latencia está dentro del margen"
    )
    return 1 if issues else 0


def main(call_arguments: list[str]) -> int:
    try:
        return execute(read_arguments(call_arguments))
    except ErrorGate as error:
        print(f"error: {error}")
        return 2 if "leer" in str(error) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
