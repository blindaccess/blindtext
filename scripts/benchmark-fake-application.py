#!/usr/bin/env python3
"""Fake at-spi registry and application for the synthetic benchmark of latency (f01.030).

usage: benchmark-fake-application.py [--eventos N] [--pausa-ms MS] [--jitter-ms MS] [--objetos N]
                               [--escenario caliente|frio|relaciones|control-relacion] [--semilla N]

It connects to the bus of `AT_SPI_BUS_ADDRESS` (a private `dbus-daemon`, never that of the session)
with two connections. One takes `org.a11y.atspi.Registry` (it accepts `RegisterEvent` and lists the
application) and the other is the application (a frame with buttons, the `GetItems` cache and the
`Accessible` and `Application` interfaces that the mirror of blindtext asks). It needs no desktop,
no gtk and no compositor.

It prints `listo:` when everything is published. On SIGUSR1 it starts to emit, each pause plus a
jitter with a fixed seed, `object:state-changed:focused` on the next object, and each one leaves a
line `emitido: causa=N objeto=PATH nanos=T` with the time of `CLOCK_MONOTONIC` right before the
signal is sent. It ends with `fin:` on SIGTERM or some time after the last one.

Scenarios: `caliente` focuses the buttons that the cache already brought (the mirror knows them: no
round trips). `frio` focuses another button for each event, which the cache does not bring, so
blindtext makes its batch of focus (a round trip for each object).
"""

from __future__ import annotations

import argparse
import os
import random
import signal
import sys
import time
from dataclasses import dataclass
from typing import Any

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

ROOT = "/org/a11y/atspi/accessible/root"
NULL = "/org/a11y/atspi/null"
RECORD_PATH = "/org/a11y/atspi/registry"
CACHE_PATH = "/org/a11y/atspi/cache"
NAME_RECORD = "org.a11y.atspi.Registry"
EVENTS_TABLE = {
    "object:model-changed": "ModelChanged",
    **{
        f"object:{coordinate_axis.lower()}-{value_type.lower()}": f"{coordinate_axis}{value_type}"
        for coordinate_axis in ("Row", "Column")
        for value_type in ("Inserted", "Reordered", "Deleted")
    },
}
LAST_ANSWER_MS = 30_000
ROLE_APPLICATION = 75
ROLE_FRAME = 23
ROLE_ANIMATION = 3
ROLE_PASSWORD = 40
ROLE_BUTTON = 43
ROLE_OPTION = 44
ROLE_TEXT = 61
ROLE_LABEL = 29
ROLE_ELEMENT_TREE = 91
# sensitive, enabled, focusable, showing and visible: the AT-SPI bits a normal button carries.
STATES_BUTTON = [(1 << 8) | (1 << 11) | (1 << 24) | (1 << 25) | (1 << 30), 0]
NAMES = ["Aceptar", "Cancelar", "Ayuda", "Guardar", "Abrir", "Cerrar", "Copiar", "Pegar"]

XML_ACCESSIBLE = """<node><interface name="org.a11y.atspi.Accessible">
<method name="GetChildren"><arg type="a(so)" direction="out"/></method>
<method name="GetIndexInParent"><arg type="i" direction="out"/></method>
<method name="GetRole"><arg type="u" direction="out"/></method>
<method name="GetState"><arg type="au" direction="out"/></method>
<method name="GetInterfaces"><arg type="as" direction="out"/></method>
<method name="GetAttributes"><arg type="a{ss}" direction="out"/></method>
<method name="GetRelationSet"><arg type="a(ua(so))" direction="out"/></method>
<property name="Name" type="s" access="read"/>
<property name="Description" type="s" access="read"/>
<property name="Parent" type="(so)" access="read"/>
<property name="ChildCount" type="i" access="read"/>
</interface></node>"""
XML_APPLICATION = """<node><interface name="org.a11y.atspi.Application">
<property name="ToolkitName" type="s" access="read"/>
<property name="ToolkitVersion" type="s" access="read"/>
<property name="Version" type="s" access="read"/>
<property name="AtspiVersion" type="s" access="read"/>
<property name="Id" type="i" access="read"/>
</interface></node>"""
XML_CACHE = """<node><interface name="org.a11y.atspi.Cache">
<method name="GetItems"><arg type="a((so)(so)(so)iiassusau)" direction="out"/></method>
</interface></node>"""
XML_RECORD = """<node><interface name="org.a11y.atspi.Registry">
<method name="RegisterEvent"><arg type="s" direction="in"/><arg type="as" direction="in"/>
<arg type="s" direction="in"/></method>
<method name="DeregisterEvent"><arg type="s" direction="in"/></method>
<method name="GetRegisteredEvents"><arg type="a(ss)" direction="out"/></method>
</interface></node>"""
XML_TEXT = """<node><interface name="org.a11y.atspi.Text">
<method name="GetStringAtOffset"><arg type="i" direction="in"/><arg type="u" direction="in"/>
<arg type="s" direction="out"/>
    <arg type="i" direction="out"/><arg type="i" direction="out"/></method>
</interface></node>"""


# The scenarios where an object tells its level inside another.
LOGICAL_LEVELS = (
    "nivel-logico",
    "raiz-logica",
    "raiz-logica-incompleta",
    "referencia-ausente",
    "ciclo-logico",
    "ambiguo-logico",
    "cancelacion-logica",
)


