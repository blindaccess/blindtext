from __future__ import annotations

import time
from collections import deque
from typing import Any

from gi.repository import Gio, GLib

PREFIX = "org.a11y.atspi."
REGISTRY = (PREFIX + "Registry", "/org/a11y/atspi/accessible/root")


def connect() -> Gio.DBusConnection:
    session = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    (address,) = session.call_sync(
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
        address,
        Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
        | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
        None,
        None,
    )


def call(
    bus: Gio.DBusConnection,
    target: tuple[str, str],
    interface: str,
    method: str,
    parameters: GLib.Variant | None = None,
) -> str | int | list[Any]:
    answer = bus.call_sync(
        *target,
        interface,
        method,
        parameters,
        None,
        Gio.DBusCallFlags.NONE,
        750,
        None,
    ).unpack()
    return answer[0] if len(answer) == 1 else answer


def name_of(bus: Gio.DBusConnection, target: tuple[str, str]) -> str:
    return read_property(bus, target, "Accessible", "Name")


def read_property(
    bus: Gio.DBusConnection, target: tuple[str, str], interface: str, key: str
) -> str | int | list[Any]:
    return call(
        bus,
        target,
        "org.freedesktop.DBus.Properties",
        "Get",
        GLib.Variant("(ss)", (PREFIX + interface, key)),
    )


def role_with_text(bus: Gio.DBusConnection, target: tuple[str, str], mark: str) -> str | None:
    pending = deque([target])
    seen = set()
    while pending and len(seen) < 40:
        current = pending.popleft()
        if current in seen:
            continue
        seen.add(current)
        try:
            interfaces = call(bus, current, PREFIX + "Accessible", "GetInterfaces")
            if PREFIX + "Text" in interfaces:
                end = min(read_property(bus, current, "Text", "CharacterCount"), 512)
                text = call(
                    bus, current, PREFIX + "Text", "GetText", GLib.Variant("(ii)", (0, end))
                )
                if mark in text:
                    return call(bus, current, PREFIX + "Accessible", "GetRoleName")
            pending.extend(call(bus, current, PREFIX + "Accessible", "GetChildren"))
        except GLib.Error:
            continue
    return None


def main() -> None:
    bus = connect()
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        children = call(bus, REGISTRY, PREFIX + "Accessible", "GetChildren")
        applications = [(target, name_of(bus, target)) for target in children]
        others = [
            (target, label)
            for target, label in applications
            if label.lower().replace(" ", "-") != "gnome-shell"
        ]
        confirmed = [
            label
            for target, label in others
            if role_with_text(bus, target, "control positivo visible") is not None
        ]
        if confirmed:
            print("positive control found")
            print(
                "registered applications:",
                ", ".join(sorted(label for _, label in applications)),
            )
            return
        time.sleep(0.15)
    raise RuntimeError("The AT-SPI session did not find the positive control")


if __name__ == "__main__":
    main()
