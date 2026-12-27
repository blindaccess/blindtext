"""Resume ventanas de monitor, latencia por causa y reservas por tramo."""

import csv
import json
from collections import defaultdict
from pathlib import Path
import re
import runpy
from statistics import median
import sys


def resumir(datos, analizador):
    informe = json.loads(datos.read_text())
    pausas = runpy.run_path(str(analizador))["pausas"]
    salida = csv.writer(sys.stdout, lineterminator="\n")
    salida.writerow([
        "serie", "focos_rotulados", "primer_callback", "callback_p50_ms", "ventanas_monitor",
        "ventanas_hueco_100ms", "max_hueco_ms", "pares_tramos", "intervalo_pcm_1_2_p50_ms",
        "reserva_pcm_1_2_p50_ms", "subcorridas",
    ])
    for serie in informe["series"]:
        prefijo = datos.parent / serie["serie"]
        traza = prefijo.with_suffix(".interno").read_text()
        fases = defaultdict(dict)
        for etapa, causa, ns in re.findall(r"^marca: etapa=(\d+) nombre=\S+ causa=(\d+) nanos=(\d+)", traza, re.M):
            fases[causa][int(etapa)] = int(ns)
        botones = re.findall(r'^dicho: causa=(\d+) frase="Botón de (?:confirmación|descarte) de la operación', traza, re.M)
        latencias = [(fases[c][8] - fases[c][1]) / 1e6 for c in botones if {1, 8} <= fases[c].keys()]
        ventanas = pausas(datos.parent, serie)
        huecos = [ms / 1e6 for ventana in ventanas for _, ms in ventana]
        por_frase = defaultdict(dict)
        for linea in prefijo.with_suffix(".errores").read_text().splitlines():
            if linea.startswith("sonda_tramo "):
                campos = dict(re.findall(r"(\w+)=(\S+)", linea))
                por_frase[campos["frase"]][campos["indice"]] = campos
        intervalos, reservas = [], []
        for tramos in por_frase.values():
            if {"0", "1"} <= tramos.keys():
                a, b = tramos["0"], tramos["1"]
                if a["pendiente_pcm_ns"] == "rechazado" or b["pendiente_pcm_ns"] == "rechazado":
                    continue
                intervalo = int(b["desde_encolado_anterior_ns"]) / 1e6
                intervalos.append(intervalo)
                reservas.append(int(a["muestras"]) * 1000 / 22_050 - intervalo)
        subcorridas = re.search(r"^audio_cortes: subcorridas=(\d+)", traza, re.M)
        salida.writerow([
            prefijo.name, len(botones), len(latencias), round(median(latencias), 3) if latencias else "",
            len(ventanas), sum(bool(v) for v in ventanas), round(max(huecos), 3) if huecos else "",
            len(intervalos), round(median(intervalos), 3) if intervalos else "",
            round(median(reservas), 3) if reservas else "", subcorridas[1] if subcorridas else "",
        ])


if __name__ == "__main__":
    resumir(Path(sys.argv[1]), Path(sys.argv[2]))