def inform(text_line: str) -> None:
    """A line to the standard output, without delay: other processes wait for it."""
    print(text_line, flush=True)


@dataclass
class Object:
    """An accessible object of the fake application."""

    file_path: str
    object_name: str
    role: int
    parent_node: str | None
    item_index: int
    children: int
    details: str = ""
    states_extra: int = 0


def assemble_objects(quantity: int, cold: int) -> list[Object]:
    """The frame, the buttons that the cache brings and the cold ones, which it does not."""
    window_frame = Object(ROOT + "/1", "Banco de latencia", ROLE_FRAME, ROOT, 0, quantity + cold)
    root = Object(ROOT, "banco-aplicacion-falsa", ROLE_APPLICATION, None, 0, 1)
    objects = [root, window_frame]
    for n in range(quantity + cold):
        object_name = NAMES[n % len(NAMES)] if n < quantity else f"Objeto {n - quantity + 1}"
        objects.append(
            Object(f"{ROOT}/{n + 2}", object_name, ROLE_BUTTON, window_frame.file_path, n, 0)
        )
    return objects


class ApplicationFalse:
    def __init__(self, direction_value: str, call_arguments: argparse.Namespace) -> None:
        self.call_arguments = call_arguments
        option_flags = (
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
        )
        self.registration = Gio.DBusConnection.new_for_address_sync(
            direction_value, option_flags, None, None
        )
        self.application_layer = Gio.DBusConnection.new_for_address_sync(
            direction_value, option_flags, None, None
        )
        self.name_app = self.application_layer.get_unique_name()
        self.objects = assemble_objects(call_arguments.objects, self.cold())
        self.texts = {}
        self.class_attributes = "antes"
        self.change_attributes_registered = False
        self.registered_table = set()
        self.change_page_registered = False
        self.focus_legacy = (
            call_arguments.scenario == "flujo-inverso"
            and os.environ.get("BLINDTEXT_PRUEBA_FOCO_LEGADO") == "1"
        )
        self.focus_legacy_registered = False
        self.per_path = {
            accessible_object.file_path: accessible_object for accessible_object in self.objects
        }
        self.focusable = self.choose_focusable()
        if call_arguments.scenario == "atributos-cambiados":
            self.focusable = self.focusable[:1]
        self.relations = {}
        self.malformed_state = set()
        self.path_virtualized = None
        self.path_container_normal = None
        self.path_child_normal = None
        self.path_child_virtual = None
        self.ancestors_outside_of_cache = ()
        self.prepare_scenario(call_arguments.scenario)
        self.change_pending = None
        self.dispatched = 0
        self.randomness = random.Random(call_arguments.seed)  # noqa: S311 # it only chooses what to change
        self.iteration_loop = GLib.MainLoop()

    # Makes the objects and the relations that each scenario asks for.
    def prepare_scenario(self, scenario: str) -> None:
        if scenario in LOGICAL_LEVELS:
            self.prepare_level_logical()
            return
        families = {
            "auxiliares": self.prepare_context_related,
            "ventanas": self.prepare_context_windows,
            "ayuda": self.prepare_help_popup,
            "armado": self.prepare_activation,
        }
        family = os.environ.get("BLINDTEXT_CONTEXTO_RELACIONES", "")
        preparations = {
            "descendientes-virtuales": self.prepare_descendants_virtual,
            "control-relacion": families.get(family, self.prepare_control_relation),
            "relaciones": self.prepare_relations,
            "error-relacion": self.prepare_relations,
            "flujo-inverso": self.prepare_stream_reverse,
            "etiqueta-inversa": self.prepare_label_inverse,
            "grupo-relacion": self.prepare_group,
        }
        if scenario in preparations:
            preparations[scenario]()

    def cold(self) -> int:
        return self.call_arguments.events if self.call_arguments.scenario == "frio" else 0

    def choose_focusable(self) -> list[Object]:
        buttons = [o for o in self.objects if o.role == ROLE_BUTTON]
        if self.call_arguments.scenario == "frio":
            return buttons[self.call_arguments.objects :]
        return buttons[: self.call_arguments.objects]

    def prepare_relations(self) -> None:
        first_element, second_item, third = self.focusable
        first_element.object_name = ""
        for origin_state, value_type, object_name in (
            (first_element, 2, "Etiqueta del banco"),
            (second_item, 18, "Descripción relacionada del banco"),
            (third, 21, "Error relacionado del banco"),
        ):
            file_path = f"{ROOT}/auxiliar{value_type}"
            auxiliary = Object(file_path, object_name, ROLE_BUTTON, ROOT, 0, 0)
            self.objects.append(auxiliary)
            self.per_path[file_path] = auxiliary
            self.relations[origin_state.file_path] = [(value_type, [(self.name_app, file_path)])]
        if self.call_arguments.scenario == "relaciones":
            self.malformed_state.add(third.file_path)

    def prepare_control_relation(self) -> None:
        """Two controls point to each other, and the third one is on its own."""
        controller, controlled, _independent = self.focusable
        controller.object_name = "Ajustar volumen"
        controlled.object_name = "Nivel"
        destinations = [(self.name_app, controlled.file_path)]
        if os.environ.get("BLINDTEXT_CONTROL_RELACION_AUSENTE") == "1":
            destinations = [(self.name_app, f"{ROOT}/ausente")]
        self.relations[controller.file_path] = [(3, destinations)]
        self.relations[controlled.file_path] = [(4, [(self.name_app, controller.file_path)])]

    def prepare_context_related(self) -> None:
        guide, mail, detail = self.focusable
        guide.object_name = "Guía de acceso"
        mail.object_name = "Correo"
        detail.object_name = "Condiciones"
        reiterate = Object(f"{ROOT}/repetir", "Repetir correo", ROLE_LABEL, ROOT, 0, 0)
        self.objects.append(reiterate)
        self.per_path[reiterate.file_path] = reiterate
        destination_detail = detail.file_path
        if os.environ.get("BLINDTEXT_CONTROL_RELACION_AUSENTE") == "1":
            destination_detail = f"{ROOT}/ausente"
        self.relations[guide.file_path] = [
            (6, [(self.name_app, mail.file_path)]),
            (17, [(self.name_app, reiterate.file_path)]),
        ]
        self.relations[mail.file_path] = [(19, [(self.name_app, destination_detail)])]
        self.relations[detail.file_path] = [
            (20, [(self.name_app, mail.file_path)]),
            (22, [(self.name_app, reiterate.file_path)]),
        ]

    def prepare_help_popup(self) -> None:
        with_notice, described, without_help = self.focusable
        with_notice.object_name = "Destino"
        with_notice.states_extra = 1 << 13
        described.object_name = "Origen"
        described.details = "Ruta de origen"
        described.states_extra = 1 << 13
        without_help.object_name = "Enviar"

    def prepare_activation(self) -> None:
        ready_to_start, pressed, normal = self.focusable
        ready_to_start.object_name = "Confirmar"
        ready_to_start.states_extra = 1 << 2
        pressed.object_name = "Aplicar"
        pressed.states_extra = (1 << 2) | (1 << 20)
        normal.object_name = "Cancelar"

    def prepare_context_windows(self) -> None:
        menu, editor, document_value = self.focusable
        menu.object_name = "Menú de edición"
        editor.object_name = "Editor"
        document_value.object_name = "Documento guía"
        actions = Object(f"{ROOT}/acciones", "Acciones de edición", ROLE_LABEL, ROOT, 0, 0)
        self.objects.append(actions)
        self.per_path[actions.file_path] = actions
        pane = editor.file_path
        if os.environ.get("BLINDTEXT_CONTROL_RELACION_AUSENTE") == "1":
            pane = f"{ROOT}/ausente"
        self.relations[menu.file_path] = [
            (12, [(self.name_app, pane)]),
            (15, [(self.name_app, actions.file_path)]),
        ]
        self.relations[editor.file_path] = [
            (13, [(self.name_app, document_value.file_path)]),
            (16, [(self.name_app, menu.file_path)]),
        ]
        self.relations[document_value.file_path] = [
            (14, [(self.name_app, editor.file_path)]),
            (9, [(self.name_app, actions.file_path)]),
        ]

    def prepare_descendants_virtual(self) -> None:
        virtualized, decoy, container = self.focusable
        window_frame = self.per_path[virtualized.parent_node]
        virtualized.object_name = "Contenedor virtualizado"
        virtualized.role = ROLE_ELEMENT_TREE
        virtualized.children = 1
        decoy.object_name = "Hijo señuelo real"
        decoy.parent_node = virtualized.file_path
        decoy.item_index = 0
        container.object_name = "Contenedor normal"
        container.role = ROLE_ELEMENT_TREE
        container.children = 1
        container.item_index = 1
        child = Object(f"{ROOT}/hijo_normal", "Hijo normal", ROLE_BUTTON, container.file_path, 0, 0)
        self.objects.append(child)
        self.per_path[child.file_path] = child
        if os.environ.get("BLINDTEXT_PRUEBA_SIMULACION") == "1":
            self.prepare_simulation_filters(container)
        window_frame.children = 2
        self.path_virtualized = virtualized.file_path
        self.path_container_normal = container.file_path
        self.path_child_normal = child.file_path
        self.path_child_virtual = decoy.file_path

    def prepare_simulation_filters(self, container: Object) -> None:
        for item_index, (segment_section, object_name) in enumerate(
            (
                ("deshabilitado", "Deshabilitado"),
                ("fuera_de_pantalla", "Fuera de pantalla"),
                ("oculto", "Oculto"),
            ),
            start=1,
        ):
            child = Object(
                f"{ROOT}/{segment_section}",
                object_name,
                ROLE_BUTTON,
                container.file_path,
                item_index,
                0,
            )
            self.objects.append(child)
            self.per_path[child.file_path] = child
            container.children += 1

    def prepare_stream_reverse(self) -> None:
        """A and B are siblings: only B publishes FlowsFrom(A), and C publishes a decoy FlowsTo."""
        a, b, c = self.focusable
        for accessible_object, object_name, spoken_text in (
            (a, "Panel A", "Primera frase del enlace inverso."),
            (b, "Panel B", "Segunda frase del enlace inverso."),
            (c, "Panel C", "Frase del señuelo."),
        ):
            accessible_object.object_name = object_name
            accessible_object.role = ROLE_TEXT
            self.texts[accessible_object.file_path] = spoken_text
        if os.environ.get("BLINDTEXT_FLUJO_LECTURA") == "contrasena":
            a.role = ROLE_PASSWORD
        origin_state = c if os.environ.get("BLINDTEXT_FLUJO_SIN_ORIGEN") == "1" else a
        self.relations[b.file_path] = [(11, [(self.name_app, origin_state.file_path)])]
        range_segment = os.environ.get("BLINDTEXT_FLUJO_TRAMO")
        if range_segment in ("animacion", "estatico"):
            b.role = ROLE_ANIMATION
            del self.texts[b.file_path]
            self.relations[a.file_path] = [(10, [(self.name_app, b.file_path)])]
            self.relations[b.file_path] = [(10, [(self.name_app, c.file_path)])]
        elif range_segment == "contrasena":
            b.role = ROLE_PASSWORD

    def prepare_label_inverse(self) -> None:
        accessible_label, control, other_item = self.focusable
        accessible_label.object_name = "Nombre por etiqueta inversa"
        accessible_label.role = ROLE_LABEL
        control.object_name = ""
        labeled = other_item if os.environ.get("BLINDTEXT_ETIQUETA_OTRO") == "1" else control
        self.relations[accessible_label.file_path] = [(1, [(self.name_app, labeled.file_path)])]
        self.focusable = [control, other_item]

    def invalidate_focus(self, file_path: str) -> bool:
        self.malformed_state.add(file_path)
        message_body = GLib.Variant(
            "(siiva{sv})", ("invalid-entry", 1, 0, GLib.Variant("i", 0), {})
        )
        self.application_layer.emit_signal(
            None, file_path, "org.a11y.atspi.Event.Object", "StateChanged", message_body
        )
        self.application_layer.flush_sync(None)
        inform(f"invalidado: objeto={file_path}")
        return GLib.SOURCE_REMOVE

    def prepare_group(self) -> None:
        object_group = [
            (self.name_app, accessible_object.file_path) for accessible_object in self.focusable
        ]
        for accessible_object in self.focusable:
            accessible_object.role = ROLE_OPTION
            accessible_object.item_index = -1
            self.relations[accessible_object.file_path] = [(5, object_group)]

    def prepare_level_logical(self) -> None:
        root, branch, sheet = self.focusable
        for accessible_object, object_name in (
            (root, "Raíz lógica"),
            (branch, "Rama lógica"),
            (sheet, "Hoja lógica"),
        ):
            accessible_object.role = ROLE_ELEMENT_TREE
            accessible_object.object_name = object_name
        self.ancestors_outside_of_cache = (root.file_path, branch.file_path)
        if self.call_arguments.scenario == "raiz-logica":
            self.relations[root.file_path] = [(8, [(self.name_app, branch.file_path)])]
        elif self.call_arguments.scenario == "raiz-logica-incompleta":
            self.relations[root.file_path] = [(7, []), (8, [(self.name_app, branch.file_path)])]
        elif self.call_arguments.scenario == "referencia-ausente":
            self.relations[sheet.file_path] = [(7, [(self.name_app, ROOT + "/no_publicado")])]
        elif self.call_arguments.scenario == "ciclo-logico":
            self.relations[sheet.file_path] = [(7, [(self.name_app, branch.file_path)])]
            self.relations[branch.file_path] = [(7, [(self.name_app, root.file_path)])]
            self.relations[root.file_path] = [(7, [(self.name_app, sheet.file_path)])]
        elif self.call_arguments.scenario == "ambiguo-logico":
            self.relations[sheet.file_path] = [
                (7, [(self.name_app, branch.file_path), (self.name_app, root.file_path)]),
                (8, [(self.name_app, branch.file_path)]),
            ]
        else:
            self.relations[sheet.file_path] = [(7, [(self.name_app, branch.file_path)])]
            self.relations[branch.file_path] = [(7, [(self.name_app, root.file_path)])]
        self.focusable = [sheet, root]

    def states_of(self, accessible_object: Object) -> list[int]:
        if self.call_arguments.scenario == "descendientes-virtuales":
            return self.states_descendants(accessible_object.file_path)
        if accessible_object.role == ROLE_ANIMATION:
            animation = os.environ.get("BLINDTEXT_FLUJO_TRAMO") == "animacion"
            high = (1 << (35 - 32)) if animation else 0
            return [STATES_BUTTON[0], high]
        if accessible_object.file_path in self.texts:
            single = (1 << 26) if os.environ.get("BLINDTEXT_PRUEBA_LINEA_UNICA") == "1" else 0
            if (
                self.call_arguments.scenario == "flujo-inverso"
                and accessible_object is self.focusable[0]
            ):
                use_case = os.environ.get("BLINDTEXT_FLUJO_LECTURA")
                if use_case in ("seleccionable", "estatico", "contrasena"):
                    selectable = (1 << (38 - 32)) if use_case != "estatico" else 0
                    return [STATES_BUTTON[0] | single, selectable]
            return [STATES_BUTTON[0] | (1 << 7) | single, STATES_BUTTON[1]]
        if accessible_object.file_path in self.malformed_state:
            return [STATES_BUTTON[0], 1 << (36 - 32)]
        if accessible_object.states_extra:
            return [STATES_BUTTON[0] | accessible_object.states_extra, STATES_BUTTON[1]]
        return (
            STATES_BUTTON
            if accessible_object.role in (ROLE_BUTTON, ROLE_OPTION, ROLE_ELEMENT_TREE)
            else [0, 0]
        )

    # --- publication

    def states_descendants(self, file_path: str) -> list[int]:
        bits_missing = {
            f"{ROOT}/deshabilitado": 8,
            f"{ROOT}/fuera_de_pantalla": 25,
            f"{ROOT}/oculto": 30,
        }
        if file_path in bits_missing:
            return [STATES_BUTTON[0] & ~(1 << bits_missing[file_path]), 0]
        active_state = os.environ.get("BLINDTEXT_PRUEBA_ACTIVO")
        if file_path == self.path_virtualized:
            invalid_value = os.environ.get("BLINDTEXT_ESTADO_INVALIDO") == "1"
            return [1 if invalid_value else 1 << 31, 0]
        if file_path == self.path_container_normal and active_state == "1":
            return [1 << 1, 0]
        if file_path == self.path_child_normal:
            return [STATES_BUTTON[0] | ((1 << 12) if active_state is not None else 0), 0]
        if file_path == self.path_child_virtual and active_state is not None:
            return [1 << 12, 0]
        return [0, 0]

    def publish_value(self) -> None:
        outcome = self.registration.call_sync(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            GLib.Variant("(su)", (NAME_RECORD, 4)),
            None,
            Gio.DBusCallFlags.NONE,
            -1,
            None,
        )
        if outcome.unpack()[0] not in (1, 4):
            sys.exit("error: org.a11y.atspi.Registry could not be taken")
        accessible = Gio.DBusNodeInfo.new_for_xml(XML_ACCESSIBLE).interfaces[0]
        spoken_text = Gio.DBusNodeInfo.new_for_xml(XML_TEXT).interfaces[0]
        application_layer = Gio.DBusNodeInfo.new_for_xml(XML_APPLICATION).interfaces[0]
        cache = Gio.DBusNodeInfo.new_for_xml(XML_CACHE).interfaces[0]
        registration = Gio.DBusNodeInfo.new_for_xml(XML_RECORD).interfaces[0]
        self.registration.register_object(RECORD_PATH, registration, self.method_record, None, None)
        self.registration.register_object(
            ROOT, accessible, self.method_root_record, self.property_root_record, None
        )
        self.application_layer.register_object(CACHE_PATH, cache, self.method_cache, None, None)
        for accessible_object in self.objects:
            self.application_layer.register_object(
                accessible_object.file_path,
                accessible,
                self.method_accessible,
                self.property_accessible,
                None,
            )
            if accessible_object.file_path in self.texts:
                self.application_layer.register_object(
                    accessible_object.file_path, spoken_text, self.method_text, None, None
                )
        self.application_layer.register_object(
            ROOT, application_layer, None, self.property_application, None
        )

    # --- registro

    def method_record(
        self,
        _connection: Gio.DBusConnection,
        _sender: str,
        _path: str,
        _interface: str,
        method: str,
        parameters: GLib.Variant,
        return_code: Gio.DBusMethodInvocation,
    ) -> None:
        if method == "RegisterEvent" and self.call_arguments.scenario == "atributos-cambiados":
            input_event = parameters.get_child_value(0).get_string()
            if input_event == "object:attributes-changed":
                self.change_attributes_registered = True
                inform(f"registro: evento={input_event}")
        if method == "RegisterEvent" and self.call_arguments.scenario == "cambios-tabla":
            input_event = parameters.get_child_value(0).get_string()
            if input_event in EVENTS_TABLE:
                self.registered_table.add(input_event)
                inform(f"registro: evento={input_event}")
        if method == "RegisterEvent":
            input_event = parameters.get_child_value(0).get_string()
            if (
                self.call_arguments.scenario == "cambios-pagina"
                and input_event == "document:page-changed"
            ):
                self.change_page_registered = True
                inform(f"registro: evento={input_event}")
            if self.focus_legacy and input_event == "focus:":
                self.focus_legacy_registered = True
                inform(f"registro: evento={input_event}")
        if method == "GetRegisteredEvents":
            return_code.return_value(GLib.Variant("(a(ss))", ([],)))
        else:
            return_code.return_value(None)

    def method_root_record(
        self,
        _c: Gio.DBusConnection,
        _r: str,
        _path: str,
        _i: str,
        method: str,
        _p: GLib.Variant,
        return_code: Gio.DBusMethodInvocation,
    ) -> None:
        if method == "GetChildren":
            children = [(self.name_app, ROOT)]
            return_code.return_value(GLib.Variant("(a(so))", (children,)))
        else:
            return_code.return_error_literal(Gio.dbus_error_quark(), 0, "not implemented")

    def property_root_record(
        self, _c: Gio.DBusConnection, _r: str, _path: str, _i: str, property: str
    ) -> GLib.Variant | None:
        input_values = {
            "Name": GLib.Variant("s", "main"),
            "Description": GLib.Variant("s", ""),
            "Parent": GLib.Variant("(so)", (NAME_RECORD, NULL)),
            "ChildCount": GLib.Variant("i", 1),
        }
        return input_values.get(property)

    # --- application

    def parent_of(self, accessible_object: Object) -> tuple[Any, Any]:
        if accessible_object.parent_node is None:
            return (NAME_RECORD, ROOT)
        return (self.name_app, accessible_object.parent_node)

    def method_accessible(
        self,
        _c: Gio.DBusConnection,
        _r: str,
        file_path: str,
        _i: str,
        method: str,
        _p: GLib.Variant,
        return_code: Gio.DBusMethodInvocation,
    ) -> None:
        accessible_object = self.per_path[file_path]
        if method == "GetAttributes" and self.call_arguments.scenario == "atributos-cambiados":
            inform(f"GetAttributes: objeto={file_path} clase={self.class_attributes}")
            return_code.return_value(GLib.Variant("(a{ss})", ({"class": self.class_attributes},)))
            return
        if method == "GetChildren" and file_path in (
            self.path_virtualized,
            self.path_container_normal,
        ):
            inform(f"GetChildren: objeto={file_path}")
        if (
            method == "GetState"
            and file_path is not None
            and file_path == self.path_virtualized
            and os.environ.get("BLINDTEXT_ESTADOS_AUSENTES") == "1"
        ):
            return_code.return_dbus_error(
                "org.a11y.atspi.Error.Failed", "GetState is not available"
            )
            return
        children = [
            (self.name_app, o.file_path) for o in self.objects if o.parent_node == file_path
        ]
        responses = {
            "GetChildren": GLib.Variant("(a(so))", (children,)),
            "GetIndexInParent": GLib.Variant("(i)", (accessible_object.item_index,)),
            "GetRole": GLib.Variant("(u)", (accessible_object.role,)),
            "GetState": GLib.Variant("(au)", (self.states_of(accessible_object),)),
            "GetInterfaces": GLib.Variant("(as)", (self.interfaces_de(file_path),)),
            "GetAttributes": GLib.Variant("(a{ss})", ({},)),
            "GetRelationSet": GLib.Variant("(a(ua(so)))", (self.relations.get(file_path, []),)),
        }
        if (
            self.call_arguments.scenario == "cancelacion-logica"
            and method == "GetRelationSet"
            and file_path == self.ancestors_outside_of_cache[1]
        ):
            inform(f"respuesta-diferida: objeto={file_path}")
            if self.change_pending is not None:
                GLib.source_remove(self.change_pending)
                self.change_pending = None
                GLib.idle_add(self.emit)
            GLib.timeout_add(160, self.respond_after, return_code, responses[method])
            return
        return_code.return_value(responses[method])

    def method_text(
        self,
        _c: Gio.DBusConnection,
        _r: str,
        file_path: str,
        _i: str,
        method: str,
        parameters: GLib.Variant,
        return_code: Gio.DBusMethodInvocation,
    ) -> None:
        if method != "GetStringAtOffset":
            return_code.return_error_literal(Gio.dbus_error_quark(), 0, "not implemented")
            return
        offset, granularity = parameters.unpack()
        if os.environ.get("BLINDTEXT_PRUEBA_LINEA_UNICA") is not None:
            inform(f"GetStringAtOffset: objeto={file_path} offset={offset}")
        spoken_text = self.texts[file_path]
        # Granularity 3 = line. At EOF offset, an empty string and EOF offsets are returned.
        if offset < 0 or offset >= len(spoken_text):
            return_code.return_value(
                GLib.Variant("(sii)", ("", len(spoken_text), len(spoken_text)))
            )
            return
        if granularity == 3:
            startup_state = spoken_text.rfind("\n", 0, offset) + 1
            end_point = spoken_text.find("\n", offset)
            end_point = len(spoken_text) if end_point < 0 else end_point + 1
        else:
            startup_state, end_point = offset, offset + 1
        return_code.return_value(
            GLib.Variant("(sii)", (spoken_text[startup_state:end_point], startup_state, end_point))
        )

    def respond_after(self, return_code: Gio.DBusMethodInvocation, response: GLib.Variant) -> bool:
        return_code.return_value(response)
        return GLib.SOURCE_REMOVE

    def property_accessible(
        self, _c: Gio.DBusConnection, _r: str, file_path: str, _i: str, property: str
    ) -> GLib.Variant | None:
        accessible_object = self.per_path[file_path]
        input_values = {
            "Name": GLib.Variant("s", accessible_object.object_name),
            "Description": GLib.Variant("s", accessible_object.details),
            "Parent": GLib.Variant("(so)", self.parent_of(accessible_object)),
            "ChildCount": GLib.Variant("i", accessible_object.children),
        }
        return input_values.get(property)

    def property_application(
        self, _c: Gio.DBusConnection, _r: str, _path: str, _i: str, property: str
    ) -> GLib.Variant | None:
        input_values = {
            "ToolkitName": GLib.Variant(
                "s", "Qt" if os.environ.get("BLINDTEXT_PRUEBA_QT") == "1" else "banco"
            ),
            "ToolkitVersion": GLib.Variant("s", "1"),
            "Version": GLib.Variant("s", "1"),
            "AtspiVersion": GLib.Variant("s", "2.1"),
            "Id": GLib.Variant("i", 1),
        }
        return input_values.get(property)

    def interfaces_de(self, file_path: str) -> list[str]:
        interfaces = ["org.a11y.atspi.Accessible"]
        if file_path in self.texts:
            interfaces.append("org.a11y.atspi.Text")
        return interfaces

    def index_card(
        self, accessible_object: Object
    ) -> tuple[Any, tuple[Any, Any], Any, Any, Any, Any, Any, Any, Any, Any]:
        reference = (self.name_app, accessible_object.file_path)
        parent_node = self.parent_of(accessible_object)
        states = self.states_of(accessible_object)
        return (
            reference,
            (self.name_app, ROOT),
            parent_node,
            accessible_object.item_index,
            accessible_object.children,
            self.interfaces_de(accessible_object.file_path),
            accessible_object.object_name,
            accessible_object.role,
            accessible_object.details,
            states,
        )

    def method_cache(
        self,
        _c: Gio.DBusConnection,
        _r: str,
        _path: str,
        _i: str,
        _method: str,
        _p: GLib.Variant,
        return_code: Gio.DBusMethodInvocation,
    ) -> None:
        """The cache brings the root, the frame and the warm buttons, not the cold ones."""
        brings = (
            self.call_arguments.objects
            if self.call_arguments.scenario
            in (
                "caliente",
                "flujo-inverso",
                "etiqueta-inversa",
                "control-relacion",
                "descendientes-virtuales",
                "atributos-cambiados",
            )
            else 0
        )
        cards = []
        for accessible_object in self.objects:
            if accessible_object.file_path in self.ancestors_outside_of_cache:
                continue
            if (
                self.call_arguments.scenario == "descendientes-virtuales"
                or accessible_object.role != ROLE_BUTTON
                or accessible_object.item_index < brings
            ):
                cards.append(self.index_card(accessible_object))
        return_code.return_value(GLib.Variant("(a((so)(so)(so)iiassusau))", (cards,)))

    # --- eventos

    def begin_state(self) -> bool:
        self.randomness = random.Random(self.call_arguments.seed)  # noqa: S311 # it only chooses what to change
        if self.call_arguments.scenario == "flujo-inverso":
            if self.focus_legacy:
                self.emit_focus_legacy()
            GLib.timeout_add(100, self.emit)
        else:
            self.schedule()
        return GLib.SOURCE_CONTINUE

    def schedule(self) -> None:
        wait_period = self.call_arguments.pause_ms + self.randomness.randint(
            0, self.call_arguments.jitter_ms
        )
        GLib.timeout_add(wait_period, self.emit)

    def invalidate_name_of_controlled(self) -> None:
        destination = self.focusable[1]
        message_body = GLib.Variant(
            "(siiva{sv})", ("accessible-name", 0, 0, GLib.Variant("i", 0), {})
        )
        self.application_layer.emit_signal(
            None,
            destination.file_path,
            "org.a11y.atspi.Event.Object",
            "PropertyChange",
            message_body,
        )
        inform(f"nombre-obsoleto: objeto={destination.file_path}")

    def change_page(self) -> bool:
        if not self.change_page_registered:
            inform("error: there is no subscription to the change of page")
            return GLib.SOURCE_REMOVE
        file_path = self.focusable[0].file_path
        for page in (3, 4):
            message_body = GLib.Variant("(siiva{sv})", ("", page, 0, GLib.Variant("i", 0), {}))
            self.application_layer.emit_signal(
                None, file_path, "org.a11y.atspi.Event.Document", "PageChanged", message_body
            )
            inform(f"PageChanged: objeto={file_path} pagina={page}")
        self.application_layer.flush_sync(None)
        return GLib.SOURCE_REMOVE

    def emit_focus_legacy(self) -> None:
        if not self.focus_legacy_registered:
            inform("error: there is no subscription to the legacy focus")
            return
        file_path = self.focusable[2].file_path
        message_body = GLib.Variant("(siiva{sv})", ("", 0, 0, GLib.Variant("i", 0), {}))
        self.application_layer.emit_signal(
            None, file_path, "org.a11y.atspi.Event.Focus", "Focus", message_body
        )
        self.application_layer.flush_sync(None)
        inform(f"Focus: objeto={file_path}")

    def change_table(self) -> bool:
        if self.registered_table != EVENTS_TABLE.keys():
            inform("error: there are no subscriptions to the changes of the table")
            return GLib.SOURCE_REMOVE
        file_path = self.focusable[0].file_path
        message_body = GLib.Variant("(siiva{sv})", ("", 3, 1, GLib.Variant("i", 0), {}))
        for value_type in EVENTS_TABLE.values():
            for _ in range(2):
                self.application_layer.emit_signal(
                    None, file_path, "org.a11y.atspi.Event.Object", value_type, message_body
                )
        self.application_layer.flush_sync(None)
        inform(f"cambios-tabla: objeto={file_path} señales={2 * len(EVENTS_TABLE)}")
        return GLib.SOURCE_REMOVE

    def change_attributes(self) -> bool:
        if not self.change_attributes_registered:
            inform("error: there is no subscription to the change of attributes")
            return GLib.SOURCE_REMOVE
        file_path = self.focusable[0].file_path
        self.class_attributes = "después"
        message_body = GLib.Variant(
            "(siiva{sv})", ("class", 0, 0, GLib.Variant("s", self.class_attributes), {})
        )
        for _ in range(4):
            self.application_layer.emit_signal(
                None, file_path, "org.a11y.atspi.Event.Object", "AttributesChanged", message_body
            )
        self.application_layer.flush_sync(None)
        inform(f"AttributesChanged: objeto={file_path} repetidos=4")
        return GLib.SOURCE_REMOVE

    def emit(self) -> bool:
        scenario = self.call_arguments.scenario
        if (
            scenario == "control-relacion"
            and self.dispatched == 0
            and os.environ.get("BLINDTEXT_CONTROL_NOMBRE_OBSOLETO") == "1"
        ):
            self.invalidate_name_of_controlled()
        accessible_object = self.focusable[self.dispatched % len(self.focusable)]
        message_body = GLib.Variant("(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), {}))
        self.dispatched += 1
        t0 = time.monotonic_ns()
        self.application_layer.emit_signal(
            None,
            accessible_object.file_path,
            "org.a11y.atspi.Event.Object",
            "StateChanged",
            message_body,
        )
        self.application_layer.flush_sync(None)
        inform(f"emitido: causa={self.dispatched} objeto={accessible_object.file_path} nanos={t0}")
        # what each scenario changes after its first focus
        changes = {
            "cambios-pagina": self.change_page,
            "cambios-tabla": self.change_table,
            "atributos-cambiados": self.change_attributes,
        }
        if scenario in changes and self.dispatched == 1:
            GLib.timeout_add(300, changes[scenario])
        if scenario == "error-relacion" and self.dispatched == 3:
            GLib.timeout_add(250, self.invalidate_focus, accessible_object.file_path)
        if self.dispatched < self.call_arguments.events:
            self.schedule_next(scenario)
        elif scenario == "flujo-inverso":
            GLib.timeout_add(1000, self.expire)
        elif scenario not in changes:
            # The reader still asks about the last object, whatever the pace was. The bench ends the
            # application when the reader has ended, and this deadline is for whoever does not.
            GLib.timeout_add(max(self.call_arguments.pause_ms, LAST_ANSWER_MS), self.expire)
        return GLib.SOURCE_REMOVE

    # Schedules the next focus, at the rhythm of each scenario.
    def schedule_next(self, scenario: str) -> None:
        if scenario == "flujo-inverso":
            GLib.timeout_add(13500 if self.dispatched == 1 else 1000, self.emit)
        elif scenario == "cancelacion-logica" and self.dispatched == 1:
            self.change_pending = GLib.timeout_add(1000, self.emit)
        else:
            self.schedule()

    # Ends without being asked and says so: the benchmark does not accept that end.
    def expire(self) -> bool:
        inform(f"fin: eventos={self.dispatched} por plazo")
        self.iteration_loop.quit()
        return GLib.SOURCE_REMOVE

    def complete(self) -> bool:
        inform(f"fin: eventos={self.dispatched}")
        self.iteration_loop.quit()
        return GLib.SOURCE_REMOVE

    def run_command(self) -> None:
        self.publish_value()
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, self.begin_state)
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, self.complete)
        inform(f"listo: aplicacion={self.name_app} objetos={len(self.objects)}")
        self.iteration_loop.run()


