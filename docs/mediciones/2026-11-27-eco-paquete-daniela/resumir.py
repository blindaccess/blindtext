"""Resume plazos de eco y explicita la tolerancia usada al alinear los relojes."""
import argparse
import csv
import json
from pathlib import Path
import runpy
import sys

directorio, anterior = map(Path, sys.argv[1:])
informar = runpy.run_path(str(anterior))["informar"]
args = argparse.Namespace(escenario="eco12", eventos=12, tecla_corte=0x61, frase_foco=None)
series = []
salida = csv.writer(sys.stdout, lineterminator="\n")
salida.writerow([
    "serie", "tolerancia_ms", "residuo_ms", "confirmadas", "admitidas",
    "callback", "a_tiempo", "con_plazo", "callback_p50_ms", "callback_p95_ms",
])
for archivo in sorted(directorio.glob("eco-*.teclas")):
    prefijo = archivo.with_suffix("")
    for tolerancia in (10, 25):
        informar.__globals__["TOLERANCIA_NS"] = tolerancia * 1_000_000
        try:
            dato = informar(str(prefijo), args)
        except ValueError:
            if tolerancia == 25:
                raise
        else:
            break
    dato["serie"] = prefijo.name
    dato["tolerancia_ms"] = tolerancia
    series.append(dato)
    resumen = dato["resumen"]
    callback = resumen["tecla_a_callback_ms"]
    residuo = dato["alineacion"]["residuo_max_ms"]
    salida.writerow([
        prefijo.name, tolerancia, residuo, resumen["confirmadas"], resumen["ordenes"],
        callback["n"], resumen["a_tiempo"], resumen["con_plazo"],
        callback.get("p50"), callback.get("p95"),
    ])

(directorio / "eco-lector.json").write_text(
    json.dumps({"series": series}, ensure_ascii=False, indent=2) + "\n", encoding="utf-8",
)
