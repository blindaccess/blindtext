#!/usr/bin/env python3
"""Check the races and the failures of the recorder, the probes, the bench and the VM copy."""

from __future__ import annotations

import os
import re
import runpy
import shutil
import subprocess
import sys
import types
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

from lib.script_tests import ROOT, SCRIPTS, SLEEP, ScriptTests


class RecorderFailureTests(ScriptTests):
    # A sample that is not audio ends the recorder, and pw-cat ends with it.
    def test_a_failed_recording_leaves_no_child(self) -> None:
        source = (
            f"#!{sys.executable}\n"
            "import os, struct, sys, time\n"
            "open(os.environ['CHILD_PID'], 'w').write(str(os.getpid()))\n"
            "sys.stdout.buffer.write(struct.pack('<ff', float('nan'), 0.0))\n"
            "sys.stdout.buffer.flush()\n"
            "time.sleep(60)\n"
        )
        (self.programs / "pw-cat").write_text(source)
        (self.programs / "pw-cat").chmod(0o755)
        child = self.folder / "child"
        environment = {"PATH": f"{self.programs}:{os.environ['PATH']}", "CHILD_PID": str(child)}
        result = subprocess.run(
            [sys.executable, str(SCRIPTS / "recording-sink.py"), str(self.folder / "blocks")],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=30,
            env=os.environ | environment,
        )
        self.assertNotEqual(result.returncode, 0)
        process = int(child.read_text())
        try:
            self.assert_gone(process)
        finally:
            subprocess.run(["kill", "-KILL", str(process)], check=False, capture_output=True)


class PendingCallTests(unittest.TestCase):
    # A call that the child sent before it left is counted, although it is dispatched late.
    def test_a_late_call_of_the_child_is_rejected(self) -> None:
        late = RuntimeError("late")
        for processes in ([77], [late, 77]):
            with self.subTest(processes=processes):
                names = [[":1.1"]] * (2 * len(processes) - 1)
                self.reject_late_call(
                    {"ListNames": [*names, []], "GetConnectionUnixProcessID": processes}
                )

    def reject_late_call(self, answers: dict[str, list[Any]]) -> None:
        repository = types.ModuleType("gi.repository")
        repository.Gio = types.SimpleNamespace(
            DBusCallFlags=types.SimpleNamespace(NONE=0),
        )
        repository.GLib = types.SimpleNamespace(
            Variant=lambda *_: None,
            VariantType=types.SimpleNamespace(new=lambda _: None),
            Error=RuntimeError,
        )
        with patch.dict(sys.modules, {"gi": types.ModuleType("gi"), "gi.repository": repository}):
            module = runpy.run_path(str(SCRIPTS / "probe-monitor-missing.py"))
        probe = object.__new__(module["AvailabilityProbe"])
        pending = [lambda: setattr(probe, "calls_no_authorized", 1)]
        context = types.SimpleNamespace(iteration=lambda _: bool(pending and not pending.pop()()))

        def call_sync(*arguments: object) -> object:
            value = answers[arguments[3]].pop(0)
            if isinstance(value, Exception):
                raise value
            return types.SimpleNamespace(unpack=lambda: (value,))

        probe.connection = types.SimpleNamespace(call_sync=call_sync)
        probe.iteration_loop = types.SimpleNamespace(get_context=lambda: context)
        probe.upper_bound = float("inf")
        probe.operation_mode = "identidad"
        probe.calls_no_authorized = 0
        probe.output_result = bytearray("monitor rechazado: identidad\n", "utf-8")
        probe.child = types.SimpleNamespace(
            pid=77, returncode=0, stdout=types.SimpleNamespace(close=lambda: None)
        )
        probe.require_name_monitor_free = lambda: None
        with self.assertRaisesRegex(RuntimeError, "recibió llamadas"):
            probe.finish_case()


