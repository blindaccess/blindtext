#!/usr/bin/env python3
"""Une las marcas de eco con las etapas del trabajador de la sonda Piper."""
import argparse
import csv
import json
from pathlib import Path
import re
import subprocess
import sys

CAUSA = re.compile(r"sonda_causa orden=(\d+) causa=(\d+)")
ETAPA = re.compile(r"sonda_piper orden=(\d+) etapa=(\w+) ns=(\d+)")
CAMPOS = (
    "serie", "causa", "confirmada", "orden_admitida", "orden", "resultado",
    "codificacion_ms", "tecla_a_callback_ms", "eco_a_tiempo",
)


def leer_traza(ruta):
    causas = {}
    etapas = {}
    for linea in ruta.read_text().splitlines():
        causa = CAUSA.fullmatch(linea)
        etapa = ETAPA.fullmatch(linea)
        if causa:
            orden, numero = map(int, causa.groups())
            causas.setdefault(numero, []).append(orden)
        if etapa:
            orden, nombre, nanos = etapa.groups()
            marca = etapas.setdefault(int(orden), {})
            if nombre in marca:
                raise ValueError(f"etapa repetida en orden {orden}: {nombre}")
            marca[nombre] = int(nanos)
    return causas, etapas


def situacion(etapas):
    if "pcm_publicado" in etapas:
        return "con_pcm"
    if "cola_obsoleta" in etapas:
        return "cola_obsoleta"
    if "codificacion_obsoleta" in etapas:
        return "codificacion_obsoleta"
    if "cortada" in etapas:
        return "corte_antes_de_pcm"
    if "fallo" in etapas:
        return "fallo"
    return "sin_pcm"


def filas_de(prefijo, validador):
    escenario = "eco12" if Path(prefijo).name.startswith("rapido") else "eco15"
    argumento = [sys.executable, "-B", str(validador), "--escenario", escenario, prefijo]
    resultado = subprocess.run(argumento, check=True, capture_output=True, text=True)
    serie, = json.loads(resultado.stdout)["series"]
    causas, trabajos = leer_traza(Path(prefijo + ".errores"))
    for m in serie["muestras"]:
        causa = m["causa"]
        ids = causas.get(causa, [])
        if m["orden"] and len(ids) != 1:
            raise ValueError(f"{prefijo}: causa {causa}, órdenes observadas {ids}")
        orden = ids[0] if ids else None
        etapas = trabajos.get(orden, {})
        inicio = etapas.get("codificacion_inicio")
        fin = etapas.get("codificacion_fin", etapas.get("codificacion_obsoleta"))
        tiempo = (fin - inicio) / 1e6 if inicio is not None and fin is not None else None
        yield {
            "serie": Path(prefijo).name, "causa": causa, "orden": orden,
            "confirmada": m["confirmada"], "orden_admitida": m["orden"],
            "resultado": situacion(etapas) if m["orden"] else "sin_orden",
            "codificacion_ms": tiempo, "tecla_a_callback_ms": m["tecla_a_callback_ms"],
            "eco_a_tiempo": m["antes_de_siguiente"],
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("validador", type=Path)
    parser.add_argument("prefijos", nargs="+")
    args = parser.parse_args()
    escritor = csv.DictWriter(sys.stdout, fieldnames=CAMPOS, lineterminator="\n")
    escritor.writeheader()
    for prefijo in args.prefijos:
        escritor.writerows(filas_de(prefijo, args.validador))


if __name__ == "__main__":
    main()
