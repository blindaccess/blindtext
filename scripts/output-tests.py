#!/usr/bin/env python3
"""Contract of the results of the gates, without running any compiler."""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

LIBRARY = Path(__file__).resolve().parent / "lib" / "output_result.sh"
PROGRAM = """
source "$1"
output_start usage "$2"
shift 2
output_begin "$#"
for code in "$@"; do
  output_step "step-$code" "check the resource" bash -c "exit $code"
done
output_final
"""


SPECIFICATION = importlib.util.spec_from_file_location(
    "check_tests", LIBRARY.parents[1] / "check-tests.py"
)
CHECK = importlib.util.module_from_spec(SPECIFICATION)
sys.modules[SPECIFICATION.name] = CHECK
SPECIFICATION.loader.exec_module(CHECK)


class SummaryTests(unittest.TestCase):
    def test_count_omissions_and_failures_without_hide_them(self) -> None:
        spoken_text = (
            "test result: ok. 4 passed; 0 failed; 2 ignored;\n"
            "test result: FAILED. 1 passed; 3 failed; 0 ignored;"
        )
        self.assertEqual(
            CHECK.summary(spoken_text), {"aprobadas": 5, "fallidas": 3, "salteadas": 2}
        )

    def test_record_without_results_no_is_success(self) -> None:
        with self.assertRaises(ValueError):
            CHECK.summary("no tests ran")


class ContractOutput(unittest.TestCase):
    def execute(
        self, codes: list[int], value_format: str = "--json", **environment: str
    ) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["bash", "-c", PROGRAM, "test", str(LIBRARY), value_format, *map(str, codes)],
            capture_output=True,
            text=True,
            timeout=10,
            env=os.environ | environment,
            check=False,
        )

    def test_all_approved_preserves_contract_json(self) -> None:
        procedure = self.execute([0, 0])
        data = json.loads(procedure.stdout)
        self.assertEqual(procedure.returncode, 0)
        self.assertEqual((data["resultado"], data["pasaron"], data["total"]), ("ok", 2, 2))
        self.assertEqual((data["fallidas"], data["salteadas"]), (0, 0))

    def test_resource_absent_no_is_approval(self) -> None:
        procedure = self.execute([0, 2])
        data = json.loads(procedure.stdout)
        self.assertEqual(procedure.returncode, 2)
        self.assertEqual(
            (data["resultado"], data["pasaron"], data["salteadas"]), ("salteada", 1, 1)
        )
        self.assertEqual(data["pasos"][1]["estado"], "salteada")

    def test_failure_prevails_above_skipped_and_run_the_steps_remaining(self) -> None:
        procedure = self.execute([1, 2, 0])
        data = json.loads(procedure.stdout)
        self.assertEqual(procedure.returncode, 1)
        self.assertEqual(
            (data["resultado"], data["pasaron"], data["fallidas"], data["salteadas"]),
            ("fallo", 1, 1, 1),
        )
        self.assertEqual(len(data["pasos"]), 3)

    def test_text_informs_the_three_states(self) -> None:
        procedure = self.execute([0, 2], "--detalle")
        self.assertEqual(procedure.returncode, 2)
        self.assertIn("verify: 1 passed, 0 failed, 1 skipped", procedure.stdout)
        self.assertIn("skipped:", procedure.stdout)

    def test_error_no_typed_as_resource_is_failure(self) -> None:
        procedure = self.execute([3])
        self.assertEqual(procedure.returncode, 1)
        self.assertEqual(json.loads(procedure.stdout)["fallidas"], 1)

    # The path of the folder is in the summary, whatever characters it has.
    def test_a_folder_with_control_characters_can_be_read_back(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary) / 'a\tfolder\nof "two\\lines"\x1b'
            folder.mkdir()
            procedure = self.execute([0], TMPDIR=str(folder))
            step = json.loads(procedure.stdout)["pasos"][0]
            self.assertEqual(Path(step["archivo"]).parent.parent, folder)
            self.assertTrue(Path(step["archivo"]).is_file())

    def test_tool_missing_returns_skipped(self) -> None:
        program = (
            'source "$1"; output_start usage --json; output_begin 1; '
            'output_step_missing detector "the detector is missing"; output_final'
        )
        procedure = subprocess.run(
            ["bash", "-c", program, "test", str(LIBRARY)],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        data = json.loads(procedure.stdout)
        self.assertEqual(procedure.returncode, 2)
        self.assertEqual((data["pasaron"], data["salteadas"]), (0, 1))
        self.assertEqual(data["pasos"][0]["estado"], "salteada")


if __name__ == "__main__":
    unittest.main()
