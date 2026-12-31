"""Pruebas sin red de la preparación de Daniela con ONNX y un divisor de prueba."""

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
DIVISOR = """
import os
import struct
import sys
import time
from pathlib import Path

import onnx
from onnx import TensorProto, helper


def valor(nombre, tipo, forma):
    return helper.make_tensor_value_info(nombre, tipo, forma)


def main():
    modo = os.environ["MODO_DIVISOR_DANIELA"]
    if modo == "agotado":
        time.sleep(10)
    if modo == "estado":
        return 7

    modelo = Path(sys.argv[1])
    onnx.checker.check_model(modelo)
    carpeta = modelo.parent
    encoder = modelo.with_suffix(".encoder.onnx")
    decoder = modelo.with_suffix(".decoder.onnx")
    flotante = TensorProto.FLOAT
    forma = [1, 1, 1]
    inputs = [
        valor("input", TensorProto.INT64, [1, 1]),
        valor("input_lengths", TensorProto.INT64, [1]),
        valor("scales", flotante, [3]),
    ]
    constante = helper.make_tensor("muestra", flotante, forma, [1.0])
    nodo = helper.make_node("Constant", [], ["z"], value=constante)
    enc = helper.make_graph([nodo], "codificador", inputs, [valor("z", flotante, forma)])
    onnx.save(helper.make_model(enc), encoder)
    if modo == "incompleto":
        return 0
    if modo == "concurrencia":
        (carpeta.parent.parent / "transmision").mkdir()
    if modo == "enlace":
        decoder.symlink_to(encoder)
        return 0
    if modo == "corrupto":
        decoder.write_bytes(b"grafo incompleto")
        return 0

    tipo = TensorProto.DOUBLE if modo == "latente" else flotante
    peso = helper.make_tensor("peso", flotante, forma, struct.pack("<f", 1.0), raw=True)
    operacion = "Add" if modo == "externo" else "Identity"
    tensores = ["z", "peso"] if modo == "externo" else ["z"]
    iniciales = [peso] if modo == "externo" else []
    nodo = helper.make_node(operacion, tensores, ["output"])
    dec = helper.make_graph(
        [nodo],
        "decodificador",
        [valor("z", tipo, forma)],
        [valor("output", tipo, forma)],
        initializer=iniciales,
    )
    onnx.save(
        helper.make_model(dec),
        decoder,
        save_as_external_data=modo == "externo",
        location="datos.bin",
        size_threshold=0,
    )
    if modo == "externo":
        (carpeta / "datos.bin").unlink()
    return 0
"""


class TestsSplitDaniela(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory(prefix="pruebas-partir-daniela.")
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        self.data = root / "datos con espacios"
        self.voice = self.data / "blindtext" / "voces" / SETTINGS["SPEECH"]
        self.voice.mkdir(parents=True)
        self.destination = self.voice / "transmision"
        self.splitter = root / "divisor con espacios.py"
        self.splitter.write_text(DIVISOR, encoding="utf-8")
        self.model = self.voice / SETTINGS["MODEL"]
        self.configuration = self.model.with_suffix(".onnx.json")
        self.configuration.write_text('{"voz":"daniela"}', encoding="utf-8")

        input_entry = helper.make_tensor_value_info("entrada", TensorProto.FLOAT, [1])
        output_result = helper.make_tensor_value_info("salida", TensorProto.FLOAT, [1])
        node = helper.make_node("Identity", ["entrada"], ["salida"])
        object_graph = helper.make_graph([node], "modelo de prueba", [input_entry], [output_result])
        onnx.save(helper.make_model(object_graph), self.model)
        self.original = self.model.read_bytes()
        self.settings = {
            "BYTES_DIVISOR": self.splitter.stat().st_size,
            "SHA_DIVISOR": hashlib.sha256(self.splitter.read_bytes()).hexdigest(),
            "BYTES_MODEL": len(self.original),
            "SHA_MODEL": hashlib.sha256(self.original).hexdigest(),
        }

    # End of setUp.

    def execute(self, operation_mode: str = "correcto", **changes: object) -> tuple[Any, Any]:
        settings = dict(self.settings, **changes)
        # a name that the program does not have would change nothing
        self.assertLessEqual(settings.keys(), SETTINGS.keys())
        variables = {
            "XDG_DATA_HOME": str(self.data),
            "MODO_DIVISOR_DANIELA": operation_mode,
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

    # End of ejecutar.

    def wait_failure(
        self, diagnostics: str, operation_mode: str = "correcto", **changes: object
    ) -> None:
        outcome, output_result = self.execute(operation_mode, **changes)
        self.assertEqual(outcome, 1, output_result)
        self.assertIn(diagnostics, output_result)

    def test_publishes_the_two_graphs_and_preserves_a_installation_previous(self) -> None:
        outcome, output_result = self.execute()
        self.assertEqual(outcome, 0, output_result)
        files = {file_path.name: file_path.read_bytes() for file_path in self.destination.iterdir()}
        self.assertEqual(set(files), {SETTINGS["ENCODER"], SETTINGS["DECODER"]})
        self.wait_failure("ya existe", operation_mode="estado")
        self.assertEqual(
            {file_path.name: file_path.read_bytes() for file_path in self.destination.iterdir()},
            files,
        )
        self.assertEqual(self.model.read_bytes(), self.original)

    def test_rejects_the_divisor_altered_before_of_execute(self) -> None:
        self.wait_failure(
            "SHA-256 o tamaño incorrecto", operation_mode="estado", SHA_DIVISOR="0" * 64
        )
        self.assertFalse(self.destination.exists())

    def test_rejects_model_altered_without_change_it(self) -> None:
        changed = self.original[:-1] + bytes([self.original[-1] ^ 1])
        self.model.write_bytes(changed)
        self.wait_failure("SHA-256 o tamaño incorrecto", operation_mode="estado")
        self.assertEqual(self.model.read_bytes(), changed)
        self.assertFalse(self.destination.exists())

    def test_rejects_outputs_incomplete_or_invalid(self) -> None:
        cases = {
            "incompleto": "debe generar los dos ONNX",
            "enlace": "Archivo ONNX inválido",
            "corrupto": "Grafo ONNX inválido",
            "latente": "El tensor z debe ser compatible",
            "externo": "contiene datos externos",
        }
        for operation_mode, diagnostics in cases.items():
            with self.subTest(operation_mode=operation_mode):
                self.wait_failure(diagnostics, operation_mode=operation_mode)
                self.assertFalse(self.destination.exists())
                self.assertEqual(self.model.read_bytes(), self.original)

    # End of test_rejects_outputs_incomplete_or_invalid.

    def test_propagates_the_state_of_divisor(self) -> None:
        self.wait_failure("falló con estado 7", operation_mode="estado")
        self.assertFalse(self.destination.exists())

    def test_exhausts_the_time_of_divisor(self) -> None:
        self.wait_failure("superó el plazo", operation_mode="agotado", TIMEOUT_SECONDS=0.5)
        self.assertFalse(self.destination.exists())

    def test_preserves_the_directory_created_during_the_division(self) -> None:
        self.wait_failure("ya existe", operation_mode="concurrencia")
        self.assertEqual(list(self.destination.iterdir()), [])
        self.assertEqual(self.model.read_bytes(), self.original)


if __name__ == "__main__":
    unittest.main()
