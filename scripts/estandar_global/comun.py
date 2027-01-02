"""Scope, detector and format of the ratchet. It builds and downloads no tools.

The keys of the frozen list, which the detector and the JSON report share, are data and stay as
they are.
"""

import hashlib
import io
import json
import os
import re
import subprocess
import tarfile
from pathlib import Path
from typing import Any

PROTOCOL = 1
FROZEN = Path("docs/estandar/congelado.json")
LIMITS = {
    "lineas_archivo": 400,
    "lineas_funcion": 50,
    "metodos_publicos": 10,
    "dependencias_constructor": 7,
    "parametros": 5,
    "complejidad": 10,
    "duplicacion": 1,
    "glosario": 0,
}
EXCLUDED = ("crates/infrastructure_atspi/src/generated/",)
# Code that only tests, and the catalog of texts, have no limit of length.
TEST_CODE = re.compile(r"crates/\w+_tests/|/(tests|benches)/|/tests_\w+\.rs$|_tests\.rs$")
CATALOG = "crates/messages/"
GLOSSARY = ("Manager", "Helper", "Service", "Controller", "Utils")
CONFIGURATION = {
    "excluir": list(EXCLUDED),
    "glosario": list(GLOSSARY),
    "duplicacion_tokens_minimos": 80,
    "version_medidas": 1,
}


class Skipped(Exception):
    """Something that the check needs is missing."""


def git(root: Path, *arguments: str) -> bytes:
    process = subprocess.run(["git", "-C", str(root), *arguments], capture_output=True, check=False)
    if process.returncode:
        raise ValueError(process.stderr.decode(errors="replace").strip())
    return process.stdout


def repository_root() -> Path:
    return Path(__file__).resolve().parents[2]


def is_measured(path: str) -> bool:
    return (
        path.endswith(".rs")
        and (path.startswith(("crates/", "scripts/estandar_global/detector/src/")))
        and not path.startswith(EXCLUDED)
    )


def source(path: str, code: str) -> dict[str, Any]:
    return {
        "file_path": path,
        "code": code,
        "is_productive": not (TEST_CODE.search(path) or path.startswith(CATALOG)),
        "glosario": list(GLOSSARY),
    }


def head_sources(root: Path) -> list[Any]:
    content = git(root, "archive", "--format=tar", "HEAD")
    with tarfile.open(fileobj=io.BytesIO(content)) as file:
        return [
            source(item.name, file.extractfile(item).read().decode("utf-8"))
            for item in file.getmembers()
            if item.isfile() and is_measured(item.name)
        ]


