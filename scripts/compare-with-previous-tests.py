#!/usr/bin/env python3
"""Checks of the comparison with the previous reader, without running any reader."""

import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location(
    "speed", Path(__file__).with_name("compare-with-previous.py")
)
speed = importlib.util.module_from_spec(SPEC)
sys.modules["speed"] = speed
SPEC.loader.exec_module(speed)


def marks(work_ns: int, sound_ns: int, answers: int = 100) -> str:
    """The marks of a reader that always takes the same time."""
    lines = []
    for cause in range(1, answers + 1):
        for stage, nanos in ((1, 1000), (5, 1000 + work_ns), (8, 1000 + sound_ns)):
            lines.append(f"marca: etapa={stage} nombre=x causa={cause} nanos={nanos}")
    return "\n".join(lines)


class ComparesReaders(unittest.TestCase):
    """A loss is told, and the noise of the machine is not one."""

    OLD = marks(30_000, 10_000_000)

    def test_the_same_reader_is_as_fast(self) -> None:
        """The limits leave room for the noise between two rounds."""
        self.assertEqual(speed.losses(self.OLD, self.OLD, 100), [])
        self.assertEqual(speed.losses(self.OLD, marks(35_000, 11_000_000), 100), [])

    def test_a_slower_reader_is_told(self) -> None:
        """Both the own work and what the user waits for count."""
        self.assertEqual(len(speed.losses(self.OLD, marks(90_000, 10_000_000), 100)), 2)
        self.assertEqual(len(speed.losses(self.OLD, marks(30_000, 30_000_000), 100)), 2)

    def test_silence_is_a_failure(self) -> None:
        """A reader that answers half of the times may be fast in the others."""
        with self.assertRaises(speed.RunError):
            speed.losses(self.OLD, marks(30_000, 10_000_000, 50), 100)

    def test_only_slowness_has_its_own_code(self) -> None:
        """The gate repeats a slow reader, and never one whose run failed."""
        broken = patch.object(speed, "run", side_effect=SystemExit(1))
        for answer, code in (
            (patch.object(speed, "run", side_effect=lambda _r, o, *_: self.marks_of(o)), 3),
            (patch.object(speed, "run", return_value=""), 1),
        ):
            with self.subTest(code=code), answer:
                self.assertEqual(self.compare(), code)
        with broken, self.assertRaises(SystemExit) as ended:
            self.compare()
        self.assertEqual(ended.exception.code, 1)

    def marks_of(self, output: Path) -> str:
        """The marks of a second reader that is slow, by the file of its run."""
        return marks(90_000 if output.stem.endswith("-1") else 30_000, 10_000_000, 40)

    def compare(self) -> int:
        """Compare two programs that are never run."""
        with tempfile.TemporaryDirectory() as folder:
            readers = [Path(folder) / name for name in ("old", "new")]
            for reader in readers:
                reader.write_text("")
            with patch.object(sys, "argv", ["compare", *map(str, readers)]):
                return speed.main()

    def test_each_run_keeps_its_causes(self) -> None:
        """Two runs count from one, and their answers are not mixed."""
        both = "\n".join(speed.renumbered(self.OLD, turn) for turn in range(2))
        self.assertEqual(len(speed.stage_times(both, 1, 5)), 200)

    def test_a_program_is_not_compared_with_itself(self) -> None:
        """Its marks would be the same twice, and any speed would pass."""
        with tempfile.TemporaryDirectory() as folder:
            reader, link = Path(folder) / "reader", Path(folder) / "link"
            reader.write_text("")
            link.symlink_to(reader)
            for other in (reader, link):
                arguments = ["compare", str(reader), str(other)]
                with patch.object(sys, "argv", arguments), patch.object(speed, "run") as run:
                    self.assertEqual(speed.main(), 2)
                run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
