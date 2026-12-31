"""Copia privada de un archivo regular con tamaño y SHA-256 fijados."""

import hashlib
import os
import stat
from pathlib import Path

BYTES_BLOCK = 1024 * 1024


class ErrorFileVerified(Exception):
    """El archivo no coincide con la identidad esperada."""


def verified_copy(
    origin_state: Path, value_copy: Path, bytes_expected: int, sha_expected: str
) -> None:
    summed_total = hashlib.sha256()
    pending_items = bytes_expected
    options = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    with os.fdopen(os.open(origin_state, options), "rb") as input_entry:
        current_status = os.fstat(input_entry.fileno())
        if not stat.S_ISREG(current_status.st_mode) or current_status.st_size != bytes_expected:
            raise ErrorFileVerified(f"Archivo regular de tamaño inesperado: {origin_state}.")
        with value_copy.open("xb") as output_result:
            while block_segment := input_entry.read(min(BYTES_BLOCK, pending_items + 1)):
                pending_items -= len(block_segment)
                if pending_items < 0:
                    raise ErrorFileVerified(f"Tamaño incorrecto de {origin_state}.")
                summed_total.update(block_segment)
                output_result.write(block_segment)

    if pending_items != 0 or summed_total.hexdigest() != sha_expected:
        raise ErrorFileVerified(f"SHA-256 o tamaño incorrecto de {origin_state}.")


# End of verified_copy.
