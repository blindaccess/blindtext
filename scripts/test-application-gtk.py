#!/usr/bin/env python3
"""Small gtk application to test at-spi events: it changes the focus and the text by itself.

usage: test-application-gtk.py [3|4] [seconds] [foco-simulado]
With foco-simulado (only gtk3) the window takes itself as active without the compositor: a headless
gnome-shell does not send the keyboard focus, and without it at-spi never marks an object as
focused. It ends by itself after that time. Without DISPLAY it uses wayland.
INTERVALO_MS (500 by default) says how often the focus moves, and the time in seconds is kept (with
3000 and 60 seconds there are 20 steps). With SIN_TEXTO=1 it does not write in the entry and only
moves the focus (a reader that reads the new text takes seconds in the entry and spoils the
measurement of the next focus).
With SOLO_ENTRADA=1 the focus stays in the entry all the time and nothing is written: it is for
typing with the virtual keyboard and measuring the echo of a character without changes of focus in
between. With ESCENARIO=corte the window has two buttons with a long name, and the focus goes from
one to the other: the script sends a key while the phrase sounds and measures when it is no longer
heard. With ESCENARIO=lista the window has a list of 40 rows and the focus stays on the list: the
script sends down arrows and measures the phrase of the new row.
With ESCENARIO=ventanas a new window opens each interval, the previous one closes and, some time
after it is active, the button gets the focus: the activation comes before the focus, as on a
desktop, which measures the warm-up. RETARDO_FOCO_MS (200 by default) is the time between both. A
window that is already active does not emit the activation again, so a new one is opened.
With ESCENARIO=texto it opens a window with a text field of several lines (one of them empty) and an
entry of one line, with the focus on the text: the virtual keyboard sends the keys of the script,
and the loop decides what is said by the last navigation key.
With ESCENARIO=relaciones it focuses, in order, a button without a name that another widget labels,
a button with a related description and an entry with a related error message.
With ESCENARIO=ancestros it follows a script of twenty seconds: a window with a named group that has
a list of three rows, a dialog that opens and closes, a second window with a check box that is
checked, and a window with nothing that can be focused. It measures what is said when the window
changes, when a group is entered, when the list moves, when the dialog opens and closes, and when
the box is checked. Each step writes its monotonic time and its name in PASO_ARCHIVO, if it is
given.
"""

from __future__ import annotations

import os
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

import gi

version = sys.argv[1] if len(sys.argv) > 1 else "4"
seconds = int(sys.argv[2]) if len(sys.argv) > 2 else 10
interval_ms = int(os.environ.get("INTERVALO_MS", "500"))
only_input = bool(os.environ.get("SOLO_ENTRADA"))
scenario = os.environ.get("ESCENARIO", "foco")
if scenario not in (
    "foco",
    "corte",
    "lista",
    "ventanas",
    "ancestros",
    "texto",
    "relaciones",
    "flujo",
):
    sys.exit(
        "ESCENARIO has to be foco, corte, lista, ventanas, ancestros, texto, relaciones or flujo"
    )
# long names: the phrase must keep sounding when the cutoff key arrives.
NAME_LONG_ONE = "Botón de confirmación de la operación que guarda todos los cambios pendientes"
NAME_LONG_TWO = "Botón de descarte de la operación que abandona todos los cambios pendientes"
if interval_ms < 100:
    sys.exit("INTERVALO_MS has to be at least 100")
if version not in ("3", "4"):
    sys.exit("the version of gtk has to be 3 or 4")
if version == "3" and scenario not in ("foco", "corte", "lista"):
    sys.exit("gtk 3 only has foco, corte and lista")
gi.require_version("Gtk", version + ".0")
from gi.repository import GLib, Gtk

steps = {"n": 0}
active_window = {"ventana": None}
relation_auxiliary = []


