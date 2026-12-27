#!/usr/bin/env python3
"""Aplica y quita etiquetas en un TextView GTK mientras conserva el foco."""
import os
import time
import gi

version = os.environ.get("BLINDTEXT_GTK_VERSION", "3")
gi.require_version("Gtk", version + ".0")
from gi.repository import GLib, Gtk, Pango


def main():
    ventana = Gtk.Window(title="Banco atributos")
    ventana.set_default_size(500, 180)
    texto = Gtk.TextView()
    buffer = texto.get_buffer()
    buffer.set_text("Texto de prueba para atributos")
    negrita = buffer.create_tag("negrita", weight=Pango.Weight.BOLD)
    cursiva = buffer.create_tag("cursiva", style=Pango.Style.ITALIC)
    if version == "4":
        ventana.set_child(texto)
        ventana.present()
    else:
        ventana.add(texto)
        ventana.show_all()
    texto.grab_focus()

    def marcar(paso):
        print(f"{time.monotonic_ns()} {paso} foco={texto.has_focus()} "
              f"activa={ventana.is_active()}", flush=True)

    def cambio(nombre, etiqueta, aplicar):
        inicio, fin = buffer.get_bounds()
        if aplicar:
            buffer.apply_tag(etiqueta, inicio, fin)
        else:
            buffer.remove_tag(etiqueta, inicio, fin)
        marcar(nombre)
        return False

    def terminar():
        marcar("fin")
        bucle.quit()
        return False

    marcar("ventana abierta")
    GLib.timeout_add(5000, cambio, "aplicar-negrita", negrita, True)
    GLib.timeout_add(9000, cambio, "quitar-negrita", negrita, False)
    GLib.timeout_add(13000, cambio, "aplicar-cursiva", cursiva, True)
    GLib.timeout_add(17000, cambio, "quitar-cursiva", cursiva, False)
    GLib.timeout_add(21000, terminar)
    bucle = GLib.MainLoop()
    bucle.run()


if __name__ == "__main__":
    main()
