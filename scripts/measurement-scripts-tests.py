#!/usr/bin/env python3
"""Check the scripts that measure or prove the reader, with substitutes of the programs they
start."""

import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
import unittest
from concurrent.futures import ThreadPoolExecutor

from lib.script_tests import LINUX, ROOT, SCRIPTS, SLEEP, DesktopTests, ScriptTests


class RepositoryTests(ScriptTests):
    # Prepare a repository with one version.
    def setUp(self) -> None:
        super().setUp()
        self.git("init", "-q", "-b", "feature/audio")
        for name, value in (
            ("user.name", "test"),
            ("user.email", "test@localhost"),
            ("commit.gpgsign", "false"),
        ):
            self.git("config", name, value)
        (self.folder / ".gitignore").write_text("/bin\n/home\n/remote\n")
        (self.folder / "VERSION").write_text("1.08.05\n")

    def git(self, *arguments: str) -> None:
        subprocess.run(["git", "-C", str(self.folder), *arguments], check=True, capture_output=True)

    def raise_version(self, status: int) -> str:
        return self.run_script("version.sh", "punto", status=status, shell="bash")  # noqa: S604 # the name of the interpreter

    # The version is written in both files or in none.
    def test_a_version_changes_both_files_or_none(self) -> None:
        self.copy("version.sh", "lib/workspace_version.sh")
        manifest = self.folder / "Cargo.toml"
        for heading, line, status in (
            ("[workspace.package]", 'version = "1.8.5"', 0),
            ("[workspace.package]", '  version = "1.8.5"', 0),
            ("[workspace.package] # the version", 'version = "1.8.5"', 0),
            ("[workspace.package]", 'edition = "2024"', 1),
            ("[workspace.package]", 'version = "1.8.5"\nversion = "1.8.5"', 1),
            ("[package]", 'version = "1.8.5"', 1),
        ):
            text = f'{heading}\n{line}\n[dependencies]\nversion = "1.8.5"\n'
            manifest.write_text(text)
            (self.folder / "VERSION").write_text("1.08.05\n")
            with self.subTest(text=text):
                self.raise_version(status=status)
                self.assertEqual(
                    (self.folder / "VERSION").read_text(),
                    "1.08.06\n" if status == 0 else "1.08.05\n",
                )
                self.assertEqual(
                    manifest.read_text(), text.replace("1.8.5", "1.8.6", 1) if status == 0 else text
                )
                self.assertEqual(list(self.folder.glob("Cargo.toml.*")), [])

    # A file with the number of this process in its name is of somebody else.
    def test_the_files_of_others_stay(self) -> None:
        self.copy("version.sh", "lib/workspace_version.sh")
        manifest = self.folder / "Cargo.toml"
        manifest.write_text("[package]\n")
        script = self.scripts / "version.sh"
        names = ("VERSION.tmp", "Cargo.toml.tmp", "Cargo.toml.before")
        body = "; ".join(f'echo mine >"$0/{name}.$$"' for name in names)
        environment = os.environ | {"PATH": f"{self.programs}:{os.environ['PATH']}"}
        result = subprocess.run(
            ["bash", "-c", f'{body}; exec bash "$1" punto', str(self.folder), str(script)],
            check=False,
            capture_output=True,
            timeout=30,
            env=environment,
            cwd=self.folder,
        )
        self.assertEqual(result.returncode, 1)
        kept = [path for name in names for path in self.folder.glob(f"{name}.*")]
        self.assertEqual([path.read_text() for path in kept], ["mine\n"] * 3)
        self.assertEqual(list(self.folder.glob(".version.*")), [])

    # A copy that was cut never takes the place of the manifest.
    def test_a_cut_copy_does_not_replace_the_manifest(self) -> None:
        self.copy("version.sh", "lib/workspace_version.sh")
        manifest = self.folder / "Cargo.toml"
        manifest.write_text('[workspace.package]\nversion = "1.8.5"\n')
        before = manifest.read_text()
        self.program("cp", 'for last; do :; done\nprintf x >"$last"\nexit 1')
        self.raise_version(status=1)
        self.assertEqual(manifest.read_text(), before)
        self.assertEqual((self.folder / "VERSION").read_text(), "1.08.05\n")
        self.assertEqual(list(self.folder.glob("*.before.*")), [])

    # Whatever file cannot be published, both keep what they had.
    def test_a_version_that_cannot_be_published_changes_nothing(self) -> None:
        self.copy("version.sh", "lib/workspace_version.sh")
        manifest, version = self.folder / "Cargo.toml", self.folder / "VERSION"
        manifest.write_text('[workspace.package]\nversion = "1.8.5"\n')
        before = manifest.read_text(), version.read_text()
        for failing in ("Cargo.toml", "VERSION"):
            self.program(
                "mv",
                f'''for last; do :; done
case "$last:$*" in *before*) ;; */{failing}:*) exit 1 ;; esac
exec {shutil.which("mv")} "$@"''',
            )
            with self.subTest(failing=failing):
                self.raise_version(status=1)
                self.assertEqual((manifest.read_text(), version.read_text()), before)
                self.assertEqual(sorted(path.name for path in self.folder.glob("*.*.*")), [])


