#!/usr/bin/python3
"""Log the AT-SPI object events of every application with the role of the emitter.

usage: listen-events.py CODE OUTPUT SECONDS
"""

from __future__ import annotations

import os
import sys
import time
from importlib import import_module
from pathlib import Path

from gi.repository import Gio, GLib

code, output, seconds = sys.argv[1:]
sys.path.insert(0, str(Path(code) / "scripts/acceptance/terminals"))
atspi = import_module("sondear-atspi")
bus = atspi.conectar()
log = Path(output).open("w", encoding="utf-8")  # noqa: SIM115 # it stays open while the program runs
SKIPPED = {"BoundsChanged", "VisibleDataChanged", "TextBoundsChanged"}


# Name the role of the emitter, or a dash when it already left.
def role(sender: str, path: str) -> str:
    try:
        return atspi.llamar(bus, (sender, path), atspi.PREFIJO + "Accessible", "GetRoleName")
    except GLib.Error:
        return "-"


# Compare live focus with the provider cache.
def inspect_focus(sender: str, path: str) -> None:
    try:
        name = atspi.nombre(bus, (sender, path))
        log.write(f"live name={name!r} {sender}{path}\n")
        items = atspi.llamar(
            bus, (sender, "/org/a11y/atspi/cache"), atspi.PREFIJO + "Cache", "GetItems"
        )
        cached = [item[0][1] for item in items if item[0][1] == path]
        log.write(f"cache size={len(items)} present={bool(cached)}\n")
    except GLib.Error as error:
        log.write(f"query failed {error.message}\n")


# Write one line per event with its detail, numbers and value.
def received(
    _connection: Gio.DBusConnection,
    sender: str,
    path: str,
    interface: str,
    member: str,
    parameters: GLib.Variant,
) -> None:
    if member in SKIPPED:
        return
    detail, first, second, value, _properties = parameters.unpack()
    if isinstance(value, tuple):
        value = value[1] if len(value) > 1 else value
    log.write(
        f"{time.monotonic_ns()} {interface.rsplit('.', 1)[-1]}:{member}:{detail} "
        f"{first} {second} {value!r} [{role(sender, path)}] {sender}{path}\n"
    )
    if os.environ.get("NAVIGATION_INSPECT_FOCUS") == "1" and detail == "focused" and first:
        inspect_focus(sender, path)
    log.flush()


for kind in ("Object", "Window", "Focus"):
    bus.signal_subscribe(
        None, atspi.PREFIJO + "Event." + kind, None, None, None, Gio.DBusSignalFlags.NONE, received
    )
loop = GLib.MainLoop()
GLib.timeout_add_seconds(int(seconds), loop.quit)
loop.run()
