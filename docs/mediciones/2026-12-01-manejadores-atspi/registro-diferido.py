#!/usr/bin/env python3
"""Compara el foco con una consulta AT-SPI demorada 800 ms."""

import argparse
import importlib.util
import os
from pathlib import Path
import sys
import time

RUTA_RESCATE = (
    Path(__file__).resolve().parents[1] / "2026-11-30-contrapresion-atspi" / "rescate-foco.py"
)
ESPECIFICACION = importlib.util.spec_from_file_location("banco_rescate", RUTA_RESCATE)
rescate = importlib.util.module_from_spec(ESPECIFICACION)
ESPECIFICACION.loader.exec_module(rescate)
banco = rescate.banco
GLib = banco.GLib
Gio = banco.Gio

NOMBRES = ("Foco durante registro", "Foco tras registro")


def marcar(evento):
    banco.informar(f"{evento} nanos={time.monotonic_ns()}")


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, consulta):
        super().__init__(
            os.environ["AT_SPI_BUS_ADDRESS"],
            argparse.Namespace(escenario="frio", objetos=1, eventos=2, semilla=1),
        )
        self.consulta = consulta
        self.aviso = False
        self.registrados = 0
        self.redescubierto = False
        self.cache_demorado = False
        self.activo = None
        self.nueva = self.preparar_alta() if consulta == "alta" else None
        for objeto, nombre in zip(self.enfocables, NOMBRES, strict=True):
            objeto.nombre = nombre

    def preparar_alta(self):
        opciones = (
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
        )
        nueva = Gio.DBusConnection.new_for_address_sync(
            os.environ["AT_SPI_BUS_ADDRESS"], opciones, None, None
        )
        nueva.add_filter(self.filtrar_toolkit)
        return nueva

    def filtrar_toolkit(self, conexion, mensaje, entrada):
        if (
            entrada
            and mensaje.get_message_type() == Gio.DBusMessageType.METHOD_CALL
            and mensaje.get_interface() == "org.freedesktop.DBus.Properties"
            and mensaje.get_member() == "Get"
            and mensaje.get_body().unpack() ==
                ("org.a11y.atspi.Application", "ToolkitName")
        ):
            GLib.idle_add(self.demorar_toolkit, conexion, mensaje)
            return None
        return mensaje

    def demorar_toolkit(self, conexion, mensaje):
        marcar("ToolkitName demorado")
        GLib.timeout_add(80, self.emitir_foco, 0)
        GLib.timeout_add(800, self.responder_toolkit, conexion, mensaje)
        return GLib.SOURCE_REMOVE

    def responder_toolkit(self, conexion, mensaje):
        marcar("ToolkitName respondido")
        respuesta = mensaje.new_method_reply()
        respuesta.set_body(GLib.Variant("(v)", (GLib.Variant("s", "GTK"),)))
        conexion.send_message(respuesta, Gio.DBusSendMessageFlags.NONE)
        GLib.timeout_add(900, self.emitir_foco, 1)
        return GLib.SOURCE_REMOVE

    def emitir_alta(self):
        referencia = GLib.Variant("(so)", (self.nueva.get_unique_name(), banco.RAIZ))
        cuerpo = GLib.Variant("(siiva{sv})", ("add", 0, 0, referencia, {}))
        self.registro.emit_signal(
            None, banco.RAIZ, "org.a11y.atspi.Event.Object", "ChildrenChanged", cuerpo
        )
        self.registro.flush_sync(None)
        marcar("Alta de aplicación")
        return GLib.SOURCE_REMOVE

    def empezar(self):
        self.aviso = True
        if self.consulta == "alta":
            return self.emitir_alta()
        if self.consulta == "cache":
            self.aplicacion.emit_signal(
                None, banco.CACHE_RUTA, "org.a11y.atspi.Cache", "Ready", None
            )
            self.aplicacion.flush_sync(None)
            marcar("Cache.Ready")
            return GLib.SOURCE_REMOVE
        cuerpo = GLib.Variant("((so))", ((banco.NOMBRE_REGISTRO, banco.RAIZ),))
        self.registro.emit_signal(
            None, banco.RAIZ, "org.a11y.atspi.Socket", "Available", cuerpo
        )
        self.registro.flush_sync(None)
        marcar("Socket.Available")
        return GLib.SOURCE_REMOVE

    def emitir_foco(self, indice):
        objeto = self.enfocables[indice]
        self.activo = objeto.ruta
        cuerpo = GLib.Variant(
            "(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), {})
        )
        self.aplicacion.emit_signal(
            None, objeto.ruta, "org.a11y.atspi.Event.Object", "StateChanged", cuerpo
        )
        self.aplicacion.flush_sync(None)
        marcar(f"foco-{indice}")
        self.emitidos += 1
        return GLib.SOURCE_REMOVE

    def estados_de(self, objeto):
        estados = super().estados_de(objeto).copy()
        if objeto.ruta == self.activo:
            estados[0] |= 1 << 12
        return estados

    def metodo_registro(self, conexion, remitente, ruta, interfaz, metodo, parametros, retorno):
        if self.aviso and metodo == "RegisterEvent":
            self.registrados += 1
            if self.registrados == 1 and self.consulta == "suscripcion":
                marcar("RegisterEvent demorado")
                GLib.timeout_add(80, self.emitir_foco, 0)
                GLib.timeout_add(800, self.responder_registro, retorno)
                return
        return super().metodo_registro(
            conexion, remitente, ruta, interfaz, metodo, parametros, retorno
        )

    def responder_registro(self, retorno):
        marcar("RegisterEvent respondido")
        retorno.return_value(None)
        return GLib.SOURCE_REMOVE

    def metodo_raiz_registro(self, conexion, remitente, ruta, interfaz, metodo, parametros, retorno):
        if self.aviso and metodo == "GetChildren" and not self.redescubierto:
            self.redescubierto = True
            marcar(f"GetChildren registrados={self.registrados}")
            if self.consulta == "lista":
                GLib.timeout_add(80, self.emitir_foco, 0)
                GLib.timeout_add(800, self.responder_lista, retorno)
                return
            GLib.timeout_add(900, self.emitir_foco, 1)
        super().metodo_raiz_registro(
            conexion, remitente, ruta, interfaz, metodo, parametros, retorno
        )

    def responder_lista(self, retorno):
        marcar("GetChildren respondido")
        hijos = [(self.nombre_app, banco.RAIZ)]
        retorno.return_value(GLib.Variant("(a(so))", (hijos,)))
        GLib.timeout_add(900, self.emitir_foco, 1)
        return GLib.SOURCE_REMOVE

    def metodo_cache(self, conexion, remitente, ruta, interfaz, metodo, parametros, retorno):
        if self.consulta == "cache" and self.aviso and not self.cache_demorado:
            self.cache_demorado = True
            marcar("GetItems demorado")
            GLib.timeout_add(80, self.emitir_foco, 0)
            GLib.timeout_add(800, self.responder_cache, retorno)
            return
        super().metodo_cache(conexion, remitente, ruta, interfaz, metodo, parametros, retorno)

    def responder_cache(self, retorno):
        marcar("GetItems respondido")
        super().metodo_cache(None, None, None, None, None, None, retorno)
        GLib.timeout_add(900, self.emitir_foco, 1)
        return GLib.SOURCE_REMOVE

    def metodo_accesible(self, conexion, remitente, ruta, interfaz, metodo, parametros, retorno):
        if self.aviso and metodo == "GetState" and ruta == self.enfocables[0].ruta:
            marcar("GetState del primer foco")
        return super().metodo_accesible(
            conexion, remitente, ruta, interfaz, metodo, parametros, retorno
        )


