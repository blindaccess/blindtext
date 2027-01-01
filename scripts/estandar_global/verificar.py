#!/usr/bin/env python3
"""Check without changing the list. Exit codes: 0 passed, 1 failed, 2 skipped."""

import argparse
import sys

from comun import (
    Skipped,
    analyze,
    compare,
    current_sources,
    load,
    repository_root,
    show,
)


def check(arguments: argparse.Namespace) -> int:
    root = repository_root()
    current = analyze(root, current_sources(root))
    problems = compare(current, load(root), arguments.mode)
    result = {
        "estado": "failed" if problems else "passed",
        "detalle": f"{len(problems)} violations that are new, that grew or that are gone",
        "problemas": [{"tipo": kind, "hallazgo": item} for kind, item in problems],
    }
    show(result, arguments.json)
    return 1 if problems else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--modo", dest="mode", choices=["topes", "duplicacion", "todos"], default="todos"
    )
    parser.add_argument("--json", action="store_true")
    arguments = parser.parse_args()
    try:
        return check(arguments)
    except Skipped as error:
        show({"estado": "skipped", "detalle": str(error)}, arguments.json)
        return 2
    except (ValueError, OSError, KeyError, TypeError) as error:
        show({"estado": "failed", "detalle": str(error)}, arguments.json)
        return 1


if __name__ == "__main__":
    sys.exit(main())
