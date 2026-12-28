"""Check the login screen launcher with substitute reader and greeter programs."""

import shutil
import signal
import subprocess
import tempfile
import time
import unittest
from collections.abc import Callable
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAUNCHER = ROOT / "project_data/greeter/login-reader.sh"


# Run the shipped launcher next to a reader that records its lifetime.
class LoginReaderTests(unittest.TestCase):
    # Place a private copy of the launcher and its substitute reader.
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.record = self.directory / "record"
        self.launcher = self.directory / "login-reader.sh"
        shutil.copy(LAUNCHER, self.launcher)
        # the mark comes after the trap, so whoever sees it can ask it to stop
        self.write_program("blindtext", f"trap \"echo stopped >> '{self.record}'; exit 0\" TERM\n"
                           f"echo started >> '{self.record}'\n"
                           "while :; do sleep 0.05; done\n")

    # Write one executable shell program.
    def write_program(self, name, body):
        program = self.directory / name
        program.write_text("#!/bin/sh\n" + body)
        program.chmod(0o755)
        return program

    # The reader ends before the launcher reports the greeter's own result.
    def test_reader_stops_and_greeter_status_is_kept(self):
        greeter = self.write_program("greeter", "for _ in $(seq 200); do\n"
                                     f"[ -e '{self.record}' ] && exit 7; sleep 0.05; done\n")
        result = subprocess.run(["sh", str(self.launcher), str(greeter)], timeout=10, check=False)
        self.assertEqual(result.returncode, 7)
        self.assertEqual(self.record.read_text().split(), ["started", "stopped"])

    # A greeter of a console asks through its input.
    def test_the_greeter_keeps_its_input(self):
        greeter = self.write_program("greeter", 'read -r name\n[ "$name" = ana ]\n')
        result = subprocess.run(["sh", str(self.launcher), str(greeter)], timeout=10, check=False,
                                input="ana\n", text=True)
        self.assertEqual(result.returncode, 0)

    # Wait for something that another program does.
    def wait_until(self, condition: Callable[[], bool]) -> None:
        limit = time.monotonic() + 10
        while not condition():
            self.assertLess(time.monotonic(), limit)
            time.sleep(0.02)

    # A stop request from the login manager reaches both programs.
    def test_stop_request_ends_reader_and_greeter(self):
        body = f"echo $$ > '{self.directory}/pid'\nexec sleep 30\n"
        greeter = self.write_program("greeter", body)
        with subprocess.Popen(["sh", str(self.launcher), str(greeter)]) as launcher:
            self.wait_until(lambda: self.record.exists() and (self.directory / "pid").exists())
            launcher.send_signal(signal.SIGTERM)
            self.assertEqual(launcher.wait(timeout=5), 0)
        self.assertEqual(self.record.read_text().split(), ["started", "stopped"])
        greeter_pid = (self.directory / "pid").read_text().strip()
        self.assertNotEqual(subprocess.run(["kill", "-0", greeter_pid], check=False,
                                           stderr=subprocess.DEVNULL).returncode, 0)

    # A request that comes before the number of a new process is known still ends it.
    def test_a_stop_request_during_a_start_leaves_nobody(self) -> None:
        gap, go = self.directory / "gap", self.directory / "go"
        hold = f": >'{gap}'; until [ -e '{go}' ]; do sleep 0.02; done\n"
        shipped = self.launcher.read_text()
        body = f"echo $$ > '{self.directory}/pid'\nexec sleep 30\n"
        greeter = self.write_program("greeter", body)
        for line in ("  child_pid=$!\n", "  reader_pid=$!\n", "greeter_pid=$!\n"):
            with self.subTest(line=line):
                for left in (gap, go, self.record, self.directory / "pid"):
                    left.unlink(missing_ok=True)
                self.launcher.write_text(shipped.replace(line, hold + line, 1))
                command = ["sh", str(self.launcher), str(greeter)]
                with subprocess.Popen(command, start_new_session=True) as launcher:
                    self.wait_until(gap.exists)
                    launcher.send_signal(signal.SIGTERM)
                    time.sleep(0.2)
                    go.touch()
                    self.assertEqual(launcher.wait(timeout=20), 0)
                left = subprocess.run(["pgrep", "-s", str(launcher.pid)], check=False,
                                      capture_output=True, text=True)
                self.assertEqual(left.stdout, "")

    # A reader that does not end does not hold the session of the user.
    def test_a_reader_that_ignores_the_request_is_ended(self):
        # the mark comes after the trap, and the greeter waits for it
        ready = self.directory / "pid"
        self.write_program("blindtext", f"trap '' TERM\necho $$ > '{ready}.new'\n"
                           f"mv '{ready}.new' '{ready}'\n"
                           "while :; do sleep 0.05; done\n")
        greeter = self.write_program("greeter", "for _ in $(seq 100); do\n"
                                     f"[ -e '{ready}' ] && exit 7; sleep 0.05; done\n")
        start = time.monotonic()
        result = subprocess.run(["sh", str(self.launcher), str(greeter)], timeout=20, check=False)
        self.assertEqual(result.returncode, 7)
        self.assertLess(time.monotonic() - start, 5)
        reader_pid = (self.directory / "pid").read_text().strip()
        self.assertNotEqual(subprocess.run(["kill", "-0", reader_pid], check=False,
                                           stderr=subprocess.DEVNULL).returncode, 0)

    # Without a greeter there is nothing to run.
    def test_missing_greeter_is_rejected(self):
        self.assertEqual(subprocess.run(["sh", str(self.launcher)], check=False).returncode, 2)
        self.assertFalse(self.record.exists())


if __name__ == "__main__":
    unittest.main()
