#!/usr/bin/env python3
"""Compara tres CSV de costo_normalizacion con la línea base de normalización."""

from __future__ import annotations

import argparse
import csv
import hashlib
import statistics
import sys
import tomllib
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path

from sample_statistics import percentile_range_nearest

ROOT = Path(__file__).resolve().parents[1]
LINE_BASE = ROOT / "docs/mediciones/linea-base-normalizacion.toml"
HEADER = [
    "tipo",
    "ronda",
    "posicion",
    "caso",
    "nombre",
    "entrada",
    "opciones",
    "ns",
    "bytes",
    "fnv1a64",
]
PROCESSES = 3
ROUNDS = 1000
CASES_HISTORICAL = 3
CASES_ADDITIONAL = 2
LIMIT_E4_NS = 200_000
MAXIMUM_U64 = (1 << 64) - 1
Rows = Iterator[tuple[int, list[str]]]


class DataInvalid(Exception):
    """La corrida o la línea base incumplen el contrato."""


def fingerprint_output(output_result: str) -> tuple[str, str]:
    data = output_result.encode("utf-8")
    input_value = 14_695_981_039_346_656_037
    for byte in data:
        input_value = ((input_value ^ byte) * 1_099_511_628_211) & MAXIMUM_U64
    return str(len(data)), str(input_value)


@dataclass(frozen=True)
class Case:
    object_name: str
    input_entry: str
    options: str
    output_result: str
    p95_ns: int | None
    p99_ns: int | None


@dataclass(frozen=True)
class LineBase:
    margin_ns: int
    cases: tuple[Case, ...]


@dataclass(frozen=True)
class Percentiles:
    p50_ns: int
    p95_ns: int
    p99_ns: int


@dataclass(frozen=True)
class Run:
    file_path: Path
    signature: str
    first_time_ns: int
    control: Percentiles
    cases: tuple[Percentiles, ...]


def integer_configuration(data: dict, data_field: str, desde: int, hasta: int) -> int:
    input_value = data.get(data_field)
    if type(input_value) is not int or not desde <= input_value <= hasta:
        raise DataInvalid(f"{data_field} debe ser un entero entre {desde} y {hasta}")
    return input_value


def text_configuration(data: dict, data_field: str) -> str:
    spoken_text = data.get(data_field)
    if not isinstance(spoken_text, str) or not spoken_text.strip():
        raise DataInvalid(f"{data_field} debe contener texto")
    return spoken_text


def read_case(data: object, historic: bool) -> Case:
    if not isinstance(data, dict):
        raise DataInvalid("cada caso debe ser una tabla")
    p95 = p99 = None
    if historic or "p95_ns" in data or "p99_ns" in data:
        p95 = integer_configuration(data, "p95_ns", 1, LIMIT_E4_NS)
        p99 = integer_configuration(data, "p99_ns", p95, LIMIT_E4_NS)
    return Case(
        text_configuration(data, "nombre"),
        text_configuration(data, "entrada"),
        text_configuration(data, "opciones"),
        text_configuration(data, "salida"),
        p95,
        p99,
    )


def read_cases(data: dict, data_field: str, quantity: int, historic: bool) -> tuple[Case, ...]:
    rows = data.get(data_field)
    if not isinstance(rows, list) or len(rows) != quantity:
        raise DataInvalid(f"se requieren {quantity} tablas de {data_field}")
    return tuple(read_case(row_entry, historic) for row_entry in rows)


def read_line_base(file_path: Path, widened: bool = False) -> LineBase:
    try:
        with file_path.open("rb") as file_item:
            data = tomllib.load(file_item)
        integer_configuration(data, "version", 1, 1)
        margin = integer_configuration(data, "margen_ns", 0, LIMIT_E4_NS)
        cases = read_cases(data, "caso", CASES_HISTORICAL, historic=True)
        if widened:
            cases += read_cases(data, "caso_ampliado", CASES_ADDITIONAL, historic=False)
        if len({use_case.object_name for use_case in cases}) != len(cases):
            raise DataInvalid("hay nombres de caso repetidos")
        return LineBase(margin, cases)
    except (tomllib.TOMLDecodeError, UnicodeError, DataInvalid) as error:
        raise DataInvalid(f"{file_path}: {error}") from error


def next_row(rows: Rows, value_type: str) -> tuple[int, list[str]]:
    item = next(rows, None)
    if item is None:
        raise DataInvalid(f"faltan filas de {value_type}")
    number, data_fields = item
    if len(data_fields) != len(HEADER):
        raise DataInvalid(f"registro {number}: se esperan {len(HEADER)} columnas")
    return number, data_fields


