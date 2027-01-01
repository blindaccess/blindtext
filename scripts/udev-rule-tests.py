#!/usr/bin/env python3
"""Simulation with udev257: two uinput devices of its own, without events, and private rules.
It does not prove real access. PROGRAM/IMPORT of the rules of the system may run programs, and the
namespace of mounts does not promise that their effects stay inside.
"""

import argparse
import base64
import fcntl
import grp
import hashlib
import json
import os
import platform
import re
import shutil
import signal
import stat
import struct
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from types import FrameType
from typing import Any, Never

RULES = Path("/run/udev/rules.d")
DIRECTORIES = [
    Path(p)
    for p in (
        "/etc/udev/rules.d",
        "/run/udev/rules.d",
        "/usr/local/lib/udev/rules.d",
        "/usr/lib/udev/rules.d",
        "/lib/udev/rules.d",
    )
]
ENVIRONMENT = dict(os.environ, LC_ALL="C", SYSTEMD_COLORS="0", SYSTEMD_LOG_LEVEL="debug")
ASSIGNMENT = re.compile(r"(/\S+\.rules):(\d+)\s+(GROUP|MODE)\s+(\S+)\s*$")


def require(condition: bool | re.Match[str] | list[str] | None, detail: str) -> None:
    if not condition:
        raise RuntimeError(detail)


def store_value(file_path: Path, accessible_object: dict[str, bool]) -> None:
    file_path.write_text(json.dumps(accessible_object, ensure_ascii=False, indent=2) + "\n")


