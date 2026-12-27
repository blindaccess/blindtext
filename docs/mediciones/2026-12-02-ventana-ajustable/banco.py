#!/usr/bin/env python3
"""Comprueba GetSize en el diagnóstico de foco con un proveedor AT-SPI aislado."""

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
ESPEC = importlib.util.spec_from_file_location("rescate_foco", RECURSO)
rescate = importlib.util.module_from_spec(ESPEC)
ESPEC.loader.exec_module(rescate)
banco = rescate.banco
GLib = banco.GLib
COMPONENTE = "org.a11y.atspi.Component"
REDIMENSIONABLE = 1 << 21
FOCO = 1 << 12
CASOS = ("ajustable", "fija", "control", "invalida")


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        parametros = argparse.Namespace(
            escenario="caliente", objetos=1, eventos=1, semilla=1, pausa_ms=0, jitter_ms=0
        )
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], parametros)
        self.caso = caso
        self.control = self.enfocables[0]
        self.ventana = self.por_ruta[self.control.padre]

    def publicar(self):
        super().publicar()
        xml = (
            f'<node><interface name="{COMPONENTE}"><method name="GetSize">'
            '<arg type="i" direction="out"/><arg type="i" direction="out"/>'
            '</method></interface></node>'
        )
        info = banco.Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0]
        for objeto in (self.ventana, self.control):
            assert self.aplicacion.register_object(
                objeto.ruta, info, self.leer_tamano, None, None
            )

    def interfaces_de(self, ruta):
        interfaces = super().interfaces_de(ruta)
        if ruta in (self.ventana.ruta, self.control.ruta):
            interfaces.append(COMPONENTE)
        return interfaces

    def estados_de(self, objeto):
        bajo, alto = super().estados_de(objeto)
        if objeto is self.control:
            bajo |= FOCO
            if self.caso == "control":
                bajo |= REDIMENSIONABLE
        if objeto is self.ventana and self.caso in ("ajustable", "invalida"):
            bajo |= REDIMENSIONABLE
        return [bajo, alto]

    def leer_tamano(self, _conexion, _remitente, ruta, _interfaz, _metodo, _args, retorno):
        banco.informar(f"GetSize: ruta={ruta}")
        parametros = (-1, 720) if self.caso == "invalida" else (1280, 720)
        retorno.return_value(GLib.Variant("(ii)", parametros))


def observar(binario, caso, archivo):
    with tempfile.TemporaryDirectory(prefix="blindtext-tamano-") as carpeta:
        direccion = "unix:path=" + str(Path(carpeta) / "atspi.sock")
        entorno = {**os.environ, "AT_SPI_BUS_ADDRESS": direccion, "ATSPI_DISABLE_P2P": "1"}
        entorno.pop("DBUS_SESSION_BUS_ADDRESS", None)
        with rescate.proceso(
            ["dbus-daemon", "--session", "--nofork", "--address=" + direccion, "--print-address=1"],
            stdout=subprocess.PIPE, text=True,
        ) as daemon:
            rescate.esperar_linea(daemon, "unix:")
            with rescate.proceso(
                [sys.executable, "-B", archivo, "--proveedor", caso], env=entorno,
                stdout=subprocess.PIPE, text=True,
            ) as proveedor:
                rescate.esperar_linea(proveedor, "listo:")
                resultado = subprocess.run(
                    [binario, "diagnostico", "foco", "--segundos", "0", "--json"],
                    env=entorno, capture_output=True, text=True, timeout=12, check=True,
                )
                proveedor.terminate()
                traza, _ = proveedor.communicate(timeout=3)

    return [json.loads(linea) for linea in resultado.stdout.splitlines()], traza


def comprobar(binario, caso):
    lineas, traza = observar(binario, caso, __file__)
    medidas = [linea for linea in lineas if linea.get("tipo") == "tamano_ventana"]
    if caso == "ajustable":
        assert len(medidas) == 1, medidas
        assert (medidas[0]["ancho_px"], medidas[0]["alto_px"]) == (1280, 720)
    elif caso == "invalida":
        assert len(medidas) == 1 and medidas[0]["disponible"] is False, medidas
    else:
        assert not medidas, medidas
    consultas = [linea for linea in traza.splitlines() if linea.startswith("GetSize:")]
    esperadas = [f"GetSize: ruta={banco.RAIZ}/1"] if medidas else []
    assert consultas == esperadas, consultas
    print(caso, medidas, consultas, flush=True)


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
