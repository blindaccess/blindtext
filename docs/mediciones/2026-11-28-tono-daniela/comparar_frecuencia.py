#!/usr/bin/env python3
"""Estima la F0 de las capturas mono f32le a 22.050 Hz de la sonda."""

import argparse
import math
from pathlib import Path
import struct

FRECUENCIA = 22_050
VENTANA = round(FRECUENCIA * 0.04)
AVANCE = round(FRECUENCIA * 0.01)
RETARDO_MINIMO = FRECUENCIA // 500
RETARDO_MAXIMO = FRECUENCIA // 70


def leer(ruta):
    return [muestra for (muestra,) in struct.iter_unpack("<f", ruta.read_bytes())]


def correlacion(ventana, retardo):
    izquierda = ventana[:-retardo]
    derecha = ventana[retardo:]
    energia_izquierda = sum(muestra * muestra for muestra in izquierda)
    energia_derecha = sum(muestra * muestra for muestra in derecha)
    if min(energia_izquierda, energia_derecha) <= 1e-10:
        return 0.0
    producto = sum(a * b for a, b in zip(izquierda, derecha))
    return producto / math.sqrt(energia_izquierda * energia_derecha)


def estimar_ventana(ventana):
    coeficientes = {
        retardo: correlacion(ventana, retardo)
        for retardo in range(RETARDO_MINIMO - 1, RETARDO_MAXIMO + 2)
    }
    picos = [
        retardo
        for retardo in range(RETARDO_MINIMO, RETARDO_MAXIMO + 1)
        if coeficientes[retardo - 1] < coeficientes[retardo] >= coeficientes[retardo + 1]
    ]
    mejor = max((coeficientes[retardo] for retardo in picos), default=0.0)
    if mejor < 0.60:
        return None
    retardo = next(pico for pico in picos if coeficientes[pico] >= mejor * 0.93)
    izquierda, centro, derecha = (coeficientes[i] for i in range(retardo - 1, retardo + 2))
    curvatura = izquierda - 2 * centro + derecha
    if RETARDO_MINIMO < retardo < RETARDO_MAXIMO and abs(curvatura) > 1e-12:
        retardo += 0.5 * (izquierda - derecha) / curvatura
    frecuencia = FRECUENCIA / retardo
    return frecuencia if 70 <= frecuencia <= 500 else None


def analizar(muestras):
    periodicas = []
    con_energia = 0
    for inicio in range(0, len(muestras) - VENTANA + 1, AVANCE):
        ventana = muestras[inicio : inicio + VENTANA]
        rms = math.sqrt(sum(muestra * muestra for muestra in ventana) / VENTANA)
        if rms < 0.005:
            continue
        con_energia += 1
        frecuencia = estimar_ventana(ventana)
        if frecuencia is not None:
            periodicas.append(frecuencia)
    if not periodicas:
        raise ValueError("No se detectaron ventanas periódicas.")
    periodicas.sort()
    return periodicas[len(periodicas) // 2], len(periodicas), con_energia


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captura", type=Path, nargs="+")
    args = parser.parse_args()
    f0_base = None
    for ruta in args.captura:
        muestras = leer(ruta)
        f0, periodicas, con_energia = analizar(muestras)
        if f0_base is None:
            f0_base = f0
        print(
            f"{ruta.name} muestras={len(muestras)} segundos={len(muestras) / FRECUENCIA:.6f} "
            f"f0_hz={f0:.3f} ventanas_periodicas={periodicas} "
            f"ventanas_con_energia={con_energia} factor={f0 / f0_base:.4f}"
        )


if __name__ == "__main__":
    main()
