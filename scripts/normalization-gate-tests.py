#!/usr/bin/env python3
"""Tests of the gate with historical runs and altered copies."""

import csv
import gzip
import hashlib
import io
import shutil
import statistics
import tempfile
import tomllib
import unittest
from collections.abc import Callable
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from typing import Any

import normalization_gate as verification_gate


class TestsGateNormalization(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        with verification_gate.LINE_BASE.open("rb") as file_item:
            manifest = tomllib.load(file_item)
        cls.origin_state = manifest["origen"]
        cls.source_expanded = manifest["origen_ampliado"]
        sequence_set = verification_gate.ROOT / cls.origin_state["serie"]
        cls.historical_records = [
            sequence_set / f"candidato-{number}.csv" for number in range(1, 5)
        ]
        cls.base = verification_gate.read_line_base(verification_gate.LINE_BASE)
        cls.base_expanded = verification_gate.read_line_base(
            verification_gate.LINE_BASE, widened=True
        )
        temporary = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temporary.cleanup)
        series_expanded = verification_gate.ROOT / cls.source_expanded["serie"]
        cls.expanded_items = [
            Path(temporary.name) / f"corrida-{number}.csv" for number in range(1, 4)
        ]
        for file_path in cls.expanded_items:
            with (
                gzip.open(series_expanded / f"{file_path.name}.gz", "rb") as origin_state,
                file_path.open("wb") as destination,
            ):
                shutil.copyfileobj(origin_state, destination)

    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.temporary = Path(temporary.name)

    def execute(
        self,
        routes: list[Path],
        line_base: Path = verification_gate.LINE_BASE,
        widened: bool = False,
        only_e4: bool = False,
    ) -> tuple[Any, Any]:
        call_arguments = ["comparar", "--linea-base", str(line_base)]
        if widened:
            call_arguments.append("--extended")
        if only_e4:
            call_arguments.append("--solo-e4")
        call_arguments.extend(map(str, routes))
        output_result = io.StringIO()
        with redirect_stdout(output_result), redirect_stderr(output_result):
            source_code = verification_gate.main(call_arguments)
        return source_code, output_result.getvalue()

    def copy_contents(
        self, original: Path, mutate: Callable[..., Any], object_name: str | None = None
    ) -> Path:
        value_copy = self.temporary / (object_name or original.name)
        with original.open(encoding="utf-8", newline="") as file_item:
            rows = list(csv.reader(file_item))
        mutate(rows)
        with value_copy.open("w", encoding="utf-8", newline="") as file_item:
            csv.writer(file_item).writerows(rows)
        return value_copy

    def change_times(
        self,
        row_belongs: Callable[..., Any],
        quantity: int,
        time_elapsed: Callable[..., Any],
        widened: bool = False,
    ) -> list[Any]:
        """Changes up to that number of the chosen rows of each process."""

        def mutate(rows: list[list[str]]) -> None:
            modified = 0
            for row_entry in rows:
                if row_belongs(row_entry) and modified < quantity:
                    row_entry[7] = str(time_elapsed(int(row_entry[7])))
                    modified += 1
            self.assertEqual(modified, quantity)

        source_versions = self.expanded_items if widened else self.historical_records[:3]
        return [self.copy_contents(original, mutate) for original in source_versions]

    def test_the_four_files_of_source_have_hash_and_reproduce_the_percentiles(self) -> None:
        fingerprints = [
            hashlib.sha256(file_path.read_bytes()).hexdigest()
            for file_path in self.historical_records
        ]
        self.assertEqual(fingerprints, self.origin_state["sha256"])
        run_instances = [
            verification_gate.read_run(file_path, self.base.cases)
            for file_path in self.historical_records
        ]
        for item_index, use_case in enumerate(self.base.cases):
            for percentile in ("p95_ns", "p99_ns"):
                digits = [
                    getattr(run_instance.cases[item_index], percentile)
                    for run_instance in run_instances
                ]
                self.assertEqual(int(statistics.median(digits)), getattr(use_case, percentile))

    def test_the_batch_expanded_has_fingerprints_and_reproduces_the_two_references(self) -> None:
        fingerprints = [
            hashlib.sha256(file_path.read_bytes()).hexdigest() for file_path in self.expanded_items
        ]
        self.assertEqual(fingerprints, self.source_expanded["sha256"])
        sequence_set = verification_gate.ROOT / self.source_expanded["serie"]
        fingerprint_binary = (sequence_set / "binario.sha256").read_text(encoding="ascii").strip()
        self.assertEqual(fingerprint_binary, self.source_expanded["binario_sha256"])
        cases = self.base_expanded.cases
        run_instances = verification_gate.read_runs(self.expanded_items, self.base_expanded)
        for item_index in range(len(self.base.cases), len(cases)):
            for percentile in ("p95_ns", "p99_ns"):
                digits = [
                    getattr(run_instance.cases[item_index], percentile)
                    for run_instance in run_instances
                ]
                self.assertEqual(statistics.median(digits), getattr(cases[item_index], percentile))

    def test_the_margin_covers_the_dispersion_of_the_candidates_endings(self) -> None:
        series = (
            "2026-11-15-costo-unidades-decimales/resultados",
            "2026-11-15-costo-unidades-compuestas/resultados",
            "2026-11-15-costo-unidades-espaciadas/prefiltro",
        )
        routes = list(self.historical_records)
        for sequence_set in series:
            folder = verification_gate.ROOT / "docs/mediciones" / sequence_set
            routes.extend(folder / f"candidato-{number}.csv" for number in range(1, 5))
        excesses = []
        for file_path in routes:
            run_instance = verification_gate.read_run(file_path, self.base.cases)
            for use_case, statistic in zip(self.base.cases, run_instance.cases, strict=True):
                excesses.append(statistic.p95_ns - use_case.p95_ns)
                excesses.append(statistic.p99_ns - use_case.p99_ns)
        self.assertEqual(max(excesses), 271)
        self.assertLessEqual(max(excesses), self.base.margin_ns)

    def test_three_files_historical_pass(self) -> None:
        source_code, report = self.execute(self.historical_records[:3])
        self.assertEqual(source_code, 0, report)
        self.assertIn("3 processes, 1000 warm samples for each phrase and process", report)
        self.assertIn("Empty control, not subtracted", report)
        self.assertIn("good: formatos, p99", report)

    def test_the_batch_expanded_passes_the_limits_of_the_five_phrases(self) -> None:
        source_code, report = self.execute(self.expanded_items, widened=True)
        self.assertEqual(source_code, 0, report)
        self.assertEqual(
            sum(text_line.startswith("good:") for text_line in report.splitlines()), 10
        )
        self.assertNotIn("without a historical reference", report)
        source_code, report = self.execute(self.expanded_items)
        self.assertEqual(source_code, 1, report)

    def test_the_deviations_extended_fail_in_mode_strict_and_notify_in_only_e4(self) -> None:
        routes = self.change_times(
            lambda row_entry: row_entry[0] == "caliente" and row_entry[3] in ("3", "4"),
            2000,
            lambda ns: ns + 351,
            widened=True,
        )
        for only_e4, anticipated, current_status in ((False, 1, "failure"), (True, 0, "notice")):
            with self.subTest(only_e4=only_e4):
                source_code, report = self.execute(routes, widened=True, only_e4=only_e4)
                self.assertEqual(source_code, anticipated, report)
                self.assertEqual(report.count("Over the historical limit"), 4, report)
                for use_case in ("unidades", "importes"):
                    for percentile in ("p95", "p99"):
                        self.assertIn(f"{current_status}: {use_case}, {percentile}", report)

    def test_the_two_phrases_expanded_exceed_e4_even_if_the_reference_only_notifies(self) -> None:
        routes = self.change_times(
            lambda row_entry: row_entry[0] == "caliente" and row_entry[3] in ("3", "4"),
            2000,
            lambda ns: 200_001,
            widened=True,
        )
        source_code, report = self.execute(routes, widened=True, only_e4=True)
        self.assertEqual(source_code, 1, report)
        self.assertEqual(report.count("Over the E4 limit"), 4, report)
        for use_case in ("unidades", "importes"):
            for percentile in ("p95", "p99"):
                self.assertIn(f"failure: {use_case}, {percentile}", report)

    def test_a_only_case_worsened_fails_although_meet_e4(self) -> None:
        routes = self.change_times(
            lambda row_entry: row_entry[0] == "caliente" and row_entry[3] == "1",
            1000,
            lambda ns: ns + 1000,
        )
        source_code, report = self.execute(routes)
        self.assertEqual(source_code, 1, report)
        self.assertIn("failure: formatos, p95", report)
        self.assertIn("failure: formatos, p99", report)
        self.assertIn("good: simple, p99", report)
        self.assertIn("good: identificadores, p99", report)
        self.assertIn("Over the historical limit", report)
        self.assertNotIn("Over the E4 limit", report)
        source_code, report = self.execute(routes, only_e4=True)
        self.assertEqual(source_code, 0, report)
        self.assertIn("within the E4 budget", report)
        self.assertIn("notice: formatos, p95", report)
        self.assertIn("Over the historical limit, which is provisional", report)

    def test_the_peak_fails_in_p99_and_p95_with_their_ranges(self) -> None:
        for quantity, percentiles in [(11, ("p99",)), (51, ("p95", "p99"))]:
            with self.subTest(quantity=quantity):
                routes = self.change_times(
                    lambda row_entry: row_entry[0] == "caliente" and row_entry[3] == "0",
                    quantity,
                    lambda ns: 200_001,
                )
                source_code, report = self.execute(routes, only_e4=True)
                self.assertEqual(source_code, 1, report)
                self.assertEqual(report.count("Over the E4 limit"), len(percentiles), report)
                for percentile in percentiles:
                    self.assertIn(f"failure: simple, {percentile}: median 200001 ns", report)

    def test_the_median_of_processes_tolerates_a_process_noisy(self) -> None:
        def mutate(rows: list[list[str]]) -> None:
            for row_entry in rows:
                if row_entry[0] == "caliente" and row_entry[3] == "1":
                    row_entry[7] = "250000"

        file_path = self.copy_contents(self.historical_records[0], mutate)
        source_code, report = self.execute([file_path, *self.historical_records[1:3]])
        self.assertEqual(source_code, 0, report)
        self.assertIn("250000", report)

    def test_the_first_call_and_the_control_report_apart(self) -> None:
        routes = self.change_times(
            lambda row_entry: row_entry[0] in ("primera_proceso", "control_intervalo_vacio"),
            1001,
            lambda ns: ns + 250_000,
        )
        # each process has a first call of its own, which is told beside it
        for number, file_path in enumerate(routes, start=1):

            def mark(rows: list[list[str]], first: str = str(300_000 + number)) -> None:
                for row_entry in rows:
                    if row_entry[0] == "primera_proceso":
                        row_entry[7] = first

            routes[number - 1] = self.copy_contents(file_path, mark, f"first-{number}.csv")
        source_code, report = self.execute(routes)
        self.assertEqual(source_code, 0, report)
        for number, file_path in enumerate(routes, start=1):
            expected = f"Process {number}, {file_path.name}: first call {300_000 + number} ns."
            self.assertIn(expected, report)
        self.assertIn("Empty control, not subtracted: p50 250026 ns", report)

    def test_rejects_row_missing_repeated_column_extra_and_volume_insufficient(self) -> None:
        changes = (
            ("missing warm row", lambda rows: rows.pop(2001)),
            ("one more row", lambda rows: rows.append(rows[-1])),
            ("repeated warm row", lambda rows: rows.__setitem__(2001, rows[2000])),
            ("one more column", lambda rows: rows[1008].append("0")),
            ("three rounds", lambda rows: rows.__delitem__(slice(1017, None))),
            ("altered heading", lambda rows: rows[0].__setitem__(2, "posición")),
        )
        for object_name, mutate in changes:
            with self.subTest(object_name=object_name):
                file_path = self.copy_contents(self.historical_records[0], mutate)
                source_code, report = self.execute([file_path, *self.historical_records[1:3]])
                self.assertEqual(source_code, 1, report)
                self.assertIn("invalid data", report)

    def test_rejects_output_change_with_recalculated_hash_and_size(self) -> None:
        def mutate(rows: list[list[str]]) -> None:
            output_result = "esta es otra oración breve para el lector."
            fingerprint = verification_gate.fingerprint_output(output_result)
            rows[4][5] = output_result
            rows[4][8:] = fingerprint
            rows[7][8:] = fingerprint
            for row_entry in rows[1008:]:
                if row_entry[3] == "0":
                    row_entry[8:] = fingerprint

        file_path = self.copy_contents(self.historical_records[0], mutate)
        source_code, report = self.execute([file_path, *self.historical_records[1:3]])
        self.assertEqual(source_code, 1, report)
        self.assertIn("resultado or wrong identity of the case", report)

    def test_rejects_fingerprint_false_in_a_sample(self) -> None:
        file_path = self.copy_contents(
            self.historical_records[0], lambda rows: rows[2001].__setitem__(9, "1")
        )
        source_code, report = self.execute([file_path, *self.historical_records[1:3]], only_e4=True)
        self.assertEqual(source_code, 1, report)
        self.assertIn("wrong position or fingerprint", report)

    def test_rejects_durations_bad_typed(self) -> None:
        for input_value in ("", "-1", "1e3", "1.25", "Ⅲ", "１", "true", str(1 << 64)):
            with self.subTest(input_value=input_value):
                file_path = self.copy_contents(
                    self.historical_records[0],
                    lambda rows, value=input_value: rows[2001].__setitem__(7, value),
                )
                source_code, report = self.execute([file_path, *self.historical_records[1:3]])
                self.assertEqual(source_code, 1, report)
                self.assertIn("duration in ns", report)

    def test_rejects_line_base_bad_typed(self) -> None:
        value_copy = self.temporary / "linea-base.toml"
        for replacement in ("true", "350.1", '"350"', "-1"):
            with self.subTest(replacement=replacement):
                spoken_text = verification_gate.LINE_BASE.read_text(encoding="utf-8")
                changed = spoken_text.replace("margen_ns = 350", f"margen_ns = {replacement}")
                value_copy.write_text(changed, encoding="utf-8")
                source_code, report = self.execute(self.historical_records[:3], value_copy)
                self.assertEqual(source_code, 1, report)
                self.assertIn("margen_ns has to be an integer", report)

    def test_rejects_two_runs_and_copies_reserialized(self) -> None:
        source_code, report = self.execute(self.historical_records[:2])
        self.assertEqual(source_code, 1, report)
        self.assertIn("exactly 3 runs", report)
        value_copy = self.copy_contents(
            self.historical_records[0], lambda rows: rows[7].__setitem__(7, "133")
        )
        source_code, report = self.execute([value_copy, *self.historical_records[:2]])
        self.assertEqual(source_code, 1, report)
        self.assertIn("repeated warm samples", report)

    def test_skips_if_missing_a_file(self) -> None:
        absent = self.temporary / "ausente.csv"
        source_code, report = self.execute([absent, *self.historical_records[:2]])
        self.assertEqual(source_code, 2, report)
        self.assertIn("a file cannot be opened", report)


if __name__ == "__main__":
    unittest.main()
