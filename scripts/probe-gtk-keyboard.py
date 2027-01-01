#!/usr/bin/python3
"""Test gtk window with a d-bus control for synthetic keys."""

from __future__ import annotations

import os
import sys
from pathlib import Path

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gio, GLib, Gtk

PATH_OBJECT = "/org/blindtext/KeyboardTest"
INTERFACE = "org.blindtext.KeyboardTest"
XML_INTERFACE = """<node><interface name="org.blindtext.KeyboardTest">
  <method name="State">
<arg name="active" type="b" direction="out"/>
<arg name="spoken_text" type="s" direction="out"/></method>
  <method name="Prepare"/><method name="Exit"/>
</interface></node>"""


def check_session_private() -> None:
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    if not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        raise RuntimeError("DBUS_SESSION_BUS_ADDRESS of the private session is missing")
    if (
        runtime.name != "runtime"
        or not runtime.parent.name.startswith("blindtext-sesion-monitor-teclado.")
        or not runtime.is_dir()
    ):
        raise RuntimeError("the private runtime of monitor-teclado is needed")


class ProbeKeyboard(Gtk.Application):
    def __init__(self) -> None:
        super().__init__(application_id="org.blindtext.KeyboardTest")
        self.pane = self.input_entry = self.node_info = self.connection = None
        self.registration = 0
        self.code_output = 0

    def do_activate(self) -> None:
        if self.pane is None:
            self._create_window()
            try:
                self._register_object()
            except (GLib.Error, RuntimeError) as error:
                print(f"could not register the d-bus object: {error}", file=sys.stderr, flush=True)
                self.code_output = 1
                self.quit()
                return
        self.pane.present()
        self.input_entry.grab_focus()
        print("the gtk probe of the keyboard is ready", flush=True)

    def _create_window(self) -> None:
        bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        accessible_label = Gtk.Label(label="tecla de prueba")
        self.input_entry = Gtk.Entry()
        accessible_label.set_mnemonic_widget(self.input_entry)
        bounding_box.append(accessible_label)
        bounding_box.append(self.input_entry)
        self.pane = Gtk.ApplicationWindow(application=self)
        self.pane.set_title("prueba de teclado")
        self.pane.set_child(bounding_box)

    def _register_object(self) -> None:
        self.connection = self.get_dbus_connection()
        if self.connection is None:
            raise RuntimeError("gtk got no d-bus session connection")
        self.node_info = Gio.DBusNodeInfo.new_for_xml(XML_INTERFACE)
        info = self.node_info.lookup_interface(INTERFACE)
        self.registration = self.connection.register_object(
            PATH_OBJECT, info, self._call, None, None
        )
        if not self.registration:
            raise RuntimeError("register_object gave no valid registration")

    def _call(  # noqa: PLR0913 # GDBus gives these parameters
        self,
        connection: Gio.DBusConnection,
        sender: str,
        file_path: str,
        interface: str,
        method: str,
        parameters: GLib.Variant,
        invocation: Gio.DBusMethodInvocation,
    ) -> None:
        try:
            if method == "State":
                navigation_target = self.pane.get_focus()
                within = navigation_target is self.input_entry or (
                    navigation_target is not None
                    and navigation_target.is_ancestor(self.input_entry)
                )
                active = self.pane.is_active() and within
                invocation.return_value(
                    GLib.Variant("(bs)", (bool(active), self.input_entry.get_text()))
                )
            elif method == "Prepare":
                self.pane.present()
                self.input_entry.grab_focus()
                self.input_entry.set_text("")
                invocation.return_value(GLib.Variant("()", ()))
            elif method == "Exit":
                invocation.return_value(GLib.Variant("()", ()))

                def close_application() -> bool:
                    self.quit()
                    return GLib.SOURCE_REMOVE

                GLib.idle_add(close_application)
            else:
                invocation.return_dbus_error(
                    "org.freedesktop.DBus.Error.UnknownMethod", "unknown method"
                )
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            print(f"error in method {method}: {error}", file=sys.stderr, flush=True)
            invocation.return_dbus_error(
                "org.blindtext.KeyboardTest.Error", "the test method failed"
            )


def main() -> int:
    try:
        check_session_private()
        application_layer = ProbeKeyboard()
        outcome = application_layer.run([])
        if application_layer.registration and application_layer.connection is not None:
            application_layer.connection.unregister_object(application_layer.registration)
        return application_layer.code_output or outcome
    except (GLib.Error, RuntimeError, OSError) as error:
        print(f"error in the gtk probe: {error}", file=sys.stderr, flush=True)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
