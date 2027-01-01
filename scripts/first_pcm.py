"""Independent check of the CSV of the first PCM, with nearest-rank percentiles."""

from __future__ import annotations

import csv
import io
import json
import sys
from dataclasses import asdict, dataclass
from pathlib import Path

from sample_statistics import percentile_range_nearest

HEADER = (
    "secuencia",
    "fase",
    "inicio_ns",
    "primer_pcm_ns",
    "delta_ns",
    "frecuencia_hz",
    "sintetizadas",
    "aceptadas",
    "copiadas",
)
# CSV column of the measurement mapped to its record field.
FIELDS = dict(
    zip(
        HEADER,
        (
            "sequence_chain",
            "phase",
            "start_ns",
            "first_pcm_ns",
            "delta_ns",
            "frequency_hz",
            "synthesized",
            "accepted_items",
            "copied_items",
        ),
    )
)


@dataclass(frozen=True)
class Record:
    sequence_chain: int
    phase: str
    start_ns: int
    first_pcm_ns: int
    delta_ns: int
    frequency_hz: int
    synthesized: int
    accepted_items: int
    copied_items: int


@dataclass(frozen=True)
class Summary:
    measurements: int
    frequency_hz: int
    initial_ns: int
    minimum_ns: int
    average_ns: float
    p50_ns: int
    p90_ns: int
    p95_ns: int
    p99_ns: int
    maximum_ns: int


def integer(spoken_text: str) -> int:
    if (
        not isinstance(spoken_text, str)
        or not spoken_text.isascii()
        or not spoken_text.isdecimal()
        or len(spoken_text) > 20
    ):
        raise ValueError("invalid integer in the CSV")
    number = int(spoken_text)
    if number > 2**64 - 1:
        raise ValueError("integer of the CSV out of u64")
    return number


def analyze_preparation(stderr: str) -> int:
    indicator = "BT_PREPARACION_NS="
    if stderr.count(indicator) != 1:
        raise ValueError("exactly one BT_PREPARACION_NS record is needed")
    line_count = [text_line for text_line in stderr.splitlines() if indicator in text_line]
    if len(line_count) != 1 or not line_count[0].startswith(indicator):
        raise ValueError("malformed BT_PREPARACION_NS record")
    return integer(line_count[0][len(indicator) :])


def analyze(spoken_text: str) -> tuple[Record, ...]:
    if len(spoken_text.encode()) > 65536:
        raise ValueError("the CSV is too large")
    screen_reader = csv.DictReader(io.StringIO(spoken_text), strict=True)
    if tuple(screen_reader.fieldnames or ()) != HEADER:
        raise ValueError("the header of the CSV is another")
    records = []
    for row_entry in screen_reader:
        if set(row_entry) != set(HEADER):
            raise ValueError("the fields of the CSV are others")
        input_values = {FIELDS[k]: integer(row_entry[k]) for k in HEADER if k != "fase"}
        r = Record(phase=row_entry["fase"], **input_values)
        validate_value(r, len(records) + 1, records[-1] if records else None)
        records.append(r)
    if len(records) != 25:
        raise ValueError("25 complete requests are needed")
    return tuple(records)


def validate_value(r: Record, expected_item: int, previous: Record | None) -> None:
    phase = (
        "inicial" if expected_item == 1 else "calentamiento" if expected_item <= 5 else "medicion"
    )
    if r.sequence_chain != expected_item or r.phase != phase:
        raise ValueError("invalid sequence or phase")
    if not 0 < r.delta_ns <= 15_000_000_000 or r.first_pcm_ns - r.start_ns != r.delta_ns:
        raise ValueError("invalid time or clocks that contradict each other")
    if not 8000 <= r.frequency_hz <= 192000:
        raise ValueError("invalid rate")
    if not 0 < r.synthesized == r.accepted_items == r.copied_items:
        raise ValueError("incomplete PCM")
    if previous and (
        r.start_ns <= previous.first_pcm_ns or r.frequency_hz != previous.frequency_hz
    ):
        raise ValueError("the requests overlap or the rate changes")


def summarize(records: tuple[Record, ...]) -> Summary:
    data = sorted(r.delta_ns for r in records if r.phase == "medicion")
    if len(data) != 20:
        raise ValueError("there are missing measurements")

    return Summary(
        len(data),
        records[0].frequency_hz,
        records[0].delta_ns,
        data[0],
        sum(data) / len(data),
        *(percentile_range_nearest(data, p) for p in (50, 90, 95, 99)),
        data[-1],
    )


def read_from(file_path: Path) -> tuple[Record, ...]:
    with file_path.open("rb") as file_item:
        data = file_item.read(65537)
    if len(data) > 65536:
        raise ValueError("the CSV file is too large")
    return analyze(data.decode("utf-8"))


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit("usage: first_pcm.py series-1.csv series-2.csv")
    series = [read_from(Path(p)) for p in sys.argv[1:]]
    if series[0][0].frequency_hz != series[1][0].frequency_hz:
        raise ValueError("the rates of the series are different")
    outcome = {
        "unidad": "ns",
        "fin": "seen in the callback before queue_buffer",
        "percentiles": "nearest rank, without interpolation",
        "series": [asdict(summarize(r)) for r in series],
    }
    print(json.dumps(outcome, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
