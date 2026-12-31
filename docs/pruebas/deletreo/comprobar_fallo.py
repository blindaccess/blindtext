"""Exige error intermedio, sufijo omitido, aviso único y recuperación real."""

import json
import re
import sys
from pathlib import Path
from typing import Any

from comprobar_traza import leer_llamada, leer_preparacion

ESPERADO = [
    "BT_PREPARACION",
    "BT_PHASE_BEGIN fallo texto=abc id=1",
    ("tecla", "a"),
    ("tecla", "b"),
    "BT_INJECT estado=268439807 llamada=2",
    "BT_FAULT_NOTICE id=1 estado=268439807 operacion=sintetizar_tecla",
    "BT_PHASE_BEGIN recuperacion texto=z id=2",
    ("tecla", "z"),
    "BT_PHASE_END recuperacion",
    "BT_FAULT_DONE avisos=1 duplicados=0",
    "BT_PROCESS_EXIT 0",
]
FIN_PCM = re.compile(
    r"BT_PHASE_END recuperacion muestras=([1-9][0-9]{0,9}) finito=true no_cero=true"
)


def analizar(texto: str) -> dict[str, Any]:
    if len(texto.encode()) > 1_048_576:
        raise ValueError("traza excesiva")
    pasos = []
    muestras = 0
    hilo_preparacion = None
    for linea in texto.splitlines():
        if not linea.startswith("BT_"):
            continue
        if linea.startswith("BT_CALL "):
            llamada = json.loads(linea.removeprefix("BT_CALL "))
            if not pasos:
                hilo_preparacion = leer_preparacion(llamada)
                pasos.append("BT_PREPARACION")
            else:
                pasos.append(leer_llamada(llamada))
        elif (fin := FIN_PCM.fullmatch(linea)) is not None:
            muestras = int(fin.group(1))
            pasos.append("BT_PHASE_END recuperacion")
        else:
            pasos.append(linea)
    if pasos != ESPERADO:
        raise ValueError("error, aviso, llamadas o recuperación no coinciden")
    return {
        "resultado": "aprobado",
        "inyeccion": "retorno C simulado en la segunda llamada a SpeakKeyName",
        "estado": 268439807,
        "avisos": 1,
        "duplicados": 0,
        "llamadas": [["tecla", c] for c in "abz"],
        "hilo_preparacion": hilo_preparacion,
        "hilo": "hilo_voz",
        "muestras_recuperacion": muestras,
    }


def main(argumentos: list[str]) -> None:
    if len(argumentos) != 1:
        raise ValueError("uso: comprobar_fallo.py ARCHIVO")
    with Path(argumentos[0]).open("rb") as archivo:
        datos = archivo.read(1_048_577)
    if len(datos) > 1_048_576:
        raise ValueError("archivo excesivo")
    print(json.dumps(analizar(datos.decode("utf-8")), ensure_ascii=False, indent=2))


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, UnicodeError, ValueError, TypeError) as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
