import ast
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

PATH_SCRIPT = (
    Path(sys.argv.pop(1))
    if len(sys.argv) > 1
    else Path(__file__).with_name("pipewire-output-tests.sh")
)
MAIN = PATH_SCRIPT.read_text().split("<<'PY'\n", 1)[1].split("\nPY\n", 1)[0]
compile(MAIN, "verificar.py", "exec")


class Clock:
    currently = 0.0

    def monotonic(self) -> float:
        return self.currently

    def sleep(self, seconds: float) -> None:
        self.currently += seconds


class ChildNode:
    def poll(self) -> None:
        return None


class TestsBattery(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="driver-bateria-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.runtime = self.root / "runtime"
        self.runtime.mkdir()
        self.name_prefix = str(self.root / "evidencia")
        self.clock = Clock()
        self.ns = {
            "os": os,
            "Path": Path,
            "json": json,
            "time": self.clock,
            "pid_rust": 111,
            "order_consumption": "10",
            "test_battery": True,
            "active_dynamic": {},
            "battery_requested": set(),
            "battery_verified": set(),
            "awake_verified": {1, 2},
            "detached": {1, 2},
            "closed_items": set(),
            "serials_awake": {1: 700, 2: 800},
            "runtime": self.runtime,
            "child": ChildNode(),
            "remaining": lambda greatest: greatest,
        }
        names = {
            "require",
            "properties",
            "integer",
            "validate_profile_path",
            "boolean_property",
            "expected_active",
            "awake_source",
            "node_links",
            "configure_battery",
            "expected_battery_change",
            "request_battery_change",
            "validate_battery_control",
        }
        functions = [
            n for n in ast.parse(MAIN).body if isinstance(n, ast.FunctionDef) and n.name in names
        ]
        self.assertEqual(len(functions), len(names))
        exec(compile(ast.Module(body=functions, type_ignores=[]), "helpers", "exec"), self.ns)  # noqa: S102 # the code is of this repository
        self.fix = mock.patch.dict(os.environ, {"BLINDTEXT_EVIDENCIA_BATERIA": self.name_prefix})
        self.fix.start()
        self.addCleanup(self.fix.stop)

    def snapshot(self, cycle: int = 1, active: bool = False) -> list[dict[str, Any]]:
        return [
            {
                "id": 80,
                "type": "PipeWire:Interface:Client",
                "info": {"props": {"pipewire.sec.pid": 111}},
            },
            {
                "id": 10,
                "type": "PipeWire:Interface:Node",
                "info": {
                    "props": {
                        "node.name": "blindtext",
                        "client.id": 80,
                        "object.serial": 700 if cycle == 1 else 800,
                        "node.always-process": active,
                        "node.pause-on-idle": True,
                    }
                },
            },
            {
                "id": 12,
                "type": "PipeWire:Interface:Node",
                "info": {"props": {"node.name": "Dummy-Driver"}},
            },
        ]

    def ask_for(self, cycle: int, step: int, active: int) -> None:
        with contextlib.redirect_stdout(io.StringIO()):
            self.ns["request_battery_change"](cycle, step, active)

    def test_config_requires_awake_excludes_consumption_and_evidence_free(self) -> None:
        configure = self.ns["configure_battery"]
        env = {
            "BLINDTEXT_PROBAR_BATERIA": "1",
            "BLINDTEXT_PROBAR_DESPIERTA": "1",
            "BLINDTEXT_EVIDENCIA_BATERIA": self.name_prefix,
        }
        self.assertFalse(configure({}, False))
        self.assertTrue(configure(env, False))
        with self.assertRaises(RuntimeError):
            configure(env, True)
        with self.assertRaises(RuntimeError):
            configure({"BLINDTEXT_PROBAR_BATERIA": "1"}, False)
        with self.assertRaises(ValueError):
            configure({**env, "BLINDTEXT_EVIDENCIA_BATERIA": "relativo"}, False)
        (self.root / "evidencia-2-2.json").write_text("previo")
        with self.assertRaises(ValueError):
            configure(env, False)

    def test_steps_outside_of_order_mode_and_duplicate_no_admit(self) -> None:
        self.ns["objects"] = lambda budget: self.snapshot()
        for args in [(1, 2, 1), (1, 1, 1), (1, 0, 0)]:
            with self.subTest(args=args), self.assertRaises(RuntimeError):
                self.ask_for(*args)
        self.ask_for(1, 1, 0)
        with self.assertRaises(RuntimeError):
            self.ask_for(1, 1, 0)
        with self.assertRaises(RuntimeError):
            self.ask_for(1, 2, 1)

    def test_property_can_take_gate_and_json_only_after_confirmation(self) -> None:
        item_count = []

        def objects(budget: float) -> list[dict[str, Any]]:
            item_count.append(budget)
            return self.snapshot(active=len(item_count) == 1)

        self.ns["objects"] = objects
        self.ask_for(1, 1, 0)
        self.assertEqual(len(item_count), 2)
        self.assertGreater(self.clock.currently, 0)
        self.assertTrue((self.runtime / "bateria-propiedad-1-1").exists())
        data = json.loads((self.root / "evidencia-1-1.json").read_text())
        self.assertEqual((data["pid"], data["serial"], data["activa"]), (111, 700, 0))
        self.assertFalse(data["objetos"][1]["info"]["props"]["node.always-process"])

    def test_pid_serial_or_edges_invalid_no_create_gate(self) -> None:
        for use_case in ("pid", "serial", "edge"):
            listing = self.snapshot()
            if use_case == "pid":
                listing[0]["info"]["props"]["pipewire.sec.pid"] = 999
            if use_case == "serial":
                listing[1]["info"]["props"]["object.serial"] = 701
            if use_case == "edge":
                listing.append(
                    {
                        "id": 500,
                        "type": "PipeWire:Interface:Link",
                        "info": {
                            "output-node-id": 10,
                            "input-node-id": 20,
                            "output-port-id": 101,
                            "input-port-id": 201,
                        },
                    }
                )
            self.ns["objects"] = lambda budget, listing=listing: listing
            self.ns["battery_requested"] = set()
            with self.subTest(use_case=use_case), self.assertRaises(RuntimeError):
                self.ask_for(1, 1, 0)
            self.assertFalse((self.runtime / "bateria-propiedad-1-1").exists())
            self.assertFalse((self.root / "evidencia-1-1.json").exists())

    def test_timeout_property_no_changes_no_publishes_gate(self) -> None:
        self.ns["objects"] = lambda budget: self.snapshot(active=True)
        with self.assertRaises(RuntimeError):
            self.ask_for(1, 1, 0)
        self.assertLessEqual(self.clock.currently, 10.0)
        self.assertFalse((self.runtime / "bateria-propiedad-1-1").exists())

    def test_two_steps_per_cycle_controls_and_return_initial(self) -> None:
        govern = self.ns["validate_battery_control"]
        with self.assertRaises(RuntimeError):
            govern(1, 1, 0, 5, 0)
        for cycle in (1, 2):
            for step in (1, 2):
                active = int(self.ns["expected_battery_change"](cycle, step))
                self.ns["objects"] = lambda budget, cycle=cycle, active=active: self.snapshot(
                    cycle, bool(active)
                )
                self.ask_for(cycle, step, active)
                with self.assertRaises(RuntimeError):
                    govern(cycle, step, active, 5, 0 if active else 1)
                govern(cycle, step, active, 5, 10 if active else 0)
                with self.assertRaises(RuntimeError):
                    govern(cycle, step, active, 5, 10 if active else 0)
            self.assertEqual(self.ns["expected_active"](cycle), cycle == 1)
        self.assertEqual(self.ns["battery_verified"], {(1, 1), (1, 2), (2, 1), (2, 2)})


if __name__ == "__main__":
    unittest.main()
