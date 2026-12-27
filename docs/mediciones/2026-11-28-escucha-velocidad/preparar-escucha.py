#!/usr/bin/env python3
"""Prepara pares de Daniela y eSpeak es-419 a duraciones comparables."""
import argparse
import csv
import importlib.util
import math
from pathlib import Path
import random
import struct
import subprocess
from tempfile import TemporaryDirectory
import wave

RUTA_DSP = Path(__file__).with_name("medir-compresion.py")
especificacion = importlib.util.spec_from_file_location("compresion", RUTA_DSP)
compresion = importlib.util.module_from_spec(especificacion)
especificacion.loader.exec_module(compresion)
TASA = compresion.RATE
VENTANA = TASA // 200
FRASES = {
    "corto": "Sí.",
    "medio": "La ventana está abierta.",
    "largo": "La ventana está abierta. El correo llegó esta mañana. Los documentos están listos para leer.",
}


def rms(pcm):
    return math.sqrt(sum(muestra * muestra for muestra in pcm) / len(pcm))


def recortar(pcm):
    bordes = []
    for inicio in range(0, len(pcm), VENTANA):
        bloque = pcm[inicio : inicio + VENTANA]
        if rms(bloque) >= 0.01:
            bordes.append(inicio)
    if not bordes:
        raise ValueError("El PCM quedó por debajo de −40 dBFS.")
    return pcm[bordes[0] : bordes[-1] + VENTANA]


def espeak(texto, wpm, ruta):
    subprocess.run(
        ["espeak-ng", "-v", "es-419", "-s", str(wpm), "-z", "-w", str(ruta), "--", texto],
        check=True,
        timeout=10,
    )
    with wave.open(str(ruta), "rb") as archivo:
        if (archivo.getnchannels(), archivo.getsampwidth(), archivo.getframerate()) != (1, 2, TASA):
            raise ValueError("Se esperaba un WAV mono s16le a 22050 Hz.")
        datos = archivo.readframes(archivo.getnframes())
    return recortar([muestra / 32768 for (muestra,) in struct.iter_unpack("<h", datos)])


def daniela(entrada, meta, dsp):
    relacion = meta / len(entrada)
    for _ in range(5):
        relacion = min(1.5, max(0.55, relacion))
        salida, _, _ = compresion.comprimir(dsp, entrada, relacion, True)
        longitud = round(len(entrada) * relacion)
        salida = recortar(salida[:longitud])
        diferencia = len(salida) / meta
        if 0.95 <= diferencia <= 1.05:
            return salida, relacion
        relacion /= diferencia
    raise ValueError("No se pudo igualar la duración activa a ±5 %.")


def escribir(ruta, muestras, objetivo, longitud):
    ganancia = objetivo / rms(muestras)
    rampa = round(TASA * 0.003)
    pcm = []
    for indice, valor in enumerate(muestras):
        peso = min(1.0, indice / rampa, (len(muestras) - 1 - indice) / rampa)
        pcm.append(round(valor * ganancia * peso * 32767))
    pcm.extend([0] * (longitud - len(pcm)))
    with wave.open(str(ruta), "wb") as archivo:
        archivo.setnchannels(1)
        archivo.setsampwidth(2)
        archivo.setframerate(TASA)
        archivo.writeframes(struct.pack(f"<{len(pcm)}h", *pcm))


def generar(capturas, salida, clave):
    dsp = compresion.api()
    salida.mkdir()
    ordenes = [(perfil, wpm) for wpm in (350, 450) for perfil in FRASES]
    random.SystemRandom().shuffle(ordenes)
    with clave.open("x", newline="", encoding="utf-8") as archivo, TemporaryDirectory() as tmp:
        escritor = csv.writer(archivo, lineterminator="\n")
        escritor.writerow(("par", "perfil", "espeak_wpm", "relacion_daniela", "daniela_muestras", "espeak_muestras", "A", "B"))
        for numero, (perfil, wpm) in enumerate(ordenes, 1):
            pcm = (capturas / f"{perfil}-3x-1.f32le").read_bytes()
            original = recortar([muestra for (muestra,) in struct.iter_unpack("<f", pcm)])
            motor_espeak = espeak(FRASES[perfil], wpm, Path(tmp) / "espeak.wav")
            motor_daniela, relacion = daniela(original, len(motor_espeak), dsp)
            pareja = [("Daniela", motor_daniela), ("eSpeak", motor_espeak)]
            random.SystemRandom().shuffle(pareja)
            longitud = max(len(motor_daniela), len(motor_espeak))
            nivel = min(0.14, *(0.90 * rms(datos) / max(map(abs, datos)) for _, datos in pareja))
            for letra, (_, datos) in zip(("A", "B"), pareja):
                escribir(salida / f"{numero:02d}-{letra}.wav", datos, nivel, longitud)
            escritor.writerow((numero, perfil, wpm, round(relacion, 5), len(motor_daniela), len(motor_espeak), pareja[0][0], pareja[1][0]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capturas", type=Path)
    parser.add_argument("salida", type=Path)
    parser.add_argument("clave", type=Path)
    args = parser.parse_args()
    generar(args.capturas, args.salida, args.clave)


if __name__ == "__main__":
    main()
