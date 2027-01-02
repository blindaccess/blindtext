import ast
import contextlib
import io
import json
import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

from proc_cpu import MAX_STAT_BYTES, StatProcess, analyze_stat, delta_cpu

PATH_SCRIPT = (
    Path(sys.argv.pop(1))
    if len(sys.argv) > 1
    else Path(__file__).with_name("pipewire-output-tests.sh")
)
MAIN = PATH_SCRIPT.read_text().split("<<'PY'\n", 1)[1].split("\nPY\n", 1)[0]
compile(MAIN, "verificar.py", "exec")


class Clock:
    ns = 0

    def __init__(self) -> None:
        self.waits = []

    def monotonic_ns(self) -> int:
        return self.ns

    def sleep(self, seconds: float) -> None:
        self.waits.append(seconds)
        self.ns += int(seconds * 1_000_000_000)


class ChildNode:
    def __init__(self) -> None:
        self.stdin = io.BytesIO()

    def poll(self) -> None:
        return None


class TestsConsumption(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="driver-consumo-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.clock = Clock()
        self.child = ChildNode()
        self.ns = {
            "os": os,
            "Path": Path,
            "re": re,
            "json": json,
            "sys": sys,
            "time": self.clock,
            "analyze_stat": analyze_stat,
            "delta_cpu": delta_cpu,
            "MAX_STAT_BYTES": MAX_STAT_BYTES,
            "pid_rust": 111,
            "order_consumption": "10",
            "measure_consumption": True,
            "test_battery": False,
            "active_dynamic": {},
            "seconds_consumption": 20,
            "prefix_consumption": str(self.root / "consumo"),
            "awake_verified": {1, 2},
            "detached": {1, 2},
            "closed_items": set(),
            "consumptions_verified": set(),
            "child": self.child,
            "remaining": lambda greatest: 180,
        }
        names = {
            "require",
            "validate_profile_path",
            "configure_consumption",
            "expected_active",
            "read_cpu_process",
            "pid_server_private",
            "validate_consumption_request",
            "measure_cycle_consumption",
        }
        functions = [
            n for n in ast.parse(MAIN).body if isinstance(n, ast.FunctionDef) and n.name in names
        ]
        self.assertEqual(len(functions), len(names))
        exec(compile(ast.Module(body=functions, type_ignores=[]), "helpers", "exec"), self.ns)  # noqa: S102 # the code is of this repository

    def environment(self, **extras: str) -> dict[str, Any]:
        return {
            "BLINDTEXT_MEDIR_CONSUMO": "1",
            "BLINDTEXT_PROBAR_DESPIERTA": "1",
            "BLINDTEXT_CONSUMO_SALIDA": str(self.root / "datos"),
            **extras,
        }

    def test_normal_preserves_order_and_rejects_inversion_outside_mode(self) -> None:
        self.assertEqual(self.ns["configure_consumption"]({}), (False, "10", 20, None))
        with self.assertRaises(RuntimeError):
            self.ns["configure_consumption"]({"BLINDTEXT_ORDEN_CONSUMO": "01"})

    def test_requirements_order_duration_and_output_exclusive(self) -> None:
        configure = self.ns["configure_consumption"]
        self.assertEqual(configure(self.environment())[:3], (True, "10", 20))
        self.assertEqual(
            configure(
                self.environment(BLINDTEXT_ORDEN_CONSUMO="01", BLINDTEXT_CONSUMO_SEGUNDOS="10")
            )[:3],
            (True, "01", 10),
        )
        self.assertEqual(configure(self.environment(BLINDTEXT_CONSUMO_SEGUNDOS="60"))[2], 60)
        for data_field, input_value in [
            ("BLINDTEXT_PROBAR_DESPIERTA", "0"),
            ("BLINDTEXT_HEAPTRACK_LOG", "/tmp/perfil"),  # noqa: S108 # only a name, nothing is written there
            ("BLINDTEXT_ORDEN_CONSUMO", "11"),
            ("BLINDTEXT_CONSUMO_SEGUNDOS", "9"),
            ("BLINDTEXT_CONSUMO_SEGUNDOS", "61"),
            ("BLINDTEXT_CONSUMO_SEGUNDOS", "20.0"),
            ("BLINDTEXT_CONSUMO_SALIDA", ""),
        ]:
            with (
                self.subTest(data_field=data_field, input_value=input_value),
                self.assertRaises(RuntimeError),
            ):
                configure(self.environment(**{data_field: input_value}))
        with self.assertRaises(ValueError):
            configure(self.environment(BLINDTEXT_CONSUMO_SALIDA="relativo"))
        (self.root / "datos-2.json").write_text("propio previo")
        with self.assertRaises(ValueError):
            configure(self.environment())
        self.assertEqual((self.root / "datos-2.json").read_text(), "propio previo")

    def test_expected_central_normal_e_inversion(self) -> None:
        expected_item = self.ns["expected_active"]
        self.assertEqual([expected_item(1), expected_item(2)], [True, False])
        self.ns["order_consumption"] = "01"
        self.assertEqual([expected_item(1), expected_item(2)], [False, True])
        with self.assertRaises(RuntimeError):
            expected_item(3)

    def test_pid_server_requires_parent_private_and_executable(self) -> None:
        function = self.ns["pid_server_private"]
        with (
            mock.patch.dict(os.environ, {"BLINDTEXT_PIPEWIRE_PID": "222"}),
            mock.patch.object(os, "getpid", return_value=333),
            mock.patch.object(os, "readlink", return_value="/prefijo/bin/pipewire"),
            mock.patch.object(
                Path,
                "open",
                side_effect=lambda *a, **k: io.BytesIO(b"Name:\tpipewire\nPPid:\t333\n"),
            ),
        ):
            self.assertEqual(function(), 222)
            with (
                mock.patch.object(os, "readlink", return_value="/usr/bin/otro"),
                self.assertRaises(RuntimeError),
            ):
                function()
        with (
            mock.patch.dict(os.environ, {"BLINDTEXT_PIPEWIRE_PID": "222"}),
            mock.patch.object(os, "getpid", return_value=333),
            mock.patch.object(
                Path, "open", side_effect=lambda *a, **k: io.BytesIO(b"PPid:\t999\n")
            ),
            self.assertRaises(RuntimeError),
        ):
            function()

    def test_reading_stat_bounded_rejects_zombie(self) -> None:
        def gross(current_status: str = "S") -> bytes:
            data_fields = [current_status] + ["0"] * 19
            data_fields[11] = "12"
            data_fields[12] = "3"
            data_fields[19] = "700"
            return ("111 (nombre con ) y espacio) " + " ".join(data_fields) + "\n").encode()

        with mock.patch.object(Path, "open", side_effect=lambda *a, **k: io.BytesIO(gross())):
            reading = self.ns["read_cpu_process"](111)
        self.assertEqual(reading["stat"], StatProcess(111, "S", 12, 3, 700))
        self.assertIn("nombre con )", reading["bruto"])
        with (
            mock.patch.object(
                Path, "open", side_effect=lambda *a, **k: io.BytesIO(b"x" * (MAX_STAT_BYTES + 1))
            ),
            self.assertRaises(RuntimeError),
        ):
            self.ns["read_cpu_process"](111)
        with (
            mock.patch.object(Path, "open", side_effect=lambda *a, **k: io.BytesIO(gross("Z"))),
            self.assertRaises(RuntimeError),
        ):
            self.ns["read_cpu_process"](111)

    def prepare_measurement(self, recycle: bool = False, edges: bool = False) -> dict[str, Any]:
        current_status = {"grafos": [], "lecturas": {111: 0, 222: 0}}

        def object_graph(cycle: int) -> dict[str, Any]:
            current_status["grafos"].append(self.clock.ns)
            if edges and len(current_status["grafos"]) == 2:
                raise RuntimeError("edges came back")
            return {"nodo": 10, "serial": 700, "objetos": []}

        def read_from(pid: int) -> dict[str, Any]:
            current_status["lecturas"][pid] += 1
            n = current_status["lecturas"][pid]
            starttime = 7000 + pid + (1 if recycle and n == 3 else 0)
            return {
                "stat": StatProcess(pid, "S", (0, 10, 12)[n - 1], 0, starttime),
                "bruto": f"raw stat {pid} {n}",
                "inicio_ns": self.clock.ns,
                "fin_ns": self.clock.ns,
            }

        self.ns.update(
            verify_graph_consumption=object_graph,
            pid_server_private=lambda: 222,
            read_cpu_process=read_from,
        )
        return current_status

    def execute_measurement(self) -> None:
        with (
            mock.patch.object(os, "sysconf", return_value=100),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.ns["measure_cycle_consumption"](1, 1)

    def test_interval_without_pwtools_saves_raw_and_releases_stdin(self) -> None:
        current_status = self.prepare_measurement()
        self.execute_measurement()
        self.assertEqual(current_status["grafos"], [0, 22_000_000_000])
        self.assertEqual(self.clock.waits, [2, 20])
        self.assertEqual(
            self.child.stdin.getvalue(), b"consumo-finalizado-1 2000000000 22000000000\n"
        )
        self.assertEqual(self.ns["consumptions_verified"], {1})
        data = json.loads((self.root / "consumo-1.json").read_text())
        self.assertEqual(data["clk_tck"], 100)
        self.assertEqual(data["procesos"]["rust"]["elapsed_ns"], 20_000_000_000)
        self.assertEqual(data["procesos"]["rust"]["antes"]["stat"]["starttime"], 7111)
        self.assertEqual(data["procesos"]["pipewire"]["despues"]["bruto"], "raw stat 222 3")
        self.assertAlmostEqual(data["suma"]["cpu_percent"], 0.2)

    def test_pid_recycled_or_edges_reappeared_no_release(self) -> None:
        for use_case in ("pid", "edges"):
            with self.subTest(use_case=use_case):
                self.clock.ns = 0
                self.prepare_measurement(recycle=use_case == "pid", edges=use_case == "edges")
                with self.assertRaises((RuntimeError, ValueError)):
                    self.execute_measurement()
                self.assertEqual(self.child.stdin.getvalue(), b"")
                self.assertFalse((self.root / "consumo-1.json").exists())

    def test_budget_incomplete_order_and_repetition_reject(self) -> None:
        validate_value = self.ns["validate_consumption_request"]
        with self.assertRaises(RuntimeError):
            validate_value(1, 0)
        self.ns["consumptions_verified"] = {1}
        with self.assertRaises(RuntimeError):
            validate_value(1, 1)
        self.ns["consumptions_verified"] = set()
        self.prepare_measurement()
        self.ns["remaining"] = lambda greatest: 21
        with self.assertRaises(RuntimeError):
            self.execute_measurement()
        self.assertEqual(self.clock.waits, [])
        self.assertEqual(self.child.stdin.getvalue(), b"")


if __name__ == "__main__":
    unittest.main()
