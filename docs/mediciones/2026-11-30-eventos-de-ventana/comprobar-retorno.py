#!/usr/bin/env python3
"""Comprueba el regreso a A y el silencio durante su cambio en segundo plano."""
import re
import sys
from pathlib import Path


def comprobar(prefijo, foco_b):
    def leer(extension):
        return Path(f"{prefijo}.{extension}").read_text()

    pasos = leer("pasos")
    assert re.search(r" foco-a-estable activa_a=True foco_a=True ", pasos)
    assert re.search(rf" cambio-inactivo-estable activa_a=False foco_a=False activa_b=True foco_b={foco_b}$",
                     pasos, re.M)
    assert re.search(r" fin activa_a=True foco_a=True activa_b=False ", pasos)

    valores = leer("valores")
    cambio = re.search(r"^(\d+) (:\S+) \S+ PropertyChange \('accessible-name'.*Cambio silencioso de A",
                       valores, re.M)
    assert cambio, "falta el cambio real de nombre accesible"
    instante, bus = int(cambio[1]), cambio[2]
    ventanas = [(int(hora), miembro, titulo) for hora, miembro, titulo in re.findall(
        rf"^(\d+) {re.escape(bus)} \S+ (Activate|Deactivate) .*<'(Ventana [AB])'>", valores, re.M)]
    anterior = [(miembro, titulo) for hora, miembro, titulo in ventanas if hora < instante]
    posterior = [(miembro, titulo) for hora, miembro, titulo in ventanas if hora > instante]
    assert anterior[-2:] == [("Deactivate", "Ventana A"), ("Activate", "Ventana B")], anterior
    assert posterior[:2] == [("Deactivate", "Ventana B"), ("Activate", "Ventana A")], posterior

    dichos = [linea.split("\t", 1)[1] for linea in leer("dichos").splitlines()
              if re.match(r"\d+\tVentana [AB]", linea)]
    aviso_b = "Ventana B, ventana. Botón de B, botón" if foco_b else "Ventana B, ventana"
    assert dichos == ["Ventana A, ventana. Botón inicial de A, botón", aviso_b,
                      "Ventana A, ventana. Cambio silencioso de A, botón"], dichos

    tramos = [(int(inicio), int(fin)) for inicio, fin in re.findall(
        r"tramo ns_inicio=(\d+) ns_fin=(\d+)", leer("tramos"))]
    regreso = next(hora for hora, miembro, titulo in ventanas
                   if hora > instante and miembro == "Activate" and titulo == "Ventana A")
    pcm_inactivo = sum(max(0, min(fin, instante + 2_500_000_000) - max(inicio, instante))
                       for inicio, fin in tramos)
    pcm_regreso = sum(max(0, min(fin, regreso + 2_500_000_000) - max(inicio, regreso))
                      for inicio, fin in tramos)
    assert pcm_inactivo == 0 and pcm_regreso > 0, (pcm_inactivo, pcm_regreso)
    print(f"Cambio en segundo plano: PCM no nulo {pcm_inactivo // 1_000_000} ms")
    print(f"Regreso a A: PCM no nulo {pcm_regreso // 1_000_000} ms")


if __name__ == "__main__":
    con_foco, sin_foco = sys.argv[1:]
    print("B con foco en el botón")
    comprobar(con_foco, True)
    print("B sin control enfocado")
    comprobar(sin_foco, False)