def comprobar(binario, orden, consulta):
    traza, salida = rescate.observar_lector(
        binario, [__file__, "--proveedor", "--consulta", consulta], eventos=2
    )
    dichos = [linea for linea in salida.splitlines() if "frase=" in linea]
    lecturas = [linea for linea in traza.splitlines() if linea.startswith("GetState del primer foco")]
    respuesta = {
        "suscripcion": "RegisterEvent respondido",
        "lista": "GetChildren respondido",
        "cache": "GetItems respondido",
        "alta": "ToolkitName respondido",
    }[consulta]
    registro_incompleto = (
        consulta in ("suscripcion", "lista") and "GetChildren registrados=" not in traza
    )
    if not lecturas or respuesta not in traza or registro_incompleto:
        raise RuntimeError(f"faltaron pasos del proveedor\n{traza}\n{salida}")
    antes = traza.index(lecturas[0]) < traza.index(respuesta)
    if antes != (orden == "diferido") or any(
        sum(nombre in linea for linea in dichos) != 1 for nombre in NOMBRES
    ):
        raise RuntimeError(f"orden inesperado en {orden}\n{traza}\n{salida}")
    print(consulta + " " + orden + "\n" + traza.rstrip() + "\n" + "\n".join(dichos), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binario", type=Path)
    parser.add_argument("--orden", choices=("bloqueante", "diferido"), default="diferido")
    parser.add_argument("--consulta", choices=("suscripcion", "lista", "cache", "alta"), default="suscripcion")
    parser.add_argument("--proveedor", action="store_true")
    opciones = parser.parse_args()
    if opciones.proveedor:
        Proveedor(opciones.consulta).correr()
    elif opciones.binario:
        comprobar(opciones.binario.resolve(), opciones.orden, opciones.consulta)
    else:
        parser.error("indicá --binario")


if __name__ == "__main__":
    main()
