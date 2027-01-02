#!/usr/bin/env python3
"""Tests of check-scripts.py with false tools, so they run on any machine."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("check-scripts.py")
# Each false tool prints the report that the case left for it.
TOOL = """#!/bin/sh
case "$1" in check|format) report=$1 ;; *) report=shell ;; esac
[ ! -f "$REPORTS/killed" ] || [ "$report" != shell ] || { echo '[]'; kill -TERM $$; }
# A finding of one file is only given if the tool was asked to read that file.
case "$report $*" in "check "*" tool"*) [ ! -f "$REPORTS/bare.json" ] || report=bare ;; esac
[ ! -f "$REPORTS/broken" ] || { echo "cannot read the configuration" >&2; exit 2; }
cat "$REPORTS/$report.json"
"""


class CheckScripts(unittest.TestCase):
    # A repository with one script of each kind and one kept as evidence.
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.base = Path(folder.name).resolve()
        self.root = self.base / "tree"
        self.frozen = self.root / "docs/estandar/frozen-scripts.txt"
        for name in ("a.sh", "año.py", "docs/mediciones/old.py", "docs/estandar/keep"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("", encoding="utf-8")
        (self.root / "bare").write_text("#!/usr/bin/env bash\n", encoding="utf-8")
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        self.tools = self.base / "tools"
        self.tools.mkdir()
        for name in ("shellcheck", "ruff"):
            tool = self.tools / name
            tool.write_text(TOOL, encoding="utf-8")
            tool.chmod(0o755)
        self.report()

    # Leave what the tools are going to say.
    def report(self, shells: int = 0, python: int = 0, unformatted: int = 0) -> None:
        name = str(self.root / "año.py")
        reports = {
            "shell": [{"file": "a.sh", "line": 3, "code": 2086, "message": "quote"}] * shells,
            "check": [
                {"filename": name, "code": "S602", "message": "shell", "location": {"row": 7}}
            ]
            * python,
            "format": [{"filename": name}] * unformatted,
        }
        for kind, items in reports.items():
            (self.base / f"{kind}.json").write_text(json.dumps(items), encoding="utf-8")

    def run_check(
        self, *options: str, tools: str | None = None
    ) -> subprocess.CompletedProcess[str]:
        path = f"{self.tools}:{os.environ['PATH']}" if tools is None else tools
        return subprocess.run(
            [sys.executable, "-B", str(SCRIPT), *options],
            cwd=self.root,
            env={**os.environ, "PATH": path, "REPORTS": str(self.base)},
            check=False,
            capture_output=True,
            text=True,
        )

    def test_a_clean_tree_passes_and_the_evidence_is_not_counted(self) -> None:
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("2 of shell and 1 of Python; 0 frozen findings", result.stdout)

    # The first line also tells what a script with another extension is.
    def test_a_script_with_another_extension_is_checked(self) -> None:
        name = "settings.hook.chroot"
        (self.root / name).write_text("#!/bin/sh\n", encoding="utf-8")
        found = json.dumps([{"file": name, "line": 1, "code": 2086, "message": "quote"}])
        shellcheck = self.tools / "shellcheck"
        shellcheck.write_text(
            f"#!/bin/sh\ncase \"$*\" in *{name}*) echo '{found}' ;; *) echo '[]' ;; esac\n",
            encoding="utf-8",
        )
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(f"{name}:1: SC2086", result.stdout)

    def test_something_new_fails_and_says_where(self) -> None:
        self.report(shells=1, python=1, unformatted=1)
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        for line in (
            "a.sh:3: SC2086 quote",
            "año.py:7: S602 shell",
            "año.py:1: format needs ruff format",
        ):
            self.assertIn(line, result.stdout)

    def test_what_is_frozen_passes_but_cannot_grow(self) -> None:
        self.report(shells=2, python=1)
        self.assertEqual(self.run_check("--congelar").returncode, 0)
        self.assertEqual(self.run_check().returncode, 0)
        self.report(shells=3, python=1)
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("SC2086 had 2 and now has 3", result.stdout)
        self.assertNotIn("S602", result.stdout)
        self.assertEqual(self.run_check("--achicar").returncode, 1)
        self.assertIn("SC2086 | a.sh | 2 |", self.frozen.read_text(encoding="utf-8"))

    def test_what_got_better_has_to_leave_the_list(self) -> None:
        self.report(shells=2, python=1)
        self.run_check("--congelar")
        self.frozen.write_text(
            self.frozen.read_text(encoding="utf-8").replace(
                "2 | from before this check", "2 | a | b"
            ),
            encoding="utf-8",
        )
        self.report(shells=1)
        self.assertEqual(self.run_check().returncode, 1)
        self.assertEqual(self.run_check("--achicar").returncode, 0)
        text = self.frozen.read_text(encoding="utf-8")
        self.assertIn("SC2086 | a.sh | 1 | a | b\n", text)
        self.assertNotIn("S602", text)

    def test_the_list_is_frozen_only_once(self) -> None:
        self.run_check("--congelar")
        self.report(shells=1)
        self.assertEqual(self.run_check("--congelar").returncode, 1)
        self.assertNotIn("SC2086", self.frozen.read_text(encoding="utf-8"))

    def test_a_missing_tool_is_not_a_pass(self) -> None:
        git_only = self.base / "git-only"
        git_only.mkdir()
        result = self.run_check(tools=str(git_only))
        self.assertEqual(result.returncode, 2)
        self.assertIn("missing: shellcheck and ruff", result.stdout)

    def test_a_tool_that_breaks_is_not_a_pass(self) -> None:
        (self.base / "broken").touch()
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("cannot read the configuration", result.stderr)

    # A report that was written before the tool was killed is not a whole one.
    def test_a_tool_that_a_signal_ends_is_not_a_pass(self) -> None:
        (self.base / "killed").touch()
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("shellcheck ended with -15", result.stderr)

    # A program of Python without extension is read too.
    def test_a_python_program_without_extension_is_checked(self) -> None:
        (self.root / "tool").write_text("#!/usr/bin/env python3\nmissing\n", encoding="utf-8")
        finding = {
            "filename": str(self.root / "tool"),
            "code": "F821",
            "message": "undefined name",
            "location": {"row": 2},
        }
        (self.base / "bare.json").write_text(json.dumps([finding]), encoding="utf-8")
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("tool:2: F821 undefined name", result.stdout)
        self.assertIn("2 of shell and 2 of Python", result.stdout)


if __name__ == "__main__":
    unittest.main()
