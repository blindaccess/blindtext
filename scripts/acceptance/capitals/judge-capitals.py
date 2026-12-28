"""Check that each letter is said with its key, and that only the capitals bring the tone.

Usage: judge-capitals.py BASE
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))

from tones import recorded_tones

LETTERS = "BcDe"
CAPITAL_HZ = 1_500
WAIT_NS = 1_000_000_000


# Compare the letters that were said and the tones after each press of the arrow.
def judge(said: list[str], presses: list[int], tones: list[int]) -> str | None:
    if said != list(LETTERS):
        return f"the letters that were said are {said}"
    if len(presses) != len(LETTERS):
        return f"there were {len(presses)} presses"
    for letter, press in zip(LETTERS, presses, strict=True):
        count = sum(press <= tone < press + WAIT_NS for tone in tones)
        if count != letter.isupper():
            return f"{letter} had {count} tones"
    return None


def main() -> int:
    base = sys.argv[1]
    journal = Path(f"{base}.interno").read_text(encoding="utf-8")
    said = re.findall(r"(?m)^dicho: causa=\d+ frase=(\w)$", journal)
    orders = Path(f"{base}.teclas").read_text(encoding="utf-8")
    presses = [int(at) for at in re.findall(r"(?m)^orden ns=(\d+) tecla=65363$", orders)]
    tones = [at for _, at in recorded_tones(Path(base), (CAPITAL_HZ,))]
    wrong = judge(said, presses, tones)
    print(wrong or "each letter was said, and only the capitals had their tone")
    return 1 if wrong else 0


if __name__ == "__main__":
    raise SystemExit(main())
