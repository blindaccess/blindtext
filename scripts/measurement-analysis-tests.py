#!/usr/bin/env python3
"""Check the programs that read the measurements, with small recordings and journals."""

import io
import json
import os
import runpy
import select
import struct
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Callable
from contextlib import redirect_stderr, redirect_stdout
from datetime import datetime
from importlib.util import find_spec
from pathlib import Path
from types import MappingProxyType
from typing import Any, ClassVar
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
MS = 1_000_000


# Load a script as a module, without running it.
def load(name: str) -> dict[str, Any]:
    return runpy.run_path(str(SCRIPTS / name))


# Run a function that prints, and give its result and its text.
def printed(function: Callable[..., Any], *arguments: object) -> tuple[Any, Any]:
    text = io.StringIO()
    with redirect_stdout(text), redirect_stderr(text):
        result = function(*arguments)
    return result, text.getvalue()


class AnswerTests(unittest.TestCase):
    # Two keys and one sound after the second: the first key had no answer.
    KEYS: ClassVar[list[dict[str, int]]] = [{"n": 1, "ns": 100 * MS}, {"n": 2, "ns": 500 * MS}]

    def test_a_sound_answers_one_key(self) -> None:
        tool = load("analyze-external-measurement.py")
        spans = [(520 * MS, 900 * MS)]
        found = [start for _, start, _ in tool["measure_segments"](self.KEYS, spans)]
        self.assertEqual(found, [None, 520 * MS])
        blocks = [(510 * MS, 520 * MS, 530 * MS)]
        found = [start for _, start, _ in tool["measure_first"](self.KEYS, blocks)]
        self.assertEqual(found, [None, 520 * MS])

    # The key that is left out of the series still ends the answer of the last one.
    def test_a_key_out_of_the_series_also_ends_an_answer(self) -> None:
        tool = load("analyze-external-measurement.py")
        spans = [(520 * MS, 900 * MS)]
        found = tool["measure_segments"](self.KEYS[:1], spans, self.KEYS)
        self.assertIsNone(found[0][1])

    def test_a_shortcut_without_sound_does_not_take_the_next_one(self) -> None:
        tool = load("analyze-shortcuts.py")
        steps = [(90 * MS, "donde-estoy-1"), (490 * MS, "donde-estoy-2")]
        keys = [(100 * MS, 0xFF09), (500 * MS, 0xFF09)]
        status, text = printed(tool["where_i_am"], steps, keys, [(520 * MS, 900 * MS)])
        self.assertEqual(status, 0)
        self.assertIn("paso=donde-estoy-1 sin_audio", text)
        self.assertIn("n=1 p50_ms=20.00", text)

    # Two steps that begin close together do not share the only key that came.
    def test_a_key_belongs_to_one_step(self) -> None:
        tool = load("analyze-shortcuts.py")
        steps = [(0, "donde-estoy-1"), (200 * MS, "donde-estoy-2")]
        status, text = printed(
            tool["where_i_am"], steps, [(210 * MS, 0xFF09)], [(230 * MS, 300 * MS)]
        )
        self.assertEqual(status, 0)
        self.assertIn("paso=donde-estoy-1 sin_tecla", text)
        self.assertIn("n=1 p50_ms=20.00", text)

    # A letter that sounds after the next key is not the answer of the one before it.
    @unittest.skipUnless(find_spec("numpy"), "the correlation needs numpy")
    def test_an_echo_answers_before_the_next_key(self) -> None:
        import correlation
        import numpy

        noise = numpy.random.default_rng(7).uniform(-1, 1, 48 * 200).astype(numpy.float32)

        def template(*arguments: int) -> object:
            return noise[: 48 * int(arguments[3])]

        keys = [{"n": n, "ns": n * 83 * MS, "simbolo": 97} for n in range(3)]
        measure = load("analyze-external-measurement.py")["measure_correlation"]
        for scenario, first, found in (
            ("eco", 90, None),
            ("eco", 20, 20),
            ("flecha", 90, None),
            ("flecha", 20, 20),
        ):
            sound = numpy.zeros(48 * 2000, dtype=numpy.float32)
            sound[48 * first : 48 * (first + 200)] = noise
            setting = {"voz": "es-419", "plantilla_ms": 45}
            with (
                self.subTest(scenario=scenario, first=first),
                patch.object(correlation, "synthesize", template),
                patch.object(correlation, "read_raw", lambda *_, sound=sound: sound),
                patch.object(correlation, "time_start", lambda *_: 0),
            ):
                [(_, start, _)] = measure(keys[:1], "", scenario, setting, keys)
                self.assertEqual(start, None if found is None else found * MS)


