#!/usr/bin/env python3
"""Prepara un par ORT de Daniela High para los ensayos de memoria."""

import argparse
import errno
import os
import stat
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from lib.publish_directory import publish_directory

ROOT = Path(__file__).resolve().parent.parent
GRAPHS = ("es_AR-daniela-high.encoder", "es_AR-daniela-high.decoder")
TIMEOUT_COMPILATION = 30
TIMEOUT_CONVERSION = 120


def file_ordinary(file_path: Path) -> bool:
    current_status = file_path.lstat()
    return stat.S_ISREG(current_status.st_mode) and current_status.st_size > 0


# End of file_ordinary.


def compile_sources(assistant_helper: Path, headers: Path) -> None:
    source_object = ROOT / "crates/ffi_onnxruntime/abi/convertir_daniela.c"
    hyperlink = ["-ldl"] if sys.platform == "linux" else []
    # the pinned 1.31.1 header has `1 << 31` in an enumeration and gcc flags it as pedantic; that
    # warning is not from our file, so it is not turned into an error.
    options = [
        "-std=c17",
        "-O2",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-pedantic",
        "-Wno-error=pedantic",
    ]
    subprocess.run(
        ["cc", *options, "-I", headers, source_object, "-o", assistant_helper, *hyperlink],
        check=True,
        timeout=TIMEOUT_COMPILATION,
        stdin=subprocess.DEVNULL,
        stdout=sys.stderr,
    )


# End of compilar.


def transform(assistant_helper: Path, library: Path, data_transmission: Path, couple: Path) -> None:
    call_arguments = []
    for object_graph in GRAPHS:
        input_entry = data_transmission / f"{object_graph}.onnx"
        if not file_ordinary(input_entry):
            raise ValueError(f"Se esperaba un ONNX regular y no vacío en {input_entry}.")
        call_arguments.extend((input_entry, couple / f"{object_graph}.ort"))
    subprocess.run(
        [assistant_helper, library, *call_arguments],
        check=True,
        timeout=TIMEOUT_CONVERSION,
        env={**os.environ, "ORT_DISABLE_TELEMETRY": "1"},
        stdin=subprocess.DEVNULL,
        stdout=sys.stderr,
        umask=0o077,
    )
    models = {couple / f"{object_graph}.ort" for object_graph in GRAPHS}
    if set(couple.iterdir()) != models or not all(map(file_ordinary, models)):
        raise ValueError("La conversión debe producir exactamente los dos archivos ORT.")


# End of convertir.


def prepare(library: Path, headers: Path, voice: Path, destination: Path) -> Path:
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(errno.EEXIST, "Destino existente", destination)
    library = library.resolve(strict=True)
    if not library.is_file():
        raise ValueError(f"Se esperaba la biblioteca ONNX Runtime en {library}.")

    with TemporaryDirectory(prefix=".daniela-ort.", dir=destination.parent) as temporary:
        work = Path(temporary)
        couple = work / "par"
        couple.mkdir(mode=0o700)
        assistant_helper = work / "convertir-daniela"
        compile_sources(assistant_helper, headers.resolve(strict=True))
        transform(assistant_helper, library, voice.resolve(strict=True) / "transmision", couple)
        publish_directory(couple, destination)
    return destination


# End of preparar.


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "library", type=Path, help="Biblioteca nativa de ONNX Runtime 1.31.1.", metavar="biblioteca"
    )
    parser.add_argument(
        "headers",
        type=Path,
        help="Directorio de cabeceras de ONNX Runtime 1.31.1.",
        metavar="cabeceras",
    )
    parser.add_argument(
        "voice",
        type=Path,
        help="Directorio de Daniela High que contiene transmision.",
        metavar="voz",
    )
    parser.add_argument(
        "destination", type=Path, help="Directorio nuevo para el par ORT.", metavar="destino"
    )
    args = parser.parse_args()
    try:
        destination = prepare(args.library, args.headers, args.voice, args.destination.absolute())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"Error al preparar Daniela High en ORT: {error}", file=sys.stderr)
        return 1
    print(destination)
    return 0


# End of main.


if __name__ == "__main__":
    raise SystemExit(main())
