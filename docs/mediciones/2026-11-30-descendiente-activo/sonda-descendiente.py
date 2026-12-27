#!/usr/bin/env python3
"""Registra el foco y la cadena de padres alrededor de cada descendiente activo."""
import os
import signal
import time

from gi.repository import Gio, GLib

ACCESIBLE = "org.a11y.atspi.Accessible"
NULA = "/org/a11y/atspi/null"
ENFOCADO = 1 << 12


def consultar(bus, referencia, interfaz, metodo, entrada, firma):
    return bus.call_sync(
        *referencia, interfaz, metodo, entrada, GLib.VariantType.new(firma),
        Gio.DBusCallFlags.NONE, 500, None,
    ).unpack()[0]


def cadena(bus, referencia):
    visitados = set()
    detalles = []
    while referencia[0] and referencia[1] != NULA and referencia not in visitados:
        visitados.add(referencia)
        try:
            estados = consultar(bus, referencia, ACCESIBLE, "GetState", None, "(au)")
            rol = consultar(bus, referencia, ACCESIBLE, "GetRole", None, "(u)")
            detalles.append(f"{referencia} rol={rol} foco={bool(estados[0] & ENFOCADO)}")
            referencia = consultar(
                bus, referencia, "org.freedesktop.DBus.Properties", "Get",
                GLib.Variant("(ss)", (ACCESIBLE, "Parent")), "(v)",
            )
        except GLib.Error as error:
            detalles.append(f"{referencia} error={error.message}")
            break
    return " -> ".join(detalles)


def sonda_cambios():
    anteriores = {}

    def cambio(bus, remitente, ruta, _interfaz, miembro, parametros):
        origen = (remitente, ruta)
        if miembro == "StateChanged":
            if parametros.get_child_value(0).get_string() != "focused":
                return
        print(f"{time.monotonic_ns()} {remitente} {ruta} {miembro} {parametros}", flush=True)
        if miembro != "ActiveDescendantChanged":
            return
        destino = parametros.get_child_value(3).get_variant().unpack()
        if not isinstance(destino, tuple) or len(destino) != 2:
            return
        for nombre, referencia in (("emisor", origen), ("anterior", anteriores.get(origen)),
                                   ("destino", destino)):
            if referencia and referencia[0] == remitente and referencia[1] != NULA:
                print(f"{nombre} {cadena(bus, referencia)}", flush=True)
        anteriores[origen] = destino

    return cambio


def main():
    direccion = os.environ.get("AT_SPI_BUS_ADDRESS")
    if not direccion:
        sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        direccion = consultar(
            sesion, ("org.a11y.Bus", "/org/a11y/bus"), "org.a11y.Bus", "GetAddress", None, "(s)",
        )
    bus = Gio.DBusConnection.new_for_address_sync(
        direccion,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None, None,
    )
    bucle = GLib.MainLoop()
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, bucle.quit)
    cambio = sonda_cambios()
    bus.signal_subscribe(None, "org.a11y.atspi.Event.Object", "ActiveDescendantChanged", None,
                         None, Gio.DBusSignalFlags.NONE, cambio)
    bus.signal_subscribe(None, "org.a11y.atspi.Event.Object", "StateChanged", None,
                         None, Gio.DBusSignalFlags.NONE, cambio)
    print("listo", flush=True)
    bucle.run()


if __name__ == "__main__":
    main()
