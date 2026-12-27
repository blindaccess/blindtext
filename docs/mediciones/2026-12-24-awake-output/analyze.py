"""Compare the power of the two states: analyze.py STATES HOST_SAMPLES"""

from itertools import pairwise
from random import Random
from statistics import median
import sys

RANGE = 262143328850
SETTLE = 1.5
ROUNDS = 4000


# Read a file of fields and leave out a line cut by the end.
def table(path, fields):
    return [line.split() for line in open(path) if len(line.split()) >= fields]


# Power of the package and of the cores in each half second.
def powers(samples):
    for before, after in pairwise(samples):
        start, end = float(before[0]), float(after[0])
        used = [(int(after[c]) - int(before[c])) % RANGE / 1e6 / (end - start) for c in (1, 2)]
        yield start, end, *used


# Median power and share of a CPU in each state.
def spans(rows, samples):
    for start, end in zip(rows[::2], rows[1::2]):
        first, last = float(start[0]), float(end[0])
        inside = [p for p in samples if p[0] >= first + SETTLE and p[1] <= last]
        ticks = [(int(end[i]) - int(start[i])) / (last - first) for i in (2, 3)]
        yield start[1], median(p[2] for p in inside), median(p[3] for p in inside), *ticks


# Interval of the median that holds 95 of 100 samples of the same pairs.
def interval(gaps):
    random = Random(1)
    middles = sorted(median(random.choices(gaps, k=len(gaps))) for _ in range(ROUNDS))
    return middles[ROUNDS // 40], middles[-ROUNDS // 40]


states = list(spans(table(sys.argv[1], 5), list(powers(table(sys.argv[2], 4)))))
for name, column, unit in (("package", 1, "W"), ("cores", 2, "W"), ("reader CPU", 3, "%"), ("PipeWire CPU", 4, "%")):
    running, stopped = ([s[column] for s in states if s[0] == state] for state in ("running", "stopped"))
    gaps = [a - b for a, b in zip(running, stopped)]
    low, high = interval(gaps)
    print(f"{name}: running {median(running):.2f} stopped {median(stopped):.2f} {unit}, difference "
          f"{median(gaps):.2f} ({low:.2f} to {high:.2f}), larger in {sum(g > 0 for g in gaps)} of {len(gaps)}")
