"""Verify the published benchmark input and output formats."""

import csv
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("summarize-piper-benchmark.py")
FIELDS = [
    "perfil",
    "repeticion",
    "fonemas",
    "frecuencia_hz",
    "muestras",
    "primer_pcm_ns",
    "hueco_ns",
    "total_ns",
]


# Write the same three-profile corpus as the Piper example.
def write_series(path: Path, typical: int, outlier: int, **changes: int | None) -> None:
    values = {"total": 333_333_333, "idle_ns": None, "phonemes": 1} | changes
    idle_ns = values["idle_ns"]
    with path.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream)
        idle_field = [] if idle_ns is None else ["reposo_ns"]
        writer.writerow(FIELDS + idle_field)
        delay = [] if idle_ns is None else [idle_ns]
        for repetition in range(1, 21):
            for profile in ("corto", "medio", "largo"):
                first_pcm_ns = outlier if (repetition, profile) == (20, "largo") else typical
                row = [profile, repetition, values["phonemes"], 1000, 1000, first_pcm_ns, 0]
                writer.writerow([*row, values["total"], *delay])


# Exercise the CLI using disposable synthetic recordings.
class BenchmarkSummaryTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.warm = self.directory / "warm.csv"
        self.idle = self.directory / "idle.csv"
        write_series(self.warm, 10_000, 30_000)
        write_series(self.idle, 20_000, 40_000, idle_ns=10_000_000_000)

    # Pass candidate records in CLI order without invoking a shell.
    def summarize(
        self, max_rtf_ppm: int, *candidates: tuple[object, ...], metadata: Path | None = None
    ) -> subprocess.CompletedProcess[str]:
        args = [sys.executable, "-B", str(SCRIPT), "--max-rtf-ppm", str(max_rtf_ppm)]
        if metadata is not None:
            args.extend(["--profile-metadata", str(metadata)])
        for candidate in candidates:
            args.extend(["--candidate", *map(str, candidate)])
        return subprocess.run(args, capture_output=True, text=True, check=False)

    # Distinguish the pooled percentile from an average of the two percentiles.
    def test_pooled_percentile_and_rounded_rtf(self) -> None:
        result = self.summarize(333_334, ("cpu", self.warm, self.idle))
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(result.stdout)
        self.assertEqual(report["winner"], "cpu")
        self.assertEqual(
            report["candidates"],
            [
                {
                    "id": "cpu",
                    "samples_per_state": 60,
                    "warm_p99_us": 30,
                    "idle_p99_us": 40,
                    "combined_p99_us": 30,
                    "navigation_p99_us": 20,
                    "rtf_ppm": 333_334,
                }
            ],
        )

    # Keep the first eligible entry when a faster candidate fails the RTF limit.
    def test_excludes_slow_candidates_and_preserves_ties(self) -> None:
        slow_warm = self.directory / "slow-warm.csv"
        slow_idle = self.directory / "slow-idle.csv"
        write_series(slow_warm, 1_000, 1_000, total=1_000_000_000)
        write_series(slow_idle, 1_000, 1_000, total=1_000_000_000, idle_ns=10_000_000_000)
        result = self.summarize(
            800_000,
            ("slow", slow_warm, slow_idle),
            ("first", self.warm, self.idle),
            ("next", self.warm, self.idle),
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["winner"], "first")

    # Return an explicit failure when no candidate can keep up.
    def test_no_eligible_device(self) -> None:
        result = self.summarize(333_333, ("cpu", self.warm, self.idle))
        self.assertEqual(result.returncode, 1)
        self.assertIsNone(json.loads(result.stdout)["winner"])

    # Complete the profile with driver and runtime identities supplied separately.
    def test_writes_version_one_profile(self) -> None:
        metadata = self.directory / "metadata.toml"
        metadata.write_text(
            'voice = "voice-a"\nmodel = "model-a"\nmachine = "machine-a"\nbenchmark = "piper-a"\n'
            '[[candidates]]\nid = "cpu"\ndevice = "cpu"\ndriver = "native"\nruntime = '
            '"ort"\nthreads = 2\n',
            encoding="utf-8",
        )
        result = self.summarize(800_000, ("cpu", self.warm, self.idle), metadata=metadata)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = tomllib.loads(result.stdout)
        self.assertEqual(
            report,
            {
                "version": 1,
                "voice": "voice-a",
                "model": "model-a",
                "machine": "machine-a",
                "benchmark": "piper-a",
                "idle_seconds": 10,
                "max_rtf_ppm": 800_000,
                "winner": "cpu",
                "candidates": [
                    {
                        "id": "cpu",
                        "device": "cpu",
                        "driver": "native",
                        "runtime": "ort",
                        "threads": 2,
                        "samples_per_state": 60,
                        "warm_p99_us": 30,
                        "idle_p99_us": 40,
                        "combined_p99_us": 30,
                        "navigation_p99_us": 20,
                        "rtf_ppm": 333_334,
                    }
                ],
            },
        )
        result = self.summarize(800_000, ("other", self.warm, self.idle), metadata=metadata)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, "")
        self.assertIn("metadata IDs differ", result.stderr)
        result = self.summarize(333_333, ("cpu", self.warm, self.idle), metadata=metadata)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, "")

    # Reject mismatched, abbreviated or insufficiently idle series.
    def test_rejects_incomparable_observations(self) -> None:
        for idle_ns, phonemes in [(9_000_000_000, 1), (10_000_000_000, 2)]:
            with self.subTest(idle_ns=idle_ns, phonemes=phonemes):
                write_series(self.idle, 20_000, 40_000, idle_ns=idle_ns, phonemes=phonemes)
                result = self.summarize(800_000, ("cpu", self.warm, self.idle))
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, "")
        rows = self.warm.read_text(encoding="utf-8").splitlines()
        self.warm.write_text("\n".join(rows[:-1]) + "\n", encoding="utf-8")
        result = self.summarize(800_000, ("cpu", self.warm, self.idle))
        self.assertEqual(result.returncode, 2)
        self.assertIn("incomplete", result.stderr)


if __name__ == "__main__":
    unittest.main()