def relation_gtk(
    origin_state: Gtk.Widget, value_type: Gtk.AccessibleRelation, destination: Gtk.Widget
) -> None:
    # PyGObject does not convert this relation's reference list to GValue.
    import ctypes as c

    pointer = c.pythonapi.PyCapsule_GetPointer
    pointer.argtypes = [c.py_object, c.c_char_p]
    pointer.restype = c.c_void_p
    refresh_configuration = c.CDLL("libgtk-4.so.1").gtk_accessible_update_relation
    refresh_configuration.argtypes = [c.c_void_p, c.c_int]
    refresh_configuration.restype = None
    refresh_configuration(
        pointer(origin_state.__gpointer__, None),
        int(value_type),
        c.c_void_p(pointer(destination.__gpointer__, None)),
        c.c_void_p(),
        c.c_int(-1),
    )


def build_widgets() -> list[Any]:
    """The widgets of the scenario: two long buttons, a list of 40 rows, or the entry and two
    buttons."""
    if scenario == "corte":
        return [Gtk.Button(label=NAME_LONG_ONE), Gtk.Button(label=NAME_LONG_TWO)]
    if scenario == "lista":
        listing = Gtk.ListBox()
        listing.set_selection_mode(Gtk.SelectionMode.SINGLE)
        for number in range(1, 41):
            row_entry = Gtk.ListBoxRow()
            caption = "Elemento " + str(number) + " de la lista de prueba"
            if version == "4":
                row_entry.set_child(Gtk.Label(label=caption))
                row_entry.update_property([Gtk.AccessibleProperty.LABEL], [caption])
                listing.append(row_entry)
            else:
                row_entry.add(Gtk.Label(label=caption))
                listing.add(row_entry)
        return [listing]
    if scenario == "relaciones":
        accessible_label = Gtk.Label(label="Nombre del archivo")
        button_labeled = Gtk.Button()
        relation_gtk(button_labeled, Gtk.AccessibleRelation.LABELLED_BY, accessible_label)
        button_described = Gtk.Button(label="Guardar cambios")
        details = Gtk.Label(label="Se guardarán los cambios pendientes")
        relation_gtk(button_described, Gtk.AccessibleRelation.DESCRIBED_BY, details)
        input_entry = Gtk.Entry()
        input_entry.update_property([Gtk.AccessibleProperty.LABEL], ["Archivo"])
        error = Gtk.Label(label="El archivo no puede estar vacío")
        relation_auxiliary[:] = [accessible_label, details, error]
        if hasattr(Gtk.AccessibleRelation, "ERROR_MESSAGE"):
            relation_gtk(input_entry, Gtk.AccessibleRelation.ERROR_MESSAGE, error)
        if hasattr(Gtk.AccessibleState, "INVALID"):
            from gi.repository import GObject

            invalid_value = GObject.Value(GObject.TYPE_INT, int(Gtk.AccessibleInvalidState.TRUE))
            input_entry.update_state([Gtk.AccessibleState.INVALID], [invalid_value])
        return [button_labeled, button_described, input_entry]
    return [Gtk.Entry(), Gtk.Button(label="Aceptar"), Gtk.Button(label="Cancelar")]


def build_value(pane: Gtk.Window) -> list[Any]:
    """Makes the widgets of the scenario and gives back the ones that get the focus."""
    bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
    widgets = build_widgets()
    for widget in widgets:
        bounding_box.append(widget) if version == "4" else bounding_box.pack_start(
            widget, False, False, 0
        )
    if scenario == "relaciones":
        for auxiliary in relation_auxiliary:
            bounding_box.append(auxiliary)
    if version == "4":
        pane.set_child(bounding_box)
    else:
        pane.add(bounding_box)
        pane.show_all()
    return widgets


def new_window(
    application_layer: Gtk.Application, close_application: Callable[..., None] | None
) -> bool:
    """Opens a new window and later focuses its button: the activation comes first."""
    step = steps["n"]
    steps["n"] += 1
    pane = Gtk.ApplicationWindow(application=application_layer, title="prueba ventana " + str(step))
    pane.set_default_size(300, 150)
    button = Gtk.Button(label="Aceptar")
    pane.set_child(button)
    previous = active_window["ventana"]
    active_window["ventana"] = pane
    pane.present()
    focus_delay = int(os.environ.get("RETARDO_FOCO_MS", "200"))
    GLib.timeout_add(focus_delay, navigate, button)
    if previous is not None:
        GLib.timeout_add(50, close_window, previous)
    if step >= seconds * 1000 // interval_ms - 1:
        # the last window also gets its focus before the end
        GLib.timeout_add(max(interval_ms, focus_delay + 100), close_application)
        return False
    return True


