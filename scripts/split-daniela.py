#!/usr/bin/env python3
"""Prepares the encoder and the decoder of Daniela High for streaming."""

from __future__ import annotations

import argparse
import errno
import os
import stat
import subprocess
import sys
import tempfile
from collections.abc import Iterable, Sequence
from pathlib import Path
from typing import TYPE_CHECKING

from lib.publish_directory import publish_directory
from lib.verified_copy import ErrorFileVerified, verified_copy

if TYPE_CHECKING:
    import onnx
    from google.protobuf.message import Message


SPEECH = "es_AR-daniela-high"
MODEL = f"{SPEECH}.onnx"
ENCODER = f"{SPEECH}.encoder.onnx"
DECODER = f"{SPEECH}.decoder.onnx"
BYTES_MODEL = 114199011
SHA_MODEL = "7ceb1fc0dab349418c5b54a639ae9ee595212d7c9ea422220d8419163d5cc985"
BYTES_SPLITTER = 3821
SHA_SPLITTER = "dce790cc8d892b7fee61d5b291f3cb2fe656a0d9edd54a67d80a15c30f7562dd"
VERSION_ONNX = "1.23.2"
TIMEOUT_SECONDS = 120
OUTPUT_CEILING = 128 * 1024 * 1024

# The upstream input may return 1 without passing it to the process state.
LAUNCHER = """
import resource
import runpy
import sys

tope = int(sys.argv[1])
splitter = sys.argv[2]
sys.argv = [splitter, *sys.argv[3:]]
resource.setrlimit(resource.RLIMIT_FSIZE, (tope, tope))
raise SystemExit(runpy.run_path(splitter)["main"]())
"""


class ErrorPreparation(Exception):
    """The pair of models is not ready to be published."""


def directory_speech() -> Path:
    data = Path(os.environ.get("XDG_DATA_HOME", ""))
    if not data.is_absolute():
        data = Path.home() / ".local" / "share"
    return data / "blindtext" / "voces" / SPEECH


def execute_splitter(splitter: Path, model: Path) -> None:
    reader_command = [
        sys.executable,
        "-IB",
        "-c",
        LAUNCHER,
        str(OUTPUT_CEILING),
        str(splitter),
        str(model),
    ]
    try:
        subprocess.run(
            reader_command,
            cwd=model.parent,
            stdin=subprocess.DEVNULL,
            timeout=TIMEOUT_SECONDS,
            check=True,
        )
    except subprocess.TimeoutExpired as error:
        raise ErrorPreparation(
            f"El divisor superó el plazo de {TIMEOUT_SECONDS} segundos."
        ) from error
    except subprocess.CalledProcessError as error:
        raise ErrorPreparation(f"El divisor falló con estado {error.returncode}.") from error


# End of execute_splitter.


def has_data_external(correspondence: Message, type_tensor: type[onnx.TensorProto]) -> bool:
    if isinstance(correspondence, type_tensor):
        return correspondence.data_location == type_tensor.EXTERNAL or bool(
            correspondence.external_data
        )

    for data_field, input_value in correspondence.ListFields():
        if data_field.message_type is None:
            continue
        children = input_value if data_field.is_repeated else (input_value,)
        if any(has_data_external(child, type_tensor) for child in children):
            return True
    return False


# End of has_data_external.


def load_model_validated(file_path: Path) -> onnx.ModelProto:
    import onnx
    from google.protobuf.message import DecodeError

    current_status = file_path.lstat()
    if not stat.S_ISREG(current_status.st_mode) or not 0 < current_status.st_size <= OUTPUT_CEILING:
        raise ErrorPreparation(f"Archivo ONNX inválido o fuera del límite: {file_path.name}.")

    try:
        model = onnx.load(file_path, load_external_data=False)
        if has_data_external(model, onnx.TensorProto):
            raise ErrorPreparation(f"{file_path.name} contiene datos externos.")
        onnx.checker.check_model(model, full_check=True)
    except (DecodeError, onnx.checker.ValidationError) as error:
        raise ErrorPreparation(f"Grafo ONNX inválido en {file_path.name}: {error}") from error
    return model


# End of load_model_validated.


def names_tensors(tensors: Iterable[onnx.ValueInfoProto]) -> list[str]:
    return [tensor.name for tensor in tensors]


def validate_pair(folder: Path) -> None:
    from onnx import TensorProto

    names = {file_path.name for file_path in folder.iterdir()}
    if names != {ENCODER, DECODER}:
        raise ErrorPreparation("El divisor debe generar los dos ONNX y solo esos archivos.")

    serializer = load_model_validated(folder / ENCODER).graph
    message_decoder = load_model_validated(folder / DECODER).graph
    if (
        names_tensors(serializer.input) != ["input", "input_lengths", "scales"]
        or names_tensors(serializer.output) != ["z"]
        or names_tensors(message_decoder.input) != ["z"]
        or names_tensors(message_decoder.output) != ["output"]
    ):
        raise ErrorPreparation("Los dos grafos no tienen las entradas y salidas de Daniela.")
    latent = serializer.output[0].type
    if (
        latent != message_decoder.input[0].type
        or latent.tensor_type.elem_type != TensorProto.FLOAT
        or len(latent.tensor_type.shape.dim) != 3
    ):
        raise ErrorPreparation("El tensor z debe ser compatible y tener tres dimensiones float32.")


# End of validate_pair.


def prepare(splitter: Path, folder: Path) -> Path:
    destination = folder / "transmision"
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(errno.EEXIST, "Destino existente", destination)

    with tempfile.TemporaryDirectory(prefix=".transmision.", dir=folder) as temporary:
        work = Path(temporary)
        splitter_copied = work / "split_voice_for_streaming.py"
        verified_copy(splitter, splitter_copied, BYTES_SPLITTER, SHA_SPLITTER)

        output_result = work / "modelos"
        output_result.mkdir(mode=0o700)
        model_copied = output_result / MODEL
        verified_copy(folder / MODEL, model_copied, BYTES_MODEL, SHA_MODEL)
        execute_splitter(splitter_copied, model_copied)
        model_copied.unlink()
        validate_pair(output_result)
        publish_directory(output_result, destination)
    return destination


# End of preparar.


def main(call_arguments: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Prepara los dos modelos de transmisión de Daniela High."
    )
    parser.add_argument(
        "splitter", metavar="divisor", type=Path, help="Ruta al archivo fijado de Piper."
    )
    args = parser.parse_args(call_arguments)
    try:
        import onnx
    except ImportError:
        print(f"Error: usá un entorno de Python con onnx=={VERSION_ONNX}.", file=sys.stderr)
        return 1
    if onnx.__version__ != VERSION_ONNX:
        print(f"Error: se requiere onnx=={VERSION_ONNX}.", file=sys.stderr)
        return 1

    folder = directory_speech()
    try:
        destination = prepare(args.splitter, folder)
    except FileExistsError as error:
        print(f"Error: ya existe el destino {error.filename}.", file=sys.stderr)
        return 1
    except (ErrorPreparation, ErrorFileVerified, OSError) as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1
    print(f"Modelos de transmisión de Daniela High instalados en {destination}.")
    return 0


# End of main.


if __name__ == "__main__":
    raise SystemExit(main())
