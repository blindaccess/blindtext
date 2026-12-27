#!/usr/bin/env python3
"""Alterna ventanas GTK3 para observar eventos reales de activación."""
import time

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk


def main():
    def crear(titulo, nombre):
        ventana = Gtk.Window(title=titulo)
        ventana.set_default_size(320, 120)
        boton = Gtk.Button(label=nombre)
        ventana.add(boton)
        return ventana, boton

    ventana_a, boton_a = crear("Ventana A", "Botón de A")
    ventana_b, boton_b = crear("Ventana B", "Botón de B")
    ventana_a.connect("destroy", Gtk.main_quit)

    def anotar(paso):
        print(f"{time.monotonic_ns()} {paso} "
              f"activa_a={ventana_a.is_active()} foco_a={boton_a.has_focus()} "
              f"activa_b={ventana_b.is_active()} foco_b={boton_b.has_focus()}", flush=True)

    def ejecutar(paso, accion):
        accion()
        anotar(paso)
        GLib.timeout_add(500, registrar_estable, paso)
        return False

    def registrar_estable(paso):
        anotar(paso + "-estable")
        return False

    def terminar():
        anotar("fin")
        Gtk.main_quit()
        return False

    ventana_a.show_all()
    anotar("ventana-a-abierta")
    GLib.timeout_add(4000, ejecutar, "foco-a", boton_a.grab_focus)
    GLib.timeout_add(8000, ejecutar, "presentar-b", lambda: (ventana_b.show_all(), ventana_b.present()))
    GLib.timeout_add(12000, ejecutar, "volver-a", ventana_a.present)
    GLib.timeout_add(16000, ejecutar, "cerrar-b", ventana_b.close)
    GLib.timeout_add(20000, ejecutar, "cerrar-lector", lambda: None)
    GLib.timeout_add(24000, terminar)
    Gtk.main()


if __name__ == "__main__":
    main()
