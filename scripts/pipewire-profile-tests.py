#!/usr/bin/env python3
"""Tests of the Python helpers of the pipewire launcher.

usage: python3 pipewire-profile-tests.py /path/to/scripts/pipewire-output-tests.sh
It extracts the Python heredoc, compiles only the two pure functions, and runs neither the body of
the heredoc, the shell nor external processes.
"""

import ast
import re
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest.mock import patch

PATH_SCRIPT = sys.argv[1] if len(sys.argv) == 2 else None
sys.argv[:] = [sys.argv[0]]


def load_functions(path_script: str) -> dict[str, Any]:
    spoken_text = Path(path_script).read_text(encoding="utf-8")
    heredoc = re.search(r"(?ms)^cat > .*? <<'PY'\n(.*?)^PY\s*$", spoken_text)
    if heredoc is None:
        raise RuntimeError("the Python heredoc was not found")
    tree = ast.parse(heredoc.group(1))
    mandatory_state = {"validate_profile_path", "is_descendant"}
    functions = {
        n.name: n for n in tree.body if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef))
    }
    missing_items = mandatory_state - functions.keys()
    if missing_items:
        raise RuntimeError(
            "helpers missing in the heredoc: "
            + ", ".join(sorted(missing_items))
            + "; take the inline check out to validate_profile_path(path: str) -> Path"
        )
    piece = ast.Module(body=[functions[n] for n in sorted(mandatory_state)], type_ignores=[])
    ast.fix_missing_locations(piece)
    environment = {"Path": Path, "re": re}
    exec(compile(piece, str(path_script), "exec"), environment)  # noqa: S102 # the code is of this repository
    return environment


class TestsHelpersPipeWire(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        if PATH_SCRIPT is None:
            raise RuntimeError("usage: pipewire-profile-tests.py /path/to/the/shell-script")
        cls.functions = load_functions(PATH_SCRIPT)

    def test_pid_equal_and_child_controlled_accepted(self) -> None:
        is_descendant = self.functions["is_descendant"]
        readings = {
            "/proc/220/status": "Name:\tworker\nPPid:\t110\n",
            "/proc/110/status": "Name:\tlauncher\nPPid:\t42\n",
        }
        with patch.object(
            Path, "read_text", autospec=True, side_effect=lambda self, *a, **kw: readings[str(self)]
        ):
            self.assertTrue(is_descendant(110, 110))
            self.assertTrue(is_descendant(220, 110))

    def test_pid_foreign_and_cycles_rejected(self) -> None:
        is_descendant = self.functions["is_descendant"]
        readings = {
            "/proc/220/status": "PPid:\t111\n",
            "/proc/111/status": "PPid:\t42\n",
            "/proc/42/status": "PPid:\t1\n",
            "/proc/300/status": "PPid:\t301\n",
            "/proc/301/status": "PPid:\t300\n",
        }
        with patch.object(
            Path, "read_text", autospec=True, side_effect=lambda self, *a, **kw: readings[str(self)]
        ):
            self.assertFalse(is_descendant(220, 110))
            self.assertFalse(is_descendant(300, 999))

    def test_path_relative_existing_and_symlink_rejected(self) -> None:
        validate_value = self.functions["validate_profile_path"]
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            (base / "existente").write_text("ocupado")
            (base / "enlace").symlink_to(base / "destino")
            for file_path in ("relativo.heaptrack", str(base / "existente"), str(base / "enlace")):
                with self.subTest(file_path=file_path), self.assertRaises((ValueError, OSError)):
                    validate_value(file_path)

    def test_compressions_existing_and_symlink_hanging_rejected(self) -> None:
        validate_value = self.functions["validate_profile_path"]
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            for suffix in (".gz", ".zst"):
                candidate = base / ("perfil" + suffix)
                candidate.write_text("ocupado")
                with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                    validate_value(str(base / "perfil"))
                candidate.unlink()
                candidate.symlink_to(base / "ausente")
                with self.assertRaises(ValueError):
                    validate_value(str(base / "perfil"))
                candidate.unlink()
            hyperlink = base / "colgante"
            hyperlink.symlink_to(base / "ausente")
            self.assertFalse(hyperlink.exists())
            self.assertTrue(hyperlink.is_symlink())
            with self.assertRaises(ValueError):
                validate_value(str(hyperlink))

    def test_parent_symlink_and_parent_nonexistent_rejected(self) -> None:
        validate_value = self.functions["validate_profile_path"]
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            real = base / "real"
            real.mkdir()
            hyperlink = base / "alias"
            hyperlink.symlink_to(real, target_is_directory=True)
            for file_path in (str(hyperlink / "perfil"), str(base / "no-existe" / "perfil")):
                with self.subTest(file_path=file_path), self.assertRaises(ValueError):
                    validate_value(file_path)

    def test_proc_disappeared_and_ppid_malformed_rejected(self) -> None:
        is_descendant = self.functions["is_descendant"]

        def reading(self: Path, *args: object, **kwargs: object) -> str:
            if str(self) == "/proc/500/status":
                raise FileNotFoundError(str(self))
            if str(self) == "/proc/501/status":
                return "Name:\tworker\nPPid: desconocido\n"
            raise AssertionError("unexpected reading: " + str(self))

        with patch.object(Path, "read_text", autospec=True, side_effect=reading):
            self.assertFalse(is_descendant(500, 99))
            self.assertFalse(is_descendant(501, 99))

    def test_pid_zero_and_one_rejected_without_query_proc(self) -> None:
        is_descendant = self.functions["is_descendant"]
        with patch.object(
            Path,
            "read_text",
            autospec=True,
            side_effect=AssertionError("it should not look at /proc"),
        ):
            for pid, ancestor in ((0, 99), (1, 99), (99, 0), (99, 1)):
                with self.subTest(pid=pid, ancestor=ancestor):
                    self.assertFalse(is_descendant(pid, ancestor))

    def test_string_greater_to_64_ancestors_rejected(self) -> None:
        is_descendant = self.functions["is_descendant"]
        readings = {f"/proc/{pid}/status": f"PPid:\t{pid + 1}\n" for pid in range(1000, 1065)}
        with patch.object(
            Path, "read_text", autospec=True, side_effect=lambda self, *a, **kw: readings[str(self)]
        ):
            # the target pid is 65 hops away; the traversal limit must be closed.
            self.assertFalse(is_descendant(1000, 1065))

    def test_path_absolute_free_validates(self) -> None:
        validate_value = self.functions["validate_profile_path"]
        with tempfile.TemporaryDirectory() as temporary:
            file_path = Path(temporary).resolve() / "nuevo.heaptrack"
            outcome = validate_value(str(file_path))
            self.assertIsInstance(outcome, Path)
            self.assertEqual(outcome, file_path)
            self.assertFalse(outcome.exists())


if __name__ == "__main__":
    unittest.main()
