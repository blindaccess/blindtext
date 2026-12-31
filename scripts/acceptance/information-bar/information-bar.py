from __future__ import annotations

import os
import time
from pathlib import Path

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gtk

# Build a banner that can appear without taking keyboard focus.
window = Gtk.Window(title="Registro de cambios")
content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
entry = Gtk.Entry()
entry.get_accessible().set_name("Título del cambio")
banner = Gtk.InfoBar()
banner.set_no_show_all(True)
label = Gtk.Label(label="Cambios guardados")
banner.get_content_area().add(label)
label.show()
content.pack_start(entry, False, False, 0)
content.pack_start(banner, False, False, 0)
window.add(content)


# Toggle the banner and report whether the entry kept focus.
def toggle(_window: Gtk.Window, key: Gdk.EventKey) -> bool:
    if key.keyval != Gdk.KEY_F8:
        return False
    visible = not banner.get_visible()
    banner.set_visible(visible)
    print(f"visible={int(visible)} entry-focused={int(entry.has_focus())}", flush=True)
    return True


# Open the window and signal the keyboard driver.
window.connect("key-press-event", toggle)
window.connect("destroy", Gtk.main_quit)
window.show_all()
entry.grab_focus()
with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
Gtk.main()
