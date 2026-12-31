"""Compare paired warm and idle Piper benchmark recordings."""

import argparse
import csv
import json
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from hardware_profile import format_hardware_profile, is_identifier, read_hardware_metadata
from sample_statistics import percentile_range_nearest

BENCHMARK_FIELDS = [
    "perfil",
    "repeticion",
    "fonemas",
    "frecuencia_hz",
    "muestras",
    "primer_pcm_ns",
    "hueco_ns",
    "total_ns",
]
BENCHMARK_PROFILES = ("corto", "medio", "largo")
# The long one has three sentences: it is read, not navigated.
NAVIGATION_PROFILES = ("corto", "medio")
MAX_BENCHMARK_ROWS = 300
IDLE_SECONDS = 10
NANOSECONDS_PER_SECOND = 1_000_000_000


# Store a single observation from the existing Piper example.
@dataclass(frozen=True)
class Observation:
    profile: str
    repetition: int
    phonemes: int
    frequency_hz: int
    samples: int
    first_pcm_ns: int
    total_ns: int


# Accept only the expected warm or idle CSV layout and complete corpus.
def read_benchmark(path: Path, idle: bool) -> list[Any]:
    fields = BENCHMARK_FIELDS + (["reposo_ns"] if idle else [])
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.reader(stream, strict=True)
        if next(reader, None) != fields:
            raise ValueError(f"{path}: unexpected benchmark columns")
        observations = []
        for row in reader:
            if len(observations) == MAX_BENCHMARK_ROWS:
                raise ValueError(f"{path}: too many observations")
            observations.append(read_observation(row, idle))
    repetitions, remainder = divmod(len(observations), len(BENCHMARK_PROFILES))
    expected = [
        (profile, repetition)
        for repetition in range(1, repetitions + 1)
        for profile in BENCHMARK_PROFILES
    ]
    if not expected or remainder or [(o.profile, o.repetition) for o in observations] != expected:
        raise ValueError(f"{path}: incomplete or out-of-order profile series")
    return observations


# Reject invalid timestamps, sample counts and prematurely ended idle waits.
def read_observation(row: list[str], idle: bool) -> Observation:
    if len(row) != len(BENCHMARK_FIELDS) + idle:
        raise ValueError("invalid benchmark row width")
    profile, *values = row
    if not all(re.fullmatch(r"0|[1-9][0-9]{0,18}", value) for value in values):
        raise ValueError("invalid numeric measurement")
    repetition, phonemes, frequency_hz, samples, first_pcm_ns, gap_ns, total_ns, *wait = map(
        int, values
    )
    if not all((repetition, phonemes, frequency_hz, samples, first_pcm_ns, total_ns)):
        raise ValueError("invalid numeric measurement")
    if first_pcm_ns + gap_ns > total_ns or (
        idle and wait[0] < IDLE_SECONDS * NANOSECONDS_PER_SECOND
    ):
        raise ValueError("inconsistent benchmark time")
    return Observation(profile, repetition, phonemes, frequency_hz, samples, first_pcm_ns, total_ns)


# Preserve percentile order when converting positive nanoseconds to microseconds.
def first_pcm_p99(observations: list[Any]) -> int:
    return (percentile_range_nearest([o.first_pcm_ns for o in observations], 99) + 999) // 1000