@LINUX
class FocusSeriesTests(ScriptTests):
    END = (
        "hablar_foco_fin: focos={0} segundos_dichos=0 segundos_descartados=0 "
        "lotes_iniciados={0} lotes_cancelados=0"
        " lotes_fallidos=0 rechazadas=0 rechazos_cola=0 reintentos_ok=0 descartes_sobrecarga={1}"
    )

    # Give the series that a substitute of the benchmark leaves.
    def series(
        self,
        said: list[int] | range,
        heard: list[int] | dict[int, int],
        focuses: int = 2,
        dropped: int = 0,
    ) -> str:
        # The warning about the audio comes first, and it is not the answer to a focus.
        lines = [f'dicho: causa={cause} frase="x"' for cause in [0, *said]]
        lines += [
            f"marca: etapa=9 nombre=primer_cuadro_audible causa={cause} nanos={nanos}"
            for cause, nanos in (
                heard if isinstance(heard, dict) else dict.fromkeys(heard, 5)
            ).items()
        ]
        return "\n".join([*lines, self.END.format(focuses, dropped)]) + "\n"

    # Give how many milliseconds the core took to attend each cause.
    def woken(self, delays: dict[int, int]) -> str:
        lines = (f"despertar_bus: causa={c} nanos={ms}000000\n" for c, ms in delays.items())
        return "".join(lines)

    # The last focus is the last one that was said, and it has to be heard.
    def test_the_last_focus_has_to_be_heard(self) -> None:
        self.copy("last-focus-tests.sh")
        self.write(self.scripts / "synthetic-benchmark.sh", 'cp "$HOME/series" "$2"')
        for said, heard, status in (
            ([1, 1, 3], [3], 1),
            ([1, 3], [3], 0),
            ([1, 2], [2], 0),
            ([1, 2], [], 1),
            ([1, 2], [1], 1),
            ([2, 1], [2], 1),
            ([1, 2], [21], 1),
            ([1, 1, 2], [2], 1),
            # the order of the sounds counts too, and not only the one of the phrases
            ([1, 2], {1: 5, 2: 10}, 0),
            ([1, 2], {2: 5, 1: 10}, 1),
        ):
            with self.subTest(said=said, heard=heard):
                focuses = max(*said, 2)
                (self.home / "series").write_text(self.series(said, heard, focuses))
                self.run_script(
                    "last-focus-tests.sh",
                    "--eventos",
                    focuses,
                    "--binario",
                    self.binary,
                    status=status,
                )

    # A run that fails at once does not take the place of what another one left.
    def test_a_folder_keeps_the_runs_of_before(self) -> None:
        results = self.folder / "results"
        for script, child, log in (
            ("last-focus-tests.sh", "synthetic-benchmark.sh", "30-por-segundo.log"),
            ("key-cutoff-tests.sh", "speak-focus-tests.sh", "serie-1.log"),
        ):
            self.copy(script)
            self.write(self.scripts / child, "echo refused; exit 1")
            results.mkdir(exist_ok=True)
            (results / log).write_text("of before")
            options = ("--binario", self.binary, "--directorio", results)
            with self.subTest(script=script):
                for _ in range(2):
                    self.run_script(script, *options, status=1)
                self.assertEqual((results / log).read_text(), "of before")
                logs = [path.read_text() for path in results.glob(f"*/{log}")]
                self.assertEqual(logs, ["refused\n"] * 2)

    # A load that never ran, or that ended before, proves nothing.
    def test_every_load_runs_through_the_measurement(self) -> None:
        self.copy("overload-tests.sh")
        self.shorten_waits()
        (self.home / "calm").write_text(self.series([39, 40], [40], 40))
        late = self.series([39, 40], [40], 40, dropped=1)
        few = self.series([2, 3], [3], 3)
        (self.home / "late").write_text(late + self.woken({7: 100}))
        (self.home / "few").write_text(few + self.woken({2: 1, 3: 100}))
        self.write(
            self.scripts / "synthetic-benchmark.sh",
            '''case "$*" in
  *sin-carga.txt*) name=whole ;;
  *pausa-caliente.txt*) name=late ;;
  *ultimo-atrasado-frio.txt*) name=few ;;
  *) name=calm; echo "$*" >"$HOME/options" ;;
esac
cp "$HOME/$name" "$2"
for processor; do :; done
echo "afinidad: fijada=1 cpu=${processor##* } porcion_us=100" >>"$2"''',
        )
        (self.home / "whole").write_text(self.series(range(1, 41), [40], 40))
        for body, status in (
            ('shift 2\nexec "$@"', 0),
            ("exit 1", 1),
            ('shift 2\n[ "$1" = true ] || : >"$5"', 1),
            ('shift 2\n[ "$1" = true ]', 1),
        ):
            self.program("taskset", body)
            with self.subTest(body=body):
                self.run_script(
                    "overload-tests.sh", "--carga", 2, "--binario", self.binary, status=status
                )
        # the loads and the core of the reader share the processor
        self.program("taskset", 'echo "$2" >"$HOME/processor"\nshift 2\nexec "$@"')
        self.run_script("overload-tests.sh", "--carga", 1, "--binario", self.binary, status=0)
        processor = (self.home / "processor").read_text().strip()
        self.assertIn(f"--opciones --core-cpu {processor}\n", (self.home / "options").read_text())
        # the sound of another focus is not the one of the last, and a repeated one hides a silence
        (self.home / "whole").write_text(self.series([*range(1, 40), 39], [39], 40))
        self.run_script("overload-tests.sh", "--binario", self.binary, status=1)
        # what was in the folder is of somebody else, also the reader behind another name
        (self.home / "whole").write_text(self.series(range(1, 41), [40], 40))
        results = self.folder / "results"
        results.mkdir()
        reader = self.binary.read_text()
        (results / "sin-carga.log").hardlink_to(self.binary)
        (results / "carga-0").write_text("mine")
        options = ("--binario", self.binary, "--directorio", results, "--carga", 1)
        self.program("taskset", 'shift 2\nexec "$@"')
        self.run_script("overload-tests.sh", *options, status=0)
        self.assertEqual(self.binary.read_text(), reader)
        self.assertEqual((results / "carga-0").read_text(), "mine")
        # without a focus that came late the overload was not tried, and the last one has to be it
        for name, series, wakes in (
            ("late", late, {}),
            ("late", late, {7: 50}),
            ("few", few, {}),
            ("few", few, {3: 1}),
            ("few", few, {2: 100, 3: 1}),
        ):
            before = (self.home / name).read_text()
            (self.home / name).write_text(series + self.woken(wakes))
            with self.subTest(name=name, wakes=wakes):
                output = self.run_script("overload-tests.sh", "--binario", self.binary, status=1)
                self.assertRegex(output, r"error: .*\blate\b")
            (self.home / name).write_text(before)
        # a last focus that was only prepared, or a burst that did not arrive whole, is a failure
        for heard, focuses in ((39, 40), (40, 39)):
            (self.home / "whole").write_text(self.series(range(1, focuses + 1), [heard], focuses))
            with self.subTest(heard=heard, focuses=focuses):
                self.run_script("overload-tests.sh", "--binario", self.binary, status=1)

    # The keys that raise the generation have a goal, and the sound after the cut has to be there.
    def test_a_cut_needs_its_frame_and_its_goal(self) -> None:
        self.copy("key-cutoff-tests.sh")
        stage = {"tipo": "etapa_corte", "desde": "tecla_llegada", "hasta": "generacion_subida"}
        for frame, figure, series, key, status in (
            (1, 50_000, 1, 50, 0),
            (0, 50_000, 1, 50, 1),
            (1, 50_001, 1, 50, 1),
            (1, None, 1, 50, 1),
            (1, 50_000, 0, 50, 2),
            # the key came before the pause, or after it
            (1, 50_000, 1, 5, 1),
            (1, 50_000, 1, 95, 1),
        ):
            lines = [
                "audio_callback: descartadas=9",
                "hablar_foco_fin: cortes_tecla=1 cortes_fallidos=0",
                f"marca: etapa=1 nombre=tecla_llegada causa=1 nanos={key}",
                f"marca: etapa=1 nombre=generacion_subida causa=1 nanos={key + 1}",
            ]
            pause = "pausa_nucleo: ms=1 desde_ns=10\npausa_nucleo_fin: hasta_ns=90\n"
            (self.home / "errors").write_text(pause)
            lines += ["marca: etapa=2 nombre=primer_cuadro_tras_corte causa=1 nanos=2"] * frame
            (self.home / "series").write_text("\n".join(lines) + "\n")
            self.write(
                self.scripts / "speak-focus-tests.sh",
                'cp "$HOME/series" "$4"; cp "$HOME/errors" "$4.errores"',
            )
            self.write(
                self.binary,
                "exit 1" if figure is None else f"echo '{json.dumps(stage | {'p99_ns': figure})}'",
            )
            with self.subTest(frame=frame, figure=figure, series=series, key=key):
                self.run_script(
                    "key-cutoff-tests.sh",
                    "--series",
                    series,
                    "--binario",
                    self.binary,
                    status=status,
                )

    # A series without echoes would be the fastest of all.
    def test_a_series_without_echoes_ends_the_comparison(self) -> None:
        self.copy("echo-tests.sh")
        self.shorten_waits()
        self.write(
            self.scripts / "speak-focus-tests.sh",
            '''while [ "$1" != --salida ]; do shift; done
echo "$2" >"$2"''',
        )
        total = (
            "echo latencia_eco: completas=24; echo eco_total: p50_ns=2000000 "
            "p95_ns=3000000 p99_ns=4000000"
        )
        for body, status in (
            (total, 0),
            ("echo latencia_eco: completas=0", 1),
            # the field was closed in the middle of the typing
            (total.replace("completas=24", "completas=12"), 1),
            ("exit 1", 1),
            (f'case "$3" in *confirmado-2*) exit 0 ;; esac\n{total}', 1),
        ):
            self.write(self.binary, body)
            with self.subTest(body=body):
                output = self.run_script(
                    "echo-tests.sh", "--series", 2, "--binario", self.binary, status=status
                )
                self.assertEqual("p50: mediana_ms=2.0" in output, status == 0)
        # the window stays for as long as the keys that were asked take
        self.write(
            self.scripts / "speak-focus-tests.sh",
            """echo "$*" >>"$HOME/options"
while [ "$1" != --salida ]; do shift; done
echo "$2" >"$2\"""",
        )
        self.write(self.binary, total.replace("completas=24", "completas=120"))
        self.run_script(
            *("echo-tests.sh", "--series", 1, "--teclas", 120, "--binario", self.binary), status=0
        )
        options = (self.home / "options").read_text().split()
        self.assertGreaterEqual(int(options[options.index("--segundos") + 1]), 15)

    # A reader that hangs or that ends when it is asked to does not make a late run a good one.
    def test_a_late_benchmark_fails_and_leaves_nothing(self) -> None:
        self.copy("synthetic-benchmark.sh")
        self.shorten_waits()
        runtime = self.folder / "runtime"
        self.program(
            "dbus-daemon",
            f"""{sys.executable} -c 'import os, socket
socket.socket(socket.AF_UNIX).bind(os.environ["XDG_RUNTIME_DIR"] + "/banco-a11y.sock")'
exec {SLEEP} 60""",
        )
        self.program(
            "python3",
            f"""case "$1" in
  *benchmark-fake-application.py) echo listo:; trap 'echo fin:; exit 0' USR1
    while :; do {SLEEP} 0.05; done ;;
esac""",
        )
        for ending in ('""', '"exit 0"'):
            shutil.rmtree(runtime, ignore_errors=True)
            runtime.mkdir()
            self.write(
                self.binary,
                f"""trap {ending} TERM
echo "$$" >"$HOME/reader"
echo listo:
while :; do {SLEEP} 0.05; done""",
            )
            with self.subTest(ending=ending):
                output = self.run_script(
                    "synthetic-benchmark.sh",
                    "--interno",
                    "--eventos",
                    1,
                    "--pausa-ms",
                    0,
                    "--jitter-ms",
                    0,
                    "--binario",
                    self.binary,
                    "--salida",
                    self.folder / "run.txt",
                    status=1,
                    XDG_RUNTIME_DIR=str(runtime),
                )
                self.assertIn("did not end in time", output)
                self.assert_gone(int((self.home / "reader").read_text()))


