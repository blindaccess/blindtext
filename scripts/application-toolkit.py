#!/usr/bin/python3
"""Test application of each toolkit to measure round trips by focus (f06.030).

usage: scripts/application-toolkit.py TOOLKIT MODE SECONDS

TOOLKIT is gtk3, gtk4 or qt (PyQt6). MODE is:

- controles: a window with 12 buttons named «Botón 1» to «Botón 12». The application does not move
  the focus: the Tab key of the virtual keyboard does (`measure-external-focus.sh --escenario tab`).
- lista: a window with a list of 40 rows («Fila 1» to «Fila 40») with the focus on the list: the
  down arrow goes to the next row (`--escenario flecha`).

It ends by itself after SECONDS. The browsers do not use this: `toolkit-page.py` writes their page.
"""

from __future__ import annotations

import sys

NAMES = [f"Botón {n}" for n in range(1, 13)]
ROWS = [f"Fila {n}" for n in range(1, 41)]


def gtk(version: str, operation_mode: str, seconds: int) -> int:
    import gi

    gi.require_version("Gtk", "4.0" if version == "4" else "3.0")
    from gi.repository import GLib, Gtk

    def assemble(pane: Gtk.ApplicationWindow) -> None:
        if operation_mode == "controles":
            bounding_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            for object_name in NAMES:
                button = Gtk.Button(label=object_name)
                if version == "4":
                    bounding_box.append(button)
                else:
                    bounding_box.pack_start(button, False, False, 0)
            contents_value = bounding_box
        else:
            listing = Gtk.ListBox()
            first_entry = None
            for object_name in ROWS:
                row_entry = Gtk.ListBoxRow()
                accessible_label = Gtk.Label(label=object_name, xalign=0)
                if version == "4":
                    row_entry.set_child(accessible_label)
                    listing.append(row_entry)
                else:
                    row_entry.add(accessible_label)
                    listing.add(row_entry)
                first_entry = first_entry or row_entry
            container = Gtk.ScrolledWindow()
            if version == "4":
                container.set_child(listing)
            else:
                container.add(listing)
            container.set_min_content_height(500)
            contents_value = container
            GLib.idle_add(lambda: (first_entry.grab_focus(), False)[1])
        if version == "4":
            pane.set_child(contents_value)
            pane.present()
        else:
            pane.add(contents_value)
            pane.show_all()

    application_layer = Gtk.Application(application_id="ar.blindtext.PruebaToolkit")

    def activate(app: Gtk.Application) -> None:
        pane = Gtk.ApplicationWindow(application=app, title=f"prueba toolkit gtk{version}")
        pane.set_default_size(400, 600)
        assemble(pane)
        GLib.timeout_add_seconds(seconds, app.quit)

    application_layer.connect("activate", activate)
    return application_layer.run([])


def qt(operation_mode: str, seconds: int) -> int:
    from PyQt6 import QtCore, QtWidgets

    app = QtWidgets.QApplication(sys.argv)
    pane = QtWidgets.QWidget()
    pane.setWindowTitle("prueba toolkit qt")
    pane.resize(400, 600)
    bounding_box = QtWidgets.QVBoxLayout(pane)
    if operation_mode == "controles":
        for object_name in NAMES:
            bounding_box.addWidget(QtWidgets.QPushButton(object_name))
    else:
        listing = QtWidgets.QListWidget()
        listing.addItems(ROWS)
        bounding_box.addWidget(listing)
        listing.setCurrentRow(0)
        listing.setFocus()
    pane.show()
    QtCore.QTimer.singleShot(seconds * 1000, app.quit)
    return app.exec()


def main() -> int:
    if len(sys.argv) != 4 or sys.argv[2] not in ("controles", "lista"):
        print(__doc__)
        return 2
    toolkit, operation_mode, seconds = sys.argv[1], sys.argv[2], int(sys.argv[3])
    if toolkit in ("gtk3", "gtk4"):
        return gtk(toolkit[-1], operation_mode, seconds)
    if toolkit == "qt":
        return qt(operation_mode, seconds)
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
