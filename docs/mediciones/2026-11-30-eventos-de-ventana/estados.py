#!/usr/bin/env python3
"""Compara cambios de Gtk.Window con las señales AT-SPI del proveedor."""
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")

from gi.repository import Gdk, GLib, Gtk


def main():
    ventana = Gtk.Window(title="Estado de ventana inicial")
    ventana.set_default_size(520, 260)
    ventana.add(Gtk.Label(label="Prueba GTK3 de estados de ventana"))

    def registrar(nombre, estado):
        print(f"{time.monotonic_ns()} {nombre} "
              f"maximizada={bool(estado & Gdk.WindowState.MAXIMIZED)} "
              f"iconificada={bool(estado & Gdk.WindowState.ICONIFIED)} "
              f"activa={ventana.is_active()}", flush=True)

    def al_cambiar_estado(_ventana, evento):
        registrar("estado-gdk", evento.new_window_state)
        return False

    def ejecutar(nombre, orden):
        registrar(nombre, ventana.get_window().get_state())
        orden()
        return False

    ventana.connect("window-state-event", al_cambiar_estado)
    ventana.connect("destroy", lambda *_: Gtk.main_quit())
    ventana.show_all()
    GLib.timeout_add(2500, ejecutar, "maximizar", ventana.maximize)
    GLib.timeout_add(5000, ejecutar, "desmaximizar", ventana.unmaximize)
    GLib.timeout_add(7500, ejecutar, "renombrar", lambda: ventana.set_title("Estado de ventana nuevo"))
    GLib.timeout_add(10000, ejecutar, "redimensionar", lambda: ventana.resize(620, 330))
    GLib.timeout_add(12500, ejecutar, "minimizar", ventana.iconify)
    GLib.timeout_add(15000, ejecutar, "restaurar", ventana.deiconify)
    GLib.timeout_add(17500, ejecutar, "cerrar", ventana.close)
    Gtk.main()


if __name__ == "__main__":
    main()
