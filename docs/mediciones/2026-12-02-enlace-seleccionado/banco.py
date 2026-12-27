#!/usr/bin/env python3
"""Prueba Object.LinkSelected con un bus privado y el lector de voz real."""

import argparse
import importlib.util
import os
from pathlib import Path

RECURSO = (
    Path(__file__).resolve().parents[1] / "2026-11-30-contrapresion-atspi" / "rescate-foco.py"
)
ESPEC = importlib.util.spec_from_file_location("rescate_foco", RECURSO)
rescate = importlib.util.module_from_spec(ESPEC)
ESPEC.loader.exec_module(rescate)
banco = rescate.banco
GLib = banco.GLib
HIPERTEXTO = "org.a11y.atspi.Hypertext"
ENLACE = "org.a11y.atspi.Hyperlink"
CASOS = {
    "vigente": ("Guía, enlace seleccionado", "Descarga, enlace seleccionado"),
    "referencias": (),
    "caducado": (),
    "sin-nombre": ("Enlace seleccionado",),
}


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        parametros = argparse.Namespace(
            escenario="caliente", objetos=3, eventos=2, semilla=1, pausa_ms=0, jitter_ms=0
        )
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], parametros)
        self.caso = caso
        self.activo = None
        self.suscrito = False
        self.origen, self.ajeno, self.final = self.enfocables
        self.origen.nombre = "Página de ensayo"
        self.final.nombre = "Foco posterior"
        self.anclas = {
            1: self.crear_ancla(1, "Guía"),
            2: self.crear_ancla(2, "Descarga"),
            3: self.crear_ancla(3, ""),
        }

    def crear_ancla(self, indice, nombre):
        ruta = self.origen.ruta + f"/ancla{indice}"
        objeto = banco.Objeto(ruta, nombre, 88, self.origen.ruta, indice - 1, 0)
        self.objetos.append(objeto)
        self.por_ruta[ruta] = objeto
        self.origen.hijos += 1
        return ruta

    def publicar(self):
        super().publicar()
        for objeto in (self.origen, self.ajeno):
            self.registrar(objeto.ruta, HIPERTEXTO, "GetLink")
        for indice in self.anclas:
            self.registrar(self.ruta_enlace(indice), ENLACE, "GetObject")

    def registrar(self, ruta, interfaz, metodo):
        xml = (
            f'<node><interface name="{interfaz}"><method name="{metodo}">'
            '<arg type="i" direction="in"/><arg type="(so)" direction="out"/>'
            '</method></interface></node>'
        )
        info = banco.Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0]
        assert self.aplicacion.register_object(ruta, info, self.consultar, None, None)

    def metodo_registro(self, conexion, remitente, ruta, interfaz, metodo, args, retorno):
        if metodo == "RegisterEvent" and args.unpack()[0] == "object:link-selected":
            self.suscrito = True
        return super().metodo_registro(conexion, remitente, ruta, interfaz, metodo, args, retorno)

    def estados_de(self, objeto):
        bajo, alto = super().estados_de(objeto)
        return [bajo | ((1 << 12) if objeto.ruta == self.activo else 0), alto]

    def interfaces_de(self, ruta):
        interfaces = super().interfaces_de(ruta)
        if ruta in (self.origen.ruta, self.ajeno.ruta):
            interfaces.append(HIPERTEXTO)
        return interfaces

    def propiedad_accesible(self, conexion, remitente, ruta, interfaz, propiedad):
        if propiedad == "Name" and ruta in self.anclas.values():
            banco.informar(f"consulta: Name ruta={ruta}")
        return super().propiedad_accesible(conexion, remitente, ruta, interfaz, propiedad)

    def ruta_enlace(self, indice):
        return self.origen.ruta + f"/enlace{indice}"

    def consultar(self, _conexion, _remitente, ruta, _interfaz, metodo, argumentos, retorno):
        (indice,) = argumentos.unpack()
        banco.informar(f"consulta: {metodo} ruta={ruta} índice={indice}")
        if metodo == "GetLink":
            correcta = indice in self.anclas and (self.caso != "referencias" or indice == 1)
            destino = (self.nombre_app, self.ruta_enlace(indice)) if correcta else ("", banco.NULA)
            return self.responder(retorno, destino)
        assert indice == 0, indice
        enlace = int(ruta.rpartition("enlace")[2])
        destino = (self.nombre_app, self.anclas[enlace])
        if self.caso == "referencias":
            destino = (":1.99", destino[1])
        if self.caso == "caducado":
            self.emitir_foco(self.final)
            GLib.timeout_add(120, self.responder, retorno, destino)
            return None
        return self.responder(retorno, destino)

    @staticmethod
    def responder(retorno, destino):
        retorno.return_value(GLib.Variant("((so))", (destino,)))
        return GLib.SOURCE_REMOVE

    def empezar(self):
        assert self.suscrito
        self.emitir_foco(self.origen)
        if self.caso == "vigente":
            self.programar(self.origen, ((650, 1), (660, 1), (3100, 1), (3750, 2)))
            GLib.timeout_add(6100, self.emitir_foco, self.final)
        elif self.caso == "referencias":
            self.programar(self.ajeno, ((540, 1),))
            self.programar(self.origen, ((690, -1), (830, 1), (1200, 2)))
            GLib.timeout_add(1800, self.emitir_foco, self.final)
        elif self.caso == "caducado":
            self.programar(self.origen, ((650, 1),))
        else:
            self.programar(self.origen, ((650, 3),))
            GLib.timeout_add(3650, self.emitir_foco, self.final)
        return GLib.SOURCE_REMOVE

    def programar(self, objeto, envios):
        for demora, indice in envios:
            GLib.timeout_add(demora, self.senal, objeto, "LinkSelected", "", indice)

    def emitir_foco(self, objeto):
        self.activo = objeto.ruta
        return self.senal(objeto, "StateChanged", "focused", 1)

    def senal(self, objeto, miembro, detalle, dato):
        cuerpo = GLib.Variant("(siiva{sv})", (detalle, dato, 0, GLib.Variant("i", 0), {}))
        self.aplicacion.emit_signal(
            None, objeto.ruta, "org.a11y.atspi.Event.Object", miembro, cuerpo
        )
        self.aplicacion.flush_sync(None)
        banco.informar(f"emitido: {miembro} {objeto.ruta} dato={dato}")
        return GLib.SOURCE_REMOVE


def comprobar(binario, caso):
    traza, salida = rescate.observar_lector(binario, [__file__, "--proveedor", caso], eventos=2)
    frases = [
        linea.partition('frase="')[2].removesuffix('"')
        for linea in salida.splitlines()
        if linea.startswith("dicho:")
    ]
    avisos = tuple(frase for frase in frases if "enlace seleccionado" in frase.lower())
    print(caso, flush=True)
    print(traza, end="", flush=True)
    print("\n".join(frases), flush=True)
    assert avisos == CASOS[caso], (avisos, CASOS[caso])
    assert "Foco posterior, botón" in frases
    assert traza.count("consulta: GetLink ") == (2 if caso in ("vigente", "referencias") else 1)
    assert traza.count("consulta: GetObject ") == (2 if caso == "vigente" else 1)
    nombres = {"vigente": 2, "sin-nombre": 1, "referencias": 0, "caducado": 0}
    assert traza.count("consulta: Name ") == nombres[caso]
    for linea in salida.splitlines():
        if linea.startswith("dicho:") and "enlace seleccionado" in linea.lower():
            causa = linea.split("causa=", 1)[1].split()[0]
            assert f"nombre=voz_primer_pcm causa={causa} " in salida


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
