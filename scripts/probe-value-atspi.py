#!/usr/bin/env python3
"""Compares the data of the value signal with CurrentValue on the AT-SPI bus."""

from __future__ import annotations

import signal
import time

from gi.repository import Gio, GLib

VALUE = "org.a11y.atspi.Value"
PROPERTIES = "org.freedesktop.DBus.Properties"


def change_event(
    connection: Gio.DBusConnection,
    sender: str,
    file_path: str,
    _interface: str,
    _member: str,
    parameters: GLib.Variant,
) -> None:
    detail = parameters.get_child_value(0).get_string()
    if detail != "accessible-value":
        return
    hour = time.monotonic_ns()
    event_signal = parameters.get_child_value(3).get_variant()
    try:
        response = connection.call_sync(
            sender,
            file_path,
            PROPERTIES,
            "Get",
            GLib.Variant("(ss)", (VALUE, "CurrentValue")),
            GLib.VariantType.new("(v)"),
            Gio.DBusCallFlags.NONE,
            500,
            None,
        )
        input_value = response.get_child_value(0).get_variant()
        print(
            f"{hour} {sender} {file_path} señal={event_signal.get_type_string()}:{event_signal} "
            f"CurrentValue={input_value.get_type_string()}:{input_value}",
            flush=True,
        )
    except GLib.Error as error:
        print(f"{hour} {sender} {file_path} error of CurrentValue: {error}", flush=True)


def main() -> None:
    session = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    (direction_value,) = session.call_sync(
        "org.a11y.Bus",
        "/org/a11y/bus",
        "org.a11y.Bus",
        "GetAddress",
        None,
        GLib.VariantType.new("(s)"),
        Gio.DBusCallFlags.NONE,
        2000,
        None,
    ).unpack()
    bus = Gio.DBusConnection.new_for_address_sync(
        direction_value,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None,
        None,
    )
    iteration_loop = GLib.MainLoop()
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, iteration_loop.quit)
    bus.signal_subscribe(
        None,
        "org.a11y.atspi.Event.Object",
        "PropertyChange",
        None,
        None,
        Gio.DBusSignalFlags.NONE,
        change_event,
    )
    print("listo", flush=True)
    iteration_loop.run()


if __name__ == "__main__":
    main()
