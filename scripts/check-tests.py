#!/usr/bin/env python3
"""Sums up the results of libtest. A test that did not run does not count as passed."""

import argparse
import json
import re
from pathlib import Path
from typing import Any

PATTERN = re.compile(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;")


def summary(spoken_text: str) -> dict[str, Any]:
    groups = PATTERN.findall(spoken_text)
    if not groups:
        raise ValueError("No test result was found")
    return {
        "aprobadas": sum(int(g[1]) for g in groups),
        "fallidas": sum(int(g[2]) for g in groups),
        "salteadas": sum(int(g[3]) for g in groups),
    }


def execute() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("registration", type=Path, metavar="log")
    call_arguments = parser.parse_args()
    try:
        data = summary(call_arguments.registration.read_text())
    except (OSError, ValueError) as error:
        print(f"tests: failed; {error}")
        return 1
    print("tests: " + json.dumps(data, ensure_ascii=False))
    if data["fallidas"]:
        return 1
    if data["salteadas"]:
        print("tests: skipped; some cases do not run on this system")
        return 2
    if not data["aprobadas"]:
        print("tests: failed; no test ran")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(execute())
