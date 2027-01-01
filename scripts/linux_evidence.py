#!/usr/bin/env python3
"""Local operative evidence: ties a check on Linux to its exact sources.

It does not authenticate who issues it, nor sign the results. The JSON has to come from
scripts/verify_project.sh --json after it passed. The manifest keeps a result from being used
by accident for another tree, even if only a comment changed.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import stat
import subprocess
import sys
import tempfile
from datetime import UTC, datetime
from pathlib import Path, PurePosixPath
from typing import Any

GATES = ("formato", "clippy", "arquitectura", "pruebas", "audit", "deny", "duplicación", "latencia")
FOLDERS = ("crates", "scripts", "interfaces", "recursos", "project_data", ".cargo")
DOCUMENTS = ("estandar", "referencia", "pruebas", "decisiones")
# The gate also compares with these two measurements, so changing one asks for a new run.
BASELINES = {"docs/mediciones/linea-base.toml", "docs/mediciones/linea-base-normalizacion.toml"}
FILES_DOCUMENTATION = {"docs/GLOSARIO.md", "docs/arquitectura.md", "docs/decisiones.md"} | BASELINES
EXCLUDED = {".git", "target", "targets", "__pycache__"}
SOURCE = "scripts/verify_project.sh --json"
TRUST = "operativa local; sin firma ni autenticación del emisor"


class Skipped(Exception):
    """Something is missing, or the evidence was going to be issued outside Linux."""


def path_validates(file_path: str) -> list[str]:
    if not isinstance(file_path, str) or not file_path or "\\" in file_path or "\0" in file_path:
        raise ValueError("Invalid path of a source")
    parts = file_path.split("/")
    if any(part in ("", ".", "..") for part in parts) or PurePosixPath(file_path).is_absolute():
        raise ValueError("The manifest needs relative paths that stay inside the tree")
    return parts


def in_scope(file_path: str) -> bool:
    parts = path_validates(file_path)
    if EXCLUDED.intersection(parts) or parts[-1].endswith(".pyc"):
        return False
    return (
        len(parts) == 1
        or parts[0] in FOLDERS
        or file_path in FILES_DOCUMENTATION
        or (len(parts) > 2 and parts[0] == "docs" and parts[1] in DOCUMENTS)
    )


def fingerprint_source(root: Path, file_path: str) -> str | None:
    """Opens every part of the path without following links, the parent folders too."""
    parts = path_validates(file_path)
    directory = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
    try:
        for part in parts[:-1]:
            following = os.open(
                part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory
            )
            os.close(directory)
            directory = following
        descriptor = os.open(
            parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory
        )
        with os.fdopen(descriptor, "rb") as file_item:
            mode = os.fstat(file_item.fileno()).st_mode
            if not stat.S_ISREG(mode):
                raise ValueError("Not a regular source: " + file_path)
            # Git keeps this bit, and without it a script of the gate does not run.
            fingerprint = hashlib.sha256(b"x" if mode & stat.S_IXUSR else b"-")
            for block_segment in iter(lambda: file_item.read(1024 * 1024), b""):
                fingerprint.update(block_segment)
            return fingerprint.hexdigest()
    except FileNotFoundError:
        return None
    except OSError as error:
        raise ValueError("A source cannot be read without following links: " + file_path) from error
    finally:
        os.close(directory)


def manifest(root: Path) -> dict[Any, Any]:
    try:
        procedure = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-co", "--exclude-standard", "-z"],
            capture_output=True,
            check=False,
        )
    except FileNotFoundError as error:
        raise Skipped("Git is missing, and the manifest needs it") from error
    if procedure.returncode:
        raise ValueError("The Git tree could not be listed")
    routes = sorted(set(procedure.stdout.decode("utf-8").split("\0")) - {""})
    outcome = {}
    for file_path in routes:
        if in_scope(file_path):
            fingerprint = fingerprint_source(root, file_path)
            if fingerprint is not None:
                outcome[file_path] = fingerprint
    if not outcome:
        raise ValueError("The tree of sources is empty")
    return outcome


def normalize_summary(data: object) -> dict[str, Any]:
    if not isinstance(data, dict):
        raise ValueError("The summary has to be a JSON object")  # noqa: TRY004 # who calls it expects this one
    quantities = {"pasaron": 8, "total": 8, "fallidas": 0, "salteadas": 0}
    if data.get("resultado") != "ok" or any(
        type(data.get(k)) is not int or data[k] != v for k, v in quantities.items()
    ):
        raise ValueError("The whole check on Linux is needed: 8 passed, 0 failed and 0 skipped")
    steps = data.get("pasos")
    if not isinstance(steps, list) or len(steps) != len(GATES):
        raise ValueError("The summary does not have every Linux gate")
    if any(not isinstance(step, dict) or step.get("estado") != "ok" for step in steps):
        raise ValueError("Every Linux gate has to have passed")
    names = [step.get("nombre") for step in steps]
    if any(not isinstance(object_name, str) for object_name in names) or sorted(names) != sorted(
        GATES
    ):
        raise ValueError("Each of the eight Linux gates has to be there exactly once")
    return dict(quantities, resultado="ok", pasos=[{"nombre": n, "estado": "ok"} for n in GATES])


def check_destination(root: Path, destination: Path) -> Path:
    destination = Path(os.path.abspath(destination))  # noqa: PTH100 # the links stay as they are
    if os.path.lexists(destination):
        raise ValueError("The output file already exists and stays as it is")
    try:
        relative_value = destination.relative_to(root.resolve()).as_posix()
    except ValueError:
        relative_value = None
    if relative_value is not None and in_scope(relative_value):
        raise ValueError("The evidence has to be outside the scope of its own manifest")
    resolved_entry = destination.parent.resolve() / destination.name
    try:
        relative_value = resolved_entry.relative_to(root.resolve()).as_posix()
    except ValueError:
        return destination
    if in_scope(relative_value):
        raise ValueError("The evidence cannot enter the manifest through a link")
    return destination


def save_new(destination: Path, data: dict[str, Any]) -> None:
    """Publishes the whole temporary file with an exclusive link, which replaces nothing."""
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            dir=destination.parent,
            prefix=".blindtext-evidencia-",
            delete=False,
        ) as file_item:
            temporary = Path(file_item.name)
            json.dump(data, file_item, ensure_ascii=False, indent=2)
            file_item.write("\n")
            file_item.flush()
            os.fsync(file_item.fileno())
        os.link(temporary, destination)
    except FileExistsError as error:
        raise ValueError("The output file already exists and stays as it is") from error
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


# Keep the sources as they are before the first step runs.
def note_sources(root: Path, destination: Path) -> int:
    if platform.system() != "Linux":
        raise Skipped("The Linux evidence can only be issued on Linux")
    source_items = manifest(root)
    destination.write_text(json.dumps(source_items), encoding="utf-8")
    return len(source_items)


# Say what changed between two notes of the sources.
def check_same_sources(previous: dict[str, Any], current_item: dict[Any, Any], reason: str) -> None:
    registrations = set(current_item) - set(previous)
    removals = set(previous) - set(current_item)
    changes = {
        path
        for path in current_item.keys() & previous.keys()
        if current_item[path] != previous[path]
    }
    if registrations or removals or changes:
        raise ValueError(
            f"{reason}: {len(registrations)} added, {len(removals)} removed, {len(changes)} changed"
        )


def emit(root: Path, destination: Path, summary: dict[str, Any], before: dict[str, Any]) -> int:
    if platform.system() != "Linux":
        raise Skipped("The Linux evidence can only be issued on Linux")
    summary = normalize_summary(summary)
    destination = check_destination(root, destination)
    source_items = manifest(root)
    check_same_sources(before, source_items, "The sources changed while the check ran")
    data = {
        "version": 1,
        "procedencia": {
            "sistema": "Linux",
            "fuente": SOURCE,
            "capturada_utc": datetime.now(UTC).isoformat(),
            "confianza": TRUST,
        },
        "resumen": summary,
        "manifiesto": source_items,
    }
    save_new(destination, data)
    return len(data["manifiesto"])


# Where the evidence says that it comes from, and when it was taken.
def validate_origin(origin_state: object) -> None:
    if not isinstance(origin_state, dict) or set(origin_state) != {
        "sistema",
        "fuente",
        "capturada_utc",
        "confianza",
    }:
        raise ValueError("Invalid origin of the evidence")
    declared = (origin_state["sistema"], origin_state["fuente"], origin_state["confianza"])
    if declared != ("Linux", SOURCE, TRUST):
        raise ValueError("The evidence does not declare a valid Linux origin")
    try:
        calendar_date = datetime.fromisoformat(origin_state["capturada_utc"])
        if calendar_date.utcoffset() is None:
            raise ValueError("The time of the capture has no time zone")
    except (TypeError, ValueError) as error:
        raise ValueError("Invalid date of the capture") from error


# Each source with its fingerprint.
def validate_manifest(source_items: object) -> None:
    if not isinstance(source_items, dict) or not source_items:
        raise ValueError("The manifest of the evidence is empty or invalid")
    for file_path, fingerprint in source_items.items():
        if (
            not in_scope(file_path)
            or not isinstance(fingerprint, str)
            or not re.fullmatch("[0-9a-f]{64}", fingerprint)
        ):
            raise ValueError("Invalid path or SHA256 in the manifest")


def validate_document(data: object) -> None:
    parts = {"version", "procedencia", "resumen", "manifiesto"}
    if not isinstance(data, dict) or set(data) != parts:
        raise ValueError("Invalid scheme of the evidence")
    if type(data["version"]) is not int or data["version"] != 1:
        raise ValueError("The evidence is of another version")
    validate_origin(data["procedencia"])
    if data["resumen"] != normalize_summary(data["resumen"]):
        raise ValueError("Invalid scheme of the summary of the evidence")
    validate_manifest(data["manifiesto"])


def json_without_repeated(pairs: list[tuple[str, Any]]) -> dict[Any, Any]:
    outcome = {}
    for keycode, input_value in pairs:
        if keycode in outcome:
            raise ValueError("The JSON has repeated fields")
        outcome[keycode] = input_value
    return outcome


def verify_project(root: Path, input_entry: Path) -> int:
    input_entry = Path(input_entry)
    if not input_entry.exists():
        raise Skipped("The file of the Linux evidence is missing")
    if input_entry.is_symlink() or not input_entry.is_file():
        raise ValueError("The evidence has to be a regular file and not a symbolic link")
    data = json.loads(
        input_entry.read_text(encoding="utf-8"), object_pairs_hook=json_without_repeated
    )
    validate_document(data)
    current_item = manifest(root)
    check_same_sources(
        data["manifiesto"], current_item, "The evidence is not of the current sources"
    )
    return len(current_item)


def main() -> int | None:
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action_event", required=True)
    actions.add_parser("anotar").add_argument(
        "--salida", required=True, type=Path, dest="output_result"
    )
    emitting = actions.add_parser("emitir")
    emitting.add_argument("--salida", required=True, type=Path, dest="output_result")
    emitting.add_argument(
        "--antes", required=True, type=Path, dest="before", help="what anotar left"
    )
    actions.add_parser("verificar").add_argument("file_item", type=Path, metavar="file")
    call_arguments = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    try:
        if call_arguments.action_event == "anotar":
            quantity = note_sources(root, call_arguments.output_result)
            print(f"Linux evidence: {quantity} sources noted before the check")
        elif call_arguments.action_event == "emitir":
            data = json.load(sys.stdin, object_pairs_hook=json_without_repeated)
            before = json.loads(call_arguments.before.read_text(encoding="utf-8"))
            quantity = emit(root, call_arguments.output_result, data, before)
            print(
                f"Linux evidence: issued for {quantity} sources; local trust without authentication"
            )
        else:
            quantity = verify_project(root, call_arguments.file_item)
            print(
                f"Linux evidence: valid for {quantity} current sources; without "
                "authentication of who issued it"
            )
        return 0
    except Skipped as error:
        print(f"Linux evidence: skipped; {error}")
        return 2
    except (ValueError, OSError, KeyError, TypeError) as error:
        print(f"Linux evidence: invalid; {error}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
