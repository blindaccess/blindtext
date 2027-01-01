#!/usr/bin/python3
"""External observer of the events of focus in the accessibility bus, with monotonic time.

usage: observer-focus-atspi.py FILE

Writes a line for each `object:state-changed:focused` with detail 1 (the object that gets the
focus):

    evento n=N ns=NANOS remitente=:1.5 ruta=/org/a11y/atspi/accessible/12

`ns` is `time.monotonic_ns()` (CLOCK_MONOTONIC, the same time as the recorder) taken in the first
instruction of the function that receives the signal. It does not use libatspi: it subscribes with
Gio to the accessibility bus and calls `RegisterEvent` of the registry so the toolkits emit the
event, like any reader. Some time after each event (1.5 s, without touching the measured path) it
asks for the role and the name of the object and writes `objeto n=N rol=... nombre=...`, which is
only for grouping.

It ends on SIGTERM or SIGINT. It writes `listo` on the standard output when it already listens.
Only for the private session of the tests. See docs/mediciones/2026-11-16-orca-foco.md.
"""

from __future__ import annotations

import signal
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib

DELAY_NAME_MS = 1500
TIMEOUT_MS = 2000


def direction_bus_accessibility() -> str:
    session = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    response = session.call_sync(
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.a11y.Bus",
        "GetAddress",
        None,
        GLib.VariantType("(s)"),
        Gio.DBusCallFlags.NONE,
        TIMEOUT_MS,
        None,
    )
    return response.unpack()[0]


def open_bus(direction_value: str) -> Gio.DBusConnection:
    return Gio.DBusConnection.new_for_address_sync(
        direction_value,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None,
        None,
    )


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    output_result = Path(sys.argv[1]).open("w", buffering=1, encoding="utf-8")  # noqa: SIM115 # it stays open while the program runs
    connection = open_bus(direction_bus_accessibility())
    counter = {"n": 0}

    def to_the_receive(
        _c: Gio.DBusConnection,
        sender: str,
        file_path: str,
        _i: str,
        _m: str,
        parameters: GLib.Variant,
    ) -> None:
        ns = time.monotonic_ns()
        object_name, detail1 = parameters[0], parameters[1]
        if object_name != "focused" or detail1 != 1:
            return
        counter["n"] += 1
        n = counter["n"]
        output_result.write(f"evento n={n} ns={ns} remitente={sender} ruta={file_path}\n")
        GLib.timeout_add(DELAY_NAME_MS, ask_name, n, sender, file_path)

    # Ask without waiting: this loop also gives the time to the next focus.
    def ask_name(n: str, sender: str, file_path: str) -> bool:
        answers = {}

        def note(kind: str, result: Gio.AsyncResult) -> None:
            try:
                answers[kind] = connection.call_finish(result).unpack()[0]
            except GLib.Error as error:
                answers[kind] = None
                answers["error"] = f"error:{error.code}"
            if {"name", "role"} <= answers.keys():
                failed = "error" in answers
                object_name = "?" if failed else answers["name"]
                role = answers["error"] if failed else answers["role"]
                role = role.replace(" ", "_")
                output_result.write(f"objeto n={n} rol={role} nombre={object_name!r}\n")

        interface = "org.a11y.atspi.Accessible"
        connection.call(
            sender,
            file_path,
            "org.freedesktop.DBus.Properties",
            "Get",
            GLib.Variant("(ss)", (interface, "Name")),
            GLib.VariantType("(v)"),
            Gio.DBusCallFlags.NONE,
            TIMEOUT_MS,
            None,
            lambda _connection, result: note("name", result),
        )
        connection.call(
            sender,
            file_path,
            interface,
            "GetRoleName",
            None,
            GLib.VariantType("(s)"),
            Gio.DBusCallFlags.NONE,
            TIMEOUT_MS,
            None,
            lambda _connection, result: note("role", result),
        )
        return False

    connection.signal_subscribe(
        None,
        "org.a11y.atspi.Event.Object",
        "StateChanged",
        None,
        "focused",
        Gio.DBusSignalFlags.NONE,
        to_the_receive,
    )
    connection.call_sync(
        "org.a11y.atspi.Registry",
        "/org/a11y/atspi/registry",
        "org.a11y.atspi.Registry",
        "RegisterEvent",
        GLib.Variant("(sass)", ("object:state-changed:focused", [], "")),
        None,
        Gio.DBusCallFlags.NONE,
        TIMEOUT_MS,
        None,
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
