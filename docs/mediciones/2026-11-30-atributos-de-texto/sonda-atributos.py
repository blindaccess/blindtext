#!/usr/bin/env python3
"""Registra señales Object con suscripciones explícitas en AT-SPI."""
import argparse
import signal
import time
from gi.repository import Gio, GLib


def main():
    argumentos = argparse.ArgumentParser(description=__doc__)
    argumentos.add_argument("--consultar", action="store_true",
                            help="leer los atributos de texto de la señal")
    consultar = argumentos.parse_args().consultar
    sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    direccion = sesion.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None,
        GLib.VariantType("(s)"), Gio.DBusCallFlags.NONE, 2000, None,
    ).unpack()[0]
    bus = Gio.DBusConnection.new_for_address_sync(
        direccion, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
        Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None,
    )

    def evento(conexion, remitente, ruta, interfaz, miembro, parametros):
        print(f"{time.monotonic_ns()} {remitente} {ruta} {interfaz} "
              f"{miembro} {parametros}", flush=True)
        if consultar and miembro == "TextAttributesChanged":
            try:
                atributos = conexion.call_sync(
                    remitente, ruta, "org.a11y.atspi.Text", "GetAttributes",
                    GLib.Variant("(i)", (1,)), GLib.VariantType("(a{ss}ii)"),
                    Gio.DBusCallFlags.NONE, 1000, None,
                )
                print(f"atributos {remitente} {ruta} {atributos.unpack()}", flush=True)
            except GLib.Error as error:
                print(f"atributos {remitente} {ruta}: {error.message}", flush=True)

    bus.signal_subscribe(None, "org.a11y.atspi.Event.Object", None, None, None,
                         Gio.DBusSignalFlags.NONE, evento)
    for tipo in ("object:text-attributes-changed", "object:text-changed",
                 "object:text-caret-moved", "object:state-changed:focused"):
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
