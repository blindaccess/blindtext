#!/usr/bin/env python3
"""Cambios reales de nombre y descripción accesibles en widgets GTK3."""
import time

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk


def main():
    ventana = Gtk.Window(title="Prueba de propiedades GTK3")
    ventana.set_default_size(400, 180)
    ventana.connect("destroy", Gtk.main_quit)
    caja = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
    enfocado = Gtk.Button(label="Control principal")
    otro = Gtk.Button(label="Control secundario")
    caja.pack_start(enfocado, False, False, 0)
    caja.pack_start(otro, False, False, 0)
    ventana.add(caja)
    ventana.show_all()
    accesible = enfocado.get_accessible()
    accesible_otro = otro.get_accessible()
    accesible.set_description("Descripción inicial")
    accesible_otro.set_description("Descripción secundaria inicial")

    def anotar(nombre):
        print(f"{time.monotonic_ns()} {nombre} foco_principal={enfocado.has_focus()} "
              f"foco_secundario={otro.has_focus()}", flush=True)

    def ejecutar(nombre, accion):
        accion()
        anotar(nombre)
        return False

    def terminar():
        anotar("fin")
        Gtk.main_quit()
        return False

    anotar("ventana")
    GLib.timeout_add(4000, ejecutar, "foco-principal", enfocado.grab_focus)
    GLib.timeout_add(8000, ejecutar, "nombre-principal", lambda: enfocado.set_label("Nombre nuevo"))
    GLib.timeout_add(12000, ejecutar, "descripcion-principal", lambda: accesible.set_description("Descripción nueva"))
    GLib.timeout_add(16000, ejecutar, "nombre-secundario", lambda: otro.set_label("Nombre secundario nuevo"))
    GLib.timeout_add(20000, ejecutar, "descripcion-secundaria", lambda: accesible_otro.set_description("Descripción secundaria nueva"))
    GLib.timeout_add(24000, terminar)
    Gtk.main()


if __name__ == "__main__":
    main()
