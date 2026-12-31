#!/usr/bin/env python3
"""Check that a measurement ends on time, and that what it leaves is of this run and is whole."""

import importlib.util
import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

from lib.script_tests import LINUX, SCRIPTS, SLEEP, DesktopTests, ScriptTests
from pcm_tracking import VALUES_PHASE

# A program that ends when it is asked to, with this status, or that never does.
ENDS = f"trap 'exit {{}}' TERM; while :; do {SLEEP} 0.02; done"
STUBBORN = f"trap '' TERM; while :; do {SLEEP} 0.02; done"
# What the reader and the keyboard need of the ones that a test does not replace.
PYTHON = """case "$1" in
  -c | -) exec {python} "$@" ;;
  *recording-sink.py) {recorder} ;;
  *observer-focus-atspi.py) echo listo; {ends} ;;
  *gnome-virtual-keyboard.py) echo listo; trap : USR1; while :; do {sleep} 0.02; done ;;
  *test-application-gtk.py) {application} ;;
  *drive-keys.py) {driver} ;;
esac"""


@LINUX
class EndingTests(DesktopTests):
    def replace(self, **bodies: str) -> None:
        ends = ENDS.format(0)
        usual = {
            "recorder": f"echo listo; {ends}",
            "application": f'echo "1 fin" >>"$PASO_ARCHIVO"; {ends}',
            "driver": "exit 0",
        }
        text = PYTHON.format(python=sys.executable, sleep=SLEEP, ends=ends, **(usual | bodies))
        self.program("python3", text)

    # Whoever ignores the end is forced, and the measurement says so and fails.
    def test_nobody_holds_the_measurement_of_the_ancestors(self) -> None:
        self.copy("measure-ancestors.sh", "lib/session_processes.sh")
        note = 'echo "$$" >"$HOME/stubborn"; '
        for stubborn, bodies in (
            (None, {}),
            ("el grabador", {"recorder": f"{note}echo listo; {STUBBORN}"}),
            ("la aplicación", {"application": f'{note}echo "1 fin" >>"$PASO_ARCHIVO"; {STUBBORN}'}),
            ("el lector", {}),
        ):
            self.replace(**bodies)
            reader = note + STUBBORN if stubborn == "el lector" else ENDS.format(0)
            self.write(self.binary, reader)
            with self.subTest(stubborn=stubborn):
                output = self.measure("measure-ancestors.sh", status=int(stubborn is not None))
                if stubborn:
                    self.assertIn(f"{stubborn} no terminó", output)
                    self.assert_gone(int((self.home / "stubborn").read_text()))

    # Every key that was asked for is sent, and the reader and its watchers end when they are asked.
    def test_an_external_series_is_whole(self) -> None:
        self.copy("measure-external-focus.sh", "lib/session_processes.sh")
        desktop = (self.programs / "gnome-shell").read_text().partition("\n")[2]
        self.program("gnome-shell", f'[ "$1" != --version ] || exit 0\n{desktop}')
        for name in ("pipewire", "espeak-ng", "pw-dump", "pw-cli"):
            self.program(name, "exit 0")
        key = 'echo "orden ns=1 tecla=65289" >>"$TECLADO_EVENTOS"; '
        ready = 'echo "listo:"; '
        for driver, reader, recorder, status, said in (
            (key * 2, ENDS, ENDS, 0, "listo"),
            (key * 2 + "exit 1", ENDS, ENDS, 1, "falló el conductor"),
            (key, ENDS, ENDS, 1, "se mandaron 1 teclas de 2"),
            (key * 2 + STUBBORN, ENDS, ENDS, 1, "el conductor de teclas no terminó"),
            (key * 2, STUBBORN, ENDS, 1, "el lector no terminó"),
            (key * 2, ENDS, STUBBORN, 1, "un observador"),
        ):
            self.replace(driver=driver, recorder=f"echo listo; {recorder.format(0)}")
            self.write(self.binary, f'[ "$1" = diagnostico ] || exit 0\n{ready}{reader.format(0)}')
            with self.subTest(said=said):
                output = self.measure(
                    *("measure-external-focus.sh", "--sujeto", "blindtext", "--escenario", "tab"),
                    *("--eventos", 2, "--intervalo-teclas-ms", 0),
                    *("--aplicacion", f"{SLEEP} 0.5"),
                    status=status,
                    XDG_CONFIG_HOME=str(self.home),
                    XDG_DATA_HOME=str(self.home),
                )
                self.assertIn(said, output if status else "listo")

    # Each start waits for its own recorder, whatever the one before or an earlier run has left.
    def test_each_start_waits_for_its_recorder(self) -> None:
        self.copy("measure-reader-startup.sh", "lib/session_processes.sh")
        clock = f"{sys.executable} -c 'import time; print(time.monotonic_ns())'"
        # no start would pass with the record of another day
        (self.folder / "run-0.hilos").write_text("reader\n")
        for number in (0, -1):
            self.measure("measure-reader-startup.sh", "--repeticiones", number, status=2)
        for number in (1, 2):
            (self.folder / f"run-{number}.grabador").write_text("listo\n")
        self.write(self.binary, ENDS.format(0))
        self.replace(recorder=f'{SLEEP} 0.4; {clock} >>"$HOME/ready"; echo listo; {ENDS.format(0)}')
        # nobody spoke, and that is a failure of its own
        self.measure("measure-reader-startup.sh", "--repeticiones", 2, status=1)
        ready = [int(line) for line in (self.home / "ready").read_text().split()]
        started = [int((self.folder / f"run-{n}.exec").read_text()) for n in (1, 2)]
        self.assertEqual(len(ready), 2)
        for confirmed, start in zip(ready, started):
            self.assertGreater(start, confirmed)
        self.replace(recorder=f"echo listo; {ENDS.format(3)}")
        output = self.measure("measure-reader-startup.sh", "--repeticiones", 2, status=1)
        self.assertIn("el grabador falló en la repetición 1", output)

    # A reader that was killed keeps the status of its only end.
    def test_a_killed_reader_ends_once(self) -> None:
        self.copy("measure-text.sh", "lib/session_processes.sh")
        self.replace(
            application=f'echo "1 texto-ventana" >"$PASO_ARCHIVO"; {ENDS.format(0)}',
        )
        for event_signal, status in (("KILL", "137"), ("TERM", "0")):
            self.write(self.binary, ENDS.format(0))
            with self.subTest(event_signal=event_signal):
                self.measure("measure-text.sh", "--senal", event_signal, status=0)
                self.assertEqual((self.folder / "run.estado").read_text(), f"{status}\n")

    # A sound of the reader while the other one has the keyboard is a failure.
    def test_the_reader_is_silent_until_the_release(self) -> None:
        self.copy("coexistence-tests.sh", "lib/session-isolated.sh")
        self.write(self.binary, f'echo "$$" >"$HOME/reader"\n{ENDS.format(0)}')
        self.program(
            "gdbus",
            """case "$*" in
  *GetConnectionUnixProcessID*) echo "(uint32 $(cat "$HOME/reader"),)" ;;
  *) echo "(':1.5',)" ;;
esac""",
        )
        # the notice ends, and then neither a phrase nor the greeting goes over the other reader
        # nor is there a proof of the silence without the recording of that time
        absent = "sin_correlacion correlacion=0.1"
        unknown = "sin_datos (ventana fuera del audio)"
        for back, greeted, answer, status in (
            (5, 1, absent, 0),
            (1, 1, absent, 1),
            (5, 2, absent, 1),
            (5, 1, unknown, 1),
        ):
            block = self.folder / "block.py"
            block.write_text(
                "import sys, time\n"
                f"sound = time.monotonic_ns() - {back} * 10**9\n"
                "open(sys.argv[1], 'w').write(f'bloque ns={sound} cuadros=1\\n')\n"
            )
            self.program(
                "python3",
                f"""case "$1 $2" in
  *monotonic_ns*) exec {sys.executable} "$@" ;;
  *recording-sink.py*) echo listo; trap '{sys.executable} {block} "$2"; exit 0' TERM
    while :; do {SLEEP} 0.02; done ;;
  *fork-name.py*) echo "reclamado: $2 1"; {ENDS.format(0)} ;;
  *correlate-phrase.py*) echo >>"$HOME/asked"
    [ "$(wc -l <"$HOME/asked")" -gt {greeted} ] || {{ echo "inicio_ns=5 correlacion=0.9"; exit; }}
    echo "{answer}"; exit 1 ;;
esac""",
            )
            (self.home / "asked").unlink(missing_ok=True)
            with self.subTest(back=back, greeted=greeted, answer=answer):
                output = self.measure("coexistence-tests.sh", status=status)
                self.assertIn(f"justo antes de soltar: {int(back == 1)}", output)

    # The number of restarts is a number, and all of them are in the report.
    def test_every_restart_is_in_the_report(self) -> None:
        self.copy("measure-restart.sh", "lib/session_processes.sh")
        for option in ("--repeticiones", "--panicos"):
            for wrong in ("x", "", "-1"):
                with self.subTest(option=option, wrong=wrong):
                    output = self.measure("measure-restart.sh", option, wrong, status=2)
                    self.assertIn("número inválido", output)


