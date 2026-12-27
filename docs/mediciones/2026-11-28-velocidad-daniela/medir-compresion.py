#!/usr/bin/env python3
"""Mide la compresión temporal R2 sin cambiar el tono del PCM."""
import argparse
from ctypes import CDLL, POINTER, c_double, c_float, c_int, c_uint, c_void_p
from pathlib import Path
from statistics import median
import time

RATE = 22050
BLOCK = 256
OPCIONES = 0x00000001 | 0x00100000 | 0x00010000
FACTORES = {"corto": 2.2 / 3, "medio": 1.7778 / 3, "largo": 1.6963 / 3}
CANALES = POINTER(c_float) * 1


def api():
    lib = CDLL("librubberband.so.2")
    firmas = {
        "new": (c_void_p, c_uint, c_uint, c_int, c_double, c_double),
        "delete": (None, c_void_p),
        "set_max_process_size": (None, c_void_p, c_uint),
        "get_preferred_start_pad": (c_uint, c_void_p),
        "get_start_delay": (c_uint, c_void_p),
        "process": (None, c_void_p, CANALES, c_uint, c_int),
        "available": (c_int, c_void_p),
        "retrieve": (c_uint, c_void_p, CANALES, c_uint),
    }
    funciones = {}
    for nombre, (resultado, *argumentos) in firmas.items():
        funcion = getattr(lib, f"rubberband_{nombre}")
        funcion.restype, funcion.argtypes = resultado, argumentos
        funciones[nombre] = funcion
    return funciones


def comprimir(dsp, entrada, factor, con_cola):
    estado = dsp["new"](RATE, 1, OPCIONES, factor, 1.0)
    if not estado:
        raise RuntimeError("Falló la creación de Rubber Band.")
    try:
        return procesar(dsp, estado, entrada, con_cola)
    finally:
        dsp["delete"](estado)


def procesar(dsp, estado, entrada, con_cola):
    dsp["set_max_process_size"](estado, BLOCK)
    relleno = dsp["get_preferred_start_pad"](estado)
    descartar = dsp["get_start_delay"](estado)
    cola = [0.0] * relleno if con_cola else []
    datos = [0.0] * relleno + entrada + cola
    salida = []
    primer_pcm = None
    temporal = (c_float * BLOCK)()
    canal_salida = CANALES(temporal)
    comienzo = time.perf_counter_ns()
    for inicio in range(0, len(datos), BLOCK):
        bloque = datos[inicio : inicio + BLOCK]
        pcm = (c_float * len(bloque))(*bloque)
        dsp["process"](estado, CANALES(pcm), len(bloque), inicio + len(bloque) == len(datos))
        while (disponibles := dsp["available"](estado)) > 0:
            escritos = dsp["retrieve"](estado, canal_salida, min(disponibles, BLOCK))
            if escritos == 0:
                raise RuntimeError("Salida disponible sin muestras recuperadas.")
            saltar = min(descartar, escritos)
            descartar -= saltar
            salida.extend(temporal[saltar:escritos])
            if primer_pcm is None and salida:
                primer_pcm = max(0, inicio + len(bloque) - relleno)
    if dsp["available"](estado) != -1 or primer_pcm is None:
        raise RuntimeError("El stretcher no terminó con PCM.")
    return salida, primer_pcm, time.perf_counter_ns() - comienzo


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pcm", type=Path, nargs="+")
    parser.add_argument("--salida", type=Path, required=True)
    parser.add_argument("--relleno-final", action="store_true")
    args = parser.parse_args()
    dsp = api()
    args.salida.mkdir(parents=True, exist_ok=True)
    print("entrada,factor,relacion_tiempo,muestras,objetivo,salida_natural,entrada_hasta_pcm,tiempo_pared_ms")
    for captura in args.pcm:
        contenido = captura.read_bytes()
        entrada = list((c_float * (len(contenido) // 4)).from_buffer_copy(contenido))
        for nombre, factor in FACTORES.items():
            repeticiones = [comprimir(dsp, entrada, factor, args.relleno_final) for _ in range(5)]
            salida, primera, _ = repeticiones[0]
            meta = round(len(entrada) * factor)
            assert all(datos == salida and inicio == primera for datos, inicio, _ in repeticiones)
            muestras = bytes((c_float * min(meta, len(salida)))(*salida[:meta]))
            (args.salida / f"{captura.stem}-{nombre}.f32le").write_bytes(muestras)
            pared_ms = median(pared for _, _, pared in repeticiones) / 1e6
            print(f"{captura.stem},{nombre},{factor:.6f},{len(entrada)},{meta},{len(salida)},{primera},{pared_ms:.3f}")


if __name__ == "__main__":
    main()
