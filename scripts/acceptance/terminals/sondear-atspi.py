from __future__ import annotations

import time
from collections import deque
from typing import Any

from gi.repository import Gio, GLib

PREFIJO = "org.a11y.atspi."
REGISTRO = (PREFIJO + "Registry", "/org/a11y/atspi/accessible/root")


def conectar() -> Gio.DBusConnection:
    sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    (direccion,) = sesion.call_sync(
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.a11y.Bus",
        "GetAddress",
        None,
        None,
        Gio.DBusCallFlags.NONE,
        1500,
        None,
    ).unpack()
    return Gio.DBusConnection.new_for_address_sync(
        direccion,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None,
        None,
    )


def llamar(
    bus: Gio.DBusConnection,
    objeto: tuple[str, str],
    interfaz: str,
    metodo: str,
    parametros: GLib.Variant | None = None,
) -> str | int | list[Any]:
    respuesta = bus.call_sync(
        *objeto,
        interfaz,
        metodo,
        parametros,
        None,
        Gio.DBusCallFlags.NONE,
        750,
        None,
    ).unpack()
    return respuesta[0] if len(respuesta) == 1 else respuesta


def nombre(bus: Gio.DBusConnection, objeto: tuple[str, str]) -> str:
    return propiedad(bus, objeto, "Accessible", "Name")


def propiedad(
    bus: Gio.DBusConnection, objeto: tuple[str, str], interfaz: str, clave: str
) -> str | int | list[Any]:
    return llamar(
        bus,
        objeto,
        "org.freedesktop.DBus.Properties",
        "Get",
        GLib.Variant("(ss)", (PREFIJO + interfaz, clave)),
    )


def rol_con_texto(bus: Gio.DBusConnection, objeto: tuple[str, str], marca: str) -> str | None:
    pendientes = deque([objeto])
    vistos = set()
    while pendientes and len(vistos) < 40:
        actual = pendientes.popleft()
        if actual in vistos:
            continue
        vistos.add(actual)
        try:
            interfaces = llamar(bus, actual, PREFIJO + "Accessible", "GetInterfaces")
            if PREFIJO + "Text" in interfaces:
                fin = min(propiedad(bus, actual, "Text", "CharacterCount"), 512)
                texto = llamar(
                    bus, actual, PREFIJO + "Text", "GetText", GLib.Variant("(ii)", (0, fin))
                )
                if marca in texto:
                    return llamar(bus, actual, PREFIJO + "Accessible", "GetRoleName")
            pendientes.extend(llamar(bus, actual, PREFIJO + "Accessible", "GetChildren"))
        except GLib.Error:
            continue
    return None


def main() -> None:
    bus = conectar()
    limite = time.monotonic() + 8
    while time.monotonic() < limite:
        hijos = llamar(bus, REGISTRO, PREFIJO + "Accessible", "GetChildren")
        aplicaciones = [(objeto, nombre(bus, objeto)) for objeto in hijos]
        demas = [
            (objeto, etiqueta)
            for objeto, etiqueta in aplicaciones
            if etiqueta.lower().replace(" ", "-") != "gnome-shell"
        ]
        confirmados = [
            etiqueta
            for objeto, etiqueta in demas
            if rol_con_texto(bus, objeto, "control positivo visible") is not None
        ]
        if confirmados:
            print("control positivo encontrado")
            print(
                "aplicaciones registradas:",
                ", ".join(sorted(etiqueta for _, etiqueta in aplicaciones)),
            )
            return
        time.sleep(0.15)
    raise RuntimeError("La sesión AT-SPI no encontró el control positivo")


if __name__ == "__main__":
    main()
