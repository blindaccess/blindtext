"""Coteja argumentos reales de C y su orden; no evalúa inteligibilidad ni latencia."""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

ORDEN = ("ordinario", "fonetico", "alfabeto")
ALFABETO = [
    "Alfa",
    "Bravo",
    "Charlie",
    "Delta",
    "Echo",
    "Foxtrot",
    "Golf",
    "Hotel",
    "India",
    "Juliett",
    "Kilo",
    "Lima",
    "Mike",
    "November",
    "Oscar",
    "Papa",
    "Quebec",
    "Romeo",
    "Sierra",
    "Tango",
    "Uniform",
    "Victor",
    "Whiskey",
    "X-ray",
    "Yankee",
    "Zulu",
]
ESPERADOS = {
    "ordinario": [("tecla", c) for c in "aÑá ,e\u0301"],
    "fonetico": [
        ("texto", "Alfa"),
        ("texto", "Bravo"),
        ("texto", "Juliett"),
        ("texto", "X-ray"),
        ("tecla", "ñ"),
        ("tecla", "á"),
        ("tecla", " "),
        ("tecla", "2"),
        ("tecla", ","),
        ("texto", "Echo"),
        ("tecla", "\u0301"),
    ],
    "alfabeto": [("texto", p) for p in ALFABETO],
}


def leer_llamada(llamada: dict[str, Any]) -> tuple[Any, Any]:
    if not isinstance(llamada, dict):
        raise ValueError("llamada sin campos")  # noqa: TRY004 # who calls it expects this one
    if set(llamada) != {"operacion", "texto", "hilo"} or llamada["hilo"] != "hilo_voz":
        raise ValueError("llamada fuera del hilo dueño o campos desconocidos")
    if not all(isinstance(v, str) for v in llamada.values()):
        raise ValueError("tipo de llamada inválido")
    return (llamada["operacion"], llamada["texto"])


def leer_preparacion(llamada: dict[str, Any]) -> str:
    if not isinstance(llamada, dict) or set(llamada) != {"operacion", "texto", "hilo"}:
        raise ValueError("preparación sin campos válidos")
    if llamada["operacion"] != "texto" or llamada["texto"] != "a":
        raise ValueError("síntesis de preparación inesperada")
    if not isinstance(llamada["hilo"], str) or not llamada["hilo"] or llamada["hilo"] == "hilo_voz":
        raise ValueError("preparación fuera del hilo preparador")
    return llamada["hilo"]


class EstadoTraza:
    """Mantiene las fases completas antes de aceptar el cierre del proceso."""

    def __init__(self) -> None:
        self.fase = None
        self.terminado = False
        self.fases = []
        self.llamadas = []
        self.totales = {}
        self.hilo_preparacion = None

    def procesar(self, linea: str) -> None:
        if self.terminado and linea.startswith(("BT_PHASE_", "BT_CALL ", "BT_PROCESS_EXIT")):
            raise ValueError("actividad después del cierre")
        if linea == "BT_PROCESS_EXIT 0":
            self.comprobar_fases()
            self.terminado = True
        elif linea.startswith("BT_PHASE_BEGIN "):
            self.abrir(linea.removeprefix("BT_PHASE_BEGIN "))
        elif linea.startswith("BT_CALL "):
            self.registrar(json.loads(linea.removeprefix("BT_CALL ")))
        elif linea.startswith("BT_PHASE_END "):
            self.cerrar(linea.split())

    def abrir(self, nombre: str) -> None:
        if self.hilo_preparacion is None or self.fase is not None or len(self.fases) >= len(ORDEN):
            raise ValueError("fase inesperada o solapada")
        if nombre != ORDEN[len(self.fases)]:
            raise ValueError("fase desordenada")
        self.fase = nombre
        self.llamadas = []

    def registrar(self, llamada: dict[str, Any]) -> None:
        if self.fase is None and not self.fases and self.hilo_preparacion is None:
            self.hilo_preparacion = leer_preparacion(llamada)
            return
        if self.fase is None:
            raise ValueError("llamada fuera de fase")
        self.llamadas.append(leer_llamada(llamada))

    def cerrar(self, campos: list[str]) -> None:
        if len(campos) != 5 or campos[1] != self.fase:
            raise ValueError("fin de fase inesperado")
        if campos[3:] != ["finito=true", "no_cero=true"]:
            raise ValueError("PCM inválido")
        if not campos[2].startswith("muestras=") or not campos[2][9:].isdecimal():
            raise ValueError("cantidad de muestras inválida")
        muestras = int(campos[2][9:])
        if muestras <= 0 or self.llamadas != ESPERADOS[self.fase]:
            raise ValueError("llamadas omitidas, repetidas, cambiadas o desordenadas")
        self.totales[self.fase] = {"muestras": muestras, "llamadas": self.llamadas}
        self.fases.append(self.fase)
        self.fase = None

    def comprobar_fases(self) -> None:
        if self.fase is not None or tuple(self.fases) != ORDEN:
            raise ValueError("traza incompleta")

    def resultado(self) -> dict[str, Any]:
        self.comprobar_fases()
        if not self.terminado:
            raise ValueError("falta cierre normal del proceso")
        return {
            "resultado": "aprobado",
            "hilo_preparacion": self.hilo_preparacion,
            "hilo": "hilo_voz",
            "fases": self.totales,
        }


def analizar(texto: str) -> dict[str, Any]:
    if len(texto.encode()) > 1_048_576:
        raise ValueError("traza excesiva")
    estado = EstadoTraza()
    for linea in texto.splitlines():
        estado.procesar(linea)
    return estado.resultado()


def main(argumentos: list[str]) -> None:
    if len(argumentos) != 1:
        raise ValueError("uso: comprobar_traza.py ARCHIVO")
    with Path(argumentos[0]).open("rb") as archivo:
        datos = archivo.read(1_048_577)
    if len(datos) > 1_048_576:
        raise ValueError("archivo excesivo")
    resultado = analizar(datos.decode("utf-8"))
    print(json.dumps(resultado, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, UnicodeError, ValueError, TypeError) as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