class CutTests(unittest.TestCase):
    # A recording with a sound that starts at each of these times and lasts these milliseconds.
    def recording(self, folder: str, sounds: list[tuple[int, int]]) -> str:
        frames = bytearray(2000 * 48 * 8)
        for start, length in sounds:
            for frame in range(start * 48, (start + length) * 48):
                struct.pack_into("<ff", frames, frame * 8, 0.5, 0.5)
        (Path(folder) / "sound.pcm").write_bytes(frames)
        (Path(folder) / "sound.pcm.inicio").write_text("0\n")
        return str(Path(folder) / "sound.pcm")

    # The general script has one cut, and the other one numbers them. Each of them is measured.
    def test_each_cut_is_measured(self) -> None:
        tool = load("analyze-shortcuts.py")
        with tempfile.TemporaryDirectory() as folder:
            pcm = self.recording(folder, [(0, 230), (1000, 240)])
            keys = [(200 * MS, 0xFF54), (1200 * MS, 0xFF54)]
            numbered = [(190 * MS, "cortar-1"), (1190 * MS, "cortar-2")]
            status, text = printed(tool["cutoff"], numbered, keys, pcm)
            self.assertEqual(status, 0, text)
            self.assertIn("n=2 p50_ms=39.98 p95_ms=39.98", text)
            status, text = printed(tool["cutoff"], [(190 * MS, "cortar-decirtodo")], keys, pcm)
            self.assertEqual((status, text), (0, "paso=cortar-decirtodo tecla_a_ultima_ms=29.98\n"))
            status, text = printed(tool["cutoff"], [*numbered, (1700 * MS, "cortar-3")], keys, pcm)
            self.assertEqual(status, 1)
            self.assertIn("paso=cortar-3 sin_tecla", text)
            self.assertEqual(printed(tool["cutoff"], [], keys, pcm)[0], 1)

    # What starts after the key is its answer, and there was nothing to cut.
    def test_a_cut_needs_a_voice_before_the_key(self) -> None:
        tool = load("analyze-shortcuts.py")
        with tempfile.TemporaryDirectory() as folder:
            pcm = self.recording(folder, [(205, 30), (1000, 240)])
            measure = tool["one_cutoff"]
            self.assertEqual(measure(200 * MS, 0, pcm), "sin_voz_previa")
            self.assertAlmostEqual(measure(1200 * MS, 0, pcm), 39.98, places=1)
            # the recording started later than the key
            self.assertEqual(measure(200 * MS, 201 * MS, pcm), "sin_grabacion_previa")


class SeriesTests(unittest.TestCase):
    # Each cause counts once for its phrase, and one without the order does not count.
    def test_a_phrase_counts_each_cause_once(self) -> None:
        marks = {
            1: ("evento_recibido", "orden_a_voz", "primer_pcm_escrito", "primer_cuadro_audible"),
            2: ("evento_recibido", "primer_pcm_escrito", "primer_cuadro_audible"),
        }
        lines = [
            f"marca: etapa=1 nombre={name} causa={cause} nanos={position * 1000}"
            for cause, names in marks.items()
            for position, name in enumerate(names)
        ]
        lines += [f'dicho: causa={cause} frase="uno"' for cause in marks]
        with tempfile.TemporaryDirectory() as folder:
            series = Path(folder) / "series.txt"
            series.write_text("\n".join(lines) + "\n")
            _, text = printed(load("analyze-speak-focus-series.py")["main"], [str(series)])
        self.assertIn("frase 'uno', orden a voz->primer cuadro audible: n=1 p50 2.0", text)


