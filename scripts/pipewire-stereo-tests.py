"""Pruebas aisladas: extrae el helper AST sin ejecutar el driver PipeWire."""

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


def load_helper(file_path: Path) -> Callable[..., Any]:
    spoken_text = file_path.read_text()
    line_count = spoken_text.splitlines()
    startup_state = next(
        i
        for i, text_line in enumerate(line_count)
        if text_line.startswith("cat > ") and "<<'PY_ESTEREO'" in text_line
    )
    end_point = next(
        i for i in range(startup_state + 1, len(line_count)) if line_count[i] == "PY_ESTEREO"
    )
    source_object = "\n".join(line_count[startup_state + 1 : end_point]) + "\n"
    tree = ast.parse(source_object)
    function = next(
        n
        for n in tree.body
        if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef)) and n.name == "analyze_stereo"
    )
    module = ast.Module(body=[function], type_ignores=[])
    space = {
        "__builtins__": __builtins__,
        "math": math,
        "struct": struct,
        "A": (0.0625, 0.125),
        "B": (0.125, 0.0625),
        "MAX_FRAMES": 480000,
        "MAX_ZEROS": 131072,
    }
    exec(compile(module, str(file_path), "exec"), space)  # noqa: S102 # the code is of this repository
    return space["analyze_stereo"]


analyze_stereo = load_helper(PATH_SCRIPT)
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

    def test_rejects_swap_mono_trim_offset_and_excess(self) -> None:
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
        overage = bytes((480000 + 1) * 8)
        with self.assertRaises(ValueError):
            analyze_stereo(overage, final=False)


if __name__ == "__main__":
    unittest.main()