def reader_command(
    call_arguments: list[str],
    output_result: Path,
    object_name: str,
    input_entry: str | None = None,
    upper_bound: int = 20,
) -> tuple[Any, Any, Any]:
    procedure = subprocess.Popen(
        call_arguments,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=ENVIRONMENT,
        start_new_session=True,
    )
    try:
        stdout, stderr = procedure.communicate(input_entry, timeout=upper_bound)
    except BaseException:
        try:
            os.killpg(procedure.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            stdout, stderr = procedure.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(procedure.pid, signal.SIGKILL)
            stdout, stderr = procedure.communicate()
        (output_result / (object_name + ".stdout.log")).write_text(stdout)
        (output_result / (object_name + ".stderr.log")).write_text(stderr)
        raise
    (output_result / (object_name + ".stdout.log")).write_text(stdout)
    (output_result / (object_name + ".stderr.log")).write_text(stderr)
    store_value(
        output_result / (object_name + ".comando.json"),
        {"argv": call_arguments, "retorno": procedure.returncode},
    )
    return procedure.returncode, stdout, stderr


def metadata() -> dict[str, Any]:
    current_status = Path("/dev/uinput").stat(follow_symlinks=False)
    require(
        stat.S_ISCHR(current_status.st_mode)
        and os.major(current_status.st_rdev) == 10
        and os.minor(current_status.st_rdev) == 223,
        "/dev/uinput is not 10:223",
    )
    return {
        "uid": current_status.st_uid,
        "gid": current_status.st_gid,
        "modo": oct(stat.S_IMODE(current_status.st_mode)),
        "inode": current_status.st_ino,
        "dev": current_status.st_dev,
        "rdev": current_status.st_rdev,
        "xattrs": {
            k: os.getxattr("/dev/uinput", k, follow_symlinks=False).hex()
            for k in sorted(os.listxattr("/dev/uinput", follow_symlinks=False))
        },
    }


def without_homonyms(object_name: str) -> None:
    require(
        re.fullmatch(r"90-[A-Za-z0-9_.-]+\.rules", object_name),
        "the name of the rule is not of 90-*.rules",
    )
    existing_items = [str(d / object_name) for d in DIRECTORIES if os.path.lexists(d / object_name)]
    require(
        not existing_items, "one with the same name was already there: " + ", ".join(existing_items)
    )


def wait_until_ready(case: Callable[..., Any], detail: str) -> object:
    end_point = time.monotonic() + 2
    while time.monotonic() < end_point:
        outcome = case()
        if outcome:
            return outcome
        time.sleep(0.01)
    raise RuntimeError(detail)


def make(class_kind: str, devices: list[Any]) -> dict[str, Any]:
    fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK | os.O_CLOEXEC | os.O_NOFOLLOW)
    device = {"fd": fd, "creado": False, "sysname": None}
    devices.append(device)
    current_status = os.fstat(fd)
    require(
        stat.S_ISCHR(current_status.st_mode) and current_status.st_rdev == os.makedev(10, 223),
        "the FD is not uinput 10:223",
    )
    fcntl.ioctl(fd, 0x40045564, 1)  # UI_SET_EVBIT(EV_KEY), argumento escalar.
    for source_code in range(1, 32) if class_kind == "teclado" else [0x110]:
        fcntl.ioctl(fd, 0x40045565, source_code)  # UI_SET_KEYBIT.
    if class_kind == "raton":
        fcntl.ioctl(fd, 0x40045564, 2)  # EV_REL.
        for coordinate_axis in (0, 1):
            fcntl.ioctl(fd, 0x40045566, coordinate_axis)  # REL_X, REL_Y.
    object_name = f"blindtext-regla-{os.getpid()}-{time.monotonic_ns()}-{class_kind}"
    setup = struct.pack("=HHHH80sI", 6, 0, 0, 1, object_name.encode(), 0)
    require(len(setup) == 92, "uinput_setup is not of 92 bytes")
    fcntl.ioctl(fd, 0x405C5503, setup)  # UI_DEV_SETUP; sin eventos input_event.
    fcntl.ioctl(fd, 0x5501)  # UI_DEV_CREATE.
    device["creado"] = True
    buffer = bytearray(64)
    fcntl.ioctl(fd, 0x8040552C, buffer, True)  # UI_GET_SYSNAME(64).
    require(0 in buffer and buffer.index(0) < 63, "sysname is cut short")
    sysname = bytes(buffer).split(b"\0", 1)[0].decode("ascii")
    require(re.fullmatch(r"input[0-9]+", sysname), "unexpected sysname")
    device["sysname"] = sysname
    file_path = Path("/sys/devices/virtual/input") / sysname

    def node() -> str | None:
        if not file_path.is_dir():
            return None
        candidates = [
            p
            for p in file_path.iterdir()
            if re.fullmatch(r"event[0-9]+", p.name) and Path("/dev/input", p.name).exists()
        ]
        require(len(candidates) <= 1, "more than one event for a device of its own")
        return candidates[0].name if candidates else None

    input_event = wait_until_ready(node, "its own event was not published in two seconds")
    return {
        "clase": class_kind,
        "sysname": sysname,
        "evento": input_event,
        "nombre": object_name,
        "devnum": (file_path / input_event / "dev").read_text().strip(),
    }


def validate_cases(cases: list[Any]) -> list[Any]:
    require(
        len(cases) == 2 and [c["clase"] for c in cases] == ["teclado", "raton"],
        "the cases are not its own",
    )
    outcome = []
    for use_case in cases:
        require(
            re.fullmatch(r"input[0-9]+", use_case["sysname"])
            and re.fullmatch(r"event[0-9]+", use_case["evento"]),
            "invalid identifiers",
        )
        file_path = Path("/sys/devices/virtual/input") / use_case["sysname"]
        syspath = file_path / use_case["evento"]
        require(
            file_path.joinpath("name").read_text().strip() == use_case["nombre"]
            and use_case["nombre"].startswith("blindtext-regla-"),
            "its own identity changed",
        )
        require(
            Path("/sys/class/input", use_case["evento"]).resolve(strict=True) == syspath
            and syspath.joinpath("dev").read_text().strip() == use_case["devnum"],
            "the devpath changed",
        )
        current_status = (Path("/dev/input") / use_case["evento"]).stat(follow_symlinks=False)
        require(
            stat.S_ISCHR(current_status.st_mode)
            and f"{os.major(current_status.st_rdev)}:{os.minor(current_status.st_rdev)}"
            == use_case["devnum"],
            "the node is another",
        )
        outcome.append(
            {
                "clase": use_case["clase"],
                "ruta": str(syspath),
                "nodo": "/dev/input/" + use_case["evento"],
            }
        )
    path_uinput = Path("/sys/dev/char/10:223").resolve(strict=True)
    require(str(path_uinput) == "/sys/devices/virtual/misc/uinput", "unexpected uinput devpath")
    return outcome + [{"clase": "uinput", "ruta": str(path_uinput), "nodo": "/dev/uinput"}]


