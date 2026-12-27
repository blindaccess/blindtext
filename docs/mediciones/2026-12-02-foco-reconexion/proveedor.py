#!/usr/bin/env python3
"""Reinicia un bus privado entre dos proveedores y adelanta el foco a GetChildren."""

import argparse
from contextlib import ExitStack
import importlib.util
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

TEMPRANO = "Foco temprano del bus nuevo"
POSTERIOR = "Foco posterior del bus nuevo"
MODOS = ("primero", "conservado", "perdido")


class Proveedor(banco.AplicacionFalsa):
    def __init__(self, caso):
        opciones = argparse.Namespace(escenario="frio", objetos=1, eventos=2, semilla=1)
        super().__init__(os.environ["AT_SPI_BUS_ADDRESS"], opciones)
        self.caso = caso
        self.listado = False
        self.activo = None
        temprano, posterior = self.enfocables
        temprano.nombre = TEMPRANO
        posterior.nombre = POSTERIOR

    def metodo_raiz_registro(self, conexion, remitente, ruta, interfaz, metodo, args, retorno):
        if self.caso != "primero" and metodo == "GetChildren" and not self.listado:
            self.listado = True
            banco.informar("GetChildren demorado")
            GLib.timeout_add(80, self.enfocar, 0, True)
            if self.caso == "perdido":
                GLib.timeout_add(130, self.enfocar, 0, False)
            GLib.timeout_add(800, self.responder_lista, retorno)
            return None
        return super().metodo_raiz_registro(conexion, remitente, ruta, interfaz, metodo, args, retorno)

    def responder_lista(self, retorno):
        hijos = [(self.nombre_app, banco.RAIZ)]
        retorno.return_value(GLib.Variant("(a(so))", (hijos,)))
        banco.informar("GetChildren respondido")
        if self.caso == "perdido":
            GLib.timeout_add(180, self.enfocar, 1, True)
        return GLib.SOURCE_REMOVE

    def enfocar(self, indice, gana):
        objeto = self.enfocables[indice]
        self.activo = objeto.ruta if gana else None
        cuerpo = GLib.Variant("(siiva{sv})", ("focused", int(gana), 0, GLib.Variant("i", 0), {}))
        self.aplicacion.emit_signal(
            None, objeto.ruta, "org.a11y.atspi.Event.Object", "StateChanged", cuerpo
        )
        self.aplicacion.flush_sync(None)
        banco.informar(f"foco-{indice}: gana={int(gana)} ruta={objeto.ruta}")
        return GLib.SOURCE_REMOVE

    def estados_de(self, objeto):
        estados = super().estados_de(objeto).copy()
        if self.activo == objeto.ruta:
            estados[0] |= 1 << 12
        return estados

    def metodo_accesible(self, conexion, remitente, ruta, interfaz, metodo, args, retorno):
        if metodo == "GetState":
            banco.informar(f"GetState: {ruta}")
        return super().metodo_accesible(conexion, remitente, ruta, interfaz, metodo, args, retorno)


def ambiente(socket):
    opciones = {**os.environ, "AT_SPI_BUS_ADDRESS": "unix:path=" + str(socket), "ATSPI_DISABLE_P2P": "1"}
    opciones.pop("DBUS_SESSION_BUS_ADDRESS", None)
    return opciones


def abrir_bus(pila, socket, caso):
    direccion = ambiente(socket)["AT_SPI_BUS_ADDRESS"]
    salida = {"stdout": subprocess.PIPE, "text": True}
    daemon = pila.enter_context(rescate.proceso(
        ["dbus-daemon", "--session", "--nofork", "--address=" + direccion, "--print-address=1"],
        **salida,
    ))
    rescate.esperar_linea(daemon, "unix:")
    proveedor = pila.enter_context(rescate.proceso(
        [sys.executable, __file__, "--proveedor", caso], env=ambiente(socket), **salida
    ))
    rescate.esperar_linea(proveedor, "listo:")
    return daemon, proveedor


def observar(binario, caso):
    with tempfile.TemporaryDirectory(prefix="blindtext-reconexion-") as carpeta, ExitStack() as pila:
        vieja = Path(carpeta) / "vieja.sock"
        nueva = Path(carpeta) / "nueva.sock"
        actual = Path(carpeta) / "actual.sock"
        siguiente = Path(carpeta) / "siguiente.sock"
        abierto, _ = abrir_bus(pila, vieja, "primero")
        _, proveedor = abrir_bus(pila, nueva, caso)
        actual.symlink_to(vieja)
        siguiente.symlink_to(nueva)

        lector = pila.enter_context(rescate.proceso(
            [str(binario), "diagnostico", "hablar-foco", "--eventos", "1"],
            env=ambiente(actual), stdout=subprocess.PIPE, text=True,
        ))
        rescate.esperar_linea(lector, "listo:")
        subprocess.run(
            [sys.executable, str(rescate.RAIZ_PROYECTO / "scripts" / "enlazar-flujo-nulo.py"),
             str(lector.pid)],
            check=True, timeout=12,
        )
        siguiente.replace(actual)
        abierto.terminate()
        abierto.wait(timeout=4)
        salida, _ = lector.communicate(timeout=12)
        if lector.returncode:
            raise RuntimeError(salida)
        proveedor.terminate()
        traza, _ = proveedor.communicate(timeout=4)
        return traza, salida


def comprobar(binario, caso):
    traza, salida = observar(binario, caso)
    dichos = [linea for linea in salida.splitlines() if "frase=" in linea]
    assert "GetChildren respondido" in traza and "foco-0: gana=1" in traza, traza
    assert traza.index("foco-0: gana=1") < traza.index("GetChildren respondido"), traza
    esperado = TEMPRANO if caso == "conservado" else POSTERIOR
    assert len(dichos) == 1 and esperado in dichos[0], salida
    if caso == "conservado":
        assert traza.count("GetState:") == 1, traza
        assert traza.index("GetChildren respondido") < traza.index("GetState:"), traza
    else:
        temprano = next(linea.split("ruta=")[1] for linea in traza.splitlines()
                       if linea.startswith("foco-0:"))
        assert "foco-0: gana=0" in traza and f"GetState: {temprano}" not in traza, traza
    print(caso + "\n" + traza.rstrip())
    print(dichos[0])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--proveedor", choices=MODOS)
    parser.add_argument("--binario", type=Path)
    opciones = parser.parse_args()
    if opciones.proveedor:
        Proveedor(opciones.proveedor).correr()
    elif opciones.binario:
        for caso in MODOS[1:]:
            comprobar(opciones.binario.resolve(), caso)
    else:
        parser.error("falta --binario")
