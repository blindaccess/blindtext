#!/usr/bin/env python3
"""Escenario autónomo de valor AT-SPI; ejecutar en sesiones separadas para GTK 3 y 4."""

from __future__ import annotations

import argparse
import time
from collections.abc import Callable
from typing import Any

parser = argparse.ArgumentParser()
parser.add_argument("gtk", choices=("3", "4"))
parser.add_argument(
    "--foco-simulado",
    action="store_true",
    help="solo GTK3, para diagnóstico",
    dest="focus_simulated",
)
args = parser.parse_args()
if args.gtk == "4" and args.focus_simulated:
    parser.error("--foco-simulado solo es compatible con GTK3")

import gi

gi.require_version("Gtk", args.gtk + ".0")
from gi.repository import GLib, Gtk


def note(spoken_text: str) -> None:
    print(f"{time.monotonic_ns()} {spoken_text}", flush=True)


def build_value() -> tuple[Any, Any, Any, Any]:
    pane = Gtk.Window(title="Prueba de valores GTK" + args.gtk)
    pane.set_default_size(420, 200)
    bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
    slider = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 0.25)
    slider.set_digits(2)
    slider.set_value(0)
    progress = Gtk.ProgressBar()
    button = Gtk.Button(label="Otro control")
    if args.gtk == "4":
        slider.update_property([Gtk.AccessibleProperty.LABEL], ["Volumen de prueba"])
        progress.update_property([Gtk.AccessibleProperty.LABEL], ["Progreso de prueba"])
        for widget in (slider, progress, button):
            bounding_box.append(widget)
        pane.set_child(bounding_box)
        pane.present()
    else:
        slider.get_accessible().set_name("Volumen de prueba")
        progress.get_accessible().set_name("Progreso de prueba")
        for widget in (slider, progress, button):
            bounding_box.pack_start(widget, False, False, 0)
        pane.add(bounding_box)
        pane.show_all()
        if args.focus_simulated:
            from gi.repository import Gdk

            input_event = Gdk.Event.new(Gdk.EventType.FOCUS_CHANGE)
            input_event.focus_change.window = pane.get_window()
            input_event.focus_change.in_ = 1
            pane.event(input_event)
    return pane, slider, progress, button


def schedule(
    processing_delay: int, object_name: str, action_event: Callable[..., Any], slider: Gtk.Scale
) -> None:
    def execute() -> bool:
        action_event()
        note(f"{object_name} foco_deslizador={slider.has_focus()}")
        return False

    GLib.timeout_add(processing_delay, execute)


def repeat_value(slider: Gtk.Scale) -> None:
    slider.set_value(45)
    slider.set_value(37.5)


def main() -> None:
    pane, slider, progress, button = build_value()
    iteration_loop = GLib.MainLoop()
    pane.connect("destroy", lambda *_: iteration_loop.quit())
    note("ventana")
    schedule(1000, "foco-boton", button.grab_focus, slider)
    schedule(4000, "foco-deslizador", slider.grab_focus, slider)
    for processing_delay, input_value in ((8000, 12.75), (12000, 37.5), (16000, 81.25)):
        schedule(
            processing_delay,
            f"valor-{input_value}",
            lambda v=input_value: slider.set_value(v),
            slider,
        )
    schedule(14000, "repite-37.5", lambda: repeat_value(slider), slider)
    schedule(20000, "progreso-50-sin-foco", lambda: progress.set_fraction(0.5), slider)
    schedule(24000, "pierde-foco", button.grab_focus, slider)
    schedule(28000, "valor-25-sin-foco", lambda: slider.set_value(25), slider)
    schedule(32000, "fin", iteration_loop.quit, slider)
    iteration_loop.run()


if __name__ == "__main__":
    main()
