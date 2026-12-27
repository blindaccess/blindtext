#!/usr/bin/env python3
"""Prueba en Debian el resumen hablado del documento tras LoadComplete."""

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
TITULO = "Guía de prueba"
PREFIJO = "Documento cargado"
CASOS = {
    "activa": (f"{PREFIJO}, {TITULO}",),
    "fondo": (),
    "cancelada": (),
    "recarga": (f"{PREFIJO}, {TITULO}", PREFIJO),
}
SECUENCIAS = {
    "activa": ((850, "LoadComplete"), (1500, "LoadComplete")),
    "fondo": ((850, "LoadComplete"),),
    "cancelada": ((850, "LoadStopped"), (1500, "LoadComplete")),
    "recarga": ((850, "LoadComplete"), (2400, "Reload"), (3100, "LoadComplete")),
}


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        self.activo = None
        self.caso = caso
        argumentos = argparse.Namespace(
            escenario="flujo-inverso", objetos=3, eventos=2, semilla=1, pausa_ms=0, jitter_ms=0
        )
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], argumentos)
        self.documento, self.control, self.otro = self.enfocables
        self.documento.rol = 95  # ATSPI_ROLE_DOCUMENT_WEB
        self.documento.nombre = TITULO
        self.documento.hijos = 1
        self.control.padre = self.documento.ruta
        self.control.indice = 0
        marco = self.por_ruta[self.documento.padre]
        marco.hijos -= 1
        self.otro.indice = 1

    def estados_de(self, objeto):
        bajo, alto = super().estados_de(objeto)
        return [bajo | ((1 << 12) if objeto.ruta == self.activo else 0), alto]

    def empezar(self):
        primer, ultimo = self.control, self.otro
        if self.caso == "fondo":
            primer, ultimo = ultimo, primer
        self.emitir_foco(primer)
        for demora, miembro in SECUENCIAS[self.caso]:
            GLib.timeout_add(demora, self.emitir_documento, miembro)
        GLib.timeout_add(6100, self.emitir_foco, ultimo)

    def emitir_documento(self, miembro):
        self.emitir_senal("Document", self.documento.ruta, miembro, "", 0)
        return GLib.SOURCE_REMOVE

    def emitir_foco(self, objeto):
        self.activo = objeto.ruta
        self.emitir_senal("Object", objeto.ruta, "StateChanged", "focused", 1)
        return GLib.SOURCE_REMOVE

    def emitir_senal(self, clase, ruta, miembro, detalle, dato):
        cuerpo = GLib.Variant("(siiva{sv})", (detalle, dato, 0, GLib.Variant("i", 0), {}))
        self.aplicacion.emit_signal(None, ruta, "org.a11y.atspi.Event." + clase, miembro, cuerpo)
        self.aplicacion.flush_sync(None)
        banco.informar(f"emitido: {miembro} {ruta}")


def comprobar(binario, caso):
    traza, salida = rescate.observar_lector(binario, [__file__, "--proveedor", caso], eventos=2)
    dichos = [
        linea.partition('frase="')[2].removesuffix('"')
        for linea in salida.splitlines()
        if linea.startswith("dicho:")
    ]
    avisos = tuple(frase for frase in dichos if frase.startswith(PREFIJO))
    print(caso, flush=True)
    print(traza, end="", flush=True)
    print("\n".join(dichos), flush=True)
    assert avisos == CASOS[caso], (caso, avisos, CASOS[caso], salida)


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
