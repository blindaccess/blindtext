"""Resume las marcas por causa de los focos de GTK y el costo de cada serie."""

import csv
from pathlib import Path
import re
import runpy
import sys


def resumir(series, herramientas):
    lector = runpy.run_path(str(herramientas))
    leer = lector["leer"]
    rango = lector["rango"]
    salida = csv.writer(sys.stdout, lineterminator="\n")
    salida.writerow([
        "serie", "hilos", "focos_rotulados", "primer_callback_n", "callback_p50_ms",
        "callback_p95_ms", "subcorridas", "cpu_s", "ventana_s",
    ])
    for ruta in sorted(series.glob("hilos-*.interno")):
        traza = ruta.read_text()
        serie = ruta.stem
        hilos = serie.split("-")[1]
        if "motor_voz: nombre=daniela\n" not in traza or "marcas_perdidas: cantidad=0\n" not in traza:
            print(f"{serie}: serie sin motor confirmado o sin traza completa", file=sys.stderr)
            continue
        marcas, frases, _, audio = leer(ruta)
        focos = [
            marcas[causa] for causa, frase in frases.items()
            if frase in {"Aceptar, botón", "Cancelar, botón", "texto"}
            and "evento_recibido" in marcas[causa]
        ]
        latencias = [
            (foco["primer_cuadro_audible"] - foco["evento_recibido"]) / 1e6
            for foco in focos if "primer_cuadro_audible" in foco
        ]
        assert all(latencia >= 0 for latencia in latencias)
        notas = ruta.with_suffix(".notas").read_text()
        cpu = re.search(r"^cpu_lector: ticks=(\d+) segundos=([0-9.]+) clk_tck=(\d+)$", notas, re.M)
        salida.writerow([
            serie, hilos, len(focos), len(latencias),
            round(rango(latencias, 50), 3) if latencias else "",
            round(rango(latencias, 95), 3) if latencias else "",
            audio.get("subcorridas", ""), round(int(cpu[1]) / int(cpu[3]), 3) if cpu else "",
            cpu[2] if cpu else "",
        ])


if __name__ == "__main__":
    resumir(Path(sys.argv[1]), Path(sys.argv[2]))
