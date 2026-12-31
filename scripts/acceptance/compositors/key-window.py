"""Show one text field and write down every key that reaches the application."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import TextIO

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gtk


# Record a key by the name that the application sees.
def record(log: TextIO, state: str, value: int) -> None:
    log.write(f"{state} {Gdk.keyval_name(value)}\n")
    log.flush()


def activate(application: Gtk.Application, log: TextIO) -> None:
    window = Gtk.ApplicationWindow(application=application, title="Key window")
    field = Gtk.Entry()
    keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
    keys.connect("key-pressed", lambda _keys, value, _code, _state: record(log, "press", value))
    keys.connect("key-released", lambda _keys, value, _code, _state: record(log, "release", value))
    window.add_controller(keys)
    window.set_child(field)
    window.present()
    field.grab_focus()


with Path(sys.argv[1]).open("a", encoding="utf-8") as output:
    program = Gtk.Application(application_id="ar.blindtext.KeyWindow")
    program.connect("activate", activate, output)
    program.run([])