@LINUX
class SessionScriptTests(ScriptTests):
    # Only the folder that the run made is removed.
    def test_an_inherited_folder_is_not_removed(self) -> None:
        self.copy("speak-focus-tests.sh")
        self.write(
            self.scripts / "audio-null.sh", 'ls "$PIPEWIRE_CONFIG_DIR" >"$HOME/config"\nexit 3'
        )
        prefix = self.folder / "pipewire"
        (prefix / "lib/spa-0.2").mkdir(parents=True)
        (prefix / "share/pipewire").mkdir(parents=True)
        (prefix / "share/pipewire/pipewire.conf").write_text("default.clock.min-quantum = 1024\n")
        stranger = self.folder / "stranger"
        stranger.mkdir()
        for options in ((), ("--min-quantum", 256)):
            with self.subTest(options=options):
                self.run_script(
                    "speak-focus-tests.sh",
                    "--binario",
                    self.binary,
                    "--prefijo-pipewire",
                    prefix,
                    *options,
                    status=3,
                    config_temporary=str(stranger),
                )
                self.assertEqual((self.home / "config").read_text(), "pipewire.conf\n")
                self.assertTrue(stranger.is_dir())
                self.assertEqual(list(self.folder.glob("blindtext-config-pw.*")), [])

    # The report that the diagnostics announce is there when they end.
    def test_the_default_reports_stay(self) -> None:
        self.copy("atspi-event-tests.sh", "atspi-tree-tests.sh", "lib/session-isolated.sh")
        self.program(
            "dbus-run-session",
            '''while [ "$1" != --salida ]; do shift; done
echo toolkit=clutter >"$2"
echo notes >"$2.notas"''',
        )
        for script, name in (
            ("atspi-event-tests.sh", "eventos-atspi-salida.txt"),
            ("atspi-tree-tests.sh", "arbol-atspi-salida.txt"),
        ):
            with self.subTest(script=script):
                output = self.run_script(script, "--binario", self.binary, status=0)
                self.assertIn(f"output saved in {self.folder / name}", output)
                self.assertEqual((self.folder / name).read_text(), "toolkit=clutter\n")
                self.assertIn("notes", (self.folder / f"{name}.notas").read_text())
                self.assertEqual(list(self.folder.glob("blindtext-*")), [])

    # Opening the log empties it, so it cannot be the program under any of its names.
    def test_a_log_is_never_the_program(self) -> None:
        self.copy("keyboard-monitor-tests.sh", "kwin-keyboard-tests.sh", "lib/session-isolated.sh")
        for name in ("gnome-shell", "gdbus"):
            self.program(name, "exit 1")
        library = self.scripts / "lib/session-isolated.sh"
        before = self.binary.read_bytes(), library.read_bytes()
        link, copy = self.folder / "link", self.folder / "copy"
        functions = self.folder / "functions"
        os.link(library, functions)
        link.symlink_to(self.binary)
        os.link(self.binary, copy)
        for script in ("keyboard-monitor-tests.sh", "kwin-keyboard-tests.sh"):
            for output in (self.binary, link, copy, functions):
                with self.subTest(script=script, output=output.name):
                    self.assertIn(
                        "cannot point to",
                        self.run_script(
                            script,
                            "--binario",
                            self.binary,
                            "--salida",
                            output,
                            status=2,
                            BLINDTEXT_PRUEBA_CAPTURA="repeticion",
                        ),
                    )
                    self.assertEqual((self.binary.read_bytes(), library.read_bytes()), before)

    # A launcher that leaves its session open fails the test, which then stops what stayed.
    def test_a_group_left_by_its_launcher_is_stopped(self) -> None:
        self.copy("session-cleanup-tests.sh", "lib/session-isolated.sh")
        helper = self.scripts / "lib/session-isolated.sh"
        helper.write_text(helper.read_text() + "\nsession_isolated_clear() { exit $?; }\n")
        canary = subprocess.Popen([SLEEP, "60"], start_new_session=True)
        self.addCleanup(canary.wait)
        self.addCleanup(canary.kill)
        result = self.start("session-cleanup-tests.sh")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        left = re.search(r"error: group (\d+) still has", result.stderr)
        self.assertIsNotNone(left, result.stderr)
        command = ["ps", "-eo", "pgid=,stat="]
        listed = subprocess.run(command, check=True, capture_output=True, text=True)
        running = [
            line
            for line in listed.stdout.splitlines()
            if line.split()[0] == left[1] and not line.split()[1].startswith("Z")
        ]
        if running:
            os.killpg(int(left[1]), signal.SIGKILL)
        self.assertEqual(running, [])
        self.assertIsNone(canary.poll())

    # What must not be announced makes the test of the private audio fail.
    def test_the_audio_test_notices_a_forbidden_text(self) -> None:
        self.copy("null-audio-tests.sh", "audio-null.sh", "lib/session-isolated.sh")
        script = self.scripts / "audio-null.sh"
        original = script.read_text()
        self.run_script("null-audio-tests.sh", status=0)
        for old, new in (
            ("starts a private pipewire and", "has an interactive mode, and starts a pipewire and"),
            ('[ "$#" -gt 0 ] ||', '[ "$#" -gt 0 ] || echo "listo: sumidero"\n[ "$#" -gt 0 ] ||'),
        ):
            with self.subTest(new=new):
                self.assertEqual(original.count(old), 1)
                script.write_text(original.replace(old, new))
                self.assertIn("should not be in", self.run_script("null-audio-tests.sh", status=1))

    # A server that gives another kind of node, or none, does not pass for one with the sink.
    def test_the_audio_test_notices_a_loose_sink(self) -> None:
        self.copy("null-audio-tests.sh", "audio-null.sh", "lib/session-isolated.sh")
        script = self.scripts / "audio-null.sh"
        original = script.read_text()
        loose = ' and props.get("media.class") == "Audio/Sink"'
        for old, new in ((loose, ""), ("if ! timeout -k 1 5 pw-cli create-node", "if ! true")):
            with self.subTest(old=old):
                self.assertEqual(original.count(old), 1)
                script.write_text(original.replace(old, new))
                self.assertIn("failure:", self.run_script("null-audio-tests.sh", status=1))

    # In a language that writes decimals with a comma, `sleep` would refuse the wait.
    def test_the_decimals_do_not_depend_on_the_language(self) -> None:
        for script in SCRIPTS.rglob("*.sh"):
            for line in script.read_text().splitlines():
                if re.search(r"\bawk .*%\.\df", line):
                    self.assertIn("LC_ALL=C awk", line, script.name)

    # The journal of an earlier run is not the one of a reader that crashed.
    def test_an_old_journal_does_not_pass_for_a_new_one(self) -> None:
        self.copy("end-to-end-tests.sh", "compare-sayings.py")
        expected = self.folder / "expected"
        expected.write_text("uno\n")
        prefix = self.folder / "run"
        for body, status in (
            ('echo 0 >"$2.estado"; printf "1\\tuno\\n" >"$2.dichos"', 0),
            (
                (
                    'echo 0 >"$2.estado"; printf "0\\tAviso: el audio no tiene tiempo real; la'
                    ' latencia puede subir.\\n1\\tuno\\n2\\tuno\\n" >"$2.dichos"'
                ),
                0,
            ),
            (
                (
                    'echo 0 >"$2.estado"; '
                    'printf "0\\tModo de depuración. Se registran las frases.\\n'
                    '1\\tuno\\n2\\tuno\\n" >"$2.dichos"'
                ),
                0,
            ),
            ('echo 0 >"$2.estado"; printf "1\\tuno\\n2\\tdos\\n3\\tuno\\n" >"$2.dichos"', 1),
            ('echo 139 >"$2.estado"', 1),
            ("exit 0", 1),
            ('echo 0 >"$2.estado"', 1),
            ('echo 139 >"$2.estado"; printf "1\\tuno\\n" >"$2.dichos"', 1),
        ):
            steps = 'printf "1 tecla-despues-de-salir\\n2 cursor 9\\n" >"$2.pasos"\n'
            self.write(self.scripts / "measure-text.sh", steps + body)
            with self.subTest(body=body):
                self.run_script(
                    "end-to-end-tests.sh",
                    "--binario",
                    self.binary,
                    "--esperado",
                    expected,
                    "--salida",
                    prefix,
                    status=status,
                )

    # The selection of a row comes before or after the second part of its focus, and only once.
    def test_a_late_selection_is_said_once(self) -> None:
        self.copy("compare-sayings.py")
        first, second = "lista. primera, elemento de lista", "segunda, elemento de lista"
        whole, late = "segunda, elemento de lista, seleccionado", "seleccionado"
        for expected, said, status in (
            ([first, second, "casilla"], [first, second, "casilla"], 0),
            ([first, second, "casilla"], [first, late, second, late, "casilla"], 0),
            ([first, second, "casilla"], [first, second, late, "casilla"], 0),
            ([first, second], [first, late, late, second], 1),
            ([first, second, "casilla"], [first, second, "casilla", late], 1),
            ([first, second], [late, first, second], 1),
            ([first, whole], [first, whole, late], 1),
            ([first, second], [first, second, "no seleccionado"], 1),
            ([first, second], [first, late], 1),
            ([first, second], [first, first, late, second], 1),
        ):
            places = (self.folder / "expected", self.folder / "said")
            for place, phrases in zip(places, (expected, said), strict=True):
                place.write_text("".join(f"{phrase}\n" for phrase in phrases))
            with self.subTest(said=said):
                output = self.run_script(
                    "compare-sayings.py", *places, status=status, shell=sys.executable
                )
                self.assertEqual(bool(output), status == 1)

    # What is kept as expected has no late selection, and one that was said twice is not kept.
    def test_an_accepted_run_can_be_the_expected_one(self) -> None:
        self.copy("compare-sayings.py")
        row, late = "segunda, elemento de lista", "seleccionado"
        said, expected = self.folder / "said", self.folder / "expected"
        said.write_text(f"{row}\n{late}\ncasilla\n")
        options = {"shell": sys.executable}
        kept = self.run_script("compare-sayings.py", "--normalize", said, status=0, **options)
        expected.write_text(kept)
        for times in range(3):
            said.write_text(f"{row}\n" + f"{late}\n" * times + "casilla\n")
            status = int(times == 2)
            self.run_script("compare-sayings.py", expected, said, status=status, **options)
        self.run_script("compare-sayings.py", "--normalize", said, status=1, **options)
        # one that was copied by hand with its selection is refused too
        said.write_text(f"{row}\n{late}\ncasilla\n")
        self.run_script("compare-sayings.py", said, said, status=1, **options)

    # Two runs with the same files take turns, and each one compares what its own reader said.
    def test_two_runs_do_not_share_their_files(self) -> None:
        self.copy("end-to-end-tests.sh", "compare-sayings.py")
        holding, go_on = self.home / "holding", self.home / "go-on"
        self.write(
            self.scripts / "measure-text.sh",
            f"""for voice; do :; done
echo 0 >"$2.estado"
if [ "$voice" = espeak ]; then
  : >"{holding}"
  while [ ! -e "{go_on}" ]; do {SLEEP} 0.02; done
fi
printf "1 tecla-despues-de-salir\\n2 cursor 9\\n" >"$2.pasos"
printf "1\\t$voice\\n" >"$2.dichos\"""",
        )

        # One of the runs, which ends well if it finds the name of its voice.
        def run(voice: str) -> str:
            expected = self.folder / f"expected-{voice}"
            expected.write_text(f"{voice}\n")
            options = ("--binario", self.binary, "--esperado", expected, "--voz", voice)
            places = ("--salida", self.folder / "run")
            return self.run_script("end-to-end-tests.sh", *options, *places, status=0)

        with ThreadPoolExecutor() as pool:
            first = pool.submit(run, "espeak")
            try:
                limit = time.monotonic() + 20
                while not holding.exists():
                    self.assertLess(time.monotonic(), limit)
                    time.sleep(0.02)
                second = pool.submit(run, "daniela")
                time.sleep(1)
                self.assertFalse(second.done())
            finally:
                go_on.touch()
            first.result()
            second.result()

    # The reader says the same if the application never gets the key that follows its end.
    def test_a_key_that_is_lost_after_the_end_is_noticed(self) -> None:
        self.copy("end-to-end-tests.sh", "compare-sayings.py")
        expected = self.folder / "expected"
        expected.write_text("uno\n")
        for steps in ("3 cursor 9\\n4 tecla-despues-de-salir\\n", "3 cursor 9\\n"):
            body = (
                f'printf "{steps}" >"$2.pasos"; echo 0 >"$2.estado"; '
                'printf "1\\tuno\\n" >"$2.dichos"'
            )
            self.write(self.scripts / "measure-text.sh", body)
            output = self.run_script(
                "end-to-end-tests.sh",
                "--binario",
                self.binary,
                "--esperado",
                expected,
                "--salida",
                self.folder / "run",
                status=1,
            )
            self.assertIn("did not reach the application", output)

    # The layout of the library is compiled from a file that is there.
    def test_the_piper_probe_compiles_the_layout(self) -> None:
        self.program(
            "cc",
            """for source in "$@"; do
  case "$source" in *.c) [ -f "$source" ] || exit 1; echo "${source##*/}" >>"$HOME/compiled" ;; esac
done""",
        )
        self.program("cargo", "exit 0")
        self.program("python3", "exit 0")
        voice = self.folder / "voice"
        (voice / "transmision").mkdir(parents=True)
        for name in (
            "es_AR-daniela-high.onnx.json",
            "transmision/es_AR-daniela-high.encoder.onnx",
            "transmision/es_AR-daniela-high.decoder.onnx",
        ):
            (voice / name).write_text("x")
        self.scripts = SCRIPTS
        self.run_script("probes-piper-debian.sh", self.binary, voice, self.folder, status=0)
        compiled = (self.home / "compiled").read_text().split()
        self.assertEqual(sorted(compiled), ["check-layout.c", "convertir_daniela.c"])

    # The model that is cut halfway is made with what the repository has.
    def test_the_loop_model_is_generated(self) -> None:
        model = self.folder / "loop.onnx"
        script = ROOT / "crates/ffi_onnxruntime/abi/generar_bucle.py"
        subprocess.run(
            [sys.executable, "-B", "-s", str(script), str(model)], check=True, cwd=self.folder
        )
        self.assertIn(b"bucle_de_prueba", model.read_bytes())

    # A program with the same name in another session goes on.
    def test_only_the_programs_of_the_session_are_stopped(self) -> None:
        copy = self.programs / "pipewire-pulse"
        shutil.copy(SLEEP, copy)
        runtime = self.folder / "private"
        own, other = (
            subprocess.Popen([str(copy), "60"], env={"XDG_RUNTIME_DIR": folder})
            for folder in (str(runtime), f"{runtime}2")
        )
        for process in (own, other):
            self.addCleanup(process.wait)
            self.addCleanup(process.kill)
        self.copy("lib/session_processes.sh")
        self.write(
            self.scripts / "stop.sh",
            f". {self.scripts}/lib/session_processes.sh\nstop_in_session pipewire-pulse",
        )
        self.run_script("stop.sh", status=0, XDG_RUNTIME_DIR=str(runtime))
        self.assertEqual(own.wait(timeout=5), -signal.SIGTERM)
        self.assertIsNone(other.poll())


