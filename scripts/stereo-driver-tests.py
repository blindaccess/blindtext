import ast
import contextlib
import io
import json
import os
import signal
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from typing import IO, Any
from unittest import mock

PATH_SCRIPT = (
    Path(sys.argv.pop(1))
    if len(sys.argv) > 1
    else Path(__file__).with_name("pipewire-output-tests.sh")
)
SCRIPT = PATH_SCRIPT.read_text()
PARSER = SCRIPT.split("<<'PY_ESTEREO'\n", 1)[1].split("\nPY_ESTEREO\n", 1)[0]
MAIN = SCRIPT.split("<<'PY'\n", 1)[1].split("\nPY\n", 1)[0]
compile(PARSER, "estereo_parser.py", "exec")
compile(MAIN, "verificar.py", "exec")
parser = {"__name__": "parser_fixture"}
exec(PARSER, parser)  # noqa: S102 # the code is of this repository


class Process:
    pid = 444
    returncode = None

    def poll(self) -> int | None:
        return self.returncode

    def send_signal(self, number: int) -> None:
        self.event_signal = number

    def wait(self, timeout: float | None) -> int:
        self.returncode = 0
        return 0

    def kill(self) -> None:
        self.returncode = -9


class TestsDriver(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="driver-estereo-")
        self.addCleanup(self.temporary.cleanup)
        self.runtime = Path(self.temporary.name).resolve() / "runtime"
        self.runtime.mkdir()
        self.commands = []
        self.procedure = Process()
        self.file_path = Path(self.temporary.name).resolve() / "captura.raw"
        self.file_path.write_bytes(b"")
        self.registration = (Path(self.temporary.name).resolve() / "captura.log").open("xb")
        self.addCleanup(self.registration.close)
        self.cap = {
            "proceso": self.procedure,
            "ruta": self.file_path,
            "registro": self.registration,
            "nombre": "blindtext.prueba.captura.1",
            "ciclo": 1,
            "fase_a": False,
            "fase_b": False,
        }
        self.ns = {
            "Path": Path,
            "os": os,
            "signal": signal,
            "subprocess": subprocess,
            "time": time,
            "analyze_stereo": parser["analyze_stereo"],
            "MAX_FRAMES": parser["MAX_FRAMES"],
            "sys": sys,
            "json": json,
            "runtime": self.runtime,
            "capture": self.cap,
            "captures_verified": set(),
            "test_stereo": True,
            "test_speech": False,
            "test_awake": False,
            "frequencies_speech": {},
            "pid_rust": 111,
            "configured_values": set(),
            "reader_command": lambda args: self.commands.append(args),
        }
        names = {
            "require",
            "properties",
            "integer",
            "select_ports",
            "capture_data",
            "probe_capture",
            "close_capture",
            "show_capture_error",
            "start_capture",
            "validate_profile_path",
            "current_links",
            "associate",
        }
        tree = ast.parse(MAIN)
        functions = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in names]
        self.assertEqual(len(functions), len(names))
        exec(compile(ast.Module(body=functions, type_ignores=[]), "helpers", "exec"), self.ns)  # noqa: S102 # the code is of this repository

    def bundle_files(self, pairs: list[Any]) -> bytes:
        return b"".join(struct.pack("<ff", *couple) for couple in pairs)

    def objects(self) -> list[dict[str, Any]]:
        def obj(id: int, value_type: str, props: dict[str, Any], **extra: object) -> dict[str, Any]:
            return {
                "id": id,
                "type": "PipeWire:Interface:" + value_type,
                "info": dict(props=props, **extra),
            }

        output_result = [
            obj(80, "Client", {"pipewire.sec.pid": 111}),
            obj(88, "Client", {"pipewire.sec.pid": 444}),
            obj(
                10,
                "Node",
                {
                    "node.name": "blindtext",
                    "client.id": 80,
                    "node.latency": "128/48000",
                    "media.name": "blindtext",
                    "media.category": "Playback",
                    "media.role": "Accessibility",
                    "node.autoconnect": True,
                },
            ),
            obj(12, "Node", {"node.name": "blindtext.audio.nulo", "media.class": "Audio/Sink"}),
            obj(13, "Node", {"node.name": self.cap["nombre"], "client.id": 88}),
        ]
        for node, direction_value, pairs in [
            (10, "output", [(101, "FL"), (102, "FR")]),
            (12, "input", [(201, "FL"), (202, "FR")]),
            (13, "input", [(301, "FL"), (302, "FR")]),
        ]:
            output_result.extend(
                obj(
                    id,
                    "Port",
                    {"node.id": node, "audio.channel": audio_channel},
                    direction=direction_value,
                )
                for id, audio_channel in pairs
            )
        return output_result

    def test_links_separate_both_channels_and_capture_downstream(self) -> None:
        self.assertEqual(
            self.ns["select_ports"](self.objects(), 1),
            (10, 12, [(101, 201), (102, 202), (101, 301), (102, 302)]),
        )

    def test_capture_no_accepts_pid_node_without_client_own(self) -> None:
        objects = self.objects()
        objects[1]["info"]["props"]["pipewire.sec.pid"] = 999
        objects[4]["info"]["props"]["application.process.id"] = 444
        self.assertIsNone(self.ns["select_ports"](objects, 1))

    def test_ports_missing_configure_only_nodes_own(self) -> None:
        objects = [o for o in self.objects() if not o["type"].endswith(":Port")]
        self.assertIsNone(self.ns["select_ports"](objects, 1))
        self.assertEqual([c[2] for c in self.commands], ["10", "12", "13"])
        self.assertTrue(all("channels = 2 position = [ FL FR ]" in c[-1] for c in self.commands))

    def test_gates_require_512_frames_real_and_reread_no_duplicates(self) -> None:
        a, b = parser["A"], parser["B"]
        self.file_path.write_bytes(self.bundle_files([(0.0, 0.0)] * 2 + [a] * 511))
        self.ns["probe_capture"]()
        self.assertFalse((self.runtime / "estereo-fase-a-1").exists())
        self.file_path.write_bytes(
            self.bundle_files([(0.0, 0.0)] * 2 + [a] * 512 + [b] * 511) + b"x"
        )
        self.ns["probe_capture"]()
        self.assertTrue((self.runtime / "estereo-fase-a-1").exists())
        self.assertFalse((self.runtime / "estereo-fase-b-1").exists())
        self.file_path.write_bytes(self.bundle_files([(0.0, 0.0)] * 2 + [a] * 512 + [b] * 512))
        self.ns["probe_capture"]()
        self.ns["probe_capture"]()
        self.assertTrue((self.runtime / "estereo-fase-b-1").exists())
        with contextlib.redirect_stdout(io.StringIO()):
            self.ns["close_capture"](validate_value=True)
        self.assertEqual(self.procedure.event_signal, signal.SIGINT)
        self.assertEqual(self.ns["captures_verified"], {1})
        self.assertIsNone(self.ns["capture"])
        self.assertTrue(self.registration.closed)

    def test_swap_and_channel_lost_no_open_gates(self) -> None:
        for couple in [parser["B"], (parser["A"][0], 0.0)]:
            self.file_path.write_bytes(self.bundle_files([couple] * 512))
            with self.assertRaises(ValueError):
                self.ns["probe_capture"]()
        self.assertFalse(self.cap["fase_a"])
        self.assertFalse(self.cap["fase_b"])

    def test_end_early_of_capture_fails(self) -> None:
        self.procedure.returncode = 1
        with self.assertRaises(RuntimeError):
            self.ns["probe_capture"]()

    def test_shutdown_rejects_bytes_incomplete_and_cleans(self) -> None:
        self.cap.update(fase_a=True, fase_b=True)
        self.file_path.write_bytes(
            self.bundle_files([parser["A"]] * 512 + [parser["B"]] * 512) + b"x"
        )
        with self.assertRaises(ValueError):
            self.ns["close_capture"](validate_value=True)
        self.assertIsNone(self.ns["capture"])
        self.assertTrue(self.registration.closed)
        self.assertEqual(self.ns["captures_verified"], set())

    def test_capture_persistent_opens_files_exclusive_and_stdout_raw(self) -> None:
        self.ns["capture"] = None
        name_prefix = str(Path(self.temporary.name).resolve() / "evidencia")
        call_arguments = []

        def make(args: object, **options: IO[bytes]) -> Process:
            call_arguments.append(args)
            self.assertEqual(options["stdout"].name, name_prefix + "-1.f32")
            options["stdout"].write(b"pcm")
            return self.procedure

        with (
            mock.patch.dict(os.environ, {"BLINDTEXT_CAPTURA_ESTEREO": name_prefix}),
            mock.patch.object(os, "access", return_value=True),
            mock.patch.object(subprocess, "Popen", side_effect=make),
        ):
            self.ns["start_capture"](1)
        self.assertEqual(call_arguments[0][-1], "-")
        self.assertEqual(Path(name_prefix + "-1.f32").read_bytes(), b"pcm")
        self.assertTrue(Path(name_prefix + "-1.log").exists())
        with contextlib.redirect_stderr(io.StringIO()):
            self.ns["close_capture"]()
        self.ns["capture"] = None
        with (
            mock.patch.dict(os.environ, {"BLINDTEXT_CAPTURA_ESTEREO": name_prefix}),
            mock.patch.object(os, "access", return_value=True),
            self.assertRaises(ValueError),
        ):
            self.ns["start_capture"](1)
        self.assertEqual(Path(name_prefix + "-1.f32").read_bytes(), b"pcm")

    def test_prefix_rejects_relative_and_parent_no_canonical(self) -> None:
        self.ns["capture"] = None
        for name_prefix in [
            "relativo",
            str(Path(self.temporary.name).resolve() / ".." / "invalido"),
        ]:
            with (
                mock.patch.dict(os.environ, {"BLINDTEXT_CAPTURA_ESTEREO": name_prefix}),
                mock.patch.object(os, "access", return_value=True),
                self.assertRaises(ValueError),
            ):
                self.ns["start_capture"](1)

    def test_sigint_own_allows_state_one_without_admit_death_previous(self) -> None:
        self.cap.update(fase_a=True, fase_b=True)
        self.file_path.write_bytes(self.bundle_files([parser["A"]] * 512 + [parser["B"]] * 512))

        def complete(timeout: float | None) -> int:
            self.procedure.returncode = 1
            return 1

        self.procedure.wait = complete
        with contextlib.redirect_stdout(io.StringIO()):
            self.ns["close_capture"](validate_value=True)
        self.assertEqual(self.ns["captures_verified"], {1})
        self.ns["capture"] = self.cap
        self.ns["captures_verified"] = set()
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(RuntimeError):
            self.ns["close_capture"](validate_value=True)
        self.assertEqual(self.ns["captures_verified"], set())

    def test_error_sample_only_queue_bounded_of_log(self) -> None:
        self.registration.write(b"a" * 6000)
        self.registration.flush()
        output_result = io.StringIO()
        with contextlib.redirect_stderr(output_result):
            self.ns["show_capture_error"](self.cap)
        self.assertEqual(output_result.getvalue().count("a" * 4096), 1)
        self.assertLess(len(output_result.getvalue()), 4400)

    def prepare_link(
        self, recreate: bool = False, fail_first: bool = False, finish_work: bool = True
    ) -> dict[str, Any]:
        current_status = {
            "offset": 0,
            "conexiones": [],
            "llamadas": [],
            "snapshots": 0,
            "reloj": 0.0,
        }

        class ChildNode:
            def poll(self) -> None:
                return None

        def objects(greatest: float) -> list[dict[str, Any]]:
            self.assertGreater(greatest, 0)
            current_status["snapshots"] += 1
            output_result = self.objects()
            for accessible_object in output_result:
                if accessible_object["type"].endswith(":Port"):
                    accessible_object["id"] += current_status["offset"]
            for item_index, couple in enumerate(current_status["conexiones"]):
                output_result.append(
                    {
                        "id": 800 + item_index,
                        "type": "PipeWire:Interface:Link",
                        "info": {
                            "output-port-id": couple[0],
                            "input-port-id": couple[1],
                            "state": "active" if finish_work else "negotiating",
                        },
                    }
                )
            return output_result

        def reader_command(args: object, greatest: float) -> None:
            self.assertEqual(args[0], "pw-link")
            self.assertGreater(greatest, 0)
            couple = tuple(map(int, args[1:]))
            current_status["llamadas"].append(couple)
            if recreate and len(current_status["llamadas"]) == 1:
                current_status["offset"] = 1000
                if fail_first:
                    raise RuntimeError("No such file or directory")
                return
            current_status["conexiones"].append(couple)

        self.ns.update(
            child=ChildNode(),
            remaining=lambda greatest: greatest,
            objects=objects,
            reader_command=reader_command,
            start_capture=lambda cycle: None,
            probe_capture=lambda: None,
        )
        return current_status

    def execute_link(self, current_status: dict[str, Any]) -> None:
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
            self.ns["associate"](1)

    def test_reenumerates_after_of_each_link_and_recreation(self) -> None:
        current_status = self.prepare_link(recreate=True)
        self.execute_link(current_status)
        self.assertEqual(
            current_status["llamadas"],
            [(101, 201), (1101, 1201), (1102, 1202), (1101, 1301), (1102, 1302)],
        )
        self.assertGreaterEqual(current_status["snapshots"], 6)
        self.assertTrue((self.runtime / "salida-enlazada-1").exists())

    def test_retries_ids_new_after_error_no_such_file(self) -> None:
        current_status = self.prepare_link(recreate=True, fail_first=True)
        self.execute_link(current_status)
        self.assertEqual(len(current_status["llamadas"]), 5)
        self.assertTrue(
            all(
                output_result >= 1100 and input_entry >= 1200
                for output_result, input_entry in current_status["llamadas"][1:]
            )
        )

    def test_links_existing_no_duplicate(self) -> None:
        current_status = self.prepare_link()
        current_status["conexiones"] = [(101, 201), (102, 202), (101, 301), (102, 302)]
        self.execute_link(current_status)
        self.assertEqual(current_status["llamadas"], [])
        self.assertEqual(current_status["snapshots"], 1)

    def test_links_without_negotiate_expire_without_gate_nor_duplicates(self) -> None:
        current_status = self.prepare_link(finish_work=False)
        with self.assertRaises(RuntimeError):
            self.execute_link(current_status)
        self.assertEqual(len(current_status["llamadas"]), 4)
        self.assertLessEqual(current_status["reloj"], 10.0)
        self.assertFalse((self.runtime / "salida-enlazada-1").exists())

    def test_link_error_and_duplicates_no_enable_output(self) -> None:
        link = {
            "id": 900,
            "type": "PipeWire:Interface:Link",
            "info": {"output-port-id": 101, "input-port-id": 201, "state": "active"},
        }
        with self.assertRaises(RuntimeError):
            self.ns["current_links"]([link, link])
        self.assertEqual(self.ns["current_links"]([link]), {(101, 201): "active"})


if __name__ == "__main__":
    unittest.main()
