import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).parent))
import latency_gate as c


def text_line(value_type: str, **data_fields: object) -> str:
    return json.dumps(dict(tipo=value_type, **data_fields))


def run_instance(
    p95: int = 10_000_000,
    p99: int | None = None,
    complete_items: int = 60,
    losses: int = 0,
    stages: list[tuple[str, str]] | None = None,
) -> dict[str, Any]:
    """The text of `diagnostico latencia --json`, with two stages and the total."""
    stages = stages or [("a", "b"), ("b", "c")]
    p99 = max(p95, 12_000_000) if p99 is None else p99
    line_count = [
        text_line("latencia", completas=complete_items, incompletas=0, marcas_perdidas=losses)
    ]
    for first, last in stages:
        line_count.append(
            text_line(
                "etapa",
                desde=first,
                hasta=last,
                p50_ns=p95 // 2,
                p95_ns=p95,
                p99_ns=p99,
                maximo_ns=p99,
            )
        )
    line_count.append(
        text_line(
            "punta_a_punta",
            desde="a",
            hasta="c",
            p50_ns=p95,
            p95_ns=p95 * 2,
            p99_ns=p99 * 2,
            maximo_ns=p99 * 2,
        )
    )
    return c.read_run("\n".join(line_count))


BASE = """# comment
[meta]
descripcion = "test"
margen_relativo = 0.5
margen_absoluto_ns = 1000000
causas_minimas = 40

[[etapa]]
nombre = "a->b"
p50_ns = 5000000
p95_ns = 10000000
p99_ns = 12000000

[[etapa]]
nombre = "punta_a_punta"
p50_ns = 10000000
p95_ns = 20000000
p99_ns = 24000000
"""