# Compare all candidates on the same corpus and sample rate.
def measure_candidate(
    candidate: tuple[str, Path, Path], reference: list[tuple[Any, Any]] | None = None
) -> tuple[Any, dict[str, Any]]:
    candidate_id, warm_path, idle_path = candidate
    warm = read_benchmark(Path(warm_path), idle=False)
    idle = read_benchmark(Path(idle_path), idle=True)
    corpus = [(o.phonemes, o.frequency_hz) for o in warm]
    if corpus != [(o.phonemes, o.frequency_hz) for o in idle] or (
        reference is not None and corpus != reference
    ):
        raise ValueError(f"{candidate_id}: benchmark corpus or sample rate differs")
    frequency_hz = warm[0].frequency_hz
    if any(o.frequency_hz != frequency_hz for o in warm):
        raise ValueError(f"{candidate_id}: sample rate changed during the benchmark")
    observations = warm + idle
    audio_samples = sum(o.samples for o in observations)
    synthesis_ns = sum(o.total_ns for o in observations)
    rtf_numerator = synthesis_ns * frequency_hz * 1_000_000
    rtf_denominator = audio_samples * NANOSECONDS_PER_SECOND
    return corpus, {
        "id": candidate_id,
        "samples_per_state": len(warm),
        "warm_p99_us": first_pcm_p99(warm),
        "idle_p99_us": first_pcm_p99(idle),
        "combined_p99_us": first_pcm_p99(observations),
        "navigation_p99_us": first_pcm_p99(
            [o for o in observations if o.profile in NAVIGATION_PROFILES]
        ),
        "rtf_ppm": (rtf_numerator + rtf_denominator - 1) // rtf_denominator,
    }


# Apply D12 and preserve input order on a tie.
def choose_candidate(candidates: list[Any], max_rtf_ppm: int) -> str | None:
    eligible = (row for row in candidates if row["rtf_ppm"] <= max_rtf_ppm)
    winner = min(eligible, key=lambda row: row["combined_p99_us"], default=None)
    return None if winner is None else winner["id"]


# Retain the measurements even if no candidate qualifies for installation.
def publish_comparison(args: argparse.Namespace, report: dict[str, Any]) -> None:
    comparison = json.dumps(report, indent=2)
    if args.profile_metadata is None:
        output = comparison
    elif report["winner"] is None:
        read_hardware_metadata(args.profile_metadata, report["candidates"])
        output = None
    else:
        output = format_hardware_profile(args.profile_metadata, report)
    if args.report is not None:
        with args.report.open("x", encoding="utf-8") as stream:
            stream.write(comparison + "\n")
    if output is not None:
        print(output)


# Print the measured fields for a hardware profile without installing it.
def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--max-rtf-ppm", type=int, required=True)
    parser.add_argument(
        "--candidate",
        nargs=3,
        action="append",
        required=True,
        metavar=("ID", "WARM_CSV", "IDLE_CSV"),
    )
    parser.add_argument(
        "--profile-metadata",
        type=Path,
        help="print version-one TOML using identities from this TOML file",
    )
    parser.add_argument(
        "--repetitions",
        type=int,
        help="require exactly this many repetitions of the complete corpus",
    )
    parser.add_argument("--report", type=Path, help="save the comparison as a new JSON file")
    args = parser.parse_args()
    if not 0 < args.max_rtf_ppm < 1_000_000:
        parser.error("--max-rtf-ppm must be between 1 and 999999")
    if args.repetitions is not None and not 1 <= args.repetitions <= 100:
        parser.error("--repetitions must be between 1 and 100")
    ids = [candidate[0] for candidate in args.candidate]
    if len(ids) > 64 or len(ids) != len(set(ids)) or not all(map(is_identifier, ids)):
        parser.error("Expected up to 64 distinct candidate IDs")
    candidates = []
    reference = None
    try:
        for candidate in args.candidate:
            reference, measured = measure_candidate(candidate, reference)
            if args.repetitions is not None and measured["samples_per_state"] != (
                args.repetitions * len(BENCHMARK_PROFILES)
            ):
                raise ValueError(f"{candidate[0]}: unexpected number of repetitions")
            candidates.append(measured)
    except (ValueError, OSError, csv.Error) as error:
        parser.error(str(error))
    winner = choose_candidate(candidates, args.max_rtf_ppm)
    report = {
        "idle_seconds": IDLE_SECONDS,
        "max_rtf_ppm": args.max_rtf_ppm,
        "candidates": candidates,
        "winner": winner,
    }
    try:
        publish_comparison(args, report)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    return int(winner is None)


if __name__ == "__main__":
    raise SystemExit(main())
