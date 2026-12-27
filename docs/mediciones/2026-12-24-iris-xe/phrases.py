"""Speak three phrases on one device and report the first audio, the total time and the processor use.

phrases.py NAME DECODER REPETITIONS [BENCHMARK OPTIONS...]
"""

import csv
from pathlib import Path
import resource
import subprocess
import sys

KIT = Path.cwd()
VOICE = "voice/es_AR-daniela-high"


# Run the reader's benchmark and return its rows with the processor seconds that it used.
def run(decoder, repetitions, options):
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    result = subprocess.run(
        ["./piper_benchmark", str(KIT / "libonnxruntime.so"), f"{VOICE}.onnx.json", f"{VOICE}.encoder.onnx",
         decoder, str(repetitions), "--perfil", "2,2,64,128,16", *options],
        capture_output=True, text=True, check=True)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    seconds = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
    return result.stdout, seconds


def audio(rows):
    return sum(int(row["muestras"]) / int(row["frecuencia_hz"]) for row in rows)


def main():
    name, decoder, repetitions, *options = sys.argv[1:]
    # The difference between a short and a long series leaves out the start of the process.
    short, short_cost = run(decoder, 1, options)
    text, cost = run(decoder, int(repetitions), options)
    Path("data", f"{name}.csv").write_text(text)
    rows = list(csv.DictReader(text.splitlines()))
    for profile in ("corto", "medio", "largo"):
        chosen = [row for row in rows if row["perfil"] == profile]
        first = sorted(int(row["primer_pcm_ns"]) / 1e6 for row in chosen)
        total = sorted(int(row["total_ns"]) / 1e6 for row in chosen)
        length = sorted(1000 * int(row["muestras"]) / int(row["frecuencia_hz"]) for row in chosen)
        middle = len(chosen) // 2
        print(f"{name}, {profile}: first audio {first[middle]:.1f} (max {first[-1]:.1f}), "
              f"whole phrase {total[middle]:.0f} (max {total[-1]:.0f}), length {length[middle]:.0f} ms, n {len(chosen)}")
    speech = audio(rows) - audio(list(csv.DictReader(short.splitlines())))
    print(f"{name}: {(cost - short_cost) / speech:.2f} processor seconds for each second of voice")


if __name__ == "__main__":
    main()
