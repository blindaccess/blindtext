#!/usr/bin/env python3
"""Registra en el bus AT-SPI las señales de ventana y objeto del banco."""
import signal
import time

from gi.repository import Gio, GLib

def cambio(_conexion, remitente, ruta, _interfaz, miembro, parametros):
    print(f"{time.monotonic_ns()} {remitente} {ruta} {miembro} {parametros}", flush=True)


def main():
    sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    direccion, = sesion.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None,
        GLib.VariantType.new("(s)"), Gio.DBusCallFlags.NONE, 2000, None,
    ).unpack()
    bus = Gio.DBusConnection.new_for_address_sync(
        direccion,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None, None,
    )
    bucle = GLib.MainLoop()
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, bucle.quit)
    bus.signal_subscribe(None, "org.a11y.atspi.Event.Window", None, None,
                         None, Gio.DBusSignalFlags.NONE, cambio)
    bus.signal_subscribe(None, "org.a11y.atspi.Event.Object", None, None,
                         None, Gio.DBusSignalFlags.NONE, cambio)
    print("listo", flush=True)
    bucle.run()


if __name__ == "__main__":
    main()
