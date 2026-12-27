"""Summarize the first audio and the total time of each core group."""

import csv
from pathlib import Path


# Nearest-rank percentile in milliseconds.
def percentile(values, part):
    ordered = sorted(values)
    return ordered[max(0, -(-len(ordered) * part // 100) - 1)] / 1e6


# Read both runs of a group and print one line per phrase.
def main():
    folder = Path(__file__).parent
    for group in ("performance", "fixed", "free", "efficiency"):
        rows = [row for run in (1, 2) for row in csv.DictReader((folder / f"{group}-{run}.csv").open())]
        for phrase in ("corto", "medio", "largo"):
            chosen = [row for row in rows if row["perfil"] == phrase]
            first = [int(row["primer_pcm_ns"]) for row in chosen]
            pace = [int(row["total_ns"]) * int(row["frecuencia_hz"]) / int(row["muestras"]) / 1e9 for row in chosen]
            print(f"{group} {phrase}: n={len(first)} p50={percentile(first, 50):.1f} "
                  f"p95={percentile(first, 95):.1f} max={max(first) / 1e6:.1f} ms, "
                  f"pace={sorted(pace)[len(pace) // 2]:.2f}")


if __name__ == "__main__":
    main()
