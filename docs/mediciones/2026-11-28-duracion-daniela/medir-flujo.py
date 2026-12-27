#!/usr/bin/env python3
"""Reproduce tramos reales de Daniela con su tiempo de llegada registrado."""
import argparse
import csv
from ctypes import c_float
import importlib.util
from pathlib import Path
import time

modulo = Path(__file__).with_name("medir-compresion.py")
especificacion = importlib.util.spec_from_file_location("compresion", modulo)
compresion = importlib.util.module_from_spec(especificacion)
especificacion.loader.exec_module(compresion)
BLOCK = compresion.BLOCK


class Procesador:
    def __init__(self, api, factor):
        self.api = api
        self.estado = api["new"](compresion.RATE, 1, compresion.OPCIONES, factor, 1.0)
        if not self.estado:
            raise RuntimeError("Falló la creación de Rubber Band.")
        self.api["set_max_process_size"](self.estado, BLOCK)
        self.relleno = self.api["get_preferred_start_pad"](self.estado)
        self.demora = self.api["get_start_delay"](self.estado)
        self.temporal = (c_float * BLOCK)()
        self.canal = compresion.CANALES(self.temporal)
        self.salida = []

    def cerrar(self):
        self.api["delete"](self.estado)

    def alimentar(self, muestras, ultimo=False):
        for inicio in range(0, len(muestras), BLOCK):
            bloque = muestras[inicio : inicio + BLOCK]
            pcm = (c_float * len(bloque))(*bloque)
            final = ultimo and inicio + len(bloque) == len(muestras)
            self.api["process"](self.estado, compresion.CANALES(pcm), len(bloque), final)
            self.recoger()

    def recoger(self):
        while (disponibles := self.api["available"](self.estado)) > 0:
            escritos = self.api["retrieve"](self.estado, self.canal, min(disponibles, BLOCK))
            if escritos == 0:
                raise RuntimeError("Había PCM disponible pero no se pudo recuperar.")
            descartar = min(self.demora, escritos)
            self.demora -= descartar
            self.salida.extend(self.temporal[descartar:escritos])


def leer(ruta):
    contenido = ruta.read_bytes()
    if len(contenido) % 4:
        raise ValueError(f"PCM incompleto en {ruta}")
    return list((c_float * (len(contenido) // 4)).from_buffer_copy(contenido))


def tramos(ruta, muestras):
    with ruta.open(newline="", encoding="utf-8") as origen:
        registros = list(csv.DictReader(origen))
    leidas = 0
    llegada_previa = 0
    for registro in registros:
        comienzo = int(registro["offset_muestras"])
        cantidad = int(registro["muestras"])
        llegada = int(registro["llegada_ns"])
        if comienzo != leidas or cantidad <= 0 or llegada < llegada_previa:
            raise ValueError(f"Secuencia de tramos inválida en {ruta}")
        leidas += cantidad
        llegada_previa = llegada
        yield llegada, muestras[comienzo:leidas]
    if leidas != len(muestras):
        raise ValueError(f"La traza y el PCM difieren en {ruta}")


def reproducir(procesador, registros):
    fin = medir(lambda: procesador.alimentar([0.0] * procesador.relleno))
    primer_ns = None
    primer_tramo = None
    for indice, (llegada, muestras) in enumerate(registros, start=1):
        fin = max(fin, llegada) + medir(lambda: procesador.alimentar(muestras))
        if primer_ns is None and len(procesador.salida) >= BLOCK:
            primer_ns, primer_tramo = fin, indice
    cola = [0.0] * procesador.relleno
    fin += medir(lambda: procesador.alimentar(cola, ultimo=True))
    if procesador.api["available"](procesador.estado) != -1:
        raise RuntimeError("El DSP no confirmó el final.")
    return primer_ns or fin, primer_tramo or len(registros), fin


def medir(operacion):
    inicio = time.perf_counter_ns()
    operacion()
    return time.perf_counter_ns() - inicio


def procesar(ruta, salida, api):
    perfil, _, repeticion = ruta.stem.split("-")
    referencia = ruta.with_name(f"{perfil}-1x-{repeticion}.f32le")
    muestras = leer(ruta)
    meta = round(referencia.stat().st_size / 4 / 3)
    factor = compresion.FACTORES[perfil]
    registros = list(tramos(ruta.with_suffix(".csv"), muestras))
    motor = Procesador(api, factor)
    try:
        primero, tramo, total = reproducir(motor, registros)
        objetivo = round(len(muestras) * factor)
        natural = len(motor.salida)
        largo = min(natural, objetivo)
        pcm = bytes((c_float * largo)(*motor.salida[:largo]))
        (salida / ruta.name).write_bytes(pcm)
        return (
            ruta.stem, len(registros), registros[0][0], primero, tramo, total,
            len(muestras), meta, objetivo, natural, largo,
        )
    finally:
        motor.cerrar()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capturas", type=Path)
    parser.add_argument("salida", type=Path)
    args = parser.parse_args()
    args.salida.mkdir(parents=True, exist_ok=True)
    api = compresion.api()
    capturas = sorted(args.capturas.glob("*-3x-*.f32le"))
    if not capturas:
        raise ValueError("No hay capturas del decodificador a 3×.")
    print("orden,tramos,primer_pcm_modelo_ns,primer_bloque_dsp_estimado_ns,tramo_primer_bloque,total_estimado_ns,muestras_entrada,meta_3x,obj_compresion,salida_natural,salida_efectiva")
    for ruta in capturas:
        print(",".join(map(str, procesar(ruta, args.salida, api))), flush=True)


if __name__ == "__main__":
    main()
