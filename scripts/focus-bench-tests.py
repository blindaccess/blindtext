#!/usr/bin/env python3
"""Check the benches of the focus: what they measure, how they end and when they fail."""

import json
import re
import shutil
import sys
import unittest
from pathlib import Path

from lib.script_tests import DESKTOP, LINUX, SCRIPTS, SLEEP, ScriptTests

# A reader of the diagnostics that says how many focuses it had when it is asked to end.
READER = f"""trap 'echo "hablar_foco_fin: focos=$FOCUSES viajes=0"; exit 0' TERM
echo "$$" >"$HOME/reader"
echo listo:
while :; do {SLEEP} 0.05; done"""
# A process that does not end when it is asked to.
STUBBORN = f"""trap "" TERM
echo "$$" >"$HOME/{{}}"
echo listo:
while :; do {SLEEP} 0.05; done"""
# The parts of GTK that the test application uses, with a clock of their own.
TOOLKIT = """import heapq, sys
class GLib:
    now, order, queue = 0, 0, []
    @classmethod
    def timeout_add(cls, delay, function, *arguments):
        cls.order += 1
        heapq.heappush(cls.queue, (cls.now + delay, cls.order, delay, function, arguments))
class Widget:
    def __init__(self, **_): pass
    def __getattr__(self, _): return lambda *_: None
    def grab_focus(self): print("focus", GLib.now)
class Application(Widget):
    def connect(self, _, activate): self.activate = activate
    def quit(self): GLib.queue.clear()
    def run(self, _):
        self.activate(self)
        while GLib.queue:
            GLib.now, _, delay, function, arguments = heapq.heappop(GLib.queue)
            if function(*arguments): GLib.timeout_add(delay, function, *arguments)
# A row takes its label in another way in each version.
class Row:
    def update_property(self, *_): pass
setattr(Row, "add" if sys.argv[1] == "3" else "set_child", lambda *_: print("row"))
class Gtk:
    Application, ApplicationWindow, Button = Application, Widget, Widget
    Box = Label = ListBox = Window = Widget
    ListBoxRow, AccessibleProperty, Orientation, SelectionMode = Row, Widget(), Widget(), Widget()
    main = main_quit = staticmethod(lambda: None)
"""


