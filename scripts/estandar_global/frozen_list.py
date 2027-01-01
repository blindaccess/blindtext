#!/usr/bin/env python3
"""Explicit changes of the ratchet: congelar freezes, achicar shrinks, excepcion accepts one."""

import argparse
import sys
from pathlib import Path

from comun import (
    CONFIGURATION,
    FROZEN,
    LIMITS,
    PROTOCOL,
    Skipped,
    analyze,
    current_sources,
    git,
    head_sources,
    identity_of,
    load,
    repository_root,
    save,
)


def freeze(root: Path) -> str:
    if (root / FROZEN).exists():
        raise ValueError("The list is already there, and it is only frozen once")
    revision = git(root, "rev-parse", "HEAD").decode().strip()
    current = analyze(root, head_sources(root))
    save(
        root,
        {
            "protocolo": PROTOCOL,
            "reglas": LIMITS,
            "configuracion": CONFIGURATION,
            "origen_head": revision,
            "entradas": [current[k] for k in sorted(current)],
        },
    )
    return f"Frozen: {len(current)} violations, only of HEAD {revision}"


def shrink(root: Path) -> str:
    content = load(root)
    current = analyze(root, current_sources(root))
    previous_entries = content["entradas"]
    kept = []
    for item in previous_entries:
        now = current.get(identity_of(item))
        if now is not None:
            reduced = dict(item)
            reduced["medida"] = min(item["medida"], now["medida"])
            kept.append(reduced)
    content["entradas"] = kept
    save(root, content)
    return f"The list is smaller: {len(previous_entries)} entries before, {len(kept)} now"


def accept_exception(root: Path, arguments: argparse.Namespace) -> str:
    if not arguments.reason or len(arguments.reason.strip()) < 20:
        raise ValueError("An exception needs a specific reason of at least 20 characters")
    decision = arguments.decision
    if not decision or not decision.startswith("docs/decisiones/"):
        raise ValueError("An exception needs --decision docs/decisiones/FILE.md")
    file = (root / decision).resolve()
    if not file.is_relative_to((root / "docs/decisiones").resolve()) or not file.is_file():
        raise ValueError("The decision has to be inside docs/decisiones")
    if len(file.read_text().strip()) < 80:
        raise ValueError(
            "The decision has to explain the rule, the reason, the consequences and how to go back"
        )
    content = load(root)
    current = analyze(root, current_sources(root))
    identity = arguments.identity
    if identity not in current:
        raise ValueError("That identity is not a violation of now")
    item = dict(
        current[identity], excepcion=True, motivo=arguments.reason.strip(), decision=decision
    )
    content["entradas"] = [e for e in content["entradas"] if identity_of(e) != identity] + [item]
    content["entradas"].sort(key=identity_of)
    save(root, content)
    return "The exception is noted. Review the change before accepting it"


def main() -> int | None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operation", choices=["congelar", "achicar", "excepcion"])
    parser.add_argument(
        "--identidad", dest="identity", help="The exact identity in JSON: [rule, file, subject]"
    )
    parser.add_argument("--motivo", dest="reason")
    parser.add_argument("--decision")
    arguments = parser.parse_args()
    try:
        root = repository_root()
        if arguments.operation == "congelar":
            message = freeze(root)
        elif arguments.operation == "achicar":
            message = shrink(root)
        else:
            message = accept_exception(root, arguments)
        print(f"standard: {message}")
        return 0
    except Skipped as error:
        print(f"standard: skipped; {error}")
        return 2
    except (ValueError, OSError, KeyError, TypeError) as error:
        print(f"standard: failed; {error}")
        return 1


if __name__ == "__main__":
    sys.exit(main())