def require_row(rows: Rows, anticipated: list[str]) -> None:
    number, row_entry = next_row(rows, anticipated[0])
    if row_entry != anticipated:
        raise DataInvalid(f"registro {number}: {anticipated[0]} o identidad de caso incorrecta")


def verify_corpus(rows: Rows, cases: tuple[Case, ...]) -> tuple[tuple[str, str], ...]:
    require_row(rows, HEADER)
    for item_index, use_case in enumerate(cases):
        require_row(
            rows,
            [
                "configuracion",
                "",
                "",
                str(item_index),
                use_case.object_name,
                use_case.input_entry,
                use_case.options,
                "",
                "",
                "",
            ],
        )
    fingerprints = tuple(fingerprint_output(use_case.output_result) for use_case in cases)
    for item_index, (use_case, fingerprint) in enumerate(zip(cases, fingerprints, strict=True)):
        require_row(
            rows,
            [
                "resultado",
                "",
                "",
                str(item_index),
                "",
                use_case.output_result,
                "",
                "",
                *fingerprint,
            ],
        )
    return fingerprints


def read_ns(rows: Rows, name_prefix: list[str], fingerprint: tuple[str, str]) -> int:
    number, row_entry = next_row(rows, name_prefix[0])
    if row_entry[:7] != name_prefix or tuple(row_entry[8:]) != fingerprint:
        raise DataInvalid(f"registro {number}: {name_prefix[0]}, posición o huella incorrecta")
    spoken_text = row_entry[7]
    if len(spoken_text) > 20 or not spoken_text.isascii() or not spoken_text.isdecimal():
        raise DataInvalid(f"registro {number}: duración en ns inválida")
    duration = int(spoken_text)
    if duration > MAXIMUM_U64:
        raise DataInvalid(f"registro {number}: duración en ns fuera de rango")
    return duration


def read_control(rows: Rows) -> list[int]:
    return [
        read_ns(
            rows,
            [
                "control_intervalo_vacio",
                str(processing_round),
                str(processing_round),
                "",
                "",
                "",
                "",
            ],
            ("0", "0"),
        )
        for processing_round in range(ROUNDS)
    ]


def read_hot(rows: Rows, fingerprints: tuple[tuple[str, str], ...]) -> list[list[int]]:
    quantity = len(fingerprints)
    samples: list[list[int]] = [[] for _ in fingerprints]
    for processing_round in range(ROUNDS):
        for item_position in range(quantity):
            # Reproduces the rotation of the historical example: 0, 1, 2; 2, 0, 1; 1, 2, 0.
            item_index = (item_position - processing_round) % quantity
            name_prefix = [
                "caliente",
                str(processing_round),
                str(item_position),
                str(item_index),
                "",
                "",
                "",
            ]
            samples[item_index].append(read_ns(rows, name_prefix, fingerprints[item_index]))
    extra = next(rows, None)
    if extra is not None:
        raise DataInvalid(f"registro {extra[0]}: hay filas después de la última ronda")
    return samples


def summarize(samples: list[int]) -> Percentiles:
    return Percentiles(
        percentile_range_nearest(samples, 50),
        percentile_range_nearest(samples, 95),
        percentile_range_nearest(samples, 99),
    )


def signature_hot(samples: list[list[int]]) -> str:
    signature = hashlib.sha256()
    for use_case in samples:
        for duration in use_case:
            signature.update(duration.to_bytes(8, byteorder="big"))
    return signature.hexdigest()


def read_run(file_path: Path, cases: tuple[Case, ...]) -> Run:
    try:
        with file_path.open(encoding="utf-8", newline="") as file_item:
            rows = enumerate(csv.reader(file_item, strict=True), start=1)
            fingerprints = verify_corpus(rows, cases)
            startup_state = ["primera_proceso", "", "", "0", cases[0].object_name, "", ""]
            first_entry = read_ns(rows, startup_state, fingerprints[0])
            control = read_control(rows)
            hot = read_hot(rows, fingerprints)
    except (csv.Error, UnicodeError, DataInvalid) as error:
        raise DataInvalid(f"{file_path}: {error}") from error
    return Run(
        file_path, signature_hot(hot), first_entry, summarize(control), tuple(map(summarize, hot))
    )


