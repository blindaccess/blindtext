#!/usr/bin/env python3
"""Prueba señales de ventana y documento y su efecto sobre el espejo vía D-Bus privado."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

RECURSO = (
    Path(__file__).resolve().parents[1] / "2026-11-30-contrapresion-atspi" / "rescate-foco.py"
)
ESPEC = importlib.util.spec_from_file_location("banco_rescate_foco", RECURSO)
rescate = importlib.util.module_from_spec(ESPEC)
ESPEC.loader.exec_module(rescate)
banco = rescate.banco
GLib = banco.GLib
MARCO = banco.ROOT + "/1"
PADRE = banco.ROOT + "/100"
EVENTOS_DOCUMENTO = {
    "atributos": "AttributesChanged",
    "recarga": "Reload",
    "contenido": "ContentChanged",
    "cancelar-carga": "LoadStopped",
    "terminar-carga": "LoadComplete",
}
CASOS = {
    "nombre": "window:property-change",
    "maximizar": "window:maximize",
    "escritorio": "window:minimize",
    "cerrar": "window:close",
    "reubicar": "window:reparent",
    "mover": "window:move",
    "redimensionar": "window:resize",
    "plegar": "window:shade",
    "desplegar": "window:unshade",
    "subir": "window:raise",
    "bajar": "window:lower",
    "cajas-de-texto": "object:text-bounds-changed",
    "terminal-columnas": "terminal:columncount-changed",
    "terminal-lineas": "terminal:linecount-changed",
    "terminal-caracteres": "terminal:charwidth-changed",
    "atributos": "document:attributes-changed",
    "estilo": "window:restyle",
    "recarga": "document:reload",
    "contenido": "document:content-changed",
    "cancelar-carga": "document:load-stopped",
    "terminar-carga": "document:load-complete",
}
CAMBIOS_CARGA = frozenset(("cancelar-carga", "terminar-carga"))
PREPARAN_ATRIBUTOS = frozenset((*EVENTOS_DOCUMENTO, "estilo")) - CAMBIOS_CARGA
CAMBIOS_GEOMETRIA = {
    "mover": ("Window", "Move"),
    "redimensionar": ("Window", "Resize"),
    "plegar": ("Window", "Shade"),
    "desplegar": ("Window", "uUshade"),
    "subir": ("Window", "Raise"),
    "bajar": ("Window", "Lower"),
    "cajas-de-texto": ("Object", "TextBoundsChanged"),
    "terminal-columnas": ("Terminal", "ColumncountChanged"),
    "terminal-lineas": ("Terminal", "LinecountChanged"),
    "terminal-caracteres": ("Terminal", "CharwidthChanged"),
}
NOMBRE = "Ventana renovada"
# The cases that emit from the first control instead of the frame.
PROVEEDOR_RUTAS = {
    caso: banco.ROOT + "/2"
    for caso in CAMBIOS_GEOMETRIA
    if caso == "cajas-de-texto" or caso.startswith("terminal-")
}


class Proveedor(banco.ApplicationFalse):
    def __init__(self, caso):
        parametros = argparse.Namespace(scenario="caliente", objects=1, events=1, seed=1)
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], parametros)
        self.caso = caso
        self.suscripciones = set()
        self.emitido = False
        if caso == "reubicar":
            padre = banco.Object(PADRE, "Nuevo contenedor", banco.ROLE_FRAME, banco.ROOT, 1, 0)
            self.objects.append(padre)
            self.per_path[PADRE] = padre
            self.per_path[banco.ROOT].children += 1
        if caso in EVENTOS_DOCUMENTO:
            self.per_path[MARCO].role = 95
            self.per_path[MARCO].object_name = "Documento de prueba"
        self.objeto_geometria = MARCO
        if caso == "cajas-de-texto":
            campo = self.focusable[0]
            campo.role = banco.ROLE_TEXT
            campo.object_name = "Campo de prueba"
            self.texts[campo.file_path] = "Texto del campo"
            self.objeto_geometria = campo.file_path
        elif caso.startswith("terminal-"):
            campo = self.focusable[0]
            campo.role = 60
            campo.object_name = "Terminal de prueba"
            self.texts[campo.file_path] = "$ ls"
            self.objeto_geometria = campo.file_path

    def method_record(self, conexion, remitente, ruta, interfaz, metodo, args, retorno):
        if metodo == "RegisterEvent":
            self.suscripciones.add(args.unpack()[0])
        return super().method_record(conexion, remitente, ruta, interfaz, metodo, args, retorno)

    def method_cache(self, conexion, remitente, ruta, interfaz, metodo, args, retorno):
        super().method_cache(conexion, remitente, ruta, interfaz, metodo, args, retorno)
        if not self.emitido and self.caso not in PREPARAN_ATRIBUTOS:
            self.emitido = True
            GLib.idle_add(self.emitir)

    def states_of(self, objeto):
        if self.caso in CAMBIOS_CARGA and objeto.file_path in (MARCO, banco.ROOT):
            bajo, alto = banco.STATES_BUTTON
            return [bajo | (1 << 3), alto]
        if self.caso in PREPARAN_ATRIBUTOS and objeto.file_path == MARCO:
            return banco.STATES_BUTTON
        return super().states_of(objeto)

    def method_accessible(self, conexion, remitente, ruta, interfaz, metodo, args, retorno):
        super().method_accessible(conexion, remitente, ruta, interfaz, metodo, args, retorno)
        if self.caso in PREPARAN_ATRIBUTOS and ruta == MARCO and metodo == "GetAttributes":
            banco.inform("GetAttributes confirmado")
            if not self.emitido:
                self.emitido = True
                GLib.idle_add(self.emitir)

    def emitir(self):
        suscripcion = CASOS[self.caso]
        if suscripcion not in self.suscripciones:
            banco.inform(f"falta suscripción: {suscripcion}")
            return GLib.SOURCE_REMOVE
        if self.caso == "nombre":
            self.senal("PropertyChange", "accessible-name", "Cambio anterior")
            self.senal("PropertyChange", "accessible-name", NOMBRE)
        elif self.caso == "maximizar":
            self.senal("Minimize")
            self.senal("Maximize")
            self.senal("Maximize")
        elif self.caso == "cerrar":
            self.senal("Close")
            self.senal("Close")
        elif self.caso == "escritorio":
            assert self.suscripciones.isdisjoint(("window:desktop-create", "window:desktop-destroy"))
            for _ in range(2):
                self.senal("DesktopCreate")
                self.senal("DesktopDestroy")
            self.senal("Minimize")
        elif self.caso == "reubicar":
            destino = GLib.Variant("(so)", (self.name_app, PADRE))
            self.senal("Reparent", dato=destino)
            self.senal("Reparent", dato=destino)
        elif self.caso in CAMBIOS_GEOMETRIA:
            clase, miembro = CAMBIOS_GEOMETRIA[self.caso]
            self.senal(miembro, clase=clase, ruta=self.objeto_geometria)
            self.senal(miembro, clase=clase, ruta=self.objeto_geometria)
        elif self.caso in EVENTOS_DOCUMENTO:
            miembro = EVENTOS_DOCUMENTO[self.caso]
            self.senal(miembro, clase="Document")
            self.senal(miembro, clase="Document")
        else:
            self.senal("Restyle")
            self.senal("Restyle")
        self.application_layer.flush_sync(None)
        return GLib.SOURCE_REMOVE

    def senal(self, miembro, propiedad="", valor="", *, dato=None, clase="Window", ruta=MARCO):
        if dato is None:
            dato = GLib.Variant("s", valor)
        cuerpo = GLib.Variant("(siiva{sv})", (propiedad, 0, 0, dato, {}))
        self.application_layer.emit_signal(None, ruta, "org.a11y.atspi.Event." + clase, miembro, cuerpo)
        banco.inform(f"emitido: {miembro} {propiedad} {valor}".rstrip())


def comprobar_espejo(caso, salida):
    registros = [json.loads(linea) for linea in salida.splitlines()]
    espejo = next(r for r in registros if r["tipo"] == "espejo")
    ventana = next(r for r in registros if r["tipo"] == "objeto" and r["ruta"] == MARCO)
    estados = int(ventana["estados"], 16)
    if caso == "nombre":
        assert ventana["nombre"] == NOMBRE and espejo["actualizados"] == 2, salida
    elif caso == "maximizar":
        assert not estados & (1 << 15) and espejo["actualizados"] == 3, salida
    elif caso == "escritorio":
        assert estados & (1 << 15) and espejo["actualizados"] == 1, salida
        assert espejo["ignorados"] == 0 and espejo["anulados"] == 0, salida
    elif caso == "cerrar":
        assert estados & (1 << 6) and espejo["destruidos"] == 2, salida
    elif caso == "reubicar":
        padre = next(r for r in registros if r["tipo"] == "objeto" and r["ruta"] == PADRE)
        assert ventana["padre"] == padre["id"] and espejo["actualizados"] == 2, salida
    elif caso in CAMBIOS_GEOMETRIA:
        # Every object loaded from the cache already waits for its geometry: the emitter and two
        # notices are required.
        objetos = [r for r in registros if r["tipo"] == "objeto"]
        ruta_emisor = PROVEEDOR_RUTAS.get(caso, MARCO)
        pendientes = [r for r in objetos if r["ruta"] == ruta_emisor and r["geometria_pendiente"]]
        assert len(pendientes) == 1 and espejo["desactualizados"] == 2, salida
        if caso == "cajas-de-texto":
            esperado = "Campo de prueba"
        elif caso.startswith("terminal-"):
            esperado = "Terminal de prueba"
        else:
            esperado = "Banco de latencia"
        assert pendientes[0]["nombre"] == esperado, salida
        assert not estados & (1 << 15), salida
    elif caso in CAMBIOS_CARGA:
        raiz = next(r for r in registros if r["tipo"] == "objeto" and r["ruta"] == banco.ROOT)
        assert not estados & (1 << 3) and espejo["actualizados"] == 2, salida
        assert int(raiz["estados"], 16) & (1 << 3), salida
    elif caso in ("recarga", "contenido"):
        assert ventana["hijos"] == -1 and espejo["desactualizados"] == 2, salida
        assert ventana["atributos_pendientes"] == (caso == "recarga"), salida
    else:
        assert ventana["atributos_pendientes"] and espejo["desactualizados"] == 2, salida
    print(json.dumps(espejo, ensure_ascii=False))
    print(json.dumps(ventana, ensure_ascii=False))
    if caso in CAMBIOS_GEOMETRIA and pendientes[0]["id"] != ventana["id"]:
        print(json.dumps(pendientes[0], ensure_ascii=False))


def comprobar(binario, caso):
    with tempfile.TemporaryDirectory(prefix="blindtext-ventana-") as carpeta:
        direccion = "unix:path=" + str(Path(carpeta) / "atspi.sock")
        opciones = {"stdout": subprocess.PIPE, "text": True}
        ambiente = {**os.environ, "AT_SPI_BUS_ADDRESS": direccion}
        ambiente.pop("DBUS_SESSION_BUS_ADDRESS", None)
        with rescate.proceso(
            ["dbus-daemon", "--session", "--nofork", "--address=" + direccion, "--print-address=1"],
            **opciones,
        ) as daemon:
            rescate.esperar_linea(daemon, "unix:")
            with rescate.proceso(
                [sys.executable, __file__, "--proveedor", caso], env=ambiente, **opciones
            ) as proveedor:
                rescate.esperar_linea(proveedor, "listo:")
                comando = [
                    str(binario), "diagnostico", "arbol", "--segundos", "2", "--json", "--sin-directa"
                ]
                if caso in PREPARAN_ATRIBUTOS:
                    comando += ["--simular-foco", "1"]
                resultado = subprocess.run(
                    comando,
                    env=ambiente, check=True, capture_output=True, text=True, timeout=12,
                )
                proveedor.terminate()
                traza, _ = proveedor.communicate(timeout=3)
                print(traza, end="")
    comprobar_espejo(caso, resultado.stdout)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--proveedor", choices=CASOS)
    parser.add_argument("--binario", type=Path)
    parser.add_argument("--caso", choices=CASOS)
    opciones = parser.parse_args()
    if opciones.proveedor:
        Proveedor(opciones.proveedor).run_command()
    elif opciones.binario:
        for caso in (opciones.caso,) if opciones.caso else CASOS:
            comprobar(opciones.binario.resolve(), caso)
    else:
        parser.error("falta --binario")
