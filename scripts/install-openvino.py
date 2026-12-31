#!/usr/bin/env python3
"""Instala el complemento de OpenVINO fijado para el ONNX Runtime que usa Daniela."""

import argparse
import hashlib
import os
import shutil
import stat
import sys
import zipfile
from collections.abc import Sequence
from pathlib import Path

from lib.pinned_wheel import ErrorWheel, IdentityWheel, prepare_wheel
from lib.verified_copy import ErrorFileVerified
from piper_profile_metadata import record_files

RECORD = Path(".config/blindtext/openvino-files")
VERSION = "1.9.0"
RUNTIME_VERSION = "1.31.1"
# SHA-256 of the ONNX Runtime library that was tested with this plugin.
RUNTIME_BYTES = 29352200
RUNTIME_SHA256 = "fc44112fbe06d7d689c57e11d3862031f64711007e4ee020f8eed5185fd2c1d3"
WHEELS = {
    f"onnxruntime_ep_openvino-{VERSION}-py3-none-manylinux_2_28_x86_64.whl": IdentityWheel(
        53313683, "dc354a128868312a98bce8adf2540b8eb4c40190f307d55f2227d8979b28bc40"
    ),
}
FILES = tuple(
    f"onnxruntime_ep_openvino/{name}"
    for name in (
        "cache.json",
        "libhwloc.so.15",
        "libonnxruntime_providers_openvino_plugin.so",
        "libopenvino.so.2651",
        "libopenvino_auto_batch_plugin.so",
        "libopenvino_auto_plugin.so",
        "libopenvino_hetero_plugin.so",
        "libopenvino_intel_cpu_plugin.so",
        "libopenvino_intel_gpu_plugin.so",
        "libopenvino_intel_npu_plugin.so",
        "libopenvino_ir_frontend.so.2651",
        "libopenvino_onnx_frontend.so.2651",
        "libtbb.so.12",
        "libtbbbind_2_5.so.3",
        "libtbbmalloc.so.2",
        "libtbbmalloc_proxy.so.2",
        "third-party-programs.txt",
    )
)


class ErrorPair(Exception):
    """The installed ONNX Runtime is not the one tested with the plugin."""


# Reject a plugin whose pair with the installed ONNX Runtime was not tested.
def check_pair(libraries: Path) -> None:
    runtime = libraries / "libonnxruntime.so"
    # Neither a pipe nor a file that never ends can hold the installer.
    try:
        descriptor = os.open(runtime, os.O_RDONLY | os.O_NONBLOCK)
    except FileNotFoundError:
        raise ErrorPair(f"Falta ONNX Runtime {RUNTIME_VERSION} en {runtime}.") from None
    with os.fdopen(descriptor, "rb") as library:
        is_file = stat.S_ISREG(os.fstat(library.fileno()).st_mode)
        data = library.read(RUNTIME_BYTES + 1) if is_file else b""
    if hashlib.sha256(data).hexdigest() != RUNTIME_SHA256:
        raise ErrorPair(
            f"El complemento {VERSION} solo está probado con ONNX Runtime {RUNTIME_VERSION}, "
            f"y {runtime} es otra versión."
        )


def main(call_arguments: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=(
            f"Instala el complemento de OpenVINO {VERSION} para ONNX Runtime {RUNTIME_VERSION}."
        )
    )
    parser.add_argument("wheel", type=Path, help="Ruta a la rueda oficial fijada.", metavar="rueda")
    parser.add_argument(
        "--libraries",
        # the record is read from any folder
        type=lambda text: Path(text).absolute(),
        default=Path.home() / ".local/lib/blindtext",
        help="Carpeta de bibliotecas de BlindText.",
        metavar="CARPETA",
    )
    args = parser.parse_args(call_arguments)
    destination = args.libraries / "openvino"
    try:
        check_pair(args.libraries)
        prepare_wheel(args.wheel, destination, WHEELS, FILES)
        # the uninstaller of Daniela only takes away what is noted
        installed = [destination / Path(name).name for name in FILES]
        try:
            record_files(Path.home() / RECORD, {path: path for path in installed})
        except BaseException:
            # without its record nobody could remove the plugin, nor install it again
            shutil.rmtree(destination)
            raise
    except FileExistsError as error:
        print(f"Error: ya existe el destino {error.filename}.", file=sys.stderr)
        return 1
    except zipfile.BadZipFile:
        print(f"Error: la rueda no es un ZIP íntegro: {args.wheel}.", file=sys.stderr)
        return 1
    except (ErrorPair, ErrorWheel, ErrorFileVerified, OSError, ValueError) as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1
    print(f"OpenVINO {VERSION} instalado en {destination}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
