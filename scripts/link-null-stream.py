#!/usr/bin/env python3
"""Links the stream of a process to the null sink of the private pipewire and ends when it is
active.

usage: link-null-stream.py PID

It uses the linking of measure-first-pcm.py: it configures the ports of its own stream and of the
sink and makes the links with pw-link, because the private pipewire has no session manager. It waits
up to ten seconds. It ends with 0 and writes `enlazado` if both links are active.
"""

from __future__ import annotations

import importlib.util
import os
import sys
from pathlib import Path
from types import ModuleType


class Process:
    """The least of subprocess.Popen that the linking uses: pid and poll."""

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
        raise RuntimeError("measure-first-pcm.py could not be loaded")
    module = importlib.util.module_from_spec(specification)
    # dataclasses looks up the module by name when defining its classes.
    sys.modules[specification.name] = module
    specification.loader.exec_module(module)
    return module


def main() -> int:
    if len(sys.argv) != 2 or not sys.argv[1].isdigit():
        print("usage: link-null-stream.py PID", file=sys.stderr)
        return 2
    load_meter().associate(Process(int(sys.argv[1])))
    print("enlazado")
    return 0


if __name__ == "__main__":
    sys.exit(main())
