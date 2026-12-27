#!/usr/bin/env python3
"""Comprueba los dichos y el audio de las dos corridas de descendiente activo."""
import re
import sys
from pathlib import Path


def leer(prefijo, extension):
    return Path(f"{prefijo}.{extension}").read_text()


def comprobar_audio(prefijo, pasos):
    tramos = [(int(inicio), int(fin)) for inicio, fin in re.findall(
        r"tramo ns_inicio=(\d+) ns_fin=(\d+)", leer(prefijo, "tramos"))]
    for nombre, inicio, debe_sonar in pasos:
        fin = inicio + 2_500_000_000
        duracion = sum(max(0, min(t1, fin) - max(t0, inicio)) for t0, t1 in tramos)
        if (duracion > 0) != debe_sonar:
            sys.exit(f"{prefijo}: {nombre}, PCM inesperado de {duracion // 1_000_000} ms")
        print(f"{nombre}: PCM no nulo {duracion // 1_000_000} ms")


def comprobar_gtk(prefijo):
    dichos = re.findall(r"\b(?:Primera|Segunda|Tercera) fila\b", leer(prefijo, "dichos"))
    assert dichos == ["Primera fila", "Segunda fila", "Tercera fila", "Primera fila"], dichos
    pasos = re.findall(r"^(\d+) (fila-\d|vuelve-fila-1) foco_tabla=True ",
                       leer(prefijo, "pasos"), re.M)
    assert [nombre for _, nombre in pasos] == ["fila-1", "fila-2", "fila-3", "vuelve-fila-1"]
    comprobar_audio(prefijo, [(nombre, int(hora), True) for hora, nombre in pasos])


def comprobar_proveedor(prefijo):
    dichos = [linea.split("\t", 1)[1] for linea in leer(prefijo, "dichos").splitlines()]
    assert dichos == [
        "Banco de latencia, ventana. Contenedor A, elemento de árbol",
        "Hijo A uno, elemento de árbol",
        "Hijo A dos, elemento de árbol",
        "Contenedor A, elemento de árbol",
        "Otro control, botón",
        "Lector cerrado.",
    ], dichos
    horas = re.findall(r"^paso: nanos=(\d+)", leer(prefijo, "proveedor"), re.M)
    nombres = ["hijo A uno", "hijo A dos", "contenedor B", "bus ajeno", "referencia nula",
               "otro foco", "contenedor A ya sin foco"]
    audible = [True, True, False, False, True, True, False]
    comprobar_audio(prefijo, [(nombre, int(hora), suena)
                              for nombre, hora, suena in zip(nombres, horas, audible, strict=True)])


if __name__ == "__main__":
    gtk, proveedor = sys.argv[1:]
    print("GTK3")
    comprobar_gtk(gtk)
    print("Proveedor aislado")
    comprobar_proveedor(proveedor)
