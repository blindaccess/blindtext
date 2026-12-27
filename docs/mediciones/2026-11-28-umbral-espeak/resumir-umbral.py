#!/usr/bin/env python3
"""Agrupa duraciones audibles por botón y serie a partir del monitor nulo."""
import argparse
import csv
import re
from pathlib import Path
from statistics import median
import sys

PATRON_EVENTO = re.compile(r"evento n=(\d+) ns=(\d+).* ruta=/ar/blindtext/PruebaGtk4/")
PATRON_BOTON = re.compile(r"objeto n=(\d+) rol=button nombre=['\"]([^'\"]+)['\"]")
PATRON_TRAMO = re.compile(r"tramo ns_inicio=(\d+) ns_fin=(\d+)")


def extraer(prefijo):
    eventos = []
    botones = {}
    for linea in prefijo.with_suffix(".eventos").read_text().splitlines():
        if evento := PATRON_EVENTO.match(linea):
            numero, instante = map(int, evento.groups())
            eventos.append((numero, instante))
        if boton := PATRON_BOTON.match(linea):
            numero, nombre = boton.groups()
            botones[int(numero)] = nombre
    tramos = [
        tuple(map(int, tramo.groups()))
        for linea in prefijo.with_suffix(".tramos").read_text().splitlines()
        if (tramo := PATRON_TRAMO.match(linea))
    ]
    por_boton = {}
    for (numero, inicio), (_, siguiente) in zip(eventos[2:], eventos[3:]):
        nombre = botones.get(numero)
        if nombre is None:
            continue
        incluidos = [(a, b) for a, b in tramos if inicio <= a <= b < siguiente]
        if incluidos:
            duracion = (incluidos[-1][1] - incluidos[0][0]) / 1e6
            por_boton.setdefault(nombre, []).append(duracion)
    return por_boton


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prefijos", type=Path, nargs="+")
    args = parser.parse_args()
    escritor = csv.writer(sys.stdout, lineterminator="\n")
    escritor.writerow(("serie", "boton", "n", "mediana_ms"))
    for prefijo in args.prefijos:
        for nombre, datos in sorted(extraer(prefijo).items()):
            escritor.writerow((prefijo.name, nombre, len(datos), f"{median(datos):.3f}"))


if __name__ == "__main__":
    main()
