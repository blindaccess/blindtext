"""Check the tones of the web modes in the recording of a check, and print the ones that sounded.

Usage: check-web-mode-tones.py BASE
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))

from heard import read_times
from tones import recorded_tones

MONITOR_TOLERANCE_NS = 100_000_000
EXPECTED = (
    ("link", "browse-arrow", 1000),
    ("editor", "editor-arrow", 500),
    ("pin-browse", "pinned-browse-arrow", 1000),
    ("pin-focus", "pinned-focus-arrow", 500),
)


# Give the tone that sounded between each pair of steps, or say which one is missing.
def match(tones: list[tuple[int, int]], keys: dict[str, int]) -> list[dict[str, object]]:
    found = []
    for step, following, frequency in EXPECTED:
        start, end = keys[step] - MONITOR_TOLERANCE_NS, keys[following]
        times = [at for hertz, at in tones if hertz == frequency and start <= at < end]
        if not times:
            message = f"the tone of {step} did not sound: {tones}"
            raise SystemExit(message)
        others = [tone for tone in tones if tone[0] != frequency and start <= tone[1] < end]
        if others:
            message = f"{step} also had the tone of the other mode: {others}"
            raise SystemExit(message)
        found.append({"paso": step, "frecuencia_hz": frequency, "ns": times[0]})
    return found


# Check the two automatic and the two manual transitions.
def main() -> None:
    base = Path(sys.argv[1])
    keys = {step.text: step.at for step in read_times(Path(f"{base}.pasos"), " ")}
    tones = recorded_tones(base, (500, 1_000))
    print(json.dumps({"señales": match(tones, keys)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
