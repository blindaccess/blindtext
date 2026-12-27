"""Show a GTK4 list, a text entry or a long button: the target of three scenarios."""

import os

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gio, Gtk  # noqa: E402


def activate(application):
    window = Gtk.ApplicationWindow(application=application, title="Transit list", default_width=500,
                                   default_height=500)
    scenario = os.environ["SERIES_SCENARIO"]
    if scenario == "list":
        content = Gtk.ListBox()
        for number in range(1, 41):
            content.append(Gtk.Label(label=f"Archivo {number}"))
    elif scenario == "echo":
        content = Gtk.Entry()
    else:
        content = Gtk.Button(label="Botón con un nombre muy largo para que la voz siga hablando varios "
                                   "segundos sin terminar mientras se mide el corte")
    window.set_child(content)
    window.present()
    (content.get_row_at_index(0) if scenario == "list" else content).grab_focus()


program = Gtk.Application(application_id="org.blindtext.series",
                          flags=Gio.ApplicationFlags.NON_UNIQUE)
program.connect("activate", activate)
program.run()
