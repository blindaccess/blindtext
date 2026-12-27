#!/usr/bin/env python3
"""Check the programs that read the measurements, with small recordings and journals."""

import io
import json
import os
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile
import unittest


SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
MS = 1_000_000


# Load a script as a module, without running it.
def load(name):
    return runpy.run_path(str(SCRIPTS / name))


# Run a function that prints, and give its result and its text.
def printed(function, *arguments):
    text = io.StringIO()
    with redirect_stdout(text), redirect_stderr(text):
        result = function(*arguments)
    return result, text.getvalue()


class AnswerTests(unittest.TestCase):
    # Two keys and one sound after the second: the first key had no answer.
    KEYS = [{"n": 1, "ns": 100 * MS}, {"n": 2, "ns": 500 * MS}]

    def test_a_sound_answers_one_key(self):
        tool = load("analyze-external-measurement.py")
        spans = [(520 * MS, 900 * MS)]
        found = [start for _, start, _ in tool["measure_segments"](self.KEYS, spans)]
        self.assertEqual(found, [None, 520 * MS])
        blocks = [(510 * MS, 520 * MS, 530 * MS)]
        found = [start for _, start, _ in tool["measure_first"](self.KEYS, blocks)]
        self.assertEqual(found, [None, 520 * MS])

    # The key that is left out of the series still ends the answer of the last one.
    def test_a_key_out_of_the_series_also_ends_an_answer(self):
        tool = load("analyze-external-measurement.py")
        spans = [(520 * MS, 900 * MS)]
        found = tool["measure_segments"](self.KEYS[:1], spans, self.KEYS)
        self.assertIsNone(found[0][1])

    def test_a_shortcut_without_sound_does_not_take_the_next_one(self):
        tool = load("analyze-shortcuts.py")
        steps = [(90 * MS, "donde-estoy-1"), (490 * MS, "donde-estoy-2")]
        keys = [(100 * MS, 0xFF09), (500 * MS, 0xFF09)]
        status, text = printed(tool["where_i_am"], steps, keys, [(520 * MS, 900 * MS)])
        self.assertEqual(status, 0)
        self.assertIn("paso=donde-estoy-1 sin_audio", text)
        self.assertIn("n=1 p50_ms=20.00", text)

    # Two steps that begin close together do not share the only key that came.
    def test_a_key_belongs_to_one_step(self):
        tool = load("analyze-shortcuts.py")
        steps = [(0, "donde-estoy-1"), (200 * MS, "donde-estoy-2")]
        status, text = printed(tool["where_i_am"], steps, [(210 * MS, 0xFF09)], [(230 * MS, 300 * MS)])
        self.assertEqual(status, 0)
        self.assertIn("paso=donde-estoy-1 sin_tecla", text)
        self.assertIn("n=1 p50_ms=20.00", text)


class CutTests(unittest.TestCase):
    # A recording with a sound that starts at each of these times and lasts these milliseconds.
    def recording(self, folder, sounds):
        frames = bytearray(2000 * 48 * 8)
        for start, length in sounds:
            for frame in range(start * 48, (start + length) * 48):
                struct.pack_into("<ff", frames, frame * 8, 0.5, 0.5)
        (Path(folder) / "sound.pcm").write_bytes(frames)
        (Path(folder) / "sound.pcm.inicio").write_text("0\n")
        return str(Path(folder) / "sound.pcm")

    # The general script has one cut, and the other one numbers them. Each of them is measured.
    def test_each_cut_is_measured(self):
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


class SeriesTests(unittest.TestCase):
    # Each cause counts once for its phrase, and one without the order does not count.
    def test_a_phrase_counts_each_cause_once(self):
        marks = {1: ("evento_recibido", "orden_a_voz", "primer_pcm_escrito", "primer_cuadro_audible"),
                 2: ("evento_recibido", "primer_pcm_escrito", "primer_cuadro_audible")}
        lines = [f"marca: etapa=1 nombre={name} causa={cause} nanos={position * 1000}"
                 for cause, names in marks.items() for position, name in enumerate(names)]
        lines += [f'dicho: causa={cause} frase="uno"' for cause in marks]
        with tempfile.TemporaryDirectory() as folder:
            series = Path(folder) / "series.txt"
            series.write_text("\n".join(lines) + "\n")
            _, text = printed(load("analyze-speak-focus-series.py")["main"], [str(series)])
        self.assertIn("frase 'uno', orden a voz->primer cuadro audible: n=1 p50 2.0", text)


