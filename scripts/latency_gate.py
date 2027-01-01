#!/usr/bin/env python3
"""Latency gate (f01.031): compares the runs of the synthetic benchmark with the baseline.

A run is the output of `blindtext diagnostico latencia --json`, with a JSON line for each piece of
data. The baseline is `docs/mediciones/linea-base.toml`. With several runs, each figure is their
median: that lowers the noise of the measurement and hides no regression.

usage:
  latency_gate.py comparar --linea-base TOML RUN...  fails if the p95 or p99 of a stage
                                                          goes over the baseline plus the margin
  latency_gate.py linea --margen-relativo R --margen-absoluto-ns N --causas-minimas C RUN...
                                                          writes a baseline (toml)
  latency_gate.py dispersion RUN...                     spread of p95 and p99 by stage

Exit codes: 0 all good, 1 a stage got worse than the margin or a run is not usable, 2 a file is
missing or the usage is wrong.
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
    """A run or the baseline cannot be compared."""


def check_amounts(name: str, record: dict[str, Any], fields: tuple[str, ...]) -> None:
    """Each field is an integer that is not below zero. True or false is not a quantity."""
    for field in fields:
        if type(record.get(field)) is not int or record[field] < 0:
            raise ErrorGate(f"{name}: {field} is not a quantity: {record.get(field)!r}")


def read_percentiles(name: str, record: dict[str, Any]) -> dict[str, int]:
    """The figures of a stage, which go from lowest to highest."""
    check_amounts(name, record, PERCENTILES)
    figures = [record[k] for k in PERCENTILES]
    if figures != sorted(figures):
        raise ErrorGate(f"{name}: the percentiles do not go from lowest to highest: {figures}")
    return dict(zip(PERCENTILES, figures, strict=True))


def read_run(spoken_text: str) -> dict[str, Any]:
    """Takes the summary and the figures of each stage from the JSON of `diagnostico latencia`."""
    summary = None
    stages = {}

    def keep(object_name: str, data_record: dict[str, Any]) -> None:
        if object_name in stages:
            raise ErrorGate(f"the run has twice {object_name}")
        stages[object_name] = read_percentiles(object_name, data_record)

    for text_line in spoken_text.splitlines():
        text_line = text_line.strip()
        if not text_line.startswith("{"):
            continue
        data_record = json.loads(text_line)
        value_type = data_record.get("tipo")
        if value_type == "latencia":
            if summary is not None:
                raise ErrorGate("the run has the summary of latency twice")
            check_amounts("resumen", data_record, ("completas", "marcas_perdidas"))
            summary = data_record
        elif value_type == "etapa":
            keep(f"{data_record['desde']}->{data_record['hasta']}", data_record)
        elif value_type == TIP_TO_TIP:
            keep(TIP_TO_TIP, data_record)
    if summary is None or not stages:
        raise ErrorGate("the run has no summary of latency and no stages")
    return {"resumen": summary, "etapas": stages}


def read_files(routes: list[str]) -> list[Any]:
    run_instances = []
    for file_path in routes:
        try:
            run_instances.append(read_run(Path(file_path).read_text(encoding="utf-8")))
        except OSError as error:
            raise ErrorGate(f"could not read {file_path}: {error}") from error
    if not run_instances:
        raise ErrorGate("no run was given")
    return run_instances


def median_of_runs(run_instances: list[Any]) -> dict[Any, Any]:
    """Each figure of each stage is the median of the runs. The stages are those of all of them."""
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
    """The most that a figure can be for its baseline: relative margin plus absolute margin."""
    return base_ns * (1 + margin["relativo"]) + margin["absoluto_ns"]


def ms(nanos: int) -> str:
    """Under a millisecond it is told in microseconds: most of the path of the reader is there."""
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
            raise ErrorGate(f"invalid line in the baseline: {raw_bytes!r}")
    return data


def validate_margins(relative: float, absolute_ns: float, minimum: int) -> None:
    """A margin that is not a finite number lets any figure pass."""
    values = (relative, absolute_ns, minimum)
    numbers = all(type(value) in (int, float) and math.isfinite(value) for value in values)
    if not numbers or relative < 0 or absolute_ns < 0 or minimum < 1:
        raise ErrorGate(
            "the margins have to be finite and not negative, and the minimum of causes positive"
        )


def read_line_base(file_path: str | Path) -> dict[str, Any]:
    try:
        data = read_toml(Path(file_path).read_text(encoding="utf-8"))
    except OSError as error:
        raise ErrorGate(f"could not read the baseline {file_path}: {error}") from error
    meta = data["meta"]
    for keycode in ("margen_relativo", "margen_absoluto_ns", "causas_minimas"):
        if keycode not in meta:
            raise ErrorGate(f"the baseline has no meta.{keycode}")
    validate_margins(meta["margen_relativo"], meta["margen_absoluto_ns"], meta["causas_minimas"])
    if not data["etapa"]:
        raise ErrorGate("the baseline has no stages")
    return data


# --- comparar


def validate_run(
    run_instances: list[Any], minimum_values: int, stages: list[Any] | dict[Any, Any]
) -> list[Any]:
    """A run with lost marks, with few complete causes or without a stage cannot be
    trusted."""
    problems = []
    for number, run_instance in enumerate(run_instances, start=1):
        summary = run_instance["resumen"]
        if summary["marcas_perdidas"] > 0:
            problems.append(f"run {number} lost {summary['marcas_perdidas']} marks")
        if summary["completas"] < minimum_values:
            problems.append(
                f"run {number} has {summary['completas']} complete causes "
                f"and needs {minimum_values}"
            )
        problems.extend(
            f"stage {stage} is missing in run {number}"
            for stage in stages
            if stage not in run_instance["etapas"]
        )
    return problems


def compare(run_instances: list[Any], line_base: dict[str, Any]) -> tuple[Any, int]:
    """Gives back the lines of the report and the number of failures."""
    meta = line_base["meta"]
    margin = {"relativo": meta["margen_relativo"], "absoluto_ns": meta["margen_absoluto_ns"]}
    report = [f"runs: {len(run_instances)}, figures: median of the runs"]
    stages = [base["nombre"] for base in line_base["etapa"]]
    issues = validate_run(run_instances, meta["causas_minimas"], stages)
    report.extend(f"failure: {problem}" for problem in issues)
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
    """Tells if a figure is within its limit, and the line of the report that says it."""
    upper_bound = limit(base[percentile], margin)
    accessible_label = percentile.removesuffix("_ns")
    digits = (
        f"{accessible_label} {ms(current_item)} against {ms(base[percentile])} of the "
        f"baseline, limit {ms(int(upper_bound))}"
    )
    passes = current_item <= upper_bound
    return passes, f"{'good' if passes else 'failure'}: {base['nombre']}: {digits}"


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
            "# Latency baseline of the synthetic benchmark (f01.031). The gate fails if the "
            "p95 or the p99"
        ),
        "# of a stage goes over the figure here plus the margin. It is generated again with",
        "# `scripts/latency-benchmark.sh --escribir-linea` and explained in",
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
    """The baseline with the scenario that was measured, which the default description also says."""
    line = write_line(*figures)
    return line.replace("\ncorridas = ", f'\nescenario = "{scenario}"\ncorridas = ', 1)


def dispersion(run_instances: list[Any]) -> list[Any]:
    """Lowest, median, highest and relative spread of each stage and watched percentile."""
    stages = dict.fromkeys(name for run in run_instances for name in run["etapas"])
    for number, run in enumerate(run_instances, start=1):
        # a stage that a run lacks, or marks that it lost, would make a smaller spread
        missing = [name for name in stages if name not in run["etapas"]]
        if missing:
            raise ErrorGate(f"run {number} is missing {', '.join(missing)}")
        if lost := run["resumen"]["marcas_perdidas"]:
            raise ErrorGate(f"run {number} lost {lost} marks")
    line_count = []
    for object_name in stages:
        for percentile in MONITORED:
            input_values = [run["etapas"][object_name][percentile] for run in run_instances]
            middle_value = statistics.median(input_values)
            separation = (
                (max(input_values) - min(input_values)) / middle_value if middle_value else 0.0
            )
            line_count.append(
                f"{object_name} {percentile.removesuffix('_ns')}: lowest {ms(min(input_values))}, "
                f"median {ms(int(middle_value))}, highest {ms(max(input_values))}, "
                f"spread {separation * 100:.0f} %, "
                f"deviation {ms(int(statistics.pstdev(input_values)))}"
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
        "--anterior", dest="previous", help="baseline whose stages have to stay"
    )
    orders.add_parser("dispersion")
    for order in (comparing, writing_text):
        order.add_argument("--escenario", default=USUAL_SCENARIO, dest="scenario")
    for sub in orders.choices.values():
        sub.add_argument("run_instances", nargs="+", metavar="runs")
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
            print("\n".join(f"failure: {problem}" for problem in problems), file=sys.stderr)
            return 1
        print(
            line_of(
                options.scenario,
                run_instances,
                options.margin_relative,
                options.margin_absolute_ns,
                options.causes_minimum,
                options.details or f"synthetic benchmark {options.scenario}",
            ),
            end="",
        )
        return 0
    line_base = read_line_base(options.line_base)
    measured = line_base["meta"].get("escenario", USUAL_SCENARIO)
    if measured != options.scenario:
        raise ErrorGate(
            f"the baseline is of scenario {measured} and the runs are of {options.scenario}"
        )
    report, issues = compare(run_instances, line_base)
    print("\n".join(report))
    print(f"result: {issues} failures" if issues else "result: the latency is within the margin")
    return 1 if issues else 0


def main(call_arguments: list[str]) -> int:
    try:
        return execute(read_arguments(call_arguments))
    except ErrorGate as error:
        print(f"error: {error}")
        return 2 if "could not read" in str(error) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
