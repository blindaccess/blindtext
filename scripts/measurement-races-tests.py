#!/usr/bin/env python3
"""Check the races and the failures of the recorder, the probes, the bench and the VM copy."""

from __future__ import annotations

import contextlib
import os
import re
import runpy
import shutil
import signal
import subprocess
import sys
import types
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import Mock, patch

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
        except AssertionError:
            # only one that is still there is stopped: later its number may be of somebody else
            os.kill(process, signal.SIGKILL)
            raise


class KeyConfirmationTests(ScriptTests):
    # A key that the compositor did not take, or did not release, is not one that was sent.
    def test_only_a_whole_key_is_confirmed(self) -> None:
        repository = types.ModuleType("gi.repository")
        repository.Gio = types.SimpleNamespace(DBusCallFlags=types.SimpleNamespace(NONE=0))
        repository.GLib = types.SimpleNamespace(Variant=lambda *_: None, SOURCE_CONTINUE=True)
        for refused, confirmed in ((None, 2), (3, 1), (4, 1)):
            journal = self.folder / f"keys-{refused}"
            answers = [RuntimeError("refused") if call == refused else None for call in range(1, 5)]
            connection = Mock(call_sync=Mock(side_effect=answers))
            modules = {"gi": types.ModuleType("gi"), "gi.repository": repository}
            with (
                self.subTest(refused=refused),
                patch.dict(sys.modules, modules),
                patch.dict(os.environ, {"TECLADO_EVENTOS": str(journal)}),
            ):
                keyboard = runpy.run_path(str(SCRIPTS / "gnome-virtual-keyboard.py"))
                with contextlib.suppress(RuntimeError):
                    for _ in range(2):
                        keyboard["tap"](connection, "", 97)
                keyboard["events"].close()
                lines = [line.split()[0] for line in journal.read_text().splitlines()]
                self.assertEqual((lines.count("tecla"), lines.count("confirmada")), (2, confirmed))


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
        with self.assertRaisesRegex(RuntimeError, "got calls"):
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
                self.assertIn("cannot point to", said)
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

    def machine(self, *arguments: object, status: int, **changes: str) -> str:
        script = self.local / "scripts/vm/vm.sh"
        environment = {
            "PATH": f"{self.programs}:{os.environ['PATH']}",
            # the gate that runs these tests has its own reader to compare with
            "BLINDTEXT_PREVIOUS_READER": "",
            "BLINDTEXT_VM": "test@localhost",
            "HOME": str(self.home),
            "TMPDIR": str(self.folder),
            **changes,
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

    # A step that fails leaves the tree that was there, and the next copy needs no help.
    def test_a_failed_copy_is_not_a_copy(self) -> None:
        (self.local / "new").write_text("new\n")
        self.at(self.local, "add", "-A")
        self.at(self.local, "commit", "-q", "-m", "two")
        clone = self.remote / "blindtext-claude"
        before = self.tree_of(clone)
        for failing in ("ls-files", "add", "write-tree", "commit-tree", "merge"):
            self.failing_git(failing)
            (self.folder / "asked").write_text("")
            with self.subTest(failing=failing):
                self.machine("copy", status=1)
                if failing == "ls-files":
                    self.assertNotIn("tree.sh", (self.folder / "asked").read_text())
                self.assertTrue((self.folder / "failed").exists())
                self.assertEqual(self.tree_of(clone), before)
                self.assertFalse((clone / "new").exists())
            (self.programs / "git").unlink()
        self.assertIn("has this tree", self.machine("copy", status=0))
        self.assertEqual((clone / "new").read_text(), "new\n")
        left = {path.name for path in self.remote.glob("vm-runs/*/tree.*")}
        self.assertEqual(left, {"tree.sh"})

    # What nobody saved in the machine is not written over, and a cut transfer changes nothing.
    def test_a_copy_respects_the_machine(self) -> None:
        clone = self.remote / "blindtext-claude"
        (self.local / "new").write_text("new\n")
        (self.local / "scripts/verify_project.sh").write_text("changed\n")
        self.at(self.local, "add", "-A")
        self.at(self.local, "commit", "-q", "-m", "two")
        (clone / "mine").write_text("mine\n")
        self.assertIn("not saved", self.machine("copy", status=1))
        self.assertEqual((clone / "mine").read_text(), "mine\n")
        (clone / "mine").unlink()
        before = self.tree_of(clone)
        whole = shutil.which("tar")
        self.program(
            "tar",
            f'case "$*" in *-cf*) {whole} "$@" | head -c 3000 ;; *) exec {whole} "$@" ;; esac',
        )
        self.machine("copy", status=1)
        self.assertEqual(self.tree_of(clone), before)
        (self.programs / "tar").unlink()
        self.assertIn("has this tree", self.machine("copy", status=0))

    # A file that the machine ignores is not in the history of anybody, so it is not replaced.
    def test_a_copy_respects_what_is_ignored(self) -> None:
        clone = self.remote / "blindtext-claude"
        (self.local / ".gitignore").write_text("new.txt\n")
        self.at(self.local, "add", "-A")
        self.at(self.local, "commit", "-q", "-m", "two")
        self.machine("copy", status=0)
        (clone / "new.txt").write_text("mine\n")
        (self.local / "new.txt").write_text("theirs\n")
        self.at(self.local, "add", "-f", "new.txt")
        self.at(self.local, "commit", "-q", "-m", "three")
        before = self.tree_of(clone)
        self.machine("copy", status=1)
        self.assertEqual(self.tree_of(clone), before)
        self.assertEqual((clone / "new.txt").read_text(), "mine\n")

    # Nothing stays here of a run, neither of one that is not understood.
    def test_a_run_leaves_no_files_here(self) -> None:
        here = self.folder / "here"
        here.mkdir()
        for action, status in (("copy", 0), ("other", 2)):
            self.machine(action, status=status, TMPDIR=str(here))
            self.assertEqual(list(here.iterdir()), [])

    # The committed tree of a clone, which has to be clean.
    def tree_of(self, clone: Path) -> str:
        answers = [
            subprocess.run(
                [shutil.which("git"), "-C", str(clone), *question],
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            for question in (("status", "--porcelain"), ("rev-parse", "HEAD^{tree}"))
        ]
        self.assertEqual(answers[0], "")
        return answers[1]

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
        failed = self.folder / "failed"
        refusal = f'case " $* " in *" {step} "*) : >"{failed}"; exit 1 ;; esac'
        self.program("git", f'{refusal}\nexec {self.git} "$@"')

    # In the machine, a failed step or a transfer without files ends in failure and moves nothing.
    def test_the_machine_does_not_answer_with_an_old_tree(self) -> None:
        clone = self.remote / "blindtext-claude"
        script = self.local / "scripts/vm/tree.sh"
        environment = {"PATH": f"{self.programs}:{os.environ['PATH']}", "HOME": str(self.remote)}
        tree = self.tree_of(clone)
        every = subprocess.run(
            ["tar", "--exclude=.git", "-cf", "-", "-C", str(clone), "."],
            check=True,
            capture_output=True,
        ).stdout
        # the last one is the same tree without any failure, so nothing else refuses the others
        for failing, listed in (("add", every), (None, b"\0" * 10240), (None, every)):
            if failing:
                self.failing_git(failing)
            with self.subTest(failing=failing, size=len(listed)):
                result = subprocess.run(
                    ["bash", str(script), str(self.folder), tree],
                    input=listed,
                    check=False,
                    capture_output=True,
                    timeout=30,
                    env=os.environ | environment,
                )
                is_right = failing is None and listed is every
                self.assertEqual(result.returncode == 0, is_right, result.stdout)
                self.assertEqual((self.folder / "failed").exists(), failing is not None)
                (self.folder / "failed").unlink(missing_ok=True)
                self.assertTrue((clone / "scripts/vm/vm.sh").is_file())
            (self.programs / "git").unlink(missing_ok=True)

    # The speed is compared with the package of the version of the tree, and with no other one.
    def test_the_gate_measures_against_its_own_version(self) -> None:
        verify = self.local / "scripts/verify_project.sh"
        verify.write_text(
            verify.read_text() + 'echo "reader=$BLINDTEXT_PREVIOUS_READER" >"$HOME/compared"\n'
        )
        (self.local / "VERSION").write_text("1.02.03\n")
        platform = self.local / "project_data/debian/package-platform.sh"
        platform.parent.mkdir(parents=True)
        platform.write_text("package_release() { echo here; }\n")
        self.at(self.local, "add", "-A")
        self.at(self.local, "commit", "-q", "-m", "two")
        machine = os.uname().machine
        own = f"blindtext-1.02.03-here-{machine}"
        others = (
            f"{own}.changed.1",
            f"blindtext-1.02.04-here-{machine}",
            "blindtext-1.02.03-there",
        )
        for number, name in enumerate((*others, own)):
            reader = self.remote / "paquetes" / name / "blindtext"
            reader.parent.mkdir(parents=True)
            reader.write_text("")
            with self.subTest(name=name):
                self.machine("gate", self.folder / f"{number}.json", status=0)
                expected = reader if name == own else ""
                self.assertEqual((self.remote / "compared").read_text(), f"reader={expected}\n")
        logs = [path.read_text() for path in self.remote.glob("vm-runs/*/gate.log")]
        self.assertEqual(sum(f"compared with: {reader}\n" in log for log in logs), 1)
        self.assertEqual(sum("compared with: nothing" in log for log in logs), len(others))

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
