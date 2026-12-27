#!/usr/bin/env python3
"""Resume el primer PCM de repeticiones y registra aparte el corte."""
import argparse
import csv
from pathlib import Path
import re
from statistics import median
import sys

PCM = re.compile(r"audio identidad=(\S+) orden_id=(\d+) primer_pcm_ms=([\d.]+) muestras=(\d+)")


def analizar(ruta):
    tono = None
    repeticiones = []
    corte = None
    for linea in ruta.read_text().splitlines():
        if linea.startswith("tono="):
            tono = int(linea.split("=", 1)[1])
        elif coincidencia := PCM.fullmatch(linea):
            identidad, orden, milis, muestras = coincidencia.groups()
            if identidad.endswith("-base"):
                continue
            if identidad.endswith("-tras-corte"):
                corte = float(milis)
                assert len(repeticiones) == 12 and int(orden) == 17
                yield tono, len(repeticiones), min(repeticiones), median(repeticiones), max(repeticiones), corte
                repeticiones.clear()
            else:
                assert int(muestras) > 0
                repeticiones.append(float(milis))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("registros", nargs="+", type=Path)
    args = parser.parse_args()
    escritor = csv.writer(sys.stdout, lineterminator="\n")
    escritor.writerow(("registro", "tono", "repeticiones", "min_ms", "mediana_ms", "max_ms", "tras_corte_ms"))
    for ruta in args.registros:
        for tono, n, minimo, centro, maximo, corte in analizar(ruta):
            escritor.writerow((ruta.stem, tono, n, f"{minimo:.3f}", f"{centro:.3f}", f"{maximo:.3f}", f"{corte:.3f}"))


if __name__ == "__main__":
    main()