class GateLatency(unittest.TestCase):
    def line_base(self) -> dict[str, Any]:
        return c.read_toml(BASE)

    def test_read_the_run_with_stages_and_total(self) -> None:
        reading = run_instance()
        self.assertEqual(reading["resumen"]["completas"], 60)
        self.assertEqual(sorted(reading["etapas"]), ["a->b", "b->c", "punta_a_punta"])

    def test_a_run_without_summary_no_works(self) -> None:
        with self.assertRaises(c.ErrorGate):
            c.read_run("done:\n")

    # A second record would hide the first one, which may be the one that failed.
    def test_a_run_with_a_repeated_record_is_refused(self) -> None:
        figures = {"p50_ns": 1, "p95_ns": 2, "p99_ns": 3}
        records = [
            text_line("latencia", completas=60, incompletas=0, marcas_perdidas=0),
            text_line("etapa", desde="a", hasta="b", **figures),
            text_line("punta_a_punta", desde="a", hasta="b", **figures),
        ]
        c.read_run("\n".join(records))
        for record in records:
            for repeated in ([record, *records], [*records, record]):
                with self.subTest(record=record), self.assertRaisesRegex(c.ErrorGate, "twice"):
                    c.read_run("\n".join(repeated))

    # A figure that cannot be a time would be under any limit.
    def test_impossible_figures_are_refused(self) -> None:
        figures = {"p50_ns": 1, "p95_ns": 2, "p99_ns": 3}
        counts = {"completas": 60, "marcas_perdidas": 0}
        wrong = [
            (counts, figures | {"p95_ns": -2}),
            (counts, figures | {"p95_ns": True}),
            (counts, figures | {"p95_ns": 2.5}),
            (counts, figures | {"p95_ns": 4}),
            (counts | {"marcas_perdidas": -1}, figures),
            (counts | {"completas": True}, figures),
        ]
        for summary, stage in [(counts, figures), *wrong]:
            lines = (
                text_line("latencia", **summary),
                text_line("etapa", desde="a", hasta="b", **stage),
            )
            with self.subTest(summary=summary, stage=stage):
                if (summary, stage) == (counts, figures):
                    c.read_run("\n".join(lines))
                else:
                    with self.assertRaises(c.ErrorGate):
                        c.read_run("\n".join(lines))

    def test_read_the_line_base(self) -> None:
        data = self.line_base()
        self.assertEqual(data["meta"]["margen_relativo"], 0.5)
        self.assertEqual(data["meta"]["causas_minimas"], 40)
        self.assertEqual([e["nombre"] for e in data["etapa"]], ["a->b", "punta_a_punta"])

    def test_the_same_latency_passes(self) -> None:
        report, issues = c.compare([run_instance()], self.line_base())
        self.assertEqual(issues, 0, report)

    def test_within_of_margin_passes_and_outside_fails(self) -> None:
        # p95 limit for a->b: 10 ms * 1,5 + 1 ms = 16 ms
        _, issues = c.compare([run_instance(p95=15_400_000)], self.line_base())
        self.assertEqual(issues, 0)
        report, issues = c.compare([run_instance(p95=16_100_000)], self.line_base())
        self.assertGreater(issues, 0)
        self.assertTrue(any(l.startswith("failure: a->b: p95") for l in report), report)

    def test_the_p99_also_monitors(self) -> None:
        # p99 limit for a->b: 12 ms * 1,5 + 1 ms = 19 ms
        report, issues = c.compare([run_instance(p99=19_100_000)], self.line_base())
        self.assertGreater(issues, 0)
        self.assertTrue(any("p99" in l and l.startswith("failure") for l in report), report)

    def test_improve_never_fails(self) -> None:
        _, issues = c.compare([run_instance(p95=1_000_000, p99=2_000_000)], self.line_base())
        self.assertEqual(issues, 0)

    def test_missing_of_a_stage_of_the_line_base_fails(self) -> None:
        sin_a_b = run_instance(stages=[("x", "y")])
        report, issues = c.compare([sin_a_b], self.line_base())
        self.assertGreater(issues, 0)
        self.assertTrue(any("stage a->b is missing" in l for l in report), report)

    # A stage that only some runs measured has not been measured enough, whatever their order.
    def test_a_stage_that_one_run_does_not_have_fails(self) -> None:
        whole, partial = run_instance(), run_instance(stages=[("x", "y")])
        for number, runs in enumerate(
            ([partial, whole, whole], [whole, partial, whole], [whole, whole, partial]), start=1
        ):
            report, issues = c.compare(runs, self.line_base())
            self.assertGreater(issues, 0)
            self.assertTrue(
                any(f"stage a->b is missing in run {number}" in l for l in report), report
            )

    def test_marks_lost_invalidate_the_run(self) -> None:
        _, issues = c.compare([run_instance(losses=3)], self.line_base())
        self.assertGreater(issues, 0)

    def test_few_causes_complete_invalidate_the_run(self) -> None:
        _, issues = c.compare([run_instance(complete_items=39)], self.line_base())
        self.assertGreater(issues, 0)

    def test_with_several_runs_controls_the_median(self) -> None:
        # one bad run out of three does not fail it; two bad ones do, wherever the other one is.
        good, poor = run_instance(), run_instance(p95=30_000_000)
        for place in range(3):
            for usual, other, passes in ((good, poor, True), (poor, good, False)):
                runs = [other if number == place else usual for number in range(3)]
                with self.subTest(place=place, passes=passes):
                    _, issues = c.compare(runs, self.line_base())
                    self.assertEqual(issues == 0, passes)

    def test_the_line_written_can_return_to_read_and_the_same_run_passes(self) -> None:
        run_instances = [
            run_instance(p95=9_000_000),
            run_instance(p95=11_000_000),
            run_instance(p95=10_000_000),
        ]
        spoken_text = c.write_line(run_instances, 0.5, 1_000_000, 40, "test")
        data = c.read_toml(spoken_text)
        self.assertEqual(data["meta"]["corridas"], 3)
        self.assertEqual(data["etapa"][0]["p95_ns"], 10_000_000)
        _, issues = c.compare(run_instances, data)
        self.assertEqual(issues, 0)

    def test_the_dispersion_says_minimum_median_and_maximum(self) -> None:
        line_count = c.dispersion(
            [
                run_instance(p95=8_000_000),
                run_instance(p95=10_000_000),
                run_instance(p95=12_000_000),
            ]
        )
        a_b = next(l for l in line_count if l.startswith("a->b p95"))
        self.assertIn("lowest 8.00 ms", a_b)
        self.assertIn("median 10.00 ms", a_b)
        self.assertIn("highest 12.00 ms", a_b)
        self.assertIn("spread 40 %", a_b)

    # A stage that is not in every run, or a run that lost marks, has no spread.
    def test_the_dispersion_needs_whole_runs(self) -> None:
        first, second = run_instance(stages=[("a", "b")]), run_instance(stages=[("b", "c")])
        for runs in ([first, second], [second, first]):
            with self.assertRaisesRegex(c.ErrorGate, "is missing"):
                c.dispersion(runs)
        with self.assertRaisesRegex(c.ErrorGate, "lost 3 marks"):
            c.dispersion([run_instance(), run_instance(losses=3)])

    def test_a_line_base_without_margin_no_works(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "base.toml"
            file.write_text(BASE, encoding="utf-8")
            self.assertTrue(c.read_line_base(file)["etapa"])
            for margin in ("margen_relativo", "margen_absoluto_ns"):
                kept = [line for line in BASE.splitlines(keepends=True) if margin not in line]
                file.write_text("".join(kept), encoding="utf-8")
                with self.subTest(margin=margin), self.assertRaisesRegex(c.ErrorGate, margin):
                    c.read_line_base(file)

    def test_a_line_without_an_equals_sign_is_not_read(self) -> None:
        with self.assertRaises(c.ErrorGate):
            c.read_toml("junk without an equals sign\n")


class Benchmark(unittest.TestCase):
    """Writes a baseline with substitute measurements, in a folder with spaces."""

    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name) / "a folder"
        self.folder.mkdir()
        for name in ("latency-benchmark.sh", "latency_gate.py"):
            shutil.copy(Path(__file__).with_name(name), self.folder)
        summary = {"tipo": "latencia", "marcas_perdidas": 0, "completas": 50}
        stage = {"tipo": "etapa", "desde": "a", "hasta": "b", "p50_ns": 1, "p95_ns": 2, "p99_ns": 3}
        lines = f"echo '{json.dumps(summary)}'\necho '{json.dumps(stage)}'"
        for name, body in (
            ("synthetic-benchmark.sh", "exit 0"),
            ("blindtext", lines),
            ("uname", "echo Linux"),
        ):
            program = self.folder / name
            program.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
            program.chmod(0o755)
        self.baseline = self.folder / "baseline.toml"

    # A folder cannot be read as a baseline, and what is measured does not go inside it.
    def test_a_folder_is_not_a_baseline(self) -> None:
        self.baseline.mkdir()
        self.assertEqual(self.write("1").returncode, 2)
        self.assertEqual(list(self.baseline.iterdir()), [])

    # Each run has a folder of its own, and one that fails leaves the others as they were.
    def test_a_run_keeps_what_the_others_left(self) -> None:
        self.assertEqual(self.write("1").returncode, 0)
        runs = self.folder / "some runs"
        left = {path: path.read_text(encoding="utf-8") for path in runs.glob("*/*")}
        self.assertGreater(len(left), 1)
        for body, status in (("exit 0", 0), ("echo broken; exit 1", 1)):
            benchmark = self.folder / "synthetic-benchmark.sh"
            benchmark.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
            result = self.write("1")
            self.assertEqual(result.returncode, status, result.stderr)
            self.assertIn(f"folder: {runs}/", result.stdout)
        self.assertEqual({path: path.read_text(encoding="utf-8") for path in left}, left)
        self.assertEqual(len(list(runs.iterdir())), 3)

    def write(self, runs: str) -> subprocess.CompletedProcess[str]:
        command = [
            "sh",
            str(self.folder / "latency-benchmark.sh"),
            "--corridas",
            runs,
            "--binario",
            str(self.folder / "blindtext"),
            "--directorio",
            str(self.folder / "some runs"),
            "--escribir-linea",
            str(self.baseline),
            "--margen-relativo",
            "0.5",
            "--margen-absoluto-ns",
            "1000",
            "--causas-minimas",
            "40",
        ]
        environment = os.environ | {"PATH": f"{self.folder}:{os.environ['PATH']}"}
        return subprocess.run(command, env=environment, capture_output=True, text=True, check=False)

    # Neither a failure nor runs that a comparison would refuse replace the baseline.
    def test_a_baseline_is_only_replaced_by_a_complete_one(self) -> None:
        self.assertEqual(self.write("1").returncode, 0)
        previous = self.baseline.read_text(encoding="utf-8")
        self.assertEqual(self.write("0").returncode, 2)
        self.assertEqual(self.baseline.read_text(encoding="utf-8"), previous)
        (self.folder / "latency_gate.py").rename(self.folder / "missing.py")
        self.assertEqual(self.write("2").returncode, 1)
        self.assertEqual(self.baseline.read_text(encoding="utf-8"), previous)
        (self.folder / "missing.py").rename(self.folder / "latency_gate.py")
        result = self.write("2")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(c.read_line_base(self.baseline)["meta"]["corridas"], 2)
        gone = previous + '\n[[etapa]]\nnombre = "x a y"\np50_ns = 1\np95_ns = 2\np99_ns = 3\n'
        self.baseline.write_text(gone, encoding="utf-8")
        result = self.write("2")
        self.assertEqual(result.returncode, 1)
        self.assertIn("stage x a y is missing", result.stderr)
        self.assertEqual(self.baseline.read_text(encoding="utf-8"), gone)
        self.assertEqual(
            sorted(path.name for path in self.folder.glob("baseline*")), ["baseline.toml"]
        )


