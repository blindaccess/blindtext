#!/usr/bin/env python3
"""Contrasta la ficha de un foco transitorio con la de un foco estable."""

import argparse
import importlib.util
import os
from pathlib import Path
import sys

RECURSO = (
    Path(__file__).resolve().parents[1] / "2026-11-30-contrapresion-atspi" / "rescate-foco.py"
)
ESPEC = importlib.util.spec_from_file_location("banco_rescate_foco", RECURSO)
rescate = importlib.util.module_from_spec(ESPEC)
ESPEC.loader.exec_module(rescate)
banco = rescate.banco
GLib = banco.GLib

CASOS = ("vigente", "destruido", "sin-respuesta")
NOMBRE_VIEJO = "Nombre anterior del transitorio"
NOMBRE_NUEVO = "Nombre vigente del transitorio"
ESTABLE = "Nombre estable del espejo"


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        opciones = argparse.Namespace(escenario="caliente", objetos=2, eventos=2, semilla=1)
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], opciones)
        self.caso = caso
        self.activo = None
        self.transitorio, self.estable = self.enfocables
        self.transitorio.nombre = NOMBRE_VIEJO
        self.estable.nombre = ESTABLE
        self.pedido_sin_respuesta = None

    def empezar(self):
        self.transitorio.nombre = NOMBRE_NUEVO
        GLib.timeout_add(80, self.enfocar, self.transitorio)
        GLib.timeout_add(800, self.enfocar, self.estable)
        return GLib.SOURCE_REMOVE

    def enfocar(self, objeto):
        self.activo = objeto.ruta
        cuerpo = GLib.Variant(
            "(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), {})
        )
        self.aplicacion.emit_signal(
            None, objeto.ruta, "org.a11y.atspi.Event.Object", "StateChanged", cuerpo
        )
        self.aplicacion.flush_sync(None)
        self.emitidos += 1
        banco.informar(f"foco: {objeto.ruta}")
        return GLib.SOURCE_REMOVE

    def estados_de(self, objeto):
        estados = super().estados_de(objeto).copy()
        if objeto.ruta == self.transitorio.ruta:
            estados[0] |= 1 << 28
            if self.activo == objeto.ruta and self.caso == "destruido":
                estados[0] |= 1 << 6
        if self.activo == objeto.ruta:
            estados[0] |= 1 << 12
        return estados

    def metodo_accesible(self, conexion, remitente, ruta, interfaz, metodo, parametros, retorno):
        if metodo == "GetState" and self.activo:
            banco.informar(f"GetState: {ruta}")
            if ruta == self.transitorio.ruta and self.caso == "sin-respuesta":
                self.pedido_sin_respuesta = retorno
                return None
        return super().metodo_accesible(
            conexion, remitente, ruta, interfaz, metodo, parametros, retorno
        )


def comprobar(binario, caso):
    traza, salida = rescate.observar_lector(binario, [__file__, "--proveedor", caso], eventos=2)
    dichos = [linea for linea in salida.splitlines() if "frase=" in linea]
    assert NOMBRE_VIEJO not in salida, salida
    veces = sum(NOMBRE_NUEVO in linea for linea in dichos)
    assert veces == int(caso == "vigente"), salida
    assert sum(ESTABLE in linea for linea in dichos) == 1, salida
    estados = [linea for linea in traza.splitlines() if linea.startswith("GetState:")]
    assert estados == [f"GetState: {banco.RAIZ}/2"], traza
    print(caso + "\n" + traza.rstrip())
    print("\n".join(dichos))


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
