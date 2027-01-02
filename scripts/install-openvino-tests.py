"""Checks the OpenVINO installer without network: version pair, chosen files and failures."""

import contextlib
import hashlib
import io
import os
import runpy
import stat
import tempfile
import threading
import unittest
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any
from unittest.mock import patch

import piper_profile_metadata
from lib.script_tests import with_deadline

MAIN = runpy.run_path(str(Path(__file__).with_name("install-openvino.py")))["main"]
SETTINGS = MAIN.__globals__
RUNTIME = b"runtime"


class InstallOpenvinoTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory(prefix="openvino-tests.")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.wheel = self.root / next(iter(SETTINGS["WHEELS"]))
        self.libraries = self.root / "libraries"
        self.libraries.mkdir()
        (self.libraries / "libonnxruntime.so").write_bytes(RUNTIME)

    # Build a wheel with the given members and pin its identity.
    def install(self, members: list[Any]) -> tuple[Any, Any]:
        with zipfile.ZipFile(self.wheel, "w") as wheel:
            for name in members:
                member = zipfile.ZipInfo(name)
                member.create_system = 3
                member.external_attr = (stat.S_IFREG | 0o644) << 16
                wheel.writestr(member, name.encode())
        data = self.wheel.read_bytes()
        identity = SETTINGS["IdentityWheel"](len(data), hashlib.sha256(data).hexdigest())
        output = io.StringIO()
        with (
            patch.dict(SETTINGS["WHEELS"], {self.wheel.name: identity}),
            patch.dict(SETTINGS, RUNTIME_SHA256=hashlib.sha256(RUNTIME).hexdigest()),
            patch.dict(os.environ, HOME=str(self.root)),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(output),
        ):
            code = MAIN([str(self.wheel), "--libraries", str(self.libraries)])
        return code, output.getvalue()

    def check_nothing_installed(self) -> None:
        self.assertFalse((self.libraries / "openvino").exists())

    def test_installs_only_the_chosen_files(self) -> None:
        code, output = self.install([*SETTINGS["FILES"], "../escape", "onnxruntime_ep_openvino/x"])
        self.assertEqual(code, 0, output)
        installed = {path.name for path in (self.libraries / "openvino").iterdir()}
        self.assertEqual(installed, {Path(name).name for name in SETTINGS["FILES"]})
        # the uninstaller of Daniela finds each one with its sum
        record = (self.root / ".config/blindtext/openvino-files").read_text().splitlines()
        self.assertEqual({Path(line[66:]).name for line in record}, installed)
        for line in record:
            self.assertEqual(hashlib.sha256(Path(line[66:]).read_bytes()).hexdigest(), line[:64])

    # The record is read later from another folder, so its paths are whole.
    def test_a_relative_folder_is_noted_whole(self) -> None:
        with contextlib.chdir(self.root):
            self.libraries = self.libraries.relative_to(self.root)
            code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 0, output)
        record = (self.root / ".config/blindtext/openvino-files").read_text().splitlines()
        self.assertTrue(record)
        self.assertTrue(all(Path(line[66:]).is_file() for line in record))

    # A record that cannot be written leaves nothing published, and the next run installs.
    def test_a_record_that_fails_publishes_nothing(self) -> None:
        with patch.object(Path, "replace", side_effect=OSError("full")):
            code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 1, output)
        self.check_nothing_installed()
        self.assertEqual(list((self.root / ".config/blindtext").iterdir()), [])
        code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 0, output)

    # A record that is a pipe is refused at once.
    @with_deadline(20)
    def test_a_pipe_as_record_does_not_hold_the_installer(self) -> None:
        record = self.root / ".config/blindtext/openvino-files"
        record.parent.mkdir(parents=True)
        os.mkfifo(record)
        code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 1, output)
        self.assertIn("No pude leer el registro", output)
        self.check_nothing_installed()

    # A file with the old name of the copy is not of the installer.
    def test_a_draft_beside_the_record_stays(self) -> None:
        draft = self.root / ".config/blindtext/openvino-files.new"
        draft.parent.mkdir(parents=True)
        draft.write_text("mine")
        code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 0, output)
        self.assertEqual(draft.read_text(), "mine")

    # Two installations in other folders share the record, and none forgets the other.
    def test_two_installations_are_both_noted(self) -> None:
        record = self.root / "shared/files"
        names = [self.root / name for name in ("first", "second")]
        for name in names:
            name.write_text(name.name)
        read, has_read, go_on = (
            piper_profile_metadata.read_record,
            threading.Event(),
            threading.Event(),
        )

        # the first one stops after reading, and waits for the second one to try
        def slow_read(path: Path) -> list[str]:
            lines = read(path)
            if not has_read.is_set():
                has_read.set()
                go_on.wait(0.5)
            return lines

        with (
            patch.object(piper_profile_metadata, "read_record", slow_read),
            ThreadPoolExecutor(2) as both,
        ):
            first = both.submit(piper_profile_metadata.record_files, record, {names[0]: names[0]})
            self.assertTrue(has_read.wait(10))
            second = both.submit(piper_profile_metadata.record_files, record, {names[1]: names[1]})
            first.result(10)
            second.result(10)
        noted = {Path(line[66:]) for line in record.read_text().splitlines()}
        self.assertEqual(noted, set(names))

    def test_rejects_another_runtime_version(self) -> None:
        (self.libraries / "libonnxruntime.so").write_bytes(b"other")
        code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 1)
        self.assertIn("es otra versión", output)
        self.check_nothing_installed()

    # A pipe that nobody writes is refused at once.
    @with_deadline(20)
    def test_a_pipe_does_not_hold_the_installer(self) -> None:
        runtime = self.libraries / "libonnxruntime.so"
        runtime.unlink()
        os.mkfifo(runtime)
        code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 1)
        self.assertIn("otra versión", output)
        self.check_nothing_installed()

    def test_rejects_a_missing_runtime(self) -> None:
        (self.libraries / "libonnxruntime.so").unlink()
        code, output = self.install(SETTINGS["FILES"])
        self.assertEqual(code, 1)
        self.assertIn("Falta ONNX Runtime", output)
        self.check_nothing_installed()

    def test_rejects_an_incomplete_wheel(self) -> None:
        code, output = self.install(SETTINGS["FILES"][:-1])
        self.assertEqual(code, 1)
        self.assertIn(SETTINGS["FILES"][-1], output)
        self.check_nothing_installed()


if __name__ == "__main__":
    unittest.main()
