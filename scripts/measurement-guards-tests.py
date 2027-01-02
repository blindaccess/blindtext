"""Check that the measuring programs refuse what they have not measured."""

import importlib.util
import json
import math
import os
import resource
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from array import array
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

from fifo_orders import send_order
from lib.script_tests import with_deadline

SCRIPTS = Path(__file__).resolve().parent


# Load a program whose name has hyphens.
def load(name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), SCRIPTS / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


MS = 1_000_000


# Nobody reads, then somebody does, then nobody takes a long order.
def case_nobody_reads(fifo: Path, send: Callable[..., None]) -> None:
    case = unittest.TestCase()
    with case.assertRaises(OSError):
        send(str(fifo), "tecla ff54", 0.1)
    reader = os.open(fifo, os.O_RDONLY | os.O_NONBLOCK)
    send(str(fifo), "tecla ff54", 1)
    case.assertEqual(os.read(reader, 100), b"tecla ff54\n")
    with case.assertRaises(TimeoutError):
        send(str(fifo), "x" * 200_000, 0.1)
    os.close(reader)


# The keyboard opens its side after the order has been given.
def case_opens_later(fifo: Path, send: Callable[..., None]) -> None:
    received = []
    keyboard = threading.Timer(0.1, lambda: received.append(fifo.read_text()))
    keyboard.daemon = True
    keyboard.start()
    send(str(fifo), "texto", 5)
    keyboard.join(2)
    unittest.TestCase().assertEqual(received, ["texto\n"])


# The two ways of breaking the order that its tests have to notice.
def send_blocking(fifo: str, order: str, _seconds: float) -> None:
    Path(fifo).write_text(order + "\n")


def send_nothing(_fifo: str, _order: str, _seconds: float) -> None:
    pass


CASES = {"nobody-reads": case_nobody_reads, "opens-later": case_opens_later}
SENDERS = {"real": send_order, "blocking": send_blocking, "nothing": send_nothing}


class MeasurementGuardTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    # A pause between words is not a cut if the voice is still there when the focus changes.
    def test_a_voice_that_goes_on_was_not_cut(self) -> None:
        measure = load("analyze-external-measurement").measure_cutoff_segments
        blocks = [(first * MS,) * 3 for first in range(80, 660, 10)]
        cut = [(80 * MS, 120 * MS)]
        for spans, end in (
            (cut, 120 * MS),
            ([*cut, (150 * MS, 650 * MS)], None),
            ([*cut, (150 * MS, 560 * MS)], None),
        ):
            [(_, measured, _)] = measure([{"ns": 100 * MS}], spans, blocks, [600 * MS])
            self.assertEqual(measured, end)

    # An arrow without sound counts as missing, and a limit takes the first keys.
    def test_an_arrow_without_sound_is_counted(self) -> None:
        marks = []
        for cause, sound in ((1, True), (2, False), (3, True)):
            for name, after in (
                ("tecla_llegada", 0),
                ("evento_recibido", 5),
                ("primer_cuadro_audible", 20),
            ):
                if sound or name != "primer_cuadro_audible":
                    marks.append(f"marca: causa={cause} nombre={name} nanos={cause * 1000 + after}")
        prefix = self.folder / "series"
        Path(f"{prefix}.interno").write_text("\n".join(marks) + "\n")
        arrow = load("analyze-external-measurement").arrow_internal
        self.assertEqual(arrow(str(prefix), 2), ([20], 1))
        self.assertEqual(arrow(str(prefix)), ([20, 20], 1))

    # The marks inside one reader do not win against the sound of the other one.
    def test_internal_marks_do_not_pass_the_gate(self) -> None:
        gate = load("gate-milestone1")
        for scenario in gate.SCENARIOS:
            counters = {"n": 5, "sin_audio": 0, "descartados": 0}
            fast, slow = (counters | {"p50_ms": value, "p95_ms": value} for value in (1.0, 9.0))
            (self.folder / f"{scenario}.json").write_text(
                json.dumps({"escenario": scenario, "sujetos": {"blindtext": fast, "orca": slow}})
            )
        self.assertTrue(gate.evaluate(self.folder)["pasa"])
        path = self.folder / "flecha.json"
        data = json.loads(path.read_text())
        data["sujetos"]["blindtext"]["fuente"] = "marcas_internas"
        path.write_text(json.dumps(data))
        outcome = gate.evaluate(self.folder)
        self.assertEqual((outcome["pasa"], outcome["faltan"]), (False, ["flecha"]))

    # A margin that is not a number lets any latency pass.
    def test_the_margins_are_numbers(self) -> None:
        gate = load("latency_gate")
        gate.validate_margins(0.1, 1000, 5)
        for margins in (
            (math.nan, 1, 1),
            (math.inf, 1, 1),
            (-0.1, 1, 1),
            (0.1, -1, 1),
            (0.1, 1, 0),
        ):
            with self.subTest(margins=margins), self.assertRaises(gate.ErrorGate):
                gate.validate_margins(*margins)

    # Zero has two signs and none of them sounds.
    def test_a_negative_zero_is_silence(self) -> None:
        sink = load("recording-sink")
        clean = sink.without_negative_zeros(array("f", [0.0, -0.0, -0.0, 0.0] * 8).tobytes())
        self.assertEqual(list(sink.blocks_of_reading(clean, 1_000_000_000, 16)), [])
        sound = array("f", [-0.0, 0.5, -0.5, 0.0]).tobytes()
        self.assertEqual(
            list(array("f", sink.without_negative_zeros(sound))), [0.0, 0.5, -0.5, 0.0]
        )
        for wrong in (math.nan, math.inf):
            with self.assertRaises(ValueError):
                sink.without_negative_zeros(array("f", [wrong, 0.0]).tobytes())

    # A run without tests proves nothing.
    def test_no_test_is_not_a_success(self) -> None:
        report = self.folder / "report"
        empty = "test result: ok. 0 passed; 0 failed; 0 ignored;\n"
        for text, status in (
            (empty * 2, 1),
            (empty * 2 + empty.replace("0 passed", "1 passed"), 0),
        ):
            report.write_text(text)
            run = subprocess.run(
                ["python3", SCRIPTS / "check-tests.py", report], check=False, capture_output=True
            )
            self.assertEqual(run.returncode, status)

    # Run a case of the keyboard apart: one that hangs is killed and collected.
    def run_case(self, name: str, sender: str, seconds: float) -> int | None:
        fifo = self.folder / f"keyboard-{name}-{sender}"
        os.mkfifo(fifo)
        command = [sys.executable, "-B", __file__, "--case", name, sender, str(fifo)]
        try:
            run = subprocess.run(
                command, check=False, capture_output=True, text=True, timeout=seconds
            )
        except subprocess.TimeoutExpired:
            return None
        return run.returncode

    # A keyboard that has ended, or that does not read, does not hold the test.
    def test_an_order_that_nobody_reads_is_an_error(self) -> None:
        self.assertEqual(self.run_case("nobody-reads", "real", 20), 0)

    # The keyboard may open its side a moment later.
    def test_an_order_waits_for_the_keyboard(self) -> None:
        self.assertEqual(self.run_case("opens-later", "real", 20), 0)

    # A broken order fails in bounded time, whether it hangs or returns without opening.
    def test_a_broken_order_does_not_hold_the_tests(self) -> None:
        self.assertIsNone(self.run_case("nobody-reads", "blocking", 3))
        for name in CASES:
            with self.subTest(name=name):
                self.assertEqual(self.run_case(name, "nothing", 20), 1)

    # A focus answers only the key before it, also when the limit leaves the next one out.
    def test_a_focus_answers_one_arrow(self) -> None:
        marks = [(1, "tecla_llegada", 10), (2, "tecla_llegada", 20)]
        marks += [(3, "evento_recibido", 30), (3, "primer_cuadro_audible", 40)]
        prefix = self.folder / "series"
        Path(f"{prefix}.interno").write_text(
            "".join(f"marca: causa={c} nombre={n} nanos={t}\n" for c, n, t in marks)
        )
        arrow = load("analyze-external-measurement").arrow_internal
        self.assertEqual(arrow(str(prefix)), ([20], 1))
        self.assertEqual(arrow(str(prefix), 1), ([], 1))
        # the comparison with the outside and the templates follow the same rule
        internal = Path(f"{prefix}.interno")
        with internal.open("a") as output:
            output.write('dicho: causa=3 frase="Elemento 3"\n')
        tool = load("analyze-external-measurement")
        self.assertEqual(list(tool.read_internal_arrow(str(internal)).values()), [(20, 40)])
        self.assertEqual(tool.phrases_per_arrow(str(internal)), ["Elemento 3"])
        with internal.open("a") as output:
            for cause, name, nanos in ((4, "tecla_llegada", 1), (5, "evento_recibido", 2)):
                output.write(f"marca: causa={cause} nombre={name} nanos={nanos}\n")
            output.write('dicho: causa=5 frase="Elemento 1"\n')
        phrases = tool.phrases_per_arrow(str(internal))
        self.assertEqual(phrases, ["Elemento 1", None, "Elemento 3"])

    # A block that starts before the event may have its first sound after it, which is the answer.
    def test_the_answer_is_not_an_earlier_sound(self) -> None:
        tool = load("analyze-external-measurement")
        event = 1000 * MS
        start = event - 5 * MS
        for first_frame, sounding, is_earlier in ((480, event + 5 * MS, False), (100, None, True)):
            path = self.folder / "series.bloques"
            path.write_text(f"bloque ns={start} cuadros=1024 primera={first_frame} ultima=1023\n")
            blocks, _ = tool.read_blocks(str(path))
            [(_, audible, was_earlier)] = tool.measure_first([{"ns": event}], blocks)
            with self.subTest(first_frame=first_frame):
                self.assertEqual((audible, was_earlier), (sounding, is_earlier))

    # The hour of a doubtful sound is nobody's answer.
    def test_a_doubtful_sound_is_left_out(self) -> None:
        path = self.folder / "series.tramos"
        path.write_text(
            "tramo ns_inicio=1 ns_fin=5\ntramo ns_inicio=9 ns_fin=7\n"
            "tramo ns_inicio=11 ns_fin=15 dudoso=1\n"
        )
        read = load("analyze-external-measurement").read_segments
        self.assertEqual(read(str(path)), [(1, 5)])

    # The end of the recording is not the end of the voice.
    def test_the_end_of_the_recording_is_not_a_cut(self) -> None:
        tool = load("analyze-external-measurement")
        blocks = [(first * MS, first * MS, first * MS) for first in range(80, 120, 10)]
        span = f"tramo ns_inicio={80 * MS} ns_fin={120 * MS}"
        for mark, end in (("", 120 * MS), (" incompleto=1", None)):
            path = self.folder / "series.tramos"
            path.write_text(f"{span}{mark}\n")
            spans = tool.read_segments(str(path))
            [(_, measured, _)] = tool.measure_cutoff_segments(
                [{"ns": 100 * MS}], spans, blocks, [600 * MS]
            )
            self.assertEqual(measured, end)

    # Run the reservation of a name, with a limit in case it retries for ever.
    def reserve(self, prefix: str) -> subprocess.CompletedProcess[str]:
        command = f'. "{SCRIPTS}/lib/reserve_prefix.sh"; reserve_prefix "$1"'
        return subprocess.run(
            ["sh", "-c", command, "sh", prefix],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
        )

    # The brackets of a label are not a pattern, and the report that was there is kept.
    def test_a_label_is_not_a_pattern(self) -> None:
        report = self.folder / "A[1]-1.txt"
        report.write_text("kept")
        run = self.reserve(f"{self.folder}/A[1]")
        self.assertEqual(run.stdout, f"{self.folder}/A[1]-2\n")
        self.assertEqual(report.read_text(), "kept")

    # A name that is too long never fits, so the series ends without measuring.
    def test_a_name_that_cannot_be_made_ends_the_series(self) -> None:
        label = "a" * 250
        self.assertEqual(self.reserve(f"{self.folder}/{label}").returncode, 1)
        scripts = self.folder / "scripts"
        (scripts / "lib").mkdir(parents=True)
        for name in ("measure-speak-focus-series.sh", "lib/reserve_prefix.sh"):
            shutil.copy(SCRIPTS / name, scripts / name)
        (scripts / "speak-focus-tests.sh").write_text('#!/bin/sh\n: >"$0.ran"\n')
        (scripts / "speak-focus-tests.sh").chmod(0o755)
        run = subprocess.run(
            ["sh", scripts / "measure-speak-focus-series.sh", self.folder, f"{label}@x@"],
            check=False,
            capture_output=True,
            text=True,
            timeout=10,
        )
        self.assertEqual(run.returncode, 1, run.stderr)
        self.assertIn("could not create", run.stderr)
        self.assertFalse((scripts / "speak-focus-tests.sh.ran").exists())

    # A gap in the numbers does not give the files of another series, and two runs share none.
    def test_each_series_has_its_own_files(self) -> None:
        for name in ("orca-1.bloques", "orca-3.bloques"):
            (self.folder / name).write_text("kept")
        command = f'. "{SCRIPTS}/lib/reserve_prefix.sh"; reserve_prefix "{self.folder}/orca"'
        runs = [
            subprocess.Popen(["sh", "-c", command], stdout=subprocess.PIPE, text=True)
            for _ in range(2)
        ]
        try:
            given = {Path(run.communicate(timeout=20)[0].strip()).name for run in runs}
        finally:
            for run in runs:
                run.kill()
                run.wait()
        self.assertEqual(given, {"orca-2", "orca-4"})
        self.assertEqual((self.folder / "orca-3.bloques").read_text(), "kept")

    # A rule is a small file: neither a pipe that nobody writes to nor a huge file is read whole.
    @with_deadline(30)
    def test_only_a_small_file_is_a_rule(self) -> None:
        # a reading without a limit fails at once, instead of taking the memory of the computer
        if sys.platform == "linux":
            resource.setrlimit(resource.RLIMIT_AS, (1 << 30, 1 << 30))
        read_rule = load("udev-rule-tests").read_rule
        with tempfile.TemporaryDirectory() as folder:
            rule, pipe, huge = (Path(folder) / name for name in ("rule", "pipe", "huge"))
            rule.write_bytes(b"x" * 65536)
            self.assertEqual(read_rule(rule), rule.read_bytes())
            os.mkfifo(pipe)
            with huge.open("wb") as output:
                output.truncate(1 << 32)
            for wrong in (pipe, huge):
                with self.subTest(wrong=wrong), self.assertRaises(RuntimeError):
                    read_rule(wrong)

    # A later rule that corrects the candidate does not make it right.
    def test_a_rule_answers_for_its_own_permissions(self) -> None:
        analyze = load("udev-rule-tests").analyze
        candidate = Path("/etc/udev/rules.d/71-candidate.rules")
        case = {
            "clase": "teclado",
            "ruta": "/sys/devices/input7/event7",
            "nodo": "/dev/input/event7",
        }
        properties = (
            "DEVPATH=/devices/input7/event7\nDEVNAME=/dev/input/event7\nID_INPUT_KEYBOARD=1\n"
        )
        later = "/usr/lib/udev/rules.d/90-later.rules:1 MODE 0640"
        for mode, others, is_right in (
            ("0640", [], True),
            ("0600", [], False),
            ("0600", [later], False),
        ):
            trace = [
                f"Reading rules file: {candidate}",
                f"{candidate}:1 GROUP readers(77)",
                f"{candidate}:1 MODE {mode}",
                *others,
            ]
            with self.subTest(mode=mode, others=others):
                if is_right:
                    analyze((properties, "\n".join(trace)), case, candidate, 77)
                else:
                    with self.assertRaisesRegex(Exception, "propia MODE"):
                        analyze((properties, "\n".join(trace)), case, candidate, 77)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--case"]:
        CASES[sys.argv[2]](Path(sys.argv[4]), SENDERS[sys.argv[3]])
    else:
        unittest.main()