class GateTests(unittest.TestCase):
    COUNTERS = MappingProxyType({"n": 24, "sin_audio": 0, "descartados": 0})

    # Write the analysis of each scenario and give whether the gate passes.
    def passes(self, analyses: dict[str, dict[str, Any]]) -> bool:
        with tempfile.TemporaryDirectory() as folder:
            for name, analysis in analyses.items():
                (Path(folder) / f"{name}.json").write_text(json.dumps(analysis))
            return load("gate-milestone1.py")["evaluate"](Path(folder))["pasa"]

    def analysis(self, scenario: str, **figures: dict[str, Any]) -> dict[str, Any]:
        return {
            "escenario": scenario,
            "sujetos": {
                "blindtext": dict(self.COUNTERS) | {"p50_ms": 5.0, "p95_ms": 8.0} | figures,
                "orca": dict(self.COUNTERS) | {"p50_ms": 50.0, "p95_ms": 80.0},
            },
        }

    def test_each_scenario_needs_its_own_figures(self) -> None:
        names = ("corte", "eco", "flecha")
        self.assertTrue(self.passes({name: self.analysis(name) for name in names}))
        self.assertFalse(self.passes({name: self.analysis("corte") for name in names}))
        for wrong in (
            {"n": 0},
            {"n": True},
            {"p50_ms": float("nan")},
            {"p95_ms": float("inf")},
            {"p50_ms": 9.0},
            {"p50_ms": 0},
            {"p95_ms": None},
        ):
            with self.subTest(wrong=wrong):
                analyses = {name: self.analysis(name) for name in names}
                self.assertFalse(self.passes(analyses | {"eco": self.analysis("eco", **wrong)}))

    # A few quick answers do not win a series whose other keys had none, and that is told.
    def test_the_keys_without_an_answer_are_told(self) -> None:
        gate = load("gate-milestone1.py")
        for counters, passes in (
            ((24, 0, 0), True),
            ((23, 1, 0), True),
            ((1, 23, 0), False),
            ((20, 0, 4), True),
            ((2, 0, 22), False),
            ((2, None, 0), False),
        ):
            figures = dict(zip(("n", "sin_audio", "descartados"), counters))
            with self.subTest(figures=figures), tempfile.TemporaryDirectory() as folder:
                for name in gate["SCENARIOS"]:
                    text = json.dumps(self.analysis(name, **(figures if name == "eco" else {})))
                    (Path(folder) / f"{name}.json").write_text(text)
                outcome = gate["evaluate"](Path(folder))
                self.assertEqual(outcome["pasa"], passes)
                if None not in counters:
                    told = outcome["escenarios"]["eco"]["blindtext"]
                    self.assertEqual(told["sin_audio"], counters[1])
                    _, text = printed(gate["spoken_text"], outcome)
                    self.assertEqual("faltan respuestas" in text, not passes)