@LINUX
class SpeakFocusTests(ScriptTests):
    # Prepare a desktop where only the application and the reader matter.
    def setUp(self) -> None:
        super().setUp()
        self.copy("speak-focus-tests.sh")
        self.shorten_waits()
        self.runtime = self.folder / "runtime"
        self.report = self.folder / "report.txt"
        self.program("gsettings", "exit 0")
        self.program("gnome-shell", DESKTOP)
        self.link("exit 0")

    # The programs of Python that the bench starts.
    def link(self, body: str) -> None:
        self.program(
            "python3",
            f"""case "$1" in
  *gnome-virtual-keyboard.py) echo listo; trap : USR1 USR2; while :; do {SLEEP} 0.05; done ;;
  *link-null-stream.py) {body} ;;
  *test-application-gtk.py) echo "$INTERVALO_MS $3" >"$HOME/application" ;;
esac""",
        )

    def bench(
        self, *arguments: object, status: int, reader: str = READER, **environment: str
    ) -> str:
        shutil.rmtree(self.runtime, ignore_errors=True)
        self.runtime.mkdir()
        self.write(self.binary, reader)
        places = ("--interno", "--binario", self.binary, "--salida", self.report)
        environment = {"XDG_RUNTIME_DIR": str(self.runtime), "FOCUSES": "1"} | environment
        return self.run_script(
            "speak-focus-tests.sh", *places, *arguments, status=status, **environment
        )

    # The interval that is asked for reaches the application, which has time for every event.
    def test_the_interval_reaches_the_application(self) -> None:
        for focuses, status in (("40", 0), ("39", 1)):
            with self.subTest(focuses=focuses):
                options = ("--eventos", 40, "--intervalo-ms", 1000)
                self.bench(*options, status=status, FOCUSES=focuses, INTERVALO_MS="200")
                self.assertEqual((self.home / "application").read_text(), "1000 48\n")
        self.bench("--segundos", 0, status=2)

    # A time that goes round to zero would wait for ever, so the session does not start.
    def test_a_time_out_of_range_starts_nothing(self) -> None:
        self.write(self.scripts / "audio-null.sh", ': >"$HOME/started"')
        prefix = self.folder / "pipewire"
        (prefix / "lib/spa-0.2").mkdir(parents=True)
        places = ("--binario", self.binary, "--salida", self.report, "--prefijo-pipewire", prefix)
        for events, interval, status in (
            (2, 9_223_372_036_854_771_308, 2),
            (2, 3_600_001, 2),
            (100_001, 1, 2),
            (10**30, 1, 2),
            (100_000, 3_600_000, 0),
        ):
            options = ("--eventos", events, "--intervalo-ms", interval)
            with self.subTest(events=events, interval=interval):
                self.run_script("speak-focus-tests.sh", *places, *options, status=status)
                self.assertEqual((self.home / "started").exists(), status == 0)

    # What signals the keyboard does not outlive it.
    def test_the_helpers_end_with_the_bench(self) -> None:
        self.program(
            "sleep",
            f"""case "$1" in
  60.000) echo "$$" >>"$HOME/helpers"; exec {SLEEP} 60 ;;
  0.05) echo "$PPID" >>"$HOME/helpers" ;;
esac
exec {SLEEP} 0.01""",
        )
        options = ("--activar-cada-ms", 60000, "--teclear-ms", 60000, "--tecla-en-marca", "never")
        self.bench(*options, "--aplicacion", f"exec {SLEEP} 0.3", status=0)
        helpers = {int(line) for line in (self.home / "helpers").read_text().split()}
        self.assertEqual(len(helpers), 3)
        for helper in helpers:
            self.assert_gone(helper)

    # An application that fails, or that brings no focus, is not a success of the reader.
    def test_the_failure_of_the_application_is_told(self) -> None:
        self.assertIn("status 17", self.bench("--aplicacion", "exit 17", status=1))
        self.assertIn("0 focuses came", self.bench("--aplicacion", "exit 0", status=1, FOCUSES="0"))
        self.bench("--aplicacion", "exit 0", status=0)
        # the end of its time is how a program without an end of its own finishes
        self.bench("--segundos", 1, "--aplicacion", f"exec {SLEEP} 60", status=0)

    # Whoever ignores the end is killed, and the run fails.
    def test_nobody_holds_the_bench(self) -> None:
        application = self.write(self.folder / "stubborn", STUBBORN.format("application"))
        self.bench("--segundos", 1, "--aplicacion", f"exec {application}", status=1)
        self.assert_gone(int((self.home / "application").read_text()))
        output = self.bench("--aplicacion", "exit 0", status=1, reader=STUBBORN.format("reader"))
        self.assertIn("did not end when it was asked to", output)
        self.assert_gone(int((self.home / "reader").read_text()))

    # An application may end by itself with the number of a time that is over.
    def test_a_failure_is_not_the_end_of_the_time(self) -> None:
        output = self.bench("--segundos", 20, "--aplicacion", "exit 124", status=1)
        self.assertIn("status 124", output)
        # nor is the end of a time that the application gave to something else
        inner = f"timeout -v 1 {SLEEP} 60"
        output = self.bench("--segundos", 20, "--aplicacion", inner, status=1)
        self.assertIn("status 124", output)

    # No output of the bench is the program that it measures.
    def test_the_program_is_never_an_output(self) -> None:
        self.bench("--aplicacion", "exit 0", status=0)
        notes = self.report.with_name("report.txt.notas")
        notes.unlink()
        notes.symlink_to(self.binary)
        before = self.binary.read_bytes()
        self.assertIn("is the program", self.bench("--aplicacion", "exit 0", status=2))
        self.assertEqual(self.binary.read_bytes(), before)
        notes.unlink()
        # neither is the file of the samples, whatever its name
        self.binary = self.report.with_name("report.txt.ticks")
        self.bench("--aplicacion", f"exec {SLEEP} 0.5", status=0)
        self.assertEqual(self.binary.read_bytes(), before)

    # The sample of another run is never the one of this run.
    def test_an_old_sample_is_not_measured(self) -> None:
        sample = self.report.with_name("report.txt.ticks")
        notes = self.report.with_name("report.txt.notas")
        self.link(f'while kill -0 "$2" 2>/dev/null; do {SLEEP} 0.02; done')
        sample.write_text("999999 1\n")
        ended = 'echo listo:\necho "hablar_foco_fin: focos=1"'
        self.bench("--aplicacion", "exit 0", status=0, reader=ended)
        self.assertIn("cpu_serie: no measurement", notes.read_text())
        self.link("exit 0")
        self.bench("--aplicacion", f"exec {SLEEP} 0.5", status=0)
        self.assertRegex(notes.read_text(), r"cpu_serie: ticks=\d+ segundos=\d")

    # A reader that ends during the rest has no cost at rest, not even a negative one.
    def test_a_rest_without_a_reader_is_not_measured(self) -> None:
        notes = self.report.with_name("report.txt.notas")
        # the clock of the kernel, whose readings are the ones of each case
        self.program(
            "awk",
            'n=$(cat "$HOME/turn" 2>/dev/null); echo "$n" | cut -d" " -f1\n'
            'echo "$n" | cut -d" " -f2- >"$HOME/turn"',
        )
        for readings, expected in (
            ("7 12", "ticks=5"),
            ("7 7", "ticks=0"),
            ("7 x", "no measurement"),
            ("x 7", "no measurement"),
            ("9 7", "no measurement"),
        ):
            with self.subTest(readings=readings):
                (self.home / "turn").write_text(readings + " 7 7 7 7 7 7 7 7 7\n")
                notes.unlink(missing_ok=True)
                self.bench("--cpu-ocioso", 1, "--aplicacion", "exit 0", status=0)
                self.assertIn(f"cpu_ocioso: {expected}", notes.read_text())


