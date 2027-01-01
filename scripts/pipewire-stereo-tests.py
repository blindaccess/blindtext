"""Isolated tests: they extract the helper from the AST without running the PipeWire driver."""

import ast
import math
import struct
import sys
import unittest
from collections.abc import Callable
from pathlib import Path
from typing import Any

PATH_SCRIPT = Path(
    sys.argv.pop(1)
    if len(sys.argv) > 1
    else str(Path(__file__).with_name("pipewire-output-tests.sh"))
)


def load_parser(file_path: Path) -> dict[str, Any]:
    spoken_text = file_path.read_text()
    line_count = spoken_text.splitlines()
    startup_state = next(
        i
        for i, text_line in enumerate(line_count)
        if text_line.startswith("cat > ") and "<<'PY_STEREO'" in text_line
    )
    end_point = next(
        i for i in range(startup_state + 1, len(line_count)) if line_count[i] == "PY_STEREO"
    )
    source_object = "\n".join(line_count[startup_state + 1 : end_point]) + "\n"
    tree = ast.parse(source_object)
    # the limits and the two phases are the ones of the parser, and what it imports comes from here
    body = [n for n in tree.body if isinstance(n, (ast.FunctionDef, ast.Assign))]
    module = ast.Module(body=body, type_ignores=[])
    space = {"__builtins__": __builtins__, "math": math, "struct": struct}
    exec(compile(module, str(file_path), "exec"), space)  # noqa: S102 # the code is of this repository
    return space


PARSER = load_parser(PATH_SCRIPT)
analyze_stereo: Callable[..., Any] = PARSER["analyze_stereo"]
A, B = (0.0625, 0.125), (0.125, 0.0625)


def bundle_files(pairs: list[tuple[float, float]]) -> bytes:
    return b"".join(struct.pack("<ff", *couple) for couple in pairs)


class TestsAnalyzeStereo(unittest.TestCase):
    def test_trace_validates_and_count_phases(self) -> None:
        trace = [(0.0, 0.0)] * 3 + [A] * 512 + [B] * 512 + [(0.0, 0.0)] * 2
        self.assertEqual(analyze_stereo(bundle_files(trace)), (512, 512))

    def test_polling_partial_allows_prefix_and_phase_to(self) -> None:
        partial = bundle_files([(0.0, 0.0)] * 2 + [A] * 20)
        self.assertEqual(analyze_stereo(partial, final=False), (20, 0))

    def test_rejects_b_first_channel_absent_nan_and_silence_interior(self) -> None:
        cases = (
            [B] * 512 + [A] * 512,
            [(A[0], 0.0)] * 512,
            [(float("nan"), 0.0)],
            [A] * 512 + [(0.0, 0.0)] + [B] * 512,
        )
        for pairs in cases:
            with self.subTest(couple=pairs[:1]), self.assertRaises(ValueError):
                analyze_stereo(bundle_files(pairs))

    def test_rejects_swap_mono_trim_and_offset(self) -> None:
        mono = [(0.25, 0.25)] * 512
        valid_state = bundle_files([A] * 512 + [B] * 512)
        cases = (
            bundle_files([B] * 512 + [A] * 512),
            bundle_files(mono),
            valid_state[:-1],
            b"x" + valid_state,
        )
        for data in cases:
            with self.subTest(sequence_length=len(data)), self.assertRaises(ValueError):
                analyze_stereo(data)

    # The longest capture is a good one, and the frame after it is refused also while it grows.
    def test_the_length_of_a_capture_has_a_limit(self) -> None:
        self.assertEqual((PARSER["A"], PARSER["B"], PARSER["MAX_FRAMES"]), (A, B, 480_000))
        longest = struct.pack("<ff", *A) * 240_000 + struct.pack("<ff", *B) * 240_000
        for final in (True, False):
            with self.subTest(final=final):
                self.assertEqual(analyze_stereo(longest, final=final), (240_000, 240_000))
                with self.assertRaisesRegex(ValueError, "^the capture is too long$"):
                    analyze_stereo(longest + struct.pack("<ff", *B), final=final)


if __name__ == "__main__":
    unittest.main()
