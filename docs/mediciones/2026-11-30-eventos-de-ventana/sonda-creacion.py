#!/usr/bin/env python3
"""Registra señales Window con suscripciones explícitas en AT-SPI."""
import os
import signal
import subprocess
import time
from gi.repository import Gio, GLib


def main():
    sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    direccion = sesion.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None,
        GLib.VariantType("(s)"), Gio.DBusCallFlags.NONE, 2000, None,
    ).unpack()[0]
    bus = Gio.DBusConnection.new_for_address_sync(
        direccion, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
        Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None,
    )

    def evento(_conexion, remitente, ruta, interfaz, miembro, parametros):
        print(f"{time.monotonic_ns()} {remitente} {ruta} {interfaz} "
              f"{miembro} {parametros}", flush=True)

    bus.signal_subscribe(None, "org.a11y.atspi.Event.Window", None, None, None,
                         Gio.DBusSignalFlags.NONE, evento)
    for tipo in ("window:create", "window:destroy", "window:activate"):
        bus.call_sync(
            "org.a11y.atspi.Registry", "/org/a11y/atspi/registry",
            "org.a11y.atspi.Registry", "RegisterEvent",
            GLib.Variant("(sass)", (tipo, [], "")), None,
            Gio.DBusCallFlags.NONE, 2000, None,
        )
        print(f"registrado {tipo}", flush=True)
    bucle = GLib.MainLoop()
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, bucle.quit)
    filtros = [
        "type='method_call',interface='org.a11y.atspi.Accessible'",
        "type='method_call',interface='org.a11y.atspi.Registry',member='RegisterEvent'",
        "type='signal',interface='org.a11y.atspi.Event.Window'",
        "type='method_call',interface='org.freedesktop.DBus.Properties'",
    ]
    with open(os.environ["BLINDTEXT_SONDA_METODOS"], "w") as archivo:
        monitor = subprocess.Popen(["dbus-monitor", "--address", direccion, *filtros],
                                   stdout=archivo, stderr=archivo)
        try:
            print("listo", flush=True)
            bucle.run()
        finally:
            monitor.terminate()
            monitor.wait(timeout=3)


if __name__ == "__main__":
    main()
