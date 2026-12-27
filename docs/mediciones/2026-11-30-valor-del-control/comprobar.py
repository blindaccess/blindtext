"""Comprueba los registros del banco de valor de ambos toolkits."""
import re
import sys
from pathlib import Path


def comprobar(prefijo):
    def leer(extension):
        return Path(f"{prefijo}.{extension}").read_text()

    esperados = ("12,75", "37,5", "81,25")
    dichos = [linea.split("\t", 1)[-1] for linea in leer("dichos").splitlines()]
    numeros = [dicho for dicho in dichos if re.fullmatch(r"-?\d+(,\d+)?", dicho)]
    assert numeros == list(esperados), numeros
    valores = leer("valores")
    if prefijo.endswith("gtk3"):
        senales = ("i:0",) * 7
        respuestas = ("12.75", "37.5", "37.5", "37.5", "81.25", "0.5", "25.0")
    else:
        senales = ("d:12.75", "d:37.5", "d:45.0", "d:37.5", "d:81.25", "d:25.0")
        respuestas = ("12.75", "37.5", "37.5", "37.5", "81.25", "25.0")
    lecturas = re.findall(r"señal=(\S+) CurrentValue=d:(\S+)$", valores, re.M)
    assert lecturas == list(zip(senales, respuestas, strict=True)), lecturas
    tramos = [(int(inicio), int(fin)) for inicio, fin in re.findall(
        r"tramo ns_inicio=(\d+) ns_fin=(\d+)", leer("tramos"))]
    for linea in leer("pasos").splitlines():
        hora, paso, *_ = linea.split()
        if paso not in ("valor-12.75", "valor-37.5", "repite-37.5", "valor-81.25",
                        "progreso-50-sin-foco", "valor-25-sin-foco"):
            continue
        inicio = int(hora)
        # The close order happens one second after the last change.
        fin = inicio + 900_000_000
        duracion = sum(max(0, min(t1, fin) - max(t0, inicio)) for t0, t1 in tramos)
        debe_sonar = paso in ("valor-12.75", "valor-37.5", "valor-81.25")
        if (duracion > 0) != debe_sonar:
            sys.exit(f"{prefijo}: paso {paso}, PCM no esperado {duracion // 1_000_000} ms")
        print(f"{paso}: PCM no nulo {duracion // 1_000_000} ms")
    print("Anuncios:", ", ".join(numeros))


for argumento in sys.argv[1:]:
    print(Path(argumento).name)
    comprobar(argumento)
