"""Show a GTK 4 list and an entry for the key latency series."""
import sys, gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk
def start(a):
    w = Gtk.ApplicationWindow(application=a, title="Medición de BlindText", default_width=500, default_height=500)
    if sys.argv[1] == "lista":
        rows = Gtk.ListBox()
        for n in range(1, 41): rows.append(Gtk.Label(label=f"Archivo {n}"))
        w.set_child(rows); w.present(); rows.get_row_at_index(0).grab_focus()
    elif sys.argv[1] == "corte":
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL); w.set_child(box)
        for n in (1, 2): box.append(Gtk.Button(label=f"Botón {n} con un nombre muy largo para que la voz siga hablando varios segundos sin terminar"))
        w.present(); box.get_first_child().grab_focus()
    else:
        entry = Gtk.Entry(); w.set_child(entry); w.present(); entry.grab_focus()
app = Gtk.Application(application_id="org.blindtext.medicion"); app.connect("activate", start); app.run()
