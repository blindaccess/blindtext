"""Checks two CSV files of evdev/uinput latency and sums up their samples."""

from __future__ import annotations

import csv
import io
import json
import sys
from dataclasses import dataclass
from pathlib import Path

from sample_statistics import summary_integers

HEADER = (
    "secuencia",
    "par",
    "fase",
    "recorrido",
    "codigo",
    "valor",
    "inicio_ns",
    "fin_ns",
    "delta_ns",
)
LIMIT_FILE = 1_048_576
MAX_U64 = 2**64 - 1
PAIRS_TOTALS = 520
PAIRS_WARMUP = 20
MAX_DELTA_NS = 2_000_000_000
CODES = (30, 48, 42)


@dataclass(frozen=True)
class Record:
    sequence_chain: int
    couple: int
    phase: str
    traversal: str
    source_code: int
    input_value: int
    start_ns: int
    end_ns: int
    delta_ns: int


def integer_u64(spoken_text: str) -> int:
    if (
        not isinstance(spoken_text, str)
        or not spoken_text.isascii()
        or not spoken_text.isdecimal()
        or len(spoken_text) > 20
    ):
        raise ValueError("invalid integer in the CSV")
    input_value = int(spoken_text)
    if input_value > MAX_U64:
        raise ValueError("integer of the CSV out of u64")
    return input_value


def analyze(spoken_text: str) -> tuple[Record, ...]:
    if len(spoken_text.encode("utf-8")) > LIMIT_FILE:
        raise ValueError("the CSV is too large")
    screen_reader = csv.DictReader(io.StringIO(spoken_text, newline=""), strict=True)
    if tuple(screen_reader.fieldnames or ()) != HEADER:
        raise ValueError("the header of the CSV is another")
    rows: list[Record] = []
    earlier_end = 0
    for item_index, row_entry in enumerate(screen_reader, start=1):
        if (
            None in row_entry
            or set(row_entry) != set(HEADER)
            or any(input_value is None for input_value in row_entry.values())
        ):
            raise ValueError("the fields of the CSV are others")
        registration = Record(
            sequence_chain=integer_u64(row_entry["secuencia"]),
            couple=integer_u64(row_entry["par"]),
            phase=row_entry["fase"],
            traversal=row_entry["recorrido"],
            source_code=integer_u64(row_entry["codigo"]),
            input_value=integer_u64(row_entry["valor"]),
            start_ns=integer_u64(row_entry["inicio_ns"]),
            end_ns=integer_u64(row_entry["fin_ns"]),
            delta_ns=integer_u64(row_entry["delta_ns"]),
        )
        validate_record(registration, item_index, earlier_end)
        rows.append(registration)
        earlier_end = registration.end_ns
    if len(rows) != 2080:
        raise ValueError("2080 complete rows are needed")
    return tuple(rows)


def validate_record(r: Record, sequence_chain: int, earlier_end: int) -> None:
    if r.sequence_chain != sequence_chain:
        raise ValueError("invalid or repeated sequence")
    pair_expected = (sequence_chain - 1) // 4 + 1
    if r.couple != pair_expected or not 1 <= r.couple <= PAIRS_TOTALS:
        raise ValueError("pair out of sequence or of range")
    if r.phase != ("calentamiento" if r.couple <= PAIRS_WARMUP else "medicion"):
        raise ValueError("invalid phase")
    source_code = CODES[(r.couple - 1) % len(CODES)]
    if r.source_code != source_code or r.input_value != (
        1 if (sequence_chain - 1) // 2 % 2 == 0 else 0
    ):
        raise ValueError("code or value out of the sequence")
    item_position = (sequence_chain - 1) % 4
    first_traversal = "directo" if r.couple % 2 else "reinyectado"
    traversal_expected = (
        first_traversal
        if item_position in (0, 2)
        else ("reinyectado" if first_traversal == "directo" else "directo")
    )
    if r.traversal != traversal_expected:
        raise ValueError("invalid order of the paths")
    if r.delta_ns == 0 or r.delta_ns > MAX_DELTA_NS:
        raise ValueError("delta out of the allowed interval")
    if r.end_ns <= r.start_ns or r.end_ns - r.start_ns != r.delta_ns:
        raise ValueError("times that contradict each other")
    if r.start_ns <= earlier_end:
        raise ValueError("intervals that overlap or are out of order")


def read_from(file_path: Path) -> tuple[Record, ...]:
    with file_path.open("rb") as file_item:
        data = file_item.read(LIMIT_FILE + 1)
    if len(data) > LIMIT_FILE:
        raise ValueError("the CSV file is too large")
    return analyze(data.decode("utf-8"))


def analyze_series(series: list[tuple[Record, ...]]) -> dict[str, object]:
    if len(series) != 2:
        raise ValueError("exactly two processes are needed")
    processed_items = []
    for item_index, records in enumerate(series, start=1):
        per_path = {
            file_path: summary_integers(
                [r.delta_ns for r in records if r.phase == "medicion" and r.traversal == file_path]
            )
            for file_path in ("directo", "reinyectado")
        }
        pairs = {
            (r.couple, r.input_value, r.traversal): r.delta_ns
            for r in records
            if r.phase == "medicion"
        }
        differences = [
            pairs[(couple, input_value, "reinyectado")] - pairs[(couple, input_value, "directo")]
            for couple in range(21, 521)
            for input_value in (1, 0)
        ]
        processed_items.append(
            {
                "proceso": item_index,
                "rutas": per_path,
                "diferencia_pareada_reinyectado_menos_directo_ns": summary_integers(differences),
            }
        )
    return {
        "unidad": "ns",
        "medicion": "from before queueing in uinput to the reading of the report of two events",
        "rutas": ("both measured in the same thread with Instant; they are not input_event marks"),
        "percentiles": "nearest rank, without interpolation",
        "interpretacion": (
            "comparison of software in the tested environment; it does not measure the latency "
            "of the hardware or of an application"
        ),
        "orden": "the alternate orders are observations and do not prove a cause",
        "series": processed_items,
    }


def main(call_arguments: list[str]) -> int:
    if len(call_arguments) != 2:
        raise ValueError("usage: reinjection_latency.py series-1.csv series-2.csv")
    first, second = map(Path, call_arguments)
    series = [read_from(first), read_from(second)]
    # one measurement given twice is not two processes
    if first.samefile(second) or series[0] == series[1]:
        raise ValueError("both series are the same measurement")
    outcome = analyze_series(series)
    print(json.dumps(outcome, ensure_ascii=False, indent=2, allow_nan=False))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main(sys.argv[1:]))
    except (OSError, UnicodeDecodeError, csv.Error, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(2)
