#!/usr/bin/env python3
"""Resume duración, primer PCM y tiempo real por frase y factor solicitado."""
import argparse
from collections import defaultdict
import csv
from pathlib import Path
from statistics import median
import sys


def analizar(filas):
    grupos = defaultdict(list)
    for fila in filas:
        clave = (fila["perfil"], float(fila["factor"]))
        grupos[clave].append(fila)
    bases = {
        frase: median(int(fila["muestras"]) for fila in grupo if not fila["error"])
        for (frase, factor), grupo in grupos.items()
        if factor == 1 and any(not fila["error"] for fila in grupo)
    }
    for (frase, factor), grupo in sorted(grupos.items()):
        validas = [fila for fila in grupo if not fila["error"]]
        errores = sorted({fila["error"] for fila in grupo if fila["error"]})
        resultado = {
            "frase": frase,
            "factor_pedido": factor,
            "validas": len(validas),
            "total": len(grupo),
            "errores": " | ".join(errores),
        }
        if validas:
            tiempos = [int(fila["duracion_pcm_ns"]) for fila in validas]
            muestras = median(int(fila["muestras"]) for fila in validas)
            resultado["pcm_ms"] = round(median(tiempos) / 1e6, 3)
            resultado["primer_pcm_ms"] = round(
                median(int(fila["primer_pcm_ns"]) for fila in validas) / 1e6, 3
            )
            resultado["factor_real"] = round(bases[frase] / muestras, 4) if frase in bases else ""
            resultado["tiempo_real"] = round(
                median(int(fila["total_ns"]) / duracion for fila, duracion in zip(validas, tiempos)),
                4,
            )
        yield resultado


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    args = parser.parse_args()
    with args.csv.open(newline="", encoding="utf-8") as origen:
        filas = list(csv.DictReader(origen))
    campos = (
        "frase", "factor_pedido", "validas", "total", "pcm_ms", "primer_pcm_ms",
        "factor_real", "tiempo_real", "errores",
    )
    escritor = csv.DictWriter(sys.stdout, fieldnames=campos, lineterminator="\n")
    escritor.writeheader()
    escritor.writerows(analizar(filas))


if __name__ == "__main__":
    main()
