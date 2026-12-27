"""Summarize the answers of one series and check what the reader said for each key."""

import collections
import csv
from math import ceil
from pathlib import Path
import re
import sys

folder = Path(sys.argv[1])
phrases = [line.split("\t", 1)[1] for line in (folder / "series.speech").read_text().splitlines()]


# Take the nearest-rank percentile.
def rank(values, fraction):
    return values[ceil(fraction * len(values)) - 1] / 1e6


rows = [row for row in csv.DictReader((folder / "series.csv").open()) if row["kind"] == "answer"]
times = sorted(int(row["audio_ns"]) - int(row["key_ns"]) for row in rows if row["audio_ns"])
print(f"{folder.name}: keys={len(rows)} answered={len(times)} "
      + " ".join(f"p{round(q * 100)}={rank(times, q):.2f}" for q in (0.5, 0.95, 0.99)) + f" max={times[-1] / 1e6:.2f} ms")

# List what was said and check that numbered lines were never skipped.
said = collections.Counter(phrases)
print(f"phrases={len(phrases)} different={len(said)}", said.most_common(6))
numbers = [int(match[1]) for phrase in phrases if (match := re.fullmatch(r"Service route (\d+)", phrase))]
if numbers:
    print(f"numbered lines={len(numbers)} from {numbers[0]} to {numbers[-1]}",
          "in order" if numbers == list(range(numbers[0], numbers[0] + len(numbers))) else "OUT OF ORDER")
