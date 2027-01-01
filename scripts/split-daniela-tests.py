"""Tests, without network, how Daniela is prepared, with ONNX and a test splitter."""

import contextlib
import hashlib
import io
import os
import runpy
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

import onnx
from onnx import TensorProto, helper

FILE = Path(__file__).with_name("split-daniela.py")
INPUT = runpy.run_path(str(FILE))["main"]
SETTINGS = INPUT.__globals__

# The stand-in produces real ONNX graphs in a separate process.
SPLITTER = """
import os
import struct
import sys
import time
from pathlib import Path

import onnx
from onnx import TensorProto, helper


def value(name, kind, shape):
    return helper.make_tensor_value_info(name, kind, shape)


def main():
    mode = os.environ["MODE_SPLITTER_DANIELA"]
    if mode == "timed_out":
        time.sleep(10)
    if mode == "status":
        return 7

    model = Path(sys.argv[1])
    onnx.checker.check_model(model)
    folder = model.parent
    encoder = model.with_suffix(".encoder.onnx")
    decoder = model.with_suffix(".decoder.onnx")
    floating = TensorProto.FLOAT
    shape = [1, 1, 1]
    inputs = [
        value("input", TensorProto.INT64, [1, 1]),
        value("input_lengths", TensorProto.INT64, [1]),
        value("scales", floating, [3]),
    ]
    constant = helper.make_tensor("sample", floating, shape, [1.0])
    node = helper.make_node("Constant", [], ["z"], value=constant)
    enc = helper.make_graph([node], "encoder", inputs, [value("z", floating, shape)])
    onnx.save(helper.make_model(enc), encoder)
    if mode == "incomplete":
        return 0
    if mode == "concurrency":
        (folder.parent.parent / "transmision").mkdir()
    if mode == "link":
        decoder.symlink_to(encoder)
        return 0
    if mode == "corrupt":
        decoder.write_bytes(b"incomplete graph")
        return 0

    kind = TensorProto.DOUBLE if mode == "latent" else floating
    weight = helper.make_tensor("weight", floating, shape, struct.pack("<f", 1.0), raw=True)
    operation = "Add" if mode == "external" else "Identity"
    tensors = ["z", "weight"] if mode == "external" else ["z"]
    initial = [weight] if mode == "external" else []
    node = helper.make_node(operation, tensors, ["output"])
    dec = helper.make_graph(
        [node],
        "decoder",
        [value("z", kind, shape)],
        [value("output", kind, shape)],
        initializer=initial,
    )
    onnx.save(
        helper.make_model(dec),
        decoder,
        save_as_external_data=mode == "external",
        location="data.bin",
        size_threshold=0,
    )
    if mode == "external":
        (folder / "data.bin").unlink()
    return 0
"""


