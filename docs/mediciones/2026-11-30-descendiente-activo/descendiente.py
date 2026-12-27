#!/usr/bin/env python3
"""GTK3: mover el cursor de una tabla para observar AT-SPI sin señales artificiales."""
import time

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk


def anotar(nombre, tabla):
    modelo, iterador = tabla.get_selection().get_selected()
    seleccion = modelo[iterador][0] if iterador is not None else "ninguna"
    ruta, _columna = tabla.get_cursor()
    cursor = ruta.to_string() if ruta is not None else "ninguno"
    print(
        f"{time.monotonic_ns()} {nombre} foco_tabla={tabla.has_focus()} "
        f"cursor={cursor} seleccion={seleccion}",
        flush=True,
    )


def main():
    ventana = Gtk.Window(title="Prueba de descendiente activo GTK3")
    ventana.set_default_size(400, 220)
    ventana.connect("destroy", Gtk.main_quit)
    modelo = Gtk.ListStore(str)
    for nombre in ("Primera fila", "Segunda fila", "Tercera fila"):
        modelo.append([nombre])
    tabla = Gtk.TreeView(model=modelo)
    tabla.get_accessible().set_name("Tabla de prueba")
    columna = Gtk.TreeViewColumn("Nombre", Gtk.CellRendererText(), text=0)
    tabla.append_column(columna)
    tabla.get_selection().set_mode(Gtk.SelectionMode.SINGLE)
    ventana.add(tabla)
    ventana.show_all()
    anotar("ventana", tabla)

    def enfocar():
        tabla.grab_focus()
        anotar("foco", tabla)
        return False

    def mover(indice, nombre=None):
        tabla.set_cursor(Gtk.TreePath.new_from_indices([indice]), columna, False)
        anotar(nombre or f"fila-{indice + 1}", tabla)
        return False

    def terminar():
        anotar("fin", tabla)
        Gtk.main_quit()
        return False

    GLib.timeout_add(4000, enfocar)
    GLib.timeout_add(8000, mover, 0)
    GLib.timeout_add(12000, mover, 1)
    GLib.timeout_add(16000, mover, 2)
    GLib.timeout_add(20000, mover, 0, "vuelve-fila-1")
    GLib.timeout_add(24000, terminar)
    Gtk.main()


if __name__ == "__main__":
    main()
