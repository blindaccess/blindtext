"""Expose a GTK3 popover and a native tree in the same window."""

from __future__ import annotations

import os
import time
from pathlib import Path

import gi

gi.require_version("Atk", "1.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Atk, Gdk, Gtk

# Keep keyboard focus on the entry while showing its related help.
window = Gtk.Window(title="Banco GTK")
window.set_default_size(440, 320)
content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
entry = Gtk.Entry()
entry.get_accessible().set_name("Código de entrega")
content.pack_start(entry, False, False, 0)
popup = Gtk.Popover.new(entry)
popup.set_modal(False)
popup.add(Gtk.Label(label="Usá el código del recibo"))
popup.get_child().show()
accessible = popup.get_accessible()
accessible.add_relationship(Atk.RelationType.POPUP_FOR, entry.get_accessible())

# Leave an unrelated panel available for the negative case.
plain = Gtk.Box()
plain.set_no_show_all(True)
plain_label = Gtk.Label(label="Detalles internos")
plain.add(plain_label)
plain_label.show()
content.pack_start(plain, False, False, 0)

# Let the native tree publish active descendants during arrow navigation.
rows = Gtk.ListStore(str)
for name in ("Entrega norte", "Entrega sur", "Entrega oeste"):
    rows.append((name,))
tree = Gtk.TreeView(model=rows)
tree.append_column(Gtk.TreeViewColumn("Destino", Gtk.CellRendererText(), text=0))
content.pack_end(tree, True, True, 0)


# Open the help and unrelated panel from the test keyboard.
def handle_key(_window: Gtk.Window, event: Gdk.EventKey) -> bool:
    if event.keyval == Gdk.KEY_F8:
        popup.popup()
        relation = accessible.ref_relation_set().get_relation_by_type(Atk.RelationType.POPUP_FOR)
        print(
            f"popup role={accessible.get_role().value_nick} "
            f"related={int(relation is not None)} focused={int(entry.has_focus())}",
            flush=True,
        )
    elif event.keyval == Gdk.KEY_F9:
        popup.popdown()
        plain.show()
    else:
        return False
    return True


# Publish the window-ready marker after focusing the entry.
window.connect("destroy", Gtk.main_quit)
window.connect("key-press-event", handle_key)
window.add(content)
window.show_all()
entry.grab_focus()
with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
Gtk.main()
