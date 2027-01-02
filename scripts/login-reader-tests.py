"""Check the login screen launcher with substitute reader and greeter programs."""

import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from collections.abc import Callable, Iterator
from contextlib import contextmanager, suppress
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAUNCHER = ROOT / "project_data/greeter/login-reader.sh"


# Run the shipped launcher next to a reader that records its lifetime.
class LoginReaderTests(unittest.TestCase):
    # Place a private copy of the launcher and its substitute reader.
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.record = self.directory / "record"
        self.launcher = self.directory / "login-reader.sh"
        shutil.copy(LAUNCHER, self.launcher)
        # the mark comes after the trap, so whoever sees it can ask it to stop
        self.write_program(
            "blindtext",
            f"trap \"echo stopped >> '{self.record}'; exit 0\" TERM\n"
            f"echo started >> '{self.record}'\n"
            "while :; do sleep 0.05; done\n",
        )

    # Write one executable shell program.
    def write_program(self, name: str, body: str) -> Path:
        program = self.directory / name
        program.write_text("#!/bin/sh\n" + body)
        program.chmod(0o755)
        return program

    # The reader ends before the launcher reports the greeter's own result.
    def test_reader_stops_and_greeter_status_is_kept(self) -> None:
        greeter = self.write_program(
            "greeter",
            f"for _ in $(seq 200); do\n[ -e '{self.record}' ] && exit 7; sleep 0.05; done\n",
        )
        result = subprocess.run(["sh", str(self.launcher), str(greeter)], timeout=10, check=False)
        self.assertEqual(result.returncode, 7)
        self.assertEqual(self.record.read_text().split(), ["started", "stopped"])

    # A greeter of a console asks through its input.
    def test_the_greeter_keeps_its_input(self) -> None:
        greeter = self.write_program("greeter", 'read -r name\n[ "$name" = ana ]\n')
        result = subprocess.run(
            ["sh", str(self.launcher), str(greeter)],
            timeout=10,
            check=False,
            input="ana\n",
            text=True,
        )
        self.assertEqual(result.returncode, 0)

    # Follow the greeters of SDDM that a substitute search finds, with a line of ANSWERS each time.
    def watch_sddm(self, answers: str, **limits: int) -> subprocess.Popen[bytes]:
        text = self.launcher.read_text()
        for name, value in limits.items():
            text = re.sub(rf"^{name}=.*$", f"{name}={value}", text, flags=re.MULTILINE)
        self.launcher.write_text(text)
        (self.directory / "answers").write_text(answers)
        self.write_program(
            "pgrep",
            f"""answers='{self.directory}/answers'
# what is written after an empty reading is for the next search
[ -s "$answers" ] || exit 1
line=$(sed -n 1p "$answers")
sed 1d "$answers" >"$answers.rest" && mv "$answers.rest" "$answers"
case $line in
  fail) exit 3 ;;
  '') exit 1 ;;
  *) echo "$line" ;;
esac
""",
        )
        environment = os.environ | {"PATH": f"{self.directory}:{os.environ['PATH']}"}
        watcher = subprocess.Popen(
            ["sh", str(self.launcher), "--watch-sddm"],
            env=environment,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        self.addCleanup(watcher.wait)
        self.addCleanup(watcher.terminate)
        return watcher

    # The words that the substitute readers have written until now.
    def recorded(self) -> list[str]:
        return self.record.read_text().split() if self.record.exists() else []

    # The second greeter is found once and ends at once: no reader stays waiting for the third one.
    @unittest.skipUnless(sys.platform == "linux", "the search by session is of Linux")
    def test_a_short_greeter_leaves_no_reader(self) -> None:
        ended = subprocess.Popen(["true"])
        ended.wait()
        watcher = self.watch_sddm(f"\n\n{ended.pid}\n\n{ended.pid}\n")
        self.wait_until(lambda: not (self.directory / "answers").read_text())
        time.sleep(1)
        search = ["pgrep", "-s", str(watcher.pid), "-f", str(self.directory / "blindtext")]

        # 1 is a search that found nobody; another status says nothing of them
        def is_alone() -> bool:
            found = subprocess.run(search, check=False, capture_output=True, text=True)
            self.assertIn(found.returncode, (0, 1), found.stderr)
            return found.returncode == 1

        self.wait_until(is_alone)

    # Without a greeter the reader ends, and it comes back with the next one.
    def test_a_reader_without_a_greeter_ends(self) -> None:
        self.watch_sddm("", EARLY_NAPS=5)
        self.wait_until(lambda: self.recorded() == ["started", "stopped"])
        (self.directory / "answers").write_text(f"{os.getpid()}\n")
        self.wait_until(lambda: self.recorded() == ["started", "stopped", "started"])

    # A search that always fails says nothing of the greeter, so the service ends and tells it.
    def test_a_search_that_fails_ends_the_reader(self) -> None:
        watcher = self.watch_sddm("fail\n" * 100, FAILED_NAPS=5)
        self.assertEqual(watcher.wait(timeout=10), 1)
        self.assertEqual(self.recorded(), ["started", "stopped"])

    # Wait for something that another program does.
    def wait_until(self, condition: Callable[[], bool]) -> None:
        limit = time.monotonic() + 10
        while not condition():
            self.assertLess(time.monotonic(), limit)
            time.sleep(0.02)

    # A stop request from the login manager reaches both programs.
    def test_stop_request_ends_reader_and_greeter(self) -> None:
        body = f"echo $$ > '{self.directory}/pid'\nexec sleep 30\n"
        greeter = self.write_program("greeter", body)
        with subprocess.Popen(["sh", str(self.launcher), str(greeter)]) as launcher:
            self.wait_until(lambda: self.record.exists() and (self.directory / "pid").exists())
            launcher.send_signal(signal.SIGTERM)
            self.assertEqual(launcher.wait(timeout=5), 0)
        self.assertEqual(self.record.read_text().split(), ["started", "stopped"])
        greeter_pid = (self.directory / "pid").read_text().strip()
        self.assertNotEqual(
            subprocess.run(
                ["kill", "-0", greeter_pid], check=False, stderr=subprocess.DEVNULL
            ).returncode,
            0,
        )

    # Start a program in a session of its own. Whatever fails, its barrier opens and nothing of it
    # stays.
    @contextmanager
    def launched(self, command: list[str], barrier: Path) -> Iterator[subprocess.Popen[bytes]]:
        launcher = subprocess.Popen(command, start_new_session=True)
        try:
            yield launcher
        except BaseException:
            barrier.touch()
            # the launcher is not collected yet, so the number of its group is still its own
            with suppress(ProcessLookupError):
                os.killpg(launcher.pid, signal.SIGKILL)
            launcher.wait(timeout=10)
            raise

    # A barrier that comes too late fails the test, which does not wait for it nor leaves anybody.
    def test_a_late_barrier_ends_the_test(self) -> None:
        go = self.directory / "go"
        script = f"sleep 60 & until [ -e '{go}' ]; do sleep 0.02; done; wait"
        start = time.monotonic()
        with (
            self.assertRaises(subprocess.TimeoutExpired),
            self.launched(["sh", "-c", script], go) as launcher,
        ):
            launcher.wait(timeout=0.5)
        self.assertLess(time.monotonic() - start, 10)
        left = ["pgrep", "-g", str(launcher.pid)]
        self.wait_until(
            lambda: subprocess.run(left, check=False, stdout=subprocess.DEVNULL).returncode == 1
        )

    # A request that comes before the number of a new process is known still ends it.
    @unittest.skipUnless(sys.platform == "linux", "the search by session is of Linux")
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
                with self.launched(command, go) as launcher:
                    self.wait_until(gap.exists)
                    launcher.send_signal(signal.SIGTERM)
                    time.sleep(0.2)
                    go.touch()
                    self.assertEqual(launcher.wait(timeout=20), 0)
                left = subprocess.run(
                    ["pgrep", "-s", str(launcher.pid)], check=False, capture_output=True, text=True
                )
                # 1 is a search that found nobody, and any other failure says nothing
                self.assertEqual((left.returncode, left.stdout), (1, ""), left.stderr)

    # A reader that does not end does not hold the session of the user.
    def test_a_reader_that_ignores_the_request_is_ended(self) -> None:
        # the mark comes after the trap, and the greeter waits for it
        ready = self.directory / "pid"
        self.write_program(
            "blindtext",
            f"trap '' TERM\necho $$ > '{ready}.new'\n"
            f"mv '{ready}.new' '{ready}'\n"
            "while :; do sleep 0.05; done\n",
        )
        greeter = self.write_program(
            "greeter", f"for _ in $(seq 100); do\n[ -e '{ready}' ] && exit 7; sleep 0.05; done\n"
        )
        start = time.monotonic()
        # a launcher that hangs takes its reader with it
        command = ["sh", str(self.launcher), str(greeter)]
        with self.launched(command, self.directory / "nobody") as launcher:
            self.assertEqual(launcher.wait(timeout=20), 7)
        self.assertLess(time.monotonic() - start, 5)
        reader_pid = (self.directory / "pid").read_text().strip()
        self.assertNotEqual(
            subprocess.run(
                ["kill", "-0", reader_pid], check=False, stderr=subprocess.DEVNULL
            ).returncode,
            0,
        )

    # A greeter that does not listen does not stay on the screen without its launcher.
    def test_a_greeter_that_ignores_the_request_is_ended(self) -> None:
        ready = self.directory / "pid"
        greeter = self.write_program(
            "greeter", f"trap '' TERM\n: >'{ready}'\nwhile :; do sleep 0.05; done\n"
        )
        command = ["sh", str(self.launcher), str(greeter)]
        with self.launched(command, self.directory / "nobody") as launcher:
            self.wait_until(lambda: ready.exists() and self.record.exists())
            launcher.send_signal(signal.SIGTERM)
            self.assertEqual(launcher.wait(timeout=15), 0)
            left = ["pgrep", "-g", str(launcher.pid)]
            self.wait_until(
                lambda: subprocess.run(left, check=False, stdout=subprocess.DEVNULL).returncode == 1
            )

    # Without a greeter there is nothing to run.
    def test_missing_greeter_is_rejected(self) -> None:
        self.assertEqual(subprocess.run(["sh", str(self.launcher)], check=False).returncode, 2)
        self.assertFalse(self.record.exists())


if __name__ == "__main__":
    unittest.main()
