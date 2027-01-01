#!/usr/bin/env python3
"""Compare what the reader said in the end-to-end test with what it has to say.

Usage: compare-sayings.py EXPECTED SAID
Both files have a phrase in each line. It prints the difference and ends with 1 if there is one.
"""

import difflib
import re
import sys
from pathlib import Path

# A row of a list that did not say how it is with its name.
ROW = re.compile(r".+, elemento de lista")
SELECTED = "seleccionado"


# GTK selects a row after giving it the focus. If that comes before the second part of the focus it
# is said there, which the record leaves out, and otherwise it is a phrase of its own. So it may
# come once, right after the row.
def without_late_selections(phrases: list[str]) -> list[str]:
    before = ["", *phrases]
    return [
        phrase
        for previous, phrase in zip(before, phrases, strict=False)
        if phrase != SELECTED or not ROW.fullmatch(previous)
    ]


def main() -> int:
    expected, said = (Path(name).read_text(encoding="utf-8").splitlines() for name in sys.argv[1:])
    difference = list(
        difflib.unified_diff(
            expected, without_late_selections(said), *sys.argv[1:], n=3, lineterm=""
        )
    )
    print("\n".join(difference), end="\n" if difference else "")
    return int(bool(difference))


if __name__ == "__main__":
    raise SystemExit(main())
