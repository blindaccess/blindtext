"""Median and worst time until the voice, silence inside the phrase and total time, in milliseconds.

summarize.py CSV...
"""

import csv
from pathlib import Path
import sys

for name in sys.argv[1:]:
    rows = list(csv.DictReader(Path(name).read_text(encoding="utf-8").splitlines()))
    for profile in ("corto", "medio", "largo"):
        chosen = [row for row in rows if row["perfil"] == profile]
        voice, gap, total = (sorted(int(row[key]) / 1e6 for row in chosen)
                             for key in ("primer_pcm_ns", "hueco_ns", "total_ns"))
        middle = len(chosen) // 2
        print(f"{Path(name).stem}, {profile}: voice {voice[middle]:.0f} (max {voice[-1]:.0f}), "
              f"silence {gap[middle]:.0f} (max {gap[-1]:.0f}), total {total[middle]:.0f}, n {len(chosen)}")