@LINUX
class BenchTests(ScriptTests):
    # A folder that does not exist never sends the report to the root of the system.
    def test_a_missing_folder_starts_nothing(self) -> None:
        prefix = self.folder / "pipewire"
        (prefix / "lib/spa-0.2").mkdir(parents=True)
        self.write(self.scripts / "audio-null.sh", ': >"$HOME/started"')
        self.program("dbus-daemon", "exit 0")
        for script in ("speak-focus-tests.sh", "synthetic-benchmark.sh"):
            self.copy(script)
            options = ("--binario", self.binary, "--prefijo-pipewire", prefix, "--salida")
            with self.subTest(script=script):
                self.run_script(script, *options, self.folder / "missing/report", status=2)
                self.assertFalse((self.home / "started").exists())
                self.run_script(script, *options, self.folder / "report", status=0)
                (self.home / "started").unlink()

    # The application goes on until the reader has ended, and then it is asked to end.
    def test_the_application_ends_after_the_reader(self) -> None:
        self.copy("synthetic-benchmark.sh")
        self.shorten_waits()
        runtime = self.folder / "runtime"
        self.program(
            "dbus-daemon",
            f"""{sys.executable} -c 'import os, socket
socket.socket(socket.AF_UNIX).bind(os.environ["XDG_RUNTIME_DIR"] + "/banco-a11y.sock")'
exec {SLEEP} 60""",
        )
        for ending, focuses, leaves, status in (
            ("fin: eventos=1", 1, "", 0),
            ("fin: eventos=1", 0, "", 1),
            ("fin: eventos=0", 1, "", 1),
            ("", 1, "", 1),
            # one that left by its own time did not answer until the end, whatever it says
            ("", 1, "fin: eventos=1 por plazo", 1),
            ("", 1, "fin: eventos=1", 1),
        ):
            # the reader tells how many focuses it had before it ends
            told = f'echo "hablar_foco_fin: focos={focuses} viajes=0"'
            # and it only ends after the application has begun to emit
            self.write(
                self.binary,
                f"""echo listo:
for _ in $(seq 100); do [ ! -e "$HOME/emitted" ] || break; {SLEEP} 0.02; done
{SLEEP} 0.3
{told}
: >"$HOME/reader-ended\"""",
            )
            for mark in ("emitted", "reader-ended"):
                (self.home / mark).unlink(missing_ok=True)
            shutil.rmtree(runtime, ignore_errors=True)
            runtime.mkdir()
            self.program(
                "python3",
                f"""case "$1" in
  *benchmark-fake-application.py) echo listo:; trap ': >"$HOME/emitted"
      [ -z "{leaves}" ] || {{ echo "{leaves}"; exit 0; }}' USR1
    trap '{SLEEP} 1; [ -e "$HOME/emitted" ] && [ -e "$HOME/reader-ended" ] || exit 1
      echo "{ending}"; exit 0' TERM
    while :; do {SLEEP} 0.05; done ;;
esac""",
            )
            options = ("--interno", "--eventos", 1, "--pausa-ms", 10000, "--jitter-ms", 0)
            places = ("--binario", self.binary, "--salida", self.folder / "run.txt")
            with self.subTest(ending=ending, focuses=focuses, leaves=leaves):
                self.run_script(
                    "synthetic-benchmark.sh",
                    *options,
                    *places,
                    status=status,
                    XDG_RUNTIME_DIR=str(runtime),
                )


