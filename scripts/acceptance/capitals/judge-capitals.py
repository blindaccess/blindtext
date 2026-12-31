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
# What the reader notes when an arrow arrives and when its answer goes to the voice.
KEY_MARK, ORDER_MARK = "tecla_navegacion", "orden_a_voz_texto"


# Compare the letters and the tones that came with each press of the arrow.
def judge(said: list[tuple[int, str]], presses: list[int], tones: list[int]) -> str | None:
    if len(presses) != len(LETTERS):
        return f"there were {len(presses)} presses"
    for letter, press in zip(LETTERS, presses, strict=True):
        end = press + WAIT_NS
        letters = [text for at, text in said if press <= at < end]
        if letters != [letter]:
            return f"{letters} was said with the press of {letter}"
        count = sum(press <= tone < end for tone in tones)
        if count != letter.isupper():
            return f"{letter} had {count} tones"
    late = [tone for tone in tones if tone >= presses[0]]
    if len(late) != sum(letter.isupper() for letter in LETTERS):
        return f"there were {len(late)} tones since the first press"
    return None


# The time of each letter in the clock of the presses. The marks of the reader have their own, so
# the first letter puts both together.
def said_letters(journal: str, first_press: int) -> list[tuple[int, str]]:
    pattern = r"(?m)^marca: etapa=\d+ nombre=(\w+) causa=(\d+) nanos=(\d+)$"
    times = {(name, cause): int(at) for name, cause, at in re.findall(pattern, journal)}
    letters = re.findall(r"(?m)^dicho: causa=(\d+) frase=(\w)$", journal)
    if not letters or (KEY_MARK, letters[0][0]) not in times:
        return []
    start = first_press - times[KEY_MARK, letters[0][0]]
    return [(start + times.get((ORDER_MARK, cause), 0), letter) for cause, letter in letters]


def main() -> int:
    base = sys.argv[1]
    journal = Path(f"{base}.interno").read_text(encoding="utf-8")
    orders = Path(f"{base}.teclas").read_text(encoding="utf-8")
    presses = [int(at) for at in re.findall(r"(?m)^orden ns=(\d+) tecla=65363$", orders)]
    tones = [at for _, at in recorded_tones(Path(base), (CAPITAL_HZ,))]
    wrong = judge(said_letters(journal, presses[0] if presses else 0), presses, tones)
    print(wrong or "each letter was said, and only the capitals had their tone")
    return 1 if wrong else 0


if __name__ == "__main__":
    raise SystemExit(main())