def navigate(button: Gtk.Button) -> bool:
    """Gives the focus to the button of the window that has just become active."""
    button.grab_focus()
    return False


def close_window(pane: Gtk.Window) -> bool:
    """Closes the previous window, so that they do not add up."""
    pane.close()
    return False


def move_ahead(widgets: list[Gtk.Widget], close_application: Callable[..., None] | None) -> bool:
    """Each interval (500 ms by default) moves the focus and, in the scenario of focus, writes."""
    step = steps["n"]
    steps["n"] += 1
    if scenario == "lista":
        # focus stays on the list: the arrows are sent by the measuring script.
        if step == 0:
            widgets[0].grab_focus()
    elif only_input:
        # focus stays on the entry: only the first step focuses it, so as not to repeat the event.
        if step == 0:
            widgets[0].grab_focus()
    else:
        widgets[step % len(widgets)].grab_focus()
    if scenario == "foco" and not only_input and step % 3 == 0 and not os.environ.get("SIN_TEXTO"):
        widgets[0].set_text("prueba " + str(step))
    if step >= seconds * 1000 // interval_ms - 1:
        close_application()
        return False
    return True


def note_step(object_name: str) -> None:
    """Notes the monotonic time and the name of the step, which the measurement uses as a window."""
    file_item = os.environ.get("PASO_ARCHIVO")
    if not file_item:
        return
    with Path(file_item).open("a", encoding="utf-8") as output_result:
        output_result.write(str(time.monotonic_ns()) + " " + object_name + "\n")


def window_with_title(
    application_layer: Gtk.Application, window_title: str, high: int = 200
) -> Gtk.Window:
    """A window of the application with its title, which is its accessible name."""
    pane = Gtk.ApplicationWindow(application=application_layer, title=window_title)
    pane.set_default_size(320, high)
    return pane


def list_with_rows(captions: list[str]) -> tuple[Any, Any]:
    """A list with a row for each label, which is its accessible name."""
    listing = Gtk.ListBox()
    listing.set_selection_mode(Gtk.SelectionMode.SINGLE)
    rows = []
    for caption in captions:
        row_entry = Gtk.ListBoxRow()
        row_entry.set_child(Gtk.Label(label=caption))
        row_entry.update_property([Gtk.AccessibleProperty.LABEL], [caption])
        listing.append(row_entry)
        rows.append(row_entry)
    return listing, rows


def assemble_window_one(application_layer: Gtk.Application) -> tuple[Any, Any]:
    """Window one: a named group («Opciones») with a list of three rows inside."""
    pane = window_with_title(application_layer, "Ventana uno de prueba")
    bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
    object_group = Gtk.Frame(label="Opciones")
    listing, rows = list_with_rows(["Nombre del archivo", "Carpeta", "Formato"])
    object_group.set_child(listing)
    bounding_box.append(object_group)
    pane.set_child(bounding_box)
    return pane, rows


def assemble_window_two(application_layer: Gtk.Application) -> tuple[Any, Any, Any]:
    """Window two: a button and a check box that is not checked."""
    pane = window_with_title(application_layer, "Ventana dos de prueba")
    bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
    button = Gtk.Button(label="Continuar")
    checkbox = Gtk.CheckButton(label="Recordar")
    bounding_box.append(button)
    bounding_box.append(checkbox)
    pane.set_child(bounding_box)
    return pane, button, checkbox


def build_empty_window(application_layer: Gtk.Application) -> Gtk.Window:
    """The empty window: only a label, and nothing that can be focused."""
    pane = window_with_title(application_layer, "Ventana vacía de prueba", 120)
    pane.set_child(Gtk.Label(label="sin nada enfocable"))
    return pane