@LINUX
class MilestoneTests(ScriptTests):
    # Substitutes of the measurement and of its analysis. SPEED is what the reader takes.
    def prepare(self) -> None:
        self.copy("measure-milestone1.sh", "measure-external-focus-series.sh", "gate-milestone1.py")
        self.write(
            self.scripts / "measure-external-focus.sh",
            '''[ "$SPEED" != none ] || exit 1
while [ "$1" != --salida ]; do shift; done
echo "$SPEED" >"$2.bloques"''',
        )
        (self.scripts / "analyze-external-measurement.py").write_text("""import json, sys
subjects = {}
arguments = iter(sys.argv[3:])
for argument in arguments:
    name, _, prefixes = argument.partition("=")
    if name == "--correlacion":
        next(arguments)
    elif name in ("orca", "blindtext"):
        speeds = [float(open(prefix + ".bloques").read()) for prefix in prefixes.split(",")]
        speed = 50.0 if name == "orca" else max(speeds)
        counts = {"n": len(speeds), "sin_audio": 0, "descartados": 0}
        subjects[name] = counts | {"p50_ms": speed, "p95_ms": speed}
print(json.dumps({"escenario": sys.argv[2], "sujetos": subjects}))
""")

    # Neither a slower reader nor a run that failed or measured less keeps an earlier victory.
    def test_a_run_never_inherits_a_victory(self) -> None:
        self.prepare()
        results = self.folder / "results"
        every = "corte eco12 flecha"
        for speed, scenarios, status, wins in (
            ("5", every, 0, True),
            ("90", every, 0, False),
            ("5", every, 0, True),
            ("90", "eco15", 0, False),
            ("5", every, 0, True),
            ("none", every, 1, False),
        ):
            with self.subTest(speed=speed, scenarios=scenarios):
                self.run_script(
                    "measure-milestone1.sh",
                    results,
                    "--binario",
                    self.binary,
                    "--series",
                    2,
                    "--escenarios",
                    scenarios,
                    status=status,
                    SPEED=speed,
                )
                gate = subprocess.run(
                    [
                        sys.executable,
                        str(self.scripts / "gate-milestone1.py"),
                        "--directorio",
                        str(results),
                        "--json",
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                self.assertEqual(json.loads(gate.stdout)["pasa"], wins)

    # A name that is not of a scenario deletes nothing.
    def test_an_unknown_scenario_deletes_nothing(self) -> None:
        self.prepare()
        results = self.folder / "results"
        results.mkdir()
        files = [results / "other.json", results / "corte.json", self.folder / "outside.json"]
        for file in files:
            file.write_text("kept")
        for option in (("--escenarios", ""), ("--escenarios", "  "), ("--series", "00")):
            with self.subTest(option=option):
                arguments = (results, "--binario", self.binary, *option)
                self.run_script("measure-milestone1.sh", *arguments, status=2)
                self.assertEqual({file.read_text() for file in files}, {"kept"})
        for name in ("other", "../outside", "*"):
            with self.subTest(name=name):
                self.run_script(
                    "measure-milestone1.sh",
                    results,
                    "--binario",
                    self.binary,
                    "--escenarios",
                    f"corte {name}",
                    status=2,
                )
                self.assertEqual({file.read_text() for file in files}, {"kept"})
        # nor does a folder whose name only has one more line
        self.run_script(
            "measure-milestone1.sh",
            f"{results}\n",
            "--binario",
            self.binary,
            "--escenarios",
            "corte eco12 flecha",
            status=2,
            SPEED="5",
        )
        self.assertEqual({file.read_text() for file in files}, {"kept"})

    # A folder that the analysis cannot take is refused before anything is deleted or measured.
    def test_a_folder_with_a_comma_keeps_its_reports(self) -> None:
        self.prepare()
        self.write(self.scripts / "measure-external-focus-series.sh", ': >"$HOME/ran"\nexit 1')
        results = self.folder / "datos,enero"
        results.mkdir()
        files = [results / name for name in ("eco.json", "corte.json", "analisis-corte.txt")]
        for file in files:
            file.write_text("kept")
        self.run_script(
            "measure-milestone1.sh",
            results,
            "--binario",
            self.binary,
            "--escenarios",
            "corte",
            status=2,
        )
        self.assertEqual([file.read_text() for file in files], ["kept"] * 3)
        self.assertFalse((self.home / "ran").exists())

    def test_a_series_that_cannot_be_measured_is_a_failure(self) -> None:
        self.copy("measure-speak-focus-series.sh")
        for code in (0, 1):
            self.write(self.scripts / "speak-focus-tests.sh", f"exit {code}")
            self.run_script(
                "measure-speak-focus-series.sh",
                self.folder / "series",
                f"a@{self.binary}@",
                status=code,
            )


@LINUX
class PrivateDesktopTests(DesktopTests):
    # Yielding the keyboard is an answer of the bus, and somebody has to have taken the name of
    # Orca.
    def test_a_silent_bus_is_not_a_released_keyboard(self) -> None:
        self.copy("coexistence-tests.sh", "lib/session-isolated.sh")
        self.program(
            "python3",
            f"""case "$1" in
  *recording-sink.py) echo listo ;;
  *fork-name.py) echo "reclamado: $2 $CLAIM" ;;
esac
exec {SLEEP} 60""",
        )
        for claim, answer, status in (
            (1, "echo '(false,)'", 0),
            (1, "echo '(true,)'", 1),
            (1, "exit 1", 1),
            (3, "echo '(false,)'", 1),
        ):
            self.program(
                "gdbus",
                f"""case "$*" in
  *GetNameOwner*) echo "(':1.5',)" ;;
  *NameHasOwner*) {answer} ;;
esac""",
            )
            with self.subTest(claim=claim, answer=answer):
                self.measure(
                    "coexistence-tests.sh",
                    "--escenario",
                    "orca-aparece",
                    status=status,
                    CLAIM=str(claim),
                )

    # The measurement of the restart never touches the reader of the account, and says when the
    # keyboard is not given back.
    def test_a_restart_is_measured_apart_from_the_account(self) -> None:
        units = self.folder / "manager"
        other = self.write(units / "systemd/user/blindtext-medicion-1.service", "other")
        shutil.copytree(ROOT / "project_data/systemd", self.folder / "project_data/systemd")
        self.copy("measure-restart.sh", "sample_statistics.py", "lib/session_processes.sh")
        installed = self.write(self.home / ".local/bin/blindtext", "installed")
        self.program(
            "systemctl",
            """echo "$*" >>"$HOME/manager"
for unit in "$XDG_RUNTIME_DIR/systemd/user/blindtext-medicion-"*; do
  case "$unit" in *-1.service) ;; *) [ ! -f "$unit" ] || cp "$unit" "$HOME/unit" ;; esac
done""",
        )
        self.program(
            "python3",
            f"""case "$1" in
  -c | -) exec {sys.executable} "$@" ;;
  *recording-sink.py) echo listo
    trap "exit 0" TERM
    while :; do {SLEEP} 0.02; done ;;
  *correlate-phrase.py) echo "inicio_ns=5 correlacion=0.9"; exit ;;
  *test-application-gtk.py) echo "1 texto-ventana" >"$PASO_ARCHIVO" ;;
  *gnome-virtual-keyboard.py)
    trap : USR1
    echo listo
    while [ "$KEYBOARD" != gone ]; do
      read -r order <"$TECLADO_ORDENES" || continue
      [ "$KEYBOARD" = deaf ] || echo "2 cursor" >>"{self.folder}/run.pasos"
    done
    exit 0 ;;
esac
exec {SLEEP} 60""",
        )
        for name in ("LD_LIBRARY_PATH", "SPA_PLUGIN_DIR"):
            os.environ.setdefault(name, "")
        for keyboard, status in (("good", 0), ("deaf", 1), ("gone", 1)):
            (self.home / "manager").unlink(missing_ok=True)
            with self.subTest(keyboard=keyboard):
                output = self.measure(
                    "measure-restart.sh",
                    "--repeticiones",
                    0,
                    "--panicos",
                    0,
                    status=status,
                    BLINDTEXT_MEDICION_GESTOR=str(units),
                    KEYBOARD=keyboard,
                    DBUS_SESSION_BUS_ADDRESS="unix:path=/private",
                )
                self.assertEqual("the arrow did not reach" in output, status == 1)
                orders = (self.home / "manager").read_text()
                self.assertNotIn("blindtext.service", orders)
                self.assertNotIn("set-environment", orders)
                self.assertEqual(installed.read_text(), "#!/bin/sh\ninstalled\n")
                self.assertNotIn("medicion-1.service", orders)
                self.assertEqual(list(units.glob("systemd/user/*")), [other])
                self.assertEqual(other.read_text(), "#!/bin/sh\nother\n")
        unit = (self.home / "unit").read_text()
        self.assertIn(f'ExecStart="{self.runtime}/blindtext" --compatibilidad orca\n', unit)
        self.assertIn('Environment="DBUS_SESSION_BUS_ADDRESS=unix:path=/private"\n', unit)
        # Without audio there is nothing to stop yet.
        (self.home / "manager").unlink()
        self.program("pw-metadata", "exit 0")
        self.measure("measure-restart.sh", status=1, BLINDTEXT_MEDICION_GESTOR=str(units))
        self.assertFalse((self.home / "manager").exists())


if __name__ == "__main__":
    unittest.main()