class BenchOutputTests(ScriptTests):
    # No output of the bench is the program that it measures, under any name.
    def test_an_output_is_never_the_program(self) -> None:
        self.copy("synthetic-benchmark.sh")
        self.program("uname", "echo Linux")
        self.program("dbus-daemon", "exit 0")
        before = self.binary.read_bytes()
        report = self.folder / "report"
        for output, linked in (
            (self.binary, None),
            (report, "report.errores"),
            (report, "report.emitidos"),
            (report, "report.notas"),
        ):
            if linked:
                os.link(self.binary, self.folder / linked)
            with self.subTest(output=output, linked=linked):
                said = self.run_script(
                    "synthetic-benchmark.sh",
                    "--interno",
                    "--binario",
                    self.binary,
                    "--salida",
                    output,
                    status=2,
                )
                self.assertIn("no puede apuntar", said)
                self.assertEqual(self.binary.read_bytes(), before)
            if linked:
                (self.folder / linked).unlink()


class CaptureLimitTests(unittest.TestCase):
    # The trace and the reader of the capture hold both gates of eight seconds, with the same limit.
    def test_the_stereo_limits_cover_the_deadline(self) -> None:
        example = ROOT / "crates/end_to_end_tests/examples/stereo_output.rs"
        frames = re.search(r"CAPACITY_TRACE: usize = ([\d_]+);", example.read_text("utf-8"))
        script = (SCRIPTS / "pipewire-output-tests.sh").read_text("utf-8")
        limit = re.search(r"MAX_FRAMES, MAX_ZEROS = (\d+),", script)
        self.assertEqual(int(frames[1]), int(limit[1]))
        self.assertGreaterEqual(int(limit[1]), 48_000 * 9)