@LINUX
class CleanupTests(ScriptTests):
    # A runner that is gone is not signalled again, and its number may be of somebody else by then.
    def test_only_the_runner_is_signalled(self) -> None:
        text = (SCRIPTS / "session-cleanup-tests.sh").read_text(encoding="utf-8")
        functions = re.findall(
            r"^(?:end_runner|runner_goes_on|signal_runner)\(\).*?^}", text, re.MULTILINE | re.DOTALL
        )
        self.assertEqual(len(functions), 3)
        body = "\n".join(functions).replace("/bin/kill", "note_signal")
        # each look takes the next answer: the parent, the state and the group. The last one stays
        for looks, signals in (
            (["$$ S 5"], "TERM KILL"),
            (["$$ S 5", "$$ Z 5"], "TERM"),
            (["$$ S 5", ""], "TERM"),
            (["$$ S 5", "1 S 77"], "TERM"),
            (["1 S 77"], ""),
            ([""], ""),
        ):
            answers = "\n".join(
                f'  {number}) echo "{look}" ;;' for number, look in enumerate(looks)
            )
            self.write(
                self.scripts / "cleanup.sh",
                f"""ps() {{ look=$(cat "$HOME/look"); echo "$((look + 1))" >"$HOME/look"
  [ "$look" -lt {len(looks)} ] || look={len(looks) - 1}
  case "$look" in
{answers}
  esac; }}
note_signal() {{ echo "$*" >>"$HOME/signals"; }}
sleep() {{ :; }}
{body}
runner_pid=424242
end_runner""",
            )
            (self.home / "look").write_text("0")
            (self.home / "signals").write_text("")
            with self.subTest(looks=looks):
                self.run_script("cleanup.sh", status=0)
                expected = [f"-{signal} 424242" for signal in signals.split()]
                self.assertEqual((self.home / "signals").read_text().splitlines(), expected)