class TestsSplitDaniela(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory(prefix="tests-split-daniela.")
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        self.data = root / "data with spaces"
        self.voice = self.data / "blindtext" / "voces" / SETTINGS["SPEECH"]
        self.voice.mkdir(parents=True)
        self.destination = self.voice / "transmision"
        self.splitter = root / "splitter with spaces.py"
        self.splitter.write_text(SPLITTER, encoding="utf-8")
        self.model = self.voice / SETTINGS["MODEL"]
        self.configuration = self.model.with_suffix(".onnx.json")
        self.configuration.write_text('{"voz":"daniela"}', encoding="utf-8")

        input_entry = helper.make_tensor_value_info("input", TensorProto.FLOAT, [1])
        output_result = helper.make_tensor_value_info("output", TensorProto.FLOAT, [1])
        node = helper.make_node("Identity", ["input"], ["output"])
        object_graph = helper.make_graph([node], "test model", [input_entry], [output_result])
        onnx.save(helper.make_model(object_graph), self.model)
        self.original = self.model.read_bytes()
        self.settings = {
            "BYTES_SPLITTER": self.splitter.stat().st_size,
            "SHA_SPLITTER": hashlib.sha256(self.splitter.read_bytes()).hexdigest(),
            "BYTES_MODEL": len(self.original),
            "SHA_MODEL": hashlib.sha256(self.original).hexdigest(),
        }

    # End of setUp.

    def execute(self, operation_mode: str = "correct", **changes: object) -> tuple[Any, Any]:
        settings = dict(self.settings, **changes)
        # a name that the program does not have would change nothing
        self.assertLessEqual(settings.keys(), SETTINGS.keys())
        variables = {
            "XDG_DATA_HOME": str(self.data),
            "MODE_SPLITTER_DANIELA": operation_mode,
        }
        output_result = io.StringIO()
        with (
            patch.dict(SETTINGS, settings),
            patch.dict(os.environ, variables),
            contextlib.redirect_stderr(output_result),
            contextlib.redirect_stdout(output_result),
        ):
            outcome = INPUT([str(self.splitter)])
        self.assertEqual(list(self.voice.glob(".transmision.*")), [])
        self.assertEqual(self.configuration.read_text(encoding="utf-8"), '{"voz":"daniela"}')
        return outcome, output_result.getvalue()

    # End of execute.

    def wait_failure(
        self, diagnostics: str, operation_mode: str = "correct", **changes: object
    ) -> None:
        outcome, output_result = self.execute(operation_mode, **changes)
        self.assertEqual(outcome, 1, output_result)
        self.assertIn(diagnostics, output_result)

    def test_publishes_the_two_graphs_and_preserves_a_installation_previous(self) -> None:
        outcome, output_result = self.execute()
        self.assertEqual(outcome, 0, output_result)
        files = {file_path.name: file_path.read_bytes() for file_path in self.destination.iterdir()}
        self.assertEqual(set(files), {SETTINGS["ENCODER"], SETTINGS["DECODER"]})
        self.wait_failure("ya existe", operation_mode="status")
        self.assertEqual(
            {file_path.name: file_path.read_bytes() for file_path in self.destination.iterdir()},
            files,
        )
        self.assertEqual(self.model.read_bytes(), self.original)

    def test_rejects_the_splitter_altered_before_of_execute(self) -> None:
        self.wait_failure(
            "SHA-256 o tamaño incorrecto", operation_mode="status", SHA_SPLITTER="0" * 64
        )
        self.assertFalse(self.destination.exists())

    def test_rejects_model_altered_without_change_it(self) -> None:
        changed = self.original[:-1] + bytes([self.original[-1] ^ 1])
        self.model.write_bytes(changed)
        self.wait_failure("SHA-256 o tamaño incorrecto", operation_mode="status")
        self.assertEqual(self.model.read_bytes(), changed)
        self.assertFalse(self.destination.exists())

    def test_rejects_outputs_incomplete_or_invalid(self) -> None:
        cases = {
            "incomplete": "debe generar los dos ONNX",
            "link": "Archivo ONNX inválido",
            "corrupt": "Grafo ONNX inválido",
            "latent": "El tensor z debe ser compatible",
            "external": "contiene datos externos",
        }
        for operation_mode, diagnostics in cases.items():
            with self.subTest(operation_mode=operation_mode):
                self.wait_failure(diagnostics, operation_mode=operation_mode)
                self.assertFalse(self.destination.exists())
                self.assertEqual(self.model.read_bytes(), self.original)

    # End of test_rejects_outputs_incomplete_or_invalid.

    def test_propagates_the_state_of_splitter(self) -> None:
        self.wait_failure("falló con estado 7", operation_mode="status")
        self.assertFalse(self.destination.exists())

    def test_exhausts_the_time_of_splitter(self) -> None:
        self.wait_failure("superó el plazo", operation_mode="timed_out", TIMEOUT_SECONDS=0.5)
        self.assertFalse(self.destination.exists())

    def test_preserves_the_directory_created_during_the_division(self) -> None:
        self.wait_failure("ya existe", operation_mode="concurrency")
        self.assertEqual(list(self.destination.iterdir()), [])
        self.assertEqual(self.model.read_bytes(), self.original)


if __name__ == "__main__":
    unittest.main()
