"""Base of the tests that run a copy of a script with substitutes of the programs it starts."""

import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"
SLEEP = shutil.which("sleep")
LINUX = unittest.skipUnless(sys.platform == "linux", "these scripts only run on Linux")
# A program of a desktop that opens its socket and stays.
DESKTOP = f"""{sys.executable} -c 'import os, socket
socket.socket(socket.AF_UNIX).bind(os.environ["XDG_RUNTIME_DIR"] + "/wayland-0")'
exec {SLEEP} 60"""


class ScriptTests(unittest.TestCase):
    # Prepare a folder for copies of scripts, and another one for the substitutes.
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name).resolve()
        self.programs = self.folder / "bin"
        self.scripts = self.folder / "scripts"
        self.home = self.folder / "home"
        for folder in (self.programs, self.scripts / "lib", self.home):
            folder.mkdir(parents=True)
        self.binary = self.program("blindtext", "exit 0")
        self.copy("lib/reserve_prefix.sh")

    def write(self, path: Path, body: str) -> Path:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.unlink(missing_ok=True)
        path.write_text(f"#!/bin/sh\n{body}\n")
        path.chmod(0o755)
        return path

    def program(self, name: str, body: str) -> Path:
        return self.write(self.programs / name, body)

    # The waits of the scripts are for real programs.
    def shorten_waits(self) -> None:
        self.program("sleep", f"exec {SLEEP} 0.01")

    def copy(self, *names: str) -> None:
        for name in names:
            shutil.copy(SCRIPTS / name, self.scripts / name)

    def start(
        self, script: str, *arguments: object, shell: str = "sh", **environment: str
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [shell, str(self.scripts / script), *map(str, arguments)],
            cwd=self.folder,
            check=False,
            capture_output=True,
            text=True,
            timeout=60,
            stdin=subprocess.DEVNULL,
            env=os.environ
            | {
                "PATH": f"{self.programs}:{os.environ['PATH']}",
                "HOME": str(self.home),
                "TMPDIR": str(self.folder),
            }
            | environment,
        )

    def run_script(self, script: str, *arguments: object, status: int, **options: str) -> str:
        result = self.start(script, *arguments, **options)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout + result.stderr

    def assert_gone(self, process: int) -> None:
        for _ in range(100):
            try:
                os.kill(process, 0)
            except ProcessLookupError:
                return
            time.sleep(0.02)
        self.fail(f"process {process} goes on")