class ScenarioTests(unittest.TestCase):
    # The baseline of a scenario is only compared with runs of the same one.
    def test_a_baseline_says_its_scenario(self) -> None:
        records = [
            text_line("latencia", completas=60, incompletas=0, marcas_perdidas=0),
            text_line("etapa", desde="a", hasta="b", p50_ns=1, p95_ns=2, p99_ns=3),
        ]
        with tempfile.TemporaryDirectory() as folder:
            run, base = Path(folder) / "run.json", Path(folder) / "base.toml"
            run.write_text("\n".join(records))
            for written, compared, code in (
                ("frio", "frio", 0),
                ("frio", "caliente", 1),
                ("caliente", "caliente", 0),
                (None, "caliente", 0),
            ):
                output = io.StringIO()
                with (
                    self.subTest(written=written, compared=compared),
                    contextlib.redirect_stdout(output),
                ):
                    c.main(
                        [
                            "linea",
                            "--margen-relativo",
                            "0.1",
                            "--margen-absoluto-ns",
                            "1",
                            "--causas-minimas",
                            "1",
                            "--escenario",
                            written or "caliente",
                            str(run),
                        ]
                    )
                    text = output.getvalue()
                    self.assertIn(
                        f'descripcion = "synthetic benchmark {written or "caliente"}"', text
                    )
                    # the baselines from before do not have it
                    without = text.replace('escenario = "caliente"\n', "")
                    base.write_text(text if written else without)
                    order = ["comparar", "--linea-base", str(base), "--escenario", compared]
                    self.assertEqual(c.main([*order, str(run)]), code)
                self.assertEqual("is of scenario" in output.getvalue(), code == 1)


if __name__ == "__main__":
    unittest.main()