class GateTests(unittest.TestCase):
    # Write the analysis of each scenario and give whether the gate passes.
    def passes(self, analyses):
        with tempfile.TemporaryDirectory() as folder:
            for name, analysis in analyses.items():
                (Path(folder) / f"{name}.json").write_text(json.dumps(analysis))
            return load("gate-milestone1.py")["evaluate"](Path(folder))["pasa"]

    def analysis(self, scenario, **figures):
        return {"escenario": scenario, "sujetos": {
            "blindtext": {"n": 10, "p50_ms": 5.0, "p95_ms": 8.0} | figures,
            "orca": {"n": 10, "p50_ms": 50.0, "p95_ms": 80.0}}}

    def test_each_scenario_needs_its_own_figures(self):
        names = ("corte", "eco", "flecha")
        self.assertTrue(self.passes({name: self.analysis(name) for name in names}))
        self.assertFalse(self.passes({name: self.analysis("corte") for name in names}))
        for wrong in ({"n": 0}, {"n": True}, {"p50_ms": float("nan")}, {"p95_ms": float("inf")},
                      {"p50_ms": 9.0}, {"p50_ms": 0}, {"p95_ms": None}):
            with self.subTest(wrong=wrong):
                analyses = {name: self.analysis(name) for name in names}
                self.assertFalse(self.passes(analyses | {"eco": self.analysis("eco", **wrong)}))


class RecorderTests(unittest.TestCase):
    # The same first frame with sound has one time, in the blocks and in the segments.
    def test_blocks_and_segments_have_the_same_clock(self):
        tool = load("recording-sink.py")
        for frames, first in ((1024, 0), (1024, 700), (2500, 1024), (2500, 2300)):
            with self.subTest(frames=frames, first=first):
                data = bytes(first * 8) + struct.pack("<ff", 0.5, 0.5) * (frames - first)
                now = 10_000_000_000
                blocks = list(tool["blocks_of_reading"](data, now, 1024))
                sounding = blocks[0][0] + blocks[0][2] * 1_000_000_000 // 48_000
                state = {"inicio": None, "fin": 0, "silencio": 0}
                tool["traverse_segments"](data, now, frames, state, 48, io.StringIO())
                self.assertLessEqual(abs(state["inicio"] - sounding), 1)
                self.assertLessEqual(abs(state["fin"] - tool["frames_ns"](1) - now), 1)

    # Record with a substitute of pw-cat, and stop the recorder when it is ready.
    def record(self, source, stop):
        with tempfile.TemporaryDirectory() as folder:
            substitute = Path(folder) / "pw-cat"
            substitute.write_text(f"#!{sys.executable}\n{source}")
            substitute.chmod(0o755)
            recorder = subprocess.Popen(
                [sys.executable, str(SCRIPTS / "recording-sink.py"), str(Path(folder) / "blocks"), "--cierre-estricto"],
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
                env=os.environ | {"PATH": f"{folder}:{os.environ['PATH']}"})
            ready = recorder.stdout.readline()
            if stop:
                recorder.terminate()
            recorder.stdout.close()
            return ready, recorder.wait(timeout=10)

    # The bytes of half a frame are normal when a live recording stops. An early end is not.
    def test_a_strict_end_allows_half_a_frame(self):
        write = "import sys, time\nsys.stdout.buffer.write(bytes(801))\nsys.stdout.buffer.flush()\n"
        self.assertEqual(self.record(write + "time.sleep(30)\n", True), ("listo\n", 0))
        self.assertEqual(self.record(write, False), ("listo\n", 1))

    # The probe of Piper starts this recorder, and looks for the node that it opens.
    def test_the_piper_probe_starts_the_recorder(self):
        probe = load("probe-piper-output-null.py")
        self.assertEqual(probe["RECORDER_SCRIPT"], SCRIPTS / "recording-sink.py")
        self.assertIn(f"node.name={probe['RECORDER']}", probe["RECORDER_SCRIPT"].read_text())


class ComparisonTests(unittest.TestCase):
    # A reader that said nothing is a result. One without a journal is a run that did not end.
    def test_a_missing_journal_is_not_silence(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            (folder / "orca").write_text("10:00:00.1 - SPEECH OUTPUT: 'uno'{}\n")
            command = [sys.executable, str(SCRIPTS / "compare-steps.py"), "--orca-debug", str(folder / "orca"),
                       "--dichos", str(folder / "said"), "--salida", str(folder / "report")]
            missing = subprocess.run(command, capture_output=True, text=True, check=False)
            self.assertEqual((missing.returncode, (folder / "report").exists()), (1, False))
            self.assertIn("said", missing.stderr)
            (folder / "said").write_text("")
            subprocess.run(command, check=True)
            self.assertIn("blindtext:\n  (nada)", (folder / "report").read_text())


if __name__ == "__main__":
    unittest.main()
