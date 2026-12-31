from __future__ import annotations

import os
import time
from pathlib import Path

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Atk", "1.0")
from gi.repository import Atk, Gdk, Gtk

# Give an editable child and its focusable parent distinct names.
window = Gtk.Window(title="Formulario de prueba")
group = Gtk.EventBox()
group.set_can_focus(True)
parent = group.get_accessible()
parent.set_role(Atk.Role.PANEL)
parent.set_name("Grupo de edición")
entry = Gtk.Entry()
entry.get_accessible().set_name("Título de la nota")
group.add(entry)
content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
content.pack_start(group, False, False, 0)
window.add(content)

# Give the form an alert that can show without taking focus.
alert = Gtk.Box()
alert.get_accessible().set_role(Atk.Role.ALERT)
alert.set_no_show_all(True)
message = Gtk.Label(label="Guardado sin errores")
alert.add(message)
message.show()
content.pack_start(alert, False, False, 0)


# Trigger each scenario with a key handled inside the GTK window.
def change_focus(_window: Gtk.Window, key: Gdk.EventKey) -> bool:
    if key.keyval == Gdk.KEY_F8:
        parent.notify_state_change(Atk.StateType.FOCUSED, True)
        print(f"parent-claim child-focused={int(entry.has_focus())}", flush=True)
        return True
    if key.keyval == Gdk.KEY_F9:
        group.grab_focus()
        print(f"parent-grab child-focused={int(entry.has_focus())}", flush=True)
        return True
    if key.keyval == Gdk.KEY_F10:
        alert.show()
        print(f"alert-shown child-focused={int(entry.has_focus())}", flush=True)
        return True
    return False


# Open the form and signal the keyboard driver.
window.connect("key-press-event", change_focus)
window.connect("destroy", Gtk.main_quit)
window.show_all()
entry.grab_focus()
with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
Gtk.main()