class ProgramTests(ScriptTests):
    # Run a program of Python with these modules in front.
    def python(self, script: str, *arguments: object, status: int, **environment: str) -> str:
        return self.run_script(
            script, *arguments, status=status, shell=sys.executable, **environment
        )

    # A folder without runs, or an analyzer that fails, is not a summary.
    def test_a_summary_needs_its_measures(self) -> None:
        self.copy("summarize-toolkit-trips.py")
        analyzer = self.scripts / "analyze-external-measurement.py"
        figures = {"n": 1, "p50_ms": 1, "p95_ms": 1, "p99_ms": 1, "max_ms": 1, "min_ms": 1}
        report = json.dumps({"sujetos": {"x": figures}})
        analyzer.write_text(f"print('{report}')\n")
        runs = self.folder / "runs"
        runs.mkdir()
        self.python("summarize-toolkit-trips.py", runs, status=1)
        run = runs / "gtk4-tab-blindtext"
        run.with_suffix(".teclas").touch()
        self.assertIn("p50 1.00", self.python("summarize-toolkit-trips.py", runs, status=0))
        run.with_suffix(".interno").write_text(
            "hablar_foco_fin: focos=3 viajes=4 lotes_cancelados=0\n"
        )
        for answer, status in (
            ("echo punta_a_punta: desde=a hasta=primer_cuadro_audible p50=2", 0),
            ("echo punta_a_punta: desde=a hasta=b p50=2", 1),
            ("echo punta_a_punta:; exit 1", 1),
            ("exit 0", 1),
        ):
            self.write(self.binary, answer)
            with self.subTest(answer=answer):
                self.python(
                    "summarize-toolkit-trips.py", runs, "--blindtext", self.binary, status=status
                )
        for body in (f"print('{report}')\nraise SystemExit(1)\n", "print('nothing')\n"):
            analyzer.write_text(body)
            with self.subTest(body=body):
                self.python("summarize-toolkit-trips.py", runs, status=1)

    # An analyzer that never ends is the failure of its run, and the next one has its figures.
    def test_a_hung_analyzer_hides_no_other_run(self) -> None:
        self.copy("summarize-toolkit-trips.py")
        figures = {"n": 1, "p50_ms": 1, "p95_ms": 1, "p99_ms": 1, "max_ms": 1, "min_ms": 1}
        report = json.dumps({"sujetos": {"x": figures}})
        (self.scripts / "analyze-external-measurement.py").write_text(
            "import sys, time\nif 'gtk4' in ' '.join(sys.argv): time.sleep(60)\n"
            f"print('{report}')\n"
        )
        runs = self.folder / "runs"
        runs.mkdir()
        for name in ("gtk4-tab-orca", "qt-tab-orca"):
            (runs / f"{name}.teclas").touch()
        script, limit = "summarize-toolkit-trips.py", {"BLINDTEXT_ANALYSIS_SECONDS": "2"}
        output = self.python(script, runs, status=1, **limit)
        self.assertIn("did not end", output)
        self.assertEqual(output.count("p50 1.00"), 1)

    # A run with one key, and the sound that answers it when it was heard.
    def keyed_run(self, name: str, *, heard: bool) -> Path:
        run = self.folder / name / name
        run.parent.mkdir()
        run.with_suffix(".teclas").write_text("tecleo: inicio\ntecla n=1 ns=1000 simbolo=65289\n")
        run.with_suffix(".bloques").touch()
        sound = "tramo ns_inicio=2000 ns_fin=3000\n" if heard else ""
        run.with_suffix(".tramos").write_text(sound)
        return run

    # The real analyzer ends well for keys that nobody answered, and that is not a measure.
    def test_a_silent_series_is_not_a_summary(self) -> None:
        self.copy("summarize-toolkit-trips.py", "analyze-external-measurement.py")
        for name, heard, status, said in (
            ("gtk4-tab-orca", False, 1, "has no samples"),
            ("gtk3-tab-orca", True, 0, "n=1 "),
        ):
            run = self.keyed_run(name, heard=heard)
            with self.subTest(heard=heard):
                output = self.python("summarize-toolkit-trips.py", run.parent, status=status)
                self.assertIn(said, output)

    # The diagnostic that was asked for needs its journal; orca has none.
    def test_a_missing_journal_of_blindtext_is_an_error(self) -> None:
        self.copy("summarize-toolkit-trips.py", "analyze-external-measurement.py")
        for subject, status in (("blindtext", 1), ("orca", 0)):
            run = self.keyed_run(f"gtk4-tab-{subject}", heard=True)
            with self.subTest(subject=subject):
                self.python(
                    "summarize-toolkit-trips.py",
                    run.parent,
                    "--blindtext",
                    self.binary,
                    status=status,
                )

    # Only the program that this build has made is measured, wherever Cargo has put it.
    def test_the_program_is_the_one_that_was_built(self) -> None:
        self.copy("built_program.py")

        def artifact(name: str, path: str | None) -> dict[str, object]:
            return {"reason": "compiler-artifact", "target": {"name": name}, "executable": path}

        ended = {"reason": "build-finished", "success": True}
        reader = artifact("blindtext", "/target/x86_64/debug/blindtext")
        for messages, status in (
            ([artifact("domain", None), reader, ended], 0),
            ([reader, ended | {"success": False}], 1),
            ([reader], 1),
            ([artifact("domain", None), ended], 1),
        ):
            lines = "\n".join(map(json.dumps, messages))
            command = self.write(
                self.folder / "build",
                f"cat <<'END' | exec {sys.executable} \"$1\" blindtext\n{lines}\nEND",
            )
            shutil.copy(command, self.scripts / "build")
            with self.subTest(messages=messages):
                output = self.run_script("build", self.scripts / "built_program.py", status=status)
                self.assertEqual(output == "/target/x86_64/debug/blindtext\n", status == 0)

    # Each window gets its focus before the end, also the last one or the only one.
    def test_every_window_gets_its_focus(self) -> None:
        self.copy("test-application-gtk.py")
        for name, body in (
            ("__init__", "def require_version(*_): pass\n"),
            ("repository", TOOLKIT),
        ):
            path = self.folder / f"modules/gi/{name}.py"
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(body)
        modules = {"PYTHONPATH": str(self.folder / "modules")}
        for seconds, windows in ((60, 20), (3, 1), (1, 1)):
            with self.subTest(seconds=seconds):
                output = self.python(
                    "test-application-gtk.py",
                    4,
                    seconds,
                    status=0,
                    ESCENARIO="ventanas",
                    INTERVALO_MS="3000",
                    **modules,
                )
                self.assertEqual(output.count("focus"), windows)
        for version in (3, 4):
            with self.subTest(version=version):
                output = self.python(
                    "test-application-gtk.py", version, 1, status=0, ESCENARIO="lista", **modules
                )
                self.assertEqual(output.count("row"), 40)
        # GTK 3 does not have these scenarios, and another one would take their name
        for scenario in ("texto", "flujo", "ventanas", "ancestros", "relaciones"):
            with self.subTest(scenario=scenario):
                output = self.python(
                    "test-application-gtk.py", 3, 1, status=1, ESCENARIO=scenario, **modules
                )
                self.assertIn("gtk 3 only has", output)


if __name__ == "__main__":
    unittest.main()
