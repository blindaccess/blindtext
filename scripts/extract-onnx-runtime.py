#!/usr/bin/env python3
"""Prepara las bibliotecas nativas fijadas de ONNX Runtime para Debian 13."""

import argparse
import sys
import zipfile
from collections.abc import Sequence
from pathlib import Path

from lib.pinned_wheel import ErrorWheel, IdentityWheel, prepare_wheel
from lib.verified_copy import ErrorFileVerified

VERSION = "1.31.1"
WHEELS = {
    f"onnxruntime-{VERSION}-cp313-cp313-manylinux_2_28_aarch64.whl": IdentityWheel(
        21420628, "dcaedc50333876f3829ab966b242147f0e548229e29c36fe44622ecf748c25ee"
    ),
    f"onnxruntime-{VERSION}-cp313-cp313-manylinux_2_28_x86_64.whl": IdentityWheel(
        23760717, "74a6a52994616c4d18b33db1e13c226333a70a6ba07480a5cab9c2a50dff1430"
    ),
}
FILES = (
    f"onnxruntime/capi/libonnxruntime.so.{VERSION}",
    "onnxruntime/capi/libonnxruntime_providers_shared.so",
    "onnxruntime/LICENSE",
    "onnxruntime/ThirdPartyNotices.txt",
    "onnxruntime/Privacy.md",
)


def prepare(origin_state: Path, destination: Path) -> None:
    prepare_wheel(origin_state, destination, WHEELS, FILES)


def main(call_arguments: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=f"Extrae las bibliotecas de ONNX Runtime {VERSION} para Debian 13."
    )
    parser.add_argument("wheel", type=Path, help="Ruta a la rueda oficial fijada.", metavar="rueda")
    parser.add_argument(
        "destination",
        type=Path,
        help="Directorio nuevo bajo un padre existente.",
        metavar="destino",
    )
    args = parser.parse_args(call_arguments)
    try:
        prepare(args.wheel, args.destination)
    except FileExistsError as error:
        print(f"Error: ya existe el destino {error.filename}.", file=sys.stderr)
        return 1
    except zipfile.BadZipFile:
        print(f"Error: la rueda no es un ZIP íntegro: {args.wheel}.", file=sys.stderr)
        return 1
    except (ErrorWheel, ErrorFileVerified, OSError) as error:
        print(f"Error: {error}", file=sys.stderr)
        return 1
    print(f"ONNX Runtime {VERSION} preparado en {args.destination}.")
    return 0


# End of main.


if __name__ == "__main__":
    raise SystemExit(main())