def current_sources(root: Path) -> list[Any]:
    paths = git(root, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
    result = []
    for path in sorted(set(paths.decode().split("\0"))):
        file = root / path
        if is_measured(path) and file.is_file():
            result.append(source(path, file.read_text(encoding="utf-8")))
    return result


def detector_path(root: Path) -> Path:
    target = Path(os.environ.get("CARGO_TARGET_DIR", str(root / "target")))
    if not target.is_absolute():
        target = root / target
    return target / "estandar-global/debug/estandar-global-detector"


def analyze(root: Path, sources: list[dict[str, Any]]) -> dict[str, Any]:
    program = detector_path(root)
    if not program.is_file():
        raise Skipped(f"Missing: {program}. Build the detector with the documented command")
    process = subprocess.run(
        [str(program)], input=json.dumps(sources), text=True, capture_output=True, check=False
    )
    if process.returncode:
        raise ValueError(process.stderr.strip() or "The detector failed")
    result = json.loads(process.stdout)
    if result.get("protocolo") != PROTOCOL:
        raise ValueError("The detector is of another version. Build it again with --locked")
    findings = result["hallazgos"] + duplications(result["funciones"])
    return {identity_of(item): item for item in findings}


def duplications(functions: list[Any]) -> list[Any]:
    groups = {}
    for function in functions:
        body = function["body"]
        if function["tokens"] >= CONFIGURATION["duplicacion_tokens_minimos"]:
            digest = hashlib.sha256(body.encode()).hexdigest()
            groups.setdefault(digest, []).append(function)
    result = []
    for digest, group in sorted(groups.items()):
        if len(group) > 1:
            for function in group:
                result.append(
                    {
                        "regla": "duplicacion",
                        "archivo": function["archivo"],
                        "sujeto": function["sujeto"] + ":" + digest,
                        "medida": len(group),
                        "tope": 1,
                        "linea": function["linea"],
                    }
                )
    return result


def identity_of(item: dict[Any, Any]) -> str:
    return json.dumps([item["regla"], item["archivo"], item["sujeto"]], ensure_ascii=False)


def load(root: Path) -> dict[str, Any]:
    file = root / FROZEN
    if not file.is_file():
        raise Skipped(f"Missing: {FROZEN}. Freeze the debt of HEAD first")
    content = json.loads(file.read_text())
    if content.get("protocolo") != PROTOCOL or content.get("reglas") != LIMITS:
        raise ValueError(
            "The list has another version or other limits, which needs an explicit decision"
        )
    if content.get("configuracion") != CONFIGURATION:
        raise ValueError(
            "The scope or the glossary of the list changed, which needs an explicit decision"
        )
    entries = content["entradas"]
    if len({identity_of(item) for item in entries}) != len(entries):
        raise ValueError("The frozen list has repeated identities")
    for item in entries:
        if item["regla"] not in LIMITS or item["medida"] <= LIMITS[item["regla"]]:
            raise ValueError("Wrong entry in the frozen list")
        if item.get("excepcion"):
            validate_exception(root, item)
    validate_history(root, content)
    return content


def validate_exception(root: Path, item: dict[str, Any]) -> None:
    if len(str(item.get("motivo", "")).strip()) < 20:
        raise ValueError("An exception has no specific reason")
    decision = item.get("decision", "")
    file = (root / decision).resolve()
    folder = (root / "docs/decisiones").resolve()
    if not decision.startswith("docs/decisiones/") or not file.is_relative_to(folder):
        raise ValueError("An exception has no decision inside docs/decisiones")
    if not file.is_file() or len(file.read_text().strip()) < 80:
        raise ValueError(
            "The decision of the exception is missing or does not explain its consequences"
        )


def validate_reduction(content: dict[str, Any], previous_entries: dict[str, Any]) -> None:
    for item in content["entradas"]:
        previous = previous_entries.get(identity_of(item))
        if item.get("excepcion"):
            continue
        if previous is not None and previous.get("excepcion"):
            raise ValueError(
                "An exception lost its reason and its decision, which stay until it is corrected: "
                + identity_of(item)
            )
        if previous is None or item["medida"] > previous["medida"]:
            raise ValueError(
                "The list adds or raises debt without an exception: " + identity_of(item)
            )


def validate_history(root: Path, content: dict[str, Any]) -> None:
    path = str(FROZEN)
    exists = git(root, "ls-tree", "--name-only", "HEAD", "--", path).strip()
    if exists:
        previous = json.loads(git(root, "show", "HEAD:" + path))
        if content.get("origen_head") != previous.get("origen_head"):
            raise ValueError("The revision where the list was frozen cannot change")
        previous_entries = {identity_of(item): item for item in previous["entradas"]}
    else:
        revision = git(root, "rev-parse", "HEAD").decode().strip()
        if content.get("origen_head") != revision:
            raise ValueError("The list has to be frozen at the current HEAD")
        previous_entries = analyze(root, head_sources(root))
    validate_reduction(content, previous_entries)


def save(root: Path, content: dict[str, Any]) -> None:
    file = root / FROZEN
    file.parent.mkdir(parents=True, exist_ok=True)
    draft = file.with_suffix(".json.tmp")
    draft.write_text(json.dumps(content, ensure_ascii=False, indent=2) + "\n")
    draft.replace(file)


def compare(current: dict[str, Any], content: dict[str, Any], mode: str = "todos") -> list[Any]:
    frozen_entries = {identity_of(item): item for item in content["entradas"]}

    def included(entry: str) -> bool:
        rule = entry["regla"]
        return mode == "todos" or (rule == "duplicacion") == (mode == "duplicacion")

    problems = []
    for identity, item in current.items():
        if not included(item):
            continue
        previous = frozen_entries.get(identity)
        if previous is None:
            problems.append(("nuevo", item))
        elif item["medida"] > previous["medida"]:
            problems.append(("crecio", item))
    for identity, item in frozen_entries.items():
        if included(item) and identity not in current:
            problems.append(("obsoleto", item))
    return problems


def show(result: dict[str, Any], as_json: bool) -> None:
    if as_json:
        print(json.dumps(result, ensure_ascii=False))
        return
    print(f"standard: {result['estado']}; {result['detalle']}")
    for problem in result.get("problemas", []):
        item = problem["hallazgo"]
        print(
            f"{problem['tipo']}: {item['archivo']}:{item.get('linea', 1)}: "
            f"{item['regla']} {item['sujeto']}; measure {item['medida']}"
        )