# Read the number of a traced assignment, which may come after the name of its group.
def assigned_number(assignment: dict[str, str]) -> int:
    value = assignment["valor"]
    gid = re.search(r"\(([0-9]+)\)$", value)
    return int(gid[1] if gid else value, 10 if assignment["campo"] == "GROUP" else 8)


# The permissions that its own rule asked for, which are also the last ones.
def check_permissions(
    own_properties: list[dict[str, Any]], final_items: dict[str, Any], expected: dict[str, int]
) -> None:
    for data_field, anticipated in expected.items():
        own = [t for t in own_properties if t["campo"] == data_field]
        require(own, "without its own assignment " + data_field)
        # a later rule must not hide that the candidate asks for something else
        for origin, assignment in (("propia", own[-1]), ("last", final_items[data_field])):
            require(
                assigned_number(assignment) == anticipated,
                f"{origin} {data_field} no coincide: {assignment}",
            )


# The device is that of the case, and so is its class.
def check_device(properties: dict[str, str], use_case: dict[str, Any]) -> None:
    require(
        properties.get("DEVPATH") == use_case["ruta"].removeprefix("/sys")
        and properties.get("DEVNAME") == use_case["nodo"],
        "properties of another device",
    )
    if use_case["clase"] in ("teclado", "raton"):
        require(
            (properties.get("ID_INPUT_KEYBOARD") == "1") == (use_case["clase"] == "teclado"),
            "wrong ID_INPUT_KEYBOARD class",
        )


# Reads the answer of udevadm. `permitted` is the group that the rule gives, if it has to be loaded.
def analyze(
    answers: tuple[str, str],
    use_case: dict[str, Any],
    candidate_option: Path,
    permitted: int | None,
) -> dict[str, Any]:
    stdout, stderr = answers
    properties = dict(re.findall(r"^\s*([A-Z][A-Z0-9_]*)=(.*)$", stdout, re.MULTILINE))
    loaded_items = re.findall(r"Reading rules file: (\S+)", stderr)
    require(loaded_items, "no loaded rules were recorded")
    homonymous = [r for r in loaded_items if Path(r).name == candidate_option.name]
    require(
        homonymous == ([] if permitted is None else [str(candidate_option)]),
        "LOAD is missing, unexpected or of the same name",
    )
    check_device(properties, use_case)
    traces = [
        {"regla": m[1], "linea": int(m[2]), "campo": m[3], "valor": m[4]}
        for text_line in stderr.splitlines()
        if (m := ASSIGNMENT.search(text_line))
    ]
    own_properties = [t for t in traces if t["regla"] == str(candidate_option)]
    final_items = {
        data_field: next((t for t in reversed(traces) if t["campo"] == data_field), None)
        for data_field in ("GROUP", "MODE")
    }
    if use_case["clase"] == "raton":
        require(not own_properties, "the candidate gave permissions to the mouse")
    elif permitted is not None:
        mode = 0o640 if use_case["clase"] == "teclado" else 0o620
        check_permissions(own_properties, final_items, {"GROUP": permitted, "MODE": mode})
    return {
        "propiedades": properties,
        "cargadas": loaded_items,
        "asignaciones": traces,
        "ultimas": final_items,
    }