def read_arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", maxsplit=1)[0])
    parser.add_argument("--eventos", type=int, default=60, dest="events")
    parser.add_argument("--pausa-ms", type=int, default=400, dest="pause_ms")
    parser.add_argument("--jitter-ms", type=int, default=300)
    parser.add_argument("--objetos", type=int, default=3, dest="objects")
    parser.add_argument(
        "--escenario",
        choices=(
            "caliente",
            "frio",
            "relaciones",
            "grupo-relacion",
            "error-relacion",
            "control-relacion",
            "nivel-logico",
            "raiz-logica",
            "raiz-logica-incompleta",
            "referencia-ausente",
            "ciclo-logico",
            "ambiguo-logico",
            "cancelacion-logica",
            "flujo-inverso",
            "etiqueta-inversa",
            "descendientes-virtuales",
            "atributos-cambiados",
            "cambios-tabla",
            "cambios-pagina",
        ),
        default="caliente",
        dest="scenario",
    )
    parser.add_argument("--semilla", type=int, default=1, dest="seed")
    call_arguments = parser.parse_args()
    if call_arguments.events < 1 or call_arguments.objects < 1:
        sys.exit("error: --eventos and --objetos need positive integers")
    if (
        call_arguments.scenario in ("flujo-inverso", "etiqueta-inversa")
        and call_arguments.objects != 3
    ):
        parser.error("the inverse benchmark uses three objects")
    if (
        call_arguments.scenario
        in ("relaciones", "error-relacion", "control-relacion", "descendientes-virtuales")
        and call_arguments.objects != 3
    ):
        parser.error("the scenario uses exactly three test objects")
    return call_arguments


def main() -> None:
    direction_value = os.environ.get("AT_SPI_BUS_ADDRESS")
    if not direction_value:
        sys.exit("error: AT_SPI_BUS_ADDRESS (the address of the private bus) is missing")
    ApplicationFalse(direction_value, read_arguments()).run_command()


if __name__ == "__main__":
    main()
