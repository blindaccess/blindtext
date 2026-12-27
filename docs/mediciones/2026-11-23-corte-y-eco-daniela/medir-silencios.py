#!/usr/bin/env python3
"""Cuenta pausas de al menos 100 ms en las ventanas de habla del ensayo de corte."""
import json
from pathlib import Path
import re
import sys
from statistics import median

DIRECTORIO = Path(__file__).resolve().parent
MARGEN_NS = 10_000_000
UMBRAL_NS = 100_000_000


def leer(base, prefijo, extension):
    return (base / f"{prefijo}.{extension}").read_text(encoding="utf-8")


def leer_marcas(base, prefijo):
    marcas = {}
    patron = r"^marca: etapa=(\d+) nombre=\S+ causa=(\d+) nanos=(\d+)"
    for etapa, causa, nanos in re.findall(patron, leer(base, prefijo, "interno"), re.M):
        marcas.setdefault(int(causa), {})[int(etapa)] = int(nanos)
    return marcas


def ventanas_habla(marcas):
    limites = sorted(marca[e] for marca in marcas.values() for e in (5, 102) if e in marca)
    for marca in marcas.values():
        if 8 not in marca:
            continue
        inicio = marca[8]
        fin = next((t for t in limites if t > inicio), None)
        if fin is not None:
            yield inicio, fin


def pausas(base, serie):
    prefijo = serie["serie"]
    marcas = leer_marcas(base, prefijo)
    patron_tecla = r"^tecla n=(\d+) ns=(\d+)"
    teclas = {int(n): int(ns) for n, ns in re.findall(patron_tecla, leer(base, prefijo, "teclas"), re.M)}
    desfase = int(median(teclas[m["n"]] - marcas[m["causa"]][101] for m in serie["muestras"]))
    patron_tramo = r"^tramo ns_inicio=(\d+) ns_fin=(\d+)"
    tramos = [(int(a) - desfase, int(b) - desfase)
              for a, b in re.findall(patron_tramo, leer(base, prefijo, "tramos"), re.M)]
    huecos = [(a, b) for (_, a), (b, _) in zip(tramos, tramos[1:]) if b - a >= UMBRAL_NS]
    ventanas = list(ventanas_habla(marcas))
    por_ventana = [
        [(a - inicio, b - a) for a, b in huecos if inicio + MARGEN_NS <= a and b + MARGEN_NS <= fin]
        for inicio, fin in ventanas
    ]
    return por_ventana


def main():
    resumen = Path(sys.argv[1]) if len(sys.argv) == 2 else DIRECTORIO / "corte-interno.json"
    datos = json.loads(resumen.read_text(encoding="utf-8"))
    for serie in datos["series"]:
        por_ventana = pausas(resumen.parent, serie)
        ventanas_con_pausa = sum(bool(huecos) for huecos in por_ventana)
        print(f'{serie["serie"]} con pausa {ventanas_con_pausa}/{len(por_ventana)}')
        episodios = [hueco for huecos in por_ventana for hueco in huecos]
        if episodios:
            arranques, duraciones = zip(*episodios)
            print(f"  duración mín/mediana/máx {min(duraciones)/1e6:.2f}/"
                  f"{median(duraciones)/1e6:.2f}/{max(duraciones)/1e6:.2f} ms"
                  f" | inicio mediano {median(arranques)/1e6:.2f} ms")


if __name__ == "__main__":
    main()