def child(data: dict[str, Any]) -> dict[str, Any]:
    output_result = Path(data["salida"])
    outcome = {"ok": False, "casos": []}
    mounted = False
    try:
        ns = Path("/proc/self/ns/mnt").stat().st_ino
        require(
            ns != data["namespace"]
            and Path(f"/proc/{data['padre']}/ns/mnt").stat().st_ino == data["namespace"],
            "the namespace is not private from the parent",
        )
        outcome["namespace_hijo"] = ns
        require(
            RULES.is_dir() and not RULES.is_symlink(),
            "the real rules.d is missing, and it is not created on the host",
        )
        without_homonyms(data["nombre"])
        cases = validate_cases(data["casos"])
        candidate_option = RULES / data["nombre"]
        with tempfile.TemporaryDirectory(prefix="reglas-previas-", dir=output_result) as temporary:
            value_copy = Path(temporary) / "reglas"
            shutil.copytree(RULES, value_copy, symlinks=True)
            rc, _, _ = reader_command(
                [
                    "mount",
                    "-t",
                    "tmpfs",
                    "-o",
                    "mode=0755,nosuid,nodev,noexec",
                    "blindtext-reglas-prueba",
                    str(RULES),
                ],
                output_result,
                "mount",
            )
            require(rc == 0, "the mount of the tmpfs failed")
            mounted = True
            shutil.copytree(value_copy, RULES, dirs_exist_ok=True, symlinks=True)
            assembly = [
                l
                for l in Path("/proc/self/mountinfo").read_text().splitlines()
                if l.split()[4] == str(RULES) and " - tmpfs " in l
            ]
            require(assembly, "rules.d is not in the private tmpfs")
            outcome["montaje"] = assembly
            for phase in ("control", "candidata"):
                if phase == "candidata":
                    with candidate_option.open("xb") as file_item:
                        os.fchmod(file_item.fileno(), 0o644)
                        file_item.write(base64.b64decode(data["contenido"], validate=True))
                    rc, _, _ = reader_command(
                        ["udevadm", "verify", str(candidate_option)], output_result, "verify"
                    )
                    require(rc == 0, "udevadm verify refused the candidate")
                for use_case in cases:
                    for action_event in ("add", "change"):
                        object_name = f"{phase}-{use_case['clase']}-{action_event}"
                        rc, stdout, stderr = reader_command(
                            ["udevadm", "test", "--action=" + action_event, use_case["ruta"]],
                            output_result,
                            object_name,
                        )
                        registration = {"nombre": object_name, "retorno": rc, "ok": False}
                        outcome["casos"].append(registration)
                        try:
                            registration.update(
                                analyze(
                                    (stdout, stderr),
                                    use_case,
                                    candidate_option,
                                    data["gid"] if phase == "candidata" else None,
                                )
                            )
                            require(rc == 0, "udevadm test ended with an error")
                            registration["ok"] = True
                        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                            registration["error"] = str(error)
            require(all(c["ok"] for c in outcome["casos"]), "one or more simulations failed")
            outcome["ok"] = True
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        outcome["error"] = str(error)
    finally:
        if mounted:
            try:
                rc, _, _ = reader_command(["umount", str(RULES)], output_result, "umount")
                require(rc == 0, "the umount failed; the namespace ends on exit")
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                outcome.update(ok=False, error_desmontaje=str(error))
    return outcome


# Removes its own devices and waits until they are gone. Gives what could not be done.
def remove_devices(devices: list[dict[str, Any]]) -> list[str]:
    faults = []
    for device in reversed(devices):
        try:
            if device["creado"]:
                fcntl.ioctl(device["fd"], 0x5502)  # UI_DEV_DESTROY.
        except OSError as error:
            faults.append(str(error))
        finally:
            try:
                os.close(device["fd"])
            except OSError as error:
                faults.append(str(error))
    for file_path in (
        Path("/sys/devices/virtual/input") / device["sysname"]
        for device in devices
        if device["sysname"]
    ):
        try:
            wait_until_ready(
                lambda file_path=file_path: not file_path.exists(), "its own device was not removed"
            )
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            faults.append(str(error))
    return faults


# The uinput node stays as it was.
def check_uinput(before: dict[str, Any], outcome: dict[str, Any]) -> None:
    try:
        outcome["uinput_despues"] = metadata()
        require(
            before == outcome["uinput_despues"],
            "the metadata of uinput changed; it is not restored by itself",
        )
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        outcome.update(ok=False, error_metadata=str(error))


