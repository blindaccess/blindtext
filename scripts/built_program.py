#!/usr/bin/env python3
"""Print the path of the program that a build of Cargo has just made.

usage: cargo build --message-format=json-render-diagnostics ... | built_program.py NAME
"""

import json
import sys
from collections.abc import Iterable


# Find the only executable with this name in the messages of a build that ended well.
def built_program(messages: Iterable[str], name: str) -> str:
    items = [json.loads(line) for line in messages if line.startswith("{")]
    if not any(item.get("reason") == "build-finished" and item["success"] for item in items):
        sys.exit("error: la compilación no terminó bien")
    paths = {
        item["executable"]
        for item in items
        if item.get("reason") == "compiler-artifact"
        and item["target"]["name"] == name
        and item["executable"]
    }
    if len(paths) != 1:
        sys.exit(f"error: cargo informó {len(paths)} ejecutables con el nombre {name}")
    return paths.pop()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    print(built_program(sys.stdin, sys.argv[1]))
