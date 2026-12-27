"""Publicación atómica de un directorio sin reemplazar el destino."""

import ctypes
import errno
import os
import sys
from pathlib import Path


def publish_directory(origin_state: Path, destination: Path) -> None:
    # The kernel decides whether the destination is still free when renaming.
    origin_path = os.fsencode(origin_state)
    path_destination = os.fsencode(destination)
    libc = ctypes.CDLL(None, use_errno=True)
    if sys.platform == "linux" and hasattr(libc, "renameat2"):
        at_fdcwd = -100
        rename_noreplace = 1
        relabel = libc.renameat2
        relabel.argtypes = (
            ctypes.c_int,
            ctypes.c_char_p,
            ctypes.c_int,
            ctypes.c_char_p,
            ctypes.c_uint,
        )
        outcome = relabel(
            at_fdcwd, origin_path, at_fdcwd, path_destination, rename_noreplace
        )
    elif sys.platform == "darwin" and hasattr(libc, "renamex_np"):
        rename_excl = 4
        relabel = libc.renamex_np
        relabel.argtypes = (ctypes.c_char_p, ctypes.c_char_p, ctypes.c_uint)
        outcome = relabel(origin_path, path_destination, rename_excl)
    else:
        raise OSError("Falta el renombrado exclusivo de directorios.")

    if outcome != 0:
        source_code = ctypes.get_errno()
        if source_code == errno.ENOTEMPTY:
            source_code = errno.EEXIST
        raise OSError(source_code, os.strerror(source_code), destination)
# End of publish_directory.


def main() -> int:
    if len(sys.argv) != 3:
        print("Uso: publish_directory.py ORIGEN DESTINO", file=sys.stderr)
        return 2
    origin_state, destination = map(Path, sys.argv[1:])
    try:
        publish_directory(origin_state, destination)
    except FileExistsError:
        print(f"Error: ya existe el destino {destination}.", file=sys.stderr)
        return 1
    except OSError as error:
        print(f"Error al publicar Daniela High: {error}.", file=sys.stderr)
        return 1
    return 0
# End of main.


if __name__ == "__main__":
    raise SystemExit(main())
