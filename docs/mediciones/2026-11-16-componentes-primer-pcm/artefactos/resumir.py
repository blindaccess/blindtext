"""Resumen frío por proceso; nunca agrupa percentiles de causas heterogéneas."""
import csv
import json
from pathlib import Path
import sys

from primer_pcm import leer, resumir
from traza_componentes import leer as validar


def guardar(ruta, datos):
    ruta.write_text(json.dumps(datos, ensure_ascii=False, indent=2) + "\n")


def primer_pcm(raiz):
    salida = []
    for ruta in sorted(raiz.glob("quantum-*/*/serie.csv")):
        registros = leer(ruta)
        resumen = resumir(registros)
        fila = {"condicion": ruta.parent.parent.name, "proceso": ruta.parent.name,
                "p50_ns": resumen.p50_ns, "p95_ns": resumen.p95_ns,
                "p99_ns": resumen.p99_ns, "inicial_ns": resumen.inicial_ns}
        traza = ruta.parent / "traza.csv"
        if traza.exists():
            detalle = validar(traza, registros)
            guardar(ruta.parent / "validacion-independiente.json", detalle)
            fila["traza_validada"] = True
            fila["componentes_calientes"] = detalle["grupos"]["medicion"]
        salida.append(fila)
    guardar(raiz / "comparacion-primer-pcm.json", salida)
    return salida


def percentiles(valores):
    valores = sorted(valores)
    return {f"p{p}_ns": valores[(len(valores) * p + 99) // 100 - 1]
            for p in (50, 95, 99)}


def trozos(raiz):
    ruta = raiz / "trozos" / "samples.csv"
    if not ruta.exists():
        return []
    filas = list(csv.DictReader(ruta.open()))
    casos = sorted({f["case"] for f in filas})
    resumen = []
    for caso in casos:
        grupo = [f for f in filas if f["case"] == caso and f["phase"] == "measure"]
        datos = {"caso": caso, "solicitado_ms": int(grupo[0]["request_ms"]),
                 "calientes": len(grupo), "bloques_observados": sorted({int(f["first_block_samples"]) for f in grupo})}
        for campo in ("first_positive_delta_ns", "first_signal_delta_ns", "wall_ns", "cpu_ns"):
            datos[campo] = percentiles([int(f[campo]) for f in grupo])
        resumen.append(datos)
    guardar(raiz / "comparacion-trozos.json", resumen)
    return resumen


def main():
    raiz = Path(sys.argv[1]).resolve(strict=True)
    salida = primer_pcm(raiz)
    trozos(raiz)
    print(json.dumps([{k: v for k, v in f.items() if k != "componentes_calientes"}
                      for f in salida], indent=2))


if __name__ == "__main__":
    main()
