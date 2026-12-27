#!/usr/bin/env python3
"""Crea una ventana secundaria de GTK3 sin pedir foco."""
import os
import time

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk


def main():
    a = Gtk.Window(title="Ventana principal de preparación")
    boton = Gtk.Button(label="Control que mantiene el foco")
    a.add(boton)
    a.show_all()
    boton.grab_focus()
    popup = os.environ.get("BLINDTEXT_VENTANA_TIPO_POPUP") == "1"
    tipo = Gtk.WindowType.POPUP if popup else Gtk.WindowType.TOPLEVEL
    b = Gtk.Window(type=tipo, title="Ventana creada sin activar")
    if popup:
        b.set_transient_for(a)
    b.set_accept_focus(False)
    b.set_focus_on_map(False)
    b.add(Gtk.Label(label="Contenido de la ventana secundaria"))

    def marcar(paso):
        print(f"{time.monotonic_ns()} {paso} activa_a={a.is_active()} "
              f"foco_a={boton.has_focus()} activa_b={b.is_active()}", flush=True)

    def preparar():
        b.show_all()
        marcar("crear-b")
        return False

    def comprobar():
        marcar("crear-b-estable")
        return False

    def terminar():
        marcar("fin")
        Gtk.main_quit()
        return False

    marcar("ventana abierta")
    GLib.timeout_add(8000, preparar)
    GLib.timeout_add(12000, comprobar)
    GLib.timeout_add(16000, terminar)
    Gtk.main()


if __name__ == "__main__":
    main()
