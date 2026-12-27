#!/usr/bin/env python3
"""Mide las señales Window de Chromium en un compositor Wayland privado."""
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile
import time

from gi.repository import Gio, GLib


class CanalDevTools:
    def __init__(self, carpeta):
        self.comandos = carpeta / "comandos"
        self.respuestas = carpeta / "respuestas"
        os.mkfifo(self.comandos)
        os.mkfifo(self.respuestas)
        self.escribir = os.open(self.comandos, os.O_RDWR | os.O_NONBLOCK)
        self.leer = os.open(self.respuestas, os.O_RDWR | os.O_NONBLOCK)
        self.bufer = b""
        self.serial = 0

    def pedir(self, metodo, parametros=None, *, session_id=None):
        self.serial += 1
        solicitud = {"id": self.serial, "method": metodo, "params": parametros or {}}
        if session_id is not None:
            solicitud["sessionId"] = session_id
        os.write(self.escribir, json.dumps(solicitud).encode() + b"\0")
        limite = time.monotonic() + 3
        while time.monotonic() < limite:
            if b"\0" not in self.bufer:
                espera = max(0, limite - time.monotonic())
                if not select.select([self.leer], [], [], espera)[0]:
                    break
                self.bufer += os.read(self.leer, 65536)
            if b"\0" in self.bufer:
                crudo, self.bufer = self.bufer.split(b"\0", 1)
                respuesta = json.loads(crudo)
                if respuesta.get("id") == self.serial:
                    if "error" in respuesta:
                        raise RuntimeError(respuesta["error"])
                    return respuesta["result"]
        raise TimeoutError(metodo)

    def cerrar(self):
        os.close(self.escribir)
        os.close(self.leer)


def suscribir():
    sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    direccion, = sesion.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None,
        GLib.VariantType("(s)"), Gio.DBusCallFlags.NONE, 3000, None,
    ).unpack()
    bus = Gio.DBusConnection.new_for_address_sync(
        direccion, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
        Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None,
    )

    def evento(_bus, origen, ruta, _interfaz, miembro, parametros):
        print("atspi", origen, ruta, miembro, parametros, flush=True)

    bus.signal_subscribe(None, "org.a11y.atspi.Event.Window", None, None, None,
                         Gio.DBusSignalFlags.NONE, evento)
    for nombre in ("activate", "deactivate", "maximize", "minimize", "restore",
                   "close", "destroy", "property-change", "title-changed"):
        bus.call_sync(
            "org.a11y.atspi.Registry", "/org/a11y/atspi/registry",
            "org.a11y.atspi.Registry", "RegisterEvent",
            GLib.Variant("(sass)", ("window:" + nombre, [], "")),
            None, Gio.DBusCallFlags.NONE, 3000, None,
        )
    return bus


def esperar_eventos(milisegundos):
    bucle = GLib.MainLoop()
    GLib.timeout_add(milisegundos, bucle.quit)
    bucle.run()


def estados(canal, ventana):
    for estado in ("normal", "maximized", "normal", "minimized", "normal"):
        canal.pedir("Browser.setWindowBounds", {
            "windowId": ventana, "bounds": {"windowState": estado},
        })
        esperar_eventos(1300)
        datos = canal.pedir("Browser.getWindowBounds", {"windowId": ventana})
        print("estado", estado, datos["bounds"], flush=True)


def observar(canal):
    paginas = canal.pedir("Target.getTargets")["targetInfos"]
    objetivo = next(p["targetId"] for p in paginas if p["type"] == "page")
    ventana = canal.pedir("Browser.getWindowForTarget", {"targetId": objetivo})["windowId"]
    estados(canal, ventana)
    destino = canal.pedir("Target.createTarget", {
        "url": "data:text/html,<title>Ventana B de prueba</title><button>B</button>",
        "newWindow": True,
    })["targetId"]
    esperar_eventos(1800)
    print("cerrar B", canal.pedir("Target.closeTarget", {"targetId": destino}), flush=True)
    esperar_eventos(1800)
    paginas = canal.pedir("Target.getTargets")["targetInfos"]
    print("A sigue abierta", any(p["targetId"] == objetivo for p in paginas), flush=True)


def main():
    with tempfile.TemporaryDirectory(prefix="sonda-ventana-") as temporal:
        carpeta = Path(temporal)
        bus = suscribir()
        canal = CanalDevTools(carpeta)
        with (carpeta / "chromium.log").open("w") as registro:
            proceso = subprocess.Popen([
                "bash", "-c",
                'entrada=$1; salida=$2; shift 2; exec chromium "$@" 3<"$entrada" 4>"$salida"',
                "chromium", str(canal.comandos), str(canal.respuestas),
                "--ozone-platform=wayland", "--force-renderer-accessibility=complete",
                "--disable-gpu", "--disable-background-networking", "--no-first-run",
                "--no-default-browser-check", "--remote-debugging-pipe",
                "--user-data-dir=" + str(carpeta / "perfil"),
                "data:text/html,<title>Ventana A de prueba</title><button>A</button>",
            ], stdout=registro, stderr=registro, start_new_session=True)
            try:
                esperar_eventos(5000)
                observar(canal)
            finally:
                canal.cerrar()
                try:
                    os.killpg(proceso.pid, signal.SIGTERM)
                    proceso.wait(2)
                except subprocess.TimeoutExpired:
                    os.killpg(proceso.pid, signal.SIGKILL)
                    proceso.wait(2)
                except ProcessLookupError:
                    pass
                bus.close_sync(None)


if __name__ == "__main__":
    main()
