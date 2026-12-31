#!/usr/bin/env python3
"""Simulación udev257: dos uinput propios sin eventos y reglas privadas.
No acredita acceso efectivo. PROGRAM/IMPORT de reglas del sistema pueden ejecutar
programas; el namespace de montajes no promete aislamiento global de sus efectos.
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
        "/dev/uinput no es 10:223",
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
        "nombre de regla fuera de 90-*.rules",
    )
    existing_items = [str(d / object_name) for d in DIRECTORIES if os.path.lexists(d / object_name)]
    require(not existing_items, "homónimo preexistente: " + ", ".join(existing_items))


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
        "FD no es uinput 10:223",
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
    require(len(setup) == 92, "uinput_setup distinto de 92 bytes")
    fcntl.ioctl(fd, 0x405C5503, setup)  # UI_DEV_SETUP; sin eventos input_event.
    fcntl.ioctl(fd, 0x5501)  # UI_DEV_CREATE.
    device["creado"] = True
    buffer = bytearray(64)
    fcntl.ioctl(fd, 0x8040552C, buffer, True)  # UI_GET_SYSNAME(64).
    require(0 in buffer and buffer.index(0) < 63, "sysname truncado")
    sysname = bytes(buffer).split(b"\0", 1)[0].decode("ascii")
    require(re.fullmatch(r"input[0-9]+", sysname), "sysname inesperado")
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
        require(len(candidates) <= 1, "más de un event por dispositivo propio")
        return candidates[0].name if candidates else None

    input_event = wait_until_ready(node, "event propio no publicado en dos segundos")
    return {
        "clase": class_kind,
        "sysname": sysname,
        "evento": input_event,
        "nombre": object_name,
        "devnum": (file_path / input_event / "dev").read_text().strip(),
    }


def validate_cases(cases: list[Any]) -> list[Any]:
    require(
        len(cases) == 2 and [c["clase"] for c in cases] == ["teclado", "raton"], "casos no propios"
    )
    outcome = []
    for use_case in cases:
        require(
            re.fullmatch(r"input[0-9]+", use_case["sysname"])
            and re.fullmatch(r"event[0-9]+", use_case["evento"]),
            "identificadores inválidos",
        )
        file_path = Path("/sys/devices/virtual/input") / use_case["sysname"]
        syspath = file_path / use_case["evento"]
        require(
            file_path.joinpath("name").read_text().strip() == use_case["nombre"]
            and use_case["nombre"].startswith("blindtext-regla-"),
            "identidad propia cambió",
        )
        require(
            Path("/sys/class/input", use_case["evento"]).resolve(strict=True) == syspath
            and syspath.joinpath("dev").read_text().strip() == use_case["devnum"],
            "devpath cambió",
        )
        current_status = (Path("/dev/input") / use_case["evento"]).stat(follow_symlinks=False)
        require(
            stat.S_ISCHR(current_status.st_mode)
            and f"{os.major(current_status.st_rdev)}:{os.minor(current_status.st_rdev)}"
            == use_case["devnum"],
            "nodo no corresponde",
        )
        outcome.append(
            {
                "clase": use_case["clase"],
                "ruta": str(syspath),
                "nodo": "/dev/input/" + use_case["evento"],
            }
        )
    path_uinput = Path("/sys/dev/char/10:223").resolve(strict=True)
    require(str(path_uinput) == "/sys/devices/virtual/misc/uinput", "devpath uinput inesperado")
    return outcome + [{"clase": "uinput", "ruta": str(path_uinput), "nodo": "/dev/uinput"}]


# Read the number of a traced assignment, which may come after the name of its group.
def assigned_number(assignment: dict[str, str]) -> int:
    value = assignment["valor"]
    gid = re.search(r"\(([0-9]+)\)$", value)
    return int(gid[1] if gid else value, 10 if assignment["campo"] == "GROUP" else 8)


# Los permisos que pidió la regla propia, que son también los últimos.
def check_permissions(
    own_properties: list[dict[str, Any]], final_items: dict[str, Any], expected: dict[str, int]
) -> None:
    for data_field, anticipated in expected.items():
        own = [t for t in own_properties if t["campo"] == data_field]
        require(own, "sin asignación propia " + data_field)
        # a later rule must not hide that the candidate asks for something else
        for origin, assignment in (("propia", own[-1]), ("última", final_items[data_field])):
            require(
                assigned_number(assignment) == anticipated,
                f"{origin} {data_field} no coincide: {assignment}",
            )


# El dispositivo es el del caso, y su clase también.
def check_device(properties: dict[str, str], use_case: dict[str, Any]) -> None:
    require(
        properties.get("DEVPATH") == use_case["ruta"].removeprefix("/sys")
        and properties.get("DEVNAME") == use_case["nodo"],
        "propiedades de otro dispositivo",
    )
    if use_case["clase"] in ("teclado", "raton"):
        require(
            (properties.get("ID_INPUT_KEYBOARD") == "1") == (use_case["clase"] == "teclado"),
            "clasificación ID_INPUT_KEYBOARD incorrecta",
        )


# Lee lo que contestó udevadm. `permitted` es el grupo que da la regla, si tiene que estar cargada.
def analyze(
    answers: tuple[str, str],
    use_case: dict[str, Any],
    candidate_option: Path,
    permitted: int | None,
) -> dict[str, Any]:
    stdout, stderr = answers
    properties = dict(re.findall(r"^\s*([A-Z][A-Z0-9_]*)=(.*)$", stdout, re.MULTILINE))
    loaded_items = re.findall(r"Reading rules file: (\S+)", stderr)
    require(loaded_items, "no se registraron reglas cargadas")
    homonymous = [r for r in loaded_items if Path(r).name == candidate_option.name]
    require(
        homonymous == ([] if permitted is None else [str(candidate_option)]),
        "LOAD ausente/inesperado u homónimo",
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
        require(not own_properties, "la candidata asignó permisos al ratón")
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
            "namespace no es privado respecto al padre",
        )
        outcome["namespace_hijo"] = ns
        require(RULES.is_dir() and not RULES.is_symlink(), "falta rules.d real, no se crea en host")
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
            require(rc == 0, "mount tmpfs falló")
            mounted = True
            shutil.copytree(value_copy, RULES, dirs_exist_ok=True, symlinks=True)
            assembly = [
                l
                for l in Path("/proc/self/mountinfo").read_text().splitlines()
                if l.split()[4] == str(RULES) and " - tmpfs " in l
            ]
            require(assembly, "rules.d no está en tmpfs privado")
            outcome["montaje"] = assembly
            for phase in ("control", "candidata"):
                if phase == "candidata":
                    with candidate_option.open("xb") as file_item:
                        os.fchmod(file_item.fileno(), 0o644)
                        file_item.write(base64.b64decode(data["contenido"], validate=True))
                    rc, _, _ = reader_command(
                        ["udevadm", "verify", str(candidate_option)], output_result, "verify"
                    )
                    require(rc == 0, "udevadm verify rechazó candidata")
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
                            require(rc == 0, "udevadm test terminó con error")
                            registration["ok"] = True
                        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                            registration["error"] = str(error)
            require(all(c["ok"] for c in outcome["casos"]), "una o más simulaciones fallaron")
            outcome["ok"] = True
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        outcome["error"] = str(error)
    finally:
        if mounted:
            try:
                rc, _, _ = reader_command(["umount", str(RULES)], output_result, "umount")
                require(rc == 0, "umount falló; namespace termina al salir")
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                outcome.update(ok=False, error_desmontaje=str(error))
    return outcome


# Quita los dispositivos propios y espera que se vayan. Da lo que no se pudo.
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
                lambda file_path=file_path: not file_path.exists(), "dispositivo propio no retirado"
            )
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            faults.append(str(error))
    return faults


# El nodo de uinput queda como estaba.
def check_uinput(before: dict[str, Any], outcome: dict[str, Any]) -> None:
    try:
        outcome["uinput_despues"] = metadata()
        require(
            before == outcome["uinput_despues"],
            "metadata uinput cambió; no se restaura automáticamente",
        )
    except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
        outcome.update(ok=False, error_metadata=str(error))


# Lee la regla sin esperar a quien escriba una tubería, y nada más que lo que puede medir.
def read_rule(rule_set: Path) -> bytes:
    with os.fdopen(os.open(rule_set, os.O_RDONLY | os.O_NONBLOCK), "rb") as source:
        require(stat.S_ISREG(os.fstat(source.fileno()).st_mode), "la regla no es un archivo")
        contents = source.read(65537)
    require(0 < len(contents) <= 65536, "regla vacía o demasiado grande")
    return contents


# Prueba la regla en un espacio de archivos aparte, con dispositivos propios.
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
    require(rc == 0 and re.match(r"257(?:[.\s]|$)", version.strip()), "solo udev257 revisado")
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
    require(rc == 0 and outcome["prueba"]["ok"], "child de pruebas falló")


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
        "Simulación completada; no acredita acceso efectivo."
        if outcome["ok"]
        else "Prueba fallida; revisar resultado.json y logs."
    )
    return 0 if outcome["ok"] else 1


if __name__ == "__main__":

    def cancel(_signal: int, _frame: FrameType | None) -> Never:
        raise InterruptedError("prueba interrumpida")

    signal.signal(signal.SIGTERM, cancel)
    if sys.argv[1:] == ["--hijo"]:
        current_status = child(json.load(sys.stdin))
        print(json.dumps(current_status, ensure_ascii=False))
        sys.exit(0 if current_status["ok"] else 1)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--regla", required=True, dest="rule_set")
    parser.add_argument(
        "--salida", required=True, help="directorio nuevo exclusivo para logs", dest="output_result"
    )
    sys.exit(parent_node(parser.parse_args()))
