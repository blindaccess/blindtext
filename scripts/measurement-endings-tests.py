#!/usr/bin/env python3
"""Check that a measurement ends on time, and that what it leaves is of this run and is whole."""

import importlib.util
import os
import re
import runpy
import shutil
import struct
import subprocess
import sys
import tempfile
import time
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

# A manager with one unit: it notes each start and each end, and starts it again after both.
MANAGER = """import json, os, signal, subprocess, sys, time
from pathlib import Path

home = Path(os.environ["HOME"])
state_path = home / "unit.json"
state = {"pid": 0, "start": 0, "exit": 0}
if state_path.exists():
    state = json.loads(state_path.read_text())
now = lambda: time.monotonic_ns() // 1000


def start():
    quiet = dict.fromkeys(("stdin", "stdout", "stderr"), subprocess.DEVNULL)
    child = subprocess.Popen(["SLEEP", "60"], start_new_session=True, **quiet)
    state.update(pid=child.pid, start=now())
    starts = home / "starts"
    starts.write_text(str(int(starts.read_text()) + 1) if starts.exists() else "1")


def is_alive():
    try:
        text = Path(f"/proc/{state['pid']}/stat").read_text()
    except OSError:
        return False
    return text.rpartition(")")[2].split()[0] != "Z"


def end():
    if state["pid"] and is_alive():
        os.kill(state["pid"], signal.SIGKILL)
    state.update(pid=0, exit=now())


order = sys.argv[2]
if order == "start":
    (home / "starts").unlink(missing_ok=True)
    start()
elif order == "stop":
    end()
elif order == "restart":
    # the start that fails takes the mark away
    end()
    Path((home / "indicator").read_text()).unlink()
    state["exit"] = now()
    time.sleep(0.001)
    start()
elif order == "daemon-reload":
    for unit in Path(os.environ["XDG_RUNTIME_DIR"], "systemd/user").glob("*.service"):
        for line in unit.read_text().splitlines():
            if "BLINDTEXT_PANICO_PRUEBA=" in line:
                (home / "indicator").write_text(line.partition("PRUEBA=")[2].rstrip('"'))
elif order == "show":
    if state["pid"] and not is_alive():
        state["exit"] = now()
        time.sleep(0.001)
        start()
    names = {"MainPID": "pid", "ExecMainStartTimestampMonotonic": "start"}
    print(state[names.get(sys.argv[4], "exit")])
state_path.write_text(json.dumps(state))
""".replace("SLEEP", SLEEP or "sleep")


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

    # The wait for the greeting is long enough for the reader to be ready for its end.
    def let_the_reader_start(self) -> None:
        self.program("sleep", f'[ "$1" != 8.000 ] || exec {SLEEP} 0.5\nexec {SLEEP} 0.01')

    # Whoever ignores the end is forced, and the measurement says so and fails.
    def test_nobody_holds_the_measurement_of_the_ancestors(self) -> None:
        self.copy("measure-ancestors.sh", "lib/session_processes.sh")
        note = 'echo "$$" >"$HOME/stubborn"; '
        for stubborn, bodies in (
            (None, {}),
            ("the recorder", {"recorder": f"{note}echo listo; {STUBBORN}"}),
            (
                "the application",
                {"application": f'{note}echo "1 fin" >>"$PASO_ARCHIVO"; {STUBBORN}'},
            ),
            ("the reader", {}),
        ):
            self.replace(**bodies)
            reader = note + STUBBORN if stubborn == "the reader" else ENDS.format(0)
            self.write(self.binary, reader)
            with self.subTest(stubborn=stubborn):
                output = self.measure("measure-ancestors.sh", status=int(stubborn is not None))
                if stubborn:
                    self.assertIn(f"{stubborn} did not end", output)
                    self.assert_gone(int((self.home / "stubborn").read_text()))

    # The cut may be asked with any key, and only that one counts.
    def test_the_cut_counts_the_key_that_was_asked_for(self) -> None:
        read_keys = runpy.run_path(str(SCRIPTS / "analyze-external-measurement.py"))["read_keys"]
        keys = self.home / "asked.teclas"
        keys.write_text("orden ns=1\ntecla n=1 ns=2 simbolo=65363\ntecla n=2 ns=3 simbolo=97\n")
        for asked, expected in (("ff53", [1]), ("0x61", [2]), ("", [2]), ("ff1b", [])):
            with self.subTest(asked=asked):
                counted = [key["n"] for key in read_keys(str(keys), "corte", asked)]
                self.assertEqual(counted, expected)

    # Every key that was asked for is sent, and the reader and its watchers end when they are asked.
    def test_an_external_series_is_whole(self) -> None:
        self.copy("measure-external-focus.sh", "lib/session_processes.sh")
        self.copy("analyze-external-measurement.py", "sample_statistics.py")
        desktop = (self.programs / "gnome-shell").read_text().partition("\n")[2]
        self.program("gnome-shell", f'[ "$1" != --version ] || exit 0\n{desktop}')
        for name in ("pipewire", "espeak-ng", "pw-dump", "pw-cli"):
            self.program(name, "exit 0")
        order = 'echo "orden ns=1 tecla=65289" >>"$TECLADO_EVENTOS"; '
        pressed = 'echo "tecla n=1 ns=2 simbolo=65289" >>"$TECLADO_EVENTOS"; '
        confirmed = 'echo "confirmada ns=2 simbolo=65289" >>"$TECLADO_EVENTOS"; '
        key = order + pressed + confirmed
        other = key.replace("simbolo=65289", "simbolo=97")
        ready = 'echo "listo:"; '
        late = key.replace("ns=2", "ns=9000000000000000000")
        for driver, reader, recorder, status, said in (
            (key * 2, ENDS, ENDS, 0, "listo"),
            (key + other, ENDS, ENDS, 1, "the analysis recognizes 1 keys of 2"),
            (key + late, ENDS, ENDS, 1, "the application ended before the last key"),
            (key * 2 + "exit 1", ENDS, ENDS, 1, "the driver of the keys failed"),
            (key + order, ENDS, ENDS, 1, "1 keys of 2 were sent"),
            (key * 2 + STUBBORN, ENDS, ENDS, 1, "the driver of the keys did not end"),
            (key * 2, STUBBORN, ENDS, 1, "the reader did not end"),
            (key * 2, ENDS, STUBBORN, 1, "an observer"),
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
                if status:
                    self.assertIn(said, output)
                    continue
                # both keys and the end of the scenario, which separates them from the exit shortcut
                keys = (self.folder / "run.teclas").read_text().splitlines()
                self.assertEqual([line.split()[0] for line in keys].count("orden"), 2)
                self.assertEqual(keys[-1], "escenario: fin")

    # Only the time of the bench ends an application with that number. Its own one is a failure.
    def test_an_application_that_gives_up_is_noticed(self) -> None:
        self.copy("measure-external-focus.sh", "lib/session_processes.sh")
        self.copy("analyze-external-measurement.py", "sample_statistics.py")
        desktop = (self.programs / "gnome-shell").read_text().partition("\n")[2]
        self.program("gnome-shell", f'[ "$1" != --version ] || exit 0\n{desktop}')
        for name in ("pipewire", "espeak-ng", "pw-dump", "pw-cli"):
            self.program(name, "exit 0")
        # the time of the bench is short here, but the one of the application is its own
        timeout = shutil.which("timeout")
        self.program(
            "timeout",
            f"""[ "$1" = -v ] || exec {timeout} "$@"
shift 4
exec {timeout} -v -k 5 2 "$@\"""",
        )
        key = (
            'for line in "orden ns=1" "tecla n=1 ns=2 simbolo=65289" "confirmada ns=2"; do '
            'echo "$line simbolo=65289" >>"$TECLADO_EVENTOS"; done; '
        )
        self.replace(driver=key)
        self.write(self.binary, f'[ "$1" = diagnostico ] || exit 0\necho listo:\n{ENDS.format(0)}')
        inner = f"timeout 0.2 {SLEEP} 60; exit $?"
        for application, status in (
            (f"exec {SLEEP} 60", 0),
            (f"{SLEEP} 0.3; exit 124", 1),
            (inner, 1),
        ):
            with self.subTest(application=application):
                output = self.measure(
                    *("measure-external-focus.sh", "--sujeto", "blindtext", "--escenario", "tab"),
                    *("--eventos", 1, "--intervalo-teclas-ms", 0, "--aplicacion", application),
                    status=status,
                    XDG_CONFIG_HOME=str(self.home),
                    XDG_DATA_HOME=str(self.home),
                )
                self.assertEqual("the application ended with 124" in output, status == 1)

    # A recorder that failed left a sound that may be cut, although it ends at once.
    def test_a_recorder_that_fails_is_noticed(self) -> None:
        scripts = ("measure-ancestors.sh", "measure-text.sh")
        self.copy(*scripts, "lib/session_processes.sh")
        application = 'echo "1 texto-ventana" >"$PASO_ARCHIVO"; echo "1 fin" >>"$PASO_ARCHIVO"; '
        self.write(self.binary, ENDS.format(0))
        for script in scripts:
            for recorder, status in ((ENDS.format(0), 0), ("exit 1", 1), (ENDS.format(1), 1)):
                self.replace(
                    recorder=f"echo listo; echo broken >&2; {recorder}",
                    application=application + ENDS.format(0),
                )
                with self.subTest(script=script, recorder=recorder):
                    output = self.measure(script, status=status)
                    self.assertEqual("the recorder ended with 1" in output, status == 1)
                    self.assertEqual("broken" in output, status == 1)

    # Each start waits for its own recorder, whatever the one before or an earlier run has left.
    def test_each_start_waits_for_its_recorder(self) -> None:
        self.copy("measure-reader-startup.sh", "lib/session_processes.sh")
        self.let_the_reader_start()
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
        self.assertIn("the recorder failed in repetition 1", output)

    # What sounded before the start is of somebody else, and what goes on over it hides the reader.
    def test_the_first_sound_comes_after_the_start(self) -> None:
        self.copy("measure-reader-startup.sh", "lib/session_processes.sh")
        self.let_the_reader_start()
        self.write(self.binary, ENDS.format(0))
        segments = self.folder / "segments.py"
        for spans, status, said in (
            ([(-100, -50), (200, 900)], 0, "primera_muestra_ms=200.00 saludo_ms=200.00"),
            ([(200, 900)], 0, "primera_muestra_ms=200.00"),
            ([(-100, 50), (200, 900)], 1, "something already sounded"),
            ([(-100, -50)], 1, "stayed silent"),
        ):
            segments.write_text(
                "import sys\nprefix = sys.argv[1].removesuffix('.bloques')\n"
                "start = int(open(prefix + '.exec').read())\n"
                "with open(prefix + '.tramos', 'w') as file:\n"
                f"    for first, last in {spans}:\n"
                "        first, last = (start + ms * 1_000_000 for ms in (first, last))\n"
                "        file.write(f'tramo ns_inicio={first} ns_fin={last}\\n')\n"
            )
            self.write(
                self.scripts / "correlate-phrase.py",
                "",
            ).write_text(
                "import sys\nprint(f'inicio_ns={int(sys.argv[4]) + 200_000_000} correlacion=0.9')\n"
            )
            self.replace(
                recorder=f"echo listo; trap '{sys.executable} {segments} \"$2\"; exit 0' TERM; "
                f"while :; do {SLEEP} 0.02; done"
            )
            with self.subTest(spans=spans):
                output = self.measure(
                    "measure-reader-startup.sh", "--repeticiones", 1, status=status
                )
                self.assertIn(said, output)
                self.assertNotIn("primera_muestra_ms=-", output)

    # Whoever stops the measurement in the middle does not leave its reader speaking.
    def test_an_interrupted_start_leaves_no_reader(self) -> None:
        self.copy("measure-reader-startup.sh", "lib/session_processes.sh")
        reader = self.home / "reader"
        self.write(
            self.binary, f'echo "$$" >"{reader}.new"; mv "{reader}.new" "{reader}"\n{STUBBORN}'
        )
        self.replace()
        # the only long wait is the one beside the reader
        self.program("sleep", f'[ "$1" != 1.500 ] || exec {SLEEP} 1.5\nexec {SLEEP} 0.01')
        places = ("--interno", "--binario", self.binary, "--salida", self.folder / "run")
        options = ("--repeticiones", 1, "--espera-ms", 1500)
        script = subprocess.Popen(
            ["sh", *map(str, (self.scripts / "measure-reader-startup.sh", *places, *options))],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=os.environ
            | {
                "PATH": f"{self.programs}:{os.environ['PATH']}",
                "HOME": str(self.home),
                "XDG_RUNTIME_DIR": str(self.runtime),
            },
        )
        try:
            limit = time.monotonic() + 20
            while not reader.exists() and time.monotonic() < limit:
                time.sleep(0.02)
            process = int(reader.read_text())
            script.terminate()
            self.assertEqual(script.wait(timeout=20), 143)
            self.assert_gone(process)
        finally:
            script.kill()
            script.wait()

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

    # A reader that said goodbye and does not end is forced, and the values are not good.
    def test_a_farewell_is_not_the_end_of_the_reader(self) -> None:
        self.copy("measure-text.sh", "lib/session_processes.sh")
        steps = (
            "1 ventana",
            "2 foco-deslizador foco_deslizador=True",
            *(f"3 valor-{value} foco_deslizador=True" for value in (12.75, 37.5, 81.25)),
            "4 pierde-foco foco_deslizador=False",
            "5 valor-25-sin-foco foco_deslizador=False",
        )
        self.program(
            "python3",
            f"""case "$1" in
  *recording-sink.py | *probe-value-atspi.py) echo listo; {ENDS.format(0)} ;;
  *gnome-virtual-keyboard.py) echo listo; trap : USR1; while :; do {SLEEP} 0.02; done ;;
  *test-application-value-gtk.py) printf '%s\\n' {" ".join(f"'{step}'" for step in steps)} ;;
  *drive-text.py) : >"$HOME/leave" ;;
esac""",
        )
        for ending, status in (("exit 0", 0), ("exit 3", 1), (STUBBORN, 1)):
            (self.home / "leave").unlink(missing_ok=True)
            self.write(
                self.binary,
                f"""echo "$$" >"$HOME/reader"
until [ -e "$HOME/leave" ]; do {SLEEP} 0.02; done
echo "Lector cerrado." >"$BLINDTEXT_REGISTRAR_DICHOS"
{ending}""",
            )
            with self.subTest(ending=ending):
                output = self.measure("measure-text.sh", "--modo", "valor-gtk4", status=status)
                self.assertEqual("the reader did not end in time" in output, ending == STUBBORN)
                self.assert_gone(int((self.home / "reader").read_text()))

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
        unknown = "sin_datos (window outside the audio)"
        for back, greeted, answer, notices, status in (
            (5, 1, absent, 1, 0),
            (1, 1, absent, 1, 1),
            (5, 2, absent, 1, 1),
            (5, 1, unknown, 1, 1),
            # the user was not told, or was told twice
            (5, 1, absent, 0, 1),
            (5, 1, absent, 2, 1),
        ):
            block = self.folder / "block.py"
            block.write_text(
                "import sys, time\n"
                f"sound = time.monotonic_ns() - {back} * 10**9\n"
                "open(sys.argv[1], 'w').write(f'bloque ns={sound} cuadros=1\\n')\n"
            )
            self.program(
                "python3",
                f"""case "$*" in
  *monotonic_ns*) exec {sys.executable} "$@" ;;
  *recording-sink.py*) echo listo; trap '{sys.executable} {block} "$2"; exit 0' TERM
    while :; do {SLEEP} 0.02; done ;;
  *fork-name.py*) echo "reclamado: $2 1"; {ENDS.format(0)} ;;
  *correlate-phrase.py*"Otro programa tiene el teclado"*) echo >>"$HOME/noticed"
    [ "$(wc -l <"$HOME/noticed")" -gt {notices} ] || {{ echo "inicio_ns=5 correlacion=0.9"; exit; }}
    echo "{absent}"; exit 1 ;;
  *correlate-phrase.py*) echo >>"$HOME/asked"
    [ "$(wc -l <"$HOME/asked")" -gt {greeted} ] || {{ echo "inicio_ns=5 correlacion=0.9"; exit; }}
    echo "{answer}"; exit 1 ;;
esac""",
            )
            for asked in ("asked", "noticed"):
                (self.home / asked).unlink(missing_ok=True)
            with self.subTest(back=back, greeted=greeted, answer=answer, notices=notices):
                output = self.measure("coexistence-tests.sh", status=status)
                self.assertIn(f"right before releasing: {int(back == 1)}", output)

    # A mode that repeats a key needs one at least, and leaves nothing otherwise.
    def test_a_text_measurement_needs_a_repetition(self) -> None:
        self.copy("measure-text.sh", "drive-text.py", "fifo_orders.py", "lib/session_processes.sh")
        steps = self.folder / "steps"
        for wrong in ("0", "00", "-1", "x", ""):
            for mode in ("flecha", "donde-estoy", "corte-decirtodo"):
                with self.subTest(wrong=wrong, mode=mode):
                    options = ("--modo", mode, f"--repeticiones={wrong}")
                    driver = [sys.executable, self.scripts / "drive-text.py", "fifo", steps]
                    done = subprocess.run([*driver, *options], capture_output=True, check=False)
                    self.assertEqual(done.returncode, 2)
                    options = ("--modo", mode, "--repeticiones", wrong)
                    self.measure("measure-text.sh", *options, status=2)
                    self.assertEqual(list(self.folder.glob("run*")), [self.runtime])
        self.assertFalse(steps.exists())

    # The number of restarts is a number, and all of them are in the report.
    def test_every_restart_is_in_the_report(self) -> None:
        self.copy("measure-restart.sh", "lib/session_processes.sh")
        for option in ("--repeticiones", "--panicos"):
            for wrong in ("x", "", "-1"):
                with self.subTest(option=option, wrong=wrong):
                    output = self.measure("measure-restart.sh", option, wrong, status=2)
                    self.assertIn("invalid number", output)

    # A manager of services whose unit starts again each time that its process ends.
    def manage_units(self) -> dict[str, str]:
        manager = self.folder / "manager"
        unit = self.folder / "project_data/systemd/blindtext.service"
        unit.parent.mkdir(parents=True)
        shutil.copy(SCRIPTS.parent / "project_data/systemd/blindtext.service", unit)
        self.program("systemctl", f'exec {sys.executable} "$HOME/manager.py" "$@"')
        (self.home / "manager.py").write_text(MANAGER)
        # the greeting comes a bit after the start, unless this cycle has to be mute
        (self.scripts / "correlate-phrase.py").write_text(
            "import os, sys\nfrom pathlib import Path\n"
            "mute = Path(os.environ['HOME'], 'mute')\n"
            "turn = Path(os.environ['HOME'], 'starts').read_text()\n"
            "if mute.exists() and mute.read_text() == turn:\n"
            "    sys.exit('sin_correlacion correlacion=0.1')\n"
            "print(f'inicio_ns={int(sys.argv[4]) + 5_000_000} correlacion=0.9')\n"
        )
        ends = ENDS.format(0)
        self.replace(application=f'echo "1 texto-ventana" >>"$PASO_ARCHIVO"; {ends}')
        text = (self.programs / "python3").read_text()
        # the arrow reaches the application once the reader has left
        keyboard = (
            "*gnome-virtual-keyboard.py) echo listo; trap : USR1; while :; do read -r order "
            '<"$TECLADO_ORDENES" && echo "9 cursor" >>"${TECLADO_EVENTOS%.teclas}.pasos"; done ;;'
        )
        python = sys.executable
        summary = (
            '-) [ ! -e "$HOME/drop" ] || sed -i "0,/^$(cat "$HOME/drop") /{//d}" "$3"\n'
            f'    exec {python} "$@" ;;\n  *correlate-phrase.py) exec {python} "$@" ;;'
        )
        text = re.sub(r"\*gnome-virtual-keyboard.py\).*;;", lambda _: keyboard, text)
        text = text.replace('case "$1" in\n', f'case "$1" in\n  {summary}\n', 1)
        self.write(self.programs / "python3", text.partition("\n")[2])
        self.addCleanup(
            subprocess.run,
            [str(self.programs / "systemctl"), "--user", "stop"],
            env={"HOME": str(self.home)},
            check=False,
        )
        return {"BLINDTEXT_MEDICION_GESTOR": str(manager)}

    # Each cycle that was asked for has its line, and its own greeting.
    def test_every_cycle_is_counted_and_greets(self) -> None:
        self.copy("measure-restart.sh", "sample_statistics.py", "lib/session_processes.sh")
        environment = self.manage_units()
        options = ("measure-restart.sh", "--repeticiones", 2, "--panicos", 1)
        output = self.measure(*options, status=0, **environment)
        self.assertIn("sigkill: n=2 ", output)
        self.assertIn("panico: n=1 ", output)
        for kind, left, asked in (("sigkill", 1, 2), ("panico", 0, 1)):
            (self.home / "drop").write_text(kind)
            with self.subTest(kind=kind):
                output = self.measure(*options, status=1, **environment)
                self.assertIn(f"{kind}: there are {left} cycles and {asked} were asked for", output)
        (self.home / "drop").unlink()
        # a sound of the desktop is there in every cycle, but the third start says nothing
        (self.home / "mute").write_text("3")
        self.assertIn(
            "there was no greeting after sigkill 2", self.measure(*options, status=1, **environment)
        )

    # A keyboard that neither opens nor ends is tried three times, and none of them stays.
    def test_a_stuck_keyboard_is_tried_again(self) -> None:
        self.copy("measure-restart.sh", "lib/session_processes.sh")
        self.replace()
        text = (self.programs / "python3").read_text()
        stuck = f'*gnome-virtual-keyboard.py) echo "$$" >>"$HOME/stuck"; {STUBBORN} ;;'
        text = re.sub(r"\*gnome-virtual-keyboard.py\).*;;", lambda _: stuck, text)
        self.write(self.programs / "python3", text.partition("\n")[2])
        output = self.measure("measure-restart.sh", status=1)
        self.assertIn("the virtual keyboard could not be opened", output)
        tried = [int(line) for line in (self.home / "stuck").read_text().split()]
        self.assertEqual(len(tried), 3)
        for process in tried:
            self.assert_gone(process)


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
                    self.assertIn("cannot point to", self.run_script(script, *places, status=2))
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

    # The report of before is not the answer of a session that did not begin.
    def test_an_old_report_does_not_end_the_attempts(self) -> None:
        self.copy("atspi-tree-tests.sh", "lib/session-isolated.sh")
        self.program("dbus-run-session", 'echo x >>"$HOME/started"; exit 1')
        self.program("timeout", 'shift; exec "$@"')
        report = self.folder / "report"
        report.write_text("toolkit=clutter\n")
        options = ("--binario", self.binary, "--salida", report, "--intentos", 2)
        output = self.run_script("atspi-tree-tests.sh", *options, status=1)
        self.assertEqual((self.home / "started").read_text().split(), ["x", "x"])
        self.assertIn("without a diagnostic", output)
        self.assertNotIn("output saved", output)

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

    # What was never stopped is not a frozen application.
    def test_only_a_stopped_application_is_frozen(self) -> None:
        self.copy("atspi-tree-tests.sh", "lib/session-isolated.sh")
        self.program("dbus-run-session", ': >"$HOME/started"')
        places = ("--binario", self.binary, "--salida", self.folder / "report")
        options = ("--congelar", 1, "--sin-gtk")
        output = self.run_script("atspi-tree-tests.sh", *places, *options, status=2)
        self.assertIn("--sin-gtk leaves out", output)
        self.assertFalse((self.home / "started").exists())
        # the lines that stop it, with an application that is there, or that leaves just before
        script = (self.scripts / "atspi-tree-tests.sh").read_text()
        freezing = script.partition('if [ -n "$freeze" ] && [ -n "$gtk3" ]; then\n')[2]
        freezing = freezing.partition("\nfi\n")[0]
        self.assertIn("kill -STOP", freezing)
        notes = self.folder / "run.notas"
        for application, diagnostic, status in (
            (f"{SLEEP} 60", f"{SLEEP} 60", 0),
            (f"{SLEEP} 60", "true", 1),
            ("true", f"{SLEEP} 60", 1),
        ):
            body = (
                f'freeze=0.3 output_result="{self.folder / "run"}"\n'
                f"sh -c '{application} & wait' &\ngtk3=$!\n{diagnostic} &\ndiagnostics=$!\n"
                'trap \'kill -KILL $(pgrep -P "$gtk3") "$diagnostics" 2>/dev/null\' EXIT\n'
                f"{freezing}"
            )
            notes.unlink(missing_ok=True)
            self.write(self.scripts / "freeze.sh", body)
            with self.subTest(application=application, diagnostic=diagnostic):
                self.run_script("freeze.sh", status=status)
                self.assertEqual(notes.exists(), status == 0)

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
            self.assertIn("cannot point to", output)
            self.assertEqual(list(temporary.iterdir()), [])
            self.assertFalse((self.home / "started").exists())

    # The figures of an earlier launch are not the ones of a launch that failed.
    def test_a_summary_only_has_this_launch(self) -> None:
        self.copy("measure-toolkit-round-trips.sh", "summarize-toolkit-trips.py")
        self.shorten_waits()
        self.program("flock", 'shift 2\nexec "$@"')
        self.write(
            self.scripts / "measure-external-focus.sh",
            """[ "$RUN" = good ] || { echo "error: the program is missing"; exit 2; }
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
        # an empty list is not a run without failures, and does not touch the results of before
        for name in ("--toolkits", "--recorridos", "--sujetos"):
            for names in ("", " ", "\t "):
                with self.subTest(name=name, names=names):
                    self.assertIn(
                        "at least one element", self.run_script(*arguments, name, names, status=2)
                    )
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
                self.assertEqual("gtk4-tab-orca: failed" in output, run == "bad")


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
