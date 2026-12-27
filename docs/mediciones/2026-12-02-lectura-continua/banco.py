#!/usr/bin/env python3
"""Mide el comando Decir todo en un bus AT-SPI privado, sin teclado virtual."""

import argparse
import importlib.util
import os
from pathlib import Path

RECURSO = (
    Path(__file__).resolve().parents[1] / "2026-11-30-contrapresion-atspi" / "rescate-foco.py"
)
ESPEC = importlib.util.spec_from_file_location("banco_rescate", RECURSO)
rescate = importlib.util.module_from_spec(ESPEC)
ESPEC.loader.exec_module(rescate)
banco = rescate.banco
GLib = banco.GLib

CASOS = {
    "seleccionable": (1, 1, 0),
    "estatico": (0, 0, 0),
    "contrasena": (0, 0, 0),
    "animacion": (1, 0, 1),
    "tramo-estatico": (1, 0, 0),
    "tramo-contrasena": (1, 0, 0),
}
FRASES = ("Primera frase del enlace inverso.", "Segunda frase del enlace inverso.", "Frase del señuelo.")


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        self.activo = None
        if caso == "animacion":
            os.environ["BLINDTEXT_FLUJO_TRAMO"] = caso
        elif caso.startswith("tramo-"):
            os.environ["BLINDTEXT_FLUJO_TRAMO"] = caso.removeprefix("tramo-")
        else:
            os.environ["BLINDTEXT_FLUJO_LECTURA"] = caso
        argumentos = argparse.Namespace(
            escenario="flujo-inverso", objetos=3, eventos=2, semilla=1, pausa_ms=0, jitter_ms=0
        )
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], argumentos)

    def estados_de(self, objeto):
        bajo, alto = super().estados_de(objeto)
        return [bajo | ((1 << 12) if objeto.ruta == self.activo else 0), alto]

    def empezar(self):
        self.emitir_foco(0)
        GLib.timeout_add(6100, self.emitir_foco, 2)

    def emitir_foco(self, indice):
        objeto = self.enfocables[indice]
        self.activo = objeto.ruta
        cuerpo = GLib.Variant("(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), {}))
        self.aplicacion.emit_signal(
            None, objeto.ruta, "org.a11y.atspi.Event.Object", "StateChanged", cuerpo
        )
        self.aplicacion.flush_sync(None)
        banco.informar(f"foco: {objeto.ruta}")
        return GLib.SOURCE_REMOVE


def comprobar(binario, caso):
    traza, salida = rescate.observar_lector(binario, [__file__, "--proveedor", caso], eventos=2)
    dichos = [linea for linea in salida.splitlines() if linea.startswith("dicho:")]
    esperado = CASOS[caso]
    efectivo = tuple(sum(frase in linea for linea in dichos) for frase in FRASES)
    print(caso, flush=True)
    print(traza, end="", flush=True)
    print("\n".join(dichos), flush=True)
    assert efectivo == esperado, (caso, efectivo, esperado, salida)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--proveedor", choices=CASOS)
    parser.add_argument("--binario", type=Path)
    opciones = parser.parse_args()
    if opciones.proveedor:
        Proveedor(opciones.proveedor).correr()
    elif opciones.binario:
        for caso in CASOS:
            comprobar(opciones.binario.resolve(), caso)
    else:
        parser.error("falta --binario")
