#!/usr/bin/python3
"""Log the AT-SPI object events of every application with the role of the emitter.

usage: listen-events.py CODE OUTPUT SECONDS
"""
from importlib import import_module
from pathlib import Path
import sys
import time

from gi.repository import Gio, GLib

code, output, seconds = sys.argv[1:]
sys.path.insert(0, str(Path(code) / "scripts/acceptance/terminals"))
atspi = import_module("sondear-atspi")
bus = atspi.conectar()
log = open(output, "w", encoding="utf-8")
SKIPPED = {"BoundsChanged", "VisibleDataChanged", "TextBoundsChanged"}


# Name the role of the emitter, or a dash when it already left.
def role(sender, path):
    try:
        return atspi.llamar(bus, (sender, path), atspi.PREFIJO + "Accessible", "GetRoleName")
    except GLib.Error:
        return "-"


# Write one line per event with its detail, numbers and value.
def received(_connection, sender, path, interface, member, parameters):
    if member in SKIPPED:
        return
    detail, first, second, value, _properties = parameters.unpack()
    if isinstance(value, tuple):
        value = value[1] if len(value) > 1 else value
    log.write(f"{time.monotonic_ns()} {interface.rsplit('.', 1)[-1]}:{member}:{detail} "
              f"{first} {second} {value!r} [{role(sender, path)}] {sender}{path}\n")
    log.flush()


for kind in ("Object", "Window", "Focus"):
    bus.signal_subscribe(None, atspi.PREFIJO + "Event." + kind, None, None, None,
                         Gio.DBusSignalFlags.NONE, received)
loop = GLib.MainLoop()
GLib.timeout_add_seconds(int(seconds), loop.quit)
loop.run()
