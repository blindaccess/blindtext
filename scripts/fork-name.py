#!/usr/bin/env python3
"""Claims a name of the session bus and holds it until it is killed.

usage: fork-name.py NAME [WAIT_MS]

It is for the tests of another reader running at the same time (f08.002). It does what Orca does
when it starts: `RequestName` without a queue (answer 4, DO_NOT_QUEUE). With WAIT_MS it only claims
the name after that wait. When the process dies, the bus frees the name and sends
`NameOwnerChanged`, as with Orca.

Only for the tests: the reader does not use it.
"""

from __future__ import annotations

import sys

from gi.repository import Gio, GLib

# the connection is kept in the module: if the reference is lost, Gio closes the connection and the
# bus releases the name at once.
_bus = None


def main() -> int:
    if len(sys.argv) not in (2, 3):
        print("usage: fork-name.py NAME [WAIT_MS]", file=sys.stderr)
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
