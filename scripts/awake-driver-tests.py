import ast
import contextlib
import io
import json
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

PATH_SCRIPT = (
    Path(sys.argv.pop(1))
    if len(sys.argv) > 1
    else Path(__file__).with_name("pipewire-output-tests.sh")
)
SCRIPT = PATH_SCRIPT.read_text()
MAIN = SCRIPT.split("<<'PY'\n", 1)[1].split("\nPY\n", 1)[0]
compile(MAIN, "verificar.py", "exec")


class ChildNode:
    def poll(self) -> None:
        return None


class TestsAwake(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="despierta-driver-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.runtime = self.root / "runtime"
        self.runtime.mkdir()
        self.ns = {
            "os": os,
            "Path": Path,
            "time": time,
            "json": json,
            "sys": sys,
            "pid_rust": 111,
            "serials_awake": {},
            "runtime": self.runtime,
            "child": ChildNode(),
            "prepared_items": {1, 2},
            "detached": set(),
            "closed_items": set(),
            "awake_verified": set(),
            "test_awake": True,
            "test_battery": False,
            "active_dynamic": {},
            "order_consumption": "10",
            "remaining": lambda greatest: greatest,
        }
        names = {
            "require",
            "properties",
            "integer",
            "validate_profile_path",
            "boolean_property",
            "awake_source",
            "node_links",
            "save_awake_evidence",
            "disconnect_links",
            "validate_awake_control",
            "expected_active",
        }
        functions = [
            n for n in ast.parse(MAIN).body if isinstance(n, ast.FunctionDef) and n.name in names
        ]
        self.assertEqual(len(functions), len(names))
        exec(compile(ast.Module(body=functions, type_ignores=[]), "helpers", "exec"), self.ns)  # noqa: S102 # the code is of this repository
        self.addCleanup(mock.patch.stopall)
        self.environment = mock.patch.dict(
            os.environ, {"BLINDTEXT_EVIDENCIA_DESPIERTA": str(self.root / "evidencia")}
        )
        self.environment.start()

    def objects(self, cycle: int = 1) -> list[Any]:
        def obj(id: int, value_type: str, props: dict[str, Any], **info: object) -> dict[str, Any]:
            return {
                "id": id,
                "type": "PipeWire:Interface:" + value_type,
                "info": dict(props=props, **info),
            }

        return [
            obj(80, "Client", {"pipewire.sec.pid": 111}),
            obj(
                10,
                "Node",
                {
                    "node.name": "blindtext",
                    "client.id": 80,
                    "object.serial": "700",
                    "node.always-process": cycle == 1,
                    "node.pause-on-idle": True,
                },
            ),
            obj(12, "Node", {"node.name": "Dummy-Driver"}),
            obj(101, "Port", {"node.id": 10}),
            obj(201, "Port", {"node.id": 20}),
            obj(202, "Port", {"node.id": 20}),
            obj(301, "Port", {"node.id": 30}),
            obj(401, "Port", {"node.id": 40}),
            self.link(501, 10, 101, 20, 201),
            self.link(502, 30, 301, 10, 101),
            self.link(503, 20, 202, 40, 401),
        ]

    def link(
        self, id: int, output_node: int, output_result: int, input_node: int, input_entry: int
    ) -> dict[str, Any]:
        return {
            "id": id,
            "type": "PipeWire:Interface:Link",
            "info": {
                "output-node-id": output_node,
                "output-port-id": output_result,
                "input-node-id": input_node,
                "input-port-id": input_entry,
            },
        }

    def test_identity_properties_driver_and_serial(self) -> None:
        listing = self.objects()
        self.assertEqual(self.ns["awake_source"](listing, 1), (10, 700))
        self.assertEqual(self.ns["serials_awake"], {1: 700})
        listing[1]["info"]["props"]["node.always-process"] = "true"
        listing[1]["info"]["props"]["node.pause-on-idle"] = "true"
        self.assertEqual(self.ns["awake_source"](listing, 1), (10, 700))
        listing = self.objects(2)
        listing[1]["info"]["props"]["node.always-process"] = "false"
        self.assertEqual(self.ns["awake_source"](listing, 2), (10, 700))

    def test_rejects_booleans_ambiguous_pid_false_driver_absent_and_replacement(self) -> None:
        for property, input_value in [
            ("node.always-process", "yes"),
            ("node.pause-on-idle", "false"),
            ("object.serial", None),
        ]:
            listing = self.objects()
            listing[1]["info"]["props"][property] = input_value
            with self.subTest(property=property), self.assertRaises(RuntimeError):
                self.ns["awake_source"](listing, 1)
        listing = self.objects()
        listing[0]["info"]["props"]["pipewire.sec.pid"] = 999
        listing[1]["info"]["props"]["application.process.id"] = 111
        with self.assertRaises(RuntimeError):
            self.ns["awake_source"](listing, 1)
        with self.assertRaises(RuntimeError):
            self.ns["awake_source"]([o for o in self.objects() if o["id"] != 12], 1)
        self.ns["awake_source"](self.objects(), 1)
        listing = self.objects()
        listing[1]["info"]["props"]["object.serial"] = 701
        with self.assertRaises(RuntimeError):
            self.ns["awake_source"](listing, 1)

    def test_selection_of_edges_includes_input_and_output_own_without_foreign(self) -> None:
        self.assertEqual(self.ns["node_links"](self.objects(), 10), [(101, 201), (301, 101)])
        with self.assertRaises(RuntimeError):
            self.ns["node_links"]([{"id": 1, "type": "PipeWire:Interface:Link", "info": {}}], 10)

    def prepare_outcome(self, swap_values: bool = False, no_remove: bool = False) -> dict[str, Any]:
        current_status = {"lista": self.objects(), "llamadas": [], "reloj": 0.0, "snapshots": 0}
        self.ns["awake_source"](current_status["lista"], 1)

        def objects(greatest: int) -> list[Any]:
            self.assertGreater(greatest, 0)
            current_status["snapshots"] += 1
            return current_status["lista"]

        def reader_command(args: list[str], greatest: float) -> None:
            self.assertGreater(greatest, 0)
            self.assertEqual(args[:2], ["pw-link", "-d"])
            couple = tuple(map(int, args[2:]))
            current_status["llamadas"].append(couple)
            self.assertIn(couple, [(101, 201), (301, 101)])
            if not no_remove:
                current_status["lista"] = [
                    o
                    for o in current_status["lista"]
                    if not (
                        o["type"].endswith(":Link")
                        and (o["info"]["output-port-id"], o["info"]["input-port-id"]) == couple
                    )
                ]
            if swap_values:
                current_status["lista"][1]["info"]["props"]["object.serial"] = 701

        self.ns.update(objects=objects, reader_command=reader_command)
        return current_status

    def execute(self, current_status: dict[str, Any]) -> None:
        with (
            mock.patch.object(time, "monotonic", side_effect=lambda: current_status["reloj"]),
            mock.patch.object(
                time,
                "sleep",
                side_effect=lambda dt: current_status.update(reloj=current_status["reloj"] + dt),
            ),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.ns["disconnect_links"](1)

    def test_unlinks_only_own_and_saves_before_after_before_gate(self) -> None:
        current_status = self.prepare_outcome()
        self.execute(current_status)
        self.assertEqual(current_status["llamadas"], [(101, 201), (301, 101)])
        self.assertEqual(current_status["snapshots"], 3)
        self.assertTrue((self.runtime / "salida-desenlazada-1").exists())
        previous = json.loads((self.root / "evidencia-1-antes.json").read_text())
        later = json.loads((self.root / "evidencia-1-despues.json").read_text())
        self.assertEqual(previous["serial"], later["serial"])
        self.assertEqual(self.ns["node_links"](previous["objetos"], 10), [(101, 201), (301, 101)])
        self.assertEqual(self.ns["node_links"](later["objetos"], 10), [])
        self.assertTrue(any(o["id"] == 503 for o in later["objetos"]))

    def test_node_replaced_no_opens_gate(self) -> None:
        current_status = self.prepare_outcome(swap_values=True)
        with self.assertRaises(RuntimeError):
            self.execute(current_status)
        self.assertFalse((self.runtime / "salida-desenlazada-1").exists())

    def test_timeout_no_opens_gate_and_no_touches_edges_foreign(self) -> None:
        current_status = self.prepare_outcome(no_remove=True)
        with self.assertRaises(RuntimeError):
            self.execute(current_status)
        self.assertLessEqual(current_status["reloj"], 10.0)
        self.assertFalse((self.runtime / "salida-desenlazada-1").exists())
        self.assertTrue(all(couple == (101, 201) for couple in current_status["llamadas"]))

    def test_control_positive_negative_order_duplicate_windows(self) -> None:
        validate_value = self.ns["validate_awake_control"]
        with self.assertRaises(RuntimeError):
            validate_value(1, 1, 5, 10)
        self.ns["detached"] = {1, 2}
        for args in [(1, 1, 5, 0), (1, 0, 5, 10), (1, 1, 4, 10), (2, 0, 5, 1)]:
            with self.subTest(args=args), self.assertRaises(RuntimeError):
                validate_value(*args)
        validate_value(1, 1, 5, 10)
        validate_value(2, 0, 5, 0)
        self.assertEqual(self.ns["awake_verified"], {1, 2})
        with self.assertRaises(RuntimeError):
            validate_value(1, 1, 5, 10)

    def test_evidence_exclusive_rejects_clobber_and_path_relative(self) -> None:
        store_value = self.ns["save_awake_evidence"]
        with contextlib.redirect_stdout(io.StringIO()):
            store_value(self.objects(), 1, "antes", 10, 700)
        with self.assertRaises(ValueError):
            store_value(self.objects(), 1, "antes", 10, 700)
        with (
            mock.patch.dict(os.environ, {"BLINDTEXT_EVIDENCIA_DESPIERTA": "relativo"}),
            self.assertRaises(ValueError),
        ):
            store_value(self.objects(), 2, "antes", 10, 700)


if __name__ == "__main__":
    unittest.main()