class RecorderTests(unittest.TestCase):
    # Two readings that come at once: the second one cannot have been before the end of the first.
    def test_the_hours_never_go_back(self) -> None:
        tool = load("recording-sink.py")
        sound, silence = struct.pack("<ff", 0.5, 0.5), bytes(8)
        for gap, is_doubtful in ((1 * MS, True), (1024 * 1000 * MS // 48_000, False)):
            output = io.StringIO()
            segments = tool["Segments"](48, output)
            segments.traverse(silence * 1023 + sound, 10_000 * MS, 1024)
            segments.traverse(sound + silence * 1023, 10_000 * MS + gap, 1024)
            line = output.getvalue()
            hours = [int(part.split("=")[1]) for part in line.split()[1:3]]
            with self.subTest(gap=gap):
                self.assertLess(hours[0], hours[1])
                self.assertEqual("dudoso=1" in line, is_doubtful)

    # The same first frame with sound has one time, in the blocks and in the segments.
    def test_blocks_and_segments_have_the_same_clock(self) -> None:
        tool = load("recording-sink.py")
        for frames, first in ((1024, 0), (1024, 700), (2500, 1024), (2500, 2300)):
            with self.subTest(frames=frames, first=first):
                data = bytes(first * 8) + struct.pack("<ff", 0.5, 0.5) * (frames - first)
                now = 10_000_000_000
                blocks = list(tool["blocks_of_reading"](data, now, 1024))
                sounding = blocks[0][0] + blocks[0][2] * 1_000_000_000 // 48_000
                segments = tool["Segments"](48, io.StringIO())
                segments.traverse(data, now, frames)
                self.assertLessEqual(abs(segments.start - sounding), 1)
                self.assertLessEqual(abs(segments.end - tool["frames_ns"](1) - now), 1)

    # Record with a substitute of pw-cat, and stop the recorder when it is ready.
    def record(self, source: str, stop: bool) -> tuple[Any, Any]:
        with tempfile.TemporaryDirectory() as folder:
            substitute = Path(folder) / "pw-cat"
            substitute.write_text(f"#!{sys.executable}\n{source}")
            substitute.chmod(0o755)
            recorder = subprocess.Popen(
                [
                    sys.executable,
                    str(SCRIPTS / "recording-sink.py"),
                    str(Path(folder) / "blocks"),
                    "--cierre-estricto",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                text=True,
                env=os.environ | {"PATH": f"{folder}:{os.environ['PATH']}"},
            )
            try:
                # one that never says that it is ready does not hold the tests
                self.assertTrue(select.select([recorder.stdout], [], [], 20)[0], "it is not ready")
                ready = recorder.stdout.readline()
                if stop:
                    recorder.terminate()
                return ready, recorder.wait(timeout=10)
            finally:
                recorder.kill()
                recorder.stdout.close()
                recorder.wait()

    # The bytes of half a frame are normal when a live recording stops. An early end is not.
    def test_a_strict_end_allows_half_a_frame(self) -> None:
        write = "import sys, time\nsys.stdout.buffer.write(bytes(801))\nsys.stdout.buffer.flush()\n"
        self.assertEqual(self.record(write + "time.sleep(30)\n", True), ("listo\n", 0))
        self.assertEqual(self.record(write, False), ("listo\n", 1))

    # The probe of Piper starts this recorder, and looks for the node that it opens.
    def test_the_piper_probe_starts_the_recorder(self) -> None:
        probe = load("probe-piper-output-null.py")
        self.assertEqual(probe["RECORDER_SCRIPT"], SCRIPTS / "recording-sink.py")
        self.assertIn(f"node.name={probe['RECORDER']}", probe["RECORDER_SCRIPT"].read_text())


class ComparisonTests(unittest.TestCase):
    def command(self, folder: Path, clock_ns: int) -> list[str]:
        return [
            sys.executable,
            str(SCRIPTS / "compare-steps.py"),
            "--orca-debug",
            str(folder / "orca"),
            "--pasos-orca",
            str(folder / "steps"),
            "--reloj-ns",
            str(clock_ns),
            "--dichos",
            str(folder / "said"),
            "--pasos",
            str(folder / "steps"),
            "--salida",
            str(folder / "report"),
        ]

    # The same phrase answers two keys, one of them already in the next day.
    def test_a_phrase_belongs_to_the_step_of_its_time(self) -> None:
        midnight = int(datetime(2026, 3, 4).timestamp()) * 1_000_000_000
        answer = "Lista, elemento seleccionado"
        steps = {"ir-a-lista": 5000 * MS, "donde-estoy-lista": 9000 * MS}
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            (folder / "steps").write_text(
                "".join(f"{time} {name}\n" for name, time in steps.items())
            )
            (folder / "orca").write_text(
                "23:59:58 - SPEECH OUTPUT: 'antes'{}\n"
                "23:59:59.200000 - SPEECH OUTPUT: 'Lista, elemento seleccionado'{}\n"
                "00:00:03.300000 - SPEECH OUTPUT: 'Lista, elemento seleccionado'{}\n"
            )
            (folder / "said.times").write_text(
                "".join(f"{time + 100 * MS}\t{answer}\n" for time in steps.values())
            )
            subprocess.run(self.command(folder, midnight - 6000 * MS), check=True)
            report = (folder / "report").read_text()
        said = "  - Lista, elemento seleccionado\n"
        for name in steps:
            self.assertIn(f"## {name}\n\norca:\n{said}\nblindtext:\n{said}", report)
        self.assertIn("## antes del recorrido\n\norca:\n  - antes\n", report)

    # A reader that said nothing is a result. One without a journal is a run that did not end.
    def test_a_missing_journal_is_not_silence(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            (folder / "orca").write_text("10:00:00.1 - SPEECH OUTPUT: 'uno'{}\n")
            (folder / "steps").write_text("1000 ir-a-lista\n")
            command = self.command(folder, 0)
            missing = subprocess.run(command, capture_output=True, text=True, check=False)
            self.assertEqual((missing.returncode, (folder / "report").exists()), (1, False))
            self.assertIn("said", missing.stderr)
            (folder / "said.times").write_text("")
            subprocess.run(command, check=True)
            self.assertIn("blindtext:\n  (nada)", (folder / "report").read_text())


if __name__ == "__main__":
    unittest.main()
