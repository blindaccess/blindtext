#!/usr/bin/env python3
"""Prueba la cobertura del centro del foco en un bus AT-SPI aislado."""

import argparse
import importlib.util
import os
from pathlib import Path

RECURSO = Path(__file__).resolve().parents[1] / "2026-12-02-ventana-ajustable" / "banco.py"
ESPEC = importlib.util.spec_from_file_location("banco_ventana", RECURSO)
ventana = importlib.util.module_from_spec(ESPEC)
ESPEC.loader.exec_module(ventana)
banco = ventana.banco
GLib = banco.GLib

COMPONENTE = ventana.COMPONENTE
FOCO = 1 << 12
OPACO = 1 << 19
CASOS = ("cubierto", "transparente", "misma-capa", "fuera", "referencia-ajena", "caja-invalida")


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        parametros = argparse.Namespace(
            escenario="caliente", objetos=2, eventos=1, semilla=1, pausa_ms=0, jitter_ms=0
        )
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], parametros)
        self.caso = caso
        self.control, self.cubierta = self.enfocables
        self.control.nombre = "Confirmar"
        self.cubierta.nombre = "Cubierta"
        self.contenedor = self.por_ruta[self.control.padre]

    def publicar(self):
        super().publicar()
        xml = f"""<node><interface name="{COMPONENTE}">
          <method name="GetExtents">
            <arg type="u" direction="in"/><arg type="(iiii)" direction="out"/>
          </method>
          <method name="GetLayer"><arg type="u" direction="out"/></method>
          <method name="GetAccessibleAtPoint">
            <arg type="i" direction="in"/><arg type="i" direction="in"/>
            <arg type="u" direction="in"/><arg type="(so)" direction="out"/>
          </method>
        </interface></node>"""
        interfaz = banco.Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0]
        for objeto in (self.contenedor, self.control, self.cubierta):
            assert self.aplicacion.register_object(objeto.ruta, interfaz, self.consultar, None, None)

    def interfaces_de(self, ruta):
        interfaces = super().interfaces_de(ruta)
        if ruta in (self.contenedor.ruta, self.control.ruta, self.cubierta.ruta):
            interfaces.append(COMPONENTE)
        return interfaces

    def estados_de(self, objeto):
        bajo, alto = super().estados_de(objeto)
        if objeto is self.control:
            bajo |= FOCO
        if objeto is self.cubierta and self.caso != "transparente":
            bajo |= OPACO
        return [bajo, alto]

    def consultar(self, _conexion, _remitente, ruta, _interfaz, metodo, argumentos, retorno):
        recibido = argumentos.unpack()
        banco.informar(f"consulta: {metodo} ruta={ruta} argumentos={recibido}")
        if metodo == "GetExtents":
            assert recibido == (1,) and ruta == self.control.ruta
            ancho = -50 if self.caso == "caja-invalida" else 50
            return retorno.return_value(GLib.Variant("((iiii))", ((10, 20, ancho, 10),)))
        if metodo == "GetLayer":
            assert not recibido and ruta in (self.control.ruta, self.cubierta.ruta)
            capa = 6 if ruta == self.cubierta.ruta and self.caso != "misma-capa" else 3
            return retorno.return_value(GLib.Variant("(u)", (capa,)))
        assert metodo == "GetAccessibleAtPoint" and ruta == self.contenedor.ruta
        assert recibido == (35, 25, 1)
        ruta_hijo = self.control.ruta if self.caso == "fuera" else self.cubierta.ruta
        remitente = ":1.99" if self.caso == "referencia-ajena" else self.nombre_app
        return retorno.return_value(GLib.Variant("((so))", ((remitente, ruta_hijo),)))


def comprobar(binario, caso):
    lineas, traza = ventana.observar(binario, caso, __file__)
    resultado = [linea for linea in lineas if linea.get("tipo") == "centro_foco_cubierto"]
    consultas = [linea.split()[1] for linea in traza.splitlines() if linea.startswith("consulta:")]
    if caso == "cubierto":
        assert len(resultado) == 1 and resultado[0]["nombre"] == "Cubierta", resultado
    else:
        assert not resultado, resultado
    esperadas = {
        "cubierto": ["GetExtents", "GetAccessibleAtPoint", "GetLayer", "GetLayer"],
        "transparente": [],
        "misma-capa": ["GetExtents", "GetAccessibleAtPoint", "GetLayer", "GetLayer"],
        "fuera": ["GetExtents", "GetAccessibleAtPoint"],
        "referencia-ajena": ["GetExtents", "GetAccessibleAtPoint"],
        "caja-invalida": ["GetExtents"],
    }
    assert consultas == esperadas[caso], (caso, consultas)
    print(caso, resultado, consultas, flush=True)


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