class MachineCopyTests(ScriptTests):
    # Prepare a repository here, its clone in the machine, and substitutes of what reaches it.
    def setUp(self) -> None:
        super().setUp()
        self.local = self.folder / "local"
        self.remote = self.folder / "remote"
        shutil.copytree(SCRIPTS / "vm", self.local / "scripts/vm")
        verify = self.local / "scripts/verify_project.sh"
        verify.write_text('#!/bin/sh\necho "{}" >"$BLINDTEXT_EMITIR_EVIDENCIA_LINUX"\n')
        verify.chmod(0o755)
        (self.remote / ".cargo").mkdir(parents=True)
        (self.remote / ".cargo/env").write_text("")
        self.git = shutil.which("git")
        self.at(self.local, "init", "-q")
        self.at(self.local, "add", "-A")
        self.at(self.local, "commit", "-q", "-m", "one")
        self.at(self.folder, "clone", "-q", str(self.local), str(self.remote / "blindtext-claude"))
        remote = f'export HOME="{self.remote}"'
        self.program(
            "ssh", f'shift 5\necho "$1" >>"{self.folder}/asked"\n{remote}\nexec sh -c "$1"'
        )
        self.program(
            "scp",
            """shift 3
for last; do :; done
while [ "$#" -gt 1 ]; do cp "${1#*:}" "${last#*:}" || exit 1; shift; done""",
        )
        self.program("flock", '[ "$1" != -o ] || shift\nshift\nexec "$@"')
        self.program("setsid", 'exec "$@"')
        self.program("sleep", f"exec {SLEEP} 0.5")

    def at(self, folder: Path, *arguments: str) -> None:
        identity = ["-c", "user.name=test", "-c", "user.email=test@localhost"]
        command = [self.git, "-C", str(folder), *identity, "-c", "commit.gpgsign=false"]
        subprocess.run([*command, *arguments], check=True, capture_output=True)

    def machine(self, *arguments: object, status: int) -> str:
        script = self.local / "scripts/vm/vm.sh"
        environment = {
            "PATH": f"{self.programs}:{os.environ['PATH']}",
            "BLINDTEXT_VM": "test@localhost",
            "HOME": str(self.home),
            "TMPDIR": str(self.folder),
        }
        result = subprocess.run(
            ["bash", str(script), *map(str, arguments)],
            check=False,
            capture_output=True,
            text=True,
            timeout=90,
            env=os.environ | environment,
        )
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout + result.stderr

    # A list or a step of git that fails is a failed copy, and a failed list moves nothing.
    def test_a_failed_copy_is_not_a_copy(self) -> None:
        (self.local / "new").write_text("new\n")
        self.at(self.local, "add", "-A")
        self.at(self.local, "commit", "-q", "-m", "two")
        clone = self.remote / "blindtext-claude"
        for failing in ("ls-files", "add", "commit"):
            self.failing_git(failing)
            (self.folder / "asked").write_text("")
            with self.subTest(failing=failing):
                self.machine("copy", status=1)
                if failing == "ls-files":
                    self.assertNotIn("tree.sh", (self.folder / "asked").read_text())
            (self.programs / "git").unlink()
            self.at(clone, "reset", "-q", "--hard", "HEAD")
            self.at(clone, "clean", "-qfd")
        self.assertIn("has this tree", self.machine("copy", status=0))

    # A package that was deleted leaves no folder, which Cargo would take for a broken package.
    def test_a_deleted_package_leaves_no_folder(self) -> None:
        manifest = self.local / "crates/gone/Cargo.toml"
        (manifest.parent / "src").mkdir(parents=True)
        kept = self.local / "crates/kept/Cargo.toml"
        for file in (manifest, manifest.parent / "src/lib.rs", kept):
            file.parent.mkdir(exist_ok=True)
            file.write_text("\n")
        for step, message in ((["add", "-A"], "two"), (["rm", "-rq", "crates/gone"], "three")):
            self.at(self.local, *step)
            self.at(self.local, "commit", "-q", "-m", message)
            self.assertIn("has this tree", self.machine("copy", status=0))
        crates = self.remote / "blindtext-claude/crates"
        self.assertEqual([folder.name for folder in crates.iterdir()], ["kept"])

    def failing_git(self, step: str) -> None:
        self.program("git", f'case " $* " in *" {step} "*) exit 1 ;; esac\nexec {self.git} "$@"')

    # In the machine, a failed step or a list without files ends in failure and moves nothing.
    def test_the_machine_does_not_answer_with_an_old_tree(self) -> None:
        clone = self.remote / "blindtext-claude"
        script = self.local / "scripts/vm/tree.sh"
        environment = {"PATH": f"{self.programs}:{os.environ['PATH']}", "HOME": str(self.remote)}
        every = subprocess.run(
            [self.git, "-C", str(clone), "ls-files"], check=True, capture_output=True, text=True
        ).stdout
        for failing, listed in (("add", every), (None, "")):
            if failing:
                self.failing_git(failing)
            (self.folder / "tree-files.txt").write_text(listed)
            with self.subTest(failing=failing, listed=listed):
                result = subprocess.run(
                    ["bash", str(script), str(self.folder), "any"],
                    input=b"\0" * 10240,
                    check=False,
                    capture_output=True,
                    timeout=30,
                    env=os.environ | environment,
                )
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertTrue((clone / "scripts/vm/vm.sh").is_file())
            (self.programs / "git").unlink(missing_ok=True)

    # Two runs with one name do not share the log, and each brings its own evidence.
    def test_each_gate_has_its_own_log(self) -> None:
        for number in (1, 2):
            evidence = self.folder / f"{number}" / "same.json"
            evidence.parent.mkdir()
            with self.subTest(number=number):
                self.assertIn("The gate passed", self.machine("gate", evidence, status=0))
                self.assertEqual(evidence.read_text(), "{}\n")
        # an evidence of before is not the one of this run, and half of one is not an evidence
        evidence = self.folder / "1/same.json"
        self.machine("gate", evidence, status=1)
        self.assertEqual(evidence.read_text(), "{}\n")
        copier = shutil.which("scp", path=str(self.programs))
        whole = Path(copier).read_text()
        self.program(
            "scp",
            'case "$*" in *evidence.json*) for f; do :; done; printf x >"$f"; exit 1 ;; esac\n'
            + whole.split("\n", 1)[1],
        )
        cut = self.folder / "cut.json"
        self.machine("gate", cut, status=1)
        self.assertEqual(list(self.folder.glob("cut.json*")), [])
        self.assertEqual(list(self.remote.glob("same.*")), [])
        self.assertEqual(len(list(self.remote.glob("vm-runs/*/gate.log"))), 3)


if __name__ == "__main__":
    unittest.main()
