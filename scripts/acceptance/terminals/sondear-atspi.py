from collections import deque
import time

from gi.repository import Gio, GLib

PREFIJO = "org.a11y.atspi."
REGISTRO = (PREFIJO + "Registry", "/org/a11y/atspi/accessible/root")


def conectar():
    sesion = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    direccion, = sesion.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress",
        None, None, Gio.DBusCallFlags.NONE, 1500, None,
    ).unpack()
    return Gio.DBusConnection.new_for_address_sync(
        direccion, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None,
    )


def llamar(bus, objeto, interfaz, metodo, firma=None, valores=()):
    respuesta = bus.call_sync(
        *objeto, interfaz, metodo,
        GLib.Variant(firma, valores) if firma else None,
        None, Gio.DBusCallFlags.NONE, 750, None,
    ).unpack()
    return respuesta[0] if len(respuesta) == 1 else respuesta


def nombre(bus, objeto):
    return propiedad(bus, objeto, "Accessible", "Name")


def propiedad(bus, objeto, interfaz, clave):
    return llamar(bus, objeto, "org.freedesktop.DBus.Properties", "Get", "(ss)",
                  (PREFIJO + interfaz, clave))


def rol_con_texto(bus, objeto, marca):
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
                texto = llamar(bus, actual, PREFIJO + "Text", "GetText", "(ii)", (0, fin))
                if marca in texto:
                    return llamar(bus, actual, PREFIJO + "Accessible", "GetRoleName")
            pendientes.extend(llamar(bus, actual, PREFIJO + "Accessible", "GetChildren"))
        except GLib.Error:
            continue
    return None


def main():
    bus = conectar()
    limite = time.monotonic() + 8
    while time.monotonic() < limite:
        hijos = llamar(bus, REGISTRO, PREFIJO + "Accessible", "GetChildren")
        aplicaciones = [(objeto, nombre(bus, objeto)) for objeto in hijos]
        demas = [(objeto, etiqueta) for objeto, etiqueta in aplicaciones
                 if etiqueta.lower().replace(" ", "-") != "gnome-shell"]
        confirmados = [etiqueta for objeto, etiqueta in demas
                       if rol_con_texto(bus, objeto, "control positivo visible") is not None]
        if confirmados:
            print("control positivo encontrado")
            print("aplicaciones registradas:", ", ".join(sorted(etiqueta for _, etiqueta in aplicaciones)))
            return
        time.sleep(0.15)
    raise RuntimeError("La sesión AT-SPI no encontró el control positivo")


if __name__ == "__main__":
    main()