@LINUX
class OutputTests(ScriptTests):
    # Neither the report nor its notes are a program under another name.
    def test_an_accessibility_report_is_never_the_program(self) -> None:
        self.copy("atspi-event-tests.sh", "atspi-tree-tests.sh", "lib/session-isolated.sh")
        self.program("dbus-run-session", ': >"$HOME/started"')
        for script in ("atspi-event-tests.sh", "atspi-tree-tests.sh"):
            library = self.scripts / "lib/session-isolated.sh"
            for source, name in (
                (self.binary, "report"),
                (self.binary, "report.notas"),
                (library, "report.notas"),
            ):
                link = self.folder / name
                kept = source.read_bytes()
                os.link(source, link)
                with self.subTest(script=script, source=source.name, name=name):
                    places = ("--binario", self.binary, "--salida", self.folder / "report")
                    self.assertIn("no puede apuntar", self.run_script(script, *places, status=2))
                    self.assertEqual(source.read_bytes(), kept)
                    self.assertFalse((self.home / "started").exists())
                link.unlink()

    # The session of the check never looks for the applications of the real desktop.
    def test_the_address_of_the_desktop_is_not_inherited(self) -> None:
        self.copy("atspi-event-tests.sh", "atspi-tree-tests.sh", "lib/session-isolated.sh")
        note = 'echo "${AT_SPI_BUS_ADDRESS-none}" >>"$HOME/address"'
        self.program("dbus-run-session", f"{note}; exit 1")
        self.program("timeout", 'shift; exec "$@"')
        for script in ("atspi-event-tests.sh", "atspi-tree-tests.sh"):
            places = ("--binario", self.binary, "--salida", self.folder / "report")
            address = {"AT_SPI_BUS_ADDRESS": "unix:path=/desktop"}
            (self.home / "address").unlink(missing_ok=True)
            with self.subTest(script=script):
                self.run_script(script, *places, status=1, **address)
                said = (self.home / "address").read_text().split()
                self.assertEqual(set(said), {"none"})

    # The tree is asked as many times as it was said, and no more.
    def test_the_attempts_have_an_end(self) -> None:
        self.copy("atspi-tree-tests.sh", "lib/session-isolated.sh")
        self.program("dbus-run-session", 'echo x >>"$HOME/started"; exit 1')
        self.program("timeout", 'shift; exec "$@"')
        places = ("--binario", self.binary, "--salida", self.folder / "report")
        for wrong in ("x", "", "-1", "100"):
            self.run_script("atspi-tree-tests.sh", *places, "--intentos", wrong, status=2)
        self.assertFalse((self.home / "started").exists())
        self.run_script("atspi-tree-tests.sh", *places, "--intentos", "2", status=1)
        self.assertEqual((self.home / "started").read_text().split(), ["x", "x"])

    # Notes that lead to a report that does not exist yet would be erased by it.
    def test_a_link_to_a_report_that_is_coming_is_refused(self) -> None:
        self.copy("atspi-event-tests.sh", "atspi-tree-tests.sh", "lib/session-isolated.sh")
        self.program("dbus-run-session", ': >"$HOME/started"')
        temporary = self.folder / "temporary"
        temporary.mkdir()
        (self.folder / "report.notas").symlink_to(self.folder / "report")
        for script in ("atspi-event-tests.sh", "atspi-tree-tests.sh"):
            places = ("--binario", self.binary, "--salida", self.folder / "report")
            output = self.run_script(script, *places, status=2, TMPDIR=str(temporary))
            self.assertIn("no puede apuntar", output)
            self.assertEqual(list(temporary.iterdir()), [])
            self.assertFalse((self.home / "started").exists())

    # The figures of an earlier launch are not the ones of a launch that failed.
    def test_a_summary_only_has_this_launch(self) -> None:
        self.copy("measure-toolkit-round-trips.sh", "summarize-toolkit-trips.py")
        self.shorten_waits()
        self.program("flock", 'shift 2\nexec "$@"')
        self.write(
            self.scripts / "measure-external-focus.sh",
            """[ "$RUN" = good ] || { echo "error: falta el binario"; exit 2; }
while [ "$1" != --salida ]; do shift; done
: >"$2.teclas" """,
        )
        figures = '{"n": 1, "p50_ms": 1, "p95_ms": 1, "p99_ms": 1, "max_ms": 1, "min_ms": 1}'
        analyzer = self.scripts / "analyze-external-measurement.py"
        analyzer.write_text(f'print(\'{{"sujetos": {{"x": {figures}}}}}\')\n')
        results = self.folder / "results"
        # there are forty rows, and the arrows start on the first one
        arguments = ("measure-toolkit-round-trips.sh", results, "--binario", self.binary)
        for traversal, keys in (("flecha", 40), ("tab", 0), ("tab", "x")):
            with self.subTest(traversal=traversal, keys=keys):
                options = ("--recorridos", traversal, "--teclas", keys)
                self.run_script(*arguments, *options, status=2)
        self.assertFalse(results.exists())
        # the outer limit leaves room for every key
        self.program("timeout", 'echo "$1" >>"$HOME/limits"\nshift\nexec "$@"')
        options = ("--toolkits", "gtk4", "--recorridos", "tab", "--sujetos", "orca")
        self.run_script(*arguments, *options, "--teclas", 100, status=0, RUN="good")
        self.assertGreaterEqual(int((self.home / "limits").read_text()), 700)
        for run, status in (("good", 0), ("bad", 1)):
            with self.subTest(run=run):
                self.run_script(
                    *("measure-toolkit-round-trips.sh", results, "--binario", self.binary),
                    *("--toolkits", "gtk4", "--recorridos", "tab", "--sujetos", "orca"),
                    status=status,
                    RUN=run,
                )
                output = self.run_script(
                    "summarize-toolkit-trips.py", results, status=status, shell=sys.executable
                )
                self.assertEqual("p50 1.00" in output, run == "good")
                self.assertEqual("gtk4-tab-orca: falló" in output, run == "bad")