# Reads the rule without waiting for the writer of a pipe, and no more than it can measure.
def read_rule(rule_set: Path) -> bytes:
    with os.fdopen(os.open(rule_set, os.O_RDONLY | os.O_NONBLOCK), "rb") as source:
        require(stat.S_ISREG(os.fstat(source.fileno()).st_mode), "the rule is not a file")
        contents = source.read(65537)
    require(0 < len(contents) <= 65536, "the rule is empty or too large")
    return contents


# Tests the rule in a namespace of files apart, with its own devices.
def simulate(rule_set: Path, output_result: Path, outcome: dict[str, Any], devices: list) -> None:
    object_group = grp.getgrnam("blindtext")
    outcome["grupo_existente"] = {
        "nombre": object_group.gr_name,
        "gid": object_group.gr_gid,
        "miembros_declarados": object_group.gr_mem,
    }
    without_homonyms(rule_set.name)
    contents_value = read_rule(rule_set)
    rc, version, _ = reader_command(["udevadm", "--version"], output_result, "version")
    require(rc == 0 and re.match(r"257(?:[.\s]|$)", version.strip()), "only udev257 was reviewed")
    outcome["uinput_antes"] = metadata()
    cases = [make(class_kind, devices) for class_kind in ("teclado", "raton")]
    outcome["dispositivos_propios"] = cases
    data = {
        "salida": str(output_result),
        "padre": os.getpid(),
        "namespace": Path("/proc/self/ns/mnt").stat().st_ino,
        "gid": object_group.gr_gid,
        "nombre": rule_set.name,
        "contenido": base64.b64encode(contents_value).decode(),
        "casos": cases,
    }
    outcome["namespace_padre"] = data["namespace"]
    outcome["sha256_regla"] = hashlib.sha256(contents_value).hexdigest()
    order = ["unshare", "--mount", "--propagation", "private"]
    order += [sys.executable, str(Path(__file__).resolve()), "--hijo"]
    rc, stdout, _ = reader_command(order, output_result, "hijo", json.dumps(data), 60)
    outcome["prueba"] = json.loads(stdout)
    require(rc == 0 and outcome["prueba"]["ok"], "the child of the tests failed")


def parent_node(call_arguments: argparse.Namespace) -> int:
    output_result = Path(call_arguments.output_result).absolute()
    output_created = False
    outcome = {"ok": False, "simulacion": True, "acceso_efectivo_acreditado": False}
    devices = []
    try:
        require(
            os.geteuid() == 0
            and platform.system() == "Linux"
            and platform.machine() in ("x86_64", "aarch64"),
            "requiere root Linux64 x86_64/aarch64",
        )
        output_result.mkdir(mode=0o700, parents=False, exist_ok=False)
        output_created = True
        rule_set = Path(call_arguments.rule_set).resolve(strict=True)
        simulate(rule_set, output_result, outcome, devices)
        outcome["ok"] = True
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        outcome["error"] = str(error)
    finally:
        if faults := remove_devices(devices):
            outcome.update(ok=False, errores_limpieza=faults)
        if "uinput_antes" in outcome:
            check_uinput(outcome["uinput_antes"], outcome)
        if output_created:
            store_value(output_result / "resultado.json", outcome)
    print(json.dumps(outcome, ensure_ascii=False))
    print(
        "Simulation complete; it does not prove real access."
        if outcome["ok"]
        else "The test failed; see resultado.json and the logs."
    )
    return 0 if outcome["ok"] else 1


if __name__ == "__main__":

    def cancel(_signal: int, _frame: FrameType | None) -> Never:
        raise InterruptedError("test interrupted")

    signal.signal(signal.SIGTERM, cancel)
    if sys.argv[1:] == ["--hijo"]:
        current_status = child(json.load(sys.stdin))
        print(json.dumps(current_status, ensure_ascii=False))
        sys.exit(0 if current_status["ok"] else 1)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--regla", required=True, dest="rule_set")
    parser.add_argument(
        "--salida", required=True, help="new folder only for the logs", dest="output_result"
    )
    sys.exit(parent_node(parser.parse_args()))