def read_runs(routes: list[Path], line_base: LineBase) -> list[Run]:
    if len(routes) != PROCESSES:
        raise DataInvalid(f"se requieren exactamente {PROCESSES} corridas")
    run_instances = []
    preceding = {}
    for file_path in routes:
        run_instance = read_run(file_path, line_base.cases)
        if run_instance.signature in preceding:
            another_item = preceding[run_instance.signature]
            raise DataInvalid(f"{file_path}: muestras calientes duplicadas de {another_item}")
        preceding[run_instance.signature] = file_path
        run_instances.append(run_instance)
    return run_instances


def inform_percentile(
    object_name: str, input_values: list[int], base: int | None, margin: int, only_e4: bool
) -> tuple[str, bool]:
    middle_value = statistics.median(input_values)
    upper_bound = None if base is None else base + margin
    detail = (
        f"{object_name}: mediana {middle_value} ns, procesos "
        f"{', '.join(map(str, input_values))} ns, "
        f"tope E4 {LIMIT_E4_NS} ns"
    )
    if upper_bound is None:
        detail += ", sin referencia histórica"
    else:
        detail += f", base {base} ns, tope histórico {upper_bound} ns"
    if middle_value > LIMIT_E4_NS:
        return f"falla: {detail}. Supera el tope E4", False
    if upper_bound is not None and middle_value > upper_bound:
        if only_e4:
            return f"aviso: {detail}. Supera el tope histórico provisional", True
        return f"falla: {detail}. Supera el tope histórico", False
    return f"bien: {detail}", True


def inform_case(
    item_index: int, use_case: Case, run_instances: list[Run], margin: int, only_e4: bool
) -> list[tuple[str, bool]]:
    summary_statistics = [run_instance.cases[item_index] for run_instance in run_instances]
    values_p95 = [metric.p95_ns for metric in summary_statistics]
    values_p99 = [metric.p99_ns for metric in summary_statistics]
    return [
        inform_percentile(
            f"{use_case.object_name}, p95", values_p95, use_case.p95_ns, margin, only_e4
        ),
        inform_percentile(
            f"{use_case.object_name}, p99", values_p99, use_case.p99_ns, margin, only_e4
        ),
    ]


def inform_run(number: int, run_instance: Run) -> str:
    control = run_instance.control
    return (
        f"Proceso {number}, {run_instance.file_path.name}: primera llamada "
        f"{run_instance.first_time_ns} ns. "
        f"Control vacío sin restar: p50 {control.p50_ns} ns, p95 {control.p95_ns} ns, "
        f"p99 {control.p99_ns} ns."
    )


def compare(run_instances: list[Run], base: LineBase, only_e4: bool = False) -> int:
    results = [
        text_line
        for item_index, use_case in enumerate(base.cases)
        for text_line in inform_case(item_index, use_case, run_instances, base.margin_ns, only_e4)
    ]
    issues = sum(not approved for _, approved in results)
    if issues:
        print(f"Normalización: falló en {issues} percentiles.")
    elif only_e4:
        print("Normalización: todos los percentiles están dentro del presupuesto E4.")
    else:
        print("Normalización: todos los percentiles están dentro de los topes.")
    print(f"{PROCESSES} procesos, {ROUNDS} muestras calientes por frase y por proceso.")
    for number, run_instance in enumerate(run_instances, start=1):
        print(inform_run(number, run_instance))
    for detail, _ in results:
        print(detail)
    return 1 if issues else 0


def main(call_arguments: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    orders = parser.add_subparsers(dest="order", required=True)
    reader_command = orders.add_parser("comparar")
    reader_command.add_argument("--linea-base", type=Path, default=LINE_BASE, dest="line_base")
    reader_command.add_argument(
        "--extended", action="store_true", help="acepta CSV de cinco frases", dest="widened"
    )
    reader_command.add_argument(
        "--solo-e4",
        action="store_true",
        help="informa desvíos históricos sin fallar",
        dest="only_e4",
    )
    reader_command.add_argument("run_instances", type=Path, nargs="+", metavar="corridas")
    options = parser.parse_args(call_arguments)
    try:
        line_base = read_line_base(options.line_base, options.widened)
        run_instances = read_runs(options.run_instances, line_base)
        return compare(run_instances, line_base, options.only_e4)
    except DataInvalid as error:
        print(f"Normalización: datos inválidos. {error}", file=sys.stderr)
        return 1
    except OSError as error:
        print(f"Normalización: falta acceso a un archivo. {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
