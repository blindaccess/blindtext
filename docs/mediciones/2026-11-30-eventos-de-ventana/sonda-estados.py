#!/usr/bin/env python3
"""Registra señales Window con suscripciones explícitas en AT-SPI."""
import signal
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
    bus.signal_subscribe(None, "org.a11y.atspi.Event.Object", None, None, None,
                         Gio.DBusSignalFlags.NONE, evento)
    for tipo in ("window:maximize", "window:minimize", "window:restore", "window:close",
                 "window:destroy", "window:resize", "window:property-change",
                 "object:state-changed:iconified", "object:property-change:accessible-name"):
        bus.call_sync(
            "org.a11y.atspi.Registry", "/org/a11y/atspi/registry",
            "org.a11y.atspi.Registry", "RegisterEvent",
            GLib.Variant("(sass)", (tipo, [], "")), None,
            Gio.DBusCallFlags.NONE, 2000, None,
        )
        print(f"registrado {tipo}", flush=True)
    bucle = GLib.MainLoop()
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, bucle.quit)
    print("listo", flush=True)
    bucle.run()


if __name__ == "__main__":
    main()
