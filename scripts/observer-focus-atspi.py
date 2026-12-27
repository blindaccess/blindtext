#!/usr/bin/python3
"""Observador externo de eventos de foco en el bus de accesibilidad, con hora monotónica.

uso: observer-focus-atspi.py ARCHIVO

Escribe una línea por cada `object:state-changed:focused` con detalle 1 (objeto que gana el foco):

    evento n=N ns=NANOS remitente=:1.5 ruta=/org/a11y/atspi/accessible/12

`ns` es `time.monotonic_ns()` (CLOCK_MONOTONIC, la misma hora que usa el grabador) tomada en la
primera instrucción de la función que recibe la señal. No usa libatspi: se suscribe con Gio al bus
de accesibilidad y llama a `RegisterEvent` del registro para que los toolkits emitan el evento,
igual que cualquier lector. Tiempo después de cada evento (1,5 s, sin tocar el camino medido) pide el
rol y el nombre del objeto y escribe `objeto n=N rol=... nombre=...`; sirve solo para agrupar.

Termina con SIGTERM o SIGINT. Escribe `listo` en la salida estándar cuando ya escucha.
Solo para la sesión privada de pruebas. Ver docs/mediciones/2026-11-16-orca-foco.md.
"""
from __future__ import annotations

import signal
import sys
import time

from gi.repository import Gio, GLib

DELAY_NAME_MS = 1500
TIMEOUT_MS = 2000


def direction_bus_accessibility() -> str:
    session = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    response = session.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None,
        GLib.VariantType("(s)"), Gio.DBusCallFlags.NONE, TIMEOUT_MS, None,
    )
    return response.unpack()[0]


def open_bus(direction_value: str) -> Gio.DBusConnection:
    return Gio.DBusConnection.new_for_address_sync(
        direction_value,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None, None,
    )


def property(connection, sender, file_path, interface, object_name):
    response = connection.call_sync(
        sender, file_path, "org.freedesktop.DBus.Properties", "Get",
        GLib.Variant("(ss)", (interface, object_name)), GLib.VariantType("(v)"),
        Gio.DBusCallFlags.NONE, TIMEOUT_MS, None,
    )
    return response.unpack()[0]


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    output_result = open(sys.argv[1], "w", buffering=1, encoding="utf-8")
    connection = open_bus(direction_bus_accessibility())
    counter = {"n": 0}

    def to_the_receive(_c, sender, file_path, _i, _m, parameters):
        ns = time.monotonic_ns()
        object_name, detail1 = parameters[0], parameters[1]
        if object_name != "focused" or detail1 != 1:
            return
        counter["n"] += 1
        n = counter["n"]
        output_result.write(f"evento n={n} ns={ns} remitente={sender} ruta={file_path}\n")
        GLib.timeout_add(DELAY_NAME_MS, ask_name, n, sender, file_path)

    def ask_name(n, sender, file_path):
        try:
            object_name = property(connection, sender, file_path, "org.a11y.atspi.Accessible", "Name")
            role = connection.call_sync(
                sender, file_path, "org.a11y.atspi.Accessible", "GetRoleName", None,
                GLib.VariantType("(s)"), Gio.DBusCallFlags.NONE, TIMEOUT_MS, None,
            ).unpack()[0]
        except GLib.Error as error:
            object_name, role = "?", f"error:{error.code}"
        output_result.write(f"objeto n={n} rol={role.replace(' ', '_')} nombre={object_name!r}\n")
        return False

    connection.signal_subscribe(
        None, "org.a11y.atspi.Event.Object", "StateChanged", None, "focused",
        Gio.DBusSignalFlags.NONE, to_the_receive,
    )
    connection.call_sync(
        "org.a11y.atspi.Registry", "/org/a11y/atspi/registry", "org.a11y.atspi.Registry",
        "RegisterEvent", GLib.Variant("(sass)", ("object:state-changed:focused", [], "")), None,
        Gio.DBusCallFlags.NONE, TIMEOUT_MS, None,
    )
    iteration_loop = GLib.MainLoop()
    for event_signal in (signal.SIGTERM, signal.SIGINT):
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, event_signal, iteration_loop.quit)
    print("listo", flush=True)
    iteration_loop.run()
    output_result.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