class RecoveryTests(unittest.TestCase):
    # Half a frame is normal while a recording grows, and a failure when it has ended.
    def test_the_last_reading_is_strict(self) -> None:
        path = SCRIPTS / "pipewire-recovery-tests.py"
        spec = importlib.util.spec_from_file_location("recovery", path)
        module = importlib.util.module_from_spec(spec)
        sys.modules[spec.name] = module
        spec.loader.exec_module(module)
        trial = object.__new__(module.TrialRecovery)
        whole = struct.pack("<ff", *VALUES_PHASE[0]) * 512
        with tempfile.TemporaryDirectory() as folder:
            capture = {"archivo": Path(folder) / "capture"}
            for data, growing, ended in (
                (whole, 512, 512),
                (whole + b"\0", 512, None),
                (whole[:-8], 0, None),
                (b"", 0, None),
            ):
                capture["archivo"].write_bytes(data)
                with self.subTest(size=len(data)):
                    self.assertEqual(trial.pcm_new(capture, 1), growing)
                    if ended is None:
                        with self.assertRaises(module.ErrorCapture):
                            trial.pcm_new(capture, 1, final=True)
                    else:
                        self.assertEqual(trial.pcm_new(capture, 1, final=True), ended)


if __name__ == "__main__":
    unittest.main()
