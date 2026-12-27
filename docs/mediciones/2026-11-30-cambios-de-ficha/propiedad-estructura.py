#!/usr/bin/env python3
"""Ejercita propiedades estructurales ATK de widgets GTK3 reales."""
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Atk", "1.0")
from gi.repository import Atk, GLib, Gtk


def main():
    ventana = Gtk.Window(title="Prueba de estructura accesible GTK3")
    ventana.set_default_size(420, 240)
    ventana.connect("destroy", Gtk.main_quit)
    caja = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    boton = Gtk.Button(label="Control principal")
    marco = Gtk.Frame(label="Grupo alternativo")
    marco.add(Gtk.Label(label="Contenido del grupo"))
    modelo = Gtk.ListStore(str)
    modelo.append(["Primera fila"])
    tabla = Gtk.TreeView(model=modelo)
    tabla.append_column(Gtk.TreeViewColumn("Nombre", Gtk.CellRendererText(), text=0))
    tabla.get_accessible().set_name("Tabla de prueba")
    for widget in (boton, marco, tabla):
        caja.pack_start(widget, False, False, 0)
    ventana.add(caja)
    ventana.show_all()
    accesible = boton.get_accessible()
    padre_alternativo = marco.get_accessible()
    accesible_tabla = tabla.get_accessible()
    leyenda = Gtk.Label(label="Leyenda nueva de tabla")
    caja.pack_start(leyenda, False, False, 0)
    leyenda.show()

    def anotar(nombre, detalle=""):
        print(f"{time.monotonic_ns()} {nombre} foco_boton={boton.has_focus()} "
              f"foco_tabla={tabla.has_focus()} {detalle}", flush=True)

    def ejecutar(nombre, accion):
        try:
            detalle = accion()
            anotar(nombre, detalle or "ok")
        except (AttributeError, TypeError, RuntimeError, GLib.Error) as error:
            anotar(nombre, f"error={error}")
        return False

    def cambiar_rol():
        accesible.set_role(Atk.Role.TOGGLE_BUTTON)
        return f"rol_obtenido={accesible.get_role().value_name}"

    def cambiar_padre():
        accesible.set_parent(padre_alternativo)
        return f"padre_coincide={accesible.get_parent() == padre_alternativo}"

    def cambiar_caption():
        if not isinstance(accesible_tabla, Atk.Table):
            return "error=accesible_no_implementa_Atk.Table"
        accesible_tabla.set_caption(leyenda.get_accessible())
        return f"caption_coincide={accesible_tabla.get_caption() == leyenda.get_accessible()}"

    def terminar():
        anotar("fin")
        Gtk.main_quit()
        return False

    anotar("ventana")
    GLib.timeout_add(4000, ejecutar, "foco-boton", boton.grab_focus)
    GLib.timeout_add(8000, ejecutar, "rol", cambiar_rol)
    GLib.timeout_add(12000, ejecutar, "padre", cambiar_padre)
    GLib.timeout_add(16000, ejecutar, "caption", cambiar_caption)
    GLib.timeout_add(20000, terminar)
    Gtk.main()


if __name__ == "__main__":
    main()
