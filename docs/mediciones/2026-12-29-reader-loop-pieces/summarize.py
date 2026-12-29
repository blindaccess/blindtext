"""Join the rounds of compare-readers.sh and give the percentiles of each reader: summarize.py OUTPUT"""

import csv
import re
import sys
from math import ceil
from pathlib import Path

folder = Path(sys.argv[1])
MARK = re.compile(r"^marca: .*", re.M)
# What the reader itself does, and the whole way: files, first stage, last stage and unit.
STAGES = {
    "focus, event to order": ("focus", 1, 5, 1e3, "us"),
    "letter, written to order": ("echo", 112, 113, 1e3, "us"),
    "letter, key to first sound": ("echo", 111, 114, 1e6, "ms"),
}


# Take the nearest-rank percentile, in the unit of the divisor.
def rank(values, fraction, unit):
    return sorted(values)[ceil(fraction * len(values)) - 1] / unit


# Write one line with the percentiles.
def show(name, what, values, unit, label):
    figures = " ".join(f"p{round(q * 100)}={rank(values, q, unit):.2f}" for q in (0.5, 0.95, 0.99))
    print(f"{name} {what}: samples={len(values)} {figures} max={max(values) / unit:.2f} {label}")


# The key and the first sound of each row of the list.
def list_times(name):
    for path in sorted(folder.glob(f"{name}-list-*/series.csv")):
        for row in csv.DictReader(path.open()):
            if row["kind"] == "answer" and row["audio_ns"]:
                yield int(row["audio_ns"]) - int(row["key_ns"])


# The time between two stages of each cause, in the marks of the reader itself.
def stage_times(paths, first, last):
    for path in paths:
        found = {}
        for line in MARK.findall(path.read_text()):
            mark = dict(pair.split("=", 1) for pair in line.split()[1:])
            found.setdefault(mark["causa"], {})[int(mark["etapa"])] = int(mark["nanos"])
        yield from (marks[last] - marks[first] for marks in found.values() if first in marks and last in marks)


for name in ("old", "new"):
    show(name, "list, key to first sound", list(list_times(name)), 1e6, "ms")
    for what, (kind, first, last, unit, label) in STAGES.items():
        paths = sorted(folder.glob(f"{name}-{kind}-*.interno"))
        show(name, what, list(stage_times(paths, first, last)), unit, label)