class AncestorSteps:
    """The steps of the scenario of ancestors. Each one notes its time."""

    def __init__(self, application_layer: Gtk.Application) -> None:
        self.application_layer = application_layer
        self.window_one, self.rows = assemble_window_one(application_layer)
        self.window_two, self.button_two, self.checkbox = assemble_window_two(application_layer)
        self.empty_one = build_empty_window(application_layer)
        self.dialog = None

    def step_row(self, number: int) -> bool:
        note_step("fila-" + str(number + 1))
        self.rows[number].grab_focus()
        return False

    def open_dialog(self) -> None:
        note_step("dialogo-abierto")
        self.dialog = window_with_title(self.application_layer, "Diálogo de prueba", 120)
        self.dialog.set_transient_for(self.window_one)
        self.dialog.set_modal(True)
        bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        button = Gtk.Button(label="Aceptar")
        bounding_box.append(button)
        self.dialog.set_child(bounding_box)
        self.dialog.present()
        # focus enters after the mirror knows the dialog: this is how it is announced as an
        # ancestor.
        focus_later(500, button)

    def close_dialog(self) -> None:
        note_step("dialogo-cerrado")
        if self.dialog is not None:
            self.dialog.close()
            self.dialog = None

    def pass_to_window_two(self) -> None:
        note_step("ventana-dos")
        self.window_two.present()
        focus_later(200, self.button_two)

    def focus_checkbox(self) -> None:
        note_step("casilla-enfocada")
        self.checkbox.grab_focus()

    def mark_checkbox(self) -> None:
        note_step("casilla-marcada")
        self.checkbox.set_active(True)

    def return_to_checkbox(self) -> None:
        note_step("casilla-de-nuevo")
        self.button_two.grab_focus()
        focus_later(50, self.checkbox)

    def open_empty(self) -> None:
        note_step("ventana-vacia")
        self.empty_one.present()

    def complete(self) -> bool:
        note_step("fin")
        self.window_two.close()
        self.empty_one.close()
        self.application_layer.quit()
        return False


# gives the focus to a widget after that time, only once
def focus_later(processing_delay: int, widget: Gtk.Widget) -> None:
    GLib.timeout_add(processing_delay, lambda: (widget.grab_focus(), False)[1])


def hyphen_ancestors(application_layer: Gtk.Application) -> None:
    """Runs the steps of the scenario of ancestors."""
    script = AncestorSteps(application_layer)
    note_step("ventana-uno")
    script.window_one.present()
    focus_later(200, script.rows[0])
    steps = [
        (2500, lambda: script.step_row(1)),
        (5000, lambda: script.step_row(2)),
        (7500, script.open_dialog),
        (10000, script.close_dialog),
        (12500, script.pass_to_window_two),
        (15000, script.focus_checkbox),
        (16500, script.mark_checkbox),
        (18000, script.return_to_checkbox),
        (21000, script.open_empty),
        (24000, script.complete),
    ]
    for processing_delay, function in steps:
        GLib.timeout_add(processing_delay, function)


def assemble_window_text(application_layer: Gtk.Application) -> tuple[Any, Any, Any]:
    """The window of the scenario of text: a field of several lines, one empty, and an entry."""
    pane = window_with_title(application_layer, "Texto de prueba", 320)
    bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
    view = Gtk.TextView()
    view.set_wrap_mode(Gtk.WrapMode.WORD)
    # the tab key moves focus, as on a desktop, instead of inserting a tab into the text.
    view.set_accepts_tab(False)
    padding = "\n".join("linea de relleno " + str(number) for number in range(1, 41))
    view.get_buffer().set_text("linea uno\n\nlinea tres\n" + padding)
    input_entry = Gtk.Entry()
    listing, _rows = list_with_rows(["primera", "segunda", "tercera"])
    checkbox = Gtk.CheckButton(label="Recordar")
    bounding_box.append(view)
    bounding_box.append(input_entry)
    bounding_box.append(listing)
    bounding_box.append(checkbox)
    pane.set_child(bounding_box)
    return pane, view, input_entry


