#!/usr/bin/env python3
"""Resume el tiempo de corte a primer PCM de una frase ya en caché."""
import argparse
from collections import defaultdict
import csv
from pathlib import Path
import re
from statistics import median
import sys


def extraer(ruta):
    grupos = defaultdict(list)
    tono = None
    retardo = None
    for linea in ruta.read_text().splitlines():
        if linea.startswith("tono="):
            tono = int(linea.removeprefix("tono="))
        elif linea.startswith("audio identidad=corta-tras-corte "):
            retardo = float(re.search(r"primer_pcm_ms=([\d.]+)", linea)[1])
        elif linea.startswith("replay espera_ms="):
            resultado = re.fullmatch(r"replay espera_ms=(\d+) igual=true orden=\d+", linea)
            if resultado is None or retardo is None:
                raise ValueError("No se obtuvo PCM equivalente después del corte.")
            grupos[(tono, int(resultado[1]))].append(retardo)
            retardo = None
    if len(grupos) != 4 or any(len(datos) != 3 for datos in grupos.values()):
        raise ValueError("El registro debe contener dos tonos y dos esperas, con tres repeticiones.")
    return grupos


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("registros", nargs="+", type=Path)
    args = parser.parse_args()
    escritor = csv.writer(sys.stdout, lineterminator="\n")
    escritor.writerow(("registro", "tono", "espera_ms", "n", "min_ms", "mediana_ms", "max_ms"))
    for ruta in args.registros:
        for (tono, espera), demoras in sorted(extraer(ruta).items()):
            escritor.writerow((
                ruta.stem, tono, espera, len(demoras),
                f"{min(demoras):.3f}", f"{median(demoras):.3f}", f"{max(demoras):.3f}",
            ))


if __name__ == "__main__":
    main()
