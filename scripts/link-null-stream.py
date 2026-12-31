#!/usr/bin/env python3
"""Enlaza el stream de un proceso al sumidero nulo del pipewire privado y termina al activarse.

uso: link-null-stream.py PID

reutiliza `enlazar` de measure-first-pcm.py: configura los puertos del stream propio y del
sumidero y crea los enlaces con pw-link, porque el pipewire privado no tiene session manager.
Espera hasta diez segundos. Termina con 0 y escribe `enlazado` si ambos enlaces quedan activos.
"""

from __future__ import annotations

import importlib.util
import os
import sys
from pathlib import Path
from types import ModuleType


class Process:
    """Lo mínimo de subprocess.Popen que usa `enlazar`: pid y poll."""

    def __init__(self, pid: int) -> None:
        self.pid = pid

    def poll(self) -> int | None:
        try:
            os.kill(self.pid, 0)
        except ProcessLookupError:
            return 1
        return None


def load_meter() -> ModuleType:
    file_path = Path(__file__).resolve().with_name("measure-first-pcm.py")
    sys.path.insert(0, str(file_path.parent))
    specification = importlib.util.spec_from_file_location("medir_primer_pcm", file_path)
    if specification is None or specification.loader is None:
        raise RuntimeError("no se pudo cargar measure-first-pcm.py")
    module = importlib.util.module_from_spec(specification)
    # dataclasses looks up the module by name when defining its classes.
    sys.modules[specification.name] = module
    specification.loader.exec_module(module)
    return module


def main() -> int:
    if len(sys.argv) != 2 or not sys.argv[1].isdigit():
        print("uso: link-null-stream.py PID", file=sys.stderr)
        return 2
    load_meter().associate(Process(int(sys.argv[1])))
    print("enlazado")
    return 0


if __name__ == "__main__":
    sys.exit(main())
