#!/usr/bin/env python3
"""Comprueba el rescate de foco entre el bus privado y la salida de voz."""

import argparse
from contextlib import contextmanager
import importlib.util
import os
from pathlib import Path
import selectors
import signal
import subprocess
import sys
import tempfile
import time

RAIZ_PROYECTO = Path(__file__).resolve().parents[3]
ESPECIFICACION = importlib.util.spec_from_file_location(
    "proveedor_atspi", RAIZ_PROYECTO / "scripts" / "benchmark-fake-application.py"
)
banco = importlib.util.module_from_spec(ESPECIFICACION)
ESPECIFICACION.loader.exec_module(banco)
GLib = banco.GLib

CASOS = {
    "confirmado": ("Foco recuperado", "Foco posterior de control"),
    "sin-foco": ("Foco posterior de control", "Foco recuperado"),
    "cancelado": ("Foco posterior de control", "Foco recuperado"),
}


class Proveedor(banco.ApplicationFalse):
    def __init__(self, caso):
        super().__init__(
            os.environ["AT_SPI_BUS_ADDRESS"],
            argparse.Namespace(scenario="caliente", objects=2, seed=1),
        )
        self.caso = caso
        self.candidato, self.posterior = self.focusable
        self.candidato.object_name = "Foco recuperado"
        self.posterior.object_name = "Foco posterior de control"
        self.solicitado = False
        self.foco_actual = None

    def states_of(self, objeto):
        estados = super().states_of(objeto).copy()
        if objeto.file_path == self.foco_actual:
            estados[0] |= 1 << 12
        return estados

    def empezar(self):
        if self.caso != "sin-foco":
            self.foco_actual = self.candidato.file_path
        self.emitir_foco(self.candidato, grande=True)
        return GLib.SOURCE_REMOVE

    def emitir_foco(self, objeto, grande=False):
        propiedades = {"prueba": GLib.Variant("s", "x" * 5000)} if grande else {}
        cuerpo = GLib.Variant(
            "(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), propiedades)
        )
        self.application_layer.emit_signal(
            None, objeto.file_path, "org.a11y.atspi.Event.Object", "StateChanged", cuerpo
        )
        self.application_layer.flush_sync(None)
        banco.inform(f"foco: ruta={objeto.file_path} grande={int(grande)}")
        return GLib.SOURCE_REMOVE

    def emitir_posterior(self):
        self.foco_actual = self.posterior.file_path
        return self.emitir_foco(self.posterior)

    def method_accessible(self, conexion, remitente, ruta, interfaz, metodo, parametros, retorno):
        if metodo != "GetState" or ruta != self.candidato.file_path or self.solicitado:
            return super().method_accessible(
                conexion, remitente, ruta, interfaz, metodo, parametros, retorno
            )
        self.solicitado = True
        respuesta = GLib.Variant("(au)", (self.states_of(self.candidato),))
        banco.inform(f"GetState: ruta={ruta} enfocado={int(self.foco_actual == ruta)}")
        if self.caso == "cancelado":
            self.emitir_posterior()
            GLib.timeout_add(120, self.responder, retorno, respuesta)
        else:
            self.responder(retorno, respuesta)
            if self.caso == "sin-foco":
                GLib.timeout_add(300, self.emitir_posterior)

    def responder(self, retorno, respuesta):
        retorno.return_value(respuesta)
        banco.inform("respuesta: GetState entregada")
        return GLib.SOURCE_REMOVE


@contextmanager
def proceso(argumentos, **opciones):
    with subprocess.Popen(argumentos, **opciones) as hijo:
        try:
            yield hijo
        finally:
            if hijo.poll() is None:
                hijo.terminate()
                try:
                    hijo.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    hijo.kill()
                    hijo.wait(timeout=2)


def esperar_linea(hijo, prefijo):
    limite = time.monotonic() + 8
    recibido = bytearray()
    with selectors.DefaultSelector() as selector:
        selector.register(hijo.stdout, selectors.EVENT_READ)
        while selector.select(max(0, limite - time.monotonic())):
            bloque = os.read(hijo.stdout.fileno(), 4096)
            if not bloque:
                break
            recibido.extend(bloque)
            if any(linea.startswith(prefijo.encode()) for linea in recibido.splitlines()):
                return
            if time.monotonic() >= limite:
                break
    salida = recibido.decode(errors="replace")
    raise RuntimeError(f"el proceso {hijo.pid} no informó {prefijo}\n{salida}")


def observar_lector(binario, comando_proveedor, eventos):
    with tempfile.TemporaryDirectory(prefix="blindtext-banco-") as carpeta:
        direccion = "unix:path=" + str(Path(carpeta) / "atspi.sock")
        entorno = {**os.environ, "AT_SPI_BUS_ADDRESS": direccion, "ATSPI_DISABLE_P2P": "1"}
        entorno.pop("DBUS_SESSION_BUS_ADDRESS", None)
        con_salida = {"stdout": subprocess.PIPE, "text": True}
        with proceso(
            ["dbus-daemon", "--session", "--nofork", "--address=" + direccion, "--print-address=1"],
            **con_salida,
        ) as daemon:
            esperar_linea(daemon, "unix:")
            with proceso(
                [sys.executable, "-B", *comando_proveedor],
                env=entorno,
                **con_salida,
            ) as proveedor:
                esperar_linea(proveedor, "listo:")
                with proceso(
                    [str(binario), "diagnostico", "hablar-foco", "--eventos", str(eventos)],
                    env=entorno,
                    **con_salida,
                ) as lector:
                    esperar_linea(lector, "listo:")
                    subprocess.run(
                        [sys.executable, str(RAIZ_PROYECTO / "scripts" / "link-null-stream.py"),
                         str(lector.pid)],
                        check=True,
                        timeout=12,
                    )
                    proveedor.send_signal(signal.SIGUSR1)
                    salida, _ = lector.communicate(timeout=8)
                    if lector.returncode:
                        raise RuntimeError(f"falló el lector: {salida}")
                proveedor.terminate()
                traza, _ = proveedor.communicate(timeout=3)
    return traza, salida


def comprobar(binario, caso):
    traza, salida = observar_lector(binario, [__file__, "--proveedor", caso], events=1)
    esperado, prohibido = CASOS[caso]
    dichos = [linea for linea in salida.splitlines() if "frase=" in linea]
    if (sum(esperado in linea for linea in dichos) != 1
            or any(prohibido in linea for linea in dichos)
            or traza.count("GetState: ruta=") != 1
            or "respuesta: GetState entregada" not in traza):
        raise RuntimeError(f"resultado inesperado en {caso}\n{traza}\n{salida}")
    print(f"{caso}\n{traza.rstrip()}\n" + "\n".join(dichos), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binario", type=Path)
    parser.add_argument("--proveedor", choices=CASOS)
    opciones = parser.parse_args()
    if opciones.proveedor:
        Proveedor(opciones.proveedor).run_command()
    elif opciones.binario:
        for caso in CASOS:
            comprobar(opciones.binario.resolve(), caso)
    else:
        parser.error("indicá --binario")


if __name__ == "__main__":
    main()
