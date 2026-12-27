"""Summarize the first audio and the pace of each voice series."""

import csv
import sys
from pathlib import Path


# Nearest-rank percentile in milliseconds.
def percentile(values, part):
    ordered = sorted(values)
    return ordered[max(0, -(-len(ordered) * part // 100) - 1)] / 1e6


# Print one line per phrase and one for the whole series.
def main():
    for path in sorted(Path(sys.argv[1]).glob("*.csv")):
        rows = list(csv.DictReader(path.open()))
        for phrase in ("corto", "medio", "largo", None):
            chosen = [row for row in rows if phrase in (None, row["perfil"])]
            first = [int(row["primer_pcm_ns"]) for row in chosen]
            pace = sorted(int(row["total_ns"]) * int(row["frecuencia_hz"]) / int(row["muestras"]) / 1e9 for row in chosen)
            print(f"{path.stem} {phrase or 'all'}: n={len(first)} p50={percentile(first, 50):.1f} "
                  f"p95={percentile(first, 95):.1f} p99={percentile(first, 99):.1f} "
                  f"max={max(first) / 1e6:.1f} ms, pace={pace[len(pace) // 2]:.2f}")


if __name__ == "__main__":
    main()
