#!/usr/bin/env python3
"""Reclama un nombre del bus de sesión y lo sostiene hasta que lo maten.

uso: fork-name.py NOMBRE [ESPERA_MS]

Sirve para las pruebas de convivencia con otro lector (f08.002): hace lo mismo
que Orca al arrancar, `RequestName` sin cola (respuesta 4, DO_NOT_QUEUE). Con
ESPERA_MS reclama el nombre recién después de esa espera. Al morir el proceso,
el bus libera el nombre y reparte el `NameOwnerChanged` como con Orca.

Solo para las pruebas; no lo usa el lector.
"""

from __future__ import annotations

import sys

from gi.repository import Gio, GLib

# the connection is kept in the module: if the reference is lost, Gio closes the connection and the
# bus releases the name at once.
_bus = None


def main() -> int:
    if len(sys.argv) not in (2, 3):
        print("uso: fork-name.py NOMBRE [ESPERA_MS]", file=sys.stderr)
        return 2
    object_name = sys.argv[1]
    wait_interval_ms = int(sys.argv[2]) if len(sys.argv) == 3 else 0
    if wait_interval_ms > 0:
        GLib.timeout_add(wait_interval_ms, claim, object_name)
    else:
        claim(object_name)
    GLib.MainLoop().run()
    return 0


def claim(object_name: str) -> bool:
    global _bus
    _bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    response = _bus.call_sync(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        GLib.Variant("(su)", (object_name, 4)),
        None,
        Gio.DBusCallFlags.NONE,
        -1,
        None,
    )
    print("reclamado:", object_name, response.unpack()[0], flush=True)
    return False


if __name__ == "__main__":
    raise SystemExit(main())