def hyphen_text(application_layer: Gtk.Application) -> None:
    """Opens the window of the scenario of text and leaves the focus in the field. The script sends
    the keys."""
    pane, view, _input = assemble_window_text(application_layer)
    note_step("texto-ventana")
    buffer = view.get_buffer()
    # the cursor starts at the beginning: the script's keys go down from the first line.
    buffer.place_cursor(buffer.get_start_iter())
    # the cursor position is recorded: it helps to understand which line the toolkit returns.
    buffer.connect(
        "notify::cursor-position",
        lambda buffer, _: note_step("cursor " + str(buffer.props.cursor_position)),
    )
    pane.present()
    GLib.timeout_add(200, lambda: (view.grab_focus(), False)[1])


def hyphen_stream(application_layer: Gtk.Application) -> None:
    """Opens three linked views to test say all."""
    pane = Gtk.ApplicationWindow(application=application_layer, title="Prueba de flujo GTK4")
    pane.set_default_size(600, 420)
    bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    views = []
    for object_name, spoken_text in (
        ("A", "A: El faro guía barcos.\nA: La boya marca el canal."),
        ("B", "B: El tren cruza el valle.\nB: La estación queda lejos."),
        ("C", "C: La lluvia moja el patio.\nC: El viento mueve hojas."),
    ):
        view = Gtk.TextView()
        view.set_wrap_mode(Gtk.WrapMode.WORD_CHAR)
        view.get_buffer().set_text(spoken_text)
        view.set_vexpand(True)
        bounding_box.append(Gtk.Label(label=object_name, xalign=0))
        bounding_box.append(view)
        views.append(view)
    relation_gtk(views[0], Gtk.AccessibleRelation.FLOW_TO, views[1])
    relation_gtk(views[1], Gtk.AccessibleRelation.FLOW_TO, views[2])
    if os.environ.get("BLINDTEXT_FLUJO_CICLO") == "1":
        relation_gtk(views[2], Gtk.AccessibleRelation.FLOW_TO, views[0])
    pane.set_child(bounding_box)
    pane.present()
    views[0].grab_focus()
    note_step("texto-ventana")
    # The next two focus events allow closing the diagnostic with its journal.
    GLib.timeout_add(14500, navigate, views[1])
    GLib.timeout_add(15500, navigate, views[2])


if version == "4":

    def activate(application_layer: Gtk.Application) -> None:
        if scenario == "ancestros":
            hyphen_ancestors(application_layer)
            return
        if scenario == "texto":
            hyphen_text(application_layer)
            return
        if scenario == "flujo":
            hyphen_stream(application_layer)
            return
        if scenario == "ventanas":
            if new_window(application_layer, application_layer.quit):
                GLib.timeout_add(interval_ms, new_window, application_layer, application_layer.quit)
            return
        pane = Gtk.ApplicationWindow(application=application_layer, title="prueba blindtext gtk4")
        pane.set_default_size(300, 150)
        widgets = build_value(pane)
        if scenario == "relaciones":
            note_step("relaciones-ventana")
        pane.present()
        GLib.timeout_add(interval_ms, move_ahead, widgets, application_layer.quit)

    application_layer = Gtk.Application(application_id="ar.blindtext.PruebaGtk4")
    application_layer.connect("activate", activate)
    application_layer.run([])
else:
    pane = Gtk.Window(title="prueba blindtext gtk3")
    pane.set_default_size(300, 150)
    pane.connect("destroy", lambda *_: Gtk.main_quit())
    widgets = build_value(pane)
    if "foco-simulado" in sys.argv[3:]:
        from gi.repository import Gdk

        input_event = Gdk.Event.new(Gdk.EventType.FOCUS_CHANGE)
        input_event.focus_change.window = pane.get_window()
        input_event.focus_change.in_ = 1
        pane.event(input_event)
    GLib.timeout_add(interval_ms, move_ahead, widgets, Gtk.main_quit)
    Gtk.main()
