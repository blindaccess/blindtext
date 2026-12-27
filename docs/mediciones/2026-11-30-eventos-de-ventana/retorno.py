#!/usr/bin/env python3
"""A → B → A; cambia A en segundo plano y registra estados estables."""
import os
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

    a, boton_a = crear("Ventana A", "Botón inicial de A")
    b, boton_b = crear("Ventana B", "Botón de B")
    if os.environ.get("BLINDTEXT_VENTANA_B_SIN_FOCO") == "1":
        boton_b.set_can_focus(False)

    def marcar(paso):
        print(f"{time.monotonic_ns()} {paso} activa_a={a.is_active()} "
              f"foco_a={boton_a.has_focus()} activa_b={b.is_active()} "
              f"foco_b={boton_b.has_focus()}", flush=True)

    def paso(nombre, accion):
        accion()
        marcar(nombre)
        GLib.timeout_add(800, estable, nombre)
        return False

    def estable(nombre):
        marcar(nombre + "-estable")
        return False

    def abrir_b():
        b.show_all()
        boton_b.grab_focus()
        b.present()

    def terminar():
        marcar("fin")
        Gtk.main_quit()
        return False

    a.show_all()
    boton_a.grab_focus()
    marcar("ventana abierta")
    GLib.timeout_add(4000, paso, "foco-a", a.present)
    GLib.timeout_add(8000, paso, "presentar-b", abrir_b)
    GLib.timeout_add(12000, paso, "cambio-inactivo", lambda: boton_a.set_label("Cambio silencioso de A"))
    GLib.timeout_add(16000, paso, "volver-a", a.present)
    GLib.timeout_add(21000, terminar)
    Gtk.main()


if __name__ == "__main__":
    main()
