"""Tests, without network, how it prepares and what it guarantees when it publishes."""

import contextlib
import hashlib
import io
import os
import runpy
import stat
import tempfile
import unittest
import warnings
import zipfile
from concurrent.futures import ThreadPoolExecutor
from contextlib import AbstractContextManager
from pathlib import Path
from threading import Barrier
from typing import Any
from unittest.mock import patch

from lib.script_tests import with_deadline

FILE = Path(__file__).with_name("extract-onnx-runtime.py")
INPUT = runpy.run_path(str(FILE))["main"]
SETTINGS = INPUT.__globals__
WHEEL_CODE = SETTINGS["prepare_wheel"].__globals__
MEMBERS = [
    "onnxruntime/capi/libonnxruntime.so.1.31.1",
    "onnxruntime/capi/libonnxruntime_providers_shared.so",
    "onnxruntime/LICENSE",
    "onnxruntime/ThirdPartyNotices.txt",
    "onnxruntime/Privacy.md",
]


class TestsExtractOnnxRuntime(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory(prefix="tests-onnx-runtime.")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.wheel = self.root / next(iter(SETTINGS["WHEELS"]))
        self.destination = self.root / "runtime with spaces"

    def create_wheel(self, participants: list[str]) -> None:
        with zipfile.ZipFile(self.wheel, "w", zipfile.ZIP_DEFLATED) as zip_wheel:
            for object_name in participants:
                # A Unix wheel marks the files it carries as regular.
                member = zipfile.ZipInfo(object_name)
                member.create_system = 3
                member.external_attr = (stat.S_IFREG | 0o644) << 16
                member.compress_type = zipfile.ZIP_DEFLATED
                zip_wheel.writestr(member, object_name.encode())

    def set_wheel(self) -> AbstractContextManager[Any]:
        data = self.wheel.read_bytes()
        identity = SETTINGS["IdentityWheel"](len(data), hashlib.sha256(data).hexdigest())
        return patch.dict(SETTINGS["WHEELS"], {self.wheel.name: identity})

    def execute(self) -> tuple[Any, Any]:
        output_result = io.StringIO()
        with contextlib.redirect_stdout(output_result), contextlib.redirect_stderr(output_result):
            source_code = INPUT([str(self.wheel), str(self.destination)])
        self.assertFalse(list(self.root.glob(".onnx-runtime.*")))
        return source_code, output_result.getvalue()

    def check_failure(self, correspondence: str) -> None:
        source_code, output_result = self.execute()
        self.assertEqual(source_code, 1, output_result)
        self.assertIn(correspondence, output_result)
        self.assertFalse(os.path.lexists(self.destination))

    def check_files(self) -> None:
        self.assertEqual(
            {file_path.name: file_path.read_bytes() for file_path in self.destination.iterdir()},
            {Path(object_name).name: object_name.encode() for object_name in MEMBERS},
        )

    def test_publishes_only_files_fixed(self) -> None:
        self.create_wheel([*MEMBERS, "../../escape", "onnxruntime/capi/otro.so"])
        with self.set_wheel():
            source_code, output_result = self.execute()
        self.assertEqual(source_code, 0, output_result)
        self.assertEqual(
            {file_path.name for file_path in self.root.iterdir()},
            {self.wheel.name, self.destination.name},
        )
        self.check_files()

    def test_rejects_name_outside_of_set(self) -> None:
        self.wheel = self.root / "rueda-desconocida.whl"
        self.check_failure("Rueda no fijada")

    def test_rejects_sha_incorrect_of_same_size(self) -> None:
        self.create_wheel(MEMBERS)
        with self.set_wheel():
            data = self.wheel.read_bytes()
            self.wheel.write_bytes(bytes([data[0] ^ 1]) + data[1:])
            self.check_failure("SHA-256 o tamaño incorrecto")

    def test_rejects_size_incorrect(self) -> None:
        self.wheel.write_bytes(b"truncado")
        self.check_failure("tamaño inesperado")

    @with_deadline(20)
    def test_rejects_fifo_without_block(self) -> None:
        os.mkfifo(self.wheel)
        self.check_failure("Archivo regular")

    def test_rejects_file_that_no_is_zip(self) -> None:
        self.wheel.write_bytes(b"sin contenido ZIP")
        with self.set_wheel():
            self.check_failure("la rueda no es un ZIP íntegro")

    def test_rejects_member_missing(self) -> None:
        self.create_wheel(MEMBERS[:-1])
        with self.set_wheel():
            self.check_failure(MEMBERS[-1])

    def test_rejects_member_duplicate(self) -> None:
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            self.create_wheel([*MEMBERS, MEMBERS[0]])
        with self.set_wheel():
            self.check_failure("nombres de archivo duplicados")

    def test_preserves_destination_existing(self) -> None:
        self.create_wheel(MEMBERS)
        self.destination.mkdir()
        indicator = self.destination / "previo"
        indicator.write_text("conservar", encoding="utf-8")
        with self.set_wheel():
            source_code, output_result = self.execute()
        self.assertEqual(source_code, 1, output_result)
        self.assertIn("ya existe el destino", output_result)
        self.assertEqual(list(self.destination.iterdir()), [indicator])
        self.assertEqual(indicator.read_text(encoding="utf-8"), "conservar")

    @with_deadline(40)
    def test_only_a_publication_concurrent(self) -> None:
        self.create_wheel(MEMBERS)
        barrier = Barrier(2, timeout=5)
        publish_value = WHEEL_CODE["publish_directory"]

        def publish_to_the_time(origin_state: Path, destination: Path) -> None:
            barrier.wait()
            publish_value(origin_state, destination)

        with (
            self.set_wheel(),
            patch.dict(WHEEL_CODE, publish_directory=publish_to_the_time),
            ThreadPoolExecutor(max_workers=2) as threads,
        ):
            forthcoming_items = [
                threads.submit(SETTINGS["prepare"], self.wheel, self.destination) for _ in range(2)
            ]
            faults = [forthcoming.exception(timeout=10) for forthcoming in forthcoming_items]

        self.assertEqual(faults.count(None), 1, faults)
        self.assertIsInstance(next(error for error in faults if error is not None), FileExistsError)
        self.assertFalse(list(self.root.glob(".onnx-runtime.*")))
        self.check_files()

    # End of test_only_a_publication_concurrent.


if __name__ == "__main__":
    unittest.main()
