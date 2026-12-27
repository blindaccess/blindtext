#!/usr/bin/env python3
"""Mide el PCM que genera eSpeak NG es-419 con una voz y ocho ritmos."""
import argparse
import csv
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
import wave

FRASES = {
    "corto": "Sí.",
    "medio": "La ventana está abierta.",
    "largo": "La ventana está abierta. El correo llegó esta mañana. Los documentos están listos para leer.",
}
VELOCIDADES = (90, 130, 175, 220, 260, 350, 440, 450)


def medir(frase, velocidad, ruta):
    subprocess.run(
        ["espeak-ng", "-v", "es-419", "-s", str(velocidad), "-w", str(ruta), "--", frase],
        check=True,
        timeout=10,
        stdout=subprocess.DEVNULL,
    )
    with wave.open(str(ruta), "rb") as wav:
        muestras = wav.getnframes()
        frecuencia = wav.getframerate()
        if wav.getnchannels() != 1 or wav.getsampwidth() != 2 or muestras <= 0:
            raise ValueError("Se esperaba PCM mono de 16 bits con muestras.")
        pcm = wav.readframes(muestras)
        if len(pcm) != muestras * wav.getsampwidth():
            raise ValueError("PCM truncado.")
    return muestras, frecuencia, pcm


def tramo_con_senal(pcm, frecuencia):
    muestras = [muestra for (muestra,) in struct.iter_unpack("<h", pcm)]
    largo = frecuencia // 200
    presentes = []
    for inicio in range(0, len(muestras), largo):
        tramo = muestras[inicio : inicio + largo]
        if sum(muestra * muestra for muestra in tramo) >= len(tramo) * 328**2:
            presentes.append((inicio, len(tramo)))
    if not presentes:
        raise ValueError("PCM sin ventanas con señal a −40 dBFS.")
    final, largo_final = presentes[-1]
    return final + largo_final - presentes[0][0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    escritor = csv.writer(sys.stdout, lineterminator="\n")
    escritor.writerow((
        "frase", "wpm_pedidas", "factor_pedido_sobre_175",
        "muestras", "frecuencia_hz", "duracion_ms", "factor_real_sobre_175",
        "tramo_con_senal_ms", "factor_sobre_tramo_175", "pcm_identico_en_tres",
    ))
    with TemporaryDirectory(prefix="blindtext-espeak-") as temporal:
        ruta = Path(temporal) / "voz.wav"
        for nombre, frase in FRASES.items():
            base, frecuencia_base, pcm_base = medir(frase, 175, ruta)
            base_senal = tramo_con_senal(pcm_base, frecuencia_base)
            for velocidad in VELOCIDADES:
                mediciones = [medir(frase, velocidad, ruta) for _ in range(3)]
                muestras, frecuencia, pcm = mediciones[0]
                iguales = all(medida == (muestras, frecuencia, pcm) for medida in mediciones)
                if not iguales:
                    raise ValueError("La misma entrada produjo PCM diferente.")
                tramo = tramo_con_senal(pcm, frecuencia)
                escritor.writerow((
                    nombre, velocidad, round(velocidad / 175, 4),
                    muestras, frecuencia, round(muestras * 1000 / frecuencia, 3),
                    round(base / muestras, 4), round(tramo * 1000 / frecuencia, 3),
                    round(base_senal / tramo, 4), iguales,
                ))


if __name__ == "__main__":
    main()
