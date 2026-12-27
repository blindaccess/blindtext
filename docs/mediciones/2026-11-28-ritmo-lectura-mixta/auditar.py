"""Contrasta el primer audio y los huecos del monitor para cuatro perfiles."""
from argparse import ArgumentParser, Namespace
from collections import defaultdict
from math import ceil
from pathlib import Path
from statistics import median
import json
import re
import runpy

parser = ArgumentParser(description=__doc__)
parser.add_argument("trazas", type=Path)
parser.add_argument("auditor", type=Path)
parser.add_argument("silencios", type=Path)
args = parser.parse_args()
informar = runpy.run_path(str(args.auditor))["informar"]
pausas = runpy.run_path(str(args.silencios))["pausas"]
seleccion = Namespace(escenario="corte", eventos=8, tecla_corte=0x61)
resumen = []
for teclas in sorted(args.trazas.glob("corte-*.teclas")):
    prefijo = teclas.with_suffix("")
    nombre = prefijo.name
    errores = []
    for ms in (10, 25):
        informar.__globals__["TOLERANCIA_NS"] = ms * 1_000_000
        try:
            informe = informar(str(prefijo), seleccion)
        except ValueError as error:
            errores.append(str(error))
        else:
            break
    else:
        resumen.append({"serie": nombre, "errores_alinear": errores})
        continue
    informe["serie"] = nombre
    texto = prefijo.with_suffix(".interno").read_text()
    marcas = defaultdict(dict)
    for etapa, causa, nanos in re.findall(
        r"^marca: etapa=(\d+) nombre=\S+ causa=(\d+) nanos=(\d+)", texto, re.M
    ):
        marcas[causa][int(etapa)] = int(nanos)
    botones = re.findall(
        r'^dicho: causa=(\d+) frase="Botón de (?:confirmación|descarte) de la operación', texto, re.M
    )
    tiempos = sorted((marcas[c][8] - marcas[c][1]) / 1e6 for c in botones if {1, 8} <= marcas[c].keys())
    ventanas = pausas(args.trazas, informe)
    huecos = [ns / 1e6 for v in ventanas for _, ns in v]
    por_orden = defaultdict(dict)
    for linea in prefijo.with_suffix(".errores").read_text().splitlines():
        if linea.startswith("sonda_tramo "):
            datos = dict(re.findall(r"(\w+)=(\S+)", linea))
            por_orden[datos["frase"]][datos["indice"]] = datos
    reservas = []
    for tramos in por_orden.values():
        if {"0", "1"} <= tramos.keys():
            primero, segundo = tramos["0"], tramos["1"]
            if all(t["pendiente_pcm_ns"] != "rechazado" for t in (primero, segundo)):
                reservas.append(
                    int(primero["muestras"]) * 1000 / 22050 - int(segundo["desde_encolado_anterior_ns"]) / 1e6
                )
    resumen.append({
        "serie": nombre,
        "tolerancia_ms": ms,
        "alineacion": informe["alineacion"],
        "corte": informe["resumen"],
        "focos": len(botones),
        "primer_pcm": len(tiempos),
        "p50_foco_ms": median(tiempos) if tiempos else None,
        "p95_foco_ms": tiempos[ceil(0.95 * len(tiempos)) - 1] if tiempos else None,
        "ventanas": len(ventanas),
        "ventanas_con_hueco": sum(bool(v) for v in ventanas),
        "max_hueco_ms": max(huecos, default=0.0),
        "pares_tramos": len(reservas),
        "reserva_p50_ms": median(reservas) if reservas else None,
        "audio_cortes": informe["audio_cortes"],
    })
print(json.dumps({"series": resumen}, ensure_ascii=False, indent=2))
