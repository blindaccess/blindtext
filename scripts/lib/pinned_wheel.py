"""Extraction of chosen files from an official wheel with a pinned size and SHA-256."""

import errno
import shutil
import stat
import tempfile
import zipfile
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import NamedTuple

from lib.publish_directory import publish_directory
from lib.verified_copy import verified_copy


class IdentityWheel(NamedTuple):
    """Published size and SHA-256 of an official wheel."""

    amount_bytes: int
    sha256: str


class ErrorWheel(Exception):
    """The wheel is not pinned or lacks a required file."""


# Copy the chosen members and ignore the paths and permissions of the ZIP.
def extract_files(wheel_copy: Path, output: Path, files: Sequence[str]) -> None:
    with zipfile.ZipFile(wheel_copy) as wheel:
        members = wheel.infolist()
        by_name = {member.orig_filename: member for member in members}
        if len(by_name) != len(members):
            raise ErrorWheel("La rueda tiene nombres de archivo duplicados.")
        for name in files:
            member = by_name.get(name)
            if member is None or not stat.S_ISREG(member.external_attr >> 16):
                raise ErrorWheel(f"Falta el archivo regular {name} en la rueda.")
            with wheel.open(member) as source, (output / Path(name).name).open("xb") as target:
                shutil.copyfileobj(source, target)


# Verify a private copy of the wheel and publish its files in one step.
def prepare_wheel(
    wheel: Path,
    destination: Path,
    pinned: Mapping[str, IdentityWheel],
    files: Sequence[str],
) -> None:
    identity = pinned.get(wheel.name)
    if identity is None:
        raise ErrorWheel(f"Rueda no fijada para Debian 13: {wheel.name}.")
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(errno.EEXIST, "Destino existente", destination)
    with tempfile.TemporaryDirectory(prefix=".onnx-runtime.", dir=destination.parent) as folder:
        work = Path(folder)
        wheel_copy = work / wheel.name
        verified_copy(wheel, wheel_copy, identity.amount_bytes, identity.sha256)
        output = work / "bibliotecas"
        output.mkdir(mode=0o700)
        extract_files(wheel_copy, output, files)
        publish_directory(output, destination)
